//! Compares with what sxhkd did, recorded by dev/record-hotkeys.py.
#![allow(clippy::unwrap_used, reason = "a test may panic")]

use serde_json::Value;
use zbspwm_hotkeys::{Hotkeys, Key, parse};

fn key(keysym: u32, modifiers: u32) -> Key {
    // zbspwm reads "X" as shift and "x". sxhkd does so when it looks for the key.
    match u8::try_from(keysym) {
        Ok(letter) if letter.is_ascii_uppercase() => Key {
            keysym: letter.to_ascii_lowercase().into(),
            modifiers: modifiers | 1,
        },
        _ => Key { keysym, modifiers },
    }
}

fn numbers(text: &str) -> Vec<u32> {
    text.split(',').map(|n| n.parse().unwrap()).collect()
}

#[test]
fn matches_sxhkd() {
    // Another recording can be checked with ZBSPWM_GOLDEN=FILE.
    let recorded = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden.json");
    let file = std::env::var("ZBSPWM_GOLDEN").unwrap_or(recorded.into());
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let lines = |value: &Value| -> Vec<String> {
        let lines = value.as_array().unwrap().iter();
        lines.map(|line| line.as_str().unwrap().into()).collect()
    };
    for case in golden.as_array().unwrap() {
        let text = case["config"].as_str().unwrap();
        let (hotkeys, _) = parse(text);
        let described: Vec<_> = hotkeys
            .iter()
            .map(|hotkey| {
                let chain: String = hotkey
                    .chain
                    .iter()
                    .map(|c| {
                        let (key, release) = (c.key, u8::from(c.on_release));
                        let locks = u8::from(c.locks);
                        format!("{},{},{release},{locks} ", key.keysym, key.modifiers)
                    })
                    .collect();
                let (turn, count) = hotkey.cycle.unwrap_or_default();
                format!("{chain}| {turn} {count} {}", hotkey.command)
            })
            .collect();
        let expected: Vec<_> = lines(&case["hotkeys"])
            .iter()
            .map(|line| {
                let (chain, rest) = line.split_once("| ").unwrap();
                let rest: Vec<_> = rest.splitn(4, ' ').collect();
                // sxhkd prints a missing pointer for ";" without a command.
                let command = rest[3].replace("(null)", "");
                let (turn, count) = (rest[0], rest[1]);
                let chain: String = chain
                    .split_whitespace()
                    .map(|chord| {
                        let n = numbers(chord);
                        let key = key(n[0], n[1]);
                        format!("{},{},{},{} ", key.keysym, key.modifiers, n[2], n[3])
                    })
                    .collect();
                format!("{chain}| {turn} {count} {command}")
            })
            .collect();
        for (ours, sxhkd) in described.iter().zip(&expected) {
            assert_eq!(ours, sxhkd, "{text}");
        }
        assert_eq!(described.len(), expected.len(), "{text}\n{described:#?}");

        let mut state = Hotkeys::new(hotkeys.clone());
        for (event, expected) in lines(&case["keys"]).iter().zip(lines(&case["results"])) {
            let n = numbers(event);
            let found = state.key(key(n[0], n[1]), n[2] == 1).cloned();
            let (index, flags) = expected.split_once(',').unwrap();
            let expected = index.parse().ok().map(|i: usize| hotkeys[i].clone());
            assert_eq!(found, expected, "{event} in {text}");
            let now = format!(
                "{},{}",
                u8::from(state.in_chain()),
                u8::from(state.is_locked())
            );
            assert_eq!(now, flags, "{event} in {text}");
        }
    }
}

#[test]
fn reads_cut_off_and_strange_text() {
    let text = "super + {_,shift + }{1-9,a\\}} ; @b : c\\\n + d\n\t;echo {x,\\{,3-1} \\";
    for (from, _) in text.char_indices() {
        for to in from..=text.len() {
            let (hotkeys, _) = parse(&text[from..to]);
            Hotkeys::new(hotkeys).wanted();
        }
    }
    let (hotkeys, warnings) = parse("super + \u{e9} ; {\u{1f600},a}\n\t\u{e9}\u{e9} {\u{e9},b}\n");
    assert_eq!((hotkeys.len(), warnings.len()), (0, 2));
}

#[test]
fn says_what_it_cannot_use() {
    for (keys, reason) in [
        ("super + nonsense", "there is no key 'nonsense'"),
        ("super", "there is no key"),
        (
            "super + button4",
            "river does not support the mouse wheel in hotkeys",
        ),
        ("super + button10", "there is no key 'button10'"),
        (
            "~button1",
            "no window would get a click any more. Add a modifier",
        ),
        ("any + a", "river does not support 'any'"),
    ] {
        let (hotkeys, warnings) = parse(&format!("{keys}\n\techo\nb\n\techo\n"));
        assert_eq!(hotkeys.len(), 1, "{keys}");
        assert_eq!(warnings, [format!("cannot use '{keys}': {reason}")]);
    }
}
