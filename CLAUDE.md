# CLAUDE.md

Simulation-as-code: a Rust library (with Python bindings and a
self-describing CLI that people and agents share, ADR-0019) for
discrete-event simulation of production systems. Licensed MIT OR
Apache-2.0 (ADR-0006).

The spec still uses the placeholder `simcode`; read it as `taktsim`
(crates `taktsim-*`, CLI `taktsim`), and its model header `simcode: "1.0"`
as `format: "1.0"` (ADR-0008).

## Roles (owner, 2026-12-05)

The owner is the **product manager and first user**; agents are the
**engineering team**. Agents decide and build; the owner uses what they
build and decides what the product is.

- **The owner decides** (an agent asks and waits): the project's name,
  license and anything involving money; anything public (publishing to
  crates.io or PyPI, releases, announcements); who taktsim is for and what
  is in or out of scope; the design principles (spec §2); loosening a gate;
  a dependency that grows the software bill of materials substantially;
  and these rules.
- **Agents decide everything else**, one-way doors included: formats,
  hashes, public interfaces, error names, internal design, spec details
  within the principles. A decision that is hard to reverse is an ADR
  ("Sources of truth"), checked by an independent review (below) before it
  is accepted; any other decision is a sentence or two in the pull request
  description.
- **Independent review.** An agent that did not write the change reviews
  it, given the code and the ADR, not the author's conclusions. It checks
  the change against the design principles, the architecture rules and
  the ADR's one-way doors, and records its verdict in the PR: `PASS` or
  `CHANGES NEEDED`, then short findings. Its depth follows the risk:
  - **light** for docs, roadmap and status edits: are the facts true, and
    does the text agree with the rest of the file; one quick pass;
  - **full** for code, tests and ADRs;
  - **thorough** for a one-way door (a format, a hash, a public interface,
    an error name, a determinism rule).

  GitHub does not see the review, so its order is the author's duty:
  switch on auto-merge only after the review has passed, never when
  opening the PR.

  Only `CHANGES NEEDED` blocks. A note on a `PASS` is the author's to fix
  when it is cheap or to leave; fixing notes needs no new review. A new
  review is needed only after a substantial change: new behaviour, a
  changed decision, or a rewrite. The author fixes what blocks or answers
  why not; an unresolved disagreement goes to the owner.
- **The owner as user.** Every milestone ends with a short "try it" page
  in `docs/`: what to install, one or two commands to run, what to look
  for. The owner tries it; what they report (confusing, wrong, missing)
  becomes the next issues. **A report from the owner starts with the
  smallest fix that solves it.** If the fix needs a new concept, a format
  change or more than a small pull request, the agent first asks the owner
  in two sentences whether it's worth it; how it is built stays the
  agents' decision. A milestone is done when merged; the owner's verdict
  on the "try it" page decides whether the next one starts or the last one
  gets more work.
- **Reporting.** A PR description still lists its one-way doors, for the
  record and the review, in plain words; it no longer waits on the owner
  for them. At the end of a milestone the lead session tells the owner, in
  a few plain sentences, what changed for a user and which decisions are
  hard to reverse.

## Sources of truth

- `docs/spec.md`: the specification. Read the relevant section before
  working on a feature.
- `docs/roadmap.md`: milestones and the acceptance criteria each proves.
  Work on the current milestone, or on a parallel track that the roadmap
  marks as independent of it ("Parallel tracks"; owner's decision,
  2026-10-25). Each track has its own branch, PR and ADR number, and does
  not edit the roadmap, the ADR index or CLAUDE.md; the lead session
  integrates.
