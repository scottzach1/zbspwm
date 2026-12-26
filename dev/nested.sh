#!/usr/bin/env bash
# Runs zwm in river, in a window on the current desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --quiet --locked
unset BSPWM_SOCKET
exec river -c "exec '$PWD/target/debug/zwm'"
