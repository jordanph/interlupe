#!/bin/sh
set -eu

project=$(cd "$(dirname "$0")/.." && pwd)
board=${1:-zero2w}
case "$board" in
    zero2w) output=output; default_export="$project/artifacts/boot-image" ;;
    *) echo "Unknown image board: $board" >&2; exit 2 ;;
esac
export_dir=${IMAGE_EXPORT_DIR:-"$default_export"}
volume=${IMAGE_BUILD_VOLUME:-video-sync-zero2w-build}
mkdir -p "$export_dir"
export_dir=$(cd "$export_dir" && pwd)

docker build -t video-sync-image-builder "$project/image"
docker run --rm --mount "type=volume,source=$volume,target=/work" \
    video-sync-image-builder chmod 1777 /work
docker run --rm --name "$volume-$board" --user "$(id -u):$(id -g)" \
    --env VIDEO_SYNC_IMAGE_PUBLIC_KEY --env VIDEO_SYNC_RELEASE \
    --env HOME=/work/home --env "IMAGE_JOBS=${IMAGE_JOBS:-4}" \
    --mount "type=volume,source=$volume,target=/work" \
    --mount "type=bind,source=$project,target=/project,readonly" \
    --mount "type=bind,source=$export_dir,target=/export" \
    video-sync-image-builder bash -ec '
        mkdir -p "$HOME"
        if [[ $3 == player ]]; then
            /project/image/build.sh /work video-sync "$1"
            cp "/work/$2/target/usr/bin/video-sync" /export/video-sync
            exit
        fi
        /project/image/build.sh /work all "$1"
        cp --sparse=always "/work/$2/images/"{ota-public.hex,ota-platform,ota-version,sdcard.img,boot.vfat,rootfs.ext4,data.ext4,SHA256SUMS,sdcard.img.provisioning.sha256,rootfs-files.sha256,rootfs-symlinks.txt} /export/
        cp "/work/$2/target/usr/bin/video-sync" /export/video-sync
    ' bash "$board" "$output" "${2:-all}"
