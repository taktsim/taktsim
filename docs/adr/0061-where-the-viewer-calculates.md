# ADR-0061: taktsim calculates, the viewer plays a recording

- Status: accepted (2026-12-23, PR #247); where the viewer calculates
  (§1), that D1 falls away, and what D3 promises for long runs and very large lines (§6), by the owner on 2026-12-23.
  §7 settled by a trial; the recorder made §2 (the number) and §7 (a block's end) exact; why a
  station waits is in the recording (§3, §4, PR #264), all 2026-12-23; what a page refuses between
  two builds of one version (§5, PR #308), 2026-12-24
- Changes: spec §10, §11 and §14; the roadmap (D1, D3, D4, M29 to M31); ADR-0004 and ADR-0050,
  which name the engine in the browser

## Context

Spec §14 put the engine into the browser as WebAssembly, so that production data never leaves the
machine. That holds for a local server too, and `taktsim view` needs one anyway, to deliver the
page and watch the file. And the engine cannot
copy or save a component's state, so a jump back in time needs a record of what was drawn,
wherever the engine runs.

## Decision

### 1. The local program runs the model

`taktsim view` runs the model with the normal engine. There is no engine in the browser in v0.4
and no crate `taktsim-wasm`. Data stays on the machine: the server answers this machine only (D6).

### 2. The page gets a recording, while the run goes on

One piece of Rust receives every trace record as the engine writes it (a trace sink) and turns the
records into a recording of what the drawing needs. A stored run goes through the same code. The
server sends the recording in blocks, each a stretch of the run, as they are done, so that the page
starts before the run has ended. The page plays, pauses and jumps by itself; a jump into what it
holds asks nobody.

When the file changes, the run is cancelled once the new version loads, and a new recording
starts. Each recording has a number in its header, and the stream keeps two apart.

### 3. A block can be read on its own

It starts with the full state at its first moment and continues with the changes. Several events
can fall in one instant, so a change also carries the number of its event. The state holds:

- per station: its state and since when, why it waits, the variant it is changing over to, the time
  in each state so far, and what it scrapped or delivered so far;
- per unit: place, variant, material, orders, arrival, the place before, its position in the buffer
  or tray, and, while it is worked on, the start of its cycle, the planned working time and how
  much of it is done;
- per Line: its state and when its last takt began; per ShiftCalendar: its state and shift.

M29 may extend this list. The rule: everything spec §14 draws at a moment comes from the block that
holds the moment, except what looks back. That is the trail on a path (up to about 40 min at 3,600
times in the prototype), which reads as many blocks before as it needs or is cut short; a station's
light at high speed; and the strip. For these two, the states of all stations and the fill of all
buffers over the whole run can be read without the rest.

### 4. Rust interprets, the page looks up

What a trace record means is read in Rust only, by the code that reads it for the KPIs, extended by
what the drawing needs, and offered as a public, typed state at a moment. It lives in
`taktsim-run`. The page finds a value, moves a unit between two times and chooses the words. Its
own rules are about display only, such as a station's light at high speed or the rows of the strip.

The same Rust API gives the reason a station waits: what for, and on which components with their
states, not a sentence. It is in the recording and names what holds between two instants, no cause
over a run; what holds up a whole Line stands once, at the Line. The results and the last events
come from it too, in the recording or on request.

**Proof (D4):** for every reference model, at every event, the page's reading of the recording, both
played forward and reached by a jump, is compared with the state the Rust API gives. That state is
read from the trace, so each of its fields has a check of its own:

- the places of units, and their order in a buffer, against what each component holds. Only the
  engine sees that today, so M29 adds a small way to read it, in the core or in the tests;
- states against the engine's check that a noted state is the real one, which machines and Lines
  have, extended to the types that lack it;
- times against the KPIs of the whole run, without a warm-up; scrap and deliveries also against the
  engine's own counts;
- the rest against hand-computed cases.

### 5. The recording is internal

Page and program ship together. The recording carries the version it comes from, and a page that was
left open loads itself again when it hears another one. Builds between two releases share a version.
So the header also says how many columns a block has: a page that reads others refuses the recording
before it draws any of it, keeps what it shows, and asks to be reloaded. Between such builds it does
not notice columns that only mean something else, or a change outside those that are counted. No
recording is kept on disk or published. So its format can change in any release. The types of the
page are generated from the Rust types, by way of a schema, and committed. Making the recording
public is a decision of its own.

The code that writes it uses no files, threads or clock. An engine in the browser could then
produce the same blocks later, for the same page.

### 6. After an edit, the drawing first, then the moment

The changed drawing appears within 1 s, and with it the moment shown, on every reference model of
up to 8 h. The engine has to play the changed line up to that moment again. Where more happens
before it, the moment returns as soon as the block that holds it has arrived, and the viewer says
so while it waits: 2.6 to 3.5 s with 500 stations on the laptop ADR-0010 names, longer late in a
run of weeks. If the new run ends before the moment, the viewer goes to its end and
says so.

### 7. What the trial settled

- **Blocks.** They arrived in a page while it played without a late frame. A block ends between
  two events, once it has at least 16,384 changes and as many as its first state has entries (one
  per unit, four per component), or after eight times as many events where little changes.
- **The trace notes the start of a cycle**, with the working time it takes, and the start of a
  Line's takt. §3 needs both: without the first, a cycle's planned time is known only once it has
  ended. How much is done follows from the notes of the station's state, which say when work
  pauses. The message format is `taktsim-components/4`: every run id and trace hash changes, no
  result does. Records written before stay as they were, between the new ones.
- **Long runs in the page.** It holds blocks as they came and unpacks those around the moment
  shown: 133 MB for six weeks of the brick line, 142 MB for 1,000 components over 50 h.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 the local program | the engine in the browser | needs a recording too, for jumps; a second build that must agree with the first; nearly twice as slow in trials (figures in the pull request). Its gain, running a model without taktsim installed, is not in v0.4 |
| §2 a recording | the server answers each jump | a request for each movement of the hand; playing stops with the server; long runs need a recording on the server anyway |
| §2 a recording | the page reads the trace file | a second reading of the records; and seconds of work in the page for a long run |
| §2 blocks during the run | one recording at its end | a long run would open on an empty page |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The local program calculates | little for the page, which would get the same blocks; the browser build, its step in CI and the proof that it agrees (the former D1) |
| The recording's format | nothing while it is internal; a format version once it is public |
| The notes of a cycle's and a takt's start (§7) | a new message format; stored traces are run again |
| The state at a moment, as a public Rust interface, and the public enums it extends | a breaking change of the crates, which may change before 1.0 |

If two sides cost too much, the trace's reader can move into the page as WebAssembly.
