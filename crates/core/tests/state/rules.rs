//! Rules and scratchpads.

use zbspwm_core::{Layer, Mode, Rect, State, Window, Wishes};

use crate::{open, run, state};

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
fn tells_which_rules_a_window_gets() {
    let (mut state, _) = state(0);
    for rule in [
        "rule -a other state=floating",
        "rule -a app desktop=^1",
        "rule -a app -o locked=on",
        "rule -a app hidden=on",
    ] {
        run(&mut state, rule).unwrap();
    }
    let window = Window {
        app_id: "app".into(),
        ..Window::default()
    };
    // The one that goes away afterwards is the last.
    let rules = state.rules_for(&window);
    let rules: Vec<_> = rules.map(|(at, rule)| (at, rule.effect())).collect();
    assert_eq!(rules, [(1, "desktop=^1"), (2, "locked=on")]);
}
