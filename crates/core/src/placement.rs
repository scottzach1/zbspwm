//! Where windows go on screen, with their borders, and the coloured places beside them.

use std::collections::BTreeSet;

use crate::{
    Axis, Color, Config, Desktop, Direction, Flag, Kind, Layer, Layout, Mode, NodeId, Presel, Rect,
    State,
};

fn gap_of(config: &Config, desktop: &Desktop) -> i32 {
    if config.gapless_monocle && desktop.layout == Layout::Monocle {
        0
    } else {
        desktop.window_gap
    }
}

/// Where a window goes on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub node: NodeId,
    pub mode: Mode,
    /// The window's content. Borders go around it. Without a width and height,
    /// the window has to choose them, see `State::set_size`.
    pub content: Rect,
    pub border: i32,
    pub color: Color,
    pub layer: Layer,
}

/// A place that is filled with a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colored {
    pub rect: Rect,
    pub color: Color,
    /// The window, if this is its part of the strip above tabs.
    pub tab: Option<NodeId>,
}

impl State {
    /// The whole monitor of a node.
    pub(crate) fn area_for(&self, id: NodeId) -> Rect {
        let monitor = self.monitor_of(id);
        self.monitor(monitor.unwrap_or(self.focused_monitor)).area
    }

    pub(crate) fn arrange(&mut self) {
        self.choose_layouts();
        for desktop in &self.desktops {
            let monitor = self.monitor(desktop.monitor);
            let is_monocle = desktop.layout == Layout::Monocle;
            let mut area = monitor.padding.inside(monitor.free_area);
            area = desktop.padding.inside(area);
            if is_monocle {
                area = self.config.monocle_padding.inside(area);
            }
            let gap = gap_of(&self.config, desktop);
            let (width, height) = (area.width - gap, area.height - gap);
            let rect = Rect::new(area.x + gap, area.y + gap, width, height);
            let strip = self.config.tab_height;
            self.tree.layout(desktop.id, rect, is_monocle, strip);
        }
        // Unlike in bspwm, a split loses the focus with its last visible window.
        let is_hidden =
            |desktop: &&Desktop| desktop.focus.is_some_and(|id| self.tree.is_hidden(id));
        let hidden = self.desktops.iter().filter(is_hidden);
        for id in hidden.map(|desktop| desktop.id).collect::<Vec<_>>() {
            self.desktop_mut(id).focus = None;
            self.refocus(id, None);
        }
        // Windows can become tabs, or leave them, which changes their layer.
        self.sort_stack();
        self.show_focused_tabs();
    }

    /// Gives desktops the monocle layout while they have one tiled window at most, if
    /// the user wants that, and otherwise the layout that they had.
    pub(crate) fn choose_layouts(&mut self) {
        for at in 0..self.desktops.len() {
            let desktop = &self.desktops[at];
            let is_single = self.config.single_monocle && {
                let ends = self.tree.ends(desktop.id).into_iter();
                ends.filter(|&id| !self.tree.is_vacant(id)).count() <= 1
            };
            let chosen = desktop.chosen_layout();
            let desktop = &mut self.desktops[at];
            (desktop.layout, desktop.user_layout) = if is_single {
                (Layout::Monocle, Some(chosen))
            } else {
                (chosen, None)
            };
        }
    }

    /// Brings tabs with the focus on screen, however they got it.
    pub(crate) fn show_focused_tabs(&mut self) {
        let focused = self.desktops.iter().filter_map(|desktop| desktop.focus);
        let is_covered = |&id: &NodeId| self.tree.window(id).is_some() && self.is_covered(id);
        for id in focused.filter(is_covered).collect::<Vec<_>>() {
            self.restack(id, true);
        }
    }

    /// The rectangle that bspwm measures with: from the corner of the border, but
    /// with the size of the content. That decides between nodes that are nearly
    /// level or equal.
    pub(crate) fn frame(&self, id: NodeId) -> Rect {
        let mut frame = self.unlimited_frame(id);
        let most = self.config.lone_window_max_width;
        if most > 0 && !self.tree.is_vacant(id) && self.is_alone(id) {
            let width = (most - 2 * self.border(id)).max(1);
            frame.x += (frame.width - width).max(0) / 2;
            frame.width = frame.width.min(width);
        }
        frame
    }

