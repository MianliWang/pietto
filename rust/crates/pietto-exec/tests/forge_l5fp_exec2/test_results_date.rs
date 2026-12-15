//! `tests/test_results_date.py` (base `c32efdd`): a derived and a source Date result field bind
//! the exact civil carrier (`date32[day]`, the year 1000-9999 range) and refuse every other value
//! or native column description.
//!
//! `ARROW_DEPENDENCY_MISSING` has no Rust counterpart (arrow-rs is linked; pietto-results'
//! `test_results_timestamp_uuid` port records the same), and the contract export with its test
//! helper `verify_bound_export` is pietto-results' contract-export witness: neither is a refusal
//! of these rows.
use std::sync::Arc;

use arrow_schema::DataType;
use pietto_exec::_project::project_execution_reader::{
    AdbcColumnMeta, MySQLColumnMeta, NativeMeta, PgColumnMeta, check_native_column,
};
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_arrow_result::{_arrow_type, _value, Value};
use pietto_results::_project::project_result_binding::{
    Bound, Observed, ProducerObservation, ProducerResultBinding, bind_producer,
};
use pietto_results::_project::project_result_output::{Column, GeneralOutput, prepare_output};
use pyvalue::{PyInt, PyStr};

use crate::forge::{artifact, emission};
use crate::forge_l5fp_exec2::common::{document, get, s};

const TARGETS: [&str; 2] = ["postgres", "mysql"];

fn date(year: i32, month: u32, day: u32) -> Value {
    Value::Date(Date { year, month, day })
}

/// `datetime(2026, 10, 13)`.
fn midnight() -> Value {
    Value::Datetime {
        value: Datetime {
            date: Date {
                year: 2026,
                month: 10,
                day: 13,
            },
            hour: 0,
            minute: 0,
            second: 0,
            microsecond: 0,
            utcoffset: None,
        },
        fold: 0,
    }
}

/// `emit_project_sql(checked, input)` (VERIFIED), `prepare_output(artifact)` with its one `Date`
/// field and no meaning, and `bind_producer` of the honest `date` observation.
fn bound(
    source: &str,
    input: &str,
    target: &str,
) -> (Arc<GeneralOutput>, Arc<ProducerResultBinding>) {
    let outcome = emission(source, input, ProjectSQLLiteralPolicy::PreserveLiterals);
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let held = artifact(&outcome).held();
    let output = prepare_output(&held, None).expect("output");
    let names: Vec<_> = (output.contract.shape.fields.iter())
        .map(|f| f.canonical().expect("scalar").name.clone())
        .collect();
    assert_eq!(names, ["Date"]);
    assert!(output.contract.shape.fields[0].meaning.is_none());
    let observation = ProducerObservation {
        domain: "date".to_owned(),
        carrier: "date".to_owned(),
        ..ProducerObservation::new(
            0,
            "event_date",
            target,
            if target == "postgres" {
                "pg_date"
            } else {
                "my_date"
            },
        )
    };
    let producer = bind_producer(
        &output.contract,
        &held,
        &[Observed::Scalar(observation)],
        None,
        Some(output.clone()),
    )
    .expect("bind_producer");
    (output, producer)
}

fn field(
    producer: &ProducerResultBinding,
) -> &pietto_results::_project::project_result_binding::ProducerFieldBinding {
    let Bound::Field(field) = &producer.fields[0] else {
        panic!("a scalar field")
    };
    field
}

/// `arrow._value` keeps None and the two civil endpoints.
fn keeps_endpoints(producer: &ProducerResultBinding) {
    let leaf = field(producer).leaf();
    assert!(matches!(
        _value(&Value::None, &leaf, false),
        Ok(Value::None)
    ));
    for (year, month, day) in [(1000, 1, 1), (9999, 12, 31)] {
        let kept = _value(&date(year, month, day), &leaf, false).expect("in range");
        assert!(
            matches!(kept, Value::Date(d) if d == Date { year, month, day }),
            "{year}-{month}-{day}"
        );
    }
}

