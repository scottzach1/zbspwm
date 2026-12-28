//! Connects the core to river: its events go in, and the layout comes out.

mod draw;
mod events;
mod seat;
mod slide;
mod strip;
mod watch;
mod window;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use wayland_client::QueueHandle;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;
use zbspwm_core::{
    Colored, Command, DesktopId, Effect, Event, MonitorId, NodeId, Placement, Rect, Screen, State,
};
use zbspwm_hotkeys::{Hotkeys, Key};

use crate::log;
use crate::motion::Glide;
use crate::paint::Painter;
use crate::protocol::layer_shell::river_layer_shell_output_v1::RiverLayerShellOutputV1;
use crate::protocol::layer_shell::river_layer_shell_v1::RiverLayerShellV1;
use crate::protocol::window_management::river_output_v1::RiverOutputV1;
use crate::protocol::window_management::river_window_manager_v1::RiverWindowManagerV1;
use crate::protocol::xkb_bindings::river_xkb_bindings_v1::RiverXkbBindingsV1;
use crate::saved;
use crate::socket::Answer;

use seat::{REPEAT_INTERVAL, Seat};
use slide::Slide;
use strip::Mouse;
use watch::Sequence;
use window::ManagedWindow;

/// How many events can wait until those who listen get them.
const MAX_EVENTS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// River has not yet said whether it accepts zbspwm, or where windows can go.
    Waiting,
    Refused,
    Running,
    /// Told to quit or restart, which river has not confirmed yet.
    Stopping,
    Finished,
}

struct Output {
    proxy: RiverOutputV1,
    /// Its bars, menus and wallpaper, if river supports them.
    layers: Option<RiverLayerShellOutputV1>,
    area: Rect,
    /// What bars leave of it. River tells it shortly after the output.
    free_area: Option<Rect>,
    /// The global with its name.
    global: Option<u32>,
    removed: bool,
}

/// What Wayland itself says about an output.
struct Global {
    proxy: WlOutput,
    /// Such as `HDMI-A-1`. It arrives after the output too.
    name: Option<String>,
    /// In thousandths of a hertz, or 0 if it has none.
    refresh: i32,
}

/// What a monitor shows, and where that is.
type View = (MonitorId, DesktopId, Rect);

pub struct River {
    queue: QueueHandle<Self>,
    manager: Option<RiverWindowManagerV1>,
    bindings: Option<RiverXkbBindingsV1>,
    layer_shell: Option<RiverLayerShellV1>,
    status: Status,
    quitting: bool,
    /// Also true while it is not certain that the session is unlocked.
    locked: bool,
    /// Whether `locked` comes from river.
    lock_reported: bool,
    state: State,
    windows: Vec<ManagedWindow>,
    outputs: Vec<Output>,
    globals: BTreeMap<u32, Global>,
    /// Where bars and menus open if they do not choose.
    default_output: Option<RiverOutputV1>,
    seats: Vec<Seat>,
    /// Those of Wayland itself, by their global. They only serve the strips above tabs.
    mice: BTreeMap<u32, Mouse>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    hotkeys: Hotkeys,
    /// When to give up on a chain of hotkeys.
    chain_ends: Option<Instant>,
    /// The key that is held, and when to run its hotkey again.
    repeats: Option<(Key, Instant)>,
    /// What the last manage sequence decided. Render sequences use this, because
    /// a command may have changed the state since, while windows have not.
    shown: Vec<Placement>,
    /// The coloured places that belong to it.
    colored: Vec<Colored>,
    colored_glides: Vec<Glide>,
    /// Windows only move smoothly on their own while this stays the same.
    view: Vec<View>,
    /// The monitors that are on the way from one desktop to another.
    slides: BTreeMap<MonitorId, Slide>,
    /// The shown windows that slide with their desktop, on which monitor.
    sliding: BTreeMap<NodeId, MonitorId>,
    /// When to draw moving windows again.
    next_frame: Option<Instant>,
    /// River was asked for a sequence to draw them in.
    frame_is_due: bool,
    painter: Painter,
    /// The windows as river stacks them, from the bottom to the top. The coloured
    /// places are where there is none.
    stacked: Vec<Option<NodeId>>,
    /// Until river starts to render what it changed.
    sequence: Option<Sequence>,
    /// What windows were told in it, or in the first one that river gave up on, since it
    /// goes on waiting for the same answer.
    told: BTreeMap<NodeId, Vec<&'static str>>,
    /// River gave up on a window in the last one.
    was_late: bool,
    /// How often it did that without any window that may be the reason.
    late_alone: u32,
    /// The state may have changed since `take_unsaved`.
    unsaved: bool,
    /// A state that the next zbspwm should start with, instead of this one.
    loaded: Option<String>,
    /// The state is from an earlier zbspwm, whose windows are not matched yet.
    restored: bool,
    /// Windows to close in the next manage sequence.
    closing: Vec<NodeId>,
    /// Those that nobody has taken yet.
    events: Vec<Event>,
    socket: PathBuf,
}

