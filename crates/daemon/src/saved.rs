//! The state on disk, which lets the layout survive a restart or a crash.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use zbspwm_core::{MAX_SAVED, State};

/// With room for the first line.
const MAX_SIZE: u64 = MAX_SAVED as u64 + 1024;

/// What an earlier zbspwm left.
pub enum Earlier {
    /// There was none in this river.
    None,
    /// There was one, but its state cannot be read.
    Damaged,
    Saved(Box<State>),
}

impl Earlier {
    pub fn state(self) -> Option<State> {
        match self {
            Self::None | Self::Damaged => None,
            Self::Saved(state) => Some(*state),
        }
    }
}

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

    /// What an earlier zbspwm saved in this river.
    pub fn load(&self) -> Earlier {
        let found = fs::symlink_metadata(&self.path);
        if found
            .as_ref()
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            return Earlier::None;
        }
        // Anything but another river's file may be left by an earlier zbspwm.
        let is_usable = found.is_ok_and(|file| file.is_file() && file.len() <= MAX_SIZE);
        let text = is_usable.then(|| fs::read_to_string(&self.path).ok());
        match text.flatten().as_deref().and_then(|t| t.split_once('\n')) {
            Some((river, _)) if river != self.river => Earlier::None,
            Some((_, state)) => State::from_json(state)
                .map_or(Earlier::Damaged, |state| Earlier::Saved(state.into())),
            None => Earlier::Damaged,
        }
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

/// Reads a file from `zbspc wm -d`, and refuses one that the next zbspwm would not load.
pub fn read(path: &Path) -> Result<String, String> {
    // Nobody knows where zbspwm was started, and zbspc does not tell where it is.
    if !path.is_absolute() {
        return Err("the path has to be absolute".into());
    }
    // Before opening it, as a pipe would wait for a writer.
    let file = fs::metadata(path).map_err(|error| error.to_string())?;
    if !file.is_file() || file.len() > MAX_SIZE {
        return Err("not a file, or too long".into());
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let state = State::from_dump(&text).ok_or("this is not from 'wm -d', or damaged")?;
    state.to_json()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_that_there_was_an_earlier_zbspwm() {
        let name = format!("zbspwm-saved-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut saved = Saved::new(path.clone(), Path::new("/")).unwrap();
        assert!(matches!(saved.load(), Earlier::None));
        saved.save(State::default().to_json().unwrap()).unwrap();
        assert!(matches!(saved.load(), Earlier::Saved(_)));
        let first = format!("{}\n", saved.river);
        for damaged in ["", "no line break", &format!("{first}{{}}"), &first] {
            fs::write(&path, damaged).unwrap();
            assert!(!matches!(saved.load(), Earlier::None), "{damaged}");
        }
        fs::write(&path, b"\xff\n").unwrap();
        assert!(matches!(saved.load(), Earlier::Damaged));
        fs::write(&path, "another river\n{}").unwrap();
        assert!(matches!(saved.load(), Earlier::None));
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(MAX_SIZE + 1).unwrap();
        assert!(matches!(saved.load(), Earlier::Damaged));
        saved.delete();
        fs::create_dir(&path).unwrap();
        assert!(matches!(saved.load(), Earlier::Damaged));
        fs::remove_dir(&path).unwrap();
    }
}
