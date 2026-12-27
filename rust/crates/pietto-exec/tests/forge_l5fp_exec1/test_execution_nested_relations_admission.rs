//! `tests/test_execution_nested_relations_admission.py` (base `c32efdd`): which requests
//! hold a collection, over real VERIFIED PostgreSQL programs the test's helpers build
//! (recorded as project files in `fixtures/forge_l5fp_exec1_nested.json` by
//! `stage2/prep/l5fp-exec1/dump_nested.py`). The request is the test's own
//! `SimpleNamespace(artifact, output, limits)`: the other fields are never read.

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{ExecutionLimits, ExecutionRequest};
use pietto_exec::_project::project_execution_nested::{
    admit_nested_shape, reads_collection, request_collection_operations, returns_collection,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_results::_project::project_result_binding::CHILD_KINDS;
use pietto_results::_project::project_result_contract::{
    NestedShape, PiettoResultContract, ResultField, ResultShape, ScalarShape, Shape,
};
use pietto_results::_project::project_result_output::{GeneralOutput, prepare_output};
use pyvalue::PyStr;

use crate::forge::{pg_access, project, supported};

/// The recorded project files of `key`.
fn files(key: &str) -> Vec<(String, String)> {
    use pyvalue::json::{Key, Value as J};
    static ALL: std::sync::OnceLock<J> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        let text = include_str!("../fixtures/forge_l5fp_exec1_nested.json");
        pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON")
    });
    let get = |value: &J, name: &str| -> J {
        let J::Object(pairs) = value else {
            panic!("not an object")
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .clone()
    };
    let J::Object(files) = get(&get(all, key), "files") else {
        panic!("files")
    };
    (files.into_iter())
        .map(|(k, v)| {
            let (Key::Str(k), J::Str(v)) = (k, v) else {
                panic!("a file")
            };
            (
                k.as_str().expect("UTF-8").to_owned(),
                v.as_str().expect("UTF-8").to_owned(),
            )
        })
        .collect()
}

/// The VERIFIED PostgreSQL emission of the recorded program's owner `result`.
fn built(key: &str) -> Arc<EmissionOutcome> {
    built_of(key, &files(key))
}

fn built_of(key: &str, files: &[(String, String)]) -> Arc<EmissionOutcome> {
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let root = project(&files);
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("{key}: no emission context")
    };
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    assert_eq!(owners.len(), 1, "{key}: one result owner");
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        owners[0],
        "postgres",
        ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    ) else {
        panic!("{key}: not an emission outcome")
    };
    assert_eq!(
        outcome.status, "VERIFIED",
        "{key}: {:?}",
        outcome.diagnostics
    );
    outcome
}

fn live(key: &str) -> Artifact {
    Artifact::EmissionArtifact(built(key).artifact.clone().expect("an artifact"))
}

/// `emit_compiled(build_compiled(artifact), ())`.
fn compiled(artifact: &Artifact) -> Artifact {
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    let loaded = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|e| panic!("build_compiled: {e:?}"));
    let (emitted, _) = emit_compiled(&loaded, &[], None, &ExecArtifactPortImpl)
        .unwrap_or_else(|e| panic!("emit_compiled: {e:?}"));
    Artifact::CompiledEmissionArtifact(emitted)
}

fn output_of(artifact: &Artifact) -> Arc<GeneralOutput> {
    prepare_output(&artifact.held(), None).unwrap_or_else(|_| panic!("prepare_output"))
}

/// `SimpleNamespace(artifact=output.artifact, output=output, limits=ExecutionLimits())`.
fn request_of(artifact: &Artifact, output: Arc<GeneralOutput>) -> Arc<ExecutionRequest> {
    Arc::new(ExecutionRequest {
        artifact: artifact.clone(),
        contract: Some(output.contract.clone()),
        access: pg_access(),
        limits: Arc::new(ExecutionLimits::default()),
        isolation: "stable".to_owned(),
        source_requirement: None,
        binding: None,
        projection: None,
        output: Some(output),
        mysql_deployment: None,
        route: "postgres_rows".to_owned(),
        postgres_adbc_deployment: None,
        postgres_deployment: None,
        proven: Default::default(),
    })
}

