# ADR-0078: `view --fit` shows how well a line fits measured data

- Status: accepted (2027-01-02, PR #385)
- Changes: ADR-0063 §2 and §6, ADR-0072 §2 and §3, ADR-0019 §7; spec §14

## Context

`calibrate` and `compare` say for each value how far the model is from the plant (ADR-0073,
ADR-0036). That is a list of names such as `state_shares(weld)`. Who knows the plant thinks in
stations: is the welder right, and which one is not? M50 puts the values where the stations are.

## Decision

### 1. The document is given to `view`

```sh
taktsim calibrate line.yaml week.csv --checks line.checks.yaml --out line.fitted.yaml --format json > fit.json
taktsim view line.fitted.yaml --fit fit.json
```

`--fit <file>` takes what `calibrate` or `compare` prints with `--format json`: a document of
`taktsim-calibration/1` or `taktsim-comparison/2`, whatever its verdict. It works with `--set`,
`--run` and `--save`. The file is read once, when `view` starts. It may be UTF-8, or UTF-16 with its
mark, as Windows PowerShell 5.1 writes what a program prints.

| Error | Exit | When |
| --- | --- | --- |
| `view.fit_io` | 7 | the file cannot be read |
| `view.fit_format` | 1 | it is no such document; `found` names the first thing that is not as the format has it |
| `view.fit_not_judged` | 1 | a `calibrate` that ended before it judged a model, so there are no values |
| `view.fit_of_another_model` | 1 | it is about another line |

### 2. It must be about the line that is shown

The document names the system it is about, by the system hash (ADR-0020 §8). `view` starts only if
the line has the same one. The hash leaves out what makes another run of the same line: the whole
`experiment`, with its seeds, start, horizon and warm-up, and `observe`, `orders`, `exceptions`,
`fill` and `recorded`. So the values always belong to the line that is shown, but perhaps to another
run of it, and the page says that they are not from the run shown. After an edit that changes the
line, the page no longer shows the values and says why; when the edit is taken back they return.

### 3. What the page shows

The page calculates and judges nothing (ADR-0061): each value, interval, gap, threshold and verdict
is the document's.

- **The whole line:** the verdict in a sentence, with the values that stopped at the limit of
  `within` if the fit was rejected, then every value with both numbers, those that do
  not match first. After a fit, the periods kept back come first and open, and those it was fitted to
  are folded up, as they prove little. The title of each list says the first and the last day of its
  periods, so that the documents of two weeks are told apart.
- **A station, or any other component:** its own values with the simulated and the measured one, the
  gap, and how large it may be. One without a measured value says so.
- **The drawing:** `≠` beside the name of a component with a value that does not match, also from far
  away. The sign says it, not a colour; `signal` stays for what is broken down.
- **Beside the values:** that the simulated one is the average of many runs and not of the run shown,
  what the document warns of, how many faults in the data only the plant can judge, and the version of
  taktsim that judged if it is another.

A verdict that the page does not know is shown as not checked, and a reason with the document's own
word.

### 4. How it gets there

As frame 10 of the recording (ADR-0063 §2), without the numbers of single runs and periods. A saved
page holds it as well, and `--save` then says that the file also holds what was measured.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| a file | `calibrate --view`, as `explain` has | a fit takes minutes to hours and is looked at later and more than once; `--view` can be added |
| a file | the id of the stored experiment | the store has the runs, not the data or the verdict |
| `calibrate`'s and `compare`'s documents | the certificate | it has no value of a station |
| the same system hash | a warning beside another line | a value would stand beside a station that it is not about |
| a file read once | following it | a new fit writes a new model file too, so `view` starts again anyway |
| the document | comparing with the data in `view` | it would need the data, the checks and many runs; the page would judge |

Left out: what a fitted value was before. It is in the text of `calibrate`, and not every one belongs
to one station.

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `--fit`, that it takes these two documents, and the four error names | a breaking change for scripts and agents |
| That the line must be the same | nothing: allowing more later breaks nobody |
| The frame, and what the page shows | nothing outside the program: both are internal |
