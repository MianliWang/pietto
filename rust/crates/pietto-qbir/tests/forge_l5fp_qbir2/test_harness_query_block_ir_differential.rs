//! `tests/test_harness_query_block_ir_differential.py` (base `c32efdd`): the `bundle`,
//! `foreign_bundle`, `product` and `observed` fixtures of `_pietto_project_query_differential`
//! are `_pietto_project_query_block._build` of `SLICE14_SOURCE` (`fixtures/forge/slice14`),
//! built twice for the foreign bundle.

use std::sync::Arc;

use pietto_observe::_project::project_query_block_ir_pure_boundary::{
    ProjectQueryBlockIRPortableRef as Ref, ProjectQueryBlockIRPortableRefDomain as Domain,
    ProjectQueryBlockIRPureDocument as Document, ProjectQueryBlockIRPureField as Field,
    ProjectQueryBlockIRPureStatus as Pure, ProjectQueryBlockIRPureValue as Value,
    ProjectQueryBlockIRRecordKind as Record, evaluate_project_query_block_ir_document as evaluate,
    project_query_block_ir_pure_enumeration, project_query_block_ir_pure_ref,
    project_query_block_ir_pure_refs,
};
use pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRActiveRowOutput, ProjectIRCompletedQueryBlockOutput, ProjectIRQueryBlockEntry as E,
};
use pietto_qbir::_project::project_query_block_ir_inspection::{
    ProjectIRQueryBlockInspection, ProjectIRQueryBlockInspectionProduct,
    build_project_query_block_ir_inspection, query_project_query_block_grain_factors,
    query_project_query_block_outputs,
};
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockVerificationIssue, ProjectIRQueryBlockVerificationIssueKind as Kind,
    ProjectIRQueryBlockVerificationStatus as Status,
};
use pietto_qbir::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as GrainOrigin;

use crate::forge::{Roots, roots_of};
use crate::{assert_py_err, replace};

/// `_same_objects(actual, expected)`.
fn same<T>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// The `product` fixture of `built`.
fn product(built: &Roots) -> Arc<ProjectIRQueryBlockInspectionProduct> {
    build_project_query_block_ir_inspection(&built.bundle(), &built.ast).expect("product")
}

/// `cast(ProjectIRCompletedQueryBlockOutput, _entry(observed, name))`.
fn completed_entry(
    observed: &ProjectIRQueryBlockInspection,
    name: &str,
) -> Arc<ProjectIRCompletedQueryBlockOutput> {
    let matches: Vec<_> = (observed.entries.iter())
        .filter(|entry| entry.owner().identity.declared_name == name)
        .collect();
    let [E::ProjectIRCompletedQueryBlockOutput(entry)] = &matches[..] else {
        panic!("one completed entry named {name}");
    };
    entry.clone()
}

