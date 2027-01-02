"""ADR-0077 §9 with the command itself: the first 20 lines of ADR-0073's `lines.csv`, 21 days
of eight hours and one that is judged, ten times over with other days. `results-trial.txt` has what it printed.

The plant is the line with its true times, run by taktsim with a list of stops drawn here, so
the truth is known: the same run again with one of them left out, or with the slowest station
10 % slower. The model has its own stops, which are not drawn, and the cycle times of

- `fitted`: `fitted.csv`, what the search of `calibrate` finds on each line, from 20 days as in
  ADR-0073 §8: the values that `calibrate_finds_200_lines_again` prints of the first 20 lines
  (crates/taktsim-run/tests/calibrate_recovery.rs). No day of this trial was fitted;
- `near`: the true ones, each up to 1 % off.

The twenty ordinary days are `shared` by the ten judged ones of a line, each played right after them,
as §9 has it, or each judged day has its `own`.

Needs `taktsim` on the PATH and nothing else. On 4 cores the first takes a few minutes, the second about 20:

    python3 -I trial.py missing 10 fitted shared
    python3 -I trial.py costs 1 fitted shared   # the 20 longest stops of one day of each line
"""
import concurrent.futures, csv, datetime, json, os, random, statistics, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
START = datetime.datetime(2026, 3, 2, 6)
DAYS = 22  # The first starts empty, twenty are ordinary, the last one is judged.
STOPS = 20  # The command's own limit: it tries the longest ones.


def lines(path=("..", "adr-0073", "lines.csv")):
    """The cycle time, the work between two stops and the length of one, of each station of 20 lines."""
    with open(os.path.join(HERE, *path)) as file:
        rows = [[float(x) for x in row] for row in list(csv.reader(file))[1:]]
    return [[row[2:5] for row in rows if row[0] == i] for i in range(20)]


def model(name, times, recorded=None):
    text = ['format: "1.0"', f"model: {{name: {name}}}",
            'experiment: {type: terminating, start: "2026-03-02T06:00:00Z", horizon: %dd}' % DAYS, "components:",
            '  - {id: day, type: ShiftCalendar, pattern: [{shift: day, days: [mon, tue, wed, thu, fri, sat, sun], from: "06:00", to: "14:00"}]}',
            "  - {id: source, type: Source}"]
    flow = ["source"]
    for m, (cycle, every, lasts) in enumerate(times):
        if m:
            text.append(f"  - {{id: r{m}, type: Buffer, capacity: 8 parts}}")
            flow.append(f"r{m}")
        text.append(f"  - {{id: m{m}, type: Machine, cycle_time: {{dist: lognormal, mean: {cycle:.4f}s, sigma: 0.1}}, stops: [{{stop: jam, every: {{running_time: {{dist: exponential, mean: {every}s}}}}, duration: {{dist: lognormal, mean: {lasts}s, sigma: 0.8}}}}]}}")
        flow.append(f"m{m}")
    stations = ", ".join(f"m{m}" for m in range(len(times)))
    text += ["  - {id: sink, type: Sink}", "flow:", f"  - [{', '.join(flow)}, sink]", "shifts:",
             f"  - {{calendar: day, applies_to: [{stations}], work: pause, repairs: pause}}"]
    if recorded is not None:
        text.append("recorded: " + json.dumps(recorded))
    return "\n".join(text) + "\n"


def taktsim(folder, *args):
    done = subprocess.run(["taktsim", *args, "--format", "json"], cwd=folder, capture_output=True, text=True)
    if done.returncode not in (0, 5):
        raise RuntimeError(done.stderr[-800:])
    return json.loads(done.stdout)


def draw(times, rng):
    """(day, second of the shift, station, seconds), as often as the line's own stops come."""
    stops = []
    for m, (_, every, lasts) in enumerate(times):
        for day in range(DAYS):
            at = rng.expovariate(1 / every)
            while at < 28800:
                long = max(5, round(lasts * rng.lognormvariate(-0.32, 0.8)))
                if at + long < 28800:
                    stops.append((day, round(at), m, long))
                at += long + rng.expovariate(1 / every)
    return sorted(stops)


def stamp(day, second):
    return (START + datetime.timedelta(days=day, seconds=second)).strftime("%Y-%m-%dT%H:%M:%SZ")


def made(folder, times, stops, seed):
    """What the plant makes on each day."""
    recorded = [{"at": f"m{m}", "stop": "jam", "times": [{"from": stamp(d, s), "lasts": f"{long}s"} for d, s, at, long in stops if at == m]} for m in range(len(times))]
    with open(os.path.join(folder, "plant.yaml"), "w") as file:
        file.write(model("plant", times, recorded))
    with tempfile.TemporaryDirectory() as store:
        ran = taktsim(folder, "run", "plant.yaml", "--seed", str(seed), "--no-traces", "--store", store)
    rates = [next(x for x in shift["metrics"] if x["name"] == "throughput(sink)")["values"][0]["value"] for shift in ran["shifts"]]
    return [round(rate * 28800) for rate in rates]


