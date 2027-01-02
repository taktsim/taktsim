# ADR-0063: `taktsim view` serves one page, to this machine only

- Status: accepted (2026-12-23, PR #266); §2, §3 and §6 extended by ADR-0064 (`view focus`, stored
  runs), §2 and §3 by ADR-0065 (the layout file), §2 by ADR-0066 (shapes) and ADR-0071 (what to change
  first), §2 and §6 by ADR-0072 (`--save`), §2 and §6 by M41 (the model's warnings) and by ADR-0078 (`--fit`),
  §2 and §3 by ADR-0077 (the stops of a day)
- Changes: spec §12, §14 and §15 (async boundary); ADR-0019 §7, which gains `view`; the roadmap (M30, D7, M32)

## Context

`taktsim view model.yaml` shows a line in the browser and follows its file (spec §14). ADR-0061 has
the local program run the model and send the page a recording. That takes a server on the person's
machine, which the spec wanted on an async runtime, `tokio` by default. What it sends is production
data, so who can ask it matters most.

## Decision

### 1. No async runtime

The server is written on the standard library: a thread per connection, one that runs the model, and
one that looks at the files. It serves a handful of pages, each with one long answer; `tokio` pays
off with thousands of connections, and would add over a dozen packages to the program. So everything
stays synchronous. The boundary of spec §15 is drawn when a network adapter needs one.

A run is cancelled by the flag that `run` already uses (ADR-0025 §9): when the recording of a newer
version begins, or when its own reaches the limit (§4). So an edit that cannot be run cuts nothing.

### 2. One answer that stays open

The page asks once, `GET recording`, and gets frames until the program ends: a length (`u32`, little
endian, of what follows), a kind (one byte), and the payload.

| Kind | Payload |
| --- | --- |
| 0 | a run starts: the recording's header, with its number |
| 1 | a block, as soon as it is done |
| 2 | the run has ended: the recording's end |
| 3 | `{file, errors}`: why the last edit does not load or cannot be run, or why the run stopped, after its end; an empty list if none holds |
| 5 | where a person put the components (ADR-0065) |
| 6 | where the page is to go (ADR-0064) |
| 7 | the shapes a person gave to stations and units (ADR-0066) |
| 8 | what to change first, for the page of `explain --view`: the document of `explain` (ADR-0071 §7) |
| 9 | `{file, warnings}`: what the model says and may not mean, as `validate` warns of it; an empty list if nothing |
| 10 | how well the line fits measured data (ADR-0078), or that the document is about the line before an edit |
| 11 | the stops of a day, for the page of `stop-costs --view` (ADR-0077 §8): its document, when the day begins, which stops are struck out, and what the day makes more without them, or that this is still tried; then it comes again |
| 4 | nothing; sent after 5 s of silence, so that both sides notice a lost connection |

The payloads of 0 to 2 are ADR-0061's; the messages in 3 are the loader's, in English, under a
heading in the viewer's language (owner, 2026-12-23). A page that connects late gets the current
recording from its start. Right after each header it hears of the errors of the last edit, or that
there are none, so a page that comes back to a long recording does not wait for that; why a run
failed comes only after its end. Kinds 8, 10 and 11 come before the first block; a recording that gets there
without one has none, whatever the page showed before. Kind 9 is about the file as it is now: it comes
with each recording and when an edit changes it, also one that only moves a warning to another line;
and before the first recording, as its model may be one that loads and cannot be run.
While the file does not load it is empty, as for `validate`. A stored run and a saved page name no file,
so their warnings have no file, line or column. A recording begins with its first block. So an edit that does not
load, or cannot be run (no seed, say), leaves the last one in place; one that changes nothing in the
model, such as a comment, starts no new one. Like the recording, this is internal: page and program
ship together, and it may change in any release.

A browser allows about six open answers per address. So a hidden page lets go of its own and asks
again once it is seen: only six windows in sight at once keep a new one from loading.

### 3. Who is answered

| Who | Why they get nothing |
| --- | --- |
| Another machine | the server listens on 127.0.0.1 alone; no option changes that |
| A web page whose own name points to 127.0.0.1 (DNS rebinding) | `Host` must be `127.0.0.1` or `localhost` with this port |
| Any other web page, also one served on this machine | refused by `Origin` and `Sec-Fetch-Site`, for every file; no CORS header is sent; no page can frame it. A browser too old to send `Sec-Fetch-Site` may get the bytes for a script or an image; `Cross-Origin-Resource-Policy: same-origin` then keeps them from the page. A link to `/` works |
| Whoever wants to change something | all is `GET` but `POST /focus`, which moves the page and is refused to every browser (ADR-0064), and two for this page only: `PUT layout`, which writes one file (ADR-0065), and `PUT without`, which strikes stops of a day out or brings them back, `{"out": [3], "back": []}`, and writes nothing (ADR-0077) |

Nothing is kept in the browser's cache (`no-store`). A tab left open can still meet a newer program
on the same port: the page compares the build in the recording's header with its own, and loads
itself again if they differ (ADR-0061 §5). The page is held to a Content-Security-Policy that allows
its own address and no other, so that even a mistake in it cannot send data away (D6). An address
names one of the files in the program or the recording, never a path on the disk.

**Its limits, stated plainly:**

- Other programs on this machine can ask, those of other people signed in on it included. A secret
  in the address would close that, at the cost of an address that stays the same; on a computer of
  one's own it protects nothing. It can be added without changing the page.
- Another web page can guess the address and may tell, by how long a refusal takes, that something
  answers there.
- Another program can hold the usual port first. What it had the browser store for that address, a
  service worker included, then meets our page.

### 4. Following the files

The loader names every file a model is made of, also when it does not load. `view` looks at their
time and size every 0.1 s and reads the model once two looks in a row agree, so that no half-written
file is read. That leaves most of the 1 s of D3 for loading, the first block and the drawing.

The recording is kept in memory for pages that open later, up to 512 MiB (six weeks of the brick
line take 104 MB). A run that would need more is cut there, and the page says so.

### 5. The page is in the program

The built page is committed under `crates/taktsim-cli/viewer/` and compiled in, about 0.7 MB. So the
program stays one file, and `cargo install` needs no Node. CI builds it again and compares, as with
the schemas.

### 6. Where it lives, and the command

It is a module of `taktsim-cli`. No engine crate gets network code, and nothing is calculated there:
reading a model with its files, running and recording it are public functions of `taktsim-run`,
which another client can call.

`taktsim view <model> [--set <override>]... [--fit <file>] [--port <port>] [--no-open]` opens the browser and goes
on until Ctrl+C, which is exit 0. As text it prints the address on stdout; with `--format json` the
address is `url` in a progress line `view.ready` on stderr, and stdout stays empty. A model that
does not load is an error line, and `view` waits for the next version; what the model warns of is a
warning line, as for `run`; only one that is not there,
or no model file, ends it. Lines on stderr that nobody reads in time are left out and counted
(`view.lines_left_out`), but never the address. `describe` calls it long-running and states no
budget: it ends when the person is done.

Without `--port` it takes 8300, and any free port when that one is taken. So the address stays the
same from one start to the next, and with it what a browser keeps per address, as the page does for
its language and theme.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 the standard library | `tokio` with `hyper` or `axum` | many packages for one page; the engine is synchronous anyway |
| §1 the standard library | a small server crate, such as `tiny_http` | the part that matters, who is answered, would still be ours; what it saves is about 100 lines |
| §2 one open answer | WebSocket | a handshake and masking for messages that come one way |
| §2 one open answer | an address per block | more requests, and a race with each edit |
| §4 looking at the files | the `notify` crate | a package per operating system; silent on network drives |
| §5 a committed page | building it with `cargo build` | every user would need Node |
| §6 a module | a crate `taktsim-view` | a new crate on crates.io needs a token by hand (`docs/releasing.md`); it can still be split off |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The command, its flags, 8300 as the first port, `view.ready` with `url`, `view.port`, `view.recording_too_long`, `view.lines_left_out` | a breaking change for scripts and agents |
| This machine only | a promise about people's data withdrawn |
| No runtime, frames, the committed page, the module | nothing outside the program: all internal |
