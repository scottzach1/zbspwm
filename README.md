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

## Status

It's my daily driver, on one machine with one very wide monitor. Yours will find
bugs that mine hasn't.

Nearly everything in the `bspwm` manual works. What doesn't is mostly X11 business
or something river has no way to do.
**[docs/bspwm-support.md](docs/bspwm-support.md) has the full list.** There are a
few extras too: tabs, a scratchpad command, and balancing with one window counting
for two.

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
