# Architecture decision records

One file per decision, numbered in order of creation. Status is one of
`proposed`, `accepted`, `superseded by ADR-NNNN`, `rejected`. Who accepts an
ADR, and how the pull request that proposes it records the outcome, is in
`CLAUDE.md`, "Sources of truth": engineering decisions by review, the owner's
matters by the owner. ADRs up to ADR-0024 were accepted under an earlier rule,
by the owner.

A spec item marked *default* is used as-is only once an ADR accepts it.
Every number marked *initial target* is confirmed or revised in an ADR with
measurements.

## Index

| ADR | Title | Status | Blocks |
| --- | --- | --- | --- |
| [0001](0001-event-queue.md) | Event queue and simulation time | accepted | M1, M2 |
| [0002](0002-model-language.md) | Model language and canonical hashing | accepted | M4 |
| [0003](0003-distribution-syntax.md) | Distribution syntax | accepted | M4 |
| [0004](0004-trace-storage.md) | Trace storage | accepted | M3 |
| [0005](0005-python-api-shape.md) | Python API shape | accepted | M12 |
| [0006](0006-license-and-contributions.md) | License and contributor agreement | accepted | M0 |
| [0007](0007-initial-targets-v0.1.md) | Initial targets and gate levels for v0.1 | accepted | M0, M13 |
| [0008](0008-project-name.md) | Project name | accepted | M0 |
| [0009](0009-expression-language.md) | Expression language | accepted | M6 |
| [0010](0010-platforms-and-reference-hardware.md) | Supported platforms and reference hardware | accepted | M0, M2, M13 |
| [0011](0011-toolchain-and-ci-tooling.md) | Toolchain, MSRV and CI tooling | accepted | M0 |
| [0012](0012-units-implementation.md) | Units implementation | accepted | M1 |
| [0013](0013-random-streams-and-math.md) | Random streams and platform-independent math | accepted | M2 |
| [0014](0014-output-analysis.md) | Output analysis: t quantiles, replication control, time-weighted statistics, MSER-5 | accepted | M8, M9 |
| [0015](0015-expression-language-details.md) | Expression language details (amends ADR-0009) | accepted | M6 |
| [0016](0016-benchmarks-and-regression-gate.md) | Benchmarks and the instruction-count regression gate | accepted | M2 |
| [0017](0017-csv-adapter-and-observation-table.md) | CSV adapter and the observation table | accepted | M11 |
| [0018](0018-engine-architecture.md) | Engine architecture | accepted | M2b |
| [0019](0019-cli-agent-interface.md) | The CLI is the agent interface; no MCP server | accepted | M7, v0.2 |
| [0020](0020-model-loader.md) | Model loader: parsing, decoding, component entries, canonical hashing and schema | accepted | M4 |
| [0021](0021-trace-format-and-replay.md) | Trace format, message encoding and replay | accepted | M3 |
| [0022](0022-components-source-machine-buffer-sink.md) | Components: Source, Machine, Buffer, Sink | accepted | M5 |
| [0023](0023-routing-and-control.md) | Routing and control | accepted | M6 |
| [0024](0024-cli-validate-run-and-result-format.md) | CLI `validate` and `run`, the result document and the run store | accepted | M7 |
| [0025](0025-kpis-and-terminating-experiments.md) | KPIs and terminating experiments | accepted | M8 |
| [0026](0026-steady-state-experiments-and-warm-up.md) | Steady-state experiments and warm-up | accepted | M9 |
| [0027](0027-analytical-reference-suite.md) | Analytical reference suite | accepted | M10 |
| [0028](0028-a-limit-on-parts-alive.md) | A limit on parts alive | accepted | M13 |
| [0029](0029-a-conservation-check-at-fixed-cost.md) | A conservation check at fixed cost | accepted | M13 |
| [0030](0030-warm-up-detected-on-uncounted-runs.md) | Warm-up detected on runs that are not counted | accepted | M13 |
| [0031](0031-the-v0.1-release.md) | The v0.1 release | accepted | M13 |
| [0032](0032-publishing-from-github.md) | Publishing from GitHub | accepted | the v0.1.0 release |
| [0033](0033-reading-a-run.md) | Reading a run | accepted | M14 |
| [0034](0034-a-planned-order-of-variants.md) | A planned order of variants | accepted | M15c |
| [0035](0035-inspection-scrap-and-rework.md) | Inspection: scrap and rework | accepted | M17 |
| [0036](0036-comparing-a-run-with-measured-data.md) | Comparing a run with measured data | accepted | M15a |
| [0037](0037-shift-calendars.md) | Shift calendars | accepted | M16 |
| [0038](0038-comparing-two-runs-the-what-if.md) | Comparing two runs: the what-if | accepted | M15b |
| [0039](0039-oee-and-setup-share.md) | OEE and setup share | accepted | M18 |
| [0040](0040-performance-and-model-size-at-v0.2.md) | The engine's performance and model-size targets at v0.2 | accepted | M20 |
| [0041](0041-planned-stops-at-varying-times.md) | Planned stops at varying times | accepted | M16 |
| [0042](0042-compare-over-shifts-both-spreads-and-the-guards.md) | `compare` over shifts: both spreads, and the guards | accepted | M16 |
| [0043](0043-compare-over-shifts-a-floor-under-the-degrees-of-freedom.md) | `compare` over shifts: a floor under the degrees of freedom | accepted | M16 |
| [0044](0044-the-agent-tutorial-its-walk-through-and-the-cli-reference.md) | The agent tutorial, its walk-through and the CLI reference | accepted | M19 |
| [0045](0045-the-metrics-in-describe-and-a-type-schemas-defs.md) | The metrics in `describe`, and a type schema's `$defs` | accepted | reality check |
| [0046](0046-several-codes-for-one-state.md) | Several plant codes for the same states | accepted | reality check |
| [0047](0047-v0.2s-formats-made-consistent-before-release.md) | v0.2's formats made consistent before release | accepted | v0.2 release |
| [0048](0048-prebuilt-downloads-of-the-program.md) | Prebuilt downloads of the program | accepted | v0.2 release |
| [0049](0049-text-output-for-people.md) | Text output for people | accepted | M19a |
| [0050](0050-a-version-for-lines.md) | Versions for lines, for the viewer, and for people and stops, and the versions after them renumbered | accepted | v0.3 Lines |
| [0051](0051-compare-says-when-the-readings-fall-short.md) | `compare` says when the readings fall short of the time compared | accepted | Try it feedback |
| [0052](0052-an-agent-reads-less-and-guesses-less.md) | An agent reads less and guesses less | accepted | M21 |
| [0053](0053-repair-beside-the-line-and-rates-per-variant.md) | Repair beside the line, and inspection per variant | accepted | M22 |
| [0054](0054-materials-parts-lists-and-assembly.md) | Materials, parts lists and Assembly | accepted | M23a |
| [0055](0055-split-and-pieces-grouped-into-loads.md) | Split, and pieces grouped into loads | accepted | M23b |
| [0056](0056-order-lists-lateness-and-on-time-delivery.md) | Order lists, lateness and on-time delivery | accepted | M24, M27 |
| [0057](0057-a-paced-line.md) | A paced line | accepted | M25a |
| [0058](0058-a-changeover-a-line-makes-together.md) | A changeover a line makes together | accepted | M25b |
| [0059](0059-a-container-image.md) | A container image, published to GitHub's registry | accepted | after 0.3.0 |
| [0060](0060-packed-traces.md) | Packed traces | accepted | 0.4.0 |
| [0061](0061-where-the-viewer-calculates.md) | taktsim calculates, the viewer plays a recording | accepted | M29 |
| [0062](0062-what-draws-the-viewer.md) | What draws the viewer | accepted | M28 |
| [0063](0063-the-local-server-of-taktsim-view.md) | `taktsim view` serves one page, to this machine only | accepted | M30b |
| [0064](0064-view-focus.md) | `taktsim view focus` moves the page of a running `taktsim view`, and `view` shows stored runs | accepted | M32 |
| [0065](0065-the-layout-file.md) | Stations moved by hand are kept in a layout file beside the model | accepted | M30a |
| [0066](0066-shapes-of-ones-own.md) | Stations and units can have shapes of their own, from a file beside the model | accepted | M34 |
| [0067](0067-several-kinds-of-stop.md) | A station can have several kinds of stop, each with its own count, and results and `compare` know them by name | accepted | M35, M36 |
| [0068](0068-people-a-line-needs.md) | Groups of people do the tasks that a station waits for, the longest wait first | accepted | M36, M37 |
| [0069](0069-equipment-that-stations-share.md) | Stations share pallets, fixtures and grippers; a line that stands still for good because of them fails and says why | accepted | M37 |
| [0070](0070-one-value-at-several-settings.md) | `sweep` runs a model with one value at several settings and compares every two | accepted | M37 |
| [0071](0071-what-to-change-first.md) | `explain` tries one small step of each thing a plant can work on and says which brings most | accepted | M38 |
| [0072](0072-a-run-as-one-web-page.md) | `view --save` writes a run as one web page, for a phone or for somebody without taktsim | accepted | v0.5 |
| [0073](0073-fitting-a-model-to-measured-data.md) | Gauss-Newton steps fit a model's times to measured data; later periods judge it, and a certificate says so | accepted | M49 |
| [0074](0074-what-is-different-on-one-date.md) | `exceptions` say what is different on one date: other hours of a shift, a shift more or less, people who are missing; and an Operator can state a share of people missing by chance | accepted | M46 |
| [0075](0075-what-is-wrong-in-a-plants-data.md) | `check-data` names each fault in measured data with its row, and says how much of them can be used | accepted | M48 |
| [0076](0076-a-run-that-starts-with-units.md) | `fill` says which units are where when a run starts, and how much of its cycle each still needs; they count in the results and have no lead time | accepted | M47 |
| [0077](0077-what-each-stop-of-a-day-cost.md) | `stop-costs` plays a day again with the stops it had and without each of them; missing parts are judged by the ordinary days | accepted | M51 |
| [0078](0078-how-well-a-line-fits-in-the-viewer.md) | `view --fit` shows the values of `calibrate` or `compare` at the stations of the same line | accepted | M50 |

Open decisions from spec §15 that do **not** block v0.1, to be written
before the tier that needs them: async boundary (with the network adapters; roadmap,
"Later tiers"),
optimizers for `optimize` (v0.7), benchmark data, parameter library
(not placed in a version). (Amended by ADR-0050: Calibrate, v0.3 until
2026-12-20, v0.4 until 2026-12-22 and v0.5 until 2026-12-24, is v0.6.)

## Template

At most two pages, about 1,000 words (1,500 for a whole command or format). It says what holds
now: a later change rewrites the text and adds one line to the status, and Git keeps the old
wording. Measurements, test lists, review history and worked examples go in the pull request.
Each record condensed on 2026-12-21 names the commit that has its full first version.

```markdown
# ADR-NNNN: Title

- Status: proposed (accepted by review when its pull request merges)

## Context
What forced a decision, in a few sentences.

## Decision
### 1. One heading per decision, numbered, because code cites the numbers

## Rejected
| Instead of | Rejected | Because |

## Hard to reverse
| Decision | Reversing costs |
```
