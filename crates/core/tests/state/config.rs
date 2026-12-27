//! Settings, and what they do to places.

use zbspwm_core::{Command, Rect, Screen, State, Window};

use crate::{run, state};

#[test]
fn reads_settings_back() {
    let (mut state, _) = state(0);
    for (command, value) in [
        ("config border_width", "7"),
        ("config window_gap", "-3"),
        ("config -d focused window_gap", "12"),
        ("config split_ratio", "0.250000"),
        ("config normal_border_color", "#8be9fd"),
        ("config focused_border_color", "#0a0b0c"),
        ("config focus_follows_pointer", "true"),
        ("config pointer_modifier", "mod1"),
        ("config pointer_action1", "resize_side"),
        ("config pointer_action2", "none"),
        ("config pointer_action3", "focus"),
    ] {
        run(&mut state, &format!("{command} {value}")).unwrap();
        assert_eq!(run(&mut state, command).unwrap(), format!("{value}\n"));
    }
}

#[test]
fn a_gap_can_belong_to_a_desktop() {
    let (mut state, ids) = state(1);
    run(&mut state, "monitor -d I II").unwrap();
    run(&mut state, "config window_gap 10").unwrap();
    run(&mut state, "config -d focused window_gap 30").unwrap();
    for (command, gap) in [
        ("config window_gap", "10\n"),
        ("config -d focused window_gap", "30\n"),
        ("config -d II window_gap", "10\n"),
    ] {
        assert_eq!(run(&mut state, command).unwrap(), gap, "{command}");
    }
    let x = |state: &State| state.placement(ids[0]).content.x;
    assert_eq!(x(&state), 100 + 30 + 1);
    run(&mut state, "node -d II").unwrap();
    assert!(state.placements().is_empty());
    assert_eq!(x(&state), 100 + 10 + 1);
}

#[test]
fn only_tiled_windows_avoid_bars() {
    let (mut state, ids) = state(3);
    let area = Rect::new(100, 50, 1000, 600);
    state.set_screens(&[Screen {
        name: "only".into(),
        area,
        free_area: Rect::new(100, 80, 960, 550),
    }]);
    run(&mut state, "config window_gap 0").unwrap();
    run(&mut state, "config border_width 0").unwrap();
    let content = |state: &State, at: usize| state.placement(ids[at]).content;
    assert_eq!(content(&state, 0), Rect::new(100, 80, 480, 550));
    run(&mut state, "node -t fullscreen").unwrap();
    assert_eq!(content(&state, 2), area);
    run(&mut state, "node -t floating").unwrap();
    state.set_size(ids[2], 200, 100);
    assert_eq!(content(&state, 2), Rect::new(500, 300, 200, 100));
    let monitor: serde_json::Value =
        serde_json::from_str(&run(&mut state, "query -T -m").unwrap()).unwrap();
    let padding = serde_json::json!({"top": 30, "right": 40, "bottom": 20, "left": 0});
    assert_eq!(monitor["padding"], padding);
    state.set_area(area);
    assert_eq!(content(&state, 0), Rect::new(100, 50, 500, 600));
}

#[test]
fn a_lone_window_is_not_too_wide() {
    let (mut state, ids) = state(1);
    run(&mut state, "config lone_window_max_width 400").unwrap();
    assert_eq!(
        run(&mut state, "config lone_window_max_width").unwrap(),
        "400\n"
    );
    // As far from the left edge as from the right, with borders of 1.
    let content = |state: &State| state.placement(ids[0]).content;
    let narrow = Rect::new(401, 57, 398, 586);
    assert_eq!(content(&state), narrow);
    // The other window is where it would be without a limit.
    let other = state.add_window(Window::default());
    let wide = Rect::new(107, 57, 489, 586);
    assert_eq!(content(&state), wide);
    for (command, expected) in [
        ("node -t floating", narrow),
        ("node -t tiled", wide),
        ("node -g hidden=on", narrow),
        ("desktop -l monocle", Rect::new(107, 57, 986, 586)),
        ("desktop -l tiled", narrow),
        (
            "config lone_window_max_width 986",
            Rect::new(108, 57, 984, 586),
        ),
        (
            "config lone_window_max_width 5000",
            Rect::new(107, 57, 986, 586),
        ),
        ("config lone_window_max_width 1", Rect::new(599, 57, 1, 586)),
    ] {
        run(&mut state, command).unwrap();
        assert_eq!(content(&state), expected, "{command}");
    }
    state.remove_window(other);
    state.set_fullscreen(ids[0], true);
    assert_eq!(content(&state), Rect::new(100, 50, 1000, 600));
    state.set_fullscreen(ids[0], false);

    // Also one that is smaller than its place, and with borders wider than the limit.
    run(&mut state, "config lone_window_max_width 400").unwrap();
    state.set_size(ids[0], 900, 300);
    run(&mut state, "node -t pseudo_tiled").unwrap();
    assert_eq!(content(&state), Rect::new(401, 200, 398, 300));
    run(&mut state, "node -t tiled").unwrap();
    run(&mut state, "config border_width 250").unwrap();
    assert_eq!(content(&state), Rect::new(599, 306, 1, 88));
}

