#!/usr/bin/env bash
# Compare the sound of this working tree with another commit's (default: HEAD).
# Usage: scripts/parity.sh [base-commit] [limit-dBFS]
# Renders every non-VHS preset and a few VHS ones with `examples/render.rs` from both builds and
# prints the largest difference of each; fails when one passes the limit (default -120 dBFS).
set -euo pipefail
base="${1:-HEAD}"
limit="${2:--120}"
root="$(git rev-parse --show-toplevel)"
work="$root/target/parity"
rm -rf "$work/base-tree" "$work/base" "$work/head"
mkdir -p "$work"
git -C "$root" worktree add --detach "$work/base-tree" "$base" >/dev/null
trap 'git -C "$root" worktree remove --force "$work/base-tree" >/dev/null 2>&1 || true' EXIT
# the base may predate the render example: use this tree's
cp "$root/examples/render.rs" "$work/base-tree/examples/render.rs"
(cd "$work/base-tree" && CARGO_TARGET_DIR="$work/target-base" cargo run --release --quiet --example render -- "$work/base")
(cd "$root" && cargo run --release --quiet --example render -- "$work/head")
cd "$root" && cargo run --release --quiet --example render -- --compare "$work/base" "$work/head" --limit "$limit"
