#!/bin/sh
# Offline dashboard package. Use OpenSSL 3 and keep the private key off the cards.
set -eu
key=${1:?expected private PEM, packaged release directory and image directory}
release=${2:?missing packaged release directory}
image=${3:?missing image directory}
umask 077
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
openssl pkey -in "$key" -pubout -outform DER -out "$tmp/pub"
openssl pkeyutl -sign -rawin -inkey "$key" -in "$release/manifest.json" -out "$tmp/sig"
python3 - "$tmp" "$release" "$image" <<'PY'
import json, sys, hashlib
from pathlib import Path
tmp, release, image = map(Path, sys.argv[1:])
manifest = (release / "manifest.json").read_text()
meta = json.loads(manifest)
if meta["ota"]["platform"] != (image / "ota-platform").read_text().strip():
    sys.exit("Wrong update platform")
if (tmp / "pub").read_bytes()[-32:].hex() != (image / "ota-public.hex").read_text().strip():
    sys.exit("Wrong signing key")
with (image / "sdcard.img").open("rb") as disk:
    if hashlib.file_digest(disk, "sha256").hexdigest() != meta["boards"]["zero2w"]["image_sha256"]:
        sys.exit("Wrong SD image")
with (image / "release.json").open("x") as output:
    json.dump(dict(manifest=manifest, signature=(tmp / "sig").read_bytes().hex()), output)
PY
