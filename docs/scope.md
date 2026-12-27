# Scope

**Status:** agreed. The decisions behind it are at the end.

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

| Area | What | Milestone |
|---|---|---|
| Tiling | Automatic insertion, layout, focus and swap by direction | M1 |
| Control | `bspc`-compatible commands over a socket | M1, then grows |
| Restart | Layout survives a restart or crash of zbspwm | M1 |
| Tree operations | Rotate, circulate, balance, swap with biggest, resize, move, `--follow` | M2 |
| Selectors | `@/`, `@parent`, `biggest`, `last`, `older`, `newer` | M2 |
| Focus history | Last, older and newer window, and pausing with `wm -h` | M2 |
| Settings | Those in `bspwmrc`, per-desktop `window_gap`, and reading values back | M2, M3 |
| Hotkeys | One fixed binding in M1 to prove the path. Then `sxhkdrc`, with `{a,b}` and `{1-9}` sequences, chains such as `a ; b`, and `@` key release. `bspc wm -r` reads it again | M1, M3 |
| Desktops | Named by `bspc monitor -d`, selected by position (`^1`), `next`, `prev`, `last` and `.local`, to focus or send to | M3 |
| Window states | Tiled, pseudo-tiled, floating, fullscreen, monocle | M3 |
| Flags | Hidden, sticky, locked, private in M3. Marked in M4 | M3, M4 |
| Rules | Match by app id or title, using the `bspc rule` syntax | M3 |
| Scratchpad | Show and hide a named window, replacing the `xdotool` script | M3 |
| Mouse | Focus follows pointer, move and resize | M3 |
| Bars, launchers | Let them appear, reserve their space, and report desktops with `bspc subscribe report` | M3 |
| Preselection | Direction, ratio, cancel, visual feedback, and sending `newest.marked` to `newest.!automatic` | M4 |
| Monitors | More than one, and plugging in and out | M4 |
| Scripting | The other `bspc subscribe` events, fuller `bspc query` | M4 |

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

## Known differences from bspwm

- Node ids are zbspwm's own numbers, not X window ids. `xdotool` and `xprop`
  cannot see Wayland windows.
- River has no request to kill a client, so `bspc node -k` kills the process that
  connected to river, or to XWayland, to open the window. Its other windows go
  too, as in bspwm. That can be a launcher or a proxy, such as for `ssh -X`,
  instead of the program itself. If it has already ended, the command fails.
- Windows have an app id and a title, but no separate class and instance. Both
  match the app id, so rules that rely on the instance, such as `win0` for
  JetBrains, need rewriting.
- Rules know `node`, `desktop`, `state`, `layer`, `split_dir`, `split_ratio`,
  `rectangle`, `center`, `follow`, `focus`, `border`, `monitor` and the flags. As in bspwm,
  anything else has no effect, which here includes `manage` and
  `honor_size_hints`.
- `bspc scratchpad NAME` is not in bspwm. It brings the windows with that name to
  the desktop on screen and focuses the top one, or hides them if one is there
  already. They leave their own desktops, so use a name of their own, as in
  `foot --app-id dropdown`. The name can also be `class:instance:title`, as for
  `bspc rule -a`. There are two ways to open one:
  - in `bspwmrc`, after `bspc rule -a dropdown state=floating sticky=on hidden=on`,
    so that it waits out of sight
  - on first use, with `bspc scratchpad dropdown || foot --app-id dropdown` as the
    hotkey, and a rule without `hidden=on`
- Windows can share a place as tabs, which is not in bspwm either. Only one is on
  screen, below a strip with a part for each tab and no titles. It is a tree like
  any other below a split with the flag `tabbed`, and counts as one window for
  balancing, resizing, preselections and new windows, which open beside it.
  - `bspc node --tab west` makes the focused window a tab of the one in the west,
    or adds it to the tabs there
  - `bspc node --untab` takes it out again, and puts it beside them
  - `bspc node -f next.same_tabs.window` goes to the next tab. The strip does not
    react to the mouse
  - `bspc node @parent -g tabbed=on` makes tabs of everything below a split, and
    `bspc node -g tabbed=off` on any of them ends that. Tabs cannot be inside others
  - `bspc config tab_height 6` is the height of the strip, up to 255, where 0 is
    none. The tab on screen has the colour of a focused border, or that of an
    active one while the focus is elsewhere
- `bspc node --emphasis 2` balances the desktop as `bspc node @/ --balance` does,
  but the window counts for two. It is not in bspwm. Nothing remembers that, so the
  next balance is an even one again, unless it says something else.
  - What it shares is the area. In a row of windows that is the width, but one
    above another also makes both of them wider
  - It can be from 0.1 to 10
  - On a split it is for everything below. Tabs count as one, whichever has the
    focus
