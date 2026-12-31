//! `tests/test_execution_recovery.py` (base `c32efdd`): public recovery checks its acceptance
//! bounds before the workspace opens.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use pietto_exec::_project::project_execution::{Verify, verify_mode};
use pietto_exec::_project::project_execution_template::{ExecutionBinding, ExecutionTemplate};
use pietto_exec::_project::project_public_r2_proposal::{
    LiveR2Preparation, R2SourceInput, prepare_live_refinement,
};
use pietto_execution::execution::_access::{
    ExecutionLimits, MySQLAccess, MySQLDeploymentPremise, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_query::{CompiledQuery, Template, export_bundle, load_bundle};
use pietto_execution::execution::_r2::{recover, save_recoverable};
use pietto_execution::execution::_saved::save;
use pietto_execution::py::{Instance, Value};
use pietto_jobs::_project::project_job_capture::CaptureOwner;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use super::{
    access, example, example_with, int, limits, not_opened, op, premise, premise_of,
    reaches_workspace, refusal, s, supported,
};

/// tests/test_execution_recovery.py::test_public_recovery_rejects_invalid_bounds_before_workspace
///
/// Python also asserts no `__cause__`/`__context__`: Rust errors carry no exception chain.
#[test]
fn test_public_recovery_rejects_invalid_bounds_before_workspace() {
    let call = |purpose: &Value, seconds: &Value| {
        recover(
            &not_opened('0'),
            &s(&format!("job-{}", "1".repeat(32))),
            &s(&format!("gen-{}", "2".repeat(32))),
            &Value::None,
            &Value::None,
            &Value::Tuple(vec![]),
            &s(&format!("op-{}", "3".repeat(32))),
            &s("postgres_rows"),
            &Value::None,
            &Value::None,
            &Value::None,
            &s(&"0".repeat(64)),
            &s(&"0".repeat(64)),
            &s(&"0".repeat(64)),
            purpose,
            seconds,
            &s("stable"),
            &Value::None,
            &Value::None,
            supported(),
        )
    };
    // Ruling Q2 (a): valid bounds go on past these checks.
    assert!(
        !refusal(call(&s("recovery"), &int(60)))
            .1
            .starts_with("ACCEPTANCE_")
    );
    for (purpose, seconds, detail) in [
        (s(""), int(60), "purpose_not_admitted"),
        (s("unprintable\n"), int(60), "purpose_not_admitted"),
        (s(&"x".repeat(257)), int(60), "purpose_not_admitted"),
        (s("recovery"), int(0), "seconds_out_of_range"),
        (s("recovery"), Value::Bool(true), "seconds_out_of_range"),
        (s("recovery"), int(86401), "seconds_out_of_range"),
    ] {
        assert_eq!(
            refusal(call(&purpose, &seconds)),
            ("PIE-R1002".to_owned(), detail.to_owned()),
            "{purpose:?} {seconds:?}"
        );
    }
}

/// `SINCE`: a query whose R2 restatement names `low` and `note`.
const SINCE: &str = "\nquery since(low: Int, note: Text | None):\n    from items\n    where id > low and (note is None or label != note)\n    select:\n        id\n        next = low + 1\n";

/// `GROUPED`: an R2 shape that is refused (D70.05): it groups by a key its let computes.
const GROUPED: &str = "\nquery grouped(low: Int):\n    from items\n    let big = id > 5\n    group by:\n        big\n    select:\n        flag = big\n        total = count()\n";

/// An R2 shape that is refused: an aggregate over a window.
const RUNNING: &str = "\nquery running(low: Int):\n    from items\n    where id > low\n    select:\n        id\n        total = count() window(order by id)\n";

/// `CAPTURING`: refused R2 shapes whose lets with capture lines read the header.
const CAPTURING: &str = "
source tags: Item = postgres.table(\"fixture.tags\")

query exists_since(low: Int, note: Text | None):
    let same:
        capture items
        from tags
        where tags.label == items.label and tags.id > low
        select:
            id
    from items
    where exists same and (note is None or label != note)
    select:
        id

query lateral_since(low: Int, note: Text | None):
    let later:
        capture items
        from tags
        where tags.id > items.id and tags.id > low
        select:
            tag_id = id
    from items
    let t = later
    cross join t
    where note is None or items.label != note
    select:
        id = items.id
        tag_id = t.tag_id
";

/// `_capturing(directory)`: `name` of the example project with `CAPTURING` and a `tags`
/// source (a copy of the contract's first source, renamed).
fn capturing(name: &str) -> Value {
    example_with("query", name, CAPTURING, |contract| {
        let start = contract.find("\"sources\": [").expect("sources") + "\"sources\": [".len();
        let end = contract.find("],\n  \"environment\"").expect("sources end");
        let items = &contract[start..end];
        let tags = items.replace("\"items\"", "\"tags\"");
        format!("{}{items},{tags}{}", &contract[..start], &contract[end..])
    })
}

/// `R2SourceInput(namespace, name, "provider", "v1", "r1", namespace, "registry", "SELECT 1",
/// ("id",), "pietto_query", "retained")`.
fn r2_input(namespace: &str, name: &str) -> Value {
    Value::Object(Instance::R2SourceInput(Arc::new(R2SourceInput {
        namespace: namespace.to_owned(),
        name: name.to_owned(),
        provider: "provider".to_owned(),
        version: "v1".to_owned(),
        revision: "r1".to_owned(),
        registry_namespace: namespace.to_owned(),
        registry_name: "registry".to_owned(),
        definition: "SELECT 1".to_owned(),
        token_columns: vec!["id".to_owned()],
        role: "pietto_query".to_owned(),
        provider_guarantee: "retained".to_owned(),
    })))
}

/// A live query's own R2 declarations, one per source in order (None for a bundle query).
pub(super) fn declarations(query: &Value) -> Option<Value> {
    let Value::Object(Instance::CompiledQuery(compiled)) = query else {
        panic!("a compiled query")
    };
    let Template::Live(template) = &compiled._template else {
        return None;
    };
    Some(Value::Tuple(
        (template.artifact.fields().sources().iter())
            .map(|source| r2_input(&source.namespace, &source.name))
            .collect(),
    ))
}

/// One refused case: the query, its overrides and the expected (code, detail).
type Case<'a> = (&'a Value, Vec<(&'a str, Value)>, (&'a str, &'a str));

/// tests/test_execution_recovery.py::test_recover_refuses_its_other_inputs_first_whatever_the_restatement
///
/// Python forbids `open_workspace`; by ruling Q2 (a) the request names `/not-opened` and the
/// valid one (each restatement) does reach the workspace. The trust records are each query's
/// own bundle's (`loaded`'s are `since`'s); every refusal here precedes them.
#[test]
fn test_recover_refuses_its_other_inputs_first_whatever_the_restatement() {
    let queries = SINCE.to_owned() + GROUPED;
    let since = example("query", "since", &queries);
    let grouped = example("query", "grouped", &queries);
    let running = example("query", "running", RUNNING);
    let (exists, lateral) = (capturing("exists_since"), capturing("lateral_since"));
    let bundle = export_bundle(&since).expect("export_bundle");
    let loaded = Value::Object(Instance::CompiledQuery(
        load_bundle(
            &Value::Bytes(bundle.payload.clone()),
            &s(&bundle.pin),
            &s(&bundle.producer),
            &s(&bundle.compatibility),
            supported(),
        )
        .expect("load_bundle"),
    ));
    let declared = Value::Tuple(vec![r2_input("fixture", "other")]);
    let host = "db.example.test";
    let pg = |host: &str, port: i64, sslmode: &str| {
        Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
            host: s(host),
            port: int(port),
            database: s("db"),
            user: s("u"),
            password: s("pw"),
            sslmode: s(sslmode),
            ca_file: Value::None,
        })))
    };
    let call = |query: &Value, overrides: &[(&str, Value)], parameters: &Value| {
        let trust = export_bundle(query).unwrap_or_else(|_| Arc::clone(&bundle));
        let given = |name: &str, default: Value| {
            (overrides.iter())
                .find(|(k, _)| *k == name)
                .map_or(default, |(_, v)| v.clone())
        };
        recover(
            &not_opened('3'),
            &s(&format!("job-{}", "0".repeat(32))),
            &s(&format!("gen-{}", "0".repeat(32))),
            &Value::None,
            query,
            &given(
                "source_requirements",
                declarations(query).unwrap_or_else(|| declarations(&since).expect("live")),
            ),
            &op(),
            &s("postgres_rows"),
            &given("access", access(None)),
            &given("premise", premise()),
            &given("limits", limits()),
            &s(&trust.pin),
            &s(&trust.producer),
            &s(&trust.compatibility),
            &s("restatement"),
            &int(60),
            &given("isolation", s("stable")),
            &Value::None,
            parameters,
            supported(),
        )
    };
    let saved = Value::Dict(vec![(s("low"), int(5)), (s("note"), Value::None)]);
    let restatements = [
        saved,
        Value::Dict(vec![(s("low"), int(5))]),
        Value::Dict(vec![(s("low"), int(6))]),
        Value::Dict(vec![(s("low"), Value::Bool(true))]),
        Value::None,
    ];
    for parameters in &restatements {
        reaches_workspace(call(&since, &[], parameters));
    }
    let narrow = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("pg_catalog")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    let wide = Value::Object(Instance::ExecutionLimits(Arc::new(ExecutionLimits {
        batch_rows: int(4097),
        ..ExecutionLimits::default()
    })));
    let cases: Vec<Case> = vec![
        (
            &since,
            vec![("premise", narrow)],
            ("PIE-R1002", "premise_scope_mismatch"),
        ),
        (
            &since,
            vec![("access", pg("127.0.0.1", 0, "require"))],
            ("PIE-R1002", "access_not_admitted"),
        ),
        (
            &since,
            vec![("access", pg(host, 5432, "disable"))],
            ("PIE-R1002", "access_profile_not_admitted"),
        ),
        (
            &since,
            vec![("isolation", s("dirty"))],
            ("PIE-R1002", "isolation_not_admitted"),
        ),
        (
            &since,
            vec![("limits", wide)],
            ("PIE-R1002", "limits_not_admitted"),
        ),
        (
            &loaded,
            vec![],
            ("PIE-R1004", "internal_recovery_live_query"),
        ),
        (
            &since,
            vec![("source_requirements", Value::Tuple(vec![]))],
            ("PIE-R1004", "recovery_source_closure_mismatch"),
        ),
        (
            &since,
            vec![("source_requirements", declared)],
            ("PIE-R1004", "recovery_source_order_mismatch"),
        ),
        (
            &grouped,
            vec![],
            ("PIE-R1004", "recovery_group_key_not_admitted"),
        ),
        (
            &exists,
            vec![],
            ("PIE-R1004", "refinement_relation_read_not_admitted"),
        ),
        (
            &lateral,
            vec![],
            ("PIE-R1004", "refinement_lateral_join_not_admitted"),
        ),
    ];
    for (query, overrides, (code, detail)) in &cases {
        // Equal for one query, different or unbindable for the other.
        for parameters in &restatements {
            assert_eq!(
                refusal(call(query, overrides, parameters)),
                ((*code).to_owned(), (*detail).to_owned()),
                "{overrides:?} {parameters:?}"
            );
        }
    }
    // The refined statement is built only for a restatement that binds.
    assert_eq!(
        refusal(call(&running, &[], &restatements[1])),
        (
            "PIE-R1004".to_owned(),
            "refinement_sql_not_admitted".to_owned()
        )
    );
}

