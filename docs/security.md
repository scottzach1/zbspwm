# Security

zbspwm runs as the logged-in user and decides what hotkeys do and where windows go.
River handles rendering, input devices and the lock screen.

## What we defend against

| Threat | Response | Issue |
|---|---|---|
| Someone at a locked screen using hotkeys | Turn off every key and pointer binding while locked, except the keys for brightness, volume and media | [#24](https://github.com/scottzach1/zbspwm/issues/24) |
| Another user controlling zbspwm | Socket and saved state live in `$XDG_RUNTIME_DIR`, with access for the owner only. zbspwm does not start if the mode of that directory gives others access. It does not look at access control lists | [#3](https://github.com/scottzach1/zbspwm/issues/3), [#4](https://github.com/scottzach1/zbspwm/issues/4), [#26](https://github.com/scottzach1/zbspwm/issues/26) |
| A sandboxed app controlling zbspwm | The sandbox must not let it reach the socket. Flatpak does not by default. A bubblewrap or firejail profile that shares all of `$XDG_RUNTIME_DIR` does | |
| A program that opens endless windows | At most 500. zbspwm hides any more and asks them to close. One that ignores this only gets another chance when zbspwm restarts | [#26](https://github.com/scottzach1/zbspwm/issues/26) |
| A window title or app id that contains shell code | Never build shell code from them. Pass them as arguments or environment variables, and escape them in output. A program chooses both itself, so it can also choose which of your rules match it | [#10](https://github.com/scottzach1/zbspwm/issues/10), [#13](https://github.com/scottzach1/zbspwm/issues/13) |
| `bspc node -k` hitting the wrong process, as river only gives an unreliable process id | Refuse ids below 2, zbspwm's and river's. Hold on to the process from when zbspwm first sees the window, so that a new one with the same id is safe. One gap remains: river notes the id when a program connects. If that program ends but leaves its window to another, a new process can get the id before the window opens or before a restart of zbspwm. It would have to belong to the same user, as zbspwm cannot kill others | [#28](https://github.com/scottzach1/zbspwm/issues/28) |
| Files written outside the runtime directory | Accept `$WAYLAND_DISPLAY` only as a plain file name, and never fall back to `/tmp` when `$XDG_RUNTIME_DIR` is missing | [#3](https://github.com/scottzach1/zbspwm/issues/3), [#4](https://github.com/scottzach1/zbspwm/issues/4) |
| Oversized, slow or damaged input | Limit message size, time out slow clients, and go on without the layout if the state file is damaged. Hotkeys then stay off as after a crash | [#3](https://github.com/scottzach1/zbspwm/issues/3), [#4](https://github.com/scottzach1/zbspwm/issues/4), [#25](https://github.com/scottzach1/zbspwm/issues/25) |
| Memory errors | No `unsafe` in `core`. Elsewhere it needs an `allow` with a reason and a safety comment | |
| Vulnerable or malicious dependencies | Few of them, locked, from crates.io only, and checked against published advisories | |

No socket command may choose a program to start. Only hotkeys and the startup
script do. `bspc wm -r` and `bspc wm -l FILE` start zbspwm again, which runs the
startup script. FILE is read like a saved layout, with the same limits and checks.

**While locked:** river 0.5.2 reports that the session is locked, but keeps a window
manager's key and pointer bindings active. It leaves that to zbspwm, which must:

- start with every binding off, and turn them on only in a manage sequence that
  has not reported a lock
- hear of a lock from before it started. River marks a lock as reported even when
  no window manager is connected, but starts over when one stops. So zbspwm first
  connects one that does only that
- not rely on that alone after a restart or crash, as river does not promise it.
  Bindings then stay off until river reports an unlock or a window is clicked,
  which cannot happen on the lock screen. After `bspc wm -r` they stay on if the
  old zbspwm knew that the session was unlocked. A lock in the few milliseconds
  between the two would be missed. After a crash without any window, there is
  nothing to click until some program opens one
- turn them off when the session locks
- cancel a half-finished chord, or river swallows the next key typed into the
  lock screen

The keys for brightness, volume and media are the exception, if they are hotkeys
on their own, without a modifier or a chain. Their commands come from `sxhkdrc`,
so keep them to things that anyone may do at your screen.

River reports the lock once the lock screen is visible, or shortly after 200 ms.
Until then hotkeys still work.

## What we do not defend against

- **Malware running as the same user.** It can already edit `sxhkdrc`. It can also
  keep the socket busy, so that `bspc` waits.
- **River, XWayland and the locker.** zbspwm trusts them. `bspc node -k` spares
  river, but would kill a locker or XWayland that opened an ordinary window.
- **Screen capture and fake input by ordinary programs.** River refuses these
  only to clients in a Wayland security context, which sandboxes set up.
- **X11 programs spying on each other** through XWayland.

## Checks

`dev/check.sh` runs all of these but the last, locally and on every pull
request. The pull request workflow also runs weekly, to catch new advisories.

| Check | Tool | What it does not see |
|---|---|---|
| Rust static analysis | Clippy, with stricter lints in `Cargo.toml` and banned functions in `clippy.toml` | Overflow in arithmetic, which panics in a debug build and wraps in a release |
| Our own rules | ast-grep, in `dev/rules` | What text reaches the shell. The rules only see where it is called |
| The lock screen, restarts and crashes | `dev/headless.sh`, with river | Real lockers, several seats and real hardware |
| Dependency advisories, licences and sources | cargo-deny | A malicious release that nobody has reported. Build scripts run unconfined |
| Secrets anywhere in the history | gitleaks, also before each commit | Secrets without a known form |
| Secrets that still work | TruffleHog | The same |
| Workflow mistakes and vulnerabilities | actionlint, zizmor | What the actions do |
| Shell scripts | ShellCheck | |
| Damaged commands, `sxhkdrc` and saved state | cargo-fuzz, weekly or with `dev/fuzz.sh` | The socket itself, and events from river |

`dev/tools.sh` downloads the tools at fixed versions, and verifies the programs
every time. The rules catch honest mistakes, not deliberate evasion. TruffleHog
asks the provider whether a suspected secret works, so it contacts that provider
when it finds one.

Not used: CodeQL, which needs a paid plan for private repositories. Reconsider it
if zbspwm becomes public. The whole project had a security review in
[#26](https://github.com/scottzach1/zbspwm/issues/26). Its findings are fixed or noted above.
