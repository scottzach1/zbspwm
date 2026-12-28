//! The control socket, in bspwm's wire format: arguments that each end in a zero
//! byte, answered with text that starts with byte 7 on failure.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::getuid;
use zbspwm_core::{Event, Topics};

const FAILURE: u8 = 7;
/// What zbspc can send at most.
const MAX_MESSAGE: usize = 8192;
const MAX_CLIENTS: usize = 32;
const PATIENCE: Duration = Duration::from_secs(2);
/// Apart from the clients, so that bars never keep a command waiting.
const MAX_SUBSCRIBERS: usize = 32;
/// How many bytes of events may wait for a subscriber that does not read them.
const MAX_UNSENT: usize = 1 << 20;

/// What a command leads to.
pub enum Answer {
    Text(String),
    /// What happens, this many lines or until the client leaves. The number of
    /// events to be published that are older comes last.
    Events(Topics, Option<u32>, usize),
}

/// A client that hears of events, or gets a report whenever there is a new one.
struct Subscriber {
    stream: UnixStream,
    topics: Topics,
    last: String,
    unsent: VecDeque<u8>,
    left: Option<u32>,
    /// How many of the next events are from before it came.
    missed: usize,
}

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
    subscribers: Vec<Subscriber>,
    path: PathBuf,
}

