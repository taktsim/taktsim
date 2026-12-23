# ADR-0066: Stations and units can have shapes of their own, from a file beside the model

- Status: proposed (accepted by review when its pull request merges)
- Changes: ADR-0063 §2 (kind 7); spec §11 (v0.4, and what comes after v1.0) and §14; the roadmap
  (M34, D9)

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
    work: {z: 0.7}
    motions:
      dip: {slide: {z: -0.3}, course: hold}
    parts:
      table: {box: {width: 2.4, depth: 1.2, height: 0.7}, tone: soft}
      bread:
        box: {width: 0.4, depth: 0.06, height: 0.35}
        at: {y: -0.09, z: 1.2}
        row: {count: 2, step: {y: 0.18}}
        lit: true
        moves: dip
stations: {test: toast-test}
units:
  toaster:
    parts:
      body: {box: {width: 0.6, depth: 0.4, height: 0.36}}
      slots:
        box: {width: 0.44, depth: 0.07, height: 0.01}
        at: {y: -0.09, z: 0.36}
        row: {count: 2, step: {y: 0.18}}
        tone: strong
```

- **`shapes`** are named, so that three equal ovens are described once. **`stations`** says which
  component has which. **`units`** gives each unit of a material or product its shape, by
  `id`; **`other_units`** gives one to all the rest, such as every unit of a model without materials.
- **Axes** are those of the layout file: `x` along the flow, `y` to the front, `z` up from the
  floor; 0 is the middle of the station. The unit is the viewer's: a station without a shape is 2.4
  wide and deep. What is left out is 0.
- **A part** is one solid: `box`, `cylinder` (upright, or along `x` or `y`), `wedge` (a box whose
  top falls to one side) or `bar` (straight, between two points). `at` is the middle of its underside.
  Upright solids can `taper`. `row` and `ring` repeat a part.
- **`tone`** says how far a part stands out: `plain`, `soft` or `strong`. There are no colours.
- **`lit`** parts shine while the station works. **`work`** is where the unit lies.
- **`motions`** are named, so that the parts that say `moves: dip` move together. One is a `slide` or
  a `turn`, with one of three courses over a cycle: `swing` (out and back), `hold` (out, stays, back)
  and `round` (steadily on, then from the start). A unit's parts neither shine nor move.

It is data: nothing in it is calculated, read from the run, or fetched. Text from it is never shown
in the page but in an error, as text.

### 2. It is a trial

Until the format is `1.0`, any release may change it, and the program reads only its own version:
another one is an error that names both. The same holds for everything about it: `taktsim shapes`
and what it prints, its errors, its schema, its functions in `taktsim-run`. The file says so with
its `0`, the help and `describe` with the word trial. An ADR makes it `1.0`, once people have drawn
two real lines with it.

### 3. What is checked

An unknown key is an error. So is a part that lies outside `size`, at rest or in motion, as it would
stand in its neighbour, and a name that is used and nowhere described. Limits:

| | At most |
| --- | --- |
| the file | 1 MiB |
| shapes; units | 64; 64 |
| solids in a shape, repeated ones counted | 64 |
| solids in a unit | 8 |
| motions in a shape | 8 |
| `size` of a station | 8 wide, 4 deep, 4 high |
| a unit | 0.8 wide, 0.6 deep, 0.6 high |

A limit can be raised later, not lowered.

Buffer, Line and ShiftCalendar keep their symbols: a rack shows how full it is by its places. An id
that is not in the model is no error, as an edit may bring it back; `taktsim shapes` and `taktsim
view` say so.

### 4. The state belongs to the viewer

In front of every station with its own shape lies a plate, outside `size`, that the viewer draws: the
light and the pattern of the state, and the steps of the cycle on its edge, the same on every shape.
A shape cannot leave it out, cover it or change it. The outlines of the shape take the light of the
state too. Name, sign, units, trays and scrap stay the viewer's.

A shape is never turned: its front faces the viewer, also where the units flow to the front. While
the file does not load, the page keeps the last shapes that did, or the symbols, and says why, as it
does for the layout file. A stored run has no shapes, as it has no layout.

### 5. The page draws it

The page gets what the file says as kind 7 of the stream (ADR-0063 §2), after each header and
whenever the file changes, without a new run. It turns each shape into triangles once and keeps them
on the graphics chip. A station adds its place, light and progress to a picture, and nothing per
part, so the work per picture does not grow with the parts.

### 6. The command

`taktsim shapes <model>` reads the file beside the model without a browser. It prints what is wrong
with it, each with its path and the fix, or which stations and units have a shape and which do not.
It is a command of its own because the document `validate` prints is no trial. `taktsim schema shapes`
prints the format.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a file of its own | a key in the model | it would be in format 1.0 for good and change every run id |
| §1 a file of its own | a key in the layout file | that is no trial, and the page writes it whole |
| §1 solids with coordinates | a dozen built-in symbols | fail on the unusual machine, which is the one people want to see |
| §1 solids with coordinates | ready-made parts, such as a robot arm | agents did not need them; they can come as shapes to copy |
| §1 solids with coordinates | imported 3D models | heavy, often confidential, and another look than the viewer's |
| §1 `row` and `ring` | parameters and expressions | the file would become a program |
| §1 `motions` | conditions on the state | a file could contradict the state |
| §4 a plate | the pattern on the lit parts | misread in the trial |
| §6 | a command that draws a picture | a second renderer; in the trial agents did without. It can come later |

## Hard to reverse

Only what is outside the trial:

| Decision | Reversing costs |
| --- | --- |
| The name `line.shapes.yaml` | people's files are no longer found |
| Kind 7 | nothing: page and program ship together |
