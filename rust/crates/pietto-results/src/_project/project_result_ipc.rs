//! Mirror of `pietto._project.project_result_ipc` (`src/pietto/_project/project_result_ipc.py`, 474 lines; Pietto 191f0eed).
#![cfg_attr(not(test), deny(clippy::panic, clippy::unwrap_used))]
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::io::Cursor;
use std::sync::Arc;

use arrow_buffer::Buffer;
use arrow_ipc::reader::StreamReader;
use arrow_ipc::{MessageHeader, MetadataVersion, root_as_message};
use arrow_schema::{ArrowError, SchemaRef};
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_emit::py::TimestampMeaningOrUUIDMeaning as Law;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_verification::CompiledSQLPlanVerification;
use pietto_project_base::_project::project_compiled_schema::{_wire, SchemaError, Value as Wire};
use pyvalue::json::{DumpsOptions, Key, Value as Json, dumps};
use pyvalue::{PyInt, PyStr};

use crate::_project::project_arrow_interop::{_capture, ManagedStream, Requested, group};
use crate::_project::project_arrow_result::ArrowResultBinding;
use crate::_project::project_result_binding::law_of;
use crate::_project::project_result_contract::{
    PiettoResultContract, Raise, ResultField, Roots, Shape, fail, verify_result_contract,
};
use crate::_project::project_result_contract_portable::export_result_contract;
use crate::_project::project_result_ingress::_ingest_reader;
use crate::_project::project_result_output::base_of;
use crate::_project::project_result_reader::{
    FiniteCompletion, FiniteReaderLimits, Source, source, verify_finite_completion,
};
use crate::arrow_ipc_cpp::{StreamWriter, WriteError};

/// py: `_project/project_result_ipc.py:24`: `struct.Struct(">12sQQQ32s32s")`, its size (big
/// endian, no padding): magic, three u64 counts, two SHA-256 digests.
pub const _HEADER_SIZE: usize = 12 + 3 * 8 + 32 + 32;

/// py: `_project/project_result_ipc.py:25`
pub const _MAGIC: &[u8; 12] = b"PIETTO-IPC1\x00";

/// py: `_project/project_result_ipc.py:26`
pub const _MAX_BYTES: i64 = 96 * 1024 * 1024;

/// py: `_project/project_result_ipc.py:27`
pub const _MAX_METADATA_ENTRIES: i64 = 1024;

/// py: `_project/project_result_ipc.py:31`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IPCLimits {
    pub max_bytes: i64,
}
impl Default for IPCLimits {
    fn default() -> Self {
        Self {
            max_bytes: _MAX_BYTES,
        }
    }
}

/// py: `_project/project_result_ipc.py:35`
pub fn _ceiling(limits: &IPCLimits) -> Result<i64, Raise> {
    if !(0..=_MAX_BYTES).contains(&limits.max_bytes) {
        return fail("LIMIT");
    }
    Ok(limits.max_bytes)
}

/// py: `_project/project_result_ipc.py:48`
pub fn _extent(
    expected_rows: i64,
    limits: &crate::_project::project_result_reader::FiniteReaderLimits,
) -> Result<[i64; 6], Raise> {
    let values = crate::_project::project_result_reader::_limits_values(limits)?;
    if !(0..=values[1]).contains(&expected_rows) {
        return fail("READER_DECLARATION");
    }
    Ok(values)
}

/// py: `_project/project_result_ipc.py:55`
pub fn _contract_digest(binding: &Arc<ArrowResultBinding>) -> Result<[u8; 32], Raise> {
    _capture(binding)?;
    let ast = base_of(&binding.producer.artifact)?.arena();
    contract_digest(ast, &binding.producer.contract)
}

/// py: `_project/project_result_ipc.py:60`: exact output-contract identity carried by every
/// frame header.
pub fn contract_digest(
    ast: &pietto_ast::ast_nodes::Ast,
    contract: &std::sync::Arc<PiettoResultContract>,
) -> Result<[u8; 32], Raise> {
    if let Verification::CompiledSQLPlanVerification(checked) = &contract.authority {
        return compiled_digest(ast, contract, checked);
    }
    let export = export_result_contract(ast, contract, &contract.authority, Default::default())?;
    Ok(pyvalue::hashlib::sha256_digest(export.canonical_bytes()))
}

