//! Mirror of `pietto._project.project_arrow_interop` (`src/pietto/_project/project_arrow_interop.py`, 647 lines; Pietto 191f0eed).
//!
//! Private CPU protocol exchange; buffer policy and C handle transfer are separate.
//!
//! The protocol objects themselves (PyCapsules, the `__arrow_c_*__` hooks, `_cpu_hook`'s
//! attribute reads, `_ArrayProvider`, `_StreamProvider`, `pa.record_batch`,
//! `RecordBatchReader.from_batches`/`from_stream` and the bridge they build, `_close_bridge`,
//! `_export_array`) belong to the PyO3 glue in pietto-native: here a transfer hands back the
//! arrow-rs `RecordBatch` (or schema) the glue exports, a provider is a closure returning what
//! the glue imported, and a requested schema arrives imported (`Requested`). Python's identity
//! guards (weak self references, the original batch, lease and limit values, `__del__`) protect
//! attributes a caller could swap; here those fields belong to the state machine and bindings
//! and leases are immutable behind `Arc`, so the checks that remain are the binding and lease
//! laws, the buffer policy and the transfer, stream and cleanup state machines. Readers and
//! sources move in, so a refused one is dropped (closed), which cannot fail.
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

use std::sync::{Arc, Mutex, PoisonError, Weak};

use arrow_array::{RecordBatch, make_array};
use arrow_buffer::{BooleanBuffer, Buffer, NullBuffer};
use arrow_data::{ArrayData, BufferSpec, layout};
use arrow_schema::{ArrowError, DataType, Schema, SchemaRef};
use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_arrow_result::{
    _build_owned_batch_with_usage, _checked_batch_counts, _checked_batch_usage, _empty_array,
    _verify_schema, ArrowResultBinding, BatchLimits, Carrier, Value, retained,
    verify_arrow_binding,
};
use crate::_project::project_result_contract::{Raise, ResultError, fail};
use crate::_project::project_result_reader::{
    _limits_values, _verify_binding_snapshot, CheckedFiniteReader, FiniteCompletion,
    FiniteReaderLimits, Source, open_finite_reader,
};

/// A caller's object compared by identity (`is`): a lease's carrier and owner.
pub type Identity = Arc<dyn std::any::Any + Send + Sync>;

/// py: `_project/project_arrow_interop.py:22`
pub struct BorrowLease {
    pub source: Identity,
    pub binding: Arc<ArrowResultBinding>,
    pub owner: Option<Identity>,
    pub non_mutation: bool,
}

/// A lease and the identity of the carrier it must name (`lease.source is source`).
pub type Lease<'a> = (&'a Arc<BorrowLease>, &'a Identity);

/// `_lease_capture`'s `(lease, source, binding, owner)`.
#[derive(Clone)]
pub struct LeaseCapture {
    pub lease: Arc<BorrowLease>,
    pub source: Identity,
    pub binding: Arc<ArrowResultBinding>,
    pub owner: Identity,
}

/// py: `_project/project_arrow_interop.py:29`
pub fn _lease_capture(
    lease: Option<Lease<'_>>,
    binding: &Arc<ArrowResultBinding>,
) -> Result<Option<LeaseCapture>, Raise> {
    let Some((lease, source)) = lease else {
        return Ok(None);
    };
    match &lease.owner {
        Some(owner)
            if Arc::ptr_eq(&lease.source, source)
                && Arc::ptr_eq(&lease.binding, binding)
                && lease.non_mutation =>
        {
            Ok(Some(LeaseCapture {
                lease: lease.clone(),
                source: source.clone(),
                binding: binding.clone(),
                owner: owner.clone(),
            }))
        }
        _ => fail("INTEROP_LEASE"),
    }
}

/// py: `_project/project_arrow_interop.py:46`
pub fn _check_lease(captured: Option<&LeaseCapture>) -> Result<(), Raise> {
    let Some(captured) = captured else {
        return Ok(());
    };
    match _lease_capture(Some((&captured.lease, &captured.source)), &captured.binding)? {
        Some(actual) if Arc::ptr_eq(&actual.owner, &captured.owner) => Ok(()),
        _ => fail("INTEROP_LEASE"),
    }
}

/// `_capture`'s `(binding, roots, schema, policies)`: the roots and policy snapshots fold into
/// the binding's `Arc` and the schema is `binding.schema`.
pub type Captured = Arc<ArrowResultBinding>;

