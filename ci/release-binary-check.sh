#!/usr/bin/env bash
# Proves that a prebuilt download of `taktsim` works (ADR-0048): unpacks the
# archive that ci/release-binary.sh made into an empty folder, as a user would,
# and fails unless
#
# - its name is taktsim-<version>-<target>.tar.gz (.zip for Windows), for a
#   tier-1 target (ADR-0010), and it holds exactly one folder of that name with
#   the program, LICENSE-MIT, LICENSE-APACHE and README.txt; both licence texts
#   are the repository's;
# - `taktsim --version` prints `taktsim <version>`, and <version> is the one
#   given (the tag's, on a release);
# - `taktsim describe` prints the description of the commands;
# - for every reference model in benchmarks/models/, `taktsim validate` accepts
#   it and `taktsim run` gives the model hash and the trace's stream hash of the
#   model's committed golden snapshot
#   (crates/taktsim-run/tests/snapshots/reference_models__reference_<model>.snap).
#   Principle 3: the same model, seed and engine version give the same trace,
#   byte for byte, on every platform, so the downloaded program on its own
#   platform must give the hashes the test suite pins; any difference fails;
# - on Linux, the program needs no glibc newer than 2.28 (ADR-0010's floor);
#   on Windows, it does not need the Visual C++ runtime (no import of
#   vcruntime or the universal CRT's api-ms-win-crt DLLs); on macOS, it needs
#   only the system's libraries and runs on macOS 11 or later.
#
# Prints a Markdown report (for the job summary and the release report) on
# stdout; errors on stderr. Run it on the target's own runner.
#
# With --name, it only reads an archive's name, which need not exist, and
# prints "<version> <target> <program>", or fails; ci/release-binary-check-test.sh
# tests it. The target is read from the end of the name, from the four known
# targets, so a version may hold `-`, as a pre-release does (`0.2.0-rc.1`).
# Usage: ci/release-binary-check.sh <archive> [version]
#        ci/release-binary-check.sh --name <archive name>
set -euo pipefail

# Sets version, target and exe from an archive's name; fails on another name.
parse_name() {
  local file=$1 stem ext t
  case "$file" in
    taktsim-*.tar.gz) stem=${file%.tar.gz} ext=tar.gz ;;
    taktsim-*.zip) stem=${file%.zip} ext=zip ;;
    *) echo "error: $file is not named taktsim-<version>-<target>.tar.gz or .zip" >&2; return 1 ;;
  esac
  for t in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc; do
    [[ $stem == taktsim-?*-"$t" ]] || continue
    version=${stem#taktsim-}
    version=${version%-"$t"}
    target=$t
    case "$t:$ext" in
      *-windows-msvc:zip) exe=taktsim.exe ;;
      *-windows-msvc:*) break ;;
      *:tar.gz) exe=taktsim ;;
      *) break ;;
    esac
    if ! [[ $version =~ $re_version ]]; then
      echo "error: $file: '$version' is not a version such as 0.2.0 or 0.2.0-rc.1" >&2
      return 1
    fi
    return 0
  done
  echo "error: $file: not a tier-1 target's download with its extension (ADR-0010, ADR-0048)" >&2
  return 1
}
re_version='^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$'

if [ "${1:-}" = --name ]; then
  parse_name "$2"
  echo "$version $target $exe"
  exit 0
fi

archive=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
want_version=${2:-}
root=$(cd "$(dirname "$0")/.." && pwd)

fail=0
err() { echo "error: $*" >&2; fail=1; }
sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

file=$(basename "$archive")
parse_name "$file"
case "$file" in
  *.tar.gz) stem=${file%.tar.gz} ext=tar.gz ;;
  *) stem=${file%.zip} ext=zip ;;
esac
if [ -n "$want_version" ] && [ "$version" != "$want_version" ]; then
  err "$file is version $version, expected $want_version"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/unpacked"
case "$ext" in
  tar.gz) tar -xzf "$archive" -C "$work/unpacked" ;;
  zip) (cd "$work/unpacked" && 7z x -bd "$archive" >/dev/null) ;;
esac

# The contents, exactly.
expected=$(printf '%s\n' "./$stem" "./$stem/LICENSE-APACHE" "./$stem/LICENSE-MIT" "./$stem/README.txt" "./$stem/$exe" | sort)
found=$(cd "$work/unpacked" && find . -mindepth 1 | sort)
if [ "$found" != "$expected" ]; then
  err "$file holds something other than $stem/ with $exe, LICENSE-MIT, LICENSE-APACHE and README.txt:"
  diff <(echo "$expected") <(echo "$found") >&2 || true
fi
for l in LICENSE-MIT LICENSE-APACHE; do
  cmp -s "$root/$l" "$work/unpacked/$stem/$l" || err "$file: $l is not the repository's"
