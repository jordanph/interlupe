#!/bin/sh
set -eu

# Build only the tools and their static support libraries.
cd "$1"
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-11.0}
./configure --disable-bsd-shlibs --disable-elf-shlibs --disable-nls \
    --enable-libuuid --enable-libblkid --disable-fuse2fs --disable-uuidd \
    'MKDIR_P=mkdir -p'
jobs=$(getconf _NPROCESSORS_ONLN)
make -s -j "$jobs" libs
make -s -j "$jobs" -C misc mke2fs
make -s -j "$jobs" -C debugfs debugfs
make -s -j "$jobs" -C e2fsck e2fsck