/// py: `_project/project_arrow_interop.py:54`
pub fn _capture(binding: &Arc<ArrowResultBinding>) -> Result<Captured, Raise> {
    verify_arrow_binding(binding, &binding.producer)?;
    Ok(binding.clone())
}

/// py: `_project/project_arrow_interop.py:61`
pub fn _check_binding(captured: &Captured) -> Result<(), Raise> {
    _verify_binding_snapshot(captured)
}

/// A consumer's requested schema as the glue imported its capsule
/// (`Schema._import_from_c_capsule`): `None` when none was passed, `Err` when the import failed.
pub type Requested = Option<Result<Schema, ArrowError>>;

/// py: `_project/project_arrow_interop.py:65`
pub fn _request(capsule: Requested, captured: &Captured) -> Result<(), Raise> {
    _check_binding(captured)?;
    match capsule {
        None => Ok(()),
        Some(Ok(requested)) if _verify_schema(&requested, captured).is_ok() => Ok(()),
        Some(_) => fail("INTEROP_REQUEST"),
    }
}

/// py: `_project/project_arrow_interop.py:86`: an owned copy, or the borrowed buffer itself
/// (`_LeasedBuffer`: an arrow-rs buffer shares its allocation, which keeps the source memory
/// alive; the lease and its owner live in the managed object).
pub fn _buffer(buffer: &Buffer, lease: Option<&LeaseCapture>) -> Buffer {
    match lease {
        None => Buffer::from(buffer.as_slice()),
        Some(_) => buffer.clone(),
    }
}

/// `pa.Array.from_buffers(kind, len(array), [validity, *buffers], offset=array.offset,
/// null_count=-1, children=children)` over `_buffer` copies. PyArrow keeps the source's bitmap
/// even without a NULL under the offset and length; arrow-rs's `build` drops such a bitmap and
/// only `ArrayData::slice` keeps one, so the copy is built as the parent its buffers hold (from
/// offset 0, where the NULL of the source's parent lies) and sliced back.
fn _from_buffers(
    data: &ArrayData,
    kind: &DataType,
    buffers: &[Buffer],
    children: Vec<ArrayData>,
    lease: Option<&LeaseCapture>,
) -> Result<ArrayData, ArrowError> {
    let nulls = data.nulls().map(|nulls| {
        let bits = _buffer(nulls.buffer(), lease);
        NullBuffer::new(BooleanBuffer::new(bits, nulls.offset(), nulls.len()))
    });
    let copied = ArrayData::builder(kind.clone())
        .len(data.len())
        .offset(data.offset())
        .nulls(nulls.clone())
        .buffers(buffers.iter().map(|b| _buffer(b, lease)).collect())
        .child_data(children)
        .build()?;
    Ok(match nulls {
        Some(nulls) if copied.nulls().is_none() => _parent(&copied, &nulls).unwrap_or(copied),
        _ => copied,
    })
}

/// `copied` with `nulls`, as the slice of the parent its buffers hold; None when that parent has
/// no NULL either (or its bitmap starts after the values).
fn _parent(copied: &ArrayData, nulls: &NullBuffer) -> Option<ArrayData> {
    let (offset, len) = (copied.offset(), copied.len());
    let shift = nulls.offset().checked_sub(offset)?;
    let first = copied.buffers().first()?.len();
    let held = match layout(copied.data_type()).buffers.first()? {
        BufferSpec::BitMap => first * 8,
        BufferSpec::FixedWidth { byte_width, .. } => {
            let offsets = matches!(
                copied.data_type(),
                DataType::Utf8
                    | DataType::LargeUtf8
                    | DataType::Binary
                    | DataType::LargeBinary
                    | DataType::List(_)
                    | DataType::LargeList(_)
            );
            (first / byte_width).checked_sub(usize::from(offsets))?
        }
        _ => return None,
    };
    let length = held.min(nulls.buffer().len() * 8 - shift);
    let bits = BooleanBuffer::new(nulls.buffer().clone(), shift, length);
    let parent = (copied.clone().into_builder())
        .len(length)
        .offset(0)
        .nulls(Some(NullBuffer::new(bits)))
        .build()
        .ok()?;
    parent.nulls()?;
    Some(parent.slice(offset, len))
}

