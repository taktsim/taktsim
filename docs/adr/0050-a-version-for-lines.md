# ADR-0050: A version for lines, and the versions after it renumbered

- Status: accepted (2026-12-20, PR #179). Decisions 1 to 3 by the owner, explicitly:
  decided on 2026-12-20 and accepted by approving the pull request, whose description
  puts the questions; Decisions 4 and 5 by review
- Date: 2026-12-20
- Decided by the owner (2026-12-20), after the coverage pass of the same day
  ([`docs/coverage-2026-12.md`](../coverage-2026-12.md)): one new version, v0.3 Lines,
  directly after v0.2; the versions after it one number higher; nothing added to v0.2;
  and where each finding goes (Decisions 1 to 3). The acceptance criteria of the new
  items and the way the renumbering is written (Decisions 4 and 5) are engineering
  decisions, for the review. The order in Decision 3 amended by the owner on 2026-12-21
  (PR #187): order lists before stations that act together
- Blocks: v0.3 Lines, whose milestones are cut when it starts
- Amends: spec §1, §4, §11 and §15; the roadmap ("Later tiers", and six version
  numbers in v0.2's sections); the version numbers in ADR-0002, ADR-0003, ADR-0004,
  ADR-0006, ADR-0009, ADR-0013, ADR-0014, ADR-0015, ADR-0017, ADR-0019, ADR-0020,
  ADR-0021, ADR-0022, ADR-0025, ADR-0036, ADR-0038, ADR-0039, ADR-0041 and ADR-0044;
  a placement in ADR-0034, ADR-0035 §4 and ADR-0037; a note in ADR-0049's status line;
  the ADR index; the README;
  `docs/reality-check-v0.2.md`; concept pages 13 and 14; two doc comments in
  `taktsim-adapters`
- Spec: §2 (no principle is touched), §11 (release tiers); CLAUDE.md, "Roles" (scope
  is the owner's)

## Context

After v0.2 the spec had three versions before 1.0: v0.3 Calibrate, v0.4 Optimize and
v0.5 Plant. Each is about what one does with a model: fit it to data, search it for a
better design, scale it to a plant. None is about which kinds of line a model can
describe.

That vocabulary sat in a group without a version. When the owner slimmed v0.2 on
2026-12-05, Assembly, Split, BatchProcess, Conveyor, Store, materials and parts lists,
order lists and release control became "Line vocabulary", to be placed "when a line
being modelled needs a part of it". Nothing triggers that rule. Nobody outside the
project uses taktsim yet (owner, 2026-12-05), and the one public dataset in use
measures a single station (`docs/reality-check-v0.2.md`).

So on 2026-12-20 seven agents each took one kind of production line and checked what a
believable model of it needs against what taktsim has, what the spec plans and what is
in no plan. [`docs/coverage-2026-12.md`](../coverage-2026-12.md) is the record. In
short:

- Every kind of line can have a useful first model today, except a true job shop,
  whose routes are refused. Each needs a trick the modeller must know, and each leaves
  some of an engineer's questions closed.
- Five of the seven had a model refused for the same reason: a repair place beside the
  line, which only reworked units visit. ADR-0035 §4 names it as left out.
- Much of what makes a line its kind was in no plan at all: a paced line, several kinds
  of stop on one station, pallets and other shared things in limited number, a process
  time that follows a buffer's fill.
- Operators are a need on all seven lines, and the spec does not say which tasks need
  one.

The lead session merged the seven reports, and the owner decided what follows.

## Decisions

### 1. One new version, v0.3 Lines, directly after v0.2

| Before | After |
| --- | --- |
| v0.2 Agent | v0.2 Agent, unchanged |
| | **v0.3 Lines**, new |
| v0.3 Calibrate | v0.4 Calibrate |
| v0.4 Optimize | v0.5 Optimize |
| v0.5 Plant | v0.6 Plant |
| v1.0 Stable | v1.0 Stable, unchanged |

Calibrate, Optimize and Plant keep their names, their scope and their criteria, and
each gains what Decision 3 gives it.

**Why a version.** The existing versions are about what one does with a model, and
none is about which kinds of line a model can describe. The rule for the unplaced
group, "when a line being modelled needs a part of it", has nothing to trigger it. A
version has a start, an end and acceptance criteria.

**Why directly after v0.2** is question 1 below, with the case for the other order.
Its cost is in "Consequences": vocabulary built before the fitting tools exist can be
checked only with `compare`, hand-computed reference cases and public data.

### 2. Nothing is added to v0.2

v0.2 is about to be released and its scope is closed. Its scope, criteria, milestones
and status lines are not touched, nor is what the release pull request (PR #170)
changes: the crate versions, the changelog, `docs/releasing.md` and the lines it
edits in other files. What the pass found goes into v0.3 or later.

### 3. Where each finding goes

**v0.3 Lines**, in this order:

1. **Rework beside the line.** A rework loop may pass through a station that only
   reworked units visit. With it: inspection time and rates per variant.
2. **Assembly and Split.** Assembly joins parts from a parts list, with as much of
   products, materials and parts lists as it needs. Split makes one unit into many.
   Together they group pieces into a load and back.
3. **Stations that act together.** A paced line: one takt, its units advance together,
   and a breakdown or a planned stop at one station stops the group. And a changeover
   that a group of stations makes together. Both are new to the spec.
4. **Order lists with due dates**, and lateness and on-time delivery as results.

*Amended 2026-12-21 (owner, PR #187; noted with ADR-0052):* the order of items 3 and 4 is
swapped. Order lists (M24) come before stations that act together (M25): they help all
seven kinds of line and need item 2's products, while item 3 helps four kinds and is the
least settled design of the version, so last it cannot hold up the rest. Before all four
comes the agent interface (M21), part of v0.3 since the same day. What each item contains
is unchanged.

**v0.4 Calibrate** gains, because a fit against dated plant data needs them:

- several kinds of stop on one station: a list of failures, each with its own times,
  told apart in results;
- a start from a stated fill, until now on the roadmap under "Not placed in a tier";
- dated calendar exceptions for part of a day, the reality check's finding G2.

**v0.5 Optimize** gains, next to the Operator:

- what an operator is needed for (a changeover, a refill, clearing a stop, a repair, a
  manual station), and whether one task may need several operators: a detail the
  Operator's ADR must settle;
- shared things in limited number (pallets, fixtures, kiln cars and racks, jigs, a
  shared cleaning unit): a counted resource that a station must hold while it works,
  possibly across several steps, and that returns.

**v0.6 Plant** gains:

- a process time that follows a buffer's fill or the calendar (plant control);
- a note that the planned tool change after a stated number of cycles also covers
  consumables refilled at the machine.

**Stays unplaced**, "when a line being modelled needs it": the rest of "Line
vocabulary". That is BatchProcess, Conveyor, Store with replenishment, material units
(`kg`, `l`, `m`), lineage, release control (push, Kanban, CONWIP), and what of
materials and parts lists Assembly does not need.

**Written down as known gaps, in no plan.** The roadmap lists each with the kinds of
line that asked for it ("Known gaps, in no plan"): a route per part type and a counted
second pass through the same stations; a longest allowed waiting time after which a
unit is lost; lots judged by a sample; crews and jobs inside a station, and work that
travels with the unit; a work time that falls with the unit number; several attributes
per unit; parts in the unit's own sequence; a resequencing store; a limit on material
over an area; a tank or buffer for one product at a time; scrap caused by a stop; a
first-piece check after a setup; changeover families; a stated pack size so that
results convert; sequence quality and overtime as results; a changeover or a clean
after a stated number of units, or between two lots of one product; transport on a
fixed round with a timetable; lots that stay together from machine to machine while
scrap counts pieces; the number and the length of stops as results and as a check in
`compare`. That is nineteen. The list promises nothing. It keeps the pass from being
done twice.

The last four were not in the merged list the owner decided on. The review of this
ADR's pull request found them in the reports and in no table, and the working reports
are not kept, so they are written down here. Each lies near a planned item that does
not reach it, and the roadmap's entry says how far that item goes: v0.6's tool change
after a stated number of cycles, v0.6's transport resources, v0.3's grouping of
pieces into a load, and the scoring of a fit in v0.4. In the entry on crews, what
stays a gap beside v0.5's "one task may need several operators" is the work of a
station stated in labour hours and a duration that follows the size of the crew.

One finding of the pass was in no list when the owner decided: work that does not fit
the takt at a station of a paced line (the worker follows the unit, a helper comes, or
the line stops). The car-assembly report gives it the weight "blocks". The roadmap
writes it into the entry on crews and jobs inside a station; whether it belongs in a
version is the owner's to say.

**Two details to settle inside planned items, when they are built:** that units queue
on a Conveyor whose exit is blocked; and for BatchProcess, that a batch holds one
product, that its time may depend on its size, and that a changeover applies to it.

### 4. Acceptance criteria for what is placed

Spec §11 accepts a tier only on criteria that an automated test or a benchmark report
demonstrates. So each item placed here has one, written in the style of the rows
around it: a conservation statement, an "exactly when" statement, or a hand-computed
reference case.

- **v0.3 Lines.** What moves from "Line vocabulary" brings its criteria: per-material
  conservation on a reference model with a three-level parts list, scrap and rework,
  and every KPI against hand-computed reference cases. The component table's
  invariants for Assembly and Split become criteria. New ones: the inspection identity
  and conservation on a model with a repair station that only reworked units visit,
  and no rework loop of a generated model that comes to a standstill; an Inspection
  that applies to each unit exactly the times and rates of its variant; on a paced
  line, every unit of the group advances at the same instant, and the line does not
  advance while one of its stations is `down` (a breakdown) or `stopped` (a planned
  stop that counts as a loss, ADR-0041), nor while its exit is blocked or its stations
  are off on a calendar; a group that changes over together makes one changeover per
  change of variant, and none of its stations works a unit of the new variant before
  it has ended; exactly the units of an order list are released, and lateness and
  on-time delivery match hand-computed cases.
- **v0.4 Calibrate.** Each kind of stop follows its own times from its own random
  stream, and the kinds add up to the station's time down; a run started from a stated
  fill holds exactly the stated units at time zero, and conservation counts them; a
  resource is unavailable exactly when its calendar with its dated exceptions says so.
- **v0.5 Optimize.** A task that needs operators starts exactly when it holds as many
  as it needs, with a reference case of two machines that share one operator; a station
  that needs a shared resource works only while it holds one (it may hold one without
  working: while its unit waits, or while it is down); units held, units free and units
  on their way back add up to the declared number at every event, with a reference
  case of fewer pallets than places.
- **v0.6 Plant.** A tool change or a refill begins exactly after the declared number
  of cycles; a process time that follows a buffer's fill changes exactly when the fill
  crosses a declared level, and one that follows the calendar changes exactly at the
  declared times.
- **"Line vocabulary"** keeps the CONWIP cap, lineage on a three-level parts list, and
  the hand-computed reference cases.

The criteria say what must hold, not how a component is built. Keys, states, streams
and trace records are decided by the ADR of each item when it is built.

Choices the criteria and the spec's text leave open on purpose, each for the ADR of
its item:

- what starts a joint changeover, and whether its stations take the same time or each
  its own. Decided here is only that the group makes one changeover, with one end,
  before which no station works the new variant;
- where a stated fill is written (in the model or in the experiment), and so which
  hash covers it (ADR-0020 §8);
- whether a shared resource and an operator are one mechanism, and whether the way
  back of a shared resource takes time;
- which states of a station besides `down` and `stopped` hold a paced line.

### 5. How the renumbering is written

Every mention of v0.3, v0.4 or v0.5 as a taktsim version now names the new number,
so that a reader of one file alone gets the right version.

- **Spec and roadmap:** changed in place, each amendment marked "amended by ADR-0050"
  where it stands.
- **Accepted ADRs:** the number is changed in place, and the ADR's status line gains
  "version numbers after v0.2 amended by ADR-0050". Words that are quoted stay as they
  were said or printed: the owner's words of 2026-12-07 in ADR-0041 (with a note beside
  them), the sample output in ADR-0038 §13, and the "(v0.4)" that ADR-0049 quotes from
  the text of the time; the status lines of ADR-0038 and ADR-0049 say so.
- **Pages:** the README, concept pages 13 and 14, and `docs/reality-check-v0.2.md`,
  which also says where the owner has since placed its findings G2 and G7.
- **Code:** two doc comments in `taktsim-adapters`. No generated file changes.
- **Left alone:** a dependency's version; the generic examples of a reference in
  `crates/taktsim-run/src/text/words.rs`; commit messages and pull requests, which are
  history; `CONTRIBUTING.md`, a locked rule file (question 3); and what PR #170 touches.

## Amendments

Written where they belong, with this ADR's acceptance, each marked "amended by
ADR-0050":

1. **Spec §1**, in scope for v1: stations that act together and shared resources in
   limited number.
2. **Spec §4.** The ShiftCalendar paragraph and row: dated exceptions for part of a
   day (v0.4). The start of a run: a stated fill (v0.4). Materials: what v0.3 brings
   and what stays unplaced. The Machine row: a list of failures (v0.4). The Inspection
   row: time and rates per variant (v0.3). The Operator row: what its ADR settles
   (v0.5). After the component table: which rows come when, stations that act together
   (v0.3) and shared resources (v0.5). Routing: a rework loop through a station that
   only reworked units visit (v0.3); release control is not placed. Orders: v0.3. The
   KPI table: time down by kind of stop, on-time delivery, rates per material. "Plant
   extensions" is v0.6, its tool change also covers consumables, and it gains plant
   control.
3. **Spec §11.** The new row v0.3 Lines; the rows v0.4 Calibrate, v0.5 Optimize and
   v0.6 Plant with their new numbers, additions and criteria; in the v0.2 row, only
   the number in "moved from v0.4"; "Moved out of v0.2": the "Line vocabulary" row
   keeps what stays unplaced, and the Viewer row says v0.5.
4. **Spec §15**, optimizers: v0.4.
5. **Roadmap.** "Moved out of v0.2", "Not placed in a tier" and "The tiers after
   v0.2" rewritten; "Known gaps, in no plan" added; in v0.2's sections, the six
   version numbers that point at a later version and, at M15c, a note that order
   lists are placed since; nothing else there. The sentence that says how to read an
   old "v0.2" gains: for Assembly, Split and order lists, read "v0.3". That sentence
   covers ADR-0020, ADR-0023 §7, ADR-0025 §1, M6 and the comments in the code, which
   keep their words.
6. **ADR-0002, 0003, 0004, 0006, 0009, 0013, 0014, 0015, 0017, 0019, 0020, 0021,
   0022, 0025, 0036, 0038, 0039, 0041, 0044:** the version numbers, as in Decision 5.
   The ADR index's note on open decisions likewise. **ADR-0049:** a note in its status
   line on the "(v0.4)" it quotes; its text is unchanged.
7. **ADR-0034**, Context: order lists and on-time delivery are placed in v0.3.
   **ADR-0035 §4:** the repair bench beside the line is placed in v0.3. **ADR-0037**,
   open points: a start from a stated fill is placed in v0.4, with dated calendar
   exceptions. What those ADRs decide is unchanged.
8. **`docs/reality-check-v0.2.md`:** the version numbers, and where G2 and G7 are now
   placed. **README:** the table of planned releases and the two lines around it.
   **Concept page 13:** two runs are compared by `what-if` since v0.2, many designs at
   once in v0.5 (the page still said "from v0.4 on"). **Concept page 14:** v0.4.

## Consequences

- The next version after v0.2 is about lines. An agent that models a line with a
  repair bench, an assembly station, a paced line or an order book no longer needs a
  trick, once v0.3 is built.
- `calibrate` comes one version later. Until then a model is fitted by hand, as in
  v0.2, and the vocabulary of v0.3 is checked with `compare`, hand-computed reference
  cases and public data, not with fitted plant data.
- The one public dataset in use cannot check most of v0.3: it measures one station.
  The coverage page says what it can and cannot check.
- Some needs stay behind what a line asks. A machining cell waits for v0.5 for its
  pallets. A filling line waits for v0.6 for failures counted in running time, its
  largest gap. A batch plant gets Split in v0.3, but BatchProcess and material units
  stay unplaced. A true job shop stays out of reach: a route per part type is a known
  gap.
- Every later document says v0.4 for Calibrate, v0.5 for Optimize and v0.6 for Plant.
  Commit messages and pull requests before 2026-12-20 keep the old numbers.

## One-way doors

None is technical: no format, hash, interface or error name changes.

| Door | Commits to | Cost to reverse |
| --- | --- | --- |
| The numbers: v0.3 is Lines, v0.4 Calibrate, v0.5 Optimize, v0.6 Plant | every document, ADR and comment that names a version, and what readers of the README remember | before 0.3.0 is published: a pull request like this one, about thirty documents and no code. After: a published version number cannot be reused, so only the versions not yet published can still be renumbered |
| Lines before Calibrate | the order of the work | free until v0.3 starts; once it has started, what is built stays and the rest can still move |
| The content of each version (Decision 3) | the spec's table and the roadmap | moving an item is an edit of both, and the owner's to decide; free until its milestone is cut |
| The list of known gaps | nothing: it is a record, not a plan | free |

## Questions for the owner

The pull request that proposes this ADR (PR #179) puts these questions; the owner's
approval of it answers them as written here.

1. **Lines before Calibrate?** As decided on 2026-12-20: yes. The alternative is Lines
   after Calibrate. For Lines first: every kind of line studied needs a trick or is
   refused today, and a fit of a model that cannot describe its line fits the wrong
   thing. For Calibrate first: it is the step v0.2 points to, and vocabulary added
   before the fitting tools exist can be checked only with `compare`, reference cases
   and public data.
2. **The content of Lines** (Decision 3), and what Calibrate, Optimize and Plant gain.
3. **`CONTRIBUTING.md`** says the rule that pull requests are by invitation "is
   reviewed again at v0.3". It is a locked rule file and is not changed here. Left as
   it is, the review comes at Lines, the next version; if the review was meant to
   come with Calibrate, the line becomes v0.4.

## Open points

- The milestones of v0.3 are cut when it starts, with an ADR per item.
- Whether a shared resource and an operator are one mechanism is for the Operator's
  ADR (v0.5).
- What a believable model needs was judged from general knowledge of each kind of
  line. A plant that is modelled may show other needs; the list of known gaps is where
  they go.
