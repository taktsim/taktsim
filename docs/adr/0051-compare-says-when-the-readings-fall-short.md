# ADR-0051: `compare` says when the readings fall short of the time compared

- Status: accepted (2026-12-21, PR #186), by review; §4, §5 and §7 amended by ADR-0052 (what is
  left out instead of assumed)
- Date: 2026-12-20
- Blocks: nothing; it answers the owner's Try it of v0.2.0 (step 4, four lines of the week)
- Amends: ADR-0036 §5 ("Periods without data": what a period with rows reads beyond its
  readings is stated) and §8 (`warnings` gains `compare.beyond_readings`); ADR-0049 §10
  (`compare`'s view says it once, after the answer)
- Spec: §2 principles 2 (typed end to end) and 4 (a result without an accuracy statement
  is not a result); §5 (the `compare` row); ADR-0036 §5, §8, §9; ADR-0047 (a format's
  version changes only on a breaking change); ADR-0049 §3, §6, §10
- Issues: #181 item 4 (what to do next only inside strings)

## Why acceptance by review

What `compare` reports is an engineering decision (CLAUDE.md, "Roles"). It is a pure
addition: no verdict, value, count or existing field changes, and the comparison
document stays `taktsim-comparison/1`. It still has one-way doors (a warning type, a
field of every diagnostic line, three public Rust types), so it is recorded here and
gets a thorough review.

## Context

Doing the Try it (step 4), the owner saved only the four sample lines the page shows of
`week.csv`: the header and three readings, all in the first three minutes of Monday
2 March 2026 from 06:00 (`Weld` state 3, `Weld` state 1, one good part of `Line 1`). The
checks compare five periods of 8 h, one a day. `compare` answered with full confidence:

```text
The model does not match the data on 3 of 7 values, and 1 could not be checked.

Doesn't match
  sink   parts per hour              model 54           measured 0.12
  weld   working                     model 68 %         measured >99 %
  weld   waiting for parts           model 24 %         measured <1 %
...
```

Every rule it followed is ADR-0036 §5's, and honest: a period without a row of any
checked signal is undefined (`no_rows`), so Tuesday to Friday were left out; within a
period with rows, "the checks file's declaration is taken at its word: no event means
none happened, and a held value holds to the window's end". So the 7 h 58 min of
Monday after 06:02 were read as no parts made and the welder working. Nothing in the
output said that the data cover three minutes of the forty hours compared. The JSON
listed periods 1 to 4 as `no_rows` per value; the text said nothing at all.

Principle 4 asks for the accuracy statement with the result. The verdicts here have an
interval from the model's spread, but the measured side rests on an assumption the
reader cannot see: that silence is a fact. That is the statement missing.

What the program knows exactly, from the file and the checks: each reading's instant;
the windows it compares (ADR-0036 §5, ADR-0037 §10), and in which of them each value is
defined; and so how much of the compared time lies before the first reading, after the
last, and between two readings that follow each other. It does not know why a stretch
has no reading: the line stopped, the signal had nothing to say, or the export ended.

## Options

**Who speaks.** The rule reads time without rows for two kinds only: `events` (no row
means nothing happened) and `held` (a value holds until the next row). `counter` needs a
reading at each bound, `interval_counts` intervals that tile the window, `reported` one
row per window (ADR-0036 §5, ADR-0039 §10); each already leaves a period undefined when
its readings do not cover it. So only the time read by `events` and `held` checks can lie
beyond the readings.

**Which readings.** (R1) Every reading of the file's checked data together, or (R2) each
check's own signal. R2 catches an export where one signal broke and the others ran on;
but it calls a quiet signal short whenever its last silence happens to be its longest,
which, for a signal with a handful of events, is often. R1 never calls a quiet signal
short while any other checked signal shows the export running, and the owner's case is
the file's end, which R1 sees.

**When it speaks.** With the compared time beyond the readings `b` (before the first,
after the last) and the longest compared time between two readings that follow each
other `g`:

- (W1) whenever `b > 0`. The full `week.csv` ends 41 s before Friday's 14:00 (its last
  part), so every real file would trip it; noise teaches readers to skip the line.
- (W2) when `b` exceeds a fixed share of the compared time, such as 1 %. The number has
  no reason but taste, and a sparse signal (a state that changes every 20 minutes)
  trips it at the end of every file.
