//! Starting programs without waiting for them.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use rustix::process::{WaitOptions, wait};

#[allow(clippy::zombie_processes, reason = "reap() collects them")]
pub fn start(program: &str, socket: &Path) {
    let child = Command::new(program)
        .env("BSPWM_SOCKET", socket)
        .env_remove(LOCKED)
        .stdin(Stdio::null())
        .spawn();
    if let Err(error) = child {
        eprintln!("zwm: cannot start {program}: {error}");
    }
}

/// Tells the next zwm about the lock screen during a restart.
const LOCKED: &str = "ZWM_LOCKED";

/// Whether the session may have been locked when this zwm replaced another one, or
/// nothing if it did not.
pub fn was_locked() -> Option<bool> {
    std::env::var_os(LOCKED).map(|value| value != "0")
}

/// Replaces this process with a new zwm. Only returns if that fails.
pub fn restart(locked: bool) -> io::Error {
    // By name, so that a newly installed zwm is used.
    let mut args = std::env::args_os();
    let mut command = Command::new(args.next().unwrap_or_else(|| "zwm".into()));
    let locked = if locked { "1" } else { "0" };
    command.args(args).env(LOCKED, locked).exec()
}

/// Lets go of programs that have ended, including those started before a restart.
pub fn reap() {
    while let Ok(Some(_)) = wait(WaitOptions::NOHANG) {}
}
