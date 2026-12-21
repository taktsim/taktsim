#!/usr/bin/env bash
# Prepares what one fuzz target starts from: its corpus, seeded with the
# repository's own model files, and a dictionary of the model format's words,
# read from the committed JSON Schema. Both are read from the repository each
# time, so a new model section reaches the fuzzer with its first example.
# The expressions come from the model files too: every quoted text of one.
#
# Usage: ci/fuzz-seeds.sh loader|expression|engine
set -euo pipefail
cd "$(dirname "$0")/.."

target=${1:?usage: ci/fuzz-seeds.sh loader|expression|engine}
corpus=fuzz/corpus/$target
mkdir -p "$corpus"

models() {
  git ls-files -z -- 'benchmarks/*.yaml' 'crates/*/tests/data/*.yaml' 'crates/*/tests/data/*.json'
}

# A folder that moved would leave the fuzzer without its models, unnoticed.
for folder in benchmarks/models crates/taktsim-model/tests/data crates/taktsim-components/tests/data; do
  [ -n "$(git ls-files -- "$folder/*.yaml")" ] || { echo "error: no models in $folder" >&2; exit 1; }
done

n=0
case "$target" in
  loader | engine)
    while IFS= read -r -d '' file; do
      n=$((n + 1))
      cp "$file" "$corpus/seed-$n"
    done < <(models)
    ;;
  expression)
    while IFS= read -r text; do
      n=$((n + 1))
      printf '%s' "$text" >"$corpus/seed-$n"
    done < <(models | xargs -0 cat | grep -oE "\"[^\"]+\"|(when|if): *[^,}\"]+|[a-z_]+\([^)]*\)" |
      sed -E 's/^(when|if): *//; s/^"(.*)"$/\1/' | LC_ALL=C sort -u)
    ;;
  *)
    echo "error: no fuzz target \`$target\`; use loader, expression or engine" >&2
    exit 2
    ;;
esac
# No seeds means the paths above moved: fuzzing would start from nothing.
[ "$n" -ge 10 ] || { echo "error: only $n seeds for $target" >&2; exit 1; }

grep -ohE '"[A-Za-z_][A-Za-z0-9_-]*"' schemas/model/1.0.json | LC_ALL=C sort -u >fuzz/model.dict
echo "$target: $n seeds, $(wc -l <fuzz/model.dict) dictionary words"
