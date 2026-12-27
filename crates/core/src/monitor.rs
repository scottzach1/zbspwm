//! Monitors, and selectors for them such as `east`, `^2` or `HDMI-A-1`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::command::direction;
use crate::config::is_border;
use crate::desktop::{Home, MAX_DESKTOPS, parse_id};
use crate::names::is_name;
use crate::selector::modifiers;
use crate::{Config, DesktopId, Direction, NodeId, Padding, Place, Rect, State};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct MonitorId(pub u32);

/// What bspwm calls a monitor without a name.
pub(crate) const UNNAMED: &str = "MONITOR";
/// What bspwm calls the first desktop of a monitor.
const NEW_DESKTOP: &str = "Desktop";

/// A place for desktops, of which it shows one. There is always at least one
/// monitor, and it keeps its desktops while no screen is connected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    pub id: MonitorId,
    pub name: String,
    /// The name of its screen, which the user cannot change. Empty before there is
    /// one.
    pub screen: String,
    pub shown: DesktopId,
    pub window_gap: i32,
    /// Of new desktops, if it is not the one of the settings.
    #[serde(default)]
    pub border_width: Option<i32>,
    /// Besides the room for bars.
    #[serde(default)]
    pub padding: Padding,
    /// Not saved, like the next one. The compositor tells them again.
    #[serde(skip)]
    pub area: Rect,
    /// What bars leave of it for tiled windows.
    #[serde(skip)]
    pub free_area: Rect,
}

impl Monitor {
    /// One that waits for its screen.
    pub(crate) fn new(id: MonitorId, shown: DesktopId, config: &Config) -> Self {
        Self {
            id,
            name: UNNAMED.into(),
            screen: String::new(),
            shown,
            window_gap: config.window_gap,
            border_width: None,
            padding: config.padding,
            area: Rect::default(),
            free_area: Rect::default(),
        }
    }
}

/// A connected screen, as the compositor describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    pub area: Rect,
    /// The part of it that bars leave free.
    pub free_area: Rect,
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

/// Picks a monitor, seen from a reference, which is the focused one by default.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorSelector {
    /// In `a#b`, `b` is seen from `a`.
    parts: Vec<(Base, MonitorFilter)>,
}

/// Properties that a monitor must have, or must not have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonitorFilter(Vec<(Property, bool)>);

#[derive(Clone, Debug, PartialEq)]
enum Base {
    Direction(Direction),
    Next,
    Prev,
    Older,
    Newer,
    Newest,
    Any,
    Focused,
    /// Its position, from 1. If there is none, it can still be a name.
    Index(usize, String),
    /// An id, or else a name.
    Id(u32, String),
    Name(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Property {
    /// The desktop that it shows has windows.
    Occupied,
    Focused,
}

impl MonitorFilter {
    fn parse(text: &str) -> Option<Self> {
        let property = |name: &str| {
            Some(match name {
                "occupied" => Property::Occupied,
                "focused" => Property::Focused,
                _ => return None,
            })
        };
        modifiers(text, property).map(Self)
    }

    /// Parses a filter on its own, such as `.occupied`.
    pub(crate) fn parse_alone(text: &str) -> Option<Self> {
        Self::parse(text.strip_prefix('.')?)
    }
}

impl MonitorSelector {
    /// Parses a selector. `source` is the command, for the error message.
    pub(crate) fn parse(source: &str, text: &str) -> Result<Self, String> {
        if let Some(name) = text.strip_prefix('%') {
            let parts = vec![(Base::Name(name.into()), MonitorFilter::default())];
            return Ok(Self { parts });
        }
        let part = |part: &str| {
            let (base, filter) = match part.split_once('.') {
                Some((base, words)) => (base, MonitorFilter::parse(words)),
                None => (part, Some(MonitorFilter::default())),
            };
            let error = || format!("{source}: Invalid modifier found in '{part}'.\n");
            let filter = filter.ok_or_else(error)?;
            let base = Base::parse(base);
            let error = || format!("{source}: Invalid descriptor found in '{part}'.\n");
            Ok((base.ok_or_else(error)?, filter))
        };
        let parts = text.split('#').map(part).collect::<Result<_, String>>()?;
        Ok(Self { parts })
    }
}

impl Base {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "" => return None,
            "next" => Self::Next,
            "prev" => Self::Prev,
            "older" | "last" => Self::Older,
            "newer" => Self::Newer,
            "newest" => Self::Newest,
            "any" => Self::Any,
            "focused" => Self::Focused,
            // Wayland has none, so it is the first one.
            "primary" => Self::Index(1, text.into()),
            _ => {
                let index = text.strip_prefix('^').and_then(|index| index.parse().ok());
                if let Ok(dir) = direction(text) {
                    Self::Direction(dir)
                } else if let Some(index) = index {
                    Self::Index(index, text.into())
                } else if let Some(id) = parse_id(text) {
                    Self::Id(id, text.into())
                } else {
                    Self::Name(text.into())
                }
            }
        })
    }
}