- `bspc config animation_duration 150` is not in bspwm. Windows then take that many
  milliseconds to get to a new place, up to 1000. The default is 0, for at once.
  - A new tiled window opens from the side of its place away from its brother
  - River cannot stretch what a window draws, so it is cut off on the way. One that
    gets smaller only draws less once it is there
  - What stays with the mouse, fullscreen, tabs, and going to another desktop do not
    wait. Tiled windows that the mouse swaps do
  - The focus follows the pointer only onto a window that has arrived
  - `query` and events have the new place from the start
- `bspc config lone_window_max_width 2000` is not in bspwm. The only tiled window
  on a desktop then gets no wider than that, with its borders, and stays in the
  middle. It takes its usual place once another one opens, and has the whole
  width in monocle and fullscreen. The layout ignores the limit, so
  `query -T` has the whole width as the `rectangle`, while a `node_geometry` event
  has what is on screen. The default is 0, for no limit.
- `bspc query --placements` is not in bspwm. It lists the windows on screen as JSON,
  from the bottom to the top, so that a program can find the one at a position. Each has
  `id`, `identifier`, `className`, `borderWidth`, and `rectangle` for its content, which
  the border goes around. Positions count from the same corner as in `query -T`.
  - Hidden windows, tabs behind others and windows that have not chosen their size are
    left out, and so are bars and menus, which are not windows. What a fullscreen window
    covers is in the list, below it
  - A window that only takes sizes such as whole lines can be some pixels smaller than
    its `rectangle`
- Rules survive a restart of zbspwm, unless there is a `bspwmrc` to add them
  again. There can be 500, with 500 bytes each, and a longer one is an
  error. bspwm cuts it.
- The start script is `~/.config/zbspwm/bspwmrc`. It gets `0` at first, `3` after
  `bspc wm -r` and `1` after a crash, as from bspwm.
- `bspc rule -r foot` removes the rule that `bspc rule -a foot …` added. bspwm
  needs `foot:*:*`.
- A window that would float but opens fullscreen stays fullscreen. bspwm lets it
  float at once.
- With `focus=off`, a window that is alone on its desktop still gets the
  keyboard. In bspwm nothing has it.
- zbspwm reads `sxhkdrc` itself, so sxhkd does not run. Commands use the same
  shell, `$SXHKD_SHELL` or `$SHELL`. `pkill -USR1 sxhkd` has no effect: use
  `bspc wm -r`, which keeps the layout.
- In a chain of hotkeys, a key that does not belong to it ends the chain and
  does not reach the window.
- `~key`, which also passes the key to the window, only runs the command. A
  leading `;`, which makes sxhkd wait for the command, is ignored. The modifiers
  `any`, `lock` and `mod2` do not work.
- `button1` to `button3`, `button8` and `button9` work in hotkeys, but the wheel
  does not, as river does not offer it. The first three need a modifier, or no
  window would get a click, except later in a chain. A hotkey goes before a `pointer_action` on the same
  button.
- A symbol such as `exclam` does not also name the shift that types it: write
  `super + exclam`, not `super + shift + exclam`. `super + shift + 1` works.
- With several keyboard layouts, hotkeys use the first one, whichever is active.
- `@key` runs when the key goes up, even if its modifiers went up before.
- A held hotkey repeats 40 times a second after 0.4 seconds, whatever the
  keyboard is set to. The end of a chain only repeats if it was made with `:`.
- Environment settings for X11, such as `wmname`, have no equivalent.
- A window that starts to float picks its size, and appears in the center. X11
  windows have a size and place from the start, Wayland windows do not. Until
  it has picked, `node -v` and `node -z` fail.
- `node -v` on a fullscreen window counts once it floats again. bspwm also moves
  it on screen until the next layout.
- After `node -t` in the same command, `-z` and directions such as `-f east` use
  the new size of the window. bspwm uses the old one.
- `node -C` leaves hidden windows where they are. bspwm moves the first one.
- Swapping a hidden window onto a desktop never gives it the focus there.
- A sticky window stays on screen when desktops are removed or change places.
  bspwm loses it with its desktop.
- Nothing in a command runs unless all of it can be understood. bspwm runs the
  words before a mistake.
- Only splits have a ratio and a direction. bspwm also keeps both for windows,
  where nothing uses them.
- Monitors are called what river calls them, such as `HDMI-A-1`, and they come
  and go with river's outputs. Their place and size are not zbspwm's choice, so
  `bspc monitor -r` and `-g` do not exist, nor do settings such as
  `remove_unplugged_monitors`. kanshi or `wlr-randr` arranges monitors.
- The desktops of a monitor that is unplugged wait on another one, and go home
  when it returns, although a name given with `monitor -n` is lost. By default,
  bspwm leaves them out of sight on the monitor that is gone. Without any
  monitor, everything stays as it is.
