//! Window management logic, with no Wayland, sockets or clocks.

#![forbid(unsafe_code)]
#![warn(unreachable_pub)]

mod action;
mod command;
mod config;
mod desktop;
mod event;
mod focus;
mod geometry;
mod history;
mod monitor;
mod names;
mod placement;
mod pointer;
mod query;
mod relocate;
mod rule;
mod selector;
mod settings;
mod stack;
mod state;
mod tree;

pub use command::{
    Command, ConfigKey, ConfigName, Effect, Flag, NodeAction, Outcome, Query, Scope, Target,
};
pub use config::{Color, Config};
pub use desktop::{Desktop, DesktopAction, DesktopFilter, DesktopSelector, Layout};
pub use event::{Event, Topics};
pub use geometry::{Direction, Rect};
pub(crate) use history::Place;
pub use monitor::{Monitor, MonitorAction, MonitorFilter, MonitorId, MonitorSelector, Screen};
pub use placement::{Colored, Placement};
pub use pointer::{Drag, Modifier, PointerAction};
pub use rule::{Rule, RuleAction, Wishes};
pub use selector::{Filter, Selector};
pub use settings::{Padding, Scheme, Side};
pub use state::{MAX_SAVED, State};
pub use tree::{
    Axis, DesktopId, Flags, Kind, Layer, MAX_WINDOWS, Mode, Node, NodeId, Presel, Shape, Tree,
    Window,
};
