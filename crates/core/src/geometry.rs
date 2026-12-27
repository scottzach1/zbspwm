//! Rectangles and directional search, ported from bspwm's `geometry.c`.

use serde::{Deserialize, Serialize};

use crate::names::Named;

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

impl Named for Direction {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("west", Self::West),
        ("south", Self::South),
        ("north", Self::North),
        ("east", Self::East),
    ];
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
    /// Loosely, it does not have to reach further than this one there.
    pub(crate) fn has_on_side(self, other: Rect, dir: Direction, loosely: bool) -> bool {
        let beyond = match dir {
            Direction::North if loosely => other.y <= self.max_y(),
            Direction::West if loosely => other.x <= self.max_x(),
            Direction::South if loosely => other.max_y() >= self.y,
            Direction::East if loosely => other.max_x() >= self.x,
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

    /// The same place in another area. What sticks out goes on sticking out.
    pub(crate) fn adapted(self, from: Self, to: Self) -> Self {
        let axis = |start: i32, size: i32, from: (i32, i32), to: (i32, i32)| {
            let before = (from.0 - start).max(0);
            let after = (start + size - from.0 - from.1).max(0);
            let inside = size - before - after;
            let distance = i64::from(start + before - from.0) * i64::from(to.1 - inside);
            let room = i64::from(from.1 - inside);
            let moved = distance.checked_div(room).unwrap_or(0);
            to.0 + moved as i32 - before
        };
        let (x, width) = ((from.x, from.width), (to.x, to.width));
        let (y, height) = ((from.y, from.height), (to.y, to.height));
        Self {
            x: axis(self.x, self.width, x, width),
            y: axis(self.y, self.height, y, height),
            ..self
        }
    }

    pub(crate) fn middle(self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    pub(crate) fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    /// Distance between the facing edges of two rectangles.
    pub(crate) fn boundary_distance(self, other: Rect, dir: Direction) -> u32 {
        match dir {
            Direction::North => other.max_y().abs_diff(self.y),
            Direction::West => other.max_x().abs_diff(self.x),
            Direction::South => other.y.abs_diff(self.max_y()),
            Direction::East => other.x.abs_diff(self.max_x()),
        }
    }
}
