#!/bin/busybox sh
# Start the relay on a host that can only hand out variables, not files:
# RELAY_KEY holds the JSON of its key, and WAITING names the file of the locks
# that wait, on a volume.
set -eu

# A mounted volume belongs to root. Give it to the unprivileged user and
# continue as that user.
if [ "$(/bin/busybox id -u)" = 0 ]; then
  /bin/busybox chown -R 65532:65532 /state
  exec /bin/busybox setuidgid 65532:65532 "$0"
fi

umask 077
dir=$(/bin/busybox mktemp -d)
printf '%s' "${RELAY_KEY:?}" > "$dir/key.json"
unset RELAY_KEY

exec /usr/local/bin/toketoke-relay --key "$dir/key.json" --record /srv/deployments/testnet.json --waiting "${WAITING:?}"
