//! `tests/test_execution_query_lifecycle.py` (base `c32efdd`): the offline refusals of the
//! PostgreSQL request and its source capability.

use std::sync::Arc;

use pietto_exec::_project::project_execution_source::{
    RetainedSourceRequirement, verify_requirement,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;

use crate::forge::{
    HIGH, LOW, artifact, contract, emission, pg_access, prepare, product_source, template,
};

/// `product.build_source(directory, "postgres")`'s artifact: the product source over its own
/// emission input (the statement environment of the rows probe is the same premise set).
fn product_artifact() -> pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact {
    let outcome = emission(
        &product_source("postgres"),
        &contract("postgres", LOW, HIGH, None),
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    artifact(&outcome)
}

/// tests/test_execution_query_lifecycle.py::test_source_capability_is_scoped_and_not_required_for_non_r2
#[test]
fn test_source_capability_is_scoped_and_not_required_for_non_r2() {
    let original = product_artifact();
    let sources = original.fields().sources().to_vec();
    verify_requirement(None, &sources, "postgres").expect("not required");
    let requirement = |tokens: [&str; 2]| RetainedSourceRequirement {
        source: sources[0].clone(),
        provider: "provider".to_owned(),
        version: "v1".to_owned(),
        revision: "view-v1".to_owned(),
        registry_namespace: "public".to_owned(),
        registry_name: "versions".to_owned(),
        definition: "definition".to_owned(),
        token_columns: tokens.map(str::to_owned).to_vec(),
        role: "pietto_query".to_owned(),
        provider_guarantee: "provider guarantee of retained immutable complete domain".to_owned(),
    };
    let required = Arc::new(requirement(["part", "lid"]));
    verify_requirement(Some(&required), &sources[..1], "postgres").expect("scoped");
    let other = product_artifact();
    let refused = verify_requirement(Some(&required), other.fields().sources(), "postgres");
    assert!(
        matches!(&refused, Err(e) if e.0.contains("SOURCE_ROOT")),
        "{refused:?}"
    );
    let doubled = Arc::new(requirement(["part", "part"]));
    let refused = verify_requirement(Some(&doubled), &sources[..1], "postgres");
    assert!(
        matches!(&refused, Err(e) if e.0.contains("SOURCE_TOKENS")),
        "{refused:?}"
    );
}

/// tests/test_execution_query_lifecycle.py::test_real_predicate_keeps_existing_pb_boundary
///
/// Forbid route (INDEX §4): the refusal is `prepare_execution`'s own, before any owner exists,
/// so no connection is attempted (Rust's `prepare_execution` has no connection to make).
#[test]
fn test_real_predicate_keeps_existing_pb_boundary() {
    // `where id > 1` under bind_safe_literals over the emission input with the identifier case
    // and the parameter protocol: the rows probe's template.
    let t = template();
    assert!(!t.artifact.fields().parameter_uses().is_empty());
    assert_py_err!(
        prepare(&t.artifact, pg_access()),
        ["ResultError"],
        "PRODUCER_UNSUPPORTED"
    );
}

/// tests/test_execution_query_lifecycle.py::test_metadata_and_nullable_values_are_checked_without_arrow
///
/// `CheckedRows` is the Python helper's payload: `bind_native_projection` over the fake cursor's
/// description, then `scalar._value` of each value against its bound field.
#[test]
fn test_metadata_and_nullable_values_are_checked_without_arrow() {
    use pietto_exec::_project::project_execution_reader::{
        NativeMeta, PgColumnMeta, bind_native_projection,
    };
    use pietto_results::_project::project_arrow_result::{_value, Value};
    use pietto_results::_project::project_result_binding::Bound;

    let request = prepare(&product_artifact(), pg_access()).expect("request");
    let meta = |name: &str, type_code| {
        NativeMeta::Postgres(PgColumnMeta {
            name: name.to_owned(),
            type_code,
            null_ok: None,
            precision: None,
            scale: None,
            display_size: None,
            internal_size: None,
        })
    };
    let description = [meta("renamed", 20), meta("other", 20)];
    let producer = bind_native_projection(&request, Some(&description)).expect("bound");
    let accept =
        |row: [Value; 2]| -> Result<(), pietto_results::_project::project_result_contract::Raise> {
            for (value, bound) in row.iter().zip(&producer.fields) {
                let Bound::Field(bound) = bound else {
                    panic!("a scalar field")
                };
                _value(value, &bound.leaf(), false)?;
            }
            Ok(())
        };
    assert_py_err!(
        accept([Value::None, Value::Int(pyvalue::PyInt::from(0i64))]),
        ["ResultError"],
        "NULL"
    );
    assert_py_err!(
        accept([Value::Float(1.0), Value::Int(pyvalue::PyInt::from(0i64))]),
        ["ResultError"],
        "VALUE_DOMAIN"
    );
    let changed = [meta("renamed", 23), description[1].clone()];
    assert_py_err!(
        bind_native_projection(&request, Some(&changed)),
        ["ResultError"],
        "EXECUTION_METADATA"
    );
}

/// tests/test_execution_query_lifecycle.py::test_real_unfulfilled_obligation_is_refused_before_connect
///
/// The bare request `ProjectSingleMatchRequest(owner=, use=)` for the `on True` join leaves the
/// original enforcement unfulfilled: the plan requires downstream enforcement and the emission
/// is BLOCKED with no artifact. `prepare_execution(None, ...)` is type-enforced
/// (`prepare_execution(artifact: &EmissionArtifactOrCompiledEmissionArtifact, ..)`), and Rust's
/// `prepare_execution` makes no connection.
#[test]
fn test_real_unfulfilled_obligation_is_refused_before_connect() {
    use super::common::{document, get, join_contract, planned_matches, s};

    const BODY: &str = "query result:\n    from lhs\n    let r = rhs\n    inner join r on True\n    select:\n        value = lhs.id\n";
    // `probe.join_witness("postgres", BODY)`: the two-source header every join witness shares.
    let doc = document();
    let captured = s(get(get(&doc, "captures/postgres"), "source"));
    let header = captured.split("query result").next().expect("header");
    let (contract, policy) = join_contract("postgres");
    let (enforced, outcome) = planned_matches(
        &format!("{header}{BODY}"),
        &contract,
        policy,
        |_, _| true,
        false,
    );
    assert_eq!(outcome.status, "BLOCKED", "{:?}", outcome.diagnostics);
    assert!(outcome.artifact.is_none());
    let blockers: Vec<_> = (outcome.blockers.iter())
        .map(|b| (b.code.as_str(), b.detail.as_str()))
        .collect();
    assert_eq!(
        blockers,
        [("PIE-B1006", "original_enforcement_not_fulfilled")]
    );
    assert!(!enforced.is_empty() && enforced.iter().all(|&e| e));
}
