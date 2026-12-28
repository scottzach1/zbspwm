//! Parsing of `zbspc` commands.
//!
//! bspwm runs a command word by word and stops at the first mistake. Here nothing
//! runs unless all of it can be understood.

use std::str::FromStr;

use crate::config::MAX_ANIMATION;
use crate::names::{Named, is_name};
use crate::rule::{self, Pattern};
use crate::{
    Axis, Color, DesktopAction, DesktopFilter, DesktopSelector, Direction, Filter, Layer, Layout,
    Mode, Modifier, MonitorAction, MonitorFilter, MonitorSelector, NodeId, PointerAction,
    RuleAction, Scheme, Selector, Side, Topics,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Node {
        /// The focused node, if there is no selector.
        target: Option<Selector>,
        actions: Vec<NodeAction>,
    },
    Desktop {
        /// The shown desktop, if there is no selector.
        target: Option<DesktopSelector>,
        actions: Vec<DesktopAction>,
    },
    Monitor {
        /// The focused monitor, if there is no selector.
        target: Option<MonitorSelector>,
        actions: Vec<MonitorAction>,
    },
    Rule(RuleAction),
    /// Shows the windows that fit, or hides them if one is on screen.
    Scratchpad(Pattern),
    QueryTree(Target),
    QueryNodes(Query),
    /// The windows on screen, from the bottom to the top.
    QueryPlacements,
    QueryDesktops {
        query: Query,
        names: bool,
    },
    QueryMonitors {
        query: Query,
        names: bool,
    },
    GetConfig(Scope, ConfigName),
    SetConfig(Scope, ConfigKey),
    RecordHistory(bool),
    /// Follow events, for so many of them if there is a number.
    Subscribe {
        topics: Topics,
        count: Option<u32>,
    },
    Restart,
    /// The report for bars, once.
    GetReport,
    /// The whole state, for `Load`.
    Dump,
    Load(String),
    /// Whether the log should have details for finding problems.
    Log(bool),
    Quit,
}

/// What a setting is for. Only a few can be different somewhere.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    Everything,
    Monitor(MonitorSelector),
    Desktop(DesktopSelector),
    Node(Selector),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    /// Where selectors start, instead of at the focus.
    pub from: Target,
    pub target: Target,
    pub monitors: Option<MonitorFilter>,
    pub desktops: Option<DesktopFilter>,
    pub nodes: Option<Filter>,
}