/// py: `_project/project_arrow_interop.py:94`
/// The canonical owned empty array of a nested-column type at any depth.
pub fn _empty(kind: &DataType) -> ArrayData {
    _empty_array(kind).to_data()
}

/// py: `_project/project_arrow_interop.py:99`
/// Structural copy of a column window stamped with the verified type at every depth, and the
/// size of the buffers PyArrow's copy holds (R-W9-48 2b: from the copied buffer list, since
/// arrow-rs drops a copied null buffer without a null where `from_buffers(null_count=-1)` keeps
/// it). A zero-length array is replaced; the struct validity is dropped (the source check
/// already refused a null element inside the referenced range).
pub fn _nested(
    data: &ArrayData,
    kind: &DataType,
    lease: Option<&LeaseCapture>,
) -> Result<(ArrayData, i64), ArrowError> {
    if data.is_empty() {
        let empty = _empty(kind);
        let size = retained(&empty);
        return Ok((empty, size));
    }
    let own = |buffers: &[Buffer]| {
        let validity = data.nulls().map_or(0, |n| n.buffer().len());
        (validity + buffers.iter().map(Buffer::len).sum::<usize>()) as i64
    };
    match kind {
        DataType::Struct(fields) => {
            if !matches!(data.data_type(), DataType::Struct(_)) {
                return Err(ArrowError::InvalidArgumentError(
                    "not a struct array".to_owned(),
                ));
            }
            let (mut children, mut size) = (Vec::new(), 0);
            for (field, child) in fields.iter().zip(data.child_data()) {
                // `array.field(k)`: the child under the struct's own offset and length.
                let child = child.slice(data.offset(), data.len());
                let (child, bytes) = _nested(&child, field.data_type(), lease)?;
                children.push(child);
                size += bytes;
            }
            let copied = ArrayData::builder(kind.clone())
                .len(data.len())
                .child_data(children)
                .build()?;
            Ok((copied, size))
        }
        DataType::List(item) => {
            let values = data.child_data().first().ok_or_else(|| {
                ArrowError::InvalidArgumentError("a list without values".to_owned())
            })?;
            let (child, size) = _nested(values, item.data_type(), lease)?;
            let buffers = &data.buffers()[..1];
            let copied = _from_buffers(data, kind, buffers, vec![child], lease)?;
            Ok((copied, own(buffers) + size))
        }
        _ => Ok((
            _from_buffers(data, kind, data.buffers(), Vec::new(), lease)?,
            own(data.buffers()),
        )),
    }
}

/// py: `_project/project_arrow_interop.py:132`
/// Finite storage after the original carrier has been checked: the copy, its window (whole
/// buffers under the source's offsets, the source's bitmaps; what a stored batch exports) and the
/// null buffers arrow-rs dropped from it. The RecordBatch's columns drop a bitmap without a NULL.
pub fn _copy_batch(batch: &Carrier, lease: Option<&LeaseCapture>) -> Result<Carrier, Raise> {
    let schema = batch.batch.schema();
    let (mut window, mut size) = (Vec::with_capacity(batch.window.len()), batch.validity.1);
    for (i, data) in batch.window.iter().enumerate() {
        let kind = schema.field(i).data_type();
        let (copied, bytes) = if matches!(kind, DataType::List(_)) {
            _nested(data, kind, lease).or_else(|_| fail("ARROW_BATCH"))?
        } else {
            let copied = _from_buffers(data, data.data_type(), data.buffers(), Vec::new(), lease)
                .map_err(arrow_invalid)?;
            (copied, retained(data))
        };
        size += bytes;
        window.push(copied);
    }
    let columns = (window.iter())
        .map(|w| w.clone().into_builder().build().map(make_array))
        .collect::<Result<_, _>>()
        .map_err(arrow_invalid)?;
    let batch = RecordBatch::try_new(schema, columns).map_err(arrow_invalid)?;
    let dropped = size - window.iter().map(retained).sum::<i64>();
    Ok(Carrier {
        batch,
        window,
        validity: (dropped, dropped),
    })
}

/// A PyArrow `ArrowInvalid` this module does not catch.
fn arrow_invalid(error: ArrowError) -> Raise {
    Raised::new("ArrowInvalid", &error.to_string()).into()
}

