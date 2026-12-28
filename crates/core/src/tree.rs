//! The binary space partitioning trees, one for each desktop with windows.
//! Insertion, removal and layout are ported from bspwm's `tree.c`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::config::is_border;
use crate::names::Named;
use crate::{Direction, Flag, Rect, Scheme};

/// The smallest cell bspwm gives a window.
const MIN_CELL: i32 = 32;

/// Any program can open windows. Each can make the tree deeper by one, and layout
/// and queries are recursive, so without a limit they could exhaust the stack.
pub const MAX_WINDOWS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NodeId(pub u32);

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct DesktopId(pub u32);

/// `Vertical` puts children side by side, as in bspwm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    Vertical,
    Horizontal,
}

impl Axis {
    fn other(self) -> Self {
        match self {
            Self::Vertical => Self::Horizontal,
            Self::Horizontal => Self::Vertical,
        }
    }
}

impl Named for Axis {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("horizontal", Self::Horizontal),
        ("vertical", Self::Vertical),
    ];
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    /// The compositor's name for the window. Stable across restarts.
    pub identifier: String,
    // Not saved, because the compositor tells them again. They can be long and change often.
    #[serde(skip)]
    pub app_id: String,
    #[serde(skip)]
    pub title: String,
    /// The width and height that the window can have, where 0 is no limit.
    #[serde(skip)]
    pub min_size: (i32, i32),
    #[serde(skip)]
    pub max_size: (i32, i32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Tiled,
    /// In its place in the layout, but no larger than when it floats.
    PseudoTiled,
    Floating,
    Fullscreen,
}

impl Named for Mode {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("tiled", Self::Tiled),
        ("pseudo_tiled", Self::PseudoTiled),
        ("floating", Self::Floating),
        ("fullscreen", Self::Fullscreen),
    ];
}

/// Windows in a higher one are above all others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Below,
    #[default]
    Normal,
    Above,
}

impl Named for Layer {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("below", Self::Below),
        ("normal", Self::Normal),
        ("above", Self::Above),
    ];
}

/// How a window is shown. bspwm calls it a state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shape {
    pub mode: Mode,
    /// The one before.
    pub last: Mode,
    /// Where the window goes when it floats, from the corner of its border and
    /// with the size of its content. Unknown until it has chosen a size.
    pub floating: Option<Rect>,
    /// Whether it stays in the center when its size changes. It does until
    /// somebody moves or resizes it.
    pub is_centered: bool,
    /// The width of its border, if it is not the one of the settings.
    pub border: Option<i32>,
    pub layer: Layer,
    /// The one before.
    pub last_layer: Layer,
}

impl Shape {
    /// Whether the window takes room in the layout.
    pub(crate) fn is_tiled(self) -> bool {
        matches!(self.mode, Mode::Tiled | Mode::PseudoTiled)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Leaf(Window),
    Split {
        axis: Axis,
        ratio: f64,
        first: NodeId,
        second: NodeId,
    },
    /// Keeps a place in the layout for the next window that opens next to it. Never
    /// among tabs.
    Receptacle,
}

/// Where the next window goes, instead of the usual place.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Presel {
    pub dir: Direction,
    pub ratio: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flags {
    /// Only there to be selected.
    pub marked: bool,
    /// `zbspc node -c` leaves it open.
    pub locked: bool,
    /// New windows are not inserted here, if possible.
    pub private: bool,
    /// Not on screen, and without room in the layout. Only set for windows: a
    /// split is hidden when all its windows are, see `Tree::is_hidden`.
    pub hidden: bool,
    /// On whichever desktop is shown.
    pub sticky: bool,
    /// The windows below this split are tabs: each has the whole place, and only
    /// one is on screen. What is between them has no meaning until this ends, and
    /// is never tabbed or preselected.
    pub tabbed: bool,
}

impl Flags {
    pub fn has(self, flag: Flag) -> bool {
        match flag {
            Flag::Marked => self.marked,
            Flag::Locked => self.locked,
            Flag::Private => self.private,
            Flag::Hidden => self.hidden,
            Flag::Sticky => self.sticky,
            Flag::Tabbed => self.tabbed,
        }
    }