/// `json.dumps` of a compiled record value (a tuple of plain values; any other object is not
/// JSON serializable).
fn plain(value: &Wire) -> Result<Json, Raise> {
    Ok(match value {
        Wire::None => Json::Null,
        Wire::Bool(value) => Json::Bool(*value),
        Wire::Int(value) => Json::Int(PyInt::from(*value)),
        Wire::Str(value) => Json::Str(PyStr::from(value.as_str())),
        Wire::Path(value) => Json::Str(value.clone()),
        Wire::Tuple(items) => Json::Array(items.iter().map(plain).collect::<Result<_, _>>()?),
        Wire::Address(_) | Wire::Scalar(_) => {
            return Err(Raise::Other(Raised::new(
                "TypeError",
                "a compiled record value is not JSON serializable",
            )));
        }
    })
}

/// py: `_project/project_result_ipc.py:70`: a compiled root's identity is the pin of its query
/// bundle plus the complete checked public shape.
fn compiled_digest(
    ast: &pietto_ast::ast_nodes::Ast,
    contract: &PiettoResultContract,
    checked: &CompiledSQLPlanVerification,
) -> Result<[u8; 32], Raise> {
    verify_result_contract(ast, contract, &contract.authority)?;
    let root = &checked.completed.root;
    let Some(bundle) = root.bundle.get() else {
        return fail("ROOT");
    };
    let text = |value: &str| Json::Str(PyStr::from(value));
    let int = |value: i64| Json::Int(PyInt::from(value));
    let scalar = |leaf: &ResultField| -> Result<Json, Raise> {
        let canonical = leaf.canonical().ok_or_else(|| {
            Raise::Other(Raised::new(
                "AttributeError",
                "'NestedShape' object has no attribute 'canonical'",
            ))
        })?;
        let law = match leaf.meaning.as_ref().map(law_of) {
            None => Json::Null,
            Some(Law::TimestampMeaning(law)) => Json::Array(vec![
                text("timestamp"),
                text(&law.calendar),
                text(&law.resolution),
                text(&law.timezone),
                Json::Array(law.lower.iter().copied().map(int).collect()),
                Json::Array(law.upper.iter().copied().map(int).collect()),
            ]),
            Some(Law::UUIDMeaning(law)) => Json::Array(vec![
                text("uuid"),
                text(&law.byte_order),
                int(law.byte_width),
            ]),
        };
        Ok(Json::Array(vec![
            int(leaf.ordinal),
            text(&leaf.label),
            text(canonical.kind.value()),
            text(&canonical.name),
            text(leaf.nullability.value()),
            law,
        ]))
    };
    // A flat contract keeps its v1 bytes. A collection is its container nullability and its
    // scalar child leaves in order; the element owner, ordering and LIMIT are bound by the pin
    // (Phase71 slice-07 4.2).
    let (mut fields, mut nested) = (Vec::new(), false);
    for leaf in &contract.shape.fields {
        let Shape::Nested(shape) = &leaf.shape else {
            fields.push(scalar(leaf)?);
            continue;
        };
        if (shape.fields.iter()).any(|child| !matches!(child.shape, Shape::Scalar(_))) {
            return fail("FIELD");
        }
        nested = true;
        fields.push(Json::Array(vec![
            int(leaf.ordinal),
            text(&leaf.label),
            text("collection"),
            text(leaf.nullability.value()),
            Json::Array(
                shape
                    .fields
                    .iter()
                    .map(|c| scalar(c))
                    .collect::<Result<_, _>>()?,
            ),
        ]));
    }
    let Roots::Compiled { multiplicity, .. } = &contract.roots else {
        unreachable!("verify_result_contract matched the compiled authority's roots")
    };
    let query = _wire(&Wire::Address(root.description.query.clone()))
        .map_err(|error| Raise::from(SchemaError::Compiled(error)))?;
    let format = if nested {
        "pietto.compiled-result-contract.v2"
    } else {
        "pietto.compiled-result-contract.v1"
    };
    let document = Json::Object(vec![
        (Key::Str(PyStr::from("fields")), Json::Array(fields)),
        (Key::Str(PyStr::from("format")), text(format)),
        (
            Key::Str(PyStr::from("multiplicity")),
            plain(&multiplicity.value)?,
        ),
        (Key::Str(PyStr::from("pin")), text(&bundle.pin)),
        (Key::Str(PyStr::from("query")), query),
    ]);
    let options = DumpsOptions {
        ensure_ascii: true,
        sort_keys: true,
        allow_nan: true,
        compact: true,
    };
    let dumped = dumps(&document, &options)
        .map_err(|error| Raise::Other(Raised::new("ValueError", &format!("{error:?}"))))?;
    let dumped = dumped.as_str().expect("ensure_ascii output is ASCII");
    Ok(pyvalue::hashlib::sha256_digest(dumped.as_bytes()))
}

