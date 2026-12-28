//! What river and Wayland tell. Most of it is only noted, and used in the manage
//! sequence that follows.

use std::collections::BTreeMap;
use std::os::fd::AsFd;
use std::time::Instant;

use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use zbspwm_core::{Rect, Window};
use zbspwm_hotkeys::Key;

use super::seat::{LayerFocus, Pointer, REPEAT_DELAY, Seat};
use super::strip::Mouse;
use super::window::ManagedWindow;
use super::{Global, Output, River, Status};
use crate::process::{self, Process};
use crate::protocol::layer_shell::river_layer_shell_output_v1::{self, RiverLayerShellOutputV1};
use crate::protocol::layer_shell::river_layer_shell_seat_v1::{self, RiverLayerShellSeatV1};
use crate::protocol::layer_shell::river_layer_shell_v1::RiverLayerShellV1;
use crate::protocol::window_management::river_node_v1::RiverNodeV1;
use crate::protocol::window_management::river_output_v1::{self, RiverOutputV1};
use crate::protocol::window_management::river_pointer_binding_v1::{self, RiverPointerBindingV1};
use crate::protocol::window_management::river_seat_v1::{self, RiverSeatV1};
use crate::protocol::window_management::river_shell_surface_v1::RiverShellSurfaceV1;
use crate::protocol::window_management::river_window_manager_v1::{self, RiverWindowManagerV1};
use crate::protocol::window_management::river_window_v1::{self, RiverWindowV1};
use crate::protocol::xkb_bindings::river_xkb_binding_v1::{self, RiverXkbBindingV1};
use crate::protocol::xkb_bindings::river_xkb_bindings_seat_v1::{self, RiverXkbBindingsSeatV1};
use crate::protocol::xkb_bindings::river_xkb_bindings_v1::RiverXkbBindingsV1;

/// The versions in river 0.5.2.
const WINDOW_MANAGER_VERSION: u32 = 6;
const XKB_BINDINGS_VERSION: u32 = 3;
const LAYER_SHELL_VERSION: u32 = 1;

/// The first one that tells of parts of a notch of a wheel.
const SEAT_VERSION: u32 = 8;

/// The window manager that only stops.
struct Probe;

impl Dispatch<WlRegistry, ()> for River {
    fn event(
        river: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let (name, interface, version) = match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => (name, interface, version),
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(global) = river.globals.remove(&name) {
                    global.proxy.release();
                } else if let Some(mouse) = river.mice.remove(&name) {
                    mouse.destroy();
                }
                return;
            }
            _ => return,
        };
        if interface == RiverWindowManagerV1::interface().name && version >= WINDOW_MANAGER_VERSION
        {
            // River only tells about a lock once, even if nobody listens. It starts
            // over when a window manager stops, so let one do that first. Both go
            // in one message, and river has nothing to say in between.
            let probe: RiverWindowManagerV1 =
                registry.bind(name, WINDOW_MANAGER_VERSION, queue, Probe);
            probe.stop();
            river.manager = Some(registry.bind(name, WINDOW_MANAGER_VERSION, queue, ()));
        } else if interface == RiverXkbBindingsV1::interface().name
            && version >= XKB_BINDINGS_VERSION
        {
            river.bindings = Some(registry.bind(name, XKB_BINDINGS_VERSION, queue, ()));
        } else if interface == RiverLayerShellV1::interface().name && version >= LAYER_SHELL_VERSION
        {
            river.layer_shell = Some(registry.bind(name, LAYER_SHELL_VERSION, queue, ()));
        } else if interface == WlOutput::interface().name && version >= 4 {
            let proxy = registry.bind(name, 4, queue, name);
            river.globals.insert(
                name,
                Global {
                    proxy,
                    name: None,
                    refresh: 0,
                },
            );
        } else if interface == WlSeat::interface().name && version >= SEAT_VERSION {
            let seat = registry.bind(name, SEAT_VERSION, queue, name);
            river.mice.insert(name, Mouse::new(seat));
        } else if interface == WpCursorShapeManagerV1::interface().name {
            river.cursor_shapes = Some(registry.bind(name, 1, queue, ()));
        } else if interface == WlCompositor::interface().name && version >= 4 {
            river.painter.compositor = Some(registry.bind(name, 4, queue, ()));
        } else if interface == WpSinglePixelBufferManagerV1::interface().name {
            river.painter.pixels = Some(registry.bind(name, 1, queue, ()));
        } else if interface == WpViewporter::interface().name {
            river.painter.viewporter = Some(registry.bind(name, 1, queue, ()));
        }
    }
}

impl Dispatch<RiverWindowManagerV1, Probe> for River {
    fn event(
        _: &mut Self,
        probe: &RiverWindowManagerV1,
        event: river_window_manager_v1::Event,
        _: &Probe,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_window_manager_v1::Event;
        // The second one is told about another window manager too.
        if matches!(event, Event::Finished | Event::Unavailable) {
            probe.destroy();
        }
    }

