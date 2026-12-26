//! The `sxhkdrc` format.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::expand::{Template, token};

/// `name hexadecimal-keysym` lines, from sxhkd.
static KEYSYMS: LazyLock<HashMap<&str, u32>> = LazyLock::new(|| {
    let lines = include_str!("keysyms.txt").lines();
    let pairs = lines.filter_map(|line| {
        let (name, hex) = line.split_once(' ')?;
        Some((name, u32::from_str_radix(hex, 16).ok()?))
    });
    pairs.collect()
});

/// The most hotkeys to read. A few sequences in one entry can stand for billions.
const LIMIT: usize = 4096;

const SHIFT: u32 = 1;
const CONTROL: u32 = 4;
const MOD1: u32 = 8;
const MOD3: u32 = 32;
const MOD4: u32 = 64;
const MOD5: u32 = 128;

/// No keysym has this bit. With it, the rest is Linux's code for a mouse button.
const BUTTON: u32 = 1 << 31;
/// What X11 calls 1 to 3, 8 and 9. The buttons in between are the wheel.
const BUTTONS: [(&str, u32); 5] = [
    ("button1", 0x110),
    ("button2", 0x112),
    ("button3", 0x111),
    ("button8", 0x113),
    ("button9", 0x114),
];

/// A key or mouse button, with the modifiers that have to be held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    pub keysym: u32,
    /// X11's bits, which river shares.
    pub modifiers: u32,
}

impl Key {
    /// Linux's code for the mouse button, if it is not a key.
    pub fn button(self) -> Option<u32> {
        (self.keysym & BUTTON != 0).then_some(self.keysym & !BUTTON)
    }

