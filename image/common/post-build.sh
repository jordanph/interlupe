#!/bin/sh
set -eu

target=$1
case "$2" in
    zero2w) disk_signature=5653594e ;;
    *) echo "Unknown image board: $2" >&2; exit 2 ;;
esac
install -d "$target/data"
printf '%s-03\n' "$disk_signature" > "$target/etc/video-sync-data-partuuid"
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
for service in wifi dhcp ssh player; do
    line="::respawn:/usr/libexec/video-sync-$service"
    if ! grep -Fxq "$line" "$inittab"; then
        printf '%s\n' "$line" >> "$inittab"
    fi
done
