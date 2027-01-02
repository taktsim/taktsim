# ADR-0077: What each stop of a day cost

- Status: accepted (2027-01-02, PR #381)
- Blocks: M51
- Amends: spec §4, §5; ADR-0019 §3, §7; ADR-0020 §8; ADR-0067 §2, §3, §5, §6; ADR-0068 §4
- Evidence: `benchmarks/statistics/adr-0077/`

## Context

"We had eleven stops yesterday and made 401 parts. Which one hurt, and was that all?"

```sh
taktsim stop-costs line.fitted.yaml march.csv --checks line.checks.yaml --day 2026-03-17
```

## Decision

### 1. Stops at stated times: the section `recorded`

```yaml
recorded:
  - {at: weld, stop: jam, times: [{from: "2026-03-17T07:12:00+01:00", lasts: 14min}]}
  - {at: weld, times: [{from: "2026-03-17T12:05:00+01:00", lasts: 40min}]}   # of no kind
  - {at: weld, stop: short, drawn: true}
  - {at: saw, times: []}
```

- **Outside the system hash,** as `orders`, `exceptions` and `fill`: another day does not end a certificate.
  In the main file only, needs `experiment.start`; `--set` does not reach it.
- **A station that is named draws none of its own stops in the whole run,** of `stops` or `mtbf`: what is
  listed are all it had. `drawn: true`, in place of `times`, leaves one kind drawn that the plant never lists,
  such as stops under two minutes. The warning `model.stops_not_drawn` names kinds without an entry.
- `lasts` is as in the plant's list (ADR-0067 §7): without time off, with the wait for people. **The stop ends
  when the list says,** `down`, or `stopped` if planned. It holds the people of its `by`, once free, to its
  end, and never waits.
- Of two that overlap, the second goes on to its own end only. One in time off begins after it.
- Breaks and planned stops of the calendar are played too; their reasons stay out of the checks.
- Refused: an unknown station or kind, two entries for the same, a length of zero. Times outside the run are
  not played; `model.recorded_outside_run` warns if all are.
- Setting or fitting a value of stops that are not drawn is refused: `model.stop_not_drawn`, with its path.

### 2. The command

- It writes the section from data and checks: an entry for each station with a check of stops. Kinds come
  from the checks; a reason that only `stops(<id>)` names is of no kind. `--drawn weld.short` leaves a kind
  drawn, and is refused if the data have rows of it.
- **The answer names stations and kinds still drawn.** `compare` cannot check `mtbf`;
  written as `stops` it can.
- The count is the one `throughput` check of a Sink, or that of `--metric`. `periods` says what a day is;
  `--day` takes its date, or a time in it; without it, the last with rows.
- **The replay runs from `experiment.start` to the end of that day,** through the days before, so the line
  starts as the evening left it. `fill` is for the first. A calendar's shifts go on as far as the data, whatever the horizon.
- `--seed` (1..20), `--max-stops` (20, the longest; others are named), `--max-seconds`.
- Exit 5 when §3 gives no answer, 3 when time ran out, else as `compare`.

### 3. First the ordinary days

- **Ordinary are the days before, each with its own stops.** The first one without `fill`, those in `except`
  and those without any row are only played. A day with rows and no stop had none.
- For each check but those of stops, and of the states `down`, `stopped` and `unattended` at stations of §1,
  which are given, the mean of the daily gaps to the plant is judged by `compare`'s rule.
- **Unless every check is shown within its threshold, there are neither costs nor missing parts,** but
  `cannot_tell_yet` with the reason (`differs`, `not_shown_within`, `too_few_days`) and the value.
- At least 10 such days. No certificate replaces them.

### 4. Missing parts

- **Missing = the day's gap − the usual gap,** the one per planned hour of the ordinary days, times the
  hours H of this day: those in which any station has working time. `stop_costs.uneven_hours` names a station that
  worked another share of them than usual.
- Its 95 % interval: that of one more day, t · s · √(1 + 1/p). In the spread s, what each of the p
  ordinary days strays counts times H/h or √(H/h), the larger one, with h its own hours.
- The answer is `missing` above zero, `more_than_explained` below, else `explained`: "19 more than usual;
  usually 3".
- **The runs alone must not judge it:** with a cycle time 1 % too short they found
  some on 41 % of good days, this rule on 3 %.
- **An incomplete list looks like missing parts:** with a tenth of the stops not listed, on 13 % of days. So an
  unlisted stop is named first, and `stop_costs.uneven_days` warns if the gaps of
  the ordinary days vary more than the runs: a ratio of variances above the 95 % point of χ²/(p − 1). It refuses
  nothing: a good model sets it off in 6 % of cases.

### 5. What a stop cost

- **The parts the day makes more without it, all others as recorded,** to the end of that day.
- Later stops stay at their times, though the line would jam more. So the cost is too high, by 10 to 44 % in
  trials. The result says so, without a number.
- Its people are free from its start, for work that is not recorded.
- **A second cost, `if_waiting`, stands beside it where others may have waited for the same people:** "4
  parts, or 7 if the jam at the saw was waiting for them". One waited if it began while the whole group was at
  earlier stops and ended after the first of them was free. The rest of it is its work. Without the stop, the
  group does the same work in the same order.
- Only for a group whose tasks are all recorded stops, none
  `drawn`, each for one person of this group alone; and if in that queue nobody has time off and no two
  begin at once. Else a word says why not. The stops are sorted by the larger of their two costs; all else goes by the first.
- **Each has a 95 % interval for that day,** not for the average: t · s · √(1 + 1/n) over n seeds, each by
  itself, if the model is right and, for the first, no other waited.

### 6. The sum

The costs need not add up. Beside the sum stands what all cost together, from runs without any, and why: in
a smaller sum one stop hid behind another, in a larger one parts are won twice. `--without 3,5` plays
the day without both.

### 7. Trace, results and document

- A stop of no kind is kind 65,535 in tag 55, without a name in tag 54. Older traces stay valid.
- `stops`, `stop_length` and `stop_share` exist for each station in `recorded`. A stop of no kind counts in
  the totals and in a row `stop: (none)`, which no kind can be called.
- `taktsim-stop-costs/1`, an open record: `counted`, `replayed`, `answer`, `reason`, `missing`, `usual_gap`,
  `ordinary_days` with each check's gaps, `stops` with row, cost and `if_waiting`, `all_together`,
  `one_by_one`, `without`, `still_drawn`, `not_tried`, names that no check uses, hashes.

### 8. In the viewer

`--view`, as in `explain`; striking out stops is `--without`.

### 9. What it has to reach

Fixed before the code, on the first 20 lines of ADR-0073's `lines.csv`, fitted as there, with 20 ordinary
days and 10 judged ones, each played right after these 20:

- At least 16 lines pass §3; `missing` on at most 16 of 200 judged days, 15 of 180, 14 of 170 or 160.
- With the bottleneck 10 % slower that day, `missing` on at least 160 of 200, no answer being a miss. The
  interval holds the true loss on at least 90 % of the judged days.
- The intervals of the costs hold for at least 90 % of the stops.
- By hand, without chance: one stop that hides another, and two for one fitter.

A miss changes the rule, never the seeds or limits.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 per station | per kind | stops of another name would be played twice |
| §5 two numbers | the second alone | wrong where there was a second fitter |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `recorded`, its keys, what it switches off | a breaking format change |
| Outside the system hash | fitted models lose their link |
| Kind 65,535, the row `(none)` | a new message format |
| The command, its flags, exit codes, warnings and errors; the document | scripts and agents |
| What "cost" and "missing" mean, by planned hours too | other numbers for a day |
