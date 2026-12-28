# Scope

What zbspwm does, and what it leaves to other programs. [differences.md](differences.md)
tells where it is not like bspwm.

## Principles

1. **bspwm is the reference.** Where behaviour is in doubt, zbspwm copies bspwm 0.9.12
   and is checked against the real program. It does not have to do everything that
   bspwm does.
2. **Use what exists.** If river or a small standard tool does a job, zbspwm does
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
| Hotkeys | `sxhkdrc`, with `{a,b}` and `{1-9}` sequences, chains such as `a ; b`, and `@` key release. `zbspc wm -r` reads it again |
| Desktops | Named by `zbspc monitor -d`, selected by position (`^1`), `next`, `prev`, `last` and `.local`, to focus or send windows to |
| Window states | Tiled, pseudo-tiled, floating, fullscreen, monocle |
| Flags | Hidden, sticky, locked, private, marked |
| Rules | Match by app id or title, using the `zbspc rule` syntax |
| Scratchpad | Show and hide a named window |
| Mouse | Focus follows pointer, move and resize |
| Bars, launchers | Let them appear, reserve their space, and report desktops with `zbspc subscribe report` |
| Preselection | Direction, ratio, cancel, visual feedback, and sending `newest.marked` to `newest.!automatic` |
| Monitors | More than one, and plugging in and out |
| Scripting | The other `zbspc subscribe` events, fuller `zbspc query` |

## Out of scope

| Not doing | Instead |
|---|---|
| Rendering, GPU, input devices, XWayland | river |
| Bar, launcher, notifications | Waybar, rofi, mako |
| Lock screen, idle, wallpaper | hyprlock, hypridle, hyprpaper, or similar |
| Screenshots, clipboard, monitor modes | [znip](https://github.com/scottzach1/znip) or grim and slurp, wl-clipboard, kanshi |
| Blur, shadows, fading | Not planned. river controls rendering |
| X11 support | bspwm |
| Packages other than the one for Arch Linux | Build it from source, as [CONTRIBUTING.md](../CONTRIBUTING.md#building-and-testing) says |
| Compositors other than river | Not planned, but the core does not depend on river |
| A new config language or settings window | Shell scripts and `sxhkdrc`, as in bspwm |
| Being a system-wide hotkey daemon | swhkd |
| `external_rules_command` | `zbspc subscribe node_add` in a script that then moves the window |
