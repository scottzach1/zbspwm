# Security policy

## Reporting a vulnerability

Report it privately through
[GitHub Security Advisories](https://github.com/scottzach1/zbspwm/security/advisories/new). Do not open a public issue.

Include the commit or version of zbspwm, the version of river, and the steps to
reproduce it. One person maintains zbspwm, so an answer can take some days.

## What counts as a security issue

- Hotkeys that work on the lock screen, other than plain brightness, volume and media keys.
- Another user controlling zbspwm, or a sandboxed program doing so although its sandbox
  keeps it from the socket.
- A window title, app id, `zbspc` message or saved layout that runs a command.
- `zbspc node -k` ending a program that did not open the window.

[docs/security.md](docs/security.md) has the whole list, what zbspwm does not defend
against, and the limits that are already known.

A flaw in river itself belongs to [river](https://codeberg.org/river/river).

## Supported versions

Only the latest `main` gets fixes.
