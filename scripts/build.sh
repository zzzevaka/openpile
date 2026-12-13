#!/bin/zsh
# Builds the Mac app: target/mac/Put On Stack.app. build.sh [version]
# Signed with the certificate of app/Config/Local.xcconfig, so that macOS keeps the granted
# permissions between builds. Without one the signature is ad-hoc, as on GitHub.
set -euo pipefail
ROOT="${0:A:h:h}"
[[ -d "$ROOT/app/Frameworks/PosWhisper.xcframework/macos-arm64" ]] || zsh "$ROOT/scripts/whisper.sh"
zsh "$ROOT/scripts/speech-model.sh"
# Keep the build machine's home directory out of the binary.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
settings=()
[[ -n "${1:-}" ]] && settings+=("MARKETING_VERSION=$1")
# The hardened runtime would not load the app's own framework without a team.
[[ -f "$ROOT/app/Config/Local.xcconfig" ]] || settings+=(CODE_SIGN_IDENTITY=- ENABLE_HARDENED_RUNTIME=NO)
xcodebuild -quiet -project "$ROOT/app/PutOnStack.xcodeproj" -scheme PutOnStackMac -configuration Release \
  -destination 'generic/platform=macOS' -derivedDataPath "$ROOT/target/xcode" "${settings[@]}" build
mkdir -p "$ROOT/target/mac"
rm -rf "$ROOT/target/mac/Put On Stack.app"
ditto "$ROOT/target/xcode/Build/Products/Release/Put On Stack.app" "$ROOT/target/mac/Put On Stack.app"
codesign --verify --deep --strict "$ROOT/target/mac/Put On Stack.app"
