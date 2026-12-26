//! Clicks at a position on the first output, for tests. Usage: click X Y WIDTH HEIGHT
//! where the last two are the size of the output.

use std::error::Error;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_pointer::ButtonState;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

const LEFT_BUTTON: u32 = 0x110;

struct Clicker;

impl Dispatch<WlRegistry, GlobalListContents> for Clicker {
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

delegate_noop!(Clicker: ZwlrVirtualPointerManagerV1);
delegate_noop!(Clicker: ZwlrVirtualPointerV1);

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<u32> = std::env::args()
        .skip(1)
        .map(|arg| arg.parse())
        .collect::<Result<_, _>>()?;
    let [x, y, width, height] = args[..] else {
        return Err("usage: click X Y WIDTH HEIGHT".into());
    };
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Clicker>(&connection)?;
    let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&queue.handle(), 1..=1, ())?;
    let pointer = manager.create_virtual_pointer(None, &queue.handle(), ());
    pointer.motion_absolute(0, x, y, width, height);
    pointer.frame();
    for state in [ButtonState::Pressed, ButtonState::Released] {
        pointer.button(0, LEFT_BUTTON, state);
        pointer.frame();
    }
    queue.roundtrip(&mut Clicker)?;
    Ok(())
}
