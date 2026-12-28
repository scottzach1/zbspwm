//! What commands do to the tree, and what they refuse.

use zbspwm_core::{Color, Command, Effect, MAX_WINDOWS, NodeId, Rect, State, Window};

use crate::{run, screen, state};

#[test]
fn places_content_inside_borders_and_gaps() {
    let (mut state, ids) = state(2);
    run(&mut state, "config border_width 3").unwrap();
    run(&mut state, "config window_gap 10").unwrap();
    run(&mut state, "config focused_border_color #8be9fd").unwrap();
    let placed = state.placements();
    assert_eq!(placed[0].content, Rect::new(113, 63, 479, 574));
    assert_eq!(placed[1].content, Rect::new(608, 63, 479, 574));
    assert_eq!(state.focused(), Some(ids[1]));
    assert_eq!(placed[1].color, Color::parse("#8be9fd").unwrap());
    assert_ne!(placed[0].color, placed[1].color);
}

#[test]
fn survives_impossible_sizes() {
    let (mut state, _) = state(3);
    for command in [
        "config window_gap 32767",
        "config border_width 65535",
        "config window_gap -32768",
    ] {
        run(&mut state, command).unwrap();
        for area in [Rect::default(), Rect::new(0, 0, 1, 1)] {
            state.set_area(area);
            for p in state.placements() {
                assert!(p.content.width >= 1 && p.content.height >= 1, "{command}");
            }
        }
    }
}

#[test]
fn a_huge_gap_keeps_windows_in_order() {
    let (mut state, ids) = state(2);
    run(&mut state, "config window_gap 5000").unwrap();
    let rect = |id| state.tree().get(id).unwrap().rect;
    assert!(rect(ids[0]).x <= rect(ids[1]).x && rect(ids[0]).y <= rect(ids[1]).y);
    assert!(rect(ids[1]).width >= 0 && rect(ids[1]).height >= 0);
}

#[test]
fn ignores_nodes_that_do_not_fit() {
    let (mut state, ids) = state(2);
    let before = state.to_json().unwrap();
    let root = state.tree().root(state.shown()).unwrap();
    state.remove_window(root);
    state.remove_window(NodeId(999));
    state.focus(NodeId(999));
    assert_eq!(state.to_json().unwrap(), before);

    let mut tree = state.tree().clone();
    assert!(!tree.swap(root, ids[0]));
    assert!(!tree.swap(ids[0], root));
    assert!(!tree.swap(ids[0], NodeId(999)));
    assert!(!tree.swap(ids[0], ids[0]));
    assert_eq!(tree.leaves(state.shown()), ids);
}

#[test]
fn commands_without_windows_fail_quietly() {
    let (mut state, _) = state(0);
    for command in [
        "node -f west",
        "node -s east",
        "node -n biggest",
        "node -c",
        "node -p west",
        "node -r 0.5",
        "node @/ -R 90",
        "node -g marked",
        "query -N",
        "query -N -n last",
        "query -T -n",
    ] {
        assert_eq!(run(&mut state, command), Err(String::new()), "{command}");
    }
    assert!(
        run(&mut state, "query -T -d")
            .unwrap()
            .contains("\"root\":null")
    );
}

#[test]
fn lists_every_node() {
    let (mut state, _) = state(2);
    assert_eq!(run(&mut state, "query -N").unwrap().lines().count(), 3);
}

#[test]
fn leaves_outside_work_to_the_caller() {
    let (mut state, ids) = state(1);
    for (args, effect) in [
        (vec!["node", "-c"], Effect::Close(vec![ids[0]])),
        (vec!["wm", "-r"], Effect::Restart),
        (vec!["quit"], Effect::Quit),
    ] {
        let outcome = state.apply(Command::parse(&args).unwrap()).unwrap();
        assert_eq!(outcome.effect, Some(effect));
    }
}

