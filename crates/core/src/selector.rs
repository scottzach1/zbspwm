//! Node selectors, such as `@parent/first`, `biggest.!marked` or `west#last`.

use std::collections::{BTreeMap, BTreeSet};

use crate::command::{direction, flag};
use crate::desktop::parse_id;
use crate::history::Place;
use crate::{Axis, DesktopSelector, Direction, Layer, Mode, NodeId, State};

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
    /// From the root or the focused node of a desktop, or from the reference.
    Path {
        desktop: Option<DesktopSelector>,
        from_root: bool,
        steps: Vec<Step>,
    },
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
    /// Focused on a desktop on screen. The negation needs neither to hold.
    Active,
    Leaf,
    Window,
    /// On the same desktop as the reference.
    Local,
    Mode(Mode),
    Layer(Layer),
    /// Never holds, as river does not tell.
    Urgent,
    Flag(crate::Flag),
    SameClass,
    /// Tabs of the same split, which can be the reference too. A window that is hidden
    /// or floats is none meanwhile. Not in bspwm.
    SameTabs,
    DescendantOf,
    AncestorOf,
    Split(Axis),
}

/// Parses modifiers without the first dot, such as `marked.!window`. The first
/// one of a name counts, as in bspwm.
pub(crate) fn modifiers<P>(
    text: &str,
    property: impl Fn(&str) -> Option<P>,
) -> Option<Vec<(P, bool)>> {
    let split = |word| match str::strip_prefix(word, '!') {
        Some(name) => (name, false),
        None => (word, true),
    };
    let words: BTreeMap<_, _> = text.split('.').rev().map(split).collect();
    let words = words.into_iter();
    words
        .map(|(name, wanted)| Some((property(name)?, wanted)))
        .collect()
}

impl Filter {
    fn parse(text: &str) -> Option<Self> {
        let property = |name: &str| {
            Some(match name {
                "automatic" => Property::Automatic,
                "focused" => Property::Focused,
                "active" => Property::Active,
                "leaf" => Property::Leaf,
                "window" => Property::Window,
                "local" => Property::Local,
                "tiled" => Property::Mode(Mode::Tiled),
                "pseudo_tiled" => Property::Mode(Mode::PseudoTiled),
                "floating" => Property::Mode(Mode::Floating),
                "fullscreen" => Property::Mode(Mode::Fullscreen),
                "below" => Property::Layer(Layer::Below),
                "normal" => Property::Layer(Layer::Normal),
                "above" => Property::Layer(Layer::Above),
                "urgent" => Property::Urgent,
                "same_class" => Property::SameClass,
                "same_tabs" => Property::SameTabs,
                "descendant_of" => Property::DescendantOf,
                "ancestor_of" => Property::AncestorOf,
                "horizontal" => Property::Split(Axis::Horizontal),
                "vertical" => Property::Split(Axis::Vertical),
                name => Property::Flag(flag(name)?),
            })
        };
        modifiers(text, property).map(Self)
    }

    /// Parses a filter on its own, such as `.window`.
    pub fn parse_alone(text: &str) -> Option<Self> {
        Self::parse(text.strip_prefix('.')?)
    }
}

impl Selector {
    /// Parses a selector. `source` is the command, for the error message.
    pub fn parse(source: &str, text: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut rest = Some(text);
        while let Some(text) = rest {
            // The desktop in `@next#last:/` can have a reference too.
            let hash = match (text.rfind('@'), text.rfind('#'), text.rfind(':')) {
                (Some(path), Some(hash), Some(colon)) if path < hash && hash < colon => {
                    let before = path.checked_sub(1);
                    before.filter(|&at| text.as_bytes()[at] == b'#')
                }
                (_, hash, _) => hash,
            };
            let part = hash.map_or(text, |hash| &text[hash + 1..]);
            rest = hash.map(|hash| &text[..hash]);
            parts.push(Self::parse_part(source, part)?);
        }
        parts.reverse();
        Ok(Self { parts })
    }

