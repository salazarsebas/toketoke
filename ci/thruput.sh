#!/bin/bash
# Everything that thruput/test.sh checks, with the CLI of tools.lock. That one names the local node that goes with it, by
# its hash.
set -euo pipefail
cd "$(dirname "$0")/.."

for tool in thruput bun; do
  path=$(ci/tool.sh "$tool")
  PATH=$(dirname "$path"):$PATH
done

thruput toolchain install --non-interactive
thruput/test.sh
