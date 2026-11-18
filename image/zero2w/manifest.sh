#!/bin/sh
set -eu

cd "$1"
mkdir -p "$BINARIES_DIR"
find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > "$BINARIES_DIR/rootfs-files.sha256"
find . -type l -printf '%p -> %l\n' | LC_ALL=C sort > "$BINARIES_DIR/rootfs-symlinks.txt"
