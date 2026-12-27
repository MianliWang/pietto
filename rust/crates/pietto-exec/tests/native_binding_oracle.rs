//! Native output binding (`project_execution_reader`: `bind_native_output`, `bind_stored_output`,
//! `check_native_column`, `_observation`, `_nested_observation`, `bind_native_projection`) against
//! the oracle: every VERIFIED PostgreSQL/MySQL emission of every owner of pietto-emit's
//! `verification_mutants.jsonl`, `render_projects.jsonl` and `binding_projects.jsonl`, with the
//! metadata `tools/exec1/dump_native_binding.py` (191f0eed) synthesized from the verified output:
//! each route's honest description, mutants of its first scalar column, a short description, the
//! stored binding and the plain PostgreSQL request's projection. A binding is each field's
//! observation and nullability, or the exception.
//!
//! `native_decoding_matches_the_oracle` runs `decode_native_rows` over the rows `dump_native_binding.py --decode` built from the same projects plus pietto-results'
//! `output_binding.jsonl` (every nested project): honest metadata per route, good rows and their
//! mutants; a case is its decoded rows or the exception.
//!
//! `execution_payloads_match_the_oracle` runs `ExecutionPayloads` (construction and `accept`) over
//! `tools/exec1/dump_payloads.py`'s cases (render, binding and pietto-results' output_binding
//! projects; every route, limits that pass, cut rows or bytes, or refuse the batch builder, and a
//! producer of another output).
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    ExecutionLimits, PostgresAccess, prepare_execution, results_raised,
};
use pietto_exec::_project::project_execution_reader::{
    AdbcColumnMeta, ExecutionPayloads, MySQLColumnMeta, NativeMeta, PgColumnMeta,
    bind_native_output, bind_native_projection, bind_stored_output, decode_native_rows,
};
use pietto_exec::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact, PostgresAccessOrMySQLAccess as Access,
};
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime, DecimalValue};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::Value as Row;
use pietto_results::_project::project_result_binding::{
    Bound, ProducerObservation, ProducerResultBinding,
};
use pietto_results::_project::project_result_contract::Raise;
use pietto_results::_project::project_result_output::prepare_output;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect())
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int: {value:?}")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn optional<T>(value: &Value, read: impl Fn(&Value) -> T) -> Option<T> {
    match value {
        Value::Null => None,
        value => Some(read(value)),
    }
}

fn boolean(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

fn number(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn decode(meta: &Value) -> NativeMeta {
    let Value::Object(pairs) = meta else {
        panic!("meta")
    };
    let (Key::Str(kind), fields) = &pairs[0] else {
        panic!("kind")
    };
    let f = items(fields);
    match kind.as_str().expect("UTF-8") {
        "pg" => NativeMeta::Postgres(PgColumnMeta {
            name: s(&f[0]),
            type_code: int(&f[1]),
            null_ok: None,
            precision: optional(&f[2], int),
            scale: optional(&f[3], int),
            display_size: None,
            internal_size: None,
        }),
        "mysql" => NativeMeta::MySQL(MySQLColumnMeta {
            name: s(&f[0]),
            type_code: int(&f[1]),
            null_ok: optional(&f[2], int),
            flags: int(&f[3]),
            column_length: 0,
            decimals: 0,
            charset: int(&f[4]),
        }),
        "adbc" => NativeMeta::Adbc(AdbcColumnMeta {
            ordinal: int(&f[0]),
            name: s(&f[1]),
            r#type: s(&f[2]),
            metadata: crate::adbc_metadata(
                &s(&f[2]),
                (items(&f[3]).iter())
                    .map(|pair| (s(&items(pair)[0]), s(&items(pair)[1])))
                    .collect(),
            ),
            nullable: optional(&f[4], boolean),
        }),
        other => panic!("meta kind {other}"),
    }
}

fn observation(o: &ProducerObservation) -> Value {
    let opt = |v: Option<i64>| v.map_or(Value::Null, number);
    list([
        number(o.ordinal),
        text(&o.label),
        text(&o.family),
        text(&o.storage),
        opt(o.lower),
        opt(o.upper),
        o.protocol_nullable.map_or(Value::Null, Value::Bool),
        text(&o.domain),
        text(&o.carrier),
        o.text.as_ref().map_or(Value::Null, |t| {
            list([
                opt(t.max_characters),
                text(&t.encoding),
                text(&t.collation),
                text(&t.padding),
                opt(t.storage_length),
            ])
        }),
        o.decimal.map_or(Value::Null, |d| {
            list([number(d.precision), number(d.scale)])
        }),
        o.meaning.as_ref().map_or(Value::Null, |law| {
            let name = format!("{law:?}");
            text(name.split('(').next().unwrap_or_default())
        }),
        opt(o.fractional_seconds),
    ])
}

fn error(class: &str, message: &str) -> Value {
    object(vec![("error", list([text(class), text(message)]))])
}

fn facts(result: Result<Arc<ProducerResultBinding>, Raise>) -> Value {
    let binding = match result {
        Ok(binding) => binding,
        Err(raise) => {
            let raised = results_raised(raise);
            return error(raised.class, &raised.message);
        }
    };
    let fields = binding.fields.iter().map(|f| match f {
        Bound::Field(f) => list([observation(&f.observation), Value::Bool(f.nullable)]),
        Bound::Nested(f) => list([
            text("nested"),
            observation(&f.count),
            list(f.children.iter().map(|c| observation(&c.observation))),
            Value::Bool(f.nullable),
        ]),
    });
    object(vec![("fields", list(fields))])
}

/// One case of `dump_native_binding.cases`, keys as the dump writes them.
fn run(name: &str, artifact: &Artifact, case: &Value) -> Value {
    let held = artifact.held();
    let metas: Option<Vec<NativeMeta>> = match case {
        Value::Object(pairs) => pairs
            .iter()
            .find(|(k, _)| *k == Key::Str(PyStr::from("metadata")))
            .map(|(_, m)| items(m).iter().map(decode).collect()),
        _ => None,
    };
    let mut got = if name == "projection" {
        let access = Access::PostgresAccess(Arc::new(PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 5432,
            database: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        }));
        let request = prepare_execution(
            artifact,
            access,
            Arc::new(ExecutionLimits::default()),
            "stable",
            None,
            None,
            None,
            None,
            "",
            None,
            None,
        );
        match request {
            Err(raised) => return error(raised.class, &raised.message),
            Ok(request) => facts(bind_native_projection(&request, metas.as_deref())),
        }
    } else {
        let output = match prepare_output(&held, None) {
            Ok(output) => output,
            Err(raise) => {
                let raised = results_raised(raise);
                return error(raised.class, &raised.message);
            }
        };
        let (route, kind) = name.split_once(':').expect("route:case");
        if kind == "stored" {
            facts(bind_stored_output(&output, route))
        } else {
            facts(bind_native_output(&output, route, metas.as_deref()))
        }
    };
    if let (Value::Object(pairs), Value::Object(want)) = (&mut got, case)
        && let Some(metadata) = want
            .iter()
            .find(|(k, _)| *k == Key::Str(PyStr::from("metadata")))
    {
        pairs.push(metadata.clone());
        pairs.sort_by(|a, b| format!("{:?}", a.0).cmp(&format!("{:?}", b.0)));
    }
    got
}

#[test]
fn native_bindings_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: Vec<Value> = [
        "../pietto-emit/tests/fixtures/verification_mutants.jsonl",
        "tests/fixtures/render_projects.jsonl",
        "tests/fixtures/binding_projects.jsonl",
    ]
    .iter()
    .flat_map(|name| {
        std::fs::read_to_string(manifest.join(name))
            .expect("projects")
            .lines()
            .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
            .collect::<Vec<_>>()
    })
    .collect();
    let path = std::env::var("PIETTO_NATIVE_BINDING").map_or_else(
        |_| manifest.join("tests/fixtures/native_binding.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("native_binding");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cases, mut failures) = (0, Vec::new());
    let mut pending: std::collections::BTreeMap<String, usize> = Default::default();
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        if items(get(&record, "artifacts")).is_empty() {
            continue;
        }
        let source = projects
            .iter()
            .find(|p| s(get(p, "project")) == project)
            .expect("project");
        let root = base.join(number.to_string());
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, content) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(content)).expect("file");
        }
        let family = s(get(source, "family"));
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        for entry in items(get(&record, "artifacts")) {
            let owner = usize::try_from(int(get(entry, "owner"))).expect("owner");
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = Artifact::EmissionArtifact(outcome.artifact.clone().expect("artifact"));
            let Value::Object(want) = get(entry, "cases") else {
                panic!("cases")
            };
            for (name, expected) in want {
                let Key::Str(name) = name else { panic!("name") };
                let name = name.as_str().expect("UTF-8");
                cases += 1;
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run(name, &artifact, expected)
                }));
                let got = match got {
                    Ok(got) => got,
                    Err(payload) => {
                        let message = (payload.downcast_ref::<String>().cloned())
                            .or_else(|| payload.downcast_ref::<&str>().map(|m| (*m).to_owned()))
                            .unwrap_or_default();
                        *pending.entry(message).or_default() += 1;
                        continue;
                    }
                };
                if format!("{got:?}") != format!("{expected:?}") {
                    failures.push(format!(
                        "{project} {owner} {name}:\n  got  {got:?}\n  want {expected:?}"
                    ));
                }
            }
        }
    }
    drop(quiet);
    eprintln!(
        "{cases} native binding cases, {} failures, {} pending",
        failures.len(),
        pending.values().sum::<usize>()
    );
    for (message, count) in &pending {
        eprintln!("  pending {count}: {message}");
    }
    assert!(
        pending.is_empty(),
        "a panicking case is a failure: {pending:?}"
    );
    assert!(
        failures.is_empty(),
        "{} of {cases} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(6)].join("\n")
    );
    assert!(cases >= 2000, "{cases} cases");
}

