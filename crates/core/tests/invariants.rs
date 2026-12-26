//! Runs random commands and checks what must always hold. The comparison with
//! bspwm cannot see mistakes that bspwm makes too.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test should stop at bad data"
)]

use std::collections::BTreeSet;

use zbspwm_core::{Command, Effect, NodeId, PointerAction, Rect, State, Window};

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
];
const OTHERS: &[&str] = &[
    "node NODE -c",
    "node NODE -k",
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
    "config focus_follows_pointer true",
    "config -d DESKTOP window_gap 0",
    "query -T -m",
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
    for (word, choices) in [("NODE", NODES), ("DESKTOP", DESKTOPS)] {
        while text.contains(word) {
            let by_id = word == "NODE" && !ids.is_empty() && random.below(3) == 0;
            let id = by_id.then(|| format!("0x{:X}", ids[random.below(ids.len())].0));
            let choice = id.unwrap_or_else(|| random.pick(choices).into());
            text = text.replacen(word, &choice, 1);
        }
    }
    text
}

fn check(state: &State, windows: usize, at: &str) {
    let tree = state.tree();
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    for desktop in state.desktops() {
        let leaves = tree.leaves(desktop.id);
        seen.extend(&leaves);
        let on = desktop.focus.map(|id| tree.desktop_of(id));
        let is_visible = |id: &NodeId| !tree.is_hidden(*id);
        let has_visible = leaves.iter().any(is_visible);
        let expected = has_visible.then_some(Some(desktop.id));
        assert_eq!(on, expected, "{at}: focus of desktop {}", desktop.name);
        assert!(desktop.focus.iter().all(is_visible), "{at}: hidden focus");
    }
    assert_eq!(seen.len(), windows, "{at}: windows on desktops");
    assert_eq!(tree.windows().count(), windows, "{at}: windows");
    let mut shown = tree.leaves(state.shown());
    shown.retain(|&id| !tree.is_hidden(id));
    assert_eq!(state.placements().len(), shown.len(), "{at}: placements");
    for id in state
        .desktops()
        .iter()
        .flat_map(|desktop| tree.on_desktop(desktop.id))
    {
        let is_sticky = tree.get(id).is_some_and(|node| node.flags.sticky);
        let is_shown = tree.desktop_of(id) == Some(state.shown());
        assert!(!is_sticky || is_shown, "{at}: {id:?} is sticky");
    }
    let stack: BTreeSet<_> = state.stack().iter().copied().collect();
    assert_eq!(stack, seen, "{at}: windows in the stack");
    assert_eq!(state.stack().len(), windows, "{at}: size of the stack");
    let saved = state.to_json().unwrap();
    let loaded = State::from_json(&saved).unwrap_or_else(|| panic!("{at}: cannot load {saved}"));
    assert_eq!(
        loaded.to_json().unwrap(),
        saved,
        "{at}: changed by a restart"
    );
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
    let mut windows = 0;
    let mut at = Step(String::new());
    let most = 2 + random.below(8);
    for step in 0..150 {
        match random.below(7) {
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
                                random.below(1400) as i32 - 60,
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
    }
}
