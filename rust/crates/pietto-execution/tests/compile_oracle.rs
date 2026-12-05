//! `compile_query` (and the `sqlite_file` route's `execution_facts`) against the oracle over every
//! exec baseline input that compiles a query: `tools/execution/dump_compile.py` wrote
//! `tests/fixtures/compile.vectors` (or `PIETTO_COMPILE_VECTORS`); the inputs are read from the
//! sandbox's `baseline/`. A compiled query is also exported, and its bundle loaded under its own
//! records, a wrong pin, a wrong compatibility and less its last byte.

use pietto_execution::execution::_errors::Failure;
use pietto_execution::execution::{_query, _sqlite};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};
use sha2::{Digest, Sha256};

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(items) = line else {
        panic!("not an object")
    };
    items
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn s(text: &str) -> Json {
    Json::Str(PyStr::from(text))
}

fn opt(text: &Option<String>) -> Json {
    text.as_deref().map_or(Json::Null, s)
}

fn int(n: i64) -> Json {
    Json::Int(PyInt::from(n))
}

fn sha(bytes: &[u8]) -> Json {
    s(&Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>())
}

fn triple((a, b, c): &(String, String, bool)) -> Json {
    Json::Array(vec![s(a), s(b), Json::Bool(*c)])
}

fn facts(f: &_sqlite::SQLiteExecutionFacts) -> Json {
    let source = |t: &_sqlite::SQLiteSourceTable| {
        let field = |f: &_sqlite::SQLiteSourceField| {
            Json::Array(vec![
                s(&f.column),
                s(&f.tag),
                Json::Bool(f.nullable),
                f.bounds
                    .map_or(Json::Null, |(lo, hi)| Json::Array(vec![int(lo), int(hi)])),
                f.max_characters.map_or(Json::Null, int),
            ])
        };
        let key = |(positions, distinct): &(Vec<i64>, bool)| {
            Json::Array(vec![
                Json::Array(positions.iter().copied().map(int).collect()),
                Json::Bool(*distinct),
            ])
        };
        Json::Array(vec![
            s(&t.name),
            Json::Array(t.fields.iter().map(|f| field(f)).collect()),
            Json::Array(t.keys.iter().map(key).collect()),
        ])
    };
    Json::Array(vec![
        Json::Array(f.sources.iter().map(|t| source(t)).collect()),
        s(&f.sql),
        Json::Array(f.result.iter().map(triple).collect()),
        Json::Array(f.uses.iter().copied().map(int).collect()),
        Json::Array(f.parameters.iter().map(triple).collect()),
        Json::Bool(f.joined),
        Json::Bool(f.aggregated),
    ])
}

/// A compiled or loaded query as the dump writes it.
fn query(q: &_query::CompiledQuery) -> Json {
    Json::Array(vec![
        s("query"),
        s(&q._origin),
        s(&q._module),
        s(&q._kind),
        s(&q._name),
        s(&q._dialect),
        s(&q._release),
        s(&q._literal_policy),
        Json::Array(q._slots.iter().map(|t| s(t)).collect()),
        Json::Array(q._parameters.iter().map(triple).collect()),
        q._main_emits.map_or(Json::Null, Json::Bool),
        q._emission.as_deref().map_or(Json::Null, sha),
        match &q._template {
            _query::Template::SQLite(_) => facts(&_sqlite::execution_facts(&q._template).unwrap()),
            _ => Json::Null,
        },
    ])
}

fn rejected(f: &Failure) -> Json {
    Json::Array(vec![
        s("request_rejected"),
        s(&f.code),
        s(&f.category),
        opt(&f.detail),
        opt(&f.phase),
        opt(&f.sqlstate),
        opt(&f.cause),
    ])
}

