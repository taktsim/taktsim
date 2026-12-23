"""ADR-0043's simulation: the width of `compare`'s interval over shifts.

ADR-0042 §2 judges a value over m shifts with both spreads: SE² = (1 + 1/n) s²_x̄ + c,
c = (s²_e − (1 + 1/n) s²_r) / cols when positive, on Satterthwaite's ν, the half-width
never below ADR-0037 §10's (``old``). Issue #142: c is a small difference of two large
mean squares whenever the plant varies about as the model does, so Satterthwaite's ν
falls to 1 or 2 and t(ν) to about 90 at the 99.6 % level. The interval is then many
times wider than needed exactly when the model is right. It shows most when a run's
mean over the shifts varies less than s²_r / cols, as it does when neighbouring shifts
are negatively correlated: on the packing line of ``packing_line.yaml`` a share's
half-width was 1.03 against a replication interval of 0.007, with ν = 1. ADR-0042's tests counted false calls only, which a wide
interval never makes.

This file fixes, before any run, the candidates, the cells and the rule that chooses
among them. It reuses ADR-0042's setting and code (``../adr-0042/simulate.py``): a
replication gives xᵢⱼ = μⱼ + aᵢ + uᵢⱼ (run effect aᵢ with sd ``run_sd``, uᵢⱼ an AR(1)
series of unit variance and lag-1 correlation ``rho``), the plant one more run plus its
own extra variation dⱼ (sd ``delta``, lag-1 correlation ``rho_d``). Rerun with
``python3 -I simulate.py choose --line <the_line.py's runs> --packing <packing runs>``.

**Columns.** As ADR-0042: single shifts up to 16, ⌈√m⌉ batches of consecutive shifts
from 17 (cuts at k·m/b, a half to even); ``cols`` is their number, s²_e, s²_r computed
over them; s²_x̄ is the variance of the replications' means over all m shifts.

**The candidates** (for a model that is not constant, n ≥ 2, m ≥ 2; a constant model,
n = 1 and m = 1 keep ADR-0042's rules and are not in question):

- ``A42``: ADR-0042 as it is.
- ``G10``, ``G25``: A42 used only when the F test on the spread ratio passes at
  one-sided level 10 % or 25 %: q² = s²_e / ((1 + 1/n) s²_r) above
  F⁻¹(1 − γ; cols − 1, (n − 1)(cols − 1)); otherwise ``old``.
- ``Fn``: A42 with ν at least n − 1. ``Fc``: A42 with ν at least cols − 1.
- ``D``: per-column differences dⱼ = yⱼ − x̄·ⱼ (the plant's column less the
  replications' mean column): SE² = s²_d / cols on cols − 1 degrees of freedom, the
  half-width never below ``old``. Var(dⱼ) = σ²_δ + σ²_u (1 + 1/n) holds both spreads
  without a subtraction. **Its blind spot, stated:** the plant's run effect a₀ and the
  replications' mean effect ā are the same in every column, so s²_d does not see them,
  while Var(D) = (1 + 1/n) σ²_a + (σ²_δ + (1 + 1/n) σ²_u) / m for independent columns.
  The run part enters only through the floor, ``old``, whose s²_x̄ holds σ²_a + σ²_u/m:
  the larger of the two can fall short of their sum when both parts matter, by at most
  a factor √2 in SE.
- ``Dr``: D with the run part added: SE² = s²_d / cols + (1 + 1/n) max(0, s²_x̄ −
  s²_r / cols), on cols − 1 degrees of freedom, never below ``old``.

**The cells** (n = 10, 4,000 cases each, threshold 0, k = 1 at 5 % unless stated, a
seed per cell from 48,000 on):

- the grid: m ∈ {9, 29} × ρ ∈ {−0.5, 0, 0.5} × run_sd ∈ {0, 0.3}, each with the plant
  as the model and with δ ∈ {1, 3.5} × ρ_d ∈ {0, 0.5, 0.8} (84 cells). ρ = −0.5 is the
  low-ν case (a run's mean over the shifts varies by a third of s²_r / m); run_sd = 0.3
  puts a run effect about as large as the shifts' share of a mean at m = 9;
- power (from 49,000): ADR-0042's four cells, the plant as the model (ρ = 0, run_sd 0)
  with its mean moved by Δ: m = 9 at 5 %/9 with Δ = 2.0 and 3.0, m = 29 at 1 % with
  Δ = 0.4 and 0.6;
- the two-shift line: the_line.py's 100 cases of
  `calendar_periods_find_a_wrong_cycle_time` (the runs of ADR-0042, unchanged);
- the packing line: packing_line.py's 50 cases (the plant as the model).

**Width.** In a cell where the plant is the model, ``old`` is a correct interval
(ADR-0037 §10), so each case's half-width over ``old`` (at least 1, by the floor) says
how much wider than needed the candidate is. The ratio's median and 95th percentile
are taken per cell, and on the packing line per value.

**The rule.** A candidate is eligible when all of these hold:

1. false calls at most 7 % in every grid cell with independent extra variation
   (ρ_d = 0) or none (the asserted limit, kept);
2. width: in every grid cell where the plant is the model, and for every value of the
   packing line, the median ratio at most 1.5 and the 95th percentile at most 3.0;
3. campaigns as stated: in ADR-0042's own cells (ρ ∈ {0, 0.5}, run_sd 0), false calls
   with extra variation correlated 0.5 at most the rate ``error_rate.assumes`` states
   plus one point: 22 % at m = 9, 7.4 % at m = 29 (+1 for sampling, 4,000 cases);
4. power at most 10 points below ``old``'s in every power cell;
5. the two-shift line's wrong cycle time found in at least 90 of 100.

Among the eligible, the lowest worst false-call rate over the grid's cells with extra
variation correlated 0.5; within one point of it, the higher mean power; then the
lower largest 95th-percentile width ratio. If none is eligible, none is chosen and the
table goes to the review as a trade-off.

**Added after the choice** (``table``, which chooses nothing): the error rates that
``error_rate.assumes`` states, under ``A42`` and the chosen ``Fc``, in ADR-0042 §2's
cells and the low-ν case beside them: n ∈ {10, 30}; m ∈ {2, 3, 4, 5} with ρ ∈ {−0.5,
0, 0.8} and the plant as the model, or δ = 3.5 with ρ_d ∈ {0, 0.5}; m ∈ {9, 29} with
ρ ∈ {−0.5, 0, 0.5} and the plant as the model, or δ ∈ {1, 3.5} with ρ_d ∈ {0, 0.5,
0.8}; 4,000 cases a cell, seeds from 50,000.

**The stated rates** (``rates``, added for issue #143; it chooses nothing). The table
above has few shift counts and values of δ, and most rates peak between them. A scan of
m from 2 to 60, n ∈ {10, 30} and δ from 1 to 20 (from 0.4 where a rate peaks near 1)
found the worst cell of each rate that ``error_rate.assumes`` states; ``RATES`` lists
those cells, and this runs them again, 20,000 cases a cell, seeds from 51,000. A
constant model is ADR-0042 §4's.
"""

