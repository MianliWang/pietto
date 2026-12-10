//! `tests/test_execution_nested_relations_admission.py` (base `c32efdd`): the collection preflight
//! and its receipt checks, over real VERIFIED PostgreSQL programs the test's helpers build
//! (recorded as project files in `fixtures/forge_l5fp_exec1_nested.json` by
//! `stage2/prep/l5fp-exec1/dump_nested.py`). The request the preflight reads is the test's own
//! `SimpleNamespace(artifact, output, limits)`: the other fields are never read.

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_drivers::Value as DriverValue;
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{ExecutionLimits, ExecutionRequest};
use pietto_exec::_project::project_execution_nested::{
    _measure, CollectionPreflight, CollectionReply, admit_nested_shape,
    request_collection_operations, run_collection_preflight, verify_collection_preflight,
};
use pietto_exec::_project::project_execution_reader::{
    NativeMeta, PgColumnMeta, bind_postgres_output, decode_carrier_rows,
};
use pietto_exec::_project::project_execution_source::ConnectionIdentity;
use pietto_exec::_project::project_postgres_source_assurance::SourceQualification;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_results::_project::project_result_binding::CHILD_KINDS;
use pietto_results::_project::project_result_contract::{
    NestedShape, PiettoResultContract, ResultField, ResultShape, ScalarShape, Shape,
};
use pietto_results::_project::project_result_output::{Column, GeneralOutput, prepare_output};
use pyvalue::PyStr;

use crate::forge::{IntoRaised, check_raised, pg_access, project, supported};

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
    let files = files(key);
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

/// `emit_compiled(load_compiled(build_compiled(artifact)), ())`.
fn compiled(artifact: &Artifact) -> Artifact {
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let build = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        check.clone(),
    )
    .unwrap_or_else(|e| panic!("build_compiled: {e:?}"));
    let loaded = load_compiled(
        &build.payload,
        &build.pin,
        &build.producer,
        &build.compatibility,
        &supported(),
        check,
        &ExecArtifactPortImpl,
    )
    .unwrap_or_else(|e| panic!("load_compiled: {e:?}"));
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
    })
}

/// A stand-in `object()` for the qualification the preflight only compares by identity.
fn qualification(request: &Arc<ExecutionRequest>) -> Arc<SourceQualification> {
    Arc::new(SourceQualification {
        owner: 0,
        request: request.clone(),
        context: Vec::new(),
        roots: Vec::new(),
        replies: Vec::new(),
        paths: Vec::new(),
        definition_stability: "",
        premise_compliance: "",
        native_lifetime_protection: "",
        relation_roots: String::new(),
        relation_catalog: String::new(),
        function_identity: String::new(),
        function_catalog: String::new(),
    })
}

fn profile() -> Vec<DriverValue> {
    vec![DriverValue::Str(PyStr::from("snapshot"))]
}

/// The answer `value` of one scalar read: a string for the encoding, else an int.
#[derive(Clone, Copy)]
enum Answer {
    Text(&'static str),
    Count(i64),
}

/// The test's `read`: one `CollectionReply` per call over `connection`, answering in turn (oid 25
/// for the argument-less encoding read, 23 for a width read, 20 for a count).
fn reader<'a>(
    connection: &'a ConnectionIdentity,
    answers: &'a [Answer],
    calls: &'a std::cell::RefCell<Vec<(String, Vec<i64>)>>,
) -> impl FnMut(&str, &[i64]) -> Result<Arc<CollectionReply>, Raised> + 'a {
    let mut next = answers.iter();
    move |sql, arguments| {
        calls
            .borrow_mut()
            .push((sql.to_owned(), arguments.to_vec()));
        let oid = if arguments.is_empty() {
            25
        } else if sql.contains("octet_length") {
            23
        } else {
            20
        };
        let value = match next.next().expect("StopIteration") {
            Answer::Text(text) => DriverValue::Str(PyStr::from(*text)),
            Answer::Count(n) => DriverValue::Int((*n).into()),
        };
        Ok(Arc::new(CollectionReply {
            connection: connection.clone(),
            sql: sql.to_owned(),
            arguments: arguments.to_vec(),
            metadata: vec![(0, "bound".to_owned(), oid)],
            rows: vec![vec![value]],
            status: 2,
        }))
    }
}

fn utf8_then(counts: &[i64]) -> Vec<Answer> {
    std::iter::once(Answer::Text("UTF8"))
        .chain(counts.iter().map(|n| Answer::Count(*n)))
        .collect()
}

