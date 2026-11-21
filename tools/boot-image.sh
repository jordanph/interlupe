#!/bin/sh
set -eu

project=$(cd "$(dirname "$0")/.." && pwd)
export_dir=${IMAGE_EXPORT_DIR:-"$project/artifacts/boot-image"}
volume=${IMAGE_BUILD_VOLUME:-video-sync-zero2w-build}
mkdir -p "$export_dir"
export_dir=$(cd "$export_dir" && pwd)

docker build -t video-sync-image-builder "$project/image"
docker run --rm --mount "type=volume,source=$volume,target=/work" \
    video-sync-image-builder chmod 1777 /work
docker run --rm --name "$volume" --user "$(id -u):$(id -g)" \
    --env HOME=/work/home --env "IMAGE_JOBS=${IMAGE_JOBS:-4}" \
    --mount "type=volume,source=$volume,target=/work" \
    --mount "type=bind,source=$project,target=/project,readonly" \
    --mount "type=bind,source=$export_dir,target=/export" \
    video-sync-image-builder bash -ec '
        mkdir -p "$HOME"
        /project/image/build.sh /work
        cp --sparse=always /work/output/images/{sdcard.img,boot.vfat,rootfs.ext4,data.ext4,SHA256SUMS,sdcard.img.provisioning.sha256,rootfs-files.sha256,rootfs-symlinks.txt} /export/
    '
