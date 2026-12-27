//! Reads `sxhkdrc` and finds the command for a key. Follows sxhkd's own code.

#![warn(unreachable_pub)]

mod chain;
mod config;
mod expand;

pub use chain::Hotkeys;
pub use config::{Chord, Hotkey, Key, parse};
