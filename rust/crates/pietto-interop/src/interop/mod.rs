//! Mirror of `pietto.interop` (`src/pietto/interop/__init__.py`, 195 lines; Pietto 191f0eed).
//!
//! Alpha interop: one open ResultBatch to one pandas, Polars, NumPy, SciPy or Matplotlib
//! object. Each function reads the batch once through `pyarrow.record_batch(batch)`, never
//! closes it, and returns an object that stays usable after the batch is closed. Field
//! arguments are field ordinals (an `int`, never a `bool`); labels are never looked up. Errors
//! come in one fixed order (see [`_common`]); the target library's own failures are not
//! wrapped. A refused call leaves the batch open and draws nothing.

pub mod _common;
pub mod _matplotlib;
pub mod _numpy;
pub mod _pandas;
pub mod _polars;
pub mod _scipy;

use _common::{Conversion, Host, InteropError, Kind, Object};

type Outcome<H> = Result<<H as Host>::Object, InteropError<<H as Host>::Error>>;

/// A DataFrame with one column per field, in field order, each of dtype `pandas.ArrowDtype` of
/// the field's exact Arrow type, a UUID as `fixed_size_binary(16)`, and a RangeIndex.
///
/// # Errors
/// As [`_common`] orders them.
pub fn to_pandas<H: Host>(host: &mut H, batch: &Object) -> Outcome<H> {
    let name = "to_pandas";
    _common::check_batch(name, batch)?;
    let (data, schema) = _common::read(host)?;
    _common::admit_frame(name, &schema, _pandas::ADMITS)?;
    _common::distinct_labels(name, &schema)?;
    let module = _common::target(host, name, "pandas")?;
    let conversion = Conversion::Pandas {
        schema: _pandas::schema(&schema),
    };
    host.convert(name, module, data, &schema, conversion)
}

/// A DataFrame with one column per field, in field order, of the Polars dtype each admitted
/// Arrow type maps to.
///
/// # Errors
/// As [`_common`] orders them.
pub fn to_polars<H: Host>(host: &mut H, batch: &Object) -> Outcome<H> {
    let name = "to_polars";
    _common::check_batch(name, batch)?;
    let (data, schema) = _common::read(host)?;
    _common::admit_frame(name, &schema, _polars::ADMITS)?;
    _common::distinct_labels(name, &schema)?;
    let module = _common::target(host, name, "polars")?;
    let mapped = schema
        .fields
        .iter()
        .map(|field| _polars::_mapped(&field.data_type))
        .collect();
    host.convert(name, module, data, &schema, Conversion::Polars { mapped })
}

/// An owned, writable copy of one non-nullable Int or Bool field, or one Float field with NaN
/// for each null, of shape `(num_rows,)` and the field's exact width.
///
/// # Errors
/// As [`_common`] orders them.
pub fn to_numpy<H: Host>(host: &mut H, batch: &Object, column: &Object) -> Outcome<H> {
    let name = "to_numpy";
    _common::check_batch(name, batch)?;
    let column = _common::check_ordinal(name, "column", column)?;
    let (data, schema) = _common::read(host)?;
    let column = _common::field(name, &schema, "column", column)?;
    _common::admit_column(
        name,
        &schema,
        "column",
        column,
        _numpy::ADMITS,
        _numpy::NULLABLE,
    )?;
    let module = _common::target(host, name, "numpy")?;
    let dtype = _numpy::dtype(&schema.fields[column].data_type);
    host.convert(
        name,
        module,
        data,
        &schema,
        Conversion::Numpy { column, dtype },
    )
}

/// A canonical `csr_array` that stores one entry per record, explicit zeros included, from
/// three distinct non-nullable fields: Int row and column coordinates and an Int or Float
/// value. Each dimension of `shape` lies between 0 and 4096; a negative, out-of-shape or
/// repeated coordinate is refused.
///
/// # Errors
/// As [`_common`] orders them.
pub fn to_scipy_csr<H: Host>(
    host: &mut H,
    batch: &Object,
    row: &Object,
    column: &Object,
    value: &Object,
    shape: &Object,
) -> Outcome<H> {
    let arguments = [batch, row, column, value, shape];
    _sparse(
        host,
        "to_scipy_csr",
        arguments,
        _common::SHAPE_LIMIT,
        |[row, column, value], shape, _| Conversion::ScipyCsr {
            row,
            column,
            value,
            shape,
        },
    )
}

