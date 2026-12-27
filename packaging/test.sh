#!/usr/bin/env bash
# Installs the package in a new Arch container, as root there, and starts it in a river
# without a screen. Usage: packaging/test.sh PACKAGE
set -euo pipefail

# The image may be older than the keys of the packages.
pacman -Sy --noconfirm archlinux-keyring
pacman -Su --noconfirm
pacman -U --noconfirm "$1"
pacman -Qkk zbspwm
! pacman -Qq rust cargo 2>/dev/null || {
	echo "test: Rust is here, so this does not show what the package needs" >&2
	exit 1
}
useradd --create-home tester
# The shell of the user expands it.
# shellcheck disable=SC2016
exec runuser -u tester -- bash -euo pipefail -c '
	export XDG_RUNTIME_DIR=/tmp/runtime HOME=/home/tester
	mkdir -m 700 "$XDG_RUNTIME_DIR"
	mkdir -p ~/.config/zbspwm
	printf "#!/bin/sh\nbspc monitor -d one two\n" >~/.config/zbspwm/bspwmrc
	chmod +x ~/.config/zbspwm/bspwmrc
	WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
		river -c "exec zbspwm" >/tmp/log 2>&1 &
	export WAYLAND_DISPLAY=wayland-1
	for _ in {1..100}; do
		[[ $(bspc query -D --names 2>/dev/null | xargs) != "one two" ]] || break
		sleep 0.1
	done
	[[ $(bspc query -D --names | xargs) == "one two" ]] || { cat /tmp/log >&2; exit 1; }
	bspc quit
	wait
	echo "the package works"
'
