//! `tests/test_semantic_let_scopes.py` (base `c32efdd`): `environments` is
//! `_pietto_ir_join_differential._build` of `PRIMARY_MAIN_SOURCE + LET_SOURCE` with its
//! disconnected module (`fixtures/forge/let_scopes`).

use std::sync::Arc;

use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_scalar_namespaces::{
    ProjectConcreteJoinedLetNamespaces, ProjectJoinedLetNamespaceResult, ProjectJoinedLetValue,
};
use pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;

use crate::assert_py_err;
use crate::forge::{Ast, completed, fixture, py_check, reversed};

/// The `environments` fixture's build.
fn environments() -> (Ast, Arc<ProjectConcreteCompletedSemanticResult>) {
    let files = fixture("let_scopes");
    let files: Vec<_> = (files.iter())
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    completed("let_scopes", &files)
}

/// `_analyze(environments, name)` (`_joined_namespaces`): the one readiness of `name`.
fn analyze(
    completed: &ProjectConcreteCompletedSemanticResult,
    name: &str,
) -> ProjectJoinedLetNamespaceResult {
    let matches: Vec<_> = (completed.effective_outputs.current_readiness.iter())
        .map(|readiness| match readiness {
            Readiness::ProjectConcreteJoinedRowSemantics(r) => {
                ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(
                    r.namespaces.clone(),
                )
            }
            Readiness::ProjectNonConcreteJoinedRowSemantics(r) => r.namespaces.clone(),
        })
        .filter(|namespaces| {
            let environment = match namespaces {
                ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(n) => {
                    &n.binding_environment
                }
                ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(n) => {
                    &n.binding_environment
                }
            };
            environment.ledger.owner.identity.declared_name == name
        })
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

fn concrete(result: ProjectJoinedLetNamespaceResult) -> Arc<ProjectConcreteJoinedLetNamespaces> {
    match result {
        ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(n) => n,
        _ => panic!("not concrete"),
    }
}

/// The binding names of `values`.
fn names(ast: &Ast, values: &[Arc<ProjectJoinedLetValue>]) -> Vec<String> {
    (values.iter())
        .map(|value| ast.get(value.occurrence.binding).name.to_string())
        .collect()
}

/// tests/test_semantic_let_scopes.py::test_namespace_chain_retains_exact_root_occurrences_and_prefixes
///
/// The `FrozenInstanceError` row is type-enforced: `Arc<ProjectJoinedScalarNamespace>` (no
/// `&mut` to a shared namespace exists). The scalar-reference leaf assertions read
/// `scalar_field_reference_leaves` and stay with the leaf owner's tests; the rest is ported.
#[test]
fn test_namespace_chain_retains_exact_root_occurrences_and_prefixes() {
    let (ast, completed) = environments();
    let result = concrete(analyze(&completed, "let_chain_join"));
    let environment = &result.binding_environment;
    let input = &result.post_join_input;
    assert!(Arc::ptr_eq(&input.binding_environment, environment));
    assert!(input.let_values.is_empty());
    for (ordinal, occurrence) in result.occurrences.iter().enumerate() {
        assert!(Arc::ptr_eq(&occurrence.owner, &environment.ledger.owner));
        assert_eq!(occurrence.source_ordinal, ordinal as i64);
    }
    let prefixes: Vec<_> = (result.binding_namespaces.iter())
        .map(|namespace| names(&ast, &namespace.let_values))
        .collect();
    assert_eq!(
        prefixes,
        [vec![], vec!["subtotal"], vec!["subtotal", "doubled"]]
    );
    assert_eq!(
        names(&ast, &result.values),
        ["subtotal", "doubled", "maybe_customer"]
    );
    assert!(pietto_qbir::py::same_objects(
        &result.post_let.let_values,
        &result.values
    ));
    for (position, value) in result.values.iter().enumerate() {
        assert!(Arc::ptr_eq(
            &value.namespace,
            &result.binding_namespaces[position]
        ));
    }
    let no_let = concrete(analyze(&completed, "no_let_join"));
    assert!(no_let.occurrences.is_empty());
    assert!(no_let.binding_namespaces.is_empty());
    assert!(no_let.post_let.let_values.is_empty());
}

/// tests/test_semantic_let_scopes.py::test_retained_let_resolutions_are_complete_and_validation_does_not_resolve
///
/// The forbid half (`resolve_project_joined_namespace_reference` and `infer_row_expression`
/// patched to raise) is static here: `ProjectJoinedLetValue::new` and
/// `_require_expression_resolution_coverage` call neither (only the builder,
/// `analyze_project_joined_namespace_expression`, resolves).
#[test]
fn test_retained_let_resolutions_are_complete_and_validation_does_not_resolve() {
    let (ast, completed) = environments();
    let result = concrete(analyze(&completed, "let_chain_join"));
    let value = &result.values[1];
    assert_eq!(value.resolutions.len(), 2);
    let rebuild = |resolutions| {
        py_check(|| {
            ProjectJoinedLetValue::new(
                &ast,
                value.occurrence.clone(),
                value.namespace.clone(),
                value.value_type.clone(),
                value.value_types.clone(),
                resolutions,
                value.diagnostics.clone(),
                value.existence_values.clone(),
                value.predicate_expression.clone(),
            );
        })
    };
    rebuild(value.resolutions.clone()).expect("replace(value)");
    let first = value.resolutions[0].clone();
    for resolutions in [
        vec![],
        value.resolutions[..1].to_vec(),
        reversed(&value.resolutions),
        vec![first.clone(), first],
        result.values[0].resolutions.clone(),
    ] {
        assert_py_err!(rebuild(resolutions), ValueError);
    }
}

// tests/test_semantic_let_scopes.py::test_semantic_model_let_scope_mappings_are_read_only:
// type-enforced, `SemanticModel::let_scopes` and `LetScopeSemanticInfo::value_types` are
// owned maps behind a shared `&SemanticResult` (no `MappingProxyType` to write through).
