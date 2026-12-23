//! The trace header, hashes and the file layout constants (ADR-0021).

use std::fmt;

use sha2::{Digest, Sha256};
use taktsim_core::{ComponentId, ENGINE_VERSION, Engine};

use crate::codec::{EncodeError, Encoder, TraceMessage};

/// The first bytes of every trace: `TAKT`, then CR LF, SUB, LF, so a
/// conversion of line endings or a text-mode transfer is detected (as in
/// PNG).
///
/// ```
/// assert_eq!(&taktsim_trace::MAGIC[..4], b"TAKT");
/// ```
pub const MAGIC: [u8; 8] = *b"TAKT\r\n\x1a\n";

/// The trace format version this build writes and reads. A reader refuses
/// every other version (ADR-0021).
///
/// ```
/// assert_eq!(taktsim_trace::FORMAT_VERSION, 4);
/// ```
pub const FORMAT_VERSION: u16 = 4;

/// The name and version of the record layout this build writes and reads:
/// the kinds of records and their fields after the common prefix (kind,
/// length, time). It names the engine's vocabulary, as
/// [`TraceMessage::FORMAT`] names a component package's; a reader refuses
/// a trace whose records are of another format (ADR-0021, owner's
/// decision 2026-11-05).
///
/// ```
/// assert_eq!(taktsim_trace::RECORD_FORMAT, "taktsim-core/3");
/// ```
pub const RECORD_FORMAT: &str = "taktsim-core/3";

/// The most record bytes in one chunk, before it is packed: 64 KiB
/// (ADR-0004, ADR-0060). A writer holds at most one chunk in memory, packed
/// and unpacked, and a reader too.
///
/// ```
/// assert_eq!(taktsim_trace::CHUNK_CAPACITY, 65_536);
/// ```
pub const CHUNK_CAPACITY: usize = 64 * 1024;

/// Starts a chunk.
pub(crate) const CHUNK_TAG: u8 = b'C';
/// Starts the end marker.
pub(crate) const END_TAG: u8 = b'E';
/// A chunk's header after its tag: length of the packed records u32, length
/// of their differences before LZ4 u32, records u32, index of the first
/// record u64, time of the first record u64 (ns), CRC32 u32.
pub(crate) const CHUNK_HEADER: usize = 4 + 4 + 4 + 8 + 8 + 4;
/// The bytes of a chunk's header, tag included, that its CRC32 covers.
pub(crate) const CHUNK_CRC_OVER: usize = 1 + CHUNK_HEADER - 4;
/// The end marker after its tag: records u64, events u64, chunks u64, the
/// stream hash, has end u8, end time u64 (ns), outcome u8, CRC32 u32.
pub(crate) const END_SIZE: usize = 8 + 8 + 8 + 32 + 1 + 8 + 1 + 4;

/// A SHA-256 digest, written as 64 lowercase hex digits.
fn hex(bytes: &[u8; 32], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    bytes.iter().try_for_each(|b| write!(f, "{b:02x}"))
}

/// The hash of the model a trace was produced from (ADR-0002: SHA-256 of
/// the canonical model).
///
/// ```
/// use taktsim_trace::ModelHash;
///
/// let hash = ModelHash::sha256(b"abc");
/// assert_eq!(hash.to_string(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
/// assert_eq!(ModelHash::from_bytes(*hash.as_bytes()), hash);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ModelHash([u8; 32]);

impl ModelHash {
    /// A hash computed elsewhere, e.g. by the model loader.
    ///
    /// ```
    /// assert_eq!(taktsim_trace::ModelHash::from_bytes([0; 32]), Default::default());
    /// ```
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The SHA-256 of `data`, e.g. a canonical model text.
    ///
    /// ```
    /// let a = taktsim_trace::ModelHash::sha256(b"line: 1");
    /// assert_ne!(a, taktsim_trace::ModelHash::sha256(b"line: 2"));
    /// ```
    #[must_use]
    pub fn sha256(data: &[u8]) -> Self {
        Self(Sha256::digest(data).into())
    }

    /// The 32 bytes.
    ///
    /// ```
    /// assert_eq!(taktsim_trace::ModelHash::default().as_bytes(), &[0; 32]);
    /// ```
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for ModelHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        hex(&self.0, f)
    }
}