/// tests/test_execution_recovery.py::test_recovery_acceptance_refuses_invalid_caller_declaration_before_source
///
/// Python passes `object()` as the workspace and stubs `_extracting`; here a real v8 workspace.
/// It forbids `stored_binding`; by ruling Q2 (a) the valid declaration does reach the stored
/// binding (an unknown job), and each refused one stops before it.
#[test]
fn test_recovery_acceptance_refuses_invalid_caller_declaration_before_source() {
    use pietto_jobs::_project::project_job_extraction::accept_recovery;
    let Some(stored) = super::unstarted("recovery-acceptance-declaration") else {
        return;
    };
    let call = |purpose: &str, seconds: i64| {
        accept_recovery(
            &stored.workspace,
            &format!("job-{}", "0".repeat(32)),
            &format!("gen-{}", "0".repeat(32)),
            None,
            &pyvalue::PyStr::from(purpose),
            &[],
            &"0".repeat(64),
            &"0".repeat(64),
            &[],
            seconds,
            None,
            None,
            None,
            supported(),
        )
        .map(|_| ())
    };
    let reached = super::forge::category(&call("recovery", 60)).map(str::to_owned);
    assert!(
        reached
            .as_deref()
            .is_some_and(|c| !c.starts_with("ACCEPTANCE_")),
        "{reached:?}"
    );
    for (purpose, seconds, reason) in [
        ("", 60, "ACCEPTANCE_PURPOSE"),
        ("recovery", 0, "ACCEPTANCE_BOUND"),
    ] {
        super::forge::raises_store(call(purpose, seconds), reason);
    }
    stored.workspace.close().expect("close");
}

