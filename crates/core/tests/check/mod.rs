//! What must always hold for the state. Also used by `fuzz/`.

use std::collections::{BTreeMap, BTreeSet};

use zbspwm_core::{Flag, Mode, NodeId, State};

pub fn check(state: &State, windows: usize, at: &str) {
    let tree = state.tree();
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    for desktop in state.desktops() {
        let leaves = tree.leaves(desktop.id);
        seen.extend(&leaves);
        let on = desktop.focus.map(|id| tree.desktop_of(id));
        let is_visible = |id: &NodeId| !tree.is_hidden(*id);
        let has_visible = leaves.iter().any(is_visible);
        let expected = has_visible.then_some(Some(desktop.id));
        assert_eq!(on, expected, "{at}: focus of desktop {}", desktop.name);
        assert!(desktop.focus.iter().all(is_visible), "{at}: hidden focus");
    }
    assert_eq!(seen.len(), windows, "{at}: windows on desktops");
    assert_eq!(tree.windows().count(), windows, "{at}: windows");
    let mut monitors = Vec::new();
    for desktop in state.desktops() {
        if monitors.last() != Some(&desktop.monitor) {
            monitors.push(desktop.monitor);
        }
    }
    // In the same order, each with a desktop, and one of those on screen.
    let expected: Vec<_> = state.monitors().iter().map(|m| m.id).collect();
    assert_eq!(monitors, expected, "{at}: desktops of monitors");
    let active = state.desktops().iter().filter(|d| state.is_active(d.id));
    let active: Vec<_> = active.collect();
    let on: Vec<_> = active.iter().map(|desktop| desktop.monitor).collect();
    assert_eq!(on, expected, "{at}: desktops on screen");
    assert!(monitors.contains(&state.focused_monitor()), "{at}: monitor");
    let mut shown: Vec<_> = active.iter().flat_map(|d| tree.leaves(d.id)).collect();
    shown.retain(|&id| !tree.is_hidden(id));
    // Of several tabs, exactly one is on screen, and it has the focus if any has.
    let placed: BTreeSet<_> = state.placements().iter().map(|p| p.node).collect();
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for &id in &shown {
        if let Some(group) = tree.group_of(id).filter(|_| !tree.is_vacant(id)) {
            groups.entry(group).or_default().push(id);
        }
    }
    for tabs in groups.values() {
        let on_screen = tabs.iter().filter(|id| placed.contains(id)).count();
        assert_eq!(on_screen, 1, "{at}: tabs on screen");
        let has_focus = |id: &&NodeId| active.iter().any(|d| d.focus == Some(**id));
        let focused = tabs.iter().find(has_focus);
        assert!(focused.is_none_or(|id| placed.contains(id)), "{at}: focus");
    }
    shown.retain(|&id| placed.contains(&id) || tree.group_of(id).is_none());
    assert_eq!(state.placements().len(), shown.len(), "{at}: placements");
    for id in state
        .desktops()
        .iter()
        .flat_map(|desktop| tree.on_desktop(desktop.id))
    {
        let is_sticky = tree.get(id).is_some_and(|node| node.flags.sticky);
        let is_active = tree.desktop_of(id).is_some_and(|id| state.is_active(id));
        assert!(!is_sticky || is_active, "{at}: {id:?} is sticky");
    }
    let places: Vec<_> = state
        .colored()
        .into_iter()
        .map(|(place, _)| place)
        .collect();
    let is_small = |place: &zbspwm_core::Rect| place.width < 1 || place.height < 1;
    assert!(!places.iter().any(is_small), "{at}: place without a size");
    let stack: BTreeSet<_> = state.stack().iter().copied().collect();
    assert_eq!(stack, seen, "{at}: windows in the stack");
    assert_eq!(state.stack().len(), windows, "{at}: size of the stack");
    let saved = state.to_json().unwrap();
    let loaded = State::from_json(&saved).unwrap_or_else(|| panic!("{at}: cannot load {saved}"));
    assert_eq!(
        loaded.to_json().unwrap(),
        saved,
        "{at}: changed by a restart"
    );
}

/// Follows a state only by its events, as somebody who listens would.
#[derive(Default, PartialEq, Debug)]
pub struct Listener {
    monitors: BTreeMap<String, String>,
    /// With their monitor and name.
    desktops: BTreeMap<String, (String, String)>,
    windows: BTreeMap<String, String>,
    flags: BTreeSet<(String, String)>,
    /// The monitor, the desktop and the node, if there is one.
    focus: [String; 3],
}

