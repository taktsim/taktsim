#!/usr/bin/env bash
# The built page in crates/taktsim-cli/viewer/ is what viewer/ builds: it is
# committed so that cargo needs no Node (ADR-0062), and a change of the
# sources without the page would ship the old one. Needs `npm ci` in viewer/.
# Usage: ci/check-viewer.sh
set -euo pipefail
cd "$(dirname "$0")/.."
fresh=$(mktemp -d)
trap 'rm -rf "$fresh"' EXIT

(cd viewer && npx --no-install vite build --outDir "$fresh" --logLevel warn)
if ! diff -rq "$fresh" crates/taktsim-cli/viewer; then
  echo "error: the built page is not what viewer/ builds; run 'npm run build' in viewer/ and commit crates/taktsim-cli/viewer" >&2
  exit 1
fi
echo "the built page is fresh"
