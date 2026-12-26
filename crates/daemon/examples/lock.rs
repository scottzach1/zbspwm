//! Locks the session until its input closes, to test zbspwm on the lock screen.

use std::error::Error;
use std::io::Read;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_v1::{
    Event, ExtSessionLockV1,
};

struct Locker {
    /// River's answer.
    locked: Option<bool>,
}

impl Dispatch<ExtSessionLockV1, ()> for Locker {
    fn event(
        locker: &mut Self,
        _: &ExtSessionLockV1,
        event: Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        locker.locked = Some(matches!(event, Event::Locked));
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Locker {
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

delegate_noop!(Locker: ExtSessionLockManagerV1);

fn main() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Locker>(&connection)?;
    let manager: ExtSessionLockManagerV1 = globals.bind(&queue.handle(), 1..=1, ())?;
    let lock = manager.lock(&queue.handle(), ());
    let mut locker = Locker { locked: None };
    while locker.locked.is_none() {
        queue.blocking_dispatch(&mut locker)?;
    }
    if locker.locked == Some(false) {
        return Err("the lock was refused".into());
    }
    println!("locked");
    std::io::stdin().read_to_end(&mut Vec::new())?;
    lock.unlock_and_destroy();
    queue.roundtrip(&mut locker)?;
    println!("unlocked");
    Ok(())
}