- (W3) when `b > g`: an edge longer than every silence inside the readings. No number to
  tune: the file itself says how long it is silent while it is recorded, and an edge no
  longer than that is the same reading as inside it; a longer one is a stretch the file
  does not vouch for.

## Trade-offs

| Case | W1 | W2 (1 %) | W3 |
| --- | --- | --- | --- |
| Four lines of the week (§ Context) | said | said | said |
| The whole week (41 s after the last part; up to 10 min between rows) | said, wrongly | silent | silent |
| An export cut 3 h before the end of an 8 h shift | said | said | said |
| A state-only file whose last change is 20 min before the end | said | said | silent if it changes less often anywhere else |
| A quiet signal beside a busy one (R1) | said | said | silent |
| A quiet signal alone, its edges no longer than its own gaps | said | said | silent |
| Readings sparse everywhere: two rows, Monday 06:00 and Friday 13:59 | said (41 s after the last), as on the whole week | silent | silent (a blind spot, §7) |
| One state row at 06:00 each day, five periods | said | said | silent: the edge equals the longest gap (a blind spot, §7) |
| A breakdown of 4 h 30 min without a row, and the file cut 3 h short on Friday | said | said | silent: the breakdown is the longest gap (a blind spot, §7) |

**R1 with W3.** W1 speaks on the two rows only for their last 41 s, as it does on the whole week,
and W2 shares W3's blind spot on sparse readings, so none of the three answers "are
there enough readings"; W3 answers its own question without a tuned number.

## Decision

### 1. The facts

For a comparison, with every time in whole nanoseconds, so every comparison is exact:

- **The readings**: every row with a plausible value (ADR-0017) of an entity and signal
  some check names, wherever it lies: before, between or after the periods too. Rows of
  other signals, without a value, or with an ambiguous local time are not readings.
