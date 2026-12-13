#!/bin/zsh
# Builds llama.cpp and whisper.cpp for the iPhone app as ios/Frameworks/PosLlama.xcframework
# and PosWhisper.xcframework. Needs cmake and Xcode. ios-engines.sh [device] [simulator]: only
# for these. ios-engines.sh mac: target/engines/mac/PosLlama.framework, for ios-evals.sh.
set -euo pipefail

ROOT="${0:A:h:h}"
SOURCES="$ROOT/target/runtime" # shared with bundle-runtime.sh
WORK="$ROOT/target/engines"
OUT="$ROOT/ios/Frameworks"
source "$ROOT/scripts/runtime-sources.sh"
fetch llama.cpp "$LLAMA"
fetch whisper.cpp "$WHISPER"

# engine <platform> <repository> <name> <source> [cmake options]
engine() {
  local platform="$1" repo="$2" name="$3" source="$4" sdk target system=(-DCMAKE_SYSTEM_NAME=iOS)
  shift 4
  case "$platform" in
    device) sdk=iphoneos target=arm64-apple-ios26.0 ;;
    simulator) sdk=iphonesimulator target=arm64-apple-ios26.0-simulator ;;
    mac) sdk=macosx target=arm64-apple-macos26.0 system=() ;;
    *) echo "unknown platform: $platform" >&2; exit 1 ;;
  esac
  local build="$WORK/$platform/$repo" fw="$WORK/$platform/$name.framework"
  mkdir -p "$WORK/$platform"
  # ggml's Metal class gets a name of its own, since both engines are in one process.
  cmake -S "$SOURCES/$repo" -B "$build" "${system[@]}" \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_SYSROOT="$sdk" -DCMAKE_OSX_DEPLOYMENT_TARGET=26.0 \
    -DCMAKE_IGNORE_PREFIX_PATH="/opt/homebrew;/usr/local" -DCMAKE_C_FLAGS="-DGGMLMetalClass=GGMLMetalClass$name" \
    -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DGGML_CCACHE=OFF -DGGML_BLAS=OFF \
    -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON "$@" > "$build.log" 2>&1
  cmake --build "$build" -j "$(sysctl -n hw.ncpu)" >> "$build.log" 2>&1 || { tail -30 "$build.log" >&2; exit 1; }

  rm -rf "${fw:?}"
  mkdir -p "$fw/Headers" "$fw/Modules"
  cp "$ROOT/ios/Engines/engines.h" "$fw/Headers/"
  print "framework module $name { header \"engines.h\" export * }" > "$fw/Modules/module.modulemap"
  print '_pos_*' > "$WORK/exports.txt"
  xcrun --sdk "$sdk" clang++ -target "$target" -std=c++17 -O2 -dynamiclib -fvisibility=hidden \
    -install_name "@rpath/$name.framework/$name" -exported_symbols_list "$WORK/exports.txt" \
    -I "$SOURCES/$repo/include" -I "$SOURCES/$repo/ggml/include" "$ROOT/ios/Engines/$source" \
    $(find "$build" -name '*.a') -framework Foundation -framework Metal -framework MetalKit -framework Accelerate \
    -o "$fw/$name"
  strip -x "$fw/$name"
  plutil -create xml1 "$fw/Info.plist"
  local key value
  for key value in CFBundleIdentifier "app.putonstack.$name" CFBundleName "$name" CFBundleExecutable "$name" \
    CFBundlePackageType FMWK CFBundleVersion 1 CFBundleShortVersionString 1.0 MinimumOSVersion 26.0; do
    plutil -insert "$key" -string "$value" "$fw/Info.plist"
  done
}

llama() {
  engine "$1" llama.cpp PosLlama llama_engine.cpp \
    -DLLAMA_BUILD_COMMON=OFF -DLLAMA_BUILD_TOOLS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_TESTS=OFF \
    -DLLAMA_BUILD_SERVER=OFF -DLLAMA_BUILD_APP=OFF -DLLAMA_BUILD_MTMD=OFF -DLLAMA_OPENSSL=OFF
}

whisper() {
  engine "$1" whisper.cpp PosWhisper whisper_engine.cpp \
    -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF -DWHISPER_BUILD_SERVER=OFF
}

if [[ "${1:-}" == mac ]]; then
  llama mac
  exit
fi
platforms=("$@")
(( $# )) || platforms=(device simulator)
mkdir -p "$OUT"
for name build in PosLlama llama PosWhisper whisper; do
  frameworks=()
  for platform in "${platforms[@]}"; do
    "$build" "$platform"
    frameworks+=(-framework "$WORK/$platform/$name.framework")
  done
  rm -rf "${OUT:?}/${name:?}.xcframework"
  xcodebuild -create-xcframework "${frameworks[@]}" -output "$OUT/$name.xcframework"
done
