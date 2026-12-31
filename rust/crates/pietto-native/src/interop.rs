//! `pietto.interop`'s shell (PL.138 (2), landing 0015): the interpreter's half of
//! [`Host`]. `pietto-interop` makes every check in its fixed order and writes every refusal;
//! the shell reads the batch once through `pyarrow.record_batch`, maps its schema, imports the
//! targets and makes the library calls, so the data path stays PyArrow's. Python's own
//! exceptions (the closed batch's `HandleMisuse`, a missing PyArrow, the libraries' failures)
//! pass through unwrapped.
use pyo3::exceptions::{PyImportError, PyModuleNotFoundError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyInt, PyList, PyTuple};

use pietto_interop::interop::_common::{Conversion, Host, Import, InteropError, Object};
use pietto_interop::interop::_polars::PolarsType;
use pietto_interop::interop::{self, _numpy, _pandas, _polars, _scipy};
use pietto_interop::pyarrow::{DataType, Field, Schema};

/// The batch argument: exactly `pietto.execution.ResultBatch`, whichever class that name is in
/// this process (check_batch imports it on every call).
fn batch_object(py: Python<'_>, batch: &Bound<'_, PyAny>) -> PyResult<Object> {
    let class = py.import("pietto.execution")?.getattr("ResultBatch")?;
    if batch.get_type().is(&class) {
        return Ok(Object::ResultBatch);
    }
    object(batch)
}

/// Any other argument: an exact `int`, an exact `tuple` of them (one level, all a shape needs:
/// a nested tuple keeps its type name), else its `type(x).__name__`.
fn object(value: &Bound<'_, PyAny>) -> PyResult<Object> {
    if value.is_exact_instance_of::<PyInt>() {
        return Ok(Object::Int(int(value)?));
    }
    if value.is_exact_instance_of::<PyTuple>() {
        let items = value.cast::<PyTuple>()?.iter();
        return Ok(Object::Tuple(
            items
                .map(|item| {
                    if item.is_exact_instance_of::<PyInt>() {
                        return int(&item).map(Object::Int);
                    }
                    Ok(Object::Other(item.get_type().name()?.to_string()))
                })
                .collect::<PyResult<_>>()?,
        ));
    }
    Ok(Object::Other(value.get_type().name()?.to_string()))
}

/// An exact `int` as `pyvalue::PyInt`. One past `str()`'s digit limit stands in as 4301 nines:
/// no check reads its value, and printing it raises the limit's `ValueError`, as Python does.
///
/// shortcut: the limit is CPython's default 4300; a process that changed it with
/// `sys.set_int_max_str_digits` sees the default's refusal. Upgrade if a caller relies on it.
fn int(value: &Bound<'_, PyAny>) -> PyResult<pyvalue::PyInt> {
    if let Ok(small) = value.extract::<i64>() {
        return Ok(pyvalue::PyInt::from(small));
    }
    let digits = match value.str() {
        Ok(text) => text.to_string(),
        Err(_) => "9".repeat(4301),
    };
    let negative = digits.starts_with('-');
    pyvalue::PyInt::from_decimal(negative, digits.trim_start_matches('-'))
        .ok_or_else(|| PyValueError::new_err("not an int's decimal digits"))
}