def ask(folder, counts, stops, count, *more):
    rows = [(stamp(d, s), f"M{m},jam,{long},s") for d, s, m, long in stops] + [(stamp(d, 28799), f"Line,good,{n},parts") for d, n in enumerate(counts)]
    with open(os.path.join(folder, "data.csv"), "w") as file:
        file.write("timestamp,entity,signal,value,unit\n" + "".join(f"{at},{rest}\n" for at, rest in sorted(rows)))
    checks = ["format: taktsim-checks/1", "periods: {calendar: day}", "checks:",
              "  - {metric: throughput(sink), data: {entity: Line, signal: good, kind: events}, threshold: {relative: 5%}}"]
    checks += [f'  - {{metric: "stops(m{m})[stop=jam]", data: {{entity: M{m}, signal: jam, kind: events}}, threshold: {{relative: 30%}}}}' for m in range(count)]
    with open(os.path.join(folder, "checks.yaml"), "w") as file:
        file.write("\n".join(checks) + "\n")
    return taktsim(folder, "stop-costs", "line.yaml", "data.csv", "--checks", "checks.yaml", *more)


def near(i, times):
    off = random.Random(7700 + i)
    return [[cycle * off.uniform(0.99, 1.01), every, lasts] for cycle, every, lasts in times]


def case(i, j, source, days, folder):
    """Writes the model; the true times, the stops and the seed of judged day j of line i."""
    times = lines()[i]
    with open(os.path.join(folder, "line.yaml"), "w") as file:
        file.write(model("line", lines(("fitted.csv",))[i] if source == "fitted" else near(i, times)))
    drawn = lambda j: draw(times, random.Random(77_000 + 100 * i + j))
    stops, seed = drawn(j), 500_000 + 100 * i + j
    if days == "shared":
        # The same stops and the same seed make the same ordinary days.
        stops = [stop for stop in drawn(0) if stop[0] < DAYS - 1] + [stop for stop in stops if stop[0] == DAYS - 1]
        seed = 500_000 + 100 * i
    return times, stops, seed


def missing_on(i, j, source, days):
    with tempfile.TemporaryDirectory() as folder:
        times, stops, seed = case(i, j, source, days, folder)
        normal = made(folder, times, stops, seed)
        worst = max(range(len(times)), key=lambda m: times[m][0] * (1 + times[m][2] / times[m][1]))
        slow = [[cycle * (1.1 if m == worst else 1), *rest] for m, (cycle, *rest) in enumerate(times)]
        # The days before are as they were; only the last one is slower.
        slower = normal[:-1] + made(folder, slow, stops, seed)[-1:]
        rows = []
        for counts in (normal, slower):
            said = ask(folder, counts, stops, len(times), "--max-stops", "0")
            lost = normal[-1] - counts[-1]
            gap = said.get("missing")
            held = gap is not None and gap["lower"] <= lost <= gap["upper"]
            rows.append((i, said["answer"], held, lost, gap and gap["upper"] - gap["value"], any(w["type"] == "stop_costs.uneven_days" for w in said["warnings"]), said.get("reason")))
        return rows


def pooled(job, asked):
    with concurrent.futures.ThreadPoolExecutor(int(os.environ.get("JOBS", os.cpu_count()))) as pool:
        return list(pool.map(lambda args: job(*args), asked))


def missing(judged, source, days):
    both = pooled(missing_on, [(i, j, source, days) for i in range(20) for j in range(judged)])
    for name, rows in (("as it is", [one[0] for one in both]), ("10 % slower", [one[1] for one in both])):
        told = [row for row in rows if row[1] != "cannot_tell_yet"]
        count = lambda word: sum(row[1] == word for row in rows)
        print(f"{name}: {len(rows)} days, {len(told)} with an answer on {len({row[0] for row in told})} lines; missing {count('missing')}, "
              f"more_than_explained {count('more_than_explained')}; the interval holds the true loss on {sum(row[2] for row in told)}; "
              f"lost {statistics.mean(row[3] for row in rows):.1f} parts on average, +/- {statistics.mean(row[4] for row in told):.1f}; uneven_days on {sum(row[5] for row in told)}")
        for row in sorted({(row[0], row[6]) for row in rows if row[1] == "cannot_tell_yet"}):
            print(f"  no answer on line {row[0]}: {row[1]}")


def costs_on(i, j, source, days):
    """(line, held, said, true) of each stop of a judged day."""
    rows = []
    with tempfile.TemporaryDirectory() as folder:
        times, stops, seed = case(i, j, source, days, folder)
        normal = made(folder, times, stops, seed)
        said = ask(folder, normal, stops, len(times), "--max-stops", str(STOPS))
        day = [k for k, stop in enumerate(stops) if stop[0] == DAYS - 1]
        for stop in said["stops"]:
            if "cost" not in stop:
                continue
            out = day[stop["number"] - 1]
            truth = made(folder, times, stops[:out] + stops[out + 1:], seed)[-1] - normal[-1]
            cost = stop["cost"]
            # A cost that is the same in every run has no interval: then it is the value, to a part.
            lower, upper = cost.get("lower", cost["value"] - 0.5), cost.get("upper", cost["value"] + 0.5)
            rows.append((i, lower <= truth <= upper, cost["value"], truth))
    return rows


def costs(judged, source, days):
    rows = sum(pooled(costs_on, [(i, j, source, days) for i in range(20) for j in range(judged)]), [])
    for i in range(20):
        of = [row[1] for row in rows if row[0] == i]
        print(f"line {i}: {len(of)} stops, the interval holds {sum(of)}")
    held = sum(row[1] for row in rows)
    print(f"costs: {len(rows)} stops, {statistics.mean(row[2] for row in rows):.2f} parts on average, truly {statistics.mean(row[3] for row in rows):.2f}; "
          f"off by {statistics.mean(abs(row[2] - row[3]) for row in rows):.2f}; the interval holds {held} ({100 * held / len(rows):.1f} %)")


if __name__ == "__main__":
    {"missing": missing, "costs": costs}[sys.argv[1]](int(sys.argv[2]), *sys.argv[3:5])
