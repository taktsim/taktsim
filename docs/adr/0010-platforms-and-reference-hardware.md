# ADR-0010: Supported platforms and reference hardware

- Status: accepted (2026-10-25); amended 2026-10-25: tier 2 dropped;
  amended 2026-12-05: the physical reference machine comes with the viewer;
  amended by ADR-0048: what "a single static binary" means;
  amended 2026-12-21: Windows tests run on `main`, not on pull requests;
  amended 2026-12-22: macOS is no longer a target (owner, PR #234);
  amended 2026-12-22: the laptop the viewer is measured on (PR #233);
  amended 2026-12-23: no Python wheels until the bindings are built (owner);
  amended 2026-12-23: the exact laptop, read from the machine;
  amended 2026-12-24: when it is measured again (owner; ADR-0062 §6)
- Date: 2026-10-25
- Blocks: M0 (CI and wheel matrix), M2 (benchmark numbers), M13 (release
  performance report)
- Spec: §7 Tooling baseline (Linux, Windows), §9 Performance and
  Model size, §14 reference load ("five-year-old laptop with integrated
  graphics")

## Context

Owner requirement (2026-10-25): the software must run well on ordinary
PCs, not only on fast Apple Silicon Macs. Development happens on an M2 Mac,
and the spec's performance numbers (≥ 1 M events/s/core, 1,000
components in ≤ 2 GB) say nothing about which machine they apply to. If
they are measured on the development machine, they are met on hardware
most factory engineers do not have.

Spec §14 already defines a low-end reference for the viewer: a
five-year-old laptop with integrated graphics. This ADR uses the same
machine class for the engine and settles which platforms are built and
tested.

## Decision drivers

- Typical users work on company-issued Windows laptops, x86-64, often 8 GB
  RAM and locked down (no admin rights, no compilers).
- Deterministic replay must hold across CPU architectures, not only
  across OSes: x86-64 and ARM64 (Apple Silicon, ARM Linux servers,
  Windows on ARM laptops).
- Measurements must come from hardware that represents users.

## Proposal

### Platform tiers

| Tier | Targets | What CI does |
| --- | --- | --- |
| 1 | `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | full test suite, cross-platform golden-trace hash comparison, release binaries (on a pull request, the two Linux targets only: amended 2026-12-21) |
| — | `aarch64-apple-darwin` and `x86_64-apple-darwin` (Macs), `aarch64-pc-windows-msvc` (Windows on ARM), musl Linux x86-64 | not supported and not built (amended 2026-10-25 and 2026-12-22); added back as tier 1 when a user needs one |

Minimum OS versions: Windows 10, Linux with glibc ≥ 2.28
(`manylinux_2_28`: RHEL 8, Debian 10, Ubuntu 20.04 and later). 32-bit
targets are not supported.

The deterministic-replay criterion (A4) is checked across all tier-1
targets, which covers both CPU architectures.

### Portable builds

- Shipped binaries use the Rust default CPU baseline for each
  target. No `-C target-cpu=native` or similar in committed
  configuration.
- SIMD or other CPU-specific code only with runtime feature detection and
  a scalar fallback that gives bit-identical results, tested on both
  paths.
- No `f64::mul_add` in engine or sampling code: on x86-64 CPUs without FMA
  it falls back to slow software, and keeping one arithmetic path keeps
  traces simple to reason about. Rust never fuses multiply and add on its
  own, so ordinary arithmetic is the same on x86-64 and ARM64.
- Install without compilers: the CLI ships as a single static
  binary per target. Python bindings, when they are built, come as
  prebuilt wheels for every tier-1 target. *Amended by ADR-0048:* a
  single program per target that needs only the operating system: the C runtime linked in on
  Windows; on Linux, glibc linked dynamically, 2.28 or newer (built in
  the manylinux_2_28 container).

### Reference hardware

- **Reference machine** (performance targets apply here): a mid-range
  laptop from around 2021, x86-64, 4 cores / 8 threads (Intel Core
  i5-1135G7 or AMD Ryzen 5 5500U class), 8 GB RAM, integrated graphics,
  SSD, Windows 11. This is the class the targets are for; the viewer's
  (§14) are measured on the owner's laptop, which differs from it (amended
  2026-12-22, below).
- **Minimum machine** (must run, no performance target): 2 cores, 4 GB
  RAM. The 1,000-component reference model must complete there without
  swapping.
- **Parallel replications** are limited by memory as well as cores: the
  default number of parallel replications is the smaller of the core
  count and what fits in the memory budget (estimated per replication
  from a checked warm-up run), so a run sized on a 32 GB workstation
  does not exhaust an 8 GB laptop.

### Measurement

- Regression gate (ADR-0007): instruction counts on Linux CI, independent
  of the runner's speed.
- Absolute numbers (events/s, peak memory, README example time): until a
  physical reference machine is available, measured on a standard
  GitHub-hosted x86-64 Linux runner (4 vCPU), median of at least 10 runs,
  and reported as "CI proxy". From v0.2 on, the release report also
  includes the physical reference machine, which spec §14 already requires
  for the viewer check.
- Numbers from developer machines (including Apple Silicon) are never
  cited as evidence that a target is met. They may be reported next to the
  reference numbers, labelled.
- README example < 1 s (A8) is measured on the slowest tier-1 CI runner.

## Trade-offs

- A Windows x86-64 reference machine is slower than the development Mac,
  so some targets from spec §9 may need to be revised downward in
  ADR-0007 at v0.2. That is the intended outcome: the numbers then
  describe what users get.
- Three tier-1 targets lengthen CI. ARM64 Linux runners are free for public
  repositories on GitHub; Windows is the slowest runner and sets the CI
  time.
- Someone has to own a physical reference laptop by v0.2.

## Resolved questions

The owner accepted this ADR as proposed on 2026-10-25. The questions as
they were asked:

1. Do the tiers match the machines your users have? In particular: is
   Windows on ARM worth tier 2, and are Intel Macs still relevant?
2. Is the reference machine class right (2021 mid-range x86-64 laptop,
   8 GB, Windows 11), or do your users have older or weaker machines?
3. Do you have, or can you get, such a laptop by v0.2?

## Amendment (2026-10-25)

The owner dropped tier 2. Intel Macs are no longer sold, Windows on ARM is
rare in companies, and musl only matters for very small containers; none of
the expected users needs them yet. The three CI jobs are removed. A target
comes back as tier 1, with a must-pass CI job, as soon as a user needs it. Cross-architecture determinism stays covered: x86-64 (Linux,
Windows) against ARM64 (Linux).

## Amendment (2026-12-05)

The owner slimmed v0.2 to what an agent needs to check a model against
measured data, and the viewer left it (spec §11, "Moved out of v0.2"). The
physical reference machine is therefore needed from the tier that brings
the viewer, not from v0.2: the viewer cannot be checked without it (spec
§14), while the engine's numbers have a stand-in. Until the machine exists
they stay "CI proxy": v0.2 confirms or revises the engine's targets
(ADR-0007) on that runner, labelled as such, and they are measured again on
the physical machine once there is one. "From v0.2 on" under "Measurement",
and "by v0.2" under "Trade-offs" and in question 3, now read "from the tier
that brings the viewer".

## Amendment (2026-12-21)

The owner took the Windows tests, and the macOS ones there were then, off pull
requests. A pull request waited a median of 15.5 minutes, most often for the
Windows tests (issue #191).

- **On `main`**, the tests, the hash comparison and the README timing (A8) run
  on all three targets, for every push that can affect them.
- **On a pull request**, they run on the two Linux targets. So x86-64 is still
  compared with ARM64 before a merge. The label `all-targets` runs all three.
- **A failure on `main`** opens an issue. A run whose jobs only never got a
  machine is re-run, up to three times.
- **A release** is tagged only on a commit whose run on `main` is green, and the
  release rehearsal still builds and checks the program on all three targets.

What this costs: a fault that shows only on Windows is found after the
merge, not before it. Reversing it is a change to `ci/ci-targets.sh`.

## Amendment (2026-12-22)

### macOS is no longer a target

The owner dropped macOS. GitHub cancels a job that waits 15 minutes for a macOS
machine, which failed runs on `main` and held up releases although nothing was
wrong with taktsim. 0.2.1 is the last release with a macOS download.

- **No job runs on macOS**, in CI or in a release, and no wheel will be built
  for it.
- **A Mac user** can build the program with `cargo install`. Nothing in the code
  is removed or made to fail there, but nobody tests it: that it builds, and that
  it gives the same traces, is likely and not proven.
- **What the tests lose:** a third operating system, with a math library and a
  compiler back end of its own. ARM64 is still compared with x86-64, on Linux.

A user who needs macOS brings it back as tier 1, as any other target: its lines
in `ci/ci-targets.sh`, `release.yml` and the `ci/release-binary*.sh` scripts, and
its two required checks. The macOS problems since then have to be fixed first,
and the wait for machines returns with it.

### The laptop the viewer is measured on

The viewer is now v0.4 (ADR-0050), so the physical machine is needed next. The
owner has no Windows PC and offers their own laptop, a UM3402Y (an ASUS Zenbook
14, by its model code). The class above stays what the targets are for, because
it describes the users. The laptop is the machine the viewer is measured on, as
read from it on 2026-12-23:

| | Class above | The owner's UM3402Y | What it means |
| --- | --- | --- | --- |
| Graphics | integrated, AMD or Intel | integrated, AMD Radeon (Barcelo) | comparable; Intel graphics are not covered |
| Display | not stated | 2880 × 1800 at 90 Hz | more pixels than Full HD: harder, when drawn at full resolution |
| Processor | 4 cores / 8 threads, around 2021 | AMD Ryzen 5 5625U, 6 cores / 12 threads | faster: long tasks, scrubbing and live reload pass more easily |
| Memory | 8 GB | 15 GiB, as the system reports it | a pass says nothing about 8 GB |
| System | Windows 11 | Linux, Wayland with Hyprland | Windows is not covered |

- **What it settles:** whether the targets of spec §14 are met on this laptop,
  for the viewer's own ADR and in the manual check, which ADR-0062 §6 says when to repeat.
- **Each result names** the laptop's exact processor, memory, system, browser and
  drawing resolution.
- **What it leaves open, and a release says so:** Windows, 8 GB of memory, a
  slower processor and Intel graphics. The viewer's ADR decides what can stand in,
  for example slowing the processor in the browser's developer tools. A laptop of
  the class, borrowed or bought, closes the gap.
- **The engine's targets** stay on the CI proxy runner (ADR-0040), and measuring
  them again on a physical machine waits for a laptop of the class. A run on this
  one may be reported beside them, labelled, and is not evidence that a target is
  met. So a release report includes a physical machine from v0.4 on for the
  viewer's targets only.
- **An exception, for the viewer only:** "Numbers from developer machines are
  never evidence" ("Measurement") still holds for everything else.
- **Scrubbing within 200 ms** (§14) is judged here too: it comes with v0.4 (ADR-0050).
