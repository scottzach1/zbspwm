//! What `zbspc config` sets.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::command::is_prefix;
use crate::names::Named;
use crate::{ConfigKey, ConfigName, Modifier, Padding, PointerAction, Scheme, Scope, Side, State};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    /// Parses `#rrggbb`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        Some(Self { r, g, b })
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// Defaults are bspwm's, or change nothing if it has no such setting.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub border_width: i32,
    pub window_gap: i32,
    pub split_ratio: f64,
    pub normal_border_color: Color,
    pub focused_border_color: Color,
    /// Of the focused window on the other monitors.
    pub active_border_color: Color,
    pub borderless_monocle: bool,
    pub gapless_monocle: bool,
    /// Around the only window of the only monitor.
    pub borderless_singleton: bool,
    /// Whether a desktop with one tiled window at most has the monocle layout.
    pub single_monocle: bool,
    pub center_pseudo_tiled: bool,
    pub automatic_scheme: Scheme,
    /// Whether a new window comes before the one that it splits.
    pub new_comes_first: bool,
    /// Whether what stays behind when a window goes adjusts to the scheme.
    pub removal_adjustment: bool,
    pub directional_focus_is_loose: bool,
    pub click_to_focus: bool,
    /// At the start of each line for bars.
    pub status_prefix: String,
    /// Of new monitors.
    pub padding: Padding,
    /// More of it in the monocle layout.
    pub monocle_padding: Padding,
    /// Of the only tiled window on a desktop, with its borders. It is in the middle.
    /// Zero is no limit.
    pub lone_window_max_width: i32,
    /// Of the strip that shows how many tabs there are.
    pub tab_height: i32,
    /// How long windows take to get to a new place, in milliseconds. Zero is at once.
    pub animation_duration: u32,
    /// How long a desktop takes to slide to the next one, in milliseconds.
    pub desktop_animation_duration: u32,
    /// Whether to colour the place that a preselection keeps for the next window.
    pub presel_feedback: bool,
    pub presel_feedback_color: Color,
    pub focus_follows_pointer: bool,
    /// What has to be held for the actions of the mouse buttons.
    pub pointer_modifier: Modifier,
    /// Of the left, middle and right button.
    pub pointer_actions: [PointerAction; 3],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            border_width: 1,
            window_gap: 6,
            split_ratio: 0.5,
            normal_border_color: Color {
                r: 0x30,
                g: 0x30,
                b: 0x2f,
            },
            focused_border_color: Color {
                r: 0x81,
                g: 0x7f,
                b: 0x7f,
            },
            active_border_color: Color {
                r: 0x54,
                g: 0x53,
                b: 0x50,
            },
            borderless_monocle: false,
            gapless_monocle: false,
            borderless_singleton: false,
            single_monocle: false,
            center_pseudo_tiled: true,
            automatic_scheme: Scheme::default(),
            new_comes_first: false,
            removal_adjustment: true,
            directional_focus_is_loose: false,
            click_to_focus: true,
            status_prefix: "W".into(),
            padding: Padding::default(),
            monocle_padding: Padding::default(),
            lone_window_max_width: 0,
            tab_height: 6,
            animation_duration: 0,
            desktop_animation_duration: 0,
            presel_feedback: true,
            presel_feedback_color: Color {
                r: 0xf4,
                g: 0xd7,
                b: 0x75,
            },
            focus_follows_pointer: false,
            pointer_modifier: Modifier::Mod4,
            pointer_actions: [
                PointerAction::Move,
                PointerAction::ResizeSide,
                PointerAction::ResizeCorner,
            ],
        }
    }
}

/// Whether a border can have this width.
pub(crate) fn is_border(width: i32) -> bool {
    u16::try_from(width).is_ok()
}

/// The longest animation.
pub(crate) const MAX_ANIMATION: u32 = 1000;

impl Config {
    pub(crate) fn is_valid(&self) -> bool {
        is_border(self.border_width)
            && u16::try_from(self.lone_window_max_width).is_ok()
            && self.padding.is_valid()
            && self.monocle_padding.is_valid()
            && is_prefix(&self.status_prefix)
            && (0..=u8::MAX.into()).contains(&self.tab_height)
            && self.animation_duration <= MAX_ANIMATION
            && self.desktop_animation_duration <= MAX_ANIMATION
            && i16::try_from(self.window_gap).is_ok()
            && self.split_ratio > 0.0
            && self.split_ratio < 1.0
    }
}

