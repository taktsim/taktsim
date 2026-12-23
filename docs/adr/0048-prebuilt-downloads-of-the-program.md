# ADR-0048: Prebuilt downloads of the program

- Status: accepted (2026-12-08, PR #168), by review; that there are downloads, and that they are
  not signed for now, by the owner; condensed 2026-12-21; amended
  2026-12-22: no download for macOS (owner, PR #234; ADR-0010)
- Full text, with the measurements:
  `git show c6c70f4:docs/adr/0048-prebuilt-downloads-of-the-program.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

Without a download, a user needs Rust, and on Windows a compiler, which a company laptop often
may not install. ADR-0010 promises one program per target.

## Decision

### 1. Targets: the three tier-1 targets

| Target | Runner | Archive |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `ubuntu-24.04`, manylinux_2_28 container | `.tar.gz` |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm`, manylinux_2_28 container | `.tar.gz` |
| `x86_64-pc-windows-msvc` | `windows-2025` | `.zip` |

Another target comes with its CI tests, not with a download alone. Up to 0.2.1 there was also
one for `aarch64-apple-darwin`; those stay on their release pages.

### 2. Linux: glibc 2.28, not musl

Built in the manylinux_2_28 container, pinned by digest, so it runs on RHEL 8, Debian 10, Ubuntu
20.04 and later. A static musl program would run on any Linux, but musl is not a tested target
(ADR-0010), and an experiment on all cores took about twice as long with its allocator. The
traces were the same. It can be added beside this one if the owner brings the target back.

### 3. Build flags

The workspace's release profile and Rust's default CPU baseline. Any `RUSTFLAGS` in the
environment fails the build. Only one setting is added: the C runtime linked in on Windows
(`+crt-static`). So a download needs only the operating system.

### 4. Archive names and contents

`taktsim-<version>-<target>.tar.gz` or `.zip`, and `SHA256SUMS` in `sha256sum`'s format. Each
archive holds one folder of its own name with exactly `taktsim` (`taktsim.exe`), `LICENSE-MIT`,
`LICENSE-APACHE` and `README.txt`. The version is the one the program prints, and on a tag the
tag's.

### 5. Where they are built and where they go

In `release.yml`: `binary` builds and checks each one, without a cache; `binary-check` checks
the uploaded file on a fresh runner; `report` writes `SHA256SUMS`. On a tag the **draft**
release holds them, and `publish.yml` publishes it once the owner approves (ADR-0032 §7). They
are attached by the same `gh release create --draft`, so the guard needed no change. Tools that
write their own release workflow, such as `cargo-dist`, would fight it.

### 6. The proof that each download works

`ci/release-binary-check.sh` unpacks an archive as a user would and fails unless:

1. its name and contents are those of §4, with the repository's licence texts;
2. `--version` agrees, and `describe` runs;
3. **every** reference model validates and gives the model hash and trace hash of its golden
   snapshot;
4. it needs no glibc newer than 2.28, and no C runtime on Windows.

It cannot prove that a user's machine accepts an unsigned program. The owner checks that by hand
on the draft (`docs/releasing.md`).

### 7. Not signed, for now

Signing costs money, so it is the owner's call. Windows warns on the first run, and
under Smart App Control or a strict company policy the program cannot run at all.
`docs/install.md` and the archive's README say what to do. Signing later changes no name, but it
needs a secret in the release workflow, which is a gate change.

### 8. Provenance attestations: not now

They need `id-token: write`, which the guard forbids in `release.yml`, and checking one needs the
`gh` command, which these users rarely have. `SHA256SUMS` catches a broken download, not someone
who can edit the release. A later job may add them, with the owner's go-ahead for the guard.

## Security

The actions, the container, `rustup-init`, the toolchain and the crates are pinned. The runner
images and the linkers on them are not, as in every CI job.

## Hard to reverse

| Decision | Reversing costs after publishing |
| --- | --- |
| Archive names, their one folder, `SHA256SUMS` | scripts that download, unpack and check |
| glibc 2.28 | raising it drops users; lowering is free |
| The three targets | removing one drops its users, as macOS after 0.2.1 did |
