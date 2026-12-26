//! Parsing of `bspc` commands.
//!
//! bspwm runs a command word by word and stops at the first mistake. Here nothing
//! runs unless all of it can be understood.

use std::str::FromStr;

use crate::selector::{Filter, Selector};
use crate::{Axis, Color, Direction, NodeId};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Node {
        /// The focused node, if there is no selector.
        target: Option<Selector>,
        actions: Vec<NodeAction>,
    },
    QueryTree(Target),
    QueryNodes(Query),
    GetConfig(ConfigName),
    SetConfig(ConfigKey),
    RecordHistory(bool),
    Restart,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub target: Target,
    pub filter: Option<Filter>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Everything,
    Focused,
    Node(Selector),
}

#[derive(Clone, Debug, PartialEq)]
pub enum NodeAction {
    /// The target itself, if there is no selector.
    Focus(Option<Selector>),
    Swap(Selector),
    /// Inserts the target next to another node.
    MoveTo(Selector),
    /// Chooses where the next window goes. With `toggle`, cancels the same choice.
    Preselect {
        dir: Direction,
        toggle: bool,
    },
    PreselectRatio(f64),
    CancelPreselect,
    /// Moves the sides that point in these directions.
    Resize {
        horizontal: Option<Direction>,
        vertical: Option<Direction>,
        dx: i32,
        dy: i32,
    },
    /// Changes the direction of a split, to the other one if there is none.
    Split(Option<Axis>),
    Ratio(f64),
    /// A fraction, or pixels from 1 up.
    AdjustRatio(f32),
    Flip(Axis),
    /// Clockwise, in quarters of a circle.
    Rotate(u8),
    Equalize,
    Balance,
    Circulate {
        forward: bool,
    },
    /// Switches the flag if there is no value.
    SetFlag(Flag, Option<bool>),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Marked,
    Locked,
    Private,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConfigKey {
    BorderWidth(i32),
    WindowGap(i32),
    SplitRatio(f64),
    NormalBorderColor(Color),
    FocusedBorderColor(Color),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigName {
    BorderWidth,
    WindowGap,
    SplitRatio,
    NormalBorderColor,
    FocusedBorderColor,
}

/// Work the caller has to do, because it reaches outside the core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Close(Vec<NodeId>),
    Restart,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub reply: String,
    pub effect: Option<Effect>,
}

pub(crate) fn direction(word: &str) -> Result<Direction, String> {
    Ok(match word {
        "west" => Direction::West,
        "south" => Direction::South,
        "north" => Direction::North,
        "east" => Direction::East,
        _ => return Err(format!("Invalid direction: '{word}'.\n")),
    })
}

pub(crate) fn flag(word: &str) -> Option<Flag> {
    Some(match word {
        "marked" => Flag::Marked,
        "locked" => Flag::Locked,
        "private" => Flag::Private,
        _ => return None,
    })
}

fn axis(word: &str) -> Option<Axis> {
    Some(match word {
        "horizontal" => Axis::Horizontal,
        "vertical" => Axis::Vertical,
        _ => return None,
    })
}

fn boolean(word: &str) -> Option<bool> {
    Some(match word {
        "true" | "on" => true,
        "false" | "off" => false,
        _ => return None,
    })
}

/// A number between 0 and 1, without either.
fn fraction(word: &str) -> Option<f64> {
    word.parse().ok().filter(|&f| f > 0.0 && f < 1.0)
}

fn handle(word: &str) -> Option<(Option<Direction>, Option<Direction>)> {
    use Direction::{East, North, South, West};
    Some(match word {
        "left" => (Some(West), None),
        "right" => (Some(East), None),
        "top" => (None, Some(North)),
        "bottom" => (None, Some(South)),
        "top_left" => (Some(West), Some(North)),
        "top_right" => (Some(East), Some(North)),
        "bottom_right" => (Some(East), Some(South)),
        "bottom_left" => (Some(West), Some(South)),
        _ => return None,
    })
}

/// The words of a command that have not been used yet.
struct Words<'a> {
    source: &'a str,
    /// The option that is being parsed, for error messages.
    option: &'a str,
    rest: &'a [&'a str],
}