/// tests/test_execution_recovery.py::test_recover_judges_restated_parameters_by_the_saved_binding
///
/// Python forbids `recover_recoverable` and, for the last call, `open_workspace`; by ruling
/// Q2 (a) every refusal here is the workspace's (PIE-R1009) and no runtime owner is ever
/// recorded, and the last refusal holds over a workspace no call can open (`/not-opened`).
/// Python's `[("low", 5)]` is a `list`, which `Value` carries as another object.
#[test]
fn test_recover_judges_restated_parameters_by_the_saved_binding() {
    use super::jobs::_project::{project_job_store as store, project_job_workspace as w};
    use pietto_exec::_project::project_execution_template::{bind_values, named_values};
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let directory = super::forge::scratch("recover-restated-parameters");
    if !super::forge::qualified(&directory) {
        return;
    }
    let since = example("query", "since", &(SINCE.to_owned() + GROUPED));
    let Value::Object(Instance::CompiledQuery(compiled)) = &since else {
        unreachable!()
    };
    let template = compiled.bundled().expect("a bundle");
    let opened = super::forge::create_workspace(
        &directory.join("workspace"),
        w::DEFAULT_BUDGET,
        w::FORMAT_V8,
    )
    .expect("create_workspace");
    let job = super::forge::text(
        &store::register_job(&opened, template, &super::forge::op()).expect("register_job"),
        "job",
    );
    let publisher =
        store::claim_publisher(&opened, &job, &super::forge::op()).expect("claim_publisher");
    let slots: Vec<_> = (template.slots.iter().cloned())
        .zip(pietto_execution::execution::_saved::_values(
            template,
            &Value::None,
        ))
        .collect();
    let saved: indexmap::IndexMap<String, PyValue> = [
        ("low".to_owned(), PyValue::Int(5.into())),
        ("note".to_owned(), PyValue::None),
    ]
    .into_iter()
    .collect();
    let named = named_values(template, Some(&saved)).expect("named_values");
    let binding = bind_values(template, &slots, Some(&named)).expect("bind_values");
    let record = super::forge::text(
        &store::register_binding(&publisher, &binding, &super::forge::op())
            .expect("register_binding"),
        "binding",
    );
    let generation = super::forge::generation(&publisher, &record, &binding);
    publisher.close().expect("publisher.close");
    let workspace = super::reference(&opened);
    opened.close().expect("close");
    let trust = export_bundle(&since).expect("export_bundle");
    let recover_with = |workspace: &Value, parameters: &Value, generation: &str| {
        refusal(recover(
            workspace,
            &s(&job),
            &s(generation),
            &Value::None,
            &since,
            &declarations(&since).expect("live"),
            &op(),
            &s("postgres_rows"),
            &access(None),
            &premise(),
            &limits(),
            &s(&trust.pin),
            &s(&trust.producer),
            &s(&trust.compatibility),
            &s("restatement"),
            &int(60),
            &s("stable"),
            &Value::None,
            parameters,
            supported(),
        ))
    };
    let dict = |items: &[(&str, Value)]| {
        Value::Dict(items.iter().map(|(k, v)| (s(k), v.clone())).collect())
    };
    let pair = |code: &str, detail: &str| (code.to_owned(), detail.to_owned());
    let low = |value: Value| dict(&[("low", value), ("note", Value::None)]);
    let note = |value: Value| dict(&[("low", int(5)), ("note", value)]);
    for parameters in [
        Value::None,
        dict(&[("low", int(5))]),
        dict(&[("low", int(5)), ("note", Value::None), ("extra", int(1))]),
        low(Value::Bool(true)),
        low(Value::None),
        note(int(5)),
        low(int(i64::MAX)),
        low(int(6)),
        note(s("")),
    ] {
        assert_eq!(
            recover_with(&workspace, &parameters, &generation),
            pair("PIE-R1009", "saved_binding_mismatch"),
            "{parameters:?}"
        );
    }
    // The saved values pass the restatement and meet the next stored fact: no page is saved.
    assert_eq!(
        recover_with(&workspace, &low(int(5)), &generation),
        pair("PIE-R1009", "saved_page_missing")
    );
    // The workspace's own checks come first: no saved binding, no comparison.
    let unknown = format!("gen-{}", "0".repeat(32));
    assert_eq!(
        recover_with(&workspace, &low(Value::Bool(true)), &unknown),
        pair("PIE-R1009", "internal_generation_unknown")
    );
    let reopened = super::forge::open_workspace(&opened.root, &opened.identity).expect("open");
    let owners: i64 = w::read(&reopened, |c| {
        Ok(c.query_row("SELECT count(*) FROM runtime_owner", [], |r| r.get(0))?)
    })
    .expect("runtime_owner");
    reopened.close().expect("close");
    assert_eq!(owners, 0, "a refused restatement reached a source");
    let list = Value::Other {
        type_name: "list".to_owned(),
        repr: "[('low', 5)]".to_owned(),
    };
    assert_eq!(
        recover_with(&not_opened('0'), &list, &generation),
        pair("PIE-R1002", "parameters_type_mismatch")
    );
}

