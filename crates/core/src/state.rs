//! Everything zwm knows, and the one place where it changes.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Axis, Command, ConfigKey, Direction, Effect, Kind, NodeAction, NodeId, Outcome, Rect, Tree,
    Window,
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

/// Defaults are bspwm's.
#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    tree: Tree,
    config: Config,
    /// Not saved. The compositor reports it again.
    #[serde(skip)]
    area: Rect,
    /// Focused windows, most recent last. The last one has the focus.
    history: Vec<NodeId>,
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
        for id in std::mem::take(&mut state.history) {
            state.focus(id);
        }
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

    pub fn focused(&self) -> Option<NodeId> {
        self.history.last().copied()
    }

    pub fn focus(&mut self, id: NodeId) {
        if self.tree.window(id).is_some() {
            self.history.retain(|&other| other != id);
            self.history.push(id);
        }
    }

    pub fn set_area(&mut self, area: Rect) {
        self.area = area;
        self.arrange();
    }

    /// Adds a window next to the focused one, and focuses it.
    pub fn add_window(&mut self, window: Window) -> NodeId {
        let id = self
            .tree
            .insert(window, self.focused(), self.config.split_ratio);
        self.arrange();
        self.focus(id);
        id
    }

    pub fn remove_window(&mut self, id: NodeId) {
        self.tree.remove(id);
        self.history.retain(|&other| other != id);
        self.focus_something();
        self.arrange();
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
        if self.history.is_empty() {
            self.history.extend(self.tree.leaves().first());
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

    pub fn placements(&self) -> Vec<Placement> {
        let border = self.config.border_width;
        let bleed = self.config.window_gap + 2 * border;
        self.tree
            .leaves()
            .into_iter()
            .map(|node| {
                let cell = self.tree.get(node).map_or(Rect::default(), |n| n.rect);
                Placement {
                    node,
                    content: Rect::new(
                        cell.x + border,
                        cell.y + border,
                        (cell.width - bleed).max(1),
                        (cell.height - bleed).max(1),
                    ),
                    border,
                    color: if self.focused() == Some(node) {
                        self.config.focused_border_color
                    } else {
                        self.config.normal_border_color
                    },
                }
            })
            .collect()
    }

    /// The closest window towards `dir`. The most recently focused one wins a tie.
    fn neighbor(&self, from: NodeId, dir: Direction) -> Option<NodeId> {
        // bspwm measures from the corner of the border, but with the size of the
        // content. That decides which window wins when two are nearly level.
        let frames: Vec<_> = self
            .placements()
            .iter()
            .map(|p| {
                let Rect {
                    x,
                    y,
                    width,
                    height,
                } = p.content;
                (p.node, Rect::new(x - p.border, y - p.border, width, height))
            })
            .collect();
        let origin = frames.iter().find(|(id, _)| *id == from)?.1;
        let age = |id| {
            self.history
                .iter()
                .rev()
                .position(|&other| other == id)
                .unwrap_or(usize::MAX)
        };
        frames
            .iter()
            .filter(|(id, rect)| *id != from && origin.has_on_side(*rect, dir))
            .min_by_key(|(id, rect)| (origin.boundary_distance(*rect, dir), age(*id)))
            .map(|(id, _)| *id)
    }

    pub fn apply(&mut self, command: Command) -> Result<Outcome, String> {
        let mut outcome = Outcome::default();
        match command {
            Command::Node(action) => {
                // bspc reports a selector that matches nothing with an empty failure.
                let node = self.focused().ok_or_else(String::new)?;
                match action {
                    NodeAction::Focus(dir) => {
                        let target = self.neighbor(node, dir).ok_or_else(String::new)?;
                        self.focus(target);
                    }
                    NodeAction::Swap(dir) => {
                        let target = self.neighbor(node, dir).ok_or_else(String::new)?;
                        if !self.tree.swap(node, target) {
                            return Err(String::new());
                        }
                        self.arrange();
                    }
                    NodeAction::Close => outcome.effect = Some(Effect::Close(node)),
                }
            }
            Command::QueryTree => {
                outcome.reply = format!(
                    "{}\n",
                    json!({
                        "focusedNodeId": self.focused().map_or(0, |id| id.0),
                        "root": self.tree.root().map(|id| self.describe(id)),
                    })
                );
            }
            Command::QueryNodes => {
                let ids = self.tree.ids();
                if ids.is_empty() {
                    return Err(String::new());
                }
                for id in ids {
                    outcome.reply += &format!("0x{:08X}\n", id.0);
                }
            }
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
        match &node.kind {
            Kind::Leaf(window) => json!({
                "id": id.0,
                "rectangle": node.rect,
                "client": {
                    "className": window.app_id,
                    "instanceName": window.app_id,
                    "title": window.title,
                    "identifier": window.identifier,
                },
            }),
            Kind::Split {
                axis,
                ratio,
                first,
                second,
            } => json!({
                "id": id.0,
                "splitType": match axis {
                    Axis::Vertical => "vertical",
                    Axis::Horizontal => "horizontal",
                },
                "splitRatio": ratio,
                "rectangle": node.rect,
                "firstChild": self.describe(*first),
                "secondChild": self.describe(*second),
                "client": null,
            }),
        }
    }
}
