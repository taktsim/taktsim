#!/usr/bin/env bash
# Publishing to crates.io or PyPI, and a release anyone can see, are the owner's
# (CLAUDE.md, Roles). This check fails if the workflows or the CI scripts gain a
# way to do either, except through the one path the owner allowed (ADR-0032):
#
# Everywhere:
# - `cargo login`, `CARGO_REGISTRIES_*`;
# - a PyPI upload (`maturin publish`, `twine upload`, the PyPA publish action);
# - `gh release create` without `--draft`, `gh release edit`, `--draft=false`, or
#   the releases API called directly (publish.yml's job `release` excepted, below);
# - in the release workflow: any secret, or `id-token: write` (what trusted
#   publishing to crates.io and PyPI needs).
# Everywhere but .github/workflows/publish.yml:
# - `cargo publish` without `--dry-run`, or CARGO_REGISTRY_TOKEN.
#
# After the crates, publish.yml may also make the GitHub release public and publish
# the container image, only in its jobs `release` and `image`, which are, word for
# word, the text in ci/publish-jobs.sh: that text needs the job `publish`, so
# nothing in it runs before the owner's approval. The rest of this script reads
# publish.yml without those two jobs.
#
# .github/workflows/publish.yml may publish crates, and only if all of these hold
# (ADR-0032 §2); any one missing fails:
# - its only trigger is `workflow_dispatch` (no push, pull request or schedule);
# - its top-level permissions are exactly `contents: read`;
# - its top-level keys are only name, run-name, on, permissions, concurrency, env
#   and jobs (so no `defaults`), and its top-level env only the five names it uses
#   (so no BASH_ENV, which would run a file beside every step);
# - a job that does not publish may also read (`actions: read`, `packages: read`),
#   and no job may write anything else;
# - a job that publishes (one that mentions `cargo publish`, CARGO_REGISTRY_TOKEN,
#   a secret, `id-token` or the crates.io auth action) has `environment: crates-io`,
#   `if: startsWith(github.ref, 'refs/tags/v')`, `needs: verify`, a GitHub-hosted
#   `ubuntu-*` runner, job permissions of `contents: read` and `id-token: write`
#   only, and no other job keys than name, if, needs, environment, runs-on,
#   timeout-minutes, permissions, concurrency, env and steps (so no container, no
#   services, no reusable workflow);
# - in such a job, every step is limited, because in trusted mode any step can
#   ask GitHub for the token (`id-token: write` covers the whole job), and in
#   token mode an earlier step could plant a program the publish step runs:
#   actions only from `actions/checkout` and `rust-lang/crates-io-auth-action`,
#   so no cache; the checkout's only inputs `persist-credentials: false` and
#   `fetch-depth`, and the auth action's none, so the job checks out the commit
#   verify built and asks crates.io itself; cargo only as `cargo publish --locked
#   --no-verify` and `cargo metadata --no-deps` (reads the manifests, builds and
#   runs nothing), so nothing compiles; no git command, so nothing else is
#   checked out; and no script from ci/. Cargo and git are matched also after
#   `;`, `&&`, `|`, `env` or `$(`, quoted, or by path (`~/.cargo/bin/cargo`).
#   Any other program a step runs (`curl | sh`, `python3`, `make`, `./x`,
#   `bash -c` with something else) is not matched: review catches it;
# - in such a job, no YAML flow collection (`{ }` or `[ ]` as a value), so every
#   key is on a line of its own where the guard reads it;
# - a job `verify`, which does not publish, has a line that runs `git merge-base
#   --is-ancestor ... origin/main` (the tagged commit is on main; not an echo or
#   a comment), and runs ci/publish-dry-run.sh and ci/release-guard.sh;
# - nothing that publishes appears outside such a job;
# - the token is `secrets.CRATES_IO_TOKEN` (the environment's secret) or
#   `steps.auth.outputs.token` (the auth action's), and no other secret is named;
# - `cargo publish` carries `--no-verify`, so no build script runs while a token
#   is there (the packages are built in a job without one);
# - every action is pinned by a full commit SHA, and a line with `uses:` that
#   the guard cannot read fails;
# - no step written in flow style (`- { ... }`) and no quoted key below the top
#   level (`"uses":`), anywhere;
# - no variable named INPUT_*, which would reach an action as an input;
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
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
err() { echo "error: $1:$2: $3" >&2; fail=1; }

