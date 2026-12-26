//! A damaged saved state: random text would hardly ever get past the JSON parser,
//! so this swaps parts of a real one.

#![no_main]

mod session;

use libfuzzer_sys::fuzz_target;
use session::Session;
use zbspwm_core::State;

const VALUES: [&str; 12] = [
    "0",
    "1",
    "-1",
    "0.5",
    "1e308",
    "2147483647",
    "-2147483648",
    "18446744073709551615",
    "null",
    "true",
    "[]",
    "{}",
];

fuzz_target!(|input: (&str, &str, Vec<(u16, u8)>)| {
    let (before, after, changes) = input;
    let mut session = Session::start();
    session.run(before);
    let Ok(saved) = session.state.to_json() else {
        return;
    };
    let mut parts: Vec<_> = parts(&saved).collect();
    // The names of fields and the values between them.
    let places: Vec<_> = (0..parts.len())
        .filter(|&at| !parts[at].starts_with(['{', '}', '[', ']', ',', ':']))
        .collect();
    for (at, value) in changes {
        let place = places[usize::from(at) % places.len()];
        let value = usize::from(value);
        parts[place] = match VALUES.get(value) {
            Some(value) => value,
            // Another part from close by.
            None => parts[places[(usize::from(at) + value) % places.len()]],
        };
    }
    if let Some(state) = State::from_json(&parts.concat()) {
        Session::resume(state).run(after);
    }
});

/// Splits JSON into marks, strings and other values.
fn parts(json: &str) -> impl Iterator<Item = &str> {
    let mut rest = json;
    std::iter::from_fn(move || {
        let is_mark = |char| matches!(char, '{' | '}' | '[' | ']' | ',' | ':');
        let first = rest.chars().next()?;
        let end = if first == '"' {
            // A name with a quote falls apart here, which is no real damage.
            rest[1..].find('"').map_or(rest.len(), |end| end + 2)
        } else if is_mark(first) {
            1
        } else {
            rest.find(is_mark).unwrap_or(rest.len())
        };
        let (part, after) = rest.split_at(end);
        rest = after;
        Some(part)
    })
}
