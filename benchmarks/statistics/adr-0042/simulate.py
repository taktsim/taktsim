"""ADR-0042's simulation: `compare` over shifts, judged with both spreads.

The evidence for ADR-0042's tables, in Python's standard library only, so anyone can
rerun it: ``python3 -I simulate.py all`` (about 20 minutes on six cores), or one of
``choose``, ``limits``, ``constant``, ``warning``. Each cell has its own seed, so the
numbers do not depend on the number of workers.

The setting, ADR-0042 §1. A replication i gives xᵢⱼ = μⱼ + aᵢ + uᵢⱼ over m shifts j,
μⱼ alternating 0 and 0.3 (a shift profile), aᵢ a run effect (sd ``run_sd``), uᵢⱼ an
AR(1) series over the shifts with unit variance and lag-1 correlation ``rho``. The
plant is one more such run, plus its own extra variation dⱼ, an AR(1) series with sd
``delta`` and lag-1 correlation ``rho_d``, independent of the model. With
``constant``, every replication gives μⱼ and the plant is μⱼ + u₀ⱼ + dⱼ. A comparison
fails when |D| > h at threshold 0, k = 1 (α/k = 5 %), so a fail is a false fail: the
plant's expected value is the model's.

The candidates for the plant's extra variance of the mean, fixed before the first run
(ADR-0042 §2, "How the procedure was chosen"):

- ``S``: over single shifts, c = (s²_e − (1 + 1/n) s²_r) / m;
- ``B``: over batch means, b = ⌈√m⌉ batches of consecutive shifts, sizes differing by
  at most one, c_B = (s²_eB − (1 + 1/n) s²_rB) / b;
- ``M``: the larger of c and c_B;
- ``H``: a lag window, Bartlett weights over L = ⌊4 (m/100)^(2/9)⌋ lags (Newey and
  West's rule), on both sides alike: c_H = (e'We − (1 + 1/n) Σᵢ rᵢ'Wrᵢ / (n − 1)) /
  (m tr(CWC)), its parts on (m − 1)/(1 + 2Σw²) and (n − 1)(m − 1)/(1 + 2Σw²) degrees of
  freedom. H was added after a smoke run of ``constant`` (200 cases a cell) showed
  batch means far from 5 % with correlated shifts, and before any run of ``choose``.

Each is used only when positive, and the half-width is never below ADR-0037 §10's
(``old``). For a constant model, ``S`` is s_e / √m on m − 1 degrees of freedom, ``B``
s_eB / √b on b − 1, ``M`` the wider, ``H`` the lag window's measured term. The choice: the lowest worst error rate over the
grid of ``choose``; candidates within one point of it are separated by the narrower
median half-width under the model alone.

**The second choice** (``rechoose --line <dir>``, after the second review of PR #128,
which found that batch means lose much power when c is above zero by chance on few
batches). Fixed in its own change, before any run of ``rechoose``. the_line.py's
prediction of `calendar_periods_find_a_wrong_cycle_time` (100 cases, m = 9) under the
first choice's rules came first: ADR-0037 §10 100, S 96, B 75, M 77 of 100.

- Candidates: ``S``; ``Bstar``, the first choice (B from 5 shifts, M below); ``M``;
  ``V``, S with its c multiplied by 1 + 2ρ̂, ρ̂ the lag-1 autocorrelation of the plant's
  variation beyond the model's over all m shifts, (g1_e − (1 + 1/n) g1_r) /
  (g0_e − (1 + 1/n) g0_r) from the lag-1 and lag-0 autocovariances of eⱼ and of the
  model's interaction residuals, clipped to [0, 1], its spreads' Satterthwaite terms
  scaled alike (for a constant model, ρ̂ is eⱼ's own lag-1 autocorrelation); ``B5``,
  B when there are at least 5 batches (m ≥ 17), S below; ``B5V``, B from 5 batches,
  V below.
- Power: the plant as the model (independent shifts, n = 10) with its mean shifted by
  Δ: m = 9 at α/9 (the wrong-cycle-time test's m and about its k), Δ = 2.0 and 3.0;
  m = 29 at 1 %, Δ = 0.4 and 0.6.
- Bounds: a candidate is eligible when its power is at most 10 points below ADR-0037
  §10's at every power cell, its false calls at most 7 % in every cell of the grid with
  independent extra variation (the asserted limit), and the_line.py predicts at least
  90 of 100 for the wrong-cycle-time test.
- The choice: among the eligible, the lowest worst false-call rate over the grid's
  cells with extra variation correlated 0.5; within one point of it, the higher mean
  power. If none is eligible, none is chosen: the table goes to the review and the
  owner's summary as a trade-off.
"""

