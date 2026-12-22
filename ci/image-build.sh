#!/usr/bin/env bash
# Builds the container image of `taktsim` (ADR-0059) for linux/amd64 and
# linux/arm64 from the two Linux archives that ci/release-binary.sh made, and
# writes it as one OCI archive. It compiles nothing and sends nothing to a
# registry.
#
# The base image and BuildKit are pinned by digest, and every timestamp is
# SOURCE_DATE_EPOCH (default 0), so the same archives give the same image.
#
# Prints the image's digest (sha256:...) on stdout; progress on stderr.
# Needs docker with buildx.
# Usage: ci/image-build.sh <version> <directory of the archives> <output.tar>
set -euo pipefail
version=$1 archives=$2 out=$3
root=$(cd "$(dirname "$0")/.." && pwd)
buildkit=moby/buildkit:v0.35.2@sha256:806a47f64ca083ba5729962932a9a5221cce2caf09948e20e671161835091f0c
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-0}

work=$(mktemp -d)
builder=taktsim-image-$$
trap 'docker buildx rm --force "$builder" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

for pair in amd64:x86_64 arm64:aarch64; do
  arch=${pair%%:*}
  name=taktsim-$version-${pair#*:}-unknown-linux-gnu
  mkdir -p "$work/$arch"
  tar -xzf "$archives/$name.tar.gz" -C "$work/$arch" --strip-components=1 \
    "$name/taktsim" "$name/LICENSE-MIT" "$name/LICENSE-APACHE"
done

docker buildx create --name "$builder" --driver docker-container \
  --driver-opt "image=$buildkit" >/dev/null
labels=(
  --label "org.opencontainers.image.title=taktsim"
  --label "org.opencontainers.image.version=$version"
  --label "org.opencontainers.image.source=https://github.com/taktsim/taktsim"
  --label "org.opencontainers.image.licenses=MIT OR Apache-2.0"
)
# No provenance or SBOM: each would add a third, "unknown" platform to the image.
docker buildx build --builder "$builder" --platform linux/amd64,linux/arm64 \
  --provenance=false --sbom=false "${labels[@]}" \
  --file "$root/packaging/image/Dockerfile" \
  --metadata-file "$work/metadata.json" \
  --output "type=oci,dest=$out,rewrite-timestamp=true" "$work" >&2
sed -n 's/^ *"containerimage.digest": *"\(sha256:[0-9a-f]\{64\}\)".*/\1/p' "$work/metadata.json" | grep .
