//! `tests/test_ir_project_integrity_oracle.py` (base `c32efdd`): `_fresh`/`built` are
//! `_pietto_project_aggregate._build` of its `_source()` (`fixtures/forge/aggregate`).

use std::sync::Arc;

use pietto_project_core::_project::project_phase62_verification::{
    build_project_phase62_analysis_bundle, verify_project_phase62,
};
use pietto_qbir::_project::project_query_block_ir_inspection::build_project_query_block_ir_inspection;
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockAnalysisBundle, build_project_query_block_ir_analysis_bundle,
};

use crate::forge::roots_of;
use crate::{assert_py_err, replace};

/// tests/test_ir_project_integrity_oracle.py::test_verified_bundle_freshly_covers_base_and_current_analyses
#[test]
fn test_verified_bundle_freshly_covers_base_and_current_analyses() {
    let built = roots_of("aggregate");
    let bundle = built.bundle();
    let root = &built.completed.verification.root;
    let base = build_project_phase62_analysis_bundle(&verify_project_phase62(&built.ast, root));
    let structural = &root.evaluation.project_plan.structural_stage;
    // The JOIN regions allocate nothing: the combined graph is the base plan's.
    assert_eq!(base.combined_reverse_uses.len(), structural.outputs.len());
    assert_eq!(
        base.combined_topological_order.len(),
        structural.nodes.len()
    );
    assert!(pietto_qbir::py::same_objects(
        &base.multifact_alignments.alignments,
        &root.home_alignments
    ));
    assert_eq!(base.fact_localities.len(), root.facts.len());
    assert_eq!(root.home_localities.len(), root.facts.len());
    for (position, entry) in base.fact_localities.iter().enumerate() {
        assert_eq!(entry.localities.len(), 1);
        assert!(Arc::ptr_eq(
            &entry.localities[0],
            &root.home_localities[position]
        ));
    }
    let product = build_project_query_block_ir_inspection(&bundle, &built.ast).expect("product");
    let observed = &product.inspection;
    let nulled = (observed.query_block_row_fields.iter())
        .find(|field| !field.nulling_joins.is_empty())
        .expect("a nulled field");
    let stale = Arc::new(replace!(nulled, nulling_joins = Vec::new()));
    let mut sections = observed.sections.clone();
    sections.query_block_row_fields =
        crate::forge::substituted(&observed.query_block_row_fields, nulled, &stale);
    assert_py_err!(
        replace!(observed, sections = sections).__post_init__(),
        ValueError,
        "query_block_row_fields"
    );
    let result = built.verify(&bundle.root());
    let first = build_project_query_block_ir_analysis_bundle(&result).expect("first");
    let second = build_project_query_block_ir_analysis_bundle(&result).expect("second");
    assert!(!first.combined_reverse_uses.is_empty());
    assert!(!first.combined_topological_order.is_empty());
    assert!(!Arc::ptr_eq(
        &first.combined_reverse_uses[0],
        &second.combined_reverse_uses[0]
    ));
    let forged = ProjectIRQueryBlockAnalysisBundle {
        verification: result.clone(),
        combined_reverse_uses: vec![],
        combined_topological_order: first.combined_topological_order.clone(),
        combined_reachability: first.combined_reachability.clone(),
    };
    assert_py_err!(forged.__post_init__(), ValueError, "fresh graph products");
}

/// tests/test_ir_project_integrity_oracle.py::test_base_fact_catalog_corruptions_are_independent
#[test]
fn test_base_fact_catalog_corruptions_are_independent() {
    use pietto_project_core::_project::project_phase62_verification::ProjectPhase62VerificationIssueKind as Phase62;
    let built = roots_of("aggregate");
    let root = &built.completed.verification.root;
    assert!(!root.facts.is_empty());
    for mutation in ["removed", "duplicated", "index"] {
        let forged = match mutation {
            "removed" => replace!(root, facts = crate::forge::drop_last(&root.facts)),
            "duplicated" => {
                let mut facts = root.facts.clone();
                facts.push(root.facts[0].clone());
                replace!(root, facts = facts)
            }
            _ => replace!(root, facts_by_context = Default::default()),
        };
        let result = verify_project_phase62(&built.ast, &Arc::new(forged));
        let kinds: Vec<_> = result.issues.iter().map(|issue| issue.kind).collect();
        assert!(
            kinds.contains(&Phase62::MultifactCatalog),
            "{mutation}: {kinds:?}"
        );
    }
}

/// tests/test_ir_project_integrity_oracle.py::test_combined_cycle_is_invalid_and_invalid_result_cannot_form_bundle
///
/// The cycle itself (`object.__setattr__(first.input_uses[0], "output", ...)` on a JOIN use the
/// snapshot shares with the completed result) is class I (type-enforced: `Arc<T>`); the refusal
/// to bundle an INVALID result is ported.
#[test]
fn test_combined_cycle_is_invalid_and_invalid_result_cannot_form_bundle() {
    use pietto_qbir::_project::project_query_block_ir_verification::{
        ProjectIRQueryBlockVerificationIssue, ProjectIRQueryBlockVerificationIssueKind as Kind,
        ProjectIRQueryBlockVerificationStatus as Status,
    };
    let built = roots_of("aggregate");
    let result = built.verify(&built.snapshot);
    let invalid = Arc::new(replace!(
        result,
        status = Status::Invalid,
        issues = vec![Arc::new(ProjectIRQueryBlockVerificationIssue {
            kind: Kind::CombinedActualUseCycle,
            coordinate: None,
        })]
    ));
    assert!(!invalid.verified());
    assert_py_err!(
        build_project_query_block_ir_analysis_bundle(&invalid),
        ValueError,
        "Only VERIFIED"
    );
}

#[test]
fn verification_issues_follow_one_pass_in_declaration_order() {
    use pietto_qbir::_project::project_query_block_ir_verification::{
        ProjectIRQueryBlockVerificationIssue as Issue,
        ProjectIRQueryBlockVerificationIssueKind::{Allocation, RootContinuity},
        ProjectIRQueryBlockVerificationStatus as Status,
    };
    let built = roots_of("aggregate");
    let result = built.verify(&built.snapshot);
    let issue = |kind| {
        Arc::new(Issue {
            kind,
            coordinate: None,
        })
    };
    let check = |first, second| {
        replace!(
            result,
            status = Status::Invalid,
            issues = vec![issue(first), issue(second)]
        )
        .__post_init__()
    };
    assert!(check(RootContinuity, Allocation).is_ok());
    for (first, second) in [(Allocation, RootContinuity), (Allocation, Allocation)] {
        assert_py_err!(check(first, second), ValueError, "one fixed ordered pass");
    }
}
