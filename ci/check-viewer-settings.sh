#!/usr/bin/env bash
# The settings of the viewer's checks are in locked files (CODEOWNERS,
# ci/check-gates.sh). Its tools also obey other files, which could take code
# or tests out of a check without anybody seeing it: a second settings file in
# a folder, or a list of files to ignore, also at the root of the repository;
# and npm reads whether to audit from an .npmrc. This fails if there is one.
# Usage: ci/check-viewer-settings.sh [repository]
set -euo pipefail
cd "${1:-$(dirname "$0")/..}"

# Settings and ignore files by name, but for the locked ones, and committed
# packages, which no check reads.
extra=$(git ls-files viewer .eslintignore .npmrc |
  grep -E '(^|/)(node_modules/.*|\.npmrc|\.[a-z]*ignore|\.?(oxlint|oxfmt|eslint|prettier)(rc)?(\.[^/]*)?|\.editorconfig|(vite|vitest)\.[^/]*|[^/]*tsconfig[^/]*\.json)$' |
  grep -vxE 'viewer/(\.gitignore|\.oxlintrc\.json|\.oxfmtrc\.json|tsconfig\.json|vite\.config\.ts)' || true)
if [ -n "$extra" ]; then
  echo "error: files that could take code out of the viewer's checks; settings belong in the locked files in viewer/:" >&2
  echo "$extra" >&2
  exit 1
fi

# Oxlint and Oxfmt pass over what Git ignores, also when it is committed.
ignored=$(git ls-files -ci --exclude-standard viewer)
if [ -n "$ignored" ]; then
  echo "error: committed, but on a .gitignore, so the viewer's checks pass over it:" >&2
  echo "$ignored" >&2
  exit 1
fi
echo "the viewer's checks have one settings file each"
