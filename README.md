<h1 align="center">
  <img src="docs/media/banner.webp" alt="zbspwm: Rewrite of the bspwm window manager for Wayland">
</h1>

<p align="center">
  <a href="https://github.com/scottzach1/zbspwm/actions/workflows/checks.yml"><img src="https://github.com/scottzach1/zbspwm/actions/workflows/checks.yml/badge.svg?branch=main" alt="Checks"></a>
  <a href="https://github.com/scottzach1/zbspwm/actions/workflows/tests.yml"><img src="https://github.com/scottzach1/zbspwm/actions/workflows/tests.yml/badge.svg?branch=main" alt="Tests"></a>
  <a href="https://github.com/scottzach1/zbspwm/releases"><img src="https://img.shields.io/github/v/release/scottzach1/zbspwm" alt="Latest version"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/scottzach1/zbspwm" alt="Licence"></a>
  <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/rust-stable-orange" alt="Rust, stable"></a>
</p>

zbspwm is a tiling window manager for Wayland, written in Rust. It works like
[bspwm](https://github.com/baskerville/bspwm): windows are the leaves of a binary tree,
and you control everything with `zbspc` commands and an `sxhkdrc`. It is for people who
use bspwm on X11 and want the same thing on Wayland.

It needs the [river](https://codeberg.org/river/river) compositor, 0.5.2 or later. Since
version 0.4, river draws the windows and handles input, and leaves it to a separate
program to decide where windows go. zbspwm is that program.

<p align="center">
  <img src="docs/media/demo.webp" width="720" alt="Terminals open and share the screen. The focus moves, two windows swap places, and the whole layout is rotated twice. A preselected area is coloured and the next terminal opens in it. One window grows and shrinks again, a small floating one comes and goes, one window fills the screen, and an empty desktop is shown for a moment. Then all windows close.">
</p>

*Recorded in a container. The bar at the top is Waybar, and shows the hotkey that was
pressed. Animations are turned on for the recording.*

## What it does

- **Works like bspwm.** `zbspc` does what `bspc` does: nearly all commands, settings and
  events work.
- **Runs your old scripts, next to bspwm.** Whatever zbspwm starts can still call `bspc`.
  You can keep bspwm installed, and choose one of them when you log in.
- **Reads `sxhkdrc` itself**, including chains and `{a,b}` sequences. sxhkd does not run.
- **Tested against bspwm and sxhkd.** The tests replay sessions recorded from the real
  programs, and the results have to match.
- **Keeps your layout.** If zbspwm restarts or crashes, your programs keep running. Once
  it runs again, the windows go back to where they were.
- **Turns hotkeys off on the lock screen**, except plain brightness, volume and media keys.
- **Adds a few things** that bspwm does not have: tabs, animations (off by default), a
  scratchpad command, balancing that gives one window more room, and a maximum width for
  a window that is alone on its desktop.

### How the tree works

A new window takes half of the focused one. When a window closes, the other half of its
split gets the room. The tree on the right is how zbspwm keeps track.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gifs/split-dark.gif">
  <img src="docs/gifs/split-light.gif" width="720" alt="Four windows open one after another. Each splits the focused window in half, and the tree of splits grows with them. Then they close, and their neighbours take the room.">
</picture>

`zbspc node --emphasis 2` shares the desktop evenly, except that one window counts for
two. The next `--balance` makes them all equal again.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gifs/emphasis-dark.gif">
  <img src="docs/gifs/emphasis-light.gif" width="720" alt="Three windows in a row, each with a third of the screen. The middle one goes to a half and the others to a quarter each, and then all are equal again.">
</picture>

You can also choose where the next window goes, rotate the tree, or put windows in one
place as tabs.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gifs/more-dark.gif">
  <img src="docs/gifs/more-light.gif" width="720" alt="A preselection keeps the left half of a window for the next one, which then opens there. The tree is rotated by 90 degrees, the new window becomes a tab of another, closes, and the tree is rotated back.">
</picture>

## Status and known limits

zbspwm is new. Its author uses it every day, on one machine with an NVIDIA card and one
very wide monitor. Expect bugs on other setups.

- **More than one monitor** is only tested in headless river, not on real hardware.
- **Some of bspwm is missing**, mostly what only makes sense on X11, or what river
  cannot do.
  [docs/bspwm-support.md](docs/bspwm-support.md) lists every feature.
- **Old rules may need changes.** Wayland windows have one app id, not a class and an
  instance, and `xdotool` and `xprop` cannot see them.
- **It is only a window manager.** You need other programs for a bar, a launcher,
  notifications, the wallpaper and the lock screen.
- Much of the code was written by AI.

## Requirements

- Arch Linux on x86_64, for the package. Other distributions are not tested
- [river](https://codeberg.org/river/river) 0.5.2 or later, which comes with the package
- A terminal and a font. The examples below use foot
  (`sudo pacman -S --needed foot ttf-dejavu`)

## Installing

```sh
curl -fLO https://github.com/scottzach1/zbspwm/releases/latest/download/zbspwm-x86_64.pkg.tar.zst
sudo pacman -U zbspwm-x86_64.pkg.tar.zst
```

> [!NOTE]
> bspwm can stay installed. You can also [try zbspwm in a window](#trying-it-first) first.

If you installed zbspwm by hand before, remove `zbspwm`, `zbspc` and `bspc` from
`~/.local/bin`, which can come first in `PATH`. Then run `zbspc wm -r`.

If pacman cannot find or download river, update your system first with
`sudo pacman -Syu`.

### Setting it up

1. Have river start zbspwm. Put this in `~/.config/river/init`:

```sh
#!/bin/sh
# Start a bar or wallpaper here, each with & at the end.
# Starts zbspwm again if it crashes, until river ends.
while kill -0 "$PPID" 2>/dev/null; do
	zbspwm
	sleep 1
done
```

2. Put your settings in `~/.config/zbspwm/bspwmrc`. zbspwm does not read
   `~/.config/bspwm/bspwmrc`, because that one probably starts programs for X11. Copy the
   `bspc` lines you want to keep, or start with these:

```sh
#!/bin/sh
zbspc monitor -d 1 2 3 4 5
zbspc config border_width 2
zbspc config window_gap 12
zbspc config focus_follows_pointer true
```

3. Make both files executable:

```sh
chmod +x ~/.config/river/init ~/.config/zbspwm/bspwmrc
```

4. If you have no `~/.config/sxhkd/sxhkdrc` yet, here is a small one. Replace `foot` with
   your terminal:

```
super + Return
	foot
super + w
	zbspc node -c
super + {_,shift + }{h,j,k,l}
	zbspc node -{f,s} {west,south,north,east}
super + {_,shift + }{1-5}
	zbspc {desktop -f,node -d} {1-5}
super + alt + r
	zbspc wm -r
super + alt + q
	zbspc quit
```

> [!TIP]
> Scripts written for bspwm can keep calling `bspc`: in all that zbspwm starts, such as
> `bspwmrc` and hotkeys, it is another name for `zbspc`. Programs that river or systemd
> start, which can include a bar, need `zbspc`.

5. Log out, and choose River on the login screen, or run `river` on a text console.

### Updating

`pacman -Syu` does not update zbspwm. Download and install the
[newest release](https://github.com/scottzach1/zbspwm/releases/latest) with the same two
commands as above, then restart zbspwm. Your windows and layout stay:

```sh
zbspc wm -r
```

`zbspc` was called `bspc` in v0.1.0. After updating from that, run this in a terminal,
since hotkeys that call `bspc` only work again after the restart. Programs that were open
already, such as a bar or terminals, find `bspc` once you start them again.

If you use an AUR helper such as paru, add `IgnorePkg = zbspwm` below `[options]` in
`/etc/pacman.conf`. zbspwm is not on the AUR, and if somebody else puts a package of that
name there, the helper would offer it as an update. `pacman -U` still works.

### Uninstalling

Take zbspwm out of `~/.config/river/init` first, or river starts without a window
manager. Then:

```sh
sudo pacman -R zbspwm
```

Your settings stay in `~/.config/zbspwm`. The saved layout is in `$XDG_RUNTIME_DIR` and
goes when you log out.

### Trying it first

You can run zbspwm in a window on your current desktop, on Wayland or X11, without
installing it. If you already have the package `rust`, leave out `rustup`:

```sh
sudo pacman -S --needed river git gcc rustup
git clone https://github.com/scottzach1/zbspwm.git
cd zbspwm
dev/nested.sh
```

It uses your `sxhkdrc` with alt in place of super, because your desktop takes the keys
with super. Without a `sxhkdrc`, there is one hotkey, alt + Return, which opens a terminal.

In that window, `zbspc` and `bspc` control this zbspwm and not your desktop. Other commands in your
`sxhkdrc` still act on your real desktop: a hotkey that shuts down the computer does so.

### Building it yourself

With `base-devel` and `git` installed, this builds the newest release from source and installs it:

```sh
git clone https://github.com/scottzach1/zbspwm.git
cd zbspwm/packaging
makepkg -si
```

[CONTRIBUTING.md](CONTRIBUTING.md#building-and-testing) says how to build without a
package, also next to bspwm.

## Using it

The [manual of bspwm](https://github.com/baskerville/bspwm/blob/master/doc/bspwm.1.asciidoc)
explains the commands of `bspc`, which `zbspc` shares, and that of
[sxhkd](https://github.com/baskerville/sxhkd/blob/master/doc/sxhkd.1.asciidoc) the format
of `sxhkdrc`.

| For | Programs that work with river |
|---|---|
| Bar | Waybar, with a small script that reads `zbspc subscribe report` for the desktops |
| Launcher | rofi, fuzzel |
| Notifications | mako |
| Wallpaper | swaybg, hyprpaper |
| Lock screen | swaylock, hyprlock |
| Screenshots | [znip](https://github.com/scottzach1/znip), or grim with slurp |
| Arranging monitors | kanshi, `wlr-randr` |

### Settings

Settings are `zbspc config` commands in `~/.config/zbspwm/bspwmrc`, and hotkeys are in
`~/.config/sxhkd/sxhkdrc`. `zbspc wm -r` reads both files again. `zbspwm -c FILE` and
`zbspwm --sxhkdrc FILE` use other ones.

[docs/bspwm-support.md](docs/bspwm-support.md#settings) says which settings of bspwm work.
These are new:

| Setting | Default | What it does |
|---|---|---|
| `animation_duration` | `0` | Milliseconds that windows take to get to a new place, up to 1000. `0` is at once |
| `desktop_animation_duration` | `0` | Milliseconds that a desktop takes to slide in from the side while the last one leaves, up to 1000. `0` is at once |
| `lone_window_max_width` | `0` | Maximum width in pixels of a tiled window that is alone on its desktop. `0` is no limit |
| `tab_height` | `6` | Height of the strip above tabs, up to 255. `0` is none |

### When something goes wrong

zbspwm writes to its stderr, which river passes on. To keep it, start zbspwm with
`zbspwm 2>>"$HOME/.local/state/zbspwm.log"`. The first line of each start has the version.

Warnings name windows that slow down the others because they do not answer river, the
most likely one first. They come the first time, the 10th, the 100th and so on. Others
name windows that keep another size than they were given.

`zbspc wm --log debug` adds what each window is told, how long it takes and which rules a
new one gets. `zbspc wm --log normal` stops that, and so does a restart. The log has app
ids, but no window titles. Times are in UTC.

## Documentation

- [Which bspwm features work](docs/bspwm-support.md)
- [Differences from bspwm, and what is new](docs/differences.md)
- [Scope](docs/scope.md) and [architecture](docs/architecture.md)
- [Security model and limits](docs/security.md)
- [Reporting security issues](SECURITY.md)
- [Release notes](docs/release-notes/v0.1.0.md)

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says what to
send, and how to build and test.

## Licence

BSD-2-Clause, the same as bspwm. Parts of zbspwm are ported from
[bspwm](https://github.com/baskerville/bspwm) and
[sxhkd](https://github.com/baskerville/sxhkd) by Bastien Dejean, and the protocol files
in `protocol/` come from river (MIT). See [LICENSE](LICENSE) and [NOTICE](NOTICE).
