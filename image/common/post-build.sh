#!/bin/sh
set -eu

target=$1
case "$2" in
    zero2w) disk_signature=5653594e ;;
    *) echo "Unknown image board: $2" >&2; exit 2 ;;
esac
install -d "$target/data"
printf '%s\n' "${VIDEO_SYNC_IMAGE_PUBLIC_KEY:-}" > "$target/etc/ota-key"
printf '%s\n' "${VIDEO_SYNC_RELEASE:-0.2.0}" > "$target/etc/ota-version"
cp "$(dirname "$0")/../$2/config.txt" "$(dirname "$0")/../$2/cmdline.txt" "$BINARIES_DIR/rpi-firmware/"
cp "$target/usr/bin/video-sync" "$BINARIES_DIR/player.bin"
# Changes to the immutable boot stack require a fresh card.
(cd "$BINARIES_DIR"; sha256sum zImage bcm2710-rpi-zero-2-w.dtb rpi-firmware/bootcode.bin rpi-firmware/start.elf rpi-firmware/fixup.dat rpi-firmware/config.txt rpi-firmware/cmdline.txt rpi-firmware/overlays/disable-bt.dtbo rpi-firmware/overlays/vc4-kms-v3d.dtbo) > "$BINARIES_DIR/boot-inputs"
cat "$BINARIES_DIR/boot-inputs" "$(dirname "$0")/init" "$target/etc/ota-key" | sha256sum | cut -c1-64 > "$target/etc/ota-platform"
cp "$target/etc/ota-key" "$BINARIES_DIR/ota-public.hex"
cp "$target/etc/ota-platform" "$BINARIES_DIR/ota-platform"
cp "$target/etc/ota-version" "$BINARIES_DIR/ota-version"
printf '%s-04\n' "$disk_signature" > "$target/etc/video-sync-data-partuuid"
ln -snf /run/resolv.conf "$target/etc/resolv.conf"
rm -f "$target/etc/init.d/S50sshd"

# Some plugins are built by default upstream without a Buildroot option.
for plugin in "$target/usr/lib/gstreamer-1.0/"*.so; do
    case ${plugin##*/} in
        libgstcoreelements.so|libgstapp.so|libgstisomp4.so|libgstvideoparsersbad.so|libgstvideo4linux2.so|libgstkms.so)
            ;;
        libgstalsa.so|libgstaudioconvert.so|libgstaudioresample.so|libgstaudioparsers.so|libgstlibav.so)
            ;;
        *)
            rm -f "$plugin"
            ;;
    esac
done

inittab="$target/etc/inittab"
for service in updater wifi dhcp ssh player; do
    line="::respawn:/usr/libexec/video-sync-$service"
    if ! grep -Fxq "$line" "$inittab"; then
        printf '%s\n' "$line" >> "$inittab"
    fi
done
