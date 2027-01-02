//! ADR-0077's trials: how often a replayed day is wrongly said to miss parts, how often a slower
//! station is found, and how close the parts that each stop cost come to what it really cost.
//! `results.txt` has what it printed.
//!
//! The plant is invented: four stations with eight places between each two, a stop about every
//! 150 minutes of running time at each, 8 minutes of work on average, and either somebody at every
//! station or one fitter for all. A "real" plant is this line with seeds that no replay uses, so what a
//! stop really cost is known: the same days are played again without it. The replay sees only the
//! list of stops and the count of each day. This is a sketch of the method, not the code of
//! taktsim. It needs only the standard library:
//!
//!     rustc --edition 2024 -O simulate.rs -o /tmp/simulate && /tmp/simulate       # about 4 minutes on four cores
//!
//! The numbers may differ a little on another platform, as it uses the platform's math functions.
//! `line.yaml` is the same line for taktsim, to check this small simulator against.
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

const S: usize = 4;
const CYCLE: [f64; S] = [50.0, 54.0, 60.0, 52.0];
const PLACES: usize = 8;
const REPLAYS: u64 = 20;

struct Rng(u64);
impl Rng {
    fn new(seed: u64, stream: u64) -> Self {
        let mut r =
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ stream.wrapping_mul(0xD1B5_4A32_D192_ED03));
        r.next();
        r
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        ((self.next() >> 11) as f64 + 0.5) / 9_007_199_254_740_992.0
    }
    fn normal(&mut self) -> f64 {
        (-2.0 * self.unit().ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }
    fn lognormal(&mut self, mean: f64, sigma: f64) -> f64 {
        mean * (sigma * self.normal() - sigma * sigma / 2.0).exp()
    }
}

#[derive(Clone, Copy)]
enum Length {
    Work(f64),
    Until(f64),
}
#[derive(Clone, Copy)]
struct Stop {
    at: usize,
    from: f64,
    length: Length,
    fitter: bool,
}
#[derive(Clone, Copy, Debug)]
struct Row {
    at: usize,
    from: f64,
    end: f64,
    work: f64,
    nr: usize,
}

/// What makes the stops: running time, as in the plant, or a list of clock times.
enum Stops<'a> {
    Drawn {
        without: Option<(usize, usize)>,
        fitter: bool,
    },
    List(&'a [Stop]),
}

struct Station {
    rem: Option<f64>,
    done: bool,
    going: bool,
    since: f64,
    version: u32,
    stop: Option<(Stop, f64, usize)>,
    due: VecDeque<(Stop, usize)>,
    to_run: f64,
    nr: usize,
}
impl Station {
    /// Counts the work done until now, and holds the unit.
    fn hold(&mut self, now: f64) {
        if self.going {
            let ran = now - self.since;
            self.rem = self.rem.map(|r| r - ran);
            self.to_run -= ran;
            self.going = false;
            self.version += 1;
        }
    }
}

