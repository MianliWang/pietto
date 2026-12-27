//! `tests/test_execution_guard_lifecycle.py` (base tree `c32efdd`): the rows that read no private
//! owner state. `synthetic_owner`'s rows (status, violation, cancel) are in-crate
//! (`src/_project/project_execution_postgres/forge_l5fp_qbir1.rs`). The manifest programs are
//! `fixtures/guard_preparation.jsonl`'s lines (`planned(tmp_path)` is `bag_one`).

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionLimits, PostgresAccess, verify_execution_request,
};
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::_project::project_execution_reader::{
    AdbcColumnMeta, MySQLColumnMeta, NativeMeta, bind_native_output, check_native_column,
    decode_native_rows,
};
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_guard_context::{
    GuardContextFace, GuardContextFaceMethods, GuardOwner, ObservedGuardOwner,
};
use pietto_exec::_project::project_guard_preparation::{
    GuardedPreparation, prepare_guarded_output,
};
use pietto_exec::_project::project_guard_program::{
    GuardProgram, prepare_program, pure_static_proofs, statement_for,
};
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_runtime::{
    GuardRequest, GuardRun, GuardedExecutionRequest, ObservedGuardRequest,
    prepare_guarded_execution, verify_guarded_execution,
};
use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess as Access,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_arrow_result::Value;
use pietto_results::_project::project_result_output::{Column, OutputColumn, prepare_output};
use pyvalue::{PyInt, PyStr};

use crate::guard_fixture;

/// `_pietto_execution_guard_cases.DIRECT`.
const DIRECT: &str = "query result:\n    from lhs\n    let r = rhs\n    inner join r on lhs.id == r.id\n    select:\n        left_id = lhs.id\n        right_key = r.key\n";

/// `PostgresAccess("127.0.0.1", 5432, "lab", "reader", "not-live", "disable")`.
fn access() -> Access {
    Access::PostgresAccess(Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 5432,
        database: "lab".to_owned(),
        user: "reader".to_owned(),
        password: "not-live".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    }))
}

/// `prepare_guarded_execution(prepared, access, refinement=, allow_guard_sql=True)`.
fn guarded(
    prepared: &Arc<GuardedPreparation>,
    refinement: Option<Arc<pietto_exec::_project::project_refinement::RefinedQuery>>,
) -> Arc<GuardedExecutionRequest> {
    prepare_guarded_execution(
        prepared,
        access(),
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        refinement,
        true,
        None,
        "",
        None,
    )
    .expect("a guarded request")
}

/// `bag_one` (`planned(tmp_path, target)`), its own directory per test.
fn bag_one(target: &str, variant: &str) -> Arc<GuardedPreparation> {
    let index = if target == "mysql" { 1 } else { 0 };
    guard_fixture::edited(index, "bag_one", target, variant, |line| {
        assert!(line.contains(&DIRECT.replace('\n', "\\n")), "DIRECT body");
        line.to_owned()
    })
}

/// `SimpleNamespace(verify_owned=lambda _: None)`: a context of no guard context class.
struct Namespace(Arc<GuardProgram>);
impl GuardContextFace for Namespace {}
impl GuardContextFaceMethods for Namespace {
    fn class(&self) -> &'static str {
        "SimpleNamespace"
    }
    fn program(&self) -> &Arc<GuardProgram> {
        &self.0
    }
    fn route(&self) -> &str {
        "postgres_rows"
    }
    fn verify_owned(&self, _: &dyn GuardOwner) -> Result<(), Raised> {
        Ok(())
    }
}

/// tests/test_execution_guard_lifecycle.py::test_old_execution_cannot_borrow_pending_guarded_request
///
/// `run.request` is `synthetic_owner`'s guarded request; the owner's base request is
/// `request.execution` (Python's `owner.request`), which the plain verifier refuses. The
/// synthetic owner's run itself is built in-crate (`forge_l5fp_qbir1::synthetic_owner`).
#[test]
fn test_old_execution_cannot_borrow_pending_guarded_request() {
    let request = guarded(&bag_one("postgres", "-old-execution"), None);
    verify_guarded_execution(&GuardRequest::Guarded(request.clone())).expect("a guarded request");
    let owner = PostgresExecution::new(CompiledExecution::Guarded(request.clone())).expect("owner");
    assert!(Arc::ptr_eq(&owner.request, &request.execution));
    assert_py_err!(verify_execution_request(&owner.request), ["ValueError"]);
    let context = Arc::new(Namespace(request.program.clone()));
    assert_py_err!(
        GuardRun::new(GuardRequest::Guarded(request), context, &owner),
        ["ValueError"],
        "GUARD_CONTEXT_OWNER"
    );
}

