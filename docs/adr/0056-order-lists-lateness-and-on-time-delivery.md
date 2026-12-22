# ADR-0056: Order lists, lateness and on-time delivery

- Status: proposed (accepted by review when its pull request merges)
- Blocks: M24
- Amends: spec §4; ADR-0020 §8, §9, §10; ADR-0022 §7; ADR-0025 §2, §5; ADR-0036 §3

## Context

A model knows how fast parts come, not for whom they are or when they are due. So it cannot answer
what all seven kinds of line ask: which of this week's orders finish late
([`docs/coverage-2026-12.md`](../coverage-2026-12.md)).

```yaml
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 120h}
orders:
  - {id: W10-1, product: frame-assembly, variant: light, quantity: 40 parts, release: "2026-03-02", due: "2026-03-03T14:00"}
  - {id: W10-2, product: frame-assembly, variant: heavy, quantity: 25 parts, release: "2026-03-03", due: "2026-03-05", priority: 1}
components:
  - {id: frames, type: Source, material: frame, releases: orders}
```

or `orders: {from: orders/week-10.csv}`, whose first line is
`id,product,variant,quantity,release,due,priority`.

## Decision

### 1. The section

- An order has an `id` (form of a component id, unique ignoring case), `quantity` (1 to
  4,294,967,295 parts), `release` and `due`, and may have `variant` and `priority` (0 to 255,
  absent 0). `product` is required in a model with materials and refused in one without. At most
  65,535 orders. `due` is not before `release`.
- **Dates are local** and read as a calendar's are (ADR-0037 §3): `"2026-03-03T14:00"`, or a day,
  which as a release is its start and as a due date its end. So `experiment.start` is required.
  Both may lie outside the run: a list may hold a backlog and next week.
- **From a file:** `from` follows the path rules of `include:`, with an optional `sha256`. The file
  is CSV (RFC 4180, UTF-8, commas) with the keys as its header, in any order; an optional column
  may be missing and an empty cell is an absent key. A bare whole number in `quantity` counts
  parts. An unknown column is an error, and errors name the order and the file's line.
- The normalized form holds the list, not the file name. Its order is kept. It is in the
  model hash and **not in the system hash**: the same line works another list next week.
- An experiment with orders is `terminating`.

### 2. Release

`releases: orders` makes a Source take its parts from the list, in place of `interarrival`, `batch`,
`variants`, `sequence`, `priority`, `priority_mix` and `due_in`. Every such Source needs the
section, and the section needs one.

- **Which Source:** without materials there is one. With materials, a product is made from its main
  part (ADR-0054 §2), so the loader goes down the main parts from the order's `product` to the first
  material that such a Source gives. Each gives another material, and each product passed has an
  Assembly. An order may also name that material itself, and must where a Split comes between: 100
  panels, not 800 boards.
- **How many:** the quantity times the main part's quantity of each list passed, for the order's
  variant. 40 cartons of 12 are 480 bottles.
- **When:** no unit before its order's release date. From then the Source offers one unit at a time,
  created when the next station takes it, off only by its calendar. Orders go by release date, then
  by their place in the list; one is given out in full before the next begins. So the planner's list
  is the plan, and priority and due date act where a station's rule reads them.
- Each unit carries its order's variant, priority and due date. A due date before the start of the
  run counts as the start. Nothing is drawn.

### 3. Which order a unit belongs to

A unit released belongs to its order. As with variant and due date, what an Assembly makes belongs
to the order of its oldest main part, and pieces to the order of the unit they came from. Other
parts, such as bolts, belong to none. No station reads an order, so only the trace carries it.

**Known limit:** where one unit takes several main parts and some are scrapped on the way, a carton
can hold bottles of two orders. It counts for the older one, and the last order of the list may
never fill its last carton: it stays open.

### 4. When an order is complete

**When all its units have been released, none is left in the line, and at least one was
delivered.** The completion time is when the last one left.

**Scrap is not replaced.** Exactly the ordered quantity is released (spec §11), so an order with
scrap completes short, and the result says how many units it lost. Whoever plans for scrap orders
more.

An order that is not complete is **open**.

### 5. Results

All are over the whole system. With seeds, each row is over the runs, as every metric is.

| Metric | Unit | Rows |
| --- | --- | --- |
| `on_time()` | `share` | of the orders due by the end of the run, those complete by their due date; then one row per such order, `{order: W10-1}`: 1 or 0 in one run, the share of runs over several |
| `lateness()` | `s` | completion − due, negative if early: `{statistic: mean}` and `{statistic: max}` over the orders due by the end, then per such order |
| `completion()` | `s` | from the start of the run: `{statistic: max}`, when the whole list is done, then per order |
| `order_lead_time()` | `s` | release date to completion: `{statistic: mean}`, `{statistic: max}` over complete orders, then per order |
| `order_scrapped()` | `items` | units of orders that were scrapped, then per order that lost any |

- **An order due later than the end is not judged**, complete or not. Counting only the
  complete ones would flatter the share.
- **An order due by the end and still open is not on time**, and its lateness counts up to the end.
  The rows it is in say so: `censored`, with its units not yet out in `units_inside`, since the
  true lateness is larger.
- **A new accuracy kind, `proportion`** (`lower`, `upper`, `reached`, `of`, `level`), on the rows of
  `on_time()` per order over two runs or more: the Clopper–Pearson interval that `what-if` uses for
  a share of runs (ADR-0038 §9). A t interval around 19 of 20 would pass 100 %.
- They are observables, and `what-if` compares them and takes them as targets, one order included.
  They take no precision, are not in the blocks per shift, and `compare` refuses them for now:
  measured order dates need a data kind of their own.

### 6. Trace and checks

| Tag | Message | Fields |
| --- | --- | --- |
| 38 | `OrderName`, a note of a Source at the start, for each order it releases | order u32 (its place in the list), id |
| 39 | `Released`, a note after each unit is created | item u64, order u32 |

The format stays `taktsim-components/3`. The run layer checks after every event, unless checks are
off: no order has more units released than asked for, none is released before its date, and each
unit released by such a Source has an order.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 one section, inline or from CSV | only a file | a small example, and an agent's change of one order, need no second file |
| §1 not in the system hash | in it, as `control` is | a calibrated line would lose its certificate every Monday |
| §2 a key of Source | a component `OrderSource` | the same thing twice: states, calendar, routes |
| §2 the list's own sequence | by priority or due date | sorting the list says it, and a rule can come as a key |
| §2 deriving the units to release | `quantity` counts what the Source gives | an order for 40 cartons would have to say 480 bottles |
| §4 short orders complete | releasing a replacement for a scrapped unit | "exactly the units of the list"; when and by whom it is reordered is a policy of its own, and can be a key |
| §5 rows of metrics | a block `orders` in the document | `what-if`, targets and intervals would each need it built again |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `orders`, its keys, `from`, the CSV header, `releases: orders`; a day as a due date is its end | a model format migration |
| Not in the system hash | every calibration certificate, from v0.4 |
| The release sequence; units per order; what "complete" means | every result with orders |
| The metric names, their rows, who counts in them; `proportion` | a result format change |
| Tags 38 and 39 | a new message format |
| The load rules | relaxing is free, tightening breaks models |
