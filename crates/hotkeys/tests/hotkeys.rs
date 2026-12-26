//! What the comparison with sxhkd does not cover.
#![allow(clippy::unwrap_used, reason = "a test may panic")]

use zbspwm_hotkeys::{Hotkeys, Key, parse};

const SUPER: u32 = 64;

fn letter(letter: char, modifiers: u32) -> Key {
    let keysym = letter.into();
    Key { keysym, modifiers }
}

fn read(text: &str) -> Hotkeys {
    let (hotkeys, warnings) = parse(text);
    assert_eq!(warnings, [""; 0]);
    Hotkeys::new(hotkeys)
}

fn ran(hotkeys: &mut Hotkeys, key: Key) -> Option<String> {
    hotkeys.key(key, false).map(|h| h.command.clone())
}

#[test]
fn stops_at_a_limit() {
    for (key, count) in [("a", 4096), ("nonsense", 0)] {
        let entry = format!("{key}{}\n\ttrue\n", " ; {1-9}".repeat(40));
        let (hotkeys, warnings) = parse(&entry.repeat(3));
        assert_eq!(hotkeys.len(), count);
        assert!(warnings.len() <= 4097);
        assert!(warnings.last().unwrap().contains("stopped"));
    }
}

#[test]
fn reads_every_modifier_and_capital() {
    for (name, modifiers) in [
        ("shift", 1),
        ("control", 4),
        ("meta", 8),
        ("mod3", 32),
        ("hyper", 64),
        ("mode_switch", 128),
    ] {
        let (hotkeys, _) = parse(&format!("{name} + a\n\ttrue\n"));
        assert_eq!(hotkeys[0].chain[0].key, letter('a', modifiers), "{name}");
    }
    for capital in 'A'..='Z' {
        let (hotkeys, _) = parse(&format!("super + {capital}\n\ttrue\n"));
        let expected = letter(capital.to_ascii_lowercase(), SUPER | 1);
        assert_eq!(hotkeys[0].chain[0].key, expected);
    }
}

#[test]
fn a_locked_chain_only_wants_its_last_keys() {
    let mut hotkeys = read("super + a : b\n\tb\nsuper + a ; c ; d\n\td\n");
    assert_eq!(ran(&mut hotkeys, letter('a', SUPER)), None);
    assert!(hotkeys.is_locked());
    let wanted = hotkeys.wanted();
    assert!(wanted.contains(&letter('b', 0)));
    assert!(!wanted.contains(&letter('c', 0)));
}

#[test]
fn a_longer_chain_does_not_listen_after_a_shorter_one() {
    let mut hotkeys = read("super + a ; b\n\tlong\nsuper + a\n\tshort\n");
    assert_eq!(ran(&mut hotkeys, letter('a', SUPER)).unwrap(), "short");
    assert!(!hotkeys.wanted().contains(&letter('b', 0)));
}

#[test]
fn only_harmless_keys_work_on_the_lock_screen() {
    let mut hotkeys = read(
        "XF86AudioMute\n\tmute\nsuper + b ; XF86AudioPrev\n\tprev\nsuper + XF86AudioPlay\n\tplay\nXF86AudioNext ; a\n\tchain\n\
         XF86AudioNext\n\tnext\nXF86PowerOff\n\toff\nsuper + a\n\ta\nReturn\n\tb\n",
    );
    let wanted: Vec<_> = hotkeys.wanted_on_lock_screen().into_iter().collect();
    let mute = Key {
        keysym: 0x1008_ff12,
        modifiers: 0,
    };
    assert_eq!(wanted, [mute]);
    assert_eq!(hotkeys.wanted().len(), 7);
    ran(&mut hotkeys, letter('b', SUPER));
    assert!(hotkeys.in_chain());
    assert_eq!(
        hotkeys
            .wanted_on_lock_screen()
            .into_iter()
            .collect::<Vec<_>>(),
        [mute]
    );
}
