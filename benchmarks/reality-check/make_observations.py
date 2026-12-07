"""Turn the heavy-clay line's files into taktsim observations, and fit its model.

The data: Panos Ntoas and Andreas Kyprianou, "Overall Equipment Effectiveness and
Downtime datasets in Heavy Clay production line", University of Cyprus, Zenodo,
version 2, https://doi.org/10.5281/zenodo.24553268, CC BY 4.0. This script uses
the standard library only and reads the files as data.

Usage (run it from outside the folder that holds the downloads):

  python3 -I make_observations.py observations DAILY STOPS FIRST LAST OUT
      writes the observations of the days FIRST to LAST (inclusive) as a taktsim
      CSV: the good and scrapped pieces as counters read at each shift's start
      and end, and the state of the extrusion-cutting station, local time without
      an offset (the checks file reads it with `naive_offset: run`).
  python3 -I make_observations.py fit DAILY STOPS FIRST LAST
      prints the model's parameters fitted on the days FIRST to LAST.

DAILY is `baseline_daily_with_definitions.csv` or `post_daily_with_definitions.csv`,
STOPS `DowntimeDataset.csv` or `DowntimeDataset_afterLSS.csv`.

State codes: 1 running; 5 an unplanned stop; 6 planned time off: a planned stop
counted in OEE other than a changeover (cleaning, quality control), and the time
after the shift; 7 a material changeover; 9 a planned stop not counted in OEE (no
production scheduled).
"""

import csv
import math
import sys
from datetime import date, datetime

SHIFT_START = "07:15"
# The stop log ends each day's shift at 15:30, but at 15:15 on Wednesdays and at
# 15:00 on Fridays, as the authors' run and stop times do.
SHIFT_ENDS = {0: "15:30", 1: "15:30", 2: "15:15", 3: "15:30", 4: "15:00"}
RUNNING, DOWN, PLANNED, CHANGEOVER, UNSCHEDULED = 1, 5, 6, 7, 9
STAMP = "%Y-%m-%d %H:%M"

# The stop log after the improvement cycle names its columns differently.
COLUMNS = {
    "Stop type": "StopType",
    "Stop start time": "StopStartTime",
    "Stop end time": "StopEndTime",
    "Stop duration (min) (TTR)": "StopDuration(min)",
}

Stop = tuple[datetime, datetime, int, float]


def shift_end(day: date | str) -> str:
    if isinstance(day, str):
        day = date.fromisoformat(day)
    return SHIFT_ENDS[day.weekday()]


def rows(path: str) -> list[dict[str, str]]:
    with open(path, newline="", encoding="utf-8-sig") as f:
        read = [
            {COLUMNS.get(k, k): v for k, v in r.items() if isinstance(k, str)}
            for r in csv.DictReader(f)
        ]
    # That log also holds empty rows.
    return [r for r in read if any(r.values())]


def code_of(stop: dict[str, str]) -> int:
    kind = stop["StopType"]
    if kind == "Unplanned":
        return DOWN
    if kind == "Planned - Not included in OEE":
        return UNSCHEDULED
    if stop["Stop"] == "MATERIAL CHANGEOVER":
        return CHANGEOVER
    return PLANNED


def read(
    daily_path: str, stops_path: str, first: date, last: date
) -> tuple[list[dict[str, str]], list[Stop]]:
    daily = [
        r for r in rows(daily_path) if first <= date.fromisoformat(r["date"]) <= last
    ]
    stops: list[Stop] = []
    for r in rows(stops_path):
        start = datetime.strptime(r["StopStartTime"], STAMP)
        if first <= start.date() <= last:
            end = datetime.strptime(r["StopEndTime"], STAMP)
            stops.append((start, end, code_of(r), float(r["StopDuration(min)"])))
    stops.sort()
    return daily, stops