#[test]
fn the_layout_ignores_the_limit_of_a_lone_window() {
    let (mut state, ids) = state(1);
    run(&mut state, "monitor -d I II").unwrap();
    run(&mut state, "config lone_window_max_width 200").unwrap();
    run(&mut state, "node -g private=on").unwrap();
    let other = state.add_window(Window::default());
    let [a, b] = [ids[0], other].map(|id| state.placement(id).content);
    assert_eq!((a.y, a.height), (b.y, b.height), "side by side");
    // Alone again, it still counts as the biggest.
    run(&mut state, "node -d II").unwrap();
    run(&mut state, "desktop -f II").unwrap();
    state.add_window(Window::default());
    assert_eq!(state.placement(ids[0]).content.width, 198);
    let of = |state: &mut State, command| run(state, command).unwrap();
    let lone = of(&mut state, "query -N -d I -n .window");
    assert_eq!(of(&mut state, "query -N -n biggest.window"), lone);
}

#[test]
fn paddings_come_from_the_closest_place() {
    let (mut state, ids) = state(1);
    run(&mut state, "monitor -d I II").unwrap();
    run(&mut state, "config border_width 0").unwrap();
    run(&mut state, "config window_gap 0").unwrap();
    let content = |state: &State| state.placement(ids[0]).content;
    run(&mut state, "config top_padding 20").unwrap();
    assert_eq!(content(&state), Rect::new(100, 70, 1000, 580));
    // Both that of the monitor and that of the desktop count.
    run(&mut state, "config -d II left_padding 7").unwrap();
    run(&mut state, "config -d I left_padding 30").unwrap();
    assert_eq!(content(&state), Rect::new(130, 70, 970, 580));
    assert_eq!(run(&mut state, "config -d II left_padding").unwrap(), "7\n");
    // This is only there in monocle.
    run(&mut state, "config right_monocle_padding 100").unwrap();
    assert_eq!(content(&state), Rect::new(130, 70, 970, 580));
    run(&mut state, "desktop -l monocle").unwrap();
    assert_eq!(content(&state), Rect::new(130, 70, 870, 580));
    // Nothing is left, but nothing breaks either.
    run(&mut state, "config bottom_padding 32767").unwrap();
    assert!(content(&state).height >= 1);
}

#[test]
fn borders_can_be_different_somewhere() {
    let (mut state, ids) = state(2);
    let border = |state: &State, id| state.placement(id).border;
    run(&mut state, "config -n any.window.!focused border_width 9").unwrap();
    assert_eq!([0, 1].map(|i| border(&state, ids[i])), [9, 1]);
    // New windows take that of their desktop.
    run(&mut state, "config -d focused border_width 4").unwrap();
    let new = state.add_window(Window::default());
    assert_eq!(border(&state, new), 4);
    // Alone, a window needs none.
    run(&mut state, "config borderless_singleton true").unwrap();
    assert_eq!(border(&state, new), 4);
    ids.iter().for_each(|&id| state.remove_window(id));
    assert_eq!(border(&state, new), 0);
}

#[test]
fn settings_have_the_words_of_bspwm() {
    let (mut state, _) = state(0);
    for (name, first, other) in [
        ("automatic_scheme", "longest_side", "spiral"),
        ("initial_polarity", "second_child", "first_child"),
        ("directional_focus_tightness", "high", "low"),
        ("removal_adjustment", "true", "false"),
        ("click_to_focus", "any", "none"),
        ("status_prefix", "W", "bar: "),
        ("center_pseudo_tiled", "true", "false"),
        ("single_monocle", "false", "true"),
        ("borderless_singleton", "false", "true"),
        ("left_monocle_padding", "0", "-3"),
    ] {
        assert_eq!(
            run(&mut state, &format!("config {name}")).unwrap(),
            format!("{first}\n")
        );
        let change = Command::parse(&["config", name, other]).unwrap();
        state.apply(change).unwrap();
        assert_eq!(
            run(&mut state, &format!("config {name}")).unwrap(),
            format!("{other}\n")
        );
    }
    // One line for bars stays one line.
    assert!(Command::parse(&["config", "status_prefix", "a\nb"]).is_err());
    assert!(run(&mut state, "config -d focused split_ratio 0.3").is_err());
    assert!(run(&mut state, "config -n focused window_gap 3").is_err());
}

#[test]
fn one_window_can_mean_monocle() {
    let (mut state, ids) = state(2);
    let layout = |state: &mut State| run(state, "query -D -d .monocle").is_ok();
    run(&mut state, "config single_monocle true").unwrap();
    assert!(!layout(&mut state));
    state.remove_window(ids[0]);
    assert!(layout(&mut state));
    // That is no reason to use the whole width.
    run(&mut state, "config lone_window_max_width 400").unwrap();
    assert_eq!(state.placement(ids[1]).content.width, 398);
    run(&mut state, "config lone_window_max_width 0").unwrap();
    // The user's own choice comes back.
    state.add_window(Window::default());
    assert!(!layout(&mut state));
    run(&mut state, "desktop -l monocle").unwrap();
    assert!(layout(&mut state));
}
