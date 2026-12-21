# ADR-0015: Expression language details

- Status: accepted (2026-10-26), by the owner, explicitly, with its change to ADR-0009; condensed
  2026-12-21
- Changed since by ADR-0025 (the types of the built-in observables) and ADR-0050 (version numbers);
  the text below is what holds now
- Full text, with every rule's reason: `git show a1d9f16:docs/adr/0015-expression-language-details.md`

Code and other records cite the section numbers and answers, so they stay as they were.

## Context

ADR-0009 chose an own small expression language. This record fixes what it left open. One rule
guided every choice: **when in doubt, reject**, because allowing something later breaks no model and
forbidding it does.

## Change to ADR-0009

- Arguments of a call are **component ids**, `[A-Za-z_][A-Za-z0-9_]*(-[A-Za-z0-9_]+)*`, so
  `throughput(weld-1)` works. An argument is never an expression, so the hyphen is not a minus. A word
  reserved elsewhere is allowed there: `f(in)`.
- `==`, `!=` and `in` also take counts, and a list element may have one minus sign (answers 4, 6).

## Decision

### 1. Lexical rules

- Names are `[A-Za-z_][A-Za-z0-9_]*`. The keywords `and or not in true false` are lowercase, and the
  same words in another case are reserved.
- Numbers have no sign, exponent, or dot at either end. Without a dot it is an `int` up to
  2^64 − 1, with one a `number`.
- A quantity is a number, at most one space and a unit. The units are those of `taktsim-units`, and
  the error messages take their list from there. A slash belongs to the unit only if there is such
  a unit: `parts/h`.
- `%` is only a unit; there is no remainder.
- Strings are in single quotes, without escapes.

### 2. Grammar details

- Loosest first: `or`, `and`, `not`, comparisons and `in`, `+ -`, `* /`, unary `-`.
- Comparisons do not chain, and `not` and `-` appear once. A list element is an atom with at most
  one `-`; anything more needs parentheses.
- Common slips, such as `&&`, `=`, `<>`, double quotes or a trailing comma, are errors with the fix.
- A tree has at most 64 levels (`MAX_DEPTH`), and a deeper one cannot be built. Open
  parentheses in the text count against the same limit, brackets do not.

### 3. Types

No implicit conversion anywhere: `1 + 2.5` is an error.

| Operator | Operands | Result |
| --- | --- | --- |
| `and` `or` `not` | bool | bool |
| `+` `-` | two of one type: int, number, duration, count, rate, ratio | the same |
| `*` | two ints or two numbers; duration or count · int; rate or ratio · number | the same, or the quantity |
| `/` | number, rate or ratio / a number literal; count / a duration literal | the dividend's type; a rate |
| unary `-` | int, number | the same |
| `<` `<=` `>` `>=` | two of one type, as for `+` | bool |
| `==` `!=` `in` | two of one type: int, duration, count, bool, string, one enum | bool |

- `==` is refused on floating-point types; the fix is `<=` and `>=`.
- The divisor is a literal and not zero. `x in []` is refused.
- A bare number beside a quantity is an error that names the unit: "write `30 parts`".
- The context says which result it takes: a condition a bool, a precision target an int, a number
  or a quantity (`Numeric`), and `observe` any type (`Any`), so an observable may be declared yes or
  no.
- Paths and functions are a closed set the caller declares. Each argument of a call is a component
  that exists, of an accepted type, listed once.

### 4. Evaluation

- **It cannot fail at run time.** Exact types are computed in `i128`, and an expression that could
  pass 2^127 − 1 is refused at load (`MayOverflow`).
- Floating-point types use only `+ - * /`, the same on every platform. They cannot fail: a
  result too large becomes infinite, and a NaN makes every ordering comparison false.
- The only errors are about supplied values, such as a missing one. Every input is read each time,
  without short-circuit, so such an error is always reported.

### 5. Canonical text

`Display` gives single spaces, parentheses only where needed, numbers with a decimal point and
quantities as `taktsim-units` prints them. A rate prints in parts per second. Reading the text back
gives the same tree. Hashes and the names of metrics rest on it.

### 6. Errors

One error per expression, the first in reading order, with its place, what was found, what is
allowed and an example. `replacement()` gives text that mends it where there is one; applying it
never gives the same error again. The loader adds the field path.

### 7. Verification

Property tests for printing and reading back, arbitrary input and total evaluation, and the nightly
fuzz target `expression`.

## Owner's answers (2026-10-26)

1. Call arguments are component ids.
2. Examples are written with units, `wip(buf1) <= 30 parts`.
3. `x in [5, 50]` means "5 or 50". An interval for decision variables needs its own syntax, such as
   `in 5..50`, decided before Optimize (v0.5).
4. `==` applies to counts.
5. The types of the built-in observables were left to M8 (ADR-0025).
6. List elements may be negative: `[-1]`.

## Not yet, and free to add

A quantity times a quantity, a duration or count divided by a number, `int / int`, unary minus on
quantities, and an order on
bools, strings and enums.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| A bound checked at load | an overflow error at run time | evaluation must be total (ADR-0009) |
| | saturating arithmetic | wrong answers without a word |
| Signed `i128` | the unsigned unit types | `unit.waited - 1h < 10min` would fail for a short wait |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The lexical rules, the grammar and the operator table | a model format change; relaxing is free |
| Canonical text | every hash of a model with an expression |
