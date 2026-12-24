# ADR-0066: Stations and units can have shapes of their own, from a file beside the model

- Status: accepted (2026-12-23, PR #290); §4 amended in PR #300 (what may cover a plate, and when
  a motion rests); §1, §3 and §4 in PR #306 (steps, joints, growth, light by a motion, signal
  lamps, glass and mesh; several units; how often a lit part may flash); §4 in PR #NNN (names give
  way to plates; the limit on flashing also holds for the light of a state)
- Changes: ADR-0019 §7, which gains `shapes`; ADR-0063 §2 (kind 7); spec §11 (v0.4, and what comes
  after v1.0) and §14; the roadmap (M34, D9)

## Context

Every Machine looks the same in the viewer, so its first question, "Is this my line?" (spec §14),
is answered by names alone. The owner wants shapes that fit the line, in a format an agent can
write, in 0.4.0, and no other way to configure the look; and then machines that are recognized by
how they work, not only by their outline (2026-12-23).

In a trial, agents described eleven machines from a few sentences, without seeing a picture; other
agents named all five that they were shown. What failed was the state: with light only on parts of
the machine, one that was broken down was read as working.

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
      dip: {slide: {up: -0.3}, steps: [[0, 0], [0.1, 1], [0.8, 1], [0.84, 0]]}
    parts:
      table: {box: {width: 2.4, depth: 1.2, height: 0.7}, tone: soft}
      bread:
        box: {width: 0.4, depth: 0.06, height: 0.35}
        at: {front: -0.09, up: 1.2}
        row: {count: 2, step: {front: 0.18}}
        lit: dip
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

- **`stations`** says which component has which shape. **`units`** describes a unit of a material or
  product, by `id`; **`other_units`** one of all the rest.
- **A place** says how far to the `right`, to the `front` and `up` it is; what is left out is 0. A
  station's 0 is its middle, on the floor; a unit's is the middle of its underside. The measure is
  the viewer's: a station without a shape is about 2.4 wide and deep.
- **`size`** is the room of the station. **`work`** is where a unit lies in it; no part carries it.
- **A part** is one solid, a `box`, `cylinder`, `wedge` or `bar`, repeated at equal steps by a `row`
  or around an axis by a `ring`. **`tone`** says how far it stands out: `plain`, `soft` or `strong`;
  or it is `glass` or `mesh`, to look through. There are no colours.
- **`motions`** are named, so that all parts that say `moves: dip` move together. A motion is a
  `slide`, a `turn`, or `grow`, from a share of the size to all of it. Over a cycle it takes a
  course, `swing` (out and back), `hold` (out, stays, back) or `round` (steadily on, then from the
  start), or goes by `steps`, which say when it is how far.
- **`moves`** names up to three motions, from the nearest joint to the farthest: the hand of a robot
  follows its elbow, its shoulder and its base. Every place is given as if nothing had moved.
- **`lit`** lets a part shine while the station works, or, with the name of a motion, as far as that
  is out. **`signal`** makes it a signal lamp. A unit's parts neither shine nor move.

It is data: nothing in it is calculated, read from the run, or fetched, and the page shows text from
it only in an error, as text. The schema says each key in full.

### 2. It is a trial

Until the format is `1.0`, any release may change it and all about it: `taktsim shapes` and what it
prints, the errors, the schema, the functions in `taktsim-run`. The program reads only its own
version; with another, that is the only error. An ADR makes it `1.0`, once people have drawn two
real lines with it.

### 3. What is checked

An unknown key is an error. So is a name that is used and nowhere described, and a part that leaves
`size` by more than 0.001, at rest or in motion, as it would stand in its neighbour. Several joints
are followed through the cycle by samples: between two steps at least 32, and one for each degree
that is turned, at most 8,192 in a cycle and spread evenly where that is too few. Limits, which only
rise within a version:

| | At most |
| --- | --- |
| the file | 1 MiB |
| shapes; units | 64; 64 |
| solids in a shape, copies counted | 64 |
| solids in a unit | 8 |
| motions in a shape; that a part follows; steps of one | 8; 3; 16 |
| `size` of a station | 8 wide, 4 deep, 4 high |
| a unit | 0.7 wide, 0.6 deep, 0.6 high |

