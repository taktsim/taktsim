# ADR-0048: Prebuilt downloads of the program

- Status: proposed (accepted by review when its pull request merges)
- Date: 2026-12-08
- Decided by the owner (2026-12-08): v0.2 gets prebuilt downloads of the `taktsim`
  program before it is published; they are not signed for now, because signing
  costs money, which is the owner's call, and the first-run warnings of macOS and
  Windows are documented instead. Everything else here is an engineering decision.
- Amends: ADR-0010, "Portable builds" (what "a single static binary" means); spec
  §10, "Tooling" (what a tag drafts)
- Spec: §2 principle 3 (the same trace on every platform), §10 (releases); ADR-0010
  (tier-1 targets, minimum OS versions, portable builds), ADR-0031 §4 (the release
  rehearsal), ADR-0032 (the guard)
- Blocks: the v0.2.0 release (roadmap M20)

## Context

A release attaches the changelog and the benchmark report (ADR-0031 §4). To get the
program, a user installs Rust 1.97 or newer and runs `cargo install --locked
taktsim-cli`, which compiles for several minutes. On Windows, Rust itself needs the
Visual Studio build tools first. The users v0.2 is for, an outside modeller and the
plant's engineer who checks their model, likely have no Rust, and a company laptop
often may not install a compiler at all (ADR-0010, "Decision drivers"). ADR-0010
already says that "the CLI ships as a single static binary per target"; nothing
builds one yet.

This ADR decides which programs are built, how they are named and packed, where they
go, and how each is proved to work before anyone downloads it.

## Decision

### 1. Targets: the four tier-1 targets

One download per tier-1 target of ADR-0010, built on that target's own GitHub
runner, with no cross-compiling:

