//! The streaming trace reader (ADR-0004, ADR-0021).

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
use std::marker::PhantomData;
use std::ops::Range;

use sha2::{Digest, Sha256};
use taktsim_core::RunOutcome;
use taktsim_units::SimTime;

use crate::codec::{DecodeError, TraceMessage};
use crate::header::{
    CHUNK_CAPACITY, CHUNK_CRC_OVER, CHUNK_HEADER, CHUNK_TAG, END_SIZE, END_TAG, FORMAT_VERSION,
    Header, MAGIC, ModelHash, RECORD_FORMAT, SystemHash, TraceHash,
};
use crate::pack::{self, DIFFERENCES_CAPACITY, PACKED_CAPACITY};
use crate::record::{self, EVENT, Record};
use crate::write::{RunEnd, Summary};

/// Reads a trace record by record, holding one chunk in memory, packed and
/// unpacked.
///
/// Every chunk's CRC32 is checked before its records are returned, and the
/// end marker's counts and stream hash are checked against what was read,
/// so a damaged or cut-off trace is reported with a typed [`ReadError`],
/// never read as a shorter or different trace. Records before the damage
/// are returned first: a trace whose writer crashed is readable up to its
/// last complete chunk (ADR-0004).
///
/// As an [`Iterator`], it yields `Ok` records, then at most one `Err`, then
/// ends.
///
/// ```
/// use taktsim_core::{ComponentId, ItemId, TraceRecord, TraceSink};
/// use taktsim_trace::{Header, ModelHash, Record, SystemHash, TraceReader, TraceWriter};
/// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
/// # #[derive(Debug, PartialEq)] struct Tick;
/// # impl taktsim_core::Message for Tick {}
/// # impl TraceMessage for Tick {
/// #     const FORMAT: &'static str = "tick/1";
/// #     fn encode(&self, _: &mut Encoder<'_>) {}
/// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
/// # }
///
/// let header = Header::new::<Tick>(ModelHash::default(), SystemHash::default(), Some(1), vec!["source".into()]);
/// let mut writer = TraceWriter::new(Vec::new(), &header)?;
/// let source = ComponentId::from_index(0);
/// writer.record(&TraceRecord::<Tick>::ItemCreated { time: "1s".parse()?, item: ItemId::from_raw(0), by: source });
/// let (bytes, written) = writer.finish()?;
///
/// let mut reader = TraceReader::<_, Tick>::new(bytes.as_slice())?;
/// assert_eq!(reader.header(), &header);
/// let records: Vec<Record<Tick>> = reader.by_ref().collect::<Result<_, _>>()?;
/// assert_eq!(records.len(), 1);
/// assert_eq!(reader.summary(), Some(written));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct TraceReader<R: Read, M> {
    source: R,
    header: Header,
    /// The current chunk as it is stored.
    packed: Vec<u8>,
    /// Its records as differences.
    differences: Vec<u8>,
    /// Its records.
    chunk: Vec<u8>,
    /// Where the next record starts in `chunk`.
    pos: usize,
    /// Records of the current chunk not read yet.
    chunk_left: u32,
    /// The time the current chunk's header gives its first record, in ns.
    chunk_first_time: u64,
    /// The next record, read but not returned yet.
    peeked: Option<Raw>,
    records: u64,
    events: u64,
    chunks: u64,
    /// Bytes read from `source`.
    offset: u64,
    hasher: Sha256,
    /// Whether whole chunks were skipped unread, so the stream hash and the
    /// event count cannot be checked at the end.
    skipped: bool,
    state: State,
    _message: PhantomData<fn() -> M>,
}

/// A record located in the current chunk.
#[derive(Debug, Clone)]
pub(crate) struct Raw {
    pub(crate) index: u64,
    pub(crate) kind: u8,
    range: Range<usize>,
}

#[derive(Debug, Clone, Copy)]
enum State {
    Records,
    End(Summary),
    Failed,
}

