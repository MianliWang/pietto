use std::sync::Arc;

use pietto_capability::_project::extension_catalog_inspection::{
    ExtensionCatalogInspectionFactSet, build_extension_catalog_inspection,
};
use pietto_explain::_project_explain::compatibility_matrix_projection::_project_empty_requirement_target_matrix;
use pietto_explain::_project_explain::extension_catalog_evidence_projection::*;
use pietto_semantic::semantic::extension_catalog::ExtensionCatalogUnmodeledReason;

use crate::forge::{assert_py_err, reversed, temp_dir, with_entry};
use crate::forge_l5fp_pkg1::catalog;
use crate::forge_l5fp_pkg1::common::{exact_fields, pairs, vocab};
use crate::forge_l5fp_pkg1::explain::{
    authorities, direct_catalog, extension_key, int_key, provider_context, requirements,
    selected_context,
};

/// tests/test_project_explain_extension_evidence.py::test_exact_vocabularies_model_fields_and_private_surface
///
/// Type-enforced (Q1): frozen assignment, `__slots__`, keyword-only construction and
/// `replace(reference, name=1)` (`String`); the private surface is the `_project_explain` path.
#[test]
fn test_exact_vocabularies_model_fields_and_private_surface() {
    macro_rules! assert_vocab {
        ($($enumeration:ident: [$(($name:literal, $value:literal)),+ $(,)?]),+ $(,)?) => {$(
            assert_eq!(
                pairs(&vocab($enumeration::ALL, $enumeration::value)),
                [$(($name, $value)),+],
                stringify!($enumeration)
            );
        )+};
    }
    assert_vocab!(
        ProjectExplainCatalogTypeReferenceKind: [
            ("PIETTO_LOGICAL", "pietto_logical"),
            ("POSTGRES_BUILTIN", "postgres_builtin"),
            ("EXTENSION_NATIVE", "extension_native"),
        ],
        ProjectExplainCatalogEntryFamily: [
            ("NATIVE_TYPE", "native_type"),
            ("SCALAR_FUNCTION", "scalar_function"),
            ("AGGREGATE", "aggregate"),
            ("OPERATOR", "operator"),
            ("CAST", "cast"),
        ],
        ProjectExplainPostgreSQLOperatorArity: [("UNARY", "unary"), ("BINARY", "binary")],
        ProjectExplainCatalogSelectionOutcome: [
            ("UNDECLARED", "undeclared"),
            ("SELECTED", "selected"),
            ("AMBIGUOUS", "ambiguous"),
            ("CONFLICT", "conflict"),
        ],
        ProjectExplainCatalogAvailabilityOwnerKind: [
            ("COMPILER", "compiler"),
            ("PROJECT", "project"),
        ],
        ProjectExplainCatalogMatchability: [
            ("EXACT_MATCHABLE", "exact_matchable"),
            ("CATALOGED_UNMODELED", "cataloged_unmodeled"),
        ],
        ProjectExplainCatalogExposure: [
            ("DIRECT_SQL_SURFACE", "direct_sql_surface"),
            ("IMPLEMENTATION_SUPPORT", "implementation_support"),
            ("UNCLASSIFIED", "unclassified"),
        ],
        ProjectExplainCatalogExactGroupState: [
            ("UNIQUE", "unique"),
            ("CONSISTENT_DUPLICATE", "consistent_duplicate"),
            ("EVIDENCE_CONFLICT", "evidence_conflict"),
        ],
        ProjectExplainCatalogCompletenessState: [
            ("COMPLETE", "complete"),
            ("INCOMPLETE", "incomplete"),
            ("CONFLICT", "conflict"),
        ],
        ProjectExplainCatalogCompletenessClaimKind: [
            ("COMPLETE", "complete"),
            ("INCOMPLETE", "incomplete"),
        ],
    );
    assert_eq!(
        vocab(
            ProjectExplainCatalogUnmodeledReason::ALL,
            ProjectExplainCatalogUnmodeledReason::value
        ),
        vocab(
            ExtensionCatalogUnmodeledReason::ALL,
            ExtensionCatalogUnmodeledReason::value
        )
    );
    exact_fields!(
        ProjectExplainExtensionCatalogReference {
            namespace,
            name,
            release
        },
        ProjectExplainExtensionCatalogTarget {
            database_family,
            database_release,
            extension_identity,
            extension_release,
        },
        ProjectExplainExtensionCatalogSourceOccurrence {
            position,
            source_authority,
            source_revision,
            source_locator,
            curation,
        },
        ProjectExplainExtensionCatalogSummary {
            position,
            reference,
            target,
            content_sha256,
            canonical_byte_length,
            source_occurrences,
        },
        ProjectExplainExtensionCatalogTypeReference {
            kind,
            logical_name,
            logical_kind,
            physical_name,
            extension_identity,
        },
        ProjectExplainExtensionCatalogCallableIdentity {
            sql_name,
            input_types
        },
        ProjectExplainExtensionCatalogOperatorIdentity {
            operator_name,
            arity,
            operand_types,
        },
        ProjectExplainExtensionCatalogCastIdentity {
            source_type,
            target_type
        },
        ProjectExplainExtensionCatalogSelector { family, identity },
        ProjectExplainExtensionCatalogAvailabilityDeclaration {
            position,
            owner_kind,
            project_path,
            catalog_position,
            reference,
            target,
            content_sha256,
        },
        ProjectExplainExtensionCatalogSelectionCandidate {
            catalog_position,
            reference,
            target,
            content_sha256,
            declaration_positions,
        },
        ProjectExplainExtensionCatalogSelection {
            requested_target,
            active_project_path,
            outcome,
            evidence_posture,
            availability,
            applicable_declaration_positions,
            excluded_project_declaration_positions,
            target_declaration_positions,
            candidates,
            selected_catalog_position,
        },
        ProjectExplainExtensionCatalogEntryEvidence {
            entry_position,
            entry_family,
            matchability,
            exposure,
            unmodeled_reasons,
            source_positions,
        },
        ProjectExplainExtensionCatalogExactGroupEvidence {
            position,
            state,
            entries
        },
        ProjectExplainExtensionCatalogCompletenessClaim {
            position,
            kind,
            source_positions,
        },
        ProjectExplainExtensionCatalogCompletenessEvidence {
            position,
            state,
            claims
        },
        ProjectExplainExtensionRequirementEvidence {
            requirement_position,
            selector,
            bridged_database_family,
            selection,
            selected_catalog_position,
            exact_group,
            unmodeled_blockers,
            completeness,
        },
        ProjectExplainExtensionCatalogContextEvidence {
            package_position,
            target_position,
            collection,
            catalogs,
            requirements,
        },
        ProjectExplainExtensionCatalogEvidenceProjection { contexts },
    );
    ProjectExplainExtensionCatalogReference {
        namespace: "example".to_owned(),
        name: "catalog".to_owned(),
        release: "1".to_owned(),
    }
    .__post_init__()
    .unwrap();
}

