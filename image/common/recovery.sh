#!/bin/sh
set -eu
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/bin" "$stage/lib" "$stage/dev" "$stage/data" "$stage/new"
cp -L "$TARGET_DIR/bin/busybox" "$stage/bin/"
for lib in libc.so.6 ld-linux-armhf.so.3 libresolv.so.2; do
    cp -L "$TARGET_DIR/lib/$lib" "$stage/lib/"
done
for app in sh mount umount switch_root sleep mv sync; do
    test -e "$TARGET_DIR/bin/$app" || test -e "$TARGET_DIR/sbin/$app"
    ln -s busybox "$stage/bin/$app"
done
install -m755 "$(dirname "$0")/init" "$stage/init"
(cd "$stage"; find . | sort | cpio --quiet -o -H newc --owner=0:0 > "$BINARIES_DIR/recovery.cpio")
gzip -nf "$BINARIES_DIR/recovery.cpio"