/// py: `_project/project_arrow_interop.py:159`
/// Check the source, copy it and check the copy; child rows must correspond.
pub fn _delivered(
    batch: &Carrier,
    binding: &Arc<ArrowResultBinding>,
    lease: Option<&LeaseCapture>,
    limits: &BatchLimits,
) -> Result<(Carrier, (i64, i64), (i64, i64)), Raise> {
    let (source_a, source_r, children) =
        _checked_batch_counts(batch, binding, &binding.producer, limits)?;
    let delivered = _copy_batch(batch, lease)?;
    let (usage_a, usage_r, delivered_children) =
        _checked_batch_counts(&delivered, binding, &binding.producer, limits)?;
    if delivered_children != children {
        return fail("ARROW_BATCH");
    }
    Ok((delivered, (source_a, source_r), (usage_a, usage_r)))
}

/// py: `_project/project_arrow_interop.py:177`
pub struct ManagedBatch {
    pub _captured: Captured,
    pub _batch: Option<RecordBatch>,
    /// The copy's window, which a stored batch exports (offsets, buffers and bitmaps as PyArrow's).
    pub _window: Vec<ArrayData>,
    pub _lease: Option<LeaseCapture>,
    pub _limits: BatchLimits,
    pub _closed: bool,
    pub _policy: &'static str,
    pub _needs_validation: bool,
    pub source_usage: (i64, i64),
    pub usage: (i64, i64),
}

impl ManagedBatch {
    /// py: line 178
    pub fn new(
        binding: &Arc<ArrowResultBinding>,
        batch: &Carrier,
        lease: Option<Lease<'_>>,
        limits: &BatchLimits,
    ) -> Result<Self, Raise> {
        let captured = _capture(binding)?;
        let borrowed = _lease_capture(lease, binding)?;
        let (delivered, source_usage, usage) =
            _delivered(batch, binding, borrowed.as_ref(), limits)?;
        Ok(Self::_initialize(
            captured,
            delivered,
            borrowed,
            *limits,
            source_usage,
            usage,
        ))
    }

    /// py: line 184
    pub fn _initialize(
        captured: Captured,
        batch: Carrier,
        lease: Option<LeaseCapture>,
        limits: BatchLimits,
        source_usage: (i64, i64),
        usage: (i64, i64),
    ) -> Self {
        Self {
            _captured: captured,
            _batch: Some(batch.batch),
            _window: batch.window,
            _policy: if lease.is_none() {
                "owned_copy"
            } else {
                "borrowed"
            },
            // arrow-rs buffers are immutable once built: only borrowed memory, which its owner
            // can still write, is rescanned at transfer.
            _needs_validation: lease.is_some(),
            _lease: lease,
            _limits: limits,
            _closed: false,
            source_usage,
            usage,
        }
    }

    /// py: line 204
    pub fn buffer_policy(&self) -> &'static str {
        self._policy
    }

    /// py: line 208
    pub fn schema(&self) -> Result<SchemaRef, Raise> {
        self._check()?;
        Ok(self._captured.schema.clone())
    }

    /// py: line 212
    pub fn _check(&self) -> Result<(), Raise> {
        if self._closed {
            return fail("INTEROP_CLOSED");
        }
        if self._batch.is_none() {
            return fail("INTEROP_BINDING");
        }
        _check_binding(&self._captured)?;
        _check_lease(self._lease.as_ref())
    }

    /// py: line 230: the schema the glue exports.
    pub fn __arrow_c_schema__(&self) -> Result<SchemaRef, Raise> {
        self.schema()
    }

    /// py: line 234
    pub fn transfer(&mut self) -> Result<BatchTransfer<'_>, Raise> {
        self._check()?;
        BatchTransfer::new(self)
    }

    /// py: line 238: the batch the glue exports.
    pub fn __arrow_c_array__(&mut self, requested_schema: Requested) -> Result<RecordBatch, Raise> {
        self.transfer()?.__arrow_c_array__(requested_schema)
    }

    /// py: line 241
    pub fn close(&mut self) {
        self._closed = true;
        self._batch = None;
        self._window = Vec::new();
        self._lease = None;
    }

    /// py: line 246
    pub fn __enter__(&self) -> Result<(), Raise> {
        self._check()
    }

    /// py: line 250
    pub fn __exit__(&mut self) {
        self.close();
    }
}