/// py: `_project/project_result_ipc.py:138`
#[derive(Debug)]
pub struct _BoundedSink {
    pub ceiling: i64,
    pub data: Vec<u8>,
}

impl _BoundedSink {
    /// py: line 139
    pub fn new(ceiling: i64) -> Self {
        Self {
            ceiling,
            data: Vec::new(),
        }
    }

    /// py: line 143
    pub fn write(&mut self, data: &[u8]) -> Result<usize, Raise> {
        if (self.data.len() + data.len()) as i64 > self.ceiling {
            return fail("LIMIT");
        }
        self.data.extend_from_slice(data);
        Ok(data.len())
    }
}

/// py: `_project/project_result_ipc.py:149`. The writer is Arrow C++'s
/// (`crate::arrow_ipc_cpp`); the bridge consumer is this loop over the session's `_next`, so
/// its close has nothing to release. Python's `take([])` of an empty batch that keeps an offset
/// has no counterpart: `_copy_batch` delivers a zero-length column as a canonical empty array.
pub fn encode_ipc(
    binding: &Arc<ArrowResultBinding>,
    source: Source,
    expected_rows: Option<i64>,
    reader_limits: &FiniteReaderLimits,
    ipc_limits: &IPCLimits,
) -> Result<Vec<u8>, Raise> {
    let contract = _contract_digest(binding)?;
    let ceiling = _ceiling(ipc_limits)?;
    if ceiling < _HEADER_SIZE as i64 {
        return fail("LIMIT");
    }
    let mut session = _ingest_reader(binding, source, expected_rows, reader_limits, None)?;
    let mut sink = _BoundedSink::new(ceiling - _HEADER_SIZE as i64);
    let mut writer = None;
    let mut batches = 0;
    let mut errors = Vec::new();
    if let Err(primary) = _encode(
        binding,
        &contract,
        &mut session,
        &mut sink,
        &mut writer,
        &mut batches,
    ) {
        errors.push(session.primary_error().cloned().unwrap_or(primary));
    }
    if let Some(mut writer) = writer
        && let Err(cleanup) = writer.close(&mut |chunk: &[u8]| sink.write(chunk).map(drop))
    {
        errors.push(cleanup);
    }
    if let Err(cleanup) = session.close() {
        errors.push(cleanup);
    }
    if errors.len() > 1 {
        return Err(group("IPC write and cleanup failures", errors.len()));
    }
    if let Some(error) = errors.pop() {
        return match error {
            Raise::Result(_) => Err(error),
            _ => fail("IPC_WRITE"),
        };
    }
    let payload = sink.data;
    let claims = Claims {
        magic: *_MAGIC,
        rows: expected_rows.expect("an accepted reader declares its rows") as u64,
        batches,
        size: payload.len() as u64,
        contract,
        digest: pyvalue::hashlib::sha256_digest(&payload),
    };
    let mut frame = claims.pack().to_vec();
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// The `try` body of `encode_ipc` (py lines 168-196): a writer still in `writer` afterwards is
/// closed by the caller's cleanup.
fn _encode(
    binding: &Arc<ArrowResultBinding>,
    contract: &[u8; 32],
    session: &mut ManagedStream,
    sink: &mut _BoundedSink,
    writer: &mut Option<StreamWriter>,
    batches: &mut u64,
) -> Result<(), Raise> {
    let ipc_write =
        |error: ArrowError| Raise::from(Raised::new("ArrowException", &error.to_string()));
    session.__arrow_c_stream__(None)?;
    let started = writer.insert(StreamWriter::try_new(&binding.schema).map_err(ipc_write)?);
    let mut write = |chunk: &[u8]| sink.write(chunk).map(drop);
    while let Some(batch) = session._next()? {
        started
            .write_batch(&batch, &mut write)
            .map_err(|error| match error {
                WriteError::Sink(error) => error,
                WriteError::Arrow(error) => ipc_write(error),
            })?;
        *batches += 1;
    }
    let completion = session.input_completion()?;
    let expectation = session._reader.expectation().clone();
    verify_finite_completion(&session._reader, &expectation, completion.as_ref())?;
    if completion.expect("a verified completion").batches as u64 != *batches {
        return fail("IPC_COMPLETION");
    }
    let mut finished = writer.take().expect("the writer opened above");
    finished.close(&mut write)?;
    session.close()?;
    if session.state() != "CLOSED" || _contract_digest(binding)? != *contract {
        return fail("IPC_COMPLETION");
    }
    Ok(())
}

/// The unpacked `_HEADER` (`>12sQQQ32s32s`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claims {
    pub magic: [u8; 12],
    pub rows: u64,
    pub batches: u64,
    pub size: u64,
    pub contract: [u8; 32],
    pub digest: [u8; 32],
}
impl Claims {
    /// Decode the fixed-width prefix, leaving any following IPC payload untouched.
    pub fn unpack(data: &[u8]) -> Option<Self> {
        let (magic, data) = data.split_first_chunk()?;
        let (rows, data) = data.split_first_chunk()?;
        let (batches, data) = data.split_first_chunk()?;
        let (size, data) = data.split_first_chunk()?;
        let (contract, data) = data.split_first_chunk()?;
        let digest = data.first_chunk()?;
        Some(Self {
            magic: *magic,
            rows: u64::from_be_bytes(*rows),
            batches: u64::from_be_bytes(*batches),
            size: u64::from_be_bytes(*size),
            contract: *contract,
            digest: *digest,
        })
    }
    /// `_HEADER.pack(...)`.
    pub fn pack(&self) -> [u8; _HEADER_SIZE] {
        let mut out = [0; _HEADER_SIZE];
        out[..12].copy_from_slice(&self.magic);
        out[12..20].copy_from_slice(&self.rows.to_be_bytes());
        out[20..28].copy_from_slice(&self.batches.to_be_bytes());
        out[28..36].copy_from_slice(&self.size.to_be_bytes());
        out[36..68].copy_from_slice(&self.contract);
        out[68..].copy_from_slice(&self.digest);
        out
    }
}

