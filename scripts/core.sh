#!/bin/zsh
# Run by Xcode: builds the Rust core (crates/ffi) for the platform being built.
set -euo pipefail

ROOT="${0:A:h:h}"
export PATH="$HOME/.cargo/bin:$PATH"
case "$PLATFORM_NAME" in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  macosx) target=aarch64-apple-darwin ;;
  *) echo "error: no core for $PLATFORM_NAME" >&2; exit 1 ;;
esac
rustup target list --installed | grep -qx "$target" || { echo "error: run: rustup target add $target" >&2; exit 1; }
# Build scripts run on this Mac, also when Xcode's SDKROOT is the iPhone's.
export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
[[ "$PLATFORM_NAME" == macosx ]] || unset SDKROOT
IPHONEOS_DEPLOYMENT_TARGET=26.0 MACOSX_DEPLOYMENT_TARGET=26.0 \
  cargo build --locked --release --manifest-path "$ROOT/Cargo.toml" -p putonstack-ffi --target "$target"
mkdir -p "$DERIVED_FILE_DIR"
cp "$ROOT/target/$target/release/libputonstack_ffi.a" "$DERIVED_FILE_DIR/"
