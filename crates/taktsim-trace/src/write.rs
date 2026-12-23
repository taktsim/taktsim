//! The streaming trace writer (ADR-0004, ADR-0021).

use std::io::{self, Write};
use std::marker::PhantomData;

use sha2::{Digest, Sha256};
use taktsim_core::{RunOutcome, RunSummary, TraceRecord, TraceSink};
use taktsim_units::SimTime;

use crate::codec::{EncodeError, TraceMessage};
use crate::header::{CHUNK_CAPACITY, CHUNK_CRC_OVER, CHUNK_TAG, END_TAG, Header, TraceHash};
use crate::pack::Packer;
use crate::record;

/// How a run ended, as its trace states it (ADR-0022 §9): the simulation time
/// it reached and why it stopped. Time-weighted results need the end: the last
/// event is not it.
///
/// ```
/// use taktsim_core::RunOutcome;
/// use taktsim_trace::RunEnd;
///
/// let end = RunEnd { time: "8h".parse()?, outcome: RunOutcome::Horizon };
/// assert_eq!(end.to_string(), "8h (horizon)");
/// assert_eq!(RunEnd { time: "2s".parse()?, outcome: RunOutcome::Cancelled }.to_string(), "2s (cancelled)");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunEnd {
    /// The simulation time the run reached.
    pub time: SimTime,
    /// Why it stopped.
    pub outcome: RunOutcome,
}

impl std::fmt::Display for RunEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let outcome = match self.outcome {
            RunOutcome::Horizon => "horizon",
            RunOutcome::Idle => "idle",
            RunOutcome::EventLimit => "event limit",
            RunOutcome::Cancelled => "cancelled",
        };
        write!(f, "{} ({outcome})", self.time)
    }
}

/// What a finished trace holds, from the writer or from a reader that read
/// it to the end.
///
/// ```
/// use taktsim_trace::{Summary, TraceHash};
///
/// let s = Summary { records: 0, events: 0, chunks: 0, bytes: 100, hash: TraceHash::sha256(b""), end: None };
/// assert_eq!(s.records, 0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// Records in the trace.
    pub records: u64,
    /// Of these, delivered events.
    pub events: u64,
    /// Chunks the records are stored in.
    pub chunks: u64,
    /// The size of the trace in bytes.
    pub bytes: u64,
    /// The SHA-256 of the record stream.
    pub hash: TraceHash,
    /// How the run ended, if the writer was told
    /// ([`TraceWriter::run_ended`]). Without it, the trace says nothing
    /// about the time after its last record.
    pub end: Option<RunEnd>,
}

/// Writes a trace as the engine runs: pass it to
/// [`Engine::run`](taktsim_core::Engine::run) as the trace sink, state how the
/// run ended with [`run_ended`](Self::run_ended), then call
/// [`finish`](Self::finish).
///
/// Records are collected into one chunk of at most
/// [`CHUNK_CAPACITY`] bytes, which is packed and written out with its CRC32
/// when the next record does not fit, so memory stays at one chunk whatever
/// the length of the run. Recording cannot fail the run (ADR-0018): the first
/// error is kept, later records are dropped, and `finish` returns it. A
/// trace whose writer failed, was [abandoned](Self::abandon) after a failed
/// run, or was dropped without `finish` has no end marker, so readers report
/// it as truncated; only a dropped writer loses its open chunk.
///
/// ```
/// use taktsim_core::{Component, ComponentError, Context, Delivery, Engine, EngineConfig, Message, RunLimits};
/// use taktsim_trace::{DecodeError, Decoder, Encoder, Header, ModelHash, SystemHash, TraceMessage, TraceWriter};
///
/// #[derive(Debug)]
/// struct Tick;
/// impl Message for Tick {}
/// impl TraceMessage for Tick {
///     const FORMAT: &'static str = "tick/1";
///     fn encode(&self, _: &mut Encoder<'_>) {}
///     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
/// }
///
/// struct Clock;
/// impl Component<Tick> for Clock {
///     fn start(&mut self, ctx: &mut Context<'_, Tick>) -> Result<(), ComponentError> {
///         ctx.schedule("1s".parse()?, Tick)?;
///         Ok(())
///     }
///     fn handle(&mut self, _: Delivery<'_, Tick>, ctx: &mut Context<'_, Tick>) -> Result<(), ComponentError> {
///         ctx.schedule("1s".parse()?, Tick)?;
///         Ok(())
///     }
/// }
///
/// let mut engine = Engine::new(EngineConfig::new(1));
/// engine.add_component("clock", Box::new(Clock))?;
/// let header = Header::for_engine(&engine, ModelHash::sha256(b"clock"), SystemHash::sha256(b"clock"));
/// // A `File` in practice; a `Vec` here.
/// let mut writer = TraceWriter::new(Vec::new(), &header)?;
/// let ran = engine.run(RunLimits::until("1min".parse()?), &mut writer)?;
/// writer.run_ended(&ran);
/// let (bytes, summary) = writer.finish()?;
/// assert_eq!((summary.records, summary.events), (60, 60));
/// assert_eq!(summary.bytes, bytes.len() as u64);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct TraceWriter<W: Write, M> {
    out: W,
    /// The records of the open chunk, for the stream hash.
    chunk: Vec<u8>,
    /// The same records, to be packed.
    packer: Packer,
    chunk_records: u32,
    /// The time of the open chunk's first record, in ns.
    chunk_first_time: u64,
    /// Records in closed chunks.
    closed_records: u64,
    events: u64,
    chunks: u64,
    bytes: u64,
    components: usize,
    hasher: Sha256,
    end: Option<RunEnd>,
    error: Option<WriteError>,
    _message: PhantomData<fn(&M)>,
}

