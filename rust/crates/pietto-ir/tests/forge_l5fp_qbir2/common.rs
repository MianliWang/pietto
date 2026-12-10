//! Builders of lane l5fp-qbir2's file-mode IR ports: the Python tests' `_build`/`_analyzed`
//! helpers (parse with a path, analyze, lower) and the diagnostic tuples they compare.
#![allow(dead_code)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, Script};
use pietto_diag::errors::{Diagnostic, Severity, StrOrPath};
use pietto_ir::ir::builder::build_ir;
use pietto_ir::ir::model::{DefinitionIR, IrResult, RelationIR, ScriptIR};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::SemanticModel;
use pyvalue::PyStr;

pub const FACT_FAILURE: &str = "Missing semantic fact required for IR lowering: ";

/// One parsed and analyzed source text (`parse_source(source, path=path)` + `analyze`).
pub struct Analyzed {
    pub ast: Ast,
    pub script: Id<Script>,
    pub model: Arc<SemanticModel>,
}

/// Parse `source` at `path` (no parse diagnostic) and analyze it (no error).
pub fn analyzed(source: &str, path: Option<&str>) -> Analyzed {
    let path = path.map(PyStr::from);
    let parsed = pietto_syntax::parser_api::parse_source(source, path.as_ref().map(StrOrPath::Str));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let semantic = analyze(&mut ast, script, None);
    assert!(
        (semantic.diagnostics.iter()).all(|d| d.severity != Severity::Error),
        "{:?}",
        semantic.diagnostics
    );
    Analyzed {
        script: semantic.script.unwrap_or(script),
        model: semantic.model.clone(),
        ast,
    }
}

impl Analyzed {
    /// A copy of the semantic model to forge.
    pub fn model(&self) -> SemanticModel {
        (*self.model).clone()
    }

    /// `build_ir(script, model)` (Python's `build_ir` raises nothing here).
    pub fn build_with(&self, model: SemanticModel) -> Arc<IrResult> {
        build_ir(&self.ast, self.script, &Arc::new(model))
            .unwrap_or_else(|error| panic!("build_ir raised: {error:?}"))
    }

    /// The script IR of the unforged model, which lowers without a diagnostic.
    pub fn ir(&self) -> Arc<ScriptIR> {
        let result = self.build_with(self.model());
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        result.ir.clone().expect("IR")
    }

    /// The script's definitions.
    pub fn definitions(&self) -> &[Definition] {
        &self.ast.get(self.script).definitions
    }
}

/// `(code, severity, message)` of each diagnostic.
pub fn triples(diagnostics: &[Arc<Diagnostic>]) -> Vec<(String, Severity, String)> {
    (diagnostics.iter())
        .map(|d| (d.code.clone(), d.severity, text(&d.message)))
        .collect()
}

/// `(code, message, line, column)` of each diagnostic.
pub fn located(diagnostics: &[Arc<Diagnostic>]) -> Vec<(String, String, i64, i64)> {
    (diagnostics.iter())
        .map(|d| {
            (
                d.code.clone(),
                text(&d.message),
                d.location.line,
                d.location.column,
            )
        })
        .collect()
}

pub fn text(value: &PyStr) -> String {
    value.as_str().expect("UTF-8 text").to_owned()
}

/// The one PIE-I1000 diagnostic for a missing `fact`.
pub fn missing_fact(fact: &str) -> Vec<(String, Severity, String)> {
    vec![(
        "PIE-I1000".to_owned(),
        Severity::Error,
        format!("{FACT_FAILURE}{fact}"),
    )]
}

/// The relations of a script IR, in order.
pub fn relations(script_ir: &ScriptIR) -> Vec<Arc<RelationIR>> {
    (script_ir.definitions.iter())
        .filter_map(|d| match d {
            DefinitionIR::RelationIR(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

/// `_relation(script_ir, name)`.
pub fn relation(script_ir: &ScriptIR, name: &str) -> Arc<RelationIR> {
    relations(script_ir)
        .into_iter()
        .find(|r| r.name == name)
        .expect("the relation")
}
