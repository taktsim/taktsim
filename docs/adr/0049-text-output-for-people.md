# ADR-0049: Text output for people

- Status: accepted (2026-12-11, PR #174), by review; condensed 2026-12-21
- Changed since by PR #175 and #176 (`run`'s and `what-if`'s views; §3, §8), the review of
  2026-12-22 (§8), ADR-0051 (§10) and, from v0.3, ADR-0052 (§4 and §10: `cannot_tell_yet` in
  the document), and on 2027-01-02 (§3: measured values keep two digits); the text below is
  what holds now
- Full text, with the options and the tests:
  `git show 33f4d47:docs/adr/0049-text-output-for-people.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

The owner, who is not a production modeller, tried the CLI and said its output "is not ready
for humans yet". A comparison of 7 values printed about 40 lines: every caveat twice, units
nobody uses (0.015059 items/s), internal names, and the word "agrees" for a value the data
could not judge. Versions and decision records were named in the output ("(v0.4)", in the
words of the time).

## Decision

These rules hold for the text view of every command (`--format text`, the default). The JSON
documents and the JSON Lines on stderr are not touched. **The text is for people and may
change in any release; scripts and agents read `--format json`.** The help of `--format` says
so.

### 1. The answer first

A view opens with the answer in one or two plain sentences, from the document's own counts or
values. Then a short table in plain words, then the notes a person needs to read it.

### 2. One vocabulary

Each internal name is mapped once, in `taktsim_run::text::words`, and every command uses the
same words. A name the table does not know is printed as it is, so nothing is hidden.

| Internal | Text |
| --- | --- |
| state `busy`, `idle`, `starved` | working, idle, waiting for parts |
| state `blocked`, `down`, `setup` | stuck: next station full, broken down, changing over |
| state `off`; `stopped`, `planned_stop` | planned time off; in a planned stop |
| a Source's `waiting` | releasing parts |
| a calendar's `working`, `break` | working time, on a break |
| `throughput(<id>)` | parts per hour |
| `lead_time(<id>)`, `[statistic=p90]` | time from start to finish, "90 % of parts within" |
| `wip(<id>)`, `setup_share(<id>)` | parts inside, changing over |
| `oee(<id>)` and its factors | OEE, availability, performance, quality |
| `items`, `replications` | parts, runs |
| simulated, measured | model, measured |

A component keeps its id. Where two checks ask for the same value of other data, the row adds
what differs (`parts per hour (data: Line 2)`).

### 3. Units people use, and the digits that matter

A share is in percent, a rate per hour, a time in hours, minutes and seconds. Rounding is in
`taktsim_run::text::numbers` and nowhere else.

- **With its `±`**, a value keeps the error bar's first significant digit, two if that digit
  is a 1: `54.6 ± 0.9`, `60.9 ± 1.0 %`.
- **Without its `±`**, it keeps only the place of the error bar's first digit, and at most
  three significant digits. A share is in whole percent, `<1 %` and `>99 %` at the ends.
- A value with no interval keeps a few digits.
- In `compare`, what was measured is a fact its reader knows: it keeps at least two significant
  digits however wide its interval, so 15 stops a week never read as 20. The model's value has the
  same places, but never fewer than two digits or more than three; where the data have no interval
  or are zero, the places of its own interval count.
- On a row that does not match, the two values never print the same; both keep the places that
  first tell them apart.
- In a what-if, the two sides agree with the difference printed beside them: where the usual
  rounding would put the gap outside the printed `±` or range, both keep the fewest places at
  which it lies inside.
- The ends of a range are rounded outward, so that a printed range is never narrower than the
  document's.
- A difference of two shares is in **percentage points**, written out.

### 4. Verdict words for people

| Text | Document | `counts` |
| --- | --- | --- |
| doesn't match | `verdict: differs` | `differs` |
| couldn't check | `verdict: not_judged` | `not_judged` |
| can't tell yet | `verdict: cannot_tell_yet` | `cannot_tell_yet` |
| matches | `verdict: agrees` | `agrees` |

*Amended by ADR-0052 §2, from v0.3:* the last two rows; until then the document said `agrees`
for both. Values with too little data are among those that can't be told yet.

Where the gap itself is at the threshold or beyond it, a "can't tell yet" row says "gap over
the threshold": more data could never show it within, only that it does not match.

### 5. Nothing said twice; technical lines on request

- **`--details`**, a flag of each command whose view hides something (`compare`, `run`,
  `what-if`), adds the technical lines after the plain view, under `Details`: internal names,
  values in the document's units, every interval, what more data would do, the rows not used,
  the assumptions, the progress lines. With `--format json` it changes nothing.
- **stderr as text** carries errors; a warning only if the view does not say it; progress
  lines only with `--details`. With `--format json` it keeps every error, warning and
  progress line.
- The plain view ends with one line that names `--details` and what it adds.

### 6. No references in the output

No text a command prints names a decision record, an issue or a roadmap version: it says the
reason itself. A document's free-text field may keep one for a reader of its JSON
(`error_rate.assumes`); a text view removes it with `words::without_references`. New messages
are written without them.

### 7. Ids

An id is printed in full, labelled, on the last line of a view whose next command needs it.
`compare`'s plain view prints none; `--details` names the compared id. No short prefix, since
an id is compared whole (ADR-0024 §6).

### 8. Where the text code lives

In `taktsim_run::text`, public, so every client prints the same text: `numbers` (§3), `words`
(§2, §4, `without_references`), each command's view and which warnings it says
(`comparison`, `comparison_says`, `run`, `run_says`, `what_if`, `what_if_says`), the small
views `validation`, `trace_page`, `store_listing` and `removal`, the sentences of a run's
progress lines (`run_store`, `run_ended`), and `Detail { Plain, Full }`,
which is `#[non_exhaustive]`. The helpers the views share stay private to the crate.

### 9. Out of scope

What limits a line (a bottleneck analysis) needs its own method and accuracy statement; `run`'s
line "Lowest factor" read as one, so it is gone. The shape of an error line stays.

### 10. `compare`'s view

```text
The model does not match the data on 1 of 7 values.

Doesn't match
  weld   waiting for parts           model 24 %         measured 9 %

Can't tell yet: too little data to decide
  weld   working                     model 68 %         measured 82 %         gap over the threshold
…
More data would decide the "can't tell yet" lines.

Every interval, what more data would do, and what the comparison assumes: --details
```

(*Amended by ADR-0052 §2, from v0.3:* values with too little data stand under "Can't tell
yet", and the answer says that the check failed for them.)

- The answer, from `counts`: the values that do not match, then those not checked, then
  "Nothing in the data contradicts the model, but the data are too few to tell for 5 of 7
  values", then "The model matches the data on all 7 values".
- With the time of an order among the values that cannot be told, more data would not decide
  them all: the answer then says "… but 3 of 3 values can't be told", the heading gives another cause
  or none, and a note says what more seeds would do (ADR-0036 §7).
- One row per value, grouped in the order: doesn't match, couldn't check, can't tell yet,
  matches. A row not checked ends with the reason in plain words.
- A `compare.beyond_readings` is said once, right after the answer and before the table
  (ADR-0051 §4), and not again in the notes.
- Notes: an ideal time taken from the model's own mean; each other warning in plain words,
  worded from what fired; the rows not used; what more data would do. A warning this build has
  no words for is its message, without references.
- `--details`: every value with §4's words, its interval and what more data would do, the
  warnings the notes reword, and the assumptions.
- As text, `compare` writes none of its warnings on stderr: the view says each.

`run`'s and `what-if`'s views follow the same shape.

## Rejected

| Rejected | Because |
| --- | --- |
| Verbosity levels (`-v`, `-vv`) | more levels than kinds of reader |
| A shorter layout with nothing hidden | still about 40 lines for 7 values |
| Text stderr as before | every warning printed twice |
| Dropping warnings from text | one the view does not say would be lost |
| A short id prefix | a lookup and a new way to fail; can come later |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `--details`: its name and meaning | a flag deprecated (ADR-0019 item 3) |
| What stderr carries as text | every command's behaviour changes again |
| The text may change in any release | a text format to keep stable |
| The verdict words and their mapping | every page and test that shows them |
| `taktsim_run::text` | a breaking change of the Rust API |

The vocabulary and the layout are text, and cheap to change.
