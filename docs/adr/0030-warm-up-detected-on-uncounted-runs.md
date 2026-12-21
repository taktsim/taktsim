# ADR-0030: Warm-up detected on runs that are not counted

- Status: accepted (2026-12-05, PR #88); questions 1 and 2 by the owner, explicitly, the rest by
  review; condensed 2026-12-21
- Full text, with the options and every measurement:
  `git show c6c70f4:docs/adr/0030-warm-up-detected-on-uncounted-runs.md`

Code and other records cite the section numbers, so they stay as they were.

## Context

An experiment found its warm-up with MSER-5 on its first ten runs, and then counted those same
runs. MSER-5 picks the cut that makes the rest look steadiest, which also lowers the mean, so
intervals for WIP and lead time covered the truth too rarely (ADR-0027 §6).

## Decision

### 1. Which runs detect

A steady-state experiment first runs its **pilot**: ten runs that only find the warm-up and are
not counted (**U1**).

- Their seeds are first seed + 2^52 + j, modulo 2^53, for j = 0, 1, …, skipping any seed the
  experiment counts. A sequence can never meet them.
- Always ten, whatever the length of the list.
- They run first, are stored as ordinary runs, and are shared by experiments with the same first
  seed. `--seed 1..20` still counts seeds 1 to 20.

### 2. A run on its own

One seed has no pilot: MSER-5 reads that run's own WIP, and the result has no `pilot_seeds`.

### 3. Precision targets, budgets, the clock and signals

- The pilot is outside `--max-runs` and inside `--max-seconds`. A precision target therefore runs
  at least twenty.
- An experiment that ends inside its pilot counted none of its own seeds. Its document is what
  the pilot finished, `complete: false`, never stored; a failed pilot run fails the experiment.
- A signal set before the call starts only the pilot's lowest seed.

### 4. What the result reports

`warm_up.mser5.pilot_seeds` lists the runs MSER-5 read, when they are not counted.
`replications` is how many runs its series is the mean of.

### 5. Cost

Ten more runs per experiment. A fixed warm-up, a terminating experiment and a single run cost
what they did.

### 6. Re-measured

A3 finds the known transient in 100 of 100. A2 on short runs, of 1,000: throughput 943, WIP 939,
lead time 936, utilization 940. On long runs, of 3,000: 2,847, 2,860, 2,850 and 2,860. A1 passes.

### 7. The measured improvement

Pooled over 6,000 short experiments of 50 minutes:

| Warm-up from | Throughput | WIP | Lead time | Utilization |
| --- | --- | --- | --- | --- |
| the counted runs (before) | 95.5 % | 93.4 % | 92.2 % | 94.4 % |
| the pilot (now) | 95.7 % | 94.2 % | 93.1 % | 95.1 % |

What is left comes from short, skewed runs. Longer runs remove it.

## Owner's answers (2026-12-05)

1. A3 now says "one experiment's detection over the mean WIP of ten replications, its pilot,
   which it does not count".
2. The docs state about 94 % for WIP and 93 % for lead time on short runs. A2 is still claimed
   there only for throughput and utilization (ADR-0027, question 1).

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| Seeds half the seed space away | the ten seeds after the counted ones (U2) | a sequence's last seed is not known beforehand |
| | the first ten detect, the rest count (U3) | `--seed 1..20` would count 11 to 20 |
| | two halves, each for the other (U4) | two warm-ups in one experiment |
| | hashed seeds (U5) | nobody can rerun them by hand |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The pilot's seeds, its size, and that it is not counted | every steady-state result |
| Outside `--max-runs`, inside `--max-seconds` | the meaning of two flags |
| A single run detects on itself | every single steady-state run |
| `pilot_seeds` and the meaning of `replications` | a result format change |
| The experiment id covers counted runs only | a store change |