done
bin=$work/unpacked/$stem/$exe
if [ ! -f "$bin" ]; then
  echo "error: $file has no $stem/$exe" >&2
  exit 1
fi
if [ "$exe" = taktsim ] && [ ! -x "$bin" ]; then
  err "$file: $stem/taktsim is not executable"
fi

# The program, from the folder a user unpacked it in. Models and the store are
# given as relative paths, which every platform's shell passes unchanged.
cp -R "$root/benchmarks/models" "$work/models"
cd "$work"
run() { "$bin" "$@" 2>"$work/stderr" | tr -d '\r'; }

got=$(run --version) || err "taktsim --version failed: $(cat "$work/stderr")"
[ "$got" = "taktsim $version" ] || err "taktsim --version printed '$got', expected 'taktsim $version'"

if run describe >"$work/describe.json"; then
  grep -q '"commands"' "$work/describe.json" || err "taktsim describe printed no commands"
else
  err "taktsim describe failed: $(cat "$work/stderr")"
fi

models=0 matched=0
for m in models/*.yaml; do
  n=$(basename "$m" .yaml)
  models=$((models + 1))
  snap=$root/crates/taktsim-run/tests/snapshots/reference_models__reference_$n.snap
  want_stream=$(sed -n 's/^stream sha256: \([0-9a-f]\{64\}\)$/\1/p' "$snap" 2>/dev/null || true)
  want_model=$(sed -n 's/^model hash: \([0-9a-f]\{64\}\)$/\1/p' "$snap" 2>/dev/null || true)
  if [ -z "$want_stream" ] || [ -z "$want_model" ]; then
    err "$n: no golden snapshot with a model hash and a stream hash at ${snap#"$root"/}"
    continue
  fi
  if ! out=$(run validate "$m"); then
    err "$n: taktsim validate failed: $(cat "$work/stderr")"
    continue
  fi
  [[ $out == valid* ]] || err "$n: taktsim validate printed '$out'"
  if ! out=$(run run --format json --store store "$m"); then
    err "$n: taktsim run failed: $(cat "$work/stderr")"
    continue
  fi
  streams=$(grep -o '"stream_hash": *"[0-9a-f]*"' <<<"$out" | grep -o '[0-9a-f]\{64\}' || true)
  model=$(grep -o '"model_hash": *"[0-9a-f]*"' <<<"$out" | grep -o '[0-9a-f]\{64\}' | head -n1 || true)
  if [ "$streams" = "$want_stream" ] && [ "$model" = "$want_model" ]; then
    matched=$((matched + 1))
  else
    err "$n: model hash ${model:-none} and stream hash ${streams:-none}; the golden snapshot has $want_model and $want_stream"
  fi
done
[ "$models" -gt 0 ] || err "no reference models in benchmarks/models/"

# What the program needs from the system.
case "$target" in
  *-linux-gnu)
    glibc=$(grep -a -o 'GLIBC_2\.[0-9][0-9.]*' "$bin" | sort -u -V | tail -n1 || true)
    needs="glibc ${glibc#GLIBC_}"
    if [ -z "$glibc" ]; then
      err "found no glibc symbol version in the program"
    elif [ "$(printf '%s\n' "$glibc" GLIBC_2.28 | sort -V | tail -n1)" != GLIBC_2.28 ]; then
      err "the program needs $glibc, newer than ADR-0010's floor of glibc 2.28"
    fi ;;
  *-windows-msvc)
    dlls=$(grep -a -o -i -E '(vcruntime|msvcp)[0-9_]*\.dll|api-ms-win-crt-[a-z0-9-]*\.dll' "$bin" | sort -u -f || true)
    needs="no Visual C++ runtime"
    [ -z "$dlls" ] || err "the program imports the C runtime, which a Windows without Visual C++ lacks: $(echo $dlls)" ;;
  *-apple-darwin)
    libs=$(otool -L "$bin" | tail -n +2 | awk '{ print $1 }')
    other=$(grep -v -E '^(/usr/lib/|/System/Library/)' <<<"$libs" || true)
    [ -z "$other" ] || err "the program needs libraries outside the system: $(echo $other)"
    minos=$(otool -l "$bin" | awk '/LC_BUILD_VERSION/ { b = 1 } b && $1 == "minos" { print $2; exit }')
    needs="macOS ${minos:-unknown} or later, system libraries only"
    case "$minos" in
      11.0 | 10.*) ;;
      *) err "the program needs macOS ${minos:-of an unknown version}, newer than ADR-0010's macOS 11" ;;
    esac ;;
esac

size=$(wc -c <"$archive" | tr -d ' ')
echo "| \`$file\` | $((size / 1024)) KiB | \`$(sha256 "$archive")\` | $matched of $models | $needs |"
exit "$fail"