impl River {
    /// River is not documented to tell a new window manager about a lock from before
    /// it connected, so `maybe_locked` keeps hotkeys off until it is certain.
    pub fn new(
        queue: QueueHandle<Self>,
        socket: PathBuf,
        saved: Option<State>,
        maybe_locked: bool,
        hotkeys: Hotkeys,
    ) -> Self {
        Self {
            queue,
            manager: None,
            bindings: None,
            layer_shell: None,
            status: Status::Waiting,
            quitting: false,
            locked: maybe_locked,
            lock_reported: false,
            restored: saved.is_some(),
            state: saved.unwrap_or_default(),
            unsaved: false,
            loaded: None,
            windows: Vec::new(),
            outputs: Vec::new(),
            globals: BTreeMap::new(),
            default_output: None,
            seats: Vec::new(),
            mice: BTreeMap::new(),
            cursor_shapes: None,
            hotkeys,
            chain_ends: None,
            repeats: None,
            shown: Vec::new(),
            colored: Vec::new(),
            colored_glides: Vec::new(),
            view: Vec::new(),
            slides: BTreeMap::new(),
            sliding: BTreeMap::new(),
            next_frame: None,
            frame_is_due: false,
            painter: Painter::default(),
            stacked: Vec::new(),
            sequence: None,
            told: BTreeMap::new(),
            was_late: false,
            late_alone: 0,
            closing: Vec::new(),
            events: Vec::new(),
            socket,
        }
    }

