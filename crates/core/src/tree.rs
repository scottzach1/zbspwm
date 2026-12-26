//! The binary space partitioning tree of one desktop. Insertion, removal and
//! layout are ported from bspwm's `tree.c`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::Rect;

/// The smallest cell bspwm gives a window.
const MIN_CELL: i32 = 32;

/// The most nodes accepted from a file, for over 500 windows.
const MAX_LOADED: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NodeId(pub u32);

/// `Vertical` puts children side by side, as in bspwm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    /// The compositor's name for the window. Stable across restarts.
    pub identifier: String,
    pub app_id: String,
    pub title: String,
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub parent: Option<NodeId>,
    /// Not saved. The next layout works it out again.
    #[serde(skip)]
    pub rect: Rect,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tree {
    root: Option<NodeId>,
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

impl Tree {
    pub fn root(&self) -> Option<NodeId> {
        self.root
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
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
            Kind::Split { .. } => None,
        }
    }

    pub fn window_mut(&mut self, id: NodeId) -> Option<&mut Window> {
        match &mut self.nodes.get_mut(&id)?.kind {
            Kind::Leaf(window) => Some(window),
            Kind::Split { .. } => None,
        }
    }

    /// Every node, parents before children and first before second.
    pub fn ids(&self) -> Vec<NodeId> {
        let mut ids = Vec::new();
        let mut stack: Vec<_> = self.root.into_iter().collect();
        while let Some(id) = stack.pop() {
            ids.push(id);
            if let Kind::Split { first, second, .. } = self.node(id).kind {
                stack.extend([second, first]);
            }
        }
        ids
    }

    /// Leaves from first to last.
    pub fn leaves(&self) -> Vec<NodeId> {
        let mut ids = self.ids();
        ids.retain(|&id| self.window(id).is_some());
        ids
    }

    /// Whether the links form one tree, for data that comes from a file.
    pub(crate) fn is_valid(&self) -> bool {
        // Layout is recursive, so a very deep tree could exhaust the stack.
        if self.nodes.len() > MAX_LOADED {
            return false;
        }
        let mut seen = BTreeSet::new();
        let mut stack: Vec<_> = self.root.map(|id| (id, None)).into_iter().collect();
        while let Some((id, parent)) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                return false;
            };
            if !seen.insert(id) || node.parent != parent || id.0 > self.last_id {
                return false;
            }
            if let Kind::Split {
                ratio,
                first,
                second,
                ..
            } = node.kind
            {
                if !(ratio > 0.0 && ratio < 1.0) {
                    return false;
                }
                stack.extend([(first, Some(id)), (second, Some(id))]);
            }
        }
        // 0 means "no window" in replies, and new nodes need room for their numbers.
        seen.len() == self.nodes.len() && !seen.contains(&NodeId(0)) && self.last_id <= u32::MAX / 2
    }

    fn is_descendant(&self, id: NodeId, ancestor: NodeId) -> bool {
        let mut parent = self.node(id).parent;
        while let Some(id) = parent {
            if id == ancestor {
                return true;
            }
            parent = self.node(id).parent;
        }
        false
    }

    fn add(&mut self, parent: Option<NodeId>, kind: Kind) -> NodeId {
        self.last_id += 1;
        let id = NodeId(self.last_id);
        self.nodes.insert(
            id,
            Node {
                parent,
                rect: Rect::default(),
                kind,
            },
        );
        id
    }

    /// Puts `new` where `old` was below `parent`.
    fn relink(&mut self, parent: Option<NodeId>, old: NodeId, new: NodeId) {
        match parent {
            None => self.root = Some(new),
            Some(parent) => {
                if let Kind::Split { first, second, .. } = &mut self.node_mut(parent).kind {
                    let slot = if *first == old { first } else { second };
                    *slot = new;
                }
            }
        }
        self.node_mut(new).parent = parent;
    }

    /// Splits `at` along its longest side and puts the window second. Splits the
    /// root when `at` does not exist.
    pub fn insert(&mut self, window: Window, at: Option<NodeId>, ratio: f64) -> NodeId {
        let at = at.filter(|at| self.nodes.contains_key(at)).or(self.root);
        let leaf = self.add(None, Kind::Leaf(window));
        let Some(at) = at else {
            self.root = Some(leaf);
            return leaf;
        };
        let Node { parent, rect, .. } = *self.node(at);
        let axis = longest_side(rect);
        let split = self.add(
            parent,
            Kind::Split {
                axis,
                ratio,
                first: at,
                second: leaf,
            },
        );
        self.relink(parent, at, split);
        self.node_mut(at).parent = Some(split);
        self.node_mut(leaf).parent = Some(split);
        leaf
    }

    /// Removes a leaf. Its sibling takes over the parent's place. Does nothing
    /// for any other node.
    pub fn remove(&mut self, id: NodeId) {
        if self.window(id).is_none() {
            return;
        }
        let Some(node) = self.nodes.remove(&id) else {
            return;
        };
        let Some(parent) = node.parent else {
            self.root = None;
            return;
        };
        let parent_node = self.nodes.remove(&parent).expect("node links are valid");
        let Kind::Split { first, second, .. } = parent_node.kind else {
            unreachable!()
        };
        let sibling = if first == id { second } else { first };
        self.relink(parent_node.parent, parent, sibling);
        if let Kind::Split { axis, .. } = &mut self.node_mut(sibling).kind {
            *axis = longest_side(parent_node.rect);
        }
    }

    /// Exchanges the places of two nodes. Returns false when that is impossible,
    /// because one is missing or contains the other.
    pub fn swap(&mut self, a: NodeId, b: NodeId) -> bool {
        let exist = self.nodes.contains_key(&a) && self.nodes.contains_key(&b);
        if !exist || a == b || self.is_descendant(a, b) || self.is_descendant(b, a) {
            return false;
        }
        let (pa, pb) = (self.node(a).parent, self.node(b).parent);
        if pa == pb {
            if let Some(Kind::Split { first, second, .. }) = pa.map(|p| &mut self.node_mut(p).kind)
            {
                std::mem::swap(first, second);
            }
            return true;
        }
        self.relink(pa, a, b);
        self.relink(pb, b, a);
        true
    }

    /// The least room each node needs.
    fn min_sizes(&self) -> BTreeMap<NodeId, (i32, i32)> {
        let mut sizes = BTreeMap::new();
        // Children come after their parents, so go backwards.
        for id in self.ids().into_iter().rev() {
            let size = match self.node(id).kind {
                Kind::Leaf(_) => (MIN_CELL, MIN_CELL),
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

    /// Gives every node its rectangle.
    pub fn layout(&mut self, rect: Rect) {
        if let Some(root) = self.root {
            let (width, height) = (rect.width.max(0), rect.height.max(0));
            let rect = Rect::new(rect.x, rect.y, width, height);
            self.layout_node(root, rect, &self.min_sizes());
        }
    }

    fn layout_node(&mut self, id: NodeId, rect: Rect, min: &BTreeMap<NodeId, (i32, i32)>) {
        self.node_mut(id).rect = rect;
        let Kind::Split {
            axis,
            ratio,
            first,
            second,
        } = self.node(id).kind
        else {
            return;
        };
        let (min_first, min_second) = (min[&first], min[&second]);
        let (length, min_first, min_second) = match axis {
            Axis::Vertical => (rect.width, min_first.0, min_second.0),
            Axis::Horizontal => (rect.height, min_first.1, min_second.1),
        };
        let mut fence = (f64::from(length) * ratio) as i32;
        if min_first + min_second <= length {
            let clamped = fence.clamp(min_first, length - min_second);
            if clamped != fence {
                fence = clamped;
                if let Kind::Split { ratio, .. } = &mut self.node_mut(id).kind {
                    *ratio = f64::from(fence) / f64::from(length);
                }
            }
        }
        let Rect {
            x,
            y,
            width,
            height,
        } = rect;
        let (a, b) = match axis {
            Axis::Vertical => (
                Rect::new(x, y, fence, height),
                Rect::new(x + fence, y, width - fence, height),
            ),
            Axis::Horizontal => (
                Rect::new(x, y, width, fence),
                Rect::new(x, y + fence, width, height - fence),
            ),
        };
        self.layout_node(first, a, min);
        self.layout_node(second, b, min);
    }
}
