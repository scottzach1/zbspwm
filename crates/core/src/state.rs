//! Everything zbspwm knows, and the one place where it changes.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::command::is_desktop_name;
use crate::config::is_border;
use crate::desktop::MAX_DESKTOPS;
use crate::event::Watch;
use crate::history::History;
use crate::rule;
use crate::{
    Command, Config, ConfigKey, Desktop, DesktopId, Direction, Effect, Monitor, MonitorId, NodeId,
    Outcome, Place, Query, Rule, Target, Tree, Window, Wishes,
};

/// The most bytes of JSON to load. More than a state within the other limits needs,
/// so that whatever is saved can be loaded.
pub const MAX_SAVED: usize = 16 << 20;

/// An older zbspwm may have saved it, so what is missing gets its default.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub(crate) tree: Tree,
    pub(crate) config: Config,
    /// There is always one, which has the keyboard.
    pub(crate) monitors: Vec<Monitor>,
    pub(crate) last_monitor: u32,
    pub(crate) focused_monitor: MonitorId,
    /// In the order of their monitors, and then in the one that the user gave them.
    /// Every monitor has one at least.
    pub(crate) desktops: Vec<Desktop>,
    pub(crate) last_desktop: u32,
    pub(crate) history: History,
    /// Every window, from the bottom to the top.
    pub(crate) stack: Vec<NodeId>,
    /// See `lose_focus`. Only during a command.
    #[serde(skip)]
    pub(crate) lost_focus: bool,
    /// Whether a floating window that gets the focus stays below others.
    #[serde(skip)]
    pub(crate) keeps_order: bool,
    /// While somebody wants to hear of events.
    #[serde(skip)]
    pub(crate) watch: Option<Watch>,
    pub(crate) rules: Vec<Rule>,
}

impl Default for State {
    fn default() -> Self {
        let config = Config::default();
        let monitor = Monitor::new(MonitorId(1), DesktopId(1), &config);
        let desktop = Desktop::new(DesktopId(1), "Desktop".into(), &monitor);
        Self {
            tree: Tree::default(),
            config,
            monitors: vec![monitor],
            last_monitor: 1,
            focused_monitor: MonitorId(1),
            desktops: vec![desktop],
            last_desktop: 1,
            history: History::default(),
            stack: Vec::new(),
            lost_focus: false,
            keeps_order: false,
            watch: None,
            rules: Vec::new(),
        }
    }
}

impl State {
    /// Loads a saved state, or nothing if it is damaged. Call `set_screens` before
    /// using the layout.
    pub fn from_json(text: &str) -> Option<Self> {
        let mut state: Self = serde_json::from_str(text).ok()?;
        if !state.tree.is_valid()
            || !state.config.is_valid()
            || !state.has_valid_desktops()
            || !state.has_valid_monitors()
            || !rule::are_valid(&state.rules)
        {
            return None;
        }
        let (tree, desktops) = (&state.tree, &state.desktops);
        state.history.repair(|place| {
            let mut ids = desktops.iter().map(|desktop| desktop.id);
            ids.any(|id| id == place.desktop)
                && (place.node).is_none_or(|id| {
                    tree.desktop_of(id) == Some(place.desktop) && !tree.is_receptacle(id)
                })
        });
        for desktop in &mut state.desktops {
            let is_here = |id: &NodeId| state.tree.desktop_of(*id) == Some(desktop.id);
            let is_visible = |id: &NodeId| !state.tree.is_hidden(*id);
            desktop.focus = desktop.focus.filter(is_here).filter(is_visible);
        }
        for desktop in state.tree.desktops().collect::<Vec<_>>() {
            let is_active = state.is_active(desktop);
            for id in state.tree.on_desktop(desktop) {
                if let Some(node) = state.tree.get_mut(id) {
                    node.flags.sticky &= is_active;
                }
            }
        }
        state.repair_stack();
        for id in state.tree.desktops().collect::<Vec<_>>() {
            if state.desktop(id).focus.is_none() && state.choose(id).is_some() {
                state.refocus(id, None);
            }
        }
        Some(state)
    }

    /// Loads what the user says is a saved state. Any other object would do for
    /// `from_json`, which then has nothing but defaults.
    pub fn from_dump(text: &str) -> Option<Self> {
        let file: BTreeMap<String, IgnoredAny> = serde_json::from_str(text).ok()?;
        let parts = ["tree", "monitors", "desktops"];
        let is_dump = parts.iter().all(|&part| file.contains_key(part));
        is_dump.then(|| Self::from_json(text)).flatten()
    }

