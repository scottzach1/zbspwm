//! Puts the windows on screen, at once or smoothly.

use std::time::{Duration, Instant};

use zbspwm_core::{Color, Layer, Mode, Placement, Rect};

use super::River;
use crate::motion::Place;
use crate::protocol::window_management::river_node_v1::RiverNodeV1;
use crate::protocol::window_management::river_window_v1::Edges;

/// How often monitors show a new picture, in thousandths of a hertz.
const USUAL_REFRESH: i32 = 60_000;

/// More pictures than this are not worth the work.
const MAX_REFRESH: i32 = 500_000;

/// A picture that is this late ends all motions. River waits 100 ms in each sequence
/// for a window that hangs, which leaves too few pictures.
const TOO_LATE: Duration = Duration::from_millis(80);

impl River {
    /// Sends the windows to their places, which they reach over several pictures.
    pub(super) fn move_windows(&mut self, is_dragging: bool) {
        let now = Instant::now();
        let monitors = self.state.monitors().iter();
        let view: Vec<_> = monitors.map(|m| (m.shown, m.area)).collect();
        let is_same_view = std::mem::replace(&mut self.view, view) == self.view;
        // What the pointer moves stays with it.
        let is_smooth = is_same_view && !is_dragging && self.state.config().animation_duration > 0;
        for window in &mut self.windows {
            let mut shown = self.shown.iter();
            let Some(placement) = shown.find(|p| window.node == Some(p.node)) else {
                window.place = None;
                continue;
            };
            let target = placement.content;
            // River places those that fill an output, and others choose their size.
            let is_full =
                placement.mode == Mode::Fullscreen || window.mode == Some(Mode::Fullscreen);
            let has_size = |rect: Rect| rect.width > 0 && rect.height > 0;
            let can_move = is_smooth && !is_full && has_size(target);
            window.place = Some(match window.place {
                Some(place) if is_same_view && place.target() == target => place,
                Some(mut place) if can_move && has_size(place.target()) => {
                    place.go_to(target, now);
                    place
                }
                None if can_move => match self.state.opening_side(placement.node) {
                    Some(origin) => Place::opening(origin, target),
                    None => Place::at(target),
                },
                _ => Place::at(target),
            });
        }
        let is_same_count = self.colored_places.len() == self.colored.len();
        if is_smooth && is_same_count {
            for (place, (target, _)) in self.colored_places.iter_mut().zip(&self.colored) {
                place.go_to(*target, now);
            }
        } else {
            let places = self.colored.iter().map(|(target, _)| Place::at(*target));
            self.colored_places = places.collect();
        }
    }

    /// Chooses when to draw the next picture while something moves.
    fn plan_frame(&mut self, now: Instant) {
        let rates = self.globals.values().map(|global| global.refresh);
        let rate = rates.max().filter(|rate| *rate > 0);
        let rate = rate.unwrap_or(USUAL_REFRESH).min(MAX_REFRESH);
        let interval = Duration::from_secs_f64(1000.0 / f64::from(rate));
        // Counted from the last one, so that the time it took does not add up.
        let next = self.next_frame.map(|last| last + interval);
        self.next_frame = Some(next.filter(|next| *next > now).unwrap_or(now + interval));
    }

    pub(super) fn render(&mut self) {
        let Some(manager) = &self.manager else { return };
        if self.is_waiting() {
            manager.render_finish();
            (self.next_frame, self.frame_is_due) = (None, false);
            return;
        }
        let now = Instant::now();
        let duration = self.state.config().animation_duration;
        let is_late = self
            .next_frame
            .is_some_and(|planned| now.saturating_duration_since(planned) > TOO_LATE);
        let duration = if is_late {
            Duration::ZERO
        } else {
            Duration::from_millis(duration.into())
        };
        let (mut is_moving, mut has_arrived) = (false, false);
        let mut draw = |place: &mut Place| {
            let was_moving = place.is_moving();
            let rect = place.draw(now, duration);
            is_moving |= place.is_moving();
            has_arrived |= was_moving && !place.is_moving();
            rect
        };
        let places = self.colored_places.iter_mut().map(&mut draw);
        let colors = self.colored.iter().map(|(_, color)| *color);
        let colored: Vec<_> = places.zip(colors).collect();
        self.painter.paint(&colored, manager, &self.queue);
        let nodes = |shown: &[Placement]| shown.iter().map(|p| Some(p.node)).collect();
        let is_tiled = |p: &Placement| matches!(p.mode, Mode::Tiled | Mode::PseudoTiled);
        // Those in the highest layer are above everything else.
        let is_low = |p: &Placement| is_tiled(p) && p.layer != Layer::Above;
        let tiled = self.shown.iter().rposition(is_low).map_or(0, |at| at + 1);
        let mut stacked: Vec<_> = nodes(&self.shown[..tiled]);
        // One for each, so that a new one counts as a change.
        stacked.extend(self.colored.iter().map(|_| None));
        stacked.extend(nodes(&self.shown[tiled..]));
        if stacked != self.stacked {
            let mut places = self.painter.nodes();
            for node in &stacked {
                if node.is_none() {
                    places.next().into_iter().for_each(RiverNodeV1::place_top);
                } else if let Some(window) = self.windows.iter().find(|w| w.node == *node) {
                    window.render.place_top();
                }
            }
            self.stacked = stacked;
        }
        for window in &mut self.windows {
            let mut shown = self.shown.iter();
            let placement = shown.find(|p| window.node == Some(p.node));
            let was_visible = window.visible.replace(placement.is_some());
            if was_visible != window.visible {
                match placement {
                    Some(_) => window.proxy.show(),
                    None => window.proxy.hide(),
                }
            }
            // The others are on another desktop, or without a place yet.
            let Some(placement) = placement else { continue };
            let place = window.place.get_or_insert(Place::at(placement.content));
            // The window has just chosen its size.
            if place.target() != placement.content {
                *place = Place::at(placement.content);
            }
            let Rect {
                x,
                y,
                width,
                height,
            } = draw(place);
            let Color { r, g, b } = placement.color;
            let full = |channel: u8| u32::from_ne_bytes([channel; 4]);
            window.render.set_position(x, y);
            // An application may draw more than it was given. Zeros end the
            // clipping, for a window that decides itself.
            let (width, height) = match placement.mode {
                Mode::Floating => (0, 0),
                _ => (width, height),
            };
            window.proxy.set_content_clip_box(0, 0, width, height);
            window.proxy.set_borders(
                Edges::all(),
                placement.border,
                full(r),
                full(g),
                full(b),
                u32::MAX,
            );
        }
        manager.render_finish();
        // Windows that get smaller are only told now.
        if has_arrived {
            manager.manage_dirty();
        }
        // An early picture, because something else happened, leaves the plan as it is.
        let is_planned = self.next_frame.is_some() && !self.frame_is_due;
        if !is_moving {
            self.next_frame = None;
        } else if !is_planned {
            self.plan_frame(now);
        }
        self.frame_is_due = false;
    }
}
