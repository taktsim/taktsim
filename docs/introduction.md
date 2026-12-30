<h1 class="ts-sr-only">taktsim documentation</h1>

<div class="ts-hero-block">
{{#include assets/hero.svg}}
<p class="ts-hero-tagline">Simulate a production line from a text file, before you change the real one.</p>
<p class="ts-label">Pre-release · Rust · CLI</p>
</div>

taktsim is a deterministic discrete-event simulation engine for production
systems: lines, cells, warehouses and logistics loops. You describe a line in
a text file: its machines, how long each step takes, and how many parts can
wait between them. taktsim then plays out a shift, a week or a year and
reports what comes out and where work piles up, every number with a
confidence interval. People and AI agents use it through the same command
line.

## Start here

<div class="ts-cards">
<a class="ts-card" href="concepts/index.html"><span class="ts-label">01 · Learn</span><strong>Concepts</strong><span class="ts-card-text">How production lines behave, in 14 short pages: from stations and buffers to simulation results you can trust.</span></a>
<a class="ts-card" href="spec.html"><span class="ts-label">02 · Reference</span><strong>Specification</strong><span class="ts-card-text">What taktsim will do: the model format, the command line, calibration and verification.</span></a>
<a class="ts-card" href="roadmap.html"><span class="ts-label">03 · Plan</span><strong>Roadmap</strong><span class="ts-card-text">The milestones of each version, and what each one proves.</span></a>
<a class="ts-card" href="adr/index.html"><span class="ts-label">04 · Decisions</span><strong>Architecture decisions</strong><span class="ts-card-text">Every choice the specification leaves open, with its trade-offs.</span></a>
</div>

## A line in a few lines

Two machines with a shelf between them. Cutting takes 42 s per part on
average, welding 45 s, and both vary from part to part:

<div class="ts-panel">
<span class="ts-label">Model · v0.1</span>

```yaml
format: "1.0"
model:
  name: line-a
  time_unit: s
  seed: 42
experiment:
  type: terminating
  horizon: 8h
components:
  - id: source
    type: Source
  - id: cut
    type: Machine
    cycle_time: { dist: lognormal, mean: 42s, sigma: 0.5 }
  - id: buf1
    type: Buffer
    capacity: 20 parts
  - id: weld
    type: Machine
    cycle_time: { dist: lognormal, mean: 45s, sigma: 0.5 }
  - id: sink
    type: Sink
flow:
  - [source, cut, buf1, weld, sink]
observe:
  - throughput(sink)
  - wip(buf1)
```

</div>

On paper, welding sets the pace at 640 parts per shift. Played out part by
part, the line makes about 635: now and then one machine runs slow and the
other has to wait for it. With room for one part on the shelf instead of 20,
it would make about 576. Page 7 of the concepts,
[Buffers](concepts/07-buffers.md), explains why.

## Where it stands

taktsim runs the model above, from the command line and from Rust;
`cargo install --locked taktsim-cli` installs the command (0.5.0); each release
also has the program ready to download, with no Rust needed ([Install](install.md)).
v0.2 adds shift calendars with planned stops, inspection with
scrap and rework, OEE, `compare` against a plant's measured data, and `what-if`
between two runs. v0.3 adds parts lists, splitting, repair beside the line, order lists
with due dates, and stations that act together. v0.4 adds `taktsim view`, which shows the line
running in your browser and follows the file while you edit it, and, as a trial, shapes of your own for its
machines and products. v0.5 adds several kinds of stop on one station, the people a line waits for,
shared equipment such as pallets, one value tried at several settings (`sweep`), and what to
change first (`explain`). [The agent tutorial](tutorial.md) takes a model from a description
of a line to a comparison that passes. [Try it](try-it.md) walks through it in half
an hour, and [Explore more](try-it-more.md) has the rest. The [roadmap](roadmap.md) tracks what comes next, the acceptance
checklists of [v0.1](v0.1-acceptance.md), [v0.2](v0.2-acceptance.md),
[v0.3](v0.3-acceptance.md), [v0.4](v0.4-acceptance.md) and [v0.5](v0.5-acceptance.md) link each
criterion to its test, and the [README](https://github.com/taktsim/taktsim#readme)
has the current status and a 30-second start.

<div class="ts-steprow" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i></div>
