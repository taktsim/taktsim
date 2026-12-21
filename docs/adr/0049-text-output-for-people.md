# ADR-0049: Text output for people

- Status: accepted (2026-12-11, PR #174), by review; the "(v0.4)" it quotes from the
  text of the time is kept as printed (noted by ADR-0050: Optimize, that v0.4, is v0.5
  since 2026-12-20); §4 and §10 amended by ADR-0052 (`cannot_tell_yet` in the document)
- Date: 2026-12-11
- Amended: §10 by ADR-0051 (`compare`'s view says, after the answer, when the readings
  fall short of the time compared)
- Blocks: the v0.2 release (M20): the owner's decision of 2026-12-11 puts "output for
  people" before it (roadmap, M19a)
- Amends: spec §5 (progress on stderr); ADR-0019 item 4 (progress lines); ADR-0024 §8
  (the `run.store` progress line); ADR-0036 §7 (the warning on stderr) and §8 (the text
  view); ADR-0038 §5 (the text's statement of one comparison) and §12 (the warnings on
  stderr); ADR-0042 §6 ("stderr keeps them too")
- Spec: §2 principles 1 (one interface: the text and the JSON from one typed value) and 4
  (an accuracy statement with every result); §3 (thin clients); §5; ADR-0019 item 2,
  ADR-0024 §6 and §10, ADR-0036 §7 and §8, ADR-0038, ADR-0042 §6, ADR-0047 §1
- Issues: #162 (the text views move to `taktsim_run::text`), #172 (references in the
  output)

## Why acceptance by review

What a text view prints is an engineering decision (CLAUDE.md, "Roles"). The owner decided
the product question on 2026-12-11 (option B): v0.2 is not published until the owner, who
is not a production modeller, can do the Try it themselves, and output for people comes
first. Three points here are one-way doors and get a thorough review: the flag
`--details`, what a text view no longer writes on stderr, and the public module
`taktsim_run::text`. The JSON documents do not change, byte for byte.

## Context

The owner tried the CLI and said its output "is not ready for humans yet". Try it step 4,
the measured week, prints about 40 lines for 7 values:

```text
warning[compare.not_shown_within] checks[0]: throughput(sink) agrees, but these data cannot show it is within its threshold of 5 % (0.000742 items/s): the gap's 99 % interval is -0.001656 to 0.002080 items/s; a gap up to 0.00261 items/s would not show; more seeds would not show it within, even 100 times those run: …; compare more periods
  found: differs_beyond 0.00261 items/s
  allowed: a gap shown within 5 % (0.000742 items/s)
  example: more periods
… three more warnings of four lines each …
failed: 1 of 7 values differ, 0 not judged
compared exp-cd55… (10 replications) with 10746 rows over 5 periods
  throughput(sink): simulated 0.015059, measured 0.014847 items/s, gap 0.000212 ± 0.001868: agrees, but these data cannot show it is within 5 % (0.000742 items/s): …
  state_shares(weld) code 3 (starved): simulated 0.241913, measured 0.086646 share, gap 0.155267 ± 0.044754: differs
  …
  lead_time(sink) mean: simulated 140.190580, measured 248.427679 s, gap -108.237099 ± 79.436652: agrees, but …
rows: 10746 used, 0 unused of 10746
assumes:
  - each period is like one run of the model, starting as it starts
  - periods are independent of each other
```

What a person meets there:

- **Every caveat twice**: a `compare.not_shown_within` warning on stderr, then the same
  words in the result line. ADR-0036 §7 made the warning visible in three places so that an
  agent reading only `passed` meets it; for a person reading the text, that is the same
  sentence twice.
- **Units nobody uses**: 0.015059 items/s, a share of 0.241913, 140.190580 s; six decimals
  where the interval allows two digits.