impl Query {
    pub(crate) fn about(target: Target) -> Self {
        Self {
            from: Target::Everything,
            target,
            monitors: None,
            desktops: None,
            nodes: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Everything,
    /// The focused one without a selector.
    Monitor(Option<MonitorSelector>),
    /// The shown one without a selector.
    Desktop(Option<DesktopSelector>),
    /// The focused one without a selector.
    Node(Option<Selector>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum NodeAction {
    /// The target itself, if there is no selector.
    Focus(Option<Selector>),
    /// The same on a desktop without the keyboard, which stays where it is.
    Activate(Option<Selector>),
    SetLayer(Layer),
    /// Keeps a place for the next window that opens next to the target.
    InsertReceptacle,
    Swap {
        with: Selector,
        follow: bool,
    },
    /// Inserts the target next to another node.
    MoveTo {
        to: Selector,
        follow: bool,
    },
    /// Inserts the target next to the focused node of a desktop.
    SendTo {
        desktop: DesktopSelector,
        follow: bool,
    },
    /// Inserts the target next to the focused node of the desktop that a monitor
    /// shows.
    SendToMonitor {
        monitor: MonitorSelector,
        follow: bool,
    },
    /// Chooses where the next window goes. With `toggle`, cancels the same choice.
    Preselect {
        dir: Direction,
        toggle: bool,
    },
    PreselectRatio(f64),
    CancelPreselect,
    /// Joins the target to another node as a tab.
    Tab(Selector),
    /// Takes the target out of its tabs, and puts it beside them.
    Untab,
    /// Moves the sides that point in these directions.
    Resize {
        horizontal: Option<Direction>,
        vertical: Option<Direction>,
        dx: i32,
        dy: i32,
    },
    /// Moves a floating window.
    Move {
        dx: i32,
        dy: i32,
    },
    /// Without a mode, the one before. With `toggle`, also if it has this one.
    SetMode {
        mode: Option<Mode>,
        toggle: bool,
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
    /// Balances the desktop of the target, which counts for so many windows.
    Emphasize(f64),
    Circulate {
        forward: bool,
    },
    /// Switches the flag if there is no value.
    SetFlag(Flag, Option<bool>),
    Close,
    Kill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Marked,
    Locked,
    Private,
    Hidden,
    Sticky,
    /// Only for splits, and not in bspwm.
    Tabbed,
}

impl Named for Flag {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("marked", Self::Marked),
        ("locked", Self::Locked),
        ("private", Self::Private),
        ("hidden", Self::Hidden),
        ("sticky", Self::Sticky),
        ("tabbed", Self::Tabbed),
    ];
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConfigKey {
    BorderWidth(i32),
    WindowGap(i32),
    SplitRatio(f64),
    NormalBorderColor(Color),
    FocusedBorderColor(Color),
    ActiveBorderColor(Color),
    BorderlessMonocle(bool),
    GaplessMonocle(bool),
    LoneWindowMaxWidth(i32),
    TabHeight(i32),
    AnimationDuration(u32),
    DesktopAnimationDuration(u32),
    BorderlessSingleton(bool),
    SingleMonocle(bool),
    CenterPseudoTiled(bool),
    AutomaticScheme(Scheme),
    /// Whether a new window comes first.
    InitialPolarity(bool),
    RemovalAdjustment(bool),
    /// Whether it is loose.
    DirectionalFocusTightness(bool),
    ClickToFocus(bool),
    StatusPrefix(String),
    Padding(Side, i32),
    MonoclePadding(Side, i32),
    PreselFeedback(bool),
    PreselFeedbackColor(Color),
    FocusFollowsPointer(bool),
    PointerModifier(Modifier),
    /// Of the first, second or third button, counted from 0.
    PointerAction(usize, PointerAction),
}

/// A new one also needs its words in `ConfigName::parse`, a `ConfigKey` that
/// `config` reads, a field in `Config`, and `State::setting` and `State::set`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigName {
    BorderWidth,
    WindowGap,
    SplitRatio,
    NormalBorderColor,
    FocusedBorderColor,
    ActiveBorderColor,
    BorderlessMonocle,
    GaplessMonocle,
    LoneWindowMaxWidth,
    TabHeight,
    AnimationDuration,
    DesktopAnimationDuration,
    BorderlessSingleton,
    SingleMonocle,
    CenterPseudoTiled,
    AutomaticScheme,
    InitialPolarity,
    RemovalAdjustment,
    DirectionalFocusTightness,
    ClickToFocus,
    StatusPrefix,
    Padding(Side),
    MonoclePadding(Side),
    PreselFeedback,
    PreselFeedbackColor,
    FocusFollowsPointer,
    PointerModifier,
    PointerAction(usize),
}

impl ConfigName {
    fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "border_width" => Self::BorderWidth,
            "window_gap" => Self::WindowGap,
            "split_ratio" => Self::SplitRatio,
            "normal_border_color" => Self::NormalBorderColor,
            "focused_border_color" => Self::FocusedBorderColor,
            "active_border_color" => Self::ActiveBorderColor,
            "borderless_monocle" => Self::BorderlessMonocle,
            "gapless_monocle" => Self::GaplessMonocle,
            "lone_window_max_width" => Self::LoneWindowMaxWidth,
            "tab_height" => Self::TabHeight,
            "animation_duration" => Self::AnimationDuration,
            "desktop_animation_duration" => Self::DesktopAnimationDuration,
            "borderless_singleton" => Self::BorderlessSingleton,
            "single_monocle" => Self::SingleMonocle,
            "center_pseudo_tiled" => Self::CenterPseudoTiled,
            "automatic_scheme" => Self::AutomaticScheme,
            "initial_polarity" => Self::InitialPolarity,
            "removal_adjustment" => Self::RemovalAdjustment,
            "directional_focus_tightness" => Self::DirectionalFocusTightness,
            "click_to_focus" => Self::ClickToFocus,
            "status_prefix" => Self::StatusPrefix,
            "presel_feedback" => Self::PreselFeedback,
            "presel_feedback_color" => Self::PreselFeedbackColor,
            "focus_follows_pointer" => Self::FocusFollowsPointer,
            "pointer_modifier" => Self::PointerModifier,
            "pointer_action1" => Self::PointerAction(0),
            "pointer_action2" => Self::PointerAction(1),
            "pointer_action3" => Self::PointerAction(2),
            word => {
                let side = word.strip_suffix("_padding")?;
                match side.strip_suffix("_monocle") {
                    Some(side) => Self::MonoclePadding(Side::parse(side)?),
                    None => Self::Padding(Side::parse(side)?),
                }
            }
        })
    }
}

/// Work the caller has to do, because it reaches outside the core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Close(Vec<NodeId>),
    /// End the programs of these windows.
    Kill(Vec<NodeId>),
    /// Send `State::report` now and when it changes, if that is wanted, and other
    /// events when they happen. So many lines, or forever.
    Subscribe {
        topics: Topics,
        count: Option<u32>,
    },
    Restart,
    /// The same, with the state in a file.
    Load(String),
    /// Write details to the log from now on, or stop.
    Log(bool),
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub reply: String,
    pub effect: Option<Effect>,
    /// Whether it asked for the focus somewhere, even if it was already there.
    pub chose_focus: bool,
}

