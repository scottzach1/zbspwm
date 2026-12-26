//! Window management logic, with no Wayland, sockets or clocks.

#![forbid(unsafe_code)]

mod command;
mod desktop;
mod event;
mod geometry;
mod history;
mod monitor;
mod pointer;
mod rule;
mod selector;
mod settings;
mod state;
mod tree;

pub use command::{
    Command, ConfigKey, ConfigName, Effect, Flag, NodeAction, Outcome, Query, Scope, Target,
};
pub use desktop::{Desktop, DesktopAction, DesktopFilter, DesktopSelector, Layout, MonitorAction};
pub use event::{Event, Topics};
pub use geometry::{Direction, Rect};
pub use history::Place;
pub use monitor::{Monitor, MonitorFilter, MonitorId, MonitorSelector, Screen};
pub use pointer::{Drag, Modifier, PointerAction};
pub use rule::{Rule, RuleAction, Wishes};
pub use selector::{Filter, Selector};
pub use settings::{Padding, Scheme, Side};
pub use state::{Color, Config, MAX_SAVED, Placement, State};
pub use tree::{
    Axis, DesktopId, Flags, Kind, Layer, MAX_WINDOWS, Mode, Node, NodeId, Presel, Shape, Tree,
    Window,
};