- **The compared time**: the union, counted once, of each `events` or `held` check's
  windows (its metric's `over` in each period, ADR-0036 §5; a whole shift, ADR-0037 §10)
  in the compared periods where its value is defined. A period left out (`no_rows`,
  `unknown_at_start`, …) holds no time here: nothing was read in it.
- **Before the first, after the last**: the compared time before the first reading and
  after the last.
- **Between**: for each two readings that follow each other in time, the compared time
  between them; the longest of these, 0 with fewer than two readings.

Measuring silences in compared time, not on the clock, is what keeps nights, breaks
between shifts, weekends between daily periods and anything outside the windows from
counting as silence.

### 2. When it speaks

**`compare` says it exactly when the compared time before the first reading, or after the
last, is longer than the longest compared time between two readings.** Equal is silent.
One reading shows no silence, so any compared time around it is said; with no compared
time (every period left out), nothing is read beyond the readings and nothing is said.

### 3. The warning, `compare.beyond_readings`

At most one per comparison, after the other warnings (ADR-0042 §6's order: stderr's),
on stderr with `--format json` and in the document's `warnings`, as every comparison
warning:

- `path`: `observations`; `message`, `found`, `allowed`, `example` as every warning, the
  example the readings wanted (`readings from 2026-03-02T06:00:00+01:00 to
  2026-03-06T14:00:00+01:00`);
- **`coverage`**, a new optional field of the diagnostic line, with every fact as a
  field, so an agent reads no prose (#181 item 4). Times are RFC 3339 in the start's
  offset. Durations are seconds, as numbers: every time in a comparison is (`ignored`, a
  lead time's `value` in `s`), and an agent adds and compares them without reading a
  unit, where the line's own `time` (a failed run's clock) is a duration string. No key
  takes a name the comparison document already uses for something else (`compared`,
  `periods`, `checks`), and each has its meaning and unit as its description in the
  schema, so `describe` and `taktsim schema error` explain it without this record:

| Field | Meaning |
| --- | --- |
| `readings` | how many readings (§1) |
| `first`, `last` | the first and the last reading's instant |
| `time_compared` | the compared time (§1), in seconds |
| `before_first`, `after_last` | the compared time before the first and after the last reading |
| `longest_between` | the longest compared time between two readings that follow each other |
| `periods_compared` | how many periods (or shifts) are compared: the length of the document's `periods` |
| `periods_without_readings` | the compared periods (or shifts), by number, with no reading of any checked signal: left out (`no_rows`) |
| `checks_affected` | the checks whose compared time reaches beyond the readings: `index` in the checks file, `metric`, `data` (`entity`, `signal`, `kind`) |
| `wanted` | what to do next: `from` the first compared period's start `to` the last one's end, the time readings of those checks' data would have to span |

The four lines of the week give:

```json
{"after_last": 28656.343044698, "before_first": 0.0,
 "checks_affected": [{"data": {"entity": "Line 1", "kind": "events", "signal": "good"}, "index": 0, "metric": "throughput(sink)"},
                     {"data": {"entity": "Weld", "kind": "held", "signal": "state"}, "index": 1, "metric": "state_shares(weld)"}],
 "first": "2026-03-02T06:00:00+01:00", "last": "2026-03-02T06:02:23.656955302+01:00",
 "longest_between": 87.662385568, "periods_compared": 5, "periods_without_readings": [1, 2, 3, 4], "readings": 3,
 "time_compared": 28800.0,
 "wanted": {"from": "2026-03-02T06:00:00+01:00", "to": "2026-03-06T14:00:00+01:00"}}
```

The lead-time check is not listed: with no lead-time row, its value is undefined in every
period (`no_events`), so it read no time.

### 4. The text

`compare`'s view says it once, right after the answer, before the table (ADR-0049 §1:
it changes what every value below means), in plain words, with no reference (§6), the
instants to the minute and the durations rounded as `numbers::duration_plain` does
(§3):

```text
The model does not match the data on 3 of 7 values, and 1 could not be checked.

The data cover only part of the time compared: their readings run from 2026-03-02 06:00 to 06:02, the comparison from 2026-03-02 06:00 to 2026-03-06 14:00. 4 of the 5 periods have no readings and are left out. Of the 8 h left, 7 h 58 min come after the last reading, with no parts counted at sink and weld's state kept as last read.

Doesn't match
  sink   parts per hour              model 54           measured 0.12
...
```

The sentence on periods without readings is there only when there are some; the edges
say "before the first reading", "after the last" or both; a single reading is said as
one ("their only reading is at 2026-03-02 14:00; the comparison runs from …", the edges
"before it" and "after it"); what was read there is said
per check, in the view's words (no parts counted, no parts timed, a state or the parts
inside kept as last read). The notes do not say it again; `--details` keeps the
warning's message among its technical lines, as for the other warnings.

### 5. What does not change

- **No verdict, value or count.** Whether a value with almost no data behind it should
  still read "doesn't match" is a separate question (see "Not decided here").
- **The format**: `taktsim-comparison/1`, the diagnostic line, and every document of an
  input that does not trigger the warning, byte for byte. A new optional key and a new
  warning type are additions (ADR-0036 §8: "a new optional key is not a new format";
  ADR-0047).
- **What is left out**: ADR-0036 §5's `no_rows` and every other undefined period, as
  before, and B6: every row is still used or listed with its reason. This is about
  time without rows, the complement of §9's rows without use.

### 6. The cases, and how each comes out

- **A line that stops for the weekend.** Compared day by day (`every: 24h`), Saturday's
  and Sunday's periods have no reading and are left out (`no_rows`), so they hold no
  compared time and nothing is said; Friday's last half hour is no longer than the half
  hours between its readings. On a calendar, the weekend has no shift and is not
  compared. Inside one long period (a week from Monday 06:00) with a reading after the
  weekend, the weekend is a silence between two readings: nothing is said, and it makes
  the longest silence longer. Only when the file ends at Friday's stop and the period
  runs on to Monday is it said (56 h 15 min after the last reading, longer than the
  nights): the file alone cannot tell a stopped line from an export that ended. The
  sentence states what was read there; for a line that stopped, that reading is right
  and the values stand.
- **Nights off on a calendar.** Shifts are the windows (ADR-0037 §10); the night is not
  compared time, so the night between Monday's last reading and Tuesday's first is not
  a silence. Data that reach the end of the last shift say nothing. Data that stop at
  noon on Tuesday leave 10 h 15 min of Tuesday's shift beyond them, longer than any half
  hour between readings, and that is said.