impl<R: Read, M: TraceMessage> TraceReader<R, M> {
    /// Reads and checks the header.
    ///
    /// # Errors
    ///
    /// [`ReadError::NotATrace`], [`ReadError::UnsupportedVersion`],
    /// [`ReadError::RecordFormat`] if the records are of another layout,
    /// [`ReadError::MessageFormat`] if the trace's messages are not `M`'s,
    /// [`ReadError::Checksum`], [`ReadError::Invalid`],
    /// [`ReadError::Truncated`] or [`ReadError::Io`].
    ///
    /// ```
    /// use taktsim_trace::{ReadError, TraceReader};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let result = TraceReader::<_, Tick>::new(&b"time,entity\n"[..]);
    /// assert!(matches!(result, Err(ReadError::NotATrace { .. })));
    /// ```
    pub fn new(source: R) -> Result<Self, ReadError> {
        let mut reader = Self {
            source,
            header: Header {
                engine_version: String::new(),
                record_format: String::new(),
                message_format: String::new(),
                model_hash: ModelHash::default(),
                system_hash: SystemHash::default(),
                seed: None,
                components: Vec::new(),
            },
            packed: Vec::new(),
            differences: Vec::new(),
            chunk: Vec::new(),
            pos: 0,
            chunk_left: 0,
            chunk_first_time: 0,
            peeked: None,
            records: 0,
            events: 0,
            chunks: 0,
            offset: 0,
            hasher: Sha256::new(),
            skipped: false,
            state: State::Records,
            _message: PhantomData,
        };
        reader.header = reader.read_header()?;
        if reader.header.record_format != RECORD_FORMAT {
            return Err(ReadError::RecordFormat {
                found: reader.header.record_format,
                expected: RECORD_FORMAT,
            });
        }
        if reader.header.message_format != M::FORMAT {
            return Err(ReadError::MessageFormat {
                found: reader.header.message_format,
                expected: M::FORMAT,
            });
        }
        reader.chunk.reserve(CHUNK_CAPACITY);
        Ok(reader)
    }