/// A PyArrow type as the crate reads it: the types admission inspects, any other by
/// `str(type)`.
fn data_type(pa: &Bound<'_, PyAny>, t: &Bound<'_, PyAny>) -> PyResult<DataType> {
    let is = |name: &str| -> PyResult<bool> { t.eq(pa.call_method0(name)?) };
    let types = pa.getattr("types")?;
    let test = |name: &str| -> PyResult<bool> { types.call_method1(name, (t,))?.is_truthy() };
    let int = |name: &str| -> PyResult<i32> { t.getattr(name)?.extract() };
    for (name, found) in [
        ("int16", DataType::Int16),
        ("int32", DataType::Int32),
        ("int64", DataType::Int64),
        ("bool_", DataType::Bool),
        ("float64", DataType::Float64),
        ("string", DataType::Utf8),
        ("large_string", DataType::LargeUtf8),
        ("date32", DataType::Date32),
        ("uuid", DataType::Uuid),
    ] {
        if is(name)? {
            return Ok(found);
        }
    }
    Ok(if test("is_decimal128")? {
        DataType::Decimal128(int("precision")?, int("scale")?)
    } else if test("is_decimal256")? {
        DataType::Decimal256(int("precision")?, int("scale")?)
    } else if test("is_timestamp")? {
        DataType::Timestamp(t.getattr("unit")?.extract()?, t.getattr("tz")?.extract()?)
    } else if test("is_duration")? {
        DataType::Duration(t.getattr("unit")?.extract()?)
    } else if test("is_list")? {
        DataType::List(Box::new(field(pa, &t.getattr("value_field")?)?))
    } else if test("is_struct")? {
        let fields = t.try_iter()?.map(|item| field(pa, &item?));
        DataType::Struct(fields.collect::<PyResult<_>>()?)
    } else {
        DataType::Other(t.str()?.to_string())
    })
}

fn field(pa: &Bound<'_, PyAny>, item: &Bound<'_, PyAny>) -> PyResult<Field> {
    Ok(Field {
        name: item.getattr("name")?.extract()?,
        data_type: data_type(pa, &item.getattr("type")?)?,
        nullable: item.getattr("nullable")?.extract()?,
    })
}

/// The PyArrow type of an admitted type (the pandas cast schema's constructor calls).
fn py_type<'py>(pa: &Bound<'py, PyAny>, data_type: &DataType) -> PyResult<Bound<'py, PyAny>> {
    match data_type {
        DataType::Int16 => pa.call_method0("int16"),
        DataType::Int32 => pa.call_method0("int32"),
        DataType::Int64 => pa.call_method0("int64"),
        DataType::Bool => pa.call_method0("bool_"),
        DataType::Float64 => pa.call_method0("float64"),
        DataType::Utf8 => pa.call_method0("string"),
        DataType::LargeUtf8 => pa.call_method0("large_string"),
        DataType::Decimal128(precision, scale) => pa.call_method1("decimal128", (precision, scale)),
        DataType::Decimal256(precision, scale) => pa.call_method1("decimal256", (precision, scale)),
        DataType::Date32 => pa.call_method0("date32"),
        DataType::Timestamp(unit, tz) => pa.call_method1("timestamp", (unit, tz)),
        DataType::Duration(unit) => pa.call_method1("duration", (unit,)),
        DataType::Uuid => pa.call_method0("uuid"),
        DataType::FixedSizeBinary(width) => pa.call_method1("binary", (width,)),
        DataType::List(item) => pa.call_method1("list_", (py_field(pa, item)?,)),
        DataType::Struct(fields) => {
            let fields = fields.iter().map(|item| py_field(pa, item));
            pa.call_method1("struct", (fields.collect::<PyResult<Vec<_>>>()?,))
        }
        DataType::Other(text) => unreachable!("admission refuses {text}"),
    }
}

fn py_field<'py>(pa: &Bound<'py, PyAny>, item: &Field) -> PyResult<Bound<'py, PyAny>> {
    let data_type = py_type(pa, &item.data_type)?;
    pa.call_method1("field", (&item.name, data_type, item.nullable))
}

/// The Polars dtype the crate maps an Arrow type to.
fn polars_type<'py>(
    polars: &Bound<'py, PyAny>,
    mapped: &PolarsType,
) -> PyResult<Bound<'py, PyAny>> {
    match mapped {
        PolarsType::Int16 => polars.call_method0("Int16"),
        PolarsType::Int32 => polars.call_method0("Int32"),
        PolarsType::Int64 => polars.call_method0("Int64"),
        PolarsType::Boolean => polars.call_method0("Boolean"),
        PolarsType::Float64 => polars.call_method0("Float64"),
        PolarsType::String => polars.call_method0("String"),
        PolarsType::Date => polars.call_method0("Date"),
        PolarsType::Datetime => polars.call_method1("Datetime", ("us",)),
        PolarsType::DatetimeUtc => polars.call_method1("Datetime", ("us", "UTC")),
        PolarsType::Duration => polars.call_method1("Duration", ("us",)),
        PolarsType::Binary => polars.call_method0("Binary"),
        PolarsType::Decimal(precision, scale) => polars.call_method1("Decimal", (precision, scale)),
        PolarsType::List(inner) => polars.call_method1("List", (polars_type(polars, inner)?,)),
        PolarsType::Struct(fields) => {
            let fields = fields.iter().map(|(name, dtype)| {
                polars.call_method1("Field", (name, polars_type(polars, dtype)?))
            });
            polars.call_method1("Struct", (fields.collect::<PyResult<Vec<_>>>()?,))
        }
    }
}

