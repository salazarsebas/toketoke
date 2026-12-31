#!/bin/bash
# The website in a real browser, against a stand-in for the server: every flow on
# a phone and a desktop, the accessibility rules, and how much a page loads.
set -euo pipefail
cd "$(dirname "$0")/.."

bun=$(ci/tool.sh bun)
PATH=$(dirname "$bun"):$PATH

bun ci
cd apps/web
bun x playwright install --only-shell chromium
bun run test:browser
