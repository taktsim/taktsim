# ADR-0043: `compare` over shifts: a floor under the degrees of freedom

- Status: accepted (2026-12-08, PR #146), by review; condensed 2026-12-21
- Amends ADR-0042 §2, which states the whole rule; this record says why the floor is there and
  holds the error rates
- Full text, with the candidates and tests:
  `git show c6c70f4:docs/adr/0043-compare-over-shifts-a-floor-under-the-degrees-of-freedom.md`
- Evidence: `benchmarks/statistics/adr-0043/`

## Context

When the plant varies about as the model does, ADR-0042's c is a small difference of two large
spreads. Satterthwaite's degrees of freedom then fall to 1 or 2, and the interval explodes
exactly when the model is right: a line compared with another run of itself got an interval 27
times too wide (issue #142). A too-wide interval makes no false call, so no test saw it, but it
hides real gaps.

## Decision

1. **ν is never below columns − 1,** the degrees of freedom of the plant's own spread. The rest
   of ADR-0042 §2 stays.
2. **`error_rate.assumes` states the rates below as numbers,** with the case of shifts that offset
   each other within a run, such as work carried from one shift to the next.
3. **A width test:** with the plant as the model, the half-width over
   `prediction_from_simulated`'s is at most 1.5 at the median and 3 at the 95th percentile
   (`both_spreads_stay_narrow_under_the_model`).

## The amended table

False `differs` at a stated 5 %, threshold 0, one value, the worst over n = 10 and 30:

| Compared shifts | Extra variation independent | correlated 0.5 | correlated 0.8 | The model's shifts offsetting (−0.5) |
| --- | --- | --- | --- | --- |
| 2 | up to 13 % | up to 26 % | not measured | up to 18 % |
| 3 | up to 7.4 % | up to 21 % | not measured | up to 8.8 % |
| 4 to 16 | up to 6.2 % | up to 24 % | up to 52 % (at 9) | up to 9 % |
| 17 or more | up to 5.4 % | up to 8.9 % | up to 20 % (at 29) | up to 6.7 % |

Stronger offsetting gives more: 13 % at −0.8 with 9 shifts.

## How the rule was chosen

Seven candidates, with cells and bounds fixed before any run. None met every bound. This one
(Fc) fixes the width, loses less power than ADR-0042's rule in every cell, and pays with up to
9 % false calls where the model's shifts offset each other.

| Rejected | Because |
| --- | --- |
| Using the plant's spread only when an F test passes (G10, G25) | up to 13.8 % false calls, or still too wide |
| ν at least n − 1 (Fn) | campaigns beyond the stated rates |
| Per-shift differences (D, Dr) | about 1.7 times wider on correct models, and the most power lost |

Graybill and Wang's modified large-sample interval (1980) is the known better answer, left for
later.

## Hard to reverse

The floor: every interval over a calendar with c > 0 would change. The rates in `assumes` are
text and can be reworded.