/// tests/test_project_explain_extension_evidence.py::test_blocked_nonextension_and_empty_denominators_emit_no_contexts
#[test]
fn test_blocked_nonextension_and_empty_denominators_emit_no_contexts() {
    let root = temp_dir("evidence-empty");
    let selected = selected_context("blocked");
    let blocked = authorities(
        &root.join("blocked"),
        &[Some(Arc::clone(&selected))],
        &selected.selectors.requirements,
        &[0],
    );
    let none = vec![None; blocked.slots.len()];
    assert!(blocked.evidence(&none).unwrap().contexts.is_empty());

    let nonextension = authorities(
        &root.join("nonextension"),
        &[None],
        &requirements("consumer", "nonextension", &[int_key()]),
        &[],
    );
    assert!(
        nonextension
            .evidence(&nonextension.slots)
            .unwrap()
            .contexts
            .is_empty()
    );
    let empty_matrix = _project_empty_requirement_target_matrix(&nonextension.package).unwrap();
    let evidence = _project_extension_catalog_evidence(
        &nonextension.package,
        &empty_matrix,
        &nonextension.package_facts,
        &nonextension.capability_facts,
        &[],
    );
    assert!(evidence.unwrap().contexts.is_empty());
}

/// tests/test_project_explain_extension_evidence.py::test_slot_count_order_foreign_projection_and_grafts_fail_closed
///
/// The last case builds `ExtensionCatalogInspectionFactSet(inspection=<field copy>, ...)`, which
/// Python refuses in the fact set's `__post_init__` (added to the Rust type, INDEX Q3).
#[test]
fn test_slot_count_order_foreign_projection_and_grafts_fail_closed() {
    let root = temp_dir("evidence-slots");
    let context = selected_context("graft");
    let authority = authorities(
        &root,
        &[Some(Arc::clone(&context))],
        &context.selectors.requirements,
        &[],
    );
    let slots = &authority.slots;
    assert_py_err!(
        authority.evidence(&slots[..slots.len() - 1]),
        ValueError,
        "slot"
    );

    let selected_catalog = direct_catalog();
    let reordered_requirements =
        requirements("consumer", "reordered", &[extension_key("reordered")]);
    let scope = Arc::clone(&selected_catalog.exact_entry_groups[0].scope);
    let reordered_contexts = [
        Some(provider_context(
            &reordered_requirements,
            &[(0, Arc::clone(&scope), catalog::selection(&selected_catalog))],
        )),
        Some(provider_context(
            &reordered_requirements,
            &[(0, scope, catalog::undeclared_selection())],
        )),
    ];
    let reordered = authorities(
        &root.join("reordered"),
        &reordered_contexts,
        &reordered_requirements,
        &[],
    );
    assert_py_err!(
        reordered.evidence(&reversed(&reordered.slots)),
        ValueError,
        "grafted catalog inspection authority"
    );

    let foreign_context = selected_context("foreign-context");
    let foreign_facts = build_extension_catalog_inspection(&foreign_context).unwrap();
    assert_py_err!(
        authority.evidence(&with_entry(slots, 0, |_| Some(Arc::clone(&foreign_facts)))),
        ValueError,
        "grafted catalog inspection authority"
    );
    let foreign_authority = authorities(
        &root.join("foreign-projection"),
        &[Some(Arc::clone(&foreign_context))],
        &foreign_context.selectors.requirements,
        &[],
    );
    assert_py_err!(
        _project_extension_catalog_evidence(
            &foreign_authority.package,
            &authority.matrix,
            &authority.package_facts,
            &authority.capability_facts,
            slots,
        ),
        ValueError,
        "same exact Slice 3"
    );

    let facts = slots[0].as_ref().expect("a checked slot");
    let copied = ExtensionCatalogInspectionFactSet {
        inspection: Arc::new((*facts.inspection).clone()),
        canonical_bytes: Arc::clone(&facts.canonical_bytes),
        authority: Arc::clone(&facts.authority),
    };
    assert_py_err!(copied.__post_init__(), ValueError, "grafted projection");
}