/// py: `_project/project_arrow_interop.py:255`
pub struct BatchTransfer<'m> {
    pub _managed: Option<&'m mut ManagedBatch>,
    pub _spent: bool,
}

impl<'m> BatchTransfer<'m> {
    /// py: line 256
    pub fn new(managed: &'m mut ManagedBatch) -> Result<Self, Raise> {
        managed._check()?;
        Ok(Self {
            _managed: Some(managed),
            _spent: false,
        })
    }

    /// py: line 264: the batch the glue exports.
    pub fn __arrow_c_array__(&mut self, requested_schema: Requested) -> Result<RecordBatch, Raise> {
        if self._spent {
            return fail("INTEROP_SPENT");
        }
        let Some(managed) = self._managed.as_deref_mut() else {
            return fail("INTEROP_SPENT");
        };
        managed._check()?;
        _request(requested_schema, &managed._captured)?;
        let batch = managed
            ._batch
            .clone()
            .expect("a checked managed batch holds its batch");
        if managed._needs_validation {
            let binding = &managed._captured;
            // A copy's dropped null buffers are not measured here: its figure passed the same
            // limits at delivery, and a copy's buffers keep their sizes.
            let carrier = Carrier::from(&batch);
            _checked_batch_usage(&carrier, binding, &binding.producer, &managed._limits)?;
        }
        self._spent = true;
        self._managed = None;
        Ok(batch)
    }

    /// py: line 288
    pub fn close(&mut self) {
        self._spent = true;
        self._managed = None;
    }
}

/// py: `_project/project_arrow_interop.py:293`
pub fn manage_batch(
    binding: &Arc<ArrowResultBinding>,
    batch: &Carrier,
    lease: Option<Lease<'_>>,
    limits: &BatchLimits,
) -> Result<ManagedBatch, Raise> {
    ManagedBatch::new(binding, batch, lease, limits)
}

/// py: `_project/project_arrow_interop.py:297`
pub fn build_managed_batch(
    binding: &Arc<ArrowResultBinding>,
    rows: &Value,
    limits: &BatchLimits,
) -> Result<ManagedBatch, Raise> {
    managed_batch(
        binding,
        _build_owned_batch_with_usage(binding, rows, limits)?,
        limits,
    )
}

/// A batch of this process ([`crate::_project::project_arrow_result::BatchBuilder`]) as its
/// receiver manages it.
///
/// # Errors
/// The binding's refusals.
pub fn managed_batch(
    binding: &Arc<ArrowResultBinding>,
    (batch, usage): (RecordBatch, (i64, i64)),
    limits: &BatchLimits,
) -> Result<ManagedBatch, Raise> {
    let captured = _capture(binding)?;
    Ok(ManagedBatch::_initialize(
        captured,
        Carrier::from(&batch),
        None,
        *limits,
        usage,
        usage,
    ))
}

/// py: `_project/project_arrow_interop.py:305`: the refusal of a provider without a callable
/// CPU hook (the glue reads the attributes).
pub fn _cpu_hook(callable: bool, has_device_hook: bool) -> Result<(), Raise> {
    match (callable, has_device_hook) {
        (true, _) => Ok(()),
        (false, true) => fail("INTEROP_DEVICE"),
        (false, false) => fail("INTEROP_PROTOCOL"),
    }
}

/// `except ResultError: raise; except Exception as exc: raise ResultError("INTEROP_PROTOCOL")`.
fn protocol<T>(result: Result<T, Raise>) -> Result<T, Raise> {
    match result {
        Err(Raise::Result(error)) => Err(Raise::Result(error)),
        Err(_) => fail("INTEROP_PROTOCOL"),
        ok => ok,
    }
}

/// py: `_project/project_arrow_interop.py:331`: `provider` is the glue's one CPU import
/// (`_ArrayProvider`: `_cpu_hook`, the spent flag, the `(schema, array)` pair check,
/// `pa.record_batch`).
pub fn import_batch(
    binding: &Arc<ArrowResultBinding>,
    provider: impl FnOnce() -> Result<RecordBatch, Raise>,
    lease: Option<Lease<'_>>,
    limits: &BatchLimits,
) -> Result<ManagedBatch, Raise> {
    let captured = _capture(binding)?;
    let borrowed = _lease_capture(lease, binding)?;
    let batch = protocol(provider())?;
    _check_binding(&captured)?;
    _check_lease(borrowed.as_ref())?;
    // shortcut: foreign sliced carriers not measured, revisit if native exposes import_batch/import_stream/manage_batch to Python callers
    let batch = Carrier::from(batch);
    let (delivered, source_usage, usage) = _delivered(&batch, binding, borrowed.as_ref(), limits)?;
    Ok(ManagedBatch::_initialize(
        captured,
        delivered,
        borrowed,
        *limits,
        source_usage,
        usage,
    ))
}

