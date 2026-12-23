# ADR-0021: Trace format, message encoding and replay

- Status: accepted (2026-11-05, PR #21), by the owner; condensed 2026-12-21
- Changed since by ADR-0022 §9 (notes, end time and outcome: format 2), ADR-0023 (decisions),
  ADR-0024 §7 (a run without a seed: format 3), ADR-0050 (version numbers of later releases), ADR-0010
  on 2026-12-21 (which targets a pull request tests) and ADR-0060 (packed chunks: format 4);
  the text below is what holds now
- Full text, with the options and the memory measurement:
  `git show c6c70f4:docs/adr/0021-trace-format-and-replay.md`

Code and other records cite the headings and answers, so they keep their names.

## Context

ADR-0004 chose an own binary trace: append-only, versioned, little-endian, in chunks with
checksums. ADR-0018 left the messages to the model. This record fixes the bytes, the hashes and
what replay compares.

## Decision

### Message encoding

A component package implements `TraceMessage` for its message enum: `FORMAT` (for example
`"taktsim-components/1"`), `encode` and `decode`. The encoder has no platform-sized integer. The
decoder rejects anything it does not know with a typed `DecodeError`. **Every NaN is written as
`0x7ff8000000000000`**, since its bits differ between processors; all other numbers keep theirs.

### Layout, chunks and integrity

All integers are little-endian and of fixed width, except inside a packed chunk (ADR-0060).

| Block | Holds |
| --- | --- |
| Header | magic `TAKT\r\n\x1a\n`, format version, engine version, record format, message format, model hash, system hash, whether there is a seed (u8) and the seed (u64, 0 if none), number of components (u32) and their ids, CRC32 (u32); texts as u16 length and UTF-8, hashes as 32 bytes |
| Chunk | tag `C`, length of the packed records, length of their differences, number of records, index and time of the first, CRC32, then whole records (at most 65,536 bytes of them), packed as ADR-0060 says |
| End marker | tag `E`, counts of records, events and chunks, end time and outcome, stream SHA-256, CRC32; nothing may follow |

Unpacked, every record starts with its kind (u8), the length of the rest (u16) and its time (u64), so a
reader can step over a kind it does not know. Kinds: event, item created, item disposed, note,
decision. The exact fields are in `taktsim-trace`.

- Damage, or a missing or reordered chunk, is a typed `ReadError`, after the records of every
  intact chunk before it. A trace without an end marker is *truncated*.
- Lengths read from a file never size an allocation beyond a chunk's limits (ADR-0060 §4).
- Recording cannot fail a run: the writer keeps its first error and returns it from `finish`.
- Writer and reader each hold one chunk, packed and unpacked, so memory does not grow with the run.

### Versions and hashes

| | Changes when | A reader |
| --- | --- | --- |
| Format version | the framing or the packing changes | accepts exactly its own |
| Record format, `taktsim-core/N` | a record kind or field changes | refuses another |
| Message format | a package's messages change | refuses another |
| Engine version | every release | replay refuses another |

- **Stream hash:** SHA-256 of every record's bytes in order, unpacked, without header or chunk boundaries.
  Two runs with the same records have the same hash.
- **File hash:** SHA-256 of the whole file; the cross-platform check compares it too.

### Replay

`replay` refuses a trace whose engine version, component ids or seed, if it states one, differ from the
engine's. It
then runs the engine again beside the trace and compares every record byte for byte, and after
every event the clock and the item counts. The first difference stops it. The inside of a
component is not in the trace; its invariants check it, since a replay runs with checks on.

### Golden traces and the cross-platform job

- `insta`, plain text. `golden::record` runs, reads back and replays a model and returns the
  snapshot: provenance without the engine version, counts, the stream hash and the first and last
  records. So a release changes no snapshot, and a changed record always does.
- `ci/trace-hashes.sh` fails unless every tier-1 target gives the same cases with the same hashes
  (all three on `main`; on a pull request, x86-64 and ARM64 Linux, ADR-0010). The
  `main` ruleset decides whether it is required; today it is not (CLAUDE.md).

### CSV export

Not built for traces: `trace query` and its JSON have served so far. If it comes, it is one row
per record behind a `csv` feature, so the trace crate stays free of adapters by default.

### Core changes

`TraceRecord` is not `#[non_exhaustive]`: a new kind must fail to compile in the writer, not be
dropped.

### Hashes and checksums: `sha2` and `crc32fast`

**The owner's rule (2026-11-05): well-known low-level crates are allowed; a dependency that grows
the software bill of materials substantially is not.** It reversed own implementations of
2026-10-27.

## Owner's answers and decisions

- 2026-10-27: (1) replay compares as above, and digests of component state come with the
  snapshots of the version that brings them; (2) the memory numbers are in ADR-0007 too; (3) CSV
  export of traces was left to M11, which did not need it; (4) the trace-hash job
  should become a required check, which the ruleset does not demand today; the memory job only
  measures.
- 2026-11-05: the length prefix, the time in each chunk header, the record format and both hashes
  in the header, so that the parts every engine shares can be read without this engine's words.

## Measured

10 million events, 1,000 components, CI proxy: writing the trace added about 0.1 MiB of memory
and reading took 2.5 MiB, at 40 bytes per record. That was before chunks were packed (ADR-0060).

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| `TraceMessage` in the trace crate | encoding as part of core's `Message` | core would learn an encoding |
| | serde with a binary format crate | the bytes would follow that crate's releases |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| Framing, header and end marker | a new format version, and a reader for each old one |
| Records and messages | a new record or message format, and every golden trace |
| What the stream hash covers | every pinned hash and stored result |