- **Internal names**: `state_shares(weld) code 3`, `checks[2]`, "gap", "99 % interval".
- **A verdict word that reads as its opposite**: the model's lead time is 2 min 20 s
  against the line's 4 min 8 s, and the line says "agrees". In ADR-0036 §7, `agrees` means
  "not shown to differ beyond the threshold"; with `shown_within_threshold: false` it means
  the data cannot tell yet. A person reads "agrees" as "the model is right".
- **References for reviewers** (#172): `assumes:` lines end in "(ADR-0039 §3)", `what-if`
  in "(v0.4)".

`run` is a data dump too: `progress[run.store]…` lines on stderr, an unexplained "Lowest
factor: availability of cut" that a reader takes for "cut is the problem" (in Try it it is
not), "99.91 ± 0.04 %", and footnotes for experts. `what-if` speaks in "items/h" and the
JSON's verdict words.

Where the text is made: `comparison_text` is in `taktsim-run`, but the run report
(`taktsim-cli/src/report.rs`, about 1,700 lines) and the what-if view
(`taktsim-cli/src/what_if_text.rs`) are in the CLI, against "no logic lives only in one
client" (CLAUDE.md, Architecture; #162). The Python bindings (M12) would have to copy them.

What earlier decisions fix:

- ADR-0019 item 2: the text rendering is produced from the same typed value as the JSON.
  Semver covers commands, flags, exit codes and result fields (item 3), not the text.
- ADR-0024 §6: an id is opaque, "compare it whole and do not parse it".
- ADR-0036 §7: the verdict words `agrees`, `differs`, `not_judged` and the flag
  `shown_within_threshold` are one-way doors; ADR-0047 §1 made them the keys of `counts`.
- ADR-0036 §7 and ADR-0042 §6: every comparison warning goes to stderr and into the
  document's `warnings`.

## Options

**Where the technical lines go.**

- **D1. `--details`** on each command whose text view has lines to hide: one flag, one
  meaning, "the plain view, then the technical lines".
- **D2. A verbosity flag** (`-v`, `-vv`, or `--verbosity 0..2`): more levels than there
  are kinds of reader, and each command would have to decide what each level means.
- **D3. Nothing hidden; a shorter default only by layout.** Keeps 40 lines for 7 values.

**What stderr carries as text.**

- **S1. Errors only, and warnings the view does not say; progress only with
  `--details`.** With `--format json`, everything as today.
- **S2. Everything as today** (warnings, progress), the view only shorter: the warnings
  stay printed twice.
- **S3. Nothing on stderr as text but errors**, warnings dropped: a warning the view does
  not say would be lost.

**How an id is passed on.**

- **I1. In full, on the view's last line, labelled**, only where a next command needs it;
  `compare` prints none by default.
- **I2. A short prefix that commands accept** (`exp-cd55f7aa`), resolved in the store:
  needs a lookup, an ambiguity error and a rule for ids that are not in this store; and
  ADR-0024 §6 says the id is compared whole.

## Trade-offs

| | D1 `--details` | D2 verbosity | D3 nothing hidden |
| --- | --- | --- | --- |
| Lines for step 4 by default | 18 | 18 | about 40 |
| Levels to define per command | 2 | 3 or more | 1 |
| Where an agent finds every number | `--format json` | `--format json` | `--format json` |

| | S1 | S2 | S3 |
| --- | --- | --- | --- |
| A warning printed twice as text | no | yes | no |
| A warning lost as text | no | no | yes |
| stderr with `--format json` | unchanged | unchanged | unchanged |

| | I1 full id | I2 short prefix |
| --- | --- | --- |
| Copy and paste | one long word | one short word |
| New failure modes | none | ambiguous or unknown prefix |
| ADR-0024 §6 ("compare it whole") | kept | amended |

**D1, S1, I1.** A short prefix can come later in its own ADR if people ask for it; the
full id costs nothing to keep.

## Decision

