# ADR-0007: Initial targets and gate levels for v0.1

- Status: accepted (2026-10-25); amended by ADR-0031: the measurements of M13;
  amended by ADR-0040: the two engine targets confirmed and gated at v0.2
- Date: 2026-10-25
- Blocks: M0 (CI gate configuration), M13 (release acceptance)
- Spec: §15 "Initial targets", §7 Layer 2, §9, §10, §11

## Context

Spec §15 asks that every number marked *initial target* be validated with
a prototype and recorded in an ADR. This ADR covers the targets that touch
v0.1. It also settles places where the spec gives two different answers
for when a gate applies, because CI has to be configured in M0. Later
targets (viewer frame times, calibration success rate, library
aggregation threshold) get their own ADRs in the tiers that need them.

## Inconsistencies in the spec

1. **Mutation gate.** §7 says "required for core" and §10 lists mutation
   as a required check on `main`; §11 lists "mutation gate on core" and
   "≥ 80 %" as v1.0 scope.
2. **`unwrap` / `expect`.** §7 says they are denied in library code; §11
   repeats "no `unwrap` or `expect`" as a v1.0 criterion. Not a conflict
   if it holds from day one; a conflict if it was meant to start at v1.0.
3. **Branch coverage on stable.** §7 requires Rust stable and 100 %
   branch coverage in core with `cargo-llvm-cov`. As far as I know (to be
   checked in M0), branch coverage in `cargo-llvm-cov` still needs a
   nightly toolchain.
4. **Analytical tests at 95 %.** "Simulation within the confidence
   interval of theory", applied to many cases at 95 % each, means a
   correct engine is expected to fail about one case in twenty. Runs are
   seeded, so the failure is not flaky but permanent, and changing seeds
   until it passes would defeat the test.

## Proposed gate levels

| Item | Spec | Proposed for v0.1 | Becomes required |
| --- | --- | --- | --- |
| `unwrap`, `expect`, `panic!` in library code | denied (§7) | denied via clippy from M0; one documented exception path for internal-invariant panics | M0 |
| Line coverage overall | ≥ 90 % (initial) | ≥ 90 %, gate from M2 | M2 |
| Branch coverage `taktsim-core` | 100 % (initial) | 100 %, measured in a separate CI job on a pinned nightly; all other jobs on stable | M2 |
| Mutation score `taktsim-core` | ≥ 80 % (initial), required | per-PR `cargo mutants --in-diff` on core, reported but not blocking; full run nightly | v1.0 (or earlier, see question 1) |
| Benchmark regression | > 10 % fails (§7) | instruction counts on Linux CI, > 10 % regression fails, from M2 | M2 |
| Throughput ≥ 1 M events/s/core (checks off), ≥ 200 k (checks on) | initial | measured on the reference hardware (ADR-0010) and recorded at M13, not gated | v0.2 (as spec §11 says); *amended by ADR-0040:* the release rehearsal fails if the median of 10 misses it |
| 1,000 components, 10 M events, ≤ 2 GB | initial | measured in M3 (trace) and M13 (full run) on the reference hardware, recorded | v0.2; *amended by ADR-0040:* the release rehearsal fails if a run does not complete in a 2 GB memory limit without swap |
| README example < 1 s | v0.1 criterion | Rust: release binary, run only, excluding build; Python: `import` plus the call, on the slowest CI runner | M13 |
| CI coverage 93–97 % of 1,000 experiments | v0.1 criterion | as written; seeded, so deterministic | M8 |

## Proposals for open details

- **Analytical tests (inconsistency 4).** Each case checks that theory lies
  within the simulated confidence interval at level 1 − 0.05/k, where k is
  the number of cases in the suite (Bonferroni, as the spec already uses
  for design comparisons). Seeds are fixed once when a case is added and
  never changed to make a case pass.
- **Warm-up recovery (A3).** On a model with a known transient of length
  L, MSER-5 must detect a truncation point between 0.9 L and 2 L in at
  least 95 % of 100 seeded runs. Validated with a prototype in M9 before
  this number is accepted. *Amended by ADR-0026 (owner, 2026-12-05):* a
  "run" is one experiment's detection over the mean WIP of its first ten
  replications; measured 100 of 100. *Amended by ADR-0030 (owner, 2026-12-05):* a "run" is one
  experiment's detection over the mean WIP of ten replications, its pilot,
  which it does not count; still 100 of 100. A single run's detection is less
  sure (85 of 100 on the same model), and the docs say so.
