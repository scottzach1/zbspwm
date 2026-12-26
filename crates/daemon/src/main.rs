//! zwm, a window manager for the river compositor.

mod protocol;
mod river;
mod socket;
mod spawn;

use std::error::Error;
use std::io::ErrorKind;
use std::process::ExitCode;
use std::time::Instant;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_client::Connection;
use wayland_client::backend::WaylandError;

use river::{River, Status};
use socket::Socket;

/// Also set on hangup, when reading reports the error.
const READABLE: PollFlags = PollFlags::IN.union(PollFlags::HUP).union(PollFlags::ERR);

/// Whether an operation has to be tried again later.
fn would_block<T>(result: Result<T, WaylandError>) -> Result<bool, WaylandError> {
    match result {
        Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => Ok(true),
        result => result.map(|_| false),
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let variable = |name| std::env::var_os(name);
    let path = socket::path(
        variable("XDG_RUNTIME_DIR").as_deref(),
        variable("WAYLAND_DISPLAY").as_deref(),
    )?;
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let mut river = River::new(queue.handle(), path.clone());
    connection.display().get_registry(&queue.handle(), ());
    queue.roundtrip(&mut river)?;
    if !river.is_supported() {
        return Err("this compositor is not river 0.5.2 or later".into());
    }

    let mut socket = None;
    loop {
        queue.dispatch_pending(&mut river)?;
        match river.status() {
            Status::Waiting => {}
            Status::Refused => return Err("another window manager is already running".into()),
            Status::Finished => return Ok(()),
            Status::Running if socket.is_none() => socket = Some(Socket::bind(path.clone())?),
            Status::Running => {}
        }
        river.children.reap();
        // River may be too busy to take everything at once.
        let unsent = would_block(queue.flush())?;
        let Some(events) = queue.prepare_read() else {
            continue;
        };

        let timeout = socket.as_ref().and_then(Socket::deadline).map(|deadline| {
            let left = deadline.saturating_duration_since(Instant::now());
            // Round up, so the client is really late when poll returns.
            Timespec {
                tv_sec: left.as_secs() as i64 + 1,
                tv_nsec: 0,
            }
        });
        let river_has_events = {
            let mut wanted = PollFlags::IN;
            wanted.set(PollFlags::OUT, unsent);
            let mut fds = vec![PollFd::from_borrowed_fd(events.connection_fd(), wanted)];
            if let Some(socket) = &socket {
                fds.extend(
                    socket
                        .fds()
                        .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN)),
                );
            }
            match poll(&mut fds, timeout.as_ref()) {
                Ok(_) | Err(rustix::io::Errno::INTR) => fds[0].revents().intersects(READABLE),
                Err(error) => return Err(error.into()),
            }
        };
        if river_has_events {
            would_block(events.read())?;
        } else {
            drop(events);
        }
        queue.dispatch_pending(&mut river)?;
        if let Some(socket) = &mut socket {
            socket.serve(|args| river.command(args));
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("zwm: {error}");
            ExitCode::FAILURE
        }
    }
}