These rules hold for the text view of every command (`--format text`, the default). The
JSON (`--format json`) is not touched: its documents and its JSON Lines on stderr stay
byte for byte as they are. **The text is for people and may change in any release;
scripts and agents read `--format json`** (ADR-0019 item 2), so a text change is never a
breaking change of the CLI. `--format`'s help, and so `describe` and the CLI reference,
say it.

### 1. The answer first

A view opens with the answer in one or two plain sentences, from the document's own
counts or values: "The model does not match the data on 1 of 7 values." Then a short
table in plain words, then the notes a person needs to read it.

### 2. One vocabulary

Each internal name is mapped once, in `taktsim_run::text::words`, and every command uses
the same words. A name the table does not know is printed as it is, so nothing is
hidden.

| Internal | Text |
| --- | --- |
| state `busy` | working |
| state `idle` | idle |
| state `starved` | waiting for parts |
| state `blocked` | stuck: next station full |
| state `down` | broken down |
| state `setup` | changing over |
| state `off` | planned time off |
| state `stopped`, `planned_stop` | in a planned stop |
| a Source's `waiting` | releasing parts |
| a calendar's `working`, `break` | working time, on a break |
| `throughput(<id>)` | parts per hour |
| `lead_time(<id>)`, `mean` | time from start to finish |
| `lead_time(<id>)[statistic=p90]` | time from start to finish, 90 % of parts within |
| `wip(<id>)` | parts inside |
| `setup_share(<id>)` | changing over |
| `oee(<id>)`, its factors | OEE, availability, performance, quality |
| `items` | parts |
| `replications` | runs |
| simulated, measured | model, measured |

The component's id stays as the model names it (`weld`, `sink`): the reader chose it.
Where two checks ask for the same value of other data, its row adds what differs in its
data (`parts per hour (data: Line 2)`), and so does its line in `--details`.

### 3. Units people use, and the digits that matter

A share is in percent, a rate per hour, a time in hours, minutes and seconds. Rounding is
in `taktsim_run::text::numbers` and nowhere else:

- **With its `±` printed**, a value keeps the error bar's first significant digit, two if
  that digit is a 1: `54.6 ± 0.9`, `60.9 ± 1.0 %` (the run report's rule, moved).
- **Without its `±`**, as a plain table prints a value, it keeps only the place of the
  error bar's first digit, and at most three significant digits: 54.2 ± 1.0 parts an hour
  is `54`; 140.2 ± 13 s is `2 min 20 s`. A share is in whole percent, `<1 %` and `>99 %`
  at the ends, since coarser rounding could print `0 %` for a value that is not.
- A value with no interval keeps a few digits, as today's `number_plain` and
  `duration_plain` do.
- On a row that does not match, the two values never print the same: where the rounding
  would (a threshold finer than it, such as a fraction of a percent), both keep the places
  that first tell them apart (`9.0 %` and `8.9 %`).
- *Amended by the `what-if` pull request (PR #176):* **two values printed side by side
  agree with the difference printed beside them.** In a what-if, each side keeps the
  rounding above when the gap between the two printed values lies within the printed
  difference's `±` (a value higher or lower) or within the printed range (no significant
  difference); otherwise both keep the fewest places at which it does. So whole percent
  gives way to one decimal where `76 % → 78 %` would stand beside `by 1.6 ± 0.2
  percentage points` (`76.3 % → 78.0 %`), and `16.5 → 16.6` beside a difference between
  -0.004 and +0.009 becomes `16.55 → 16.55`. This is the bullet before applied to a
  what-if: the two sides of a value higher or lower never print the same, since a gap of
  zero does not agree with a difference that is not zero.
- *Amended by the same pull request:* **the ends of a range are rounded outward**, the
  lower down and the upper up, to the places the range's half-width allows, so that a
  printed range is never narrower than the document's: 40.8 % to 84.6 % prints as
  `between 40 % and 85 %`, a lower end of -11.8 s as `-20 s` at a step of ten seconds.
- *Amended by the same pull request:* a difference of two shares is in **percentage
  points**, written out in full, so it is not read as a percent of the value.

### 4. Verdict words for people

A comparison's text says what each value's verdict means for a person. The words map
exactly to the document's words, which stay (ADR-0036 §7, ADR-0047 §1):

| Text | Document | `counts` |
| --- | --- | --- |
| doesn't match | `verdict: differs` | `differs` |
| couldn't check | `verdict: not_judged` | `not_judged` |
| can't tell yet | `verdict: agrees`, `shown_within_threshold: false` | `agrees_not_shown` |
| matches | `verdict: agrees` otherwise | `agrees` − `agrees_not_shown` |

*Amended by ADR-0052 §2, from v0.3:* the document says `cannot_tell_yet` where the text says
"can't tell yet", and `agrees` means "matches". Values with too little data are among them.

"Can't tell yet" is what ADR-0036 §7 says of such a value: the data cannot show the gap
within the threshold, nor beyond it. Where the gap itself is at the threshold or beyond
it, the row says "gap over the threshold", since more data could never show it within,
only that it does not match (ADR-0036 §7's advice, in plain words, at the same boundary as
the advice `--details` prints). `what-if`'s words (`higher`, `lower`, no
significant difference) get the same treatment in its pull request.

