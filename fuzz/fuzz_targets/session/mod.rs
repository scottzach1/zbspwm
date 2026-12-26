//! Runs a script, one line at a time, as the daemon would.

#[path = "../../../crates/core/tests/check/mod.rs"]
mod check;

use zbspwm_core::{Command, Effect, NodeId, PointerAction, Rect, Screen, State, Window};

/// As many as fit on a screen, so that a run stays quick.
const WINDOWS: usize = 16;

/// A state, and how many windows it has to have.
pub struct Session {
    pub state: State,
    windows: usize,
    listener: check::Listener,
}

impl Session {
    pub fn start() -> Self {
        let mut session = Self::resume(State::default());
        (0..3).for_each(|_| session.report("open"));
        session
    }

    /// Goes on with a state, which may have been loaded.
    pub fn resume(mut state: State) -> Self {
        state.set_area(Rect::new(0, 0, 1280, 720));
        let windows = state.tree().windows().count();
        state.watch();
        let listener = check::Listener::new(&state);
        let mut session = Self {
            state,
            windows,
            listener,
        };
        session.check("the beginning");
        session
    }

    pub fn run(&mut self, script: &str) {
        for line in script.lines().take(64) {
            if let Some(event) = line.strip_prefix("! ") {
                self.report(event);
            } else {
                self.command(line);
            }
            self.check(line);
        }
    }

    fn command(&mut self, line: &str) {
        // Stand-ins, since an argument can have spaces and line breaks.
        let words = line.split(' ').map(|word| word.replace('\0', " "));
        let words: Vec<_> = words.map(|word| word.replace('\r', "\n")).collect();
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        let Ok(command) = Command::parse(&words) else {
            return;
        };
        let outcome = self.state.apply(command).unwrap_or_default();
        if let Some(Effect::Close(ids) | Effect::Kill(ids)) = outcome.effect {
            ids.into_iter().for_each(|id| self.close(id));
        }
    }

    fn close(&mut self, id: NodeId) {
        self.state.remove_window(id);
        self.windows -= 1;
    }

    /// What the compositor tells about windows, the screen and the mouse, such as
    /// `! size 2 640 480` for the third window.
    fn report(&mut self, event: &str) {
        let (what, rest) = event.split_once(' ').unwrap_or((event, ""));
        if what == "open" {
            if self.windows < WINDOWS {
                self.state.add_window(Window {
                    app_id: rest.into(),
                    title: rest.into(),
                    ..Window::default()
                });
                self.windows += 1;
            }
            return;
        }
        let mut numbers = rest.split(' ').map(|word| word.parse::<i16>());
        let mut number = || i32::from(numbers.next().and_then(Result::ok).unwrap_or_default());
        let (first, x, y) = (number(), number(), number());
        if what == "area" {
            let area = Rect::new(first, x, y.max(1), number().max(1));
            self.state.set_area(area);
            return;
        }
        if what == "screens" {
            // One bit for each. Bars leave little.
            let names = ["one", "two", "three"].into_iter().enumerate();
            let screens = names
                .filter(|(at, _)| first >> at & 1 == 1)
                .map(|(at, name)| {
                    let left = i32::try_from(at).unwrap_or_default() * 1300;
                    let area = Rect::new(left, 0, 1000 + x.max(0) % 300, 720);
                    let free_area = Rect::new(left, y.clamp(0, 700), area.width, 20);
                    Screen {
                        name: name.into(),
                        area,
                        free_area,
                    }
                });
            self.state.set_screens(&screens.collect::<Vec<_>>());
            return;
        }
        let index = usize::try_from(first).unwrap_or_default();
        let Some((id, _)) = self.state.tree().windows().nth(index) else {
            return;
        };
        match what {
            "close" => self.close(id),
            "size" => self.state.set_size(id, x.max(1), y.max(1)),
            "full" => self.state.set_fullscreen(id, x == 1),
            "click" => _ = self.state.focus(id),
            "point" => self.state.focus_with_pointer(id),
            "move" | "side" | "corner" => {
                let action = match what {
                    "move" => PointerAction::Move,
                    "side" => PointerAction::ResizeSide,
                    _ => PointerAction::ResizeCorner,
                };
                let (dx, dy) = (number(), number());
                if let Some(drag) = self.state.start_drag(id, action, (x, y)) {
                    self.state.drag(id, drag, (dx, dy), (x + dx, y + dy));
                }
            }
            _ => {}
        }
    }

    pub fn check(&mut self, at: &str) {
        check::check(&self.state, self.windows, at);
        self.listener.hear(&mut self.state, at);
        self.state.report();
    }
}
