//! Opens a window of one colour until it is asked to close. F11 makes it fullscreen
//! or not. Usage: window [--app-id ID] [--color RRGGBB] [--typed FILE] [--fullscreen]
//! [--fixed]
//!
//! What is typed goes to FILE, one line for each Return. Like a terminal, the window
//! only takes some sizes while it floats. One that is fixed ignores all sizes until F12
//! ends that, and then waits to be told a size again.

use std::collections::HashMap;
use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_keyboard::{self, KeyState, WlKeyboard};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols::xdg::shell::client::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::client::xdg_toplevel::{self, State, XdgToplevel};
use wayland_protocols::xdg::shell::client::xdg_wm_base::{self, XdgWmBase};

/// If it may choose. Whole cells, so that it stays the same when it is told its own size.
const SIZE: (i32, i32) = (87 * CELL.0, 29 * CELL.1);
/// Of a letter in a terminal.
const CELL: (i32, i32) = (8, 17);

const RETURN: u32 = 0xff0d;
const F11: u32 = 0xffc8;
const F12: u32 = 0xffc9;

struct Client {
    surface: WlSurface,
    window: XdgToplevel,
    viewport: WpViewport,
    pixel: WlBuffer,
    size: (i32, i32),
    is_fullscreen: bool,
    is_fixed: bool,
    closed: bool,
    keyboard: Option<WlKeyboard>,
    /// The keysym of each key in the current keymap, by its code.
    keys: HashMap<u32, u32>,
    line: String,
    typed: Option<File>,
}

/// Only for the keys that tests press. The numbers of letters are those of ASCII.
fn keysym(symbol: &str) -> u32 {
    match (symbol.strip_prefix("0x"), symbol.as_bytes()) {
        (Some(number), _) => u32::from_str_radix(number, 16).unwrap_or_default(),
        (None, [letter]) => (*letter).into(),
        (None, b"minus") => '-'.into(),
        (None, b"Return") => RETURN,
        (None, b"F11") => F11,
        (None, b"F12") => F12,
        _ => 0,
    }
}

/// Reads the first keysym of each key from a keymap. The keyboard of `wtype` has one of
/// its own for every word.
fn read_keymap(text: &str) -> HashMap<u32, u32> {
    let mut codes = HashMap::new();
    let mut keys = HashMap::new();
    for part in text.split(';') {
        let part = part.trim();
        if let Some((name, code)) = part.split_once("> = ") {
            let name = name.rsplit_once('<').map_or(name, |(_, name)| name);
            if let Ok(code) = code.trim().parse::<u32>() {
                codes.insert(name, code);
            }
        } else if let Some((_, key)) = part.split_once("key <")
            && let Some((name, symbols)) = key.split_once('>')
            // Not the number of a group, which has no space around it.
            && let Some((_, symbols)) = symbols.split_once("[ ")
            && let Some(symbol) = symbols.split([',', ']']).next()
            && let Some(code) = codes.get(name.trim())
        {
            keys.insert(*code, keysym(symbol.trim()));
        }
    }
    keys
}

