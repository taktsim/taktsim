# 11. Batching and setups

<p class="ts-lede">Changing a station over to another product takes time. Large batches waste less of it, but make parts wait. The best batch size sits in between.</p>

<div class="ts-panel">
<span class="ts-label">You will learn</span>

- What setups are and why they lead to batches.
- The trade-off between capacity lost to setups and time lost waiting for a
  batch.
- Why the smallest batch that keeps up is usually too small, and the
  largest is always too large.

</div>

**Builds on:** [3. Little's Law](03-littles-law.md),
[5. Utilization and waiting](05-utilization.md)

## Intuition

A copy shop prints flyers in red and in blue. Switching colours means
cleaning the press, which takes a while. Switch for every single flyer and
the press spends its day cleaning. Print a month of red before switching and
every blue customer waits weeks. Somewhere between "every flyer" and "every
month" is a batch size where customers wait least.

## Setups and batches

A [setup](glossary.md#setup) is the work of changing a station over from one
product or variant to another: changing a tool, a fixture or a program. While
it runs, the station makes nothing. To pay for a setup less often, parts of
the same variant are grouped into a [batch](glossary.md#batch) and processed
one after the other.

## The running example

Welding in line A now makes several variants of the bracket, and changing
from one variant to the next takes a 4-minute setup. As on
[page 5](05-utilization.md), welding is studied on its own: orders for
single parts arrive at random, on average every 60 s. To keep the example
simple, orders come in runs of one variant. Welding collects orders until
it has a full batch, sets up for that variant, and welds the batch, and the
parts leave together. The next batch is always a different variant, so
every batch costs one setup.

In the model, the setup is one line:

<div class="ts-panel">
<span class="ts-label">Model change · planned for v0.1</span>

```yaml
  - id: weld
    type: Machine
    cycle_time: { dist: lognormal, mean: 45s, sigma: 0.5 }
    setup: { per_variant: 4min }
```

</div>

> **In taktsim.** The batch size and the mix of variants belong to the
> Source: `batch: 20 parts` and `variants: { basic: 80%, premium: 20% }`. In
> v0.1 this is not quite the page's example. A batch is created at the Source,
> all of one variant, and its parts are welded one after the other; they do not
> leave together. The variant of each batch is drawn from the mix, so the next
> batch can be the same variant and then costs no setup. The first part costs
> none either. A station that collects orders until it has a full batch and lets
> them leave together is a separate component, `BatchProcess`, which is planned
> for a later release (spec §11).
>
> With `batch`, the Source's `interarrival` is the time between whole batches,
> not between parts, and the next interval starts only once the last part of
> the batch has left the Source. A Source right in front of welding is
> therefore held up while welding works through a batch, never overloads it,
> and the capacity limit below never shows. To reproduce the page's load, put a
> `Buffer` with far more places than the queue ever reaches between the two, as
> on [page 5](05-utilization.md), and scale the interval by the batch size:
> with batches of 10 parts, `interarrival: { dist: exponential, mean: 600s }`
> for a part every 60 s on average.

> **In taktsim.** What a machine takes next can follow a rule of its own, in the
> `control` section. `minimum_setup` takes a unit of the variant the last committed
> unit was, then the cheapest change, so runs of a variant form by themselves.
>
> ```yaml
> control:
>   dispatch: { weld: minimum_setup }
> ```
>
> The other rules are `fifo` (the oldest ready unit, from any upstream),
> `earliest_due_date`, `shortest_processing_time` (with `cycle_time_by_variant` on the
> machine, or there is nothing to tell the units apart) and `priority_class`. Units
> offered at the same moment all count as waiting: the rule picks among them, not
> whichever happened to be handled first. A rule
> also replaces the `discipline` of a Buffer directly upstream, while it is declared.
> A Source sets what the rules read, until order lists arrive (a later release, spec
> §11): `due_in` (needs `interarrival`) and `priority_mix`.

> **In taktsim.** Some lines change over as one: before the first unit of another variant
> enters, the line runs empty, and then all its stations are changed over together. A `Line`
> with a `setup` does this, and its stations then have none of their own:
> `{id: smt, type: Line, stations: [printer, placer, oven], setup: {per_variant: 15min}}`.
> The time the line needs to run empty is lost too, on top of the setup.

## Capacity: the smallest batch that keeps up

Welding needs 45 s per part plus 240 s per batch, and a part arrives every
60 s. With batches of $b$ parts, its utilization is

$$u = \frac{45 + 240 / b}{60}$$

That has to stay below 1, so $b$ must be larger than 240 / (60 − 45) = 16.
Below that, the queue grows without limit.

## The numbers

Each run covers 20 days and drops the first two as warm-up;
[page 3](03-littles-law.md#reading-simulated-numbers) explains the warm-up
and the ±.

{{#include tables/11-batching.md}}

<figure class="ts-figure ts-widget" data-widget="batching" data-config='{"batch": 22}'>
<div class="ts-label">Figure 11.1 · interactive · teaching simulator, not the taktsim engine</div>
<div class="ts-figure-title">Too small loses capacity, too large loses time</div>
<div class="ts-plot ts-static">
{{#include img/11-batching.svg}}
</div>
<div class="ts-live"></div>
<figcaption>Lead time against batch size: steep on the left, where setups use up almost all spare capacity; straight on the right, where parts mostly wait for their batch to fill. The highlighted point is the batch size in focus, by default the shortest lead time.</figcaption>
</figure>

At 17 parts per batch, welding is busy 99 % of the time and parts need over
an hour. The confidence interval is wide, because at that utilization the
queue swings a lot ([page 5](05-utilization.md)). Lead time is shortest,
about 37 minutes, at 20 to 22 parts per batch.

A part's lead time has four pieces:

- waiting for its batch to fill, on average $(b - 1)/2$ arrival intervals;
- queueing while welding finishes earlier batches;
- the 4-minute setup;
- welding the whole batch, $b \times 45$ s.

The table's last column, and the dashed line in the figure, add up all
but the queueing. At 17 parts per batch that is 8 × 60 s + 240 s +
17 × 45 s, about 25 minutes, so about 40 of the 65 minutes are queueing.
With larger batches the queueing almost vanishes, and the simulation runs
along the dashed line. There lead time rises in a straight line: each extra
part in a batch adds half an arrival interval of waiting for the batch to
fill, and 45 s of welding the batch.

## Rule of thumb

<div class="ts-panel ts-rule">
<span class="ts-label">Rule of thumb</span>

Choose batches somewhat larger than the minimum that keeps up with demand;
lead time is shortest there. Better still, shorten the setup: every minute
saved lowers the minimum batch, and with it the whole curve.

</div>

Shortening setups is a Lean discipline of its own, SMED ("single-minute
exchange of die"), developed by Shigeo Shingo, largely at Toyota.

## Try it yourself

In figure 11.1, move the batch size from 17 to 80 and watch the lead time
fall steeply, then rise in a straight line. Then think through a 2-minute
setup: how large must a batch be now? (Larger than 120 / 15 = 8 parts
instead of 16, and the shortest lead time falls with it.)

## Further reading

- Hopp and Spearman, *Factory Physics*, chapter 9, on process and transfer
  batches.
- Shigeo Shingo, *A Revolution in Manufacturing: The SMED System*.

**Next:** [12. Scrap and rework](12-scrap-rework.md): when parts come out
wrong.
