# Which kinds of line can taktsim model? A coverage pass, December 2026

taktsim's versions after v0.2 were about what one does with a model: fit it,
optimise it, scale it to a plant. None was about which kinds of line a model
can describe. On 2026-12-20 seven agents each took one kind of production
line and asked what a believable model of it needs. This page is the record
of what they found. The owner then added a version, v0.3 Lines, and placed
the findings: [ADR-0050](adr/0050-a-version-for-lines.md) and the
[roadmap](roadmap.md) ("The tiers after v0.2").

## Method

Each agent had one kind of line and the same brief. It described a typical
line of its kind at the level of material flow, wrote three to five questions
an engineer would ask a model of it, and listed what the model needs. For
each need it said where taktsim stood at commit `705ce88`: built (a key in
the committed model schema), planned in a numbered version, planned without
a version (the spec's group "Line vocabulary"), or in no plan at all.

It gave each need a weight: **blocks** (no believable model without it),
**distorts** (a model is possible, some answers are wrong) or **nice**. It
wrote trial models and passed them to `taktsim validate` and `taktsim run`,
so "works today" and "refused" below were tried, not read. The lead session
merged the seven reports into the tables here.

## The seven lines

Every kind of line can have a useful first model today, except a true job
shop. Each needs a trick the modeller must know, and each leaves questions
closed.

| Line | A first model today? | The trick it needs | Questions that stay closed |
| --- | --- | --- | --- |
| Electronics: circuit-board assembly | Yes | The line's changeover time goes on one machine. The oven is a Machine with several places. Units are panels, not boards. | How many operators. Whether this week's orders are on time. Numbers per board after the panel is cut. |
| Machining: a shop of CNC machines | Yes, for a cell or a shop whose part types all move in one direction. No for a true job shop: opposite orders and a return to a machine are refused. | A way per part type, by conditions on the variant. | Operators per machine. Which orders are late. Pallets and fixtures for unmanned hours. |
| Bottling and packaging | Yes, bottle by bottle | One merged kind of stop per machine. The changeover on the filler alone. A conveyor as a Buffer, or as a Machine with many places. | The fill levels at which machines change speed. Operators. Buffer sizes get a first answer only. |
| Car assembly: a paced final line | Yes, the main line only, with its stops as input | Every cycle time is set to the takt, not to the work time. | Where stops come from, and what mix and sequence do to them. Parts supply at the line. How well the body store restores the order. |
| Batch process plant | Yes, the vessel half, counted in batches | One part is one batch of a fixed size. Each tank is a Machine in a pool. | Product lost to a time limit. Packed units and the packing line. Tank sizes in litres. |
| Heavy clay plant: bricks, roof tiles | Yes, counted in loads | One part is one rack or kiln car. Dryer and kiln are Machines with many places. | How many racks and kiln cars. Fewer stops from one cause. Fuel and cost of late losses. |
| Low-rate assembly of large units, and high-volume production released lot by lot: two kinds of line, one report | Yes, roughly, with the lot side as a model of its own | A shortage is a breakdown. Early, slower units are variants. One part is one lot. | People and trades. Which late part costs most. When the units now in build deliver. Limits that span stations. |

## What the lines need

"Matters" is the heaviest weight a line gave the need. "Then" is where it
stood before the owner's decision; "Now" is where the
decision put it, with the version numbers and places of 2026-12-25, after People and
stops became v0.5, its content was settled and special rules were placed in v0.7.

| Need | Lines | Matters | Then | Now |
| --- | --- | --- | --- | --- |
| Rework beside the line: a repair place that only reworked units visit | electronics, machining, car assembly, batch process, low-rate assembly | distorts (car assembly); all five had a model refused | in no plan; ADR-0035 named it as left out | v0.3 |
| Inspection time and rates per variant | electronics, clay | nice | in no plan | v0.3 |
| Assembly: joining parts from a parts list | bottling, car assembly, batch process, clay, low-rate assembly, lot production | blocks (car assembly) | planned, no version | v0.3 |
| Split: one unit into many | electronics, bottling, batch process, clay, lot production | blocks (the packing half of a batch plant) | planned, no version | v0.3 |
| A paced line: one takt, a breakdown or a planned stop stops all | car assembly, low-rate assembly | distorts; it is what a car line is | in no plan | v0.3 |
| A changeover the whole line makes together | electronics, bottling | distorts | in no plan | v0.3 |
| Order lists, lateness, on-time delivery | all seven | distorts (machining, electronics, low-rate assembly) | planned, no version | v0.3 |
| Several kinds of stop on one station | electronics, bottling, clay | distorts | in no plan | v0.5 |
| A start from a stated fill | all but electronics | distorts (machining, car assembly, clay, low-rate assembly) | on the roadmap, not placed | v0.6 |
| Dated calendar exceptions for part of a day | clay | distorts | in no plan | v0.6 |
| Operators | all seven | distorts; closes every staffing question | planned, v0.4 | v0.5 |
| What an operator is needed for, and several on one task | electronics, machining, bottling, batch process; car assembly, low-rate assembly | distorts | the spec names no tasks (bottling read it as planned, with the Operator and maintenance) | v0.5 |
| Shared things in limited number: pallets, fixtures, racks and kiln cars, jigs, a cleaning unit | machining, clay, batch process, low-rate assembly | blocks (a pallet cell) | in no plan (clay read its carriers as planned without a version, built from Assembly, Split and a material) | v0.5 |
| A process time that follows a buffer's fill or the calendar | bottling, clay | distorts (bottling) | in no plan | v0.7 |
| A consumable refilled after a number of units | electronics, bottling | distorts (electronics) | planned for tools only | v0.5 |
| Failures counted in running time; transport; energy and cost | all seven, between them | distorts; bottling's largest gap is the first | planned, v0.5 | v0.5 for failures in running time; v0.8 for the rest |
| BatchProcess | batch process, clay, electronics, machining, lot production | distorts | planned, no version | not placed |
| Conveyor | bottling, electronics, car assembly, clay, lot production | distorts (bottling) | planned, no version | v0.7 |
| Store with replenishment | car assembly, low-rate assembly, bottling, batch process, clay, electronics | distorts | planned, no version | v0.8 |
| Material units, lineage, release control | batch process, clay, bottling, lot production, machining | distorts (kilograms and litres in a batch plant) | planned, no version | not placed, but release control: v0.8, of it CONWIP: v0.7 |
| A route per part type; a counted second pass | machining, electronics | blocks (a true job shop) | in no plan | known gap |
| Work that does not fit the takt; crews and jobs inside a station; work that travels with the unit | car assembly, low-rate assembly | blocks (the car line's question about stops) | in no plan | known gap |
| A longest allowed waiting time | batch process, electronics, low-rate assembly, lot production | distorts (batch process) | in no plan | known gap |
| Lots judged by a sample; a limit on material over an area; a work time that falls with the unit number | lot production, low-rate assembly | distorts | in no plan | known gap, but the limit over an area: v0.7 |
| A tank or buffer for one product at a time | batch process | distorts | in no plan | known gap |
| A resequencing store; several attributes per unit; parts in the unit's own sequence; sequence quality and overtime as results | car assembly | distorts (the store) | in no plan | known gap |
| Scrap caused by a stop; a first-piece check; changeover families; a stated pack size | bottling, machining, electronics | nice | in no plan | known gap |
| A changeover or a clean after a number of units, or between two lots of one product | lot production, batch process | distorts (lot production) | in no plan; the tool change after a number of cycles is near it | after a number of units: v0.5, by a rule: v0.7; between two lots: known gap |
| Transport on a fixed round with a timetable (a tugger train) | car assembly | distorts | in no plan; transport resources are planned without it | known gap |
| Lots that stay together between machines while scrap counts pieces | machining | nice | in no plan | known gap |
| The number and the length of stops as results, and as a check in `compare` | bottling | nice | named for calibration's scoring only | v0.5 |

The known gaps are listed one by one in the [roadmap](roadmap.md) ("Known
gaps, in no plan").

## What stood out

- **The tricks are not obvious.** In one agent's run (40 stations, a takt
  of 60 s, one station down 9 % of the time) a car line with real work times
  made 58.5 cars an hour where about 54.5 is right. With every cycle time
  set to the takt it made 53.7. On four other lines the trick is the same:
  one part stands for a batch, a load, a lot or a job, and results must be
  converted by hand.
- **One refusal came five times.** A repair bench beside the line,
  `test → repair → test`, is refused by the loop check. The way round it is
  a one-second station in front of the test.
- **People are missing on every line.** All seven need operators, and
  "how many" stayed closed wherever an agent asked it. The planned Operator
  did not then say which tasks need a person.
- **What makes a line its kind was mostly in no plan.** The paced line of
  car assembly, the pallets of a machining cell, the speed control of a
  filling line. The decision places these. A true job shop and work that
  does not fit the takt stay out.
- **Speed is not the problem.** A filling line at 40,000 bottles an hour is
  about 16 million events a shift, bottle by bottle. Invariant checks are
  on by default, and with them the confirmed target is 200,000 events a
  second on one core (spec §9; ADR-0040, measured on the CI runner for the
  reference line): about 80 seconds a shift. A filling line itself was not
  measured.

## What the heavy clay data can and cannot check

The one public dataset taktsim has used is the heavy clay line of
[the v0.2 reality check](reality-check-v0.2.md): 105 working days in two
campaigns, one shift a day, every stop with its reason. It measures one
station, extrusion and cutting.

- **It can check a model of that station,** and has. Two needs from the table
  are still open for it: time off decided on the day (the reality check's
  G2) and stops told apart by where their cause lay. The first is now in v0.6, the second in v0.5.
  The spread from day to day stays out of reach: the data do not say which
  product ran when.
- **It cannot check a model of the plant.** Nothing is measured at the dryer,
  the kiln, setting or packing: no times inside, no number of places, no
  count of racks or kiln cars, no stock, no losses after firing. Their only
  trace is the station's own stops blamed on them (the hacking station caused
  181 of the first campaign's 635). A plant model would need loads, carriers
  and a long process first, and every number downstream would still be a
  guess checked against one indirect signal. No item on the roadmap changes
  that. Data from the dryer and kiln would.

## How far to trust this

- **The line descriptions rest on general knowledge.** No plant source
  stands behind them. Each agent said where it was unsure, and plants of
  one kind differ a lot.
- **Each line had one agent.** No report was checked against a second
  reading of the same line.
- **The counts are a merge.** The seven reports named their needs in
  different words, and the lead session matched them. A count of lines may
  be one off.
- **"Works today" and "refused" were tried** with the program built from
  commit `705ce88`. The trial models and the seven reports were working
  papers and are not in the repository.
- **The run numbers are indications.** They come from a developer's machine,
  which is not evidence of performance (ADR-0010).
- **One report covered two kinds of line:** low-rate assembly of large
  units, and high-volume production released lot by lot. The "Lines"
  column names each; "all seven" means all seven reports.
