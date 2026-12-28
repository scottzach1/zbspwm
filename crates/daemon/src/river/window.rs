//! The windows of river, and how they get into the tree.

use std::collections::BTreeSet;

use zbspwm_core::{Mode, NodeId, Placement, Rect, Window, Wishes};

use super::{Output, River};
use crate::log;
use crate::motion::Glide;
use crate::paint::channels;
use crate::process::Process;
use crate::protocol::window_management::river_node_v1::RiverNodeV1;
use crate::protocol::window_management::river_output_v1::RiverOutputV1;
use crate::protocol::window_management::river_window_v1::{Capabilities, Edges, RiverWindowV1};

pub(super) struct ManagedWindow {
    pub(super) proxy: RiverWindowV1,
    pub(super) render: RiverNodeV1,
    pub(super) info: Window,
    /// Where the window is in the tree, once it is there.
    pub(super) node: Option<NodeId>,
    pub(super) process: Option<Process>,
    pub(super) proposed: Option<(i32, i32)>,
    /// The largest size it was told to choose, or zeros for any.
    pub(super) bounds: Option<(i32, i32)>,
    /// The size it had last.
    pub(super) size: Option<(i32, i32)>,
    /// How often river may have waited for it in vain.
    pub(super) late: u32,
    /// The log already says that it has another size than the proposed one.
    pub(super) odd_size: bool,
    /// Whether the window has reported a size since that proposal.
    pub(super) answered: bool,
    /// What the window was last told. Unknown at first, like `visible`.
    pub(super) mode: Option<Mode>,
    /// The output that river fills with it.
    pub(super) filled: Option<RiverOutputV1>,
    /// The window asked to become fullscreen, or to stop.
    pub(super) wants_fullscreen: Option<bool>,
    /// It belongs to another window, as a dialog does.
    pub(super) has_parent: bool,
    /// Unknown at first, because an earlier zbspwm may have hidden it.
    pub(super) visible: Option<bool>,
    /// While it is on screen.
    pub(super) glide: Option<Glide>,
    /// There was no room for it, so it was asked to close. It stays hidden if it
    /// does not.
    pub(super) refused: bool,
    pub(super) closed: bool,
}

impl ManagedWindow {
    fn prepare(&self) {
        self.proxy.use_ssd();
        self.proxy.set_capabilities(Capabilities::Fullscreen);
    }

    /// Puts it in its place, which may be on the way to where it belongs. While its
    /// desktop slides, it is that much further to the right, and only on its monitor.
    pub(super) fn draw(&self, placement: &Placement, place: Rect, slide: Option<(i32, Rect)>) {
        let (offset, area) = slide.unwrap_or_default();
        let place = Rect {
            x: place.x + offset,
            ..place
        };
        let [r, g, b] = channels(placement.color);
        self.render.set_position(place.x, place.y);
        // Zeros end this one too.
        let (x, y) = match slide {
            Some(_) => (area.x - place.x, area.y - place.y),
            None => (0, 0),
        };
        self.proxy.set_clip_box(x, y, area.width, area.height);
        // An application may draw more than it was given. Zeros end the
        // clipping, for a window that decides itself.
        let (width, height) = match placement.mode {
            Mode::Floating => (0, 0),
            _ => (place.width, place.height),
        };
        self.proxy.set_content_clip_box(0, 0, width, height);
        self.proxy
            .set_borders(Edges::all(), placement.border, r, g, b, u32::MAX);
    }

    /// Tells the window how it is shown, and proposes a size. River shows nothing
    /// else on an output that it fills, so one with others above it only gets the
    /// same place and size. Returns what is new to the window.
    fn inform(
        &mut self,
        placement: &Placement,
        output: &Output,
        is_top: bool,
    ) -> Vec<&'static str> {
        let mut told = Vec::new();
        let area = output.area;
        let old = self.mode.replace(placement.mode);
        let is_filling = placement.mode == Mode::Fullscreen && is_top;
        let filled = is_filling.then(|| output.proxy.clone());
        // An earlier zbspwm may have left it fullscreen.
        if filled != self.filled || (old.is_none() && filled.is_none()) {
            if let Some(output) = &filled {
                self.proxy.fullscreen(output);
            } else {
                self.proxy.exit_fullscreen();
                self.proposed = None;
            }
            if filled != self.filled {
                told.push("fullscreen");
            }
            self.filled = filled;
        }
        if old != Some(placement.mode) {
            told.push("mode");
            let is_floating = placement.mode == Mode::Floating;
            let edges = if is_floating {
                Edges::empty()
            } else {
                Edges::all()
            };
            self.proxy.set_tiled(edges);
            if placement.mode == Mode::Fullscreen {
                self.proxy.inform_fullscreen();
            } else if matches!(old, None | Some(Mode::Fullscreen)) {
                self.proxy.inform_not_fullscreen();
            }
        }
        // For the size that a floating window chooses itself.
        let border = 2 * placement.border;
        let bounds = match placement.mode {
            Mode::Floating => ((area.width - border).max(0), (area.height - border).max(0)),
            _ => (0, 0),
        };
        if self.bounds.replace(bounds) != Some(bounds) {
            self.proxy.set_dimension_bounds(bounds.0, bounds.1);
            told.push("largest size");
        }
        // River chooses the size of one that fills an output.
        let mut size = (placement.content.width, placement.content.height);
        // What a window draws cannot shrink with it, so it is cut off on the way.
        if placement.mode == Mode::Tiled
            && self.glide.is_some_and(|glide| glide.is_moving())
            && let Some((width, height)) = self.proposed
        {
            size = (size.0.max(width), size.1.max(height));
        }
        if !is_filling && self.proposed != Some(size) {
            self.proxy.propose_dimensions(size.0, size.1);
            self.proposed = Some(size);
            self.answered = false;
            told.push("size");
        }
        told
    }
}