from __future__ import annotations

import argparse
import math
import random
from concurrent.futures import ProcessPoolExecutor
from dataclasses import dataclass

ALPHA = 0.05
CANDIDATES = ("old", "S", "B", "M", "H")

# The incomplete beta function, Student's t and Fisher's F, as in Numerical Recipes.


def _beta_fraction(a: float, b: float, x: float) -> float:
    tiny, eps = 1e-300, 3e-16
    qab, qap, qam = a + b, a + 1.0, a - 1.0
    c, d = 1.0, 1.0 - qab * x / qap
    d = 1.0 / (d if abs(d) > tiny else tiny)
    h = d
    for i in range(1, 400):
        m2 = 2 * i
        aa = i * (b - i) * x / ((qam + m2) * (a + m2))
        d = 1.0 + aa * d
        d = 1.0 / (d if abs(d) > tiny else tiny)
        c = 1.0 + aa / c
        c = c if abs(c) > tiny else tiny
        h *= d * c
        aa = -(a + i) * (qab + i) * x / ((a + m2) * (qap + m2))
        d = 1.0 + aa * d
        d = 1.0 / (d if abs(d) > tiny else tiny)
        c = 1.0 + aa / c
        c = c if abs(c) > tiny else tiny
        step = d * c
        h *= step
        if abs(step - 1.0) < eps:
            break
    return h


def incomplete_beta(a: float, b: float, x: float) -> float:
    """The regularized incomplete beta function I_x(a, b)."""
    if x <= 0.0:
        return 0.0
    if x >= 1.0:
        return 1.0
    front = math.exp(
        math.lgamma(a + b)
        - math.lgamma(a)
        - math.lgamma(b)
        + a * math.log(x)
        + b * math.log1p(-x)
    )
    if x < (a + 1.0) / (a + b + 2.0):
        return front * _beta_fraction(a, b, x) / a
    return 1.0 - front * _beta_fraction(b, a, 1.0 - x) / b


def _bisect(cdf_minus_p: object, hi: float) -> float:
    lo = 0.0
    for _ in range(200):
        mid = 0.5 * (lo + hi)
        if cdf_minus_p(mid) < 0.0:
            lo = mid
        else:
            hi = mid
    return 0.5 * (lo + hi)


_T: dict[tuple[float, int], float] = {}
_F: dict[tuple[float, int, int], float] = {}


def t_quantile(p: float, nu: int) -> float:
    """Student's t quantile for p > 0.5."""
    key = (p, nu)
    if key not in _T:

        def f(t: float) -> float:
            return 1.0 - 0.5 * incomplete_beta(nu / 2.0, 0.5, nu / (nu + t * t)) - p

        _T[key] = _bisect(f, 1e4)
    return _T[key]


def f_quantile(p: float, d1: int, d2: int) -> float:
    """Fisher's F quantile."""
    key = (p, d1, d2)
    if key not in _F:

        def f(x: float) -> float:
            return incomplete_beta(d1 / 2.0, d2 / 2.0, d1 * x / (d1 * x + d2)) - p

        _F[key] = _bisect(f, 1e6)
    return _F[key]


def normal_quantile(p: float) -> float:
    """The standard normal quantile, by bisection on erf."""
    lo, hi = -10.0, 10.0
    for _ in range(200):
        mid = 0.5 * (lo + hi)
        if 0.5 * (1.0 + math.erf(mid / math.sqrt(2.0))) < p:
            lo = mid
        else:
            hi = mid
    return 0.5 * (lo + hi)


# The setting.


@dataclass(frozen=True)
class Case:
    """One cell: n replications against m shifts of one plant."""

    n: int
    m: int
    rho: float = 0.0
    run_sd: float = 0.0
    delta: float = 0.0
    rho_d: float = 0.0
    constant: bool = False
    shift: float = 0.0


