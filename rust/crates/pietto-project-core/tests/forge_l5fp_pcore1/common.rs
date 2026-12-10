//! The lane's shared helpers: the schema-1 `models.pietto` project of the clause and grouping
//! files, its parse result with every script normalized (the Python helper's graft of
//! `normalize_query_names`' scripts into the parsed inputs) and the candidate's inputs.
#![allow(dead_code)] // each submodule uses part of it

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr};
use pietto_project_core::_project::aggregate_grouped_clause_facts::{
    ProjectAggregateGroupedClauseReadiness, build_project_aggregate_grouped_clause_readiness,
};
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, ProjectParsedInput, ProjectRowSchema, ProjectSemanticModel,
    ProjectSemanticResult, ProjectSymbol, build_empty_project_semantic_result,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as SymbolDef, TableDefOrQueryDef,
};
use pietto_semantic::semantic::modern_inputs::normalize_query_names;

use crate::forge::{self, Project};

/// `_project(root, relations)`'s `models.pietto` before the relations.
pub const USER_SOURCE: &str = "shape User:\n    active: Bool\n    amount: Int\n    tax: Int | None\n    score: Float\n    weight: Float | None\n    price: Decimal(12, 2)\n    fee: Decimal | None\n    status: Text\n    region: Text | None\n    created_at: Timestamp\nsource users: User = postgres.table(\"users\")\n";

/// `_project_semantic_result(_project(root, relations))` parsed into `ast`.
pub fn normalized_in(
    ast: &mut Ast,
    name: &str,
    relations: &str,
) -> (
    Project,
    Arc<ProjectParseCheckResult>,
    Arc<ProjectSemanticResult>,
) {
    let project = Project::new(
        name,
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"models.pietto\"]\n",
            ),
            ("models.pietto", &format!("{USER_SOURCE}{relations}")),
        ],
    );
    let parsed = project.parse_into(ast);
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let mut inputs = Vec::new();
    for input in &parsed.parsed_inputs {
        let (script, diagnostics) = normalize_query_names(ast, input.script, &[], None);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        inputs.push(Arc::new(ProjectParsedInput {
            script,
            ..(**input).clone()
        }));
    }
    let parsed = Arc::new(ProjectParseCheckResult {
        parsed_inputs: inputs,
        ..(*parsed).clone()
    });
    let semantic = build_empty_project_semantic_result(ast, &parsed).expect("semantic");
    (project, parsed, semantic)
}

/// `_candidate_inputs(root, relations, definition_name=...)`.
pub struct Candidate {
    pub ast: Ast,
    pub parsed: Arc<ProjectParseCheckResult>,
    pub semantic: Arc<ProjectSemanticResult>,
    pub definition: TableDefOrQueryDef,
    pub input_schema: Arc<ProjectRowSchema>,
    pub upstream: Arc<ProjectSymbol>,
    _project: Project,
}

impl Candidate {
    pub fn new(name: &str, relations: &str) -> Self {
        Self::named(Ast::new(), name, relations, "candidate")
    }

    /// A candidate parsed into an existing arena (grafts between two projects).
    pub fn named(mut ast: Ast, name: &str, relations: &str, definition_name: &str) -> Self {
        let (project, parsed, semantic) = normalized_in(&mut ast, name, relations);
        let model = semantic.model.as_deref().expect("a model");
        let definition = forge::derived_definition(&ast, &parsed, definition_name);
        let upstream = Arc::clone(&model.relation_resolutions[rel!(ast, &definition, from_clause)]);
        let input_schema = Arc::clone(match &upstream.definition {
            SymbolDef::Definition(Definition::SourceDef(id)) => &model.source_row_schemas[id],
            SymbolDef::Definition(Definition::TableDef(id)) => {
                &model.relation_row_schemas[&TableDefOrQueryDef::TableDef(*id)]
            }
            SymbolDef::Definition(Definition::QueryDef(id)) => {
                &model.relation_row_schemas[&TableDefOrQueryDef::QueryDef(*id)]
            }
            other => panic!("not a relation upstream: {other:?}"),
        });
        Self {
            ast,
            parsed,
            semantic,
            definition,
            input_schema,
            upstream,
            _project: project,
        }
    }

