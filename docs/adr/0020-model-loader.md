# ADR-0020: Model loader: parsing, decoding, component entries, canonical hashing and schema

- Status: accepted (2026-11-05, PRs #23 and #24), by the owner; condensed 2026-12-21
- Changed since by ADR-0021 (`sha2`), ADR-0022 (§8, §11), ADR-0023 (`control`, edges), ADR-0026
  (`steady_state`), ADR-0036 (`experiment.start`), ADR-0037 (`shifts`,
  `experiment.offset_changes`), ADR-0038 (overrides), ADR-0054 (`materials`, `products`),
  ADR-0056 (`orders`), ADR-0073 (§8, what stays out of the system hash), ADR-0074
  (`exceptions`), ADR-0076 (`fill`) and ADR-0077 (`recorded`); the text below is what holds now
- Full text, with the options and the questions as asked:
  `git show c6c70f4:docs/adr/0020-model-loader.md`

Code and other records cite the section numbers and answers, so they stay as they were.

## Context

ADR-0002 fixes the language of a model: a YAML 1.2 subset or JSON, strict decoding with source
locations, and a hash of its canonical JSON. This record settles how the loader does it. The
owner decided to keep shipped dependencies few (2026-10-27), so the model crate has no
serialization library.

## Decision

### 1. YAML parser: `saphyr-parser`

It gives the start and end of every event, so the loader detects duplicate keys and rejects
anchors itself. It is used in one file, `syntax/yaml.rs`, so it can be replaced there.

### 2. JSON has its own parser

A strict RFC 8259 parser that keeps locations and rejects duplicate keys.

### 3. The YAML subset, exactly

- One document; no anchors, aliases, tags or merge keys; text keys, each once; at most 64
  levels; a byte order mark is ignored.
- Numbers follow the JSON grammar. Integers lie within ±(2^53 − 1), so a seed does too.
- **A plain word that some YAML parser reads as a boolean, number or date is an error that says
  to quote it:** `yes`, `No`, `y`, `012`, `0x1F`, `.5`, `1_000`, `1:30`, `2026-10-26`.
- Everything else is text. Lines and columns count from 1, columns in characters.

### 4. Decoding and the normalized form: own code, no serde

The `Decode` trait collects **every** error with its path and location, not only the first.
`Encode` gives the normalized form as a `Json` value. A property test requires the canonical
form of every model to load back to itself.

### 5. One error type

`LoadErrors` lists every error in reading order. Each `LoadError` has a file, line, column,
field path such as `components[0].cycle_time.sigma`, a JSON pointer, and `found()`, `allowed()`
and, where one exists, `example()`. `is_io()` separates a file that cannot be read (exit 7) from
invalid input (exit 1). Checks across sections run only when every section decoded. An
override's file is `--set[i]`; overrides apply to the parsed tree before decoding (ADR-0038 §7).

### 6. Component entries

One flat mapping: `{id: cut, type: Machine, cycle_time: 42s}`.

- An `id` has the form `[A-Za-z_][A-Za-z0-9_]*(-[A-Za-z0-9_]+)*` and is unique ignoring case.
- **Reserved keys:** `id`, `type`, `description` and every key starting with `x-` belong to the
  entry, never to a type. The last two are still rejected today, and can be accepted later.
- A type implements `ComponentParams`; the loader takes a `Catalog` of types and observables
  from its caller and registers none itself.
- A type leaves an absent optional parameter out of the normalized form. So adding one later
  moves no existing hash.

### 7. Normalization

- Quantities in canonical text: `0.5h` is `30min`, a rate is in `parts/s`. A constant is the bare
  duration; there is no `{dist: constant}`.
- A flow chain becomes edges `{from: [ids], to: [ids]}`. The order of edges, ids and components
  is kept, because it has a meaning.
- Observables are in the expression language's canonical text. `include:` is resolved and left
  out, as are absent and empty optional sections.
- The normalized form is itself a valid model with the same hash.

### 8. Canonical JSON and the hash

**JCS** (RFC 8785) is own code, with ECMAScript's rule for ties between shortest numbers.
SHA-256 comes from `sha2` (ADR-0021).

| | Model hash | System hash |
| --- | --- | --- |
| Answers | is this exactly the run I can redo? | is this the same system? |
| Covers | the whole normalized model | `format`, `components`, `flow`, `control`, `shifts`, `materials`, `products` (`SYSTEM_SECTIONS`) |
| Used by | run ids, provenance, traces, replay | calibration certificates, from v0.6 |

The system hash covers what the system is. `model`, `experiment` and `observe` are what is
asked of it. `control`, `shifts`, `materials` and `products` are left out when absent. A setting of the method, such as
a step size, is not a component parameter, so it never changes the system hash. Neither do
`orders`, `exceptions`, `fill` and, with M51, `recorded`, which change every week (ADR-0056 §1, ADR-0074 §1,
ADR-0076 §1, ADR-0077 §1).
**What holds for one date or one run only goes into a top-level section outside `SYSTEM_SECTIONS`, as
these did,** so that a new week does not end a calibration certificate. `holidays` stay in the
calendar, and so in the system hash (ADR-0073 §6).

### 9. `include:`

- In the model file only. An included file holds `components`, `flow` or `observe`, no further
  includes, and its entries come first.
- A path is relative, uses `/`, letters, digits, `.`, `_` and `-`, without `..`, and is listed once
  ignoring case. An optional `sha256` pins the content.
- Both hashes cover the content, not the file names.
- `orders: {from: week-10.csv}` names a CSV file by the same rules, and its rows take the place of
  the list (ADR-0056 §1).

### 10. Document details settled here

- **Required:** `format: "1.0"`, `model.name`, `experiment.type`, `experiment.horizon`, and at
  least one entry in `components` and `flow`.
- `experiment.warm_up` is required for `steady_state` and refused otherwise (ADR-0026 §2).
- **Optional:** `model.time_unit`, `model.seed`, `experiment.precision` (above 0 % to 100 %),
  `experiment.start`, `experiment.offset_changes`, `observe`, `include`, `shifts`, `control`,
  `materials`, `products` (ADR-0054 §1), `orders` (ADR-0056 §1). A model with a calendar or with
  orders needs `experiment.start`.
- An edge from a component to itself, or one declared twice, is an error.
- Another `format` version stops decoding with that one error.
- **A share is written with its unit, `2%`.** A bare `0.02` is `BareShare`, with the fix `2%`; above 1 only the sign is missing: `5` gets `5%`.

### 11. JSON Schema

- Generated by own code, not `schemars`: each type states its schema beside its decoder, and a
  mapping's schema comes from running its reader in a describing mode, so the two cannot drift.
- `schemas/model/1.0.json`, one file per format version, checked for freshness in CI. No `$id`.
- `null` is never valid. A contract test checks every documented example and the malformed
  corpus with its own small checker.
- **Envelope and model apart** (owner, 2026-11-04): `format`, `model`, `experiment` and `include`
  are shared by every engine, and their definitions depend on no catalog. `flow` and `observe`
  belong to the queue engine, `components` to the package.

## Owner's answers (2026-10-27)

| Answer | |
| --- | --- |
| 1 | No implicit components: `source` and `sink` are declared like any other |
| 2 | Every example in the spec is labelled with the version it works in |
| 3 | A constant normalizes to the bare duration (§7) |
| 4 | The strict rule on ambiguous plain values stays (§3) |
| 5 | Ids are unique ignoring case; the error names both places (`CaseClash`) |
| 6 | `include:` as in §9 |
| 7 | Required fields as in §10 |
| 8 | `model.time_unit` is only the unit results are reported in; a bare number never takes it |
| 9 | No `$id` for the schemas yet |
| 10 | Shares carry a unit, `2%` |
| 11 | MIT-0 is not added to the licence allow-list, so no schema validator crate |

On 2026-11-04 the owner added the two hashes ("two seals") and the reserved keys.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| `saphyr-parser` | `yaml-rust2`, serde-based parsers | start positions only, or none |
| Own decoder | serde | stops at the first error and loses locations |
| Own canonical JSON | a crate | none states the rule for ties, and exact bytes are the point |
| Own schema generator | `schemars` | more dependencies, and a second source beside the decoder |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The subset, the entry format, reserved keys, `include:` | a model format change; relaxing a refusal is free |
| Normalization and canonical JSON | every hash and run id |
| What the system hash covers | every calibration certificate |
| Error paths and their form | scripts and agents that read them |
