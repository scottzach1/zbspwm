//! Everything zbspwm knows, and the one place where it changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::command::{is_desktop_name, is_prefix};
use crate::desktop::MAX_DESKTOPS;
use crate::event::Watch;
use crate::history::{History, Place};
use crate::rule::{self, Pattern, Rule, Wishes};
use crate::tree::Insertion;
use crate::{
    Axis, Command, ConfigKey, ConfigName, Desktop, DesktopId, Direction, Effect, Flag, Kind, Layer,
    Layout, Mode, Modifier, Monitor, MonitorId, NodeAction, NodeId, Outcome, Padding,
    PointerAction, Presel, Query, Rect, Scheme, Scope, Side, Target, Tree, Window,
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    /// Parses `#rrggbb`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        Some(Self { r, g, b })
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// Defaults are bspwm's, or change nothing if it has no such setting.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub border_width: i32,
    pub window_gap: i32,
    pub split_ratio: f64,
    pub normal_border_color: Color,
    pub focused_border_color: Color,
    /// Of the focused window on the other monitors.
    pub active_border_color: Color,
    pub borderless_monocle: bool,
    pub gapless_monocle: bool,
    /// Around the only window of the only monitor.
    pub borderless_singleton: bool,
    /// Whether a desktop with one tiled window at most has the monocle layout.
    pub single_monocle: bool,
    pub center_pseudo_tiled: bool,
    pub automatic_scheme: Scheme,
    /// Whether a new window comes before the one that it splits.
    pub new_comes_first: bool,
    /// Whether what stays behind when a window goes adjusts to the scheme.
    pub removal_adjustment: bool,
    pub directional_focus_is_loose: bool,
    pub click_to_focus: bool,
    /// At the start of each line for bars.
    pub status_prefix: String,
    /// Of new monitors.
    pub padding: Padding,
    /// More of it in the monocle layout.
    pub monocle_padding: Padding,
    /// Of the only tiled window on a desktop, with its borders. It is in the middle.
    /// Zero is no limit.
    pub lone_window_max_width: i32,
    /// Of the strip that shows how many tabs there are.
    pub tab_height: i32,
    /// How long windows take to get to a new place, in milliseconds. Zero is at once.
    pub animation_duration: u32,
    /// Whether to colour the place that a preselection keeps for the next window.
    pub presel_feedback: bool,
    pub presel_feedback_color: Color,
    pub focus_follows_pointer: bool,
    /// What has to be held for the actions of the mouse buttons.
    pub pointer_modifier: Modifier,
    /// Of the left, middle and right button.
    pub pointer_actions: [PointerAction; 3],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            border_width: 1,
            window_gap: 6,
            split_ratio: 0.5,
            normal_border_color: Color {
                r: 0x30,
                g: 0x30,
                b: 0x2f,
            },
            focused_border_color: Color {
                r: 0x81,
                g: 0x7f,
                b: 0x7f,
            },
            active_border_color: Color {
                r: 0x54,
                g: 0x53,
                b: 0x50,
            },
            borderless_monocle: false,
            gapless_monocle: false,
            borderless_singleton: false,
            single_monocle: false,
            center_pseudo_tiled: true,
            automatic_scheme: Scheme::default(),
            new_comes_first: false,
            removal_adjustment: true,
            directional_focus_is_loose: false,
            click_to_focus: true,
            status_prefix: "W".into(),
            padding: Padding::default(),
            monocle_padding: Padding::default(),
            lone_window_max_width: 0,
            tab_height: 6,
            animation_duration: 0,
            presel_feedback: true,
            presel_feedback_color: Color {
                r: 0xf4,
                g: 0xd7,
                b: 0x75,
            },
            focus_follows_pointer: false,
            pointer_modifier: Modifier::Mod4,
            pointer_actions: [
                PointerAction::Move,
                PointerAction::ResizeSide,
                PointerAction::ResizeCorner,
            ],
        }
    }
}

fn gap_of(config: &Config, desktop: &Desktop) -> i32 {
    if config.gapless_monocle && desktop.layout == Layout::Monocle {
        0
    } else {
        desktop.window_gap
    }
}

/// Whether a border can have this width.
pub(crate) fn is_border(width: i32) -> bool {
    u16::try_from(width).is_ok()
}

/// Where a window goes on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub node: NodeId,
    pub mode: Mode,
    /// The window's content. Borders go around it. Without a width and height,
    /// the window has to choose them, see `State::set_size`.
    pub content: Rect,
    pub border: i32,
    pub color: Color,
    pub layer: Layer,
}

/// The longest `animation_duration`.
pub(crate) const MAX_ANIMATION: u32 = 1000;

/// The most bytes of JSON to load. More than a state within the other limits needs,
/// so that whatever is saved can be loaded.
pub const MAX_SAVED: usize = 16 << 20;

/// An older zbspwm may have saved it, so what is missing gets its default.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub(crate) tree: Tree,
    pub(crate) config: Config,
    /// There is always one, which has the keyboard.
    pub(crate) monitors: Vec<Monitor>,
    pub(crate) last_monitor: u32,
    pub(crate) focused_monitor: MonitorId,
    /// In the order of their monitors, and then in the one that the user gave them.
    /// Every monitor has one at least.
    pub(crate) desktops: Vec<Desktop>,
    pub(crate) last_desktop: u32,
    pub(crate) history: History,
    /// Every window, from the bottom to the top.
    stack: Vec<NodeId>,
    /// See `lose_focus`. Only during a command.
    #[serde(skip)]
    lost_focus: bool,
    /// Whether a floating window that gets the focus stays below others.
    #[serde(skip)]
    pub(crate) keeps_order: bool,
    /// While somebody wants to hear of events.
    #[serde(skip)]
    pub(crate) watch: Option<Watch>,
    pub(crate) rules: Vec<Rule>,
}

impl Default for State {
    fn default() -> Self {
        let config = Config::default();
        let monitor = Monitor::new(MonitorId(1), DesktopId(1), &config);
        let desktop = Desktop::new(DesktopId(1), "Desktop".into(), &monitor);
        Self {
            tree: Tree::default(),
            config,
            monitors: vec![monitor],
            last_monitor: 1,
            focused_monitor: MonitorId(1),
            desktops: vec![desktop],
            last_desktop: 1,
            history: History::default(),
            stack: Vec::new(),
            lost_focus: false,
            keeps_order: false,
            watch: None,
            rules: Vec::new(),
        }
    }
}