    pub(crate) fn set(&mut self, flag: Flag, value: bool) {
        match flag {
            Flag::Marked => self.marked = value,
            Flag::Locked => self.locked = value,
            Flag::Private => self.private = value,
            Flag::Hidden => self.hidden = value,
            Flag::Sticky => self.sticky = value,
            Flag::Tabbed => self.tabbed = value,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub presel: Option<Presel>,
    #[serde(default)]
    pub flags: Flags,
    /// Only used for windows.
    #[serde(default)]
    pub shape: Shape,
    /// Not saved. The next layout works it out again.
    #[serde(skip)]
    pub rect: Rect,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tree {
    /// Desktops without windows have none.
    roots: BTreeMap<DesktopId, NodeId>,
    nodes: BTreeMap<NodeId, Node>,
    last_id: u32,
}

fn longest_side(rect: Rect) -> Axis {
    if rect.width > rect.height {
        Axis::Vertical
    } else {
        Axis::Horizontal
    }
}

/// What the layout has to know about every node.
struct Needs {
    /// The least room.
    min: BTreeMap<NodeId, (i32, i32)>,
    vacant: BTreeSet<NodeId>,
    /// The height of the strip above tabs.
    strip: i32,
}

/// How to insert a node.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Insertion {
    pub scheme: Scheme,
    /// Whether the new one comes before the one that is there.
    pub first: bool,
    pub ratio: f64,
}

/// Cuts a rectangle in two, `fence` pixels from its start.
fn divide(rect: Rect, axis: Axis, fence: i32) -> (Rect, Rect) {
    let Rect {
        x,
        y,
        width,
        height,
    } = rect;
    match axis {
        Axis::Vertical => (
            Rect::new(x, y, fence, height),
            Rect::new(x + fence, y, width - fence, height),
        ),
        Axis::Horizontal => (
            Rect::new(x, y, width, fence),
            Rect::new(x, y + fence, width, height - fence),
        ),
    }
}

impl Tree {
    pub fn root(&self, desktop: DesktopId) -> Option<NodeId> {
        self.roots.get(&desktop).copied()
    }

    pub(crate) fn desktops(&self) -> impl Iterator<Item = DesktopId> {
        self.roots.keys().copied()
    }

    /// The desktop that a node is on.
    pub fn desktop_of(&self, id: NodeId) -> Option<DesktopId> {
        let top = self.ancestors(id).last().unwrap_or(id);
        self.desktop_with_root(top)
    }

    fn desktop_with_root(&self, root: NodeId) -> Option<DesktopId> {
        let mut roots = self.roots.iter();
        roots
            .find(|(_, id)| **id == root)
            .map(|(desktop, _)| *desktop)
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub(crate) fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(&id)
    }

    fn node(&self, id: NodeId) -> &Node {
        &self.nodes[&id]
    }

    fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.nodes.get_mut(&id).expect("node links are valid")
    }

    pub fn window(&self, id: NodeId) -> Option<&Window> {
        match &self.get(id)?.kind {
            Kind::Leaf(window) => Some(window),
            Kind::Split { .. } | Kind::Receptacle => None,
        }
    }

    pub(crate) fn window_mut(&mut self, id: NodeId) -> Option<&mut Window> {
        match &mut self.nodes.get_mut(&id)?.kind {
            Kind::Leaf(window) => Some(window),
            Kind::Split { .. } | Kind::Receptacle => None,
        }
    }

    /// How a window is shown, or the default for what is none.
    pub(crate) fn shape(&self, id: NodeId) -> Shape {
        self.get(id).map(|node| node.shape).unwrap_or_default()
    }

    pub(crate) fn axis(&self, id: NodeId) -> Option<Axis> {
        match self.get(id)?.kind {
            Kind::Leaf(_) | Kind::Receptacle => None,
            Kind::Split { axis, .. } => Some(axis),
        }
    }

    pub fn children(&self, id: NodeId) -> Option<(NodeId, NodeId)> {
        match self.get(id)?.kind {
            Kind::Leaf(_) | Kind::Receptacle => None,
            Kind::Split { first, second, .. } => Some((first, second)),
        }
    }

    pub(crate) fn brother(&self, id: NodeId) -> Option<NodeId> {
        let (first, second) = self.children(self.get(id)?.parent?)?;
        Some(if first == id { second } else { first })
    }

    /// The nodes above one, from its parent to the root.
    pub(crate) fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> {
        let parent = |id| self.get(id).and_then(|node| node.parent);
        std::iter::successors(parent(id), move |&id| parent(id))
    }

    /// The tabbed split above a node.
    pub fn group_of(&self, id: NodeId) -> Option<NodeId> {
        self.ancestors(id).find(|&id| self.is_tabbed(id))
    }

    fn is_tabbed(&self, id: NodeId) -> bool {
        self.get(id).is_some_and(|node| node.flags.tabbed)
    }

    /// Like `below`, but tabs count as one with the split above them.
    fn cells(&self, top: NodeId) -> Vec<NodeId> {
        let mut ids = Vec::new();
        let mut stack = vec![top];
        while let Some(id) = stack.pop() {
            ids.push(id);
            if let Some((first, second)) = self.children(id).filter(|_| !self.is_tabbed(id)) {
                stack.extend([second, first]);
            }
        }
        ids
    }

    /// Forgets what has no meaning below a tabbed split.
    fn clear(&mut self, id: NodeId) {
        let node = self.node_mut(id);
        node.flags.tabbed = false;
        node.presel = None;
    }

    /// The same for everything from `top` down, if that is among tabs.
    fn settle(&mut self, top: NodeId) {
        if self.group_of(top).is_some() {
            self.below(top).into_iter().for_each(|id| self.clear(id));
        }
    }

    /// Makes tabs of the windows below a split, or ends that. Returns false if it
    /// is not a split, already among tabs, or has a receptacle.
    pub(crate) fn set_tabbed(&mut self, id: NodeId, value: bool) -> bool {
        let Some((first, second)) = self.children(id).filter(|_| self.group_of(id).is_none())
        else {
            return false;
        };
        if self.has_receptacle(id) {
            return false;
        }
        self.node_mut(id).flags.tabbed = value;
        self.settle(first);
        self.settle(second);
        true
    }

    /// Links `new`, which is not in a tree, as the last tab of a node, with everything
    /// below that. The place keeps its preselection.
    pub(crate) fn join(&mut self, new: NodeId, at: NodeId) {
        let at = self.group_of(at).unwrap_or(at);
        let Some(desktop) = self.desktop_of(at) else {
            return;
        };
        let presel = self.node_mut(at).presel.take();
        let how = Insertion {
            scheme: Scheme::default(),
            first: false,
            ratio: 0.5,
        };
        self.attach(desktop, new, Some(at), how);
        if let Some(split) = self.node(new).parent {
            self.set_tabbed(split, true);
            self.node_mut(split).presel = presel;
        }
    }

    /// Whether `id` is `top` or below it.
    pub fn contains(&self, top: NodeId, id: NodeId) -> bool {
        id == top || self.ancestors(id).any(|ancestor| ancestor == top)
    }

    /// Every node of a desktop, first to second with splits between their
    /// children.
    pub(crate) fn in_order(&self, desktop: DesktopId) -> Vec<NodeId> {
        let (mut ids, mut stack) = (Vec::new(), Vec::new());
        let mut next = self.root(desktop);
        loop {
            while let Some(id) = next {
                stack.push(id);
                next = self.children(id).map(|(first, _)| first);
            }
            let Some(id) = stack.pop() else { break };
            ids.push(id);
            next = self.children(id).map(|(_, second)| second);
        }
        ids
    }

    /// The closest split above `id` that continues past it in that direction.
    pub(crate) fn fence(&self, id: NodeId, dir: Direction) -> Option<NodeId> {
        // The sides of a tab are those of all of them.
        let id = self.group_of(id).unwrap_or(id);
        let inner = self.get(id)?.rect;
        self.ancestors(id).find(|&split| {
            let outer = self.node(split).rect;
            let (axis, beyond) = match dir {
                Direction::North => (Axis::Horizontal, outer.y < inner.y),
                Direction::West => (Axis::Vertical, outer.x < inner.x),
                Direction::South => (
                    Axis::Horizontal,
                    outer.y + outer.height > inner.y + inner.height,
                ),
                Direction::East => (
                    Axis::Vertical,
                    outer.x + outer.width > inner.x + inner.width,
                ),
            };
            beyond && self.axis(split) == Some(axis)
        })
    }

    /// Every node from `top` down, parents before children.
    pub fn below(&self, top: NodeId) -> Vec<NodeId> {
        let mut ids = Vec::new();
        let mut stack = vec![top];
        while let Some(id) = stack.pop() {
            ids.push(id);
            if let Some((first, second)) = self.children(id) {
                stack.extend([second, first]);
            }
        }
        ids
    }

    /// Every node of a desktop, parents before children and first before second.
    pub fn on_desktop(&self, desktop: DesktopId) -> Vec<NodeId> {
        let root = self.root(desktop);
        root.map_or_else(Vec::new, |root| self.below(root))
    }

    /// Windows from `top` down, first to last.
    pub fn leaves_below(&self, top: NodeId) -> Vec<NodeId> {
        let mut ids = self.below(top);
        ids.retain(|&id| self.window(id).is_some());
        ids
    }

    /// Like `leaves_below`, with receptacles.
    pub(crate) fn ends_below(&self, top: NodeId) -> Vec<NodeId> {
        let mut ids = self.below(top);
        ids.retain(|&id| self.children(id).is_none());
        ids
    }

    /// Like `leaves`, with receptacles.
    pub(crate) fn ends(&self, desktop: DesktopId) -> Vec<NodeId> {
        let root = self.root(desktop);
        root.map_or_else(Vec::new, |root| self.ends_below(root))
    }

    pub(crate) fn is_receptacle(&self, id: NodeId) -> bool {
        self.get(id)
            .is_some_and(|node| matches!(node.kind, Kind::Receptacle))
    }

    pub(crate) fn has_receptacle(&self, top: NodeId) -> bool {
        self.below(top).into_iter().any(|id| self.is_receptacle(id))
    }

    /// Whether a window or receptacle leaves its room in the layout to others.
    fn is_vacant_end(&self, id: NodeId) -> bool {
        let node = self.node(id);
        let has_room = node.shape.is_tiled() && !node.flags.hidden;
        !has_room && !self.is_receptacle(id)
    }

    /// The same for everything from `top` down.
    pub fn is_vacant(&self, top: NodeId) -> bool {
        let mut ends = self.ends_below(top).into_iter();
        ends.all(|id| self.is_vacant_end(id))
    }

    /// Whether nothing from `top` down is on screen, and so nothing can be focused.
    pub fn is_hidden(&self, top: NodeId) -> bool {
        let mut leaves = self.leaves_below(top).into_iter();
        leaves.all(|id| self.node(id).flags.hidden)
    }

    /// Whether a node has a flag. That a split is hidden depends on its windows.
    pub(crate) fn has_flag(&self, id: NodeId, flag: Flag) -> bool {
        match flag {
            // A receptacle has nothing on screen, but does have its place.
            Flag::Hidden => self.is_hidden(id) && self.is_vacant(id),
            flag => self.get(id).is_some_and(|node| node.flags.has(flag)),
        }
    }

    /// As in bspwm, a node without room has no preselection. Returns those nodes.
    pub(crate) fn drop_presels(&mut self, top: NodeId) -> BTreeSet<NodeId> {
        let vacant = self.vacant(top);
        for &id in &vacant {
            self.node_mut(id).presel = None;
        }
        vacant
    }

    /// Like `is_vacant`, for every node from `top` down.
    fn vacant(&self, top: NodeId) -> BTreeSet<NodeId> {
        let mut vacant = BTreeSet::new();
        // Children come after their parents, so go backwards.
        for id in self.below(top).into_iter().rev() {
            let is_vacant = match self.children(id) {
                Some((first, second)) => vacant.contains(&first) && vacant.contains(&second),
                None => self.is_vacant_end(id),
            };
            if is_vacant {
                vacant.insert(id);
            }
        }
        vacant
    }

    /// The windows of a desktop, first to last.
    pub fn leaves(&self, desktop: DesktopId) -> Vec<NodeId> {
        let root = self.root(desktop);
        root.map_or_else(Vec::new, |root| self.leaves_below(root))
    }

    /// Whether there is no room for another window or receptacle.
    pub(crate) fn is_full(&self) -> bool {
        let is_split = |node: &&Node| matches!(node.kind, Kind::Split { .. });
        self.nodes.len() - self.nodes.values().filter(is_split).count() >= MAX_WINDOWS
    }

    /// The windows of all desktops, in no useful order.
    pub fn windows(&self) -> impl Iterator<Item = (NodeId, &Window)> {
        let nodes = self.nodes.iter();
        nodes.filter_map(|(&id, node)| match &node.kind {
            Kind::Leaf(window) => Some((id, window)),
            Kind::Split { .. } | Kind::Receptacle => None,
        })
    }

    /// Whether the links form one tree for each desktop, for data that comes from a file.
    pub(crate) fn is_valid(&self) -> bool {
        // A split for each window but the first of its desktop.
        if self.nodes.len() > 2 * MAX_WINDOWS {
            return false;
        }
        let mut seen = BTreeSet::new();
        let roots = self.roots.values();
        let mut stack: Vec<_> = roots.map(|&id| (id, None, false)).collect();
        while let Some((id, parent, is_tab)) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                return false;
            };
            let presel_is_valid = node.presel.is_none_or(|p| p.ratio > 0.0 && p.ratio < 1.0);
            let floating_is_valid = node.shape.floating.is_none_or(Rect::is_valid_window)
                && node.shape.border.is_none_or(is_border);
            let is_split = matches!(node.kind, Kind::Split { .. });
            let is_receptacle = matches!(node.kind, Kind::Receptacle);
            if (!is_split || is_tab) && node.flags.tabbed
                || is_tab && (node.presel.is_some() || is_receptacle)
            {
                return false;
            }
            if !seen.insert(id)
                || node.parent != parent
                || id.0 > self.last_id
                || !presel_is_valid
                || !floating_is_valid
            {
                return false;
            }
            if let Kind::Split {
                ratio,
                first,
                second,
                ..
            } = node.kind
            {
                // Resizing in a very small space can reach either end.
                if !(0.0..=1.0).contains(&ratio) {
                    return false;
                }
                let is_tab = is_tab || node.flags.tabbed;
                stack.extend([(first, Some(id), is_tab), (second, Some(id), is_tab)]);
            }
        }
        // 0 means "no window" in replies, and new nodes need room for their numbers.
        seen.len() == self.nodes.len() && !seen.contains(&NodeId(0)) && self.last_id <= u32::MAX / 2
    }