pub(crate) fn direction(word: &str) -> Result<Direction, String> {
    let error = || format!("Invalid direction: '{word}'.\n");
    Direction::parse(word).ok_or_else(error)
}

pub(crate) fn boolean(word: &str) -> Option<bool> {
    Some(match word {
        "true" | "on" => true,
        "false" | "off" => false,
        _ => return None,
    })
}

/// A number between 0 and 1, without either.
pub(crate) fn fraction(word: &str) -> Option<f64> {
    word.parse().ok().filter(|&f| f > 0.0 && f < 1.0)
}

/// Of an animation, in milliseconds.
fn duration(word: &str) -> Option<u32> {
    word.parse().ok().filter(|ms| *ms <= MAX_ANIMATION)
}

/// Pixels, as many as bspwm allows.
fn distance(word: &str) -> Option<i32> {
    word.parse::<i16>().ok().map(i32::from)
}

/// Text for the start of a line for bars, which must not become several.
pub(crate) fn is_prefix(word: &str) -> bool {
    word.len() <= 255 && !word.contains(char::is_control)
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

    fn desktop(&mut self) -> Result<DesktopSelector, String> {
        let word = self.need()?;
        DesktopSelector::parse(&self.context(), word)
    }

    fn monitor(&mut self) -> Result<MonitorSelector, String> {
        let word = self.need()?;
        MonitorSelector::parse(&self.context(), word)
    }

    /// One name at least, and all that follow.
    fn names(&mut self) -> Result<Vec<String>, String> {
        let mut names = vec![self.value(name)?];
        while !self.rest.is_empty() {
            names.push(self.value(name)?);
        }
        Ok(names)
    }

    /// Whether the focus stays on a node that goes to another desktop.
    fn follow(&mut self) -> bool {
        let follow = self.rest.first() == Some(&"--follow");
        if follow {
            self.next();
        }
        follow
    }
}

