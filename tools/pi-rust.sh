#!/bin/sh
# Build on the Mac; deploy/run directly on an explicitly named Pi over SSH.
set -eu
cd "$(dirname "$0")/.."
action=${1:-}
host=${2:-}
case "$action" in
  build)
    docker buildx build -f dev/Dockerfile.pi-rust \
      --output type=local,dest=artifacts/pi-build .
    exit
    ;;
  deploy|smoke|display) ;;
  *) echo 'Usage: tools/pi-rust.sh build | deploy|smoke|display user@hostname' >&2; exit 2 ;;
esac
case "$host" in ''|-*|*[!a-zA-Z0-9_@.:-]*) echo 'An explicit valid SSH destination is required' >&2; exit 2 ;; esac
if [ "$action" = deploy ]; then
    binary=artifacts/pi-build/video-sync
    test -f "$binary" || { echo 'Run tools/pi-rust.sh build first' >&2; exit 1; }
    digest=$(shasum -a 256 "$binary" | awk '{print $1}')
    ssh -o BatchMode=yes "$host" 'test "$(getconf LONG_BIT)" = 32 && test "$(uname -m)" = armv7l'
    ssh -o BatchMode=yes "$host" "mkdir -p ~/video-sync/releases/$digest ~/video-sync/tools ~/video-sync/media"
    rsync -az "$binary" artifacts/pi-build/build-info.txt "$host:video-sync/releases/$digest/"
    rsync -az tools/pi_rust_smoke.py "$host:video-sync/tools/"
    rsync -az media/ "$host:video-sync/media/"
    # Verify the uploaded binary and runtime dependencies before switching current.
    ssh -o BatchMode=yes "$host" "set -eu
      cd ~/video-sync/releases/$digest
      echo '$digest  video-sync' | sha256sum -c -
      chmod +x video-sync
      ldd ./video-sync
      ./video-sync --version
      cd ../..
      ln -s releases/$digest .current-$digest
      mv -Tf .current-$digest current
      readlink current"
else
    backend=gstreamer
    duration=15
    if [ "$action" = display ]; then
        backend=kms
        duration=30
    fi
    run_id=$(date -u +%Y%m%dT%H%M%SZ)-$$
    remote_output="artifacts/rust-smoke-$run_id"
    local_output="artifacts/pi-runs/$run_id"
    mkdir -p "$local_output"
    status=0
    ssh -o BatchMode=yes "$host" "cd ~/video-sync && python3 tools/pi_rust_smoke.py --binary current/video-sync --media media/player-a.mp4 --output $remote_output --backend $backend --duration $duration" || status=$?
    rsync -az "$host:video-sync/$remote_output/" "$local_output/"
    echo "Evidence: $local_output"
    exit "$status"
fi
