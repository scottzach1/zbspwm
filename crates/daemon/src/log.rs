//! Lines for the log, which is wherever stderr goes. Other programs often write to the
//! same file, so each line starts with the name and the time.

use std::fmt::Arguments;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static IS_DETAILED: AtomicBool = AtomicBool::new(false);

/// Turns the lines of `debug` on or off.
pub fn set_detailed(on: bool) {
    IS_DETAILED.store(on, Ordering::Relaxed);
}

pub fn error(message: Arguments) {
    write("error", message);
}

pub fn warning(message: Arguments) {
    write("warning", message);
}

pub fn info(message: Arguments) {
    write("info", message);
}

/// Does not even put the message together unless somebody wants it.
pub fn debug(message: impl FnOnce() -> String) {
    if IS_DETAILED.load(Ordering::Relaxed) {
        write("debug", format_args!("{}", message()));
    }
}

fn write(level: &str, message: Arguments) {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.unwrap_or_default();
    let time = time(since.as_secs(), since.subsec_millis());
    // Such as a hotkey with several lines.
    let message = message.to_string().replace('\n', " ");
    let line = format!("zbspwm: {time} {level}: {message}\n");
    // At once, so that lines of others do not get in between. Without a log, the
    // session still has to go on.
    let _ = std::io::stderr().write_all(line.as_bytes());
}

/// In UTC, because the time zone is not known without reading its files.
fn time(seconds: u64, millis: u32) -> String {
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    // Years are counted from March, so that a leap day is the last one. 400 of them
    // always have the same number of days, and the first one is 719468 before 1970.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    let (hour, minute, second) = (second / 3_600, second / 60 % 60, second % 60);
    format!("{year}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

#[cfg(test)]
mod tests {
    use super::time;

    #[test]
    fn writes_the_time() {
        for (seconds, expected) in [
            (0, "1970-01-01T00:00:00.007Z"),
            (951_782_399, "2000-02-28T23:59:59.007Z"),
            (951_782_400, "2000-02-29T00:00:00.007Z"),
            (951_868_800, "2000-03-01T00:00:00.007Z"),
            (1_798_761_599, "2026-12-31T23:59:59.007Z"),
            (4_107_542_400, "2100-03-01T00:00:00.007Z"),
        ] {
            assert_eq!(time(seconds, 7), expected);
        }
    }
}
