//! Puts nodes into the trees, takes them out, and moves them between places.

use crate::tree::Insertion;
use crate::{DesktopId, Direction, Flag, NodeId, Place, Presel, State};

impl State {
    pub(crate) fn detach(&mut self, desktop: DesktopId, id: NodeId) {
        let focus = self.desktop(desktop).focus;
        let held_focus = focus.is_some_and(|focus| self.tree.contains(id, focus));
        let config = &self.config;
        let scheme = config.removal_adjustment.then_some(config.automatic_scheme);
        let parent = self.tree.detach(id, scheme);
        if held_focus || (parent.is_some() && focus == parent) {
            self.desktop_mut(desktop).focus = None;
        }
        if let Some(parent) = parent {
            self.forget(parent);
        }
    }

    /// Inserts a node that is not in a tree. What goes next to a tab goes next to all.
    /// Returns what it is next to now, but nothing if it took the place of a receptacle.
    pub(crate) fn attach(&mut self, id: NodeId, to: Place) -> Option<NodeId> {
        let at = to.node.or(self.tree.root(to.desktop));
        if let Some(receptacle) = at.filter(|&at| self.tree.fill(at, id)) {
            self.note_removed(receptacle, to.desktop);
            self.forget(receptacle);
            return None;
        }
        let at = at.map(|at| {
            let at = self.avoid_private(to.desktop, self.whole(at));
            self.whole(at)
        });
        let how = Insertion {
            scheme: self.config.automatic_scheme,
            first: self.config.new_comes_first,
            ratio: self.config.split_ratio,
        };
        self.tree.attach(to.desktop, id, at, how);
        at
    }

    /// Returns false if there is no room for another.
    pub(crate) fn insert_receptacle(&mut self, to: Place) -> bool {
        if self.tree.is_full() {
            return false;
        }
        let id = self.tree.add_receptacle();
        let beside = self.attach(id, to);
        self.note_added(id, to.desktop, beside);
        true
    }

    /// The tabbed split above a node, or else the node.
    pub(crate) fn whole(&self, id: NodeId) -> NodeId {
        self.tree.group_of(id).unwrap_or(id)
    }

    /// Finds another place for a new window if `at` or its brother is private.
    /// Splits it so that it keeps its shape if there is none.
    fn avoid_private(&mut self, desktop: DesktopId, at: NodeId) -> NodeId {
        let chosen = |id| self.tree.get(id).is_some_and(|node| node.presel.is_some());
        let private = |id| self.tree.get(id).is_some_and(|node| node.flags.private);
        let near_private = |id| {
            let parent = self.tree.get(id).and_then(|node| node.parent);
            private(id) || parent.is_some_and(|p| self.tree.below(p).into_iter().any(private))
        };
        if chosen(at) || !near_private(at) {
            return at;
        }
        // The first of several equal ones, and none without an area.
        let biggest = |fits: &dyn Fn(NodeId) -> bool| {
            let leaves = self.tree.ends(desktop).into_iter().rev();
            leaves
                .filter(|&id| fits(id) && !self.tree.is_vacant(id) && self.area_of(id) > 0)
                .max_by_key(|&id| self.area_of(id))
        };
        let at = biggest(&|id| !chosen(id) && !near_private(id))
            .or_else(|| biggest(&|id| chosen(id) || !private(id)))
            .unwrap_or(at);
        if !chosen(at) && near_private(at) {
            let frame = self.unlimited_frame(at);
            let dir = if frame.width >= frame.height {
                Direction::East
            } else {
                Direction::South
            };
            self.set_presel(at, Some(dir), None);
        }
        at
    }

    pub(crate) fn set_presel(&mut self, id: NodeId, dir: Option<Direction>, ratio: Option<f64>) {
        let ratio_setting = self.config.split_ratio;
        let id = self.whole(id);
        if let Some(node) = self.tree.get_mut(id) {
            let presel = node.presel.get_or_insert(Presel {
                dir: Direction::East,
                ratio: ratio_setting,
            });
            presel.dir = dir.unwrap_or(presel.dir);
            presel.ratio = ratio.unwrap_or(presel.ratio);
        }
    }