/// Whether one monitor comes before another: from the top, then from the left.
/// Not a total order, if some overlap.
fn is_before(a: Rect, b: Rect) -> bool {
    if a.y >= b.y + b.height {
        false
    } else if b.y >= a.y + a.height {
        true
    } else if a.x >= b.x + b.width {
        false
    } else if b.x >= a.x + a.width {
        true
    } else {
        let size = |rect: Rect| i64::from(rect.width) * i64::from(rect.height);
        size(a) > size(b)
    }
}

impl State {
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    /// The one with the keyboard.
    pub fn focused_monitor(&self) -> MonitorId {
        self.focused_monitor
    }

    pub(crate) fn monitor(&self, id: MonitorId) -> &Monitor {
        let mut monitors = self.monitors.iter();
        monitors
            .find(|monitor| monitor.id == id)
            .expect("monitors in use exist")
    }

    pub(crate) fn monitor_mut(&mut self, id: MonitorId) -> &mut Monitor {
        let mut monitors = self.monitors.iter_mut();
        monitors
            .find(|monitor| monitor.id == id)
            .expect("monitors in use exist")
    }

    /// The monitor of a desktop.
    pub(crate) fn monitor_with(&self, desktop: DesktopId) -> &Monitor {
        self.monitor(self.desktop(desktop).monitor)
    }

    /// Whether a desktop is on screen, on any monitor.
    pub fn is_active(&self, desktop: DesktopId) -> bool {
        self.monitor_with(desktop).shown == desktop
    }

    /// The monitor that a node is on.
    pub fn monitor_of(&self, id: NodeId) -> Option<MonitorId> {
        Some(self.desktop(self.tree.desktop_of(id)?).monitor)
    }

    pub(crate) fn monitor_matches(&self, id: MonitorId, filter: &MonitorFilter) -> bool {
        filter.0.iter().all(|&(property, wanted)| {
            let holds = match property {
                Property::Occupied => self.tree.root(self.monitor(id).shown).is_some(),
                Property::Focused => id == self.focused_monitor,
            };
            holds == wanted
        })
    }

    /// Finds the monitor that a selector names. The error is empty if none fits,
    /// as in bspwm, unless there is no such name.
    pub(crate) fn find_monitor(
        &self,
        selector: &MonitorSelector,
        from: MonitorId,
    ) -> Result<MonitorId, String> {
        let mut parts = selector.parts.iter();
        let (base, filter) = parts.next_back().ok_or_else(String::new)?;
        let from = if parts.len() == 0 {
            from
        } else {
            parts.try_fold(self.focused_monitor, |from, (base, filter)| {
                self.find_monitor_part(base, filter, from)
            })?
        };
        self.find_monitor_part(base, filter, from)
    }

