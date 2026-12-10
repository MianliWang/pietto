//! `tests/test_parser_import_export_contextual_grammar_ast.py` (base `c32efdd`): the semantic half.

use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::SemanticResult;

const BASE_PROGRAM: &str = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"public.rows\")\n\
                            query selected:\n    from rows\n    select:\n        id\n";
const MODULE_SUFFIX: &str = "from \"models/shared.pietto\" import (\n    shape SharedRow as ImportedRow,\n    \
                             query shared_query)\n\nexport (\n    shape Row,\n    query selected)\n";

fn analyzed(source: &str) -> std::sync::Arc<SemanticResult> {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    analyze(&mut ast, parsed.ast.expect("a script"), None)
}

/// tests/test_parser_import_export_contextual_grammar_ast.py::test_import_export_top_level_statements_warn_without_changing_the_semantic_catalog
///
/// `replace(module_result, diagnostics=()) == baseline_result`: the two parses are separate
/// arenas, so the results compare by their model (ids of the shared prefix are equal) and by
/// whether each carries a script.
#[test]
fn test_import_export_top_level_statements_warn_without_changing_the_semantic_catalog() {
    let baseline = analyzed(BASE_PROGRAM);
    let module = analyzed(&format!("{BASE_PROGRAM}{MODULE_SUFFIX}"));
    assert!(
        baseline.diagnostics.is_empty(),
        "{:?}",
        baseline.diagnostics
    );
    let warnings: Vec<_> = (module.diagnostics.iter())
        .map(|d| {
            (
                d.code.as_str(),
                d.severity,
                d.message.as_str().expect("text"),
                (
                    d.location.line,
                    d.location.column,
                    d.location.end_line,
                    d.location.end_column,
                ),
            )
        })
        .collect();
    let warning = pietto_diag::errors::Severity::Warning;
    assert_eq!(
        warnings,
        [
            (
                "PIE-S2708",
                warning,
                "Module import is resolved only by check --project ROOT, in a schema_version = 2 project",
                (8, 1, Some(10), Some(24)),
            ),
            (
                "PIE-S2708",
                warning,
                "Module export is resolved only by check --project ROOT, in a schema_version = 2 project",
                (12, 1, Some(14), Some(20)),
            ),
        ]
    );
    assert_eq!(module.model, baseline.model);
    assert_eq!(module.script.is_some(), baseline.script.is_some());
    assert_eq!(
        module.model.type_symbols.keys().collect::<Vec<_>>(),
        ["Row"]
    );
    assert_eq!(
        module.model.relation_symbols.keys().collect::<Vec<_>>(),
        ["rows", "selected"]
    );
    assert!(!module.model.type_symbols.contains_key("ImportedRow"));
}