impl<'a> Words<'a> {
    fn next(&mut self) -> Option<&'a str> {
        let (word, rest) = self.rest.split_first()?;
        self.rest = rest;
        Some(word)
    }

    /// The next word, unless it is an option.
    fn next_value(&mut self) -> Option<&'a str> {
        let word = self.rest.first()?;
        if word.starts_with('-') {
            None
        } else {
            self.next()
        }
    }

    fn context(&self) -> String {
        format!("{} {}", self.source, self.option)
    }

    fn need(&mut self) -> Result<&'a str, String> {
        let error = format!("{}: Not enough arguments.\n", self.context());
        self.next().ok_or(error)
    }

    fn value<T>(&mut self, parse: impl FnOnce(&str) -> Option<T>) -> Result<T, String> {
        let word = self.need()?;
        parse(word).ok_or_else(|| format!("{}: Invalid argument: '{word}'.\n", self.context()))
    }

    fn selector(&mut self) -> Result<Selector, String> {
        let word = self.need()?;
        Selector::parse(&self.context(), word)
    }
}

fn node(rest: &[&str]) -> Result<Command, String> {
    let mut words = Words {
        source: "node",
        option: "",
        rest,
    };
    let target = words.next_value().map(|word| Selector::parse("node", word));
    let target = target.transpose()?;
    if words.rest.is_empty() {
        return Err("node: Missing commands.\n".into());
    }
    let mut actions = Vec::new();
    while let Some(option) = words.next() {
        words.option = option;
        let action = match option {
            "-f" | "--focus" => {
                let selector = words.next_value();
                let selector = selector.map(|word| Selector::parse(&words.context(), word));
                NodeAction::Focus(selector.transpose()?)
            }
            "-s" | "--swap" | "-n" | "--to-node" => {
                let selector = words.selector()?;
                // It only matters between desktops, of which there is one.
                if words.rest.first() == Some(&"--follow") {
                    words.next();
                }
                if matches!(option, "-s" | "--swap") {
                    NodeAction::Swap(selector)
                } else {
                    NodeAction::MoveTo(selector)
                }
            }
            "-p" | "--presel-dir" => words.value(|word| {
                if word == "cancel" {
                    return Some(NodeAction::CancelPreselect);
                }
                let (word, toggle) = word.strip_prefix('~').map_or((word, false), |w| (w, true));
                let dir = direction(word).ok()?;
                Some(NodeAction::Preselect { dir, toggle })
            })?,
            "-o" | "--presel-ratio" => NodeAction::PreselectRatio(words.value(fraction)?),
            "-z" | "--resize" => {
                let (horizontal, vertical) = words.value(handle)?;
                let dx = words.value(|word| word.parse::<i16>().ok())?.into();
                let dy = words.value(|word| word.parse::<i16>().ok())?.into();
                NodeAction::Resize {
                    horizontal,
                    vertical,
                    dx,
                    dy,
                }
            }
            "-y" | "--type" => NodeAction::Split(words.value(|word| match word {
                "next" | "prev" => Some(None),
                word => axis(word).map(Some),
            })?),
            "-r" | "--ratio" => words.value(|word| {
                if word.starts_with(['+', '-']) {
                    let change = f32::from_str(word).ok().filter(|change| change.is_finite());
                    change.map(NodeAction::AdjustRatio)
                } else {
                    fraction(word).map(NodeAction::Ratio)
                }
            })?,
            "-F" | "--flip" => NodeAction::Flip(words.value(axis)?),
            "-R" | "--rotate" => NodeAction::Rotate(words.value(|word| {
                let degrees = word.parse::<i32>().ok()?.rem_euclid(360);
                (degrees % 90 == 0).then_some((degrees / 90) as u8)
            })?),
            "-E" | "--equalize" => NodeAction::Equalize,
            "-B" | "--balance" => NodeAction::Balance,
            "-C" | "--circulate" => words.value(|word| match word {
                "forward" => Some(NodeAction::Circulate { forward: true }),
                "backward" => Some(NodeAction::Circulate { forward: false }),
                _ => None,
            })?,
            "-g" | "--flag" => words.value(|word| {
                let (name, value) = match word.split_once('=') {
                    Some((name, value)) => (name, Some(boolean(value)?)),
                    None => (word, None),
                };
                Some(NodeAction::SetFlag(flag(name)?, value))
            })?,
            "-c" | "--close" if words.rest.is_empty() => NodeAction::Close,
            "-c" | "--close" => return Err(format!("node {option}: Trailing commands.\n")),
            _ => return Err(format!("node: Unknown command: '{option}'.\n")),
        };
        actions.push(action);
    }
    Ok(Command::Node { target, actions })
}

