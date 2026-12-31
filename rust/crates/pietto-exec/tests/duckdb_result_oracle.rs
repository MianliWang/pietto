//! `_project.project_duckdb_result` (`arrow_type`, `result_schema`, `DuckDBBatches`) and
//! `project_execution_reader.bind_duckdb_result` against the oracle: the cases of
//! `tools/exec1/dump_duckdb_result.py` (oracle 191f0eed, PyArrow 26.0.1).

use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Decimal128Type, Float64Type, Int64Type, TimestampMicrosecondType,
};
use arrow_array::{
    Array, ArrayRef, BooleanArray, Date32Array, Decimal128Array, Float64Array, Int32Array,
    Int64Array, RecordBatch, StringArray, TimestampMicrosecondArray,
};
use arrow_schema::{DataType, Field, Schema, TimeUnit};
use pietto_emit::_project::project_duckdb_emission::DuckDBExecutionFacts;
use pietto_exec::_project::project_duckdb_result::{
    DuckDBBatches, Table, arrow_type, nbytes, result_schema,
};
use pietto_exec::_project::project_execution::ExecutionLimits;
use pietto_exec::_project::project_execution_reader::bind_duckdb_result;
use pietto_results::_project::project_result_contract::Raise;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> i128 {
    let Value::Int(n) = value else {
        panic!("not an int: {value:?}")
    };
    n.decimal_unlimited().parse().expect("i128")
}

/// A cell as the record spells it (`None`, an int, `True`/`False`, a string, a float's hex).
fn spell(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).to_owned(),
        Value::Int(_) => int(value).to_string(),
        Value::Str(_) => s(value),
        other => panic!("unexpected cell {other:?}"),
    }
}

type Column = (String, String, bool, Option<(i64, i64)>);

fn result(value: &Value) -> Vec<Column> {
    arr(value)
        .iter()
        .map(|c| {
            let c = arr(c);
            let decimal = match &c[3] {
                Value::Null => None,
                d => Some((int(&arr(d)[0]) as i64, int(&arr(d)[1]) as i64)),
            };
            (
                s(&c[0]),
                s(&c[1]),
                matches!(c[2], Value::Bool(true)),
                decimal,
            )
        })
        .collect()
}

fn facts(result: Vec<Column>) -> DuckDBExecutionFacts {
    DuckDBExecutionFacts {
        counts: Vec::new(),
        sources: Vec::new(),
        sql: String::new(),
        result,
        elements: Default::default(),
        list_sizes: Vec::new(),
        parameters: Vec::new(),
        placeholders: Vec::new(),
        threads: 1,
    }
}

/// PyArrow's `str(type)`.
fn pa_str(data_type: &DataType) -> String {
    match data_type {
        DataType::Int64 => "int64".to_owned(),
        DataType::Int32 => "int32".to_owned(),
        DataType::Utf8 => "string".to_owned(),
        DataType::FixedSizeBinary(16) => "fixed_size_binary[16]".to_owned(),
        DataType::LargeUtf8 => "large_string".to_owned(),
        DataType::Boolean => "bool".to_owned(),
        DataType::Float64 => "double".to_owned(),
        DataType::Date32 => "date32[day]".to_owned(),
        DataType::Timestamp(TimeUnit::Microsecond, None) => "timestamp[us]".to_owned(),
        DataType::Timestamp(TimeUnit::Microsecond, Some(tz)) => format!("timestamp[us, tz={tz}]"),
        DataType::Decimal128(p, s) => format!("decimal128({p}, {s})"),
        other => panic!("no PyArrow spelling for {other:?}"),
    }
}

fn opt<T>(value: &Value, f: impl Fn(&Value) -> T) -> Option<T> {
    (!matches!(value, Value::Null)).then(|| f(value))
}