    fn add(&mut self, parent: Option<NodeId>, kind: Kind) -> NodeId {
        self.last_id += 1;
        let id = NodeId(self.last_id);
        self.nodes.insert(
            id,
            Node {
                parent,
                presel: None,
                flags: Flags::default(),
                shape: Shape::default(),
                rect: Rect::default(),
                kind,
            },
        );
        id
    }

    /// Puts `new` where `old` was below `parent`.
    fn relink(&mut self, parent: Option<NodeId>, old: NodeId, new: NodeId) {
        match parent {
            // Only `swap` moves roots between desktops, and does so itself.
            None => {
                if let Some(desktop) = self.desktop_with_root(old) {
                    self.roots.insert(desktop, new);
                }
            }
            Some(parent) => {
                if let Kind::Split { first, second, .. } = &mut self.node_mut(parent).kind {
                    let slot = if *first == old { first } else { second };
                    *slot = new;
                }
            }
        }
        self.node_mut(new).parent = parent;
    }

    /// Adds a window that is not linked to the tree yet.
    pub(crate) fn add_leaf(&mut self, window: Window) -> NodeId {
        self.add(None, Kind::Leaf(window))
    }

    /// Adds a receptacle that is not linked to the tree yet.
    pub(crate) fn add_receptacle(&mut self) -> NodeId {
        self.add(None, Kind::Receptacle)
    }