/// A canonical `coo_array` that stores one entry per record in row-major order, explicit zeros
/// included, from the fields `to_scipy_csr` admits. Each dimension of `shape` lies between 0
/// and 2**31 - 1; a negative, out-of-shape or repeated coordinate is refused, never summed.
///
/// # Errors
/// As [`_common`] orders them.
pub fn to_scipy_coo<H: Host>(
    host: &mut H,
    batch: &Object,
    row: &Object,
    column: &Object,
    value: &Object,
    shape: &Object,
) -> Outcome<H> {
    let arguments = [batch, row, column, value, shape];
    _sparse(
        host,
        "to_scipy_coo",
        arguments,
        _common::COO_SHAPE_LIMIT,
        |[row, column, value], shape, [rows, columns]| Conversion::ScipyCoo {
            row,
            column,
            value,
            shape,
            order: _scipy::order(rows, columns),
        },
    )
}

/// The checks of the two sparse functions in their order, each dimension of the shape within
/// `limit`; `build` gets the row, column and value ordinals, the shape and the checked
/// coordinates of each record.
fn _sparse<H: Host>(
    host: &mut H,
    name: &str,
    [batch, row, column, value, shape]: [&Object; 5],
    limit: usize,
    build: impl FnOnce([usize; 3], (usize, usize), [&[Option<i64>]; 2]) -> Conversion,
) -> Outcome<H> {
    _common::check_batch(name, batch)?;
    let parameters = ["row", "column", "value"];
    let mut ordinals = Vec::with_capacity(3);
    for (parameter, ordinal) in parameters.into_iter().zip([row, column, value]) {
        ordinals.push(_common::check_ordinal(name, parameter, ordinal)?);
    }
    let shape = _common::check_shape(name, shape)?;
    let (data, schema) = _common::read(host)?;
    let mut fields = [0; 3];
    for (index, parameter) in parameters.into_iter().enumerate() {
        fields[index] = _common::field(name, &schema, parameter, ordinals[index])?;
    }
    let [row, column, value] = fields;
    _common::distinct(name, &fields, "row, column and value")?;
    for (parameter, ordinal, kinds) in [
        ("row", row, _scipy::COORDINATES),
        ("column", column, _scipy::COORDINATES),
        ("value", value, _scipy::VALUES),
    ] {
        _common::admit_column(name, &schema, parameter, ordinal, kinds, &[])?;
    }
    let shape = _common::check_shape_bounds(name, shape, limit)?;
    let rows = host.ints(&data, row);
    let columns = host.ints(&data, column);
    _common::check_coordinates(name, &schema, row, column, shape, &rows, &columns, limit)?;
    let conversion = build(fields, shape, [&rows, &columns]);
    let module = _common::target(host, name, "scipy.sparse")?;
    host.convert(name, module, data, &schema, conversion)
}

fn _plotted<H: Host>(
    host: &mut H,
    name: &str,
    batch: &Object,
    x: &Object,
    y: &Object,
    ax: &Object,
    draw: fn(usize, usize) -> Conversion,
) -> Outcome<H> {
    _common::check_batch(name, batch)?;
    let x = _common::check_ordinal(name, "x", x)?;
    let y = _common::check_ordinal(name, "y", y)?;
    _common::check_axes(host, name, ax)?;
    let (data, schema) = _common::read(host)?;
    let x = _common::field(name, &schema, "x", x)?;
    let y = _common::field(name, &schema, "y", y)?;
    let mut found = [Kind::Int; 2];
    for (index, (parameter, ordinal)) in [("x", x), ("y", y)].into_iter().enumerate() {
        found[index] = _common::admit_column(
            name,
            &schema,
            parameter,
            ordinal,
            _matplotlib::ADMITS,
            _matplotlib::NULLABLE,
        )?;
    }
    for (index, (parameter, ordinal)) in [("x", x), ("y", y)].into_iter().enumerate() {
        if found[index] == Kind::Int {
            let values = host.ints(&data, ordinal);
            _common::check_envelope(name, &schema, parameter, ordinal, &values)?;
        }
    }
    let module = _common::target(host, name, "matplotlib")?;
    host.convert(name, module, data, &schema, draw(x, y))
}

/// One Line2D on the caller's Axes, through `ax.plot`, from two Float fields or Int fields
/// whose values lie within ±2**53, nullable or not; a null is drawn as NaN.
///
/// # Errors
/// As [`_common`] orders them.
pub fn plot_line<H: Host>(
    host: &mut H,
    batch: &Object,
    x: &Object,
    y: &Object,
    ax: &Object,
) -> Outcome<H> {
    _plotted(host, "plot_line", batch, x, y, ax, |x, y| {
        Conversion::Line { x, y }
    })
}

/// One PathCollection on the caller's Axes, through `ax.scatter`, from the fields plot_line
/// admits.
///
/// # Errors
/// As [`_common`] orders them.
pub fn plot_scatter<H: Host>(
    host: &mut H,
    batch: &Object,
    x: &Object,
    y: &Object,
    ax: &Object,
) -> Outcome<H> {
    _plotted(host, "plot_scatter", batch, x, y, ax, |x, y| {
        Conversion::Scatter { x, y }
    })
}
