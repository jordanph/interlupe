#!/bin/sh
set -eu

common=$(dirname "$0")
board=$2
"$common/verify-target.sh" "$TARGET_DIR" "$board"
sh "$common/recovery.sh"
GENIMAGE_TMP="$BUILD_DIR/genimage-video-sync"
empty_root=$(mktemp -d)
trap 'rmdir "$empty_root"' EXIT
rm -rf "$GENIMAGE_TMP"
genimage --rootpath "$empty_root" --tmppath "$GENIMAGE_TMP" --inputpath "$BINARIES_DIR" \
    --outputpath "$BINARIES_DIR" --config "$common/../$board/genimage.cfg"

(
    cd "$BINARIES_DIR"
    sha256sum sdcard.img boot.vfat rootfs.ext4 data.ext4
) > "$BINARIES_DIR/SHA256SUMS"
awk '$2 == "sdcard.img" { print $1 }' "$BINARIES_DIR/SHA256SUMS" \
    > "$BINARIES_DIR/sdcard.img.provisioning.sha256"
