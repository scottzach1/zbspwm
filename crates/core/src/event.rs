//! What `bspc subscribe` tells besides reports, in the words of bspwm.
//!
//! Most events come from comparing the state with how it was before, so that none
//! can be missing. Only what this cannot tell is noted when it happens, such as
//! that two windows have changed places, or next to what one was inserted.

use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};

use crate::command::Flag;
use crate::tree::Kind;
use crate::{
    Desktop, DesktopId, Direction, Flags, Layer, Layout, Mode, Monitor, MonitorId, NodeId, Place,
    PointerAction, Presel, Rect, State,
};

/// Enough for any command that makes sense.
const MAX_NOTED: usize = 10_000;

/// Every kind, in the order of their bits.
const KINDS: [&str; 28] = [
    "report",
    "monitor_add",
    "monitor_rename",
    "monitor_remove",
    "monitor_swap",
    "monitor_focus",
    "monitor_geometry",
    "desktop_add",
    "desktop_rename",
    "desktop_remove",
    "desktop_swap",
    "desktop_transfer",
    "desktop_focus",
    "desktop_activate",
    "desktop_layout",
    "node_add",
    "node_remove",
    "node_swap",
    "node_transfer",
    "node_focus",
    "node_activate",
    "node_presel",
    "node_stack",
    "node_geometry",
    "node_state",
    "node_flag",
    "node_layer",
    "pointer_action",
];

/// The kinds of events that a subscriber wants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Topics(u32);

impl Topics {
    pub const REPORT: Self = Self(1);

    /// One kind, a group such as `node`, or `all`.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        let is_group = matches!(word, "monitor" | "desktop" | "node");
        let fits = |kind: &str| {
            word == "all" || word == kind || is_group && kind.split('_').next() == Some(word)
        };
        let bits = (0..KINDS.len()).filter(|&at| fits(KINDS[at]));
        let bits = bits.fold(0, |bits, at| bits | 1 << at);
        (bits != 0).then_some(Self(bits))
    }

    #[must_use]
    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn has_report(self) -> bool {
        self.0 & 1 == 1
    }

    /// Whether there is more than the report.
    pub fn has_events(self) -> bool {
        self.0 > 1
    }

    pub fn include(self, event: &Event) -> bool {
        let kind = event.0.split(' ').next();
        let at = KINDS.iter().position(|&other| Some(other) == kind);
        at.is_some_and(|at| self.0 >> at & 1 == 1)
    }
}

/// A line that starts with its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event(String);

impl Event {
    pub fn line(&self) -> &str {
        &self.0
    }
}

/// How bspwm writes a number that stands for something.
pub(crate) struct Id(pub(crate) u32);

impl Display for Id {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:08X}", self.0)
    }
}

/// How it writes a place on screen.
struct Geometry(Rect);

impl Display for Geometry {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.0;
        write!(f, "{width}x{height}+{x}+{y}")
    }
}

/// The events since the last ones were taken.
#[derive(Clone, Debug)]
pub(crate) struct Watch {
    before: Glance,
    noted: Vec<Event>,
}

/// What matters of a state.
#[derive(Clone, Debug)]
struct Glance {
    monitors: Vec<Monitor>,
    desktops: Vec<Desktop>,
    nodes: BTreeMap<NodeId, Seen>,
    monitor: MonitorId,
    desktop: DesktopId,
    node: Option<NodeId>,
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    desktop: DesktopId,
    is_window: bool,
    mode: Mode,
    layer: Layer,
    flags: Flags,
    presel: Option<Presel>,
    /// The size without borders, and where they start. Only of windows.
    geometry: Rect,
}

fn state_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Tiled => "tiled",
        Mode::PseudoTiled => "pseudo_tiled",
        Mode::Floating => "floating",
        Mode::Fullscreen => "fullscreen",
    }
}

impl State {
    /// Starts to gather events, if that has not started yet.
    pub fn watch(&mut self) {
        if self.watch.is_none() {
            let before = self.glance();
            let noted = Vec::new();
            self.watch = Some(Watch { before, noted });
        }
    }

    pub fn stop_watching(&mut self) {
        self.watch = None;
    }