/// One column of `pa.array(values, type=...)`: no validity bitmap without a NULL.
fn array(column: &Column, cells: &[&Value]) -> ArrayRef {
    let (_, tag, _, decimal) = column;
    match tag.as_str() {
        "Int" => Arc::new(Int64Array::from(
            cells
                .iter()
                .map(|v| opt(v, |v| int(v) as i64))
                .collect::<Vec<_>>(),
        )),
        "Bool" => Arc::new(BooleanArray::from(
            cells
                .iter()
                .map(|v| opt(v, |v| matches!(v, Value::Bool(true))))
                .collect::<Vec<_>>(),
        )),
        "Float" => Arc::new(Float64Array::from(
            (cells.iter())
                .map(|v| {
                    opt(v, |v| {
                        pyvalue::float::fromhex(&PyStr::from(s(v).as_str())).expect("hex")
                    })
                })
                .collect::<Vec<_>>(),
        )),
        "Text" => Arc::new(StringArray::from(
            cells.iter().map(|v| opt(v, s)).collect::<Vec<_>>(),
        )),
        "Decimal" => {
            let (p, sc) = decimal.expect("decimal");
            Arc::new(
                Decimal128Array::from(cells.iter().map(|v| opt(v, int)).collect::<Vec<_>>())
                    .with_precision_and_scale(p as u8, sc as i8)
                    .expect("precision"),
            )
        }
        "Date" => Arc::new(Date32Array::from(
            cells
                .iter()
                .map(|v| opt(v, |v| int(v) as i32))
                .collect::<Vec<_>>(),
        )),
        "Timestamp" => Arc::new(TimestampMicrosecondArray::from(
            cells
                .iter()
                .map(|v| opt(v, |v| int(v) as i64))
                .collect::<Vec<_>>(),
        )),
        other => panic!("tag {other}"),
    }
}

/// Each cell of a delivered column, spelled as the record spells it.
fn cells(array: &ArrayRef) -> Vec<String> {
    let f = |valid: bool, text: String| if valid { text } else { "None".to_owned() };
    (0..array.len())
        .map(|i| {
            let valid = array.is_valid(i);
            match array.data_type() {
                DataType::Int64 => f(
                    valid,
                    array.as_primitive::<Int64Type>().value(i).to_string(),
                ),
                DataType::Boolean => f(
                    valid,
                    (if array.as_boolean().value(i) {
                        "True"
                    } else {
                        "False"
                    })
                    .to_owned(),
                ),
                DataType::Float64 => f(
                    valid,
                    pyvalue::float::hex(array.as_primitive::<Float64Type>().value(i)),
                ),
                DataType::Utf8 => f(valid, array.as_string::<i32>().value(i).to_owned()),
                DataType::Decimal128(_, _) => f(
                    valid,
                    array.as_primitive::<Decimal128Type>().value(i).to_string(),
                ),
                DataType::Date32 => f(
                    valid,
                    array.as_primitive::<Date32Type>().value(i).to_string(),
                ),
                DataType::Timestamp(_, _) => f(
                    valid,
                    array
                        .as_primitive::<TimestampMicrosecondType>()
                        .value(i)
                        .to_string(),
                ),
                other => panic!("{other:?}"),
            }
        })
        .collect()
}

fn limits(value: &Value) -> ExecutionLimits {
    ExecutionLimits {
        batch_rows: int(get(value, "batch_rows")) as i64,
        batch_bytes: int(get(value, "batch_bytes")) as i64,
        max_rows: int(get(value, "max_rows")) as i64,
        max_bytes: int(get(value, "max_bytes")) as i64,
        ..ExecutionLimits::default()
    }
}

fn raised(error: &Raise) -> String {
    match error {
        Raise::Result(e) => format!("ResultError {}", e.category),
        Raise::Meaning(_) => "ScalarMeaningError".to_owned(),
        Raise::Other(r) => format!("{} {}", r.class, r.message),
    }
}

fn expected_error(value: &Value) -> String {
    let v = arr(value);
    format!("{} {}", s(&v[0]), s(&v[1]))
}

/// `expected_error`, whose label 0.2.3 gave to `batch_bytes` (`over`) as well as to `max_rows` and
/// `max_bytes`.
fn refused(value: &Value, over: bool) -> String {
    let error = expected_error(value);
    if over && error == "ResultError EXECUTION_RESOURCE_LIMIT" {
        return "ResultError LIMIT".to_owned();
    }
    error
}

