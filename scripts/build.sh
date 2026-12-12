#!/bin/zsh
# Debug build of the app: target/debug/bundle/macos/Put On Stack.app.
set -euo pipefail
cd "${0:A:h:h}/app"
source ../scripts/signing.sh
export PATH="/usr/bin:$PATH" # a pip-installed xattr breaks bundling
npx tauri build --debug --bundles app