/// `f"{value}"`.
fn shown(value: &Bound<'_, PyAny>) -> PyResult<String> {
    value.call_method1("__format__", ("",))?.extract()
}

/// `zip(range(count), items, strict=True)`: the pairs, then zip's own `ValueError` when the
/// lengths differ, where Python's loop over the zip meets it.
fn zipped<'py>(
    items: &Bound<'py, PyAny>,
    count: usize,
) -> PyResult<impl Iterator<Item = PyResult<(usize, Bound<'py, PyAny>)>>> {
    let py = items.py();
    let keywords = PyDict::new(py);
    keywords.set_item("strict", true)?;
    let pairs = py
        .import("builtins")?
        .getattr("zip")?
        .call((PyList::new(py, 0..count)?, items), Some(&keywords))?;
    Ok(pairs.try_iter()?.map(|pair| pair?.extract()))
}

/// `data.column(ordinal).to_numpy(zero_copy_only=False)`.
fn numpy_of<'py>(data: &Bound<'py, PyAny>, ordinal: usize) -> PyResult<Bound<'py, PyAny>> {
    let keywords = PyDict::new(data.py());
    keywords.set_item("zero_copy_only", false)?;
    data.call_method1("column", (ordinal,))?
        .call_method("to_numpy", (), Some(&keywords))
}

struct Shell<'py> {
    py: Python<'py>,
    batch: Bound<'py, PyAny>,
    ax: Option<Bound<'py, PyAny>>,
    /// PyArrow, once `read` imported it.
    pa: Option<Bound<'py, PyAny>>,
}

