//! `to_scipy_coo` (PL.161 (4)) through a test [`Host`] that builds a `coo_array` from the records
//! in the order the call hands it, as SciPy 1.18.1 does from triplets, or forges what a drifted
//! SciPy would build: every refusal's text in the shared order, the row-major order, and the
//! comparison that refuses a summed, unsorted or otherwise changed array. The expected texts are
//! written out here from docs/interop.md, never taken from the admission code.

use std::collections::HashMap;

use pietto_interop::interop::_common::{Conversion, Host, Import, InteropError, Object};
use pietto_interop::interop::{self, _scipy};
use pietto_interop::pyarrow::{DataType, Field, Schema};
use pyvalue::PyInt;

type Raised = (String, String, Option<String>);

const CLOSED: &str = "PIE-R4002 BATCH_CLOSED: the batch is closed (detail=PUBLIC_BATCH_CLOSED)";
const PINNED: &str = "install the versions that \"pietto[arrow,interop-scipy]\" pins";
const FIELDS: &str = "row field 0 ('r') and column field 1 ('c')";

/// What the forged SciPy builds instead of the canonical `coo_array`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Forge {
    Honest,
    Class,
    Shape,
    Dimensions,
    Dtypes(usize),
    /// The first two entries summed into one at the first's coordinate.
    Summed,
    /// The records in their batch order, the call's order ignored.
    Unsorted,
    /// The second entry at the first's coordinate, the entry count unchanged.
    Repeated,
}

/// The arrays a call built: each entry's coordinate and the record whose value it holds.
#[derive(Debug, PartialEq, Eq)]
struct Built {
    rows: Vec<i64>,
    columns: Vec<i64>,
    records: Vec<usize>,
}

struct Sim {
    schema: Schema,
    ints: HashMap<usize, Vec<Option<i64>>>,
    closed: bool,
    scipy: bool,
    forge: Forge,
    imported: Vec<String>,
}

impl Host for Sim {
    type Data = ();
    type Module = ();
    type Object = Built;
    type Error = Raised;

    fn read(&mut self) -> Result<((), Schema), Raised> {
        if self.closed {
            return Err(("HandleMisuse".into(), CLOSED.into(), None));
        }
        Ok(((), self.schema.clone()))
    }

    fn ints(&mut self, _data: &(), ordinal: usize) -> Vec<Option<i64>> {
        self.ints[&ordinal].clone()
    }

    fn import(&mut self, module: &str) -> Result<(), Import<Raised>> {
        self.imported.push(module.to_owned());
        if self.scipy {
            return Ok(());
        }
        let missing = (
            "ModuleNotFoundError".into(),
            "No module named 'scipy'".into(),
            None,
        );
        Err(Import {
            missing: Some("scipy".into()),
            error: missing,
        })
    }

    fn axes(&mut self) -> Result<Option<bool>, Raised> {
        unreachable!("to_scipy_coo has no ax")
    }