    /// What has happened since the last call.
    pub fn take_events(&mut self) -> Vec<Event> {
        let Some(watch) = self.watch.take() else {
            return Vec::new();
        };
        let now = self.glance();
        let events = self.compare(&watch.before, &now, watch.noted);
        self.watch = Some(Watch {
            before: now,
            noted: Vec::new(),
        });
        events
    }

    /// Notes something that comparing would not find.
    pub(crate) fn note(&mut self, kind: &str, details: &[&dyn Display]) {
        if let Some(watch) = &mut self.watch
            && watch.noted.len() < MAX_NOTED
        {
            let details = details.iter().map(|detail| format!(" {detail}"));
            let line = format!("{kind}{}\n", details.collect::<String>());
            watch.noted.push(Event(line));
        }
    }

    pub(crate) fn note_monitors(&mut self, kind: &str, ids: [MonitorId; 2]) {
        self.note(kind, &[&Id(ids[0].0), &Id(ids[1].0)]);
    }

    /// The desktop goes to a monitor, or changes places with one there.
    pub(crate) fn note_desktop(&mut self, id: DesktopId, to: MonitorId, other: Option<DesktopId>) {
        let from = Id(self.desktop(id).monitor.0);
        let (id, to) = (Id(id.0), Id(to.0));
        match other {
            Some(other) => self.note("desktop_swap", &[&from, &id, &to, &Id(other.0)]),
            None => self.note("desktop_transfer", &[&from, &id, &to]),
        }
    }

    /// The node is new, next to another one.
    pub(crate) fn note_added(&mut self, id: NodeId, on: DesktopId, beside: Option<NodeId>) {
        let at = Id(beside.map_or(0, |at| at.0));
        let monitor = Id(self.desktop(on).monitor.0);
        self.note("node_add", &[&monitor, &Id(on.0), &at, &Id(id.0)]);
    }

    pub(crate) fn note_removed(&mut self, id: NodeId, on: DesktopId) {
        let monitor = Id(self.desktop(on).monitor.0);
        self.note("node_remove", &[&monitor, &Id(on.0), &Id(id.0)]);
    }

    /// The node goes next to another place, or changes places with it.
    pub(crate) fn note_node(&mut self, kind: &str, id: NodeId, from: DesktopId, to: Place) {
        let [monitor, other] = [from, to.desktop].map(|on| Id(self.desktop(on).monitor.0));
        let at = Id(to.node.map_or(0, |node| node.0));
        let (from, to) = (Id(from.0), Id(to.desktop.0));
        self.note(kind, &[&monitor, &from, &Id(id.0), &other, &to, &at]);
    }

    /// The window is now just above or below another in the stack.
    pub(crate) fn note_stacking(&mut self, id: NodeId, is_above: bool, other: NodeId) {
        let side = if is_above { "above" } else { "below" };
        self.note("node_stack", &[&Id(id.0), &side, &Id(other.0)]);
    }

    /// The mouse starts or stops to move or resize a window. It also stops when the
    /// window closes, which then has no desktop.
    pub fn note_drag(&mut self, id: NodeId, action: PointerAction, begins: bool) {
        let desktop = self.tree.desktop_of(id).unwrap_or(self.shown());
        let monitor = Id(self.desktop(desktop).monitor.0);
        let moment = if begins { "begin" } else { "end" };
        let action = action.name();
        let (desktop, id) = (Id(desktop.0), Id(id.0));
        let details: [&dyn Display; 5] = [&monitor, &desktop, &id, &action, &moment];
        self.note("pointer_action", &details);
    }

    fn glance(&self) -> Glance {
        let see = |desktop, id| {
            let node = self.tree.get(id)?;
            let is_window = matches!(node.kind, Kind::Leaf(_));
            let geometry = is_window.then(|| self.frame(id));
            let seen = Seen {
                desktop,
                is_window,
                mode: node.shape.mode,
                layer: node.shape.layer,
                flags: node.flags,
                presel: node.presel,
                geometry: geometry.unwrap_or_default(),
            };
            Some((id, seen))
        };
        let on = |desktop: &Desktop| {
            let ids = self.tree.on_desktop(desktop.id).into_iter();
            ids.filter_map(|id| see(desktop.id, id)).collect::<Vec<_>>()
        };
        Glance {
            monitors: self.monitors.clone(),
            desktops: self.desktops.clone(),
            nodes: self.desktops.iter().flat_map(on).collect(),
            monitor: self.focused_monitor,
            desktop: self.shown(),
            node: self.focused(),
        }
    }