from __future__ import annotations

import argparse
import math
import random
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "adr-0042"))
import simulate as a42

ALPHA = a42.ALPHA
RULES = ("old", "A42", "G10", "G25", "Fn", "Fc", "D", "Dr")
GATES = {"G10": 0.10, "G25": 0.25}
INDEPENDENT_LIMIT = 0.07
MEDIAN_WIDTH = 1.5
P95_WIDTH = 3.0
CAMPAIGNS = {9: 0.22 + 0.01, 29: 0.074 + 0.01}
POWER_LOSS = 0.10
LINE_FOUND = 90


def _columns(x: list[list[float]], y: list[float]) -> a42.Spreads:
    """The spreads over ADR-0042's columns: shifts up to 16, batches from 17."""
    if len(y) <= 16:
        return a42.spreads(x, y)
    return a42.spreads(*a42.batched(x, y))


def judge(x: list[list[float]], y: list[float], rule: str, level: float) -> a42.Verdict:
    """One comparison under a candidate, at two-sided level `level`."""
    n, m = len(x), len(y)
    if rule in ("old", "A42") or m < 2 or n < 2 or all(r == x[0] for r in x):
        # A42's own code: B5 is "single shifts to 16, batches from 17" (ADR-0042).
        return a42.judge(x, y, "old" if rule == "old" else "B5", level)
    p = 1.0 - level / 2.0
    gap = sum(y) / m - sum(sum(r) / m for r in x) / n
    shifts = a42.spreads(x, y)
    inflate = 1.0 + 1.0 / n
    old = a42.t_quantile(p, n - 1) * math.sqrt(shifts.sxb2 * inflate)
    used = _columns(x, y)
    cols = used.columns
    if rule in ("D", "Dr"):
        se2 = used.se2 / cols
        if rule == "Dr":
            se2 += inflate * max(0.0, shifts.sxb2 - used.sr2 / cols)
        h = max(a42.t_quantile(p, cols - 1) * math.sqrt(se2), old)
        return a42.Verdict(abs(gap) > h, h)
    c = (used.se2 - inflate * used.sr2) / cols
    if rule in GATES:
        q2 = used.se2 / (inflate * used.sr2) if used.sr2 > 0.0 else math.inf
        cut = a42.f_quantile(1.0 - GATES[rule], cols - 1, (n - 1) * (cols - 1))
        if q2 <= cut:
            return a42.Verdict(abs(gap) > old, old)
    if c <= 0.0:
        return a42.Verdict(abs(gap) > old, old)
    nu = a42._satterthwaite(n, used, c)
    if rule == "Fn":
        nu = max(nu, n - 1)
    elif rule == "Fc":
        nu = max(nu, cols - 1)
    h = max(a42.t_quantile(p, nu) * math.sqrt(inflate * shifts.sxb2 + c), old)
    return a42.Verdict(abs(gap) > h, h)


