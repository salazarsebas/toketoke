#!/bin/busybox sh
# Start the guardian program on a host that can only hand out variables, not
# files: GUARDIAN_CONFIG and GUARDIAN_IDENTITY_1, _2, ... hold the JSON.
set -eu

# A mounted volume belongs to root. Give it to the unprivileged user and
# continue as that user.
if [ "$(/bin/busybox id -u)" = 0 ]; then
  /bin/busybox chown -R 65532:65532 /state
  exec /bin/busybox setuidgid 65532:65532 "$0"
fi

umask 077
dir=$(/bin/busybox mktemp -d)
printf '%s' "${GUARDIAN_CONFIG:?}" > "$dir/config.json"

n=1
while eval "identity=\${GUARDIAN_IDENTITY_$n:-}" && [ -n "$identity" ]; do
  printf '%s' "$identity" > "$dir/identity-$n.json"
  set -- "$@" --identity "$dir/identity-$n.json"
  unset "GUARDIAN_IDENTITY_$n"
  n=$((n + 1))
done
[ "$n" -gt 1 ] || {
  echo "GUARDIAN_IDENTITY_1 is not set" >&2
  exit 1
}

exec /usr/local/bin/toketoke-guardian --config "$dir/config.json" "$@"
