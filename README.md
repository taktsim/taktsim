<p align="center">
  <img alt="taktsim" src="docs/assets/logo-banner.svg" width="471">
</p>

<p align="center">
  Simulate a production line from a text file, before you change the real one.
</p>

<p align="center">
  <a href="https://github.com/taktsim/taktsim/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/taktsim/taktsim/actions/workflows/ci.yml/badge.svg"></a>
  <a href="#license"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0A0A0A"></a>
  <a href="Cargo.toml"><img alt="MSRV: Rust 1.97" src="https://img.shields.io/badge/MSRV-1.97-0A0A0A"></a>
</p>

<p align="center"><a href="https://taktsim.github.io/taktsim/play/toaster-line.html">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/toaster-line-still.webp">
    <source type="image/avif" srcset="docs/assets/toaster-line.avif">
    <img alt="A line that makes toasters, played by taktsim view: a winder breaks down and waits until a fitter walks up and repairs it, a robot drives screws, and toast jumps out of a toaster being checked" src="docs/assets/toaster-line.webp" width="900">
  </picture>
</a></p>

<p align="center">
  <sub>A line that makes toasters, in <code>taktsim view</code>, with the two fitters who keep it running, new in 0.5. The line is invented and its times are estimates:
  <a href="https://taktsim.github.io/taktsim/play/toaster-line.html">play it in your browser</a>, or <a href="docs/try-it-more.md#18-machines-that-look-like-yours">on your computer</a>.</sub>
</p>

