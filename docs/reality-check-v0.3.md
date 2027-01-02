# The v0.3 reality check: a model factory's order list

New in v0.3 are order lists: the model releases exactly the jobs a plant had, each at
its time, and says when each one is finished. This page checks that against a public
log of a real, if small, factory. An agent built the model, fitted it on two runs of
the factory and compared it with two other runs. The model and the data are in
[`benchmarks/reality-check/model-factory/`](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check/model-factory).

## In short

- **The data.** The University of Trier runs a model factory: small machines, grippers
  and conveyors built from construction-kit parts, making real jobs in real time. Its log
  says when every job asked for each machine and when that machine was done.
- **What went well.** On two runs the model had not seen, it says when a job reaches the
  last station with a typical error of 3.2 and 1.6 minutes, on jobs that take about 15.
  Giving every job the average time of the fitted runs would be 5.3 and 4.3 minutes off.
- **What went wrong.** The model finishes too many jobs: 19.4 an hour against 15.9 in
  one run, and 22.6 against 11.1 in the other. In the factory many jobs failed or were
  given up on the way, 20 of 37 in the second run. In the model every job arrives.
- **What the data could not test.** Assemblies, loads, repair stations, paced lines and
  a line that changes over as one: this factory has none of them, and no public data
  with them was found. Those rest on hand-computed cases, not on a plant.

## 1. The data and their licence