fn query(rest: &[&str]) -> Result<Command, String> {
    let mut words = Words {
        source: "query",
        option: "",
        rest,
    };
    let (mut trees, mut nodes, mut target, mut filter) = (0, 0, None, None);
    while let Some(option) = words.next() {
        words.option = option;
        match option {
            "-T" | "--tree" => trees += 1,
            "-N" | "--nodes" => nodes += 1,
            "-d" | "--desktop" => target = Some(Target::Everything),
            "-n" | "--node" => match words.next_value() {
                None => target = Some(Target::Focused),
                Some(word) if word.starts_with('.') => {
                    let error = || format!("query {option}: Invalid modifier found in '{word}'.\n");
                    filter = Some(Filter::parse_alone(word).ok_or_else(error)?);
                }
                Some(word) => {
                    target = Some(Target::Node(Selector::parse(&words.context(), word)?));
                }
            },
            _ => {
                return Err(format!(
                    "query: Unknown or unsupported option: '{option}'.\n"
                ));
            }
        }
    }
    match (trees, nodes, target) {
        (0, 0, _) => Err("query: No commands given.\n".into()),
        (1, 0, None) => Err("query -T: No options given.\n".into()),
        (1, 0, Some(target)) => Ok(Command::QueryTree(target)),
        (0, 1, target) => Ok(Command::QueryNodes(Query {
            target: target.unwrap_or(Target::Everything),
            filter,
        })),
        _ => Err("query: Multiple commands given.\n".into()),
    }
}

fn config(rest: &[&str]) -> Result<Command, String> {
    // The gap can belong to a desktop. There is one, so it is the same setting.
    let rest = match rest {
        [
            "-d" | "--desktop" | "-m" | "--monitor",
            "focused",
            rest @ ..,
        ] if rest.first() == Some(&"window_gap") => rest,
        rest => rest,
    };
    let (key, value) = match rest {
        [key] => (*key, None),
        [key, value] => (*key, Some(*value)),
        _ => return Err("config: Unsupported arguments.\n".into()),
    };
    let name = match key {
        "border_width" => ConfigName::BorderWidth,
        "window_gap" => ConfigName::WindowGap,
        "split_ratio" => ConfigName::SplitRatio,
        "normal_border_color" => ConfigName::NormalBorderColor,
        "focused_border_color" => ConfigName::FocusedBorderColor,
        _ => return Err(format!("config: Unknown setting: '{key}'.\n")),
    };
    let Some(value) = value else {
        return Ok(Command::GetConfig(name));
    };
    let parsed = match name {
        ConfigName::BorderWidth => {
            let width = value.parse::<u16>().ok();
            width.map(|width| ConfigKey::BorderWidth(width.into()))
        }
        ConfigName::WindowGap => {
            let gap = value.parse::<i16>().ok();
            gap.map(|gap| ConfigKey::WindowGap(gap.into()))
        }
        ConfigName::SplitRatio => fraction(value).map(ConfigKey::SplitRatio),
        ConfigName::NormalBorderColor => Color::parse(value).map(ConfigKey::NormalBorderColor),
        ConfigName::FocusedBorderColor => Color::parse(value).map(ConfigKey::FocusedBorderColor),
    };
    let error = || format!("config: {key}: Invalid value: '{value}'.\n");
    parsed.map(Command::SetConfig).ok_or_else(error)
}

impl Command {
    /// Parses the arguments that follow `bspc`.
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        match args {
            ["node", rest @ ..] => node(rest),
            ["query", rest @ ..] => query(rest),
            ["config", rest @ ..] => config(rest),
            ["wm", "-h" | "--record-history", value] => {
                let error = || format!("wm -h: Invalid argument: '{value}'.\n");
                boolean(value).map(Self::RecordHistory).ok_or_else(error)
            }
            ["wm", "-r" | "--restart"] => Ok(Self::Restart),
            ["quit"] => Ok(Self::Quit),
            [] => Err("No arguments given.\n".into()),
            _ => Err(format!(
                "Unknown or unsupported command: '{}'.\n",
                args.join(" ")
            )),
        }
    }
}