fn subscribe(rest: &[&str]) -> Result<Command, String> {
    let mut words = Words {
        source: "subscribe",
        option: "",
        rest,
    };
    let mut count = None;
    let mut topics = Topics::default();
    while let Some(word) = words.next() {
        words.option = word;
        match word {
            "-c" | "--count" => {
                count = Some(words.value(|word| word.parse().ok().filter(|&count| count > 0))?);
            }
            _ => {
                let wanted = Topics::parse(word);
                let error = || format!("subscribe: Invalid argument: '{word}'.\n");
                topics = topics.with(wanted.ok_or_else(error)?);
            }
        }
    }
    if topics == Topics::default() {
        topics = Topics::REPORT;
    }
    Ok(Command::Subscribe { topics, count })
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
            "-a" | "--activate" => {
                let selector = words.next_value();
                let selector = selector.map(|word| Selector::parse(&words.context(), word));
                NodeAction::Activate(selector.transpose()?)
            }
            "-l" | "--layer" => NodeAction::SetLayer(words.value(Layer::parse)?),
            "-i" | "--insert-receptacle" => NodeAction::InsertReceptacle,
            "-s" | "--swap" | "-n" | "--to-node" => {
                let selector = words.selector()?;
                let follow = words.follow();
                if matches!(option, "-s" | "--swap") {
                    let with = selector;
                    NodeAction::Swap { with, follow }
                } else {
                    let to = selector;
                    NodeAction::MoveTo { to, follow }
                }
            }
            "-d" | "--to-desktop" => NodeAction::SendTo {
                desktop: words.desktop()?,
                follow: words.follow(),
            },
            "-m" | "--to-monitor" => NodeAction::SendToMonitor {
                monitor: words.monitor()?,
                follow: words.follow(),
            },
            "-p" | "--presel-dir" => words.value(|word| {
                if word == "cancel" {
                    return Some(NodeAction::CancelPreselect);
                }
                let (word, toggle) = word.strip_prefix('~').map_or((word, false), |w| (w, true));
                let dir = direction(word).ok()?;
                Some(NodeAction::Preselect { dir, toggle })
            })?,
            "--tab" => NodeAction::Tab(words.selector()?),
            "--untab" => NodeAction::Untab,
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
            "-v" | "--move" => {
                let dx = words.value(|word| word.parse::<i16>().ok())?.into();
                let dy = words.value(|word| word.parse::<i16>().ok())?.into();
                NodeAction::Move { dx, dy }
            }
            "-t" | "--state" => words.value(|word| {
                let (word, toggle) = word.strip_prefix('~').map_or((word, false), |w| (w, true));
                let mode = Mode::parse(word);
                let is_known = mode.is_some() || (toggle && word.is_empty());
                is_known.then_some(NodeAction::SetMode { mode, toggle })
            })?,
            "-y" | "--type" => NodeAction::Split(words.value(|word| match word {
                "next" | "prev" => Some(None),
                word => Axis::parse(word).map(Some),
            })?),
            "-r" | "--ratio" => words.value(|word| {
                if word.starts_with(['+', '-']) {
                    let change = f32::from_str(word).ok().filter(|change| change.is_finite());
                    change.map(NodeAction::AdjustRatio)
                } else {
                    fraction(word).map(NodeAction::Ratio)
                }
            })?,
            "-F" | "--flip" => NodeAction::Flip(words.value(Axis::parse)?),
            "-R" | "--rotate" => NodeAction::Rotate(words.value(|word| {
                let degrees = word.parse::<i32>().ok()?.rem_euclid(360);
                (degrees % 90 == 0).then_some((degrees / 90) as u8)
            })?),
            "-E" | "--equalize" => NodeAction::Equalize,
            "-B" | "--balance" => NodeAction::Balance,
            "--emphasis" => NodeAction::Emphasize(words.value(|word| {
                // `+0.5` could look like a step.
                let is_step = word.starts_with('+');
                let times = word.parse().ok().filter(|_| !is_step);
                times.filter(|times| (0.1..=10.0).contains(times))
            })?),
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
                Some(NodeAction::SetFlag(Flag::parse(name)?, value))
            })?,
            "-c" | "--close" if words.rest.is_empty() => NodeAction::Close,
            "-k" | "--kill" if words.rest.is_empty() => NodeAction::Kill,
            "-c" | "--close" | "-k" | "--kill" => {
                return Err(format!("node {option}: Trailing commands.\n"));
            }
            _ => return Err(format!("node: Unknown command: '{option}'.\n")),
        };
        actions.push(action);
    }
    Ok(Command::Node { target, actions })
}

