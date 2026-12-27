//! The focus, its history, and selectors.

use zbspwm_core::{Command, Rect, State, Window};

use crate::{open, run, screen, state};

#[test]
fn finds_windows_of_the_same_program() {
    let mut state = State::default();
    state.set_area(Rect::new(0, 0, 1000, 600));
    let ids = ["a", "b", "a"].map(|name| {
        state.add_window(Window {
            app_id: name.into(),
            ..Window::default()
        })
    });
    run(&mut state, "node -f prev.same_class").unwrap();
    assert_eq!(state.focused(), Some(ids[0]));
    run(&mut state, "node -f next.!same_class.window").unwrap();
    assert_eq!(state.focused(), Some(ids[1]));
}

#[test]
fn a_reference_starts_at_the_present_focus() {
    let (mut state, ids) = state(3);
    // Unlike a plain selector, which starts at the focus before the command.
    run(&mut state, "node -f @/1 -f @#@").unwrap();
    assert_eq!(state.focused(), Some(ids[0]));
    run(&mut state, "node -f @/2/1 -f @").unwrap();
    assert_eq!(state.focused(), Some(ids[0]));
}

#[test]
fn the_first_of_equal_windows_wins() {
    let (mut state, ids) = state(2);
    for selector in ["biggest", "smallest"] {
        run(&mut state, &format!("node -f {selector}")).unwrap();
        assert_eq!(state.focused(), Some(ids[0]), "{selector}");
    }
}

#[test]
fn walks_through_a_paused_history() {
    let (mut state, ids) = state(4);
    run(&mut state, "wm -h off").unwrap();
    for (selector, expected) in [("older", 2), ("older", 1), ("older", 0), ("newer", 1)] {
        run(&mut state, &format!("node -f {selector}")).unwrap();
        assert_eq!(state.focused(), Some(ids[expected]), "{selector}");
    }
    run(&mut state, "wm -h on").unwrap();
    run(&mut state, "node -f last").unwrap();
    assert_eq!(state.focused(), Some(ids[3]));
}

#[test]
fn a_search_with_history_on_starts_the_walk_again() {
    let (mut state, ids) = state(4);
    run(&mut state, "wm -h off").unwrap();
    run(&mut state, "node -f older").unwrap();
    run(&mut state, "wm -h on").unwrap();
    run(&mut state, "query -N -n older").unwrap();
    run(&mut state, "wm -h off").unwrap();
    run(&mut state, "node -f older").unwrap();
    assert_eq!(state.focused(), Some(ids[3]));
}

#[test]
fn finds_nothing_from_a_split_that_is_gone() {
    for selector in ["next", "prev", "west", "@"] {
        let (mut state, _) = state(3);
        run(&mut state, "node -f @parent").unwrap();
        let command = format!("node @first -n @/1 -f {selector}");
        assert!(run(&mut state, &command).is_err(), "{selector}");
    }
}

#[test]
fn remembers_the_window_that_replaces_a_focused_split() {
    let (mut state, ids) = state(3);
    run(&mut state, "node -f @parent -n @/1").unwrap();
    assert_eq!(state.focused(), Some(ids[2]));
    state.add_window(Window::default());
    run(&mut state, "node -f last").unwrap();
    assert_eq!(state.focused(), Some(ids[2]));
}

#[test]
fn takes_the_longest_selector() {
    // More than the socket lets through.
    let (mut state, _) = state(2);
    let long = "any#".repeat(5000) + "any";
    run(&mut state, &format!("node {long} -f")).unwrap();
    let long = "@".to_owned() + &"/1".repeat(5000);
    assert!(run(&mut state, &format!("node {long} -f")).is_err());
}

#[test]
fn the_focus_is_on_top_after_a_change_elsewhere() {
    let (mut state, ids) = state(3);
    run(&mut state, "monitor -d a b").unwrap();
    run(&mut state, "node -d b").unwrap();
    // This hides the window that had the focus, not the one that gets it.
    run(&mut state, "node -f any.!local -g hidden").unwrap();
    assert_eq!(state.focused(), Some(ids[2]));
    assert_eq!(state.stack().last(), Some(&ids[2]));
    assert_eq!(state.desktops()[0].focus, Some(ids[0]));
}

#[test]
fn moving_a_hidden_window_never_takes_the_focus_away() {
    let (mut state, ids) = state(3);
    run(&mut state, "node @/1 -g hidden").unwrap();
    // The focused split disappears when its hidden window moves.
    run(&mut state, "node @/1 -f @/ -n @/2/1").unwrap();
    assert!(ids[1..].contains(&state.focused().unwrap()));
}

#[test]
fn a_split_loses_the_focus_with_its_last_visible_window() {
    for command in ["node @/2 -g hidden", "node @/2 -c"] {
        let (mut state, ids) = state(2);
        run(&mut state, "monitor -d a b").unwrap();
        run(&mut state, "node @/ -f").unwrap();
        run(&mut state, "node @/1 -g hidden").unwrap();
        assert!(state.tree().window(state.focused().unwrap()).is_none());
        run(&mut state, command).unwrap();
        if command.ends_with("-c") {
            state.remove_window(ids[1]);
        }
        assert_eq!(state.focused(), None, "{command}");
        run(&mut state, "desktop -f b").unwrap();
        run(&mut state, "desktop -f a").unwrap();
        assert_eq!(state.shown(), state.desktops()[0].id, "{command}");
        run(&mut state, "desktop -r").unwrap();
        assert_eq!(state.focused(), None, "{command}");
    }
}

#[test]
fn only_some_commands_choose_the_focus() {
    let (mut state, _) = state(2);
    open(&mut state, "pad", "");
    let mut chooses = |command: &str| {
        let args: Vec<_> = command.split(' ').collect();
        let outcome = state.apply(Command::parse(&args).unwrap()).unwrap();
        outcome.chose_focus
    };
    for (command, expected) in [
        ("scratchpad pad", false),
        ("scratchpad pad", true),
        ("node -f west", true),
        ("node -g marked -f", true),
        ("node -g marked", false),
        ("desktop -f", true),
        ("desktop -l monocle", false),
        ("query -N", false),
    ] {
        assert_eq!(chooses(command), expected, "{command}");
    }
}

#[test]
fn others_can_be_activated() {
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    run(&mut state, "monitor right -d a b").unwrap();
    run(&mut state, "monitor left -d c d").unwrap();
    run(&mut state, "monitor -f left").unwrap();
    let shown = |state: &mut State| run(state, "query -D -d .active --names").unwrap();
    assert_eq!(shown(&mut state), "c\na\n");
    run(&mut state, "desktop -a b").unwrap();
    assert_eq!(shown(&mut state), "c\nb\n");
    assert_eq!(state.report().split(':').next(), Some("WMleft"));
    for command in ["desktop -a b", "desktop -a d", "node -a"] {
        assert_eq!(run(&mut state, command), Err(String::new()), "{command}");
    }
}
