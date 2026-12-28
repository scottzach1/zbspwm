#!/usr/bin/env bash
# What dev/demo/record.sh runs in its container. Every change comes from a hotkey that is
# pressed for real, and the bar names it.
set -euo pipefail

export XDG_RUNTIME_DIR=/tmp/run XDG_CONFIG_HOME=/tmp/config SHELL=/bin/bash
export PATH=/zbspwm/target/release:$PATH
mkdir -m 700 "$XDG_RUNTIME_DIR"
mkdir -p "$XDG_CONFIG_HOME"/{zbspwm,sxhkd,foot,waybar}
cd /zbspwm

cat >"$XDG_CONFIG_HOME/zbspwm/bspwmrc" <<'BSPWMRC'
#!/bin/sh
zbspc monitor -d 1 2 3
zbspc config window_gap 14
zbspc config border_width 3
zbspc config focused_border_color '#f0a35e'
zbspc config normal_border_color '#3a4160'
zbspc config active_border_color '#3a4160'
zbspc config presel_feedback_color '#5b6799'
zbspc config animation_duration 220
zbspc rule -a notes state=floating sticky=on
BSPWMRC
chmod +x "$XDG_CONFIG_HOME/zbspwm/bspwmrc"

cat >"$XDG_CONFIG_HOME/sxhkd/sxhkdrc" <<'SXHKDRC'
super + Return
	/tmp/terminal
super + {_,shift + }{h,j,k,l}
	zbspc node -{f,s} {west,south,north,east}
super + ctrl + {h,j,k,l}
	zbspc node -p {west,south,north,east}
super + e
	zbspc node --emphasis 2
super + b
	zbspc node @/ --balance
super + r
	zbspc node @/ --rotate 90
super + m
	zbspc desktop -l next
super + u
	zbspc scratchpad notes || /tmp/notes
super + w
	zbspc node -c
super + {1-3}
	zbspc desktop -f {1-3}
SXHKDRC

cat >"$XDG_CONFIG_HOME/foot/foot.ini" <<'FOOT'
font=JetBrains Mono:size=11
pad=10x8
[cursor]
style=beam
[colors-dark]
background=1a1e2e
foreground=d5daf0
FOOT

cat >"$XDG_CONFIG_HOME/waybar/config" <<'WAYBAR'
{ "layer": "top", "height": 34,
  "modules-left": ["custom/desktops"], "modules-right": ["custom/key"],
  "custom/desktops": { "exec": "/tmp/desktops", "format": "{}" },
  "custom/key": { "exec": "tail -n 1 -F /tmp/keys 2>/dev/null", "format": "{}" } }
WAYBAR
cat >"$XDG_CONFIG_HOME/waybar/style.css" <<'CSS'
* { font: 600 15px "JetBrains Mono"; min-height: 0; border: 0 }
window { background: #141826; color: #d5daf0 }
label { padding: 0 16px }
#custom-key { color: #f0a35e }
CSS

# The desktops as zbspwm reports them. The one on screen is in the colour of the focus.
cat >/tmp/desktops <<'DESKTOPS'
#!/bin/bash
zbspc subscribe report | while IFS=: read -ra parts; do
	line=
	for part in "${parts[@]}"; do
		case $part in
		[OF]*) line+="<span color='#f0a35e'>${part:1}</span>  " ;;
		o*) line+="${part:1}  " ;;
		f*) line+="<span color='#59617f'>${part:1}</span>  " ;;
		esac
	done
	echo "$line"
