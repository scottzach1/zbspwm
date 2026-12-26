//! Everything zbspwm knows, and the one place where it changes.

use std::cell::Cell;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Axis, Command, ConfigKey, ConfigName, Direction, Effect, Filter, Kind, NodeAction, NodeId,
    Outcome, Presel, Query, Rect, Target, Tree, Window,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    /// Parses `#rrggbb`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        Some(Self { r, g, b })
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// Defaults are bspwm's.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub border_width: i32,
    pub window_gap: i32,
    pub split_ratio: f64,
    pub normal_border_color: Color,
    pub focused_border_color: Color,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            border_width: 1,
            window_gap: 6,
            split_ratio: 0.5,
            normal_border_color: Color {
                r: 0x30,
                g: 0x30,
                b: 0x2f,
            },
            focused_border_color: Color {
                r: 0x81,
                g: 0x7f,
                b: 0x7f,
            },
        }
    }
}

/// Where a window goes on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub node: NodeId,
    /// The window's content. Borders go around it.
    pub content: Rect,
    pub border: i32,
    pub color: Color,
}

/// An older zbspwm may have saved it, so what is missing gets its default.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    tree: Tree,
    config: Config,
    /// Not saved. The compositor reports it again.
    #[serde(skip)]
    area: Rect,
    /// A window, or a split with everything below it.
    focus: Option<NodeId>,
    /// Nodes that had the focus, most recent last.
    history: Vec<NodeId>,
    /// Set by `bspc wm -h off`, to walk through the history without changing it.
    history_paused: bool,
    /// Where that walk is.
    needle: Cell<Option<NodeId>>,
}

impl Config {
    fn is_valid(&self) -> bool {
        (0..=i32::from(u16::MAX)).contains(&self.border_width)
            && i16::try_from(self.window_gap).is_ok()
            && self.split_ratio > 0.0
            && self.split_ratio < 1.0
    }
}

