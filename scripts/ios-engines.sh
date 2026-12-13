#!/bin/zsh
# Builds whisper.cpp for the iPhone app as ios/Frameworks/PosWhisper.xcframework.
# Needs cmake and Xcode. ios-engines.sh [device] [simulator]: only for these.
set -euo pipefail

ROOT="${0:A:h:h}"
SOURCES="$ROOT/target/runtime" # shared with bundle-runtime.sh
WORK="$ROOT/target/engines"
OUT="$ROOT/ios/Frameworks"
source "$ROOT/scripts/runtime-sources.sh"
fetch whisper.cpp "$WHISPER"

# engine <platform> <sdk> <compiler target>
engine() {
  local platform="$1" sdk="$2" target="$3" source="$SOURCES/whisper.cpp"
  local build="$WORK/$platform/whisper.cpp" fw="$WORK/$platform/PosWhisper.framework"
  mkdir -p "$WORK/$platform"
  cmake -S "$source" -B "$build" -DCMAKE_SYSTEM_NAME=iOS \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_SYSROOT="$sdk" -DCMAKE_OSX_DEPLOYMENT_TARGET=26.0 \
    -DCMAKE_IGNORE_PREFIX_PATH="/opt/homebrew;/usr/local" \
    -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DGGML_CCACHE=OFF -DGGML_BLAS=OFF \
    -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON \
    -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF -DWHISPER_BUILD_SERVER=OFF > "$build.log" 2>&1
  cmake --build "$build" -j "$(sysctl -n hw.ncpu)" >> "$build.log" 2>&1 || { tail -30 "$build.log" >&2; exit 1; }

  rm -rf "${fw:?}"
  mkdir -p "$fw/Headers" "$fw/Modules"
  cp "$ROOT/ios/Engines/engines.h" "$fw/Headers/"
  print 'framework module PosWhisper { header "engines.h" export * }' > "$fw/Modules/module.modulemap"
  print '_pos_*' > "$WORK/exports.txt"
  xcrun --sdk "$sdk" clang++ -target "$target" -std=c++17 -O2 -dynamiclib -fvisibility=hidden \
    -install_name "@rpath/PosWhisper.framework/PosWhisper" -exported_symbols_list "$WORK/exports.txt" \
    -I "$source/include" -I "$source/ggml/include" "$ROOT/ios/Engines/whisper_engine.cpp" \
    $(find "$build" -name '*.a') -framework Foundation -framework Metal -framework MetalKit -framework Accelerate \
    -o "$fw/PosWhisper"
  strip -x "$fw/PosWhisper"
  plutil -create xml1 "$fw/Info.plist"
  local key value
  for key value in CFBundleIdentifier app.putonstack.PosWhisper CFBundleName PosWhisper CFBundleExecutable PosWhisper \
    CFBundlePackageType FMWK CFBundleVersion 1 CFBundleShortVersionString 1.0 MinimumOSVersion 26.0; do
    plutil -insert "$key" -string "$value" "$fw/Info.plist"
  done
}

platforms=("$@")
(( $# )) || platforms=(device simulator)
frameworks=()
for platform in "${platforms[@]}"; do
  case "$platform" in
    device) engine device iphoneos arm64-apple-ios26.0 ;;
    simulator) engine simulator iphonesimulator arm64-apple-ios26.0-simulator ;;
    *) echo "unknown platform: $platform" >&2; exit 1 ;;
  esac
  frameworks+=(-framework "$WORK/$platform/PosWhisper.framework")
done
mkdir -p "$OUT"
rm -rf "${OUT:?}/PosWhisper.xcframework"
xcodebuild -create-xcframework "${frameworks[@]}" -output "$OUT/PosWhisper.xcframework"
