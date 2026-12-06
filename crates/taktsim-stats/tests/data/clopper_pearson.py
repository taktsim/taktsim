"""Reference bounds for `clopper_pearson_matches_known_bounds` (ADR-0038 §14).

Each bound of the 95 % Clopper-Pearson interval of m of n is the root of a
binomial tail: the lower bound L solves P(Bin(n, L) >= m) = 0.025, the upper
bound U solves P(Bin(n, U) <= m) = 0.025. This script sums the tails exactly
term by term in decimal arithmetic at 50 digits and bisects 120 times, with the
Python standard library only, so anyone can rerun it:

    python3 -I crates/taktsim-stats/tests/data/clopper_pearson.py

It prints the table that `tests/what_if.rs` holds, each bound as the f64
nearest to the decimal result, written as Rust reads it. Running it takes
about half a minute (the cases with n = 100,000 sum many terms).
"""

from decimal import Decimal, getcontext
from math import comb

getcontext().prec = 50

CASES = [
    (0, 1), (1, 1), (0, 20), (6, 20), (17, 20), (20, 20), (3, 10), (1, 2),
    (5, 50), (25, 50), (1, 100), (99, 100), (500, 1000), (7, 1000),
    (50, 100000), (50000, 100000), (99990, 100000),
]
TAIL = Decimal("0.025")
TINY = Decimal(10) ** -60


def upper_tail(n, m, p):
    """P(Bin(n, p) >= m), summed from j = m upward until the terms vanish."""
    if m == 0:
        return Decimal(1)
    q = 1 - p
    term = Decimal(comb(n, m)) * p ** m * q ** (n - m)
    total = term
    ratio = p / q
    mode = (n + 1) * p
    for j in range(m, n):
        term = term * (n - j) / (j + 1) * ratio
        total += term
        if j > mode and term < total * TINY:
            break
    return total


def lower_bound(m, n):
    if m == 0:
        return Decimal(0)
    lo, hi = Decimal(0), Decimal(1)
    for _ in range(120):
        mid = (lo + hi) / 2
        if upper_tail(n, m, mid) < TAIL:
            lo = mid
        else:
            hi = mid
    return (lo + hi) / 2


def rust(value):
    """The shortest decimal that reads back as the nearest f64, digits grouped by 3."""
    text = f"{float(value):.17f}".rstrip("0")
    text = repr(float(value)) if "e" not in repr(float(value)) else text
    whole, _, fraction = text.partition(".")
    fraction = fraction or "0"
    groups = [fraction[i:i + 3] for i in range(0, len(fraction), 3)]
    return f"{whole}.{'_'.join(groups)}"


def main():
    for m, n in CASES:
        lower = lower_bound(m, n)
        # P(Bin(n, U) <= m) = P(Bin(n, 1 - U) >= n - m).
        upper = 1 - lower_bound(n - m, n) if m < n else Decimal(1)
        print(f"    ({m:_}, {n:_}, {rust(lower)}, {rust(upper)}),")


if __name__ == "__main__":
    main()
