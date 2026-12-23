# ADR-0066: Stations and units can have shapes of their own, from a file beside the model

- Status: accepted (2026-12-23, PR #290); §4 amended when it was built (when a motion rests)
- Changes: ADR-0019 §7, which gains `shapes`; ADR-0063 §2 (kind 7); spec §11 (v0.4, and what comes
  after v1.0) and §14; the roadmap (M34, D9)

## Context

Every Machine looks the same in the viewer, so its first question, "Is this my line?" (spec §14),
is answered by names alone. The owner wants shapes that fit the line, in a format an agent can
write, in 0.4.0, and no other way to configure the look (2026-12-23).

In a trial, agents described eleven machines from one to three sentences each, without seeing a
picture. Other agents, shown five of them, named all five; no people were asked. What failed was the
state: with light only on parts of the machine, one that was broken down was read as working.

## Decision

### 1. The file

The shapes of `line.yaml` are in `line.shapes.yaml` beside it. No run reads it, and no hash, result
or trace depends on it.

```yaml
format: "0.1"
shapes:
  toast-test:
    size: {width: 2.4, depth: 1.6, height: 2.2}
    work: {up: 0.7}
    motions:
      dip: {slide: {up: -0.3}, course: hold}
    parts:
      table: {box: {width: 2.4, depth: 1.2, height: 0.7}, tone: soft}
      bread:
        box: {width: 0.4, depth: 0.06, height: 0.35}
        at: {front: -0.09, up: 1.2}
        row: {count: 2, step: {front: 0.18}}
        lit: true
        moves: dip
stations: {test: toast-test}
units:
  toaster:
    parts:
      body: {box: {width: 0.6, depth: 0.4, height: 0.36}}
      slots:
        box: {width: 0.44, depth: 0.07, height: 0.01}
        at: {front: -0.09, up: 0.36}
        row: {count: 2, step: {front: 0.18}}
        tone: strong
```

- **`shapes`** are named, so that three equal ovens are described once. **`stations`** says which
  component has which. **`units`** describes a unit of a material or product, by `id`;
  **`other_units`** one of all the rest, such as every unit of a model without materials.
- **A place** says how far to the `right`, to the `front` and `up` it is, a number below 0 the other
  way; what is left out is 0. A station's 0 is its middle, on the floor; a unit's is the middle of its
  underside. The measure is the viewer's: a station without a shape is about 2.4 wide and deep.
- **`size`** is the room of the station. **`work`** is where the middle of the unit's underside lies,
  inside `size`; both have to be there.
- **A part** is one solid. `box`, `cylinder` and `wedge` (a box whose top falls to one side) say how
  wide, deep and high they are, and `at` is the middle of their underside. A cylinder fills the box of
  that size, and stands, or lies to the `right` or to the `front`. A `bar` goes straight from one
  place in the station to another and has no `at`.
- **`row`** repeats a part at equal steps; **`ring`** around an axis through a named place: `at` is
  the first copy, and each next one is turned with the ring.
- **`tone`** says how far a part stands out: `plain`, `soft` or `strong`. There are no colours.
- **`motions`** are named, so that all parts that say `moves: dip` move together; a part has at most
  one. A motion is a `slide`, or a `turn` around an axis through a named place, with one of three
  courses over a cycle: `swing` (out and back), `hold` (out, stays, back) and `round` (steadily on,
  then from the start).
- **An axis** is `right`, `front` or `up`. Angles are degrees, clockwise as seen from there, looking
  back at the station.
- A unit's parts neither shine nor move. The mark of its variant stays on it.

It is data: nothing in it is calculated, read from the run, or fetched, and the page shows text from
it only in an error, as text. The schema says each key in full.

### 2. It is a trial

Until the format is `1.0`, any release may change it and all about it: `taktsim shapes` and what it
prints, the errors, the schema, the functions in `taktsim-run`. The file says so with its `0`, the
help and `describe` with the word trial. The program reads only its own version. The format line is
judged first: with another version, that is the only error, and it names both. An ADR makes it `1.0`,
once people have drawn two real lines with it.

### 3. What is checked

An unknown key is an error. So is a name that is used and nowhere described, and a part that leaves
`size` by more than 0.001, at rest or in motion, as it would stand in its neighbour. Round solids
count as they are drawn, with 24 corners. Limits, which only rise within a version:

| | At most |
| --- | --- |
| the file | 1 MiB |
| shapes; units | 64; 64 |
| solids in a shape, copies counted | 64 |
| solids in a unit | 8 |
| motions in a shape | 8 |
| `size` of a station | 8 wide, 4 deep, 4 high |
| a unit | 0.7 wide, 0.6 deep, 0.6 high |

Machine, Assembly, Split and Inspection can have a shape. The others keep their symbols: a rack shows
by its places how full it is, a Sink by its pile what was delivered. An id of one of these is no
error, nor one that is not in the model, as an edit may bring it back; `taktsim shapes` says so.

### 4. The state belongs to the viewer

In front of every station with its own shape the viewer draws a plate, outside `size` and the same
for all: the light and the pattern of the state, and the steps of the cycle on its edge. Nothing
hides it: the automatic layout keeps `size` and the plate free and the rows far enough apart; where a
shape still stands in front of a plate, as when a person put it there, the plate is drawn over it.

A **`lit`** part shines only while the plate shows working, and as strongly; else it is dark. A
motion follows the cycle of the oldest unit in work: it stands still while that is interrupted, and
is at rest without one or where nobody could follow it (spec §14). The outlines take the light of
the state. Name, sign, units, trays and scrap stay the viewer's; trays and scrap stand outside
`size`.

A shape is never turned: its front faces the viewer, also where the units flow to the front; the
plate is then at its right side.

### 5. How it gets to the page

The file is read and watched as the layout file is (ADR-0065): only a regular file, and one that is
not there is no error. The page gets what it says as kind 7 of the stream (ADR-0063 §2), after each
header and before the first drawing, and whenever it changes, without a new run. While it does not
load, the last shapes that did stay, or the symbols, and the page says why. A stored run has no
shapes, as it has no layout.

The page turns each shape into triangles once and keeps them on the graphics chip. So the script's
work for a picture does not grow with the parts.

### 6. The command

`taktsim shapes <model>` reads the file beside the model without a browser. It prints what is wrong
with it, each with its path and the fix, or which stations and units have a shape and which do not.
Without the file it names the one it looked for; a model that does not load gives its own errors. It
is a command of its own because the document `validate` prints is no trial. `taktsim schema shapes`
prints the format.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a file of its own | a key in the model | it would be in format 1.0 for good and change every run id |
| §1 a file of its own | a key in the layout file | that is no trial, and the page writes it whole |
| §1 solids with coordinates | a dozen built-in symbols | fail on the unusual machine, the one people want to see |
| §1 `right`, `front`, `up` | `x`, `y`, `z` as in the layout file | some YAML parsers read `y` as yes, so taktsim refuses it unquoted (ADR-0020); and `y` to the front with `z` up is easily mixed up |
| §1 solids with coordinates | imported 3D models | heavy, often confidential, and another look than the viewer's |
| §1 `row` and `ring` | parameters and expressions | the file would become a program |
| §1 `motions` | conditions on the state | a file could contradict the state |
| §4 a plate | the pattern on the lit parts | misread in the trial |
| §3 four types | a shape for a Source or a Sink too | the first has no work to show, the second would hide its pile |
| §6 a check | a command that also draws a picture | a second renderer; in the trial agents did without |

## Hard to reverse

Only what is outside the trial:

| Decision | Reversing costs |
| --- | --- |
| The name `line.shapes.yaml` | people's files are no longer found |
| Kind 7 | nothing: page and program ship together |
