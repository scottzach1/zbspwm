//! The values that some settings can have.

use serde::{Deserialize, Serialize};

use crate::Rect;
use crate::pointer::{find, name};

/// Where a new window goes without a preselection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    /// Cuts the longest side of the focused one.
    #[default]
    LongestSide,
    /// Cuts the other way than the split above.
    Alternate,
    /// Takes the place of the focused one and its brother, and turns those.
    Spiral,
}

impl Scheme {
    const NAMES: [(&str, Self); 3] = [
        ("longest_side", Self::LongestSide),
        ("alternate", Self::Alternate),
        ("spiral", Self::Spiral),
    ];

    pub(crate) fn parse(text: &str) -> Option<Self> {
        find(&Self::NAMES, text)
    }

    pub(crate) fn name(self) -> &'static str {
        name(&Self::NAMES, self)
    }
}

/// A side of a monitor or desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    const NAMES: [(&str, Self); 4] = [
        ("top", Self::Top),
        ("right", Self::Right),
        ("bottom", Self::Bottom),
        ("left", Self::Left),
    ];

    pub(crate) fn parse(text: &str) -> Option<Self> {
        find(&Self::NAMES, text)
    }
}

/// Room that stays empty at the sides, or is added to them if it is negative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Padding {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

impl Padding {
    pub(crate) fn get(self, side: Side) -> i32 {
        match side {
            Side::Top => self.top,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
            Side::Left => self.left,
        }
    }

    pub(crate) fn set(&mut self, side: Side, value: i32) {
        *match side {
            Side::Top => &mut self.top,
            Side::Right => &mut self.right,
            Side::Bottom => &mut self.bottom,
            Side::Left => &mut self.left,
        } = value;
    }

    /// What it leaves of a rectangle.
    pub(crate) fn inside(self, rect: Rect) -> Rect {
        Rect {
            x: rect.x + self.left,
            y: rect.y + self.top,
            width: rect.width - self.left - self.right,
            height: rect.height - self.top - self.bottom,
        }
    }

    pub(crate) fn is_valid(&self) -> bool {
        let sides = [self.top, self.right, self.bottom, self.left];
        sides.into_iter().all(|side| i16::try_from(side).is_ok())
    }
}