/// A typed value of the decode dump (`enc` in `dump_native_binding.py`).
fn row_value(value: &Value) -> Row {
    if let Value::Null = value {
        return Row::None;
    }
    let parts = items(value);
    let text = || s(&parts[1]);
    match s(&parts[0]).as_str() {
        "bool" => Row::Bool(boolean(&parts[1])),
        "int" => Row::Int(PyInt::parse(&PyStr::from(text())).expect("int")),
        "float" => Row::Float(text().parse().expect("float")),
        "str" => {
            let Value::Str(text) = &parts[1] else {
                panic!("str")
            };
            Row::Str(text.clone())
        }
        "bytes" => Row::Bytes(
            (0..text().len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&text()[i..i + 2], 16).expect("hex"))
                .collect(),
        ),
        "dec" => match pyvalue::decimal::DecimalValue::parse(&PyStr::from(text())).expect("dec") {
            pyvalue::decimal::DecimalValue::Finite(d) => Row::Decimal(DecimalValue::Finite(d)),
            pyvalue::decimal::DecimalValue::NaN {
                negative,
                signaling,
                payload,
            } => Row::Decimal(DecimalValue::NaN {
                negative,
                signaling,
                payload,
            }),
            pyvalue::decimal::DecimalValue::Infinite { negative } => {
                Row::Decimal(DecimalValue::Infinite { negative })
            }
        },
        "date" => {
            let d = pyvalue::datetime::Date::fromisoformat(&PyStr::from(text())).expect("date");
            Row::Date(Date::new(d.year, d.month, d.day).expect("date"))
        }
        "dt" => {
            let d =
                pyvalue::datetime::Datetime::fromisoformat(&PyStr::from(text())).expect("datetime");
            Row::Datetime {
                value: Datetime {
                    date: Date::new(d.date.year, d.date.month, d.date.day).expect("date"),
                    hour: d.hour,
                    minute: d.minute,
                    second: d.second,
                    microsecond: d.microsecond,
                    utcoffset: d.utcoffset.map(|micros| micros / 1_000_000),
                },
                fold: u8::try_from(int(&parts[2])).expect("fold"),
            }
        }
        "uuid" => Row::Uuid(u128::from_str_radix(&text(), 16).expect("uuid")),
        "tuple" => Row::Tuple(items(&parts[1]).iter().map(row_value).collect()),
        "list" => Row::List(items(&parts[1]).iter().map(row_value).collect()),
        other => panic!("value kind {other}"),
    }
}

/// `enc` of a decoded value.
fn encoded(value: &Row) -> Value {
    let pair = |kind: &str, value: Value| list([text(kind), value]);
    match value {
        Row::None => Value::Null,
        Row::Bool(b) => pair("bool", Value::Bool(*b)),
        Row::Int(n) => pair("int", text(&n.decimal_unlimited())),
        Row::Float(x) => pair("float", text(&pyvalue::float::repr(*x))),
        Row::Str(s) => pair("str", Value::Str(s.clone())),
        Row::Bytes(b) => pair(
            "bytes",
            text(&b.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ),
        Row::Decimal(DecimalValue::Finite(d)) => pair("dec", text(&d.to_sci_string())),
        Row::Decimal(DecimalValue::NaN { .. }) => pair("dec", text("NaN")),
        Row::Decimal(DecimalValue::Infinite { negative }) => pair(
            "dec",
            text(if *negative { "-Infinity" } else { "Infinity" }),
        ),
        Row::Date(d) => pair(
            "date",
            text(&format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)),
        ),
        Row::Datetime { value: d, fold } => {
            let mut iso = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                d.date.year, d.date.month, d.date.day, d.hour, d.minute, d.second
            );
            if d.microsecond != 0 {
                iso += &format!(".{:06}", d.microsecond);
            }
            if let Some(offset) = d.utcoffset {
                let sign = if offset < 0 { '-' } else { '+' };
                iso += &format!(
                    "{sign}{:02}:{:02}",
                    offset.abs() / 3600,
                    offset.abs() / 60 % 60
                );
            }
            list([text("dt"), text(&iso), number(i64::from(*fold))])
        }
        Row::Uuid(u) => pair("uuid", text(&format!("{u:032x}"))),
        Row::Tuple(v) => pair("tuple", list(v.iter().map(encoded))),
        Row::List(v) => pair("list", list(v.iter().map(encoded))),
        Row::Other => panic!("an Other value"),
    }
}

/// `outcome` of the decode dump.
fn decoded(got: Result<Vec<Vec<Row>>, Raise>) -> Value {
    match got {
        Err(raise) => {
            let raised = results_raised(raise);
            error(raised.class, &raised.message)
        }
        Ok(rows) => {
            let rows = rows.iter().map(|r| list(r.iter().map(encoded)));
            object(vec![("rows", list(rows))])
        }
    }
}