    event_created_child!(River, RiverWindowManagerV1, [
        river_window_manager_v1::EVT_WINDOW_OPCODE => (RiverWindowV1, ()),
        river_window_manager_v1::EVT_OUTPUT_OPCODE => (RiverOutputV1, ()),
        river_window_manager_v1::EVT_SEAT_OPCODE => (RiverSeatV1, ()),
    ]);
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
            Event::SessionLocked => {
                (river.locked, river.lock_reported) = (true, true);
                river.abort_chain();
                river.repeats = None;
            }
            Event::SessionUnlocked => river.locked = false,
            Event::Window { id } => river.windows.push(ManagedWindow {
                render: id.get_node(queue, ()),
                proxy: id,
                info: Window::default(),
                node: None,
                process: None,
                proposed: None,
                bounds: None,
                size: None,
                late: 0,
                odd_size: false,
                answered: false,
                mode: None,
                filled: None,
                wants_fullscreen: None,
                has_parent: false,
                visible: None,
                glide: None,
                refused: false,
                closed: false,
            }),
            Event::Output { id } => {
                let shell = river.layer_shell.as_ref();
                river.outputs.push(Output {
                    layers: shell.map(|shell| shell.get_output(&id, queue, id.clone())),
                    proxy: id,
                    area: Rect::default(),
                    free_area: None,
                    global: None,
                    removed: false,
                });
            }
            Event::Seat { id } => {
                let shell = river.layer_shell.as_ref();
                river.seats.push(Seat {
                    layers: shell.map(|shell| shell.get_seat(&id, queue, id.clone())),
                    layer_focus: LayerFocus::None,
                    is_free: true,
                    focused: None,
                    chosen: false,
                    proxy: id,
                    keys: None,
                    bindings: BTreeMap::new(),
                    // An earlier zbspwm may have asked for it and not undone it.
                    eats_next: true,
                    pointer: Pointer::default(),
                    removed: false,
                });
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
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_window_v1::Event;
        match event {
            Event::Closed => {
                if let Some(window) = river.window_mut(proxy) {
                    window.closed = true;
                }
            }
            Event::Dimensions { width, height } => river.resized(proxy, width, height),
            Event::FullscreenRequested { .. } => {
                if let Some(window) = river.window_mut(proxy) {
                    window.wants_fullscreen = Some(true);
                }
            }
            Event::ExitFullscreenRequested => {
                if let Some(window) = river.window_mut(proxy) {
                    window.wants_fullscreen = Some(false);
                }
            }
            Event::Parent { parent } => {
                if let Some(window) = river.window_mut(proxy) {
                    window.has_parent = parent.is_some();
                }
            }
            Event::DimensionsHint {
                min_width,
                min_height,
                max_width,
                max_height,
            } => {
                river.describe(proxy, |w| {
                    w.min_size = (min_width, min_height);
                    w.max_size = (max_width, max_height);
                });
                if let Some(window) = river.window(proxy)
                    && let Some(node) = window.node
                {
                    river.note_limits(&window.info, node);
                }
            }
            Event::AppId { app_id } => {
                river.describe(proxy, |w| w.app_id = app_id.unwrap_or_default());
            }
            Event::Title { title } => {
                river.describe(proxy, |w| w.title = title.unwrap_or_default());
            }
            Event::UnreliablePid { unreliable_pid } => {
                if let Some(window) = river.window_mut(proxy) {
                    window.process = process::spared(connection.as_fd())
                        .and_then(|spared| Process::find(unreliable_pid, spared));
                }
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
            Event::WlOutput { name } => output.global = Some(name),
            Event::Position { x, y } => (output.area.x, output.area.y) = (x, y),
            Event::Dimensions { width, height } => {
                (output.area.width, output.area.height) = (width, height);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, u32> for River {
    fn event(
        river: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(global) = river.globals.get_mut(global) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => {
                global.name = Some(name);
                // River does not start a sequence for it.
                if let Some(manager) = &river.manager {
                    manager.manage_dirty();
                }
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                refresh,
                ..
            } if flags.contains(wl_output::Mode::Current) => global.refresh = refresh,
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
        if matches!(event, Event::WindowInteraction { .. }) {
            river.prove_unlocked();
        }
        let Some(seat) = river.seats.iter_mut().find(|s| s.proxy == *proxy) else {
            return;
        };
        let pointer = &mut seat.pointer;
        match event {
            Event::Removed => seat.removed = true,
            Event::PointerEnter { window } => {
                pointer.window = Some(window);
                pointer.entered = true;
            }
            Event::PointerLeave => pointer.window = None,
            Event::PointerPosition { x, y } => {
                // The first one after a start is no movement.
                pointer.moved = pointer.position.replace((x, y)).is_some();
            }
            Event::OpDelta { dx, dy } => {
                if let Some(dragged) = &mut pointer.dragged {
                    dragged.distance = (dx, dy);
                }
            }
            Event::OpRelease => {
                if let Some(dragged) = &mut pointer.dragged {
                    dragged.released = true;
                }
            }
            // A click, or the same by touch or pen.
            Event::WindowInteraction { window } => {
                let mut windows = river.windows.iter();
                let node = windows.find(|w| w.proxy == window).and_then(|w| w.node);
                // Not one on a desktop that slides away, which would bring it back.
                let node = node.filter(|node| river.state.is_on_screen(*node));
                let can_focus = river.state.config().click_to_focus;
                // A bar or launcher may have the keyboard instead of the focused window.
                seat.chosen |= can_focus || node.is_some() && node == river.state.focused();
                if let Some(node) = node.filter(|_| can_focus) {
                    river.state.focus(node);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverLayerShellOutputV1, RiverOutputV1> for River {
    fn event(
        river: &mut Self,
        _: &RiverLayerShellOutputV1,
        event: river_layer_shell_output_v1::Event,
        proxy: &RiverOutputV1,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let river_layer_shell_output_v1::Event::NonExclusiveArea {
            x,
            y,
            width,
            height,
        } = event;
        if let Some(output) = river.outputs.iter_mut().find(|o| o.proxy == *proxy) {
            output.free_area = Some(Rect::new(x, y, width, height));
        }
    }
}

impl Dispatch<RiverLayerShellSeatV1, RiverSeatV1> for River {
    fn event(
        river: &mut Self,
        _: &RiverLayerShellSeatV1,
        event: river_layer_shell_seat_v1::Event,
        proxy: &RiverSeatV1,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_layer_shell_seat_v1::Event;
        if let Some(seat) = river.seats.iter_mut().find(|s| s.proxy == *proxy) {
            seat.layer_focus = match event {
                Event::FocusExclusive => LayerFocus::Exclusive,
                Event::FocusNonExclusive => LayerFocus::Shared,
                Event::FocusNone => LayerFocus::None,
            };
        }
    }
}

impl Dispatch<RiverPointerBindingV1, (RiverSeatV1, usize)> for River {
    fn event(
        river: &mut Self,
        _: &RiverPointerBindingV1,
        event: river_pointer_binding_v1::Event,
        (proxy, button): &(RiverSeatV1, usize),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // River says itself when all buttons are released.
        if matches!(event, river_pointer_binding_v1::Event::Pressed)
            && let Some(seat) = river.seats.iter_mut().find(|s| s.proxy == *proxy)
        {
            seat.pointer.pressed = Some(*button);
        }
    }
}

impl Dispatch<RiverPointerBindingV1, Key> for River {
    fn event(
        river: &mut Self,
        _: &RiverPointerBindingV1,
        event: river_pointer_binding_v1::Event,
        key: &Key,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_pointer_binding_v1::Event;
        // Buttons do not repeat.
        match event {
            Event::Pressed => river.key(*key, false),
            Event::Released => river.key(*key, true),
        };
    }
}

impl Dispatch<RiverXkbBindingV1, Key> for River {
    fn event(
        river: &mut Self,
        _: &RiverXkbBindingV1,
        event: river_xkb_binding_v1::Event,
        key: &Key,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_xkb_binding_v1::Event;
        match event {
            Event::Pressed => {
                let next = Instant::now() + REPEAT_DELAY;
                river.repeats = river.key(*key, false).then_some((*key, next));
            }
            Event::StopRepeat => river.stop_repeat(*key),
            Event::Released => {
                river.stop_repeat(*key);
                river.key(*key, true);
            }
        }
    }
}

impl Dispatch<RiverXkbBindingsSeatV1, ()> for River {
    fn event(
        river: &mut Self,
        _: &RiverXkbBindingsSeatV1,
        event: river_xkb_bindings_seat_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, river_xkb_bindings_seat_v1::Event::AteUnboundKey) {
            river.abort_chain();
        }
    }
}

delegate_noop!(River: RiverNodeV1);
delegate_noop!(River: RiverShellSurfaceV1);
delegate_noop!(River: WlCompositor);
delegate_noop!(River: WlRegion);
delegate_noop!(River: WpSinglePixelBufferManagerV1);
delegate_noop!(River: WpViewporter);
delegate_noop!(River: WpViewport);
// Nothing depends on when river lets go of a pixel, or on the outputs it is on.
delegate_noop!(River: ignore WlBuffer);
delegate_noop!(River: ignore WlSurface);
delegate_noop!(River: RiverXkbBindingsV1);
delegate_noop!(River: RiverLayerShellV1);
