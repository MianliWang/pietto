//! The Arrow PyCapsule interface (blueprint 2.4's one exception to `forbid(unsafe_code)`): the
//! caller's arrays in, the result's schema and batches out. Export is safe Rust (arrow-rs builds
//! the C structs, the capsule owns them and releases what the consumer did not move out); only
//! reading a capsule the caller's library filled needs `unsafe`, each block with its SAFETY note.
use arrow_array::ffi::{FFI_ArrowArray, FFI_ArrowSchema, from_ffi, to_ffi};
use arrow_array::{Array, RecordBatch, StructArray, cast::AsArray};
use arrow_schema::{ArrowError, DataType, Field, Schema};
use pietto_exec::_project::project_duckdb_result::{appended, renewed};
use pietto_execution::execution::_handle::Managed;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{IntoPyDict, PyCapsule};

const SCHEMA: &std::ffi::CStr = c"arrow_schema";
const ARRAY: &std::ffi::CStr = c"arrow_array";

fn arrow_error(error: &arrow_schema::ArrowError) -> PyErr {
    PyValueError::new_err(error.to_string())
}

/// The ArrowSchema a capsule named "arrow_schema" holds, borrowed; refused once released (a spent
/// capsule keeps its other pointers, now dangling). No Python code may run while it is held.
fn live_schema<'a>(capsule: &'a Bound<'_, PyCapsule>) -> PyResult<&'a FFI_ArrowSchema> {
    let pointer = capsule.pointer_checked(Some(SCHEMA))?;
    #[allow(unsafe_code)]
    // SAFETY: by the Arrow PyCapsule interface a capsule named "arrow_schema" holds an ArrowSchema,
    // owned by the capsule while `capsule` is alive; only `release` is read before the check, and
    // a released struct is never read further.
    let ffi = unsafe { pointer.cast::<FFI_ArrowSchema>().as_ref() };
    let released = || PyValueError::new_err("Cannot import released ArrowSchema");
    ffi.release().map(|_| ffi).ok_or_else(released)
}

/// An arrow-rs conversion of a producer's struct, its panics (a non-UTF-8 name or format, a NULL
/// child: arrow-rs `expect`s them) as an import error. The struct stays outside `convert`, so
/// whoever owns it releases it once either way.
fn unpanicked<T>(convert: impl FnOnce() -> Result<T, ArrowError>) -> Result<T, ArrowError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(convert)).unwrap_or_else(|_| {
        let text = "Cannot import ArrowSchema";
        Err(ArrowError::CDataInterface(text.to_owned()))
    })
}

/// A schema capsule (`__arrow_c_schema__`) of `schema`, its metadata kept.
pub(crate) fn schema_capsule<'py>(
    py: Python<'py>,
    schema: &Schema,
) -> PyResult<Bound<'py, PyCapsule>> {
    let ffi = FFI_ArrowSchema::try_from(schema).map_err(|e| arrow_error(&e))?;
    PyCapsule::new_with_value(py, ffi, SCHEMA)
}

