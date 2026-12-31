#!/bin/bash
# What has to be true before a crate goes to crates.io, where nothing can be
# taken back. .github/workflows/release.yml runs this for a tag, and a person can
# run it before making one:
#
#   ci/release.sh toketoke-bitcoin-v0.1.0
#
# Prints crate=<name> and version=<version>. Everything else goes to stderr.
set -euo pipefail
cd "$(dirname "$0")/.."

tag=${1:?name a tag, like toketoke-bitcoin-v0.1.0}
crate=${tag%-v*}
version=${tag##*-v}
fail() {
  echo "$tag: $1" >&2
  exit 1
}

manifest=$(cargo metadata --locked --no-deps --format-version 1 |
  jq -r --arg crate "$crate" '.packages[] | select(.name == $crate) | [.version, .manifest_path, (.publish // ["any"] | join(","))] | join("|")')
[ -n "$manifest" ] || fail "there is no crate $crate"
IFS='|' read -r current path registries <<< "$manifest"

[ "$version" = "$current" ] || fail "the crate says it is $current"
[ "$registries" = crates-io ] || fail "the crate is not meant for crates.io"
grep -qxF "## $version" "$(dirname "$path")/CHANGELOG.md" || fail "its changelog has no section $version"
git merge-base --is-ancestor HEAD origin/main || fail "this commit is not on main"
[ -z "$(git status --porcelain)" ] || fail "there are changes that are not committed"

{
  cargo test --locked --all-features -p "$crate"
  cargo publish --locked --dry-run -p "$crate"
  cargo package --locked --list -p "$crate"
} >&2
printf '%s\n' "crate=$crate" "version=$version"
