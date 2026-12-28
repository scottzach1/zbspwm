//! Runs random commands and checks what must always hold. The comparison with
//! bspwm cannot see mistakes that bspwm makes too.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test should stop at bad data"
)]

mod check;

use check::{Listener, check};
use zbspwm_core::{Command, Effect, NodeId, PointerAction, Rect, Screen, State, Window};

/// Xorshift, so that a failure can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    fn pick<'a>(&mut self, words: &[&'a str]) -> &'a str {
        words[self.below(words.len())]
    }
}

const DESKTOPS: &[&str] = &[
    "next",
    "prev",
    "last",
    "newer",
    "newest",
    "any",
    "focused",
    "a",
    "b",
    "2",
    "^1",
    "^3",
    "next.occupied",
    "any.!occupied",
    "next.local",
    "any.active.!focused",
    "right:^1",
    "next:focused",
];
const MONITORS: &[&str] = &[
    "next",
    "prev",
    "last",
    "newest",
    "east",
    "west",
    "focused",
    "^2",
    "left",
    "right",
    "next.occupied",
];
const NODES: &[&str] = &[
    "west",
    "east",
    "north",
    "south",
    "next",
    "prev",
    "last",
    "newer",
    "newest",
    "any",
    "biggest",
    "smallest",
    "first_ancestor",
    "focused",
    "@/",
    "@parent",
    "@brother",
    "@first",
    "@second",
    "@/1",
    "@/2/1",
    "@a:/",
    "@next:/2",
    "any.!local",
    "last.!window",
    "next.marked",
    "any.hidden",
    "any.sticky",
    "@parent.!hidden",
    "@parent#first_ancestor",
    "@brother.leaf",
    "next.same_tabs",
    "any.tabbed",
    "any.leaf.!window",
    "any.above",
];
const ACTIONS: &[&str] = &[
    "-f",
    "-f @/",
    "-f @parent",
    "-f NODE",
    "-s NODE",
    "-s NODE --follow",
    "-s any.hidden",
    "-s any.!local.hidden --follow",
    "-n NODE",
    "-n NODE --follow",
    "-d DESKTOP",
    "-d DESKTOP --follow",
    "-m MONITOR",
    "-m MONITOR --follow",
    "-p west",
    "-p ~south",
    "-p cancel",
    "-o 0.3",
    "-z right 40 0",
    "-z top 0 -300",
    "-y next",
    "-r 0.2",
    "-r +90",
    "-F vertical",
    "-R 90",
    "-E",
    "-B",
    "-C forward",
    "-C backward",
    "-g marked",
    "-g private",
    "-g locked",
    "-g hidden",
    "-g hidden",
    "-g hidden",
    "-g hidden=off",
    "-g sticky",
    "-t floating",
    "-t fullscreen",
    "-t ~pseudo_tiled",
    "-t tiled",
    "-v 5000 -20",
    "--tab NODE",
    "--tab NODE",
    "--tab NODE",
    "--untab",
    "--emphasis 3",
    "--emphasis 0.5",
    "-g tabbed",
    "-l above",
    "-l below",
    "-l normal",
    "-a",
    "-a NODE",
    "-i",
];
const OTHERS: &[&str] = &[
    "node NODE -c",
    "node NODE -k",
    "node any.leaf.!window -k",
    "desktop -a DESKTOP",
    "desktop DESKTOP -a",
    "rule -a a -o layer=above border=off",
    "rule -a a -o layer=below state=fullscreen",
    "scratchpad a",
    "scratchpad b",
    "desktop -f DESKTOP",
    "desktop -f DESKTOP",
    "desktop DESKTOP -s DESKTOP",
    "desktop -b next",
    "desktop DESKTOP -b prev",
    "desktop DESKTOP -n b",
    "desktop -r",
    "desktop DESKTOP -r",
    "desktop DESKTOP -s DESKTOP --follow",
    "desktop -m MONITOR",
    "desktop DESKTOP -m MONITOR --follow",
    "monitor -f MONITOR",
    "monitor MONITOR -s MONITOR",
    "monitor MONITOR -d a b c",
    "monitor MONITOR -a f",
    "monitor MONITOR -n x",
    "rule -a a -o monitor=MONITOR",
    "config -m MONITOR window_gap 3",
    "query -M -m MONITOR",
    "monitor -d a b",
    "monitor -d a b 2 d",
    "monitor -a e",
    "monitor -o b a",
    "desktop -l next",
    "desktop DESKTOP -l monocle",
    "rule -a a -o desktop=DESKTOP hidden=on",
    "rule -a a -o desktop=DESKTOP follow=on",
    "rule -a a -o node=NODE split_dir=north",
    "rule -a a -o state=fullscreen focus=off",
    "rule -a a -o node=NODE sticky=on state=floating",
    "rule -a a node=NODE focus=off",
    "rule -r head",
    "wm -h off",
    "wm -h on",
    "config window_gap 30",
    "config lone_window_max_width 500",
    "config tab_height 40",
    "config animation_duration 150",
    "config desktop_animation_duration 300",
    "config focus_follows_pointer true",
    "config presel_feedback false",
    "config -d DESKTOP window_gap 0",
    "config -m MONITOR top_padding 700",
    "config -d DESKTOP left_padding -30",
    "config right_monocle_padding 40",
    "config -n NODE border_width 12",
    "config -d DESKTOP border_width 0",
    "config single_monocle true",
    "config single_monocle false",
    "config borderless_singleton true",
    "config center_pseudo_tiled false",
    "config automatic_scheme alternate",
    "config automatic_scheme spiral",
    "config initial_polarity first_child",
    "config removal_adjustment false",
    "config directional_focus_tightness low",
    "query -T -m",
    "query --placements",
    "query -N -n NODE",
    "query -D -d DESKTOP",
];

