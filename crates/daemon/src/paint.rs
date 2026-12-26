//! Colours places on screen, below the floating windows.

use wayland_client::QueueHandle;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use zbspwm_core::{Color, Rect};

use crate::protocol::window_management::river_node_v1::RiverNodeV1;
use crate::protocol::window_management::river_shell_surface_v1::RiverShellSurfaceV1;
use crate::protocol::window_management::river_window_manager_v1::RiverWindowManagerV1;
use crate::river::River;

/// What it needs from river. Without one of them nothing is coloured.
#[derive(Default)]
pub struct Painter {
    pub compositor: Option<WlCompositor>,
    pub pixels: Option<WpSinglePixelBufferManagerV1>,
    pub viewporter: Option<WpViewporter>,
    places: Vec<Place>,
}

/// One pixel, stretched over a place.
struct Place {
    surface: WlSurface,
    viewport: WpViewport,
    role: RiverShellSurfaceV1,
    node: RiverNodeV1,
    painted: Option<(Rect, Color)>,
}

impl Place {
    fn destroy(self) {
        self.node.destroy();
        self.role.destroy();
        self.viewport.destroy();
        self.surface.destroy();
    }
}

impl Painter {
    /// Colours exactly these places, in a render sequence.
    pub fn paint(
        &mut self,
        (places, color): &(Vec<Rect>, Color),
        manager: &RiverWindowManagerV1,
        queue: &QueueHandle<River>,
    ) {
        let (Some(compositor), Some(pixels), Some(viewporter)) =
            (&self.compositor, &self.pixels, &self.viewporter)
        else {
            return;
        };
        while self.places.len() > places.len() {
            self.places.pop().into_iter().for_each(Place::destroy);
        }
        while self.places.len() < places.len() {
            let surface = compositor.create_surface(queue, ());
            // Clicks go to the window below.
            let nothing = compositor.create_region(queue, ());
            surface.set_input_region(Some(&nothing));
            nothing.destroy();
            let role = manager.get_shell_surface(&surface, queue, ());
            self.places.push(Place {
                viewport: viewporter.get_viewport(&surface, queue, ()),
                node: role.get_node(queue, ()),
                role,
                surface,
                painted: None,
            });
        }
        for (place, &rect) in self.places.iter_mut().zip(places) {
            if place.painted.replace((rect, *color)) == Some((rect, *color)) {
                continue;
            }
            let full = |channel: u8| u32::from_ne_bytes([channel; 4]);
            let Color { r, g, b } = *color;
            let pixel =
                pixels.create_u32_rgba_buffer(full(r), full(g), full(b), u32::MAX, queue, ());
            place.surface.attach(Some(&pixel), 0, 0);
            place.surface.damage_buffer(0, 0, 1, 1);
            place.viewport.set_destination(rect.width, rect.height);
            place.node.set_position(rect.x, rect.y);
            // Together with the windows.
            place.role.sync_next_commit();
            place.surface.commit();
            pixel.destroy();
        }
    }

    /// Where the places are in river's stack.
    pub fn nodes(&self) -> impl Iterator<Item = &RiverNodeV1> {
        self.places.iter().map(|place| &place.node)
    }
}
