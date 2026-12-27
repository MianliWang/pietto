//! `verify_export`'s refusals against the oracle: the lines of
//! `tools/compiled/dump_export_mutants.py` (oracle 191f0eed, every tenth `project.emit.bundle`
//! input). Each cell is emitted again in Rust and exported; each verdict `[a, b, j, outcome]`
//! copies field `j` of record `b` into record `a` (global indexes of `description.records`) and
//! the Rust `verify_export` must end as the oracle's did. `[-1, -1, -1, outcome]` is the
//! unmutated export. `PIETTO_COMPILED_MUTANTS=<file>` runs another dump;
//! `PIETTO_CORPUS_INPUTS=<dir>` names the inputs directory the dump ran in.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use pietto_compiled::_project::project_compiled_build::_Export;
use pietto_compiled::_project::project_compiled_verification::verify_export;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project_as_main};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    (pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn int(json: &Json) -> i64 {
    match json {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not int: {other:?}"),
    }
}

fn rendered(result: Result<(), SchemaError>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(SchemaError::Compiled(e)) => format!("CompiledError:{}", e.0),
        Err(SchemaError::Python(name) | SchemaError::Raised(name, _)) => name.to_owned(),
    }
}

#[test]
fn export_refusals_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_COMPILED_MUTANTS").map_or_else(
        |_| manifest.join("tests/fixtures/export_mutants.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let inputs = std::env::var("PIETTO_CORPUS_INPUTS")
        .map_or_else(|_| manifest.join("tests/fixtures/corpus"), PathBuf::from);
    std::env::set_current_dir(&inputs).expect("inputs");
    // The oracle's `supported_compatibility()` (the build dump's `compatibility`).
    let raw = std::fs::read_to_string(manifest.join("tests/fixtures/compatibility.json"))
        .expect("compatibility");
    let Json::Array(items) = loads(&PyStr::from(raw.trim()), &mut Hooks::default()).expect("json")
    else {
        panic!("compatibility")
    };
    let compatibility: Vec<Value> = (items.iter())
        .map(|item| match item {
            Json::Int(_) => Value::Int(int(item)),
            other => Value::str(&text(other)),
        })
        .collect();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut equal, mut moved, mut cells) = (0, 0, 0);
    let mut pending: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let id = text(get(&line, "id"));
        let policy = text(get(&line, "policy"));
        let policy = POLICIES
            .iter()
            .find(|(name, _)| *name == policy)
            .expect("policy")
            .1;
        let (outcome, ..) = emit_project_as_main(
            &pyvalue::PyStr::from(&id),
            &pyvalue::PyStr::from(&text(get(&line, "module"))),
            &text(get(&line, "kind")),
            &pyvalue::PyStr::from(&text(get(&line, "name"))),
            &text(get(&line, "dialect")),
            &"contract.json".into(),
            policy,
        );
        let Outcome::EmissionOutcome(outcome) = outcome else {
            panic!("{id}: not a project emission")
        };
        let artifact = outcome
            .artifact
            .as_ref()
            .and_then(|a| a.base())
            .expect("artifact");
        let Json::Array(verdicts) = get(&line, "verdicts") else {
            panic!("verdicts")
        };
        cells += 1;
        let compatibility = compatibility.clone();
        let exported = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            _Export::new(
                &artifact.arena,
                artifact,
                &common::Exec,
                compatibility.clone(),
            )
            .and_then(|mut e| e.run())
        }));
        let Ok(Ok(description)) = exported else {
            *pending.entry(format!("{id}: export")).or_default() += verdicts.len();
            continue;
        };
        // 0.2.3 had no `reliance` records.
        let records: Vec<_> = (description.records())
            .filter(|record| record.address.kind != "reliance")
            .cloned()
            .collect();
        for verdict in verdicts {
            let Json::Array(parts) = verdict else {
                panic!("verdict")
            };
            let (a, b, j) = (int(&parts[0]), int(&parts[1]), int(&parts[2]));
            let expected = text(&parts[3]);
            let mut mutated = description.clone();
            if a >= 0 {
                let value = records[b as usize].values[j as usize].clone();
                let target = &records[a as usize].address;
                for (_, group) in &mut mutated.members {
                    for record in group.iter_mut() {
                        if &record.address == target {
                            std::sync::Arc::make_mut(record).values[j as usize] = value.clone();
                        }
                    }
                }
            }
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                rendered(verify_export(
                    &mutated,
                    &artifact.arena,
                    artifact,
                    None,
                    None,
                    &common::Exec,
                ))
            }));
            match found {
                Err(_) => *pending.entry(format!("{id}: panic")).or_default() += 1,
                Ok(found) if found == expected => equal += 1,
                // 0.2.3 took another field of the source for the one that a port names, or
                // noticed later: today's records say which fields the statement reads.
                Ok(found)
                    if found == "CompiledError:COMPILED_RELIANCE_FIELDS"
                        && ["port", "read"]
                            .contains(&records[a as usize].address.kind.as_str())
                        && ["ok", "CompiledError:COMPILED_EXPORT_READ_SOURCE"]
                            .contains(&expected.as_str()) =>
                {
                    moved += 1;
                }
                Ok(found) => failures.push(format!(
                    "{id} [{a},{b},{j}]: rust {found} oracle {expected}"
                )),
            }
        }
    }
    let pending_total: usize = pending.values().sum();
    eprintln!(
        "verify_export: {cells} cells, {equal} verdicts equal, {moved} moved reads refused, {} \
         different, {pending_total} pending",
        failures.len()
    );
    for (site, count) in pending.iter().take(10) {
        eprintln!("  pending {count}: {site}");
    }
    for failure in failures.iter().take(15) {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} verdicts differ", failures.len());
    // A panic (a `todo!()` or a bug) is no witness: none may remain.
    assert!(pending.is_empty(), "pending: {pending:?}");
}
