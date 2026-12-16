//! `tests/test_execution_compiled_bundle.py` (base `c32efdd`), the native MySQL bundles forged on
//! the wire: records rewritten and canonically encoded again under their own pin (Python's
//! `_numeric_rewritten`/`_reencoded`), refused by compiled replay (`emit_compiled`), its template
//! (`prepare_compiled_template`) and the public `load_bundle`. Each body's inputs are what
//! `_pietto_sql_emission.build_case` received (`stage2/prep/l5fp-exec2/dump_wire.py` under the
//! 0.2.3 oracle -> `tests/fixtures/forge_l5fp_exec2.json`), compiled here through `compile_query`.
//! The tests' observation halves read `_pietto_sql_emission_pure_boundary`, a Python test-side
//! reader of the exported observation document with no product counterpart: not ported.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::EmissionArtifact;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_template::prepare_compiled_template;
use pietto_exec::_project::project_public_execution::emit_live;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_execution::execution::_query::{
    CompileQueryError, CompiledQuery, Template, compile_query, export_bundle, load_bundle,
};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Scalar, ScalarValue, SchemaError, VERSIONS, Value as W, content_pin, decode,
    encode, fields_of,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn fixture(key: &str) -> Json {
    let text = include_str!("../fixtures/forge_l5fp_exec2.json");
    let Json::Object(pairs) =
        pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default())
            .expect("fixture JSON")
    else {
        panic!("not an object")
    };
    (pairs.into_iter())
        .find(|(k, _)| *k == Key::Str(PyStr::from(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn get<'a>(value: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    (pairs.iter())
        .find(|(k, _)| *k == Key::Str(PyStr::from(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn s(value: &Json) -> String {
    let Json::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

/// `supported_compatibility()`.
pub fn supported() -> Vec<W> {
    (VERSIONS.iter())
        .map(|v| W::Int(*v))
        .chain([W::Str("0".repeat(64))])
        .collect()
}

/// One built native bundle: `build_compiled(artifact)`'s payload, producer and compatibility,
/// and the live artifact's SQL.
pub struct Built {
    pub payload: Vec<u8>,
    pub producer: String,
    pub compatibility: Vec<W>,
    pub sql: Vec<u8>,
}

/// The dumped case `key` compiled through `compile_query`, its `main.pietto` rewritten by `main`.
pub fn compiled(
    key: &str,
    main: impl Fn(&str) -> String,
) -> Result<Arc<CompiledQuery>, CompileQueryError> {
    let (root, kind, policy) = project(key, main);
    compile_query(
        &text(root.to_str().expect("UTF-8")),
        &text("main.pietto"),
        &text(&kind),
        &text("result"),
        &text("mysql"),
        &text("contract.json"),
        &text(policy),
        &supported(),
    )
}

/// The same project's live emission (`composition.emit_live`, `probe.build_case`): the
/// outcome's project artifact (`outcome.artifact`, an `EmissionArtifact`).
pub fn emitted(key: &str, main: impl Fn(&str) -> String) -> Option<Arc<dyn EmissionArtifact>> {
    let (root, kind, policy) = project(key, main);
    let (outcome, ..) = emit_live(
        &PyStr::from(root.to_str().expect("UTF-8")),
        &PyStr::from("main.pietto"),
        &kind,
        &PyStr::from("result"),
        "mysql",
        &PyStr::from("contract.json"),
        policy,
    )
    .unwrap_or_else(|e| panic!("emit_live {key}: {e:?}"));
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("a project emission")
    };
    outcome.artifact.clone()
}

/// The dumped case `key` written as a project: (root, kind, policy).
fn project(key: &str, main: impl Fn(&str) -> String) -> (PathBuf, String, &'static str) {
    let case = fixture(key);
    assert_eq!(s(get(&case, "status")), "VERIFIED");
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-l5fp-exec2-wire-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("project dir");
    let config = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
    std::fs::write(root.join("pietto.toml"), config).expect("pietto.toml");
    std::fs::write(root.join("contract.json"), s(get(&case, "contract"))).expect("contract");
    let Json::Object(files) = get(&case, "files") else {
        panic!("files")
    };
    for (name, body) in files {
        let Key::Str(name) = name else {
            panic!("a name")
        };
        let name = name.as_str().expect("UTF-8");
        let body = if name == "main.pietto" {
            main(&s(body))
        } else {
            s(body)
        };
        std::fs::write(root.join(name), body).expect("module");
    }
    let policy = match s(get(&case, "policy")).as_str() {
        "bind_safe_literals" => "bind-safe",
        _ => "preserve",
    };
    (root, s(get(&case, "kind")), policy)
}

/// The dumped case `key` compiled through `compile_query` and exported (`export_bundle`).
pub fn built(key: &str) -> Built {
    built_with(key, str::to_owned)
}

fn built_with(key: &str, main: impl Fn(&str) -> String) -> Built {
    let query = compiled(key, main).unwrap_or_else(|_| panic!("compile_query {key}"));
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    let sql = template.artifact.fields().rendered().sql.clone();
    let bundle = export_bundle(&Value::Object(Instance::CompiledQuery(query.clone())))
        .unwrap_or_else(|_| panic!("export_bundle {key}"));
    let compatibility = decode(&bundle.payload).expect("decode").compatibility;
    Built {
        payload: bundle.payload.clone(),
        producer: bundle.producer.clone(),
        compatibility,
        sql,
    }
}

/// `_reencoded(payload, change)`: `change` applied to every record, encoded again canonically.
fn reencoded(payload: &[u8], change: impl Fn(&Record) -> Record) -> Vec<u8> {
    let mut description = decode(payload).expect("decode");
    for (_, records) in &mut description.members {
        *records = records.iter().map(&change).collect();
    }
    encode(&description).expect("encode")
}

/// `_with_field(record, name, value)`.
pub fn with_field(record: &Record, name: &str, value: W) -> Record {
    let index = (fields_of(&record.address.kind).expect("a kind").iter())
        .position(|f| *f == name)
        .expect("a field");
    let mut values = record.values.clone();
    values[index] = value;
    Record {
        address: record.address.clone(),
        values,
    }
}

pub fn field<'a>(record: &'a Record, name: &str) -> &'a W {
    record.get(name).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

pub fn pair(kind: &str, operator: &str) -> W {
    W::Tuple(vec![W::Str(kind.to_owned()), W::Str(operator.to_owned())])
}

fn address(kind: &str, position: i64) -> W {
    W::Address(Address {
        kind: kind.to_owned(),
        position,
    })
}

fn int(value: i64) -> W {
    W::Scalar(Scalar {
        tag: "Int".to_owned(),
        value: ScalarValue::Int(value),
    })
}

/// `load_compiled(payload, expected_pin=content_pin(payload), accepted_producer=,
/// accepted_compatibility=)` (`_numeric_loaded(artifact, rewrite)`).
pub fn loaded(
    built: &Built,
    payload: &[u8],
) -> Result<Arc<pietto_project_core::_project::model::CompiledProjectInput>, SchemaError> {
    load_compiled(
        payload,
        &content_pin(payload).expect("pin"),
        &built.producer,
        &built.compatibility,
        &supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        &ExecArtifactPortImpl,
    )
}

/// Compiled replay and its template over `payload` (loaded under its own pin): each one's
/// `CompiledError` text, or `None` when it accepts; replay's SQL when it accepts.
fn replays(built: &Built, payload: &[u8]) -> [Result<Vec<u8>, String>; 2] {
    let root = loaded(built, payload).unwrap_or_else(|e| panic!("load_compiled: {e:?}"));
    let emitted = match emit_compiled(&root, &[], None, &ExecArtifactPortImpl) {
        Ok((artifact, _)) => Ok(artifact.rendered.sql.clone()),
        Err(SchemaError::Compiled(error)) => Err(error.0),
        Err(other) => panic!("not a CompiledError: {other:?}"),
    };
    let template = match prepare_compiled_template(&root, &supported()) {
        Ok(_) => Ok(Vec::new()),
        Err(raised) => {
            assert_eq!(raised.class, "CompiledError", "{raised:?}");
            Err(raised.message)
        }
    };
    [emitted, template]
}

/// `load_bundle(payload, expected_pin=, accepted_producer=, accepted_compatibility=[-1])`:
/// `None`, or the refusal's (code, detail).
fn public(built: &Built, payload: &[u8]) -> Option<(String, Option<String>)> {
    let compatibility = match built.compatibility.last() {
        Some(W::Str(text)) => text.clone(),
        other => panic!("a compatibility record: {other:?}"),
    };
    load_bundle(
        &Value::Bytes(payload.to_vec()),
        &text(&content_pin(payload).expect("pin")),
        &text(&built.producer),
        &text(&compatibility),
        &supported(),
    )
    .err()
    .map(|e| (e.failure.code.clone(), e.failure.detail.clone()))
}

/// The untouched bundle: replay renders the live artifact's SQL, and every reader accepts it.
pub fn untouched(built: &Built) {
    let [emitted, template] = replays(built, &built.payload);
    assert_eq!(emitted.expect("replay"), built.sql);
    template.expect("template");
    assert_eq!(public(built, &built.payload), None);
}

/// `_assert_bundle_loads_or_refused(built, payload, True)` with `detail` in place of
/// `COMPILED_PHYSICAL_DOMAIN`: replay and its template refuse it, `load_bundle` as PIE-R1004.
fn refused(built: &Built, payload: &[u8], detail: &str) {
    for replay in replays(built, payload) {
        assert_eq!(replay.err().as_deref(), Some(detail));
    }
    assert_eq!(
        public(built, payload),
        Some(("PIE-R1004".to_owned(), Some(detail.to_owned())))
    );
}

/// tests/test_execution_compiled_bundle.py::test_tampered_mysql_sum_cell_argument_fails_compiled_replay
#[test]
fn test_tampered_mysql_sum_cell_argument_fails_compiled_replay() {
    let built = built("numeric/sum_smallint");
    untouched(&built);
    let aggregate = |record: &Record, name: &str| {
        record.address.kind == "aggregate_value" && record.values[0] == W::Str(name.to_owned())
    };
    let description = decode(&built.payload).expect("decode");
    let smallint: Vec<_> = (description.records())
        .filter(|r| aggregate(r, "min"))
        .map(|r| field(r, "arguments").clone())
        .collect();
    let [smallint] = &smallint[..] else {
        panic!("one min")
    };
    let payload = reencoded(&built.payload, |record| {
        if aggregate(record, "sum") {
            with_field(record, "arguments", smallint.clone())
        } else {
            record.clone()
        }
    });
    for replay in replays(&built, &payload) {
        assert_eq!(replay.err().as_deref(), Some("COMPILED_AGGREGATE_ARGUMENT"));
    }
}

/// tests/test_execution_compiled_bundle.py::test_a_negative_mysql_lpad_width_literal_fails_compiled_and_pure_readers
#[test]
fn test_a_negative_mysql_lpad_width_literal_fails_compiled_and_pure_readers() {
    let built = built("lpad/negative");
    untouched(&built);
    let payload = reencoded(&built.payload, |record| {
        if record.address.kind == "literal" && *field(record, "value") == int(256) {
            with_field(record, "value", int(-1))
        } else {
            record.clone()
        }
    });
    assert_ne!(payload, built.payload);
    refused(&built, &payload, "COMPILED_PHYSICAL_DOMAIN");
}

/// tests/test_execution_compiled_bundle.py::test_tampered_mysql_checked_int_cells_fail_compiled_and_pure_readers
#[test]
fn test_tampered_mysql_checked_int_cells_fail_compiled_and_pure_readers() {
    for (shape, reader, operand) in [
        // The comparison reads the `+` first, or the `+` reads `n` first.
        (
            "shared_operation",
            address("operation", 1),
            address("operation", 0),
        ),
        (
            "nonnull_operand",
            address("operation", 0),
            address("read", 2),
        ),
    ] {
        let built = built(&format!("numeric/{shape}"));
        untouched(&built);
        let payload = reencoded(&built.payload, |record| {
            if W::Address(record.address.clone()) != reader {
                return record.clone();
            }
            let W::Tuple(operands) = field(record, "operands") else {
                panic!("operands")
            };
            with_field(
                record,
                "operands",
                W::Tuple(vec![operand.clone(), operands[1].clone()]),
            )
        });
        for replay in replays(&built, &payload) {
            assert_eq!(
                replay.err().as_deref(),
                Some("COMPILED_PHYSICAL_DOMAIN"),
                "{shape}"
            );
        }
        assert_eq!(
            public(&built, &payload),
            Some((
                "PIE-R1004".to_owned(),
                Some("COMPILED_PHYSICAL_DOMAIN".to_owned())
            )),
            "{shape}"
        );
    }

    // The same source column may occur in different places, even when
    // the generated SQL reads the same value twice. Each read is its own site.
    let with_body = |body: &str| {
        built_with("numeric/nonnull_operand", |source| {
            let (header, _) = source.split_once("    select:").expect("projection");
            format!("{header}{body}\n")
        })
    };
    for body in [
        "    select s = n + b, n",
        "    let bumped = n + b\n    select first = bumped, second = bumped",
        "    let partitioned = window(partition by n)\n    select:\n        n\n        num = count(n) window partitioned\n        greatest = max(n) window partitioned",
    ] {
        untouched(&with_body(body));
    }
    let repeated = with_body("    select s = n + n, n, same = n");
    untouched(&repeated);
    let payload = reencoded(&repeated.payload, |record| {
        if record.address.kind == "operation" {
            let W::Tuple(inputs) = field(record, "operands") else {
                panic!("operands")
            };
            assert_ne!(inputs[0], inputs[1]);
            with_field(record, "operands", W::Tuple(vec![inputs[0].clone(); 2]))
        } else {
            record.clone()
        }
    });
    assert_ne!(payload, repeated.payload);
    refused(&repeated, &payload, "COMPILED_PHYSICAL_DOMAIN");
}

/// tests/test_execution_compiled_bundle.py::test_mysql_cell_operations_reused_in_their_row_fail_compiled_and_pure_readers
#[test]
fn test_mysql_cell_operations_reused_in_their_row_fail_compiled_and_pure_readers() {
    // `_REUSED`: shape -> (victim, shared) operators (the bodies are in the fixture).
    let reused = [
        (
            "capture_read_in_a_comparison",
            ("comparison", "=="),
            ("scalar", "scalar"),
        ),
        (
            "date_of_in_a_comparison",
            ("comparison", "=="),
            ("scalar_call", "date_of"),
        ),
        (
            "lpad_in_a_comparison",
            ("comparison", "=="),
            ("scalar_call", "lpad"),
        ),
        (
            "lpad_in_len",
            ("scalar_call", "len"),
            ("scalar_call", "lpad"),
        ),
        (
            "lpad_in_lower",
            ("scalar_call", "lower"),
            ("scalar_call", "lpad"),
        ),
        (
            "lpad_twice_in_its_row",
            ("scalar_call", "lpad"),
            ("scalar_call", "lpad"),
        ),
        (
            "now_in_a_comparison",
            ("comparison", ">"),
            ("scalar_call", "now"),
        ),
        (
            "now_in_hour",
            ("scalar_call", "hour"),
            ("scalar_call", "now"),
        ),
        (
            "now_of_date_of_in_hour",
            ("scalar_call", "hour"),
            ("scalar_call", "now"),
        ),
    ];
    for (shape, victim, shared) in reused {
        let merged = victim == shared;
        let built = built(&format!("reused/{shape}"));
        let description = decode(&built.payload).expect("decode");
        let operations: Vec<_> = (description.records())
            .filter(|r| r.address.kind == "operation")
            .collect();
        let with = |operator: (&str, &str)| -> Vec<W> {
            (operations.iter())
                .filter(|r| *field(r, "operator") == pair(operator.0, operator.1))
                .map(|r| W::Address(r.address.clone()))
                .collect()
        };
        let targets = with(shared);
        let target = if merged {
            targets.first()
        } else {
            targets.last()
        }
        .expect("a shared operation")
        .clone();
        let reader = with(victim).last().expect("a victim").clone();
        fn renamed(value: &W, reader: &W, target: &W) -> W {
            match value {
                W::Tuple(items) => {
                    W::Tuple(items.iter().map(|v| renamed(v, reader, target)).collect())
                }
                _ if value == reader => target.clone(),
                _ => value.clone(),
            }
        }
        let reuse = |record: &Record| {
            let own = W::Address(record.address.clone()) == reader;
            if merged && !own {
                let values = (record.values.iter())
                    .map(|v| renamed(v, &reader, &target))
                    .collect();
                return Record {
                    address: record.address.clone(),
                    values,
                };
            }
            if merged || !own {
                return record.clone();
            }
            let W::Tuple(operands) = field(record, "operands") else {
                panic!("operands")
            };
            let operands = std::iter::once(target.clone())
                .chain(operands[1..].iter().cloned())
                .collect();
            with_field(record, "operands", W::Tuple(operands))
        };
        untouched(&built);
        refused(
            &built,
            &reencoded(&built.payload, reuse),
            "COMPILED_PHYSICAL_DOMAIN",
        );
    }
}

/// tests/test_execution_compiled_bundle.py::test_a_tampered_mysql_typed_bundle_fails_replay_and_load_bundle
#[test]
fn test_a_tampered_mysql_typed_bundle_fails_replay_and_load_bundle() {
    let built = built("typed/twice");
    untouched(&built);
    // `_swapped_comparison`: a comparison that reads the parameter on its right reads it left.
    let swapped = |record: &Record| {
        if record.address.kind == "operation"
            && matches!(field(record, "operator"), W::Tuple(o) if o[0] == W::Str("comparison".into()))
            && matches!(field(record, "operands"), W::Tuple(o)
                if matches!(&o[1], W::Address(a) if a.kind == "parameter_read"))
        {
            let W::Tuple(operands) = field(record, "operands") else {
                unreachable!()
            };
            let swapped = vec![operands[1].clone(), operands[0].clone()];
            return with_field(record, "operands", W::Tuple(swapped));
        }
        record.clone()
    };
    // `_claimed(kind, name, value)`: every record of `kind` claims `value` for `name`.
    let claimed = |kind: &'static str, name: &'static str, value: &'static str| {
        move |record: &Record| {
            if record.address.kind == kind {
                with_field(record, name, W::Str(value.to_owned()))
            } else {
                record.clone()
            }
        }
    };
    refused(
        &built,
        &reencoded(&built.payload, swapped),
        "COMPILED_PHYSICAL_DOMAIN",
    );
    refused(
        &built,
        &reencoded(&built.payload, claimed("parameter", "tag", "Timestamp")),
        "COMPILED_PHYSICAL_DOMAIN",
    );
    refused(
        &built,
        &reencoded(
            &built.payload,
            claimed("native_use", "physical", "my_datetime"),
        ),
        "COMPILED_PLAN_USES",
    );
}

/// tests/test_execution_compiled_bundle.py::test_tampered_mysql_s03_forms_fail_compiled_and_pure_readers
#[test]
fn test_tampered_mysql_s03_forms_fail_compiled_and_pure_readers() {
    // `_s03_record_edit(kind, name, change)` over `_S03_TAMPERS`' forms.
    type Edit = fn(&W) -> Option<W>;
    let operator = |from: (&str, &str), to: (&str, &str)| (pair(from.0, from.1), pair(to.0, to.1));
    let negated: Edit = |value| match value {
        W::Scalar(Scalar {
            tag,
            value: ScalarValue::Int(v),
        }) if tag == "Int" => Some(int(-v)),
        _ => None,
    };
    // (tamper, form, record kind, field, change of the field's value)
    type Tamper = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        Box<dyn Fn(&W) -> Option<W>>,
    );
    let tampers: Vec<Tamper> = vec![
        (
            "join_kind",
            "J1",
            "join",
            "kind",
            Box::new(|_| Some(W::Str("full".into()))),
        ),
        {
            let (from, to) = operator(("comparison", "=="), ("comparison", ">="));
            (
                "on_operator",
                "J2",
                "operation",
                "operator",
                Box::new(move |v| (*v == from).then(|| to.clone())),
            )
        },
        {
            let (from, to) = operator(("comparison", ">"), ("comparison", ">="));
            (
                "test_operator",
                "C3",
                "operation",
                "operator",
                Box::new(move |v| (*v == from).then(|| to.clone())),
            )
        },
        {
            let (from, to) = operator(("null_test", "is_null"), ("null_test", "is_not_null"));
            (
                "null_test_negated",
                "C2",
                "operation",
                "operator",
                Box::new(move |v| (*v == from).then(|| to.clone())),
            )
        },
        {
            let (from, to) = operator(("comparison", ">"), ("comparison", ">="));
            (
                "g7_test_operator",
                "T1",
                "operation",
                "operator",
                Box::new(move |v| (*v == from).then(|| to.clone())),
            )
        },
        {
            let (from, to) = operator(("null_test", "is_null"), ("null_test", "is_not_null"));
            (
                "g7_null_test_negated",
                "T5",
                "operation",
                "operator",
                Box::new(move |v| (*v == from).then(|| to.clone())),
            )
        },
        (
            "g7_negative_literal_under_minus",
            "T3",
            "literal",
            "value",
            Box::new(negated),
        ),
        (
            "s03_negative_literal",
            "C3",
            "literal",
            "value",
            Box::new(negated),
        ),
        {
            let (from, to) = operator(("unary", "-"), ("unary", "+"));
            (
                "g7_literal_sign",
                "T3",
                "operation",
                "operator",
                Box::new(move |v| (*v == from).then(|| to.clone())),
            )
        },
    ];
    for (tamper, form, kind, name, change) in tampers {
        let built = built(&format!("s03/{form}"));
        let [emitted, _] = replays(&built, &built.payload);
        assert_eq!(emitted.expect("replay"), built.sql, "{tamper}");
        let payload = reencoded(&built.payload, |record| {
            if record.address.kind != kind {
                return record.clone();
            }
            match change(field(record, name)) {
                Some(changed) => with_field(record, name, changed),
                None => record.clone(),
            }
        });
        assert_ne!(payload, built.payload, "{tamper}");
        let replay = loaded(&built, &payload)
            .and_then(|root| emit_compiled(&root, &[], None, &ExecArtifactPortImpl));
        assert!(
            matches!(replay, Err(SchemaError::Compiled(_))),
            "{tamper}: {:?}",
            replay.map(|_| ())
        );
    }
}
