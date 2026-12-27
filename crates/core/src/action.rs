//! What `bspc node` does to a node.

use crate::rule::Pattern;
use crate::{Axis, Direction, Effect, Flag, Mode, NodeAction, NodeId, Place, Rect, State};

impl State {
    /// The layout has to be worked out after hiding.
    fn set_flag(&mut self, id: NodeId, flag: Flag, value: bool) {
        let Some(desktop) = self.tree.desktop_of(id) else {
            return;
        };
        if self.tree.has_flag(id, flag) == value {
            return;
        }
        if flag == Flag::Sticky && !self.is_active(desktop) {
            let to = self.place_on(self.desktop(desktop).monitor);
            self.transfer(id, to, false);
        }
        let ids = match flag {
            Flag::Hidden => self.tree.leaves_below(id),
            _ => vec![id],
        };
        for id in ids {
            if let Some(node) = self.tree.get_mut(id) {
                node.flags.set(flag, value);
            }
        }
        if flag == Flag::Hidden {
            if let Some(root) = self.tree.root(desktop) {
                self.tree.drop_presels(root);
            }
            let focus = self.desktop(desktop).focus;
            if focus.is_none_or(|focus| self.tree.contains(id, focus)) {
                if desktop == self.shown() {
                    self.lose_focus(focus);
                }
                self.desktop_mut(desktop).focus = None;
                self.refocus(desktop, None);
            }
        }
    }

    /// Hides the windows that fit if one of them is on the focused desktop. Otherwise brings
    /// all of them there and focuses the top one. Returns whether it shows them.
    pub(crate) fn toggle_scratchpad(&mut self, pattern: &Pattern) -> Result<bool, String> {
        let fits = |id: &NodeId| self.tree.window(*id).is_some_and(|w| pattern.matches(w));
        let ids: Vec<_> = self.stack.iter().copied().filter(fits).collect();
        let Some(&top) = ids.last() else {
            return Err("scratchpad: There is no such window.\n".into());
        };
        let shown = Some(self.shown());
        let is_here = |&id: &NodeId| self.tree.desktop_of(id) == shown;
        let show = !ids
            .iter()
            .any(|id| is_here(id) && !self.tree.is_hidden(*id));
        for &id in &ids {
            if show && self.tree.desktop_of(id) != shown {
                self.transfer(id, self.here(), false);
            }
            self.set_flag(id, Flag::Hidden, !show);
        }
        if show {
            ids.iter().for_each(|&id| self.restack(id, true));
            self.focus(top);
        }
        self.arrange();
        Ok(show)
    }

    /// Returns false if nothing changes. The layout has to be worked out after it.
    pub(crate) fn set_mode(&mut self, id: NodeId, mode: Mode) -> bool {
        let Some(desktop) = self.tree.desktop_of(id) else {
            return false;
        };
        if self.tree.window(id).is_none() {
            return false;
        }
        let Some(node) = self.tree.get_mut(id).filter(|n| n.shape.mode != mode) else {
            return false;
        };
        let was_tiled = node.shape.is_tiled();
        node.shape.last = node.shape.mode;
        node.shape.mode = mode;
        let is_tiled = node.shape.is_tiled();
        if was_tiled && is_tiled {
            return true;
        }
        node.presel = None;
        let has_focus = self.desktop(desktop).focus == Some(id);
        if !was_tiled && has_focus {
            self.uncover(desktop, id);
        }
        self.restack(id, has_focus);
        // Others were placed while this one was not in its layer yet, which
        // bspwm does not repair.
        self.sort_stack();
        true
    }

    /// Makes a window fullscreen or not, when it asks for it itself.
    pub fn set_fullscreen(&mut self, id: NodeId, value: bool) {
        let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
        let mode = if value { Mode::Fullscreen } else { shape.last };
        if value != (shape.mode == Mode::Fullscreen) && self.set_mode(id, mode) {
            self.arrange();
        }
    }

