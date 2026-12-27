//! The retained-owner export of `build_compiled` against the oracle: the lines of
//! `tools/compiled/dump_logical.py` (oracle 191f0eed, the corpus inputs of the
//! `project.emit.bundle` cells). Each VERIFIED cell is emitted again in Rust (as
//! `tests/build.rs`) and every other owner of `completed.effective_outputs.schedule` is planned
//! as `build_compiled` plans a retained owner (PRESERVE_LITERALS, then verified); the plan's
//! outcome must equal the oracle's, and so must the owner's `_LogicalExport` description
//! (encoded bytes, or the failure's class), with the oracle's `supported_compatibility()`
//! (`tests/fixtures/compatibility.json`) as the context value, and so must
//! `verify_logical_export`'s outcome on each exported child. `PIETTO_COMPILED_LOGICAL=<file>`
//! runs another dump; `PIETTO_CORPUS_INPUTS=<dir>` names the inputs directory the dump ran in.
//! The MySQL statements of three input projects that read a relation that MySQL stores twice,
//! which round 4 of lane marker refused, are dropped from `logical.jsonl` by hand; most of them now
//! select all rows of the relation by its name for each read, which these oracle facts do not hold.

mod common;
#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::_LogicalExport;
use pietto_compiled::_project::project_compiled_verification::verify_logical_export;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project_as_main};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{Description, SchemaError, Value};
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

fn int(json: &Json) -> usize {
    match json {
        Json::Int(i) => i.decimal_unlimited().parse().expect("usize"),
        other => panic!("not int: {other:?}"),
    }
}

/// An exported child: its encoded bytes, the logical check's outcome ("ok" or the failure's
/// class) and the check's outcome on each mutant of the dump's `mutants` (`--mutants`).
#[derive(Debug, PartialEq)]
struct Child {
    bytes: String,
    check: String,
    mutants: Vec<String>,
}

/// One owner's outcome as the dump records it: the plan's failure class, or whether it
/// verified and its child (or the failure's class).
#[derive(Debug, PartialEq)]
enum Plan {
    Error(String),
    Exported(bool, Result<Child, String>),
}

/// `[a, b, j]` of each mutant the dump lists for an owner: record `a` takes field `j` of `b`.
fn mutant_specs(owner: &Json) -> Vec<(usize, usize, usize)> {
    let Some(Json::Array(mutants)) = get(owner, "mutants") else {
        return Vec::new();
    };
    (mutants.iter())
        .map(|m| {
            let Json::Array(parts) = m else {
                panic!("mutant")
            };
            (int(&parts[0]), int(&parts[1]), int(&parts[2]))
        })
        .collect()
}

fn expected(owner: &Json) -> Plan {
    let child = match (get(owner, "child"), get(owner, "child_error")) {
        (Some(child), _) => Ok(Child {
            bytes: text(child),
            check: get(owner, "check").map_or_else(|| "no check".to_owned(), text),
            mutants: match get(owner, "mutants") {
                Some(Json::Array(mutants)) => (mutants.iter())
                    .map(|m| match m {
                        Json::Array(parts) => text(&parts[3]),
                        _ => panic!("mutant"),
                    })
                    .collect(),
                _ => Vec::new(),
            },
        }),
        (None, Some(error)) => Err(text(error)),
        _ => Err("no child".to_owned()),
    };
    match (get(owner, "plan_error"), get(owner, "verified")) {
        (Some(error), _) => Plan::Error(text(error)),
        (None, Some(Json::Bool(verified))) => Plan::Exported(*verified, child),
        _ => panic!("owner without a plan outcome"),
    }
}

fn rendered(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(e) => format!("CompiledError:{}", e.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
    }
}

/// The oracle's `supported_compatibility()`.
fn compatibility() -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/compatibility.json");
    let raw = std::fs::read_to_string(path).expect("compatibility");
    let Json::Array(items) = loads(&PyStr::from(raw.trim()), &mut Hooks::default()).expect("json")
    else {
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

/// The Rust outcome of every non-selected owner of one cell, by schedule position.
fn owners(line: &Json) -> Option<Vec<(usize, Plan)>> {
    let want: &[Json] = match get(line, "owners") {
        Some(Json::Array(owners)) => owners,
        _ => &[],
    };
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
        return None;
    };
    let artifact = outcome.artifact.as_ref()?.base()?;
    let verification = &artifact.request.verification;
    let completed = &verification.completed;
    let mut found = Vec::new();
    for (position, owner) in completed.effective_outputs.schedule.iter().enumerate() {
        if Arc::ptr_eq(owner, &verification.selected_owner) {
            continue;
        }
        let planned = build_project_sql_plan(
            &artifact.arena,
            completed,
            &verification.analysis_bundle,
            owner,
            ProjectSQLLiteralPolicy::PreserveLiterals,
        )
        .and_then(|plan| {
            verify_project_sql_plan(
                &artifact.arena,
                &plan,
                completed,
                &verification.analysis_bundle,
                owner,
                ProjectSQLLiteralPolicy::PreserveLiterals,
                None,
            )
        });
        found.push((
            position,
            match planned {
                Ok(checked) => {
                    let child = _LogicalExport::new(
                        &artifact.arena,
                        artifact,
                        &common::Exec,
                        compatibility(),
                        &checked,
                    )
                    .and_then(|mut exporter| {
                        let child = exporter.run()?;
                        // The recorded child names the producer that the oracle gave it.
                        let producer = (want.iter())
                            .find(|o| get(o, "owner").map(int) == Some(position))
                            .and_then(|o| get(o, "child"))
                            .and_then(|child| decode(text(child).as_bytes()).ok())
                            .map_or_else(String::new, |(_, producer)| producer);
                        let raw = encode(&child, &producer).map_err(SchemaError::from)?;
                        let verdict = |description: &Description| {
                            verify_logical_export(
                                description,
                                &artifact.arena,
                                &checked,
                                &exporter.references,
                            )
                            .map_or_else(|error| rendered(&error), |()| "ok".to_owned())
                        };
                        let records: Vec<_> = child.records().cloned().collect();
                        let specs = (want.iter())
                            .find(|o| get(o, "owner").map(int) == Some(position))
                            .map(mutant_specs)
                            .unwrap_or_default();
                        let mutants = (specs.iter())
                            .map(|&(a, b, j)| {
                                let mut mutated = child.clone();
                                let value = records[b].values[j].clone();
                                for (_, group) in &mut mutated.members {
                                    for record in group.iter_mut() {
                                        if record.address == records[a].address {
                                            Arc::make_mut(record).values[j] = value.clone();
                                        }
                                    }
                                }
                                verdict(&mutated)
                            })
                            .collect();
                        Ok(Child {
                            bytes: recorded_orders::unplaced(
                                std::str::from_utf8(&raw).expect("utf-8"),
                            ),
                            check: verdict(&child),
                            mutants,
                        })
                    });
                    Plan::Exported(checked.verified(), child.map_err(|error| rendered(&error)))
                }
                Err(raised) => Plan::Error(raised.class.to_owned()),
            },
        ));
    }
    Some(found)
}

