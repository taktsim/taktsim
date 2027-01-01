#!/usr/bin/env python3
"""Turns the event log of the University of Trier's model factory into a taktsim
model, its order lists and its observations. Standard library only.

    python3 -I make_model.py LOG OUT

LOG is `MainProcess.xes` of the cleaned event log
(https://doi.org/10.6084/m9.figshare.20130794, version 6, CC BY 4.0). OUT gets, for the
two runs the model is fitted on (`fit-1`, `fit-2`) and the two it is checked against
(`test-1`, `test-2`), a model, the order list it reads, the observations, `jobs-*.csv`, the
measured times of each job, and `finished-*.csv`, when each was finished.

A job is one execution of a process in the log. What happens to it at a place starts
when the job has asked for the place and the place has finished the job before, and ends
when its last operation there is complete.
"""

import csv
import math
import statistics
import sys
import xml.etree.ElementTree as ElementTree
from collections import defaultdict
from datetime import datetime, timedelta
from pathlib import Path

NS = "{http://www.xes-standard.org/}"
RUNS = {
    "fit-1": ("2021-06-25T14:24", 99),
    "fit-2": ("2021-06-30T15:25", 98),
    "test-1": ("2021-07-01T10:20", 98),
    "test-2": ("2021-07-01T18:48", 92),
}
FIT = ("fit-1", "fit-2")
STORE, GRIP_IN, GRIP_OUT = "hbw_2", "vgr_2", "vgr_1"
STATIONS = ["ov_1", "wt_1", "mm_1", "sm_1", "pm_1", "ov_2", "wt_2", "mm_2", "sm_2", "dm_2"]
LEFT = ["101", "103", "105", "109", "1107"]
RIGHT = ["102", "104", "108", "1106"]
# The entities of the observations, with the model's station for each.
OBSERVED = {"infeed": "infeed", "ov_1": "oven-1", "mm_1": "mill-1", "ov_2": "oven-2", "mm_2": "mill-2"}


def read(path):
    """The operations of the log, by job, in the order they were asked for."""
    jobs = defaultdict(dict)
    for event in ElementTree.parse(path).getroot().iter(NS + "event"):
        a = {c.get("key"): c.get("value") for c in event if c.get("key")}
        op = jobs[a["case"]].setdefault(
            int(a["event_id"]), {"place": a["org:resource"], "what": a["concept:name"]}
        )
        op[a["lifecycle:transition"]] = datetime.fromisoformat(a["time:timestamp"])
        if a["lifecycle:transition"] == "complete":
            op["ok"] = a["lifecycle:state"] == "success"
    done = {}
    for job, ops in jobs.items():
        ops = [o for o in ops.values() if "scheduled" in o]
        if ops:
            done[job] = sorted(ops, key=lambda o: o["scheduled"])
    return done


def visits(jobs):
    """Per place, the visits of its jobs: (from, to, job)."""
    found = defaultdict(list)
    for job, ops in jobs.items():
        for place in STATIONS + ["hw_1"]:
            here = [o for o in ops if o["place"] == place and "complete" in o]
            if here:
                found[place].append([here[0]["scheduled"], here[-1]["complete"], job])
        first = ops[0]
        if first["place"] == STORE and "complete" in first:
            # The rack is free again once the empty carrier is back in it.
            rest = [
                o["complete"]
                for o in ops[:5]
                if "complete" in o
                and (o["place"] == STORE or (o["place"] == GRIP_IN and o is ops[1]))
            ]
            found["infeed"].append([first["scheduled"], max(rest), job])
    for place, times in found.items():
        times.sort(key=lambda v: (v[1], v[0]))
        for before, visit in zip(times, times[1:]):
            visit[0] = min(max(visit[0], before[1]), visit[1])
    return found


def seconds(visit):
    return (visit[1] - visit[0]).total_seconds()


def kind(job):
    return job.split("_")[1]


def spread(times):
    """A lognormal with the mean and the spread of `times`, as the model writes it."""
    mean = statistics.mean(times)
    sigma = statistics.pstdev([math.log(max(t, 1)) for t in times])
    return f"{{dist: lognormal, mean: {mean:.1f}s, sigma: {max(sigma, 0.01):.2f}}}"


