# Scope

All of what is in scope is built. The decisions behind it are at the end, and
[differences.md](differences.md) tells where zbspwm is not like bspwm.

## Goal

A window manager that feels like bspwm on Wayland, built first for one user's
daily setup. Success means logging into zbspwm instead of bspwm for a normal work
week, without missing anything.

## Principles

1. **bspwm is the reference.** Where behaviour is in doubt, copy bspwm 0.9.12
   and check it against the real program.
2. **The current config decides what comes first.** A bspwm feature that the
   existing `bspwmrc` and `sxhkdrc` do not use waits until it is needed.
3. **Use what exists.** If river or a small standard tool does a job, zbspwm does
   not.

## In scope

| Area | What |
|---|---|
| Tiling | Automatic insertion, layout, focus and swap by direction |
| Control | `bspc`-compatible commands over a socket |
| Restart | Layout survives a restart or crash of zbspwm |
| Tree operations | Rotate, circulate, balance, swap with biggest, resize, move, `--follow` |
| Selectors | `@/`, `@parent`, `biggest`, `last`, `older`, `newer` |
| Focus history | Last, older and newer window, and pausing with `wm -h` |
| Settings | Those in `bspwmrc`, per-desktop `window_gap`, and reading values back |
| Hotkeys | `sxhkdrc`, with `{a,b}` and `{1-9}` sequences, chains such as `a ; b`, and `@` key release. `bspc wm -r` reads it again |
| Desktops | Named by `bspc monitor -d`, selected by position (`^1`), `next`, `prev`, `last` and `.local`, to focus or send to |
| Window states | Tiled, pseudo-tiled, floating, fullscreen, monocle |
| Flags | Hidden, sticky, locked, private, marked |
| Rules | Match by app id or title, using the `bspc rule` syntax |
| Scratchpad | Show and hide a named window, replacing the `xdotool` script |
| Mouse | Focus follows pointer, move and resize |
| Bars, launchers | Let them appear, reserve their space, and report desktops with `bspc subscribe report` |
| Preselection | Direction, ratio, cancel, visual feedback, and sending `newest.marked` to `newest.!automatic` |
| Monitors | More than one, and plugging in and out |
| Scripting | The other `bspc subscribe` events, fuller `bspc query` |

## Out of scope

| Not doing | Instead |
|---|---|
| Rendering, GPU, input devices, XWayland | river |
| Bar, launcher, notifications | Waybar, rofi, mako |
| Lock screen, idle, wallpaper | hyprlock, hypridle, hyprpaper, or similar |
| Screenshots, clipboard, monitor modes | grim and slurp, wl-clipboard, kanshi |
| Blur, shadows, fading | Not planned. river controls rendering |
| X11 support | bspwm |
| Packaging, and support for other setups | Not for now |
| Compositors other than river | Not planned, but the core does not depend on river |
| A new config language or settings window | Shell scripts and `sxhkdrc`, as in bspwm |
| Being a system-wide hotkey daemon | swhkd |
| `external_rules_command` | `bspc subscribe node_add` in a script that then moves the window |

## Decisions

Agreed on 2026-12-26 in [#22](https://github.com/scottzach1/zbspwm/issues/22).

1. **Compatibility:** what the current config uses comes first. Other bspwm
   features follow when they are needed. Complete parity is not a goal.
2. **Audience:** personal. Packaging and support for other setups are out of
   scope for now.
3. **Scratchpad:** built in, because the script for it relied on `xdotool`, which
   cannot see Wayland windows.