# The files read: every workflow and every CI script but this one and its test.
files=()
for f in "$root"/.github/workflows/*.yml "$root"/ci/*.sh; do
  [ -f "$f" ] || continue
  case "$(basename "$f")" in release-guard.sh | release-guard-test.sh | publish-jobs.sh) continue ;; esac
  files+=("$f")
done

# publish.yml without the jobs `release` and `image`, whose text is fixed. If
# they differ from it, the whole file is read, and they fail as anywhere else.
publish=$root/$publish_name
if [ -f "$publish" ]; then
  if grep -qE '^  (release|image):' "$publish"; then later_jobs=yes; else later_jobs=no; fi
  if "$(dirname "$0")/publish-jobs.sh" "$publish" >"$tmp/publish.yml"; then
    publish=$tmp/publish.yml
  else
    fail=1
  fi
fi

for f in "${files[@]}"; do
  name=${f#"$root"/}
  n=0
  [ "$name" != "$publish_name" ] || f=$publish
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
re_job_read='^      (actions|packages):[[:space:]]+read[[:space:]]*(#.*)?$'
re_env_key='^  (CARGO_TERM_COLOR|CARGO_INCREMENTAL|CRATES|PLACEHOLDER|USER_AGENT):[[:space:]]'
re_anchor='^[[:space:]]*(-[[:space:]]+)?([A-Za-z0-9_-]+:[[:space:]]+)?[&*][A-Za-z0-9_-]+[[:space:]]*(#.*)?$'
re_merge='^[[:space:]]*(-[[:space:]]+)?<<:'
re_uses='^[[:space:]]*(-[[:space:]]+)?uses:[[:space:]]*([^[:space:]#]+)'
re_pinned='^[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}$'
re_token='^[[:space:]]+CARGO_REGISTRY_TOKEN:[[:space:]]+\$\{\{(.*)\}\}[[:space:]]*$'
re_inherit='secrets:[[:space:]]*inherit'
re_runner='^ubuntu-([0-9]+\.[0-9]+|latest)$'
re_step='^      - '
re_job_action='^(actions/checkout|rust-lang/crates-io-auth-action)@[0-9a-f]{40}$'
re_checkout='^actions/checkout@'
re_with='^      (- |  )with:[[:space:]]*(#.*)?$'
re_with_inline='^      (- |  )with:[[:space:]]*[^#[:space:]]'
re_checkout_input='^[[:space:]]+(persist-credentials:[[:space:]]*false|fetch-depth:[[:space:]]*[0-9]+)[[:space:]]*(#.*)?$'
re_no_credentials='^[[:space:]]+persist-credentials:[[:space:]]*false[[:space:]]*(#.*)?$'
# A command word, after the start of the line, a space, `;`, `&`, `|`, `(`, `{`,
# a backtick or `!`, maybe quoted, maybe with a path.
re_cmd='(^|[[:space:];&|({`!])["'\'']?([^[:space:]"'\'';&|(){}`]*/)?'
re_cargo="${re_cmd}cargo[\"']?[[:space:]]+(\\+[^[:space:]]+[[:space:]]+)?([^[:space:]\"';|&)]+)"
re_git="${re_cmd}git[\"']?([[:space:]]|$)"
re_ci_script='(^|[^A-Za-z0-9_.-])(\./)?ci/[A-Za-z0-9_.-]+'
re_flow_step='^[[:space:]]*-[[:space:]]*[{[]'
re_quoted_key='^[[:space:]]+(-[[:space:]]+)?["'\''][^"'\'']*["'\''][[:space:]]*:([[:space:]]|$)'
re_any_uses='uses["'\'']?[[:space:]]*:'
re_flow_value='^[[:space:]]*(-[[:space:]]+)?["'\'']?[A-Za-z0-9_-]+["'\'']?:[[:space:]]+[{[]'
re_on_main='^[[:space:]]*(-[[:space:]]+)?(run:[[:space:]]*)?(if[[:space:]]+(![[:space:]]+)?)?git[[:space:]]+merge-base[[:space:]]+--is-ancestor[[:space:]][^#]*origin/main'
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

# A finding about a step, reported only if its job turns out to publish.
step_finding() { job_findings+=("$1:$2"); }

# The cargo commands on one line of a job's steps.
check_cargo() {
  local text=$1 sub
  while [[ $text =~ $re_cargo ]]; do
    sub=${BASH_REMATCH[4]}
    case "$sub" in
      publish)
        [[ $line == *--locked* && $line == *--no-verify* && $line != *--dry-run* ]] ||
          step_finding "$n" "cargo publish other than 'cargo publish --locked --no-verify'" ;;
      metadata)
        [[ $line == *--no-deps* ]] ||
          step_finding "$n" "cargo metadata without --no-deps" ;;
      *)
        step_finding "$n" "'cargo $sub': only 'cargo publish --locked --no-verify' and 'cargo metadata --no-deps' may run beside the token" ;;
    esac
    text=${text#*"${BASH_REMATCH[0]}"}
  done
}