/// py: `_project/project_arrow_interop.py:366`: the bridge's batch iterator; it holds the
/// session weakly.
pub struct _StreamBatches {
    pub _session: Weak<Mutex<ManagedStream>>,
}

impl _StreamBatches {
    /// py: line 367
    pub fn new(session: &Arc<Mutex<ManagedStream>>) -> Self {
        Self {
            _session: Arc::downgrade(session),
        }
    }

    /// py: line 373 (`StopIteration` is `Ok(None)`)
    pub fn __next__(&self) -> Result<Option<RecordBatch>, Raise> {
        let Some(session) = self._session.upgrade() else {
            return fail("INTEROP_CLOSED");
        };
        let mut session = session.lock().unwrap_or_else(PoisonError::into_inner);
        session._next()
    }
}

/// `BaseExceptionGroup(message, errors)`: of Exceptions only (every Rust raise is one), Python
/// builds an `ExceptionGroup`.
pub(crate) fn group(message: &str, errors: usize) -> Raise {
    Raised::new(
        "ExceptionGroup",
        &format!("{message} ({errors} sub-exceptions)"),
    )
    .into()
}

/// py: `_project/project_arrow_interop.py:380`
///
/// A copied handle cannot reuse the original's grant or cleanup (`tests/test_results_arrow_ownership.py::
/// test_copied_handles_cannot_reuse_original_grant_or_cleanup`, a type-enforced row): neither a
/// stream nor a batch transfer is `Clone`.
///
/// ```compile_fail
/// use pietto_results::_project::project_arrow_interop::ManagedStream;
/// fn copied(stream: &ManagedStream) -> ManagedStream {
///     stream.clone()
/// }
/// ```
pub struct ManagedStream {
    pub _reader: CheckedFiniteReader,
    pub _captured: Captured,
    pub _lease: Option<LeaseCapture>,
    pub _token: Arc<()>,
    pub _state: &'static str,
    /// Whether the glue's bridge (`RecordBatchReader.from_batches`) was built; the consumer's
    /// handle releases it.
    pub _bridge: bool,
    pub _spent: bool,
    pub _closed: bool,
    pub _charge: i64,
    pub _descriptors: Vec<[i64; 6]>,
    pub _primary_error: Option<Raise>,
    pub _cleanup_errors: Vec<Raise>,
}

impl ManagedStream {
    /// py: line 381
    pub fn new(mut reader: CheckedFiniteReader, lease: Option<Lease<'_>>) -> Result<Self, Raise> {
        reader._ensure_identity()?;
        let captured = _capture(&reader.expectation().binding.clone())?;
        let borrowed = _lease_capture(lease, &captured)?;
        let token = reader._claim()?;
        Ok(Self::_initialize(reader, captured, borrowed, token))
    }

    /// py: line 389 (`reader._claim()` is the caller's: its token comes in)
    pub fn _initialize(
        reader: CheckedFiniteReader,
        captured: Captured,
        borrowed: Option<LeaseCapture>,
        token: Arc<()>,
    ) -> Self {
        Self {
            _reader: reader,
            _captured: captured,
            _lease: borrowed,
            _token: token,
            _state: "OPEN",
            _bridge: false,
            _spent: false,
            _closed: false,
            _charge: 0,
            _descriptors: Vec::new(),
            _primary_error: None,
            _cleanup_errors: Vec::new(),
        }
    }

