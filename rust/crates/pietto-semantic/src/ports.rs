//! Port implementations of `pietto-semantic` for lower crates (crate-dag 4.2).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, NameOrDotted, Script};
use pietto_ast::syntax_admission::SemanticHooks;
use pietto_diag::errors::Diagnostic;

use crate::semantic::generators::generator_diagnostics;
use crate::semantic::inline_functions::_tree_nodes;

/// The two `semantic` reads of `_syntax_admission.unadmitted_syntax_diagnostics`.
pub struct SemanticHooksImpl;

impl SemanticHooks for SemanticHooksImpl {
    fn now_called(&self, ast: &Ast, script: Id<Script>) -> bool {
        _tree_nodes(ast, script.raw()).into_iter().any(|node| {
            ast.cast::<pietto_ast::ast_nodes::CallExpr>(node).is_some_and(|call| {
                matches!(ast.get(call).callee, NameOrDotted::NameExpr(name) if ast.get(name).name == "now")
            })
        })
    }

    fn generator_diagnostics(
        &self,
        ast: &Ast,
        script: Id<Script>,
        single_file: bool,
        explicit_modules: bool,
    ) -> Vec<Arc<Diagnostic>> {
        generator_diagnostics(ast, script, single_file, explicit_modules)
    }
}