    /// Puts `new`, which is not in a tree, in the place of a receptacle. Returns false if
    /// that is something else, or has a preselection.
    pub(crate) fn fill(&mut self, receptacle: NodeId, new: NodeId) -> bool {
        if !self.is_receptacle(receptacle) || self.node(receptacle).presel.is_some() {
            return false;
        }
        self.relink(self.node(receptacle).parent, receptacle, new);
        self.nodes.remove(&receptacle);
        true
    }

    /// Links `new`, which is not in a tree, next to `at`, or to the root of the
    /// desktop without one. Follows the preselection of `at`, or else the scheme.
    pub(crate) fn attach(
        &mut self,
        desktop: DesktopId,
        new: NodeId,
        at: Option<NodeId>,
        how: Insertion,
    ) {
        let Some(at) = at.or(self.root(desktop)) else {
            self.roots.insert(desktop, new);
            return;
        };
        let Node {
            parent,
            rect,
            presel,
            ..
        } = *self.node(at);
        let (axis, ratio, new_first) = match presel {
            None => {
                let is_leaf = self.window(at).is_some();
                let ends = self.ends(desktop).into_iter();
                let mut tiled = ends.filter(|&id| !self.is_vacant_end(id));
                let is_only = tiled.next().is_some() && tiled.next().is_none();
                let is_only = is_leaf && self.node(at).shape.is_tiled() && is_only;
                match (how.scheme, parent) {
                    (Scheme::Spiral, Some(parent)) if !is_only => {
                        self.attach_in_spiral(new, at, parent);
                        return;
                    }
                    (Scheme::Alternate, Some(parent)) if !is_only => {
                        (self.other_axis(at, parent), how.ratio, how.first)
                    }
                    _ => (longest_side(rect), how.ratio, how.first),
                }
            }
            Some(Presel { dir, ratio }) => match dir {
                Direction::West => (Axis::Vertical, ratio, true),
                Direction::East => (Axis::Vertical, ratio, false),
                Direction::North => (Axis::Horizontal, ratio, true),
                Direction::South => (Axis::Horizontal, ratio, false),
            },
        };
        let (first, second) = if new_first { (new, at) } else { (at, new) };
        let split = self.add(
            parent,
            Kind::Split {
                axis,
                ratio,
                first,
                second,
            },
        );
        self.relink(parent, at, split);
        self.node_mut(at).parent = Some(split);
        self.node_mut(new).parent = Some(split);
        if presel.is_some() {
            self.node_mut(at).presel = None;
            self.node_mut(new).flags.marked = false;
        }
    }

