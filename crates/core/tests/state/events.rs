//! Events.

use zbspwm_core::{Command, Event, NodeId, PointerAction, State, Window};

use crate::{run, screen};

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
