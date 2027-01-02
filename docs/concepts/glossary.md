# Glossary

<p class="ts-lede">Every term of the learning path, in alphabetical order, with the page that introduces it.</p>

### Assembly

A station that joins parts into one product, and starts only when every part on the
product's parts list is there. In a model, the component type `Assembly`, which names the
product it `produces`. [Page 6](06-starving-blocking.md#when-a-station-needs-several-parts).

### Availability

The share of time a station is able to work:
$\text{MTBF} / (\text{MTBF} + \text{MTTR})$. Says
nothing about how long the outages are. Not the availability that taktsim's
OEE output reports: see [Availability (OEE)](#availability-oee).
[Page 8](08-unreliable-machines.md).

### Availability (OEE)

The first factor of OEE, and the `availability` that taktsim reports in its
OEE table and as `oee(<id>)` with `factor` `availability`: the time a station
is busy, divided by its planned time. Planned time is the run less the
station's planned time off (breaks, nights, holidays, hours that an exception
takes out on one date, planned stops that are planned downtime). Every other moment of planned time counts against it:
failures, but also setups, waiting for parts, being blocked, and planned stops
that count as a loss. So it is lower than the MTBF / (MTBF + MTTR)
[availability](#availability) of the same station. taktsim does not report
that one; a station's `down` share shows its failures alone.
[Page 8](08-unreliable-machines.md), [page 10](10-takt-pull.md).

### Batch

A group of parts of the same variant processed together, so that one setup
serves all of them. [Page 11](11-batching-setups.md).

### Blocked

A station is blocked when it has finished a part but cannot pass it on,
because the buffer or station after it is full.
[Page 6](06-starving-blocking.md).

### Bottleneck

The station with the least capacity once its losses, such as failures, are
counted; it limits the output of the whole line. Found by how little it waits, not only by its cycle time.
[Page 2](02-bottleneck.md), [page 9](09-longer-lines.md).

### Buffer

Storage between two stations with a limited number of places, where parts
wait. Decouples the stations. [Page 1](01-production-line.md),
[page 7](07-buffers.md).

### Calibration

Adjusting a model's parameters until its results match observed data, then
checking it on data it was not fitted to. [Page 14](14-model-to-reality.md).

### Capacity

The most a station can make per unit of time when it never waits:
$1 / \text{cycle time}$. [Page 2](02-bottleneck.md).

### Choice rule

How a part chooses among the targets of an edge: `first_free`, `preferred`,
`shortest_queue` or `lowest_utilization`. All but the first look at room first, so a
part never stands at a full target beside a free one.
[Page 9](09-longer-lines.md).

### Coefficient of variation

The standard deviation of a time divided by its mean (CV). 0 means no
variability; an exponential distribution has 1.
[Page 4](04-variability.md).

### Common random numbers

Giving two designs the same seeds, so they meet the same slow parts and
failures and their difference is not just chance.
[Page 13](13-trustworthy-results.md).

### Condition

An expression on an edge, such as `variant == 'premium'`, over a part's `variant` and
`priority`. A part takes the first edge whose condition holds, in the order written.
[Page 9](09-longer-lines.md).

### Confidence interval

A range around a mean estimated from replications, written as
mean ± half-width. It says how precisely the runs pin down the long-run
(true) mean, not how much single runs vary. "95 %" describes the method: of
many such experiments, about 95 in 100 give a range that contains the true
mean. [Page 3](03-littles-law.md#reading-simulated-numbers),
[page 13](13-trustworthy-results.md).

### CONWIP

"Constant work in process": a pull system that lets a new part into the
line only when a finished part leaves, so WIP never exceeds a cap.
[Page 10](10-takt-pull.md).

### Critical WIP

The WIP at which a line without variability reaches its bottleneck rate
(the bottleneck's capacity): $\text{bottleneck rate} \times \text{raw process time}$,
where the raw process time is the sum of all stations' cycle times. [Page 10](10-takt-pull.md).

### Cycle time

The time a station needs per part, without loading and unloading if the model
states them (`load`, `unload`). Some textbooks use the word for lead
time; these pages and taktsim's model files do not.
[Page 1](01-production-line.md).

### Dispatching rule

Which waiting unit a station takes next: `fifo`, `earliest_due_date`,
`shortest_processing_time`, `minimum_setup` or `priority_class`. Declared per station
under `control.dispatch`. [Page 11](11-batching-setups.md).

### Distribution

The rule for how a time varies: which values are possible and how often
each comes up. Part of a model; its mean and CV are exact numbers. Compare
sample. [Page 4](04-variability.md#a-distribution-and-a-sample).

### Due date

When a part or an order should be finished: a date in the list of
[orders](10-takt-pull.md#orders-with-due-dates), whose parts all have it, or a part's
creation plus a Source's `due_in`. A unit without one sorts after every unit with one.
[Page 11](11-batching-setups.md).

### Effective cycle time

A station's cycle time with its losses included, for example
$\text{cycle time} / A$, with $A$ its availability. [Page 8](08-unreliable-machines.md).

### Equipment

In a model, things in limited number that stations share: pallets, fixtures, a gripper. A
station `uses` a piece for its cycle; or a part gets one (`attaches`), keeps it over several
stations and gives it back (`releases`). With none free the station waits, and results say for
how long.

### Exponential distribution

The textbook model of "completely random" times: short times are the most
common, long ones rare, CV exactly 1. [Page 4](04-variability.md),
[page 5](05-utilization.md).

### Gate

A component of a loop where a part can leave it: its edges leave the loop, or are a
split with a target outside it. Every loop needs one. An `Inspection` with `rework_to`
is the usual one: good parts go on, and the others go back. [Page 12](12-scrap-rework.md).

### Half-width

The number after ± in a confidence interval: the interval runs from
mean − half-width to mean + half-width. [Page 13](13-trustworthy-results.md).

### Histogram

A chart of a sample: each bar counts the values that fell into one range.
[Page 4](04-variability.md).

### Idle

A station is idle when it could work but has no part, and a source reaches it
directly or through buffers alone, with no station on the way (a station may
feed it as well): nobody asked, so its waiting says something about demand, not
about the line. A first station is idle; in a single line, a later one is
[starved](#starved). [Page 5](05-utilization.md).

### Inspection

A step that checks parts and sorts them into good, rework and scrap. In a model, the
component type `Inspection`, with its `scrap_rate`, `rework_rate` and `rework_to`.
[Page 12](12-scrap-rework.md).

### Kanban

A pull system with a fixed number of cards per loop between stations; a
station may only make a part when it holds a free card.
[Page 10](10-takt-pull.md).

### Kingman's formula

An approximation of the mean wait in queue at one station:
$\frac{c_a^2 + c_s^2}{2} \times \frac{u}{1 - u} \times t$, with $c_a$ the CV
of the times between arrivals, $c_s$ the CV of the process time, $u$ the
utilization and $t$ the mean process time. Needs $u$ below 1. Exact when both
arrivals and process times are exponential (M/M/1).
[Page 5](05-utilization.md).

### Kolmogorov–Smirnov distance

A measure of how well a distribution fits measured times: the largest gap
between the share of times below a value and the share the distribution
predicts. 0 is a perfect fit. [Page 14](14-model-to-reality.md).

### Lead time

The time a part spends in the line, from entering to leaving, waiting
included. A part that was in the line when the run started has none, as
nobody knows when it came. [Page 1](01-production-line.md).

### Lateness

When an order was finished minus when it was due: 2 hours is two hours late, −2 hours is two
hours early. [Page 10](10-takt-pull.md#orders-with-due-dates).

### Little's Law

$\text{WIP} = \text{throughput} \times \text{lead time}$, for long-run averages
of almost any system.
[Page 3](03-littles-law.md).

### Load

Pieces that go through a station together, such as the bricks on a kiln car. In a model, a
product that an Assembly fills and a `Split` empties; in between it counts as one part.
[Page 6](06-starving-blocking.md#loads).

### Lognormal distribution

A common model for process times: always positive, with a long tail of slow
cases. Given by its mean and a shape parameter sigma, which is not the
standard deviation of the times. [Page 4](04-variability.md).

### Median

The middle value when the values are sorted. With an even number of
values there are two middle ones; usually their average is taken. [Page 13](13-trustworthy-results.md).

### Method of moments

Fitting a distribution by giving it the same mean and, where it can, the
same CV as the measured times. [Page 14](14-model-to-reality.md).

### MSER-5

A rule that finds where a run's warm-up ends: it averages the output in
groups of five and picks the cut-off after which the rest varies least.
[Page 13](13-trustworthy-results.md).

### Material

What a part is, such as `frame` or `bolt`. A model that joins parts names its `materials`,
and each Source says which one it brings. A material is not a variant: a heavy and a light
frame are one material in two variants.
[Page 6](06-starving-blocking.md#when-a-station-needs-several-parts).

### MTBF

Mean time between failures: how long a station is up (working or waiting),
on average, before it fails. [Page 8](08-unreliable-machines.md).

### MTTR

Mean time to repair: how long a station is down, on average, after a
failure. [Page 8](08-unreliable-machines.md). A plant's records often count from the moment
the station stopped, so they include the wait for whoever repairs it. In a model that says
who repairs it (`repair_by`) that wait comes out by itself, and `mttr` is the repair alone.

### On-time delivery

The share of orders finished by their due date, of all the orders that were due. An order
that was due and is not finished counts as not on time. On time and in full counts only those
that lost no part to scrap either.
[Page 10](10-takt-pull.md#orders-with-due-dates).

### Operator

In a model, a group of people who can stand in for each other: how many they are, when they
work and how long they walk to a station. A stop, a repair or a changeover that names the
group with `by` or `repair_by` begins when one of them is there; until then the station
waits, and results say for how long. The work itself can need them too: `load` and `unload`
beside a machine that runs alone in between, or `cycle_by` for a whole cycle by hand.

### Order

So many parts of one kind, with the date they may start and the date they are due. It is
finished when its last part has left the line.
[Page 10](10-takt-pull.md#orders-with-due-dates).

### Parts list

What one unit of a product is made of, and how many of each: its bill of materials, `bom`
in a model. Its first line is the main part, whose variant and priority the product takes
over. [Page 6](06-starving-blocking.md#when-a-station-needs-several-parts).

### Pool

An edge with several equivalent targets and a choice rule. There is no pool object in
a model; the edge is the pool. [Page 9](09-longer-lines.md).

### Pull

Releasing work into a line only when something leaves it, as Kanban and
CONWIP do. The opposite of push. [Page 10](10-takt-pull.md).

### Push

Releasing work into a line by a schedule, whatever is inside.
[Page 10](10-takt-pull.md).

### Replication

One run of a model with its own seed, so its random numbers behave as if
unrelated to those of the other runs (independent). Results are means over
replications. [Page 3](03-littles-law.md#reading-simulated-numbers),
[page 13](13-trustworthy-results.md).

### Return lane

Where a part coming back in a loop waits at the station it returns to. It is no place,
and it is served before new parts, so a loop cannot lock up. Where new parts join a loop
only at that station, it never holds more than the loop has places; at a repair bench
that is too slow it grows. [Page 12](12-scrap-rework.md).

### Rework

A faulty part that goes back to an earlier station to be fixed, using its
capacity a second time. In a model, an `Inspection` sends it to the station its
`rework_to` names, and the part counts it in its `reworks`.
[Page 12](12-scrap-rework.md).

### Scrap

A faulty part that cannot be saved and leaves the line. In a model, an
`Inspection` scraps a share of what it inspects, its `scrap_rate`, counted in
`scrapped`. [Page 12](12-scrap-rework.md).

### Sample

A set of times you actually have: drawn from a distribution in a
simulation, or measured on a line. Its mean and CV estimate the
distribution's and miss them by chance.
[Page 4](04-variability.md#a-distribution-and-a-sample).

### Seed

The starting number of a simulation's random numbers. The same seed gives
exactly the same run again; different seeds give runs that behave as if
unrelated. [Page 3](03-littles-law.md#reading-simulated-numbers),
[page 13](13-trustworthy-results.md).

### Setup

The work of changing a station over to another product or variant, during
which it makes nothing. [Page 11](11-batching-setups.md).

### Sink

Where finished parts leave the line. [Page 1](01-production-line.md).

### Source

Where parts enter the line. [Page 1](01-production-line.md).

### Split

Two things have this name. The component type `Split` is a station that makes one part into
many, such as a panel into boards.
[Page 6](06-starving-blocking.md#when-one-part-becomes-many).
And `split` on an edge shares parts out among its targets by fixed percentages, with one draw
per part. A part whose target is full waits for it. [Page 9](09-longer-lines.md).

### Standard deviation

Roughly the typical distance of a single value from the mean; precisely,
the square root of the average squared distance (for a sample, dividing by
one less than the number of values, as STDEV does).
[Page 4](04-variability.md).

### Starved

A station is starved when it could work but has no part, and every path from a
source to it passes a station: a station before it has not delivered, so look
upstream. A station that a source reaches directly or through buffers alone is
[idle](#idle) instead, even if a station feeds it too.
[Page 6](06-starving-blocking.md).

### Station

A place where work is done to one part (or one batch) at a time: a machine,
a workstation, an operator. [Page 1](01-production-line.md).

### Steady-state

An experiment about a line's long-run behaviour; it needs a warm-up to be
discarded. [Page 13](13-trustworthy-results.md).

### Stop share

The share of its planned time in which a [line that moves to a takt](#takt-time) stood
because of a station: the station was broken down or in a planned stop, or its work took
longer than the takt. Two stations can stop the line at once; the time then counts for both.
[Page 10](10-takt-pull.md).

### Takt time

The pace demand sets: $\text{available time} / \text{demand}$. Every station's effective
cycle time must stay below it. [Page 10](10-takt-pull.md).

### Terminating

An experiment with a natural end, such as one shift, that starts from a
defined state. [Page 13](13-trustworthy-results.md).

### Throughput

The number of parts that leave the line per unit of time.
[Page 1](01-production-line.md).

### Utilization

The share of time a station is working. For a station that works on several
parts at once, it is the share of its places in use, so it can be below the
share of time it is busy. [Page 2](02-bottleneck.md),
[page 5](05-utilization.md).

### Validation

Checking that a model, with its fitted inputs, behaves like the real line.
[Page 14](14-model-to-reality.md).

### Variability

How much times differ from one part, arrival or failure to the next;
measured by the coefficient of variation. [Page 4](04-variability.md).

### Warm-up

The start of a steady-state run, when the line is not yet typical; it is
left out of the statistics. [Page 3](03-littles-law.md#reading-simulated-numbers),
[page 13](13-trustworthy-results.md).

### Work in progress

The parts inside the line, started but not finished (WIP).
[Page 1](01-production-line.md).

### Yield

The share of parts that end up good. [Page 12](12-scrap-rework.md). At a station that cuts
one part into many, how many pieces it gives: `created` divided by `consumed` in the results.
[Page 6](06-starving-blocking.md#when-one-part-becomes-many).
