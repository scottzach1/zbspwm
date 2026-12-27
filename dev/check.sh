#!/usr/bin/env bash
# Runs every check that CI runs, in parallel. Usage: dev/check.sh [BASE [CHECK]...]
# BASE is the commit or branch to compare commit messages with. Without a CHECK, it
# runs all of them.
# The checks are called through the list below.
# shellcheck disable=SC2329
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

base=${1:-origin/main}
tools=$(dev/tools.sh) || exit 1
PATH=$tools:$PATH
# Installs the toolchain first if needed, so parallel checks do not race to.
rustc --version >/dev/null || exit 1
logs=$(mktemp -d)
trap 'rm -r "$logs"' EXIT

code() {
	cargo clippy --quiet --all-targets --locked -- -D warnings &&
		cargo check --quiet --locked --manifest-path fuzz/Cargo.toml
}
tests() { cargo test --quiet --locked; }
format() { cargo fmt --check && cargo fmt --check --manifest-path fuzz/Cargo.toml; }
rules() { ast-grep test --skip-snapshot-tests && ast-grep scan; }
dependencies() {
	cargo-deny --locked --all-features check &&
		cargo-deny --config deny.toml --manifest-path fuzz/Cargo.toml --locked check
}
scripts() { shellcheck dev/*.sh dev/demo/*.sh packaging/*.sh dev/hooks/*; }
# Or a release would get no package.
versions() {
	local version
	version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
	grep -qx "pkgver=$version" packaging/PKGBUILD || {
		echo "Cargo.toml has version $version, but packaging/PKGBUILD another one"
		return 1
	}
}
workflows() { actionlint && zizmor --offline --quiet .github; }
# GitHub runs this in a container instead, see dev/headless.Dockerfile.
session() {
	if type river wtype wlr-randr grim jq &>/dev/null; then dev/headless.sh; else echo skip; fi
}
leaks() { gitleaks git --no-banner --redact --verbose .; }
# Asks the provider whether a suspected secret works, so it sends nothing
# unless it finds one.
live_secrets() { trufflehog git "file://$PWD" --results=verified --fail --no-update --log-level=0; }
commits() {
	local commit list
	list=$(git rev-list "$base..HEAD") || return 1
	for commit in $list; do
		git log -1 --format=%B "$commit" >"$logs/message" || return 1
		dev/hooks/commit-msg "$logs/message" || return 1
	done
}

all=(code tests format rules dependencies scripts versions workflows session leaks live_secrets commits)
checks=("${@:2}")
((${#checks[@]})) || checks=("${all[@]}")
for check in "${checks[@]}"; do
	[[ " ${all[*]} " == *" $check "* ]] || {
		echo "check: there is no check '$check', only ${all[*]}" >&2
		exit 1
	}
done
pids=()
for check in "${checks[@]}"; do
	"$check" >"$logs/$check" 2>&1 &
	pids+=("$!")
done
failed=0
for i in "${!checks[@]}"; do
	if wait "${pids[$i]}"; then
		if grep -qx skip "$logs/${checks[$i]}"; then echo "skip  ${checks[$i]}"; else echo "ok    ${checks[$i]}"; fi
	else
		failed=1
		echo "FAIL  ${checks[$i]}"
		sed 's/^/      /' "$logs/${checks[$i]}"
	fi
done
exit "$failed"
