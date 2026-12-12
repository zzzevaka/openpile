#!/bin/zsh
# Builds the DMG: target/release/bundle/dmg.
# Not notarized: that needs a Developer ID certificate (paid Apple Developer Program).
set -euo pipefail
cd "${0:A:h:h}/app"
export PATH="/usr/bin:$PATH" # a pip-installed xattr breaks bundling
export CI=true               # no Finder scripting for the DMG window
# Keep the build machine's home directory out of the binary.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
npx tauri build --bundles app,dmg