    /// The other direction than that of the closest split above a node that really
    /// divides its place. As in bspwm, the node itself does not have to need room.
    fn other_axis(&self, id: NodeId, parent: NodeId) -> Axis {
        let divides = |split: &NodeId| {
            let children = self.children(*split);
            let has_room = |child| child == id || !self.is_vacant(child);
            children.is_some_and(|(a, b)| has_room(a) && has_room(b))
        };
        let split = self.ancestors(id).find(divides);
        let axis = self.axis(split.unwrap_or(parent));
        axis.map_or(Axis::Horizontal, Axis::other)
    }

    /// Puts `new` in the place of `at`, whose parent moves to the other side of a new
    /// split like that one, and turns.
    fn attach_in_spiral(&mut self, new: NodeId, at: NodeId, parent: NodeId) {
        let above = self.node(parent).parent;
        let Kind::Split {
            axis, ratio, first, ..
        } = self.node(parent).kind
        else {
            return;
        };
        let is_first = first == at;
        let (first, second) = if is_first {
            (new, parent)
        } else {
            (parent, new)
        };
        let split = self.add(
            above,
            Kind::Split {
                axis,
                ratio,
                first,
                second,
            },
        );
        self.relink(above, parent, split);
        self.node_mut(parent).parent = Some(split);
        self.node_mut(new).parent = Some(split);
        if !self.is_vacant(new) {
            self.rotate(parent, if is_first { 1 } else { 3 });
        }
    }