    /// py: line 406
    pub fn state(&self) -> &'static str {
        self._state
    }

    /// py: line 410
    pub fn input_completion(&mut self) -> Result<Option<Arc<FiniteCompletion>>, Raise> {
        self._reader.completion()
    }

    /// py: line 414
    pub fn charge(&self) -> i64 {
        self._charge
    }

    /// py: line 418
    pub fn descriptors(&self) -> &[[i64; 6]] {
        &self._descriptors
    }

    /// py: line 422
    pub fn primary_error(&self) -> Option<&Raise> {
        self._primary_error.as_ref()
    }

    /// py: line 426
    pub fn cleanup_errors(&self) -> &[Raise] {
        &self._cleanup_errors
    }

    /// py: line 430
    pub fn schema(&mut self) -> Result<SchemaRef, Raise> {
        self._check()?;
        Ok(self._captured.schema.clone())
    }

    /// py: line 434
    pub fn _check(&mut self) -> Result<(), Raise> {
        if self._closed {
            return fail("INTEROP_CLOSED");
        }
        if !self
            ._reader
            ._consumer
            .as_ref()
            .is_some_and(|consumer| Arc::ptr_eq(consumer, &self._token))
        {
            return fail("INTEROP_BINDING");
        }
        self._reader._ensure_identity()?;
        _check_binding(&self._captured)?;
        _check_lease(self._lease.as_ref())
    }

    /// py: line 448: the schema the glue exports.
    pub fn __arrow_c_schema__(&mut self) -> Result<SchemaRef, Raise> {
        self.schema()
    }

    /// py: line 452: arms the stream and returns the bridge's schema; the glue's bridge pulls
    /// through `_StreamBatches`, a Rust consumer calls `_next`.
    pub fn __arrow_c_stream__(&mut self, requested_schema: Requested) -> Result<SchemaRef, Raise> {
        self._check()?;
        if self._spent {
            return fail("INTEROP_SPENT");
        }
        _request(requested_schema, &self._captured)?;
        self._spent = true;
        self._bridge = true;
        self._state = "EXPORTED";
        Ok(self._captured.schema.clone())
    }

    /// py: line 468 (`StopIteration` is `Ok(None)`)
    pub fn _next(&mut self) -> Result<Option<RecordBatch>, Raise> {
        if self._closed {
            return fail("INTEROP_CLOSED");
        }
        if self._state == "FAILED" {
            return fail("INTEROP_TRANSFER");
        }
        if let Err(error) = self._check() {
            return Err(self._fail(error, true));
        }
        let token = self._token.clone();
        let batch = match self._reader._pull(Some(&token)) {
            Ok(None) => {
                self._state = "EXHAUSTED";
                return Ok(None);
            }
            Ok(Some(batch)) => batch,
            Err(error) => return Err(self._fail(error, true)),
        };
        match self._deliver(&batch) {
            Ok(delivered) => Ok(Some(delivered.batch)),
            Err(error) => Err(self._fail(error, true)),
        }
    }

    /// The copy and accounting of one pulled batch (py lines 484-513).
    fn _deliver(&mut self, batch: &Carrier) -> Result<Carrier, Raise> {
        let source = *self
            ._reader
            ._observations
            .last()
            .expect("a pulled batch is observed");
        let (source_a, source_r, source_c) = (
            source.logical_bytes,
            source.retained_bytes,
            source.child_rows,
        );
        let limits = self._reader.expectation().limits;
        let remaining = limits
            .batch
            .bytes
            .min(limits.max_total_bytes - self._charge);
        if source_a.max(source_r) > remaining {
            return fail("LIMIT");
        }
        let delivered = _copy_batch(batch, self._lease.as_ref())?;
        let binding = &self._captured;
        let (delivery_a, delivery_r, delivery_c) = _checked_batch_counts(
            &delivered,
            binding,
            &binding.producer,
            &BatchLimits {
                fields: limits.batch.fields,
                rows: limits.batch.rows,
                bytes: remaining,
            },
        )?;
        if delivery_c != source_c {
            return fail("ARROW_BATCH");
        }
        let charge = source_a.max(source_r).max(delivery_a).max(delivery_r);
        if self._charge + charge > limits.max_total_bytes {
            return fail("LIMIT");
        }
        let owned = if self._lease.is_none() {
            source_r + delivery_r
        } else {
            0
        };
        self._descriptors.push([
            batch.batch.num_rows() as i64,
            source_a,
            source_r,
            delivery_a,
            delivery_r,
            owned,
        ]);
        self._charge += charge;
        Ok(delivered)
    }

    /// py: line 517
    pub fn _cleanup(&mut self) {
        if self._closed {
            return;
        }
        self._closed = true;
        self._bridge = false;
        if let Err(error) = self._reader.close() {
            self._cleanup_errors.push(error);
        }
        self._lease = None;
        if !self._cleanup_errors.is_empty() {
            self._state = "FAILED";
        } else if self._state != "FAILED" {
            self._state = if self._state == "EXHAUSTED" {
                "CLOSED"
            } else {
                "CLOSED_INCOMPLETE"
            };
        }
    }

    /// py: line 541: the raise of a failed session.
    pub fn _fail(&mut self, error: Raise, during_pull: bool) -> Raise {
        self._state = "FAILED";
        self._primary_error = Some(error.clone());
        if during_pull {
            // Never recursively close the bridge while its C get_next is active.
            if let Err(cleanup) = self._reader.close() {
                self._cleanup_errors.push(cleanup);
            }
        } else {
            self._cleanup();
        }
        if !self._cleanup_errors.is_empty() {
            return group(
                "interop primary and cleanup failures",
                1 + self._cleanup_errors.len(),
            );
        }
        match error {
            Raise::Result(_) => error,
            _ => Raise::Result(ResultError::new("INTEROP_TRANSFER")),
        }
    }

    /// py: line 562
    pub fn close(&mut self) -> Result<(), Raise> {
        if self._closed {
            return Ok(());
        }
        self._cleanup();
        match self._cleanup_errors.len() {
            0 => Ok(()),
            1 => fail("INTEROP_CLEANUP"),
            n => Err(group("interop cleanup failures", n)),
        }
    }

    /// py: line 576
    pub fn __enter__(&mut self) -> Result<(), Raise> {
        self._check()
    }

    /// py: line 580: leaving a `with` block, `error` is what the block raised.
    pub fn __exit__(&mut self, error: Option<Raise>) -> Result<(), Raise> {
        if let Some(error) = error {
            let primary = self._primary_error.clone().unwrap_or(error);
            return Err(self._fail(primary, false));
        }
        self.close()
    }
}

