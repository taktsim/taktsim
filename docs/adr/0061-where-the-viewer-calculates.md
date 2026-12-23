# ADR-0061: taktsim calculates, the viewer plays a recording

- Status: proposed (accepted by review when its pull request merges); where the viewer calculates
  (§1), that D1 falls away, and what D3 promises for long runs (§6), by the owner on 2026-12-23
- Changes: spec §10, §11 and §14; the roadmap (D1, D3, D4, M29 to M31); ADR-0004 and ADR-0050,
  which name the engine in the browser

## Context

Spec §14 put the engine into the browser as WebAssembly, without an ADR. Its reason
was that production data never leaves the machine, which holds for a local server too. No design
principle asks for it.

`taktsim view` always has the program beside the page: it delivers the page and watches the file.
And the engine cannot copy or save a component's state, so a jump back in time needs a record of
what was drawn, wherever the engine runs.

## Decision

### 1. The local program runs the model

`taktsim view` runs the model with the normal engine. There is no engine in the browser in v0.4
and no crate `taktsim-wasm`. Data stays on the machine: the server answers this machine only (D6).

### 2. The page gets a recording, while the run goes on

One piece of Rust, attached to the run as a trace sink, turns the records into a recording of what
the drawing needs. A stored run goes through the same code. The server sends the recording in
blocks of simulated time as they are done, so that the page starts before the run has ended. The
page plays, pauses and jumps by itself; a jump into what has arrived asks nobody. That blocks can
arrive while a page plays is expected, not tested yet (§7).

When the file changes, the run is cancelled once the new version loads, and a new recording
starts. Each recording has a number, so that the page never mixes two.

### 3. A block can be read on its own

It starts with the full state at its first moment and continues with the changes. Several events
can fall in one instant, so a change also carries the number of its event. The state holds:

- per station: its state and since when, the time in each state so far, the scrap so far;
- per unit: place, variant, material, order, arrival, the place before, and its position in the
  buffer or tray;
- per Line: its state and its last advance; per ShiftCalendar: its state and shift.

A jump starts from the last block that begins before the moment. What looks back further, such as
the trail on a path at high speed (up to about 40 min at 3,600 times in the prototype), reads the
block before too, or is cut short.

The changes are those of the state, the start of a cycle with its planned working time, and where
and how a unit ended. For the strip, the states of all stations over the whole run can be read
without the rest.

### 4. Rust interprets, the page looks up

What a trace record means is read in Rust only, from the same facts as the KPIs, and offered as a
public, typed state at a moment. The page finds a value, moves a unit between two times and
chooses the words; it holds no rule of a component. The results, the reason a station waits (a
state in its context and a list of components with theirs, not a sentence) and the last events
come from the same Rust API, in the recording or on request. What is asked on request is missing
once the server is gone, and the panel says so. The code lives in `taktsim-run`, where the facts
behind the KPIs are.

**Proof (D4):** for every reference model, at every event, the page's reading of the recording is
compared with the state the Rust API gives. That state is read from the trace, so it has a check of
its own: the places of units against the items each component says it holds, and states against
hand-computed cases.

### 5. The recording is internal

Page and program ship together. The recording carries the build it comes from, the page refuses
another one, and no recording is kept on disk or published. So its format can change in any
release. The types of the page are generated from the Rust types, by way of a schema as everywhere
else, and committed. Making the recording public, for example as one file to send to a colleague,
is a decision of its own.

The code that writes it uses no files, threads or clock. An engine in the browser could then
produce the same blocks later, for the same page.

### 6. After an edit, the drawing first, then the moment

The changed drawing appears within 1 s, and with it the moment shown, for a run of up to 8 h as in
the target for jumps. In a longer run the moment returns as soon as the new run has reached it,
and the viewer says so while it waits: late in a run of weeks that can take more than 1 s,
wherever the engine runs.

### 7. What M29 still settles, here

- The fields and the encoding of a block, after a trial of what is not tested yet: blocks that
  arrive in a page while it plays, and the joins between them.
- Whether the trace notes the start of a unit's cycle. §3 needs it; without it, a station with
  several places cannot show the progress of each. It changes the trace format and the run ids.
- How long runs are held in the page: six weeks of the brick line took about 200 MB there, in a
  trial whose recording was smaller than a real one.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 the local program | the engine in the browser | needs a recording too, for jumps; a second build that must agree with the first; 1.7 to 2 times slower in trials (figures in the pull request). Its gain, running a model without taktsim installed, is not in v0.4 |
| §2 a recording | the server answers each jump | a request for each movement of the hand; playing stops with the server; long runs need a recording on the server anyway |
| §2 a recording | the page reads the trace file | a second reading of the records; and seconds of work in the page for a long run |
| §2 blocks during the run | one recording at its end | a long run would open on an empty page |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The local program calculates | little for the page, which would get the same blocks; the browser build, its step in CI and the proof that it agrees (the former D1) |
| The recording's format | nothing while it is internal; a format version once it is public |
| A record for the start of a cycle, if M29 adds one (§7) | a new trace format; stored traces are run again |
| The state at a moment, as a public Rust interface | a breaking change of the crate, which may change before 1.0 |

What the page can show is what the recording holds or the server answers, so a new number in the
panel means a change on both sides. If that grows too far, the code that reads the trace can move
into the page as WebAssembly while the engine stays native.
