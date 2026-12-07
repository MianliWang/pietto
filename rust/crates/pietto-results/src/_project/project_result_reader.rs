//! Mirror of `pietto._project.project_result_reader` (`src/pietto/_project/project_result_reader.py`, 590 lines; Pietto 191f0eed).
//!
//! The session's identity tokens (weak source reference, session and terminal objects, the
//! captured roots and policy snapshots) guard Python objects a caller could swap or mutate;
//! here the expectation is one `Arc` compared by pointer and bindings are immutable, so the
//! checks that remain are the Arrow binding law, the state machine and the descriptor
//! arithmetic. The source is an arrow-rs `RecordBatchReader`, released by drop.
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

use std::sync::Arc;

use arrow_array::{RecordBatch, RecordBatchReader};
use arrow_schema::{ArrowError, SchemaRef};
use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_arrow_result::{
    _checked_batch_counts, _dimensions, _verify_schema, _width, ArrowResultBinding, BatchLimits,
    Carrier, verify_arrow_binding,
};
use crate::_project::project_result_binding::MAX_CHILD_ROWS;
use crate::_project::project_result_contract::{Raise, ResultError, fail};

/// py: `_project/project_result_reader.py:21`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FiniteReaderLimits {
    pub batch: crate::_project::project_arrow_result::BatchLimits,
    pub max_batches: i64,
    pub max_total_rows: i64,
    pub max_total_bytes: i64,
}
impl Default for FiniteReaderLimits {
    fn default() -> Self {
        Self {
            batch: crate::_project::project_arrow_result::BatchLimits::default(),
            max_batches: 1024,
            max_total_rows: 1_048_576,
            max_total_bytes: 64 * 1024 * 1024,
        }
    }
}

/// The caps of `_limits_values`, in its order.
const LIMIT_CAPS: [i64; 6] = [1024, 1_048_576, 64 * 1024 * 1024, 64, 4096, 8 * 1024 * 1024];

/// py: `_project/project_result_reader.py:62`
/// `(max_batches, max_total_rows, max_total_bytes, batch.fields, batch.rows, batch.bytes)`,
/// each within `0..=cap`.
pub fn _limits_values(limits: &FiniteReaderLimits) -> Result<[i64; 6], Raise> {
    let values = [
        limits.max_batches,
        limits.max_total_rows,
        limits.max_total_bytes,
        limits.batch.fields,
        limits.batch.rows,
        limits.batch.bytes,
    ];
    if values
        .iter()
        .zip(LIMIT_CAPS)
        .any(|(value, cap)| !(0..=cap).contains(value))
    {
        return fail("LIMIT");
    }
    Ok(values)
}

/// py: `_project/project_result_reader.py:29`
pub struct FiniteResultExpectation {
    pub binding: Arc<ArrowResultBinding>,
    pub expected_rows: i64,
    pub limits: FiniteReaderLimits,
}

/// py: `_project/project_result_reader.py:38`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BatchDescriptor {
    pub ordinal: i64,
    pub row_start: i64,
    pub rows: i64,
    pub logical_bytes: i64,
    pub retained_bytes: i64,
    /// Referenced nested child rows; parents stay the only row unit (D71.07).
    pub child_rows: i64,
}

/// py: `_project/project_result_reader.py:49` (`_source_ref`, `_session` and `_terminal` are
/// identity tokens: here the completion's `expectation` is the session, compared by `Arc`)
pub struct FiniteCompletion {
    pub expectation: Arc<FiniteResultExpectation>,
    pub binding: Arc<ArrowResultBinding>,
    pub descriptors: Vec<BatchDescriptor>,
    pub rows: i64,
    pub batches: i64,
    pub charge: i64,
    pub pulls: i64,
}

/// py: `_project/project_result_reader.py:146`
/// `_roots`, `_bound_roots` and `_policy_snapshot` capture Python objects a caller could mutate
/// in place; Rust bindings are immutable behind `Arc`, so only the Arrow binding law remains.
pub fn _verify_binding_snapshot(binding: &ArrowResultBinding) -> Result<(), Raise> {
    verify_arrow_binding(binding, &binding.producer)
}

/// A finite batch source: a fresh, exclusive reader of carriers (`RecordBatchReader` whose
/// batches keep their windows: R-W9-48 2b).
pub type Source = Box<dyn CarrierReader + Send>;

/// `RecordBatchReader` over `Carrier`s.
pub trait CarrierReader: Iterator<Item = Result<Carrier, ArrowError>> {
    fn schema(&self) -> SchemaRef;
}

/// `RecordBatchReader.from_batches(schema, batches)` over carriers.
pub struct Carriers<I> {
    pub schema: SchemaRef,
    pub batches: I,
}

