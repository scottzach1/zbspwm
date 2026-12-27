//! Which window has the focus, and which desktop is shown.

use crate::{DesktopId, Flag, Mode, NodeId, Place, State};

impl State {
    /// Whether a node is on a desktop on screen and not hidden.
    pub fn is_on_screen(&self, id: NodeId) -> bool {
        let desktop = self.tree.desktop_of(id);
        desktop.is_some_and(|desktop| self.is_active(desktop)) && !self.tree.is_hidden(id)
    }

    /// The desktop on screen that has the keyboard.
    pub fn shown(&self) -> DesktopId {
        self.monitor(self.focused_monitor).shown
    }

    /// The focused node, which can be a split.
    pub fn focused(&self) -> Option<NodeId> {
        self.desktop(self.shown()).focus
    }

    pub(crate) fn here(&self) -> Place {
        Place {
            desktop: self.shown(),
            node: self.focused(),
        }
    }

    /// Next to what has the focus on a desktop, if there is anything.
    pub(crate) fn place_at(&self, desktop: DesktopId) -> Place {
        let node = self.desktop(desktop).focus;
        Place { desktop, node }
    }

    pub(crate) fn place_of(&self, id: NodeId) -> Option<Place> {
        let desktop = self.tree.desktop_of(id)?;
        let node = Some(id);
        Some(Place { desktop, node })
    }

    /// Focuses a node, and shows its desktop. Returns false if it is hidden.
    pub fn focus(&mut self, id: NodeId) -> bool {
        let Some(desktop) = self.tree.desktop_of(id) else {
            return false;
        };
        if self.tree.window(id).is_none() && !self.tree.is_hidden(id) {
            self.lose_focus(self.focused());
        }
        self.show(desktop, Some(id))
    }

    /// Shows a desktop and focuses a node on it, or the one that had the focus.
    /// Sticky windows come along. Returns false if the node is hidden.
    pub(crate) fn show(&mut self, desktop: DesktopId, node: Option<NodeId>) -> bool {
        let mut chosen = node.or_else(|| self.choose(desktop));
        if chosen.is_some_and(|id| self.tree.is_hidden(id)) {
            return false;
        }
        if desktop != self.shown() {
            self.lose_focus(self.focused());
        }
        let monitor = self.desktop(desktop).monitor;
        let old = self.monitor(monitor).shown;
        if desktop != old {
            let is_sticky = |id: &NodeId| self.tree.has_flag(*id, Flag::Sticky);
            let kept = self.desktop(old).focus.filter(is_sticky);
            chosen = kept.filter(|_| node.is_none()).or(chosen);
            for id in self.sticky_nodes(old) {
                self.transfer(id, self.place_at(desktop), false);
            }
            chosen = chosen.or(self.desktop(desktop).focus);
            self.monitor_mut(monitor).shown = desktop;
        }
        self.focused_monitor = monitor;
        self.set_focus(desktop, chosen);
        true
    }

    /// The sticky nodes of a desktop that are not below another one. There are only
    /// some on desktops on screen.
    pub(crate) fn sticky_nodes(&self, desktop: DesktopId) -> Vec<NodeId> {
        let is_sticky = |id: NodeId| self.tree.has_flag(id, Flag::Sticky);
        let mut ids = self.tree.on_desktop(desktop);
        ids.retain(|&id| is_sticky(id) && !self.tree.ancestors(id).any(is_sticky));
        ids
    }

    /// Focuses a node on its desktop, or without one the most recent there.
    pub(crate) fn refocus(&mut self, desktop: DesktopId, node: Option<NodeId>) {
        if desktop == self.shown() {
            self.show(desktop, node);
            return;
        }
        let chosen = node.or_else(|| self.choose(desktop));
        if chosen.is_none_or(|id| !self.tree.is_hidden(id)) {
            self.set_focus(desktop, chosen);
        }
    }

    /// Gives a node the focus of its desktop, unless that is the one with the keyboard.
    pub(crate) fn activate_node(&mut self, id: NodeId) -> bool {
        let desktop = self.tree.desktop_of(id);
        let desktop = desktop.filter(|&on| on != self.shown() && !self.tree.is_hidden(id));
        if let Some(desktop) = desktop {
            self.refocus(desktop, Some(id));
        }
        desktop.is_some()
    }

    /// What to focus on a desktop: nothing if all its windows are hidden.
    pub(crate) fn choose(&self, desktop: DesktopId) -> Option<NodeId> {
        let visible = |id: &NodeId| !self.tree.is_hidden(*id);
        let recent = || {
            let mut places = self.history.newest_first();
            places.find_map(|place| {
                let node = place.node.filter(|_| place.desktop == desktop);
                node.filter(visible)
            })
        };
        let first = || self.tree.leaves(desktop).into_iter().find(visible);
        let focus = self.desktop(desktop).focus.filter(visible);
        focus.or_else(recent).or_else(first)
    }

    fn set_focus(&mut self, desktop: DesktopId, node: Option<NodeId>) {
        let old = self.desktop(desktop).focus;
        if let Some(node) = node
            && old.is_some_and(|old| old != node)
        {
            self.uncover(desktop, node);
        }
        self.desktop_mut(desktop).focus = node;
        let is_shown = desktop == self.shown();
        let near = self.desktops_on(self.desktop(desktop).monitor);
        self.history
            .record(Place { desktop, node }, is_shown, &near);
        let stays = |id| {
            let node = self.tree.get(id);
            self.keeps_order && node.is_some_and(|node| node.shape.mode == Mode::Floating)
        };
        if let Some(node) = node.filter(|&id| !stays(id)) {
            self.restack(node, true);
        }
    }

    /// When the window with the focus moves, disappears or leaves it to a split or
    /// another desktop, the X server gives the focus to the root window. bspwm hears of that after
    /// the command, and focuses its own choice again. That makes it the most
    /// recent and raises it. A split never had the X server's focus.
    pub(crate) fn lose_focus(&mut self, old: Option<NodeId>) {
        self.lost_focus |= old.is_some_and(|old| self.tree.window(old).is_some());
    }
}
