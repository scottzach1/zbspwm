//! Ending the program of a window that does not close.

use std::os::fd::{AsFd, OwnedFd};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, getpid, pidfd_open, pidfd_send_signal};

/// The program that connected to river, or to XWayland, to open a window. This
/// stays the same process even when its number is used again after it has ended.
pub struct Process(OwnedFd);

impl Process {
    /// Finds the process that river gives for a window. River noted its id when it
    /// connected, so if it has ended since then, this can already be another one.
    /// It is never one of the spared ones or the first process.
    pub fn find(pid: i32, spared: [Pid; 2]) -> Option<Self> {
        let pid = Some(pid).filter(|&pid| pid > 1).and_then(Pid::from_raw)?;
        if spared.contains(&pid) {
            return None;
        }
        pidfd_open(pid, PidfdFlags::empty()).ok().map(Self)
    }

    pub fn has_ended(&self) -> bool {
        let mut fds = [PollFd::new(&self.0, PollFlags::IN)];
        poll(&mut fds, Some(&Timespec::default())).is_ok_and(|ready| ready > 0)
    }

    /// Ends it at once, without a chance to save anything.
    pub fn kill(&self) -> std::io::Result<()> {
        match pidfd_send_signal(&self.0, Signal::KILL) {
            // It has ended in the meantime.
            Ok(()) | Err(Errno::SRCH) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// The processes that `node -k` must never end: this one and river.
pub fn spared(river: impl AsFd) -> Option<[Pid; 2]> {
    let river = rustix::net::sockopt::socket_peercred(river).ok()?.pid;
    Some([getpid(), river])
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::disallowed_methods,
    reason = "a test may panic and wait"
)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::process::{Child, Command};

    use super::*;

    fn start() -> (Child, i32) {
        let child = Command::new("sleep").arg("60").spawn().unwrap();
        let pid = child.id() as i32;
        (child, pid)
    }

    #[test]
    fn ends_only_the_program_of_a_window() {
        let mut children = [start(), start(), start()];
        let pids = children.each_ref().map(|(_, pid)| *pid);
        let spared = [pids[0], pids[1]].map(|pid| Pid::from_raw(pid).unwrap());
        for pid in [i32::MIN, -1, 0, 1, pids[0], pids[1]] {
            assert!(Process::find(pid, spared).is_none(), "{pid}");
        }
        let process = Process::find(pids[2], spared).unwrap();
        assert!(!process.has_ended());
        process.kill().unwrap();
        assert!(!children[2].0.wait().unwrap().success());
        assert!(process.has_ended());
        process.kill().unwrap();
        assert!(Process::find(pids[2], spared).is_none());
        for (child, _) in &mut children[..2] {
            assert!(child.try_wait().unwrap().is_none());
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }

    #[test]
    fn spares_this_process_and_the_other_end() {
        // Both ends belong to this process, which is the compositor here.
        let (river, _other) = UnixStream::pair().unwrap();
        assert_eq!(spared(&river), Some([getpid(); 2]));
    }
}
