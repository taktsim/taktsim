# ADR-0056: Order lists, lateness and on-time delivery

- Status: accepted (2026-12-22, PR #217), by review; §5 amended when it was built (PR #221);
  §2, §5 and §6 amended (`release_rule`, on time and in full, three metrics renamed; 2026-12-23,
  PR #250); §2: the warning of a Source that no order reaches (2026-12-23, PR #294);
  §5: `compare` checks when orders were finished (2027-01-01, M45)
- Blocks: M24, M27
- Amends: spec §4, §11; ADR-0020 §8, §9, §10; ADR-0022 §7; ADR-0023 §4; ADR-0024 §3; ADR-0025 §2, §5;
  ADR-0036 §3; ADR-0037 §8; ADR-0038 §5

## Context

A model knows how fast parts come, not for whom they are or when they are due. So it cannot answer
what all seven kinds of line ask: which of this week's orders finish late
([`docs/coverage-2026-12.md`](../coverage-2026-12.md)).

```yaml
experiment: {type: terminating, start: "2026-03-02T06:00:00+01:00", horizon: 120h}
orders:
  - {id: W10-1, product: frame-assembly, variant: light, quantity: 40 parts, release: "2026-03-02", due: "2026-03-03T14:00", priority: 1}
components:
  - {id: frames, type: Source, material: frame, releases: orders}
```

or `orders: {from: orders/week-10.csv}`, whose first line is
`id,product,variant,quantity,release,due,priority`.

## Decision

### 1. The section

- An order has an `id` (as a component's, but it may begin with a digit; unique ignoring case),
  `quantity` (1 to 4,294,967,295 parts), `release` and `due`, and may have `variant` (absent:
  `default`) and `priority` (0 to 255, absent 0). `product` is required in a model with materials
  and refused in one without. At most 65,535 orders. `due` is not before `release`,
  nor its day before the day of `release`.
- **Dates are local**, read as a calendar's are (ADR-0037 §3): `"2026-03-03T14:00"`, or a day,
  which as a release is its start and as a due date its end. So `experiment.start` is required.
  Both may lie outside the run.
- **From a file:** `from` follows the path rules of `include:` but ends in `.csv`, with an optional
  `sha256`. The file is CSV (RFC 4180, UTF-8, commas). Its header has the keys, in any order; an
  optional column may be missing, and an empty cell is an absent key. A whole number in `quantity`
  counts parts. An unknown column is an error; errors name the line.
- The normalized form holds the list, in its order, not the file name. It is in the model hash and
  **not in the system hash**: the same line works another list next week.
- The experiment is `terminating`. `--set` does not reach `orders`.

### 2. Release

`releases: orders` makes a Source take its parts from the list, in place of `interarrival`, `batch`,
`sequence`, `priority`, `priority_mix` and `due_in`. Every such Source needs the
section, and the section needs one.

- **Which Source:** without materials there is one. With materials, the loader goes down the main
  parts (ADR-0054 §2) from the order's `product` to the first material that such a Source gives. Each
  gives another material, and each product passed has an Assembly. An order may also name that
  material, and must where a Split comes between: 100 panels, not 800 boards. A Source that no
  order reaches makes nothing. That is allowed, since another week's list may reach it; `validate`
  and `run` warn of it (`model.source_without_orders`).
- **Which variants:** those its orders name, or those of `variants: [light, heavy]`, here a plain
  list. With it, an order may name no other, nor go without one unless `default` is in it, and the
  stations' times by variant still load in a week without a heavy one.
- **How many:** the quantity times the main part's quantity of each list passed, for the order's
  variant. 40 cartons of 12 are 480 bottles. At most 4,294,967,295 per order.
- **When:** no unit before its order's release date. From then the Source offers one unit at a time,
  created when the next station takes it, off only by its calendar.
- **Which order starts next:** `release_rule` of the Source says, of the orders whose release date
  has come. `release_date`, the default: the earliest date, then the place in the list. `priority`:
  the highest `priority`, then as before. An order starts when a station takes its first unit, and
  is then given out in full. One released at that very instant takes part. A part drawn ahead for a
  route gives way too, and hands its draw to the next part on the same split: thrown away, the
  draws for a busy target would be so most often, and the shares would be wrong.
- Each unit, and the offer of it, carries its order's variant, priority and due date. A station reads
  a due date before the start of the run as the start; the results use the dates as written.
- **How the run ends:** a list ends, so a line can come to rest with units in it, such
  as a carton that never fills. With orders that is a result,
  `stop_reason: standstill`, `complete: true`, not the error `run.stalled` (ADR-0024 §3).

### 3. Which order a unit belongs to

A unit released belongs to its order; a unit of another Source, such as a bolt, to none. What an
Assembly makes belongs to the orders of **all** the parts it took, and pieces to those of the unit
they came from. So a carton with bottles of two orders belongs to both, and neither is complete
before it has left. Only the trace carries it.

**Known limits:** after scrap the last carton of the list may never fill; its orders stay open. And
each piece of a mixed load belongs to all the load's orders, so they can seem later than they were.

### 4. When an order is complete

**When all its units have been released, none is left in the line, and at least one was
delivered.** The completion time is when the last one left. An order
scrapped entirely is never complete.

**Scrap is not replaced:** exactly the ordered quantity is released (spec §11), so an order with
scrap completes short.

### 5. Results

| Metric | Unit | Rows |
| --- | --- | --- |
| `order_status()` | `orders` | the number of orders `{status: on_time}`, `late` (complete after the due date), `open` (due by the end, not complete) and `not_due` (due later) |
| `order_on_time()` | `share` | on time ÷ the orders due by the end; then a row per such order, `{order: W10-1}`: 1 or 0 in one run, the share of runs over several |
| `order_on_time_in_full()` | `share` | the same, counting an order only if none of its units was scrapped either |
| `order_lateness()` | `s` | completion − due, negative if early: `{statistic: mean}` and `{statistic: max}` over the orders due by the end, then per such order |
| `order_completion()` | `s` | from the start of the run: `{statistic: max}`, when the whole list is done, undefined while one is not complete; then per complete order |
| `order_lead_time()` | `s` | release date to completion: `{statistic: mean}`, `{statistic: max}` over complete orders, then per complete order |
| `order_scrapped()` | `items` | units of orders that were scrapped, then per order that lost any (a unit of two orders counts for each) |

- **An order due after the end is not judged**, complete or not: counting only the complete ones
  would flatter the share.
- **The status of one order** follows from its rows: none in `order_on_time()` is `not_due`; 1 is on
  time; 0 is late with a row in `order_completion()`, open without.
- **An `open` order counts as not on time, and its lateness up to the end.** So its row of
  `order_lateness()`, and the mean and maximum there, say `censored`, since the truth is larger, with its
  units in the line and not yet released in `units_inside`. The mean and maximum of
  `order_lead_time()` say so too while an order whose release date has come is not complete.
- **A new accuracy kind, `binomial`**, on the rows per order of the two shares over two runs or
  more: the Clopper–Pearson interval in `share_interval`, in the words of `what-if` (ADR-0038 §9).
- **`json-summary` names only the 20 worst of the orders not on time in every run**, with their rows
  of `order_on_time()` and `order_lateness()`: not on time in the most runs, then the latest on average, then in
  the order of the list. `more_late_orders` counts the others, and is absent if there are none (amends
  ADR-0052 §1).
- All are observables, and `what-if` takes them with `--metric` and as targets: `order_on_time()` is the
  share over the list, and an order's row is asked for by name, `order_on_time()[order=W10-1]`. **The two
  shares and `order_status()` are outside the 5 % claim** of ADR-0038 §5: `nominal` where the
  runs are paired, `not_judged` where not, since wrong calls then reached 27 %.
- **Three were `on_time`, `lateness` and `completion` in 0.3.** A model or a `--metric` with an old
  name is an error that names the new one. A result stored by 0.3 keeps its bytes and is read under
  the new names, so `what-if` works across the versions; it has no `order_on_time_in_full()`. The
  format stays `taktsim-result/1`: no key changed.
- They take no precision, are not in the blocks per shift, and `compare` checks
  `order_completion` alone (ADR-0036 §3).

### 6. Trace and checks

| Tag | Message | Fields |
| --- | --- | --- |
| 38 | `OrderName`, a note of a Source at the start, for each order it releases | order u32 (its place in the list), id |
| 39 | `Released`, a note after each unit is created | item u64, order u32 |

This did not change the message format. The run layer checks after every event, unless checks are
off: no order has more units released than asked for, none is released before its date, each unit
released by such a Source has an order, and the orders start in the turn of `release_rule`, each
given out in full.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 not in the system hash | in it, as `control` is | a calibrated line would lose its certificate every Monday |
| §2 deriving the units to release | `quantity` counts what the Source gives | an order for 40 cartons would have to say 480 bottles |
| §2 `release_rule` on the Source | a key of `orders`, or `control.release` | `--set` does not reach `orders`; `control.release` says when units enter (CONWIP), not which |
| §2 the started order goes on | the urgent one interrupts it | each interruption costs two changeovers |
| §3 a unit of several orders | the order of the oldest main part, as for the variant | an order whose last bottles went into another's carton would stay open for ever |
| §5 a second share | `order_on_time()` counts only orders in full | the numbers of 0.3 would change under the same words |
| §5 old names are errors | both names accepted | two ways to write one thing (ADR-0047 §2) |
| §4 short orders complete | releasing a replacement for a scrapped unit | "exactly the units of the list"; reordering is a policy of its own |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `release_rule`, its two words and what they mean | a model format migration, and every result that uses it |
| `orders`, its keys, `from`, the CSV header, `releases: orders`; a day as a due date is its end | a model format migration |
| Not in the system hash | every calibration certificate, from v0.6 |
| The release sequence; units per order; what "complete" means | every result with orders |
| The metric names, their rows, who counts in them; `binomial`; `standstill` | a result format change |
| Tags 38 and 39 | a new message format |
