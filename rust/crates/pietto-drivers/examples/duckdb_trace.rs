//! The duckdb_trace scenario through `pietto_drivers::duckdb`, printing the
//! lines `tools/drivers/duckdb_trace.py` prints through the duckdb 2.0.1
//! Python package.
//!
//! `cargo run --features duckdb --example duckdb_trace -- SCENARIO.json`

use std::sync::Arc;

use pietto_drivers::duckdb::arrow::array::{
    Array, ArrayRef, AsArray, BooleanArray, Date32Array, Decimal128Array, Float64Array, Int32Array,
    Int64Array, StringArray, TimestampMicrosecondArray,
};
use pietto_drivers::duckdb::arrow::buffer::BooleanBuffer;
use pietto_drivers::duckdb::arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use pietto_drivers::duckdb::arrow::record_batch::RecordBatch;
use pietto_drivers::duckdb::{Connection, DuckError, Param, cell};
use pyvalue::datetime::{Date, Datetime};
use pyvalue::json::{DumpsOptions, Key, Value as Json, dumps};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn field<'v>(value: &'v Json, name: &str) -> Option<&'v Json> {
    let Json::Object(pairs) = value else {
        return None;
    };
    pairs
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .map(|(_, v)| v)
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not a string: {other:?}"),
    }
}

