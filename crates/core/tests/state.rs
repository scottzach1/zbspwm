//! Cases that cannot be recorded from bspwm.

use zbspwm_core::{
    Color, Command, Direction, Drag, Effect, Event, Layer, MAX_SAVED, MAX_WINDOWS, Mode, NodeId,
    PointerAction, Rect, Screen, State, Topics, Window, Wishes,
};

fn state(windows: usize) -> (State, Vec<NodeId>) {
    let mut state = State::default();
    state.set_area(Rect::new(100, 50, 1000, 600));
    let ids = (0..windows)
        .map(|_| state.add_window(Window::default()))
        .collect();
    (state, ids)
}

fn run(state: &mut State, command: &str) -> Result<String, String> {
    let args: Vec<_> = command.split(' ').collect();
    Ok(state.apply(Command::parse(&args)?)?.reply)
}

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
fn actions_see_where_earlier_ones_put_windows() {
    let (mut state, ids) = state(3);
    // Below the first window's place, which the focused one takes.
    run(&mut state, "node @/ -C forward -f west").unwrap_err();
    assert_eq!(state.focused(), Some(ids[1]));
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
fn takes_the_longest_selector() {
    // More than the socket lets through.
    let (mut state, _) = state(2);
    let long = "any#".repeat(5000) + "any";
    run(&mut state, &format!("node {long} -f")).unwrap();
    let long = "@".to_owned() + &"/1".repeat(5000);
    assert!(run(&mut state, &format!("node {long} -f")).is_err());
}

#[test]
fn rejects_damaged_saved_state() {
    let (mut state, _) = state(2);
    run(&mut state, "node -o 0.75").unwrap();
    let good = state.to_json().unwrap();
    assert!(State::from_json(&good).is_some());
    for (from, to) in [
        ("\"last_id\":3", "\"last_id\":1"),
        ("\"last_id\":3", "\"last_id\":4294967295"),
        ("{\"1\":3}", "{\"1\":9}"),
        ("{\"1\":3}", "{\"1\":1}"),
        ("\"first\":1", "\"first\":2"),
        ("\"first\":1", "\"first\":3"),
        ("\"ratio\":0.5", "\"ratio\":1.5"),
        ("\"ratio\":0.75", "\"ratio\":1.5"),
        ("\"border_width\":1", "\"border_width\":2147483647"),
        ("\"split_ratio\":0.5", "\"split_ratio\":0.0"),
    ] {
        assert!(good.contains(from), "{from} not in {good}");
        assert!(State::from_json(&good.replace(from, to)).is_none(), "{to}");
    }
    assert!(State::from_json(&good[..good.len() / 2]).is_none());

    assert!(State::from_json(&self::state(400).0.to_json().unwrap()).is_some());

    // The same single window as node 1, which is fine, and as node 0.
    let mut state = State::default();
    state.add_window(Window::default());
    let good = state.to_json().unwrap();
    let zero = good
        .replace("{\"1\":1}", "{\"1\":0}")
        .replace("{\"1\":{", "{\"0\":{");
    assert!(zero.contains("{\"1\":0}"), "{zero}");
    assert!(zero.contains("{\"0\":"), "{zero}");
    assert!(State::from_json(&zero).is_none());
}

fn names(state: &mut State) -> String {
    let names = run(state, "query -D --names").unwrap_or_default();
    names.trim_end().replace('\n', " ")
}

#[test]
fn manages_desktops() {
    let (mut state, ids) = state(2);
    assert_eq!(names(&mut state), "Desktop");
    assert_eq!(run(&mut state, "desktop -r"), Err(String::new()));
    run(&mut state, "monitor -d I II III IV").unwrap();
    run(&mut state, "monitor -a V").unwrap();
    run(&mut state, "desktop ^2 -b prev").unwrap();
    run(&mut state, "desktop V -b next").unwrap();
    assert_eq!(names(&mut state), "V II I III IV");
    run(&mut state, "monitor focused -o I II").unwrap();
    assert_eq!(names(&mut state), "I II V III IV");

    run(&mut state, "node -d IV --follow -d III --follow").unwrap();
    assert_eq!(run(&mut state, "query -D -d --names").unwrap(), "III\n");
    assert_eq!(state.focused(), Some(ids[1]));
    assert_eq!(state.placements().len(), 1);
    assert_eq!(
        run(&mut state, "query -D -d .occupied --names").unwrap(),
        "I\nIII\n"
    );
    // Windows go to another desktop when theirs is removed.
    run(&mut state, "monitor -d I").unwrap();
    assert_eq!(names(&mut state), "I");
    assert_eq!(state.tree().leaves(state.shown()).len(), 2);
}

#[test]
fn a_window_moves_to_where_its_new_neighbor_is() {
    // The first action leaves the target alone on I. Its brother is still sought
    // from II, and is not on that desktop any more.
    let (mut state, ids) = state(2);
    run(&mut state, "monitor -d I II").unwrap();
    run(&mut state, "node -d II --follow").unwrap();
    let here = state.shown();
    for command in [
        "node -d I -n @brother",
        "node -d I -n first_ancestor",
        "node -d I -s @brother",
    ] {
        let _ = run(&mut state, command);
        for desktop in state.desktops() {
            let focus = desktop.focus.and_then(|id| state.tree().desktop_of(id));
            let has_windows = state.tree().root(desktop.id).is_some();
            assert_eq!(focus, has_windows.then_some(desktop.id), "{command}");
        }
    }
    assert_eq!(state.shown(), here);
    run(&mut state, "desktop II -r").unwrap();
    assert_eq!(state.tree().leaves(state.shown()).len(), ids.len());
}

#[test]
fn a_number_is_a_name_before_an_id() {
    let (mut state, _) = state(1);
    run(&mut state, "monitor -d 0 1 2 3").unwrap();
    for name in ["2", "1", "0", "3"] {
        run(&mut state, &format!("desktop -f {name}")).unwrap();
        assert_eq!(
            run(&mut state, "query -D -d --names").unwrap(),
            format!("{name}\n")
        );
    }
    let id = run(&mut state, "query -D -d").unwrap();
    run(&mut state, "desktop -f 0").unwrap();
    run(&mut state, &format!("desktop -f {}", id.trim())).unwrap();
    assert_eq!(run(&mut state, "query -D -d").unwrap(), id);
}

#[test]
fn limits_the_number_of_desktops() {
    let (mut state, _) = state(1);
    let many = " x".repeat(600);
    run(&mut state, &format!("monitor -a{many}")).unwrap();
    assert!(run(&mut state, &format!("monitor -a{many}")).is_err());
    assert_eq!(state.desktops().len(), 601);
    assert!(State::from_json(&state.to_json().unwrap()).is_some());
    let name = "x".repeat(256);
    assert!(run(&mut state, &format!("desktop -n {name}")).is_err());
    run(&mut state, &format!("desktop -n {}", &name[1..])).unwrap();
}

#[test]
fn the_newest_desktop_can_be_one_that_was_just_emptied() {
    // As in bspwm, which notes the focus again only when it moved.
    let (mut state, _) = state(2);
    run(&mut state, "monitor -d I II").unwrap();
    let newest = "query -D -d newest --names";
    run(&mut state, "node @brother -d II -n focused").unwrap();
    assert_eq!(run(&mut state, newest).unwrap(), "II\n");
    run(&mut state, "node -d II --follow -d I --follow").unwrap();
    assert_eq!(run(&mut state, newest).unwrap(), "I\n");
}

#[test]
fn reports_desktops_for_bars() {
    let (mut state, ids) = state(2);
    run(&mut state, "monitor -d I II III").unwrap();
    assert_eq!(state.report(), "WMMONITOR:OI:fII:fIII:LT:TT:G\n");
    run(&mut state, "node -g locked -g private -g marked").unwrap();
    assert_eq!(state.report(), "WMMONITOR:OI:fII:fIII:LT:TT:GPLM\n");
    run(&mut state, "node @/ -f").unwrap();
    assert_eq!(state.report(), "WMMONITOR:OI:fII:fIII:LT:T@:G\n");
    run(&mut state, "desktop -f III").unwrap();
    assert_eq!(state.report(), "WMMONITOR:oI:fII:FIII:LT\n");
    for (command, count) in [
        ("subscribe", None),
        ("subscribe report", None),
        ("subscribe -c 2 report", Some(2)),
    ] {
        let args: Vec<_> = command.split(' ').collect();
        let outcome = state.apply(Command::parse(&args).unwrap()).unwrap();
        let topics = Topics::REPORT;
        assert_eq!(outcome.effect, Some(Effect::Subscribe { topics, count }));
    }
    assert_eq!(state.tree().leaves(state.desktops()[0].id), ids);
}

#[test]
fn a_window_that_answers_late_floats_in_the_center() {
    let (mut state, ids) = state(2);
    run(&mut state, "node -t floating").unwrap();
    // The size it still had, and then its answer.
    state.set_size(ids[1], 480, 590);
    state.set_size(ids[1], 300, 200);
    let content = |state: &State| state.placement(ids[1]).content;
    assert_eq!(content(&state), Rect::new(450, 250, 300, 200));
    run(&mut state, "node -z right 10 0").unwrap();
    state.set_size(ids[1], 200, 200);
    assert_eq!(content(&state), Rect::new(450, 250, 200, 200));
}

#[test]
fn a_small_place_does_not_change_the_floating_size() {
    let (mut state, ids) = state(2);
    run(&mut state, "node -t floating").unwrap();
    state.set_size(ids[1], 700, 200);
    run(&mut state, "node -t pseudo_tiled").unwrap();
    assert!(state.placement(ids[1]).content.width < 500);
    state.set_size(ids[1], 400, 200);
    run(&mut state, "node -t floating").unwrap();
    assert_eq!(state.placement(ids[1]).content.width, 700);
    // It may change where there is room.
    run(&mut state, "node @brother -t floating").unwrap();
    run(&mut state, "node -t pseudo_tiled").unwrap();
    state.set_size(ids[1], 600, 200);
    assert_eq!(state.placement(ids[1]).content.width, 600);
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
fn a_window_chooses_its_floating_size() {
    let (mut state, ids) = state(2);
    run(&mut state, "node -t floating").unwrap();
    assert_eq!(state.report(), "WMMONITOR:ODesktop:LT:TF:G\n");
    // Nothing can move or grow before the size is known.
    let size = |state: &State| state.placement(ids[1]).content;
    assert_eq!((size(&state).width, size(&state).height), (0, 0));
    assert!(run(&mut state, "node -v 10 10").is_err());
    assert!(run(&mut state, "node -z right 10 0").is_err());
    state.set_size(ids[1], 300, 200);
    assert_eq!(size(&state), Rect::new(450, 250, 300, 200));
    // Later it changes its size, but not its place.
    run(&mut state, "node -v 10 20").unwrap();
    state.set_size(ids[1], 310, 220);
    assert_eq!(size(&state), Rect::new(460, 270, 310, 220));
    // The other window has all the room, and is below.
    assert_eq!(state.placement(ids[0]).content.width, 1000 - 6 * 2 - 2);
    assert_eq!(state.placements()[0].node, ids[0]);
    run(&mut state, "node -f west").unwrap();
    assert_eq!(state.placements()[1].node, ids[1]);
    // Far away is as far as bspwm goes.
    for _ in 0..3 {
        run(&mut state, "node 0x2 -v 32767 -32768 -z right 32767 0").unwrap();
    }
    let good = state.to_json().unwrap();
    assert!(State::from_json(&good).is_some());
    let bad = good.replace("\"width\":32767", "\"width\":32768");
    assert_ne!(bad, good);
    assert!(State::from_json(&bad).is_none());
    let bad = good.replace("\"width\":32767", "\"width\":0");
    assert!(State::from_json(&bad).is_none());
}

#[test]
fn a_window_makes_itself_fullscreen() {
    let (mut state, ids) = state(2);
    run(&mut state, "node -t pseudo_tiled").unwrap();
    state.set_fullscreen(ids[1], false);
    assert_eq!(state.report(), "WMMONITOR:ODesktop:LT:TP:G\n");
    state.set_fullscreen(ids[1], true);
    state.set_fullscreen(ids[1], true);
    assert_eq!(state.report(), "WMMONITOR:ODesktop:LT:T=:G\n");
    let placed = state.placement(ids[1]);
    assert_eq!(placed.content, Rect::new(100, 50, 1000, 600));
    assert_eq!(placed.border, 0);
    state.set_fullscreen(ids[1], false);
    assert_eq!(state.report(), "WMMONITOR:ODesktop:LT:TP:G\n");
}

#[test]
fn repairs_the_stack() {
    let (mut state, ids) = state(3);
    run(&mut state, "node 0x1 -t floating").unwrap();
    let good = state.to_json().unwrap();
    let stack = "\"stack\":[2,4,1]";
    assert!(good.contains(stack), "{good}");
    for (bad, repaired) in [
        ("\"stack\":[1,9,4,4]", [ids[2], ids[1], ids[0]]),
        ("\"stack\":[]", [ids[1], ids[2], ids[0]]),
    ] {
        let loaded = State::from_json(&good.replace(stack, bad)).unwrap();
        assert_eq!(loaded.stack(), repaired, "{bad}");
    }
}

#[test]
fn desktops_that_do_not_exist_are_named() {
    let (mut state, _) = state(1);
    for command in [
        "desktop -f nowhere",
        "desktop -f ^9",
        "node -d %next",
        "query -D -d nowhere",
        "config -d nowhere window_gap 1",
    ] {
        let error = run(&mut state, command).unwrap_err();
        assert!(error.starts_with("There is no desktop"), "{command}");
    }
    // As in bspwm, nothing is said when a selector finds nothing.
    assert_eq!(run(&mut state, "desktop -f next"), Err(String::new()));
    assert_eq!(run(&mut state, "node -f @nowhere:/"), Err(String::new()));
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
fn rejects_desktops_that_do_not_fit() {
    let (mut state, _) = state(1);
    run(&mut state, "monitor -d I II").unwrap();
    let good = state.to_json().unwrap();
    assert!(State::from_json(&good).is_some());
    for (from, to) in [
        ("\"shown\":1", "\"shown\":9"),
        ("\"last_desktop\":2", "\"last_desktop\":1"),
        ("\"last_desktop\":2", "\"last_desktop\":4294967295"),
        ("\"roots\":{\"1\":", "\"roots\":{\"9\":"),
        ("\"id\":2", "\"id\":1"),
        ("\"name\":\"II\"", "\"name\":\"\""),
        ("\"name\":\"II\"", "\"name\":\"a\\nb\""),
        (
            "\"window_gap\":6,\"border_width\"",
            "\"window_gap\":99999,\"border_width\"",
        ),
        ("\"border_width\":1", "\"border_width\":70000"),
        ("\"border_width\":null", "\"border_width\":-1"),
        ("\"border\":null", "\"border\":70000"),
        ("\"padding\":{\"top\":0", "\"padding\":{\"top\":40000"),
        ("\"status_prefix\":\"W\"", "\"status_prefix\":\"a\\nb\""),
    ] {
        assert!(good.contains(from), "{from} not in {good}");
        assert!(State::from_json(&good.replace(from, to)).is_none(), "{to}");
    }
}

#[test]
fn loads_the_state_of_an_older_zbspwm() {
    let (state, ids) = state(2);
    let mut old: serde_json::Value = serde_json::from_str(&state.to_json().unwrap()).unwrap();
    old["history"].as_object_mut().unwrap().remove("needle");
    let remove = |from: &mut serde_json::Value, names: &[&str]| {
        for name in names {
            assert!(
                from.as_object_mut().unwrap().remove(*name).is_some(),
                "{name}"
            );
        }
    };
    let new = [
        "window_gap",
        "padding",
        "automatic_scheme",
        "click_to_focus",
        "status_prefix",
    ];
    remove(&mut old["config"], &new);
    for (list, names) in [
        ("monitors", &["border_width", "padding"][..]),
        ("desktops", &["border_width", "padding", "user_layout"]),
    ] {
        old[list]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .for_each(|of| remove(of, names));
    }
    for node in old["tree"]["nodes"].as_object_mut().unwrap().values_mut() {
        node.as_object_mut().unwrap().remove("flags").unwrap();
        node.as_object_mut().unwrap().remove("presel").unwrap();
        remove(&mut node["shape"], &["border"]);
    }
    let loaded = State::from_json(&old.to_string()).unwrap();
    assert_eq!(loaded.to_json().unwrap(), state.to_json().unwrap());
    assert_eq!(loaded.focused(), Some(ids[1]));
}

#[test]
fn repairs_a_stale_focus_history() {
    let on_first = |nodes: &[u32]| {
        let place = |node| format!("{{\"desktop\":1,\"node\":{node}}}");
        let places: Vec<_> = nodes.iter().map(place).collect();
        format!("\"places\":[{}]", places.join(","))
    };
    let (state, ids) = state(2);
    let text = state.to_json().unwrap();
    let stale = text.replace(&on_first(&[1, 2]), &on_first(&[2, 3, 77]));
    assert_ne!(stale, text);
    assert_eq!(State::from_json(&stale).unwrap().focused(), Some(ids[1]));
    // Then the most recent one counts, or any if there is none.
    let lost = text.replace("\"focus\":2", "\"focus\":77");
    assert_ne!(lost, text);
    assert_eq!(State::from_json(&lost).unwrap().focused(), Some(ids[1]));
    let empty = lost.replace(&on_first(&[1, 2]), &on_first(&[]));
    assert_ne!(empty, lost);
    assert_eq!(State::from_json(&empty).unwrap().focused(), Some(ids[0]));
    // A walk through the history cannot be at a node that is not in it.
    let astray = text
        .replace(&on_first(&[1, 2]), &on_first(&[2]))
        .replace("\"needle\":null", "\"needle\":{\"desktop\":1,\"node\":1}");
    assert!(astray.contains("\"needle\":{"));
    let loaded = State::from_json(&astray).unwrap().to_json().unwrap();
    assert!(loaded.contains("\"needle\":null"), "{loaded}");
}

#[test]
fn hidden_windows_leave_their_room_and_the_focus() {
    let (mut state, ids) = state(3);
    run(&mut state, "node -g hidden").unwrap();
    assert_eq!(state.focused(), Some(ids[1]));
    assert_eq!(state.placements().len(), 2);
    assert_eq!(state.placement(ids[1]).content.height, 600 - 6 * 2 - 2);
    assert!(run(&mut state, "node any.hidden -f").is_err());
    for command in ["node @/ -g hidden=on", "desktop -f"] {
        run(&mut state, command).unwrap();
        assert_eq!(state.focused(), None, "{command}");
        assert!(state.placements().is_empty(), "{command}");
    }
    let saved = state.to_json().unwrap();
    assert_eq!(State::from_json(&saved).unwrap().focused(), None);
    run(&mut state, "node any.hidden.window -g hidden").unwrap();
    assert_eq!(state.placements().len(), 1);
    assert_eq!(state.focused(), Some(state.placements()[0].node));
}

#[test]
fn sticky_windows_come_along() {
    let (mut state, ids) = state(2);
    run(&mut state, "monitor -d a b c").unwrap();
    run(&mut state, "node -g sticky").unwrap();
    assert!(
        state.report().ends_with(":LT:TT:GS\n"),
        "{}",
        state.report()
    );
    run(&mut state, "desktop -f b").unwrap();
    assert_eq!(state.focused(), Some(ids[1]));
    assert_eq!(state.placements().len(), 1);
    assert!(run(&mut state, "node -d c").is_err());
    // The next desktop is not the one that gets the other windows.
    run(&mut state, "desktop -f c").unwrap();
    run(&mut state, "desktop -f a").unwrap();
    run(&mut state, "desktop -f c").unwrap();
    run(&mut state, "desktop -r").unwrap();
    assert_eq!(state.desktops().len(), 2);
    assert_eq!(state.tree().desktop_of(ids[1]), Some(state.shown()));
    assert_eq!(state.focused(), Some(ids[1]));
    // One on another desktop comes to the one on screen.
    run(&mut state, "desktop -f b").unwrap();
    run(&mut state, "node any.!local.window -g sticky").unwrap();
    assert_eq!(state.placements().len(), 2);
}

#[test]
fn a_sticky_window_keeps_the_focus_unless_another_is_chosen() {
    let (mut state, ids) = state(3);
    run(&mut state, "monitor -d a b").unwrap();
    run(&mut state, "node -d b").unwrap();
    run(&mut state, "node -g sticky").unwrap();
    run(&mut state, "node any.!local -f").unwrap();
    assert_eq!(state.focused(), Some(ids[2]));
    run(&mut state, "node any.sticky -f").unwrap();
    run(&mut state, "desktop -f a").unwrap();
    assert_eq!(state.focused(), Some(ids[1]));
}

#[test]
fn a_sticky_window_stays_below_the_one_it_follows() {
    let (mut state, ids) = state(4);
    run(&mut state, "monitor -d a b").unwrap();
    run(&mut state, "node @/1 -g sticky").unwrap();
    run(&mut state, "node -d b --follow").unwrap();
    assert_eq!(state.stack(), ids);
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
fn a_saved_focus_on_a_hidden_window_moves() {
    let (mut state, ids) = state(2);
    run(&mut state, "node @/1 -g hidden").unwrap();
    let saved = state.to_json().unwrap();
    let focus = |id: NodeId| format!("\"focus\":{}", serde_json::to_string(&id).unwrap());
    let damaged = saved.replace(&focus(ids[1]), &focus(ids[0]));
    assert_ne!(damaged, saved);
    let loaded = State::from_json(&damaged).unwrap();
    assert_eq!(loaded.focused(), Some(ids[1]));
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
fn a_saved_sticky_window_is_on_screen() {
    let (mut state, _) = state(1);
    run(&mut state, "monitor -d a b").unwrap();
    run(&mut state, "node -g sticky -g locked").unwrap();
    let saved = state.to_json().unwrap();
    let damaged = saved.replace("\"shown\":1", "\"shown\":2");
    assert_ne!(damaged, saved);
    let mut loaded = State::from_json(&damaged).unwrap();
    assert!(run(&mut loaded, "query -N -n any.sticky").is_err());
    run(&mut loaded, "node any.locked -d b --follow").unwrap();
}

#[test]
fn windows_that_leave_fullscreen_together_go_to_their_layers() {
    let (mut state, ids) = state(3);
    run(&mut state, "monitor -d a b").unwrap();
    let [first, other, last] = [0, 1, 2].map(|at| format!("node 0x{:X}", ids[at].0));
    let hide = "-t floating -t fullscreen -g hidden";
    run(&mut state, &format!("{first} {hide}")).unwrap();
    run(&mut state, &format!("{other} -d b -t fullscreen")).unwrap();
    run(&mut state, &format!("{last} -f -t fullscreen")).unwrap();
    run(&mut state, "desktop -f b").unwrap();
    run(&mut state, "desktop -f a").unwrap();
    run(&mut state, "node -t tiled").unwrap();
    assert_eq!(state.stack(), [ids[2], ids[0], ids[1]]);
}

fn open(state: &mut State, app_id: &str, title: &str) -> NodeId {
    let window = Window {
        app_id: app_id.into(),
        title: title.into(),
        ..Window::default()
    };
    state.open_window(window, Wishes::default())
}

#[test]
fn the_pointer_focuses_but_does_not_raise() {
    let (mut state, ids) = state(3);
    run(&mut state, "node @/1 -t floating").unwrap();
    run(&mut state, "node @/2/1 -t floating").unwrap();
    let stack = state.stack().to_vec();
    state.focus_with_pointer(ids[0]);
    assert_eq!(state.focused(), Some(ids[2]));
    run(&mut state, "config focus_follows_pointer true").unwrap();
    for id in [ids[0], ids[1]] {
        state.focus_with_pointer(id);
        assert_eq!(state.focused(), Some(id));
        assert_eq!(state.stack(), stack);
    }
    // A click does.
    state.focus(ids[0]);
    assert_eq!(state.stack().last(), Some(&ids[0]));
}

#[test]
fn drags_tiled_windows() {
    let (mut state, ids) = state(3);
    run(&mut state, "config window_gap 0").unwrap();
    run(&mut state, "config border_width 0").unwrap();
    let content = |state: &State, at: usize| state.placement(ids[at]).content;
    // The left half, and the right one in an upper and a lower part.
    let halves = Rect::new(100, 50, 500, 600);
    assert_eq!(content(&state, 0), halves);
    let start = |state: &State, at: usize, action, x, y| state.start_drag(ids[at], action, (x, y));
    let side = PointerAction::ResizeSide;
    for (x, y, horizontal, vertical) in [
        (110, 350, Some(Direction::West), None),
        (590, 350, Some(Direction::East), None),
        (350, 60, None, Some(Direction::North)),
        (350, 640, None, Some(Direction::South)),
    ] {
        let expected = Drag::Resize {
            horizontal,
            vertical,
        };
        assert_eq!(start(&state, 0, side, x, y), Some(expected));
    }
    let corner = start(&state, 2, PointerAction::ResizeCorner, 610, 360).unwrap();
    state.drag(ids[2], corner, (100, -60), (710, 300));
    assert_eq!(content(&state, 0), Rect::new(100, 50, 600, 600));
    assert_eq!(content(&state, 1), Rect::new(700, 50, 400, 240));
    // Nothing happens above the window itself or outside of all.
    let drag = start(&state, 0, PointerAction::Move, 110, 60).unwrap();
    for at in [(120, 60), (0, 0)] {
        state.drag(ids[0], drag, (10, 0), at);
        assert_eq!(content(&state, 0).x, 100);
    }
    state.drag(ids[0], drag, (600, 0), (710, 60));
    assert_eq!(content(&state, 0), Rect::new(700, 50, 400, 240));
    assert_eq!(state.focused(), Some(ids[2]));
    run(&mut state, "node -t fullscreen").unwrap();
    assert_eq!(start(&state, 2, PointerAction::Move, 110, 60), None);
}

#[test]
fn drags_floating_windows() {
    let (mut state, ids) = state(2);
    run(&mut state, "node -t floating").unwrap();
    state.set_floating(ids[1], Rect::new(300, 200, 400, 300));
    let place = |state: &State| state.tree().get(ids[1]).unwrap().shape.floating.unwrap();
    let drag = state.start_drag(ids[1], PointerAction::Move, (310, 210));
    state.drag(ids[1], drag.unwrap(), (-50, 7), (260, 217));
    assert_eq!(place(&state), Rect::new(250, 207, 400, 300));
    let drag = state.start_drag(ids[1], PointerAction::ResizeCorner, (260, 217));
    state.drag(ids[1], drag.unwrap(), (10, 20), (270, 237));
    assert_eq!(place(&state), Rect::new(260, 227, 390, 280));
    state.drag(ids[1], drag.unwrap(), (1000, i32::MAX), (270, 237));
    assert_eq!(place(&state), Rect::new(649, 506, 1, 1));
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
fn rules_choose_by_app_id_and_title() {
    let (mut state, _) = state(0);
    for rule in [
        "rule -a foot state=floating",
        "rule -a foot::*secret* locked=on",
        "rule -a *::secret private=on",
        "rule -a foot:other marked=on",
        "rule -a fo\\:ot -o locked = on",
        // Not all of this makes sense, but the rest counts.
        "rule -a name=foot instance=x state=floating",
        "rule -a foot state=wrong",
        "rule -a wrong state=on border=off sticky hidden=on",
    ] {
        run(&mut state, rule).unwrap();
    }
    let mut look = |app_id: &str, title: &str| {
        let id = open(&mut state, app_id, title);
        let node = state.tree().get(id).unwrap();
        let (mode, flags) = (node.shape.mode, node.flags);
        (mode, flags.locked, flags.private, flags.marked)
    };
    assert_eq!(look("foot", ""), (Mode::Floating, false, false, false));
    assert_eq!(look("foot", "secret"), (Mode::Floating, false, true, false));
    assert_eq!(look("fo:ot", ""), (Mode::Tiled, true, false, false));
    assert_eq!(look("fo:ot", ""), (Mode::Tiled, false, false, false));
    assert_eq!(look("wrong", ""), (Mode::Tiled, false, false, false));
    assert_eq!(look("name=foot", ""), (Mode::Floating, false, false, false));
}

#[test]
fn rules_choose_the_place_and_size() {
    let (mut state, ids) = state(2);
    run(&mut state, "monitor -d a b").unwrap();
    run(&mut state, "rule -a there desktop=b").unwrap();
    run(&mut state, "rule -a follow desktop=b follow=on").unwrap();
    run(
        &mut state,
        "rule -a beside node=@/1 split_dir=north split_ratio=0.25",
    )
    .unwrap();
    run(&mut state, "rule -a quiet focus=off").unwrap();
    run(
        &mut state,
        "rule -a size state=floating rectangle=300x200+110+70",
    )
    .unwrap();
    run(
        &mut state,
        "rule -a middle rectangle=300x200+110+70 center=on",
    )
    .unwrap();
    let beside = open(&mut state, "beside", "");
    let split = state.tree().get(beside).unwrap().parent.unwrap();
    assert_eq!(state.tree().children(split), Some((beside, ids[0])));
    assert_eq!(state.tree().ratio(split), Some(0.25));
    assert_eq!(state.focused(), Some(beside));
    open(&mut state, "quiet", "");
    assert_eq!(state.focused(), Some(beside));
    let size = open(&mut state, "size", "");
    assert_eq!(state.placement(size).content, Rect::new(111, 71, 300, 200));
    let middle = open(&mut state, "middle", "");
    run(&mut state, "node -t floating").unwrap();
    assert_eq!(
        state.placement(middle).content,
        Rect::new(450, 250, 300, 200)
    );
    let there = open(&mut state, "there", "");
    assert_eq!(state.focused(), Some(middle));
    assert_eq!(state.desktops()[1].focus, Some(there));
    run(&mut state, "rule -a both node=0xFFFF node=@a:/1 desktop=b").unwrap();
    let both = open(&mut state, "both", "");
    assert_eq!(state.tree().desktop_of(both), Some(state.desktops()[0].id));
    let follow = open(&mut state, "follow", "");
    assert_eq!(state.focused(), Some(follow));
    assert_eq!(state.shown(), state.desktops()[1].id);
}

#[test]
fn rules_can_be_listed_and_removed() {
    let (mut state, _) = state(0);
    for rule in [
        "a state=tiled",
        "b:c:d -o hidden=on",
        "b sticky=on",
        "e x=y",
        "f x=y",
    ] {
        run(&mut state, &format!("rule -a {rule}")).unwrap();
    }
    let saved = state.to_json().unwrap();
    assert_eq!(State::from_json(&saved).unwrap().to_json().unwrap(), saved);
    let all = "a:*:* => state=tiled\nb:c:d -> hidden=on\nb:*:* => sticky=on\n";
    assert!(run(&mut state, "rule -l").unwrap().starts_with(all));
    run(&mut state, "rule -r ^1 tail b ^0 ^9 nothing").unwrap();
    assert_eq!(run(&mut state, "rule -l").unwrap(), "e:*:* => x=y\n");
    for rule in ["g::one", "g::two", "g::three"] {
        run(&mut state, &format!("rule -a {rule} x=y")).unwrap();
    }
    run(&mut state, "rule -r ^2 g:*:three").unwrap();
    let left = "e:*:* => x=y\ng:*:two => x=y\n";
    assert_eq!(run(&mut state, "rule -l").unwrap(), left);
    run(&mut state, "rule -r *").unwrap();
    run(&mut state, "rule -r head tail").unwrap();
    assert_eq!(run(&mut state, "rule -l").unwrap(), "");
}

#[test]
fn limits_rules() {
    let (mut state, _) = state(0);
    let long = "x".repeat(500);
    assert!(run(&mut state, &format!("rule -a {long} a=b")).is_err());
    for _ in 0..500 {
        run(&mut state, "rule -a x y=z").unwrap();
    }
    assert!(run(&mut state, "rule -a x y=z").is_err());
    let saved = state.to_json().unwrap();
    assert!(State::from_json(&saved).is_some());
    assert!(State::from_json(&saved.replacen("y=z", &long, 1)).is_none());
}

#[test]
fn the_largest_state_can_be_saved() {
    let (mut state, _) = state(0);
    // JSON needs six bytes for this character, and two for a quote.
    let rule = format!("rule -a {} a=b", "\u{1}".repeat(495));
    for _ in 0..500 {
        run(&mut state, &rule).unwrap();
    }
    let name = "\"".repeat(255);
    run(
        &mut state,
        &format!("monitor -d{}", format!(" {name}").repeat(1000)),
    )
    .unwrap();
    let saved = state.to_json().unwrap();
    // The windows of a full tree need less than 4 MiB more.
    assert!(saved.len() + (4 << 20) < MAX_SAVED, "{}", saved.len());
    assert!(State::from_json(&saved).is_some());
}

#[test]
fn dialogs_float_unless_a_rule_says_otherwise() {
    let (mut state, _) = state(1);
    let window = |app_id: &str| Window {
        app_id: app_id.into(),
        ..Window::default()
    };
    let mut wishes = Wishes {
        floating: true,
        ..Wishes::default()
    };
    run(&mut state, "rule -a tiled state=tiled").unwrap();
    let mut open = |app_id, wishes| {
        let id = state.open_window(window(app_id), wishes);
        let shape = state.tree().get(id).unwrap().shape;
        (shape.mode, shape.last)
    };
    assert_eq!(open("dialog", wishes).0, Mode::Floating);
    assert_eq!(open("tiled", wishes).0, Mode::Tiled);
    wishes.fullscreen = true;
    assert_eq!(open("game", wishes), (Mode::Fullscreen, Mode::Floating));
}

#[test]
fn a_drag_ends_when_the_window_leaves_the_screen() {
    for command in ["desktop -f b", "node -d b", "node -g hidden"] {
        let (mut state, ids) = state(2);
        run(&mut state, "monitor -d a b").unwrap();
        run(&mut state, "desktop -f b").unwrap();
        state.add_window(Window::default());
        run(&mut state, "desktop -f a").unwrap();
        let drag = state.start_drag(ids[1], PointerAction::Move, (700, 100));
        run(&mut state, command).unwrap();
        let before = state.to_json().unwrap();
        state.drag(ids[1], drag.unwrap(), (-500, 0), (200, 100));
        assert_eq!(state.to_json().unwrap(), before, "{command}");
    }
}

#[test]
fn resizing_respects_the_limits_of_a_window() {
    let (mut state, ids) = state(1);
    run(&mut state, "node -t floating").unwrap();
    let start = Rect::new(300, 200, 400, 300);
    let window = state.window_mut(ids[0]).unwrap();
    (window.min_size, window.max_size) = ((200, 100), (0, 350));
    for (handle, by, expected) in [
        ("top_left", "300 -80", Rect::new(500, 150, 200, 350)),
        ("bottom_right", "-300 -300", Rect::new(300, 200, 200, 100)),
        ("bottom_right", "900 900", Rect::new(300, 200, 1300, 350)),
    ] {
        state.set_floating(ids[0], start);
        run(&mut state, &format!("node -z {handle} {by}")).unwrap();
        let shape = state.tree().get(ids[0]).unwrap().shape;
        assert_eq!(shape.floating, Some(expected), "{handle} {by}");
    }
}

#[test]
fn a_scratchpad_comes_to_the_screen_and_goes() {
    let (mut state, ids) = state(2);
    run(&mut state, "monitor -d a b").unwrap();
    run(
        &mut state,
        "rule -a sticky sticky=on state=floating hidden=on",
    )
    .unwrap();
    for name in ["sticky", "plain"] {
        run(&mut state, "desktop -f a").unwrap();
        let id = open(&mut state, name, "");
        let command = format!("scratchpad {name}");
        run(&mut state, "node -f last").ok();
        run(&mut state, "desktop -f b").unwrap();
        run(&mut state, &command).unwrap();
        assert_eq!(state.focused(), Some(id), "{name}");
        assert_eq!(state.placements().len(), 1, "{name}");
        // Without the focus it hides as well.
        let other = open(&mut state, "other", "");
        run(&mut state, &command).unwrap();
        assert_eq!(state.focused(), Some(other), "{name}");
        assert_eq!(state.placements().len(), 1, "{name}");
        // The window that it was opened over gets the focus back.
        run(&mut state, &command).unwrap();
        assert_eq!(state.focused(), Some(id), "{name}");
        run(&mut state, &command).unwrap();
        assert_eq!(state.focused(), Some(other), "{name}");
        state.remove_window(other);
        state.remove_window(id);
    }
    run(&mut state, "desktop -f a").unwrap();
    assert!(ids.contains(&state.focused().unwrap()));
}

#[test]
fn a_scratchpad_can_have_several_windows() {
    let (mut state, ids) = state(1);
    let (first, second) = (
        open(&mut state, "pad", "one"),
        open(&mut state, "pad", "two"),
    );
    run(&mut state, "node -g hidden").unwrap();
    // One of them is on screen, so the others do not appear.
    run(&mut state, "scratchpad pad").unwrap();
    assert_eq!(state.focused(), Some(ids[0]));
    assert_eq!(state.placements().len(), 1);
    run(&mut state, "scratchpad pad").unwrap();
    assert_eq!(state.placements().len(), 3);
    // It had the focus after the second one was hidden.
    assert_eq!(state.focused(), Some(first));
    run(&mut state, "scratchpad pad").unwrap();
    assert_eq!(state.placements().len(), 1);
    // They come above other windows on another desktop, in the order they had.
    run(&mut state, "monitor -d a b").unwrap();
    for id in [first, second] {
        run(&mut state, &format!("node 0x{:X} -t floating", id.0)).unwrap();
    }
    run(&mut state, "desktop -f b").unwrap();
    let other = open(&mut state, "other", "");
    run(&mut state, "node -t floating").unwrap();
    run(&mut state, "scratchpad pad").unwrap();
    let shown: Vec<_> = state.placements().iter().map(|p| p.node).collect();
    assert_eq!(shown, [other, second, first]);
    assert_eq!(state.focused(), Some(first));
    // Hiding leaves those on another desktop there.
    run(&mut state, &format!("node 0x{:X} -d a", first.0)).unwrap();
    run(&mut state, "scratchpad pad").unwrap();
    assert_ne!(state.tree().desktop_of(first), Some(state.shown()));
    run(&mut state, "scratchpad pad").unwrap();
    run(&mut state, "scratchpad pad:pad:one").unwrap();
    assert_eq!(state.placements().len(), 2);
    let missing = ["scratchpad missing", "scratchpad", "scratchpad pad pad"];
    // These would gather every window.
    for command in missing
        .into_iter()
        .chain(["scratchpad *", "scratchpad ", "scratchpad :pad"])
    {
        assert!(run(&mut state, command).is_err(), "{command}");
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
fn as_many_windows_as_possible_do_no_harm() {
    // Tests have a smaller stack than programs.
    let thread = std::thread::Builder::new().stack_size(8 << 20);
    let test = thread.spawn(|| {
        let (mut state, _) = state(MAX_WINDOWS - 1);
        assert!(!state.is_full());
        let last = state.add_window(Window::default());
        assert!(state.is_full());
        run(&mut state, "node -z left 10 0").unwrap();
        run(&mut state, "query -T -m").unwrap();
        assert!(State::from_json(&state.to_json().unwrap()).is_some());
        state.remove_window(last);
        assert!(!state.is_full());
    });
    test.unwrap().join().unwrap();
}

fn screen(name: &str, left: i32) -> Screen {
    let area = Rect::new(left, 0, 1000, 600);
    Screen {
        name: name.into(),
        area,
        free_area: area,
    }
}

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
fn events_are_in_the_words_of_bspwm() {
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    assert!(state.take_events().is_empty());
    state.watch();
    let mut heard = |change: &dyn Fn(&mut State)| {
        change(&mut state);
        let events = state.take_events();
        // Shorter to read.
        let short = |event: &Event| event.line().trim_end().replace("0x0000000", "");
        events.iter().map(short).collect::<Vec<_>>()
    };
    let open = |state: &mut State| _ = state.add_window(Window::default());
    assert_eq!(
        heard(&open),
        [
            "node_add 1 1 0 1",
            "node_focus 1 1 1",
            "node_geometry 1 1 1 986x586+6+6"
        ]
    );
    let command = |text: &'static str| move |state: &mut State| _ = run(state, text).unwrap();
    for (text, expected) in [
        ("query -T -m", &[][..]),
        ("node -g marked=off", &[]),
        ("node -g marked", &["node_flag 1 1 1 marked on"]),
        (
            "node -p west -o 0.25",
            &[
                "node_presel 1 1 1 dir west",
                "node_presel 1 1 1 ratio 0.250000",
            ],
        ),
        ("node -p cancel", &["node_presel 1 1 1 cancel"]),
        (
            "node -t fullscreen",
            &[
                "node_state 1 1 1 tiled off",
                "node_state 1 1 1 fullscreen on",
                "node_geometry 1 1 1 1000x600+0+0",
            ],
        ),
        (
            "monitor -d a b",
            &["desktop_add 1 3 b", "desktop_rename 1 1 Desktop a"],
        ),
        ("desktop b -l monocle", &["desktop_layout 1 3 monocle"]),
        ("monitor -n big", &["monitor_rename 1 left big"]),
        (
            "node -m right",
            &[
                "node_transfer 1 1 1 2 2 0",
                "node_activate 2 2 1",
                "node_geometry 2 2 1 1000x600+1000+0",
            ],
        ),
        (
            "monitor -f right",
            &["monitor_focus 2", "desktop_focus 2 2", "node_focus 2 2 1"],
        ),
        ("desktop b -s a", &["desktop_swap 1 3 1 1"]),
        ("monitor -s big", &["monitor_swap 2 1"]),
        ("desktop b -m right", &["desktop_transfer 1 3 2"]),
        ("desktop b -r", &["desktop_remove 2 3"]),
    ] {
        assert_eq!(heard(&command(text)), expected, "{text}");
    }
    let unplug = |state: &mut State| state.set_screens(&[screen("left", 0)]);
    let events = heard(&unplug);
    assert!(events.contains(&"desktop_transfer 2 2 1".into()));
    assert!(events.contains(&"monitor_remove 2".into()));
    let plug = |state: &mut State| state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    assert!(heard(&plug).contains(&"monitor_add 3 right 1000x600+1000+0".into()));
    let drag = |state: &mut State| state.note_drag(NodeId(1), PointerAction::ResizeSide, true);
    assert_eq!(heard(&drag), ["pointer_action 3 2 1 resize_side begin"]);
    // As in bspwm, a `+` comes before a negative place too.
    run(&mut state, "node any.window -t floating").unwrap();
    state.set_size(NodeId(1), 300, 200);
    run(&mut state, "node any.window -v -3000 -3000").unwrap();
    state.take_events();
    let place = state.placement(NodeId(1)).content;
    let (x, y) = (place.x - 2, place.y - 2);
    assert!(x < 0 && y < 0);
    let heard = |state: &mut State| state.take_events();
    run(&mut state, "node any.window -v -1 -1").unwrap();
    let events = heard(&mut state);
    let line = events.last().unwrap().line().trim_end();
    assert!(line.ends_with(&format!(" 300x200+{x}+{y}")), "{line}");
    // A drag also ends when its window has closed.
    state.remove_window(NodeId(1));
    state.take_events();
    state.note_drag(NodeId(1), PointerAction::ResizeSide, false);
    let events = heard(&mut state);
    assert!(events[0].line().ends_with(" 0x00000001 resize_side end\n"));
}

#[test]
fn topics_choose_events() {
    let topics = |text: &str| {
        let words: Vec<_> = text.split(' ').collect();
        match Command::parse(&words).unwrap() {
            Command::Subscribe { topics, .. } => topics,
            other => panic!("{other:?}"),
        }
    };
    let mut state = State::default();
    state.watch();
    state.add_window(Window::default());
    let events = state.take_events();
    let count = |text: &str| events.iter().filter(|e| topics(text).include(e)).count();
    assert_eq!(count("subscribe all"), 3);
    assert_eq!(count("subscribe node"), 3);
    assert_eq!(count("subscribe node_add desktop"), 1);
    assert_eq!(count("subscribe node_add node_focus"), 2);
    assert_eq!(count("subscribe monitor"), 0);
    assert_eq!(count("subscribe"), 0);
    assert!(topics("subscribe all").has_report());
    assert!(!topics("subscribe node").has_report());
    assert!(!topics("subscribe report").has_events());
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
fn a_window_opens_from_the_side_away_from_its_brother() {
    let (mut state, ids) = state(3);
    let origin = |state: &State, at: usize| {
        let place = state.placement(ids[at]).content;
        let Rect {
            x,
            y,
            width,
            height,
        } = state.opening_side(ids[at])?;
        let end = (place.x + place.width, place.y + place.height);
        Some((
            (x, y) == (place.x, place.y),
            (x + width, y + height) == end,
            width,
            height,
        ))
    };
    let place = |state: &State, at: usize| state.placement(ids[at]).content;
    // The first one is at the left of the others, which are above each other.
    let height = place(&state, 0).height;
    assert_eq!(origin(&state, 0), Some((true, false, 0, height)));
    let width = place(&state, 2).width;
    assert_eq!(origin(&state, 1), Some((true, false, width, 0)));
    assert_eq!(origin(&state, 2), Some((false, true, width, 0)));
    for command in [
        "node -t floating",
        "node -t pseudo_tiled",
        "node -t fullscreen",
    ] {
        run(&mut state, command).unwrap();
        assert_eq!(origin(&state, 2), None, "{command}");
        // Floating, it leaves the place to its brother.
        let takes_all = command == "node -t floating" || command == "node -t fullscreen";
        assert_eq!(origin(&state, 1).is_none(), takes_all, "{command}");
        run(&mut state, "node -t tiled").unwrap();
    }
    run(&mut state, "desktop -l monocle").unwrap();
    assert_eq!(origin(&state, 2), None);
    run(&mut state, "desktop -l tiled").unwrap();
    run(&mut state, "node --tab north").unwrap();
    assert_eq!(origin(&state, 2), None);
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

/// The windows on screen, by the order in which they opened.
fn on_screen(state: &State) -> Vec<u32> {
    let mut ids: Vec<_> = state.placements().iter().map(|p| p.node.0).collect();
    ids.sort();
    ids
}

#[test]
fn windows_become_tabs() {
    let (mut state, ids) = state(3);
    let place = |state: &State, id: NodeId| state.placement(id).content;
    let [a, b, c] = [ids[0], ids[1], ids[2]];
    let whole = place(&state, a);
    // c is below b, on the right.
    run(&mut state, "node --tab west").unwrap();
    assert_eq!(on_screen(&state), [b.0, c.0]);
    // Below a strip of 6 pixels.
    assert_eq!(place(&state, c), whole_below(whole, 6));
    assert_eq!(place(&state, a), place(&state, c));
    // The last tab is lit, and there is one pixel between the two.
    let strip = state.colored();
    let config = state.config();
    assert_eq!(
        strip,
        [
            (Rect::new(106, 56, 244, 6), config.normal_border_color),
            (Rect::new(351, 56, 246, 6), config.focused_border_color),
        ]
    );
    run(&mut state, "node -f next.same_tabs.window").unwrap();
    assert_eq!(
        (state.focused(), on_screen(&state)),
        (Some(a), vec![a.0, b.0])
    );
    run(&mut state, "node -f east").unwrap();
    assert_eq!(state.focused(), Some(b));
    let strip = state.colored();
    assert_eq!(strip[0].1, state.config().active_border_color);
    // Back to the tab that was there, and the third one joins.
    run(&mut state, "node -f west").unwrap();
    assert_eq!(state.focused(), Some(a));
    run(&mut state, "node east --tab focused").unwrap();
    assert_eq!(on_screen(&state), [a.0]);
    assert_eq!(state.colored().len(), 3);
    assert!(run(&mut state, "node --tab next.window").is_err());
    // The one that closes leaves the others together.
    state.remove_window(a);
    assert_eq!(on_screen(&state).len(), 1);
    assert_eq!(state.colored().len(), 2);
    // One is no longer a tab.
    run(&mut state, "node --untab").unwrap();
    assert_eq!(on_screen(&state), [b.0, c.0]);
    assert!(state.colored().is_empty());
    assert!(run(&mut state, "node --untab").is_err());
}

fn whole_below(rect: Rect, strip: i32) -> Rect {
    Rect::new(rect.x, rect.y + strip, rect.width, rect.height - strip)
}

#[test]
fn others_go_beside_tabs() {
    let (mut state, ids) = state(2);
    run(&mut state, "node --tab west").unwrap();
    let count = |state: &mut State| run(state, "query -N -n .same_tabs.window");
    let tabs = |state: &mut State| count(state).unwrap_or_default().lines().count();
    assert_eq!(tabs(&mut state), 2);
    let other = state.add_window(Window::default());
    assert_eq!(on_screen(&state), [ids[1].0, other.0]);
    // A preselection is for all tabs.
    run(&mut state, "node west -f -p north").unwrap();
    let presel = "query -N -n .!automatic";
    let group = run(&mut state, "query -N -n .tabbed").unwrap();
    assert_eq!(run(&mut state, presel).unwrap(), group);
    let above = state.add_window(Window::default());
    let [top, tab] = [above, ids[1]].map(|id| state.placement(id).content);
    assert_eq!(top.x, tab.x);
    assert!(top.y < tab.y);
    // Dragging a tab onto another window exchanges them.
    state.focus(ids[1]);
    run(&mut state, &format!("node -s 0x{:X}", other.0)).unwrap();
    assert_eq!(state.focused(), Some(ids[1]));
    assert_eq!(on_screen(&state).len(), 3);
    assert!(state.tree().group_of(other).is_some());
    assert!(state.tree().group_of(ids[1]).is_none());
}

#[test]
fn tabs_count_as_one_window() {
    let (mut state, ids) = state(5);
    for id in &ids[2..] {
        run(
            &mut state,
            &format!("node 0x{:X} --tab 0x{:X}", id.0, ids[1].0),
        )
        .unwrap();
    }
    run(&mut state, "node @/ -r 0.9").unwrap();
    run(&mut state, "node @/ -B").unwrap();
    assert_eq!(
        run(&mut state, "query -T -n @/")
            .unwrap()
            .matches("\"tabbed\":true")
            .count(),
        1
    );
    let ratio = |state: &State| {
        state
            .tree()
            .ratio(state.tree().root(state.shown()).unwrap())
    };
    assert_eq!(ratio(&state), Some(0.5));
    // Resizing moves the sides of all of them, and there is nothing above.
    run(&mut state, "node -z left -100 0").unwrap();
    assert!(ratio(&state).unwrap() < 0.45);
    assert!(run(&mut state, "node -z top 0 -20").is_err());
    // The order stays when what is around them turns.
    let order = |state: &State| state.tree().leaves(state.shown());
    let before = order(&state);
    run(&mut state, "node @/ -R 180").unwrap();
    assert_eq!(order(&state)[..4], before[1..]);
    // In a tiny place, the others still have theirs.
    state.set_area(Rect::new(0, 0, 90, 60));
    let tab = state.focused().unwrap();
    assert!(state.placement(tab).content.height > 0);
}

#[test]
fn tabs_survive_what_happens_to_them() {
    let (mut state, ids) = state(3);
    run(&mut state, "monitor -d I II").unwrap();
    run(&mut state, "node --tab west").unwrap();
    run(&mut state, "node -f prev.same_tabs.window").unwrap();
    let shown = state.focused().unwrap();
    // Sent away and back, and focused as a whole.
    for command in ["node @parent -d II", "desktop -f II", "node @parent -f"] {
        run(&mut state, command).unwrap();
        assert!(
            state
                .placements()
                .iter()
                .all(|p| p.node == shown || p.node == ids[1]),
            "{command}"
        );
    }
    let loaded = State::from_json(&state.to_json().unwrap()).unwrap();
    assert_eq!(loaded.stack(), state.stack());
    // One that floats is not a tab meanwhile, and a single one has no strip.
    state.focus(shown);
    run(&mut state, "node -t floating").unwrap();
    assert_eq!(state.placements().len(), 2);
    assert!(state.colored().is_empty());
    run(&mut state, "node -t tiled").unwrap();
    assert_eq!((state.placements().len(), state.colored().len()), (1, 2));
    run(&mut state, "node -g hidden=on").unwrap();
    assert_eq!((state.placements().len(), state.colored().len()), (1, 0));
    run(&mut state, "node any.hidden.window -g hidden=off").unwrap();
    run(&mut state, "desktop -l monocle").unwrap();
    assert_eq!((state.placements().len(), state.colored().len()), (1, 0));
    run(&mut state, "desktop -l tiled").unwrap();
    // The history may be off.
    run(&mut state, "wm -h off").unwrap();
    for _ in 0..3 {
        run(&mut state, "node -f next.same_tabs.window").unwrap();
        assert_eq!(on_screen(&state), [state.focused().unwrap().0]);
    }
    run(&mut state, "node @parent -g tabbed=off").unwrap();
    assert_eq!(state.placements().len(), 2);
    assert!(run(&mut state, "node -g tabbed=on").is_err(), "one window");
}

/// Tabs of the first windows, joined in this order, and the ids of all.
fn tabs(count: usize, others: usize) -> (State, Vec<NodeId>) {
    let (mut state, ids) = state(1);
    let mut ids = ids;
    ids.extend((1..count + others).map(|_| state.add_window(Window::default())));
    for id in &ids[1..count] {
        let join = format!("node 0x{:X} --tab 0x{:X}", id.0, ids[0].0);
        assert!(run(&mut state, &join).is_ok());
    }
    state.focus(ids[0]);
    (state, ids)
}

#[test]
fn any_tab_can_leave() {
    for gone in 0..3 {
        let (mut state, ids) = tabs(3, 1);
        run(&mut state, "node -p north").unwrap();
        state.remove_window(ids[gone]);
        assert_eq!(on_screen(&state).len(), 2, "{gone}");
        assert_eq!(
            state.colored().len(),
            3,
            "{gone}: two parts and the preselection"
        );
        let (mut state, ids) = tabs(3, 1);
        state.focus(ids[gone]);
        run(&mut state, "node --untab").unwrap();
        assert_eq!(on_screen(&state).len(), 3, "{gone}");
        assert_eq!(state.colored().len(), 2, "{gone}");
        // From any of them, all can.
        let (mut state, ids) = tabs(3, 1);
        state.focus(ids[gone]);
        run(&mut state, "node -g tabbed=off").unwrap();
        assert_eq!(on_screen(&state).len(), 4, "{gone}");
        assert!(run(&mut state, "node -g tabbed").is_err());
    }
}

#[test]
fn going_through_tabs() {
    let (mut state, ids) = tabs(4, 1);
    let next = |state: &mut State| {
        run(state, "node -f next.same_tabs.window").unwrap();
        state.focused().unwrap()
    };
    let all: Vec<_> = (0..4).map(|_| next(&mut state)).collect();
    assert_eq!(all, [ids[1], ids[2], ids[3], ids[0]]);
    // One that is hidden or floats is left out.
    run(&mut state, &format!("node 0x{:X} -g hidden=on", ids[1].0)).unwrap();
    run(&mut state, &format!("node 0x{:X} -t floating", ids[2].0)).unwrap();
    assert_eq!([next(&mut state), next(&mut state)], [ids[3], ids[0]]);
    // A split between them does not change what is on screen.
    let (mut state, ids) = tabs(4, 1);
    run(&mut state, "node -f @parent").unwrap();
    assert!(state.tree().group_of(state.focused().unwrap()).is_some());
    assert!(on_screen(&state).contains(&ids[0].0));
    // Even if that was not one of its windows, the most recent of them is.
    let (mut state, ids) = tabs(3, 1);
    for id in [ids[1], ids[0], ids[2]] {
        state.focus(id);
    }
    let split = state.tree().get(ids[0]).unwrap().parent.unwrap();
    assert!(state.tree().contains(split, ids[1]) && !state.tree().contains(split, ids[2]));
    state.focus(split);
    assert!(on_screen(&state).contains(&ids[0].0));
}

#[test]
fn covered_tabs_are_not_found() {
    // The one in the back is first in the tree, so it would win every tie.
    let (mut state, ids) = tabs(2, 1);
    state.focus(ids[1]);
    state.focus(ids[2]);
    let id = |id: NodeId| format!("0x{:08X}\n", id.0);
    let find =
        |state: &mut State, what: &str| run(state, &format!("query -N -n {what}.window")).unwrap();
    assert_eq!(find(&mut state, "west"), id(ids[1]));
    // Even if the history has another one.
    run(&mut state, "wm -h off").unwrap();
    state.focus(ids[0]);
    state.focus(ids[2]);
    assert_eq!(find(&mut state, "west"), id(ids[0]));
    state.focus(ids[1]);
    run(&mut state, "node @/ -r 0.9").unwrap();
    assert_eq!(find(&mut state, "biggest"), id(ids[1]));
    run(&mut state, "node @/ -r 0.1").unwrap();
    assert_eq!(find(&mut state, "smallest"), id(ids[1]));
}

#[test]
fn tabs_that_change_places() {
    // Two groups on two desktops. One goes to a place among the tabs of the other.
    let start = || {
        let (mut state, ids) = tabs(2, 1);
        run(&mut state, "monitor -d I II").unwrap();
        run(&mut state, &format!("node 0x{:X} -d II", ids[2].0)).unwrap();
        run(&mut state, "desktop -f II").unwrap();
        let more = [0, 1].map(|_| state.add_window(Window::default()));
        run(&mut state, "node --tab west").unwrap();
        (state, ids, more)
    };
    let (mut state, ids, more) = start();
    let group = state.tree().group_of(more[1]).unwrap();
    run(&mut state, &format!("node 0x{:X} -p west", group.0)).unwrap();
    let swap = format!("node 0x{:X} -s 0x{:X} --follow", group.0, ids[1].0);
    run(&mut state, &swap).unwrap();
    let groups = run(&mut state, "query -N -n .tabbed").unwrap();
    assert_eq!(groups.lines().count(), 1);
    assert!(run(&mut state, "query -N -n .!automatic").is_err());
    assert!(State::from_json(&state.to_json().unwrap()).is_some());
    let focus = state.focused().unwrap();
    assert!(on_screen(&state).contains(&focus.0) || state.tree().window(focus).is_none());

    // A window with the focus changes places with a covered one elsewhere.
    let (mut state, ids, more) = start();
    let swap = format!("node 0x{:X} -s 0x{:X}", more[1].0, ids[1].0);
    run(&mut state, &swap).unwrap();
    for desktop in ["I", "II"] {
        run(&mut state, &format!("desktop -f {desktop}")).unwrap();
        let focus = state.focused().unwrap();
        assert!(on_screen(&state).contains(&focus.0), "{desktop}");
    }
    // One that is sticky stays on screen.
    let (mut state, ids, _) = start();
    run(&mut state, "node -g sticky").unwrap();
    let join = format!("node --tab 0x{:X}", ids[0].0);
    assert!(run(&mut state, &join).is_err());
    run(&mut state, "node -g sticky").unwrap();
    run(&mut state, &join).unwrap();
    assert!(state.tree().group_of(ids[0]).is_some());
}

#[test]
fn a_preselection_is_for_all_tabs() {
    let (mut state, ids) = tabs(2, 2);
    let count = |state: &mut State| {
        let found = run(state, "query -N -n .!automatic").unwrap_or_default();
        found.lines().count()
    };
    run(&mut state, "node -p north").unwrap();
    run(&mut state, &format!("node 0x{:X} --tab focused", ids[2].0)).unwrap();
    assert_eq!(count(&mut state), 1, "joining keeps it");
    run(&mut state, "node -p ~north").unwrap();
    assert_eq!(count(&mut state), 0);
    run(&mut state, "node -o 0.3").unwrap();
    run(&mut state, "node -p cancel").unwrap();
    assert_eq!(count(&mut state), 0);
}

#[test]
fn nothing_reaches_between_tabs() {
    let (mut state, ids) = tabs(3, 1);
    let group = state.tree().group_of(ids[0]).unwrap();
    let inside: Vec<_> = state.tree().below(group)[1..].to_vec();
    let inner = inside.iter().find(|id| state.tree().ratio(**id).is_some());
    let inner = *inner.unwrap();
    run(
        &mut state,
        &format!("node 0x{:X} -r 0.3 -y vertical", inner.0),
    )
    .unwrap();
    let before = (state.tree().ratio(inner), state.tree().leaves_below(group));
    for command in [
        "@/ -E",
        "@/ -B",
        "@/ -F vertical",
        "@/ -R 180",
        "-z right 90 0",
        "-z left 50 0",
    ] {
        // Only one of the sides can move.
        let _ = run(&mut state, &format!("node {command}"));
        let now = (state.tree().ratio(inner), state.tree().leaves_below(group));
        assert_eq!(now, before, "{command}");
    }
    let set = format!("node 0x{:X} -g tabbed", inner.0);
    run(&mut state, &set).unwrap();
    assert!(state.tree().group_of(ids[0]).is_none(), "it ended for all");

    // Saved states with tabs in tabs, or a preselection there, are damaged.
    let (state, _) = tabs(3, 0);
    let saved: serde_json::Value = serde_json::from_str(&state.to_json().unwrap()).unwrap();
    assert!(State::from_json(&saved.to_string()).is_some());
    let nodes = saved["tree"]["nodes"].as_object().unwrap();
    for (id, _) in nodes.iter().filter(|(_, node)| !node["parent"].is_null()) {
        let mut bad = saved.clone();
        bad["tree"]["nodes"][id]["flags"]["tabbed"] = true.into();
        assert!(State::from_json(&bad.to_string()).is_none(), "{id}");
        let mut bad = saved.clone();
        let presel = serde_json::json!({"dir": "west", "ratio": 0.5});
        bad["tree"]["nodes"][id]["presel"] = presel;
        assert!(State::from_json(&bad.to_string()).is_none(), "{id}");
    }
}

#[test]
fn lone_tabs_are_not_too_wide() {
    let (mut state, ids) = tabs(2, 0);
    run(&mut state, "config lone_window_max_width 400").unwrap();
    let place = state.placement(ids[0]).content;
    assert_eq!((place.x, place.width), (401, 398));
    let strip = state.colored();
    let (first, last) = (strip[0].0, strip[1].0);
    assert_eq!((first.x, last.x + last.width), (400, 800));
}

#[test]
fn tabs_need_room_for_their_strip() {
    let (mut state, _) = tabs(2, 1);
    run(&mut state, "config tab_height 100").unwrap();
    run(&mut state, "node @/ -y horizontal").unwrap();
    run(&mut state, "node @/ -r 0.05").unwrap();
    let group = run(&mut state, "query -T -n any.tabbed").unwrap();
    let group: serde_json::Value = serde_json::from_str(&group).unwrap();
    assert_eq!(group["rectangle"]["height"], 132);
}

#[test]
fn a_tab_with_the_focus_is_on_screen() {
    // On two monitors, the one with the focus changes places with a covered tab.
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    let ids = [0, 1].map(|_| state.add_window(Window::default()));
    run(&mut state, "node --tab west").unwrap();
    run(&mut state, "monitor -f right").unwrap();
    let other = state.add_window(Window::default());
    run(&mut state, &format!("node -s 0x{:X}", ids[0].0)).unwrap();
    let left = &state.desktops()[0];
    assert_eq!(left.focus, Some(ids[1]));
    assert_eq!(on_screen(&state), [ids[0].0, ids[1].0]);
    assert!(state.tree().group_of(other).is_some());

    // The same before they become tabs. The one that came is above the others.
    let mut state = State::default();
    state.set_screens(&[screen("left", 0), screen("right", 1000)]);
    let ids = [0, 1].map(|_| state.add_window(Window::default()));
    run(&mut state, "monitor -f right").unwrap();
    state.add_window(Window::default());
    run(&mut state, &format!("node -s 0x{:X}", ids[0].0)).unwrap();
    run(&mut state, "node @next:/ -g tabbed").unwrap();
    assert_eq!(state.desktops()[0].focus, Some(ids[1]));
    assert_eq!(on_screen(&state), [ids[0].0, ids[1].0]);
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
fn tabs_have_one_emphasis() {
    let (mut state, ids) = state(4);
    for command in [
        "node @/ -y vertical",
        "node @parent -y vertical",
        "node @parent#@parent -y vertical",
        "node west --tab focused",
        "node @/ -B",
    ] {
        run(&mut state, command).unwrap();
    }
    let width = |state: &State, id: NodeId| state.tree().get(id).unwrap().rect.width;
    let widths = |state: &State| [ids[0], ids[3]].map(|id| (width(state, id) * 100 + 497) / 994);
    assert_eq!(widths(&state), [33, 33]);
    // It is for all of them, whichever has the focus.
    for command in ["node --emphasis 2", "node next.same_tabs --emphasis 2"] {
        run(&mut state, command).unwrap();
        assert_eq!(widths(&state), [25, 50], "{command}");
        run(&mut state, "node @/ -B").unwrap();
    }
}

#[test]
fn a_state_from_an_older_version_is_fine() {
    let (state, ids) = state(2);
    let saved = state.to_json().unwrap();
    let old = saved.replace(",\"tabbed\":false", "");
    let old = old.replace("\"presel\"", "\"emphasis\":2.0,\"presel\"");
    assert!(old.contains("emphasis") && !old.contains("tabbed"));
    let loaded = State::from_json(&old).unwrap();
    assert_eq!(loaded.tree().leaves(loaded.shown()), ids);
    assert_eq!(loaded.to_json().unwrap(), saved);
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

#[test]
fn layers_are_above_each_other() {
    let (mut state, ids) = state(3);
    let order = |state: &State| {
        let at = |id: &NodeId| ids.iter().position(|other| other == id).unwrap();
        state
            .placements()
            .iter()
            .map(|p| at(&p.node))
            .collect::<Vec<_>>()
    };
    run(&mut state, "node -t floating").unwrap();
    assert_eq!(order(&state), [0, 1, 2]);
    let first = format!("node 0x{:X}", ids[0].0);
    run(&mut state, &format!("{first} -l above")).unwrap();
    assert_eq!(order(&state), [1, 2, 0]);
    assert!(run(&mut state, &format!("{first} -l above")).is_err());
    assert!(
        run(&mut state, "node @/ -l below").is_err(),
        "a split has none"
    );
    // A fullscreen window does not have to end for one that is above it anyway.
    run(&mut state, "node -t fullscreen").unwrap();
    run(&mut state, &format!("{first} -f")).unwrap();
    assert_eq!(state.placement(ids[2]).mode, Mode::Fullscreen);
    run(&mut state, &format!("{first} -l normal")).unwrap();
    assert_eq!(state.placement(ids[2]).mode, Mode::Floating);
    let tree = run(&mut state, "query -T -n").unwrap();
    for part in ["\"layer\":\"normal\"", "\"lastLayer\":\"above\""] {
        assert!(tree.contains(part), "{tree}");
    }
}

#[test]
fn tabs_are_in_one_layer() {
    let (mut state, ids) = state(2);
    run(&mut state, "node west -l above").unwrap();
    run(&mut state, "node --tab west").unwrap();
    // Otherwise the first would always be the one on screen.
    let shown = |state: &State| {
        state
            .placements()
            .iter()
            .map(|p| p.node)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&state), [ids[1]]);
    // Not even when another window has the focus.
    let other = state.add_window(Window::default());
    let tab = format!("node 0x{:X}", ids[1].0);
    for layer in ["above", "normal"] {
        run(&mut state, &format!("{tab} -l {layer}")).unwrap();
        assert!(!shown(&state).contains(&ids[0]), "{layer}");
    }
    state.remove_window(other);
    run(&mut state, "node -f next.same_tabs.window").unwrap();
    assert_eq!(shown(&state), [ids[0]]);
    run(&mut state, "node @parent -g tabbed=off").unwrap();
    assert_eq!(shown(&state), [ids[1], ids[0]]);
}

#[test]
fn rules_choose_a_layer_and_no_border() {
    let (mut state, ids) = state(1);
    run(&mut state, "node -l above").unwrap();
    run(&mut state, "rule -a a layer=below border=off").unwrap();
    let mut open = |app_id: &str, floating| {
        let window = Window {
            app_id: app_id.into(),
            ..Window::default()
        };
        let wishes = Wishes {
            floating,
            ..Wishes::default()
        };
        let id = state.open_window(window, wishes);
        let shape = state.tree().get(id).unwrap().shape;
        state.focus(ids[0]);
        (shape.layer, state.placement(id).border)
    };
    assert_eq!(open("a", true), (Layer::Below, 0));
    // A dialog is not below the window that it belongs to.
    assert_eq!(open("b", true), (Layer::Above, 1));
    assert_eq!(open("b", false), (Layer::Normal, 1));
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

#[test]
fn placements_tell_what_covers_what() {
    let mut state = State::default();
    state.set_area(Rect::new(0, 0, 1000, 600));
    assert_eq!(run(&mut state, "query --placements").unwrap(), "[]\n");
    let mut open = |name: &str| {
        state.add_window(Window {
            app_id: name.into(),
            identifier: format!("id-{name}"),
            ..Window::default()
        })
    };
    let ids = ["tiled", "above", "hidden", "tab", "new"].map(&mut open);
    let names = |state: &mut State| {
        let placed = run(state, "query --placements").unwrap();
        let placed: Vec<serde_json::Value> = serde_json::from_str(&placed).unwrap();
        let names = placed.iter().map(|p| p["className"].as_str().unwrap());
        (names.collect::<Vec<_>>().join(" "), placed)
    };
    run(&mut state, &format!("node {} -g hidden", ids[2].0)).unwrap();
    // This one has not chosen its size yet.
    run(&mut state, &format!("node {} -t floating", ids[4].0)).unwrap();
    run(&mut state, &format!("node {} -t floating", ids[1].0)).unwrap();
    state.set_size(ids[1], 300, 200);
    run(&mut state, "config border_width 2").unwrap();
    let (order, placed) = names(&mut state);
    assert_eq!(order, "tiled tab above");
    let above = placed.last().unwrap();
    let expected = serde_json::json!({
        "id": ids[1].0,
        "identifier": "id-above",
        "className": "above",
        "rectangle": state.placement(ids[1]).content,
        "borderWidth": 2,
    });
    assert_eq!(*above, expected);
    assert_eq!(above["rectangle"]["width"], 300);
    // Fullscreen covers all but a window in a higher layer, and has no border.
    run(&mut state, &format!("node {} -l above", ids[1].0)).unwrap();
    run(&mut state, &format!("node {} -t fullscreen", ids[0].0)).unwrap();
    let (order, placed) = names(&mut state);
    assert!(order.ends_with("tiled above"), "{order}");
    let whole = serde_json::json!({ "x": 0, "y": 0, "width": 1000, "height": 600 });
    let fullscreen = &placed[placed.len() - 2];
    assert_eq!(fullscreen["rectangle"], whole);
    assert_eq!(fullscreen["borderWidth"], 0);
    run(&mut state, &format!("node {} -t tiled", ids[0].0)).unwrap();
    // Only one tab is on screen, and nothing of another desktop.
    run(&mut state, &format!("node {} -f", ids[0].0)).unwrap();
    run(&mut state, "node @/ -g tabbed=on").unwrap();
    assert_eq!(names(&mut state).0, "tiled above");
    run(&mut state, "monitor -a other").unwrap();
    run(&mut state, "desktop -f other").unwrap();
    assert_eq!(names(&mut state).0, "");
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
