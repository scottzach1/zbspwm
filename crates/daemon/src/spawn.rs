//! Starting programs without waiting for them.

use std::path::Path;
use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub struct Children(Vec<Child>);

impl Children {
    pub fn start(&mut self, program: &str, socket: &Path) {
        let child = Command::new(program)
            .env("BSPWM_SOCKET", socket)
            .stdin(Stdio::null())
            .spawn();
        match child {
            Ok(child) => self.0.push(child),
            Err(error) => eprintln!("zwm: cannot start {program}: {error}"),
        }
    }

    /// Lets go of programs that have ended.
    pub fn reap(&mut self) {
        self.0
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }
}