/// A NULL sum cannot itself reveal a wrong precision, scale or signedness.
#[test]
fn mysql_decimal_sum_checks_native_width_and_scale_before_values() {
    use crate::forge::{artifact, contract, emission, supported};
    use pietto_drivers::mysql::conversion::Field;
    use pietto_exec::_project::project_execution_mysql_native::native_meta;
    use pietto_exec::_project::project_execution_template::prepare_live_template;

    let source = "shape Row:\n    id: Int\n    other: Decimal(43, 30) | None\n    pk = unique(id)\n\
                  source rows: Row = mysql.table(\"opaque.result.fixture\")\n\
                  query result:\n    from rows\n    select total = sum(other)\n";
    let joined = source.replace(
        "query result:\n    from rows\n    select total = sum(other)\n",
        "table totals:\n    from rows\n    group by id\n    select id, total = sum(other)\n\
         query result:\n    from rows\n    left join totals on totals.id == rows.id\n    \
         select total = totals.total\n",
    );
    let contract = contract("mysql", 0, 100, None).replace(
        r#"{"kind": "my_bigint"}, "nullable": true, "domain": {"kind": "int_range", "min": "0", "max": "100"}"#,
        r#"{"kind":"my_decimal","precision":43,"scale":30},"nullable":true,"domain":{"kind":"decimal","precision":43,"scale":30}"#,
    );
    let output = |source: &str| {
        let outcome = emission(source, &contract, ProjectSQLLiteralPolicy::PreserveLiterals);
        let template = prepare_live_template(&artifact(&outcome), None, None, &supported())
            .expect("compiled Decimal sum");
        prepare_output(&template.artifact.held(), None).expect("verified output")
    };
    let (total, joined) = (output(source), output(&joined));
    let read_of = |output, column_length, decimals, flags: u16| {
        let field = Field {
            name: "total".to_owned(),
            type_code: 246,
            null_ok: !flags & 1,
            flags,
            charset: 63,
            column_length,
            decimals,
        };
        decode_native_rows(output, "mysql_rows", Some(&native_meta(&[field])), &[])
    };
    let read = |width, scale, flags| read_of(&total, width, scale, flags);
    read(45, 30, 0).expect("DECIMAL(43, 30) with sign and decimal point");
    // A COALESCE with the 0 of a sum over no rows is NOT NULL, and a row without a match has none.
    read(45, 30, 1).expect("a sum that is never None");
    read_of(&joined, 45, 30, 0).expect("a sum that a JOIN may not find");
    assert_py_err!(
        read_of(&joined, 45, 30, 1),
        ["ResultError"],
        "^EXECUTION_METADATA$"
    );
    for (width, scale, flags) in [(44, 30, 0), (45, 29, 0), (45, 30, 32)] {
        assert_py_err!(
            read(width, scale, flags),
            ["ResultError"],
            "^EXECUTION_METADATA$"
        );
    }
}

#[test]
fn binary_and_json_metadata_must_match_the_declared_native_type() {
    use pietto_emit::_project::project_sql_emission_rows::{Realization, dict, int_value};
    use pietto_emit::py::BoolOrStr;
    use pietto_exec::_project::project_execution_reader::check_native_column;

    let read = |tag: &str, kind: &str, route, meta| {
        let mut storage = dict(&[("kind", kind)]);
        if kind == "my_varbinary" {
            storage.insert("length".to_owned(), int_value(16));
        }
        let real = Realization::new(
            tag,
            storage,
            BoolOrStr::Bool(true),
            dict(&[("kind", &tag.to_lowercase())]),
            None,
        );
        check_native_column(&real, route, &meta, "data", 0, None, None)
    };
    for (tag, kind, code, width, flags) in [
        ("Bytes", "my_varbinary", 253, 16, 128),
        ("Bytes", "my_blob", 252, 65535, 144),
        ("Json", "my_json", 245, u32::MAX, 144),
    ] {
        let described = |type_code, column_length, flags, charset, decimals| {
            let meta = NativeMeta::MySQL(MySQLColumnMeta {
                name: "data".to_owned(),
                type_code,
                column_length,
                null_ok: Some(1),
                flags,
                charset,
                decimals,
            });
            read(tag, kind, "mysql_rows", meta)
        };
        let mysql = |code, width, flags, charset| described(code, width, flags, charset, 0);
        assert_eq!(mysql(code, width, flags, 63).unwrap(), Some(true));
        // `scalar r.data` is an expression, not a column.
        described(code, width, 128, 63, 31).unwrap();
        assert_py_err!(
            described(code, width, 144, 63, 31),
            ["ResultError"],
            "^EXECUTION_METADATA$"
        );
        if tag == "Json" {
            let utf8_width = u32::MAX - 3;
            mysql(code, utf8_width, flags, 309).unwrap();
            for refused in [
                mysql(code, utf8_width, flags, 63),
                mysql(code, utf8_width, flags ^ 128, 309),
                mysql(code, utf8_width, flags ^ 16, 309),
            ] {
                assert_py_err!(refused, ["ResultError"], "^EXECUTION_METADATA$");
            }
        }
        for refused in [
            mysql(254, width, flags, 63),
            mysql(code, width - 1, flags, 63),
            mysql(code, width, flags ^ 16, 63),
            mysql(code, width, flags ^ 128, 63),
            mysql(code, width, flags, 309),
        ] {
            assert_py_err!(refused, ["ResultError"], "^EXECUTION_METADATA$");
        }
    }
    let hex = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    for (tag, kind, oid, arrow, typename) in [
        ("Bytes", "pg_bytea", 17, "binary", "bytea"),
        ("Json", "pg_json", 114, "extension<arrow.json>", "json"),
        ("Json", "pg_jsonb", 3802, "extension<arrow.json>", "jsonb"),
    ] {
        let pg = |type_code| {
            let meta = NativeMeta::Postgres(PgColumnMeta {
                name: "data".to_owned(),
                type_code,
                null_ok: None,
                precision: None,
                scale: None,
                display_size: None,
                internal_size: None,
            });
            read(tag, kind, "postgres_rows", meta)
        };
        let adbc = |r#type: &str, names: &[&str]| {
            let meta = NativeMeta::Adbc(AdbcColumnMeta {
                ordinal: 0,
                name: "data".to_owned(),
                r#type: r#type.to_owned(),
                metadata: names
                    .iter()
                    .map(|name| (hex("POSTGRESQL:type"), hex(name)))
                    .collect(),
                nullable: Some(true),
            });
            read(tag, kind, "postgres_adbc", meta)
        };
        pg(oid).unwrap();
        adbc(arrow, &[typename]).unwrap();
        let other = if oid == 114 { 3802 } else { 114 };
        let wrong = if oid == 114 { "jsonb" } else { "json" };
        for refused in [
            pg(other),
            adbc("string", &[typename]),
            adbc(arrow, &[wrong]),
            adbc(arrow, &[]),
            adbc(arrow, &[typename, wrong]),
        ] {
            assert_py_err!(refused, ["ResultError"], "^EXECUTION_METADATA$");
        }
    }
}