/// A statement makes a list where its result, or an expansion, reads one. One that nothing reads is
/// not in it, and then nothing of the attempt is a collection's.
#[test]
fn a_statement_that_reads_no_list_has_no_collection() {
    let mut unread = files("retained_outer");
    let main = (unread.iter_mut())
        .find(|(name, _)| name == "main.pietto")
        .expect("main.pietto");
    main.1 = main.1.replace("retained = p.sibling", "parent_id = p.id");
    let mut expanded = files("retained_unnest");
    let main = (expanded.iter_mut())
        .find(|(name, _)| name == "main.pietto")
        .expect("main.pietto");
    let nested: Vec<&str> = main.1.lines().filter(|l| l.contains("retained")).collect();
    assert!(!nested.is_empty(), "{}", main.1);
    for (name, files, reads, returns) in [
        ("collected", files("collected"), true, true),
        ("retained_unnest", expanded, true, true),
        ("no list", unread, false, false),
    ] {
        let built = built_of(name, &files);
        let live = Artifact::EmissionArtifact(built.artifact.clone().expect("an artifact"));
        for artifact in [live.clone(), compiled(&live)] {
            let request = request_of(&artifact, output_of(&artifact));
            assert!(
                !request_collection_operations(&request).is_empty(),
                "{name}"
            );
            assert_eq!(
                (reads_collection(&request), returns_collection(&request)),
                (reads, returns),
                "{name}"
            );
        }
    }
}

/// A copy of `field` whose shape is `shape`.
fn with_shape(field: &ResultField, shape: Shape) -> Arc<ResultField> {
    Arc::new(ResultField {
        ordinal: field.ordinal,
        label: field.label.clone(),
        port: field.port.clone(),
        shape,
        nullability: field.nullability,
        provenance: field.provenance.clone(),
        meaning: field.meaning.clone(),
    })
}

fn with_fields(
    contract: &PiettoResultContract,
    fields: Vec<Arc<ResultField>>,
) -> PiettoResultContract {
    PiettoResultContract {
        authority: contract.authority.clone(),
        roots: contract.roots.clone(),
        shape: Arc::new(ResultShape { fields }),
        scalar_meaning: contract.scalar_meaning.clone(),
    }
}

/// tests/test_execution_nested_relations_admission.py::test_all_supported_child_leaves_are_admitted_before_connection
///
/// `leaves["parent"][0]` is the flat parent-only contract and `nested(leaves, IBT).contract` the
/// `i: Int8, b: Bool | None, t: Text | None` collection: here the same two contracts of the real
/// IBT program (`_pietto_results_nested.collected`), the parent one without its collected field.
#[test]
fn test_all_supported_child_leaves_are_admitted_before_connection() {
    let ibt = output_of(&live("collected")).contract.clone();
    let [parent, collection] = &ibt.shape.fields[..] else {
        panic!("a parent and a collection field")
    };
    let flat = with_fields(&ibt, vec![parent.clone()]);
    admit_nested_shape(&flat).expect("ACCEPTED");
    admit_nested_shape(&ibt).expect("ACCEPTED");
    let Shape::Nested(nested) = &collection.shape else {
        panic!("a NestedShape")
    };
    let (child, remaining) = nested.fields.split_first().expect("a child");
    let Shape::Scalar(scalar) = &child.shape else {
        panic!("a ScalarShape")
    };
    for kind in ["Float", "Decimal", "Date", "Timestamp", "UUID"] {
        let mut canonical = (*scalar.canonical).clone();
        canonical.name = kind.to_owned();
        let changed = with_shape(
            child,
            Shape::Scalar(Arc::new(ScalarShape {
                declared: scalar.declared,
                canonical: Arc::new(canonical),
            })),
        );
        let collection = with_shape(
            collection,
            Shape::Nested(Arc::new(NestedShape {
                collect: nested.collect.clone(),
                roots: nested.roots.clone(),
                fields: std::iter::once(changed)
                    .chain(remaining.iter().cloned())
                    .collect(),
            })),
        );
        let shape = with_fields(&ibt, vec![parent.clone(), collection]);
        admit_nested_shape(&shape).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
    }
    let mut kinds: Vec<&str> = CHILD_KINDS.to_vec();
    kinds.sort_unstable();
    assert_eq!(
        kinds,
        [
            "Bool",
            "Date",
            "Decimal",
            "Float",
            "Int",
            "Text",
            "Timestamp",
            "UUID"
        ]
    );
}

/// The compiled records' collection operations of a template (`_records(value)`).
fn template_operations(
    template: &pietto_exec::_project::project_execution_template::ExecutionTemplate,
) -> std::collections::BTreeSet<String> {
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        panic!("a compiled template")
    };
    let records = &artifact.request.verification.completed.root.records;
    pietto_exec::_project::project_execution_nested::collection_operations(records)
}

/// The manifest's `bag_one` guarded preparation as a compiled template
/// (`prepare_compiled_template(build_compiled(artifact, guarded=guarded))`).
fn guarded_template() -> Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate> {
    let prepared = crate::forge_l5fp_exec1::forge_l5fp_exec1::common::try_record(0)
        .unwrap_or_else(|e| panic!("bag_one: {:?}", e.category));
    let ArtifactFields::Project(base) = prepared.artifact.fields() else {
        panic!("a live artifact")
    };
    let built = build_compiled(
        &base.arena,
        base,
        Some(&prepared),
        None,
        &ExecArtifactPortImpl,
        supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|e| panic!("build_compiled: {e:?}"));
    pietto_exec::_project::project_execution_template::prepare_compiled_template(
        &built,
        &supported(),
    )
    .unwrap_or_else(|e| panic!("prepare_compiled_template: {e:?}"))
}

