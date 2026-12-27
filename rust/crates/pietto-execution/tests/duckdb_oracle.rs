//! The `duckdb_arrow` route's checks 7 to 13 (`_duckdb.prepare`: binding, compatibility, access,
//! names, isolation, limits, the capture) against the oracle: `tools/execution/dump_duckdb.py`
//! wrote `tests/fixtures/duckdb.vectors` (or `PIETTO_DUCKDB_VECTORS`) over every exec baseline
//! call that reaches them, with each table an IPC file in `tests/fixtures/duckdb/`. A table past
//! 1 MiB lives in `PIETTO_DUCKDB_BIG` (the dump's `--big`): its lines run only in the ignored
//! `duckdb_big_tables_match_the_oracle`, which needs that directory. The inputs are read from the exec baseline (`tests/fixtures/projects`).
// `Value` holds the skeleton's template types, which are not Send/Sync yet (as execution_oracle).
#![allow(clippy::arc_with_non_send_sync)]

#[path = "common/projects.rs"]
mod projects;
#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "common/words.rs"]
mod words;

use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Decimal128Type, Float64Type, Int64Type, TimestampMicrosecondType,
};
use arrow_array::{Array, ArrayRef, RecordBatch};
use arrow_schema::{DataType, SchemaRef};
use pietto_exec::_project::project_duckdb_result::arrow_name;
use pietto_execution::execution::_access::{
    ArrowTable, CallerTable, DuckDBArrowInput, DuckDBArrowResources, ExecutionLimits,
};
use pietto_execution::execution::_errors::Failure;
use pietto_execution::execution::{_duckdb, _query};
use pietto_execution::py::{Scalar, Value};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pietto_project_core::ports::{Date, Datetime, DecimalValue, PyValue};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use sha2::{Digest, Sha256};

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn has(line: &Json, key: &str) -> bool {
    matches!(line, Json::Object(pairs)
        if pairs.iter().any(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))))
}

fn pystr(value: &Json) -> PyStr {
    let Json::Str(s) = value else {
        panic!("str: {value:?}")
    };
    s.clone()
}

fn string(value: &Json) -> String {
    pystr(value).as_str().expect("no surrogates").to_owned()
}

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("array: {value:?}")
    };
    items
}

fn int(value: &Json) -> i64 {
    let Json::Int(n) = value else {
        panic!("int: {value:?}")
    };
    n.decimal_unlimited().parse().unwrap()
}

/// A caller value from `dump_execution.value`'s encoding (the kinds these calls pass).
fn value(v: &Json) -> Value {
    let parts = items(v);
    match string(&parts[0]).as_str() {
        "none" => Value::None,
        "bool" => Value::Bool(matches!(parts[1], Json::Bool(true))),
        "int" => Value::Int(pyvalue::PyInt::parse(&pystr(&parts[1])).unwrap()),
        "float" => Value::Float(pyvalue::float::fromhex(&pystr(&parts[1])).unwrap()),
        "str" => Value::Str(pystr(&parts[1])),
        "tuple" => Value::Tuple(items(&parts[1]).iter().map(value).collect()),
        "bytes" => {
            let hex = string(&parts[1]);
            Value::Bytes(
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect(),
            )
        }
        "dict" => Value::Dict(
            items(&parts[1])
                .iter()
                .map(|pair| (value(&items(pair)[0]), value(&items(pair)[1])))
                .collect(),
        ),
        "scalar" => Value::Scalar(Scalar {
            value: scalar(items(&parts[3])),
            type_name: string(&parts[1]),
            repr: string(&parts[2]),
        }),
        "other" => Value::Other {
            type_name: string(&parts[1]),
            repr: string(&parts[2]),
        },
        kind => panic!("value kind {kind}"),
    }
}

/// The `PyValue` of an exact Decimal, date or datetime from its dumped fields.
fn scalar(payload: &[Json]) -> PyValue {
    let date = |at: usize| {
        Date::new(
            int(&payload[at]) as i32,
            int(&payload[at + 1]) as u32,
            int(&payload[at + 2]) as u32,
        )
        .unwrap()
    };
    match string(&payload[0]).as_str() {
        "decimal" => {
            let text = string(&payload[1]);
            PyValue::Decimal(match text.trim_start_matches('-') {
                "Infinity" => DecimalValue::Infinite {
                    negative: text.starts_with('-'),
                },
                rest if rest.contains("NaN") => DecimalValue::NaN {
                    negative: text.starts_with('-'),
                    signaling: rest.starts_with('s'),
                    payload: rest.trim_start_matches('s')[3..].to_owned(),
                },
                _ => {
                    DecimalValue::Finite(pyvalue::decimal::PyDecimal::from_literal(&text).unwrap())
                }
            })
        }
        "date" => PyValue::Date(date(1)),
        "datetime" => PyValue::Datetime(Datetime {
            date: date(1),
            hour: int(&payload[4]) as u32,
            minute: int(&payload[5]) as u32,
            second: int(&payload[6]) as u32,
            microsecond: int(&payload[7]) as u32,
            utcoffset: match &payload[8] {
                Json::Null => None,
                offset => Some(int(offset)),
            },
        }),
        kind => panic!("scalar kind {kind}"),
    }
}

fn fields(f: &Failure) -> Vec<Option<String>> {
    vec![
        Some(f.code.clone()),
        Some(f.category.clone()),
        f.detail.clone(),
        f.phase.clone(),
        f.sqlstate.clone(),
        f.cause.clone(),
    ]
}

/// A table the oracle read back from its IPC file, as the shell would hand it over: its batches
/// are its chunks; an extension column has no plain type.
struct FileTable {
    schema: SchemaRef,
    batches: Vec<RecordBatch>,
    nbytes: Vec<i64>,
}

impl CallerTable for FileTable {
    fn repr(&self) -> String {
        "pyarrow.Table".to_owned()
    }
    fn num_rows(&self) -> i64 {
        self.batches.iter().map(|b| b.num_rows() as i64).sum()
    }
    fn fields(&self) -> Vec<(Option<String>, Option<DataType>)> {
        (self.schema.fields().iter())
            .map(|field| {
                let extension = field.metadata().contains_key("ARROW:extension:name");
                (
                    Some(field.name().clone()),
                    (!extension).then(|| field.data_type().clone()),
                )
            })
            .collect()
    }
    fn type_name(&self, index: usize) -> String {
        arrow_name(self.schema.field(index).data_type())
    }
    fn nbytes(&self, index: usize) -> i64 {
        self.nbytes[index]
    }
    fn chunks(&self, index: usize) -> Vec<ArrayRef> {
        self.batches
            .iter()
            .map(|b| b.column(index).clone())
            .collect()
    }
}

/// The table of an IPC file. Its batches fail arrow-rs's validation where PyArrow's full one
/// fails (an invalid string, which only an unchecked C import holds in Rust): then they come from
/// the dump's `.binary.arrow` twin, each string column a binary one, which no check admits.
fn read_table(path: &std::path::Path, nbytes: Vec<i64>) -> FileTable {
    let open = |path: &std::path::Path| {
        arrow_ipc::reader::FileReader::try_new(std::fs::File::open(path).unwrap(), None).unwrap()
    };
    let reader = open(path);
    let schema = reader.schema();
    let batches = reader.collect::<Result<Vec<_>, _>>().unwrap_or_else(|_| {
        let twin = path.with_extension("binary.arrow");
        open(&twin).map(Result::unwrap).collect()
    });
    FileTable {
        schema,
        batches,
        nbytes,
    }
}

