//! Differential test of `render_row_sql` over a compiled query (py line 2052: `_Writer` on a
//! `CompiledPreparedEmission`), against the oracle.
//!
//! `tests/fixtures/compiled_render.jsonl` (`tools/emit2/dump_compiled_render.py`) holds each
//! golden compiled payload whose plan verifies and has a VALUES or table-function record; each
//! record's unit (`build_compiled_unit`, as `compiled_units.rs` builds it) is rendered alone as a
//! `CompiledSQLQuery` over a request with the payload's premises and no sources, bindings or
//! origin subjects, then all of them as one query; each query also gives its
//! `row_generated_requirements`. Every entry of the payload's compiled requirement report gives
//! its `compiled_original_rule` without and with generated scopes. `PIETTO_COMPILED_RENDER=<file>`
//! runs a full `--all` dump instead (every payload whose plan verifies).
//! The fixtures' MySQL facts hold the statement's optimizer hint, added by hand.

// The emission nodes hold plan objects with interior mutability, as the crate's own `Arc`s do.
#![allow(clippy::arc_with_non_send_sync)]

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission_ast::{
    CompiledSQLQuery, OrCompiled, Subject as Required, Unit, compiled_original_rule,
    row_generated_requirements,
};
use pietto_emit::_project::project_sql_emission_contract::{
    CompiledPreparedEmission, Premise, PremiseScope,
};
use pietto_emit::_project::project_sql_emission_rendering::{Subject, render_row_sql};
use pietto_emit::_project::project_sql_emission_rows::PlanRef;
use pietto_emit::_project::project_sql_emission_scopes::{ScopeDefinition, Terminal};
use pietto_emit::_project::project_sql_emission_values::build_compiled_unit;
use pietto_emit::ports::CompletionPortImpl;
use pietto_emit::py::{SQLRowQueryOrCompiledSQLQuery, SQLSelectOrSQLRowQueryOrSQLJoinQuery};
use pietto_plan::_project::project_sql_plan::{CompiledSQLPlan, build_compiled_sql_plan};
use pietto_plan::_project::project_sql_plan_requirements::build_compiled_requirement_report;
use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, SchemaError, Value as RecordValue, content_pin, decode, encode,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::project_completed_semantics::derive_compiled_semantics;
use pietto_project_core::ports::DescriptionCheck;
use pietto_qbir::_project::project_query_block_ir::build_compiled_query_block_ir;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// The description was verified by the oracle's loader; the check is not under test here.
struct Accepted;
impl DescriptionCheck for Accepted {
    fn verify_description(&self, _: &Description) -> Result<(), SchemaError> {
        Ok(())
    }
}

fn get<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some(name)))
        .map(|(_, v)| v)
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else { panic!("str") };
    s.as_str().expect("utf-8").to_owned()
}

fn failure(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(error) => format!("CompiledError:{}", error.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
    }
}

fn subject(item: &Subject) -> String {
    match item {
        Subject::CompiledScope => "scope".to_owned(),
        Subject::Ref(PlanRef::Compiled(r)) => format!("{}:{}", r.kind, r.position),
        _ => "project".to_owned(),
    }
}

/// A generated requirement's subject, as the dump spells it.
fn required(item: &Required) -> String {
    match item {
        Required::None => "-".to_owned(),
        Required::Ref(PlanRef::Compiled(r)) => format!("{}:{}", r.kind, r.position),
        Required::Unit(unit) => match unit.block_ref() {
            PlanRef::Compiled(r) => format!("unit:{}:{}", r.kind, r.position),
            PlanRef::Project(_) => "unit:project".to_owned(),
        },
        Required::Query(_) => "query".to_owned(),
        _ => "other".to_owned(),
    }
}

