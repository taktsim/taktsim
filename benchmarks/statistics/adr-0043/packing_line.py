"""ADR-0043's packing line: each rule's width when the plant is the model.

Fifty cases, each n = 10 runs of ``packing_line.yaml`` against one more run of it
(``taktsim run ... --no-traces --format json``): case i runs ``--seed b+1..b+10`` into
``p<i>.json`` and ``--seed b+50`` into ``q<i>.json``, b = 5,000,000 + 100·i. Each value
below is taken per shift from the results' ``shifts`` block (whole shifts, number 0
left out, as the_line.py of ADR-0042 does), the plant's from its one run, and judged
by each rule at 5 %/k, k the number of values judged, as `compare` would. For each
value, each case's half-width over ADR-0037 §10's (``old``) is a width ratio; the
script gives its median and 95th percentile over the cases, per value, and for each
rule the worst value's.
"""

from __future__ import annotations

import json
import math
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "adr-0042"))
import the_line

CASES = 50
CHECKS = (
    ("throughput(packed)", None),
    ("state_shares(press)", "busy"),
    ("state_shares(press)", "idle"),
    ("state_shares(press)", "down"),
    ("state_shares(pack)", "busy"),
    ("state_shares(pack)", "starved"),
)


def values(sim_result: dict, meas_result: dict) -> list[tuple[str, list, list]]:
    """Each value: its name, x (replications by shifts) and y."""
    out = []
    shifts = the_line._compared(sim_result)
    measured = the_line._compared(meas_result)
    for metric, state in CHECKS:
        cols = [the_line._values(s, metric, state) for s in shifts]
        y = [the_line._values(s, metric, state)[0] for s in measured]
        x = [[cols[j][i] for j in range(len(cols))] for i in range(len(cols[0]))]
        out.append((f"{metric} {state or ''}".strip(), x, y))
    return out


def _quantile(v: list[float], q: float) -> float:
    s = sorted(v)
    return s[min(len(s) - 1, math.floor(q * len(s)))]


def widths(
    directory: str, rules: tuple[str, ...], judge
) -> dict[str, tuple[float, float]]:
    """For each rule, the worst value's median and 95th-percentile width ratio."""
    d = Path(directory)
    cases = [
        values(
            json.loads((d / f"p{i}.json").read_text(encoding="utf-8")),
            json.loads((d / f"q{i}.json").read_text(encoding="utf-8")),
        )
        for i in range(CASES)
    ]
    k = len(CHECKS)
    level = 0.05 / k
    ratios: dict[str, dict[str, list[float]]] = {r: {} for r in rules}
    for case in cases:
        for name, x, y in case:
            old = judge(x, y, "old", level).half_width
            for r in rules:
                h = judge(x, y, r, level).half_width
                ratios[r].setdefault(name, []).append(h / old if old > 0.0 else 1.0)
    out = {}
    for r in rules:
        per = {
            name: (_quantile(v, 0.5), _quantile(v, 0.95))
            for name, v in ratios[r].items()
        }
        text = "  ".join(f"{name} ×{a:.2f}/{b:.2f}" for name, (a, b) in per.items())
        print(f"packing line, {r}: {text}", flush=True)
        out[r] = (max(a for a, _ in per.values()), max(b for _, b in per.values()))
    return out
