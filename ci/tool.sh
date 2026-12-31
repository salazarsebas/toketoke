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

home=${RUNNER_TEMP:-$HOME/.cache/toketoke}/tools/${hash:0:12}
if [ ! -d "$home/files" ]; then
  mkdir -p "$home"
  tmp=$(mktemp -d "$home/XXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL --retry 3 -o "$tmp/download" "$url" || fail "could not download $url"
  sha256sum --check --status <<< "$hash  $tmp/download" || fail "$url does not have the hash in $lock"
  mkdir "$tmp/files"
  case "$url" in
    *.tar.gz) tar -xzf "$tmp/download" -C "$tmp/files" ;;
    *.tar.bz2) tar -xjf "$tmp/download" -C "$tmp/files" ;;
    *.zip) unzip -q "$tmp/download" -d "$tmp/files" ;;
    *) install -m 755 "$tmp/download" "$tmp/files/$name" ;;
  esac
  mv "$tmp/files" "$home/files"
fi
bin=$home/bin/$name
if [ ! -x "$bin" ]; then
  mkdir -p "$home/bin"
  # A link, because some programs look for what came with them next to themselves.
  ln -sfn "$(find "$home/files" -type f -name "$name" -perm -u+x -print -quit)" "$bin"
  [ -x "$bin" ] || fail "$url does not contain it"
fi
echo "$bin"