fn desktop(rest: &[&str]) -> Result<Command, String> {
    let mut words = Words {
        source: "desktop",
        option: "",
        rest,
    };
    let target = words.next_value();
    let target = target.map(|word| DesktopSelector::parse("desktop", word));
    let target = target.transpose()?;
    if words.rest.is_empty() {
        return Err("desktop: Missing commands.\n".into());
    }
    let mut actions = Vec::new();
    while let Some(option) = words.next() {
        words.option = option;
        actions.push(match option {
            "-f" | "--focus" => {
                let selector = words.next_value();
                let selector = selector.map(|word| DesktopSelector::parse(&words.context(), word));
                DesktopAction::Focus(selector.transpose()?)
            }
            "-a" | "--activate" => {
                let selector = words.next_value();
                let selector = selector.map(|word| DesktopSelector::parse(&words.context(), word));
                DesktopAction::Activate(selector.transpose()?)
            }
            "-s" | "--swap" => DesktopAction::Swap {
                with: words.desktop()?,
                follow: words.follow(),
            },
            "-m" | "--to-monitor" => DesktopAction::ToMonitor {
                monitor: words.monitor()?,
                follow: words.follow(),
            },
            "-b" | "--bubble" => words.value(|word| match word {
                "next" => Some(DesktopAction::Bubble { forward: true }),
                "prev" => Some(DesktopAction::Bubble { forward: false }),
                _ => None,
            })?,
            "-l" | "--layout" => words.value(|word| match word {
                "next" | "prev" => Some(DesktopAction::SetLayout(None)),
                word => Layout::parse(word).map(|layout| DesktopAction::SetLayout(Some(layout))),
            })?,
            "-n" | "--rename" => DesktopAction::Rename(words.value(name)?),
            "-r" | "--remove" if words.rest.is_empty() => DesktopAction::Remove,
            "-r" | "--remove" => {
                return Err(format!("desktop {option}: Trailing commands.\n"));
            }
            _ => return Err(format!("desktop: Unknown command: '{option}'.\n")),
        });
    }
    Ok(Command::Desktop { target, actions })
}

fn name(word: &str) -> Option<String> {
    is_name(word).then(|| word.into())
}

fn monitor(rest: &[&str]) -> Result<Command, String> {
    let mut words = Words {
        source: "monitor",
        option: "",
        rest,
    };
    let target = words.next_value();
    let target = target.map(|word| MonitorSelector::parse("monitor", word));
    let target = target.transpose()?;
    if words.rest.is_empty() {
        return Err("monitor: Missing commands.\n".into());
    }
    let mut actions = Vec::new();
    while let Some(option) = words.next() {
        words.option = option;
        actions.push(match option {
            "-f" | "--focus" => {
                let selector = words.next_value();
                let selector = selector.map(|word| MonitorSelector::parse(&words.context(), word));
                MonitorAction::Focus(selector.transpose()?)
            }
            "-s" | "--swap" => MonitorAction::Swap(words.monitor()?),
            "-n" | "--rename" => MonitorAction::Rename(words.value(name)?),
            "-d" | "--reset-desktops" => MonitorAction::SetDesktops(words.names()?),
            "-a" | "--add-desktops" => MonitorAction::AddDesktops(words.names()?),
            "-o" | "--reorder-desktops" => MonitorAction::OrderDesktops(words.names()?),
            _ => {
                return Err(format!(
                    "monitor: Unknown or unsupported command: '{option}'.\n"
                ));
            }
        });
    }
    Ok(Command::Monitor { target, actions })
}