    /// Where a window goes when it floats, from the corner of its border.
    pub fn set_floating(&mut self, id: NodeId, rect: Rect) {
        if let Some(node) = self.tree.get_mut(id) {
            node.shape.floating = Some(rect.clamp_to_window());
            node.shape.is_centered = false;
        }
    }

    /// Notes the size that a window chose for floating.
    pub fn set_size(&mut self, id: NodeId, width: i32, height: i32) {
        let Some(shape) = self.tree.get(id).map(|node| node.shape) else {
            return;
        };
        let frame = self.frame(id);
        let is_limited = |old: Rect| (old.width, old.height) != (frame.width, frame.height);
        // In a small place a window cannot say how large it wants to float.
        if shape.mode == Mode::PseudoTiled && shape.floating.is_some_and(is_limited) {
            return;
        }
        let is_centered = shape.floating.is_none() || shape.is_centered;
        let (x, y) = match shape.floating {
            Some(old) if !is_centered => (old.x, old.y),
            _ => {
                let border = shape.border.unwrap_or(self.config.border_width);
                let area = self.area_for(id);
                let middle = |start: i32, length: i32, size: i32| {
                    start + (length - size).max(0) / 2 - border
                };
                (
                    middle(area.x, area.width, width),
                    middle(area.y, area.height, height),
                )
            }
        };
        self.set_floating(id, Rect::new(x, y, width, height));
        if let Some(node) = self.tree.get_mut(id) {
            node.shape.is_centered = is_centered;
        }
    }

