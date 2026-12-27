//! Mirror of `pietto._project.project_execution_nested` (`src/pietto/_project/project_execution_nested.py`, 708 lines; Pietto 191f0eed).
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

use std::collections::BTreeSet;

use pietto_drivers::Value as Native;
use pietto_drivers::postgres::conn::{Connection, Cursor, Row};
use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit};
use pietto_emit::_project::project_sql_emission_unread::relations;
use pietto_project_base::_project::project_compiled_schema::{Address, Records, Value};
use pietto_results::_project::project_arrow_interop::{ManagedBatch, managed_batch};
use pietto_results::_project::project_arrow_result::{BatchBuilder, Cell, Elements};
use pietto_results::_project::project_result_binding::{
    Bound, CHILD_KINDS, MAX_CHILD_ROWS, ProducerResultBinding,
};
use pietto_results::_project::project_result_contract::{
    PiettoResultContract, Raise, ResultError, ResultField, Shape, fail,
};
use pietto_results::_project::project_result_output::{Column, OutputUnit};

use crate::_project::project_execution::{ExecutionError, ExecutionRequest, MAX_BATCH_BYTES};
use crate::_project::project_execution_postgres::{OwnerError, int, result_value};
use crate::_project::project_execution_reader::ExecutionPayloads;
use crate::py::ArtifactFields;

/// py: `_project/project_execution_nested.py:15`
pub const _COLLECT_OPERATOR: &[&str] = &["collect", "collect"];

/// py: `_project/project_execution_nested.py:16`
pub const _UNNEST: &str = "unnest";

/// py: `_project/project_execution_nested.py:77`
/// The collection operations of one compiled root's complete records.
#[must_use]
pub fn collection_operations(records: &Records) -> BTreeSet<String> {
    let collect = Value::Tuple(
        _COLLECT_OPERATOR
            .iter()
            .map(|s| Value::Str((*s).to_owned()))
            .collect(),
    );
    let mut found = BTreeSet::new();
    if records.of(_UNNEST).next().is_some() {
        found.insert("unnest".to_owned());
    }
    // An "operation" record always has the field; a record under a foreign address
    // (Python's ValueError) never passes the schema's own verification.
    if (records.of("operation"))
        .any(|record| (record.get("operator")).is_ok_and(|operator| *operator == collect))
    {
        found.insert("collect".to_owned());
    }
    found
}

/// py: `_project/project_execution_nested.py:90`
/// Discover collection operations without assuming a compiled root exists: the plan's Collect and
/// Unnest records, else (on the compiled path) the root's records.
pub fn request_collection_operations(request: &ExecutionRequest) -> BTreeSet<String> {
    let (collects, unnests, records) = match request.artifact.fields() {
        ArtifactFields::Project(a) => {
            // Python's `getattr(prepared, "plan", None)` would raise this ValueError; an emitted
            // artifact's request always has a concrete plan.
            let plan = a
                .request
                .plan()
                .expect("a prepared emission has a concrete plan");
            (!plan.collects.is_empty(), !plan.unnests.is_empty(), None)
        }
        ArtifactFields::Compiled(a) => {
            let plan = a.request.plan();
            (
                !plan.collects.is_empty(),
                !plan.unnests.is_empty(),
                Some(&a.request.verification.completed.root.records),
            )
        }
    };
    let mut found = BTreeSet::new();
    if collects {
        found.insert("collect".to_owned());
    }
    if unnests {
        found.insert("unnest".to_owned());
    }
    if !found.is_empty() {
        return found;
    }
    records.map_or_else(BTreeSet::new, collection_operations)
}

