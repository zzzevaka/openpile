#!/bin/zsh
# Collects llama-server and whisper-server with every library they need into
# app/src-tauri/runtime, so the app does not depend on Homebrew on the user's Mac.
# Run by Tauri before bundling; the result goes to Contents/Helpers.
# Source: the Homebrew formulas llama.cpp and whisper.cpp installed on the build machine.
set -euo pipefail

ROOT="${0:A:h:h}"
OUT="$ROOT/app/src-tauri/runtime"
BREW="$(brew --prefix)"
IDENTITY="${APPLE_SIGNING_IDENTITY:--}" # like Tauri: from the environment, else ad-hoc
# The hardened runtime loads only libraries of the same team, and an ad-hoc signature has none.
sign_options=()
[[ "$IDENTITY" == "-" ]] || sign_options=(--options runtime)

rm -rf "${OUT:?}"
mkdir -p "$OUT/Helpers" "$OUT/licenses"

typeset -A done_files
# Copies one Mach-O file and, recursively, its non-system libraries. Everything
# ends up in one directory and is found through @loader_path.
collect() {
  local src="$1" name="$2" dep base real
  [[ -n "${done_files[$name]:-}" ]] && return
  done_files[$name]=1
  local dst="$OUT/Helpers/$name"
  cp -L "$src" "$dst"
  chmod 755 "$dst"
  local -a args
  args=()
  for dep in ${(f)"$(otool -L "$src" | tail -n +2 | awk '{print $1}')"}; do
    base="${dep:t}"
    case "$dep" in
      /usr/lib/*|/System/*) continue ;;
      @rpath/*)
        real=""
        for d in "${src:A:h}" "${src:A:h}/../lib" "$BREW/opt/ggml/lib"; do
          [[ -e "$d/$base" ]] && { real="$d/$base"; break; }
        done
        [[ -n "$real" ]] || { echo "cannot find $dep, needed by $src" >&2; exit 1; } ;;
      *) real="$dep" ;;
    esac
    [[ "$base" == "$name" ]] && continue # the library's own id
    args+=(-change "$dep" "@loader_path/$base")
    collect "$real" "$base"
  done
  [[ "$name" == *.dylib ]] && args+=(-id "@loader_path/$name")
  # The signature is replaced below, so the warning about it is noise.
  (( ${#args} )) && install_name_tool "${args[@]}" "$dst" 2>/dev/null
  return 0
}

collect "$BREW/opt/llama.cpp/bin/llama-server" llama-server
collect "$BREW/opt/whisper.cpp/bin/whisper-server" whisper-server
# ggml loads its backends (Metal, CPU) at run time from the executable's directory.
for so in "$BREW"/opt/ggml/libexec/*.so; do collect "$so" "${so:t}"; done

# libggml has Homebrew's backend directory compiled in and looks there before the
# executable's directory. On a Mac with Homebrew's ggml it would pick that Metal
# library, macOS would refuse it (another signature), and everything would
# silently run on the CPU. Point the path at a directory that is always empty.
/usr/bin/python3 - "$OUT/Helpers/libggml.1.dylib" "$BREW/Cellar/ggml/" <<'PY'
import re, sys
path, prefix = sys.argv[1], sys.argv[2].encode()
data = open(path, "rb").read()
def blank(m):
    return b"/var/empty/".ljust(len(m.group(0)), b"x")  # same length: the size may be compiled in too
data, n = re.subn(re.escape(prefix) + rb"[^\0]*", blank, data)
if n == 0 or prefix in data:
    sys.exit("libggml: backend directory not found, check how ggml looks for backends")
open(path, "wb").write(data)
PY

for f in llama.cpp whisper.cpp ggml openssl@4 libomp; do
  cp "$BREW/opt/$f"/LICENSE* "$OUT/licenses/$f.txt"
done
brew list --versions llama.cpp whisper.cpp ggml openssl@4 libomp > "$OUT/licenses/versions.txt"

if otool -L "$OUT"/Helpers/* | grep -v ':$' | grep -E "$BREW|@rpath"; then
  echo "a library still points outside the bundle" >&2
  exit 1
fi
for f in "$OUT"/Helpers/*; do
  codesign --force "${sign_options[@]}" --timestamp=none -s "$IDENTITY" "$f" 2>/dev/null || { echo "cannot sign $f" >&2; exit 1; }
done
# Checked after signing, with Homebrew present: the case that goes wrong silently.
if ! "$OUT/Helpers/llama-server" --list-devices 2>&1 | grep -q MTL; then
  echo "the bundled llama-server does not see the GPU" >&2
  exit 1
fi
echo "runtime: $(ls "$OUT/Helpers" | wc -l | tr -d ' ') files, $(du -sh "$OUT" | cut -f1)"
