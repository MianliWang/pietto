//! Single-file views of typed VALUES and closed relation lets.
//! No project discovery, imports, table contracts or filesystem identities.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    AnyExpr, Ast, BlockRelationDef, CallExpr, Definition, Expr, FieldDef, FromClause, Id,
    LiteralExpr, LiteralValue, ModuleDeclarationKind, NameExpr, NameOrDotted, QueryLetDeclaration,
    RelationBody, Script, SelectBody, SelectFrom, SelectItem, ShapeDef, ShapeItem, SourceDef, Span,
    ValuesRelationDef,
};
use pietto_ast::syntax_admission::{
    MAX_RELATION_LETS, source_order, unadmitted_syntax_diagnostics,
};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::_generated_names::generated_name;
use pietto_semantic::ports::SemanticHooksImpl;
use pietto_semantic::semantic::inline_functions::_tree_nodes;
use pietto_semantic::semantic::source_connectors::{_POSTGRES_TABLE, _callee_name, FILE_VALUES};
use pyvalue::PyStr;

use super::module_catalog::_relation_block_view;
use super::module_relation_resolution::{
    LET_NESTING_CODE, LET_NESTING_LIMIT, LET_UNREAD_CODE, let_depths,
};
use super::project_values::{_diagnostic, ProjectValuesRelation};
use crate::py::TableDefOrQueryDefOrSetRelationDefOrValuesRelationDef as View;

pub struct FileRelations {
    pub script: Id<Script>,
    /// Private relation symbol to the author's block-local name.
    pub locals: BTreeMap<String, String>,
    pub values: BTreeMap<String, Arc<ProjectValuesRelation>>,
    unread: Vec<Arc<Diagnostic>>,
    prefix: String,
}

impl FileRelations {
    fn new(script: Id<Script>) -> Self {
        Self {
            script,
            locals: BTreeMap::new(),
            values: BTreeMap::new(),
            unread: Vec::new(),
            prefix: String::new(),
        }
    }

    /// A never-read relation still gets the ordinary checks of its body.
    pub fn semantic_diagnostics(&self, diagnostics: &mut Vec<Arc<Diagnostic>>) {
        if !self.unread.is_empty() {
            diagnostics.extend(self.unread.iter().cloned());
            diagnostics.sort_by(|a, b| source_order(a).cmp(&source_order(b)));
        }
        self.public_diagnostics(diagnostics);
    }

    /// Only generated relation *names* can contain '$'. Resolve complete
    /// private symbols, including the source of a local VALUES table.
    pub fn public_diagnostics(&self, diagnostics: &mut [Arc<Diagnostic>]) {
        if self.locals.is_empty() && self.values.is_empty() {
            return;
        }
        let display = |text: &mut PyStr| {
            if let Some(s) = text.as_str().filter(|s| s.contains(&self.prefix)) {
                let mut s = s.to_owned();
                for name in self.values.keys().rev() {
                    s = s.replace(&format!("{}values${name}", self.prefix), name);
                }
                for (name, local) in self.locals.iter().rev() {
                    s = s.replace(name, local);
                }
                *text = s.into();
            }
        };
        for diagnostic in diagnostics {
            let d = Arc::make_mut(diagnostic);
            display(&mut d.message);
            if let Some(s) = &mut d.suggestion {
                display(s);
            }
        }
    }
}

/// Identifiers cannot contain '$', but string literals (including a
/// physical table name) can. Reserve a prefix absent from every literal
/// both to avoid shadowing tables and to preserve authored diagnostic text.
fn private_prefix(ast: &Ast) -> String {
    let mut used = BTreeSet::new();
    for id in ast.ids().filter_map(|id| ast.cast::<LiteralExpr>(id)) {
        if let LiteralValue::Str(text) = &ast.get(id).value {
            used.extend(text.split('$').skip(1).map(str::to_ascii_lowercase));
        }
    }
    let candidates =
        std::iter::once("let".to_owned()).chain((1..=used.len()).map(|n| format!("let{n}")));
    let prefix = generated_name(candidates, &mut used)
        .expect("one more distinct candidate than reserved spellings");
    format!("${prefix}$")
}