def _ar1(rng: random.Random, m: int, rho: float, sd: float) -> list[float]:
    out, e = [], rng.gauss(0.0, sd)
    for _ in range(m):
        out.append(e)
        e = rho * e + math.sqrt(1.0 - rho * rho) * rng.gauss(0.0, sd)
    return out


def draw(rng: random.Random, case: Case) -> tuple[list[list[float]], list[float]]:
    """The replications' values and the plant's, over the shifts."""
    mu = [0.3 * (j % 2) for j in range(case.m)]
    if case.constant:
        x = [list(mu) for _ in range(case.n)]
    else:
        x = []
        for _ in range(case.n):
            a = rng.gauss(0.0, case.run_sd) if case.run_sd else 0.0
            u = _ar1(rng, case.m, case.rho, 1.0)
            x.append([mu[j] + a + u[j] for j in range(case.m)])
    a = rng.gauss(0.0, case.run_sd) if case.run_sd and not case.constant else 0.0
    u = _ar1(rng, case.m, case.rho, 1.0)
    d = _ar1(rng, case.m, case.rho_d, case.delta) if case.delta else [0.0] * case.m
    y = [mu[j] + a + u[j] + d[j] + case.shift for j in range(case.m)]
    return x, y


def batches(m: int) -> list[range]:
    """⌈√m⌉ batches of consecutive shifts, their sizes differing by at most one.

    Cut k is k·m/b rounded to the nearest integer, a half to even (Python's round).
    """
    b = math.ceil(math.sqrt(m))
    cuts = [round(k * m / b) for k in range(b + 1)]
    return [range(cuts[k], cuts[k + 1]) for k in range(b)]


def _var(v: list[float]) -> float:
    mean = sum(v) / len(v)
    return sum((t - mean) ** 2 for t in v) / (len(v) - 1)


@dataclass(frozen=True)
class Spreads:
    """The spreads of ADR-0042 §1 over columns (shifts, or batches of them)."""

    sxb2: float
    sr2: float
    se2: float
    columns: int


def spreads(x: list[list[float]], y: list[float]) -> Spreads:
    """s²_x̄, s²_r and s²_e over the columns of x and y."""
    n, m = len(x), len(y)
    row = [sum(r) / m for r in x]
    col = [sum(x[i][j] for i in range(n)) / n for j in range(m)]
    grand = sum(row) / n
    ss = sum(
        (x[i][j] - row[i] - col[j] + grand) ** 2 for i in range(n) for j in range(m)
    )
    sr2 = ss / ((n - 1) * (m - 1))
    se2 = _var([y[j] - col[j] for j in range(m)])
    return Spreads(_var(row), sr2, se2, m)


def batched(
    x: list[list[float]], y: list[float]
) -> tuple[list[list[float]], list[float]]:
    """Each run's and the plant's batch means."""
    parts = batches(len(y))
    xb = [[sum(r[j] for j in p) / len(p) for p in parts] for r in x]
    yb = [sum(y[j] for j in p) / len(p) for p in parts]
    return xb, yb


@dataclass(frozen=True)
class Verdict:
    """Whether the comparison failed, and its half-width."""

    failed: bool
    half_width: float


def _satterthwaite(n: int, s: Spreads, c: float) -> int:
    k = s.columns
    a = (1.0 + 1.0 / n) * s.sxb2
    den = a * a / (n - 1) + (s.se2 / k) ** 2 / (k - 1)
    den += ((1.0 + 1.0 / n) * s.sr2 / k) ** 2 / ((n - 1) * (k - 1))
    return max(1, math.floor((a + c) ** 2 / den)) if den > 0.0 else n - 1


@dataclass(frozen=True)
class Window:
    """The lag-window terms of candidate H: the plant's and the model's variance of a
    mean over the shifts, each with its degrees of freedom."""

    measured: float
    model: float
    nu_measured: float
    nu_model: float


def bartlett(m: int) -> list[float]:
    """Bartlett weights 1 - l/(L + 1), l = 1..L, L = ⌊4 (m/100)^(2/9)⌋, at least 1."""
    lags = min(m - 1, max(1, math.floor(4.0 * (m / 100.0) ** (2.0 / 9.0))))
    return [1.0 - lag / (lags + 1.0) for lag in range(1, lags + 1)]