#[test]
fn rejects_bad_commands() {
    for command in [
        "",
        "nonsense",
        "node -f up",
        "node -f .marked",
        "node -f last.nonsense",
        "node -f last.",
        "node -f @/up",
        "node -f 0x",
        "node -f 0x+1",
        "node -s west --follow --follow",
        "query -N -N",
        "query -T -T -d",
        "node -f west#up",
        "node west",
        "node -s",
        "node -p up",
        "node -o 0",
        "node -o 1",
        "node -r NaN",
        "node -r +NaN",
        "node -r +inf",
        "node -R 45",
        "node -z left 10",
        "node -z middle 10 10",
        "node -z left 40000 0",
        "node -t",
        "node -t ~none",
        "node -t float",
        "node -v 10",
        "node -v left 10",
        "desktop -l",
        "desktop -l ~tiled",
        "config gapless_monocle maybe",
        "config lone_window_max_width -1",
        "config lone_window_max_width 65536",
        "config animation_duration -1",
        "config animation_duration 1001",
        "config desktop_animation_duration 1001",
        "node -g marked=maybe",
        "rule",
        "rule -a",
        "rule -a x",
        "rule -r",
        "rule -l -l",
        "rule -x",
        "node -C up",
        "node -c -f west",
        "node --follow",
        "node -f west --follow",
        "wm -h maybe",
        "query",
        "query -N -T",
        "query -T",
        "query -T -n .window",
        "query --placements -d",
        "query -N --placements",
        "query -N -n .nonsense",
        "config -d a:b window_gap",
        "subscribe -c",
        "subscribe -c 0",
        "subscribe nodes",
        "desktop",
        "desktop -f a:b",
        "desktop -f next.nonsense",
        "desktop -b west",
        "desktop -r -f",
        "monitor -d",
        "query -N --names",
        "query -D -n .window",
        "config -d focused border_width x",
        "config -d focused split_ratio 0.3",
        "config -n focused window_gap",
        "config -x focused window_gap",
        "config middle_padding 3",
        "config click_to_focus left",
        "config border_width -1",
        "config window_gap 40000",
        "config split_ratio 1",
        "config split_ratio NaN",
        "config normal_border_color red",
        "config focused_border_color #12345g",
        "config unknown 1",
    ] {
        let args: Vec<_> = command.split(' ').collect();
        assert!(Command::parse(&args).is_err(), "{command}");
    }
    assert!(Command::parse(&[]).is_err());
}

#[test]
fn runs_nothing_if_a_later_word_is_wrong() {
    let (mut state, ids) = state(2);
    assert!(run(&mut state, "node -f west -f nonsense").is_err());
    assert_eq!(state.focused(), Some(ids[1]));
}

#[test]
fn queries_only_what_was_asked_for() {
    let (mut state, ids) = state(3);
    let id = |id: NodeId| format!("0x{:08X}\n", id.0);
    run(&mut state, "node older -g marked").unwrap();
    for (command, reply) in [
        ("query -N -n", id(ids[2])),
        ("query -N -n .marked", id(ids[1])),
        ("query -N -n .window.!marked", id(ids[0]) + &id(ids[2])),
        ("query -N -n newest.marked.local", id(ids[1])),
        ("query -N -n @/1", id(ids[0])),
        ("query -N -n @/2/1 -n .marked", id(ids[1])),
        ("query -N -n .window -n @/1", id(ids[0])),
    ] {
        assert_eq!(run(&mut state, command).unwrap(), reply, "{command}");
    }
    let tree = run(&mut state, "query -T -n older").unwrap();
    assert!(tree.contains("\"marked\":true"), "{tree}");
    assert!(run(&mut state, "query -N -n .locked").is_err());
    assert!(run(&mut state, "query -N -n @/ -n .window").is_err());
    assert!(run(&mut state, "query -T -d -n .window").is_ok());
    let all = run(&mut state, "query -N").unwrap();
    assert_eq!(run(&mut state, "query -N -n -d").unwrap(), all);
}

#[test]
fn closes_every_window_below_a_split() {
    let (mut state, ids) = state(3);
    let outcome = state.apply(Command::parse(&["node", "@parent", "-c"]).unwrap());
    let closed = Effect::Close(vec![ids[1], ids[2]]);
    assert_eq!(outcome.unwrap().effect, Some(closed));
}

#[test]
fn actions_see_where_earlier_ones_put_windows() {
    let (mut state, ids) = state(3);
    // Below the first window's place, which the focused one takes.
    run(&mut state, "node @/ -C forward -f west").unwrap_err();
    assert_eq!(state.focused(), Some(ids[1]));
}

#[test]
fn a_huge_resize_leaves_a_valid_state() {
    let (mut state, _) = state(4);
    // Too small for minimum sizes to put the dividers back.
    state.set_area(Rect::new(0, 0, 20, 20));
    for side in ["left", "right", "top", "bottom"] {
        for distance in ["-32768", "32767"] {
            let _ = run(&mut state, &format!("node -z {side} {distance} {distance}"));
            let saved = state.to_json().unwrap();
            assert!(State::from_json(&saved).is_some(), "{saved}");
        }
    }
}

