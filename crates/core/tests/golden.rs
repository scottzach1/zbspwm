//! Replays sequences recorded from the real bspwm (see `dev/record-golden.py`)
//! and compares the whole tree after every step.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test should stop at bad data"
)]

use serde_json::{Value, json};
use zbspwm_core::{Command, Desktop, DesktopId, Kind, NodeId, Rect, Screen, State, Window};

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
    let mut value = json!({ "cell": [x, y, width, height] });
    for (name, on) in [
        ("marked", node.flags.marked),
        ("locked", node.flags.locked),
        ("private", node.flags.private),
        // Receptacles have nothing to hide.
        (
            "hidden",
            state.tree().is_hidden(id) && state.tree().is_vacant(id),
        ),
        ("sticky", node.flags.sticky),
    ] {
        if on {
            value[name] = json!(true);
        }
    }
    // bspwm prints ratios with "%lf", which rounds exact ties to even.
    let round = |ratio: f64| format!("{ratio:.6}").parse::<f64>().unwrap();
    if let Some(presel) = node.presel {
        value["presel"] = json!([presel.dir, round(presel.ratio)]);
    }
    match &node.kind {
        Kind::Receptacle => {}
        Kind::Leaf(window) => {
            let p = state.placement(id);
            value["window"] = json!(window.identifier.parse::<u32>().unwrap());
            // bspwm's position is the corner of the border.
            value["mode"] = json!(node.shape.mode);
            value["last"] = json!(node.shape.last);
            value["layers"] = json!([node.shape.layer, node.shape.last_layer]);
            value["frame"] = json!([
                p.content.x - p.border,
                p.content.y - p.border,
                p.content.width,
                p.content.height,
            ]);
        }
        Kind::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            value["axis"] = json!(axis);
            value["ratio"] = json!(round(*ratio));
            value["first"] = describe(state, *first);
            value["second"] = describe(state, *second);
        }
    }
    value
}

/// Where a node is, as in "/12" for the second child of the first.
fn path(state: &State, id: NodeId) -> String {
    let Some(parent) = state.tree().get(id).unwrap().parent else {
        return "/".into();
    };
    let is_first = state.tree().children(parent).unwrap().0 == id;
    path(state, parent) + if is_first { "1" } else { "2" }
}

fn describe_desktop(state: &State, desktop: &Desktop) -> Value {
    let root = state.tree().root(desktop.id);
    json!({
        "name": desktop.name,
        "gap": desktop.window_gap,
        "layout": desktop.layout,
        "focused": desktop.focus.map(|id| path(state, id)),
        "root": root.map(|root| describe(state, root)),
    })
}

fn position(state: &State, id: DesktopId) -> usize {
    let mut desktops = state.desktops().iter();
    desktops.position(|desktop| desktop.id == id).unwrap()
}

fn id(text: &str) -> u32 {
    u32::from_str_radix(text.trim_start_matches("0x"), 16).unwrap()
}

/// The number of a node's desktop, and where it is there.
fn place(state: &State, text: &str) -> String {
    let id = NodeId(id(text));
    let desktop = state.tree().desktop_of(id).unwrap();
    format!("{}:{}", position(state, desktop), path(state, id))
}