- **A signal with no events for hours.** Beside any other checked signal that keeps
  arriving, its silences lie between the file's readings: nothing is said. On its own,
  its edges are compared with its own silences: readings at 07:00, 10:30 and 12:00 in a
  window from 06:00 to 14:00 (1 h before, 2 h after, 3 h 30 min between) say nothing. A
  single reading shows no silence, and its edges are said.
- **The full `week.csv`**, every Try it and tutorial page, every reality-check
  comparison and every docs example: nothing is said, so their output is unchanged
  byte for byte (their tests and snapshots pass unchanged).
- **Existing tests** that trip it use hand-written files of one to five rows, such as
  one reading at 09:30 in a shift from 09:00 to 11:00, or a state read at 14:40 and held
  to 22:00 after silences of at most 4 h 30 min, or the random small files of the
  property test that every row is used or listed. For each, the statement is true and
  is what a reader should be told. None of their assertions changes.

### 7. Limits, stated

- **A hole in the middle.** An export that broke on Wednesday and resumed on Thursday is
  a silence between readings: taken at its word, as ADR-0036 §5 always did, and it makes
  the longest silence longer, so a short edge at the end then goes unsaid.
- **One signal's outage.** With R1, a signal that stops while others go on is not seen;
  catching it would call quiet signals short (Options). Its values still show it.
- **A quiet signal alone** whose last silence is by chance its longest is said. The
  statement is then true (that stretch is longer than anything the file shows) and says
  what was read there; it is not a verdict.

**The blind spot: readings that are sparse everywhere.** The rule answers one question:
*do the readings stop short of, or start after, the time compared?* It does not answer
*are there too few readings?*, and a missing `compare.beyond_readings` does not mean the
data cover the time compared. Three files, pinned as they are by tests named
`blind_spot_…`, show it:

- two rows, `Weld` state 3 at Monday 06:00 and the last good part on Friday at 13:59:
  nothing is said, and the text answers "does not match" on 3 of 7 values with full
  confidence, the welder waiting for parts 100 % of the time;
- one state row at 06:00 on each of the five days: after the last reading comes 8 h,
  equal to the longest gap, so nothing is said;
- the whole week with a breakdown of 4 h 30 min on Wednesday (state 5 at 08:00, the next
  row at 12:30) and the file cut at Friday 11:00, 3 h short: the cut is shorter than the
  breakdown, so nothing is said.

Whether a value has enough readings behind it belongs with the question this record
leaves open, what a period with almost nothing behind it should read as (see "Not
decided here"). A later warning can answer it without changing this rule.

## Consequences

- The four lines of the week now say, before any verdict, that they cover three minutes
  of the time compared, and what was assumed for the rest.
- An agent reads the facts and the next step as fields of the warning, on stderr and in
  the document, without parsing a sentence.
- `describe` lists `compare.beyond_readings` among `compare`'s warnings; the diagnostic
  line's schema gains `coverage` (both regenerated, `describe.json` and the CLI
  reference).
- Rust: `Diagnostic` gains the public field `coverage`, and `taktsim_run` exports
  `Coverage`, `CoverageCheck` and `CoverageWanted`. A caller that builds a `Diagnostic`
  with a struct literal must add the field: a breaking change of the Rust API, allowed
  in a minor version before 1.0 (ADR-0031 §7), so the release that carries it is a
  minor one. `DataEntry` gains `Eq`. `taktsim_model::Fields` gains `describe_key`, which
  gives a key its description in a generated schema (an addition); the comparison's
  records use it through `record!`'s `=> "…"`.

## One-way doors

