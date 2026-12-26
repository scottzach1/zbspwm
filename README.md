# zbspwm

Zac's BSPWM rewrite. It's [bspwm](https://github.com/baskerville/bspwm) on
Wayland, written in Rust for the [river](https://codeberg.org/river/river)
compositor (0.5.2 or later). Since 0.4, river leaves window management to a
separate program. River draws and handles input, and zbspwm decides where
windows go. If zbspwm crashes, your applications survive, and starting it again
picks the layout back up.

It speaks bspwm's socket protocol, so you control it with the ordinary `bspc`,
and it reads your existing `sxhkdrc` itself so `sxhkd` doesn't run. Behaviour is
checked against the real `bspwm` and `sxhkd`: tests replay random sessions
recorded from `bspwm` under Xvfb (and random configs and key sequences from
`sxhkd`), and the results have to match. Much of the code was written by AI.

## Status

Nobody should use this daily yet, myself included.

What works so far: the tree, node commands, selectors, focus history, `sxhkdrc`
hotkeys and chains, desktops, floating, fullscreen and monocle, window rules,
bars and launchers such as Waybar and fuzzel, the mouse, several monitors and
unplugging them, and surviving a restart. bspwm has no tabs, and no way to make
one window count for two when balancing. This does. It hasn't run on real
hardware yet.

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
falls back to `Alt+Return` for `$TERMINAL` (default `foot`) if you don't have
one. Inside the nested session, `bspc` talks to zbspwm instead of your host
window manager.

Once running, zbspwm runs `~/.config/zbspwm/bspwmrc`, if there is one and it's
executable. It works like bspwm's, and so does `-c FILE`. Your existing
`~/.config/bspwm/bspwmrc` is left alone, since it probably starts X11 programs.
Copy the `bspc` lines you want to keep.

## Licence

BSD-2-Clause, the same as bspwm. Parts of zbspwm are ported from
[bspwm](https://github.com/baskerville/bspwm) and
[sxhkd](https://github.com/baskerville/sxhkd) by Bastien Dejean (baskerville),
and the protocol definitions in `protocol/` come from river (MIT). See
[LICENSE](LICENSE) and [NOTICE](NOTICE).