    /// The shell's comparison, in its order, of what this SciPy built.
    fn convert(
        &mut self,
        name: &str,
        _module: (),
        _data: (),
        schema: &Schema,
        conversion: Conversion,
    ) -> Result<Built, InteropError<Raised>> {
        let Conversion::ScipyCoo {
            row,
            column,
            value,
            shape,
            order,
        } = conversion
        else {
            panic!("only to_scipy_coo")
        };
        let records: Vec<usize> = if self.forge == Forge::Unsorted {
            (0..schema.num_rows).collect()
        } else {
            order
        };
        let at = |field: usize, record: usize| self.ints[&field][record].expect("admitted");
        let mut built = Built {
            rows: records.iter().map(|&record| at(row, record)).collect(),
            columns: records.iter().map(|&record| at(column, record)).collect(),
            records,
        };
        match self.forge {
            Forge::Summed => {
                built.rows.remove(1);
                built.columns.remove(1);
                built.records.remove(1);
            }
            Forge::Repeated => {
                built.rows[1] = built.rows[0];
                built.columns[1] = built.columns[0];
            }
            _ => {}
        }
        let class = if self.forge == Forge::Class {
            "coo_matrix"
        } else {
            "coo_array"
        };
        _scipy::check_class(name, class, "coo_array", class == "coo_array")?;
        let mut sizes = vec![shape.0 as i64, shape.1 as i64];
        match self.forge {
            Forge::Shape => sizes[0] += 1,
            Forge::Dimensions => sizes.push(1),
            _ => {}
        }
        _scipy::check_shape(name, &sizes, shape)?;
        let value_type = &schema.fields[value].data_type;
        let mut found = ["int32", "int32", _scipy::data_dtype(value_type)];
        if let Forge::Dtypes(part) = self.forge {
            found[part] = if part == 2 { "float32" } else { "int64" };
        }
        _scipy::check_dtypes(name, _scipy::COO_ARRAYS, found, value_type)?;
        let nnz = built.rows.len();
        let ordered = nnz == schema.num_rows && _scipy::row_major(&built.rows, &built.columns);
        _scipy::check_canonical(name, nnz, || ordered, schema.num_rows)?;
        Ok(built)
    }
}

fn field(name: &str, data_type: DataType, nullable: bool) -> Field {
    Field {
        name: name.into(),
        data_type,
        nullable,
    }
}

/// Fields 0-2 are admitted (row, column, value); 3-8 each break one admission rule.
fn schema(num_rows: usize) -> Schema {
    Schema {
        fields: vec![
            field("r", DataType::Int64, false),
            field("c", DataType::Int32, false),
            field("v", DataType::Float64, false),
            field("f", DataType::Float64, false),
            field("flag", DataType::Bool, false),
            field("maybe", DataType::Int64, true),
            field("wide", DataType::Decimal256(40, 2), false),
            field("t", DataType::Utf8, false),
            field("odd", DataType::Other("binary".into()), false),
        ],
        num_rows,
    }
}

/// A batch of these `(row, column)` coordinates in fields 0 and 1.
fn sim(coordinates: &[(i64, i64)]) -> Sim {
    let rows = coordinates.iter().map(|c| Some(c.0)).collect();
    let columns = coordinates.iter().map(|c| Some(c.1)).collect();
    Sim {
        schema: schema(coordinates.len()),
        ints: HashMap::from([(0, rows), (1, columns)]),
        closed: false,
        scipy: true,
        forge: Forge::Honest,
        imported: Vec::new(),
    }
}

fn int(value: i64) -> Object {
    Object::Int(PyInt::from(value))
}

fn big(digits: &str) -> Object {
    Object::Int(PyInt::from_decimal(false, digits).expect("digits"))
}

fn pair(rows: Object, columns: Object) -> Object {
    Object::Tuple(vec![rows, columns])
}

/// `to_scipy_coo(batch, row, column, value, shape)` and its outcome as Python sees it.
fn call(host: &mut Sim, args: [Object; 5]) -> Result<Built, Raised> {
    let [batch, row, column, value, shape] = &args;
    interop::to_scipy_coo(host, batch, row, column, value, shape).map_err(|error| match error {
        InteropError::Type(message) => ("TypeError".into(), message, None),
        InteropError::Value(message) => ("ValueError".into(), message, None),
        InteropError::ModuleNotFound { message, name } => {
            ("ModuleNotFoundError".into(), message, Some(name))
        }
        InteropError::Host(raised) => raised,
    })
}

fn args(row: i64, column: i64, value: i64, shape: Object) -> [Object; 5] {
    [
        Object::ResultBatch,
        int(row),
        int(column),
        int(value),
        shape,
    ]
}

fn value_error(text: &str) -> Result<Built, Raised> {
    Err(("ValueError".into(), text.into(), None))
}

fn type_error(text: &str) -> Result<Built, Raised> {
    Err(("TypeError".into(), text.into(), None))
}

