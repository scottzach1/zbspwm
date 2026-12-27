//! Connects the core to river: its events go in, and the layout comes out.

use std::collections::{BTreeMap, BTreeSet};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use zbspwm_core::{
    Color, Command, DesktopId, Drag, Effect, Event, Layer, Mode, NodeId, Placement, PointerAction,
    Rect, RuleAction, Screen, State, Window, Wishes,
};
use zbspwm_hotkeys::{Hotkeys, Key};

use crate::motion::Place;
use crate::paint::Painter;
use crate::process::{self, Process};
use crate::protocol::layer_shell::river_layer_shell_output_v1::{self, RiverLayerShellOutputV1};
use crate::protocol::layer_shell::river_layer_shell_seat_v1::{self, RiverLayerShellSeatV1};
use crate::protocol::layer_shell::river_layer_shell_v1::RiverLayerShellV1;
use crate::protocol::window_management::river_node_v1::RiverNodeV1;
use crate::protocol::window_management::river_output_v1::{self, RiverOutputV1};
use crate::protocol::window_management::river_pointer_binding_v1::{self, RiverPointerBindingV1};
use crate::protocol::window_management::river_seat_v1::{self, Modifiers, RiverSeatV1};
use crate::protocol::window_management::river_shell_surface_v1::RiverShellSurfaceV1;
use crate::protocol::window_management::river_window_manager_v1::{self, RiverWindowManagerV1};
use crate::protocol::window_management::river_window_v1::{
    self, Capabilities, Edges, RiverWindowV1,
};
use crate::protocol::xkb_bindings::river_xkb_binding_v1::{self, RiverXkbBindingV1};
use crate::protocol::xkb_bindings::river_xkb_bindings_seat_v1::{self, RiverXkbBindingsSeatV1};
use crate::protocol::xkb_bindings::river_xkb_bindings_v1::RiverXkbBindingsV1;
use crate::saved;
use crate::socket::Answer;
use crate::spawn;

/// The versions in river 0.5.2.
const WINDOW_MANAGER_VERSION: u32 = 6;
const XKB_BINDINGS_VERSION: u32 = 3;
const LAYER_SHELL_VERSION: u32 = 1;
/// How long to wait for the next key of a chain, as in sxhkd.
const CHAIN_TIMEOUT: Duration = Duration::from_secs(3);

/// The left, middle and right button, as Linux numbers them.
const BUTTONS: [u32; 3] = [0x110, 0x112, 0x111];

/// How many events can wait until those who listen get them.
const MAX_EVENTS: usize = 100_000;

/// How a held key repeats. The same as river's defaults for windows.
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_INTERVAL: Duration = Duration::from_millis(25);

/// How often monitors show a new picture, in thousandths of a hertz.
const USUAL_REFRESH: i32 = 60_000;
/// More pictures than this are not worth the work.
const MAX_REFRESH: i32 = 500_000;
/// A picture that is this late ends all motions. River waits 100 ms in each sequence
/// for a window that hangs, which leaves too few pictures.
const TOO_LATE: Duration = Duration::from_millis(80);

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

struct ManagedWindow {
    proxy: RiverWindowV1,
    render: RiverNodeV1,
    info: Window,
    /// Where the window is in the tree, once it is there.
    node: Option<NodeId>,
    process: Option<Process>,
    proposed: Option<(i32, i32)>,
    /// The largest size it was told to choose, or zeros for any.
    bounds: Option<(i32, i32)>,
    /// Whether the window has reported a size since that proposal.
    answered: bool,
    /// What the window was last told. Unknown at first, like `visible`.
    mode: Option<Mode>,
    /// The output that river fills with it.
    filled: Option<RiverOutputV1>,
    /// The window asked to become fullscreen, or to stop.
    wants_fullscreen: Option<bool>,
    /// It belongs to another window, as a dialog does.
    has_parent: bool,
    /// Unknown at first, because an earlier zbspwm may have hidden it.
    visible: Option<bool>,
    /// While it is on screen.
    place: Option<Place>,
    /// There was no room for it, so it was asked to close. It stays hidden if it
    /// does not.
    refused: bool,
    closed: bool,
}

impl ManagedWindow {
    fn prepare(&self) {
        self.proxy.use_ssd();
        self.proxy.set_capabilities(Capabilities::Fullscreen);
    }

    /// Tells the window how it is shown, and proposes a size. River shows nothing
    /// else on an output that it fills, so one with others above it only gets the
    /// same place and size.
    fn inform(&mut self, placement: &Placement, output: &Output, is_top: bool) {
        let area = output.area;
        let old = self.mode.replace(placement.mode);
        let is_filling = placement.mode == Mode::Fullscreen && is_top;
        let filled = is_filling.then(|| output.proxy.clone());
        // An earlier zbspwm may have left it fullscreen.
        if filled != self.filled || (old.is_none() && filled.is_none()) {
            if let Some(output) = &filled {
                self.proxy.fullscreen(output);
            } else {
                self.proxy.exit_fullscreen();
                self.proposed = None;
            }
            self.filled = filled;
        }
        if old != Some(placement.mode) {
            let is_floating = placement.mode == Mode::Floating;
            let edges = if is_floating {
                Edges::empty()
            } else {
                Edges::all()
            };
            self.proxy.set_tiled(edges);
            if placement.mode == Mode::Fullscreen {
                self.proxy.inform_fullscreen();
            } else if matches!(old, None | Some(Mode::Fullscreen)) {
                self.proxy.inform_not_fullscreen();
            }
        }
        // For the size that a floating window chooses itself.
        let border = 2 * placement.border;
        let bounds = match placement.mode {
            Mode::Floating => ((area.width - border).max(0), (area.height - border).max(0)),
            _ => (0, 0),
        };
        if self.bounds.replace(bounds) != Some(bounds) {
            self.proxy.set_dimension_bounds(bounds.0, bounds.1);
        }
        // River chooses the size of one that fills an output.
        let mut size = (placement.content.width, placement.content.height);
        // What a window draws cannot shrink with it, so it is cut off on the way.
        if placement.mode == Mode::Tiled
            && self.place.is_some_and(|place| place.is_moving())
            && let Some((width, height)) = self.proposed
        {
            size = (size.0.max(width), size.1.max(height));
        }
        if !is_filling && self.proposed != Some(size) {
            self.proxy.propose_dimensions(size.0, size.1);
            self.proposed = Some(size);
            self.answered = false;
        }
    }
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

/// Whether a bar or menu has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayerFocus {
    None,
    /// Until zbspwm gives it to a window.
    Shared,
    Exclusive,
}

