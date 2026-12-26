//! Parsing of `bspc` commands. Only what the prototype needs so far.

use crate::{Color, Direction};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Applied to the focused node.
    Node(NodeAction),
    QueryTree,
    QueryNodes,
    SetConfig(ConfigKey),
    Restart,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeAction {
    Focus(Direction),
    Swap(Direction),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConfigKey {
    BorderWidth(i32),
    WindowGap(i32),
    SplitRatio(f64),
    NormalBorderColor(Color),
    FocusedBorderColor(Color),
}

/// Work the caller has to do, because it reaches outside the core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Close(crate::NodeId),
    Restart,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub reply: String,
    pub effect: Option<Effect>,
}

fn direction(word: &str) -> Result<Direction, String> {
    Ok(match word {
        "west" => Direction::West,
        "south" => Direction::South,
        "north" => Direction::North,
        "east" => Direction::East,
        _ => return Err(format!("Invalid direction: '{word}'.\n")),
    })
}

fn number<T: std::str::FromStr>(key: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("config: {key}: Invalid value: '{value}'.\n"))
}

fn size(key: &str, value: &str) -> Result<i32, String> {
    Ok(i32::from(number::<u16>(key, value)?))
}

fn config(key: &str, value: &str) -> Result<ConfigKey, String> {
    let color =
        || Color::parse(value).ok_or_else(|| format!("config: {key}: Invalid value: '{value}'.\n"));
    Ok(match key {
        "border_width" => ConfigKey::BorderWidth(size(key, value)?),
        "window_gap" => ConfigKey::WindowGap(number::<i16>(key, value)?.into()),
        "split_ratio" => match number::<f64>(key, value)? {
            ratio if ratio > 0.0 && ratio < 1.0 => ConfigKey::SplitRatio(ratio),
            _ => return Err(format!("config: {key}: Invalid value: '{value}'.\n")),
        },
        "normal_border_color" => ConfigKey::NormalBorderColor(color()?),
        "focused_border_color" => ConfigKey::FocusedBorderColor(color()?),
        _ => return Err(format!("config: Unknown setting: '{key}'.\n")),
    })
}

impl Command {
    /// Parses the arguments that follow `bspc`.
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        Ok(match args {
            ["node", "-f" | "--focus", dir] => Self::Node(NodeAction::Focus(direction(dir)?)),
            ["node", "-s" | "--swap", dir] => Self::Node(NodeAction::Swap(direction(dir)?)),
            ["node", "-c" | "--close"] => Self::Node(NodeAction::Close),
            ["query", "-T" | "--tree", "-d" | "--desktop"] => Self::QueryTree,
            ["query", "-N" | "--nodes"] => Self::QueryNodes,
            ["config", key, value] => Self::SetConfig(config(key, value)?),
            ["wm", "-r" | "--restart"] => Self::Restart,
            ["quit"] => Self::Quit,
            [] => return Err("No arguments given.\n".into()),
            _ => {
                return Err(format!(
                    "Unknown or unsupported command: '{}'.\n",
                    args.join(" ")
                ));
            }
        })
    }
}