### 5. Nothing said twice; technical lines on request

- **`--details`** (D1) adds the technical lines after the plain view, under the heading
  `Details`: the internal names, the values in the document's units, every interval, what
  more data would do, the rows not used, what the verdicts assume, the progress lines.
  It is a flag of each command whose view hides something (`compare` in this pull
  request, `run` and `what-if` in theirs); with `--format json` it changes nothing.
- **stderr as text** (S1): errors, as today; a warning only if the view does not say it;
  progress lines only with `--details`. A view that says a warning says it in plain words
  in its notes, and `--details` gives the warning's own message. With `--format json`,
  stderr keeps every error, warning and progress line, as today.
- The plain view ends with one line that names `--details` and what it adds.

### 6. No references in the output

No text a command prints names a decision record, an issue or a roadmap version
("ADR-0039 §3", "#172", "v0.4"): it says the reason itself. A document may keep a
reference in a free-text field for a reader of its JSON (`error_rate.assumes`, changed by
no one here); a text view removes it with `words::without_references`. New messages are
written without them.

### 7. Ids

An id is printed in full (I1), on the last line of a view whose next command needs it,
labelled with what it is (`Experiment id: exp-…`, as `run` prints it today). `compare`'s
next step needs no id, so its plain view prints none; `--details` names the compared id.
No short prefix (ADR-0024 §6).

### 8. Where the text code lives

In `taktsim_run::text`, public, so the CLI and later the Python bindings print the same
text (CLAUDE.md, Architecture; #162):

- `text::numbers`: the rounding of §3. This pull request moves the run report's helpers
  (`decimals_for`, `number`, `number_plain`, `percent`, `duration`, `duration_plain`)
  here unchanged and adds the plain ones (`rounded`, `percent_rounded`,
  `duration_rounded`); the CLI imports them.
- `text::words`: the vocabulary of §2, the verdicts of §4 (`Verdict`) and
  `without_references`.
- `text::comparison(document, Detail)` and `text::comparison_says(warning)`: the
  comparison's view and which warnings it says. `comparison_text` goes (it was not in
  0.1.0).
- `text::Detail { Plain, Full }`: what `--details` selects; `#[non_exhaustive]`, so a
  third level would not break a caller.

Nothing else in `text` is public: the helpers the views share (`fixed`, `first_digit`,
`MAX_DECIMALS` and the like) stay private to the crate. (*Amended by the `run` and
`what-if` pull requests:* `text` also makes public each command's view and which warnings
it says, `run` and `run_says`, `what_if` and `what_if_says`, and the small views moved
from the CLI, `validation`, `trace_page`, `store_listing` and `removal`; the helpers stay
private.)