/// The request's premises as `_emit_compiled` builds them (py lowering lines 196-212).
fn premises(plan: &CompiledSQLPlan) -> Vec<Arc<Premise>> {
    let completed = &plan.ir.completed;
    let declaration = |value: &RecordValue| {
        let address = value.address().expect("a declaration address");
        (completed.declarations.iter())
            .find(|d| *d.address == *address)
            .expect("a declaration")
            .clone()
    };
    let int = |value: RecordValue| match value {
        RecordValue::Int(i) => i,
        _ => panic!("int"),
    };
    let string = |value: RecordValue| match value {
        RecordValue::Str(s) => s,
        _ => panic!("str"),
    };
    (completed.root.records.iter())
        .filter(|(address, _)| address.kind == "premise")
        .map(|(_, r)| {
            let scope = match r.get("scope").expect("scope") {
                RecordValue::Str(s) if s == "statement" => PremiseScope::Statement,
                RecordValue::Tuple(pair) => PremiseScope::CompiledExpression(
                    declaration(&pair[0]),
                    plan.references[pair[1].address().expect("a context")].clone(),
                ),
                other => PremiseScope::CompiledSource(declaration(other)),
            };
            Arc::new(Premise {
                position: int(r.get("position").expect("position").clone()),
                key: string(r.get("key").expect("key").clone()),
                scope,
                value: string(r.get("value").expect("value").clone()).into_bytes(),
            })
        })
        .collect()
}

/// One rendered query's line: SQL, events and generated requirements, or the raise.
fn rendered_line(ast: &Ast, at: &str, query: Arc<CompiledSQLQuery>) -> String {
    let rendered = match render_row_sql(
        ast,
        &SQLRowQueryOrCompiledSQLQuery::CompiledSQLQuery(query.clone()),
    ) {
        Ok(rendered) => rendered,
        Err(error) => return format!("{at} raise {}", error.class),
    };
    let events: Vec<String> = (rendered.events.iter())
        .map(|e| {
            format!(
                "{}/{}/{}/{}/{}/{}",
                e.kind,
                e.role,
                subject(&e.subject),
                e.start,
                e.end,
                e.origins.len()
            )
        })
        .collect();
    let request = query.request.clone();
    let generated: Vec<String> = row_generated_requirements(
        ast,
        &request,
        &SQLSelectOrSQLRowQueryOrSQLJoinQuery::CompiledSQLQuery(query),
    )
    .iter()
    .map(|r| {
        format!(
            "{}/{}/{}/{}/{}",
            r.kind,
            required(&r.subject),
            r.rule,
            (r.premises.iter())
                .map(|p| p.position.to_string())
                .collect::<Vec<_>>()
                .join(","),
            r.evidence.join(",")
        )
    })
    .collect();
    format!(
        "{at} sql={} events={} req={}",
        String::from_utf8(rendered.sql.clone()).expect("utf-8"),
        events.join(";"),
        generated.join(";")
    )
}

fn plan_of(raw: &str) -> Arc<CompiledSQLPlan> {
    let port = CompletionPortImpl;
    let description = decode(raw.as_bytes()).expect("golden payload decodes");
    let pin = content_pin(&encode(&description).expect("encode")).expect("pin");
    let (producer, compatibility) = (
        description.producer.clone(),
        description.compatibility.clone(),
    );
    let root = Arc::new(
        CompiledProjectInput::new(
            Arc::new(description),
            pin,
            producer,
            compatibility,
            Arc::new(Accepted),
        )
        .expect("root"),
    );
    let completed = derive_compiled_semantics(&port, &root, &[], None).expect("derive");
    let ir = build_compiled_query_block_ir(&completed).expect("ir");
    build_compiled_sql_plan(&port, &ir).expect("plan")
}

