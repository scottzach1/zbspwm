//! Moves whole desktops sideways when a monitor shows another one.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use zbspwm_core::{Colored, DesktopId, Mode, NodeId, Placement, Rect};

use super::River;

/// A desktop that leaves the screen, as it was last shown.
struct Leaving {
    desktop: DesktopId,
    shown: Vec<Placement>,
    colored: Vec<Colored>,
    /// How far it is to the right of the one that comes.
    at: i32,
}

/// Desktops of a monitor next to each other, on the way to the one that it shows now.
pub(super) struct Slide {
    area: Rect,
    leaving: Vec<Leaving>,
    /// Windows that are on both desktops, such as sticky ones, stay where they are.
    staying: BTreeSet<NodeId>,
    /// How far the new desktop was from its place at the start, and when that was.
    from: i32,
    start: Option<Instant>,
    /// Where it was drawn last.
    offset: i32,
}

impl Slide {
    /// Goes to `desktop` from the one that `leaving` tells, and from where an earlier
    /// slide has got to.
    fn new(
        desktop: DesktopId,
        mut leaving: Leaving,
        is_to_the_right: bool,
        area: Rect,
        earlier: Option<Self>,
        now: Instant,
    ) -> Self {
        let start = earlier.as_ref().and_then(|slide| slide.start.map(|_| now));
        let offset = earlier.as_ref().map_or(0, |slide| slide.offset);
        let mut others = earlier.map_or(Vec::new(), |slide| slide.leaving);
        // One that has just left turns around.
        let known = others.iter().find(|other| other.desktop == desktop);
        let side = if is_to_the_right { 1 } else { -1 };
        let step = known.map_or(side * area.width, |other| other.at);
        leaving.at = 0;
        others.push(leaving);
        for other in &mut others {
            other.at -= step;
        }
        // Its place is taken.
        others.retain(|other| other.at != 0);
        Self {
            area,
            leaving: others,
            staying: BTreeSet::new(),
            from: offset + step,
            start,
            offset: offset + step,
        }
    }

    /// Goes on, and returns whether it is still on the way. Fast at first, so that it
    /// follows the key at once.
    fn go_on(&mut self, now: Instant, duration: Duration) -> bool {
        // From the first picture, since windows can take a while to be ready.
        let passed = now.saturating_duration_since(*self.start.get_or_insert(now));
        if passed >= duration {
            return false;
        }
        let left = 1.0 - passed.as_secs_f64() / duration.as_secs_f64();
        self.offset = (f64::from(self.from) * left.powi(3)).round() as i32;
        true
    }

    /// The part of a coloured place that is on this monitor, once it is moved.
    fn cut(&self, colored: &Colored, offset: i32) -> Option<Colored> {
        let (rect, area) = (colored.rect, self.area);
        let left = (rect.x + offset).max(area.x);
        let right = (rect.x + offset + rect.width).min(area.x + area.width);
        let rect = Rect::new(left, rect.y, right - left, rect.height);
        (rect.width > 0).then_some(Colored { rect, ..*colored })
    }
}

/// Whether it is on the monitor with this area.
fn is_within(colored: &Colored, area: Rect) -> bool {
    let rect = colored.rect;
    (area.x..area.x + area.width).contains(&rect.x)
        && (area.y..area.y + area.height).contains(&rect.y)
}

impl River {
    /// Starts to slide where a monitor shows another desktop than before. `before` is
    /// what was on screen then.
    pub(super) fn start_slides(
        &mut self,
        view: &[super::View],
        before: (&[Placement], &[Colored]),
        is_smooth: bool,
        now: Instant,
    ) {
        let mut earlier = std::mem::take(&mut self.slides);
        for &(monitor, desktop, area) in view {
            let old = self.view.iter().find(|old| old.0 == monitor);
            let Some(&(_, old, _)) = old.filter(|old| old.2 == area) else {
                continue;
            };
            let slide = earlier.remove(&monitor);
            if old == desktop {
                self.slides.extend(slide.map(|slide| (monitor, slide)));
                continue;
            }
            let desktops = self.state.desktops().iter();
            let desktops = desktops.filter(|other| other.monitor == monitor);
            let ids: Vec<_> = desktops.map(|desktop| desktop.id).collect();
            let place = |id| ids.iter().position(|other| *other == id);
            let Some((from, to)) = place(old).zip(place(desktop)).filter(|_| is_smooth) else {
                continue;
            };
            let was_shown = |node| before.0.iter().any(|p| p.node == node);
            let is_here = |p: &&Placement| self.state.monitor_of(p.node) == Some(monitor);
            let coming: Vec<_> = self.shown.iter().filter(is_here).collect();
            let tree = self.state.tree();
            let leaving = before.0.iter();
            let leaving = leaving.filter(|p| tree.desktop_of(p.node) == Some(old));
            let mut leaving = Leaving {
                desktop: old,
                shown: leaving.copied().collect(),
                colored: Vec::new(),
                at: 0,
            };
            // River keeps those in their place, and shows nothing else there.
            let is_full = |p: &Placement| p.mode == Mode::Fullscreen;
            if leaving.shown.iter().any(is_full) || coming.iter().any(|p| is_full(p)) {
                continue;
            }
            let staying = coming.iter().map(|p| p.node);
            let staying = staying.filter(|node| was_shown(*node)).collect();
            // Clicks on tabs are for the desktop that comes.
            let colored = before.1.iter();
            let colored = colored.filter(|colored| is_within(colored, area));
            leaving.colored = colored.map(|&c| Colored { tab: None, ..c }).collect();
            let mut slide = Slide::new(desktop, leaving, to > from, area, slide, now);
            slide.staying = staying;
            self.slides.insert(monitor, slide);
        }
    }

