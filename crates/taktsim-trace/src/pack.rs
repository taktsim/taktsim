//! How the records of a chunk are packed (ADR-0060): as differences from
//! the record before, then with LZ4.
//!
//! Neighbouring records are nearly the same, so most differences take one
//! byte, and the cycles of a line look alike once they are written that way.
//! LZ4 then replaces what repeats. Every chunk starts from zero, so it
//! unpacks without the ones before it, and unpacking gives back the exact
//! bytes of the records ([`record`](crate::record)), which the stream hash
//! covers.
//!
//! A record becomes its kind (`u8`), its time, the length of what follows,
//! and its fields. All numbers are variable-length (LEB128: seven bits a
//! byte, the lowest first, the top bit set on every byte but the last).
//!
//! | Field | Written as |
//! | --- | --- |
//! | time | what was added since the record before |
//! | seq | the signed difference from the last event's plus one |
//! | component (target, from, by) | the signed difference from the last component written |
//! | item | the signed difference from the last item written |
//! | has item | one byte, 0 or 1; no item follows a 0 |
//! | how, message | as in the record |
//!
//! Differences wrap at 64 bits, and a signed one is written as 0, −1, 1, −2, …
//! in turn ("zigzag"). A kind this build does not know has its fields as they
//! are, so a reader can step over it.

use taktsim_core::{ComponentId, TraceRecord};

use crate::codec::{DecodeError, Decoder};
use crate::header::CHUNK_CAPACITY;
use crate::record::{self, DECISION, EVENT, ITEM_CREATED, ITEM_DISPOSED, NOTE};

/// The most bytes a chunk's differences take. A variable-length number is at
/// most a quarter longer than its fixed-width form, and a record's length one
/// byte, so they stay well below this.
pub(crate) const DIFFERENCES_CAPACITY: usize = CHUNK_CAPACITY / 2 * 3;

/// The most bytes a packed chunk takes: LZ4 makes data it cannot compress a
/// little longer.
pub(crate) const PACKED_CAPACITY: usize = 2 * CHUNK_CAPACITY;

const _: () = assert!(
    lz4_flex::block::get_maximum_output_size(DIFFERENCES_CAPACITY) <= PACKED_CAPACITY
        && PACKED_CAPACITY <= u32::MAX as usize
);

/// What the next record is written as a difference from.
#[derive(Debug, Clone, Copy, Default)]
struct Before {
    time: u64,
    /// The last event's sequence number plus one.
    seq: u64,
    component: u64,
    item: u64,
}

/// Collects the records of a chunk as differences, and packs them.
#[derive(Debug, Default)]
pub(crate) struct Packer {
    differences: Vec<u8>,
    before: Before,
}

impl Packer {
    /// Adds a record whose encoded message is `message` (empty for a kind
    /// without one).
    pub(crate) fn add<M>(&mut self, record: &TraceRecord<'_, M>, message: &[u8]) {
        let before = &mut self.before;
        let (kind, time) = match record {
            TraceRecord::Event { time, .. } => (EVENT, time),
            TraceRecord::ItemCreated { time, .. } => (ITEM_CREATED, time),
            TraceRecord::ItemDisposed { time, .. } => (ITEM_DISPOSED, time),
            TraceRecord::Note { time, .. } => (NOTE, time),
            TraceRecord::Decision { time, .. } => (DECISION, time),
        };
        let mut out = Short::default();
        out.push(kind);
        out.varint(time.as_nanos().wrapping_sub(before.time));
        before.time = time.as_nanos();
        // The length, filled in below.
        let length_at = out.len;
        out.push(0);
        match *record {
            TraceRecord::Event {
                seq,
                target,
                from,
                item,
                ..
            } => {
                out.difference(seq, &mut before.seq);
                before.seq = seq.wrapping_add(1);
                out.component(target, before);
                out.component(from, before);
                out.push(u8::from(item.is_some()));
                if let Some(item) = item {
                    out.difference(item.as_u64(), &mut before.item);
                }
            }
            TraceRecord::ItemCreated { item, by, .. } => {
                out.difference(item.as_u64(), &mut before.item);
                out.component(by, before);
            }
            TraceRecord::ItemDisposed { item, by, how, .. } => {
                out.difference(item.as_u64(), &mut before.item);
                out.component(by, before);
                out.push(record::disposal_code(how));
            }
            TraceRecord::Note { by, .. } | TraceRecord::Decision { by, .. } => {
                out.component(by, before);
            }
        }
        let written = &mut out.bytes[..out.len];
        let length = written.len() - length_at - 1 + message.len();
        if length < 0x80 {
            written[length_at] = length.to_le_bytes()[0];
            self.differences.extend_from_slice(written);
        } else {
            // A long message: its length takes more than the byte left for it.
            let mut long = Short::default();
            long.varint(length as u64);
            self.differences.extend_from_slice(&written[..length_at]);
            self.differences.extend_from_slice(&long.bytes[..long.len]);
            self.differences
                .extend_from_slice(&written[length_at + 1..]);
        }
        self.differences.extend_from_slice(message);
    }

    /// The records added since the last call, packed, and the length of their
    /// differences. The next record added starts a chunk.
    pub(crate) fn pack(&mut self) -> (Vec<u8>, usize) {
        let packed = lz4_flex::block::compress(&self.differences);
        let length = self.differences.len();
        self.differences.clear();
        self.before = Before::default();
        (packed, length)
    }
}

/// The most bytes of a record before its message, an event's: kind, time, one
/// byte for the length, seq, two components (a difference of `u32`s takes 33
/// bits), has item, item.
const LONGEST: usize = 1 + 10 + 1 + 10 + 5 + 5 + 1 + 10;