| Decision | Who it touches | Reversing costs | Test |
| --- | --- | --- | --- |
| The warning type `compare.beyond_readings` (§3) | agents and scripts that read warnings | renaming a warning type: a breaking change of the CLI's interface (ADR-0019 item 3) | `four_lines_of_the_week_say_how_little_they_cover`, `describe_is_fresh` |
| The field `coverage` of a diagnostic line and its keys `readings`, `first`, `last`, `time_compared`, `before_first`, `after_last`, `longest_between`, `periods_compared`, `periods_without_readings`, `checks_affected` (`index`, `metric`, `data`), `wanted` (`from`, `to`), with their meaning: seconds of compared time as numbers, instants in the start's offset (§3) | agents; every reader of `taktsim schema error` and of the comparison's `warnings` | renaming or removing a field of a published format | the same, and `a_weekend_stop_inside_one_period_is_said_only_at_the_files_end` |
| The rule: an edge longer than the longest silence, in compared time, over every checked signal's readings (§1, §2) | every comparison that has it or not | a rule change makes the warning appear or vanish on files that gave it the other way | `falls_short_exactly_when_an_edge_is_the_longest_silence`, `said_exactly_when_an_edge_is_longer_than_every_silence`, `the_statement_is_absent_exactly_when_the_readings_reach_across` |
| The Rust names `Coverage`, `CoverageCheck`, `CoverageWanted`, `Diagnostic::coverage`, `Fields::describe_key` (Consequences) | Rust callers, the Python bindings later | a breaking change of the Rust API | the doc tests |

Not one-way: the sentence of the text view (§4), which is text (ADR-0049, §Decision).

## Not decided here

*Decided by ADR-0052 §2, from v0.3:* a period with an edge more than twice the longest
silence is left out, so the text of §4 says that instead of what was read there; fewer than
10 readings are too few, which ends the first two blind spots of §7. When the warning
speaks (§2) and its fields (§3) stay.

Whether verdicts should change: a value whose measured side is mostly time beyond the
readings still reads "doesn't match" here, with the statement above it. Making such a
period undefined (a new `Undefined.reason`) would change verdicts, the counts and B5's
power, and needs its own ADR with the error-rate tests.

## Amendments

Written in place, each marked "amended by ADR-0051", with this ADR's acceptance:

- ADR-0036 §5 ("Periods without data"): time a period with rows reads beyond the file's
  readings is stated (§2 here);
- ADR-0036 §8 (`warnings`): `compare.beyond_readings`, with `coverage`;
- ADR-0049 §10 (`compare`'s view): the statement after the answer, said once.

## Tests

| Test | Crate |
| --- | --- |
| `overlapping_spans_count_once`, `time_outside_the_compared_spans_is_not_counted`, `one_reading_falls_short_of_any_time_around_it`, `an_edge_as_long_as_the_longest_silence_does_not_fall_short`, and the property `falls_short_exactly_when_an_edge_is_the_longest_silence` (against a count instant by instant) | `taktsim-run` (`coverage.rs`) |
| `readings_that_fall_short_are_said_once_after_the_answer`, `the_statement_says_each_edge_and_the_shifts`, `a_single_reading_is_said_as_one`, `two_instants_print_to_the_minute_and_apart` | `taktsim-run` (`text/compare.rs`) |
| `a_weekend_stop_compared_day_by_day_is_left_out_not_read`, `a_weekend_stop_inside_one_period_is_said_only_at_the_files_end`, `nights_off_on_a_calendar_are_no_silence`, `a_quiet_signal_is_not_called_short`, `only_events_and_held_values_read_beyond_the_readings`, `rows_of_other_signals_are_not_readings` (an unchecked signal and an implausible row are no readings), `kinds_that_need_their_readings_do_not_count_as_read_beyond` (an interval count and a reported value read no time; a lead time beside them does), `readings_only_outside_the_compared_time_leave_nothing_compared`, the table `the_statement_is_absent_exactly_when_the_readings_reach_across`, and the property `said_exactly_when_an_edge_is_longer_than_every_silence` (against a count minute by minute) | `taktsim-run/tests/compare_beyond_readings.rs` |
| `four_lines_of_the_week_say_how_little_they_cover`: the text, the JSON's fields, stderr, the verdicts unchanged, and nothing for the whole week | `taktsim-cli/tests/compare.rs` |
| The blind spot of §7, pinned as it is, not as intended: `blind_spot_two_readings_far_apart_say_nothing`, `blind_spot_one_reading_a_day_says_nothing`, `blind_spot_a_long_breakdown_hides_a_cut` | `taktsim-cli/tests/compare.rs` |
| `describe_key`'s doc test; `describe_is_fresh` (each key of `coverage` with its description) | `taktsim-model`, `taktsim-cli` |
| `tour_4_compare_the_model_with_a_week_measured_on_the_line` and every other snapshot and page walk, unchanged | `taktsim-cli` |
| `describe_is_fresh`, `the_cli_reference_is_fresh` | `taktsim-cli` |