/// py: `_project/project_result_ipc.py:236` (`type(data) is not bytes` is the shell's check).
pub fn _frame<'d>(
    data: &'d [u8],
    expected_rows: i64,
    reader_limits: &crate::_project::project_result_reader::FiniteReaderLimits,
    ipc_limits: &IPCLimits,
) -> Result<(Claims, &'d [u8]), Raise> {
    let ceiling = _ceiling(ipc_limits)?;
    let Some(claims) = Claims::unpack(data) else {
        return fail("IPC_FRAME");
    };
    if claims.magic != *_MAGIC || (data.len() - _HEADER_SIZE) as u64 != claims.size {
        return fail("IPC_FRAME");
    }
    if data.len() as i64 > ceiling {
        return fail("LIMIT");
    }
    let values = _extent(expected_rows, reader_limits)?;
    if claims.rows != expected_rows as u64 {
        return fail("IPC_EXTENT");
    }
    if claims.batches > values[0] as u64 {
        return fail("LIMIT");
    }
    let payload = &data[_HEADER_SIZE..];
    if pyvalue::hashlib::sha256_digest(payload) != claims.digest {
        return fail("IPC_FRAME");
    }
    Ok((claims, payload))
}

/// py: `_project/project_result_ipc.py:259` (`type(frame) is bytes` is the shell's check)
pub fn open_ipc(
    binding: &Arc<ArrowResultBinding>,
    frame: Buffer,
    expected_rows: i64,
    reader_limits: &FiniteReaderLimits,
    ipc_limits: &IPCLimits,
) -> Result<IPCStream, Raise> {
    let (claims, _) = _frame(&frame, expected_rows, reader_limits, ipc_limits)?;
    if _contract_digest(binding)? != claims.contract {
        return fail("IPC_CONTRACT");
    }
    let source = _open_reader(frame.slice(_HEADER_SIZE), reader_limits.max_batches)?;
    let managed = _ingest_reader(binding, source, Some(expected_rows), reader_limits, None)?;
    Ok(IPCStream::new(binding, frame, claims, managed))
}

/// py: `_project/project_result_ipc.py:286`
/// Retain immutable frame claims; all consumption state belongs to S09/S10. Python's
/// `_identity_check` guards swapped attributes: these fields are the stream's own.
pub struct IPCStream {
    pub _binding: Arc<ArrowResultBinding>,
    pub _frame: Buffer,
    pub _claims: Claims,
    pub _managed: ManagedStream,
}

