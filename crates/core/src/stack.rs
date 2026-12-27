//! Which windows are above others.

use std::collections::BTreeSet;

use crate::{DesktopId, Flag, Layer, Mode, NodeId, State};

impl State {
    /// Makes sure that every window is in the stack once, and in its layer.
    pub(crate) fn repair_stack(&mut self) {
        let mut missing: BTreeSet<_> = self.tree.windows().map(|(id, _)| id).collect();
        self.stack.retain(|id| missing.remove(id));
        self.stack.extend(missing);
        self.sort_stack();
    }

    pub(crate) fn sort_stack(&mut self) {
        let mut stack = std::mem::take(&mut self.stack);
        stack.sort_by_key(|&id| self.level(id));
        self.stack = stack;
    }

    /// Fullscreen windows are above floating ones, and those above the rest.
    /// That is within a layer, except that all tabs are in the normal one, since only
    /// one of them is on screen.
    pub(crate) fn level(&self, id: NodeId) -> (Layer, u8) {
        let shape = self.tree.shape(id);
        let is_tab = || !self.tree.is_vacant(id) && self.tree.group_of(id).is_some();
        // Few have another one, and looking for tabs takes longer.
        let layer = if shape.layer != Layer::Normal && is_tab() {
            Layer::Normal
        } else {
            shape.layer
        };
        let above = match shape.mode {
            Mode::Tiled | Mode::PseudoTiled => 0,
            Mode::Floating => 1,
            Mode::Fullscreen => 2,
        };
        (layer, above)
    }

    /// Returns false if it is not a window, or nothing changes.
    pub(crate) fn set_layer(&mut self, id: NodeId, layer: Layer) -> bool {
        let desktop = self.tree.window(id).and(self.tree.desktop_of(id));
        let Some(desktop) = desktop else {
            return false;
        };
        let level = self.level(id);
        let Some(node) = self.tree.get_mut(id).filter(|n| n.shape.layer != layer) else {
            return false;
        };
        node.shape.last_layer = node.shape.layer;
        node.shape.layer = layer;
        // Tabs stay where they are.
        if self.level(id) == level {
            return true;
        }
        let has_focus = self.desktop(desktop).focus == Some(id);
        if has_focus {
            self.uncover(desktop, id);
        }
        self.restack(id, has_focus);
        true
    }

    /// Puts the windows below a node at the top or bottom of their layer.
    pub(crate) fn restack(&mut self, top: NodeId, raise: bool) {
        for id in self.stacking_order(top, raise) {
            let level = self.level(id);
            let old = self.stack.iter().position(|&other| other == id);
            self.stack.retain(|&other| other != id);
            let mut levels = self.stack.iter().map(|&other| self.level(other));
            let at = if raise {
                levels.position(|other| other > level)
            } else {
                Some(
                    levels
                        .rposition(|other| other < level)
                        .map_or(0, |at| at + 1),
                )
            };
            let at = at.unwrap_or(self.stack.len());
            self.stack.insert(at, id);
            let other = if raise {
                at.checked_sub(1)
            } else {
                Some(at + 1)
            };
            let other = other.and_then(|other| self.stack.get(other).copied());
            if let Some(other) = other.filter(|_| old != Some(at)) {
                self.note_stacking(id, raise, other);
            }
        }
    }

    /// The windows below a node, in an order that keeps the same tabs on screen, or
    /// the last one that was.
    fn stacking_order(&self, top: NodeId, raise: bool) -> Vec<NodeId> {
        let mut leaves = self.tree.leaves_below(top);
        let groups = self.tree.below(top).into_iter();
        let groups = groups.filter(|&id| self.tree.has_flag(id, Flag::Tabbed));
        for group in groups.chain(self.tree.group_of(top)) {
            let mut tabs = self.tree.leaves_below(group);
            // Those of the last one may be only some of its tabs.
            tabs.retain(|&id| self.tree.contains(top, id));
            let is_tab = |id: &&NodeId| !self.tree.is_vacant(**id) && tabs.contains(id);
            let shown = self.stack.iter().rev().find(is_tab).copied();
            let Some(shown) = shown else {
                continue;
            };
            // They are next to each other. The one on screen comes last to the top, or
            // first to the bottom.
            if let Some(start) = leaves.iter().position(|id| Some(id) == tabs.first()) {
                let mut order: Vec<_> = tabs.into_iter().filter(|&id| id != shown).collect();
                order.insert(if raise { order.len() } else { 0 }, shown);
                let end = start + order.len();
                leaves.splice(start..end, order);
            }
        }
        leaves
    }

    /// The windows of a tabbed split that have a tab, from left to right.
    pub(crate) fn tabs(&self, group: NodeId) -> Vec<NodeId> {
        let mut tabs = self.tree.leaves_below(group);
        tabs.retain(|&id| !self.tree.is_vacant(id));
        tabs
    }

    /// The tab that is some steps to the right of the one on screen, or to the left if
    /// they are negative. After the last comes the first. `tab` is any of them.
    pub fn tab_after(&self, tab: NodeId, steps: i32) -> Option<NodeId> {
        let group = self.tree.group_of(tab)?;
        let shown = self.shown_tab(group)?;
        let tabs = self.tabs(group);
        let at = tabs.iter().position(|&id| id == shown)?;
        let count = tabs.len() as i64;
        let to = (at as i64 + i64::from(steps)).rem_euclid(count);
        tabs.get(to as usize).copied()
    }

    /// The tab on screen: the top one of those with room in the layout.
    pub(crate) fn shown_tab(&self, group: NodeId) -> Option<NodeId> {
        let is_tab = |id: &&NodeId| !self.tree.is_vacant(**id) && self.tree.contains(group, **id);
        self.stack.iter().rev().find(is_tab).copied()
    }

    /// The windows that have another tab on screen instead of them.
    pub(crate) fn covered(&self) -> BTreeSet<NodeId> {
        let mut groups = BTreeSet::new();
        let is_covered = |id: &NodeId| {
            let group = self.tree.group_of(*id);
            // Only the top one of each is new.
            group.is_some_and(|group| !self.tree.is_vacant(*id) && !groups.insert(group))
        };
        self.stack
            .iter()
            .rev()
            .copied()
            .filter(is_covered)
            .collect()
    }

    /// Whether another tab is on screen instead of this window.
    pub(crate) fn is_covered(&self, id: NodeId) -> bool {
        let group = self.tree.group_of(id).filter(|_| !self.tree.is_vacant(id));
        group.is_some_and(|group| self.shown_tab(group) != Some(id))
    }

    /// Ends the fullscreen of windows that would cover some below `top`.
    pub(crate) fn uncover(&mut self, desktop: DesktopId, top: NodeId) {
        let leaves = self.tree.leaves_below(top);
        let mut changed = false;
        for id in self.tree.leaves(desktop) {
            let shape = self.tree.shape(id);
            let is_covered = |&other: &NodeId| other != id && self.level(other) < self.level(id);
            if shape.mode == Mode::Fullscreen && leaves.iter().any(is_covered) {
                changed |= self.set_mode(id, shape.last);
            }
        }
        if changed {
            self.arrange();
        }
    }

    /// Every window, from the bottom to the top.
    pub fn stack(&self) -> &[NodeId] {
        &self.stack
    }
}