    /// First new monitors and desktops, then what has moved, and then what is gone,
    /// so that an event never names something unknown. The focus comes last.
    fn compare(&self, old: &Glance, new: &Glance, noted: Vec<Event>) -> Vec<Event> {
        let events = |lines: Vec<String>| lines.into_iter().map(|line| Event(line + "\n"));
        let mut all: Vec<_> = events(added(old, new)).collect();
        all.extend(noted);
        all.extend(events(removed(old, new)));
        all.extend(events(changed_places(old, new)));
        all.extend(events(changed_nodes(old, new, self.config.split_ratio)));
        all.extend(events(changed_focus(old, new)));
        all.extend(events(changed_geometry(old, new)));
        all
    }
}

impl Glance {
    fn find_monitor(&self, id: MonitorId) -> Option<&Monitor> {
        self.monitors.iter().find(|monitor| monitor.id == id)
    }

    fn find_desktop(&self, id: DesktopId) -> Option<&Desktop> {
        self.desktops.iter().find(|desktop| desktop.id == id)
    }

    /// The monitor, the desktop and the node.
    fn path(&self, id: NodeId, seen: &Seen) -> String {
        let monitor = self.find_desktop(seen.desktop).map_or(0, |d| d.monitor.0);
        format!("{} {} {}", Id(monitor), Id(seen.desktop.0), Id(id.0))
    }
}

/// New monitors and desktops.
fn added(old: &Glance, new: &Glance) -> Vec<String> {
    let mut lines = Vec::new();
    for monitor in &new.monitors {
        if old.find_monitor(monitor.id).is_none() {
            let (id, area) = (Id(monitor.id.0), Geometry(monitor.area));
            lines.push(format!("monitor_add {id} {} {area}", monitor.name));
        }
    }
    for desktop in &new.desktops {
        if old.find_desktop(desktop.id).is_none() {
            let (monitor, id) = (Id(desktop.monitor.0), Id(desktop.id.0));
            lines.push(format!("desktop_add {monitor} {id} {}", desktop.name));
        }
    }
    lines
}

/// Monitors and desktops that are gone.
fn removed(old: &Glance, new: &Glance) -> Vec<String> {
    let mut lines = Vec::new();
    for desktop in &old.desktops {
        if new.desktops.iter().all(|other| other.id != desktop.id) {
            let (monitor, id) = (Id(desktop.monitor.0), Id(desktop.id.0));
            lines.push(format!("desktop_remove {monitor} {id}"));
        }
    }
    for monitor in &old.monitors {
        if new.monitors.iter().all(|other| other.id != monitor.id) {
            lines.push(format!("monitor_remove {}", Id(monitor.id.0)));
        }
    }
    lines
}

/// Names, layouts and sizes of monitors and desktops.
fn changed_places(old: &Glance, new: &Glance) -> Vec<String> {
    let mut lines = Vec::new();
    for monitor in &new.monitors {
        let Some(old) = old.find_monitor(monitor.id) else {
            continue;
        };
        let id = Id(monitor.id.0);
        if monitor.name != old.name {
            lines.push(format!("monitor_rename {id} {} {}", old.name, monitor.name));
        }
        if monitor.area != old.area {
            lines.push(format!("monitor_geometry {id} {}", Geometry(monitor.area)));
        }
    }
    for desktop in &new.desktops {
        let Some(old) = old.find_desktop(desktop.id) else {
            continue;
        };
        let path = format!("{} {}", Id(desktop.monitor.0), Id(desktop.id.0));
        if desktop.name != old.name {
            lines.push(format!(
                "desktop_rename {path} {} {}",
                old.name, desktop.name
            ));
        }
        if desktop.layout != old.layout {
            let layout = match desktop.layout {
                Layout::Tiled => "tiled",
                Layout::Monocle => "monocle",
            };
            lines.push(format!("desktop_layout {path} {layout}"));
        }
    }
    lines
}

