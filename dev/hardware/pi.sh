#!/bin/sh
# Explicit host argument; no hard-coded credentials, sudo, or service installation.
set -eu
cd "$(dirname "$0")/../.."
action=${1:-}
host=${2:-}
if [ -z "$host" ]; then
    echo 'Usage: dev/hardware/pi.sh deploy|decode|display|doctor user@hostname' >&2
    exit 2
fi
# Hosts are SSH destinations, never shell commands or options.
case "$host" in -*|*[!a-zA-Z0-9_@.:-]*) echo 'Invalid SSH destination' >&2; exit 2 ;; esac
case "$action" in
  deploy)
    ssh "$host" 'mkdir -p ~/video-sync/dev/hardware ~/video-sync/media'
    rsync -az dev/__init__.py dev/media_validation.py "$host:video-sync/dev/"
    rsync -az dev/hardware/pi_probe.py "$host:video-sync/dev/hardware/"
    rsync -az media/ "$host:video-sync/media/"
    ;;
  decode) ssh "$host" 'cd ~/video-sync && /usr/bin/python3 dev/hardware/pi_probe.py media/player-a.mp4 --mode decode' ;;
  display) ssh -t "$host" 'cd ~/video-sync && /usr/bin/python3 dev/hardware/pi_probe.py media/player-a.mp4 --mode display' ;;
  doctor) ssh "$host" 'uname -a; getconf LONG_BIT; gst-launch-1.0 --version; gst-inspect-1.0 v4l2h264dec; gst-inspect-1.0 kmssink; chronyc tracking; chronyc sources -v' ;;
  *) echo 'Unknown action: use deploy, decode, display, or doctor' >&2; exit 2 ;;
esac