/// tests/test_harness_query_block_ir_differential.py::test_gate_a_private_verified_only_admission_and_exact_root_chain
///
/// `inspection.__all__ == ()` is Python module surface (no Rust image). The two TypeError
/// calls (a root or a verification result passed as the bundle) are type-enforced: the
/// parameter is `&Arc<ProjectIRQueryBlockAnalysisBundle>`.
#[test]
fn test_gate_a_private_verified_only_admission_and_exact_root_chain() {
    let built = roots_of("slice14");
    let bundle = built.bundle();
    let product = build_project_query_block_ir_inspection(&bundle, &built.ast).expect("product");
    let observed = &product.inspection;
    let root = bundle.root();
    assert!(Arc::ptr_eq(&observed.analysis_bundle, &bundle));
    assert!(Arc::ptr_eq(&observed.verification, &bundle.verification));
    assert!(Arc::ptr_eq(&observed.root, &root));
    assert!(Arc::ptr_eq(&observed.completed, &root.completed));
    assert!(Arc::ptr_eq(
        &observed.project_completion,
        &root.completed.completion
    ));
    assert!(Arc::ptr_eq(
        &observed.effective_output_completion,
        &root.completed.effective_outputs
    ));
    assert!(Arc::ptr_eq(
        &observed.phase62_verification,
        &root.completed.verification
    ));
    assert!(Arc::ptr_eq(
        &observed.phase62_root,
        &root.completed.verification.root
    ));
    assert!(Arc::ptr_eq(
        &observed.join_stage,
        &observed.phase62_root.join_regions
    ));
    assert!(Arc::ptr_eq(
        &observed.base_plan,
        &observed.phase62_root.evaluation.project_plan
    ));
    assert!(same(&observed.owners, &root.owners));
    assert!(same(&observed.dependencies, &root.dependencies));
    assert!(same(&observed.schedule, &root.schedule));
    assert!(observed.entries == root.entries);
    assert!(same(
        &observed.combined_reverse_uses,
        &bundle.combined_reverse_uses
    ));
    assert!(same(
        &observed.combined_topological_order,
        &bundle.combined_topological_order
    ));
    assert!(same(
        &observed.combined_reachability,
        &bundle.combined_reachability
    ));
    // `_unsafe`: a copy with the fields set and no `__post_init__`.
    let invalid = replace!(
        bundle.verification,
        status = Status::Invalid,
        issues = vec![Arc::new(ProjectIRQueryBlockVerificationIssue {
            kind: Kind::RootContinuity,
            coordinate: None
        })]
    );
    let forged = Arc::new(replace!(bundle, verification = Arc::new(invalid)));
    assert_py_err!(
        build_project_query_block_ir_inspection(&forged, &built.ast),
        ValueError,
        "VERIFIED"
    );
}

/// tests/test_harness_query_block_ir_differential.py::test_gate_a_foreign_grafts_trailing_members_and_reordering_fail_closed
#[test]
fn test_gate_a_foreign_grafts_trailing_members_and_reordering_fail_closed() {
    let built = roots_of("slice14");
    let built_product = product(&built);
    let observed = &built_product.inspection;
    let foreign_roots = roots_of("slice14");
    let foreign_product = product(&foreign_roots);
    let foreign = &foreign_product.inspection;
    let local_completed = completed_entry(observed, "left_selected_hidden");
    let foreign_completed = completed_entry(foreign, "left_selected_hidden");
    // `replace(observed, ...)` re-runs `__post_init__`.
    let forged = replace!(observed, analysis_bundle = foreign.analysis_bundle.clone());
    assert_py_err!(
        forged.__post_init__(),
        ValueError,
        "VERIFIED analysis bundle"
    );
    let mut sections = observed.sections.clone();
    sections.active_outputs[0] = ProjectIRActiveRowOutput::ProjectIRQueryBlockRowOutput(
        foreign_completed.active_output.clone(),
    );
    let forged = replace!(observed, sections = sections);
    assert_py_err!(forged.__post_init__(), ValueError, "active_outputs");
    let mut sections = observed.sections.clone();
    sections.entries[0] = E::ProjectIRCompletedQueryBlockOutput(foreign_completed.clone());
    let forged = replace!(observed, sections = sections);
    assert_py_err!(forged.__post_init__(), ValueError, "entries");
    let mut sections = observed.sections.clone();
    (sections.combined_outputs).push(foreign.combined_outputs.last().expect("an output").clone());
    let forged = replace!(observed, sections = sections);
    assert_py_err!(forged.__post_init__(), ValueError, "combined_outputs");
    let mut sections = observed.sections.clone();
    sections.entries.reverse();
    let forged = replace!(observed, sections = sections);
    assert_py_err!(forged.__post_init__(), ValueError, "entries");
    observed
        .__post_init__()
        .expect("the derived inspection holds");
    assert!(!Arc::ptr_eq(
        &local_completed.active_output,
        &foreign_completed.active_output
    ));
    assert_py_err!(
        query_project_query_block_outputs(
            observed,
            &foreign_completed.active_output.occurrence.r#ref
        ),
        ValueError,
        "snapshot scope"
    );
    let foreign_grouped: Vec<_> = (foreign.grain_origins.iter())
        .filter_map(|origin| match origin {
            GrainOrigin::ProjectIRQueryBlockGrainOrigin(origin) => origin.factor.clone(),
            GrainOrigin::ProjectIRQueryBlockRowDomainOrigin(_) => None,
        })
        .collect();
    assert!(!foreign_grouped.is_empty());
    assert_py_err!(
        query_project_query_block_grain_factors(
            observed,
            &ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(
                foreign_grouped[0].clone()
            )
        ),
        ValueError,
        "snapshot scope"
    );
}

