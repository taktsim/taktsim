# ADR-0016: Benchmarks and the instruction-count regression gate

- Status: accepted (2026-10-26, PR #12), by the owner; condensed 2026-12-21
- Changed since by its own notes: accepted regressions (2026-10-26, owner's answers
  2026-11-05) and benchmarks that measured nothing (2026-12-05, issue #91), and by CLAUDE.md
  (who judges an accepted regression, which checks are required, which files need the owner's
  approval: 2026-12-26); the text below is what holds
  now
- Full text, with the runs that verified it:
  `git show c6c70f4:docs/adr/0016-benchmarks-and-regression-gate.md`
- How to benchmark, step by step: `CONTRIBUTING.md`

Code and other records cite the headings and answers, so they keep their names.

## Context

ADR-0007 asks for a gate against regressions above 10 %, and ADR-0010 forbids speed claims
from a developer's machine. Time on a shared CI runner is too noisy for a gate. The number of
instructions a program executes is not.

## Decision

**Tools.** `gungraun` (the renamed `iai-callgrind`) counts instructions in CI, under Valgrind
from the Ubuntu release pocket; `criterion` measures time locally, for tuning only. Both are
dev-dependencies of `taktsim-bench` only. The `gungraun-runner` version comes from `Cargo.lock`, so
updating the library updates the runner.

**Where.** `crates/taktsim-bench`, unpublished, using only the public API. The workloads are
shared by both harnesses, have fixed seeds and are tested against theory. Files are named
`instructions_<area>.rs` (gated) or `wall_<area>.rs` (local); any other name fails the gate, so
a benchmark cannot slip out of it. The crate is a gate path.

**Base against head, same runner.** The `bench` workflow measures the merge commit and its
first parent, one after the other in one job. The gate's scripts come from the **base**, so a
pull request that changes the gate is judged by the gate it changes.

**The rule.** A benchmark fails when `head × 100 > base × 110`, computed exactly. Each is
judged alone, on instructions only.

| Case | Verdict |
| --- | --- |
| Only in the head | new, passes |
| Only in the base | fails, unless the head's `ci/bench-removed.txt` names it |
| Head count 0 | fails, `measured nothing`; nothing can accept it |
| Fell by more than 50 % | fails, unless an entry accepts it |
| Base count 0 | fails, `no valid base`; nothing can accept it |
| Input that cannot be read, or nothing in common | exit 2: the gate fails closed |

The gate makes no speed claim. Absolute numbers are measured on the CI proxy (ADR-0010,
ADR-0040).

## Owner's answers

1. **An intended regression is never merged past the failing check.** The pull request that
   causes it adds a line to `ci/bench-accepted.txt`.
2. A stale entry fails only a pull request that changes the list.
3. The cap on an accepted rise is +1000 %. Beyond it, it is another workload: a new benchmark,
   with the old name in `ci/bench-removed.txt`.

### Accepted regressions

`<benchmark> +<N>% <reason>`, N from 11 to 1000, or `-<N>%`, N from 51 to 99, for a real fall.

- One exact benchmark that both sides measure, at most one entry each, a reason required.
- The entry must be needed, and the count must stay within its limit.
- The list is read from the head, but **only entries the pull request adds apply.** One that is
  already in the base is stale and never applies, so an acceptance never covers a later
  regression. A pull request that changes the list deletes the stale ones.
- The independent review judges the entry and the milestone summary names it (CLAUDE.md). The list
  is a gate file, so the pull request also carries `gate-change` and waits for the owner.

### A benchmark that measured nothing

Valgrind 3.22 silently reads no symbols from an executable whose two writable segments touch,
and every count was then 0. `crates/taktsim-bench/build.rs` links the benchmarks with
`-z norelro` on Linux, so there is only one such segment.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| A crate of its own | benchmarks inside each crate | puts their dependencies in core's manifest, and sees inlining users do not get |
| Comparing two fresh runs | gungraun's own baselines | need one version on both sides, and hide a removed benchmark |
| | a stored baseline from `main` | another runner on another day brings the noise back |
| An entry in a reviewed file | merging past a red check, or a label | neither is bounded nor recorded |
| Stale entries failing only some pull requests | failing every one | punishes authors who did not cause it |

## Hard to reverse

Nothing here ships. The gate and its files change only with the `gate-change` label; those in
`ci/` and `.github/` also need the owner's approval. Loosening the gate needs the owner's
go-ahead and is its own pull request.
