//! Opens a window, a dialog of it and a window with a fixed size until its input
//! closes. All they show is one pixel.

use std::error::Error;
use std::io::Read;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use wayland_protocols::xdg::shell::client::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;

struct Client;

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

impl Dispatch<XdgSurface, ()> for Client {
    fn event(
        _: &mut Self,
        surface: &XdgSurface,
        event: xdg_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
        }
    }
}

delegate_noop!(Client: WlCompositor);
delegate_noop!(Client: ignore WlBuffer);
delegate_noop!(Client: WpSinglePixelBufferManagerV1);
delegate_noop!(Client: ignore WlSurface);
delegate_noop!(Client: ignore XdgWmBase);
delegate_noop!(Client: ignore XdgToplevel);

fn main() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Client>(&connection)?;
    let handle = queue.handle();
    let compositor: WlCompositor = globals.bind(&handle, 1..=4, ())?;
    let shell: XdgWmBase = globals.bind(&handle, 1..=2, ())?;
    let pixels: WpSinglePixelBufferManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let pixel = pixels.create_u32_rgba_buffer(u32::MAX, u32::MAX, u32::MAX, u32::MAX, &handle, ());
    let mut parent = None;
    for name in ["parent", "dialog", "fixed"] {
        let surface = compositor.create_surface(&handle, ());
        let window = shell
            .get_xdg_surface(&surface, &handle, ())
            .get_toplevel(&handle, ());
        window.set_app_id(name.into());
        match name {
            "dialog" => window.set_parent(parent.as_ref()),
            "fixed" => {
                window.set_min_size(300, 200);
                window.set_max_size(300, 200);
            }
            _ => {}
        }
        surface.commit();
        // The compositor answers with a size before it wants to see anything.
        queue.blocking_dispatch(&mut Client)?;
        surface.attach(Some(&pixel), 0, 0);
        surface.commit();
        queue.roundtrip(&mut Client)?;
        parent.get_or_insert(window);
    }
    std::io::stdin().read_to_end(&mut Vec::new())?;
    Ok(())
}