    /// The trace's header.
    ///
    /// ```
    /// use taktsim_trace::{Header, ModelHash, SystemHash, TraceReader, TraceWriter};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let header = Header::new::<Tick>(ModelHash::sha256(b"m"), SystemHash::default(), Some(42), vec![]);
    /// let (bytes, _) = TraceWriter::<_, Tick>::new(Vec::new(), &header)?.finish()?;
    /// assert_eq!(TraceReader::<_, Tick>::new(bytes.as_slice())?.header().seed, Some(42));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// The trace's summary, once the end marker has been read and checked.
    ///
    /// ```
    /// use taktsim_trace::{Header, ModelHash, SystemHash, TraceReader, TraceWriter};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let header = Header::new::<Tick>(ModelHash::default(), SystemHash::default(), Some(1), vec![]);
    /// let (bytes, written) = TraceWriter::<_, Tick>::new(Vec::new(), &header)?.finish()?;
    /// let mut reader = TraceReader::<_, Tick>::new(bytes.as_slice())?;
    /// assert_eq!(reader.summary(), None);
    /// assert!(reader.next_record()?.is_none());
    /// assert_eq!(reader.summary(), Some(written));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn summary(&self) -> Option<Summary> {
        match self.state {
            State::End(summary) => Some(summary),
            State::Records | State::Failed => None,
        }
    }

    /// The index of the record [`next_record`](Self::next_record) returns next,
    /// counted from 0: the records read or skipped so far.
    ///
    /// ```
    /// use taktsim_trace::{Header, ModelHash, SystemHash, TraceReader, TraceWriter};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let header = Header::new::<Tick>(ModelHash::default(), SystemHash::default(), Some(1), vec![]);
    /// let (bytes, _) = TraceWriter::<_, Tick>::new(Vec::new(), &header)?.finish()?;
    /// let reader = TraceReader::<_, Tick>::new(bytes.as_slice())?;
    /// assert_eq!(reader.next_index(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn next_index(&self) -> u64 {
        self.peeked.as_ref().map_or(self.records, |raw| raw.index)
    }

    /// The next record, or `None` after the last one, once the end marker
    /// has been checked.
    ///
    /// # Errors
    ///
    /// A [`ReadError`] if the trace is damaged or cut off, or the source
    /// fails. After an error, every call returns
    /// [`ReadError::AlreadyFailed`].
    ///
    /// ```
    /// use taktsim_trace::{Header, ModelHash, ReadError, SystemHash, TraceReader, TraceWriter};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let header = Header::new::<Tick>(ModelHash::default(), SystemHash::default(), Some(1), vec![]);
    /// let (bytes, _) = TraceWriter::<_, Tick>::new(Vec::new(), &header)?.finish()?;
    /// // Cut off the end marker.
    /// let cut = &bytes[..bytes.len() - 10];
    /// let mut reader = TraceReader::<_, Tick>::new(cut)?;
    /// assert!(matches!(reader.next_record(), Err(ReadError::Truncated { .. })));
    /// assert!(matches!(reader.next_record(), Err(ReadError::AlreadyFailed)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn next_record(&mut self) -> Result<Option<Record<M>>, ReadError> {
        let Some(raw) = self.peek_raw()? else {
            return Ok(None);
        };
        let index = raw.index;
        let result = record::decode(&self.chunk[raw.range.clone()], self.header.components.len());
        self.peeked = None;
        result.map(Some).map_err(|source| {
            self.state = State::Failed;
            ReadError::Record {
                record: index,
                source,
            }
        })
    }

    /// The next record's position and bytes, without consuming it.
    pub(crate) fn peek_raw(&mut self) -> Result<Option<Raw>, ReadError> {
        if self.peeked.is_none() {
            self.peeked = match self.state {
                State::Failed => return Err(ReadError::AlreadyFailed),
                State::End(_) => return Ok(None),
                State::Records => self.advance().inspect_err(|_| self.state = State::Failed)?,
            };
        }
        Ok(self.peeked.clone())
    }

    /// The bytes of a record returned by [`peek_raw`](Self::peek_raw).
    pub(crate) fn bytes(&self, raw: &Raw) -> &[u8] {
        &self.chunk[raw.range.clone()]
    }

    /// Consumes the record returned by [`peek_raw`](Self::peek_raw).
    pub(crate) fn consume(&mut self) {
        self.peeked = None;
    }

    /// Decodes record bytes of this trace, e.g. for a report.
    pub(crate) fn decode(&self, bytes: &[u8]) -> Result<Record<M>, DecodeError> {
        record::decode(bytes, self.header.components.len())
    }

    /// Finds the next record, reading the next chunk or the end marker
    /// when the current chunk is used up.
    fn advance(&mut self) -> Result<Option<Raw>, ReadError> {
        if self.pos == self.chunk.len() && !self.next_block()? {
            return Ok(None);
        }
        let index = self.records;
        let (kind, len) =
            record::frame(&self.chunk[self.pos..]).map_err(|source| ReadError::Record {
                record: index,
                source,
            })?;
        let range = self.pos..self.pos + len;
        if self.pos == 0 {
            let first = record::time(&self.chunk[range.clone()]).as_nanos();
            if first != self.chunk_first_time {
                return Err(ReadError::Invalid {
                    offset: self.offset,
                    what: "chunk first time",
                    found: format!(
                        "{} ns in the header, {first} ns in its first record",
                        self.chunk_first_time
                    ),
                    allowed: "the same time in both".to_owned(),
                });
            }
        }
        self.pos += len;
        self.chunk_left -= 1;
        let ends = self.pos == self.chunk.len();
        if ends != (self.chunk_left == 0) {
            return Err(ReadError::Invalid {
                offset: self.offset,
                what: "chunk",
                found: if ends {
                    format!("{} records fewer than its header says", self.chunk_left)
                } else {
                    "more records than its header says".to_owned()
                },
                allowed: "exactly the records its header counts".to_owned(),
            });
        }
        self.records += 1;
        if kind == EVENT {
            self.events += 1;
        }
        Ok(Some(Raw { index, kind, range }))
    }

    /// Reads the next chunk (`true`) or the end marker (`false`).
    fn next_block(&mut self) -> Result<bool, ReadError> {
        let start = self.offset;
        let mut tag = [0];
        self.read_exact(&mut tag, start)?;
        match tag[0] {
            CHUNK_TAG => self.read_chunk(start).map(|()| true),
            END_TAG => self.read_end(start).map(|()| false),
            other => Err(ReadError::Invalid {
                offset: start,
                what: "block tag",
                found: format!("{other:#04x}"),
                allowed: format!("{CHUNK_TAG:#04x} (chunk) or {END_TAG:#04x} (end marker)"),
            }),
        }
    }

    fn read_chunk(&mut self, start: u64) -> Result<(), ReadError> {
        let mut head = [0; 1 + CHUNK_HEADER];
        head[0] = CHUNK_TAG;
        self.read_exact(&mut head[1..], start)?;
        let len = length(&head[1..5]);
        let differences = length(&head[5..9]);
        let records = le_u32(&head[9..13]);
        let first = le_u64(&head[13..21]);
        let first_time = le_u64(&head[21..29]);
        let stored = le_u32(&head[CHUNK_CRC_OVER..]);
        let invalid = |at, what, found, allowed| ReadError::Invalid {
            offset: start + at,
            what,
            found,
            allowed,
        };
        if !(1..=PACKED_CAPACITY).contains(&len) {
            return Err(invalid(
                1,
                "chunk length",
                len.to_string(),
                format!("1 to {PACKED_CAPACITY} bytes"),
            ));
        }
        // The last chunk's records are used up.
        self.chunk.clear();
        self.pos = 0;
        let mut packed = std::mem::take(&mut self.packed);
        packed.clear();
        packed.resize(len, 0);
        let read = self.read_exact(&mut packed, start);
        self.packed = packed;
        read?;
        let mut crc = crc32fast::Hasher::new();
        crc.update(&head[..CHUNK_CRC_OVER]);
        crc.update(&self.packed);
        let computed = crc.finalize();
        if computed != stored {
            return Err(ReadError::Checksum {
                block: Block::Chunk(self.chunks),
                offset: start,
                stored,
                computed,
            });
        }
        if first != self.records || records == 0 {
            return Err(ReadError::OutOfSequence {
                chunk: self.chunks,
                offset: start,
                expected: self.records,
                found: first,
                records,
            });
        }
        if !(1..=DIFFERENCES_CAPACITY).contains(&differences) {
            return Err(invalid(
                5,
                "length of a chunk's differences",
                differences.to_string(),
                format!("1 to {DIFFERENCES_CAPACITY} bytes"),
            ));
        }
        pack::decompress(&self.packed, differences, &mut self.differences).map_err(|found| {
            invalid(
                0,
                "packed chunk",
                found,
                format!("an LZ4 block of {differences} bytes, as its header says"),
            )
        })?;
        pack::restore(&self.differences, &mut self.chunk).map_err(|(before, source)| {
            ReadError::Record {
                record: self.records + before,
                source,
            }
        })?;
        self.hasher.update(&self.chunk);
        self.chunks += 1;
        self.chunk_left = records;
        self.chunk_first_time = first_time;
        Ok(())
    }

    fn read_end(&mut self, start: u64) -> Result<(), ReadError> {
        let mut end = [0; 1 + END_SIZE];
        end[0] = END_TAG;
        self.read_exact(&mut end[1..], start)?;
        let stored = le_u32(&end[67..71]);
        let computed = crc32fast::hash(&end[..67]);
        if computed != stored {
            return Err(ReadError::Checksum {
                block: Block::End,
                offset: start,
                stored,
                computed,
            });
        }
        let mut hash = [0; 32];
        hash.copy_from_slice(&end[25..57]);
        let hash = TraceHash::from_bytes(hash);
        let counted = TraceHash::from_bytes(self.hasher.clone().finalize().into());
        if self.skipped {
            // Skipped chunks were not read: their events are not counted and their
            // bytes not hashed, so the end marker states both.
            self.events = le_u64(&end[9..17]);
        }
        let checks = [
            ("records", le_u64(&end[1..9]), self.records),
            ("events", le_u64(&end[9..17]), self.events),
            ("chunks", le_u64(&end[17..25]), self.chunks),
        ];
        if let Some((what, stated, counted)) = checks.into_iter().find(|(_, s, c)| s != c) {
            return Err(ReadError::EndMismatch {
                what,
                stated: stated.to_string(),
                counted: counted.to_string(),
            });
        }
        if hash != counted && !self.skipped {
            return Err(ReadError::EndMismatch {
                what: "stream hash",
                stated: hash.to_string(),
                counted: counted.to_string(),
            });
        }
        let stated_end = run_end(end[57], le_u64(&end[58..66]), end[66], start)?;
        let after = self.offset;
        let mut extra = [0];
        loop {
            match self.source.read(&mut extra) {
                Ok(0) => break,
                Ok(_) => return Err(ReadError::TrailingData { offset: after }),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(source) => {
                    return Err(ReadError::Io {
                        offset: after,
                        source,
                    });
                }
            }
        }
        self.state = State::End(Summary {
            records: self.records,
            events: self.events,
            chunks: self.chunks,
            bytes: self.offset,
            hash,
            end: stated_end,
        });
        Ok(())
    }

    fn read_header(&mut self) -> Result<Header, ReadError> {
        let mut bytes = Vec::new();
        let mut magic = [0; 8];
        let got = self.read_up_to(&mut magic)?;
        if magic[..got] != MAGIC[..got] {
            return Err(ReadError::NotATrace {
                found: magic[..got].to_vec(),
            });
        }
        if got < magic.len() {
            return Err(ReadError::Truncated {
                offset: 0,
                records: 0,
            });
        }
        bytes.extend_from_slice(&magic);
        let version = u16::from_le_bytes(self.header_bytes::<2>(&mut bytes)?);
        if version != FORMAT_VERSION {
            return Err(ReadError::UnsupportedVersion {
                found: version,
                supported: FORMAT_VERSION,
            });
        }
        let engine_version = self.header_text(&mut bytes)?;
        let record_format = self.header_text(&mut bytes)?;
        let message_format = self.header_text(&mut bytes)?;
        let model_hash = self.header_bytes::<32>(&mut bytes)?;
        let system_hash = self.header_bytes::<32>(&mut bytes)?;
        let seed_at = bytes.len() as u64;
        let has_seed = self.header_bytes::<1>(&mut bytes)?[0];
        let seed = u64::from_le_bytes(self.header_bytes::<8>(&mut bytes)?);
        let count = u32::from_le_bytes(self.header_bytes::<4>(&mut bytes)?);
        // Not `with_capacity(count)`: the count is not checked yet.
        let mut components = Vec::new();
        for _ in 0..count {
            components.push(self.header_text(&mut bytes)?);
        }
        let stored = u32::from_le_bytes(self.header_bytes::<4>(&mut Vec::new())?);
        let computed = crc32fast::hash(&bytes);
        if computed != stored {
            return Err(ReadError::Checksum {
                block: Block::Header,
                offset: 0,
                stored,
                computed,
            });
        }
        let text = |range: Range<usize>, what: &'static str| {
            String::from_utf8(bytes[range.clone()].to_vec()).map_err(|_| ReadError::Invalid {
                offset: range.start as u64,
                what,
                found: "bytes that are not UTF-8".to_owned(),
                allowed: "UTF-8 text".to_owned(),
            })
        };
        Ok(Header {
            engine_version: text(engine_version, "engine version")?,
            record_format: text(record_format, "record format")?,
            message_format: text(message_format, "message format")?,
            model_hash: ModelHash::from_bytes(model_hash),
            system_hash: SystemHash::from_bytes(system_hash),
            seed: stated_seed(has_seed, seed, seed_at)?,
            components: components
                .into_iter()
                .map(|range| text(range, "component id"))
                .collect::<Result<_, _>>()?,
        })
    }

    /// Reads `N` header bytes, appending them to `bytes` for the CRC.
    fn header_bytes<const N: usize>(&mut self, bytes: &mut Vec<u8>) -> Result<[u8; N], ReadError> {
        let mut array = [0; N];
        self.read_exact(&mut array, 0)?;
        bytes.extend_from_slice(&array);
        Ok(array)
    }

    /// Reads a header text (u16 length, bytes); returns where it is in
    /// `bytes`.
    fn header_text(&mut self, bytes: &mut Vec<u8>) -> Result<Range<usize>, ReadError> {
        let len = usize::from(u16::from_le_bytes(self.header_bytes::<2>(bytes)?));
        let start = bytes.len();
        bytes.resize(start + len, 0);
        self.read_exact(&mut bytes[start..], 0)
            .inspect_err(|_| bytes.truncate(start))?;
        Ok(start..start + len)
    }

    /// Fills `buf`; a short read means the trace is cut off inside the
    /// block that starts at `block`.
    fn read_exact(&mut self, buf: &mut [u8], block: u64) -> Result<(), ReadError> {
        match self.source.read_exact(buf) {
            Ok(()) => {
                self.offset += buf.len() as u64;
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Err(ReadError::Truncated {
                offset: block,
                records: self.records,
            }),
            Err(source) => Err(ReadError::Io {
                offset: self.offset,
                source,
            }),
        }
    }

    /// Reads as many bytes as are there, up to `buf.len()`.
    fn read_up_to(&mut self, buf: &mut [u8]) -> Result<usize, ReadError> {
        let mut got = 0;
        while got < buf.len() {
            match self.source.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(source) => {
                    return Err(ReadError::Io {
                        offset: got as u64,
                        source,
                    });
                }
            }
        }
        self.offset += got as u64;
        Ok(got)
    }
}