/// A field-for-field copy of a receipt (`dataclasses.replace` starts from it).
fn copy(r: &CollectionPreflight) -> CollectionPreflight {
    CollectionPreflight {
        request: r.request.clone(),
        output: r.output.clone(),
        connection: r.connection.clone(),
        qualification: r.qualification.clone(),
        profile: r.profile.clone(),
        domain: r.domain.clone(),
        source_counts: r.source_counts.clone(),
        child_counts: r.child_counts.clone(),
        parents: r.parents,
        children: r.children,
        text_bytes: r.text_bytes.clone(),
        row_bytes: r.row_bytes,
        batch_bytes: r.batch_bytes,
        total_bytes: r.total_bytes,
        replies: r.replies.clone(),
    }
}

fn verify(
    request: &Arc<ExecutionRequest>,
    receipt: &CollectionPreflight,
    connection: &ConnectionIdentity,
    qualification: &Arc<SourceQualification>,
) -> Result<(), Raised> {
    verify_collection_preflight(
        request,
        Some(receipt),
        Some(connection),
        Some(qualification),
        Some(&profile()),
    )
}

#[track_caller]
fn resource_limit(result: Result<(), Raised>) {
    let raised = result.expect_err("POSTGRES_SOURCE_RESOURCE_LIMIT");
    check_raised(
        &raised,
        &["ExecutionError"],
        "POSTGRES_SOURCE_RESOURCE_LIMIT",
    );
}

/// `_bounded_receipt(output, answers)`: a preflight that verifies on its own connection.
fn bounded_receipt(
    artifact: &Artifact,
    counts: &[i64],
) -> (Arc<ExecutionRequest>, Arc<CollectionPreflight>) {
    let request = request_of(artifact, output_of(artifact));
    let connection = ConnectionIdentity::fresh();
    let qualification = qualification(&request);
    let answers = utf8_then(counts);
    let calls = std::cell::RefCell::new(Vec::new());
    let receipt = run_collection_preflight(
        &request,
        reader(&connection, &answers, &calls),
        Some(&connection),
        Some(&qualification),
        Some(&profile()),
    )
    .unwrap_or_else(|e: Raised| panic!("run_collection_preflight: {e:?}"))
    .expect("a receipt");
    verify(&request, &receipt, &connection, &qualification).expect("verified");
    (request, receipt)
}

/// tests/test_execution_nested_relations_admission.py::test_collection_preflight_uses_only_qualified_descriptor_roots
#[test]
fn test_collection_preflight_uses_only_qualified_descriptor_roots() {
    let artifact = live("collected");
    let request = request_of(&artifact, output_of(&artifact));
    let connection = ConnectionIdentity::fresh();
    let qualification = qualification(&request);
    let answers = utf8_then(&[4, 3, 12]);
    let calls = std::cell::RefCell::new(Vec::new());
    let receipt = run_collection_preflight(
        &request,
        reader(&connection, &answers, &calls),
        Some(&connection),
        Some(&qualification),
        Some(&profile()),
    )
    .unwrap_or_else(|e: Raised| panic!("run_collection_preflight: {e:?}"))
    .expect("a receipt");
    assert_eq!(
        request_collection_operations(&request),
        ["collect".to_owned()].into()
    );
    verify(&request, &receipt, &connection, &qualification).expect("verified");
    assert!(receipt.connection.same(&connection));
    assert!(Arc::ptr_eq(&receipt.qualification, &qualification));
    assert_eq!(receipt.profile, profile());
    assert!(
        receipt
            .replies
            .iter()
            .all(|r| r.connection.same(&connection))
    );
    for damaged in [
        replace!(copy(&receipt), connection = ConnectionIdentity::fresh()),
        replace!(copy(&receipt), row_bytes = receipt.row_bytes + 1),
        replace!(
            copy(&receipt),
            replies = receipt.replies[..receipt.replies.len() - 1].to_vec()
        ),
    ] {
        resource_limit(verify(&request, &damaged, &connection, &qualification));
    }
    let bound = |table: &str, n: i64| {
        (
            format!(
                "SELECT COUNT(*) FROM (SELECT 1 FROM \"public\".\"{table}\" LIMIT $1) AS \"__pietto_nested_bound\""
            ),
            vec![n],
        )
    };
    assert_eq!(
        calls.into_inner(),
        [
            (
                "SELECT current_setting('server_encoding')".to_owned(),
                vec![]
            ),
            bound("rows", 65),
            bound("kids", 17),
            (
                "SELECT COALESCE(MAX(LEAST(COALESCE(octet_length(\"t\"),0),$1)),0) FROM \"public\".\"kids\""
                    .to_owned(),
                vec![257],
            ),
        ]
    );
}

