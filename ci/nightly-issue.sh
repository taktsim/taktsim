#!/usr/bin/env bash
# Reports a failed nightly check: comments on the open issue with exactly this
# title, or opens one (nightly.yml, job report), or a failure of ci.yml on
# main (ci/ci-failed.sh).
#
# Usage: REPO=owner/name GH_TOKEN=... ci/nightly-issue.sh <title> <body>
set -euo pipefail
export TITLE=$1
body=$2
number=$(gh issue list --repo "$REPO" --state open --search "in:title \"$TITLE\"" \
  --json number,title --jq '[.[] | select(.title == env.TITLE)][0].number // empty')
if [ -n "$number" ]; then
  gh issue comment "$number" --repo "$REPO" --body "$body"
else
  gh issue create --repo "$REPO" --title "$TITLE" --body "$body"
fi
