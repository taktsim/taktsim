"""Turn two public logs of stops into taktsim observations, and fit their models.

The data: see README.md here. This script uses the standard library only and reads
the files as data. Run it from outside the folder that holds the downloads:

  python3 -I make_stops.py brick DowntimeDataset.csv DAILY FIRST LAST [OUT]
  python3 -I make_stops.py packaging raw_data.csv FIRST LAST [OUT]

The first reads the days FIRST to LAST of the brick plant (dates), where DAILY is
`baseline_daily_with_definitions.csv`; the second the weeks FIRST to LAST of
packaging machine `s_2`, counted from the first week of its log. Each prints the
parameters of the kinds of stop fitted on that stretch and, with OUT, writes its
list of stops: one row per stop, stamped with its start, with the reason as `signal`
and the length in seconds as `value`.
"""

import csv
import math
import sys
from collections import defaultdict
from datetime import date, datetime, timedelta

HEADER = "timestamp,entity,signal,value,unit"
STAMP = "%Y-%m-%d %H:%M"
WEEK = 7 * 86400
# The brick plant's shift, by weekday, in minutes (../make_observations.py).
SHIFT = {0: 495, 1: 495, 2: 480, 3: 495, 4: 465}

# The kinds that the models name: those with the most time.
BRICK = ["MECHANICAL FAILURE", "AUTOMATION FAILURE", "MANUAL BRICK HANDLING", "CLEANING"]
PACKAGING = ["A_001", "A_101", "A_006", "A_010"]
# No stop of the station: nothing to make, a changeover, a check while it is planned.
NOT_ITS_OWN = ["NO PRODUCTION SCHEDULE", "MATERIAL CHANGEOVER", "QUALITY CONTROL"]

Stops = dict[str, list[float]]


def fit(stops: Stops, running: float, named: list[str], left_out: list[str]) -> None:
    """Prints how often each named kind of stop comes and how long it takes, and the
    same for all others together, but for those that the model does not describe."""
    kinds = {reason: stops.pop(reason) for reason in named}
    for reason in left_out:
        stops.pop(reason, None)
    kinds[f"the other {len(stops)}"] = [x for lengths in stops.values() for x in lengths]
    print(f"running {running / 3600:.1f} h")
    for reason, lengths in kinds.items():
        n = len(lengths)
        logs = [math.log(x) for x in lengths if x > 0]
        mean = sum(logs) / len(logs)
        sigma = math.sqrt(sum((x - mean) ** 2 for x in logs) / (len(logs) - 1))
        print(
            f"{reason:24} {n:5} stops, one in {running / n / 60:6.1f} min of work,"
            f" {sum(lengths) / n / 60:5.2f} min long, sigma {sigma:.2f}"
        )


def brick(path: str, daily: str, first: str, last: str, out: str | None) -> None:
    lines = [HEADER]
    stops: Stops = defaultdict(list)
    with open(daily, newline="", encoding="utf-8-sig") as f:
        days = [r["date"] for r in csv.DictReader(f) if first <= r["date"] <= last]
    running = 60.0 * sum(SHIFT[date.fromisoformat(day).weekday()] for day in days)
    with open(path, newline="", encoding="utf-8-sig") as f:
        log = [r for r in csv.DictReader(f) if r["StopStartTime"]]
    for r in sorted(log, key=lambda r: r["StopStartTime"]):
        if r["StopStartTime"][:10] not in days:
            continue
        start = datetime.strptime(r["StopStartTime"], STAMP)
        # The same word can be planned or not: only then does the reason say which.
        planned = r["StopType"] != "Unplanned"
        reason = r["Stop"] + (" (unplanned)" if r["Stop"] == "CLEANING" and not planned else "")
        seconds = 60 * float(r["StopDuration(min)"])
        stops[reason].append(seconds)
        running -= seconds
        lines.append(f"{start.isoformat()},Extruder,{reason},{seconds:.0f},s")
    fit(stops, running, BRICK, NOT_ITS_OWN)
    write(out, lines)


def packaging(path: str, first: str, last: str, out: str | None) -> None:
    rows = []
    with open(path, newline="", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["equipment_ID"] == "s_2":
                rows.append((float(r["start"]), float(r["end"]), r["type"], r["alarm"]))
    rows.sort()
    begin = min(row[0] for row in rows) // WEEK + int(first)
    end = begin + int(last) - int(first)
    # The log has a new row whenever a counter is read: rows of the same alarm that
    # follow each other within a second are one stop.
    held: list[list] = []
    for start, stop, kind, alarm in rows:
        if not begin <= start // WEEK <= end:
            continue
        if held and held[-1][2:] == [kind, alarm] and start - held[-1][1] < 1:
            held[-1][1] = stop
        else:
            held.append([start, stop, kind, alarm])
    # A clock of its own, which stands still while the machine waits, is switched off
    # or is in scheduled downtime: what is left is work and stops.
    clock = 0.0
    running = 0.0
    origin = datetime(2021, 1, 4)
    lines = [HEADER]
    stops: Stops = defaultdict(list)
    for start, stop, kind, alarm in held:
        if kind == "downtime":
            at = origin + timedelta(milliseconds=round(1000 * clock))
            lines.append(f"{at.isoformat(timespec='milliseconds')},s_2,{alarm},{stop - start:.3f},s")
            stops[alarm].append(stop - start)
        elif kind in ("production", "performance_loss"):
            running += stop - start
        else:
            continue
        clock += stop - start
    fit(stops, running, PACKAGING, [])
    print(f"the list lasts {clock / 3600:.1f} h")
    write(out, lines)


def write(out: str | None, lines: list[str]) -> None:
    if out is not None:
        with open(out, "w", newline="", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n")


def main() -> None:
    command, *given = sys.argv[1:]
    if command == "brick":
        brick(*given[:4], given[4] if len(given) > 4 else None)
    elif command == "packaging":
        packaging(*given[:3], given[3] if len(given) > 3 else None)
    else:
        sys.exit(f"unknown command {command}")


main()
