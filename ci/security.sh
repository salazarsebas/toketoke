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
  "$deny" --manifest-path "$(dirname "$lock")/Cargo.toml" --locked check --config deny.toml
done

[ ! -f bun.lock ] || "$bun" audit --audit-level=high
