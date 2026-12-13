#!/bin/zsh
# Tries the iPhone app's prompts on this Mac (macOS 26, Apple Intelligence) with Apple's model and, in
# Russian, with Qwen: the one of the Mac app, or the file in $QWEN.
# ios-evals.sh [note…]: cards and reminders, for a person to judge
# ios-evals.sh reminders: how many of crates/prompts/evals/reminders.tsv it gets right
set -euo pipefail
ROOT="${0:A:h:h}"
cargo build -q --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-mobile
mkdir -p "$ROOT/target/evals"
ENGINES="$ROOT/target/engines/mac"
[[ -d "$ENGINES/PosLlama.framework" ]] || zsh "$ROOT/scripts/ios-engines.sh" mac
swiftc -target arm64-apple-macos26.0 -import-objc-header "$ROOT/crates/mobile/include/putonstack.h" \
  "$ROOT"/ios/Evals/main.swift "$ROOT"/ios/App/{Core,AppleModel,Qwen}.swift "$ROOT/ios/Shared/Inbox.swift" \
  -F "$ENGINES" -framework PosLlama -Xlinker -rpath -Xlinker "$ENGINES" \
  "$ROOT/target/release/libputonstack_mobile.a" -o "$ROOT/target/evals/evals"
if [[ "${1:-}" == reminders ]]; then
  exec cargo run -q --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-mobile --example reminders -- "$ROOT/target/evals/evals"
fi
exec "$ROOT/target/evals/evals" "$@"
