//! The state on disk, which lets the layout survive a restart or a crash.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use zbspwm_core::State;

/// More than the limits of a state allow, so that whatever is saved can be loaded.
const MAX_SIZE: u64 = 16 << 20;

pub struct Saved {
    path: PathBuf,
    /// Tells this river from an earlier one with the same display name.
    river: String,
    last: String,
}

impl Saved {
    /// `display` is river's socket, which is new each time river starts.
    pub fn new(path: PathBuf, display: &Path) -> io::Result<Self> {
        let display = fs::metadata(display)?;
        Ok(Self {
            path,
            river: format!(
                "{}-{}-{}",
                display.ino(),
                display.mtime(),
                display.mtime_nsec()
            ),
            last: String::new(),
        })
    }

    /// What an earlier zbspwm saved in this river, if there was one. The state in it is
    /// missing when the file is damaged.
    pub fn load(&self) -> Option<Option<State>> {
        let file = fs::symlink_metadata(&self.path).ok()?;
        if !file.is_file() || file.len() > MAX_SIZE {
            return None;
        }
        let text = fs::read_to_string(&self.path).ok()?;
        let (river, state) = text.split_once('\n')?;
        (river == self.river).then(|| State::from_json(state))
    }

    /// Replaces the file in one step, so a crash cannot leave half of it.
    pub fn save(&mut self, state: String) -> io::Result<()> {
        if state == self.last {
            return Ok(());
        }
        let new = self.path.with_extension("new");
        // A new file, so that nothing can redirect it or widen its permissions.
        // There may be one left by a crash.
        let _ = fs::remove_file(&new);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        let text = format!("{}\n{state}", self.river);
        options.open(&new)?.write_all(text.as_bytes())?;
        fs::rename(&new, &self.path)?;
        self.last = state;
        Ok(())
    }

    pub fn delete(&mut self) {
        self.last.clear();
        // There may be none.
        let _ = fs::remove_file(&self.path);
    }
}