#[test]
fn the_records_become_row_major_entries_whatever_their_order() {
    let coordinates = [(2, 0), (0, 3), (1, 1), (0, 0), (2, 2147483646)];
    let shape = || pair(int(3), big("2147483647"));
    let built = call(&mut sim(&coordinates), args(0, 1, 2, shape())).expect("built");
    assert_eq!(
        built,
        Built {
            rows: vec![0, 0, 1, 2, 2],
            columns: vec![0, 3, 1, 0, 2147483646],
            records: vec![3, 1, 2, 0, 4],
        }
    );
    // Every permutation gives the same coordinates, each entry the same record's value.
    let mut reversed = coordinates;
    reversed.reverse();
    let again = call(&mut sim(&reversed), args(0, 1, 2, shape())).expect("built");
    assert_eq!((&again.rows, &again.columns), (&built.rows, &built.columns));
    let held = |records: &[usize], of: &[(i64, i64)]| -> Vec<(i64, i64)> {
        records.iter().map(|&record| of[record]).collect()
    };
    assert_eq!(
        held(&again.records, &reversed),
        held(&built.records, &coordinates)
    );
}

#[test]
fn zero_records_and_every_bound_shape_are_built() {
    for shape in [
        pair(int(0), int(0)),
        pair(int(4097), int(4097)),
        pair(big("2147483647"), big("2147483647")),
    ] {
        let mut host = sim(&[]);
        let built = call(&mut host, args(0, 1, 2, shape)).expect("built");
        assert!(built.rows.is_empty() && built.records.is_empty());
        assert_eq!(host.imported, ["scipy.sparse"]);
    }
    let corner = [(2147483646, 2147483646), (0, 2147483646), (2147483646, 0)];
    let max = || pair(big("2147483647"), big("2147483647"));
    let built = call(&mut sim(&corner), args(0, 1, 2, max())).expect("built");
    assert_eq!(built.rows, [0, 2147483646, 2147483646]);
    assert_eq!(built.columns, [2147483646, 0, 2147483646]);
}

