//! Moves the mouse and presses its buttons, for tests. Usage: pointer WIDTH HEIGHT
//! STEP... with the size of the output, and steps such as `40,50`, `+left`, `-left`
//! and `wheel:2`, which scrolls down by two notches.

use std::error::Error;
use std::time::Duration;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_pointer::{Axis, AxisSource, ButtonState};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

const USAGE: &str = "usage: pointer WIDTH HEIGHT STEP...";
const BUTTONS: [(&str, u32); 3] = [("left", 0x110), ("right", 0x111), ("middle", 0x112)];

struct Mouse;

impl Dispatch<WlRegistry, GlobalListContents> for Mouse {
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

delegate_noop!(Mouse: ZwlrVirtualPointerManagerV1);
delegate_noop!(Mouse: ZwlrVirtualPointerV1);

#[allow(clippy::disallowed_methods, reason = "nothing waits for this")]
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let mut size = || args.next().and_then(|arg| arg.parse().ok()).ok_or(USAGE);
    let (width, height) = (size()?, size()?);
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Mouse>(&connection)?;
    let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&queue.handle(), 1..=1, ())?;
    let pointer = manager.create_virtual_pointer(None, &queue.handle(), ());
    let button = |name: &str| {
        let mut buttons = BUTTONS.iter();
        buttons
            .find(|(other, _)| *other == name)
            .map(|&(_, code)| code)
    };
    for step in args {
        if let Some(name) = step.strip_prefix('+') {
            pointer.button(0, button(name).ok_or(USAGE)?, ButtonState::Pressed);
        } else if let Some(name) = step.strip_prefix('-') {
            pointer.button(0, button(name).ok_or(USAGE)?, ButtonState::Released);
        } else if let Some(notches) = step.strip_prefix("wheel:") {
            let notches: i32 = notches.parse()?;
            pointer.axis_source(AxisSource::Wheel);
            let pixels = f64::from(notches) * 15.0;
            pointer.axis_discrete(0, Axis::VerticalScroll, pixels, notches);
        } else {
            let (x, y) = step.split_once(',').ok_or(USAGE)?;
            pointer.motion_absolute(0, x.parse()?, y.parse()?, width, height);
        }
        pointer.frame();
        queue.roundtrip(&mut Mouse)?;
        // The window manager has to take part before the next step.
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
