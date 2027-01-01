# ADR-0017: CSV adapter and the observation table

- Status: accepted (2026-10-26, PR #8), by the owner; condensed 2026-12-21
- Changed since by ADR-0036 (the time types moved to `taktsim_units::instant`; answer 3), ADR-0037
  (answer 3; times without an offset), ADR-0050 (version numbers) and ADR-0075 ("Not now"); the text
  below is what holds now
- Full text, with the options and measurements:
  `git show c6c70f4:docs/adr/0017-csv-adapter-and-observation-table.md`

Code and other records cite the headings and answers, so they keep their names.

## Context

Spec §8: every adapter converts outside data into one table, `timestamp`, `entity`, `signal`,
`value`, `unit`, in UTC with the source's offset kept, so that nothing after it depends on where
the data came from.

## Decision

**No new dependencies.** An own strict CSV reader and writer and an own RFC 3339 parser. The `csv`
crate accepts malformed quotes silently, and one such case turns a value into another number.

### Observation table (`taktsim_adapters::observation`)

- One vector per column, names in a sorted dictionary. Rows are sorted by time, entity and signal;
  equal rows keep their order. So the order of an export does not matter.
- `Timestamp`: nanoseconds since 1970 in UTC, as `i64`, a type apart from `SimTime`.
- **An offset per row**, known or unknown (`-00:00`), because one export can span a clock change.
- `Name`: 1 to 256 bytes, no control characters, no spaces at the ends.
- `Measurement`: a finite value with a unit that `taktsim-units` knows, or `1` for codes and
  flags. `to_quantity` is the one conversion.
- **Implausible** means exactly that `to_quantity` fails: a negative duration or count, a count
  that is not whole, a value too large.

### CSV import (`csv::read_observations`)

- RFC 4180, strict, UTF-8. A stray or unclosed quote is an error. The header names exactly the
  five columns, in any order.
- Times are RFC 3339, to the nanosecond. A leap second is refused.
- **A time without an offset is refused by default.** The caller may state one fixed offset, or
  read it in the run's local time (ADR-0037 §10).
- An empty value is *missing*: flagged, not in the table. An implausible value is flagged and stays.
- Errors name row, column, what was found, what is allowed and an example, up to 100 of them. The
  row is the line an editor shows. Text from the file is escaped, so it cannot reach the terminal
  as control codes.
- A row over 64 KiB stops the reading. If reading stopped early, the result says why.

### CSV export (`csv::write_observations`, `csv::CsvWriter`)

For taktsim's own tests, hidden from the published interface; users have no CSV export yet
(ADR-0036 §12). The same bytes on every platform. Exporting and importing gives an equal table, offsets included.

## Owner's answers (2026-10-26)

1. A stored table may have a sixth column for the offset.
2. `1` stays the unit of plain numbers.
3. Time-zone names come with the adapters that need them, on the owner's word for the dependency.
   `compare` and shift calendars work with offsets (ADR-0036 §13, ADR-0037 §3).

## Not now

Judging a signal's meaning: counters that fall, gaps, duplicates, stuck values. The reader keeps them
as they are; `check-data` reports them (ADR-0075).

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The five columns, the units and strict reading | files that load today; accepting more is free |
| Sorting, and one offset per row | what every comparison reads |