/// The hash of the system a trace was produced from (ADR-0020: SHA-256 of
/// the canonical `format`, `components` and `flow` sections). It stays the
/// same when only what is asked of the system changes (horizon, seed,
/// precision), so a calibration certificate can be bound to it.
///
/// ```
/// use taktsim_trace::SystemHash;
///
/// let hash = SystemHash::sha256(b"abc");
/// assert_eq!(hash.to_string(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
/// assert_eq!(SystemHash::from_bytes(*hash.as_bytes()), hash);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SystemHash([u8; 32]);

impl SystemHash {
    /// A hash computed elsewhere, e.g. by the model loader.
    ///
    /// ```
    /// assert_eq!(taktsim_trace::SystemHash::from_bytes([0; 32]), Default::default());
    /// ```
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The SHA-256 of `data`, e.g. the canonical system sections.
    ///
    /// ```
    /// let a = taktsim_trace::SystemHash::sha256(b"line: 1");
    /// assert_ne!(a, taktsim_trace::SystemHash::sha256(b"line: 2"));
    /// ```
    #[must_use]
    pub fn sha256(data: &[u8]) -> Self {
        Self(Sha256::digest(data).into())
    }

    /// The 32 bytes.
    ///
    /// ```
    /// assert_eq!(taktsim_trace::SystemHash::default().as_bytes(), &[0; 32]);
    /// ```
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for SystemHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        hex(&self.0, f)
    }
}

/// The SHA-256 of a trace's record stream: every record's bytes, in order,
/// without the header and the chunk framing (ADR-0021). Two runs with the
/// same hash produced the same records; it does not depend on the engine
/// version written in the header or on chunk boundaries.
///
/// ```
/// use taktsim_trace::TraceHash;
///
/// let empty = TraceHash::sha256(b"");
/// assert!(empty.to_string().starts_with("e3b0c442"));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TraceHash([u8; 32]);

impl TraceHash {
    /// A hash read from somewhere else.
    ///
    /// ```
    /// assert_eq!(taktsim_trace::TraceHash::from_bytes([0; 32]), Default::default());
    /// ```
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The SHA-256 of `data`, e.g. of a whole trace file.
    ///
    /// ```
    /// let h = taktsim_trace::TraceHash::sha256(b"abc");
    /// assert!(h.to_string().starts_with("ba7816bf"));
    /// ```
    #[must_use]
    pub fn sha256(data: &[u8]) -> Self {
        Self(Sha256::digest(data).into())
    }

    /// The 32 bytes.
    ///
    /// ```
    /// assert_eq!(taktsim_trace::TraceHash::default().as_bytes(), &[0; 32]);
    /// ```
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for TraceHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        hex(&self.0, f)
    }
}

/// What a trace was produced from: its provenance (spec §7 Layer 3). Written
/// once, at the start of the trace.
///
/// ```
/// use taktsim_core::{Component, ComponentError, Context, Delivery, Engine, EngineConfig, Message};
/// use taktsim_trace::{DecodeError, Decoder, Encoder, Header, ModelHash, SystemHash, TraceMessage};
///
/// #[derive(Debug)]
/// struct Tick;
/// impl Message for Tick {}
/// impl TraceMessage for Tick {
///     const FORMAT: &'static str = "tick/1";
///     fn encode(&self, _: &mut Encoder<'_>) {}
///     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
/// }
/// struct Idle;
/// impl Component<Tick> for Idle {
///     fn handle(&mut self, _: Delivery<'_, Tick>, _: &mut Context<'_, Tick>) -> Result<(), ComponentError> { Ok(()) }
/// }
///
/// let mut engine = Engine::new(EngineConfig::new(42));
/// engine.add_component("m1", Box::new(Idle))?;
/// let header = Header::for_engine(&engine, ModelHash::sha256(b"model"), SystemHash::sha256(b"system"));
/// assert_eq!(header.seed, Some(42));
/// assert_eq!(header.components, ["m1"]);
/// assert_eq!(header.message_format, "tick/1");
/// assert_eq!(header.record_format, taktsim_trace::RECORD_FORMAT);
/// assert_eq!(header.engine_version, taktsim_core::ENGINE_VERSION);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// The engine version that wrote the trace
    /// ([`ENGINE_VERSION`]).
    pub engine_version: String,
    /// How records are laid out ([`RECORD_FORMAT`]): the engine's
    /// vocabulary.
    pub record_format: String,
    /// How messages are encoded ([`TraceMessage::FORMAT`]): the component
    /// package's vocabulary.
    pub message_format: String,
    /// The model the run came from: the exact run, replayable.
    pub model_hash: ModelHash,
    /// The system the run came from: the same across horizons and seeds.
    pub system_hash: SystemHash,
    /// The run's seed; `None` for a run of a model that draws nothing, which
    /// has no seed (ADR-0024 §5, §7). Written as `has seed` and `seed`.
    pub seed: Option<u64>,
    /// The components' model ids, in the order they were added: records
    /// refer to components by position in this list.
    pub components: Vec<String>,
}