/// tests/test_execution_guard_lifecycle.py::test_original_right_bound_is_static_without_guard_sql
///
/// Parametrized over `limit` 0 and 1: the manifest's `right_limit_0`/`right_limit_1` lines are
/// the test's body (asserted on the line). Python's `native.sql is preparation.artifact.rendered.sql`
/// is byte equality here (`Vec<u8>` has no identity to share).
#[test]
fn test_original_right_bound_is_static_without_guard_sql() {
    for limit in [0, 1] {
        // A limit that keeps a row needs an order without ties.
        let order = ["", "    order by id\n"][limit];
        let body = format!(
            "table right_named:\n    from rhs\n    select:\n        id\n        key\n{order}    limit {limit}\n{}",
            DIRECT.replace("let r = rhs", "let r = right_named")
        );
        let name = format!("right_limit_{limit}");
        let preparation = guard_fixture::edited(24 + 2 * limit, &name, "postgres", "-l5fp", |l| {
            assert!(
                l.contains(&body.replace('\n', "\\n")),
                "{name}: the test's body"
            );
            l.to_owned()
        });
        let program = prepare_program(&preparation, None, None).expect("a program");
        assert_eq!(program.subjects.len(), 1);
        assert!(!pure_static_proofs(&program, &program.subjects[0]).is_empty());
        let native = render_guard(&statement_for(&program, "data", None).expect("a statement"))
            .expect("a data statement");
        assert_eq!(native.sql, preparation.artifact.fields().rendered().sql);
        assert!(native.statement.subjects.is_empty());
        assert!(native.uses.iter().all(|u| u.domain == "original"));
    }
}

/// `_pietto_execution_refinement.capabilities(artifact)` (width 1).
fn capabilities(artifact: &Artifact) -> Vec<Arc<RetainedSourceRequirement>> {
    (artifact.fields().sources().iter())
        .map(|source| {
            Arc::new(RetainedSourceRequirement {
                source: source.clone(),
                provider: "explicit-fixture-provider".to_owned(),
                version: "v1".to_owned(),
                revision: "r1".to_owned(),
                registry_namespace: source.namespace.clone(),
                registry_name: "registry".to_owned(),
                definition: "explicit fixture view definition".to_owned(),
                token_columns: vec!["key0".to_owned()],
                role: "pietto_query".to_owned(),
                provider_guarantee: "Fixture declaration only; fresh native admission is separate."
                    .to_owned(),
            })
        })
        .collect()
}

/// tests/test_execution_guard_lifecycle.py::test_refined_guard_request_unwraps_one_base_execution
///
/// Python's `owner._connection is None` is private here; a constructed owner has no session or
/// context either (`session_id`, `context`).
#[test]
fn test_refined_guard_request_unwraps_one_base_execution() {
    let preparation = bag_one("postgres", "-refined");
    let output = prepare_guarded_output(&preparation, None).expect("a guarded output");
    let query = prepare_refinement(
        &preparation.artifact,
        &capabilities(&preparation.artifact),
        &Arc::new(TieRefinement::default()),
        Some(output),
        None,
    )
    .expect("a refinement");
    let request = guarded(&preparation, Some(query.clone()));
    let owner = PostgresExecution::new(CompiledExecution::Guarded(request.clone())).expect("owner");
    assert!(Arc::ptr_eq(&owner.request, &request.execution));
    let refined = owner.refined_request.as_ref().expect("a refined request");
    assert!(Arc::ptr_eq(&refined.refinement, &query));
    assert!(
        owner
            .guarded_request
            .as_ref()
            .is_some_and(|g| Arc::ptr_eq(g, &request))
    );
    assert!(owner.enumeration.is_none() && owner.session_id.is_none() && owner.context.is_none());
}

fn int(n: i64) -> Value {
    Value::Int(PyInt::from(n))
}

fn text(t: &str) -> Value {
    Value::Str(PyStr::from(t))
}

/// `(name, code, None, None, None, None, 1, flags, charset)`, and the length that MySQL gives a
/// `TEXT` of 1024 characters.
fn my(name: &str, type_code: i64, flags: i64, charset: i64) -> NativeMeta {
    NativeMeta::MySQL(MySQLColumnMeta {
        name: name.to_owned(),
        type_code,
        null_ok: Some(1),
        flags,
        column_length: if type_code == 252 { 16 * 1024 } else { 0 },
        decimals: 0,
        charset,
    })
}

fn rows_debug(rows: &[Vec<Value>]) -> String {
    format!("{rows:?}")
}

