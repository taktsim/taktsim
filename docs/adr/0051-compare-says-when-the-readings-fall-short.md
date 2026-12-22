# ADR-0051: `compare` says when the readings fall short of the time compared

- Status: accepted (2026-12-21, PR #186), by review; condensed 2026-12-21
- Changed since, from v0.3, by ADR-0052 (§4, §5 and §7: what is left out instead of assumed)
- Full text, with the options, the cases worked through and the tests:
  `git show 33f4d47:docs/adr/0051-compare-says-when-the-readings-fall-short.md`

Code and other records cite the section numbers and the labels R1 and W3, so they stay as
they were.

## Context

Doing the Try it, the owner saved only the four sample lines of `week.csv`: three readings in
the first three minutes of Monday. `compare` answered "does not match on 3 of 7 values" with
full confidence. It had followed ADR-0036 §5: within a period that has rows, no event means
none happened, and a held value holds to the window's end. So 7 h 58 min of silence were read
as no parts made. Nothing in the output said so.

## Decision

### 1. The facts

All times in whole nanoseconds, so every comparison is exact.

- **The readings:** every row with a plausible value of an entity and signal that some check
  names, wherever it lies in time. Rows of other signals, without a value, or with an
  ambiguous local time are not readings.
- **The compared time:** the union, counted once, of the windows of each `events` or `held`
  check in the periods where its value is defined. Only these two kinds read time without
  rows; the others already leave a period undefined when their readings do not cover it. A
  period left out holds no time here.
- **Before the first, after the last:** the compared time before the first and after the last
  reading.
- **Between:** the longest compared time between two readings that follow each other; 0 with
  fewer than two.

Silence is measured in compared time, so nights, breaks between shifts and weekends between
periods do not count.

### 2. When it speaks

**Exactly when the compared time before the first reading, or after the last, is longer than
the longest compared time between two readings** (W3, over the readings of all checks
together, R1). Equal is silent. A single reading shows no silence, so any compared time
around it is said. With no compared time nothing is said.

### 3. The warning, `compare.beyond_readings`

At most one per comparison, after the other warnings, on stderr with `--format json` and in
the document's `warnings`. Its `path` is `observations`. The optional field **`coverage`** of
the diagnostic line gives every fact as a field; durations are seconds as numbers, instants
RFC 3339 in the start's offset.

| Field | Meaning |
| --- | --- |
| `readings` | how many readings |
| `first`, `last` | the first and the last reading's instant |
| `time_compared` | the compared time |
| `before_first`, `after_last` | the compared time before the first and after the last reading |
| `longest_between` | the longest compared time between two readings that follow each other |
| `periods_compared` | how many periods or shifts are compared |
| `periods_without_readings` | the compared periods, by number, with no reading of any checked signal: left out (`no_rows`) |
| `periods_left_out` | from v0.3 (ADR-0052 §2): the periods, by number, left out because the readings stop, or start, in the middle of them |
| `checks_affected` | the checks whose compared time reaches beyond the readings: `index`, `metric`, `data` |
| `wanted` | the time readings of those checks' data would have to span: `from` the first compared period's start, `to` the last one's end |

### 4. The text

`compare`'s view says it once, right after the answer and before the table, in plain words:
where the readings run, the time compared, how many periods have no readings, how much of the
rest lies beyond the readings, and what was read there, per check (no parts counted, a state
kept as last read) or, from v0.3, which periods are left out for it (ADR-0052 §2). The notes
do not repeat it; `--details` keeps the warning's message.

### 5. What does not change

This warning alone changed no verdict, value, count or format (ADR-0052 §2 did, from v0.3),
and a comparison that does not trigger it is as it was. What is left out, and why, stays ADR-0036 §5's.

### 6. The cases

- A weekend stop compared day by day: Saturday and Sunday are left out, nothing is said. Inside
  one long period it is said only when the file ends at Friday's stop: the file cannot tell a
  stopped line from an export that ended.
- Nights off on a calendar are not compared time, so they are no silence.
- A quiet signal beside a busy one is never called short. Alone, its edges are compared with
  its own silences.
- The full `week.csv` and every documented example say nothing.

### 7. Limits, stated

- A hole in the middle is a silence between readings. It is taken at its word, and it can hide
  a short cut at the end.
- One signal's outage beside others that go on is not seen (R1).
- A quiet signal alone whose last silence is by chance its longest is said. The statement is
  then still true.
- **The blind spot: readings that are sparse everywhere.** The rule asks whether the readings
  stop short, not whether there are too few. A missing warning does not mean the data cover
  the time compared. Until v0.3, three cases misled: two readings far apart, one reading a day,
  and a long breakdown that hides a cut. The first two are now too few readings (ADR-0052 §2);
  the third still misleads, and a test named `blind_spot_…` pins it.

## Not decided here

*Decided by ADR-0052 §2, from v0.3:* a period with an edge more than twice the longest
silence is left out, so the text of §4 says that instead of what was read there; fewer than
10 readings are too few, which ends the first two blind spots of §7. When the warning
speaks (§2) and its fields (§3) stay.

## Consequences

`Diagnostic` gains the public field `coverage`, and `taktsim_run` exports `Coverage`,
`CoverageCheck` and `CoverageWanted`. Code that builds a `Diagnostic` with a struct literal
must add the field: a breaking change of the Rust API, so it ships in a minor version, 0.3.0.
`Fields::describe_key` gives a key its description in a generated schema.

## Rejected

| Rejected | Because |
| --- | --- |
| Speaking whenever any time lies beyond the readings (W1) | the full week ends 41 s early; noise teaches readers to skip the line |
| A fixed share of the compared time, such as 1 % (W2) | a number with no reason but taste, and a sparse signal trips it in every file |
| Each check's own signal (R2) | calls a quiet signal short whenever its last silence is its longest |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The warning type `compare.beyond_readings` | a breaking change of the CLI (ADR-0019 item 3) |
| `coverage`, its keys, units and meaning | a published format changed |
| The rule of §1 and §2 | the warning appears or vanishes for the same files |
| The Rust names under "Consequences" | a breaking change of the Rust API |

The sentence of the text view is text, and may change (ADR-0049).
