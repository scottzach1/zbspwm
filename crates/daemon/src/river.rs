//! Connects the core to river: its events go in, and the layout comes out.

use std::path::PathBuf;

use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
};
use zwm_core::{Color, Command, Effect, NodeId, Placement, Rect, State, Window};

use crate::protocol::window_management::river_node_v1::RiverNodeV1;
use crate::protocol::window_management::river_output_v1::{self, RiverOutputV1};
use crate::protocol::window_management::river_seat_v1::{self, Modifiers, RiverSeatV1};
use crate::protocol::window_management::river_window_manager_v1::{self, RiverWindowManagerV1};
use crate::protocol::window_management::river_window_v1::{
    self, Capabilities, Edges, RiverWindowV1,
};
use crate::protocol::xkb_bindings::river_xkb_binding_v1::{self, RiverXkbBindingV1};
use crate::protocol::xkb_bindings::river_xkb_bindings_v1::RiverXkbBindingsV1;
use crate::spawn::Children;

/// The versions in river 0.5.2.
const WINDOW_MANAGER_VERSION: u32 = 6;
const XKB_BINDINGS_VERSION: u32 = 3;
/// Alt+Return opens a terminal, until zwm reads sxhkdrc.
const RETURN_KEY: u32 = 0xff0d;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// River has not yet said whether it accepts zwm.
    Waiting,
    Refused,
    Running,
    Finished,
}

struct ManagedWindow {
    proxy: RiverWindowV1,
    render: RiverNodeV1,
    info: Window,
    /// Where the window is in the tree, once it is there.
    node: Option<NodeId>,
    proposed: Option<(i32, i32)>,
    closed: bool,
}

struct Output {
    proxy: RiverOutputV1,
    area: Rect,
    removed: bool,
}

struct Seat {
    proxy: RiverSeatV1,
    binding: Option<RiverXkbBindingV1>,
    enabled: bool,
    removed: bool,
}

pub struct River {
    queue: QueueHandle<Self>,
    manager: Option<RiverWindowManagerV1>,
    bindings: Option<RiverXkbBindingsV1>,
    status: Status,
    locked: bool,
    state: State,
    windows: Vec<ManagedWindow>,
    outputs: Vec<Output>,
    seats: Vec<Seat>,
    /// What the last manage sequence decided. Render sequences use this, because
    /// a command may have changed the state since, while windows have not.
    shown: Vec<Placement>,
    /// The focus river knows about. Outer `None` when that is uncertain.
    sent_focus: Option<Option<NodeId>>,
    /// Windows to close in the next manage sequence.
    closing: Vec<NodeId>,
    pub children: Children,
    socket: PathBuf,
}

impl River {
    pub fn new(queue: QueueHandle<Self>, socket: PathBuf) -> Self {
        Self {
            queue,
            manager: None,
            bindings: None,
            status: Status::Waiting,
            locked: false,
            state: State::default(),
            windows: Vec::new(),
            outputs: Vec::new(),
            seats: Vec::new(),
            shown: Vec::new(),
            sent_focus: None,
            closing: Vec::new(),
            children: Children::default(),
            socket,
        }
    }

    pub fn is_supported(&self) -> bool {
        self.manager.is_some() && self.bindings.is_some()
    }

    pub fn status(&self) -> Status {
        self.status
    }

    /// Runs a `bspc` command.
    pub fn command(&mut self, args: &[&str]) -> Result<String, String> {
        let command = Command::parse(args)?;
        if command == Command::Restart {
            return Err("wm: Restarting is not supported yet.\n".into());
        }
        let changes = !matches!(command, Command::QueryTree | Command::QueryNodes);
        let outcome = self.state.apply(command)?;
        let Some(manager) = &self.manager else {
            return Ok(outcome.reply);
        };
        match outcome.effect {
            Some(Effect::Close(node)) => self.closing.push(node),
            Some(Effect::Quit) => manager.exit_session(),
            Some(Effect::Restart) | None => {}
        }
        if changes {
            manager.manage_dirty();
        }
        Ok(outcome.reply)
    }

    fn window_mut(&mut self, proxy: &RiverWindowV1) -> Option<&mut ManagedWindow> {
        self.windows.iter_mut().find(|w| w.proxy == *proxy)
    }