/// `s12.synthetic_frame(rows, contract=bytes.fromhex(contract))`.
fn synthetic_frame(rows: i64, contract: &str) -> Vec<u8> {
    super::forge::synthetic_frame(rows, 64, &super::forge::unhex(contract))
}

/// The saved header values of `extracted`'s binding, as a caller restates them.
fn saved_parameters() -> Value {
    Value::Dict(
        [(s("low"), int(5)), (s("note"), Value::None)]
            .into_iter()
            .collect(),
    )
}

/// `since`'s restated binding (`low=5, note=None`), its R2 declarations and the saved values.
struct Live {
    binding: Arc<ExecutionBinding>,
    inputs: Vec<R2SourceInput>,
    saved: indexmap::IndexMap<String, PyValue>,
}

/// `live(query)`: `bind_values(template, (), named_values(template, saved))` and the query's
/// own declarations (`_inputs`).
fn live(query: &Value) -> Live {
    use pietto_exec::_project::project_execution_template::{bind_values, named_values};
    let (_compiled, template) = live_template(query);
    let saved: indexmap::IndexMap<String, PyValue> = [
        ("low".to_owned(), PyValue::Int(5.into())),
        ("note".to_owned(), PyValue::None),
    ]
    .into_iter()
    .collect();
    let named = named_values(template, Some(&saved)).expect("named_values");
    let binding = bind_values(template, &[], Some(&named)).expect("bind_values");
    let declared = declarations(query).expect("live");
    let inputs = pietto_execution::execution::_r2::_inputs(&declared, &template.artifact);
    Live {
        binding,
        inputs,
        saved,
    }
}

/// The compiled query and its live template.
fn live_template(query: &Value) -> (&CompiledQuery, &Arc<ExecutionTemplate>) {
    let Value::Object(Instance::CompiledQuery(compiled)) = query else {
        panic!("a compiled query")
    };
    (compiled, compiled.bundled().expect("a bundle"))
}

/// `proposal.prepare_live_refinement(query, binding, inputs)`.
fn prepared(
    query: &Value,
    binding: &Arc<ExecutionBinding>,
    inputs: &[R2SourceInput],
) -> Arc<LiveR2Preparation> {
    let (compiled, template) = live_template(query);
    prepare_live_refinement(
        &compiled._origin,
        template,
        compiled._main_emits,
        binding,
        inputs,
    )
    .expect("prepare_live_refinement")
}

/// `runtime._owner(binding, NativeSource("postgres_rows", access, ("fixture", "pg_catalog"),
/// ExecutionLimits(), refinement=prepared.refinement, live_r2=prepared.witness))`: the route's
/// own owner over the live R2 preparation, never connected. With an `authority` the binding is
/// the stored one an acceptance holds, re-anchored as `accept_recovery` itself rebinds it.
fn live_r2_owner(
    query: &Value,
    binding: &Arc<ExecutionBinding>,
    inputs: &[R2SourceInput],
    authority: Option<&Arc<LiveR2Preparation>>,
    isolation: &str,
) -> Rc<RefCell<dyn CaptureOwner>> {
    use super::jobs::_project::project_job_runtime as rt;
    use pietto_exec::_project::project_public_r2_proposal::prepare_refinement_for_binding;
    let prepared = match authority {
        None => prepared(query, binding, inputs),
        Some(authority) => prepare_refinement_for_binding(binding, inputs, Some(authority), true)
            .expect("prepare_refinement_for_binding"),
    };
    let access = pietto_exec::_project::project_execution::PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 9,
        database: "db".to_owned(),
        user: "pietto_query".to_owned(),
        password: "pw".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    };
    let source = rt::NativeSource {
        route: "postgres_rows".to_owned(),
        access: pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(access)),
        verify: pietto_exec::_project::project_execution::Verify::Trust,
        schemas: vec!["fixture".to_owned(), "pg_catalog".to_owned()],
        limits: Default::default(),
        isolation: isolation.to_owned(),
        refinement: Some(Arc::clone(&prepared.refinement)),
        live_r2: None,
        witness: prepared.witness.clone(),
        clock: None,
        supported: supported().to_vec(),
    };
    rt::_owner(binding, &source).expect("_owner").0
}

/// `since`'s job on a v8 workspace with its saved binding (`live`), one generation of the given
/// isolation and the R2 extraction its first attempt began (`probe.synthetic` over
/// `live_r2_owner`); that attempt's process ends before any page. Returns (query, workspace ref,
/// root, identity, job, generation).
fn extracted(tag: &str, isolation: &str) -> Option<(Value, Value, String, String, String, String)> {
    use super::jobs::_project::{
        forge_seam, project_job_extraction as x, project_job_store as store,
        project_job_workspace as w,
    };
    let directory = super::forge::scratch(tag);
    if !super::forge::qualified(&directory) {
        return None;
    }
    let since = example("query", "since", &(SINCE.to_owned() + GROUPED));
    let (_compiled, template) = live_template(&since);
    let opened = super::forge::create_workspace(
        &directory.join("workspace"),
        w::DEFAULT_BUDGET,
        w::FORMAT_V8,
    )
    .expect("create_workspace");
    let job = super::forge::text(
        &store::register_job(&opened, template, &super::forge::op()).expect("register_job"),
        "job",
    );
    let publisher =
        store::claim_publisher(&opened, &job, &super::forge::op()).expect("claim_publisher");
    let live = live(&since);
    let record = super::forge::text(
        &store::register_binding(&publisher, &live.binding, &super::forge::op())
            .expect("register_binding"),
        "binding",
    );
    let generation = store::register_generation(
        &publisher,
        &record,
        &live.binding,
        "postgres_rows",
        isolation,
        &super::forge::op(),
    );
    let generation = super::forge::text(&generation.expect("register_generation"), "generation");
    let owner = live_r2_owner(&since, &live.binding, &live.inputs, None, isolation);
    let attempt = store::open_attempt(&publisher, &generation, &live.binding, &super::forge::op());
    let attempt = Arc::new(attempt.expect("open_attempt"));
    forge_seam::SYNTHETIC.set(Some(synthetic_frame));
    x::begin_extraction(&publisher, &attempt, &owner, &super::forge::op())
        .expect("begin_extraction");
    forge_seam::SYNTHETIC.set(None);
    publisher.close().expect("publisher.close");
    let workspace = super::reference(&opened);
    let (root, identity) = (opened.root.clone(), opened.identity.clone());
    opened.close().expect("close");
    Some((since, workspace, root, identity, job, generation))
}

