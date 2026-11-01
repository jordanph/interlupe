#!/usr/bin/env python3
"""Extract the Linux partition from an official Pi disk image without mounting it.

Runs in the native Docker build stage. debugfs preserves Unix metadata and
needs no privileged container or host loop device.
"""
import argparse
import lzma
from pathlib import Path
import shutil
import struct
import subprocess


def extract(image, destination):
    with lzma.open(image, "rb") as source:
        mbr = source.read(512)
        if len(mbr) != 512 or mbr[510:] != b"\x55\xaa":
            raise ValueError("expected an MBR partition table")
        linux = []
        for index in range(4):
            entry = mbr[446 + index * 16:462 + index * 16]
            if entry[4] == 0x83:
                first, sectors = struct.unpack_from("<II", entry, 8)
                linux.append((first * 512, sectors * 512))
        if len(linux) != 1:
            raise ValueError("expected exactly one Linux root partition")
        offset, size = linux[0]
        remaining = offset - 512
        while remaining:
            data = source.read(min(remaining, 1024 * 1024))
            if not data:
                raise ValueError("truncated disk image before root partition")
            remaining -= len(data)
        partition = Path("/tmp/pi-root.ext4")
        try:
            with partition.open("wb") as output:
                remaining = size
                while remaining:
                    data = source.read(min(remaining, 1024 * 1024))
                    if not data:
                        raise ValueError("truncated root partition")
                    output.write(data)
                    remaining -= len(data)
            destination.mkdir(parents=True, exist_ok=True)
            subprocess.run(["debugfs", "-R", f"rdump / {destination}", str(partition)], check=True)
            # Do not bake an installed machine's identity into every container.
            (destination / "etc/machine-id").write_text("")
            # Firmware/kernel are not executed by Docker and are large.
            for name in ("boot", "usr/lib/modules", "usr/lib/firmware"):
                path = destination / name
                if path.is_dir() and not path.is_symlink():
                    shutil.rmtree(path)
                    path.mkdir()
            if not (destination / "usr/bin/python3").exists():
                raise RuntimeError("root extraction did not produce the expected Lite userspace")
        finally:
            partition.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("image", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    extract(args.image, args.destination)
