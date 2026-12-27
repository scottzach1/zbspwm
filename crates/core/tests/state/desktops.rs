//! Desktops, and the windows that follow them.

use zbspwm_core::{Command, Effect, State, Topics};

use crate::{names, run, state};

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