    /// Whether a node has to stay on a desktop on screen.
    fn is_stuck(&self, id: NodeId) -> bool {
        let mut ids = self.tree.below(id).into_iter();
        ids.any(|id| self.tree.has_flag(id, Flag::Sticky))
    }

    /// Like `transfer`, but sticky nodes stay on screen.
    pub(crate) fn move_to(&mut self, id: NodeId, to: Place, follow: bool) -> bool {
        (self.is_active(to.desktop) || !self.is_stuck(id)) && self.transfer(id, to, follow)
    }

    /// Takes a node out of its place and inserts it next to another. To `follow`
    /// is to keep the focus on it when it goes to another desktop.
    pub(crate) fn transfer(&mut self, id: NodeId, to: Place, follow: bool) -> bool {
        let attach = |state: &mut Self, id, to| _ = state.attach(id, to);
        self.relocate(id, to, follow, attach)
    }

    /// Joins a node to another as a tab. Returns false if one of them has no room in
    /// the layout, or they are together already.
    pub(crate) fn tab(&mut self, id: NodeId, to: Place) -> bool {
        let Some(at) = to.node.map(|at| self.whole(at)) else {
            return false;
        };
        let is_together = self.tree.contains(at, id) || self.tree.contains(id, at);
        let is_vacant = self.tree.is_vacant(id) || self.tree.is_vacant(at);
        let has_receptacle = self.tree.has_receptacle(id) || self.tree.has_receptacle(at);
        let is_stuck = !self.is_active(to.desktop) && self.is_stuck(id);
        let join = |state: &mut Self, id, _: Place| state.tree.join(id, at);
        !is_together
            && !is_vacant
            && !has_receptacle
            && !is_stuck
            && self.relocate(id, to, true, join)
    }

    /// Puts a node beside the tabs that it was one of.
    pub(crate) fn untab(&mut self, id: NodeId) -> bool {
        let Some(group) = self.tree.group_of(id) else {
            return false;
        };
        // Its brother takes the place of their parent.
        let is_child = self.tree.get(id).is_some_and(|n| n.parent == Some(group));
        let beside = if is_child {
            self.tree.brother(id)
        } else {
            Some(group)
        };
        let to = beside.and_then(|id| self.place_of(id));
        to.is_some_and(|to| self.transfer(id, to, false))
    }

    /// Takes a node out of its place, and has `attach` insert it at another.
    fn relocate(
        &mut self,
        id: NodeId,
        to: Place,
        follow: bool,
        attach: impl FnOnce(&mut Self, NodeId, Place),
    ) -> bool {
        let Some(from) = self.tree.desktop_of(id) else {
            return false;
        };
        // An earlier action of the same command may have moved the node there to
        // another desktop, while a selector still starts at the old one.
        let to = match to.node.map(|node| self.place_of(node)) {
            None => to,
            Some(Some(place)) => place,
            Some(None) => return false,
        };
        let parent = self.tree.get(id).and_then(|node| node.parent);
        let is_inside = |to| parent == Some(to) || self.tree.contains(id, to);
        if to.node.is_some_and(is_inside) {
            return false;
        }
        self.note_node("node_transfer", id, from, to);
        let focus = self.desktop(from).focus;
        let held_focus = focus.is_some_and(|focus| self.tree.contains(id, focus));
        self.detach(from, id);
        // A focused split may be gone too.
        let lost_focus = focus.is_some() && self.desktop(from).focus.is_none();
        let had_focus = self.desktop(to.desktop).focus.is_some();
        attach(self, id, to);
        self.adapt_between(id, from, to.desktop);
        // Before sticky windows come along, so that none of them is chosen.
        if !had_focus && !self.tree.is_hidden(id) {
            self.desktop_mut(to.desktop).focus = Some(id);
        }
        for id in self.tree.below(id) {
            self.forget(id);
        }
        self.restack(id, false);
        let was_shown = from == self.shown();
        if from == to.desktop {
            if lost_focus {
                let moved = Some(id).filter(|&id| !self.tree.is_hidden(id));
                self.refocus(from, if held_focus { focus } else { moved });
            }
        } else {
            if held_focus && follow && was_shown {
                self.show(to.desktop, focus);
                self.refocus(from, None);
            } else {
                if lost_focus {
                    self.refocus(from, None);
                }
                if !had_focus {
                    self.refocus(to.desktop, if held_focus { focus } else { Some(id) });
                }
            }
            if held_focus && was_shown {
                self.lose_focus(focus);
            }
        }
        self.arrange();
        true
    }

