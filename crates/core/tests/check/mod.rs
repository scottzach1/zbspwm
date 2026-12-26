//! What must always hold for the state. Also used by `fuzz/`.

use std::collections::BTreeSet;

use zbspwm_core::{NodeId, State};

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
    let (places, _) = state.preselected();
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