| Target | Runner | Archive |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `ubuntu-24.04`, in the manylinux_2_28 container (§2) | `.tar.gz` |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm`, in the manylinux_2_28 container | `.tar.gz` |
| `x86_64-pc-windows-msvc` | `windows-2025` | `.zip` |
| `aarch64-apple-darwin` | `macos-15` | `.tar.gz` |

No other target: Intel Macs, Windows on ARM and musl Linux are not supported
(ADR-0010, amendment of 2026-10-25), and a target comes back with its CI tests, not
with a download alone.

### 2. Linux: glibc 2.28, not musl

A Rust program built for `*-linux-gnu` links the system's C library, glibc,
dynamically, and asks for symbol versions of the glibc it was built against. Built
against glibc 2.34 or newer, as on the `ubuntu-24.04` runner (glibc 2.39), it needs
at least `GLIBC_2.34` (`__libc_start_main`, and the threads that glibc 2.34 moved
into libc), so it does not start on RHEL 8, Debian 11 or Ubuntu 20.04, which
ADR-0010 promises ("Linux with glibc ≥ 2.28"). The check of §6 confirms it: a
build on a newer system fails it with "the program needs GLIBC_2.34".

| | Runs on | What CI tests | Cost |
| --- | --- | --- | --- |
| G1. glibc, built on the runner | glibc ≥ 2.34 (about 2021 on) | the target CI tests | breaks ADR-0010's floor |
| **G2. glibc, built in the manylinux_2_28 container** | **glibc ≥ 2.28: RHEL 8, Debian 10, Ubuntu 20.04 and later** | **the target CI tests** | **a pinned container image** |
| G3. glibc 2.28 through `cargo-zigbuild` | the same as G2 | the same | the Zig toolchain in the release build |
| M. static musl (`*-linux-musl`) | any Linux kernel, Alpine included | a target CI does not test, dropped by the owner | musl's allocator (below) |
| G2 + M, both | both | one untested | two Linux downloads to explain |

**G2.** It keeps the download on the target that CI tests on every pull request,
whose traces CI compares across platforms (ADR-0021, A4), and it meets ADR-0010's
floor exactly. The manylinux_2_28 image (AlmaLinux 8, glibc 2.28) is the Python
packaging standard's own build image for that floor, which the wheels of the Python
bindings will need too (ADR-0010: "Python wheels" on every tier-1 target), so the
program and the wheels will run on the same systems. The image is pinned by digest,
as the actions are by commit SHA.

**Why not musl.** Its advantages are real: one static file that runs on any Linux,
old or Alpine. Measured (below), it builds, passes the whole test suite and gives the
same traces. Three things weigh against it:

- **It is not a supported target.** The owner removed musl from ADR-0010's targets on
  2026-10-25 (the amendment: "musl only matters for very small containers"), to come
  back "as tier 1, with a must-pass CI job ... as soon as a user needs it". Shipping it as the Linux
  download would ship a target CI does not test, or make it tier 1 again, which is
  the owner's call. No user has asked.
- **It is slower where taktsim spends its time.** musl's allocator is known to be
  slower than glibc's, more so with threads; replications run on every core
  (ADR-0025 §8). Measured on the CI proxy runner (a temporary job of this pull
  request, run 48125808293: `ubuntu-24.04`, 4 CPUs, Intel Xeon 6975P-C; the
  reference line `benchmarks/models/line_20.yaml`; the same commit built for
  `x86_64-unknown-linux-gnu` and `x86_64-unknown-linux-musl`; median of 10 runs
  of each, the two alternating):

  | | glibc | musl | musl against glibc |
  | --- | --- | --- | --- |
  | engine, one thread, checks on (events/s, `measure`, 200 replications) | 7,455,719 | 6,154,671 | 17 % fewer |
  | engine, one thread, checks off (events/s) | 8,583,198 | 7,240,915 | 16 % fewer |
  | `taktsim run --seed 1..1000 --no-traces`, 4 threads (s) | 6.41 | 12.53 | 1.95 × as long |
  | the same with `--threads 1` (s) | 16.71 | 20.12 | 1.20 × as long |
  | `taktsim run --seed 1..200`, with traces, 4 threads (s) | 1.25 | 2.38 | 1.91 × as long |

  An experiment over many seeds, the usual way to run taktsim, takes about twice
  as long on all cores, where musl's allocator serialises the threads. A
  faster allocator (`mimalloc`, `jemalloc`) would close the gap, but it is C code
  and a dependency, for a target nobody asked for. The traces are the same: the
  musl build passed the whole test suite, golden traces included: 2,069 tests,
  split as `ci.yml` splits them, the statistical ones in a release build (run
  48138240514). The program itself builds for musl with Rust alone; only the
  benchmarks' `criterion` needs a musl C compiler. Both temporary jobs are in the
  pull request's history (the job as of commits c400224 and 398fb20), not in the workflow.

- **What G2 gives up is small.** Distributions older than glibc 2.28 (CentOS 7,
  Debian 9, Ubuntu 18.04) are past their end of life. Alpine and other musl systems
  keep `cargo install --locked taktsim-cli`, which builds for their own C library.

A musl download is free to add later, beside G2 and under its own name (§4), when a
user needs one; it needs the owner to bring musl back as a target first.

### 3. Build flags: the default CPU baseline, and a self-contained program

`ci/release-binary.sh` builds `cargo build --release --locked -p taktsim-cli --bin
taktsim --target <target>` with the workspace's release profile and the Rust default
CPU baseline of each target. A `RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS` or
`CARGO_ENCODED_RUSTFLAGS` in its environment fails the build, so no
`target-cpu=native` or other machine-specific flag gets in (ADR-0010). It sets only:

- **Windows: `-C target-feature=+crt-static`**, for that target alone. It links the C
  runtime into the program, so it starts on a Windows without the Visual C++
  runtime (`VCRUNTIME140.dll`), which a locked-down company laptop may lack. It
  changes how the program is linked, not the code it runs; the check of §6 proves the
  traces unchanged.
- **macOS: `MACOSX_DEPLOYMENT_TARGET=11.0`**, ADR-0010's oldest macOS, already Rust's
  default for `aarch64-apple-darwin`; set so a change of default cannot raise it.

So each download is one file that needs only the operating system: on Linux, glibc
2.28 or newer; on macOS, the system's libraries; on Windows, nothing beyond Windows
10. This is what ADR-0010's "single static binary" means (Amendments).

### 4. Archive names and contents

For version `<version>` (the tag without its `v`, and what `taktsim --version`
prints; a pre-release such as `0.2.0-rc.1` included, since the tag pattern `v[0-9]*`
allows it) and target `<target>` (the Rust target triple of §1):

```text
taktsim-<version>-<target>.tar.gz      Linux and macOS
taktsim-<version>-<target>.zip         Windows
SHA256SUMS
```

For example `taktsim-0.2.0-x86_64-unknown-linux-gnu.tar.gz`. Each archive holds one
folder of the same name, so unpacking it never scatters files:

```text
taktsim-0.2.0-x86_64-unknown-linux-gnu/
  taktsim            taktsim.exe on Windows; executable on Linux and macOS
  LICENSE-MIT
  LICENSE-APACHE
  README.txt