fn query(rest: &[&str]) -> Result<Command, String> {
    let mut words = Words {
        source: "query",
        option: "",
        rest,
    };
    let (mut trees, mut monitors, mut desktops, mut nodes) = (0, 0, 0, 0);
    let mut names = false;
    let mut has_placements = false;
    let mut from = Target::Everything;
    let mut target = None;
    let (mut monitor_filter, mut desktop_filter, mut node_filter) = (None, None, None);
    while let Some(option) = words.next() {
        words.option = option;
        let bad_modifier =
            |word: &str| format!("query {option}: Invalid modifier found in '{word}'.\n");
        match option {
            "-T" | "--tree" => trees += 1,
            "-M" | "--monitors" => {
                monitors += 1;
                if let Some(word) = words.next_value() {
                    let selector = MonitorSelector::parse(&words.context(), word)?;
                    from = Target::Monitor(Some(selector));
                }
            }
            "-D" | "--desktops" => {
                desktops += 1;
                if let Some(word) = words.next_value() {
                    let selector = DesktopSelector::parse(&words.context(), word)?;
                    from = Target::Desktop(Some(selector));
                }
            }
            "-N" | "--nodes" => {
                nodes += 1;
                if let Some(word) = words.next_value() {
                    let selector = Selector::parse(&words.context(), word)?;
                    from = Target::Node(Some(selector));
                }
            }
            "--names" => names = true,
            "--placements" => has_placements = true,
            "-m" | "--monitor" => match words.next_value() {
                None => target = Some(Target::Monitor(None)),
                Some(word) if word.starts_with('.') => {
                    let filter = MonitorFilter::parse_alone(word);
                    monitor_filter = Some(filter.ok_or_else(|| bad_modifier(word))?);
                }
                Some(word) => {
                    let selector = MonitorSelector::parse(&words.context(), word)?;
                    target = Some(Target::Monitor(Some(selector)));
                }
            },
            "-d" | "--desktop" => match words.next_value() {
                None => target = Some(Target::Desktop(None)),
                Some(word) if word.starts_with('.') => {
                    let filter = DesktopFilter::parse_alone(word);
                    desktop_filter = Some(filter.ok_or_else(|| bad_modifier(word))?);
                }
                Some(word) => {
                    let selector = DesktopSelector::parse(&words.context(), word)?;
                    target = Some(Target::Desktop(Some(selector)));
                }
            },
            "-n" | "--node" => match words.next_value() {
                None => target = Some(Target::Node(None)),
                Some(word) if word.starts_with('.') => {
                    let filter = Filter::parse_alone(word);
                    node_filter = Some(filter.ok_or_else(|| bad_modifier(word))?);
                }
                Some(word) => {
                    let selector = Selector::parse(&words.context(), word)?;
                    target = Some(Target::Node(Some(selector)));
                }
            },
            _ => {
                return Err(format!(
                    "query: Unknown or unsupported option: '{option}'.\n"
                ));
            }
        }
    }
    if has_placements {
        return match rest {
            [_] => Ok(Command::QueryPlacements),
            _ => Err("query --placements: No other options are possible.\n".into()),
        };
    }
    if names && monitors + desktops == 0 {
        return Err("query: --names only applies to -M and -D.\n".into());
    }
    let has_node_filter = node_filter.is_some();
    let has_desktop_filter = desktop_filter.is_some();
    let query = |target: Option<Target>| Query {
        from,
        target: target.unwrap_or(Target::Everything),
        monitors: monitor_filter,
        desktops: desktop_filter,
        nodes: node_filter,
    };
    match (trees, monitors, desktops, nodes) {
        (0, 0, 0, 0) => Err("query: No commands given.\n".into()),
        (1, 0, 0, 0) => {
            let target = target.ok_or("query -T: No options given.\n")?;
            Ok(Command::QueryTree(target))
        }
        (0, 1, 0, 0) if has_node_filter || has_desktop_filter => {
            Err("query -M: Incompatible descriptor-free constraints.\n".into())
        }
        (0, 1, 0, 0) => Ok(Command::QueryMonitors {
            query: query(target),
            names,
        }),
        (0, 0, 1, 0) if has_node_filter => {
            Err("query -D: Incompatible descriptor-free constraints.\n".into())
        }
        (0, 0, 1, 0) => Ok(Command::QueryDesktops {
            query: query(target),
            names,
        }),
        (0, 0, 0, 1) => Ok(Command::QueryNodes(query(target))),
        _ => Err("query: Multiple commands given.\n".into()),
    }
}

