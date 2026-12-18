//! `tests/test_semantic_join_properties.py`: the current JOIN property bridge and joined field
//! semantics (`project_joined_row_semantics`) refuse foreign roots and field grafts, and a
//! layered JOIN DAG completes with its exact grain sizes.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};
use pietto_project_core::_project::project_joined_row_semantics::{
    ProjectConcreteJoinedRowSemantics, ProjectJoinedRowFieldSemantics,
    ProjectJoinedRowPropertyBridge, build_project_joined_row_semantics,
};
use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult;
use pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;

use crate::forge::{Project, py_panic};

/// `PRIMARY_MAIN_SOURCE + BRIDGE_SOURCE` (`_pietto_ir_join_differential`, this file).
const MAIN: &str = include_str!("data/join_properties_main.pietto");
/// `_pietto_ir_join_differential.DISCONNECTED_SOURCE`.
const DISCONNECTED: &str = include_str!("data/join_differential_disconnected.pietto");

/// `_build(root, source, reverse_creation=False)`'s completed result, parsed into `ast`.
fn completed_in(
    ast: &mut Ast,
    name: &str,
    files: &[(&str, &str)],
) -> Arc<ProjectConcreteCompletedSemanticResult> {
    let parsed = Project::new(name, files).parse_into(ast);
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(ast, &semantic).expect("complete project")
    else {
        panic!("not concrete")
    };
    completed
}

fn differential(ast: &mut Ast, name: &str) -> Arc<ProjectConcreteCompletedSemanticResult> {
    completed_in(
        ast,
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", MAIN),
            ("z_disconnected.pietto", DISCONNECTED),
        ],
    )
}

/// `_concrete(built, name)`: the concrete joined row semantics of relation `name`.
fn concrete(
    completed: &ProjectConcreteCompletedSemanticResult,
    name: &str,
) -> Arc<ProjectConcreteJoinedRowSemantics> {
    let outputs = &completed.roots.effective_outputs;
    let matches: Vec<_> = (outputs.current_regions.iter())
        .zip(&outputs.current_readiness)
        .filter(|(region, _)| region.ledger.owner.identity.declared_name == name)
        .map(|(_, result)| match result {
            Readiness::ProjectConcreteJoinedRowSemantics(result) => Arc::clone(result),
            _ => panic!("{name} is not concrete"),
        })
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    Arc::clone(&matches[0])
}

/// `replace(field, ...)`: `ProjectJoinedRowFieldSemantics::new` over the ten init fields.
fn field_with(
    field: &ProjectJoinedRowFieldSemantics,
    input_field: Option<&Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>>,
    property_field: Option<&Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>>,
) -> Result<ProjectJoinedRowFieldSemantics, pyvalue::PyError> {
    py_panic(|| {
        ProjectJoinedRowFieldSemantics::new(
            Arc::clone(&field.scalar_field),
            Arc::clone(&field.joined_field),
            Arc::clone(property_field.unwrap_or(&field.property_field)),
            Arc::clone(&field.input_properties),
            Arc::clone(input_field.unwrap_or(&field.input_field)),
            Arc::clone(&field.canonical_field),
            field.lineage.clone(),
            field.current_input.clone(),
            field.source_origin.clone(),
            field.output_attribution.clone(),
        )
    })
}

/// tests/test_semantic_join_properties.py::test_current_properties_reject_foreign_roots_and_field_grafts
#[test]
fn test_current_properties_reject_foreign_roots_and_field_grafts() {
    let mut ast = Ast::new();
    let built = differential(&mut ast, "join_properties_local");
    let foreign = differential(&mut ast, "join_properties_foreign");
    let other = concrete(&foreign, "let_attached_join");
    let local = concrete(&built, "let_attached_join");
    // The unchanged rebuilds are valid.
    py_panic(|| {
        ProjectJoinedRowPropertyBridge::new(
            Arc::clone(&local.property_bridge.row_source),
            Arc::clone(&local.property_bridge.multifact_region),
        )
    })
    .expect("a valid bridge");
    field_with(&local.fields[0], None, None).expect("a valid field");
    assert_py_err!(
        py_panic(|| ProjectJoinedRowPropertyBridge::new(
            Arc::clone(&local.property_bridge.row_source),
            Arc::clone(&other.property_bridge.multifact_region),
        )),
        ValueError,
        "exact"
    );
    assert_py_err!(
        field_with(&local.fields[0], Some(&other.fields[0].input_field), None),
        ValueError,
        "exact"
    );
    let last = local.fields.last().expect("a field");
    assert_py_err!(
        field_with(&local.fields[0], None, Some(&last.property_field)),
        ValueError,
        "exact"
    );
    assert_py_err!(
        py_panic(|| build_project_joined_row_semantics(
            &ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(Arc::clone(
                &local.namespaces
            )),
            &other.attribution,
        )),
        ValueError,
        "same project semantic root"
    );
}

/// tests/test_semantic_join_properties.py::test_a_layered_join_dag_matches_grain_factors_without_a_quadratic_scan
///
/// Inject (counter): Python counts `project_ir_joins._is_join_factor` calls (at most
/// `4 * depth * sum(sizes)`, against 2,630,440 for the quadratic scan). That count is a Python
/// performance law with no Rust seam (ruling D-l5fx-pcore-2 (a): `retired: Python performance
/// law, public half ported`). The public half: the project completes with no diagnostic and
/// every layer's active grain has the 0.2.3 oracle's size
/// (`stage2/prep/l5fp-pcore3/join_dag_oracle.py`: Fibonacci 2..377).
#[test]
fn test_a_layered_join_dag_matches_grain_factors_without_a_quadratic_scan() {
    let depth = 12;
    let mut source = "shape Item:\n    id: Int\n    price: Int\n\nsource items: Item = postgres.table(\"items\")\n\ntable q0:\n    from items\n    select:\n        id\n        price\n".to_owned();
    for i in 1..=depth {
        let below = if i >= 2 { i - 2 } else { 0 };
        source += &format!(
            "\ntable q{i}:\n    from q{}\n    let z = q{below}\n    inner join z on z.id == q{}.id\n    select:\n        id = q{}.id\n        price = q{}.price\n",
            i - 1,
            i - 1,
            i - 1,
            i - 1
        );
    }
    let mut ast = Ast::new();
    let completed = completed_in(
        &mut ast,
        "join_dag",
        &[
            (
                "pietto.toml",
                "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", &source),
        ],
    );
    assert!(completed.ok && completed.diagnostics.is_empty());
    let sizes: Vec<usize> = (1..=depth)
        .map(|layer| {
            concrete(&completed, &format!("q{layer}"))
                .property_bridge
                .grain()
                .active
                .len()
        })
        .collect();
    assert_eq!(sizes, [2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 377]);
}
