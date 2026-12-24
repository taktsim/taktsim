# ADR-0062: What draws the viewer

- Status: accepted (2026-12-23, PR #246); §6 says how CI copes with noise since M30, and
  since v0.4 that the smoothness targets hold for a laptop that is plugged in (owner, 2026-12-23),
  and when they are measured again (owner, 2026-12-24)
- Changes: spec §10 (the last CI step), §14 (layout, labels, what CI watches, when the load on the
  graphics chip is measured) and §15 (viewer rendering stack)

## Context

Spec §15 leaves the drawing library open, "decide by measuring". M28 drew the reference models
`paced_line` and `three_level_assembly`, and a plant of 500 stations with about 5,600 units, with
three.js 0.188.0 and with PixiJS 8.24.0. Both drew the same boxes through the same shaders, so the
difference measured is the library's. The prototype is thrown away; what it settled is here.

Where the simulation runs, and how its data reaches the page, is not decided here and nothing
below depends on it.

## Decision

### 1. three.js draws, through a thin layer of our own

The viewer hands the library plain arrays (boxes, beams, lights), the library draws them as
instances, and nothing else in the viewer imports it. The version is pinned exactly.

Speed does not decide. On the owner's laptop both held the target for the time between pictures
(below), and neither was faster throughout. These do:

| | three.js | PixiJS |
| --- | --- | --- |
| Packages needed at run time, itself included | 1 | 10 |
| Packages installed, with TypeScript types | 8 | 12 |
| Download, what the prototype uses (minified, gzip) | 138 KB | 118 KB |
| Depth, which an isometric drawing needs | its normal case | possible, set by hand |
| Under a page rule that forbids code from strings | works | needs an extra import |
| A free 3D view later (not in v1) | the same scene | another library |

Both are MIT. What reaches the user is one package, no substantial growth of the software bill of
materials. `deny.toml` checks Rust crates only, so M30 adds a licence check for npm packages.

### 2. WebGL2; WebGPU not yet

Firefox does not switch WebGPU on by default on Linux (the WebGPU group's status page, read
2026-12-23), and Linux is tier 1. The drawing needs nothing WebGL2 lacks. One path to test, not two.

### 3. A layout of our own

The longest way through the flow is a straight row; what only feeds a station stands behind it;
what leaves the row and returns, such as a repair bench or rework, runs in front. The prototype's
version, about 2 KB (gzip, like the sizes below), drew all 25 models of `benchmarks/models` and
the plant with no station over another and no path through one. The spec's default, ELK, is not needed. If a flow comes that this
cannot draw well, `@dagrejs/dagre` (MIT, 17 KB) is next.

### 4. The light is cheap by construction

- The light on the floor is computed once per step of the floor, in a small picture.
- The halo of what is lit is drawn at a quarter of the resolution in each direction, blurred in
  smaller steps and added.
- A paused view at rest draws nothing.

What gives way when pictures come too slowly, and the rate on fast screens, stay as spec §14 has them.

### 5. Labels are page elements, not drawn text

Only those in view exist, and none from far away. So they can be selected by keyboard, read by a
screen reader and translated, with no font to build. They are moved, never filtered or resized,
each picture.

### 6. CI counts the work; the laptop measures the time

GitHub's free machines have no graphics card, so a frame time from them says nothing about a
user's. CI draws the reference models and the reference load with a software renderer and compares
what is the same on every machine: draw calls, boxes, bytes sent to the graphics chip and pixels
per pass. More than 10 % above the committed numbers fails.

The script is work for the processor, which CI does have. Script time per picture, long tasks and
the time of a jump are compared with the base commit, both run in turn on the same machine; more
than 10 % slower fails, as the spec has it. The two pages take turns five times and the quickest
round counts, with nothing drawn, since what else the machine does only makes a round slower. A
difference below 0.1 ms per picture, 1 ms per jump or 100 ms of long tasks passes whatever its
share: it is noise, and nobody notices it. For a small model, whose picture takes 0.15 ms, that is
the limit that counts, not the 10 %. The check is not a required one, because it measures time.

CI also takes the visual regression pictures and compares them with the committed ones. Those are
of Linux; on Windows CI compares only the counts, because letters are drawn differently there.

The price: a shader that costs more for the same pixels passes CI and is found only on the
laptop.

Frame times are measured on the laptop ADR-0010 names. They are measured again
before a release only if what draws has changed since the last measurement: `draw.ts`, `shaders.ts`,
`scene.ts`, `batch.ts` or `quality.ts` in `viewer/src`, the version of three.js, or a committed count
of the work per picture that went up. One run plugged in is then enough; on battery, in Firefox
and with own shapes it is optional. Otherwise the release names the last measurement (owner, 2026-12-24). CI compares the script time of every other change.

The targets of spec §14 hold for the laptop plugged in; the release states the last numbers on
battery beside them (owner, 2026-12-23). In v0.4, in Chromium, it met them all plugged in, and on battery missed
the time between pictures at the highest speed, while zooming and while scrubbing.
With a shape of its own on each of 500 stations, scrubbing misses it plugged in too
(`docs/v0.4-acceptance.md`, with Firefox). Rejected: more tuning for battery before v0.4.

## Results

Firefox 158 on Linux, which names the graphics "Radeon HD 3200 Graphics, or similar"; screen of
1440 × 900 points at 2 pixels each, drawing area of 889 × 320 points, 60 times speed. 11 ms
between pictures fits a 90 Hz screen. Time between pictures p50 / p95 / p99, in ms; targets: p95 16.7, p99 25.

| View | three.js | PixiJS | Script p50, three.js / PixiJS | One picture alone, three.js / PixiJS |
| --- | --- | --- | --- | --- |
| `paced_line` | 11 / 12 / 12 | 11 / 12 / 12 | 1 / 1 | 6 / 7 |
| `three_level_assembly` | 11 / 12 / 12 | 11 / 12 / 12 | 1 / 1 | 6 / 6 |
| 500 stations, all in view | 11 / 12 / 22 | 11 / 12 / 23 | 7 / 8 | 13 / 11 |
| 500 stations, one line up close | 11 / 12 / 12 | 11 / 12 / 12 | 2 / 2 | 7 / 7 |

"One picture alone" is script and graphics together, each picture waited for: an upper limit for
the graphics chip, as Firefox does not tell its time. Firefox rounds to 1 ms.

The owner watched both lines play on this laptop: the look holds, and the fan stays quiet
(2026-12-23).

## What this does not show

- **How busy the chip is.** The quiet fan says that the two lines do not strain it. The numbers are
  only upper limits: 6 ms of every 11 for the two lines, and all of it for the 500 stations, whose
  fan nobody judged. Spec §14 wanted the load measured in M28; M31, which plays the run in the real
  viewer, measures it instead.
- **The other targets of spec §14:** long tasks, input response, scrubbing and live reload were not
  measured.
- **A large window.** The drawing area was small; a full screen has several times the pixels.
- **Windows, Intel graphics, a slower processor, 8 GB of memory.** What stands in: the
  counts on CI's Windows machine, and the processor slowed four times in Chrome's developer
  tools in the check before a release. Nothing stands in for Intel graphics; the release says so.

The choice of library does not rest on these gaps: its reasons in §1 are not about speed. They can
change §4.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 three.js | PixiJS | 20 KB smaller and as smooth, but ten packages at run time instead of one, and a dead end for 3D |
| §1 a library | WebGL2 by hand | saves the download, costs the upkeep of what a library does well |
| §3 our own layout | ELK | EPL-2.0 is not on the project's list, and 479 KB |
| §5 page elements | drawn text (signed distance fields) | a font to build and a second way to reach every label |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| three.js | one module: the layer of §1; the shaders are plain GLSL and move along |
| WebGL2 | the shaders written again in WGSL, and the part of the layer that hands them over |
| Our own layout | drawings change shape; positions set by hand stay (`*.layout.json`, M30) |