/// `SELECT count(*) FROM runtime_owner` of a closed workspace.
fn runtime_owners(root: &str, identity: &str) -> i64 {
    let reopened = super::forge::open_workspace(root, identity).expect("open");
    let owners = super::jobs::_project::project_job_workspace::read(&reopened, |c| {
        Ok(c.query_row("SELECT count(*) FROM runtime_owner", [], |r| r.get(0))?)
    })
    .expect("runtime_owner");
    reopened.close().expect("close");
    owners
}

thread_local! {
    /// The calls of `refuse`, Python's `called`.
    static ACCEPTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Python's replacement `accept_recovery`: it records its call and refuses.
fn refuse() -> super::jobs::_project::project_job_workspace::JobResult<()> {
    ACCEPTED.set(ACCEPTED.get() + 1);
    Err(super::jobs::_project::project_job_workspace::JobError::store("JOB_UNKNOWN"))
}

/// tests/test_execution_recovery.py::test_public_recovery_refuses_preflight_before_runtime
///
/// Python stubs every step before `accept_recovery` and fails the test if
/// `recover_recoverable` runs. Here those steps are real (ruling Q2 (a)): `since`'s R2
/// extraction (`extracted`) passes the request checks, the live R2 preparation, the trust
/// records, `continuation_replay_request` and the operation lookup; `accept_recovery` refuses
/// through the `forge-seam` seam `ACCEPT_RECOVERY` (Q2 (b)), which counts its one call. The
/// refusal is PIE-R1009 and no runtime owner was ever recorded. Python also asserts no
/// `__cause__`/`__context__`: Rust errors carry no exception chain.
#[test]
fn test_public_recovery_refuses_preflight_before_runtime() {
    use super::jobs::_project::project_job_extraction as x;
    let Some((since, workspace, root, identity, job, generation)) =
        extracted("recover-preflight", "stable")
    else {
        return;
    };
    let trust = export_bundle(&since).expect("export_bundle");
    x::ACCEPT_RECOVERY.set(Some(refuse));
    let refused = refusal(recover(
        &workspace,
        &s(&job),
        &s(&generation),
        &Value::None,
        &since,
        &declarations(&since).expect("live"),
        &op(),
        &s("postgres_rows"),
        &access(None),
        &premise(),
        &limits(),
        &s(&trust.pin),
        &s(&trust.producer),
        &s(&trust.compatibility),
        &s("recovery"),
        &int(60),
        &s("stable"),
        &Value::None,
        &saved_parameters(),
        supported(),
    ));
    x::ACCEPT_RECOVERY.set(None);
    assert_eq!(
        refused,
        ("PIE-R1009".to_owned(), "internal_job_unknown".to_owned())
    );
    assert_eq!(ACCEPTED.get(), 1);
    assert_eq!(
        runtime_owners(&root, &identity),
        0,
        "the refusal opened a runtime"
    );
}

/// A generation keeps the isolation that it was saved with. `recover` with the other one is refused
/// before a run begins, so no attempt stays open: the right call still runs.
#[test]
fn recover_refuses_another_isolation_and_leaves_the_job_free() {
    use super::jobs::_project::project_job_store as store;
    // The route's pinned drivers are installed.
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    for (own, other) in [("stable", "serializable"), ("serializable", "stable")] {
        let Some((since, workspace, root, identity, job, generation)) =
            extracted(&format!("recover-from-{own}"), own)
        else {
            return;
        };
        let opened = super::forge::open_workspace(&root, &identity).expect("open");
        let publisher =
            store::claim_publisher(&opened, &job, &super::forge::op()).expect("claim_publisher");
        for item in (store::job_record(&opened, &job).expect("job_record")).attempts {
            store::interrupt_attempt(&publisher, &item.identity, &super::forge::op())
                .expect("interrupt_attempt");
        }
        publisher.close().expect("publisher.close");
        opened.close().expect("close");
        let trust = export_bundle(&since).expect("export_bundle");
        let call = |isolation: &str| {
            recover(
                &workspace,
                &s(&job),
                &s(&generation),
                &Value::None,
                &since,
                &declarations(&since).expect("live"),
                &op(),
                &s("postgres_rows"),
                &super::test_execution_api_live_relay::access_to("isolation"),
                &premise(),
                &limits(),
                &s(&trust.pin),
                &s(&trust.producer),
                &s(&trust.compatibility),
                &s("recovery"),
                &int(60),
                &s(isolation),
                &Value::None,
                &saved_parameters(),
                supported(),
            )
        };
        let refused = call(other).expect_err("another isolation").failure;
        assert_eq!(
            (&*refused.code, refused.detail.as_deref()),
            ("PIE-R1009", Some("internal_acceptance_isolation"))
        );
        let text = refused.__str__().expect("text");
        assert!(
            text.contains("pass the isolation of the generation"),
            "{text}"
        );
        assert_eq!(runtime_owners(&root, &identity), 0, "a run began");
        // No server listens at the access's port. Each run of the right call ends there, and
        // records its end: the next one opens an attempt of its own.
        for _ in 0..2 {
            let reply = call(own).expect("a reply");
            let failure = reply.failure.as_ref().expect("a failure");
            assert_eq!(failure.code, "PIE-R2004", "{own}: {failure:?}");
        }
    }
}

/// tests/test_execution_recovery.py::test_saved_output_rebuilds_recorded_r2_shape_over_guarded_output
///
/// Python replaces every collaborator of `capture.verified_stored_output` with sentinels. Here
/// (ruling Q2 (a)) they are real: `since`'s R2 extraction (`extracted`) records its
/// specification beside the generation's isolation, and the binding's own compiled output
/// carries no refinement (a live R2 shape is never part of the bundle). The reader must rebuild
/// the recorded shape from that row with the recorded isolation and hand it to `arrow_output`:
/// the stored output is the one `arrow_output` gives for the recorded refinement, whose
/// coordinate scheme is not the unrefined one.
#[test]
fn test_saved_output_rebuilds_recorded_r2_shape_over_guarded_output() {
    use super::jobs::_project::{project_job_capture as cap, project_job_workspace as w};
    let Some((since, _workspace, root, identity, job, generation)) =
        extracted("saved-output-r2-shape", "stable")
    else {
        return;
    };
    let binding = live(&since).binding;
    let (output, refinement, _program) =
        pietto_exec::_project::project_execution::compiled_output(&binding, supported())
            .expect("compiled_output");
    assert!(
        refinement.is_none(),
        "the binding's own output is unrefined"
    );
    let opened = super::forge::open_workspace(&root, &identity).expect("open");
    let (text, isolation) = w::read(&opened, |c| {
        Ok(c.query_row(
            "SELECT x.specification, g.isolation FROM extraction x \
             JOIN generation g ON g.identity = x.generation",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )?)
    })
    .expect("recorded");
    assert_eq!(isolation, "stable");
    let recorded = cap::_recorded_refinement(&binding, &output, "postgres_rows", &isolation, &text)
        .expect("_recorded_refinement");
    let expected = cap::arrow_output(&job, &generation, &output, Some(&recorded), "postgres_rows")
        .expect("arrow_output");
    let stored = cap::verified_stored_output(
        &opened,
        &job,
        &generation,
        &binding,
        "postgres_rows",
        supported(),
    )
    .expect("verified_stored_output");
    opened.close().expect("close");
    assert_eq!(
        (
            &stored.job,
            &stored.generation,
            &stored.contract,
            &stored.scheme
        ),
        (
            &expected.job,
            &expected.generation,
            &expected.contract,
            &expected.scheme
        )
    );
    assert_ne!(stored.scheme, cap::coordinate_scheme(None).expect("scheme"));
}

/// tests/test_execution_recovery.py::test_public_recovery_replays_before_current_predecessor_acceptance
///
/// Python stubs every check and has `query_operation` return a recorded `begin_continuation`
/// of the same request. Here (ruling Q2 (a)) it is recorded for real: `since`'s extraction
/// (`extracted`) is taken over, accepted and continued in process under `operation`; the public
/// recover of that operation then replays it as REPLY_LOST_OR_PARTIAL with the recorded
/// sequence, before any acceptance: the `ACCEPT_RECOVERY` seam (Q2 (b)) counts no call, and no
/// runtime owner was recorded. The predecessor is the extraction's current one, `None` here
/// (no page was published).
#[test]
fn test_public_recovery_replays_before_current_predecessor_acceptance() {
    use super::jobs::_project::{
        forge_seam, project_job_extraction as x, project_job_store as store,
    };
    use pietto_execution::execution::_r2::_recovery_trust;
    let Some((since, workspace, root, identity, job, generation)) =
        extracted("recover-replay", "stable")
    else {
        return;
    };
    let Value::Object(Instance::CompiledQuery(compiled)) = &since else {
        unreachable!()
    };
    let trust = export_bundle(&since).expect("export_bundle");
    let bound = _recovery_trust(
        compiled.bundled().expect("a bundle"),
        &s(&trust.pin),
        &s(&trust.producer),
        &s(&trust.compatibility),
        supported(),
    )
    .expect("_recovery_trust");
    let operation = super::forge::op();
    let opened = super::forge::open_workspace(&root, &identity).expect("open");
    let publisher =
        store::claim_publisher(&opened, &job, &super::forge::op()).expect("claim_publisher");
    for item in store::job_record(&opened, &job)
        .expect("job_record")
        .attempts
    {
        if item.terminal.is_none() {
            store::interrupt_attempt(&publisher, &item.identity, &super::forge::op())
                .expect("interrupt_attempt");
        }
    }
    let live = live(&since);
    let prepared = prepared(&since, &live.binding, &live.inputs);
    let acceptance = x::accept_recovery(
        &opened,
        &job,
        &generation,
        None,
        &pyvalue::PyStr::from("recovery"),
        &[],
        &bound.pin,
        &bound.producer,
        &bound.compatibility,
        60,
        Some(&live.inputs),
        Some(Arc::clone(&prepared)),
        Some(&live.saved),
        supported(),
    )
    .expect("accept_recovery");
    let attempt = store::open_attempt(
        &publisher,
        &generation,
        &acceptance.binding,
        &super::forge::op(),
    );
    let attempt = Arc::new(attempt.expect("open_attempt"));
    let fresh = live_r2_owner(
        &since,
        &acceptance.binding,
        &live.inputs,
        Some(&prepared),
        "stable",
    );
    forge_seam::SYNTHETIC.set(Some(synthetic_frame));
    let session =
        x::begin_continuation(&publisher, &acceptance, &attempt, &fresh, Some(&operation))
            .expect("begin_continuation");
    forge_seam::SYNTHETIC.set(None);
    drop(session);
    let recorded = store::query_operation(&opened, &operation, None, None)
        .expect("query_operation")
        .expect("recorded");
    assert_eq!(recorded.kind, "begin_continuation");
    publisher.close().expect("publisher.close");
    opened.close().expect("close");
    x::ACCEPT_RECOVERY.set(Some(refuse));
    let reply = recover(
        &workspace,
        &s(&job),
        &s(&generation),
        &Value::None,
        &since,
        &declarations(&since).expect("live"),
        &s(&operation),
        &s("postgres_rows"),
        &access(None),
        &premise(),
        &limits(),
        &s(&trust.pin),
        &s(&trust.producer),
        &s(&trust.compatibility),
        &s("recovery"),
        &int(60),
        &s("stable"),
        &Value::None,
        &saved_parameters(),
        supported(),
    );
    x::ACCEPT_RECOVERY.set(None);
    let reply = reply.expect("a replayed reply");
    assert_eq!(reply.terminal, "REPLY_LOST_OR_PARTIAL");
    let replayed = reply.operation.as_ref().expect("the recorded operation");
    assert_eq!(
        (replayed.kind.as_str(), replayed.sequence),
        ("begin_continuation", recorded.sequence)
    );
    assert_eq!(ACCEPTED.get(), 0, "replay accepted a current predecessor");
    assert_eq!(
        runtime_owners(&root, &identity),
        0,
        "replay opened a recovery runtime"
    );
}

/// The recover access's database in `test_public_recover_binds_the_recorded_statement_time`, and
/// that of `test_the_saved_and_relay_calls_hand_the_premise_s_verify_to_their_attempts`: the
/// owners `stopped` records and stops.
const NOW_DATABASE: &str = "now-recovery";
const VERIFY_DATABASE: &str = "verify-premise";

/// What `stopped` saw: the access's database, Python's `seen` (`(source.clock,
/// result.refined_request.clock)`), the owner's route and its premise's `verify`.
type Seen = (String, [Option<String>; 2], &'static str, Verify);

/// Each owner `_owner` built for the two databases.
static SEEN: std::sync::Mutex<Vec<Seen>> = std::sync::Mutex::new(Vec::new());

/// The owners seen for `database`.
fn seen(database: &str) -> Vec<Seen> {
    let mut seen = SEEN.lock().expect("seen").clone();
    seen.retain(|(of, ..)| of == database);
    seen
}

/// Python's `stopped` (through the `forge-seam` seam `BUILT_OWNER`, Q2 (b)): an owner built for
/// one of the two databases is recorded and raises `Stopped`; every other owner passes.
fn stopped(
    source: &super::jobs::_project::project_job_runtime::NativeSource,
    owner: &dyn CaptureOwner,
) -> super::jobs::_project::project_job_workspace::JobResult<()> {
    use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
    let database = match &source.access {
        Access::PostgresAccess(a) => &a.database,
        Access::MySQLAccess(a) => &a.database,
    };
    if ![NOW_DATABASE, VERIFY_DATABASE].contains(&database.as_str()) {
        return Ok(());
    }
    let refined = owner.refined_request().and_then(|r| r.clock.clone());
    (SEEN.lock().expect("seen")).push((
        database.clone(),
        [source.clock.clone(), refined],
        owner.owner_route(),
        verify_mode(&owner.request()),
    ));
    Err(super::jobs::_project::project_job_workspace::JobError::Py(
        pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: "Stopped".to_owned(),
        },
    ))
}

/// The attempts of `save`, `save_recoverable` and `relay_live` verify as the premise says, on each
/// route and with either mode that these calls take; `recover`'s are in
/// `test_public_recover_binds_the_recorded_statement_time`.
#[test]
fn test_the_saved_and_relay_calls_hand_the_premise_s_verify_to_their_attempts() {
    use super::jobs::_project::project_job_runtime as rt;
    let Some((workspace, sink)) =
        super::test_execution_api_live_relay::workspace_and_sink("verify-premise")
    else {
        return;
    };
    let _ = rt::BUILT_OWNER.set(stopped);
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let _ =
        pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY.set(|| {
            Ok(std::path::PathBuf::from(
                "/not-loaded/libadbc_driver_postgresql.so",
            ))
        });
    let postgres = example("table", "active_items", "");
    let mysql = super::test_execution_api_save::mysql_values_join();
    let declared = declarations(&postgres).expect("a live query");
    let sink = super::test_execution_api_live_relay::sink_arguments(&sink);
    let to_postgres = super::test_execution_api_live_relay::access_to(VERIFY_DATABASE);
    let to_mysql = Value::Object(Instance::MySQLAccess(Arc::new(MySQLAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s(VERIFY_DATABASE),
        user: s("pietto_query"),
        password: s("pw"),
        ca_file: s("/dev/null"),
        account: s("pietto_query@%"),
        roles: s("NONE"),
    })));
    for (word, verify) in [("catalog", Verify::Catalog), ("trust", Verify::Trust)] {
        let before = seen(VERIFY_DATABASE).len();
        let mysql_premise = Value::Object(Instance::MySQLDeploymentPremise(Arc::new(
            MySQLDeploymentPremise {
                schemas: Value::Tuple(vec![s("phase66")]),
                verify: s(word),
            },
        )));
        for (query, route, access, premise) in [
            (&postgres, "postgres_rows", &to_postgres, premise_of(word)),
            (&postgres, "postgres_adbc", &to_postgres, premise_of(word)),
            (&mysql, "mysql_rows", &to_mysql, mysql_premise),
        ] {
            let reply = save(
                &workspace,
                query,
                &op(),
                &s(route),
                access,
                &premise,
                &limits(),
                &s("stable"),
                &Value::None,
                &Value::None,
                &Value::None,
                supported(),
            );
            assert_eq!(reply.expect("a reply").terminal, "FAILED", "{word} {route}");
        }
        let reply = save_recoverable(
            &workspace,
            &postgres,
            &declared,
            &op(),
            &s("postgres_rows"),
            &to_postgres,
            &premise_of(word),
            &limits(),
            &s("stable"),
            &Value::None,
            &Value::None,
            &Value::None,
            supported(),
        );
        assert_eq!(reply.expect("a reply").terminal, "FAILED", "{word}");
        super::test_execution_api_live_relay::relay(
            &workspace,
            &postgres,
            "postgres_rows",
            &to_postgres,
            &premise_of(word),
            sink.each_ref(),
            &limits(),
        )
        .expect("a reply");
        let routes = [
            "postgres_rows",
            "postgres_adbc",
            "mysql_rows",
            "postgres_rows",
            "postgres_rows",
        ];
        let expected = routes.map(|route| (route, verify));
        let attempts: Vec<_> = (seen(VERIFY_DATABASE)[before..].iter())
            .map(|(_, _, route, verify)| (*route, *verify))
            .collect();
        assert_eq!(attempts, expected);
    }
}

