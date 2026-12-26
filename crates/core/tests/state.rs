//! Cases that cannot be recorded from bspwm.

use zwm_core::{Color, Command, Effect, NodeId, Rect, State, Window};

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
fn ignores_nodes_that_are_not_windows() {
    let (mut state, ids) = state(2);
    let before = state.to_json().unwrap();
    let root = state.tree().root().unwrap();
    for id in [root, NodeId(999)] {
        state.remove_window(id);
        state.focus(id);
    }
    assert_eq!(state.to_json().unwrap(), before);

    let mut tree = state.tree().clone();
    assert!(!tree.swap(root, ids[0]));
    assert!(!tree.swap(ids[0], root));
    assert!(!tree.swap(ids[0], NodeId(999)));
    assert!(!tree.swap(ids[0], ids[0]));
    assert_eq!(tree.leaves(), ids);
    let added = tree.insert(Window::default(), Some(NodeId(999)), 0.5);
    assert_eq!(tree.leaves(), [ids[0], ids[1], added]);
}

#[test]
fn commands_without_windows_fail_quietly() {
    let (mut state, _) = state(0);
    for command in ["node -f west", "node -s east", "node -c", "query -N"] {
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
        (vec!["node", "-c"], Effect::Close(ids[0])),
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
fn rejects_damaged_saved_state() {
    let (state, _) = state(2);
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
        ("\"border_width\":1", "\"border_width\":2147483647"),
        ("\"split_ratio\":0.5", "\"split_ratio\":0.0"),
    ] {
        assert!(good.contains(from), "{from} not in {good}");
        assert!(State::from_json(&good.replace(from, to)).is_none(), "{to}");
    }
    assert!(State::from_json(&good[..good.len() / 2]).is_none());

    assert!(State::from_json(&self::state(500).0.to_json().unwrap()).is_some());
    assert!(State::from_json(&self::state(600).0.to_json().unwrap()).is_none());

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
fn repairs_a_stale_focus_history() {
    let (state, ids) = state(2);
    let text = state.to_json().unwrap();
    let stale = text.replace("\"history\":[1,2]", "\"history\":[2,3,77]");
    assert_ne!(stale, text);
    assert_eq!(State::from_json(&stale).unwrap().focused(), Some(ids[1]));
    let empty = text.replace("\"history\":[1,2]", "\"history\":[]");
    assert_eq!(State::from_json(&empty).unwrap().focused(), Some(ids[0]));
}