impl<R: Read + Seek, M: TraceMessage> TraceReader<R, M> {
    /// Skips every whole chunk before the one that holds record `index`, reading
    /// only the chunk headers, which carry the index of their first record
    /// (ADR-0021); the next record read is the first of the chunk that holds
    /// `index`, or the end. Their CRCs are not checked, and the end marker's
    /// stream hash and event count, which cover every record, are no longer
    /// checked; its record and chunk counts still are (ADR-0033 §3). Does nothing
    /// in the middle of a chunk, or once the trace has ended or failed. A chunk
    /// header that does not read is left for the next read to report.
    ///
    /// # Errors
    ///
    /// [`ReadError::Io`] if the source cannot seek or read.
    ///
    /// ```
    /// use std::io::Cursor;
    /// use taktsim_core::{ComponentId, ItemId, TraceRecord, TraceSink};
    /// use taktsim_trace::{CHUNK_CAPACITY, Header, ModelHash, Record, SystemHash, TraceReader, TraceWriter};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug, PartialEq)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let header = Header::new::<Tick>(ModelHash::default(), SystemHash::default(), Some(1), vec!["source".into()]);
    /// let mut writer = TraceWriter::new(Vec::new(), &header)?;
    /// let source = ComponentId::from_index(0);
    /// // Enough records for several chunks.
    /// let n = 3 * CHUNK_CAPACITY as u64 / 10;
    /// for i in 0..n {
    ///     writer.record(&TraceRecord::<Tick>::ItemCreated { time: "1s".parse()?, item: ItemId::from_raw(i), by: source });
    /// }
    /// let (bytes, _) = writer.finish()?;
    ///
    /// let mut reader = TraceReader::<_, Tick>::new(Cursor::new(bytes))?;
    /// reader.skip_to(n - 1)?;
    /// let rest: Vec<Record<Tick>> = reader.by_ref().collect::<Result<_, _>>()?;
    /// assert!(rest.len() < CHUNK_CAPACITY && !rest.is_empty());
    /// assert!(matches!(rest.last(), Some(Record::ItemCreated { item, .. }) if *item == ItemId::from_raw(n - 1)));
    /// assert_eq!(reader.summary().map(|s| s.records), Some(n));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn skip_to(&mut self, index: u64) -> Result<(), ReadError> {
        if self.peeked.is_some() || self.pos != self.chunk.len() {
            return Ok(());
        }
        match self.state {
            State::Records => {}
            State::End(_) | State::Failed => return Ok(()),
        }
        self.skip_chunks(index)
            .inspect_err(|_| self.state = State::Failed)
    }

    fn skip_chunks(&mut self, index: u64) -> Result<(), ReadError> {
        loop {
            let start = self.offset;
            let mut head = [0; 1 + CHUNK_HEADER];
            let got = self.read_up_to(&mut head)?;
            let len = length(&head[1..5]);
            let records = le_u32(&head[9..13]);
            let first = le_u64(&head[13..21]);
            let skip = got == head.len()
                && head[0] == CHUNK_TAG
                && (1..=PACKED_CAPACITY).contains(&len)
                && records > 0
                && first == self.records
                && first.saturating_add(u64::from(records)) <= index;
            if !skip {
                // Read it again as usual, which reports what is wrong with it.
                self.seek_to(start)?;
                return Ok(());
            }
            let len = len as u64;
            let offset = self.offset;
            self.source
                .seek(SeekFrom::Current(i64::try_from(len).unwrap_or(i64::MAX)))
                .map_err(|source| ReadError::Io { offset, source })?;
            self.offset += len;
            self.records += u64::from(records);
            self.chunks += 1;
            self.skipped = true;
        }
    }

    /// Moves back to byte `offset`, before the current position.
    fn seek_to(&mut self, offset: u64) -> Result<(), ReadError> {
        let back = i64::try_from(self.offset - offset).unwrap_or(i64::MAX);
        let at = self.offset;
        self.source
            .seek(SeekFrom::Current(-back))
            .map_err(|source| ReadError::Io { offset: at, source })?;
        self.offset = offset;
        Ok(())
    }
}

