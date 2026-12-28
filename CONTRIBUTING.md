# Contributing

Bug reports and pull requests are welcome.

## Reporting a bug

Open an [issue](https://github.com/scottzach1/zbspwm/issues). Do not report it to river,
bspwm or sxhkd, even if it looks like theirs. Include:

- what you did, what you expected and what happened
- `zbspwm --version` and `river -version`
- your distribution and graphics card, and whether you have several monitors
- what zbspwm printed, which is in the output of river, best after
  `zbspc wm --log debug`
- the output of `zbspc query -T -d`, if a window is in the wrong place
- the lines of your `sxhkdrc` or `bspwmrc` that matter

What you post is public. The output of `zbspc query` has the titles of your windows, so
take out what is private.

If something works differently from bspwm, look in
[docs/differences.md](docs/differences.md) first. It may be on purpose.

For a security problem, follow [SECURITY.md](SECURITY.md) instead.

## Building and testing

zbspwm needs river 0.5.2 or later, Git, a C compiler, and Rust. With
[rustup](https://rustup.rs), the right version of Rust is downloaded on the first build.

```sh
cargo build --release --locked
```

To use that build without a package, copy the programs, link `bspc` for old scripts, and
put `~/.local/bin` first in `PATH` in `~/.config/river/init`, before zbspwm starts:

```sh
install -Dm755 -t ~/.local/bin target/release/zbspwm target/release/zbspc
install -d ~/.local/lib/zbspwm/bin
ln -sf ../../../bin/zbspc ~/.local/lib/zbspwm/bin/bspc
```

```sh
export PATH="$HOME/.local/bin:$PATH"
```

Set up the hooks once per clone. They check commit messages, and look for secrets before
each commit:

```sh
git config core.hooksPath dev/hooks
dev/tools.sh
```

`dev/tools.sh` downloads the tools for the checks, and needs `curl` and `unzip`. Then run
all of them:

```sh
dev/check.sh
```

This includes `dev/headless.sh`, which tests zbspwm in headless river. It is
skipped unless river, wtype, wlr-randr, grim and jq are installed, but GitHub always
runs it. For only some checks, name them, as in `dev/check.sh main code tests`. `main` is
the branch that commit messages are compared with.

The checks run on GitHub for every pull request, on `main`, and weekly.

`dev/nested.sh` opens river in a window on the current desktop, to try zbspwm by hand.
It uses your `sxhkdrc` with alt in place of super, because the desktop takes keys
with super. Inside it, `zbspc` and `bspc` control this zbspwm and not the desktop's own window
manager, but other commands in `sxhkdrc` act on the desktop.

The programs in `crates/daemon/examples` are not examples. They are the
windows, bars, lockers and mice that `dev/headless.sh` needs.

The pictures in the README come from `dev/demo/record.sh`, `dev/demo/banner.sh` and
`dev/make-gifs.py`. Each says at its top what it needs.

Two tests compare zbspwm with recordings of the real programs, the `golden.json`
files. Only record them again when they should cover more, with
`dev/record-golden.py crates/core/tests/golden.json` for bspwm and
`dev/record-hotkeys.py` for sxhkd. Each says at its top what it needs.

When a mistake turns up that could happen again, add a rule for it with the fix:

1. Use a Clippy lint if one exists, in `Cargo.toml`.
2. To ban a function or type everywhere, use `disallowed-methods` or
   `disallowed-types` in `clippy.toml`.
3. For a pattern, or a rule for one crate, add an ast-grep rule in `dev/rules`
   with good and bad examples in `dev/rule-tests`.

The message must say why, and what to do instead. To make an exception, silence the
rule on that line and give the reason.

## Commit messages

A hook checks every message, on your computer and on GitHub. Commits follow [Conventional Commits](https://www.conventionalcommits.org):
`type(scope): summary`. Use the imperative, no full stop, and at most 72
characters.

Every commit has a body with three parts:

1. **What changed and why**, including anything a reader would not expect.
2. **`Testing:`** how it was verified: the commands run, what they showed, and
   what was not tested. Only list checks that were really done.
3. **The issue**, as `Refs #12`, or `Closes #12` when the commit finishes it. Every
   commit needs one, so open an issue first.
   Separate several with commas, as in `Refs #12, #13`.

In Markdown files, write an issue as a link, as GitHub only makes one by itself in
commits and comments.

```
fix(river): restore focus after a restart

River does not repeat the focused window to a new window manager, so zbspwm
started with no focus. Focus the last window in the saved history instead.

Testing: restarted zbspwm in headless river with three windows and compared
`zbspc query -T -d` before and after. Not tested on real hardware.

Refs #4
```

| Type | For |
|---|---|
| `feat` | New behaviour |
| `fix` | Corrected behaviour |
| `perf` | Same behaviour, faster or lighter |
| `refactor` | Same behaviour, different code |
| `test` | Tests only |
| `docs` | Documentation only |
| `build` | Cargo, toolchain, packaging |
| `ci` | GitHub Actions |
| `chore` | Anything else that does not change behaviour |
| `revert` | Undoing an earlier commit |

| Scope | For |
|---|---|
| `core` | Tree, layout, selectors, rules, state |
| `daemon` | Event loop, starting programs, restart |
| `river` | River protocol adapter |
| `ipc` | Control socket, `zbspc` commands and replies |
| `client` | The command-line client |
| `hotkeys` | `sxhkdrc` parsing and bindings |
| `dev` | Development scripts and hooks |
| `deps` | Dependency updates |

Leave the scope out when a change is project-wide. If it needs two scopes, it
is probably two commits. Mark a breaking change with `!`, as in `feat(ipc)!:`,
and explain it in a `BREAKING CHANGE:` footer, which the hook also requires.

## Pull requests

1. Branch from `main` as `type/short-name`, for example `feat/window-tree`.
2. Commit in small steps that each build and pass the tests.
3. Run `dev/check.sh`.
4. Open a pull request that links its issue. Its title follows the same format as a
   commit. Let maintainers edit the branch, so that it can be rebased when it is merged.

You do not have to sign your commits or have a model review them.

## For the maintainer

1. Sign every commit with GPG.
2. Have the full diff reviewed, by a person or a model that did not write it, and deal
   with the findings.
3. Once approved, rebase onto `main`, push the branch again, then fast-forward `main` and
   push it. GitHub marks the pull request as merged.
4. Keep the author of a contributor's commits.

Do not use GitHub's merge button. Its rebase option recreates the commits
without their GPG signatures.

```sh
git switch main && git merge --ff-only feat/window-tree && git push
```

Feature branches may be force-pushed freely. GitHub refuses to rewrite
or delete `main`, and only takes commits on which `checks` and `tests` have passed.

### Releasing

For a release, change the version in `Cargo.toml` and `packaging/PKGBUILD`, and write
`docs/release-notes`. The tag is `v` and the version. Publishing the release on GitHub
builds the package and adds it a few minutes later. If that fails, run the `package`
workflow by hand with the tag.
