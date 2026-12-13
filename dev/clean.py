"""Remove known generated outputs while keeping release bundles and user data."""
import argparse
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[1]


def remove(path):
    # Never traverse a symlinked parent into another checkout or volume.
    if path.parent.resolve() != path.parent:
        raise SystemExit(f"Refusing to clean through a symlink: {path}")
    if path.is_symlink() or path.is_file():
        path.unlink()
    elif path.is_dir():
        shutil.rmtree(path)
    else:
        return
    print(f"Removed {path.relative_to(ROOT)}")


def builds():
    remove(ROOT / "target")
    target = ROOT / "installer/target"
    remove(target / "debug")
    # installer/bundle.sh also uses this directory for the finished .app.
    for name in (".fingerprint", "build", "deps", "examples", "incremental",
                 "video-sync-installer", "video-sync-installer.d", "cardpreview",
                 "cardpreview.d", "sdpreview", "sdpreview.d"):
        remove(target / "release" / name)


def development():
    for root in ("dev", "tests", "tools"):
        for cache in (ROOT / root).rglob("__pycache__"):
            remove(cache)
    for lab in ("local", "docker", "rust-decode"):
        for name in ("coordinator.log", "player-a.log", "player-b.log",
                     "player-a.jsonl", "player-b.jsonl", "compose.log", "report.json"):
            remove(ROOT / "artifacts" / lab / name)


def website():
    remove(ROOT / "website/node_modules")
    remove(ROOT / "website/dist")


if __name__ == "__main__":
    actions = {"builds": builds, "development": development, "website": website}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("group", choices=actions)
    actions[parser.parse_args().group]()
