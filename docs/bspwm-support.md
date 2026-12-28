# What works from bspwm

This goes through the manual of bspwm 0.9.12. Most of it works, and is tested
against recordings of the real one. What "works" but not quite the same way is in
[differences.md](differences.md).

| | |
|---|---|
| ✅ | Works |
| 🟡 | Works in part, or in another way |
| ❌ | Could be built, but isn't |
| 🚫 | Not possible or without a meaning on river or Wayland |

## Selectors

| Feature | | Notes |
|---|---|---|
| `REFERENCE#`, `.modifier`, `.!modifier` | ✅ | |
| Node: directions, `next`, `prev`, `any`, `first_ancestor`, `last`, `newest`, `older`, `newer`, `focused`, `biggest`, `smallest`, ids | ✅ | Ids are not those of X windows |
| Node: paths such as `@/`, `@parent`, `@brother`, `@/1/2`, `@DESKTOP:/` | ✅ | |
| Node modifiers: `focused`, `active`, `automatic`, `local`, `leaf`, `window`, states, flags, layers, `horizontal`, `vertical`, `same_class`, `descendant_of`, `ancestor_of` | ✅ | |
| Desktop: `next`, `prev`, `any`, `last`, `newest`, `older`, `newer`, `focused`, `^n`, `MONITOR:…`, `%name`, names, ids | ✅ | |
| Desktop modifiers | ✅ | |
| Monitor: directions, `next`, `prev`, `any`, `last`, `newest`, `older`, `newer`, `focused`, `^n`, names, ids | ✅ | |
| Monitor: `primary` | 🟡 | Wayland has no primary monitor, so it's the first one |
| Monitor modifiers | ✅ | |
| `pointed` | 🚫 | River doesn't always say where the pointer is |
| `urgent` | 🚫 | Accepted, but river doesn't say when a window wants attention, so nothing ever is |

## `zbspc` itself

It does what `bspc` does. In programs that zbspwm starts, `bspc` is another name for it.
The one from bspwm works too, but without `$BSPWM_SOCKET` only `zbspc` finds the session.

## `zbspc node`

| Command | | Notes |
|---|---|---|
| `--focus`, `--activate` | ✅ | |
| `--to-desktop`, `--to-monitor`, `--to-node`, `--swap`, with `--follow` | ✅ | |
| `--presel-dir`, `--presel-ratio` | ✅ | |
| `--move`, `--resize` | ✅ | |
| `--type`, `--ratio`, `--rotate`, `--flip`, `--equalize`, `--balance`, `--circulate` | ✅ | |
| `--state` | ✅ | |
| `--flag` | ✅ | `hidden`, `sticky`, `private`, `locked` and `marked` |
| `--layer` | ✅ | |
| `--insert-receptacle` | ✅ | |
| `--close` | ✅ | |
| `--kill` | 🟡 | River can't do it, so zbspwm kills the process |

## `zbspc desktop`

| Command | | Notes |
|---|---|---|
| `--focus`, `--activate`, `--to-monitor`, `--swap`, `--layout`, `--rename`, `--bubble`, `--remove` | ✅ | |

## `zbspc monitor`

| Command | | Notes |
|---|---|---|
| `--focus`, `--swap`, `--add-desktops`, `--reorder-desktops`, `--reset-desktops`, `--rename` | ✅ | |
| `--rectangle`, `--remove` | 🚫 | Monitors belong to river. Use kanshi or `wlr-randr` |

## `zbspc query`

| Command | | Notes |
|---|---|---|
| `--nodes`, `--desktops`, `--monitors`, with `--node`, `--desktop`, `--monitor`, `--names` | ✅ | |
| `--tree` | ✅ | The same JSON |

## `zbspc rule`

| Feature | | Notes |
|---|---|---|
| `--add`, `--one-shot`, `--remove`, `--list` | ✅ | |
| Matching `class:instance:name` | 🟡 | Wayland has one app id, which stands for both class and instance |
| `monitor`, `desktop`, `node`, `state`, `layer`, `split_dir`, `split_ratio`, `rectangle` | ✅ | |
| `hidden`, `sticky`, `private`, `locked`, `marked`, `center`, `follow`, `focus`, `border` | ✅ | |
| `manage` | ❌ | Accepted without an effect. Bars and launchers aren't windows on Wayland, which leaves little need for it |
| `honor_size_hints` | ❌ | Accepted without an effect. River tells the smallest and largest size, which floating windows always respect |

## `zbspc wm` and others