    fn find_monitor_part(
        &self,
        base: &Base,
        filter: &MonitorFilter,
        from: MonitorId,
    ) -> Result<MonitorId, String> {
        let fits = |id: &MonitorId| self.monitor_matches(*id, filter);
        let ids = || self.monitors.iter().map(|monitor| monitor.id);
        let start = ids().position(|id| id == from).unwrap_or_default();
        let on = |place: Place| self.desktop(place.desktop).monitor;
        let recall = |older| {
            let fits = |place: &Place| on(*place) != from && fits(&on(*place));
            self.history.recall(older, fits).map(on)
        };
        let named = |name: &str| {
            let mut monitors = self.monitors.iter();
            let found = monitors.find(|monitor| monitor.name == name);
            let error = || format!("There is no monitor '{name}'.\n");
            Ok::<_, String>(Some(found.ok_or_else(error)?.id).filter(fits))
        };
        let found = match base {
            Base::Direction(dir) => {
                let origin = self.monitor(from).area;
                let others = self.monitors.iter().filter(|monitor| monitor.id != from);
                let loosely = self.config.directional_focus_is_loose;
                others
                    .filter(|m| origin.has_on_side(m.area, *dir, loosely) && fits(&m.id))
                    .min_by_key(|m| origin.boundary_distance(m.area, *dir))
                    .map(|m| m.id)
            }
            Base::Next => ids().skip(start + 1).chain(ids().take(start)).find(fits),
            Base::Prev => {
                let before = ids().take(start).rev();
                before.chain(ids().skip(start + 1).rev()).find(fits)
            }
            Base::Older => recall(true),
            Base::Newer => recall(false),
            Base::Newest => self.history.newest_first().map(on).find(fits),
            Base::Any => ids().find(fits),
            Base::Focused => Some(self.focused_monitor).filter(fits),
            Base::Index(index, name) => {
                match index.checked_sub(1).and_then(|at| self.monitors.get(at)) {
                    Some(monitor) => Some(monitor.id).filter(fits),
                    None => named(name)?,
                }
            }
            Base::Id(id, name) => match ids().find(|other| other.0 == *id) {
                Some(id) => Some(id).filter(fits),
                None => named(name)?,
            },
            Base::Name(name) => named(name)?,
        };
        found.ok_or_else(String::new)
    }

    /// Adjusts to the screens that are connected now. The desktops of a screen
    /// that is gone move to another one, and back when it returns. Without any
    /// screen, everything stays for the next one.
    pub fn set_screens(&mut self, screens: &[Screen]) {
        let Some(first) = screens.first() else {
            return;
        };
        let is_connected = |monitor: &Monitor| screens.iter().any(|s| s.name == monitor.screen);
        let mut changed = false;
        if !self.monitors.iter().any(is_connected) {
            // The focused one gets the first new screen.
            let old = self.focused_monitor;
            self.note_home(old);
            let monitor = self.monitor_mut(old);
            if monitor.name == UNNAMED || monitor.name == monitor.screen {
                monitor.name.clone_from(&first.name);
            }
            monitor.screen.clone_from(&first.name);
        }
        for screen in screens {
            let known = self.monitors.iter().find(|m| m.screen == screen.name);
            let id = match known {
                Some(monitor) => monitor.id,
                None => {
                    changed = true;
                    self.add_monitor(screen)
                }
            };
            changed |= self.set_monitor_area(id, screen.area, screen.free_area);
        }
        let gone = self
            .monitors
            .iter()
            .filter(|monitor| !is_connected(monitor));
        for id in gone.map(|monitor| monitor.id).collect::<Vec<_>>() {
            self.remove_monitor(id);
        }
        for at in 0..self.desktops.len() {
            let screen = &self.monitor(self.desktops[at].monitor).screen;
            if (self.desktops[at].home.as_ref()).is_some_and(|home| home.screen == *screen) {
                self.desktops[at].home = None;
            }
        }
        // The user can choose another order, until something moves.
        if changed {
            self.sort_monitors();
        }
        self.arrange();
        self.finish();
    }

    /// Sets the area of the focused monitor, which has no bars.
    pub fn set_area(&mut self, area: Rect) {
        self.set_monitor_area(self.focused_monitor, area, area);
        self.arrange();
    }