- **Invariant-violation panics vs 100 % branch coverage.** Each panic path
  is reached by a test that injects the violation through a test-only
  constructor, so no coverage exclusions are needed.

## Recommendation

Adopt the table above. Performance and memory targets apply to the
reference hardware in ADR-0010, never to a developer's machine. Every target marked "measured and recorded" gets
its measurement appended to this ADR, with machine and commit, before the
release that gates on it.

## Resolved questions

The owner accepted every recommendation in this ADR on 2026-10-25. The
questions as they were asked:

1. Mutation gate: blocking on core from v0.1 (strict reading of §7/§10),
   or advisory until v1.0 (reading of §11)? Recommended: advisory, with a
   per-PR report, because a blocking full mutation run is slow and the
   core is still changing quickly.
2. Accept a pinned nightly toolchain for the coverage job only?
3. Accept the Bonferroni rule for the analytical suite?

## Measurements

Appended as the recommendation above requires; details in the ADR named.

| Target | Measured | Machine and commit | Result | Details |
| --- | --- | --- | --- | --- |
| 1,000 components, 10 M events, ≤ 2 GB (trace part, M3) | 2026-10-27 | CI proxy (GitHub `ubuntu-24.04`, x86-64, 4 CPUs), PR #21 head `655ead5` | peak 3.4 MiB with the trace streaming to disk (3.3 MiB without); trace file 381.6 MiB, 40.0 bytes per record; median of 10 runs | ADR-0021 |
| Throughput ≥ 200 k events/s/core, checks on (M13) | 2026-12-05 | CI proxy (GitHub `ubuntu-24.04`, x86-64, 4 CPUs), PR #96: R1 `78821aa`, run 47575406205, baseline job on a Xeon 6975P-C; R2 `1437069`, run 47575882420, baseline job on a Xeon Platinum 8370C | reference line (20 components, 8 h), 200 replications on one thread, no trace: median 7,988,460 (R1) and 6,004,211 (R2) events/s; peak 4.2 MiB; median of 10 | ADR-0031 §2 |
| Throughput ≥ 1 M events/s/core, checks off (M13) | 2026-12-05 | as above | median 9,148,310 (R1) and 7,142,321 (R2) events/s; peak 4.2 MiB; median of 10 | ADR-0031 §2 |
| 1,000 components, 10 M events, ≤ 2 GB (full run, M13) | 2026-12-05 | CI proxy, runs R1 and R2 above, in a scope of 2 CPUs, 4 GiB, no swap (ADR-0010's minimum machine); the job's processor was not recorded | `taktsim run` of a 1,000-component line, 50 h: 10,676,386 events in 4.7 s, peak 25.8 MiB resident with the trace streaming to the store; no swap, no OOM kill; both runs | ADR-0031 §3 |
| README example < 1 s (A8, M13) | 2026-12-05 | GitHub-hosted runners of the four tier-1 targets, runs R1 and R2 above; processors not recorded | release build, median of 10, slowest Windows x86-64: 28.9 ms CLI (`validate` + `run`), 20.6 ms Rust | ADR-0031 §1 |
| Throughput ≥ 200 k events/s/core, checks on (M20, confirmed, gated from v0.2) | 2026-12-06 | CI proxy, PR #117, engine of `main` at `1b4fdb9`: R1 `8c5ebeb`, run 47697568975, baseline job on a Xeon 6973P-C; R2 `676b2eb`, run 47698066081, baseline job on an EPYC 9V74 | as M13: median 7,765,324 (R1) and 6,524,794 (R2) events/s; peak 4.3 MiB; median of 10 | ADR-0040 §3 |
| Throughput ≥ 1 M events/s/core, checks off (M20, confirmed, gated from v0.2) | 2026-12-06 | as above | median 9,769,436 (R1) and 7,802,828 (R2) events/s; peak 4.3 MiB; median of 10 | ADR-0040 §3 |
| 1,000 components, 10 M events, ≤ 2 GB (M20, confirmed, gated from v0.2) | 2026-12-06 | CI proxy, runs R1 and R2 above; model-size jobs on an EPYC 9V74 (R1) and an EPYC 7763 (R2) | in a 2 GB memory limit without swap, 10 runs per mode: `taktsim run` with the trace streamed to the store, median 6.05 s (R1) and 6.92 s (R2), peak 26.6 MiB resident, scope peak 593 MiB with page cache; the run alone, no trace, peak 12.3 MiB; no swap, no OOM kill | ADR-0040 §4 |
