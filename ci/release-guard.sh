#!/usr/bin/env bash
# Publishing to crates.io or PyPI, and a release anyone can see, are the owner's
# (CLAUDE.md, Roles). This check fails if the workflows or the CI scripts gain a
# way to do either, except through the one path the owner allowed (ADR-0032):
#
# Everywhere:
# - `cargo login`, `CARGO_REGISTRIES_*`;
# - a PyPI upload (`maturin publish`, `twine upload`, the PyPA publish action);
# - `gh release create` without `--draft`, `gh release edit`, `--draft=false`, or
#   the releases API called directly;
# - in the release workflow: any secret, or `id-token: write` (what trusted
#   publishing to crates.io and PyPI needs).
# Everywhere but .github/workflows/publish.yml:
# - `cargo publish` without `--dry-run`, or CARGO_REGISTRY_TOKEN.
#
# .github/workflows/publish.yml may publish crates, and only if all of these hold
# (ADR-0032 §2); any one missing fails:
# - its only trigger is `workflow_dispatch` (no push, pull request or schedule);
# - its top-level permissions are exactly `contents: read`;
# - a job that publishes (one that mentions `cargo publish`, CARGO_REGISTRY_TOKEN,
#   a secret, `id-token` or the crates.io auth action) has `environment: crates-io`,
#   `if: startsWith(github.ref, 'refs/tags/v')`, a GitHub-hosted `ubuntu-*`
#   runner, job permissions of `contents: read` and `id-token: write` only, and
#   no other job keys than name, if, needs, environment, runs-on, timeout-minutes,
#   permissions, concurrency, env and steps (so no container, no services, no
#   reusable workflow);
# - nothing that publishes appears outside such a job;
# - the token is `secrets.CRATES_IO_TOKEN` (the environment's secret) or
#   `steps.auth.outputs.token` (the auth action's), and no other secret is named;
# - `cargo publish` carries `--no-verify`, so no build script runs while a token
#   is there (the packages are built in a job without one);
# - every action is pinned by a full commit SHA;
# - no `pull_request_target`, no `secrets: inherit`, no YAML anchors or aliases.
#
# A line whose first word starts with `#` is a comment and is not read.
#
# It matches text, line by line, and expects the two-space indentation of this
# repository's workflows; anything it does not recognise in publish.yml fails.
# It is defence in depth, not proof. It misses a command split across lines with
# `\`, built from variables (`$cmd publish`) or aliases, run from a file it does
# not read (Python, a Makefile, a script outside ci/, an action from elsewhere),
# or calling crates.io's or GitHub's HTTP API by another spelling. The first lines
# of defence are on GitHub and crates.io: no job but the `crates-io`
# environment's is given a token, and that environment waits for the owner's
# approval and accepts only tags `v*` (ADR-0032 §3).
# Usage: ci/release-guard.sh [root]   (default: the repository)
set -euo pipefail
root=${1:-$(cd "$(dirname "$0")/.." && pwd)}
publish_name=.github/workflows/publish.yml

fail=0
err() { echo "error: $1:$2: $3" >&2; fail=1; }