impl State {
    pub(crate) fn setting(&self, scope: &Scope, name: ConfigName) -> Result<String, String> {
        let config = &self.config;
        Ok(match name {
            ConfigName::BorderWidth | ConfigName::WindowGap | ConfigName::Padding(_) => {
                self.setting_at(scope, name)?.to_string()
            }
            ConfigName::MonoclePadding(side) => config.monocle_padding.get(side).to_string(),
            ConfigName::BorderlessSingleton => config.borderless_singleton.to_string(),
            ConfigName::SingleMonocle => config.single_monocle.to_string(),
            ConfigName::CenterPseudoTiled => config.center_pseudo_tiled.to_string(),
            ConfigName::AutomaticScheme => config.automatic_scheme.name().into(),
            ConfigName::InitialPolarity if config.new_comes_first => "first_child".into(),
            ConfigName::InitialPolarity => "second_child".into(),
            ConfigName::RemovalAdjustment => config.removal_adjustment.to_string(),
            ConfigName::DirectionalFocusTightness if config.directional_focus_is_loose => {
                "low".into()
            }
            ConfigName::DirectionalFocusTightness => "high".into(),
            ConfigName::ClickToFocus if config.click_to_focus => "any".into(),
            ConfigName::ClickToFocus => "none".into(),
            ConfigName::StatusPrefix => config.status_prefix.clone(),
            ConfigName::SplitRatio => format!("{:.6}", config.split_ratio),
            ConfigName::NormalBorderColor => config.normal_border_color.to_string(),
            ConfigName::FocusedBorderColor => config.focused_border_color.to_string(),
            ConfigName::ActiveBorderColor => config.active_border_color.to_string(),
            ConfigName::BorderlessMonocle => config.borderless_monocle.to_string(),
            ConfigName::GaplessMonocle => config.gapless_monocle.to_string(),
            ConfigName::LoneWindowMaxWidth => config.lone_window_max_width.to_string(),
            ConfigName::TabHeight => config.tab_height.to_string(),
            ConfigName::AnimationDuration => config.animation_duration.to_string(),
            ConfigName::DesktopAnimationDuration => config.desktop_animation_duration.to_string(),
            ConfigName::PreselFeedback => config.presel_feedback.to_string(),
            ConfigName::PreselFeedbackColor => config.presel_feedback_color.to_string(),
            ConfigName::FocusFollowsPointer => config.focus_follows_pointer.to_string(),
            ConfigName::PointerModifier => config.pointer_modifier.name().into(),
            ConfigName::PointerAction(button) => config.pointer_actions[button].name().into(),
        })
    }

    /// One of the settings that can be different somewhere.
    fn setting_at(&self, scope: &Scope, name: ConfigName) -> Result<i32, String> {
        let config = &self.config;
        let (gap, border, padding) = match scope {
            Scope::Everything => (config.window_gap, None, config.padding),
            Scope::Monitor(selector) => {
                let id = self.find_monitor(selector, self.focused_monitor)?;
                let monitor = self.monitor(id);
                (monitor.window_gap, monitor.border_width, monitor.padding)
            }
            Scope::Desktop(selector) => {
                let id = self.find_desktop(selector, self.shown())?;
                let desktop = self.desktop(id);
                (desktop.window_gap, desktop.border_width, desktop.padding)
            }
            Scope::Node(selector) => {
                let node = self.select(selector, self.here()).and_then(|at| at.node);
                let node = node.ok_or_else(String::new)?;
                // As in bspwm, the first window counts for all.
                let first = self.tree.leaves_below(node).first().copied();
                let first = first.and_then(|id| self.tree.get(id));
                let border = first.and_then(|node| node.shape.border);
                (config.window_gap, border, config.padding)
            }
        };
        Ok(match name {
            ConfigName::BorderWidth => border.unwrap_or(config.border_width),
            ConfigName::Padding(side) => padding.get(side),
            _ => gap,
        })
    }

