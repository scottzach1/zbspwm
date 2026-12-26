//! Shows a bar of 30 pixels at the top until its input closes, to test the layer
//! shell. It wants the keyboard as its argument says: `shared` or `exclusive`.
//! Prints `open` at first and `typed` for every key.

use std::error::Error;
use std::os::fd::AsFd;

use rustix::event::{PollFd, PollFlags, poll};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_keyboard::{self, KeyState, WlKeyboard};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
    Layer, ZwlrLayerShellV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

const HEIGHT: u32 = 30;

#[derive(Default)]
struct Bar {
    keyboard: Option<WlKeyboard>,
    closed: bool,
}

impl Dispatch<WlRegistry, GlobalListContents> for Bar {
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

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Bar {
    fn event(
        bar: &mut Self,
        surface: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => surface.ack_configure(serial),
            _ => bar.closed = true,
        }
    }
}

impl Dispatch<WlSeat, ()> for Bar {
    fn event(
        bar: &mut Self,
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
            bar.keyboard = has_keyboard.then(|| seat.get_keyboard(queue, ()));
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Bar {
    fn event(
        _: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            state: WEnum::Value(KeyState::Pressed),
            ..
        } = event
        {
            println!("typed");
        }
    }
}

delegate_noop!(Bar: WlCompositor);
delegate_noop!(Bar: ignore WlBuffer);
delegate_noop!(Bar: ignore WlSurface);
delegate_noop!(Bar: WpSinglePixelBufferManagerV1);
delegate_noop!(Bar: ZwlrLayerShellV1);

fn main() -> Result<(), Box<dyn Error>> {
    let keyboard = match std::env::args().nth(1).as_deref() {
        Some("shared") => KeyboardInteractivity::OnDemand,
        Some("exclusive") => KeyboardInteractivity::Exclusive,
        _ => return Err("usage: bar shared|exclusive".into()),
    };
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Bar>(&connection)?;
    let handle = queue.handle();
    let compositor: WlCompositor = globals.bind(&handle, 1..=4, ())?;
    let shell: ZwlrLayerShellV1 = globals.bind(&handle, 4..=4, ())?;
    let pixels: WpSinglePixelBufferManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let _seat: WlSeat = globals.bind(&handle, 1..=5, ())?;
    let pixel = pixels.create_u32_rgba_buffer(u32::MAX, u32::MAX, u32::MAX, u32::MAX, &handle, ());
    let surface = compositor.create_surface(&handle, ());
    let layer = shell.get_layer_surface(&surface, None, Layer::Top, "bar".into(), &handle, ());
    layer.set_size(0, HEIGHT);
    layer.set_anchor(Anchor::Top | Anchor::Left | Anchor::Right);
    layer.set_exclusive_zone(HEIGHT as i32);
    layer.set_keyboard_interactivity(keyboard);
    surface.commit();
    let mut bar = Bar::default();
    // The compositor answers with a size before it wants to see anything.
    queue.roundtrip(&mut bar)?;
    surface.attach(Some(&pixel), 0, 0);
    surface.commit();
    queue.roundtrip(&mut bar)?;
    println!("open");
    while !bar.closed {
        queue.dispatch_pending(&mut bar)?;
        connection.flush()?;
        let Some(events) = queue.prepare_read() else {
            continue;
        };
        let (input, socket) = (std::io::stdin(), connection.as_fd());
        let mut fds = [
            PollFd::new(&input, PollFlags::IN),
            PollFd::new(&socket, PollFlags::IN),
        ];
        poll(&mut fds, None)?;
        // Nothing is ever written to its input.
        if !fds[0].revents().is_empty() {
            return Ok(());
        }
        if !fds[1].revents().is_empty() {
            events.read()?;
        }
    }
    Err("river closed the bar".into())
}