done
DESKTOPS
cat >/tmp/show <<'SHOW'
#!/bin/bash
cd /tmp/show.d
printf '\e[38;5;215m$\e[0m %s\n' "$1"
bash -c "$1"
printf '\e[38;5;215m$\e[0m '
exec sleep infinity
SHOW
# Each terminal shows something else.
cat >/tmp/terminal <<'TERMINAL'
#!/bin/bash
echo >>/tmp/count
case $(wc -l </tmp/count) in
1) what='bat -pp --color=always --theme=Nord tree.rs | head -60' ;;
2) what='tree -C --noreport crates' ;;
3) what='zbspc subscribe report' ;;
4) what='bat -pp --color=always --theme=Nord -l sh sxhkdrc' ;;
*) what='zbspc query -T -d | jq -C .root.splitType,.root.rectangle' ;;
esac
exec foot /tmp/show "$what"
TERMINAL
cat >/tmp/notes <<'NOTES'
#!/bin/bash
exec foot --app-id notes -W 46x9 /tmp/show 'head -n 7 bspwmrc'
NOTES
chmod +x /tmp/desktops /tmp/show /tmp/terminal /tmp/notes
mkdir /tmp/show.d
ln -s /zbspwm/crates /zbspwm/crates/core/src/tree.rs "$XDG_CONFIG_HOME/zbspwm/bspwmrc" "$XDG_CONFIG_HOME/sxhkd/sxhkdrc" /tmp/show.d
: >/tmp/keys

# A picture behind the windows, from one colour to another.
awk 'BEGIN { print "P3 128 72 255"; for (y = 0; y < 72; y++) for (x = 0; x < 128; x++) {
	t = (x / 127 + y / 71) / 2
	printf "%d %d %d\n", 34 + 62 * t, 42 + 26 * t, 78 + 34 * t } }' >/tmp/back.ppm

cat >/tmp/init <<'INIT'
#!/bin/sh
wlr-randr --output HEADLESS-1 --custom-mode 1280x720@60
echo "$WAYLAND_DISPLAY" >/tmp/display
exec zbspwm 2>/tmp/zbspwm.log
INIT
chmod +x /tmp/init
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 river -c /tmp/init 2>/tmp/river.log &
until [[ -s /tmp/display ]]; do sleep 0.05; done
WAYLAND_DISPLAY=$(cat /tmp/display)
export WAYLAND_DISPLAY BSPWM_SOCKET=$XDG_RUNTIME_DIR/zbspwm-$WAYLAND_DISPLAY.sock
until [[ -S $BSPWM_SOCKET ]]; do sleep 0.05; done
swaybg -i /tmp/back.ppm -m fill 2>/dev/null &
waybar >/tmp/waybar.log 2>&1 &
sleep 2.5

# press NAME SECONDS ARGUMENTS: names the hotkey in the bar, presses it, and waits.
press() {
	echo "$1" >>/tmp/keys
	sleep 0.15
	wtype -s 60 -M logo "${@:3}" -m logo
	sleep "$2"
}
wf-recorder -y -r 60 -c libx264rgb -p crf=0 -p preset=ultrafast -f /out/demo.mkv >/tmp/recorder.log 2>&1 &
recorder=$!
sleep 1
press 'super + Return' 1.3 -k Return
press 'super + Return' 1.3 -k Return
press 'super + Return' 1.3 -k Return
press 'super + h' 0.9 -k h
press 'super + shift + l' 1.2 -M shift -k l -m shift
press 'super + r' 1.3 -k r
press 'super + r' 1.0 -k r
press 'super + ctrl + j' 1.0 -M ctrl -k j -m ctrl
press 'super + Return' 1.4 -k Return
press 'super + e' 1.5 -k e
press 'super + b' 1.2 -k b
press 'super + u' 1.6 -k u
press 'super + u' 0.9 -k u
press 'super + m' 1.2 -k m
press 'super + m' 1.0 -k m
press 'super + 2' 1.0 -k 2
press 'super + 1' 1.0 -k 1
while [[ -n $(zbspc query -N -d -n .window.!hidden) ]]; do press 'super + w' 0.6 -k w; done
sleep 0.5
kill -INT "$recorder"
# It only ends with the next picture, and nothing moves any more.
while kill -0 "$recorder" 2>/dev/null; do
	echo ' ' >>/tmp/keys
	sleep 0.1
	echo >>/tmp/keys
	sleep 0.1
done
cp /tmp/*.log /out/
