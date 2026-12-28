//! zbspwm, a window manager for the river compositor.

mod log;
mod motion;
mod paint;
mod process;
mod protocol;
mod river;
mod saved;
mod socket;
mod spawn;

use std::error::Error;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_client::Connection;
use wayland_client::backend::WaylandError;

use river::{River, Status};
use saved::{Earlier, Saved};
use socket::Socket;
use zbspwm_hotkeys::Hotkeys;

/// Also set on hangup, when reading reports the error.
const READABLE: PollFlags = PollFlags::IN.union(PollFlags::HUP).union(PollFlags::ERR);

/// The longest `sxhkdrc` to read.
const MAX_CONFIG: u64 = 1 << 20;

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
        log::error(format_args!("cannot save the layout: {error}"));
    }
}

/// The user's files.
#[derive(Default)]
struct Files {
    bspwmrc: Option<PathBuf>,
    sxhkdrc: Option<PathBuf>,
}

/// Opens the first terminal that is installed. The user's shell may not be like `sh`.
const ANY_TERMINAL: &str = "sh -c 'for name in xdg-terminal-exec foot ghostty kitty alacritty \
    konsole gnome-terminal; do command -v $name >/dev/null && exec $name; done; \
    echo zbspwm: there is no terminal >&2'";

const MISSING: &str = "a file is missing";

const USAGE: &str = "usage: zbspwm [-c BSPWMRC] [--sxhkdrc FILE], or zbspwm --version";

/// With the commit, if it is known.
const VERSION: &str = env!("ZBSPWM_VERSION");

/// The files given as arguments, or nothing for the usual ones.
fn arguments() -> Result<Files, String> {
    let mut files = Files::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(option) = args.next() {
        let file = match option.to_str() {
            // Not to be searched in PATH.
            Some("-c") => {
                let file = args.next().ok_or(MISSING)?;
                let file = std::path::absolute(file).map_err(|error| format!("-c: {error}"))?;
                files.bspwmrc = Some(file);
                continue;
            }
            Some("--sxhkdrc") => &mut files.sxhkdrc,
            _ => return Err(USAGE.into()),
        };
        *file = Some(args.next().ok_or(MISSING)?.into());
    }
    Ok(files)
}

/// Where the user keeps settings, as for bspwm and sxhkd. Never relative to the
/// working directory, where the files could be anyone's.
fn config_home() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).map(PathBuf::from);
    let absolute = |path: &PathBuf| path.is_absolute();
    let home = || {
        set("HOME")
            .filter(absolute)
            .map(|home| home.join(".config"))
    };
    set("XDG_CONFIG_HOME").filter(absolute).or_else(home)
}