impl<I: Iterator<Item = Result<Carrier, ArrowError>>> Iterator for Carriers<I> {
    type Item = Result<Carrier, ArrowError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.batches.next()
    }
}

impl<I: Iterator<Item = Result<Carrier, ArrowError>>> CarrierReader for Carriers<I> {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }
}

/// A source over a `RecordBatchReader`: each batch is its own window.
pub fn source(reader: impl RecordBatchReader + Send + 'static) -> Source {
    Box::new(Carriers {
        schema: reader.schema(),
        batches: reader.map(|batch| batch.map(Carrier::from)),
    })
}

/// py: `_project/project_result_reader.py:170` (`StopIteration` is `None`)
pub fn _read_source(source: &mut Source) -> Option<Result<Carrier, ArrowError>> {
    source.next()
}

/// py: `_project/project_result_reader.py:174` (an arrow-rs reader is released by drop, which
/// cannot fail: `READER_CLEANUP` has no cause here)
pub fn _close_source(source: Source) {
    drop(source);
}

/// py: `_project/project_result_reader.py:178`
pub fn _make_completion(reader: &CheckedFiniteReader) -> FiniteCompletion {
    let expected = &reader._expectation;
    FiniteCompletion {
        expectation: expected.clone(),
        binding: expected.binding.clone(),
        descriptors: reader._observations.clone(),
        rows: reader._rows,
        batches: reader._observations.len() as i64,
        charge: reader._charge,
        pulls: reader._pulls,
    }
}

/// py: `_project/project_result_reader.py:193`
/// One pull session; use completion only relative to its original expectation.
pub struct CheckedFiniteReader {
    pub _expectation: Arc<FiniteResultExpectation>,
    pub _source: Option<Source>,
    pub _consumer: Option<Arc<()>>,
    pub _state: &'static str,
    pub _observations: Vec<BatchDescriptor>,
    pub _rows: i64,
    pub _charge: i64,
    pub _pulls: i64,
    pub _children: i64,
    pub _normal_end: bool,
    pub _close_attempted: bool,
    pub _close_succeeded: bool,
    pub _primary_error: Option<Raise>,
    pub _completion: Option<Arc<FiniteCompletion>>,
}

impl CheckedFiniteReader {
    /// py: line 196
    pub fn new(
        binding: &Arc<ArrowResultBinding>,
        source: Source,
        expected_rows: Option<i64>,
        limits: &FiniteReaderLimits,
    ) -> Result<Self, Raise> {
        let values = _limits_values(limits)?;
        let Some(expected_rows) = expected_rows.filter(|n| (0..=values[1]).contains(n)) else {
            return fail("READER_DECLARATION");
        };
        verify_arrow_binding(binding, &binding.producer)?;
        let schema = source.schema();
        _dimensions(schema.fields().len() as i64, 0, &limits.batch)?;
        _verify_schema(&schema, binding)?;
        // Child fields count too; a binding no batch could fit is never accepted.
        _dimensions(_width(&binding.producer.fields)?, 0, &limits.batch)?;
        // Acceptance: all checks above leave an unsuccessful source with its caller.
        Ok(Self {
            _expectation: Arc::new(FiniteResultExpectation {
                binding: binding.clone(),
                expected_rows,
                limits: *limits,
            }),
            _source: Some(source),
            _consumer: None,
            _state: "OPEN",
            _observations: Vec::new(),
            _rows: 0,
            _charge: 0,
            _pulls: 0,
            _children: 0,
            _normal_end: false,
            _close_attempted: false,
            _close_succeeded: false,
            _primary_error: None,
            _completion: None,
        })
    }

    /// py: line 232
    pub fn expectation(&self) -> &Arc<FiniteResultExpectation> {
        &self._expectation
    }

