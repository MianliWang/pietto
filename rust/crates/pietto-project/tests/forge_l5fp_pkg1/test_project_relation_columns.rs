use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_project::_project_explain::relation_columns::{
    _Unavailable, _column, _relations, build_project_relation_columns,
};
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectRowField, ProjectSymbol, ProjectSymbolKind,
};
use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as Entry;
use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
use pyvalue::PyStr;

use crate::forge::Project;

const CONFIG: &str =
    "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\", \"models/*.pietto\"]\n";
const FLAT: &str = "enum Status:\n    open\n    closed\nshape Order:\n    id: Int\n    total: Int\n    note: Text | None\n    status: Status\nsource orders: Order = postgres.table(\"orders\")\n\nquery flat:\n    from orders\n    where total > 1\n    select:\n        id\n        note\n        t = total + 1\n        nt = note\n        status\n\ntable recent:\n    from orders\n    select:\n        id\n        status\n";
const UNAVAILABLE: &str = "Project relation columns are unavailable.";

fn flat(extra: &str) -> Project {
    Project::new(
        "rc",
        &[
            ("pietto.toml", CONFIG),
            ("main.pietto", &format!("{FLAT}{extra}")),
        ],
    )
}

/// tests/test_project_relation_columns.py::test_a_completion_that_raises_is_reported_without_relations
///
/// A completion that raises `ValueError` or `TypeError` (a panic in the port; Python's
/// `monkeypatch.setattr(..., raising)`) is exit 2 with the one project_resource error and no
/// diagnostics or relations, not a panic; the unforged project lists its relations.
#[test]
fn test_a_completion_that_raises_is_reported_without_relations() {
    use pietto_project_core::_project::forge_hooks::patch;
    let raisers: [fn(); 2] = [
        || panic!("ValueError: forged"),
        || panic!("TypeError: forged"),
    ];
    for raising in raisers {
        let _patched = patch(
            "project_completed_semantics.build_project_completed_semantic_result",
            raising,
        );
        let result = build_project_relation_columns(flat("").path(), &[]);
        assert_eq!(result.exit_code, 2);
        assert!(result.diagnostics.is_empty() && result.relations.is_none());
        let errors: Vec<_> = (result.cli_errors.iter())
            .map(|e| e.message.as_str())
            .collect();
        assert_eq!(errors, [UNAVAILABLE]);
    }
    let result = build_project_relation_columns(flat("").path(), &[]);
    assert_eq!(result.exit_code, 0);
    assert!(result.cli_errors.is_empty() && result.relations.is_some());
}

