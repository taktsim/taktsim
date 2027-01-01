# Contributing to taktsim

Thanks for helping. This page says how to contribute, and is the contract
every pull request is checked against. The rules come from [the
specification](docs/spec.md) (sections 2, 7 and 10) and the [architecture
decisions](docs/adr/).

## Issues first

**Issues are the main way to contribute**, and the most useful one is a
report of trying taktsim: what you wanted to find out, what you ran, and
where it was unclear, wrong or missing. Use the issue templates:

- **I tried it:** you used taktsim on a line, a model or an example.
- **Bug:** something does not work as specified.
- **Proposal:** a change or a new feature.
- **Component** and **Adapter proposal:** a new kind of station, or a new
  data source. A component proposal must list its invariants.

**Pull requests are by invitation.** Open an issue first. Once we agree on
the change, the issue gets the `pr-welcome` label, and a pull request for it
is welcome. Other pull requests are closed with a link to this page, however
good they are; please do not take it personally.

Why: before v0.1 the model format and the interfaces still change from one
milestone to the next, and the project's own code is written and reviewed by
its agents ([CLAUDE.md](CLAUDE.md), "Roles"), so an outside change that has
not been agreed costs more to check than it gives. This is reviewed again at
v0.3. You can always build on taktsim in your own repository: it is MIT OR
Apache-2.0, and new domains are meant to be separate packages.

## Before you write code

For an agreed issue (`pr-welcome`):