impl Config {
    fn is_valid(&self) -> bool {
        is_border(self.border_width)
            && u16::try_from(self.lone_window_max_width).is_ok()
            && self.padding.is_valid()
            && self.monocle_padding.is_valid()
            && is_prefix(&self.status_prefix)
            && (0..=u8::MAX.into()).contains(&self.tab_height)
            && self.animation_duration <= MAX_ANIMATION
            && i16::try_from(self.window_gap).is_ok()
            && self.split_ratio > 0.0
            && self.split_ratio < 1.0
    }
}

impl State {
    /// Loads a saved state, or nothing if it is damaged. Call `set_screens` before
    /// using the layout.
    pub fn from_json(text: &str) -> Option<Self> {
        let mut state: Self = serde_json::from_str(text).ok()?;
        if !state.tree.is_valid()
            || !state.config.is_valid()
            || !state.has_valid_desktops()
            || !state.has_valid_monitors()
            || !rule::are_valid(&state.rules)
        {
            return None;
        }
        let (tree, desktops) = (&state.tree, &state.desktops);
        state.history.repair(|place| {
            let mut ids = desktops.iter().map(|desktop| desktop.id);
            ids.any(|id| id == place.desktop)
                && (place.node).is_none_or(|id| {
                    tree.desktop_of(id) == Some(place.desktop) && !tree.is_receptacle(id)
                })
        });
        for desktop in &mut state.desktops {
            let is_here = |id: &NodeId| state.tree.desktop_of(*id) == Some(desktop.id);
            let is_visible = |id: &NodeId| !state.tree.is_hidden(*id);
            desktop.focus = desktop.focus.filter(is_here).filter(is_visible);
        }
        for desktop in state.tree.desktops().collect::<Vec<_>>() {
            let is_active = state.is_active(desktop);
            for id in state.tree.on_desktop(desktop) {
                if let Some(node) = state.tree.get_mut(id) {
                    node.flags.sticky &= is_active;
                }
            }
        }
        state.repair_stack();
        for id in state.tree.desktops().collect::<Vec<_>>() {
            if state.desktop(id).focus.is_none() && state.choose(id).is_some() {
                state.refocus(id, None);
            }
        }
        Some(state)
    }

    /// Loads what the user says is a saved state. Any other object would do for
    /// `from_json`, which then has nothing but defaults.
    pub fn from_dump(text: &str) -> Option<Self> {
        let file: BTreeMap<String, IgnoredAny> = serde_json::from_str(text).ok()?;
        let parts = ["tree", "monitors", "desktops"];
        let is_dump = parts.iter().all(|&part| file.contains_key(part));
        is_dump.then(|| Self::from_json(text)).flatten()
    }

    /// Makes sure that every window is in the stack once, and in its layer.
    fn repair_stack(&mut self) {
        let mut missing: BTreeSet<_> = self.tree.windows().map(|(id, _)| id).collect();
        self.stack.retain(|id| missing.remove(id));
        self.stack.extend(missing);
        self.sort_stack();
    }

    fn sort_stack(&mut self) {
        let mut stack = std::mem::take(&mut self.stack);
        stack.sort_by_key(|&id| self.level(id));
        self.stack = stack;
    }

