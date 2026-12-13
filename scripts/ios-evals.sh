#!/bin/zsh
# Tries the iPhone app's prompts on this Mac with Apple's model (macOS 26, Apple Intelligence).
# ios-evals.sh [note…]: cards and reminders, for a person to judge
# ios-evals.sh reminders [held-out]: how many of crates/prompts/evals/reminders.tsv it gets right
set -euo pipefail
ROOT="${0:A:h:h}"
cargo build -q --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-mobile
mkdir -p "$ROOT/target/evals"
swiftc -target arm64-apple-macos26.0 -import-objc-header "$ROOT/crates/mobile/include/putonstack.h" \
  "$ROOT"/ios/Evals/main.swift "$ROOT"/ios/App/{Core,AppleModel}.swift "$ROOT/ios/Shared/Inbox.swift" \
  "$ROOT/target/release/libputonstack_mobile.a" -o "$ROOT/target/evals/evals"
if [[ "${1:-}" == reminders ]]; then
  exec cargo run -q --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-mobile --example reminders -- "$ROOT/target/evals/evals" "${@:2}"
fi
exec "$ROOT/target/evals/evals" "$@"
