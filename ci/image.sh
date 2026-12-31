#!/bin/bash
# Build the container image the same way every time.
#
#   ci/image.sh [<tag>]
set -euo pipefail
cd "$(dirname "$0")/.."

# Every timestamp in the image is that of the commit.
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
export SOURCE_DATE_EPOCH
docker buildx build --file infrastructure/Dockerfile --tag "${1:-toketoke}" \
  --provenance=false --output type=docker,rewrite-timestamp=true .
