#!/bin/bash
# Print which jobs a change needs, as name=true or name=false.
#
#   ci/changed.sh <base commit>
#
# The list below is the only place in CI that names the folders of this
# repository. A file that is not on it runs everything, so a new folder is
# checked before anybody thinks of adding it here.
set -euo pipefail

rust=false contracts=false typescript=false workflows=false
everything() { rust=true contracts=true typescript=true workflows=true; }

if git cat-file -e "${1:-none}^{commit}" 2> /dev/null; then
  # Without renames, a moved file counts in the folder it left as well.
  files=$(git diff --name-only --no-renames "$1...HEAD")
  while IFS= read -r file; do
    case "$file" in
      # A contract may use a crate, so it is built again when one changes.
      crates/* | contracts/* | Cargo.toml) rust=true contracts=true ;;
      Cargo.lock | clippy.toml | rustfmt.toml) rust=true ;;
      apps/* | packages/* | package.json | bun.lock | bunfig.toml) typescript=true ;;
      tests/*) rust=true typescript=true ;;
      # Nothing of its own to run. The job "security" always runs.
      docs/* | *.md | LICENSE | .editorconfig | .gitignore | .gitleaks.toml | deny.toml) ;;
      .github/workflows/*) everything ;;
      .github/*) workflows=true ;;
      # ci/, the compiler version, infrastructure/ until it has a job of its own,
      # and everything new.
      *) everything ;;
    esac
  done <<< "$files"
else
  # The daily run, or a push that replaced the history: nothing to compare with.
  everything
fi

printf '%s\n' "rust=$rust" "contracts=$contracts" "typescript=$typescript" "workflows=$workflows"