- Read the design principles in [CLAUDE.md](CLAUDE.md#design-principles-spec-2).
  They apply to people and agents alike.
- Link the issue in the pull request, and keep to what was agreed there.
- If an agent wrote the code, you are still its author: you have read it, and
  you sign off every commit (below).

## Setting up a machine

`rust-toolchain.toml` pins the toolchain, and rustup installs it on first
use. Also install the MSRV toolchain (`workspace.package.rust-version` in
`Cargo.toml`), the pinned nightly with `llvm-tools` (for coverage and
`compile_fail` doc tests; its date is in `.github/workflows/ci.yml`), and
the CI tools in the versions `ci.yml` installs:

```sh
cargo install --locked cargo-nextest@0.9.149 cargo-deny@0.20.2 \
  cargo-llvm-cov@0.9.1 cargo-mutants@27.1.0
```

## Every commit

- **Conventional Commits** subject: `feat(core): add event queue`,
  `fix(model): reject duplicate ids`, `docs: ...`, `test: ...`, `ci: ...`.
  The changelog is generated from them.
- **DCO sign-off**: commit with `git commit -s`. The `Signed-off-by:` line
  certifies the [Developer Certificate of Origin](https://developercertificate.org/).
- A commit that changes `crates/taktsim-core` also adds or changes a test, or
  names the covering test in a `Test: <name>` trailer.

## Every pull request

CI runs these gates; all must be green:

| Gate | What it checks |
| --- | --- |
| lint | `rustfmt`, `clippy` (pedantic, `-D warnings`, no `unwrap`/`expect`/`panic!` in library code, no wildcard arms on enums), `cargo-deny` (licenses, advisories, duplicates), crate rules (`forbid(unsafe_code)`, `deny(missing_docs)`) |
| test | unit, property, golden-trace and doc tests on Linux x86-64 and ARM64, and on `main` also on Windows x86-64; every test except the statistical ones |
| statistics | the statistical tests (A1 analytical suite, A2 coverage, A3 warm-up recovery), which run thousands of seeded experiments: once, in a release build on Linux x86-64; `ci/statistics-filter.sh` lists them |
| trace hashes | every golden-trace case has the same stream and file SHA-256 on every target the tests ran on (ADR-0021): two on a pull request, three on `main` |
| msrv | the workspace builds with the minimum supported Rust version |
| schemas | the JSON Schemas under `schemas/` are what the Rust types generate (regenerate with `cargo run -p taktsim-components --example schemas -- schemas`, `cargo run -p taktsim-cli -- describe > schemas/cli/describe.json`, `cargo run -p taktsim-cli -- schema checks > schemas/checks/1.json`, `cargo run -p taktsim-cli -- schema observations > schemas/observations/1.json` and `cargo run -p taktsim-cli -- schema layout > schemas/layout/1.0.json`, and commit them with the types) |
| coverage | ≥ 90 % lines overall, 100 % branches in `taktsim-core`; on Linux ARM64, whose machines are all alike, each test on one core, which is faster (`ci/one-core.sh`) |
| viewer | the page of `taktsim view`: TypeScript strict, Oxlint, Oxfmt, its tests with Vitest; fresh generated types; the built page in `crates/taktsim-cli/viewer/` is what `viewer/` builds; licences of its npm packages (`ci/npm-licenses.sh`) and known vulnerabilities in what ships |
| viewer pictures | the page with every reference model, 500 stations, light, German and on a phone against `viewer/pictures/`, drawn without a graphics card; draw calls, boxes, bytes and pixels of each, where a rise above 10 % fails; what the page reads in a recording against the engine; an edit of each model shows within 1 s, and the view and the moment stay |
| viewer on Windows | the same counts there, on `main` or with the label `all-targets`; not required |
| viewer pace | the time of the page's script against the base branch's page. Fails where it is over 10 % slower and by more than anybody notices: 0.1 ms per picture, 1 ms per jump, 100 ms of long tasks (ADR-0062 §6). On a small model only the second counts. Not required, as it measures time |
| docs | rustdoc without warnings; a code example on every public item; `compile_fail` examples fail with the stated error code |
| site | the documentation site builds with mdBook, every formula renders, and no link or anchor between its pages is broken (see "Working on the docs") |
| commits | Conventional Commits, DCO, core changes come with tests |
| gates | changes to lints, CI, toolchain or `deny.toml` carry the `gate-change` label and a reason in the description |
| benchmarks | instruction counts of `taktsim-bench` against the base branch; a rise above 10 % or an unlisted removed benchmark fails (ADR-0016) |
| mutants | mutation testing of changed core code; advisory until v1.0. Timeouts count as caught; known equivalent mutants are listed with reasons in `.cargo/mutants.toml` (adding one is a gate change) |

A pull request that changes only files no build or test reads (`docs/`,
`website/`, the top-level Markdown files, licences, the site and PR
workflows, the site's scripts in `ci/`) skips lint, test, statistics, msrv, coverage, docs, the viewer's
jobs, mutants and benchmarks; the `changes` job says why, and the skipped checks
count as passed. A pull request that changes only the viewer (`viewer/`, its
built page in `crates/taktsim-cli/viewer/`) or documents that tests read
(README.md, the spec, the Try it pages and others), with or without such
files, skips what they cannot affect: statistics, msrv, schemas, coverage, docs
and benchmarks. After the merge, `main` runs these too, except benchmarks,
which only pull requests have. Any other file runs them all, as do the colours
and fonts in `website/theme/`, which the viewer's page is built from. The lists
are in `ci/changes.sh`, their tests in `ci/changes-test.sh`.

**Windows.** Its tests run on `main` after the merge, not on the pull request,
whose checks for it pass at once and say so. If your change could behave
differently there (paths, files, processes, terminals, numerics), ask for the
label `all-targets`, then re-run all jobs: the tests then run on all three
targets before the merge. A failure on `main` opens the issue "CI failed on
main".

**macOS** is not supported, and no job runs there (ADR-0010). You can develop on
a Mac, but only the CI jobs count.

The site gate is the other way round: it builds only for a pull request
that changes `docs/`, `website/` or the site workflow. For any other it
reports at once that nothing was built, which counts as passed. The
decision is in `ci/site-changes.sh`, its tests in
`ci/site-changes-test.sh`.

Run the same checks locally before pushing:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo deny check
ci/check-crates.sh
ci/check-schemas.sh
# every test but the statistical ones, then those in release with the
# checks of a debug build, as CI splits them (a plain `cargo nextest run`
# runs both, the statistical ones slowly):
cargo nextest run --workspace --all-features \
  -E "$(ci/statistics-filter.sh --others)"
CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true \
  CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
  cargo nextest run $(ci/statistics-filter.sh --build) --all-features --release \
  -E "$(ci/statistics-filter.sh)"
cargo test --workspace --all-features --doc
# coverage (needs the pinned nightly from .github/workflows/ci.yml):
cargo +nightly-2026-10-24 llvm-cov nextest --workspace \
  --all-features --branch \
  --json --summary-only --output-path target/coverage.json \
  -E "$(ci/statistics-filter.sh --others)"
ci/coverage-gate.sh target/coverage.json
# compile_fail doc tests with their error codes checked (nightly only):
cargo +nightly-2026-10-24 test --workspace --all-features --doc
# The viewer (from viewer/; Node, version in .nvmrc):
npm ci --ignore-scripts
npm run check && npm test
npm run build                # commit crates/taktsim-cli/viewer if it changed
npm run pictures             # after cargo build -p taktsim-cli; viewer/README.md says how to accept a change
../ci/npm-licenses.sh
```

Never weaken a test, snapshot or gate to make CI pass. Every gate change
carries the `gate-change` label and a reason. Loosening a gate is its own PR;
tightening one (a new or stricter check) may come with the code it checks.

If your PR breaks one of the design principles, say so in its description and
explain why; the PR template asks.

## Fuzzing

`nightly.yml` feeds random input to the four targets in `fuzz/`: `loader`,
`expression`, `engine` and `trace`. A failure opens an issue, and the run keeps the
input as an artifact. To run it again (Linux, with a C++ compiler):

```sh
cargo install --locked cargo-fuzz@0.13.2
cargo +nightly-2026-10-24 fuzz run --sanitizer none loader path/to/input
```

A fix adds an ordinary test with that input.

## Working on the docs

The documentation site is built with [mdBook](https://rust-lang.github.io/mdBook/)
from the Markdown files in `docs/`; `website/` holds only its configuration,
styles and scripts. The pages and their order are listed in
`docs/SUMMARY.md`; a page missing from it is not published.

Install the tools once, in the versions `.github/workflows/site.yml` uses:

```sh
cargo install --locked mdbook@0.5.4 mdbook-mermaid@0.17.1 mdbook-katex@0.10.0 lychee@0.24.2
mdbook-mermaid install website   # writes the Mermaid scripts, not committed
```

Preview with live reload at <http://localhost:3000>, or build and check the
links as CI does:

```sh
mdbook serve website --open
mdbook build website
lychee --offline --include-fragments --exclude-path website/book/404.html website/book
```

Link between pages with relative paths to the `.md` files, and to a folder
(`adr/`) rather than its `README.md`. A broken link or anchor fails the
build. The site is deployed to GitHub Pages on every push to `main` that
changes it.

The site also has one page that plays a line,
<https://taktsim.github.io/taktsim/play/toaster-line.html>, the
link of the README's picture. `ci/playable-line.sh` writes it into the built
site with the released taktsim that `website/playable-line.sha256` names
(Linux x86-64 only, with `gh` signed in). You need it only to look at that page.

Write formulas in LaTeX: `$c_s$` inline, `$$...$$` on a line of its own for
a block. mdbook-katex renders them to HTML when the site is built, so a
page loads no math script; a formula that does not render fails CI. A
literal dollar sign outside code needs a backslash (`\$`). KaTeX's
stylesheet and fonts are served from `website/theme/`, in the version
mdbook-katex bundles; update them together with mdbook-katex.

The concept pages (`docs/concepts/`) never contain a typed-in number: each
page has a script in `docs/concepts/scripts/` (Python 3.13+, standard library
only) that writes its tables, figures and data files, which the pages
include. CI does not run these scripts, so the check is yours: after
changing a script, `svgkit.py`, `linesim.py`, `website/theme/tokens.json` or
`website/components/sim.js`, regenerate everything (about two minutes), run
the tests of the in-browser simulator (Node, version in `.nvmrc`), which
check that it agrees with the scripts, and commit what changed. Running
`build_all.py` again must leave `git status` clean.

```sh
python3 docs/concepts/scripts/build_all.py
node --test website/components/sim.test.js
git status --short docs website   # empty once everything is committed
```

`website/components/sim.js` is a port of `docs/concepts/scripts/linesim.py`:
change both together.

## Golden traces

Golden-trace tests (ADR-0021) run a model, check that its trace replays,
and compare a text snapshot, with the SHA-256 of every record, against
`tests/snapshots/*.snap`. A snapshot changes only with an intended engine
or model change, and the commit says why. To add a case, call
`taktsim_trace::golden::record` (feature `golden`) in a test and pass the
result to `insta::assert_snapshot!`; write a new or changed snapshot with
`INSTA_UPDATE=always cargo nextest run -p <crate> --all-features`, then
read the diff before committing it. CI also collects every case's hashes
from every target (`TAKTSIM_TRACE_HASHES`) and fails if one differs;
`ci/trace-memory.sh` measures the memory of a 10 M event trace (Linux).

## Benchmarks

- **Wall-clock, locally (any OS):**
  `cargo bench -p taktsim-bench --bench 'wall_*'`. Compare two states of
  your code with `-- --save-baseline before` on the first and
  `-- --baseline before` on the second. Use it to tune; do not cite the
  numbers as evidence (ADR-0010).
- **Instruction counts, locally (Linux with Valgrind only):** install the
  runner once,
  `cargo install --locked gungraun-runner --version "$(ci/bench-runner-version.sh)"`,
  then on each of two commits run `ci/bench-run.sh target/ic-before` and
  `ci/bench-run.sh target/ic-after`, and compare with
  `ci/bench-compare.sh --removed ci/bench-removed.txt --accepted ci/bench-accepted.txt --accepted-base <(git show origin/main:ci/bench-accepted.txt) target/ic-before target/ic-after`.
  On other systems, rely on the CI job. The gate's own tests run
  anywhere with bash and jq: `ci/bench-test.sh`.
- **In CI:** the `bench` workflow runs on every pull request that can
  change an instruction count (see "Every pull request"). Its job
  summary has the table; a regression above 10 % (or above the limit of
  an accepted entry the pull request adds) or an unlisted removal fails
  the check. The `instruction-counts` artifact has every `summary.json`.
- **A benchmark that measured nothing** fails too (issue #91): a head
  count of 0 always, and a fall of more than 50 % unless an entry accepts
  it (below). A count of 0 means Callgrind counted no instruction of the
  benchmark function, usually because Valgrind read no symbols of the
  benchmark executable; a broken measurement looks like a large
  improvement, which is why big falls are checked too. To find out, run
  the benchmark under Callgrind (above) and look in the
  `callgrind.*.log` beside its `summary.json` (in the directory given to
  `ci/bench-run.sh`), or run `valgrind -v --tool=none <bench executable> --list` and check
  that it says `Reading syms from` the executable. Valgrind 3.22, the
  one CI installs, skips that for an executable whose two writable
  segments are contiguous; `crates/taktsim-bench/build.rs` links the
  benchmarks without RELRO on Linux so that cannot happen. A base count
  of 0 is no valid base: the benchmark fails as `no valid base`,
  whatever the head measures, and no entry accepts it; fix the base, or
  land the fix that makes it measure.
- **Adding a benchmark** (no workflow change; `crates/taktsim-bench` is a
  gate path, so the pull request needs the `gate-change` label):
  1. Add the workload to `crates/taktsim-bench/src/` (fixed inputs and
     seed, results folded into one value, a doc example) and test it in
     `tests/workloads.rs`, with expected values from theory or by hand.
  2. Add a `#[library_benchmark]` to `benches/instructions_<area>.rs`, or a
     new file of that name, inside its private `benchmarks` module; put
     setup in a `setup` function so it is not counted, return the inputs
     with the result to `teardown = support::check`, and use
     `support::built` in setup, so a failing input stops the run instead
     of measuring less work.
  3. Add the same workload to `benches/wall_<area>.rs`.
  4. Register a new file in `crates/taktsim-bench/Cargo.toml` as
     `[[bench]] name = "…" harness = false`.

  A renamed benchmark (file, group, function or id) shows up as one
  removed and one new benchmark: add the old name to
  `ci/bench-removed.txt`, and rename in a pull request of its own,
  without code changes, since the renamed one is not compared there.
  Renaming every benchmark at once fails (nothing compared); do it in two
  steps.
- **Accepting an intended regression** (ADR-0016, owner's answer 1): a
  change that is meant to cost instructions, such as a new invariant
  check, is never merged past a failing check. Instead the pull request
  that makes the change adds one line per affected benchmark to
  `ci/bench-accepted.txt`:

  ```text
  instructions_random::stream::next_u64::draws +25% every draw now checks the stream's position (ADR-0007)
  ```

  1. Open the pull request without an entry and read the failing
     benchmarks and their change in the job summary.
  2. Add an entry per failing benchmark: its name exactly as the table
     shows it (no patterns), the most it may rise as `+N%` (a whole number
     from 11 to 1000; the measured change rounded up, plus a little), and
     the reason. Delete any entry already in the file: it is stale, from
     an earlier pull request, and a pull request that changes the file
     must not keep one.
  3. Add the `gate-change` label and say in the description why the cost
     is intended; the independent review judges the entry, and the
     milestone summary names it. The gate itself stays as strict, so this
     is not loosening.

  The table then shows the benchmark as `accepted (limit +N %)`, with the
  reason below it. An entry applies only in the pull request that adds it
  (the gate compares the file with the base's copy), so once merged it
  never covers a later regression. The check fails if an entry is
  malformed, repeats a benchmark, names one that the base and the head do
  not both measure, is not needed (the benchmark rose by 10 % or less), or
  is exceeded. A pull request that changes the gate's scripts is judged by
  the base's, so the first one able to accept a regression is the one
  after the pull request that introduced the file.

  A real fall of more than 50 % (an optimisation that removes most of
  the work) is accepted the same way, with `-N%`, N a whole number from
  51 to 99, after you have confirmed that the benchmark still measures
  its work (for example, its workload test in `tests/workloads.rs` still
  checks the same result):

  ```text
  instructions_queue::hold_model::hold::n10000 -60% the queue no longer sorts on every push
  ```

  It shows as `accepted (limit -N %)`; the same rules apply (new entries
  only, needed, not exceeded). A `+` entry does not accept a fall, nor a
  `-` entry a rise, and no entry accepts a count of 0.

## Decisions

Larger choices are recorded as [ADRs](docs/adr/). Propose one in a PR with
status `proposed`. An engineering decision is accepted by an independent
review when that PR merges; a decision on a matter the project owner keeps
(name, license, money, anything public, audience and scope, the design
principles, loosening a gate, large dependencies) needs the owner's explicit
answer. See [docs/adr/README.md](docs/adr/README.md).

## License

Contributions are dual licensed under MIT OR Apache-2.0, without additional
terms (see [README](README.md#license)).
