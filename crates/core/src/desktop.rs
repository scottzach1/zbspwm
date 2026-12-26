//! Desktops, and selectors for them such as `^3`, `next.occupied` or `last`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::history::Place;
use crate::selector::modifiers;
use crate::{DesktopId, NodeId, State};

/// Far more than anyone needs, and few enough for the saved state.
pub(crate) const MAX_DESKTOPS: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desktop {
    pub id: DesktopId,
    pub name: String,
    pub window_gap: i32,
    #[serde(default)]
    pub layout: Layout,
    /// A window, or a split with everything below it. There is always one when
    /// the desktop has a window that is not hidden.
    pub focus: Option<NodeId>,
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
    Swap(DesktopSelector),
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
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopFilter(Vec<(Property, bool)>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Property {
    Occupied,
    /// The desktop on screen. bspwm calls it active on other monitors.
    Shown,
    Layout(Layout),
    /// Holds for every desktop while there is one monitor.
    Always,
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
                "focused" | "active" => Property::Shown,
                // Nothing but the user changes the layout.
                "tiled" | "user_tiled" => Property::Layout(Layout::Tiled),
                "monocle" | "user_monocle" => Property::Layout(Layout::Monocle),
                "local" => Property::Always,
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
        let part = |part: &str| {
            let (base, filter) = match part.split_once('.') {
                Some((base, modifiers)) => {
                    let filter = DesktopFilter::parse(modifiers);
                    let error = || format!("{source}: Invalid modifier found in '{part}'.\n");
                    (base, filter.ok_or_else(error)?)
                }
                None => (part, DesktopFilter::default()),
            };
            // Before a colon would be a monitor.
            if base.is_empty() || base.contains(':') {
                return Err(format!("{source}: Invalid descriptor found in '{part}'.\n"));
            }
            Ok((Base::parse(base), filter))
        };
        let parts = text.split('#').map(part).collect::<Result<_, String>>()?;
        Ok(Self { parts })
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

    pub(crate) fn desktop_matches(&self, id: DesktopId, filter: &DesktopFilter) -> bool {
        filter.0.iter().all(|&(property, wanted)| {
            let holds = match property {
                Property::Occupied => self.tree().root(id).is_some(),
                Property::Shown => id == self.shown(),
                Property::Layout(layout) => self.desktop(id).layout == layout,
                Property::Always => true,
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
        let fits = |id: &DesktopId| self.desktop_matches(*id, filter);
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
        };
        found.ok_or_else(String::new)
    }

    fn add_desktop(&mut self, name: String) {
        self.last_desktop += 1;
        self.desktops.push(Desktop {
            id: DesktopId(self.last_desktop),
            name,
            window_gap: self.config.window_gap,
            layout: Layout::default(),
            focus: None,
        });
    }

    fn remove_desktop(&mut self, id: DesktopId, heir: DesktopId) -> Result<(), String> {
        let is_shown = self.shown() == id;
        let sticky = if is_shown {
            self.sticky_nodes()
        } else {
            Vec::new()
        };
        // The focus stays on a sticky node, as when another desktop is shown.
        let focus = self.focused().filter(|id| sticky.contains(id));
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
        if is_shown {
            let last = self.history.newest_first().next();
            let mut others = self.desktops.iter().map(|desktop| desktop.id);
            let first = others.find(|&other| other != id);
            let next = last.map(|place| place.desktop).or(first).unwrap_or(heir);
            for id in sticky {
                if self.tree().desktop_of(id) != Some(next) {
                    let node = self.desktop(next).focus;
                    let desktop = next;
                    self.transfer(id, Place { desktop, node }, false);
                }
            }
            self.show(next, focus);
        }
        self.desktops.retain(|desktop| desktop.id != id);
        Ok(())
    }

    fn swap_desktops(&mut self, a: usize, b: usize) {
        self.desktops.swap(a, b);
        // As in bspwm, which hides and shows both.
        if [self.desktops[a].id, self.desktops[b].id].contains(&self.shown()) {
            self.show(self.shown(), None);
        }
    }

    pub(crate) fn act_on_desktop(
        &mut self,
        id: DesktopId,
        from: DesktopId,
        action: DesktopAction,
    ) -> Result<(), String> {
        let at = self.position(id).ok_or_else(String::new)?;
        let last = self.desktops.len() - 1;
        match action {
            DesktopAction::Focus(selector) => {
                let to = selector.map_or(Ok(id), |s| self.find_desktop(&s, from))?;
                self.show(to, None);
            }
            DesktopAction::Swap(selector) => {
                let other = self.find_desktop(&selector, from)?;
                let other = self.position(other).filter(|&other| other != at);
                self.swap_desktops(at, other.ok_or_else(String::new)?);
            }
            // At either end it goes past all others.
            DesktopAction::Bubble { forward: true } if at == last => {
                (0..last).rev().for_each(|i| self.swap_desktops(i, i + 1));
            }
            DesktopAction::Bubble { forward: true } => self.swap_desktops(at, at + 1),
            DesktopAction::Bubble { forward: false } if at == 0 => {
                (0..last).for_each(|i| self.swap_desktops(i, i + 1));
            }
            DesktopAction::Bubble { forward: false } => self.swap_desktops(at, at - 1),
            DesktopAction::SetLayout(layout) => {
                let old = self.desktops[at].layout;
                let new = layout.unwrap_or(match old {
                    Layout::Tiled => Layout::Monocle,
                    Layout::Monocle => Layout::Tiled,
                });
                if new == old {
                    return Err(String::new());
                }
                self.desktops[at].layout = new;
                self.arrange();
            }
            DesktopAction::Rename(name) => self.desktops[at].name = name,
            DesktopAction::Remove if last == 0 => return Err(String::new()),
            DesktopAction::Remove => {
                let heir = self.desktops[at.checked_sub(1).unwrap_or(1)].id;
                self.remove_desktop(id, heir)?;
            }
        }
        Ok(())
    }

    pub(crate) fn act_on_monitor(&mut self, action: MonitorAction) -> Result<(), String> {
        let count = match &action {
            MonitorAction::SetDesktops(names) => names.len(),
            MonitorAction::AddDesktops(names) => self.desktops.len() + names.len(),
            MonitorAction::OrderDesktops(_) => 0,
        };
        if count > MAX_DESKTOPS {
            return Err(format!("There can be {MAX_DESKTOPS} desktops at most.\n"));
        }
        match action {
            MonitorAction::SetDesktops(names) => {
                let count = names.len();
                for (at, name) in names.into_iter().enumerate() {
                    match self.desktops.get_mut(at) {
                        Some(desktop) => desktop.name = name,
                        None => self.add_desktop(name),
                    }
                }
                while let Some(id) = self.desktops.get(count).map(|desktop| desktop.id) {
                    if id == self.shown() {
                        self.show(self.desktops[count - 1].id, None);
                    }
                    self.remove_desktop(id, self.shown())?;
                }
            }
            MonitorAction::AddDesktops(names) => {
                names.into_iter().for_each(|name| self.add_desktop(name));
            }
            MonitorAction::OrderDesktops(names) => {
                for (at, name) in names.iter().enumerate().take(self.desktops.len()) {
                    if let Some(from) = self.desktops.iter().position(|d| d.name == *name)
                        && from != at
                    {
                        self.swap_desktops(at, from);
                    }
                }
            }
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
            "userLayout": desktop.layout,
            "windowGap": desktop.window_gap,
            "borderWidth": self.config.border_width,
            "focusedNodeId": desktop.focus.map_or(0, |id| id.0),
            "root": root.map(|id| self.describe(id)),
        })
    }
}
