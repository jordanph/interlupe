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

verify_archive() {
    printf '%s  %s\n' "$1" "$2" | shasum -a 256 --check --status
}
fetch_source() (
    archive="target/$1.tar.xz"
    if [ ! -f "$archive" ] || ! verify_archive "$2" "$archive"; then
        download="$staging/$1.tar.xz"
        curl --fail --location --silent --show-error --retry 2 "$3" --output "$download"
        if ! verify_archive "$2" "$download"; then
            echo "$1 source checksum mismatch." >&2
            exit 1
        fi
        mv -f "$download" "$archive"
    fi
    printf '%s\n' "$archive"
)

ffmpeg=ffmpeg-8.1.4
ffmpeg_archive=$(fetch_source "$ffmpeg" \
    8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac \
    "https://ffmpeg.org/releases/$ffmpeg.tar.xz")
echo "Building bundled ffprobe…" >&2
tar -xf "$ffmpeg_archive" -C "$staging"
sh ./build-ffprobe.sh "$staging/$ffmpeg"
install -m 755 "$staging/$ffmpeg/ffprobe" "$bundle/Contents/MacOS/ffprobe"
ffmpeg_resources="$bundle/Contents/Resources/FFmpeg"
mkdir -p "$ffmpeg_resources"
cp "$ffmpeg_archive" build-ffprobe.sh "$staging/$ffmpeg/COPYING.LGPLv2.1" "$ffmpeg_resources/"

e2fsprogs_version=1.47.4
e2fsprogs="e2fsprogs-$e2fsprogs_version"
e2fsprogs_archive=$(fetch_source "$e2fsprogs" \
    fd5bf388cbdbe006a3d3b318d983b2948382440acc85a87f1e7d108653e8db0b \
    "https://www.kernel.org/pub/linux/kernel/people/tytso/e2fsprogs/v$e2fsprogs_version/$e2fsprogs.tar.xz")
echo "Building bundled ext4 tools…" >&2
tar -xf "$e2fsprogs_archive" -C "$staging"
e2fsprogs_source="$staging/$e2fsprogs"
sh ./build-e2fsprogs.sh "$e2fsprogs_source"
install -m 755 "$e2fsprogs_source/misc/mke2fs" "$e2fsprogs_source/debugfs/debugfs" \
    "$e2fsprogs_source/e2fsck/e2fsck" "$bundle/Contents/MacOS/"
e2fsprogs_resources="$bundle/Contents/Resources/E2fsprogs"
mkdir -p "$e2fsprogs_resources"
cp "$e2fsprogs_archive" build-e2fsprogs.sh "$e2fsprogs_source/NOTICE" "$e2fsprogs_resources/"

for tool in ffprobe mke2fs debugfs e2fsck; do
    codesign --force --sign - "$bundle/Contents/MacOS/$tool"
done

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
    <key>NSRemovableVolumesUsageDescription</key><string>Write and verify the selected player image on your SD card.</string>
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
codesign --verify --deep --strict "$bundle"

destination="$bundle_dir/$name.app"
rm -rf "$destination"
mv "$bundle" "$destination"
printf '%s\n' "$PWD/$destination"
