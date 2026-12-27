#!/usr/bin/env bash
# Feeds damaged input to what reads commands, sxhkdrc and the saved state.
# Usage: dev/fuzz.sh [SECONDS] [TARGET]... What it learns stays in fuzz/corpus,
# and input that breaks something in fuzz/artifacts.
set -euo pipefail
cd "$(dirname "$0")/.."

toolchain=nightly-2026-02-28
seconds=${1:-60}
[[ $seconds =~ ^[1-9][0-9]*$ ]] || {
	echo "fuzz: '$seconds' is not a number of seconds" >&2
	exit 1
}
targets=("${@:2}")
[[ ${#targets[@]} -gt 0 ]] || targets=(commands hotkeys saved)
tools=$(dev/tools.sh)
PATH=$tools:$PATH
grep -q "^$toolchain" <<<"$(rustup toolchain list)" || rustup toolchain install "$toolchain" --profile minimal

# The tool would build for musl like itself, which has no sanitizer.
fuzz() { cargo "+$toolchain" fuzz "$1" --target x86_64-unknown-linux-gnu "${@:2}"; }
fuzz build
logs=$(mktemp -d)
trap 'rm -r "$logs"' EXIT
# Every word that the parsers know, the events of the script and the media keys.
{
	grep -ohE '"[][A-Za-z0-9_@/^.~=:*+-]+"' crates/{core,hotkeys}/src/*.rs
	grep -ohE '"[a-z]+"' fuzz/fuzz_targets/session/mod.rs | sed 's/^"/"! /'
	grep -oE '^XF86\w+' crates/hotkeys/src/keysyms.txt | sed 's/.*/"&"/'
} | sort -u >"$logs/words"
# Whole commands from the tests to start with, since words alone rarely make one.
mkdir "$logs/seeds"
grep -rohE '"(node|desktop|monitor|config|rule|query|wm|scratchpad) [^"{}]+"' crates/core/tests |
	tr -d '"' | sort -u | split -l 1 - "$logs/seeds/"

pids=()
for target in "${targets[@]}"; do
	corpus=("fuzz/corpus/$target")
	[[ $target != commands ]] || corpus+=("$logs/seeds")
	mkdir -p "${corpus[0]}"
	fuzz run "$target" "${corpus[@]}" -- -max_total_time="$seconds" -dict="$logs/words" -max_len=2048 -timeout=5 \
		&>"$logs/$target" &
	pids+=("$!")
done
failed=0
for i in "${!targets[@]}"; do
	if wait "${pids[$i]}"; then
		echo "ok    ${targets[$i]}: $(tail -n 1 "$logs/${targets[$i]}")"
	else
		failed=1
		echo "FAIL  ${targets[$i]}"
		tail -n 60 "$logs/${targets[$i]}"
	fi
done
exit "$failed"