def _quantile(values: list[float], q: float) -> float:
    s = sorted(values)
    return s[min(len(s) - 1, math.floor(q * len(s)))]


def _cell(
    args: tuple[a42.Case, int, int, float],
) -> dict[str, tuple[float, float, float]]:
    """Each rule's false-call (or power) rate and width ratios: median, 95th pct."""
    case, cases, seed, level = args
    rng = random.Random(seed)
    fails = dict.fromkeys(RULES, 0)
    ratios: dict[str, list[float]] = {r: [] for r in RULES}
    for _ in range(cases):
        x, y = a42.draw(rng, case)
        old = judge(x, y, "old", level).half_width
        for r in RULES:
            v = judge(x, y, r, level)
            fails[r] += v.failed
            ratios[r].append(v.half_width / old if old > 0.0 else 1.0)
    return {
        r: (fails[r] / cases, _quantile(ratios[r], 0.5), _quantile(ratios[r], 0.95))
        for r in RULES
    }


def _label(c: a42.Case) -> str:
    plant = "the model" if not c.delta else f"δ={c.delta} ρ_d={c.rho_d}"
    if c.shift:
        plant = f"the model moved by {c.shift}"
    return f"m={c.m:2d} ρ={c.rho:4.1f} run_sd={c.run_sd} plant: {plant:15s}"


def grid() -> list[a42.Case]:
    """The grid of the docstring, in its order."""
    cells = []
    for m in (9, 29):
        for rho in (-0.5, 0.0, 0.5):
            for run_sd in (0.0, 0.3):
                cells.append(a42.Case(10, m, rho, run_sd))
                for delta in (1.0, 3.5):
                    for rho_d in (0.0, 0.5, 0.8):
                        cells.append(a42.Case(10, m, rho, run_sd, delta, rho_d))
    return cells


def _run(cells, cases, base, workers, levels):
    jobs = [(c, cases, base + i, lv) for i, (c, lv) in enumerate(zip(cells, levels))]
    with ProcessPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(_cell, jobs))
    for c, res in zip(cells, results, strict=True):
        text = "  ".join(
            f"{r} {res[r][0] * 100:5.1f} % ×{res[r][1]:.2f}/{res[r][2]:.2f}"
            for r in RULES
        )
        print(f"{_label(c)}  {text}", flush=True)
    return results


