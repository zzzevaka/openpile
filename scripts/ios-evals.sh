#!/bin/zsh
# Tries the iPhone app's prompts with Apple's model on this Mac: ios-evals.sh [note…]
set -euo pipefail
ROOT="${0:A:h:h}"
cargo build -q --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-mobile
mkdir -p "$ROOT/target/evals"
swiftc -target arm64-apple-macos26.0 -import-objc-header "$ROOT/crates/mobile/include/putonstack.h" \
  "$ROOT"/ios/Evals/main.swift "$ROOT"/ios/App/{Core,AppleModel}.swift "$ROOT/ios/Shared/Inbox.swift" \
  "$ROOT/target/release/libputonstack_mobile.a" -o "$ROOT/target/evals/evals"
exec "$ROOT/target/evals/evals" "$@"