/// The mouse of a seat. River's events are only noted, and used in the manage
/// sequence that follows them.
#[derive(Default)]
struct Pointer {
    /// In the order of `BUTTONS`, each with whether it is enabled.
    buttons: Vec<(RiverPointerBindingV1, bool)>,
    /// The modifier that they are for.
    modifiers: u32,
    position: Option<(i32, i32)>,
    /// The window below it.
    window: Option<RiverWindowV1>,
    /// Since the last sequence. An entered window has come to the pointer on its
    /// own if the pointer has not moved.
    entered: bool,
    moved: bool,
    /// The window that gets the focus if it is still below the pointer once it has
    /// arrived.
    awaited: Option<NodeId>,
    pressed: Option<usize>,
    /// What a held button does.
    dragged: Option<Dragged>,
}

struct Dragged {
    node: NodeId,
    action: PointerAction,
    drag: Drag,
    /// How far the pointer has moved, and how much of that is done.
    distance: (i32, i32),
    done: (i32, i32),
    released: bool,
}

/// What tells zbspwm about a hotkey.
enum Binding {
    Key(RiverXkbBindingV1),
    Button(RiverPointerBindingV1),
}

impl Binding {
    fn enable(&self) {
        match self {
            Self::Key(binding) => binding.enable(),
            Self::Button(binding) => binding.enable(),
        }
    }

    fn disable(&self) {
        match self {
            Self::Key(binding) => binding.disable(),
            Self::Button(binding) => binding.disable(),
        }
    }

    fn destroy(&self) {
        match self {
            Self::Key(binding) => binding.destroy(),
            Self::Button(binding) => binding.destroy(),
        }
    }
}

