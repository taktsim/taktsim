# ADR-0019: The CLI is the agent interface; no MCP server

- Status: accepted (2026-10-26), by the owner; condensed 2026-12-21
- Changed since by ADR-0024 (items 1, 3, 5 and 9), ADR-0033 (items 5 and 6), ADR-0036 and
  ADR-0038 (item 7), ADR-0044 (item 1), ADR-0047 (item 3), ADR-0049 (item 4), ADR-0050
  (version numbers), the owner on 2026-12-05 (answer 6), and, from v0.3, ADR-0052 (items 1 to
  3), ADR-0063, ADR-0064, ADR-0066, ADR-0070, ADR-0071 and ADR-0075 (item 7), and ADR-0073 and
  ADR-0077 (items 3 and 7); the text below is what holds now
- Full text, with the options weighed: `git show 33f4d47:docs/adr/0019-cli-agent-interface.md`

Code and other records cite the items, also as "§1" or "§3", and the owner's answers by
number, so they stay as they were.

## Context

The spec gave agents an MCP server beside the CLI for people. The owner dropped it on
2026-10-26 (issue #14): one interface for people, scripts, CI and agents keeps principle 1
most directly, and there is one contract less to keep in sync. The price: agents without a
shell are not supported, and an agent is no longer kept away from whatever is not a tool
(item 8 makes up for that). Anyone can wrap the CLI in an MCP server from its
self-description, outside this project.

## Decision

The CLI `taktsim` is the agent interface. An agent that knows only the program's name can
find every command, its inputs, outputs and errors. Its contract:

### 1. Self-description

`taktsim describe` prints JSON that lists every command with its purpose; whether it only
reads, or what it writes; its arguments with types, defaults, allowed values and whether each
is required; its input schemas, by reference into `taktsim schema`; the schema of its result;
its exit codes with the error types of each; whether it is long-running or needs a person;
and one valid example. It carries the package version and its own schema.

It is generated from the same Rust types as the CLI (`clap` with derive; the schemas by own
code, ADR-0020 §11), committed as `schemas/cli/describe.json` and checked for freshness in
CI. `docs/cli-reference.md` is rendered from it (ADR-0044 §4). `taktsim schema <type | all>`
prints the JSON Schema of a model or component type. `--help` stays, for people.

*Amended by ADR-0052 §1, from v0.3:* `taktsim describe` prints an index, `describe
<command>` one command and `describe all` this document, with result schemas named
instead of copied in. `schemas/cli/describe.json` holds the index; a required test keeps
`describe all` and every result schema fresh.

### 2. Machine-readable output

Every command takes `--format text | json`. With `json`, stdout carries exactly one JSON
document of the command's published result type, never free text. The text is made from the
same typed value. `describe` and `schema` always print JSON. Stdout holds only the result;
everything else goes to stderr.

*Amended by ADR-0052 §1, from v0.3:* `--format` also takes `json-summary`, a fixed part of
the `json` document of `run`, `compare` and `what-if`.

### 3. Typed errors and stable exit codes

With `--format json`, stderr is JSON Lines, each with a `kind` (`error`, `warning`,
`progress`). An error carries its type name, the field path, what was found, what is allowed
and one valid example. An error of exit code 2 or 7 has no example and states the simulation
time and the last events instead (ADR-0024 §9, with its exceptions). The parser's argument
errors go through the same type.

*Amended by ADR-0052 §1 and §3, from v0.3:* with `json-summary`, stderr carries only the
errors and warnings the full document does not hold, and no progress; and an error has
`fix` instead of an example where no value at its path can help, or neither where nothing
valid or safe exists.

| Code | Meaning |
| --- | --- |
| 0 | success |
| 1 | invalid input: arguments, model, data, unknown run id; nothing ran |
| 2 | run failed: invariant or conservation violation, engine error (ADR-0018) |
| 3 | budget exhausted: partial result printed, with the stop reason |
| 4 | interrupted (SIGINT, SIGTERM, Ctrl+C, Ctrl+Break): partial result printed, with the stop reason |
| 5 | check not passed: `compare` thresholds missed, or a fit that `calibrate` rejects or cannot judge, or a model that `stop-costs` finds off or cannot judge on ordinary days (ADR-0077 §3); the result itself is complete and valid. A stale certificate is a warning of `run` and no exit code, since the run is as good as before (ADR-0073 §6) |
| 6 | a person's confirmation is required (item 8) |
| 7 | I/O failure: a file or the run store cannot be read or written |
| 101 | internal bug: every `internal.*` error, a panic (ADR-0007) or an error a library returns; never the input's fault (ADR-0047 §4) |

Changing the meaning of a code, removing a command or flag, or removing or renaming a result
field is a breaking change of the CLI (semver).

### 4. Non-interactive, bounded

No prompts, except the share confirmation (item 8). Long-running commands (`calibrate`,
`optimize`, `experiment`, and `run` with replication control) require a budget: wall-clock
seconds and a maximum number of simulated runs. Without one they exit 1 and name the missing
flag. They report `progress` lines on stderr with `--format json`, and as text only with
`--details` (ADR-0049 §5). On an interrupt they stop at the next replication boundary and
print the partial result (exit 4), through the cancellation hook of `RunLimits` (ADR-0018).
The engine stays synchronous.

### 5. Run store and ids

Runs are kept in a content-addressed store. The run id is the hash of everything that decides
the run: canonical model (which holds the horizon), seed, engine and package versions, and
formats (ADR-0024 §6). The same run asked for twice is returned, not run again. A run with
several seeds has one run id per replication and an experiment id over them. Later commands
take an id.

The store is `.taktsim/` in the nearest ancestor of the current directory that has one, else
in the current directory, created on the first write. `--store <dir>` overrides it. Traces
stream into it, never into memory. Nothing is evicted on its own: `store list`, `store show`
and `store remove` are commands. `run --no-traces` keeps a run without its trace, and
`run --no-reuse` gives it back (ADR-0033 §6, §7).

### 6. Paged trace queries

`taktsim trace query <run-id> --filter <expr> --limit <n> --cursor <c>` returns at most `n`
records and an opaque cursor for the next page, never the whole trace. The filter uses the
expression language (ADR-0015) over the fields of a record, in three-valued logic (ADR-0033
§2, §3).

### 7. The commands

| Command | Does |
| --- | --- |
| `taktsim schema <type \| all>` | prints a schema |
| `taktsim validate <model>`, `render <model>`, `run <model>` | check, draw, run a model |
| `taktsim trace query <run-id>` | one page of a trace |
| `taktsim check-data <model> <observations> --checks <file>` | what is wrong in measured data, and how much of them can be used (ADR-0075) |
| `taktsim compare <id> <observations> --checks <file>` | a run or experiment against measured data (ADR-0036 §11) |
| `taktsim what-if <base> [<other>]` | two runs compared, or the share that reaches a target (ADR-0038) |
| `taktsim calibrate <model> <observations> --checks <file>` | planned for v0.6: fits the model's numbers to measured data (ADR-0073) |
| `taktsim stop-costs <model> <observations> --checks <file>` | planned for v0.6: what each stop of one day cost, and how many parts are missing without a reason (ADR-0077) |
| `taktsim optimize <model>`, `experiment <model> <grid>` | planned for v0.7 |
| `taktsim sweep <model> --vary <path>=<values>` | one value at several settings (ADR-0070) |
| `taktsim calibrate <model> <observations> --checks <checks>` | values of a model fitted to measured data, and judged by data kept back (ADR-0073) |
| `taktsim explain <id> [--metric <metric>]` | small changes of a model that was run, tried and ranked by what each gains (ADR-0071) |
| `taktsim view <model>`, `view --run <run-id>` | shows a model in the browser and follows its files, or shows a stored run, until it is ended (ADR-0063); with `--save <file>` it writes the run as one web page and ends (ADR-0072) |
| `taktsim view focus <component> [--at <time>]` | takes the person to a component, at a moment, in the page of a running `taktsim view` on this machine (ADR-0064) |
| `taktsim shapes <model>` | checks the shapes beside a model; a trial, so outside the promise of item 3, but for the meaning of its exit codes (ADR-0066) |
| `taktsim share --preview <model>` | planned (not placed in a version, ADR-0050) |

### 8. Sharing needs a person

An agent can never share data on its own (spec §12).

- `taktsim share --send` opens the controlling terminal itself (`/dev/tty`, `CONIN$`), shows
  the payload hash and a one-time code, and sends only after a person types the code there.
  Without a terminal it exits 6 and sends nothing.
- No flag, environment variable or configuration skips it. `describe` marks the step as
  needing a person.
- **Its limit, stated plainly:** an agent with the user's rights and a pseudo-terminal can
  read and type the code. So the library service also keeps a payload pending until the
  contributor approves it there, signed in as themselves (the parameter-library ADR).

### 9. Contracts from spec §5, unchanged

Idempotent reads; explicit writes (`calibrate` and `optimize` write new model files and never
overwrite their input); an accuracy statement with every number, which may be that it has no
error bound and why (ADR-0024 §4); actionable errors; mandatory budgets.

## Owner's answers (2026-10-26)

1. The command is `taktsim describe`.
2. No JSON default from terminal detection: the format is chosen only by `--format`, so the
   same command prints the same in a terminal, a pipe and CI.
3. The exit codes of item 3.
4. The place of the run store, as in item 5.
5. The terminal code of item 8 from the first version that can share, and approval at the service as well.
6. "An agent completes the tutorial from the CLI alone" is gated on every pull request by a
   scripted walk-through that uses only what `describe` prints. The nightly run with a real
   language model, at a fixed version and with a recorded transcript, starts when the owner
   sets a key and a budget (amended 2026-12-05). Until then the owner's own try-it session is
   that run.

## Rejected

| Rejected | Because |
| --- | --- |
| An MCP server beside the CLI | two contracts to keep in sync, and an async runtime in a client |
| An MCP shim generated from `describe` | a second client to test and release; possible later, or by others |
| A per-user cache directory for the store | runs belong beside the model they came from |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| Commands, flags, exit codes, error lines | a breaking change for every script and agent |
| No MCP server | cheap to add later; the self-description makes it mechanical |
| No way to skip the share confirmation | a promise about people's data withdrawn |
