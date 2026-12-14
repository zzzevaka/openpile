#!/bin/zsh
# Builds the DMG: target/mac/OpenPile.dmg. release.sh [version]
# Not notarized: that needs a Developer ID certificate (paid Apple Developer Program).
set -euo pipefail
ROOT="${0:A:h:h}"
zsh "$ROOT/scripts/build.sh" "$@"
cd "$ROOT/target/mac"
rm -rf dmg "OpenPile.dmg"
mkdir dmg
ditto "OpenPile.app" "dmg/OpenPile.app"
ln -s /Applications dmg/Applications
hdiutil create -quiet -volname "OpenPile" -srcfolder dmg -format UDZO "OpenPile.dmg"
rm -rf dmg

# Does it run? In a home directory of its own, so it touches nobody's notes.
home="$(mktemp -d)"
CFFIXED_USER_HOME="$home" "OpenPile.app/Contents/MacOS/openpile" > "$home/log" 2>&1 &
trap 'kill $! 2>/dev/null || true; rm -rf "$home"' EXIT
for i in {1..60}; do
  [[ -s "$home/Library/Application Support/Put On Stack/putonstack.sqlite" ]] && break
  sleep 0.5
done
sleep 3
kill -0 $! || { cat "$home/log"; exit 1; }
[[ -s "$home/Library/Application Support/Put On Stack/putonstack.sqlite" ]] || { echo "no database" >&2; exit 1; }
