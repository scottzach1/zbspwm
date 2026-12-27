//! Saved states, also damaged ones.

use zbspwm_core::{MAX_SAVED, MAX_WINDOWS, NodeId, State, Window};

use crate::{run, state};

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
