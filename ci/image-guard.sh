#!/usr/bin/env bash
# Publishing a container image is the owner's (CLAUDE.md, Roles). This check
# fails if the workflows or the CI scripts gain a way to do it, except through
# the one path the owner allowed, .github/workflows/publish-image.yml (ADR-0059).
#
# Everywhere but there: a login to a registry; a push (`docker push`, `buildx
# build --push`, `type=registry`, `skopeo copy` to `docker://`, `crane`, `oras`,
# the Docker actions); `packages: write` or `write-all`, with which any workflow
# could push to GitHub's own registry; Quay's trusted publishing.
#
# There, only if all of these hold:
# - its only trigger is `workflow_dispatch`; its top-level permissions are
#   exactly `contents: read`; no top-level key but name, on, permissions,
#   concurrency, env and jobs;
# - no secret, no `packages:`, no YAML anchor or alias, no quoted key, no step or
#   mapping in flow style; every action pinned by a full commit SHA;
# - only the job `publish` logs in, pushes or has `id-token`, and it has
#   `needs: [verify, check]`, `if: github.ref == 'refs/heads/main'`,
#   `environment: quay`, an `ubuntu-*` runner, `id-token: write` as its only
#   permission, and no other keys than name, timeout-minutes, env and steps;
# - that job runs no action but actions/download-artifact, so no checkout and no
#   cache, and no program but skopeo, curl, jq, sha256sum and cut (with echo,
#   exit and the shell's own words), so nothing from the repository or the image
#   runs beside the login;
# - it pushes only with `skopeo copy --all --preserve-digests
#   oci-archive:image.tar`, to quay.io/$REPOSITORY:$VERSION, after comparing the
#   image's digest with the one `verify` built;
# - the job `verify` runs `git merge-base --is-ancestor ... origin/main` and this
#   guard.
#
# A line whose first word starts with `#` is a comment and is not read. Like
# ci/release-guard.sh it matches text, so it is a second line of defence; the
# first is that quay.io gives a login only to a job in the environment `quay`,
# which waits for the owner's approval and accepts only `main`.
# Usage: ci/image-guard.sh [root]   (default: the repository)
set -euo pipefail
root=${1:-$(cd "$(dirname "$0")/.." && pwd)}
name=.github/workflows/publish-image.yml
file=$root/$name

fail=0
err() { echo "error: $1: $2" >&2; fail=1; }

push='(docker|podman|buildah|skopeo|crane|oras|regctl)["'\'']?[[:space:]]+(image[[:space:]]+|manifest[[:space:]]+|auth[[:space:]]+)?(push|login)|--push([^a-z-]|$)|type=registry|push=true|push:[[:space:]]*true|skopeo[[:space:]]+(copy|sync).*docker://|(^|[^a-z])(crane|oras|regctl)[[:space:]]|docker/(login|build-push|bake)-action|imagetools[[:space:]]+create|federation/robot'
grant='packages["'\'']?:[[:space:]]*["'\'']?write|write-all'

read_file=0
for f in "$root"/.github/workflows/*.yml "$root"/.github/workflows/*.yaml "$root"/ci/*.sh; do
  [ -f "$f" ] || continue
  case "$(basename "$f")" in *-guard.sh | *-guard-test.sh) continue ;; esac
  [ "$f" != "$file" ] || continue
  read_file=$((read_file + 1))
  while IFS= read -r hit; do
    err "${f#"$root"/}:$hit" "a way to publish an image (only $name may)"
  done < <(grep -nE -- "$push|$grant" "$f" | grep -vE '^[0-9]+:[[:space:]]*#' || true)
done

if [ ! -f "$file" ]; then
  [ "$fail" -eq 0 ] || exit 1
  echo "image guard: nothing publishes an image ($read_file files read)"
  exit 0
fi

# Without comments and empty lines.
text=$(tr -d '\r' <"$file" | grep -vE '^[[:space:]]*(#|$)' | sed -E 's/[[:space:]]+#.*$//')
bad() { err "$name" "$1"; }
# Fails with <message> if a line of <text> matches <regex>.
none() { if grep -qE -- "$2" <<<"$1"; then bad "$3: $(grep -m1 -E -- "$2" <<<"$1" | sed 's/^ *//')"; fi; }
# Fails unless <text> has exactly the line <line>.
has() { grep -qxF -- "$2" <<<"$1" || bad "$3 lacks the line '$(sed 's/^ *//' <<<"$2")'"; }
# The block below a key: the lines after <line>, up to one indented no deeper.
block() {
  awk -v key="$2" '
    $0 == key { on = 1; match($0, /^ */); depth = RLENGTH; next }
    on { match($0, /^ */); if (RLENGTH <= depth) exit; print }' <<<"$1"
}

none "$text" $'\t' "a tab"
none "$text" 'secrets' "a secret"
none "$text" "$grant|packages" "a grant for packages"
none "$text" 'pull_request' "a trigger from a pull request"
none "$text" '^[[:space:]]*(-[[:space:]]+)?([A-Za-z0-9_-]+:[[:space:]]+)?[&*][A-Za-z0-9_-]+[[:space:]]*$|<<:' "a YAML anchor or alias"
none "$text" '^[[:space:]]*(-[[:space:]]+)?["'\''][^"'\'']*["'\''][[:space:]]*:' "a quoted key"
none "$text" '^[[:space:]]*(-[[:space:]]+)?([A-Za-z0-9_-]+:[[:space:]]+)?\{|^[[:space:]]*-[[:space:]]*\[' "flow style"
none "$(grep -E 'uses[[:space:]]*:' <<<"$text" | grep -vE '^ +(- )?uses: [A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}$' || true)" '.' "an action not pinned by a full commit SHA"

