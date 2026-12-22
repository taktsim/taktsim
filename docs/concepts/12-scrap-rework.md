# 12. Scrap and rework

<p class="ts-lede">Not every part comes out right. Scrapped parts are lost, reworked parts come back for a second pass, and both use capacity that good parts needed.</p>

<div class="ts-panel">
<span class="ts-label">You will learn</span>

- What inspection, yield, scrap and rework are.
- Why rework is not free even when the part is saved in the end.
- How to estimate the good output of a line from its scrap and rework
  rates.

</div>

**Builds on:** [2. Capacity and the bottleneck](02-bottleneck.md),
[5. Utilization and waiting](05-utilization.md)

## Intuition

A bakery bakes 100 loaves an hour. Two come out burnt and go in the bin;
five come out pale and go back into the oven for another ten minutes. The
burnt ones are plainly lost. The pale ones are saved, but each took oven
space twice, space that five new loaves could have used. At the end of the
day the bakery sold fewer loaves than its oven could bake, although nobody
was idle.

## Words

- An [inspection](glossary.md#inspection) checks each part and sorts it:
  good, rework or scrap.
- [Scrap](glossary.md#scrap) is a part that cannot be saved; it leaves the
  line.
- [Rework](glossary.md#rework) is a part that goes back to an earlier
  station to be fixed, and then through the inspection again.
- [Yield](glossary.md#yield) is the share of parts that end up good.

## The running example

This is line A from [page 7](07-buffers.md), variable and with five buffer
places, plus a 40-second inspection after welding. We call it line C. A
part found faulty is either scrapped or sent back to welding, where it
waits in a queue of its own that welding serves before new parts.

<figure class="ts-figure">
<div class="ts-label">Figure 12.1</div>
<div class="ts-figure-title">Line C: welding with an inspection after it</div>
<div class="ts-plot">
{{#include img/12-line.svg}}
</div>
<figcaption>The loop above the line sends reworked parts back to welding; the arrow below the inspection is scrap leaving the line.</figcaption>
</figure>

<div class="ts-panel">
<span class="ts-label">Model · line C with an inspection</span>

```yaml
format: "1.0"
model: {name: line-c, seed: 42}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source}
  - {id: weld, type: Machine, cycle_time: 45s}
  - id: qc
    type: Inspection
    inspection_time: 40s
    scrap_rate: 2%
    rework_rate: 5%
    rework_to: weld
  - {id: sink, type: Sink}
flow:
  - [source, weld, qc, sink]
```

</div>

> **In taktsim.** An `Inspection` works like a machine, with `inspection_time` for
> its cycle, and then decides each part's outcome. A scrapped part leaves the line and
> counts in `scrapped(qc)`; a reworked part goes back to the station that `rework_to`
> names. The flow needs no edge back: `rework_to` is the way back. The rates are
> shares with their unit, `2%` rather than `0.02`. Two more keys say how the loop
> ends: `retest` gives the rates for a part back from rework (`{scrap_rate: 0%,
> rework_rate: 0%}`: a repaired part always passes), and `max_reworks: 2` scraps a part
> that would be sent back a third time.

A part carries its history with it: its *quality* (`unchecked`, `passed` or `rework`)
and how many times it was sent to rework, `reworks`. Only an Inspection changes them,
and a condition can read both, such as `when: "reworks > 0"` to send repaired parts
their own way.

Products differ: `scrap_rate_by_variant: {premium: 4%}` gives a variant its own scrap
rate, beside the `scrap_rate` that all others take. `rework_rate_by_variant` and
`inspection_time_by_variant` work the same way.

Every loop needs a way out, its *gate*: a component whose edges leave the loop, or are a
split with a target outside it. An Inspection with `rework_to` is the usual one. A
condition alone is no way out: nothing in a loop without a gate changes a part, so a part
the condition sends back would be sent back every round, for ever.

A part coming back never waits for a place. It joins that station's *return lane*,
which is served before any new part, like the queue in the text above. So a loop with
finite places cannot lock up.

### Repair beside the line

Often a faulty part does not go back to welding but to a *repair bench* beside the line,
which only faulty parts visit, and from there to the inspection again:

```yaml
format: "1.0"
model: {name: line-c-bench, seed: 42}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source}
  - {id: weld, type: Machine, cycle_time: 45s}
  - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: repair}
  - {id: repair, type: Machine, cycle_time: 5min}
  - {id: sink, type: Sink}
flow:
  - [source, weld, qc, sink]
  - [repair, qc]
```

`rework_to` names the bench, and one more line of the flow leads from it back to `qc`.
Now a repair costs welding nothing; it costs the bench 5 minutes and `qc` a second
inspection. A repaired part waits its turn at `qc` like any other.

The line never waits for the bench. If the bench is too slow, faulty parts pile up in
front of it, as they would on the floor, and the line goes on. A
bench that works close to 100 % of the time is the sign; `wip(repair)`, in the output of
`--format json`, is how many parts are there on average.

### From Rust

Line C, with rework to welding, runs like every other model, and its trace states each outcome:

```rust
use taktsim_components::{FlowMessage, Outcome, RunOptions, standard};
use taktsim_model::{Format, Loader};
use taktsim_trace::{Record, TraceReader};

let registry = standard()?;
let model = Loader::new(registry.catalog()).load_str(
    r#"
format: "1.0"
model: {name: line-c, seed: 42}
experiment: {type: terminating, horizon: 8h}
components:
  - {id: source, type: Source}
  - {id: weld, type: Machine, cycle_time: 45s}
  - {id: qc, type: Inspection, inspection_time: 40s, scrap_rate: 2%, rework_rate: 5%, rework_to: weld}
  - {id: sink, type: Sink}
flow:
  - [source, weld, qc, sink]
"#,
    Format::Yaml,
)?;
let (trace, report) = registry
    .prepare(&model, RunOptions::new())?
    .run_traced(Vec::new())?;
assert!(report.items.delivered.get() > 500);
assert!(report.items.scrapped.get() > 0);

let mut reader = TraceReader::<_, FlowMessage>::new(trace.as_slice())?;
let (mut inspected, mut reworked) = (0, 0);
while let Some(record) = reader.next_record()? {
    if let Record::Decision { message: FlowMessage::InspectionDecision(outcome), .. } = record {
        inspected += 1;
        if outcome.outcome == Outcome::Rework {
            reworked += 1;
        }
    }
}
// One outcome per inspection: a reworked part is inspected again.
assert!(reworked > 0);
assert!(inspected > report.items.delivered.get());
# Ok::<(), Box<dyn std::error::Error>>(())
```

The result counts the outcomes too: `inspected(qc)` in all and per outcome, and
`outcome_shares(qc)`, the share of each. A part inspected twice counts twice.

## The numbers

Each run is a week of five shifts; the table gives results per shift, with
the ± explained on [page 3](03-littles-law.md#reading-simulated-numbers).

{{#include tables/12-quality.md}}

<figure class="ts-figure">
<div class="ts-label">Figure 12.2</div>
<div class="ts-figure-title">Every scrapped or reworked part takes welding time from a good one</div>
<div class="ts-plot">
{{#include img/12-bars.svg}}
</div>
<figcaption>What welding's 640 possible operations per shift turn into, for each case: good parts, rework passes, scrapped parts and waiting (time welding is starved or blocked, so it does nothing). The highlighted row is 2 % scrap and 5 % rework.</figcaption>
</figure>

Welding is the bottleneck and works 98 to 99 % of the time in every case.
What changes is what it works on. With 2 % scrap and 5 % rework, 7 % of its
operations do not become good parts: 2 % are welds on parts that are then
thrown away, and 5 % are second welds on parts that were already welded
once. The good output falls from 626 to 587 parts per shift.

A simple formula, the table's sixth column, predicts this within a few
parts. When the reworked station is the bottleneck, each of its passes ends
as a good part, a rework or a scrap, so

<div class="ts-panel ts-rule">
<span class="ts-label">Good output with scrap and rework at the bottleneck</span>

$$\text{good parts} \approx C \times (1 - s - r)$$

</div>

Here $C$ is the bottleneck's capacity, $s$ the scrap rate and $r$ the rework
rate.

The simulation stays a little below the formula, because variability alone
costs about 14 parts per shift, as the first row shows. Scrap leaves that
gap as it is, but rework narrows it: to about 8 parts at 5 % rework, and 6
at 10 %. Reworked parts wait in their own queue right in front of welding.
When cutting falls behind, welding would otherwise stand idle; now a
reworked part is often there to fill the moment. Weld working rises from
98 % to 99 %.

## Rule of thumb

<div class="ts-panel ts-rule">
<span class="ts-label">Rule of thumb</span>

At the bottleneck, a rework pass costs as much capacity as a new part, and
a scrapped part costs every pass it took. Count both when you ask what
quality costs.

</div>

Where a part is inspected matters too. Scrap found right after the
bottleneck has cost one bottleneck pass; scrap found at the end of a long
line has cost every station's time.

## Try it yourself

- Set the rework rate to 10 % and the scrap rate to 0. What happens to good
  output? (It drops by about 10 %, although no part is lost: rework costs
  pure capacity.)
- Set the scrap rate to 5 % and rework to 0. What does the formula predict?
  (640 × 0.95 = 608 good parts per shift; expect the simulation a little
  below, as in the table.)
- Rework passes go through welding and inspection alike, so they never
  make the 40-second inspection the bottleneck here. Add a cutting station
  before welding, `{id: cut, type: Machine, cycle_time: 30s}` with the flow
  `[source, cut, weld, qc, sink]`, and send rework back to it with
  `rework_to: cut`. Which station carries the extra load now? (Cutting and
  welding both, since a reworked part passes both again. Welding stays the
  bottleneck.)

## Further reading

- Hopp and Spearman, *Factory Physics*, chapter 12, "Total Quality
  Manufacturing", section 12.5, "Quality and Operations".
- Gershwin, *MIT 2.854*, lecture notes on quality and inspection in lines.

**Next:** [13. Simulation you can trust](13-trustworthy-results.md): how
many runs, and what the ± means.