#[test]
fn compile_query_matches_the_oracle() {
    let path = std::env::var("PIETTO_COMPILE_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/compile.vectors"
        )
        .to_owned()
    });
    let baseline = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../baseline");
    let text = std::fs::read_to_string(&path).unwrap();
    // `supported_compatibility()`: the schema versions and a code identity of the right shape (the
    // identity is the build's own; R-W9-26 masks it where it is printed).
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    let (mut equal, mut differ) = (0, Vec::new());
    for (number, raw) in text.lines().enumerate() {
        let line = pyvalue::json_read::loads(&PyStr::from(raw), &mut Default::default()).unwrap();
        let Json::Str(input) = get(&line, "input") else {
            panic!("input")
        };
        let args = get(&line, "args");
        let arg = |key: &str| match get(args, key) {
            Json::Str(text) => Value::Str(text.clone()),
            _ => panic!("arg {key}"),
        };
        let policy = match args {
            Json::Object(items)
                if items.iter().any(
                    |(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some("literal_policy")),
                ) =>
            {
                arg("literal_policy")
            }
            _ => Value::Str(PyStr::from("preserve")),
        };
        // The harness's exec driver compiles with the input directory as the working directory.
        std::env::set_current_dir(baseline.join(input.as_str().unwrap())).unwrap();
        let compiled = _query::compile_query(
            &arg("project"),
            &arg("module"),
            &arg("kind"),
            &arg("name"),
            &arg("dialect"),
            &arg("emission_contract"),
            &policy,
            &supported,
        );
        let mut got = vec![(
            "out",
            match &compiled {
                Ok(q) => query(q),
                Err(_query::CompileQueryError::CompileRejected(e)) => Json::Array(vec![
                    s("compile_rejected"),
                    s(&e.status),
                    sha(&e.emission),
                    s(&e.text),
                ]),
                Err(_query::CompileQueryError::RequestRejected(e)) => rejected(&e.failure),
            },
        )];
        if let Ok(q) = compiled {
            let object = Value::Object(Instance::CompiledQuery(q));
            match _query::export_bundle(&object) {
                Err(e) => got.push(("export", rejected(&e.failure))),
                Ok(bundle) => {
                    got.push((
                        "export",
                        Json::Array(vec![
                            s("bundle"),
                            sha(&bundle.payload),
                            int(i64::try_from(bundle.payload.len()).unwrap()),
                            s(&bundle.pin),
                            s(&bundle.producer),
                            s(&bundle.compatibility),
                        ]),
                    ));
                    let text = |t: &str| Value::Str(PyStr::from(t));
                    let (payload, short) = (
                        Value::Bytes(bundle.payload.clone()),
                        Value::Bytes(bundle.payload[..bundle.payload.len() - 1].to_vec()),
                    );
                    let (pin, wrong_pin) = (text(&bundle.pin), text(&"0".repeat(64)));
                    let (compatibility, wrong) =
                        (text(&bundle.compatibility), text(&"f".repeat(64)));
                    let producer = text(&bundle.producer);
                    let loads = [
                        (&payload, &pin, &compatibility),
                        (&payload, &wrong_pin, &compatibility),
                        (&payload, &pin, &wrong),
                        (&short, &pin, &compatibility),
                    ]
                    .map(|(payload, pin, compatibility)| {
                        match _query::load_bundle(
                            payload,
                            pin,
                            &producer,
                            compatibility,
                            &supported,
                        ) {
                            Ok(q) => query(&q),
                            Err(e) => rejected(&e.failure),
                        }
                    });
                    got.push(("load", Json::Array(loads.into())));
                }
            }
        }
        let want: Vec<(&str, Json)> = ["out", "export", "load"]
            .into_iter()
            .filter_map(|key| match &line {
                Json::Object(items) => items
                    .iter()
                    .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
                    .map(|(_, v)| (key, v.clone())),
                _ => None,
            })
            .collect();
        if got == want {
            equal += 1;
        } else {
            let kind = |v: &Json| match v {
                Json::Array(items) => match (items.first(), items.get(1)) {
                    (Some(Json::Str(a)), Some(Json::Str(b))) => {
                        format!(
                            "{}:{}",
                            a.as_str().unwrap_or_default(),
                            b.as_str().unwrap_or_default()
                        )
                    }
                    _ => "?".to_owned(),
                },
                _ => "?".to_owned(),
            };
            *kinds
                .entry(format!(
                    "{:?} {} -> {}",
                    get(args, "dialect"),
                    kind(&want.last().unwrap().1),
                    kind(&got.last().unwrap().1)
                ))
                .or_default() += 1;
            differ.push(format!(
                "line {}: {}\n  rust: {got:?}",
                number + 1,
                &raw[..raw.len().min(600)]
            ));
        }
    }
    for d in differ.iter().take(8) {
        eprintln!("{d}");
    }
    eprintln!(
        "compile_query: {equal} equal, {} differ: {kinds:#?}",
        differ.len()
    );
    assert!(differ.is_empty());
}