impl<'py> Shell<'py> {
    fn import_module(&self, name: &str) -> PyResult<Bound<'py, PyAny>> {
        self.py
            .import("importlib")?
            .call_method1("import_module", (name,))
    }

    fn pandas(
        &self,
        name: &str,
        pandas: &Bound<'py, PyAny>,
        data: &Bound<'py, PyAny>,
        rows: usize,
        cast: &[Field],
    ) -> Result<Bound<'py, PyAny>, InteropError<PyErr>> {
        let pa = self.pa.as_ref().expect("read imported PyArrow");
        let types = cast.iter().map(|item| py_type(pa, &item.data_type));
        let types = types.collect::<PyResult<Vec<_>>>()?;
        let fields = cast.iter().zip(&types).map(|(item, data_type)| {
            pa.call_method1("field", (&item.name, data_type, item.nullable))
        });
        let schema = pa.call_method1("schema", (fields.collect::<PyResult<Vec<_>>>()?,))?;
        let keywords = PyDict::new(self.py);
        keywords.set_item("types_mapper", pandas.getattr("ArrowDtype")?)?;
        keywords.set_item("ignore_metadata", true)?;
        // ignore_metadata keeps any pandas index metadata from choosing the index.
        let frame =
            data.call_method1("cast", (schema,))?
                .call_method("to_pandas", (), Some(&keywords))?;
        let index = frame.getattr("index")?;
        let range_index = index.get_type().is(&pandas.getattr("RangeIndex")?);
        // `type(...) is not RangeIndex or len(...) != len(data)`: len only for a RangeIndex.
        let length = if range_index { index.len()? } else { rows };
        _pandas::check_index(name, range_index, length, rows)?;
        for pair in zipped(&frame.getattr("dtypes")?, cast.len())? {
            let (ordinal, dtype) = pair?;
            let wanted = pandas.call_method1("ArrowDtype", (&types[ordinal],))?;
            let equal = !dtype.ne(&wanted)?;
            let (dtype, wanted) = if equal {
                (String::new(), String::new())
            } else {
                (shown(&dtype)?, shown(&wanted)?)
            };
            _pandas::check_dtype(name, ordinal, &cast[ordinal], &dtype, &wanted, equal)?;
        }
        Ok(frame)
    }

    fn polars(
        &self,
        name: &str,
        polars: &Bound<'py, PyAny>,
        data: &Bound<'py, PyAny>,
        schema: &Schema,
        mapped: &[PolarsType],
    ) -> Result<Bound<'py, PyAny>, InteropError<PyErr>> {
        let frame = polars.call_method1("from_arrow", (data,))?;
        for pair in zipped(&frame.getattr("dtypes")?, mapped.len())? {
            let (ordinal, dtype) = pair?;
            let wanted = polars_type(polars, &mapped[ordinal])?;
            let equal = dtype.get_type().is(wanted.get_type()) && !dtype.ne(&wanted)?;
            let (dtype, wanted) = if equal {
                (String::new(), String::new())
            } else {
                (shown(&dtype)?, shown(&wanted)?)
            };
            _polars::check_dtype(
                name,
                ordinal,
                &schema.fields[ordinal],
                &dtype,
                &wanted,
                equal,
            )?;
        }
        Ok(frame)
    }

    fn numpy(
        name: &str,
        numpy: &Bound<'py, PyAny>,
        data: &Bound<'py, PyAny>,
        item: &Field,
        column: usize,
        dtype: &str,
    ) -> Result<Bound<'py, PyAny>, InteropError<PyErr>> {
        let wanted = numpy.call_method1("dtype", (dtype,))?;
        // An Int, or a Float without a null, converts as a read-only view of the batch's
        // buffer, and a Float null as NaN; the copy owns its memory and shares none with it.
        let keywords = PyDict::new(numpy.py());
        keywords.set_item("copy", true)?;
        let array = numpy.call_method("array", (numpy_of(data, column)?,), Some(&keywords))?;
        let found = array.getattr("dtype")?;
        let equal = !found.ne(&wanted)?;
        let found = if equal { String::new() } else { shown(&found)? };
        _numpy::check_dtype(name, column, item, &found, equal)?;
        Ok(array)
    }

    fn scipy(
        name: &str,
        sparse: &Bound<'py, PyAny>,
        data: &Bound<'py, PyAny>,
        schema: &Schema,
        (row, column, value): (usize, usize, usize),
        shape: (usize, usize),
    ) -> Result<Bound<'py, PyAny>, InteropError<PyErr>> {
        // The coordinates lie below 4096, so int32 holds them exactly; SciPy would keep int64
        // coordinates as int64 indices.
        let rows = numpy_of(data, row)?.call_method1("astype", ("int32",))?;
        let columns = numpy_of(data, column)?.call_method1("astype", ("int32",))?;
        let values = numpy_of(data, value)?;
        let keywords = PyDict::new(sparse.py());
        keywords.set_item("shape", shape)?;
        let class = sparse.getattr("csr_array")?;
        let matrix = class.call(((values, (rows, columns)),), Some(&keywords))?;
        let found = matrix.get_type();
        let class_name = found.name()?.to_string();
        _scipy::check_class(name, &class_name, "csr_array", found.is(&class))?;
        let parts = (["indices", "indptr"], _scipy::CSR_ARRAYS);
        Self::sparse_parts(name, &matrix, schema, value, shape, parts)?;
        let nnz: usize = matrix.getattr("nnz")?.extract()?;
        let canonical =
            nnz == schema.num_rows && matrix.getattr("has_canonical_format")?.is_truthy()?;
        _scipy::check_canonical(name, nnz, || canonical, schema.num_rows)?;
        Ok(matrix)
    }

    /// The comparison's shape and dtype checks of a sparse array: its shape, then the dtypes
    /// of the two index arrays (`parts`: their attributes, then their names in a refusal) and of
    /// its data.
    fn sparse_parts(
        name: &str,
        matrix: &Bound<'py, PyAny>,
        schema: &Schema,
        value: usize,
        shape: (usize, usize),
        (attributes, arrays): ([&str; 2], [&str; 2]),
    ) -> Result<(), InteropError<PyErr>> {
        let int = matrix.py().import("builtins")?.getattr("int")?;
        let sizes = matrix.getattr("shape")?.try_iter()?;
        let sizes = sizes.map(|size| int.call1((size?,))?.extract::<i64>());
        let built = sizes.collect::<PyResult<Vec<_>>>()?;
        _scipy::check_shape(name, &built, shape)?;
        let mut found = [String::new(), String::new(), String::new()];
        for (text, part) in found.iter_mut().zip([attributes[0], attributes[1], "data"]) {
            *text = matrix.getattr(part)?.getattr("dtype")?.str()?.to_string();
        }
        let value_type = &schema.fields[value].data_type;
        _scipy::check_dtypes(name, arrays, [&found[0], &found[1], &found[2]], value_type)?;
        Ok(())
    }

    /// `to_scipy_coo`'s `coo_array`: the records in the crate's row-major `order`, built with
    /// `copy=True` and no summing call, compared, and only then marked canonical.
    fn scipy_coo(
        name: &str,
        sparse: &Bound<'py, PyAny>,
        data: &Bound<'py, PyAny>,
        schema: &Schema,
        (row, column, value): (usize, usize, usize),
        shape: (usize, usize),
        order: Vec<usize>,
    ) -> Result<Bound<'py, PyAny>, InteropError<PyErr>> {
        let py = sparse.py();
        let order = PyList::new(py, order)?;
        let ordered = |ordinal| numpy_of(data, ordinal)?.get_item(&order);
        // The coordinates lie below 2**31 - 1, so int32 holds them exactly; SciPy would keep
        // int64 coordinates as int64 indices.
        let rows = ordered(row)?.call_method1("astype", ("int32",))?;
        let columns = ordered(column)?.call_method1("astype", ("int32",))?;
        let values = ordered(value)?;
        let keywords = PyDict::new(py);
        keywords.set_item("shape", shape)?;
        // SciPy keeps the arrays it is given, and a value array can be a read-only view of the
        // batch's buffer; the copies share no memory with the batch and are writable.
        keywords.set_item("copy", true)?;
        let class = sparse.getattr("coo_array")?;
        let matrix = class.call(((values, (rows, columns)),), Some(&keywords))?;
        let found = matrix.get_type();
        let class_name = found.name()?.to_string();
        _scipy::check_class(name, &class_name, "coo_array", found.is(&class))?;
        let parts = (["row", "col"], _scipy::COO_ARRAYS);
        Self::sparse_parts(name, &matrix, schema, value, shape, parts)?;
        let nnz: usize = matrix.getattr("nnz")?.extract()?;
        // The order is read from the built coordinates, never from has_canonical_format.
        let ordered = nnz == schema.num_rows && {
            let built = |part: &str| -> PyResult<Vec<i64>> {
                matrix.getattr(part)?.call_method0("tolist")?.extract()
            };
            _scipy::row_major(&built("row")?, &built("col")?)
        };
        _scipy::check_canonical(name, nnz, || ordered, schema.num_rows)?;
        // Triplets leave it false; once true, sum_duplicates() leaves the arrays as they are.
        matrix.setattr("has_canonical_format", true)?;
        Ok(matrix)
    }

    /// `ax.plot` or `ax.scatter` of the two fields as float64 (a null as NaN; astype copies).
    fn draw(
        &self,
        data: &Bound<'py, PyAny>,
        method: &str,
        x: usize,
        y: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let ax = self.ax.as_ref().expect("a plot has an ax");
        let x = numpy_of(data, x)?.call_method1("astype", ("float64",))?;
        let y = numpy_of(data, y)?.call_method1("astype", ("float64",))?;
        ax.call_method1(method, (x, y))
    }
}