```

- **The licence texts** are the repository's, byte for byte (ADR-0006: MIT OR
  Apache-2.0, both texts with every copy).
- **README.txt** (`packaging/archive/README.txt`, with the version and target filled
  in): what the program is, the first commands, the first-run steps for an unsigned
  program (§7), and links to `docs/install.md` and the Try it page on the website.
- **SHA256SUMS** lists the SHA-256 of the four archives, one line each, in the format
  `sha256sum` writes and checks (`<64 hex digits>  <file name>`), so `sha256sum -c
  --ignore-missing SHA256SUMS` checks whichever archives were downloaded.
- **Why these names.** Name, version and target triple, joined by `-`, is what most
  Rust programs publish (`ripgrep-14.1.1-x86_64-unknown-linux-musl.tar.gz`), so
  people and tools recognise it; the triple says the architecture and the system
  without a table of nicknames. `.zip` for Windows, which unpacks it without extra
  tools; `.tar.gz` elsewhere, which keeps the executable bit. The version comes from
  the built program, so the name cannot disagree with it, and on a tag the check
  fails unless it is the tag's version.

### 5. Where they are built and where they go

Two jobs in `.github/workflows/release.yml`, after the guard, beside the other
rehearsal jobs:

- **`binary`**, one per target (§1): checks out the commit (without keeping GitHub's
  credentials), builds and packs with `ci/release-binary.sh`, runs the check of §6
  on the archive where it was built (on Linux, inside the glibc 2.28 container), and
  uploads it as the artifact `download-<target>`. **No cache**: a download is built
  from the commit alone, never from files a cache restored, which a pull request's
  run could have written. In the container, `rustup-init` of a fixed version
  (1.29.3), downloaded from `static.rust-lang.org` and checked against its SHA-256
  in the workflow before it runs, installs rustup; rustup then installs the
  toolchain of `rust-toolchain.toml`, as on the other runners.
- **`binary-check`**, one per target, on a fresh runner of the same system: downloads
  the artifact, and runs the check of §6 on it.

The `report` job waits for both, writes `SHA256SUMS` over the four archives, adds a
"Downloads" section to the benchmark report (each archive, its size, its SHA-256,
how many reference models gave the golden hashes, and what it needs from the
system), and keeps everything in the run's artifact `release-rehearsal`.

On a pushed tag, the `draft` job checks the archives against `SHA256SUMS` and creates
the **draft** release with the changelog as its notes and five more files: the
benchmark report, `SHA256SUMS` and the four archives. Nothing else changes about the
release: it is a draft, which only people with write access see, and the owner
publishes it by hand after the crates (ADR-0032 §7). `docs/releasing.md` says what to
check on the draft first.

**The guard needs no change.** `ci/release-guard.sh` forbids, in every workflow, a
`gh release create` without `--draft`, `gh release edit`, `--draft=false`, the
releases API (`/releases`), and in `release.yml` any secret and `id-token`. The new
jobs use none of them: the archives are attached by the same `gh release create
--draft` line that attaches the report, so there is no upload to a release that
already exists, and the draft job keeps `contents: write` alone. The jobs `binary` and
`binary-check` have the workflow's `contents: read`. The guard and its 134 test cases
pass unchanged.

**What this does not use.** `cargo-dist` writes its own release workflow, which
creates and publishes releases and installers (`curl | sh`, PowerShell), so it would
fight the guard and add a tool to trust; the upload actions (such as
`taiki-e/upload-rust-binary-action`) upload to a release that exists through the API,
which the guard forbids, and run more code with `contents: write`. A short script
under the guard does the same with nothing new.

### 6. The proof that each download works

`ci/release-binary-check.sh <archive> [version]` unpacks the archive into an empty
folder, as a user would, and fails unless:

1. the name is `taktsim-<version>-<target>` with the right extension for a tier-1
   target, the archive holds exactly the folder and four files of §4, and both
   licence texts are the repository's. The target is read from the end of the
   name, among the four, so a version may contain `-`, as a pre-release does;
   `ci/release-binary-check-test.sh` tests the names it accepts and refuses, and
   runs first in each `binary` job;
2. `taktsim --version` prints `taktsim <version>`; on a tag, `<version>` is the tag's;
3. `taktsim describe` prints the description of the commands;
4. for **every** reference model in `benchmarks/models/` (20 today), `taktsim
   validate` accepts it, and `taktsim run --format json` gives the model hash and
   the trace's stream hash written in the model's committed golden snapshot,
   `crates/taktsim-run/tests/snapshots/reference_models__reference_<model>.snap`.
   Principle 3 says the same model, seed and engine version give the same trace,
   byte for byte, on every platform, so any difference fails. The expected values
   are the ones the test suite already pins and checks on every target, read from
   the checkout, so this check has no list of hashes of its own to keep up to date;
5. what the program needs from the system: on Linux, no glibc symbol version newer
   than 2.28; on Windows, no import of the C runtime (`vcruntime*.dll`,
   `msvcp*.dll`, `api-ms-win-crt-*.dll`); on macOS, only libraries under
   `/usr/lib/` and `/System/Library/`, and a minimum macOS of 11.

It runs twice per target: in `binary`, where the program was built (so on Linux it
runs on glibc 2.28 itself), and in `binary-check`, on a fresh runner from the
uploaded artifact, which is the file the draft release attaches. It runs on every
pull request that changes the rehearsal, the scripts or what the packages hold
(release.yml's `paths`), so a broken download is caught before a tag, and again on
the tag.

What it cannot prove: that a Windows or macOS machine without developer tools
accepts an unsigned program (§7), since GitHub's runners do not quarantine files.
The owner's check of the draft (`docs/releasing.md`) covers the first run by hand.

### 7. Not signed, for now

The owner's decision. macOS and Windows warn before they run a program from the
internet that no known developer signed:

- **macOS** (Gatekeeper): "Apple could not verify 'taktsim' is free of malware". The
  user opens it anyway once in System Settings → Privacy & Security → "Open Anyway",
  or removes the quarantine mark in Terminal: `xattr -d com.apple.quarantine
  taktsim`. A file fetched with `curl` carries no mark and runs at once.
- **Windows** (SmartScreen): "Windows protected your PC". The user clicks "More info",
  then "Run anyway", or removes the mark in PowerShell: `Unblock-File .\taktsim.exe`.
  With **Smart App Control** on (Windows 11), or a company policy that allows only
  signed programs, an unsigned program cannot run at all; such users install with
  `cargo install`, or ask their IT department.

`docs/install.md`, the archive's README.txt and the Try it page say this. Signing
later (an Apple Developer ID with notarization; an Authenticode certificate) adds a
step to the `binary` job and changes no name, so it is a two-way door. It needs a
secret in the release workflow, which the guard forbids today: that change would be
a gate change of its own, with the owner's go-ahead.

### 8. Provenance attestations: not now

GitHub's build-provenance attestations (`actions/attest-build-provenance`) would let
anyone check, with `gh attestation verify`, that an archive was built by this
repository's workflow from a given commit, which SHA256SUMS cannot: whoever can
replace an archive on the release can replace SHA256SUMS beside it. They need
`id-token: write` and `attestations: write` on the job that attests.

The guard forbids `id-token:` anywhere in `release.yml` (ADR-0031 §4, ADR-0032 §2),
because it is what trusted publishing to crates.io and PyPI needs. Allowing it, even
narrowly in one job, loosens the guard, which needs the owner's go-ahead and its own
pull request (CLAUDE.md, "CI gates"). The risk would be small: crates.io gives a token
only to `publish.yml` in the environment `crates-io` (ADR-0032 §5), and PyPI has no
publisher for this repository. But the benefit for v0.2's users is small too:
checking an attestation needs the `gh` command, signed in, which the users of §1 are
the least likely to have, and SHA256SUMS already catches a broken download.

So v0.2 ships SHA256SUMS without attestations. A later pull request may propose a job
`attest`, on tags only, with exactly `contents: read`, `id-token: write` and
`attestations: write`, running only the attest action pinned by SHA over the
archives, and the guard rule that allows `id-token` there and nowhere else; it changes
no download.

## Security

- **What a download is built from.** The tagged commit, checked out without GitHub's
  credentials, on GitHub-hosted runners, with no cache. What goes into it, and how
  each is pinned:
  - the actions, by commit SHA; the Linux container image, by digest;
  - in the container, `rustup-init` by version and SHA-256, checked before it runs;
  - the Rust toolchain by version (`rust-toolchain.toml`, 1.99.1). rustup
    downloads it over HTTPS from `static.rust-lang.org` and checks each component
    against the hashes of that release's manifest; it does not check a signature;
  - the crates, by `Cargo.lock` (`--locked`), whose checksums cargo verifies, the
    same set that `cargo-deny` checks.

  Not pinned by this workflow: the GitHub-hosted runner images, and with them the
  rustup that comes preinstalled on the Windows and macOS runners, the MSVC and
  Xcode linkers, and `7z` and `tar`. Every other CI job uses the same images;
  GitHub updates them weekly. A change there could change how a download is
  linked, never which code is compiled into it, and the check of §6 runs on the
  result.
- **Who can change what is attached.** Before publishing, only someone with write
  access sees the draft; publishing it is the owner's click. A release anyone sees
  still comes only from that click: the guard forbids every other path.
- **What SHA256SUMS protects against.** A download broken on the way, or a mirror
  that serves something else. Not against someone who can edit the release itself:
  they can replace SHA256SUMS too. That needs write access to the repository and
  the owner's publishing of the draft, or the owner's account; two-factor
  authentication on it is the defence, as for publishing (ADR-0032, Security), and
  attestations would add a check (§8).
- **Unsigned programs** teach users to click through a warning; the documentation
  says to do it only for a file downloaded from the project's own release page and
  checked against SHA256SUMS.

## Consequences

- From v0.2.0, a user downloads one archive, unpacks it and runs `taktsim`: no Rust,
  no compiler, no installer. `cargo install --locked taktsim-cli` stays as the
  other route, and the only one for Alpine, glibc older than 2.28, Intel Macs and
  Windows on ARM.
- Each release rehearsal builds and checks four more programs, about as long as the
  A8 jobs on the same runners.
- The Linux container image is updated by a pull request that changes its pinned
  digest; the check of §6 runs on that pull request.
- macOS and Windows warn on the first run until the owner decides on signing.

## One-way doors

None is public before the v0.2.0 release is published; until then each costs a pull
request. After, as listed.

| Door | Commits to | Cost to reverse after publishing | Test that proves it |
| --- | --- | --- | --- |
| Archive names `taktsim-<version>-<target>.tar.gz` / `.zip`, with the Rust target triple | every script, document and link that downloads a release | links to published releases stay; a new scheme breaks scripts that build the URL from the version | `ci/release-binary-check.sh` (refuses another name) |
| One folder per archive, of the archive's name, with `taktsim`, `LICENSE-MIT`, `LICENSE-APACHE`, `README.txt` and nothing else | scripts that unpack and run the program | a script that expects the program at a path breaks | `ci/release-binary-check.sh` |
| `SHA256SUMS`, in `sha256sum`'s format, over the archives | scripts that check downloads | adding a file (signatures, attestations) is free; renaming or reformatting breaks them | the `report` and `draft` jobs (`sha256sum -c`) |
| Linux floor glibc 2.28 (manylinux_2_28) | which Linux systems run the download | lowering is free; raising drops users of the systems in between | `ci/release-binary-check.sh` (glibc symbol versions) |
| macOS floor macOS 11 (`MACOSX_DEPLOYMENT_TARGET=11.0`) | which Macs run the download | lowering is free; raising drops users of the macOS versions in between | `ci/release-binary-check.sh` (the program's minimum macOS) |
| The four targets | who can download a program | adding a target is free; removing one drops its users | the `binary` and `binary-check` matrices |

Two-way, free to change by review: the versions of the container image and of
rustup-init, the README.txt text, what the check runs beyond the above, signing (§7)
and attestations (§8), both of which add to a release without renaming anything.

## Amendments

Written where they stand, with this ADR's acceptance, each marked "Amended by
ADR-0048":

- **ADR-0010, "Portable builds"**, "the CLI ships as a single static binary per
  target": a single program per target that needs only the operating system, with
  the C runtime linked in on Windows; on Linux it links glibc dynamically, 2.28 or
  newer, ADR-0010's floor, and on macOS the system's libraries (§3).
- **Spec §10, "Tooling"**, releases cut by tag: the draft release also holds the
  prebuilt archives of the `taktsim` program for the four tier-1 targets and their
  `SHA256SUMS`.

## Tests

- `ci/release-binary-check.sh` on every archive, in the `binary` and `binary-check`
  jobs of the release rehearsal (§6), on every pull request that changes the
  rehearsal or the packaging, and on the tag.
- `ci/release-binary-check-test.sh`, first in each `binary` job: the archive names
  the check accepts (the four targets, releases and pre-releases such as
  `0.2.0-rc.1`) and refuses (the wrong extension, another target, no version).
- `ci/release-guard.sh` and `ci/release-guard-test.sh`, the guard's first job,
  unchanged (§5).
