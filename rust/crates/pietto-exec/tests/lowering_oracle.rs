//! `project_refinement_lowering.lower` against the oracle: every VERIFIED emission (PRESERVE) of
//! every corpus PostgreSQL/MySQL project (copied in-crate from `baseline/corpus/inputs/project`),
//! `refuse_block_reads`' verdict, then per token variant the retained requirements,
//! `prepare_output` and `lower`: prefix, recursion, `syntax_work`, each unit's facts and the
//! rendered statement (SQL digest, use count, argument reprs). The oracle facts are
//! `tools/exec2/dump_lowering.py` (191f0eed); `PIETTO_LOWERING=<file>` reads another dump (one
//! written with `--sql` compares the SQL text).
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.
//! The fixtures' MySQL facts hold the statement's optimizer hint, added by hand.
//! So do the two of `F_float_values/fc_where` the tests of a Float for zero as the emitted SQL has
//! them, and those of `text_union_distinct` and `window_union_distinct` the DISTINCT of a UNION ALL.
#![allow(clippy::arc_with_non_send_sync)] // syntax holds non-Sync plan values; the test is single-threaded

use crate::recorded_orders;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::results_raised;
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, retained_requirements};
use pietto_exec::_project::project_refinement::refuse_block_reads;
use pietto_exec::_project::project_refinement_lowering::lower;
use pietto_exec::_project::project_refinement_order::{Coordinate, CoordinateAddress};
use pietto_exec::_project::project_refinement_rendering::{Syntax, render, syntax_work};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_result_output::prepare_output;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

const TOKENS: [&[&str]; 2] = [&["tok"], &["t1", "t2"]];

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

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn texts(values: &[String]) -> Value {
    Value::Array(values.iter().map(|v| text(v)).collect())
}

fn raised(stage: &str, error: &Raised) -> Value {
    Value::Array(vec![text(stage), text(error.class), text(&error.message)])
}

fn address(value: &CoordinateAddress) -> Value {
    match value {
        CoordinateAddress::Int(i) => int(*i),
        CoordinateAddress::Str(t) => text(t),
        CoordinateAddress::Tuple(items) => Value::Array(items.iter().map(address).collect()),
    }
}

fn coordinate(c: &Coordinate) -> Value {
    let items = |pairs: &[(String, Value)]| {
        Value::Array(
            (pairs.iter())
                .map(|(k, v)| Value::Array(vec![text(k), v.clone()]))
                .collect(),
        )
    };
    Value::Array(vec![
        address(&c.address),
        text(&c.tag),
        Value::Bool(c.nullable),
        items(&c.domain),
        items(&c.storage),
        Value::Array(
            (c.active.iter())
                .map(|&(i, v)| Value::Array(vec![int(i), int(v)]))
                .collect(),
        ),
    ])
}

/// Python `repr` of an argument value.
fn repr(value: &PyValue) -> String {
    match value {
        PyValue::None => "None".to_owned(),
        PyValue::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        PyValue::Int(i) => i.decimal_unlimited(),
        PyValue::Float(f) => pyvalue::float::repr(*f),
        PyValue::Str(text) => pyvalue::repr::repr_str(text),
        other => format!("{other:?}"),
    }
}

fn declaration(
    source: &pietto_emit::_project::project_sql_emission_contract::BoundSource,
    tokens: &[&str],
) -> R2SourceInput {
    R2SourceInput {
        namespace: source.namespace.clone(),
        name: source.name.clone(),
        provider: "pietto-test".into(),
        version: "1".into(),
        revision: "r1".into(),
        registry_namespace: "registry".into(),
        registry_name: "tokens".into(),
        definition: "SELECT 1".into(),
        token_columns: tokens.iter().map(|t| (*t).to_owned()).collect(),
        role: "primary".into(),
        provider_guarantee: "exact".into(),
    }
}