fn command(random: &mut Random, ids: &[NodeId]) -> String {
    let mut text = if random.below(3) == 0 {
        random.pick(OTHERS).to_owned()
    } else {
        let target = if random.below(2) == 0 { " NODE" } else { "" };
        let mut text = format!("node{target}");
        for _ in 0..=random.below(3) {
            text = text + " " + random.pick(ACTIONS);
        }
        text
    };
    for (word, choices) in [
        ("NODE", NODES),
        ("DESKTOP", DESKTOPS),
        ("MONITOR", MONITORS),
    ] {
        while text.contains(word) {
            let by_id = word == "NODE" && !ids.is_empty() && random.below(3) == 0;
            let id = by_id.then(|| format!("0x{:X}", ids[random.below(ids.len())].0));
            let choice = id.unwrap_or_else(|| random.pick(choices).into());
            text = text.replacen(word, &choice, 1);
        }
    }
    text
}

/// What is being done, which also has to be known when that panics.
struct Step(String);

impl Drop for Step {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("stopped at {}", self.0);
        }
    }
}

#[test]
fn random_commands_keep_the_state_whole() {
    // More of them can be tried with ZBSPWM_SEEDS=NUMBER.
    let seeds = std::env::var("ZBSPWM_SEEDS").map_or(500, |seeds| seeds.parse().unwrap());
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for first in 1..=threads as u64 {
            scope.spawn(move || (first..=seeds).step_by(threads).for_each(random_commands));
        }
    });
}

fn random_commands(seed: u64) {
    let mut random = Random(seed * 0x9E37_79B9);
    let mut state = State::default();
    state.set_area(Rect::new(0, 0, 1280, 720));
    state.watch();
    let mut listener = Listener::new(&state);
    let mut windows = 0;
    let mut at = Step(String::new());
    let most = 2 + random.below(8);
    for step in 0..150 {
        match random.below(8) {
            // Now and then, screens come, go or change.
            7 if random.below(3) == 0 => {
                let mut screens = Vec::new();
                for (name, x) in [("left", 0), ("middle", 1280), ("right", 2000)] {
                    if random.below(2) == 0 {
                        let width = 700 + 300 * random.below(3) as i32;
                        let area = Rect::new(x, random.below(2) as i32 * 900, width, 720);
                        screens.push(Screen {
                            name: name.into(),
                            area,
                            free_area: area,
                        });
                    }
                }
                at.0 = format!("seed {seed}, step {step}: {screens:?}");
                state.set_screens(&screens);
                let mut expected: Vec<_> = screens.iter().map(|s| &s.name).collect();
                let mut found: Vec<_> = state.monitors().iter().map(|m| &m.screen).collect();
                expected.sort();
                found.sort();
                assert!(
                    screens.is_empty() || found == expected,
                    "{}: {found:?}",
                    at.0
                );
            }
            0 if windows < most => {
                at.0 = format!("seed {seed}, step {step}: open");
                state.add_window(Window {
                    app_id: random.pick(&["a", "b"]).into(),
                    ..Window::default()
                });
                windows += 1;
            }
            1 if windows > 0 => {
                let (id, _) = state.tree().windows().nth(random.below(windows)).unwrap();
                at.0 = format!("seed {seed}, step {step}: close {id:?}");
                state.remove_window(id);
                windows -= 1;
            }
            2 if windows > 0 => {
                // What the compositor reports about a window.
                let (id, _) = state.tree().windows().nth(random.below(windows)).unwrap();
                at.0 = format!("seed {seed}, step {step}: report about {id:?}");
                let size = |random: &mut Random| 1 + random.below(2000) as i32;
                match random.below(8) {
                    0 => state.set_fullscreen(id, true),
                    1 => state.set_fullscreen(id, false),
                    2 => _ = state.focus(id),
                    3 => state.focus_with_pointer(id),
                    4 | 5 => {
                        let mut place = || {
                            (
                                random.below(2900) as i32 - 60,
                                random.below(800) as i32 - 40,
                            )
                        };
                        let (from, to) = (place(), place());
                        let actions = [
                            PointerAction::Move,
                            PointerAction::ResizeSide,
                            PointerAction::ResizeCorner,
                        ];
                        if let Some(drag) = state.start_drag(id, actions[random.below(3)], from) {
                            state.drag(id, drag, (to.0 - from.0, to.1 - from.1), to);
                        }
                    }
                    _ => state.set_size(id, size(&mut random), size(&mut random)),
                }
            }
            _ => {
                let desktops = state.desktops().iter();
                let ids = desktops.flat_map(|desktop| state.tree().on_desktop(desktop.id));
                let text = command(&mut random, &ids.collect::<Vec<_>>());
                at.0 = format!("seed {seed}, step {step}: {text}");
                let words: Vec<_> = text.split(' ').collect();
                let command = Command::parse(&words).unwrap_or_else(|e| panic!("{}: {e}", at.0));
                let outcome = state.apply(command).unwrap_or_default();
                if let Some(Effect::Close(ids) | Effect::Kill(ids)) = outcome.effect {
                    windows -= ids.len();
                    ids.into_iter().for_each(|id| state.remove_window(id));
                }
            }
        }
        check(&state, windows, &at.0);
        listener.hear(&mut state, &at.0);
    }
}
