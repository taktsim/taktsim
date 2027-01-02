# Simulation-as-Code: Software Specification

Oct 25, 2026 · @Jerome

This document specifies an open-source library, built on a Rust core, that lets humans and AI agents build, run, calibrate and optimize discrete-event simulations of production systems as code. It is written for the agent that will turn it into a roadmap and ship it.

**How to read this spec.** Rust for the core is the one fixed technology decision. Every other named tool or library is marked *default*: a recommendation the implementing agent confirms or replaces in an architecture decision record (ADR). Every number is an *initial target* to be validated with a prototype before the release that depends on it.

## 1. Purpose and scope

The software is a typed, code-first toolkit for discrete-event simulation of production systems: lines, cells, warehouses, logistics loops. A model is a versioned text file; the engine runs it; the calibrator fits it to observed data; the optimizer searches its parameter space; a self-describing CLI exposes all of this to people and AI agents alike.

**Users**

- AI agents that build, run and refine models on behalf of a person, through the same CLI that people use (section 5).
- Engineers who write or review models in an editor, run them from a CLI and inspect results in CI.
- Developers who embed the engine in their own tools through the Rust crates.

**In scope for v1**

- Discrete-event simulation: material flow, cycle times, buffers, failures, setups, shifts, operators, assembly by bill of materials, batch processes, inspection with scrap and rework, routing and dispatching rules, order-driven production, standard manufacturing KPIs. *Amended by ADR-0050:* also stations that act together (a paced line, a changeover that a group of stations makes together) and shared resources in limited number, such as pallets.
- A declarative model format with a published schema.
- A typed component library and a registry for user-defined components.
- Calibration against observed data, with a quantified accuracy report.
- Parameter optimization and automated what-if experiments.
- Adapters for CSV, Parquet, OPC UA and MQTT inputs, a browser-based viewer with semantic zoom, and opt-in sharing of calibrated parameters.

**Out of scope for v1**

- 3D visualization and physics (kinematics, collisions). The architecture leaves a seam for FMI co-simulation later.
- Control code (PLC logic). The system reads data from machines; it never writes to them.
- A graphical editor. Models are written as code; the visual interface (section 14) shows, explains and replays them and edits parameters only.

## 2. Design principles

Every design decision is checked against these seven rules. A pull request that breaks one needs an explicit exception in its description.

1. **Models are code.** A model is a text file under version control. Anything a person can do in the system, an agent can do through the same API, and vice versa.
2. **Typed end to end.** Every model, parameter, event, result and tool call has a schema. Invalid input is rejected at load time with a message that names the field and the fix, never at tick 40,000 of a run.
3. **Deterministic by default.** Same model, same seed, same engine version: same trace, byte for byte. Nondeterminism is opt-in and labelled.
4. **Verifiable.** The system proves its own correctness continuously: reference models with analytical solutions, runtime invariants, and calibration reports with explicit error bounds. A result without an accuracy statement is not a result.
5. **Self-improving within limits.** Calibration and optimization run as closed loops with declared stopping criteria, budgets and acceptance thresholds. The system reports what it changed and why; it never silently rewrites a model.
6. **Open standards first.** Data in and out uses existing formats (JSON Schema, Parquet, OPC UA, MQTT, FMI, AutomationML) before anything proprietary.
7. **Small, composable core.** The engine knows nothing about machines; machines are components built on engine primitives. New domains are new component packages, not engine changes.

## 3. Architecture

The crates share one data flow: a model file is validated and typed, the engine runs it with registered components, results and trace are compared with observed data, and the calibrator returns a fitted model that re-enters the loop.

&#91;embedded content: crate architecture · one calibration loop\]

`simcode-core` has no I/O and depends only on the units crate; every other crate depends on the core, never the other way round. The CLI, like any later client, is a thin layer over the public Rust API, so every client sees identical behaviour.

## 4. Model format and component library

