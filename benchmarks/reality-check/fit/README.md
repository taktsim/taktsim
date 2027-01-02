# Two public logs, fitted by `calibrate`

The two plants of [`../stops/`](../stops/README.md), whose numbers were fitted by hand for v0.5,
fitted here by `taktsim calibrate` on the same weeks and judged on the same later ones, but for
what is said below. The report is
[docs/reality-check-v0.6.md](../../../docs/reality-check-v0.6.md).

## The data, and their licence

`packaging-weeks.csv` and `brick-weeks.csv` are derived from the same two datasets as the lists in
[`../stops/`](../stops/README.md), by the same script, over more weeks. Authors, links, what was
changed and the hashes of the originals are there. Both originals are licensed under
[Creative Commons Attribution 4.0 International (CC BY 4.0)](https://creativecommons.org/licenses/by/4.0/),
and so are the derived files here. The authors give no warranty, and they do not endorse taktsim.

- **Packaging:** weeks 43 to 62 of machine `s_2`, as 20 stretches of 40 hours of work and stops.
  10 are fitted and 10 held out.
- **Brick:** 22 September to 12 December 2025, twelve weeks. The two with a holiday are left out.
  5 are fitted and the last 5 held out.

## Run it

```sh
taktsim calibrate packaging.yaml packaging-weeks.csv --checks packaging.checks.yaml \
  --seed 1..20 --max-runs 5000 --max-seconds 600 --out packaging.fitted.yaml
taktsim calibrate brick.yaml brick-weeks.csv --checks brick.checks.yaml \
  --seed 1..20 --max-runs 5000 --max-seconds 3600 --out brick.fitted.yaml
```

On four cores the first takes half a minute and the second about a quarter of an hour: the brick
plant makes some 200,000 pieces a week, and each is simulated. The second exits with code 5: the
report says why.

To rebuild the lists from the authors' files, put those in a folder of their own, outside this
repository, and run the script of `../stops/` from anywhere else:

```sh
python3 -I make_stops.py packaging raw_data.csv 43 62 packaging-weeks.csv
python3 -I make_stops.py brick DowntimeDataset.csv baseline_daily_with_definitions.csv 2025-09-22 2025-12-12 brick-weeks.csv
```

`crates/taktsim-cli/tests/reality_check.rs` fits the packaging machine with fewer seeds, and checks
that the files of both are usable.
