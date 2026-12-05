# Roadmap

Derived from [spec.md](spec.md) section 11. A tier ships only when every
acceptance criterion in its row is demonstrated by an automated test or a
benchmark report. Milestones are ordered: each builds only on the ones
before it, and each ends with green CI on every tier-1 platform
(ADR-0010: Windows x86-64, Linux x86-64 and ARM64, macOS ARM64).

Status: ADR-0001 to ADR-0028 accepted, the latest on 2026-12-05. Each ADR's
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
- Matrix: the tier-1 targets from ADR-0010, all must pass. No `target-cpu=native` anywhere in committed config.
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

### Next steps (2026-12-05)

M0 to M10 are done. In this order:

1. **A conservation check that costs a fixed amount per item moved**
   (ADR-0028 §6): today a checked run that grows behind one uncapped Buffer
   slows down with the square of its size, so the limit on parts alive
   (ADR-0028, done in PR #85) ends it in seconds unchecked but hours checked.
   It still compares each component's own report against core's records
   (ADR-0018). Touches core; its own ADR.
2. **The long-run A2 check** (ADR-0027 question 1, option d): every KPI's
   coverage on 800-minute steady-state runs, as a nightly job. A gate change
   (tightening), so the owner approves its pull request.
3. **Warm-up detected on runs that are not counted** (ADR-0027 §6): lifts
   short-run WIP and lead-time coverage by about a point; changes ADR-0026's
   pilot rule and the steady-state golden results, so its own ADR.
4. **The v0.1 release (M13).** It adds to the try-it page as well. M11, the
   CSV adapter, and M12, the Python bindings, left v0.1 (owner, 2026-12-05).

Waiting for the owner (do not do without a go-ahead): making
`benchmarks (instruction counts, > 10 % regression fails)` a required
check in the `main` ruleset; reserving the names on crates.io and PyPI;
trademark search; legal entity; whether `taktsim render` (Mermaid) comes
before v0.1 (M7 shipped without it; the roadmap has it in v0.2).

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
the agent the rest of its commands, three things a real line has that v0.1
cannot say (shifts, scrap and rework, OEE), and `compare`, which says how
far a model is from a CSV of measurements, and how far one run is from
another. What an agent does by hand here, changing the model and comparing
again, is what `calibrate` automates in v0.3. Everything else the spec
once put in v0.2 is under "Later tiers".

The milestones continue v0.1's numbers; M11 and M12 stay free. One at a
time, and each ends with a step on the Try it page.

### v0.2 acceptance criteria → where they are proven

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| B1 | An agent completes the tutorial from the CLI alone, starting from `describe`, in an automated test; the tutorial ends with a model that `compare` passes against a CSV of measured data and with a what-if answered by a difference and its accuracy | M19 |
| B2 | Every command rejects every malformed example with a path-level JSON error | M14, M15a, M15b (commands); M15a, M16, M17 (model sections) |
| B3 | `describe` is committed and fresh | M14, M15a, M15b (the gate exists since M7) |
| B4 | The CSV adapter passes its fixture tests | M15a |
| B5 | Over 1,000 seeded cases, `compare` fails a model against data generated from that same model no more often than its stated error rate; it fails a model with one deliberately wrong parameter and names the metric | M15a |
| B6 | `compare` reports every observation it did not use, with the reason | M15a |
| B7 | A resource is unavailable exactly when its calendar says so | M16 |
| B8 | Units inspected = units passed + units scrapped + units sent to rework; conservation holds on a reference model with scrap and rework | M17 |
| B9 | Every KPI matches hand-computed reference cases | M17, M18 |
| B10 | The engine's performance and model-size targets met or revised in an ADR with measurements | M20 |
| B11 | On the analytical cases, the 95 % interval of the difference between two designs contains the true difference in 93 to 97 % of 1,000 seeded experiments, for the KPIs and run lengths for which A2 holds (ADR-0027) | M15b |

---

### M14 — Reading a run: `trace query`, `render`, listing and removing runs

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

**Proves:** B2 and B3 for these commands. **Tests:** proptest: for any
limit, the pages of a query hold every matching event exactly once, in
trace order; a filter that does not type-check is rejected with its
position; the diagram of every reference model is a snapshot; after a run
is removed, the same `run` computes it again with the same bytes; every
documented example is accepted and every malformed one rejected with the
documented exit code.
**Try it:** ask a run which parts waited longest, and look at the line as
a diagram.
**Depends on:** ADR-0019, ADR-0021, ADR-0024. **Needs an ADR:** what a
filter can name, the cursor, the listing's result document, the diagram.

### M15 — `compare`: a run against measured data, and against another run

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

**M15b, a run against another run: the what-if.** Moved here from v0.4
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
  with the correction that needs, stay with `experiment` in v0.4.

**Proves:** B11, and B2 and B3 for the command. **Tests:** the 1,000
seeded cases of B11 on M10's analytical models, where the true difference
is known, their seeds fixed when the test is written. The pairs differ in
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
metrics goes into the verdict, or the ADR rewords B11. Where ADR-0013,
ADR-0014 or ADR-0025 say v0.4 for comparing two designs, read M15b; the
ADR writes the amendments.

**Reality check after M15, both parts.** Up to here `compare` has only
seen data that taktsim made itself, and M16 to M18 are a bet on what a
real line needs first. Nobody outside the project uses taktsim yet (owner,
2026-12-05), so the first real line comes from public data. Before M16
starts, an agent looks for measured data of a real factory that is public
and whose licence allows the use, builds a model of that line and runs
`compare`. Its report says how far the model was from the data and what
the model could not say (shifts, scrap, orders, assembly). The model goes
into `benchmarks/`, and the data too if its licence allows publishing it
under CC-BY-4.0; otherwise the report links to it. The report recommends
what comes next: the order below, M17 before M16 (M18 needs both), or a
part of "Moved out of v0.2" ahead of them. The first two are the
engineering team's to take. The last is a change of scope, so the owner
decides it, and the next milestone starts meanwhile. If no public data
fits, the report says why, and the order below stands.

### M16 — Shift calendars

- `ShiftCalendar`: shift pattern, breaks and holidays; `shifts:` applies a
  calendar to resources (spec §4).
- What happens to a cycle, a setup or a repair that is under way when a
  shift ends, and which clocks stand still while a resource is off, is
  declared in the model, not assumed.
- State shares and the other KPIs tell planned time off from idle time.
- `compare` lines measured days up with the calendar.

**Proves:** B7, and B2 for `shifts:`. **Tests:** proptest on generated
calendars: a resource does no work outside its calendar and loses none
inside it; a model without `shifts:` keeps its golden trace byte for byte;
a reference model with two shifts and breaks, with a golden trace;
hand-computed state shares over a week; every malformed calendar is
rejected with its path.
**Try it:** the Try it line over a week of two shifts.
**Depends on:** M15a (the start date). **Needs an ADR:** the calendar's
form; the rules for work under way at a shift's end; local time and
daylight saving. Time zones by name were to come in v0.2 with OPC UA and
MQTT (ADR-0017, answer 3), which moved out: this ADR decides whether a
calendar or a CSV without offsets needs them now. A time-zone database
would be a new dependency.

### M17 — Inspection: scrap and rework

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
trace messages, and what limits a unit's rework passes.

### M18 — OEE and setup share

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

- The tutorial: from a description of a line and a CSV of measurements to
  a model that `compare` passes, through `describe`, `schema`, `validate`,
  `render`, `run`, `trace query` and `compare`.
- It fits the model on one part of the data and compares it on another,
  so the check is not made on the numbers the model was built from.
- It ends with a what-if: one change to the model, and whether it made a
  difference or only noise (M15b). It says that comparing many designs at
  once waits for `experiment` in v0.4.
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

### M20 — v0.2 release

- The engine's two targets that ADR-0007 makes required at v0.2, events
  per second and 1,000 components with 10 million events within 2 GB
  (spec §9), met, or revised in an ADR, with measurements from the CI
  proxy runner. The physical reference machine comes with the viewer
  (ADR-0010, amendment of 2026-12-05).
- Acceptance checklist: each of B1 to B11 linked to its test or report.
- Publishing, as for v0.1, is the owner's call.

**Proves:** B10; tier acceptance.

---

## Later tiers (outline)

The CSV adapter, the former M11, is no longer here: it is part of M15a
above.

### Moved out of v0.2 (owner, 2026-12-05)

Spec §11 lists these with their acceptance criteria. None is needed to
check a model against measured data. The owner places each in a tier;
the spec's table says when for each.

- **Line vocabulary.** Assembly, Split, BatchProcess, Conveyor and Store;
  materials, BOMs and lineage, and with them scrap and rework rates per
  material; order lists and on-time delivery; release control (push,
  Kanban, CONWIP). The parts can come one at a time. With them: material
  units (`kg`, `l`, `m`) and speeds (ADR-0012).
- **Data sources beyond CSV.** Parquet, OPC UA and MQTT adapters. Need the
  async boundary ADR (spec §15) for the two network adapters, and the
  owner's go-ahead for a dependency that is large.
- **Viewer.** WASM engine; first viewer (line and station levels, state
  glow, live reload). No later than v0.4, whose playback builds on it.
  Needs ADRs: viewer rendering stack, async boundary for its local
  server; and the physical reference laptop (ADR-0010).
- **Python bindings for `validate` and `run`** (the former M12, moved out of
  v0.1 by the owner, 2026-12-05), built when early users ask for them:
  PyO3 and maturin, abi3 wheels for every tier-1 target so `pip install`
  never needs a compiler, API shape per ADR-0005; `.pyi` stubs generated,
  committed and checked; `pyright` strict and `ruff`; a `pytest`
  schema-contract suite with the same results as the Rust API.

Where a v0.1 section above, an ADR or a comment in the code says "v0.2"
for one of these four, read "when it is placed".

### The tiers after v0.2

- **v0.3 Calibrate.** Observation format, metrics, `calibrate`,
  certificates, data-quality report, sharing client, parameter-library
  priors. Needs ADRs: optimizers, benchmark data, parameter library.
- **v0.4 Optimize.** `optimize`, `experiment` over many designs at once,
  `explain`, Operator, viewer playback and scrubbing, comparison views,
  parameter write-back. The comparison of two runs with common random
  numbers moved to M15b (owner, 2026-12-05).
- **v0.5 Plant.** Transport resources, maintenance, energy and cost,
  hierarchical models and scenarios, result charts, semantic zoom,
  GOVERNANCE.
- **v1.0 Stable.** Format 1.0 frozen, migrations, AutomationML import,
  complete docs, mutation gate on core, two external component
  contributions.
