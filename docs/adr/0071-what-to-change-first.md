# ADR-0071: What to change first

- Status: accepted (2026-12-27, PR #333); §2 amended: in the order of trying,
  the waits of all stations for the same people or equipment count together
- Blocks: M38
- Amends: spec §5 and §14; ADR-0019 (one more command)

## Context

"What should we improve first?" is the question people have before they know which one to ask.
Reading where the time went does not answer it: in a line with four pallets the presses are the
busiest, and a fifth pallet brings twice as much as a faster press. One has to try. By hand that is a
run and a `what-if` for each idea, and picking the best of twenty differences is right far less often
than each of them.

```sh
taktsim run line.yaml --seed 1..20
taktsim explain <experiment-id>
```

## Decision

### 1. A command on a stored run

`explain <ID>` starts from a run or an experiment, because it says what the line does today and with
which seeds. `--metric` names the one value that is to get better; without it, the parts per hour of
the only Sink. With several Sinks one has to be named (`explain.which_metric`). A metric whose better
direction depends on the line, such as how much a station works, is refused (`explain.no_direction`).
So is a run of another version of taktsim (`explain.other_version`): a gain would also be what changed
between the two.

### 2. The changes

- **What a plant can work on, one small step each:** a time or a rate a tenth lower, a number of
  people, pieces or places a tenth higher and by one at least. A distribution keeps its shape: its
  times are all a tenth shorter. The values of one thing change together, such as the cycle times of
  all variants. Each kind of stop is a change of its own. Which keys count is written beside the
  components (`Domain::improvements`), so a new component brings its own. Left out: `mtbf`, since
  rarer failures gain much what shorter ones do; a second place in a station of one, which is a
  second machine; and the limits under `control`, which are settings.
- **What the run rules out is not tried** (`no_time_lost`): a changeover that never came, people
  nobody waited for, a buffer that was never full. The run must show exactly zero, no small number:
  how much a loss matters is what trying is for.
- **The others are tried in the order of the share that the run shows for them,** of time or of
  units, up to `--max-changes` (20) and `--max-seconds`. For people and
  equipment the waits of all stations are added up: a group that ten stations wait for a little may
  cost most. For a buffer or a Source it is the longest wait of one station, since the stations before
  a full buffer lose the same time together. A count, such as of changeovers, only says whether there is anything. What a budget leaves out
  is named, since the best might be there.
- **Each try is the run or the experiment that `run --set …` makes,** with the seeds of the base:
  the same id, stored, reused. Under a precision target each has its own sequence from the first
  seed, of at most ten times the runs of the base. One that needs more is left out by name
  (`too_many_runs`), and the others go on.
- A change whose run fails, such as a line that then stands still for good, is an entry that says why.
- No model file is touched, and costs are not known: the answer says that a step is not a price.

### 3. What may be concluded

- Each change is compared with the base and with every other, paired by seed (ADR-0038 §3). In steady
  state all are counted from one time on, as `sweep` does (ADR-0070 §3).
- **`leading` is every change that no other is significantly better than.** The order follows that
  first and the gain second, so the first entry never has a better one behind it.
- **The promise, at 95 % for the whole answer:** each gain called better or worse is so, and the
  change that brings most of those tried and judged is among the leading ones. It takes n gains and the
  differences of the true best with the n − 1 others, whichever that is: 2n − 1 for n changes, and
  not the n(n + 1)/2 that are looked at. Bonferroni over these. Which of two that are both not the
  best is the better one (`behind`) is judged at the same level, but is not part of the promise.
- **The answer is one word:** `one` (the first brings most), `several` (one of the leading ones does,
  and which cannot be told: more seeds help), `none` (nothing is shown to help) or `not_judged`,
  such as with one run of a model that draws random numbers.
- **A gain that is the same in every run** of a model that draws random numbers has no interval, so
  it is not judged: nothing says how sure it is. It happens where a constant station holds the line
  back, and more seeds do not change it. As long as no other change is shown to help, the answer is
  then `not_judged` and never `none`, and such changes come first,
  unless one has a verdict against another change and stands among the leading ones.
- The intervals are those of `what-if`. For strongly skewed values over few runs they are too narrow,
  so a wrong gain is more frequent than stated.

### 4. The document `taktsim-explain/1`

An open record: the metric with today's value, `answer`, `changes` (its values as `--set` takes them,
id, gain, `standing`, `behind`, and as `evidence` what the base's run shows of it), `not_tried` by
reason, and `error_rate`. `json-summary` prints the same document.

### 5. The text

The first five, or all leading ones up to ten, with the gain and its `±`; the answer in a sentence;
the evidence for the first; what it holds for. `--details` adds every change with its `--set` and id.

### 6. Errors and exit codes

Those of `run`; 3 when time ran out, with the answer for what was tried. A failed change is no error.
New: `explain.which_metric`, `explain.metric_rows`, `explain.no_direction`, `explain.other_version`,
`explain.provenance` (as `compare.provenance`), the warning `explain.not_judged` and the progress line `explain.change`.

### 7. In the viewer

`--view` prints the answer and then shows the first run of the base, as `view --run` does, with the
answer on it: a number, at every distance, on the components of the first changes; the list of them
beside the drawing; and a click away the station with the gain and the evidence. It is the
run that was explained, so nothing on the page can be out of date with the answer. The base must
have kept its trace, which is checked before anything is tried. `--port` and `--no-open` are those of
`view`. The answer reaches the page as a frame of its own (ADR-0063 §2).

The first changes are all that are leading, at most ten, and others that are shown to gain until
there are three. If nothing is judged they are up to three that gain the same in every run, and if
nothing is shown to gain there are none. Each has its number and its values as in the
printed answer.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a stored run | a model file | without a run there is no evidence and no seeds, and it would be a second `run` |
| §1 no direction for some | a flag for the direction | that something is to change says nothing on whether that helps the line |
| §2 trying | reading the busiest station, or the longest waits | wrong in the first example one meets; the evidence is shown beside the gain instead |
| §2 the same small step for all | steps of a size one can set | the ranking would be of the sizes; `sweep` tries sizes |
| §2 one change at a time | pairs of changes | their number; explain the line again after the first change |
| §3 2n − 1 | every two changes, as `sweep` | twenty changes would share the 5 % by 210 instead of 39: wider for a promise nobody reads |
| §3 leading ones | always one winner | it would be luck where two are alike |
| §7 a flag of `explain` | `view` that reads the document | the page could show another run than the one explained |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `explain`, `--metric`, `--max-changes`, `--view` | scripts and agents that call it |
| `taktsim-explain/1` and its words for `answer`, `standing`, `reason` and `what` | a new version of the document |
| The error and warning names of §6 | scripts and agents that read them |
| The size of a step, and one error rate over 2n − 1 differences | another ranking or other verdicts for the same run |