# The files read: every workflow and every CI script but this one and its test.
files=()
for f in "$root"/.github/workflows/*.yml "$root"/ci/*.sh; do
  [ -f "$f" ] || continue
  case "$(basename "$f")" in release-guard.sh | release-guard-test.sh) continue ;; esac
  files+=("$f")
done

for f in "${files[@]}"; do
  name=${f#"$root"/}
  n=0
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    [[ $line =~ ^[[:space:]]*# ]] && continue
    if [ "$name" != "$publish_name" ]; then
      if [[ $line == *"cargo publish"* && $line != *"--dry-run"* ]]; then
        err "$name" "$n" "cargo publish without --dry-run (only $publish_name may publish)"
      fi
      if [[ $line == *CARGO_REGISTRY_TOKEN* ]]; then
        err "$name" "$n" "a registry token (only $publish_name may have one)"
      fi
    fi
    case "$line" in
      *"cargo login"* | *CARGO_REGISTRIES_*)
        err "$name" "$n" "a registry login or token" ;;
      *"maturin publish"* | *"maturin upload"* | *"twine upload"* | *"gh-action-pypi-publish"*)
        err "$name" "$n" "an upload to PyPI" ;;
    esac
    if [[ $line == *"gh release create"* && $line != *"--draft"* ]]; then
      err "$name" "$n" "gh release create without --draft"
    fi
    case "$line" in
      *"gh release edit"* | *"--draft=false"* | *"draft: false"* | *"/releases"*)
        err "$name" "$n" "a release made public or edited" ;;
    esac
  done <"$f"
done

release=$root/.github/workflows/release.yml
if [ -f "$release" ]; then
  n=0
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    [[ $line =~ ^[[:space:]]*# ]] && continue
    case "$line" in
      *"secrets."*) err ".github/workflows/release.yml" "$n" "a secret in the release rehearsal" ;;
      *"id-token:"*) err ".github/workflows/release.yml" "$n" "id-token, what trusted publishing needs" ;;
    esac
  done <"$release"
else
  err ".github/workflows/release.yml" 0 "missing"
fi

# --- The one publishing path: .github/workflows/publish.yml (ADR-0032 §2) ---

# The patterns, held in variables so the shell does not reinterpret them.
re_top_key='^["'\'']?([A-Za-z_-]+)["'\'']?:[[:space:]]*([^#]*[^#[:space:]])?[[:space:]]*(#.*)?$'
re_indent2='^  [^[:space:]]'
re_indent4='^    [^[:space:]]'
re_key2='^  ([A-Za-z0-9_-]+):[[:space:]]*(#.*)?$'
re_key2_value='^  ([a-z-]+):[[:space:]]*([a-z-]+)[[:space:]]*(#.*)?$'
re_key4='^    ([A-Za-z_-]+):[[:space:]]*([^#]*[^#[:space:]])?[[:space:]]*(#.*)?$'
re_env_name='^      name:[[:space:]]*crates-io[[:space:]]*(#.*)?$'
re_job_perm='^      (contents:[[:space:]]+read|id-token:[[:space:]]+write)[[:space:]]*(#.*)?$'
re_anchor='^[[:space:]]*(-[[:space:]]+)?([A-Za-z0-9_-]+:[[:space:]]+)?[&*][A-Za-z0-9_-]+[[:space:]]*(#.*)?$'
re_merge='^[[:space:]]*(-[[:space:]]+)?<<:'
re_uses='^[[:space:]]*(-[[:space:]]+)?uses:[[:space:]]*([^[:space:]#]+)'
re_pinned='^[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}$'
re_token='^[[:space:]]+CARGO_REGISTRY_TOKEN:[[:space:]]+\$\{\{(.*)\}\}[[:space:]]*$'
re_inherit='secrets:[[:space:]]*inherit'
re_runner='^ubuntu-([0-9]+\.[0-9]+|latest)$'
tag_if="startsWith(github.ref, 'refs/tags/v')"

# The parts of a CARGO_REGISTRY_TOKEN expression that may appear: the two token
# sources, the dispatch input that chooses between them, and the operators.
token_expr_ok() {
  local e=$1
  e=${e//secrets.CRATES_IO_TOKEN/}
  e=${e//steps.auth.outputs.token/}
  e=${e//"inputs.auth == 'token'"/}
  e=${e//"inputs.auth == 'trusted'"/}
  e=${e//&&/}
  e=${e//||/}
  e=${e//[()[:space:]]/}
  [ -z "$e" ]
}

# What one publishing job must have; called when the job ends.
check_job() {
  [ -n "$job" ] || return 0
  [ "$job_publishes" = yes ] || return 0
  [ "$job_env" = yes ] ||
    err "$publish_name" "$job_line" "job '$job' publishes but is not in 'environment: crates-io'"
  [ "$job_if" = yes ] ||
    err "$publish_name" "$job_line" "job '$job' publishes but lacks \"if: $tag_if\""
  [ "$job_runner" = yes ] ||
    err "$publish_name" "$job_line" "job '$job' publishes but not on a GitHub-hosted ubuntu runner"
  [ -z "$job_bad_key" ] ||
    err "$publish_name" "$job_line" "job '$job' publishes and has '$job_bad_key:', which a publishing job may not"
}

publish=$root/$publish_name
if [ -f "$publish" ]; then
  top=""                 # the current top-level key
  on_value="" on_keys="" # the trigger, on one line or as keys under `on:`
  perms_seen=no perms="" # the top-level permissions
  job="" job_line=0 job_publishes=no job_env=no job_if=no job_runner=no job_bad_key=""
  in_job_perms=no in_job_env=no
  n=0
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    line=${line%$'\r'}
    [[ $line =~ ^[[:space:]]*# ]] && continue
    [[ $line =~ ^[[:space:]]*$ ]] && continue

    # Anywhere in the file.
    if [[ $line == *pull_request_target* ]]; then
      err "$publish_name" "$n" "pull_request_target"
    fi
    if [[ $line =~ $re_inherit ]]; then
      err "$publish_name" "$n" "secrets: inherit"
    fi
    rest=${line//secrets.CRATES_IO_TOKEN/}
    if [[ $rest == *secrets* ]]; then
      err "$publish_name" "$n" "a secret other than secrets.CRATES_IO_TOKEN"
    fi
    if [[ $line =~ $re_anchor || $line =~ $re_merge ]]; then
      err "$publish_name" "$n" "a YAML anchor, alias or merge key"
    fi
    if [[ $line =~ $re_uses ]]; then
      ref=${BASH_REMATCH[2]}
      [[ $ref =~ $re_pinned ]] ||
        err "$publish_name" "$n" "an action not pinned by a full commit SHA: $ref"
    fi
    if [[ $line == *"cargo publish"* && $line != *"--dry-run"* && $line != *"--no-verify"* ]]; then
      err "$publish_name" "$n" "cargo publish without --no-verify: build scripts would run beside the token"
    fi
    if [[ $line == *CARGO_REGISTRY_TOKEN* ]]; then
      if ! [[ $line =~ $re_token ]] || ! token_expr_ok "${BASH_REMATCH[1]}"; then
        err "$publish_name" "$n" "CARGO_REGISTRY_TOKEN from another source than secrets.CRATES_IO_TOKEN or steps.auth.outputs.token"
      fi
    fi
    marks=no
    case "$line" in
      *"cargo publish"* | *CARGO_REGISTRY_TOKEN* | *secrets* | *id-token* | *crates-io-auth-action*) marks=yes ;;
    esac

    # A top-level key.
    if [[ $line =~ ^[^[:space:]] ]]; then
      check_job
      job="" in_job_perms=no in_job_env=no
      if [[ $line =~ $re_top_key ]]; then
        top=${BASH_REMATCH[1]}
        value=${BASH_REMATCH[2]}
        case "$top" in
          on) on_value=$value ;;
          permissions)
            perms_seen=yes
            [ -z "$value" ] ||
              err "$publish_name" "$n" "top-level permissions must be the block 'contents: read', not '$value'" ;;
        esac
      else
        top=""
        err "$publish_name" "$n" "a top-level line the guard does not recognise"
      fi
      [ "$marks" = no ] || err "$publish_name" "$n" "publishing outside a job"
      continue
    fi

    case "$top" in
      on)
        if [[ $line =~ $re_indent2 ]]; then
          if [[ $line =~ ^\ \ ([A-Za-z_-]+): ]]; then
            on_keys+="${BASH_REMATCH[1]} "
          else
            on_keys+="? "
          fi
        fi ;;
      permissions)
        if [[ $line =~ $re_key2_value ]]; then
          perms+="${BASH_REMATCH[1]}: ${BASH_REMATCH[2]};"
        else
          perms+="?;"
        fi ;;
      jobs) ;;
      *) [ "$marks" = no ] || err "$publish_name" "$n" "publishing outside a job" ;;
    esac
    [ "$top" = jobs ] || continue

    # Under `jobs:`: a job id at two spaces, its keys at four.
    if [[ $line =~ $re_indent2 ]]; then
      check_job
      in_job_perms=no in_job_env=no
      if [[ $line =~ $re_key2 ]]; then
        job=${BASH_REMATCH[1]} job_line=$n
        job_publishes=no job_env=no job_if=no job_runner=no job_bad_key=""
      else
        job=""
        err "$publish_name" "$n" "a job the guard does not recognise (write it as a block)"
      fi
      continue
    fi
    if [ -z "$job" ]; then
      [ "$marks" = no ] || err "$publish_name" "$n" "publishing outside a job"
      continue
    fi
    [ "$marks" = no ] || job_publishes=yes

    if [[ $line =~ $re_indent4 ]]; then
      in_job_perms=no in_job_env=no
      key="?" value=""
      if [[ $line =~ $re_key4 ]]; then
        key=${BASH_REMATCH[1]} value=${BASH_REMATCH[2]}
      fi
      case "$key" in
        environment)
          if [ "$value" = crates-io ]; then
            job_env=yes
          elif [ -z "$value" ]; then
            in_job_env=yes
          fi ;;
        if)
          if [ "$value" = "$tag_if" ] || [ "$value" = "\${{ $tag_if }}" ]; then job_if=yes; fi ;;
        runs-on)
          if [[ $value =~ $re_runner ]]; then job_runner=yes; fi ;;
        permissions)
          if [ -z "$value" ]; then
            in_job_perms=yes
          else
            err "$publish_name" "$n" "job permissions must be a block of 'contents: read' and 'id-token: write'"
          fi ;;
        name | needs | timeout-minutes | concurrency | env | steps) ;;
        *) [ -n "$job_bad_key" ] || job_bad_key=$key ;;
      esac
      continue
    fi
    if [ "$in_job_env" = yes ] && [[ $line =~ $re_env_name ]]; then
      job_env=yes
    fi
    if [ "$in_job_perms" = yes ] && ! [[ $line =~ $re_job_perm ]]; then
      err "$publish_name" "$n" "a job permission other than 'contents: read' and 'id-token: write'"
    fi
  done <"$publish"
  check_job

  on_ok=no
  case "$on_value" in
    workflow_dispatch | "[workflow_dispatch]") [ -n "$on_keys" ] || on_ok=yes ;;
    "") [ "$on_keys" != "workflow_dispatch " ] || on_ok=yes ;;
  esac
  [ "$on_ok" = yes ] ||
    err "$publish_name" 0 "its only trigger must be workflow_dispatch (found: '$on_value$on_keys')"
  if [ "$perms_seen" != yes ] || [ "$perms" != "contents: read;" ]; then
    err "$publish_name" 0 "top-level permissions must be exactly 'contents: read'"
  fi
fi

if [ "$fail" -ne 0 ]; then
  exit 1
fi
if [ -f "$publish" ]; then
  echo "release guard: only $publish_name publishes, and it meets every condition (${#files[@]} files read)"
else
  echo "release guard: no path publishes anything (${#files[@]} files read)"
fi
