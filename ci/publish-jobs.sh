#!/usr/bin/env bash
# The two jobs of publish.yml that run after the crates are out: `release` makes
# the GitHub release public, and `image` publishes the container image
# (ADR-0032 §2). They have no environment of their own: they need the job
# `publish`, which waited for the owner's approval.
#
# Both guards (ci/release-guard.sh, ci/image-guard.sh) forbid what these jobs
# do, everywhere. They read publish.yml through this script, which prints it with
# the lines of these two jobs left empty, but only if the jobs are, word for word,
# the text at the end of this file (without comments; an action's SHA may
# change). So a change to what they do is made twice, and seen twice.
#
# With these two jobs, the job `publish` must start with the keys below, up to its
# steps, so that it does wait for the approval; and every job's name must stand on
# a line of its own, indented by two spaces, below the only line `jobs:`, so that
# no text can pass for a job. No other job may have `contents: write`.
#
# As both guards skip comments, it also fails, anywhere in publish.yml, on a
# comment that is not only one: with `${{`, which GitHub replaces, also by several
# lines, before a shell sees the comment; or with a character that YAML may read as
# the end of the line. Only printable ASCII and `§` pass.
#
# Prints publish.yml unchanged if it has neither job; fails if it has one without
# the other, or if they differ.
# Usage: ci/publish-jobs.sh <publish.yml>
set -euo pipefail
file=$1

odd=$(LC_ALL=C sed -E 's/\r$//; s/\xc2\xa7//g' "$file" | LC_ALL=C grep -nE '[^ -~]|(^|[[:space:]])#.*\$\{\{' || true)
if [ -n "$odd" ]; then
  echo "error: ${file##*/}: a character other than printable ASCII and §, or an expression in a comment:" >&2
  LC_ALL=C cat -v <<<"$odd" >&2
  exit 1
fi

# The lines of the jobs `release` and `image`, or, with keep=1, all others.
jobs() {
  tr -d '\r' <"$file" | awk -v keep="$1" '
    /^[^ #]/ { top = $0; on = 0 }
    /^  [^ #]/ { on = (top ~ /^jobs:/ && ($0 ~ /^  (release|image):[ ]*$/)) }
    keep { print (on ? "" : $0); next }
    on { print }'
}

code() { grep -vE '^[[:space:]]*(#|$)' | sed -E 's/[[:space:]]+#.*$//; s/@[0-9a-f]{40}$/@<sha>/' || true; }
got=$(jobs 0 | code)
want=$(sed '1,/^# --- the jobs ---$/d' "$0")
if [ -n "$got" ] && [ "$got" != "$want" ]; then
  echo "error: ${file##*/}: the jobs 'release' and 'image' differ from the text at the end of ci/publish-jobs.sh:" >&2
  diff <(echo "$want") <(echo "$got") >&2 || true
  exit 1
fi
if jobs 1 | grep -E "contents[\"']?[[:space:]]*:[[:space:]]*[\"']?write" >&2; then
  echo "error: ${file##*/}: a job other than 'release' may write contents" >&2
  exit 1
fi
if [ -n "$got" ]; then
  if [ "$(tr -d '\r' <"$file" | grep -E "^[\"']?jobs")" != "jobs:" ]; then
    echo "error: ${file##*/}: not exactly one line 'jobs:'" >&2
    exit 1
  fi
  names=$(tr -d '\r' <"$file" | code | awk '/^[^ ]/ { on = /^jobs:$/; next } on && /^ ? ? ?[^ ]/')
  if grep -vE '^  [A-Za-z0-9_-]+:$' <<<"$names" >&2 || [ "$(grep -cx '  publish:' <<<"$names")" != 1 ]; then
    echo "error: ${file##*/}: a line that is not a job's name where one is expected, or not exactly one job 'publish'" >&2
    exit 1
  fi
  # Reads to the end: an early exit can fail the pipe before it (SIGPIPE).
  head=$(tr -d '\r' <"$file" | code | awk '$0 == "  publish:" { on = 1 } on { print } $0 == "    steps:" { on = 0 }')
  want=$(sed '1,/^# --- the start of the job publish ---$/d; /^# --- the jobs ---$/,$d' "$0")
  if [ "$head" != "$want" ]; then
    echo "error: ${file##*/}: the job 'publish' starts differently from the text at the end of ci/publish-jobs.sh:" >&2
    diff <(echo "$want") <(echo "$head") >&2 || true
    exit 1
  fi
fi
jobs 1
exit 0

# --- the start of the job publish ---
  publish:
    name: publish to crates.io (${{ github.ref_name }}, ${{ inputs.auth }})
    needs: verify
    if: startsWith(github.ref, 'refs/tags/v')
    environment: crates-io
    runs-on: ubuntu-24.04
    timeout-minutes: 120
    permissions:
      contents: read
      id-token: write
    steps:

# --- the jobs ---
  release:
    name: publish the GitHub release (${{ github.ref_name }})
    needs: publish
    if: startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-24.04
    timeout-minutes: 10
    permissions:
      contents: write
    env:
      GH_TOKEN: ${{ github.token }}
      GH_REPO: ${{ github.repository }}
    steps:
      - uses: actions/download-artifact@<sha>
        with:
          name: tested
          path: tested
      - name: make the draft public, if its files are the tested ones
        shell: bash
        run: |
          gh release download "$GITHUB_REF_NAME" --dir draft
          if ! diff -r tested draft; then
            echo "::error::the files of the release $GITHUB_REF_NAME are not the ones its release run tested"
            exit 1
          fi
          if [ "$(gh release view "$GITHUB_REF_NAME" --json isDraft --jq .isDraft)" = true ]; then
            gh release edit "$GITHUB_REF_NAME" --verify-tag --draft=false
          fi
  image:
    name: publish the container image (${{ github.ref_name }})
    needs: [image-build, release]
    if: startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-24.04
    timeout-minutes: 15
    permissions:
      packages: write
    env:
      GH_TOKEN: ${{ github.token }}
      DIGEST: ${{ needs.image-build.outputs.digest }}
    steps:
      - uses: actions/download-artifact@<sha>
        with:
          name: image
      - name: copy the checked image to ghcr.io
        shell: bash
        run: |
          version=${GITHUB_REF_NAME#v}
          if [ "$(skopeo inspect --raw oci-archive:image.tar | sha256sum | cut -d' ' -f1)" != "${DIGEST#sha256:}" ]; then
            echo "::error::the image is not the one that was checked"
            exit 1
          fi
          if tags=$(gh api --paginate "orgs/taktsim/packages/container/taktsim/versions" --jq '.[].metadata.container.tags[]' 2>error); then
            if grep -qxF -- "$version" <<<"$tags"; then
              published=$(skopeo inspect --raw "docker://ghcr.io/taktsim/taktsim:$version" | sha256sum | cut -d' ' -f1)
              if [ "$published" = "${DIGEST#sha256:}" ]; then
                echo "ghcr.io/taktsim/taktsim:$version is already this image"
                exit 0
              fi
              echo "::error::another image is already published as ghcr.io/taktsim/taktsim:$version"
              exit 1
            fi
          elif ! grep -qF '(HTTP 404)' error; then
            echo "::error::GitHub does not say which versions are published: $(cat error)"
            exit 1
          fi
          skopeo login --username "$GITHUB_ACTOR" --password-stdin ghcr.io <<<"$GH_TOKEN"
          skopeo copy --all --preserve-digests oci-archive:image.tar "docker://ghcr.io/taktsim/taktsim:$version"
          skopeo logout ghcr.io
