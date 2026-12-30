#!/bin/sh
# Called by bundle.sh with a freshly built interlupe.app.
set -eu
app=${1:?Supply the path to interlupe.app}
identity=$(sh "$(dirname "$0")/signing-identity.sh")
profile=${MAC_NOTARY_PROFILE:-interlupe}
out=$(dirname "$app")
work=$(mktemp -d "$out/.notary.XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM

test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = com.interlupe.installer
sign() {
    codesign --force --sign "$identity" --options runtime --timestamp "$1"
}
for tool in ffprobe mke2fs debugfs e2fsck; do
    sign "$app/Contents/MacOS/$tool"
done
sign "$app"
codesign --verify --deep --strict --verbose=2 "$app"

ditto -c -k --keepParent "$app" "$work/submission.zip"
xcrun notarytool submit "$work/submission.zip" --keychain-profile "$profile" \
    --wait --output-format plist > "$work/result.plist" || {
    cat "$work/result.plist" >&2
    exit 1
}
id=$(plutil -extract id raw "$work/result.plist")
status=$(plutil -extract status raw "$work/result.plist")
echo "Apple submission $id — $status"
if [ "$status" != Accepted ]; then
    xcrun notarytool log "$id" --keychain-profile "$profile" >&2
    exit 1
fi

xcrun stapler staple "$app"
ditto -c -k --keepParent "$app" "$work/interlupe.zip"
ditto -x -k "$work/interlupe.zip" "$work/check"
checked="$work/check/interlupe.app"
codesign --verify --deep --strict "$checked"
xcrun stapler validate "$checked"
spctl --assess --type execute --verbose=2 "$checked"
mv -f "$work/interlupe.zip" "$out/interlupe.zip"
shasum -a 256 "$out/interlupe.zip"
