//! The public `compile_query` cases l3native found outside the corpus (D-L3N-1, D-L3N-2):
//! Each `fixtures/cases/<n>/call.json` holds the keywords of one call. Calls can share a
//! project and the pure install's bundle payload (`vpure.bundle`, Pietto 0.2.3). Each call emits in
//! Rust (`emit_project_as_main`, as `emit_live`) and `build_compiled` must give the oracle's
//! payload bytes, compiled with the oracle's compatibility value (read from that payload). The
//! root is then lowered as `prepare_compiled_template` does (`emit_compiled` over its slot
//! values), which must render the oracle template's SQL (`vpure.sql`, written by
//! `stage2/prep/compiledfix/dump_sql.py`; its `LOWER` calls were changed by hand to return the
//! whole text).
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use crate::common;

use std::path::PathBuf;
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::{_Export, build_compiled};
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project_as_main};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::{ScalarValue, SchemaError, Value};
use pietto_project_base::_project::recorded_payload::encode;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(json: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = json else {
        return None;
    };
    (pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn rendered(error: SchemaError) -> String {
    match error {
        SchemaError::Compiled(e) => format!("CompiledError:{}", e.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => name.to_owned(),
    }
}

/// The payload and template SQL of one case, or the failure as the compiled path names it.
fn compile(dir: &std::path::Path, call: &str, bundle: &Json) -> Result<(Vec<u8>, Vec<u8>), String> {
    let call = loads(&PyStr::from(call), &mut Hooks::default()).expect("call");
    let kwargs = get(&call, "kwargs").expect("kwargs");
    let word = |key: &str| get(kwargs, key).map(text);
    let policy = word("literal_policy").unwrap_or_else(|| "preserve".to_owned());
    let policy = POLICIES
        .iter()
        .find(|(name, _)| *name == policy)
        .expect("policy")
        .1;
    let (outcome, ..) = emit_project_as_main(
        &pyvalue::os::fsdecode(dir.join("project").as_os_str()),
        &pyvalue::PyStr::from(&word("module").expect("module")),
        &word("kind").expect("kind"),
        &pyvalue::PyStr::from(&word("name").expect("name")),
        &word("dialect").expect("dialect"),
        &pyvalue::PyStr::from(&word("emission_contract").expect("emission_contract")),
        policy,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        return Err("not a project emission".to_owned());
    };
    if outcome.status != "VERIFIED" {
        return Err(format!("status {}", outcome.status));
    }
    let artifact = (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .ok_or("no artifact")?;
    let Some(Json::Array(items)) = get(bundle, "compatibility") else {
        panic!("compatibility")
    };
    let compatibility = (items.iter())
        .map(|item| match item {
            Json::Int(i) => Value::Int(i.decimal_unlimited().parse().expect("i64")),
            Json::Str(s) => Value::str(s.as_str().expect("utf-8")),
            other => panic!("compatibility item {other:?}"),
        })
        .collect();
    let check = Arc::new(DescriptionCheckImpl(common::Exec));
    let built = build_compiled(
        &artifact.arena,
        artifact,
        None,
        None,
        &common::Exec,
        compatibility,
        check,
    )
    .map_err(rendered)?;
    // `prepare_compiled_template`'s slot values: each slot's literal value.
    let root = &built;
    let values: Vec<PyValue> = (root.description.records())
        .filter(|record| record.address.kind == "slot")
        .map(|slot| {
            let literal = slot
                .get("literal")
                .expect("literal")
                .address()
                .expect("address");
            match root.records[literal].get("value").expect("value") {
                Value::Scalar(scalar) => match &scalar.value {
                    ScalarValue::Bool(b) => PyValue::Bool(*b),
                    ScalarValue::Int(i) => PyValue::Int(pyvalue::PyInt::from(*i)),
                    ScalarValue::Float(f) => PyValue::Float(*f),
                    ScalarValue::Decimal(_) => unreachable!("no slot holds a Decimal"),
                    ScalarValue::Str(t) => PyValue::Str(PyStr::from(t.as_str())),
                },
                other => panic!("slot value {other:?}"),
            }
        })
        .collect();
    let (artifact, _) = emit_compiled(root, &values, None, &common::Exec).map_err(rendered)?;
    let producer = text(get(bundle, "producer").expect("producer"));
    let payload = encode(&built.description, &producer).map_err(|error| rendered(error.into()))?;
    let payload = std::str::from_utf8(&payload).expect("UTF-8");
    let payload = crate::recorded_orders::unplaced(payload).into_bytes();
    Ok((payload, artifact.rendered.sql.clone()))
}

#[test]
fn compile_query_cases_give_the_oracle_payload() {
    let cases = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cases");
    let mut names: Vec<u32> = (std::fs::read_dir(&cases).expect("cases"))
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .parse()
                .expect("n")
        })
        .collect();
    names.sort_unstable();
    let mut failures = Vec::new();
    for &n in &names {
        let call = std::fs::read_to_string(cases.join(n.to_string()).join("call.json"))
            .expect("call.json");
        // The three paired-bundle refusal tests use case 8's project, payload and SQL.
        let fixture = if matches!(n, 10..=12) { 8 } else { n };
        let dir = cases.join(fixture.to_string());
        let expected = std::fs::read(dir.join("vpure.bundle")).expect("vpure.bundle");
        let bundle = std::str::from_utf8(&expected).expect("utf-8");
        let bundle = loads(&PyStr::from(bundle), &mut Hooks::default()).expect("bundle");
        let sql = std::fs::read(dir.join("vpure.sql")).expect("vpure.sql");
        match compile(&dir, &call, &bundle) {
            Ok((found, rust_sql)) if found == expected && rust_sql == sql => {}
            Ok((found, rust_sql)) if found == expected => failures.push(format!(
                "case {n}: template SQL\n  rust:   {}\n  oracle: {}",
                String::from_utf8_lossy(&rust_sql),
                String::from_utf8_lossy(&sql)
            )),
            Ok((found, _)) => {
                let at = (found.iter().zip(&expected))
                    .position(|(a, b)| a != b)
                    .unwrap_or(found.len().min(expected.len()));
                let window = |bytes: &[u8]| {
                    String::from_utf8_lossy(
                        &bytes[at.saturating_sub(160)..(at + 160).min(bytes.len())],
                    )
                    .into_owned()
                };
                failures.push(format!(
                    "case {n}: byte {at}\n  rust:   {}\n  oracle: {}",
                    window(&found),
                    window(&expected)
                ));
            }
            Err(error) => failures.push(format!("case {n}: {error}")),
        }
    }
    eprintln!(
        "compile cases: {} equal of {}",
        names.len() - failures.len(),
        names.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// D-L3N-3 (lead ruling R-W9-54): no compatibility values means the shell's
/// `supported_compatibility()` raised (it always holds VERSIONS), which Python's `_Export.__init__`
/// calls before it reads the request; the export refuses right there, so no later check refuses
/// first, and the shell replays what it raised on this refusal.
#[test]
fn an_export_without_compatibility_refuses_where_python_reads_it() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cases/3");
    let (outcome, ..) = emit_project_as_main(
        &pyvalue::os::fsdecode(dir.join("project").as_os_str()),
        &"main.pietto".into(),
        "query",
        &"q16".into(),
        "mysql",
        &"contract.json".into(),
        POLICIES[0].1,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("not a project emission")
    };
    let artifact = (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("artifact");
    let refused = _Export::new(&artifact.arena, artifact, &common::Exec, Vec::new()).err();
    assert_eq!(
        refused.map(rendered).as_deref(),
        Some("CompiledError:COMPILED_COMPATIBILITY")
    );
}