/// One of two words.
fn choice(word: &str, no: &str, yes: &str) -> Option<bool> {
    (word == yes || word == no).then_some(word == yes)
}

fn config(rest: &[&str]) -> Result<Command, String> {
    let mut words = Words {
        source: "config",
        option: "",
        rest,
    };
    let mut scope = Scope::Everything;
    // As in bspwm, the last one counts.
    while let Some(option) = words.rest.first().filter(|word| word.starts_with('-')) {
        words.option = option;
        words.next();
        scope = match *option {
            "-m" | "--monitor" => Scope::Monitor(words.monitor()?),
            "-d" | "--desktop" => Scope::Desktop(words.desktop()?),
            "-n" | "--node" => Scope::Node(words.selector()?),
            _ => return Err(format!("config: Unknown option: '{option}'.\n")),
        };
    }
    let (key, value) = match words.rest {
        [key] => (*key, None),
        [key, value] => (*key, Some(*value)),
        _ => return Err("config: Expected a setting, and a value to change it.\n".into()),
    };
    let error = || format!("config: Unknown setting: '{key}'.\n");
    let name = ConfigName::parse(key).ok_or_else(error)?;
    let fits = match scope {
        Scope::Everything => true,
        Scope::Monitor(_) | Scope::Desktop(_) => matches!(
            name,
            ConfigName::BorderWidth | ConfigName::WindowGap | ConfigName::Padding(_)
        ),
        Scope::Node(_) => name == ConfigName::BorderWidth,
    };
    if !fits {
        return Err(format!("config: {key}: This is the same everywhere.\n"));
    }
    let Some(value) = value else {
        return Ok(Command::GetConfig(scope, name));
    };
    let parsed = match name {
        ConfigName::BorderWidth => {
            let width = value.parse::<u16>().ok();
            width.map(|width| ConfigKey::BorderWidth(width.into()))
        }
        ConfigName::WindowGap => distance(value).map(ConfigKey::WindowGap),
        ConfigName::Padding(side) => distance(value).map(|to| ConfigKey::Padding(side, to)),
        ConfigName::MonoclePadding(side) => {
            distance(value).map(|to| ConfigKey::MonoclePadding(side, to))
        }
        ConfigName::BorderlessSingleton => boolean(value).map(ConfigKey::BorderlessSingleton),
        ConfigName::SingleMonocle => boolean(value).map(ConfigKey::SingleMonocle),
        ConfigName::CenterPseudoTiled => boolean(value).map(ConfigKey::CenterPseudoTiled),
        ConfigName::AutomaticScheme => Scheme::parse(value).map(ConfigKey::AutomaticScheme),
        ConfigName::InitialPolarity => {
            choice(value, "second_child", "first_child").map(ConfigKey::InitialPolarity)
        }
        ConfigName::RemovalAdjustment => boolean(value).map(ConfigKey::RemovalAdjustment),
        ConfigName::DirectionalFocusTightness => {
            choice(value, "high", "low").map(ConfigKey::DirectionalFocusTightness)
        }
        // River does not tell which button it was, so one of them means any.
        ConfigName::ClickToFocus => match value {
            "none" => Some(ConfigKey::ClickToFocus(false)),
            "any" | "button1" | "button2" | "button3" => Some(ConfigKey::ClickToFocus(true)),
            _ => None,
        },
        ConfigName::StatusPrefix => {
            let is_valid = is_prefix(value);
            is_valid.then(|| ConfigKey::StatusPrefix(value.into()))
        }
        ConfigName::SplitRatio => fraction(value).map(ConfigKey::SplitRatio),
        ConfigName::NormalBorderColor => Color::parse(value).map(ConfigKey::NormalBorderColor),
        ConfigName::FocusedBorderColor => Color::parse(value).map(ConfigKey::FocusedBorderColor),
        ConfigName::ActiveBorderColor => Color::parse(value).map(ConfigKey::ActiveBorderColor),
        ConfigName::BorderlessMonocle => boolean(value).map(ConfigKey::BorderlessMonocle),
        ConfigName::GaplessMonocle => boolean(value).map(ConfigKey::GaplessMonocle),
        ConfigName::LoneWindowMaxWidth => {
            let width = value.parse::<u16>().ok();
            width.map(|width| ConfigKey::LoneWindowMaxWidth(width.into()))
        }
        ConfigName::TabHeight => {
            let height = value.parse::<u8>().ok();
            height.map(|height| ConfigKey::TabHeight(height.into()))
        }
        ConfigName::AnimationDuration => duration(value).map(ConfigKey::AnimationDuration),
        ConfigName::DesktopAnimationDuration => {
            duration(value).map(ConfigKey::DesktopAnimationDuration)
        }
        ConfigName::PreselFeedback => boolean(value).map(ConfigKey::PreselFeedback),
        ConfigName::PreselFeedbackColor => Color::parse(value).map(ConfigKey::PreselFeedbackColor),
        ConfigName::FocusFollowsPointer => boolean(value).map(ConfigKey::FocusFollowsPointer),
        ConfigName::PointerModifier => Modifier::parse(value).map(ConfigKey::PointerModifier),
        ConfigName::PointerAction(button) => {
            let action = PointerAction::parse(value);
            action.map(|action| ConfigKey::PointerAction(button, action))
        }
    };
    let error = || format!("config: {key}: Invalid value: '{value}'.\n");
    let key = parsed.ok_or_else(error)?;
    Ok(Command::SetConfig(scope, key))
}