/// py: `_project/project_arrow_interop.py:596`
pub fn manage_stream(
    reader: CheckedFiniteReader,
    lease: Option<Lease<'_>>,
) -> Result<ManagedStream, Raise> {
    ManagedStream::new(reader, lease)
}

/// py: `_project/project_arrow_interop.py:600`: `provider` is the glue's stream import
/// (`_StreamProvider` and `RecordBatchReader.from_stream`).
pub fn import_stream(
    binding: &Arc<ArrowResultBinding>,
    provider: impl FnOnce() -> Result<Source, Raise>,
    expected_rows: Option<i64>,
    limits: &FiniteReaderLimits,
    lease: Option<Lease<'_>>,
) -> Result<ManagedStream, Raise> {
    let captured = _capture(binding)?;
    let borrowed = _lease_capture(lease, binding)?;
    // Reject invalid declarations before invoking a cooperative provider.
    let values = _limits_values(limits)?;
    let Some(expected_rows) = expected_rows.filter(|n| (0..=values[1]).contains(n)) else {
        return fail("READER_DECLARATION");
    };
    // shortcut: foreign sliced carriers not measured, revisit if native exposes import_batch/import_stream/manage_batch to Python callers
    let source = protocol(provider())?;
    // A refused source is dropped, which closes it.
    _check_binding(&captured)?;
    _check_lease(borrowed.as_ref())?;
    let reader = open_finite_reader(binding, source, Some(expected_rows), limits)?;
    _manage_accepted_reader(reader, captured, borrowed)
}

/// py: `_project/project_arrow_interop.py:632`
/// Take cleanup responsibility only for an already accepted S09 session.
pub fn _manage_accepted_reader(
    mut reader: CheckedFiniteReader,
    captured: Captured,
    borrowed: Option<LeaseCapture>,
) -> Result<ManagedStream, Raise> {
    let claimed = _check_binding(&captured)
        .and_then(|()| _check_lease(borrowed.as_ref()))
        .and_then(|()| reader._claim());
    match claimed {
        Ok(token) => Ok(ManagedStream::_initialize(
            reader, captured, borrowed, token,
        )),
        Err(primary) => match reader.close() {
            Ok(()) => Err(primary),
            Err(_) => Err(group("stream composition and cleanup failures", 2)),
        },
    }
}