def _quad(v: list[float], w: list[float]) -> float:
    total = sum(t * t for t in v)
    for lag, weight in enumerate(w, start=1):
        total += 2.0 * weight * sum(v[j] * v[j + lag] for j in range(len(v) - lag))
    return total


def window(x: list[list[float]], y: list[float]) -> Window:
    """Candidate H's terms: v'Wv over the centred residuals, scaled by tr(CWC)."""
    n, m = len(x), len(y)
    w = bartlett(m)
    trace = m - (m + 2.0 * sum(wl * (m - lag) for lag, wl in enumerate(w, 1))) / m
    row = [sum(r) / m for r in x]
    col = [sum(x[i][j] for i in range(n)) / n for j in range(m)]
    grand = sum(row) / n
    model = sum(
        _quad([x[i][j] - row[i] - col[j] + grand for j in range(m)], w)
        for i in range(n)
    )
    e = [y[j] - col[j] for j in range(m)]
    mean = sum(e) / m
    measured = _quad([t - mean for t in e], w)
    factor = 1.0 + 2.0 * sum(wl * wl for wl in w)
    return Window(
        measured / (m * trace),
        (1.0 + 1.0 / n) * model / ((n - 1) * m * trace),
        (m - 1) / factor,
        (n - 1) * (m - 1) / factor,
    )


def _window_judge(n: int, sxb2: float, win: Window, old: float, p: float) -> float:
    c = win.measured - win.model
    if c <= 0.0:
        return old
    a = (1.0 + 1.0 / n) * sxb2
    den = a * a / (n - 1) + win.measured**2 / win.nu_measured
    den += win.model**2 / win.nu_model
    nu = max(1, math.floor((a + c) ** 2 / den))
    return max(t_quantile(p, nu) * math.sqrt(a + c), old)


def _lag1(x: list[list[float]], y: list[float]) -> tuple[float, float, float, float]:
    """Lag-1 and lag-0 autocovariances of eⱼ (centred) and of the model's interaction
    residuals, pooled: (g1_e, g0_e, g1_r, g0_r)."""
    n, m = len(x), len(y)
    row = [sum(r) / m for r in x]
    col = [sum(x[i][j] for i in range(n)) / n for j in range(m)]
    grand = sum(row) / n
    g1r = g0r = 0.0
    for i in range(n):
        r = [x[i][j] - row[i] - col[j] + grand for j in range(m)]
        g1r += sum(r[j] * r[j + 1] for j in range(m - 1))
        g0r += sum(t * t for t in r)
    e = [y[j] - col[j] for j in range(m)]
    mean = sum(e) / m
    e = [t - mean for t in e]
    g1e = sum(e[j] * e[j + 1] for j in range(m - 1)) / (m - 1)
    g0e = sum(t * t for t in e) / (m - 1)
    scale = (n - 1) * (m - 1)
    return g1e, g0e, g1r / scale, g0r / scale


def _inflation(x: list[list[float]], y: list[float], constant: bool) -> float:
    """Candidate V's factor 1 + 2ρ̂, ρ̂ the lag-1 autocorrelation of the plant's
    variation beyond the model's, clipped to [0, 1]."""
    g1e, g0e, g1r, g0r = _lag1(x, y)
    k = 0.0 if constant else 1.0 + 1.0 / len(x)
    den = g0e - k * g0r
    rho = (g1e - k * g1r) / den if den > 0.0 else 0.0
    return 1.0 + 2.0 * min(1.0, max(0.0, rho))


def _second(rule: str, m: int) -> str:
    """The candidates of the second choice, as the first's rules they use at m."""
    b = math.ceil(math.sqrt(m))
    return {
        "Bstar": "B" if m >= 5 else "M",
        "B5": "B" if b >= 5 else "S",
        "B5V": "B" if b >= 5 else "V",
    }.get(rule, rule)


