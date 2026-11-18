#!/usr/bin/env bash
set -euo pipefail

project=$(cd "$(dirname "$0")/.." && pwd)
work=$(cd "$1" && pwd)
version=2026.08.2
archive="$work/buildroot-$version.tar.xz"
buildroot="$work/buildroot-$version"
output="$work/output"
action=${2:-all}

if [[ ! -f $archive ]]; then
    wget -nv -O "$archive.part" "https://buildroot.org/downloads/buildroot-$version.tar.xz"
    mv "$archive.part" "$archive"
fi
echo "bc9497c8e3a734c277e541e2f7fcf9a6275dc92f75bd2f753b05981c54be8705  $archive" | sha256sum -c -
if [[ ! -f $buildroot/Makefile ]]; then
    tar -xf "$archive" -C "$work"
fi

export VIDEO_SYNC_SOURCE_HASH
VIDEO_SYNC_SOURCE_HASH=$(
    cd "$project"
    { sha256sum Cargo.toml Cargo.lock; find src -type f -print0 | sort -z | xargs -0 sha256sum; } |
        sha256sum | cut -c1-16
)
export BR2_DL_DIR="$work/dl"
build=(make -C "$buildroot" "O=$output" "BR2_EXTERNAL=$project/image")
"${build[@]}" video_sync_zero2w_defconfig
if [[ $action != config ]]; then
    "${build[@]}" "$action" "BR2_JLEVEL=${IMAGE_JOBS:-4}"
fi
