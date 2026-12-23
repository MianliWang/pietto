//! The public execution composition's compile and bundle functions
//! (`project_public_execution`: `emit_live`, `live_template`, `query_facts`, `export_facts`,
//! `accept_bundle`, `bundle_template`) against the oracle, as `tools/exec2/dump_bundle_facts.py`
//! (191f0eed) recorded them over the inputs of the `project.emit.bundle::compile-query-export`
//! cells: the emission status and `main_emits`, the live template's query facts, the export
//! facts (pin, producer, compatibility, payload length; the pin is the payload's content pin),
//! the accepted bundle's template facts, and five refusals of the caller's records.
//! `PIETTO_BUNDLE_FACTS=<file>` runs the full dump; the fixture is every fifth input.
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.
#![recursion_limit = "1024"]

use std::path::PathBuf;

use pietto_exec::_project::project_public_execution::{
    accept_bundle, bundle_template, emit_live, export_facts, live_template, query_facts,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{Value as CompiledValue, content_pin};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|pair| &pair.1)
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect())
}

fn error(raised: &Raised) -> Value {
    list([text(raised.class), text(&raised.message)])
}

/// `attempt`'s `{"value": ...}` or `{"error": [class, text]}`.
fn attempt<T>(result: Result<T, Raised>, value: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(v) => Value::Object(vec![(Key::Str(PyStr::from("value")), value(v))]),
        Err(raised) => Value::Object(vec![(Key::Str(PyStr::from("error")), error(&raised))]),
    }
}

fn facts(facts: pietto_emit::_project::project_duckdb_emission::TemplateFacts) -> Value {
    let (module, kind, name, family, release, policy, slots, parameters) = facts;
    list([
        text(module.as_str().unwrap()),
        text(&kind),
        text(&name),
        text(&family),
        text(&release),
        text(&policy),
        list(slots.iter().map(|tag| text(tag))),
        list(
            (parameters.iter())
                .map(|(name, tag, nullable)| list([text(name), text(tag), Value::Bool(*nullable)])),
        ),
    ])
}

fn compatibility_of(line: &Value) -> Vec<CompiledValue> {
    let Some(Value::Array(items)) = get(line, "compatibility") else {
        panic!("compatibility")
    };
    (items.iter())
        .map(|item| match item {
            Value::Int(i) => CompiledValue::Int(i.decimal_unlimited().parse().expect("i64")),
            other => CompiledValue::str(&s(other)),
        })
        .collect()
}

/// These recorded refusals now export under the dump's compatibility
/// identity. Keep each exact payload and all five independent refusal checks.
fn admitted_mysql(id: &str) -> Option<Value> {
    let (kind, length, pin, producer) = match id {
        "project/V_row_blocked/bool_comparison/mysql" => (
            "table",
            17559,
            "583a0d920bc980d0aaa8ff4f37ea931288c100c3c26e947da4f6bd376a3f3d5e",
            "92bdcb9e29c6922b038f87b6365069210920fd5e80665fcc86654ac995e9c05e",
        ),
        "project/V_row_blocked/modulo/mysql" => (
            "table",
            17801,
            "1f4fa0998a683d2fb3485aac94d7767efc910d0bd2f5931e4b418b6f255bebc1",
            "b8e01e8875c0bc2abe4f886c937bb819e25caa730c586c89e97a64aa204f7ea0",
        ),
        "project/V_aggregate_blocked/spread_float/mysql" => (
            "query",
            33751,
            "34099c20818894e80c4e0e6960d6148dbc78d8f57d428805a0ba08aa112a91ce",
            "00cc3476877e40aefdf5c9af540809c9dd1cff02de7abb1b2f2848abd12d1dcb",
        ),
        "project/F_float_values/fe_all/mysql" => (
            "query",
            46455,
            "eef388c8c66d2f4c641411d509fc4203bcc052dc0cd5505bfc0c735e46b46bc3",
            "1c3d8f3b6ddcb021a4cc9eb8b5737b8dda81cf40188703403f8d538a45ecf2aa",
        ),
        "project/F_float_values/fi_negative/mysql" => (
            "query",
            34184,
            "065d37b592db02834c0120a3c28bd84e1d30d2e787a2ed47fda9a98fe2b2b19f",
            "f82f1c1ae2750d693fae8ee3173da0dc266a9bf4968640b02992baf2f635ac6b",
        ),
        "project/F_float_values/fv_union/mysql" => (
            "query",
            15239,
            "2fae9a38557147fbe7db5163e880e5e8958ba272c42ac0c856b46e774fbe37c8",
            "b27bf81440fd0c2d44ae750e527a1ed1be697955771c7abb4786c691ca9dd69f",
        ),
        _ => return None,
    };
    let json = format!(
        r#"{{
            "status": "VERIFIED",
            "main_emits": false,
            "live": {{"value": ["main.pietto","{kind}","result","mysql","8.4.12","preserve",[],[]]}},
            "export": {{"value": [
                {length}, "{pin}", "{producer}",
                "7b87e7b41085301c44f1a06afa3bdec26c3060837f2e24fabfbc208aa9c7eeae"
            ]}},
            "load": {{"value": ["main.pietto","{kind}","result","mysql","8.4.12","preserve",[],[]]}},
            "refusals": {{
                "identity": {{"error": ["CompiledError","PUBLIC_BUNDLE_CODE_IDENTITY"]}},
                "empty": {{"error": ["CompiledError","PUBLIC_BUNDLE_SIZE"]}},
                "pin": {{"error": ["CompiledError","COMPILED_CONTENT_PIN"]}},
                "producer": {{"error": ["CompiledError","COMPILED_COMPATIBILITY"]}},
                "truncated": {{"error": ["CompiledError","COMPILED_JSON"]}}
            }}
        }}"#
    );
    Some(loads(&PyStr::from(json.as_str()), &mut Hooks::default()).expect("MySQL bundle facts"))
}

