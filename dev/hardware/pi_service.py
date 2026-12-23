#!/usr/bin/env python3
"""Render or install boot services using the existing checksum-named release."""
import argparse
from pathlib import Path
import re
import shlex
import subprocess


def render(args):
    for value in (args.user, args.node):
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", value):
            raise ValueError("user and node must contain only letters, numbers, underscores and hyphens")
    # Keep systemd specifiers/quoting out of generated paths and arguments.
    for value in (args.root, args.coordinator, args.media, args.nodes):
        if not re.fullmatch(r"[a-zA-Z0-9_.,:/@+-]+", value):
            raise ValueError("paths/addresses must not contain spaces or systemd specifiers")
    if not Path(args.root).is_absolute():
        raise ValueError("root must be absolute")
    commands = {
        "player": (f"player --continuous --summary --node {args.node} "
                   f"--coordinator {args.coordinator} --backend kms --decoder {args.decoder} "
                   f"--media {args.root}/{args.media} --output /run/video-sync-player/health.jsonl"),
        "coordinator": (f"coordinator --listen 0.0.0.0:9400 --nodes {args.nodes} "
                        f"--fps {args.fps} --frames {args.frames} --duration 0"),
    }
    roles = ("coordinator", "player") if args.role == "both" else (args.role,)
    files = {}
    for role in roles:
        files[f"video-sync-{role}.service"] = f"""[Unit]
Description=Video Sync {role}
Wants=network.target
After=network.target
StartLimitIntervalSec=0

[Service]
Type=simple
User={args.user}
SupplementaryGroups=video render
WorkingDirectory={args.root}
ExecStart={args.root}/current/video-sync {commands[role]}
Restart=always
RestartSec=5
TimeoutStopSec=10
KillMode=control-group
RuntimeDirectory=video-sync-{role}
RuntimeDirectoryMode=0750
Environment=XDG_CACHE_HOME=/run/video-sync-{role}
NoNewPrivileges=yes
ProtectSystem=full
LogNamespace=video-sync
StandardOutput=journal
StandardError=journal

[Install]
WantedBy=multi-user.target
"""
    files["journald.conf"] = """[Journal]
Storage=volatile
RuntimeMaxUse=8M
RuntimeMaxFileSize=1M
RateLimitIntervalSec=30s
RateLimitBurst=100
"""
    commands = ["#!/bin/sh", "set -eu", 'cd "$(dirname "$0")"']
    if "player" in roles:
        commands.append(f"runuser -u {args.user} -- {args.root}/current/video-sync validate-media "
                        f"--media {args.root}/{args.media} --decoder {args.decoder} "
                        f"--fps {args.fps} --frames {args.frames}")
    commands += ["mkdir -p /etc/systemd/journald@video-sync.conf.d",
                "install -m 0644 journald.conf /etc/systemd/journald@video-sync.conf.d/video-sync.conf"]
    units = [f"video-sync-{role}.service" for role in roles]
    commands += [f"install -m 0644 {unit} /etc/systemd/system/{unit}" for unit in units]
    commands += ["systemctl daemon-reload", "systemctl restart systemd-journald@video-sync.service",
                 "systemctl enable " + " ".join(units), "systemctl restart " + " ".join(units),
                 "systemctl status --no-pager " + " ".join(units)]
    files["install.sh"] = "\n".join(commands) + "\n"
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("render", "stage", "install", "status", "stop"))
    parser.add_argument("--host")
    parser.add_argument("--role", choices=("player", "coordinator", "both"), default="player")
    parser.add_argument("--user", help="service account (defaults to SSH username or pi)")
    parser.add_argument("--root", help="deployment directory (default: /home/<user>/video-sync)")
    parser.add_argument("--node", default="player-a")
    parser.add_argument("--nodes", default="player-a,player-b")
    parser.add_argument("--coordinator", default="video-a.local:9400")
    parser.add_argument("--decoder", choices=("v4l2h264dec", "v4l2slh265dec", "avdec_h264", "avdec_h265"),
                        default="v4l2h264dec")
    parser.add_argument("--media", default="media/player-a.mp4")
    parser.add_argument("--fps", choices=("24000/1001", "23.976", "24", "25", "30000/1001", "29.97", "30"), default="30")
    parser.add_argument("--frames", type=int, default=90)
    parser.add_argument("--output", type=Path, default=Path("artifacts/services"))
    args = parser.parse_args()
    if args.frames <= 0:
        parser.error("frames must be positive")
    roles = ("coordinator", "player") if args.role == "both" else (args.role,)
    units = [f"video-sync-{role}.service" for role in roles]
    if args.action != "render":
        if not args.host or not re.fullmatch(r"[a-zA-Z0-9_@.:-]+", args.host) or args.host.startswith("-"):
            parser.error("an explicit valid --host is required")
    def ssh(command, **kwargs):
        return subprocess.run(["ssh", "-o", "BatchMode=yes", args.host, command], check=True, **kwargs)
    if args.action in ("stop", "status"):
        verb = "disable --now" if args.action == "stop" else "status --no-pager"
        ssh(f"sudo -n systemctl {verb} " + " ".join(units))
        return
    if args.user is None:
        args.user = (args.host or "").rpartition("@")[0] or "pi"
    if args.root is None:
        args.root = f"/home/{args.user}/video-sync"
    files = render(args)
    args.output.mkdir(parents=True, exist_ok=True)
    for name, content in files.items():
        (args.output / name).write_text(content)
    print(f"Rendered configuration: {args.output}", flush=True)
    if args.action == "render":
        return
    # Stage without privilege so an operator can activate from an interactive SSH session.
    root = shlex.quote(args.root)
    ssh(f"test -x {root}/current/video-sync && "
        f"{root}/current/video-sync player --help | grep -q -- --continuous")
    if "player" in roles:
        ssh(f"{root}/current/video-sync validate-media --help >/dev/null")
    for group in ("video", "render"):
        ssh(f"getent group {group} >/dev/null")
    remote = args.root + "/services"
    ssh("mkdir -p " + shlex.quote(remote))
    subprocess.run(["rsync", "-az", str(args.output) + "/", f"{args.host}:{remote}/"], check=True)
    # Validate the exact installed binary path and unit directives on the target systemd.
    ssh("systemd-analyze verify " + " ".join(shlex.quote(remote + "/" + unit) for unit in units))
    if args.action == "stage":
        print("Activate with: " + shlex.join(["ssh", "-t", args.host,
            "sudo sh " + shlex.quote(remote + "/install.sh")]))
    else:
        ssh("sudo -n sh " + shlex.quote(remote + "/install.sh"))


if __name__ == "__main__":
    main()
