//! What had the focus, ported from bspwm's `history.c`.

use std::cell::Cell;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{DesktopId, NodeId};

/// A node, or a desktop without a focused one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Place {
    pub(crate) desktop: DesktopId,
    pub(crate) node: Option<NodeId>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct History {
    /// Most recent last, and each only once.
    places: Vec<Place>,
    /// Set by `zbspc wm -h off`, to walk through the history without changing it.
    pub(crate) paused: bool,
    /// Where that walk is.
    needle: Cell<Option<Place>>,
}

impl History {
    /// Notes the focus of a desktop. `is_shown` tells whether that desktop is the
    /// one with the keyboard. Otherwise the place goes after others there, or on
    /// the same monitor, which has the desktops `near`.
    pub(crate) fn record(&mut self, place: Place, is_shown: bool, near: &[DesktopId]) {
        if self.paused {
            return;
        }
        if is_shown {
            self.needle.set(None);
        }
        // As in bspwm, a desktop without focus is only noted when the focus comes
        // from another one, not when its last window was hidden.
        let newest = self.places.last();
        if place.node.is_none() && newest.is_some_and(|last| last.desktop == place.desktop) {
            return;
        }
        let old = self.places.iter().position(|other| *other == place);
        if old.is_some_and(|old| old + 1 == self.places.len()) {
            return;
        }
        let is_near = |other: &Place| near.contains(&other.desktop);
        let mut places = self.places.iter();
        let at = if is_shown {
            self.places.len()
        } else if place.node.is_none() {
            places.rposition(is_near).map_or(0, |last| last + 1)
        } else {
            let last = places.rposition(|other| other.desktop == place.desktop);
            let first = || self.places.iter().position(is_near);
            last.map_or_else(|| first().unwrap_or(0), |last| last + 1)
        };
        self.places.insert(at, place);
        if let Some(old) = old {
            self.places.remove(old);
        }
    }

    pub(crate) fn newest_first(&self) -> impl Iterator<Item = Place> {
        self.places.iter().rev().copied()
    }

    /// Finds an earlier or later place.
    pub(crate) fn recall(&self, older: bool, fits: impl Fn(&Place) -> bool) -> Option<Place> {
        let needle = self.needle.get().filter(|_| self.paused);
        let start = needle.and_then(|place| self.places.iter().position(|&other| other == place));
        let start = start.or(self.places.len().checked_sub(1))?;
        let found = if older {
            self.places[..=start].iter().rev().copied().find(fits)
        } else {
            self.places[start..].iter().copied().find(fits)
        };
        // As in bspwm, a failed search still sets where the next one starts.
        let next = found.filter(|_| self.paused);
        self.needle.set(next.or(Some(self.places[start])));
        found
    }

    /// Removes places that no longer exist.
    pub(crate) fn forget(&mut self, gone: impl Fn(&Place) -> bool) {
        if let Some(needle) = self.needle.get().filter(&gone) {
            let before = self.places.iter().take_while(|place| **place != needle);
            let before = before.copied().filter(|place| !gone(place));
            self.needle.set(before.last());
        }
        self.places.retain(|place| !gone(place));
    }

    /// Fixes a history that comes from a file.
    pub(crate) fn repair(&mut self, exists: impl Fn(&Place) -> bool) {
        let mut seen = BTreeSet::new();
        self.places.reverse();
        self.places
            .retain(|place| exists(place) && seen.insert(*place));
        self.places.reverse();
        let needle = self.needle.get();
        self.needle
            .set(needle.filter(|place| self.places.contains(place)));
    }
}
