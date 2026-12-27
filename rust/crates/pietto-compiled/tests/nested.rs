//! `build_compiled` over nested relations against the oracle: the lines of
//! `tools/compiled/dump_nested.py` (oracle 191f0eed; the Collect, Unnest, nested-key and S06
//! list-operation projects of the oracle's tests/test_execution_nested_relations.py). Each case's
//! project (`tests/fixtures/nested/<id>`) is emitted again in Rust (`emit_project`, postgres, the
//! case's policy) and its payload must equal the oracle's bytes. tests/lowering.rs lowers the same
//! payloads. A case whose Rust path reaches a `todo!()` is counted as pending.
//!
//! `tests/fixtures/joins.jsonl` (`tools/compiled/dump_joins.py`, oracle 5233358b: the JOINs onto
//! derived inputs of the oracle's tests/test_execution_compiled_families.py, the R-REPAIR twins
//! of ad6b2331, 29ed2062, cb3eab0d and aec4ed83) runs the same way on each line's dialect, with
//! the line's own `supported_compatibility()`. Its two MySQL lines that read a relation that MySQL
//! stores twice, `mysql-except_over_twice` and `mysql-intersect_over_input_key`, keep the oracle's
//! payload; their SQL and inspection, which `tests/lowering.rs` reads, are kept by hand, as MySQL
//! emission now selects all rows of that relation by its name for each read.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use crate::common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
use pietto_project_base::_project::recorded_payload::{decode, encode};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        panic!("object")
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

fn rendered(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(e) => format!("CompiledError:{}", e.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
    }
}

/// The oracle's `supported_compatibility()`.
fn compatibility(manifest: &Path) -> Vec<Value> {
    let raw = std::fs::read_to_string(manifest.join("tests/fixtures/compatibility.json"))
        .expect("compatibility");
    compatibility_of(&loads(&PyStr::from(raw.trim()), &mut Hooks::default()).expect("json"))
}

fn compatibility_of(json: &Json) -> Vec<Value> {
    let Json::Array(items) = json else {
        panic!("compatibility")
    };
    (items.iter())
        .map(|item| match item {
            Json::Int(i) => Value::Int(i.decimal_unlimited().parse().expect("i64")),
            Json::Str(s) => Value::str(s.as_str().expect("utf-8")),
            other => panic!("compatibility item {other:?}"),
        })
        .collect()
}

/// The Rust payload of one case, or the failure as the oracle names it.
fn payload(
    directory: &Path,
    policy: &str,
    dialect: &str,
    compatibility: Vec<Value>,
    producer: &str,
) -> Result<String, String> {
    let policy = POLICIES
        .iter()
        .find(|(name, _)| *name == policy)
        .expect("policy")
        .1;
    let (outcome, _) = emit_project(
        &pyvalue::os::fsdecode(directory.as_os_str()),
        &"main.pietto".into(),
        "query",
        &"result".into(),
        dialect,
        &"contract.json".into(),
        policy,
        false,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        return Err("not a project emission".to_owned());
    };
    let artifact = (outcome.artifact.as_ref())
        .and_then(|a| a.base())
        .unwrap_or_else(|| panic!("no Rust artifact: {}", outcome.status));
    build_compiled(
        &artifact.arena,
        artifact,
        None,
        None,
        &common::Exec,
        compatibility,
        Arc::new(DescriptionCheckImpl(common::Exec)),
    )
    .and_then(|built| Ok(encode(&built.description, producer)?))
    .map(|raw| crate::recorded_orders::unplaced(std::str::from_utf8(&raw).expect("utf-8")))
    .map_err(|error| rendered(&error))
}

#[test]
fn nested_builds_match_the_oracle() {
    builds_match_the_oracle("nested");
}

#[test]
fn joins_onto_derived_inputs_build_as_the_oracle() {
    builds_match_the_oracle("joins");
}

fn builds_match_the_oracle(fixture: &str) {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read_to_string(manifest.join(format!("tests/fixtures/{fixture}.jsonl")))
        .expect("fixture");
    let compatibility = compatibility(&manifest);
    let (mut equal, mut failures) = (0, Vec::new());
    let mut pending: BTreeMap<String, usize> = BTreeMap::new();
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let id = text(get(&line, "id").expect("id"));
        let expected = text(get(&line, "payload").expect("payload"));
        let directory = manifest.join("tests/fixtures").join(fixture).join(&id);
        let policy = text(get(&line, "policy").expect("policy"));
        let dialect = get(&line, "dialect").map_or_else(|| "postgres".to_owned(), text);
        let compatibility =
            get(&line, "compatibility").map_or_else(|| compatibility.clone(), compatibility_of);
        let (_, producer) = decode(expected.as_bytes()).expect("the oracle's payload");
        match std::panic::catch_unwind(|| {
            payload(&directory, &policy, &dialect, compatibility, &producer)
        }) {
            Err(error) => {
                let message = (error.downcast_ref::<String>().cloned())
                    .or_else(|| error.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                *pending.entry(format!("{id}: {message}")).or_default() += 1;
            }
            Ok(Ok(found)) if found == expected => equal += 1,
            Ok(Ok(found)) => {
                let i = (found.bytes().zip(expected.bytes()))
                    .position(|(x, y)| x != y)
                    .unwrap_or(found.len().min(expected.len()));
                let from = i.saturating_sub(100);
                failures.push(format!(
                    "{id}: payloads differ at byte {i}:\n  rust   {}\n  oracle {}",
                    &found[from..found.len().min(i + 100)],
                    &expected[from..expected.len().min(i + 100)]
                ));
            }
            Ok(Err(error)) => failures.push(format!("{id}: rust {error}, oracle a payload")),
        }
    }
    eprintln!(
        "{fixture} builds: {equal} cases equal, {} different, {} pending",
        failures.len(),
        pending.values().sum::<usize>()
    );
    for (site, count) in &pending {
        eprintln!("  pending {count}: {site}");
    }
    for failure in &failures {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} cases differ", failures.len());
    // A panic (a `todo!()` or a bug) is no witness: none may remain.
    assert!(pending.is_empty(), "pending: {pending:?}");
}