    fn has_valid_desktops(&self) -> bool {
        let ids: BTreeSet<_> = self.desktops.iter().map(|desktop| desktop.id).collect();
        let is_valid = |desktop: &Desktop| {
            i16::try_from(desktop.window_gap).is_ok()
                && desktop.border_width.is_none_or(is_border)
                && desktop.padding.is_valid()
        };
        ids.len() == self.desktops.len()
            && self.tree.desktops().all(|id| ids.contains(&id))
            && ids.iter().all(|id| (1..=self.last_desktop).contains(&id.0))
            && self.last_desktop <= u32::MAX / 2
            && self.desktops.iter().all(is_valid)
            && self.desktops.len() <= MAX_DESKTOPS
            && self.desktops.iter().all(|d| is_desktop_name(&d.name))
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    pub fn window_mut(&mut self, id: NodeId) -> Option<&mut Window> {
        self.tree.window_mut(id)
    }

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
                let node = self.desktop(desktop).focus;
                self.transfer(id, Place { desktop, node }, false);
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
    fn activate_node(&mut self, id: NodeId) -> bool {
        let desktop = self.tree.desktop_of(id);
        let desktop = desktop.filter(|&on| on != self.shown() && !self.tree.is_hidden(id));
        if let Some(desktop) = desktop {
            self.refocus(desktop, Some(id));
        }
        desktop.is_some()
    }

    /// What to focus on a desktop: nothing if all its windows are hidden.
    fn choose(&self, desktop: DesktopId) -> Option<NodeId> {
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

    /// Fullscreen windows are above floating ones, and those above the rest.
    /// That is within a layer, except that all tabs are in the normal one, since only
    /// one of them is on screen.
    fn level(&self, id: NodeId) -> (Layer, u8) {
        let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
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
    fn set_layer(&mut self, id: NodeId, layer: Layer) -> bool {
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

    /// The tab on screen: the top one of those with room in the layout.
    fn shown_tab(&self, group: NodeId) -> Option<NodeId> {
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
    fn uncover(&mut self, desktop: DesktopId, top: NodeId) {
        let leaves = self.tree.leaves_below(top);
        let mut changed = false;
        for id in self.tree.leaves(desktop) {
            let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
            let is_covered = |&other: &NodeId| other != id && self.level(other) < self.level(id);
            if shape.mode == Mode::Fullscreen && leaves.iter().any(is_covered) {
                changed |= self.set_mode(id, shape.last);
            }
        }
        if changed {
            self.arrange();
        }
    }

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
    fn toggle_scratchpad(&mut self, pattern: &Pattern) -> Result<bool, String> {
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
    fn set_mode(&mut self, id: NodeId, mode: Mode) -> bool {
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

    /// The whole monitor of a node.
    fn area_for(&self, id: NodeId) -> Rect {
        let monitor = self.monitor_of(id);
        self.monitor(monitor.unwrap_or(self.focused_monitor)).area
    }

    /// Whether there are already so many windows that no other can be added.
    pub fn is_full(&self) -> bool {
        self.tree.is_full()
    }

    /// Adds a window that has no wishes of its own.
    pub fn add_window(&mut self, window: Window) -> NodeId {
        self.open_window(window, Wishes::default())
    }

    /// Removes a window, or a receptacle.
    pub fn remove_window(&mut self, id: NodeId) {
        let Some(desktop) = self.tree.desktop_of(id) else {
            return;
        };
        if self.tree.children(id).is_some() {
            return;
        }
        self.note_removed(id, desktop);
        self.detach(desktop, id);
        self.forget(id);
        self.stack.retain(|&other| other != id);
        self.tree.drop_leaf(id);
        if self.desktop(desktop).focus.is_none() {
            self.refocus(desktop, None);
        }
        self.arrange();
    }

    /// Removes a node from the history.
    fn forget(&mut self, id: NodeId) {
        self.history.forget(|place| place.node == Some(id));
    }

    fn detach(&mut self, desktop: DesktopId, id: NodeId) {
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
    fn insert_receptacle(&mut self, to: Place) -> bool {
        if self.tree.is_full() {
            return false;
        }
        let id = self.tree.add_receptacle();
        let beside = self.attach(id, to);
        self.note_added(id, to.desktop, beside);
        true
    }

    /// The tabbed split above a node, or else the node.
    fn whole(&self, id: NodeId) -> NodeId {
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
    fn move_to(&mut self, id: NodeId, to: Place, follow: bool) -> bool {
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
    fn tab(&mut self, id: NodeId, to: Place) -> bool {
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
    fn untab(&mut self, id: NodeId) -> bool {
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
    fn circulate(&mut self, top: NodeId, forward: bool) {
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

    /// Finds a window from a saved state by river's identifier.
    pub fn find_window(&self, identifier: &str) -> Option<NodeId> {
        let mut windows = self.tree.windows();
        windows
            .find(|(_, w)| !w.identifier.is_empty() && w.identifier == identifier)
            .map(|(id, _)| id)
    }

    pub(crate) fn arrange(&mut self) {
        self.choose_layouts();
        for desktop in &self.desktops {
            let monitor = self.monitor(desktop.monitor);
            let is_monocle = desktop.layout == Layout::Monocle;
            let mut area = monitor.padding.inside(monitor.free_area);
            area = desktop.padding.inside(area);
            if is_monocle {
                area = self.config.monocle_padding.inside(area);
            }
            let gap = gap_of(&self.config, desktop);
            let (width, height) = (area.width - gap, area.height - gap);
            let rect = Rect::new(area.x + gap, area.y + gap, width, height);
            let strip = self.config.tab_height;
            self.tree.layout(desktop.id, rect, is_monocle, strip);
        }
        // Unlike in bspwm, a split loses the focus with its last visible window.
        let is_hidden =
            |desktop: &&Desktop| desktop.focus.is_some_and(|id| self.tree.is_hidden(id));
        let hidden = self.desktops.iter().filter(is_hidden);
        for id in hidden.map(|desktop| desktop.id).collect::<Vec<_>>() {
            self.desktop_mut(id).focus = None;
            self.refocus(id, None);
        }
        // Windows can become tabs, or leave them, which changes their layer.
        self.sort_stack();
        self.show_focused_tabs();
    }

    /// Gives desktops the monocle layout while they have one tiled window at most, if
    /// the user wants that, and otherwise the layout that they had.
    pub(crate) fn choose_layouts(&mut self) {
        for at in 0..self.desktops.len() {
            let desktop = &self.desktops[at];
            let is_single = self.config.single_monocle && {
                let ends = self.tree.ends(desktop.id).into_iter();
                ends.filter(|&id| !self.tree.is_vacant(id)).count() <= 1
            };
            let chosen = desktop.chosen_layout();
            let desktop = &mut self.desktops[at];
            (desktop.layout, desktop.user_layout) = if is_single {
                (Layout::Monocle, Some(chosen))
            } else {
                (chosen, None)
            };
        }
    }

    /// Brings tabs with the focus on screen, however they got it.
    fn show_focused_tabs(&mut self) {
        let focused = self.desktops.iter().filter_map(|desktop| desktop.focus);
        let is_covered = |&id: &NodeId| self.tree.window(id).is_some() && self.is_covered(id);
        for id in focused.filter(is_covered).collect::<Vec<_>>() {
            self.restack(id, true);
        }
    }

    /// The rectangle that bspwm measures with: from the corner of the border, but
    /// with the size of the content. That decides between nodes that are nearly
    /// level or equal.
    pub(crate) fn frame(&self, id: NodeId) -> Rect {
        let mut frame = self.unlimited_frame(id);
        let most = self.config.lone_window_max_width;
        if most > 0 && !self.tree.is_vacant(id) && self.is_alone(id) {
            let width = (most - 2 * self.border(id)).max(1);
            frame.x += (frame.width - width).max(0) / 2;
            frame.width = frame.width.min(width);
        }
        frame
    }

    /// Like `frame`, as if `lone_window_max_width` was not set. For decisions about
    /// the layout, which does not depend on it.
    fn unlimited_frame(&self, id: NodeId) -> Rect {
        let Some(node) = self.tree.get(id) else {
            return Rect::default();
        };
        let desktop = self.tree.desktop_of(id);
        let gap = desktop.map_or(0, |id| gap_of(&self.config, self.desktop(id)));
        let cell = node.rect;
        if self.tree.window(id).is_none() {
            let (width, height) = (cell.width - gap, cell.height - gap);
            return Rect::new(cell.x, cell.y, width.max(0), height.max(0));
        }
        let area = self.area_for(id);
        let unknown = Rect::new(area.x + area.width / 2, area.y + area.height / 2, 0, 0);
        let floating = node.shape.floating.unwrap_or(unknown);
        let border = self.border(id);
        let bleed = gap + 2 * border;
        let (width, height) = ((cell.width - bleed).max(1), (cell.height - bleed).max(1));
        match node.shape.mode {
            Mode::Tiled => Rect::new(cell.x, cell.y, width, height),
            Mode::PseudoTiled => {
                let (width, height) = (width.min(floating.width), height.min(floating.height));
                if !self.config.center_pseudo_tiled {
                    return Rect::new(cell.x, cell.y, width, height);
                }
                let x = cell.x - border + (cell.width - gap - width) / 2;
                let y = cell.y - border + (cell.height - gap - height) / 2;
                Rect::new(x, y, width, height)
            }
            Mode::Floating => floating,
            Mode::Fullscreen => area,
        }
    }

    /// Whether a tiled window, or its tabs, have the desktop for themselves. One in monocle layout
    /// never does, since the others are below it, unless `single_monocle` chose that.
    fn is_alone(&self, id: NodeId) -> bool {
        let desktop = self.tree.desktop_of(id).map(|id| self.desktop(id));
        let desktop = desktop.filter(|desktop| desktop.chosen_layout() == Layout::Tiled);
        desktop.is_some_and(|desktop| {
            let mut ends = self.tree.ends(desktop.id).into_iter();
            let group = self.tree.group_of(id);
            let is_same = |other| group.is_some() && self.tree.group_of(other) == group;
            ends.all(|other| other == id || self.tree.is_vacant(other) || is_same(other))
        })
    }

    fn border(&self, id: NodeId) -> i32 {
        let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
        let desktop = self.tree.desktop_of(id).map(|id| self.desktop(id));
        let is_monocle = desktop.is_some_and(|desktop| desktop.layout == Layout::Monocle);
        let is_borderless = self.config.borderless_monocle && is_monocle && shape.is_tiled();
        let is_singleton = self.config.borderless_singleton
            && self.monitors.len() == 1
            && self.tree.get(id).is_some_and(|node| node.parent.is_none());
        if is_borderless || is_singleton || shape.mode == Mode::Fullscreen {
            0
        } else {
            shape.border.unwrap_or(self.config.border_width)
        }
    }

    pub(crate) fn area_of(&self, id: NodeId) -> i64 {
        let frame = self.unlimited_frame(id);
        i64::from(frame.width) * i64::from(frame.height)
    }

    /// Where the windows on screen go, from the bottom to the top.
    pub fn placements(&self) -> Vec<Placement> {
        let shown: BTreeSet<_> = self.leaves_on_screen().collect();
        let covered = self.covered();
        let is_visible = |id: &&NodeId| {
            shown.contains(id) && !self.tree.is_hidden(**id) && !covered.contains(id)
        };
        let stack = self.stack.iter().filter(is_visible);
        stack.map(|&id| self.placement(id)).collect()
    }

    /// Where a window opens from: the side of its place that is away from its
    /// brother. There is none if it did not take that place from a brother.
    pub fn opening_side(&self, id: NodeId) -> Option<Rect> {
        let node = self.tree.get(id)?;
        let desktop = self.desktop(self.tree.desktop_of(id)?);
        let is_tab = self.tree.group_of(id).is_some();
        if node.shape.mode != Mode::Tiled || desktop.layout != Layout::Tiled || is_tab {
            return None;
        }
        let Kind::Split {
            axis,
            first,
            second,
            ..
        } = self.tree.get(node.parent?)?.kind
        else {
            return None;
        };
        let brother = if id == first { second } else { first };
        if self.tree.is_vacant(brother) {
            return None;
        }
        let mut place = self.placement(id).content;
        match axis {
            Axis::Vertical => {
                place.x += if id == second { place.width } else { 0 };
                place.width = 0;
            }
            Axis::Horizontal => {
                place.y += if id == second { place.height } else { 0 };
                place.height = 0;
            }
        }
        Some(place)
    }

    fn leaves_on_screen(&self) -> impl Iterator<Item = NodeId> {
        let monitors = self.monitors.iter();
        monitors.flat_map(|monitor| self.tree.leaves(monitor.shown))
    }

    /// The places on screen that preselections keep for the next window, and their
    /// colour. They go above the tiled windows and below the others.
    pub fn preselected(&self) -> (Vec<Rect>, Color) {
        let mut places = Vec::new();
        if self.config.presel_feedback {
            for monitor in &self.monitors {
                places.extend(self.preselected_on(self.desktop(monitor.shown)));
            }
        }
        (places, self.config.presel_feedback_color)
    }

    /// Everything to colour on screen, above the tiled windows and below the others.
    pub fn colored(&self) -> Vec<(Rect, Color)> {
        let (places, color) = self.preselected();
        let mut colored: Vec<_> = places.into_iter().map(|place| (place, color)).collect();
        for monitor in &self.monitors {
            colored.extend(self.strips_on(self.desktop(monitor.shown)));
        }
        colored
    }

    /// The strips above tabs, with a part for each tab.
    fn strips_on(&self, desktop: &Desktop) -> Vec<(Rect, Color)> {
        let mut strips = Vec::new();
        let gap = gap_of(&self.config, desktop);
        let groups = self.tree.on_desktop(desktop.id).into_iter();
        let groups = groups.filter(|&id| self.tree.has_flag(id, Flag::Tabbed));
        for group in groups.filter(|_| desktop.layout == Layout::Tiled) {
            let mut tabs = self.tree.leaves_below(group);
            tabs.retain(|&id| !self.tree.is_vacant(id));
            let shown = self.shown_tab(group);
            let node = |id| self.tree.get(id).map(|node| node.rect).unwrap_or_default();
            let (Some(tab), Rect { x, y, width, .. }) = (shown.map(node), node(group)) else {
                continue;
            };
            let most = self.config.lone_window_max_width;
            let is_limited = most > 0 && shown.is_some_and(|id| self.is_alone(id));
            let whole = width - gap;
            let width = if is_limited { whole.min(most) } else { whole };
            let x = x + (whole - width) / 2;
            let count = tabs.len() as i32;
            let edge = |at: i32| x + width * at / count;
            for (at, id) in (0..).zip(tabs) {
                // One pixel between two, if there is room.
                let part = edge(at + 1) - edge(at);
                let part = part - i32::from(at + 1 < count && part > 1);
                let has_focus = desktop.focus.is_some_and(|f| self.tree.contains(f, id));
                let color = if Some(id) != shown {
                    self.config.normal_border_color
                } else if has_focus {
                    self.placement(id).color
                } else {
                    self.config.active_border_color
                };
                strips.push((Rect::new(edge(at), y, part, tab.y - y), color));
            }
        }
        strips.retain(|(rect, _)| rect.width > 0 && rect.height > 0);
        strips
    }

    fn preselected_on(&self, desktop: &Desktop) -> Vec<Rect> {
        if desktop.layout == Layout::Monocle {
            return Vec::new();
        }
        let gap = gap_of(&self.config, desktop);
        let place = |id: NodeId| {
            let node = self.tree.get(id)?;
            let Presel { dir, ratio } = node.presel?;
            let Rect { x, y, .. } = node.rect;
            let (width, height) = (node.rect.width - gap, node.rect.height - gap);
            let part = |share: f64, length: i32| (share * f64::from(length)) as i32;
            let rect = match dir {
                Direction::North => Rect::new(x, y, width, part(ratio, height)),
                Direction::West => Rect::new(x, y, part(ratio, width), height),
                Direction::South => {
                    let size = part(1.0 - ratio, height);
                    Rect::new(x, y + height - size, width, size)
                }
                Direction::East => {
                    let size = part(1.0 - ratio, width);
                    Rect::new(x + width - size, y, size, height)
                }
            };
            Some(rect).filter(|rect| rect.width > 0 && rect.height > 0)
        };
        let nodes = self.tree.on_desktop(desktop.id).into_iter();
        nodes.filter_map(place).collect()
    }

    /// Every window, from the bottom to the top.
    pub fn stack(&self) -> &[NodeId] {
        &self.stack
    }

    /// Where a window goes when its desktop is on screen.
    pub fn placement(&self, node: NodeId) -> Placement {
        let border = self.border(node);
        let frame = self.frame(node);
        let shape = self.tree.get(node).map(|node| node.shape);
        let desktop = self.tree.desktop_of(node);
        let focus = desktop.and_then(|desktop| self.desktop(desktop).focus);
        let focused = focus.is_some_and(|focus| self.tree.contains(focus, node));
        Placement {
            node,
            mode: shape.unwrap_or_default().mode,
            content: Rect {
                x: frame.x + border,
                y: frame.y + border,
                ..frame
            },
            border,
            color: if !focused {
                self.config.normal_border_color
            } else if self.monitor_of(node) == Some(self.focused_monitor) {
                self.config.focused_border_color
            } else {
                self.config.active_border_color
            },
            layer: self.level(node).0,
        }
    }

    /// The closest window on screen towards `dir`. The most recently focused one
    /// wins a tie. An empty desktop looks from the edges of its monitor.
    pub(crate) fn neighbor(
        &self,
        from: Place,
        dir: Direction,
        fits: impl Fn(&Place) -> bool,
    ) -> Option<Place> {
        let origin = match from.node {
            Some(id) => self.tree.get(id).map(|_| self.frame(id))?,
            None => self.monitor(self.desktop(from.desktop).monitor).area,
        };
        let is_inside = |id| from.node.is_some_and(|from| self.tree.contains(from, id));
        let age = |id| {
            let mut history = self.history.newest_first();
            let position = history.position(|place| place.node == Some(id));
            position.unwrap_or(usize::MAX)
        };
        let covered = self.covered();
        let loosely = self.config.directional_focus_is_loose;
        self.leaves_on_screen()
            .filter(|&id| !is_inside(id) && !self.tree.is_hidden(id) && !covered.contains(&id))
            .map(|id| (id, self.frame(id)))
            .filter(|(_, frame)| origin.has_on_side(*frame, dir, loosely))
            .map(|(id, frame)| (id, (origin.boundary_distance(frame, dir), age(id))))
            .filter_map(|(id, rank)| Some((self.place_of(id).filter(&fits)?, rank)))
            .min_by_key(|&(_, rank)| rank)
            .map(|(place, _)| place)
    }

    /// Runs one action. Returns whether the layout has to be worked out again.
    fn act(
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

    fn cancel_presel(&mut self, id: NodeId) {
        let id = self.whole(id);
        if let Some(node) = self.tree.get_mut(id) {
            node.presel = None;
        }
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

    /// Where the selectors of a query start.
    fn origin(&self, from: &Target) -> Result<(MonitorId, DesktopId, Place), String> {
        let (mut monitor, mut desktop) = (self.focused_monitor, self.shown());
        let mut place = self.here();
        match from {
            Target::Monitor(Some(s)) => monitor = self.find_monitor(s, monitor)?,
            Target::Desktop(Some(s)) => desktop = self.find_desktop(s, desktop)?,
            Target::Node(Some(s)) => place = self.select(s, place).ok_or_else(String::new)?,
            _ => {}
        }
        Ok((monitor, desktop, place))
    }

    /// The monitors that a query is about.
    fn query_monitors(&self, query: &Query) -> Result<Vec<MonitorId>, String> {
        let (from, ..) = self.origin(&query.from)?;
        let target = match &query.target {
            Target::Everything => None,
            Target::Monitor(None) => Some(from),
            Target::Monitor(Some(selector)) => Some(self.find_monitor(selector, from)?),
            Target::Desktop(_) | Target::Node(_) => {
                let (desktops, _) = self.query(query)?;
                desktops.first().map(|&id| self.desktop(id).monitor)
            }
        };
        let filter = query.monitors.as_ref();
        let mut ids: Vec<_> = self.monitors.iter().map(|monitor| monitor.id).collect();
        ids.retain(|&id| {
            target.is_none_or(|target| id == target)
                && filter.is_none_or(|filter| self.monitor_matches(id, filter))
        });
        Ok(ids)
    }

    /// The desktops that a query is about, and the node if it is about one.
    fn query(&self, query: &Query) -> Result<(Vec<DesktopId>, Option<NodeId>), String> {
        let (near, from, here) = self.origin(&query.from)?;
        let mut monitor = None;
        let (target, node) = match &query.target {
            Target::Everything => (None, None),
            Target::Monitor(selector) => {
                let find = |s| self.find_monitor(s, near);
                monitor = Some(selector.as_ref().map_or(Ok(near), find)?);
                (None, None)
            }
            Target::Desktop(None) => (Some(from), None),
            Target::Desktop(Some(selector)) => (Some(self.find_desktop(selector, from)?), None),
            Target::Node(selector) => {
                let place = selector
                    .as_ref()
                    .map_or(Some(here), |s| self.select(s, here));
                let place = place.ok_or_else(String::new)?;
                let node = place.node.ok_or_else(String::new)?;
                (Some(place.desktop), Some(node))
            }
        };
        let filter = query.desktops.as_ref();
        let on = query.monitors.as_ref();
        let desktops = self.desktops.iter().filter(|desktop| {
            target.is_none_or(|target| desktop.id == target)
                && monitor.is_none_or(|monitor| desktop.monitor == monitor)
                && on.is_none_or(|filter| self.monitor_matches(desktop.monitor, filter))
                && filter.is_none_or(|filter| self.desktop_matches(desktop.id, from, filter))
        });
        Ok((desktops.map(|desktop| desktop.id).collect(), node))
    }

    fn query_nodes(&self, query: &Query) -> Result<Vec<NodeId>, String> {
        let (desktops, target) = self.query(query)?;
        let (.., here) = self.origin(&query.from)?;
        let mut ids = Vec::new();
        for desktop in desktops {
            ids.extend(self.tree.on_desktop(desktop).into_iter().filter(|&id| {
                let node = Some(id);
                let place = Place { desktop, node };
                let fits = |filter| self.matches(place, here, filter);
                target.is_none_or(|target| id == target) && query.nodes.as_ref().is_none_or(fits)
            }));
        }
        Ok(ids)
    }

    fn setting(&self, scope: &Scope, name: ConfigName) -> Result<String, String> {
        let config = &self.config;
        Ok(match name {
            ConfigName::BorderWidth | ConfigName::WindowGap | ConfigName::Padding(_) => {
                self.setting_at(scope, name)?.to_string()
            }
            ConfigName::MonoclePadding(side) => config.monocle_padding.get(side).to_string(),
            ConfigName::BorderlessSingleton => config.borderless_singleton.to_string(),
            ConfigName::SingleMonocle => config.single_monocle.to_string(),
            ConfigName::CenterPseudoTiled => config.center_pseudo_tiled.to_string(),
            ConfigName::AutomaticScheme => config.automatic_scheme.name().into(),
            ConfigName::InitialPolarity if config.new_comes_first => "first_child".into(),
            ConfigName::InitialPolarity => "second_child".into(),
            ConfigName::RemovalAdjustment => config.removal_adjustment.to_string(),
            ConfigName::DirectionalFocusTightness if config.directional_focus_is_loose => {
                "low".into()
            }
            ConfigName::DirectionalFocusTightness => "high".into(),
            ConfigName::ClickToFocus if config.click_to_focus => "any".into(),
            ConfigName::ClickToFocus => "none".into(),
            ConfigName::StatusPrefix => config.status_prefix.clone(),
            ConfigName::SplitRatio => format!("{:.6}", config.split_ratio),
            ConfigName::NormalBorderColor => config.normal_border_color.to_string(),
            ConfigName::FocusedBorderColor => config.focused_border_color.to_string(),
            ConfigName::ActiveBorderColor => config.active_border_color.to_string(),
            ConfigName::BorderlessMonocle => config.borderless_monocle.to_string(),
            ConfigName::GaplessMonocle => config.gapless_monocle.to_string(),
            ConfigName::LoneWindowMaxWidth => config.lone_window_max_width.to_string(),
            ConfigName::TabHeight => config.tab_height.to_string(),
            ConfigName::AnimationDuration => config.animation_duration.to_string(),
            ConfigName::PreselFeedback => config.presel_feedback.to_string(),
            ConfigName::PreselFeedbackColor => config.presel_feedback_color.to_string(),
            ConfigName::FocusFollowsPointer => config.focus_follows_pointer.to_string(),
            ConfigName::PointerModifier => config.pointer_modifier.name().into(),
            ConfigName::PointerAction(button) => config.pointer_actions[button].name().into(),
        })
    }

    /// One of the settings that can be different somewhere.
    fn setting_at(&self, scope: &Scope, name: ConfigName) -> Result<i32, String> {
        let config = &self.config;
        let (gap, border, padding) = match scope {
            Scope::Everything => (config.window_gap, None, config.padding),
            Scope::Monitor(selector) => {
                let id = self.find_monitor(selector, self.focused_monitor)?;
                let monitor = self.monitor(id);
                (monitor.window_gap, monitor.border_width, monitor.padding)
            }
            Scope::Desktop(selector) => {
                let id = self.find_desktop(selector, self.shown())?;
                let desktop = self.desktop(id);
                (desktop.window_gap, desktop.border_width, desktop.padding)
            }
            Scope::Node(selector) => {
                let node = self.select(selector, self.here()).and_then(|at| at.node);
                let node = node.ok_or_else(String::new)?;
                // As in bspwm, the first window counts for all.
                let first = self.tree.leaves_below(node).first().copied();
                let first = first.and_then(|id| self.tree.get(id));
                let border = first.and_then(|node| node.shape.border);
                (config.window_gap, border, config.padding)
            }
        };
        Ok(match name {
            ConfigName::BorderWidth => border.unwrap_or(config.border_width),
            ConfigName::Padding(side) => padding.get(side),
            _ => gap,
        })
    }

    /// Without a selector, the padding of desktops stays as it is, as in bspwm.
    fn set_padding(&mut self, scope: &Scope, side: Side, to: i32) -> Result<(), String> {
        match scope {
            Scope::Monitor(selector) => {
                let id = self.find_monitor(selector, self.focused_monitor)?;
                self.monitor_mut(id).padding.set(side, to);
            }
            Scope::Desktop(selector) => {
                let id = self.find_desktop(selector, self.shown())?;
                self.desktop_mut(id).padding.set(side, to);
            }
            Scope::Everything | Scope::Node(_) => {
                self.config.padding.set(side, to);
                let monitors = self.monitors.iter_mut();
                monitors.for_each(|monitor| monitor.padding.set(side, to));
            }
        }
        Ok(())
    }

    /// Changes the border of the windows in a place, and of those that open there.
    fn set_border(&mut self, scope: &Scope, width: i32) -> Result<(), String> {
        let mut windows = Vec::new();
        let mut desktops = Vec::new();
        let mut border = Some(width);
        match scope {
            Scope::Everything => {
                self.config.border_width = width;
                border = None;
                self.monitors.iter_mut().for_each(|m| m.border_width = None);
                desktops.extend(self.desktops.iter().map(|desktop| desktop.id));
            }
            Scope::Monitor(selector) => {
                let id = self.find_monitor(selector, self.focused_monitor)?;
                self.monitor_mut(id).border_width = border;
                desktops = self.desktops_on(id);
            }
            Scope::Desktop(selector) => {
                desktops.push(self.find_desktop(selector, self.shown())?);
            }
            Scope::Node(selector) => {
                let node = self.select(selector, self.here()).and_then(|at| at.node);
                windows = self.tree.leaves_below(node.ok_or_else(String::new)?);
            }
        }
        for id in desktops {
            self.desktop_mut(id).border_width = border;
            windows.extend(self.tree.leaves(id));
        }
        for id in windows {
            if let Some(node) = self.tree.get_mut(id) {
                node.shape.border = border;
            }
        }
        Ok(())
    }

    fn set_gap(&mut self, scope: &Scope, gap: i32) -> Result<(), String> {
        let (mut monitor, mut desktop) = (None, None);
        match scope {
            Scope::Everything | Scope::Node(_) => self.config.window_gap = gap,
            Scope::Monitor(selector) => {
                monitor = Some(self.find_monitor(selector, self.focused_monitor)?);
            }
            Scope::Desktop(selector) => {
                desktop = Some(self.find_desktop(selector, self.shown())?);
            }
        }
        let monitors = self.monitors.iter_mut();
        monitors
            .filter(|m| desktop.is_none() && monitor.is_none_or(|id| m.id == id))
            .for_each(|m| m.window_gap = gap);
        let desktops = self.desktops.iter_mut();
        desktops
            .filter(|d| desktop.is_none_or(|id| d.id == id))
            .filter(|d| monitor.is_none_or(|id| d.monitor == id))
            .for_each(|d| d.window_gap = gap);
        Ok(())
    }

    pub fn apply(&mut self, command: Command) -> Result<Outcome, String> {
        let result = self.run(command);
        self.finish();
        result
    }

    /// Ends a command, see `lose_focus`.
    pub(crate) fn finish(&mut self) {
        if std::mem::take(&mut self.lost_focus) && self.focused().is_some() {
            self.refocus(self.shown(), None);
        }
    }

    fn run(&mut self, command: Command) -> Result<Outcome, String> {
        let mut outcome = Outcome {
            chose_focus: command.chooses_focus(),
            ..Outcome::default()
        };
        match command {
            Command::Node { target, actions } => {
                let from = self.here();
                let id = match &target {
                    Some(selector) => self.select(selector, from).ok_or_else(String::new)?.node,
                    None => from.node,
                };
                let mut changed = false;
                let mut result = Ok(());
                for action in &actions {
                    match self.act(id, from, action, &mut outcome.effect) {
                        Ok(change) => changed |= change,
                        Err(error) => {
                            result = Err(error);
                            break;
                        }
                    }
                }
                if changed {
                    self.arrange();
                }
                result?;
            }
            Command::Desktop { target, actions } => {
                let from = self.shown();
                let id = target.map_or(Ok(from), |s| self.find_desktop(&s, from))?;
                for action in actions {
                    self.act_on_desktop(id, from, action)?;
                }
            }
            Command::Scratchpad(pattern) => {
                outcome.chose_focus = self.toggle_scratchpad(&pattern)?;
            }
            Command::Rule(action) => outcome.reply = self.act_on_rules(action)?,
            Command::Monitor { target, actions } => {
                let from = self.focused_monitor;
                let id = target.map_or(Ok(from), |s| self.find_monitor(&s, from))?;
                for action in actions {
                    self.act_on_monitor(id, from, action)?;
                }
            }
            Command::QueryTree(target) => {
                let is_monitor = matches!(target, Target::Everything | Target::Monitor(_));
                let query = Query::about(target);
                let (desktops, node) = self.query(&query)?;
                let tree = match (node, desktops.as_slice()) {
                    (Some(id), _) => self.describe(id),
                    (None, [id]) if !is_monitor => self.describe_desktop(self.desktop(*id)),
                    _ => {
                        let monitors = self.query_monitors(&query)?;
                        let id = monitors.first().ok_or_else(String::new)?;
                        self.describe_monitor(self.monitor(*id))
                    }
                };
                outcome.reply = format!("{tree}\n");
            }
            Command::QueryPlacements => {
                outcome.reply = format!("{}\n", self.describe_placements());
            }
            Command::QueryNodes(query) => {
                let ids = self.query_nodes(&query)?;
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &format!("0x{:08X}\n", id.0);
                }
            }
            Command::QueryDesktops { query, names } => {
                let (ids, _) = self.query(&query)?;
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &if names {
                        format!("{}\n", self.desktop(id).name)
                    } else {
                        format!("0x{:08X}\n", id.0)
                    };
                }
            }
            Command::QueryMonitors { query, names } => {
                let ids = self.query_monitors(&query)?;
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &if names {
                        format!("{}\n", self.monitor(id).name)
                    } else {
                        format!("0x{:08X}\n", id.0)
                    };
                }
            }
            Command::GetConfig(scope, name) => {
                outcome.reply = self.setting(&scope, name)? + "\n";
            }
            Command::RecordHistory(record) => self.history.paused = !record,
            Command::SetConfig(scope, key) => {
                match key {
                    ConfigKey::BorderWidth(v) => self.set_border(&scope, v)?,
                    ConfigKey::Padding(side, v) => self.set_padding(&scope, side, v)?,
                    ConfigKey::MonoclePadding(side, v) => {
                        self.config.monocle_padding.set(side, v);
                    }
                    ConfigKey::BorderlessSingleton(v) => self.config.borderless_singleton = v,
                    ConfigKey::SingleMonocle(v) => self.config.single_monocle = v,
                    ConfigKey::CenterPseudoTiled(v) => self.config.center_pseudo_tiled = v,
                    ConfigKey::AutomaticScheme(v) => self.config.automatic_scheme = v,
                    ConfigKey::InitialPolarity(v) => self.config.new_comes_first = v,
                    ConfigKey::RemovalAdjustment(v) => self.config.removal_adjustment = v,
                    ConfigKey::DirectionalFocusTightness(v) => {
                        self.config.directional_focus_is_loose = v;
                    }
                    ConfigKey::ClickToFocus(v) => self.config.click_to_focus = v,
                    ConfigKey::StatusPrefix(v) => self.config.status_prefix = v,
                    ConfigKey::WindowGap(v) => self.set_gap(&scope, v)?,
                    ConfigKey::SplitRatio(v) => self.config.split_ratio = v,
                    ConfigKey::NormalBorderColor(v) => self.config.normal_border_color = v,
                    ConfigKey::FocusedBorderColor(v) => self.config.focused_border_color = v,
                    ConfigKey::ActiveBorderColor(v) => self.config.active_border_color = v,
                    ConfigKey::BorderlessMonocle(v) => self.config.borderless_monocle = v,
                    ConfigKey::GaplessMonocle(v) => self.config.gapless_monocle = v,
                    ConfigKey::LoneWindowMaxWidth(v) => self.config.lone_window_max_width = v,
                    ConfigKey::TabHeight(v) => self.config.tab_height = v,
                    ConfigKey::AnimationDuration(v) => self.config.animation_duration = v,
                    ConfigKey::PreselFeedback(v) => self.config.presel_feedback = v,
                    ConfigKey::PreselFeedbackColor(v) => self.config.presel_feedback_color = v,
                    ConfigKey::FocusFollowsPointer(v) => self.config.focus_follows_pointer = v,
                    ConfigKey::PointerModifier(v) => self.config.pointer_modifier = v,
                    ConfigKey::PointerAction(button, v) => self.config.pointer_actions[button] = v,
                }
                self.arrange();
            }
            Command::Subscribe { topics, count } => {
                if topics.has_events() {
                    self.watch();
                }
                outcome.effect = Some(Effect::Subscribe { topics, count });
            }
            Command::GetReport => outcome.reply = self.report(),
            Command::Dump => outcome.reply = self.to_json()? + "\n",
            Command::Load(file) => outcome.effect = Some(Effect::Load(file)),
            Command::Restart => outcome.effect = Some(Effect::Restart),
            Command::Quit => outcome.effect = Some(Effect::Quit),
        }
        Ok(outcome)
    }

    /// One line about the monitors, their desktops and focused nodes, for bars, as
    /// from `bspc subscribe report`.
    pub fn report(&self) -> String {
        let monitors = self.monitors.iter();
        let monitors: Vec<_> = monitors.map(|monitor| self.report_on(monitor)).collect();
        format!("{}{}\n", self.config.status_prefix, monitors.join(":"))
    }

    fn report_on(&self, monitor: &Monitor) -> String {
        let is_focused = monitor.id == self.focused_monitor;
        let mut report = String::from(if is_focused { "M" } else { "m" });
        report += &monitor.name;
        for desktop in self.desktops.iter().filter(|d| d.monitor == monitor.id) {
            let status = match (self.tree.root(desktop.id), desktop.id == monitor.shown) {
                (Some(_), true) => 'O',
                (Some(_), false) => 'o',
                (None, true) => 'F',
                (None, false) => 'f',
            };
            report += &format!(":{status}{}", desktop.name);
        }
        let shown = self.desktop(monitor.shown);
        report += match shown.layout {
            Layout::Tiled => ":LT",
            Layout::Monocle => ":LM",
        };
        if let Some(node) = shown.focus.and_then(|id| self.tree.get(id)) {
            report += match (&node.kind, node.shape.mode) {
                (Kind::Split { .. } | Kind::Receptacle, _) => ":T@:G",
                (_, Mode::Tiled) => ":TT:G",
                (_, Mode::PseudoTiled) => ":TP:G",
                (_, Mode::Floating) => ":TF:G",
                (_, Mode::Fullscreen) => ":T=:G",
            };
            let flags = [
                (node.flags.sticky, 'S'),
                (node.flags.private, 'P'),
                (node.flags.locked, 'L'),
                (node.flags.marked, 'M'),
            ];
            report.extend(flags.iter().filter(|(set, _)| *set).map(|(_, flag)| flag));
        }
        report
    }

    /// A monitor in the shape of `bspc query -T -m`.
    fn describe_monitor(&self, monitor: &Monitor) -> Value {
        let area = monitor.area;
        // As in bspwm, that of bars counts too.
        let free = monitor.padding.inside(monitor.free_area);
        let desktops = self.desktops.iter().filter(|d| d.monitor == monitor.id);
        json!({
            "name": monitor.name,
            "id": monitor.id,
            "windowGap": monitor.window_gap,
            "borderWidth": monitor.border_width.unwrap_or(self.config.border_width),
            "focusedDesktopId": monitor.shown,
            "rectangle": area,
            "padding": {
                "top": free.y - area.y,
                "right": area.x + area.width - free.x - free.width,
                "bottom": area.y + area.height - free.y - free.height,
                "left": free.x - area.x,
            },
            "desktops": desktops.map(|d| self.describe_desktop(d)).collect::<Value>(),
        })
    }

    /// Every window on screen that has a size, from the bottom to the top.
    fn describe_placements(&self) -> Value {
        let mut placements = self.placements();
        placements.retain(|placement| placement.content.width > 0 && placement.content.height > 0);
        let describe = |placement: Placement| {
            let window = match self.tree.get(placement.node).map(|node| &node.kind) {
                Some(Kind::Leaf(window)) => window,
                _ => return None,
            };
            Some(json!({
                "id": placement.node.0,
                "identifier": window.identifier,
                "className": window.app_id,
                "rectangle": placement.content,
                "borderWidth": placement.border,
            }))
        };
        placements.into_iter().filter_map(describe).collect()
    }

    /// A node in the shape of `bspc query -T -n`.
    pub(crate) fn describe(&self, id: NodeId) -> Value {
        let Some(node) = self.tree.get(id) else {
            return Value::Null;
        };
        let mut value = json!({
            "id": id.0,
            "rectangle": node.rect,
            "marked": node.flags.marked,
            "locked": node.flags.locked,
            "private": node.flags.private,
            "hidden": self.tree.has_flag(id, Flag::Hidden),
            "sticky": node.flags.sticky,
            "vacant": self.tree.is_vacant(id),
            "presel": node.presel.map(|presel| json!({
                "splitDir": presel.dir,
                "splitRatio": presel.ratio,
            })),
            "client": null,
            "firstChild": null,
            "secondChild": null,
        });
        match &node.kind {
            Kind::Receptacle => {}
            Kind::Leaf(window) => {
                value["client"] = json!({
                    "className": window.app_id,
                    "instanceName": window.app_id,
                    "title": window.title,
                    "identifier": window.identifier,
                    "state": node.shape.mode,
                    "lastState": node.shape.last,
                    "layer": node.shape.layer,
                    "lastLayer": node.shape.last_layer,
                    "borderWidth": node.shape.border.unwrap_or(self.config.border_width),
                    "floatingRectangle": node.shape.floating,
                });
            }
            Kind::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                value["splitType"] = json!(axis);
                value["splitRatio"] = json!(ratio);
                if node.flags.tabbed {
                    value["tabbed"] = json!(true);
                }
                value["firstChild"] = self.describe(*first);
                value["secondChild"] = self.describe(*second);
            }
        }
        value
    }
}
