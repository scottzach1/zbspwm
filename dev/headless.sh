#!/usr/bin/env bash
# Runs zwm in a private river without a screen and checks it from outside.
# Needs river, foot, wtype, grim, jq and bspc. Usage: dev/headless.sh [screenshot.png]
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --quiet --locked --bins --examples
zwm=$PWD/target/debug/zwm
screenshot=${1:-}
dir=$(mktemp -d)
trap 'kill "${river:-}" 2>/dev/null || true; wait "${river:-}" 2>/dev/null || true; rm -rf "$dir"' EXIT

fail() {
	echo "headless: $1" >&2
	cat "$dir/log" >&2
	exit 1
}
# Tries a check for up to five seconds.
eventually() {
	local what=$1
	shift
	for _ in {1..100}; do
		"$@" 2>/dev/null && return
		sleep 0.05
	done
	fail "$what"
}
# A tree of N windows has 2N - 1 nodes.
windows() { [[ $(bspc query -N | wc -l) == $(($1 ? 2 * $1 - 1 : 0)) ]]; }
# Waits for a new zwm to take over the socket.
socket_id() { stat -c '%i %y' "$BSPWM_SOCKET"; }
replaced() { [[ -S $BSPWM_SOCKET && $(socket_id) != "$old" ]]; }
refused() { ! bspc "$@" 2>/dev/null; }

cat >"$dir/init" <<INIT
#!/bin/sh
echo "\$WAYLAND_DISPLAY" >"$dir/display"
echo "\$\$" >"$dir/pid"
exec "$zwm"
INIT
chmod +x "$dir/init"
env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$dir" TERMINAL=foot \
	WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
	river -c "$dir/init" >"$dir/log" 2>&1 &
river=$!
eventually "river did not start" test -s "$dir/display"
export XDG_RUNTIME_DIR=$dir WAYLAND_DISPLAY
WAYLAND_DISPLAY=$(cat "$dir/display")
export BSPWM_SOCKET=$dir/zwm-$WAYLAND_DISPLAY.sock
eventually "zwm did not open its socket" test -S "$BSPWM_SOCKET"
[[ $(stat -c %a "$BSPWM_SOCKET") == 600 ]] || fail "others can reach the socket"

if timeout 5 "$zwm" 2>"$dir/second"; then fail "a second zwm was accepted"; fi
grep -q "already running" "$dir/second" || fail "a second zwm failed for another reason"
[[ -S $BSPWM_SOCKET ]] || fail "a second zwm removed the socket"

for count in 1 2 3; do
	foot sh -c "stty size >$dir/size-$count; exec sleep 60" 2>/dev/null &
	eventually "window $count was not added" windows "$count"
done
wtype -M alt -k Return -m alt
eventually "the hotkey did not open a terminal" windows 4

# Closing the locker's input unlocks. A crash would leave the session locked.
exec {unlock}> >(target/debug/examples/lock >"$dir/lock" 2>&1)
eventually "the session did not lock" grep -q locked "$dir/lock"
wtype -M alt -k Return -m alt
sleep 0.5
windows 4 || fail "the hotkey works on the lock screen"
old=$(socket_id)
bspc wm -r
eventually "zwm did not restart" replaced
eventually "windows were lost on the lock screen" windows 4
wtype -M alt -k Return -m alt
sleep 0.5
windows 4 || fail "the hotkey works on the lock screen after a restart"
exec {unlock}>&-
eventually "the session did not unlock" grep -q unlocked "$dir/lock"
wtype -M alt -k Return -m alt
eventually "the hotkey did not come back after unlocking" windows 5

refused node -f nonsense || fail "a wrong command was accepted"
bspc node -f west
bspc node -s east

# Two opposite corners of every window's border have to be where the tree says.
bspc config focused_border_color "#ff0000"
bspc config normal_border_color "#ff0000"
in_place() {
	local gap=$1 corner corners
	corners=$(bspc query -T -d | jq -r --argjson gap "$gap" '.. | select(.client? != null)
		| .rectangle | "\(.x),\(.y)", "\(.x + .width - $gap - 1),\(.y + .height - $gap - 1)"')
	[[ $(wc -l <<<"$corners") == 10 ]] || return 1
	while read -r corner; do
		[[ $(grim -t ppm -g "$corner 1x1" - | tail -c 3 | od -An -tx1) == " ff 00 00" ]] || return 1
	done <<<"$corners"
}
eventually "windows are not where the tree says" in_place 6

# A new zwm has to find the same tree, focus and settings.
tree() { bspc query -T -d | jq 'del(.. | .title?)'; }
same_tree() { [[ $(tree) == "$before" ]]; }
bspc config window_gap 20
bspc node -f west
before=$(tree)
[[ $before == *'"identifier"'* ]] || fail "the tree has no identifiers"
old=$(socket_id)
bspc wm -r
eventually "zwm did not restart" replaced
eventually "the layout did not survive a restart" same_tree
wtype -M alt -k Return -m alt
eventually "the hotkey did not survive a restart" windows 6
bspc node -c
eventually "a window did not close after a restart" windows 5
before=$(tree)
old=$(socket_id)
kill -9 "$(cat "$dir/pid")"
"$zwm" 2>>"$dir/log" &
eventually "zwm did not start after a crash" replaced
eventually "the layout did not survive a crash" same_tree
eventually "the restored windows are not where the tree says" in_place 20

# River does not say whether it locked meanwhile, so hotkeys wait for a click.
count=$(tree | jq '[.. | select(.client? != null)] | length')
wtype -M alt -k Return -m alt
sleep 0.5
windows "$count" || fail "the hotkey works while the session may be locked"
target=$(tree | jq -r '.focusedNodeId as $f | first(.. | select(.client? != null and .id != $f))
	| "\(.id) \(.rectangle.x + 40) \(.rectangle.y + 40)"')
read -r node x y <<<"$target"
target/debug/examples/click "$x" "$y" 1280 720
focused() { [[ $(tree | jq .focusedNodeId) == "$node" ]]; }
eventually "a click did not focus the window" focused
wtype -M alt -k Return -m alt
eventually "the hotkey did not come back after a click" windows $((count + 1))

if [[ -n $screenshot ]]; then grim "$screenshot"; fi

for count in 5 4 3 2 1 0; do
	bspc node -c
	eventually "a window did not close" windows "$count"
done
bspc quit
eventually "river did not exit" refused query -N
eventually "the saved layout was not deleted" test ! -e "${BSPWM_SOCKET%.sock}.json"
if grep -iE 'panic|protocol error|invalid' "$dir/log"; then fail "errors in the log"; fi
echo "headless: ok"
