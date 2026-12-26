//! The control socket, in bspwm's wire format: arguments that each end in a zero
//! byte, answered with text that starts with byte 7 on failure.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::event::PollFlags;

const FAILURE: u8 = 7;
/// What bspc can send at most.
const MAX_MESSAGE: usize = 8192;
const MAX_CLIENTS: usize = 32;
const PATIENCE: Duration = Duration::from_secs(2);

struct Client {
    stream: UnixStream,
    message: Vec<u8>,
    /// What is left to send, once the message is complete.
    reply: Option<VecDeque<u8>>,
    deadline: Instant,
}

pub struct Socket {
    listener: UnixListener,
    clients: Vec<Client>,
    path: PathBuf,
}

/// The socket path for a session. `display` has to be a plain name, because an
/// absolute path would put the socket outside the private runtime directory.
pub fn path(runtime_dir: Option<&OsStr>, display: Option<&OsStr>) -> Result<PathBuf, String> {
    let dir = runtime_dir.map(Path::new).filter(|dir| dir.is_absolute());
    let dir = dir.ok_or("XDG_RUNTIME_DIR is not set to an absolute path")?;
    let display = display
        .and_then(OsStr::to_str)
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .ok_or("WAYLAND_DISPLAY is not a plain name")?;
    Ok(dir.join(format!("zbspwm-{display}.sock")))
}

impl Socket {
    /// Replaces a socket left by a crash. Only call this once river has accepted
    /// zbspwm, because until then the old socket may be in use.
    pub fn bind(path: PathBuf) -> std::io::Result<Self> {
        if fs::symlink_metadata(&path).is_ok_and(|found| found.file_type().is_socket()) {
            fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            clients: Vec::new(),
            path,
        })
    }

    /// What to wait for: clients to read from, or with room for more of a reply.
    pub fn fds(&self) -> impl Iterator<Item = (BorrowedFd<'_>, PollFlags)> {
        let clients = self.clients.iter().map(|client| {
            let waiting = client.reply.is_none();
            let flags = if waiting {
                PollFlags::IN
            } else {
                PollFlags::OUT
            };
            (client.stream.as_fd(), flags)
        });
        let listener = self.has_room().then(|| self.listener.as_fd());
        let listener = listener.map(|fd| (fd, PollFlags::IN));
        listener.into_iter().chain(clients)
    }

    /// Others wait in the kernel's queue until there is.
    fn has_room(&self) -> bool {
        self.clients.len() < MAX_CLIENTS
    }

    /// When the first unfinished client runs out of time.
    pub fn deadline(&self) -> Option<Instant> {
        self.clients.iter().map(|client| client.deadline).min()
    }

    /// Answers every client that has sent a whole message.
    pub fn serve(&mut self, mut run: impl FnMut(&[&str]) -> Result<String, String>) {
        // First, to make room for new ones.
        self.clients.retain_mut(|client| client.advance(&mut run));
        while self.has_room()
            && let Ok((stream, _)) = self.listener.accept()
        {
            if stream.set_nonblocking(true).is_ok() {
                self.clients.push(Client {
                    stream,
                    message: Vec::new(),
                    reply: None,
                    deadline: Instant::now() + PATIENCE,
                });
            }
        }
        self.clients.retain_mut(|client| client.advance(&mut run));
    }
}

impl Client {
    /// Goes on reading or replying. Returns false when the client is done or late.
    fn advance(&mut self, run: &mut impl FnMut(&[&str]) -> Result<String, String>) -> bool {
        if self.reply.is_none() {
            let open = self.read();
            if self.message.len() > MAX_MESSAGE {
                return false;
            }
            if self.message.last() == Some(&0) {
                self.reply = Some(answer(&self.message, run).into());
                self.deadline = Instant::now() + PATIENCE;
            } else if !open {
                return false;
            }
        }
        let sent = self.reply.as_mut().is_some_and(|reply| {
            // A client that hangs up only loses its answer.
            let result = send(&mut self.stream, reply);
            !matches!(result, Err(error) if error.kind() == ErrorKind::WouldBlock)
        });
        !sent && Instant::now() < self.deadline
    }

    /// Reads what has arrived. Returns false when no more can follow.
    fn read(&mut self) -> bool {
        let mut buffer = [0; 1024];
        while self.message.len() <= MAX_MESSAGE {
            match self.stream.read(&mut buffer) {
                Ok(0) => return false,
                Ok(count) => self.message.extend_from_slice(&buffer[..count]),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return error.kind() == ErrorKind::WouldBlock,
            }
        }
        false
    }
}

