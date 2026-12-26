"""Package only clean Buildroot outputs. Sign separately during promotion."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import re
import struct


def chunks(stream):
    return iter(lambda: stream.read(1024 * 1024), b"")


def package(folder, board, signature, output):
    source = folder / "sdcard.img"
    expected = (folder / "sdcard.img.provisioning.sha256").read_text().strip()
    target = output / (board + ".img.gz")
    digest = hashlib.sha256()
    with source.open("rb") as image:
        mbr = image.read(512)
        if (mbr[510:] != b"\x55\xaa" or struct.unpack_from("<I", mbr, 440)[0] != signature
                or mbr[450:499:16] not in (bytes([12, 131, 131, 0]), bytes([12, 131, 131, 131]))):
            raise ValueError(f"wrong board or partition layout for {board}")
        image.seek(0)
        with gzip.GzipFile(str(target), "wb", compresslevel=6, mtime=0) as compressed:
            for block in chunks(image):
                digest.update(block)
                compressed.write(block)
    if digest.hexdigest() != expected:
        raise ValueError(f"invalid provisioning checksum for {board}")
    download = hashlib.sha256()
    with target.open("rb") as file:
        for block in chunks(file):
            download.update(block)
    return dict(download_bytes=target.stat().st_size, image_bytes=source.stat().st_size,
                download_sha256=download.hexdigest(), image_sha256=expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("--input", type=Path, default=Path("artifacts/boot-image"))
    parser.add_argument("--output", type=Path, default=Path("artifacts/releases"))
    args = parser.parse_args()
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", args.version):
        parser.error("expected a stable X.Y.Z version")
    out = args.output / args.version
    out.mkdir(parents=True)
    boards = {
        "zero2w": package(args.input, "zero2w", 0x5653594E, out),
    }
    manifest = dict(schema=1, version=args.version, min_installer_version="0.1.1",
                    provisioning_version=1, boards=boards)
    with (args.input / "sdcard.img").open("rb") as disk:
        mbr = disk.read(512)
        if mbr[498] == 131:
            if (args.input / "ota-version").read_text().strip() != args.version:
                parser.error("set VIDEO_SYNC_RELEASE when building the image")
            manifest["min_installer_version"] = "0.2.0"
            ota = {"platform": (args.input / "ota-platform").read_text().strip()}
            for name, entry, file in [("system", 462, "rootfs.ext4"), ("player", 478, "video-sync")]:
                start, sectors = struct.unpack_from("<II", mbr, entry + 8)
                disk.seek(start * 512)
                payload = args.input / file
                size = payload.stat().st_size
                if sectors != 524288 or size > sectors * 512:
                    parser.error("invalid OTA partition size")
                digest = hashlib.sha256()
                with payload.open("rb") as source:
                    for block in chunks(source):
                        if disk.read(len(block)) != block:
                            parser.error("update does not match disk")
                        digest.update(block)
                ota[name] = dict(offset=start * 512, size=size, sha256=digest.hexdigest())
            manifest["ota"] = ota
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(out)


if __name__ == "__main__":
    main()
