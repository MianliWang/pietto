//! The two files' shared helpers: a schema-1 project of `models.pietto`, its
//! parse result with every script normalized (`_normalized_parse_result`: the
//! forged graft of `normalize_query_names`' scripts into the parsed inputs)
//! and its empty semantic result.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, QueryDef};
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, ProjectParsedInput, ProjectSemanticModel, ProjectSemanticResult,
    build_empty_project_semantic_result,
};
use pietto_project_core::py::TableDefOrQueryDef;
use pietto_semantic::semantic::modern_inputs::normalize_query_names;

use crate::forge::{self, Project};

pub struct Normalized {
    pub ast: Ast,
    pub parsed: Arc<ProjectParseCheckResult>,
    pub semantic: Arc<ProjectSemanticResult>,
    _project: Project,
}

impl Normalized {
    pub fn model(&self) -> &ProjectSemanticModel {
        self.semantic.model.as_deref().expect("a model")
    }

    /// `_derived_definition(parse_result, name)`.
    pub fn derived(&self, name: &str) -> TableDefOrQueryDef {
        forge::derived_definition(&self.ast, &self.parsed, name)
    }

    pub fn query(&self, name: &str) -> Id<QueryDef> {
        match self.derived(name) {
            TableDefOrQueryDef::QueryDef(query) => query,
            TableDefOrQueryDef::TableDef(_) => panic!("{name} is a table"),
        }
    }

    /// `_source_definition(parse_result, name)`.
    pub fn source(&self, name: &str) -> Id<pietto_ast::ast_nodes::SourceDef> {
        forge::source_definition(&self.ast, &self.parsed, name)
    }
}

/// `_project_semantic_result(_project(tmp_path, relation_source))` over the
/// `shape User` fields `fields`.
pub fn normalized(name: &str, fields: &str, relation_source: &str) -> Normalized {
    project_result(name, fields, relation_source, true)
}

/// `check_project_parse_only(_project(tmp_path, relation_source))` (no
/// normalization) and its empty semantic result.
pub fn parsed_only(name: &str, fields: &str, relation_source: &str) -> Normalized {
    project_result(name, fields, relation_source, false)
}

fn project_result(name: &str, fields: &str, relation_source: &str, normalize: bool) -> Normalized {
    let project = Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            (
                "models.pietto",
                &format!(
                    "shape User:\n{fields}source users: User = postgres.table(\"users\")\n{relation_source}"
                ),
            ),
        ],
    );
    let mut stages = project.parse();
    let mut inputs = Vec::new();
    for input in &stages.parsed.parsed_inputs {
        if !normalize {
            inputs.push(input.clone());
            continue;
        }
        let (script, diagnostics) = normalize_query_names(&mut stages.ast, input.script, &[], None);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        inputs.push(Arc::new(ProjectParsedInput {
            script,
            ..(**input).clone()
        }));
    }
    let parsed = Arc::new(ProjectParseCheckResult {
        parsed_inputs: inputs,
        ..(*stages.parsed).clone()
    });
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(&mut stages.ast, &parsed).expect("semantic");
    Normalized {
        ast: stages.ast,
        parsed,
        semantic,
        _project: project,
    }
}

/// `json.dumps(project_check_result_to_json_dict(parse_result,
/// semantic_diagnostics=...))` and the document's top-level keys.
pub fn json_document(normalized: &Normalized) -> (Vec<String>, String) {
    use pietto_project::_project::json_v2::{
        project_check_result_to_json_dict, render_project_json_document,
    };
    use pyvalue::json::{Key, Value};
    let document = project_check_result_to_json_dict(
        &normalized.parsed,
        &normalized.semantic.diagnostics,
        &indexmap::IndexMap::new(),
    );
    let Value::Object(items) = &document else {
        panic!("a dict");
    };
    let keys = items
        .iter()
        .map(|(key, _)| match key {
            Key::Str(key) => key.as_str().expect("UTF-8").to_owned(),
            other => panic!("{other:?}"),
        })
        .collect();
    (keys, render_project_json_document(&document))
}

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