    /// py: line 236
    pub fn state(&self) -> &'static str {
        self._state
    }

    /// py: line 240
    pub fn schema(&mut self) -> Result<SchemaRef, Raise> {
        self._ensure_identity()?;
        Ok(self._expectation.binding.schema.clone())
    }

    /// py: line 245
    pub fn rows(&self) -> i64 {
        self._rows
    }

    /// py: line 249
    pub fn batch_count(&self) -> i64 {
        self._observations.len() as i64
    }

    /// py: line 253
    pub fn charge(&self) -> i64 {
        self._charge
    }

    /// py: line 257
    pub fn pulls(&self) -> i64 {
        self._pulls
    }

    /// py: line 261
    pub fn primary_error(&self) -> Option<&Raise> {
        self._primary_error.as_ref()
    }

    /// py: line 265 (always None: closing an arrow-rs reader cannot fail)
    pub fn cleanup_error(&self) -> Option<&Raise> {
        None
    }

    /// py: line 269
    pub fn completion(&mut self) -> Result<Option<Arc<FiniteCompletion>>, Raise> {
        if self._state == "OPEN" {
            self._ensure_identity()?;
            return Ok(None);
        }
        if self._state != "COMPLETE" {
            return Ok(None);
        }
        let expectation = self._expectation.clone();
        let completion = self._completion.clone();
        if let Err(error) = verify_finite_completion(self, &expectation, completion.as_ref()) {
            return Err(self._fail(error, "READER_VALIDATION"));
        }
        Ok(completion)
    }

    /// py: line 281
    pub fn _check_original(&self) -> Result<(), Raise> {
        _verify_binding_snapshot(&self._expectation.binding)
    }

    /// py: line 315
    pub fn _ensure_identity(&mut self) -> Result<(), Raise> {
        self._check_original()
            .map_err(|error| self._fail(error, "READER_VALIDATION"))
    }

    /// py: line 321
    pub fn _close_once(&mut self) {
        if self._close_attempted {
            return;
        }
        self._close_attempted = true;
        if let Some(source) = self._source.take() {
            _close_source(source);
        }
        self._close_succeeded = true;
    }

    /// py: line 337: the raise of a failed session.
    pub fn _fail(&mut self, error: Raise, category: &str) -> Raise {
        self._state = "FAILED";
        self._primary_error = Some(error.clone());
        self._close_once();
        match error {
            Raise::Result(error) if category == "READER_VALIDATION" => Raise::Result(error),
            _ => Raise::Result(ResultError::new(category)),
        }
    }

    /// py: line 359 (`StopIteration` is `Ok(None)`)
    pub fn _finish(&mut self) -> Result<Option<Carrier>, Raise> {
        if let Err(error) = self._finish_checked() {
            return Err(self._fail(error, "READER_VALIDATION"));
        }
        Ok(None)
    }

    fn _finish_checked(&mut self) -> Result<(), Raise> {
        self._check_original()?;
        if self._rows != self._expectation.expected_rows {
            return fail("READER_EXTENT");
        }
        self._normal_end = true;
        self._close_once();
        let completion = Arc::new(_make_completion(self));
        self._completion = Some(completion.clone());
        self._state = "COMPLETE";
        let expectation = self._expectation.clone();
        verify_finite_completion(self, &expectation, Some(&completion))
    }

    /// py: line 379
    pub fn _claim(&mut self) -> Result<Arc<()>, Raise> {
        self._ensure_identity()?;
        if self._state != "OPEN" || self._pulls != 0 || self._consumer.is_some() {
            return fail("READER_CLAIMED");
        }
        let consumer = Arc::new(());
        self._consumer = Some(consumer.clone());
        Ok(consumer)
    }

    /// py: line 386
    pub fn read_next_batch(&mut self) -> Result<Option<RecordBatch>, Raise> {
        Ok(self._pull(None)?.map(|carrier| carrier.batch))
    }

    /// py: line 389
    pub fn _pull(&mut self, consumer: Option<&Arc<()>>) -> Result<Option<Carrier>, Raise> {
        if let Some(owner) = &self._consumer
            && !consumer.is_some_and(|c| Arc::ptr_eq(c, owner))
        {
            return fail("READER_CLAIMED");
        }
        if self._state == "COMPLETE" {
            self.completion()?;
            return Ok(None);
        }
        if self._state != "OPEN" {
            return fail(if self._state == "FAILED" {
                "READER_FAILED"
            } else {
                "READER_CLOSED"
            });
        }
        self._ensure_identity()?;
        self._pulls += 1;
        let source = self
            ._source
            .as_mut()
            .expect("an open session holds its source");
        let batch = match _read_source(source) {
            None => return self._finish(),
            Some(Err(error)) => {
                let error = Raised::new("ArrowException", &error.to_string()).into();
                return Err(self._fail(error, "READER_SOURCE"));
            }
            Some(Ok(batch)) => batch,
        };
        match self._admit(&batch) {
            Ok(()) => Ok(Some(batch)),
            Err(error) => Err(self._fail(error, "READER_VALIDATION")),
        }
    }

    /// The checks of one pulled batch (py lines 409-445), before it is handed on.
    fn _admit(&mut self, carrier: &Carrier) -> Result<(), Raise> {
        let batch = &carrier.batch;
        self._check_original()?;
        let expectation = self._expectation.clone();
        let limits = &expectation.limits;
        if self._observations.len() as i64 >= limits.max_batches {
            return fail("LIMIT");
        }
        let rows = batch.num_rows() as i64;
        _dimensions(batch.num_columns() as i64, rows, &limits.batch)?;
        _verify_schema(&batch.schema(), &expectation.binding)?;
        if self._rows + rows > expectation.expected_rows {
            return fail("READER_EXTENT");
        }
        let remaining = limits
            .batch
            .bytes
            .min(limits.max_total_bytes - self._charge);
        let (allowance, retained, children) = _checked_batch_counts(
            carrier,
            &expectation.binding,
            &expectation.binding.producer,
            &BatchLimits {
                fields: limits.batch.fields,
                rows: limits.batch.rows,
                bytes: remaining,
            },
        )?;
        if self._children + children > MAX_CHILD_ROWS {
            return fail("LIMIT");
        }
        self._observations.push(BatchDescriptor {
            ordinal: self._observations.len() as i64,
            row_start: self._rows,
            rows,
            logical_bytes: allowance,
            retained_bytes: retained,
            child_rows: children,
        });
        self._rows += rows;
        self._children += children;
        self._charge += allowance.max(retained);
        Ok(())
    }

    /// py: line 451
    pub fn close(&mut self) -> Result<(), Raise> {
        if self._state != "OPEN" {
            return Ok(());
        }
        self._ensure_identity()?;
        self._state = "CLOSED_INCOMPLETE";
        self._close_once();
        Ok(())
    }

    /// py: line 470: leaving a `with` block, `error` is what the block raised.
    pub fn __exit__(&mut self, error: Option<&Raise>) -> Result<(), Raise> {
        match error {
            Some(error) if self._state == "OPEN" => {
                self._state = "FAILED";
                self._primary_error = Some(error.clone());
                self._close_once();
                Ok(())
            }
            _ => self.close(),
        }
    }
}

