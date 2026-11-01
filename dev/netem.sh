#!/bin/sh
set -eu
if [ "${NETEM:-0}" = 1 ]; then
    # Only this optional profile requires root + NET_ADMIN; never changes host time.
    tc qdisc replace dev eth0 root netem delay 8ms 6ms distribution normal loss 1%
fi
exec "$@"