> [!NOTE]
> **Version 0.5.0.** taktsim runs factory models from the command line
> and from Rust, and shows them running in your browser. It is installed with cargo
> or downloaded ready to run. See [where it stands](#where-it-stands) and the
> [roadmap](docs/roadmap.md).

## What it does

taktsim plays out a factory in software. You describe a production line
in a text file: its machines, how long each step takes, how much can wait
between them. taktsim simulates a shift, a week or a year in seconds and
reports what comes out and where work piles up.

Take two machines with a shelf between them. Cutting takes 42 s per part
on average, welding 45 s, and both vary from part to part. Arithmetic says
welding sets the pace: 80 parts an hour, 640 per shift. In practice each
machine sometimes runs slow and the other has to wait. taktsim plays the
shift event by event, many times over, and reports the throughput you
would really get, with an error bar. With a shelf of one, the waiting costs
a lot: about 576 parts. With a shelf of 20, the line makes about 635; most
of the last few parts are lost at the start of the shift, while the shelf
is still filling. The
[concepts guide](https://taktsim.github.io/taktsim/concepts/07-buffers.html)
explains why.

Use it to:

- **ask what-if questions:** a second welder, or a bigger shelf? `what-if`
  says how much it changes, and whether the difference is more than luck;
- **see where the line loses time:** which station waits, for how long and for
  what;
- **check a model against your own line:** `compare` holds its results against
  what you measured on the shop floor, and says where they differ;
- **find the right number:** `sweep` tries one value at several settings, such as one, two or three fitters;
- **know where to start:** `explain` tries a small improvement of each thing and says [which brings most](docs/try-it-more.md#23-what-to-change-first), or that none is shown to help.

## Try it in 30 seconds

From v0.2.0 you can download the `taktsim` program ready to run, for
Windows and Linux, with no Rust: see [Install](docs/install.md).
On a Mac, use [the Docker image](docs/install.md#with-docker).
Otherwise you need Rust 1.97 or newer ([rustup](https://rustup.rs) installs it).
Install the `taktsim` command (a few minutes, once; `--locked` builds it with
the exact versions taktsim was tested with):

```sh
cargo install --locked taktsim-cli
```

Then save this model as `line-a.yaml`. Its source always has a part ready,
so the machines set the pace:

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

Check it, then run it:

```sh
taktsim validate line-a.yaml    # a mistake is reported with its field and the fix
taktsim run line-a.yaml         # one shift, played out event by event
```

`validate` says `valid`. `run` takes well under a second and prints what
happened over the shift:

```text
In 8 h, line-a made 622 parts, 77.8 parts per hour. This is one run: to see how much it varies, run more seeds, such as --seed 1..20.

Time from start to finish  average 13 min 8 s · median 15 min 5 s · 90 % of parts within 17 min 59 s
Parts inside               17.3 on average (buf1 15.3)

Where the time went
  cut   working 92 % · stuck: next station full 8 %
  weld  working >99 % · waiting for parts <1 %
```

To see it happen, `taktsim view line-a.yaml` opens your browser and plays the shift:
parts move, buffers fill, and you can pause, jump to any moment and change the speed.
Save a change to the file, and the page shows the changed line. It runs on your computer
alone, without internet access; Ctrl+C ends it. As a trial, a file beside the model can
give your machines and products shapes of their own, as in the clip above:
[Machines that look like yours](docs/try-it-more.md#18-machines-that-look-like-yours).

One run is one sample. `taktsim run line-a.yaml --seed 1..20` plays the
shift twenty times, on all your cores, and says how sure the answer is:
`633 ± 6 parts`. `--details` adds every number's error bar and the notes
on accuracy. Add `--format json` to any command for
the same result as JSON, the form for programs and AI agents.

**From Rust**, the same two calls, through `taktsim-run` and
`taktsim-components`. You can embed taktsim this way, but these crates are
internal parts of the `taktsim` command, with no stability promise: their API
may change in any release before 1.0. Add the two crates:

```toml
[dependencies]
taktsim-components = "0.5.0"
taktsim-run = "0.5.0"
```

put this in `src/main.rs`, `line-a.yaml` beside `Cargo.toml`, and
`cargo run --release`:

```rust
//! The README's example from Rust: check the model, then run it, as
//! `taktsim validate` and `taktsim run` do.

use std::io::Write;
use std::path::PathBuf;

use taktsim_run::{ModelSource, RunRequest, Store, run, validate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("line-a.yaml"), PathBuf::from);
    let registry = taktsim_components::standard()?;
    let model = ModelSource::Path(&path);

    // Mistakes come back as data: the field, what was found, and the fix.
    let report = validate(&registry, model);
    if !report.valid {
        return Err(report.to_text().into());
    }

    // One run, kept in the nearest `.taktsim/` store, as the CLI keeps it.
    let store = Store::discover(&std::env::current_dir()?)?;
    let response = run(&registry, model, &RunRequest::new(), &store)?;

    // What the model's `observe:` list asks for.
    let mut out = std::io::stdout().lock();
    for metric in &response.result.metrics {
        if metric.observables.is_empty() {
            continue;
        }
        for value in &metric.values {
            let number = value.value.as_f64().unwrap_or(f64::NAN);
            writeln!(out, "{}: {number:.4} {}", metric.name, metric.unit)?;
        }
    }
    Ok(())
}
```

It prints `throughput(sink): 0.0216 items/s` (77.8 an hour) and
`wip(buf1): 15.3263 items`. In a checkout of this repository it is
[`crates/taktsim-cli/examples/readme.rs`](crates/taktsim-cli/examples/readme.rs):
`cargo run --release -p taktsim-cli --example readme -- line-a.yaml`.
CI times both, the commands and this program, on every supported
platform: each must finish in under a second
([ADR-0031](docs/adr/0031-the-v0.1-release.md)).

From Python, call the CLI with `--format json` and read the result;
Python bindings come when users ask for them.

The [try-it page](docs/try-it.md) is a half-hour tour: the line in your browser, error bars, a check
against a week of plant data, a what-if, shifts and OEE. [Explore
more](docs/try-it-more.md) has routing, rework, warm-up, and a queue checked
against its formula.

## Why taktsim

Many simulation tools for manufacturing are graphical desktop
applications: you build the model by hand in a window, and the file is what
the window saves. In taktsim the file is the model, and everything else
starts from it.

- **Your model is a file you can read.** It is plain YAML, written by you or
  by an agent. You can diff it, review it in a pull request and check it in
  CI.
- **Mistakes are caught before the run.** Every quantity has a unit
  (`42s`, `20 parts`). A wrong field is reported with its path and a
  valid example, never halfway through a simulation.
- **Same input, same answer.** The same model and seed give the same
  result, byte for byte, on Windows and Linux.
- **Numbers come with error bars.** A result over several seeds
  carries confidence intervals; a number from one seed says that it has
  none. The engine is tested against queueing problems whose exact
  answers are known.
- **Checked against a real plant.** Compared with six weeks of measured data from
  a real brick plant in Cyprus: 4,010 pieces an hour in the model, 3,930 in the
  plant. [The report](docs/reality-check-v0.2.md) says what the data can't settle.
- **AI agents can use it too.** The `taktsim` command describes its own
  commands and results as JSON, so an agent can build, run and refine
  models the same way a person does.
- **Safe near real machines.** Data adapters only read from production
  systems; no code path writes to a controller.
- **Free and open.** MIT or Apache-2.0, no paid tiers, no telemetry, runs
  on an ordinary PC.

## Who it is for

- **Production and industrial engineers** who want answers about a line
  without buying and learning a large graphical tool.
- **Developers** who want to embed a simulation engine in their own
  software, through the Rust crates. Their API may change in any release
  before 1.0.
- **AI agents** that build and test models on a person's behalf.

## Where it stands

**Works today** (v0.5.0)

- Lines of Sources, Machines, Buffers, Inspections, Assemblies, Splits and Sinks; machines that
  break down, set up between variants, or take several parts at once; a
  Source that releases its variants in a stated, repeating order.
- Several kinds of stop on one station, such as a jam, a tool change after 400 parts and a power
  cut, each with its own times; how many there were, how long they took and what they cost.
- The people a line waits for: groups with their shifts and the time to walk, who repair, clear
  stops, change over, load, unload or work by hand.
- Pallets, fixtures and grippers in limited number, which travel with a part or are shared by
  stations.
- Inspection that passes, scraps or sends parts back for rework, to an earlier
  station or a repair bench beside the line.
- Parts joined into a product by a parts list, one part cut into many, and
  pieces grouped into loads and taken apart again; results per material.
- A list of orders with release and due dates: which finish late, by how much
  and in how many of the runs, and the share on time, and on time and in full;
  they start by release date or by priority.
- Lines whose stations act together: a paced line that moves on as one and
  says which station stopped it, and a line that changes over as one.
- `view`: the line in your browser, playing a recorded run. Pause, step from event to
  event, jump to a breakdown, go to a station and see what it does; each state has a sign
  of its own beside its colour. It follows the model's files as you edit them, and
  `view focus` lets an agent point you to a station at a moment. Light and dark, German
  and English, a view for presentations.
- `view --save`: one run as one web page, for a phone or for somebody without taktsim.
- `view --fit`: at each station what the model says beside what was measured, and whether they match.
- As a trial: shapes of your own for machines and products, which move step by step in their
  cycle, in a file `line.shapes.yaml`
  beside `line.yaml` that an agent can write. Any version may change its format. `shapes`
  checks it, and no result depends on it.
- Shift calendars: shifts and breaks by weekday, holidays, clock changes, and
  planned stops that come at a different time each day, each counted as a loss
  or as planned downtime; every KPI per shift. And what is different on one date: a
  shift that ends early, is closed or extra, or a person who is missing.
- People who are missing by chance: a share of a group, and how long they stay away.
- A run that starts with the parts that are in the line: how many of which variant
  in each buffer and station, and how far along.
- Routing: conditions on a part's variant, choosing the shortest queue or
  the first free machine, splits by share, rework loops, dispatching
  rules.
- Experiments over a shift or in steady state, with the warm-up left out
  (fixed, or found by MSER-5); many seeds in parallel; or as many runs as
  a declared precision needs, within a budget.
- Throughput, work in progress, lead time, utilization, the share of time
  in each state, OEE with its three factors and the lowest of them, setup
  share, and scrap and rework rates, each with a 95 % confidence interval
  over several seeds.
- `compare`: a run checked against a CSV of what the plant measured, or of
  the OEE it reports, value by value, each with a verdict and a stated
  error rate; every row it did not use is listed with the reason.
- `check-data`: what is wrong with a plant's measurements before a model is
  compared with them, each fault with its row, and how much of them can be used.
- `calibrate`: numbers of a model fitted to what the plant measured, each with its
  interval, and a verdict on days that the fit did not see.
- `stop-costs`: what each stop of a day cost in parts, and how many parts are missing
  that no stop in the plant's list explains. `--view` plays that day in the browser, with
  any of its stops struck out.
- `what-if`: two runs compared, paired by seed, each difference with its
  95 % interval and a verdict; `--set` changes one value of a model without
  a second file.
- `sweep`: one value at up to 20 settings, with the best and those not shown to be worse.
- `explain`: a small improvement of each thing in the line, tried and ranked by what it brings.
- For agents: `describe` and `schema`, so an agent learns the commands and
  formats from the command itself; `validate`, `run`, `render` (the line as
  a diagram), `trace query` and the run store. [The agent
  tutorial](docs/tutorial.md) goes from a description of a line and two CSV
  files to a model that `compare` passes and a what-if, and a test runs it
  on every change; the [CLI reference](docs/cli-reference.md) is what
  `describe` prints.
- Checked against queues whose answers are known (M/M/1, M/M/c, a line
  of three stations), and the same trace, byte for byte, on Windows
  and Linux.

The acceptance checklists of [v0.1](docs/v0.1-acceptance.md),
[v0.2](docs/v0.2-acceptance.md), [v0.3](docs/v0.3-acceptance.md),
[v0.4](docs/v0.4-acceptance.md) and [v0.5](docs/v0.5-acceptance.md) link each criterion to its test, with the latest result.

**Not yet:** fitting a model to data (v0.6), searching for the best settings (v0.7), transport between
stations (v0.8).

**Planned releases** ([spec §11](docs/spec.md#11-release-tiers-and-acceptance-criteria))

| Release | What you get |
| --- | --- |
| v0.1 Engine | Machines, buffers, sources and sinks; routing; `validate` and `run` from the CLI and Rust, with error bars |
| v0.2 Agent | An agent models a real line, checks the model against measured data and answers a what-if about it: the rest of the CLI for agents, shifts with planned stops, inspection with scrap and rework, OEE, `compare` against a CSV of measurements, and `what-if` against another run |
| v0.3 Lines | More kinds of line: assembly from a parts list, one unit split into many, rework beside the line, paced lines, order lists with due dates and on-time delivery |
| v0.4 Viewer | See your line in the browser and watch it run: play, pause, jump to any moment; redrawn as the model changes |
| v0.5 People and stops | Several kinds of stop per station, the people a line waits for, shared equipment such as pallets, one value tried at several settings, and which change brings most |
| v0.6 Calibrate | In the viewer, which orders are late, the OEE of each station and what each shift made, at the real date and time; then fit a model to observed data, with an accuracy report; then see what each stop of a day cost in parts, and how many parts are missing that no stop explains |
| v0.7 Optimize | Special rules without Rust, such as "start when 30 parts wait, stop at 10", and a cap on parts in an area (CONWIP); conveyors; then search for the best settings and for what would overturn a change you have in mind, experiments over many designs, and two versions of a line side by side in the viewer, which then begins with a page for the answer and works as well on a phone |
| v0.8 Plant | Transport, stores with replenishment, Kanban, maintenance, energy and cost, whole-plant models, charts of results |

Also planned before v1.0, not yet in a release:
batch processes and live machine data.

To build everything and run the test suite:

```sh
git clone https://github.com/taktsim/taktsim.git
cd taktsim
cargo test --workspace
```

## Get involved

taktsim is early enough that feedback shapes it. **Issues are the way in:**

- **"I tried it":** you ran taktsim on a line, a model or an example. What
  you wanted to find out, and where it was unclear, wrong or missing, is the
  most useful thing you can send.
- **feedback from practice:** which questions do you ask about your lines,
  and which tools fall short?
- **proposals** for components (new kinds of stations), data adapters and
  reference models with known analytical answers, each through its issue
  template.

Pull requests are by invitation: open an issue first, and once the change is
agreed it is labelled `pr-welcome`. [CONTRIBUTING.md](CONTRIBUTING.md) says
why, and what a pull request then needs. See also the [code of
conduct](CODE_OF_CONDUCT.md) and the [security policy](SECURITY.md).

## Under the hood

taktsim is a CLI built as a thin layer over a set of Rust library crates.
The engine knows nothing about machines: machines are components built on
engine primitives. Every change is checked against seven [design principles](docs/spec.md#2-design-principles).

`taktsim-cli` is the crate to install. The other published crates are its
internal parts, public because cargo needs them to build it, not a stable API:
they may change in any release before 1.0.

| Crate | Purpose |
| --- | --- |
| [`taktsim-units`](crates/taktsim-units) | Unit newtypes and parsing |
| [`taktsim-core`](crates/taktsim-core) | Event loop, random streams, trace records and invariants; no I/O |
| [`taktsim-stats`](crates/taktsim-stats) | Confidence intervals, replication control, warm-up detection |
| [`taktsim-calibrate`](crates/taktsim-calibrate) | The search that fits a model's numbers to measured data |
| [`taktsim-model`](crates/taktsim-model) | Model types, the expression language, the loader and the JSON Schema |
| [`taktsim-adapters`](crates/taktsim-adapters) | Data adapters, each behind a Cargo feature (`csv`, read by `compare`) |
| [`taktsim-trace`](crates/taktsim-trace) | Trace writer, reader and replay |
| [`taktsim-components`](crates/taktsim-components) | Source, Machine, Buffer, Inspection, Sink and ShiftCalendar, and the routing between them |
| [`taktsim-run`](crates/taktsim-run) | Validating and running a model into the run store; experiments, KPIs and the result document; `check-data`, `compare`, `calibrate`, `stop-costs`, `what-if`, `sweep` and `explain` |
| [`taktsim-cli`](crates/taktsim-cli) | The `taktsim` command: `describe`, `schema`, `validate`, `run`, `render`, `shapes`, `view`, `check-data`, `compare`, `calibrate`, `stop-costs`, `what-if`, `sweep`, `explain`, `trace query` and `store` |
| [`taktsim-bench`](crates/taktsim-bench) | Benchmarks for the regression gate, and the release measurements |

Supported platforms are Windows x86-64, and Linux x86-64 and ARM64
([ADR-0010](docs/adr/0010-platforms-and-reference-hardware.md)). On macOS you can
build it from source, untested.

## Documentation

The documentation site is at **<https://taktsim.github.io/taktsim/>**.

- [Concepts](https://taktsim.github.io/taktsim/concepts/): how production
  lines behave, a learning path for developers new to manufacturing.
- [Specification](docs/spec.md): what taktsim is and how it behaves. The
  spec still uses the placeholder name `simcode`; read it as `taktsim`.
- [Roadmap](docs/roadmap.md): milestones and the acceptance criteria each
  proves.
- [Architecture decisions](docs/adr/): every choice the spec leaves open.
- [Contributing](CONTRIBUTING.md): setup, the checks CI runs, and the
  rules for commits and pull requests.

## License

Code is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Documentation and benchmark data are licensed under
[CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/).

### Contributions

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.

Every commit must carry a `Signed-off-by:` line (`git commit -s`),
certifying the [Developer Certificate of Origin](https://developercertificate.org/).