/// How far a client has come.
enum Progress {
    Waiting,
    Done,
    Subscribed(Topics, Option<u32>, usize),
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

/// Refuses a directory that others can write to, where the socket and the saved
/// state could be theirs.
pub fn check_private(dir: &Path) -> Result<(), String> {
    let is_private = fs::metadata(dir).is_ok_and(|found| {
        found.is_dir() && found.uid() == getuid().as_raw() && found.mode() & 0o077 == 0
    });
    let error = || format!("{} is not a directory for you alone", dir.display());
    is_private.then_some(()).ok_or_else(error)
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
            subscribers: Vec::new(),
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
        let subscribers = self.subscribers.iter().map(|subscriber| {
            let mut flags = PollFlags::empty();
            flags.set(PollFlags::OUT, !subscriber.unsent.is_empty());
            // Hangups are reported anyway.
            (subscriber.stream.as_fd(), flags)
        });
        listener.into_iter().chain(clients).chain(subscribers)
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
    pub fn serve(&mut self, mut run: impl FnMut(&[&str]) -> Result<Answer, String>) {
        // First, to make room for new ones.
        self.advance(&mut run);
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
        self.advance(&mut run);
    }

    fn advance(&mut self, run: &mut impl FnMut(&[&str]) -> Result<Answer, String>) {
        for mut client in std::mem::take(&mut self.clients) {
            match client.advance(run) {
                Progress::Waiting => self.clients.push(client),
                Progress::Done => {}
                Progress::Subscribed(topics, left, missed)
                    if self.subscribers.len() < MAX_SUBSCRIBERS =>
                {
                    self.subscribers.push(Subscriber {
                        stream: client.stream,
                        topics,
                        last: String::new(),
                        unsent: VecDeque::new(),
                        left,
                        missed,
                    });
                }
                Progress::Subscribed(..) => {
                    client.reply = Some(failure("There are too many subscribers.\n").into());
                    self.clients.push(client);
                }
            }
        }
    }

    /// Sends the newest report to every subscriber that does not have it yet, and
    /// all events.
    pub fn publish(&mut self, report: impl FnOnce() -> String, events: &[Event]) {
        if !self.subscribers.is_empty() {
            let report = report();
            self.subscribers.retain_mut(|s| s.advance(&report, events));
        }
    }

    /// Whether anybody wants more than reports.
    pub fn wants_events(&self) -> bool {
        self.subscribers.iter().any(|s| s.topics.has_events())
    }
}

impl Subscriber {
    /// Returns false when the subscriber has all it wanted, or is gone. One that
    /// is slow misses the reports in between, so they do not pile up. It gets all
    /// events, or has to leave.
    fn advance(&mut self, report: &str, events: &[Event]) -> bool {
        let events = events.iter().skip(std::mem::take(&mut self.missed));
        for event in events.filter(|event| self.topics.include(event)) {
            if self.left == Some(0) {
                break;
            }
            self.unsent.extend(event.line().as_bytes());
            self.left = self.left.map(|left| left - 1);
        }
        if self.topics.has_events() && self.unsent.len() > MAX_UNSENT {
            return false;
        }
        let mut fds = [PollFd::new(&self.stream, PollFlags::empty())];
        let is_gone = PollFlags::HUP | PollFlags::ERR;
        if poll(&mut fds, Some(&Timespec::default())).is_ok()
            && fds[0].revents().intersects(is_gone)
        {
            return false;
        }
        loop {
            match send(&mut self.stream, &mut self.unsent) {
                Err(error) => return error.kind() == ErrorKind::WouldBlock,
                Ok(()) if self.left == Some(0) => return false,
                Ok(()) if self.last == report || !self.topics.has_report() => return true,
                Ok(()) => {
                    self.last = report.into();
                    self.unsent = report.as_bytes().to_vec().into();
                    self.left = self.left.map(|left| left - 1);
                }
            }
        }
    }
}

impl Client {
    /// Goes on reading or replying. The client is also done when it is late.
    fn advance(&mut self, run: &mut impl FnMut(&[&str]) -> Result<Answer, String>) -> Progress {
        if self.reply.is_none() {
            let open = self.read();
            if self.message.len() > MAX_MESSAGE {
                return Progress::Done;
            }
            if self.message.last() == Some(&0) {
                let reply = match answer(&self.message, run) {
                    Ok(Answer::Text(reply)) => reply.into_bytes(),
                    Ok(Answer::Events(topics, count, missed)) => {
                        return Progress::Subscribed(topics, count, missed);
                    }
                    Err(reply) => failure(&reply),
                };
                self.reply = Some(reply.into());
                self.deadline = Instant::now() + PATIENCE;
            } else if !open {
                return Progress::Done;
            }
        }
        let sent = self.reply.as_mut().is_some_and(|reply| {
            // A client that hangs up only loses its answer.
            let result = send(&mut self.stream, reply);
            !matches!(result, Err(error) if error.kind() == ErrorKind::WouldBlock)
        });
        if sent || Instant::now() >= self.deadline {
            Progress::Done
        } else {
            Progress::Waiting
        }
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

fn answer(
    message: &[u8],
    run: &mut impl FnMut(&[&str]) -> Result<Answer, String>,
) -> Result<Answer, String> {
    let text = std::str::from_utf8(message).map_err(|_| "Arguments must be UTF-8.\n")?;
    let args: Vec<_> = text
        .strip_suffix('\0')
        .unwrap_or(text)
        .split('\0')
        .collect();
    run(&args)
}

fn failure(reply: &str) -> Vec<u8> {
    [&[FAILURE], reply.as_bytes()].concat()
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbspwm_core::{Command, State, Window};

    fn echo(args: &[&str]) -> Result<Answer, String> {
        match args {
            ["fail"] => Err("no\n".into()),
            ["subscribe"] => Ok(Answer::Events(Topics::REPORT, None, 0)),
            ["subscribe", count] => Ok(Answer::Events(Topics::REPORT, count.parse().ok(), 0)),
            _ => Ok(Answer::Text(args.join("|"))),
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
    fn needs_a_private_directory() {
        let dir = std::env::temp_dir().join(format!("zbspwm-dir-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for (mode, is_private) in [(0o700, true), (0o750, false), (0o702, false)] {
            fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(check_private(&dir).is_ok(), is_private, "{mode:o}");
        }
        fs::remove_dir(&dir).unwrap();
        assert!(check_private(&dir).is_err());
        // It belongs to root.
        assert!(check_private(Path::new("/")).is_err());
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
        let mut run = |_: &[&str]| Ok(Answer::Text("x".repeat(1 << 20)));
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

    fn subscribe(socket: &mut Socket, message: &[u8]) -> UnixStream {
        let mut client = UnixStream::connect(&socket.path).unwrap();
        client.write_all(message).unwrap();
        client.set_nonblocking(true).unwrap();
        socket.serve(echo);
        client
    }

    /// What has arrived, and "(end)" if the connection was closed.
    fn received(client: &mut UnixStream) -> String {
        let mut text = Vec::new();
        let end = client.read_to_end(&mut text).map_or("", |_| "(end)");
        String::from_utf8(text).unwrap() + end
    }

    #[test]
    fn reports_changes_to_subscribers() {
        let mut socket = temporary("report");
        let mut forever = subscribe(&mut socket, b"subscribe\0");
        let mut twice = subscribe(&mut socket, b"subscribe\x002\0");
        assert!(socket.clients.is_empty() && socket.deadline().is_none());
        for report in ["a\n", "a\n", "b\n", "c\n"] {
            socket.publish(|| report.into(), &[]);
        }
        assert_eq!(received(&mut forever), "a\nb\nc\n");
        // Another test may be starting a program, which holds a copy of every
        // connection for a moment. So wait for the end.
        twice.set_nonblocking(false).unwrap();
        twice.set_read_timeout(Some(PATIENCE)).unwrap();
        assert_eq!(received(&mut twice), "a\nb\n(end)");
        assert_eq!(socket.subscribers.len(), 1);
        // One that only stops sending goes on receiving.
        forever.shutdown(std::net::Shutdown::Write).unwrap();
        socket.publish(|| "d\n".into(), &[]);
        assert_eq!(received(&mut forever), "d\n");
        forever.shutdown(std::net::Shutdown::Both).unwrap();
        socket.publish(|| "d\n".into(), &[]);
        assert!(socket.subscribers.is_empty());
        socket.publish(|| unreachable!(), &[]);
    }

    #[test]
    fn a_slow_subscriber_gets_the_newest_report() {
        let mut socket = temporary("slow");
        let mut slow = subscribe(&mut socket, b"subscribe\0");
        let report = |i: usize| format!("{i}{}\n", "x".repeat(5000));
        for i in 0..1000 {
            socket.publish(|| report(i), &[]);
        }
        assert!(socket.subscribers[0].unsent.len() <= report(999).len());
        assert_eq!(socket.fds().last().unwrap().1, PollFlags::OUT);
        let mut text = String::new();
        while !socket.subscribers[0].unsent.is_empty() || !text.ends_with(&report(999)) {
            text += &received(&mut slow);
            socket.publish(|| report(999), &[]);
        }
        assert_eq!(socket.fds().last().unwrap().1, PollFlags::empty());
        assert!(text.lines().count() < 1000);
        for line in text.lines() {
            let number = line.trim_end_matches('x').parse().unwrap();
            assert_eq!(format!("{line}\n"), report(number));
        }
    }

    #[test]
    fn a_blocked_subscriber_gets_whole_reports_in_order() {
        let mut socket = temporary("blocked");
        let mut once = subscribe(&mut socket, b"subscribe\x001\0");
        let mut forever = subscribe(&mut socket, b"subscribe\0");
        let big = "x".repeat(1 << 20) + "\n";
        let (mut first, mut second) = (String::new(), String::new());
        // The state goes back to an earlier one while the big report is unsent.
        for report in ["a\n", &big, "a\n"] {
            socket.publish(|| report.into(), &[]);
        }
        while !second.ends_with("x\na\n") {
            first += &received(&mut once);
            second += &received(&mut forever);
            socket.publish(|| "a\n".into(), &[]);
        }
        assert!(first.starts_with("a\n(end)"));
        assert_eq!(second, format!("a\n{big}a\n"));

        let mut once = subscribe(&mut socket, b"subscribe\x001\0");
        socket.publish(|| big.clone(), &[]);
        assert_eq!(socket.subscribers.len(), 2);
        let mut text = String::new();
        while !text.ends_with("(end)") {
            text += &received(&mut once);
            socket.publish(|| "b\n".into(), &[]);
        }
        assert_eq!(text, big + "(end)");
    }

    /// What a state tells when two windows open.
    fn two_windows() -> Vec<Event> {
        let mut state = State::default();
        state.watch();
        (0..2).for_each(|_| _ = state.add_window(Window::default()));
        state.take_events()
    }

    #[test]
    fn events_go_to_those_who_want_them() {
        let mut socket = temporary("events");
        let run = |args: &[&str]| match Command::parse(args) {
            Ok(Command::Subscribe { topics, count }) => Ok(Answer::Events(topics, count, 0)),
            _ => unreachable!(),
        };
        let subscribe = |socket: &mut Socket, message: &[u8]| {
            let mut client = UnixStream::connect(&socket.path).unwrap();
            client.write_all(message).unwrap();
            socket.serve(run);
            client.set_read_timeout(Some(PATIENCE)).unwrap();
            client
        };
        let mut bar = subscribe(&mut socket, b"subscribe\0");
        assert!(!socket.wants_events());
        let mut once = subscribe(&mut socket, b"subscribe\0-c\x001\0node_add\0");
        let mut both = subscribe(&mut socket, b"subscribe\0report\0node_add\0");
        assert!(socket.wants_events());
        let events = two_windows();
        socket.publish(|| "a\n".into(), &events);
        socket.publish(|| "a\n".into(), &[]);
        assert_eq!(
            received(&mut once),
            "node_add 0x00000001 0x00000001 0x00000000 0x00000001\n(end)"
        );
        for client in [&mut bar, &mut both] {
            client.set_nonblocking(true).unwrap();
        }
        assert_eq!(received(&mut bar), "a\n");
        let text = received(&mut both);
        assert_eq!(text.matches("node_add").count(), 2);
        assert!(text.ends_with("\na\n"));
        // One who comes between two events only gets the second.
        let mut late = UnixStream::connect(&socket.path).unwrap();
        late.write_all(b"subscribe\0-c\x001\0node_add\0").unwrap();
        socket.serve(|args| match run(args) {
            Ok(Answer::Events(topics, count, _)) => Ok(Answer::Events(topics, count, 1)),
            other => other,
        });
        let is_add = |event: &&Event| event.line().starts_with("node_add");
        let adds: Vec<_> = events.iter().filter(is_add).cloned().collect();
        socket.publish(|| "a\n".into(), &adds);
        assert_eq!(received(&mut late), format!("{}(end)", adds[1].line()));
    }

    #[test]
    fn who_does_not_listen_has_to_leave() {
        let mut socket = temporary("deaf");
        let topics = |_: &[&str]| match Command::parse(&["subscribe", "all"]) {
            Ok(Command::Subscribe { topics, count }) => Ok(Answer::Events(topics, count, 0)),
            _ => unreachable!(),
        };
        let mut client = UnixStream::connect(&socket.path).unwrap();
        client.write_all(b"subscribe\0all\0").unwrap();
        socket.serve(topics);
        let events = two_windows();
        let mut rounds = 0;
        while !socket.subscribers.is_empty() {
            socket.publish(String::new, &events);
            rounds += 1;
            assert!(rounds < 100_000);
        }
        client.set_read_timeout(Some(PATIENCE)).unwrap();
        // It got everything until then in order, and learns that it is over.
        assert!(received(&mut client).ends_with("(end)"));
    }

    #[test]
    fn subscribers_leave_room_for_commands() {
        let mut socket = temporary("many");
        let mut subscribers: Vec<_> = (0..=MAX_SUBSCRIBERS)
            .map(|_| subscribe(&mut socket, b"subscribe\0"))
            .collect();
        socket.serve(echo);
        assert_eq!(socket.subscribers.len(), MAX_SUBSCRIBERS);
        let last = received(subscribers.last_mut().unwrap());
        assert_eq!(last, "\x07There are too many subscribers.\n(end)");
        let mut client = subscribe(&mut socket, b"node\0");
        assert_eq!(received(&mut client), "node(end)");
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