    /// Like `frame`, as if `lone_window_max_width` was not set. For decisions about
    /// the layout, which does not depend on it.
    pub(crate) fn unlimited_frame(&self, id: NodeId) -> Rect {
        let Some(node) = self.tree.get(id) else {
            return Rect::default();
        };
        let desktop = self.tree.desktop_of(id);
        let gap = desktop.map_or(0, |id| gap_of(&self.config, self.desktop(id)));
        let cell = node.rect;
        if self.tree.window(id).is_none() {
            let (width, height) = (cell.width - gap, cell.height - gap);
            return Rect::new(cell.x, cell.y, width.max(0), height.max(0));
        }
        let area = self.area_for(id);
        let unknown = Rect::new(area.x + area.width / 2, area.y + area.height / 2, 0, 0);
        let floating = node.shape.floating.unwrap_or(unknown);
        let border = self.border(id);
        let bleed = gap + 2 * border;
        let (width, height) = ((cell.width - bleed).max(1), (cell.height - bleed).max(1));
        match node.shape.mode {
            Mode::Tiled => Rect::new(cell.x, cell.y, width, height),
            Mode::PseudoTiled => {
                let (width, height) = (width.min(floating.width), height.min(floating.height));
                if !self.config.center_pseudo_tiled {
                    return Rect::new(cell.x, cell.y, width, height);
                }
                let x = cell.x - border + (cell.width - gap - width) / 2;
                let y = cell.y - border + (cell.height - gap - height) / 2;
                Rect::new(x, y, width, height)
            }
            Mode::Floating => floating,
            Mode::Fullscreen => area,
        }
    }

    /// Whether a tiled window, or its tabs, have the desktop for themselves. One in monocle layout
    /// never does, since the others are below it, unless `single_monocle` chose that.
    fn is_alone(&self, id: NodeId) -> bool {
        let desktop = self.tree.desktop_of(id).map(|id| self.desktop(id));
        let desktop = desktop.filter(|desktop| desktop.chosen_layout() == Layout::Tiled);
        desktop.is_some_and(|desktop| {
            let mut ends = self.tree.ends(desktop.id).into_iter();
            let group = self.tree.group_of(id);
            let is_same = |other| group.is_some() && self.tree.group_of(other) == group;
            ends.all(|other| other == id || self.tree.is_vacant(other) || is_same(other))
        })
    }

    fn border(&self, id: NodeId) -> i32 {
        let shape = self.tree.shape(id);
        let desktop = self.tree.desktop_of(id).map(|id| self.desktop(id));
        let is_monocle = desktop.is_some_and(|desktop| desktop.layout == Layout::Monocle);
        let is_borderless = self.config.borderless_monocle && is_monocle && shape.is_tiled();
        let is_singleton = self.config.borderless_singleton
            && self.monitors.len() == 1
            && self.tree.get(id).is_some_and(|node| node.parent.is_none());
        if is_borderless || is_singleton || shape.mode == Mode::Fullscreen {
            0
        } else {
            shape.border.unwrap_or(self.config.border_width)
        }
    }

    pub(crate) fn area_of(&self, id: NodeId) -> i64 {
        let frame = self.unlimited_frame(id);
        i64::from(frame.width) * i64::from(frame.height)
    }

    /// Where the windows on screen go, from the bottom to the top.
    pub fn placements(&self) -> Vec<Placement> {
        let shown: BTreeSet<_> = self.leaves_on_screen().collect();
        let covered = self.covered();
        let is_visible = |id: &&NodeId| {
            shown.contains(id) && !self.tree.is_hidden(**id) && !covered.contains(id)
        };
        let stack = self.stack.iter().filter(is_visible);
        stack.map(|&id| self.placement(id)).collect()
    }

    /// Where a window opens from: the side of its place that is away from its
    /// brother. There is none if it did not take that place from a brother.
    pub fn opening_side(&self, id: NodeId) -> Option<Rect> {
        let node = self.tree.get(id)?;
        let desktop = self.desktop(self.tree.desktop_of(id)?);
        let is_tab = self.tree.group_of(id).is_some();
        if node.shape.mode != Mode::Tiled || desktop.layout != Layout::Tiled || is_tab {
            return None;
        }
        let Kind::Split {
            axis,
            first,
            second,
            ..
        } = self.tree.get(node.parent?)?.kind
        else {
            return None;
        };
        let brother = if id == first { second } else { first };
        if self.tree.is_vacant(brother) {
            return None;
        }
        let mut place = self.placement(id).content;
        match axis {
            Axis::Vertical => {
                place.x += if id == second { place.width } else { 0 };
                place.width = 0;
            }
            Axis::Horizontal => {
                place.y += if id == second { place.height } else { 0 };
                place.height = 0;
            }
        }
        Some(place)
    }

    pub(crate) fn leaves_on_screen(&self) -> impl Iterator<Item = NodeId> {
        let monitors = self.monitors.iter();
        monitors.flat_map(|monitor| self.tree.leaves(monitor.shown))
    }

