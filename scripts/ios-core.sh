#!/bin/zsh
# Run by Xcode: builds the Rust core (crates/mobile) for the platform being built.
set -euo pipefail

ROOT="${0:A:h:h}"
export PATH="$HOME/.cargo/bin:$PATH"
case "$PLATFORM_NAME" in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) echo "error: no core for $PLATFORM_NAME" >&2; exit 1 ;;
esac
rustup target list --installed | grep -qx "$target" || { echo "error: run: rustup target add $target" >&2; exit 1; }
# Xcode's SDKROOT is the iPhone's, but build scripts run on this Mac.
env -u SDKROOT IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" \
  cargo build --locked --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-mobile --target "$target"
mkdir -p "$DERIVED_FILE_DIR"
cp "$ROOT/target/$target/release/libputonstack_mobile.a" "$DERIVED_FILE_DIR/"
