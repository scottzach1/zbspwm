//! Window management logic, with no Wayland, sockets or clocks.

#![forbid(unsafe_code)]

mod command;
mod geometry;
mod state;
mod tree;

pub use command::{Command, ConfigKey, Effect, NodeAction, Outcome};
pub use geometry::{Direction, Rect};
pub use state::{Color, Config, Placement, State};
pub use tree::{Axis, Kind, Node, NodeId, Tree, Window};
