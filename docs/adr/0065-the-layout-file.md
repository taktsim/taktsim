# ADR-0065: Stations moved by hand are kept in a layout file beside the model

- Status: accepted (2026-12-23, PR #284); §1 says since 2026-12-24 that what stands
  under a moved component makes way
- Changes: ADR-0063 §2 and §3; spec §14 (the layout file); the roadmap (M30a)

## Context

The viewer places the stations by itself (ADR-0062 §3), but only a person knows how the hall looks.
What they move must be there the next time, for everybody who has the model. So it belongs in a file,
and the page cannot write one: `taktsim view` has to. Until now nothing that a page asked could
change a file (ADR-0063 §3).

## Decision

### 1. The file

The layout of `line.yaml` is `line.layout.json` beside it. A `line.json` in the same folder shares
it.

```json
{
  "format": "1.0",
  "positions": {
    "weld": {
      "x": 12.5,
      "y": 5.4
    }
  }
}
```

It names only the components that were moved, by `id`; the others stand where the viewer puts them.
One that would stand on a moved one, as after an edit of the model, makes way to the nearest free
place, and the file does not change.
`x` is along the flow and `y` to the front, from -10000 to 10000, in the viewer's unit of length: a
station takes about 2.5 by 2.5. An `id` that the model does not have is ignored and kept, as the
component may come back. Any other key is an error, not ignored: the file is always written whole,
and what it does not know would be lost.

Its schema is `taktsim schema layout`, committed as `schemas/layout/1.0.json`. The types are
`taktsim-run`'s, so that another client reads the same. No run reads the file, and neither the
model's hash nor a result depends on it. A stored run has none: its model stands in the store
without one.

### 2. What the page gets

Kind 5 of the stream (ADR-0063 §2) is `{file, positions, version, errors}`: after each header, and
whenever the file changes, without a new run. `version` changes with what the file says, and is
unlike that of any other `taktsim view`. A file that is not there is no error, and has no positions.
One that does not load has its errors instead, with their paths, and they are said on the terminal
like those of the model; the page then leaves everything where it stands.

### 3. What the page may ask

`PUT layout` with `{positions, version}` asks for the file to be written with these positions. The
answer is the new `version`; 409 if the file is not the version that was named any more; else a
sentence that says why not, also when the request is too long.

This is the first request that changes a file, so it is held to these rules:

| What could go wrong | What holds |
| --- | --- |
| Another web page asks | `Origin` must be there and be this server's own, beside the rules of ADR-0063 §3. A browser always sends it with a `PUT`, and asks before it sends one to another address, which is refused |
| Another file is written | the path comes from the model's when `taktsim view` starts. No request names a file, and the name can never be the model's |
| Something else is written | the server reads the positions and writes a text of its own: numbers within the limits, and ids. A request and a file have at most 1 MiB |
| Somebody else's change is lost | the file is read again first: another version is 409. One that does not load, though the version is right, is not written over, so that one missing comma does not cost a whole hall |
| Half a file | a new file is written beside it and takes its place. If that fails, the old one is as it was |
| The file is protected, or this person may not write it | it is left alone, and the page says why. A new file would take its place all the same |
| A tab left open from another model asks | the version it names is no version here: 409 |
| A link in its place | is replaced; what it leads to stays |
| Everything is put back | the positions are written empty. No file is deleted but the new one, if it could not take its place |

Nothing is written before a person moves something, so opening a model never leaves a file.

**Its limits, stated plainly:**

- Another program on this machine can send any `Origin`, one of another person signed in on it
  included. It can move the stations in this one file, or fill it up to 1 MiB, and nothing else. It
  can read the recording already (ADR-0063 §3), and the same secret in the address would close both.
- Between reading the file again and putting the new one in its place, an editor could save. That is
  well under a second, and what it saved is then lost.
- The new file keeps the old one's mode, but belongs to the person who runs `taktsim view`, and has
  no access list of its own.
- Ctrl+C in the middle of a write can leave the new file,
  `line.layout.json.<process>-<number>.new`. It stops no later write, and can be deleted.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 a file of its own | positions in the model | they would change its hash, and each move its history (spec §14) |
| §1 a file of its own | the browser's storage | gone with another browser or person, and not under version control |
| §1 an unknown key is an error | ignoring it | the next move would delete it |
| §3 a write at each move | a button to save | one more thing to forget; the page can take back a move |
| §3 the whole file | a request per station | the page would have to be told how the parts came together |
| §3 refusing a file that does not load | writing a new one and keeping the old beside it | files nobody asked for |
| §3 `Origin` | a secret in the page | whoever can send an `Origin` can also ask for the page |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The name and the format of the file | a new format version, and reading the old one |
| `taktsim schema layout`; `Layout`, `Position` and `layout_file` in `taktsim-run` | a breaking change for scripts and programs |
| That `taktsim view` writes this one file | a layout by hand is no longer kept |
| Kind 5, `PUT layout` | nothing: page and program ship together |
