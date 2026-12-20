#!/bin/sh
set -eu
action=$1
shift
[ "$#" -gt 0 ] || { echo 'Set HOSTS to one or more Pi hostnames or IPs' >&2; exit 1; }
for host do
    case "$host" in ''|-*|*[!a-zA-Z0-9.-]*) echo "Invalid host: $host" >&2; exit 1 ;; esac
done
remote() {
    ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=5 "player@$host" video-debug "$@"
}
case "$action" in
    deploy)
        binary=artifacts/developer/video-sync
        test -s "$binary" || { echo 'Run make developer-build first' >&2; exit 1; }
        checksum=$(shasum -a 256 "$binary")
        for host do
            remote deploy "${checksum%% *}" < "$binary"
            echo "$host installed ${checksum%% *} in RAM and requested a restart"
        done ;;
    logs)
        [ "$#" -eq 1 ] || { echo 'Choose one host for live logs' >&2; exit 1; }
        host=$1
        remote logs ;;
    export)
        umask 077
        mkdir -p artifacts
        dir=$(mktemp -d artifacts/diagnostics.XXXXXX)
        echo "Saving diagnostics in $dir"
        result=0
        for host do
            if remote export > "$dir/$host.tar.part" && tar tf "$dir/$host.tar.part" >/dev/null; then
                mv "$dir/$host.tar.part" "$dir/$host.tar"
            else
                echo "Incomplete export for $host" >&2
                result=1
            fi
        done
        exit "$result" ;;
    *) exit 2 ;;
esac
