//! `tests/test_ir_project_query_inspection.py` (base `c32efdd`): `built` is
//! `_pietto_project_aggregate._build` of its `_source()` (`fixtures/forge/aggregate`).

use std::sync::Arc;

use pietto_observe::_project::project_query_block_ir_pure_boundary::{
    ProjectQueryBlockIRPortableRef as Ref, ProjectQueryBlockIRPortableRefDomain as Domain,
    ProjectQueryBlockIRPureDocument as Document, ProjectQueryBlockIRPureStatus as Pure,
    ProjectQueryBlockIRPureTag as Tag, ProjectQueryBlockIRPureValue as Value,
    ProjectQueryBlockIRRecordKind as Record, evaluate_project_query_block_ir_document as evaluate,
    project_query_block_ir_pure_ref, project_query_block_ir_pure_refs,
    project_query_block_ir_pure_text,
};
use pietto_project_core::_project::project_ir::_declaration_identity;
use pietto_project_core::_project::project_phase62_verification::verify_project_phase62;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as E;
use pietto_qbir::_project::project_query_block_ir_inspection::{
    ProjectIRQueryBlockInspectionProduct, build_project_query_block_ir_inspection,
    query_project_query_block_active_roots, query_project_query_block_entries,
    query_project_query_block_final_fields, query_project_query_block_grain_factors,
    query_project_query_block_grain_origins, query_project_query_block_input_slots,
    query_project_query_block_nodes, query_project_query_block_outputs,
    query_project_query_block_reachability, query_project_query_block_relation_inputs,
    query_project_query_block_reverse_uses, query_project_query_block_terminals,
    query_project_query_block_uses,
};
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockVerificationIssue, ProjectIRQueryBlockVerificationIssueKind as Kind,
    ProjectIRQueryBlockVerificationStatus as Status,
};
use pietto_qbir::py::{PyId, same_objects};

use crate::forge::{Roots, roots_main, roots_of};

/// `_same_objects(actual, expected)`.
fn same<T>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}
use crate::{assert_py_err, replace};

