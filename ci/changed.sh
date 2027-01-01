#!/bin/bash
# Print which jobs a change needs, as name=true or name=false.
#
#   ci/changed.sh <base commit>
#   ci/changed.sh -               with the changed files on standard input
#
# The list below is the only place in CI that names the folders of this
# repository. A file that is not on it runs everything, so a new folder is
# checked before anybody thinks of adding it here.
set -euo pipefail

rust=false contracts=false vaults=false thruput=false typescript=false workflows=false
everything() { rust=true contracts=true vaults=true thruput=true typescript=true workflows=true; }

if [ "${1:-}" = - ]; then
  files=$(cat)
elif git cat-file -e "${1:-none}^{commit}" 2> /dev/null; then
  # Without renames, a moved file counts in the folder it left as well.
  files=$(git diff --name-only --no-renames "$1...HEAD")
else
  # The daily run, or a push that replaced the history: nothing to compare with.
  files=unknown
fi

while IFS= read -r file; do
  case "$file" in
    # The contracts computed them, and the SDK is compared with them.
    crates/*/vectors/*) rust=true contracts=true vaults=true typescript=true ;;
    # The clients of the vaults, and the message that a vault checks.
    crates/chains/* | crates/attestation/*) rust=true contracts=true vaults=true ;;
    # The deployment reads what is built there.
    vaults/*) rust=true vaults=true typescript=true ;;
    # The relay and the deployment there are packages like the others.
    thruput/*) thruput=true typescript=true ;;
    # A contract may use a crate, so it is built again when one changes.
    crates/* | contracts/* | Cargo.toml) rust=true contracts=true ;;
    apps/server/* | Cargo.lock | clippy.toml | rustfmt.toml) rust=true ;;
    # Server, website and SDK are compared with the description of the API.
    docs/api/*) rust=true typescript=true ;;
    # Drawn by tools/diagrams, which compares them.
    docs/diagrams/*) typescript=true ;;
    apps/* | packages/* | package.json | bun.lock | bunfig.toml) typescript=true ;;
    tests/*) rust=true typescript=true ;;
    # Nothing of its own to run. The job "security" always runs.
    docs/* | *.md | LICENSE | .editorconfig | .gitignore | .gitleaks.toml | deny.toml) ;;
    .github/workflows/*) everything ;;
    .github/*) workflows=true ;;
    # ci/, the compiler version, infrastructure/ and everything new.
    *) everything ;;
  esac
done <<< "$files"

printf '%s\n' "rust=$rust" "contracts=$contracts" "vaults=$vaults" "thruput=$thruput" "typescript=$typescript" "workflows=$workflows"