impl Header {
    /// A header for messages of type `M`, written by this engine version.
    ///
    /// ```
    /// use taktsim_trace::{Header, ModelHash, SystemHash};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let header = Header::new::<Tick>(ModelHash::default(), SystemHash::default(), Some(7), vec!["m1".into()]);
    /// assert_eq!(header.message_format, "tick/1");
    /// ```
    #[must_use]
    pub fn new<M: TraceMessage>(
        model_hash: ModelHash,
        system_hash: SystemHash,
        seed: Option<u64>,
        components: Vec<String>,
    ) -> Self {
        Self {
            engine_version: ENGINE_VERSION.to_owned(),
            record_format: RECORD_FORMAT.to_owned(),
            message_format: M::FORMAT.to_owned(),
            model_hash,
            system_hash,
            seed,
            components,
        }
    }

    /// The header for a run of `engine`: its seed and components. Build it
    /// after adding the components.
    ///
    /// ```
    /// use taktsim_core::{Engine, EngineConfig};
    /// use taktsim_trace::{Header, ModelHash, SystemHash};
    /// # use taktsim_trace::{DecodeError, Decoder, Encoder, TraceMessage};
    /// # #[derive(Debug)] struct Tick;
    /// # impl taktsim_core::Message for Tick {}
    /// # impl TraceMessage for Tick {
    /// #     const FORMAT: &'static str = "tick/1";
    /// #     fn encode(&self, _: &mut Encoder<'_>) {}
    /// #     fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> { Ok(Tick) }
    /// # }
    ///
    /// let engine: Engine<Tick> = Engine::new(EngineConfig::new(9));
    /// let header = Header::for_engine(&engine, ModelHash::default(), SystemHash::default());
    /// assert_eq!((header.seed, header.components.len()), (Some(9), 0));
    /// ```
    #[must_use]
    pub fn for_engine<M: TraceMessage>(
        engine: &Engine<M>,
        model_hash: ModelHash,
        system_hash: SystemHash,
    ) -> Self {
        Self::new::<M>(
            model_hash,
            system_hash,
            Some(engine.config().seed),
            component_names(engine),
        )
    }

    /// The header's bytes, CRC included.
    pub(crate) fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut bytes = Vec::new();
        let mut out = Encoder::new(&mut bytes);
        for b in MAGIC {
            out.u8(b);
        }
        out.u16(FORMAT_VERSION);
        out.str(&self.engine_version);
        out.str(&self.record_format);
        out.str(&self.message_format);
        for b in self.model_hash.as_bytes() {
            out.u8(*b);
        }
        for b in self.system_hash.as_bytes() {
            out.u8(*b);
        }
        // `has seed`, then the seed, 0 if none: the pattern of events' `has
        // item` and the end marker's `has end`.
        out.u8(u8::from(self.seed.is_some()));
        out.u64(self.seed.unwrap_or(0));
        // The count is a component number too: at most u32::MAX.
        out.component(ComponentId::from_index(self.components.len()));
        for name in &self.components {
            out.str(name);
        }
        out.finish()?;
        let crc = crc32fast::hash(&bytes);
        bytes.extend_from_slice(&crc.to_le_bytes());
        Ok(bytes)
    }
}

/// The model ids of `engine`'s components, in order.
pub(crate) fn component_names<M: TraceMessage>(engine: &Engine<M>) -> Vec<String> {
    (0..)
        .map_while(|index| engine.component_name(ComponentId::from_index(index)))
        .map(str::to_owned)
        .collect()
}