/// The real Collect program's compiled template.
fn collected_template() -> Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate>
{
    let live =
        pietto_exec::_project::project_execution_template::prepare_template(&live("collected"))
            .unwrap_or_else(|e| panic!("prepare_template: {e:?}"));
    crate::forge::loaded_template(&live)
}

/// tests/test_execution_nested_relations_admission.py::test_flat_compiled_roots_have_no_collection_operation
///
/// The private templates (plain on both targets, guarded); the public `query` and `series` are
/// pietto-execution's test of the same name. The refined template (`recovery.refined_template`)
/// has no builder in this kit: a refinement adds no operation record (its policy names it).
#[test]
fn test_flat_compiled_roots_have_no_collection_operation() {
    use crate::forge::{loaded_template, template, template_with};
    for value in [
        loaded_template(&template()),
        loaded_template(&template_with(None, "mysql", None, None)),
        guarded_template(),
    ] {
        assert_eq!(template_operations(&value), Default::default());
    }
    // The control: the real Collect program's root has one.
    assert_eq!(
        template_operations(&collected_template()),
        ["collect".to_owned()].into()
    );
}

/// tests/test_execution_nested_relations_admission.py::test_private_routes_refuse_a_collection_before_their_premise
///
/// No deployment premise is given. The flat controls report each route's own premise; the
/// Python stub (`collection_operations` answering `{"collect"}`, INDEX §4 inject stub) is the
/// real Collect program's compiled template here: only postgres_rows gets as far as its premise.
/// A Collect program is PostgreSQL only and never guarded or refined, so the stub's MySQL,
/// guarded and refined rows have no real input; `admit_collection_route` refuses a route other
/// than postgres_rows and a guarded or refined policy (its text, asserted below).
#[test]
fn test_private_routes_refuse_a_collection_before_their_premise() {
    use crate::forge::{bind, loaded_template, mysql_access, template, template_with};
    use pietto_exec::_project::project_execution::{
        prepare_compiled_execution, verify_unbound_request,
    };
    use pietto_exec::_project::project_execution_template::ExecutionTemplate;
    let word = |result: Result<(), Raised>| match result {
        Ok(()) => "ACCEPTED".to_owned(),
        Err(raised) => format!("{}:{}", raised.class, raised.message),
    };
    let prepared = |template: &Arc<ExecutionTemplate>, values: &[i64], access, route: &str| {
        word(
            prepare_compiled_execution(
                &bind(template, values),
                access,
                route,
                Arc::new(ExecutionLimits::default()),
                "stable",
                None,
                None,
                None,
                false,
                &supported(),
            )
            .map(|_| ()),
        )
    };
    let unbound = |template: &Arc<ExecutionTemplate>| {
        word(verify_unbound_request(
            template,
            pg_access(),
            "postgres_rows",
            Arc::new(ExecutionLimits::default()),
            "stable",
            None,
            None,
            None,
        ))
    };
    let postgres = loaded_template(&template());
    let mysql = loaded_template(&template_with(None, "mysql", None, None));
    let guarded = guarded_template();
    let premise = "ExecutionError:POSTGRES_DEPLOYMENT_PREMISE_REQUIRED";
    assert_eq!(
        [
            prepared(&mysql, &[1], mysql_access(), "mysql_rows"),
            prepared(&postgres, &[1], pg_access(), "postgres_adbc"),
            prepared(&postgres, &[1], pg_access(), "postgres_rows"),
            prepared(&guarded, &[], pg_access(), "postgres_rows"),
            unbound(&guarded),
        ],
        [
            "ExecutionError:MYSQL_DEPLOYMENT_PREMISE_REQUIRED",
            "ExecutionError:POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED",
            premise,
            premise,
            premise,
        ]
    );
    let collect = collected_template();
    let route = "ExecutionError:COLLECTION_ROUTE";
    assert_eq!(
        [
            prepared(&collect, &[], pg_access(), "postgres_adbc"),
            prepared(&collect, &[], pg_access(), "postgres_rows"),
            unbound(&collect),
        ],
        [route, premise, premise]
    );
    let module = include_str!("../../src/_project/project_execution_nested.rs");
    assert!(module.contains(
        "if request.route != \"postgres_rows\" || guarded || refinement {\n        return Err(ExecutionError::new(\"COLLECTION_ROUTE\"));"
    ));
}
