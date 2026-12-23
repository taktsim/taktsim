# ADR-0060: Packed traces

- Status: proposed (accepted by review when its pull request merges)
- Changes: ADR-0021 (chunks, versions, what a trace's size means)

## Context

A trace took about 36 bytes a record: 749 MB for one run of the six-week brick line
(`benchmarks/reality-check/heavy_clay.yaml`), and `--no-traces` writes the same file while the
run works. The records repeat themselves: neighbours share their time, count their events one by
one, and a line does the same cycle again and again.

## Decision

### 1. A chunk is packed, a record is not changed

A chunk still holds whole records, at most 65,536 bytes of them. It is stored packed, on its own:
first as differences from the record before (§2), then with LZ4 (§3). Unpacking gives back the
exact bytes of the records. So these stay as they were:

- the record format and the message format, the stream hash (which covers the records unpacked),
  the run ids and every metric;
- `trace query`: its command, its filters and its output;
- jumping to a moment: a chunk unpacks without the ones before it, and its header states its first
  record and time, which are read without unpacking anything.

### 2. Differences

A record is written as its kind (u8), its time, the length of the rest, and its fields in the
order of the record. Every number is of variable length (LEB128); a signed one is zigzag-encoded;
differences wrap at 64 bits. A writer uses the fewest bytes; a number has at most ten, the tenth
0 or 1. Every chunk starts from zeros.

| Field | Written as |
| --- | --- |
| time | what was added since the record before |
| seq | signed, from the last event's seq plus one |
| target, from, by | signed, from the last component written, in that order |
| has item | u8, 0 or 1; after a 0 no item follows |
| item | signed, from the last item written |
| how, message | as in the record |

A kind outside 1 to 5 has its fields as they are, so a reader can still step over it (ADR-0021).

### 3. LZ4

The differences are one LZ4 block, without a frame, made by `lz4_flex` with only its safe code
(MIT, no dependencies of its own). Any LZ4 library can unpack it.

### 4. The chunk's header

Tag `C`, length of the packed bytes (u32, 1 to 131,072), length of the differences (u32, 1 to
98,304), number of records (u32), index and time of the first (u64 each), CRC32 (u32). The CRC32
covers the header and the packed bytes, so damage is found before anything is unpacked.

Both lengths are checked against their limits before memory is taken, and unpacking stops at
65,536 bytes of records. A chunk that is intact but cannot be unpacked is a typed `ReadError`:
`Invalid` for its lengths and LZ4, `Record` for a record's differences. No variant is new. The
nightly fuzzing gets a target, `trace`, that gives the reader any bytes, also inside chunks whose
CRC32 is right.

### 5. The same file everywhere, and updates of `lz4_flex`

`trace.bytes` in a result states the size of the packed file, so the packed bytes are part of what
a run id promises.

- On every tier-1 target the bytes are the same: the packer works on whole numbers only, and the
  trace-hash job compares the hashes of the files. A 32-bit or big-endian target may pack
  otherwise, because `lz4_flex` then finds repeats in another way; it still reads every trace.
- `lz4_flex` is pinned exactly, as `libm` is (ADR-0013), for users who build without `Cargo.lock`.
- A test pins the hashes of three whole files. If an update changes them, the reader still
  reads old traces, so the format version stays; but the update belongs in a release, because the
  engine version is in every run id, and so two sizes never share one id.

### 6. Old traces

The format version is 4, and a build reads only its own (ADR-0021). A trace that an older release
stored is refused by `trace query` as `trace.format`, no longer as damaged, and its result still reads. The model
has to be run again for its trace. This ships in the same release as the message format
`taktsim-components/4` (ADR-0061 §7), which already asks for that, so it is asked once.

### 7. The limits on disk space stay

`run.large_traces` at 1 GiB kept, and 4 GiB of temporary traces at once (ADR-0033 §7), are about
the disk, not about the model, and count packed bytes now. The two large models measured
reach them with runs 8 and 17 times longer.

## Rejected

| Instead of | Rejected | Because |
| --- | --- | --- |
| differences and LZ4 | one of the two alone | 2.2 to 2.9 times smaller on two large models, not 8 and 17 |
| | Parquet as the stored format | about as small, but written several times slower, about 80 packages, and its files change with its releases (ADR-0004). It stays an option for an export |
| LZ4 | zstd | smaller by a quarter to a half, but its fast library is C, which every build and WebAssembly would need; the one in Rust was slower than LZ4 and hardly smaller |
| one block a chunk | one stream over the whole file | a reader could not jump, and damage would lose the rest |
| the stream hash over the records | over the packed bytes | it would change with the packing, and with it every pinned hash |

## Hard to reverse

| Decision | Reversing costs |
| --- | --- |
| Format version 4: the differences, LZ4, the chunk's header | a new format version; stored traces are run again, or a second reader is kept |
| `trace.bytes` states the packed size | the meaning of a field in stored results |
| `lz4_flex` packs | nothing for reading, since any LZ4 library unpacks; other sizes in results |
