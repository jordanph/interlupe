#!/usr/bin/env bash
set -euo pipefail

project=$(cd "$(dirname "$0")/.." && pwd)
work=$(cd "$1" && pwd)
version=2026.08.2
archive="$work/buildroot-$version.tar.xz"
buildroot="$work/buildroot-$version"
output="$work/output"
action=${2:-all}
board=${3:-zero2w}
case "$board" in
    zero2w) ;;
    *) echo "Unknown image board: $board" >&2; exit 2 ;;
esac

(
    flock 9
    if [[ ! -f $archive ]]; then
        wget -nv -O "$archive.part" "https://buildroot.org/downloads/buildroot-$version.tar.xz"
        mv "$archive.part" "$archive"
    fi
    echo "bc9497c8e3a734c277e541e2f7fcf9a6275dc92f75bd2f753b05981c54be8705  $archive" | sha256sum -c -
    if [[ ! -f $buildroot/Makefile ]]; then
        tar -xf "$archive" -C "$work"
    fi
) 9>"$work/buildroot.lock"

export VIDEO_SYNC_SOURCE_HASH
VIDEO_SYNC_SOURCE_HASH=$(
    cd "$project"
    { sha256sum Cargo.toml Cargo.lock; find src -type f -print0 | sort -z | xargs -0 sha256sum; } |
        sha256sum | cut -c1-16
)
export BR2_DL_DIR="$work/dl"
build=(make -C "$buildroot" "O=$output" "BR2_EXTERNAL=$project/image")
"${build[@]}" "video_sync_${board}_defconfig"
if [[ $action != config ]]; then
    # Buildroot caches applied patches across incremental builds.
    patch="$project/image/patches/gst1-plugins-bad/0001-kms-match-refresh.patch"
    for source in "$output"/build/gst1-plugins-bad-*/sys/kms/gstkmssink.c; do
        if [[ -f $source && ( $action == all || $action == gst1-plugins-bad ) ]] &&
           ! patch -Rfs --dry-run "$source" < "$patch" >/dev/null; then
            "${build[@]}" gst1-plugins-bad-dirclean
        fi
    done
    if [[ $action == all && -e $output/target/bin/busybox &&
          ( ! -e $output/target/usr/sbin/udhcpd || ! -e $output/target/sbin/zcip ) ]]; then
        "${build[@]}" busybox-dirclean
    fi
    # Old video-only volumes have stamped builds without ALSA or audio codecs.
    if [[ $action == all && -x $output/target/usr/bin/ffprobe &&
          ! -f $output/target/usr/lib/gstreamer-1.0/libgstalsa.so ]]; then
        "${build[@]}" ffmpeg-dirclean gst1-plugins-base-dirclean gst1-plugins-good-dirclean
    fi
    # Existing volumes may have a stamped client-only supplicant. Buildroot
    # does not invalidate it when the control interface is newly enabled.
    if [[ $action == all && -x $output/target/usr/sbin/wpa_supplicant &&
          ! -x $output/target/usr/sbin/wpa_cli ]]; then
        "${build[@]}" wpa_supplicant-dirclean
    fi
    "${build[@]}" "$action" "BR2_JLEVEL=${IMAGE_JOBS:-4}"
fi
