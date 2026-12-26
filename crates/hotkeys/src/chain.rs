//! Which command a key runs, following chains of several keys.

use std::collections::BTreeSet;

use crate::{Chord, Hotkey, Key};

const ESCAPE: Key = Key {
    keysym: 0xff1b,
    modifiers: 0,
};

struct Entry {
    hotkey: Hotkey,
    /// The chord that it waits for.
    position: usize,
    /// How many presses until its turn, if it takes turns with others.
    turn: usize,
}

impl Entry {
    fn waits_for(&self) -> Chord {
        self.hotkey.chain[self.position]
    }

    fn is_at_end(&self) -> bool {
        self.position + 1 == self.hotkey.chain.len()
    }
}

/// All hotkeys, and how far a chain has got.
#[derive(Default)]
pub struct Hotkeys {
    entries: Vec<Entry>,
    in_chain: bool,
    /// The last chord of the chain works until Escape.
    is_locked: bool,
}

impl Hotkeys {
    pub fn new(hotkeys: Vec<Hotkey>) -> Self {
        let hotkeys = hotkeys.into_iter().filter(|h| !h.chain.is_empty());
        Self {
            entries: hotkeys
                .map(|hotkey| Entry {
                    turn: hotkey.cycle.map_or(0, |(turn, _)| turn),
                    hotkey,
                    position: 0,
                })
                .collect(),
            ..Self::default()
        }
    }

    pub fn in_chain(&self) -> bool {
        self.in_chain
    }

    pub fn is_locked(&self) -> bool {
        self.is_locked
    }

    /// The keys to listen for now.
    pub fn wanted(&self) -> BTreeSet<Key> {
        let mut keys: BTreeSet<_> = self.entries.iter().map(|e| e.hotkey.chain[0].key).collect();
        if self.in_chain {
            let begun = self.entries.iter().filter(|e| {
                // Only the last chord is left in a locked chain.
                e.position > 0 && (!self.is_locked || e.is_at_end())
            });
            keys.extend(begun.map(|e| e.waits_for().key));
            keys.insert(ESCAPE);
        }
        keys
    }

    /// Forgets a chain that was not finished.
    pub fn abort(&mut self) {
        for entry in &mut self.entries {
            entry.position = 0;
        }
        self.in_chain = false;
        self.is_locked = false;
    }

    /// Handles a key, and returns the hotkey that it completes.
    pub fn key(&mut self, key: Key, released: bool) -> Option<&Hotkey> {
        let index = match self.find(key, released) {
            Ok(index) => index,
            // It may also start something else.
            Err(NothingWaits) => self.find(key, released).unwrap_or_default(),
        };
        index.map(|index| &self.entries[index].hotkey)
    }

    fn find(&mut self, key: Key, released: bool) -> Result<Option<usize>, NothingWaits> {
        let (mut waiting, mut locks) = (0, false);
        let mut found = None;
        for (index, entry) in self.entries.iter_mut().enumerate() {
            if (self.in_chain && entry.position == 0) || (self.is_locked && !entry.is_at_end()) {
                continue;
            }
            let chord = entry.waits_for();
            if chord.key == key && chord.on_release == released {
                locks |= chord.locks;
                if !entry.is_at_end() {
                    entry.position += 1;
                    waiting += 1;
                } else if let Some((_, count)) = entry.hotkey.cycle {
                    if entry.turn == 0 {
                        found = Some(index);
                    }
                    entry.turn = entry.turn.checked_sub(1).unwrap_or(count.saturating_sub(1));
                } else {
                    // Outside a chain, a longer one with the same start goes on
                    // waiting, as in sxhkd. Nothing listens for its next key.
                    if self.in_chain && !self.is_locked {
                        self.abort();
                    }
                    return Ok(Some(index));
                }
            } else if self.in_chain {
                if !self.is_locked && chord.on_release == released {
                    entry.position = 0;
                } else {
                    waiting += 1;
                }
            }
        }
        if found.is_some() {
            return Ok(found);
        }
        self.is_locked |= locks;
        if self.in_chain && (waiting == 0 || (key == ESCAPE && !released)) {
            self.abort();
            return Err(NothingWaits);
        }
        self.in_chain |= waiting > 0;
        Ok(None)
    }
}

/// The chain ended without a command.
struct NothingWaits;