/// One lowered fact, as `dump_lowering.lowered` writes it (`full_sql`: the SQL text).
fn lowered(
    artifact: &Artifact,
    output: &pietto_results::_project::project_result_output::GeneralOutput,
    sources: &[Arc<pietto_exec::_project::project_execution_source::RetainedSourceRequirement>],
    full_sql: bool,
) -> Value {
    let (units, statement, prefix) = match lower(output, sources) {
        Ok(found) => found,
        Err(error) => return raised("lower", &error),
    };
    let facts = (units.iter())
        .map(|u| {
            Value::Array(vec![
                int(u.address),
                text(&u.rule),
                Value::Array(u.dependencies.iter().map(|d| int(*d)).collect()),
                text(&u.terminal),
                texts(&u.public_names),
                texts(&u.key_names),
                Value::Array(u.coordinates.iter().map(|c| coordinate(c)).collect()),
                texts(&u.order_names),
                Value::Array(u.order_coordinates.iter().map(|c| coordinate(c)).collect()),
                Value::Array(
                    (u.orders.iter())
                        .map(|o| text(if o.descending { "desc" } else { "asc" }))
                        .collect(),
                ),
                text(&u.capacity),
                Value::Array(u.ctes.iter().map(|c| text(&c.name)).collect()),
            ])
        })
        .collect();
    let rendered = match render(&statement, artifact, &[], None, None) {
        Ok(native) => {
            let sql = recorded_orders::plain(std::str::from_utf8(&native.sql).expect("UTF-8"));
            let sql = if full_sql {
                sql
            } else {
                format!(
                    "sha256:{}",
                    pyvalue::hashlib::sha256_hexdigest(sql.as_bytes())
                )
            };
            Value::Array(vec![
                text(&sql),
                int(native.uses.len() as i64),
                Value::Array(native.arguments.iter().map(|a| text(&repr(a))).collect()),
            ])
        }
        Err(error) => raised("render", &error),
    };
    let work = syntax_work(Syntax::Statement(&statement), 1 << 40).expect("bounded");
    Value::Array(vec![
        text("ok"),
        text(&prefix),
        int(work),
        Value::Array(facts),
        rendered,
    ])
}

#[test]
fn lowering_matches_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let corpus = recorded_orders::tree(&manifest.join("tests/fixtures/corpus/project"));
    let path = std::env::var("PIETTO_LOWERING").map_or_else(
        |_| manifest.join("tests/fixtures/lowering.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let (mut cells, mut failures) = (0, Vec::new());
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let family = project.rsplit('/').next().expect("family").to_owned();
        let Ok(context) =
            _prepare_emission_context(&corpus.join(&project), &"contract.json".into())
        else {
            panic!("{project}: no emission context")
        };
        for want in items(get(&record, "artifacts")) {
            let Value::Int(owner) = get(want, "owner") else {
                panic!("owner")
            };
            let owner: usize = owner.decimal_unlimited().parse().expect("owner");
            let Outcome::EmissionOutcome(outcome) = _emit_owner(
                &context,
                &context.owners[owner],
                &family,
                ProjectSQLLiteralPolicy::PreserveLiterals,
                false,
            ) else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"));
            let mut got = Vec::new();
            let refuse = match refuse_block_reads(&artifact) {
                Ok(()) => Value::Array(vec![text("ok")]),
                Err(error) => {
                    Value::Array(vec![text("refuse"), text("ValueError"), text(&error.0)])
                }
            };
            let held = artifact.held();
            let wants = items(get(want, "facts"));
            let full_sql = (wants.iter()).any(|f| {
                matches!(f, Value::Array(f) if f.len() == 5
                    && matches!(&f[4], Value::Array(r) if matches!(&r[0], Value::Str(t)
                        if !t.as_str().unwrap_or_default().starts_with("sha256:") && r.len() == 3)))
            });
            match prepare_output(&held, None) {
                Err(error) => got.push(raised("output", &results_raised(error))),
                Ok(output) => {
                    let sources = artifact.fields().sources().to_vec();
                    for tokens in TOKENS {
                        let inputs: Vec<R2SourceInput> =
                            sources.iter().map(|s| declaration(s, tokens)).collect();
                        match retained_requirements(&artifact, &inputs) {
                            Err(error) => got.push(raised("sources", &error)),
                            Ok(requirements) => {
                                got.push(lowered(&artifact, &output, &requirements, full_sql));
                            }
                        }
                    }
                }
            }
            cells += 1;
            if refuse != *get(want, "refuse") {
                failures.push(format!(
                    "{project} owner {owner} refuse:\n  {refuse:?}\n  {:?}",
                    get(want, "refuse")
                ));
            }
            if got.len() != wants.len() {
                failures.push(format!(
                    "{project} owner {owner}: {} facts != {}",
                    got.len(),
                    wants.len()
                ));
                continue;
            }
            for (i, (fact, expected)) in got.iter().zip(wants).enumerate() {
                cells += 1;
                if fact != expected {
                    failures.push(format!(
                        "{project} owner {owner} fact {i}:\n  {fact:?}\n  {expected:?}"
                    ));
                }
            }
        }
    }
    let shown: Vec<&String> = failures.iter().take(12).collect();
    assert!(
        failures.is_empty(),
        "{} of {cells}:\n{}",
        failures.len(),
        shown
            .iter()
            .map(|f| f.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    println!("lowering oracle: {cells}/{cells} facts equal");
}