/// The `(schema, array)` capsules (`__arrow_c_array__`) of `managed`'s batch as one struct array,
/// the schema with the batch's metadata as PyArrow exports a RecordBatch. A column exports the
/// bitmap it holds even without a NULL in it, as an Arrow C++ array does (a `duckdb_arrow` batch
/// holds one on every column): arrow-rs's `to_data` drops such a bitmap, so the column goes as the
/// copy `appended` makes, which keeps it. A stored batch exports its window instead (a rebatched
/// slice's offset, its member's buffers and bitmaps, as `pa.Array.from_buffers` keeps them).
pub(crate) fn array_capsules<'py>(
    py: Python<'py>,
    managed: &Managed,
) -> PyResult<(Bound<'py, PyCapsule>, Bound<'py, PyCapsule>)> {
    let batch = managed.batch();
    let children = match managed.window() {
        Some(window) => window.to_vec(),
        None => (batch.columns().iter())
            .map(|column| {
                let data = column.to_data();
                if data.nulls().is_none() && column.nulls().is_some() {
                    appended(&[&data])
                } else {
                    Ok(data)
                }
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| arrow_error(&e))?,
    };
    let data = (StructArray::from(batch.clone()).into_data().into_builder())
        .child_data(children)
        .build()
        .map_err(|e| arrow_error(&e))?;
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
    let ffi = live_schema(capsule).ok()?;
    let field = unpanicked(|| Field::try_from(ffi)).ok()?;
    (!field.metadata().contains_key("ARROW:extension:name")).then(|| field.data_type().clone())
}

/// A requested schema capsule imported as `pyarrow.Schema._import_from_c_capsule` imports it:
/// refused unless it is a capsule named "arrow_schema" holding a schema not yet released; the
/// import moves the schema out (the capsule is spent) whether or not arrow-rs can read it.
pub(crate) fn import_schema(capsule: &Bound<'_, PyAny>) -> Result<Schema, ArrowError> {
    let refused = || ArrowError::CDataInterface("Not an ArrowSchema object".to_owned());
    let capsule = capsule.cast::<PyCapsule>().map_err(|_| refused())?;
    let pointer = capsule
        .pointer_checked(Some(SCHEMA))
        .map_err(|_| refused())?;
    let pointer = pointer.cast::<FFI_ArrowSchema>().as_ptr();
    #[allow(unsafe_code)]
    // SAFETY: a capsule named "arrow_schema" holds a valid ArrowSchema, borrowed while the
    // capsule is alive and no Python code runs.
    let released = unsafe { (*pointer).release().is_none() };
    if released {
        let text = "Cannot import released ArrowSchema";
        return Err(ArrowError::CDataInterface(text.to_owned()));
    }
    #[allow(unsafe_code)]
    // SAFETY: as above; `from_raw` moves the schema out and leaves a released one behind, so the
    // capsule's destructor does not release it twice.
    let ffi = unsafe { FFI_ArrowSchema::from_raw(pointer) };
    unpanicked(|| Schema::try_from(&ffi))
}

/// `obj.__arrow_c_array__()` once PyArrow's `validate()` admits `obj`, with `full` its values
/// too. PyArrow reads a stream without this check, and it alone knows the size of a buffer, which
/// the C data interface does not give.
fn valid_pair<'py>(obj: &Bound<'py, PyAny>, full: bool) -> PyResult<Bound<'py, PyAny>> {
    let options = [("full", full)].into_py_dict(obj.py())?;
    obj.call_method("validate", (), Some(&options))?;
    obj.call_method0("__arrow_c_array__")
}

/// Whether `array`, or one below it, has an offset and no rows. PyArrow admits one whose offsets
/// buffer is empty, where the import would read the last offset.
fn offset_alone(array: &FFI_ArrowArray) -> bool {
    (array.is_empty() && array.offset() > 0)
        || (0..array.num_children()).any(|i| offset_alone(array.child(i)))
        || array.dictionary().is_some_and(offset_alone)
}

/// One chunk of a `pyarrow.Table`, imported as it is: its buffers hold its rows, and its caller
/// checks the values.
pub(crate) fn import_array(chunk: &Bound<'_, PyAny>) -> PyResult<arrow_array::ArrayRef> {
    import_array_pair(&valid_pair(chunk, false)?).map(|(array, _)| array)
}