    pub(crate) fn swap(&mut self, a: NodeId, b: NodeId, follow: bool) -> bool {
        let desktops = self.tree.desktop_of(a).zip(self.tree.desktop_of(b));
        let Some((on_a, on_b)) = desktops else {
            return false;
        };
        let held = |desktop, id| {
            let focus = self.desktop(desktop).focus;
            focus.filter(|&focus| self.tree.contains(id, focus))
        };
        let (focus_a, focus_b) = (held(on_a, a), held(on_b, b));
        if on_a != on_b && (self.is_stuck(a) || self.is_stuck(b)) {
            return false;
        }
        let is_tab = |id| self.tree.group_of(id).is_some();
        if is_tab(a) && self.tree.has_receptacle(b) || is_tab(b) && self.tree.has_receptacle(a) {
            return false;
        }
        if !self.tree.swap(a, b) {
            return false;
        }
        let there = Place {
            desktop: on_b,
            node: Some(b),
        };
        self.note_node("node_swap", a, on_a, there);
        if on_a != on_b {
            self.adapt_between(a, on_a, on_b);
            self.adapt_between(b, on_b, on_a);
            for id in [a, b] {
                for id in self.tree.below(id) {
                    self.forget(id);
                }
            }
        }
        self.arrange();
        if on_a == on_b {
            return true;
        }
        // bspwm would leave the focus on a hidden window, or nowhere.
        let visible = |id: NodeId| (!self.tree.is_hidden(id)).then_some(id);
        let (new_a, new_b) = (focus_b.or(visible(b)), focus_a.or(visible(a)));
        if focus_a.is_some() {
            self.desktop_mut(on_a).focus = new_a;
        }
        if focus_b.is_some() {
            self.desktop_mut(on_b).focus = new_b;
        }
        let shown = self.shown();
        for (focus, on, other) in [(focus_a, on_a, on_b), (focus_b, on_b, on_a)] {
            if focus.is_some() {
                if on == shown && follow {
                    self.show(other, focus);
                } else {
                    self.refocus(on, None);
                }
            }
        }
        for on in [on_a, on_b] {
            if self.desktop(on).focus.is_none() && self.choose(on).is_some() {
                self.refocus(on, None);
            }
        }
        self.show_focused_tabs();
        let mut ends = [(on_a, focus_a), (on_b, focus_b)].into_iter();
        let end = ends.find(|(on, _)| *on == shown);
        // A window that goes from one monitor to another stays on screen.
        if !(self.is_active(on_a) && self.is_active(on_b)) {
            self.lose_focus(end.and_then(|(_, focus)| focus));
        }
        true
    }

    /// Moves every window below a node to the next place, but not the focus.
    pub(crate) fn circulate(&mut self, top: NodeId, forward: bool) {
        let mut leaves = self.tree.leaves_below(top);
        leaves.retain(|&id| !self.tree.is_vacant(id));
        if leaves.len() < 2 {
            return;
        }
        if forward {
            leaves.reverse();
        }
        let desktop = self.tree.desktop_of(top);
        let focus = desktop.and_then(|desktop| self.desktop(desktop).focus);
        let place = focus.and_then(|focus| {
            let parent = self.tree.get(focus)?.parent?;
            Some((parent, self.tree.children(parent)?.0 == focus))
        });
        for &other in &leaves[1..] {
            self.tree.swap(leaves[0], other);
            if let Some(there) = self.place_of(other) {
                self.note_node("node_swap", leaves[0], there.desktop, there);
            }
        }
        // A later action of the same command can look for a neighbor.
        self.arrange();
        if let Some(desktop) = desktop
            && let Some((parent, is_first)) = place
            && let Some((first, second)) = self.tree.children(parent)
        {
            let id = if is_first { first } else { second };
            if self.tree.window(id).is_some() {
                self.refocus(desktop, Some(id));
            }
        }
    }

    pub(crate) fn cancel_presel(&mut self, id: NodeId) {
        let id = self.whole(id);
        if let Some(node) = self.tree.get_mut(id) {
            node.presel = None;
        }
    }
}
