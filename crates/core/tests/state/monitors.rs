//! Monitors that come and go.

use zbspwm_core::{Color, PointerAction, Rect, State, Window, Wishes};

use crate::{run, screen};

/// The desktops of each monitor.
fn places(state: &mut State) -> String {
    let monitors = run(state, "query -M --names").unwrap_or_default();
    let of = |monitor: &str| {
        let desktops = run(state, &format!("query -D --names -m {monitor}")).unwrap_or_default();
        format!("{monitor}: {}", desktops.trim().replace('\n', " "))
    };
    monitors.lines().map(of).collect::<Vec<_>>().join(", ")
}

#[test]
fn desktops_wait_for_their_monitor() {
    let mut state = State::default();
    let (left, right) = (screen("left", 0), screen("right", 1000));
    // The first monitor takes over what was there before.
    let first = state.add_window(Window::default());
    state.set_screens(&[right.clone(), left.clone()]);
    assert_eq!(places(&mut state), "left: Desktop, right: Desktop");
    assert!(state.placement(first).content.x >= 1000);
    run(&mut state, "monitor left -d a b").unwrap();
    run(&mut state, "monitor right -d c d").unwrap();
    state.focus(first);
    run(&mut state, "desktop d -f").unwrap();
    let second = state.add_window(Window::default());
    run(&mut state, "node -t floating").unwrap();
    state.set_floating(second, Rect::new(1100, 100, 200, 100));

    state.set_screens(std::slice::from_ref(&left));
    assert_eq!(places(&mut state), "left: a b c d");
    assert_eq!(state.placement(second).content.x, 101);
    // The history still knows them, and new names are for the others.
    assert_eq!(run(&mut state, "query -D -d last --names").unwrap(), "d\n");
    run(&mut state, "monitor -d b").unwrap();
    run(&mut state, "monitor -d a b").unwrap();
    // Without any monitor everything stays, also through a restart.
    state.set_screens(&[]);
    let mut state = State::from_json(&state.to_json().unwrap()).unwrap();
    assert_eq!(places(&mut state), "left: a c d b");
    state.set_screens(&[left.clone(), right]);
    assert_eq!(places(&mut state), "left: a b, right: c d");
    assert_eq!(state.placement(second).content.x, 1101);
    // It shows what it did before.
    assert!(state.is_on_screen(second));

    // Another monitor replaces the only one.
    state.set_screens(&[screen("other", 0)]);
    assert_eq!(places(&mut state), "other: a b c d");
    state.set_screens(&[screen("other", 1000), left]);
    assert_eq!(places(&mut state), "left: a b, other: c d");
}

#[test]
fn commands_know_monitors() {
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    run(&mut state, "monitor right -n big").unwrap();
    run(&mut state, "monitor big -d c d").unwrap();
    assert_eq!(places(&mut state), "left: Desktop, big: c d");
    assert_eq!(
        run(&mut state, "query -M -m east --names").unwrap(),
        "big\n"
    );
    assert!(run(&mut state, "monitor -f west").is_err());
    run(&mut state, "monitor -f ^2").unwrap();
    run(&mut state, "desktop big:^2 -f").unwrap();
    run(&mut state, "config -m big window_gap 40").unwrap();
    assert_eq!(run(&mut state, "config -m left window_gap").unwrap(), "6\n");
    assert_eq!(run(&mut state, "config -d d window_gap").unwrap(), "40\n");
    // The desktops come back, but not the name.
    state.set_screens(&[screen("left", 0)]);
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    assert_eq!(places(&mut state), "left: Desktop, right: c d");
}

#[test]
fn a_monitor_remembers_its_own_desktop_below_a_guest() {
    let mut state = State::default();
    let [left, right] = [screen("left", 0), screen("right", 1000)];
    state.set_screens(&[left.clone(), right.clone()]);
    run(&mut state, "monitor left -d a b").unwrap();
    run(&mut state, "monitor right -d c d").unwrap();
    run(&mut state, "desktop -f b").unwrap();
    state.set_screens(std::slice::from_ref(&left));
    run(&mut state, "desktop -f c").unwrap();
    state.set_screens(std::slice::from_ref(&right));
    state.set_screens(&[left, right]);
    let shown = "query -D -m left -d .active --names";
    assert_eq!(run(&mut state, shown).unwrap(), "b\n");
}

#[test]
fn windows_go_to_other_monitors() {
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    run(&mut state, "config active_border_color #0000ff").unwrap();
    run(&mut state, "rule -a there monitor=right state=floating").unwrap();
    let here = state.add_window(Window::default());
    let there = Window {
        app_id: "there".into(),
        ..Window::default()
    };
    let there = state.open_window(there, Wishes::default());
    let monitor = |state: &State, id| {
        let id = state.monitor_of(id);
        let mut monitors = state.monitors().iter();
        monitors.find(|m| Some(m.id) == id).unwrap().name.clone()
    };
    assert_eq!(monitor(&state, there), "right");
    // Both desktops have a focused window, but only one has the keyboard.
    run(&mut state, "monitor -f left").unwrap();
    let color = |state: &State, id| state.placement(id).color;
    assert_eq!(color(&state, there), Color::parse("#0000ff").unwrap());
    assert_eq!(state.focused(), Some(here));

    state.set_floating(there, Rect::new(1100, 100, 200, 100));
    let at = (1150, 150);
    let drag = state.start_drag(there, PointerAction::Move, at).unwrap();
    state.drag(there, drag, (-50, 0), (1100, 150));
    assert_eq!(monitor(&state, there), "right");
    state.drag(there, drag, (-300, 0), (800, 150));
    assert_eq!(monitor(&state, there), "left");
    // It stays where the pointer has it.
    assert_eq!(state.placement(there).content.x, 751);
    run(&mut state, "node here -m right").unwrap_err();
    state.focus(here);
    run(&mut state, "node -m right --follow").unwrap();
    assert_eq!(monitor(&state, here), "right");
    assert_eq!(state.focused(), Some(here));
}

#[test]
fn placements_are_on_every_monitor() {
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    run(&mut state, "config border_width 1").unwrap();
    run(&mut state, "config window_gap 0").unwrap();
    for monitor in ["left", "right"] {
        run(&mut state, &format!("monitor -f {monitor}")).unwrap();
        state.add_window(Window::default());
    }
    let placed = run(&mut state, "query --placements").unwrap();
    let placed: Vec<serde_json::Value> = serde_json::from_str(&placed).unwrap();
    let mut left: Vec<_> = placed
        .iter()
        .map(|p| p["rectangle"]["x"].as_i64())
        .collect();
    left.sort_unstable();
    assert_eq!(left, [Some(1), Some(1001)]);
}