    /// Takes a node and everything below it out of the tree, but keeps it for
    /// `attach`. Its brother takes over the parent's place, and adjusts to that as the
    /// scheme says, if there is one. Returns the parent, which is gone.
    pub(crate) fn detach(&mut self, id: NodeId, scheme: Option<Scheme>) -> Option<NodeId> {
        let brother = self.brother(id);
        let is_vacant = self.is_vacant(id);
        let parent = self.nodes.get_mut(&id)?.parent.take();
        let Some((parent, brother)) = parent.zip(brother) else {
            self.roots.retain(|_, root| *root != id);
            return None;
        };
        let old = self.nodes.remove(&parent)?;
        self.relink(old.parent, parent, brother);
        let was_first = matches!(old.kind, Kind::Split { first, .. } if first == id);
        match (scheme.filter(|_| !is_vacant), old.parent) {
            (None, _) => {}
            (Some(Scheme::Spiral), _) => self.rotate(brother, if was_first { 3 } else { 1 }),
            (Some(Scheme::Alternate), Some(above)) => {
                let axis = self.axis(above).map_or(Axis::Horizontal, Axis::other);
                self.set_axis(brother, Some(axis));
            }
            _ => self.set_axis(brother, Some(longest_side(old.rect))),
        }
        // The other tabs stay together, and the place keeps its preselection.
        if old.flags.tabbed {
            let is_split = self.children(brother).is_some();
            let brother = self.node_mut(brother);
            brother.flags.tabbed = is_split;
            brother.presel = old.presel;
        }
        Some(parent)
    }

    /// Forgets a node that is not linked to the tree.
    pub(crate) fn drop_leaf(&mut self, id: NodeId) {
        self.nodes.remove(&id);
    }

    /// Exchanges the places of two nodes, also between desktops. Returns false when that is impossible,
    /// because one is missing or contains the other.
    pub fn swap(&mut self, a: NodeId, b: NodeId) -> bool {
        let exist = self.nodes.contains_key(&a) && self.nodes.contains_key(&b);
        if !exist || self.contains(a, b) || self.contains(b, a) {
            return false;
        }
        let (pa, pb) = (self.node(a).parent, self.node(b).parent);
        if pa == pb && pa.is_some() {
            if let Some(Kind::Split { first, second, .. }) = pa.map(|p| &mut self.node_mut(p).kind)
            {
                std::mem::swap(first, second);
            }
            return true;
        }
        // Look for both before either changes.
        let (da, db) = (self.desktop_with_root(a), self.desktop_with_root(b));
        self.relink(pa, a, b);
        self.relink(pb, b, a);
        self.roots.extend(da.map(|desktop| (desktop, b)));
        self.roots.extend(db.map(|desktop| (desktop, a)));
        self.settle(a);
        self.settle(b);
        true
    }

