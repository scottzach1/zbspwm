//! Desktops, and selectors for them such as `^3`, `next.occupied` or `last`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::history::Place;
use crate::monitor::Monitor;
use crate::selector::modifiers;
use crate::{DesktopId, MonitorId, MonitorSelector, NodeId, Padding, State};

/// Far more than anyone needs, and few enough for the saved state.
pub(crate) const MAX_DESKTOPS: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desktop {
    pub id: DesktopId,
    pub name: String,
    pub window_gap: i32,
    /// Of new windows, if it is not the one of the settings.
    #[serde(default)]
    pub border_width: Option<i32>,
    /// Besides that of the monitor.
    #[serde(default)]
    pub padding: Padding,
    pub monitor: MonitorId,
    /// Where it returns to, if that is gone.
    #[serde(default)]
    pub home: Option<Home>,
    #[serde(default)]
    pub layout: Layout,
    /// The one that the user chose, if `single_monocle` made it another one.
    #[serde(default)]
    pub user_layout: Option<Layout>,
    /// A window, or a split with everything below it. There is always one when
    /// the desktop has a window that is not hidden.
    pub focus: Option<NodeId>,
}

impl Desktop {
    pub(crate) fn new(id: DesktopId, name: String, monitor: &Monitor) -> Self {
        Self {
            id,
            name,
            window_gap: monitor.window_gap,
            border_width: monitor.border_width,
            padding: Padding::default(),
            monitor: monitor.id,
            home: None,
            layout: Layout::default(),
            user_layout: None,
            focus: None,
        }
    }

    pub(crate) fn chosen_layout(&self) -> Layout {
        self.user_layout.unwrap_or(self.layout)
    }
}