/// Keep the ordinary file path, including its complete pre-admission
/// diagnostics, whenever another project-only form occurs in this file.
pub fn lower_file_relations(
    ast: &mut Ast,
    script: Id<Script>,
) -> Result<FileRelations, Vec<Arc<Diagnostic>>> {
    let mut result = FileRelations::new(script);
    let authored = ast.get(script);
    let unsupported = |d: &Definition| match d {
        Definition::SourceDef(id) => !matches!(
            ast.get(*id).connector,
            Expr::CallExpr(call) if _callee_name(ast,call) == _POSTGRES_TABLE
        ),
        Definition::SetRelationDef(_) => true,
        Definition::BlockRelationDef(id) => {
            let block = ast.get(*id);
            matches!(block.body, RelationBody::SetOperationBody(_))
                || block
                    .let_relations
                    .iter()
                    .any(|l| matches!(ast.get(*l).body, RelationBody::SetOperationBody(_)))
                || (!block.let_relations.is_empty()
                    && _tree_nodes(ast, id.raw())
                        .iter()
                        .any(|&n| ast.cast::<AnyExpr>(n).is_some()))
        }
        _ => false,
    };
    if !authored
        .definitions
        .iter()
        .any(|d| matches!(d, Definition::BlockRelationDef(_)))
        || authored.definitions.iter().any(unsupported)
        || unadmitted_syntax_diagnostics(ast, script, false, true, &SemanticHooksImpl)
            .iter()
            .any(|d| !matches!(d.code.as_str(), "PIE-S2345" | "PIE-S2347"))
    {
        return Ok(result);
    }
    result.prefix = private_prefix(ast);
    let names: BTreeSet<String> = authored
        .definitions
        .iter()
        .filter_map(|d| match d {
            Definition::SourceDef(id) => Some(ast.get(*id).name.clone()),
            Definition::TableDef(id) => Some(ast.get(*id).name.clone()),
            Definition::QueryDef(id) => Some(ast.get(*id).name.clone()),
            Definition::BlockRelationDef(id) => Some(ast.get(*id).name.clone()),
            _ => None,
        })
        .collect();
    let mut file = authored.clone();
    let mut errors = Vec::new();
    for (position, item) in std::mem::take(&mut file.definitions)
        .into_iter()
        .enumerate()
    {
        let Definition::BlockRelationDef(id) = item else {
            file.definitions.push(item);
            continue;
        };
        let block = ast.get(id).clone();
        if block.let_relations.len() > MAX_RELATION_LETS {
            for id in block.let_relations.iter().skip(MAX_RELATION_LETS) {
                errors.push(_diagnostic(
                    &ast.get(*id).span,
                    "PIE-S2357",
                    &format!(
                        "A table or query declares at most {MAX_RELATION_LETS} relation lets."
                    ),
                ));
            }
            continue;
        }
        let before = errors.len();
        let scope = local_scope(
            ast,
            &block,
            &format!("{}{position}$", result.prefix),
            &names,
            &mut errors,
            &mut result.unread,
        );
        if errors.len() > before {
            continue;
        }
        for local in &block.let_relations {
            let node = ast.get(*local).clone();
            let symbol = &scope[&node.name];
            result.locals.insert(symbol.clone(), node.name);
            let body = bind_locals(ast, node.body, &scope, &block.span);
            let view = _relation_block_view(
                ast,
                node.span,
                symbol,
                ModuleDeclarationKind::Table,
                body,
                &[],
            )
            .expect("a closed local table");
            result.append_view(ast, &mut file, view, &mut errors);
        }
        let body = bind_locals(ast, block.body, &scope, &block.span);
        let view = _relation_block_view(ast, block.span, &block.name, block.kind, body, &[])
            .expect("a closed statement");
        result.append_view(ast, &mut file, view, &mut errors);
    }
    if !errors.is_empty() {
        errors.append(&mut result.unread);
        errors.sort_by(|a, b| source_order(a).cmp(&source_order(b)));
        return Err(errors);
    }
    result.script = ast.push(file);
    Ok(result)
}