def judge(x: list[list[float]], y: list[float], rule: str, level: float) -> Verdict:
    """One comparison under a candidate rule, at two-sided level `level`."""
    n, m = len(x), len(y)
    rule = _second(rule, m)
    p = 1.0 - level / 2.0
    gap = sum(y) / m - sum(sum(r) / m for r in x) / n
    shifts = spreads(x, y)
    by_batch = spreads(*batched(x, y)) if m >= 2 else shifts
    if all(r == x[0] for r in x):
        # A constant model: the plant's spread alone.
        se_s = math.sqrt(shifts.se2 / m) if m >= 2 else 0.0
        se_b = math.sqrt(by_batch.se2 / by_batch.columns) if m >= 2 else 0.0
        h_s = t_quantile(p, m - 1) * se_s if m >= 2 else 0.0
        h_b = t_quantile(p, by_batch.columns - 1) * se_b if m >= 2 else 0.0
        h_w = 0.0
        if rule == "H" and m >= 2:
            win = window(x, y)
            h_w = t_quantile(p, max(1, math.floor(win.nu_measured)))
            h_w *= math.sqrt(win.measured)
        h_v = 0.0
        if rule == "V" and m >= 2:
            h_v = h_s * math.sqrt(_inflation(x, y, constant=True))
        h = {"old": 0.0, "S": h_s, "B": h_b, "M": max(h_s, h_b), "H": h_w, "V": h_v}
        h = h[rule]
        return Verdict(h > 0.0 and abs(gap) > h, h)
    old = t_quantile(p, n - 1) * math.sqrt(shifts.sxb2 * (1.0 + 1.0 / n))
    if rule == "old" or m < 2:
        return Verdict(abs(gap) > old, old)
    if rule == "H":
        h = _window_judge(n, shifts.sxb2, window(x, y), old, p)
        return Verdict(abs(gap) > h, h)
    c_s = (shifts.se2 - (1.0 + 1.0 / n) * shifts.sr2) / m
    c_b = (by_batch.se2 - (1.0 + 1.0 / n) * by_batch.sr2) / by_batch.columns
    if rule == "V":
        if c_s <= 0.0:
            return Verdict(abs(gap) > old, old)
        f = _inflation(x, y, constant=False)
        a = (1.0 + 1.0 / n) * shifts.sxb2
        den = a * a / (n - 1) + (f * shifts.se2 / m) ** 2 / (m - 1)
        den += (f * (1.0 + 1.0 / n) * shifts.sr2 / m) ** 2 / ((n - 1) * (m - 1))
        nu = max(1, math.floor((a + f * c_s) ** 2 / den))
        h = max(t_quantile(p, nu) * math.sqrt(a + f * c_s), old)
        return Verdict(abs(gap) > h, h)
    if rule == "S":
        c, used = c_s, shifts
    elif rule == "B":
        c, used = c_b, by_batch
    else:
        c, used = (c_s, shifts) if c_s >= c_b else (c_b, by_batch)
    if c <= 0.0:
        return Verdict(abs(gap) > old, old)
    se = math.sqrt((1.0 + 1.0 / n) * shifts.sxb2 + c)
    h = max(t_quantile(p, _satterthwaite(n, used, c)) * se, old)
    return Verdict(abs(gap) > h, h)


