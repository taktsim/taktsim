#!/usr/bin/env bash
# Prepares what one fuzz target starts from: its corpus, seeded with the
# repository's own model files, and a dictionary of the model format's words,
# read from the committed JSON Schema. Both are read from the repository each
# time, so a new model section reaches the fuzzer with its first example.
# The expressions come from the model files too: every quoted text of one.
# A trace starts from one small record of each kind, packed by hand (ADR-0060).
#
# Usage: ci/fuzz-seeds.sh loader|expression|engine|trace
set -euo pipefail
cd "$(dirname "$0")/.."

target=${1:?usage: ci/fuzz-seeds.sh loader|expression|engine|trace}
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
  trace)
    # The first byte is where the target puts the rest: 3, the differences of a
    # chunk; 2, their length (u16) and an LZ4 block of literals. Then kind, time,
    # length and fields: an event with and without an item, an item created and
    # disposed of, a note and a decision, each with a message of one byte.
    for record in '\x01\x00\x06\x00\x02\x01\x01\x02\x00' '\x01\x00\x05\x00\x02\x01\x00\x00' \
      '\x02\x00\x02\x02\x00' '\x03\x00\x03\x02\x00\x00' '\x04\x00\x02\x02\x00' '\x05\x00\x02\x02\x00'; do
      length=$((${#record} / 4))
      n=$((n + 1))
      printf '%b' "\\x03$record" >"$corpus/seed-$n"
      n=$((n + 1))
      printf '%b' "\\x02\\x0$length\\x00\\x${length}0$record" >"$corpus/seed-$n"
    done
    ;;
  *)
    echo "error: no fuzz target \`$target\`; use loader, expression, engine or trace" >&2
    exit 2
    ;;
esac
# No seeds means the paths above moved: fuzzing would start from nothing.
[ "$n" -ge 10 ] || { echo "error: only $n seeds for $target" >&2; exit 1; }

grep -ohE '"[A-Za-z_][A-Za-z0-9_-]*"' schemas/model/1.0.json | LC_ALL=C sort -u >fuzz/model.dict
echo "$target: $n seeds, $(wc -l <fuzz/model.dict) dictionary words"
