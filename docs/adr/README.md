# Architecture decision records

One file per decision, numbered in order of creation. Status is one of
`proposed`, `accepted`, `superseded by ADR-NNNN`, `rejected`. Who accepts an
ADR follows `CLAUDE.md`, "Roles" (owner, 2026-12-05):

- An engineering decision is accepted **by review**: an agent that did not
  write it reviews it, and it is accepted when the pull request that proposes
  it merges. Status while open: `proposed (accepted by review when the Mn
  pull request merges)`.
- A decision on a matter the owner keeps (name, license, money, anything
  public, audience and scope, the design principles, loosening a gate, large
  dependencies, the working rules) needs **the owner's explicit answer**.
  Status while open: `proposed (needs the owner's explicit acceptance)`.

An ADR that changes the spec or an accepted ADR names each amendment and
writes it where it belongs when it is accepted. The status line is updated in
a later commit, never before it is accepted. The owner may reopen any
accepted ADR. ADRs up to ADR-0024 were accepted under the earlier rule, by
the owner.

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

Open decisions from spec §15 that do **not** block v0.1, to be written
before the tier that needs them: async boundary (v0.2), viewer rendering
stack (v0.2), optimizers (v0.3), benchmark data (v0.3), parameter library
(v0.3).

## Template

```markdown
# ADR-NNNN: Title

- Status: proposed (accepted by review when the Mn pull request merges)
- Date: YYYY-MM-DD
- Blocks: milestone(s)

## Context
## Options
## Trade-offs
## Recommendation
## Consequences
## Questions for the owner
```
