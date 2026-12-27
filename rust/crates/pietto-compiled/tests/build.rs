//! `_project.project_compiled_build._Export(artifact).run()` against the oracle: the lines of
//! `tools/compiled/dump_build.py` (oracle 191f0eed, the corpus inputs of the
//! `project.emit.bundle` cells). Each VERIFIED cell is emitted again in Rust
//! (`emit_project_as_main`, cwd = the corpus `inputs` directory) and its primary description,
//! written as 0.2.3 wrote it, must equal the oracle's bytes, with the oracle's `supported_compatibility()` passed
//! as the context value. `PIETTO_COMPILED_BUILD=<file>` runs another dump;
//! `PIETTO_CORPUS_INPUTS=<dir>` names the inputs directory the dump ran in.
//!
//! Each export is read back by `verify_export` (which must accept every oracle-accepted export)
//! before it is encoded. A cell whose Rust path reaches a `todo!()` is counted as pending, never
//! as equal.

mod common;
#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;

use std::collections::BTreeMap;
use std::path::PathBuf;

use pietto_compiled::_project::project_compiled_build::_Export;
use pietto_compiled::_project::project_compiled_verification::verify_export;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project_as_main};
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

fn compatibility(json: &Json) -> Vec<Value> {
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

/// The Rust export of one cell: `Ok(encoded)`, or the failure as the oracle names it.
fn export(line: &Json) -> Option<Result<String, String>> {
    let id = text(get(line, "id")?);
    let policy = text(get(line, "policy")?);
    let policy = POLICIES.iter().find(|(name, _)| *name == policy)?.1;
    let (outcome, ..) = emit_project_as_main(
        &pyvalue::PyStr::from(&id),
        &pyvalue::PyStr::from(&text(get(line, "module")?)),
        &text(get(line, "kind")?),
        &pyvalue::PyStr::from(&text(get(line, "name")?)),
        &text(get(line, "dialect")?),
        &"contract.json".into(),
        policy,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        return Some(Err("not a project emission".to_owned()));
    };
    let artifact = outcome.artifact.as_ref()?.base()?;
    let compatibility = compatibility(get(line, "compatibility")?);
    let producer = get(line, "primary").map_or_else(String::new, |primary| {
        decode(text(primary).as_bytes())
            .expect("the oracle's payload")
            .1
    });
    let result = _Export::new(&artifact.arena, artifact, &common::Exec, compatibility)
        .and_then(|mut exporter| exporter.run())
        .and_then(|description| {
            // `build_compiled` reads the export back.
            verify_export(
                &description,
                &artifact.arena,
                artifact,
                None,
                None,
                &common::Exec,
            )?;
            encode(&description, &producer).map_err(SchemaError::from)
        });
    Some(match result {
        Ok(raw) => Ok(recorded_orders::unplaced(
            std::str::from_utf8(&raw).expect("utf-8"),
        )),
        Err(error) => Err(rendered(&error)),
    })
}

#[test]
fn export_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_COMPILED_BUILD").map_or_else(
        |_| manifest.join("tests/fixtures/build.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let inputs = std::env::var("PIETTO_CORPUS_INPUTS")
        .map_or_else(|_| manifest.join("tests/fixtures/corpus"), PathBuf::from);
    std::env::set_current_dir(&inputs).expect("inputs");
    static SITE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    std::panic::set_hook(Box::new(|info| {
        if let Some(at) = info.location() {
            let message = info
                .payload()
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    info.payload()
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_owned())
                })
                .unwrap_or_default();
            *SITE.lock().expect("site") = format!("{}:{} {message}", at.file(), at.line());
        }
    }));
    let (mut equal, mut skipped) = (0, 0);
    let mut pending: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        if get(&line, "compatibility").is_none() {
            skipped += 1;
            continue;
        }
        let id = text(get(&line, "id").expect("id"));
        let expected = match (get(&line, "primary"), get(&line, "primary_error")) {
            (Some(primary), _) => Ok(text(primary)),
            (None, Some(error)) => Err(text(error)),
            _ => panic!("{id}: no outcome"),
        };
        match std::panic::catch_unwind(|| export(&line)) {
            Err(_) => {
                let site = SITE.lock().expect("site").clone();
                *pending.entry(site).or_default() += 1;
            }
            Ok(None) => failures.push(format!("{id}: no Rust artifact")),
            Ok(Some(found)) if found == expected => equal += 1,
            Ok(Some(found)) => {
                let first = match (&found, &expected) {
                    (Ok(a), Ok(b)) => {
                        let at = a
                            .bytes()
                            .zip(b.bytes())
                            .position(|(x, y)| x != y)
                            .unwrap_or(a.len().min(b.len()));
                        let from = at.saturating_sub(120);
                        format!(
                            "byte {at}:\n  rust:   {}\n  oracle: {}",
                            &a[from..(at + 120).min(a.len())],
                            &b[from..(at + 120).min(b.len())]
                        )
                    }
                    _ => format!(
                        "rust {:?} oracle {:?}",
                        found.as_ref().err(),
                        expected.as_ref().err()
                    ),
                };
                failures.push(format!("{id}: {first}"));
            }
        }
    }
    let pending_total: usize = pending.values().sum();
    eprintln!(
        "export: {equal} equal, {} different, {pending_total} pending, {skipped} not VERIFIED",
        failures.len()
    );
    for (site, count) in &pending {
        eprintln!("  pending {count}: {site}");
    }
    for failure in failures.iter().take(5) {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} cells differ", failures.len());
    // A panic (a `todo!()` or a bug) is no witness: none may remain.
    assert!(pending.is_empty(), "pending: {pending:?}");
}
