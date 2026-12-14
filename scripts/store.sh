#!/bin/zsh
# Builds both apps for the App Store. store.sh: to target/store-build. store.sh upload: also sends them to
# App Store Connect, with the account of Xcode.
# Needs app/Config/Local.xcconfig with a team and a container. The Mac app is in a sandbox there (STORE).
set -euo pipefail
ROOT="${0:A:h:h}"
OUT="$ROOT/target/store-build"
NUMBER="$(date -u +%y%m%d%H%M)" # higher with every build
[[ -d "$ROOT/app/Frameworks/PosWhisper.xcframework" ]] || zsh "$ROOT/scripts/whisper.sh"
zsh "$ROOT/scripts/speech-model.sh"
rm -rf "$OUT"
mkdir -p "$OUT"

archive() { # <scheme> <platform> [setting…]
  xcodebuild -quiet -allowProvisioningUpdates -project "$ROOT/app/OpenPile.xcodeproj" -scheme "$1" -configuration Release \
    -destination "generic/platform=$2" -derivedDataPath "$ROOT/target/xcode" -archivePath "$OUT/$2.xcarchive" \
    CURRENT_PROJECT_VERSION="$NUMBER" ICLOUD_ENVIRONMENT=Production "${@:3}" archive
}
archive OpenPile iOS
archive OpenPileMac macOS STORE=-Store 'SWIFT_ACTIVE_COMPILATION_CONDITIONS=STORE'
[[ "${1:-}" == upload ]] || exit 0

cat > "$OUT/options.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>destination</key><string>upload</string>
</dict></plist>
END
for platform in iOS macOS; do
  xcodebuild -allowProvisioningUpdates -exportArchive -archivePath "$OUT/$platform.xcarchive" -exportOptionsPlist "$OUT/options.plist"
done
