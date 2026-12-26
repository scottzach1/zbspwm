//! Node selectors, such as `@parent/first`, `biggest.!marked` or `west#last`.

use std::collections::BTreeMap;

use crate::command::{direction, flag};
use crate::{Axis, Direction, NodeId, State};

/// Picks a node, seen from a reference, which is the focused node by default.
#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    /// In `a#b`, `b` is seen from `a`. Not nested, since a long one would need a
    /// deep recursion.
    parts: Vec<(Base, Filter)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Base {
    Direction(Direction),
    Next,
    Prev,
    Older,
    Newer,
    Newest,
    Any,
    FirstAncestor,
    Biggest,
    Smallest,
    Focused,
    Path { from_root: bool, steps: Vec<Step> },
    Id(NodeId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    First,
    Second,
    Parent,
    Brother,
    /// The closest split whose divider is on that side.
    Fence(Direction),
}

/// Properties that a node must have, or must not have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter(Vec<(Property, bool)>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Property {
    Automatic,
    Focused,
    /// Focused on its desktop. bspwm also asks this of the desktop itself, so
    /// the negation holds for no node while there is one desktop.
    Active,
    Leaf,
    Window,
    /// Holds for every node while there is one desktop.
    Local,
    /// Holds for every window until there are other states and layers.
    Tiled,
    /// Holds for no window until there are other states and layers.
    Special,
    /// Holds for no node until there are hidden and sticky ones.
    Never,
    Flag(crate::Flag),
    SameClass,
    DescendantOf,
    AncestorOf,
    Split(Axis),
}

impl Filter {
    /// Parses modifiers without the first dot, such as `marked.!window`.
    /// The first one of a name counts, as in bspwm.
    fn parse(text: &str) -> Option<Self> {
        let split = |word| match str::strip_prefix(word, '!') {
            Some(name) => (name, false),
            None => (word, true),
        };
        let parse = |(name, wanted)| {
            let property = match name {
                "automatic" => Property::Automatic,
                "focused" => Property::Focused,
                "active" => Property::Active,
                "leaf" => Property::Leaf,
                "window" => Property::Window,
                "local" => Property::Local,
                "tiled" | "normal" => Property::Tiled,
                "pseudo_tiled" | "floating" | "fullscreen" | "below" | "above" | "urgent" => {
                    Property::Special
                }
                "hidden" | "sticky" => Property::Never,
                "same_class" => Property::SameClass,
                "descendant_of" => Property::DescendantOf,
                "ancestor_of" => Property::AncestorOf,
                "horizontal" => Property::Split(Axis::Horizontal),
                "vertical" => Property::Split(Axis::Vertical),
                name => Property::Flag(flag(name)?),
            };
            Some((property, wanted))
        };
        let words: BTreeMap<_, _> = text.split('.').rev().map(split).collect();
        words
            .into_iter()
            .map(parse)
            .collect::<Option<_>>()
            .map(Self)
    }

    /// Parses a filter on its own, such as `.window`.
    pub fn parse_alone(text: &str) -> Option<Self> {
        Self::parse(text.strip_prefix('.')?)
    }
}

impl Selector {
    /// Parses a selector. `source` is the command, for the error message.
    pub fn parse(source: &str, text: &str) -> Result<Self, String> {
        let part = |part: &str| {
            let (base, filter) = match part.split_once('.') {
                Some((base, modifiers)) => {
                    let filter = Filter::parse(modifiers);
                    let error = || format!("{source}: Invalid modifier found in '{part}'.\n");
                    (base, filter.ok_or_else(error)?)
                }
                None => (part, Filter::default()),
            };
            let base = Base::parse(base);
            let error = || format!("{source}: Invalid descriptor found in '{part}'.\n");
            Ok((base.ok_or_else(error)?, filter))
        };
        let parts = text.split('#').map(part).collect::<Result<_, String>>()?;
        Ok(Self { parts })
    }
}

