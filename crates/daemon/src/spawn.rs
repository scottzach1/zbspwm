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
        .env_remove(UNLOCKED)
        .stdin(Stdio::null())
        .spawn();
    if let Err(error) = child {
        eprintln!("zwm: cannot start {program}: {error}");
    }
}

/// Set for the next zwm if the session was not locked during a restart.
const UNLOCKED: &str = "ZWM_UNLOCKED";

/// Whether the zwm that this one replaced knew that the session was unlocked.
pub fn was_unlocked() -> bool {
    std::env::var_os(UNLOCKED).is_some()
}

/// Replaces this process with a new zwm. Only returns if that fails.
pub fn restart(unlocked: bool) -> io::Error {
    // By name, so that a newly installed zwm is used.
    let mut args = std::env::args_os();
    let mut command = Command::new(args.next().unwrap_or_else(|| "zwm".into()));
    command.args(args).env_remove(UNLOCKED);
    if unlocked {
        command.env(UNLOCKED, "1");
    }
    command.exec()
}

/// Lets go of programs that have ended, including those started before a restart.
pub fn reap() {
    while let Ok(Some(_)) = wait(WaitOptions::NOHANG) {}
}
