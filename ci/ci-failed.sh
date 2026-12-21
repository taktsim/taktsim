#!/usr/bin/env bash
# What to do about a failed run of ci.yml or release.yml. Called by
# .github/workflows/ci-failed.yml when such a run has failed.
#
# - Only jobs that never got a machine: re-run the failed jobs, up to three
#   times. GitHub cancels a job that waited 15 minutes for a machine (on macOS
#   that happens often), and the run fails although nothing was found wrong.
# - Anything else, or no machine after three re-runs: a failure of ci.yml on
#   main opens an issue, or comments on the open one, because pull requests do
#   not run the macOS and Windows tests (ADR-0010). On a pull request and in a
#   release the run itself says so.
#
# A real failure is never re-run, so it is never hidden. A pull request's run
# is re-run only if it is the newest of its branch: a re-run would cancel a
# newer one, which shares its concurrency group. publish.yml is the owner's to
# run, and never re-run from here.
#
# Usage: ci/ci-failed.sh <run id>            decide and act
#        ci/ci-failed.sh --dry-run <run id>  decide only
#        ci/ci-failed.sh --decide            read jobs on stdin, one per line:
#          conclusion, runner id, number of steps, name, separated by tabs;
#          prints what went wrong. Exit 0: only jobs without a machine; 1: not.
# Needs `gh` with GH_TOKEN and GH_REPO (owner/name).
set -euo pipefail
cd "$(dirname "$0")/.."

decide() {
  local conclusion runner steps name starved=0 other=0
  while IFS=$'\t' read -r conclusion runner steps name; do
    case "$conclusion" in success | skipped | neutral) continue ;; esac
    if [ "$conclusion" = cancelled ] && [ "$runner" = 0 ] && [ "$steps" = 0 ]; then
      echo "- never got a machine: \`$name\`"
      starved=$((starved + 1))
    elif [ "$conclusion" = failure ] && [ "$name" = "trace hashes (identical on every target)" ]; then
      # Fails too when a target did not run; alone, it is a real failure.
      echo "- failure: \`$name\`"
    else
      echo "- $conclusion: \`$name\`"
      other=$((other + 1))
    fi
  done
  [ "$starved" -gt 0 ] && [ "$other" -eq 0 ]
}

if [ "${1:-}" = --decide ]; then
  decide
  exit
fi
dry_run=false
if [ "${1:-}" = --dry-run ]; then
  dry_run=true
  shift
fi
id=${1:?usage: ci/ci-failed.sh [--dry-run] <run id>}
runs="repos/$GH_REPO/actions/runs"

# do_it <what> <command...>: the command, or only its description.
do_it() {
  echo "$1"
  shift
  "$dry_run" || "$@"
}

run=$(gh api "$runs/$id" --jq '[.path, .conclusion // "none", .run_attempt, .workflow_id,
  .event, .head_branch // "none", .head_sha, .html_url] | @tsv')
IFS=$'\t' read -r path conclusion attempt workflow event branch sha url <<<"$run"
case "$path" in
  .github/workflows/ci.yml | .github/workflows/release.yml) ;;
  *) echo "left alone: $path is not a workflow this looks after"; exit 0 ;;
esac
# A run cancelled as a whole was replaced by a newer push or stopped by hand.
if [ "$conclusion" != failure ]; then
  echo "left alone: the run's conclusion is $conclusion"
  exit 0
fi

# No field may be empty: `read` joins adjacent tabs.
jobs=$(gh api --paginate "$runs/$id/attempts/$attempt/jobs?per_page=100" --jq '.jobs[]
  | [.conclusion // "none", .runner_id // "none", (.steps | length), .name] | @tsv')
starved=true
why=$(decide <<<"$jobs") || starved=false
echo "$why"

if "$starved" && [ "$attempt" -le 3 ]; then
  if [ "$event" = pull_request ]; then
    newest=$(gh api --method GET "repos/$GH_REPO/actions/workflows/$workflow/runs" \
      -f branch="$branch" -f event="$event" -F per_page=1 --jq '.workflow_runs[0].id')
    if [ "$newest" != "$id" ]; then
      echo "left alone: run $newest on $branch is newer"
      exit 0
    fi
  fi
  do_it "re-run of the failed jobs, attempt $attempt being over" \
    gh api --method POST "$runs/$id/rerun-failed-jobs" --silent
elif [ "$path" = .github/workflows/ci.yml ] && [ "$event" = push ] && [ "$branch" = main ]; then
  export REPO=$GH_REPO
  do_it "issue: CI failed on main" ci/nightly-issue.sh "CI failed on main" \
    "ci.yml failed on $sha, attempt $attempt: $url

$why

The macOS and Windows tests run on main and not on pull requests (ADR-0010), so this can be the first time they met the change. No release is tagged until a run on main is green (docs/releasing.md)."
else
  echo "left alone: the run itself reports it"
fi