/// tests/test_execution_recovery.py::test_public_recover_binds_the_recorded_statement_time
///
/// The `now()` table's extraction begins as Python's does: the route's own owner over the live
/// R2 preparation (`live_r2_owner`, never connected) under the probe's synthetic steps, whose
/// `_fresh` gives `CLOCK` (`probe.CLOCKS[owner] = CLOCK`: the `forge-seam` seam
/// `SYNTHETIC_CLOCK`); a new publisher then interrupts the attempt (`probe.takeover`). The
/// public recover hands the recorded time to its new owner's source and refined request, and
/// the stopped owner fails the attempt. Python's replaced `_recovery_metadata` drops the time
/// from the text it returns; here the stored specification itself loses it (an edit of the
/// extraction row, as l5fp-jobs1's `test_every_recovery_reader_refuses_a_changed_statement_time`).
#[test]
fn test_public_recover_binds_the_recorded_statement_time() {
    use super::jobs::_project::{
        forge_seam, project_job_extraction as x, project_job_runtime as rt,
        project_job_store as store,
    };
    use pietto_exec::_project::project_execution_template::bind_values;
    use pyvalue::json::{Key, Value as Json};
    const CLOCK: &str = "2026-11-13 10:00:00.123456";
    let directory = super::forge::scratch("recover-now");
    if !super::forge::qualified(&directory) {
        return;
    }
    let query = super::test_execution_api_live_relay::temporal_example(
        "table",
        "snap",
        "table snap:\n    from items\n    select:\n        id\n        seen = now()\n",
    );
    let (_compiled, template) = live_template(&query);
    let declared = declarations(&query).expect("live");
    let inputs = pietto_execution::execution::_r2::_inputs(&declared, &template.artifact);
    let opened = super::forge::create_workspace(
        &directory.join("workspace"),
        super::jobs::_project::project_job_workspace::DEFAULT_BUDGET,
        super::jobs::_project::project_job_workspace::FORMAT_V8,
    )
    .expect("create_workspace");
    let job = super::forge::text(
        &store::register_job(&opened, template, &super::forge::op()).expect("register_job"),
        "job",
    );
    let publisher =
        store::claim_publisher(&opened, &job, &super::forge::op()).expect("claim_publisher");
    let binding = bind_values(template, &[], None).expect("bind_values");
    let record = super::forge::text(
        &store::register_binding(&publisher, &binding, &super::forge::op())
            .expect("register_binding"),
        "binding",
    );
    let generation = super::forge::generation(&publisher, &record, &binding);
    let owner = live_r2_owner(&query, &binding, &inputs, None, "stable");
    let attempt = store::open_attempt(&publisher, &generation, &binding, &super::forge::op());
    let attempt = Arc::new(attempt.expect("open_attempt"));
    forge_seam::SYNTHETIC.set(Some(synthetic_frame));
    x::SYNTHETIC_CLOCK.set(Some(CLOCK));
    let begun = x::begin_extraction(&publisher, &attempt, &owner, &super::forge::op());
    x::SYNTHETIC_CLOCK.set(None);
    forge_seam::SYNTHETIC.set(None);
    drop(begun.expect("begin_extraction"));
    // The first attempt's process ends here, before any page (`probe.takeover(...).close()`).
    publisher.close().expect("publisher.close");
    let publisher =
        store::claim_publisher(&opened, &job, &super::forge::op()).expect("claim_publisher");
    for item in store::job_record(&opened, &job)
        .expect("job_record")
        .attempts
    {
        if item.terminal.is_none() {
            store::interrupt_attempt(&publisher, &item.identity, &super::forge::op())
                .expect("interrupt_attempt");
        }
    }
    publisher.close().expect("publisher.close");
    let workspace = super::reference(&opened);
    let root = opened.root.clone();
    opened.close().expect("close");
    let _ = rt::BUILT_OWNER.set(stopped);
    // The route's pinned drivers are installed (Python runs with them).
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let trust = export_bundle(&query).expect("export_bundle");
    // `execution.PostgresAccess("127.0.0.1", 9, NOW_DATABASE, "pietto_query", "pw")`.
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s(NOW_DATABASE),
        user: s("pietto_query"),
        password: s("pw"),
        sslmode: s("require"),
        ca_file: Value::None,
    })));
    let recover_now = |verify: &str| {
        recover(
            &workspace,
            &s(&job),
            &s(&generation),
            &Value::None,
            &query,
            &declared,
            &op(),
            &s("postgres_rows"),
            &access,
            &premise_of(verify),
            &limits(),
            &s(&trust.pin),
            &s(&trust.producer),
            &s(&trust.compatibility),
            &s("now-recovery"),
            &int(60),
            &s("stable"),
            &Value::None,
            &Value::None,
            supported(),
        )
    };
    // The runtime records each stopped attempt as failed.
    for verify in ["catalog", "trust"] {
        let reply = recover_now(verify).expect("a reply");
        assert_eq!(reply.terminal, "FAILED");
    }
    let clocks = [Some(CLOCK.to_owned()), Some(CLOCK.to_owned())];
    let attempt = |verify| {
        (
            NOW_DATABASE.to_owned(),
            clocks.clone(),
            "postgres_rows",
            verify,
        )
    };
    assert_eq!(
        seen(NOW_DATABASE),
        [attempt(Verify::Catalog), attempt(Verify::Trust)]
    );
    let store_path = std::path::Path::new(&root).join("store.sqlite");
    let connection = rusqlite::Connection::open(&store_path).expect("connect");
    let text: String = connection
        .query_row("SELECT specification FROM extraction", [], |r| r.get(0))
        .expect("specification");
    let Json::Object(mut items) =
        pyvalue::json_read::loads(&text.as_str().into(), &mut Default::default()).expect("JSON")
    else {
        panic!("an object")
    };
    let timed =
        |(k, _): &(Key, Json)| matches!(k, Key::Str(k) if k.as_str() == Some("statement_time"));
    assert_eq!(items.iter().filter(|item| timed(item)).count(), 1);
    items.retain(|item| !timed(item));
    let without = store::_json(&Json::Object(items)).expect("_json");
    connection
        .execute(
            "UPDATE extraction SET specification = ?",
            [without.as_str().expect("UTF-8")],
        )
        .expect("edit");
    drop(connection);
    assert_eq!(
        refusal(recover_now("trust")),
        (
            "PIE-R1009".to_owned(),
            "internal_extraction_specification".to_owned()
        )
    );
}
