#!/usr/bin/env bash
# Proves that the container image of `taktsim` works on this machine's
# architecture (ADR-0059). Fails unless, in the image,
#
# - `taktsim --version` prints the version given;
# - for every reference model, `taktsim run`, called as docs/install.md says,
#   gives the model hash and the trace's stream hash of its golden snapshot
#   (as ci/release-binary-check.sh does for the archives);
# - the stored runs are in the mounted folder after the container is gone, and
#   belong to the user who ran it;
# - without a mounted folder, a run is refused instead of stored in the
#   container, where it would be lost;
# - the program does not run as root, with or without `--user`.
#
# The models and snapshots are read from <source>, a checkout of the version's
# tag. Usage: ci/image-check.sh <image> <version> <source>
set -euo pipefail
image=$1 version=$2 source=$(cd "$3" && pwd)

fail=0
err() { echo "error: $*" >&2; fail=1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R "$source/benchmarks/models" "$work/models"
cd "$work"
taktsim() { docker run --rm --init --user "$(id -u):$(id -g)" -v "$PWD":/work "$image" "$@"; }

got=$(taktsim --version)
[ "$got" = "taktsim $version" ] || err "--version printed '$got', expected 'taktsim $version'"

models=0 matched=0
for m in models/*.yaml; do
  n=$(basename "$m" .yaml)
  models=$((models + 1))
  snap=$source/crates/taktsim-run/tests/snapshots/reference_models__reference_$n.snap
  want=$(sed -n -E 's/^(model hash|stream sha256): ([0-9a-f]{64})$/\1 \2/p' "$snap" | sort)
  if [ "$(wc -l <<<"$want")" -ne 2 ]; then
    err "$n: no golden snapshot with a model hash and a stream hash"
    continue
  fi
  if ! out=$(taktsim run --format json "$m" 2>stderr); then
    err "$n: taktsim run failed: $(cat stderr)"
    continue
  fi
  hash() { grep -o "\"$1\": *\"[0-9a-f]*\"" <<<"$out" | grep -o '[0-9a-f]\{64\}' | sort -u; }
  got=$(printf 'model hash %s\nstream sha256 %s\n' "$(hash model_hash)" "$(hash stream_hash)")
  if [ "$got" = "$want" ]; then
    matched=$((matched + 1))
  else
    err "$n: the image gave"$'\n'"$got"$'\n'"and the golden snapshot has"$'\n'"$want"
  fi
done
[ "$models" -gt 0 ] || err "no reference models in $source/benchmarks/models"

stored=$(find .taktsim/runs -mindepth 1 -maxdepth 1 -type d -user "$(id -u)" 2>/dev/null | wc -l)
[ "$stored" -ge "$models" ] || err "$stored stored runs in the mounted folder, expected $models or more"

first=$(find models -name '*.yaml' | sort | head -n 1)
# Only the model is mounted, not a folder: the run must be refused.
if docker run --rm --init -v "$PWD/$first:/model.yaml:ro" "$image" run /model.yaml >refused.out 2>&1; then
  err "a run without a mounted folder was accepted; its result is lost with the container"
elif ! grep -q 'store\.' refused.out; then
  err "a run without a mounted folder failed for another reason than the store: $(cat refused.out)"
fi
user=$(docker image inspect --format '{{.Config.User}}' "$image")
case "$user" in "" | 0 | 0:* | root*) err "the image runs as root (User: '$user')" ;; esac

echo "| \`$image\` | $(docker version --format '{{.Server.Arch}}') | $matched of $models | $stored |"
exit "$fail"
