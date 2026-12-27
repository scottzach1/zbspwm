//! Windows that float, hide, fill the screen or are above others.

use zbspwm_core::{Mode, NodeId, Rect, State, Window};

use crate::{run, state};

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
fn a_sticky_window_stays_below_the_one_it_follows() {
    let (mut state, ids) = state(4);
    run(&mut state, "monitor -d a b").unwrap();
    run(&mut state, "node @/1 -g sticky").unwrap();
    run(&mut state, "node -d b --follow").unwrap();
    assert_eq!(state.stack(), ids);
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
