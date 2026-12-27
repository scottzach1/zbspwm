//! The mouse on the strips above tabs. River sends it there as to any surface.

use wayland_client::protocol::wl_pointer::{self, Axis, ButtonState, WlPointer};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;

use super::{River, Status};

/// The left button, as Linux numbers it.
const LEFT: u32 = 0x110;

/// How Wayland counts one notch of a wheel. Some wheels send parts of it.
const NOTCH: f64 = 120.0;

/// How far two fingers move on a touchpad for the same, in pixels.
const SWIPE: f64 = 40.0;

/// What the mouse of a seat does on the strips.
pub(super) struct Mouse {
    seat: WlSeat,
    /// For as long as the seat has a mouse.
    pointer: Option<WlPointer>,
    /// The part of a strip below it.
    over: Option<WlSurface>,
    /// In parts of a notch, and not enough for a tab yet.
    scrolled: f64,
    /// What a wheel has scrolled since the last frame, in the same parts.
    wheel: Option<f64>,
    /// And how far in pixels, which only counts without a wheel.
    pixels: f64,
}

impl Mouse {
    pub(super) fn new(seat: WlSeat) -> Self {
        Self {
            seat,
            pointer: None,
            over: None,
            scrolled: 0.0,
            wheel: None,
            pixels: 0.0,
        }
    }

    fn move_to(&mut self, surface: Option<WlSurface>) {
        self.over = surface;
        self.forget_scroll();
    }

    fn forget_scroll(&mut self) {
        (self.scrolled, self.wheel, self.pixels) = (0.0, None, 0.0);
    }

    /// How many tabs to go on after a frame, or back if it is negative.
    fn take_steps(&mut self) -> i32 {
        let pixels = std::mem::take(&mut self.pixels);
        let wheel = self.wheel.take();
        self.scrolled += wheel.unwrap_or(pixels / SWIPE * NOTCH);
        let steps = (self.scrolled / NOTCH) as i32;
        self.scrolled %= NOTCH;
        steps
    }

    pub(super) fn destroy(self) {
        if let Some(pointer) = self.pointer {
            pointer.release();
        }
        self.seat.release();
    }
}

impl River {
    /// Focuses the tab whose part of the strip the mouse is on, or the one that is so
    /// many steps from the tab on screen.
    fn choose_tab(&mut self, seat: u32, steps: Option<i32>) {
        // The lock screen covers the strips, so this is as good as a click on a window.
        self.prove_unlocked();
        if self.locked || self.status != Status::Running {
            return;
        }
        let over = self.mice.get(&seat).and_then(|mouse| mouse.over.as_ref());
        let Some(tab) = over.and_then(|surface| self.painter.tab_of(surface)) else {
            return;
        };
        let tab = match steps {
            Some(steps) => self.state.tab_after(tab, steps),
            None => Some(tab),
        };
        if let Some(tab) = tab {
            self.state.focus(tab);
            self.seats.iter_mut().for_each(|s| s.chosen = true);
            if let Some(manager) = &self.manager {
                manager.manage_dirty();
            }
        }
    }
}

impl Dispatch<WlSeat, u32> for River {
    fn event(
        river: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        name: &u32,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        let Some(mouse) = river.mice.get_mut(name) else {
            return;
        };
        let has_pointer = capabilities.contains(Capability::Pointer);
        if has_pointer && mouse.pointer.is_none() {
            mouse.pointer = Some(seat.get_pointer(queue, *name));
        } else if !has_pointer && let Some(pointer) = mouse.pointer.take() {
            pointer.release();
            mouse.move_to(None);
        }
    }
}

impl Dispatch<WlPointer, u32> for River {
    fn event(
        river: &mut Self,
        pointer: &WlPointer,
        event: wl_pointer::Event,
        name: &u32,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event;
        let Some(mouse) = river.mice.get_mut(name) else {
            return;
        };
        match event {
            Event::Enter {
                serial, surface, ..
            } => {
                mouse.move_to(Some(surface));
                // Or it keeps the one of the window that it comes from.
                if let Some(shapes) = &river.cursor_shapes {
                    let device = shapes.get_pointer(pointer, queue, ());
                    device.set_shape(serial, Shape::Default);
                    device.destroy();
                }
            }
            Event::Leave { .. } => mouse.move_to(None),
            Event::Button {
                button: LEFT,
                state: WEnum::Value(ButtonState::Pressed),
                ..
            } => river.choose_tab(*name, None),
            Event::AxisValue120 { value120, .. } => {
                let wheel = mouse.wheel.unwrap_or_default();
                mouse.wheel = Some(wheel + f64::from(value120));
            }
            Event::Axis {
                axis: WEnum::Value(Axis::VerticalScroll | Axis::HorizontalScroll),
                value,
                ..
            } => mouse.pixels += value,
            // The fingers left the touchpad.
            Event::AxisStop { .. } => mouse.forget_scroll(),
            Event::Frame => {
                let steps = mouse.take_steps();
                if steps != 0 {
                    river.choose_tab(*name, Some(steps));
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(River: WpCursorShapeManagerV1);
delegate_noop!(River: WpCursorShapeDeviceV1);