struct Seat {
    proxy: RiverSeatV1,
    layers: Option<RiverLayerShellSeatV1>,
    layer_focus: LayerFocus,
    /// What was last given the keyboard.
    focused: Option<NodeId>,
    /// The user chose a window, which takes the keyboard back from a bar even if
    /// that window already had the focus.
    chosen: bool,
    keys: Option<RiverXkbBindingsSeatV1>,
    /// Each with whether it is enabled.
    bindings: BTreeMap<Key, (Binding, bool)>,
    /// The next key goes to zbspwm, even if it is not a hotkey.
    eats_next: bool,
    pointer: Pointer,
    removed: bool,
}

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
    hotkeys: Hotkeys,
    /// When to give up on a chain of hotkeys.
    chain_ends: Option<Instant>,
    /// The key that is held, and when to run its hotkey again.
    repeats: Option<(Key, Instant)>,
    /// What the last manage sequence decided. Render sequences use this, because
    /// a command may have changed the state since, while windows have not.
    shown: Vec<Placement>,
    /// The coloured places that belong to it.
    colored: Vec<(Rect, Color)>,
    colored_places: Vec<Place>,
    /// The desktop on each monitor, and where that is. Windows only move smoothly
    /// while these stay the same.
    view: Vec<(DesktopId, Rect)>,
    /// When to draw moving windows again.
    next_frame: Option<Instant>,
    /// River was asked for a sequence to draw them in.
    frame_is_due: bool,
    painter: Painter,
    /// The windows as river stacks them, from the bottom to the top. The coloured
    /// places are where there is none.
    stacked: Vec<Option<NodeId>>,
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
            hotkeys,
            chain_ends: None,
            repeats: None,
            shown: Vec::new(),
            colored: Vec::new(),
            colored_places: Vec::new(),
            view: Vec::new(),
            next_frame: None,
            frame_is_due: false,
            painter: Painter::default(),
            stacked: Vec::new(),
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

    /// The state as JSON, if it may have changed since the last call.
    pub fn take_unsaved(&mut self) -> Option<Result<String, String>> {
        // It may be asked again before river lets go, and must not save the old one then.
        if let Some(loaded) = &self.loaded {
            return Some(Ok(loaded.clone()));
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

    /// Runs a `bspc` command.
    pub fn command(&mut self, args: &[&str]) -> Result<Answer, String> {
        // River ignores what comes after a stop, and so would the next zbspwm.
        if self.status != Status::Running {
            return Err("zbspwm is quitting or restarting.\n".into());
        }
        let command = Command::parse(args)?;
        let changes = !matches!(
            command,
            Command::QueryTree(_)
                | Command::QueryNodes(_)
                | Command::QueryPlacements
                | Command::QueryDesktops { .. }
                | Command::QueryMonitors { .. }
                | Command::GetReport
                | Command::Dump
                | Command::GetConfig(..)
                | Command::Subscribe { .. }
                | Command::Rule(RuleAction::List)
        );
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

    fn window_mut(&mut self, proxy: &RiverWindowV1) -> Option<&mut ManagedWindow> {
        self.windows.iter_mut().find(|w| w.proxy == *proxy)
    }

    /// Records what a window says about itself.
    fn describe(&mut self, proxy: &RiverWindowV1, change: impl FnOnce(&mut Window)) {
        let Some(window) = self.window_mut(proxy) else {
            return;
        };
        change(&mut window.info);
        let (node, info) = (window.node, window.info.clone());
        if let Some(known) = node.and_then(|node| self.state.window_mut(node)) {
            *known = info;
        }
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
            self.shown = self.state.placements();
            self.colored = self.state.colored();
            // In this order, since the first needs to know how windows were shown, and
            // the second which ones are moving.
            self.move_windows(is_dragging);
            self.inform_windows();
        }
        self.update_focus();
        manager.manage_finish();
        self.unsaved = true;
    }

    /// Sends the windows to their places, which they reach over several pictures.
    fn move_windows(&mut self, is_dragging: bool) {
        let now = Instant::now();
        let monitors = self.state.monitors().iter();
        let view: Vec<_> = monitors.map(|m| (m.shown, m.area)).collect();
        let is_same_view = std::mem::replace(&mut self.view, view) == self.view;
        // What the pointer moves stays with it.
        let is_smooth = is_same_view && !is_dragging && self.state.config().animation_duration > 0;
        for window in &mut self.windows {
            let mut shown = self.shown.iter();
            let Some(placement) = shown.find(|p| window.node == Some(p.node)) else {
                window.place = None;
                continue;
            };
            let target = placement.content;
            // River places those that fill an output, and others choose their size.
            let is_full =
                placement.mode == Mode::Fullscreen || window.mode == Some(Mode::Fullscreen);
            let has_size = |rect: Rect| rect.width > 0 && rect.height > 0;
            let can_move = is_smooth && !is_full && has_size(target);
            window.place = Some(match window.place {
                Some(place) if is_same_view && place.target() == target => place,
                Some(mut place) if can_move && has_size(place.target()) => {
                    place.go_to(target, now);
                    place
                }
                None if can_move => match self.state.opening_side(placement.node) {
                    Some(origin) => Place::opening(origin, target),
                    None => Place::at(target),
                },
                _ => Place::at(target),
            });
        }
        let is_same_count = self.colored_places.len() == self.colored.len();
        if is_smooth && is_same_count {
            for (place, (target, _)) in self.colored_places.iter_mut().zip(&self.colored) {
                place.go_to(*target, now);
            }
        } else {
            let places = self.colored.iter().map(|(target, _)| Place::at(*target));
            self.colored_places = places.collect();
        }
    }

    /// Chooses when to draw the next picture while something moves.
    fn plan_frame(&mut self, now: Instant) {
        let rates = self.globals.values().map(|global| global.refresh);
        let rate = rates.max().filter(|rate| *rate > 0);
        let rate = rate.unwrap_or(USUAL_REFRESH).min(MAX_REFRESH);
        let interval = Duration::from_secs_f64(1000.0 / f64::from(rate));
        // Counted from the last one, so that the time it took does not add up.
        let next = self.next_frame.map(|last| last + interval);
        self.next_frame = Some(next.filter(|next| *next > now).unwrap_or(now + interval));
    }

    fn inform_windows(&mut self) {
        let (globals, outputs) = (&self.globals, &self.outputs);
        let monitors = self.state.monitors();
        let output_of = |id| {
            let screen = &monitors.iter().find(|monitor| monitor.id == id)?.screen;
            outputs.iter().find(|output| {
                let global = output.global.and_then(|global| globals.get(&global));
                global.is_some_and(|global| global.name.as_ref() == Some(screen))
            })
        };
        // From the top, to know which have others above them.
        let mut used = BTreeSet::new();
        for placement in self.shown.iter().rev() {
            let monitor = self.state.monitor_of(placement.node);
            let is_top = used.insert(monitor);
            let output = monitor.and_then(output_of);
            let mut windows = self.windows.iter_mut();
            let window = windows.find(|w| w.node == Some(placement.node));
            if let Some((window, output)) = window.zip(output) {
                window.inform(placement, output, is_top);
            }
        }
        if let Some(output) = output_of(self.state.focused_monitor())
            && self.default_output.as_ref() != Some(&output.proxy)
            && let Some(layers) = &output.layers
        {
            layers.set_default();
            self.default_output = Some(output.proxy.clone());
        }
    }

    /// Notes the size of a window, which chooses it itself when it starts to
    /// float, and may change it later.
    fn resized(&mut self, proxy: &RiverWindowV1, width: i32, height: i32) {
        let Some(window) = self.windows.iter_mut().find(|w| w.proxy == *proxy) else {
            return;
        };
        let is_answer = !std::mem::replace(&mut window.answered, true);
        let chooses = window.proposed == Some((0, 0));
        // Some only take sizes such as whole lines, which is no choice.
        if window.proposed == Some((width, height)) || (is_answer && !chooses) {
            return;
        }
        let mut shown = self.shown.iter_mut();
        let Some(shown) = shown.find(|p| window.node == Some(p.node)) else {
            return;
        };
        if !matches!(shown.mode, Mode::Floating | Mode::PseudoTiled) {
            return;
        }
        self.state.set_size(shown.node, width, height);
        self.unsaved = true;
        // So that this render sequence already has the right place.
        let new = self.state.placement(shown.node);
        if new.mode == shown.mode && (new.content.width, new.content.height) == (width, height) {
            *shown = new;
            window.proposed = Some((width, height));
        } else if let Some(manager) = &self.manager {
            manager.manage_dirty();
        }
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

    fn update_windows(&mut self) {
        let state = &mut self.state;
        self.windows.retain(|window| {
            if window.closed {
                if let Some(node) = window.node {
                    state.remove_window(node);
                }
                window.render.destroy();
                window.proxy.destroy();
            }
            !window.closed
        });
        if std::mem::take(&mut self.restored) {
            self.match_windows();
        }
        // The split direction depends on the area, so wait until there is one.
        if self.outputs.is_empty() || self.is_waiting() {
            return;
        }
        let state = &mut self.state;
        let is_new = |window: &&mut ManagedWindow| window.node.is_none() && !window.refused;
        for window in self.windows.iter_mut().filter(is_new) {
            if state.is_full() {
                eprintln!("zbspwm: there are too many windows, so a new one has to close");
                window.refused = true;
                // River keeps the request to itself until the window has a size.
                window.proxy.propose_dimensions(0, 0);
                window.proxy.close();
                continue;
            }
            let Window {
                min_size, max_size, ..
            } = window.info;
            let is_fixed = min_size.0 > 0 && min_size.1 > 0 && min_size == max_size;
            let wishes = Wishes {
                floating: window.has_parent || is_fixed,
                fullscreen: window.wants_fullscreen.take() == Some(true),
            };
            window.node = Some(state.open_window(window.info.clone(), wishes));
            window.prepare();
        }
        for window in &mut self.windows {
            if let Some((node, wanted)) = window.node.zip(window.wants_fullscreen.take()) {
                state.set_fullscreen(node, wanted);
            }
        }
    }

    /// Finds the windows of a saved state again, and forgets those that are gone.
    fn match_windows(&mut self) {
        let saved: Vec<_> = self.state.tree().windows().map(|(id, _)| id).collect();
        for window in &mut self.windows {
            window.node = self.state.find_window(&window.info.identifier);
            if let Some(known) = window.node.and_then(|node| self.state.window_mut(node)) {
                *known = window.info.clone();
                window.prepare();
            }
        }
        for node in saved {
            if self.windows.iter().all(|w| w.node != Some(node)) {
                self.state.remove_window(node);
            }
        }
    }

    fn update_seats(&mut self) {
        let repeats = &mut self.repeats;
        self.seats.retain(|seat| {
            if seat.removed {
                for (binding, _) in seat.bindings.values() {
                    binding.destroy();
                }
                for (button, _) in &seat.pointer.buttons {
                    button.destroy();
                }
                if let Some(keys) = &seat.keys {
                    keys.destroy();
                }
                if let Some(layers) = &seat.layers {
                    layers.destroy();
                }
                seat.proxy.destroy();
                // Its keys never go up.
                repeats.take();
            }
            !seat.removed
        });
        let Some(bindings) = &self.bindings else {
            return;
        };
        // River leaves bindings active on the lock screen, so turn them off.
        let wanted = if self.locked {
            self.hotkeys.wanted_on_lock_screen()
        } else {
            self.hotkeys.wanted()
        };
        // A wrong key ends a chain, and should not reach the window.
        let eats_next = self.hotkeys.in_chain() && !self.hotkeys.is_locked();
        for seat in &mut self.seats {
            for &key in &wanted {
                seat.bindings.entry(key).or_insert_with(|| {
                    let modifiers = Modifiers::from_bits_retain(key.modifiers);
                    let queue = &self.queue;
                    if let Some(button) = key.button() {
                        let binding = seat
                            .proxy
                            .get_pointer_binding(button, modifiers, queue, key);
                        return (Binding::Button(binding), false);
                    }
                    let binding =
                        bindings.get_xkb_binding(&seat.proxy, key.keysym, modifiers, queue, key);
                    // As in sxhkd, a hotkey does not depend on the keyboard
                    // layout that is active.
                    binding.set_layout_override(0);
                    (Binding::Key(binding), false)
                });
            }
            for (key, (binding, enabled)) in &mut seat.bindings {
                let want = wanted.contains(key);
                if want && !*enabled {
                    binding.enable();
                } else if !want && *enabled {
                    binding.disable();
                }
                *enabled = want;
            }
            let keys = seat
                .keys
                .get_or_insert_with(|| bindings.get_seat(&seat.proxy, &self.queue, ()));
            if eats_next {
                keys.ensure_next_key_eaten();
            } else if seat.eats_next {
                keys.cancel_ensure_next_key_eaten();
            }
            seat.eats_next = eats_next;
        }
    }

    fn update_pointers(&mut self) {
        let config = self.state.config();
        let (modifiers, actions) = (config.pointer_modifier as u32, config.pointer_actions);
        for seat in &mut self.seats {
            let pointer = &mut seat.pointer;
            if pointer.modifiers != modifiers {
                for (button, _) in pointer.buttons.drain(..) {
                    button.destroy();
                }
                let held = Modifiers::from_bits_retain(modifiers);
                pointer.modifiers = modifiers;
                pointer.buttons = (0..BUTTONS.len())
                    .map(|at| {
                        let data = (seat.proxy.clone(), at);
                        let binding =
                            seat.proxy
                                .get_pointer_binding(BUTTONS[at], held, &self.queue, data);
                        (binding, false)
                    })
                    .collect();
            }
            let hotkeys = || seat.bindings.iter().filter(|(_, (_, enabled))| *enabled);
            for (at, (button, enabled)) in pointer.buttons.iter_mut().enumerate() {
                // Only one of the two can have the button, and somebody asked for
                // the hotkey, while the action may be the default.
                let is_hotkey = hotkeys().any(|(key, _)| {
                    key.modifiers == modifiers && key.button() == Some(BUTTONS[at])
                });
                // River leaves them active on the lock screen too.
                let want = !self.locked && actions[at] != PointerAction::None && !is_hotkey;
                if want && !*enabled {
                    button.enable();
                } else if !want && *enabled {
                    button.disable();
                }
                *enabled = want;
            }
            let entered = std::mem::take(&mut pointer.entered);
            let moved = std::mem::take(&mut pointer.moved);
            let awaited = pointer.awaited.take();
            let pressed = pointer.pressed.take();
            let at = pointer.position.unwrap_or_default();
            if let Some(dragged) = &mut pointer.dragged {
                let Dragged {
                    node,
                    action,
                    drag,
                    distance: (x, y),
                    done,
                    released,
                } = *dragged;
                // A hotkey may have shown another desktop.
                let is_on_screen = self.state.is_on_screen(node);
                if is_on_screen && !self.locked && done != (x, y) {
                    self.state.drag(node, drag, (x - done.0, y - done.1), at);
                    dragged.done = (x, y);
                }
                if released || !is_on_screen || self.locked {
                    seat.proxy.op_end();
                    pointer.dragged = None;
                    self.state.note_drag(node, action, false);
                }
                continue;
            }
            let window = pointer.window.as_ref();
            let window = window.and_then(|proxy| self.windows.iter().find(|w| w.proxy == *proxy));
            let Some(node) = window.and_then(|window| window.node) else {
                continue;
            };
            if self.locked {
                continue;
            }
            if let Some(button) = pressed {
                let action = actions[button];
                if action == PointerAction::Focus {
                    self.state.focus(node);
                    seat.chosen = true;
                } else if let Some(drag) = self.state.start_drag(node, action, at) {
                    seat.proxy.op_start_pointer();
                    self.state.note_drag(node, action, true);
                    pointer.dragged = Some(Dragged {
                        node,
                        action,
                        drag,
                        distance: (0, 0),
                        done: (0, 0),
                        released: false,
                    });
                }
            } else if (entered && moved) || awaited == Some(node) {
                let place = window.and_then(|window| window.place);
                if place.is_some_and(|place| place.is_moving()) {
                    // It may only pass below the pointer. There is another sequence
                    // when it arrives.
                    pointer.awaited = Some(node);
                } else {
                    self.state.focus_with_pointer(node);
                }
            }
        }
    }

    /// Runs what belongs to a key, and returns whether to repeat that while the key
    /// is held.
    fn key(&mut self, key: Key, released: bool) -> bool {
        // It may have been on its way when the session locked.
        if self.locked && !self.hotkeys.wanted_on_lock_screen().contains(&key) {
            return false;
        }
        if self.chain_ends.is_some_and(|end| end <= Instant::now()) {
            self.abort_chain();
        }
        let hotkey = self.hotkeys.key(key, released);
        let is_single = hotkey.map(|hotkey| {
            spawn::run(&hotkey.command, &self.socket);
            hotkey.chain.len() == 1
        });
        // A chain that repeats its last key has no end but Escape.
        let is_locked = self.hotkeys.is_locked();
        let waits = self.hotkeys.in_chain() && !is_locked;
        self.chain_ends = waits.then(|| Instant::now() + CHAIN_TIMEOUT);
        !released && is_single.is_some_and(|is_single| is_single || is_locked)
    }

    fn stop_repeat(&mut self, key: Key) {
        self.repeats.take_if(|(repeated, _)| *repeated == key);
    }

    fn abort_chain(&mut self) {
        self.hotkeys.abort();
        self.chain_ends = None;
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

    /// Sent every time. When an X11 menu closes, river has no focus and starts a
    /// manage sequence to get it back, but does not say so.
    fn update_focus(&mut self) {
        let focused = self.state.focused();
        let window = self
            .windows
            .iter()
            .find(|w| focused.is_some() && w.node == focused);
        for seat in &mut self.seats {
            let chosen = std::mem::take(&mut seat.chosen);
            let is_new = focused.is_some() && seat.focused != focused;
            // A bar or menu keeps it until there is a reason to take it back.
            if seat.layer_focus == LayerFocus::Shared && !is_new && !chosen {
                continue;
            }
            seat.focused = focused;
            match window {
                Some(window) => seat.proxy.focus_window(&window.proxy),
                None => seat.proxy.clear_focus(),
            }
        }
    }

    fn render(&mut self) {
        let Some(manager) = &self.manager else { return };
        if self.is_waiting() {
            manager.render_finish();
            (self.next_frame, self.frame_is_due) = (None, false);
            return;
        }
        let now = Instant::now();
        let duration = self.state.config().animation_duration;
        let is_late = self
            .next_frame
            .is_some_and(|planned| now.saturating_duration_since(planned) > TOO_LATE);
        let duration = if is_late {
            Duration::ZERO
        } else {
            Duration::from_millis(duration.into())
        };
        let (mut is_moving, mut has_arrived) = (false, false);
        let mut draw = |place: &mut Place| {
            let was_moving = place.is_moving();
            let rect = place.draw(now, duration);
            is_moving |= place.is_moving();
            has_arrived |= was_moving && !place.is_moving();
            rect
        };
        let places = self.colored_places.iter_mut().map(&mut draw);
        let colors = self.colored.iter().map(|(_, color)| *color);
        let colored: Vec<_> = places.zip(colors).collect();
        self.painter.paint(&colored, manager, &self.queue);
        let nodes = |shown: &[Placement]| shown.iter().map(|p| Some(p.node)).collect();
        let is_tiled = |p: &Placement| matches!(p.mode, Mode::Tiled | Mode::PseudoTiled);
        // Those in the highest layer are above everything else.
        let is_low = |p: &Placement| is_tiled(p) && p.layer != Layer::Above;
        let tiled = self.shown.iter().rposition(is_low).map_or(0, |at| at + 1);
        let mut stacked: Vec<_> = nodes(&self.shown[..tiled]);
        // One for each, so that a new one counts as a change.
        stacked.extend(self.colored.iter().map(|_| None));
        stacked.extend(nodes(&self.shown[tiled..]));
        if stacked != self.stacked {
            let mut places = self.painter.nodes();
            for node in &stacked {
                if node.is_none() {
                    places.next().into_iter().for_each(RiverNodeV1::place_top);
                } else if let Some(window) = self.windows.iter().find(|w| w.node == *node) {
                    window.render.place_top();
                }
            }
            self.stacked = stacked;
        }
        for window in &mut self.windows {
            let mut shown = self.shown.iter();
            let placement = shown.find(|p| window.node == Some(p.node));
            let was_visible = window.visible.replace(placement.is_some());
            if was_visible != window.visible {
                match placement {
                    Some(_) => window.proxy.show(),
                    None => window.proxy.hide(),
                }
            }
            // The others are on another desktop, or without a place yet.
            let Some(placement) = placement else { continue };
            let place = window.place.get_or_insert(Place::at(placement.content));
            // The window has just chosen its size.
            if place.target() != placement.content {
                *place = Place::at(placement.content);
            }
            let Rect {
                x,
                y,
                width,
                height,
            } = draw(place);
            let Color { r, g, b } = placement.color;
            let full = |channel: u8| u32::from_ne_bytes([channel; 4]);
            window.render.set_position(x, y);
            // An application may draw more than it was given. Zeros end the
            // clipping, for a window that decides itself.
            let (width, height) = match placement.mode {
                Mode::Floating => (0, 0),
                _ => (width, height),
            };
            window.proxy.set_content_clip_box(0, 0, width, height);
            window.proxy.set_borders(
                Edges::all(),
                placement.border,
                full(r),
                full(g),
                full(b),
                u32::MAX,
            );
        }
        manager.render_finish();
        // Windows that get smaller are only told now.
        if has_arrived {
            manager.manage_dirty();
        }
        // An early picture, because something else happened, leaves the plan as it is.
        let is_planned = self.next_frame.is_some() && !self.frame_is_due;
        if !is_moving {
            self.next_frame = None;
        } else if !is_planned {
            self.plan_frame(now);
        }
        self.frame_is_due = false;
    }
}

impl Dispatch<WlRegistry, ()> for River {
    fn event(
        river: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let (name, interface, version) = match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => (name, interface, version),
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(global) = river.globals.remove(&name) {
                    global.proxy.release();
                }
                return;
            }
            _ => return,
        };
        if interface == RiverWindowManagerV1::interface().name && version >= WINDOW_MANAGER_VERSION
        {
            // River only tells about a lock once, even if nobody listens. It starts
            // over when a window manager stops, so let one do that first. Both go
            // in one message, and river has nothing to say in between.
            let probe: RiverWindowManagerV1 =
                registry.bind(name, WINDOW_MANAGER_VERSION, queue, Probe);
            probe.stop();
            river.manager = Some(registry.bind(name, WINDOW_MANAGER_VERSION, queue, ()));
        } else if interface == RiverXkbBindingsV1::interface().name
            && version >= XKB_BINDINGS_VERSION
        {
            river.bindings = Some(registry.bind(name, XKB_BINDINGS_VERSION, queue, ()));
        } else if interface == RiverLayerShellV1::interface().name && version >= LAYER_SHELL_VERSION
        {
            river.layer_shell = Some(registry.bind(name, LAYER_SHELL_VERSION, queue, ()));
        } else if interface == WlOutput::interface().name && version >= 4 {
            let proxy = registry.bind(name, 4, queue, name);
            river.globals.insert(
                name,
                Global {
                    proxy,
                    name: None,
                    refresh: 0,
                },
            );
        } else if interface == WlCompositor::interface().name && version >= 4 {
            river.painter.compositor = Some(registry.bind(name, 4, queue, ()));
        } else if interface == WpSinglePixelBufferManagerV1::interface().name {
            river.painter.pixels = Some(registry.bind(name, 1, queue, ()));
        } else if interface == WpViewporter::interface().name {
            river.painter.viewporter = Some(registry.bind(name, 1, queue, ()));
        }
    }
}

/// The window manager that only stops.
struct Probe;

impl Dispatch<RiverWindowManagerV1, Probe> for River {
    fn event(
        _: &mut Self,
        probe: &RiverWindowManagerV1,
        event: river_window_manager_v1::Event,
        _: &Probe,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_window_manager_v1::Event;
        // The second one is told about another window manager too.
        if matches!(event, Event::Finished | Event::Unavailable) {
            probe.destroy();
        }
    }

    event_created_child!(River, RiverWindowManagerV1, [
        river_window_manager_v1::EVT_WINDOW_OPCODE => (RiverWindowV1, ()),
        river_window_manager_v1::EVT_OUTPUT_OPCODE => (RiverOutputV1, ()),
        river_window_manager_v1::EVT_SEAT_OPCODE => (RiverSeatV1, ()),
    ]);
}

impl Dispatch<RiverWindowManagerV1, ()> for River {
    fn event(
        river: &mut Self,
        _: &RiverWindowManagerV1,
        event: river_window_manager_v1::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        use river_window_manager_v1::Event;
        match event {
            Event::Unavailable => river.status = Status::Refused,
            Event::Finished => river.status = Status::Finished,
            Event::ManageStart => river.manage(),
            Event::RenderStart => river.render(),
            Event::SessionLocked => {
                (river.locked, river.lock_reported) = (true, true);
                river.abort_chain();
                river.repeats = None;
            }
            Event::SessionUnlocked => river.locked = false,
            Event::Window { id } => river.windows.push(ManagedWindow {
                render: id.get_node(queue, ()),
                proxy: id,
                info: Window::default(),
                node: None,
                process: None,
                proposed: None,
                bounds: None,
                answered: false,
                mode: None,
                filled: None,
                wants_fullscreen: None,
                has_parent: false,
                visible: None,
                place: None,
                refused: false,
                closed: false,
            }),
            Event::Output { id } => {
                let shell = river.layer_shell.as_ref();
                river.outputs.push(Output {
                    layers: shell.map(|shell| shell.get_output(&id, queue, id.clone())),
                    proxy: id,
                    area: Rect::default(),
                    free_area: None,
                    global: None,
                    removed: false,
                });
            }
            Event::Seat { id } => {
                let shell = river.layer_shell.as_ref();
                river.seats.push(Seat {
                    layers: shell.map(|shell| shell.get_seat(&id, queue, id.clone())),
                    layer_focus: LayerFocus::None,
                    focused: None,
                    chosen: false,
                    proxy: id,
                    keys: None,
                    bindings: BTreeMap::new(),
                    // An earlier zbspwm may have asked for it and not undone it.
                    eats_next: true,
                    pointer: Pointer::default(),
                    removed: false,
                });
            }
        }
    }

    event_created_child!(River, RiverWindowManagerV1, [
        river_window_manager_v1::EVT_WINDOW_OPCODE => (RiverWindowV1, ()),
        river_window_manager_v1::EVT_OUTPUT_OPCODE => (RiverOutputV1, ()),
        river_window_manager_v1::EVT_SEAT_OPCODE => (RiverSeatV1, ()),
    ]);
}

impl Dispatch<RiverWindowV1, ()> for River {
    fn event(
        river: &mut Self,
        proxy: &RiverWindowV1,
        event: river_window_v1::Event,
        (): &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_window_v1::Event;
        match event {
            Event::Closed => {
                if let Some(window) = river.window_mut(proxy) {
                    window.closed = true;
                }
            }
            Event::Dimensions { width, height } => river.resized(proxy, width, height),
            Event::FullscreenRequested { .. } => {
                if let Some(window) = river.window_mut(proxy) {
                    window.wants_fullscreen = Some(true);
                }
            }
            Event::ExitFullscreenRequested => {
                if let Some(window) = river.window_mut(proxy) {
                    window.wants_fullscreen = Some(false);
                }
            }
            Event::Parent { parent } => {
                if let Some(window) = river.window_mut(proxy) {
                    window.has_parent = parent.is_some();
                }
            }
            Event::DimensionsHint {
                min_width,
                min_height,
                max_width,
                max_height,
            } => {
                river.describe(proxy, |w| {
                    w.min_size = (min_width, min_height);
                    w.max_size = (max_width, max_height);
                });
            }
            Event::AppId { app_id } => {
                river.describe(proxy, |w| w.app_id = app_id.unwrap_or_default());
            }
            Event::Title { title } => {
                river.describe(proxy, |w| w.title = title.unwrap_or_default());
            }
            Event::UnreliablePid { unreliable_pid } => {
                if let Some(window) = river.window_mut(proxy) {
                    window.process = process::spared(connection.as_fd())
                        .and_then(|spared| Process::find(unreliable_pid, spared));
                }
            }
            Event::Identifier { identifier } => {
                river.describe(proxy, |w| w.identifier = identifier);
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverOutputV1, ()> for River {
    fn event(
        river: &mut Self,
        proxy: &RiverOutputV1,
        event: river_output_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_output_v1::Event;
        let Some(output) = river.outputs.iter_mut().find(|o| o.proxy == *proxy) else {
            return;
        };
        match event {
            Event::Removed => output.removed = true,
            Event::WlOutput { name } => output.global = Some(name),
            Event::Position { x, y } => (output.area.x, output.area.y) = (x, y),
            Event::Dimensions { width, height } => {
                (output.area.width, output.area.height) = (width, height);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, u32> for River {
    fn event(
        river: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(global) = river.globals.get_mut(global) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => {
                global.name = Some(name);
                // River does not start a sequence for it.
                if let Some(manager) = &river.manager {
                    manager.manage_dirty();
                }
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                refresh,
                ..
            } if flags.contains(wl_output::Mode::Current) => global.refresh = refresh,
            _ => {}
        }
    }
}

impl Dispatch<RiverSeatV1, ()> for River {
    fn event(
        river: &mut Self,
        proxy: &RiverSeatV1,
        event: river_seat_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_seat_v1::Event;
        let Some(seat) = river.seats.iter_mut().find(|s| s.proxy == *proxy) else {
            return;
        };
        let pointer = &mut seat.pointer;
        match event {
            Event::Removed => seat.removed = true,
            Event::PointerEnter { window } => {
                pointer.window = Some(window);
                pointer.entered = true;
            }
            Event::PointerLeave => pointer.window = None,
            Event::PointerPosition { x, y } => {
                // The first one after a start is no movement.
                pointer.moved = pointer.position.replace((x, y)).is_some();
            }
            Event::OpDelta { dx, dy } => {
                if let Some(dragged) = &mut pointer.dragged {
                    dragged.distance = (dx, dy);
                }
            }
            Event::OpRelease => {
                if let Some(dragged) = &mut pointer.dragged {
                    dragged.released = true;
                }
            }
            // A click, or the same by touch or pen.
            Event::WindowInteraction { window } => {
                // Windows cannot be reached on the lock screen. The first
                // sequence may still report a click from before a lock.
                if !river.lock_reported && river.status == Status::Running {
                    river.locked = false;
                }
                let mut windows = river.windows.iter();
                let node = windows.find(|w| w.proxy == window).and_then(|w| w.node);
                let can_focus = river.state.config().click_to_focus;
                // A bar or launcher may have the keyboard instead of the focused window.
                seat.chosen |= can_focus || node.is_some() && node == river.state.focused();
                if let Some(node) = node.filter(|_| can_focus) {
                    river.state.focus(node);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverLayerShellOutputV1, RiverOutputV1> for River {
    fn event(
        river: &mut Self,
        _: &RiverLayerShellOutputV1,
        event: river_layer_shell_output_v1::Event,
        proxy: &RiverOutputV1,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let river_layer_shell_output_v1::Event::NonExclusiveArea {
            x,
            y,
            width,
            height,
        } = event;
        if let Some(output) = river.outputs.iter_mut().find(|o| o.proxy == *proxy) {
            output.free_area = Some(Rect::new(x, y, width, height));
        }
    }
}

impl Dispatch<RiverLayerShellSeatV1, RiverSeatV1> for River {
    fn event(
        river: &mut Self,
        _: &RiverLayerShellSeatV1,
        event: river_layer_shell_seat_v1::Event,
        proxy: &RiverSeatV1,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_layer_shell_seat_v1::Event;
        if let Some(seat) = river.seats.iter_mut().find(|s| s.proxy == *proxy) {
            seat.layer_focus = match event {
                Event::FocusExclusive => LayerFocus::Exclusive,
                Event::FocusNonExclusive => LayerFocus::Shared,
                Event::FocusNone => LayerFocus::None,
            };
        }
    }
}

impl Dispatch<RiverPointerBindingV1, (RiverSeatV1, usize)> for River {
    fn event(
        river: &mut Self,
        _: &RiverPointerBindingV1,
        event: river_pointer_binding_v1::Event,
        (proxy, button): &(RiverSeatV1, usize),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // River says itself when all buttons are released.
        if matches!(event, river_pointer_binding_v1::Event::Pressed)
            && let Some(seat) = river.seats.iter_mut().find(|s| s.proxy == *proxy)
        {
            seat.pointer.pressed = Some(*button);
        }
    }
}

impl Dispatch<RiverPointerBindingV1, Key> for River {
    fn event(
        river: &mut Self,
        _: &RiverPointerBindingV1,
        event: river_pointer_binding_v1::Event,
        key: &Key,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_pointer_binding_v1::Event;
        // Buttons do not repeat.
        match event {
            Event::Pressed => river.key(*key, false),
            Event::Released => river.key(*key, true),
        };
    }
}

impl Dispatch<RiverXkbBindingV1, Key> for River {
    fn event(
        river: &mut Self,
        _: &RiverXkbBindingV1,
        event: river_xkb_binding_v1::Event,
        key: &Key,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_xkb_binding_v1::Event;
        match event {
            Event::Pressed => {
                let next = Instant::now() + REPEAT_DELAY;
                river.repeats = river.key(*key, false).then_some((*key, next));
            }
            Event::StopRepeat => river.stop_repeat(*key),
            Event::Released => {
                river.stop_repeat(*key);
                river.key(*key, true);
            }
        }
    }
}

impl Dispatch<RiverXkbBindingsSeatV1, ()> for River {
    fn event(
        river: &mut Self,
        _: &RiverXkbBindingsSeatV1,
        event: river_xkb_bindings_seat_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, river_xkb_bindings_seat_v1::Event::AteUnboundKey) {
            river.abort_chain();
        }
    }
}

delegate_noop!(River: RiverNodeV1);
delegate_noop!(River: RiverShellSurfaceV1);
delegate_noop!(River: WlCompositor);
delegate_noop!(River: WlRegion);
delegate_noop!(River: WpSinglePixelBufferManagerV1);
delegate_noop!(River: WpViewporter);
delegate_noop!(River: WpViewport);
// Nothing depends on when river lets go of a pixel, or on the outputs it is on.
delegate_noop!(River: ignore WlBuffer);
delegate_noop!(River: ignore WlSurface);
delegate_noop!(River: RiverXkbBindingsV1);
delegate_noop!(River: RiverLayerShellV1);