    /// Runs one action. Returns whether the layout has to be worked out again.
    pub(crate) fn act(
        &mut self,
        id: Option<NodeId>,
        from: Place,
        action: &NodeAction,
        effect: &mut Option<Effect>,
    ) -> Result<bool, String> {
        // bspc reports what cannot be done with an empty failure.
        let find = |selector| self.select(selector, from).ok_or_else(String::new);
        let find_node = |selector| find(selector)?.node.ok_or_else(String::new);
        // The only one that works without a target, on an empty desktop.
        if let NodeAction::Focus(Some(selector)) = action {
            let done = self.focus(find_node(selector)?);
            return done.then_some(false).ok_or_else(String::new);
        }
        if let NodeAction::Activate(Some(selector)) = action {
            let done = self.activate_node(find_node(selector)?);
            return done.then_some(false).ok_or_else(String::new);
        }
        // Also on an empty desktop.
        if matches!(action, NodeAction::InsertReceptacle) {
            let to = id.map_or(Some(from), |id| self.place_of(id));
            let done = to.is_some_and(|to| self.insert_receptacle(to));
            return done.then_some(true).ok_or_else(String::new);
        }
        // An earlier action may have dissolved the split.
        let id = id.filter(|&id| self.tree.get(id).is_some());
        let id = id.ok_or_else(String::new)?;
        match *action {
            NodeAction::Tab(ref to) => {
                let to = find(to)?;
                return self.tab(id, to).then_some(false).ok_or_else(String::new);
            }
            NodeAction::Untab => {
                return self.untab(id).then_some(false).ok_or_else(String::new);
            }
            NodeAction::Focus(_) => {
                let done = self.focus(id);
                return done.then_some(false).ok_or_else(String::new);
            }
            NodeAction::Activate(_) => {
                let done = self.activate_node(id);
                return done.then_some(false).ok_or_else(String::new);
            }
            NodeAction::SetLayer(layer) => {
                let done = self.set_layer(id, layer);
                return done.then_some(false).ok_or_else(String::new);
            }
            // Handled above.
            NodeAction::InsertReceptacle => return Ok(false),
            NodeAction::Swap { ref with, follow } => {
                let other = find_node(with)?;
                let done = self.swap(id, other, follow);
                return done.then_some(false).ok_or_else(String::new);
            }
            NodeAction::MoveTo { ref to, follow } => {
                let to = find(to)?;
                let done = self.move_to(id, to, follow);
                return done.then_some(false).ok_or_else(String::new);
            }
            NodeAction::SendTo {
                ref desktop,
                follow,
            } => {
                let desktop = self.find_desktop(desktop, from.desktop)?;
                let node = self.desktop(desktop).focus;
                let done = self.move_to(id, Place { desktop, node }, follow);
                return done.then_some(false).ok_or_else(String::new);
            }
            NodeAction::SendToMonitor {
                ref monitor,
                follow,
            } => {
                let monitor = self.find_monitor(monitor, self.desktop(from.desktop).monitor)?;
                let done = self.move_to(id, self.place_on(monitor), follow);
                return done.then_some(false).ok_or_else(String::new);
            }
            NodeAction::Move { dx, dy } => {
                let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
                let floating = shape.floating.filter(|_| !shape.is_tiled());
                let rect = floating.ok_or_else(String::new)?;
                let (x, y) = (rect.x + dx, rect.y + dy);
                self.set_floating(id, Rect { x, y, ..rect });
                return Ok(false);
            }
            NodeAction::SetMode { mode, toggle } => {
                self.tree.window(id).ok_or_else(String::new)?;
                let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
                let mode = mode.filter(|&mode| !toggle || shape.mode != mode);
                let done = self.set_mode(id, mode.unwrap_or(shape.last));
                return done.then_some(true).ok_or_else(String::new);
            }
            NodeAction::Preselect { .. }
            | NodeAction::PreselectRatio(_)
            | NodeAction::CancelPreselect
                if self.tree.is_vacant(id) =>
            {
                return Err(String::new());
            }
            NodeAction::Preselect { dir, toggle } => {
                let presel = self.tree.get(self.whole(id)).and_then(|node| node.presel);
                if toggle && presel.is_some_and(|presel| presel.dir == dir) {
                    self.cancel_presel(id);
                } else {
                    self.set_presel(id, Some(dir), None);
                }
                return Ok(false);
            }
            NodeAction::PreselectRatio(ratio) => {
                self.set_presel(id, None, Some(ratio));
                return Ok(false);
            }
            NodeAction::CancelPreselect => {
                self.cancel_presel(id);
                return Ok(false);
            }
            NodeAction::Resize {
                horizontal,
                vertical,
                dx,
                dy,
            } => {
                if !self.resize(id, [(horizontal, dx), (vertical, dy)]) {
                    return Err(String::new());
                }
                self.arrange();
                return Ok(false);
            }
            NodeAction::SetFlag(flag, value) => {
                let is_tab = flag == Flag::Tabbed;
                let id = if is_tab { self.whole(id) } else { id };
                let value = value.unwrap_or(!self.tree.has_flag(id, flag));
                if is_tab {
                    let done = self.tree.set_tabbed(id, value);
                    return done.then_some(true).ok_or_else(String::new);
                }
                self.set_flag(id, flag, value);
                return Ok(flag == Flag::Hidden);
            }
            NodeAction::Kill if self.tree.is_receptacle(id) => {
                self.remove_window(id);
                return Ok(false);
            }
            // Even locked windows, as in bspwm.
            NodeAction::Kill => {
                *effect = Some(Effect::Kill(self.tree.leaves_below(id)));
                return Ok(false);
            }
            NodeAction::Close => {
                let locked = |id| self.tree.get(id).is_some_and(|node| node.flags.locked);
                if self.tree.below(id).into_iter().any(locked) {
                    return Err(String::new());
                }
                *effect = Some(Effect::Close(self.tree.leaves_below(id)));
                return Ok(false);
            }
            NodeAction::Split(axis) => self.tree.set_axis(id, axis),
            NodeAction::Ratio(ratio) => self.tree.set_ratio(id, ratio),
            NodeAction::AdjustRatio(change) => self.adjust_ratio(id, change.into())?,
            NodeAction::Flip(axis) => self.tree.flip(id, axis),
            NodeAction::Rotate(quarters) => self.tree.rotate(id, quarters),
            NodeAction::Equalize => self.tree.equalize(id, self.config.split_ratio),
            NodeAction::Balance => self.tree.balance(id, None),
            NodeAction::Emphasize(times) => {
                let root = self.tree.ancestors(id).last().unwrap_or(id);
                self.tree.balance(root, Some((self.whole(id), times)));
            }
            NodeAction::Circulate { forward } => self.circulate(id, forward),
        }
        Ok(true)
    }

