#!/bin/bash
# Build the contracts so that anybody can repeat it and get the same bytes.
#
#   ci/build-contracts.sh                  record the hashes in contracts/hashes.txt
#   ci/build-contracts.sh --check          fail if the hashes are not the recorded ones
#   ci/build-contracts.sh --release <tag>  build what gets deployed into dist/<tag>
#   ci/build-contracts.sh --out <dir>      only build, into <dir>
#
# The compiler, the Stellar CLI and the system libraries come from one container
# image. Each contract carries what it takes to repeat its build, in the fields
# of SEP-58: the image, the options and, in a release, the archive of its source.
# https://github.com/stellar/stellar-protocol/blob/master/ecosystem/sep-0058.md
#
# A file cannot contain the hash of an archive it is in. That is why the recorded
# hashes are those of a build without the source fields, and a release has others.
set -euo pipefail
cd "$(dirname "$0")/.."

contracts=contracts
# stellar-cli 30.1.0 with Rust 1.100.1. SEP-58 asks for the digest of a single
# architecture, here x86-64, and the one next to a tag stands for several.
image=docker.io/stellar/stellar-cli@sha256:e52b73bd1ddd4509663ce0ce9f962801361076af62e6a474dab2f271f49c6ca5
options=(--locked "--manifest-path=$contracts/Cargo.toml")

# Contracts are the crates that compile to a cdylib, wherever they are. If the
# folder above gets another name, the build fails and is not skipped.
if ! git grep --untracked -q cdylib -- ':!.*' '*Cargo.toml'; then
  echo "no contracts yet"
  exit
fi

# In target/, because a container can not always see the system's own folder for
# temporary files.
mkdir -p target
tmp=$(mktemp -d "$PWD/target/contracts.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

# Named, or rust-toolchain.toml would make rustup look for another compiler.
toolchain=$(docker run --rm --platform linux/amd64 --entrypoint rustup "$image" default | cut -d' ' -f1)
if ! grep -q "\"${toolchain%%-*}\"" rust-toolchain.toml; then
  echo "the image has Rust ${toolchain%%-*}, and rust-toolchain.toml names another version" >&2
  exit 1
fi

# build <source> <output> [<name=value>...]
build() {
  local source=$1 output=$2 fields=("bldimg=$image" "${options[@]/#/bldopt=}")
  shift 2
  fields+=("$@")
  docker run --rm --platform linux/amd64 --user "$(id -u):$(id -g)" \
    -e "RUSTUP_TOOLCHAIN=$toolchain" -e HOME=/tmp -e CARGO_HOME=/tmp/cargo -e CARGO_TARGET_DIR=/tmp/target \
    -v "$source:/source:ro" -v "$output:/output" \
    "$image" contract build "${options[@]}" --out-dir=/output "${fields[@]/#/--meta=}"
  (cd "$output" && shasum -a 256 -- *.wasm > hashes.txt && cat hashes.txt)
}

case "${1:-}" in
  "")
    build "$PWD" "$tmp"
    cp "$tmp/hashes.txt" "$contracts/hashes.txt"
    ;;
  --check)
    build "$PWD" "$tmp"
    if ! diff -u "$contracts/hashes.txt" "$tmp/hashes.txt"; then
      echo "The contracts compile to other bytes. If that is intended, record the new hashes." >&2
      exit 1
    fi
    ;;
  --out)
    mkdir -p "$2"
    build "$PWD" "$(cd "$2" && pwd)"
    ;;
  --release)
    tag=$2 release=$PWD/dist/$2
    mkdir -p "$release"
    git archive --prefix="$tag/" --output="$release/$tag.tar" "$tag"
    tar -xf "$release/$tag.tar" -C "$tmp"
    build "$tmp/$tag" "$release" \
      "source_uri=https://github.com/salazarsebas/toketoke/releases/download/$tag/$tag.tar" \
      "source_sha256=$(shasum -a 256 "$release/$tag.tar" | cut -d' ' -f1)"
    ;;
  *)
    echo "unknown option $1" >&2
    exit 1
    ;;
esac
