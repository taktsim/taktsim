# Roadmap

Derived from [spec.md](spec.md) section 11. A tier ships only when every
acceptance criterion in its row is demonstrated by an automated test or a
benchmark report. Milestones are ordered: each builds only on the ones
before it, and each ends with green CI on every tier-1 platform
(ADR-0010: Windows x86-64, Linux x86-64 and ARM64). A milestone
does not start while an ADR it depends on is proposed.

This page says what is next first, and one line about each finished
milestone last. The full plans of the finished ones are in Git:
`git show 33f4d47:docs/roadmap.md`.

## Next steps (2027-01-01)

Released: v0.1.0 (2026-12-06), v0.2.0 (2026-12-20), v0.2.1 (2026-12-21),
v0.3.0 (2026-12-22, without a macOS build: owner, PR #234), v0.3.1
(2026-12-23, fixes only), v0.4.0 (2026-12-25) and v0.5.0 (2026-12-31); how each
went is in [`docs/releasing.md`](releasing.md). Every milestone of v0.1 to v0.5 is done.

**Next: v0.6 Calibrate** (M41 to M52, "v0.6 Calibrate: first, the results in the
viewer" below). What came out of a run comes into the viewer (M41 to M44) while the
plant's data are prepared beside it (M45 to M48); the fitting follows.

The container image
is published for 0.3.0, 0.3.1, 0.4.0 and 0.5.0 (PR #235, ADR-0059); each publishing is the
owner's step ([`docs/releasing.md`](releasing.md)).

Waiting for the owner (do not do without a go-ahead): making
`benchmarks (instruction counts, > 10 % regression fails)` a required
check in the `main` ruleset; trademark search; legal entity; the review of
"pull requests by invitation", which `CONTRIBUTING.md` says comes at v0.3
(ADR-0050, question 3).

## Parallel tracks

Milestones that need nothing from each other may be built side by side
(owner, 2026-10-25 and 2026-12-06). Each track has its own branch, pull
request and ADR number. A track does not edit the roadmap, the ADR index or
CLAUDE.md; the lead session integrates. A Try it step that needs another
track's milestone is done when that milestone lands.

In v0.6 there are two: M41 to M44 and M45 to M48, each in its own order. The design
of M49 may begin beside them.

## The viewer goes along

From v0.5 on, a milestone that changes what a model can say or what a run
tells also changes the viewer (owner, 2026-12-25). Its plan says what the
viewer shows of it, and the milestone is done when the viewer shows it: in
German and English, in both themes, and readable without colour (spec §14).

**What the commands show** (owner, 2026-12-27). A person can see a line move
(`view`, also a stored run with `--run`), what to change first
(`explain --view`) and the flow as a diagram (`render`). Four pictures are missing, and each has its version:

| Command | The picture | Version |
| --- | --- | --- |
| `what-if` | two versions of a line side by side; the first of the four to be built | v0.7 |
| `sweep` | a curve over the settings | v0.8 |
| `compare` | the model against the plant | v0.8 |
| `run` with many seeds | the spread over the runs, and a jump to the worst of them; the viewer plays one run | v0.8 |

What each stop of a day cost (v0.6) and what would overturn a change (v0.7) are new:
each is a command first, whose result an agent can read, and then a view in the
viewer, in the same version (owner, 2027-01-01).

What `run` prints about one run, the viewer shows only in part: the orders, the
OEE, the time lost to each kind of stop and the shifts are missing. They come
before the fitting (owner, 2027-01-01), as M43 and M44, after the real date and
time (M42). They are lists of numbers, not the result charts of v0.8.

**Three places, for everybody** (owner, 2027-01-02; v0.7). The viewer was made around
one run, and most of the pictures above are not about one run. So the page gets three places:
**Answer** (what helps most, how sure that is, whether it pays off), **Line** (the running
line, one version or two) and **Numbers** (everything in detail). There are no modes for
different people: a decision maker starts at the answer, an engineer at the line, and both see
the same. From then on a part of the viewer is done only when it also works by touch on a small
phone held upright, with little on the screen at once. Landscape is not designed for.

`validate`, `trace query`, `store`, `describe` and `schema` stay text, on
purpose: an error with its place and its fix, exact events, housekeeping and
reference gain nothing from a picture. The warnings of `validate` are the
exception: who looks at the page must see them too (M41).

---

## v0.3 Lines

Scope (owner, 2026-12-20; ADR-0050): **which kinds of line a model can
describe.** Seven kinds of line were checked against taktsim
([`docs/coverage-2026-12.md`](coverage-2026-12.md)): each has a first model
today, except a true job shop, but each needs a trick the modeller must
know. v0.3 retires the tricks that most lines share: a repair bench beside
the line, parts joined by a parts list and split again, orders with due
dates, and stations that act together. Its acceptance criteria are spec
§11's row "v0.3 Lines"; `calibrate` comes after it (v0.6), so each item is
checked with `compare`, hand-computed reference cases and public data.

Status: built; its release is M26. The owner decided the cut below on
2026-12-21 (PR #187): the order, the agent interface as M21, and what a
value with almost no data reads as. Each milestone's ADR is written when the
milestone starts, from 0052 on. The milestones continue v0.2's numbers, one
at a time, each ending with a step on the Try it page.

| Milestone | What a user can do after it | Size | Lines it helps |
| --- | --- | --- | --- |
| M21 | an agent asks for the part of a result it needs, and reads its next step from fields | large, three PRs | every line, through the agent |
| M22 | a repair bench beside the line; inspection that depends on the variant | medium | electronics, machining, car assembly, batch process, low-rate assembly; heavy clay |
| M23 | parts joined by a parts list; one unit split into many; pieces grouped into loads and back | large, two PRs | all seven but machining |
| M24 | this week's orders, with which are late and the share on time | medium | all seven |
| M25 | a paced line; a changeover the line makes together | large, two PRs | car assembly, low-rate assembly; electronics, bottling |
| M26 | the v0.3 release | small | |

**The order** (owner, 2026-12-21). ADR-0050 agreed on: rework beside the
line, Assembly and Split, stations that act together, order lists. Its
first two are kept, and **order lists come before stations that act
together**: order lists help all seven kinds of line and need M23's
products, while stations that act together help four and are the least
settled design of the version (new to the spec, with every state a station
has to reconcile), so last they cannot hold up the rest. This departs from
ADR-0050's text, which has a dated note since ADR-0052. Before them comes **M21**, the agent interface, part of v0.3 (owner,
2026-12-21): M23 to M25 add results per material, per order and per group,
which should come in the narrowed form from the start.

### Before v0.3 (owner, 2026-12-21)

- **0.2.1, fixes only:** done, released 2026-12-21. Six wrong behaviours that
  the pass over the agent interface found (issue #181: findings 14, 25, 30,
  35, 36 and 37), in PRs #188, #189 and #192; the release is PR #190. What
  needs an addition waits for M21, because a patch only fixes (ADR-0031 §7).
- **PR #186** (ADR-0051), merged after 0.2.1's release pull request: it ships
  in 0.3.0.
- **The nightly checks the rules promise:** done (PR #194). Three fuzz
  targets: any bytes as a model file, a loaded model run under an event
  limit, and the expression parser (ADR-0015 §7). They are advisory: a
  failure opens an issue. `cargo deny` runs on a schedule, in place of
  `cargo audit`, since both read the same advisory database. The full
  calibration benchmark comes with `calibrate`, in v0.6.
- **CI time:** done (issue #191).

### v0.3 acceptance criteria → where they are proven

From spec §11's row "v0.3 Lines" (ADR-0050, Decision 4).

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| C1 | On a reference model with a repair station that only reworked units visit, units inspected = units passed + units scrapped + units sent to rework, and conservation holds | M22 |
| C2 | Over generated models that load, no rework loop comes to a standstill | M22 |
| C3 | An Inspection with times and rates per variant applies to each unit exactly those of its variant | M22 |
| C4 | An Assembly starts exactly when every input of its parts list is present in the required quantity, consumes exactly those quantities and emits one product unit per cycle | M23a |
| C5 | A Split's outputs per consumed input match the declared or sampled yield | M23b |
| C6 | Per-material conservation holds on a reference model with a three-level parts list, scrap and rework, and on one that groups pieces into loads and back | M23a (parts list), M23b (loads) |
| C7 | Exactly the units of an order list are released, none before its order's release date, and every unit released for it belongs to an order | M24 |
| C8 | Completion time, lateness and status per order, the share of orders completed by their due date, and mean and maximum lateness match hand-computed reference cases | M24 |
| C9 | On a paced line every unit of the group advances at the same instant, a unit leaves its station exactly when the line advances, and the line does not advance while one of its stations is `down` or `stopped`, nor while its exit is blocked or its stations are off on a calendar | M25a |
| C10 | A group of stations that changes over together makes one changeover per change of variant, and none of its stations works a unit of the new variant before that changeover has ended | M25b |
| C11 | Every KPI matches hand-computed reference cases, among them a paced line with one station down a stated share of the time and a line that changes over together | M22 to M25, each for its KPIs |
| C12 | Every new key rejects its malformed examples with a path-level error | M21 to M25, each for its keys and options |

The criteria of the agent interface, which the owner placed in v0.3 on
2026-12-21, are ADR-0052's:

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| C13 | A summary is exactly the stated part of the full document, and its size does not depend on the number of seeds | M21a; `compare`'s in M21b |
| C14 | `describe`, each `describe <command>` and each summary of the tutorial's results stay under 30,000 characters | M21a; `compare`'s in M21b |
| C15 | JSON and text give every value the same verdict; over cut and complete files, of a busy and a slow line, a correct model is refused no more often than measured in PR #193, and a wrong one is still found | M21b |
| C16 | Every example, fix and advice on more data is accepted when followed | M21b (advice), M21c (examples and fixes) |

---

### M21 — An agent reads less and guesses less

Status: done. M21a (2026-12-22, PR #204), M21b (2026-12-22, PR #207) and M21c
(2026-12-22, PR #206 and PR #220). The six tasks were run again:
[the report](https://github.com/taktsim/taktsim/issues/181#issuecomment-7964128848).
Designed in
ADR-0052 (PR #193, 2026-12-21). Part of v0.3, as its first milestone (owner,
2026-12-21).

**After it:** an agent can ask for the part of a result it needs, and
`describe` about one command, instead of reading documents of up to 1.4 MB;
and it reads its next step (how many more runs, which dates of data, which
row of its checks) from fields, not out of sentences.

The rest of issue #181 after 0.2.1: its 39 findings less the six that
0.2.1 fixes leave 33, in six themes, with the half of 14 that is by
decision; each of
which can be met by an addition or a better message; four could instead be
met by a breaking change, which a minor version allows (ADR-0031 §7). Three
pull requests:

- **M21a, output an agent can read** (themes 1 and 6; findings 1 to 5, 33,
  34 and 38, the details of a trace): `describe` as an
  index and for one command; `--format json-summary` for `run` and `what-if`,
  with only what the document does not hold on stderr (ADR-0052 §1); exit
  codes in `--help`;
  in `trace query`, its limit stated and its help sentence whole.
- **M21b, advice as fields, and what a verdict rests on** (themes 2 and 3;
  findings 6 to 21, of 14 the half by decision; PR #186, ADR-0051): the seeds needed, the gap's ends, a
  warning's row and the dates of data wanted as fields; and what a value
  reads as when almost nothing stands behind it, such as two readings in a
  week that read "doesn't match" today. Such a value reads "can't tell yet",
  in the JSON as in the text (owner, 2026-12-21, which amends the owner's
  answer to ADR-0036's question 1 for such values): the verdict
  `cannot_tell_yet`, the two rules for too little data and
  `taktsim-comparison/2` (ADR-0052 §2), and `compare`'s summary; and no
  threshold of 0 where there are no data (finding 39), a field of the
  comparison that can only change with its format. A pull request of its own
  followed (PR #209): findings 10 to 12, 18 to 21, and of 8 and 16 the parts
  about `what-if` and the checks file, answered in the schemas' descriptions.
  Not done, noted in #181: `run`'s summary grows with the
  model, not with the seeds (1.5 MB for the Try it's big line), as `run` has
  no `--metric`.
- **M21c, what `validate` accepts, and the store** (themes 4 and 5;
  findings 22 to 32 but 25 and 30, which 0.2.1 fixes): a warning for what a model cannot mean, such as a
  shift calendar that no `shifts` entry names (one agent's week made 13,504
  parts instead of about 3,070); `render` showing calendars, times per
  variant and rework; every printed id usable, every store output naming
  its store, removal by selection; the loader's error examples, accepted
  where they point, or a `fix` (ADR-0052 §3).

**Lines:** none directly. Every model is cheaper for an agent to build and
check, and the results that M23 to M25 add come in the narrowed form.
**Proves:** C13 to C16, and C12 for its options.
**Tests:** unit; proptest: over generated comparisons, following the
advised seed list or option is never refused, and a narrowed document
equals the full one restricted to its fields; CLI snapshots; schema
contract: every documented example accepted, every malformed one rejected
with its path and exit code; `describe` fresh; the tutorial's walk-through
(`the_tutorial_uses_only_describe`) uses the short forms. Then the six
tasks of #181's pass again with the new program, as a report, not a gate.
**Touches:** `crates/taktsim-cli/src/describe.rs`, `args.rs`, `main.rs`;
`crates/taktsim-run/src/compare.rs`, `what_if.rs`, `result.rs`, `admin.rs`,
`text/`; the load-time checks in `crates/taktsim-components/src/shifts.rs`
and `flow.rs`. No engine or model format change.
**Depends on:** 0.2.1, PR #186 and the nightly checks, all done ("Before
v0.3").
**ADR:** 0052, for all three pull requests. One that settles another public
name or field, such as those of the next step, adds it there.
**Size:** large: 33 findings over every command, though each is small and
none touches the engine or the model format.
**Try it:** `taktsim describe compare`, a page and not 162 KB; then Try it
step 3's twenty runs with the short form: the experiment id and each value
with its interval, on one screen.

### M22 — Rework beside the line, and inspection per variant

Status: done (2026-12-22, PR #213); designed in ADR-0053 (PR #208).

**After it:** a test with a repair bench beside it (`test → repair →
test`, where only units sent to rework go to the bench) is a model taktsim
accepts; and an Inspection can take longer, or scrap more, for one variant
than for another.

- **The loop rule** (ADR-0023 §8, read by ADR-0035 §4) accepts a loop whose
  way back passes a station that only returns visit. Today it is refused:
  the return target is the repair bench, while new units enter the loop at
  the test (rule 4; `check_loops`, `crates/taktsim-components/src/flow.rs`).
  ADR-0053 asks only what the argument against a standstill needs: with the
  ways back left out, the flow has no cycle. The test gets no lane for
  repaired units, and a bench's own lane has no bound but the limit on parts
  alive.
- **Inspection time, scrap and rework rates per variant,** as a Machine has
  `cycle_time_by_variant` (`crates/taktsim-components/src/machine.rs`,
  `inspection.rs`).

**Lines:** the five that had a model refused for a repair bench:
electronics, machining, car assembly, batch process, low-rate assembly. It
retires the trick of a one-second station in front of the test. Per
variant: electronics and heavy clay.
**Proves:** C1, C2, C3; C11 and C12 for its KPIs and keys.
**Tests:** unit tests per new transition; proptest on generated loops with
a bench: no standstill within a bound of events, the inspection identity
and conservation at every event, scrap and rework shares per variant
converge to their declared rates. Analytical reference: Jackson's theorem
for an open network with feedback, test and bench as exponential single
servers with large buffers, a unit sent to the bench with a stated
probability and back to the test: each station is an M/M/1 at its own
visit rate, so throughput and WIP have closed forms (rstest over load
levels, as M10). A priority for returns changes no count there, since every
unit at a station has the same exponential time. Golden trace of a
reference model with a bench, on every tier-1 target; every existing
reference model keeps its golden trace byte for byte. Schema contract: the
loops that stay refused keep a path and a fix; the per-variant keys reject
their malformed examples with a path.
**Depends on:** ADR-0023, ADR-0035; nothing earlier in v0.3 in its code. It
follows M21, one milestone at a time.
**Needs an ADR,** amending ADR-0023 §8 and ADR-0035 §4, reviewed thoroughly
because it decides which models load: the rule and its argument; the keys
per variant; the names of errors for loops still refused; any new trace
message. A model that 0.3.0 loads must load later too, so the rule can be
widened afterwards but not narrowed.
**Size:** medium: the work is one load-time rule and its argument; the run
already has the return lane and the Inspection, and rates per variant
follow the Machine's pattern.
**Try it:** a test with a repair bench beside it: `taktsim validate
repair.yaml` accepts what 0.2.0 refused, and `taktsim run repair.yaml
--seed 1..20` says how busy the bench is and how many units went through
it.

### M23 — Assembly and Split: parts lists, and pieces grouped into loads

Status: M23a done (2026-12-22), designed in ADR-0054 (PR #212);
M23b done (2026-12-22), designed in ADR-0055 (PR #215).

**After it:** a station joins parts by a parts list (a frame and six bolts
make one frame assembly), and one makes one unit into many (a panel into
boards, a kiln car into bricks). A model counts boards, not panels; bricks,
not kiln cars.

Two pull requests: **M23a**, materials, products and Assembly; **M23b**,
Split, and pieces grouped into loads and back.

- **Materials and products** (spec §4, "Materials and bills of
  materials"): new top-level sections `materials` (counted in `parts` only;
  `kg`, `l` and `m` are not placed) and `products`, each product with its
  parts list. Deeper lists by chaining assemblies. The loader's document
  has fixed sections today (`crates/taktsim-model/src/document.rs`).
- **What a unit carries.** Today a variant, a priority, a due date and a
  quality state (`ItemAttrs`, `crates/taktsim-components/src/message.rs`);
  now also its material or product. How variants and products relate (a
  parts list "per product variant", spec §4) is the ADR's.
- **`Assembly`**: waits until every input of its parts list is there in its
  quantity, consumes them and emits one product unit per cycle, with a
  cycle time, failures, shifts and changeovers as a Machine has. Its inputs
  come along flow edges from several components; how it answers an offer of
  a material it already has enough of is a question for the protocol
  (`crates/taktsim-components/src/port.rs`).
- **`Split`**: one unit in, a declared or sampled number out, of declared
  materials.
- **Conservation per material.** The engine already counts consumed items
  (`Disposal::Consumed`) and creates new ones (`Context::create_item`,
  `crates/taktsim-core/src/engine.rs`), but it counts items, not materials.
  Principle 7 points to the per-material count being an invariant of the
  components package over the items it moved; spec §4 says "the engine
  checks conservation … per material type". The ADR decides; an engine
  change would be a question for the owner.
- **KPIs:** throughput per product and per material, units consumed per
  material, WIP per material (`crates/taktsim-stats/src/kpi.rs`,
  `crates/taktsim-run/src/metrics.rs`); a product's throughput as a metric
  for `compare`; `render` showing an Assembly's inputs.

**Lines:** Assembly for bottling, car assembly, batch process, heavy clay,
low-rate assembly and lot production; Split for electronics, bottling,
batch process, heavy clay and lot production. It retires "units are panels,
not boards" (electronics) and "one part is one rack or kiln car" (heavy
clay). "One part is one batch" (batch process) and "one part is one lot"
(lot production) are retired only in part: BatchProcess is not placed, and
a lot whose pieces are worked and scrapped one by one stays a known gap.
**Proves:** C4, C5, C6; C11 and C12 for its KPIs and keys.
**Tests:** unit tests per state; proptest on generated parts lists: an
Assembly never starts short of an input, consumes exactly its quantities
and emits one unit per cycle; per-material conservation at every event;
Split's outputs per input equal a declared yield, and a sampled yield's
mean converges to its declared mean. Analytical reference: none in closed
form, since an assembly station fed by random arrivals without input
control has input queues that grow without bound; so hand-computed cases
with fixed times instead (throughput = the lowest supply rate divided by
its quantity, capped by the cycle time), a three-level parts list with
scrap and rework, and pieces grouped into loads of a stated size and back.
Golden traces of each reference model; every existing model keeps its
golden trace byte for byte (as with the quality state, written under a
trace tag of its own, `ARRIVE_QUALITY`, so that a model without it reads as
before). Schema contract: every malformed `materials`, `products`,
Assembly and Split rejected with its path; spec §4's example loads without
its `sealant` line, whose unit `l` is not placed.
**Depends on:** ADR-0022, ADR-0023, ADR-0035 (scrap of an assembled unit),
ADR-0039 (OEE of an Assembly); M21a, for the form of the new results.
**Needs an ADR** (one, or one per pull request), reviewed thoroughly, with
one-way doors: the sections `materials` and `products`; the component types
`Assembly` and `Split` and their keys; a unit's material in the trace (new
message tags after 32, `crates/taktsim-components/src/message.rs`); result
fields per product and per material; error names; where conservation per
material is checked; what a variant is once products exist; the form of a
sampled yield.
**Size:** large: the first new top-level sections since `shifts`, two
component types, a change to what every unit carries, a protocol for
several inputs, and new KPIs.
**Try it:** a line where a frame and six bolts make a frame assembly:
`taktsim run frames.yaml --seed 1..20` gives assemblies per hour and the
bolts used; then a line that cuts panels into boards, counted in boards.

### M24 — Order lists, lateness and on-time delivery

Status: done (2026-12-22), designed in ADR-0056 (PR #217, built in PR #221). Fourth in ADR-0050's
order, third here (owner, 2026-12-21; see "The order" above).

**After it:** a model takes this week's orders (order id, product,
quantity, release date, due date) and says which orders finish late, by how
much, and the share on time, each with its accuracy.

- **An `orders` section** (spec §4, "Orders and demand"): each order's id,
  product, quantity, release and due dates, and priority, checked against
  the model's products. Dates are calendar dates, read against the date the
  run starts at (ADR-0036).
- **Where an order list is written:** in the model, or in a file the model
  names, covered by its hash as an `include:` is (ADR-0020). The spec says
  CSV first; the loader reads no CSV today and does not depend on
  `taktsim-adapters`. The ADR decides the form and the dependency.
- **Release:** exactly an order list's units, none before their release
  date, each carrying its order (a key of Source, or a component of its
  own). A unit's due date and earliest-due-date dispatching exist already
  (`ItemAttrs::due`; `crates/taktsim-components/src/dispatch.rs`); a
  Source's `due_in` (M6) stays for a model without an order list.
- **Results:** per order its completion time, lateness and status (on time,
  late, or open at the horizon); the share of orders on time, and mean and
  maximum lateness, each with its interval over replications (ADR-0025);
  lead time per order (spec §4's KPI table). A result per order can be long,
  so it comes in M21's narrowed form. Whether on-time delivery is a metric
  for `compare` and `what-if` is the ADR's.

**Lines:** all seven; it distorts most for machining, electronics and
low-rate assembly, and answers their "which orders are late" and "whether
this week's orders are on time". It retires a Source's `due_in` as a stand-in
for real due dates.
**Proves:** C7, C8; C11 and C12 for its KPIs and keys.
**Tests:** unit; proptest on generated order lists: exactly the list's
units are released, none early, every unit has its order, and every order
ends on time, late or open. Analytical reference: in an M/M/1 queue served
first come, first served, the time in the system is exponential with rate
μ − λ, so the share of one-unit orders done within a due allowance d is
1 − e^(−(μ−λ)d); an order list with Poisson release dates checks the share
and its interval (rstest over load levels). Hand-computed lateness with
fixed times; a golden trace of a reference model with an order list;
schema contract, with a malformed order list rejected at its path (row and
column, if from a file).
**Depends on:** M23 (an order's product), M21 (the narrowed results);
ADR-0020, ADR-0036.
**Needs an ADR,** with one-way doors: the `orders` section and the form of
its file; how a Source takes orders; a unit's order in the trace (new
tags); result fields per order and the on-time KPIs with their accuracy;
error names; what an order still open at the horizon counts as.
**Size:** medium: one model section, a way to release, and results per
order; the statistics over replications exist.
**Try it:** the Try it line with a week of orders: `taktsim run line.yaml
--seed 1..20` names the late orders and gives the share on time with its
interval; then `what-if`: does a second welder put more orders on time, or
is it noise?

### M25 — Stations that act together: a paced line, and a changeover made together

Status: M25a done (2026-12-22, PR #224; designed in ADR-0057, PR #222); M25b done
(2026-12-22, PR #226; designed in ADR-0058, PR #225). Third in ADR-0050's order, fourth here (owner, 2026-12-21; see "The order" above).

**After it:** a car line where every station works to one takt, and a
breakdown at one station stops them all, is modelled with real work times;
and a line changes over as one, from one variant to the next.

Two pull requests: **M25a**, the paced line; **M25b**, the changeover made
together. Both are new to the spec (ADR-0050).

- **A paced line:** a group of stations with one takt. Its units advance
  together when every station has finished; it does not advance while a
  station is `down` or `stopped`, its exit is blocked, or its stations are
  off on a calendar (C9). Which other states hold it, and what a cycle under
  way does at a stop, are the ADR's (ADR-0050 left them open). A station
  whose work takes longer than the takt makes the line wait; work that does
  not fit the takt in other ways (a helper, the worker following the unit)
  stays a known gap.
- **How a group is written,** a section or a component that names its
  stations, so that the engine stays as it is: the group is a component of
  the components package that tells its stations when to advance. Today a
  Machine offers a finished unit on its own (`port.rs`); in a group it waits
  for the advance. All of it travels as messages the engine already
  delivers at one instant in their order of priority (ADR-0022 §8). No
  engine change is expected; if one is needed, that is a question for the
  owner (principle 7).
- **A changeover made together** (M25b): once per change of variant, and
  no station works the new variant before it has ended (C10). What starts
  it, and whether its stations take one time or each their own, are the
  ADR's (ADR-0050). Today each Machine changes over when the first unit of a
  new variant reaches it (`machine.rs`, the setup matrix).
- **KPIs:** the time the line stood, by the station that held it; the
  group's state shares; setup share and changeovers for the group.

**Lines:** the paced line for car assembly and low-rate assembly; it retires
"every cycle time is set to the takt, not to the work time" (car assembly).
The changeover together for electronics and bottling; it retires "the
line's changeover time goes on one machine" (electronics) and "the
changeover on the filler alone" (bottling).
**Proves:** C9, C10; C11 (a paced line with one station down a stated share
of the time; a line that changes over together) and C12.
**Tests:** unit tests per state of the group; proptest on generated paced
lines: every unit of the group moves at the same instant, and never while a
station is down, stopped or off, or the exit is blocked; conservation.
Analytical reference: with failures counted in calendar time, as today,
stations fail independently, so the share of time every station is up is
the product of MTBF ÷ (MTBF + MTTR) over the stations; the reference case's
throughput follows from it and the takt, once the ADR states how a takt cut
by a stop is counted. For the changeover: behind a planned order of
variants (M15c), the group's changeovers equal the hand count. Golden
traces; every existing model keeps its golden trace byte for byte; schema
contract.
**Depends on:** ADR-0022 (states), ADR-0037 and ADR-0041 (calendars and
planned stops), ADR-0034 (a planned order, for the reference case),
ADR-0039 (setup share). Nothing from M22 to M24.
**Needs an ADR** (one per pull request), reviewed thoroughly, with one-way
doors: how a group is written and its keys (`takt`, its stations); the
states that hold the line; new trace messages (the advance, the group's
changeover); result fields (time stood, by station); error names (a station
in two groups, a group that is not a chain).
**Size:** large: a new kind of coordination across components, with every
state a station has today (down, stopped, off, setup, blocked) to
reconcile; the least settled design in v0.3.
**Try it:** a paced line of eight stations with a takt of 60 s and real
work times: `taktsim run line.yaml --seed 1..20` gives cars per hour and
the station that stopped the line most, and a what-if how far a shorter
takt helps (Explore more, step 16); and a line that changes over as one, with larger
lots against a quicker changeover (step 17).

### M26 — v0.3 release

Status: done; 0.3.0 was released on 2026-12-22. PR #229 brought the acceptance checklist
([`docs/v0.3-acceptance.md`](v0.3-acceptance.md), with the performance figures), the
reality check ([`docs/reality-check-v0.3.md`](reality-check-v0.3.md)) and the Try it
pages.

- Acceptance checklist `docs/v0.3-acceptance.md`: each of C1 to C16,
  linked to its test or report.
- The engine's performance targets (ADR-0040) still met on the CI proxy
  runner, measured also on a model with groups and assemblies; an accepted
  regression named (`ci/bench-accepted.txt`).
- A reality check with public data where one fits (ADR-0050,
  "Consequences"). The heavy clay data measure one station and cannot check
  most of v0.3 (the coverage page); the event log of a model factory built
  from construction-kit parts (University of Trier; "Reality check after
  M15a to M15c") follows a flow of several stations. If no data fits, the
  report says why.
- The Try it page for v0.3, written for someone new to taktsim; the owner
  tries it. Publishing is the owner's call (`docs/releasing.md`).

**Proves:** tier acceptance. **Size:** small.

### What v0.3 will not do

Each is where ADR-0050 puts it:

- several kinds of stop on one station, counted in calendar time, in running
  time or in cycles, which covers tool changes; operators and what needs one;
  shared things in limited number (pallets, fixtures, kiln cars and racks,
  jigs) (v0.5);
- a start from a stated fill, dated calendar exceptions for part of a day, and
  `calibrate` (v0.6);
- the viewer (v0.4);
- `experiment` over many designs at once (v0.7);
- a process time that follows a buffer's fill or the calendar, and a cap on
  the units in an area such as CONWIP (v0.7, with special rules); Conveyor
  (v0.7);
- transport, planned maintenance, energy and cost, Store with replenishment,
  and Kanban (v0.8);
- BatchProcess, the units `kg`, `l` and `m`, and lineage (not placed);
- every entry of "Known gaps, in no plan", among them a route per part type
  (a true job shop) and work that does not fit the takt;
- Python bindings, and data sources beyond CSV.

### Places in the spec that the ADRs of v0.3 will amend

Listed here; each is written by the ADR named, not by this plan:

- §4, "Across the whole model the engine checks conservation … per material
  type": who checks it (M23's ADR).
- §4, "Orders and demand": "imported from CSV or Parquet first", while
  Parquet is not placed; and the example `orders: from:
  orders/week-43.csv` beside release control, which was not placed then
  (M24's ADR).
- §4, "Stations that act together": its keys and invariants (M25's ADRs).
- §10's nightly jobs, and the same line in CLAUDE.md: `cargo deny` on a
  schedule in place of `cargo audit`, and the calibration benchmark from
  v0.6 (owner, 2026-12-21), written by the gate pull request for the nightly
  checks, not by an ADR.

---

## v0.4 Viewer

**A person sees the line they model, and watches it run.** That the viewer
comes now is the owner's decision (2026-12-22; ADR-0050). `taktsim view
model.yaml` opens the line in the browser, on this machine only. The owner's
goal is "a really nice UI". What is on the screen, what each click does and
how it looks is in spec §14, "What the first viewer shows"; the owner agreed
to that look on 2026-12-22, for one small line, and judges it again on two
larger models (M28) before most of the viewer is built. The acceptance criteria are spec §11's row
"v0.4 Viewer".

Status: done, released as 0.4.0 on 2026-12-25; the acceptance checklist is
[`docs/v0.4-acceptance.md`](v0.4-acceptance.md). The milestones
continue v0.3's numbers and come one at a time, but for M29, which can run
beside M28. Each ends with a step on the Try it page; M29
is tried with M30. Each ADR is written when its milestone starts, from the
next free number on.

| Milestone | What a user can do after it | Size |
| --- | --- | --- |
| M27 | say which order goes first, and count only complete orders as on time | small |
| M28 | open a prototype of two larger lines, moving, and say whether the agreed look holds | medium |
| M29 | nothing visible: a run becomes a recording that a page can play | medium |
| M30 | see any model as a drawing that follows the file while an agent edits it | large, two PRs |
| M31 | play the run: pause, change the speed, jump to any moment | large, two PRs |
| M32 | be shown a station by an agent, in Claude Code Desktop too; read it in German, in the dark, without colour | medium |
| M34 | give stations and units shapes of their own, so that the drawing looks like the line; a trial | medium |
| M33 | the v0.4 release, after M34 | small |

**Proposed on 2026-12-22, and decided by the owner's approval of PR #233:**
playback, M27, the place of the Claude Code plugin, the detail level in v0.6,
and what comes before v0.4.

**Playback is part of v0.4.** The plan had it in v0.7. But a station glows by
its state, and a state belongs to a moment of the run: without a clock to move
there is only one moment to show. What stays in v0.7 is what builds on
Optimize or changes the model: the comparison views and parameter editing with
write-back.

### Before v0.4

In this order:

1. **The owner's verdict on 0.3.0**, from its Try it page.
2. **0.3.1, fixes only** (a patch only fixes, ADR-0031 §7), released 2026-12-23:
   - **a run no longer fills the disk** (issue #137, first): it warns before a
     large trace, and the temporary files of parallel replications stay within
     a stated limit;
   - **the memory estimate counts orders** (part of issue #219; what an
     experiment keeps per order and run was cut after 0.3.1);
   - from the last comment of issue #181: the advice on more seeds that never
     ends, then the wrong examples and next steps, and the run folder without
     a result that blocks its seed.
3. **A full review of the architecture**, by an agent that did not write the
   code: done (2026-12-22). The structure carries the viewer, and no rebuild is
   needed. In a trial, a WebAssembly build gave the same traces as the desktop
   program for three models. Three findings were
   fixed at once: text for people kept in two places, columns with the same
   heading, and a comparison's value that could lose its accuracy statement. The others have their places in the
   table below. What stays of issue #162 is under "Left by the review of the
   architecture".

| What the review found | Place |
| --- | --- |
| Uneven names of the order results (`on_time`, `lateness` and `completion` beside `order_status`); a one-way door | M27 |
| The state of a run at a moment has no public interface, and a run needs a store on disk; two internals exported without need | first step of M29 |
| The trace does not say when a unit's cycle starts | M29 decides, in ADR-0061; a change of the trace ships in 0.4.0 |
| A run cannot be paused, and spec §14 asked for snapshots of the engine | neither is needed: the page pauses, and each block starts with the full state (ADR-0061) |
| No function gives the reason a station waits | its shape in ADR-0061 §4, the reasons in M31 |
| The loader does not say which files to watch | M30b |
| Error messages exist only in English, and D7 asks for every text in both languages | they stay in English, under a heading in the viewer's language (owner, 2026-12-23) |
| An included file cannot bring its own materials and products | when a user first splits such a model, not in v0.6 |
| The domain framework in a crate of its own | when the first component package that is not a production line comes, not before v0.4 |
| Which other internals the crates export, and a rule for `#[non_exhaustive]` | before v1.0 |

The narrower interval for `compare` over shifts (issue #143) was measured and
rejected (2026-12-23, PR #285). What issue #181 still asked for is done or
dropped (2026-12-23); one item, a table of error names, is in the list "Left by
the review of the architecture".

### v0.4 acceptance criteria → where they are proven

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| D1 | Dropped with the engine in the browser (owner, 2026-12-23; ADR-0061); the others keep their numbers | |
| D2 | The viewer renders every reference model with a symbol for every component type and passes visual regression tests | M30 |
| D3 | A changed model file appears within 1 s and keeps the camera and the moment shown; in a very large line or a run longer than 8 h the moment returns as soon as the block that holds it has arrived, and the page says that it waits; a file that does not load shows its error and leaves the last drawing in place | M30b; the moment in M31 |
| D4 | The viewer shows the same state as the engine at any replayed event, shown at every event of every reference model, and `view focus` brings it to the named component at the stated time | the recording in M29, the viewer in M31; `view focus` in M32 |
| D5 | The smoothness targets (spec §14, scrubbing among them) are met, or revised in an ADR, with measurements on the laptop ADR-0010 names | M31, M33 |
| D6 | The viewer works with outside network access blocked, asks no other address than its own local server, and that server answers this machine only | M30b |
| D7 | Every state can be told apart without colour, in the light and the dark theme, and every text of the viewer exists in German and English; an error about a model file stays in English under a heading in the viewer's language (owner, 2026-12-23) | M32 |
| D8 | With a release rule by priority, of the orders whose release date has come the one with the highest priority starts first, on a hand-computed case; a due order delivered short does not count as on time and in full | M27 |
| D9 | A line with a file of shapes draws the stations and units named in it; what is not named keeps its symbol, and a file that does not load leaves the last drawing in place and says where the mistake is. Every state can be told apart without colour on every shape. The file changes no result, no run id and no trace | M34 |

---

### M27 — Which order goes first, and what counts as delivered

Status: done (2026-12-23, PR #250), designed in ADR-0056 §2 and §5. It has nothing to do with the viewer, and is here
because it adds a key and a result, which a patch may not (ADR-0031 §7).

**Goal:** an order list does what a planner expects of it. The review of what
0.3.0 locks in found two surprises: `priority` does not decide which order
starts first (the release date and the place in the list do), and an order
delivered short because of scrap counts as on time.
**Scope:** a release rule for the order list, as a new key; and the share of
orders on time and in full, as a new result beside `order_on_time()`. What 0.3.0
writes keeps its meaning. And one pattern for the names of the order results
(`order_on_time`, `order_lateness`, `order_completion`): an old name
in a model is an error that names the new one, and the ADR says what happens
to stored results with the old names.
**Depends on:** "Before v0.4". **ADR:** amends 0056.
**Proves:** D8. **Size:** small.
**Try it:** give one order a higher priority, run again, and see it start first.

### M28 — How it looks, and what draws it

Status: decided, PR #246 (ADR-0062): three.js on WebGL2, a layout of our own. The
owner watched both lines on 2026-12-23: the look holds, and the fan stays quiet.
The load on the graphics chip is known only as an upper limit; M31 measures it.

**Goal:** the look agreed on 2026-12-22 holds on more than one small line, and
the drawing library is chosen by measurement.
**Scope:** a throwaway prototype: the reference models `paced_line` and
`three_level_assembly` in the look of spec §14, "What the first viewer
shows", with units moving from a recorded run, drawn with PixiJS and with
three.js, and the reference load of 500 stations and 5,000 moving units in
both, with the load on the graphics chip measured beside the time per frame.
The first symbols, both themes. How the layout is
computed: the spec's default, ELK, has a licence (EPL-2.0) that is not on the
project's list, so a layout of our own and a library under the MIT licence are
tried first; ELK would need the owner's yes. So would a dependency that grows
the software bill of materials substantially, here or in M30.
**Depends on:** the owner's laptop, for the measurement and the look.
**ADR:** the rendering stack: library, WebGL2 or WebGPU, layout, size of the
download, what stands in for the gaps of the laptop (ADR-0010), and how CI
watches the time per frame, since its free machines have no graphics card.
**Proves:** nothing yet; it is the measurement behind D5. **Size:** medium.
**Try it:** open the prototype, watch the line for a minute, and say what you
like and what you don't. M30 starts after that verdict.

### M29 — The recording

Status: done (2026-12-23, PR #251 and PR #261), designed in ADR-0061.

**Goal:** a run can be played in a page: taktsim calculates, the page plays
(owner, 2026-12-23; ADR-0061).
**Scope:** the recording of what the drawing needs, in blocks that each start
with the full state, written while the run goes on or from a stored run; the
reader in TypeScript, with its types generated. No engine in the browser.
**Depends on:** "Before v0.4".
**First step,** a pull request of its own: a run without a
store, which returns its result document, and a public, typed state of the
line at a moment, read by the code that reads the trace for the KPIs, so that
no client reads it a second way; each field of the state with a check of its
own (ADR-0061 §4), for which the tests need to read what a component holds. In it, `mermaid_escape` and
`paired_window_start`, which only tests use from outside, stop being public.
**Second step,** before the format is fixed: a trial in which blocks reach a
page while it plays, with the joins between them.
**ADR:** 0061, which M29 completes with:
- the fields, the encoding and the largest length of a block;
- whether the trace notes the start of a unit's cycle. With it the progress of
  each unit can be drawn exactly; it changes the trace format and the run ids,
  and adds 4 % to 10 % more records (counted by the review on three models);
- how much of a long run the page holds.

**Proves:** D4 for the recording. **Size:** medium. It can run beside M28 as a
parallel track.
**Try it:** none of its own; it is tried with M30.

### M30 — See the line

Status: done (2026-12-23): M30b (PR #266), designed in ADR-0063; M30a, the drawing (first version
PR #253) and the layout file (PR #284 and PR #313), designed in ADR-0065.

**Goal:** a person sees what an agent builds, while it builds it.
**Scope:** two pull requests.
- **M30a, the drawing:** the line level (stations, buffers, paths) and the
  station level (queue, order and variant, setup, state); a symbol for every
  component type; automatic layout, adjustable by hand and kept in a
  `*.layout.json`; pan and zoom; both themes; every text translatable. Checks
  for TypeScript, visual regression tests, a licence check for npm packages and
  the work per picture join CI, with a way to compare script time that copes
  with noise (ADR-0062).
- **M30b, `taktsim view model.yaml`:** a small local server, which opens the
  browser, watches the file and redraws on a change; a model that does not load
  shows its error with the path. For that the loader says which files it read,
  the order list's CSV among them, also when the load fails. The viewer is inside the `taktsim` program:
  nothing else to install, and nothing leaves the machine.

**Depends on:** M28 and the owner's verdict on it, M29.
**ADR:** 0063, the local server: no async runtime, who is answered, how the
viewer gets into the program, and where it lives. 0065, the format of
`*.layout.json`, with its schema, and how the server writes it.
**Proves:** D2, D3 but for the moment shown, D6. **Size:** large.
**Try it:** `taktsim view` on the Try it's line; then ask an agent to add a
station and watch it appear.

### M31 — Watch it run

Status: done (2026-12-23): playing a run (PR #253) and the strip (PR #258); opening a stored run at a
moment (PR #269 and PR #278), designed in ADR-0064 §4; why a station waits (PR #264 and PR #280);
what a record says in `trace query` (PR #270); the measurements (PR #289 and PR #297).

**Goal:** a person sees why a line waits, not only that it does.
**Scope:** two pull requests.
- **M31a, play:** play, pause and speed; units that glide between stations;
  stations that glow by their state; the results so far beside the drawing, marked as those
  of a single run, which has no error bound.
- **M31b, jump:** scrub to any moment on the strip of the run (spec §14), step
  to the next event, and open a stored run at a moment. Long runs: spec §14's target covers 8 hours; for
  weeks the milestone measures and states what a jump costs, in time and
  memory.

While a line plays on the owner's laptop, it also measures the load on the
graphics chip, beside the time per frame (ADR-0062).

With them, from the public Rust API: the reason a station waits, in the shape
ADR-0061 gives it, and in `trace query` what a record says (its order, unit,
variant), as optional fields.

**Depends on:** M30.
**ADR:** stored runs in 0064 §4; what it changes in ADR-0061 goes there.
**Proves:** D4, D3 in full, D5's measurements. **Size:** large.
**Try it:** play a shift of the Try it's line, find the station that holds it
up, and jump to its longest stop.

### M32 — Pointed to it, and at home in it

Status: `view focus` done (2026-12-23, PR #273), designed in ADR-0064; the second
half of the Claude Code plugin done (2026-12-23, PR #299); German, the presentation view and use by
keyboard done (2026-12-23, PR #260).

**Goal:** agent and person look at the same thing, and the viewer feels
finished.
**Scope:** `taktsim view focus <component> --at <time>`, with which an agent
points the person to a station at a moment (ADR-0019); the second half of the
Claude Code plugin below, which opens the viewer in the browser pane of
Claude Code Desktop; the presentation view (spec §14); German and English
complete; states told apart by pattern and icon; use by keyboard; lower quality before dropped frames.
**Depends on:** M31; the plugin's first half.
**ADR:** 0064, `view focus`; it amends 0063.
**Decided (owner, 2026-12-23):** the loader's error messages stay in English,
under a German heading when the viewer is in German.
**Proves:** D7, D4 in full. **Size:** medium.
**Try it:** in Claude Code Desktop, ask what holds the line up, and be shown
it.

### M34 — Shapes of one's own

Status: done (2026-12-23; owner: in this version, not after it): the format in
ADR-0066 (PR #290), reading, checking and sending the file (PR #296), drawing it
(PR #300), machines that work part by part (PR #306), and the lights of stations held to three
flashes a second, with names that keep clear of the plates (PR #314 and PR #315).

**Goal:** a person recognises their line by its machines and products, not only
by their names, and an agent can draw them.
**Scope:** a file `line.shapes.yaml` beside the model, which describes stations
and units as simple solids that can shine and move with the cycle. `taktsim
view` draws it and follows it while it is edited, with the viewer's own plate
for the state in front of each shape; `taktsim shapes` checks it. A guide that
an agent can work from, and an invented toaster line as the example.
It is a trial: the file, its errors and its command may change in any release
until the format is 1.0 (ADR-0066). No colours and no other settings for the
look.
**Depends on:** M30, M31a, and the viewer's speed being measured before it, so
that the cost of the shapes can be told from the rest.
**ADR:** 0066, the format.
**Proves:** D9; D2, D5 and D7 again with shapes. **Size:** medium.
**Try it:** open the toaster line, then ask an agent to draw a machine of your
own.

### M33 — v0.4 release

Status: done (2026-12-25): PR #312; 0.4.0 is published ([`docs/releasing.md`](releasing.md)).

- Acceptance checklist `docs/v0.4-acceptance.md`: each of D2 to D9, linked to
  its test or report.
- The smoothness targets measured on the laptop, plugged in and on battery, with
  what a pass there does not cover (ADR-0010). They hold for plugged in (owner,
  2026-12-23).
- The engine's performance targets still met; the size of the program with the
  viewer in it stated.
- The Try it page for v0.4; the owner tries it. Publishing is the owner's call.

**Proves:** D5, and tier acceptance. **Size:** small.

### The Claude Code plugin

Proposed 2026-12-22; approving PR #233 decides its place. A thin layer over
the CLI, which stays the agent interface (ADR-0019): no logic of its own and
no MCP server.

- **First half, a parallel track:** a skill that tells
  Claude when to use taktsim and to start with `taktsim describe`, and that says
  how to install the program if it is missing. No interface. Small.
- **Second half, in M32:** a second skill, `view`, which opens the viewer in
  Desktop's browser pane, or in the person's browser, and takes them to a station
  with `taktsim view focus`. That the pane opens the page was tried on Linux on
  2026-12-23.

It lives in this repository. Listing it in a public marketplace is the owner's
decision.

### What v0.4 will not do

- comparison views, and editing parameters in the viewer (v0.7); drawing or
  building a model in the viewer (not in v1, spec §1);
- a free 3D view (not in v1, spec §1); the choice in M28 keeps it possible;
- colours, themes or materials of one's own, and 3D models from other programs:
  the shapes of M34 have the viewer's look (owner, 2026-12-23);
- the plant and area levels, zooming through them, and result charts (v0.8).
  The strip of the run (spec §14) is not one of them: it is the bar to scrub
  on, and part of the look the owner agreed to;
- the detail level (parameters, simulated against observed values): with the
  fit it shows, in v0.6 (proposed);
- a hosted viewer, accounts, or a viewer that several people share; running a
  model in a browser without taktsim installed (ADR-0061);
- `calibrate` and what comes with it (v0.6).

---

## v0.5 People and stops

**What decides the output of a real shift besides the machines** (owner,
2026-12-24; ADR-0050): the people a line waits for, the equipment its stations
share, and the different kinds of stop. All seven kinds of line in
[`docs/coverage-2026-12.md`](coverage-2026-12.md) need operators. The version
comes before Calibrate because a model without them can match today's output and
still predict a change wrongly. The acceptance criteria are spec §11's row
"v0.5 People and stops".

Status: done, released as 0.5.0 on 2026-12-31; the acceptance checklist is
[`docs/v0.5-acceptance.md`](v0.5-acceptance.md). Each milestone ended with a step on the
Try it page and included its part of the viewer ("The viewer goes along").

| Milestone | What a user can do after it | From |
| --- | --- | --- |
| M35 Stops | give a station several kinds of stop, each counted in calendar time, in running time or in cycles (a tool change, an empty reel, a clean after a number of units), see the time lost to each, how many there were and how long they lasted, and check that against the plant's list of stops | Calibrate, Plant; the number and length of stops: known gaps |
| M36 People | say which tasks need a person, which groups of people can do them, when each group works and how long the way takes, and see how long stations wait for one | Optimize |
| M37 Shared equipment | say that stations share pallets, fixtures or one gripper; try one value at several settings with one command, such as 2, 3, 4 and 5 pallets or people, and see how many are enough | Optimize; the command: new |
| M38 What to change first | ask which change brings most, and get the answer with its evidence (`explain`) | Optimize |
| M40 Release | the v0.5 release | |

M39 was the conveyor, which moved to v0.7 (owner, 2026-12-25).

**The order.** Stops first: the three ways to count change one part of the
model format, so they are designed together, and a repair is one of the tasks
that need a person. People and shared equipment are designed in one ADR,
M36's, because both are things in limited number that a station waits for, so
one mechanism carries both; in the model file they are two separate words.
`explain` comes after both, because from then on a person or a pallet can be
what holds the line back; Calibrate needs it too (spec §6, "Guard rails").

**M35 Stops.** Status: done (2026-12-27, PR #324; designed in ADR-0067).

- A list of stops for every station that can break down (Machine, Assembly,
  Split, Inspection), each with its own name and times. `mtbf` and `mttr`
  stay valid, and a model that uses only them gives the results it gave.
- The number and the length of stops, per kind, as results and as checks in
  `compare`: plants log each stop with its reason, and `compare` can check
  only shares of time today.
- To settle first: two stops due at the same time, and a tool change that
  falls due during a breakdown. A stop that also costs the parts inside is
  not covered; the format leaves room for it.
- In the viewer: the sentence and the panel name the stop, and a planned one,
  such as a tool change, looks different from a breakdown.
- Proof: a case calculated by hand; the brick plant again, with its stops by
  reason; and a packaging machine from a public log of stops,
  which M35's ADR names with its licence.

**M36 People.** Status: done (2026-12-27, PRs #325 and #327; designed in
ADR-0068). The largest milestone, so two pull requests: first people for
interruptions (clearing a stop, a repair, a refill, a changeover), then people
for the work itself (loading and unloading while the machine runs alone, a
whole cycle by hand, a task that needs two people).

- Groups of interchangeable people, each with a size, its shifts and the tasks
  it can do; never named persons. Several groups may do the same task, so that
  one covers for another's break.
- One walking time per group. Distances between single stations come with
  transport (v0.8).
- A station that waits for a person has a state of its own, apart from broken
  down and from waiting for parts.
- The repair times in a plant's records usually include the wait for the
  technician. A model that has both counts it twice, so the documentation says
  so where one writes them.
- To settle first: who is served first, and what happens to a task that is
  under way when the shift ends.
- In the viewer: the people, where each of them works, and a look of its own
  for a station that waits for a person.
- Proof: two machines that share one person, by hand.

**M37 Shared equipment.** Status: done (2026-12-27, PRs #331 and #330;
designed in ADR-0069 and ADR-0070).

- A fixed number of pallets, fixtures or grippers. One can stay with a unit
  over several stations and returns when it is released.
- The biggest risk is a line in which everything waits for everything. What
  can be seen when the model is loaded is refused there; otherwise the run
  stops and says who holds what and who waits.
- One command that runs a model with one value at several settings and shows
  them side by side, each with its accuracy. Its name, and how it relates to
  `experiment` (v0.7), are for its ADR.
- In the viewer: how many are free, who holds one and who waits for one.
- Proof: fewer pallets than places, by hand; and the model factory of
  [the v0.3 reality check](reality-check-v0.3.md) again, now with the gripper
  that several places share.

**M38 What to change first.** Status: done (2026-12-27, PR #333; designed in
ADR-0071).

- `explain` reads a run for candidates, tries a small improvement of each, and
  ranks them by what the line gains, with the accuracy of each gain. Reading
  where the time went is not enough: the busiest station need not be the one
  where a change brings most.
- When the first and the next are too close to tell apart, it says so. It works
  within a budget and changes no model file.
- In the viewer: the first entries are marked on the drawing, with the evidence
  one click away.
- Proof: on every reference model it names the change that brings most, among
  them one where that is a person and one where it is a pallet.

**A run as one web page.** `taktsim view --save` writes the viewer with one run
into a file that opens on a phone, or for somebody without taktsim (owner,
2026-12-27; designed in ADR-0072). The plugin uses it where the person cannot
open the page of `taktsim view`.

**M40 Release.** Status: done (2026-12-31, PR #348); 0.5.0 is published ([`docs/releasing.md`](releasing.md)). The toaster line, with its people, is the showcase. The order
of the last steps: the owner says that the content is finished; then the review
of the architecture; then the viewer is measured once more on the laptop; then
the release's texts and its pull request, which is opened last; then the owner
approves, tags and publishes. Before it, the release notes become a file in
that pull request (issue #317).

**Not in v0.5:** distances between single stations (v0.8); a person missing for
one day (v0.6, on a stated date or by chance); the time of an order as a
check in `compare` (v0.6); special rules (v0.7); a duration that follows the
size of a crew (a known gap).

---

## v0.6 Calibrate: first, the results in the viewer

**What came out of the run, beside how it ran** (owner, 2027-01-01; ADR-0050).
The viewer shows how a line moves. Which orders were late, the OEE of a station
and what each shift made, a person finds only in what `taktsim run` prints, not
in the viewer. These are the numbers a shift meeting talks about. The owner
decided the content, and that it comes before the fitting. That it is the first part of v0.6
is an engineering decision (ADR-0050): a patch release only fixes (ADR-0031 §7),
so what is new here is released with 0.6.0, and no version is renumbered. There is
no 0.5.1 for the fixes of M41 alone (owner, 2027-01-01).

**Then the fit** (owner, 2026-12-20 to 2027-01-01; ADR-0050): what the plant recorded goes in,
and a model that matches it comes out, with a report that says how well. At the end,
one day that was: what each of its stops cost.

Status: planned; the owner approved the cut into milestones on 2027-01-01. The
acceptance criteria are in spec §11's row "v0.6 Calibrate"; "Proof" below says on
what each is shown. What a milestone's ADR settles can change its details here.

| Milestone | What a user can do after it | Size |
| --- | --- | --- |
| M41 Two fixes | see in the viewer what `validate` warns about, and the times of each variant at a station | small |
| M42 Date and time | read the real date and time of a moment, and find it in a shift plan or in the plant's log | small |
| M43 Orders | see which orders are late and by how much, and go to the moment an order was complete | medium |
| M44 Results | see the OEE of each station, the time lost to each kind of stop, and what each shift made | medium |
| M45 Order times in `compare` | check when orders were complete against the plant's list | small |
| M46 Exceptions and missing people | say that a shift ends early on one date or that a group is one person short that day, and let people be missing by chance | medium, two pull requests |
| M47 Start from a stated fill | start a run with the units that were in the line | medium |
| M48 Judge the plant's data | get a report on gaps and values that cannot be, and a score of how far a model is from the data | medium |
| M49 `calibrate` | have the model's numbers fitted to the data, with a report and a certificate that each run checks | large, three pull requests |
| M50 The fit in the viewer | see simulated against measured values at each station | medium |
| M51 What each stop of a day cost | give a day's stops and its count, and see the parts each stop cost and how many are missing that no stop explains | large, two pull requests |
| M52 Release | the v0.6 release | |

**The order.** The fixes need nothing else. Due dates are dates, so the clock
comes before the orders. Orders and results use the same way from the result to
the page; the orders build it. M45 to M47 need nothing from each other; they come one
after the other because they change the same generated files. M48 builds on the
checks that M45 adds. M49 needs M46 to M48. M50 needs M44 and M49, and M51
needs M47, M49 and M50. M42 changes the strip before M46 does, and pull requests that
rebuild the viewer's page merge one at a time.

**The owner looks at the viewer once for the whole version,** after M51 and before the
release (owner, 2027-01-01), so no milestone of v0.6 waits for a verdict on its Try it step. Each
still adds that step, and each milestone that changes the page shows pictures of it
in its pull request. All of them leave alone what draws the line (ADR-0062 §6 names the
files), so the last measurement of the viewer's speed stays valid; one that cannot asks
the owner first.

**What holds for M41 to M44.** The page calculates no result of its own: it shows
the values of the run's result document, which an agent reads with `run --format
json` (ADR-0061). `taktsim view` sends that document at the end of a run. A saved
page keeps only the part that is shown, because the whole can be many times as large
as the run (ADR-0072 §2). All of it is there in `view`, `view --run` and a saved
page, in German and English (a warning's text stays in English, as an error's does),
in both themes and without relying on colour. Each milestone ends with a step on the
Try it page.

**M41 Two fixes.** Status: done (2027-01-01, PR #363).
The page hears of the warnings by a frame of its own (ADR-0063 §2).

- A model can load and still not mean what one thinks: no station follows the
  shift calendar, so the line runs through the night. `validate` and `run` warn
  about it, `view` says nothing. The page shows every warning about the model,
  whatever it is about, and `view` prints it as `run` does. The line plays on, and
  it is not dimmed as after an error.
- The panel of a station names only the default cycle time. Where the model
  states times or rates per variant, it names each variant with its own.
- Proof: for each type of warning about a model that `describe validate` lists,
  a model that causes it. The page shows as many warnings as `validate --format
  json` gives for that model, each with the same message, path, file and line (a
  stored run and a saved page name no file, so there the message and the path,
  for a model in one file). An edit that leaves the cause keeps the warning, and
  the edit that removes the cause removes it. The test takes the types from that
  list, so that it fails for a new warning without a model. For the variants: on
  `order_week` and `worked_by_hand` the panel names the default and exactly the
  variants that the model states a time for, each with that time. The same for
  an Inspection with times and rates per variant, and for an Assembly with times
  per variant.

**M42 Date and time.** Status: done (2027-01-01, PR #367).

- In a model with `experiment.start` the clock shows the weekday, the date and the
  time of day, in the model's local time. The marks of the strip, its pointer
  and the list "Stops and waits" follow it. Without `start` they count from
  zero, as today.
- The time since the start stays readable beside the clock: `--at` and `view
  focus` take it.
- Proof: on `two_shifts_spring_change`, at the start of every shift of the run,
  the clock shows the weekday, the date and the `from` time that the calendar states,
  before and after the change to summer time. The same in a browser set to
  another time zone. A model without `start` shows the same texts as before.

**M43 Orders.** Status: done (2027-01-02, PR #370).

- In a model with `orders`, a list of them: when each is due, whether it was on
  time, late, still open or not due yet, and by how much it was late; above it
  the share on time, and on time and in full.
- A click on a complete order goes to the moment it was complete. An open one
  says how many of its parts are left, in the line or not yet released.
- The list is about the whole run, not the moment shown, and says so. It appears
  once the run has ended.
- Proof: on `order_week` and on a small case that has an order of each of the
  four states, every order of the model is in the list with the due date the
  model states. Its state is the one that ADR-0056 §5 reads from the result
  document of `run` with the same model and seed, the number in each state is
  that of `order_status()`, and every lateness and share is the document's. At
  the moment a click leads to, no part of that order is left in the line, and
  just before it at least one is. An open or not yet due order that is not
  complete offers no such click.

**M44 Results per station and shift.** Status: done (2027-01-02, PR #372).

- Per station the OEE with availability, performance and quality; per kind of
  stop its share of planned time, how many there were and their average length;
  per Sink the average time from start to finish.
- Per shift of a calendar a row with its date and what `run` prints for it.
- A value that the run does not have, such as the average length of a stop that
  never came, is shown as missing, never as 0. Where the result says why
  (`unreported`), the page says it too.
- One run has no error bar. The page says so beside these numbers too, and names
  the command that gives one. With a warm-up it says which stretch of the run
  the numbers are about. Where `run` prints a note that a value is uncertain, such
  as an order still open or an ideal time not stated, the page shows it too.
- Proof: on every reference model, each of these values that the result document
  has is on the page, rounded as the plain text of `run` rounds it, and the page
  shows none that the document does not have. One case has a kind of stop that
  never came. The rows per shift are as many as the document has, in its order.
  After an edit, no result of the version before is shown beside the new line.

**Not in M41 to M44:** the ± over many runs and the jump to the worst run (v0.8),
charts, and per-shift orders, which the result does not have either.

**M45 Order times in `compare`.** Status: done (2027-01-02, PR #371).

- A checks file can name the orders and the plant's list of when each was complete;
  `compare` judges the times as it judges other values, and names an order that only one
  side has.
- With it, `compare` takes the shared times and conversions in place of its own.
- To settle first: which value of an order is judged, one by one or over all of them,
  and what an order counts that is not complete in the run.
- Proof: a case calculated by hand, with an order that is late, one that is early, one
  missing on each side; and the order list of [the v0.3 reality
  check](reality-check-v0.3.md), whose times were compared by hand.

**M46 Exceptions and missing people.** Status: done (2027-01-02, PR #376 and
PR #377). Two pull requests.

- First, dated exceptions: on one date a shift begins later, ends earlier or has other
  breaks, and a group of people is smaller than usual.
- Then people who are missing by chance: a group states a share, and the run draws for
  each shift how many are missing, from a random stream of its own, so that a model
  without it keeps its results.
- In the viewer: the changed hours show on the strip as the calendar's do, and the panel
  of a group says how many are there and how many are missing.
- Proof: a station is off exactly when the calendar with its exceptions says so, and the
  OEE's planned time follows, by hand. Over many shifts the share of people missing
  agrees with the stated one within its confidence interval, and never more are at work
  than are there.
- If v0.6 gets too long, the second pull request is the first to leave it. That is the
  owner's to decide.

**M47 Start from a stated fill.** Status: done (2027-01-02, PR #380).

- A model can state which units are where when the run starts: in the buffers and at the
  stations, with their variants. Without it a run starts empty, as today.
- Settled in ADR-0076: the fill is a section of its own, in the model hash and not in the
  system hash; a unit at a station states the work left of its cycle, or has a whole cycle
  before it; it has no lead time; and a warm-up leaves out the beginning as before.
- In the viewer: the units are there at time zero.
- Proof: the run holds exactly the stated units at the stated places at time zero, and
  conservation counts them from the first event. A fill that does not fit, such as more
  units than places, is refused at load with its path. Every reference model without a
  fill keeps its trace, byte for byte.

**M48 Judge the plant's data.** Status: done (2027-01-02, PR #369, PR #375 and
PR #378).

- A report on the measured data before anything is fitted to them: gaps, counters that
  fall, duplicates, values that do not change (ADR-0017 left these for here), each with
  its place in the file, and a quality score.
- A score per value of how far the model is from the data (spec §6, step 3).
- With it, the units of a value and the reasons for "no interval" become types. The
  arithmetic of the OEE, the mean and the variance is in `taktsim-stats` alone (the
  first part).
- Proof: one file for each kind of fault, which the report names with its row, and a
  clean file about which it says nothing; each score on a case calculated by hand. Every
  result document stays as it was.

**M49 `calibrate`.** Status: done (2027-01-02, PR #374, PR #382 and PR #384;
designed in ADR-0073). Three pull requests: the fitting; the report, with the part of the
data held out; the certificate.

- One names a model, the data, the numbers that may change with their bounds, and a
  budget. Out come a new model file, never a changed one, and a report: each number
  before and after, the error of each value before and after, and a verdict (spec §6).
- Data below the stated quality score are refused (M48).
- Proof, in place of the public benchmark set, which does not exist (owner, 2027-01-01):
  - on generated lines whose true times are known, `calibrate` finds them again;
  - on two of the public logs used so far, the brick plant and the packaging machine, it is
    fitted on some weeks and judged on later ones. Their stops change from week to week
    ([the v0.5 reality check](reality-check-v0.5.md)), so a verdict other than
    `calibrated` can be right.

  Spec §11 states both as criteria. The same inputs give the same fitted model, byte for
  byte, on every platform.
- The nightly job for the fitting comes with it.

**M50 The fit in the viewer.** Status: done (2027-01-02, PR #385; designed in ADR-0078).

- The panel of a station shows its simulated against its measured values, and marks
  those that miss their threshold (the detail level of spec §14).
- Proof: on a fitted model and on one that was rejected, each value, its error and its
  verdict are those of the report, and a station without measured values says so.

**M51 What each stop of a day cost.** Status: done (2027-01-02, PR #389 and
#390; designed in ADR-0077).
Two pull requests: the command, whose result an agent can read, then its view.

- One gives the list of a day's stops and its count. taktsim plays that day again with
  these stops in place of random ones, and then without each of them in turn: so many
  parts did this stop cost. If the count is lower than the stops explain, it says how
  many parts are missing.
- `explain` ranks changes for the average day; this is about one day that was. It takes
  from before: the list of stops as observations, and the fitted cycle times. The days
  before are played too, so that a day begins where the one before ended. In a trial on
  simulated days, a cycle time 5 % too short made it report missing parts on 38 of 40
  days on which nothing was missing. So it says nothing about a day until a check shows
  that the model matches ordinary days.
- Proof: a day calculated by hand; and the generated days of spec §11, with and without
  a station that was secretly slower. The viewer shows the values and verdicts of the
  command.

**Two small things by touch** (owner, 2027-01-02), before the owner looks at the viewer: on a
phone the buttons are at least 44 pixels high and wide, and one can step from stop to stop, which
needs the Shift key today.

**M52 Release.** The order of the last steps: the owner looks at the viewer and says that
the content is finished; then the review of the architecture; then a new measurement of
the viewer, only if what draws has changed (ADR-0062 §6); then the release's texts and its
pull request, which is opened last; then the owner approves, tags and publishes. A new
crate needs a token on crates.io once ([`docs/releasing.md`](releasing.md)).

- The release notes name what behaves differently from 0.5: a stop without a length counts
  as a stop in `compare`; `run` warns of a planned stop that is due as the run starts; and
  in Rust, units and the reasons for no interval are types and no longer text.

**Not in v0.6:** an included file that brings its own materials and products. It comes
when a user first splits such a model; what the same id in two files means is decided
then.

---

## Later tiers (outline)

The CSV adapter, the former M11, is no longer here: it came with M15a
("Finished: v0.2 Agent" below).

### Left by the viewer (2026-12-23)

None of it held up v0.4.

- **Smoothness on battery with 500 stations:** the highest speed, zooming and scrubbing miss
  the target for the time between pictures there (`docs/v0.4-acceptance.md`).
- **Scrubbing with 500 stations that all have shapes of their own** misses the target for the
  time between pictures, plugged in too. In Firefox one run missed it with the usual symbols, and
  a later one met it.
- **1,000 stations,** twice the reference load, still cause pauses of over 50 ms.
- **The list "Stops and waits"** is shorter after a jump than after playing to the same moment.
- **By touch** one can't step from stop to stop: with v0.6, before M52.
- **The measuring check** (`npm run measure`) says that the view or the clock moved after an
  edit; it should say which of the two.

### Moved out of v0.2 (owner, 2026-12-05)

Spec §11 lists these with their acceptance criteria. None is needed to
check a model against measured data. The owner places each in a tier;
the spec's table says when for each.

- **Line vocabulary.** BatchProcess;
  material units (`kg`, `l`, `m`) and speeds (ADR-0012); lineage, and with
  it scrap and rework rates per material;
  and what of materials and parts lists Assembly does not need.
  The parts can come one at a time. Assembly, Split, order lists and
  on-time delivery left this group for v0.3 Lines (owner, 2026-12-20;
  ADR-0050); Conveyor, and Store with replenishment and release control (push,
  Kanban, CONWIP), left it on 2026-12-24. Conveyor and CONWIP are in v0.7
  (owner, 2026-12-25), the others in v0.8.
  Two details to settle when a part is built: that units queue
  on a Conveyor whose exit is blocked, where the spec says only that they
  keep their order and take length ÷ speed; and for BatchProcess, that a
  batch holds one product, that its time may depend on its size, and that
  a changeover applies to it as to a Machine.
- **Data sources beyond CSV.** Parquet, OPC UA and MQTT adapters. Need the
  async boundary ADR (spec §15) for the two network adapters, and the
  owner's go-ahead for a dependency that is large.
- **Python bindings for `validate` and `run`** (the former M12, moved out of
  v0.1 by the owner, 2026-12-05), built when early users ask for them:
  PyO3 and maturin, abi3 wheels for every tier-1 target so `pip install`
  never needs a compiler, API shape per ADR-0005; `.pyi` stubs generated,
  committed and checked; `pyright` strict and `ruff`; a `pytest`
  schema-contract suite with the same results as the Rust API. No name is
  reserved on PyPI until then, and the unfinished package was removed from
  the repository (both owner, 2026-12-23); the package is in Git:
  `git show b5b68ca:python/`.

Where an ADR or a comment in the code says "v0.2"
for one of these, read "when it is placed". For Assembly, Split and
order lists, which left the first of them on 2026-12-20, read "v0.3", and
for the viewer, which left this list on 2026-12-22, read "v0.4". For Conveyor,
which left it on 2026-12-24, read "v0.7", and for Store and release control
"v0.8", but for a cap on the units in an area (CONWIP), "v0.7" (ADR-0050).

### Not placed in a tier (owner, 2026-12-06)

**Data sharing and the parameter library** (spec §12), moved out of Calibrate
(owner, 2026-12-24): the sharing client, the library service and its priors.
They need a service operated in the EU, a lawyer's review and at least five
contributing organisations, so they wait until taktsim has users outside the
project who want to share. Needs an ADR: the parameter library.

### The tiers after v0.2

After a pass over seven kinds of line on 2026-12-20
([`docs/coverage-2026-12.md`](coverage-2026-12.md)) the owner added v0.3
Lines and placed the findings (ADR-0050). On 2026-12-22 the owner put the
viewer before Calibrate, as v0.4, and on 2026-12-24 People and stops, as v0.5.
Calibrate, Optimize and Plant moved up one number each time, and this file, the spec and the ADRs name the new numbers.

- **v0.3 Lines.** Which kinds of line a model can describe: "v0.3 Lines"
  above. The versions after it are about what one does with a model.
- **v0.4 Viewer.** See the line, and watch it run: "v0.4 Viewer" above.
- **v0.5 People and stops.** What decides the output of a real shift besides
  the machines: "v0.5 People and stops" above.
- **v0.6 Calibrate.** The results of a run in the viewer, then fit a model to what the plant
  recorded, then what each stop of a day cost: "v0.6 Calibrate: first, the results in the
  viewer" above.
- **v0.7 Optimize.** First, special rules without Rust (owner, 2026-12-25;
  ADR-0050): conditions in the model that read the line, such as "start when
  30 parts wait, stop at 10". They answer five questions of a station: may I
  start now, which part is next, where does this part go, how fast do I work,
  when do I stop. They come before `optimize` because the numbers in a rule
  are what it should search for. With them, from v0.8: a process time that
  follows a buffer's fill or the calendar, and a cap on the units in an area
  (CONWIP). About two milestones. Not covered, and still known gaps or not
  placed: a longest allowed waiting time, a batch that starts with a minimum
  load, and a resequencing store. A line being modelled that needs a rule
  earlier is the reason to move this forward.
  Beside them, the Conveyor, from v0.5 (owner, 2026-12-25): a length and a
  speed, also one that stands still when its exit is blocked. It belongs beside
  the rule that slows a machine as the belt behind it fills. Until then a
  Machine with room for many units stands in for it, but not for a belt that
  stops.
  The viewer's **three places** (owner, 2027-01-02; "The viewer goes along") are the first work
  on the viewer in this version, before the view of two versions, so that each new view has its
  place from the start. The Answer begins with what `explain` and `compare` say and grows with
  what follows here. It always says how sure it is and whether the model was compared with the
  plant, a `rejected` model included, and it never says "buy": what a change costs, taktsim does
  not know. Two prices that the reader types in give a simple payback time, until v0.8 brings
  costs. An agent can give the same prices and read the same answer.
  Then `optimize`, `experiment` over many designs at once,
  and in the viewer comparison views and parameter
  write-back (playback moved to v0.4, 2026-12-22). The comparison views begin
  with `what-if`: two versions of a line side by side, with the differences and
  verdicts that the command prints (owner, 2026-12-27). The comparison of two
  runs with common random numbers moved to M15b (owner, 2026-12-05).
  Right after `optimize` (owner, 2027-01-01): **what would overturn a change**.
  One names a change, such as a faster press, and the gain it must bring.
  taktsim looks for what speaks against it: a simpler change that brings as
  much, and how far each number of the model may be off, alone or all together,
  before the change no longer brings that gain. `optimize` searches for the
  best change; this tests one that somebody already wants. It builds on the
  paired runs of `what-if` and `explain` and on the search of `optimize`, and
  its place in the viewer is beside the view of two versions. Its weakness: it
  only attacks what the model contains, so it says what it did not try and
  whether the model was compared with the plant. What it tries, or names as not
  tried, includes the shape of a distribution and not only its average: in a
  trial, parts that arrived evenly, not at random, took away nearly all of the
  gain. For its design: a simpler change may need a station or a buffer that
  the model does not have, and `--set` cannot add one. When v0.8 brings costs,
  it can compare money too. The version gets longer with it. If it gets too
  long, the Conveyor could move to v0.8; that is not decided.
- **v0.8 Plant.** Transport resources, planned maintenance by calendar, energy
  and cost (also in the viewer's Answer: owner, 2027-01-02), hierarchical models and scenarios, result charts, semantic zoom,
  GOVERNANCE. Added (owner, 2026-12-24): Store with replenishment, and release
  control (push, Kanban). A process time that follows a buffer's fill or the
  calendar, and CONWIP, moved to v0.7 (owner, 2026-12-25). The result charts
  include three of commands that print only text today (owner, 2026-12-27): a
  curve over the settings of a `sweep`, the model against the plant for
  `compare`, and the spread of a `run` over its seeds. Beside that spread, a jump to
  the worst run, to see what went wrong in it (owner, 2027-01-01).
- **v1.0 Stable.** Format 1.0 frozen, migrations, AutomationML import,
  complete docs, mutation gate on core, two external component
  contributions.

### Left by the review of the architecture (2026-12-22)

What stays of issue #162. None of it changes what a user gets today.

- **With v0.6:** planned stops in `heavy_clay.yaml` (M49, which fits it).
- **With M31's reasons:** the text view stops keeping its own list of states that a
  station may never reach.
- **Before v1.0:** which internals the crates export, a rule for
  `#[non_exhaustive]`, and one table of error names, from which `describe` lists
  them, with the keys that each error always has (`found`, `allowed`, `example`).
- **With a second domain:** the domain framework in a crate of its own. Until
  then new code there does not import from the production components.
- **Closed without work:** splitting the big files for its own sake, `--set` with
  positions in a list, bare numbers for shares in signatures, `5 items` as
  a second word for `5 parts` (the error offers the right one), and the defaults of
  `--max-memory-mib`, `--threads` and `--store` as fields (the last two depend on the
  machine and the folder; the help states all three).

### Known gaps, in no plan (2026-12-20)

What a believable model of a line needs, by the seven reports of the
coverage pass, and neither the spec nor a version plans (ADR-0050;
[`docs/coverage-2026-12.md`](coverage-2026-12.md)). They are written down
so that nobody has to find them twice; none is promised. Where a planned
item comes near a gap, the entry says how far it reaches. In brackets, the
kinds of line that asked. One of the seven reports covered two kinds of
line: "low-rate assembly" (a few large units a month) and "lot production"
(high volume, released lot by lot).

- **A route per part type, and a counted second pass** through the same
  stations (machining, where a true job shop cannot be modelled without
  it; electronics, for a board with parts on both sides).
- **A longest allowed waiting time,** after which a unit is lost or redone
  (batch process, electronics, low-rate assembly, lot production).
- **Lots judged by a sample:** units keep their lot, and a test of some
  decides for all (lot production).
- **Crews and jobs inside a station, work that does not fit the takt, and
  work that travels with the unit** (low-rate assembly, car assembly).
  That one task may need several people is with M36 in v0.5.
  What stays here: the work of a station stated in labour hours, a
  duration that follows the size of the crew, and jobs inside a station
  with their own order.
- **A work time that falls with the unit number** (low-rate assembly).
- **Several attributes per unit,** in place of one variant name per
  combination (car assembly).
- **Parts in the unit's own sequence** (car assembly).
- **A resequencing store,** with lanes and a release rule (car assembly).
- **A limit on material over an area,** across several stations and
  buffers (lot production): placed in v0.7, with special rules (ADR-0050).
- **A tank or buffer for one product at a time,** cleaned before another
  (batch process).
- **Scrap caused by a stop** (bottling; electronics, in its oven). M35's
  format leaves room for it.
- **A first-piece check after a setup** (machining).
- **Changeover families,** in place of every pair in the setup matrix
  (electronics, machining).
- **A stated pack size,** so that results convert when one unit stands for
  many (bottling).
- **Sequence quality and overtime as results** (car assembly).
- **A changeover or a clean after a stated number of units, or between
  two lots of one product** (lot production; batch process, for a clean
  after every batch). A changeover today needs a change of variant.
  A clean after a number of units at one station is a stop counted in cycles
  (M35, v0.5); one that depends on more than a count is for v0.7's special
  rules (owner, 2026-12-25). What stays here is the pause between two lots.
- **Transport on a fixed round with a timetable,** such as a tugger train
  that serves many stations (car assembly). v0.8's transport resources
  answer transport orders by a dispatching rule; a round is not named.
- **Lots that stay together from machine to machine while scrap counts
  pieces** (machining). v0.3 groups pieces into a load that is worked as
  one unit; a lot whose pieces are worked and scrapped one by one is not
  in it.
- **The number and the length of stops as results,** and as a check in
  `compare` (bottling): placed in v0.5, M35 (owner, 2026-12-25).

---

## Finished: v0.1 Engine

Released as 0.1.0 on 2026-12-06; checklist:
[`docs/v0.1-acceptance.md`](v0.1-acceptance.md).

### v0.1 acceptance criteria → where they are proven

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| A1 | Analytical reference suite passes (M/M/1, M/M/c, 3-station serial line) | M10 |
| A2 | 95 % CIs contain the true value in 93–97 % of 1,000 seeded experiments (steady state: throughput and utilization on short runs, every KPI on long runs; ADR-0027) | M8, re-run in M10 |
| A3 | Warm-up detection recovers a known transient | M9 |
| A4 | Deterministic replay test passes on all three OSes (checked on every tier-1 target, x86-64 and ARM64) | M3 (mechanism), M7 (real models) |
| A5 | Schema committed and fresh (Python stubs moved to v0.2 with the bindings) | M4 |
| A6 | 100 % branch coverage in `taktsim-core` | M0 (gate), M2 (reached) |
| A7 | clippy pedantic clean, no `unsafe` | M0 (gate), every milestone |
| A8 | README example runs in < 1 s from the CLI and from Rust | M13 |

### The milestones of v0.1

| Milestone | What it brought | Done | ADR |
| --- | --- | --- | --- |
| M0 | workspace, lints and CI gates, before any domain code | PR #1, 2026-10-25 | 0006, 0007, 0010, 0011 |
| M1 | units as types, with an exact parser | PR #2, 2026-10-25 | 0012 |
| M2 | the engine core: random streams (M2a), event queue, clock, components and conservation (M2b), a queue benchmark | PRs #3, #5 and #19 | 0001, 0013, 0018 |
| Tracks A to D | statistics (PR #9), the expression language (#10), the benchmark gate (#12), the CSV observation table (#8) | beside M2b | 0014 to 0017 |
| M3 | the trace format, replay, golden traces on every target | PR #21, 2026-11-05 | 0004, 0021 |
| M4 | the model format, loader and schema | PRs #23, #24 and #36, 2026-11-05 | 0002, 0003, 0020 |
| M5 | Source, Machine, Buffer and Sink | PR #41, 2026-11-30 | 0022 |
| M6 | routing, pools, choice and dispatching rules, loops | PR #56, 2026-12-05 | 0009, 0023 |
| M7 | the CLI: `describe`, `schema`, `validate`, `run`, the run store | PRs #42 and #55, 2026-11-30 | 0019, 0024 |
| M8 | KPIs, replications, precision | PR #70, 2026-12-05 | 0025 |
| M9 | steady-state experiments and warm-up; batch means are left for later, as the spec allows | PR #80, 2026-12-05 | 0026 |
| M10 | the analytical reference suite | PR #82, 2026-12-05 | 0027 |
| M11 | the CSV adapter: moved to v0.2, part of M15a | | 0017 |
| M12 | the Python bindings: moved out, see "Moved out of v0.2" | | 0005 |
| M13 | the v0.1 release | PRs #96 to #99, 2026-12-06 | 0031, 0032 |

## Finished: v0.2 Agent

**An agent models a real line, checks the model against measured data, and
answers a what-if about it** (owner, 2026-12-05). Released as 0.2.0 on
2026-12-20, after the owner did the Try it; checklist:
[`docs/v0.2-acceptance.md`](v0.2-acceptance.md).

### v0.2 acceptance criteria → where they are proven

| # | Criterion (spec §11) | Proven in |
| --- | --- | --- |
| B1 | An agent completes the tutorial from the CLI alone, starting from `describe`, in an automated test; the tutorial ends with a model that `compare` passes against a CSV of measured data and with a what-if answered by a difference and its accuracy | M19 |
| B2 | Every command rejects every malformed example with a path-level JSON error | M14, M15a, M15b (commands); M15a, M15c, M16, M17 (model sections) |
| B3 | `describe` is committed and fresh | M14, M15a, M15b (the gate exists since M7) |
| B4 | The CSV adapter passes its fixture tests | M15a |
| B5 | Over 1,000 seeded cases, `compare` fails a model against data generated from that same model no more often than its stated error rate; it fails a model with one deliberately wrong parameter and names the metric | M15a |
| B6 | `compare` reports every observation it did not use, with the reason | M15a |
| B7 | A resource is unavailable exactly when its calendar says so | M16 |
| B8 | Units inspected = units passed + units scrapped + units sent to rework; conservation holds on a reference model with scrap and rework | M17 |
| B9 | Every KPI matches hand-computed reference cases | M16 (KPIs per shift), M17, M18 |
| B10 | The engine's performance and model-size targets met or revised in an ADR with measurements | M20 |
| B11 | On the analytical cases, the 95 % interval of the difference between two designs contains the true difference in 93 to 97 % of 1,000 seeded experiments, for the KPIs and run lengths for which A2 holds (ADR-0027) | M15b |
| B12 | The share of replications in which a metric reaches a stated value states its accuracy; on a case whose true share is known, its 95 % interval contains the true share in at least 93 % of 1,000 seeded experiments (owner, 2026-12-06) | M15b |
| B13 | A Source with a stated order of variants releases them in exactly that order, repeating (owner, 2026-12-06) | M15c |

### The milestones of v0.2

| Milestone | What it brought | Done | ADR |
| --- | --- | --- | --- |
| M14 | reading a run: `trace query`, `render`, each replication's value (M14a); listing, showing and removing runs, runs without traces (M14b) | PRs #105 and #108, 2026-12-06 | 0033 |
| M15a | `compare`: a run against measured data; the start date of a run | PR #116, 2026-12-06 | 0036 |
| M15b | `what-if`: a run against another run, `--set`, targets | PR #120, 2026-12-07 | 0038 |
| M15c | a planned order of variants | PR #104, 2026-12-06 | 0034 |
| Reality check | the first real line, below | PR #126, 2026-12-07 | 0045, 0046 |
| M16 | shift calendars, KPIs per shift, `compare` over shifts; planned stops at varying times | PRs #121, #123, #128, #131 and #146, 2026-12-08 | 0037, 0041, 0042, 0043 |
| M17 | Inspection: scrap and rework | PR #106, 2026-12-06 | 0035 |
| M18 | OEE and setup share | PRs #125 and #141 | 0039 |
| M19 | the agent tutorial, run on every pull request; the CLI reference. The nightly run with a real language model waits for the owner's key and budget | PR #149, 2026-12-08 | 0044 |
| M19a | output for people (owner, 2026-12-11) | PRs #174 to #176, 2026-12-12 | 0049 |
| M20 | the v0.2 release: performance targets met, prebuilt downloads, unsigned for now | PRs #117, #118, #144, #168 and #170, 2026-12-20 | 0040, 0047, 0048 |

### Reality check after M15a to M15c

Done (PR #126, 2026-12-07): [`docs/reality-check-v0.2.md`](reality-check-v0.2.md).
Nobody outside the project uses taktsim yet (owner, 2026-12-05), so the first
real line came from public data. A search on 2026-12-06 found no open data of
a whole real line with events per station, but two candidates, whose licences
are checked again before use: the extrusion and cutting station of a
heavy-clay brick line (University of Cyprus,
[Zenodo](https://zenodo.org/records/24553268), CC BY 4.0), which the check
used, and the event log of a model factory built from construction-kit parts
(University of Trier, [figshare](https://doi.org/10.6084/m9.figshare.20130794),
CC BY 4.0), with the start and end of each step along a flow of several
stations.
