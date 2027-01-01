#!/bin/bash
# Formatting, lints, types and tests of every app and package.
set -euo pipefail
cd "$(dirname "$0")/.."

bun=$(ci/tool.sh bun)
PATH=$(dirname "$bun"):$PATH
# Without it, the tests of the deployment that need a node are skipped.
anvil=$(ci/tool.sh anvil)
PATH=$(dirname "$anvil"):$PATH

# When there is no lock file at all, `bun ci` installs whatever is newest and
# says nothing about it.
if [ ! -f bun.lock ] && git grep -q 'ependencies": {' -- ':!.*' '*package.json'; then
  echo "bun.lock is missing: run bun install and commit it" >&2
  exit 1
fi

bun ci
bun fmt --check
bun lint --no-error-on-unmatched-pattern

# One by one, because bun passes over a package that lacks a script when another
# one has it.
packages=$(git ls-files ':!.*' '*/package.json')
for package in $packages; do
  echo "== $package"
  bun --cwd="$(dirname "$package")" run typecheck
  bun --cwd="$(dirname "$package")" run test
done
[ -n "$packages" ] || echo "no packages yet"