/// What is special about a node.
fn changed_nodes(old: &Glance, new: &Glance, usual_ratio: f64) -> Vec<String> {
    let mut lines = Vec::new();
    for (&id, seen) in &new.nodes {
        let path = new.path(id, seen);
        // A new one starts without anything special.
        let before = old.nodes.get(&id).copied();
        let was = before.unwrap_or(Seen {
            mode: Mode::default(),
            layer: Layer::default(),
            flags: Flags::default(),
            presel: None,
            geometry: Rect::default(),
            ..*seen
        });
        if seen.mode != was.mode {
            lines.push(format!("node_state {path} {} off", state_name(was.mode)));
            lines.push(format!("node_state {path} {} on", state_name(seen.mode)));
        }
        if seen.layer != was.layer {
            let layer = match seen.layer {
                Layer::Below => "below",
                Layer::Normal => "normal",
                Layer::Above => "above",
            };
            lines.push(format!("node_layer {path} {layer}"));
        }
        for (flag, name) in [
            (Flag::Hidden, "hidden"),
            (Flag::Sticky, "sticky"),
            (Flag::Private, "private"),
            (Flag::Locked, "locked"),
            (Flag::Marked, "marked"),
            (Flag::Tabbed, "tabbed"),
        ] {
            let value = seen.flags.has(flag);
            if value != was.flags.has(flag) {
                let value = if value { "on" } else { "off" };
                lines.push(format!("node_flag {path} {name} {value}"));
            }
        }
        match (was.presel, seen.presel) {
            (Some(_), None) => lines.push(format!("node_presel {path} cancel")),
            (was, Some(presel)) => {
                if was.is_none_or(|was| was.dir != presel.dir) {
                    let dir = match presel.dir {
                        Direction::West => "west",
                        Direction::South => "south",
                        Direction::North => "north",
                        Direction::East => "east",
                    };
                    lines.push(format!("node_presel {path} dir {dir}"));
                }
                if was.map_or(usual_ratio, |was| was.ratio) != presel.ratio {
                    lines.push(format!("node_presel {path} ratio {:.6}", presel.ratio));
                }
            }
            (None, None) => {}
        }
    }
    lines
}

/// What has the focus, here and elsewhere.
fn changed_focus(old: &Glance, new: &Glance) -> Vec<String> {
    let mut lines = Vec::new();
    if new.monitor != old.monitor {
        lines.push(format!("monitor_focus {}", Id(new.monitor.0)));
    }
    let has_other_desktop = (new.monitor, new.desktop) != (old.monitor, old.desktop);
    if has_other_desktop {
        let (monitor, desktop) = (Id(new.monitor.0), Id(new.desktop.0));
        lines.push(format!("desktop_focus {monitor} {desktop}"));
    }
    let node = |id: Option<NodeId>| {
        let id = id?;
        Some(new.path(id, new.nodes.get(&id)?))
    };
    if has_other_desktop || new.node != old.node {
        node(new.node)
            .into_iter()
            .for_each(|path| lines.push(format!("node_focus {path}")));
    }
    for monitor in new.monitors.iter().filter(|m| m.id != new.monitor) {
        if old
            .find_monitor(monitor.id)
            .is_none_or(|old| old.shown != monitor.shown)
        {
            let (id, desktop) = (Id(monitor.id.0), Id(monitor.shown.0));
            lines.push(format!("desktop_activate {id} {desktop}"));
        }
    }
    for desktop in new.desktops.iter().filter(|d| d.id != new.desktop) {
        if old.find_desktop(desktop.id).and_then(|old| old.focus) != desktop.focus {
            let path = node(desktop.focus).into_iter();
            path.for_each(|path| lines.push(format!("node_activate {path}")));
        }
    }
    lines
}

/// Where windows are.
fn changed_geometry(old: &Glance, new: &Glance) -> Vec<String> {
    let mut lines = Vec::new();
    for (&id, seen) in new.nodes.iter().filter(|(_, seen)| seen.is_window) {
        let was = old.nodes.get(&id).map(|old| old.geometry);
        let place = seen.geometry;
        // A floating window may still have to choose its size.
        if was != Some(place) && place.width > 0 && place.height > 0 {
            let path = new.path(id, seen);
            lines.push(format!("node_geometry {path} {}", Geometry(place)));
        }
    }
    lines
}
