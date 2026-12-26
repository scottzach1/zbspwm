//! Replays sequences recorded from the real bspwm (see `dev/record-golden.py`)
//! and compares the whole tree after every step.

#![allow(clippy::unwrap_used, reason = "a test should stop at bad data")]

use serde_json::{Value, json};
use zwm_core::{Command, Kind, NodeId, Rect, State, Window};

fn rect(v: &Value) -> Rect {
    let n = |i: usize| v[i].as_i64().unwrap() as i32;
    Rect::new(n(0), n(1), n(2), n(3))
}

fn describe(state: &State, id: NodeId) -> Value {
    let node = state.tree().get(id).unwrap();
    let Rect {
        x,
        y,
        width,
        height,
    } = node.rect;
    let cell = json!([x, y, width, height]);
    match &node.kind {
        Kind::Leaf(window) => {
            let placements = state.placements();
            let p = placements.iter().find(|p| p.node == id).unwrap();
            json!({
                "window": window.identifier.parse::<u32>().unwrap(),
                "cell": cell,
                // bspwm's position is the corner of the border.
                "tiled": [
                    p.content.x - p.border,
                    p.content.y - p.border,
                    p.content.width,
                    p.content.height,
                ],
            })
        }
        Kind::Split {
            axis,
            ratio,
            first,
            second,
        } => json!({
            "axis": format!("{axis:?}").to_lowercase(),
            // bspc prints ratios with six decimals.
            "ratio": (ratio * 1e6).round() / 1e6,
            "cell": cell,
            "first": describe(state, *first),
            "second": describe(state, *second),
        }),
    }
}

#[test]
fn matches_bspwm() {
    let golden: Value = serde_json::from_str(include_str!("golden.json")).unwrap();
    for (run, steps) in golden["runs"].as_array().unwrap().iter().enumerate() {
        let mut state = State::default();
        state.set_area(rect(&golden["area"]));
        let mut opened = Vec::new();
        for (number, step) in steps.as_array().unwrap().iter().enumerate() {
            let at = format!("run {run}, step {number}: {} {}", step["op"], step["arg"]);
            let arg = step["arg"].to_string().replace('"', "");
            match step["op"].as_str().unwrap() {
                "open" => {
                    let identifier = opened.len().to_string();
                    opened.push(state.add_window(Window {
                        identifier,
                        ..Window::default()
                    }));
                }
                "close" => state.remove_window(opened[arg.parse::<usize>().unwrap()]),
                op => {
                    let command = match op {
                        "focus" => ["node", "-f", &arg],
                        "swap" => ["node", "-s", &arg],
                        key => ["config", key, &arg],
                    };
                    let done = state.apply(Command::parse(&command).unwrap());
                    assert_eq!(done.is_ok(), step["ok"], "{at}");
                }
            }
            // A restart at any point must not change anything.
            let mut loaded = State::from_json(&state.to_json().unwrap()).unwrap();
            loaded.set_area(rect(&golden["area"]));
            for state in [&state, &loaded] {
                let root = state.tree().root();
                let tree = root.map_or(Value::Null, |root| describe(state, root));
                assert_eq!(tree, step["root"], "{at}");
                let focused = state.focused().and_then(|id| state.tree().window(id));
                let focused = focused.map(|w| w.identifier.parse::<u32>().unwrap());
                assert_eq!(json!(focused), step["focused"], "{at}");
            }
            state = loaded;
        }
    }
}
