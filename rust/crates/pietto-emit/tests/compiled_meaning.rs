//! Differential test of the compiled scalar meaning path (`_sources`' compiled branch,
//! `acquire_scalar_meaning`, `verify_scalar_meaning`, py lines 117-237, and
//! `_compiled_output_entry`, py line 498) over the verified compiled plan, against the oracle.
//!
//! `tests/vectors/compiled_meaning.jsonl.zst` (`tools/emit2/dump_compiled_meaning.py`) holds the
//! golden compiled payloads whose bundle has an entry or whose ports reach a meaning or a
//! refusal, and the 25 shortest others: the bundle the compiled sources give, then each port's
//! output entry without a bundle and, when one was acquired, with it. A port of `union all` has
//! the meaning of its operands since the decision of 2026-12-24, where the oracle refused it.

use std::sync::Arc;

use pietto_emit::_project::project_scalar_meaning::{
    _compiled_output_entry, CompiledMeaningError, Declared, Meaning, Resolution,
    acquire_compiled_scalar_meaning,
};
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::ports::CompletionPortImpl;
use pietto_emit::py::TimestampMeaningOrUUIDMeaning as Law;
use pietto_plan::_project::project_sql_plan::{CompiledSQLPlan, build_compiled_sql_plan};
use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{Description, SchemaError};
use pietto_project_base::_project::recorded_payload::decode;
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

fn outcome(error: &CompiledMeaningError) -> String {
    match error {
        CompiledMeaningError::Meaning(error) => format!("ScalarMeaningError:{}", error.category),
        CompiledMeaningError::Compiled(error) => failure(error),
    }
}

fn meaning(item: Option<&Meaning>) -> String {
    match item {
        None => "None".to_owned(),
        Some(Meaning::Clock) => "clock".to_owned(),
        Some(Meaning::Converted) => "converted".to_owned(),
        Some(Meaning::UuidParameter(n)) => format!("uuid_parameter:{n}"),
        Some(Meaning::Entry(entry)) => format!("entry:{}", entry.ordinal),
        Some(Meaning::Computed(Law::TimestampMeaning(_))) => "computed:Timestamp".to_owned(),
        Some(Meaning::Computed(Law::UUIDMeaning(_))) => "computed:UUID".to_owned(),
    }
}

fn plan_of(raw: &str) -> Arc<CompiledSQLPlan> {
    let port = CompletionPortImpl;
    let (description, _) =
        decode(crate::recorded_orders::placed(raw).as_bytes()).expect("golden payload decodes");
    let root = CompiledProjectInput::new(Arc::new(description), Arc::new(Accepted)).expect("root");
    let completed = derive_compiled_semantics(&port, &root, &[], None).expect("derive");
    let ir = build_compiled_query_block_ir(&completed).expect("ir");
    build_compiled_sql_plan(&port, &ir).expect("plan")
}

/// One cell's lines, as the dump renders them.
fn lines(raw: &str) -> Vec<String> {
    let plan = plan_of(raw);
    let verification = verify_compiled_sql_plan(&CompletionPortImpl, &plan).expect("verifies");
    let mut out = Vec::new();
    let bundle = match acquire_compiled_scalar_meaning(&verification) {
        Ok(bundle) => {
            let rendered: Vec<String> = (bundle.entries.iter())
                .map(|e| {
                    let OrCompiled::Compiled(port) = &e.source_port else {
                        panic!("a compiled source port")
                    };
                    let Declared::Record(declared) = &e.declared else {
                        panic!("a compiled field record")
                    };
                    let law = match e.law {
                        Law::TimestampMeaning(_) => "TimestampMeaning",
                        Law::UUIDMeaning(_) => "UUIDMeaning",
                    };
                    let same = matches!(&e.resolution, Resolution::Fact(f)
                        if Arc::ptr_eq(f, &port.field.fact));
                    format!(
                        "{}:{}:{}:{}:{}:{}:{law}:{}",
                        e.ordinal,
                        port.r#ref.kind,
                        port.r#ref.position,
                        declared.address.kind,
                        declared.address.position,
                        e.canonical.name,
                        if same { "True" } else { "False" },
                    )
                })
                .collect();
            out.push(format!("bundle {}", rendered.join(",")));
            Some(bundle)
        }
        Err(error) => {
            out.push(format!("bundle raise {}", outcome(&error)));
            None
        }
    };
    for (address, port) in &plan.ports {
        let held: &[Option<&_>] = match &bundle {
            Some(bundle) => &[None, Some(&**bundle)],
            None => &[None],
        };
        for held in held {
            let found = match _compiled_output_entry(&verification, *held, port) {
                Ok(found) => meaning(found.as_ref()),
                Err(error) => format!("raise {}", outcome(&error)),
            };
            out.push(format!(
                "port {}:{} {} {found}",
                address.kind,
                address.position,
                if held.is_some() { "strict" } else { "loose" }
            ));
        }
    }
    out
}

#[test]
fn compiled_meaning_matches_the_oracle() {
    let fixture = crate::vectors::stored("compiled_meaning.jsonl.zst");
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
    println!("{checked} lines checked");
    assert!(checked > 0, "no records");
    assert!(mismatched.is_empty(), "{}", mismatched.join("\n"));
}