def main():
    log, out = read(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    runs = {}
    for name, (start, minutes) in RUNS.items():
        begin = datetime.fromisoformat(start)
        end = begin + timedelta(minutes=minutes)
        runs[name] = (begin, end, {j: o for j, o in log.items() if begin <= o[0]["scheduled"] < end})

    fitted, moves = defaultdict(lambda: defaultdict(list)), []
    for name in FIT:
        jobs = runs[name][2]
        for place, times in visits(jobs).items():
            for visit in times:
                ops = jobs[visit[2]]
                if place == "infeed" and not ops[0].get("ok"):
                    continue
                fitted[place][kind(visit[2])].append(seconds(visit))
        for ops in jobs.values():
            moves += [
                (o["complete"] - o["start"]).total_seconds()
                for o in ops
                if o["place"] == GRIP_OUT and o.get("ok") and "start" in o
            ]
    move = spread(moves)

    def every(place):
        return [t for times in fitted[place].values() for t in times]

    def machine(name, place):
        by = fitted[place]
        text = f"  - id: {name}\n    type: Machine\n    cycle_time: {spread(every(place))}\n"
        lines = [f"      v{v}: {spread(t)}" for v, t in sorted(by.items()) if len(t) >= 3]
        if place != "infeed" and len(lines) > 1:
            text += "    cycle_time_by_variant:\n" + "\n".join(lines) + "\n"
        return text

    def quoted(variants):
        return " or ".join(f"variant == 'v{v}'" for v in variants)

    for name, (begin, end, jobs) in runs.items():
        minutes = RUNS[name][1]
        jobs = {j: o for j, o in jobs.items() if kind(j) in LEFT + RIGHT}
        with open(out / f"orders-{name}.csv", "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["id", "variant", "quantity", "release", "due"])
            for job, ops in sorted(jobs.items(), key=lambda j: j[1][0]["scheduled"]):
                w.writerow([job.replace("_", "-"), "v" + kind(job), 1,
                            ops[0]["scheduled"].strftime("%Y-%m-%dT%H:%M"), begin.strftime("%Y-%m-%d")])
        found = visits(jobs)
        rows = []
        for place, entity in OBSERVED.items():
            now = begin
            rows.append((begin, entity, "state", 0, "1"))
            for start, stop, _ in found[place]:
                start, stop = max(start, now), min(stop, end)
                if stop > start:
                    rows += [(start, entity, "state", 1, "1"), (stop, entity, "state", 0, "1")]
                    now = stop
            rows.append((end, entity, "state", 0, "1"))
        reviewed = {j: v for *v, j in found["hw_1"]}
        for start, _ in reviewed.values():
            if start < end:
                rows.append((start, "factory", "reviewed", 1, "parts"))
        rows.sort(key=lambda r: r[0])
        with open(out / f"observed-{name}.csv", "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["timestamp", "entity", "signal", "value", "unit"])
            w.writerows([r[0].isoformat(timespec="milliseconds"), *r[1:]] for r in rows)
        with open(out / f"jobs-{name}.csv", "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["order", "released", "taken_in", "at_review"])
            fed = {j: v for *v, j in found["infeed"]}
            since = lambda t: f"{(t - begin).total_seconds():.0f}"
            for job, ops in sorted(jobs.items(), key=lambda j: j[1][0]["scheduled"]):
                w.writerow([job.replace("_", "-"), since(ops[0]["scheduled"]),
                            since(fed[job][1]) if job in fed and ops[0].get("ok") else "",
                            since(reviewed[job][0]) if job in reviewed else ""])
        # To the second, as `jobs-*.csv` has it.
        finished = sorted(
            (round((visit[0] - begin).total_seconds()), job.replace("_", "-"))
            for job, visit in reviewed.items()
            if job in jobs
        )
        with open(out / f"finished-{name}.csv", "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["timestamp", "entity", "signal", "value", "unit"])
            w.writerows([(begin + timedelta(seconds=at)).isoformat(), job, "finished", 1, "parts"]
                        for at, job in finished)
        (out / f"factory-{name}.yaml").write_text(f"""\
# The model factory of the University of Trier, run `{name}`, written by make_model.py.
# Jobs leave the rack one at a time (infeed), then a carrier takes each to one of two
# lines by its kind; `v104` visits both. Every line ends at the review. One gripper makes
# three kinds of move: into the left line (lift), from the right line to it (across), and to
# the review (out).
format: "1.0"
model: {{name: model-factory-{name}, seed: 1}}
experiment: {{type: terminating, start: "{begin.isoformat()}+02:00", horizon: {minutes}min}}
orders: {{from: orders-{name}.csv}}
components:
  - {{id: jobs, type: Source, releases: orders, variants: [{", ".join("v" + v for v in LEFT + RIGHT)}]}}
{machine("infeed", "infeed")}\
  - {{id: gripper, type: Equipment, count: 1}}
  - {{id: lift, type: Machine, cycle_time: {move}, uses: gripper}}
{machine("oven-1", "ov_1")}{machine("table-1", "wt_1")}{machine("mill-1", "mm_1")}{machine("sorter-1", "sm_1")}{machine("punch-1", "pm_1")}\
{machine("oven-2", "ov_2")}{machine("table-2", "wt_2")}{machine("mill-2", "mm_2")}{machine("sorter-2", "sm_2")}{machine("drill-2", "dm_2")}\
  - {{id: across, type: Machine, cycle_time: {move}, uses: gripper}}
  - {{id: out, type: Machine, cycle_time: {move}, uses: gripper}}
  - {{id: review, type: Sink}}
flow:
  - [jobs, infeed]
  - {{from: infeed, to: lift, when: "{quoted(LEFT)}"}}
  - {{from: infeed, to: oven-2}}
  - [lift, oven-1, table-1, mill-1, sorter-1]
  - {{from: sorter-1, to: punch-1, when: "{quoted(["103", "104", "109", "1107"])}"}}
  - {{from: sorter-1, to: out}}
  - [oven-2, table-2, mill-2, sorter-2]
  - {{from: sorter-2, to: across, when: "variant == 'v104'"}}
  - {{from: sorter-2, to: drill-2, when: "{quoted(["102", "1106"])}"}}
  - {{from: sorter-2, to: out}}
  - [across, table-1]
  - [punch-1, out]
  - [drill-2, out, review]
""", encoding="utf-8")


if __name__ == "__main__":
    main()
