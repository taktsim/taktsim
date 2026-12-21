# Roadmap

Derived from [spec.md](spec.md) section 11. A tier ships only when every
acceptance criterion in its row is demonstrated by an automated test or a
benchmark report. Milestones are ordered: each builds only on the ones
before it, and each ends with green CI on every tier-1 platform
(ADR-0010: Windows x86-64, Linux x86-64 and ARM64, macOS ARM64).

Status: ADR-0001 to ADR-0050 accepted, the latest on 2026-12-20. Each ADR's
status line has its date. A milestone does not start while an ADR it depends
on is proposed.

## v0.1 Engine

### v0.1 acceptance criteria → where they are proven

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| A1 | Analytical reference suite passes (M/M/1, M/M/c, 3-station serial line) | M10 |
| A2 | 95 % CIs contain the true value in 93–97 % of 1,000 seeded experiments (steady state: throughput and utilization on short runs, every KPI on long runs; ADR-0027) | M8, re-run in M10 |
| A3 | Warm-up detection recovers a known transient | M9 |
| A4 | Deterministic replay test passes on all three OSes (checked on every tier-1 target, x86-64 and ARM64) | M3 (mechanism), M7 (real models) |
| A5 | Schema committed and fresh (Python stubs moved to v0.2 with the bindings) | M4 |
| A6 | 100 % branch coverage in `taktsim-core` | M0 (gate), M2 (reached) |
| A7 | clippy pedantic clean, no `unsafe` | M0 (gate), every milestone |
| A8 | README example runs in < 1 s from the CLI and from Rust | M13 |

---

### M0 — Workspace skeleton and CI gates