/// tests/test_execution_nested_relations_admission.py::test_collection_preflight_refuses_encoding_or_bounded_sentinel
#[test]
fn test_collection_preflight_refuses_encoding_or_bounded_sentinel() {
    let artifact = live("collected");
    let request = request_of(&artifact, output_of(&artifact));
    for (answers, expected, expected_calls) in [
        (vec![Answer::Text("LATIN1")], "POSTGRES_SOURCE_ENCODING", 1),
        (utf8_then(&[65]), "POSTGRES_SOURCE_RESOURCE_LIMIT", 2),
        (utf8_then(&[4, 3, 257]), "POSTGRES_SOURCE_RESOURCE_LIMIT", 4),
    ] {
        let connection = ConnectionIdentity::fresh();
        let qualification = qualification(&request);
        let calls = std::cell::RefCell::new(Vec::new());
        let raised = run_collection_preflight(
            &request,
            reader(&connection, &answers, &calls),
            Some(&connection),
            Some(&qualification),
            Some(&profile()),
        )
        .map(|_| ())
        .expect_err(expected);
        check_raised(&raised, &["ExecutionError"], expected);
        assert_eq!(calls.into_inner().len(), expected_calls, "{expected}");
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

/// tests/test_execution_nested_relations_admission.py::test_preflight_bounds_actual_sibling_and_grouped_producers
#[test]
fn test_preflight_bounds_actual_sibling_and_grouped_producers() {
    for (variant, counts, expected) in [
        ("siblings", &[2, 3, 2][..], (vec![3, 2], 288, 576)),
        ("grouped_let", &[2, 3][..], (vec![3], 326, 652)),
    ] {
        let (request, receipt) = bounded_receipt(&live(variant), counts);
        assert_eq!(
            (
                receipt.child_counts.clone(),
                receipt.row_bytes,
                receipt.total_bytes
            ),
            expected,
            "{variant}"
        );
        assert_eq!(receipt.domain.count_sources.len(), counts.len());
        let mut rotated = receipt.source_counts[1..].to_vec();
        rotated.push(receipt.source_counts[0]);
        for damaged in [
            replace!(copy(&receipt), source_counts = rotated.clone()),
            replace!(
                copy(&receipt),
                child_counts = receipt.child_counts.iter().map(|n| n + 1).collect()
            ),
            replace!(
                copy(&receipt),
                replies = receipt.replies[..receipt.replies.len() - 1].to_vec()
            ),
        ] {
            resource_limit(verify(
                &request,
                &damaged,
                &receipt.connection,
                &receipt.qualification,
            ));
        }
    }
}

fn measured(
    request: &ExecutionRequest,
    receipt: &CollectionPreflight,
    max_rows: i64,
) -> Result<(), Raised> {
    _measure(
        &receipt.domain,
        &ExecutionLimits {
            max_rows,
            ..(*request.limits).clone()
        },
        &receipt.source_counts,
        &receipt.child_counts,
        &receipt.text_bytes,
    )
    .map(|_| ())
}

/// `_pietto_results_nested.metadata(output)`: a psycopg-shaped description, each physical column
/// under its own alias (the hand OID tables).
fn metadata(output: &GeneralOutput) -> Vec<NativeMeta> {
    let column = |name: &str, type_code| {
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
    let array = |kind: &str| match kind {
        "pg_int8" => 1016,
        "pg_int4" => 1007,
        "pg_int2" => 1005,
        "pg_bool" => 1000,
        "pg_text" => 1009,
        "pg_float8" => 1022,
        "pg_numeric" => 1231,
        "pg_date" => 1182,
        "pg_timestamp" => 1115,
        "pg_uuid" => 2951,
        _ => 0,
    };
    let kind = |realization: &pietto_project_core::ports::Realization| match realization
        .storage
        .get("kind")
    {
        Some(pyvalue::json::Value::Str(kind)) => kind.as_str().expect("UTF-8").to_owned(),
        other => panic!("a storage kind: {other:?}"),
    };
    let mut result = Vec::new();
    for column_of in &output.columns {
        match column_of {
            Column::Output(c) => {
                let realization = c.realization.as_ref().expect("a realization");
                assert_eq!(kind(realization), "pg_int8");
                result.push(column(&c.label, 20));
            }
            Column::Nested(c) => {
                result.push(column(&c.aliases[0], 20));
                assert_eq!(c.aliases.len(), c.children.len() + 1);
                for (alias, child) in c.aliases[1..].iter().zip(&c.children) {
                    let realization = child.realization.as_ref().expect("a realization");
                    result.push(column(alias, array(&kind(realization))));
                }
            }
        }
    }
    result
}

/// tests/test_execution_nested_relations_admission.py::test_real_composed_collection_graph_binds_source_and_compiled_bounds
#[test]
fn test_real_composed_collection_graph_binds_source_and_compiled_bounds() {
    use pietto_results::_project::project_arrow_result::Value as V;
    for (outer, key, answers, row_bytes, total) in [
        (false, "retained_unnest", [2, 3, 4], 241, 5784),
        (true, "retained_outer", [1, 0, 2], 65, 65),
    ] {
        let live = live(key);
        for artifact in [live.clone(), compiled(&live)] {
            let (request, receipt) = bounded_receipt(&artifact, &answers);
            assert_eq!(
                (receipt.row_bytes, receipt.total_bytes),
                (row_bytes, total),
                "{key}"
            );
            assert_eq!(receipt.source_counts.len(), 3);
            assert_eq!(receipt.domain.groups.len(), 2);
            assert_eq!(receipt.domain.retained.len(), 1);
            if outer {
                let output = request.output.clone().expect("an output");
                let producer = bind_postgres_output(&output, Some(&metadata(&output)))
                    .unwrap_or_else(|_| panic!("bind_postgres_output"));
                assert!(producer.fields.last().expect("a field").nullable());
                let row = |values: Vec<V>| V::Tuple(values);
                let (decoded, used) = decode_carrier_rows(
                    &producer,
                    &[row(vec![V::Int(7.into()), V::None, V::None])],
                    1 << 20,
                )
                .unwrap_or_else(|_| panic!("decoded"));
                assert_eq!(
                    format!("{decoded:?}"),
                    format!("{:?}", vec![vec![V::Int(7.into()), V::None]])
                );
                assert_eq!(used, 0);
                let (empty, used) = decode_carrier_rows(
                    &producer,
                    &[row(vec![V::Int(7.into()), V::Int(0.into()), V::None])],
                    1 << 20,
                )
                .unwrap_or_else(|_| panic!("decoded"));
                assert_eq!(
                    format!("{empty:?}"),
                    format!(
                        "{:?}",
                        vec![vec![V::Int(7.into()), V::Tuple(vec![V::Tuple(vec![])])]]
                    )
                );
                assert_eq!(used, 0);
                let refused = decode_carrier_rows(
                    &producer,
                    &[row(vec![V::Int(7.into()), V::None, V::List(vec![])])],
                    1 << 20,
                )
                .map(|_| ())
                .expect_err("EXECUTION_CARRIER");
                check_raised(&refused.into_raised(), &["ValueError"], "EXECUTION_CARRIER");
            } else {
                assert_eq!(receipt.child_counts, [4, 2]);
                assert_eq!(receipt.domain.expansions.len(), 1);
                resource_limit(measured(&request, &receipt, 23));
            }
        }
    }
}

/// tests/test_execution_nested_relations_admission.py::test_aliased_parent_edges_and_repeated_nested_outputs_are_not_deduplicated
#[test]
fn test_aliased_parent_edges_and_repeated_nested_outputs_are_not_deduplicated() {
    let live = live("retained_alias");
    for artifact in [live.clone(), compiled(&live)] {
        let (request, receipt) = bounded_receipt(&artifact, &[3, 4]);
        let names = |sources: &[Arc<
            pietto_emit::_project::project_sql_emission_contract::BoundSource,
        >]| { sources.iter().map(|s| s.name.clone()).collect::<Vec<_>>() };
        assert_eq!(names(&receipt.domain.count_sources), ["rows", "orders"]);
        assert_eq!(names(&receipt.domain.parent_sources), ["rows", "rows"]);
        assert_eq!(receipt.domain.retained, [1, 1]);
        assert_eq!((receipt.row_bytes, receipt.total_bytes), (377, 3393));
        resource_limit(measured(&request, &receipt, 8));
    }
}

/// The compiled records' collection operations of a template (`_records(value)`).
fn template_operations(
    template: &pietto_exec::_project::project_execution_template::ExecutionTemplate,
) -> std::collections::BTreeSet<String> {
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        panic!("a compiled template")
    };
    let records = &artifact.request.verification.completed.root.records;
    pietto_exec::_project::project_execution_nested::collection_operations(
        records.iter().map(|(a, r)| (&**a, &**r)),
    )
}

/// The manifest's `bag_one` guarded preparation as a compiled template
/// (`prepare_compiled_template(build_compiled(artifact, guarded=guarded).root)`).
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
        &built.root,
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
