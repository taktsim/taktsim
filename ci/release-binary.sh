#!/usr/bin/env bash
# Builds the prebuilt download of the `taktsim` program for one tier-1 target
# (ADR-0048, ADR-0010) and packs it as the release attaches it:
#
#   taktsim-<version>-<target>.tar.gz   (Linux, macOS)
#   taktsim-<version>-<target>.zip      (Windows)
#
# holding one folder of the same name with `taktsim` (`taktsim.exe`),
# LICENSE-MIT, LICENSE-APACHE and README.txt (packaging/archive/README.txt with
# the version and target filled in). <version> is what the built program
# prints for --version, so the name cannot disagree with the program.
#
# The build is `cargo build --release --locked` for the target, on that
# target's own runner, with the Rust default CPU baseline: a RUSTFLAGS from the
# environment fails, so no machine-specific flag gets in (ADR-0010). The only
# flags are the ones this script sets: on Windows the C runtime is linked
# statically (`+crt-static`), so the program runs without the Visual C++
# runtime installed; on macOS the oldest version is macOS 11 (ADR-0010). On
# Linux the glibc floor comes from where it is built: the release workflow runs
# this script in the manylinux_2_28 container (glibc 2.28), and
# ci/release-binary-check.sh fails a binary that needs a newer glibc.
#
# Prints the archive's file name on stdout; cargo's output goes to stderr.
# Needs tar (Linux, macOS) or 7z (Windows).
# Usage: ci/release-binary.sh <target> <output directory>
set -euo pipefail
target=$1
out=$2
root=$(cd "$(dirname "$0")/.." && pwd)

case "$target" in
  x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu | aarch64-apple-darwin)
    exe=taktsim ext=tar.gz ;;
  x86_64-pc-windows-msvc)
    exe=taktsim.exe ext=zip ;;
  *)
    echo "error: $target is not a tier-1 target (ADR-0010)" >&2
    exit 1 ;;
esac

for v in RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS; do
  if [ -n "${!v:-}" ]; then
    echo "error: $v is set ('${!v}'): the downloads use the default CPU baseline and only this script's flags (ADR-0010)" >&2
    exit 1
  fi
done
case "$target" in
  x86_64-pc-windows-msvc) export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" ;;
  aarch64-apple-darwin) export MACOSX_DEPLOYMENT_TARGET=11.0 ;;
esac

cd "$root"
cargo build --release --locked -p taktsim-cli --bin taktsim --target "$target" >&2
bin=target/$target/release/$exe

version=$("$bin" --version | tr -d '\r' | sed -n 's/^taktsim \([0-9][0-9A-Za-z.+-]*\)$/\1/p')
if [ -z "$version" ]; then
  echo "error: '$bin --version' did not print 'taktsim <version>'" >&2
  exit 1
fi
name=taktsim-$version-$target

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
cp "$bin" "$stage/$name/$exe"
cp LICENSE-MIT LICENSE-APACHE "$stage/$name/"
sed -e "s/@VERSION@/$version/g" -e "s/@TARGET@/$target/g" packaging/archive/README.txt >"$stage/$name/README.txt"

case "$ext" in
  tar.gz) (cd "$stage" && tar -czf "$name.tar.gz" "$name") ;;
  zip) (cd "$stage" && 7z a -tzip -bd "$name.zip" "$name" >&2) ;;
esac
mkdir -p "$out"
mv "$stage/$name.$ext" "$out/"
echo "$name.$ext"
