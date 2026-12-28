#!/usr/bin/env bash
# Runs zbspwm in a private river without a screen and checks it from outside.
# Needs river, wtype, wlr-randr, grim and jq. Usage: dev/headless.sh [PART [screenshot.png]]
# Each part has its own river. Without one, they all run at the same time.
# Set ZBSPWM_BUILT to use the programs in target/debug as they are.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ -n ${ZBSPWM_BUILT:-} ]] || cargo build --quiet --locked --bins --examples
window=$PWD/target/debug/examples/window
# With the zbspc from here, not one that is installed.
export PATH=$PWD/target/debug:$PATH
if (($# == 0)); then
	parts=(keys windows restarts monitors log)
	pids=()
	# In the background they do not hear Ctrl+C themselves.
	trap 'kill "${pids[@]}" 2>/dev/null; wait; exit 130' INT TERM
	for part in "${parts[@]}"; do
		ZBSPWM_BUILT=1 dev/headless.sh "$part" &
		pids+=("$!")
	done
	status=0
	for pid in "${pids[@]}"; do wait "$pid" || status=1; done
	exit "$status"
fi
part=$1
[[ $part == @(keys|windows|restarts|monitors|log) ]] || {
	echo "headless: there is no part '$part'" >&2
	exit 1
}
set -E
trap 'echo "headless $part: line $LINENO failed" >&2' ERR
screenshot=${2:-}
dir=$(mktemp -d)
trap 'kill -KILL "${stubborn:-}" 2>/dev/null || true; kill "${river:-}" 2>/dev/null || true; wait "${river:-}" 2>/dev/null || true; rm -rf "$dir"' EXIT

fail() {
	echo "headless $part: $1" >&2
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
# On the shown desktop, where a tree of N windows has 2N - 1 nodes.
windows() { [[ $(zbspc query -N -d | wc -l) == $(($1 ? 2 * $1 - 1 : 0)) ]]; }
# Waits for a new zbspwm to take over the socket.
socket_id() { stat -c '%i %y' "$BSPWM_SOCKET"; }
replaced() {
	local new
	# There is none for a moment.
	new=$(socket_id) && [[ $new != "$old" ]]
}
# Closing the locker's input unlocks. A crash would leave the session locked.
lock() {
	: >"$dir/lock"
	exec {locker}> >(target/debug/examples/lock >"$dir/lock" 2>&1)
	eventually "the session did not lock" grep -q locked "$dir/lock"
}
unlock() {
	exec {locker}>&-
	locker=
	eventually "the session did not unlock" grep -q unlocked "$dir/lock"
}
mouse() { target/debug/examples/pointer 1280 720 "$@"; }
refused() { ! zbspc "$@" 2>/dev/null; }

# As in the package.
mkdir -p "$dir/usr/bin" "$dir/usr/lib/zbspwm/bin"
cp target/debug/{zbspwm,zbspc} "$dir/usr/bin"
ln -s ../../../bin/zbspc "$dir/usr/lib/zbspwm/bin/bspc"
zbspwm=$dir/usr/bin/zbspwm

cat >"$dir/init" <<INIT
#!/bin/sh
wlr-randr --output HEADLESS-2 --off --output HEADLESS-1 --pos 0,0
echo "\$WAYLAND_DISPLAY" >"$dir/display"
echo "\$\$" >"$dir/pid"
exec "$zbspwm"
INIT
chmod +x "$dir/init"
mkdir -p "$dir/config/sxhkd" "$dir/config/zbspwm"
cat >"$dir/config/zbspwm/bspwmrc" <<BSPWMRC
#!/bin/sh
# As a script for bspwm would.
bspc rule -a from-bspwmrc state=floating
bspc config split_ratio 0.51
bspc config split_ratio 0.5
command -v bspc >"$dir/bspc"
echo "\$1" >>"$dir/levels"
BSPWMRC
chmod +x "$dir/config/zbspwm/bspwmrc"
cat >"$dir/config/sxhkd/sxhkdrc" <<SXHKDRC
alt + Return
	$window
super + z ; {a,b}
	printf {a,b} >>$dir/ran
super + r : {h,l}
	printf {h,l} >>$dir/ran
super + n
	printf n >>$dir/held
super + @c
	printf released >>$dir/ran
XF86AudioMute
	printf muted >>$dir/ran
super + button2
	printf clicked >>$dir/clicks
super + not_a_key
	printf wrong >>$dir/ran
SXHKDRC
# Left by an earlier river, whose window was just closed. It must have no effect.
printf '1-1\n{}' >"$dir/zbspwm-wayland-1.json"
export XDG_CONFIG_HOME=$dir/config SHELL=/bin/sh
env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$dir" \
	WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=2 WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
	river -c "$dir/init" >>"$dir/log" 2>&1 &
river=$!
eventually "river did not start" test -s "$dir/display"
export XDG_RUNTIME_DIR=$dir WAYLAND_DISPLAY
WAYLAND_DISPLAY=$(cat "$dir/display")
[[ $WAYLAND_DISPLAY == wayland-1 ]] || fail "the saved layout has the wrong name"
export BSPWM_SOCKET=$dir/zbspwm-$WAYLAND_DISPLAY.sock
state=${BSPWM_SOCKET%.sock}.json
eventually "zbspwm did not open its socket" test -S "$BSPWM_SOCKET"
[[ $(stat -c %a "$BSPWM_SOCKET") == 600 ]] || fail "others can reach the socket"

tree() { zbspc query -T -d | jq 'del(.. | .title?)'; }
# The colour of a place in the last picture, whose pixels follow a header with its size.
at() {
	local size
	{ read -r _ && read -r size; } <"$dir/screen"
	od -An -tx1 -j $((${#size} + 8 + 3 * ($2 * ${size% *} + $1))) -N 3 "$dir/screen" | tr -d ' '
}
# Two opposite corners of every window's border have to be where the tree says,
# and only the focused window is green.
in_place() {
	local gap=$1 corner color corners
	corners=$(tree | jq -r --argjson gap "$gap" '.focusedNodeId as $f
		| .. | select(.client? != null and (.hidden | not)) | (if .id == $f then "00ff00" else "ff0000" end) as $c
		| .rectangle | "\(.x),\(.y) \($c)", "\(.x + .width - $gap - 1),\(.y + .height - $gap - 1) \($c)"')
	[[ $(wc -l <<<"$corners") == "${2:-10}" ]] || return 1
	# One picture, because river starts a manage sequence after each, and that
	# would hide a missing one.
	grim -t ppm "$dir/screen"
	while read -r corner color; do
		local x=${corner%,*} y=${corner#*,}
		[[ $(at "$x" "$y") == "$color" ]] || return 1
	done <<<"$corners"
}
class() { tree | jq -r '.focusedNodeId as $f | .. | select(.client? != null and .id == $f).client.className'; }
# Types a word and checks that only the focused window gets it.
keyboard() {
	# The pause is for its new keyboard, or the first letter can get lost.
	wtype -s 100 "$1" -k Return
	eventually "the keyboard is not on $(class)" grep -qx "$1" "$dir/$(class)"
	[[ $(grep -lx "$1" "$dir"/w[123] | wc -l) == 1 ]] || fail "several windows got the keyboard"
}
# What the hotkeys have written.
ran() { [[ $(cat "$dir/ran" 2>/dev/null) == "$1" ]]; }
focused_window() { tree | jq -r '.focusedNodeId as $f | .. | select(.client? != null and .id == $f)'; }
# A floating window chooses its size, and is in the middle above others.
floats() {
	local x y w h
	read -r x y w h <<<"$(focused_window | jq -r '.client.floatingRectangle | "\(.x) \(.y) \(.width) \(.height)"')"
	[[ $h != null && $((2 * (x - $1) + w + 3)) -ge 1281 && $((2 * (x - $1) + w + 3)) -le 1283 ]] || return 1
	[[ $(zbspc query --placements | jq -r '.[-1].rectangle | "\(.x) \(.y) \(.width) \(.height)"') == "$((x + 1)) $((y + 1)) $w $h" ]] || return 1
	grim -t ppm "$dir/screen"
	[[ $(at "$x" "$y") == 00ff00 && $(at $((x + w + 1)) $((y + h + 1))) == 00ff00 ]]
}
focused() { [[ $(tree | jq .focusedNodeId) == "$1" ]]; }
id_of() { tree | jq --arg name "$1" '.. | select(.client? != null and .client.className == $name).id'; }
all() { zbspc query -N -n .window | wc -l; }
all_windows() { [[ $(all) == "$1" ]]; }
colours() {
	zbspc config focused_border_color "#00ff00"
	zbspc config normal_border_color "#ff0000"
}
open_three() {
	for count in 1 2 3; do
		# Each notes what is typed into it.
		"$window" --app-id "w$count" --typed "$dir/w$count" 2>>"$dir/log" &
		eventually "window $count was not added" windows "$count"
	done
}
# Three that note what is typed, and two that do not. One of the three has the focus.
open_five() {
	open_three
	for count in 4 5; do
		"$window" 2>>"$dir/log" &
		eventually "window $count was not added" windows "$count"
	done
	colours
	zbspc monitor -d I II III
	zbspc node "$(id_of w2)" -f
	eventually "windows are not where the tree says" in_place 6
}
# One that has to stay as it is on a desktop that is not shown.
open_floating() {
	zbspc desktop -f III
	"$window" 2>>"$dir/log" &
	eventually "the window was not added to the third desktop" windows 1
	zbspc node -t floating
	eventually "the window on the third desktop does not float" floats 0
	floating=$(focused_window | jq .client)
	zbspc desktop -f I
	eventually "the third desktop is still on screen" in_place 6
}
still_floating() {
	zbspc desktop -f III
	eventually "the window on the third desktop is gone" windows 1
	eventually "it does not float any more" floats 0
	[[ $(focused_window | jq .client) == "$floating" ]] || fail "the floating window has changed"
}

# For chains of hotkeys. Letters that start the words are hotkeys inside a chain, so
# the words only arrive whole after it has ended.
press() { wtype -s 100 "$@"; }
# A restart in a chain must not leave the next key to the old zbspwm. Without a
# monitor, the windows are still found.
classes() { [[ $(tree | jq -c '[.. | .className? // empty]') == "$before" ]]; }

logged() { grep -Eq "^zbspwm: [0-9T:.-]+Z $1" "$dir/log"; }
# How often the log has something.
times_logged() { grep -Ec "^zbspwm: [0-9T:.-]+Z $1" "$dir/log" || true; }

# What the log says about windows that make trouble.
test_log() {
	[[ $("$zbspwm" --version) =~ ^zbspwm\ [0-9.]+ ]] || fail "there is no version"
	logged "info: version .* starts for a new session" || fail "the log does not say what started"
	open_three
	# Each change of the focus waits for this one.
	"$window" --app-id lazy --lazy 2>>"$dir/log" &
	eventually "the lazy window did not open" windows 4
	lazy=$(id_of lazy)
	for count in {0..11}; do
		zbspc node "$(id_of "w$((count % 3 + 1))")" -f
		sleep 0.15
		zbspc node "$lazy" -f
		sleep 0.15
	done
	eventually "the log does not name a window that does not answer" logged 'warning: river waited [0-9]+ ms .*"lazy" 0x[0-9A-F]{8} \(new .*focus'
	eventually "the log does not count" logged 'warning: river waited .*"lazy" 0x[0-9A-F]{8} \(new .*focus, 10 times\)'
	(($(times_logged 'warning: river waited .*"lazy"') <= 2)) || fail "the log repeats itself"
	logged debug && fail "there are details that nobody wanted"
	# River takes the focus from it for the lock screen. It answers a new size, so river
	# does not wait for anything from before.
	zbspc wm --log debug
	zbspc node @/ -r 0.4
	sleep 0.5
	lock
	eventually "the lock screen is not a reason" logged 'debug: sequence: .*for "lazy" 0x[0-9A-F]{8} \(focus\)$'
	unlock
	zbspc node "$lazy" -c
	eventually "the lazy window did not close" windows 3
	# River refuses a second one, which has nothing to do with a crash.
	"$zbspwm" 2>>"$dir/log" && fail "there are two window managers"
	logged "error: another window manager" || fail "the log does not tell about the second one"
	logged "info: .* after a crash" && fail "the log tells of a crash"

	zbspc rule -a rigid state=tiled
	"$window" --app-id rigid --rigid 2>>"$dir/log" &
	eventually "the rigid window did not open" windows 4
	# It gets a moment to take the size.
	for other in w1 w2 w3; do
		zbspc node "$(id_of "$other")" -f
		sleep 0.2
	done
	eventually "the log does not name a window that keeps its size" logged 'warning: "rigid" 0x[0-9A-F]{8} stays at 696x493 instead of [0-9]+x[0-9]+ \(minimum 16x17, no maximum\)'
	logged 'debug: "rigid" opens, .*state=tiled' || fail "the log does not tell the rules"
	logged 'debug: sequence: .*"w1" 0x[0-9A-F]{8} \(.*focus' || fail "the log does not tell the sequences"
	zbspc wm --log normal
	sleep 0.3
	count=$(times_logged debug)
	zbspc node last -f
	sleep 0.3
	[[ $(times_logged debug) == "$count" ]] || fail "the details do not stop"
	[[ $(times_logged 'warning: "rigid"') == 1 ]] || fail "the log repeats the size"
	refused wm --log loud || fail "an unknown level was accepted"
	old=$(socket_id)
	zbspc wm -r
	eventually "zbspwm did not restart" replaced
	logged "info: version .* starts again after a restart" || fail "the log does not tell the restart"
}

# Hotkeys, the lock screen and where the keyboard goes.
test_keys() {
	if timeout 5 "$zbspwm" 2>"$dir/second"; then fail "a second zbspwm was accepted"; fi
	grep -q "already running" "$dir/second" || fail "a second zbspwm failed for another reason"
	[[ -S $BSPWM_SOCKET ]] || fail "a second zbspwm removed the socket"

	open_three
	wtype -M alt -k Return -m alt
	eventually "the hotkey did not open a window" windows 4

	lock
	wtype -M alt -k Return -m alt
	sleep 0.5
	windows 4 || fail "the hotkey works on the lock screen"
	# This one may.
	wtype -s 100 -k XF86AudioMute
	eventually "a media key does not work on the lock screen" ran muted
	# Even when the layout could not be saved. The windows come back in another order.
	rm "$state"
	old=$(socket_id)
	zbspc wm -r
	eventually "zbspwm did not restart" replaced
	eventually "windows were lost on the lock screen" windows 4
	wtype -M alt -k Return -m alt
	sleep 0.5
	windows 4 || fail "the hotkey works on the lock screen after a restart"
	wtype -s 100 -k XF86AudioMute
	eventually "a media key does not work on the lock screen after a restart" ran mutedmuted
	rm "$dir/ran"
	unlock
	wtype -M alt -k Return -m alt
	eventually "the hotkey did not come back after unlocking" windows 5

	refused node -f nonsense || fail "a wrong command was accepted"
	colours
	eventually "windows are not where the tree says" in_place 6
	zbspc node -f west
	[[ $(class) == w* ]] || fail "the focus is on $(class)"
	eventually "the borders do not show the focus" in_place 6
	keyboard first
	# What worked before a mistake is shown too. Looking repeatedly would fix it.
	sleep 0.5
	refused node @/ -R 90 -f @/1/1/1/1/1 || fail "five windows are not that deep"
	sleep 0.5
	in_place 6 || fail "half of a command is not on screen"
	zbspc node @/ -R -90
	before=$(tree)
	zbspc node -s east
	[[ $(tree) != "$before" ]] || fail "the swap did nothing"
	eventually "the swap is not on screen" in_place 6
	keyboard second

	grep -q "there is no key 'not_a_key'" "$dir/log" || fail "a wrong hotkey gave no warning"
	press -M logo -k z -m logo
	press -k b
	eventually "the chain did not run" ran b
	keyboard before
	press -M logo -k z -m logo
	press -k x
	keyboard broken
	press -M logo -k z -m logo
	sleep 3.1
	keyboard later
	press -M logo -k r -m logo
	press -k h -k l -k h
	eventually "the chain does not repeat" ran bhlh
	press -k Escape
	keyboard hello
	# Locking ends a chain, or the next word would lose its first letter.
	press -M logo -k z -m logo
	lock
	unlock
	keyboard yes
	wtype -s 100 -M logo -P c -s 500 -p c -m logo &
	released=$!
	sleep 0.4
	ran bhlh || fail "a release hotkey ran when the key went down"
	eventually "the release hotkey did not run" ran bhlhreleased
	wait "$released"
	press -M logo -P n -s 1000 -p n -m logo
	sleep 0.3
	held=$(wc -c <"$dir/held")
	((held >= 5 && held <= 30)) || fail "a held hotkey ran $held times"
	sleep 0.3
	[[ $(wc -c <"$dir/held") == "$held" ]] || fail "a hotkey still repeats"
	# Another key stops it, although the first one is still held.
	held=$(wc -c <"$dir/held")
	wtype -s 100 -M logo -P n -s 600 -P Shift_L -s 1000 -p Shift_L -p n -m logo &
	typing=$!
	sleep 1.2
	stopped=$(wc -c <"$dir/held")
	((stopped > held + 1)) || fail "a held hotkey did not repeat again"
	wait "$typing"
	[[ $(wc -c <"$dir/held") == "$stopped" ]] || fail "another key did not stop a held hotkey"
	before=$(tree | jq -c '[.. | .className? // empty]')
	press -M logo -k z -m logo
	old=$(socket_id)
	wlr-randr --output HEADLESS-1 --off
	zbspc wm -r
	eventually "zbspwm did not restart in a chain" replaced
	eventually "the windows were not found without a monitor" classes
	wlr-randr --output HEADLESS-1 --on
	eventually "the windows did not come back with the monitor" in_place 6
	keyboard whole
}

# The windows of other desktops are not on screen, and stay as they are.
black() {
	grim -t ppm "$dir/screen"
	[[ $(tail -c +17 "$dir/screen" | od -An -v -tx1 | tr -d ' \n0' | wc -c) == 0 ]]
}
on() { [[ $(zbspc query -D -d --names) == "$1" ]]; }
reports() { [[ $(cut -d: -f2-5 "$dir/reports" | tr '\n' ' ') == "$1" ]]; }
in_place_alone() {
	local x1 y1 x2 y2
	read -r x1 y1 x2 y2 <<<"$(tree | jq -r '.root.rectangle | "\(.x) \(.y) \(.x + .width - 7) \(.y + .height - 7)"')"
	grim -t ppm "$dir/screen"
	[[ $(at "$x1" "$y1") == 00ff00 && $(at "$x2" "$y2") == 00ff00 ]]
}
fullscreen() {
	grim -t ppm "$dir/screen"
	local corner
	for corner in "0 0" "1279 719"; do
		# shellcheck disable=SC2086
		[[ $(at $corner) != @(000000|00ff00|ff0000) ]] || return 1
	done
}
not_fullscreen() { ! fullscreen; }
pseudo_tiled() {
	local x y w h width height
	read -r x y w h width height <<<"$(focused_window | jq -r '(.rectangle | "\(.x) \(.y) \(.width - 6) \(.height - 6)"),
		(.client.floatingRectangle | "\(.width + 2) \(.height + 2)")' | tr '\n' ' ')"
	((width < w || height < h)) || return 1
	((width = width < w ? width : w, height = height < h ? height : h, x += (w - width) / 2, y += (h - height) / 2))
	grim -t ppm "$dir/screen"
	[[ $(at "$x" "$y") == 00ff00 && $(at $((x + width - 1)) $((y + height - 1))) == 00ff00 ]]
}
# It asks for the opposite after this key. The key can arrive before the focus of
# its new keyboard, and is lost then.
press_until() {
	local tries=0
	until "$1"; do
		((tries++ < 10)) || return 1
		wtype -s 100 -k F11
		for _ in {1..10}; do
			"$1" && break
			sleep 0.1
		done
	done
}
monocle() {
	grim -t ppm "$dir/screen"
	[[ $(at 6 6) == 00ff00 && $(at 1273 713) == 00ff00 && $(at 640 6) == 00ff00 ]]
}
hidden_one() { [[ $(tree | jq '[.. | select(.client? != null and .hidden)] | length') == 1 ]]; }
looks() { grim -t ppm "$dir/screen" && [[ $(at "$x" "$y") == "$1" ]]; }
looks_not() { ! looks "$1"; }
on_top() {
	local left top
	read -r left top <<<"$(tree | jq -r --argjson id "$node" '.. | select(.id? == $id).rectangle | "\(.x) \(.y)"')"
	grim -t ppm "$dir/screen"
	[[ $(at "$left" "$top") == "${1:-00ff00}" ]]
}
# The layout changes with the other window, which covers the place as soon as it
# does not have one there itself.
to_place() {
	read -r x y <<<"$(tree | jq -r --argjson id "$node" '.. | select(.id? == $id).rectangle | "\(.x + 30) \(.y + 30)"')"
}
is_empty() { grim -t ppm "$dir/screen" && [[ $(at "$x" "$y") != 00ff00 ]]; }
padding() { [[ $(zbspc query -T -m | jq -c .padding) == "{\"bottom\":0,\"left\":0,\"right\":0,\"top\":$1}" ]]; }
# One that shares the keyboard keeps it until another window gets the focus.
open_bar() {
	: >"$dir/bar"
	exec {bar_input}> >(target/debug/examples/bar "$1" >"$dir/bar")
	eventually "the bar did not open" grep -q open "$dir/bar"
	eventually "the bar has no space" padding 30
	eventually "windows are below the bar" in_place 6
}
typed() { [[ $(grep -c typed "$dir/bar") == "$1" ]]; }
# Where the border of a window ends at the right.
corner_right() { tree | jq --argjson id "$1" '.. | select(.id? == $id and .client?).rectangle | .x + .width - 7'; }
# A slow machine can miss it, so it goes back and forth.
moves() {
	local before ratio
	before=$(corner_right "$1")
	ratio=$(tree | jq '.root.splitRatio')
	zbspc node @/ -r "$([[ $ratio == 0.3 ]] && echo 0.7 || echo 0.3)"
	between "$before" "$(corner_right "$1")"
}
# Whether it ends somewhere between two such places.
between() {
	local low=$((($1 < $2 ? $1 : $2) + 20)) high=$((($1 < $2 ? $2 : $1) - 20))
	grim -t ppm "$dir/screen"
	# All at once, to look again before it arrives.
	[[ $(od -An -v -tx1 -w3 -j $((16 + 3 * (100 * 1280 + low))) -N $((3 * (high - low))) "$dir/screen") == *"00 ff 00"* ]]
}
# Whether the picture has a colour in a row of pixels, from one column to another. The
# third argument is the width of all monitors together.
has_colour() {
	[[ $(od -An -v -tx1 -w3 -j $((${#3} + 12 + 3 * (300 * $3 + $4))) -N $((3 * ($5 - $4))) "$1") == *" ${2:0:2} ${2:2:2} ${2:4:2}"* ]]
}
# While the desktop with the blue window comes, the one before is still there.
slides() {
	zbspc desktop -f "$1"
	sleep 0.15
	grim -t ppm "$dir/slide"
	has_colour "$dir/slide" 0000ff "$2" "$3" "$4" && has_colour "$dir/slide" 404040 "$2" "$3" "$4"
}
# For the mouse, which focuses a window only when it moves there itself.
corner_of() { tree | jq -r --argjson id "$1" --argjson at "$2" '.. | select(.id? == $id and .client?).rectangle | "\(.x + $at),\(.y + $at)"'; }
# With the modifier held, the left button swaps tiled windows and the right one
# moves the nearest corner.
hold() {
	wtype -M logo -s 1500 -m logo &
	local holding=$!
	sleep 0.5
	mouse "$@"
	wait "$holding"
}
# Whether the mouse sends two windows on their way. It then goes to the gap at the top
# and back, onto the one that is about to leave.
swaps() {
	local before holding between=0 x y
	before=$(corner_right "$w1")
	IFS=, read -r x y <<<"$(corner_of "$w3" 40)"
	hold "$(corner_of "$w1" 40)" +left "$x,$y" -left "$x,2" "$x,$y" &
	holding=$!
	for _ in {1..40}; do
		[[ $(corner_right "$w1") == "$before" ]] || break
		sleep 0.05
	done
	# They start slowly.
	sleep 0.4
	between "$before" "$(corner_right "$w1")" || between=1
	wait "$holding"
	return "$between"
}
clicked() { [[ $(cat "$dir/clicks") == "$1" ]]; }
places() { tree | jq -c "[.. | select(.client? != null and (.id == $w1 or .id == $w2)).id]"; }
swapped() { [[ $(places) != "$old" ]]; }
place() { tree | jq -c --argjson id "$w3" '.. | select(.id? == $id and .client?).client.floatingRectangle'; }
dragged() { [[ $(place) != "$old" ]]; }
saved_again() { [[ $(<"$state") != "$saved" ]]; }
# Also on screen, where the focused border is green. River drops fractions of a
# pixel, so the movement can be one less.
moved() {
	local now
	now=$(place)
	jq -en --argjson now "$now" --argjson goal "$1" \
		'all($goal | keys[]; ($now[.] - $goal[.]) | -1 <= . and . <= 1)' >"$dir/moved" || return 1
	grim -t ppm -g "$(jq -r '"\(.x),\(.y) 1x1"' <<<"$now")" "$dir/screen"
	[[ $(tail -c 3 "$dir/screen" | od -An -tx1 | tr -d ' ') == 00ff00 ]]
}
# The colours of the two parts of the strip, and the border of the tab below it.
tabs_look() {
	local x y right
	read -r x y right <<<"$(tree | jq -r '.. | select(.tabbed?).rectangle | "\(.x) \(.y) \(.x + .width - 7)"')"
	grim -t ppm "$dir/screen"
	[[ $(at "$x" "$y") == "$1" && $(at "$right" "$y") == "$2" && $(at $((x + 20)) $((y + 6))) == 00ff00 ]]
}

# Desktops, states, rules, bars and the mouse.
test_windows() {
	open_five
	[[ $(zbspc query -D --names | tr '\n' ' ') == "I II III " ]] || fail "the desktops have the wrong names"
	# What a bar reads. It ends by itself after the fifth report.
	zbspc subscribe report -c 5 >"$dir/reports" &
	bar=$!
	eventually "there was no first report" reports "OI:fII:fIII:LT "
	before=$(tree)
	zbspc desktop -f ^2
	eventually "the windows of the first desktop are still on screen" black
	[[ $(tree | jq .root) == null ]] || fail "the second desktop has windows"
	zbspc desktop -f last
	[[ $(tree) == "$before" ]] || fail "the first desktop changed"
	eventually "the windows of the first desktop did not come back" in_place 6
	keyboard back
	zbspc node -d II --follow
	on II || fail "the desktop did not follow the window"
	eventually "the window is not alone on the second desktop" in_place_alone
	keyboard alone
	zbspc node -d I --follow
	eventually "the window did not come back" in_place 6

	zbspc node -t floating
	eventually "the window does not float in the middle" floats 0
	keyboard floating
	zbspc node -v 40 -30
	eventually "the floating window did not move" floats 40
	fullscreen && fail "there is no gap to tell fullscreen by"
	zbspc node -t fullscreen
	eventually "the window is not fullscreen" fullscreen
	zbspc node -f last
	eventually "the window is still fullscreen without the focus" not_fullscreen
	zbspc node -f last
	eventually "the window does not float again" floats 40
	# In its place in the layout, but not larger than it was.
	zbspc node -v 0 1 -z right -500 0 -z bottom 0 -350 -t pseudo_tiled
	eventually "the window is not in the center of its place" pseudo_tiled
	zbspc node -t tiled
	eventually "the window is not back in the layout" in_place 6
	"$window" --fullscreen 2>>"$dir/log" &
	eventually "a window cannot open fullscreen" fullscreen
	[[ $(focused_window | jq -r .client.state) == fullscreen ]] || fail "the tree does not say fullscreen"
	press_until not_fullscreen || fail "a window cannot leave fullscreen"
	press_until fullscreen || fail "a window cannot become fullscreen again"
	zbspc node -c
	eventually "the fullscreen window did not close" in_place 6
	zbspc desktop -l monocle
	eventually "the window does not fill the desktop" monocle
	zbspc desktop -l next
	eventually "the windows are not next to each other again" in_place 6

	# A hidden window leaves its room to the others.
	count=$(tree | jq '[.. | select(.client? != null)] | length')
	zbspc node -g hidden
	hidden_one || fail "no window is hidden"
	eventually "the others do not fill the room of the hidden window" in_place 6 8
	zbspc node any.hidden.window -g hidden=off
	zbspc node last -f
	eventually "the hidden window did not come back" in_place 6
	windows "$count" || fail "hiding a window closed one"

	# A preselection colours the place of the next window, below floating ones and
	# without catching clicks. In the left half, a floating one does not cover it.
	zbspc node -s biggest.local.window
	read -r node other <<<"$(tree | jq -r '.focusedNodeId as $f
		| "\($f) \(first(.. | select(.client? != null and .id != $f)).id)"')"
	zbspc config presel_feedback_color '#0000ff'
	zbspc node "$node" -p east -o 0.75
	read -r x y <<<"$(focused_window | jq -r '.rectangle | "\(.x + .width - 30) \(.y + 30)"')"
	eventually "the preselection has no colour" looks 0000ff
	zbspc node "$other" -f
	mouse "$x,$y" +left -left
	eventually "a click did not get through the preselection" focused "$node"
	zbspc node "$node" -p west
	eventually "the preselection did not move" looks_not 0000ff
	to_place
	eventually "the moved preselection has no colour" looks 0000ff
	zbspc node "$other" -t fullscreen -f
	to_place
	sleep 0.3
	eventually "the preselection is above a fullscreen window" looks_not 0000ff
	zbspc node "$other" -t floating
	eventually "the preselection is not back" looks 0000ff
	read -r left top <<<"$(tree | jq -r --argjson id "$other" '.. | select(.id? == $id and .client?).client.floatingRectangle | "\(.x) \(.y)"')"
	zbspc node "$other" -v $((x - left - 20)) $((y - top - 20))
	eventually "the preselection is above a floating window" looks_not 0000ff
	zbspc node "$other" -t tiled
	to_place
	eventually "the preselection is not back in the layout" looks 0000ff
	zbspc node "$node" -f
	zbspc wm -r
	eventually "the preselection did not survive a restart" looks 0000ff
	zbspc node "$node" -p cancel
	eventually "a cancelled preselection is still there" looks_not 0000ff

	# Rules, with a hidden window that is on whichever desktop is shown. The windows
	# that follow have wishes instead.
	zbspc rule -a dropdown sticky=on state=floating hidden=on
	[[ $(zbspc rule -l | tail -n 1) == "dropdown:*:* => sticky=on state=floating hidden=on" ]] || fail "the rule is not listed"
	before=$(tree | jq .focusedNodeId)
	"$window" --app-id dropdown 2>>"$dir/log" &
	eventually "the dropdown window did not open" windows $((count + 1))
	[[ $(tree | jq .focusedNodeId) == "$before" ]] || fail "a hidden window took the focus"
	zbspc desktop -f II
	zbspc scratchpad dropdown
	eventually "the dropdown window does not float in the middle" floats 0
	read -r x y <<<"$(focused_window | jq -r '.client.floatingRectangle | "\(.x) \(.y)"')"
	zbspc scratchpad dropdown
	hidden_one || fail "the dropdown window is not hidden"
	eventually "the dropdown window is still on screen" is_empty
	# A tiled window can be above one that floats.
	"$window" 2>>"$dir/log" &
	eventually "a window did not open on the second desktop" windows 2
	node=$(tree | jq .focusedNodeId)
	zbspc scratchpad dropdown
	eventually "the dropdown window is not above the others" floats 0
	zbspc node "$node" -f
	eventually "the dropdown window does not stay above the others" looks ff0000
	zbspc node "$node" -l above
	eventually "a window in the highest layer is below another" looks_not ff0000
	# Nor does a fullscreen window cover it, as river would do by itself.
	zbspc node any.sticky -t fullscreen
	zbspc node "$node" -f
	eventually "a fullscreen window covers one in a higher layer" on_top
	zbspc node any.sticky -f
	eventually "a window in the highest layer went away with the focus" on_top ff0000
	zbspc node any.sticky -t floating
	zbspc node "$node" -f
	zbspc node "$node" -l normal
	eventually "a window is still in the highest layer" looks ff0000
	zbspc node "$node" -c
	eventually "the window on the second desktop did not close" windows 1
	zbspc scratchpad dropdown
	hidden_one || fail "the dropdown window is not hidden again"
	zbspc scratchpad dropdown
	eventually "the dropdown window did not come back" floats 0
	! zbspc scratchpad missing 2>/dev/null || fail "a missing scratchpad is no error"
	zbspc node -c
	eventually "the dropdown window did not close" windows 0
	zbspc desktop -f I
	zbspc rule -r dropdown
	exec {windows}> >(target/debug/examples/windows)
	eventually "the windows with wishes did not open" windows $((count + 3))
	modes=$(tree | jq -r '.. | select(.client? != null) | "\(.client.className) \(.client.state)"' | grep -E '^(parent|dialog|fixed)' | sort | tr '\n' ' ')
	[[ $modes == "dialog floating fixed floating parent tiled " ]] || fail "wrong states: $modes"
	exec {windows}>&-
	eventually "the windows with wishes did not close" in_place 6

	before=$(tree | jq .focusedNodeId)
	zbspc node "$(id_of w1)" -f
	open_bar shared
	wtype -s 100 x
	eventually "the bar did not get the keyboard" typed 1
	# This starts a manage sequence, but does not move the focus.
	zbspc config split_ratio 0.5
	wtype -s 100 x
	eventually "the bar lost the keyboard" typed 2
	zbspc node "$(id_of w2)" -f
	keyboard after-bar
	typed 2 || fail "the bar and a window got the same keys"
	old=$(socket_id)
	zbspc wm -r
	eventually "zbspwm did not restart" replaced
	padding 30 || fail "the bar has no space after a restart"
	eventually "windows are below the bar after a restart" in_place 6
	exec {bar_input}>&-
	eventually "the space of the bar did not come back" padding 0
	eventually "the windows did not take the space of the bar" in_place 6
	open_bar shared
	wtype -s 100 x
	eventually "the bar did not get the keyboard again" typed 1
	zbspc node -f focused
	keyboard same-window
	exec {bar_input}>&-
	eventually "the bar did not close" padding 0
	open_bar shared
	# A click counts even on the window that would have the focus.
	read -r x y < <(focused_window | jq -r '"\(.rectangle.x + 40) \(.rectangle.y + 40)"')
	mouse "$x,$y" +left -left
	keyboard after-click
	exec {bar_input}>&-
	eventually "the bar did not close" padding 0
	open_bar exclusive
	zbspc node "$(id_of w1)" -f
	wtype -s 100 x
	eventually "the bar lost the keyboard to a window" typed 1
	exec {bar_input}>&-
	eventually "the bar did not close" padding 0
	keyboard without-bar
	zbspc node "$before" -f

	before=$(tree | jq .focusedNodeId)
	read -r w1 w2 w3 <<<"$(id_of w1) $(id_of w2) $(id_of w3)"
	mouse "$(corner_of "$w1" 40)" "$(corner_of "$w2" 40)" "$(corner_of "$w1" 40)"
	focused "$before" || fail "the pointer moved the focus without being asked to"
	zbspc config focus_follows_pointer true
	mouse "$(corner_of "$w2" 40)" "$(corner_of "$w1" 40)"
	eventually "the focus did not follow the pointer" focused "$w1"
	keyboard pointed
	# Now w2 comes to the pointer.
	zbspc node "$w1" -s "$w2"
	zbspc node "$w3" -f
	eventually "the windows were not swapped" in_place 6
	sleep 0.3
	focused "$w3" || fail "a window that came to the pointer took the focus"
	old=$(socket_id)
	zbspc wm -r
	eventually "zbspwm did not restart" replaced
	eventually "the windows are gone after a restart" in_place 6
	sleep 0.3
	focused "$w3" || fail "a restart gave the focus to the window below the pointer"
	from=$(corner_of "$w2" 40)
	to=$(corner_of "$w1" 40)
	old=$(places)
	hold "$from" +left "$to" -left
	eventually "the mouse did not swap two windows" swapped
	eventually "the swapped windows are not in place" in_place 6
	zbspc node "$w3" -t floating -f -v 60 60 -z right -100 0 -z bottom 0 -50
	IFS=, read -r x y <<<"$(jq -r '"\(.x + 50),\(.y + 50)"' <<<"$(place)")"
	goal=$(place | jq -c '.x += 30 | .y -= 20')
	old=$(place)
	saved=$(<"$state")
	end=$((x + 30)),$((y - 20))
	# Long enough for a slow machine to look at the file before the button goes up.
	rest=()
	for _ in {1..14}; do rest+=("$end"); done
	hold "$x,$y" +left "$((x + 10)),$((y - 5))" "${rest[@]}" -left "$((x + 90)),$y" &
	holding=$!
	eventually "the mouse does not move a floating window" dragged
	[[ $(<"$state") == "$saved" ]] || fail "the state is saved during a drag"
	wait "$holding"
	eventually "the mouse did not move a floating window" moved "$goal"
	eventually "the state is not saved after a drag" saved_again
	goal=$(place | jq -c '.x += 15 | .width -= 15 | .y += 25 | .height -= 25')
	hold "$((x + 30)),$((y - 20))" +right "$((x + 45)),$((y + 5))" -right
	eventually "the mouse did not resize a floating window" moved "$goal"
	# A hotkey has the middle button instead of the action that is the default, and
	# the button does not repeat.
	zbspc subscribe pointer_action >"$dir/actions" &
	listener=$!
	hold "$from" +middle "$to" -middle
	eventually "a mouse button did not run its hotkey" clicked clicked
	kill "$listener"
	[[ ! -s $dir/actions ]] || fail "the middle button also resized a window"
	zbspc node "$w3" -t tiled
	zbspc config focus_follows_pointer false
	zbspc node "$before" -f
	eventually "the windows are not back in the layout" in_place 6

	# Tabs share a place, below a strip with a part for each. Only one is on screen
	# and gets the keyboard.
	zbspc node "$w1" -f
	zbspc node --tab "$w2"
	eventually "the last tab is not the one on screen" tabs_look ff0000 00ff00
	keyboard last-tab
	zbspc node -f next.same_tabs.window
	focused "$w2" || fail "the next tab does not have the focus"
	eventually "the other tab is not on screen" tabs_look 00ff00 ff0000
	keyboard first-tab
	# The mouse chooses one on the strip, from another window too.
	read -r y left right <<<"$(tree | jq -r '.. | select(.tabbed?).rectangle | "\(.y + 3) \(.x + 20) \(.x + .width - 27)"')"
	zbspc node "$w3" -f
	mouse "$right,$y" +left -left
	eventually "a click did not choose a tab" focused "$w1"
	eventually "the clicked tab is not on screen" tabs_look ff0000 00ff00
	keyboard clicked-tab
	mouse "$left,$y" wheel:-1
	eventually "the wheel did not choose the tab before" focused "$w2"
	"$window" --app-id third-tab 2>>"$dir/log" &
	eventually "the window for a third tab did not open" windows 6
	third=$(id_of third-tab)
	zbspc node "$third" --tab "$w1"
	zbspc node "$w2" -f
	mouse "$left,$y" wheel:2
	eventually "two notches did not skip a tab" focused "$third"
	mouse "$left,$y" wheel:1 wheel:1
	eventually "the wheel did not go around" focused "$w1"
	zbspc node "$third" -c
	eventually "the third tab did not close" windows 5
	mouse "$left,$y" +left -left
	eventually "the first tab is not on screen again" tabs_look 00ff00 ff0000
	old=$(socket_id)
	zbspc wm -r
	eventually "zbspwm did not restart with tabs" replaced
	eventually "the tabs did not survive a restart" tabs_look 00ff00 ff0000
	keyboard same-tab
	zbspc node --untab
	eventually "the windows are not next to each other without tabs" in_place 6

	# Smoothly, windows are on their way first. One that gets smaller is cut off
	# until it arrives, and only then draws less.
	zbspc config animation_duration 1000
	zbspc node "$w1" -f
	eventually "no window is on its way" moves "$w1"
	eventually "the windows did not arrive" in_place 6
	zbspc config focus_follows_pointer true
	# Not for five seconds, since each takes two.
	for try in {1..5}; do
		! swaps || break
		((try < 5)) || fail "no window that the mouse swaps is on its way"
		eventually "the swapped windows did not arrive" in_place 6
	done
	eventually "the swapped windows did not arrive" in_place 6
	focused "$w1" || fail "a window that passed below the pointer took the focus"
	zbspc config focus_follows_pointer false
	# Without a duration they are there in the next picture.
	zbspc config animation_duration 0
	zbspc node @/ -r 0.5
	sleep 0.2
	in_place 6 || fail "the windows are still on their way"

	# Desktops slide next to each other. The mouse does not bring back the one that
	# leaves.
	zbspc desktop -f II
	"$window" --app-id blue --color 0000ff 2>>"$dir/log" &
	eventually "the blue window did not open" windows 1
	zbspc desktop -f I
	eventually "the first desktop is not on screen" in_place 6
	zbspc config desktop_animation_duration 1000
	zbspc config focus_follows_pointer true
	for try in {1..5}; do
		! slides II 1280 0 1280 || break
		((try < 5)) || fail "the desktops do not slide"
		sleep 1.2
		zbspc desktop -f I
		sleep 1.2
	done
	mouse 60,300 90,300 120,300
	on II || fail "the mouse brought the old desktop back"
	eventually "the second desktop did not arrive" in_place 6 2
	[[ $(class) == blue ]] || fail "the window that arrived does not have the focus"
	zbspc desktop -f I
	zbspc desktop -f II
	zbspc desktop -f I
	eventually "the desktop did not come back after turning around" in_place 6
	zbspc config focus_follows_pointer false
	zbspc config desktop_animation_duration 0
	zbspc node "$(zbspc query -N -n .window -d II)" -c

	# Not all zbspc commands change what a bar reads.
	zbspc desktop -f III
	all="OI:fII:fIII:LT oI:FII:fIII:LT OI:fII:fIII:LT oI:OII:fIII:LT OI:fII:fIII:LT "
	eventually "the bar has the wrong reports" reports "$all"
	wait "$bar" || fail "the bar did not end well"
}

# The start script learns what kind of start it is, and its rules are not doubled.
levels() { [[ $(tr '\n' ' ' <"$dir/levels") == "$1" && $(zbspc rule -l) == "from-bspwmrc:*:* => state=floating" ]]; }
# A new zbspwm has to find the same tree, focus and settings.
same_tree() { [[ $(tree) == "$before" ]]; }
crash() {
	old=$(socket_id)
	kill -9 "$(cat "$dir/pid")"
	"${meanwhile[@]}"
	(
		# Or the lock screen would stay for as long as zbspwm.
		[[ -z ${locker:-} ]] || exec {locker}>&-
		cd "$dir" && echo "$BASHPID" >pid && exec "$zbspwm" "$@" 2>>"$dir/log"
	) &
	eventually "zbspwm did not start after a crash" replaced
}
first() { grep -anm 1 "$1" "$dir/log" | cut -d: -f1; }
other_river() { echo another >"$state"; }

# Restarts and crashes, also on the lock screen.
test_restarts() {
	open_five
	open_floating
	levels "0 " || fail "bspwmrc did not run at each start"
	[[ $(cat "$dir/bspc") == "$dir/usr/lib/zbspwm/bin/bspc" ]] || fail "bspwmrc has another bspc"
	: >"$dir/levels"
	zbspc config window_gap 20
	zbspc node -f west
	before=$(tree)
	[[ $before == *'"identifier"'* ]] || fail "the tree has no identifiers"
	old=$(socket_id)
	# Both wait while zbspwm is frozen, so that the second comes before the restart.
	kill -STOP "$(cat "$dir/pid")"
	zbspc wm -r &
	restart=$!
	sleep 0.2
	zbspc node -c 2>/dev/null &
	late=$!
	sleep 0.2
	kill -CONT "$(cat "$dir/pid")"
	wait "$restart" || fail "the restart was refused"
	if wait "$late"; then fail "a command was accepted and lost by the restart"; fi
	eventually "zbspwm did not restart" replaced
	eventually "the layout did not survive a restart" same_tree
	eventually "bspwmrc did not run after a restart" levels "3 "
	wtype -M alt -k Return -m alt
	eventually "the hotkey did not survive a restart" windows 6
	zbspc node -c
	eventually "a window did not close after a restart" windows 5
	before=$(tree)
	meanwhile=(true)
	# River tells the free area just after the monitor. Nothing is laid out before.
	WAYLAND_DEBUG=client crash
	eventually "the layout did not survive a crash" same_tree
	[[ $(first non_exclusive_area) -lt $(first propose_dimensions) ]] || fail "the layout did not wait for the free area"
	eventually "bspwmrc did not run after a crash" levels "3 1 "
	eventually "the restored windows are not where the tree says" in_place 20

	# A start script that cannot run leaves the saved rules alone.
	chmod -x "$dir/config/zbspwm/bspwmrc"
	crash
	grep -q "cannot run '$dir/config/zbspwm/bspwmrc'" "$dir/log" || fail "nothing says that bspwmrc cannot run"
	levels "3 1 " || fail "the rules are gone without bspwmrc"
	# Without a home directory, there is no usual one, not even in the working directory.
	mkdir -p "$dir/.config/zbspwm" "$dir/.config/sxhkd"
	printf '#!/bin/sh\necho wrong >>"%s/levels"\n' "$dir" >"$dir/.config/zbspwm/bspwmrc"
	chmod +x "$dir/.config/zbspwm/bspwmrc"
	echo not_a_key_either >"$dir/.config/sxhkd/sxhkdrc"
	HOME='' XDG_CONFIG_HOME=.config crash
	levels "3 1 " || fail "a bspwmrc in the working directory ran"
	! grep -q not_a_key_either "$dir/log" || fail "a sxhkdrc in the working directory was read"
	# Another script is found from the working directory, and not in PATH.
	mkdir "$dir/bin"
	printf '#!/bin/sh\necho wrong >>"%s/levels"\n' "$dir" >"$dir/bin/other"
	sed 's/^echo "/&other /' "$dir/config/zbspwm/bspwmrc" >"$dir/other"
	chmod +x "$dir/bin/other" "$dir/other"
	PATH=$dir/bin:$PATH crash -c other
	eventually "zbspwm did not run the script after -c" levels "3 1 other 1 "

	# River does not say whether it locked meanwhile, so hotkeys wait for a click.
	count=$(tree | jq '[.. | select(.client? != null)] | length')
	wtype -M alt -k Return -m alt
	sleep 0.5
	windows "$count" || fail "the hotkey works while the session may be locked"
	target=$(tree | jq -r '.focusedNodeId as $f | first(.. | select(.client? != null and .id != $f))
		| "\(.id) \(.rectangle.x + 40) \(.rectangle.y + 40)"')
	read -r node x y <<<"$target"
	mouse "$x,$y" +left -left
	eventually "a click did not focus the window" focused "$node"
	wtype -M alt -k Return -m alt
	eventually "the hotkey did not come back after a click" windows $((count + 1))

	# On the lock screen that does not depend on the saved state, which is gone, too
	# long or not from this river.
	before=$(tree)
	count=$(all)
	cp "$state" "$dir/kept"
	lock
	for damage in "rm $state" "truncate -s 20M $state" other_river; do
		read -ra meanwhile <<<"$damage"
		crash
		wtype -M alt -k Return -m alt
		sleep 0.5
		all_windows "$count" || fail "the hotkey works on the lock screen after '$damage'"
	done
	unlock
	wtype -M alt -k Return -m alt
	eventually "the hotkey did not come back after the lock screen" all_windows $((count + 1))
	zbspc node -c
	eventually "the window from after the lock screen did not close" all_windows "$count"
	meanwhile=(cp "$dir/kept" "$state")
	crash
	meanwhile=(true)
	eventually "the kept layout did not come back" same_tree
	read -r x y <<<"$(focused_window | jq -r '.rectangle | "\(.x + 40) \(.y + 40)"')"
	mouse "$x,$y" +left -left

	# A layout can be kept in a file.
	before=$(tree)
	zbspc wm -d >"$dir/layout"
	zbspc node @/ -R 90
	[[ $(tree) != "$before" ]] || fail "the layout did not change"
	mkfifo "$dir/pipe"
	echo '{"name":"other"}' >"$dir/other"
	for file in layout "$dir/other" "$dir/missing" "$dir" "$dir/pipe" "$dir/levels"; do
		refused wm -l "$file" || fail "$file was loaded"
	done
	old=$(socket_id)
	zbspc wm -l "$dir/layout"
	eventually "zbspwm did not load a layout" replaced
	eventually "the layout from a file is another one" same_tree
	still_floating

	# Without any hotkeys, one opens the first terminal that there is.
	printf '#!/bin/sh\nexec "%s" --app-id terminal\n' "$window" >"$dir/bin/xdg-terminal-exec"
	chmod +x "$dir/bin/xdg-terminal-exec"
	PATH=$dir/bin:$PATH TERMINAL='' crash --sxhkdrc "$dir/missing"
	mouse 640,360 +left -left
	wtype -M alt -k Return -m alt
	eventually "no terminal opens without hotkeys" windows 2
	[[ $(class) == terminal ]] || fail "$(class) opened instead of a terminal"
}

refusals() { [[ $(wc -l <"$dir/crowd") == $((others + 20)) ]]; }
# A second monitor, to the right of the first and smaller.
monitors() { [[ $(zbspc query -M --names | tr '\n' ' ') == "$1" ]]; }
padding_on() { [[ $(zbspc query -T -m "$1" | jq .padding.top) == "$2" ]]; }
on_monitor() { [[ $(zbspc query -N -n .window -m "$1" | wc -l) == "$2" ]]; }
blue() { grim -t ppm "$dir/screen" && [[ $(at "$1" "$2") == 0000ff ]]; }
gone() { ! kill -0 "$river"; }

# Too many windows, stuck programs, events and several monitors.
test_monitors() {
	open_five
	open_floating
	count=4
	# More windows than fit. The rest have to close, and only they.
	zbspc desktop -f II
	exec {crowd}> >(target/debug/examples/crowd 520 >"$dir/crowd")
	others=$(all)
	eventually "there is not the most possible number of windows" all_windows 500
	eventually "the windows without room did not close" refusals
	all_windows 500 || fail "a window with room has closed"
	exec {crowd}>&-
	eventually "the many windows did not close" all_windows "$others"
	zbspc desktop -f I

	# This one is stuck, and ignores being asked to close.
	"$window" --app-id stubborn 2>>"$dir/log" &
	stubborn=$!
	eventually "the stubborn window did not open" windows $((count + 2))
	kill -STOP "$stubborn"
	zbspc node -c
	sleep 0.5
	windows $((count + 2)) || fail "a stuck program closed its window"
	zbspc node -g locked=on
	refused node -c || fail "a locked window was closed"
	zbspc node -k
	status=0
	wait "$stubborn" || status=$?
	stubborn=
	[[ $status == 137 ]] || fail "the stuck program was not killed, but ended with $status"
	eventually "the killed window is still there" windows $((count + 1))
	# The process that opened this one is gone, so there is nothing to kill.
	exec {launcher}> >(exec target/debug/examples/launcher)
	launched=$!
	eventually "the launched window did not open" windows $((count + 2))
	exec {launcher}>&-
	while kill -0 "$launched" 2>/dev/null; do sleep 0.05; done
	if zbspc node -k 2>"$dir/error"; then fail "a program that has ended was killed"; fi
	grep -q "already ended" "$dir/error" || fail "it does not say that the program has ended"
	windows $((count + 2)) || fail "the launched window is gone"
	zbspc node -c
	eventually "the launched window did not close" windows $((count + 1))

	for count in 4 3; do
		zbspc node -c
		eventually "a window did not close" windows "$count"
	done
	zbspc node @/ -c
	eventually "the windows below the root did not close" windows 0
	[[ $(tree | jq .root) == null ]] || fail "the tree is not empty"

	# Other events. The one who asked for two of them leaves by itself.
	zbspc subscribe -c 2 node_add node_remove pointer_action >"$dir/events" &
	listener=$!
	zbspc subscribe node_focus >"$dir/focus" &
	zbspc desktop -f I
	sleep 0.2
	"$window" --app-id heard 2>>"$dir/log" &
	eventually "the window to hear of did not open" windows 1
	id=$(printf '0x%08X' "$(id_of heard)")
	eventually "nothing tells that a window has opened" grep -q "^node_add .* $id$" "$dir/events"
	eventually "nothing tells that it has the focus" grep -q "^node_focus .* $id$" "$dir/focus"
	zbspc node -c
	eventually "nothing tells that a window has closed" grep -q "^node_remove .* $id$" "$dir/events"
	wait "$listener" || fail "the subscription did not end well"
	[[ $(wc -l <"$dir/events") == 2 ]] || fail "there were other events than two"

	monitors "HEADLESS-1 " || fail "the monitor has the wrong name"
	zbspc desktop -f I
	wlr-randr --output HEADLESS-2 --on --custom-mode 1000x600 --pos 1280,0
	eventually "the second monitor was not added" monitors "HEADLESS-1 HEADLESS-2 "
	zbspc monitor -f HEADLESS-2
	zbspc monitor -d IV V
	# Bars without a wish go where the focus is.
	exec {bar_input}> >(target/debug/examples/bar shared >"$dir/bar")
	eventually "the bar is not on the focused monitor" padding_on HEADLESS-2 30
	padding_on HEADLESS-1 0 || fail "the bar takes space from both monitors"
	exec {bar_input}>&-
	eventually "the bar did not leave the second monitor" padding_on HEADLESS-2 0
	"$window" --app-id there --color 0000ff 2>>"$dir/log" &
	eventually "the window did not open on the second monitor" windows 1
	on_monitor HEADLESS-2 1 || fail "the window is on the wrong monitor"
	eventually "the window is not where the tree says on the second monitor" in_place 6 2
	# What slides away from there does not cross the first monitor.
	zbspc desktop -f V
	"$window" 2>>"$dir/log" &
	eventually "the window on the other desktop did not open" windows 1
	zbspc config desktop_animation_duration 1000
	for try in {1..5}; do
		! slides IV 2280 1280 2280 || break
		((try < 5)) || fail "the desktops of the second monitor do not slide"
		sleep 1.2
		zbspc desktop -f V
		sleep 1.2
	done
	sleep 1.2
	zbspc desktop -f V
	sleep 0.15
	grim -t ppm "$dir/slide"
	if has_colour "$dir/slide" 0000ff 2280 0 1280; then fail "a window slides over the other monitor"; fi
	zbspc config desktop_animation_duration 0
	zbspc node -c
	eventually "the window on the other desktop did not close" windows 0
	zbspc desktop -f IV
	eventually "the window is not in its place after sliding" in_place 6 2
	zbspc node -t fullscreen
	eventually "the window does not fill the second monitor" blue 2275 595
	zbspc node -m HEADLESS-1 --follow
	eventually "the window does not fill the first monitor" blue 5 5
	eventually "the window is still on the second monitor" on_monitor HEADLESS-2 0
	zbspc node -m HEADLESS-2 --follow
	eventually "the window did not go back" blue 2275 595
	zbspc node -t tiled
	# Unplugged, its desktops wait on the other monitor. A restart does not forget.
	before=$(tree)
	wlr-randr --output HEADLESS-2 --off
	eventually "the second monitor is still there" monitors "HEADLESS-1 "
	eventually "the window did not come along" on_monitor HEADLESS-1 2
	old=$(socket_id)
	zbspc wm -r
	eventually "zbspwm did not restart with fewer monitors" replaced
	wlr-randr --output HEADLESS-2 --on --custom-mode 1000x600 --pos 1280,0
	eventually "the desktops did not go home" on_monitor HEADLESS-2 1
	zbspc desktop -f IV
	eventually "the window is not back in its place" same_tree
	eventually "the window is not on the second monitor" in_place 6 2
	old=$(socket_id)
	zbspc wm -r
	eventually "zbspwm did not restart with two monitors" replaced
	eventually "the layout did not survive with two monitors" same_tree
	zbspc node -c
	eventually "the window did not close" windows 0
	wlr-randr --output HEADLESS-2 --off
	eventually "the second monitor did not go" monitors "HEADLESS-1 "
	still_floating
}

"test_$part"
if [[ -n $screenshot ]]; then grim "$screenshot"; fi
zbspc quit
eventually "river did not exit" gone
eventually "the saved layout was not deleted" test ! -e "${BSPWM_SOCKET%.sock}.json"
if grep -iE 'panic|protocol error|invalid' "$dir/log"; then fail "errors in the log"; fi
echo "headless $part: ok"
