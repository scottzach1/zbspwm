#!/usr/bin/env bash
# Runs zwm in river, in a window on the current desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --quiet --locked

# A terminal that belongs to a background service does not know the desktop.
if [[ -z ${WAYLAND_DISPLAY:-}${DISPLAY:-} ]]; then
	while IFS='=' read -r name value; do
		case $name in WAYLAND_DISPLAY | DISPLAY | XAUTHORITY | XDG_RUNTIME_DIR) export "$name=$value" ;; esac
	done < <(systemctl --user show-environment)
fi
# Named, because river would otherwise try to take over the graphics card.
if [[ -n ${WAYLAND_DISPLAY:-} ]]; then
	export WLR_BACKENDS=wayland
elif [[ -n ${DISPLAY:-} ]]; then
	export WLR_BACKENDS=x11
else
	echo "nested: no desktop found, set DISPLAY or WAYLAND_DISPLAY" >&2
	exit 1
fi
unset BSPWM_SOCKET
# The desktop takes keys with super, so use alt here, and ctrl + alt for both.
hotkeys=$(mktemp)
sed '/^[^#[:space:]]/ { s/super + alt/ctrl + alt/; s/super/alt/ }' \
	"${XDG_CONFIG_HOME:-$HOME/.config}/sxhkd/sxhkdrc" >"$hotkeys" 2>/dev/null ||
	printf 'alt + Return\n\t%s\n' "${TERMINAL:-foot}" >"$hotkeys"
trap 'rm "$hotkeys"' EXIT
river -c "exec '$PWD/target/debug/zwm' --sxhkdrc '$hotkeys'"