impl State {
    /// Loads a saved state, or nothing if it is damaged. Call `set_area` before
    /// using the layout.
    pub fn from_json(text: &str) -> Option<Self> {
        let mut state: Self = serde_json::from_str(text).ok()?;
        if !state.tree.is_valid() || !state.config.is_valid() {
            return None;
        }
        let exists = |id: &NodeId| state.tree.get(*id).is_some();
        state.focus = state.focus.filter(exists);
        let mut history: Vec<_> = state.history.iter().copied().filter(exists).collect();
        let mut seen = std::collections::BTreeSet::new();
        history.reverse();
        history.retain(|&id| seen.insert(id));
        history.reverse();
        state.history = history;
        let needle = state.needle.get();
        let needle = needle.filter(|id| state.history.contains(id));
        state.needle.set(needle);
        state.focus_something();
        Some(state)
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    pub fn window_mut(&mut self, id: NodeId) -> Option<&mut Window> {
        self.tree.window_mut(id)
    }

    /// The focused node, which can be a split.
    pub fn focused(&self) -> Option<NodeId> {
        self.focus
    }

    pub(crate) fn history(&self) -> &[NodeId] {
        &self.history
    }

    pub fn focus(&mut self, id: NodeId) {
        if self.tree.get(id).is_none() {
            return;
        }
        self.focus = Some(id);
        if !self.history_paused {
            self.needle.set(None);
            self.history.retain(|&other| other != id);
            self.history.push(id);
        }
    }

    /// Finds an earlier or later node in the focus history.
    pub(crate) fn recall(
        &self,
        from: Option<NodeId>,
        older: bool,
        filter: &Filter,
    ) -> Option<NodeId> {
        if !self.history_paused {
            self.needle.set(None);
        }
        let needle = self.needle.get();
        let start = needle.and_then(|id| self.history.iter().position(|&other| other == id));
        let start = start.or(self.history.len().checked_sub(1))?;
        let fits = |id: &NodeId| Some(*id) != from && self.matches(*id, from, filter);
        let found = if older {
            self.history[..=start].iter().rev().copied().find(fits)
        } else {
            self.history[start..].iter().copied().find(fits)
        };
        if self.history_paused {
            // As in bspwm, a failed search still sets where the next one starts.
            self.needle.set(found.or(Some(self.history[start])));
        }
        found
    }

    /// Removes a node that no longer exists from the history.
    fn forget(&mut self, id: NodeId) {
        let Some(position) = self.history.iter().position(|&other| other == id) else {
            return;
        };
        self.history.remove(position);
        if self.needle.get() == Some(id) {
            let before = position.checked_sub(1);
            self.needle.set(before.map(|before| self.history[before]));
        }
    }

    pub fn set_area(&mut self, area: Rect) {
        self.area = area;
        self.arrange();
    }

    /// Adds a window next to the focused one, and focuses it.
    pub fn add_window(&mut self, window: Window) -> NodeId {
        let id = self.tree.add_leaf(window);
        self.attach(id, self.focus);
        self.arrange();
        self.focus(id);
        id
    }

    pub fn remove_window(&mut self, id: NodeId) {
        if self.tree.window(id).is_none() {
            return;
        }
        self.detach(id);
        self.forget(id);
        self.tree.drop_leaf(id);
        self.focus_something();
        self.arrange();
    }

    fn detach(&mut self, id: NodeId) {
        let held_focus = self
            .focus
            .is_some_and(|focus| self.tree.contains(id, focus));
        let parent = self.tree.detach(id);
        if held_focus || (parent.is_some() && self.focus == parent) {
            self.focus = None;
        }
        if let Some(parent) = parent {
            self.forget(parent);
        }
    }

    fn attach(&mut self, id: NodeId, at: Option<NodeId>) {
        let at = at.or(self.tree.root()).map(|at| self.avoid_private(at));
        self.tree.attach(id, at, self.config.split_ratio);
    }

    /// Finds another place for a new window if `at` or its brother is private.
    /// Splits it so that it keeps its shape if there is none.
    fn avoid_private(&mut self, at: NodeId) -> NodeId {
        let chosen = |id| self.tree.get(id).is_some_and(|node| node.presel.is_some());
        let private = |id| self.tree.get(id).is_some_and(|node| node.flags.private);
        let near_private = |id| {
            let parent = self.tree.get(id).and_then(|node| node.parent);
            private(id) || parent.is_some_and(|p| self.tree.below(p).into_iter().any(private))
        };
        if chosen(at) || !near_private(at) {
            return at;
        }
        // The first of several equal ones, and none without an area.
        let biggest = |fits: &dyn Fn(NodeId) -> bool| {
            let leaves = self.tree.leaves().into_iter().rev();
            leaves
                .filter(|&id| fits(id) && self.area_of(id) > 0)
                .max_by_key(|&id| self.area_of(id))
        };
        let at = biggest(&|id| !chosen(id) && !near_private(id))
            .or_else(|| biggest(&|id| chosen(id) || !private(id)))
            .unwrap_or(at);
        if !chosen(at) && near_private(at) {
            let frame = self.frame(at);
            let dir = if frame.width >= frame.height {
                Direction::East
            } else {
                Direction::South
            };
            self.set_presel(at, Some(dir), None);
        }
        at
    }

    fn set_presel(&mut self, id: NodeId, dir: Option<Direction>, ratio: Option<f64>) {
        let ratio_setting = self.config.split_ratio;
        if let Some(node) = self.tree.get_mut(id) {
            let presel = node.presel.get_or_insert(Presel {
                dir: Direction::East,
                ratio: ratio_setting,
            });
            presel.dir = dir.unwrap_or(presel.dir);
            presel.ratio = ratio.unwrap_or(presel.ratio);
        }
    }

    /// Takes a node out of its place and inserts it next to another.
    fn move_to(&mut self, id: NodeId, to: NodeId) -> bool {
        let parent = self.tree.get(id).and_then(|node| node.parent);
        if parent == Some(to) || self.tree.contains(id, to) {
            return false;
        }
        let focus = self.focus;
        let held_focus = focus.is_some_and(|focus| self.tree.contains(id, focus));
        self.detach(id);
        self.attach(id, Some(to));
        for id in self.tree.below(id) {
            self.forget(id);
        }
        match focus {
            Some(focus) if held_focus => self.focus(focus),
            // The focused split is gone.
            _ if self.focus.is_none() => self.focus(id),
            _ => {}
        }
        self.arrange();
        true
    }

    /// Moves every window below a node to the next place, but not the focus.
    fn circulate(&mut self, top: NodeId, forward: bool) {
        let mut leaves = self.tree.leaves_below(top);
        if leaves.len() < 2 {
            return;
        }
        if forward {
            leaves.reverse();
        }
        let place = self.focus.and_then(|focus| {
            let parent = self.tree.get(focus)?.parent?;
            Some((parent, self.tree.children(parent)?.0 == focus))
        });
        for &other in &leaves[1..] {
            self.tree.swap(leaves[0], other);
        }
        // A later action of the same command can look for a neighbor.
        self.arrange();
        if let Some((parent, is_first)) = place
            && let Some((first, second)) = self.tree.children(parent)
        {
            let id = if is_first { first } else { second };
            if self.tree.window(id).is_some() {
                self.focus(id);
            }
        }
    }

    /// Finds a window from a saved state by river's identifier.
    pub fn find_window(&self, identifier: &str) -> Option<NodeId> {
        let same = |id: &NodeId| {
            let window = self.tree.window(*id);
            window.is_some_and(|w| !w.identifier.is_empty() && w.identifier == identifier)
        };
        self.tree.leaves().into_iter().find(same)
    }

    /// Makes sure that a window has the focus, if there is one.
    fn focus_something(&mut self) {
        if self.focus.is_none() {
            let recent = self.history.last().copied();
            if let Some(id) = recent.or(self.tree.leaves().first().copied()) {
                self.focus(id);
            }
        }
    }

    fn arrange(&mut self) {
        let gap = self.config.window_gap;
        let Rect {
            x,
            y,
            width,
            height,
        } = self.area;
        self.tree
            .layout(Rect::new(x + gap, y + gap, width - gap, height - gap));
    }

    /// The rectangle that bspwm measures with: from the corner of the border, but
    /// with the size of the content. That decides between nodes that are nearly
    /// level or equal.
    fn frame(&self, id: NodeId) -> Rect {
        let cell = self.tree.get(id).map_or(Rect::default(), |node| node.rect);
        let gap = self.config.window_gap;
        let (bleed, least) = if self.tree.window(id).is_some() {
            (gap + 2 * self.config.border_width, 1)
        } else {
            (gap, 0)
        };
        let (width, height) = (cell.width - bleed, cell.height - bleed);
        Rect::new(cell.x, cell.y, width.max(least), height.max(least))
    }

    pub(crate) fn area_of(&self, id: NodeId) -> i64 {
        let frame = self.frame(id);
        i64::from(frame.width) * i64::from(frame.height)
    }

    pub fn placements(&self) -> Vec<Placement> {
        let border = self.config.border_width;
        let place = |node| {
            let frame = self.frame(node);
            let focused = self
                .focus
                .is_some_and(|focus| self.tree.contains(focus, node));
            Placement {
                node,
                content: Rect {
                    x: frame.x + border,
                    y: frame.y + border,
                    ..frame
                },
                border,
                color: if focused {
                    self.config.focused_border_color
                } else {
                    self.config.normal_border_color
                },
            }
        };
        self.tree.leaves().into_iter().map(place).collect()
    }

    /// The closest window towards `dir`. The most recently focused one wins a tie.
    pub(crate) fn neighbor(
        &self,
        from: NodeId,
        dir: Direction,
        fits: impl Fn(&NodeId) -> bool,
    ) -> Option<NodeId> {
        self.tree.get(from)?;
        let origin = self.frame(from);
        let age = |id| {
            let mut history = self.history.iter().rev();
            history.position(|&other| other == id).unwrap_or(usize::MAX)
        };
        let leaves = self.tree.leaves().into_iter();
        leaves
            .filter(|&id| !self.tree.contains(from, id) && fits(&id))
            .map(|id| (id, self.frame(id)))
            .filter(|(_, frame)| origin.has_on_side(*frame, dir))
            .min_by_key(|&(id, frame)| (origin.boundary_distance(frame, dir), age(id)))
            .map(|(id, _)| id)
    }

    /// Runs one action. Returns whether the layout has to be worked out again.
    fn act(
        &mut self,
        id: NodeId,
        from: Option<NodeId>,
        action: &NodeAction,
        effect: &mut Option<Effect>,
    ) -> Result<bool, String> {
        // bspc reports what cannot be done with an empty failure.
        let find = |selector| self.select(selector, from).ok_or_else(String::new);
        match *action {
            NodeAction::Focus(ref selector) => {
                let to = selector.as_ref().map_or(Ok(id), find)?;
                self.focus(to);
                return Ok(false);
            }
            NodeAction::Swap(ref selector) => {
                let other = find(selector)?;
                if !self.tree.swap(id, other) {
                    return Err(String::new());
                }
                self.arrange();
                return Ok(false);
            }
            NodeAction::MoveTo(ref selector) => {
                let to = find(selector)?;
                return self
                    .move_to(id, to)
                    .then_some(false)
                    .ok_or_else(String::new);
            }
            NodeAction::Preselect { dir, toggle } => {
                let presel = self.tree.get(id).and_then(|node| node.presel);
                if toggle && presel.is_some_and(|presel| presel.dir == dir) {
                    self.cancel_presel(id);
                } else {
                    self.set_presel(id, Some(dir), None);
                }
                return Ok(false);
            }
            NodeAction::PreselectRatio(ratio) => {
                self.set_presel(id, None, Some(ratio));
                return Ok(false);
            }
            NodeAction::CancelPreselect => {
                self.cancel_presel(id);
                return Ok(false);
            }
            NodeAction::Resize {
                horizontal,
                vertical,
                dx,
                dy,
            } => {
                if !self.resize(id, [(horizontal, dx), (vertical, dy)]) {
                    return Err(String::new());
                }
                self.arrange();
                return Ok(false);
            }
            NodeAction::SetFlag(flag, value) => {
                if let Some(node) = self.tree.get_mut(id) {
                    let value = value.unwrap_or(!node.flags.has(flag));
                    node.flags.set(flag, value);
                }
                return Ok(false);
            }
            NodeAction::Close => {
                let locked = |id| self.tree.get(id).is_some_and(|node| node.flags.locked);
                if self.tree.below(id).into_iter().any(locked) {
                    return Err(String::new());
                }
                *effect = Some(Effect::Close(self.tree.leaves_below(id)));
                return Ok(false);
            }
            NodeAction::Split(axis) => self.tree.set_axis(id, axis),
            NodeAction::Ratio(ratio) => self.tree.set_ratio(id, ratio),
            NodeAction::AdjustRatio(change) => self.adjust_ratio(id, change.into())?,
            NodeAction::Flip(axis) => self.tree.flip(id, axis),
            NodeAction::Rotate(quarters) => self.tree.rotate(id, quarters),
            NodeAction::Equalize => self.tree.equalize(id, self.config.split_ratio),
            NodeAction::Balance => self.tree.balance(id),
            NodeAction::Circulate { forward } => self.circulate(id, forward),
        }
        Ok(true)
    }

    fn cancel_presel(&mut self, id: NodeId) {
        if let Some(node) = self.tree.get_mut(id) {
            node.presel = None;
        }
    }

    fn adjust_ratio(&mut self, id: NodeId, change: f64) -> Result<(), String> {
        // Windows have no ratio.
        let (Some(ratio), Some(axis)) = (self.tree.ratio(id), self.tree.axis(id)) else {
            return Ok(());
        };
        let rect = self.tree.get(id).map_or(Rect::default(), |node| node.rect);
        let length = f64::from(match axis {
            Axis::Horizontal => rect.height,
            Axis::Vertical => rect.width,
        });
        let ratio = if change > -1.0 && change < 1.0 {
            ratio + change
        } else {
            (length * ratio + change) / length
        };
        if ratio > 0.0 && ratio < 1.0 {
            self.tree.set_ratio(id, ratio);
            Ok(())
        } else {
            Err(String::new())
        }
    }

    /// Moves sides of a window by a distance. Returns false if none can move.
    fn resize(&mut self, id: NodeId, sides: [(Option<Direction>, i32); 2]) -> bool {
        if self.tree.window(id).is_none() {
            return false;
        }
        let fences = sides.map(|(side, distance)| {
            let fence = side.and_then(|side| self.tree.fence(id, side));
            fence.map(|fence| (fence, distance))
        });
        for (fence, distance) in fences.into_iter().flatten() {
            let rect = self.tree.get(fence).map_or(Rect::default(), |n| n.rect);
            let length = match self.tree.axis(fence) {
                Some(Axis::Horizontal) => rect.height,
                _ => rect.width,
            };
            if let Some(ratio) = self.tree.ratio(fence)
                && length > 0
            {
                let ratio = ratio + f64::from(distance) / f64::from(length);
                self.tree.move_fence(fence, ratio);
            }
        }
        fences != [None, None]
    }

    fn query(&self, query: &Query) -> Vec<NodeId> {
        let from = self.focus;
        let mut ids = match &query.target {
            Target::Everything => self.tree.ids(),
            Target::Focused => from.into_iter().collect(),
            Target::Node(selector) => self.select(selector, from).into_iter().collect(),
        };
        if let Some(filter) = &query.filter {
            ids.retain(|&id| self.matches(id, from, filter));
        }
        ids
    }

    fn setting(&self, name: ConfigName) -> String {
        let config = &self.config;
        match name {
            ConfigName::BorderWidth => config.border_width.to_string(),
            ConfigName::WindowGap => config.window_gap.to_string(),
            ConfigName::SplitRatio => format!("{:.6}", config.split_ratio),
            ConfigName::NormalBorderColor => config.normal_border_color.to_string(),
            ConfigName::FocusedBorderColor => config.focused_border_color.to_string(),
        }
    }

    pub fn apply(&mut self, command: Command) -> Result<Outcome, String> {
        let mut outcome = Outcome::default();
        match command {
            Command::Node { target, actions } => {
                let from = self.focus;
                let id = match &target {
                    Some(selector) => self.select(selector, from),
                    None => from,
                };
                let id = id.ok_or_else(String::new)?;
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
            Command::QueryTree(Target::Everything) => {
                outcome.reply = format!(
                    "{}\n",
                    json!({
                        "focusedNodeId": self.focus.map_or(0, |id| id.0),
                        "root": self.tree.root().map(|id| self.describe(id)),
                    })
                );
            }
            Command::QueryTree(target) => {
                let filter = None;
                let ids = self.query(&Query { target, filter });
                let id = ids.first().ok_or_else(String::new)?;
                outcome.reply = format!("{}\n", self.describe(*id));
            }
            Command::QueryNodes(query) => {
                let ids = self.query(&query);
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &format!("0x{:08X}\n", id.0);
                }
            }
            Command::GetConfig(name) => outcome.reply = self.setting(name) + "\n",
            Command::RecordHistory(record) => self.history_paused = !record,
            Command::SetConfig(key) => {
                match key {
                    ConfigKey::BorderWidth(v) => self.config.border_width = v,
                    ConfigKey::WindowGap(v) => self.config.window_gap = v,
                    ConfigKey::SplitRatio(v) => self.config.split_ratio = v,
                    ConfigKey::NormalBorderColor(v) => self.config.normal_border_color = v,
                    ConfigKey::FocusedBorderColor(v) => self.config.focused_border_color = v,
                }
                self.arrange();
            }
            Command::Restart => outcome.effect = Some(Effect::Restart),
            Command::Quit => outcome.effect = Some(Effect::Quit),
        }
        Ok(outcome)
    }

    /// A node in the shape of `bspc query -T`.
    fn describe(&self, id: NodeId) -> Value {
        let Some(node) = self.tree.get(id) else {
            return Value::Null;
        };
        let mut value = json!({
            "id": id.0,
            "rectangle": node.rect,
            "marked": node.flags.marked,
            "locked": node.flags.locked,
            "private": node.flags.private,
            "presel": node.presel.map(|presel| json!({
                "splitDir": presel.dir,
                "splitRatio": presel.ratio,
            })),
            "client": null,
            "firstChild": null,
            "secondChild": null,
        });
        match &node.kind {
            Kind::Leaf(window) => {
                value["client"] = json!({
                    "className": window.app_id,
                    "instanceName": window.app_id,
                    "title": window.title,
                    "identifier": window.identifier,
                });
            }
            Kind::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                value["splitType"] = json!(axis);
                value["splitRatio"] = json!(ratio);
                value["firstChild"] = self.describe(*first);
                value["secondChild"] = self.describe(*second);
            }
        }
        value
    }
}