fn adbc(metadata: &[(&[u8], &[u8])]) -> NativeMeta {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    NativeMeta::Adbc(AdbcColumnMeta {
        ordinal: 0,
        name: "event_date".to_owned(),
        r#type: "date32[day]".to_owned(),
        metadata: metadata.iter().map(|(k, v)| (hex(k), hex(v))).collect(),
        nullable: Some(true),
    })
}

/// tests/test_results_date.py::test_derived_date_result_uses_exact_carrier_and_lazy_date32
///
/// Python's `DateSubclass` instance is `Value::Other` (exact types only).
#[test]
fn test_derived_date_result_uses_exact_carrier_and_lazy_date32() {
    let doc = document();
    for target in TARGETS {
        let source = format!(
            "shape Row:\n    occurred_at: Timestamp | None\n\
             source rows: Row = {target}.table(\"opaque.result.fixture\")\n\
             table result:\n    from rows\n    select:\n        event_date = date_of(occurred_at)\n"
        );
        let (output, producer) = bound(
            &source,
            &s(get(&doc, &format!("date/derived/{target}"))),
            target,
        );
        keeps_endpoints(&producer);
        assert_eq!(
            _arrow_type(&producer.fields[0], None, None, None, None).expect("type"),
            (DataType::Date32, false)
        );
        let leaf = field(&producer).leaf();
        for value in [
            Value::Other,
            midnight(),
            Value::Str(PyStr::from("2026-10-13")),
            Value::Int(PyInt::from(0)),
        ] {
            assert_py_err!(
                _value(&value, &leaf, false),
                ["ResultError"],
                "VALUE_DOMAIN"
            );
        }
        let Column::Output(column) = &output.columns[0] else {
            panic!("a scalar column")
        };
        let real = column.realization.as_ref().expect("realization");
        let check = |route: &str, meta: &NativeMeta| {
            check_native_column(
                real,
                route,
                meta,
                "event_date",
                0,
                column.source_field.as_ref(),
                None,
            )
        };
        if target == "postgres" {
            let rows = NativeMeta::Postgres(PgColumnMeta {
                name: "event_date".to_owned(),
                type_code: 1082,
                null_ok: Some(true),
                precision: None,
                scale: None,
                display_size: None,
                internal_size: None,
            });
            assert_eq!(check("postgres_rows", &rows).expect("rows"), Some(true));
            let honest = adbc(&[(b"POSTGRESQL:type", b"date")]);
            assert_eq!(check("postgres_adbc", &honest).expect("adbc"), Some(true));
            // The pinned driver names a date column's type only as POSTGRESQL:type.
            for metadata in [
                adbc(&[]),
                adbc(&[(b"POSTGRESQL:type", b"timestamp")]),
                adbc(&[(b"ADBC:postgresql:typname", b"date")]),
            ] {
                assert_py_err!(
                    check("postgres_adbc", &metadata),
                    ["ResultError"],
                    "EXECUTION_METADATA"
                );
            }
        } else {
            let rows = NativeMeta::MySQL(MySQLColumnMeta {
                name: "event_date".to_owned(),
                type_code: 10,
                null_ok: Some(1),
                flags: 0,
                column_length: 0,
                decimals: 0,
                charset: 63,
            });
            assert_eq!(check("mysql_rows", &rows).expect("rows"), Some(true));
        }
    }
}

/// tests/test_results_date.py::test_source_date_result_binds_the_same_civil_carrier
#[test]
fn test_source_date_result_binds_the_same_civil_carrier() {
    let doc = document();
    for target in TARGETS {
        let source = format!(
            "shape Row:\n    day: Date | None\n\
             source rows: Row = {target}.table(\"opaque.result.fixture\")\n\
             table result:\n    from rows\n    select:\n        event_date = day\n"
        );
        let (_, producer) = bound(
            &source,
            &s(get(&doc, &format!("date/source/{target}"))),
            target,
        );
        keeps_endpoints(&producer);
        let leaf = field(&producer).leaf();
        for value in [
            date(999, 12, 31),
            midnight(),
            Value::Str(PyStr::from("2026-10-13")),
            Value::Int(PyInt::from(0)),
        ] {
            assert_py_err!(
                _value(&value, &leaf, false),
                ["ResultError"],
                "VALUE_DOMAIN"
            );
        }
    }
}