# What a step of a publishing job may not have; called when the step ends.
end_step() {
  case "$step_action" in
    checkout)
      [ "$step_creds" = yes ] ||
        step_finding "$step_line" "actions/checkout without 'persist-credentials: false'"
      [ -z "$step_with_bad" ] ||
        step_finding "$step_with_bad" "a checkout input other than 'persist-credentials: false' and 'fetch-depth': it could check out another commit than verify built" ;;
    auth)
      [ -z "$step_with_bad$step_with_any" ] ||
        step_finding "${step_with_bad:-$step_with_any}" "an input to the auth action: it would ask somewhere else than crates.io" ;;
  esac
  step_action="" step_line=0 step_creds=no step_with_bad="" step_with_any="" in_with=no
}

# What one publishing job must have; called when the job ends.
check_job() {
  [ -n "$job" ] || return 0
  end_step
  if [ "$job" = verify ]; then
    verify_seen=yes verify_publishes=$job_publishes
  fi
  [ "$job_publishes" = yes ] || return 0
  publishing_jobs=$((publishing_jobs + 1))
  [ "$job" != publish ] || approved=yes
  local f
  for f in "${job_findings[@]}"; do
    err "$publish_name" "${f%%:*}" "job '$job' publishes, and has ${f#*:}"
  done
  [ "$job_needs" = yes ] ||
    err "$publish_name" "$job_line" "job '$job' publishes but lacks 'needs: verify'"
  [ "$job_env" = yes ] ||
    err "$publish_name" "$job_line" "job '$job' publishes but is not in 'environment: crates-io'"
  [ "$job_if" = yes ] ||
    err "$publish_name" "$job_line" "job '$job' publishes but lacks \"if: $tag_if\""
  [ "$job_runner" = yes ] ||
    err "$publish_name" "$job_line" "job '$job' publishes but not on a GitHub-hosted ubuntu runner"
  [ -z "$job_bad_key" ] ||
    err "$publish_name" "$job_line" "job '$job' publishes and has '$job_bad_key:', which a publishing job may not"
}

