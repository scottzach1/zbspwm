//! Moves windows to their places smoothly.

use std::time::{Duration, Instant};

use zbspwm_core::Rect;

/// The way of a window from one place to another.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    from: Rect,
    /// When it was first drawn, since windows can take a while to be ready.
    start: Option<Instant>,
    /// It took over from another one on the way.
    takes_over: bool,
}

/// Where something is on screen, and where it is going.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    target: Rect,
    drawn: Rect,
    motion: Option<Motion>,
}

impl Place {
    /// It is there at once.
    pub fn at(target: Rect) -> Self {
        Self {
            target,
            drawn: target,
            motion: None,
        }
    }

    /// It opens from somewhere else.
    pub fn opening(from: Rect, target: Rect) -> Self {
        let mut place = Self::at(from);
        place.go_to(target, Instant::now());
        place
    }

    pub fn target(&self) -> Rect {
        self.target
    }

    pub fn is_moving(&self) -> bool {
        self.motion.is_some()
    }

    /// Sends it to another place, from where it is now.
    pub fn go_to(&mut self, target: Rect, now: Instant) {
        if self.target == target {
            return;
        }
        self.target = target;
        let takes_over = self.motion.is_some_and(|motion| motion.start.is_some());
        self.motion = Some(Motion {
            from: self.drawn,
            // At once, or it would stand still while new targets keep coming.
            start: takes_over.then_some(now),
            takes_over,
        });
    }

    /// Where to draw it now.
    pub fn draw(&mut self, now: Instant, duration: Duration) -> Rect {
        let Some(motion) = &mut self.motion else {
            return self.drawn;
        };
        let passed = now.saturating_duration_since(*motion.start.get_or_insert(now));
        if passed >= duration {
            *self = Self::at(self.target);
            return self.drawn;
        }
        let part = passed.as_secs_f64() / duration.as_secs_f64();
        // A slow start each time would hold back a window that a held key moves.
        let part = if motion.takes_over {
            1.0 - (1.0 - part).powi(3)
        } else if part < 0.5 {
            4.0 * part.powi(3)
        } else {
            1.0 - (2.0 - 2.0 * part).powi(3) / 2.0
        };
        let (from, to) = (motion.from, self.target);
        let mix = |from: i32, to: i32| from + (f64::from(to - from) * part).round() as i32;
        // From the edges, so that those of two neighbours stay together.
        let (x, y) = (mix(from.x, to.x), mix(from.y, to.y));
        let right = mix(from.x + from.width, to.x + to.width);
        let bottom = mix(from.y + from.height, to.y + to.height);
        // River takes a size of zero for none at all.
        self.drawn = Rect::new(x, y, (right - x).max(1), (bottom - y).max(1));
        self.drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DURATION: Duration = Duration::from_millis(200);

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn goes_from_one_place_to_another() {
        let (start, to) = (Instant::now(), Rect::new(100, 0, 400, 300));
        let mut place = Place::at(Rect::new(0, 0, 800, 300));
        place.go_to(to, start);
        assert!(place.is_moving());
        // The time runs from the first picture.
        for (ms, expected) in [
            (0, Rect::new(0, 0, 800, 300)),
            (100, Rect::new(50, 0, 600, 300)),
            (199, to),
            (200, to),
        ] {
            assert_eq!(
                place.draw(after(start, 50 + ms), DURATION),
                expected,
                "{ms}"
            );
            assert_eq!(place.is_moving(), ms < 200);
        }
    }

    #[test]
    fn turns_on_the_way_without_a_jump() {
        let start = Instant::now();
        let mut place = Place::at(Rect::new(0, 0, 100, 100));
        place.go_to(Rect::new(1000, 0, 100, 100), start);
        place.draw(start, DURATION);
        let half = place.draw(after(start, 100), DURATION);
        assert_eq!(half.x, 500);
        place.go_to(Rect::new(0, 0, 100, 100), after(start, 100));
        assert_eq!(place.draw(after(start, 100), DURATION), half);
        // It does not start slowly again.
        assert!(place.draw(after(start, 120), DURATION).x < 400);
        assert_eq!(place.draw(after(start, 300), DURATION).x, 0);
    }

    #[test]
    fn gets_on_while_targets_keep_coming() {
        let start = Instant::now();
        let mut place = Place::at(Rect::new(0, 0, 100, 100));
        for ms in 0..200 {
            place.go_to(Rect::new(1000 + ms as i32, 0, 100, 100), after(start, ms));
            place.draw(after(start, ms + 1), DURATION);
        }
        assert!(place.draw(after(start, 200), DURATION).x > 900);
    }

    #[test]
    fn keeps_neighbours_together() {
        let start = Instant::now();
        let mut left = Place::at(Rect::new(0, 0, 1001, 100));
        let mut right = Place::opening(Rect::new(1007, 0, 0, 100), Rect::new(507, 0, 500, 100));
        left.go_to(Rect::new(0, 0, 501, 100), start);
        for ms in (0..=200).step_by(7) {
            let now = after(start, ms);
            let (left, right) = (left.draw(now, DURATION), right.draw(now, DURATION));
            assert_eq!(right.x - left.width, 6, "{ms}");
            assert!(right.width > 0);
        }
    }

    #[test]
    fn needs_no_time_without_a_duration() {
        let (now, to) = (Instant::now(), Rect::new(5, 5, 50, 50));
        let mut place = Place::opening(Rect::default(), to);
        assert_eq!(place.draw(now, Duration::ZERO), to);
        assert!(!place.is_moving());
    }
}