top=$(grep -E '^[^ ]' <<<"$text" | sed 's/:.*//' | sort | tr '\n' ' ')
[ "$top" = "concurrency env jobs name on permissions " ] || bad "its top-level keys are '$top'"
[ "$(block "$text" 'on:' | grep -E '^  [^ ]')" = '  workflow_dispatch:' ] || bad "its only trigger must be workflow_dispatch"
[ "$(block "$text" 'permissions:')" = '  contents: read' ] || bad "its top-level permissions must be exactly 'contents: read'"

job=$(block "$text" '  publish:')
verify=$(block "$text" '  verify:')
# Everything but the job publish: the same rules as for any other file.
rest=$(awk '/^  publish:$/ { off = 1; next } /^ ? ?[^ ]/ { off = 0 } !off' <<<"$text")
none "$rest" "$push|id-token|ACTIONS_ID_TOKEN" "a login or a push outside the job publish"
grep -qE '^ +(if ! )?git merge-base --is-ancestor [^#]*origin/main' <<<"$verify" ||
  bad "the job verify does not run 'git merge-base --is-ancestor ... origin/main'"
grep -qE '^ +(- )?run: ci/image-guard\.sh$' <<<"$verify" || bad "the job verify does not run ci/image-guard.sh"

keys=$(grep -E '^    [^ ]' <<<"$job" | sed 's/^ *//; s/:.*//' | sort | tr '\n' ' ')
[ "$keys" = "env environment if name needs permissions runs-on steps timeout-minutes " ] || bad "the job publish has the keys '$keys'"
has "$job" '    needs: [verify, check]' "the job publish"
has "$job" "    if: github.ref == 'refs/heads/main'" "the job publish"
has "$job" '    environment: quay' "the job publish"
grep -qE '^    runs-on: ubuntu-[0-9]+\.[0-9]+$' <<<"$job" || bad "the job publish is not on a GitHub-hosted ubuntu runner"
[ "$(block "$job" '    permissions:')" = '      id-token: write' ] || bad "the job publish may have only 'id-token: write'"
none "$(grep 'uses:' <<<"$job" | grep -v ' actions/download-artifact@' || true)" '.' "the job publish uses another action than actions/download-artifact"

# What the job publish runs: the first word of each line and of each part of a
# pipe or a substitution.
steps=$(block "$job" '    steps:')
[ "$(grep -c 'run:' <<<"$steps")" -eq 1 ] || bad "the job publish must have exactly one 'run:'"
script=$(block "$steps" '        run: |')
[ -n "$script" ] || bad "the job publish's 'run:' is not a block ('run: |')"
words=$(sed -E 's/\$\(/\n/g; s/(\|\||&&|\||;|`|<\(|>\()/\n/g' <<<"$script" |
  sed -E 's/^[[:space:]]*//; s/^((if|then|else|elif|do|while|!)[[:space:]]+)+//; s/^[A-Za-z_]+=//; s/^"?\[.*/[/' |
  awk 'NF { print $1 }' | sort -u)
while IFS= read -r w; do
  case "$w" in
    skopeo | curl | jq | sha256sum | cut | echo | exit | fi | then | '[' | ')') ;;
    *) bad "the job publish runs something other than skopeo, curl, jq, sha256sum and cut: '$w'" ;;
  esac
done <<<"$words"
none "$script" '\\$' "a line of the job publish continued with a backslash"
copies=$(grep -E 'skopeo[[:space:]]+(copy|sync|delete)' <<<"$script" | sed 's/^ *//' || true)
[ "$copies" = 'skopeo copy --all --preserve-digests oci-archive:image.tar "docker://quay.io/$REPOSITORY:$VERSION"' ] ||
  bad "the job publish must push once, the checked image: '$copies'"
none "$(grep -oE 'https?://[^ "]*' <<<"$script" | grep -vx 'https://quay.io/oauth2/federation/robot/token' || true)" '.' "the job publish calls another address"
none "$(grep -E 'skopeo login' <<<"$script" | grep -vE ' quay\.io <<<"\$login"$' || true)" '.' "a login to another registry than quay.io"
has "$job" '      DIGEST: ${{ needs.verify.outputs.digest }}' "the job publish"
grep -q '!= "${DIGEST#sha256:}"' <<<"$script" || bad "the job publish does not compare the image's digest with verify's"

[ "$fail" -eq 0 ] || exit 1
echo "image guard: only $name publishes an image, and it meets every condition ($((read_file + 1)) files read)"