impl<R: Read, M: TraceMessage> Iterator for TraceReader<R, M> {
    type Item = Result<Record<M>, ReadError>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.next_record() {
            Ok(record) => record.map(Ok),
            Err(ReadError::AlreadyFailed) => None,
            Err(e) => Some(Err(e)),
        }
    }
}

/// A run outcome's code in the end marker.
pub(crate) const fn outcome_code(outcome: RunOutcome) -> u8 {
    match outcome {
        RunOutcome::Horizon => 0,
        RunOutcome::Idle => 1,
        RunOutcome::EventLimit => 2,
        RunOutcome::Cancelled => 3,
    }
}

/// The header's statement of the seed, checked: `has seed` is 0 or 1, and 0
/// goes with a seed of 0, so one run has one form.
fn stated_seed(has_seed: u8, seed: u64, at: u64) -> Result<Option<u64>, ReadError> {
    match has_seed {
        0 if seed == 0 => Ok(None),
        0 => Err(ReadError::Invalid {
            offset: at,
            what: "seed of a trace that states none",
            found: seed.to_string(),
            allowed: "0".to_owned(),
        }),
        1 => Ok(Some(seed)),
        other => Err(ReadError::Invalid {
            offset: at,
            what: "has seed",
            found: other.to_string(),
            allowed: "0 or 1".to_owned(),
        }),
    }
}

