# ADR-0045: The metrics in `describe`, and a type schema's `$defs`

- Status: accepted (2026-12-08, PR #147), by review; §4 amended and §5 new (2026-12-23, #181)
- Date: 2026-12-08
- Amends: ADR-0024 §10 (what `describe` carries; what `schema <type>` prints)
- Spec: §2 principles 1 (anything a person can do, an agent can do through the same
  interface) and 2 (typed end to end); ADR-0019 §1 (self-description); ADR-0024 §10 and
  §2 (open documents); ADR-0036 §3 (the metric of a check)
- Issues: #132 and #133, from the v0.2 reality check (`docs/reality-check-v0.2.md` §5,
  points 1 and 2)

## Why acceptance by review

`describe`'s document and `schema`'s output are public formats, and a format is an
engineering decision (CLAUDE.md, "Roles"). Each earlier addition to `taktsim-describe/1`
was written in an ADR (ADR-0033 §1, ADR-0038 §12), and so is this one.

## Context

In the reality check, an agent built a model and a checks file from `describe`, `schema`
and the errors alone. Two things cost it:

- `taktsim schema Machine` printed Machine's entry with the model schema's whole `$defs`,
  every other component's entry included through `$defs.Component.oneOf`. That was 41 KB,
  more than `schema model` itself.
- A check's `metric` is a free string. The agent learned the metric names from a run's
  `metrics`, and which ones `compare` can check from a `checks.not_comparable` error.

## Decision

1. **`describe` carries `metrics`**: a list with one entry per kind of metric a run may
   report, built from the registry by `taktsim_run::metric_kinds`, so no client holds it
   alone. First come the engine's counts (`created`, `delivered`, `scrapped`, `consumed`,
   then `items_alive`), then the catalog's KPIs in name order. Each entry has these keys:
   - `name`: the kind's name, e.g. `throughput`;
   - `forms`: how a run names a metric of the kind, with `<id>` standing for a
     component's id: `throughput(<id>)`; also `wip()` for the whole system where the KPI
     takes no component; `items_alive` as it is. A KPI that takes two or more components
     only would be written with that many `<id>` (and `, …` if it takes more), so no
     kind is listed without a form;
   - `takes`: the component types `<id>` may be, from the KPI's signature; empty for no
     restriction by type. A run reports a metric only where it applies: `created` for a
     component with an outlet or one that created items, `delivered` for one with an
     inlet or one that delivered, `scrapped` and `consumed` only where not 0, and a KPI
     for the components `takes` admits. The schema's description says so;
   - `unit`: the unit of its values, from the same table the result uses (`kpi_unit`);
   - `comparable`: whether a checks file may name it, from the same rule `compare` uses
     (`is_comparable`). A test pins the comparable names to what `checks.not_comparable`
     allows.
2. **`metrics` is required** in the describe document's schema, so a `taktsim-describe/1`
   document from an older build fails the new schema, as it did when `repeatable` was
   added (ADR-0038 §12). Readers are unaffected: the document stays open (ADR-0024 §2),
   and the format stays `taktsim-describe/1`.
3. **`schema checks` describes `metric`**: what it names, four examples (`throughput(sink)`,
   `state_shares(weld)`, `lead_time(sink)`, `wip()`), and a pointer to `describe`'s
   `metrics`. The checks format itself does not change.
4. **`schema <type>` keeps only the `$defs` it reaches**: the entries its `$ref`s name,
   directly or through each other. Each kept entry is the model schema's own, byte for
   byte, so a document valid against the old output is valid against the new one. Machine
   goes from 41 KB to 10 KB. A section of a model file, by its top-level key
   (`taktsim schema orders`), prints the same way; `format` and `model` have none.
5. **`meaning`** says of a metric what its name does not, where agents took a value for a
   mistake in their model: from when it counts, or over which time.

## Amendments

- ADR-0024 §10: the document also carries `metrics` (§1 here), and a component type
  prints its entry with only the `$defs` it reaches (§4 here). Both notes are written in
  §10.

## One-way doors

| Decision | Reversing costs |
| --- | --- |
| `metrics` and its keys `name`, `forms`, `takes`, `unit`, `meaning`, `comparable` | Renaming or removing one is a `taktsim-describe` version; agents read them |
| The `<id>` placeholder in `forms` | Changing it breaks readers that substitute it |
| The sections' names in `schema`, which are the model's own keys | A deprecation: agents and scripts call them |
| `schema <type>` prints only the `$defs` it reaches | Cheap: printed on demand, not committed |

## Tests

| Test | Crate |
| --- | --- |
| `describe_lists_the_metrics_a_run_reports` (each metric of a real run is of a listed kind, in a listed form and its unit) | `taktsim-cli/tests/contract.rs` |
| `the_comparable_kinds_are_what_a_checks_file_allows`, `every_kind_has_a_form` | `taktsim-run/src/metric_kinds.rs` |
| `describe_is_fresh`, `ci/check-schemas.sh` | `taktsim-cli/tests/contract.rs`, `ci/` |
| `every_listed_schema_name_gives_a_schema` (each type schema holds no `Component` entry, every reference resolves to the model's entry, every kept entry is reached) | `taktsim-run/tests/result.rs` |