A model is a YAML or JSON document validated against a published JSON Schema, which is generated from the Rust types (default: \`schemars\`) so that the two can never drift.

**Model document**

```yaml
simcode: "1.0"           # format version: changes only on a breaking change (amended by ADR-0047 §6)
model:
  name: line-a
  time_unit: s
  seed: 42
experiment:
  type: terminating        # or steady_state, which requires a warm-up rule
  horizon: 8h
  precision: { throughput(sink): 2% }   # replications until the CI half-width is within 2 %
components:
  - id: source
    type: Source
    interarrival: { dist: exponential, mean: 40s }
  - id: cut
    type: Machine
    cycle_time: { dist: lognormal, mean: 42s, sigma: 0.08 }
    mtbf: 6h
    mttr: { dist: exponential, mean: 12min }
  - id: buf1
    type: Buffer
    capacity: 20 parts
  - id: weld
    type: Machine
    cycle_time: 45s
    setup: { per_variant: 4min }
  - id: sink
    type: Sink
flow:
  - [source, cut, buf1, weld, sink]   # shorthand for a chain of edges
observe:
  - throughput(sink)
  - state_shares(cut, weld)
  - wip(buf1)
```

From v0.2, shift calendars apply to resources:

```yaml
shifts:                                # v0.2
  - { calendar: two-shift, applies_to: [cut, weld], work: pause, repairs: pause, failures: pause }
```

*Amended by ADR-0037:* the calendar is a component of type `ShiftCalendar` (its `pattern` of shifts with their days, times and breaks, and its `holidays`, in local time). Each `shifts:` entry names it and the Machines, Inspections and Sources that follow it, and declares what a cycle or changeover under way does when working time ends (`work: pause | finish`), and whether a repair and the up-time clock stand still while the resource is off (`repairs`, `failures`: `pause | continue`), each where it acts; `repairs` also for every kind of a station's `stops`, `failures` for those that count calendar time (ADR-0067). While off a resource is in the state `off`. *Amended by ADR-0041:* a pattern entry may also list `planned_stops`, stops at varying times such as cleaning: each begins at a random time in a window of its shift, lasts a random duration, happens with a stated chance, and counts in OEE as planned downtime (the resource is `off`) or as a loss (the resource is `stopped`). *Amended by ADR-0050 and ADR-0074:* from v0.6 a model may also list `exceptions`, what is different on one date: a shift that begins later, ends earlier, has other breaks, is closed or extra (time off decided on the day, overtime), and OEE's planned time follows them; and how many people of a group are missing. They are a section of their own, as `orders` are, so that another week is not another system (ADR-0020 §8). *Amended by ADR-0077:* so is `recorded`, from v0.6: all the stops that a station really had, each with its start and length, in place of its drawn ones.

From v0.2, an experiment may also state the calendar date and time its run starts at, as an RFC 3339 date-time with its offset, `start: "2026-03-02T06:00:00+01:00"` beside `horizon`, so that measured timestamps and the simulation clock line up; a model without it is unchanged (amended by ADR-0036 §1). *Amended by ADR-0037 §3:* a model with a calendar requires `start`, and `offset_changes` lists the instants at which local time changes its offset (daylight saving), each written with the new offset, `["2026-03-29T03:00:00+02:00"]`; a calendar reads local dates and times. *Amended by ADR-0050 and ADR-0076:* from v0.6 a run may also start with units in the line in place of an empty one. They are a section of their own, `fill`, as `orders` are, so that another Monday is not another system (ADR-0020 §8): how many units of which variant, and in a model with materials of which material, are at which buffer or station, and how much of its cycle a unit at a station has left. They count in throughput and WIP, and have no lead time, as it is not known when they came.

**Rules**

- Every quantity carries a unit (`42s`, `6h`, `20 parts`). Unit mismatches are load-time errors.
- Every stochastic parameter is a named distribution with explicit parameters; bare numbers mean constants.
- Every component has an `id` that is unique in the document; references are checked at load time.
- Unknown keys are errors, not warnings.
- A model file is self-contained or uses `include:` with content hashing, so a run can always be reproduced from a model hash.

**Materials and bills of materials**

- Every flowing item has a declared material type with a unit (`parts`, `kg`, `m`, `l`). Continuous materials are handled as discrete lots of a declared size in v1.
- A bill of materials (BOM) is declared once per product variant and referenced by Assembly stations. Multi-level BOMs are modelled by chaining assemblies, each producing a subassembly that the next one consumes.
- Inputs arrive from Sources (purchased parts), Stores (inventory with a replenishment policy) or upstream stations (subassemblies).
- Every produced unit carries a lineage record of the inputs it consumed, so results report material consumption, WIP and scrap per input material, and a finished unit can be traced back to its inputs.

*Amended by ADR-0050:* v0.3 brings products, their parts lists (BOMs) and materials counted in `parts`, as far as Assembly and Split need them. The units `kg`, `m` and `l`, and lineage are not placed in a version, and Stores come in v0.8 (section 11). *Amended by ADR-0054:* a parts list is declared once per product, and what differs for a variant is a quantity in it (`qty_by_variant`); the first material of the list is the main part, whose variant, priority, due date and release the new unit takes over. A model declares the material of every flowing item or of none. *Amended by ADR-0055:* pieces grouped into a load are a product too: an Assembly makes it and a Split gives back its parts list.

Example (Inspection: v0.2; materials, products and Assembly: v0.3, the unit `l` once material units are placed, section 11; amended by ADR-0050):

```yaml
materials:
  - { id: frame, unit: parts }
  - { id: bolt, unit: parts }
  - { id: sealant, unit: l }
products:
  - id: frame-assembly
    bom:
      - { material: frame, qty: 1 parts }
      - { material: bolt, qty: 6 parts }
      - { material: sealant, qty: 0.2 l }
components:
  - id: asm
    type: Assembly
    produces: frame-assembly
    cycle_time: 3min
  - id: qc
    type: Inspection
    inspection_time: 40s
    scrap_rate: 2%
    rework_rate: 5%
    rework_to: asm
```

**Core component library (v1)**

| Component | Parameters | Invariants checked at runtime |
| --- | --- | --- |
| Source | material, arrival distribution (optional: without one, a part whenever the next component takes one; ADR-0022 §7), variant mix, or a stated order of variants that repeats (`sequence`; amended by ADR-0034), batch size | units created = units emitted + units held (ADR-0022 §10); with a sequence, the variants released follow it, from its first entry, repeating (amended by ADR-0034); with orders, exactly the units of the list, none before its order's release date (amended by ADR-0056) |
| Machine | cycle time, cycle time per variant (ADR-0023 §6), MTBF, MTTR, setup matrix, capacity; ideal cycle time, per variant, for OEE (amended by ADR-0039); from v0.5 a Machine, like every other station with an MTBF, may instead state `stops`, a list of kinds, each a breakdown or planned, with its own times and its own name in results, counted in calendar time, in running time or in cycles; MTBF and MTTR stay valid (amended by ADR-0050, ADR-0067) | never more than `capacity` units in process; each change of state, among idle, starved, busy, blocked, setup and down, and off on a calendar (amended by ADR-0037), is one the transition table of ADR-0022 §5 allows |
| Assembly | product and its BOM, cycle time, MTBF, MTTR, setup and capacity as a Machine's; it keeps the parts for one unit, per material (amended by ADR-0054) | starts only when every BOM input is present in the required quantity; consumes exactly the BOM quantities; emits one product unit per cycle |
| Split | the material it takes, output materials and quantities per input unit (left out for a product: its parts list), cycle time, MTBF, MTTR, setup and capacity as a Machine's, a sampled yield as a mix of quantities (amended by ADR-0055) | outputs per consumed input match the declared yield, or are one of the quantities of the sampled one (amended by ADR-0055) |
| BatchProcess | min and max batch size, process time, start policy (full batch or maximum waiting time), capacity | batch size within bounds; no unit enters a running batch; all units of a batch leave together |
| Inspection | inspection time, scrap rate, rework rate, rework destination; rates for a retest after rework, a maximum of reworks per part, capacity, MTBF and MTTR as a Machine's (amended by ADR-0035); ideal inspection time, for OEE (amended by ADR-0039); from v0.3, inspection time and rates per variant (amended by ADR-0050) | units inspected = units passed + units scrapped + units sent to rework, counting each inspection once (amended by ADR-0035) |
| Buffer | capacity, discipline (FIFO, LIFO, priority) | 0 ≤ fill ≤ capacity |
| Conveyor | length, speed, spacing | units keep order; transit time = length / speed |
| Store | materials, capacity, replenishment policy, lead time | stock never negative |
| Operator | a group of interchangeable people, never named persons: size, shift, the tasks it can do and one walking time; several groups may do the same task. A task is, for example, clearing a stop, a repair, a refill, a changeover, loading and unloading, or a whole cycle by hand, and may need several people (v0.5; amended by ADR-0050). *Amended by ADR-0068:* an `Operator` states `people` and `walking_time` and follows a calendar in `shifts`; the task names its groups, with `by`, `repair_by`, `cycle_by` or `inspect_by`, and a station has `load` and `unload`. From v0.6 a group can state with `missing` the share of its people who are missing by chance, and how many shifts in a row somebody stays away (owner, 2026-12-27; section 11; ADR-0074) | a person does one task at a time; never more at work than the group has people, or from v0.6 than are there, but for those who finish a task (ADR-0074); a task has all the people it needs at once, or none (ADR-0068) |
| Equipment (added by ADR-0069) | `count`, `return_time`; a station names what it `uses` for a cycle, what a unit gets there and keeps (`attaches`) and what it gives back (`releases`) | held + returning + free = `count` at every event; a cycle starts only with all the equipment it needs |
| ShiftCalendar | shift pattern (shift name, days, start and end in local time), breaks, planned stops at varying times, holidays (amended by ADR-0037, ADR-0041); from v0.6, `exceptions` on single dates, in a section of their own (amended by ADR-0050, ADR-0074) | a resource is unavailable exactly when the calendar says so: under `work: pause` it is off (or `stopped`, in a planned stop that counts as a loss) exactly outside working time; under `finish` it starts nothing outside it (amended by ADR-0037, ADR-0041) |
| Sink | accepted materials | units received = units delivered (ADR-0022 §10) |

Across the whole model the engine checks conservation at every event, per material type: units created = units in process + units in buffers and stores + units consumed by assembly or split + units scrapped + units delivered to sinks. A violation aborts the run with the event trace that led to it. *Amended by ADR-0054:* the engine checks it over all items, and the component package per material, because the engine knows no materials.

*Amended by ADR-0050 (owner, 2026-12-20):* of the rows above, Assembly and Split come in v0.3, the Operator in v0.5, the Conveyor in v0.7 (owner, 2026-12-25) and the Store in v0.8; BatchProcess is not placed in a version (section 11). Two more things are planned that are not rows of the table. Each is named here so that the format leaves room for it, and is designed by the ADR that builds it:

- **Stations that act together (v0.3).** A group of stations may form a paced line: one takt, its units advance together, and a breakdown or a planned stop at one station stops the group. A group of stations may also make a changeover together, where today each Machine changes over on its own when the first unit of a new variant reaches it. *Amended by ADR-0057:* a `Line` component names its stations, a chain of Machines and Assemblies with room for one unit each, and its `takt`. The line advances when the takt is over, every station is up, in working time and finished or empty, and the component behind has room; the takt stands still while a station is down, stopped or off, and an empty place travels down the line. `stop_share` says which station kept it from moving. *Amended by ADR-0058:* a `Line` may have a `setup`, as a Machine has, with a `takt` or without one, and without one may also hold Buffers, Inspections and stations with room for several units: at a change of variant the line runs empty, all its stations change over at once for one time, and only then does work on the new variant start.
- **Shared resources (v0.5).** A resource in limited number that a station must hold while it works, possibly across several steps, and that returns when it is released: pallets, fixtures, kiln cars and racks, jigs, a shared cleaning unit. Inside, they and the Operator are one mechanism, designed in the Operator's ADR; in a model file they are two words. *Amended by ADR-0069:* the second word is `Equipment`. A model in which stations wait for each other's shared resources for good is refused at load time where that can be seen there; otherwise the run stops and names who holds what and who waits.

**Extensibility.** A component is a Rust type implementing a `Component` trait: a typed parameter struct, a behaviour expressed as a state machine over engine events, and a list of invariants. Components register at compile time through a registry (default: the `inventory` crate), and the schema generator picks them up automatically. A component ships in the library only as Rust code with its tests.

**Routing and control logic**

- The `flow` section is a directed graph, not a chain: edges may branch, merge and loop back (rework). A plain list of ids is shorthand for a chain. *Amended by ADR-0050:* from v0.3 a rework loop may pass through a station that only reworked units visit, such as a repair place beside the line, which ADR-0035 §4 left out.
- Edges can carry a condition on unit attributes (material or product, read as `material` (amended by ADR-0054), variant, quality state) or a split ratio. *Amended by ADR-0035:* in a model with an Inspection, a condition reads the quality state as `quality` (`unchecked`, `passed`, `rework`) and the number of times a unit was sent to rework as `reworks`. Conditions use a small typed expression language that is parsed and type-checked at load time and has no loops, no I/O and no user functions.
- A step can name a pool of equivalent resources with a declared choice rule: first free, shortest queue, lowest utilization, or preferred with fallback.
- Dispatching rules decide which waiting unit a resource takes next: FIFO, earliest due date, shortest processing time, minimum setup (same variant first), priority class. In v1 they are typed enum values; custom rules are Rust components, and from v0.7 also conditions in the model that read the line (below; amended by ADR-0050).
- Release control decides when orders enter the system: push by plan, Kanban loops with a declared card count, or CONWIP with a WIP cap. It comes in v0.8, with the Store, but CONWIP in v0.7, with special rules (section 11; amended by ADR-0050).
- Special rules without Rust (v0.7; added by ADR-0050): a typed condition or expression in the model, in the expression language, that reads the line and answers one of five questions of a station: may it start now, which unit is next, where does a unit go, how fast does it work, when does it stop. It reads a closed set of facts, such as the fill of a buffer, the state of a station, the shift and the time left in it, how long a unit has waited, and counts such as units since the last changeover. It is checked at load time like every other condition, and no program code goes into a model. A run in which nothing can move any more because a rule never becomes true stops and names the rule and the station that waits. The names, the facts and the order in which rules are read at one instant are its ADR's.
- Every control decision is written to the trace with the rule applied and the candidates it chose from, so `explain` can show why a unit went where it did. A queue of more than 1,024 candidates lists its best 1,024 and the total; an order nobody declared (a Buffer's discipline, the oldest offer at a merge) writes no record, since it follows from records already in the trace (ADR-0023 §9).

**Orders and demand**

- Demand is either stochastic (Sources with arrival distributions) or an explicit order list: order id, product, quantity, release date, due date, priority.
- Order lists are imported from CSV or Parquet first and through ERP and MES adapters later; they are validated against the products and BOMs in the model.
- Every unit released for the list belongs to an order, so results report completion time, lateness and status per order.

*Amended by ADR-0050:* order lists, and with them lateness and on-time delivery, come in v0.3. *Amended by ADR-0056:* an order list is written in the model or read from a CSV file (Parquet, ERP and MES adapters are not placed in a version). A Source releases exactly the ordered units; scrap is not replaced. Its `release_rule` says which order starts next, of those whose release date has come: by release date, or by priority. What an Assembly makes belongs to the orders of all the parts it took; units of a Source without orders, such as bolts, belong to none.

Example (v0.1, from milestone M6: conditions, choice rules and dispatching):

```yaml
flow:
  - { from: source, to: cut }
  - { from: cut, to: [weld-1, weld-2], choose: shortest_queue }
  - { from: [weld-1, weld-2], to: qc }
  - { from: qc, to: paint, when: "variant == 'premium'" }
  - { from: qc, to: pack }
  - [paint, pack, sink]
control:
  dispatch: { weld-1: earliest_due_date, weld-2: earliest_due_date }
```

Example (v0.3: an order list and the Source that releases it; amended by ADR-0056):

```yaml
orders:
  from: orders/week-43.csv    # id,product,variant,quantity,release,due,priority
components:
  - { id: frames, type: Source, material: frame, releases: orders }
```

Example (release control: CONWIP is v0.7, section 11; amended by ADR-0050):

```yaml
control:
  release: { policy: conwip, wip_cap: 40 parts }
```

**Observables and KPIs**

KPI definitions follow ISO 22400 where it defines them, so results are comparable with what factories already report.

| KPI | Definition | Notes |
| --- | --- | --- |
| Throughput | units delivered per time unit | per product and material |
| State shares | share of time busy, idle, blocked, starved, down, in setup, and off (planned time off, for a resource on a calendar; amended by ADR-0037), and stopped (a planned stop that counts as a loss; amended by ADR-0041) | per resource; also per shift (ADR-0037 §8); from v0.5, the time down by kind of stop (`stop_share`, ADR-0067), and the time a station waits for a person (`unattended`, ADR-0068) or a shared resource (`unequipped`, ADR-0069; amended by ADR-0050); of an Equipment, the share of the time of all its pieces in which they are held, on their way back and free (ADR-0069); of an Operator, the share of the time of all its people at work (`busy`), walking, free and off (ADR-0068) |
| Stops (v0.5) | number of stops, and their length, mean and longest | per station and kind of stop, for a station with `stops`; also as checks in `compare` (added by ADR-0050, ADR-0067) |
| OEE | availability × performance × quality, reported beside its three factors | per machine and inspection; planned time is the time the resource is not off, from its ShiftCalendar, overtime included, so a planned stop that counts as a loss is inside it; quality from the Inspection's outcomes (amended by ADR-0039, ADR-0041) |
| Lead time | release to completion, per order when an order list exists, otherwise per unit | reported as a distribution, not only a mean |
| On-time delivery | share of orders completed by due date, and the share completed by then and in full; mean and maximum lateness | requires an order list (v0.3; amended by ADR-0050); over the orders due by the end of the run (amended by ADR-0056); from v0.6, when each order was finished, as a check in `compare` (ADR-0036 §3) |
| Stop share | share of a paced line's planned time in which each of its stations kept it from advancing, and in which at least one did | per Line and station; where two hold it at once, both count (added by ADR-0057) |
| Setup share | share of available time spent in setup; number of setups | per resource and per variant change; available time is planned time, as for OEE (amended by ADR-0039); of a Line too, where a changeover made together counts once (amended by ADR-0058) |
| WIP | units in the system and per buffer over time | time-weighted |
| Scrap and rework | rates per inspection and per material | from Inspection and lineage records; per material with lineage, which is not placed in a version (amended by ADR-0050) |

User-defined KPIs are typed expressions over these observables and are validated like every other part of the model.

**Plant extensions (v0.8; the number amended by ADR-0050)**

These features complete the model of a whole plant. They are specified now so the v0.1 format leaves room for them, and built after optimization works, except where a note below says otherwise.

- **Transport resources.** AGV fleets, forklifts and cranes as resources with a layout graph (nodes, paths, distances), speed, load capacity, charging or refuelling, and a dispatching rule for transport orders. Invariants: a vehicle carries at most its capacity; two vehicles never occupy the same exclusive path segment.
- **Maintenance.** Planned maintenance by calendar. Maintenance is a task of an Operator, so staff shortages delay it, as they delay a repair that needs an operator from v0.5 on. *Moved to v0.5 by ADR-0050 (owner, 2026-12-24),* with the list of failures: stops by operating hours, tool changes after a declared number of cycles, and failures whose MTBF counts operating time instead of calendar time (declared per machine). *Amended by ADR-0050:* a tool change after a declared number of cycles also covers a consumable refilled at the machine (a reel, a roll of labels) after a stated number of units, and a clean after a number of units without a change of variant.
- **Plant control.** A process time that follows a buffer's fill or the calendar: a machine that speeds up, slows down and restarts at set fill levels, a kiln pushed more slowly over a weekend. Its ADR decides what a change of speed does to a cycle under way (added by ADR-0050). *Moved to v0.7 by ADR-0050 (owner, 2026-12-25),* with special rules.
- **Energy and cost.** Power draw per resource state (busy, idle, standby, setup, down), an electricity tariff as a time series, and cost rates for labour, material, scrap and machine hours. Results report energy, cost and CO₂ per unit, per order and per resource. Invariant: totals equal the sum of per-state contributions.
- **Hierarchical models and scenarios.** A model can be used as a component in another model through a declared interface (input and output ports, exposed parameters), so a line becomes a building block of a plant. A named scenario is a set of overrides on a base model; scenarios are compared without copying model files, and `compare` reports only the declared differences.
- **Result charts.** Generated from traces or result documents, never drawn by hand: a state Gantt chart per resource, WIP and stock over time, lead-time distributions, Pareto fronts. *Added (owner, 2026-12-27):* a curve over the settings of a `sweep`, the model against the plant for `compare`, and the spread of a `run` over its seeds; these three are generated from the commands' result documents and show their accuracy. Output as SVG and as chart specifications (default: Vega-Lite) so agents and other tools can render them.

## 5. Agent interface: the CLI

Agents use the same `simcode` CLI that people use; there is no separate agent server (ADR-0019). The CLI is a thin layer over the public Rust API and describes itself: an agent that knows only the binary's name can find every command, its inputs and outputs, and its errors.

- `simcode describe` prints one JSON document listing every command with its purpose, arguments and flags (types, defaults, allowed values), the JSON Schemas of its inputs and result, its exit codes, whether it writes anything, whether it needs a budget or a person, and one example. *Amended by ADR-0052 §1:* from v0.3, `describe` alone prints an index, `describe <command>` one command, and `describe all` the whole document, with result schemas by name. It is generated from the CLI's own types, committed (the index under `schemas/`, the rest beside the CLI's tests) and checked for freshness in CI. `--help` stays, for people.
- Every command takes `--format json`: stdout then carries exactly one schema-published result document, never free text; the human-readable rendering comes from the same typed value. From v0.3, `--format json-summary` prints a fixed part of the document of `run`, `compare` and `what-if`, whose size does not grow with the seeds (ADR-0052 §1).

| Command | Input | Output | Notes |
| --- | --- | --- | --- |
| `describe` | none, a command, or `all` (from v0.3; amended by ADR-0052 §1) | the CLI's self-description | the starting point for an agent |
| `schema` | component type, a top-level key of a model file such as `orders` (ADR-0045 §4), or `all`; also `model`, `result`, `validation`, `error` and `describe` (ADR-0024 §10), `trace-page`, `diagram`, `store-listing` and `removal` (ADR-0033 §8), `checks`, `observations` and `comparison` (ADR-0036 §11), `what-if` (ADR-0038 §12), `sweep` (ADR-0070 §4), `explain` (ADR-0071 §4), and `result-summary`, `comparison-summary` and `what-if-summary` (ADR-0052 §1), and `view-focus` (ADR-0064) | JSON Schema | lets an agent discover parameters and documents without reading docs (amended 2026-12-08 to record the names those ADRs added) |
| `validate` | model document, overrides (`--set <path>=<value>`) | list of errors with path, message, fix hint, and of warnings for what a valid model may not mean; with overrides, the new version of the model | always run before `run` (amended by ADR-0038 §7, ADR-0052 §4) |
| `render` | model document, overrides (`--set <path>=<value>`) | Mermaid or SVG of the flow | agents show the model to people; Mermaid first, SVG later (amended by ADR-0033 §5; overrides by ADR-0038 §7) |
| `run` | model, seed(s), horizon, observables, overrides (`--set <path>=<value>`) | run id, metrics each with its accuracy (ADR-0024 §4), event trace reference | multiple seeds run in parallel; an override runs a new version of the model, with its own hash (amended by ADR-0038 §7) |
| `trace query` | run id, filter, limit, cursor | one page of records and the next cursor | never the whole trace at once; the filter names record fields, the cursor is opaque (amended by ADR-0033 §2, §3) |
| `store list`, `store show`, `store remove` | none, or a run or experiment id; for `store remove` also a selection | the runs and experiments in the run store; one stored result; what was removed, or would be | removing is an explicit write; nothing is evicted on its own (amended by ADR-0033 §6) |
| `check-data` | model, a CSV of observations, a checks file | what is wrong in the data, each fault with its row, and how much of them the checks can use | before a comparison or a calibration; runs nothing; exit 5 when too little can be used (added by ADR-0075) |
| `stop-costs` | model, a CSV of observations with each day's count and stops, a checks file, the day, budget | per stop of the day the parts it cost, with its interval; the parts missing beside the stops, against the usual gap; or why nothing can be said | runs the model with the recorded stops and without each of them, and stores nothing; exit 5 when the ordinary days do not show the model right (v0.6; added by ADR-0077) |
| `compare` | run or experiment id, a CSV of observations, a checks file (the mapping from the data's names to the model, and a threshold per metric) | per value: the simulated value with its interval, the measured value, the gap with its interval, the threshold and the verdict; every unused observation with its reason | the accuracy report; exit 5 when a value differs or cannot be judged (amended by ADR-0036 §3, §7 to §11), and from v0.3 when there is too little data to judge it (the two rules of ADR-0052 §2); a run against another run is `what-if` (amended by ADR-0038 §1) |
| `what-if` | two run or experiment ids, or one with a target; the values to judge, targets | the changes between the two models; per value: each side with its interval, the difference with its 95 % interval, and a verdict (higher, lower, no significant difference), corrected for the values judged at once; per target, the share of replications that reach it, with its interval | paired by seed (common random numbers); one comparison at a time; writes nothing (amended by ADR-0038) |
| `sweep` | model, one value at 2 to 20 settings (`--vary <path>=<values>`), and what `run` takes | per setting its values, each with its accuracy; the difference of every two settings with its verdict, corrected for all of them at once; per value the best setting by these verdicts, those not significantly different from it and those not judged against it; a setting whose run fails, with the reason | each setting is the stored run or experiment that `run --set` makes (v0.5; added by ADR-0070) |
| `calibrate` | model, a CSV of observations, a checks file that also names the values to fit with their bounds (`fit`), budget | fitted model, accuracy report with each value before and after, certificate | see section 6; exit 5 when the verdict is `rejected` or `cannot_tell_yet` (v0.6; amended by ADR-0073) |
| `optimize` | model, decision variables, objective, constraints, budget | Pareto set or best design, run ids for evidence | see section 6 |
| `experiment` | model, factor grid, budget | results table | design of experiments for what-if questions |
| `explain` | run or experiment id, the value that is to get better, budget | the changes it tried, ranked by what each gains, with its interval, and the evidence for each from the run; what was not tried and why | what to change first: it reads the run for candidates and tries a small improvement of each, as the stored run that `run --set` makes; it says when the first ones cannot be told apart (v0.5; amended by ADR-0050 and ADR-0071) |
| `view focus` | component id, simulation time | acknowledgement that the viewer moved, or that the next page opens there (amended by ADR-0064) | points a person to what the agent found; see section 14 |
| `share --preview` | calibrated model | the exact sharing payload | sending needs a person at an interactive terminal; see section 12 |

*Added (owner, 2027-01-01):* two more questions get a command each, with a result document like the others, and then a view in the viewer. Their names, arguments and keys are settled in their design.

- **What did each stop of a day cost, and what does no stop explain?** (v0.6) Input: a model, the list of a day's stops and the day's count, measured data of other, ordinary days with their stops, and a budget. Output: what the day makes with these stops, with its interval; per stop, the parts it cost, that is, how many more the day makes without it, with its interval (these need not add up to what all stops cost together); and whether the count is lower than the stops explain, and by how much. It needs a model whose cycle times fit the plant: otherwise it takes its own error for missing parts. So it first checks the model against the ordinary days, and gives neither costs nor missing parts until that check shows that they match within its thresholds; it says which value differs or cannot be judged yet. *Amended by ADR-0077:* the command is `stop-costs`; the ordinary days are played with their own stops, and missing is what goes beyond their usual gap. An accuracy report alone is not enough, as it does not say how far one such day strays. Where another stop may have waited for the same people, a second cost says what it would be then.
- **What would overturn this change?** (v0.7) Input: a model, a change and the gain it must bring, and a budget. Output: the gain of the change; simpler changes that bring as much; per number of the model, how far it may be off before the change no longer brings that gain, and the same for all of them together; what was not tried; and whether the model was compared with the plant. It can only attack what the model contains, and its result says so.

**Contracts**

- Idempotent reads, explicit writes: only `calibrate` and `optimize` produce new model versions, and they write them as new files rather than overwriting the input. *Amended by ADR-0038 §7:* `run` with `--horizon` or `--set` also runs a new version of its model, with its own hash, which the run store keeps beside the run and `validate --set` returns; no command overwrites an input. From v0.5 `explain` and `sweep` run new versions the same way (amended by ADR-0050).
- Every output that contains a number states its accuracy: a confidence interval with its replications and seed list, or that it has no error bound and why (ADR-0024 §4).
- Every error message is actionable: field path, what was found, what is allowed, one example of a valid value, which from v0.3 works where the error points, with a `fix` instead where no value there can help, and neither where nothing valid or safe exists (amended by ADR-0052 §3). A failed run or an I/O failure (exit codes 2 and 7) has no valid value to show: it states where, the simulation time and the last events instead (ADR-0024 §9). With `--format json`, errors go to stderr as JSON; exit codes are documented in `describe` and stable.
- Non-interactive: no prompts, except the confirmation that sharing needs. Budgets are mandatory on long-running commands (wall-clock seconds and maximum simulated runs) so an agent cannot start an unbounded loop; they report progress on stderr (with `--format json`; as text, only with `--details`: amended by ADR-0049 §5) and, when interrupted, stop with a partial result and a stop reason.
- Runs are kept in a local content-addressed run store; a run id is the hash of the engine's name and version, its record format, the domain package's name, version and message format, the model (whose hash covers the horizon) and the seed, and later commands take the id (ADR-0024 §6). Listing, showing and removing runs are commands; a run can be kept without its trace, and `run --no-reuse` gives the trace back, checked against the stream hash in its result (amended by ADR-0033 §6, §7).

## 6. Calibration and self-optimization

The system closes two loops on its own: one that fits a model to reality, one that searches a model for better designs. Both are bounded, logged and reversible.

**Calibration loop (fit model to observed data)**

1. Load observed data as a typed time series: throughput per interval, machine states, buffer levels, with timestamps and units.
2. Replay the same horizon in simulation with N seeds; compute each metric with a confidence interval.
3. Score the gap per metric, in standard errors of both sides, the same measure for every metric (amended by ADR-0073 §2).
4. Adjust the declared free parameters within declared bounds, by Gauss-Newton steps whose slopes come from runs with the same seeds (amended by ADR-0073 §2).
5. Stop when a further step would change nothing that chance does not hide, or when the budget is exhausted; not already when every metric is within its threshold (amended by ADR-0073 §2).
6. Emit a calibration report: starting and fitted parameters, per-metric error before and after, number of runs, seeds, and a verdict (`calibrated`, `partially_calibrated`, `rejected`, `cannot_tell_yet`). A rejected model is returned with the metric that failed, never silently accepted. Parameters that the data cannot tell apart are named, and no model is written; one that is only imprecise is written with its interval (amended by ADR-0073 §3, §4).

**Optimization loop (find better designs)**

- Decision variables are declared in the model (`decide: buf1.capacity in [5, 50]`); nothing outside that set is changed.
- Objectives and constraints are typed expressions over observables (`maximize throughput(sink) subject to wip(buf1) <= 30 parts`).
- Multi-objective by default; the output is a Pareto set with the runs that back each point.
- Every candidate is evaluated with common random numbers across designs, so differences are not noise.

**Guard rails**

- A model gains a calibration certificate (data hash, engine version, accuracy, date) that is checked on each run; a stale certificate is reported, a missing one with `--details`. It is stale when the system hash or a version is another (ADR-0073 §6).
- Overfitting check: the last periods of the observed data are held out of the fit, and the fitted model is compared with them. Where it differs, the verdict is `rejected`; where a value is not yet shown to be within its threshold, `partially_calibrated` (amended by ADR-0073 §4).
- Parameter drift is tracked across calibrations; a drift beyond a declared bound raises a warning that the physical system may have changed.
- The calibration report justifies each fitted parameter with the metric that says most about it (amended by ADR-0073 §5).

**Output analysis**

Most wrong simulation results come from bad statistics, not bad models. The engine therefore makes the statistical method part of the model: the experiment's type is required, and a result states what it can say about its error, so a run with one seed states that it has no interval (ADR-0024 §4).

- Every experiment declares its type: **terminating** (a natural end, such as one shift or one order list) or **steady-state** (long-run behaviour). The loader rejects a steady-state experiment without a warm-up rule.
- **Warm-up** is a fixed period or detected automatically (default: MSER-5); the detected length is reported, and statistics exclude it.
- **Replications** are chosen to reach a declared relative precision for each target KPI with a sequential procedure, within the budget. The report states the achieved confidence interval half-width and whether the precision was reached.
- Confidence intervals come from independent replications; batch means are allowed for single long steady-state runs only after an autocorrelation check passes.
- Design comparisons use paired differences with common random numbers and correct for multiple comparisons (default: Bonferroni). When the interval of a difference contains zero, the result says "no significant difference" instead of ranking noise. *Amended by ADR-0038 §5, §9:* each difference states its 95 % interval; the verdict uses the interval corrected for the values judged at once, the same when one value is asked. The share of replications in which a metric reaches a stated value states a Clopper–Pearson 95 % interval.
- The method is itself tested: on analytical reference cases, 95 % confidence intervals must contain the true value in 93 to 97 % of 1,000 seeded experiments, and warm-up detection must recover a known transient.

## 7. Verification and quality

Correctness is enforced in four layers, from the type checker to the physical world. CI fails if any layer regresses.

**Layer 1: types**

- Rust stable with a declared minimum supported version, tested in CI. `#![forbid(unsafe_code)]` in every crate; any exception needs an ADR, an isolated module and Miri in CI.
- `clippy` with `pedantic` lints and `-D warnings`. `unwrap`, `expect` and `panic!` are denied in library code; panics are reserved for violated internal invariants.
- Units are types (default: newtypes over `uom`), so `Duration + Rate` does not compile.
- Component states are enums handled with exhaustive `match` and no wildcard arms: adding a state forces every handler to be updated.
- Errors are typed enums (default: `thiserror`), never strings; each variant maps to a field-path error in the CLI's JSON output.
- The Rust model types are the single source of truth. JSON Schema is generated from them and committed; CI fails if it is stale.

**Layer 2: tests**

| Kind | Tool (default) | What it proves | Gate |
| --- | --- | --- | --- |
| Unit | `cargo test`, `cargo-nextest` | each component and each engine primitive in isolation | required |
| Property-based | `proptest` | invariants hold for generated models: conservation, bounds, ordering, determinism under replay | required |
| Analytical reference | `cargo test` with `rstest` | M/M/1, M/M/c, tandem queues and serial lines with closed-form throughput and WIP; simulation within the confidence interval of theory | required |
| Golden traces | `insta` snapshots | reference models reproduce stored event traces byte for byte for a given engine version | required |
| Schema contract | `cargo test` | every CLI command rejects malformed input with a path-level error and accepts every documented example | required |
| Mutation | `cargo-mutants` | the suite kills ≥ 80 % of mutants in `simcode-core` (initial target) | required for core, advisory elsewhere |
| Performance | `criterion` locally, instruction counts in CI (`iai-callgrind`) | no regression > 10 % on reference models; instruction counts avoid noisy CI runners | required |
| Fuzz | `cargo-fuzz` | random model files never crash the loader or engine; they are rejected at load or abort with an invariant report; random bytes never crash the trace reader | nightly |
| Unsafe code | Miri | only if an `unsafe` exception exists | required when applicable |

Line coverage ≥ 90 % overall and 100 % branch coverage in `simcode-core` (initial targets), measured with `cargo-llvm-cov`. Coverage is a floor, not the goal; the analytical and property tests are what give confidence.

**Layer 3: runtime self-checks**

- Every run executes the invariant set of every component plus global conservation at each event. Checks are on by default; a `--fast` flag disables them for calibration inner loops after one checked warm-up run (not built: the fit's budget suffices with the checks on, ADR-0073).
- Every run records its provenance: engine name and version, domain package name and version, model and system hashes, seed list (empty for a model that draws nothing), platform (ADR-0024 §5 and §6). A result without provenance is rejected by `compare`.
- Replay mode re-executes a run from its trace and asserts identical state at every event.

**Layer 4: validation against reality**

- Calibration reports with explicit thresholds (section 6) are the acceptance test for a model, and are stored next to it.
- A public benchmark set of anonymized production datasets with known outcomes; each release reports its calibration accuracy on them, and a drop fails the release. Until such a set exists, generated lines and the two public datasets named in section 11, row v0.6, take its place (owner, 2027-01-01).

**Tooling baseline**

- `rustfmt`, `clippy` pedantic, `cargo-deny` for licenses, duplicate crates and advisories; TypeScript in strict mode with Oxlint, type-aware rules included, for the viewer.
- `#![deny(missing_docs)]` in every crate and a doc test for every public item (`cargo test --doc`).
- CI on Linux and Windows (Windows on `main`, not on every pull request: ADR-0010, amendment of 2026-12-21; no macOS: owner, 2026-12-22, ADR-0010).

## 8. Data adapters and standards

Adapters convert outside data into one internal observation format, so calibration and comparison never depend on where data came from.

**Internal observation format.** A typed table with columns `timestamp`, `entity`, `signal`, `value`, `unit`, stored as Parquet once the Parquet adapter exists (section 11); until then it is read from CSV into memory (ADR-0017). Every adapter emits this and nothing else.

| Direction | Format or protocol | Version | Use |
| --- | --- | --- | --- |
| In | CSV | v0.2 | historical data exports, the default path |
| In | Parquet | later (section 11) | larger historical data exports |
| In | OPC UA (read-only client) | later (section 11) | machine states and counters from controllers |
| In | MQTT (subscriber) | later (section 11) | sensor and counter streams |
| In | AutomationML | v1.0 | import of line topology from engineering tools |
| In | Asset Administration Shell (AAS) | after v1.0 | machine master data and capabilities |
| Out | JSON Schema | v0.1 | the model format and every tool contract |
| Out | CSV | not in v0.2: JSON results and `trace query` pages leave no need (amended by ADR-0036 §12); later if one shows | results and traces |
| Out | Parquet | later (section 11) | results, traces, calibration reports |
| Out | Mermaid, SVG | v0.1 | rendered model diagrams |
| Out | FMI 3.0 (co-simulation) | after v1.0 | embedding the engine in other simulators |

**Rules**

- Adapters are read-only toward production systems. The package contains no code path that writes to a controller.
- Each adapter ships with a recorded fixture so its tests run without hardware.
- Timestamps are stored in UTC with the source time zone kept as metadata.
- Missing or implausible values (negative counters, gaps) are flagged in a data-quality report before calibration starts (`check-data`, ADR-0075); calibration refuses data below a declared quality score.

## 9. Non-functional requirements

| Area | Requirement |
| --- | --- |
| Performance | Targets (confirmed on the CI proxy runner in ADR-0040, which every release rehearsal checks; measured again on the reference machine when there is one): ≥ 1 million events per second per core on the reference line model (20 components, 8 h horizon; `benchmarks/models/line_20.yaml`, ADR-0031 §2) with invariant checks off, ≥ 200,000 with checks on. Replications run in parallel across cores (default: `rayon`); a single replication stays single-threaded for determinism. |
| Reproducibility | Identical trace for identical model hash, seed and engine version on every supported platform. The RNG is counter-based (default: Philox or PCG64), one stream per component, so adding a component does not shift the others. No floating-point operation whose result depends on platform or thread scheduling. |
| Model size | 1,000 components and 10 million events in a run within 2 GB of memory (confirmed on the CI proxy runner in ADR-0040: the run completes in a 2 GB memory limit, page cache included, without swap). Traces stream to disk, never fully in memory. |
| Observability | Structured logs and spans (default: `tracing` with an OpenTelemetry exporter) for runs and tool calls; a progress stream for long calibrations. |
| Security | No network access from the engine crates. Adapters are opt-in Cargo features. Models are data, never executed as code; components are compiled in, never loaded from model files. |
| Documentation | Every public item documented; a tutorial that builds, calibrates and optimizes one line end to end in Rust; the CLI reference generated from `simcode describe` and the schemas. |
| Licensing | Apache-2.0 for the open core (default; see section 13); CC-BY-4.0 for documentation and benchmark data. `cargo-deny` rejects incompatible dependency licenses in CI. |
| Compatibility | Semantic versioning for crates. The model format version is independent of the package version; the engine reads every format version back to 1.0 and migrates on request. *Amended by ADR-0047 §6:* the format version changes only on a breaking change (a key removed or renamed, a meaning changed, a model that loads refused or read differently); an additive change (a new optional key, a component type, a value in a closed list) keeps it, and an older engine refuses a key it does not know, with its path, never ignoring it. |
| Accessibility for agents | Every error, report and result is machine-readable first and human-readable second. An agent must be able to complete the end-to-end tutorial from the CLI alone, starting from `simcode describe`, with no access to the docs. |
| Viewer smoothness | Frame time p95 ≤ 16.7 ms and p99 ≤ 25 ms on the reference load, no main-thread task over 50 ms, scrubbing within 200 ms, on a laptop that is plugged in (initial targets; details in section 14). |

## 10. Repository and delivery

One Cargo workspace, published to crates.io on every tagged release.

```text
simcode/
  Cargo.toml             workspace, shared lints and dependency versions
  crates/
    simcode-units/       unit newtypes and parsing ("42s", "6h", "20 parts")
    simcode-core/        event loop, RNG streams, trace, invariants; no I/O
    simcode-model/       model types, expression language, loader, schema generation, migrations
    simcode-components/  Machine, Assembly, Split, BatchProcess, Inspection, Buffer, Conveyor, Store, Operator, ShiftCalendar, Source, Sink
    simcode-stats/       KPIs, warm-up detection, replication control, confidence intervals
    simcode-calibrate/   the search: from gaps to the next parameter values and how sure they are, in pure numbers (amended by ADR-0073 §7)
    simcode-adapters/    csv, parquet, opcua, mqtt, automationml (each a Cargo feature)
    simcode-share/       opt-in sharing client: preview, send, withdraw, receipts
    simcode-wasm/        WebAssembly build of the engine for the browser (not in v0.4: ADR-0061)
    simcode-run/         run a model into the run store, result document, typed errors: what every client shares (ADR-0024 §1)
    simcode-cli/         `simcode describe | schema | validate | run | trace | store | check-data | stop-costs | compare | what-if | sweep | calibrate | optimize | experiment | explain | render | view | share` (the run store was listed here before ADR-0024 §1; `store` amended by ADR-0033 §6; `what-if` amended by ADR-0038 §1, written here 2026-12-08)
  viewer/                TypeScript web app, component symbols, visual regression tests
  plugins/               the Claude Code plugin: two skills, instructions only
  benchmarks/            reference models, analytical cases, anonymized datasets
  docs/                  tutorial and guides; rustdoc generated
  schemas/               committed JSON Schemas, one per format version
```

**Tooling**

- Shared `Cargo.lock`; workspace-level lint configuration so every crate runs the same `clippy` rules.
- Conventional Commits; changelog generated from them (default: `git-cliff`). A commit that touches `simcode-core` must reference a test.
- CI pipeline order: rustfmt → clippy → cargo-deny → unit and property tests → analytical and golden tests → schema freshness → coverage gate → WebAssembly build (not in v0.4: ADR-0061) → viewer type check and tests → mutation (core only) → engine benchmarks and the viewer's work per picture (amended by ADR-0062) → docs build. Every step is a required check on `main`.
- Releases are cut by tag: crates to crates.io, docs deployed (default: mdBook plus rustdoc), benchmark report attached to the GitHub release. For v0.1 (ADR-0031, question 1, as amended by ADR-0032): the tag runs the rehearsal and drafts the GitHub release with the changelog and the benchmark report; the owner starts the publishing workflow on the tag and approves it, which publishes the crates from GitHub (the first version with a token kept as a secret of the `crates-io` environment, later versions by trusted publishing), and then publishes the draft; the docs deploy from `main` and docs.rs. *Amended by ADR-0048:* from v0.2 the draft release also holds the prebuilt `taktsim` program for each tier-1 target, as `taktsim-<version>-<target>.tar.gz` (`.zip` for Windows), and their `SHA256SUMS`; the rehearsal proves on each target's runner that the program in the archive gives the golden traces' hashes; the programs are not signed yet (owner, 2026-12-08). *Amended by ADR-0059:* the publishing workflow also makes the draft public and publishes a container image of its Linux programs, for x86-64 and ARM64, to GitHub's registry, after the crates and under the same approval.
- Nightly jobs: fuzzing, `cargo deny` (in place of `cargo audit`; owner, 2026-12-21), and from v0.6 the full calibration benchmark set.

**Open-source hygiene**

- `README` with a 30-second example, `CONTRIBUTING` with the CI contract above, `CODE_OF_CONDUCT`, `SECURITY` with a disclosure address, an architecture decision record (ADR) folder from day one.
- Issue templates for bug, component proposal and adapter proposal; a component proposal must include its invariants.
- A `good first issue` label is applied only to issues with a failing test already written.

## 11. Release tiers and acceptance criteria

Each tier is shippable on its own and is accepted only when every criterion in its row is demonstrated by an automated test or a benchmark report. The implementing agent derives the roadmap from this table.

| Tier | Scope | Acceptance criteria |
| --- | --- | --- |
| v0.1 Engine | units, core, model format, Source / Machine / Buffer / Sink, CLI `validate` and `run`, flow graph with conditions and resource pools, dispatching rules, terminating and steady-state experiments with warm-up and replication control, throughput, state shares, WIP and lead time (Python bindings and the CSV adapter moved out by the owner, 2026-12-05: the CSV adapter to v0.2, the bindings to the table below) | analytical reference suite passes (M/M/1, M/M/c, 3-station serial line); 95 % confidence intervals contain the true value in 93 to 97 % of 1,000 seeded experiments (for steady-state experiments: throughput and utilization on short runs, every KPI on long runs; short runs state their WIP and lead-time coverage, ADR-0027, owner, 2026-12-05); warm-up detection recovers a known transient; deterministic replay test passes on all three platforms; schema committed and fresh; 100 % branch coverage in core; clippy pedantic clean, no `unsafe`; README example runs in under 1 s from the CLI and from Rust |
| v0.2 Agent | an agent models a real line, checks the model against measured data and answers a what-if about it (slimmed by the owner, 2026-12-05; what left is in the table below): CLI agent contract (section 5) with `describe`, `schema`, `validate`, `render`, `run`, `trace query`, `compare` and the run store, with listing and removing runs; CSV input for `compare`, and CSV export of results and traces if `trace query` and the JSON result leave a need (moved from v0.1); the comparison of two runs, with paired differences and common random numbers (moved from Optimize, v0.7 since ADR-0050), and the share of replications in which a metric reaches a stated value (owner, 2026-12-06); the calendar date and time a run starts at, and ShiftCalendar, with a minimal planned stop at varying times (owner, 2026-12-07; amended by ADR-0041); Inspection with scrap and rework; OEE, setup share, and scrap and rework rates per inspection; a Source that releases its variants in a stated repeating order (owner, 2026-12-06) | an agent completes the tutorial from the CLI alone, starting from `describe`, in an automated test, and the tutorial ends with a model that `compare` passes against a CSV of measured data and with a what-if answered by a difference and its accuracy; every command rejects every malformed example with a path-level JSON error; `describe` is committed and fresh; the CSV adapter passes its fixture tests; over 1,000 seeded cases, `compare` fails a model against data generated from that same model no more often than its stated error rate, and it fails a model with one deliberately wrong parameter and names the metric; `compare` reports every observation it did not use, with the reason; on the analytical cases, the 95 % interval of the difference between two designs contains the true difference in 93 to 97 % of 1,000 seeded experiments, for the KPIs and run lengths for which the v0.1 criterion holds (ADR-0027); the share of replications in which a metric reaches a stated value states its accuracy, and on a case whose true share is known its 95 % interval contains the true share in at least 93 % of 1,000 seeded experiments; a Source with a stated order of variants releases them in exactly that order, repeating; a resource is unavailable exactly when its calendar says so; units inspected = units passed + units scrapped + units sent to rework, and conservation holds on a reference model with scrap and rework; every KPI matches hand-computed reference cases; the engine's performance and model-size targets (section 9) met or revised in an ADR with measurements |
| v0.3 Lines | the kinds of line a model can describe (owner, 2026-12-20; ADR-0050): a rework loop through a station that only reworked units visit (a repair place beside the line), and inspection time and rates per variant; Assembly, joining parts from a parts list, with as much of products, materials and parts lists as it needs; Split, one unit into many, so that Assembly and Split together group pieces into a load and back; stations that act together: a paced line (one takt, its units advance together, a breakdown or a planned stop at one station stops the group) and a changeover that a group of stations makes together; order lists with due dates, and lateness and on-time delivery as results; before them, the agent interface: short output on request, a verdict for too little data, errors whose example works (owner, 2026-12-21; ADR-0052) | on a reference model with a repair station that only reworked units visit, units inspected = units passed + units scrapped + units sent to rework and conservation holds, and over generated models that load, no rework loop comes to a standstill; an Inspection with times and rates per variant applies to each unit exactly those of its variant; an Assembly starts exactly when every input of its parts list is present in the required quantity, consumes exactly those quantities and emits one product unit per cycle; a Split's outputs per consumed input match the declared or sampled yield; per-material conservation holds on a reference model with a three-level parts list, scrap and rework, and on one that groups pieces into loads and back; on a paced line every unit of the group advances at the same instant, a unit leaves its station exactly when the line advances, and the line does not advance while one of its stations is `down` (a breakdown) or `stopped` (a planned stop that counts as a loss, ADR-0041), nor while its exit is blocked or its stations are off on a calendar; a group of stations that changes over together makes one changeover per change of variant, and none of its stations works a unit of the new variant before that changeover has ended; exactly the units of an order list are released, none before its order's release date, and every unit released for it belongs to an order; completion time, lateness and status per order, the share of orders completed by their due date, and mean and maximum lateness match hand-computed reference cases; every KPI matches hand-computed reference cases, among them a paced line with one station down a stated share of the time and a line that changes over together; every new key rejects its malformed examples with a path-level error; a summary is exactly the stated part of the full document, and its size does not depend on the number of seeds; `describe`, each `describe <command>` and each summary of the tutorial's results stay under 30,000 characters; JSON and text give every value of a comparison the same verdict, and over cut and complete files, of a busy and a slow line, a correct model is refused no more often than measured in PR #193 and a wrong one is still found; every example, fix and advice on more data is accepted when followed (the last four: ADR-0052) |
| v0.4 Viewer | a person sees the line they model (placed by the owner, 2026-12-22; its content amended in PR #233; ADR-0050): a recording of the run, made by the local program and played in the browser (in place of an engine in the browser; owner, 2026-12-23; ADR-0061); viewer with line and station levels, state glow and live reload; playback with scrubbing (moved from v0.7, 2026-12-22); `view focus`; light and dark theme, German and English; for order lists, a release rule by priority and the share of orders on time and in full; shapes of one's own for stations and units, from a file beside the model, as a trial (owner, 2026-12-23; ADR-0066); the comparison views and parameter editing come with v0.7 | the viewer renders every reference model with a symbol for every component type and passes visual regression tests; a changed model file appears within 1 s and keeps the camera and the moment shown (the moment within that second on every reference model of up to 8 h; in a very large line or a longer run it returns as soon as the block of the recording that holds it has arrived, and the page says that it waits: owner, 2026-12-23, ADR-0061), and a file that does not load shows its error and leaves the last drawing in place; the viewer shows the same state as the engine at any replayed event, shown at every event of every reference model, and `view focus` brings it to the named component at the stated time; the smoothness targets (section 14) met or revised in an ADR with measurements on the laptop ADR-0010 names, its differences from the reference machine stated (amended by ADR-0010, 2026-12-22); the viewer works with outside network access blocked, asks no other address than its own local server, and that server answers this machine only; every state can be told apart without colour, in both themes, and every text of the viewer exists in both languages, while an error about a model file stays in English under a heading in the viewer's language (owner, 2026-12-23); with a release rule by priority, of the orders whose release date has come the one with the highest priority starts first, on a hand-computed case, and a due order delivered short does not count as on time and in full; a line with a file of shapes draws the stations and units named in it, what is not named keeps its symbol, a file that does not load leaves the last drawing in place and says where the mistake is, every state can be told apart without colour on every shape, and the file changes no result, no run id and no trace |
| v0.5 People and stops | what decides the output of a real shift besides the machines (owner, 2026-12-24 and 2026-12-25; ADR-0050): several kinds of stop on one station (a list of failures, each with its own times, told apart in results), each counted in calendar time, in running time or in cycles, so that a tool change, a consumable refilled at the machine or a clean comes after a stated number of cycles; the number and the length of stops per kind, as results and as checks in `compare`; the Operator component, groups of people with their tasks, shifts and one walking time, of which several may do the same task (section 4); shared resources in limited number (pallets, fixtures, kiln cars and racks, jigs, a shared cleaning unit): a counted resource that a station must hold while it works, possibly across several steps, and that returns; one command that runs a model with one value at several settings; `explain`, which tries changes and ranks them by what they gain; and in the viewer, each of these (section 14) | each kind of stop on a station follows its own times from its own random stream, the time down is reported per kind, and the kinds add up to the station's time down, on a hand-computed reference case; the number and the length of stops match the same case, and `compare` checks them against a list of stops; a model that states only MTBF and MTTR gives the results it gave in v0.4; the clock of a stop counted in running time stands still while the station does not work; a tool change, a refill or a clean begins exactly after the declared number of cycles; a task declared to need people starts exactly when it holds as many as it needs and their walk is over, a person does one task at a time, a group starts a task only in its shifts, and on a reference case of two machines that share one operator the waiting matches the hand-computed value; a station that needs a shared resource works only while it holds one, at every event units held + units free + units on their way back = the declared number, and on a reference case with fewer pallets than places the output matches the hand-computed value; a line that stands still for good because of shared resources names who holds them and who waits; a value at several settings gives for each the result of a run with that value, and the comparison between settings is corrected for their number; `explain` names the change that brings most on every reference model, checked by trying every candidate, among them one where it is a person and one where it is a shared resource; the viewer names the kind of stop, shows people and shared resources with who waits for them, and marks what `explain` names, in both languages and themes and without relying on colour; every KPI matches hand-computed reference cases; every new key rejects its malformed examples with a path-level error |
| v0.6 Calibrate | first, what came out of a run, in the viewer (section 14; before the fitting: owner, 2027-01-01; its place in this version: ADR-0050): the warnings about the model, the times per variant, the date and time of a moment, the orders, and the results per station, kind of stop and shift; then observation format, metrics, `calibrate`, calibration certificate, data-quality report; the viewer's detail level (section 14), which shows a fit against the data (PR #233, 2026-12-22); and, because a fit against dated plant data needs them (owner, 2026-12-20; ADR-0050): a start from a stated fill, and dated calendar exceptions for part of a day, for people too; the time of an order as a check in `compare` (owner, 2026-12-25); people who are missing by chance, such as those who call in sick: a share stated on a group, drawn for each shift (owner, 2026-12-27); as its last step, what each stop of a day cost and how many parts are missing that no stop explains, as a command and in the viewer (section 5; owner, 2027-01-01) (the kinds of stop moved to v0.5, and sharing and the parameter library to the table below: owner, 2026-12-24) | the page of `view` shows every warning about the model that `validate` gives, with the same message and path, and in a file that is followed the same line, until an edit removes its cause; the panel of a station names the time and the rates of every variant that the model states them for; in a model with `experiment.start` the page shows at the start of every shift the local date and time that the calendar states, across a change to summer time and in a browser of any time zone; every order of the model is on the page with its due date as the model states it and its state as ADR-0056 §5 reads it from the result document of the same run; the lateness of every order due by the end, the number of orders in each state, and the shares on time, and on time and in full, are those of that document; a click on a complete order leads to the moment of its completion, when its last unit leaves the line or is scrapped; on every reference model the OEE with its three factors, the share, number and average length of each kind of stop, the average lead time and the rows per shift are on the page as in the result document, and a value the document does not have is shown as missing, never as 0; all of these also for a stored run and on a saved page, in both languages (a warning's text stays in English) and themes and without relying on colour; on generated lines whose true times are known, `calibrate` finds each time again within a tolerance and reaches `calibrated` within the published budget, on at least 80 % of the lines (initial target; the lines, the tolerance and the budget are fixed before the test); on two public datasets, the brick plant and the packaging machine of the reality checks, it is fitted on some weeks and judged on later ones that the fit did not see, and the verdict of every value there is the one `compare` gives for the fitted model with the same data, also where it is not a match (both in place of a public benchmark set, which does not exist yet: owner, 2027-01-01); held-out overfitting check implemented; on a fitted model and on a rejected one, the page of `view` shows at each station the simulated and the measured value, the error and the verdict of the accuracy report; the full test suite passes with network access blocked; certificate validated on every `run`; a run started from a stated fill holds exactly the stated units at the stated places at time zero, and conservation counts them from the first event; a resource is unavailable exactly when its calendar with its dated exceptions says so, and OEE's planned time follows them; over many shifts the share of people missing from a group agrees with the stated one within its confidence interval, and never more are at work than are there; `compare` judges the times of orders against a plant's list, on a hand-computed reference case; what each stop of a day cost matches a hand-computed reference case; over a number of generated days fixed before the test, whose lists of stops are complete, the share of the judged days reported with missing parts is no higher than the stated error rate within its confidence interval, also with a model whose cycle times were off before the fit; when the station that limits the line is slowed by a stated amount on the judged day only, missing parts are reported on at least a share of such days fixed before the test, and the interval of their number contains the parts really lost as often as it states; when the check against ordinary days finds a difference, or has too little data to show a match, neither costs nor missing parts are given, and the result says why; the viewer shows the same values and verdicts as the command |
| v0.7 Optimize | first, special rules without Rust (owner, 2026-12-25; ADR-0050): conditions in the model that read the line (section 4), and with them, from v0.8, a process time that follows a buffer's fill or the calendar (plant control) and a cap on the units in an area (CONWIP); Conveyor (from v0.5: owner, 2026-12-25); then `optimize`, and right after it what would overturn a change: a simpler one that brings as much, and how far each number may be off, as a command and in the viewer (section 5; owner, 2027-01-01); `experiment` over many designs at once with its correction for multiple comparisons, in the viewer its three places, Answer, Line and Numbers, and all of it by touch on a phone (owner, 2027-01-02; section 14), then comparison views, first two versions of a line side by side, as `what-if` compares them (owner, 2026-12-27), then scenarios and calibrations, parameter editing with write-back (viewer playback with scrubbing moved to v0.4, 2026-12-22; the comparison of two runs with common random numbers moved to v0.2 by the owner, 2026-12-05; `explain`, the Operator and shared resources moved to v0.5 by the owner, 2026-12-24) | a station with a special rule starts, chooses, routes, changes speed and stops exactly when its condition says so, on a hand-computed reference case for each of the five questions; every malformed condition is rejected with its path; a run that a rule brings to a standstill names the rule and the station; WIP never exceeds a CONWIP cap; a process time that follows a buffer's fill changes exactly when the fill crosses a declared level, one that follows the calendar changes exactly at the declared times, and state shares and OEE's performance factor match a hand-computed reference case; units keep their order on a Conveyor and take length / speed when its exit is free, and on a hand-computed reference case with a blocked exit they arrive when they should; optimizer recovers the known optimum on three synthetic benchmarks; Pareto output verified against brute force on a small grid; on a reference case with hand-computed limits, the search for what overturns a change finds, for each number and for all of them together, the value at which the gain falls below the stated one, within the precision it states and on both sides where there are two, says so where no value in the range it tried does, finds the simpler change known to bring as much, and names what it did not try; the viewer shows the same values and verdicts as that command; the view of two versions shows the same values, differences and verdicts as `what-if` for the same two runs or experiments; the Answer shows the values and verdicts of the commands it draws on, and never without their accuracy and whether the model was compared with the plant; everything the viewer does with a keyboard or a mouse also works by touch on an upright screen 360 pixels wide, with no button smaller than 44 pixels and with a way to what is smaller in the drawing, such as a station in a long line, by zooming or from a list, shown by a test; parameter edits round-trip to the model file without other changes |
| v0.8 Plant | transport resources (AGV, forklift, crane), planned maintenance by calendar, Store with replenishment and release control (push, Kanban) (owner, 2026-12-24; plant control and CONWIP moved to v0.7: owner, 2026-12-25; ADR-0050), energy and cost per resource state, hierarchical models and named scenarios, result charts, among them those of `sweep`, `compare` and a `run` over many seeds (section 4; owner, 2026-12-27), semantic zoom from plant to station through the model hierarchy, GOVERNANCE document | energy and cost totals reconcile with per-state sums on reference models; a line reused as a component in a plant model gives the same KPIs as when run alone, within confidence intervals; scenarios differ from their base only in declared overrides; charts are generated from traces and result documents in CI, and a chart of a result document shows the document's values; zooming from plant to station keeps playback in sync and meets the frame-rate target; a Store's stock is never negative; every KPI of a model with a Store or release control matches hand-computed reference cases |
| v1.0 Stable | format version 1.0 frozen, migrations, AutomationML import, docs complete, mutation gate on core | all previous gates plus: mutation score ≥ 80 % in core; no `unwrap` or `expect` in library code; every public item documented; two external contributors have merged a component through the proposal template |

*Amended by ADR-0050 (owner, 2026-12-20):* v0.3 Lines is new, directly after v0.2. Calibrate, Optimize and Plant were v0.3, v0.4 and v0.5; they keep their scope and criteria and gain the additions marked in their rows. Nothing was added to v0.2. *Amended again (owner, 2026-12-22):* v0.4 Viewer is new, directly after v0.3, with the scope and criteria the viewer had in the table below, playback with scrubbing from Optimize, and the additions in its row (PR #233). Calibrate gains the viewer's detail level. *Amended again (owner, 2026-12-24, PR #312):* v0.5 People and stops is new, directly after v0.4, because a model without the people a line waits for can match today's output and still predict a change wrongly. Calibrate, Optimize and Plant are therefore v0.6, v0.7 and v0.8. What moved between them is marked in their rows. *Amended again (owner, 2026-12-25):* Optimize begins with special rules without Rust, which take plant control and CONWIP over from Plant. The Conveyor moves from People and stops to Optimize, and People and stops gains the number and the length of stops, groups of people who cover for each other, a walking time, one value at several settings, an `explain` that tries changes, and its part of the viewer. *Amended again (owner, 2027-01-01):* Calibrate ends with what each stop of a day cost, and Optimize gains, right after `optimize`, what would overturn a change. *Amended again (2027-01-01):* the results of a run in the viewer come before the fitting (owner). They are the first part of Calibrate, and the versions keep their numbers (ADR-0050).

**Moved out of v0.2** (owner, 2026-12-05). None of these is needed to check a model against measured data. All stay in scope for v1 (section 1). The owner places each in a tier, with its criteria; the last column says when. *Amended by ADR-0050 (owner, 2026-12-20):* Assembly, Split, order lists and on-time delivery, with as much of products, materials and parts lists as Assembly needs, moved from "Line vocabulary" to v0.3; the row keeps what stays unplaced. The viewer moved from this table to v0.4 (owner, 2026-12-22). Data sharing joined it from Calibrate (owner, 2026-12-24). What a believable model of seven kinds of line needs and no version plans is listed in the roadmap ("Known gaps, in no plan").

| Group | Scope | Acceptance criteria | Placed |
| --- | --- | --- | --- |
| Line vocabulary | BatchProcess, material units (`kg`, `l`, `m`), lineage and with it scrap and rework rates per material, and what of materials and parts lists Assembly does not need (amended by ADR-0050; Store and release control moved to v0.8: owner, 2026-12-24; Conveyor and CONWIP to v0.7: owner, 2026-12-25) | lineage holds on a reference model with a three-level BOM, scrap and rework (per-material conservation moved to v0.3 with Assembly); every KPI matches hand-computed reference cases | when a line being modelled needs a part of it; the parts can come one at a time |
| Data sources beyond CSV | Parquet, OPC UA and MQTT adapters | adapters pass fixture tests | when the data of a line being modelled needs one |
| Data sharing (section 12) | sharing client with preview and withdrawal, the library service, parameter library priors (moved from Calibrate by the owner, 2026-12-24) | the previewed sharing payload equals the sent payload byte for byte; library priors measurably reduce calibration runs on the benchmark set | when taktsim has users outside the project who want to share |
| Python bindings | `validate` and `run` (moved from v0.1), checked with `ruff` and built as abi3 wheels with PyO3 and maturin (default); Python users can prototype components through them, but a component ships only as Rust code; the unfinished package was removed (owner, 2026-12-23) | the same results as the Rust API in a schema-contract suite; stubs generated, committed and fresh; `pyright` strict passes; prebuilt wheels for every tier-1 target | when early users ask for them |

After v1.0: FMI co-simulation, AAS import (3D views built from manufacturers' machine models are dropped: owner, 2026-12-23; ADR-0066). A hosted run service is out of scope unless separately funded.

## 12. Data sharing and the parameter library

*Amended by ADR-0050 (owner, 2026-12-24):* nothing in this section is placed in a version (section 11).

The project collects data only through explicit, informed and revocable opt-in. Everything works fully offline; nothing leaves a user's machine without a deliberate action by a person.

**What can be shared**

- Calibrated parameters with their uncertainty: distributions of cycle times, MTBF, MTTR, setup times, scrap rates and yields.
- Context tags: component type, machine category from a published taxonomy, industry code (NACE), and the accuracy from the calibration certificate.
- Never: raw observations, timestamps, model topology, order data, company or site names, or anything about individual operators. The sharing schema has no fields for these, so they cannot be sent by mistake.

**How sharing works**

1. Sharing is off by default and is switched on per model.
2. `simcode share --preview` shows the exact payload, field by field, before anything leaves the machine. The payload is a typed, schema-published document.
3. A person confirms; the payload is sent and a receipt (id, hash, date) is stored next to the model.
4. Any contribution can be withdrawn with its receipt; withdrawn data is excluded from all later library releases.

Agents can run `simcode share --preview`, but sending requires a person: `simcode share --send` works only on an interactive terminal and sends after the person types a one-time code shown there, with no flag or setting to skip it (ADR-0019). An agent can never share data on its own.

**Parameter library: give to get**

- Contributors get access to the full library: priors per machine category and industry that calibration uses as starting points, so new models start realistic and converge faster.
- A value is published only when it aggregates contributions from at least five organisations (initial target). Categories below the threshold stay hidden, and aggregates are released as distributions, never as individual contributions.
- Library releases are versioned and signed. A calibration certificate records the library version it used, so results stay reproducible.
- Everyone can use the public subset: synthetic values and openly licensed benchmark data.

**No telemetry.** The software sends no usage statistics, crash reports or update checks unless a user enables each one explicitly. Outside the opt-in adapters and the sharing client, the only network code in the default build is the server of `simcode view`, which answers this machine only and calls nobody (amended by ADR-0063).

**Purpose limitation.** Shared data is used only to build and publish the parameter library. Any other use, such as research reports or industry benchmarks, requires a new, separate opt-in from each contributor, and contributions made before that opt-in are never reused for the new purpose. The contribution terms state this in plain words.

**Compliance.** Privacy by design under the GDPR; the library service is operated in the EU; contribution terms and consent texts are reviewed by a lawyer before launch.

## 13. Licensing and sustainability

Everything is free for every user. The project charges for nothing; what it gains is the parameter library, which grows with every contribution.

- All code (engine, components, CLI, adapters, viewer) is open source (default: Apache-2.0). Documentation and the public subset of the parameter library are CC-BY-4.0.
- The full parameter library is free for contributors (give to get); the public subset is free for everyone.
- There are no paid tiers, no paid adapters and no features held back. Everything needed to build, run, calibrate, optimize and view a model stays in the open project.
- Running costs (the library service, CI, the legal review of the contribution terms) are covered by open-source grants or donations. The core never depends on a commercial partner or a hosted service to work.
- Whether contributors sign a Contributor License Agreement is an open decision (section 15): a CLA keeps a later license change possible but deters some contributors.

## 14. Visual interface

A browser-based viewer shows the process and lets people zoom from the whole plant down into a single station, while the simulation plays. Models are still written as code; the viewer shows, explains and replays them, and edits parameters only. From v0.5 on, what a version adds to models or results it also adds to the viewer (owner, 2026-12-25). Not every command gets a picture: `validate`, `trace query`, `store`, `describe` and `schema` stay text on purpose (but the page shows the warnings of `validate` about its model; owner, 2027-01-01), and the pictures of `what-if`, `sweep`, `compare` and a `run` over many seeds come with v0.7 and v0.8 (section 11; owner, 2026-12-27).

**Semantic zoom**

Zooming does not just enlarge the picture; each level shows the information that matters at that scale. The levels follow the model hierarchy (section 4, hierarchical models); flat models are grouped by an optional `group:` tag on components.

| Level | What is drawn | What glows |
| --- | --- | --- |
| Plant | halls and areas as blocks, material flows between them as lines | each block by its aggregate state: utilization, and red if anything inside is down |
| Area | lines and stores as blocks | each line by its throughput against target; its bottleneck highlighted |
| Line | stations, buffers, conveyors, transport paths; moving units | each resource by its current state |
| Station | queue contents, current order and variant, setup, assigned operator, internal state machine | the active state and the next scheduled event |
| Detail | parameters and their distributions, simulated against observed values, invariant status, calibration fit | parameters that drifted or failed calibration |

The glow is the guide: red at plant level means something inside is down, and following the glow down the levels leads to the root cause. When `explain --view` names what to change first, the viewer marks it with a number that stays in sight at every level (amended by ADR-0071 §7).

**Visual language**

- Isometric fine-line drawings in which activity is light: a working machine glows, an idle one is dark, a failed one glows red and is the only one that pulses (amended 2026-12-22, PR #233: a blocked buffer pulsed too). The iso-glow skill (MIT license) is the reference for this style.
- Every component type has a symbol in the library, drawn once and reused; a component proposal must include its symbol. Symbols scale with the zoom level: a simple glyph from far away, the full drawing up close.
- Colour is never the only signal: states also differ in pattern and icon, for colour-blind users and for printouts. Light and dark themes. All interface text is translatable from the start; German and English ship with the first viewer release; an error about a model file stays in English, under a heading in the viewer's language (owner, 2026-12-23).
- Layout is computed automatically from the flow graph (a layout of our own: ADR-0062) and can be adjusted by hand; positions are stored in a separate `*.layout.json` file beside the model, so the model itself stays clean (ADR-0065).
- A person or an agent can give stations and units shapes of their own, in a `*.shapes.yaml` file beside the model: simple solids that shine and move with the cycle, step by step and joint by joint, such as the arm of a robot. The look stays the viewer's, with no colours or themes to set, and so does the state: a plate in front of each such station shows it, the same on every shape. The format is a trial (ADR-0066).

**What the first viewer shows (v0.4)**

The owner agreed to this look on 2026-12-22, on one small line. It is the line and station levels of the table above, without the assigned operator (v0.5) and the next scheduled event, and with the results of one run beside them.

**The idea.** A factory at night, where light is work. What works is lit, what waits is dark, what failed glows red and is the only thing that pulses. So a disturbance is something one sees travel: the places before it fill up, and the light goes out behind it.

**It answers, in this order:** Is this my line? What is happening now? Why is this station not working? When did it start? How much has been delivered? What answers none of these is left out.

**Moments the viewer is judged by**

1. *Opening:* the line rises from the floor, station by station along the flow, in under two seconds, and starts to play.
2. *A breakdown spreads:* red at the station, a full rack before it, darkness behind it.
3. *Scrubbing:* a whole shift under one movement of the hand, forwards and backwards, with no wait.
4. *An agent points:* the view travels to the station and the moment, says who moved it, and offers the way back.
5. *An agent edits:* the new station rises where it belongs, while camera and moment stay (in a very large line or a run longer than 8 h, the moment returns as soon as the block of the recording that holds it has arrived).

**One window, four areas**

| Area | Content |
| --- | --- |
| Top bar | model, "one run, seed 7", whether the file is watched; present, language, theme, keys |
| Drawing | the line, in all the space that is left |
| Side panel | nothing selected: delivered, units on the line, the stations in words. Selected: that station or buffer |
| Time bar | play, step, speed (1, 10, 60, 600, 3,600 times), clock, and the strip of the run |

Below 900 pixels of width the panel lies under the drawing, so it fits the browser pane of Claude Code Desktop.

**Three places (v0.7; owner, 2027-01-02).** The page then has an Answer (what helps most, how sure that is, whether it pays off), a Line (the window above, with one version or two) and Numbers (every result in detail), each a tap away from the others and the same for everybody: no modes for different people. The Answer names its accuracy and whether the model was compared with the plant, a `rejected` verdict included, and an agent can read the same. What taktsim does not know, such as a price, the reader types in, and the page says so; what it works out from that, such as a payback time, comes from the same public function as for an agent. All of it works by touch on a phone held upright, with a few large buttons and the rest one tap away. Landscape on a phone is not blocked and not designed for.

**Drawing.** Everything is built from square steps, on a floor of square steps that the stations light up.

| Component | Drawing | What moves |
| --- | --- | --- |
| Source | a gate | units appear |
| Machine | a bench with a head over it | the head travels with the cycle; eight steps on its front show the progress. With room for several units, each step is a unit in work; above eight, a bar shows the fill |
| Assembly | an open frame, a tray per material | parts in the tray |
| Split | as Machine, with several exits | pieces leave |
| Inspection | a gate over the bench | a plane of light passes over the unit; scrap collects beside it |
| Buffer | a row of places, one per unit; above 20, a bar | units move up |
| Line | a frame around its stations | with a takt, all units advance at once; with a common changeover, all stations change over together |
| Sink | a pallet | the pile of what was delivered |
| Operator | a piece of floor behind the first station, with a mark for each person (up to 24) | a figure for each person: on its mark while free, on the way, at the front of the station while at work; not there while off (ADR-0068) |
| Equipment | a piece of floor behind the first station that needs it, with a mark for each piece (up to 24) | a free piece lies on its mark, one on its way back is hatched there; a held one is a plate under its unit (ADR-0069) |
| ShiftCalendar | a clock at the edge of the floor, and a thin band above the strip of the run | the band is lit in working time and has the look of the table below in a break, a planned stop and planned time off |

A station with a shape of its own is drawn as its file says (ADR-0066), with the light, the pattern and the progress on the plate in front of it. Its parts move with the cycle; with several units in work, from one that is ready to the next. They rest with reduced motion, and in play while a cycle passes in less than a tenth of a second of watching (initial); a paused view shows them where they are. In play the light of its parts, and the size of a lit part that grows, goes up at most three times in any second of watching; where cycles pass faster, it is even. The steps of a path light up as a unit passes.

In play, no light of a state goes up more than three times in a second either: not that of a symbol, a plate, a signal lamp, an outline, a tool, a step of the cycle or the floor. The page chooses a look every quarter of a second of watching (`viewer/src/look.ts`). It is that of the state, unless the state changed more than twice in the last second: then the pattern is that of the state that took most of it, and the light the share of working time, as in a long exposure. A breakdown always shows, for a quarter of a second at least and from 600 times on for half a second, and it beats about once a second. A tool rests, and the steps of the cycle show their average, where cycles pass too fast to follow. (These numbers are initial.) This is a rule for the light of stations: units, the steps of a path, and parts of a shape that slide or turn pass as often as the run has it. A paused view always shows the exact state.

**States.** Every state can be told apart without colour and without motion, by its pattern or its icon. The words are those of the CLI's text.

| State | Light and pattern | Icon |
| --- | --- | --- |
| working | fully lit | none |
| idle; waiting for parts | dark, outline only | dash; open arrow |
| stuck: next station full | half lit, hatched | arrow against a bar |
| waiting for the line to move (a finished station of a Line with a takt) | half lit, plain | three dots |
| broken down | red, crossed out, pulsing | cross |
| releasing parts (a Source) | a lit gate, faint | none |
| changing over | half lit, dotted | two arrows in a circle |
| waiting for people (ADR-0068) | half lit at the edge, a dark frame inside | a person with an exclamation mark |
| waiting for equipment (ADR-0069) | half lit, with slats | an empty pallet |
| in a planned stop, of the calendar or its own; planned time off | dark, dotted outline; dark, faint | two bars; moon |
| on a break (a ShiftCalendar) | dark, dashed outline | cup |

A Line's state is on its frame: lit while it runs, an outline while it is empty, and half lit while it is "waiting for a late station"; each late station keeps the look of its own state. In its other states the frame looks as a station does.

**The strip of the run** is the bar to scrub on: one row per station in the order of the flow, up to eight (above that, those with the most time broken down, changing over, stuck, or waiting for people or equipment). The same patterns as in the drawing, the time not played yet dimmed. While a long run is still being computed, the strip fills from the left and shows the first eight rows of the flow; it chooses its rows once, when the run is complete. With a station selected, its row alone; with a buffer selected, its fill over time. It is there to find a moment, not to print or compare: the result charts of section 4 stay in v0.8.

**The station panel** says the state in one sentence with its reason, such as "Waiting for parts. queue is empty. weld is broken down.", then the order and variant in work, what waits in front, the times the model states, its kinds of stop, the share of time so far, and the last events, each a click away. In one of its own `stops` the sentence, the name in the drawing and the last events say which: "Broken down: jam, for 2 min." (ADR-0067). A station that waits for people says for which task, and what the people who could do it are doing: "Waiting for people: jam, for 2 min. fitters: 1 on the way or there." The panel of a group says where each of its people is (ADR-0068). A station that waits for equipment says for which, and where its pieces are; the panel of an Equipment says who has each piece and who waits for one (ADR-0069). The reason comes from the public Rust API, not from the viewer, so that the CLI can say the same. It names only what the trace records; finding the cause over a whole run is `explain` (v0.5).

**Honest numbers.** The viewer shows one run and says so. It shows no error bar of its own and names the command that gives one. From v0.7 this holds for the Line; the Answer shows the accuracy that a command gave.

**What came out of the run** (v0.6; owner, 2027-01-01; section 11). Beside the questions above, the page then answers a sixth: what did this run bring? For the whole run, and said to be so: the orders with their due dates, which were late and by how much, each complete one a click from the moment it was complete; the OEE of each station with its three factors; each kind of stop with its share, number and average length; the average lead time; and a row per shift. The page shows the values of the result document and calculates none. In a model with `experiment.start` it shows the local date and time of a moment, with the time since the start beside the clock. The warnings that `validate` gives about the model are shown too, over a line that plays on. A warning's text stays in English, as an error's does. These are lists of numbers; the result charts stay in v0.8.

**How well the line fits the plant** (v0.6; ADR-0078). `simcode view model.yaml --fit fit.json` also takes the document that `calibrate` or `compare` printed about this line. The panel of a station then shows its simulated beside its measured values, the gap, how large it may be, and the verdict; a station without measured values says so. The whole line shows the verdict of the document and every value, those that do not match first, and a sign in the drawing marks where they are. All of it is the document's: the page judges nothing. After an edit that makes the line another one, the page says so instead of showing the values.

**Clicks and keys.** Click selects; double click or Enter goes there; Esc clears, then shows the whole line; drag, wheel and pinch move and zoom. Space plays; ← → step to the event before or after, with Shift to the start of the breakdown, changeover or planned stop before or after, of the selected station or else of any; under a finger two buttons do that, and every button is at least 44 pixels high and wide; + − speed; F whole line; P presentation; ? this list. The mark of keyboard focus is in ink, not acid.

**Presentation** hides the controls and the panel; the line, the clock, what was delivered and the strip stay, so that the line fills a screen on a wall or in a meeting. Esc leaves it.

**When something is off.** A file that does not load: the last drawing stays, dimmed, under the error with its path and fix; on the first opening the error stands in the drawing's place. The run ends or stands still: playing stops and says why. The local server is gone: playing goes on as far as the run has arrived, and the top bar says that changes are no longer seen; what the panel would have to ask the server is marked as missing.

**The look** is the Taktsim design system (`website/theme/tokens.json`): black first, with a light theme of the same drawing in which work is dark ink; square corners, hairlines, no shadows; JetBrains Mono for labels and numbers, Inter for sentences. One acid mark in the content, beside the one in the logo: the floor around what is selected, otherwise the playhead. `signal` is for failures only. The viewer adds two things to the system: light spills from what works or has failed, and from nothing else; and things move, but only what moves in the run, the camera, and a line that is being built. Ids keep the spelling of the model file.

**For everyone.** All of it works by keyboard; the list of stations says in words what the drawing shows; with reduced motion, units jump, nothing pulses and the camera cuts. German and English from the start; ids are never translated.

**Time controls**

Play, pause, speed, scrub and jump to any event, the same at every zoom level; zooming while playing keeps the simulation clock in sync. Because runs are deterministic, the viewer can replay any trace and show the exact state at any event.

**Working with agents**

- `simcode view model.yaml` opens the viewer locally and watches the file: when an agent changes the model, the view updates within a second, so a person sees what the agent builds and can step in. `simcode view --run <run-id> --at <time>` opens a stored run at a moment (ADR-0064).
- `simcode view focus <component> --at <time>` lets the agent point the person to a component at a given time, for example the station it just identified as the bottleneck.
- `simcode view model.yaml --save line.html` saves one run as one web page that needs neither the program nor a network, for a phone or for somebody without it. It holds the whole model and the run; nothing sends it anywhere (ADR-0072).
- Parameter edits in the viewer are written back to the model file as a reviewable diff that the person confirms; no other part of the file changes.

**Architecture**

- A static web app in TypeScript with `strict` mode; its types are generated from the same JSON Schema as everything else.
- The local program runs the model and sends the page a recording of what the drawing needs, in blocks, while the run goes on; the page plays it (amended by ADR-0061; the engine ran in the browser before). The server answers this machine only: production data never leaves it. It has no async runtime, and gives other pages and other machines nothing (ADR-0063).
- Rendering runs on the GPU and is specified under Smoothness below.
- Quality gates: component tests, visual regression tests on the reference models (default: Playwright screenshots), a test that every registered component type has a symbol, and the count of the work per picture specified under Smoothness.

**Smoothness**

The viewer must feel fluid at every zoom level and playback speed. "Smooth" is defined by measurable frame times, not by impression; CI watches the work behind them (amended by ADR-0062).

| Measure | Target (initial) |
| --- | --- |
| Frame time | p95 ≤ 16.7 ms (60 fps), p99 ≤ 25 ms; 120 Hz displays use their full rate when the budget allows |
| Main-thread long tasks | none longer than 50 ms during play, pan, zoom or scrub |
| Input response | pan and zoom react in the next frame; any click responds within 100 ms |
| Scrubbing | jumping to any point of an 8 h run shows the correct state within 200 ms |
| Reference load | 500 stations and 5,000 moving units at line level on a five-year-old laptop with integrated graphics; measured on the laptop ADR-0010 names, with its differences stated (amended by ADR-0010, 2026-12-22). The targets hold for that laptop plugged in; the last numbers on battery are stated beside them (owner, 2026-12-23; ADR-0062) |
| Live reload | an agent's model change appears within 1 s without flicker, keeping camera position and playhead. The playhead's moment returns within that second on every reference model of up to 8 h; where more happens before it, in a very large line or a longer run, as soon as the block of the recording that holds it has arrived, and the page says that it waits (amended by ADR-0061) |

**How it is achieved**

- **Simulation and drawing are separate.** The engine runs in the local program, as fast as it can and ahead of the playhead. The recording's blocks are decoded off the main thread, which only draws and never waits for the simulation; state reaches the renderer as typed arrays (amended by ADR-0061).
- **Continuous motion from discrete events.** The engine only knows events, which would make units jump. The renderer interpolates positions between event times, so units glide along conveyors and transport paths at any playback speed.
- **Instant scrubbing.** Each block of the recording starts with the full state; jumping in time takes the last one that begins at or before the moment and applies only the changes after it, instead of rerunning the simulation (amended by ADR-0061).
- **GPU drawing throughout.** Symbols and units are drawn with instancing, the glow with a bloom shader. Labels are page elements, only those in view, so that they work by keyboard and screen reader (amended by ADR-0062). No SVG or CSS filters during animation, because they are the most common cause of stutter.
- **Draw only what is visible.** Off-screen elements are culled with a spatial index. Only the current zoom level is drawn in full; higher levels show units as counts or density. The detail of the next level is prepared in the background as the zoom approaches it, and levels crossfade instead of switching abruptly.
- **No garbage-collection pauses.** No allocations per frame in the render loop: object pools and preallocated typed arrays.
- **No work while nothing moves.** A paused view at rest and a hidden one draw no frames; the pulse of a breakdown rests with them. Playing is smooth and still leaves most of the graphics chip idle, so that a laptop stays quiet: M31 measures the load on the graphics chip while the line plays, beside the time per frame (added 2026-12-22, after a first drawing made the owner's laptop fan ramp up; moved from M28, which has only an upper limit, by ADR-0062).
- **Adaptive quality.** If the frame budget is exceeded, the viewer first leaves out the halo, then draws fewer pixels, and only then drops frames (fewer pixels in place of units as density: that relieves a graphics chip that has too much to fill, which is what a large window does; density comes with the plant level). The current quality level is visible in a debug overlay: the page opened with `?measure`.

**Tests**

- CI has no graphics card, so it counts the work of a picture on the reference models and the reference load: draw calls, boxes, bytes sent to the graphics chip and pixels per pass; more than 10 % above the committed numbers fails. Script time per picture, long tasks and scrub latency are compared with the base commit on the same machine; a regression of more than 10 % fails. Frame times are measured in the manual check below (amended by ADR-0062).
- A manual check on the laptop ADR-0010 names, recorded in the release notes with what it does not cover (amended by ADR-0010, 2026-12-22). It is repeated before a release only if what draws has changed since the last one, with one run plugged in (ADR-0062 §6); otherwise the release names the last one (owner, 2026-12-24).

## 15. Open decisions for the implementing agent

These choices are left open on purpose. Decide each one in an ADR before the tier that needs it, with the trade-off stated.

- [ ] **Event queue.** Binary heap, pairing heap or calendar queue in `simcode-core`. Decide by benchmark on the reference models before v0.1.
- [ ] **Model language.** YAML with a strict loader, or JSON only with YAML as a convenience layer. Default recommendation: JSON is canonical; YAML is accepted and normalized to JSON before hashing.
- [ ] **Distribution syntax.** Inline objects (`{dist: lognormal, mean: 42s, sigma: 0.08}`) versus a compact string form (`lognormal(42s, 0.08)`). Pick one; both must round-trip through the schema.
- [ ] **Trace storage.** Arrow and Parquet via `arrow-rs`, or an append-only binary format with an Arrow reader. Decide on the 10-million-event memory target.
- [ ] **Optimizers.** Implement Bayesian optimization and CMA-ES in Rust for determinism and a self-contained build, or call Python optimizers (for example Optuna) through the bindings in v0.6 (the number amended by ADR-0050) for speed of delivery. State the effect on reproducibility. *Decided for `calibrate` by ADR-0073 §2:* neither; a search of our own in Rust, with the same result on every platform.
- [ ] **Async boundary.** The engine, the CLI and the viewer's local server are synchronous (ADR-0063); the network adapters need an async runtime (default: `tokio`). Define where the boundary sits and how cancellation and budgets cross it.
- [ ] **Python API shape.** A thin one-to-one binding, or an idiomatic Python layer on top. Default recommendation: thin binding, generated where possible, so the three clients cannot drift.
- [ ] **License.** Apache-2.0 alone or MIT/Apache-2.0 dual licensing for the open core; whether to require a CLA at all, and if so, its text and signing bot in place before the first external pull request.
- [ ] **Initial targets.** Validate every number marked as an initial target with a prototype, and record the confirmed or revised value in an ADR.
- [ ] **Benchmark data.** Which anonymized datasets can be published under CC-BY-4.0 from day one, and which synthetic generator stands in until then.
- [ ] **Project name.** `simcode` is a placeholder; check crates.io, PyPI and trademark availability before the first release.
- [ ] **Parameter library.** The machine taxonomy, the aggregation threshold and anonymization method (at least five organisations; consider differential privacy), and who operates the service.
- [ ] **Expression language.** The grammar and type rules for edge conditions and user-defined KPIs, kept small enough to verify exhaustively.
- [ ] **Viewer rendering stack.** *Decided by ADR-0062: three.js on WebGL2.* A 2D canvas or WebGL library (for example PixiJS) for the isometric views, or three.js from the start to share one scene graph with a later 3D view. Also WebGL2 as the baseline with WebGPU as an optional faster path, or WebGPU only. Decide by measuring the frame-time targets on the laptop ADR-0010 names, and on bundle size.