    /// Notes which windows on screen slide, also those that have just opened. Commands
    /// can change the state before the next picture.
    pub(super) fn note_sliding(&mut self) {
        self.sliding.clear();
        if self.slides.is_empty() {
            return;
        }
        for node in self.shown.iter().map(|p| p.node) {
            let monitor = self.state.monitor_of(node);
            let slide = monitor.and_then(|id| Some((id, self.slides.get(&id)?)));
            if let Some((monitor, _)) = slide.filter(|(_, s)| !s.staying.contains(&node)) {
                self.sliding.insert(node, monitor);
            }
        }
    }

    /// Moves all desktops that are on their way. Returns whether any still is, and
    /// whether one has arrived.
    pub(super) fn go_on_sliding(&mut self, now: Instant, duration: Duration) -> (bool, bool) {
        let count = self.slides.len();
        self.slides.retain(|_, slide| slide.go_on(now, duration));
        (!self.slides.is_empty(), self.slides.len() < count)
    }

    /// How far a window is from its place because its desktop slides, and the area
    /// that it cannot leave meanwhile.
    pub(super) fn slide_of(&self, node: NodeId) -> Option<(i32, Rect)> {
        let slide = self.slides.get(self.sliding.get(&node)?)?;
        Some((slide.offset, slide.area))
    }

    /// The place of a window whose desktop leaves the screen, and the same for it.
    pub(super) fn leaving(&self, node: NodeId) -> Option<(Placement, (i32, Rect))> {
        self.slides.values().find_map(|slide| {
            slide.leaving.iter().find_map(|pane| {
                let placement = pane.shown.iter().find(|p| p.node == node)?;
                Some((*placement, (slide.offset + pane.at, slide.area)))
            })
        })
    }

    /// The coloured places as they are on screen while desktops slide.
    pub(super) fn slide_colored(&self, colored: Vec<Colored>) -> Vec<Colored> {
        if self.slides.is_empty() {
            return colored;
        }
        let mut moved = Vec::new();
        for slide in self.slides.values() {
            for pane in &slide.leaving {
                let offset = slide.offset + pane.at;
                moved.extend(pane.colored.iter().filter_map(|c| slide.cut(c, offset)));
            }
        }
        for colored in colored {
            match self
                .slides
                .values()
                .find(|slide| is_within(&colored, slide.area))
            {
                Some(slide) => moved.extend(slide.cut(&colored, slide.offset)),
                None => moved.push(colored),
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(500, 0, 1000, 600);
    const DURATION: Duration = Duration::from_millis(200);

    fn leaving(id: u32) -> Leaving {
        Leaving {
            desktop: DesktopId(id),
            shown: Vec::new(),
            colored: Vec::new(),
            at: 0,
        }
    }

    fn places(slide: &Slide) -> Vec<(u32, i32)> {
        let places = slide.leaving.iter();
        places
            .map(|pane| (pane.desktop.0, slide.offset + pane.at))
            .collect()
    }

    #[test]
    fn the_old_desktop_leaves_where_the_new_one_does_not_come_from() {
        let start = Instant::now();
        for (is_to_the_right, side) in [(true, 1), (false, -1)] {
            let mut slide =
                Slide::new(DesktopId(2), leaving(1), is_to_the_right, AREA, None, start);
            // The time runs from the first picture.
            let start = start + DURATION;
            assert!(slide.go_on(start, DURATION));
            assert_eq!((slide.offset, places(&slide)), (side * 1000, vec![(1, 0)]));
            assert!(slide.go_on(start + DURATION / 2, DURATION));
            assert_eq!(slide.offset, side * 125);
            assert_eq!(places(&slide), [(1, side * -875)]);
            assert!(!slide.go_on(start + DURATION, DURATION));
        }
    }

    #[test]
    fn goes_on_or_back_without_a_jump() {
        let start = Instant::now();
        let half = start + DURATION / 2;
        let first = || {
            let mut slide = Slide::new(DesktopId(2), leaving(1), true, AREA, None, start);
            slide.go_on(start, DURATION);
            slide.go_on(half, DURATION);
            Some(slide)
        };
        let mut slide = Slide::new(DesktopId(3), leaving(2), true, AREA, first(), half);
        slide.go_on(half, DURATION);
        assert_eq!(slide.offset, 1125);
        assert_eq!(places(&slide), [(1, -875), (2, 125)]);
        let mut slide = Slide::new(DesktopId(1), leaving(2), false, AREA, first(), half);
        slide.go_on(half, DURATION);
        assert_eq!((slide.offset, places(&slide)), (-875, vec![(2, 125)]));
        // To another one on that side, which takes the place of the first.
        let mut slide = Slide::new(DesktopId(4), leaving(2), false, AREA, first(), half);
        slide.go_on(half, DURATION);
        assert_eq!((slide.offset, places(&slide)), (-875, vec![(2, 125)]));
    }

    #[test]
    fn colours_stay_on_their_monitor() {
        let slide = Slide::new(DesktopId(2), leaving(1), true, AREA, None, Instant::now());
        let colored = Colored {
            rect: Rect::new(600, 10, 200, 6),
            color: zbspwm_core::Color { r: 0, g: 0, b: 0 },
            tab: None,
        };
        let cut = |offset| {
            slide
                .cut(&colored, offset)
                .map(|c| (c.rect.x, c.rect.width))
        };
        assert_eq!(cut(0), Some((600, 200)));
        assert_eq!(cut(-200), Some((500, 100)));
        assert_eq!(cut(-300), None);
        assert_eq!(cut(850), Some((1450, 50)));
        assert_eq!(cut(900), None);
    }
}
