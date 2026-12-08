# taktsim-adapters

**An internal part of taktsim.** Use the `taktsim` command (crate
[`taktsim-cli`](https://crates.io/crates/taktsim-cli)); this crate's API may
change in any release before 1.0.

Data adapters for taktsim, each behind a Cargo feature. With the feature `csv`:
read a CSV of measured observations from a production line (timestamp, entity,
signal, value, unit) into one typed table, with every malformed field reported
by row and column.

Part of [taktsim](https://github.com/taktsim/taktsim), discrete-event simulation
of production lines, with models as text files. `taktsim compare` (crate
`taktsim-cli`) uses it to check a model against a line's data. The
project's README shows a 30-second example.

Licensed under MIT or Apache-2.0, at your option.