/// tests/test_execution_guard_lifecycle.py::test_observed_transport_consumer_cannot_create_pg_execution_authority
///
/// Parametrized over `(mysql_rows, mysql)` and `(postgres_adbc, postgres)`. Both forgeries are
/// type-enforced: `PostgresExecution(ObservedGuardRequest)` (`PostgresExecution::new` takes a
/// `CompiledExecution`, which has no observed variant) and `object.__setattr__(native.uses[0],
/// "value", -0.0)` (`Arc<ParameterUse>` behind the run's private state, no interior mutability).
/// The observed run's own answers are ported.
#[test]
fn test_observed_transport_consumer_cannot_create_pg_execution_authority() {
    for (route, target) in [("mysql_rows", "mysql"), ("postgres_adbc", "postgres")] {
        let program = prepare_program(&bag_one(target, &format!("-observed-{route}")), None, None)
            .expect("a program");
        let request = Arc::new(ObservedGuardRequest {
            program: program.clone(),
            limits: Arc::new(ExecutionLimits::default()),
            isolation: "repeatable read".to_owned(),
            allow_guard_sql: true,
        });
        let fields = program.preparation.artifact.fields();
        let release = match fields {
            ArtifactFields::Project(a) => a.request.release.clone(),
            ArtifactFields::Compiled(a) => a.request.release.clone(),
        };
        let str_value = |t: &str| PyValue::Str(PyStr::from(t));
        let environment = vec![
            str_value(&release),
            str_value("repeatable read"),
            PyValue::Bool(true),
            str_value(if target == "mysql" { "utf8mb4" } else { "UTF8" }),
        ];
        let sources = (fields.sources().iter())
            .map(|s| (s.clone(), vec![str_value("synthetic view definition")]))
            .collect();
        let owner = ObservedGuardOwner::new(
            request,
            route,
            123,
            "synthetic-observer",
            environment,
            sources,
            None,
        )
        .expect("an observed owner");
        owner
            .guards()
            .prepare_submission(&owner)
            .expect("a submission");
        let names = [
            format!("{}channel", program.prefix),
            format!("{}g0", program.prefix),
            "left_id".to_owned(),
            "right_key".to_owned(),
        ];
        let metadata: Vec<_> = (names.iter().enumerate())
            .map(|(i, n)| {
                if target == "mysql" {
                    my(n, 8, 0, 63)
                } else {
                    NativeMeta::Adbc(AdbcColumnMeta {
                        ordinal: i as i64,
                        name: n.clone(),
                        r#type: "int64".to_owned(),
                        metadata: Vec::new(),
                        nullable: Some(true),
                    })
                }
            })
            .collect();
        let public = (owner.guards())
            .accept_header(
                &owner,
                &metadata,
                Some(&[int(0), int(0), Value::None, Value::None]),
            )
            .expect("a status header");
        let rows = (owner.guards())
            .public_rows(&owner, vec![vec![int(1), int(0), int(1), Value::None]])
            .expect("public rows");
        assert_eq!(rows_debug(&rows), rows_debug(&[vec![int(1), Value::None]]));
        if target == "postgres" {
            let ordinals = |meta: &[NativeMeta]| -> Vec<i64> {
                (meta.iter())
                    .filter_map(|m| match m {
                        NativeMeta::Adbc(m) => Some(m.ordinal),
                        _ => None,
                    })
                    .collect()
            };
            assert_eq!(ordinals(&public), [0, 1]);
            assert_eq!(ordinals(&metadata), [0, 1, 2, 3]);
        }
        owner.close();
    }
}

fn output_column(column: &Column) -> &Arc<OutputColumn> {
    match column {
        Column::Output(c) => c,
        Column::Nested(_) => panic!("a nested column"),
    }
}