    /// Turns everything below a node clockwise, in quarters of a circle.
    pub(crate) fn rotate(&mut self, top: NodeId, quarters: u8) {
        for id in self.cells(top) {
            let Kind::Split { axis, .. } = self.node(id).kind else {
                continue;
            };
            if self.is_tabbed(id) {
                continue;
            }
            let reverse = match quarters {
                1 => axis == Axis::Horizontal,
                2 => true,
                3 => axis == Axis::Vertical,
                _ => return,
            };
            if reverse {
                self.reverse(id);
            }
            if quarters != 2 {
                self.set_axis(id, None);
            }
        }
    }

    /// Mirrors everything below a node.
    pub(crate) fn flip(&mut self, top: NodeId, axis: Axis) {
        for id in self.cells(top) {
            if self.axis(id) == Some(axis) && !self.is_tabbed(id) {
                self.reverse(id);
            }
        }
    }

    fn reverse(&mut self, id: NodeId) {
        if let Kind::Split {
            ratio,
            first,
            second,
            ..
        } = &mut self.node_mut(id).kind
        {
            std::mem::swap(first, second);
            *ratio = 1.0 - *ratio;
        }
    }

    /// Changes the direction of a split, to the other one without `to`.
    pub(crate) fn set_axis(&mut self, id: NodeId, to: Option<Axis>) {
        if let Kind::Split { axis, .. } = &mut self.node_mut(id).kind {
            *axis = to.unwrap_or(axis.other());
        }
    }

    pub fn ratio(&self, id: NodeId) -> Option<f64> {
        match self.get(id)?.kind {
            Kind::Leaf(_) | Kind::Receptacle => None,
            Kind::Split { ratio, .. } => Some(ratio),
        }
    }

    pub(crate) fn set_ratio(&mut self, id: NodeId, to: f64) {
        if let Kind::Split { ratio, .. } = &mut self.node_mut(id).kind {
            *ratio = to;
        }
    }

    pub(crate) fn equalize(&mut self, top: NodeId, ratio: f64) {
        let vacant = self.vacant(top);
        for id in self.cells(top) {
            if !vacant.contains(&id) && !self.is_tabbed(id) {
                self.set_ratio(id, ratio);
            }
        }
    }

    /// Gives every window below a node the same area. Tabs count as one, and a node can
    /// count for more or less, with everything below it.
    pub(crate) fn balance(&mut self, top: NodeId, emphasis: Option<(NodeId, f64)>) {
        let mut weights = BTreeMap::new();
        let vacant = self.vacant(top);
        for id in self.cells(top).into_iter().rev() {
            let children = self.children(id).filter(|_| !self.is_tabbed(id));
            let weight = match children {
                None if vacant.contains(&id) => 0.0,
                None => 1.0,
                Some((first, second)) => {
                    let (a, b): (f64, f64) = (weights[&first], weights[&second]);
                    if a > 0.0 && b > 0.0 {
                        self.set_ratio(id, a / (a + b));
                    }
                    a + b
                }
            };
            let times = emphasis.filter(|&(chosen, _)| chosen == id);
            weights.insert(id, weight * times.map_or(1.0, |(_, times)| times));
        }
    }

    /// Moves the divider of a split, given its position from 0 to 1. The dividers
    /// below it stay where they are on the screen.
    pub(crate) fn move_fence(&mut self, id: NodeId, position: f64) {
        self.set_ratio(id, position);
        let vacant = self.vacant(id);
        self.keep_dividers(id, self.node(id).rect, &vacant);
    }

    /// Changes ratios so that dividers do not move when a node gets a new
    /// rectangle. This is bspwm's `adjust_ratios`.
    fn keep_dividers(&mut self, id: NodeId, rect: Rect, vacant: &BTreeSet<NodeId>) {
        if vacant.contains(&id) || self.is_tabbed(id) {
            return;
        }
        let Node { rect: old, .. } = *self.node(id);
        let Kind::Split {
            axis,
            ratio,
            first,
            second,
        } = self.node(id).kind
        else {
            return;
        };
        let (old_start, old_length, start, length) = match axis {
            Axis::Vertical => (old.x, old.width, rect.x, rect.width),
            Axis::Horizontal => (old.y, old.height, rect.y, rect.height),
        };
        let position = f64::from(old_start) + ratio * f64::from(old_length);
        let moved = (position - f64::from(start)) / f64::from(length);
        // Not a number without any length, so there is nothing to keep.
        let ratio = if moved.is_nan() {
            ratio
        } else {
            moved.clamp(0.0, 1.0)
        };
        self.set_ratio(id, ratio);
        let (a, b) = if vacant.contains(&first) || vacant.contains(&second) {
            (rect, rect)
        } else {
            divide(rect, axis, (f64::from(length) * ratio) as i32)
        };
        self.keep_dividers(first, a, vacant);
        self.keep_dividers(second, b, vacant);
    }