/// The record's rows, as cells per column.
fn rows(record: &Value) -> Vec<&[Value]> {
    arr(get(record, "rows")).iter().map(arr).collect()
}

fn batch_of(columns: &[Column], rows: &[&[Value]], schema: &Arc<Schema>) -> RecordBatch {
    let arrays = (columns.iter().enumerate())
        .map(|(k, c)| array(c, &rows.iter().map(|r| &r[k]).collect::<Vec<_>>()))
        .collect();
    RecordBatch::try_new(schema.clone(), arrays).expect("batch")
}

#[test]
fn duckdb_result_matches_the_oracle() {
    let data = crate::vectors::stored("duckdb_result.jsonl.zst");
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let case = s(get(&record, "case"));
        match case.as_str() {
            "type" => {
                let decimal = opt(get(&record, "decimal"), |d| {
                    (int(&arr(d)[0]) as i64, int(&arr(d)[1]) as i64)
                });
                let tag = s(get(&record, "tag"));
                let found = match arrow_type(&tag, decimal) {
                    Ok(t) => pa_str(&t),
                    Err(r) => r.class.to_owned(),
                };
                let got = get(&record, "got");
                let expected = match got {
                    Value::Str(_) => s(got),
                    _ => s(&arr(got)[0]),
                };
                if tag == "UUID" {
                    // The historical oracle predates fixed-width UUID inputs.
                    assert_eq!(expected, "KeyError");
                    let current = if decimal.is_none() {
                        "fixed_size_binary[16]"
                    } else {
                        "TypeError"
                    };
                    assert_eq!(found, current, "{line}");
                } else {
                    assert_eq!(found, expected, "{line}");
                }
            }
            "schema" => {
                let schema = result_schema(&facts(result(get(&record, "result")))).expect("schema");
                let found: Vec<String> = (schema.fields().iter())
                    .map(|f| format!("{} {} {}", f.name(), pa_str(f.data_type()), f.is_nullable()))
                    .collect();
                let expected: Vec<String> = (arr(get(&record, "got")).iter())
                    .map(|f| {
                        let f = arr(f);
                        format!(
                            "{} {} {}",
                            s(&f[0]),
                            s(&f[1]),
                            matches!(f[2], Value::Bool(true))
                        )
                    })
                    .collect();
                assert_eq!(found, expected, "{line}");
            }
            "table" => {
                let columns = result(get(&record, "result"));
                let schema = result_schema(&facts(columns.clone())).expect("schema");
                let all = rows(&record);
                let mut start = 0;
                let mut batches = Vec::new();
                for size in arr(get(&record, "chunks")) {
                    let size = int(size) as usize;
                    batches.push(batch_of(&columns, &all[start..start + size], &schema));
                    start += size;
                }
                let bounds = limits(get(&record, "limits"));
                // Whether the batch at row `at` passes `batch_bytes`.
                let over = |at: usize| {
                    let end = all.len().min(at + bounds.batch_rows as usize);
                    let batch = batch_of(&columns, &all[at..end], &schema);
                    nbytes(&batch) as i64 > bounds.batch_bytes
                };
                let table = Table {
                    schema: schema.clone(),
                    batches,
                };
                let mut owner = DuckDBBatches::new(Some(table), limits(get(&record, "limits")));
                let mut found = Vec::new();
                let end = loop {
                    match owner.next() {
                        Ok(Some(batch)) => {
                            let batch = batch.batch();
                            let validity: Vec<bool> = batch
                                .columns()
                                .iter()
                                .map(|c| c.nulls().is_some())
                                .collect();
                            let offsets: Vec<usize> = batch
                                .columns()
                                .iter()
                                .map(|c| c.to_data().offset())
                                .collect();
                            found.push(format!(
                                "{} {} {validity:?} {offsets:?} {:?}",
                                batch.num_rows(),
                                nbytes(batch),
                                batch.columns().iter().map(cells).collect::<Vec<_>>()
                            ));
                        }
                        Ok(None) => break "None".to_owned(),
                        Err(error) => break raised(&error),
                    }
                };
                let expected: Vec<String> = (arr(get(&record, "batches")).iter())
                    .map(|b| {
                        let bools = |name| {
                            arr(get(b, name))
                                .iter()
                                .map(|v| matches!(v, Value::Bool(true)))
                                .collect::<Vec<_>>()
                        };
                        let offsets: Vec<usize> = arr(get(b, "offsets"))
                            .iter()
                            .map(|v| int(v) as usize)
                            .collect();
                        let values: Vec<Vec<String>> = (arr(get(b, "values")).iter())
                            .map(|c| arr(c).iter().map(spell).collect())
                            .collect();
                        format!(
                            "{} {} {:?} {offsets:?} {values:?}",
                            int(get(b, "rows")),
                            int(get(b, "nbytes")),
                            bools("validity")
                        )
                    })
                    .collect();
                assert_eq!(found, expected, "{line}");
                let end_expected = match get(&record, "end") {
                    Value::Null => "None".to_owned(),
                    e => refused(e, over(owner.rows as usize)),
                };
                assert_eq!(end, end_expected, "{line}");
                let counters: Vec<i128> = arr(get(&record, "counters")).iter().map(int).collect();
                assert_eq!(
                    vec![
                        owner.rows as i128,
                        owner.batches as i128,
                        owner.bytes as i128
                    ],
                    counters,
                    "{line}"
                );
            }
            "deliver" => {
                let columns = result(get(&record, "result"));
                let schema = result_schema(&facts(columns.clone())).expect("schema");
                let whole = batch_of(&columns, &rows(&record), &schema);
                let part = whole.slice(
                    int(get(&record, "offset")) as usize,
                    int(get(&record, "length")) as usize,
                );
                assert_eq!(nbytes(&part) as i128, int(get(&record, "nbytes")), "{line}");
                let mut owner = DuckDBBatches::new(None, limits(get(&record, "limits")));
                let found = match owner.deliver(part) {
                    Ok(_) => "None".to_owned(),
                    Err(error) => raised(&error),
                };
                let expected = match get(&record, "got") {
                    Value::Null => "None".to_owned(),
                    e => {
                        let bound = int(get(get(&record, "limits"), "batch_bytes"));
                        refused(e, int(get(&record, "nbytes")) > bound)
                    }
                };
                assert_eq!(found, expected, "{line}");
                let counters: Vec<i128> = arr(get(&record, "counters")).iter().map(int).collect();
                assert_eq!(
                    vec![
                        owner.rows as i128,
                        owner.batches as i128,
                        owner.bytes as i128
                    ],
                    counters,
                    "{line}"
                );
            }
            "bind" => {
                let columns = result(get(&record, "result"));
                let facts = facts(columns.clone());
                let schema = result_schema(&facts).expect("schema");
                let all = rows(&record);
                let count = all.len();
                let mut arrays: Vec<ArrayRef> = (columns.iter().enumerate())
                    .map(|(k, c)| array(c, &all.iter().map(|r| &r[k]).collect::<Vec<_>>()))
                    .collect();
                let mut names: Vec<String> =
                    schema.fields().iter().map(|f| f.name().clone()).collect();
                let first = |tag: &str| columns.iter().position(|c| c.1 == tag).expect("column");
                match s(get(&record, "mutant")).as_str() {
                    "honest" => {}
                    "rename" => names[0].push('x'),
                    "swap" => names.swap(0, 1),
                    "int32" => {
                        let k = first("Int");
                        let values = arrays[k].as_primitive::<Int64Type>();
                        arrays[k] = Arc::new(
                            (0..count)
                                .map(|i| {
                                    values.is_valid(i).then(|| {
                                        values.value(i).clamp(i32::MIN.into(), i32::MAX.into())
                                            as i32
                                    })
                                })
                                .collect::<Int32Array>(),
                        );
                    }
                    "large_string" => {
                        let k = first("Text");
                        arrays[k] = Arc::new(arrow_array::LargeStringArray::from(
                            arrays[k].as_string::<i32>().iter().collect::<Vec<_>>(),
                        ));
                    }
                    "tz" => {
                        let k = first("Timestamp");
                        arrays[k] = Arc::new(
                            arrays[k]
                                .as_primitive::<TimestampMicrosecondType>()
                                .clone()
                                .with_timezone("UTC"),
                        );
                    }
                    "scale" => {
                        let k = first("Decimal");
                        let (p, sc) = columns[k].3.expect("decimal");
                        arrays[k] = Arc::new(
                            arrays[k]
                                .as_primitive::<Decimal128Type>()
                                .clone()
                                .with_precision_and_scale(p as u8, (sc - 1) as i8)
                                .expect("scale"),
                        );
                    }
                    "precision" => {
                        let k = first("Decimal");
                        let (p, sc) = columns[k].3.expect("decimal");
                        let big = 10i128.pow(p as u32) + 7;
                        arrays[k] = Arc::new(
                            Decimal128Array::from(vec![big; count])
                                .with_precision_and_scale(p as u8, sc as i8)
                                .expect("precision"),
                        );
                    }
                    "null" => {
                        let k = columns.iter().position(|c| !c.2).expect("non-null column");
                        arrays[k] = arrow_array::new_null_array(arrays[k].data_type(), count);
                    }
                    other => panic!("mutant {other}"),
                }
                let fields: Vec<Field> = (names.iter().zip(&arrays))
                    .map(|(n, a)| Field::new(n, a.data_type().clone(), true))
                    .collect();
                let batch =
                    RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).expect("batch");
                let found = match bind_duckdb_result(&batch, &facts) {
                    Ok(bound) => (bound.schema().fields().iter())
                        .map(|f| {
                            format!("{} {} {}", f.name(), pa_str(f.data_type()), f.is_nullable())
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    Err(error) => raised(&error),
                };
                let got = get(&record, "got");
                let expected = match arr(got).first() {
                    Some(Value::Str(_)) => expected_error(got),
                    _ => (arr(got).iter())
                        .map(|f| {
                            let f = arr(f);
                            format!(
                                "{} {} {}",
                                s(&f[0]),
                                s(&f[1]),
                                matches!(f[2], Value::Bool(true))
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                };
                assert_eq!(found, expected, "{line}");
            }
            other => panic!("case {other}"),
        }
        *counts.entry(case).or_default() += 1;
    }
    eprintln!("duckdb_result: {counts:?} equal");
    assert!(counts.values().sum::<usize>() > 1000);
}

/// A result that was read in many batches is delivered in about the time of one that was read
/// whole: no batch is looked for from the first chunk on.
#[test]
fn a_table_of_many_chunks_is_delivered_as_fast_as_one_chunk() {
    let count = 40_000;
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    let chunk = |values: std::ops::Range<i64>| {
        let values: ArrayRef = Arc::new(Int64Array::from_iter_values(values));
        RecordBatch::try_new(schema.clone(), vec![values]).expect("batch")
    };
    let delivered = |batches: Vec<RecordBatch>| {
        let table = Table {
            schema: schema.clone(),
            batches,
        };
        let limits = ExecutionLimits {
            batch_rows: 1,
            ..ExecutionLimits::default()
        };
        let mut owner = DuckDBBatches::new(Some(table), limits);
        let started = std::time::Instant::now();
        for n in 0..count {
            let batch = owner.next().expect("within the limits").expect("a row");
            let values = batch.batch().column(0).as_primitive::<Int64Type>();
            assert_eq!(values.values()[..], [n]);
        }
        assert!(owner.next().expect("within the limits").is_none());
        started.elapsed()
    };
    let (mut one, mut many) = (std::time::Duration::MAX, std::time::Duration::MAX);
    // In turns, so that other tests slow both alike.
    for _ in 0..3 {
        one = one.min(delivered(vec![chunk(0..count)]));
        many = many.min(delivered((0..count).map(|n| chunk(n..n + 1)).collect()));
    }
    let times = format!("{many:?} from {count} chunks, {one:?} from one");
    println!("{times}");
    assert!(many < 5 * one, "{times}");
}

/// The bytes a C Data Interface importer reads of `data` (PyArrow sizes each buffer from the
/// length): the validity bitmap, then each buffer, hex; a string's data up to its last offset.
fn seen(data: &arrow_data::ArrayData) -> Vec<String> {
    let n = data.len();
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let mut out = vec![
        data.nulls()
            .map_or("-".into(), |v| hex(&v.validity()[..n.div_ceil(8)])),
    ];
    match data.data_type() {
        DataType::Utf8 => {
            let end = data.buffer::<i32>(0)[n] as usize;
            out.push(hex(&data.buffers()[0].as_slice()[..4 * (n + 1)]));
            out.push(hex(&data.buffers()[1].as_slice()[..end]));
        }
        DataType::Boolean => out.push(hex(&data.buffers()[0].as_slice()[..n.div_ceil(8)])),
        _ => out.push(hex(&data.buffers()[0].as_slice()[..8 * n])),
    }
    out
}

/// `appended` against the duckdb 2.0.1 package's reader (oracle `venv-0.2.3-exec`, `SET threads
/// = 1`, `to_arrow_reader(3)` over `VALUES (10, 'x', true), (20, 'yy', false), (30, NULL, true),
/// (40, 'z', NULL)`): the bytes of each buffer and each batch's `nbytes`, from the slices of one
/// chunk as arrow-rs imports it (no bitmap where no NULL; a NULL boolean's value bit set).
#[test]
fn appended_gives_the_buffers_of_the_package_s_reader() {
    use arrow_data::ArrayData;
    use pietto_exec::_project::project_duckdb_result::appended;
    let ints: ArrayRef = Arc::new(Int64Array::from(vec![10, 20, 30, 40]));
    let texts: ArrayRef = Arc::new(StringArray::from(vec![
        Some("x"),
        Some("yy"),
        None,
        Some("z"),
    ]));
    let bools = ArrayData::builder(DataType::Boolean)
        .len(4)
        .buffers(vec![vec![0b1101_u8].into()])
        .null_bit_buffer(Some(vec![0b0111_u8].into()))
        .build()
        .unwrap();
    let bools: ArrayRef = arrow_array::make_array(bools);
    let oracle = [
        (
            (0, 3),
            43,
            [
                ["ff", "0a0000000000000014000000000000001e00000000000000", ""],
                ["fb", "00000000010000000300000003000000", "787979"],
                ["ff", "fd", ""],
            ],
        ),
        (
            (3, 1),
            17,
            [
                ["ff", "2800000000000000", ""],
                ["ff", "0000000001000000", "7a"],
                ["fe", "ff", ""],
            ],
        ),
    ];
    let schema = Arc::new(Schema::new(vec![
        Field::new("i", DataType::Int64, true),
        Field::new("s", DataType::Utf8, true),
        Field::new("b", DataType::Boolean, true),
    ]));
    for ((offset, length), nbytes_of, buffers) in oracle {
        let mut columns = Vec::new();
        for (column, expected) in [&ints, &texts, &bools].into_iter().zip(buffers) {
            let data = appended(&[&column.slice(offset, length).to_data()]).unwrap();
            let expected: Vec<String> = expected
                .iter()
                .filter(|b| !b.is_empty())
                .map(|b| (*b).to_owned())
                .collect();
            assert_eq!(
                (data.offset(), seen(&data)),
                (0, expected),
                "{offset} {column:?}"
            );
            let typed = arrow_array::make_array(data);
            assert!(typed.nulls().is_some(), "the typed array keeps the bitmap");
            columns.push(typed);
        }
        let batch = RecordBatch::try_new(schema.clone(), columns).unwrap();
        assert_eq!(nbytes(&batch), nbytes_of);
    }
    // Chunks are concatenated; a length on a byte boundary keeps the NULL row out of sight.
    let parts = [ints.slice(0, 4).to_data(), ints.to_data()];
    let data = appended(&[&parts[0], &parts[1]]).unwrap();
    assert_eq!((data.len(), data.null_count()), (8, 0));
    assert_eq!(seen(&data)[0], "ff");
}

#[test]
fn byte_and_json_results_verify_distinct_domains() {
    let make = |tag: &str| facts(vec![("item".into(), tag.into(), true, None)]);
    let json = make("Json");
    let text = make("Text");
    let bytes = make("Bytes");
    let schema = result_schema(&json).expect("JSON text schema");
    let batch = |value: &str| {
        RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(StringArray::from(vec![None, Some(value)]))],
        )
        .expect("string batch")
    };
    let valid = batch("null");
    assert!(bind_duckdb_result(&valid, &json).is_ok());
    assert!(bind_duckdb_result(&valid, &bytes).is_err());
    let wrong = batch("[NaN]");
    assert!(bind_duckdb_result(&wrong, &text).is_ok());
    assert!(bind_duckdb_result(&wrong, &json).is_err());
    let binary = RecordBatch::try_new(
        result_schema(&bytes).expect("binary schema"),
        vec![Arc::new(arrow_array::BinaryArray::from(vec![
            None,
            Some(&b"\xff\x00"[..]),
        ]))],
    )
    .expect("binary batch");
    assert!(bind_duckdb_result(&binary, &bytes).is_ok());
    assert!(bind_duckdb_result(&binary, &json).is_err());
}

#[test]
fn uuid_output_checks_every_blob_before_restoring_the_extension() {
    let binary = facts(vec![("id".into(), "Bytes".into(), true, None)]);
    let uuid = facts(vec![("id".into(), "UUID".into(), true, None)]);
    let value = 0x00112233_4455_6677_8899_aabbccddeeffu128.to_be_bytes();
    let batch = |tail: &[u8]| {
        RecordBatch::try_new(
            result_schema(&binary).unwrap(),
            vec![Arc::new(arrow_array::BinaryArray::from(vec![
                Some(value.as_slice()),
                None,
                Some(tail),
            ]))],
        )
        .unwrap()
    };
    for wrong in [&value[..15], &[0; 17], &[]] {
        let input = batch(wrong);
        assert!(bind_duckdb_result(&input, &uuid).is_err());
        assert!(bind_duckdb_result(&input, &binary).is_ok());
    }
    let result = bind_duckdb_result(&batch(&value), &uuid).unwrap();
    assert_eq!(nbytes(&result), 3 * 16 + 1);
    assert_eq!(
        result.schema().field(0).metadata()["ARROW:extension:name"],
        "arrow.uuid"
    );
    let ids = result.column(0).as_fixed_size_binary();
    assert_eq!(ids.value(0), value);
    assert!(ids.is_null(1));
    assert_eq!(ids.value(2), value);
    assert!(bind_duckdb_result(&result, &uuid).is_err());
}

/// DuckDB computes a `Duration` as a BIGINT of microseconds, and a value outside its range is no
/// `Duration`.
#[test]
fn a_duration_is_the_bigint_of_its_microseconds() {
    use pietto_semantic::semantic::times::MAX_DURATION;
    let most = i64::try_from(MAX_DURATION).unwrap();
    let int = facts(vec![("w".into(), "Int".into(), true, None)]);
    let duration = facts(vec![("w".into(), "Duration".into(), true, None)]);
    let batch = |value: i64| {
        let column = arrow_array::Int64Array::from(vec![Some(-most), None, Some(value)]);
        RecordBatch::try_new(result_schema(&int).unwrap(), vec![Arc::new(column)]).unwrap()
    };
    let result = bind_duckdb_result(&batch(most), &duration).unwrap();
    assert_eq!(
        result.schema().field(0).data_type(),
        &DataType::Duration(arrow_schema::TimeUnit::Microsecond)
    );
    let values = result
        .column(0)
        .as_primitive::<arrow_array::types::DurationMicrosecondType>();
    assert_eq!(
        values.iter().collect::<Vec<_>>(),
        [Some(-most), None, Some(most)]
    );
    assert_eq!(nbytes(&result), 3 * 8 + 1);
    for wrong in [most + 1, -most - 1, i64::MIN] {
        assert!(bind_duckdb_result(&batch(wrong), &duration).is_err());
    }
}
