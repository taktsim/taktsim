#!/usr/bin/env bash
# Publishing a container image is the owner's (CLAUDE.md, Roles). This check
# fails if the workflows or the CI scripts gain a way to do it, except through
# the paths the owner allowed: .github/workflows/publish-image.yml, and the job
# `image` of publish.yml, whose text ci/publish-jobs.sh fixes (ADR-0059).
#
# Everywhere but there: a login to a registry; a push (`docker push`, `buildx
# build --push`, `type=registry`, `skopeo copy` to `docker://`, `crane`, `oras`,
# the usual actions), also with options in between or continued on the next line;
# `packages: write` or `write-all`, with which any workflow could push to
# GitHub's registry; Quay's trusted publishing.
#
# There, only if all of these hold:
# - its only trigger is `workflow_dispatch`; its top-level permissions are
#   exactly `contents: read`, its top-level env exactly VERSION and REPOSITORY;
#   no top-level key but name, on, permissions, concurrency, env and jobs;
# - no secret, no YAML anchor or alias, no quoted key, no step or
#   mapping in flow style; every action pinned by a full commit SHA;
# - the job `publish` is, word for word, the text at the end of this file
#   (without comments; the action's SHA may change). So every change to what runs
#   beside the login is made twice, and seen twice;
# - no other job logs in, pushes, or has `id-token` or more than `packages: read`;
# - the job `verify` runs `git merge-base --is-ancestor ... origin/main` and this
#   guard.
#
# A line whose first word starts with `#` is a comment and is not read. Outside
# the job `publish` it matches text, and it misses a command built from variables,
# an unlisted program or action, a script outside ci/, a local action, and a
# registry's API called directly. Nor can it see a workflow on a branch that is
# not merged, which GitHub would let publish (ADR-0059 §5, accepted by the owner).
# Usage: ci/image-guard.sh [root]   (default: the repository)
set -euo pipefail
root=${1:-$(cd "$(dirname "$0")/.." && pwd)}
name=.github/workflows/publish-image.yml
file=$root/$name

fail=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
err() { echo "error: $1: $2" >&2; fail=1; }

tool='(^|[^A-Za-z0-9_.-])(docker|podman|buildah|skopeo|crane|oras|regctl)["'\'']?[[:space:]]'
push="$tool([^|;]*[[:space:]\"'])?(push|login)([[:space:]\"']|\$)"
push+="|$tool.*(copy|sync|create).*(docker://|(-t|--tag)[[:space:]=])|(^|[^A-Za-z0-9_.-])(crane|oras|regctl)[[:space:]]"
push+='|--push([^a-z-]|$)|type=registry|push=true|push:[[:space:]]*true|docker/(login|build-push|bake)-action|redhat-actions/|federation/robot'
grant='packages["'\'']?:[[:space:]]*["'\'']?write|write-all'

# A file without comments and empty lines, with continued lines joined.
code() { tr -d '\r' <"$1" | grep -vE '^[[:space:]]*(#|$)' | sed -E ':a; /\\$/ { N; s/\\\n[[:space:]]*/ /; ta }'; }

# Every line that grants something for packages and is not just `packages: read`,
# however it is quoted, spaced or continued on the next line.
grants() { grep -E "packages[\"']?[[:space:]]*:" | grep -vE '^ +packages: read$' || true; }

read_file=0
for f in "$root"/.github/workflows/*.yml "$root"/.github/workflows/*.yaml "$root"/ci/*.sh; do
  [ -f "$f" ] || continue
  case "$(basename "$f")" in
    release-guard.sh | release-guard-test.sh | image-guard.sh | image-guard-test.sh | publish-jobs.sh) continue ;;
  esac
  [ "$f" != "$file" ] || continue
  read_file=$((read_file + 1))
  shown=${f#"$root"/}
  if [ "$shown" = .github/workflows/publish.yml ]; then
    # Without the jobs `release` and `image`, if their text is the fixed one.
    if "$(dirname "$0")/publish-jobs.sh" "$f" >"$tmp/publish.yml"; then f=$tmp/publish.yml; else fail=1; fi
  fi
  while IFS= read -r hit; do
    err "$shown: $hit" "a way to publish an image (only $name may)"
  done < <(code "$f" | grep -E -- "$push|$grant" || true)
  case "$f" in *.yml | *.yaml)
    while IFS= read -r hit; do
      err "$shown: $hit" "a grant for packages, other than 'packages: read'"
    done < <(code "$f" | grants) ;;
  esac
done

if [ ! -f "$file" ]; then
  [ "$fail" -eq 0 ] || exit 1
  echo "image guard: nothing publishes an image ($read_file files read)"
  exit 0
fi

text=$(code "$file" | sed -E 's/[[:space:]]+#.*$//')
bad() { err "$name" "$1"; }
# Fails with <message> if a line of <text> matches <regex>.
none() { if grep -qE -- "$2" <<<"$1"; then bad "$3: $(grep -m1 -E -- "$2" <<<"$1" | sed 's/^ *//')"; fi; }
# The block below a key: the lines after <line>, up to one indented no deeper.
block() {
  awk -v key="$2" '
    $0 == key { on = 1; match($0, /^ */); depth = RLENGTH; next }
    on { match($0, /^ */); if (RLENGTH <= depth) exit; print }' <<<"$1"
}

none "$text" $'\t' "a tab"
none "$text" 'secrets' "a secret"
none "$text" 'write-all' "a grant of every permission"
none "$text" 'pull_request' "a trigger from a pull request"
none "$text" '^[[:space:]]*(-[[:space:]]+)?([A-Za-z0-9_-]+:[[:space:]]+)?[&*][A-Za-z0-9_-]+[[:space:]]*$|<<:' "a YAML anchor or alias"
none "$text" '^[[:space:]]*(-[[:space:]]+)?["'\''][^"'\'']*["'\''][[:space:]]*:' "a quoted key"
none "$text" '^[[:space:]]*(-[[:space:]]+)?([A-Za-z0-9_-]+:[[:space:]]+)?\{|^[[:space:]]*-[[:space:]]*\[' "flow style"
none "$(grep -E 'uses[[:space:]]*:' <<<"$text" | grep -vE '^ +(- )?uses: [A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}$' || true)" '.' "an action not pinned by a full commit SHA"