/// Runs a command, and returns its reply unless it failed.
fn bspc(state: &mut State, args: &[&str]) -> Option<String> {
    let command = Command::parse(args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
    state.apply(command).ok().map(|outcome| outcome.reply)
}

/// Fails at the first node that differs, since whole trees are hard to read.
fn compare(ours: &Value, bspwm: &Value, at: &str, path: &str) {
    let without_children = |node: &Value| {
        let mut node = node.clone();
        for child in ["first", "second"] {
            if let Some(value) = node.get_mut(child) {
                *value = Value::Null;
            }
        }
        node.to_string()
    };
    let (a, b) = (without_children(ours), without_children(bspwm));
    assert_eq!(a, b, "{at}, node {path}");
    for (child, step) in [("first", "1"), ("second", "2")] {
        if let (Some(a), Some(b)) = (ours.get(child), bspwm.get(child)) {
            compare(a, b, at, &format!("{path}{step}"));
        }
    }
}

#[test]
fn matches_bspwm() {
    // Another recording can be checked with ZBSPWM_GOLDEN=FILE.
    let recorded = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden.json");
    let file = std::env::var("ZBSPWM_GOLDEN").unwrap_or(recorded.into());
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    for (run, golden) in golden["runs"].as_array().unwrap().iter().enumerate() {
        let screens = golden["screens"].as_array().unwrap().iter();
        let screens: Vec<_> = screens
            .map(|screen| Screen {
                name: screen[0].as_str().unwrap().into(),
                area: rect(&screen[1]),
                free_area: rect(&screen[1]),
            })
            .collect();
        let mut state = State::default();
        state.set_screens(&screens);
        let mut opened = Vec::new();
        for (number, step) in golden["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("run {run}, step {number}: {} {}", step["op"], step["arg"]);
            let arg = step["arg"].to_string().replace('"', "");
            match step["op"].as_str().unwrap() {
                "open" => {
                    let identifier = opened.len().to_string();
                    let text = |name: &str| step[name].as_str().unwrap_or_default().into();
                    let id = state.add_window(Window {
                        identifier,
                        app_id: text("name"),
                        title: text("title"),
                        ..Window::default()
                    });
                    state.set_floating(id, rect(&step["floating"]));
                    opened.push(id);
                }
                "close" => state.remove_window(opened[arg.parse::<usize>().unwrap()]),
                "find" => {
                    let reply = bspc(&mut state, &["query", "-N", "-n", &arg]);
                    let found = reply.map(|reply| place(&state, reply.trim_end()));
                    assert_eq!(json!(found), step["found"], "{at}");
                }
                "list" => {
                    let args = step["arg"].as_array().unwrap().iter();
                    let args: Vec<_> = args.map(|arg| arg.as_str().unwrap()).collect();
                    let reply = bspc(&mut state, &args).unwrap_or_default();
                    let found = reply.lines().map(|line| {
                        if args[1] == "-D" {
                            json!(position(&state, DesktopId(id(line))))
                        } else {
                            json!(place(&state, line))
                        }
                    });
                    assert_eq!(found.collect::<Value>(), step["found"], "{at}");
                }
                _ => {
                    let args = step["arg"].as_array().unwrap().iter();
                    let args: Vec<_> = args.map(|arg| arg.as_str().unwrap()).collect();
                    let done = bspc(&mut state, &args);
                    assert_eq!(done.is_some(), step["ok"], "{at}");
                }
            }
            // A restart at any point must not change anything.
            let mut loaded = State::from_json(&state.to_json().unwrap()).unwrap();
            loaded.set_screens(&screens);
            // The compositor tells what the windows are again.
            for (id, window) in state.tree().windows() {
                *loaded.window_mut(id).unwrap() = window.clone();
            }
            for state in [&state, &loaded] {
                let expected = step["desktops"].as_array().unwrap();
                assert_eq!(state.desktops().len(), expected.len(), "{at}");
                assert_eq!(json!(position(state, state.shown())), step["shown"], "{at}");
                let stack = state.stack().iter();
                let stack = stack.map(|id| opened.iter().position(|other| other == id));
                assert_eq!(stack.collect::<Value>(), step["stack"], "{at}, stack");
                assert_eq!(state.report(), step["report"], "{at}");
                let gaps = state.monitors().iter().map(|monitor| monitor.window_gap);
                assert_eq!(json!(gaps.collect::<Vec<_>>()), step["gaps"], "{at}, gaps");
                for (desktop, expected) in state.desktops().iter().zip(expected) {
                    let desktop = describe_desktop(state, desktop);
                    compare(&desktop["root"], &expected["root"], &at, "/");
                    for name in ["name", "gap", "layout", "focused"] {
                        assert_eq!(desktop[name], expected[name], "{at}, {name}");
                    }
                }
            }
            state = loaded;
        }
    }
}
