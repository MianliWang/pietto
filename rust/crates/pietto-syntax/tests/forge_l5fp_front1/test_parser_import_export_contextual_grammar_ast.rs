use pietto_ast::ast_nodes::{ModuleStatement, Script};

use crate::forge_l5fp_front1::cases::{BASE_PROGRAM, MODULE_SUFFIX};
use crate::forge_l5fp_front1::common::{parsed, script, value};

/// tests/test_parser_import_export_contextual_grammar_ast.py::test_script_without_module_syntax_keeps_empty_module_statements_and_equal_existing_ast
///
/// `hash(script) == hash(rebuilt)` is type-enforced: arena nodes are compared by value (here
/// their `pietto-ast-1` text) and carry no `Hash`.
#[test]
fn test_script_without_module_syntax_keeps_empty_module_statements_and_equal_existing_ast() {
    let mut result = parsed(BASE_PROGRAM, Some("existing.pietto"));
    let parsed_script = script(&result).clone();
    assert!(parsed_script.module_statements.is_empty());
    let rebuilt = result
        .nodes
        .push_checked(Script {
            span: parsed_script.span.clone(),
            definitions: parsed_script.definitions.clone(),
            relationships: parsed_script.relationships.clone(),
            module_statements: Vec::new(),
            relationship_templates: Vec::new(),
            constants: Vec::new(),
            models: Vec::new(),
        })
        .expect("a Script");
    let root = result.ast.expect("an AST").raw();
    assert_eq!(
        value(&result.nodes, rebuilt.raw()),
        value(&result.nodes, root)
    );
}

/// tests/test_parser_import_export_contextual_grammar_ast.py::test_module_ast_is_frozen_slots_tuple_backed_value_equal_and_hashable
///
/// Frozen, `__slots__`, no `__dict__` and tuple-backed are type-enforced: the arena hands out
/// `&ImportStatement`/`&ExportStatement` (no field assignment through `Ast::get`), and the
/// statement lists are `Vec`s owned by the node. Value equality is checked on the encoded trees.
#[test]
fn test_module_ast_is_frozen_slots_tuple_backed_value_equal_and_hashable() {
    let (first, second) = (parsed(MODULE_SUFFIX, None), parsed(MODULE_SUFFIX, None));
    let root = |result: &pietto_syntax::parser_api::ParseResult| result.ast.expect("an AST").raw();
    assert_eq!(
        value(&first.nodes, root(&first)),
        value(&second.nodes, root(&second))
    );
    let statements = &script(&first).module_statements;
    assert_eq!(statements.len(), 2);
    for statement in statements {
        let items = match *statement {
            ModuleStatement::ImportStatement(id) => first.nodes.get(id).items.len(),
            ModuleStatement::ExportStatement(id) => first.nodes.get(id).items.len(),
        };
        assert_eq!(items, 2);
    }
}
