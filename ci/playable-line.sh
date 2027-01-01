#!/usr/bin/env bash
# Writes the toaster line as a web page that plays in the browser
# (`taktsim view --save`, ADR-0072) into the built documentation site, where
# the README links to it. site.yml runs this after `mdbook build website`.
#
# The page comes from a released taktsim and from the model as it was in that
# release, so nothing is compiled, and no page of 4 MB is committed. Which
# release is the one line of website/playable-line.sha256: the line of the
# Linux x86-64 archive in the release's SHA256SUMS. A download that does not
# match it stops here, before anything of it runs.
#
# Needs Linux on x86-64, a signed-in gh (in CI: GH_TOKEN, which only reads),
# and the release's tag in the clone.
# Usage: ci/playable-line.sh [<built site>]   (default: website/book)
set -euo pipefail
cd "$(dirname "$0")/.."
site=${1:-website/book}
pin=$PWD/website/playable-line.sha256
lines=benchmarks/try-it/toasters

archive=$(awk '{print $2}' "$pin")
version=${archive#taktsim-}
version=${version%-x86_64-unknown-linux-gnu.tar.gz}
if [ "$archive" != "taktsim-$version-x86_64-unknown-linux-gnu.tar.gz" ]; then
  echo "error: $pin must name taktsim-<version>-x86_64-unknown-linux-gnu.tar.gz, found '$archive'" >&2
  exit 1
fi
if ! git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then
  echo "error: this clone has no tag v$version; get it with: git fetch origin tag v$version" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh release download "v$version" --repo taktsim/taktsim --pattern "$archive" --dir "$work"
(cd "$work" && sha256sum --check --strict "$pin" && tar -xzf "$archive")
for file in toaster-line.yaml toaster-line.shapes.yaml; do
  git show "v$version:$lines/$file" >"$work/$file"
done

# A little over two hours into the day: the winder breaks down almost at once,
# and a fitter walks up to it (docs/try-it-more.md, step 18).
# The program does not need the token, so it does not get it.
mkdir -p "$site/play"
rm -f "$site/play/toaster-line.html"
env -u GH_TOKEN "$work/${archive%.tar.gz}/taktsim" view "$work/toaster-line.yaml" --at 131min \
  --save "$site/play/toaster-line.html"
