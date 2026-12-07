//! `project_refinement.prepare_refinement` and `project_refinement_verification` against the
//! oracle (`tools/exec1/dump_refinement.py`, 191f0eed): every VERIFIED emission (PRESERVE) of every
//! corpus PostgreSQL/MySQL project (copied in-crate from `baseline/corpus/inputs/project`), per
//! token variant the retained requirements, `prepare_output` and `prepare_refinement` (`lower`
//! then `verify_refinement`); a prepared value's `reads_now`, placeholder counts, page coordinate
//! count and page `syntax_work`, `verify_native`'s verdicts on the rendered statement, a page of
//! size 7 and a cut native, and `verify_refinement`'s verdicts on fifteen mutants of the value.
//! `PIETTO_REFINEMENT=<file>` reads another dump.
#![allow(clippy::arc_with_non_send_sync)] // syntax holds non-Sync plan values; the test is single-threaded

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::results_raised;
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, retained_requirements};
use pietto_exec::_project::project_refinement::{
    RefinedQuery, TieRefinement, UnitRefinement, prepare_refinement,
};
use pietto_exec::_project::project_refinement_rendering::{
    NativeStatement, Statement, Syntax, render, syntax_work,
};
use pietto_exec::_project::project_refinement_verification::{
    _page_coordinates, _page_statement, _placeholders, page_syntax, reads_now, verify_native,
    verify_refinement,
};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_result_output::{GeneralOutput, prepare_output};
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

fn raised(stage: &str, error: &Raised) -> Value {
    Value::Array(vec![text(stage), text(error.class), text(&error.message)])
}

fn verdict<T>(result: Result<T, Raised>) -> Value {
    match result {
        Ok(_) => Value::Null,
        Err(e) => Value::Array(vec![text(e.class), text(&e.message)]),
    }
}

