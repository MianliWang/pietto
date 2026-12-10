//! Forge fixtures of the qbir group for file-mode IR (`stage2/lanes/L5-FORGE-INDEX.md` §3):
//! [`build`] parses and analyzes one source text and lowers it with `build_ir`, as the
//! Python tests' `build_ir(parse_source(text), analyze(...).model)`; the forge kit (Python's
//! shallow `copy`, `replace!`, list mutators, `assert_py_err!`) is pietto-qbir's `kit.rs`.
#![allow(dead_code, unused_imports)]

use std::sync::Arc;

pub use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_ir::ir::builder::build_ir;
use pietto_ir::ir::model::IrResult;
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::SemanticResult;
use pietto_syntax::parser_api::parse_source;

#[path = "../../../pietto-qbir/tests/forge/kit.rs"]
mod kit;
pub use kit::*;

/// One analyzed and lowered source text.
pub struct FileIr {
    pub ast: Ast,
    pub script: Id<Script>,
    pub semantic: Arc<SemanticResult>,
    pub ir: Arc<IrResult>,
}

/// Parse (asserting no parse diagnostic), analyze and lower `source`.
pub fn build(source: &str) -> FileIr {
    let parsed = parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("script");
    let semantic = analyze(&mut ast, script, None);
    let script = semantic.script.unwrap_or(script);
    let ir = build_ir(&ast, script, &semantic.model).unwrap_or_else(|_| panic!("build_ir raised"));
    FileIr {
        ast,
        script,
        semantic,
        ir,
    }
}