impl<W: Write, M: TraceMessage> TraceWriter<W, M> {
    /// A writer that writes `header` to `out` at once. `out` should not
    /// buffer: the writer writes whole chunks.
    ///
    /// # Errors
    ///
    /// [`WriteError::Header`] if a text in the header is longer than 65,535
    /// bytes, [`WriteError::MessageFormat`] if the header names another
    /// message format than `M`'s, [`WriteError::Io`] if `out` fails.
    ///
    /// ```
    /// use taktsim_trace::{Header, ModelHash, SystemHash, TraceWriter, WriteError};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let header = Header::new::<Tick>(ModelHash::default(), SystemHash::default(), Some(1), vec!["x".repeat(70_000)]);
    /// let result = TraceWriter::<_, Tick>::new(Vec::new(), &header);
    /// assert!(matches!(result, Err(WriteError::Header(_))));
    /// ```
    pub fn new(mut out: W, header: &Header) -> Result<Self, WriteError> {
        if header.message_format != M::FORMAT {
            return Err(WriteError::MessageFormat {
                header: header.message_format.clone(),
                messages: M::FORMAT,
            });
        }
        let bytes = header.encode().map_err(WriteError::Header)?;
        out.write_all(&bytes)
            .map_err(|source| WriteError::Io { offset: 0, source })?;
        Ok(Self {
            out,
            chunk: Vec::with_capacity(CHUNK_CAPACITY),
            packer: Packer::default(),
            chunk_records: 0,
            chunk_first_time: 0,
            closed_records: 0,
            events: 0,
            chunks: 0,
            bytes: bytes.len() as u64,
            components: header.components.len(),
            hasher: Sha256::new(),
            end: None,
            error: None,
            _message: PhantomData,
        })
    }

