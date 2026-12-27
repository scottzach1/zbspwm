//! What the mouse does.

use zbspwm_core::{Direction, Drag, PointerAction, Rect, State, Window};

use crate::{run, state};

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
