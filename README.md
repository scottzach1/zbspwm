# zbspwm

Zac's BSPWM rewrite. It's [bspwm](https://github.com/baskerville/bspwm) on
Wayland, written in Rust for the [river](https://codeberg.org/river/river)
compositor (0.5.2 or later). Since 0.4, river leaves window management to a
separate program. River draws and handles input, and zbspwm decides where
windows go. If zbspwm crashes, your applications survive, and starting it again
picks the layout back up.

It speaks bspwm's socket protocol, so you control it with `bspc` (its own, or
the one from `bspwm`), and it reads your existing `sxhkdrc` itself so `sxhkd`
doesn't run. Behaviour is checked against the real `bspwm` and `sxhkd`: tests
replay random sessions recorded from `bspwm` under Xvfb (and random configs and
key sequences from `sxhkd`), and the results have to match. Much of the code was
written by AI.

## How it works

A new window takes half of the focused one. When a window closes, the other half of
its split gets the room. The tree on the right is how `zbspwm` keeps track.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gifs/split-dark.gif">
  <img src="docs/gifs/split-light.gif" width="720" alt="Four windows open one after another. Each splits the focused window in half, and the tree of splits grows with them. Then they close, and their neighbours take the room.">
</picture>

`bspc node --emphasis 2` shares the desktop evenly, except that one window counts
for two. This one isn't in `bspwm`. The next `--balance` makes them all equal again.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gifs/emphasis-dark.gif">
  <img src="docs/gifs/emphasis-light.gif" width="720" alt="Three windows in a row, each with a third of the screen. The middle one goes to a half and the others to a quarter each, and then all are equal again.">
</picture>

You can also choose where the next window goes, rotate the tree, or put windows in
one place as tabs.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gifs/more-dark.gif">
  <img src="docs/gifs/more-light.gif" width="720" alt="A preselection keeps the left half of a window for the next one, which then opens there. The tree is rotated by 90 degrees, the new window becomes a tab of another, closes, and the tree is rotated back.">
</picture>

## Status

It's my daily driver, on one machine with one very wide monitor. Yours will find
bugs that mine hasn't.

Nearly everything in the `bspwm` manual works. What doesn't is mostly X11 business
or something river has no way to do.
**[docs/bspwm-support.md](docs/bspwm-support.md) has the full list**, and
[docs/differences.md](docs/differences.md) has the details. There are a few extras
too: tabs, a scratchpad command, and balancing with one window counting for two.

The plan and design notes are in [docs/scope.md](docs/scope.md),
[docs/architecture.md](docs/architecture.md), and
[docs/security.md](docs/security.md).

## Trying it

You'll need Rust and `river` 0.5.2 or later.

```sh
cargo build
dev/nested.sh
```

`dev/nested.sh` opens river in a window on your current desktop with zbspwm
running inside it (it also runs `cargo build` itself). It copies your `sxhkdrc`
with `super` moved to `alt` so it doesn't fight your desktop's bindings, or
falls back to `Alt+Return` for `$TERMINAL`, or any terminal it finds, if you
don't have one. Inside the nested session, `bspc` talks to zbspwm instead of your host
window manager.

Once running, zbspwm runs `~/.config/zbspwm/bspwmrc`, if there is one and it's
executable. It works like bspwm's, and so does `-c FILE`. Your existing
`~/.config/bspwm/bspwmrc` is left alone, since it probably starts X11 programs.
Copy the `bspc` lines you want to keep.

## Installing it

There are two programs, `zbspwm` and `bspc`. You don't need `bspwm` or `sxhkd`.

```sh
cargo build --release
install -t ~/.local/bin target/release/zbspwm target/release/bspc
```

Have river start it, for example from `~/.config/river/init`, and make sure that
`~/.local/bin` is in the `PATH` there.

## Licence

BSD-2-Clause, the same as bspwm. Parts of zbspwm are ported from
[bspwm](https://github.com/baskerville/bspwm) and
[sxhkd](https://github.com/baskerville/sxhkd) by Bastien Dejean (baskerville),
and the protocol definitions in `protocol/` come from river (MIT). See
[LICENSE](LICENSE) and [NOTICE](NOTICE).
