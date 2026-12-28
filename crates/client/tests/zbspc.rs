//! Runs `zbspc` against a socket that this test answers.
#![allow(clippy::unwrap_used, reason = "a test may panic")]
#![allow(clippy::disallowed_methods, reason = "a test may wait")]

use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::thread;

struct Server {
    dir: PathBuf,
    listener: UnixListener,
}

impl Server {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("zbspc-{}-{test}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let listener = UnixListener::bind(dir.join("zbspwm-wayland-7.sock")).unwrap();
        Self { dir, listener }
    }

    fn zbspc(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_zbspc"));
        command
            .env_clear()
            .env("BSPWM_SOCKET", self.dir.join("zbspwm-wayland-7.sock"));
        command
    }

    /// Runs a command, and returns what it sent and how it ended.
    fn answer(&self, command: &mut Command, replies: &[&[u8]]) -> (Vec<u8>, Output) {
        thread::scope(|scope| {
            let output = scope.spawn(|| command.output().unwrap());
            let (mut stream, _) = self.listener.accept().unwrap();
            let sent = read(&mut stream);
            for reply in replies {
                stream.write_all(reply).unwrap();
                thread::yield_now();
            }
            drop(stream);
            (sent, output.join().unwrap())
        })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn read(stream: &mut UnixStream) -> Vec<u8> {
    let mut buffer = [0; 10_000];
    let count = stream.read(&mut buffer).unwrap();
    buffer[..count].to_vec()
}

#[test]
fn sends_the_arguments_and_prints_the_reply() {
    let server = Server::new("reply");
    let mut command = server.zbspc();
    command.args(["config", "status_prefix", ""]);
    command.arg(OsStr::from_bytes(b"\xff"));
    let long = [b'x'; 20_000];
    let (sent, output) = server.answer(&mut command, &[b"one\n", &long, b"\x07\xfe"]);
    assert_eq!(sent, b"config\0status_prefix\0\0\xff\0");
    assert!(output.status.success());
    // Only the first byte of all tells about an error.
    assert_eq!(output.stdout, [b"one\n", &long[..], b"\x07\xfe"].concat());
    let (_, output) = server.answer(server.zbspc().arg("-x"), &[]);
    assert!(output.status.success() && output.stdout.is_empty());
}

#[test]
fn an_error_goes_to_stderr() {
    let server = Server::new("error");
    let (_, output) = server.answer(server.zbspc().arg("x"), &[b"\x07", b"no such ", b"thing\n"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stderr, b"no such thing\n");
    assert!(output.stdout.is_empty());
}

#[test]
fn finds_the_socket_and_says_why_it_cannot_work() {
    let server = Server::new("socket");
    let mut command = server.zbspc();
    command
        .env("BSPWM_SOCKET", "")
        .env("XDG_RUNTIME_DIR", &server.dir)
        .env("WAYLAND_DISPLAY", "wayland-7")
        .arg("--print-socket-path");
    let path = format!("{}/zbspwm-wayland-7.sock\n", server.dir.display());
    assert_eq!(command.output().unwrap().stdout, path.as_bytes());
    command.env_remove("WAYLAND_DISPLAY");
    let huge = "x".repeat(8192);
    let mut missing = server.zbspc();
    missing.env("BSPWM_SOCKET", "/nowhere").arg("x");
    for (command, reason) in [
        (&mut command, "not a Wayland session"),
        (&mut server.zbspc(), "No arguments given"),
        (server.zbspc().arg(huge), "too long"),
        (&mut missing, "Failed to connect to /nowhere"),
    ] {
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{reason}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn prints_events_at_once_and_ends_with_their_reader() {
    let server = Server::new("events");
    let mut command = server.zbspc();
    let mut child = command
        .args(["subscribe", "report"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (mut stream, _) = server.listener.accept().unwrap();
    read(&mut stream);
    let mut output = BufReader::new(child.stdout.take().unwrap());
    for event in ["first\n", "second\n"] {
        stream.write_all(event.as_bytes()).unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        assert_eq!(line, event);
    }
    // No event comes after this, so only the closed pipe can end it.
    drop(output);
    assert!(child.wait().unwrap().success());
}
