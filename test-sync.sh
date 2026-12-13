#!/bin/sh
set -eu
cd "$(dirname "$0")"
mode=${1:-local}
if [ "$#" -gt 0 ]; then shift; fi
if [ "$mode" = pi ]; then
    export LOCAL_UID="$(id -u)" LOCAL_GID="$(id -g)"
    exec docker compose -f dev/docker/compose.raspios.yaml run --build --rm pi-probe "$@"
fi
case "$mode" in
  local) exec python3 dev/simulation/run_lab.py "$@" ;;
  docker)
    command -v docker >/dev/null 2>&1 || { echo 'Install and start Docker Desktop first.' >&2; exit 1; }
    export LOCAL_UID="$(id -u)" LOCAL_GID="$(id -g)"
    mkdir -p artifacts/docker
    rm -f artifacts/docker/player-a.jsonl artifacts/docker/player-b.jsonl artifacts/docker/report.json
    trap 'docker compose logs --no-color > artifacts/docker/compose.log 2>&1; docker compose down' EXIT
    docker compose up -d --build coordinator player-a player-b
    node_status=0
    docker compose wait player-a player-b || node_status=$?
    docker compose run --rm --no-deps report
    exit "$node_status"
    ;;
  *) echo 'Usage: ./test-sync.sh [local [options] | docker | pi]' >&2; exit 2 ;;
esac