#[test]
fn a_split_without_room_loses_its_preselection() {
    let (mut state, _) = state(3);
    run(&mut state, "node @/2 -p west").unwrap();
    run(&mut state, "node @/2/1 -t floating").unwrap();
    let has_presel = |state: &State| {
        let ids = state.tree().on_desktop(state.shown()).into_iter();
        let mut nodes = ids.filter_map(|id| state.tree().get(id));
        nodes.any(|node| node.presel.is_some())
    };
    assert!(has_presel(&state));
    run(&mut state, "node @/2/2 -t floating").unwrap();
    assert!(!has_presel(&state));
}

#[test]
fn fails_when_an_earlier_action_dissolved_the_target() {
    let (mut state, ids) = state(3);
    run(&mut state, "monitor -d a b").unwrap();
    run(&mut state, "node @/1 -d b").unwrap();
    run(&mut state, "node @/1 -g sticky").unwrap();
    for action in [
        "-B",
        "-E",
        "-R 90",
        "-r 0.2",
        "-y next",
        "-F vertical",
        "-C forward",
    ] {
        run(&mut state, "node any.sticky -f").unwrap();
        // The sticky window leaves its split to come along.
        assert!(run(&mut state, &format!("node @parent -f @b:/ {action}")).is_err());
        assert_eq!(state.focused(), Some(ids[0]));
        run(&mut state, "desktop -f a").unwrap();
    }
}

#[test]
fn kills_even_locked_windows() {
    let (mut state, ids) = state(3);
    run(&mut state, "node -g locked").unwrap();
    let kill = Command::parse(&["node", "@/", "-k"]).unwrap();
    assert_eq!(state.apply(kill).unwrap().effect, Some(Effect::Kill(ids)));
    assert!(run(&mut state, "node @/ -c").is_err());
    assert!(run(&mut state, "node -k -f west").is_err());
}

#[test]
fn a_preselection_colours_the_place_of_the_next_window() {
    let (mut state, ids) = state(1);
    run(&mut state, "config window_gap 10").unwrap();
    run(&mut state, "config presel_feedback_color #ff0000").unwrap();
    assert!(state.preselected().0.is_empty());
    // The window has the frame 980x580 at 110,60.
    for (command, expected) in [
        ("node -p west -o 0.25", Rect::new(110, 60, 245, 580)),
        ("node -p north", Rect::new(110, 60, 980, 145)),
        ("node -p south", Rect::new(110, 205, 980, 435)),
        ("node -p east", Rect::new(355, 60, 735, 580)),
    ] {
        run(&mut state, command).unwrap();
        let (places, color) = state.preselected();
        assert_eq!(places, [expected], "{command}");
        assert_eq!(color, Color::parse("#ff0000").unwrap());
    }
    run(&mut state, "monitor -d a b").unwrap();
    for (off, on) in [
        ("desktop -f b", "desktop -f a"),
        ("desktop -l monocle", "desktop -l tiled"),
        (
            "config presel_feedback false",
            "config presel_feedback true",
        ),
    ] {
        run(&mut state, off).unwrap();
        assert!(state.preselected().0.is_empty(), "{off}");
        run(&mut state, on).unwrap();
        assert_eq!(state.preselected().0.len(), 1, "{on}");
    }
    run(&mut state, &format!("node 0x{:X} -p cancel", ids[0].0)).unwrap();
    assert!(state.preselected().0.is_empty());
}

#[test]
fn every_preselection_on_the_desktop_has_a_place() {
    let (mut state, _) = state(2);
    run(&mut state, "config window_gap 100").unwrap();
    run(&mut state, "monitor -d a b").unwrap();
    // Only the gap of the desktop counts. The windows are 485 wide, side by side.
    run(&mut state, "config -d a window_gap 10").unwrap();
    run(&mut state, "node @/ -p north -o 0.25").unwrap();
    run(&mut state, "node @/2 -p west -o 0.4").unwrap();
    let split = Rect::new(110, 60, 980, 145);
    let window = Rect::new(605, 60, 194, 580);
    assert_eq!(state.preselected().0, [split, window]);
    // None for a node without any room.
    run(&mut state, "config -d a window_gap 400").unwrap();
    assert!(state.preselected().0.is_empty());
}

