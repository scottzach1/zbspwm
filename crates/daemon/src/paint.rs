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

/// Red, green and blue as river takes them, over the whole range of a number.
pub fn channels(Color { r, g, b }: Color) -> [u32; 3] {
    [r, g, b].map(|channel| u32::from_ne_bytes([channel; 4]))
}

/// What it needs from river. Without one of them nothing is coloured.
#[derive(Default)]
pub struct Painter {
    pub compositor: Option<WlCompositor>,
    pub pixels: Option<WpSinglePixelBufferManagerV1>,
    pub viewporter: Option<WpViewporter>,
    patches: Vec<Patch>,
}

/// One pixel, stretched over a place.
struct Patch {
    surface: WlSurface,
    viewport: WpViewport,
    role: RiverShellSurfaceV1,
    node: RiverNodeV1,
    painted: Option<(Rect, Color)>,
}

impl Patch {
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
        places: &[(Rect, Color)],
        manager: &RiverWindowManagerV1,
        queue: &QueueHandle<River>,
    ) {
        let (Some(compositor), Some(pixels), Some(viewporter)) =
            (&self.compositor, &self.pixels, &self.viewporter)
        else {
            return;
        };
        while self.patches.len() > places.len() {
            self.patches.pop().into_iter().for_each(Patch::destroy);
        }
        while self.patches.len() < places.len() {
            let surface = compositor.create_surface(queue, ());
            // Clicks go to the window below.
            let nothing = compositor.create_region(queue, ());
            surface.set_input_region(Some(&nothing));
            nothing.destroy();
            let role = manager.get_shell_surface(&surface, queue, ());
            self.patches.push(Patch {
                viewport: viewporter.get_viewport(&surface, queue, ()),
                node: role.get_node(queue, ()),
                role,
                surface,
                painted: None,
            });
        }
        for (patch, &(rect, color)) in self.patches.iter_mut().zip(places) {
            if patch.painted.replace((rect, color)) == Some((rect, color)) {
                continue;
            }
            let [r, g, b] = channels(color);
            let pixel = pixels.create_u32_rgba_buffer(r, g, b, u32::MAX, queue, ());
            patch.surface.attach(Some(&pixel), 0, 0);
            patch.surface.damage_buffer(0, 0, 1, 1);
            patch.viewport.set_destination(rect.width, rect.height);
            patch.node.set_position(rect.x, rect.y);
            // Together with the windows.
            patch.role.sync_next_commit();
            patch.surface.commit();
            pixel.destroy();
        }
    }

    /// Where the places are in river's stack.
    pub fn nodes(&self) -> impl Iterator<Item = &RiverNodeV1> {
        self.patches.iter().map(|patch| &patch.node)
    }
}
