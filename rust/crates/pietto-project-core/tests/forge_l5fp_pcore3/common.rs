//! Shared builders of this lane's ports: the `_project` / `_project_semantic_result` /
//! `_*_inputs` helpers of the row-schema files (a schema-1 `models.pietto` project, its parse
//! result, optionally with every script normalized, and its empty semantic result) and accessors of
//! a derived relation's clauses.
#![allow(dead_code)] // each submodule uses part of it

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, GroupByClause, Id, LetClause, SelectItem, SourceDef,
};
use pietto_diag::errors::SourceLocation;
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, ProjectParsedInput, ProjectRowSchema, ProjectSemanticModel,
    ProjectSemanticResult, ProjectSymbol, build_empty_project_semantic_result,
};
use pietto_project_core::py::{DefinitionOrValuesRelationDefEtcab6652, TableDefOrQueryDef};
use pietto_semantic::semantic::modern_inputs::normalize_query_names;
use pyvalue::PyStr;

use crate::forge::{self, Project};

/// The `pietto.toml` of the row-schema files' `_project`.
pub const SCHEMA_V1_MODELS: &str =
    "schema_version = 1\n\n[sources]\ninclude = [\"models.pietto\"]\n";

/// `fallback_path="models.pietto"`.
pub fn fallback() -> PyStr {
    PyStr::from("models.pietto")
}

/// One project's arena, parse result and empty semantic result.
pub struct Built {
    pub ast: Ast,
    pub parsed: Arc<ProjectParseCheckResult>,
    pub semantic: Arc<ProjectSemanticResult>,
    pub project: Project,
}

impl Built {
    pub fn model(&self) -> &ProjectSemanticModel {
        self.semantic.model.as_deref().expect("a model")
    }

    /// `_derived_definition(parse_result, name)`.
    pub fn derived(&self, name: &str) -> TableDefOrQueryDef {
        forge::derived_definition(&self.ast, &self.parsed, name)
    }

    /// `_source_definition(parse_result, name)`.
    pub fn source(&self, name: &str) -> Id<SourceDef> {
        forge::source_definition(&self.ast, &self.parsed, name)
    }
}

/// `_project_semantic_result(_project(root, models))`: `check_project_parse_only` (asserted ok),
/// every script through `normalize_query_names` when `normalize` (the group-key and grouped files'
/// forged graft of the normalized scripts into the parsed inputs), then
/// `build_empty_project_semantic_result`.
pub fn built(name: &str, models: &str, normalize: bool) -> Built {
    let project = Project::new(
        name,
        &[("pietto.toml", SCHEMA_V1_MODELS), ("models.pietto", models)],
    );
    let mut stages = project.parse();
    assert!(stages.parsed.ok(), "{:?}", stages.parsed.diagnostics);
    let parsed = if normalize {
        let mut inputs = Vec::new();
        for input in &stages.parsed.parsed_inputs {
            let (script, diagnostics) =
                normalize_query_names(&mut stages.ast, input.script, &[], None);
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            inputs.push(Arc::new(ProjectParsedInput {
                script,
                ..(**input).clone()
            }));
        }
        Arc::new(ProjectParseCheckResult {
            parsed_inputs: inputs,
            ..(*stages.parsed).clone()
        })
    } else {
        Arc::clone(&stages.parsed)
    };
    let semantic = build_empty_project_semantic_result(&mut stages.ast, &parsed).expect("semantic");
    Built {
        ast: stages.ast,
        parsed,
        semantic,
        project,
    }
}

/// `_*_inputs(root, relations, definition_name=...)`: the relation, the `users` source row
/// schema and the relation's upstream symbol.
pub struct Inputs {
    pub b: Built,
    pub definition: TableDefOrQueryDef,
    pub input_schema: Arc<ProjectRowSchema>,
    pub upstream: Arc<ProjectSymbol>,
}

impl Inputs {
    pub fn new(b: Built, definition_name: &str) -> Self {
        let definition = b.derived(definition_name);
        let source = b.source("users");
        let input_schema = Arc::clone(&b.model().source_row_schemas[&source]);
        let from = from_clause(&b.ast, &definition);
        let upstream = Arc::clone(&b.model().relation_resolutions[&from]);
        Self {
            b,
            definition,
            input_schema,
            upstream,
        }
    }

    /// `upstream_symbol.definition`, asserted a `SourceDef`.
    pub fn upstream_source(&self) -> Id<SourceDef> {
        match self.upstream.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(id)) => id,
            ref other => panic!("not a source: {other:?}"),
        }
    }
}

pub fn select_items(ast: &Ast, definition: &TableDefOrQueryDef) -> Vec<Id<SelectItem>> {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).select_items.clone(),
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).select_items.clone(),
    }
}

pub fn group_by(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<Id<GroupByClause>> {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).group_by_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).group_by_clause,
    }
}

pub fn let_clause(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<Id<LetClause>> {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).let_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).let_clause,
    }
}

pub fn from_clause(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
) -> Id<pietto_ast::ast_nodes::FromClause> {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(id).from_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(id).from_clause,
    }
}

/// `replace(definition, select_items=items)`: a new node in the arena.
pub fn with_select_items(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    items: Vec<Id<SelectItem>>,
) -> TableDefOrQueryDef {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => {
            let mut node = ast.get(id).clone();
            node.select_items = items;
            TableDefOrQueryDef::TableDef(ast.push(node))
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let mut node = ast.get(id).clone();
            node.select_items = items;
            TableDefOrQueryDef::QueryDef(ast.push(node))
        }
    }
}

/// `_location(expression, fallback_path="models.pietto")`: the expression's span.
pub fn location(ast: &Ast, expression: Expr) -> Arc<SourceLocation> {
    pietto_project_core::_project::aggregate_grouped_schema::_expression_location(
        ast,
        expression,
        &fallback(),
    )
}

/// `json.dumps(project_check_result_to_json_dict(parse_result,
/// semantic_diagnostics=...))` and the document's top-level keys.
pub fn json_document(b: &Built) -> (Vec<String>, String) {
    use pietto_project::_project::json_v2::{
        project_check_result_to_json_dict, render_project_json_document,
    };
    use pyvalue::json::{Key, Value};
    let document =
        project_check_result_to_json_dict(&b.parsed, &b.semantic.diagnostics, &IndexMap::new());
    let Value::Object(items) = &document else {
        panic!("a dict");
    };
    let keys = (items.iter())
        .map(|(key, _)| match key {
            Key::Str(key) => key.as_str().expect("UTF-8").to_owned(),
            other => panic!("{other:?}"),
        })
        .collect();
    (keys, render_project_json_document(&document))
}

/// `EXPECTED_PROJECT_JSON_V2_KEYS`.
pub const DOCUMENT_KEYS: [&str; 9] = [
    "schema_version",
    "command",
    "mode",
    "ok",
    "project",
    "inputs",
    "diagnostics",
    "cli_errors",
    "result",
];

/// The text of `pub fn <name>(` up to its closing brace in a source file (Python's
/// `inspect.getsource`).
pub fn function_source<'a>(source: &'a str, name: &str) -> &'a str {
    let start = source
        .find(&format!("pub fn {name}("))
        .unwrap_or_else(|| panic!("{name} not found"));
    let end = source[start..].find("\n}\n").expect("an end") + start;
    &source[start..end]
}
