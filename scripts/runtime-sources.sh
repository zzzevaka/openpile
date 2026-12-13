# Sourced by the build scripts: the pinned sources of the model runtimes.
# Needs SOURCES, the directory to keep them in.

# Commits, not tags: a tag can be moved.
LLAMA=1579b02545274244eb159d204218d8dfab37baf0   # v1.1.1
WHISPER=96ec4d9823e9d0211944172da35f9f29134af990 # v1.9.6

# fetch <name> <commit>: the source of that commit in $SOURCES/<name>.
fetch() {
  local dir="$SOURCES/$1"
  if [[ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" != "$2" ]]; then
    rm -rf "${dir:?}"
    git init -q "$dir"
    git -C "$dir" fetch -q --depth 1 "https://github.com/ggml-org/$1" "$2"
    git -C "$dir" -c advice.detachedHead=false checkout -q FETCH_HEAD
  fi
}