/// Where two outcomes part: the first differing byte of two children, else both outcomes.
fn difference(mine: &Plan, theirs: &Plan) -> String {
    if let (Plan::Exported(_, Ok(x)), Plan::Exported(_, Ok(y))) = (mine, theirs)
        && x.bytes == y.bytes
        && x.check == y.check
    {
        let at = (x.mutants.iter().zip(&y.mutants)).position(|(p, q)| p != q);
        return match at {
            Some(i) => format!("mutant {i}: rust {} oracle {}", x.mutants[i], y.mutants[i]),
            None => format!("mutants {} != {}", x.mutants.len(), y.mutants.len()),
        };
    }
    if let (Plan::Exported(_, Ok(x)), Plan::Exported(_, Ok(y))) = (mine, theirs)
        && x.bytes != y.bytes
    {
        let (a, b, x, y) = (&x.bytes, &y.bytes, &x.check, &y.check);
        let at = (a.bytes().zip(b.bytes()))
            .position(|(x, y)| x != y)
            .unwrap_or(a.len().min(b.len()));
        let from = at.saturating_sub(120);
        let window = |s: &str| {
            String::from_utf8_lossy(&s.as_bytes()[from..s.len().min(at + 120)]).into_owned()
        };
        return format!(
            "byte {at} (checks {x} / {y}):\n  rust   {}\n  oracle {}",
            window(a),
            window(b)
        );
    }
    let short = |plan: &Plan| match plan {
        Plan::Exported(verified, Ok(child)) => {
            format!("Exported({verified}, child, {})", child.check)
        }
        other => format!("{other:?}"),
    };
    format!("{} != {}", short(mine), short(theirs))
}

#[test]
fn retained_owners_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("PIETTO_COMPILED_LOGICAL").map_or_else(
        |_| manifest.join("tests/fixtures/logical.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let inputs = std::env::var("PIETTO_CORPUS_INPUTS")
        .map_or_else(|_| manifest.join("tests/fixtures/corpus"), PathBuf::from);
    std::env::set_current_dir(&inputs).expect("inputs");
    let (mut equal, mut exports, mut verdicts) = (0, 0, 0);
    let mut failures = Vec::new();
    let mut pending: BTreeMap<String, usize> = BTreeMap::new();
    for raw in data.lines() {
        let line = loads(&PyStr::from(raw), &mut Hooks::default()).expect("line");
        let Some(Json::Array(want)) = get(&line, "owners") else {
            continue;
        };
        let id = text(get(&line, "id").expect("id"));
        let found = match std::panic::catch_unwind(|| owners(&line)) {
            Ok(Some(found)) => found,
            Ok(None) => {
                failures.push(format!("{id}: no Rust artifact"));
                continue;
            }
            Err(_) => {
                *pending.entry(format!("{id}: panicked")).or_default() += want.len();
                continue;
            }
        };
        let want: Vec<(usize, Plan)> = (want.iter())
            .map(|owner| (int(get(owner, "owner").expect("owner")), expected(owner)))
            .collect();
        if found.len() != want.len() {
            failures.push(format!("{id}: owners {} != {}", found.len(), want.len()));
            continue;
        }
        for ((position, mine), (at, theirs)) in found.iter().zip(&want) {
            if (position, mine) != (at, theirs) {
                failures.push(format!("{id} owner {at}: {}", difference(mine, theirs)));
                continue;
            }
            equal += 1;
            if let Plan::Exported(_, Ok(child)) = theirs {
                exports += usize::from(child.check == "ok");
                verdicts += child.mutants.len();
            }
        }
    }
    eprintln!(
        "retained owners: {equal} outcomes equal (plan, export bytes and logical check), {} \
         different; {exports} children accepted by verify_logical_export, {verdicts} mutant \
         verdicts equal",
        failures.len()
    );
    for (site, count) in &pending {
        eprintln!("  pending {count}: {site}");
    }
    for failure in failures.iter().take(8) {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} owners differ", failures.len());
    // A panic (a `todo!()` or a bug) is no witness: none may remain.
    assert!(pending.is_empty(), "pending: {pending:?}");
}