    /// States how the run ended, for the end marker (ADR-0022 §9). Replay then
    /// runs the engine to that time and finds an event the trace is missing,
    /// and a reader can weigh by time. Calling it again replaces the end, for a
    /// run advanced in steps.
    ///
    /// ```
    /// use taktsim_core::{RunOutcome, RunSummary};
    /// use taktsim_trace::{Header, ModelHash, RunEnd, SystemHash, TraceWriter};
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
    /// let mut writer = TraceWriter::<_, Tick>::new(Vec::new(), &header)?;
    /// writer.run_ended(&RunSummary { outcome: RunOutcome::Idle, events: 0, now: "1h".parse()? });
    /// let (_, summary) = writer.finish()?;
    /// assert_eq!(summary.end, Some(RunEnd { time: "1h".parse()?, outcome: RunOutcome::Idle }));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn run_ended(&mut self, summary: &RunSummary) {
        self.end = Some(RunEnd {
            time: summary.now,
            outcome: summary.outcome,
        });
    }

    /// Writes the last chunk and the end marker, flushes `out` and returns
    /// it with the trace's summary.
    ///
    /// # Errors
    ///
    /// The first error while recording or writing. The trace then has no
    /// end marker.
    ///
    /// ```
    /// use taktsim_trace::{Header, ModelHash, SystemHash, TraceWriter};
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
    /// let writer = TraceWriter::<_, Tick>::new(Vec::new(), &header)?;
    /// let (bytes, summary) = writer.finish()?;
    /// assert_eq!((summary.records, summary.chunks), (0, 0));
    /// assert_eq!(summary.bytes, bytes.len() as u64);
    /// # Ok::<(), taktsim_trace::WriteError>(())
    /// ```
    pub fn finish(mut self) -> Result<(W, Summary), WriteError> {
        if self.error.is_none() && !self.chunk.is_empty() {
            self.close_chunk();
        }
        if let Some(error) = self.error {
            return Err(error);
        }
        let records = self.closed_records;
        let hash = TraceHash::from_bytes(self.hasher.finalize().into());
        let mut end = Vec::with_capacity(1 + crate::header::END_SIZE);
        end.push(END_TAG);
        end.extend_from_slice(&records.to_le_bytes());
        end.extend_from_slice(&self.events.to_le_bytes());
        end.extend_from_slice(&self.chunks.to_le_bytes());
        end.extend_from_slice(hash.as_bytes());
        let (has_end, end_time, outcome) = self.end.map_or((0, 0, 0), |e| {
            (1, e.time.as_nanos(), crate::read::outcome_code(e.outcome))
        });
        end.push(has_end);
        end.extend_from_slice(&end_time.to_le_bytes());
        end.push(outcome);
        let crc = crc32fast::hash(&end);
        end.extend_from_slice(&crc.to_le_bytes());
        let offset = self.bytes;
        self.out
            .write_all(&end)
            .and_then(|()| self.out.flush())
            .map_err(|source| WriteError::Io { offset, source })?;
        let summary = Summary {
            records,
            events: self.events,
            chunks: self.chunks,
            bytes: self.bytes + end.len() as u64,
            hash,
            end: self.end,
        };
        Ok((self.out, summary))
    }

    /// Writes the open chunk and flushes `out`, but writes no end marker, and
    /// returns `out`: for a run that failed (spec §4, "a violation aborts the
    /// run with the event trace that led to it"). Readers then read every
    /// record, up to the one before the failure, and report the trace as cut
    /// off (ADR-0021).
    ///
    /// # Errors
    ///
    /// The first error while recording or writing. The trace then ends at the
    /// last chunk written before it.
    ///
    /// ```
    /// use taktsim_core::{Component, ComponentError, Context, Delivery, Engine, EngineConfig, Message, RunLimits};
    /// use taktsim_trace::{DecodeError, Decoder, Encoder, Header, ModelHash, ReadError, SystemHash, TraceMessage, TraceReader, TraceWriter};
    ///
    /// #[derive(Debug)]
    /// struct Tick;
    /// impl Message for Tick {}
    /// impl TraceMessage for Tick {
    ///     const FORMAT: &'static str = "tick/1";
    ///     fn encode(&self, _: &mut Encoder<'_>) {}
    ///     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// }
    ///
    /// /// Ticks every second and fails at the third tick.
    /// struct Fragile(u32);
    /// impl Component<Tick> for Fragile {
    ///     fn start(&mut self, ctx: &mut Context<'_, Tick>) -> Result<(), ComponentError> {
    ///         ctx.schedule("1s".parse()?, Tick)?;
    ///         Ok(())
    ///     }
    ///     fn handle(&mut self, _: Delivery<'_, Tick>, ctx: &mut Context<'_, Tick>) -> Result<(), ComponentError> {
    ///         self.0 += 1;
    ///         if self.0 == 3 {
    ///             return Err(ComponentError::Unexpected { state: "fragile", event: "a third tick".into() });
    ///         }
    ///         ctx.schedule("1s".parse()?, Tick)?;
    ///         Ok(())
    ///     }
    /// }
    ///
    /// let mut engine = Engine::new(EngineConfig::new(1));
    /// engine.add_component("fragile", Box::new(Fragile(0)))?;
    /// let header = Header::for_engine(&engine, ModelHash::sha256(b"f"), SystemHash::sha256(b"f"));
    /// let mut writer = TraceWriter::new(Vec::new(), &header)?;
    /// assert!(engine.run(RunLimits::until("1min".parse()?), &mut writer).is_err());
    /// let bytes = writer.abandon()?;
    /// let records: Vec<_> = TraceReader::<_, Tick>::new(bytes.as_slice())?.collect();
    /// // The two ticks before the failure are there, then the reader says the trace is cut off.
    /// assert!(records.len() >= 3);
    /// assert!(records[..records.len() - 1].iter().all(Result::is_ok));
    /// assert!(matches!(records.last(), Some(Err(ReadError::Truncated { .. }))));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn abandon(mut self) -> Result<W, WriteError> {
        if self.error.is_none() && !self.chunk.is_empty() {
            self.close_chunk();
        }
        if let Some(error) = self.error {
            return Err(error);
        }
        let offset = self.bytes;
        self.out
            .flush()
            .map_err(|source| WriteError::Io { offset, source })?;
        Ok(self.out)
    }

    /// Packs the open chunk and writes it: its header, then the packed
    /// records. The next record starts a new chunk.
    fn close_chunk(&mut self) {
        self.hasher.update(&self.chunk);
        let (packed, differences) = self.packer.pack();
        // Both fit a u32: `pack` checks the most they can be.
        let length = |bytes: usize| u32::try_from(bytes).unwrap_or(u32::MAX).to_le_bytes();
        let mut head = [0; 1 + crate::header::CHUNK_HEADER];
        head[0] = CHUNK_TAG;
        head[1..5].copy_from_slice(&length(packed.len()));
        head[5..9].copy_from_slice(&length(differences));
        head[9..13].copy_from_slice(&self.chunk_records.to_le_bytes());
        head[13..21].copy_from_slice(&self.closed_records.to_le_bytes());
        head[21..29].copy_from_slice(&self.chunk_first_time.to_le_bytes());
        let mut crc = crc32fast::Hasher::new();
        crc.update(&head[..CHUNK_CRC_OVER]);
        crc.update(&packed);
        head[CHUNK_CRC_OVER..].copy_from_slice(&crc.finalize().to_le_bytes());
        let offset = self.bytes;
        if let Err(source) = self
            .out
            .write_all(&head)
            .and_then(|()| self.out.write_all(&packed))
        {
            self.error = Some(WriteError::Io { offset, source });
            return;
        }
        self.bytes += (head.len() + packed.len()) as u64;
        self.chunks += 1;
        self.closed_records += u64::from(self.chunk_records);
        self.chunk.clear();
        self.chunk_records = 0;
    }
}