fn local_scope(
    ast: &Ast,
    block: &BlockRelationDef,
    prefix: &str,
    names: &BTreeSet<String>,
    errors: &mut Vec<Arc<Diagnostic>>,
    unread: &mut Vec<Arc<Diagnostic>>,
) -> BTreeMap<String, String> {
    let mut scope = BTreeMap::new();
    let mut indexes = BTreeMap::new();
    let before = errors.len();
    for (i, &id) in block.let_relations.iter().enumerate() {
        let local = ast.get(id);
        if names.contains(&local.name) || indexes.insert(local.name.as_str(), i as i64).is_some() {
            errors.push(_diagnostic(
                &local.span,
                "PIE-S2001",
                &format!(
                    "Duplicate symbol name in relation namespace: {}",
                    local.name
                ),
            ));
        }
        scope.insert(local.name.clone(), format!("{prefix}{i}"));
    }
    if scope.is_empty() || errors.len() > before {
        return scope;
    }
    let mut edges = BTreeSet::new();
    let bodies =
        std::iter::once(block.body).chain(block.let_relations.iter().map(|id| ast.get(*id).body));
    for (reader, body) in (-1_i64..).zip(bodies) {
        let RelationBody::SelectBody(id) = body else {
            continue;
        };
        let b = ast.get(id);
        let SelectFrom::FromClause(from) = b.from_clause else {
            continue;
        };
        let mut bindings = indexes.clone();
        for decl in &b.naming_declarations {
            let binding = ast.get(*decl);
            if let Expr::NameExpr(name) = binding.expression
                && let Some(target) = bindings.get(ast.get(name).name.as_str()).copied()
            {
                bindings.insert(binding.name.as_str(), target);
            }
        }
        let mut record = |name: &str| {
            if let Some(target) = bindings.get(name) {
                edges.insert((reader, *target));
            }
        };
        record(&ast.get(from).source_name);
        for join in &b.join_clauses {
            record(&ast.get(*join).target_relation_name);
        }
    }
    let depths = let_depths(0..block.let_relations.len() as i64, &edges);
    for (i, &id) in (0_i64..).zip(&block.let_relations) {
        let local = ast.get(id);
        let name = &local.name;
        if let Some(&depth) = depths.get(&i).filter(|depth| **depth > LET_NESTING_LIMIT) {
            let message = format!(
                "Let relation {name} is nested {depth} query blocks deep; the limit is {LET_NESTING_LIMIT}."
            );
            errors.push(_diagnostic(&local.span, LET_NESTING_CODE, &message));
        } else if !edges.iter().any(|&(_, target)| target == i) {
            unread.push(_diagnostic(
                &local.span,
                LET_UNREAD_CODE,
                &format!("Let relation {name} is never read."),
            ));
        }
    }
    scope
}

// Introduce only aliases this body can use. The ordinary file binder
// resolves these in exactly this SELECT, preserving each authored qualifier.
fn bind_locals(
    ast: &mut Ast,
    body: RelationBody,
    scope: &BTreeMap<String, String>,
    start: &Span,
) -> RelationBody {
    let RelationBody::SelectBody(id) = body else {
        return body;
    };
    let mut node = ast.get(id).clone();
    let mut reads = BTreeSet::new();
    if let SelectFrom::FromClause(from) = node.from_clause {
        reads.insert(ast.get(from).source_name.as_str());
    }
    for join in &node.join_clauses {
        reads.insert(ast.get(*join).target_relation_name.as_str());
    }
    // Retain collisions so the ordinary binder diagnoses the authored
    // declaration and every ambiguous read at their own locations.
    for name in &node.named_windows {
        reads.insert(ast.get(*name).name.as_str());
    }
    for binding in &node.naming_declarations {
        let binding = ast.get(*binding);
        reads.insert(binding.name.as_str());
        if let Expr::NameExpr(name) = binding.expression {
            reads.insert(ast.get(name).name.as_str());
        }
    }
    let used: Vec<_> = reads
        .into_iter()
        .filter_map(|name| scope.get_key_value(name))
        .collect();
    if used.is_empty() {
        return body;
    }
    let mut aliases = Vec::new();
    for (name, private) in used {
        let span = start.clone();
        let expression = Expr::NameExpr(ast.push(NameExpr {
            span: span.clone(),
            name: private.clone(),
        }));
        aliases.push(ast.push(QueryLetDeclaration {
            span: span.clone(),
            name: name.clone(),
            expression,
            name_span: span,
        }));
    }
    aliases.append(&mut node.naming_declarations);
    node.naming_declarations = aliases;
    RelationBody::SelectBody(ast.push(node))
}