impl Command {
    /// See `Outcome::chose_focus`.
    pub(crate) fn chooses_focus(&self) -> bool {
        match self {
            Self::Node { actions, .. } => {
                let mut actions = actions.iter();
                actions.any(|action| matches!(action, NodeAction::Focus(_)))
            }
            Self::Desktop { actions, .. } => {
                let mut actions = actions.iter();
                actions.any(|action| matches!(action, DesktopAction::Focus(_)))
            }
            Self::Monitor { actions, .. } => {
                let mut actions = actions.iter();
                actions.any(|action| matches!(action, MonitorAction::Focus(_)))
            }
            _ => false,
        }
    }

    /// Whether the state can be another one afterwards.
    pub fn changes_state(&self) -> bool {
        !matches!(
            self,
            Self::QueryTree(_)
                | Self::QueryNodes(_)
                | Self::QueryPlacements
                | Self::QueryDesktops { .. }
                | Self::QueryMonitors { .. }
                | Self::GetReport
                | Self::Dump
                | Self::Log(_)
                | Self::GetConfig(..)
                | Self::Subscribe { .. }
                | Self::Rule(RuleAction::List)
        )
    }

    /// Parses the arguments that follow `zbspc`.
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        match args {
            ["node", rest @ ..] => node(rest),
            ["desktop", rest @ ..] => desktop(rest),
            ["monitor", rest @ ..] => monitor(rest),
            ["rule", rest @ ..] => rule::parse(rest),
            ["scratchpad", name] => {
                // Otherwise it would gather all windows.
                let pattern = Some(Pattern::parse(name)).filter(Pattern::has_class);
                let error = || format!("scratchpad: Invalid name: '{name}'.\n");
                pattern.map(Self::Scratchpad).ok_or_else(error)
            }
            ["scratchpad", ..] => Err("scratchpad: Expected the name of a window.\n".into()),
            ["query", rest @ ..] => query(rest),
            ["config", rest @ ..] => config(rest),
            ["subscribe", rest @ ..] => subscribe(rest),
            ["wm", "-h" | "--record-history", value] => {
                let error = || format!("wm -h: Invalid argument: '{value}'.\n");
                boolean(value).map(Self::RecordHistory).ok_or_else(error)
            }
            ["wm", "-g" | "--get-status"] => Ok(Self::GetReport),
            ["wm", "-d" | "--dump-state"] => Ok(Self::Dump),
            ["wm", "-l" | "--load-state", file] => Ok(Self::Load((*file).into())),
            ["wm", "--log", "debug"] => Ok(Self::Log(true)),
            ["wm", "--log", "normal"] => Ok(Self::Log(false)),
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