def _cell(
    args: tuple[Case, int, int, tuple[str, ...]] | tuple[Case, int, int, tuple, float],
) -> dict[str, tuple[float, float]]:
    case, cases, seed, rules = args[:4]
    level = args[4] if len(args) > 4 else ALPHA
    rng = random.Random(seed)
    fails = dict.fromkeys(rules, 0)
    widths: dict[str, list[float]] = {r: [] for r in rules}
    for _ in range(cases):
        x, y = draw(rng, case)
        for r in rules:
            v = judge(x, y, r, level)
            fails[r] += v.failed
            widths[r].append(v.half_width)
    out = {}
    for r in rules:
        w = sorted(widths[r])
        out[r] = (fails[r] / cases, w[len(w) // 2])
    return out


def _label(c: Case) -> str:
    plant = "the model" if not c.delta else f"δ={c.delta} ρ_d={c.rho_d}"
    model = f"constant ρ={c.rho}" if c.constant else f"ρ={c.rho} run_sd={c.run_sd}"
    return f"n={c.n:2d} m={c.m:2d} {model:22s} plant: {plant}"


def _run(
    cells: list[Case], cases: int, base: int, workers: int, rules: tuple[str, ...]
):
    jobs = [(c, cases, base + i, rules) for i, c in enumerate(cells)]
    with ProcessPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(_cell, jobs))
    for c, res in zip(cells, results, strict=True):
        text = "  ".join(f"{r} {res[r][0] * 100:5.1f} %" for r in rules)
        print(f"{_label(c)}  {text}", flush=True)
    return results


def _plants(base: Case) -> list[Case]:
    out = [base]
    for delta in (1.0, 3.5):
        for rho_d in (0.0, 0.5, 0.8):
            out.append(Case(base.n, base.m, base.rho, base.run_sd, delta, rho_d))
    return out


def choose(cases: int, workers: int) -> None:
    """The candidates over the grid, and the choice by the rule above."""
    cells = []
    for m in (9, 29):
        for rho in (0.0, 0.5):
            cells += _plants(Case(10, m, rho))
    results = _run(cells, cases, 42_000, workers, CANDIDATES)
    worst = {r: max(res[r][0] for res in results) for r in CANDIDATES[1:]}
    model_alone = [res for c, res in zip(cells, results, strict=True) if not c.delta]
    width = {r: sum(res[r][1] for res in model_alone) for r in CANDIDATES[1:]}
    best = min(worst.values())
    near = [r for r in worst if worst[r] <= best + 0.01]
    chosen = min(near, key=lambda r: width[r])
    for r in CANDIDATES[1:]:
        print(
            f"{r}: worst {worst[r] * 100:.1f} %, summed median half-width under "
            f"the model {width[r]:.3f}"
        )
    print(f"chosen: {chosen}")


def limits(cases: int, workers: int) -> None:
    """The candidates with few shifts, where the stated rate is approximate."""
    cells = []
    for n in (10, 30):
        for m in (2, 3, 4, 5):
            for rho in (0.0, 0.8):
                base = Case(n, m, rho)
                cells += [
                    base,
                    Case(n, m, rho, 0.0, 3.5),
                    Case(n, m, rho, 0.0, 3.5, 0.5),
                ]
    _run(cells, cases, 43_000, workers, CANDIDATES)


def constant(cases: int, workers: int) -> None:
    """A constant model against a plant whose shifts vary and may be correlated."""
    cells = [
        Case(10, m, rho, constant=True) for m in (3, 9, 29) for rho in (0.0, 0.5, 0.8)
    ]
    _run(cells, cases, 44_000, workers, ("S", "B", "M", "H"))


def _warn_cell(args: tuple[Case, int, int, int]) -> tuple[float, float, float]:
    case, cases, seed, k = args
    rng = random.Random(seed)
    level = ALPHA / k
    n, m = case.n, case.m
    f_cut = f_quantile(1.0 - level / 2.0, m - 1, (n - 1) * (m - 1))
    z_cut = normal_quantile(1.0 - level / 2.0) / math.sqrt(m)
    ratio = autocorrelation = either = 0
    for _ in range(cases):
        x, y = draw(rng, case)
        s = spreads(x, y)
        q2 = s.se2 / ((1.0 + 1.0 / n) * s.sr2)
        by_ratio = q2 > f_cut and q2 >= 1.5**2
        by_acf = _acf_gap(x, y) > max(z_cut, 0.3)
        ratio += by_ratio
        autocorrelation += by_acf
        either += by_ratio or by_acf
    return ratio / cases, autocorrelation / cases, either / cases


def _acf_gap(x: list[list[float]], y: list[float]) -> float:
    """The plant's lag-1 autocorrelation around the model's shift levels, less the
    model's own, pooled over its replications."""
    n, m = len(x), len(y)
    row = [sum(r) / m for r in x]
    col = [sum(x[i][j] for i in range(n)) / n for j in range(m)]
    grand = sum(row) / n
    num = den = 0.0
    for i in range(n):
        r = [x[i][j] - row[i] - col[j] + grand for j in range(m)]
        num += sum(r[j] * r[j + 1] for j in range(m - 1))
        den += sum(t * t for t in r)
    e = [y[j] - col[j] for j in range(m)]
    mean = sum(e) / m
    e = [t - mean for t in e]
    own = sum(e[j] * e[j + 1] for j in range(m - 1)) / sum(t * t for t in e)
    return own - num / den


def warning(cases: int, workers: int) -> None:
    """How often the warning fires, k = 4: by the ratio, by the lag-1
    autocorrelation, and by either, each test at α/2k."""
    cells = []
    for m in (3, 9, 29):
        for rho in (0.0, 0.5, 0.8):
            cells.append(Case(10, m, rho))
        for delta, rho_d in (
            (1.0, 0.0),
            (2.0, 0.0),
            (3.5, 0.0),
            (1.0, 0.5),
            (1.0, 0.8),
        ):
            cells.append(Case(10, m, 0.0, 0.0, delta, rho_d))
    jobs = [(c, cases, 45_000 + i, 4) for i, c in enumerate(cells)]
    with ProcessPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(_warn_cell, jobs))
    for c, (a, b, e) in zip(cells, results, strict=True):
        print(
            f"{_label(c)}  ratio {a * 100:5.1f} %  autocorrelation {b * 100:5.1f} %"
            f"  either {e * 100:5.1f} %",
            flush=True,
        )