    pub fn is_supported(&self) -> bool {
        self.manager.is_some() && self.bindings.is_some()
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Notes that something was clicked that cannot be reached on the lock screen. The
    /// first sequence may still report a click from before a lock.
    fn prove_unlocked(&mut self) {
        if !self.lock_reported && self.status == Status::Running {
            self.locked = false;
        }
    }

    /// The state as JSON, if it may have changed since the last call. A drag and an
    /// animation bring many changes, which wait for its end.
    pub fn take_unsaved(&mut self) -> Option<Result<String, String>> {
        // It may be asked again before river lets go, and must not save the old one then.
        if let Some(loaded) = &self.loaded {
            return Some(Ok(loaded.clone()));
        }
        let is_dragging = self.seats.iter().any(|s| s.pointer.dragged.is_some());
        let is_busy = is_dragging || self.next_frame.is_some();
        // Nothing comes after a stop, so it cannot wait then.
        if self.status == Status::Running && is_busy {
            return None;
        }
        std::mem::take(&mut self.unsaved).then(|| self.state.to_json())
    }

    /// What has happened since the last call, if somebody listens.
    pub fn take_events(&mut self) -> Vec<Event> {
        self.gather_events();
        std::mem::take(&mut self.events)
    }

    pub fn stop_watching(&mut self) {
        self.state.stop_watching();
        self.events.clear();
    }

    /// The line for bars.
    pub fn report(&self) -> String {
        self.state.report()
    }

    /// Whether the user ended the session, so nothing should be restored.
    pub fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Runs a `zbspc` command.
    pub fn command(&mut self, args: &[&str]) -> Result<Answer, String> {
        // River ignores what comes after a stop, and so would the next zbspwm.
        if self.status != Status::Running {
            return Err("zbspwm is quitting or restarting.\n".into());
        }
        let command = Command::parse(args)?;
        let changes = command.changes_state();
        let result = self.state.apply(command);
        // Before another command can undo it.
        self.gather_events();
        if result.as_ref().is_ok_and(|outcome| outcome.chose_focus) {
            self.seats.iter_mut().for_each(|seat| seat.chosen = true);
        }
        let Some(manager) = &self.manager else {
            return result.map(|outcome| Answer::Text(outcome.reply));
        };
        // The actions before one that failed still count.
        if changes {
            self.unsaved = true;
            manager.manage_dirty();
        }
        let outcome = result?;
        match outcome.effect {
            Some(Effect::Close(nodes)) => self.closing.extend(nodes),
            Some(Effect::Kill(nodes)) => self.kill(&nodes)?,
            Some(Effect::Quit) => {
                self.quitting = true;
                self.status = Status::Stopping;
                manager.exit_session();
            }
            // The next zbspwm finds it as if it was saved.
            Some(Effect::Load(file)) => {
                let error = |error| format!("wm -l: Cannot load '{file}': {error}.\n");
                self.loaded = Some(saved::read(Path::new(&file)).map_err(error)?);
                manager.stop();
                self.status = Status::Stopping;
            }
            Some(Effect::Log(detailed)) => log::set_detailed(detailed),
            // River only accepts the next zbspwm once it has let go of this one.
            Some(Effect::Restart) => {
                manager.stop();
                self.status = Status::Stopping;
            }
            Some(Effect::Subscribe { topics, count }) => {
                let missed = self.events.len();
                return Ok(Answer::Events(topics, count, missed));
            }
            None => {}
        }
        Ok(Answer::Text(outcome.reply))
    }

    fn gather_events(&mut self) {
        let new = self.state.take_events();
        self.events.extend(new);
        // Whoever listens cannot keep up with so many anyway.
        self.events.truncate(MAX_EVENTS);
    }

    /// Ends the programs of windows, which may have others too. Those that it can
    /// end do so even if there is an error about another.
    fn kill(&self, nodes: &[NodeId]) -> Result<(), String> {
        let is_chosen = |w: &&ManagedWindow| w.node.is_some_and(|node| nodes.contains(&node));
        let chosen = self.windows.iter().filter(is_chosen);
        // Before any of them ends, because windows can share a program.
        let programs: Vec<_> = chosen
            .map(|window| {
                let process = match &window.process {
                    Some(process) if process.has_ended() => {
                        Err("the program that opened it has already ended".into())
                    }
                    Some(process) => Ok(process),
                    None => Err("its process is not known".into()),
                };
                (&window.info.app_id, process)
            })
            .collect();
        let mut result = Ok(());
        for (name, process) in programs {
            let killed = process.and_then(|process| process.kill().map_err(|e| e.to_string()));
            let explain = |error| format!("node -k: Cannot end {name:?}: {error}.\n");
            result = result.and(killed.map_err(explain));
        }
        result
    }

    fn name_of(&self, output: &Output) -> Option<&str> {
        self.globals.get(&output.global?)?.name.as_deref()
    }

    /// Whether something about an output is not known yet. Windows stay as they are,
    /// which avoids a second layout after each restart.
    fn is_waiting(&self) -> bool {
        self.outputs.iter().any(|output| {
            let has_area = output.layers.is_none() || output.free_area.is_some();
            !has_area || self.name_of(output).is_none()
        })
    }

    fn manage(&mut self) {
        let Some(manager) = self.manager.clone() else {
            return;
        };
        let started = Instant::now();
        if !self.was_late {
            self.told.clear();
        }
        self.update_outputs();
        // The first commands should already find the area.
        if self.status == Status::Waiting && !self.is_waiting() {
            self.status = Status::Running;
        }
        self.update_windows();
        self.update_seats();
        // Before the button is released, which can still move something.
        let mut dragged = self.seats.iter().filter_map(|s| s.pointer.dragged.as_ref());
        let is_dragging = dragged.any(|d| self.state.follows_pointer(d.node, d.drag));
        self.update_pointers();
        for node in std::mem::take(&mut self.closing) {
            if let Some(window) = self.windows.iter().find(|w| w.node == Some(node)) {
                window.proxy.close();
            }
        }
        if !self.is_waiting() {
            let shown = std::mem::replace(&mut self.shown, self.state.placements());
            let colored = std::mem::replace(&mut self.colored, self.state.colored());
            // In this order, since the first needs to know how windows were shown, and
            // the second which ones are moving.
            self.move_windows(is_dragging, (&shown, &colored));
            self.inform_windows();
        }
        self.update_focus();
        manager.manage_finish();
        let finished = Instant::now();
        self.sequence = Some(Sequence { started, finished });
        self.unsaved = true;
    }

    fn update_outputs(&mut self) {
        if self.outputs.iter().any(|output| output.removed) {
            // River ended their fullscreen, so tell them again.
            for window in &mut self.windows {
                window.mode = None;
            }
        }
        self.outputs.retain(|output| {
            if output.removed {
                if let Some(layers) = &output.layers {
                    layers.destroy();
                }
                output.proxy.destroy();
            }
            !output.removed
        });
        if self.is_waiting() {
            return;
        }
        let screens = self.outputs.iter().filter_map(|output| {
            Some(Screen {
                name: self.name_of(output)?.into(),
                area: output.area,
                free_area: output.free_area.unwrap_or(output.area),
            })
        });
        let screens: Vec<_> = screens.collect();
        self.state.set_screens(&screens);
    }

    /// When `check_time` has something to do.
    pub fn deadline(&self) -> Option<Instant> {
        let repeat = self.repeats.map(|(_, next)| next);
        let frame = self.next_frame.filter(|_| !self.frame_is_due);
        let others = self.chain_ends.into_iter().chain(repeat);
        others.chain(frame).min()
    }

    pub fn check_time(&mut self) {
        let now = Instant::now();
        if self.chain_ends.is_some_and(|end| end <= now) {
            self.abort_chain();
            if let Some(manager) = &self.manager {
                manager.manage_dirty();
            }
        }
        if self.next_frame.is_some_and(|next| next <= now)
            && !std::mem::replace(&mut self.frame_is_due, true)
            && let Some(manager) = &self.manager
        {
            manager.manage_dirty();
        }
        if let Some((key, _)) = self.repeats.take_if(|(_, next)| *next <= now)
            && self.status == Status::Running
            && self.key(key, false)
        {
            self.repeats = Some((key, now + REPEAT_INTERVAL));
        }
    }
}