/// tests/test_execution_guard_lifecycle.py::test_materialized_mysql_text_has_a_guarded_only_physical_abi
///
/// An ordinary output takes the description too: DISTINCT, GROUP BY and a set materialize its
/// text as a guarded statement does.
///
/// `case_preparation(tmp, "mysql", bound_four)` is the manifest's `bound_four` mysql line; the
/// ordinary preparation is that line with `requested=False` (`planned(..., body=case["body"],
/// requested=False, policy="bind_safe_literals")`: the same contract). Python's check that no
/// metadata byte is rewritten is the parameter's type here (`&[NativeMeta]`).
#[test]
fn test_materialized_mysql_text_has_a_result_only_physical_abi() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let prepared = guard_fixture::prepared(85, "bound_four", "mysql");
    let output = prepare_guarded_output(&prepared, None).expect("a guarded output");
    let metadata = [
        my("left_id", 8, 0, 63),
        my("right_key", 8, 0, 63),
        my("flag", 8, 0, 63),
        my("ratio", 5, 0, 63),
        my("note", 252, 144, 309),
    ];
    let (producer, rows) = decode_native_rows(
        &output,
        "mysql_rows",
        Some(&metadata),
        &[vec![
            int(1),
            Value::None,
            int(1),
            Value::Float(0.0),
            text("v"),
        ]],
    )
    .expect("decoded rows");
    assert!(
        producer
            .output
            .as_ref()
            .is_some_and(|o| Arc::ptr_eq(o, &output))
    );
    // Python's `rows == ((1, None, True, 0.0, "v"),)` holds by `1 == True`: the decoder returns
    // the MySQL integer unchanged (no inferred conversion), as here.
    assert_eq!(
        rows_debug(&rows),
        rows_debug(&[vec![
            int(1),
            Value::None,
            int(1),
            Value::Float(0.0),
            text("v")
        ]])
    );
    let column = output_column(output.columns.last().expect("a column"));
    assert_py_err!(
        check_native_column(
            column.realization.as_deref().expect("a realization"),
            "mysql_rows",
            &metadata[4],
            &column.label,
            column.ordinal,
            None,
            None,
        ),
        ["ResultError"],
        "EXECUTION_METADATA"
    );
    for index in [7, 8, 1, 0] {
        let mut bad = metadata.to_vec();
        let NativeMeta::MySQL(note) = &mut bad[4] else {
            panic!("MySQL metadata")
        };
        match index {
            7 => note.flags = 128,
            8 => note.charset = 63,
            1 => note.column_length = 8192,
            _ => note.name = "foreign".to_owned(),
        }
        assert_py_err!(
            bind_native_output(&output, "mysql_rows", Some(&bad)),
            ["ResultError"],
            "EXECUTION_METADATA"
        );
    }
    let ordinary = guard_fixture::edited(85, "bound_four", "mysql", "-ordinary", |line| {
        line.replacen(
            r#""options": {"policy": "bind_safe_literals"}"#,
            r#""options": {"policy": "bind_safe_literals", "requested": false}"#,
            1,
        )
    });
    let held = match &ordinary.artifact {
        Artifact::EmissionArtifact(a) => InspectionArtifact::Project(a.clone()),
        Artifact::GuardedArtifact(a) => InspectionArtifact::Project(a.clone()),
        Artifact::CompiledEmissionArtifact(a) => InspectionArtifact::Compiled(a.clone()),
        Artifact::CompiledGuardedArtifact(_) => panic!("a compiled guarded artifact"),
    };
    let old_output = prepare_output(&held, None).expect("an ordinary output");
    bind_native_output(&old_output, "mysql_rows", Some(&metadata)).expect("the same text");
    assert_py_err!(
        decode_native_rows(
            &output,
            "mysql_rows",
            Some(&metadata),
            &[vec![
                int(1),
                Value::None,
                int(1),
                Value::Float(0.0),
                Value::Bytes(vec![0xff])
            ]],
        ),
        ["ResultError"]
    );
}

/// tests/test_execution_guard_lifecycle.py::test_guarded_source_text_projection_keeps_physical_source_admission_exact
#[test]
fn test_guarded_source_text_projection_keeps_physical_source_admission_exact() {
    let prepared = guard_fixture::prepared(3, "source_text_wide", "mysql");
    let output = prepare_guarded_output(&prepared, None).expect("a guarded output");
    let metadata = [my("left_id", 8, 0, 63), my("right_key", 252, 144, 309)];
    let (_producer, rows) = decode_native_rows(
        &output,
        "mysql_rows",
        Some(&metadata),
        &[vec![int(1), text("v")]],
    )
    .expect("decoded rows");
    assert_eq!(rows_debug(&rows), rows_debug(&[vec![int(1), text("v")]]));
    let column = output_column(&output.columns[1]);
    assert!(column.source_field.is_some());
    assert_py_err!(
        check_native_column(
            column.realization.as_deref().expect("a realization"),
            "mysql_rows",
            &metadata[1],
            &column.label,
            column.ordinal,
            column.source_field.as_ref(),
            None,
        ),
        ["ResultError"],
        "EXECUTION_METADATA"
    );
    assert_py_err!(
        decode_native_rows(
            &output,
            "mysql_rows",
            Some(&metadata),
            &[vec![int(1), text(&"v".repeat(1025))]],
        ),
        ["ResultError"],
        "VALUE_DOMAIN"
    );
}