#[test]
fn queries_can_start_elsewhere() {
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    run(&mut state, "monitor right -d c d").unwrap();
    let mut names = |command: &str| run(&mut state, command).unwrap();
    assert_eq!(names("query -M right -m prev --names"), "left\n");
    assert_eq!(names("query -M right -m --names"), "right\n");
    assert_eq!(names("query -D right:^1 -d next --names"), "d\n");
    assert_eq!(names("query -D right:^2 -d .local --names"), "c\nd\n");
    assert!(run(&mut state, "query -N any -n").is_err());
    let ids = [0, 1, 2].map(|_| state.add_window(Window::default()));
    let first = format!("0x{:08X}", ids[0].0);
    // The most recent of two.
    let last = format!("0x{:08X}\n", ids[2].0);
    let query = format!("query -N {first} -n east");
    assert_eq!(run(&mut state, &query).unwrap(), last);
}

#[test]
fn some_windows_count_for_more() {
    let (mut state, ids) = state(3);
    // One row, as on a wide screen.
    run(&mut state, "node @parent -y vertical").unwrap();
    let widths = |state: &State| {
        let rect = |id: &NodeId| state.tree().get(*id).unwrap().rect;
        let width = |id: &NodeId| f64::from(rect(id).width);
        let shares: Vec<_> = ids.iter().map(|id| width(id) / 994.0).collect();
        shares
            .iter()
            .map(|share| (share * 100.0).round())
            .collect::<Vec<_>>()
    };
    for (command, expected) in [
        ("@/ -B", [33.0, 33.0, 33.0]),
        ("--emphasis 2", [25.0, 25.0, 50.0]),
        // Nothing remembers it.
        ("@/ -B", [33.0, 33.0, 33.0]),
        ("--emphasis 3", [20.0, 20.0, 60.0]),
        ("--emphasis 0.5", [40.0, 40.0, 20.0]),
        ("west --emphasis 2", [25.0, 50.0, 25.0]),
        // For both below the split.
        ("@parent --emphasis 2", [20.0, 40.0, 40.0]),
        ("--emphasis 1", [33.0, 33.0, 33.0]),
        // A hidden one does not count.
        ("-g hidden=on --emphasis 5", [50.0, 50.0, 50.0]),
        ("west --emphasis 2", [67.0, 33.0, 33.0]),
    ] {
        run(&mut state, &format!("node {command}")).unwrap();
        assert_eq!(widths(&state), expected, "{command}");
    }
    for wrong in ["0", "11", "nan", "inf", "~2", "+0.5", "-0.5", "x"] {
        assert!(
            run(&mut state, &format!("node --emphasis {wrong}")).is_err(),
            "{wrong}"
        );
    }
}

#[test]
fn receptacles_keep_a_place() {
    let (mut state, ids) = state(1);
    let wide = state.placement(ids[0]).content.width;
    run(&mut state, "node -i").unwrap();
    assert!(state.placement(ids[0]).content.width < wide / 2);
    assert_eq!(state.focused(), Some(ids[0]));
    let empty = "any.leaf.!window";
    assert!(run(&mut state, &format!("node {empty} -f")).is_err());
    assert!(run(&mut state, "node @/ -g tabbed").is_err());
    let place = |state: &mut State| {
        let tree = run(state, &format!("query -T -n {empty}")).unwrap();
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        tree["rectangle"]["x"].as_i64().unwrap()
    };
    let x = place(&mut state);
    let loaded = State::from_json(&state.to_json().unwrap()).unwrap();
    assert_eq!(loaded.to_json().unwrap(), state.to_json().unwrap());
    assert!(State::from_dump(&state.to_json().unwrap()).is_some());
    for other in ["{}", "[]", "{\"tree\":{}}", "null", ""] {
        assert!(State::from_dump(other).is_none(), "{other}");
    }
    // A window takes it, and not half of it.
    run(&mut state, &format!("rule -a a node={empty}")).unwrap();
    let new = state.add_window(Window {
        app_id: "a".into(),
        ..Window::default()
    });
    assert_eq!(i64::from(state.tree().get(new).unwrap().rect.x), x);
    assert!(run(&mut state, &format!("query -N -n {empty}")).is_err());
    // One on an empty desktop is as good.
    run(&mut state, "monitor -a II").unwrap();
    run(&mut state, "desktop -f II").unwrap();
    run(&mut state, "node -i").unwrap();
    run(&mut state, &format!("node {empty} -k")).unwrap();
    assert!(run(&mut state, "query -N -d").is_err());
    // They count towards the limit, which protects the stack.
    state.add_window(Window::default());
    let left = MAX_WINDOWS - 3;
    (0..left).for_each(|_| assert!(run(&mut state, "node -i").is_ok()));
    assert!(state.is_full());
    assert!(run(&mut state, "node -i").is_err());
}