/// A few bytes on the stack: this runs for every record.
struct Short {
    bytes: [u8; LONGEST],
    len: usize,
}

impl Default for Short {
    fn default() -> Self {
        Self {
            bytes: [0; LONGEST],
            len: 0,
        }
    }
}

impl Short {
    fn push(&mut self, byte: u8) {
        self.bytes[self.len] = byte;
        self.len += 1;
    }

    /// Writes a variable-length number.
    #[inline]
    fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.push(value.to_le_bytes()[0] | 0x80);
            value >>= 7;
        }
        self.push(value.to_le_bytes()[0]);
    }

    /// Writes the difference of `value` from `before`, which becomes `value`.
    #[inline]
    fn difference(&mut self, value: u64, before: &mut u64) {
        let difference = value.wrapping_sub(*before).cast_signed();
        self.varint(((difference << 1) ^ (difference >> 63)).cast_unsigned());
        *before = value;
    }

    #[inline]
    fn component(&mut self, component: ComponentId, before: &mut Before) {
        self.difference(component.index() as u64, &mut before.component);
    }
}

/// Reads a difference written by [`Short::difference`] and applies it to `before`.
fn undo(input: &mut Decoder<'_>, before: &mut u64) -> Result<u64, DecodeError> {
    let zigzag = input.varint()?;
    let difference = (zigzag >> 1) ^ 0_u64.wrapping_sub(zigzag & 1);
    *before = before.wrapping_add(difference);
    Ok(*before)
}

/// Undoes LZ4: fills `differences` with exactly `length` bytes, at most
/// [`DIFFERENCES_CAPACITY`]; otherwise says what was found instead.
pub(crate) fn decompress(
    packed: &[u8],
    length: usize,
    differences: &mut Vec<u8>,
) -> Result<(), String> {
    differences.clear();
    differences.resize(length, 0);
    match lz4_flex::block::decompress_into(packed, differences) {
        Ok(found) if found == length => Ok(()),
        Ok(found) => Err(format!("{found} bytes")),
        Err(error) => Err(format!("data LZ4 cannot unpack ({error})")),
    }
}

/// Undoes the differences: fills `records` with the records' bytes, at most
/// [`CHUNK_CAPACITY`]. An error comes with the number of records before it.
pub(crate) fn restore(differences: &[u8], records: &mut Vec<u8>) -> Result<(), (u64, DecodeError)> {
    records.clear();
    let mut input = Decoder::new(differences);
    let mut before = Before::default();
    let mut count = 0;
    while input.offset() < differences.len() {
        restore_record(&mut input, &mut before, records).map_err(|error| (count, error))?;
        count += 1;
    }
    Ok(())
}

/// Appends the next record's bytes to `records`.
fn restore_record(
    input: &mut Decoder<'_>,
    before: &mut Before,
    records: &mut Vec<u8>,
) -> Result<(), DecodeError> {
    let start = records.len();
    let kind = input.u8()?;
    before.time = before.time.wrapping_add(input.varint()?);
    let length = input.varint()?;
    // What does not fit a usize is more than there is, too.
    let body = input.slice(usize::try_from(length).unwrap_or(usize::MAX))?;
    let mut fields = Decoder::new(body);
    // The kind, the length (filled in below) and the time.
    let mut prefix = [kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    prefix[3..].copy_from_slice(&before.time.to_le_bytes());
    records.extend_from_slice(&prefix);
    match kind {
        EVENT => {
            let seq = undo(&mut fields, &mut before.seq)?;
            before.seq = seq.wrapping_add(1);
            let target = undo_component(&mut fields, before)?;
            let from = undo_component(&mut fields, before)?;
            let has_item = fields.bool()?;
            let item = if has_item {
                undo(&mut fields, &mut before.item)?
            } else {
                0
            };
            let mut event = [0; 25];
            event[..8].copy_from_slice(&seq.to_le_bytes());
            event[8..12].copy_from_slice(&target.to_le_bytes());
            event[12..16].copy_from_slice(&from.to_le_bytes());
            event[16] = u8::from(has_item);
            event[17..].copy_from_slice(&item.to_le_bytes());
            records.extend_from_slice(&event);
        }
        ITEM_CREATED | ITEM_DISPOSED => {
            let item = undo(&mut fields, &mut before.item)?;
            let by = undo_component(&mut fields, before)?;
            records.extend_from_slice(&item.to_le_bytes());
            records.extend_from_slice(&by.to_le_bytes());
        }
        NOTE | DECISION => {
            let by = undo_component(&mut fields, before)?;
            records.extend_from_slice(&by.to_le_bytes());
        }
        // Unknown: its fields are as they are, and decoding it names the kind.
        _ => {}
    }
    records.extend_from_slice(&body[fields.offset()..]);
    if records.len() > CHUNK_CAPACITY {
        return Err(input.invalid(
            "size of a chunk's records",
            records.len() as u64,
            format_args!("at most {CHUNK_CAPACITY} bytes"),
        ));
    }
    let length = records.len() - start - 3;
    // Below CHUNK_CAPACITY by the check above, so it fits.
    let length = u16::try_from(length).unwrap_or(u16::MAX);
    records[start + 1..start + 3].copy_from_slice(&length.to_le_bytes());
    Ok(())
}

/// [`undo`] for a component's number.
fn undo_component(fields: &mut Decoder<'_>, before: &mut Before) -> Result<u32, DecodeError> {
    let index = undo(fields, &mut before.component)?;
    u32::try_from(index)
        .map_err(|_| fields.invalid("component", index, format_args!("at most {}", u32::MAX)))
}
