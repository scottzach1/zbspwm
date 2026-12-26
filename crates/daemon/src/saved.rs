//! The state on disk, which lets the layout survive a restart or a crash.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use zwm_core::State;

pub struct Saved {
    path: PathBuf,
    last: String,
}

impl Saved {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            last: String::new(),
        }
    }

    /// Whether an earlier zwm left a file, damaged or not.
    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    /// The saved state, or nothing if it is missing or damaged.
    pub fn load(&self) -> Option<State> {
        State::from_json(&fs::read_to_string(&self.path).ok()?)
    }

    /// Replaces the file in one step, so a crash cannot leave half of it.
    pub fn save(&mut self, state: String) -> io::Result<()> {
        if state == self.last {
            return Ok(());
        }
        let new = self.path.with_extension("new");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600);
        options.open(&new)?.write_all(state.as_bytes())?;
        fs::rename(&new, &self.path)?;
        self.last = state;
        Ok(())
    }

    pub fn delete(&self) {
        // There may be none.
        let _ = fs::remove_file(&self.path);
    }
}
