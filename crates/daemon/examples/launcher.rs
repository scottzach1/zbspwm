//! Connects to river, leaves the connection to a window and ends when its input
//! closes, so that river knows the wrong process for the window.

use std::env;
use std::error::Error;
use std::io::Read;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;

fn main() -> Result<(), Box<dyn Error>> {
    let folder = env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is missing")?;
    let display = env::var_os("WAYLAND_DISPLAY").ok_or("WAYLAND_DISPLAY is missing")?;
    let river = UnixStream::connect(Path::new(&folder).join(display))?;
    Command::new(env::current_exe()?.with_file_name("window"))
        .args(["--app-id", "launched"])
        .env("WAYLAND_SOCKET", "0")
        .stdin(OwnedFd::from(river))
        .spawn()?;
    std::io::stdin().read_to_end(&mut Vec::new())?;
    Ok(())
}
