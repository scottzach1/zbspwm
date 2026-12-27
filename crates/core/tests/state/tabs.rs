//! Tabs.

use zbspwm_core::{Colored, NodeId, Rect, State, Window};

use crate::{run, screen, state};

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

fn whole_below(rect: Rect, strip: i32) -> Rect {
    Rect::new(rect.x, rect.y + strip, rect.width, rect.height - strip)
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
            Colored {
                rect: Rect::new(106, 56, 244, 6),
                color: config.normal_border_color,
                tab: Some(a),
            },
            Colored {
                rect: Rect::new(351, 56, 246, 6),
                color: config.focused_border_color,
                tab: Some(c),
            },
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
    assert_eq!(strip[0].color, state.config().active_border_color);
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
    let (first, last) = (strip[0].rect, strip[1].rect);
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
fn steps_go_around_the_tabs_on_screen() {
    let (mut state, ids) = state(4);
    let [a, b, c, d] = [ids[0], ids[1], ids[2], ids[3]];
    assert_eq!(state.tab_after(a, 1), None);
    for tab in [b, c] {
        let command = format!("node {} --tab {}", tab.0, a.0);
        run(&mut state, &command).unwrap();
    }
    state.focus(b);
    // From the one on screen, whichever is asked about.
    for (steps, tab) in [(1, c), (-1, a), (2, a), (3, b), (-4, a), (0, b)] {
        assert_eq!(state.tab_after(a, steps), Some(tab), "{steps}");
    }
    assert!(state.tab_after(a, i32::MIN).is_some());
    // One without a place in the layout has no tab.
    run(&mut state, &format!("node {} -t floating", c.0)).unwrap();
    assert_eq!(state.tab_after(b, 1), Some(a));
    assert_eq!(state.tab_after(d, 1), None);
}
