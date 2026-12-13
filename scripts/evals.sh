#!/bin/zsh
# Tries the prompts on this Mac with Apple's model (macOS 26, Apple Intelligence).
# evals.sh [note…]: cards and reminders, for a person to judge
# evals.sh reminders [held-out]: how many of crates/prompts/evals/reminders.tsv it gets right
set -euo pipefail
ROOT="${0:A:h:h}"
cargo build -q --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-ffi
mkdir -p "$ROOT/target/evals"
swiftc -target arm64-apple-macos26.0 -import-objc-header "$ROOT/crates/ffi/include/putonstack.h" \
  "$ROOT"/app/Evals/main.swift "$ROOT"/app/App/{Core,AppleModel}.swift "$ROOT/app/Shared/Inbox.swift" \
  "$ROOT/target/release/libputonstack_ffi.a" -o "$ROOT/target/evals/evals"
if [[ "${1:-}" == reminders ]]; then
  exec cargo run -q --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-ffi --example reminders -- "$ROOT/target/evals/evals" "${@:2}"
fi
exec "$ROOT/target/evals/evals" "$@"