impl<'py> Host for Shell<'py> {
    type Data = Bound<'py, PyAny>;
    type Module = Bound<'py, PyAny>;
    type Object = Bound<'py, PyAny>;
    type Error = PyErr;

    fn read(&mut self) -> PyResult<(Bound<'py, PyAny>, Schema)> {
        let pa = self.import_module("pyarrow")?;
        let data = pa.call_method1("record_batch", (&self.batch,))?;
        let fields = data.getattr("schema")?.try_iter()?;
        let fields = fields.map(|item| field(&pa, &item?));
        let schema = Schema {
            fields: fields.collect::<PyResult<_>>()?,
            num_rows: data.getattr("num_rows")?.extract()?,
        };
        self.pa = Some(pa);
        Ok((data, schema))
    }

    fn ints(&mut self, data: &Bound<'py, PyAny>, ordinal: usize) -> Vec<Option<i64>> {
        let values = data
            .call_method1("column", (ordinal,))
            .and_then(|column| column.call_method0("to_pylist"))
            .and_then(|values| values.extract());
        values.expect("an Int field's values are ints or None")
    }

    fn import(&mut self, module: &str) -> Result<Bound<'py, PyAny>, Import<PyErr>> {
        self.import_module(module).map_err(|error| Import {
            missing: (error.is_instance_of::<PyModuleNotFoundError>(self.py))
                .then(|| error.value(self.py).getattr("name").ok()?.extract().ok())
                .flatten(),
            error,
        })
    }

    fn axes(&mut self) -> PyResult<Option<bool>> {
        let modules = self.py.import("sys")?.getattr("modules")?;
        let axes = modules.call_method1("get", ("matplotlib.axes",))?;
        if !axes.is_none() {
            let ax = self.ax.as_ref().expect("a plot has an ax");
            return Ok(Some(ax.is_instance(&axes.getattr("Axes")?)?));
        }
        let util = self.py.import("importlib.util")?;
        // Every Axes object has already imported matplotlib.axes.
        let spec = util.call_method1("find_spec", ("matplotlib",))?;
        Ok((!spec.is_none()).then_some(false))
    }

    fn convert(
        &mut self,
        name: &str,
        module: Bound<'py, PyAny>,
        data: Bound<'py, PyAny>,
        schema: &Schema,
        conversion: Conversion,
    ) -> Result<Bound<'py, PyAny>, InteropError<PyErr>> {
        // PyArrow looks for NumPy only as it is imported, and without it its `to_pandas` ends the
        // process. Polars reads the batch without NumPy.
        let pa = self.pa.as_ref().expect("read imported PyArrow");
        let numpy = pa.getattr("lib")?.getattr_opt("np")?;
        if numpy.is_some_and(|np| np.is_none()) && !matches!(conversion, Conversion::Polars { .. })
        {
            return Err(InteropError::Host(PyImportError::new_err(format!(
                "{name}: this process imported PyArrow before NumPy was installed; restart it"
            ))));
        }
        match conversion {
            Conversion::Pandas { schema: cast } => {
                self.pandas(name, &module, &data, schema.num_rows, &cast)
            }
            Conversion::Polars { mapped } => self.polars(name, &module, &data, schema, &mapped),
            Conversion::Numpy { column, dtype } => {
                let item = &schema.fields[column];
                Self::numpy(name, &module, &data, item, column, dtype)
            }
            Conversion::ScipyCsr {
                row,
                column,
                value,
                shape,
            } => Self::scipy(name, &module, &data, schema, (row, column, value), shape),
            Conversion::ScipyCoo {
                row,
                column,
                value,
                shape,
                order,
            } => Self::scipy_coo(
                name,
                &module,
                &data,
                schema,
                (row, column, value),
                shape,
                order,
            ),
            Conversion::Line { x, y } => {
                let lines = self.draw(&data, "plot", x, y)?;
                Ok(single(&lines)?)
            }
            Conversion::Scatter { x, y } => Ok(self.draw(&data, "scatter", x, y)?),
        }
    }
}