    /// Records what a window says about itself.
    fn describe(&mut self, proxy: &RiverWindowV1, change: impl FnOnce(&mut Window)) {
        let Some(window) = self.window_mut(proxy) else {
            return;
        };
        change(&mut window.info);
        let (node, info) = (window.node, window.info.clone());
        if let Some(known) = node.and_then(|node| self.state.window_mut(node)) {
            *known = info;
        }
    }

    fn manage(&mut self) {
        let Some(manager) = self.manager.clone() else {
            return;
        };
        self.status = Status::Running;
        self.update_outputs();
        self.update_windows();
        self.update_seats();
        for node in std::mem::take(&mut self.closing) {
            if let Some(window) = self.windows.iter().find(|w| w.node == Some(node)) {
                window.proxy.close();
            }
        }
        self.shown = self.state.placements();
        for placement in &self.shown {
            let size = (placement.content.width, placement.content.height);
            let window = self.windows.iter_mut();
            if let Some(window) = window.into_iter().find(|w| w.node == Some(placement.node))
                && window.proposed != Some(size)
            {
                window.proxy.propose_dimensions(size.0, size.1);
                window.proposed = Some(size);
            }
        }
        self.update_focus();
        manager.manage_finish();
    }

    fn update_outputs(&mut self) {
        self.outputs.retain(|output| {
            if output.removed {
                output.proxy.destroy();
            }
            !output.removed
        });
        // One monitor for now. Without any, the last layout stays.
        if let Some(output) = self.outputs.first() {
            self.state.set_area(output.area);
        }
    }

    fn update_windows(&mut self) {
        let state = &mut self.state;
        self.windows.retain(|window| {
            if window.closed {
                if let Some(node) = window.node {
                    state.remove_window(node);
                }
                window.render.destroy();
                window.proxy.destroy();
            }
            !window.closed
        });
        // The split direction depends on the area, so wait until there is one.
        if self.outputs.is_empty() {
            return;
        }
        for window in self.windows.iter_mut().filter(|w| w.node.is_none()) {
            window.node = Some(state.add_window(window.info.clone()));
            window.proxy.use_ssd();
            window.proxy.set_tiled(Edges::all());
            window.proxy.set_capabilities(Capabilities::empty());
        }
    }

    fn update_seats(&mut self) {
        self.seats.retain(|seat| {
            if seat.removed {
                if let Some(binding) = &seat.binding {
                    binding.destroy();
                }
                seat.proxy.destroy();
            }
            !seat.removed
        });
        let Some(bindings) = &self.bindings else {
            return;
        };
        // River leaves bindings active on the lock screen, so turn them off.
        let enabled = !self.locked;
        for seat in &mut self.seats {
            let binding = seat.binding.get_or_insert_with(|| {
                bindings.get_xkb_binding(&seat.proxy, RETURN_KEY, Modifiers::Mod1, &self.queue, ())
            });
            if seat.enabled != enabled {
                if enabled {
                    binding.enable();
                } else {
                    binding.disable();
                }
                seat.enabled = enabled;
            }
        }
    }

    fn update_focus(&mut self) {
        let focused = self.state.focused();
        if self.locked || self.sent_focus == Some(focused) {
            return;
        }
        let window = self
            .windows
            .iter()
            .find(|w| focused.is_some() && w.node == focused);
        for seat in &self.seats {
            match window {
                Some(window) => seat.proxy.focus_window(&window.proxy),
                None => seat.proxy.clear_focus(),
            }
        }
        self.sent_focus = Some(focused);
    }

    fn render(&self) {
        let Some(manager) = &self.manager else { return };
        for placement in &self.shown {
            let window = self.windows.iter();
            let Some(window) = window.into_iter().find(|w| w.node == Some(placement.node)) else {
                continue;
            };
            let Rect {
                x,
                y,
                width,
                height,
            } = placement.content;
            let Color { r, g, b } = placement.color;
            let full = |channel: u8| u32::from_ne_bytes([channel; 4]);
            window.render.set_position(x, y);
            // An application may draw more than it was given.
            window.proxy.set_content_clip_box(0, 0, width, height);
            window.proxy.set_borders(
                Edges::all(),
                placement.border,
                full(r),
                full(g),
                full(b),
                u32::MAX,
            );
        }
        manager.render_finish();
    }
}

