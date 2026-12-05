#!/usr/bin/env bash
# Decides whether the documentation site is built (site.yml). Prints
# `build=true` or `build=false` for $GITHUB_OUTPUT on stdout, and the reason
# on stderr.
#
# main requires the site's check, so the workflow starts for every pull
# request; the build itself is skipped only for a pull request that changes
# nothing the site is built from: docs/, website/ and the workflow. These
# are the paths of site.yml's push trigger; keep the two in step. A push to
# main and a manual run are built, and so is a change that cannot be read:
# when in doubt, build.
#
# Usage: ci/site-changes.sh <event> <base> <head>
set -euo pipefail
event=$1 base=$2 head=$3

build() {
  echo "$1: the site is built" >&2
  echo "build=true"
  exit 0
}

if [ "$event" != pull_request ]; then
  build "not a pull request ($event)"
fi
if [ -z "$base" ] || [ -z "$head" ]; then
  build "no base or head to compare"
fi

# 0: no difference; 1: a difference; anything else: git could not compare.
status=0
git diff --quiet --no-renames "$base...$head" -- \
  docs website .github/workflows/site.yml 2>/dev/null || status=$?
case "$status" in
  0) ;;
  1) build "docs/, website/ or the site workflow changed" ;;
  *) build "cannot diff $base...$head" ;;
esac

echo "neither docs/ nor website/ changed: the site is not built" >&2
echo "build=false"
