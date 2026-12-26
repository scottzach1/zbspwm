//! Rectangles and directional search, ported from bspwm's `geometry.c`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    West,
    South,
    North,
    East,
}

impl Rect {
    /// Whether it is within what bspwm allows for a window.
    pub(crate) fn is_valid_window(self) -> bool {
        let position = i32::from(i16::MIN)..=i32::from(i16::MAX);
        let size = 1..=i32::from(i16::MAX);
        [self.x, self.y].iter().all(|v| position.contains(v))
            && [self.width, self.height].iter().all(|v| size.contains(v))
    }

    /// The closest one within what bspwm allows for a window.
    pub(crate) fn clamp_to_window(self) -> Self {
        let position = |v: i32| v.clamp(i16::MIN.into(), i16::MAX.into());
        let size = |v: i32| v.clamp(1, i16::MAX.into());
        Self {
            x: position(self.x),
            y: position(self.y),
            width: size(self.width),
            height: size(self.height),
        }
    }

    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn max_x(self) -> i32 {
        self.x + self.width - 1
    }

    fn max_y(self) -> i32 {
        self.y + self.height - 1
    }

    /// Whether `other` lies towards `dir` and shares some of the facing edge.
    /// This is bspwm's default, `directional_focus_tightness high`.
    pub fn has_on_side(self, other: Rect, dir: Direction) -> bool {
        let beyond = match dir {
            Direction::North => other.y < self.y,
            Direction::West => other.x < self.x,
            Direction::South => other.max_y() > self.max_y(),
            Direction::East => other.max_x() > self.max_x(),
        };
        let overlaps = match dir {
            Direction::North | Direction::South => {
                other.x <= self.max_x() && other.max_x() >= self.x
            }
            Direction::West | Direction::East => other.y <= self.max_y() && other.max_y() >= self.y,
        };
        beyond && overlaps
    }

    /// Distance between the facing edges of two rectangles.
    pub fn boundary_distance(self, other: Rect, dir: Direction) -> u32 {
        match dir {
            Direction::North => other.max_y().abs_diff(self.y),
            Direction::West => other.max_x().abs_diff(self.x),
            Direction::South => other.y.abs_diff(self.max_y()),
            Direction::East => other.x.abs_diff(self.max_x()),
        }
    }
}
