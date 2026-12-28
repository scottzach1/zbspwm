//! `zbspc`, which sends its arguments to zbspwm and prints the reply. It works like the
//! `bspc` of bspwm, and with bspwm too.

use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::Errno;

/// The first byte of a reply that is an error.
const FAILURE: u8 = 7;
/// What zbspwm reads at most.
const MAX_MESSAGE: usize = 8192;

/// As zbspwm tells the programs that it starts, or else where it is by default.
fn socket_path() -> Result<PathBuf, String> {
    let variable = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(path) = variable("BSPWM_SOCKET") {
        return Ok(path.into());
    }
    let dir = variable("XDG_RUNTIME_DIR");
    let (Some(dir), Some(display)) = (dir, variable("WAYLAND_DISPLAY")) else {
        return Err("BSPWM_SOCKET is not set, and this is not a Wayland session.".into());
    };
    let mut name = OsString::from("zbspwm-");
    // It can also be a path.
    name.push(Path::new(&display).file_name().unwrap_or(&display));
    name.push(".sock");
    Ok(Path::new(&dir).join(name))
}

/// Each argument ends with a zero byte.
fn message<'a>(args: impl Iterator<Item = &'a OsStr>) -> Result<Vec<u8>, String> {
    let message: Vec<_> = args
        .flat_map(|arg| arg.as_bytes().iter().copied().chain([0]))
        .collect();
    if message.len() > MAX_MESSAGE {
        return Err("The arguments are too long.".into());
    }
    Ok(message)
}

/// Prints what comes until zbspwm hangs up, or whoever reads the output does. Returns
/// whether the command worked.
fn print_reply(mut stream: UnixStream) -> io::Result<bool> {
    let mut buffer = [0; 8192];
    let mut failed = None;
    loop {
        let (reply, output) = (&stream, io::stdout());
        let mut fds = [
            PollFd::new(reply, PollFlags::IN),
            // A closed pipe is always reported. Events may not come for hours.
            PollFd::new(&output, PollFlags::empty()),
        ];
        match poll(&mut fds, None) {
            Err(Errno::INTR) => continue,
            result => result?,
        };
        let is_closed = fds[1].revents().intersects(PollFlags::ERR | PollFlags::HUP);
        if fds[0].revents().is_empty() {
            if is_closed {
                return Ok(true);
            }
            continue;
        }
        let count = match stream.read(&mut buffer) {
            Ok(0) => return Ok(failed != Some(true)),
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        let mut text = &buffer[..count];
        if failed.is_none() {
            failed = Some(text[0] == FAILURE);
            text = text.strip_prefix(&[FAILURE]).unwrap_or(text);
        }
        if failed == Some(true) {
            io::stderr().write_all(text)?;
            continue;
        }
        let mut output = output.lock();
        // Each event has to arrive at once, also in a pipe.
        match output.write_all(text).and_then(|()| output.flush()) {
            Err(error) if error.kind() == ErrorKind::BrokenPipe => return Ok(true),
            result => result?,
        }
    }
}

fn run() -> Result<bool, String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() {
        return Err("No arguments given.".into());
    }
    let path = socket_path()?;
    if args[0] == "--print-socket-path" {
        let text = [path.as_os_str().as_bytes(), b"\n"].concat();
        return match io::stdout().write_all(&text) {
            Ok(()) => Ok(true),
            Err(error) => Err(error.to_string()),
        };
    }
    let message = message(args.iter().map(OsString::as_os_str))?;
    let mut stream = UnixStream::connect(&path)
        .map_err(|error| format!("Failed to connect to {}: {error}.", path.display()))?;
    stream
        .write_all(&message)
        .map_err(|error| format!("Failed to send the command: {error}."))?;
    print_reply(stream).map_err(|error| format!("Failed to read the reply: {error}."))
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            // Nobody is left to tell if this fails too.
            let _ = writeln!(io::stderr(), "zbspc: {error}");
            ExitCode::FAILURE
        }
    }
}