/// The end marker's statement of how the run ended, checked.
fn run_end(has_end: u8, time: u64, outcome: u8, at: u64) -> Result<Option<RunEnd>, ReadError> {
    let invalid = |what, found: String, allowed: &str| ReadError::Invalid {
        offset: at,
        what,
        found,
        allowed: allowed.to_owned(),
    };
    match has_end {
        0 if time == 0 && outcome == 0 => Ok(None),
        0 => Err(invalid(
            "end of a trace that states none",
            format!("end time {time} ns, outcome {outcome}"),
            "both 0",
        )),
        1 => {
            let outcome = match outcome {
                0 => RunOutcome::Horizon,
                1 => RunOutcome::Idle,
                2 => RunOutcome::EventLimit,
                3 => RunOutcome::Cancelled,
                other => {
                    return Err(invalid(
                        "run outcome",
                        other.to_string(),
                        "0 (horizon), 1 (idle), 2 (event limit) or 3 (cancelled)",
                    ));
                }
            };
            Ok(Some(RunEnd {
                time: SimTime::from_nanos(time),
                outcome,
            }))
        }
        other => Err(invalid("has end", other.to_string(), "0 or 1")),
    }
}

/// A length, which is a `u32`; one that a `usize` cannot hold is above every
/// limit too.
fn length(bytes: &[u8]) -> usize {
    usize::try_from(le_u32(bytes)).unwrap_or(usize::MAX)
}