/// `_record_position(document, kind)`.
fn record(document: &Document, kind: Record) -> usize {
    (document.records.iter())
        .position(|record| record.kind == kind)
        .expect("a record")
}

/// `_field_position(record, key)` of the record at `position`.
fn field(document: &Document, position: usize, key: &str) -> usize {
    (document.records[position].fields.iter())
        .position(|field| field.key == key)
        .expect("a field")
}

/// The value of `key` in the record at `position`.
fn value(document: &Document, position: usize, key: &str) -> Value {
    document.records[position].fields[field(document, position, key)]
        .value
        .clone()
}

fn enumeration(document: &Document, position: usize, key: &str) -> String {
    (value(document, position, key).enumeration)
        .and_then(|e| e.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The record's own ref (`record.fields[0].value.ref`).
fn own_ref(document: &Document, position: usize) -> Option<Ref> {
    document.records[position].fields[0].value.r#ref
}

/// `_replace_field(document, position, key, value)`.
fn replace_field(document: &Document, position: usize, key: &str, value: Value) -> Document {
    let mut forged = document.clone();
    let at = field(document, position, key);
    forged.records[position].fields[at].value = value;
    forged
}

/// tests/test_harness_query_block_ir_differential.py::test_gate_b_total_evaluator_rejects_all_adversarial_document_mutations
///
/// The `non_document` mutation (`object()`) and `not hasattr(result, "message")` are
/// type-enforced: the parameter is `&ProjectQueryBlockIRPureDocument` and the outcome has no
/// message field. `type(result.record_position) is int` is `Some(_)`.
#[test]
fn test_gate_b_total_evaluator_rejects_all_adversarial_document_mutations() {
    let built = roots_of("slice14");
    let product = product(&built);
    let document = &*product.document;
    let positions = |kind: Record| -> Vec<usize> {
        (document.records.iter().enumerate())
            .filter(|(_, record)| record.kind == kind)
            .map(|(position, _)| position)
            .collect()
    };
    let mut mutations: Vec<(&str, Document, Pure)> = Vec::new();
    let mut unknown = document.clone();
    unknown.format_marker = "untrusted\nformat".into();
    mutations.push(("unknown_format", unknown, Pure::UnknownFormat));
    let (dependency, node) = (
        record(document, Record::Dependency),
        record(document, Record::Node),
    );
    let mut swapped = document.clone();
    swapped.records.swap(dependency, node);
    mutations.push(("section_order", swapped, Pure::InvalidSectionOrder));
    let r#use = record(document, Record::Use);
    let dangling = project_query_block_ir_pure_ref(Ref {
        domain: Domain::OutputValue,
        position: 1_000_000,
    });
    mutations.push((
        "dangling_ref",
        replace_field(document, r#use, "output", dangling),
        Pure::DanglingRef,
    ));
    let wrong_domain = project_query_block_ir_pure_ref(Ref {
        domain: Domain::PlanNode,
        position: 0,
    });
    mutations.push((
        "wrong_ref_domain",
        replace_field(document, r#use, "output", wrong_domain),
        Pure::InvalidRef,
    ));
    let owners = positions(Record::OwnerEntry);
    let (non_terminal, terminal): (Vec<usize>, Vec<usize>) = (owners.iter())
        .partition(|&&position| enumeration(document, position, "variant") != "terminal");
    let first_owner = non_terminal[0];
    let duplicate = replace_field(
        &replace_field(
            document,
            non_terminal[1],
            "active_output",
            value(document, first_owner, "active_output"),
        ),
        non_terminal[1],
        "active_property",
        value(document, first_owner, "active_property"),
    );
    mutations.push((
        "duplicate_active_mapping",
        duplicate,
        Pure::InvalidActiveMapping,
    ));
    mutations.push((
        "terminal_active_output",
        replace_field(
            document,
            terminal[0],
            "active_output",
            value(document, first_owner, "active_output"),
        ),
        Pure::InvalidTerminal,
    ));
    let operator = record(document, Record::Operator);
    let operator_node = value(document, operator, "node").r#ref;
    let wrong_node = (positions(Record::Node).into_iter())
        .find(|&position| {
            own_ref(document, position) != operator_node
                && enumeration(document, position, "stage") == "phase63"
        })
        .map(|position| document.records[position].fields[0].value.clone())
        .expect("another phase63 node");
    mutations.push((
        "operator_wrong_node",
        replace_field(document, operator, "node", wrong_node),
        Pure::InvalidOperator,
    ));
    let mixed_owner = (owners.iter())
        .find(|&&position| {
            value(document, position, "declared_name")
                .text
                .is_some_and(|text| text == "mixed")
        })
        .map(|&position| own_ref(document, position))
        .expect("the mixed owner");
    let mixed_row_filter = (positions(Record::Operator).into_iter())
        .find(|&position| {
            value(document, position, "owner").r#ref == mixed_owner
                && enumeration(document, position, "kind") == "row_filter"
        })
        .expect("the mixed row filter");
    mutations.push((
        "qualify_misplaced",
        replace_field(
            document,
            mixed_row_filter,
            "kind",
            project_query_block_ir_pure_enumeration("qualify".into()),
        ),
        Pure::InvalidOperator,
    ));
    let hidden = record(document, Record::WindowHidden);
    let mut fake_hidden = document.clone();
    fake_hidden.records[hidden].fields.push(Field {
        key: "output".into(),
        value: value(document, first_owner, "active_output"),
    });
    mutations.push(("hidden_fake_output", fake_hidden, Pure::InvalidField));
    let grouped_origin = (positions(Record::GrainOrigin).into_iter())
        .find(|&position| enumeration(document, position, "kind") == "grouped_result")
        .expect("a grouped origin");
    let origin_operator = value(document, grouped_origin, "operator").r#ref;
    let foreign_factor = (positions(Record::GrainFactor).into_iter())
        .find(|&position| value(document, position, "operator").r#ref != origin_operator)
        .and_then(|position| own_ref(document, position))
        .expect("a foreign factor");
    mutations.push((
        "invalid_grain_factor",
        replace_field(
            document,
            grouped_origin,
            "factors",
            project_query_block_ir_pure_refs(vec![foreign_factor]),
        ),
        Pure::InvalidGrain,
    ));
    let reachability = record(document, Record::AnalysisReachability);
    let reachability_source = value(document, reachability, "source").r#ref;
    let other_node = (positions(Record::Node).into_iter())
        .find(|&position| own_ref(document, position) != reachability_source)
        .map(|position| document.records[position].fields[0].value.clone())
        .expect("another node");
    mutations.push((
        "invalid_analysis_ref",
        replace_field(document, reachability, "source", other_node),
        Pure::InvalidAnalysis,
    ));
    assert_eq!(mutations.len(), 11);
    for (label, mutated, expected) in mutations {
        let result = evaluate(&mutated);
        assert_eq!(result.status, expected, "{label}");
        assert_eq!(result.canonical_bytes, None, "{label}");
        assert!(result.record_position.is_some(), "{label}");
        assert!(result.field_position.is_some(), "{label}");
    }
    assert_eq!(evaluate(document).status, Pure::Ok);
}