    /// The places on screen that preselections keep for the next window, and their
    /// colour. They go above the tiled windows and below the others.
    pub fn preselected(&self) -> (Vec<Rect>, Color) {
        let mut places = Vec::new();
        if self.config.presel_feedback {
            for monitor in &self.monitors {
                places.extend(self.preselected_on(self.desktop(monitor.shown)));
            }
        }
        (places, self.config.presel_feedback_color)
    }

    /// Everything to colour on screen, above the tiled windows and below the others.
    pub fn colored(&self) -> Vec<Colored> {
        let (places, color) = self.preselected();
        let preselected = places.into_iter().map(|rect| Colored {
            rect,
            color,
            tab: None,
        });
        let mut colored: Vec<_> = preselected.collect();
        for monitor in &self.monitors {
            colored.extend(self.strips_on(self.desktop(monitor.shown)));
        }
        colored
    }

    /// The strips above tabs, with a part for each tab.
    fn strips_on(&self, desktop: &Desktop) -> Vec<Colored> {
        let mut strips = Vec::new();
        let gap = gap_of(&self.config, desktop);
        let groups = self.tree.on_desktop(desktop.id).into_iter();
        let groups = groups.filter(|&id| self.tree.has_flag(id, Flag::Tabbed));
        for group in groups.filter(|_| desktop.layout == Layout::Tiled) {
            let tabs = self.tabs(group);
            let shown = self.shown_tab(group);
            let node = |id| self.tree.get(id).map(|node| node.rect).unwrap_or_default();
            let (Some(tab), Rect { x, y, width, .. }) = (shown.map(node), node(group)) else {
                continue;
            };
            let most = self.config.lone_window_max_width;
            let is_limited = most > 0 && shown.is_some_and(|id| self.is_alone(id));
            let whole = width - gap;
            let width = if is_limited { whole.min(most) } else { whole };
            let x = x + (whole - width) / 2;
            let count = tabs.len() as i32;
            let edge = |at: i32| x + width * at / count;
            for (at, id) in (0..).zip(tabs) {
                // One pixel between two, if there is room.
                let part = edge(at + 1) - edge(at);
                let part = part - i32::from(at + 1 < count && part > 1);
                let has_focus = desktop.focus.is_some_and(|f| self.tree.contains(f, id));
                let color = if Some(id) != shown {
                    self.config.normal_border_color
                } else if has_focus {
                    self.placement(id).color
                } else {
                    self.config.active_border_color
                };
                strips.push(Colored {
                    rect: Rect::new(edge(at), y, part, tab.y - y),
                    color,
                    tab: Some(id),
                });
            }
        }
        strips.retain(|Colored { rect, .. }| rect.width > 0 && rect.height > 0);
        strips
    }

    fn preselected_on(&self, desktop: &Desktop) -> Vec<Rect> {
        if desktop.layout == Layout::Monocle {
            return Vec::new();
        }
        let gap = gap_of(&self.config, desktop);
        let place = |id: NodeId| {
            let node = self.tree.get(id)?;
            let Presel { dir, ratio } = node.presel?;
            let Rect { x, y, .. } = node.rect;
            let (width, height) = (node.rect.width - gap, node.rect.height - gap);
            let part = |share: f64, length: i32| (share * f64::from(length)) as i32;
            let rect = match dir {
                Direction::North => Rect::new(x, y, width, part(ratio, height)),
                Direction::West => Rect::new(x, y, part(ratio, width), height),
                Direction::South => {
                    let size = part(1.0 - ratio, height);
                    Rect::new(x, y + height - size, width, size)
                }
                Direction::East => {
                    let size = part(1.0 - ratio, width);
                    Rect::new(x + width - size, y, size, height)
                }
            };
            Some(rect).filter(|rect| rect.width > 0 && rect.height > 0)
        };
        let nodes = self.tree.on_desktop(desktop.id).into_iter();
        nodes.filter_map(place).collect()
    }

    /// Where a window goes when its desktop is on screen.
    pub fn placement(&self, node: NodeId) -> Placement {
        let border = self.border(node);
        let frame = self.frame(node);
        let shape = self.tree.shape(node);
        let desktop = self.tree.desktop_of(node);
        let focus = desktop.and_then(|desktop| self.desktop(desktop).focus);
        let focused = focus.is_some_and(|focus| self.tree.contains(focus, node));
        Placement {
            node,
            mode: shape.mode,
            content: Rect {
                x: frame.x + border,
                y: frame.y + border,
                ..frame
            },
            border,
            color: if !focused {
                self.config.normal_border_color
            } else if self.monitor_of(node) == Some(self.focused_monitor) {
                self.config.focused_border_color
            } else {
                self.config.active_border_color
            },
            layer: self.level(node).0,
        }
    }
}