    pub fn model(&self) -> &ProjectSemanticModel {
        self.semantic.model.as_deref().expect("a model")
    }

    /// `_readiness(definition, input_schema, upstream_symbol)`.
    pub fn readiness(&mut self) -> Arc<ProjectAggregateGroupedClauseReadiness> {
        build_project_aggregate_grouped_clause_readiness(
            &mut self.ast,
            &self.definition,
            &self.input_schema,
            &self.upstream,
            &pyvalue::PyStr::from("models.pietto"),
            None,
            false,
            None,
        )
    }
}

/// `_grouped_body(satisfying=..., order_items=..., limit=...)`.
pub fn grouped_body(satisfying: Option<&str>, order_items: &[&str], limit: Option<&str>) -> String {
    let satisfying = satisfying.map_or(String::new(), |s| format!("    having:\n        {s}\n"));
    format!(
        "query candidate:\n    from users\n    group by:\n        status\n    select:\n        status\n        total = count()\n{satisfying}{}{}",
        order_block(order_items),
        limit.map_or(String::new(), |l| format!("    limit {l}\n")),
    )
}

/// `_aggregate_body(order_items=..., limit=...)`.
pub fn aggregate_body(order_items: &[&str], limit: Option<&str>) -> String {
    format!(
        "query candidate:\n    from users\n    select:\n        total = count()\n{}{}",
        order_block(order_items),
        limit.map_or(String::new(), |l| format!("    limit {l}\n")),
    )
}

fn order_block(order_items: &[&str]) -> String {
    if order_items.is_empty() {
        return String::new();
    }
    let items: String = order_items
        .iter()
        .map(|item| format!("        {item}\n"))
        .collect();
    format!("    order by:\n{items}")
}

/// `_name_occurrences(expression)`.
pub fn name_occurrences(ast: &Ast, expression: Expr) -> Vec<Expr> {
    match expression {
        Expr::NameExpr(_) => vec![expression],
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let mut found = name_occurrences(ast, node.left);
            found.extend(name_occurrences(ast, node.right));
            found
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            let mut found = name_occurrences(ast, node.left);
            found.extend(name_occurrences(ast, node.right));
            found
        }
        Expr::CallExpr(id) => (ast.get(id).arguments.iter())
            .flat_map(|argument| name_occurrences(ast, *argument))
            .collect(),
        _ => Vec::new(),
    }
}

/// The body of `fn <name>(` in `source` (up to the first line that is a lone `}`).
pub fn fn_body<'a>(source: &'a str, name: &str) -> &'a str {
    let start = source
        .find(&format!("pub fn {name}("))
        .unwrap_or_else(|| panic!("no fn {name}"));
    let end = source[start..].find("\n}\n").expect("an end") + start;
    &source[start..end]
}

/// `replace(completed.effective_outputs, entries=entries)`: the overlay rebuilt through its
/// `__post_init__` with every other field its own.
pub fn outputs_with_entries(
    ast: &Ast,
    outputs: &pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
    entries: Vec<
        pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    >,
) -> Result<
    Arc<pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    pyvalue::PyError,
> {
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletion;
    forge::py_panic(|| {
        ProjectEffectiveOutputCompletion::new(
            ast,
            outputs.base.clone(),
            outputs.joined_qualifies.clone(),
            outputs.replay_roots.clone(),
            outputs.joined_route_stops.clone(),
            entries,
            outputs.current_regions.clone(),
            outputs.current_readiness.clone(),
            outputs.current_tails.clone(),
            outputs.condition_authority.clone(),
            outputs.operative_conditions.clone(),
            outputs.input_scopes.clone(),
            outputs.allocation_events.clone(),
        )
    })
}
