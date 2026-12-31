#!/bin/bash
# Are the workflows and their scripts valid, are they safe, and is every action
# the commit that actions.lock names?
set -euo pipefail
cd "$(dirname "$0")/.."

shellcheck=$(ci/tool.sh shellcheck)
actionlint=$(ci/tool.sh actionlint)
zizmor=$(ci/tool.sh zizmor)
lock=$(ci/tool.sh gh-actions-lock)

"$shellcheck" ci/*.sh infrastructure/*.sh
"$actionlint" -shellcheck "$shellcheck"
"$zizmor" --offline --persona=pedantic --min-severity=low .github
"$lock" --verify --fail-on-warning
