"""ADR-0042's prediction of the two calendar tests on the two-shift line.

`calendar_periods_find_a_wrong_cycle_time` and `calendar_periods_keep_the_error_rate`
(crates/taktsim-run/tests/compare_calendar_coverage.rs) compare runs of
benchmarks/compare/two_shifts.yaml with a week made from one more run. This script
reads the same runs' results (``taktsim run ... --format json``), takes each value of
two_shifts.checks.yaml per compared shift (whole shifts, number 0 left out) from the
result's ``shifts`` block, the measured week's from its one run, and judges every value
with each rule of simulate.py, as `compare` would. It counts the cases that fail with
`throughput(sink)` or a state share of `weld` among the values that differ (the first
test) and the cases that fail at all (the second).

The results are made by a shell loop, case i of the first test running
``wrong.yaml --seed b+1..b+10`` into ``w<i>.json`` and ``two_shifts.yaml --seed b+50``
into ``m<i>.json``, b = 9,000,000 + 100·i, with the weld's cycle 54 s in ``wrong.yaml``;
case i of the second running ``two_shifts.yaml --seed c+1..c+10`` into ``ew<i>.json``,
c = 7,000,000 + 100·i, and ``--seed 8,000,000 + i`` into ``em<i>.json``. Then
``python3 -I the_line.py <directory> <rule> ...``. The measured side is the measured
run's own per-shift value, which the CSV that `compare` reads is made from; the
comparison's counts can differ from this in a case or two.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

# python3 -I leaves the script's folder off the path; simulate.py sits beside this.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import simulate as sim

CHECKS = (
    ("throughput(sink)", None),
    *(("state_shares(cut)", s) for s in ("busy", "idle", "starved", "blocked")),
    ("state_shares(cut)", "down"),
    ("state_shares(cut)", "off"),
    *(("state_shares(weld)", s) for s in ("busy", "idle", "starved", "blocked", "off")),
    ("wip(buf1)", None),
)
TOLERANCE = 1e-9


def _values(entry: dict, metric: str, state: str | None) -> list[float]:
    for m in entry["metrics"]:
        if m["name"] != metric:
            continue
        for v in m["values"]:
            labels = v.get("labels", {})
            if state is None or labels.get("state") == state:
                rep = v.get("per_replication")
                return rep["values"] if rep else [v["value"]]
    return []


def _compared(result: dict) -> list[dict]:
    return [s for s in result["shifts"] if s["whole"] and s["number"] != 0]


def values(sim_result: dict, meas_result: dict) -> list[tuple[str, list, list]]:
    """Each value of the checks: its metric, x (replications by shifts) and y."""
    out = []
    shifts, measured = _compared(sim_result), _compared(meas_result)
    for metric, state in CHECKS:
        cols = [_values(s, metric, state) for s in shifts]
        y = [_values(s, metric, state)[0] for s in measured]
        x = [[cols[j][i] for j in range(len(cols))] for i in range(len(cols[0]))]
        out.append((metric, x, y))
    return out


def _snap(x: list[list[float]]) -> list[list[float]]:
    """Replications equal within rounding become equal (ADR-0042 §2)."""
    m = len(x[0])
    for j in range(m):
        col = [r[j] for r in x]
        mean = sum(col) / len(col)
        if max(abs(v - mean) for v in col) < TOLERANCE * max(1.0, abs(mean)):
            for r in x:
                r[j] = col[0]
    return x


def judge_case(case: list[tuple[str, list, list]], rule: str) -> tuple[bool, bool]:
    """Whether the comparison fails, and whether it names the wrong machine."""
    judged = []
    not_judged = False
    for metric, x, y in case:
        x = _snap([list(r) for r in x])
        # Every replication's mean over J and the measured mean the same: agrees,
        # no variation observed, not counted in k (ADR-0036 §7).
        flat = [sum(r) / len(r) for r in x] + [sum(y) / len(y)]
        mean = sum(flat) / len(flat)
        if max(abs(v - mean) for v in flat) < TOLERANCE * max(1.0, abs(mean)):
            continue
        constant = all(r == x[0] for r in x)
        y_mean = sum(y) / len(y)
        flat_y = max(abs(v - y_mean) for v in y) < TOLERANCE * max(1.0, abs(y_mean))
        if constant and (rule == "old" or flat_y):
            not_judged = True
            continue
        judged.append((metric, x, y))
    k = max(1, len(judged))
    differs = [m for m, x, y in judged if sim.judge(x, y, rule, sim.ALPHA / k).failed]
    named = any(m in ("throughput(sink)", "state_shares(weld)") for m in differs)
    return bool(differs) or not_judged, bool(differs) and named


def found(directory: str, rules: tuple[str, ...]) -> dict[str, int]:
    """The wrong-cycle-time test's predicted count for each rule."""
    d = Path(directory)
    wrong = [
        values(
            json.loads((d / f"w{i}.json").read_text(encoding="utf-8")),
            json.loads((d / f"m{i}.json").read_text(encoding="utf-8")),
        )
        for i in range(100)
    ]
    return {r: sum(judge_case(c, r)[1] for c in wrong) for r in rules}


def main() -> None:
    """Count both tests' outcomes for each rule named."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("directory", type=Path)
    parser.add_argument("rules", nargs="+")
    args = parser.parse_args()
    d = args.directory

    def load(name: str) -> dict:
        return json.loads((d / name).read_text(encoding="utf-8"))

    wrong = [values(load(f"w{i}.json"), load(f"m{i}.json")) for i in range(100)]
    right = [values(load(f"ew{i}.json"), load(f"em{i}.json")) for i in range(500)]
    m = len(wrong[0][0][2])
    print(f"m = {m} compared shifts, {len(CHECKS)} values")
    for rule in args.rules:
        found = sum(judge_case(c, rule)[1] for c in wrong)
        failed = sum(judge_case(c, rule)[0] for c in right)
        print(
            f"{rule}: the wrong cycle time found in {found} of 100; "
            f"{failed} of 500 comparisons of the right model failed"
        )


if __name__ == "__main__":
    main()
