//! The public execution composition's compile and bundle functions
//! (`project_public_execution`: `emit_live`, `live_template`, `query_facts`, `bundled_template`,
//! `load_template`) against the oracle, as `tools/exec2/dump_bundle_facts.py`
//! (191f0eed) recorded them over the inputs of the `project.emit.bundle::compile-query-export`
//! cells: the emission status and `main_emits`, the live template's query facts, the compiled
//! description (its recorded text's length and pin), and the facts of the template that the
//! query's bundle gives. The bundle itself holds the compile inputs since Q17, so its refusals of
//! the caller's records are this version's.
//! `PIETTO_BUNDLE_FACTS=<file>` runs the full dump; the fixture is every fifth input.
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.
#![recursion_limit = "1024"]

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_public_execution::{
    bundle_of, bundled_template, emit_live, live_template, load_template, query_facts,
};
use pietto_exec::py::ArtifactFields;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{
    QueryBundle, Value as CompiledValue, content_pin,
};
use pietto_project_base::_project::recorded_payload::encode;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;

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

/// These recorded refusals now compile. Keep the exact text of each description.
fn admitted_mysql(id: &str) -> Option<Value> {
    let (kind, length, pin, producer, parameters) = match id {
        "project/V_row_blocked/bool_comparison/mysql" => (
            "table",
            17562,
            "72adadc29d52e59868be832e01666c78362ab84967d8d61cd6e38bad4d6a65d1",
            "92bdcb9e29c6922b038f87b6365069210920fd5e80665fcc86654ac995e9c05e",
            "",
        ),
        "project/V_row_blocked/modulo/mysql" => (
            "table",
            17804,
            "279718ed383b6b793c131a1b21820da0b097b8d194fe5aa85429fea897e06d27",
            "b8e01e8875c0bc2abe4f886c937bb819e25caa730c586c89e97a64aa204f7ea0",
            "",
        ),
        "project/V_aggregate_blocked/spread_float/mysql" => (
            "query",
            33751,
            "34099c20818894e80c4e0e6960d6148dbc78d8f57d428805a0ba08aa112a91ce",
            "00cc3476877e40aefdf5c9af540809c9dd1cff02de7abb1b2f2848abd12d1dcb",
            "",
        ),
        "project/Q_query_parameters/typed_timestamp/mysql" => (
            "query",
            33063,
            "87ab3f17347df9ac3d78d8b455e48fdbae32d0fccdb2be3a9dd77b29b9918cb8",
            "2c970535861da3c18fbb6cd756b18ccdf0834de52ad7249e3526d4de3c94acc9",
            r#"["since","Timestamp",false],["day","Date",false],["floor","Decimal",false]"#,
        ),
        "project/F_float_values/fg_widened/mysql" => (
            "query",
            33671,
            "c26d21161c96cf20203fbcce51419b9e690c94c2ec1935b88f216ad99097d61f",
            "3a8666dea3e6c2944854b0f67a001d968de6f1be3c36d7ac5dc9a7a5f532031f",
            "",
        ),
        "project/F_float_values/fe_all/mysql" => (
            "query",
            46455,
            "eef388c8c66d2f4c641411d509fc4203bcc052dc0cd5505bfc0c735e46b46bc3",
            "1c3d8f3b6ddcb021a4cc9eb8b5737b8dda81cf40188703403f8d538a45ecf2aa",
            "",
        ),
        "project/F_float_values/fi_negative/mysql" => (
            "query",
            34185,
            "4156f722aa08d0eb973e2378ba0443cb1d362ef5fdc72260e70090f2a8d1b021",
            "f82f1c1ae2750d693fae8ee3173da0dc266a9bf4968640b02992baf2f635ac6b",
            "",
        ),
        "project/F_float_values/fv_union/mysql" => (
            "query",
            15239,
            "2fae9a38557147fbe7db5163e880e5e8958ba272c42ac0c856b46e774fbe37c8",
            "b27bf81440fd0c2d44ae750e527a1ed1be697955771c7abb4786c691ca9dd69f",
            "",
        ),
        _ => return None,
    };
    let json = format!(
        r#"{{
            "status": "VERIFIED",
            "main_emits": false,
            "live": {{"value": ["main.pietto","{kind}","result","mysql","8.4.12","preserve",[],[{parameters}]]}},
            "export": {{"value": [
                {length}, "{pin}", "{producer}",
                "7b87e7b41085301c44f1a06afa3bdec26c3060837f2e24fabfbc208aa9c7eeae"
            ]}},
            "load": {{"value": ["main.pietto","{kind}","result","mysql","8.4.12","preserve",[],[{parameters}]]}}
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
    let (outcome, main_emits, _, inputs) = emit_live(
        &pyvalue::PyStr::from(&field("id")),
        &pyvalue::PyStr::from(&field("module")),
        &field("kind"),
        &pyvalue::PyStr::from(&field("name")),
        &field("dialect"),
        &"contract.json".into(),
        &[],
        &field("policy"),
        "v2",
        None,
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
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        panic!("a compiled artifact")
    };
    let Some(Value::Array(exported)) = get(expected, "export").and_then(|v| get(v, "value")) else {
        panic!("{}: no recorded export", field("id"))
    };
    let root = &artifact.request.verification.completed.root;
    let recorded = encode(&root.description, &s(&exported[2])).expect("the recorded text");
    // The recorded payload says nothing of None in an order.
    let recorded = recorded_orders::unplaced(std::str::from_utf8(&recorded).expect("UTF-8"));
    let length = i64::try_from(recorded.len()).expect("length");
    out.push((
        "description",
        list([
            Value::Int(PyInt::from(length)),
            text(&content_pin(recorded.as_bytes())),
        ]),
        list(exported[..2].iter().cloned()),
    ));
    let bundled = match bundled_template(&template, &inputs.expect("the compile inputs")) {
        Ok(bundled) => bundled,
        Err(raised) => {
            out.push(("bundle", error(&raised), Value::Null));
            return out;
        }
    };
    let bundle = bundle_of(&bundled).expect("a bundle");
    let loaded = |change: &dyn Fn(&mut QueryBundle)| {
        let mut bundle = (**bundle).clone();
        change(&mut bundle);
        let result = load_template(Arc::new(bundle), &supported)
            .and_then(|template| query_facts(&*template?));
        attempt(result, facts)
    };
    out.push(("load", loaded(&|_| ()), want("load")));
    let other = "0".repeat(64);
    type Change<'a> = &'a dyn Fn(&mut QueryBundle);
    let refusals: [(_, _, Change); 5] = [
        ("identity", "accepted_compatibility_mismatch", &|b| {
            b.compatibility = other.clone();
        }),
        ("empty", "bundle_size_out_of_range", &|b| b.payload.clear()),
        ("pin", "bundle_pin_mismatch", &|b| b.pin = other.clone()),
        ("producer", "bundle_producer_mismatch", &|b| {
            b.producer = other.clone();
        }),
        ("truncated", "bundle_format_mismatch", &|b| {
            b.payload.pop();
            b.pin = content_pin(&b.payload);
        }),
    ];
    for (name, word, change) in refusals {
        let want = Raised::new("CompiledError", word);
        out.push((
            name,
            loaded(change),
            attempt::<()>(Err(want), |()| Value::Null),
        ));
    }
    out
}

#[test]
fn bundle_facts_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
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