/// `dict(sort_keys=True)`.
fn object(mut items: Vec<(&str, Value)>) -> Value {
    items.sort_by(|a, b| a.0.cmp(b.0));
    Value::Object(
        items
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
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

/// A field-by-field copy (`dataclasses.replace` with no change).
fn copy(v: &RefinedQuery) -> RefinedQuery {
    RefinedQuery {
        original: v.original.clone(),
        output: v.output.clone(),
        policy: v.policy.clone(),
        sources: v.sources.clone(),
        source_states: v.source_states.clone(),
        units: v.units.clone(),
        statement: v.statement.clone(),
        prefix: v.prefix.clone(),
        erasure: v.erasure.clone(),
    }
}

fn copy_unit(u: &UnitRefinement) -> UnitRefinement {
    UnitRefinement {
        original: u.original.clone(),
        address: u.address,
        rule: u.rule.clone(),
        dependencies: u.dependencies.clone(),
        ctes: u.ctes.clone(),
        terminal: u.terminal.clone(),
        public_names: u.public_names.clone(),
        key_names: u.key_names.clone(),
        coordinates: u.coordinates.clone(),
        order_names: u.order_names.clone(),
        order_coordinates: u.order_coordinates.clone(),
        directions: u.directions.clone(),
        capacity: u.capacity.clone(),
    }
}

/// `dump_refinement.mutants`, in its order.
fn mutants(value: &RefinedQuery) -> Vec<(&'static str, RefinedQuery)> {
    let with = |change: &dyn Fn(&mut RefinedQuery)| {
        let mut v = copy(value);
        change(&mut v);
        v
    };
    let statement = |change: &dyn Fn(&mut Statement)| {
        with(&|v| {
            let mut st = (*v.statement).clone();
            change(&mut st);
            v.statement = Arc::new(st);
        })
    };
    let last = |change: &dyn Fn(&mut UnitRefinement)| {
        with(&|v| {
            let mut u = copy_unit(v.units.last().expect("units"));
            change(&mut u);
            *v.units.last_mut().expect("units") = Arc::new(u);
        })
    };
    vec![
        ("prefix", with(&|v| v.prefix.push('x'))),
        (
            "prefix_other",
            with(&|v| v.prefix = "__pietto_r2_0_".to_owned()),
        ),
        (
            "policy",
            with(&|v| {
                v.policy = Arc::new(TieRefinement {
                    choice: "other".to_owned(),
                })
            }),
        ),
        (
            "source_states",
            with(&|v| {
                v.source_states.pop();
            }),
        ),
        (
            "erasure_short",
            with(&|v| {
                v.erasure.pop();
            }),
        ),
        ("erasure_reversed", with(&|v| v.erasure.reverse())),
        ("units_empty", with(&|v| v.units.clear())),
        ("units_reversed", with(&|v| v.units.reverse())),
        (
            "ctes_short",
            statement(&|st| {
                st.ctes.pop();
            }),
        ),
        (
            "ctes_duplicate",
            statement(&|st| {
                let first = st.ctes[0].clone();
                st.ctes.push(first);
            }),
        ),
        (
            "cte_name",
            statement(&|st| {
                let mut first = (*st.ctes[0]).clone();
                first.name.push('x');
                st.ctes[0] = Arc::new(first);
            }),
        ),
        ("recursive", statement(&|st| st.recursive = !st.recursive)),
        (
            "query_orders",
            statement(&|st| {
                let mut query = (*st.query).clone();
                query.orders.clear();
                st.query = Arc::new(query);
            }),
        ),
        ("last_rule", last(&|u| u.rule.push('x'))),
        (
            "last_ctes",
            last(&|u| {
                u.ctes.pop();
            }),
        ),
    ]
}

/// One fact, as `dump_refinement.refined` writes it.
fn refined(
    artifact: &Artifact,
    output: &Arc<GeneralOutput>,
    sources: &[Arc<RetainedSourceRequirement>],
) -> Value {
    let policy = Arc::new(TieRefinement::default());
    let value = match prepare_refinement(artifact, sources, &policy, Some(output.clone()), None) {
        Ok(value) => value,
        Err(error) => return raised("prepare", &error),
    };
    let now = reads_now(&value).expect("reads_now");
    let count = |st: &Statement| int(_placeholders(st).expect("placeholders").len() as i64);
    let page = |c: bool| _page_statement(&value, c).expect("page statement");
    let work = |st: Statement| int(syntax_work(Syntax::Statement(&st), 1 << 40).expect("work"));
    let mut facts = vec![
        ("now", Value::Bool(now)),
        (
            "placeholders",
            Value::Array(vec![count(&value.statement), count(&page(true))]),
        ),
        (
            "page_coordinates",
            int(_page_coordinates(&value).len() as i64),
        ),
        (
            "page_work",
            Value::Array(vec![work(page(false)), work(page(true))]),
        ),
        (
            "mutants",
            object(
                mutants(&value)
                    .iter()
                    .map(|(name, m)| (*name, verdict(verify_refinement(m))))
                    .collect(),
            ),
        ),
    ];
    let natives = if now {
        Value::Array(vec![text("now")])
    } else {
        let rendered = render(&value.statement, artifact, &[], None, None).and_then(|native| {
            let (statement, controls) = page_syntax(&value, None, 7)?;
            Ok((
                native,
                render(&Arc::new(statement), artifact, &controls, None, None)?,
            ))
        });
        match rendered {
            Err(error) => raised("render", &error),
            Ok((native, page)) => {
                let cut = NativeStatement {
                    statement: native.statement.clone(),
                    sql: native.sql[..native.sql.len().saturating_sub(1)].to_vec(),
                    uses: native.uses.clone(),
                    arguments: native.arguments.clone(),
                };
                Value::Array(vec![
                    verdict(verify_native(&native, &value, None, None, None)),
                    verdict(verify_native(&page, &value, None, Some(7), None)),
                    verdict(verify_native(&cut, &value, None, None, None)),
                ])
            }
        }
    };
    facts.push(("natives", natives));
    Value::Array(vec![text("ok"), object(facts)])
}

#[test]
fn refinement_matches_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let corpus = manifest.join("tests/fixtures/corpus/project");
    let path = std::env::var("PIETTO_REFINEMENT").map_or_else(
        |_| manifest.join("tests/fixtures/refinement.jsonl"),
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
            match prepare_output(&artifact.held(), None) {
                Err(error) => got.push(raised("output", &results_raised(error))),
                Ok(output) => {
                    let sources = artifact.fields().sources().to_vec();
                    for tokens in TOKENS {
                        let inputs: Vec<R2SourceInput> =
                            sources.iter().map(|s| declaration(s, tokens)).collect();
                        match retained_requirements(&artifact, &inputs) {
                            Err(error) => got.push(raised("sources", &error)),
                            Ok(requirements) => {
                                got.push(refined(&artifact, &output, &requirements))
                            }
                        }
                    }
                }
            }
            let wants = items(get(want, "facts"));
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
    let shown: Vec<&str> = failures.iter().take(12).map(String::as_str).collect();
    assert!(
        failures.is_empty(),
        "{} of {cells}:\n{}",
        failures.len(),
        shown.join("\n")
    );
    println!("refinement oracle: {cells}/{cells} facts equal");
}
