//! `tests/test_execution_adbc.py` (base `c32efdd`): the qualified `postgres_adbc` carriers of the
//! seven-type artifact (`_pietto_execution_rows_cases.seven_artifact`, dumped as
//! `seven/postgres`) decode exactly, and any damaged value or column description is refused.
use pietto_exec::_project::project_execution_reader::{
    AdbcColumnMeta, NativeMeta, bind_native_output, decode_native_rows,
};
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime, DecimalValue};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_arrow_result::Value;
use pietto_results::_project::project_result_output::prepare_output;
use pyvalue::json::Value as Json;
use pyvalue::{PyInt, PyStr};

use crate::forge::{artifact, emission};
use crate::forge_l5fp_exec2::common::{arr, document, get, s};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `adbc_metadata()`: the pinned driver names every column's type; numeric alone also keeps its
/// deprecated `ADBC:postgresql:typname`.
fn adbc_metadata() -> Vec<NativeMeta> {
    let names = [
        "occurred_at",
        "maybe_time",
        "key_value",
        "maybe_key",
        "number",
        "flag",
        "ratio",
        "label",
        "amount",
    ];
    let types = [
        "timestamp[us]",
        "timestamp[us]",
        "extension<arrow.uuid>",
        "extension<arrow.uuid>",
        "int32",
        "bool",
        "double",
        "string",
        "extension<arrow.opaque[storage_type=string, type_name=numeric, vendor_name=PostgreSQL]>",
    ];
    let typnames = [
        "timestamp",
        "timestamp",
        "uuid",
        "uuid",
        "int4",
        "bool",
        "float8",
        "text",
        "numeric",
    ];
    (0..9)
        .map(|i| {
            let mut metadata = vec![(hex(b"POSTGRESQL:type"), hex(typnames[i].as_bytes()))];
            if typnames[i] == "numeric" {
                metadata.push((hex(b"ADBC:postgresql:typname"), hex(b"numeric")));
            }
            NativeMeta::Adbc(AdbcColumnMeta {
                ordinal: i as i64,
                name: names[i].to_owned(),
                r#type: types[i].to_owned(),
                metadata,
                nullable: Some(true),
            })
        })
        .collect()
}

/// One tagged cell of the dumped `seven_rows("postgres")[0]`.
fn cell(value: &Json) -> Value {
    let items = arr(value);
    let int = |v: &Json| match v {
        Json::Int(i) => i.decimal_unlimited().parse::<u32>().expect("small"),
        other => panic!("{other:?}"),
    };
    match s(&items[0]).as_str() {
        "none" => Value::None,
        "bool" => Value::Bool(matches!(items[1], Json::Bool(true))),
        "int" => Value::Int(PyInt::from(s(&items[1]).parse::<i64>().expect("int"))),
        "float" => {
            assert_eq!(s(&items[1]), "-0x0.0p+0", "the fixture's one float");
            Value::Float(-0.0)
        }
        "uuid" => Value::Uuid(u128::from_str_radix(&s(&items[1]), 16).expect("hex")),
        "decimal" => decimal(&s(&items[1])),
        "datetime" => {
            let p: Vec<u32> = arr(&items[1]).iter().map(int).collect();
            Value::Datetime {
                value: Datetime {
                    date: Date {
                        year: p[0] as i32,
                        month: p[1],
                        day: p[2],
                    },
                    hour: p[3],
                    minute: p[4],
                    second: p[5],
                    microsecond: p[6],
                    utcoffset: None,
                },
                fold: 0,
            }
        }
        other => panic!("tag {other}"),
    }
}

fn decimal(text: &str) -> Value {
    let Ok(pyvalue::decimal::DecimalValue::Finite(d)) =
        pyvalue::decimal::DecimalValue::parse(&PyStr::from(text))
    else {
        panic!("a finite decimal")
    };
    Value::Decimal(DecimalValue::Finite(d))
}

fn debug<T: std::fmt::Debug>(value: &T) -> String {
    format!("{value:?}")
}

