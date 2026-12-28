//! Tells the program which commit it is from, if it is built in its repository.

use std::path::Path;
use std::process::Command;

#[allow(clippy::disallowed_methods, reason = "nothing waits for a build")]
fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}

/// What the program is made of. Other files do not make it a different one.
const SOURCES: [&str; 4] = [
    "..",
    "../../protocol",
    "../../Cargo.toml",
    "../../Cargo.lock",
];

/// Only of this repository, not of one that the source was unpacked in.
fn commit() -> Option<String> {
    let top = Path::new(&git(&["rev-parse", "--show-toplevel"])?).canonicalize();
    let here = Path::new("../..").canonicalize();
    if top.ok()? != here.ok()? {
        return None;
    }
    for file in ["HEAD", "logs/HEAD"] {
        let file = git(&["rev-parse", "--git-path", file])?;
        // Cargo would build again each time for one that is missing.
        if Path::new(&file).exists() {
            println!("cargo::rerun-if-changed={file}");
        }
    }
    let commit = git(&["rev-parse", "--short", "HEAD"])?;
    let changes = git(&[&["status", "--porcelain", "--"], &SOURCES[..]].concat())?;
    let mark = if changes.is_empty() { "" } else { "-dirty" };
    Some(commit + mark)
}

fn main() {
    for path in SOURCES {
        println!("cargo::rerun-if-changed={path}");
    }
    let version = env!("CARGO_PKG_VERSION");
    let version = commit().map_or(version.into(), |commit| format!("{version} ({commit})"));
    println!("cargo::rustc-env=ZBSPWM_VERSION={version}");
}
