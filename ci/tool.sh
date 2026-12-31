#!/bin/bash
# Print the path of a tool, for example:
#
#   gitleaks=$(ci/tool.sh gitleaks)
#
# On Linux x86-64, as in CI, that is the release named in tools.lock, downloaded
# once and compared with its hash. Anywhere else it is the one you installed.
set -euo pipefail

name=$1
lock=$(dirname "$0")/tools.lock
fail() {
  echo "$name: $1" >&2
  exit 1
}

entry=$(grep "^$name|" "$lock") || fail "not in $lock"
IFS='|' read -r _ url hash <<< "$entry"

if [ "$(uname -sm)" != "Linux x86_64" ]; then
  command -v "$name" || fail "please install it, CI uses $url"
  exit
fi

bin=${RUNNER_TEMP:-$HOME/.cache/toketoke}/tools/${hash:0:12}/$name
if [ ! -x "$bin" ]; then
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL --retry 3 -o "$tmp/download" "$url" || fail "could not download $url"
  sha256sum --check --status <<< "$hash  $tmp/download" || fail "$url does not have the hash in $lock"
  mkdir "$tmp/files"
  case "$url" in
    *.tar.gz) tar -xzf "$tmp/download" -C "$tmp/files" ;;
    *.zip) unzip -q "$tmp/download" -d "$tmp/files" ;;
    *) mv "$tmp/download" "$tmp/files/$name" ;;
  esac
  install -D -m 755 "$(find "$tmp/files" -type f -name "$name")" "$bin"
fi
echo "$bin"