- While they wait, `monitor -d` renames and removes only the other desktops of
  the monitor that they are on, unless there are no others.
- Monitors are in the order of their places, from the top and then the left.
  `monitor -s` changes that until one is plugged in or out, or moves. bspwm goes
  by the order from the X server, and adds new ones at the end. No monitor is the
  primary one. The first one takes that role.
- The pointer does not focus an empty monitor, because river only tells when it
  enters a window. Use a hotkey, such as for `bspc monitor -f next`.
- Swapping desktops between monitors never changes which place is on screen. In
  bspwm, an unfocused monitor can end up with another desktop than before.
- `query -m last` and the like pick a monitor. bspwm then only
  looks at one of its desktops.
- `pointed` is unknown, for monitors, desktops and windows, as river does not
  always tell where the pointer is.
- A report is sent when it differs from the
  last one, and a reader that is slow skips to the newest.
- Other events tell how a command has changed things, once each and with what is
  new first. bspwm repeats some, such as `node_focus`, and tells of steps in
  between. A subscriber that leaves 1 MB unread is disconnected, and its last line
  can be cut short, without a line break. The flag `urgent` never comes. A floating
  window only has a `node_geometry` once it has chosen its size, and gets one for
  each step of a drag, not only the last. `node -C` tells of each swap, which bspwm
  does not, and a window that takes the place of a receptacle comes with a
  `node_remove` for that.
- Instead of `--fifo`, run `bspc subscribe >FILE`.
- `bspc wm -d` prints the state that zbspwm saves, which differs from that of bspwm.
  `bspc wm -l FILE` restarts with it, so the start script runs too. FILE has to be an
  absolute path. Windows are found again until river ends, and the place of one that
  is gone goes to the others.
- `bspc wm -a`, `-O` and `-o` do not exist, since monitors and
  windows come from river.
- Receptacles cannot be hidden or among tabs. There can be 500 of them and windows
  together.
- Tabs are in the normal layer until they leave the others.
- A fullscreen window with others above it, because of their layers, is below bars
  too. River only puts one above a bar if it hides all other windows.
- With `focus_follows_pointer`, the focus moves as soon as the pointer enters a
  window. bspwm waits for 10 pixels of movement. A window that comes to a resting
  pointer does not get the focus in either, but in bspwm it does as soon as the
  pointer moves. River only tells when the pointer enters. A window that gets the
  focus this way also takes the keyboard from a bar or launcher that shares it.
- Resizing a floating window respects its smallest and largest size, but not the
  steps or aspect ratio that X11 programs can ask for, which river does not tell.
- A click on the colour of a preselection reaches the window below it. In bspwm the
  colour is a window of its own, which only takes the focus to that node.
- `click_to_focus` is `any` or `none`. `button1` and the like mean `any`, as river
  does not tell which button it was.
  The window always sees the click: `swallow_first_click` does not exist, and
  neither do `pointer_motion_interval` and `pointer_follows_focus`.
- Bars reserve space by themselves. `top_padding` and the like are added to that,
  and `padding` in `query -T` has both for the monitor.
- `bspc config -n` changes the borders of windows that exist. If it finds no
  window, it fails, where bspwm can take a path for the whole desktop.
- After `node -g sticky` has brought a window from another desktop, the rest of
  the command follows it. bspwm still looks for it where it was.
- A bar that shares the keyboard loses it to the focused window when zbspwm
  restarts, because river does not tell the new one about it.
- `bspc subscribe` ends when zbspwm restarts, so a bar has to run it again.
  bspwm keeps the connection.
- `query -N -d last` lists every node of that desktop. bspwm lists only the one
  that had the focus there.
- Losing one place from the focus history never loses others. A mistake in bspwm
  can make it forget most of them, and `last` then finds nothing.
- `bspc monitor -o` succeeds when it gets more names than there are desktops.
- Tree commands fail on an empty desktop. bspwm calls them a success.
- Only what can be seen has the focus. A split loses it with its last visible
  window, and a desktop where all windows are hidden has none.
- When a focused split disappears because a window below it closes or moves,
  another node gets the focus. bspwm then has none.
- Desktop ids are small numbers too, so a plain number is a name first.
- Minimum sizes are always up to date, and the layout settles at once. In bspwm,
  a closed window can leave an old minimum behind, and tiny windows can still
  move by a pixel later.

## Decisions

Agreed on 2026-12-26 in #22.

1. **Compatibility:** what the current config uses comes first. Other bspwm
   features follow when they are needed. Complete parity is not a goal.
2. **Audience:** personal. Packaging and support for other setups are out of
   scope for now.
3. **Scratchpad:** part of M3, because the current `super + u` binding relies on
   `xdotool`, which cannot see Wayland windows.