    fn adjust_ratio(&mut self, id: NodeId, change: f64) -> Result<(), String> {
        // Windows have no ratio.
        let (Some(ratio), Some(axis)) = (self.tree.ratio(id), self.tree.axis(id)) else {
            return Ok(());
        };
        let rect = self.tree.get(id).map_or(Rect::default(), |node| node.rect);
        let length = f64::from(match axis {
            Axis::Horizontal => rect.height,
            Axis::Vertical => rect.width,
        });
        let ratio = if change > -1.0 && change < 1.0 {
            ratio + change
        } else {
            (length * ratio + change) / length
        };
        if ratio > 0.0 && ratio < 1.0 {
            self.tree.set_ratio(id, ratio);
            Ok(())
        } else {
            Err(String::new())
        }
    }

    /// Moves sides of a window by a distance. Returns false if none can move.
    pub(crate) fn resize(&mut self, id: NodeId, sides: [(Option<Direction>, i32); 2]) -> bool {
        if self.tree.window(id).is_none() {
            return false;
        }
        let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
        match shape.mode {
            Mode::Tiled => {}
            Mode::PseudoTiled | Mode::Floating => {
                return shape.floating.is_some() && self.resize_floating(id, sides);
            }
            Mode::Fullscreen => return false,
        }
        let fences = sides.map(|(side, distance)| {
            let fence = side.and_then(|side| self.tree.fence(id, side));
            fence.map(|fence| (fence, distance))
        });
        for (fence, distance) in fences.into_iter().flatten() {
            let rect = self.tree.get(fence).map_or(Rect::default(), |n| n.rect);
            let length = match self.tree.axis(fence) {
                Some(Axis::Horizontal) => rect.height,
                _ => rect.width,
            };
            if let Some(ratio) = self.tree.ratio(fence)
                && length > 0
            {
                let ratio = ratio + f64::from(distance) / f64::from(length);
                self.tree.move_fence(fence, ratio);
            }
        }
        fences != [None, None]
    }

    fn resize_floating(&mut self, id: NodeId, sides: [(Option<Direction>, i32); 2]) -> bool {
        let mut rect = self.frame(id);
        let limits = self.tree.window(id).map(|w| (w.min_size, w.max_size));
        let (min, max) = limits.unwrap_or_default();
        // The window would refuse another size, and move instead.
        let fit = |size: i32, min: i32, max: i32| {
            let size = if max > 0 { size.min(max) } else { size };
            size.max(min).max(1)
        };
        for (side, distance) in sides {
            let Some(side) = side else {
                continue;
            };
            let distance = match side {
                Direction::East | Direction::South => distance,
                Direction::West | Direction::North => -distance,
            };
            let width = fit(rect.width.saturating_add(distance), min.0, max.0);
            let height = fit(rect.height.saturating_add(distance), min.1, max.1);
            match side {
                Direction::East => rect.width = width,
                Direction::South => rect.height = height,
                Direction::West => {
                    rect.x = rect.x.saturating_add(rect.width - width);
                    rect.width = width;
                }
                Direction::North => {
                    rect.y = rect.y.saturating_add(rect.height - height);
                    rect.height = height;
                }
            }
        }
        self.set_floating(id, rect);
        true
    }
}