/// `(artist,) = lines`.
///
/// shortcut: the unpacking errors are CPython's texts for a sequence; `ax.plot` returns a
/// list. Upgrade if a pinned Matplotlib returns another iterable.
fn single<'py>(lines: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    let items = lines.try_iter()?.collect::<PyResult<Vec<_>>>()?;
    match <[_; 1]>::try_from(items) {
        Ok([artist]) => Ok(artist),
        Err(items) if items.is_empty() => Err(PyValueError::new_err(
            "not enough values to unpack (expected 1, got 0)",
        )),
        Err(items) => Err(PyValueError::new_err(format!(
            "too many values to unpack (expected 1, got {})",
            items.len()
        ))),
    }
}

/// The exception a function raises.
fn raised(py: Python<'_>, error: InteropError<PyErr>) -> PyResult<PyErr> {
    Ok(match error {
        InteropError::Type(message) => PyTypeError::new_err(message),
        InteropError::Value(message) => PyValueError::new_err(message),
        InteropError::ModuleNotFound { message, name } => {
            let keywords = PyDict::new(py);
            keywords.set_item("name", name)?;
            let class = py.get_type::<PyModuleNotFoundError>();
            let error = PyErr::from_value(class.call((message,), Some(&keywords))?);
            // `raise` inside an except block chains the exception being handled.
            let handled = py.import("sys")?.call_method0("exception")?;
            if !handled.is_none() {
                error.value(py).setattr("__context__", handled)?;
            }
            error
        }
        InteropError::Host(error) => error,
    })
}

