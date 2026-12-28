//! Tells the log what river has to wait for, and which windows keep another size.
//! App ids are quoted, because a program can choose any. Titles can be private, so they
//! are never written.

use std::time::{Duration, Instant};

use zbspwm_core::{Mode, NodeId, Window};

use super::River;
use crate::log;

/// How long river waits for windows to answer in each sequence.
const PATIENCE: Duration = Duration::from_millis(100);

/// The last manage sequence.
pub(super) struct Sequence {
    pub(super) started: Instant,
    pub(super) finished: Instant,
}

/// Whether to write about something again that has happened so many times.
fn is_worth_a_line(count: u32) -> bool {
    count > 0 && 10_u32.pow(count.ilog10()) == count
}

/// The sizes that a window accepts, where 0 is no limit.
fn limits(window: &Window) -> String {
    let limit = |name, (width, height)| match (width, height) {
        (0, 0) => format!("no {name}"),
        _ => format!("{name} {width}x{height}"),
    };
    let (min, max) = (window.min_size, window.max_size);
    format!("{}, {}", limit("minimum", min), limit("maximum", max))
}

impl River {
    /// Remembers what a window has to answer in this sequence. While river still waits
    /// for an earlier answer, a window that is told something now is hardly the reason.
    pub(super) fn note_told(&mut self, node: NodeId, change: &'static str) {
        if self.was_late {
            return;
        }
        let told = self.told.entry(node).or_default();
        if !told.contains(&change) {
            told.push(change);
        }
    }

    pub(super) fn name_of_node(&self, node: NodeId) -> String {
        let window = self.windows.iter().find(|w| w.node == Some(node));
        let app_id = window.map_or("", |window| &window.info.app_id);
        format!("{app_id:?} 0x{:08X}", node.0)
    }

    /// Looks at what came of a manage sequence, once the first render sequence starts.
    pub(super) fn check_answers(&mut self) {
        let Some(Sequence { started, finished }) = self.sequence.take() else {
            return;
        };
        let waited = finished.elapsed();
        self.was_late = waited >= PATIENCE;
        if !self.told.is_empty() || self.was_late {
            log::debug(|| {
                let told = self.told.iter();
                let told = told.map(|(node, what)| {
                    format!("{} ({})", self.name_of_node(*node), what.join(", "))
                });
                format!(
                    "sequence: {} us here, then {} us in river, for {}",
                    (finished - started).as_micros(),
                    waited.as_micros(),
                    told.collect::<Vec<_>>().join(", "),
                )
            });
        }
        if self.was_late {
            self.blame(waited);
        } else {
            self.check_sizes();
        }
    }

    /// River does not tell which window it waited for, so this names all that it can be.
    /// The one that is there most often comes first, and decides whether to write.
    fn blame(&mut self, waited: Duration) {
        let mut suspects = Vec::new();
        for window in &mut self.windows {
            let Some((node, told)) = window.node.and_then(|n| Some((n, self.told.get(&n)?))) else {
                continue;
            };
            // It has taken the new size, which was the answer.
            if told.contains(&"size") && window.size == window.proposed {
                continue;
            }
            window.late += 1;
            let (app_id, told, count) = (&window.info.app_id, told.join(", "), window.late);
            let times = if count == 1 { "time" } else { "times" };
            let name = format!("{app_id:?} 0x{:08X} (new {told}, {count} {times})", node.0);
            suspects.push((count, name));
        }
        suspects.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        let most = suspects.first().map_or_else(
            || {
                self.late_alone += 1;
                self.late_alone
            },
            |(count, _)| *count,
        );
        if !is_worth_a_line(most) {
            return;
        }
        let names: Vec<_> = suspects.into_iter().map(|(_, name)| name).collect();
        let names = match names.join(" or ") {
            names if names.is_empty() => "but zbspwm did not tell one anything".into(),
            names => format!("probably {names}"),
        };
        let waited = waited.as_millis();
        log::warning(format_args!(
            "river waited {waited} ms for a window to answer, {names}"
        ));
    }

    /// Writes once about each window that has another size than it was given. One that
    /// was only just told may still be on its way.
    fn check_sizes(&mut self) {
        for window in &mut self.windows {
            let Some(node) = window.node else { continue };
            let is_new = self.told.get(&node).is_some_and(|t| t.contains(&"size"));
            let is_moving = window.glide.is_some_and(|glide| glide.is_moving());
            // The others choose their size, or river does.
            let is_given = matches!(window.mode, Some(Mode::Tiled | Mode::Fullscreen));
            let is_shown = self.shown.iter().any(|p| p.node == node);
            if window.odd_size || is_new || is_moving || !is_given || !is_shown {
                continue;
            }
            if window.filled.is_none()
                && let Some((actual, proposed)) = window.size.zip(window.proposed)
                && actual != proposed
            {
                window.odd_size = true;
                log::warning(format_args!(
                    "{:?} 0x{:08X} stays at {}x{} instead of {}x{} ({})",
                    window.info.app_id,
                    node.0,
                    actual.0,
                    actual.1,
                    proposed.0,
                    proposed.1,
                    limits(&window.info),
                ));
            }
        }
    }

    /// Notes other limits for the size of a window that is already open.
    pub(super) fn note_limits(&self, window: &Window, node: NodeId) {
        log::debug(|| {
            let name = self.name_of_node(node);
            format!("{name} has other limits now: {}", limits(window))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::is_worth_a_line;

    #[test]
    fn repeats_itself_ever_less() {
        let written: Vec<_> = (0..=1000).filter(|count| is_worth_a_line(*count)).collect();
        assert_eq!(written, [1, 10, 100, 1000]);
    }
}
