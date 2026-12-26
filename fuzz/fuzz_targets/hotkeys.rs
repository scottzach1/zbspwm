//! A `sxhkdrc`, and then keys that it asks for.

#![no_main]

use libfuzzer_sys::fuzz_target;
use zbspwm_hotkeys::{Hotkeys, parse};

fuzz_target!(|input: (&str, &[u8])| {
    let (text, presses) = input;
    let (hotkeys, _) = parse(text);
    let mut hotkeys = Hotkeys::new(hotkeys);
    // Also those that it has asked for earlier, since river can report them late.
    let mut keys = hotkeys.wanted();
    for press in presses.iter().take(64) {
        let index = usize::from(press >> 1) % keys.len().max(1);
        if let Some(&key) = keys.iter().nth(index) {
            hotkeys.key(key, press & 1 == 1);
        }
        assert!(hotkeys.in_chain() || !hotkeys.is_locked());
        keys.extend(hotkeys.wanted());
    }
    // As when the session locks: whatever was pressed before, these only run
    // hotkeys of one key.
    hotkeys.abort();
    for key in hotkeys.wanted_on_lock_screen() {
        assert_eq!(key.modifiers, 0);
        for released in [false, true] {
            let hotkey = hotkeys.key(key, released);
            assert!(hotkey.is_none_or(|hotkey| hotkey.chain.len() == 1));
            assert!(!hotkeys.in_chain());
        }
    }
});
