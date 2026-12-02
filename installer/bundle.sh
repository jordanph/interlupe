#!/bin/sh
set -eu

cd "$(dirname "$0")"
if [ "$(uname -s)" != Darwin ]; then
    echo "Build the installer bundle on macOS." >&2
    exit 1
fi

cargo build --locked --release --target-dir target
package_id=$(cargo pkgid --locked)
version=${package_id##*@}
bundle_dir=target/release/bundle
mkdir -p "$bundle_dir"
staging=$(mktemp -d "$bundle_dir/.installer.XXXXXX")
trap 'rm -rf "$staging"' EXIT
trap 'exit 1' HUP INT TERM

name='Video Sync Installer'
bundle="$staging/$name.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources" "$staging/Installer.iconset"
cp target/release/video-sync-installer "$bundle/Contents/MacOS/"

cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$name</string>
    <key>CFBundleDisplayName</key><string>$name</string>
    <key>CFBundleIdentifier</key><string>com.videosync.sd-installer</string>
    <key>CFBundleExecutable</key><string>video-sync-installer</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleIconFile</key><string>Installer.icns</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

for size in 16 32 128 256 512; do
    double=$((size * 2))
    sips -z "$size" "$size" icons/icon.png \
        --out "$staging/Installer.iconset/icon_${size}x${size}.png" >/dev/null
    sips -z "$double" "$double" icons/icon.png \
        --out "$staging/Installer.iconset/icon_${size}x${size}@2x.png" >/dev/null
done

iconutil -c icns "$staging/Installer.iconset" -o "$bundle/Contents/Resources/Installer.icns"
plutil -lint "$bundle/Contents/Info.plist" >/dev/null
codesign --force --sign - "$bundle"

destination="$bundle_dir/$name.app"
rm -rf "$destination"
mv "$bundle" "$destination"
printf '%s\n' "$PWD/$destination"
