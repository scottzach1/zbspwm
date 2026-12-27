# Contributing

## Commits

Commits follow [Conventional Commits](https://www.conventionalcommits.org):
`type(scope): summary`. Use the imperative, no full stop, and at most 72
characters.

Every commit has a body with three parts:

1. **What changed and why**, including anything a reader would not expect.
2. **`Testing:`** how it was verified: the commands run, what they showed, and
   what was not tested. Only list checks that were really done.
3. **The issue**, as `Refs #12`, or `Closes #12` when the commit finishes it.
   Separate several with commas, as in `Refs #12, #13`.

In Markdown files, write an issue as a link, as GitHub only makes one by itself in
commits and comments.

```
fix(river): restore focus after a restart

River does not repeat the focused window to a new window manager, so zbspwm
started with no focus. Focus the last window in the saved history instead.

Testing: restarted zbspwm in headless river with three windows and compared
`bspc query -T -d` before and after. Not tested on real hardware.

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
| `ipc` | Control socket, `bspc` commands and replies |
| `client` | The command-line client |
| `hotkeys` | `sxhkdrc` parsing and bindings |
| `dev` | Development scripts and hooks |
| `deps` | Dependency updates |

Leave the scope out when a change is project-wide. If it needs two scopes, it
is probably two commits. Mark a breaking change with `!`, as in `feat(ipc)!:`,
and explain it in a `BREAKING CHANGE:` footer, which the hook also requires.

Hooks check the message, and look for secrets before each commit. Set them up once
per clone:

```sh
git config core.hooksPath dev/hooks
dev/tools.sh
```

## Checks

`dev/check.sh` runs everything that CI runs. It must pass before review.
It includes `dev/headless.sh`, which tests zbspwm in a real river without a screen, and
is skipped unless river, wtype, wlr-randr, grim and jq are installed.

`dev/nested.sh` opens river in a window on the current desktop, to try zbspwm by hand.
It uses your `sxhkdrc` with alt in place of super, because the desktop takes keys
with super. Inside it, `bspc` controls this zbspwm and not the desktop's own window
manager, but other commands in `sxhkdrc` act on the desktop.

The programs in `crates/daemon/examples` are not examples of anything. They are the
windows, bars, lockers and mice that `dev/headless.sh` needs.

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

## Changes

1. Branch from `main` as `type/short-name`, for example `feat/window-tree`.
2. Commit in small steps that each build and pass the tests.
3. Run `dev/check.sh`.
4. Have the full diff reviewed, by a person or a model that did not write it, and
   deal with the findings.
5. Open a pull request that links its issue. Its title follows the same format.

## Merging

This is for the maintainer. Once a pull request is approved, rebase it onto `main`,
push the branch again, then fast-forward `main` and push it. GitHub marks the pull
request as merged.

Do not use GitHub's merge button. Its rebase option recreates the commits
without their GPG signatures.

```sh
git switch main && git merge --ff-only feat/window-tree && git push
```

Feature branches may be force-pushed freely. Rewrite `main` only on purpose,
and with `--force-with-lease`.