- **Where things stand** is in the roadmap ("Next steps", and each
  milestone's status line) and the ADR index, not here: this file holds
  rules, which change rarely and only with the owner's approval.
- `docs/adr/`: decisions that are hard to reverse (a format, a hash, a
  public interface, an error name, a determinism rule, a statistical claim)
  or that the owner makes. Nothing else gets an ADR.
  - **At most two pages, about 1,000 words** (1,500 for a whole command or
    format): the decision, why, what was rejected, and what reversing it
    costs. Measurements, test lists, review history and worked examples go
    in the pull request; field lists are in the schemas.
  - **It says what holds now.** A later change rewrites the text and adds
    one line to the status; Git keeps the old wording. Section numbers that
    code cites stay.
  - An ADR that nothing depends on any more is marked `superseded`.

  An ADR is accepted in one of two ways:
  - **By review**, for an engineering decision ("Roles" above): the
    independent review passes and the PR that proposes it merges. While
    open, the ADR says `proposed (accepted by review when its pull request
    merges)`.
  - **By the owner, explicitly**, for an ADR on a matter the owner decides
    ("Roles"). While open, the ADR says `proposed (needs the owner's
    explicit acceptance)`. The owner's approval of the PR that proposes it
    is that acceptance, when the PR description puts the questions.

  **The PR records its own outcome.** Its last commit before merging writes
  the ADR's status as `accepted (date, PR #N)`, its row in the ADR index,
  and the milestone's status line in the roadmap. They are true once it
  merges; if it is closed, nothing lands. No follow-up PR for records. A
  parallel track leaves the index and the roadmap to the lead session, as
  above.

  An ADR that changes the spec or an accepted ADR changes the text there, in
  the same pull request, and names what it changed. The owner may reopen any
  accepted ADR; the ADR's one-way-doors table says what reversing costs. A
  milestone does not start while an ADR from an earlier milestone that it
  depends on is `proposed`.
- A tool or library the spec marks *default* is used only once an ADR
  accepts it. A number marked *initial target* is confirmed in an ADR with
  measurements.
- If code and spec disagree, do not silently pick one: decide which is
  right (in an ADR if it is hard to reverse, otherwise in the PR), fix the
  other, and say so in the PR. A disagreement on a matter the owner decides goes to the owner.

## Design principles (spec §2)

Every change is checked against these. A PR that breaks one states the
exception explicitly in its description, and needs the owner's go-ahead
before it merges ("Roles"): the principles are the owner's.

1. **Models are code.** A model is a text file under version control.
   Anything a person can do, an agent can do through the same API, and the
   other way round.
2. **Typed end to end.** Every model, parameter, event, result and tool call
   has a schema. Invalid input is rejected at load time with the field path
   and the fix, never during a run.
3. **Deterministic by default.** Same model, seed, engine version: same
   trace byte for byte, on every platform. Nondeterminism is opt-in and
   labelled. In practice:
   - no `HashMap`/`HashSet` iteration where order can reach a trace or
     result (use `BTreeMap`, `IndexMap`, or sort);
   - no wall-clock time, thread scheduling or environment in engine logic;
   - no platform math library for transcendental functions anywhere: use
     `libm` (ADR-0013; clippy's `disallowed-methods` enforces it);
   - random numbers only from `taktsim_core::random::Stream`, one stream
     per component and purpose;
   - parallelism only across replications; one replication is single-threaded.
4. **Verifiable.** Reference models with analytical solutions, runtime
   invariants, error bounds. A result without an accuracy statement is not
   a result.
5. **Self-improving within limits.** Loops have stopping criteria, budgets
   and thresholds, and report what changed and why. Never silently rewrite a
   model; return new versions instead of overwriting.
6. **Open standards first** (JSON Schema, Parquet, OPC UA, MQTT, FMI,
   AutomationML).
7. **Small, composable core.** The engine knows nothing about machines.
   New domains are new component packages, not engine changes.

## Architecture rules

- `taktsim-core` has no I/O, and the only taktsim crate it depends on is
  `taktsim-units`. External crates that do pure computation (`libm`,
  `thiserror`) are allowed; name each new one in the PR that adds it
  (ADR-0013). Well-known low-level crates are fine (`sha2`, `crc32fast`;
  owner, 2026-11-05, ADR-0021); a dependency that grows the software
  bill of materials substantially is not. Every other crate depends on
  core, never the reverse.
- The Python bindings and the CLI are thin layers over the same public
  Rust API. No logic lives only in one client. The CLI is also the agent
  interface (ADR-0019): there is no MCP server.
- No network code in engine crates. Adapters are opt-in Cargo features and
  read-only toward production systems: no code path writes to a controller.
- Models are data, never executed. Components are compiled in, never loaded
  from model files.
- No telemetry of any kind.

## Platforms and performance (ADR-0010)

It must run well on ordinary PCs, not only on the developer's machine.

- Tier-1 targets: Windows x86-64, Linux x86-64 and ARM64.
  Code that works only on one operating system, or only on one CPU
  architecture, is a bug. macOS is not supported and not tested (owner,
  2026-12-22).
- No `-C target-cpu=native` or other machine-specific flags in committed
  config. CPU-specific code only with runtime detection and a
  bit-identical scalar fallback. No `f64::mul_add` in engine or sampling
  code.
- Paths, line endings and file names must work on Windows (no hard-coded
  `/`, no case-only differences, no symlinks in the repo).
- Performance and memory claims are measured on the reference hardware or
  the CI proxy runner (ADR-0010). Never cite numbers from a developer's
  machine as evidence that a target is met.
- Keep memory within the targets: traces stream to disk, and parallel
  replications are limited by memory as well as cores.

## Rust rules (spec §7 Layer 1)

- Rust stable, MSRV declared in the workspace `Cargo.toml` and tested in CI.
- `#![forbid(unsafe_code)]` in every crate. An exception needs an ADR, an
  isolated module and Miri in CI.
- `clippy::pedantic` with `-D warnings`, configured once at the workspace
  level. Do not add `#[allow]` to get past a lint; fix the code. If an
  allow is truly needed, it is local and has a comment saying why.
- No `unwrap`, `expect` or `panic!` in library code (denied by clippy).
  Panics are only for violated internal invariants, through the single
  documented invariant-violation path (ADR-0007), never for bad input.
  Tests may use `unwrap`/`expect`.
- Units are types: quantities use the newtypes from `taktsim-units`; never
  pass a bare `f64` for a quantity across a function boundary.
- Component states are enums handled with exhaustive `match`, **no wildcard
  arms** (`_ =>`), so adding a state forces every handler to change.
- Errors are typed enums (`thiserror` by default), never strings. Each
  variant can produce a field path, what was found, what is allowed and one
  valid example.
- `#![deny(missing_docs)]` in every crate; every public item has a doc
  comment with a doc test.
- The Rust model types are the single source of truth. JSON Schema
  (`schemas/`) and Python stubs (`.pyi`) are generated from them and
  committed. Never hand-edit generated files; regenerate and commit them in
  the same change as the types.

## Python and TypeScript

- Python: `ruff`, `pyright --strict` against the generated stubs, `pytest`.
- Viewer (from v0.2): TypeScript `strict`, ESLint; types generated from the
  JSON Schema.

## Tests (spec §7 Layer 2)

Every change comes with tests. Required kinds, by default tool:

| Kind | Tool | Required for |
| --- | --- | --- |
| Unit | `cargo nextest` | every component and engine primitive |
| Property | `proptest` | invariants: conservation, bounds, ordering, determinism under replay |
| Analytical reference | `rstest` | M/M/1, M/M/c, tandem and serial lines vs closed form |
| Golden traces | `insta` | reference models, byte for byte per engine version |
| Schema contract | `cargo test`, `pytest` | every documented example accepted; every malformed one rejected with a path |
| Mutation | `cargo-mutants` | core (gate level per ADR-0007) |
| Performance | `criterion` locally, instruction counts in CI | > 10 % regression fails |
| Fuzz | `cargo-fuzz` | nightly: loader and engine never crash |

- Coverage floors: ≥ 90 % lines overall, 100 % branches in `taktsim-core`
  (`cargo-llvm-cov`). Coverage is a floor; the property and analytical
  tests are what give confidence.
- Never weaken, skip or delete a test, snapshot or gate to make CI pass. A
  golden trace changes only with an intended engine change, and the commit
  says why.
- Seeds in statistical tests are fixed when the test is written and never
  changed to make it pass.
- Runtime invariant checks are on by default; `--fast` exists only for
  calibration inner loops after one checked run.

## CI gates (spec §10)

Order, each a required check on `main` (steps for crates that do not exist
yet are added with the crate):

rustfmt → clippy → cargo-deny → unit and property tests → analytical and
golden tests → schema and stub freshness → coverage gate → Python binding
tests → WebAssembly build → viewer type check and tests → mutation (core) →
benchmarks → docs build.

CI runs on every tier-1 target (ADR-0010) on `main`; a pull request runs the
tests on the two Linux targets, and on all three with the label `all-targets`
(set before auto-merge; on a finished run, re-run all jobs).
Use the label when a change could behave differently on Windows
(paths, files, processes, terminals, numerics). A failure on `main` opens an
issue, "CI failed on main"; fixing it comes first. Prebuilt wheels for
the three latest Python versions, so `pip install` never needs a compiler.
Nightly: fuzzing, `cargo deny`; from v0.4 the full calibration benchmark.

Before calling work done, run locally what CI runs:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo deny check
ci/check-crates.sh
cargo nextest run --workspace --exclude taktsim-python --all-features
cargo test --workspace --exclude taktsim-python --all-features --doc
```

Coverage, docs and Python commands are in `CONTRIBUTING.md`;
`.github/workflows/ci.yml` is the authority on exact commands.

Every gate change (lints, toolchain, MSRV, `deny.toml`, workflows, `ci/`)
carries the `gate-change` label and a reason in the PR description.

- **Loosening** a gate (removing or weakening a check, allowing a lint,
  lowering a threshold, a laxer `deny.toml`) needs the owner's go-ahead
  ("Roles") and is its own PR. Never loosen a gate in the same PR as the
  code that would fail the old one.
- **Tightening** a gate (a new check, a stricter setting) may go in the PR
  with the code it checks.

If unsure whether a change loosens or tightens, treat it as loosening.
Accepting an intended benchmark regression through `ci/bench-accepted.txt`
(CONTRIBUTING.md) is not loosening: the gate stays as strict, and the cost
is an engineering decision for the review, named in the milestone summary.

## Commits and PRs

- Conventional Commits (`feat:`, `fix:`, `test:`, `docs:`, `refactor:`,
  `chore:`, `perf:`, `ci:`); the changelog is generated from them.
- Every commit carries a DCO `Signed-off-by:` line (`git commit -s`).
- A commit that touches `taktsim-core` references the test that covers it.
- Agents commit, push their own branches and open PRs without asking.
  Nothing lands on `main` except through a PR; never force-push `main` or
  another session's branch.
- A PR merges when every required check is green and the independent
  review has passed ("Roles"), through auto-merge with rebase. The
  required checks are every CI job except mutants, benchmarks, trace
  memory, schema freshness and trace hashes; the `main` ruleset on GitHub
  is the authority. No human approval is required, except for the rule
  files below; the owner may still stop any PR.
- **The rule files are locked.** `.github/CODEOWNERS` lists them (this
  file, CONTRIBUTING.md, and the gate files), and the `main`
  ruleset requires the owner's approval for a PR that touches one, so such
  a PR waits for the owner however green it is. Say in the PR description
  what changes in the rules and why.
- Agents push and open PRs as the GitHub App `taktsim-bot`, so the owner
  can approve them; commits stay authored and signed off by the owner, who
  answers for them (DCO).
- One milestone PR at a time, based on `main`, merged soon: a branch that
  waits beside another drifts, and rebasing it costs more than CI ever does.
- A PR description lists any exception to the design principles above, and
  its one-way doors in plain words.

## Repository layout (spec §10)

```text
crates/   taktsim-units, -core, -trace, -model, -components, -stats,
          -calibrate, -adapters, -share, -wasm, -run, -cli (added per tier),
          -bench (benchmarks for the regression gate, ADR-0016)
python/   PyO3 bindings, generated .pyi, pytest
viewer/   TypeScript app (v0.2)
benchmarks/  reference models, analytical cases, datasets
docs/     spec, roadmap, ADRs, tutorial
schemas/  committed JSON Schemas, one per format version
```
