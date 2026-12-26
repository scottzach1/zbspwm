//! Window management logic, with no Wayland, sockets or clocks.

#![forbid(unsafe_code)]

mod command;
mod desktop;
mod geometry;
mod history;
mod pointer;
mod rule;
mod selector;
mod state;
mod tree;

pub use command::{
    Command, ConfigKey, ConfigName, Effect, Flag, NodeAction, Outcome, Query, Target,
};
pub use desktop::{Desktop, DesktopAction, DesktopFilter, DesktopSelector, Layout, MonitorAction};
pub use geometry::{Direction, Rect};
pub use history::Place;
pub use pointer::{Drag, Modifier, PointerAction};
pub use rule::{Rule, RuleAction, Wishes};
pub use selector::{Filter, Selector};
pub use state::{Color, Config, MAX_SAVED, Placement, State};
pub use tree::{
    Axis, DesktopId, Flags, Kind, MAX_WINDOWS, Mode, Node, NodeId, Presel, Shape, Tree, Window,
};
