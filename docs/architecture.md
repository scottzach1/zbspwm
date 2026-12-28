# Architecture

How zbspwm is built, and why.

## Shape

```
 zbspc ---socket----+                 +-- tree, focus history, desktops
 sxhkdrc bindings --+-> daemon -> core+-- selectors, rules
 river events ------+     ^        |  +-- layout
                          |        v
                          +--- placements ---> river ---> screen
```

river draws windows and delivers input. zbspwm is a separate process that decides
where windows go. If zbspwm dies, river and every application keep running.

## Crates

| Crate | Contains | Must not contain |
|---|---|---|
| `core` | Tree, layout, history, command parsing, state | Wayland, sockets, processes, time |
| `hotkeys` | Reading `sxhkdrc`, and which command a key or chain runs | The same as `core` |
| `daemon` | Event loop, river adapter, control socket, starting programs | Layout or focus policy |
| `client` | The `zbspc` command, compatible with `bspc` | Any logic beyond sending arguments |

In `core`, `State` in `state.rs` is what everything works on. The files next to it
add to it by topic, such as `focus.rs`, `relocate.rs` and `query.rs`. In the daemon,
`river.rs` and the files in `river/` talk to river, and `paint.rs` draws the colours
of preselections and tabs.

## Rules

1. **One way in.** Every `zbspc` command becomes a `Command`, handled by
   `State::apply`. Hotkeys start a shell command, as in sxhkd, and any `zbspc` in
   it comes back through the socket. River events call `State` methods directly.
2. **Two ways out.** Lasting state, such as position, size, focus and
   visibility, is a snapshot that the daemon compares with what river already
   has. One-off actions, such as closing a window, are an `Effect` that the
   daemon queues until river allows it.
3. **Never block.** River waits for zbspwm during a manage sequence and may hold
   back input. Shell commands, saving state and slow `zbspc` clients must not
   stop the event loop.
4. **Proposed and actual size differ.** An application may ignore the size it is
   given. zbspwm proposes, river reports, and zbspwm clips or positions the result.

## Talking to river

River drives two kinds of sequence:

- **Manage:** river reports changes. zbspwm sets sizes, focus and key bindings, and
  sends queued effects.
- **Render:** river reports actual sizes. zbspwm sets positions, borders and order.

One or more render sequences follow each manage sequence, and a window that
resizes itself causes more. They do not strictly alternate. Changing state
outside the right sequence is a protocol error that disconnects zbspwm.

A `zbspc` command can arrive at any time. zbspwm updates `core`, replies at once, and
asks for a new manage sequence with `manage_dirty`. Until that starts, windows
still have their old sizes, so **render sequences use the snapshot taken at the
last manage sequence**, never the newer state in `core`.

## Protocols

`protocol/` holds the files from river 0.5.2, the release zbspwm is built against.

| Protocol | For |
|---|---|
| `river-window-management-v1` | Windows, outputs, focus |
| `river-xkb-bindings-v1` | Hotkeys from `sxhkdrc` |
| `river-layer-shell-v1` | Bars, launchers, notifications and wallpaper. River closes their surfaces unless zbspwm binds this |

River's development branch also has `river-workspace-v1`, which would publish
desktops to any bar as `ext-workspace-v1`. No release includes it as of 0.5.2, so
until one does, a bar reads `zbspc subscribe report` through a small script.

## Surviving a restart

zbspwm saves its state as JSON in `$XDG_RUNTIME_DIR`, in a file named after
`$WAYLAND_DISPLAY`. It writes a temporary file and renames it, so a crash cannot
leave half a file. Changes close together are saved once, and those of a drag or
an animation at its end. A clean quit deletes the file.

On start zbspwm loads the file and matches windows by river's window identifier.
Windows that have gone are removed, and new ones are inserted normally. River
shows every window to a new window manager, so the first sequence must hide those
that should not be visible, and set the focus again.

River accepts one window manager at a time. To restart, zbspwm sends `stop`, waits
for `finished`, and only then replaces itself. A zbspwm that river refuses exits
without touching the socket or the saved state.

River guarantees that identifiers are unique and never reused. They also stay the
same for a new zbspwm process in river 0.5.2, which `dev/headless.sh` checks for a
restart and a crash. The file also names the river that it belongs to, by the inode
and time of its socket, and zbspwm ignores a file from an earlier one.

River 0.5.2 does not tell a new zbspwm that the session is locked if it locked
earlier. [Security](security.md#what-we-defend-against) describes what zbspwm does instead.

## Socket

The wire format is bspwm's, so bspwm's `bspc` works when `BSPWM_SOCKET` names
the socket. The path contains `$WAYLAND_DISPLAY`, so a nested zbspwm cannot control
a running bspwm or another zbspwm. zbspwm opens it only after river accepts it.

The package has a link named `bspc` to `zbspc` in `/usr/lib/zbspwm/bin`. zbspwm finds it
from its own path, and puts that directory first in the `PATH` of what it starts. So
scripts for bspwm work, and the package of bspwm keeps `/usr/bin/bspc`.

## Testing

| Level | What | When |
|---|---|---|
| Recorded | Replay sequences captured from real bspwm against `core` | Every change |
| Random | Random commands, and damaged input from `dev/fuzz.sh`, must leave the state whole | Every change, and weekly |
| Headless | Real river and real windows, with no display | Every change |
| Nested | river in a window on the current desktop | During development |
| Real session | NVIDIA, monitor sleep, XWayland apps | Before a release |

## Risks

| Risk | Response |
|---|---|
| Identifiers change on restart in a later river | `dev/headless.sh` fails, and matching can fall back to app id and title |
| river lacks something bspwm needs | `core` is independent, so only the adapter would be replaced |
| Trouble with NVIDIA | It works on one machine with an NVIDIA card, in daily use |
| XWayland popups and focus (JetBrains) | JetBrains IDEs are in daily use |
