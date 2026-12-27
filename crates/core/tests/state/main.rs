//! Cases that cannot be recorded from bspwm.

mod commands;
mod config;
mod desktops;
mod events;
mod focus;
mod monitors;
mod pointer;
mod rules;
mod saved;
mod tabs;
mod windows;

use zbspwm_core::{Command, NodeId, Rect, Screen, State, Window, Wishes};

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

fn names(state: &mut State) -> String {
    let names = run(state, "query -D --names").unwrap_or_default();
    names.trim_end().replace('\n', " ")
}

fn open(state: &mut State, app_id: &str, title: &str) -> NodeId {
    let window = Window {
        app_id: app_id.into(),
        title: title.into(),
        ..Window::default()
    };
    state.open_window(window, Wishes::default())
}

fn screen(name: &str, left: i32) -> Screen {
    let area = Rect::new(left, 0, 1000, 600);
    Screen {
        name: name.into(),
        area,
        free_area: area,
    }
}