    fn has_valid_desktops(&self) -> bool {
        let ids: BTreeSet<_> = self.desktops.iter().map(|desktop| desktop.id).collect();
        let is_valid = |desktop: &Desktop| {
            i16::try_from(desktop.window_gap).is_ok()
                && desktop.border_width.is_none_or(is_border)
                && desktop.padding.is_valid()
        };
        ids.len() == self.desktops.len()
            && self.tree.desktops().all(|id| ids.contains(&id))
            && ids.iter().all(|id| (1..=self.last_desktop).contains(&id.0))
            && self.last_desktop <= u32::MAX / 2
            && self.desktops.iter().all(is_valid)
            && self.desktops.len() <= MAX_DESKTOPS
            && self.desktops.iter().all(|d| is_desktop_name(&d.name))
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    pub fn window_mut(&mut self, id: NodeId) -> Option<&mut Window> {
        self.tree.window_mut(id)
    }

    /// Whether there are already so many windows that no other can be added.
    pub fn is_full(&self) -> bool {
        self.tree.is_full()
    }

    /// Adds a window that has no wishes of its own.
    pub fn add_window(&mut self, window: Window) -> NodeId {
        self.open_window(window, Wishes::default())
    }

    /// Removes a window, or a receptacle.
    pub fn remove_window(&mut self, id: NodeId) {
        let Some(desktop) = self.tree.desktop_of(id) else {
            return;
        };
        if self.tree.children(id).is_some() {
            return;
        }
        self.note_removed(id, desktop);
        self.detach(desktop, id);
        self.forget(id);
        self.stack.retain(|&other| other != id);
        self.tree.drop_leaf(id);
        if self.desktop(desktop).focus.is_none() {
            self.refocus(desktop, None);
        }
        self.arrange();
    }

    /// Removes a node from the history.
    pub(crate) fn forget(&mut self, id: NodeId) {
        self.history.forget(|place| place.node == Some(id));
    }

    /// Finds a window from a saved state by river's identifier.
    pub fn find_window(&self, identifier: &str) -> Option<NodeId> {
        let mut windows = self.tree.windows();
        windows
            .find(|(_, w)| !w.identifier.is_empty() && w.identifier == identifier)
            .map(|(id, _)| id)
    }

    /// The closest window on screen towards `dir`. The most recently focused one
    /// wins a tie. An empty desktop looks from the edges of its monitor.
    pub(crate) fn neighbor(
        &self,
        from: Place,
        dir: Direction,
        fits: impl Fn(&Place) -> bool,
    ) -> Option<Place> {
        let origin = match from.node {
            Some(id) => self.tree.get(id).map(|_| self.frame(id))?,
            None => self.monitor(self.desktop(from.desktop).monitor).area,
        };
        let is_inside = |id| from.node.is_some_and(|from| self.tree.contains(from, id));
        let age = |id| {
            let mut history = self.history.newest_first();
            let position = history.position(|place| place.node == Some(id));
            position.unwrap_or(usize::MAX)
        };
        let covered = self.covered();
        let loosely = self.config.directional_focus_is_loose;
        self.leaves_on_screen()
            .filter(|&id| !is_inside(id) && !self.tree.is_hidden(id) && !covered.contains(&id))
            .map(|id| (id, self.frame(id)))
            .filter(|(_, frame)| origin.has_on_side(*frame, dir, loosely))
            .map(|(id, frame)| (id, (origin.boundary_distance(frame, dir), age(id))))
            .filter_map(|(id, rank)| Some((self.place_of(id).filter(&fits)?, rank)))
            .min_by_key(|&(_, rank)| rank)
            .map(|(place, _)| place)
    }

    pub fn apply(&mut self, command: Command) -> Result<Outcome, String> {
        let result = self.run(command);
        self.finish();
        result
    }

    /// Ends a command, see `lose_focus`.
    pub(crate) fn finish(&mut self) {
        if std::mem::take(&mut self.lost_focus) && self.focused().is_some() {
            self.refocus(self.shown(), None);
        }
    }

    fn run(&mut self, command: Command) -> Result<Outcome, String> {
        let mut outcome = Outcome {
            chose_focus: command.chooses_focus(),
            ..Outcome::default()
        };
        match command {
            Command::Node { target, actions } => {
                let from = self.here();
                let id = match &target {
                    Some(selector) => self.select(selector, from).ok_or_else(String::new)?.node,
                    None => from.node,
                };
                let mut changed = false;
                let mut result = Ok(());
                for action in &actions {
                    match self.act(id, from, action, &mut outcome.effect) {
                        Ok(change) => changed |= change,
                        Err(error) => {
                            result = Err(error);
                            break;
                        }
                    }
                }
                if changed {
                    self.arrange();
                }
                result?;
            }
            Command::Desktop { target, actions } => {
                let from = self.shown();
                let id = target.map_or(Ok(from), |s| self.find_desktop(&s, from))?;
                for action in actions {
                    self.act_on_desktop(id, from, action)?;
                }
            }
            Command::Scratchpad(pattern) => {
                outcome.chose_focus = self.toggle_scratchpad(&pattern)?;
            }
            Command::Rule(action) => outcome.reply = self.act_on_rules(action)?,
            Command::Monitor { target, actions } => {
                let from = self.focused_monitor;
                let id = target.map_or(Ok(from), |s| self.find_monitor(&s, from))?;
                for action in actions {
                    self.act_on_monitor(id, from, action)?;
                }
            }
            Command::QueryTree(target) => {
                let is_monitor = matches!(target, Target::Everything | Target::Monitor(_));
                let query = Query::about(target);
                let (desktops, node) = self.query(&query)?;
                let tree = match (node, desktops.as_slice()) {
                    (Some(id), _) => self.describe(id),
                    (None, [id]) if !is_monitor => self.describe_desktop(self.desktop(*id)),
                    _ => {
                        let monitors = self.query_monitors(&query)?;
                        let id = monitors.first().ok_or_else(String::new)?;
                        self.describe_monitor(self.monitor(*id))
                    }
                };
                outcome.reply = format!("{tree}\n");
            }
            Command::QueryPlacements => {
                outcome.reply = format!("{}\n", self.describe_placements());
            }
            Command::QueryNodes(query) => {
                let ids = self.query_nodes(&query)?;
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &format!("0x{:08X}\n", id.0);
                }
            }
            Command::QueryDesktops { query, names } => {
                let (ids, _) = self.query(&query)?;
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &if names {
                        format!("{}\n", self.desktop(id).name)
                    } else {
                        format!("0x{:08X}\n", id.0)
                    };
                }
            }
            Command::QueryMonitors { query, names } => {
                let ids = self.query_monitors(&query)?;
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &if names {
                        format!("{}\n", self.monitor(id).name)
                    } else {
                        format!("0x{:08X}\n", id.0)
                    };
                }
            }
            Command::GetConfig(scope, name) => {
                outcome.reply = self.setting(&scope, name)? + "\n";
            }
            Command::RecordHistory(record) => self.history.paused = !record,
            Command::SetConfig(scope, key) => {
                match key {
                    ConfigKey::BorderWidth(v) => self.set_border(&scope, v)?,
                    ConfigKey::Padding(side, v) => self.set_padding(&scope, side, v)?,
                    ConfigKey::MonoclePadding(side, v) => {
                        self.config.monocle_padding.set(side, v);
                    }
                    ConfigKey::BorderlessSingleton(v) => self.config.borderless_singleton = v,
                    ConfigKey::SingleMonocle(v) => self.config.single_monocle = v,
                    ConfigKey::CenterPseudoTiled(v) => self.config.center_pseudo_tiled = v,
                    ConfigKey::AutomaticScheme(v) => self.config.automatic_scheme = v,
                    ConfigKey::InitialPolarity(v) => self.config.new_comes_first = v,
                    ConfigKey::RemovalAdjustment(v) => self.config.removal_adjustment = v,
                    ConfigKey::DirectionalFocusTightness(v) => {
                        self.config.directional_focus_is_loose = v;
                    }
                    ConfigKey::ClickToFocus(v) => self.config.click_to_focus = v,
                    ConfigKey::StatusPrefix(v) => self.config.status_prefix = v,
                    ConfigKey::WindowGap(v) => self.set_gap(&scope, v)?,
                    ConfigKey::SplitRatio(v) => self.config.split_ratio = v,
                    ConfigKey::NormalBorderColor(v) => self.config.normal_border_color = v,
                    ConfigKey::FocusedBorderColor(v) => self.config.focused_border_color = v,
                    ConfigKey::ActiveBorderColor(v) => self.config.active_border_color = v,
                    ConfigKey::BorderlessMonocle(v) => self.config.borderless_monocle = v,
                    ConfigKey::GaplessMonocle(v) => self.config.gapless_monocle = v,
                    ConfigKey::LoneWindowMaxWidth(v) => self.config.lone_window_max_width = v,
                    ConfigKey::TabHeight(v) => self.config.tab_height = v,
                    ConfigKey::AnimationDuration(v) => self.config.animation_duration = v,
                    ConfigKey::PreselFeedback(v) => self.config.presel_feedback = v,
                    ConfigKey::PreselFeedbackColor(v) => self.config.presel_feedback_color = v,
                    ConfigKey::FocusFollowsPointer(v) => self.config.focus_follows_pointer = v,
                    ConfigKey::PointerModifier(v) => self.config.pointer_modifier = v,
                    ConfigKey::PointerAction(button, v) => self.config.pointer_actions[button] = v,
                }
                self.arrange();
            }
            Command::Subscribe { topics, count } => {
                if topics.has_events() {
                    self.watch();
                }
                outcome.effect = Some(Effect::Subscribe { topics, count });
            }
            Command::GetReport => outcome.reply = self.report(),
            Command::Dump => outcome.reply = self.to_json()? + "\n",
            Command::Load(file) => outcome.effect = Some(Effect::Load(file)),
            Command::Restart => outcome.effect = Some(Effect::Restart),
            Command::Quit => outcome.effect = Some(Effect::Quit),
        }
        Ok(outcome)
    }
}