    /// Changes a setting. The layout has to be worked out afterwards.
    pub(crate) fn set(&mut self, scope: &Scope, key: ConfigKey) -> Result<(), String> {
        match key {
            ConfigKey::BorderWidth(v) => self.set_border(scope, v)?,
            ConfigKey::Padding(side, v) => self.set_padding(scope, side, v)?,
            ConfigKey::MonoclePadding(side, v) => {
                self.config.monocle_padding.set(side, v);
            }
            ConfigKey::BorderlessSingleton(v) => self.config.borderless_singleton = v,
            ConfigKey::SingleMonocle(v) => self.config.single_monocle = v,
            ConfigKey::CenterPseudoTiled(v) => self.config.center_pseudo_tiled = v,
            ConfigKey::AutomaticScheme(v) => self.config.automatic_scheme = v,
            ConfigKey::InitialPolarity(v) => self.config.new_comes_first = v,
            ConfigKey::RemovalAdjustment(v) => self.config.removal_adjustment = v,
            ConfigKey::DirectionalFocusTightness(v) => {
                self.config.directional_focus_is_loose = v;
            }
            ConfigKey::ClickToFocus(v) => self.config.click_to_focus = v,
            ConfigKey::StatusPrefix(v) => self.config.status_prefix = v,
            ConfigKey::WindowGap(v) => self.set_gap(scope, v)?,
            ConfigKey::SplitRatio(v) => self.config.split_ratio = v,
            ConfigKey::NormalBorderColor(v) => self.config.normal_border_color = v,
            ConfigKey::FocusedBorderColor(v) => self.config.focused_border_color = v,
            ConfigKey::ActiveBorderColor(v) => self.config.active_border_color = v,
            ConfigKey::BorderlessMonocle(v) => self.config.borderless_monocle = v,
            ConfigKey::GaplessMonocle(v) => self.config.gapless_monocle = v,
            ConfigKey::LoneWindowMaxWidth(v) => self.config.lone_window_max_width = v,
            ConfigKey::TabHeight(v) => self.config.tab_height = v,
            ConfigKey::AnimationDuration(v) => self.config.animation_duration = v,
            ConfigKey::DesktopAnimationDuration(v) => self.config.desktop_animation_duration = v,
            ConfigKey::PreselFeedback(v) => self.config.presel_feedback = v,
            ConfigKey::PreselFeedbackColor(v) => self.config.presel_feedback_color = v,
            ConfigKey::FocusFollowsPointer(v) => self.config.focus_follows_pointer = v,
            ConfigKey::PointerModifier(v) => self.config.pointer_modifier = v,
            ConfigKey::PointerAction(button, v) => self.config.pointer_actions[button] = v,
        }
        Ok(())
    }

    /// Without a selector, the padding of desktops stays as it is, as in bspwm.
    fn set_padding(&mut self, scope: &Scope, side: Side, to: i32) -> Result<(), String> {
        match scope {
            Scope::Monitor(selector) => {
                let id = self.find_monitor(selector, self.focused_monitor)?;
                self.monitor_mut(id).padding.set(side, to);
            }
            Scope::Desktop(selector) => {
                let id = self.find_desktop(selector, self.shown())?;
                self.desktop_mut(id).padding.set(side, to);
            }
            Scope::Everything | Scope::Node(_) => {
                self.config.padding.set(side, to);
                let monitors = self.monitors.iter_mut();
                monitors.for_each(|monitor| monitor.padding.set(side, to));
            }
        }
        Ok(())
    }

    /// Changes the border of the windows in a place, and of those that open there.
    fn set_border(&mut self, scope: &Scope, width: i32) -> Result<(), String> {
        let mut windows = Vec::new();
        let mut desktops = Vec::new();
        let mut border = Some(width);
        match scope {
            Scope::Everything => {
                self.config.border_width = width;
                border = None;
                self.monitors.iter_mut().for_each(|m| m.border_width = None);
                desktops.extend(self.desktops.iter().map(|desktop| desktop.id));
            }
            Scope::Monitor(selector) => {
                let id = self.find_monitor(selector, self.focused_monitor)?;
                self.monitor_mut(id).border_width = border;
                desktops = self.desktops_on(id);
            }
            Scope::Desktop(selector) => {
                desktops.push(self.find_desktop(selector, self.shown())?);
            }
            Scope::Node(selector) => {
                let node = self.select(selector, self.here()).and_then(|at| at.node);
                windows = self.tree.leaves_below(node.ok_or_else(String::new)?);
            }
        }
        for id in desktops {
            self.desktop_mut(id).border_width = border;
            windows.extend(self.tree.leaves(id));
        }
        for id in windows {
            if let Some(node) = self.tree.get_mut(id) {
                node.shape.border = border;
            }
        }
        Ok(())
    }

    fn set_gap(&mut self, scope: &Scope, gap: i32) -> Result<(), String> {
        let (mut monitor, mut desktop) = (None, None);
        match scope {
            Scope::Everything | Scope::Node(_) => self.config.window_gap = gap,
            Scope::Monitor(selector) => {
                monitor = Some(self.find_monitor(selector, self.focused_monitor)?);
            }
            Scope::Desktop(selector) => {
                desktop = Some(self.find_desktop(selector, self.shown())?);
            }
        }
        let monitors = self.monitors.iter_mut();
        monitors
            .filter(|m| desktop.is_none() && monitor.is_none_or(|id| m.id == id))
            .for_each(|m| m.window_gap = gap);
        let desktops = self.desktops.iter_mut();
        desktops
            .filter(|d| desktop.is_none_or(|id| d.id == id))
            .filter(|d| monitor.is_none_or(|id| d.monitor == id))
            .for_each(|d| d.window_gap = gap);
        Ok(())
    }
}