impl River {
    pub(super) fn window(&self, proxy: &RiverWindowV1) -> Option<&ManagedWindow> {
        self.windows.iter().find(|w| w.proxy == *proxy)
    }

    pub(super) fn window_mut(&mut self, proxy: &RiverWindowV1) -> Option<&mut ManagedWindow> {
        self.windows.iter_mut().find(|w| w.proxy == *proxy)
    }

    /// Records what a window says about itself.
    pub(super) fn describe(&mut self, proxy: &RiverWindowV1, change: impl FnOnce(&mut Window)) {
        let Some(window) = self.window_mut(proxy) else {
            return;
        };
        change(&mut window.info);
        let (node, info) = (window.node, window.info.clone());
        if let Some(known) = node.and_then(|node| self.state.window_mut(node)) {
            *known = info;
        }
    }

    pub(super) fn inform_windows(&mut self) {
        let (globals, outputs) = (&self.globals, &self.outputs);
        let monitors = self.state.monitors();
        let output_of = |id| {
            let screen = &monitors.iter().find(|monitor| monitor.id == id)?.screen;
            outputs.iter().find(|output| {
                let global = output.global.and_then(|global| globals.get(&global));
                global.is_some_and(|global| global.name.as_ref() == Some(screen))
            })
        };
        // From the top, to know which have others above them.
        let mut used = BTreeSet::new();
        let mut told = Vec::new();
        for placement in self.shown.iter().rev() {
            let monitor = self.state.monitor_of(placement.node);
            let is_top = used.insert(monitor);
            let output = monitor.and_then(output_of);
            let mut windows = self.windows.iter_mut();
            let window = windows.find(|w| w.node == Some(placement.node));
            if let Some((window, output)) = window.zip(output) {
                let new = window.inform(placement, output, is_top);
                told.extend(new.into_iter().map(|change| (placement.node, change)));
            }
        }
        if let Some(output) = output_of(self.state.focused_monitor())
            && self.default_output.as_ref() != Some(&output.proxy)
            && let Some(layers) = &output.layers
        {
            layers.set_default();
            self.default_output = Some(output.proxy.clone());
        }
        for (node, change) in told {
            self.note_told(node, change);
        }
    }

    /// Notes the size of a window, which chooses it itself when it starts to
    /// float, and may change it later.
    pub(super) fn resized(&mut self, proxy: &RiverWindowV1, width: i32, height: i32) {
        let Some(window) = self.windows.iter_mut().find(|w| w.proxy == *proxy) else {
            return;
        };
        window.size = Some((width, height));
        let is_answer = !std::mem::replace(&mut window.answered, true);
        let chooses = window.proposed == Some((0, 0));
        // Some only take sizes such as whole lines, which is no choice.
        if window.proposed == Some((width, height)) || (is_answer && !chooses) {
            return;
        }
        let mut shown = self.shown.iter_mut();
        let Some(shown) = shown.find(|p| window.node == Some(p.node)) else {
            return;
        };
        if !matches!(shown.mode, Mode::Floating | Mode::PseudoTiled) {
            return;
        }
        self.state.set_size(shown.node, width, height);
        self.unsaved = true;
        // So that this render sequence already has the right place.
        let new = self.state.placement(shown.node);
        if new.mode == shown.mode && (new.content.width, new.content.height) == (width, height) {
            *shown = new;
            window.proposed = Some((width, height));
        } else if let Some(manager) = &self.manager {
            manager.manage_dirty();
        }
    }

    pub(super) fn update_windows(&mut self) {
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
        if std::mem::take(&mut self.restored) {
            self.match_windows();
        }
        // The split direction depends on the area, so wait until there is one.
        if self.outputs.is_empty() || self.is_waiting() {
            return;
        }
        let state = &mut self.state;
        let is_new = |window: &&mut ManagedWindow| window.node.is_none() && !window.refused;
        for window in self.windows.iter_mut().filter(is_new) {
            if state.is_full() {
                log::warning(format_args!(
                    "there are too many windows, so a new one has to close"
                ));
                window.refused = true;
                // River keeps the request to itself until the window has a size.
                window.proxy.propose_dimensions(0, 0);
                window.proxy.close();
                continue;
            }
            let Window {
                min_size, max_size, ..
            } = window.info;
            let is_fixed = min_size.0 > 0 && min_size.1 > 0 && min_size == max_size;
            let wishes = Wishes {
                floating: window.has_parent || is_fixed,
                fullscreen: window.wants_fullscreen.take() == Some(true),
            };
            log::debug(|| {
                let rules = state.rules_for(&window.info).map(|(_, rule)| rule.effect());
                let (app_id, rules) = (&window.info.app_id, rules.collect::<Vec<_>>());
                format!("{app_id:?} opens, with {wishes:?} and rules {rules:?}")
            });
            window.node = Some(state.open_window(window.info.clone(), wishes));
            window.prepare();
        }
        for window in &mut self.windows {
            if let Some((node, wanted)) = window.node.zip(window.wants_fullscreen.take()) {
                state.set_fullscreen(node, wanted);
            }
        }
    }

    /// Finds the windows of a saved state again, and forgets those that are gone.
    fn match_windows(&mut self) {
        let saved: Vec<_> = self.state.tree().windows().map(|(id, _)| id).collect();
        for window in &mut self.windows {
            window.node = self.state.find_window(&window.info.identifier);
            if let Some(known) = window.node.and_then(|node| self.state.window_mut(node)) {
                *known = window.info.clone();
                window.prepare();
            }
        }
        for node in saved {
            if self.windows.iter().all(|w| w.node != Some(node)) {
                self.state.remove_window(node);
            }
        }
    }
}