SECOND = ("old", "S", "Bstar", "M", "V", "B5", "B5V")
POWER = ((9, ALPHA / 9, 2.0), (9, ALPHA / 9, 3.0), (29, 0.01, 0.4), (29, 0.01, 0.6))
POWER_LOSS = 0.10
INDEPENDENT_LIMIT = 0.07
LINE_FOUND = 90


def rechoose(cases: int, workers: int, line: str | None) -> None:
    """The second choice, by the rule of the docstring's last section."""
    grid = []
    for m in (9, 29):
        for rho in (0.0, 0.5):
            grid += _plants(Case(10, m, rho))
    print("# the grid: false calls")
    results = _run(grid, cases, 46_000, workers, SECOND)
    cells = [Case(10, m, shift=d) for m, _, d in POWER]
    jobs = [
        (c, cases, 47_000 + i, SECOND, lv)
        for i, (c, (_, lv, _)) in enumerate(zip(cells, POWER, strict=True))
    ]
    with ProcessPoolExecutor(max_workers=workers) as pool:
        power = list(pool.map(_cell, jobs))
    print("# power: the plant as the model, its mean shifted")
    for (m, lv, d), res in zip(POWER, power, strict=True):
        text = "  ".join(f"{r} {res[r][0] * 100:5.1f} %" for r in SECOND)
        print(f"m={m:2d} level={lv:.4f} shift={d}  {text}")
    found: dict[str, int] = {}
    if line is not None:
        import sys
        from pathlib import Path

        sys.path.insert(0, str(Path(__file__).resolve().parent))
        import the_line

        found = the_line.found(line, SECOND)
    print("# the choice")
    eligible = []
    for r in SECOND[1:]:
        loss = max(p["old"][0] - p[r][0] for p in power)
        pairs = list(zip(grid, results, strict=True))
        independent = max(res[r][0] for c, res in pairs if c.rho_d == 0.0)
        campaigns = max(res[r][0] for c, res in pairs if c.rho_d == 0.5)
        mean_power = sum(p[r][0] for p in power) / len(power)
        ok = loss <= POWER_LOSS and independent <= INDEPENDENT_LIMIT
        ok = ok and found.get(r, LINE_FOUND) >= LINE_FOUND
        print(
            f"{r}: worst power loss {loss * 100:.1f} points, worst independent "
            f"{independent * 100:.1f} %, worst at correlation 0.5 "
            f"{campaigns * 100:.1f} %, mean power {mean_power * 100:.1f} %, "
            f"line {found.get(r, '-')} of 100, {'eligible' if ok else 'not eligible'}"
        )
        if ok:
            eligible.append((campaigns, -mean_power, r))
    if not eligible:
        print("chosen: none meets the bounds")
        return
    best = min(e[0] for e in eligible)
    near = [e for e in eligible if e[0] <= best + 0.01]
    print(f"chosen: {min(near, key=lambda e: e[1])[2]}")


def main() -> None:
    """Run the tables named on the command line."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "table",
        choices=("choose", "limits", "constant", "warning", "all", "rechoose"),
    )
    parser.add_argument("--line", help="the_line.py's directory of results")
    parser.add_argument("--cases", type=int, default=4000)
    parser.add_argument("--workers", type=int, default=6)
    args = parser.parse_args()
    if args.table == "rechoose":
        print(f"# rechoose, {args.cases} cases a cell")
        rechoose(args.cases, args.workers, args.line)
        return
    tables = {"choose": choose, "limits": limits, "constant": constant}
    tables["warning"] = warning
    for name, table in tables.items():
        if args.table in (name, "all"):
            print(f"# {name}, {args.cases} cases a cell")
            table(args.cases, args.workers)


if __name__ == "__main__":
    main()
