# 6. Starving and blocking

<p class="ts-lede">In a line, stations depend on each other. A slow part upstream leaves the next station without work; a slow part downstream stops the one before it.</p>

<div class="ts-panel">
<span class="ts-label">You will learn</span>

- What starving and blocking are.
- How to read a machine state timeline.
- Why a bottleneck that waits costs output that is never recovered.

</div>

**Builds on:** [4. Variability](04-variability.md),
[5. Utilization and waiting](05-utilization.md)

## Intuition

Two people pack boxes at a table, one folding, one filling, with room for a
single folded box between them. When the folder struggles with a stiff
sheet, the filler stands with empty hands. When the filler is slow with a
box, the space between them fills up, and the folder has to hold the next
box instead of starting another.

The filler with nothing to do is [starved](glossary.md#starved): ready to
work, but no part has arrived. The folder holding a finished box is
[blocked](glossary.md#blocked): the part is done, but there is no room
downstream to put it. Neither is broken, and neither is slow on average.
They are waiting for each other.

## The running example

On [page 5](05-utilization.md), the queue in front of welding had unlimited
room: it could grow as long as it needed to. In a real line the room is limited. Here it
is a buffer of just one place. When that place is full, cutting has to stop:
it is blocked. When cutting falls behind, welding has nothing to work on: it
is starved. A small buffer turns waiting into lost output: even the
bottleneck can no longer count on a queue in front of it.

Line A again, with variable cycle times at both stations (sigma 0.5,
CV 0.53, from [page 4](04-variability.md)) and that one-place buffer:

<figure class="ts-figure">
<div class="ts-label">Figure 6.1</div>
<div class="ts-figure-title">Line A, variable, with a one-place buffer</div>
<div class="ts-plot">
{{#include img/06-line.svg}}
</div>
<figcaption>Both stations now vary by about half their mean from part to part.</figcaption>
</figure>

<div class="ts-panel">
<span class="ts-label">Model change · planned for v0.1</span>

```yaml
  - id: buf1
    type: Buffer
    capacity: 1 parts
observe:
  - throughput(sink)
  - state_shares(cut, weld)
  - wip(buf1)
```

</div>

`state_shares` asks for the share of time each station spends working,
starved, blocked and so on.

## Reading a state timeline

A state timeline has one row per station and shows what the station did
over time. Here each step is 30 seconds, drawn in the state the station
spent most of it in: solid when working, an empty outline when starved,
hatched when blocked. Below the rows is the buffer's fill level, averaged
over each step: a bar at half height means the buffer held a part for half
of those 30 seconds.

<figure class="ts-figure ts-widget" data-widget="timeline" data-config='{"sigma": 0.5, "buffer": 1, "seed": 2}'>
<div class="ts-label">Figure 6.2 · interactive · teaching simulator, not the taktsim engine</div>
<div class="ts-figure-title">Each station stops the other</div>
<div class="ts-plot ts-static">
{{#include img/06-timeline.svg}}
</div>
<div class="ts-live"></div>
<figcaption>The first 30 minutes of a shift. At the highlighted step, welding has taken the last part from the buffer and finished it, while a long cut has not yet delivered the next one: welding is starved. The hatched steps in the cutting row are times when welding was slow and the full buffer blocked cutting.</figcaption>
</figure>

## The numbers

How the two stations spent an 8-hour shift with a one-place buffer, for no,
some and more variability:

{{#include tables/06-shares.md}}

Without variability, cutting is blocked 7 % of the time: it is faster than
welding and has to wait for space. That costs nothing, because welding never
stops. With sigma 0.5, welding is starved 10 % of the time, and the line
makes 576 parts instead of 639, also 10 % fewer. That is no coincidence:
welding is the bottleneck, so every minute it waits is a minute of output
the line never gets back. Cutting is now blocked 15 % of the time. Each of
those minutes is one in which it could have worked ahead, building a stock
for its own next slow cut.

## When a station needs several parts

Many stations join parts: a frame and its bolts, a bottle and its cap. Such a station,
an [assembly](glossary.md#assembly), starts only when everything on its
[parts list](glossary.md#parts-list) is there. It has to wait when *any* one of the
parts is missing, however many of the others lie beside it.

```yaml
format: "1.0"
model: {name: frame-line, seed: 1}
experiment: {type: terminating, horizon: 8h}
materials:
  - {id: frame, unit: parts}
  - {id: bolt, unit: parts}
products:
  - id: vehicle
    bom:
      - {material: frame, qty: 1 parts}
      - {material: bolt, qty: 6 parts}
components:
  - {id: frames, type: Source, material: frame, interarrival: 4min}
  - {id: bolts, type: Source, material: bolt, interarrival: 45s}
  - {id: join, type: Assembly, produces: vehicle, cycle_time: 3min}
  - {id: sink, type: Sink}
flow:
  - [frames, join, sink]
  - [bolts, join]
```

A frame comes every 4 minutes and joining takes 3, so this looks like 15 vehicles an
hour. But six bolts take 6 × 45 s = 4.5 minutes to arrive, so it makes about 13.3 an hour, and
frames queue up while `join` waits for bolts. A [bottleneck](glossary.md#bottleneck) can
be a supply, not only a machine.

> **In taktsim.** Once a model names its `materials`, every Source says which one it
> brings. A `products` entry has the parts list, its `bom` (bill of materials), and an
> `Assembly` names the product it `produces`. The first line of the list is the main part:
> the product takes over its variant and its priority, and its lead time starts when that
> part entered the line. `qty_by_variant: {heavy: 8 parts}` gives a variant its own
> quantity. An Assembly keeps the parts for one unit beside it, so it can wait for the
> last bolt while the others are already there. A product can be a part of another
> product, so assemblies can follow each other.

Each material comes to an Assembly by a way of its own. If frames and bolts shared one
buffer, it could fill up with frames while the station waits for a bolt that no longer
gets in, and nothing would move again. taktsim refuses such a model and says where the
ways meet.

The results count each material apart: `consumed(join)` has a row for frames and one for
bolts, and so has the work in progress, `wip(join)`.

## When one part becomes many

Other stations do the opposite: a saw cuts a panel into boards, a kiln car is unloaded
into bricks. From there on the line works on the pieces, so times that are easy to compare
before the cut are not after it.

```yaml
format: "1.0"
model: {name: panel-saw, seed: 1}
experiment: {type: terminating, horizon: 8h}
materials:
  - {id: panel, unit: parts}
  - {id: board, unit: parts}
components:
  - {id: panels, type: Source, material: panel}
  - {id: saw, type: Split, takes: panel, gives: [{material: board, qty: 8 parts}], cycle_time: 3min}
  - {id: sand, type: Machine, cycle_time: 25s}
  - {id: sink, type: Sink}
flow:
  - [panels, saw, sand, sink]
```

The saw takes 3 minutes and the sander 25 seconds, so the saw looks like the slow one. But
eight boards take the sander 8 × 25 = 200 seconds, longer than the cut. And it gets
worse: a cut panel occupies the saw until the sander has taken its last board. That is seven
boards later, 7 × 25 = 175 seconds in which the saw is blocked. A panel then takes
180 + 175 = 355 seconds, so the line makes 81 boards an hour, where the sander alone
could make 144.

A rack for eight boards between the two solves it: the saw puts all its boards down at once
and starts the next panel. The line then makes about 143 boards an hour, and the sander is the
bottleneck.

> **In taktsim.** A `Split` names the material it `takes` and what one unit `gives`, with a
> `qty` for each material. A yield that varies is a `qty_mix`: `[{qty: 8 parts, share: 95%},
> {qty: 7 parts, share: 5%}]` gives seven boards from one panel in twenty. The pieces take
> over the variant and the priority of the part they came from, and their lead time counts
> from when that part entered the line.

### Loads

A kiln fires bricks by the car, not one by one. Such a [load](glossary.md#load) is a product
like any other: its parts list says how many pieces it holds, an Assembly fills it, and a
Split without `gives` empties it again.

```yaml
format: "1.0"
model: {name: brick-kiln, seed: 1}
experiment: {type: terminating, horizon: 12h}
materials:
  - {id: brick, unit: parts}
products:
  - {id: car-load, bom: [{material: brick, qty: 480 parts}]}
components:
  - {id: press, type: Source, material: brick, interarrival: 1min, batch: 40 parts}
  - {id: load, type: Assembly, produces: car-load, cycle_time: 10min}
  - {id: kiln, type: Machine, cycle_time: 5h, capacity: 30 parts}
  - {id: unload, type: Split, takes: car-load, cycle_time: 8min}
  - {id: sink, type: Sink}
flow:
  - [press, load, kiln, unload, sink]
```

Between `load` and `unload` a car counts as one part, so the kiln's `capacity` is 30 cars.
A car leaves only when it is full: bricks that never fill one stay at `load`. A load is as
old as its oldest brick, and all bricks unloaded from it take over that age and that
brick's variant.

taktsim needs a separate way for each material that comes to an Assembly, as above, so two
materials cut from the same panel cannot be joined again further on. And a brick that is
scrapped after the unloading does not count against the quality in the kiln's
[OEE](glossary.md#availability-oee), only against the stations after the unloading.

## Rule of thumb

<div class="ts-panel ts-rule">
<span class="ts-label">Rule of thumb</span>

Time the bottleneck spends starved or blocked is output lost for good. In a
variable line, the stations around the bottleneck have to be protected
from each other.

</div>

The next page is about the most common protection: a bigger buffer.

## Try it yourself

In figure 6.2, set sigma to 0 and the timeline turns regular: cutting is
blocked a little in every few steps, welding never waits. Raise sigma and
starved steps appear in the welding row; raise the buffer and most of them
disappear again. Press "New run" to see another shift with the same
settings.

## Further reading

- Gershwin, *MIT 2.854*, lecture notes on two-machine lines with a buffer.
- Stanley B. Gershwin, *Manufacturing Systems Engineering*, chapter 3.

**Next:** [7. Buffers](07-buffers.md): how much buffer is enough.