impl Client {
    fn press(&mut self, key: u32) -> std::io::Result<()> {
        match key {
            F11 if self.is_fullscreen => self.window.unset_fullscreen(),
            F11 => self.window.set_fullscreen(None),
            F12 => {
                self.is_fixed = false;
                self.window.set_min_size(0, 0);
                self.window.set_max_size(0, 0);
                self.surface.commit();
            }
            RETURN => {
                if let Some(file) = &mut self.typed {
                    writeln!(file, "{}", self.line)?;
                }
                self.line.clear();
            }
            0x20..0x7f => self.line.extend(char::from_u32(key)),
            _ => {}
        }
        Ok(())
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Client {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgWmBase, ()> for Client {
    fn event(
        _: &mut Self,
        shell: &XdgWmBase,
        event: xdg_wm_base::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<XdgToplevel, ()> for Client {
    fn event(
        client: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                let states: Vec<_> = states
                    .as_chunks()
                    .0
                    .iter()
                    .filter_map(|state| State::try_from(u32::from_ne_bytes(*state)).ok())
                    .collect();
                client.is_fullscreen = states.contains(&State::Fullscreen);
                let floats = !client.is_fullscreen && !states.contains(&State::TiledLeft);
                let choose = |size: i32, usual: i32, cell: i32| match size {
                    0 => usual,
                    size if floats => (size / cell * cell).max(cell),
                    size => size,
                };
                if !client.is_fixed {
                    client.size = (
                        choose(width, SIZE.0, CELL.0),
                        choose(height, SIZE.1, CELL.1),
                    );
                }
            }
            xdg_toplevel::Event::Close => client.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<XdgSurface, ()> for Client {
    fn event(
        client: &mut Self,
        surface: &XdgSurface,
        event: xdg_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            client
                .viewport
                .set_destination(client.size.0, client.size.1);
            client.surface.attach(Some(&client.pixel), 0, 0);
            client.surface.damage(0, 0, i32::MAX, i32::MAX);
            client.surface.commit();
        }
    }
}

impl Dispatch<WlSeat, ()> for Client {
    fn event(
        client: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            // The old one is dead once a seat had no keyboard for a while.
            let has_keyboard = capabilities.contains(Capability::Keyboard);
            client.keyboard = has_keyboard.then(|| seat.get_keyboard(queue, ()));
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Client {
    fn event(
        client: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let result = match event {
            wl_keyboard::Event::Keymap { fd, size, .. } => {
                // Others read the same file, and share its position.
                let mut text = vec![0; size as usize];
                let read = File::from(fd).read_exact_at(&mut text, 0);
                client.keys = read_keymap(&String::from_utf8_lossy(&text));
                read
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(KeyState::Pressed),
                ..
            } => {
                // Keymaps count from 8, as X11 does.
                let key = client.keys.get(&(key + 8)).copied();
                key.map_or(Ok(()), |key| client.press(key))
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            eprintln!("window: {error}");
            client.closed = true;
        }
    }
}

delegate_noop!(Client: WlCompositor);
delegate_noop!(Client: ignore WlBuffer);
delegate_noop!(Client: WpSinglePixelBufferManagerV1);
delegate_noop!(Client: WpViewport);
delegate_noop!(Client: WpViewporter);
delegate_noop!(Client: ignore WlSurface);

fn main() -> Result<(), Box<dyn Error>> {
    let (mut app_id, mut color) = ("plain".to_owned(), 0x40_40_40);
    let (mut typed, mut is_fullscreen, mut is_fixed) = (None, false, false);
    let mut args = std::env::args().skip(1);
    while let Some(option) = args.next() {
        let mut value = || args.next().ok_or("window: a value is missing");
        match option.as_str() {
            "--app-id" => app_id = value()?,
            "--color" => color = u32::from_str_radix(&value()?, 16)?,
            "--typed" => {
                let file = OpenOptions::new().create(true).append(true).open(value()?);
                typed = Some(file?);
            }
            "--fullscreen" => is_fullscreen = true,
            "--fixed" => is_fixed = true,
            _ => return Err(format!("window: unknown option '{option}'").into()),
        }
    }
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Client>(&connection)?;
    let handle = queue.handle();
    let compositor: WlCompositor = globals.bind(&handle, 1..=4, ())?;
    let shell: XdgWmBase = globals.bind(&handle, 2..=2, ())?;
    let pixels: WpSinglePixelBufferManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let viewports: WpViewporter = globals.bind(&handle, 1..=1, ())?;
    let _seat: WlSeat = globals.bind(&handle, 1..=5, ())?;
    // From 8 bits for each channel to 32.
    let channel = |shift: u32| (color >> shift & 0xff) * 0x0101_0101;
    let (red, green, blue) = (channel(16), channel(8), channel(0));
    let surface = compositor.create_surface(&handle, ());
    let window = shell
        .get_xdg_surface(&surface, &handle, ())
        .get_toplevel(&handle, ());
    window.set_title(app_id.clone());
    window.set_app_id(app_id);
    if is_fixed {
        window.set_min_size(SIZE.0, SIZE.1);
        window.set_max_size(SIZE.0, SIZE.1);
    } else {
        window.set_min_size(2 * CELL.0, CELL.1);
    }
    if is_fullscreen {
        window.set_fullscreen(None);
    }
    // The compositor answers with a size before it wants to see anything.
    surface.commit();
    let mut client = Client {
        viewport: viewports.get_viewport(&surface, &handle, ()),
        pixel: pixels.create_u32_rgba_buffer(red, green, blue, u32::MAX, &handle, ()),
        surface,
        window,
        size: SIZE,
        is_fullscreen: false,
        is_fixed,
        closed: false,
        keyboard: None,
        keys: HashMap::new(),
        line: String::new(),
        typed,
    };
    while !client.closed {
        queue.blocking_dispatch(&mut client)?;
    }
    Ok(())
}
