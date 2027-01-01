# The v0.3 reality check: a model factory's order list

A model of the University of Trier's model factory, fitted on two of its runs and
compared with two others. The report is
[docs/reality-check-v0.3.md](../../../docs/reality-check-v0.3.md).

## The data, and their licence

The files here are derived from:

> Lukas Malburg, Joscha Grüger and Ralph Bergmann, *Dataset: An IoT-Enriched Event Log for
> Process Mining in Smart Factories*, University of Trier, figshare, version 6 (2022),
> <https://doi.org/10.6084/m9.figshare.20130794>.

The original is licensed under
[Creative Commons Attribution 4.0 International (CC BY 4.0)](https://creativecommons.org/licenses/by/4.0/),
and so are the derived files here. The authors give no warranty, and they do not
endorse taktsim.

**What was changed.** `make_model.py` here read `MainProcess.xes` of the authors'
cleaned event log (SHA-256
`d89a1ae01c34512fc38d3022e7a61a35e98456e72e4e68175befcb797bdf5770`) and kept four runs
of the factory. For each it wrote the jobs as an order list, when five stations had a
job and when each job reached the review, as observations. The sensor readings and
everything else in the log were left out. How the script times a visit is in its
docstring.

## The files

One of each for the runs `fit-1` and `fit-2`, which the model is fitted on, and
`test-1` and `test-2`, which it is not:

| File | What it is |
| --- | --- |
| `factory-<run>.yaml` | the model over that run; only the start, the length and the order list differ. Its `gripper` came with v0.5; `--set components.gripper.count=3` gives the model of v0.3 |
| `orders-<run>.csv` | the jobs, with their kind and the minute they were asked for |
| `observed-<run>.csv` | what the log shows, for `compare` |
| `jobs-<run>.csv` | per job, the seconds from the run's start to its release, to the rack being free again and to the review (when it asked for that station; none had to wait there); empty where the job did not get there |
| `finished-<run>.csv` | when each job that reached the review did, from `jobs-<run>.csv`, for `compare` |

And for all four, `factory.checks.yaml` and `factory-orders.checks.yaml`, what `compare`
checks (the stations, and the times of the jobs), and `make_model.py`,
the converter and the fit, Python's standard library only.

## Run it

```sh
taktsim run factory-test-1.yaml --seed 1..100
taktsim compare <experiment id> observed-test-1.csv --checks factory.checks.yaml
taktsim compare <experiment id> finished-test-1.csv --checks factory-orders.checks.yaml
```

The second comparison holds the time of each job against the log. It came with v0.6; before, the
report compared those times by hand, and a test checks that both ways give the same errors.

To rebuild every file from the authors' log, put `MainProcess.xes` in a folder of its
own, outside this repository, and run:

```sh
python3 -I make_model.py MainProcess.xes OUT
```

`crates/taktsim-cli/tests/reality_check.rs` checks that each model validates and that
`compare` reads each run.