impl IPCStream {
    /// py: line 289
    pub fn new(
        binding: &Arc<ArrowResultBinding>,
        frame: Buffer,
        claims: Claims,
        managed: ManagedStream,
    ) -> Self {
        Self {
            _binding: binding.clone(),
            _frame: frame,
            _claims: claims,
            _managed: managed,
        }
    }

    /// py: line 315
    pub fn _check(&self) -> Result<(), Raise> {
        self._managed._reader._check_original()?;
        if Claims::unpack(&self._frame).as_ref() != Some(&self._claims)
            || _contract_digest(&self._binding)? != self._claims.contract
        {
            return fail("IPC_IDENTITY");
        }
        Ok(())
    }

    /// py: line 325
    pub fn state(&self) -> &'static str {
        self._managed.state()
    }

    /// py: line 329
    pub fn primary_error(&self) -> Option<&Raise> {
        self._managed.primary_error()
    }

    /// py: line 333
    pub fn input_completion(&mut self) -> Result<Option<Arc<FiniteCompletion>>, Raise> {
        self._managed.input_completion()
    }

    /// py: line 337
    pub fn completion(&mut self) -> Result<Option<Arc<FiniteCompletion>>, Raise> {
        if self._managed.state() != "CLOSED" {
            return Ok(None);
        }
        verify_ipc_completion(self).map(Some)
    }

    /// py: line 342: arms the managed stream (see `ManagedStream.__arrow_c_stream__`).
    pub fn __arrow_c_stream__(&mut self, requested_schema: Requested) -> Result<SchemaRef, Raise> {
        self._check()?;
        self._managed.__arrow_c_stream__(requested_schema)
    }

    /// py: line 346
    pub fn close(&mut self) -> Result<(), Raise> {
        self._managed.close()
    }

    /// py: line 350
    pub fn __enter__(&self) -> Result<(), Raise> {
        self._check()
    }

    /// py: line 354
    pub fn __exit__(&mut self, error: Option<Raise>) -> Result<(), Raise> {
        self._managed.__exit__(error)
    }
}

/// py: `_project/project_result_ipc.py:359`
pub fn verify_ipc_completion(session: &mut IPCStream) -> Result<Arc<FiniteCompletion>, Raise> {
    session._check()?;
    let managed = &mut session._managed;
    let completion = managed.input_completion()?;
    if managed.state() != "CLOSED"
        || managed.primary_error().is_some()
        || !managed.cleanup_errors().is_empty()
    {
        return fail("IPC_COMPLETION");
    }
    let expectation = managed._reader.expectation().clone();
    verify_finite_completion(&managed._reader, &expectation, completion.as_ref())?;
    let completion = completion.expect("a verified completion");
    if !Arc::ptr_eq(&completion.binding, &session._binding)
        || completion.rows as u64 != session._claims.rows
        || completion.batches as u64 != session._claims.batches
    {
        return fail("IPC_COMPLETION");
    }
    Ok(completion)
}

/// py: `_project/project_result_ipc.py:383` (the SDK handoff `RecordBatchReader.from_stream`
/// has no counterpart: the arrow-rs stream reader is the source)
pub fn _open_reader(payload: Buffer, max_batches: i64) -> Result<Source, Raise> {
    _admit_payload(&payload, max_batches)?;
    match StreamReader::try_new(Cursor::new(payload), None) {
        Ok(reader) => Ok(source(reader)),
        Err(_) => fail("IPC_READ"),
    }
}

/// py: `_project/project_result_ipc.py:406`
/// Refuse compressed or dictionary-encoded IPC before any body is decoded. Inspect-only: the
/// walk follows Arrow C++'s message framing and leaves framing damage to the reader, which stops
/// at the same message; it ends where the reader must (the schema, `max_batches` batches and
/// the one more the reader decodes before `LIMIT`).
pub fn _admit_payload(payload: &[u8], max_batches: i64) -> Result<(), Raise> {
    let mut at = 0;
    for _ in 0..max_batches + 2 {
        let Some((metadata, header, end)) = _next_message(payload, at) else {
            return Ok(()); // the end, or framing damage
        };
        if header == MessageHeader::DictionaryBatch
            || (header == MessageHeader::RecordBatch && _compressed(metadata)?)
        {
            return fail("IPC_ENCODING");
        }
        at = end;
    }
    Ok(())
}