    fn parse_part(source: &str, part: &str) -> Result<(Base, Filter), String> {
        let path = part.strip_prefix('@');
        let (desktop, rest) = match path.and_then(|path| path.rsplit_once(':')) {
            Some((desktop, path)) => {
                let desktop = DesktopSelector::parse(source, desktop)?;
                (Some(desktop), path)
            }
            None => (None, path.unwrap_or(part)),
        };
        let (base, filter) = match rest.split_once('.') {
            Some((base, modifiers)) => {
                let filter = Filter::parse(modifiers);
                let error = || format!("{source}: Invalid modifier found in '{part}'.\n");
                (base, filter.ok_or_else(error)?)
            }
            None => (rest, Filter::default()),
        };
        let base = if path.is_some() {
            Base::parse_path(desktop, base)
        } else {
            Base::parse(base)
        };
        let error = || format!("{source}: Invalid descriptor found in '{part}'.\n");
        Ok((base.ok_or_else(error)?, filter))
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
                if let Ok(dir) = direction(text) {
                    Self::Direction(dir)
                } else {
                    Self::Id(NodeId(parse_id(text)?))
                }
            }
        })
    }

    fn parse_path(desktop: Option<DesktopSelector>, path: &str) -> Option<Self> {
        let steps = path.split('/').filter(|step| !step.is_empty());
        Some(Self::Path {
            desktop,
            from_root: path.starts_with('/'),
            steps: steps.map(Step::parse).collect::<Option<_>>()?,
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
    pub(crate) fn matches(&self, place: Place, from: Place, filter: &Filter) -> bool {
        let tree = self.tree();
        let Some((id, node)) = place.node.and_then(|id| Some((id, tree.get(id)?))) else {
            return false;
        };
        let window = tree.window(id);
        let is_shown = place.desktop == self.shown();
        let is_active = self.is_active(place.desktop);
        let has_focus = self.desktop(place.desktop).focus == Some(id);
        filter.0.iter().all(|&(property, wanted)| {
            let holds = match property {
                Property::Automatic => node.presel.is_none(),
                Property::Focused => has_focus && is_shown,
                Property::Active if wanted => has_focus && is_active,
                Property::Active => has_focus || is_active,
                Property::Leaf => tree.children(id).is_none(),
                Property::Window => window.is_some(),
                Property::Local => place.desktop == from.desktop,
                Property::Flag(flag) => tree.has_flag(id, flag),
                Property::DescendantOf => from.node.is_some_and(|from| tree.contains(from, id)),
                Property::AncestorOf => from.node.is_some_and(|from| tree.contains(id, from)),
                Property::Split(axis) => tree.axis(id) == Some(axis),
                // For splits, bspwm accepts these when negated and refuses them
                // otherwise.
                Property::Mode(mode) => window.is_some() && node.shape.mode == mode,
                Property::Layer(layer) => window.is_some() && node.shape.layer == layer,
                Property::Urgent => false,
                Property::SameTabs => {
                    let other = from.node.and_then(|from| {
                        let is_group = tree.has_flag(from, crate::Flag::Tabbed);
                        is_group.then_some(from).or(tree.group_of(from))
                    });
                    other.is_some() && tree.group_of(id) == other && !tree.is_vacant(id)
                }
                Property::SameClass => {
                    let other = from.node.and_then(|from| tree.window(from));
                    window.zip(other).is_some_and(|(a, b)| a.app_id == b.app_id)
                }
            };
            holds == wanted
        })
    }

    /// Finds the node that a selector names, if there is one. The root of an empty
    /// desktop is a place without a node.
    pub(crate) fn select(&self, selector: &Selector, from: Place) -> Option<Place> {
        let mut parts = selector.parts.iter();
        let (base, filter) = parts.next_back()?;
        let from = if parts.len() == 0 {
            from
        } else {
            // As in bspwm, this starts at the present focus, also after a `-f`.
            parts.try_fold(self.here(), |from, (base, filter)| {
                self.find(base, filter, from)
            })?
        };
        self.find(base, filter, from)
    }

    /// Every node of every desktop, in the order given for one of them.
    fn everywhere(
        &self,
        nodes: impl Fn(&Self, crate::DesktopId) -> Vec<NodeId>,
    ) -> impl DoubleEndedIterator<Item = Place> {
        let on = |desktop| {
            let nodes = nodes(self, desktop).into_iter();
            nodes.map(move |id| Place {
                desktop,
                node: Some(id),
            })
        };
        let ids = self.desktops().iter().map(|desktop| desktop.id);
        ids.flat_map(on).collect::<Vec<_>>().into_iter()
    }

    /// Every other node, starting after `from` and going round all desktops.
    fn after(&self, from: Place) -> Vec<Place> {
        let mut places: Vec<_> = self
            .everywhere(|state, desktop| state.tree().in_order(desktop))
            .collect();
        let position = if from.node.is_some() {
            places.iter().position(|&place| place == from)
        } else {
            // Without a focus, start with the next desktop. This one can still have
            // hidden windows, which only count if there are no others.
            if places.iter().any(|place| place.desktop != from.desktop) {
                places.retain(|place| place.desktop != from.desktop);
            }
            let ids = self.desktops().iter().map(|desktop| desktop.id);
            let earlier: Vec<_> = ids.take_while(|&id| id != from.desktop).collect();
            let is_earlier = |place: &&Place| earlier.contains(&place.desktop);
            Some(places.iter().filter(is_earlier).count())
        };
        // An earlier action of the same command may have removed it.
        let Some(position) = position else {
            return Vec::new();
        };
        places.rotate_left(position);
        places.retain(|&place| place != from);
        places
    }

    fn find(&self, base: &Base, filter: &Filter, from: Place) -> Option<Place> {
        let tree = self.tree();
        let fits = |place: &Place| self.matches(*place, from, filter);
        let is_visible = |place: &Place| place.node.is_some_and(|id| !tree.is_hidden(id));
        let recall = |older| {
            let fits = |place: &Place| place.node != from.node && is_visible(place) && fits(place);
            self.history.recall(older, fits)
        };
        let leaves = || self.everywhere(|state, desktop| state.tree().ends(desktop));
        let covered = match base {
            Base::Biggest | Base::Smallest => self.covered(),
            _ => BTreeSet::new(),
        };
        let is_tiled = |place: &Place| {
            let is_shown = |id| !tree.is_vacant(id) && !covered.contains(&id);
            place.node.is_some_and(is_shown)
        };
        let area = |place: &Place| place.node.map_or(0, |id| self.area_of(id));
        match base {
            Base::Direction(dir) => self.neighbor(from, *dir, fits),
            Base::Next => self.after(from).into_iter().find(fits),
            Base::Prev => self.after(from).into_iter().rev().find(fits),
            Base::Older => recall(true),
            Base::Newer => recall(false),
            Base::Newest => {
                let mut places = self.history.newest_first();
                places.find(|place| is_visible(place) && fits(place))
            }
            Base::Any => self
                .everywhere(|state, desktop| state.tree().on_desktop(desktop))
                .find(fits),
            Base::FirstAncestor => {
                let ancestors = tree.ancestors(from.node?).map(Some);
                ancestors.map(|node| Place { node, ..from }).find(fits)
            }
            // The first of several equal ones wins, so search backwards.
            Base::Biggest => leaves()
                .rev()
                .filter(is_tiled)
                .filter(fits)
                .max_by_key(area),
            Base::Smallest => leaves().filter(is_tiled).filter(fits).min_by_key(area),
            Base::Focused => Some(self.here()).filter(fits),
            Base::Id(id) => self.place_of(*id).filter(fits),
            Base::Path {
                desktop: selector,
                from_root,
                steps,
            } => {
                let (desktop, start) = match selector {
                    Some(selector) => {
                        let desktop = self.find_desktop(selector, from.desktop).ok()?;
                        (desktop, self.desktop(desktop).focus)
                    }
                    None => (from.desktop, from.node),
                };
                let root = tree.root(desktop);
                let start = if *from_root { root } else { start };
                let step = |id, step: &Step| match step {
                    Step::First => Some(tree.children(id)?.0),
                    Step::Second => Some(tree.children(id)?.1),
                    Step::Parent => tree.get(id)?.parent,
                    Step::Brother => tree.brother(id),
                    Step::Fence(dir) => tree.fence(id, *dir),
                };
                let node = start.and_then(|start| steps.iter().try_fold(start, step));
                let place = Place { desktop, node };
                Some(place).filter(|place| root.is_none() || fits(place))
            }
        }
    }
}