    /// Remembers where the desktops of a monitor belong, unless they are guests.
    fn note_home(&mut self, id: MonitorId) {
        let Monitor { screen, shown, .. } = self.monitor(id).clone();
        if !screen.is_empty() {
            for desktop in self.desktops.iter_mut().filter(|d| d.monitor == id) {
                desktop.home.get_or_insert_with(|| Home {
                    screen: screen.clone(),
                    shown: desktop.id == shown,
                });
            }
        }
    }

    /// Returns whether the monitor has moved or changed its size.
    fn set_monitor_area(&mut self, id: MonitorId, area: Rect, free_area: Rect) -> bool {
        let monitor = self.monitor_mut(id);
        let old = std::mem::replace(&mut monitor.area, area);
        monitor.free_area = free_area;
        // Unknown just after a restart, which is no change.
        let has_changed = old != area && old != Rect::default();
        if has_changed {
            let desktops = self.desktops.iter().filter(|d| d.monitor == id);
            for desktop in desktops.map(|desktop| desktop.id).collect::<Vec<_>>() {
                for id in self.tree.leaves(desktop) {
                    self.adapt(id, old, area);
                }
            }
        }
        has_changed
    }

    /// Moves a floating window to the same place in another area.
    pub(crate) fn adapt(&mut self, id: NodeId, from: Rect, to: Rect) {
        if let Some(node) = self.tree.get_mut(id)
            && let Some(rect) = node.shape.floating
        {
            node.shape.floating = Some(rect.adapted(from, to).clamp_to_window());
        }
    }

    /// Adapts the windows below a node that has moved to another desktop, unless it
    /// is one that is in the right place already.
    pub(crate) fn adapt_between(&mut self, id: NodeId, from: DesktopId, to: DesktopId) {
        let (from, to) = (self.monitor_with(from), self.monitor_with(to));
        let (from, to) = (from.area, to.area);
        let floating = self.tree.get(id).and_then(|node| node.shape.floating);
        let is_there = |rect| self.monitor(self.monitor_near(rect)).area == to;
        if from != to && !floating.is_some_and(is_there) {
            for leaf in self.tree.leaves_below(id) {
                self.adapt(leaf, from, to);
            }
        }
    }

    /// The monitor at a position.
    pub(crate) fn monitor_at(&self, x: i32, y: i32) -> Option<MonitorId> {
        let mut monitors = self.monitors.iter();
        let found = monitors.find(|monitor| monitor.area.contains(x, y));
        found.map(|monitor| monitor.id)
    }

    /// The monitor with the middle of a window, or else the closest.
    pub(crate) fn monitor_near(&self, rect: Rect) -> MonitorId {
        let (x, y) = rect.middle();
        let distance = |monitor: &&Monitor| {
            let (mx, my) = monitor.area.middle();
            i64::from(mx).abs_diff(x.into()) + i64::from(my).abs_diff(y.into())
        };
        let nearest = || self.monitors.iter().min_by_key(distance).map(|m| m.id);
        let found = self.monitor_at(x, y).or_else(nearest);
        found.unwrap_or(self.focused_monitor)
    }

    /// Next to what has the focus on the desktop that a monitor shows.
    pub(crate) fn place_on(&self, id: MonitorId) -> Place {
        self.place_at(self.monitor(id).shown)
    }