/// Each recorded stage of one input, as (stage, got, want).
fn stages(line: &Value) -> Vec<(&'static str, Value, Value)> {
    let field = |key: &str| s(get(line, key).expect(key));
    let admitted = admitted_mysql(&field("id"));
    let expected = admitted.as_ref().unwrap_or(line);
    let want = |key: &str| get(expected, key).cloned().unwrap_or(Value::Null);
    let supported = compatibility_of(line);
    let mut out = Vec::new();
    let (outcome, main_emits, _) = emit_live(
        &pyvalue::PyStr::from(&field("id")),
        &pyvalue::PyStr::from(&field("module")),
        &field("kind"),
        &pyvalue::PyStr::from(&field("name")),
        &field("dialect"),
        &"contract.json".into(),
        &field("policy"),
    )
    .expect("a POLICIES name");
    let status = match &outcome {
        pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission::EmissionOutcome(o) => {
            o.status.clone()
        }
        _ => panic!("not a project emission"),
    };
    out.push(("status", text(&status), want("status")));
    out.push((
        "main_emits",
        main_emits.map_or(Value::Null, Value::Bool),
        want("main_emits"),
    ));
    let template = match live_template(&outcome, &supported) {
        Ok(Some(template)) => template,
        Ok(None) => {
            out.push(("live", Value::Null, want("live")));
            return out;
        }
        Err(raised) => {
            out.push(("live", error(&raised), want("live")));
            return out;
        }
    };
    out.push(("live", attempt(query_facts(&template), facts), want("live")));
    let (payload, pin, producer, compatibility) = match export_facts(&template) {
        Ok(exported) => exported,
        Err(raised) => {
            out.push((
                "export",
                attempt::<()>(Err(raised), |_| Value::Null),
                want("export"),
            ));
            return out;
        }
    };
    let length = Value::Int(PyInt::from(i64::try_from(payload.len()).expect("length")));
    out.push((
        "export",
        attempt::<()>(Ok(()), |()| {
            list([length, text(&pin), text(&producer), text(&compatibility)])
        }),
        want("export"),
    ));
    out.push((
        "content_pin",
        text(&content_pin(&payload).expect("pin")),
        text(&pin),
    ));
    let loaded = |payload: &[u8], pin: &str, producer: &str, compatibility: &str| {
        let result = accept_bundle(payload, pin, producer, compatibility, &supported)
            .and_then(|root| bundle_template(&root, &supported))
            .and_then(|template| query_facts(&template));
        attempt(result, facts)
    };
    out.push((
        "load",
        loaded(&payload, &pin, &producer, &compatibility),
        want("load"),
    ));
    let other = "0".repeat(64);
    let truncated = &payload[..payload.len() - 1];
    let refusals = get(expected, "refusals")
        .unwrap_or_else(|| panic!("{}: missing bundle refusals", field("id")));
    for (name, got) in [
        ("identity", loaded(&payload, &pin, &producer, &other)),
        ("empty", loaded(b"", &pin, &producer, &compatibility)),
        ("pin", loaded(&payload, &other, &producer, &compatibility)),
        ("producer", loaded(&payload, &pin, &other, &compatibility)),
        (
            "truncated",
            loaded(
                truncated,
                &content_pin(truncated).expect("pin"),
                &producer,
                &compatibility,
            ),
        ),
    ] {
        out.push((name, got, get(refusals, name).expect(name).clone()));
    }
    out
}

#[test]
fn bundle_facts_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_BUNDLE_FACTS").map_or_else(
        |_| manifest.join("tests/fixtures/bundle_facts.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let inputs = std::env::var("PIETTO_CORPUS_INPUTS").map_or_else(
        |_| manifest.join("tests/fixtures/corpus-191f0eed"),
        PathBuf::from,
    );
    std::env::set_current_dir(&inputs).expect("inputs");
    let (mut inputs, mut checks, mut failures) = (0, 0, Vec::new());
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let id = s(get(&line, "id").expect("id"));
        inputs += 1;
        for (stage, got, want) in stages(&line) {
            checks += 1;
            if format!("{got:?}") != format!("{want:?}") {
                failures.push(format!("{id} {stage}:\n  got  {got:?}\n  want {want:?}"));
            }
        }
    }
    eprintln!(
        "{inputs} inputs, {checks} checks, {} failures",
        failures.len()
    );
    for failure in &failures {
        eprintln!("{}", failure.lines().next().unwrap_or_default());
    }
    assert!(
        failures.is_empty(),
        "{} of {checks} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(inputs >= 100, "{inputs} inputs");
}