    /// The least room each node needs.
    fn min_sizes(&self, root: NodeId, strip: i32) -> BTreeMap<NodeId, (i32, i32)> {
        let mut sizes = BTreeMap::new();
        // Children come after their parents, so go backwards.
        for id in self.below(root).into_iter().rev() {
            let size = match self.node(id).kind {
                Kind::Leaf(_) | Kind::Receptacle => (MIN_CELL, MIN_CELL),
                Kind::Split { .. } if self.is_tabbed(id) => (MIN_CELL, MIN_CELL + strip),
                Kind::Split {
                    axis,
                    first,
                    second,
                    ..
                } => {
                    let (a, b): ((i32, i32), (i32, i32)) = (sizes[&first], sizes[&second]);
                    match axis {
                        Axis::Vertical => (a.0 + b.0, a.1.max(b.1)),
                        Axis::Horizontal => (a.0.max(b.0), a.1 + b.1),
                    }
                }
            };
            sizes.insert(id, size);
        }
        sizes
    }

    /// Gives every node of a desktop its rectangle. In a monocle layout that is
    /// the same one for all. Tabs start below a strip of that height.
    pub(crate) fn layout(&mut self, desktop: DesktopId, rect: Rect, is_monocle: bool, strip: i32) {
        if let Some(root) = self.root(desktop) {
            let (width, height) = (rect.width.max(0), rect.height.max(0));
            let rect = Rect::new(rect.x, rect.y, width, height);
            let vacant = self.drop_presels(root);
            if is_monocle {
                for id in self.below(root) {
                    self.node_mut(id).rect = rect;
                }
                return;
            }
            let min = self.min_sizes(root, strip);
            let needs = Needs { min, vacant, strip };
            // A ratio that changes to respect a minimum size can round to
            // another pixel in the next layout. Settle now, so that windows do
            // not move later. Two or three rounds do, the limit is for safety.
            for _ in 0..10 {
                if !self.layout_node(root, rect, &needs) {
                    break;
                }
            }
        }
    }

    /// Returns whether any ratio changed.
    fn layout_node(&mut self, id: NodeId, rect: Rect, needs: &Needs) -> bool {
        let Needs { min, vacant, strip } = needs;
        self.node_mut(id).rect = rect;
        let Kind::Split {
            axis,
            ratio,
            first,
            second,
        } = self.node(id).kind
        else {
            return false;
        };
        if self.is_tabbed(id) {
            let tabs = self.leaves_below(id).into_iter();
            // A single one has nothing to tell apart.
            let has_strip = tabs.filter(|id| !vacant.contains(id)).count() > 1;
            let strip = if has_strip { *strip } else { 0 };
            let strip = strip.min(rect.height / 2);
            let rect = Rect::new(rect.x, rect.y + strip, rect.width, rect.height - strip);
            for tab in self.below(id).into_iter().skip(1) {
                self.node_mut(tab).rect = rect;
            }
            return false;
        }
        if vacant.contains(&first) || vacant.contains(&second) {
            // The other one gets all the room.
            let changed = self.layout_node(first, rect, needs);
            return self.layout_node(second, rect, needs) || changed;
        }
        let (min_first, min_second) = (min[&first], min[&second]);
        let (length, min_first, min_second) = match axis {
            Axis::Vertical => (rect.width, min_first.0, min_second.0),
            Axis::Horizontal => (rect.height, min_first.1, min_second.1),
        };
        let mut changed = false;
        let mut fence = (f64::from(length) * ratio) as i32;
        if min_first + min_second <= length {
            let clamped = fence.clamp(min_first, length - min_second);
            if clamped != fence {
                fence = clamped;
                changed = true;
                self.set_ratio(id, f64::from(fence) / f64::from(length));
            }
        }
        let (a, b) = divide(rect, axis, fence);
        changed |= self.layout_node(first, a, needs);
        changed |= self.layout_node(second, b, needs);
        changed
    }
}