fn int(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

fn str_(s: &str) -> Json {
    Json::Str(PyStr::from(s))
}

fn days(d: &Date) -> i64 {
    // days_from_civil
    let (y, m, d) = (i64::from(d.year), i64::from(d.month), i64::from(d.day));
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn micros(t: &Datetime) -> i64 {
    ((days(&t.date) * 24 + i64::from(t.hour)) * 60 + i64::from(t.minute)) * 60_000_000
        + i64::from(t.second) * 1_000_000
        + i64::from(t.microsecond)
}

/// One `{"kind": text}` value of the scenario.
fn tagged(spec: &Json) -> (String, String) {
    let Json::Object(pairs) = spec else {
        panic!("{spec:?}")
    };
    let (Key::Str(kind), v) = &pairs[0] else {
        panic!("{spec:?}")
    };
    (kind.as_str().expect("utf-8").to_owned(), text(v))
}

fn date(text: &str) -> i32 {
    i32::try_from(days(
        &Date::fromisoformat(&PyStr::from(text)).expect("date"),
    ))
    .expect("i32")
}

fn timestamp(text: &str) -> i64 {
    micros(&Datetime::fromisoformat(&PyStr::from(text)).expect("datetime"))
}

/// The scenario's `py(v)` as a statement parameter.
fn param(spec: &Json) -> Param {
    match spec {
        Json::Null => Param::None,
        Json::Bool(b) => Param::Bool(*b),
        Json::Int(_) => Param::Int(int(spec)),
        Json::Str(s) => Param::Text(s.as_str().expect("utf-8").to_owned()),
        _ => match tagged(spec) {
            (k, v) if k == "float" => Param::Float(v.parse().expect("float")),
            (k, v) if k == "date" => Param::Date(date(&v)),
            (k, v) if k == "timestamp" => Param::Timestamp(timestamp(&v)),
            other => panic!("{other:?}"),
        },
    }
}

fn unscaled(text: &str, scale: usize) -> i128 {
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    let digits = format!("{whole}{frac:0<scale$}");
    digits.parse().expect("decimal")
}

fn opt(v: &Json) -> Option<&Json> {
    (!matches!(v, Json::Null)).then_some(v)
}

/// `pa.array([py(v) ...], type=t)`.
fn column(kind: &str, values: &[Json]) -> (ArrayRef, DataType) {
    let tag = |v: &Json| tagged(v).1;
    if let Some(ps) = kind.strip_prefix("decimal128(") {
        let (p, s) = ps.trim_end_matches(')').split_once(',').expect("p,s");
        let (p, s): (u8, i8) = (p.parse().expect("p"), s.parse().expect("s"));
        let a = Decimal128Array::from(
            values
                .iter()
                .map(|v| opt(v).map(|v| unscaled(&tag(v), s as usize)))
                .collect::<Vec<_>>(),
        )
        .with_precision_and_scale(p, s)
        .expect("decimal");
        return (Arc::new(a), DataType::Decimal128(p, s));
    }
    let it = values.iter().map(opt);
    match kind {
        "int64" => (
            Arc::new(Int64Array::from(it.map(|v| v.map(int)).collect::<Vec<_>>())),
            DataType::Int64,
        ),
        "int32" => (
            Arc::new(Int32Array::from(
                it.map(|v| v.map(|v| i32::try_from(int(v)).expect("i32")))
                    .collect::<Vec<_>>(),
            )),
            DataType::Int32,
        ),
        "double" => (
            Arc::new(Float64Array::from(
                it.map(|v| v.map(|v| tag(v).parse::<f64>().expect("float")))
                    .collect::<Vec<_>>(),
            )),
            DataType::Float64,
        ),
        "string" => (
            Arc::new(StringArray::from(
                it.map(|v| v.map(text)).collect::<Vec<_>>(),
            )),
            DataType::Utf8,
        ),
        "bool" => (
            Arc::new(BooleanArray::from(
                it.map(|v| {
                    v.map(|v| match v {
                        Json::Bool(b) => *b,
                        other => panic!("{other:?}"),
                    })
                })
                .collect::<Vec<_>>(),
            )),
            DataType::Boolean,
        ),
        "date32" => (
            Arc::new(Date32Array::from(
                it.map(|v| v.map(|v| date(&tag(v)))).collect::<Vec<_>>(),
            )),
            DataType::Date32,
        ),
        "timestamp_us" => (
            Arc::new(TimestampMicrosecondArray::from(
                it.map(|v| v.map(|v| timestamp(&tag(v))))
                    .collect::<Vec<_>>(),
            )),
            DataType::Timestamp(TimeUnit::Microsecond, None),
        ),
        other => panic!("{other}"),
    }
}

/// `str(field.type)` as PyArrow writes it.
fn type_str(t: &DataType) -> String {
    match t {
        DataType::Null => "null".into(),
        DataType::Boolean => "bool".into(),
        DataType::Int8 => "int8".into(),
        DataType::Int16 => "int16".into(),
        DataType::Int32 => "int32".into(),
        DataType::Int64 => "int64".into(),
        DataType::UInt8 => "uint8".into(),
        DataType::UInt16 => "uint16".into(),
        DataType::UInt32 => "uint32".into(),
        DataType::UInt64 => "uint64".into(),
        DataType::Float32 => "float".into(),
        DataType::Float64 => "double".into(),
        DataType::Utf8 => "string".into(),
        DataType::LargeUtf8 => "large_string".into(),
        DataType::Binary => "binary".into(),
        DataType::Date32 => "date32[day]".into(),
        DataType::Timestamp(TimeUnit::Microsecond, None) => "timestamp[us]".into(),
        DataType::Timestamp(TimeUnit::Microsecond, Some(tz)) => format!("timestamp[us, tz={tz}]"),
        DataType::Decimal128(p, s) => format!("decimal128({p}, {s})"),
        other => format!("{other:?}"),
    }
}

/// The byte that holds bit `len - 1` of `bits` (from bit 0 only).
fn last_byte(bits: &BooleanBuffer) -> String {
    if bits.offset() != 0 {
        return "offset".into();
    }
    format!(
        "{:02x}",
        bits.inner().as_slice()[bits.len().div_ceil(8) - 1]
    )
}

/// What PyArrow's IPC writer keeps of the bit-packed buffers' last byte, as
/// `duckdb_trace.py` prints it.
fn bits(column: &dyn Array) -> String {
    let validity = match column.nulls() {
        Some(nulls) if nulls.null_count() > 0 => last_byte(nulls.inner()),
        _ => "-".into(),
    };
    let values = match column.as_boolean_opt() {
        Some(b) => last_byte(b.values()),
        None => "-".into(),
    };
    format!("{validity}/{values}")
}

fn batch_json(batch: &RecordBatch) -> Json {
    let schema = batch.schema();
    let obj = |pairs: Vec<(&str, Json)>| {
        Json::Object(
            pairs
                .into_iter()
                .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
                .collect(),
        )
    };
    obj(vec![
        ("rows", Json::Int(PyInt::from(batch.num_rows() as i64))),
        (
            "schema",
            Json::Array(
                schema
                    .fields()
                    .iter()
                    .map(|f| {
                        Json::Array(vec![
                            str_(f.name()),
                            str_(&type_str(f.data_type())),
                            Json::Bool(f.is_nullable()),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "values",
            Json::Array(
                batch
                    .columns()
                    .iter()
                    .map(|c| {
                        Json::Array(
                            (0..c.len())
                                .map(|i| {
                                    str_(
                                        &cell(c.as_ref(), i)
                                            .map_or_else(|e| format!("<{e}>"), |v| v.repr()),
                                    )
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            ),
        ),
        (
            "bits",
            Json::Array(
                batch
                    .columns()
                    .iter()
                    .map(|c| str_(&bits(c.as_ref())))
                    .collect(),
            ),
        ),
    ])
}

fn error(phase: &str, e: &DuckError) -> Json {
    Json::Array(vec![str_(phase), str_(e.class)])
}

fn reader(conn: &Connection, step: &Json, out: &mut Vec<(&'static str, Json)>) {
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let timer = field(step, "interrupt_after").and_then(|v| match v {
        Json::Float(f) => Some(*f),
        _ => None,
    });
    let timer = timer.map(|seconds| {
        let handle = conn.interrupt_handle();
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
            if !stop.load(std::sync::atomic::Ordering::SeqCst) {
                handle.interrupt();
            }
        })
    });
    let params: Vec<Param> = match field(step, "params") {
        Some(Json::Array(items)) => items.iter().map(param).collect(),
        _ => Vec::new(),
    };
    let sql = text(field(step, "reader").expect("sql"));
    let rows = usize::try_from(int(field(step, "batch_rows").expect("batch_rows"))).expect("rows");
    let limit = field(step, "read").and_then(|v| (!matches!(v, Json::Null)).then(|| int(v)));
    let finish = |timer: Option<std::thread::JoinHandle<()>>| {
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        drop(timer);
    };
    if let Err(e) = conn.open_reader(&sql, &params, rows) {
        out.push(("error", error("open", &e)));
        finish(timer);
        return;
    }
    let mut batches = Vec::new();
    while limit.is_none_or(|l| (batches.len() as i64) < l) {
        match conn.read_next_batch() {
            Ok(Some(batch)) => batches.push(batch_json(&batch)),
            Ok(None) => {
                batches.push(str_("end"));
                break;
            }
            Err(e) => {
                out.push(("error", error("read", &e)));
                break;
            }
        }
    }
    finish(timer);
    conn.close_reader().expect("close reader");
    out.push(("batches", Json::Array(batches)));
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let scenario = loads(
        &PyStr::from(
            std::fs::read_to_string(&argv[1])
                .expect("scenario")
                .as_str(),
        ),
        &mut Hooks::default(),
    )
    .expect("json");
    let Json::Array(steps) = scenario else {
        panic!("scenario")
    };
    let mut conn: Option<Connection> = None;
    for (i, step) in steps.iter().enumerate() {
        let mut out: Vec<(&'static str, Json)> = Vec::new();
        let result = if let Some(db) = field(step, "connect") {
            Connection::connect(&text(db)).map(|c| conn = Some(c))
        } else {
            let c = conn.as_mut().expect("connected");
            if let Some(sql) = field(step, "fetchall") {
                c.fetchall(&text(sql)).map(|rows| {
                    out.push((
                        "rows",
                        Json::Array(
                            rows.iter()
                                .map(|r| Json::Array(r.iter().map(|v| str_(&v.repr())).collect()))
                                .collect(),
                        ),
                    ));
                })
            } else if let Some(sql) = field(step, "execute") {
                c.execute(&text(sql))
            } else if let Some(name) = field(step, "register") {
                let Some(Json::Array(columns)) = field(step, "columns") else {
                    panic!("columns")
                };
                let mut fields = Vec::new();
                let mut arrays = Vec::new();
                for spec in columns {
                    let Json::Array(parts) = spec else {
                        panic!("column")
                    };
                    let (array, t) = match &parts[2] {
                        Json::Array(values) => column(&text(&parts[1]), values),
                        // {"range": [start, stop]}: an int64 column of start..stop
                        range => {
                            let Some(Json::Array(ends)) = field(range, "range") else {
                                panic!("values")
                            };
                            let a: ArrayRef = Arc::new(Int64Array::from_iter_values(
                                int(&ends[0])..int(&ends[1]),
                            ));
                            (a, DataType::Int64)
                        }
                    };
                    fields.push(Field::new(text(&parts[0]), t, true));
                    arrays.push(array);
                }
                let batch =
                    RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).expect("batch");
                c.register(&text(name), batch)
            } else if let Some(name) = field(step, "unregister") {
                c.unregister(&text(name))
            } else if field(step, "reader").is_some() {
                reader(c, step, &mut out);
                Ok(())
            } else if field(step, "close").is_some() {
                c.close()
            } else {
                panic!("step {step:?}")
            }
        };
        if let Err(e) = result {
            out.push(("error", error("call", &e)));
        }
        let mut pairs = vec![(
            Key::Str(PyStr::from("step")),
            Json::Int(PyInt::from(i as i64)),
        )];
        pairs.extend(out.into_iter().map(|(k, v)| (Key::Str(PyStr::from(k)), v)));
        println!(
            "{}",
            dumps(&Json::Object(pairs), &DumpsOptions::default())
                .expect("dumps")
                .as_str()
                .expect("utf-8")
        );
    }
}