#[test]
fn each_refusal_has_its_text_in_the_shared_order() {
    let r = "to_scipy_coo";
    let ok = || pair(int(3), int(4));
    let shaped = |rows: Object, columns: Object| args(0, 1, 2, pair(rows, columns));
    let cases: Vec<([Object; 5], Result<Built, Raised>)> = vec![
        // TypeError, in parameter order, before the batch is read.
        (
            [int(1), int(0), int(1), int(2), ok()],
            type_error(&format!(
                "{r}: batch must be a pietto.execution.ResultBatch, not int"
            )),
        ),
        (
            [
                Object::ResultBatch,
                Object::Other("bool".into()),
                Object::Other("float".into()),
                int(2),
                Object::Other("NoneType".into()),
            ],
            type_error(&format!("{r}: row must be an int field ordinal, not bool")),
        ),
        (
            [
                Object::ResultBatch,
                int(0),
                int(1),
                Object::Other("float".into()),
                Object::Other("list".into()),
            ],
            type_error(&format!(
                "{r}: value must be an int field ordinal, not float"
            )),
        ),
        (
            args(99, 99, 99, Object::Tuple(vec![int(3)])),
            type_error(&format!("{r}: shape must be a tuple of two ints")),
        ),
        (
            args(0, 1, 2, pair(int(3), Object::Other("float".into()))),
            type_error(&format!("{r}: shape must be a tuple of two ints")),
        ),
        // ValueError: ordinals, distinctness, admission, shape, coordinates.
        (
            args(0, 99, 2, pair(int(-1), int(-1))),
            value_error(&format!(
                "{r}: column 99 is not a field ordinal of this batch (0 <= ordinal < 9)"
            )),
        ),
        (
            args(-1, 1, 2, ok()),
            value_error(&format!(
                "{r}: row -1 is not a field ordinal of this batch (0 <= ordinal < 9)"
            )),
        ),
        (
            args(0, 0, 4, ok()),
            value_error(&format!(
                "{r}: row, column and value must name distinct fields, not fields 0, 0 and 4"
            )),
        ),
        (
            args(5, 1, 2, ok()),
            value_error(&format!(
                "{r}: row field 5 ('maybe') is nullable in the schema; make it non-nullable in \
                 Pietto first, for example with coalesce"
            )),
        ),
        (
            args(3, 1, 2, ok()),
            value_error(&format!(
                "{r}: row field 3 ('f') has Arrow type double; {r} admits only Int fields; \
                 to_pandas and to_polars admit it"
            )),
        ),
        (
            args(0, 4, 2, ok()),
            value_error(&format!(
                "{r}: column field 4 ('flag') has Arrow type bool; {r} admits only Int fields; \
                 make it an Int in the query, for example 1 if flag else 0"
            )),
        ),
        (
            args(0, 1, 4, ok()),
            value_error(&format!(
                "{r}: value field 4 ('flag') has Arrow type bool; {r} admits only Int or Float \
                 fields; make it an Int in the query, for example 1 if flag else 0"
            )),
        ),
        (
            args(0, 1, 7, ok()),
            value_error(&format!(
                "{r}: value field 7 ('t') has Arrow type string; {r} admits only Int or Float \
                 fields; to_pandas and to_polars admit it"
            )),
        ),
        (
            args(0, 1, 6, ok()),
            value_error(&format!(
                "{r}: value field 6 ('wide') has Arrow type decimal256(40, 2); {r} admits only \
                 Int or Float fields; to_pandas admits it"
            )),
        ),
        (
            args(8, 1, 2, ok()),
            value_error(&format!(
                "{r}: row field 8 ('odd') has Arrow type binary; {r} admits only Int fields; no \
                 pietto.interop function admits it; leave it out of the query"
            )),
        ),
        (
            shaped(big("2147483648"), int(4)),
            value_error(&format!(
                "{r}: shape[0] is 2147483648; each dimension must lie between 0 and 2147483647"
            )),
        ),
        (
            shaped(int(3), int(-1)),
            value_error(&format!(
                "{r}: shape[1] is -1; each dimension must lie between 0 and 2147483647"
            )),
        ),
    ];
    for (arguments, expected) in cases {
        let mut host = sim(&[(0, 1), (1, 1)]);
        host.closed = matches!(expected, Err((ref class, _, _)) if class == "TypeError");
        assert_eq!(call(&mut host, arguments), expected);
        assert!(host.imported.is_empty(), "{expected:?} imported");
    }
}

#[test]
fn a_closed_batch_comes_after_the_types_and_before_the_values() {
    let mut host = sim(&[(0, 1)]);
    host.closed = true;
    let refused = call(&mut host, args(99, 99, 99, pair(int(-1), int(-1))));
    assert_eq!(refused, Err(("HandleMisuse".into(), CLOSED.into(), None)));
    assert!(host.imported.is_empty());
}

#[test]
fn a_coordinate_is_refused_by_its_record_and_never_summed() {
    let r = "to_scipy_coo";
    let shape = || pair(int(3), int(4));
    for (coordinates, expected) in [
        (
            vec![(0, 1), (-1, 0)],
            format!(
                "{r}: record 1 has the negative coordinate (-1, 0) in {FIELDS}; coordinates \
                 start at 0, so filter such records out with a where in the query"
            ),
        ),
        (
            vec![(0, 1), (2, 4)],
            format!(
                "{r}: record 1 has the coordinate (2, 4) in {FIELDS}, outside the shape (3, 4); \
                 pass a shape that holds it, at most 2147483647 in each dimension, or filter the \
                 record out with a where in the query"
            ),
        ),
        (
            vec![(0, 1), (1, 1), (0, 1)],
            format!(
                "{r}: records 0 and 2 have the same coordinate (0, 1) in {FIELDS}; {r} stores \
                 each coordinate once and never sums, so give each coordinate one record in the \
                 query, for example by grouping it by both fields"
            ),
        ),
    ] {
        let mut host = sim(&coordinates);
        assert_eq!(
            call(&mut host, args(0, 1, 2, shape())),
            value_error(&expected)
        );
        assert!(host.imported.is_empty());
    }
    // 2**31 - 1 is a dimension, not a coordinate: the largest coordinate is 2**31 - 2.
    let max = || pair(big("2147483647"), big("2147483647"));
    let mut host = sim(&[(0, 2147483647)]);
    let refused = call(&mut host, args(0, 1, 2, max()));
    assert_eq!(
        refused,
        value_error(&format!(
            "{r}: record 0 has the coordinate (0, 2147483647) in {FIELDS}, outside the shape \
             (2147483647, 2147483647); pass a shape that holds it, at most 2147483647 in each \
             dimension, or filter the record out with a where in the query"
        ))
    );
}

