#!/bin/zsh
# Builds llama-server and whisper-server from pinned sources into app/src-tauri/runtime.
# Run by Tauri before bundling; the result goes to Contents/Helpers.
# Each is one static program that needs nothing but macOS. Needs cmake and Xcode.
set -euo pipefail

ROOT="${0:A:h:h}"
OUT="$ROOT/app/src-tauri/runtime"
WORK="$ROOT/target/runtime" # sources and builds, reused by the next run
IDENTITY="${APPLE_SIGNING_IDENTITY:--}" # like Tauri: from the environment, else ad-hoc
TARGET="$(plutil -extract bundle.macOS.minimumSystemVersion raw "$ROOT/app/src-tauri/tauri.conf.json")"

# Commits, not tags: a tag can be moved.
LLAMA=1579b02545274244eb159d204218d8dfab37baf0   # v1.1.1
WHISPER=96ec4d9823e9d0211944172da35f9f29134af990 # v1.9.6

# fetch <name> <commit>: the source of that commit in $WORK/<name>.
fetch() {
  local dir="$WORK/$1"
  if [[ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" != "$2" ]]; then
    rm -rf "${dir:?}"
    git init -q "$dir"
    git -C "$dir" fetch -q --depth 1 "https://github.com/ggml-org/$1" "$2"
    git -C "$dir" -c advice.detachedHead=false checkout -q FETCH_HEAD
  fi
}

# build <name> <program> [cmake options]
build() {
  local dir="$WORK/$1" program="$2"
  shift 2
  # Not for this Mac's processor only (NATIVE), no libraries from Homebrew, and the
  # Metal shaders inside the program.
  cmake -S "$dir" -B "$dir/build" \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET="$TARGET" \
    -DCMAKE_IGNORE_PREFIX_PATH="/opt/homebrew;/usr/local" \
    -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DGGML_CCACHE=OFF \
    -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON "$@" > "$dir.log"
  cmake --build "$dir/build" --target "$program" -j "$(sysctl -n hw.ncpu)" >> "$dir.log" 2>&1 ||
    { tail -30 "$dir.log" >&2; exit 1; }
  cp "$dir/build/bin/$program" "$OUT/Helpers/$program"
}

rm -rf "${OUT:?}"
mkdir -p "$WORK" "$OUT/Helpers" "$OUT/licenses"
fetch llama.cpp "$LLAMA"
fetch whisper.cpp "$WHISPER"
build llama.cpp llama-server -DLLAMA_OPENSSL=OFF -DLLAMA_BUILD_UI=OFF -DLLAMA_USE_PREBUILT_UI=OFF -DLLAMA_BUILD_TESTS=OFF
build whisper.cpp whisper-server -DWHISPER_BUILD_TESTS=OFF -DWHISPER_SDL2=OFF
for name in llama.cpp whisper.cpp; do cp "$WORK/$name/LICENSE" "$OUT/licenses/$name.txt"; done
print "llama.cpp $LLAMA\nwhisper.cpp $WHISPER" > "$OUT/licenses/versions.txt"

# The hardened runtime is for the certificate only, as Tauri does it for the app.
sign_options=()
[[ "$IDENTITY" == "-" ]] || sign_options=(--options runtime)
for f in "$OUT"/Helpers/*; do
  strip -x "$f"
  codesign --force "${sign_options[@]}" --timestamp=none -s "$IDENTITY" "$f" 2>/dev/null || { echo "cannot sign $f" >&2; exit 1; }
  if otool -L "$f" | tail -n +2 | grep -vE "^\s+(/usr/lib/|/System/)"; then
    echo "$f needs a library that macOS does not have" >&2
    exit 1
  fi
  minos="$(otool -l "$f" | awk '/minos/ {print $2; exit}')"
  [[ "$minos" == "$TARGET" ]] || { echo "$f is built for macOS $minos, not $TARGET" >&2; exit 1; }
done
# Without the GPU everything would still work, only slowly and with loud fans.
if ! "$OUT/Helpers/llama-server" --list-devices 2>&1 | grep -q MTL; then
  echo "the bundled llama-server does not see the GPU" >&2
  exit 1
fi
echo "runtime: $(du -sh "$OUT" | cut -f1), macOS $TARGET and later"
