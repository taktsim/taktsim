#!/usr/bin/env bash
# Publishing a container image is the owner's (CLAUDE.md, Roles). This check
# fails if the workflows or the CI scripts gain a way to do it, except through
# the one path the owner allowed: the job `image` of publish.yml, whose text
# ci/publish-jobs.sh fixes (ADR-0059). ci/release-guard.sh holds the rest of
# publish.yml to its conditions (ADR-0032 §2).
#
# Everywhere but there: a login to a registry; a push (`docker push`, `buildx
# build --push`, `type=registry`, `skopeo copy` to `docker://`, `crane`, `oras`,
# the usual actions), also with options in between or continued on the next line;
# `packages: write` or `write-all`, with which any workflow could push to
# GitHub's registry; Quay's trusted publishing.
#
# A line whose first word starts with `#` is a comment and is not read. The check
# matches text, and it misses a command built from variables, an unlisted program
# or action, a script outside ci/, a local action, and a registry's API called
# directly. Nor can it see a workflow on a branch that is not merged, which GitHub
# would let publish (ADR-0059 §5, accepted by the owner).
# Usage: ci/image-guard.sh [root]   (default: the repository)
set -euo pipefail
root=${1:-$(cd "$(dirname "$0")/.." && pwd)}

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
  read_file=$((read_file + 1))
  shown=${f#"$root"/}
  if [ "$shown" = .github/workflows/publish.yml ]; then
    # Without the jobs `release` and `image`, if their text is the fixed one.
    if "$(dirname "$0")/publish-jobs.sh" "$f" >"$tmp/publish.yml"; then f=$tmp/publish.yml; else fail=1; fi
  fi
  while IFS= read -r hit; do
    err "$shown: $hit" "a way to publish an image (only the job image of publish.yml may)"
  done < <(code "$f" | grep -E -- "$push|$grant" || true)
  case "$f" in *.yml | *.yaml)
    while IFS= read -r hit; do
      err "$shown: $hit" "a grant for packages, other than 'packages: read'"
    done < <(code "$f" | grants) ;;
  esac
done

[ "$fail" -eq 0 ] || exit 1
echo "image guard: only the job image of publish.yml can publish an image ($read_file files read)"