/// Reads a file like sxhkd, which does not mind bytes that are not text. Refuses
/// what could be endless, such as a pipe.
fn read_config(file: &Path) -> std::io::Result<String> {
    let found = std::fs::metadata(file)?;
    if !found.is_file() || found.len() > MAX_CONFIG {
        return Err(std::io::Error::other("not a file, or too long"));
    }
    let bytes = std::fs::read(file)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads the hotkeys. Without any there is still one to open a terminal, since
/// nothing else could be started.
fn hotkeys(file: Option<&Path>) -> Hotkeys {
    let mut hotkeys = Vec::new();
    if let Some(file) = file {
        let name = file.display();
        match read_config(file) {
            Ok(text) => {
                let (found, warnings) = zbspwm_hotkeys::parse(&text);
                for warning in warnings {
                    log::warning(format_args!("{name}: {warning}"));
                }
                hotkeys = found;
            }
            Err(error) => log::error(format_args!("cannot read {name}: {error}")),
        }
    }
    if hotkeys.is_empty() {
        log::warning(format_args!(
            "there are no hotkeys, so Alt+Return opens a terminal"
        ));
        let terminal = std::env::var("TERMINAL").ok().filter(|t| !t.is_empty());
        let terminal = terminal.unwrap_or_else(|| ANY_TERMINAL.into());
        hotkeys = zbspwm_hotkeys::parse(&format!("alt + Return\n\t{terminal}\n")).0;
    }
    Hotkeys::new(hotkeys)
}

/// Returns when a new zbspwm should replace this one, and whether the session may be
/// locked.
fn run(files: Files) -> Result<bool, Box<dyn Error>> {
    let variable = |name: &str| std::env::var_os(name);
    let usual = |file: &str| config_home().map(|home| home.join(file));
    let sxhkdrc = files.sxhkdrc.or_else(|| usual("sxhkd/sxhkdrc"));
    // Not bspwm's own, which may start programs for X11.
    let own = usual("zbspwm/bspwmrc").filter(|file| file.exists());
    let mut bspwmrc = files.bspwmrc.or(own);
    let display = variable("WAYLAND_DISPLAY").unwrap_or_default();
    let path = socket::path(variable("XDG_RUNTIME_DIR").as_deref(), Some(&display))?;
    path.parent().map_or(Ok(()), socket::check_private)?;
    let mut saved = Saved::new(path.with_extension("json"), &path.with_file_name(&display))?;
    let earlier = saved.load();
    let maybe_locked = spawn::was_locked().unwrap_or(!matches!(earlier, Earlier::None));
    // As bspwm tells its start script.
    let (run_level, reason) = match (spawn::was_locked(), &earlier) {
        (Some(_), _) => ("3", "again after a restart"),
        (None, Earlier::Saved(_) | Earlier::Damaged) => ("1", "again after a crash"),
        (None, Earlier::None) => ("0", "for a new session"),
    };
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let mut river = River::new(
        queue.handle(),
        path.clone(),
        earlier.state(),
        maybe_locked,
        hotkeys(sxhkdrc.as_deref()),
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
            Status::Running if socket.is_none() => {
                socket = Some(Socket::bind(path.clone())?);
                // Not earlier, since river may refuse a second one.
                log::info(format_args!("version {VERSION} starts {reason}"));
                if let Some(script) = bspwmrc.take()
                    && spawn::start(&script, run_level, &path)
                {
                    // It adds them again. Its commands wait until after this.
                    let _ = river.command(&["rule", "-r", "*:*:*"]);
                }
            }
            Status::Running | Status::Stopping => {}
        }
        if river.is_quitting() {
            saved.delete();
        } else {
            save(&mut river, &mut saved);
        }
        spawn::reap();
        if let Some(socket) = &mut socket {
            if !socket.wants_events() {
                river.stop_watching();
            }
            let events = river.take_events();
            socket.publish(|| river.report(), &events);
        }
        // River may be too busy to take everything at once.
        let unsent = would_block(queue.flush())?;
        let Some(events) = queue.prepare_read() else {
            continue;
        };

        let deadline = socket.as_ref().and_then(Socket::deadline);
        let timeout = deadline.into_iter().chain(river.deadline()).min();
        let timeout = timeout.map(|deadline| {
            let left = deadline.saturating_duration_since(Instant::now());
            Timespec {
                tv_sec: left.as_secs() as i64,
                tv_nsec: left.subsec_nanos().into(),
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
        river.check_time();
        if let Some(socket) = &mut socket {
            socket.serve(|args| river.command(args));
        }
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args
        .next()
        .is_some_and(|arg| arg == "--version" || arg == "-v")
    {
        println!("zbspwm {VERSION}");
        return ExitCode::SUCCESS;
    }
    let files = match arguments() {
        Ok(files) => files,
        // For whoever has just typed them.
        Err(error) => {
            eprintln!("zbspwm: {error}");
            return ExitCode::FAILURE;
        }
    };
    let error = run(files).map_or_else(|error| error, |locked| spawn::restart(locked).into());
    log::error(format_args!("{error}"));
    ExitCode::FAILURE
}
