//! Cases that cannot be recorded from bspwm.

use zbspwm_core::{Color, Command, Effect, NodeId, Rect, State, Window};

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
    let root = state.tree().root().unwrap();
    state.remove_window(root);
    state.remove_window(NodeId(999));
    state.focus(NodeId(999));
    assert_eq!(state.to_json().unwrap(), before);

    let mut tree = state.tree().clone();
    assert!(!tree.swap(root, ids[0]));
    assert!(!tree.swap(ids[0], root));
    assert!(!tree.swap(ids[0], NodeId(999)));
    assert!(!tree.swap(ids[0], ids[0]));
    assert_eq!(tree.leaves(), ids);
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
        "node -g sticky",
        "node -g marked=maybe",
        "node -C up",
        "node -c -f west",
        "node --follow",
        "node -f west --follow",
        "wm -h maybe",
        "query",
        "query -N -T",
        "query -T",
        "query -T -n .window",
        "query -N -n .nonsense",
        "config -d last window_gap",
        "config -d focused border_width",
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
        ("\"root\":3", "\"root\":9"),
        ("\"root\":3", "\"root\":1"),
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

    assert!(State::from_json(&self::state(600).0.to_json().unwrap()).is_some());

    // The same single window as node 1, which is fine, and as node 0.
    let mut state = State::default();
    state.add_window(Window::default());
    let good = state.to_json().unwrap();
    let zero = good
        .replace("\"root\":1", "\"root\":0")
        .replace("{\"1\":", "{\"0\":");
    assert_eq!(zero.matches(":0,").count(), good.matches(":0,").count() + 1);
    assert!(zero.contains("{\"0\":"), "{zero}");
    assert!(State::from_json(&zero).is_none());
}

#[test]
fn loads_the_state_of_an_older_zbspwm() {
    let (state, ids) = state(2);
    let mut old: serde_json::Value = serde_json::from_str(&state.to_json().unwrap()).unwrap();
    for name in ["focus", "history_paused", "needle"] {
        old.as_object_mut().unwrap().remove(name).unwrap();
    }
    old["config"].as_object_mut().unwrap().remove("window_gap");
    for node in old["tree"]["nodes"].as_object_mut().unwrap().values_mut() {
        node.as_object_mut().unwrap().remove("flags").unwrap();
        node.as_object_mut().unwrap().remove("presel").unwrap();
    }
    let loaded = State::from_json(&old.to_string()).unwrap();
    assert_eq!(loaded.to_json().unwrap(), state.to_json().unwrap());
    assert_eq!(loaded.focused(), Some(ids[1]));
}

#[test]
fn repairs_a_stale_focus_history() {
    let (state, ids) = state(2);
    let text = state.to_json().unwrap();
    let stale = text.replace("\"history\":[1,2]", "\"history\":[2,3,77]");
    assert_ne!(stale, text);
    assert_eq!(State::from_json(&stale).unwrap().focused(), Some(ids[1]));
    // Then the most recent one counts, or any if there is none.
    let lost = text.replace("\"focus\":2", "\"focus\":77");
    assert_ne!(lost, text);
    assert_eq!(State::from_json(&lost).unwrap().focused(), Some(ids[1]));
    let empty = lost.replace("\"history\":[1,2]", "\"history\":[]");
    assert_ne!(empty, lost);
    assert_eq!(State::from_json(&empty).unwrap().focused(), Some(ids[0]));
    // A walk through the history cannot be at a node that is not in it.
    let astray = text
        .replace("\"history\":[1,2]", "\"history\":[2]")
        .replace("\"needle\":null", "\"needle\":1");
    assert!(astray.contains("\"needle\":1"));
    let loaded = State::from_json(&astray).unwrap().to_json().unwrap();
    assert!(loaded.contains("\"needle\":null"), "{loaded}");
}