def _line(directory: str | None) -> dict[str, int]:
    if directory is None:
        return {}
    sys.path.insert(0, str(HERE.parent / "adr-0042"))
    import the_line

    the_line.sim = SimpleNamespace(judge=judge, ALPHA=ALPHA)
    return the_line.found(directory, RULES)


def _packing(directory: str | None) -> dict[str, tuple[float, float]]:
    if directory is None:
        return {}
    sys.path.insert(0, str(HERE))
    import packing_line

    return packing_line.widths(directory, RULES, judge)


def choose(cases: int, workers: int, line: str | None, packing: str | None) -> None:
    """The cells and the choice, by the rule of the docstring."""
    cells = grid()
    print("# the grid: false-call rate, width ratio median/95th percentile")
    results = _run(cells, cases, 48_000, workers, [ALPHA] * len(cells))
    power_cells = [a42.Case(10, m, shift=d) for m, _, d in a42.POWER]
    print("# power")
    power = _run(power_cells, cases, 49_000, workers, [lv for _, lv, _ in a42.POWER])
    found = _line(line)
    widths = _packing(packing)
    if found:
        print("# the two-shift line: wrong cycle time found, of 100")
        print("  ".join(f"{r} {found[r]}" for r in RULES))
    if widths:
        print("# the packing line: worst value's width ratio median/95th percentile")
        print("  ".join(f"{r} ×{widths[r][0]:.2f}/{widths[r][1]:.2f}" for r in RULES))
    print("# the choice")
    pairs = list(zip(cells, results, strict=True))
    eligible = []
    for r in RULES[1:]:
        independent = max(res[r][0] for c, res in pairs if c.rho_d == 0.0)
        model = [res[r] for c, res in pairs if not c.delta]
        median = max(w[1] for w in model)
        p95 = max(w[2] for w in model)
        if widths:
            median = max(median, widths[r][0])
            p95 = max(p95, widths[r][1])
        stated = all(
            res[r][0] <= CAMPAIGNS[c.m]
            for c, res in pairs
            if c.rho_d == 0.5 and c.delta and c.rho >= 0.0 and not c.run_sd
        )
        campaigns = max(res[r][0] for c, res in pairs if c.rho_d == 0.5 and c.delta)
        loss = max(p["old"][0] - p[r][0] for p in power)
        mean_power = sum(p[r][0] for p in power) / len(power)
        ok = (
            independent <= INDEPENDENT_LIMIT
            and median <= MEDIAN_WIDTH
            and p95 <= P95_WIDTH
            and stated
            and loss <= POWER_LOSS
            and found.get(r, LINE_FOUND) >= LINE_FOUND
        )
        print(
            f"{r}: worst independent {independent * 100:.1f} %, width ×{median:.2f}/"
            f"{p95:.2f}, campaigns as stated {'yes' if stated else 'no'} (worst at 0.5 "
            f"{campaigns * 100:.1f} %), worst power loss {loss * 100:.1f} points, mean "
            f"power {mean_power * 100:.1f} %, line {found.get(r, '-')} of 100: "
            f"{'eligible' if ok else 'not eligible'}"
        )
        if ok:
            eligible.append((campaigns, -mean_power, p95, r))
    if not eligible:
        print("chosen: none meets the bounds")
        return
    best = min(e[0] for e in eligible)
    near = [e for e in eligible if e[0] <= best + 0.01]
    print(f"chosen: {min(near, key=lambda e: (e[1], e[2]))[3]}")


TABLE_RULES = ("old", "A42", "Fc")


def _table_cell(args: tuple[a42.Case, int, int]) -> dict[str, float]:
    case, cases, seed = args
    rng = random.Random(seed)
    fails = dict.fromkeys(TABLE_RULES, 0)
    for _ in range(cases):
        x, y = a42.draw(rng, case)
        for r in TABLE_RULES:
            fails[r] += judge(x, y, r, ALPHA).failed
    return {r: fails[r] / cases for r in TABLE_RULES}