/// Native, a case that fuzzing found: an aggregate over a scalar function of a predicate
/// that reads an unknown relation reports that relation (PIE-S2301, exit 1) and the argument
/// that `count` does not take, as a single file does; 0.2.3 raised `ValueError` in the
/// completion.
#[test]
fn an_aggregate_over_a_predicate_of_an_unknown_relation_reports_it() {
    let project = Project::new(
        "rc",
        &[
            ("pietto.toml", CONFIG),
            (
                "main.pietto",
                "shape Row:\n    id: Int\n\nsource rows: Row = postgres.table(\"t\")\n\nquery result:\n    from rows\n    select:\n        l = count(lower(any(None for candidate in others)))\n",
            ),
        ],
    );
    let result = build_project_relation_columns(project.path(), &[]);
    assert_eq!(result.exit_code, 1);
    assert!(result.cli_errors.is_empty() && result.relations.is_none());
    let found: Vec<_> = (result.diagnostics.iter())
        .map(|d| {
            (
                d.code.as_str(),
                d.message.as_str(),
                d.location.line,
                d.location.column,
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("PIE-S2301", Some("Unknown relation: others"), 9, 25),
            (
                "PIE-S2315",
                Some(
                    "Aggregate function count takes a field, fields and constants joined by `+`, `-`, \
                     `*`, `%`, `and` and `or`, `lower(...)`, `trim(...)` or `len(...)` of these, or a \
                     conditional of these; the argument has no type, and no count of it exists yet"
                ),
                9,
                13
            ),
        ]
    );
}

/// tests/test_project_relation_columns.py::test_an_enum_whose_declaring_module_is_not_proven_is_unavailable
///
/// The same four forged symbols of the `status` field fed to `_column`; the document-level
/// mapping of `_Unavailable` (exit 2, the one project_resource error, no relations) is read on
/// the untyped `None` column, which reaches the same `Err(_Unavailable)` arm without a forgery.
#[test]
fn test_an_enum_whose_declaring_module_is_not_proven_is_unavailable() {
    let (stages, completed) = flat("").completed();
    let relations = _relations(&stages.ast, &completed, None).expect("relations");
    // The first enum column `_relations` meets is `flat.status`: the column Python refuses.
    let first_enum = (relations.iter())
        .flat_map(|relation| &relation.columns)
        .find(|column| column.kind == "enum")
        .expect("an enum column");
    assert_eq!(first_enum.name, "status");
    // The `status` field as `_relations` hands it to `_column` (the first entry is `flat`).
    let field: Arc<ProjectRowField> = match &completed.effective_outputs.entries[0] {
        Entry::ProjectExistingEffectiveOutput(entry) => match &entry.output.row_shape {
            Shape::ProjectIRRowShape(shape) => shape
                .fields
                .iter()
                .map(|item| Arc::clone(&item.evidence))
                .collect(),
            Shape::ProjectIRStageRowShape(shape) => shape
                .fields
                .iter()
                .map(|item| Arc::clone(&item.evidence))
                .collect(),
        },
        Entry::ProjectCompletedEffectiveOutput(entry) => {
            entry.schema.fields.values().cloned().collect::<Vec<_>>()
        }
        _ => panic!("flat's entry has a schema"),
    }
    .into_iter()
    .find(|field| field.name == "status")
    .expect("the status field");
    let paths: BTreeSet<&PyStr> = (completed.semantic_result.modules.iter())
        .map(|module| &module.path)
        .collect();
    let proven = _column(&field, &paths, true).expect("the unforged column");
    assert_eq!(proven.type_module, Some(PyStr::from("main.pietto")));
    let resolved = &field.resolved_type;
    let symbol = resolved.symbol.as_deref().expect("a symbol");
    let forged = |symbol: Option<ProjectSymbol>| {
        let resolved_type = ProjectResolvedType {
            symbol: symbol.map(Arc::new),
            ..(**resolved).clone()
        };
        resolved_type
            .__post_init__()
            .expect("a valid resolved type");
        ProjectRowField {
            resolved_type: Arc::new(resolved_type),
            ..(*field).clone()
        }
    };
    for (case, symbol) in [
        ("no_symbol", None),
        (
            "other_module",
            Some(ProjectSymbol {
                path: PyStr::from("other.pietto"),
                ..symbol.clone()
            }),
        ),
        (
            "other_kind",
            Some(ProjectSymbol {
                kind: ProjectSymbolKind::Shape,
                ..symbol.clone()
            }),
        ),
        (
            "other_name",
            Some(ProjectSymbol {
                name: "Other".to_owned(),
                ..symbol.clone()
            }),
        ),
    ] {
        assert!(
            matches!(_column(&forged(symbol), &paths, true), Err(_Unavailable)),
            "{case}"
        );
    }
    // No declaration stands behind an output that is None in every row.
    let listed = build_project_relation_columns(flat("        nothing = None\n").path(), &[]);
    assert_eq!(listed.exit_code, 0);
    let relations = listed.relations.as_ref().expect("the relations");
    let table = relations.last().expect("the table");
    let nothing = table.columns.last().expect("a column");
    assert_eq!(
        (nothing.kind.as_str(), nothing.type_name.as_deref()),
        ("unknown", Some("None"))
    );
}