The order, one pull request each, based on `main` and merged before the next starts:

1. **This one:** the rules, the module, `compare`'s view, the Try it pages and the
   tutorial where they show it.
2. **`run`:** `report.rs` moves to `text::run`; the plain view (§10); progress lines only
   with `--details`; "Lowest factor" goes (§9); the shared vocabulary in the machine
   table; references out of `run`'s and `validate`'s messages.
3. **`what-if`:** `what_if_text.rs` moves to `text::what_if`; the plain view; "(v0.4)" and
   the other references out; `render.rs`'s small views (validation, trace page, store
   listing, removal) move to `text` with it; `describe`'s and the schemas' descriptions
   lose their references; a test over every Try it command printed as text that no
   reference remains.

### 9. Out of scope

- **What limits a line** (a bottleneck analysis) is an analysis feature with its own
  method and accuracy statement, not a wording. `run`'s line "Lowest factor:
  availability of cut" reads as one ("cut is the problem"; in Try it it is not), so the
  `run` pull request removes it or rewords it as what it is: the lowest OEE factor, which
  is not where the line loses output.
- The JSON documents, their fields and their words.
- The error lines' shape (`error[<type>] <path>: …` with `found`, `allowed`, `example`):
  they already name the fix; only their references go (§6).

### 10. `compare`'s view

