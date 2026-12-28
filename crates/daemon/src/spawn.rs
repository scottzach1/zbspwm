//! Starting programs without waiting for them.

use std::ffi::OsString;
use std::io;
use std::iter::once;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use rustix::process::{WaitOptions, wait};

use crate::log;

/// Runs a command from `sxhkdrc` in the shell that sxhkd would use.
pub fn run(command: &str, socket: &Path) {
    let variable = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let shell = variable("SXHKD_SHELL").or_else(|| variable("SHELL"));
    let mut shell = Command::new(shell.unwrap_or_else(|| "/bin/sh".into()));
    shell.arg("-c").arg(command);
    detach(shell, socket, command);
}

/// Runs the user's start script, which has to be executable as in bspwm.
/// Returns whether it runs.
pub fn start(script: &Path, run_level: &str, socket: &Path) -> bool {
    let mut command = Command::new(script);
    command.arg(run_level);
    detach(command, socket, &script.to_string_lossy())
}

/// `PATH` with the directory first where the package has a `bspc` that is ours, so that
/// scripts written for bspwm work. Nothing if there is none, as in a build directory.
fn path_with_bspc() -> Option<OsString> {
    let program = std::env::current_exe().ok()?;
    let dir = program.parent()?.parent()?.join("lib/zbspwm/bin");
    if !dir.join("bspc").exists() {
        return None;
    }
    let path = std::env::var_os("PATH")?;
    std::env::join_paths(once(dir).chain(std::env::split_paths(&path))).ok()
}

#[allow(clippy::zombie_processes, reason = "reap() collects them")]
fn detach(mut command: Command, socket: &Path, name: &str) -> bool {
    if let Some(path) = path_with_bspc() {
        command.env("PATH", path);
    }
    let child = command
        // A signal to zbspwm's group, such as Ctrl+C in a terminal, is not for it.
        .process_group(0)
        .env("BSPWM_SOCKET", socket)
        .env_remove(LOCKED)
        .stdin(Stdio::null())
        .spawn();
    if let Err(error) = &child {
        log::error(format_args!("cannot run '{name}': {error}"));
    }
    child.is_ok()
}

/// Tells the next zbspwm about the lock screen during a restart.
const LOCKED: &str = "ZBSPWM_LOCKED";

/// Whether the session may have been locked when this zbspwm replaced another one, or
/// nothing if it did not.
pub fn was_locked() -> Option<bool> {
    std::env::var_os(LOCKED).map(|value| value != "0")
}

/// Replaces this process with a new zbspwm. Only returns if that fails.
pub fn restart(locked: bool) -> io::Error {
    // By name, so that a newly installed zbspwm is used.
    let mut args = std::env::args_os();
    let mut command = Command::new(args.next().unwrap_or_else(|| "zbspwm".into()));
    let locked = if locked { "1" } else { "0" };
    command.args(args).env(LOCKED, locked).exec()
}

/// Lets go of programs that have ended, including those started before a restart.
pub fn reap() {
    while let Ok(Some(_)) = wait(WaitOptions::NOHANG) {}
}
