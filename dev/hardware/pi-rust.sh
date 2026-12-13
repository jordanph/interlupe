#!/bin/sh
# Build on the Mac; deploy/run directly on an explicitly named Pi over SSH.
set -eu
cd "$(dirname "$0")/../.."
action=${1:-}
host=${2:-}
# Select the installed OS architecture; ARM64 defaults to the Pi 5 HEVC path.
pi_arch=${PI_ARCH:-armhf}
case "$pi_arch" in
  armhf) build_dir=artifacts/pi-build; bits=32; machine=armv7l
         decoder=v4l2h264dec; media=media/player-a.mp4 ;;
  arm64) build_dir=artifacts/pi-build-arm64; bits=64; machine=aarch64
         decoder=v4l2slh265dec; media=media/player-a-hevc.mp4 ;;
  *) echo 'PI_ARCH must be armhf or arm64' >&2; exit 2 ;;
esac
case "$action" in
  build)
    docker buildx build -f dev/docker/Dockerfile.pi-rust --build-arg "PI_ARCH=$pi_arch" \
      --output "type=local,dest=$build_dir" .
    exit
    ;;
  deploy|smoke|display) ;;
  *) echo 'Usage: dev/hardware/pi-rust.sh build | deploy|smoke|display user@hostname' >&2; exit 2 ;;
esac
case "$host" in ''|-*|*[!a-zA-Z0-9_@.:-]*) echo 'An explicit valid SSH destination is required' >&2; exit 2 ;; esac
if [ "$action" = deploy ]; then
    binary=$build_dir/video-sync
    test -f "$binary" || { echo 'Run dev/hardware/pi-rust.sh build first' >&2; exit 1; }
    digest=$(shasum -a 256 "$binary" | awk '{print $1}')
    ssh -o BatchMode=yes "$host" "test \"\$(getconf LONG_BIT)\" = $bits && test \"\$(uname -m)\" = $machine"
    ssh -o BatchMode=yes "$host" "mkdir -p ~/video-sync/releases/$digest ~/video-sync/tools ~/video-sync/media"
    rsync -az "$binary" "$build_dir/build-info.txt" "$host:video-sync/releases/$digest/"
    rsync -az dev/hardware/pi_rust_smoke.py "$host:video-sync/tools/"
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
    ssh -o BatchMode=yes "$host" "cd ~/video-sync && python3 tools/pi_rust_smoke.py --binary current/video-sync --media $media --decoder $decoder --output $remote_output --backend $backend --duration $duration" || status=$?
    rsync -az "$host:video-sync/$remote_output/" "$local_output/"
    echo "Evidence: $local_output"
    exit "$status"
fi
