//! What the mouse does to windows, ported from bspwm's `pointer.c`.

use serde::{Deserialize, Serialize};

use crate::state::State;
use crate::{Direction, Mode, MonitorId, NodeId, Rect};

/// What a mouse button does together with the modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerAction {
    None,
    Focus,
    Move,
    /// Moves the nearest side.
    ResizeSide,
    /// Moves the two sides of the nearest corner.
    ResizeCorner,
}

impl PointerAction {
    const NAMES: [(&str, Self); 5] = [
        ("none", Self::None),
        ("focus", Self::Focus),
        ("move", Self::Move),
        ("resize_side", Self::ResizeSide),
        ("resize_corner", Self::ResizeCorner),
    ];

    pub(crate) fn parse(text: &str) -> Option<Self> {
        find(&Self::NAMES, text)
    }

    pub(crate) fn name(self) -> &'static str {
        name(&Self::NAMES, self)
    }
}

/// The value is the one that X11 and river use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u32)]
pub enum Modifier {
    Shift = 1,
    Control = 4,
    Mod1 = 8,
    Mod3 = 32,
    Mod4 = 64,
    Mod5 = 128,
}

impl Modifier {
    const NAMES: [(&str, Self); 6] = [
        ("shift", Self::Shift),
        ("control", Self::Control),
        ("mod1", Self::Mod1),
        ("mod3", Self::Mod3),
        ("mod4", Self::Mod4),
        ("mod5", Self::Mod5),
    ];

    pub(crate) fn parse(text: &str) -> Option<Self> {
        find(&Self::NAMES, text)
    }

    pub(crate) fn name(self) -> &'static str {
        name(&Self::NAMES, self)
    }
}

pub(crate) fn find<T: Copy>(names: &[(&str, T)], text: &str) -> Option<T> {
    names
        .iter()
        .find(|(name, _)| *name == text)
        .map(|&(_, value)| value)
}

pub(crate) fn name<T: PartialEq>(names: &[(&'static str, T)], value: T) -> &'static str {
    names
        .iter()
        .find(|(_, other)| *other == value)
        .map_or("", |(name, _)| name)
}

/// What happens to a window until the mouse button is released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    Move,
    /// Moves these sides, one of each axis at most.
    Resize {
        horizontal: Option<Direction>,
        vertical: Option<Direction>,
    },
}

impl State {
    /// Focuses the window that the pointer has moved onto, if the user wants that.
    /// Unlike with a click, a floating window stays below others.
    pub fn focus_with_pointer(&mut self, id: NodeId) {
        if self.config.focus_follows_pointer && self.focused() != Some(id) {
            self.keeps_order = true;
            self.focus(id);
            self.keeps_order = false;
            self.finish();
        }
    }

    /// Starts to move or resize a window from a position. Returns nothing if it is
    /// fullscreen or the action is another one.
    pub fn start_drag(&self, id: NodeId, action: PointerAction, at: (i32, i32)) -> Option<Drag> {
        self.tree.window(id)?;
        if self.tree.get(id)?.shape.mode == Mode::Fullscreen {
            return None;
        }
        let frame = self.frame(id);
        let (x, y) = (at.0 - frame.x, at.1 - frame.y);
        let (horizontal, vertical) = match action {
            PointerAction::None | PointerAction::Focus => return None,
            PointerAction::Move => return Some(Drag::Move),
            // The diagonals divide the window into a part for each side.
            PointerAction::ResizeSide => {
                let falling = f64::from(y) * f64::from(frame.width) / f64::from(frame.height);
                let rising = f64::from(frame.width) - falling;
                let x = f64::from(x);
                match (x < falling, x < rising) {
                    (true, true) => (Some(Direction::West), None),
                    (true, false) => (None, Some(Direction::South)),
                    (false, true) => (None, Some(Direction::North)),
                    (false, false) => (Some(Direction::East), None),
                }
            }
            PointerAction::ResizeCorner => {
                let is_right = x > frame.width / 2;
                let is_low = y > frame.height / 2;
                (
                    Some(if is_right {
                        Direction::East
                    } else {
                        Direction::West
                    }),
                    Some(if is_low {
                        Direction::South
                    } else {
                        Direction::North
                    }),
                )
            }
        };
        Some(Drag::Resize {
            horizontal,
            vertical,
        })
    }

    /// Whether the window stays with the pointer on the way. A tiled one that moves
    /// changes places with others instead.
    pub fn follows_pointer(&self, id: NodeId, drag: Drag) -> bool {
        let is_tiled = self.tree.get(id).is_some_and(|node| node.shape.is_tiled());
        drag != Drag::Move || !is_tiled
    }

    /// Goes on with it after the pointer has moved by a distance to a position. Does
    /// nothing if the window has left the screen in the meantime.
    pub fn drag(&mut self, id: NodeId, drag: Drag, (dx, dy): (i32, i32), at: (i32, i32)) {
        if !self.is_on_screen(id) {
            return;
        }
        let shape = self.tree.get(id).map(|node| node.shape).unwrap_or_default();
        match drag {
            Drag::Move if shape.is_tiled() => {
                let is_tiled = |id: &NodeId| {
                    let node = self.tree.get(*id);
                    node.is_some_and(|node| node.shape.is_tiled())
                };
                let other = self.window_at(at).filter(|&other| other != id);
                match other {
                    Some(other) if self.monitor_of(other) == self.monitor_of(id) => {
                        if is_tiled(&other) {
                            self.swap(id, other, false);
                        }
                    }
                    _ => {
                        if let Some(to) = self.monitor_at(at.0, at.1) {
                            self.carry_to(id, to);
                        }
                    }
                }
            }
            Drag::Move => {
                if let Some(rect) = shape.floating.filter(|_| shape.mode == Mode::Floating) {
                    let (x, y) = (rect.x.saturating_add(dx), rect.y.saturating_add(dy));
                    self.set_floating(id, Rect { x, y, ..rect });
                    self.carry_to(id, self.monitor_near(Rect { x, y, ..rect }));
                }
            }
            Drag::Resize {
                horizontal,
                vertical,
            } => {
                self.resize(id, [(horizontal, dx), (vertical, dy)]);
                self.arrange();
            }
        }
        self.finish();
    }

    /// Gives a window to a monitor, and keeps the focus on it.
    fn carry_to(&mut self, id: NodeId, to: MonitorId) {
        if self.monitor_of(id) != Some(to) {
            let had_focus = self.focused() == Some(id);
            self.transfer(id, self.place_on(to), true);
            if had_focus {
                self.focus(id);
            }
        }
    }

    /// The highest window at a position, including its border.
    fn window_at(&self, (x, y): (i32, i32)) -> Option<NodeId> {
        let placements = self.placements().into_iter().rev();
        let mut hit = placements.filter(|placement| {
            let (rect, border) = (placement.content, placement.border);
            (rect.x - border..rect.x + rect.width + border).contains(&x)
                && (rect.y - border..rect.y + rect.height + border).contains(&y)
        });
        hit.next().map(|placement| placement.node)
    }
}