def table(cases: int, workers: int) -> None:
    """The error rates that ``error_rate.assumes`` states, after the choice."""
    cells = []
    for n in (10, 30):
        for m in (2, 3, 4, 5):
            for rho in (-0.5, 0.0, 0.8):
                cells.append(a42.Case(n, m, rho))
                cells += [a42.Case(n, m, rho, 0.0, 3.5, rho_d) for rho_d in (0.0, 0.5)]
        for m in (9, 29):
            for rho in (-0.5, 0.0, 0.5):
                cells.append(a42.Case(n, m, rho))
                for delta in (1.0, 3.5):
                    for rho_d in (0.0, 0.5, 0.8):
                        cells.append(a42.Case(n, m, rho, 0.0, delta, rho_d))
    _table(cells, cases, 50_000, workers)


# (n, m, ρ, δ, ρ_d): the worst cells of the scan, by the columns of ADR-0043's table.
RATES = {
    "extra variation independent": (
        (30, 2, 0.0, 2.25, 0.0),
        (30, 3, 0.0, 1.5, 0.0),
        (30, 4, 0.0, 2.0, 0.0),
        (30, 25, 0.0, 2.0, 0.0),
    ),
    "extra variation correlated 0.5": (
        (30, 2, -0.5, 2.25, 0.5),
        (30, 3, -0.5, 1.5, 0.5),
        (30, 16, -0.5, 8.0, 0.5),
        (30, 17, -0.5, 1.0, 0.5),
    ),
    "extra variation correlated 0.8": (
        (30, 2, -0.5, 2.75, 0.8),
        (30, 3, -0.5, 2.75, 0.8),
        (30, 16, 0.0, 20.0, 0.8),
        (10, 17, -0.5, 5.0, 0.8),
    ),
    "the model's shifts offsetting (-0.5)": (
        (30, 2, -0.5, 2.25, 0.0),
        (30, 3, -0.5, 1.5, 0.0),
        (30, 4, -0.5, 1.5, 0.0),
        (30, 17, -0.5, 1.0, 0.0),
    ),
    "the model's shifts offsetting (-0.8)": (
        (30, 2, -0.8, 1.5, 0.0),
        (30, 3, -0.8, 1.5, 0.0),
        (30, 4, -0.8, 1.0, 0.0),
        (30, 17, -0.8, 0.75, 0.0),
    ),
}


def rates(cases: int, workers: int) -> None:
    """The worst cells behind the rates that ``error_rate.assumes`` states (#143)."""
    base = 51_000
    for title, cells in RATES.items():
        print(f"# {title}")
        found = [a42.Case(n, m, rho, 0.0, d, rho_d) for n, m, rho, d, rho_d in cells]
        _table(found, cases, base, workers)
        base += len(found)
    print("# a constant model, the plant's shifts correlated ρ")
    found = [a42.Case(10, m, r, constant=True) for m in (2, 16, 17) for r in (0.5, 0.8)]
    _table(found, cases, base, workers)


def _table(cells: list[a42.Case], cases: int, base: int, workers: int) -> None:
    jobs = [(c, cases, base + i) for i, c in enumerate(cells)]
    with ProcessPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(_table_cell, jobs))
    for c, res in zip(cells, results, strict=True):
        text = "  ".join(f"{r} {res[r] * 100:5.1f} %" for r in TABLE_RULES)
        print(f"n={c.n:2d} {_label(c)}  {text}", flush=True)


def main() -> None:
    """Run the choice, or one of the tables after it."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("table", choices=("choose", "table", "rates"))
    parser.add_argument("--line", help="the_line.py's directory of runs (ADR-0042)")
    parser.add_argument("--packing", help="packing_line.py's directory of runs")
    parser.add_argument("--cases", type=int, default=4000)
    parser.add_argument("--workers", type=int, default=6)
    args = parser.parse_args()
    if args.table == "table":
        print(f"# table, {args.cases} cases a cell (after the choice)")
        table(args.cases, args.workers)
        return
    if args.table == "rates":
        print(f"# rates, {args.cases} cases a cell (after the choice)")
        rates(args.cases, args.workers)
        return
    print(f"# choose, {args.cases} cases a cell")
    choose(args.cases, args.workers, args.line, args.packing)


if __name__ == "__main__":
    main()