fn le_u32(bytes: &[u8]) -> u32 {
    let mut array = [0; 4];
    array.copy_from_slice(bytes);
    u32::from_le_bytes(array)
}

fn le_u64(bytes: &[u8]) -> u64 {
    let mut array = [0; 8];
    array.copy_from_slice(bytes);
    u64::from_le_bytes(array)
}

/// A part of a trace protected by its own CRC32.
///
/// ```
/// use taktsim_trace::Block;
///
/// assert_eq!(Block::Chunk(3).to_string(), "chunk 3");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// The header.
    Header,
    /// The chunk with this number, from 0.
    Chunk(u64),
    /// The end marker.
    End,
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header => f.write_str("the header"),
            Self::Chunk(n) => write!(f, "chunk {n}"),
            Self::End => f.write_str("the end marker"),
        }
    }
}

/// Why a trace could not be read. Offsets are in bytes from the start of
/// the trace.
///
/// ```
/// use taktsim_trace::ReadError;
///
/// let e = ReadError::UnsupportedVersion { found: 3, supported: 2 };
/// assert_eq!(
///     e.to_string(),
///     "trace format version 3 is not supported: this build reads version 2 only; \
///      read the trace with the taktsim release that wrote it"
/// );
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ReadError {
    /// Reading from the source failed.
    #[error("reading the trace failed at byte {offset}: {source}")]
    Io {
        /// Bytes read before the failure.
        offset: u64,
        /// The error of the source.
        #[source]
        source: io::Error,
    },
    /// The data does not start like a trace.
    #[error(
        "not a taktsim trace: it starts with {found:02x?}, a trace starts with {MAGIC:02x?} (\"TAKT\\r\\n\\x1a\\n\")"
    )]
    NotATrace {
        /// Up to the first 8 bytes.
        found: Vec<u8>,
    },
    /// The trace was written in another format version.
    #[error(
        "trace format version {found} is not supported: this build reads version {supported} only; \
         read the trace with the taktsim release that wrote it"
    )]
    UnsupportedVersion {
        /// The version in the trace.
        found: u16,
        /// The version this build reads.
        supported: u16,
    },
    /// The trace's records are laid out in another format: written by
    /// another engine, or another version of this one.
    #[error(
        "the trace's records are laid out as `{found}`, but this build reads `{expected}`; \
         read it with the engine that wrote it"
    )]
    RecordFormat {
        /// The format in the header.
        found: String,
        /// The reader's record format.
        expected: &'static str,
    },
    /// The trace's messages are of another type.
    #[error(
        "the trace's messages are encoded as `{found}`, but they are read as `{expected}`; \
         read it with the message type of the component package that wrote it"
    )]
    MessageFormat {
        /// The format in the header.
        found: String,
        /// The reader's message format.
        expected: &'static str,
    },
    /// The trace ends before its end marker: the writer did not finish,
    /// e.g. after a crash or with a full disk, or the file was cut.
    #[error(
        "the trace is cut off in the block at byte {offset}, after {records} complete records, \
         and has no end marker; the records before it are intact"
    )]
    Truncated {
        /// Where the incomplete block starts.
        offset: u64,
        /// Complete records before it.
        records: u64,
    },
    /// A block's bytes do not match its CRC32: the trace is damaged.
    #[error(
        "{block} at byte {offset} is damaged: its CRC32 is {stored:#010x}, its bytes give {computed:#010x}"
    )]
    Checksum {
        /// The damaged block.
        block: Block,
        /// Where it starts.
        offset: u64,
        /// The CRC32 stored in the trace.
        stored: u32,
        /// The CRC32 of the bytes read.
        computed: u32,
    },
    /// A value that the format does not allow.
    #[error("invalid {what} at byte {offset}: found {found}, allowed {allowed}")]
    Invalid {
        /// Where it is.
        offset: u64,
        /// What was read.
        what: &'static str,
        /// What was found.
        found: String,
        /// What is allowed.
        allowed: String,
    },
    /// A chunk is not the next one: a chunk is missing, repeated or empty.
    #[error(
        "chunk {chunk} at byte {offset} is out of sequence: it starts at record {found} with {records} records, \
         the next record is {expected}"
    )]
    OutOfSequence {
        /// The chunk's number, from 0.
        chunk: u64,
        /// Where it starts.
        offset: u64,
        /// The next record's position.
        expected: u64,
        /// The position of the chunk's first record.
        found: u64,
        /// The records the chunk says it holds.
        records: u32,
    },
    /// The end marker does not match what was read.
    #[error("the end marker states {stated} {what}, the trace has {counted}")]
    EndMismatch {
        /// What differs.
        what: &'static str,
        /// What the end marker states.
        stated: String,
        /// What was read.
        counted: String,
    },
    /// Bytes follow the end marker.
    #[error("unexpected data after the end marker at byte {offset}")]
    TrailingData {
        /// Where the data starts.
        offset: u64,
    },
    /// A record in an intact chunk cannot be decoded: written by a faulty
    /// writer or message encoding.
    #[error("record {record} is invalid: {source}")]
    Record {
        /// The record's position in the trace, from 0.
        record: u64,
        /// What is wrong.
        #[source]
        source: DecodeError,
    },
    /// The reader already returned an error.
    #[error("the trace reader already failed")]
    AlreadyFailed,
}