top=$(grep -E '^[^ ]' <<<"$text" | sed 's/:.*//' | sort | tr '\n' ' ')
[ "$top" = "concurrency env jobs name on permissions " ] || bad "its top-level keys are '$top'"
[ "$(block "$text" 'on:' | grep -E '^  [^ ]')" = '  workflow_dispatch:' ] || bad "its only trigger must be workflow_dispatch"
[ "$(block "$text" 'permissions:')" = '  contents: read' ] || bad "its top-level permissions must be exactly 'contents: read'"

[ "$(block "$text" 'env:')" = $'  VERSION: ${{ inputs.version }}\n  REPOSITORY: taktsim/taktsim' ] || bad "its top-level env must be exactly VERSION and REPOSITORY"

verify=$(block "$text" '  verify:')
# Everything but the job publish: the same rules as for any other file.
rest=$(awk '/^  publish:$/ { off = 1; next } /^ ? ?[^ ]/ { off = 0 } !off' <<<"$text")
none "$rest" "$push|id-token|ACTIONS_ID_TOKEN" "a login or a push outside the job publish"
none "$(grants <<<"$rest")" '.' "a grant for packages outside the job publish"
grep -qE '^ +(if ! )?git merge-base --is-ancestor [^#]*origin/main' <<<"$verify" ||
  bad "the job verify does not run 'git merge-base --is-ancestor ... origin/main'"
grep -qE '^ +(- )?run: ci/image-guard\.sh$' <<<"$verify" || bad "the job verify does not run ci/image-guard.sh"

# The job publish, word for word.
want=$(sed '1,/^# --- the job publish ---$/d' "$0")
got=$(block "$text" '  publish:' | sed -E 's/@[0-9a-f]{40}$/@<sha>/')
if [ "$got" != "$want" ]; then
  bad "the job publish differs from the text at the end of ci/image-guard.sh:"
  diff <(echo "$want") <(echo "$got") >&2 || true
fi

[ "$fail" -eq 0 ] || exit 1
echo "image guard: only $name publishes an image, and it meets every condition ($((read_file + 1)) files read)"
exit 0

# --- the job publish ---
    name: publish to ghcr.io (${{ inputs.version }})
    needs: [verify, check]
    if: github.ref == 'refs/heads/main'
    environment: ghcr
    runs-on: ubuntu-24.04
    timeout-minutes: 15
    permissions:
      packages: write
    env:
      GH_TOKEN: ${{ github.token }}
      DIGEST: ${{ needs.verify.outputs.digest }}
    steps:
      - uses: actions/download-artifact@<sha>
        with:
          name: image
      - name: copy the checked image to ghcr.io
        shell: bash
        run: |
          if [ "$(skopeo inspect --raw oci-archive:image.tar | sha256sum | cut -d' ' -f1)" != "${DIGEST#sha256:}" ]; then
            echo "::error::the image is not the one verify built"
            exit 1
          fi
          if tags=$(gh api --paginate "orgs/taktsim/packages/container/taktsim/versions" --jq '.[].metadata.container.tags[]' 2>error); then
            if grep -qxF -- "$VERSION" <<<"$tags"; then
              echo "::error::ghcr.io/$REPOSITORY:$VERSION is already published"
              exit 1
            fi
          elif ! grep -qF '(HTTP 404)' error; then
            echo "::error::GitHub does not say which versions are published: $(cat error)"
            exit 1
          fi
          skopeo login --username "$GITHUB_ACTOR" --password-stdin ghcr.io <<<"$GH_TOKEN"
          skopeo copy --all --preserve-digests oci-archive:image.tar "docker://ghcr.io/$REPOSITORY:$VERSION"
          skopeo logout ghcr.io
