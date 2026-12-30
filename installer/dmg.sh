#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:-target/release/notarized}
app="$out/interlupe.app"
identity=$(sh ./signing-identity.sh)
profile=${MAC_NOTARY_PROFILE:-interlupe}
codesign --verify --deep --strict "$app"
xcrun stapler validate "$app"
work=$(mktemp -d "$out/.dmg.XXXXXX")
image="$work/interlupe.dmg"
mount="$work/mounted"
cleanup() {
    if [ -d "$mount" ]; then
        hdiutil detach "$mount" || return
    fi
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
swift dmg/layout.swift "$work"
uv run --no-project --python 3.11 --with dmgbuild==2.0.0 dmgbuild -s dmg/settings.py -D app="$app" \
    -D background="$work/window.png" interlupe "$image"
codesign --sign "$identity" --timestamp --identifier com.interlupe.installer.dmg "$image"
xcrun notarytool submit "$image" --keychain-profile "$profile" --wait --output-format plist > "$work/result.plist"
plutil -p "$work/result.plist"
if [ "$(plutil -extract status raw "$work/result.plist")" != Accepted ]; then
    xcrun notarytool log "$(plutil -extract id raw "$work/result.plist")" --keychain-profile "$profile" >&2
    exit 1
fi
xcrun stapler staple "$image"
xcrun stapler validate "$image"
codesign --verify --strict "$image"
spctl --assess --type open --context context:primary-signature --verbose=2 "$image"
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mount" "$image"
test "$(readlink "$mount/Applications")" = /Applications
test -f "$mount/.DS_Store"
test -f "$mount/.background.tiff"
codesign --verify --deep --strict "$mount/interlupe.app"
xcrun stapler validate "$mount/interlupe.app"
spctl --assess --type execute --verbose=2 "$mount/interlupe.app"
hdiutil detach "$mount"
mv -f "$image" "$out/interlupe.dmg"
shasum -a 256 "$out/interlupe.dmg"
