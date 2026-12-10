//! `tests/test_sql_windows.py` (base `c32efdd`): window emission forced past its builders by
//! `forge-hooks` replacements, refused by the independent readers. Each body is what
//! `build_case` received (`dump_fixtures.py`'s `rank_cast/<target>/<call>` and
//! `window_call/<call>`). The halves that read
//! `_pietto_sql_emission_portable`, `_pietto_sql_emission_pure_boundary` or `probe.decode_public`
//! are Python test-side readers with no product counterpart: not ported.
use std::cell::Cell;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::forge_hooks::{original, patch};
use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionArtifactBase, EmissionOutcome,
};
use pietto_emit::_project::project_sql_emission_aggregation::Problem;
use pietto_emit::_project::project_sql_emission_ast::{
    Realized, build_row_requirements, query_units, realize_rows, row_parameter_leaves,
};
use pietto_emit::_project::project_sql_emission_cli::_prepare_emission_context;
use pietto_emit::_project::project_sql_emission_contract::{
    Preparation, PreparedEmission, prepare_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_emit::_project::project_sql_emission_rendering::render_row_sql;
use pietto_emit::_project::project_sql_emission_verification::{
    EmissionVerification, verify_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_windows::{WindowArgument, aggregate_casts};
use pietto_emit::ports::GuardPort;
use pietto_emit::py::SQLRowQueryOrCompiledSQLQuery as RowOrCompiled;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project_base::_project::project_compiled_schema::SchemaError;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_results::_project::project_result_output::prepare_output;

use super::common::{build, document, get, policy, s};
use crate::forge::{artifact, emission, project, supported};

/// `FAMILIES[family]` of the four ranks and buckets: (family, call, spelling).
const RANKS: [(&str, &str, &str); 4] = [
    ("row_number", "row_number()", "ROW_NUMBER()"),
    ("rank", "rank()", "RANK()"),
    ("dense_rank", "dense_rank()", "DENSE_RANK()"),
    ("ntile", "ntile(2)", "NTILE(2)"),
];

/// The patched functions' types (`forge_hooks::patch` takes the exact `fn` type).
type Casts = fn(&str, &str, &[Arc<WindowArgument>]) -> (Option<String>, Option<String>);
type RowQuery = fn(&Ast, &Arc<PreparedEmission>, &Query, Option<&dyn GuardPort>) -> bool;
type Verify = fn(&Arc<dyn EmissionArtifact>, &Arc<PreparedEmission>) -> EmissionVerification;
type InspectionVerify = fn(&EmissionArtifactBase, &Arc<PreparedEmission>) -> EmissionVerification;
type ArgumentProblem = fn(&str, &str, &[Arc<WindowArgument>]) -> Problem;

thread_local! {
    /// The family whose result cast `forced` flips (the Python closure's `family`).
    static FORCED: Cell<&'static str> = const { Cell::new("") };
}

/// The test's `forced`: the original casts, with the other target's result cast for `FORCED`.
fn forced(
    dialect: &str,
    function: &str,
    arguments: &[Arc<WindowArgument>],
) -> (Option<String>, Option<String>) {
    let (argument_cast, result_cast) = original("windowing.aggregate_casts", || {
        aggregate_casts(dialect, function, arguments)
    });
    if function != FORCED.get() {
        return (argument_cast, result_cast);
    }
    (
        argument_cast,
        (dialect != "mysql").then(|| "SIGNED".to_owned()),
    )
}

fn row_query_accepted(
    _: &Ast,
    _: &Arc<PreparedEmission>,
    _: &Query,
    _: Option<&dyn GuardPort>,
) -> bool {
    true
}

fn emission_verified(
    _: &Arc<dyn EmissionArtifact>,
    _: &Arc<PreparedEmission>,
) -> EmissionVerification {
    EmissionVerification { issues: Vec::new() }
}

fn inspection_verified(
    _: &EmissionArtifactBase,
    _: &Arc<PreparedEmission>,
) -> EmissionVerification {
    EmissionVerification { issues: Vec::new() }
}

/// tests/test_sql_windows.py::test_each_reader_refuses_a_rank_cast_for_the_other_target
///
/// Emission under the forced casts (with `emitting.verify_row_query` and the
/// `verify_project_sql_emission` of emission and inspection answering as the test's stubs) is
/// VERIFIED; compiled replay of
/// its bundle under the same casts refuses `COMPILED_WINDOW_AGGREGATE_CASTS`, and once the casts
/// are back, plain verification finds exactly `plan_ast_correspondence`.
#[test]
fn test_each_reader_refuses_a_rank_cast_for_the_other_target() {
    let doc = document();
    for target in ["postgres", "mysql"] {
        for (family, call, spelling) in RANKS {
            let case = format!("{target} {family}");
            let item = get(&doc, &format!("rank_cast/{target}/{call}"));
            FORCED.set(family);
            let patches = [
                patch("windowing.aggregate_casts", forced as Casts),
                patch("emission.verify_row_query", row_query_accepted as RowQuery),
                patch(
                    "emission.verify_project_sql_emission",
                    emission_verified as Verify,
                ),
                patch(
                    "inspection.verify_project_sql_emission",
                    inspection_verified as InspectionVerify,
                ),
            ];
            let outcome = emission(
                &s(get(item, "source")),
                &s(get(item, "contract")),
                policy(get(item, "policy")),
            );
            assert_eq!(outcome.status, "VERIFIED", "{case}");
            let live: Arc<dyn EmissionArtifact> = outcome.artifact.clone().expect("an artifact");
            let sql = String::from_utf8(live.base().expect("a base").rendered.sql.clone())
                .expect("UTF-8");
            assert_eq!(
                sql.contains(&format!("CAST({spelling}")),
                target == "postgres",
                "{case}: {sql}"
            );
            let built = build(&artifact(&outcome));
            let replayed = load_compiled(
                &built.payload,
                &built.pin,
                &built.producer,
                &built.compatibility,
                &supported(),
                Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
                &ExecArtifactPortImpl,
            )
            .and_then(|loaded| emit_compiled(&loaded, &[], None, &ExecArtifactPortImpl));
            match replayed {
                Err(SchemaError::Compiled(error)) => {
                    assert_eq!(error.0, "COMPILED_WINDOW_AGGREGATE_CASTS", "{case}");
                }
                Err(other) => panic!("{case}: not a CompiledError: {other:?}"),
                Ok(_) => panic!("{case}: compiled replay accepted the forced cast"),
            }
            drop(patches);
            let base = live.base().expect("a base");
            assert_eq!(
                verify_project_sql_emission(&live, &base.request).issues,
                ["plan_ast_correspondence"],
                "{case}"
            );
        }
    }
}

/// `prepare_project_sql_emission(checked, contract)` of the dumped item `window_call/<call>`
/// (`probe.parameterized_fixture("postgres", select_body(call), protocol=False)`), with the
/// outcome `build_case` gives the same inputs.
fn prepared(call: &str) -> (Arc<Ast>, Arc<PreparedEmission>, Arc<EmissionOutcome>) {
    let doc = document();
    let item = get(&doc, &format!("window_call/{call}"));
    let (source, contract) = (s(get(item, "source")), s(get(item, "contract")));
    let policy = policy(get(item, "policy"));
    let outcome = emission(&source, &contract, policy);
    let root = project(&[("main.pietto", &source), ("contract.json", &contract)]);
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context for {call}")
    };
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    let [owner] = owners[..] else {
        panic!("one result owner")
    };
    let ast = &context.ast;
    let checked = build_project_sql_plan(ast, &context.completed, &context.bundle, owner, policy)
        .and_then(|plan| {
            verify_project_sql_plan(
                ast,
                &plan,
                &context.completed,
                &context.bundle,
                owner,
                policy,
                None,
            )
        })
        .unwrap_or_else(|e| panic!("{call}: plan: {e:?}"));
    let Preparation::Prepared(request) =
        prepare_project_sql_emission(ast, &checked, contract.as_bytes(), None, None, false)
    else {
        panic!("{call}: not prepared")
    };
    (ast.clone(), request, outcome)
}

/// The test's hand-built artifact: `realize_rows(request)`'s row query, rendered, with its
/// requirements, the plan's fixed values and its parameter leaves' uses (`EmissionArtifact(...)`).
fn hand_built(ast: &Arc<Ast>, request: &Arc<PreparedEmission>) -> Arc<dyn EmissionArtifact> {
    let Realized::Row(realization) = realize_rows(ast, request) else {
        panic!("not a row realization")
    };
    let query = realization
        .query
        .clone()
        .expect("type(query) is SQLRowQuery");
    let rendered = render_row_sql(ast, &RowOrCompiled::SQLRowQuery(query.clone())).expect("SQL");
    let query = Query::SQLRowQuery(query);
    let (original, generated) = build_row_requirements(ast, request, &query);
    let plan = request.plan().expect("a plan");
    let parameter_uses = (row_parameter_leaves(query_units(&query)).iter())
        .map(|leaf| leaf.r#use().clone())
        .collect();
    Arc::new(EmissionArtifactBase {
        arena: ast.clone(),
        request: request.clone(),
        ast: query,
        rendered,
        original_requirements: original,
        generated_requirements: generated,
        fixed_values: plan.fixed_envelope.values.clone(),
        parameter_uses,
    })
}

fn no_argument_problem(_: &str, _: &str, _: &[Arc<WindowArgument>]) -> Problem {
    None
}

fn legacy_casts(_: &str, _: &str, _: &[Arc<WindowArgument>]) -> (Option<String>, Option<String>) {
    (None, Some("pg_catalog.int8".to_owned()))
}

/// tests/test_sql_windows.py::test_independent_readers_reject_decimal_sum_window_artifacts
///
/// `sum(money)` over a window is refused PIE-B1004 `decimal_aggregate_range_proof_missing`; the
/// artifact hand-built with `windowing.aggregate_argument_problem` answering None (and, for
/// `legacy_cast`, `windowing.aggregate_casts` answering the old Int result cast) fails plain
/// verification with `plan_ast_correspondence`.
#[test]
fn test_independent_readers_reject_decimal_sum_window_artifacts() {
    for legacy_cast in [false, true] {
        let (ast, request, refused) = prepared("sum(money)");
        assert!(refused.artifact.is_none());
        let blockers: Vec<_> = (refused.blockers.iter())
            .map(|b| (b.code.as_str(), b.detail.as_str()))
            .collect();
        assert_eq!(
            blockers,
            [("PIE-B1004", "decimal_aggregate_range_proof_missing")]
        );
        let artifact = {
            let _problem = patch(
                "windowing.aggregate_argument_problem",
                no_argument_problem as ArgumentProblem,
            );
            let _casts =
                legacy_cast.then(|| patch("windowing.aggregate_casts", legacy_casts as Casts));
            hand_built(&ast, &request)
        };
        let verdict = verify_project_sql_emission(&artifact, &request);
        assert!(!verdict.verified(), "legacy_cast={legacy_cast}");
        assert!(
            verdict
                .issues
                .iter()
                .any(|i| i == "plan_ast_correspondence"),
            "legacy_cast={legacy_cast}: {:?}",
            verdict.issues
        );
    }
}

fn i32_max_2147483648() -> i64 {
    2_147_483_648
}

fn i32_max_i64_max() -> i64 {
    i64::MAX
}

/// tests/test_sql_windows.py::test_independent_verifiers_reject_coherent_faulty_builder_arguments
///
/// A structural argument past PostgreSQL's int4 is refused at emission; the artifact hand-built
/// with `windowing.I32_MAX` raised to the argument (SQL, ranges and argument facts rebuilt
/// together) fails plain verification, and `prepare_output` refuses it with a ValueError.
#[test]
fn test_independent_verifiers_reject_coherent_faulty_builder_arguments() {
    let values: [(i64, fn() -> i64); 2] = [
        (2_147_483_648, i32_max_2147483648),
        (i64::MAX, i32_max_i64_max),
    ];
    for function in ["ntile", "nth_value", "lag", "lead"] {
        for (value, raised) in values {
            let call = if function == "ntile" {
                format!("ntile({value})")
            } else {
                format!("{function}(id, {value})")
            };
            let (ast, request, refused) = prepared(&call);
            assert!(refused.artifact.is_none(), "{call}");
            let artifact = {
                let _limit = patch("windowing.I32_MAX", raised);
                let artifact = hand_built(&ast, &request);
                assert!(
                    !verify_project_sql_emission(&artifact, &request).verified(),
                    "{call}"
                );
                artifact
            };
            match prepare_output(&InspectionArtifact::Project(artifact), None) {
                Err(raise) => assert!(raise.is_value_error(), "{call}: {raise:?}"),
                Ok(_) => panic!("{call}: prepare_output accepted the artifact"),
            }
        }
    }
}