#[test]
fn without_scipy_the_extra_is_named_after_every_check() {
    let mut host = sim(&[(0, 1)]);
    host.scipy = false;
    let refused = call(&mut host, args(0, 1, 2, pair(int(1), int(2))));
    let message = "to_scipy_coo needs scipy: install \"pietto[arrow,interop-scipy]\"";
    assert_eq!(
        refused,
        Err((
            "ModuleNotFoundError".into(),
            message.into(),
            Some("scipy".into())
        ))
    );
    assert_eq!(host.imported, ["scipy.sparse"]);
}

#[test]
fn a_forged_array_fails_the_comparison() {
    let r = "to_scipy_coo";
    let canonical =
        format!("{r}: scipy did not store the 3 records once each in canonical order; {PINNED}");
    let changed = |found: &str| {
        format!(
            "{r}: scipy built {found} data instead of int32, int32 and float64; {r} never returns \
             a changed type; {PINNED}"
        )
    };
    for (forge, expected) in [
        (
            Forge::Class,
            format!("{r}: scipy built a coo_matrix instead of a coo_array; {PINNED}"),
        ),
        (
            Forge::Shape,
            format!("{r}: scipy built the shape (4, 4) instead of (3, 4); {PINNED}"),
        ),
        (
            Forge::Dimensions,
            format!("{r}: scipy built the shape (3, 4, 1) instead of (3, 4); {PINNED}"),
        ),
        (
            Forge::Dtypes(0),
            changed("int64 row coordinates, int32 column coordinates and float64"),
        ),
        (
            Forge::Dtypes(1),
            changed("int32 row coordinates, int64 column coordinates and float64"),
        ),
        (
            Forge::Dtypes(2),
            changed("int32 row coordinates, int32 column coordinates and float32"),
        ),
        (Forge::Summed, canonical.clone()),
        (Forge::Unsorted, canonical.clone()),
        (Forge::Repeated, canonical),
    ] {
        let mut host = sim(&[(2, 0), (0, 3), (1, 1)]);
        host.forge = forge;
        assert_eq!(
            call(&mut host, args(0, 1, 2, pair(int(3), int(4)))),
            value_error(&expected)
        );
    }
    // Records already in row-major order: an unsorted SciPy changes nothing, so it passes.
    let mut host = sim(&[(0, 3), (1, 1), (2, 0)]);
    host.forge = Forge::Unsorted;
    assert!(call(&mut host, args(0, 1, 2, pair(int(3), int(4)))).is_ok());
}

#[test]
fn the_order_check_reads_only_the_built_coordinates() {
    assert!(_scipy::row_major(&[], &[]));
    assert!(_scipy::row_major(&[0], &[5]));
    assert!(_scipy::row_major(&[0, 0, 1], &[1, 2, 0]));
    assert!(!_scipy::row_major(&[0, 0], &[2, 1]));
    assert!(!_scipy::row_major(&[1, 0], &[0, 5]));
    assert!(!_scipy::row_major(&[0, 0], &[1, 1]));
    assert!(!_scipy::row_major(&[0, 1], &[1]));
    let none = |values: &[i64]| values.iter().copied().map(Some).collect::<Vec<_>>();
    assert_eq!(
        _scipy::order(&none(&[1, 0, 1, 0]), &none(&[3, 9, 0, 2])),
        [3, 1, 2, 0]
    );
}