/// The place of a desktop whose monitor is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Home {
    pub screen: String,
    /// Whether it was on screen there.
    pub shown: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Tiled,
    /// Every tiled window takes the whole desktop, one above the other.
    Monocle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DesktopAction {
    /// The target itself, if there is no selector.
    Focus(Option<DesktopSelector>),
    /// Shows it on a monitor without the keyboard, which stays where it is.
    Activate(Option<DesktopSelector>),
    Swap {
        with: DesktopSelector,
        follow: bool,
    },
    ToMonitor {
        monitor: MonitorSelector,
        follow: bool,
    },
    /// Changes places with the next or previous desktop.
    Bubble {
        forward: bool,
    },
    /// Without a layout, the other one.
    SetLayout(Option<Layout>),
    Rename(String),
    /// Leaves its windows to another desktop.
    Remove,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MonitorAction {
    /// Names every desktop, and adds or removes some to match.
    SetDesktops(Vec<String>),
    AddDesktops(Vec<String>),
    OrderDesktops(Vec<String>),
    /// The target itself, if there is no selector.
    Focus(Option<MonitorSelector>),
    Swap(MonitorSelector),
    Rename(String),
}

/// Picks a desktop, seen from a reference, which is the shown one by default.
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopSelector {
    /// In `a#b`, `b` is seen from `a`.
    parts: Vec<(Base, DesktopFilter)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Base {
    Next,
    Prev,
    Older,
    Newer,
    Newest,
    Any,
    Focused,
    /// Its position, from 1.
    Index(usize),
    /// A name, or else an id. bspwm has large ids, so there a small number can only
    /// be a name.
    Id(u32, String),
    Name(String),
    /// The desktop that a monitor shows, or without `None` its position there.
    On(MonitorSelector, Option<usize>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopFilter(Vec<(Property, bool)>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Property {
    Occupied,
    /// The one with the keyboard.
    Focused,
    /// On screen, on any monitor.
    Active,
    Layout(Layout),
    /// The one that the user chose.
    UserLayout(Layout),
    /// On the same monitor as the reference.
    Local,
    /// Holds for no desktop until there are urgent windows.
    Never,
}

/// Reads an id as C does, but without a sign.
pub(crate) fn parse_id(text: &str) -> Option<u32> {
    match text.strip_prefix("0x").or(text.strip_prefix("0X")) {
        Some(hex) if hex.starts_with('+') => None,
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

impl DesktopFilter {
    fn parse(text: &str) -> Option<Self> {
        let property = |name: &str| {
            Some(match name {
                "occupied" => Property::Occupied,
                "focused" => Property::Focused,
                "active" => Property::Active,
                "tiled" => Property::Layout(Layout::Tiled),
                "monocle" => Property::Layout(Layout::Monocle),
                "user_tiled" => Property::UserLayout(Layout::Tiled),
                "user_monocle" => Property::UserLayout(Layout::Monocle),
                "local" => Property::Local,
                "urgent" => Property::Never,
                _ => return None,
            })
        };
        modifiers(text, property).map(Self)
    }

    /// Parses a filter on its own, such as `.occupied`.
    pub fn parse_alone(text: &str) -> Option<Self> {
        Self::parse(text.strip_prefix('.')?)
    }
}

impl DesktopSelector {
    /// Parses a selector. `source` is the command, for the error message.
    pub fn parse(source: &str, text: &str) -> Result<Self, String> {
        // For names that would mean something else.
        if let Some(name) = text.strip_prefix('%') {
            let parts = vec![(Base::Name(name.into()), DesktopFilter::default())];
            return Ok(Self { parts });
        }
        let mut parts = Vec::new();
        let mut rest = Some(text);
        while let Some(text) = rest {
            // The monitor in `primary#next:focused` can have a reference too.
            let hash = text.rfind('#');
            let hash = hash.filter(|&hash| text.rfind(':').is_none_or(|colon| colon < hash));
            parts.push(Self::parse_part(
                source,
                hash.map_or(text, |at| &text[at + 1..]),
            )?);
            rest = hash.map(|hash| &text[..hash]);
        }
        parts.reverse();
        Ok(Self { parts })
    }

    fn parse_part(source: &str, part: &str) -> Result<(Base, DesktopFilter), String> {
        let bad = |what| format!("{source}: Invalid {what} found in '{part}'.\n");
        let (monitor, rest) = match part.rsplit_once(':') {
            Some((monitor, rest)) => (Some(monitor), rest),
            None => (None, part),
        };
        let (base, filter) = match rest.split_once('.') {
            Some((base, modifiers)) => {
                let filter = DesktopFilter::parse(modifiers);
                (base, filter.ok_or_else(|| bad("modifier"))?)
            }
            None => (rest, DesktopFilter::default()),
        };
        let base = match monitor {
            Some(monitor) => {
                let monitor = MonitorSelector::parse(source, monitor)?;
                let index = base.strip_prefix('^').and_then(|index| index.parse().ok());
                if index.is_none() && base != "focused" {
                    return Err(bad("descriptor"));
                }
                Base::On(monitor, index)
            }
            None if base.is_empty() => return Err(bad("descriptor")),
            None => Base::parse(base),
        };
        Ok((base, filter))
    }
}

impl Base {
    fn parse(text: &str) -> Self {
        match text {
            "next" => Self::Next,
            "prev" => Self::Prev,
            "older" | "last" => Self::Older,
            "newer" => Self::Newer,
            "newest" => Self::Newest,
            "any" => Self::Any,
            "focused" => Self::Focused,
            _ => {
                let index = text.strip_prefix('^').and_then(|index| index.parse().ok());
                match (index, parse_id(text)) {
                    (Some(index), _) => Self::Index(index),
                    (_, Some(id)) => Self::Id(id, text.into()),
                    _ => Self::Name(text.into()),
                }
            }
        }
    }
}

impl State {
    pub fn desktops(&self) -> &[Desktop] {
        &self.desktops
    }

    fn position(&self, id: DesktopId) -> Option<usize> {
        self.desktops.iter().position(|desktop| desktop.id == id)
    }

    pub(crate) fn desktop(&self, id: DesktopId) -> &Desktop {
        let mut desktops = self.desktops.iter();
        desktops
            .find(|desktop| desktop.id == id)
            .expect("desktops in use exist")
    }

    pub(crate) fn desktop_mut(&mut self, id: DesktopId) -> &mut Desktop {
        let mut desktops = self.desktops.iter_mut();
        desktops
            .find(|desktop| desktop.id == id)
            .expect("desktops in use exist")
    }

    pub(crate) fn desktop_matches(
        &self,
        id: DesktopId,
        from: DesktopId,
        filter: &DesktopFilter,
    ) -> bool {
        filter.0.iter().all(|&(property, wanted)| {
            let holds = match property {
                Property::Occupied => self.tree().root(id).is_some(),
                Property::Focused => id == self.shown(),
                Property::Active => self.is_active(id),
                Property::Layout(layout) => self.desktop(id).layout == layout,
                Property::UserLayout(layout) => self.desktop(id).chosen_layout() == layout,
                Property::Local => self.desktop(id).monitor == self.desktop(from).monitor,
                Property::Never => false,
            };
            holds == wanted
        })
    }

    /// Finds the desktop that a selector names. The error is empty if none fits,
    /// as in bspwm, unless there is no such name.
    pub(crate) fn find_desktop(
        &self,
        selector: &DesktopSelector,
        from: DesktopId,
    ) -> Result<DesktopId, String> {
        let mut parts = selector.parts.iter();
        let (base, filter) = parts.next_back().ok_or_else(String::new)?;
        let from = if parts.len() == 0 {
            from
        } else {
            parts.try_fold(self.shown(), |from, (base, filter)| {
                self.find_desktop_part(base, filter, from)
            })?
        };
        self.find_desktop_part(base, filter, from)
    }

    fn find_desktop_part(
        &self,
        base: &Base,
        filter: &DesktopFilter,
        from: DesktopId,
    ) -> Result<DesktopId, String> {
        let fits = |id: &DesktopId| self.desktop_matches(*id, from, filter);
        let ids = || self.desktops.iter().map(|desktop| desktop.id);
        let start = self.position(from).unwrap_or_default();
        let recall = |older| {
            let fits = |place: &Place| place.desktop != from && fits(&place.desktop);
            self.history.recall(older, fits).map(|place| place.desktop)
        };
        let named = |name: &str| {
            let mut found = self.desktops.iter().filter(|d| d.name == name).peekable();
            if found.peek().is_none() {
                return Err(format!("There is no desktop '{name}'.\n"));
            }
            Ok(found.map(|desktop| desktop.id).find(fits))
        };
        let found = match base {
            Base::Next => ids().skip(start + 1).chain(ids().take(start)).find(fits),
            Base::Prev => {
                let before = ids().take(start).rev();
                before.chain(ids().skip(start + 1).rev()).find(fits)
            }
            Base::Older => recall(true),
            Base::Newer => recall(false),
            Base::Newest => {
                let mut desktops = self.history.newest_first().map(|place| place.desktop);
                desktops.find(fits)
            }
            Base::Any => ids().find(fits),
            Base::Focused => Some(self.shown()).filter(fits),
            Base::Index(index) => {
                let desktop = index.checked_sub(1).and_then(|at| self.desktops.get(at));
                let error = || format!("There is no desktop '^{index}'.\n");
                Some(desktop.ok_or_else(error)?.id).filter(fits)
            }
            Base::Id(id, name) => match (named(name), self.position(DesktopId(*id))) {
                (Err(_), Some(_)) => Some(DesktopId(*id)).filter(fits),
                (found, _) => found?,
            },
            Base::Name(name) => named(name)?,
            Base::On(selector, index) => {
                let id = self.find_monitor(selector, self.desktop(from).monitor)?;
                match index {
                    None => Some(self.monitor(id).shown).filter(fits),
                    Some(index) => {
                        let mut there = self.desktops.iter().filter(|d| d.monitor == id);
                        let desktop = index.checked_sub(1).and_then(|at| there.nth(at));
                        desktop.map(|desktop| desktop.id).filter(fits)
                    }
                }
            }
        };
        found.ok_or_else(String::new)
    }

    pub(crate) fn add_desktop(&mut self, monitor: MonitorId, name: String) -> DesktopId {
        self.last_desktop += 1;
        let id = DesktopId(self.last_desktop);
        let desktop = Desktop::new(id, name, self.monitor(monitor));
        self.desktops.push(desktop);
        self.sort_desktops();
        self.choose_layouts();
        id
    }

    /// The desktops of a monitor, in order.
    pub(crate) fn desktops_on(&self, monitor: MonitorId) -> Vec<DesktopId> {
        let desktops = self.desktops.iter().filter(|d| d.monitor == monitor);
        desktops.map(|desktop| desktop.id).collect()
    }

    /// The one of these desktops that had the focus last.
    pub(crate) fn latest_of(&self, desktops: &[DesktopId]) -> Option<DesktopId> {
        let mut recent = self.history.newest_first().map(|place| place.desktop);
        recent.find(|id| desktops.contains(id))
    }

    /// Makes a monitor show the desktop that the user saw last there, other than
    /// `without`. Does nothing if there is no other.
    fn replace_shown(&mut self, monitor: MonitorId, without: DesktopId) -> Option<DesktopId> {
        let mut others = self.desktops_on(monitor);
        others.retain(|&id| id != without);
        let next = self.latest_of(&others).or(others.first().copied())?;
        self.monitor_mut(monitor).shown = next;
        Some(next)
    }

    fn remove_desktop(&mut self, id: DesktopId, heir: DesktopId) -> Result<(), String> {
        let is_active = self.is_active(id);
        let is_shown = self.shown() == id;
        let monitor = self.desktop(id).monitor;
        let sticky = if is_active {
            self.sticky_nodes(id)
        } else {
            Vec::new()
        };
        // The focus stays on a sticky node, as when another desktop is shown.
        let focus = self.desktop(id).focus.filter(|id| sticky.contains(id));
        if let Some(root) = self.tree().root(id) {
            let node = self.desktop(heir).focus;
            let to = Place {
                desktop: heir,
                node,
            };
            // Without the desktop its windows would be lost.
            if !self.transfer(root, to, false) {
                return Err(String::new());
            }
        }
        self.history.forget(|place| place.desktop == id);
        if is_active {
            let next = self.replace_shown(monitor, id).unwrap_or(heir);
            self.monitor_mut(monitor).shown = id;
            for id in sticky {
                if self.tree().desktop_of(id) != Some(next) {
                    let node = self.desktop(next).focus;
                    let desktop = next;
                    self.transfer(id, Place { desktop, node }, false);
                }
            }
            if is_shown {
                self.show(next, focus);
            } else {
                self.monitor_mut(monitor).shown = next;
                self.activate(next);
            }
        }
        self.desktops.retain(|desktop| desktop.id != id);
        Ok(())
    }

    /// Notes that a monitor without the focus shows another desktop now.
    fn activate(&mut self, id: DesktopId) {
        let place = Place {
            desktop: id,
            node: None,
        };
        let near = self.desktops_on(self.desktop(id).monitor);
        self.history.record(place, false, &near);
        if id != self.shown() {
            self.refocus(id, None);
        }
    }

    /// Gives a desktop to another monitor. To `follow` is to keep the focus on it.
    /// Its old monitor is left without one to show if it was the last there.
    pub(crate) fn move_desktop(&mut self, id: DesktopId, to: MonitorId, follow: bool) -> bool {
        let from = self.desktop(id).monitor;
        if from == to {
            return false;
        }
        self.note_desktop(id, to, None);
        let was_active = self.is_active(id);
        let was_shown = self.shown() == id;
        let focus = self.desktop(id).focus;
        let sticky = if was_active {
            self.sticky_nodes(id)
        } else {
            Vec::new()
        };
        if was_shown {
            self.lose_focus(focus);
        }
        if let Some(at) = self.position(id) {
            let mut desktop = self.desktops.remove(at);
            desktop.monitor = to;
            self.desktops.push(desktop);
            self.sort_desktops();
        }
        let next = if was_active {
            self.replace_shown(from, id)
        } else {
            None
        };
        if let Some(next) = next {
            if was_shown && !follow {
                self.show(next, None);
            } else {
                self.activate(next);
            }
        }
        self.adapt_desktop(id, from, to);
        let place = next.unwrap_or(self.monitor(to).shown);
        for node in sticky.into_iter().filter(|_| place != id) {
            let to = Place {
                desktop: place,
                node: self.desktop(place).focus,
            };
            self.transfer(node, to, false);
        }
        if was_shown && follow {
            self.show(id, None);
        }
        self.arrange();
        true
    }

    fn adapt_desktop(&mut self, id: DesktopId, from: MonitorId, to: MonitorId) {
        let (from, to) = (self.monitor(from).area, self.monitor(to).area);
        for leaf in self.tree().leaves(id) {
            self.adapt(leaf, from, to);
        }
    }

    fn swap_desktops(&mut self, a: usize, b: usize, follow: bool) {
        let ids = [self.desktops[a].id, self.desktops[b].id];
        let monitors = [self.desktops[a].monitor, self.desktops[b].monitor];
        self.note_desktop(ids[0], monitors[1], Some(ids[1]));
        let shown = self.shown();
        let were_active = ids.map(|id| self.is_active(id));
        self.desktops.swap(a, b);
        if monitors[0] == monitors[1] {
            // As in bspwm, which hides and shows both.
            if ids.contains(&shown) {
                self.show(shown, None);
            } else if let Some(at) = were_active.iter().position(|&active| active) {
                self.refocus(ids[at], None);
            }
            return;
        }
        let sticky = [0, 1].map(|i| {
            if were_active[i] {
                self.sticky_nodes(ids[i])
            } else {
                Vec::new()
            }
        });
        for i in [0, 1] {
            let other = monitors[1 - i];
            let desktop = self.desktop_mut(ids[i]);
            (desktop.monitor, desktop.home) = (other, None);
            if were_active[i] {
                self.monitor_mut(monitors[i]).shown = ids[1 - i];
            }
        }
        self.adapt_desktop(ids[0], monitors[0], monitors[1]);
        self.adapt_desktop(ids[1], monitors[1], monitors[0]);
        self.history.forget(|place| ids.contains(&place.desktop));
        self.arrange();
        for (i, nodes) in sticky.into_iter().enumerate() {
            for node in nodes {
                let desktop = ids[1 - i];
                let node_there = self.desktop(desktop).focus;
                self.transfer(
                    node,
                    Place {
                        desktop,
                        node: node_there,
                    },
                    false,
                );
            }
        }
        for i in [0, 1] {
            let next = if follow { ids[i] } else { ids[1 - i] };
            if ids[i] == shown {
                self.show(next, None);
            } else if were_active[i] {
                self.refocus(next, None);
            }
        }
    }

    pub(crate) fn act_on_desktop(
        &mut self,
        id: DesktopId,
        from: DesktopId,
        action: DesktopAction,
    ) -> Result<(), String> {
        let at = self.position(id).ok_or_else(String::new)?;
        let monitor = self.desktops[at].monitor;
        let there = self.desktops_on(monitor).len();
        // Where the first and last desktop of its monitor are.
        let first = self.desktops.iter().position(|d| d.monitor == monitor);
        let first = first.unwrap_or_default();
        let last = first + there - 1;
        match action {
            DesktopAction::Focus(selector) => {
                let to = selector.map_or(Ok(id), |s| self.find_desktop(&s, from))?;
                self.show(to, None);
            }
            DesktopAction::Activate(selector) => {
                let to = selector.map_or(Ok(id), |s| self.find_desktop(&s, from))?;
                let monitor = self.desktop(to).monitor;
                if monitor == self.focused_monitor() || self.is_active(to) {
                    return Err(String::new());
                }
                for id in self.sticky_nodes(self.monitor(monitor).shown) {
                    let node = self.desktop(to).focus;
                    self.transfer(id, Place { desktop: to, node }, false);
                }
                self.monitor_mut(monitor).shown = to;
                self.activate(to);
            }
            DesktopAction::Swap { with, follow } => {
                let other = self.find_desktop(&with, from)?;
                let other = self.position(other).filter(|&other| other != at);
                self.swap_desktops(at, other.ok_or_else(String::new)?, follow);
            }
            DesktopAction::ToMonitor { .. } if there == 1 => return Err(String::new()),
            DesktopAction::ToMonitor {
                monitor: selector,
                follow,
            } => {
                let to = self.find_monitor(&selector, self.desktop(from).monitor)?;
                if to == monitor {
                    return Err(String::new());
                }
                self.history.forget(|place| place.desktop == id);
                self.move_desktop(id, to, follow);
                self.desktop_mut(id).home = None;
            }
            // At either end it goes past all others of its monitor.
            DesktopAction::Bubble { forward: true } if at == last => {
                let steps = (first..last).rev();
                steps.for_each(|i| self.swap_desktops(i, i + 1, false));
            }
            DesktopAction::Bubble { forward: true } => self.swap_desktops(at, at + 1, false),
            DesktopAction::Bubble { forward: false } if at == first => {
                (first..last).for_each(|i| self.swap_desktops(i, i + 1, false));
            }
            DesktopAction::Bubble { forward: false } => self.swap_desktops(at, at - 1, false),
            DesktopAction::SetLayout(layout) => {
                let old = self.desktops[at].chosen_layout();
                let new = layout.unwrap_or(match old {
                    Layout::Tiled => Layout::Monocle,
                    Layout::Monocle => Layout::Tiled,
                });
                if new == old {
                    return Err(String::new());
                }
                let desktop = &mut self.desktops[at];
                (desktop.layout, desktop.user_layout) = (new, None);
                self.arrange();
            }
            DesktopAction::Rename(name) => self.desktops[at].name = name,
            DesktopAction::Remove if there == 1 => return Err(String::new()),
            DesktopAction::Remove => {
                let heir = if at == first { at + 1 } else { at - 1 };
                let heir = self.desktops[heir].id;
                self.remove_desktop(id, heir)?;
            }
        }
        Ok(())
    }

    pub(crate) fn act_on_monitor(
        &mut self,
        id: MonitorId,
        from: MonitorId,
        action: MonitorAction,
    ) -> Result<(), String> {
        let mut there = self.desktops_on(id);
        if matches!(action, MonitorAction::SetDesktops(_)) {
            // Not those that wait for their own monitor, unless there are no others.
            let is_own = |id: &DesktopId| self.desktop(*id).home.is_none();
            let own: Vec<_> = there.iter().copied().filter(is_own).collect();
            there = if own.is_empty() { there } else { own };
        }
        let added = match &action {
            MonitorAction::SetDesktops(names) => names.len().saturating_sub(there.len()),
            MonitorAction::AddDesktops(names) => names.len(),
            _ => 0,
        };
        if self.desktops.len() + added > MAX_DESKTOPS {
            return Err(format!("There can be {MAX_DESKTOPS} desktops at most.\n"));
        }
        match action {
            MonitorAction::SetDesktops(names) => {
                let count = names.len();
                for (at, name) in names.into_iter().enumerate() {
                    match there.get(at) {
                        Some(&desktop) => self.desktop_mut(desktop).name = name,
                        None => _ = self.add_desktop(id, name),
                    }
                }
                for &desktop in there.iter().skip(count) {
                    if desktop == self.shown() {
                        self.show(there[count - 1], None);
                    }
                    self.remove_desktop(desktop, self.shown())?;
                }
            }
            MonitorAction::AddDesktops(names) => {
                for name in names {
                    self.add_desktop(id, name);
                }
            }
            MonitorAction::OrderDesktops(names) => {
                let first = self.desktops.iter().position(|d| d.monitor == id);
                let first = first.unwrap_or_default();
                for (at, name) in names.iter().enumerate().take(there.len()) {
                    // The first of that name, on any monitor.
                    if let Some(from) = self.desktops.iter().position(|d| d.name == *name)
                        && self.desktops[from].monitor == id
                        && from != first + at
                    {
                        self.swap_desktops(first + at, from, false);
                    }
                }
            }
            MonitorAction::Focus(selector) => {
                let to = selector.map_or(Ok(id), |s| self.find_monitor(&s, from))?;
                self.show(self.monitor(to).shown, None);
            }
            MonitorAction::Swap(selector) => {
                let other = self.find_monitor(&selector, from)?;
                if other == id {
                    return Err(String::new());
                }
                let at = |id| self.monitors.iter().position(|m| m.id == id);
                if let Some((a, b)) = at(id).zip(at(other)) {
                    self.monitors.swap(a, b);
                    self.sort_desktops();
                    self.note_monitors("monitor_swap", [id, other]);
                }
            }
            MonitorAction::Rename(name) => self.monitor_mut(id).name = name,
        }
        Ok(())
    }

    /// A desktop in the shape of `bspc query -T -d`.
    pub(crate) fn describe_desktop(&self, desktop: &Desktop) -> Value {
        let root = self.tree().root(desktop.id);
        json!({
            "name": desktop.name,
            "id": desktop.id,
            "layout": desktop.layout,
            "userLayout": desktop.chosen_layout(),
            "windowGap": desktop.window_gap,
            "borderWidth": desktop.border_width.unwrap_or(self.config.border_width),
            "padding": desktop.padding,
            "focusedNodeId": desktop.focus.map_or(0, |id| id.0),
            "root": root.map(|id| self.describe(id)),
        })
    }
}