Status: done (PR #1, 2026-10-25). Toolchain and tooling: ADR-0011.

No domain code. The gates exist before there is anything to gate, so no
later milestone can lower them.

- Cargo workspace with the v0.1 crates only: `taktsim-units`, `taktsim-core`,
  `taktsim-trace`, `taktsim-model`, `taktsim-components`, `taktsim-stats`, `taktsim-adapters`
  (feature `csv`), `taktsim-cli`; `python/` package. Later crates are added
  in the tier that needs them.
- Workspace-level lints: `forbid(unsafe_code)`, `deny(missing_docs)`,
  clippy `pedantic`, `unwrap_used`, `expect_used`, `panic` denied
  (exception path: see CLAUDE.md), `-D warnings`.
- Pinned MSRV in `rust-toolchain.toml` / `rust-version`, MSRV job in CI.
- CI in spec §10 order, minus steps for crates that do not exist yet (WASM,
  viewer, benchmarks from M2): rustfmt → clippy → cargo-deny → nextest →
  coverage gate → Python (pytest, ruff, pyright strict on 3.13–3.15) → docs
  build with a doc example on every public item. Schema and stub freshness
  checks arrive with M4 and M12; mutation testing of changed core code runs
  on every PR as advisory.
- Matrix: the tier-1 targets from ADR-0010, all must pass (since 2026-12-21 all four on `main`, the two Linux ones on a pull request). No `target-cpu=native` anywhere in committed config.
- DCO sign-off check on every commit (ADR-0006).
- Conventional Commits check; `git-cliff` config; "core commit references a
  test" check; `gate-change` label check and CODEOWNERS for gate files;
  actions pinned by SHA with Dependabot.
- `LICENSE-MIT`/`LICENSE-APACHE` (ADR-0006, already added), `README`, `CONTRIBUTING` (CI contract),
  `CODE_OF_CONDUCT`, `SECURITY`, issue templates (bug, component proposal
  with invariants, adapter proposal), `docs/adr/`.

**Proves:** A6 and A7 as gates. **Exit:** CI green on an empty workspace,
and a deliberately broken branch (an `unwrap`, an `unsafe` block, an
uncovered branch in core) fails the matching gate.
**Depends on:** ADR-0006, ADR-0007, ADR-0008, ADR-0010 (all accepted).

### M1 — Units (`taktsim-units`)

Status: done (PR #2, 2026-10-25). Implementation: ADR-0012.

- Own newtypes (ADR-0012): `SimDuration` and `SimTime` (integer
  nanoseconds, ADR-0001), `Count` (`parts`), `Rate` (`parts/s`, `/min`,
  `/h`), `Ratio` (`%`). Material dimensions (`kg`, `l`, `m`) and conveyor
  speeds arrive with their first use in v0.2, where their representation
  is decided.
- Exact parser for `42s`, `12min`, `0.5h`, `8h`, `20 parts`, `2%`;
  `Display` that round-trips. Checked arithmetic only, typed errors that
  name what was found, what is allowed and an example.

**Proves:** spec §7 "units are types". **Tests:** proptest parse ↔ display
round-trip and checked arithmetic against integers; `compile_fail` doc
tests (error codes checked on nightly) showing a duration and a rate, or
two instants, cannot be combined; error messages name the allowed units.
**Depends on:** ADR-0001 (time representation).

### M2 — Engine core (`taktsim-core`)

Delivered in three pull requests:

- **M2a, randomness** (done, PR #3; ADR-0013 accepted): Philox4x64-10 streams keyed by component and purpose, the
  ADR-0003 duration distributions, `libm` for all transcendental math
  (enforced by clippy), statistical tests per distribution, and
  cross-platform golden digests.
- **M2b, the engine** (done, PR #5; ADR-0018 accepted): event queue, clock, run
  loop with horizon, event and cancellation limits, items and
  conservation, the component trait and context, invariant checks, error
  reports with the last 32 events, trace records. The regression gate
  itself is track C.
- **Queue benchmark** (done, PR #19): synthetic workloads in
  `taktsim-bench`, with numbers from the CI runner in ADR-0001. They do not
  finish ADR-0001's validation plan: the queue structure stays provisional
  (ADR-0001, "M2 measurements").

- Event queue per ADR-0001, with deterministic tie-breaking and
  cancellation (needed for failures that interrupt a cycle).
- Simulation clock, run loop, budget and cancellation hook (synchronous;
  the async boundary is a v0.2 ADR).
- Counter-based RNG, one stream per component id, so adding a component
  does not shift the others. Distribution sampling with platform-independent
  math (see "Decisions not in §15" below).
- `Component` trait: typed parameters, state machine over engine events,
  invariant list. Invariant runner and global conservation check at every
  event; violation aborts with the event trace that led to it.
- Trace events emitted through a sink trait; core does no I/O.
- Event-queue benchmark on synthetic workloads; ADR-0001 updated with
  numbers. Done (PR #19).

**Proves:** A6 reached (100 % branch coverage in core). **Tests:** unit
tests per primitive; proptest: queue pops in non-decreasing time with
stable tie order, same seed → same event sequence, adding an unrelated
component leaves other streams unchanged; conservation violation is
detected and reported.
**Depends on:** ADR-0001.

### Parallel tracks (owner's decision, 2026-10-25)

Built alongside M2b, each in its own PR, because they need nothing from the
engine's event loop:

| Track | Scope | Milestone part | ADR number |
| --- | --- | --- | --- |
| A | `taktsim-stats`: t quantiles, confidence intervals, sequential replication control, time-weighted statistics, MSER-5; coverage (A2) and warm-up (A3) tests on synthetic data | M8, M9 | 0014 |
| B | `taktsim-model::expr`: parser, type checker, evaluator, printer (ADR-0009) | M6 | 0015 |
| C | criterion and instruction-count benchmarks; > 10 % regression gate (ADR-0007) | M2 | 0016 |
| D | `taktsim-adapters` feature `csv`: observation table, CSV import and export, fixtures | M11 | 0017 |

All four are merged: A in PR #9, B in #10, C in #12 (replacing #6), D in
#8; ADR-0014 to ADR-0017 are accepted.

M8, M9 and M6 still finish after M2b and the milestones they depend on:
the engine-facing parts (KPIs over traces, routing with conditions) come
with them. M11, with result and trace export, left v0.1 (owner,
2026-12-05; see "Later tiers").

### Parallel tracks in v0.2 (owner's decision, 2026-12-06)

Three tracks, each with its own branches, pull requests and ADRs, because
what each needs is already accepted:

| Track | Milestones, in order | ADR number |
| --- | --- | --- |
| A, the main line | M14 (M14a, then M14b), M15a, M15b | 0033 for M14; M15a's ADR is written while M14 is built |
| B | M15c; then M16, once M15a's ADR has settled the start date | 0034 for M15c |
| C | M17 | 0035 |
| M20's measurement (owner, 2026-12-06) | the engine's performance targets on the CI proxy runner | 0040 |

M18 joins B and C (it needs M16 and M17); M19 and M20 come after all
three, except M20's performance measurement, which runs as a track of its
own from 2026-12-06 (owner, 2026-12-06; ADR-0040). The
rule of 2026-10-25 holds: a track does not edit the roadmap,
the ADR index or CLAUDE.md, and the lead session integrates. A Try it step
that needs another track's milestone (M15c's comparison needs M15b) is
done when that milestone lands.

### Next steps (2026-12-21)

v0.1.0 is released (2026-12-06): the eight crates and the placeholder
`taktsim` are on crates.io, published from GitHub (ADR-0032), with trusted
publishing for the nine crates and the token deleted. M0 to M10 and M13
are done; M11, the CSV adapter, and M12, the Python bindings, left v0.1
(owner, 2026-12-05).

v0.2.0 is released (2026-12-20; M20): the tag `v0.2.0` on `b093d17`, the
nine crates at 0.2.0 on crates.io, and the GitHub release with the program
for the four tier-1 targets. Every milestone of v0.2, M14 to M20, is done,
each with its status line below. Before the next release, the `crates-io`
environment's rule is checked: GitHub recorded no approval for the
publishing runs of 0.1.0 and 0.2.0 ([`docs/releasing.md`](releasing.md),
"How 0.2.0 went", item 5).

**Next is v0.3 Lines** (ADR-0050): which kinds of line a model can
describe. Its milestones are cut below ("v0.3 Lines"; owner, 2026-12-21,
PR #187). In this order:

1. **The six fixes** of the wrong behaviours that the pass over the agent
   interface found in 0.2.0 (issue #181; "Before v0.3" below) are done (PRs
   #188, #189 and #192, 2026-12-21).
2. **The 0.2.1 release**: its release pull request is merged (PR #190, every
   crate at 0.2.1). What remains is the owner's
   ([`docs/releasing.md`](releasing.md)): the `crates-io` environment's
   rule checked, the tag `v0.2.1` on that pull request's last commit, the
   draft release checked, and the crates published with `auth=trusted`, the
   first release with trusted publishing for all nine crates.
3. **PR #186** (ADR-0051), merged right after 0.2.1's release pull request.
4. **The gate pull request for the nightly checks**: fuzzing, the
   dependency check on a schedule, and the rules' wording: done (PR #194;
   "Before v0.3" below).
5. **M21**, the first milestone of v0.3: an agent reads less and guesses
   less (the rest of issue #181). Then M22 to M26.

Meanwhile, at no cost to the milestones: a measurement of CI time ("Before
v0.3" below).

Waiting for the owner (do not do without a go-ahead): making
`benchmarks (instruction counts, > 10 % regression fails)` a required
check in the `main` ruleset; reserving the names on PyPI;
trademark search; legal entity; the review of "pull requests by
invitation", which `CONTRIBUTING.md` says comes at v0.3 (ADR-0050,
question 3).

### M3 — Trace format and replay

Status: done (PR #21, 2026-11-05). Format and replay: ADR-0021.

- Trace writer and reader per ADR-0004 in a new `taktsim-trace` crate,
  streaming to disk (never fully in memory).
- 10 M synthetic events: peak memory and file size recorded on the CI
  proxy runner (ADR-0010).
- Replay mode: re-execute from a trace and assert identical state at every
  event.
- Golden-trace harness (`insta`) and a cross-platform job that runs the
  reference models on every tier-1 target and compares trace hashes.

**Proves:** A4 mechanism. **Tests:** replay of a toy model; golden trace
snapshot; the cross-platform hash job fails if one target differs.
**Depends on:** ADR-0004.

### M4 — Model format and loader (`taktsim-model`)

Status: done (PRs #23, 2026-11-04, and #24, 2026-11-05; fixes in #36,
2026-11-05). Loader and schema: ADR-0020.

- Model document types: header (`format: "1.0"`, ADR-0008), `model`, `experiment`,
  `components`, `flow` (chain shorthand plus edge list with branch, merge
  and loop-back), `observe`.
- Loader per ADR-0002: strict parsing, unknown keys rejected, id uniqueness
  and reference checks, unit checks, `include:` with content hashing, model
  hash.
- Distributions per ADR-0003.
- Error type: field path, what was found, what is allowed, one valid
  example.
- JSON Schema generated from the Rust types, committed under `schemas/`,
  freshness check in CI.

**Proves:** A5 (schema part); principle 2 (rejection at load time).
**Tests:** every documented example in the spec and docs loads; a corpus
of malformed models each fails with the expected path; proptest: valid
document → normalize → hash is stable, and YAML vs JSON forms of the same
model have the same hash; schema freshness check fails on a stale schema.
**Depends on:** ADR-0002, ADR-0003.

### M5 — Components: Source, Machine, Buffer, Sink (`taktsim-components`)

Status: done (PR #41, 2026-11-30). Components: ADR-0022.

- Source: arrival distribution, variant mix, batch size.
- Machine: cycle time, MTBF, MTTR, setup matrix by variant, capacity;
  states idle / busy / blocked / starved / down / setup as an enum with
  exhaustive matches.
- Buffer: capacity, discipline FIFO / LIFO / priority.
- Sink.
- Compile-time registration; schema generator picks components up
  automatically.
- Runtime invariants from the spec §4 component table for these four.

**Proves:** per-component invariants. **Tests:** unit tests per state
transition; proptest on generated chain models: conservation, `0 ≤ fill ≤
capacity`, never more than `capacity` units in process; schema contains
every registered component.

### M6 — Routing and control

Status: done (PR #56, 2026-12-05). Routing, choice and dispatching rules,
loops and decision records: ADR-0023.

- Expression language per ADR-0009 for edge conditions: parser, type
  checker, evaluator.
- Edge conditions, split ratios, resource pools with choice rules (first
  free, shortest queue, lowest utilization, preferred with fallback).
- Dispatching rules as typed enums: FIFO, EDD, SPT, minimum setup,
  priority class.
- Every control decision written to the trace with the rule and the
  candidates.

**Proves:** routing part of the v0.1 scope. **Tests:** expression
grammar exhaustively tested (every production, every type error); proptest
that split ratios converge to their declared shares; each dispatching rule
picks the expected unit on hand-built queues; trace contains a decision
record for every routing choice.
**Depends on:** ADR-0009. EDD and priority rules need due dates and
priorities before order lists exist (v0.2). In v0.1 a Source can assign
them: an optional `due_in` (duration or distribution from creation) and a
priority-class mix. Units without a due date sort after all units with
one, then FIFO. Order lists replace this in v0.2 without breaking it.

### M7 — CLI `validate` and `run` (`taktsim-cli`), first end-to-end runs

Status: done (PRs #42 and #55, 2026-11-30). Commands, result and run store:
ADR-0024.

- The agent contract of ADR-0019 starts here, so v0.1 is already usable
  by an agent: `taktsim describe` (generated from the argument parser and
  the result types, committed as `schemas/cli/describe.json`, fresh in
  CI), `taktsim schema`, `--format json` on every command, typed JSON
  errors on stderr, and the exit codes of ADR-0019.
- `taktsim validate <model>`: machine-readable errors (JSON) with
  `--format json`, human-readable rendering by default; both from the same
  typed error.
- `taktsim run <model> --seed … --horizon …`: results and trace reference
  with provenance (model hash, engine version, seed list, platform); runs
  kept in the run store (`.taktsim/`, ADR-0019).
- Reference models in `benchmarks/` (chain, branch/merge, rework loop,
  pool).

**Proves:** A4 on real models. **Tests:** CLI snapshot tests; golden
traces for every reference model on every tier-1 target; replay of every
reference model; every documented example of `validate` and `run`
accepted and every malformed one rejected with a path-level JSON error
and the documented exit code; `describe` fresh.
**Depends on:** ADR-0019.

### M8 — Statistics: KPIs and terminating experiments (`taktsim-stats`)

Status: done (PR #70, 2026-12-05). KPIs, replications and precision: ADR-0025.

- KPIs: throughput (per product), state shares (per resource), WIP
  (time-weighted, per buffer and system), lead time per unit as a
  distribution.
- Independent replications in parallel (`rayon`), each single-threaded.
- Confidence intervals from replications; sequential replication control
  to a declared relative precision within the budget; report states the
  achieved half-width and whether precision was reached.

**Proves:** A2. **Tests:** KPIs against hand-computed traces; CI coverage
test with 1,000 seeded experiments on an analytical case. Because seeds
are fixed, this test is deterministic, not flaky.

### M9 — Steady-state experiments and warm-up

Status: done (PR #80, 2026-12-05). Warm-up rule, MSER-5 and what the KPIs leave
out: ADR-0026.

- Loader rejects steady-state experiments without a warm-up rule.
- Fixed warm-up and MSER-5 detection; detected length reported; statistics
  exclude it.
- Batch means with the autocorrelation check: after v0.1 (owner,
  2026-12-05; the spec allows, not requires, it).

**Proves:** A3. **Tests:** a model with a known injected transient; MSER-5
recovers its end within a declared tolerance; loader test for the missing
warm-up rule.

### M10 — Analytical reference suite

Status: done (PR #82, 2026-12-05). Cases, comparisons and what A2 claims for
steady-state KPIs: ADR-0027.

- M/M/1, M/M/c, 3-station serial line with closed-form throughput and WIP
  (rstest tables over load levels).
- Simulation result within the CI of theory; CI coverage test (A2) re-run
  on these cases.

**Proves:** A1, A2.

### M11 — moved out of v0.1

The CSV adapter left v0.1 (owner, 2026-12-05). Its input side, the
observation table and the CSV reader and writer, is in the library already
(track D, ADR-0017) and gets its first user with `compare` in v0.2. Its
export of results and traces would repeat what the JSON result and v0.2's
`trace query` give, so it comes with them; see "Later tiers". The number
stays free.

### M12 — moved out of v0.1

The Python bindings left v0.1 (owner, 2026-12-05): agents use the CLI, and
anyone can call it from Python and read its JSON. They are built when early
users ask for them; see "Later tiers". The number stays free, so the
milestones keep their names.

### M13 — v0.1 release

Status: done (2026-12-06, PR #96). Release: ADR-0031; checklist:
`docs/v0.1-acceptance.md`. Released as 0.1.0 on 2026-12-06 (PR #97, the
tag `v0.1.0`, published from GitHub per ADR-0032, PRs #98 and #99).

- README 30-second example; CI test that times it from the CLI and from
  Rust (< 1 s) on the slowest tier-1 runner.
- Performance baseline on the reference line model (events/s with checks
  on and off, peak memory), measured on the CI proxy runner per ADR-0010,
  never on a developer Mac; ADR-0007 updated with the measurements.
- 1,000-component model completes on a 2-core, 4 GB runner without
  swapping (ADR-0010 minimum machine).
- `cargo-mutants` run on core as advisory (per ADR-0007).
- Release dry run: tag → crates.io, docs (mdBook + rustdoc), changelog,
  benchmark report on the GitHub release.
- Acceptance checklist: each of A1–A8 linked to its test or report.

**Proves:** A8; tier acceptance.

### Decisions not in §15 that v0.1 also needs

The spec marks these as *defaults* to confirm in an ADR. They will be
written at the start of the milestone that uses them:

- MSRV value (M0).
- Coverage tooling: branch coverage in `cargo-llvm-cov` needs a nightly
  toolchain, while the project targets stable (M0, covered in ADR-0007).
- RNG algorithm and platform-independent float math (M2, ADR-0013):
  Philox4x64-10 (PCG64 is not counter-based) and `libm` for all
  transcendental functions.
- Units implementation: `uom` vs own newtypes (M1, ADR-0012).
- YAML parser crate (M4, inside ADR-0002).
- Component registry (`inventory`) and schema generator (`schemars`)
  (M4/M5).
- Python stub generator (with the Python bindings, after v0.1, inside ADR-0005).

---

## v0.2 Agent

Scope (owner, 2026-12-05): **an agent models a real line, checks the
model against measured data, and answers a what-if about it.** v0.2 gives
the agent the rest of its commands, four things a real line has that v0.1
cannot say (shifts, scrap and rework, OEE, a planned order of variants),
and `compare`, which says how far a model is from a CSV of measurements,
and how far one run is from another. What an agent does by hand here, changing the model and comparing
again, is what `calibrate` automates in v0.4. Everything else the spec
once put in v0.2 is under "Later tiers".

The milestones continue v0.1's numbers; M11 and M12 stay free. One at a
time within a track ("Parallel tracks in v0.2"), and each ends with a step
on the Try it page.

**Eight limits of v0.1.0 (owner, 2026-12-06).** On 2026-12-06 agents
answered what-if questions about two invented lines (4 and 8 machines)
with v0.1.0, learning the tool from `describe`; they got the right
answers, but had to script around the tool at eight points. The owner
placed each:

- a break in a shift: M16, as planned;
- a line left as it is overnight: M16, KPIs per shift;
- a retest that depends on the unit's history: M17's ADR;
- one change to a model without a second file: M15b's ADR;
- the value of each replication: M14; the share of replications that
  reach a target: M15b;
- traces at the scale of an experiment: M14;
- what a failure does to the unit in work: a small PR before M14 ("Next
  steps");
- a fixed order of variants: M15c, the one addition to v0.2's scope.

### v0.2 acceptance criteria → where they are proven

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| B1 | An agent completes the tutorial from the CLI alone, starting from `describe`, in an automated test; the tutorial ends with a model that `compare` passes against a CSV of measured data and with a what-if answered by a difference and its accuracy | M19 |
| B2 | Every command rejects every malformed example with a path-level JSON error | M14, M15a, M15b (commands); M15a, M15c, M16, M17 (model sections) |
| B3 | `describe` is committed and fresh | M14, M15a, M15b (the gate exists since M7) |
| B4 | The CSV adapter passes its fixture tests | M15a |
| B5 | Over 1,000 seeded cases, `compare` fails a model against data generated from that same model no more often than its stated error rate; it fails a model with one deliberately wrong parameter and names the metric | M15a |
| B6 | `compare` reports every observation it did not use, with the reason | M15a |
| B7 | A resource is unavailable exactly when its calendar says so | M16 |
| B8 | Units inspected = units passed + units scrapped + units sent to rework; conservation holds on a reference model with scrap and rework | M17 |
| B9 | Every KPI matches hand-computed reference cases | M16 (KPIs per shift), M17, M18 |
| B10 | The engine's performance and model-size targets met or revised in an ADR with measurements | M20 |
| B11 | On the analytical cases, the 95 % interval of the difference between two designs contains the true difference in 93 to 97 % of 1,000 seeded experiments, for the KPIs and run lengths for which A2 holds (ADR-0027) | M15b |
| B12 | The share of replications in which a metric reaches a stated value states its accuracy; on a case whose true share is known, its 95 % interval contains the true share in at least 93 % of 1,000 seeded experiments (owner, 2026-12-06) | M15b |
| B13 | A Source with a stated order of variants releases them in exactly that order, repeating (owner, 2026-12-06) | M15c |

---

### M14 — Reading a run: `trace query`, `render`, listing and removing runs

Status: done (2026-12-06). M14a in PR #105: `trace query`, `render` and each
replication's value; M14b in PR #108: listing, showing and removing runs, and
running without traces. Reading a run: ADR-0033.

The part of the agent contract (ADR-0019) that needs no new modelling.
Progress lines and interruption, which the outline of v0.2 also listed,
came with M8 (ADR-0025).

- `taktsim trace query <run-id>` with a filter, a limit and a cursor: one
  page of events and the cursor of the next, never the whole trace. The
  filter is written in the expression language (ADR-0009, ADR-0015).
- `taktsim render <model>`: the flow as a diagram in text (Mermaid), so an
  agent can show a person the line it built, and the person can say
  whether it is theirs. It moves into v0.1 if the owner asks for it there
  ("Next steps").
- Listing the runs in the store and removing one. Removing is an explicit
  write; nothing is ever evicted on its own.
- The traces of an experiment (owner, 2026-12-06): removing the traces of
  its runs while their results stay, or running an experiment without
  keeping traces; the ADR picks one. Either way a result stays
  reproducible from model, seed and engine version.
- Reading an experiment gives the value of each replication for a metric,
  beside the mean and its interval (owner, 2026-12-06), so an agent need
  not open each run's result.

**Proves:** B2 and B3 for these commands. **Tests:** proptest: for any
limit, the pages of a query hold every matching event exactly once, in
trace order; a filter that does not type-check is rejected with its
position; the diagram of every reference model is a snapshot; after a run
is removed, the same `run` computes it again with the same bytes, and a
run whose trace is gone gives the same trace again; each replication's
value read from an experiment equals that run's own result; every
documented example is accepted and every malformed one rejected with the
documented exit code.
**Planned** in two pull requests under one ADR (ADR-0033): M14a,
`trace query`, each replication's value and `render`; M14b, listing and
removing runs, and traces at the scale of an experiment.
**Try it:** ask a run which parts waited longest, and look at the line as
a diagram.
**Depends on:** ADR-0019, ADR-0021, ADR-0024. **Needs an ADR:** what a
filter can name, the cursor, the listing's result document, the diagram;
how an experiment is read, with each replication's value; which of the two
for an experiment's traces, and what reuse (ADR-0024 §8) does with a
result whose trace is gone.

### M15 — `compare`: a run against measured data, and against another run

Status: M15a: done (PR #116, 2026-12-06); `compare` per ADR-0036. M15b: done
(PR #120, 2026-12-07); `what-if` and `--set` per ADR-0038.

Delivered in two pull requests, as M2 was.

**M15a, a run against measured data.**

- CSV read into the observation table (ADR-0017), which gets its first
  user here: the former M11. Malformed rows are rejected with row and
  column.
- A model states the calendar date and time its run starts at, so that
  measured timestamps and the simulation clock line up.
- A declared mapping from the names in the data to the model: which signal
  of which entity is which observable of which component. It is checked
  when it is loaded, never guessed.
- `taktsim compare <run> <observations>`: for each metric the simulated
  value with its interval, the measured value, the gap, and a verdict
  against a declared threshold; exit code 5 when a threshold is missed
  (ADR-0019). The metrics are the KPIs the engine has: throughput per
  interval, state shares, WIP and lead time. M16 to M18 add theirs.
- Never silent: every observation `compare` did not use (an unknown name,
  a time outside the run, another unit) is counted and listed with the
  reason.
- CSV export of results and traces only if `trace query` and the JSON
  result leave a need; decided here, with the reason.
- Not here: importers for particular systems. An agent brings a plant's
  export into the table's five columns with whatever data tool it has.

**Proves:** B2 and B3 for `compare`; B4, B5, B6. **Tests:** recorded CSV
fixtures; the 1,000 seeded cases of B5, their seeds fixed when the test is
written; a model with one wrong parameter is failed and the metric named;
a result without provenance is refused (spec §7, layer 3); every
documented example is accepted and every malformed one rejected.
**Try it:** a CSV of a "measured" week of the Try it line: compare, read
which number is off, change the model, compare again.
**Depends on:** M14; ADR-0017, ADR-0024. **Needs an ADR,** with one-way
doors: the mapping, the start date in the model, the comparison's result
document, and the rule behind "agrees" and "differs".

**M15b, a run against another run: the what-if.** Moved here from v0.5
(owner, 2026-12-05). A model is built to answer a question, and the first
one after "does it match?" is "what if we change this?".

- A second run in `compare`, in place of measured data, or a command of
  its own (the ADR decides, and amends the `compare` row of spec §5 either
  way): for each metric the difference with its interval, and a verdict:
  higher, lower, or no significant difference.
- Paired by seed. Two runs with the same seeds share their random numbers
  for everything that did not change (ADR-0013; streams are keyed by a
  component's name, so a renamed component counts as changed), so the
  difference is sharper than two separate error bars. With other seeds the
  result says that it could not pair them.
- One comparison at a time, and the result says so. Many designs at once,
  with the correction that needs, stay with `experiment` in v0.5.
- One change without a second model file (owner, 2026-12-06): `run
  --horizon` already gives "a new version of the model, with its own
  hash". The ADR decides how a what-if states its one change.
- A target (owner, 2026-12-06): the share of replications in which a
  metric reaches a stated value, with its own accuracy statement. "Do we
  reach the target in a shift?" asks for a share of shifts, not a mean.

**Proves:** B11, B12, and B2 and B3 for the command. **Tests:** the 1,000
seeded cases of B12 on a case whose true share is known, their seeds fixed
when the test is written. The 1,000 seeded cases of B11 on M10's
analytical models, where the true difference is known, their seeds fixed
when the test is written. The pairs differ in
arrival rate for throughput and in service rate for utilization: two
designs behind the same Source have the same throughput, which would test
nothing. The long-run half, every KPI, runs nightly as A2's does
(ADR-0027). Also: a model against itself gives "no significant
difference"; on a reference model the paired interval is narrower than
the unpaired one; every documented example is accepted and every
malformed one rejected.
**Try it:** make the buffer bigger and ask whether it helped, or whether
it is noise.
**Depends on:** M15a (the result document); ADR-0013, ADR-0014, ADR-0025,
ADR-0026 (two runs can cut different warm-ups), ADR-0027. **Needs an
ADR:** the pairing rule, the verdict, and several metrics judged at once.
B11 fixes each difference's interval at 95 %, so a correction for several
metrics goes into the verdict, or the ADR rewords B11. How a what-if
states its one change: a second model file, or an override that yields a
new version with its own hash (an override amends spec §5's contract that
only `calibrate` and `optimize` make new model versions). The target's
form and the interval of its share. Where ADR-0013, ADR-0014 or ADR-0025
say v0.5 for comparing two designs, read M15b; the ADR writes the
amendments.

### M15c — A planned order of variants

Status: done (PR #104, 2026-12-06). A planned order of variants: ADR-0034. The
comparison in its Try it step, more than noise or not, comes with M15b.

Added to v0.2 (owner, 2026-12-06). A Source draws its variants at random
from their shares, so a line that runs in a planned order, such as "3
large in every 10, evenly spaced", cannot be written. With changeovers
(`setup`), the order decides how many there are, so such a line is hard
to match to measured data without it.

- A Source releases its variants in a stated order that repeats, in place
  of drawing them from shares.
- Not order lists (order id, quantity, release and due dates, on-time
  delivery): they stay under "Moved out of v0.2". (Placed in v0.3 Lines
  since: owner, 2026-12-20; ADR-0050.)

A milestone of its own, numbered after M15 so that the later milestones
keep their numbers. It comes before the reality check and is built from
the start of v0.2 (track B) because it needs neither shifts nor inspection
and is small, and the first real line the reality check models may run in
a planned order. It also gives M18 a
line whose number of setups can be counted by hand.

**Proves:** B13, and B2 for the Source's new key. **Tests:** proptest on
generated orders: a Source releases exactly the stated order, again and
again; a model without an order keeps its golden trace byte for byte; the
changeovers of a machine behind a stated order equal the hand count; every
malformed order is rejected with its path.
**Try it:** the Try it line with its variants in a planned order, against
the same shares drawn at random: how many changeovers, and is the
difference more than noise (M15b).
**Depends on:** M15b, for the Try it step only; ADR-0022, ADR-0023
(`minimum_setup` can take units out of the released order). **Needs an
ADR:** the key and its form; how it goes with `batch`, `priority_mix` and
`variants`; where the order starts in each replication.

### Reality check after M15a to M15c

Status: done (PR #126, 2026-12-07): [`docs/reality-check-v0.2.md`](reality-check-v0.2.md).

Up to here `compare` has only seen data that taktsim made itself. Nobody
outside the project uses taktsim yet (owner, 2026-12-05), so the first
real line comes from public data. Once M15a to M15c are merged, an agent
takes measured data of a real factory that is public and whose licence
allows the use, builds a model of that line and runs `compare`. Its report
says how far the model was from the data and what the model could not say
(shifts, scrap, order lists, assembly). The model goes into `benchmarks/`,
and the data too if its licence allows publishing it under CC-BY-4.0;
otherwise the report links to it.

M16 and M17 are built alongside (owner, 2026-12-06), so the report no
longer chooses between them: it says what is still missing before M18 and
the tutorial. What M16 to M18 can take in is the engineering team's to
add; a part of "Moved out of v0.2" ahead of them is a change of scope, so
the owner decides it, and the tracks go on meanwhile. If no public data
fits, the report says why.

A search on 2026-12-06 found no open data of a whole real line with events
per station. The two candidates, whose licences are checked again before
use: the extrusion and cutting station of a heavy-clay brick line
(University of Cyprus, [Zenodo](https://zenodo.org/records/24553268),
CC BY 4.0: one shift a day, every stop with its reason, good and total
pieces, product codes), and the event log of a model factory built from
construction-kit parts (University of Trier,
[figshare](https://doi.org/10.6084/m9.figshare.20130794), CC BY 4.0: the
start and end of each step along a flow of several stations).

### M16 — Shift calendars

Status: done (2026-12-07). Part 1 in PR #121: shift calendars, the state
`off`, KPIs per shift; part 2 in PR #123: `compare` with shift calendars
(ADR-0037). ADR-0042 and its code (PR #128, 2026-12-08), after the reality
check: `compare` over shifts judges both spreads, a value the model holds
constant is judged on the plant's spread, and the warnings
`compare.measured_varies_more` and `compare.unequal_totals`. ADR-0043 and
its code (PR #146, 2026-12-08, issue #142): the degrees of freedom over
shifts are never fewer than the columns less one, so a correct model's
interval no longer explodes, and a width test guards it.

Planned stops at varying times (owner, 2026-12-07, after the reality
check): a minimal form comes into v0.2, as part of the shift calendar; full
maintenance stays in v0.6. ADR-0041 accepted (PR #127); its code in PR #131
(2026-12-07).

- `ShiftCalendar`: shift pattern, breaks and holidays; `shifts:` applies a
  calendar to resources (spec §4).
- What happens to a cycle, a setup or a repair that is under way when a
  shift ends, and which clocks stand still while a resource is off, is
  declared in the model, not assumed.
- State shares and the other KPIs tell planned time off from idle time.
- `compare` lines measured days up with the calendar.
- A run over several shifts reports its KPIs per shift (owner,
  2026-12-06), so the state one shift leaves to the next needs no trick: a
  line left as it is overnight starts the next shift where it stopped. A
  start from a stated fill is not in v0.2 ("Later tiers").

**Proves:** B7, part of B9 (KPIs per shift), and B2 for `shifts:`.
**Tests:** proptest on generated calendars: a resource does no work
outside its calendar and loses none inside it; a model without `shifts:`
keeps its golden trace byte for byte; a reference model with two shifts
and breaks, with a golden trace; hand-computed state shares over a week,
and KPIs per shift; every malformed calendar is rejected with its path.
**Try it:** the Try it line over a week of two shifts.
**Depends on:** M15a's ADR (the start date in the model). **Needs an ADR:** the calendar's
form; the rules for work under way at a shift's end; local time and
daylight saving; how a run over several shifts reports its KPIs per
shift. Time zones by name were to come in v0.2 with OPC UA and
MQTT (ADR-0017, answer 3), which moved out: this ADR decides whether a
calendar or a CSV without offsets needs them now. A time-zone database
would be a new dependency.

### M17 — Inspection: scrap and rework

Status: done (PR #106, 2026-12-06). Inspection, scrap and rework: ADR-0035.

- `Inspection`: inspection time, scrap rate, rework rate and rework
  destination (spec §4). It sets the quality state that edge conditions
  read (ADR-0023 left it to v0.2).
- Scrapped units leave the line as scrap, and the conservation check
  counts them as such.
- Scrap and rework rates per inspection. Rates per material come with
  materials and lineage ("Later tiers").

**Proves:** B8, part of B9, and B2 for Inspection. **Tests:** proptest:
units inspected = units passed + units scrapped + units sent to rework,
and conservation with scrap; scrap and rework shares converge to the
declared rates; the Inspection example of concept page 12 loads and runs,
once the page writes its shares with their unit (`2%`, ADR-0020); a
reference model with scrap and rework, with a golden trace; every
malformed Inspection is rejected with its path.
**Try it:** concept page 12's line, with its scrap.
**Depends on:** ADR-0022, ADR-0023. **Needs an ADR:** the component, its
trace messages, and what limits a unit's rework passes. Among its cases
(owner, 2026-12-06): a retest that depends on the unit's history, such as
"a repaired part always passes". Edge conditions read only `variant` and
`priority` (ADR-0023 §2).

### M18 — OEE and setup share

Status: done (PRs #125 and #141; ADR-0039 accepted, PR #114, 2026-12-06). Part 1
(PR #125): OEE, setup share and setups in every result, the ideal-time keys, tag 28, the
what-if's default rows (ADR-0038 §6) and Try it step 17. Part 2 (PR #141): `compare`'s
kind `reported` and key `factor` (ADR-0039 §10), per period or over shifts, and the
`assumes` lines an OEE figure must share, with ADR-0041 §9's line on planned stops,
and Try it step 18. Since the Try it was rewritten (PR #171), both are its step 7.

- OEE per machine as availability × performance × quality (ISO 22400),
  with planned time from the shift calendar and quality from inspection.
  The three factors are reported beside their product.
- Setup share: the share of available time spent in setup, and the number
  of setups per resource and per change of variant.
- Both are metrics for `compare`. OEE is a number a plant already
  reports, so it is the first one to check a model against.

**Proves:** B9. **Tests:** each KPI against hand-computed traces; OEE
equals the product of its factors; every value carries its accuracy
(ADR-0024 §4).
**Try it:** the OEE of the Try it line, and which factor costs most.
**Depends on:** M16, M17. **Needs an ADR:** which time counts as planned,
available and productive, and which machine a scrapped unit counts
against.

### M19 — The agent tutorial

Status: done (ADR-0044, PR #149, 2026-12-08). The tutorial is
[`docs/tutorial.md`](tutorial.md), run from `describe` on every pull
request by `the_tutorial_uses_only_describe`; the CLI reference is
[`docs/cli-reference.md`](cli-reference.md), kept fresh by a test; the
nightly run's task is `benchmarks/tutorial/task.md`, waiting for the
owner's key and budget. Try it step 19, step 8 since the Try it was rewritten
(PR #171).

- The tutorial: from a description of a line and a CSV of measurements to
  a model that `compare` passes, through `describe`, `schema`, `validate`,
  `render`, `run`, `trace query` and `compare`.
- It fits the model on one part of the data and compares it on another,
  so the check is not made on the numbers the model was built from.
- It ends with a what-if: one change to the model, and whether it made a
  difference or only noise (M15b). It says that comparing many designs at
  once waits for `experiment` in v0.5.
- A scripted walk-through on every pull request, which uses only the
  commands, flags and schemas it reads from `describe` (ADR-0019, answer
  6).
- The same tutorial with a real language model, nightly (ADR-0019, answer
  6), needs a key and a budget, so it starts when the owner sets them.
  Until then the owner's try-it session is that run: a new agent session,
  the `taktsim` command and a CSV, nothing else.
- The CLI reference in the docs, generated from `describe` (spec §9).

**Proves:** B1. **Tests:** the walk-through, which fails when a command or
flag it needs is missing from `describe`.
**Try it:** give an agent the command and a CSV, and watch.
**Depends on:** M14 to M18.

### M19a — Output for people (owner's decision, 2026-12-11)

Status: done. ADR-0049 is accepted, and `compare`'s view is done (PR #174,
2026-12-11); `run`'s view is done, with `run --details`, its progress lines as
text only with it, and "Lowest factor" gone (PR #175, 2026-12-12); `what-if`'s
view is done, with `what-if --details`, and no references left in what the CLI
prints or describes (PR #176, 2026-12-12). ADR-0049's plan is finished. The
owner did the Try it and said to continue with the release (2026-12-20).

The owner, who is not a production modeller, tried the CLI and found its text
output "not ready for humans yet": every caveat twice, units nobody uses,
internal names, and a verdict word, "agrees", that reads as its opposite. v0.2
is not published until the owner can do the Try it themselves (option B), so
this milestone comes before M20.

- Rules for every command's text view (ADR-0049): the answer first, one
  vocabulary in plain words, the units people use with the digits that matter,
  nothing said twice, the technical lines with `--details`, no references to
  decision records, issues or versions. `--format json` is unchanged.
- The verdict words for people: "matches", "doesn't match", "can't tell yet",
  "couldn't check", each mapped exactly to the comparison document's words.
- The text views move into `taktsim_run::text`, so the CLI and the Python
  bindings print the same text: `compare`'s with the ADR, then `run`'s and
  `what-if`'s in their pull requests.
- Out of scope: what limits a line (a bottleneck analysis), which needs its own
  method and accuracy statement; `run`'s misleading "Lowest factor" line goes.

**Proves:** the owner's verdict on the Try it, steps 2 to 7.
**Tests:** the Try it walks and their snapshots; the tutorial's walk-through,
which reads the JSON.
**Try it:** [Try it](try-it.md), steps 2 to 7.
**Depends on:** M19.

### M20 — v0.2 release

Status: done; released as 0.2.0 on 2026-12-20 (below). Both engine targets
met on the CI proxy runner (ADR-0040, PR #118,
2026-12-06); the release rehearsal fails on a miss (PR #117). The acceptance
checklist is written (PR #144, 2026-12-08):
[`docs/v0.2-acceptance.md`](v0.2-acceptance.md). B1 is met by M19 (PR
#149); B5's rule over shifts is fixed by ADR-0043 (PR #146). Prebuilt
downloads of the program for the four tier-1 targets, checked on each
target and attached to the draft release, unsigned for now (owner,
2026-12-08; ADR-0048, PR #168). M19a, output for people, came before
publishing (owner, 2026-12-11) and is done; the owner did the Try it and
said to continue (2026-12-20). The release pull request is merged (PR
#170: every crate at 0.2.0).

Released as 0.2.0 on 2026-12-20 ([`docs/releasing.md`](releasing.md), "How
0.2.0 went"): the tag `v0.2.0` on PR #170's last commit, `b093d17`; the nine
crates at 0.2.0 on crates.io, `taktsim-adapters` for the first time (the
placeholder `taktsim` stays at 0.0.0); and the GitHub release with the four
downloads, `SHA256SUMS` and the benchmark report. The token is revoked, and
`taktsim-adapters` has its trusted publisher, as every other crate does.

- The engine's two targets that ADR-0007 makes required at v0.2, events
  per second and 1,000 components with 10 million events within 2 GB
  (spec §9), met, or revised in an ADR, with measurements from the CI
  proxy runner. The physical reference machine comes with the viewer
  (ADR-0010, amendment of 2026-12-05).
- Acceptance checklist: each of B1 to B13 linked to its test or report
  ([`docs/v0.2-acceptance.md`](v0.2-acceptance.md)).
- Prebuilt downloads of the `taktsim` program for the four tier-1
  targets, with `SHA256SUMS`, each proved on its target to give the golden
  traces' hashes, on the draft release (owner, 2026-12-08; ADR-0048);
  not signed for now, with the first-run steps in
  [`docs/install.md`](install.md).
- Publishing, as for v0.1, is the owner's call.

**Proves:** B10; tier acceptance.

---

## v0.3 Lines

Scope (owner, 2026-12-20; ADR-0050): **which kinds of line a model can
describe.** Seven kinds of line were checked against taktsim
([`docs/coverage-2026-12.md`](coverage-2026-12.md)): each has a first model
today, except a true job shop, but each needs a trick the modeller must
know. v0.3 retires the tricks that most lines share: a repair bench beside
the line, parts joined by a parts list and split again, orders with due
dates, and stations that act together. Its acceptance criteria are spec
§11's row "v0.3 Lines"; `calibrate` comes after it (v0.4), so each item is
checked with `compare`, hand-computed reference cases and public data.

Status: planned. The cut below was proposed on 2026-12-20 and decided by
the owner on 2026-12-21 (PR #187): the order, the agent interface as M21,
what a value with almost no data reads as, 0.2.1, and the nightly checks,
each as recorded below. Each milestone's ADR is
written when the milestone starts (ADR-0051 is PR #186's, so they begin at
0052). The milestones continue v0.2's numbers, one at a time, each ending
with a step on the Try it page. M21 starts after 0.2.1, PR #186 and the
gate pull request for the nightly checks ("Next steps").

| Milestone | What a user can do after it | Size | Lines it helps |
| --- | --- | --- | --- |
| M21 | an agent asks for the part of a result it needs, and reads its next step from fields | large, three PRs | every line, through the agent |
| M22 | a repair bench beside the line; inspection that depends on the variant | medium | electronics, machining, car assembly, batch process, low-rate assembly; heavy clay |
| M23 | parts joined by a parts list; one unit split into many; pieces grouped into loads and back | large, two PRs | all seven but machining |
| M24 | this week's orders, with which are late and the share on time | medium | all seven |
| M25 | a paced line; a changeover the line makes together | large, two PRs | car assembly, low-rate assembly; electronics, bottling |
| M26 | the v0.3 release | small | |

**The order** (owner, 2026-12-21). ADR-0050 agreed on: rework beside the
line, Assembly and Split, stations that act together, order lists. Its
first two are kept, and **order lists come before stations that act
together**: order lists help all seven kinds of line and need M23's
products, while stations that act together help four and are the least
settled design of the version (new to the spec, with every state a station
has to reconcile), so last they cannot hold up the rest. This departs from
ADR-0050's text; ADR-0050 gets a dated amendment note with M21's first
ADR. Before them comes **M21**, the agent interface, part of v0.3 (owner,
2026-12-21): M23 to M25 add results per material, per order and per group,
which should come in the narrowed form from the start.

### Before v0.3 (owner, 2026-12-21)

**0.2.1, fixes only** (owner, 2026-12-21). A patch only fixes (ADR-0031 §7), and additions to a
format keep its version (ADR-0047), so everything the pass over the agent
interface (issue #181) found that needs an addition waits for M21. The six
it called wrong, and what 0.2.1 does with each:

- 25, an experiment id that `run` prints for a single seed is refused by
  `store show`, `compare` and `what-if`: the commands take it, as ADR-0024
  §8 says every printed id must be taken. A plain fix.
- 30, "12 replications ran at once" for 10: the message counts what ran.
  A plain fix.
- 35, errors for a wrong data kind that contradict each other, and 36, error
  examples that are not valid and errors that follow from another: the
  messages. Plain fixes.
- 37, `describe` gives `schema <type>` an empty `allowed` list: the list,
  regenerated into `schemas/cli/describe.json`. A plain fix.
- 14, seed advice for a model with `experiment.precision`, which `run` then
  refuses: the advice becomes one `run` accepts, a fix. That the count moves
  when followed is how the statistics were decided (ADR-0036); it goes to
  M21b.

Also in 0.2.1: the dependency updates since 0.2.0 (serde off a yanked
version, the patch group). Not in it: PR #186, an addition that also breaks
a Rust struct literal (ADR-0051); it merges right after 0.2.1's release
pull request and ships in 0.3.0. Publishing
(`publish.yml`, its job `verify`, which `ci/release-guard.sh` requires)
takes only a tag whose commit is on `main`, and the tag goes on the commit
of 0.2.1's release pull request. So the program on `main` takes only fixes
until that pull request has merged, not until the tag is pushed; documents
and gates are not held back. Size: small.
Status: the six fixes are done (PRs #188, #189 and #192), and the release
pull request is merged (PR #190, every crate at 0.2.1); the owner's tag and
publishing remain.

**The nightly checks the rules promise** (owner, 2026-12-21). CLAUDE.md and spec §10 say the
nightly runs fuzzing, the full calibration benchmark and `cargo audit`. On
`main` the nightly (`.github/workflows/nightly.yml`) runs A2 and B11 on long
runs and the mutation run on core; there is no fuzz target, no `cargo
audit`, and `cargo deny` runs only in `ci.yml`, on pull requests and on
pushes to `main` that change Rust (`ci/changes.sh`): nothing runs it on a
schedule. A rule the repository does not keep is either kept or
corrected. One pull request on the gates, after 0.2.1 and before M22, which
the owner approves (workflows, CLAUDE.md and the spec's rules are locked or
the owner's). Done: PR #194, with a third fuzz target, the expression parser
(ADR-0015 §7):

- **Fuzzing: kept.** Two `cargo-fuzz` targets, on the pinned nightly
  toolchain: any bytes as a model file are rejected with a path or load,
  never crash the loader; a loaded model runs under an event limit and
  either ends or aborts with an invariant report (spec §7). Advisory, like
  the long-run jobs: a failure opens an issue. `libfuzzer-sys` comes in with
  a `fuzz/` crate that is never published. Before M22, so the loader target
  meets every new model section as it is added.
- **`cargo audit`: corrected to `cargo deny` on a schedule.** `cargo deny`,
  already a required gate, reads the same RustSec advisory database, and
  also checks yanked crates and licences; run nightly, it also catches an
  advisory published while no Rust changed. The same pull request corrects
  the wording of CLAUDE.md and spec §10 to say so.
- **The full calibration benchmark: with `calibrate`, in v0.4.** The rules
  gain "from v0.4" in the same pull request, as CI's steps for crates that do not exist yet are added
  with the crate.

**CI time.** A run lasts as long as its slowest job. On one recent pull
request (PR #186) the statistics job took 16 min and the Windows tests 12
min, the next 9; one run is not a measurement. Next: each job's
duration over the last fifty runs of `ci.yml`, from GitHub's records, in an
issue. A change that keeps every check (splitting the statistics job,
caching) is then an engineering decision; one that takes a required check
off pull requests loosens a gate and is the owner's. Not a milestone.

### v0.3 acceptance criteria → where they are proven

From spec §11's row "v0.3 Lines" (ADR-0050, Decision 4).

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| C1 | On a reference model with a repair station that only reworked units visit, units inspected = units passed + units scrapped + units sent to rework, and conservation holds | M22 |
| C2 | Over generated models that load, no rework loop comes to a standstill | M22 |
| C3 | An Inspection with times and rates per variant applies to each unit exactly those of its variant | M22 |
| C4 | An Assembly starts exactly when every input of its parts list is present in the required quantity, consumes exactly those quantities and emits one product unit per cycle | M23a |
| C5 | A Split's outputs per consumed input match the declared or sampled yield | M23b |
| C6 | Per-material conservation holds on a reference model with a three-level parts list, scrap and rework, and on one that groups pieces into loads and back | M23a (parts list), M23b (loads) |
| C7 | Exactly the units of an order list are released, none before its order's release date, and every unit belongs to an order | M24 |
| C8 | Completion time, lateness and status per order, the share of orders completed by their due date, and mean and maximum lateness match hand-computed reference cases | M24 |
| C9 | On a paced line every unit of the group advances at the same instant, a unit leaves its station exactly when the line advances, and the line does not advance while one of its stations is `down` or `stopped`, nor while its exit is blocked or its stations are off on a calendar | M25a |
| C10 | A group of stations that changes over together makes one changeover per change of variant, and none of its stations works a unit of the new variant before that changeover has ended | M25b |
| C11 | Every KPI matches hand-computed reference cases, among them a paced line with one station down a stated share of the time and a line that changes over together | M22 to M25, each for its KPIs |
| C12 | Every new key rejects its malformed examples with a path-level error | M21 to M25, each for its keys and options |

The spec has no criterion for the agent interface, which the owner placed
in v0.3 on 2026-12-21. M21's ADR writes them, and spec §11's row gains them
as C13 and on.

---

### M21 — An agent reads less and guesses less

Status: planned. Part of v0.3, as its first milestone (owner, 2026-12-21).

**After it:** an agent can ask for the part of a result it needs, and
`describe` about one command, instead of reading documents of up to 1.4 MB;
and it reads its next step (how many more runs, which dates of data, which
row of its checks) from fields, not out of sentences.

The rest of issue #181 after 0.2.1: its 39 findings less the six that
0.2.1 fixes leave 33, in six themes, with the half of 14 that is by
decision; each of
which can be met by an addition or a better message; four could instead be
met by a breaking change, which a minor version allows (ADR-0031 §7). Three
pull requests:

- **M21a, output an agent can read** (themes 1 and 6; findings 1 to 5, 33,
  34, and 38 and 39, the details of a trace and of a run): `describe` for
  one command; a short form of a result, or a choice of
  its fields (`run`: ids and seeds, `complete`, each value with its
  interval, unit and period; `compare`: verdicts and the next step;
  `what-if`: each difference with its interval); exit codes in `--help`;
  under `--format json`, stderr holds only what the document does not;
  in `trace query`, its limit stated and its help sentence whole; in a run's
  details, no threshold of 0 where there are no data.
- **M21b, advice as fields, and what a verdict rests on** (themes 2 and 3;
  findings 6 to 21, of 14 the half by decision; PR #186, ADR-0051): the seeds needed, the gap's ends, a
  warning's row and the dates of data wanted as fields; and what a value
  reads as when almost nothing stands behind it, such as two readings in a
  week that read "doesn't match" today. Such a value reads "can't tell yet",
  in the JSON as in the text (owner, 2026-12-21, which amends the owner's
  answer to ADR-0036's question 1 for such values); how, and whether the
  comparison format's version changes, is M21b's ADR to decide.
- **M21c, what `validate` accepts, and the store** (themes 4 and 5;
  findings 22 to 32 but 25 and 30, which 0.2.1 fixes): a warning for what a model cannot mean, such as a
  shift calendar that no `shifts` entry names (one agent's week made 13,504
  parts instead of about 3,070); `render` showing calendars, times per
  variant and rework; every printed id usable, every store output naming
  its store, removal by selection.

**Lines:** none directly. Every model is cheaper for an agent to build and
check, and the results that M23 to M25 add come in the narrowed form.
**Proves:** C12 for its options; the rest by criteria its ADR writes.
Candidates, for that ADR: advice the program gives is accepted when
followed; every id a command prints is accepted by `store show`;
`describe <command>` is exactly that command's part of `describe`; a
narrowed result holds exactly the chosen fields of the full one.
**Tests:** unit; proptest: over generated comparisons, following the
advised seed list or option is never refused, and a narrowed document
equals the full one restricted to its fields; CLI snapshots; schema
contract: every documented example accepted, every malformed one rejected
with its path and exit code; `describe` fresh; the tutorial's walk-through
(`the_tutorial_uses_only_describe`) uses the short forms. Then the six
tasks of #181's pass again with the new program, as a report, not a gate.
**Touches:** `crates/taktsim-cli/src/describe.rs`, `args.rs`, `main.rs`;
`crates/taktsim-run/src/compare.rs`, `what_if.rs`, `result.rs`, `admin.rs`,
`text/`; the load-time checks in `crates/taktsim-components/src/shifts.rs`
and `flow.rs`. No engine or model format change.
**Depends on:** 0.2.1, PR #186 and the gate pull request ("Next steps").
**Needs an ADR** (one per pull request), with one-way doors: the new
options and their names; the short form, and whether it is a document with
a format name of its own; new fields and warning names in
`taktsim-result/1` and `taktsim-comparison/1` (additions keep their
versions, ADR-0047); the stderr rule; and, if a verdict changes meaning or
a new one is added, `taktsim-comparison/2`.
**Size:** large: 33 findings over every command, though each is small and
none touches the engine or the model format.
**Try it:** `taktsim describe compare`, a page and not 162 KB; then Try it
step 3's twenty runs with the short form: the experiment id and each value
with its interval, on one screen.

### M22 — Rework beside the line, and inspection per variant

Status: planned.

**After it:** a test with a repair bench beside it (`test → repair →
test`, where only units sent to rework go to the bench) is a model taktsim
accepts; and an Inspection can take longer, or scrap more, for one variant
than for another.

- **The loop rule** (ADR-0023 §8, read by ADR-0035 §4) accepts a loop whose
  way back passes a station that only returns visit. Today it is refused:
  the return target is the repair bench, while new units enter the loop at
  the test (rule 4; `check_loops`, `crates/taktsim-components/src/flow.rs`).
  ADR-0023 §8 keeps loops from locking up because a return never waits: it
  has a lane at its target (`FlowMessage::Return`). With a bench beside the
  line, test and bench hold units for each other from two sides, so the ADR
  gives its own argument that no such loop comes to a standstill, says
  whether the test needs a lane for repaired units too, and bounds the
  places of the loop, as ADR-0023 §8's count C does.
- **Inspection time, scrap and rework rates per variant,** as a Machine has
  `cycle_time_by_variant` (`crates/taktsim-components/src/machine.rs`,
  `inspection.rs`).

**Lines:** the five that had a model refused for a repair bench:
electronics, machining, car assembly, batch process, low-rate assembly. It
retires the trick of a one-second station in front of the test. Per
variant: electronics and heavy clay.
**Proves:** C1, C2, C3; C11 and C12 for its KPIs and keys.
**Tests:** unit tests per new transition; proptest on generated loops with
a bench: no standstill within a bound of events, the inspection identity
and conservation at every event, scrap and rework shares per variant
converge to their declared rates. Analytical reference: Jackson's theorem
for an open network with feedback, test and bench as exponential single
servers with large buffers, a unit sent to the bench with a stated
probability and back to the test: each station is an M/M/1 at its own
visit rate, so throughput and WIP have closed forms (rstest over load
levels, as M10). A priority for returns changes no count there, since every
unit at a station has the same exponential time. Golden trace of a
reference model with a bench, on every tier-1 target; every existing
reference model keeps its golden trace byte for byte. Schema contract: the
loops that stay refused keep a path and a fix; the per-variant keys reject
their malformed examples with a path.
**Depends on:** ADR-0023, ADR-0035; nothing earlier in v0.3 in its code. It
follows M21, one milestone at a time.
**Needs an ADR,** amending ADR-0023 §8 and ADR-0035 §4, reviewed thoroughly
because it decides which models load: the rule and its argument; the keys
per variant; the names of errors for loops still refused; any new trace
message. A model that 0.3.0 loads must load later too, so the rule can be
widened afterwards but not narrowed.
**Size:** medium: the work is one load-time rule and its argument; the run
already has the return lane and the Inspection, and rates per variant
follow the Machine's pattern.
**Try it:** a test with a repair bench beside it: `taktsim validate
repair.yaml` accepts what 0.2.0 refused, and `taktsim run repair.yaml
--seed 1..20` says how busy the bench is and how many units went through
it.

### M23 — Assembly and Split: parts lists, and pieces grouped into loads

Status: planned.

**After it:** a station joins parts by a parts list (a frame and six bolts
make one frame assembly), and one makes one unit into many (a panel into
boards, a kiln car into bricks). A model counts boards, not panels; bricks,
not kiln cars.

Two pull requests: **M23a**, materials, products and Assembly; **M23b**,
Split, and pieces grouped into loads and back.

- **Materials and products** (spec §4, "Materials and bills of
  materials"): new top-level sections `materials` (counted in `parts` only;
  `kg`, `l` and `m` are not placed) and `products`, each product with its
  parts list. Deeper lists by chaining assemblies. The loader's document
  has fixed sections today (`crates/taktsim-model/src/document.rs`).
- **What a unit carries.** Today a variant, a priority, a due date and a
  quality state (`ItemAttrs`, `crates/taktsim-components/src/message.rs`);
  now also its material or product. How variants and products relate (a
  parts list "per product variant", spec §4) is the ADR's.
- **`Assembly`**: waits until every input of its parts list is there in its
  quantity, consumes them and emits one product unit per cycle, with a
  cycle time, failures, shifts and changeovers as a Machine has. Its inputs
  come along flow edges from several components; how it answers an offer of
  a material it already has enough of is a question for the protocol
  (`crates/taktsim-components/src/port.rs`).
- **`Split`**: one unit in, a declared or sampled number out, of declared
  materials.
- **Conservation per material.** The engine already counts consumed items
  (`Disposal::Consumed`) and creates new ones (`Context::create_item`,
  `crates/taktsim-core/src/engine.rs`), but it counts items, not materials.
  Principle 7 points to the per-material count being an invariant of the
  components package over the items it moved; spec §4 says "the engine
  checks conservation … per material type". The ADR decides; an engine
  change would be a question for the owner.
- **KPIs:** throughput per product and per material, units consumed per
  material, WIP per material (`crates/taktsim-stats/src/kpi.rs`,
  `crates/taktsim-run/src/metrics.rs`); a product's throughput as a metric
  for `compare`; `render` showing an Assembly's inputs.

**Lines:** Assembly for bottling, car assembly, batch process, heavy clay,
low-rate assembly and lot production; Split for electronics, bottling,
batch process, heavy clay and lot production. It retires "units are panels,
not boards" (electronics) and "one part is one rack or kiln car" (heavy
clay). "One part is one batch" (batch process) and "one part is one lot"
(lot production) are retired only in part: BatchProcess is not placed, and
a lot whose pieces are worked and scrapped one by one stays a known gap.
**Proves:** C4, C5, C6; C11 and C12 for its KPIs and keys.
**Tests:** unit tests per state; proptest on generated parts lists: an
Assembly never starts short of an input, consumes exactly its quantities
and emits one unit per cycle; per-material conservation at every event;
Split's outputs per input equal a declared yield, and a sampled yield's
mean converges to its declared mean. Analytical reference: none in closed
form, since an assembly station fed by random arrivals without input
control has input queues that grow without bound; so hand-computed cases
with fixed times instead (throughput = the lowest supply rate divided by
its quantity, capped by the cycle time), a three-level parts list with
scrap and rework, and pieces grouped into loads of a stated size and back.
Golden traces of each reference model; every existing model keeps its
golden trace byte for byte (as with the quality state, written under a
trace tag of its own, `ARRIVE_QUALITY`, so that a model without it reads as
before). Schema contract: every malformed `materials`, `products`,
Assembly and Split rejected with its path; spec §4's example loads without
its `sealant` line, whose unit `l` is not placed.
**Depends on:** ADR-0022, ADR-0023, ADR-0035 (scrap of an assembled unit),
ADR-0039 (OEE of an Assembly); M21a, for the form of the new results.
**Needs an ADR** (one, or one per pull request), reviewed thoroughly, with
one-way doors: the sections `materials` and `products`; the component types
`Assembly` and `Split` and their keys; a unit's material in the trace (new
message tags after 32, `crates/taktsim-components/src/message.rs`); result
fields per product and per material; error names; where conservation per
material is checked; what a variant is once products exist; the form of a
sampled yield.
**Size:** large: the first new top-level sections since `shifts`, two
component types, a change to what every unit carries, a protocol for
several inputs, and new KPIs.
**Try it:** a line where a frame and six bolts make a frame assembly:
`taktsim run frames.yaml --seed 1..20` gives assemblies per hour and the
bolts used; then a line that cuts panels into boards, counted in boards.

### M24 — Order lists, lateness and on-time delivery

Status: planned. Fourth in ADR-0050's order, third here (owner,
2026-12-21; see "The order" above).

**After it:** a model takes this week's orders (order id, product,
quantity, release date, due date) and says which orders finish late, by how
much, and the share on time, each with its accuracy.

- **An `orders` section** (spec §4, "Orders and demand"): each order's id,
  product, quantity, release and due dates, and priority, checked against
  the model's products. Dates are calendar dates, read against the date the
  run starts at (ADR-0036).
- **Where an order list is written:** in the model, or in a file the model
  names, covered by its hash as an `include:` is (ADR-0020). The spec says
  CSV first; the loader reads no CSV today and does not depend on
  `taktsim-adapters`. The ADR decides the form and the dependency.
- **Release:** exactly an order list's units, none before their release
  date, each carrying its order (a key of Source, or a component of its
  own). A unit's due date and earliest-due-date dispatching exist already
  (`ItemAttrs::due`; `crates/taktsim-components/src/dispatch.rs`); a
  Source's `due_in` (M6) stays for a model without an order list.
- **Results:** per order its completion time, lateness and status (on time,
  late, or open at the horizon); the share of orders on time, and mean and
  maximum lateness, each with its interval over replications (ADR-0025);
  lead time per order (spec §4's KPI table). A result per order can be long,
  so it comes in M21's narrowed form. Whether on-time delivery is a metric
  for `compare` and `what-if` is the ADR's.

**Lines:** all seven; it distorts most for machining, electronics and
low-rate assembly, and answers their "which orders are late" and "whether
this week's orders are on time". It retires a Source's `due_in` as a stand-in
for real due dates.
**Proves:** C7, C8; C11 and C12 for its KPIs and keys.
**Tests:** unit; proptest on generated order lists: exactly the list's
units are released, none early, every unit has its order, and every order
ends on time, late or open. Analytical reference: in an M/M/1 queue served
first come, first served, the time in the system is exponential with rate
μ − λ, so the share of one-unit orders done within a due allowance d is
1 − e^(−(μ−λ)d); an order list with Poisson release dates checks the share
and its interval (rstest over load levels). Hand-computed lateness with
fixed times; a golden trace of a reference model with an order list;
schema contract, with a malformed order list rejected at its path (row and
column, if from a file).
**Depends on:** M23 (an order's product), M21 (the narrowed results);
ADR-0020, ADR-0036.
**Needs an ADR,** with one-way doors: the `orders` section and the form of
its file; how a Source takes orders; a unit's order in the trace (new
tags); result fields per order and the on-time KPIs with their accuracy;
error names; what an order still open at the horizon counts as.
**Size:** medium: one model section, a way to release, and results per
order; the statistics over replications exist.
**Try it:** the Try it line with a week of orders: `taktsim run line.yaml
--seed 1..20` names the late orders and gives the share on time with its
interval; then `what-if`: does a second welder put more orders on time, or
is it noise?

### M25 — Stations that act together: a paced line, and a changeover made together

Status: planned. Third in ADR-0050's order, fourth here (owner,
2026-12-21; see "The order" above).

**After it:** a car line where every station works to one takt, and a
breakdown at one station stops them all, is modelled with real work times;
and a line changes over as one, from one variant to the next.

Two pull requests: **M25a**, the paced line; **M25b**, the changeover made
together. Both are new to the spec (ADR-0050).

- **A paced line:** a group of stations with one takt. Its units advance
  together when every station has finished; it does not advance while a
  station is `down` or `stopped`, its exit is blocked, or its stations are
  off on a calendar (C9). Which other states hold it, and what a cycle under
  way does at a stop, are the ADR's (ADR-0050 left them open). A station
  whose work takes longer than the takt makes the line wait; work that does
  not fit the takt in other ways (a helper, the worker following the unit)
  stays a known gap.
- **How a group is written,** a section or a component that names its
  stations, so that the engine stays as it is: the group is a component of
  the components package that tells its stations when to advance. Today a
  Machine offers a finished unit on its own (`port.rs`); in a group it waits
  for the advance. All of it travels as messages the engine already
  delivers at one instant in their order of priority (ADR-0022 §8). No
  engine change is expected; if one is needed, that is a question for the
  owner (principle 7).
- **A changeover made together** (M25b): once per change of variant, and
  no station works the new variant before it has ended (C10). What starts
  it, and whether its stations take one time or each their own, are the
  ADR's (ADR-0050). Today each Machine changes over when the first unit of a
  new variant reaches it (`machine.rs`, the setup matrix).
- **KPIs:** the time the line stood, by the station that held it; the
  group's state shares; setup share and changeovers for the group.

**Lines:** the paced line for car assembly and low-rate assembly; it retires
"every cycle time is set to the takt, not to the work time" (car assembly).
The changeover together for electronics and bottling; it retires "the
line's changeover time goes on one machine" (electronics) and "the
changeover on the filler alone" (bottling).
**Proves:** C9, C10; C11 (a paced line with one station down a stated share
of the time; a line that changes over together) and C12.
**Tests:** unit tests per state of the group; proptest on generated paced
lines: every unit of the group moves at the same instant, and never while a
station is down, stopped or off, or the exit is blocked; conservation.
Analytical reference: with failures counted in calendar time, as today,
stations fail independently, so the share of time every station is up is
the product of MTBF ÷ (MTBF + MTTR) over the stations; the reference case's
throughput follows from it and the takt, once the ADR states how a takt cut
by a stop is counted. For the changeover: behind a planned order of
variants (M15c), the group's changeovers equal the hand count. Golden
traces; every existing model keeps its golden trace byte for byte; schema
contract.
**Depends on:** ADR-0022 (states), ADR-0037 and ADR-0041 (calendars and
planned stops), ADR-0034 (a planned order, for the reference case),
ADR-0039 (setup share). Nothing from M22 to M24.
**Needs an ADR** (one per pull request), reviewed thoroughly, with one-way
doors: how a group is written and its keys (`takt`, its stations); the
states that hold the line; new trace messages (the advance, the group's
changeover); result fields (time stood, by station); error names (a station
in two groups, a group that is not a chain).
**Size:** large: a new kind of coordination across components, with every
state a station has today (down, stopped, off, setup, blocked) to
reconcile; the least settled design in v0.3.
**Try it:** a paced line of eight stations with a takt of 60 s and real
work times: `taktsim run paced.yaml --seed 1..20` gives cars per hour
against the same line with every cycle time set to the takt, and the
station that stopped the line most.

### M26 — v0.3 release

Status: planned.

- Acceptance checklist `docs/v0.3-acceptance.md`: each of C1 to C12, and
  M21's, linked to its test or report.
- The engine's performance targets (ADR-0040) still met on the CI proxy
  runner, measured also on a model with groups and assemblies; an accepted
  regression named (`ci/bench-accepted.txt`).
- A reality check with public data where one fits (ADR-0050,
  "Consequences"). The heavy clay data measure one station and cannot check
  most of v0.3 (the coverage page); the event log of a model factory built
  from construction-kit parts (University of Trier; "Reality check after
  M15a to M15c") follows a flow of several stations. If no data fits, the
  report says why.
- The Try it page for v0.3, written for someone new to taktsim; the owner
  tries it. Publishing is the owner's call (`docs/releasing.md`).

**Proves:** tier acceptance. **Size:** small.

### What v0.3 will not do

Each stays where ADR-0050 put it:

- several kinds of stop on one station, a start from a stated fill, dated
  calendar exceptions for part of a day, and `calibrate` (v0.4);
- operators and what needs one; shared things in limited number (pallets,
  fixtures, kiln cars and racks, jigs); `experiment` over many designs at
  once; the viewer (v0.5);
- failures counted in running time, a process time that follows a buffer's
  fill or the calendar, transport, maintenance, tool changes, energy and
  cost (v0.6);
- BatchProcess, Conveyor, Store with replenishment, the units `kg`, `l` and
  `m`, lineage, and release control such as Kanban or CONWIP (not placed);
- every entry of "Known gaps, in no plan", among them a route per part type
  (a true job shop) and work that does not fit the takt;
- Python bindings, and data sources beyond CSV.

### Places in the spec that the ADRs of v0.3 will amend

Listed here; each is written by the ADR named, not by this plan:

- §11, row "v0.3 Lines": the agent interface in its scope (owner,
  2026-12-21) and M21's criteria (M21's ADR).
- §4, "Across the whole model the engine checks conservation … per material
  type": who checks it (M23's ADR).
- §4, "Orders and demand": "imported from CSV or Parquet first", while
  Parquet is not placed; and the example `orders: from:
  orders/week-43.csv` beside release control, which is not placed (M24's
  ADR).
- §4, "Stations that act together": its keys and invariants (M25's ADRs).
- §5, the CLI: `describe` for one command and the narrowed output (M21's
  ADR).
- §10's nightly jobs, and the same line in CLAUDE.md: `cargo deny` on a
  schedule in place of `cargo audit`, and the calibration benchmark from
  v0.4 (owner, 2026-12-21), written by the gate pull request for the nightly
  checks, not by an ADR.

---

## Later tiers (outline)

The CSV adapter, the former M11, is no longer here: it is part of M15a
above.

### Moved out of v0.2 (owner, 2026-12-05)

Spec §11 lists these with their acceptance criteria. None is needed to
check a model against measured data. The owner places each in a tier;
the spec's table says when for each.

- **Line vocabulary.** BatchProcess, Conveyor and Store with replenishment;
  material units (`kg`, `l`, `m`) and speeds (ADR-0012); lineage, and with
  it scrap and rework rates per material; release control (push, Kanban,
  CONWIP); and what of materials and parts lists Assembly does not need.
  The parts can come one at a time. Assembly, Split, order lists and
  on-time delivery left this group for v0.3 Lines (owner, 2026-12-20;
  ADR-0050). Two details to settle when a part is built: that units queue
  on a Conveyor whose exit is blocked, where the spec says only that they
  keep their order and take length ÷ speed; and for BatchProcess, that a
  batch holds one product, that its time may depend on its size, and that
  a changeover applies to it as to a Machine.
- **Data sources beyond CSV.** Parquet, OPC UA and MQTT adapters. Need the
  async boundary ADR (spec §15) for the two network adapters, and the
  owner's go-ahead for a dependency that is large.
- **Viewer.** WASM engine; first viewer (line and station levels, state
  glow, live reload). No later than v0.5, whose playback builds on it.
  Needs ADRs: viewer rendering stack, async boundary for its local
  server; and the physical reference laptop (ADR-0010).
- **Python bindings for `validate` and `run`** (the former M12, moved out of
  v0.1 by the owner, 2026-12-05), built when early users ask for them:
  PyO3 and maturin, abi3 wheels for every tier-1 target so `pip install`
  never needs a compiler, API shape per ADR-0005; `.pyi` stubs generated,
  committed and checked; `pyright` strict and `ruff`; a `pytest`
  schema-contract suite with the same results as the Rust API.

Where a v0.1 section above, an ADR or a comment in the code says "v0.2"
for one of these four, read "when it is placed". For Assembly, Split and
order lists, which left the first of them on 2026-12-20, read "v0.3"
(ADR-0050).

### Not placed in a tier (owner, 2026-12-06)

Nothing at present. A start from a stated fill, the one entry here, is
placed in v0.4 Calibrate (owner, 2026-12-20; ADR-0050).

### The tiers after v0.2

On 2026-12-20 seven agents each took one kind of production line and
checked what a believable model of it needs against what taktsim has, what
the spec plans and what is in no plan
([`docs/coverage-2026-12.md`](coverage-2026-12.md)). The owner then added
one version, v0.3 Lines, directly after v0.2, and placed the findings
(ADR-0050). Calibrate, Optimize and Plant keep their scope and move up one
number: they were v0.3, v0.4 and v0.5. This file, the spec and the
accepted ADRs name the new numbers throughout. Nothing was added to v0.2.

- **v0.3 Lines.** Which kinds of line a model can describe; the versions
  after it are about what one does with a model (fit it, optimise it,
  scale it to a plant). Its milestones are cut when it starts: see "v0.3
  Lines" above (owner, 2026-12-21; PR #187), which puts M21 first and
  item 4 before item 3. ADR-0050's order:
  1. **Rework beside the line.** A rework loop may pass through a station
     that only reworked units visit, such as a repair bench. ADR-0035 §4
     left it out: it needs its own argument that no such loop can come to
     a standstill. With it, inspection time and rates per variant.
  2. **Assembly and Split.** Assembly joins parts from a parts list, with
     as much of products, materials and parts lists as it needs. Split
     makes one unit into many. Together they group pieces into a load and
     back.
  3. **Stations that act together.** A paced line: one takt, its units
     advance together, and a breakdown or a planned stop at one station
     stops the group. And a changeover that a group of stations makes
     together. Both are new to the spec.
  4. **Order lists with due dates,** and lateness and on-time delivery as
     results.

  `calibrate` comes after it, so each of these is checked with `compare`,
  hand-computed reference cases and public data.
- **v0.4 Calibrate.** Observation format, metrics, `calibrate`,
  certificates, data-quality report, sharing client, parameter-library
  priors. Needs ADRs: optimizers, benchmark data, parameter library.
  Added (owner, 2026-12-20), because a fit against dated plant data needs
  them: several kinds of stop on one station (a list of failures, each
  with its own times, told apart in results); a start from a stated fill
  (a model starts empty today, ADR-0027; a run over several shifts carries
  its state from one shift to the next, M16); dated calendar exceptions
  for part of a day (the reality check's G2).
- **v0.5 Optimize.** `optimize`, `experiment` over many designs at once,
  `explain`, Operator, viewer playback and scrubbing, comparison views,
  parameter write-back. The comparison of two runs with common random
  numbers moved to M15b (owner, 2026-12-05). Added (owner, 2026-12-20),
  next to Operator: its ADR settles what an operator is needed for (a
  changeover, a refill, clearing a stop, a repair, a manual station) and
  whether one task may need several operators; and shared things in
  limited number (pallets, fixtures, kiln cars and racks, jigs, a shared
  cleaning unit), a counted resource that a station must hold while it
  works, possibly across several steps, and that returns.
- **v0.6 Plant.** Transport resources, maintenance, energy and cost,
  hierarchical models and scenarios, result charts, semantic zoom,
  GOVERNANCE. Added (owner, 2026-12-20): a process time that follows a
  buffer's fill or the calendar (plant control); and the planned tool
  change after a stated number of cycles also covers consumables refilled
  at the machine.
- **v1.0 Stable.** Format 1.0 frozen, migrations, AutomationML import,
  complete docs, mutation gate on core, two external component
  contributions.

### Known gaps, in no plan (2026-12-20)

What a believable model of a line needs, by the seven reports of the
coverage pass, and neither the spec nor a version plans (ADR-0050;
[`docs/coverage-2026-12.md`](coverage-2026-12.md)). They are written down
so that nobody has to find them twice; none is promised. Where a planned
item comes near a gap, the entry says how far it reaches. In brackets, the
kinds of line that asked. One of the seven reports covered two kinds of
line: "low-rate assembly" (a few large units a month) and "lot production"
(high volume, released lot by lot).

- **A route per part type, and a counted second pass** through the same
  stations (machining, where a true job shop cannot be modelled without
  it; electronics, for a board with parts on both sides).
- **A longest allowed waiting time,** after which a unit is lost or redone
  (batch process, electronics, low-rate assembly, lot production).
- **Lots judged by a sample:** units keep their lot, and a test of some
  decides for all (lot production).
- **Crews and jobs inside a station, work that does not fit the takt, and
  work that travels with the unit** (low-rate assembly, car assembly).
  That one task may need several operators is with the Operator in v0.5.
  What stays here: the work of a station stated in labour hours, a
  duration that follows the size of the crew, and jobs inside a station
  with their own order.
- **A work time that falls with the unit number** (low-rate assembly).
- **Several attributes per unit,** in place of one variant name per
  combination (car assembly).
- **Parts in the unit's own sequence** (car assembly).
- **A resequencing store,** with lanes and a release rule (car assembly).
- **A limit on material over an area,** across several stations and
  buffers (lot production).
- **A tank or buffer for one product at a time,** cleaned before another
  (batch process).
- **Scrap caused by a stop** (bottling; electronics, in its oven).
- **A first-piece check after a setup** (machining).
- **Changeover families,** in place of every pair in the setup matrix
  (electronics, machining).
- **A stated pack size,** so that results convert when one unit stands for
  many (bottling).
- **Sequence quality and overtime as results** (car assembly).
- **A changeover or a clean after a stated number of units, or between
  two lots of one product** (lot production; batch process, for a clean
  after every batch). A changeover today needs a change of variant.
  v0.6's tool change after a stated number of cycles is the nearest
  planned thing; the spec words it for tools and consumables.
- **Transport on a fixed round with a timetable,** such as a tugger train
  that serves many stations (car assembly). v0.6's transport resources
  answer transport orders by a dispatching rule; a round is not named.
- **Lots that stay together from machine to machine while scrap counts
  pieces** (machining). v0.3 groups pieces into a load that is worked as
  one unit; a lot whose pieces are worked and scrapped one by one is not
  in it.
- **The number and the length of stops as results,** and as a check in
  `compare` (bottling). The spec names them only where `calibrate` scores
  a fit; today they are read from the trace.