/// One cell's lines, as the dump renders them.
fn lines(raw: &str) -> Vec<String> {
    let plan = plan_of(raw);
    let verification = verify_compiled_sql_plan(&CompletionPortImpl, &plan).expect("verifies");
    let records = &plan.ir.completed.root.records;
    let family = match records[&Address::new("target", 0)].get("family") {
        Ok(RecordValue::Str(family)) => family.clone(),
        _ => panic!("a target family"),
    };
    let mut out = Vec::new();
    match build_compiled_requirement_report(&CompletionPortImpl, &verification) {
        Ok(report) => {
            for entry in &report.entries {
                let rules: Vec<String> = [false, true]
                    .iter()
                    .map(
                        |scopes| match compiled_original_rule(&plan, entry, *scopes) {
                            Ok(rule) => rule.to_owned(),
                            Err(error) => format!("raise:{}", failure(&error)),
                        },
                    )
                    .collect();
                out.push(format!("rule {} {} {}", entry.position, rules[0], rules[1]));
            }
        }
        Err(error) => out.push(format!("report raise {}", failure(&error))),
    }
    let request = Arc::new(CompiledPreparedEmission {
        verification,
        accepted_bytes: Vec::new(),
        normalized_bytes: Vec::new(),
        family: family.clone(),
        release: "r".to_owned(),
        sources: Vec::new(),
        premises: premises(&plan),
        bindings: Vec::new(),
        origin_subjects: Default::default(),
        scalar_meaning: None,
        report: None,
    });
    let ast = Ast::default();
    let mut bodies = Vec::new();
    for (address, record) in records {
        if !matches!(address.kind.as_str(), "values" | "table_function") {
            continue;
        }
        let definition = plan.references.get(&**address).and_then(|reference| {
            (plan.definitions.iter()).find(|d| Arc::ptr_eq(&d.r#ref, reference))
        });
        let Some(definition) = definition else {
            continue;
        };
        let RecordValue::Tuple(outputs) = record.get("outputs").expect("outputs") else {
            panic!("outputs")
        };
        let definition = Arc::new(ScopeDefinition {
            original: OrCompiled::Compiled(definition.clone()),
            terminals: (outputs.iter())
                .map(|p| Terminal::Compiled(plan.ports[p.address().expect("port")].clone()))
                .collect(),
        });
        let at = format!("{}:{}", address.kind, address.position);
        let body = match build_compiled_unit(&plan, record, &definition, &family) {
            Ok(body) => body,
            Err(error) => {
                out.push(format!("{at} raise {}", failure(&error)));
                continue;
            }
        };
        bodies.push(Unit::Values(body.clone()));
        let query = Arc::new(CompiledSQLQuery {
            request: request.clone(),
            units: vec![Unit::Values(body)],
            nodes: 0,
        });
        out.push(rendered_line(&ast, &at, query));
    }
    if bodies.len() > 1 {
        let query = Arc::new(CompiledSQLQuery {
            request: request.clone(),
            units: bodies,
            nodes: 0,
        });
        out.push(rendered_line(&ast, "all", query));
    }
    out
}

#[test]
fn compiled_render_matches_the_oracle() {
    let full = std::env::var("PIETTO_COMPILED_RENDER")
        .ok()
        .map(|path| std::fs::read_to_string(path).expect("PIETTO_COMPILED_RENDER"));
    let fixture = full
        .as_deref()
        .unwrap_or(include_str!("fixtures/compiled_render.jsonl"));
    let (mut checked, mut mismatched) = (0, Vec::new());
    for (index, line) in fixture.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("fixture line");
        let expected: Vec<String> = match get(&record, "lines").expect("lines") {
            Value::Array(items) => items.iter().map(text).collect(),
            _ => panic!("lines"),
        };
        let actual = lines(&text(get(&record, "payload").expect("payload")));
        checked += expected.len();
        for (a, e) in actual.iter().zip(&expected) {
            if a != e {
                mismatched.push(format!("{index}:\n  rust:   {a}\n  oracle: {e}"));
            }
        }
        if actual.len() != expected.len() {
            mismatched.push(format!(
                "{index}: {} vs {} lines",
                actual.len(),
                expected.len()
            ));
        }
    }
    println!("{checked} records checked");
    assert!(checked > 0, "no records");
    assert!(mismatched.is_empty(), "{}", mismatched.join("\n"));
}