| Command | | Notes |
|---|---|---|
| `wm --get-status`, `--record-history`, `--restart` | ✅ | |
| `wm --dump-state`, `--load-state` | 🟡 | The format is zbspwm's own, and the file needs an absolute path |
| `wm --add-monitor`, `--reorder-monitors`, `--adopt-orphans` | 🚫 | Monitors and windows come from river |
| `config`, with `-m`, `-d` and `-n` | ✅ | |
| `subscribe`, with `--count` | ✅ | |
| `subscribe --fifo` | ❌ | `zbspc subscribe >FILE` does the same |
| `quit` | 🟡 | `quit STATUS` is an error |
| `zbspc --print-socket-path`, `$BSPWM_SOCKET` | ✅ | |
| `bspwm -c FILE` | ✅ | As `zbspwm -c FILE` |
| `bspwm -v` | ✅ | Also as `zbspwm --version`, and with the commit |
| `bspwm -h` | ❌ | |

## Settings

Any that are ❌ or 🚫 are an error, so an old `bspwmrc` that sets one prints a
message and goes on.

| Setting | | Notes |
|---|---|---|
| `normal_border_color`, `active_border_color`, `focused_border_color`, `presel_feedback_color` | ✅ | |
| `border_width`, `window_gap`, `top_padding` and the other three sides | ✅ | |
| `split_ratio`, `automatic_scheme`, `initial_polarity`, `removal_adjustment` | ✅ | |
| `presel_feedback`, `status_prefix`, `directional_focus_tightness`, `center_pseudo_tiled` | ✅ | |
| `borderless_monocle`, `gapless_monocle`, `single_monocle`, `borderless_singleton`, `top_monocle_padding` and the other three sides | ✅ | |
| `focus_follows_pointer` | ✅ | |
| `pointer_modifier` | 🟡 | Not `lock` or `mod2` |
| `pointer_action1` to `3` | ✅ | |
| `click_to_focus` | 🟡 | `any` or `none`. River doesn't say which button it was |
| `external_rules_command` | ❌ | A script that reads `zbspc subscribe node_add` can move windows once they are open |
| `pointer_follows_focus`, `pointer_follows_monitor` | ❌ | |
| `ignore_ewmh_fullscreen` | ❌ | |
| `honor_size_hints` | ❌ | See the rule above, which is not an error |
| `swallow_first_click`, `pointer_motion_interval` | 🚫 | River passes on clicks and movement by itself |
| `ignore_ewmh_focus`, `ignore_ewmh_struts`, `mapping_events_count` | 🚫 | They are about X11 |
| `remove_disabled_monitors`, `remove_unplugged_monitors`, `merge_overlapping_monitors` | 🚫 | Monitors belong to river. Desktops of an unplugged one wait on another and go home later |

## Events

| Event | | Notes |
|---|---|---|
| `report` | ✅ | Never `U` or `u`, which are for urgent desktops |
| All `monitor_…`, `desktop_…` and `node_…` events | ✅ | Each once, where bspwm repeats some |
| `pointer_action` | ✅ | |

## `sxhkdrc`

zbspwm reads it itself, so sxhkd doesn't run.

| Feature | | Notes |
|---|---|---|
| Keys and modifiers, `{a,b}` and `{1-9}`, `_`, comments, long lines | ✅ | |
| Chains with `;` and `:`, commands that take turns | ✅ | |
| `@key`, on release | ✅ | |
| Mouse buttons 1, 2, 3, 8 and 9 | ✅ | The first three need a modifier, except later in a chain |
| Mouse wheel, as `button4` to `button7` | 🚫 | |
| `any`, `lock`, `mod2` | 🚫 | |
| `~key`, which the window gets too | 🟡 | The command runs, but the window gets nothing. `~button1` to `~button3` alone are refused |
| `;command`, which sxhkd waits for | 🟡 | Runs without waiting |
| Reloading | 🟡 | `zbspc wm -r` instead of a signal |

## Not in bspwm

- Tabs: `node --tab`, `node --untab`, the flag `tabbed`, the
  modifier `.same_tabs` and the setting `tab_height`
- `node --emphasis 2`, which balances with one window counting for two
- `query --placements`, which tells where the windows on screen are, and which is above
- `scratchpad NAME`, to show and hide a window
- `zbspc wm --log debug`, to [find problems](../README.md#when-something-goes-wrong)
- `animation_duration 150`, to move windows smoothly, in milliseconds
- `desktop_animation_duration 300`, to slide from one desktop to the next
- `lone_window_max_width`, so that one window doesn't fill a very wide monitor
- The layout survives when zbspwm crashes
