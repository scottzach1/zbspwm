//! zwm, a window manager for the river compositor.

mod protocol;
mod river;
mod saved;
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
use saved::Saved;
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

/// Saves the layout if it may have changed.
fn save(river: &mut River, saved: &mut Saved) {
    if let Some(state) = river.take_unsaved()
        && let Err(error) = state.and_then(|s| saved.save(s).map_err(|e| e.to_string()))
    {
        // Losing the layout later is better than losing the session now.
        eprintln!("zwm: cannot save the layout: {error}");
    }
}

/// Returns when a new zwm should replace this one, and whether the session may be
/// locked.
fn run() -> Result<bool, Box<dyn Error>> {
    let variable = |name| std::env::var_os(name);
    let display = variable("WAYLAND_DISPLAY").unwrap_or_default();
    let path = socket::path(variable("XDG_RUNTIME_DIR").as_deref(), Some(&display))?;
    let mut saved = Saved::new(path.with_extension("json"), &path.with_file_name(&display))?;
    let earlier = saved.load();
    let maybe_locked = spawn::was_locked().unwrap_or(earlier.is_some());
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let mut river = River::new(
        queue.handle(),
        path.clone(),
        earlier.flatten(),
        maybe_locked,
    );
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
            Status::Finished => {
                save(&mut river, &mut saved);
                return Ok(river.is_locked());
            }
            Status::Running if socket.is_none() => socket = Some(Socket::bind(path.clone())?),
            Status::Running => {}
        }
        if river.is_quitting() {
            saved.delete();
        } else {
            save(&mut river, &mut saved);
        }
        spawn::reap();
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
                        .map(|(fd, flags)| PollFd::from_borrowed_fd(fd, flags)),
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
        // Once river has let go, a command would be lost.
        if let Some(socket) = &mut socket
            && river.status() == Status::Running
        {
            socket.serve(|args| river.command(args));
        }
    }
}

fn main() -> ExitCode {
    let error = run().map_or_else(|error| error, |locked| spawn::restart(locked).into());
    eprintln!("zwm: {error}");
    ExitCode::FAILURE
}
