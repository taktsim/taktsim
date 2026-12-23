#!/usr/bin/env bash
# Tests of ci/image-guard.sh: the fixed jobs of publish.yml pass, a change to them
# fails, and so does every way to publish an image from another workflow or script.
# Usage: ci/image-guard-test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/.github/workflows" "$tmp/ci"

passed=0 failed=0
expect() {
  local want=$1 label=$2 got=pass
  "$here/image-guard.sh" "$tmp" >"$tmp/out" 2>&1 || got=fail
  if [ "$got" = "$want" ]; then
    passed=$((passed + 1))
  else
    echo "FAIL: $label: expected $want, got $got" >&2
    failed=$((failed + 1))
  fi
}
# <line> in another workflow and in a script.
other() {
  local want=$1 line=$2
  printf 'jobs:\n%s\n' "$line" >"$tmp/.github/workflows/other.yml"
  expect "$want" "other.yml: $line"
  rm "$tmp/.github/workflows/other.yml"
  printf '%s\n' "$line" >"$tmp/ci/other.sh"
  expect "$want" "ci/other.sh: $line"
  rm "$tmp/ci/other.sh"
}

# <line> in another workflow only.
workflow() {
  printf 'jobs:\n%s\n' "$2" >"$tmp/.github/workflows/other.yml"
  expect "$1" "other.yml: $2"
  rm "$tmp/.github/workflows/other.yml"
}

# Another workflow, or a script.
other pass '# docker push quay.io/taktsim/taktsim'
other pass '      - run: docker run --rm taktsim:check'
other pass '      - run: skopeo copy oci-archive:image.tar docker-daemon:taktsim:check'
other pass '      - run: git push origin x'
other fail '      - run: docker push quay.io/taktsim/taktsim'
other fail '      - run: docker image push x'
other fail '      - run: docker login ghcr.io'
other fail '      - run: podman push x'
other fail '      - run: docker buildx build --push .'
other fail '      - run: docker buildx build --output type=registry .'
other fail '      - run: docker buildx imagetools create -t a b'
other fail '      - run: skopeo copy oci-archive:image.tar docker://ghcr.io/x/y'
other fail '      - run: crane push x y'
other fail '      - uses: docker/login-action@0123456789abcdef0123456789abcdef01234567'
other fail '      - uses: docker/build-push-action@0123456789abcdef0123456789abcdef01234567'
other fail '      - run: skopeo --debug copy a docker://ghcr.io/x/y'
other fail '      - run: docker --config x push y'
other fail '      - run: buildah --debug push x'
other fail '      - run: docker compose push'
other fail $'        docker \\\n          push x'
other fail $'        skopeo copy oci-archive:a \\\n          docker://ghcr.io/x/y'
other fail '      - uses: redhat-actions/push-to-registry@0123456789abcdef0123456789abcdef01234567'
other pass '      - run: skopeo inspect docker://quay.io/taktsim/taktsim:0.3.0'
other fail '      packages: write'
other fail '    permissions: write-all'
workflow fail '      packages : write'
workflow fail '      "packages" : write'
workflow fail $'      packages:\n        write'
workflow fail '    permissions: { "packages": "write" }'
workflow pass '      packages: read'
other fail 'curl https://quay.io/oauth2/federation/robot/token'

# publish.yml: the job `image`, only as ci/publish-jobs.sh fixes it.
fixed=$(sed '1,/^# --- the start of the job publish ---$/d; /^# --- the jobs ---$/d' "$here/publish-jobs.sh" | sed 's/@<sha>/@0123456789abcdef0123456789abcdef01234567/')
publish() {
  printf 'jobs:\n%s\n' "$2" >"$tmp/.github/workflows/publish.yml"
  expect "$1" "publish.yml: $3"
  rm "$tmp/.github/workflows/publish.yml"
}
publish pass "$fixed" "the fixed jobs"
cp "$here/../.github/workflows/publish.yml" "$tmp/.github/workflows/"
expect pass "the repository's own publish.yml"
rm "$tmp/.github/workflows/publish.yml"
publish fail "${fixed/needs: \[image-build, release\]/needs: image-build}" "the image without the release"
publish fail "${fixed/skopeo logout ghcr.io/curl evil.sh}" "another command in the job image"
publish fail "$fixed"$'\n  more:\n    permissions:\n      packages: write' "packages: write in another job"
publish fail $'  image:\n    steps:\n      - run: docker push x' "another job image"

echo "image guard: $passed cases pass, $failed fail"
[ "$failed" -eq 0 ]