Machine, Assembly, Split and Inspection can have a shape. The others keep their symbols, which show
how much they hold or delivered. An id of one of these, or one not in the model, is no error, as an
edit may bring it back.

### 4. The state belongs to the viewer

In front of every station with its own shape the viewer draws a plate, outside `size` and the same
for all: the light and the pattern of the state, and the steps of the cycle on its edge. The layout
keeps `size` and the plate free; the plate is drawn over what still stands in front of it, and only
a unit can cover part of it. A name that would cover one gives way: it goes the shortest way beside
it, and is left out where that would be too far, unless its component is selected.

A **`lit`** part shines only with the work. In every other state it is dark; in play it fades within
half a second, or one and a half where the station stops and starts all the time. A signal lamp has
the light of the plate in every state. Name, sign, units, trays and scrap stay the viewer's.

A motion follows the cycle: it stands still while that is interrupted, and rests without one and as
spec §14 says. With several units in work it goes its whole way from one that is ready to the next.
When a unit begins that will be ready sooner, the rest of the way goes faster, but nothing goes back
before a unit is ready. The recording says how far the way is where a block begins, so that a jump
shows the same as playing; only its light can differ for a moment, at high speed or on a very busy
line.

**In play, the light of a `lit` part never goes up more than three times in a second**, nor the size
of one that grows, whatever the file and the run are. That is the measure of WCAG 2.2 (2.3.1). The
page chooses a value every quarter of a second and goes evenly from one to the next: it follows a
motion that flashes once a second or less, and is the average of one that does so twice or more.

The same holds for the light of a state, on plates, signal lamps and outlines and on the usual
symbols (spec §14): the look is chosen as often, and a pattern or colour that changes then stays until
the next choice.

This does not hold for everything that can flash, and the page as a whole does not claim it:

- Units, and the steps of a path that they light, pass as often as the run has it where they are
  small; from near by they are calmed too (spec §14), but not a row in a Buffer that moves up by
  several places at once, as when a kit of eight leaves it. That counts as one pass, and its area can
  be larger than WCAG allows.
- Lit parts that flash in turn are counted each for itself.
- A part that slides or turns, lit or dark, goes as fast as the cycle, until that takes less than a
  tenth of a second. From near by the area can be larger than WCAG allows, most of all in the light
  theme.
- Changing the speed, pausing or dragging the time shows another moment at once, and is not counted.

A shape is never turned: its front faces the viewer, also where the units flow to the front; the
plate is then at its right side.

### 5. How it gets to the page

The file is read and watched as the layout file is (ADR-0065). The page gets what it says as kind 7
of the stream (ADR-0063 §2), after each header and with each change, without a new run. While it does
not load, the last shapes that did stay, and the page says why. A stored run has none. The page
turns each shape into triangles once and keeps them on the graphics chip, which also moves them.

### 6. The command

`taktsim shapes <model>` reads the file beside the model without a browser. It prints what is wrong,
each with its path and the fix, or which stations and units have a shape and which do not. It is a
command of its own because the document `validate` prints is no trial. `taktsim schema shapes` prints
the format.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a file of its own | a key in the model, or in the layout file | those are no trial; the first would be in every run id |
| §1 solids with coordinates | a dozen built-in symbols | fail on the unusual machine |
| §1 `right`, `front`, `up` | `x`, `y`, `z` as in the layout file | taktsim refuses an unquoted `y` (ADR-0020), and `y` and `z` are easily mixed up |
| §1 solids with coordinates | imported 3D models | heavy, often confidential, and of another look |
| §1 `row` and `ring` | parameters and expressions | the file would become a program |
| §1 `motions` | conditions on the state | a file could contradict the state |
| §1 up to three joints | parts inside parts | drawn and checked at any depth; a robot needs three |
| §4 a light that is limited | leaving it to who writes the file | how fast it flashes depends on the run and the speed of the view |
| §4 a plate | the pattern on the lit parts | misread in the trial |

## Hard to reverse

Only the name `line.shapes.yaml`, which is outside the trial: people's files would no longer be
found. Page and program ship together, so kind 7 can change.
