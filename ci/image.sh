#!/bin/bash
# Build both container images the same way every time: <tag> and <tag>-relay.
#
#   ci/image.sh [<tag>]
set -euo pipefail
cd "$(dirname "$0")/.."

# Every timestamp in the image is that of the commit.
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
export SOURCE_DATE_EPOCH

# A builder of our own, the same version everywhere. The one inside Docker can
# not rewrite timestamps when Docker keeps its images in containerd.
builder=toketoke
buildkit=moby/buildkit:v0.35.2@sha256:806a47f64ca083ba5729962932a9a5221cce2caf09948e20e671161835091f0c
docker buildx inspect "$builder" > /dev/null 2>&1 ||
  docker buildx create --name "$builder" --driver docker-container --driver-opt "image=$buildkit"
build() {
  docker buildx build --builder "$builder" --file "infrastructure/$1" --tag "$2" \
    --provenance=false --output type=docker,rewrite-timestamp=true .
}
build Dockerfile "${1:-toketoke}"
build relay.Dockerfile "${1:-toketoke}-relay"
