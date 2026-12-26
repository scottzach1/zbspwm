//! Opens COUNT windows at once and closes those that it is asked to. The others stay
//! until its input closes. All they show is one pixel.

use std::error::Error;
use std::os::fd::AsFd;

use rustix::event::{PollFd, PollFlags, poll};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use wayland_protocols::xdg::shell::client::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::client::xdg_toplevel::{self, XdgToplevel};
use wayland_protocols::xdg::shell::client::xdg_wm_base::{self, XdgWmBase};

/// The pixel that they show.
struct Crowd(WlBuffer);

impl Dispatch<WlRegistry, GlobalListContents> for Crowd {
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

impl Dispatch<XdgWmBase, ()> for Crowd {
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

impl Dispatch<XdgSurface, WlSurface> for Crowd {
    fn event(
        crowd: &mut Self,
        role: &XdgSurface,
        event: xdg_surface::Event,
        surface: &WlSurface,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            role.ack_configure(serial);
            surface.attach(Some(&crowd.0), 0, 0);
            surface.commit();
        }
    }
}

impl Dispatch<XdgToplevel, (XdgSurface, WlSurface)> for Crowd {
    fn event(
        _: &mut Self,
        window: &XdgToplevel,
        event: xdg_toplevel::Event,
        (role, surface): &(XdgSurface, WlSurface),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, xdg_toplevel::Event::Close) {
            println!("closed");
            window.destroy();
            role.destroy();
            surface.destroy();
        }
    }
}

delegate_noop!(Crowd: WlCompositor);
delegate_noop!(Crowd: ignore WlBuffer);
delegate_noop!(Crowd: WpSinglePixelBufferManagerV1);
delegate_noop!(Crowd: ignore WlSurface);

fn main() -> Result<(), Box<dyn Error>> {
    let count = std::env::args().nth(1).and_then(|count| count.parse().ok());
    let count: usize = count.ok_or("usage: crowd COUNT")?;
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Crowd>(&connection)?;
    let handle = queue.handle();
    let compositor: WlCompositor = globals.bind(&handle, 1..=4, ())?;
    let shell: XdgWmBase = globals.bind(&handle, 1..=2, ())?;
    let pixels: WpSinglePixelBufferManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let pixel = pixels.create_u32_rgba_buffer(u32::MAX, u32::MAX, u32::MAX, u32::MAX, &handle, ());
    let mut crowd = Crowd(pixel);
    for _ in 0..count {
        let surface = compositor.create_surface(&handle, ());
        let role = shell.get_xdg_surface(&surface, &handle, surface.clone());
        let window = role.get_toplevel(&handle, (role.clone(), surface.clone()));
        window.set_app_id("crowd".into());
        surface.commit();
    }
    let stdin = std::io::stdin();
    loop {
        queue.flush()?;
        let Some(events) = queue.prepare_read() else {
            queue.dispatch_pending(&mut crowd)?;
            continue;
        };
        let mut fds = [
            PollFd::from_borrowed_fd(events.connection_fd(), PollFlags::IN),
            PollFd::from_borrowed_fd(stdin.as_fd(), PollFlags::IN),
        ];
        poll(&mut fds, None)?;
        let is_over = !fds[1].revents().is_empty();
        if is_over {
            return Ok(());
        }
        events.read()?;
        queue.dispatch_pending(&mut crowd)?;
    }
}
