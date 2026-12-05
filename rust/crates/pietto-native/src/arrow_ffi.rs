//! The Arrow PyCapsule interface (blueprint 2.4's one exception to `forbid(unsafe_code)`): the
//! caller's arrays in, the result's schema and batches out. Export is safe Rust (arrow-rs builds
//! the C structs, the capsule owns them and releases what the consumer did not move out); only
//! reading a capsule the caller's library filled needs `unsafe`, each block with its SAFETY note.
use arrow_array::ffi::{FFI_ArrowArray, FFI_ArrowSchema, from_ffi, to_ffi};
use arrow_array::{Array, RecordBatch, StructArray, cast::AsArray};
use arrow_schema::{DataType, Field, Schema};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyCapsule;

const SCHEMA: &std::ffi::CStr = c"arrow_schema";
const ARRAY: &std::ffi::CStr = c"arrow_array";

fn arrow_error(error: &arrow_schema::ArrowError) -> PyErr {
    PyValueError::new_err(error.to_string())
}

/// A schema capsule (`__arrow_c_schema__`) of `schema`, its metadata kept.
pub(crate) fn schema_capsule<'py>(
    py: Python<'py>,
    schema: &Schema,
) -> PyResult<Bound<'py, PyCapsule>> {
    let ffi = FFI_ArrowSchema::try_from(schema).map_err(|e| arrow_error(&e))?;
    PyCapsule::new_with_value(py, ffi, SCHEMA)
}

/// The `(schema, array)` capsules (`__arrow_c_array__`) of `batch` as one struct array, the
/// schema with the batch's metadata as PyArrow exports a RecordBatch.
pub(crate) fn array_capsules<'py>(
    py: Python<'py>,
    batch: &RecordBatch,
) -> PyResult<(Bound<'py, PyCapsule>, Bound<'py, PyCapsule>)> {
    let data = StructArray::from(batch.clone()).into_data();
    let (array, _) = to_ffi(&data).map_err(|e| arrow_error(&e))?;
    Ok((
        schema_capsule(py, &batch.schema())?,
        PyCapsule::new_with_value(py, array, ARRAY)?,
    ))
}

/// The capsule `obj.__arrow_c_schema__()` returns, read as a Field: its type, or None for an
/// extension type or one arrow-rs cannot import.
pub(crate) fn field_type(obj: &Bound<'_, PyAny>) -> Option<DataType> {
    let capsule = obj.call_method0("__arrow_c_schema__").ok()?;
    let capsule = capsule.cast::<PyCapsule>().ok()?;
    let pointer = capsule.pointer_checked(Some(SCHEMA)).ok()?;
    #[allow(unsafe_code)]
    // SAFETY: by the Arrow PyCapsule interface a capsule named "arrow_schema" holds a valid
    // ArrowSchema; it is only borrowed while `capsule` is alive and no Python code runs.
    let ffi = unsafe { pointer.cast::<FFI_ArrowSchema>().as_ref() };
    let field = Field::try_from(ffi).ok()?;
    (!field.metadata().contains_key("ARROW:extension:name")).then(|| field.data_type().clone())
}

/// One chunk through `chunk.__arrow_c_array__()`, imported as it is (no validation beyond the
/// import's own).
pub(crate) fn import_array(chunk: &Bound<'_, PyAny>) -> PyResult<arrow_array::ArrayRef> {
    import_array_pair(&chunk.call_method0("__arrow_c_array__")?)
}

/// The array of a `(schema, array)` capsule pair, imported as it is.
fn import_array_pair(pair: &Bound<'_, PyAny>) -> PyResult<arrow_array::ArrayRef> {
    let schema = pair.get_item(0)?;
    let array = pair.get_item(1)?;
    let schema = schema.cast::<PyCapsule>()?;
    let array = array.cast::<PyCapsule>()?;
    let schema = schema
        .pointer_checked(Some(SCHEMA))?
        .cast::<FFI_ArrowSchema>();
    let array = array.pointer_checked(Some(ARRAY))?.cast::<FFI_ArrowArray>();
    #[allow(unsafe_code)]
    // SAFETY: a capsule named "arrow_array" holds a valid ArrowArray; `from_raw` moves it out and
    // leaves a released one behind, so the capsule's destructor does not release it twice.
    let array = unsafe { FFI_ArrowArray::from_raw(array.as_ptr()) };
    #[allow(unsafe_code)]
    // SAFETY: the schema capsule of the same `__arrow_c_array__` call describes that array; it is
    // borrowed while the capsule is alive, and `from_ffi` reads the array by that description.
    let data = unsafe { from_ffi(array, schema.as_ref()) }.map_err(|e| arrow_error(&e))?;
    Ok(arrow_array::make_array(data))
}

/// A record batch through `obj.__arrow_c_array__()` (a struct array), its schema's metadata kept.
pub(crate) fn import_batch(obj: &Bound<'_, PyAny>) -> PyResult<RecordBatch> {
    let pair = obj.call_method0("__arrow_c_array__")?;
    let schema_capsule = pair.get_item(0)?;
    let schema_capsule = schema_capsule.cast::<PyCapsule>()?;
    let pointer = schema_capsule.pointer_checked(Some(SCHEMA))?;
    #[allow(unsafe_code)]
    // SAFETY: as in `field_type`: a valid ArrowSchema, borrowed while its capsule is alive.
    let ffi = unsafe { pointer.cast::<FFI_ArrowSchema>().as_ref() };
    let schema = Schema::try_from(ffi).map_err(|e| arrow_error(&e))?;
    let array = import_array_pair(&pair)?;
    let columns = array.as_struct_opt().map(|s| s.columns().to_vec());
    let columns = columns.ok_or_else(|| PyValueError::new_err("not a struct array"))?;
    RecordBatch::try_new(std::sync::Arc::new(schema), columns).map_err(|e| arrow_error(&e))
}
