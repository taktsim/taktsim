# Two plants' stops, by reason

Two models whose stations have several kinds of stop, fitted on public logs of stops and
compared with later weeks of the same logs by `taktsim compare`. The report is
[docs/reality-check-v0.5.md](../../../docs/reality-check-v0.5.md).

## The data, and their licence

`packaging-test.csv` is derived from:

> Diego Tosato, Enrico Convento, Chiara Masiero, Gian Antonio Susto and Alessandro Beghi,
> *Packaging Industry Anomaly DEtection (PIADE) Dataset*, Zenodo,
> <https://doi.org/10.5281/zenodo.7071747>.

`brick-test.csv` is derived from:

> Panos Ntoas and Andreas Kyprianou, *Overall Equipment Effectiveness and
> Downtime datasets in Heavy Clay production line*, University of Cyprus,
> Zenodo, version 2 (2026), <https://doi.org/10.5281/zenodo.24553268>.

Both originals are licensed under
[Creative Commons Attribution 4.0 International (CC BY 4.0)](https://creativecommons.org/licenses/by/4.0/),
and so are the derived files here. The authors give no warranty, and they do not endorse
taktsim.

**What was changed.** `make_stops.py` here wrote one row for each stop: its start, the
machine, the reason as the log has it, and its length in seconds.

- **Packaging.** Only machine `s_2`, weeks 53 to 62 of its log. The log has a new row
  whenever a counter is read, so rows of one alarm less than a second apart became one stop.
  The hours in which the machine waited, was off or was in scheduled downtime were cut out,
  and the rest moved together on a clock that starts on 4 January 2021: the times in the file
  are not those of the plant.
- **Brick.** 10 November to 12 December 2025, five weeks. Product codes, locations, remarks and
  whether a stop was planned were left out.

| Original file | SHA-256, as downloaded on 2026-12-25 |
| --- | --- |
| `raw_data.csv` (packaging) | `b52561a399d714aa3b084520d6bf86d66c1d2f010fc8cbe1d85b2332806fcb72` |
| `DowntimeDataset.csv` (brick) | `4664bc533007cf3058759da9540b80280f681a4c71f75c703b8e7385c208950e` |
| `baseline_daily_with_definitions.csv` (brick) | `77f3258be48a9f7ed79be56b12afaa0d5c14aa5a35b85f8783d948e069bd3f24` |

## Run it

```sh
taktsim run packaging.yaml --seed 1..100 --no-traces
taktsim compare <experiment id> packaging-test.csv --checks packaging.checks.yaml
taktsim run brick.yaml --seed 1..100 --no-traces
taktsim compare <experiment id> brick-test.csv --checks brick.checks.yaml
```

The second comparison exits with code 5: the report says why. To fit the kinds of stop again
and rebuild the lists from the authors' files, put those in a folder of their own, outside
this repository, and run from anywhere else:

```sh
python3 -I make_stops.py packaging raw_data.csv 43 52
python3 -I make_stops.py packaging raw_data.csv 53 62 packaging-test.csv
python3 -I make_stops.py brick DowntimeDataset.csv baseline_daily_with_definitions.csv 2025-09-22 2025-11-07
python3 -I make_stops.py brick DowntimeDataset.csv baseline_daily_with_definitions.csv 2025-11-10 2025-12-12 brick-test.csv
```

This prints what section 3 of the report says of all five packaging machines:

```sh
python3 -I make_stops.py survey raw_data.csv
```

`crates/taktsim-cli/tests/reality_check.rs` checks that both models validate and that
`compare` reads both lists.
