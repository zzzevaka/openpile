#!/bin/zsh
# Builds whisper.cpp for the app as app/Frameworks/PosWhisper.xcframework.
# Needs cmake and Xcode. whisper.sh [device] [simulator] [mac]: only for these.
set -euo pipefail

# A commit, not a tag: a tag can be moved.
COMMIT=96ec4d9823e9d0211944172da35f9f29134af990 # v1.9.6

ROOT="${0:A:h:h}"
WORK="$ROOT/target/whisper"
SOURCE="$WORK/source"
OUT="$ROOT/app/Frameworks"
if [[ "$(git -C "$SOURCE" rev-parse HEAD 2>/dev/null)" != "$COMMIT" ]]; then
  rm -rf "${SOURCE:?}"
  git init -q "$SOURCE"
  git -C "$SOURCE" fetch -q --depth 1 https://github.com/ggml-org/whisper.cpp "$COMMIT"
  git -C "$SOURCE" -c advice.detachedHead=false checkout -q FETCH_HEAD
fi

# engine <platform> <sdk> <system> <compiler target> <info.plist key for the system version>
engine() {
  local platform="$1" sdk="$2" system="$3" target="$4" minimum="$5"
  local build="$WORK/$platform/build" fw="$WORK/$platform/PosWhisper.framework" content="$WORK/$platform/PosWhisper.framework"
  mkdir -p "$WORK/$platform"
  # Not for this Mac's processor only (NATIVE), no libraries from Homebrew, and the
  # Metal shaders inside the program.
  cmake -S "$SOURCE" -B "$build" -DCMAKE_SYSTEM_NAME="$system" \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_SYSROOT="$sdk" -DCMAKE_OSX_DEPLOYMENT_TARGET=26.0 \
    -DCMAKE_IGNORE_PREFIX_PATH="/opt/homebrew;/usr/local" \
    -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DGGML_CCACHE=OFF -DGGML_BLAS=OFF \
    -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON \
    -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF -DWHISPER_BUILD_SERVER=OFF > "$build.log" 2>&1
  # Half of the processors: somebody may be working on this Mac.
  cmake --build "$build" -j "$(($(sysctl -n hw.ncpu) / 2))" >> "$build.log" 2>&1 || { tail -30 "$build.log" >&2; exit 1; }

  rm -rf "${fw:?}"
  local info="$fw" install="@rpath/PosWhisper.framework/PosWhisper"
  if [[ "$platform" == mac ]]; then # frameworks have versions there
    content="$fw/Versions/A"
    info="$content/Resources"
    install="@rpath/PosWhisper.framework/Versions/A/PosWhisper"
    mkdir -p "$info"
    ln -s A "$fw/Versions/Current"
  fi
  mkdir -p "$content/Headers" "$content/Modules"
  cp "$ROOT/app/Engines/engines.h" "$content/Headers/"
  print 'framework module PosWhisper { header "engines.h" export * }' > "$content/Modules/module.modulemap"
  print '_pos_*' > "$WORK/exports.txt"
  xcrun --sdk "$sdk" clang++ -target "$target" -std=c++17 -O2 -dynamiclib -fvisibility=hidden \
    -install_name "$install" -exported_symbols_list "$WORK/exports.txt" \
    -I "$SOURCE/include" -I "$SOURCE/ggml/include" "$ROOT/app/Engines/whisper_engine.cpp" \
    $(find "$build" -name '*.a') -framework Foundation -framework Metal -framework MetalKit -framework Accelerate \
    -o "$content/PosWhisper"
  strip -x "$content/PosWhisper"
  plutil -create xml1 "$info/Info.plist"
  local key value
  for key value in CFBundleIdentifier app.putonstack.PosWhisper CFBundleName PosWhisper CFBundleExecutable PosWhisper \
    CFBundlePackageType FMWK CFBundleVersion 1 CFBundleShortVersionString 1.0 "$minimum" 26.0; do
    plutil -insert "$key" -string "$value" "$info/Info.plist"
  done
  [[ "$platform" == mac ]] && for key in PosWhisper Headers Modules Resources; do ln -s "Versions/Current/$key" "$fw/$key"; done
  return 0
}

platforms=("$@")
(( $# )) || platforms=(device simulator mac)
frameworks=()
for platform in "${platforms[@]}"; do
  case "$platform" in
    device) engine device iphoneos iOS arm64-apple-ios26.0 MinimumOSVersion ;;
    simulator) engine simulator iphonesimulator iOS arm64-apple-ios26.0-simulator MinimumOSVersion ;;
    mac) engine mac macosx Darwin arm64-apple-macos26.0 LSMinimumSystemVersion ;;
    *) echo "unknown platform: $platform" >&2; exit 1 ;;
  esac
  frameworks+=(-framework "$WORK/$platform/PosWhisper.framework")
done
mkdir -p "$OUT"
rm -rf "${OUT:?}/PosWhisper.xcframework"
xcodebuild -create-xcframework "${frameworks[@]}" -output "$OUT/PosWhisper.xcframework"