/// py: `_project/project_execution_nested.py:109`
/// A collection runs only on an unguarded, unrefined postgres_rows request; checked before the
/// route's premise, driver or connection.
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT` (a compiled root without its policy record),
/// `COLLECTION_ROUTE`.
pub fn admit_collection_route(request: &ExecutionRequest) -> Result<(), ExecutionError> {
    if request_collection_operations(request).is_empty() {
        return Ok(());
    }
    let (guarded, refinement) = match request.artifact.fields() {
        ArtifactFields::Compiled(a) => {
            let records = &a.request.verification.completed.root.records;
            let address = Address {
                kind: "policy".to_owned(),
                position: 0,
            };
            let Some(policy) = records.get(&address) else {
                return Err(ExecutionError::new("COLLECTION_RESOURCE_LIMIT"));
            };
            // A "policy" record always has both fields (the schema's FIELDS).
            let field = |name| policy.get(name).expect("a policy record field");
            let guarded = match field("guarded") {
                Value::None | Value::Bool(false) | Value::Int(0) => false,
                Value::Str(s) => !s.is_empty(),
                Value::Tuple(t) => !t.is_empty(),
                _ => true,
            };
            (guarded, !matches!(field("refinement"), Value::None))
        }
        ArtifactFields::Project(_) => (false, false),
    };
    if request.route != "postgres_rows" || guarded || refinement {
        return Err(ExecutionError::new("COLLECTION_ROUTE"));
    }
    Ok(())
}

/// py: `_project/project_execution_nested.py:140`
/// Every child of a nested field is in S12's admitted leaf domain.
///
/// # Errors
/// `COLLECTION_LEAF`.
pub fn admit_nested_shape(contract: &PiettoResultContract) -> Result<(), ExecutionError> {
    let leaf = |child: &ResultField| match &child.shape {
        Shape::Scalar(shape) => CHILD_KINDS.contains(&shape.canonical.name.as_str()),
        Shape::Nested(_) => false,
    };
    for field in &contract.shape.fields {
        if let Shape::Nested(shape) = &field.shape
            && !shape.fields.iter().all(|child| leaf(child))
        {
            return Err(ExecutionError::new("COLLECTION_LEAF"));
        }
    }
    Ok(())
}

/// Whether a column of the result of `request` is a collection.
#[must_use]
pub fn returns_collection(request: &ExecutionRequest) -> bool {
    (request.output.iter().flat_map(|output| &output.columns))
        .any(|column| matches!(column, Column::Nested(_)))
}

/// Whether the statement of `request` makes a collection. One that nothing reads is not in it.
#[must_use]
pub fn reads_collection(request: &ExecutionRequest) -> bool {
    let units: Vec<Unit> = (request.output.iter().flat_map(|output| &output.units))
        .filter_map(|unit| match unit {
            OutputUnit::Unit(unit) => Some(unit.clone()),
            OutputUnit::Select(_) => None,
        })
        .collect();
    request_collection_operations(request).contains("collect")
        && (relations(&units).0.iter()).any(|unit| match unit {
            Unit::Row(row) => (row.columns.iter()).any(|c| matches!(c, RowColumn::Collect(_))),
            _ => false,
        })
}

/// The next batch of a result with collections, whose rows are read one by one as the server sends
/// them; `None` at their end. The batch ends before a row that would take it past `batch_bytes`,
/// by the bytes of the rows or by those of the batch.
///
/// # Errors
/// `COLLECTION_RESOURCE_LIMIT` for a row of more than `batch_bytes`, which is not read, and for
/// more than [`MAX_CHILD_ROWS`] elements in the attempt; `EXECUTION_RESOURCE_LIMIT` for a row past
/// `max_rows` or a batch past `max_bytes`; the values' refusals; the server's and the
/// connection's errors.
pub fn read_batch(
    payloads: &mut ExecutionPayloads,
    cursor: &Cursor,
    connection: &mut Connection,
) -> Result<Option<ManagedBatch>, OwnerError> {
    let (binding, producer) = (payloads.binding.clone(), payloads.producer.clone());
    let limits = payloads.batch_limits();
    let max_rows = payloads.request.limits.max_rows;
    let mut batch = BatchBuilder::new(&binding, &limits)?;
    let (mut arrived, mut children) = (0, 0);
    while batch.rows() < limits.rows {
        // What a bound refuses is refused as the first row of a batch: the rows before it arrive.
        let first = batch.rows() == 0;
        let row = match payloads.next.take() {
            Some(row) => row,
            None => {
                let Some(size) = connection.row_size()? else {
                    break;
                };
                let size = i64::try_from(size).unwrap_or(i64::MAX);
                if size > limits.bytes - arrived || payloads.rows + batch.rows() >= max_rows {
                    if !first {
                        break;
                    }
                    return Err(if size > limits.bytes {
                        row_limit(size, limits.bytes)
                    } else {
                        ExecutionError::new("EXECUTION_RESOURCE_LIMIT").into()
                    });
                }
                connection.row()?
            }
        };
        let (counts, texts) = measured(&producer, cursor, &row)?;
        let elements: Vec<i64> = counts.iter().map(|count| count.unwrap_or(0)).collect();
        let more = (elements.iter()).fold(0, |sum: i64, count| sum.saturating_add(*count));
        let counted = more <= MAX_CHILD_ROWS - payloads.children - children;
        let bytes = if counted {
            batch.bytes_with(&elements, texts)?
        } else {
            i64::MAX
        };
        if !first && bytes > limits.bytes {
            payloads.next = Some(row);
            break;
        }
        if !counted {
            return Err(limit(format!(
                "the lists of the result hold more than {} elements: read fewer rows, or read the \
                 elements as rows of a query of their own",
                grouped(MAX_CHILD_ROWS)
            )));
        }
        children += more;
        arrived += i64::try_from(row.size()).unwrap_or(i64::MAX);
        (batch.push(cells(&producer, cursor, &row, &counts))).map_err(|error| match error {
            Raise::Result(error) if error.category == "LIMIT" => row_limit(bytes, limits.bytes),
            error => error.into(),
        })?;
    }
    let rows = batch.rows();
    if rows == 0 {
        return Ok(None);
    }
    let managed = managed_batch(&binding, batch.finish()?, &limits)?;
    Ok(Some(payloads.deliver(managed, rows, children)?))
}

/// A bound of a collection, and behind its label the sentence that the caller reads.
fn limit(sentence: String) -> OwnerError {
    ExecutionError(format!("COLLECTION_RESOURCE_LIMIT: {sentence}")).into()
}

fn row_limit(size: i64, batch_bytes: i64) -> OwnerError {
    let (held, bound) = (grouped(size), grouped(batch_bytes));
    limit(if size > MAX_BATCH_BYTES {
        format!(
            "a row of the result holds {held} bytes, more than batch_bytes ({bound}) and than the \
             8 MiB that it can be raised to: collect fewer rows, or read the elements as rows of \
             a query of their own"
        )
    } else {
        format!(
            "a row of the result holds {held} bytes, more than batch_bytes ({bound}): raise \
             batch_bytes in ExecutionLimits, up to 8 MiB, or collect fewer rows"
        )
    })
}

/// A number with a comma between its thousands.
fn grouped(number: i64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// What stands for a value that does not have its column's form: the driver's own text can quote
/// the value.
fn carrier(bound: &Bound) -> Raise {
    Raise::from(ResultError::new("EXECUTION_CARRIER")).of_column(&bound.field().label)
}

/// Strict `pg_column_arrays_v1` cells: the elements that each collection of `row` counts, `None`
/// for a missing one, and the most bytes that the texts of the row take.
fn measured(
    producer: &ProducerResultBinding,
    cursor: &Cursor,
    row: &Row,
) -> Result<(Vec<Option<i64>>, i64), Raise> {
    let (mut counts, mut texts, mut at) = (Vec::new(), 0, 0);
    let length = |at: usize| row.cell(at).map_or(0, <[u8]>::len) as i64;
    for bound in &producer.fields {
        let first = at;
        at += 1;
        let Bound::Nested(nested) = bound else {
            if matches!(kind(bound.field()), "Text" | "Bytes" | "Json") {
                texts += length(first);
            }
            continue;
        };
        let count = match cursor.value(row, first).map_err(|_| carrier(bound))? {
            Native::None if nested.nullable => None,
            Native::None => {
                return fail("NULL").map_err(|e: Raise| e.of_column(&nested.field.label));
            }
            Native::Int(count) => {
                Some((int(&count).filter(|count| *count >= 0)).ok_or_else(|| carrier(bound))?)
            }
            _ => return Err(carrier(bound)),
        };
        for child in &nested.children {
            // A missing collection and an empty one have no array at all, never `{}`.
            if row.cell(at).is_some() != count.is_some_and(|count| count > 0) {
                return Err(carrier(bound));
            }
            if kind(&child.field) == "Text" {
                texts += length(at);
            }
            at += 1;
        }
        counts.push(count);
    }
    if row.width() != at {
        return fail("EXECUTION_METADATA");
    }
    Ok((counts, texts))
}

fn kind(field: &ResultField) -> &str {
    match &field.shape {
        Shape::Scalar(shape) => &shape.canonical.name,
        Shape::Nested(_) => "",
    }
}

/// The cells of `row`, whose collections hold what [`measured`] counted.
fn cells<'r>(
    producer: &'r ProducerResultBinding,
    cursor: &'r Cursor,
    row: &'r Row,
    counts: &'r [Option<i64>],
) -> impl Iterator<Item = Result<Cell<'r>, Raise>> {
    let (mut at, mut counts) = (0, counts.iter());
    producer.fields.iter().map(move |bound| {
        let first = at;
        at += 1;
        let Bound::Nested(nested) = bound else {
            let value = cursor.value(row, first).map_err(|_| carrier(bound))?;
            return Ok(Cell::Value(result_value(value)));
        };
        at += nested.children.len();
        let Some(count) = counts.next().copied().flatten() else {
            return Ok(Cell::Collection(None));
        };
        let elements = |child: usize| -> Result<Elements<'r>, Raise> {
            let elements = cursor.elements(row, child).map_err(|_| carrier(bound))?;
            Ok(Box::new(elements.into_iter().flatten().map(|element| {
                element.map(result_value).map_err(|_| carrier(bound))
            })))
        };
        let children = (first + 1..at).map(elements).collect::<Result<_, _>>()?;
        Ok(Cell::Collection(Some((count, children))))
    })
}