    fn add_monitor(&mut self, screen: &Screen) -> MonitorId {
        self.last_monitor += 1;
        let id = MonitorId(self.last_monitor);
        let guests = self.desktops.iter().filter_map(|desktop| {
            let home = desktop.home.as_ref();
            let home = home.filter(|home| home.screen == screen.name)?;
            Some((desktop.id, home.shown))
        });
        let guests: Vec<_> = guests.collect();
        let shown = guests.iter().find(|(_, shown)| *shown).map(|(id, _)| *id);
        self.monitors.push(Monitor {
            name: screen.name.clone(),
            screen: screen.name.clone(),
            area: screen.area,
            free_area: screen.free_area,
            // It shows none yet.
            ..Monitor::new(id, DesktopId::default(), &self.config)
        });
        for (desktop, _) in guests {
            let from = self.desktop(desktop).monitor;
            if self.desktops_on(from).len() == 1 {
                if self.desktops.len() >= MAX_DESKTOPS {
                    continue;
                }
                self.add_desktop(from, NEW_DESKTOP.into());
            }
            self.move_desktop(desktop, id, false);
        }
        if self.desktops_on(id).is_empty() {
            let is_full = self.desktops.len() >= MAX_DESKTOPS;
            let mut spare = self.desktops.iter().filter(|_| is_full);
            match spare.find(|desktop| !self.is_active(desktop.id)) {
                Some(spare) => _ = self.move_desktop(spare.id, id, false),
                None => _ = self.add_desktop(id, NEW_DESKTOP.into()),
            }
        }
        let there = self.desktops_on(id);
        let shown = shown.filter(|shown| there.contains(shown));
        // None, if it showed one of another monitor.
        let shown = shown.or_else(|| self.latest_of(&there));
        self.monitor_mut(id).shown = shown.unwrap_or(there[0]);
        id
    }

    fn remove_monitor(&mut self, id: MonitorId) {
        let mut others = self.monitors.iter().map(|monitor| monitor.id);
        let Some(heir) = Some(self.focused_monitor)
            .filter(|&focused| focused != id)
            .or_else(|| others.find(|&other| other != id))
        else {
            return;
        };
        self.note_home(id);
        let had_focus = self.focused_monitor == id;
        let shown = self.monitor(id).shown;
        if had_focus {
            self.show(self.monitor(heir).shown, None);
        }
        // Its sticky windows go to the desktop on screen there, one that the
        // user sees.
        for node in self.sticky_nodes(shown) {
            self.transfer(node, self.place_on(heir), false);
        }
        let desktops = self.desktops.iter().filter(|d| d.monitor == id);
        for desktop in desktops.map(|desktop| desktop.id).collect::<Vec<_>>() {
            self.move_desktop(desktop, heir, false);
        }
        self.monitors.retain(|monitor| monitor.id != id);
    }

    /// Brings monitors in the order of their places, and desktops in that of
    /// their monitors.
    fn sort_monitors(&mut self) {
        for at in 1..self.monitors.len() {
            for at in (1..=at).rev() {
                if is_before(self.monitors[at].area, self.monitors[at - 1].area) {
                    self.monitors.swap(at, at - 1);
                }
            }
        }
        self.sort_desktops();
    }

    pub(crate) fn sort_desktops(&mut self) {
        let order: Vec<_> = self.monitors.iter().map(|monitor| monitor.id).collect();
        self.desktops
            .sort_by_key(|d| order.iter().position(|&id| id == d.monitor));
    }

    pub(crate) fn has_valid_monitors(&self) -> bool {
        let desktops = |id| self.desktops.iter().filter(move |d| d.monitor == id);
        let is_valid = |monitor: &Monitor| {
            (1..=self.last_monitor).contains(&monitor.id.0)
                && is_name(&monitor.name)
                && monitor.screen.len() <= 255
                && i16::try_from(monitor.window_gap).is_ok()
                && monitor.border_width.is_none_or(is_border)
                && monitor.padding.is_valid()
                && desktops(monitor.id).any(|desktop| desktop.id == monitor.shown)
        };
        let ids = || self.monitors.iter().map(|monitor| monitor.id);
        let is_known = |id: MonitorId| ids().any(|other| other == id);
        let is_single = |id: MonitorId| ids().filter(|&other| other == id).count() == 1;
        let screens: BTreeSet<_> = self.monitors.iter().map(|m| &m.screen).collect();
        // Each has a desktop, so there cannot be more.
        self.monitors.len() <= self.desktops.len()
            && screens.len() == self.monitors.len()
            && self.last_monitor <= u32::MAX / 2
            && self.monitors.iter().all(is_valid)
            && ids().all(is_single)
            && is_known(self.focused_monitor)
            && self.desktops.iter().all(|d| is_known(d.monitor))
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
}
