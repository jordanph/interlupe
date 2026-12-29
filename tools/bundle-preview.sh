#!/bin/sh
# Cloudflare development bucket and the matching public test key.
set -eu
cd "$(dirname "$0")/.."
export VIDEO_SYNC_IMAGE_URL=https://pub-c76323625f0745b4a48f1136e49e8f73.r2.dev/images
export VIDEO_SYNC_IMAGE_PUBLIC_KEY=72081e97e824d89d0bf4772b7007f53c02bd1ddc33f86287c6d3772d96fbfca4
exec ./installer/bundle.sh
