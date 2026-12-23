# The v0.2 reality check: a heavy-clay brick line

A model of a real factory station, fitted on its measured data and compared
with it by `taktsim compare`. The report is
[docs/reality-check-v0.2.md](../../docs/reality-check-v0.2.md).

## The data, and their licence

The observation files here (`fit-weeks.csv`, `test-weeks.csv`,
`after-weeks.csv`) are derived from:

> Panos Ntoas and Andreas Kyprianou, *Overall Equipment Effectiveness and
> Downtime datasets in Heavy Clay production line*, University of Cyprus,
> Zenodo, version 2 (2026), <https://doi.org/10.5281/zenodo.24553268>.

The original is licensed under
[Creative Commons Attribution 4.0 International (CC BY 4.0)](https://creativecommons.org/licenses/by/4.0/),
and so are the derived files here. The authors give no warranty, and they do
not endorse taktsim.

**What was changed.** `make_observations.py` here read the authors' files and
wrote, for each working day, the good pieces and scrapped pieces (total minus
good) as counters read at the shift's start and end, and the state of the
extrusion and cutting station from the stop log, in taktsim's observation
format (`timestamp,entity,signal,value,unit`). The shift ends at 15:30, but at
15:15 on Wednesdays and at 15:00 on Fridays, where the stop log ends on every
such day.
Stop reasons were grouped into five codes (the script's docstring lists them);
reason texts, product codes, stop locations and the OEE columns were left
out. The stretches:

| File | Days | From the authors' files |
| --- | --- | --- |
| `fit-weeks.csv` | 22 September to 7 November 2025, 33 days | `baseline_daily_with_definitions.csv`, `DowntimeDataset.csv` |
| `test-weeks.csv` | 10 November to 18 December 2025, 29 days | the same |
| `after-weeks.csv` | 30 January to 3 April 2026, 43 days, after the plant's improvement cycle | `post_daily_with_definitions.csv`, `DowntimeDataset_afterLSS.csv` |

The authors' files used, with their SHA-256 as downloaded on 2026-12-07:

| File | SHA-256 |
| --- | --- |
| `baseline_daily_with_definitions.csv` | `77f3258be48a9f7ed79be56b12afaa0d5c14aa5a35b85f8783d948e069bd3f24` |
| `DowntimeDataset.csv` | `4664bc533007cf3058759da9540b80280f681a4c71f75c703b8e7385c208950e` |
| `post_daily_with_definitions.csv` | `aef07fed91b3dbb1d39200704ff2edf8414af6cc12bdfe97c46dc668ae87e504` |
| `DowntimeDataset_afterLSS.csv` | `0a0c152992118d31a68fb5e927a44ef98a7736b6bd6a871d0d5eeb16909fba07` |

## The files

| File | What it is |
| --- | --- |
| `heavy_clay.yaml` | the model, run over the held-out weeks (`test-weeks.csv`) |
| `heavy_clay_fit.yaml` | the same model over the weeks it was fitted on |
| `heavy_clay_after.yaml` | the same model over the weeks after the improvement cycle |
| `heavy_clay.checks.yaml` | what `compare` checks, for all three |
| `make_observations.py` | the converter and the fit, Python's standard library only |

## Run it

```sh
taktsim run heavy_clay.yaml --seed 1..30 --no-traces
taktsim compare <experiment id> test-weeks.csv --checks heavy_clay.checks.yaml
```

`--no-traces` saves 1.3 GB here: the line makes about 33,000 pieces a day, and
the trace of one replication over six weeks takes about 45 MB. The comparison
exits with code 5: the report says why.

To rebuild the observations from the authors' files, put them in a folder of
their own, outside this repository, and run from anywhere else:

```sh
python3 -I make_observations.py observations DAILY STOPS 2025-11-10 2025-12-18 test-weeks.csv
python3 -I make_observations.py fit DAILY STOPS 2025-09-22 2025-11-07
```

`crates/taktsim-cli/tests/reality_check.rs` checks that each model validates,
and that `compare` reads each stretch against a short run of its model.
