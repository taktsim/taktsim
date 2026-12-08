# The packing line

What a production engineer hands over, in their words. The tutorial
(`docs/tutorial.md`) builds a model of this line and checks it against the two
CSV files beside this page.

## The line

A feeder brings blanks from the warehouse to the **press**, one at a time.
It sets off for the next blank as soon as the press takes the last one, and
brings it at random (exponential), on average 45 seconds later. If the press
is still busy, the blank waits on the feeder, which does not fetch another
until the press takes it. The press forms each blank in 38 seconds. The press
breaks down now and then: about once every 4 hours of work, and a repair takes
about 10 minutes, sometimes much more. Between the press and the packing
station is a rack for **8 parts**. The **packing station** packs one
part at a time; its datasheet says 40 seconds a part, give or take 3 seconds.
Packed parts leave the line.

The line works one **day shift**, Monday to Friday, 06:00 to 14:00, with a
break from 10:00 to 10:30. The press and the packing station stop for the break
and outside the shift: a part in work waits, and so does a repair. The clocks
are on Central European Time (+01:00 in March).

## The data

Two CSV files from the line's data collection, in the observation format
(`taktsim schema observations`):

| File | Weeks | Rows |
| --- | --- | --- |
| `fit-weeks.csv` | Monday 2 to Friday 13 March 2026 | 36,316 |
| `check-weeks.csv` | Monday 16 to Friday 27 March 2026 | 35,286 |

Each file holds four signals:

| Entity | Signal | What it is |
| --- | --- | --- |
| `Line` | `good` | one row per part packed, value 1, unit `parts` |
| `Line` | `lead_time` | for each part packed, the time from its arrival, in seconds |
| `Press` | `state` | the press's state code, from that time until the next row |
| `Pack` | `state` | the packing station's state code, likewise |

The state codes: 1 busy, 2 idle, 3 starved (waiting for a part), 4 blocked
(the next station is full), 5 down (broken), 6 off (a break, or outside the
shift).

## What to find out

Does a model of this line behave like the line? Build it from the description
above, fit it on the first two weeks, and check it on the next two, which it
was not fitted on. Then: the rack is cheap to double. Would 16 places instead
of 8 pack more parts?