impl Listener {
    /// What there is to know now.
    pub fn new(state: &State) -> Self {
        let id = |id: u32| format!("0x{id:08X}");
        let monitors = state.monitors().iter();
        let desktops = state.desktops().iter();
        let shown = state.shown();
        let mut listener = Self {
            monitors: monitors.map(|m| (id(m.id.0), m.name.clone())).collect(),
            desktops: desktops
                .map(|d| (id(d.id.0), (id(d.monitor.0), d.name.clone())))
                .collect(),
            focus: [
                id(state.focused_monitor().0),
                id(shown.0),
                state.focused().map(|node| id(node.0)).unwrap_or_default(),
            ],
            ..Self::default()
        };
        for (node, _) in state.tree().windows() {
            let Some(found) = state.tree().get(node) else {
                continue;
            };
            let mode = match found.shape.mode {
                Mode::Tiled => "tiled",
                Mode::PseudoTiled => "pseudo_tiled",
                Mode::Floating => "floating",
                Mode::Fullscreen => "fullscreen",
            };
            listener.windows.insert(id(node.0), mode.into());
            for (flag, name) in [
                (Flag::Marked, "marked"),
                (Flag::Locked, "locked"),
                (Flag::Private, "private"),
                (Flag::Hidden, "hidden"),
                (Flag::Sticky, "sticky"),
                (Flag::Tabbed, "tabbed"),
            ] {
                if found.flags.has(flag) {
                    listener.flags.insert((id(node.0), name.into()));
                }
            }
        }
        listener
    }

    /// Hears the events since the last time, which have to explain everything.
    pub fn hear(&mut self, state: &mut State, at: &str) {
        for event in state.take_events() {
            let line = event.line();
            assert_eq!(line.find('\n'), Some(line.len() - 1), "{at}: {line:?}");
            let line = line.trim_end_matches('\n');
            self.follow(line, at);
            // These come after everything has moved.
            let words: Vec<_> = line.split(' ').collect();
            if let [
                "node_state" | "node_flag" | "node_presel" | "node_geometry" | "node_activate"
                | "node_focus",
                monitor,
                desktop,
                node,
                ..,
            ] = words[..]
            {
                let mut desktops = state.desktops().iter();
                let on = desktops.find(|on| format!("0x{:08X}", on.id.0) == desktop);
                let on = on.expect(at);
                assert_eq!(format!("0x{:08X}", on.monitor.0), monitor, "{at}: {line}");
                let mut nodes = state.tree().on_desktop(on.id).into_iter();
                let is_there = nodes.any(|id| format!("0x{:08X}", id.0) == node);
                assert!(is_there, "{at}: {line}");
            }
        }
        let mut now = Self::new(state);
        if now.focus[2].is_empty() {
            // Nothing tells that no node has the focus, as in bspwm.
            now.focus[2].clone_from(&self.focus[2]);
        }
        assert_eq!(*self, now, "{at}: what a listener knows");
    }

    fn follow(&mut self, line: &str, at: &str) {
        let words: Vec<_> = line.split(' ').collect();
        // A name can have spaces, so it is what follows other words.
        let after = |count: usize| line.splitn(count + 1, ' ').last().unwrap_or_default();
        let renamed = |count: usize, old: &str| {
            let names = after(count).strip_prefix(old);
            String::from(names.and_then(|new| new.strip_prefix(' ')).expect(at))
        };
        match words[..] {
            ["monitor_add", id, ..] => {
                let name = after(2).rsplit_once(' ').expect(at).0;
                self.monitors.insert(id.into(), name.into());
            }
            ["monitor_rename", id, ..] => {
                let name = self.monitors.get_mut(id).expect(at);
                *name = renamed(2, name);
            }
            ["monitor_remove", id] => assert!(self.monitors.remove(id).is_some(), "{at}"),
            ["monitor_focus", id] => self.focus[0] = id.into(),
            ["desktop_add", monitor, id, ..] => {
                let known = (monitor.into(), after(3).into());
                self.desktops.insert(id.into(), known);
            }
            ["desktop_rename", _, id, ..] => {
                let name = &mut self.desktops.get_mut(id).expect(at).1;
                *name = renamed(3, name);
            }
            ["desktop_remove", _, id] => assert!(self.desktops.remove(id).is_some(), "{at}"),
            ["desktop_transfer", _, id, to] => {
                assert!(self.monitors.contains_key(to), "{at}: {words:?}");
                self.desktops.get_mut(id).expect(at).0 = to.into();
            }
            ["desktop_swap", from, id, to, other] => {
                self.desktops.get_mut(id).expect(at).0 = to.into();
                self.desktops.get_mut(other).expect(at).0 = from.into();
            }
            ["desktop_focus", monitor, id] => {
                assert_eq!(self.focus[0], monitor, "{at}: {words:?}");
                self.focus[1] = id.into();
            }
            ["node_add", _, _, _, id] => {
                let old = self.windows.insert(id.into(), "tiled".into());
                assert_eq!(old, None, "{at}: {words:?}");
            }
            ["node_remove", _, _, id] => {
                assert!(self.windows.remove(id).is_some(), "{at}: {words:?}");
                self.flags.retain(|(other, _)| other != id);
            }
            ["node_state", _, _, id, old, "off"] => assert_eq!(self.windows[id], old, "{at}"),
            ["node_state", _, _, id, new, "on"] => {
                self.windows.insert(id.into(), new.into());
            }
            // Splits have flags too.
            ["node_flag", _, _, id, flag, value] if self.windows.contains_key(id) => {
                let flag = (id.into(), flag.into());
                if value == "on" {
                    self.flags.insert(flag);
                } else {
                    self.flags.remove(&flag);
                }
            }
            ["node_focus", monitor, desktop, id] => {
                assert_eq!(self.focus[..2], [monitor, desktop], "{at}: {words:?}");
                self.focus[2] = id.into();
            }
            _ => {}
        }
    }
}