/// Sends as much as fits, and leaves the rest in `reply`.
fn send(stream: &mut UnixStream, reply: &mut VecDeque<u8>) -> std::io::Result<()> {
    while !reply.is_empty() {
        match stream.write(reply.as_slices().0) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(count) => drop(reply.drain(..count)),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn answer(message: &[u8], run: &mut impl FnMut(&[&str]) -> Result<String, String>) -> Vec<u8> {
    let text = std::str::from_utf8(message).map_err(|_| "Arguments must be UTF-8.\n".to_owned());
    let result = text.and_then(|text| {
        let args: Vec<_> = text
            .strip_suffix('\0')
            .unwrap_or(text)
            .split('\0')
            .collect();
        run(&args)
    });
    match result {
        Ok(reply) => reply.into_bytes(),
        Err(reply) => [&[FAILURE], reply.as_bytes()].concat(),
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo(args: &[&str]) -> Result<String, String> {
        match args {
            ["fail"] => Err("no\n".into()),
            _ => Ok(args.join("|")),
        }
    }

    fn ask(name: &str, parts: &[&[u8]]) -> Vec<u8> {
        let file = format!("zbspwm-test-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(file);
        let mut socket = Socket::bind(path.clone()).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let mut client = UnixStream::connect(&path).unwrap();
        for part in parts {
            client.write_all(part).unwrap();
            socket.serve(echo);
        }
        let waiting = socket.clients.len();
        drop(socket);
        assert!(!path.exists());
        let mut reply = Vec::new();
        client.read_to_end(&mut reply).unwrap_or_default();
        if waiting > 0 {
            reply.extend(b"(waiting)");
        }
        reply
    }

    #[test]
    fn answers_like_bspwm() {
        assert_eq!(ask("ok", &[b"node\0-f\0west\0"]), b"node|-f|west");
        assert_eq!(ask("fail", &[b"fail\0"]), b"\x07no\n");
        assert_eq!(ask("utf8", &[b"\xff\0"])[0], FAILURE);
    }

    #[test]
    fn waits_for_the_rest_of_a_message() {
        assert_eq!(ask("split", &[b"node\0-", b"c\0"]), b"node|-c");
        assert_eq!(ask("partial", &[b"node"]), b"(waiting)");
    }

    #[test]
    fn drops_oversized_messages() {
        assert_eq!(ask("huge", &[&[b'a'; MAX_MESSAGE + 1]]), b"");
    }

    fn temporary(name: &str) -> Socket {
        let file = format!("zbspwm-test-{}-{name}", std::process::id());
        Socket::bind(std::env::temp_dir().join(file)).unwrap()
    }

    #[test]
    fn sends_long_replies_whole() {
        let mut socket = temporary("long");
        let mut client = UnixStream::connect(&socket.path).unwrap();
        client.write_all(b"long\0").unwrap();
        let mut run = |_: &[&str]| Ok("x".repeat(1 << 20));
        socket.serve(&mut run);
        assert_eq!(socket.fds().last().unwrap().1, PollFlags::OUT);
        let reader = std::thread::spawn(move || {
            let mut reply = Vec::new();
            client.read_to_end(&mut reply).unwrap();
            reply.len()
        });
        while !socket.clients.is_empty() {
            socket.serve(&mut run);
        }
        assert_eq!(reader.join().unwrap(), 1 << 20);
    }

    #[test]
    fn makes_room_for_new_clients() {
        let mut socket = temporary("room");
        let connect = |socket: &Socket| UnixStream::connect(&socket.path).unwrap();
        let _slow: Vec<_> = (0..MAX_CLIENTS).map(|_| connect(&socket)).collect();
        socket.serve(echo);
        assert_eq!(socket.clients.len(), MAX_CLIENTS);
        for client in &mut socket.clients {
            client.deadline = Instant::now();
        }
        let mut client = connect(&socket);
        client.write_all(b"node\0").unwrap();
        socket.serve(echo);
        let mut reply = Vec::new();
        client.read_to_end(&mut reply).unwrap();
        assert_eq!(reply, b"node");
    }

    #[test]
    fn a_burst_of_clients_waits_its_turn() {
        let mut socket = temporary("burst");
        let mut clients: Vec<_> = (0..MAX_CLIENTS + 8)
            .map(|_| UnixStream::connect(&socket.path).unwrap())
            .collect();
        for client in &mut clients {
            client.write_all(b"node\0").unwrap();
        }
        socket.serve(echo);
        socket.serve(echo);
        for client in &mut clients {
            let mut reply = Vec::new();
            client.read_to_end(&mut reply).unwrap();
            assert_eq!(reply, b"node");
        }
    }

    #[test]
    fn stays_inside_the_runtime_directory() {
        let path = |dir: &str, display: &str| {
            super::path(Some(OsStr::new(dir)), Some(OsStr::new(display)))
        };
        let good = path("/run/user/1", "wayland-1").unwrap();
        assert_eq!(good, Path::new("/run/user/1/zbspwm-wayland-1.sock"));
        for display in ["", "/tmp/x", "../x"] {
            assert!(path("/run/user/1", display).is_err(), "{display}");
        }
        assert!(path("relative", "wayland-1").is_err());
        assert!(super::path(None, Some(OsStr::new("wayland-1"))).is_err());
    }
}