impl<W: Write, M: TraceMessage> TraceSink<M> for TraceWriter<W, M> {
    fn record(&mut self, trace_record: &TraceRecord<'_, M>) {
        if self.error.is_some() {
            return;
        }
        let index = self.closed_records + u64::from(self.chunk_records);
        let start = self.chunk.len();
        let mut message = match record::encode(trace_record, &mut self.chunk) {
            Ok(message) => message,
            Err(source) => {
                self.error = Some(WriteError::Encode {
                    record: index,
                    source,
                });
                return;
            }
        };
        let component = highest_component(trace_record).index();
        if component >= self.components {
            self.chunk.truncate(start);
            self.error = Some(WriteError::UnknownComponent {
                record: index,
                component,
                components: self.components,
            });
            return;
        }
        if self.chunk.len() > CHUNK_CAPACITY {
            // It does not fit: it starts the next chunk.
            let record = self.chunk.split_off(start);
            self.close_chunk();
            if self.error.is_some() {
                return;
            }
            self.chunk.extend_from_slice(&record);
            message -= start;
        }
        if self.chunk_records == 0 {
            self.chunk_first_time = record_time(trace_record).as_nanos();
        }
        self.packer.add(trace_record, &self.chunk[message..]);
        if let TraceRecord::Event { .. } = trace_record {
            self.events += 1;
        }
        self.chunk_records += 1;
        if self.chunk.len() == CHUNK_CAPACITY {
            self.close_chunk();
        }
    }
}

/// A record's time.
fn record_time<M>(record: &TraceRecord<'_, M>) -> SimTime {
    match record {
        TraceRecord::Event { time, .. }
        | TraceRecord::ItemCreated { time, .. }
        | TraceRecord::ItemDisposed { time, .. }
        | TraceRecord::Note { time, .. }
        | TraceRecord::Decision { time, .. } => *time,
    }
}

/// The highest-numbered component a record names.
fn highest_component<M>(record: &TraceRecord<'_, M>) -> taktsim_core::ComponentId {
    match record {
        TraceRecord::Event { target, from, .. } => *target.max(from),
        TraceRecord::ItemCreated { by, .. }
        | TraceRecord::ItemDisposed { by, .. }
        | TraceRecord::Note { by, .. }
        | TraceRecord::Decision { by, .. } => *by,
    }
}

/// Why a trace could not be written.
///
/// ```
/// use taktsim_trace::WriteError;
///
/// let e = WriteError::UnknownComponent { record: 4, component: 9, components: 3 };
/// assert_eq!(
///     e.to_string(),
///     "record 4 names component #9, but the header lists 3 components"
/// );
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WriteError {
    /// Writing to the output failed.
    #[error("writing the trace failed at byte {offset}: {source}")]
    Io {
        /// Bytes written before the failure.
        offset: u64,
        /// The error of the output.
        #[source]
        source: io::Error,
    },
    /// A value in the header does not fit the format.
    #[error("the trace header does not fit the format: {0}")]
    Header(#[source] EncodeError),
    /// The header names a different message format than the writer's
    /// message type.
    #[error("the header says messages are `{header}`, but this writer writes `{messages}`")]
    MessageFormat {
        /// The format in the header.
        header: String,
        /// The message type's format.
        messages: &'static str,
    },
    /// A record does not fit the format.
    #[error("record {record} does not fit the format: {source}")]
    Encode {
        /// The record's position in the trace, from 0.
        record: u64,
        /// What does not fit.
        #[source]
        source: EncodeError,
    },
    /// A record names a component that is not in the header.
    #[error(
        "record {record} names component #{component}, but the header lists {components} components"
    )]
    UnknownComponent {
        /// The record's position in the trace, from 0.
        record: u64,
        /// The component's number.
        component: usize,
        /// The components in the header.
        components: usize,
    },
}