def observations(daily: list[dict[str, str]], stops: list[Stop], out: str) -> None:
    by_day: dict[str, list[Stop]] = {}
    for stop in stops:
        by_day.setdefault(stop[0].date().isoformat(), []).append(stop)
    lines = ["timestamp,entity,signal,value,unit"]
    # The pieces are cumulative counters, read at each shift's start and end, since
    # the shifts are not all equally long.
    good = scrapped = 0
    for day in daily:
        d = day["date"]
        lines.append(f"{d}T{SHIFT_START}:00,Line,good,{good},parts")
        lines.append(f"{d}T{SHIFT_START}:00,Line,scrapped,{scrapped},parts")
        events: list[tuple[str, int]] = []
        at = f"{d} {SHIFT_START}"
        for start, end, code, _ in by_day.get(d, []):
            begins = start.strftime(STAMP)
            if begins > at:
                events.append((at, RUNNING))
            events.append((begins, code))
            at = end.strftime(STAMP)
        end = f"{d} {shift_end(d)}"
        if at < end:
            events.append((at, RUNNING))
        events.append((end, PLANNED))
        # A stop logged after the shift's end (overtime) stays in time order.
        events.sort(key=lambda e: e[0])
        for t, code in events:
            lines.append(f"{t.replace(' ', 'T')}:00,Extruder,state,{code},1")
        made = int(float(day["goodQty"]))
        good += made
        scrapped += int(float(day["totQty"])) - made
        stamp = end.replace(" ", "T")
        lines.append(f"{stamp}:00,Line,good,{good},parts")
        lines.append(f"{stamp}:00,Line,scrapped,{scrapped},parts")
    with open(out, "w", newline="", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")


def lognormal(values: list[float]) -> tuple[float, float]:
    """The mean, and the standard deviation of the logarithm."""
    logs = [math.log(v) for v in values if v > 0]
    m = sum(logs) / len(logs)
    sd = math.sqrt(sum((x - m) ** 2 for x in logs) / (len(logs) - 1))
    return sum(values) / len(values), sd


def fit(daily: list[dict[str, str]], stops: list[Stop]) -> None:
    days = len(daily)
    total = sum(float(r["totQty"]) for r in daily)
    good = sum(float(r["goodQty"]) for r in daily)
    # The running time of the stop log, which the observations call `busy`.
    stopped = 0.0
    for start, end, _, _ in stops:
        shift_start = start.replace(hour=7, minute=15)
        ends = datetime.strptime(f"{start.date()} {shift_end(start.date())}", STAMP)
        a, b = max(start, shift_start), min(end, ends)
        if b > a:
            stopped += (b - a).total_seconds()
    shifts = sum(
        (
            datetime.strptime(f"{r['date']} {shift_end(r['date'])}", STAMP)
            - datetime.strptime(f"{r['date']} {SHIFT_START}", STAMP)
        ).total_seconds()
        for r in daily
    )
    running = shifts - stopped
    up = sum(float(r["planned_uniform_s"]) - float(r["ustop_s"]) for r in daily)
    unplanned = [d for _, _, c, d in stops if c == DOWN]
    changeovers = [d for _, _, c, d in stops if c == CHANGEOVER]
    planned = [d for _, _, c, d in stops if c == PLANNED]
    unscheduled = [d for _, _, c, d in stops if c == UNSCHEDULED]
    mttr, mttr_sigma = lognormal(unplanned)
    setup, setup_sigma = lognormal(changeovers)
    print(f"days {days}")
    print(f"cycle_time {running / total:.4f} s (running time / total pieces)")
    run_s = sum(float(r["run_s"]) for r in daily)
    print(f"  the authors' run time / total pieces: {run_s / total:.4f} s")
    print(f"scrap_rate {100 * (1 - good / total):.2f} %")
    print(f"mtbf {up / len(unplanned):.0f} s (up time / {len(unplanned)} stops)")
    print(f"mttr lognormal mean {mttr:.2f} min sigma {mttr_sigma:.2f}")
    print(f"setup lognormal mean {setup:.2f} min sigma {setup_sigma:.2f}")
    print(f"changeovers {len(changeovers) / days:.3f} a day")
    print(f"pieces between changeovers {total / max(1, len(changeovers)):.0f}")
    print(f"cleaning and quality control {sum(planned) / days:.1f} min a day")
    print(f"no production scheduled {sum(unscheduled) / days:.1f} min a day")
    print(f"good pieces {good / days:.0f} a day")


def main() -> None:
    command, daily_path, stops_path, first, last = sys.argv[1:6]
    daily, stops = read(
        daily_path, stops_path, date.fromisoformat(first), date.fromisoformat(last)
    )
    if command == "observations":
        observations(daily, stops, sys.argv[6])
    elif command == "fit":
        fit(daily, stops)
    else:
        sys.exit(f"unknown command {command}")


main()
