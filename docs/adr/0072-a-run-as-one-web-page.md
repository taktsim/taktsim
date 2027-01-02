# ADR-0072: `taktsim view --save` writes a run as one web page

- Status: accepted (2026-12-27, PR #340); the result document left out of the page
  (2026-12-28, PR #342), but for the metrics that the page shows (§2; 2027-01-02, PR #370: the
  orders; PR #372: the stations, kinds of stop and shifts); with `--fit` also what was measured
  (§3, ADR-0078); that taktsim writes such a page, and in
  v0.5, is the owner's decision (2026-12-27)
- Changes: ADR-0063 §2 and §6 (`view` gains `--save`; its frames also go into a file); ADR-0019 §7;
  spec §14; the roadmap (v0.5)

## Context

The page of `taktsim view` opens only on the computer that the program runs on (ADR-0063 §3). Who
works with an agent from a phone, or in a cloud session, cannot reach it, and got a film of it
instead: nothing in it can be stopped, zoomed or asked. The same holds for a colleague who does not
have taktsim.

The page already plays a recording and calculates no run (ADR-0061). So it needs the server only to
get its files and the frames.

## Decision

### 1. An option of `view`

`taktsim view <model> --save <file>` runs the model once, writes the page and ends. It takes what
`view` takes to say what is shown: a model with `--set`, or `--run` with `--store`, and `--at` for
the moment at which it opens. `--port` and `--no-open` are refused with it.

- The page is written only after a run that went well. A model, a shapes file or a layout file that
  does not load, or a run that fails, is an error with the exit code that `run` has for it.
- A file that is there is never replaced (`view.page_exists`, exit 1). One that cannot be written is
  `view.page_not_written`, exit 7, and leaves nothing behind, also when a signal stops the writing.
  A folder that is not there is noticed before the run. A stopped write is not exit 4, which stands
  for a partial result (ADR-0019): here there is none. A signal during the run ends the program at once.
- As text it says where the page is and that it holds the whole model. With `--format json` that is
  the progress line `view.saved` with `file`; stdout stays empty, as for `view`.
- A recording above 128 MiB is refused with `view.recording_too_long`: as text it is a third larger,
  and browsers take no text above 512 MiB.

### 2. What is in the file

One HTML file: the built page of ADR-0063 §5 with its script, style and fonts inside; the licences
of all of them; and the frames that a page gets from the server, from the header to the end, as
base64. Shapes and positions are in it as the files beside the model had them. The header names no
file, as for a stored run, because the page follows none. Of the result document the end holds only
what the page shows: the metrics of the orders, of OEE, of the stops and of the time from start to
finish; for each shift those of its row; and which stretch of the run the numbers are about and
which have no value. That is about 2 kB for each station and 1 kB for each order, kind of stop and
shift: 7 to 21 kB more for the results of a reference model. The whole document says every metric
again for each shift, and can be larger than all the rest. A stored run has no shapes, as in
`view --run` (ADR-0066).

The viewer is the same one. If its page holds a recording, it plays that and asks nobody. Stations
cannot be moved there, as nothing could keep where they went. It asks no address for anything, so it
works without a network.

Inside, it is as internal as the frames are: page and recording come from the same program, in one
file, so a page saved today still opens after any release. No program reads it back.

### 3. What the person has to know

The file holds the whole model, its components with all their values, and every event of the run. The
command says so each time, to a program in the message of `view.saved`. Also inside:

- the orders of a CSV file, with their ids and dates;
- the version of taktsim;
- with `--fit`, the measured values that the model was compared with, not the rows of the data
  (ADR-0078); the command says so too;
- everything in the shapes and layout files, also what the model no longer uses;
- the names of the model, shapes and layout files without their folders, or the id of the stored run.

Not inside are paths, the name of the user and the place of the store.

Nothing sends the file: taktsim has no address to send it to, and what a person does with it is up to
them. An agent asks before it gives the file to a service on the web, also as a private page. This is
not the sharing of spec §12, which is about parameters, goes to a library and stays as it is. It is
not a hosted viewer either, which stays out of scope: no server, no accounts, and nobody
sees what another person does.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| an option of `view` | a command `export` | it would take the same arguments as `view`, and show the same page |
| an option of `view` | `share` | the word belongs to the parameter library (spec §12) |
| one file | a folder with the page's files and the recording | a browser reads no second file from a disk; one file is easy to send |
| never replacing | replacing what is there, or a `--force` | one mistyped name could cost a model; replacing can be allowed later, not the other way round |
| base64 | base64 of compressed frames | a new dependency to make a 4.0 MB page about 2.1 MB; servers and mail compress on their own. It can come later, as the file is internal |
| a page with no policy of its own | a Content-Security-Policy inside the file | a site that shows the file puts scripts of its own beside it, and one that forbade them did not work there. The page asks nobody: all its files are inside, which a test checks |
| the skill alone | an agent that puts the page together itself | it has to know the frames and the viewer's files, which change with any release |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| `--save`, `view.saved` with `file`, `view.page_exists`, `view.page_not_written` | a breaking change for scripts and agents |
| That a page can be saved at all | people keep the pages they have; only new ones would stop |
| What is inside the file | nothing: no program reads it, and an old page brings its own viewer |