(*Amended by ADR-0052 §2, from v0.3:* values with too little data stand under "Can't tell
yet", and the answer says that the check failed for them.)

```text
The model does not match the data on 1 of 7 values.

Doesn't match
  weld   waiting for parts           model 24 %         measured 9 %

Can't tell yet: too little data to decide
  sink   parts per hour              model 54           measured 53
  weld   working                     model 68 %         measured 82 %         gap over the threshold
  weld   broken down                 model 8 %          measured 10 %
  sink   time from start to finish   model 2 min 20 s   measured 4 min 10 s   gap over the threshold

Matches
  weld   idle                        model 0 %          measured 0 %
  weld   stuck: next station full    model 0 %          measured 0 %

More data would decide the "can't tell yet" lines.

Every interval, what more data would do, and what the comparison assumes: --details
```

- The answer from `counts`: the values that do not match, then those not checked, then
  "Nothing in the data contradicts the model, but the data are too few to tell for 5 of 7
  values", then "The model matches the data on all 7 values".
- One row per value, grouped in the order of §4's table: what needs work first. A row
  not checked ends with the reason in plain words ("no spread to judge by: run more
  seeds, or compare more periods").
- Notes: an ideal time taken from the model's own mean ("No ideal cycle time is stated
  for weld, so its performance is measured against its own average time: about 100 % by
  construction…", from the value's `ideal_time_not_stated`), each other warning in plain
  words, the rows not used, and what more data would do.
  `compare.measured_varies_more` is worded from what fired: the plant's shifts vary more
  than the model's (the model may be missing something that varies); they run in longer
  stretches (the interval may be too narrow and the verdict surer than the data allow);
  both; or the model holds the value the same in every run. `compare.unequal_totals` says
  that the stated error rate does not cover those shares, and the fix (map the ignored
  code under `states`). A warning this build has no words for is its message, without
  references.
- `--details`: the lines of today's view under `Details`, with the verdicts in §4's words,
  "model" for "simulated", "runs" for "replications", each value that cannot tell yet
  followed by what more data would do (today's warning's advice), the warnings the notes
  reword, and the assumptions without references.
- As text, `compare` writes none of its warnings on stderr: the view says each.
- *Amended by ADR-0051:* a `compare.beyond_readings` is said once, right after the
  answer and before the table, since it changes what every value below means: where the
  readings run, the time compared, the periods without readings, and how much of the rest
  lies beyond the readings and was read as no parts or as the state last read. The notes
  do not repeat it.

`run`'s plain view (the next pull request) follows the same shape: one sentence on what
the line delivered and how sure it is; output, time from start to finish and the
machines' time in the shared words; the id last. What-if's: one sentence per change on
whether it helped, the difference per hour with its range, the share of shifts that reach
the target.

## Consequences

- A person reads step 4's first comparison in 18 lines instead of about 40, and the line
  that does not match is the first one after the answer.
- An agent loses nothing: `--format json` prints the same bytes on stdout and stderr, and
  `describe` lists the same warning types; the tutorial's walk-through reads the JSON. The
  tutorial page shows the new text and reads its numbers from the JSON document.
- **Changed as text** (not a breaking change, §Decision): `compare` without
  `--format json` no longer writes `warning[compare.…]` lines on stderr, and its stdout
  is the new view. A script that read either must use `--format json`, as ADR-0019 item
  2 always said.
- `describe` gains `--details` on `compare` (additive); `schemas/cli/describe.json` and
  `docs/cli-reference.md` are regenerated.
- The Try it page (steps 4 and 7) and the tutorial (steps 7 and 8) show the new view; the
  tests that walk them stay green.
- `taktsim-run` gains a public module; `comparison_text` goes. Neither was in 0.1.0.

## One-way doors

| Decision | Who it touches | Reversing costs | Test |
| --- | --- | --- | --- |
| `--details`: its name, a flag of each command whose view hides lines, nothing changed under `--format json` (§5) | every person and script that types it | a deprecation of a flag (ADR-0019 item 3) | `tour_4_compare_the_model_with_a_week_measured_on_the_line` (the same JSON bytes with and without it), `describe_is_fresh` |
| As text, stderr has errors, warnings the view does not say, and progress only with `--details`; `--format json` unchanged (§5) | scripts that read the text's stderr; every command's view | a behaviour change of every command's text again | `tour_4_…` (empty stderr), `tour_7_the_oee_and_the_plants_own_figure`; `run`'s in its pull request |
| The text is for people and may change in any release; scripts read `--format json` (§Decision) | every script that parses text | a promise withdrawn: a text format to keep stable | `describe_is_fresh` (`--format`'s help says it) |
| The verdict words and their mapping to the document (§4) | every reader of a comparison, the Try it pages | rewording every page and test that shows them | `the_verdict_words_map_to_the_documents` |
| `taktsim_run::text`: `comparison`, `comparison_says`, `Detail`, `numbers`, `words` (§8); from the `run` and `what-if` pull requests also `run`, `run_says`, `what_if`, `what_if_says`, `validation`, `trace_page`, `store_listing`, `removal` | Rust callers, the Python bindings (M12) | a breaking change of the Rust API after 0.2.0 | the doc tests, `a_value_without_its_error_bar_keeps_the_digits_that_matter`, `each_verdict_reads_in_plain_words` |

Not one-way: the vocabulary of §2 and the layout of a view. They are text, cheap to change
in any release (§Decision), and change with the pages that show them.

## Amendments

Written in place, each marked "amended by ADR-0049", with this ADR's acceptance:

- spec §5 (Agent interface): progress on stderr with `--format json`; as text, with
  `--details` (from the `run` pull request, which adds `--details` to `run`);
- ADR-0019 item 4: the same, from the `run` pull request;
- ADR-0024 §8: the `run.store` progress line, as text, only with `--details` (from the
  `run` pull request);
- ADR-0036 §7: the `compare.not_shown_within` warning goes to stderr with
  `--format json`; as text, the view's "can't tell yet" says it; §8: the text view is
  this ADR's §10;
- ADR-0038 §12: the `what_if.not_judged`, `what_if.windows_differ` and
  `what_if.floor_not_applied` warnings go to stderr with `--format json`; as text, the
  view says each with its fix; §5: the text names no version, and its note on how sure
  each `±` and range is says that it is one comparison of two runs and, with several
  values judged at once, that each verdict is stricter (from the `what-if` pull
  request);
- ADR-0042 §6: "stderr keeps them too" with `--format json`.

## Tests

| Test | Crate |
| --- | --- |
| `the_verdict_words_map_to_the_documents`, `every_standard_state_has_words`, `references_are_left_out_and_asides_kept` | `taktsim-run` (`text/words.rs`) |
| `the_varies_more_note_names_what_fired` (each cause and both), `the_unequal_totals_note_says_what_it_costs_and_the_fix`, `an_unknown_comparison_warning_is_its_message`, `a_row_that_does_not_match_never_prints_equal_values`, `the_remark_and_the_advice_agree_at_the_threshold`, `two_checks_of_one_metric_are_told_apart_by_their_data`, and `comparison`'s doc test | `taktsim-run` (`text/compare.rs`) |
| `a_fixed_break_against_a_varying_plant_is_judged` and `ignored_off_time_warns_of_unequal_totals`: the plain notes of the warnings the comparison gives | `taktsim-run/tests/compare_calendar_coverage.rs` |
| `a_value_without_its_error_bar_keeps_the_digits_that_matter`, `a_value_can_keep_more_places`, and the moved `an_error_bar_sets_the_digits`, `a_number_without_an_error_bar_keeps_a_few_digits`, `shares_are_percent_with_the_ends_kept_honest`, `times_are_in_the_largest_sensible_unit` | `taktsim-run` (`text/numbers.rs`) |
| `tour_4_compare_the_model_with_a_week_measured_on_the_line`: the answer first, the row that does not match, an empty stderr, the snapshots of both comparisons and of `--details`, the same JSON bytes with `--details` | `taktsim-cli/tests/compare.rs` |
| `tour_7_the_oee_and_the_plants_own_figure`: the ideal-time note, an empty stderr, the details line, the assumption without its reference while the JSON keeps it | `taktsim-cli/tests/compare.rs` |
| `compare_reads_each_stretch_of_the_plant`: "couldn't check" with its reason in plain words, the rows not used, the details; `the_reality_check_is_judged`: the plain notes of a spread that varies more and of a value the model holds constant | `taktsim-cli/tests/reality_check.rs` |
| `the_tutorial_uses_only_describe`, the Try it walks: every line the pages show is printed | `taktsim-cli` |
| The calendar comparison: the text without references, the document with them | `taktsim-run/tests/compare.rs` |
| `each_verdict_reads_in_plain_words`, `a_value_that_moved_never_prints_its_sides_the_same`, `the_sides_agree_with_the_difference`, `a_target_says_the_share_of_runs_and_its_range`, `a_pairing_that_could_not_be_made_is_said_with_its_fix`, `a_model_that_draws_nothing_says_its_values_the_same_in_both_runs`, `a_fix_is_given_once`, `a_window_counted_again_is_said`, `the_view_says_the_warnings_it_names`, and `what_if`'s doc test | `taktsim-run` (`text/what_if.rs`) |
| `the_answer_says_how_sure_its_own_values_are`, `a_model_that_draws_nothing_says_it_once`, `a_result_of_another_domain_still_reads` | `taktsim-run` (`text/run.rs`) |
| `tour_5_a_bigger_buffer`: the answer first, an empty stderr, the snapshots plain and with `--details`, the same JSON bytes with `--details`; `different_warm_ups_are_said_in_the_text` and `a_value_not_judged_warns_and_exits_0`: the warnings said in the view, on stderr only with `--format json`; `more_9_more_from_a_what_if`: the opening count is what the view lists | `taktsim-cli/tests/what_if.rs` |
| Every command of the Try it pages, printed as text, names no reference; `descriptions_name_no_reference` over `describe` and the committed schemas | `taktsim-cli/tests/support/pages.rs`, `taktsim-cli/tests/contract.rs` |
