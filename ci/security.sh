#!/bin/bash
# Leaked secrets, and dependencies that are vulnerable or not allowed.
set -euo pipefail
cd "$(dirname "$0")/.."

gitleaks=$(ci/tool.sh gitleaks)
deny=$(ci/tool.sh cargo-deny)
bun=$(ci/tool.sh bun)

# Every commit and not only the change: a key that a later commit removes is
# still public.
"$gitleaks" git --no-banner --redact --verbose

for lock in $(git ls-files '*Cargo.lock'); do
  "$deny" --manifest-path "$(dirname "$lock")/Cargo.toml" --locked --config deny.toml check
done

# Two findings in domutils, which only the optimizer of the website's own SVG
# files uses while building. The fix is a new major version that its user does
# not accept yet.
[ ! -f bun.lock ] || "$bun" audit --audit-level=high \
  --ignore=GHSA-42h4-gpjh-8xhf --ignore=GHSA-67qx-9g9r-35qr