/// A window file's `_project_fact(...)`: the parsed file and the
/// `build_window_result_project_fact` fact of its last relation's last select
/// item, over `_project_schema()` and a relation symbol for `upstream`.
pub struct WindowProject {
    pub ast: Ast,
    pub fact: Arc<pietto_project_core::_project::window_semantics::WindowResultProjectFact>,
}

/// `fields`: `(name, builtin type, nullable)` rows of `_project_schema()`.
/// `upstream` is a `table` (`ProjectSymbolKind.TABLE`) unless it is `rows`.
pub fn window_project_fact(
    source: &str,
    path: &str,
    upstream: &str,
    fields: &[(&str, &str, bool)],
) -> WindowProject {
    use pietto_ast::ast_nodes::Definition;
    use pietto_diag::errors::{SourceLocation, StrOrPath};
    use pietto_project_core::_project::model::{
        ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
        ProjectRowResultRole, ProjectRowSchema, ProjectSymbol, ProjectSymbolKind,
        ProjectSymbolNamespace,
    };
    use pietto_project_core::_project::window_semantics::build_window_result_project_fact;
    use pietto_project_core::py::{
        DefinitionOrValuesRelationDefEtcab6652,
        WindowResultProjectFactOrWindowExpressionUnsupported,
    };
    use pyvalue::PyStr;
    let path_str = PyStr::from(path);
    let parsed = pietto_syntax::parser_api::parse_source(source, Some(StrOrPath::Str(&path_str)));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let (mut ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
    let definitions = ast.get(script).definitions.clone();
    let named = |definition: &Definition| match definition {
        Definition::SourceDef(id) => Some(ast.get(*id).name.clone()),
        Definition::TableDef(id) => Some(ast.get(*id).name.clone()),
        Definition::QueryDef(id) => Some(ast.get(*id).name.clone()),
        _ => None,
    };
    let upstream_definition = *definitions
        .iter()
        .find(|definition| named(definition).as_deref() == Some(upstream))
        .expect("the upstream definition");
    let (relation, items) = match definitions.last() {
        Some(Definition::TableDef(id)) => (
            TableDefOrQueryDef::TableDef(*id),
            ast.get(*id).select_items.clone(),
        ),
        Some(Definition::QueryDef(id)) => (
            TableDefOrQueryDef::QueryDef(*id),
            ast.get(*id).select_items.clone(),
        ),
        other => panic!("not a relation: {other:?}"),
    };
    let symbol = Arc::new(ProjectSymbol {
        namespace: ProjectSymbolNamespace::Relation,
        kind: if upstream == "rows" {
            ProjectSymbolKind::Source
        } else {
            ProjectSymbolKind::Table
        },
        name: upstream.to_owned(),
        path: path_str.clone(),
        location: Arc::new(SourceLocation {
            path: Some(path_str.clone()),
            line: 1,
            column: 1,
            end_line: None,
            end_column: None,
        }),
        definition: DefinitionOrValuesRelationDefEtcab6652::Definition(upstream_definition),
    });
    let schema = Arc::new(ProjectRowSchema {
        fields: fields
            .iter()
            .map(|&(name, type_name, nullable)| {
                let field = ProjectRowField {
                    name: name.to_owned(),
                    resolved_type: Arc::new(ProjectResolvedType {
                        name: type_name.to_owned(),
                        kind: ProjectResolvedTypeKind::Builtin,
                        symbol: None,
                        nested: None,
                        digits: Default::default(),
                    }),
                    nullability: if nullable {
                        ProjectRowFieldNullability::Nullable
                    } else {
                        ProjectRowFieldNullability::NonNull
                    },
                    field_def: None,
                    provenance: None,
                    result_role: ProjectRowResultRole::OrdinaryRowValue,
                };
                (name.to_owned(), Arc::new(field))
            })
            .collect(),
        is_unknown: false,
    });
    let ordinal = items.len() - 1;
    let result = build_window_result_project_fact(
        &mut ast,
        &relation,
        items[ordinal],
        i64::try_from(ordinal).expect("an ordinal"),
        &path_str,
        &schema,
        &symbol,
        None,
        None,
    );
    let WindowResultProjectFactOrWindowExpressionUnsupported::WindowResultProjectFact(fact) =
        result
    else {
        panic!("not a WindowResultProjectFact: {result:?}");
    };
    WindowProject { ast, fact }
}
