# ADR-0050: Versions for lines, for the viewer, and for people and stops, and the versions after them renumbered

- Status: accepted (2026-12-20, PR #179), Decisions 1 to 3 by the owner, 4 and 5 by review;
  condensed 2026-12-21
- Changed since by the owner on 2026-12-21 (PR #187: the order in Decision 3, and the agent
  interface first) and on 2026-12-22 (PR #233: v0.4 Viewer, before Calibrate, with
  playback), on 2026-12-23 (ADR-0061: no engine in the browser in v0.4) and on 2026-12-24
  (PR #312: v0.5 People and stops, before Calibrate; sharing without a version) and on 2026-12-25
  (special rules without Rust, first in v0.7; the content of v0.5, and Conveyor to v0.7) and on
  2026-12-27 (people missing by chance, in v0.6) and on 2027-01-01 (what each stop of a day cost,
  in v0.6, and what would overturn a change, in v0.7; the results of a run in the viewer, before the
  fitting; that they are the first part of v0.6 is by review; how the fitting is proved) and on
  2027-01-02 (the viewer's three places, in v0.7, and the viewer on a phone); the text
  below is what holds now
- Full text, with every place that was amended:
  `git show 33f4d47:docs/adr/0050-a-version-for-lines.md`

Code and other records cite the decisions by number, so they stay as they were.

## Context

The versions after v0.2 were about what one does with a model: fit it (Calibrate), search it
for a better design (Optimize), scale it to a plant (Plant). None was about which kinds of
line a model can describe. That vocabulary waited in a group "to be placed when a line being
modelled needs it", and nothing triggers that rule.

On 2026-12-20 seven agents each checked what a believable model of one kind of line needs
([`docs/coverage-2026-12.md`](../coverage-2026-12.md)). Every kind has a useful first model
today, except a true job shop, but each needs a trick the modeller must know. Five of seven
had a model refused for the same reason: a repair place beside the line.

## Decisions

### 1. Three new versions after v0.2: v0.3 Lines, v0.4 Viewer, v0.5 People and stops

All three are new. Calibrate, Optimize and Plant, which were v0.3 to v0.5 and moved up by one
number on 2026-12-20, 2026-12-22 and 2026-12-24, are v0.6, v0.7 and v0.8. They keep their names,
scope and criteria, but for what moves below. v0.2 and v1.0 are unchanged.

Lines comes before Calibrate because fitting a model that cannot describe its line fits the
wrong thing. The price: `calibrate` comes one version later, and what v0.3 adds can be checked
only with `compare`, hand-computed reference cases and public data.

The viewer comes before Calibrate because the owner wants to see the line first (2026-12-22).
Until then it was due "no later than" Optimize. It has a recording of the
run that the browser plays (ADR-0061, in place of an engine in the browser), line and station
levels, state glow and live reload, and **playback with scrubbing, which moves here from
Optimize**: a station glows by its state, and a state belongs to a moment of the run, so without
a clock to move the viewer could show one moment only. The comparison views and parameter
editing stay with Optimize; the detail level, which shows a fit, comes with Calibrate. v0.4 also
brings two additions to order lists, a release rule by priority and the share on time and in
full, because a patch of 0.3 may not add them (ADR-0031 §7). The milestones are in the roadmap ("v0.4 Viewer").

The price: fitting a model to data comes another version later, by the time playback takes too,
and until then a person fits by hand with `compare`; and a laptop to measure the viewer on is
needed for v0.4 (ADR-0010, amended 2026-12-22).

**People and stops come before Calibrate** (2026-12-24) for the same reason as Lines: all seven
kinds of line need operators, and a model without them can match today's output and still predict
a change wrongly. `explain` moves with them from Optimize: once people and pallets are in the
model they can be the bottleneck, and Calibrate has to justify its changes with it (spec §6).

The price: `calibrate` moves back a third time. For a line that waits for nobody, Calibrate first
would have done no harm.

### 2. Nothing is added to v0.2

### 3. Where each finding goes

**v0.3 Lines:**

1. **Rework beside the line.** A rework loop may pass through a station that only reworked
   units visit. With it: inspection time and rates per variant.
2. **Assembly and Split.** Assembly joins parts from a parts list, with as much of products,
   materials and parts lists as it needs. Split makes one unit into many. Together they group
   pieces into a load and back.
3. **Stations that act together.** A paced line: one takt, its units advance together, and a
   breakdown or a planned stop at one station stops the group. And a changeover that a group
   of stations makes together.
4. **Order lists with due dates**, and lateness and on-time delivery as results.

**The order they are built in** (*amended by the owner, 2026-12-21, PR #187*): first the agent
interface (M21), then items 1 and 2, then item 4 (M24), then item 3 (M25). Order lists help
all seven kinds of line and need item 2's products. Stations that act together help four and
are the least settled design, so last they cannot hold up the rest.

**v0.5 People and stops** (owner, 2026-12-24; content settled 2026-12-25), in this order:

1. **Several kinds of stop on one station**, told apart in results, each counted in calendar
   time, running time or cycles (a tool change, a consumable refilled at the machine, a clean).
   The three ways to count change one part of the format, so they come together. With them, the
   number and the length of stops, as results and in `compare`: that is what a plant's log holds.
2. **People**, in groups with tasks, shifts and one walking time; several groups may do one task.
   Exact distances wait for transport (v0.8): in a small calculation of nine made-up cases, one
   average came within 6 % of them.
3. **Shared things in limited number** (pallets, fixtures, kiln cars and racks, jigs, a cleaning
   unit): a station must hold one while it works, possibly across several steps; then it returns.
   With them, one command that runs a value at several settings: "how many are enough" is what
   one asks of people and pallets.
4. **`explain`**, which tries changes and ranks them by what they gain. Rejected: only reading
   where the time went, since the busiest station need not be where a change brings most.

Each part includes what the viewer shows of it, and so does every later version.

**v0.6 Calibrate** begins with the results of a run in the viewer: the date and time of a moment,
the orders, the OEE, the kinds of stop and the shifts, with two fixes. Today a person finds the
results only in what `run` prints, and the date and time of a moment nowhere. The owner decided what
the step contains and that it comes before the fitting (2027-01-01). That it is the first part of
v0.6 follows from the version rules and is an engineering decision: a patch of 0.5 only fixes
(ADR-0031 §7), and a version of its own would move Calibrate, Optimize and Plant a fourth time for a
small step.

v0.6 also gains a start from a stated fill; dated calendar exceptions for part of a day;
the time of an order as a check in `compare`; and people who are missing by chance, a share stated on
a group (owner, 2026-12-27). Its last step is what each stop of a day cost, and how many parts are
missing that no stop explains (owner, 2027-01-01). It comes last because it needs fitted cycle
times: without them it takes the model's error for missing parts.

**v0.7 Optimize** begins with special rules without Rust (owner, 2026-12-25): typed conditions
in the model that read the line and say when a station starts and stops, which unit is next, where
it goes and how fast the station works. They come before `optimize`, which should search the
numbers in them. They do not come before Calibrate, because neither real line checked so far
needed one. With them come a process time that follows a buffer's fill or the calendar, and
CONWIP, both from v0.8, and beside them **Conveyor**, from v0.5: it belongs beside the rule that
slows a machine as the belt behind it fills. Until then a Machine with room for many units stands
in for it, but not for a belt that stops. The price: `optimize` comes about two milestones later.
Right after `optimize` comes what would overturn a change that somebody already wants (owner,
2027-01-01): a simpler one that brings as much, and how far each number may be off.
Rejected: a key of its own for each rule, since each new rule would wait for a release; and
program code in a model, since a model is data and mistakes in code show only during a run.

In v0.7 the viewer gets three places, Answer, Line and Numbers, and works as well on a phone (owner,
2027-01-02).
Rejected: a mode of the viewer for each kind of person, since people change roles, two of them
would see different things, and a simple mode tends to hide how sure an answer is.

**v0.8 Plant** gains Store with replenishment and release control (push, Kanban), unplaced until
2026-12-24.

**Stays unplaced**, "when a line being modelled needs it": BatchProcess, material units (`kg`,
`l`, `m`), lineage, and what of materials and parts lists Assembly does not need. **Data sharing
and the parameter library** leave Calibrate and are unplaced too, until taktsim has users outside
the project who want to share: they need a service in the EU, a lawyer's review and at least five
contributing organisations.

**Known gaps, in no plan**, are listed in the roadmap with the kinds of line that asked, so
that the pass is not done twice. The list promises nothing. Work that does not fit the takt at
a station of a paced line is among them; whether it belongs in a version is the owner's to
say.

**Two details to settle when a part is built:** units queue on a Conveyor whose exit is
blocked; and for BatchProcess, a batch holds one product, its time may depend on its size, and
a changeover applies to it.

### 4. Acceptance criteria for what is placed

Each item placed has a criterion that a test can show, in spec §11: a conservation statement,
an "exactly when" statement or a hand-computed reference case. They say what must hold, not
how a component is built. Left open on purpose, for the ADR of each item:

- what starts a joint changeover, and whether its stations take the same time. Decided is only
  that the group makes one changeover with one end, before which no station works the new
  variant;
- where a stated fill is written, and so which hash covers it (ADR-0020 §8);
- how people and shared resources become one mechanism inside, and whether the way back of a
  shared resource takes time;
- which states of a station besides `down` and `stopped` hold a paced line.

### 5. How the renumbering is written

Every mention of Calibrate's, Optimize's or Plant's version names the new number, changed in
place, so that a reader of one file alone gets the right version. Words that are quoted stay
as they were said: the owner's of 2026-12-07 in ADR-0041, and the "(v0.4)" that ADR-0049
quotes. Commit messages, pull requests and releases keep the numbers of their day: before
2026-12-20 Calibrate is v0.3 there, v0.4 until 2026-12-22 and v0.5 until 2026-12-24.

## Owner's answers (2026-12-20)

1. Lines before Calibrate: yes.
2. The content of Lines, and what the later versions gain: as in Decision 3.
3. `CONTRIBUTING.md` says that "pull requests by invitation" is reviewed again at v0.3. Left
   as it is, so that review comes with Lines.

On 2026-12-22, asked whether to swap the viewer and Calibrate so that the line can be seen
first: yes. Playback, the additions to order lists and the place of the detail level were
proposed the same day; the owner's approval of PR #233 decides them.

On 2026-12-24, asked whether to put workers and realistic stops before automatic fitting, as
v0.5, with the data-sharing service waiting for outside users: yes, as proposed.

On 2026-12-25, asked when special rules without Rust should come (in v0.7 before `optimize`, right
after v0.5, or not for now): in v0.7, before `optimize`. The same day, asked to approve the content
of v0.5 above, with Conveyor moved to v0.7: yes.

On 2027-01-01, asked whether what each stop cost should be the last step of v0.6, and what would
overturn a change should follow `optimize` in v0.7, both as commands and in the viewer: yes. The same
day, asked whether the date and time, the orders, the results per station and shift and two small
fixes should come to the viewer as a small step before Calibrate, which then starts a little later,
with the spread over many runs staying in v0.8: yes.
Then, asked to approve the cut of v0.6 into M41 to M52, without a 0.5.1 and with the fitting
proved on generated lines and two public logs in place of a benchmark set: yes. With it,
included files that bring their own materials and products leave v0.6 until a user needs them.

## Hard to reverse

Nothing technical: no format, hash, interface or error name changes.

| Decision | Reversing costs |
| --- | --- |
| The version numbers | about thirty documents, until 0.3.0 is published; then only the numbers not yet published can move |
| Lines before Calibrate | free until v0.3 starts; then what is built stays |
| The viewer before Calibrate | free until v0.4 starts; then what is built stays |
| People and stops before Calibrate | free until v0.5 starts; then what is built stays |
| Special rules before `optimize` | free until v0.7 starts; then what is built stays |
| The content of each version | an edit of the spec and the roadmap; the owner decides |