/// tests/test_ir_project_query_inspection.py::test_verified_bundle_only_admission_and_exact_runtime_closure
#[test]
fn test_verified_bundle_only_admission_and_exact_runtime_closure() {
    let built = roots_of("aggregate");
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
    assert!(Arc::ptr_eq(&observed.base_plan, &root.base_plan));
    assert!(Arc::ptr_eq(&observed.join_stage, &root.join_stage));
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
    // type-enforced: `build_project_query_block_ir_inspection(root)` and `(bundle.verification)`
    // raise TypeError in Python; the Rust parameter is `&Arc<ProjectIRQueryBlockAnalysisBundle>`.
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

/// `_build(...)[3]`: the inspection product of `built`'s verified bundle.
fn product(built: &Roots) -> Arc<ProjectIRQueryBlockInspectionProduct> {
    build_project_query_block_ir_inspection(&built.bundle(), &built.ast).expect("product")
}

/// `_record(document, kind)`.
fn record(document: &Document, kind: Record) -> usize {
    (document.records.iter())
        .position(|record| record.kind == kind)
        .expect("record")
}

/// `_field(record, key)`.
fn field(document: &Document, position: usize, key: &str) -> usize {
    (document.records[position].fields.iter())
        .position(|field| field.key == key)
        .expect("field")
}

/// `_replace_field(document, position, field_position, value)`.
fn replace_field(document: &Document, position: usize, field: usize, value: Value) -> Document {
    let mut document = document.clone();
    document.records[position].fields[field].value = value;
    document
}

/// tests/test_ir_project_query_inspection.py::test_typed_queries_are_scope_closed_and_return_complete_buckets
#[test]
fn test_typed_queries_are_scope_closed_and_return_complete_buckets() {
    let built = roots_of("aggregate");
    let built_product = self::product(&built);
    let observed = &built_product.inspection;
    for entry in &observed.entries {
        let identity = _declaration_identity(&entry.owner());
        let bucket: Vec<_> = (observed.entries.iter())
            .filter(|item| *_declaration_identity(&item.owner()) == *identity)
            .cloned()
            .collect();
        assert!(same_objects(
            &query_project_query_block_entries(observed, &identity),
            &bucket
        ));
        let terminals: Vec<_> = (observed.terminals.iter())
            .filter(|item| *_declaration_identity(&item.owner()) == *identity)
            .cloned()
            .collect();
        assert!(same_objects(
            &query_project_query_block_terminals(observed, &identity),
            &terminals
        ));
        let expected_roots: Vec<(usize, usize)> = (bucket.iter())
            .filter_map(|item| match item {
                E::ProjectIRReusedEffectiveOutput(e) => {
                    Some((e.active_output.py_id(), e.active_properties.py_id()))
                }
                E::ProjectIRReboundExistingOutput(e) => {
                    Some((e.active_output.py_id(), e.active_properties.py_id()))
                }
                E::ProjectIRCompletedQueryBlockOutput(e) => {
                    Some((e.active_output.py_id(), e.active_properties.py_id()))
                }
                E::ProjectIRCompletedSetOperationOutput(e) => {
                    Some((e.active_output.py_id(), e.active_properties.py_id()))
                }
                _ => None,
            })
            .collect();
        let actual_roots: Vec<(usize, usize)> =
            (query_project_query_block_active_roots(observed, &identity).iter())
                .map(|(output, properties)| (output.py_id(), properties.py_id()))
                .collect();
        assert_eq!(actual_roots, expected_roots);
        let expected_inputs: Vec<_> = (bucket.iter())
            .filter_map(|item| match item {
                E::ProjectIRReboundExistingOutput(e) => Some(e.relation_input.clone()),
                E::ProjectIRCompletedQueryBlockOutput(e) => e.relation_input.clone(),
                _ => None,
            })
            .collect();
        assert!(same_objects(
            &query_project_query_block_relation_inputs(observed, &identity),
            &expected_inputs
        ));
    }
    macro_rules! by_ref {
        ($items:expr, $query:ident, $ref:ident) => {{
            assert!(!$items.is_empty());
            for item in &$items {
                let expected: Vec<_> = ($items.iter())
                    .filter(|other| other.$ref() == item.$ref())
                    .cloned()
                    .collect();
                let actual = $query(observed, &item.$ref()).expect("query");
                assert!(same_objects(&actual, &expected));
            }
        }};
    }
    trait Refd {
        type Ref: PartialEq;
        fn the_ref(&self) -> Self::Ref;
    }
    macro_rules! refd {
        ($($ty:ty => $r:ty),+ $(,)?) => {$(
            impl Refd for $ty {
                type Ref = $r;
                fn the_ref(&self) -> $r {
                    (*self.r#ref).clone()
                }
            }
        )+};
    }
    use pietto_project_core::_project::project_ir::{
        ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef, ProjectIROutputValueOccurrence,
        ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef,
        ProjectIRUseRef,
    };
    refd!(
        Arc<ProjectIRPlanNodeOccurrence> => ProjectIRPlanNodeRef,
        Arc<ProjectIROutputValueOccurrence> => ProjectIROutputValueRef,
        Arc<ProjectIRInputSlotOccurrence> => ProjectIRInputSlotRef,
    );
    impl Refd for pietto_qbir::_project::project_query_block_ir_inspection::ProjectIRQueryBlockInspectionUse {
        type Ref = ProjectIRUseRef;
        fn the_ref(&self) -> ProjectIRUseRef {
            (**self.r#ref()).clone()
        }
    }
    by_ref!(
        observed.combined_nodes,
        query_project_query_block_nodes,
        the_ref
    );
    by_ref!(
        observed.combined_outputs,
        query_project_query_block_outputs,
        the_ref
    );
    by_ref!(
        observed.combined_input_slots,
        query_project_query_block_input_slots,
        the_ref
    );
    by_ref!(
        observed.combined_uses,
        query_project_query_block_uses,
        the_ref
    );
    // `grain_origins` by `item.operator.ref` (a per-variant path): each origin lands in exactly
    // one distinct node ref's bucket.
    let mut seen = Vec::new();
    let mut covered = 0;
    for node in &observed.combined_nodes {
        let reachable: Vec<_> = (observed.combined_reachability.iter())
            .filter(|item| item.source.r#ref == node.r#ref)
            .cloned()
            .collect();
        let actual = query_project_query_block_reachability(observed, &node.r#ref).expect("query");
        assert!(same_objects(&actual, &reachable));
        let bucket = query_project_query_block_grain_origins(observed, &node.r#ref).expect("query");
        assert!(bucket.iter().all(|origin| {
            (observed.grain_origins.iter()).any(|o| o.py_id() == origin.py_id())
        }));
        if !seen.contains(&node.r#ref) {
            seen.push(node.r#ref.clone());
            covered += bucket.len();
        }
    }
    assert_eq!(covered, observed.grain_origins.len());
    for output in &observed.combined_outputs {
        let expected: Vec<_> = (observed.combined_reverse_uses.iter())
            .filter(|item| item.output.r#ref == output.r#ref)
            .cloned()
            .collect();
        let actual =
            query_project_query_block_reverse_uses(observed, &output.r#ref).expect("query");
        assert!(same_objects(&actual, &expected));
    }
    for field in &observed.query_block_row_fields {
        if let Some(identity) = &field.final_identity {
            let expected: Vec<_> = (observed.query_block_row_fields.iter())
                .filter(|item| {
                    item.final_identity
                        .as_ref()
                        .is_some_and(|i| Arc::ptr_eq(i, identity))
                })
                .cloned()
                .collect();
            assert!(same_objects(
                &query_project_query_block_final_fields(observed, identity),
                &expected
            ));
        }
    }
    for factor in &observed.grain_factors {
        let expected: Vec<_> = (observed.grain_factors.iter())
            .filter(|item| item.identity.py_id() == factor.identity.py_id())
            .cloned()
            .collect();
        let actual =
            query_project_query_block_grain_factors(observed, &factor.identity).expect("query");
        assert!(same_objects(&actual, &expected));
    }
    let foreign_roots = roots_of("aggregate");
    let foreign_product = self::product(&foreign_roots);
    let foreign = &foreign_product.inspection;
    assert_py_err!(
        query_project_query_block_nodes(foreign, &observed.combined_nodes[0].r#ref),
        ValueError,
        "snapshot scope"
    );
    let forged = replace!(observed, analysis_bundle = foreign.analysis_bundle.clone());
    assert_py_err!(
        forged.__post_init__(),
        ValueError,
        "VERIFIED analysis bundle"
    );
    let mut sections = observed.sections.clone();
    sections
        .combined_outputs
        .push(foreign.combined_outputs.last().expect("output").clone());
    let forged = replace!(observed, sections = sections);
    assert_py_err!(forged.__post_init__(), ValueError, "combined_outputs");
    observed
        .__post_init__()
        .expect("the derived inspection holds");
}

/// tests/test_ir_project_query_inspection.py::test_current_and_retained_base_portable_coordinate_contracts_are_explicit
///
/// The retained-base half evaluates the Phase-62 document of `_pietto_ir_query_inspection` /
/// `_pietto_ir_query_pure_boundary`, Python test helpers with no product code: not ported.
#[test]
fn test_current_and_retained_base_portable_coordinate_contracts_are_explicit() {
    let built = roots_of("aggregate");
    let product = product(&built);
    let outcome = evaluate(&product.document);
    assert_eq!(outcome.status, Pure::Ok);
    assert_eq!(
        outcome.canonical_bytes.as_ref(),
        Some(&product.canonical_bytes)
    );
    let domains = [
        Domain::PlanNode,
        Domain::OutputValue,
        Domain::InputSlot,
        Domain::Use,
    ];
    let shift = |r: &Ref| {
        if domains.contains(&r.domain) {
            Ref {
                domain: r.domain,
                position: r.position + 7,
            }
        } else {
            *r
        }
    };
    let bounds = [
        "node_start",
        "output_start",
        "slot_start",
        "use_start",
        "node_end",
        "output_end",
        "slot_end",
        "use_end",
    ];
    let mut shifted = (*product.document).clone();
    for record in &mut shifted.records {
        let header = record.kind == Record::Header;
        for field in &mut record.fields {
            let value = &mut field.value;
            if value.tag == Tag::Ref {
                value.r#ref = value.r#ref.as_ref().map(shift);
            } else if value.tag == Tag::Refs {
                value.refs = value.refs.iter().map(shift).collect();
            } else if header && bounds.iter().any(|key| field.key == *key) {
                value.integer = value.integer.map(|i| i + 7);
            }
        }
    }
    let shifted = evaluate(&shifted);
    assert_eq!(shifted.status, Pure::InvalidCount);
    assert_eq!(shifted.canonical_bytes, None);
}

/// The closed document shows the rows of a joined relation as one factor, at that relation's
/// output and under each read of it.
#[test]
fn test_a_joined_relation_is_one_factor_of_the_document() {
    let built = roots_of("grouped_join_chain");
    let product = product(&built);
    assert_eq!(evaluate(&product.document).status, Pure::Ok);
    let uses: Vec<_> = (product.document.records.iter())
        .filter(|record| record.kind == Record::GrainFactor)
        .map(|record| {
            ["kind", "use_kind"].map(|key| {
                (record.fields.iter())
                    .find(|field| field.key == *key)
                    .and_then(|field| field.value.enumeration.as_ref()?.as_str())
            })
        })
        .filter(|[kind, _]| *kind == Some("relation_domain"))
        .map(|[_, use_kind]| use_kind)
        .collect();
    assert!(uses.contains(&Some("direct")) && uses.contains(&Some("join")));
}

/// tests/test_ir_project_query_inspection.py::test_pure_evaluator_normalizes_malformed_documents_without_text_echo
#[test]
fn test_pure_evaluator_normalizes_malformed_documents_without_text_echo() {
    let built = roots_of("aggregate");
    let product = product(&built);
    let document = &*product.document;
    // type-enforced: `evaluate(object())` (the parameter is `&ProjectQueryBlockIRPureDocument`)
    // and `not hasattr(outcome, "message")` (the outcome has no message field).
    let mut unknown = document.clone();
    unknown.format_marker = "untrusted\ntext".into();
    let unknown = evaluate(&unknown);
    assert_eq!(unknown.status, Pure::UnknownFormat);
    assert_eq!(unknown.canonical_bytes, None);
    let mut missing = document.clone();
    missing.records.remove(0);
    let missing = evaluate(&missing);
    assert_eq!(
        (missing.status, missing.record_position),
        (Pure::InvalidHeader, Some(0))
    );
    let node = record(document, Record::Node);
    let dependency = record(document, Record::Dependency);
    let mut swapped = document.clone();
    swapped.records.swap(node, dependency);
    assert_eq!(evaluate(&swapped).status, Pure::InvalidSectionOrder);
    let algebra = record(document, Record::Algebra);
    let inputs = field(document, algebra, "inputs");
    let refs = document.records[algebra].fields[inputs].value.refs.clone();
    let malformed = evaluate(&replace_field(
        document,
        algebra,
        inputs,
        project_query_block_ir_pure_refs(refs[..1].to_vec()),
    ));
    assert_eq!(malformed.status, Pure::InvalidOperator);
    assert_eq!(malformed.canonical_bytes, None);
    let r#use = record(document, Record::Use);
    let output = field(document, r#use, "output");
    let dangling = project_query_block_ir_pure_ref(Ref {
        domain: Domain::OutputValue,
        position: 1_000_000,
    });
    assert_eq!(
        evaluate(&replace_field(document, r#use, output, dangling)).status,
        Pure::DanglingRef
    );
    // `refs="untrusted\ntext"`: a `Vec<Ref>` cannot hold a str, so the text goes into the REFS
    // value's text slot; the closed-value check refuses it at the same position.
    let mut invalid = document.records[algebra].fields[inputs].value.clone();
    invalid.text = Some("untrusted\ntext".into());
    let outcome = evaluate(&replace_field(document, algebra, inputs, invalid));
    assert_eq!(outcome.status, Pure::InvalidValue);
    assert_eq!(
        (outcome.record_position, outcome.field_position),
        (Some(algebra), Some(inputs))
    );
    assert_eq!(outcome.canonical_bytes, None);
}

/// tests/test_ir_project_query_inspection.py::test_float_equivalence_capability_admits_only_a_null_reason
#[test]
fn test_float_equivalence_capability_admits_only_a_null_reason() {
    for form in ["float_distinct", "float_intersect"] {
        let built = roots_of(form);
        let document = product(&built).document.clone();
        assert_eq!(evaluate(&document).status, Pure::Ok, "{form}");
        let positions: Vec<_> = (document.records.iter().enumerate())
            .filter(|(_, record)| record.kind == Record::TypeEquivalence)
            .map(|(position, _)| position)
            .collect();
        assert!(!positions.is_empty(), "{form}");
        for position in positions {
            let capability = field(&document, position, "capability");
            let value = &document.records[position].fields[capability].value;
            let text = value.text.as_ref().and_then(|t| t.as_str()).expect("text");
            assert_eq!(text.matches("\"reason\":null").count(), 1, "{text}");
            let forged = replace_field(
                &document,
                position,
                capability,
                project_query_block_ir_pure_text(
                    text.replace("\"reason\":null", "\"reason\":\"unsupported_type\"")
                        .as_str()
                        .into(),
                ),
            );
            let outcome = evaluate(&forged);
            assert_ne!(outcome.status, Pure::Ok, "{form}");
            assert_eq!(outcome.canonical_bytes, None);
        }
    }
}

/// tests/test_ir_project_query_inspection.py::test_primitive_aggregate_inspection_retains_each_composition_leaf
///
/// The Phase-62 document assertions read `_pietto_ir_query_inspection` /
/// `_pietto_ir_query_pure_boundary`, Python test helpers with no product code: not ported.
#[test]
fn test_primitive_aggregate_inspection_retains_each_composition_leaf() {
    for grouped in [false, true] {
        let mut source = String::from(
            "shape R:\n    id: Int\n    value: Int | None\n    other: Int | None\n\
             source rows: R = postgres.table(\"rows\")\nquery result:\n    from rows\n",
        );
        if grouped {
            source += "    group by id\n";
        }
        source += "    select:\n        total = coalesce(sum(value), 0)\n\
                   \x20       mixed = coalesce(max(other), 0) + coalesce(sum(value), 0)\n\
                   \x20       direct = count()\n";
        if grouped {
            source += "        fixed = 7\n";
        }
        let built = roots_main("primitive", &source);
        let verification = &built.completed.verification;
        let root = &verification.root;
        let facts = &root.facts;
        let positions: Vec<_> = facts
            .iter()
            .map(|f| f.identity.aggregate_result_position)
            .collect();
        assert_eq!(positions, [0, 1, 2, 3]);
        let ordinals: Vec<_> = facts.iter().map(|f| f.selected_output_ordinal).collect();
        assert_eq!(ordinals, [0, 1, 1, 2]);
        assert!(!Arc::ptr_eq(&facts[0].aggregate, &facts[2].aggregate));
        assert!(facts[1].aggregate_result == facts[2].aggregate_result);
        for fact in facts {
            assert!(fact.aggregate.item == fact.select_fact.item);
        }
        let homes: Vec<_> = root
            .home_localities
            .iter()
            .map(|l| l.fact.clone())
            .collect();
        assert!(same_objects(&homes, facts));
        assert_eq!(root.home_alignments.len(), 6);
        let identities: std::collections::BTreeSet<_> = (facts.iter())
            .map(|f| {
                (
                    f.identity.aggregate_node.position,
                    f.identity.aggregate_result_position,
                )
            })
            .collect();
        assert_eq!(identities.len(), 4);
        let forged = replace!(facts[0], aggregate = facts[2].aggregate.clone());
        assert_py_err!(forged.__post_init__(), ValueError, "exact context result");
        let unsafe_first = Arc::new(replace!(facts[0], aggregate = facts[2].aggregate.clone()));
        let mut reordered = facts.clone();
        reordered.swap(0, 1);
        for damaged in [
            std::iter::once(unsafe_first)
                .chain(facts[1..].iter().cloned())
                .collect::<Vec<_>>(),
            facts[..facts.len() - 1].to_vec(),
            reordered,
        ] {
            let forged = Arc::new(replace!(root, facts = damaged));
            assert!(
                !verify_project_phase62(&built.ast, &forged).verified(),
                "grouped={grouped}"
            );
        }
    }
}