/// py: `_project/project_result_reader.py:486`
pub fn open_finite_reader(
    binding: &Arc<ArrowResultBinding>,
    source: Source,
    expected_rows: Option<i64>,
    limits: &FiniteReaderLimits,
) -> Result<CheckedFiniteReader, Raise> {
    CheckedFiniteReader::new(binding, source, expected_rows, limits)
}

/// py: `_project/project_result_reader.py:494`
/// Check captured session observations independently; never pull or rebuild.
pub fn verify_finite_completion(
    reader: &CheckedFiniteReader,
    expectation: &Arc<FiniteResultExpectation>,
    completion: Option<&Arc<FiniteCompletion>>,
) -> Result<(), Raise> {
    reader._check_original()?;
    let identity = || fail("READER_IDENTITY");
    let Some(completion) = completion else {
        return identity();
    };
    if !Arc::ptr_eq(expectation, &reader._expectation)
        || !reader
            ._completion
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, completion))
        || reader._state != "COMPLETE"
        || !reader._normal_end
        || !reader._close_attempted
        || !reader._close_succeeded
        || reader._source.is_some()
        || reader._primary_error.is_some()
        || !Arc::ptr_eq(&completion.expectation, expectation)
        || !Arc::ptr_eq(&completion.binding, &expectation.binding)
        || completion.descriptors.len() != reader._observations.len()
    {
        return identity();
    }
    let limits = &expectation.limits;
    let (mut rows, mut charge, mut children) = (0, 0, 0);
    for (ordinal, (entry, original)) in completion
        .descriptors
        .iter()
        .zip(&reader._observations)
        .enumerate()
    {
        let actual = [
            entry.ordinal,
            entry.row_start,
            entry.rows,
            entry.logical_bytes,
            entry.retained_bytes,
            entry.child_rows,
        ];
        if actual.iter().any(|n| *n < 0)
            || entry != original
            || entry.ordinal != ordinal as i64
            || entry.row_start != rows
            || entry.rows > limits.batch.rows
            || entry.logical_bytes.max(entry.retained_bytes) > limits.batch.bytes
            || entry.child_rows > MAX_CHILD_ROWS
        {
            return identity();
        }
        rows += entry.rows;
        charge += entry.logical_bytes.max(entry.retained_bytes);
        children += entry.child_rows;
    }
    let batches = completion.descriptors.len() as i64;
    if rows != completion.rows
        || rows != reader._rows
        || rows != expectation.expected_rows
        || batches != completion.batches
        || batches > limits.max_batches
        || charge != completion.charge
        || charge != reader._charge
        || charge > limits.max_total_bytes
        || completion.pulls != reader._pulls
        || completion.pulls != batches + 1
        || children != reader._children
        || children > MAX_CHILD_ROWS
    {
        return identity();
    }
    Ok(())
}