impl Base {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "next" => Self::Next,
            "prev" => Self::Prev,
            "older" | "last" => Self::Older,
            "newer" => Self::Newer,
            "newest" => Self::Newest,
            "any" => Self::Any,
            "first_ancestor" => Self::FirstAncestor,
            "biggest" => Self::Biggest,
            "smallest" => Self::Smallest,
            "focused" => Self::Focused,
            _ => {
                if let Some(path) = text.strip_prefix('@') {
                    let steps = path.split('/').filter(|step| !step.is_empty());
                    Self::Path {
                        from_root: path.starts_with('/'),
                        steps: steps.map(Step::parse).collect::<Option<_>>()?,
                    }
                } else if let Ok(dir) = direction(text) {
                    Self::Direction(dir)
                } else {
                    let id = match text.strip_prefix("0x").or(text.strip_prefix("0X")) {
                        // A sign would be accepted otherwise.
                        Some(hex) if hex.starts_with('+') => return None,
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => text.parse(),
                    };
                    Self::Id(NodeId(id.ok()?))
                }
            }
        })
    }
}

impl Step {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "first" | "1" => Self::First,
            "second" | "2" => Self::Second,
            "parent" => Self::Parent,
            "brother" => Self::Brother,
            _ => Self::Fence(direction(text).ok()?),
        })
    }
}

impl State {
    pub(crate) fn matches(&self, id: NodeId, from: Option<NodeId>, filter: &Filter) -> bool {
        let tree = self.tree();
        let Some(node) = tree.get(id) else {
            return false;
        };
        let window = tree.window(id);
        filter.0.iter().all(|&(property, wanted)| {
            let holds = match property {
                Property::Automatic => node.presel.is_none(),
                Property::Focused => self.focused() == Some(id),
                Property::Active => self.focused() == Some(id),
                Property::Leaf | Property::Window => window.is_some(),
                Property::Local => true,
                Property::Never => false,
                Property::Flag(flag) => node.flags.has(flag),
                Property::DescendantOf => from.is_some_and(|from| tree.contains(from, id)),
                Property::AncestorOf => from.is_some_and(|from| tree.contains(id, from)),
                Property::Split(axis) => tree.axis(id) == Some(axis),
                // For splits, bspwm accepts these when negated and refuses them
                // otherwise.
                Property::Tiled => window.is_some(),
                Property::Special => false,
                Property::SameClass => {
                    let other = from.and_then(|from| tree.window(from));
                    window.zip(other).is_some_and(|(a, b)| a.app_id == b.app_id)
                }
            };
            holds == wanted && (wanted || property != Property::Active)
        })
    }

    /// Finds the node that a selector names, if there is one.
    pub(crate) fn select(&self, selector: &Selector, from: Option<NodeId>) -> Option<NodeId> {
        let mut parts = selector.parts.iter();
        let (base, filter) = parts.next_back()?;
        let from = if parts.len() == 0 {
            from
        } else {
            // As in bspwm, this starts at the present focus, also after a `-f`.
            Some(parts.try_fold(self.focused(), |from, (base, filter)| {
                self.find(base, filter, from).map(Some)
            })??)
        };
        self.find(base, filter, from)
    }

    fn find(&self, base: &Base, filter: &Filter, from: Option<NodeId>) -> Option<NodeId> {
        let tree = self.tree();
        let fits = |id: &NodeId| self.matches(*id, from, filter);
        match base {
            Base::Direction(dir) => self.neighbor(from?, *dir, fits),
            Base::Next => tree.after(from?).into_iter().find(fits),
            Base::Prev => tree.after(from?).into_iter().rev().find(fits),
            Base::Older => self.recall(from, true, filter),
            Base::Newer => self.recall(from, false, filter),
            Base::Newest => self.history().iter().rev().copied().find(fits),
            Base::Any => tree.ids().into_iter().find(fits),
            Base::FirstAncestor => tree.ancestors(from?).find(fits),
            Base::Biggest => {
                // The first of several equal ones wins, so search backwards.
                let leaves = tree.leaves().into_iter().rev().filter(fits);
                leaves.max_by_key(|&id| self.area_of(id))
            }
            Base::Smallest => {
                let leaves = tree.leaves().into_iter().filter(fits);
                leaves.min_by_key(|&id| self.area_of(id))
            }
            Base::Focused => self.focused().filter(fits),
            Base::Id(id) => Some(*id).filter(fits),
            Base::Path { from_root, steps } => {
                let mut id = if *from_root { tree.root() } else { from }?;
                for step in steps {
                    id = match step {
                        Step::First => tree.children(id)?.0,
                        Step::Second => tree.children(id)?.1,
                        Step::Parent => tree.get(id)?.parent?,
                        Step::Brother => tree.brother(id)?,
                        Step::Fence(dir) => tree.fence(id, *dir)?,
                    };
                }
                Some(id).filter(fits)
            }
        }
    }
}