    /// Whether it is a mouse button that every window needs.
    fn is_plain_click(self) -> bool {
        self.modifiers == 0 && matches!(self.button(), Some(0x110..=0x112))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: Key,
    /// `@key`: when the key goes up instead of down.
    pub on_release: bool,
    /// `chord : chord`: what follows can be repeated until Escape.
    pub locks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hotkey {
    /// One chord, or several to press one after another.
    pub chain: Vec<Chord>,
    /// For the user's shell.
    pub command: String,
    /// How many hotkeys with the same keys come before this one, and how many of
    /// them take turns.
    pub cycle: Option<(usize, usize)>,
}

/// Reads a config. Hotkeys that make no sense are left out, with a warning.
pub fn parse(text: &str) -> (Vec<Hotkey>, Vec<String>) {
    let mut hotkeys = Vec::new();
    let mut warnings = Vec::new();
    let mut chain = Vec::new();
    let mut command = Vec::new();
    // Where a line goes on that ended in a backslash.
    let mut offset = 0;
    for line in text.split('\n') {
        let line = line.as_bytes();
        let graphic = |byte: &u8| *byte > b' ' && *byte != 127;
        let (Some(first), Some(start), Some(end)) = (
            line.first(),
            line.iter().position(graphic),
            line.iter().rposition(graphic),
        ) else {
            continue;
        };
        if *first == b'#' {
            continue;
        }
        let is_chain = graphic(first);
        let target = if is_chain { &mut chain } else { &mut command };
        // It can be longer if keys go on in a command, or the reverse. sxhkd
        // ignores the rest then.
        if offset <= target.len() {
            target.truncate(offset);
            target.extend_from_slice(&line[start..=end]);
        }
        if line[end] == b'\\' {
            offset += end - start;
            continue;
        }
        offset = 0;
        if !is_chain && !chain.is_empty() && !command.is_empty() {
            expand(&chain, &command, &mut hotkeys, &mut warnings);
            chain.clear();
            command.clear();
            if hotkeys.len() + warnings.len() >= LIMIT {
                warnings.push(format!("stopped after {LIMIT} hotkeys"));
                break;
            }
        }
    }
    (hotkeys, warnings)
}

/// Adds the hotkeys for one entry, which are several if it has sequences.
fn expand(chain: &[u8], command: &[u8], hotkeys: &mut Vec<Hotkey>, warnings: &mut Vec<String>) {
    let mut chains = Template::new(chain);
    let mut commands = Template::new(command);
    let once = chains.is_constant() && commands.is_constant();
    let mut last = Vec::new();
    let mut same = 0;
    loop {
        let (keys, command) = (chains.next(), commands.next());
        if !once && (keys.is_empty() || command.is_empty()) {
            break;
        }
        match parse_chain(&keys) {
            Ok(chain) => {
                // sxhkd waits for commands that start with ";". zbspwm never waits.
                let command = match command.strip_prefix(b";") {
                    Some(command) => command.trim_ascii_start(),
                    None => &command,
                };
                hotkeys.push(Hotkey {
                    chain,
                    command: String::from_utf8_lossy(command).into_owned(),
                    cycle: None,
                });
                same += usize::from(keys == last);
            }
            Err(error) => {
                let keys = String::from_utf8_lossy(&keys);
                warnings.push(format!("cannot use '{keys}': {error}"));
            }
        }
        if once || hotkeys.len() + warnings.len() >= LIMIT {
            break;
        }
        last = keys;
    }
    if same > 0 {
        let count = same + 1;
        let first = hotkeys.len().saturating_sub(count);
        for (turn, hotkey) in hotkeys[first..].iter_mut().enumerate() {
            hotkey.cycle = Some((turn, count));
        }
    }
}

fn parse_chain(text: &[u8]) -> Result<Vec<Chord>, String> {
    let mut chain = Vec::new();
    let mut at = 0;
    loop {
        let (chord, next, separators) = token(text, at, b";:");
        if chord.is_empty() {
            break;
        }
        at = next;
        chain.push(parse_chord(&chord, separators.contains(&b':'))?);
    }
    match chain.first() {
        None => Err("there is no key".into()),
        Some(first) if first.key.is_plain_click() => {
            Err("no window would get a click any more. Add a modifier".into())
        }
        Some(_) => Ok(chain),
    }
}

fn parse_button(name: &str) -> Result<u32, String> {
    if let Some((_, code)) = BUTTONS.iter().find(|(button, _)| *button == name) {
        return Ok(BUTTON | code);
    }
    Err(match name {
        "button4" | "button5" | "button6" | "button7" => {
            "river does not support the mouse wheel in hotkeys".into()
        }
        _ => format!("there is no key '{name}'"),
    })
}

fn parse_chord(text: &[u8], locks: bool) -> Result<Chord, String> {
    let (mut keysym, mut modifiers, mut on_release) = (None, 0, false);
    let mut at = 0;
    loop {
        let (name, next, _) = token(text, at, b"+ ");
        if name.is_empty() {
            break;
        }
        at = next;
        // "~" also passes the key on to the window, which river cannot do.
        let name = name.strip_prefix(b"~").unwrap_or(&name);
        let name = match name.strip_prefix(b"@") {
            Some(name) => {
                on_release = true;
                name
            }
            None => name,
        };
        let name = String::from_utf8_lossy(name);
        match &*name {
            "shift" => modifiers |= SHIFT,
            "ctrl" | "control" => modifiers |= CONTROL,
            "alt" | "meta" | "mod1" => modifiers |= MOD1,
            "mod3" => modifiers |= MOD3,
            "super" | "hyper" | "mod4" => modifiers |= MOD4,
            "mode_switch" | "mod5" => modifiers |= MOD5,
            "any" | "lock" | "mod2" => return Err(format!("river does not support '{name}'")),
            _ => match KEYSYMS.get(&*name) {
                Some(&found) => keysym = Some(found),
                None => keysym = Some(parse_button(&name)?),
            },
        }
    }
    let mut keysym = keysym.ok_or("there is no key")?;
    // "X" means shift and "x", so that both forms are the same key.
    if let Some(letter) = u8::try_from(keysym).ok().filter(u8::is_ascii_uppercase) {
        keysym = letter.to_ascii_lowercase().into();
        modifiers |= SHIFT;
    }
    Ok(Chord {
        key: Key { keysym, modifiers },
        on_release,
        locks,
    })
}