Lukas Malburg, Joscha Grüger and Ralph Bergmann, *Dataset: An IoT-Enriched Event Log for
Process Mining in Smart Factories*, University of Trier, figshare, version 6,
[doi:10.6084/m9.figshare.20130794](https://doi.org/10.6084/m9.figshare.20130794). The
licence file in it is CC BY 4.0, so the derived files are committed, with credit in
[the folder's README](https://github.com/taktsim/taktsim/tree/main/benchmarks/reality-check/model-factory/README.md).

Of the log's 301 jobs, the check uses four runs of about an hour and a half, each with 32
to 37 jobs of nine kinds. They were chosen for their length and number of jobs, before
the model was built:

| Run | Start | Jobs | Reached the last station |
| --- | --- | --- | --- |
| `fit-1` | 25 June 2021, 14:24 | 32 | 25 |
| `fit-2` | 30 June 2021, 15:25 | 34 | 28 |
| `test-1` | 1 July 2021, 10:20 | 35 | 26 |
| `test-2` | 1 July 2021, 18:48 | 37 | 17 |

## 2. The model

```text
jobs (order list) → infeed ─┬→ lift → oven-1 → table-1 → mill-1 → sorter-1 ─┬→ punch-1 ─┬→ out → review
                            │              ↑                                └───────────┤
                            │              └──────── across ←─┐                         │
                            └→ oven-2 → table-2 → mill-2 → sorter-2 ─┬→ drill-2 ────────┤
                                                                     └──────────────────┘
```

A job waits in a rack until a gripper takes it out, one at a time (`infeed`). Its kind
then decides its way: down the left line, down the right one, or down both. Each kind
has its own time at each station, taken from the two fitted runs. The order list holds
the jobs as the log has them, by the minute.

Each run was simulated 100 times (seeds 1 to 100).

## 3. When each job is finished

For each job that reached the last station (`review`), the model's mean time of arrival
there against the log's:

| Run | Jobs compared | Time from release, factory | Time from release, model | Typical error (median) | Within 5 minutes |
| --- | --- | --- | --- | --- | --- |
| `fit-1` | 25 | 16.9 min | 11.9 min | 2.8 min | 18 |
| `fit-2` | 28 | 15.9 min | 15.8 min | 2.9 min | 26 |
| `test-1` | 26 | 15.1 min | 11.6 min | 3.2 min | 18 |
| `test-2` | 17 | 14.2 min | 14.2 min | 1.6 min | 17 |

- **The queue is what the model gets right.** Jobs arrive up to nine at a time and wait
  for the one gripper at the rack. The wait and being taken out are more than half of a
  job's time on the two runs not fitted on, and they follow from the order list.
- **On two of the four runs the model is too fast**, by 3.5 minutes a job in `test-1`
  and 5.0 in `fit-1`, where one job was 23 minutes later than the model says. The
  cause that seemed likely was a second gripper that serves several places of both lines
  and moved parts for about half of each run. taktsim 0.3 could not describe one gripper
  shared by several places, so in the model each of its moves had a gripper of its own and
  never waited. [Section 6](#6-again-with-one-gripper-for-several-places) tries it with one.
- **Only jobs that arrived are counted.** Nothing is said here about the others. For a few
  late jobs the model's mean is over the simulated runs in which they arrived before the
  end.

These were compared by hand, from the run's JSON document and the `jobs-*.csv` files. Since v0.6
`compare` checks the times of orders itself: [section 7](#7-again-with-compare).

## 4. What `compare` says

It checks the jobs per hour at the last station, within 15 %, and the share of time five
stations were working, within 5 percentage points. Model / factory:

| Run | Jobs an hour | `infeed` | `oven-1` | `mill-1` | `oven-2` | `mill-2` |
| --- | --- | --- | --- | --- | --- | --- |
| `fit-1` | 19.3 / 15.2 | 79 / 69 % | 26 / 27 % | 9 / 8 % | 12 / 8 % | 6 / 5 % |
| `fit-2` | 19.4 / 17.1 | 83 / 80 % | 29 / 24 % | 10 / 10 % | 12 / 11 % | 6 / 5 % |
| `test-1` | 19.4 / 15.9 | 85 / 91 % | 25 / 19 % | 10 / 8 % | 13 / 9 % | 6 / 6 % |
| `test-2` | 22.6 / 11.1 | 96 / 93 % | 29 / 17 % | 11 / 8 % | 15 / 21 % | 7 / 7 % |

- It finds the model **wrong on jobs per hour** in `fit-1` and `test-2`, and it is right:
  the jobs that never arrived are missing from the factory's count.
- It shows the two mills' shares **within 5 points** in every run.
- For the rest it **cannot tell**: one run of an hour and a half is too little data. That
  includes gaps that look large, such as `oven-1` in `test-2`. No value is called right
  that is not shown to be.

## 5. What the model could not say

| Gap | Effect here | Where it stands |
| --- | --- | --- |
| Jobs that fail or are given up at any station | The model finishes 13 to 104 % more jobs an hour | An Inspection can scrap a share of the parts at one place. A share fitted on the first two runs would still have missed `test-2`, where more than half were lost |
| One gripper that serves several places | Small here: [section 6](#6-again-with-one-gripper-for-several-places) | Possible since v0.5, with `Equipment` |
| The time of an order as a check in `compare` | Compared by hand | Possible since v0.6: [section 7](#7-again-with-compare) |

What this check does not show: that taktsim predicts a full-size plant. The factory is a
teaching model, the runs are short, and there are two of them to check against.

## 6. Again, with one gripper for several places

Added for v0.5, which can say that stations share a gripper. The four model files now have one
`Equipment` with a `count` of 1 that `lift`, `across` and `out` use. Nothing else changed, and
nothing was fitted again. With `--set components.gripper.count=3` each has its own, as before,
and the numbers of section 3 come out again. Seeds 1 to 100, as there:

| Run | Time from release, factory | Model, a gripper for each move | Model, one gripper | Typical error, before → now | Within 5 minutes, before → now |
| --- | --- | --- | --- | --- | --- |
| `fit-1` | 16.9 min | 11.9 min | 12.1 min | 2.8 → 2.4 min | 18 → 18 of 25 |
| `fit-2` | 15.9 min | 15.8 min | 16.0 min | 2.9 → 2.9 min | 26 → 25 of 28 |
| `test-1` | 15.1 min | 11.6 min | 11.8 min | 3.2 → 3.0 min | 18 → 19 of 26 |
| `test-2` | 14.2 min | 14.2 min | 14.4 min | 1.6 → 1.6 min | 17 → 17 of 17 |

- **The shared gripper is not why the model is too fast.** It makes a job 0.2 minutes slower,
  where 3.5 and 5.0 are missing. Section 3 named it as the likely cause, and that was wrong.
- **In the model the gripper is less busy than in the factory:** 33 to 38 % of the time, against
  about half. The model has only the three moves the log shows for every job. Trips without a
  part, and moves for jobs that were later given up, are not in it.
- The jobs per hour stay as they were, to within 0.05, because the rack in front limits them.

## 7. Again, with `compare`

Added for v0.6, which checks when each order was finished against a plant's list. The list is
`finished-<run>.csv`, the times of `jobs-<run>.csv` in the form `compare` reads, and
`factory-orders.checks.yaml` asks for each job to within 5 minutes. Models and seeds are those of
section 6, and nothing was fitted again:

| Run | Jobs compared | Typical error | Within 5 minutes | Matches | Can't tell yet | Doesn't match | Couldn't check |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `fit-1` | 25 | 2.4 min | 18 | 5 | 15 | 5 | 0 |
| `fit-2` | 28 | 2.9 min | 25 | 1 | 27 | 0 | 0 |
| `test-1` | 26 | 3.0 min | 19 | 3 | 22 | 0 | 1 |
| `test-2` | 17 | 1.6 min | 17 | 2 | 15 | 0 | 0 |

- **The errors are those found by hand** in section 6, job for job.
- **Five jobs of `fit-1` are found wrong.** The factory finished them 14 to 23 minutes later
  than the model does. That is more than chance and 5 minutes explain.
- **For most jobs it can't tell.** From one simulated run to the next, a job's time moves by
  more than 5 minutes, so one real day cannot show that the model is within 5 minutes. More
  data would not help: a job is finished once.
- **One job of `test-1` is not checked.** Only 28 of the 100 simulated runs finish it before the
  end, so the model has no fair time for it, and the comparison does not pass.
- **Jobs that never arrived are named, not judged:** 7, 6, 9 and 20 of them. In the model they
  arrive, as section 3 says.