/// tests/test_execution_adbc.py::test_qualified_adbc_carriers_and_coordinated_damage
///
/// The last case edits the shared scalar meaning entry in place
/// (`object.__setattr__(entry, "law", wrong)`): `type-enforced: Arc<ScalarMeaningBundle>`
/// (`ScalarMeaningEntry` has no Cell/RefCell/Mutex/atomic field; class I, lead 09:18Z).
#[test]
fn test_qualified_adbc_carriers_and_coordinated_damage() {
    let doc = document();
    let item = get(&doc, "seven/postgres");
    let outcome = emission(
        &s(get(item, "source")),
        &s(get(item, "contract")),
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let output = prepare_output(&artifact(&outcome).held(), None).expect("output");
    let meta = adbc_metadata();
    let original: Vec<Value> = arr(get(item, "row")).iter().map(cell).collect();
    // `raw[8] = str(original[8])`: the dumped decimal's own text.
    let amount = s(&arr(&arr(get(item, "row"))[8])[1]);
    let mut raw = original.clone();
    raw[8] = Value::Str(PyStr::from(amount.as_str()));
    let (_, values) = decode_native_rows(
        &output,
        "postgres_adbc",
        Some(&meta),
        std::slice::from_ref(&raw),
    )
    .expect("honest");
    assert_eq!(debug(&values), debug(&vec![original.clone()]));
    let Value::Uuid(identifier) = original[2] else {
        panic!("a UUID")
    };
    let str_value = |text: &str| Value::Str(PyStr::from(text));
    for (index, value) in [
        (2, Value::Bytes(b"short".to_vec())),
        (2, Value::Bytes(identifier.to_be_bytes().to_vec())),
        (2, str_value("00112233445566778899aabbccddeeff")),
        (8, str_value("NaN")),
        (8, str_value("1e100")),
        (8, str_value("1.00001")),
        (6, Value::Float(f64::INFINITY)),
        (4, Value::Bool(true)),
    ] {
        let mut damaged = raw.clone();
        damaged[index] = value;
        assert_py_err!(
            decode_native_rows(
                &output,
                "postgres_adbc",
                Some(&meta),
                &[raw.clone(), damaged]
            ),
            ["ResultError"]
        );
    }
    // A number that the column holds and its declaration does not admit is the data's fault, as on
    // the other routes; the driver writes the first three. A text that is no number is not.
    // The driver writes zeros for a number of 131,072 digits or more: never the value 0.
    let long = "1".repeat(257);
    let zeros = format!("{}.{}", "0".repeat(131_069), "0".repeat(16_383));
    let tiny = format!("0.{}1", "0".repeat(500));
    let columns = bind_native_output(&output, "postgres_adbc", Some(&meta)).expect("bound");
    let number = columns.fields[8].field().label.as_str();
    for (value, label) in [
        ("nan", "^VALUE_DOMAIN$"),
        ("inf", "^VALUE_DOMAIN$"),
        ("-inf", "^VALUE_DOMAIN$"),
        (&*long, "^VALUE_DOMAIN$"),
        (&*zeros, "^VALUE_DOMAIN$"),
        (&*tiny, "^VALUE_DOMAIN$"),
        ("1e100", "^EXECUTION_CARRIER$"),
    ] {
        let mut damaged = raw.clone();
        damaged[8] = str_value(value);
        let result = decode_native_rows(&output, "postgres_adbc", Some(&meta), &[damaged]);
        if let Err(pietto_results::_project::project_result_contract::Raise::Result(error)) =
            &result
        {
            assert_eq!(error.column.as_deref(), Some(number), "{label}");
        }
        assert_py_err!(result, ["ResultError"], label);
    }

    // A value outside its column's domain names the column.
    let mut damaged = raw.clone();
    damaged[6] = Value::Float(f64::INFINITY);
    let result = decode_native_rows(&output, "postgres_adbc", Some(&meta), &[damaged]);
    let Err(pietto_results::_project::project_result_contract::Raise::Result(error)) = result
    else {
        panic!("an infinite value was admitted")
    };
    let label = columns.fields[6].field().label.as_str();
    assert_eq!(error.column.as_deref(), Some(label));
    // The declaration judges the number, not the length of its text: these zeros change nothing.
    let mut padded = raw.clone();
    padded[8] = Value::Str(PyStr::from(format!("{amount}{}", "0".repeat(300)).as_str()));
    assert!(amount.contains('.'), "{amount}");
    let read = decode_native_rows(&output, "postgres_adbc", Some(&meta), &[padded]);
    assert_eq!(read.expect("a number of its domain").1.len(), 1);
    type Edit = Box<dyn Fn(&mut AdbcColumnMeta)>;
    let typed = |t: &'static str| -> Edit { Box::new(move |m| m.r#type = t.to_owned()) };
    let metadata = |pairs: &'static [(&'static [u8], &'static [u8])]| -> Edit {
        Box::new(move |m| m.metadata = pairs.iter().map(|(k, v)| (hex(k), hex(v))).collect())
    };
    for (index, edit) in [
        (2, typed("binary")),
        (
            2,
            typed(
                "extension<arrow.opaque[storage_type=binary, type_name=uuid, vendor_name=PostgreSQL]>",
            ),
        ),
        (2, metadata(&[])),
        (2, metadata(&[(b"ADBC:postgresql:typname", b"uuid")])),
        (8, metadata(&[(b"ADBC:postgresql:typname", b"numeric")])),
        (8, typed("string")),
        (4, typed("int64")),
        (0, typed("timestamp[us, tz=UTC]")),
        (1, Box::new(|m: &mut AdbcColumnMeta| m.ordinal = 0) as Edit),
    ] {
        let mut damaged = meta.clone();
        let NativeMeta::Adbc(column) = &mut damaged[index] else {
            unreachable!()
        };
        edit(column);
        assert_py_err!(
            bind_native_output(&output, "postgres_adbc", Some(&damaged)),
            ["ResultError"]
        );
    }
    assert_py_err!(
        bind_native_output(&output, "mysql_rows", Some(&meta)),
        ["ResultError"]
    );
}