/// The array of a `(schema, array)` capsule pair, imported as it is, and for each of its children
/// whether its C array carries a validity buffer without a NULL (which the import drops).
fn import_array_pair(pair: &Bound<'_, PyAny>) -> PyResult<(arrow_array::ArrayRef, Vec<bool>)> {
    let schema = pair.get_item(0)?;
    let array = pair.get_item(1)?;
    let schema = schema.cast::<PyCapsule>()?;
    let array = array.cast::<PyCapsule>()?;
    // Checked after both `get_item` calls (on a non-tuple they run Python code); none runs from
    // here to `from_ffi`.
    let schema = live_schema(schema)?;
    let array = array.pointer_checked(Some(ARRAY))?.cast::<FFI_ArrowArray>();
    #[allow(unsafe_code)]
    // SAFETY: a capsule named "arrow_array" holds an ArrowArray, owned by the capsule while it is
    // alive; `from_raw` moves it out and leaves a released one behind, so the capsule's destructor
    // does not release it twice. A released one moved out is refused before any other field is
    // read (dropping it releases nothing); the `child`/`buffer` reads below then read a live array.
    let mut array = unsafe { FFI_ArrowArray::from_raw(array.as_ptr()) };
    if array.is_released() {
        return Err(PyValueError::new_err("Cannot import released ArrowArray"));
    }
    if offset_alone(&array) {
        let text = "Cannot import an ArrowArray with an offset and no rows";
        return Err(PyValueError::new_err(text));
    }
    let bitmaps = (0..array.num_children())
        .map(|i| array.child(i))
        .map(|c| {
            c.null_count_opt().is_none_or(|n| n == 0)
                && c.num_buffers() > 0
                && !c.buffer(0).is_null()
        })
        .collect();
    let stated = array.null_count_opt();
    #[allow(unsafe_code)]
    // SAFETY: the schema is live (`live_schema`) and describes the array: both come from one
    // `__arrow_c_array__` call of a genuine producer (`_result_batch` takes only an exact
    // `pyarrow.RecordBatch`, `import_array` only a `pyarrow.Table`'s chunks), whose pair matches
    // by the Arrow C data interface. `from_ffi` takes the size of each buffer from the rows, the
    // offset and the last offset that the array states. PyArrow's `validate()` found the buffers
    // that long (`valid_pair`), but for the offsets of an array without rows: it has no offset of
    // its own here (`offset_alone`), so `from_ffi` reads none, and nothing reads one after it
    // (`renewed`). The offsets between and the text of a chunk are checked before a value is read
    // (`_duckdb::_valid`), those of a batch are by now.
    // -1 for the number of NULLs is "not counted", so `from_ffi` counts them in the bitmap: it takes
    // a stated number as it is, and for 0 it drops the bitmap.
    let data = unsafe {
        array.set_null_count(-1);
        from_ffi(array, schema)
    };
    let data = data.map_err(|e| arrow_error(&e))?;
    if stated.is_some_and(|nulls| nulls != data.null_count()) {
        let text = "Cannot import an ArrowArray that states another number of NULLs than it has";
        return Err(PyValueError::new_err(text));
    }
    let data = renewed(data).map_err(|e| arrow_error(&e))?;
    Ok((arrow_array::make_array(data), bitmaps))
}

/// A record batch through `obj.__arrow_c_array__()` (a struct array), its schema's metadata kept.
/// Its caller passes an exact `pyarrow.RecordBatch`, whose values nothing checks after PyArrow.
pub(crate) fn import_batch(obj: &Bound<'_, PyAny>) -> PyResult<RecordBatch> {
    let pair = valid_pair(obj, true)?;
    let schema_capsule = pair.get_item(0)?;
    let schema_capsule = schema_capsule.cast::<PyCapsule>()?;
    let schema = {
        let ffi = live_schema(schema_capsule)?;
        unpanicked(|| Schema::try_from(ffi)).map_err(|e| arrow_error(&e))?
    };
    let (array, bitmaps) = import_array_pair(&pair)?;
    let columns = array.as_struct_opt().map(|s| s.columns().to_vec());
    let columns = columns.ok_or_else(|| PyValueError::new_err("not a struct array"))?;
    // A column keeps the bitmap its C array carried (a copy of a `duckdb_arrow` batch).
    // shortcut: top-level columns only; a nested column's children lose theirs (no route
    // delivers one).
    let columns = (columns.into_iter().zip(bitmaps))
        .map(|(column, kept)| {
            if kept && column.nulls().is_none() {
                appended(&[&column.to_data()]).map(arrow_array::make_array)
            } else {
                Ok(column)
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| arrow_error(&e))?;
    RecordBatch::try_new(std::sync::Arc::new(schema), columns).map_err(|e| arrow_error(&e))
}
