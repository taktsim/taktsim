# ADR-0064: `taktsim view focus` moves the page of a running `taktsim view`, and `view` shows stored runs

- Status: accepted (2026-12-23, PR #273); stored runs and `--at` (§4) and the key `run` (§2) added
  2026-12-23, PR #278
- Changes: ADR-0063 §2, §3 and §6; ADR-0019 §7; spec §5 (`view focus`, without a zoom level); the roadmap (M32)

## Context

An agent that found something in a line points a person to it: this station, at this moment (spec
§14). The person's page is open already, and only the program that serves it can tell it anything.
ADR-0063 lets nobody ask that program for anything but the page and the recording.

## Decision

### 1. The command

`taktsim view focus <component> [--at <time>] [--port <port>]` takes the person to a component, at a
moment counted from the start of the run. The page then stops there and marks the component. Without
`--at` it stays at its moment, and goes on if it plays. There is no zoom level: the page goes as
near as it does when a person goes to a station.

It asks the `taktsim view` on that port, 8300 unless said otherwise. The port is the only thing that
finds it: `taktsim view` says its own when it starts. The model needs no naming, as one program
shows one.

### 2. What it says

With `--format json` it prints `taktsim-view-focus/1`: the name of the model's file (`file`) or the
id of the stored run (`run`), the component, the moment (`at`, absent if no time was given), and how
many open pages go there (`pages`). As text that is a sentence. It names what is shown, as another
`taktsim view` than the one that was meant may hold the port.

| What came of it | How it is said | Exit |
| --- | --- | --- |
| the open pages go there | `pages` is 1 or more | 0 |
| no page is open, or it is hidden: the next one that asks opens there | `pages` is 0 | 0 |
| no such component; the error lists those there are | `view.unknown_component` | 1 |
| the time is past the end of the run | `view.past_the_end` | 1 |
| no line is shown yet, as the model does not load | `view.nothing_shown` | 1 |
| no `taktsim view` answers there within 5 s | `view.not_running` | 7 |

The running program decides, because it knows the model that is shown. An agent may add a station or
make the run longer and point there at once, so what is missing is waited for, for up to 2 s. A run
that stopped early ends where it stopped; one that still goes on is taken to reach its horizon, and
what waits for a page is dropped if it does not.

A page that is closed is not counted from that moment on, nor is a hidden one, which has let go of
its connection (ADR-0063 §2). It goes there when the person looks at it, unless another page did so
in the meantime. That has no limit of time, but an edit that takes the component or the moment away
ends it.

### 3. Who may ask

The request is `POST /focus` with JSON, under the same rule for `Host` as everything else. One that
carries `Origin` or any `Sec-Fetch-` header is refused: browsers add those by themselves, so no page
can move the drawing, not even this one. A browser too old for them cannot send JSON to another
address without asking first, and that question is refused too.

Another program on this machine can ask, as it can ask for the recording. It can show the person
another place in their own model, and nothing else: no file, no run and no setting changes.

### 4. A stored run, and the moment to open at

`taktsim view --run <run-id> [--at <time>] [--store <dir>]` shows a run of the store. Its trace goes
through the same recorder as a run that goes on, so the page gets the same blocks; nothing is run
again. It follows no file: the `file` of the header is null. A run kept without its trace is refused
(`trace.not_kept`, ADR-0033 §7), and so is one whose files are not of the same run. A trace of an
older format (ADR-0060) is refused before a page opens (`trace.format`), and the error gives the
command that runs its stored model again.

With `--at`, also beside a model, the first page opens at that moment (§1); one past the end of the
run is refused. If the model does not load yet, its length is not known: should the first version
that loads be shorter, the page opens at its start. `--run` does not go with a model or `--set`, nor
`--store` with a model: `args.conflict`.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| §1 the port | a file that says where each `taktsim view` runs | a file left behind by a crash; a place for it on each system |
| §1 a request | opening the address with the place in it | a new tab each time, and the person's own moment is lost |
| §2 the error of the running program | reading the model again in the command | it could name another version than the one shown |
| §2 a document | a progress line on stderr | the answer is the result, and an agent reads it (ADR-0019 §2) |
| §4 `--run` | the id in the place of the model | one argument with two meanings; its errors could not say which was meant |
| §3 no secret | a secret that `taktsim view` prints | the agent would have to be handed it; what it protects is the place a page shows |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| The command, its flags, the document and the names in §2; `--run`, `--at`, `--store` and `args.conflict` | a breaking change for scripts and agents |
| The request and the frame | nothing: both ends ship together |