/// The dump's `column` of one column: each item, `None` for a null.
fn cells(array: &dyn Array) -> Vec<Option<Json>> {
    let item = |i: usize| -> Option<Json> {
        if array.is_null(i) {
            return None;
        }
        let text = |s: String| Json::Str(PyStr::from(s.as_str()));
        Some(match array.data_type() {
            DataType::Int64 => text(array.as_primitive::<Int64Type>().value(i).to_string()),
            DataType::Float64 => {
                text((array.as_primitive::<Float64Type>().value(i).to_bits() as i64).to_string())
            }
            DataType::Date32 => text(array.as_primitive::<Date32Type>().value(i).to_string()),
            DataType::Timestamp(..) => text(
                array
                    .as_primitive::<TimestampMicrosecondType>()
                    .value(i)
                    .to_string(),
            ),
            DataType::Decimal128(..) => {
                text(array.as_primitive::<Decimal128Type>().value(i).to_string())
            }
            DataType::Boolean => Json::Bool(array.as_boolean().value(i)),
            DataType::Utf8 => text(array.as_string::<i32>().value(i).to_owned()),
            other => panic!("type {other:?}"),
        })
    };
    (0..array.len()).map(item).collect()
}

/// The dump's `column` then `shown` of one owned column.
fn column(array: &dyn Array) -> Json {
    let all = cells(array);
    if all.len() <= 256 {
        return Json::Array(all.into_iter().map(|i| i.unwrap_or(Json::Null)).collect());
    }
    let mut digest = Sha256::new();
    for item in all {
        let data = match item {
            None => {
                digest.update(b"N");
                continue;
            }
            Some(Json::Bool(b)) => if b { "1" } else { "0" }.as_bytes().to_vec(),
            Some(Json::Str(s)) => s.as_str().unwrap().as_bytes().to_vec(),
            Some(other) => panic!("item {other:?}"),
        };
        digest.update(b"V");
        digest.update((data.len() as u64).to_le_bytes());
        digest.update(&data);
    }
    let hex: String = digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Json::Str(PyStr::from(format!("sha256:{hex}").as_str()))
}

fn captured(batches: &[RecordBatch]) -> Json {
    let text = |s: &str| Json::Str(PyStr::from(s));
    Json::Array(
        batches
            .iter()
            .map(|batch| {
                let schema = batch.schema();
                Json::Array(vec![
                    Json::Array(schema.fields().iter().map(|f| text(f.name())).collect()),
                    Json::Array(
                        (batch.columns().iter())
                            .map(|c| text(&arrow_name(c.data_type())))
                            .collect(),
                    ),
                    Json::Int(pyvalue::PyInt::from(batch.num_rows() as i64)),
                    Json::Array(batch.columns().iter().map(|c| column(c.as_ref())).collect()),
                ])
            })
            .collect(),
    )
}

/// The oracle's capture without the declared columns that `got` leaves out: the oracle held them
/// all, the port holds those that the statement reads. A relation of no read column has its
/// rows alone.
fn read_columns(oracle: &Json, got: &[RecordBatch]) -> Json {
    let relation = |(batch, got): (&Json, &RecordBatch)| {
        let [names, types, rows, columns] = items(batch) else {
            panic!("a relation: {batch:?}")
        };
        let schema = got.schema();
        let read = |values: &Json| {
            Json::Array(
                (items(names).iter().zip(items(values)))
                    .filter(|(name, _)| schema.field_with_name(&string(name)).is_ok())
                    .map(|(_, value)| value.clone())
                    .collect(),
            )
        };
        Json::Array(vec![read(names), read(types), rows.clone(), read(columns)])
    };
    Json::Array(items(oracle).iter().zip(got).map(relation).collect())
}

/// Each captured column is one that the SQL names, or one of a declared key that the attempt
/// checks.
fn names_what_it_reads(attempt: &_duckdb::DuckDBAttempt, capture: &[RecordBatch]) -> bool {
    let sources = &attempt.facts.sources;
    let keys = || {
        sources
            .iter()
            .flat_map(|source| source.unique.iter().flatten())
    };
    capture.iter().all(|batch| {
        (batch.schema().fields().iter()).all(|field| {
            let name = field.name();
            attempt._sql.contains(&format!("\"{name}\""))
                || keys().any(|number| *name == format!("c{number}"))
        })
    })
}

