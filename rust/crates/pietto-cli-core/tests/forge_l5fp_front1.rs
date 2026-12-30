//! Internal-object ports of lane l5fp-front1 (L5-FORGE-INDEX §4) whose assertions span the
//! semantic facts, the IR, both SQL emitters and every public JSON document: one submodule per
//! Python test file; each test's first doc line names its Python test. Rows the Rust types
//! already exclude (`hasattr(value_type, "precision")`, `fields(SemanticMetadataType)`) are
//! type-enforced: the IR value types and `SemanticMetadataType` have no precision or scale field.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, Script};
use pietto_diag::errors::{Severity, StrOrPath};
use pietto_ir::ir::model::{DefinitionIR, RelationIR, ScriptIR};
use pietto_semantic::semantic::model::SemanticResult;
use pietto_sql::sql::model::SqlResult;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Value};

#[path = "forge_l5fp_front1/test_ir_decimal_precision_scale_ir_compatibility.rs"]
mod test_ir_decimal_precision_scale_ir_compatibility;
#[path = "forge_l5fp_front1/test_parser_format.rs"]
mod test_parser_format;
#[path = "forge_l5fp_front1/test_project_check_partial.rs"]
mod test_project_check_partial;
#[path = "forge_l5fp_front1/test_semantic_decimal_precision_facts.rs"]
mod test_semantic_decimal_precision_facts;

/// Parse, analyse (no error) and lower (no diagnostic) `source` read from `path`.
pub fn compile(source: &str, path: &str) -> (Ast, Id<Script>, Arc<SemanticResult>, ScriptIR) {
    let path = PyStr::from(path);
    let parsed = pietto_syntax::parser_api::parse_source(source, Some(StrOrPath::Str(&path)));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
    assert!(
        semantic
            .diagnostics
            .iter()
            .all(|d| d.severity != Severity::Error),
        "{:?}",
        semantic.diagnostics
    );
    let lowered =
        pietto_ir::ir::builder::build_ir(&ast, script, &semantic.model).expect("IR lowering");
    assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
    let ir = lowered.ir.as_deref().expect("IR").clone();
    (ast, script, semantic, ir)
}

/// `emit_postgres_sql` or `emit_mysql_sql` by connector.
pub fn emit(connector: &str, ir: &ScriptIR) -> SqlResult {
    if connector == "mysql.table" {
        pietto_sql::sql::mysql::emit_mysql_sql(ir, false).expect("a MySQL result")
    } else {
        pietto_sql::sql::postgres::emit_postgres_sql(ir)
    }
}

/// `_relation_ir(script_ir, name)`.
pub fn relation_ir(ir: &ScriptIR, name: &str) -> Arc<RelationIR> {
    (ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::RelationIR(r) if r.name == name => Some(r.clone()),
            _ => None,
        })
        .expect("a relation")
}

/// The table or query named `name`, as the semantic model keys it.
pub fn relation_key(
    ast: &Ast,
    script: Id<Script>,
    name: &str,
) -> pietto_semantic::py::TableDefOrQueryDef {
    (ast.get(script).definitions.iter())
        .find_map(|d| match d {
            Definition::TableDef(t) if ast.get(*t).name == name => {
                Some(pietto_semantic::py::TableDefOrQueryDef::TableDef(*t))
            }
            Definition::QueryDef(q) if ast.get(*q).name == name => {
                Some(pietto_semantic::py::TableDefOrQueryDef::QueryDef(*q))
            }
            _ => None,
        })
        .expect("a relation")
}

/// `_select_expression(relation, name)` (aliased items only).
pub fn select_expression(ast: &Ast, script: Id<Script>, relation: &str, name: &str) -> Expr {
    let items = match relation_key(ast, script, relation) {
        pietto_semantic::py::TableDefOrQueryDef::TableDef(t) => ast.get(t).select_items.clone(),
        pietto_semantic::py::TableDefOrQueryDef::QueryDef(q) => ast.get(q).select_items.clone(),
    };
    (items.into_iter())
        .map(|item| ast.get(item))
        .find(|item| item.alias.as_deref() == Some(name))
        .expect("an item")
        .expression
}

/// `json.dumps(document)`.
pub fn dumps(document: &Value) -> String {
    pyvalue::json::dumps(document, &DumpsOptions::default())
        .expect("JSON")
        .as_str()
        .expect("text")
        .to_owned()
}

/// `_assert_public_text_has_no_precision_scale(text)`.
pub fn assert_no_precision_scale(text: &str) {
    for forbidden in ["DECIMAL(", "NUMERIC(", "precision", "scale"] {
        assert!(!text.contains(forbidden), "{forbidden} in {text}");
    }
}

/// The four public JSON documents the Python tests dump: `check`, `emit-sql`, the empty
/// project check and the semantic metadata artifact.
pub fn public_documents(
    path: &str,
    dialect: &str,
    compiled: &(Ast, Id<Script>, Arc<SemanticResult>, ScriptIR),
    sql: &SqlResult,
    check_diagnostics: &[Arc<pietto_diag::errors::Diagnostic>],
) -> (
    Vec<Value>,
    Arc<pietto_metadata::_metadata::model::SemanticMetadataArtifact>,
) {
    let (ast, script, semantic, ir) = compiled;
    let path = PyStr::from(path);
    let check = pietto_cli_text::cli_json::check_result_to_json_dict(
        Some(StrOrPath::Str(&path)),
        check_diagnostics,
        &[],
    );
    let emitted = pietto_cli_text::cli_json::emit_sql_result_to_json_dict(
        Some(StrOrPath::Str(&path)),
        Some(&PyStr::from(dialect)),
        &sql.diagnostics,
        &[],
        &sql.artifacts,
        None,
        &Default::default(),
    );
    use pietto_project_core::_project::model::{
        ProjectConfigPath, ProjectParseCheckResult, ProjectRoot,
    };
    let project = Arc::new(ProjectParseCheckResult {
        root: Some(Arc::new(ProjectRoot {
            path: PyStr::from("."),
        })),
        config_path: Some(Arc::new(ProjectConfigPath {
            path: "pietto.toml".to_owned(),
        })),
        inputs: Vec::new(),
        errors: Vec::new(),
        diagnostics: Vec::new(),
        parsed_inputs: Vec::new(),
        compilation_mode:
            pietto_project_core::_project::module_carrier::ProjectCompilationMode::LegacyFlat,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation: None,
    });
    let project = pietto_project::_project::json_v2::project_check_result_to_json_dict(
        &project,
        &[],
        &Default::default(),
    );
    let artifact = pietto_metadata::_metadata::builder::build_semantic_metadata_artifact(
        ast,
        Some(StrOrPath::Str(&path)),
        *script,
        semantic,
        ir,
        &[],
        Default::default(),
    )
    .expect("a metadata artifact");
    let metadata =
        pietto_metadata::_metadata::serializer::semantic_metadata_artifact_to_json_dict(&artifact);
    (vec![check, emitted, project, metadata], artifact)
}