/// `slow`: the factor on the cycle times of a station on one day. Returns the parts of each day and the stops.
fn play(
    seed: u64,
    hours: &[f64],
    cycle: [f64; S],
    slow: Option<(usize, usize, f64)>,
    stops: &Stops,
) -> (Vec<u32>, Vec<Row>) {
    let days = hours.len();
    let ends: Vec<f64> = (1..=days)
        .map(|d| hours[..d].iter().sum::<f64>() * 3600.0)
        .collect();
    let end = ends[days - 1];
    let day = |now: f64| ends.iter().take_while(|e| **e <= now).count();
    let mut cyc: Vec<Rng> = (0..S).map(|i| Rng::new(seed, 100 + i as u64)).collect();
    let mut gap: Vec<Rng> = (0..S).map(|i| Rng::new(seed, 200 + i as u64)).collect();
    let mut dur: Vec<Rng> = (0..S).map(|i| Rng::new(seed, 300 + i as u64)).collect();
    let mut st: Vec<Station> = (0..S)
        .map(|i| Station {
            rem: None,
            done: false,
            going: false,
            since: 0.0,
            version: 0,
            stop: None,
            due: VecDeque::new(),
            to_run: if matches!(stops, Stops::Drawn { .. }) {
                -9000.0 * gap[i].unit().ln()
            } else {
                f64::INFINITY
            },
            nr: 0,
        })
        .collect();
    let mut buf = [0usize; S];
    let (mut out, mut rows) = (vec![0u32; days], Vec::<Row>::new());
    // (time as an ordered integer of microseconds, order, kind, station or stop, version)
    let mut q: BinaryHeap<Reverse<(i64, u64, u8, usize, u32)>> = BinaryHeap::new();
    let mut order = 0u64;
    let us = |t: f64| (t * 1e6).round() as i64;
    macro_rules! push {
        ($t:expr, $k:expr, $i:expr, $v:expr) => {{
            order += 1;
            q.push(Reverse((us($t), order, $k, $i, $v)));
        }};
    }
    if let Stops::List(l) = stops {
        for (j, s) in l.iter().enumerate() {
            push!(s.from, 2, j, 0);
        }
    }
    let mut wait: VecDeque<usize> = VecDeque::new();
    let mut fitter_at: Option<usize> = None;
    push!(0.0, 9, 0, 0);
    while let Some(Reverse((t, _, kind, i, v))) = q.pop() {
        let now = t as f64 / 1e6;
        if now >= end {
            break;
        }
        // 1: work of station i goes on to here; 2: stop i of the list begins; 3: the stop of station i is over
        if kind == 1 {
            if st[i].version != v {
                continue;
            }
            st[i].hold(now);
            if st[i].rem.unwrap() <= 2e-6 {
                st[i].rem = None;
                st[i].done = true;
            }
            if st[i].to_run <= 2e-6 {
                let Stops::Drawn { without, fitter } = stops else {
                    unreachable!()
                };
                let work = dur[i].lognormal(480.0, 0.8);
                let left_out = *without == Some((i, st[i].nr));
                let s = Stop {
                    at: i,
                    from: now,
                    length: Length::Work(if left_out { 0.0 } else { work }),
                    fitter: *fitter && !left_out,
                };
                let nr = st[i].nr;
                st[i].nr += 1;
                st[i].to_run = -9000.0 * gap[i].unit().ln();
                st[i].due.push_back((s, nr));
            }
        } else if kind == 2 {
            let Stops::List(l) = stops else {
                unreachable!()
            };
            st[l[i].at].due.push_back((l[i], i));
        } else if kind == 3 {
            let (s, began, nr) = st[i].stop.take().unwrap();
            if s.fitter {
                fitter_at = None;
            }
            rows.push(Row {
                at: i,
                from: s.from,
                end: now,
                work: now - began,
                nr,
            });
        }
        // the next stop of a station, once the one before is over
        for i in 0..S {
            while st[i].stop.is_none() {
                let Some((s, nr)) = st[i].due.pop_front() else {
                    break;
                };
                if let Length::Until(e) = s.length {
                    if e <= now {
                        continue;
                    }
                }
                st[i].hold(now);
                st[i].stop = Some((s, now, nr));
                if s.fitter {
                    wait.push_back(i);
                } else {
                    push!(
                        match s.length {
                            Length::Work(w) => now + w,
                            Length::Until(e) => e,
                        },
                        3,
                        i,
                        0
                    );
                }
            }
        }
        if fitter_at.is_none() {
            if let Some(i) = wait.pop_front() {
                fitter_at = Some(i);
                let (s, began, _) = st[i].stop.as_mut().unwrap();
                *began = now;
                let Length::Work(w) = s.length else {
                    unreachable!()
                };
                push!(now + w, 3, i, 0);
            }
        }
        // units move, from the end of the line
        loop {
            let mut moved = false;
            for i in (0..S).rev() {
                if st[i].done && (i == S - 1 || buf[i + 1] < PLACES) {
                    st[i].done = false;
                    moved = true;
                    if i == S - 1 {
                        out[day(now)] += 1;
                    } else {
                        buf[i + 1] += 1;
                    }
                }
                if st[i].stop.is_none()
                    && !st[i].done
                    && st[i].rem.is_none()
                    && (i == 0 || buf[i] > 0)
                {
                    if i > 0 {
                        buf[i] -= 1;
                    }
                    let f = match slow {
                        Some((d, at, f)) if at == i && d == day(now) => f,
                        _ => 1.0,
                    };
                    st[i].rem = Some(cyc[i].lognormal(cycle[i], 0.1) * f);
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        for i in 0..S {
            if st[i].stop.is_none() && st[i].rem.is_some() && !st[i].going {
                st[i].going = true;
                st[i].since = now;
                let d = st[i].rem.unwrap().min(st[i].to_run);
                let (w, v) = (now + d.max(0.0), st[i].version);
                push!(w, 1, i, v);
            }
        }
    }
    for i in 0..S {
        if let Some((s, began, nr)) = &st[i].stop {
            rows.push(Row {
                at: i,
                from: s.from,
                end,
                work: end - began,
                nr: *nr,
            });
        }
    }
    rows.sort_by(|a, b| a.from.total_cmp(&b.from));
    (out, rows)
}

/// Student's t, both sides: the value that 1 - `alpha` of the distribution lie within.
fn t_value(df: f64, alpha: f64) -> f64 {
    let pdf = |x: f64| (1.0 + x * x / df).powf(-(df + 1.0) / 2.0);
    let n = 200_000;
    let h = 1.0 / n as f64;
    // the whole half-line through x = u / (1 - u)
    let g = |u: f64| pdf(u / (1.0 - u)) / ((1.0 - u) * (1.0 - u));
    let all: f64 = (0..n).map(|i| g((i as f64 + 0.5) * h)).sum();
    let mut sum = 0.0;
    for i in 0..n {
        sum += g((i as f64 + 0.5) * h);
        if sum >= (1.0 - alpha) * all {
            let u = (i as f64 + 1.0) * h;
            return u / (1.0 - u);
        }
    }
    unreachable!()
}
fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}
fn sd(x: &[f64]) -> f64 {
    let m = mean(x);
    (x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (x.len() as f64 - 1.0)).sqrt()
}

fn as_recorded(rows: &[Row]) -> Vec<Stop> {
    rows.iter()
        .map(|r| Stop {
            at: r.at,
            from: r.from,
            length: Length::Until(r.end),
            fitter: false,
        })
        .collect()
}
/// The list without row `out`. What began while the one fitter was still at an earlier stop, and ended after
/// it, waited for them; without the earlier stop it ends sooner by what is left of that wait.
fn shortened(rows: &[Row], out: usize) -> Vec<Stop> {
    let (mut free, mut free_without) = (f64::MIN, f64::MIN);
    let mut list = Vec::new();
    for (j, r) in rows.iter().enumerate() {
        let waited = if r.end > free {
            free.max(r.from)
        } else {
            r.from
        };
        let work = r.end - waited;
        free = free.max(r.end);
        if j == out {
            continue;
        }
        let end = if waited > r.from {
            free_without.max(r.from) + work
        } else {
            r.end
        };
        free_without = free_without.max(end);
        list.push(Stop {
            at: r.at,
            from: r.from,
            length: Length::Until(end),
            fitter: false,
        });
    }
    list
}
fn replay(list: &[Stop], hours: &[f64], cycle: [f64; S], seed: u64) -> Vec<Vec<f64>> {
    let runs: Vec<_> = (0..REPLAYS)
        .map(|n| play(seed + n, hours, cycle, None, &Stops::List(list)).0)
        .collect();
    (0..hours.len())
        .map(|d| runs.iter().map(|r| f64::from(r[d])).collect())
        .collect()
}
/// `n` cases on four threads, in order.
fn cases<T: Send>(n: u64, f: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let mut all: Vec<(u64, T)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..4)
            .map(|k| {
                let f = &f;
                s.spawn(move || {
                    (0..n)
                        .filter(|c| c % 4 == k)
                        .map(|c| (c, f(c)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}
fn off(f: f64) -> [f64; S] {
    let mut c = CYCLE;
    c[2] *= f;
    c
}

#[derive(Clone, Copy)]
struct Case {
    p: usize,
    model: [f64; S],
    slow: f64,
    unlogged: f64,
    last: f64,
    mixed: bool,
}
const GOOD: Case = Case {
    p: 10,
    model: CYCLE,
    slow: 1.0,
    unlogged: 0.0,
    last: 8.0,
    mixed: false,
};
/// The 95 % point of chi squared over its degrees of freedom, p - 1.
fn uneven(p: usize) -> f64 {
    match p {
        5 => 9.488 / 4.0,
        10 => 16.919 / 9.0,
        20 => 30.144 / 19.0,
        _ => unreachable!(),
    }
}

/// Is a part missing? Day 0 starts empty and is left out, then `p` ordinary days, then the judged one.
fn missing(name: &str, case: &Case, n: u64) {
    let Case {
        p,
        model,
        slow,
        unlogged,
        last,
        mixed,
    } = *case;
    let mut hours = vec![8.0; p + 2];
    if mixed {
        for d in 1..=p {
            hours[d] = [8.0, 4.0, 8.0, 12.0][d % 4];
        }
    }
    hours[p + 1] = last;
    let hours = &hours[..];
    let (t_sim, t_days) = (
        t_value(REPLAYS as f64 - 1.0, 0.05),
        t_value(p as f64 - 1.0, 0.05),
    );
    let r = cases(n, |c| {
        let real = 1_000_000 + c;
        let (made, rows) = play(
            real,
            hours,
            CYCLE,
            if slow > 1.0 {
                Some((p + 1, 2, slow))
            } else {
                None
            },
            &Stops::Drawn {
                without: None,
                fitter: true,
            },
        );
        // what the slower station really cost: the same stops, at the same times, at its usual speed
        let lost =
            f64::from(play(real, hours, CYCLE, None, &Stops::List(&as_recorded(&rows))).0[p + 1])
                - f64::from(made[p + 1]);
        let mut log = Rng::new(real, 400);
        let listed: Vec<Row> = rows
            .iter()
            .filter(|_| log.unit() >= unlogged)
            .copied()
            .collect();
        let list = as_recorded(&listed);
        let sim = replay(&list, hours, model, 50_000_000 + c * 100);
        let gap: Vec<f64> = (0..p + 2)
            .map(|d| mean(&sim[d]) - f64::from(made[d]))
            .collect();
        // The gap goes by the hours of a day, and its spread by the hours or by their root, whichever is wider.
        let planned = hours[1..=p].iter().sum::<f64>();
        let rate = gap[1..=p].iter().sum::<f64>() / planned;
        let wider = |d: usize, to: f64| (to / hours[d]).max((to / hours[d]).sqrt());
        let spread = |to: f64| {
            let strays = (1..=p).map(|d| ((gap[d] - rate * hours[d]) * wider(d, to)).powi(2));
            (strays.sum::<f64>() / (p as f64 - 1.0)).sqrt()
        };
        let (b, s) = (rate * planned / p as f64, spread(planned / p as f64));
        // How much wider the days stray than runs of the model do, as a ratio of variances.
        let ratio = (1..=p)
            .map(|d| (gap[d] - rate * hours[d]).powi(2))
            .sum::<f64>()
            / (p as f64 - 1.0)
            / mean(&sim[1..=p].iter().map(|x| sd(x).powi(2)).collect::<Vec<_>>())
            / (1.0 + 1.0 / REPLAYS as f64);
        let level = mean(
            &made[1..=p]
                .iter()
                .map(|m| f64::from(*m))
                .collect::<Vec<_>>(),
        );
        let fits = b.abs() + t_days * s / (p as f64).sqrt() <= 0.03 * level;
        let by_runs =
            gap[p + 1] - t_sim * sd(&sim[p + 1]) * (1.0 + 1.0 / REPLAYS as f64).sqrt() > 0.0;
        let h = t_days * spread(last) * (1.0 + 1.0 / p as f64).sqrt();
        let g = gap[p + 1] - rate * last;
        (
            fits,
            by_runs,
            g - h > 0.0,
            (g - lost).abs() <= h,
            lost,
            h,
            ratio > uneven(p),
            g + h < 0.0,
        )
    });
    let pass: Vec<_> = r.iter().filter(|x| x.0).collect();
    let share = |k: usize, of: usize| {
        if of == 0 {
            "-".into()
        } else {
            format!("{:5.1} %", 100.0 * k as f64 / of as f64)
        }
    };
    println!(
        "{name:<34} {p:>3} {:>8} {:>10} {:>10} {:>10} {:>10} {:>6.1} {:>6.1} {:>7}",
        share(pass.len(), r.len()),
        share(r.iter().filter(|x| x.1).count(), r.len()),
        share(pass.iter().filter(|x| x.2).count(), pass.len()),
        share(pass.iter().filter(|x| x.7).count(), pass.len()),
        share(pass.iter().filter(|x| x.3).count(), pass.len()),
        mean(&r.iter().map(|x| x.4).collect::<Vec<_>>()),
        mean(&r.iter().map(|x| x.5).collect::<Vec<_>>()),
        share(pass.iter().filter(|x| x.6).count(), pass.len())
    );
}

/// What each stop cost, on the last of three days played, against the truth.
fn costs(name: &str, fitter: bool, shorten: bool, model: [f64; S], n: u64) {
    let hours = &[8.0; 3][..];
    let days = hours.len();
    let t = t_value(REPLAYS as f64 - 1.0, 0.05);
    let r = cases(n, |c| {
        let real = 2_000_000 + c;
        let (made, rows) = play(
            real,
            hours,
            CYCLE,
            None,
            &Stops::Drawn {
                without: None,
                fitter,
            },
        );
        let work: Vec<Stop> = rows
            .iter()
            .map(|r| Stop {
                at: r.at,
                from: r.from,
                length: Length::Work(r.work),
                fitter,
            })
            .collect();
        let again = play(real, hours, CYCLE, None, &Stops::List(&work)).0;
        let list = as_recorded(&rows);
        let seed = 70_000_000 + c * 100;
        let base = replay(&list, hours, model, seed);
        let d = days - 1;
        let today: Vec<usize> = (0..rows.len())
            .filter(|j| rows[*j].from >= d as f64 * 28_800.0)
            .collect();
        let mut out = Vec::new();
        for &j in &today {
            let others: Vec<Stop> = (0..rows.len())
                .filter(|k| *k != j)
                .map(|k| work[k])
                .collect();
            let as_it_was = f64::from(play(real, hours, CYCLE, None, &Stops::List(&others)).0[d])
                - f64::from(again[d]);
            let drawn = f64::from(
                play(
                    real,
                    hours,
                    CYCLE,
                    None,
                    &Stops::Drawn {
                        without: Some((rows[j].at, rows[j].nr)),
                        fitter,
                    },
                )
                .0[d],
            ) - f64::from(made[d]);
            let as_listed: Vec<Stop> = (0..rows.len())
                .filter(|k| *k != j)
                .map(|k| list[k])
                .collect();
            let shorter = shortened(&rows, j);
            let end = |s: &Stop| match s.length {
                Length::Until(e) | Length::Work(e) => e,
            };
            let moves = as_listed
                .iter()
                .zip(&shorter)
                .any(|(a, b)| end(a) - end(b) > 1.0);
            let without = if shorten { shorter } else { as_listed };
            let w = replay(&without, hours, model, seed);
            let diff: Vec<f64> = w[d].iter().zip(&base[d]).map(|(a, b)| a - b).collect();
            out.push((
                mean(&diff),
                t * sd(&diff) * (1.0 + 1.0 / REPLAYS as f64).sqrt(),
                as_it_was,
                drawn,
                t * sd(&diff) / (REPLAYS as f64).sqrt(),
                fitter && moves,
            ));
        }
        let before: Vec<Stop> = (0..rows.len())
            .filter(|k| !today.contains(k))
            .map(|k| list[k])
            .collect();
        let w = replay(&before, hours, model, seed);
        let all = mean(&w[d]) - mean(&base[d]);
        (out, all, made == again)
    });
    let s: Vec<_> = r.iter().flat_map(|x| x.0.iter()).collect();
    let held = |w: &dyn Fn(&(f64, f64, f64, f64, f64, bool)) -> f64| {
        100.0
            * s.iter()
                .filter(|x| (x.0 - x.2).abs() <= w(x).max(0.5))
                .count() as f64
            / s.len() as f64
    };
    let some: Vec<_> = s.iter().filter(|x| x.5).collect();
    let m = |f: &dyn Fn(&(f64, f64, f64, f64, f64, bool)) -> f64| {
        mean(&s.iter().map(|x| f(x)).collect::<Vec<_>>())
    };
    // of these, the ones without which another stop could end earlier
    let moving = if some.is_empty() {
        format!("{:>7}", 0)
    } else {
        format!(
            "{:>7} {:>6.2} {:>6.2} {:>7.1} %",
            some.len(),
            mean(&some.iter().map(|x| x.0).collect::<Vec<_>>()),
            mean(&some.iter().map(|x| x.2).collect::<Vec<_>>()),
            100.0
                * some
                    .iter()
                    .filter(|x| (x.0 - x.2).abs() <= x.1.max(0.5))
                    .count() as f64
                / some.len() as f64
        )
    };
    println!(
        "{name:<34} {:>5} {:>6.2} {:>6.2} {:>6.2} {:>8.2} {:>7.1} % {:>7.1} % {:>7.1} {:>7.1} {moving}",
        s.len(),
        m(&|x| x.0),
        m(&|x| x.2),
        m(&|x| x.3),
        m(&|x| (x.0 - x.2).abs()),
        held(&|x| x.1),
        held(&|x| x.4),
        mean(
            &r.iter()
                .map(|x| x.0.iter().map(|y| y.0).sum())
                .collect::<Vec<_>>()
        ),
        mean(&r.iter().map(|x| x.1).collect::<Vec<_>>()),
    );
    if r.iter().any(|x| !x.2) {
        println!(
            "  {} days did not come out the same when played from their own list",
            r.iter().filter(|x| !x.2).count()
        );
    }
}

fn main() {
    let f = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(5u64);
    let days: Vec<f64> = cases(40, |c| {
        play(
            c,
            &[8.0; 50],
            CYCLE,
            None,
            &Stops::Drawn {
                without: None,
                fitter: true,
            },
        )
        .0[1..]
            .iter()
            .map(|d| f64::from(*d))
            .collect::<Vec<_>>()
    })
    .concat();
    println!(
        "an ordinary day, one fitter: {:.2} parts, standard deviation {:.2}",
        mean(&days),
        sd(&days)
    );
    println!(
        "\nis a part missing? share of cases; 'runs': judged by the spread of the runs alone; 'days': by the gaps of the ordinary days"
    );
    println!(
        "{:<34} {:>3} {:>8} {:>10} {:>10} {:>10} {:>10} {:>6} {:>6} {:>7}",
        "",
        "p",
        "model ok",
        "runs: miss",
        "days: miss",
        "days: more",
        "lost held",
        "lost",
        "+/-",
        "uneven"
    );
    let fast = |f: f64| Case {
        model: off(f),
        ..GOOD
    };
    let slow = |slow: f64| Case { slow, ..GOOD };
    let lacks = |unlogged: f64| Case { unlogged, ..GOOD };
    let long = |last: f64, f: f64| Case { last, ..fast(f) };
    let mixed = |last: f64, f: f64| Case {
        mixed: true,
        ..long(last, f)
    };
    for (name, case) in [
        ("right model", Case { p: 5, ..GOOD }),
        ("right model", GOOD),
        ("right model", Case { p: 20, ..GOOD }),
        ("weld 1 % too fast", fast(0.99)),
        ("weld 2 % too fast", fast(0.98)),
        ("weld 5 % too fast", fast(0.95)),
        ("weld 5 % slower that day", slow(1.05)),
        ("weld 10 % slower that day", slow(1.1)),
        ("weld 20 % slower that day", slow(1.2)),
        ("2 % of the stops not listed", lacks(0.02)),
        ("5 % of the stops not listed", lacks(0.05)),
        ("10 % of the stops not listed", lacks(0.1)),
        ("4 h that day, right model", long(4.0, 1.0)),
        ("4 h that day, weld 2 % too fast", long(4.0, 0.98)),
        ("4 h that day, weld 2 % too slow", long(4.0, 1.02)),
        ("12 h that day, right model", long(12.0, 1.0)),
        ("12 h that day, weld 2 % too fast", long(12.0, 0.98)),
        ("12 h that day, weld 2 % too slow", long(12.0, 1.02)),
        ("days of 4, 8, 12 h, then 4 h, 2 %", mixed(4.0, 0.98)),
        ("days of 4, 8, 12 h, then 8 h, 2 %", mixed(8.0, 0.98)),
        ("days of 4, 8, 12 h, then 12 h, 2 %", mixed(12.0, 0.98)),
    ] {
        missing(name, &case, 100 * f);
    }
    println!(
        "\nwhat each stop cost, in parts: replay, truth with the later stops at their times, truth with them after the same running time"
    );
    println!(
        "{:<34} {:>5} {:>6} {:>6} {:>6} {:>8} {:>9} {:>9} {:>7} {:>7} {:>7} {:>6} {:>6} {:>9}",
        "",
        "stops",
        "replay",
        "clock",
        "ran",
        "off by",
        "day held",
        "mean held",
        "sum",
        "all",
        "moving",
        "replay",
        "clock",
        "day held"
    );
    costs("somebody at each station", false, false, CYCLE, 20 * f);
    costs("one fitter, others as recorded", true, false, CYCLE, 20 * f);
    costs("one fitter, others shortened", true, true, CYCLE, 20 * f);
    costs("the same, weld 2 % too fast", true, true, off(0.98), 20 * f);
}