#[test]
fn mysql_binary_and_json_payloads_are_checked_even_after_metadata_passes() {
    use crate::forge::{artifact, contract, emission, supported};
    use pietto_exec::_project::project_execution_template::prepare_live_template;

    for (tag, storage, type_code, flags, column_length) in [
        ("Bytes", r#"{"kind": "my_blob"}"#, 252, 144, 65535),
        (
            "Bytes",
            r#"{"kind": "my_varbinary", "length": 16}"#,
            253,
            128,
            16,
        ),
        ("Json", r#"{"kind": "my_json"}"#, 245, 144, u32::MAX),
    ] {
        let source = format!(
            "shape Row:\n    id: Int\n    other: {tag} | None\n    id_key = unique(id)\n\
                  source rows: Row = mysql.table(\"opaque.result.fixture\")\n\
                  query result:\n    from rows\n    select other\n"
        );
        let contract = contract("mysql", 0, 100, None).replace(
            r#"{"kind": "my_bigint"}, "nullable": true, "domain": {"kind": "int_range", "min": "0", "max": "100"}"#,
            &format!(r#"{storage}, "nullable": true, "domain": {{"kind": "{}"}}"#, tag.to_lowercase()),
        );
        let outcome = emission(
            &source,
            &contract,
            ProjectSQLLiteralPolicy::PreserveLiterals,
        );
        let template = prepare_live_template(&artifact(&outcome), None, None, &supported())
            .expect("compiled binary field");
        let output = prepare_output(&template.artifact.held(), None).expect("verified output");
        let meta = NativeMeta::MySQL(MySQLColumnMeta {
            name: "other".to_owned(),
            type_code,
            flags,
            charset: 63,
            column_length,
            decimals: 0,
            null_ok: Some(1),
        });
        let read = |bytes| {
            let rows = [vec![Row::Bytes(bytes)]];
            decode_native_rows(
                &output,
                "mysql_rows",
                Some(std::slice::from_ref(&meta)),
                &rows,
            )
        };
        if tag == "Json" {
            let (_, rows) = read(b"null".to_vec()).unwrap();
            assert!(matches!(&rows[0][0], Row::Str(s) if s.as_str() == Some("null")));
            assert_py_err!(read(vec![0xff]), ["ResultError"], "^EXECUTION_CARRIER$");
            assert_py_err!(read(b"[}".to_vec()), ["ResultError"], "^VALUE_DOMAIN$");
            continue;
        }
        read(vec![0xff; column_length as usize]).unwrap();
        assert_py_err!(
            read(vec![0xff; column_length as usize + 1]),
            ["ResultError"],
            "^VALUE_DOMAIN$"
        );
    }
}

/// A `Duration` is a BIGINT on MySQL, or an INT where a temporary table has kept a short constant,
/// and each value is held to the longest one.
#[test]
fn mysql_duration_is_read_as_a_whole_number_within_its_range() {
    use crate::forge::{artifact, contract, emission, supported};
    use pietto_exec::_project::project_execution_template::prepare_live_template;

    let source = "shape Row:\n    id: Int\n    other: Int | None\n    id_key = unique(id)\n\
                  source rows: Row = mysql.table(\"opaque.result.fixture\")\n\
                  query result:\n    from rows\n    select v = microseconds(other)\n";
    let outcome = emission(
        source,
        &contract("mysql", 0, 100, None),
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    let template = prepare_live_template(&artifact(&outcome), None, None, &supported())
        .expect("compiled Duration");
    let output = prepare_output(&template.artifact.held(), None).expect("verified output");
    let read = |type_code, value: i64| {
        let meta = NativeMeta::MySQL(MySQLColumnMeta {
            name: "v".to_owned(),
            type_code,
            flags: 128,
            charset: 63,
            column_length: 20,
            decimals: 0,
            null_ok: Some(1),
        });
        let rows = [vec![Row::Int(value.into())]];
        decode_native_rows(
            &output,
            "mysql_rows",
            Some(std::slice::from_ref(&meta)),
            &rows,
        )
    };
    let longest = 999_999_999_999_999_999;
    read(8, -longest).unwrap();
    read(3, 5).unwrap();
    assert_py_err!(read(246, 5), ["ResultError"], "^EXECUTION_METADATA$");
    for past in [longest + 1, -longest - 1] {
        assert_py_err!(read(8, past), ["ResultError"], "^VALUE_DOMAIN$");
    }
}

/// A source remains STRING next to a VAR_STRING result. A UUID that the query computes, which
/// a window, a parameter or an expression does, authorizes only its own output position.
#[test]
fn mysql_uuid_window_metadata_is_specific_to_its_column_even_without_rows() {
    mysql_uuid_metadata("", "lag(other) window(order by id)");
}

#[test]
fn mysql_uuid_parameter_metadata_is_specific_to_its_column_even_without_rows() {
    mysql_uuid_metadata("(wanted: UUID | None)", "wanted");
    mysql_uuid_metadata("(wanted: UUID)", "coalesce(other, wanted)");
}

/// The verified output of `direct = other` beside `derived`, over an optional field `other`.
fn mysql_output(
    header: &str,
    tag: &str,
    representation: &str,
    derived: &str,
) -> Arc<pietto_results::_project::project_result_output::GeneralOutput> {
    let query = format!(
        "query result{header}:\n    from rows\n    select:\n        direct = other\n        derived = {derived}\n"
    );
    family_output("mysql", tag, representation, &query)
}

/// The output of `query` over one source of an Int `id` and a nullable `other` of `tag`.
fn family_output(
    family: &str,
    tag: &str,
    representation: &str,
    query: &str,
) -> Arc<pietto_results::_project::project_result_output::GeneralOutput> {
    use crate::forge::{artifact, contract, emission, supported};
    use pietto_exec::_project::project_execution_template::prepare_live_template;

    let source = format!(
        "shape Row:
    id: Int
    other: {tag} | None
    id_key = unique(id)
source rows: Row = {family}.table(\"opaque.result.fixture\")
{query}"
    );
    let bigint = if family == "mysql" {
        "my_bigint"
    } else {
        "pg_int8"
    };
    let contract = contract(family, 0, 100, None).replace(
        &format!(
            r#"{{"kind": "{bigint}"}}, "nullable": true, "domain": {{"kind": "int_range", "min": "0", "max": "100"}}"#
        ),
        representation,
    );
    let zone = r#""environment": [{"key": "session_time_zone", "scope": "statement", "value": "+00:00"}, "#;
    let contract = if representation.contains("my_timestamp") {
        contract.replace(r#""environment": ["#, zone)
    } else {
        contract
    };
    let outcome = emission(
        &source,
        &contract,
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    let template =
        prepare_live_template(&artifact(&outcome), None, None, &supported()).expect("compiled");
    prepare_output(&template.artifact.held(), None).expect("verified output")
}

/// A source shows the type that its contract names, and the result that of Pietto's SQL, which
/// reads a `TIMESTAMP` as a `DATETIME`.
#[test]
fn an_instant_column_takes_only_the_type_of_its_declared_storage() {
    use pietto_exec::_project::project_execution_reader::check_native_column;
    use pietto_results::_project::project_result_output::Column;

    for (storage, own) in [("my_timestamp", 7), ("my_datetime", 12)] {
        let output = mysql_output(
            "",
            "Instant",
            &format!(
                r#"{{"kind": "{storage}", "fractional_seconds": 6}}, "nullable": true, "domain": {{"kind": "instant"}}"#
            ),
            "nullif(other, other)",
        );
        let Column::Output(column) = &output.columns[0] else {
            panic!("a scalar column")
        };
        let real = column.realization.as_ref().expect("realization");
        for type_code in [7, 12, 10, 253] {
            let of = |name: &str, type_code| {
                NativeMeta::MySQL(MySQLColumnMeta {
                    name: name.to_owned(),
                    type_code,
                    null_ok: Some(1),
                    flags: 128,
                    charset: 63,
                    column_length: 26,
                    decimals: 6,
                })
            };
            let source = column.source_field.as_ref();
            let meta = of("direct", type_code);
            let admitted =
                check_native_column(real, "mysql_rows", &meta, "direct", 0, source, None);
            assert_eq!(admitted.is_ok(), type_code == own, "{storage} {type_code}");
            let result = [of("direct", type_code), of("derived", 12)];
            let bound = bind_native_output(&output, "mysql_rows", Some(&result));
            assert_eq!(bound.is_ok(), type_code == 12, "{storage} {type_code}");
        }
    }
}

/// A source shows the integer type that its contract names, with its sign. A result shows the column,
/// or another integer type where a temporary table held it, and a computed value is a BIGINT. A key of
/// a recovery's page is the column, an INT or a BIGINT.
#[test]
fn a_narrow_integer_column_takes_only_the_type_of_its_declared_storage() {
    use pietto_exec::_project::project_execution_reader::check_native_column;
    use pietto_results::_project::project_result_output::Column;

    use pietto_exec::_project::project_refinement_enumeration::check_key;
    use pietto_exec::_project::project_refinement_order::{CoordinateAddress, integer_coordinate};

    const UNSIGNED: i64 = 32;
    let key = integer_coordinate(CoordinateAddress::Tuple(Vec::new()), 0, 100);
    for (storage, own, sign) in [
        ("my_tinyint", 1, 0),
        ("my_mediumint", 9, 0),
        ("my_utinyint", 1, UNSIGNED),
        ("my_usmallint", 2, UNSIGNED),
        ("my_umediumint", 9, UNSIGNED),
        ("my_uint", 3, UNSIGNED),
        ("my_ubigint", 8, UNSIGNED),
        ("my_year", 13, UNSIGNED),
    ] {
        let output = mysql_output(
            "",
            "Int",
            &format!(
                r#"{{"kind": "{storage}"}}, "nullable": true, "domain": {{"kind": "int_range", "min": "0", "max": "100"}}"#
            ),
            "other - other",
        );
        let Column::Output(column) = &output.columns[0] else {
            panic!("a scalar column")
        };
        let real = column.realization.as_ref().expect("realization");
        let of = |name: &str, type_code, flags| {
            NativeMeta::MySQL(MySQLColumnMeta {
                name: name.to_owned(),
                type_code,
                null_ok: Some(1),
                flags,
                charset: 63,
                column_length: 20,
                decimals: 0,
            })
        };
        for type_code in [1, 2, 3, 8, 9, 13, 246, 253] {
            for flags in [0, UNSIGNED] {
                let at = format!("{storage} {type_code} {flags}");
                let source = column.source_field.as_ref();
                let meta = of("direct", type_code, flags);
                let admitted =
                    check_native_column(real, "mysql_rows", &meta, "direct", 0, source, None);
                assert_eq!(admitted.is_ok(), (type_code, flags) == (own, sign), "{at}");
                let result = [of("direct", type_code, flags), of("derived", 8, 0)];
                let bound = bind_native_output(&output, "mysql_rows", Some(&result));
                assert_eq!(bound.is_ok(), type_code < 246, "{at}");
                let page = check_key(&output, "mysql_rows", &key, &meta, "direct", 0);
                if (type_code, flags) == (own, sign) {
                    page.expect("the column's own type");
                } else if ![3, 8].contains(&type_code) {
                    assert!(page.is_err(), "{at}");
                }
            }
        }
    }
}

fn mysql_uuid_metadata(header: &str, expression: &str) {
    use pietto_drivers::mysql::conversion::Field;
    use pietto_exec::_project::project_execution_mysql_native::native_meta;

    let output = mysql_output(
        header,
        "UUID",
        r#"{"kind": "my_uuid_bytes"}, "nullable": true, "domain": {"kind": "uuid", "encoding": "standard_bytes"}"#,
        expression,
    );
    let read = |direct, direct_width, column_length, flags, charset, rows: &[Vec<Row>]| {
        let fields = [
            Field {
                name: "direct".to_owned(),
                type_code: direct,
                null_ok: 1,
                flags: 128,
                charset: 63,
                column_length: direct_width,
                decimals: 0,
            },
            Field {
                name: "derived".to_owned(),
                type_code: 253,
                null_ok: 1,
                flags,
                charset,
                column_length,
                decimals: 0,
            },
        ];
        decode_native_rows(&output, "mysql_rows", Some(&native_meta(&fields)), rows)
    };
    let (_, rows) = read(254, 16, 16, 128, 63, &[]).expect("empty UUID result");
    assert!(rows.is_empty());
    // SELECT DISTINCT adds the group flag, a later join or `in` key the part-key flag, and a
    // value that is never NULL has its own.
    for flags in [32768, 16384, 32768 | 16384, 1, 32768 | 1] {
        read(254, 16, 16, flags | 128, 63, &[]).expect("distinct or joined UUID result");
    }
    for (direct, direct_width, width, flags, charset) in [
        (253, 16, 16, 128, 63),
        (254, 0, 16, 128, 63),
        (254, 15, 16, 128, 63),
        (254, 17, 16, 128, 63),
        (254, 16, 15, 128, 63),
        (254, 16, 17, 128, 63),
        (254, 16, 16, 0, 63),
        (254, 16, 16, 144, 63),
        (254, 16, 16, 32 | 128, 63),
        (254, 16, 16, 16384 | 144, 63),
        (254, 16, 16, 128, 309),
    ] {
        assert_py_err!(
            read(direct, direct_width, width, flags, charset, &[]),
            ["ResultError"],
            "^EXECUTION_METADATA$"
        );
    }
    let short = [vec![Row::None, Row::Bytes(vec![0; 15])]];
    assert_py_err!(
        read(254, 16, 16, 128, 63, &short),
        ["ResultError"],
        "^VALUE_DOMAIN$"
    );
}

/// `(type, flags, charset, length, decimals)` of a computed column as MySQL 8.4.12 returned it,
/// and the nearest descriptions that it did not. The direct read beside it keeps its declared type.
#[test]
fn mysql_computed_columns_take_only_the_types_the_server_returns() {
    let int = |kind: &str, high: i64| {
        format!(
            r#"{{"kind": "{kind}"}}, "nullable": true, "domain": {{"kind": "int_range", "min": "0", "max": "{high}"}}"#
        )
    };
    let bool01 =
        || r#"{"kind": "my_bool01"}, "nullable": true, "domain": {"kind": "bool01"}"#.to_owned();
    let text = r#"{"kind": "my_varchar", "length": 600}, "nullable": true, "domain": {"kind": "text", "max_characters": 600, "encoding": "utf8mb4", "collation": "utf8mb4_0900_bin", "padding": "NO PAD"}"#;
    let describe = |name: &str, (type_code, flags, charset, column_length, decimals)| {
        NativeMeta::MySQL(MySQLColumnMeta {
            name: name.to_owned(),
            type_code,
            null_ok: Some(1),
            flags,
            charset,
            column_length,
            decimals,
        })
    };
    let accepts = |output: &Arc<_>, direct, derived| {
        let metadata = [describe("direct", direct), describe("derived", derived)];
        match bind_native_output(output, "mysql_rows", Some(&metadata)) {
            Ok(_) => true,
            Err(error) => {
                assert_py_err!(Err::<(), _>(error), ["ResultError"], "^EXECUTION_METADATA$");
                false
            }
        }
    };
    let number = |code| (code, 128, 63, 6, 0);
    for (tag, representation, derived, source, returned) in [
        (
            "Int",
            int("my_smallint", 9),
            "coalesce(other, other)",
            2,
            &[2, 3, 8][..],
        ),
        (
            "Int",
            int("my_int", 99_999),
            "coalesce(other, other)",
            3,
            &[3, 8],
        ),
        ("Int", int("my_smallint", 9), "nullif(other, 0)", 2, &[2, 3]),
        ("Int", int("my_int", 9), "nullif(other, 0)", 3, &[3, 8]),
        ("Int", int("my_bigint", 9), "nullif(other, 0)", 8, &[8]),
        (
            "Int",
            int("my_bigint", 100),
            "-(-7) if other > 3 else 0",
            8,
            &[2, 3, 8],
        ),
        ("Bool", bool01(), "coalesce(other, other)", 1, &[1, 3, 8]),
        ("Bool", bool01(), "nullif(other, True)", 1, &[1, 3]),
    ] {
        let output = mysql_output("", tag, &representation, derived);
        for code in [1, 2, 3, 5, 8, 9, 13, 16, 246, 253] {
            assert_eq!(
                accepts(&output, number(source), number(code)),
                returned.contains(&code),
                "{derived} over {representation}: {code}"
            );
            assert_eq!(
                accepts(&output, number(code), number(returned[0])),
                code == source,
                "other over {representation}: {code}"
            );
        }
    }
    // MySQL computes `-(-7)`, and many expressions over it, in DECIMAL, which does not overflow
    // where the signed 64-bit operation fails: such an Int stays refused, with any decimals.
    let output = mysql_output(
        "",
        "Int",
        &int("my_bigint", 100),
        "-(-7) if other > 3 else 0",
    );
    for decimals in [0, 1, 31] {
        let decimal = (246, 1 | 128, 63, 21, decimals);
        assert!(!accepts(&output, number(8), decimal), "{decimal:?}");
    }
    let varbinary = |length| {
        format!(
            r#"{{"kind": "my_varbinary", "length": {length}}}, "nullable": true, "domain": {{"kind": "bytes"}}"#
        )
    };
    let lag = "lag(other) window(order by id)";
    let output = mysql_output("", "Bytes", &varbinary(600), lag);
    let column = (253, 128, 63, 600, 0);
    let blob = (252, 16 | 128, 63, 600, 0);
    // VARBINARY over 512 bytes is BLOB in a temporary table, of BLOB's width as a FULL JOIN key;
    // a `scalar` read of such a BLOB is an expression.
    let key = (252, 16 | 128, 63, 65535, 0);
    let scalar = (252, 128, 63, 65535, 31);
    for (direct, derived) in [
        (column, column),
        (column, blob),
        (blob, key),
        (column, scalar),
    ] {
        assert!(accepts(&output, direct, derived), "{derived:?}");
    }
    for refused in [
        (252, 128, 63, 600, 0),
        (252, 16, 63, 600, 0),
        (252, 16 | 128, 309, 600, 0),
        (252, 16 | 128, 63, 601, 0),
        (252, 16 | 128, 63, 65534, 0),
        (252, 16 | 128, 63, 600, 31),
        (251, 16 | 128, 63, 600, 0),
    ] {
        assert!(!accepts(&output, column, refused), "{refused:?}");
        assert!(!accepts(&output, refused, column), "{refused:?}");
    }
    let read = |bytes| {
        let metadata = [describe("direct", blob), describe("derived", key)];
        let rows = [vec![Row::None, Row::Bytes(vec![0xff; bytes])]];
        decode_native_rows(&output, "mysql_rows", Some(&metadata), &rows)
    };
    read(600).expect("the declared width");
    assert_py_err!(read(601), ["ResultError"], "^VALUE_DOMAIN$");
    let output = mysql_output("", "Bytes", &varbinary(512), lag);
    let column = (253, 128, 63, 512, 0);
    for refused in [(252, 16 | 128, 63, 512, 0), key] {
        assert!(!accepts(&output, column, refused), "{refused:?}");
    }
    let output = mysql_output("", "Text", text, "lower(other)");
    let varchar = (253, 128, 309, 2400, 0);
    let long = (252, 16 | 128, 309, 9600, 0);
    for (direct, derived) in [
        (varchar, varchar),
        (varchar, long),
        // A FULL JOIN holds both in a temporary table, DISTINCT adds the group flag.
        (long, (252, 32768 | 16 | 128, 309, 9600, 0)),
        // Expressions over such a column, or of more than 65,535 bytes.
        (varchar, (252, 128, 309, 1_048_560, 31)),
        (varchar, (250, 128, 309, 3_931_920, 31)),
        (varchar, (251, 128, 309, u32::MAX, 31)),
    ] {
        assert!(accepts(&output, direct, derived), "{derived:?}");
    }
    for refused in [
        (252, 128, 309, 9600, 0),
        (252, 16, 309, 9600, 0),
        (252, 16 | 128, 63, 9600, 0),
        (252, 16 | 128, 309, 8192, 0),
        (252, 16 | 128, 309, 9600, 31),
        (250, 16 | 128, 309, 9600, 0),
        (249, 128, 309, 9600, 31),
        (254, 128, 309, 2400, 0),
        (253, 128, 63, 2400, 0),
    ] {
        assert!(!accepts(&output, varchar, refused), "{refused:?}");
        assert!(!accepts(&output, refused, varchar), "{refused:?}");
    }
}

/// A Text column of a source has the type that its contract declares, but PostgreSQL's `char(n)`,
/// which the statement reads as text. A computed one has a type that the servers gave for values
/// of such columns: MySQL 8.4.12 as `(type, flags, charset, length, decimals)`.
#[test]
fn text_columns_take_only_the_type_of_their_declared_storage() {
    let mysql = |name: &str, (type_code, flags, charset, column_length, decimals)| {
        NativeMeta::MySQL(MySQLColumnMeta {
            name: name.to_owned(),
            type_code,
            null_ok: Some(1),
            flags,
            charset,
            column_length,
            decimals,
        })
    };
    let pg = |name: &str, (_, type_code): (&str, i64)| {
        NativeMeta::Postgres(PgColumnMeta {
            name: name.to_owned(),
            type_code,
            null_ok: None,
            precision: None,
            scale: None,
            display_size: None,
            internal_size: None,
        })
    };
    let hex = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    let adbc = |ordinal, name: &str, (typename, _): (&str, i64)| {
        NativeMeta::Adbc(AdbcColumnMeta {
            ordinal,
            name: name.to_owned(),
            r#type: "string".to_owned(),
            metadata: vec![(hex("POSTGRESQL:type"), hex(typename))],
            nullable: Some(true),
        })
    };
    let accepts = |output: &Arc<_>, route, metadata: &[NativeMeta]| match bind_native_output(
        output,
        route,
        Some(metadata),
    ) {
        Ok(_) => true,
        Err(error) => {
            assert_py_err!(Err::<(), _>(error), ["ResultError"], "^EXECUTION_METADATA$");
            false
        }
    };
    let nullif = "nullif(other, \"n\")";
    let (varchar, char) = ((253, 128, 309, 32, 0), (254, 128, 309, 32, 0));
    let (tiny, text) = (
        (252, 16 | 128, 309, 1020, 0),
        (252, 16 | 128, 309, 262_140, 0),
    );
    // Computed: `NULLIF` of the column, the column of a UNION and a value window.
    let (char_value, varchar_value) = ((254, 128, 309, 32, 31), (253, 128, 309, 32, 31));
    let (tiny_value, tiny_union) = ((252, 128, 309, 4080, 31), (252, 16 | 128, 309, 4080, 0));
    let (text_value, enumerated) = ((252, 128, 309, 1_048_560, 31), (254, 256 | 128, 309, 32, 0));
    let set = (254, 2048 | 128, 309, 32, 0);
    let known = [
        varchar,
        char,
        tiny,
        text,
        char_value,
        varchar_value,
        tiny_value,
        tiny_union,
        text_value,
        enumerated,
        set,
    ];
    for (storage, columns, values) in [
        (
            r#"{"kind": "my_varchar", "length": 8}"#,
            // Long text stands in a temporary table as TEXT.
            vec![varchar, varchar_value, text, text_value],
            vec![varchar, varchar_value, text, text_value],
        ),
        (
            r#"{"kind": "my_char", "length": 8}"#,
            // Recovery reads the column as text.
            vec![char, char_value, varchar, varchar_value],
            vec![varchar, char, char_value, varchar_value, text, text_value],
        ),
        (
            r#"{"kind": "my_text", "length": 255}"#,
            vec![tiny, text, tiny_value, tiny_union, text_value],
            vec![
                varchar,
                varchar_value,
                tiny_value,
                tiny_union,
                text,
                text_value,
            ],
        ),
    ] {
        let output = mysql_output(
            "",
            "Text",
            &format!(
                r#"{storage}, "nullable": true, "domain": {{"kind": "text", "max_characters": 8, "encoding": "utf8mb4", "collation": "utf8mb4_0900_bin", "padding": "NO PAD"}}"#
            ),
            nullif,
        );
        for described in known {
            let metadata = |direct, derived| [mysql("direct", direct), mysql("derived", derived)];
            assert_eq!(
                accepts(&output, "mysql_rows", &metadata(described, values[0])),
                columns.contains(&described),
                "{storage} {described:?}"
            );
            assert_eq!(
                accepts(&output, "mysql_rows", &metadata(columns[0], described)),
                values.contains(&described),
                "{nullif} over {storage} {described:?}"
            );
        }
    }
    let types = [
        ("text", 25),
        ("varchar", 1043),
        ("bpchar", 1042),
        ("name", 19),
    ];
    let [text, varchar, ..] = types;
    for (storage, column, values) in [
        (r#"{"kind": "pg_text"}"#, text, vec![text]),
        (
            r#"{"kind": "pg_varchar", "length": null}"#,
            varchar,
            vec![text, varchar],
        ),
        (r#"{"kind": "pg_char", "length": 8}"#, text, vec![text]),
    ] {
        let representation = format!(
            r#"{storage}, "nullable": true, "domain": {{"kind": "text", "max_characters": 8, "encoding": "UTF8", "collation": "C", "padding": "NO PAD"}}"#
        );
        let query = |items: &str| {
            format!("table kin:\n    from rows\n    select key = id, other\nquery result:\n{items}")
        };
        let output = family_output(
            "postgres",
            "Text",
            &representation,
            &query(&format!(
                "    from rows\n    select:\n        direct = other\n        derived = {nullif}\n"
            )),
        );
        let collected = family_output(
            "postgres",
            "Text",
            &representation,
            &query(&format!(
                "    let kids:\n        capture rows\n        from kin\n        where kin.key == rows.id\n        select:\n            direct = other\n            derived = {nullif}\n        order by:\n            key\n    from rows\n    select kids = collect kids\n"
            )),
        );
        let arrays = [("text", 1009), ("varchar", 1015), ("bpchar", 1014)];
        for (array, described) in arrays.into_iter().zip(types) {
            for (direct, derived, expected) in [
                (array, arrays[0], described == column),
                (
                    arrays[usize::from(column == varchar)],
                    array,
                    values.contains(&described),
                ),
            ] {
                let metadata = [
                    pg("kids", ("int8", 20)),
                    pg("direct", direct),
                    pg("derived", derived),
                ];
                assert_eq!(
                    accepts(&collected, "postgres_rows", &metadata),
                    expected,
                    "{storage} {direct:?} {derived:?}"
                );
            }
        }
        for described in types {
            for (route, direct, derived) in [
                (
                    "postgres_rows",
                    [pg("direct", described), pg("derived", text)],
                    [pg("direct", column), pg("derived", described)],
                ),
                (
                    "postgres_adbc",
                    [adbc(0, "direct", described), adbc(1, "derived", text)],
                    [adbc(0, "direct", column), adbc(1, "derived", described)],
                ),
            ] {
                assert_eq!(
                    accepts(&output, route, &direct),
                    described == column,
                    "{route} {storage} {described:?}"
                );
                assert_eq!(
                    accepts(&output, route, &derived),
                    values.contains(&described),
                    "{route} {nullif} over {storage} {described:?}"
                );
            }
        }
    }
}

/// PostgreSQL's `string_agg` returns `text` without a declared width.
#[test]
fn postgres_string_agg_reads_text_of_any_length() {
    use crate::forge::{artifact, contract, emission, supported};
    use pietto_exec::_project::project_execution_template::prepare_live_template;

    let source = "shape Row:\n    id: Int\n    other: Text | None\n    id_key = unique(id)\n\
                  source rows: Row = postgres.table(\"opaque.result.fixture\")\n\
                  query result:\n    from rows\n    select names = string_agg(other, \",\", order by id)\n";
    let contract = contract("postgres", 0, 100, None).replace(
        r#"{"kind": "pg_int8"}, "nullable": true, "domain": {"kind": "int_range", "min": "0", "max": "100"}"#,
        r#"{"kind": "pg_text"}, "nullable": true, "domain": {"kind": "text", "max_characters": 64, "encoding": "UTF8", "collation": "C", "padding": "NO PAD"}"#,
    );
    let outcome = emission(source, &contract, ProjectSQLLiteralPolicy::PreserveLiterals);
    let template =
        prepare_live_template(&artifact(&outcome), None, None, &supported()).expect("compiled");
    let output = prepare_output(&template.artifact.held(), None).expect("verified output");
    let read = |route, meta, value: Row| {
        decode_native_rows(&output, route, Some(&[meta]), &[vec![value]]).map(|(_, rows)| rows)
    };
    let pg = |type_code| {
        NativeMeta::Postgres(PgColumnMeta {
            name: "names".to_owned(),
            type_code,
            null_ok: None,
            precision: None,
            scale: None,
            display_size: None,
            internal_size: None,
        })
    };
    let adbc = |r#type: &str| {
        NativeMeta::Adbc(AdbcColumnMeta {
            ordinal: 0,
            name: "names".to_owned(),
            r#type: r#type.to_owned(),
            // The hexadecimal of `POSTGRESQL:type` and `text`.
            metadata: vec![(
                "504f535447524553514c3a74797065".to_owned(),
                "74657874".to_owned(),
            )],
            nullable: Some(true),
        })
    };
    let long = || Row::Str(PyStr::from("x".repeat(100_000).as_str()));
    for (route, meta) in [("postgres_rows", pg(25)), ("postgres_adbc", adbc("string"))] {
        read(route, meta.clone(), long()).expect("a long text");
        read(route, meta.clone(), Row::None).expect("no rows aggregated");
        for bad in [Row::Str(PyStr::from("a\0")), Row::Bytes(b"a".to_vec())] {
            assert_py_err!(
                read(route, meta.clone(), bad),
                ["ResultError"],
                "^VALUE_DOMAIN$"
            );
        }
    }
    for (route, meta) in [
        ("postgres_rows", pg(1043)),
        ("postgres_adbc", adbc("binary")),
    ] {
        assert_py_err!(
            read(route, meta, long()),
            ["ResultError"],
            "^EXECUTION_METADATA$"
        );
    }
}

#[test]
fn native_decoding_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: Vec<Value> = [
        "../pietto-emit/tests/fixtures/verification_mutants.jsonl",
        "tests/fixtures/render_projects.jsonl",
        "tests/fixtures/binding_projects.jsonl",
        "../pietto-results/tests/fixtures/output_binding.jsonl",
    ]
    .iter()
    .flat_map(|name| {
        std::fs::read_to_string(manifest.join(name))
            .expect("projects")
            .lines()
            .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
            .collect::<Vec<_>>()
    })
    .collect();
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/native_decode.jsonl"))
        .expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("native_decode");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cases, mut failures) = (0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        if items(get(&record, "artifacts")).is_empty() {
            continue;
        }
        let source = projects
            .iter()
            .find(|p| s(get(p, "project")) == project)
            .expect("project");
        let root = base.join(number.to_string());
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, content) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(content)).expect("file");
        }
        let family = s(get(source, "family"));
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        for entry in items(get(&record, "artifacts")) {
            let owner = usize::try_from(int(get(entry, "owner"))).expect("owner");
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let held =
                Artifact::EmissionArtifact(outcome.artifact.clone().expect("artifact")).held();
            let output = prepare_output(&held, None).expect("output");
            let Value::Object(routes) = get(entry, "routes") else {
                panic!("routes")
            };
            for (route, facts) in routes {
                let Key::Str(route) = route else {
                    panic!("route")
                };
                let route = route.as_str().expect("UTF-8");
                let metas: Vec<NativeMeta> =
                    items(get(facts, "metadata")).iter().map(decode).collect();
                let mut check = |name: &str, got: Value, want: &Value| {
                    cases += 1;
                    let mut want = format!("{want:?}");
                    // 0.2.3 gave value 23, a number of 257 digits, the carrier's label in an ADBC
                    // numeric column.
                    if route == "postgres_adbc" && name.ends_with(":23") {
                        want = want.replace("EXECUTION_CARRIER", "VALUE_DOMAIN");
                    }
                    if format!("{got:?}") != want {
                        failures.push(format!(
                            "{project} {owner} {route} {name}:\n  got  {got:?}\n  want {want}"
                        ));
                    }
                };
                for case in items(get(facts, "native")) {
                    let rows: Vec<Vec<Row>> = (items(get(case, "rows")).iter())
                        .map(|row| match row_value(row) {
                            Row::Tuple(values) | Row::List(values) => values,
                            _ => panic!("row"),
                        })
                        .collect();
                    let got = decode_native_rows(&output, route, Some(&metas), &rows)
                        .map(|(_, rows)| rows);
                    check(&s(get(case, "name")), decoded(got), get(case, "want"));
                }
            }
        }
    }
    eprintln!("{cases} decode cases, {} failures", failures.len());
    assert!(
        failures.is_empty(),
        "{} of {cases} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(6)].join("\n")
    );
    assert!(cases >= 6000, "{cases} cases");
}

/// One step of `dump_payloads.steps`, spelled the same way on both sides.
fn step(found: Result<String, (String, String)>) -> String {
    match found {
        Ok(text) => text,
        Err((class, message)) => format!("error {class} {message}"),
    }
}

fn expected_step(value: &Value) -> String {
    let Value::Object(pairs) = value else {
        panic!("step")
    };
    if let Some((_, e)) = pairs
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from("error")))
    {
        let e = items(e);
        return format!("error {} {}", s(&e[0]), s(&e[1]));
    }
    let usage: Vec<i64> = items(get(value, "usage")).iter().map(int).collect();
    let counters: Vec<i64> = items(get(value, "counters")).iter().map(int).collect();
    format!(
        "batch {} usage {usage:?} counters {counters:?}",
        int(get(value, "batch"))
    )
}

fn raised_pair(raise: Raise) -> (String, String) {
    let raised = results_raised(raise);
    (raised.class.to_owned(), raised.message)
}

/// `accept` of a chunk whose collections stand as a count and an array for each child, as the
/// server sends them; `read_batch` takes such rows from the driver.
fn accept(payloads: &mut ExecutionPayloads, chunk: &[Row]) -> Result<ManagedBatch, Raise> {
    let mut children = 0;
    let mut rows = Vec::new();
    for row in chunk {
        let Row::Tuple(cells) = row else {
            return payloads.accept(chunk);
        };
        let (mut cells, mut row) = (cells.iter(), Vec::new());
        for bound in &payloads.producer.fields {
            let Some(cell) = cells.next() else {
                return payloads.accept(chunk);
            };
            let Bound::Nested(nested) = bound else {
                row.push(cell.clone());
                continue;
            };
            let arrays = cells.by_ref().take(nested.children.len());
            let arrays = arrays.map(|array| match array {
                Row::None => Row::Tuple(Vec::new()),
                array => array.clone(),
            });
            let arrays = Row::Tuple(arrays.collect());
            row.push(match cell {
                Row::Int(count) => {
                    children += count.decimal_unlimited().parse::<i64>().expect("a count");
                    arrays
                }
                _ => Row::None,
            });
        }
        row.extend(cells.cloned());
        rows.push(Row::Tuple(row));
    }
    let managed = payloads.accept(&rows)?;
    payloads.children += children;
    Ok(managed)
}

#[test]
fn execution_payloads_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    use pietto_exec::_project::project_execution::MySQLAccess;

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: Vec<Value> = [
        "tests/fixtures/render_projects.jsonl",
        "tests/fixtures/binding_projects.jsonl",
        "../pietto-results/tests/fixtures/output_binding.jsonl",
    ]
    .iter()
    .flat_map(|name| {
        std::fs::read_to_string(manifest.join(name))
            .expect("projects")
            .lines()
            .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
            .collect::<Vec<_>>()
    })
    .collect();
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/payloads.jsonl")).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("payloads");
    let _ = std::fs::remove_dir_all(&base);
    let access = |family: &str| {
        if family == "postgres" {
            Access::PostgresAccess(Arc::new(PostgresAccess {
                host: "127.0.0.1".to_owned(),
                port: 5432,
                database: "d".to_owned(),
                user: "u".to_owned(),
                password: "p".to_owned(),
                sslmode: "disable".to_owned(),
                ca_file: None,
            }))
        } else {
            Access::MySQLAccess(Arc::new(MySQLAccess {
                host: "127.0.0.1".to_owned(),
                port: 3306,
                database: "d".to_owned(),
                user: "u".to_owned(),
                password: "p".to_owned(),
                ca_file: "/ca.pem".to_owned(),
                account: "u@%".to_owned(),
                roles: "NONE".to_owned(),
                verify_identity: true,
                loopback_tls_exception: false,
                transaction_observation: "performance_schema_own_transaction".to_owned(),
            }))
        }
    };
    let (mut cases, mut skipped, mut failures) = (0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        if items(get(&record, "artifacts")).is_empty() {
            continue;
        }
        let source = projects
            .iter()
            .find(|p| s(get(p, "project")) == project)
            .expect("project");
        let root = base.join(number.to_string());
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, content) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(content)).expect("file");
        }
        let family = s(get(source, "family"));
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        for entry in items(get(&record, "artifacts")) {
            let owner = usize::try_from(int(get(entry, "owner"))).expect("owner");
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = Artifact::EmissionArtifact(outcome.artifact.clone().expect("artifact"));
            let held = artifact.held();
            let output = prepare_output(&held, None).expect("output");
            let Value::Object(routes) = get(entry, "routes") else {
                panic!("routes")
            };
            for (route, route_cases) in routes {
                let Key::Str(route) = route else {
                    panic!("route")
                };
                let route = route.as_str().expect("UTF-8");
                let Value::Object(named) = route_cases else {
                    panic!("cases")
                };
                let mut metas: Vec<NativeMeta> = Vec::new();
                for (name, case) in named {
                    let Key::Str(name) = name else { panic!("name") };
                    let name = name.as_str().expect("UTF-8");
                    let Value::Object(fields) = case else {
                        panic!("case")
                    };
                    let field = |key: &str| {
                        fields
                            .iter()
                            .find(|(k, _)| *k == Key::Str(PyStr::from(key)))
                            .map(|(_, v)| v)
                    };
                    if field("decode").is_some() {
                        skipped += 1;
                        continue;
                    }
                    // `max_bytes` reuses the description of `default` (sorted before it).
                    if let Some(m) = field("metadata") {
                        metas = items(m).iter().map(decode).collect();
                    }
                    let chunks: Vec<Vec<Row>> = field("rows").map_or(Vec::new(), |rows| {
                        items(rows)
                            .iter()
                            .map(|chunk| items(chunk).iter().map(row_value).collect())
                            .collect()
                    });
                    let mut limits = ExecutionLimits::default();
                    match name {
                        "max_rows" => limits.max_rows = 2,
                        "batch_rows" => limits.batch_rows = 1,
                        "batch_bytes" => limits.batch_bytes = 1,
                        "max_bytes" => limits.max_bytes = int(field("max_bytes").expect("max")),
                        _ => {}
                    }
                    let plain = route == "projection";
                    let request = prepare_execution(
                        &artifact,
                        access(&family),
                        Arc::new(limits),
                        "stable",
                        None,
                        None,
                        (!plain).then(|| output.clone()),
                        None,
                        "",
                        None,
                        None,
                    );
                    let mut found = Vec::new();
                    match request {
                        Err(raised) => {
                            found.push(step(Err((raised.class.to_owned(), raised.message))))
                        }
                        Ok(request) => {
                            let made = match (route, name) {
                                (_, "foreign") => {
                                    let other = prepare_output(&held, None).expect("output");
                                    bind_stored_output(&other, route).and_then(|producer| {
                                        ExecutionPayloads::new(
                                            &request,
                                            Some(&[][..]),
                                            Some(producer),
                                        )
                                    })
                                }
                                ("postgres_rows" | "projection", _) => {
                                    ExecutionPayloads::new(&request, Some(metas.as_slice()), None)
                                }
                                _ => decode_native_rows(
                                    request.output.as_ref().expect("output"),
                                    route,
                                    Some(metas.as_slice()),
                                    &[],
                                )
                                .and_then(|(producer, _)| {
                                    ExecutionPayloads::new(&request, Some(&[][..]), Some(producer))
                                }),
                            };
                            match made {
                                Err(raise) => found.push(step(Err(raised_pair(raise)))),
                                Ok(mut payloads) => {
                                    for chunk in &chunks {
                                        found.push(step(match accept(&mut payloads, chunk) {
                                            Ok(managed) => Ok(format!(
                                                "batch {} usage {:?} counters {:?}",
                                                managed._batch.as_ref().map_or(0, |b| b.num_rows()),
                                                vec![managed.usage.0, managed.usage.1],
                                                vec![
                                                    payloads.rows,
                                                    payloads.batches,
                                                    payloads.bytes,
                                                    payloads.children
                                                ]
                                            )),
                                            Err(raise) => Err(raised_pair(raise)),
                                        }));
                                    }
                                }
                            }
                        }
                    }
                    let want: Vec<String> = items(field("steps").expect("steps"))
                        .iter()
                        .map(expected_step)
                        .collect();
                    cases += want.len();
                    if found != want {
                        failures.push(format!(
                            "{project} {owner} {route} {name}:\n  got  {found:?}\n  want {want:?}"
                        ));
                    }
                }
            }
        }
    }
    eprintln!(
        "{cases} payload steps, {skipped} skipped, {} failures",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(6)].join("\n")
    );
    assert!(cases >= 3000, "{cases} steps");
}
