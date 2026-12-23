#!/bin/sh
set -eu

# Build the standalone ffprobe in an extracted FFmpeg source tree.
cd "$1"
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-11.0}
./configure \
    --disable-everything --disable-autodetect --disable-network --disable-debug \
    --disable-doc --disable-ffmpeg --disable-ffplay --disable-x86asm \
    --disable-avdevice --disable-avfilter --disable-swresample --disable-swscale \
    --enable-demuxer=mov --enable-protocol=file \
    --enable-decoder=h264,aac,mp3 --enable-parser=h264,aac,mpegaudio
make -s -j "$(getconf _NPROCESSORS_ONLN)" ffprobe