/// `MessageReader.read_next_message` (Arrow C++ `MessageDecoder`): the metadata, header type and
/// end of the message at `at`; None at the end of the stream or at framing damage.
fn _next_message(payload: &[u8], mut at: usize) -> Option<(&[u8], MessageHeader, usize)> {
    let word = |at: usize| Some(i32::from_le_bytes(*payload.get(at..)?.first_chunk()?));
    let mut length = word(at)?;
    at += 4;
    if length == -1 {
        // The continuation token, then the metadata length; without it, a legacy length.
        length = word(at)?;
        at += 4;
    }
    // Zero is the end-of-stream marker, a negative length is damage.
    let length = usize::try_from(length).ok().filter(|n| *n > 0)?;
    let metadata = payload.get(at..at + length)?;
    let message = root_as_message(metadata).ok()?;
    if !(MetadataVersion::V4..=MetadataVersion::V5).contains(&message.version()) {
        return None;
    }
    let body = usize::try_from(message.bodyLength()).ok()?;
    let end = (at + length + body <= payload.len()).then_some(at + length + body)?;
    Some((metadata, message.header_type(), end))
}

/// `struct.unpack_from` with explicit bounds: struct reads a negative offset from the end.
fn _read(data: &[u8], at: i64, size: i64) -> Result<&[u8], Raise> {
    if at < 0 || at > data.len() as i64 - size {
        return fail("IPC_READ");
    }
    Ok(&data[at as usize..(at + size) as usize])
}

/// A little-endian integer of `size` bytes at `at` (`<H`, `<I`; `<h`, `<i` when `signed`).
fn _int(data: &[u8], at: i64, size: i64, signed: bool) -> Result<i64, Raise> {
    let bytes = _read(data, at, size)?;
    let mut word = [0u8; 8];
    word[..bytes.len()].copy_from_slice(bytes);
    let value = u64::from_le_bytes(word) as i64;
    let bits = 8 * size as u32;
    Ok(if signed && value >> (bits - 1) == 1 {
        value - (1 << bits)
    } else {
        value
    })
}

/// A table's field `slot`, or None when absent.
fn _field(data: &[u8], table: i64, slot: i64) -> Result<Option<i64>, Raise> {
    let vtable = table - _int(data, table, 4, true)?;
    if _int(data, vtable, 2, false)? < 6 + 2 * slot {
        return Ok(None);
    }
    let offset = _int(data, vtable + 4 + 2 * slot, 2, false)?;
    Ok((offset != 0).then_some(table + offset))
}

/// The table or vector an offset field points at.
fn _target(data: &[u8], at: i64) -> Result<i64, Raise> {
    Ok(at + _int(data, at, 4, false)?)
}

/// py: `_project/project_result_ipc.py:430`
/// Whether a RecordBatch Message flatbuffer names a body compression: `RecordBatch.compression`,
/// or, for a V4 Message, Arrow 0.17's `ARROW:experimental_compression` key in
/// `Message.custom_metadata`, refused whatever codec it names.
pub fn _compressed(metadata: &[u8]) -> Result<bool, Raise> {
    let data = metadata;
    let message = _target(data, 0)?;
    if let Some(header) = _field(data, message, 2)? // Message.header
        && _field(data, _target(data, header)?, 3)?.is_some()
    {
        return Ok(true); // RecordBatch.compression
    }
    let (version, entries) = (_field(data, message, 0)?, _field(data, message, 4)?);
    let Some(version) = version else {
        return Ok(false);
    };
    if _int(data, version, 2, true)? != 3 {
        return Ok(false); // not MetadataVersion.V4
    }
    let Some(entries) = entries else {
        return Ok(false); // no Message.custom_metadata
    };
    let vector = _target(data, entries)?;
    let count = _int(data, vector, 4, false)?;
    let end = vector + 4 + 4 * count;
    if count > _MAX_METADATA_ENTRIES || end > data.len() as i64 {
        return fail("IPC_READ");
    }
    for at in (vector + 4..end).step_by(4) {
        if let Some(key) = _field(data, _target(data, at)?, 0)? {
            // KeyValue.key, a flatbuffer string: its length, then its bytes.
            let text = _target(data, key)?;
            let size = _int(data, text, 4, false)?;
            if _read(data, text + 4, size)? == b"ARROW:experimental_compression" {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