impl Dispatch<WlRegistry, ()> for River {
    fn event(
        river: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        if interface == RiverWindowManagerV1::interface().name && version >= WINDOW_MANAGER_VERSION
        {
            river.manager = Some(registry.bind(name, WINDOW_MANAGER_VERSION, queue, ()));
        } else if interface == RiverXkbBindingsV1::interface().name
            && version >= XKB_BINDINGS_VERSION
        {
            river.bindings = Some(registry.bind(name, XKB_BINDINGS_VERSION, queue, ()));
        }
    }
}

impl Dispatch<RiverWindowManagerV1, ()> for River {
    fn event(
        river: &mut Self,
        _: &RiverWindowManagerV1,
        event: river_window_manager_v1::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        use river_window_manager_v1::Event;
        match event {
            Event::Unavailable => river.status = Status::Refused,
            Event::Finished => river.status = Status::Finished,
            Event::ManageStart => river.manage(),
            Event::RenderStart => river.render(),
            Event::SessionLocked => river.locked = true,
            Event::SessionUnlocked => {
                river.locked = false;
                river.sent_focus = None;
            }
            Event::Window { id } => river.windows.push(ManagedWindow {
                render: id.get_node(queue, ()),
                proxy: id,
                info: Window::default(),
                node: None,
                proposed: None,
                closed: false,
            }),
            Event::Output { id } => river.outputs.push(Output {
                proxy: id,
                area: Rect::default(),
                removed: false,
            }),
            Event::Seat { id } => {
                river.seats.push(Seat {
                    proxy: id,
                    binding: None,
                    enabled: false,
                    removed: false,
                });
                river.sent_focus = None;
            }
        }
    }

    event_created_child!(River, RiverWindowManagerV1, [
        river_window_manager_v1::EVT_WINDOW_OPCODE => (RiverWindowV1, ()),
        river_window_manager_v1::EVT_OUTPUT_OPCODE => (RiverOutputV1, ()),
        river_window_manager_v1::EVT_SEAT_OPCODE => (RiverSeatV1, ()),
    ]);
}

impl Dispatch<RiverWindowV1, ()> for River {
    fn event(
        river: &mut Self,
        proxy: &RiverWindowV1,
        event: river_window_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_window_v1::Event;
        match event {
            Event::Closed => {
                if let Some(window) = river.window_mut(proxy) {
                    window.closed = true;
                }
            }
            Event::AppId { app_id } => {
                river.describe(proxy, |w| w.app_id = app_id.unwrap_or_default());
            }
            Event::Title { title } => {
                river.describe(proxy, |w| w.title = title.unwrap_or_default());
            }
            Event::Identifier { identifier } => {
                river.describe(proxy, |w| w.identifier = identifier);
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverOutputV1, ()> for River {
    fn event(
        river: &mut Self,
        proxy: &RiverOutputV1,
        event: river_output_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_output_v1::Event;
        let Some(output) = river.outputs.iter_mut().find(|o| o.proxy == *proxy) else {
            return;
        };
        match event {
            Event::Removed => output.removed = true,
            Event::Position { x, y } => (output.area.x, output.area.y) = (x, y),
            Event::Dimensions { width, height } => {
                (output.area.width, output.area.height) = (width, height);
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverSeatV1, ()> for River {
    fn event(
        river: &mut Self,
        proxy: &RiverSeatV1,
        event: river_seat_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_seat_v1::Event;
        match event {
            Event::Removed => {
                if let Some(seat) = river.seats.iter_mut().find(|s| s.proxy == *proxy) {
                    seat.removed = true;
                }
            }
            // A click, or the same by touch or pen.
            Event::WindowInteraction { window } => {
                if let Some(node) = river.window_mut(&window).and_then(|w| w.node) {
                    river.state.focus(node);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverXkbBindingV1, ()> for River {
    fn event(
        river: &mut Self,
        _: &RiverXkbBindingV1,
        event: river_xkb_binding_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // The key may have been on its way when the session locked.
        if matches!(event, river_xkb_binding_v1::Event::Pressed) && !river.locked {
            let terminal = std::env::var("TERMINAL").unwrap_or_else(|_| "foot".into());
            river.children.start(&terminal, &river.socket);
        }
    }
}

delegate_noop!(River: RiverNodeV1);
delegate_noop!(River: RiverXkbBindingsV1);
