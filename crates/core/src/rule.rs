//! Rules for new windows, ported from bspwm's `rule.c`.

use serde::{Deserialize, Serialize};

use crate::command::{boolean, direction, fraction};
use crate::names::Named;
use crate::{
    Command, DesktopSelector, Direction, Layer, Mode, MonitorSelector, NodeId, Rect, Selector,
    State, Window,
};

const ANY: &str = "*";
/// Few and short enough for the saved state.
const MAX_RULES: usize = 500;
const MAX_LENGTH: usize = 500;

/// How a new window wants to be shown. Rules can overrule it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wishes {
    /// It is a dialog or cannot change its size.
    pub floating: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pattern: Pattern,
    /// Whether it goes away when it has matched.
    one_shot: bool,
    /// Pairs of keys and values. As in bspwm, one that makes no sense has no
    /// effect, and does not make the command fail.
    effect: String,
}

/// Wayland windows have an app id instead of a class and an instance, so both
/// have to match it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    class: String,
    instance: String,
    title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuleAction {
    Add(Rule),
    Remove(Vec<RuleChoice>),
    List,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuleChoice {
    Head,
    Tail,
    /// Counted from 1.
    Index(usize),
    Pattern(Pattern),
}

impl Rule {
    /// What it does, as it was written.
    pub fn effect(&self) -> &str {
        &self.effect
    }

    fn is_valid(&self) -> bool {
        let Pattern {
            class,
            instance,
            title,
        } = &self.pattern;
        class.len() + instance.len() + title.len() + self.effect.len() <= MAX_LENGTH
    }
}

/// Whether rules from a saved state are within the limits.
pub(crate) fn are_valid(rules: &[Rule]) -> bool {
    rules.len() <= MAX_RULES && rules.iter().all(Rule::is_valid)
}

impl Pattern {
    /// Parses `class:instance:title`, where a backslash allows a colon in a part.
    pub(crate) fn parse(text: &str) -> Self {
        let mut parts = [String::new(), String::new(), String::new()];
        let mut part = 0;
        let mut chars = text.chars();
        while let Some(char) = chars.next() {
            let char = match char {
                ':' if part == 2 => break,
                ':' => {
                    part += 1;
                    continue;
                }
                '\\' => match chars.next() {
                    Some(next) => next,
                    None => break,
                },
                char => char,
            };
            parts[part].push(char);
        }
        let [class, instance, title] = parts;
        let or_any = |part: String| if part.is_empty() { ANY.into() } else { part };
        Self {
            class,
            instance: or_any(instance),
            title: or_any(title),
        }
    }

    pub(crate) fn has_class(&self) -> bool {
        !matches!(self.class.as_str(), "" | ANY)
    }

    pub(crate) fn matches(&self, window: &Window) -> bool {
        let fits = |part: &str, text: &str| part == ANY || part == text;
        fits(&self.class, &window.app_id)
            && fits(&self.instance, &window.app_id)
            && fits(&self.title, &window.title)
    }

    /// Whether `zbspc rule -r` with this pattern removes that of a rule.
    fn covers(&self, rule: &Self) -> bool {
        let fits = |part: &str, other: &str| part == ANY || part == other;
        fits(&self.class, &rule.class)
            && fits(&self.instance, &rule.instance)
            && fits(&self.title, &rule.title)
    }
}

/// Parses what follows `zbspc rule`.
pub(crate) fn parse(words: &[&str]) -> Result<Command, String> {
    let few = |option| Err(format!("rule {option}: Not enough arguments.\n"));
    let action = match words {
        [] => return Err("rule: Missing commands.\n".into()),
        ["-l" | "--list"] => RuleAction::List,
        [option @ ("-a" | "--add"), rest @ ..] => {
            let [pattern, effect @ ..] = rest else {
                return few(option);
            };
            if effect.is_empty() {
                return few(option);
            }
            let is_once = |word: &&str| ["-o", "--one-shot"].contains(word);
            let words: Vec<_> = effect.iter().copied().filter(|w| !is_once(w)).collect();
            let rule = Rule {
                pattern: Pattern::parse(pattern),
                one_shot: effect.iter().any(is_once),
                effect: words.join(" "),
            };
            if !rule.is_valid() {
                return Err(format!("rule {option}: The rule is too long.\n"));
            }
            RuleAction::Add(rule)
        }
        [option @ ("-r" | "--remove"), choices @ ..] => {
            if choices.is_empty() {
                return few(option);
            }
            let choose = |word: &&str| match *word {
                "head" => RuleChoice::Head,
                "tail" => RuleChoice::Tail,
                word => {
                    let index = word.strip_prefix('^').and_then(|n| n.parse().ok());
                    index.map_or_else(
                        || RuleChoice::Pattern(Pattern::parse(word)),
                        RuleChoice::Index,
                    )
                }
            };
            RuleAction::Remove(choices.iter().map(choose).collect())
        }
        ["-l" | "--list", ..] => return Err("rule --list: Trailing commands.\n".into()),
        [word, ..] => return Err(format!("rule: Unknown command: '{word}'.\n")),
    };
    Ok(Command::Rule(action))
}

/// What the rules decide about a new window.
struct Effects {
    node: Option<String>,
    desktop: Option<String>,
    monitor: Option<String>,
    split_dir: Option<Direction>,
    split_ratio: Option<f64>,
    mode: Option<Mode>,
    layer: Option<Layer>,
    border: bool,
    rect: Option<Rect>,
    center: bool,
    hidden: bool,
    sticky: bool,
    private: bool,
    locked: bool,
    marked: bool,
    follow: bool,
    focus: bool,
}

impl Effects {
    fn set(&mut self, key: &str, value: &str) {
        let flag = match key {
            "node" => return self.node = Some(value.into()),
            "desktop" => return self.desktop = Some(value.into()),
            "monitor" => return self.monitor = Some(value.into()),
            "split_dir" => return self.split_dir = direction(value).ok().or(self.split_dir),
            "split_ratio" => return self.split_ratio = fraction(value).or(self.split_ratio),
            "state" => return self.mode = Mode::parse(value).or(self.mode),
            "layer" => return self.layer = Layer::parse(value).or(self.layer),
            "border" => &mut self.border,
            "rectangle" => return self.rect = rectangle(value),
            "center" => &mut self.center,
            "hidden" => &mut self.hidden,
            "sticky" => &mut self.sticky,
            "private" => &mut self.private,
            "locked" => &mut self.locked,
            "marked" => &mut self.marked,
            "follow" => &mut self.follow,
            "focus" => &mut self.focus,
            _ => return,
        };
        *flag = boolean(value).unwrap_or(*flag);
    }
}

/// Parses `WIDTHxHEIGHT+X+Y`.
fn rectangle(text: &str) -> Option<Rect> {
    let (width, rest) = text.split_once('x')?;
    let (height, rest) = rest.split_once('+')?;
    let (x, y) = rest.split_once('+')?;
    let size = |text: &str| text.parse::<u16>().ok().map(i32::from);
    let position = |text: &str| text.parse::<i16>().ok().map(i32::from);
    Some(Rect::new(
        position(x)?,
        position(y)?,
        size(width)?,
        size(height)?,
    ))
}

impl State {
    pub(crate) fn act_on_rules(&mut self, action: RuleAction) -> Result<String, String> {
        match action {
            RuleAction::Add(_) if self.rules.len() >= MAX_RULES => {
                return Err(format!("There can be {MAX_RULES} rules at most.\n"));
            }
            RuleAction::Add(rule) => self.rules.push(rule),
            RuleAction::List => {
                let line = |rule: &Rule| {
                    let Pattern {
                        class,
                        instance,
                        title,
                    } = &rule.pattern;
                    let arrow = if rule.one_shot { "->" } else { "=>" };
                    format!("{class}:{instance}:{title} {arrow} {}\n", rule.effect)
                };
                return Ok(self.rules.iter().map(line).collect());
            }
            RuleAction::Remove(choices) => {
                for choice in choices {
                    let index = match choice {
                        RuleChoice::Head => 0,
                        RuleChoice::Tail => self.rules.len().wrapping_sub(1),
                        RuleChoice::Index(index) => index.wrapping_sub(1),
                        RuleChoice::Pattern(pattern) => {
                            self.rules.retain(|rule| !pattern.covers(&rule.pattern));
                            continue;
                        }
                    };
                    if index < self.rules.len() {
                        self.rules.remove(index);
                    }
                }
            }
        }
        Ok(String::new())
    }

    /// The rules that a new window gets, with their index. One that only works once is
    /// the last to count.
    pub fn rules_for(&self, window: &Window) -> impl Iterator<Item = (usize, &Rule)> {
        let mut is_over = false;
        let rules = self.rules.iter().enumerate();
        let matching = rules.filter(|(_, rule)| rule.pattern.matches(window));
        matching.take_while(move |(_, rule)| !std::mem::replace(&mut is_over, rule.one_shot))
    }

    /// Later rules win.
    fn take_effects(&mut self, window: &Window, wishes: Wishes) -> Effects {
        let mode = match wishes {
            Wishes {
                fullscreen: true, ..
            } => Some(Mode::Fullscreen),
            Wishes { floating: true, .. } => Some(Mode::Floating),
            _ => None,
        };
        let mut effects = Effects {
            node: None,
            desktop: None,
            monitor: None,
            split_dir: None,
            split_ratio: None,
            mode,
            layer: None,
            border: true,
            rect: None,
            center: false,
            hidden: false,
            sticky: false,
            private: false,
            locked: false,
            marked: false,
            follow: false,
            focus: true,
        };
        let mut used = None;
        for (index, rule) in self.rules_for(window) {
            let words = rule.effect.split([' ', '=', ',', '\n']);
            let mut words = words.filter(|word| !word.is_empty());
            while let (Some(key), Some(value)) = (words.next(), words.next()) {
                effects.set(key, value);
            }
            if rule.one_shot {
                used = Some(index);
            }
        }
        if let Some(index) = used {
            self.rules.remove(index);
        }
        effects
    }

    /// Adds a window as the rules say: normally next to the focused one, with the
    /// focus. Only call this if the state is not full.
    pub fn open_window(&mut self, window: Window, wishes: Wishes) -> NodeId {
        let effects = self.take_effects(&window, wishes);
        let here = self.here();
        let mut place = here;
        if effects.sticky {
            // These are always on a desktop on screen.
        } else if let Some(text) = &effects.node {
            let selector = Selector::parse("rule", text).ok();
            place = selector
                .and_then(|selector| self.select(&selector, here))
                .unwrap_or(here);
        } else if let Some(text) = &effects.desktop {
            let selector = DesktopSelector::parse("rule", text).ok();
            let found = selector.and_then(|s| self.find_desktop(&s, here.desktop).ok());
            place = found.map_or(here, |desktop| self.place_at(desktop));
        } else if let Some(text) = &effects.monitor {
            let selector = MonitorSelector::parse("rule", text).ok();
            let found = selector.and_then(|s| self.find_monitor(&s, self.focused_monitor()).ok());
            place = found.map_or(here, |monitor| self.place_on(monitor));
        }
        let has_presel = effects.split_dir.is_some() || effects.split_ratio.is_some();
        if let Some(node) = place.node.filter(|_| has_presel) {
            self.set_presel(node, effects.split_dir, effects.split_ratio);
        }
        let desktop = place.desktop;
        let border = self.desktop(desktop).border_width;
        let id = self.tree.add_leaf(window);
        if let Some(node) = self.tree.get_mut(id) {
            node.shape.mode = effects.mode.unwrap_or_default();
            node.shape.border = if effects.border { border } else { Some(0) };
            if wishes.floating && node.shape.mode == Mode::Fullscreen {
                node.shape.last = Mode::Floating;
            }
            node.flags.hidden = effects.hidden;
            node.flags.sticky = effects.sticky;
            node.flags.private = effects.private;
            node.flags.locked = effects.locked;
        }
        let beside = self.attach(id, place);
        self.note_added(id, desktop, beside);
        // As in bspwm, one that floats is not below the one that it belongs to.
        let layer = beside.filter(|_| effects.mode == Some(Mode::Floating));
        let layer = layer.and_then(|id| Some(self.tree.get(id)?.shape.layer));
        if let Some(layer) = effects.layer.or(layer)
            && let Some(node) = self.tree.get_mut(id)
        {
            node.shape.layer = layer;
        }
        if let Some(node) = self.tree.get_mut(id) {
            // Not earlier, because a preselection takes the mark away.
            node.flags.marked = effects.marked;
        }
        if let Some(rect) = effects.rect {
            if effects.center {
                self.set_size(id, rect.width, rect.height);
            } else {
                self.set_floating(id, rect);
                // The rectangle can be on another monitor than the window.
                let from = self.monitor(self.monitor_near(rect)).shown;
                self.adapt_between(id, from, desktop);
            }
        }
        self.arrange();
        self.restack(id, false);
        if effects.focus && !effects.hidden {
            if desktop == here.desktop || effects.follow {
                self.focus(id);
            } else {
                self.refocus(desktop, Some(id));
            }
        } else if self.desktop(desktop).focus.is_none() {
            // It is the only one to see, so it still has the focus.
            if effects.hidden {
                self.refocus(desktop, None);
            } else {
                self.desktop_mut(desktop).focus = Some(id);
            }
        }
        self.finish();
        id
    }
}
