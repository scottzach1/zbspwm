//! Everything zbspwm knows, and the one place where it changes.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::config::is_border;
use crate::desktop::MAX_DESKTOPS;
use crate::event::{Id, Watch};
use crate::history::History;
use crate::names::is_name;
use crate::rule;
use crate::{
    Command, Config, Desktop, DesktopId, Direction, Effect, Monitor, MonitorId, NodeId, Outcome,
    Place, Rule, Tree, Window, Wishes,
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
            && self.desktops.iter().all(|d| is_name(&d.name))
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
                outcome.effect = self.act_on_node(target.as_ref(), &actions)?;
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
                outcome.reply = format!("{}\n", self.describe_target(target)?);
            }
            Command::QueryPlacements => {
                outcome.reply = format!("{}\n", self.describe_placements());
            }
            Command::QueryNodes(query) => {
                let ids = self.query_nodes(&query)?;
                outcome.reply = lines(ids.iter().map(|id| Id(id.0).to_string()))?;
            }
            Command::QueryDesktops { query, names } => {
                let (ids, _) = self.query(&query)?;
                outcome.reply = lines(ids.iter().map(|&id| match names {
                    true => self.desktop(id).name.clone(),
                    false => Id(id.0).to_string(),
                }))?;
            }
            Command::QueryMonitors { query, names } => {
                let ids = self.query_monitors(&query)?;
                outcome.reply = lines(ids.iter().map(|&id| match names {
                    true => self.monitor(id).name.clone(),
                    false => Id(id.0).to_string(),
                }))?;
            }
            Command::GetConfig(scope, name) => {
                outcome.reply = self.setting(&scope, name)? + "\n";
            }
            Command::RecordHistory(record) => self.history.paused = !record,
            Command::SetConfig(scope, key) => {
                self.set(&scope, key)?;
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
            Command::Log(detailed) => outcome.effect = Some(Effect::Log(detailed)),
            Command::Restart => outcome.effect = Some(Effect::Restart),
            Command::Quit => outcome.effect = Some(Effect::Quit),
        }
        Ok(outcome)
    }
}

/// The reply to a query, which fails if there is nothing to tell.
fn lines(items: impl Iterator<Item = String>) -> Result<String, String> {
    let reply: String = items.map(|item| item + "\n").collect();
    if reply.is_empty() {
        return Err(reply);
    }
    Ok(reply)
}
