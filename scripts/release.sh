#!/bin/zsh
# Builds the DMG: target/mac/Put On Stack.dmg. release.sh [version]
# Not notarized: that needs a Developer ID certificate (paid Apple Developer Program).
set -euo pipefail
ROOT="${0:A:h:h}"
zsh "$ROOT/scripts/build.sh" "$@"
cd "$ROOT/target/mac"
rm -rf dmg "Put On Stack.dmg"
mkdir dmg
ditto "Put On Stack.app" "dmg/Put On Stack.app"
ln -s /Applications dmg/Applications
hdiutil create -quiet -volname "Put On Stack" -srcfolder dmg -format UDZO "Put On Stack.dmg"
rm -rf dmg

# Does it run? In a home directory of its own, so it touches nobody's notes.
home="$(mktemp -d)"
CFFIXED_USER_HOME="$home" "Put On Stack.app/Contents/MacOS/putonstack" > "$home/log" 2>&1 &
trap 'kill $! 2>/dev/null || true; rm -rf "$home"' EXIT
for i in {1..60}; do
  [[ -s "$home/Library/Application Support/Put On Stack/putonstack.sqlite" ]] && break
  sleep 0.5
done
sleep 3
kill -0 $! || { cat "$home/log"; exit 1; }
[[ -s "$home/Library/Application Support/Put On Stack/putonstack.sqlite" ]] || { echo "no database" >&2; exit 1; }