fn call<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
    ax: Option<&Bound<'py, PyAny>>,
    run: impl FnOnce(&mut Shell<'py>, &Object) -> Result<Bound<'py, PyAny>, InteropError<PyErr>>,
) -> PyResult<Bound<'py, PyAny>> {
    let object = batch_object(py, batch)?;
    let mut shell = Shell {
        py,
        batch: batch.clone(),
        ax: ax.cloned(),
        pa: None,
    };
    match run(&mut shell, &object) {
        Ok(found) => Ok(found),
        Err(error) => Err(raised(py, error)?),
    }
}

/// `pietto.interop.to_pandas` (api.interop).
#[pyfunction]
pub(crate) fn to_pandas<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    call(py, batch, None, interop::to_pandas)
}

/// `pietto.interop.to_polars` (api.interop).
#[pyfunction]
pub(crate) fn to_polars<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    call(py, batch, None, interop::to_polars)
}

/// `pietto.interop.to_numpy` (api.interop).
#[pyfunction]
pub(crate) fn to_numpy<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
    column: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let column = object(column)?;
    call(py, batch, None, |shell, batch| {
        interop::to_numpy(shell, batch, &column)
    })
}

/// `pietto.interop.to_scipy_csr` (api.interop).
#[pyfunction]
pub(crate) fn to_scipy_csr<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
    row: &Bound<'py, PyAny>,
    column: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    shape: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let [row, column, value, shape] = [row, column, value, shape].map(object);
    let (row, column, value, shape) = (row?, column?, value?, shape?);
    call(py, batch, None, |shell, batch| {
        interop::to_scipy_csr(shell, batch, &row, &column, &value, &shape)
    })
}

/// `pietto.interop.to_scipy_coo` (api.interop).
#[pyfunction]
pub(crate) fn to_scipy_coo<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
    row: &Bound<'py, PyAny>,
    column: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
    shape: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let [row, column, value, shape] = [row, column, value, shape].map(object);
    let (row, column, value, shape) = (row?, column?, value?, shape?);
    call(py, batch, None, |shell, batch| {
        interop::to_scipy_coo(shell, batch, &row, &column, &value, &shape)
    })
}

/// `pietto.interop.plot_line` (api.interop).
#[pyfunction]
pub(crate) fn plot_line<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
    x: &Bound<'py, PyAny>,
    y: &Bound<'py, PyAny>,
    ax: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let (x, y, axes) = (object(x)?, object(y)?, object(ax)?);
    call(py, batch, Some(ax), |shell, batch| {
        interop::plot_line(shell, batch, &x, &y, &axes)
    })
}

/// `pietto.interop.plot_scatter` (api.interop).
#[pyfunction]
pub(crate) fn plot_scatter<'py>(
    py: Python<'py>,
    batch: &Bound<'py, PyAny>,
    x: &Bound<'py, PyAny>,
    y: &Bound<'py, PyAny>,
    ax: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let (x, y, axes) = (object(x)?, object(y)?, object(ax)?);
    call(py, batch, Some(ax), |shell, batch| {
        interop::plot_scatter(shell, batch, &x, &y, &axes)
    })
}