if [ -f "$publish" ]; then
  top=""                 # the current top-level key
  on_value="" on_keys="" # the trigger, on one line or as keys under `on:`
  perms_seen=no perms="" # the top-level permissions
  job="" job_line=0 job_publishes=no job_env=no job_if=no job_runner=no job_bad_key=""
  job_needs=no job_findings=()
  step_action="" step_line=0 step_creds=no step_with_bad="" step_with_any="" in_with=no
  in_job_perms=no in_job_env=no
  approved=no
  publishing_jobs=0 verify_seen=no verify_publishes=no verify_dry_run=no verify_guard=no
  verify_main=no
  n=0
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    line=${line%$'\r'}
    [[ $line =~ ^[[:space:]]*# ]] && continue
    [[ $line =~ ^[[:space:]]*$ ]] && continue

    # Anywhere in the file.
    if [[ $line =~ $re_flow_step ]]; then
      err "$publish_name" "$n" "a step written in flow style (- { ... }): write it as a block"
    fi
    if [[ $line =~ $re_quoted_key ]]; then
      err "$publish_name" "$n" "a quoted key: write keys without quotes, so the guard reads them"
    fi
    if [[ $line =~ $re_any_uses ]] && ! [[ $line =~ $re_uses ]]; then
      err "$publish_name" "$n" "a 'uses:' the guard cannot read: write it as '- uses: owner/repo@<sha>' or 'uses: ...' on its own line"
    fi
    if [[ $line == *INPUT_* ]]; then
      err "$publish_name" "$n" "an INPUT_ variable: it would reach an action as an input"
    fi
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
          name | run-name | concurrency | env | jobs) ;;
          on) on_value=$value ;;
          permissions)
            perms_seen=yes
            [ -z "$value" ] ||
              err "$publish_name" "$n" "top-level permissions must be the block 'contents: read', not '$value'" ;;
          *) err "$publish_name" "$n" "a top-level key other than name, run-name, on, permissions, concurrency, env and jobs: '$top'" ;;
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
      env)
        [[ $line =~ $re_env_key ]] || err "$publish_name" "$n" "a top-level env other than the five this workflow uses"
        [ "$marks" = no ] || err "$publish_name" "$n" "publishing outside a job" ;;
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
        job_needs=no job_findings=()
        step_action="" step_line=0 step_creds=no step_with_bad="" step_with_any="" in_with=no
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

    # What the steps do; kept, and reported only if the job publishes.
    if [ "$job" = verify ]; then
      [[ $line != *ci/publish-dry-run.sh* ]] || verify_dry_run=yes
      [[ $line != *ci/release-guard.sh* ]] || verify_guard=yes
      if [[ $line =~ $re_on_main ]]; then verify_main=yes; fi
    fi
    if [[ $line =~ $re_flow_value ]]; then
      step_finding "$n" "a YAML flow collection ({ } or [ ]): write it as a block"
    fi
    if [[ $line =~ $re_step ]]; then
      end_step
      step_line=$n
    fi
    # The inputs under a step's `with:`, until a line indented no deeper than
    # the step's keys.
    indent=${line%%[! ]*}
    if [ "$in_with" = yes ]; then
      if [ "${#indent}" -le 8 ]; then
        in_with=no
      else
        [ -n "$step_with_any" ] || step_with_any=$n
        if [[ $line =~ $re_no_credentials ]]; then step_creds=yes; fi
        if ! [[ $line =~ $re_checkout_input ]] && [ -z "$step_with_bad" ]; then step_with_bad=$n; fi
      fi
    fi
    if [[ $line =~ $re_with ]]; then
      in_with=yes
    elif [[ $line =~ $re_with_inline ]]; then
      step_with_any=$n step_with_bad=$n
    fi
    if [[ $line =~ $re_uses ]]; then
      ref=${BASH_REMATCH[2]}
      if [[ $ref == *cache* ]]; then
        step_finding "$n" "a cache ($ref): a restored file could run beside the token"
      elif ! [[ $ref =~ $re_job_action ]]; then
        step_finding "$n" "an action other than actions/checkout and rust-lang/crates-io-auth-action: $ref"
      fi
      if [[ $ref =~ $re_checkout ]]; then
        step_action=checkout
      elif [[ $ref == rust-lang/crates-io-auth-action@* ]]; then
        step_action=auth
      fi
    fi
    check_cargo "$line"
    if [[ $line =~ $re_git ]]; then
      step_finding "$n" "a git command: the job publishes the commit verify built, as checked out"
    fi
    if [[ $line =~ $re_ci_script ]]; then
      step_finding "$n" "a script from ci/: it may build or run code beside the token"
    fi

    if [[ $line =~ $re_indent4 ]]; then
      end_step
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
        needs)
          if [ "$value" = verify ]; then job_needs=yes; fi ;;
        name | timeout-minutes | concurrency | env | steps) ;;
        *) [ -n "$job_bad_key" ] || job_bad_key=$key ;;
      esac
      continue
    fi
    if [ "$in_job_env" = yes ] && [[ $line =~ $re_env_name ]]; then
      job_env=yes
    fi
    if [ "$in_job_perms" = yes ] && ! [[ $line =~ $re_job_perm ]]; then
      if [[ $line =~ $re_job_read ]]; then
        step_finding "$n" "a permission other than 'contents: read' and 'id-token: write'"
      else
        err "$publish_name" "$n" "a job permission other than 'contents: read' and 'id-token: write', or to read"
      fi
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
  # They need the job `publish`: it must be the one that waits for the owner.
  if [ "$later_jobs" = yes ] && [ "$approved" != yes ]; then
    err "$publish_name" 0 "the jobs 'release' and 'image' need a job 'publish' that publishes the crates, in the environment crates-io"
  fi
  if [ "$publishing_jobs" -gt 0 ]; then
    if [ "$verify_seen" != yes ] || [ "$verify_publishes" = yes ]; then
      err "$publish_name" 0 "a job 'verify' that does not publish must come before the publishing job"
    else
      [ "$verify_dry_run" = yes ] ||
        err "$publish_name" 0 "the job 'verify' must run ci/publish-dry-run.sh (the packages are built there, not beside the token)"
      [ "$verify_guard" = yes ] ||
        err "$publish_name" 0 "the job 'verify' must run ci/release-guard.sh"
      [ "$verify_main" = yes ] ||
        err "$publish_name" 0 "the job 'verify' must run 'git merge-base --is-ancestor ... origin/main' (the tagged commit is on main)"
    fi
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
