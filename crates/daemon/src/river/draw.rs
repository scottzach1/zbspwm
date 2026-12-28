//! Puts the windows on screen, at once or smoothly.

use std::time::{Duration, Instant};

use zbspwm_core::{Colored, Layer, Mode, Placement, Rect};

use super::River;
use crate::motion::Glide;
use crate::protocol::window_management::river_node_v1::RiverNodeV1;

/// How often monitors show a new picture, in thousandths of a hertz.
const USUAL_REFRESH: i32 = 60_000;

/// More pictures than this are not worth the work.
const MAX_REFRESH: i32 = 500_000;

/// A picture that is this late ends all motions. River waits 100 ms in each sequence
/// for a window that hangs, which leaves too few pictures.
const TOO_LATE: Duration = Duration::from_millis(80);

impl River {
    /// Sends the windows to their places, which they reach over several pictures.
    /// `before` is what was on screen until now.
    pub(super) fn move_windows(&mut self, is_dragging: bool, before: (&[Placement], &[Colored])) {
        let now = Instant::now();
        let monitors = self.state.monitors().iter();
        let view: Vec<_> = monitors.map(|m| (m.id, m.shown, m.area)).collect();
        let is_same_view = view == self.view;
        if !is_same_view {
            let is_smooth = !is_dragging && self.state.config().desktop_animation_duration > 0;
            self.start_slides(&view, before, is_smooth, now);
        }
        self.view = view;
        self.note_sliding();
        // What the pointer moves stays with it.
        let is_smooth = is_same_view && !is_dragging && self.state.config().animation_duration > 0;
        for window in &mut self.windows {
            let mut shown = self.shown.iter();
            let Some(placement) = shown.find(|p| window.node == Some(p.node)) else {
                window.glide = None;
                continue;
            };
            let target = placement.content;
            // River places those that fill an output, and others choose their size.
            let is_full =
                placement.mode == Mode::Fullscreen || window.mode == Some(Mode::Fullscreen);
            let has_size = |rect: Rect| rect.width > 0 && rect.height > 0;
            let can_move = is_smooth && !is_full && has_size(target);
            window.glide = Some(match window.glide {
                Some(glide) if is_same_view && glide.target() == target => glide,
                Some(mut glide) if can_move && has_size(glide.target()) => {
                    glide.go_to(target, now);
                    glide
                }
                None if can_move => match self.state.opening_side(placement.node) {
                    Some(origin) => Glide::opening(origin, target),
                    None => Glide::at(target),
                },
                _ => Glide::at(target),
            });
        }
        let is_same_count = self.colored_glides.len() == self.colored.len();
        if is_smooth && is_same_count {
            for (glide, colored) in self.colored_glides.iter_mut().zip(&self.colored) {
                glide.go_to(colored.rect, now);
            }
        } else {
            let glides = self.colored.iter().map(|colored| Glide::at(colored.rect));
            self.colored_glides = glides.collect();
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
        let Some(manager) = self.manager.clone() else {
            return;
        };
        self.check_answers();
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
        let time = |ms: u32| Duration::from_millis(if is_late { 0 } else { ms.into() });
        let slide_duration = time(self.state.config().desktop_animation_duration);
        let (mut is_moving, mut has_arrived) = self.go_on_sliding(now, slide_duration);
        let duration = time(duration);
        let mut draw = |glide: &mut Glide| {
            let was_moving = glide.is_moving();
            let rect = glide.draw(now, duration);
            is_moving |= glide.is_moving();
            has_arrived |= was_moving && !glide.is_moving();
            rect
        };
        let places = self.colored_glides.iter_mut().map(&mut draw);
        let colored = self.colored.iter().zip(places);
        let colored: Vec<_> = colored
            .map(|(colored, rect)| Colored { rect, ..*colored })
            .collect();
        let colored = self.slide_colored(colored);
        self.painter.paint(&colored, &manager, &self.queue);
        self.stack(colored.len());
        for at in 0..self.windows.len() {
            let node = self.windows[at].node;
            let mut shown = self.shown.iter();
            let placement = shown.find(|p| node == Some(p.node)).copied();
            let placement = placement.map(|p| (p, self.slide_of(p.node)));
            let leaving = || self.leaving(node?).map(|(p, slide)| (p, Some(slide)));
            let placement = placement.or_else(leaving);
            let window = &mut self.windows[at];
            let was_visible = window.visible.replace(placement.is_some());
            if was_visible != window.visible {
                match placement {
                    Some(_) => window.proxy.show(),
                    None => window.proxy.hide(),
                }
            }
            // The others are on another desktop, or without a place yet.
            let Some((placement, slide)) = placement else {
                continue;
            };
            let glide = window.glide.get_or_insert(Glide::at(placement.content));
            // The window has just chosen its size.
            if glide.target() != placement.content {
                *glide = Glide::at(placement.content);
            }
            let rect = draw(glide);
            window.draw(&placement, rect, slide);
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

    /// Puts windows and coloured places above each other in the right order.
    fn stack(&mut self, colored: usize) {
        let nodes = |shown: &[Placement]| shown.iter().map(|p| Some(p.node)).collect();
        let is_tiled = |p: &Placement| matches!(p.mode, Mode::Tiled | Mode::PseudoTiled);
        // Those in the highest layer are above everything else.
        let is_low = |p: &Placement| is_tiled(p) && p.layer != Layer::Above;
        let tiled = self.shown.iter().rposition(is_low).map_or(0, |at| at + 1);
        let mut stacked: Vec<_> = nodes(&self.shown[..tiled]);
        // One for each, so that a new one counts as a change.
        stacked.extend(std::iter::repeat_n(None, colored));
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
    }
}
