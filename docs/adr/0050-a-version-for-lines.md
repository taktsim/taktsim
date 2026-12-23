# ADR-0050: A version for lines, then one for the viewer, and the versions after them renumbered

- Status: accepted (2026-12-20, PR #179), Decisions 1 to 3 by the owner, 4 and 5 by review;
  condensed 2026-12-21
- Changed since by the owner on 2026-12-21 (PR #187: the order in Decision 3, and the agent
  interface first) and on 2026-12-22 (PR #233: v0.4 Viewer, before Calibrate, with
  playback) and on 2026-12-23 (ADR-0061: no engine in the browser in v0.4); the text below is what
  holds now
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

### 1. Two new versions after v0.2: v0.3 Lines, then v0.4 Viewer

Both are new. Calibrate, Optimize and Plant, which were v0.3 to v0.5 and from 2026-12-20 v0.4
to v0.6, are v0.5, v0.6 and v0.7. They keep their names, scope and criteria, but for the
viewer's playback and detail level, below. v0.2 and v1.0 are unchanged.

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

**v0.5 Calibrate** gains several kinds of stop on one station, told apart in results; a start
from a stated fill; dated calendar exceptions for part of a day.

**v0.6 Optimize** gains what an operator is needed for, and whether one task may need several
(the Operator's ADR settles both); and shared things in limited number (pallets, fixtures,
kiln cars and racks, jigs, a shared cleaning unit): a counted resource that a station must
hold while it works, possibly across several steps, and that returns.

**v0.7 Plant** gains a process time that follows a buffer's fill or the calendar; and its tool
change after a stated number of cycles also covers consumables refilled at the machine.

**Stays unplaced**, "when a line being modelled needs it": BatchProcess, Conveyor, Store with
replenishment, material units (`kg`, `l`, `m`), lineage, release control (push, Kanban,
CONWIP), and what of materials and parts lists Assembly does not need.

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
- whether a shared resource and an operator are one mechanism, and whether the way back of a
  shared resource takes time;
- which states of a station besides `down` and `stopped` hold a paced line.

### 5. How the renumbering is written

Every mention of Calibrate's, Optimize's or Plant's version names the new number, changed in
place, so that a reader of one file alone gets the right version. Words that are quoted stay
as they were said: the owner's of 2026-12-07 in ADR-0041, and the "(v0.4)" that ADR-0049
quotes. Commit messages, pull requests and releases keep the numbers of their day: before
2026-12-20 Calibrate is v0.3 there, and v0.4 until this change of 2026-12-22.

## Owner's answers (2026-12-20)

1. Lines before Calibrate: yes.
2. The content of Lines, and what the later versions gain: as in Decision 3.
3. `CONTRIBUTING.md` says that "pull requests by invitation" is reviewed again at v0.3. Left
   as it is, so that review comes with Lines.

On 2026-12-22, asked whether to swap the viewer and Calibrate so that the line can be seen
first: yes. Playback, the additions to order lists and the place of the detail level were
proposed the same day; the owner's approval of PR #233 decides them.

## Hard to reverse

Nothing technical: no format, hash, interface or error name changes.

| Decision | Reversing costs |
| --- | --- |
| The version numbers | about thirty documents, until 0.3.0 is published; then only the numbers not yet published can move |
| Lines before Calibrate | free until v0.3 starts; then what is built stays |
| The viewer before Calibrate | free until v0.4 starts; then what is built stays |
| The content of each version | an edit of the spec and the roadmap; the owner decides |