impl FileRelations {
    fn append_view(
        &mut self,
        ast: &mut Ast,
        file: &mut Script,
        view: View,
        errors: &mut Vec<Arc<Diagnostic>>,
    ) {
        let relation = match view {
            View::TableDef(id) => Definition::TableDef(id),
            View::QueryDef(id) => Definition::QueryDef(id),
            View::ValuesRelationDef(id) => {
                let checked = Arc::new(ProjectValuesRelation::new(ast, id));
                if !checked.diagnostics.is_empty() {
                    errors.extend(checked.diagnostics.iter().cloned());
                    return;
                }
                let node = ast.get(id).clone();
                if self.values.contains_key(&node.name) {
                    errors.push(_diagnostic(
                        &node.span,
                        "PIE-S2001",
                        &format!("Duplicate symbol name in relation namespace: {}", node.name),
                    ));
                    return;
                }
                self.values.insert(node.name.clone(), checked);
                values_view(ast, file, &node, &self.prefix)
            }
            View::SetRelationDef(_) => unreachable!("set bodies retain their admission diagnostic"),
        };
        file.definitions.push(relation);
    }
}

/// Use the authored header as the input schema of an identity projection.
/// The source is internal to lowering and can never name a physical table.
fn values_view(
    ast: &mut Ast,
    file: &mut Script,
    node: &ValuesRelationDef,
    prefix: &str,
) -> Definition {
    let span = node.span.clone();
    let name = format!("{prefix}values${}", node.name);
    let mut items = Vec::new();
    let mut select_items = Vec::new();
    for column in ast.get(node.body).columns.clone() {
        let col = ast.get(column).clone();
        items.push(ShapeItem::FieldDef(ast.push(FieldDef {
            span: col.span.clone(),
            name: col.name.clone(),
            type_expr: col.r#type,
            derive_expression: None,
            annotations: Vec::new(),
            ensure_clauses: Vec::new(),
        })));
        let expression = Expr::NameExpr(ast.push(NameExpr {
            span: col.span.clone(),
            name: col.name.clone(),
        }));
        // The VALUES header already names each column. A same-named
        // constant conflicts with that declaration, not an unnamed SELECT.
        select_items.push(ast.push(SelectItem {
            span: col.span,
            alias: Some(col.name),
            expression,
        }));
    }
    file.definitions
        .push(Definition::ShapeDef(ast.push(ShapeDef {
            span: span.clone(),
            name: name.clone(),
            items,
        })));
    let callee = NameOrDotted::NameExpr(ast.push(NameExpr {
        span: span.clone(),
        name: FILE_VALUES.to_owned(),
    }));
    let connector = Expr::CallExpr(ast.push(CallExpr {
        span: span.clone(),
        callee,
        arguments: Vec::new(),
        aggregate_order_by: Vec::new(),
    }));
    file.definitions
        .push(Definition::SourceDef(ast.push(SourceDef {
            span: span.clone(),
            name: name.clone(),
            shape_name: Some(name.clone()),
            connector,
        })));
    let from_clause = SelectFrom::FromClause(ast.push(FromClause {
        span: span.clone(),
        source_name: name,
        binding_name: None,
    }));
    let body = ast.push(SelectBody {
        span: span.clone(),
        from_clause,
        select_items,
        where_clause: None,
        group_by_clause: None,
        order_by_clause: None,
        limit_clause: None,
        satisfying_clause: None,
        qualify_clause: None,
        let_clause: None,
        named_windows: Vec::new(),
        join_clauses: Vec::new(),
        distinct_clause: None,
        naming_declarations: Vec::new(),
        join_filters: Vec::new(),
    });
    match _relation_block_view(
        ast,
        span,
        &node.name,
        node.kind,
        RelationBody::SelectBody(body),
        &[],
    )
    .expect("a projection of the declared header")
    {
        View::TableDef(id) => Definition::TableDef(id),
        View::QueryDef(id) => Definition::QueryDef(id),
        _ => unreachable!("SELECT view"),
    }
}