/// In the recorded inputs all direct integer sums read Order.amount (c1).
/// Infer the required zero from the input declaration and the recorded grouping.
/// Check every occurrence, including the qualified ones in HAVING and ORDER BY.
fn expected_sql(sql: String, project: &std::path::Path) -> String {
    if !sql.contains(r#"CAST(sum("c1") AS BIGINT)"#) {
        return sql;
    }
    if sql.contains(" GROUP BY ") {
        let source = std::fs::read_to_string(project.join("project/main.pietto")).unwrap();
        // A matching pair cannot have a null operand of this inner equality.
        if source
            .lines()
            .any(|line| line.trim() == "inner join customers on orders.amount == customers.id")
        {
            return sql;
        }
        match source
            .lines()
            .map(str::trim)
            .find(|s| s.starts_with("amount:"))
        {
            Some("amount: Int") => return sql,
            Some("amount: Int | None") => {}
            other => panic!("unexpected amount declaration {other:?}"),
        }
    }
    ["", r#""pietto_arrow_0"."#]
        .into_iter()
        .fold(sql, |sql, table| {
            let sum = format!(r#"CAST(sum({table}"c1") AS BIGINT)"#);
            sql.replace(&sum, &format!("coalesce({sum}, 0)"))
        })
}

/// The old SQL omits the addition that gives a picked Float one zero.
fn without_float_zero(sql: &str) -> String {
    (0..64)
        .fold(sql.to_owned(), |sql, k| {
            sql.replace(&format!(r#"("c{k}" + 0e0)"#), &format!(r#""c{k}""#))
        })
        .replace(" + 0e0", "")
}

/// The engine built into the wheel converts every zone name that `check` will accept, so the
/// route needs no check of its own at run time.
#[cfg(feature = "duckdb")]
#[test]
fn the_engine_knows_every_listed_time_zone() {
    let conn = pietto_drivers::duckdb::Connection::connect(":memory:").expect("connect");
    let convert = |zones: &[&str]| {
        let zones = zones.join("', '");
        conn.fetchall(&format!(
            "SELECT count(timezone(z, make_timestamptz(0))) FROM unnest(['{zones}']) AS t(z)"
        ))
    };
    convert(pietto_semantic::generated::time_zones::TIME_ZONES).expect("every listed name");
    let error = convert(&["UTC", "Nowhere/Nowhere"]).expect_err("an unknown name");
    assert!(
        error.message.contains("Unknown TimeZone 'Nowhere/Nowhere'"),
        "{}",
        error.message
    );
}

#[test]
fn duckdb_prepare_matches_the_oracle() {
    duckdb_prepare(None);
}

/// The lines whose tables are past 1 MiB (the qualification cells' tables, 1.3 GB in all).
#[test]
#[ignore = "needs PIETTO_DUCKDB_BIG, the dump's tables past 1 MiB"]
fn duckdb_big_tables_match_the_oracle() {
    duckdb_prepare(Some(std::path::PathBuf::from(
        std::env::var("PIETTO_DUCKDB_BIG").expect("PIETTO_DUCKDB_BIG (dump_duckdb.py --big)"),
    )));
}

/// The calls that the oracle's capture refuses and the port's admits, by input: a column that the
/// statement does not read breaks its declaration, or a declared key repeats, which the attempt
/// finds (`source_key_duplicate`).
const ADMITTED: &[(&str, usize)] = &[
    ("duckdb/joins/keys-grouped", 1),
    ("duckdb/joins/keys-other", 1),
    ("duckdb/joins/later-inputs", 3),
    ("duckdb/joins/self-grouped", 1),
    ("duckdb/typed/capture", 16),
    ("qualification/C06/note-101-NULs", 1),
    ("qualification/C06/note-101-characters", 1),
    ("qualification/C06/note-binary", 1),
    ("qualification/C06/note-dictionary", 1),
    ("qualification/C06/note-invalid-UTF-8", 1),
    ("qualification/C06/note-large_string", 1),
    ("qualification/C06/note-null", 1),
    ("qualification/C06/note-string_view", 1),
    ("qualification/C26/key-repeated-forward", 1),
    ("qualification/C26/key-shared-input-forward", 1),
    ("qualification/C26/key-zeros-forward", 1),
    ("qualification/C26/self-join-key-repeated-forward", 1),
];
/// The same of the big tables: the columns that are read stay below the byte limit, and an input
/// has no limit of rows.
const BIG_ADMITTED: &[(&str, usize)] = &[
    ("qualification/C27/bytes-over-all-inputs", 1),
    ("qualification/C27/rows-one-input-beyond", 1),
];

/// The words of a value that the source's schema admits and the read refuses, and the lines of
/// `duckdb.vectors` that hold each in a column that the statement reads: 0.2.3 gave them the word of
/// another schema.
const SPLIT: [&str; 5] = [
    "source_null_found",
    "source_value_out_of_range",
    "source_relation_missing",
    "source_column_missing",
    "source_column_type_mismatch",
];
const SPLIT_LINES: [&[usize]; 5] = [
    &[346, 584],
    &[
        223, 224, 225, 226, 344, 345, 349, 353, 354, 355, 583, 596, 597, 599, 1062, 1064, 1067,
        1068, 1073, 1076,
    ],
    &[186, 188, 271, 272, 275, 1055, 1057],
    &[600, 601],
    &[
        191, 341, 342, 351, 352, 585, 586, 587, 598, 1063, 1065, 1066, 1069, 1070, 1071, 1074,
        1075, 1077,
    ],
];

/// The lines whose first batch passes `batch_bytes`, which 0.2.3 gave the label of `max_rows` and
/// `max_bytes`.
const BATCH_BYTES_LINES: [usize; 3] = [293, 496, 994];

/// Rows, bytes and digest of the one batch of each call that adds up the qualification table or its
/// groups, by the rules that a sum of nothing is 0, as that of the group `"a\0"`, that a sum is never
/// None, and that `Float` has one zero. Plain Python made them from the caller's table; by the rules of
/// 0.2.3 it makes each recorded batch.
#[cfg(feature = "duckdb")]
type Batch = (i64, i64, &'static str);
#[cfg(feature = "duckdb")]
const SUMMED: &[(&[&str], Batch)] = &[
    (
        &["C17/all-null-forward"],
        (
            1,
            45,
            "sha256:2af4b00755d2d1a4159eaea720be47df813df986edca34611ed2c21d8ed4e405",
        ),
    ),
    (
        &["C17/bool-key-forward"],
        (
            3,
            102,
            "sha256:d2868c12b9822bb5ecf456bf4b6eb6cd7d454c5ce0c8c267454a93d778b18752",
        ),
    ),
    (
        &["C17/bool-key-reversed"],
        (
            3,
            102,
            "sha256:74d794593487c1ba233821a7441e0e80ddb85ef18b06ee4844b42e611c4d8538",
        ),
    ),
    (
        &["C17/filtered-overflow-forward"],
        (
            2,
            45,
            "sha256:890a9070814ac67852f42acb3c03e658a0788b0c8825f07ddf81b3e37b163468",
        ),
    ),
    (
        &["C17/float-key-forward"],
        (
            5,
            123,
            "sha256:53bd9af9a15b30b1f39bc2e827573b13f07c0eceede2d459216fbe8d15b6a34f",
        ),
    ),
    (
        &["C17/float-key-reversed"],
        (
            5,
            123,
            "sha256:fc9a96584b5990196f235659c29d0dc65e788e738b2091c47f4f7d36413b87f6",
        ),
    ),
    (
        &["C17/global-empty-forward"],
        (
            1,
            36,
            "sha256:68e6ee92c48013529b865abb86cafb1cc5abe5c372d7f273b2b6dce439f9e72a",
        ),
    ),
    (
        &["C17/global-forward", "C17/global-reversed"],
        (
            1,
            45,
            "sha256:1eee504614fc4ba4f4045883e6a1997702146003f8e92242ab5dcc31a336098e",
        ),
    ),
    (
        &["C17/keys-forward"],
        (
            10,
            469,
            "sha256:79f32a26ee14615300eda6d43abaf231b2dddf7140821a7e4e44e25a5ee3734c",
        ),
    ),
    (
        &["C17/keys-reversed"],
        (
            10,
            469,
            "sha256:a14920455f8b1b6fb0e1c62136e07b12c754a8709330ffb2ce086af629cf05c8",
        ),
    ),
    (
        &["C17/labels-forward"],
        (
            8,
            238,
            "sha256:ff85abf39d1905a7080b5abc33e1694ee206045cc5049c06d8e5125072a63e9a",
        ),
    ),
    (
        &["C17/labels-reversed"],
        (
            8,
            238,
            "sha256:ed0f0eeaa5d4f0bfd7868c1e2d51b6ee40e52436f3df3a7bdb994e1f997a908c",
        ),
    ),
    (
        &["C17/narrow-forward"],
        (
            3,
            69,
            "sha256:e5326b858b7008d8481ae2bc8db04d086dda425b84d4829309be4e8204cb8206",
        ),
    ),
    (
        &["C17/narrow-reversed"],
        (
            3,
            69,
            "sha256:c6f339623bb14e254b2e0ee7d213b1a66e1cd2623ef44e17d73d3c827e38828f",
        ),
    ),
    (
        &[
            "C17/sum-back-forward",
            "C17/sum-back-reversed",
            "C17/sum-max-forward",
            "C17/sum-max-reversed",
        ],
        (
            1,
            9,
            "sha256:3b871ba108fcc97ee85850b7d5aa8eefb99eb03e97f52cfc68b2a02cb7b041ab",
        ),
    ),
    (
        &["C17/sum-min-forward", "C17/sum-min-reversed"],
        (
            1,
            9,
            "sha256:c310b7525916fd43f101eac879756ee7e795fe55c206be586bfe196818a590c3",
        ),
    ),
    (
        &["C18/labels-forward", "C18/labels-reversed"],
        (
            2,
            44,
            "sha256:8073a0c986357be73a91e72168723eb00b41eea2fb1ba3dfb694e400eb4f3816",
        ),
    ),
    (
        &["C18/logic-forward"],
        (
            6,
            131,
            "sha256:3e441b159df3ac871c975a11dfa390f621b4f92fafa0c5bbe17f491a1c7c3aeb",
        ),
    ),
    (
        &["C18/logic-reversed"],
        (
            6,
            131,
            "sha256:f653c7b3d06247579065d93a4f5fb2f6f5ecf1859aafeefbf11d33f9700154e5",
        ),
    ),
    (
        &["C18/n-eq-literal-forward", "C18/n-eq-param-forward"],
        (
            2,
            45,
            "sha256:6f590b9642af65d651d704f3f88aa99c4b62f2124f7eb3cbacda55974272e76b",
        ),
    ),
    (
        &["C18/n-ge-literal-forward", "C18/n-ge-param-forward"],
        (
            3,
            66,
            "sha256:5f9eb01fb0f2eb7cabc6341cd1b7d6cfcade86451fbacbc33604dc4eb5c8d790",
        ),
    ),
    (
        &["C18/n-gt-literal-forward", "C18/n-gt-param-forward"],
        (
            1,
            24,
            "sha256:57ec07ef2cf6d3d2cd2c388690528e042e3b669ec0c3752b26cebcdea2d680ec",
        ),
    ),
    (
        &["C18/n-le-literal-forward", "C18/n-le-param-forward"],
        (
            7,
            152,
            "sha256:25568bbd0c0b197b71568bd88c44e2ca39d6d1c3f3884b8f58b7a2b43a9f1d85",
        ),
    ),
    (
        &["C18/n-lt-literal-forward", "C18/n-lt-param-forward"],
        (
            5,
            110,
            "sha256:43ca1ca33cd37da94054b63928188f6c52e9459182873f9c190e7ccd009dfe43",
        ),
    ),
    (
        &["C18/n-ne-literal-forward", "C18/n-ne-param-forward"],
        (
            6,
            131,
            "sha256:19e2e8f783a97ddce8f3bc78855e80b747233c7d2d3d689b1e92139487384234",
        ),
    ),
    (
        &["C18/note-gt-literal-forward"],
        (
            4,
            91,
            "sha256:f5b51c03272188049d6f464d9600c313b1ad5b54913c7e490e0fc191670ecc67",
        ),
    ),
    (
        &["C18/note-gt-literal-reversed"],
        (
            4,
            91,
            "sha256:e3c80746361cbbc69a01d6ea6f37da7910ae448207857b1c78e9599e5705fcf0",
        ),
    ),
    (
        &[
            "C18/total-ge-literal-forward",
            "C18/total-ge-param-forward",
            "C18/total-gt-literal-forward",
            "C18/total-gt-param-forward",
        ],
        (
            2,
            45,
            "sha256:70e0534793f7fe46de8788713144320d170bcf290b990157978e9bf034fe6e76",
        ),
    ),
    (
        &[
            "C18/total-le-literal-forward",
            "C18/total-le-param-forward",
            "C18/total-lt-literal-forward",
            "C18/total-lt-param-forward",
        ],
        (
            6,
            131,
            "sha256:83ef3691c411c5ceff0dfb5a45a5bf26464816dcb6360fffff181cf33226addb",
        ),
    ),
    (
        &["C18/total-ne-literal-forward", "C18/total-ne-param-forward"],
        (
            8,
            173,
            "sha256:a2ee9ecf66d01784ecdfa56e0286b928d269ca5c785dc734ebcf80896285e416",
        ),
    ),
    (
        &["C19/grouped-forward", "C19/grouped-reversed"],
        (
            5,
            109,
            "sha256:9c5dae269ba9611cdffbdf6c950ac1c503c4661a51b4c858974970e1a20433e8",
        ),
    ),
    (
        &["C19/labels-forward", "C19/labels-reversed"],
        (
            8,
            173,
            "sha256:75a936c8acedfc602ee31d3f1f5f8cbd2790fe6a30a267c4fdd46a2d5b1cec5d",
        ),
    ),
];

/// The SQL that an error of the engine quotes, by input: a sum stands in a COALESCE. The marks below it
/// are under the cast that fails.
#[cfg(feature = "duckdb")]
const QUOTED: &[(&[&str], &str)] = &[
    (
        &["C17/sum-over-forward", "C17/sum-under-forward"],
        "SELECT coalesce(CAST(sum(\"c1\") AS BIGINT), 0) AS \"total\" FROM temp.main...",
    ),
    (
        &["C17/sum-grouped-over-forward", "C17/cut-overflow-forward"],
        "SELECT \"c2\" AS \"note\", count(*) AS \"n\", coalesce(CAST(sum(\"c1\") AS BIGINT), 0) AS \"total\" FROM temp.main...",
    ),
];

/// The entry of a call in a table by inputs.
#[cfg(feature = "duckdb")]
fn of_call<T: Copy>(table: &[(&[&str], T)], input: &str) -> Option<T> {
    let of = |names: &&[&str]| {
        names
            .iter()
            .any(|name| input.ends_with(&format!("/{name}")))
    };
    (table.iter().find(|(names, _)| of(names))).map(|(_, entry)| *entry)
}

/// Without `big`, the lines that need a big table are left out (counted); with it, only they run.
fn duckdb_prepare(big: Option<std::path::PathBuf>) {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let _ = _duckdb::PYARROW_CHECK.set(|| None);
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let path = std::env::var("PIETTO_DUCKDB_VECTORS")
        .map_or_else(|_| fixtures.join("duckdb.vectors"), Into::into);
    let projects = projects::Projects::read();
    let spelled = recorded_orders::tree(&fixtures.join("projects"));
    let text = std::fs::read_to_string(&path).unwrap();
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let other = [CompiledValue::Str("x".to_owned())];
    // The limits that the oracle's attempts had.
    let frozen = DuckDBArrowResources {
        input_bytes: Value::Int((256 << 20).into()),
        memory_bytes: Value::Int((1 << 30).into()),
        threads: Value::Int(1.into()),
    };
    let mut queries = std::collections::BTreeMap::<String, Arc<_query::CompiledQuery>>::new();
    let mut tables = std::collections::BTreeMap::<String, Arc<dyn CallerTable>>::new();
    let (mut equal, mut skipped, mut differ) = (0, 0, Vec::new());
    let mut admitted = std::collections::BTreeMap::<String, usize>::new();
    let (refusal, expected) = match big {
        None => ("source_schema_mismatch", ADMITTED),
        Some(_) => ("capture_limit_exceeded", BIG_ADMITTED),
    };
    let mut splits = Vec::<(usize, String)>::new();
    #[cfg(feature = "duckdb")]
    let (mut run_equal, mut run_differ) = (0, Vec::<String>::new());
    #[cfg(feature = "duckdb")]
    let mut run_drivers = std::collections::BTreeMap::<&str, usize>::new();
    for (number, raw) in text.lines().enumerate() {
        let raw = if BATCH_BYTES_LINES.contains(&(number + 1)) {
            raw.replace("EXECUTION_RESOURCE_LIMIT", "LIMIT")
        } else {
            raw.to_owned()
        };
        let line = pyvalue::json_read::loads(&PyStr::from(raw.as_str()), &mut Default::default());
        let line = words::public(line.unwrap());
        let needs_big = items(get(&line, "inputs"))
            .iter()
            .any(|pair| matches!(&items(pair)[1], entry @ Json::Object(_) if has(entry, "big")));
        if needs_big != big.is_some() {
            skipped += 1;
            continue;
        }
        let input = string(get(&line, "input"));
        let mut access = Vec::new();
        for pair in items(get(&line, "inputs")) {
            let (name, entry) = (value(&items(pair)[0]), &items(pair)[1]);
            let table = if let Json::Array(parts) = entry {
                Value::Other {
                    type_name: string(&parts[1]),
                    repr: string(&parts[2]),
                }
            } else {
                let file = string(get(entry, "file"));
                let place = if has(entry, "big") {
                    big.as_ref().expect("a big table's line").join(&file)
                } else {
                    fixtures.join("duckdb").join(&file)
                };
                let nbytes = items(get(entry, "nbytes")).iter().map(int).collect();
                let table = tables
                    .entry(file)
                    .or_insert_with(|| Arc::new(read_table(&place, nbytes)))
                    .clone();
                Value::Table(ArrowTable(table))
            };
            access.push(Arc::new(DuckDBArrowInput { name, table }));
        }
        let query = queries.entry(input.clone()).or_insert_with(|| {
            let args = get(&line, "args");
            let arg = |key: &str| Value::Str(pystr(get(args, key)));
            let policy = if has(args, "literal_policy") {
                arg("literal_policy")
            } else {
                Value::Str(PyStr::from("preserve"))
            };
            // The harness's exec driver compiles with the input directory as the working directory.
            let project = projects.join(&input).file_name().unwrap();
            std::env::set_current_dir(spelled.join(project)).unwrap();
            _query::compile_query(
                &arg("project"),
                &arg("module"),
                &arg("kind"),
                &arg("name"),
                &arg("dialect"),
                &arg("emission_contract"),
                &policy,
                &supported,
            )
            .unwrap_or_else(|_| panic!("{input}: compile"))
        });
        let given: Vec<Value> = items(get(&line, "limits")).iter().map(value).collect();
        let limits = ExecutionLimits {
            batch_rows: given[0].clone(),
            batch_bytes: given[1].clone(),
            max_rows: given[2].clone(),
            max_bytes: given[3].clone(),
            seconds: given[4].clone(),
            second_run: Value::Bool(true),
        };
        let parameters = match value(get(&line, "parameters")) {
            Value::None => None,
            Value::Dict(pairs) => Some(pairs),
            other => panic!("parameters {other:?}"),
        };
        let compatible = matches!(get(&line, "compatible"), Json::Bool(true));
        let got = _duckdb::prepare(
            &query._template,
            &access,
            &limits,
            &value(get(&line, "isolation")),
            &value(get(&line, "values")),
            parameters.as_deref(),
            Some(&frozen),
            if compatible { &supported } else { &other },
        );
        let out = items(get(&line, "out"));
        let at = format!(
            "line {}: {input} call {}",
            number + 1,
            int(get(&line, "call"))
        );
        let same = match (string(&out[0]).as_str(), &got) {
            ("refused", Err(refusal)) => {
                let want: Vec<Option<String>> = (out[1..].iter())
                    .map(|v| (!matches!(v, Json::Null)).then(|| string(v)))
                    .collect();
                let got = fields(refusal);
                // 0.2.3 had one word for a source of another schema and for its values.
                let split = want[2].as_deref() == Some("source_schema_mismatch")
                    && got[2].as_deref().is_some_and(|word| SPLIT.contains(&word));
                if split && got != want {
                    splits.push((number + 1, got[2].clone().unwrap()));
                }
                got == want || split && got[..2] == want[..2] && got[3..] == want[3..]
            }
            ("attempt", Ok(attempt)) => {
                let arguments: Vec<String> = (items(&out[1]).iter())
                    .map(|a| format!("{:?}", value(a).py_value()))
                    .collect();
                let got_arguments: Vec<String> = attempt
                    ._arguments
                    .iter()
                    .map(|a| format!("{a:?}"))
                    .collect();
                let l = &attempt.limits;
                let counts = [l.batch_rows, l.batch_bytes, l.max_rows, l.max_bytes];
                let want = items(&out[2]);
                arguments == got_arguments
                    // shortcut (as `ExecutionLimits::verified`): a count past i64 saturates.
                    && (0..4).all(|k| {
                        let n: i128 = string(&want[k]).parse().unwrap();
                        counts[k] == i64::try_from(n).unwrap_or(if n < 0 { i64::MIN } else { i64::MAX })
                    })
                    && l.seconds.to_bits()
                        == pyvalue::float::fromhex(&pystr(&want[4])).unwrap().to_bits()
                    && without_float_zero(&attempt._sql) == expected_sql(string(&out[3]), projects.join(&input))
                    && {
                        let capture = attempt._capture.lock().unwrap();
                        let capture = capture.as_deref().unwrap();
                        captured(capture) == read_columns(&out[4], capture)
                            && names_what_it_reads(attempt, capture)
                    }
            }
            _ => false,
        };
        // Without the bundled engine an attempt opens as Python's does without the duckdb package.
        #[cfg(not(feature = "duckdb"))]
        if let Ok(attempt) = &got {
            let error = attempt.open().unwrap_err();
            // The first checkpoint comes before the driver (the grid's 5e-324 seconds).
            let refused = (error.name.as_str(), error.text.as_str());
            assert!(
                refused == ("ExecutionError", "EXECUTION_DEPENDENCY_MISSING")
                    || refused == ("TimeoutError", "EXECUTION_DEADLINE"),
                "{refused:?}"
            );
            let o = attempt.outcome();
            let ends = [o.source, o.transaction, o.delivery, o.cleanup];
            assert_eq!(
                ends,
                [
                    "INCOMPLETE",
                    "NOT_STARTED",
                    "FAILED",
                    "LOCAL_CLOSED_REMOTE_UNOBSERVED"
                ]
            );
        }
        #[cfg(feature = "duckdb")]
        if same && has(&line, "runs") {
            let runs = get(&line, "runs");
            // A handle run of a line whose attempt runs show a pietto-drivers difference shows it
            // too (the handle reads the same attempt).
            let mut line_drivers: Option<&str> = None;
            let batch = of_call(SUMMED, &input);
            let quoted = of_call(QUOTED, &input);
            let exact = batch.is_some() || quoted.is_some();
            for name in runs::NAMES.iter().filter(|name| has(runs, name)) {
                let run = get(runs, name);
                let attempt = _duckdb::prepare(
                    &query._template,
                    &access,
                    &limits,
                    &value(get(&line, "isolation")),
                    &value(get(&line, "values")),
                    parameters.as_deref(),
                    Some(&frozen),
                    &supported,
                )
                .unwrap();
                let zeros = attempt._sql.contains(" + 0e0");
                let sums = runs::sums(&attempt._sql);
                let run = &runs::now(run, &sums, batch, quoted);
                match runs::scenario(attempt, name, if batch.is_some() { &[] } else { &sums }) {
                    got if &got == run => run_equal += 1,
                    got => match runs::allowed(run, &got, (name, exact), zeros, line_drivers) {
                        Some(class) => {
                            *run_drivers.entry(class).or_insert(0) += 1;
                            line_drivers = Some(class).filter(|class| *class != "zero");
                        }
                        None => run_differ.push(format!("{at} {name}: want {run:?}, got {got:?}")),
                    },
                }
            }
        }
        let word = matches!(&out[3], Json::Str(s) if s.as_str() == Some(refusal));
        if same {
            equal += 1;
        } else if word && got.is_ok() {
            let (_, name) = input.split_once("/inputs/").expect("a corpus input");
            *admitted.entry(name.to_owned()).or_insert(0) += 1;
        } else {
            let shown = match &got {
                // Opening without the bundled engine can already have consumed the capture.
                Ok(a) => format!(
                    "attempt {} {:?}",
                    a._sql,
                    a._capture.lock().unwrap().as_deref().map(captured)
                ),
                Err(f) => format!("refused {:?}", fields(f)),
            };
            differ.push(format!(
                "{at}: want {:?}, got {}",
                out,
                &shown[..shown.len().min(600)]
            ));
        }
    }
    eprintln!(
        "duckdb prepare: {equal} equal, {skipped} left out (big tables: {}), {} differ",
        big.is_none(),
        differ.len()
    );
    for d in differ.iter().take(20) {
        eprintln!("{d}");
    }
    #[cfg(feature = "duckdb")]
    {
        eprintln!(
            "duckdb attempt runs: {run_equal} equal, {run_drivers:?} pietto-drivers, {} differ",
            run_differ.len()
        );
        for d in run_differ.iter().take(20) {
            eprintln!("{}", &d[..d.len().min(1500)]);
        }
        assert!(run_differ.is_empty());
    }
    assert!(equal > 0, "no line ran");
    assert!(differ.is_empty());
    let admitted: Vec<(&str, usize)> = admitted.iter().map(|(k, n)| (k.as_str(), *n)).collect();
    assert_eq!(admitted, expected);
    if big.is_none() {
        let of = |word: &str| -> Vec<usize> {
            (splits.iter().filter(|(_, got)| got == word))
                .map(|(line, _)| *line)
                .collect()
        };
        assert_eq!(SPLIT.map(of), SPLIT_LINES);
    }
}

/// The attempt's session half (`dump_duckdb.py`'s `scenario`) over the bundled engine.
#[cfg(feature = "duckdb")]
mod runs {
    use super::{Json, PyStr, RecordBatch, Sha256, get, items, string};
    use pietto_exec::_project::project_execution::ExecutionFailure;
    use pietto_execution::execution::_duckdb::DuckDBAttempt;
    use pietto_execution::execution::_errors::{ExecutionError, Failure, Raised};
    use pietto_execution::execution::_handle::{self, Outcome};
    use sha2::Digest;

    pub const NAMES: &[&str] = &[
        "next",
        "read",
        "cancel_first",
        "close_first",
        "twice",
        "exit",
        "cancel_open",
        "handle",
        "handle_cancel",
        "handle_exit",
    ];

    fn text(s: &str) -> Json {
        Json::Str(PyStr::from(s))
    }

    fn int(n: i64) -> Json {
        Json::Int(pyvalue::PyInt::from(n))
    }

    fn failure(f: Option<&ExecutionFailure>) -> Json {
        match f {
            None => Json::Null,
            Some(ExecutionFailure::ExecutionFailureBase(f)) => Json::Array(vec![
                text(&f.phase),
                text(&f.kind),
                f.sqlstate.as_deref().map_or(Json::Null, text),
            ]),
            Some(other) => panic!("{other:?}"),
        }
    }

    fn outcome(a: &DuckDBAttempt) -> Json {
        let o = a.outcome();
        let deadline = a.state.lock().unwrap().deadline_expired;
        Json::Array(vec![
            text(&o.source),
            text(&o.transaction),
            text(&o.delivery),
            text(&o.cleanup),
            int(o.rows),
            int(o.batches),
            int(o.bytes),
            failure(o.primary.as_ref()),
            Json::Array(
                o.cleanup_failures
                    .iter()
                    .map(|c| failure(Some(c)))
                    .collect(),
            ),
            Json::Bool(o.cancel_requested),
            Json::Bool(o.cancel_sent),
            Json::Bool(o.cancel_observed),
            Json::Bool(deadline),
        ])
    }

    /// The columns of `sql` that are a sum, which 0.2.3 called nullable.
    pub fn sums(sql: &str) -> Vec<String> {
        let list = sql.strip_prefix("SELECT ").unwrap_or(sql);
        let (mut depth, mut items) = (0, vec![String::new()]);
        for c in list[..list.find(" FROM ").unwrap_or(list.len())].chars() {
            depth += i32::from(c == '(') - i32::from(c == ')');
            match items.last_mut() {
                Some(item) if c != ',' || depth > 0 => item.push(c),
                _ => items.push(String::new()),
            }
        }
        let of = ["CAST(sum(", "coalesce(CAST(sum("];
        (items.iter().map(|item| item.trim_start()))
            .filter(|item| of.iter().any(|call| item.starts_with(call)))
            .filter_map(|item| {
                Some(
                    item.rsplit_once(" AS \"")?
                        .1
                        .trim_end_matches('"')
                        .to_owned(),
                )
            })
            .collect()
    }

    /// The recorded `run` as it is now that a sum is never None: its columns are not nullable, `batch`
    /// is what it delivers where it delivered one, and an error has the line `quoted`.
    pub fn now(
        run: &Json,
        sums: &[String],
        batch: Option<super::Batch>,
        quoted: Option<&str>,
    ) -> Json {
        let step = |step: &Json| {
            let mut parts = items(step).to_vec();
            let label = (string(&parts[0]), string(&parts[1]));
            match ((label.0.as_str(), label.1.as_str()), batch) {
                (("schema", "ok"), _) => {
                    let field = |field: &Json| {
                        let mut field = items(field).to_vec();
                        if sums.contains(&string(&field[0])) {
                            assert_eq!(field[2], Json::Bool(true));
                            field[2] = Json::Bool(false);
                        }
                        Json::Array(field)
                    };
                    parts[2] = Json::Array(items(&parts[2]).iter().map(field).collect());
                }
                (("next" | "read", "ok"), Some((rows, ..))) => {
                    let mut shown = items(&parts[2]).to_vec();
                    let old = super::int(&shown[1]);
                    for part in &mut shown {
                        if let Json::Str(text) = part {
                            let text = text.as_str().unwrap();
                            let count = |rows| format!("num_rows={rows}");
                            *part = self::text(&text.replace(&count(old), &count(rows)));
                        }
                    }
                    shown[1] = int(rows);
                    parts[2] = Json::Array(shown);
                }
                ((_, "raised"), _) if quoted.is_some() && parts.len() == 5 => {
                    let message = string(&parts[4]);
                    let (error, _) = message.split_once("LINE 1: ").expect("the quoted SQL");
                    let sql = quoted.unwrap();
                    let cast = "CAST(sum(\"c1\") AS BIGINT)";
                    let marks = " ".repeat("LINE 1: ".len() + sql.find(cast).expect("the cast"));
                    let marks = marks + &"^".repeat(cast.len());
                    parts[4] = text(&format!("{error}LINE 1: {sql}\n{marks}"));
                }
                _ => {}
            }
            Json::Array(parts)
        };
        let steps = (items(get(run, "steps")).iter())
            .map(|counted| {
                let pair = items(counted);
                Json::Array(vec![pair[0].clone(), step(&pair[1])])
            })
            .collect();
        let mut outcome = items(get(run, "outcome")).to_vec();
        // An attempt's rows and bytes are fields 4 and 6, a handle's 7 and 9.
        let rows = if outcome.len() == 13 { 4 } else { 7 };
        let mut content = get(run, "content").clone();
        if let Some((new, bytes, digest)) = batch {
            if outcome[rows] != int(0) {
                (outcome[rows], outcome[rows + 2]) = (int(new), int(bytes));
            }
            if content != Content(Sha256::new(), Vec::new()).shown() {
                content = text(digest);
            }
        }
        keys(content, Json::Array(outcome), Json::Array(steps))
    }

    /// The dump's `Content`: a digest of every delivered batch in order. The columns of the second part
    /// are nullable in it, as 0.2.3 called them.
    struct Content(Sha256, Vec<String>);

    impl Content {
        fn text(&mut self, value: &str) {
            self.0.update((value.len() as u64).to_le_bytes());
            self.0.update(value.as_bytes());
        }
        fn add(&mut self, batch: &RecordBatch) {
            self.0.update(b"B");
            for f in batch.schema().fields() {
                self.0.update(b"F");
                self.text(f.name());
                self.text(&super::arrow_name(f.data_type()));
                let was = self.1.contains(f.name());
                assert!(!was || !f.is_nullable(), "a sum is never None: {f:?}");
                self.0
                    .update(if was || f.is_nullable() { b"1" } else { b"0" });
            }
            for c in batch.columns() {
                self.0.update(b"C");
                for item in super::cells(c.as_ref()) {
                    match item {
                        None => self.0.update(b"N"),
                        Some(Json::Bool(b)) => {
                            self.0.update(b"V");
                            self.text(if b { "1" } else { "0" });
                        }
                        Some(Json::Str(value)) => {
                            self.0.update(b"V");
                            self.text(value.as_str().unwrap());
                        }
                        Some(other) => panic!("item {other:?}"),
                    }
                }
            }
        }
        fn shown(self) -> Json {
            let hex: String = (self.0.finalize().iter())
                .map(|b| format!("{b:02x}"))
                .collect();
            text(&format!("sha256:{hex}"))
        }
    }

    struct Steps(Vec<Json>, Content);

    impl Steps {
        fn ok(&mut self, label: &str, value: Json) -> bool {
            self.0
                .push(Json::Array(vec![text(label), text("ok"), value]));
            true
        }
        fn stop(&mut self, label: &str) -> bool {
            self.0.push(Json::Array(vec![text(label), text("stop")]));
            false
        }
        fn raised(&mut self, label: &str, e: &Raised) -> bool {
            self.0.push(Json::Array(vec![
                text(label),
                text("raised"),
                text(&e.module),
                text(&e.name),
                text(&e.text),
            ]));
            false
        }
        fn open(&mut self, a: &DuckDBAttempt) -> bool {
            match a.open() {
                Ok(()) => self.ok("open", Json::Null),
                Err(e) => self.raised("open", &e),
            }
        }
        fn next(&mut self, a: &DuckDBAttempt) -> bool {
            match a.__next__() {
                Ok(None) => self.stop("next"),
                Ok(Some(b)) => {
                    self.1.add(b.batch());
                    let rows = int(b.batch().num_rows() as i64);
                    self.ok("next", Json::Array(vec![text("batch"), rows]))
                }
                Err(e) => self.raised("next", &e),
            }
        }
        fn read(&mut self, a: &DuckDBAttempt) -> bool {
            match a._read() {
                Ok(None) => self.stop("read"),
                Ok(Some(b)) => self.ok(
                    "read",
                    Json::Array(vec![text("batch"), int(b.num_rows() as i64)]),
                ),
                Err(e) => self.raised("read", &e),
            }
        }
        fn cancel(&mut self, a: &DuckDBAttempt) -> bool {
            let r = a.cancel(false);
            let pair = |k: &str, v: bool| Json::Array(vec![text(k), Json::Bool(v)]);
            self.ok(
                "cancel",
                Json::Array(vec![
                    pair("late", r.late),
                    pair("observed", r.observed),
                    pair("requested", r.requested),
                    pair("sent", r.sent),
                ]),
            )
        }
        fn close(&mut self, a: &DuckDBAttempt) -> bool {
            a.close();
            self.ok("close", Json::Null)
        }
    }

    fn expanded(run: &Json) -> Vec<Json> {
        (items(get(run, "steps")).iter())
            .flat_map(|counted| {
                let pair = items(counted);
                let n = usize::try_from(super::int(&pair[0])).unwrap();
                std::iter::repeat_n(pair[1].clone(), n)
            })
            .collect()
    }

    /// How the run `name` may differ from `want`, or `None`. One that a table of this file states
    /// (`exact`) has no other form. `read` shows its counts alone, `next` and the handle the values too.
    pub fn allowed(
        want: &Json,
        got: &Json,
        (name, exact): (&str, bool),
        zeros: bool,
        line_drivers: Option<&'static str>,
    ) -> Option<&'static str> {
        if exact {
            return None;
        }
        drivers(want, got)
            .or_else(|| (zeros && same_but_content(want, got)).then_some("zero"))
            .or(line_drivers.filter(|_| name.starts_with("handle")))
    }

    /// The recorded runs of a call that `SUMMED` states: another value in a batch of two parts, and a
    /// handle with another flag after it, are what `pietto-drivers`' differences would let pass.
    #[test]
    fn a_stated_call_has_no_other_run() {
        let vectors = include_str!("fixtures/duckdb.vectors");
        let input = "C19/grouped-forward";
        let line = (vectors.lines())
            .find(|line| line.contains(&format!("/{input}\"")))
            .expect("the call");
        let line = pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).unwrap();
        let batch = super::of_call(super::SUMMED, &format!("/{input}"));
        let sums = ["total".to_owned()];
        let of = |name| now(get(get(&line, "runs"), name), &sums, batch, None);
        let (next, handle) = (of("next"), of("handle"));

        let part = |rows| {
            let step = vec![text("batch"), int(rows)];
            let step = Json::Array(vec![text("next"), text("ok"), Json::Array(step)]);
            Json::Array(vec![int(1), step])
        };
        let steps = (items(get(&next, "steps")).iter())
            .flat_map(|step| match *step == part(5) {
                true => vec![part(2), part(3)],
                false => vec![step.clone()],
            })
            .collect();
        let mut outcome = items(get(&next, "outcome")).to_vec();
        outcome[5] = int(2);
        let split = keys(text("sha256:"), Json::Array(outcome), Json::Array(steps));
        let old = get(get(&line, "runs"), "handle").clone();
        for (want, got, name) in [(&next, &split, "next"), (&handle, &old, "handle")] {
            assert_ne!(want, got);
            let class = |exact| allowed(want, got, (name, exact), false, Some("batches"));
            assert_eq!(
                (class(false), class(true)),
                (Some("batches"), None),
                "{name}"
            );
        }
    }

    /// pietto-drivers' known duckdb differences (its lane's, not this crate's), or `None`:
    /// `"batches"`, the package delivers a streaming JOIN's result in the engine's chunks, here in
    /// `batch_rows` rows (other batch sizes, the same rows; the other steps and the outcome but
    /// its batch and byte counts equal); `"error_at_read"`,
    /// the package's `to_arrow_reader` returns and the first read raises the error as `OSError`,
    /// here `to_arrow_reader` raises it with its engine class (the same text).
    pub fn drivers(want: &Json, got: &Json) -> Option<&'static str> {
        let (want_steps, got_steps) = (expanded(want), expanded(got));
        let read = |step: &Json| {
            let step = items(step);
            (["read", "next"].contains(&string(&step[0]).as_str()) && string(&step[1]) == "ok")
                .then(|| super::int(&items(&step[2])[1]))
        };
        let others = |steps: &[Json]| -> Vec<Json> {
            steps
                .iter()
                .filter(|s| read(s).is_none())
                .cloned()
                .collect()
        };
        let sizes = |steps: &[Json]| -> Vec<i64> { steps.iter().filter_map(read).collect() };
        let (want_sizes, got_sizes) = (sizes(&want_steps), sizes(&got_steps));
        // The outcome without its row, batch and byte counts (fields 4 to 6).
        let counted = |run: &Json| -> Vec<Json> {
            let mut o = items(get(run, "outcome")).to_vec();
            o.drain(4..7);
            o
        };
        // The same rows, or a run a delivery refusal ended (EXECUTION_RESOURCE_LIMIT reached at
        // another batch boundary).
        let refused = |run: &Json| match &items(get(run, "outcome"))[7] {
            Json::Array(primary) => string(&primary[0]) == "delivery",
            _ => false,
        };
        if want_sizes != got_sizes
            && (want_sizes.iter().sum::<i64>() == got_sizes.iter().sum::<i64>()
                || (refused(want) && refused(got)))
            && counted(want) == counted(got)
            && others(&want_steps) == others(&got_steps)
        {
            return Some("batches");
        }
        let raised = |steps: &[Json]| {
            steps.iter().find_map(|step| {
                let step = items(step);
                (string(&step[1]) == "raised")
                    .then(|| (string(&step[0]), string(&step[2]), string(&step[4])))
            })
        };
        match (raised(&want_steps), raised(&got_steps)) {
            (Some((label, module, text)), Some((at, class_module, same)))
                if label != "open"
                    && module == "builtins"
                    && at == "open"
                    && class_module == "_duckdb"
                    && text == same =>
            {
                Some("error_at_read")
            }
            _ => None,
        }
    }

    /// Whether two runs differ at most in the values they delivered.
    pub fn same_but_content(want: &Json, got: &Json) -> bool {
        ["outcome", "steps"]
            .iter()
            .all(|key| get(want, key) == get(got, key))
    }

    fn fields(schema: &arrow_schema::Schema) -> Json {
        Json::Array(
            (schema.fields().iter())
                .map(|f| {
                    Json::Array(vec![
                        text(f.name()),
                        text(&super::arrow_name(f.data_type())),
                        Json::Bool(f.is_nullable()),
                    ])
                })
                .collect(),
        )
    }

    fn opt(value: Option<&str>) -> Json {
        value.map_or(Json::Null, text)
    }

    fn failure_of(f: &Failure) -> Json {
        Json::Array(vec![
            text(&f.code),
            text(&f.category),
            opt(f.detail.as_deref()),
            opt(f.phase.as_deref()),
            opt(f.sqlstate.as_deref()),
            opt(f.cause.as_deref()),
        ])
    }

    /// The dump's `public`: the Outcome's fields but its attempt id.
    fn public(o: &Outcome) -> Json {
        let b = Json::Bool;
        Json::Array(vec![
            text(&o.route),
            text(&o.end),
            text(&o.source),
            text(&o.transaction),
            text(&o.delivery),
            text(&o.cleanup),
            text(&o.remote_source_use_end),
            int(o.rows),
            int(o.batches),
            int(o.bytes),
            b(o.deadline_expired),
            b(o.cancel_requested),
            b(o.cancel_sent),
            b(o.cancel_observed),
            o.primary.as_ref().map_or(Json::Null, failure_of),
            Json::Array(o.cleanup_failures.iter().map(failure_of).collect()),
            text(&o.premise_compliance),
            text(&o.native_definition_lifetime_exclusion),
        ])
    }

    fn counted(steps: Vec<Json>) -> Json {
        // Consecutive equal steps as one [count, step], as the dump writes them.
        let mut out: Vec<(i64, Json)> = Vec::new();
        for step in steps {
            match out.last_mut() {
                Some((count, last)) if *last == step => *count += 1,
                _ => out.push((1, step)),
            }
        }
        Json::Array(
            out.into_iter()
                .map(|(n, step)| Json::Array(vec![int(n), step]))
                .collect(),
        )
    }

    fn keyed(outcome: Json, s: Steps) -> Json {
        keys(s.1.shown(), outcome, counted(s.0))
    }

    fn keys(content: Json, outcome: Json, steps: Json) -> Json {
        let key = |k: &str| pyvalue::json::Key::Str(PyStr::from(k));
        Json::Object(vec![
            (key("content"), content),
            (key("outcome"), outcome),
            (key("steps"), steps),
        ])
    }

    /// The dump's `handled`: the attempt read through its ResultHandle.
    pub fn handled(a: DuckDBAttempt, name: &str, sums: &[String]) -> Json {
        let handle = _handle::_handle(std::sync::Arc::new(a), "duckdb_arrow");
        let attempt = handle.attempt();
        let mut s = Steps(Vec::new(), Content(Sha256::new(), sums.to_vec()));
        let raised = |s: &mut Steps, label: &str, e: &ExecutionError| {
            let (class, failure, owner, outcome) = match e {
                ExecutionError::AttemptFailed(e) => {
                    ("AttemptFailed", &e.failure, &e.attempt, &e.outcome)
                }
                ExecutionError::HandleMisuse(e) => {
                    ("HandleMisuse", &e.failure, &e.attempt, &e.outcome)
                }
                other => panic!("{other:?}"),
            };
            s.0.push(Json::Array(vec![
                text(label),
                text("raised"),
                text("pietto.execution._errors"),
                text(class),
                text(&failure.__str__().unwrap()),
                failure_of(failure),
                Json::Bool(owner.as_deref() == Some(attempt.as_str())),
                outcome.as_deref().map_or(Json::Null, public),
            ]));
            false
        };
        let shown = |h: &_handle::ResultHandle| text(&h.__repr__().replace(&attempt, "<attempt>"));
        let next = |s: &mut Steps| match handle.__next__() {
            Ok(None) => s.stop("next"),
            Ok(Some(batch)) => {
                s.1.add(&batch.__arrow_c_array__().unwrap());
                let mut got = vec![text(&batch.__repr__()), int(batch.num_rows())];
                batch.close();
                got.push(text(&batch.__repr__()));
                got.push(match batch.__arrow_c_array__() {
                    Ok(_) => Json::Null,
                    Err(e) => failure_of(&e.failure),
                });
                s.ok("next", Json::Array(got))
            }
            Err(e) => raised(s, "next", &e),
        };
        s.ok("repr", shown(&handle));
        match handle.__arrow_c_schema__() {
            Ok(schema) => s.ok("schema", fields(&schema)),
            Err(e) => raised(&mut s, "schema", &ExecutionError::HandleMisuse(e.into())),
        };
        let entered = match handle.__enter__() {
            Ok(_) => s.ok("enter", Json::Null),
            Err(e) => raised(&mut s, "enter", &e),
        };
        if entered {
            let mut first = true;
            while next(&mut s) {
                if first && name == "handle_cancel" {
                    handle.cancel();
                    s.ok("cancel", Json::Null);
                }
                if first && name == "handle_exit" {
                    let exited = handle.__exit__(Some(("ValueError", true)));
                    s.ok("exit", Json::Bool(exited));
                }
                first = false;
            }
            let exited = handle.__exit__(None);
            s.ok("exit", Json::Bool(exited));
        }
        s.ok("closed", Json::Bool(handle.closed()));
        s.ok("repr", shown(&handle));
        next(&mut s);
        keyed(public(&handle.outcome()), s)
    }

    /// `{"outcome", "steps"}` as the dump writes them (keys sorted).
    pub fn scenario(a: DuckDBAttempt, name: &str, sums: &[String]) -> Json {
        if name.starts_with("handle") {
            return handled(a, name, sums);
        }
        let mut s = Steps(Vec::new(), Content(Sha256::new(), sums.to_vec()));
        match name {
            "next" => {
                if s.open(&a) {
                    while s.next(&a) {}
                }
            }
            "read" => {
                if s.open(&a) {
                    while s.read(&a) {}
                }
                s.close(&a);
            }
            "cancel_first" => {
                s.cancel(&a);
                s.open(&a);
            }
            "close_first" => {
                s.close(&a);
                s.open(&a);
                s.next(&a);
            }
            "twice" => {
                s.open(&a);
                s.open(&a);
            }
            "exit" => {
                s.open(&a);
                let exited = a.__exit__(Some("ValueError"));
                s.ok("exit", Json::Bool(exited));
                s.next(&a);
            }
            "cancel_open" => {
                s.open(&a);
                s.cancel(&a);
                s.next(&a);
                s.cancel(&a);
            }
            other => panic!("scenario {other}"),
        }
        keyed(outcome(&a), s)
    }
}
