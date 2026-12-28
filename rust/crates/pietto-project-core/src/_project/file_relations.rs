//! Single-file views of typed VALUES, set operations and closed relation lets.
//! No project discovery, imports, table contracts or filesystem identities.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    AnyExpr, Ast, BlockRelationDef, CallExpr, Definition, DottedNameExpr, Expr, FieldDef,
    FromClause, Id, LiteralExpr, LiteralValue, ModuleDeclarationKind, NameExpr, NameOrDotted,
    QueryLetDeclaration, RelationBody, Script, SelectBody, SelectFrom, SelectItem, SetOperand,
    SetOperationBody, SetOperationKind, SetRelationDef, ShapeDef, ShapeItem, SourceDef, Span,
    ValuesRelationDef,
};
use pietto_ast::syntax_admission::{
    MAX_RELATION_LETS, excess_relation_lets, recursive_let_owner, source_order,
    unadmitted_syntax_diagnostics,
};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::_generated_names::generated_name;
use pietto_semantic::ports::SemanticHooksImpl;
use pietto_semantic::semantic::generators::group_any_calls;
use pietto_semantic::semantic::inline_functions::_tree_nodes;
use pietto_semantic::semantic::member_reads::file_path_tests;
use pietto_semantic::semantic::models::without_models;
use pietto_semantic::semantic::source_connectors::{
    _callee_name, FILE_SET, FILE_VALUES, SINGLE_FILE_CONNECTORS,
};
use pietto_semantic::semantic::{relation_schemas::_projection_output_name, set_operations};
use pyvalue::{PyInt, PyStr};

use super::module_catalog::_relation_block_view;
use super::module_relation_resolution::{
    LET_NESTING_CODE, LET_NESTING_LIMIT, LET_UNREAD_CODE, WalkLayer, let_depths, let_issue_text,
    walk_layer,
};
use super::project_total_order::written_keys;
use super::project_values::{_diagnostic, ProjectValuesRelation};
use crate::py::TableDefOrQueryDefOrSetRelationDefOrValuesRelationDef as View;

pub struct FileRelations {
    pub script: Id<Script>,
    /// Private relation symbol to the author's block-local name.
    pub locals: BTreeMap<String, String>,
    pub values: BTreeMap<String, Arc<ProjectValuesRelation>>,
    /// The names of the set operations.
    sets: BTreeSet<String>,
    unread: Vec<Arc<Diagnostic>>,
    prefix: String,
}

impl FileRelations {
    fn new(script: Id<Script>) -> Self {
        Self {
            script,
            locals: BTreeMap::new(),
            values: BTreeMap::new(),
            sets: BTreeSet::new(),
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
        if self.locals.is_empty() && self.values.is_empty() && self.sets.is_empty() {
            return;
        }
        let display = |text: &mut PyStr| {
            if let Some(s) = text.as_str().filter(|s| s.contains(&self.prefix)) {
                let mut s = s.to_owned();
                for name in self.values.keys().rev() {
                    s = s.replace(&format!("{}values${name}", self.prefix), name);
                }
                for name in self.sets.iter().rev() {
                    s = s.replace(&format!("{}set${name}", self.prefix), name);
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

/// Bounded table walks remain project-only. Their private layers form a
/// UNION ALL, while a fixed point has its own RecursiveUnion operator.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn bounded_table_walk(ast: &Ast, body: RelationBody) -> bool {
    let RelationBody::SetOperationBody(id) = body else {
        return false;
    };
    let set = ast.get(id);
    set.kind != SetOperationKind::RecursiveUnion
        && set
            .operands
            .iter()
            .any(|operand| ast.get(*operand).relation_name.contains('$'))
}

/// Keep the ordinary file path, including its complete pre-admission
/// diagnostics, whenever another project-only form occurs in this file.
pub fn lower_file_relations(
    ast: &mut Ast,
    script: Id<Script>,
) -> Result<FileRelations, Vec<Arc<Diagnostic>>> {
    let mut result = FileRelations::new(script);
    let for_admission = |ast: &mut Ast, script| {
        let paths = file_path_tests(ast, script);
        without_models(ast, paths)
    };
    // A group test is not a row test in a block with local relations.
    let script = group_any_calls(ast, script);
    let admitted = for_admission(ast, script);
    // Check syntax before group conversion. An invalid group call must not
    // prevent lowering the file's otherwise valid VALUES and relation lets.
    let syntax = if script == result.script {
        admitted
    } else {
        for_admission(ast, result.script)
    };
    let authored = ast.get(script);
    let unsupported = |d: &Definition| match d {
        Definition::SourceDef(id) => !matches!(
            ast.get(*id).connector,
            Expr::CallExpr(call) if SINGLE_FILE_CONNECTORS.contains(&_callee_name(ast, call).as_str())
        ),
        Definition::BlockRelationDef(id) => {
            let lets = &ast.get(*id).let_relations;
            !lets.is_empty()
                && _tree_nodes(ast, id.raw())
                    .iter()
                    .any(|&n| ast.cast::<AnyExpr>(n).is_some())
                || lets
                    .iter()
                    .any(|item| bounded_table_walk(ast, ast.get(*item).body))
        }
        _ => false,
    };
    if !authored.definitions.iter().any(|d| {
        matches!(
            d,
            Definition::BlockRelationDef(_) | Definition::SetRelationDef(_)
        )
    }) || ast.get(admitted).definitions.iter().any(unsupported)
        || unadmitted_syntax_diagnostics(ast, syntax, false, true, &SemanticHooksImpl)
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
            Definition::SetRelationDef(id) => Some(ast.get(*id).name.clone()),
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
            errors.extend(excess_relation_lets(ast, &block));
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
            let display = recursive_let_owner(ast, &block, &node.span)
                .map_or(node.name, |owner| owner.name.clone());
            result.locals.insert(symbol.clone(), display);
            let body = bind_locals(ast, node.body, &scope, &block);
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
        let body = bind_locals(ast, block.body, &scope, &block);
        let view = _relation_block_view(ast, block.span, &block.name, block.kind, body, &[])
            .expect("a closed statement");
        result.append_view(ast, &mut file, view, &mut errors);
    }
    result.set_views(ast, &mut file, &mut errors);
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
        if let RelationBody::SetOperationBody(id) = body {
            let operands = ast.get(id).operands.iter();
            let names = operands.map(|operand| ast.get(*operand).relation_name.as_str());
            edges.extend(names.filter_map(|name| Some((reader, *indexes.get(name)?))));
        }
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
        let depth = depths.get(&i).copied().unwrap_or(0);
        if depth > LET_NESTING_LIMIT {
            let (message, at) = let_issue_text(ast, Some(block), &local.span, name, depth);
            errors.push(_diagnostic(at, LET_NESTING_CODE, &message));
        } else if !edges.iter().any(|&(_, target)| target == i) {
            let (message, at) = let_issue_text(ast, Some(block), &local.span, name, depth);
            unread.push(_diagnostic(at, LET_UNREAD_CODE, &message));
        }
    }
    scope
}

// Introduce only aliases this body can use. The ordinary file binder
// resolves these in exactly this SELECT, preserving each authored qualifier.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn bind_locals(
    ast: &mut Ast,
    body: RelationBody,
    scope: &BTreeMap<String, String>,
    block: &BlockRelationDef,
) -> RelationBody {
    if let RelationBody::SetOperationBody(id) = body {
        let mut node = ast.get(id).clone();
        for operand in &mut node.operands {
            let read = ast.get(*operand).clone();
            if let Some(private) = scope.get(&read.relation_name) {
                *operand = ast.push(SetOperand {
                    relation_name: private.clone(),
                    ..read
                });
            }
        }
        return RelationBody::SetOperationBody(ast.push(node));
    }
    let RelationBody::SelectBody(id) = body else {
        return body;
    };
    let mut node = ast.get(id).clone();
    let mut reads = BTreeSet::new();
    if let SelectFrom::FromClause(from) = node.from_clause {
        let name = ast.get(from).source_name.as_str();
        // Only the parser can read a private recursive layer. Its UNION
        // already deduplicates on vertex alone. Drop the redundant DISTINCT
        // of that projection without admitting DISTINCT over authored lets.
        if node.distinct_clause.is_some()
            && name.starts_with('$')
            && matches!(walk_layer(ast, block, name), Some(WalkLayer::Union))
        {
            node.distinct_clause = None;
        }
        reads.insert(name);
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
        let span = block.span.clone();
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
            // `set_views` writes it, once every relation that it can name is there.
            View::SetRelationDef(id) => Definition::SetRelationDef(id),
        };
        file.definitions.push(relation);
    }

    /// Each set operation as a table or query that selects every column of a source that stands
    /// for the operation (`set_operations`).
    fn set_views(&mut self, ast: &mut Ast, file: &mut Script, errors: &mut Vec<Arc<Diagnostic>>) {
        let authored = std::mem::take(&mut file.definitions);
        for definition in &authored {
            let Definition::SetRelationDef(id) = *definition else {
                file.definitions.push(*definition);
                continue;
            };
            let set = ast.get(id).clone();
            let body = ast.get(set.body).clone();
            let Some(quantifier) = body.quantifier.filter(|_| body.operands.len() > 1) else {
                errors.push(_diagnostic(
                    &body.operator_span,
                    "PIE-S2341",
                    "Set operations require explicit ALL/DISTINCT and at least two authored \
                     operands.",
                ));
                continue;
            };
            let first = self.sets.insert(set.name.clone());
            let columns = set_columns(ast, &authored, &body);
            let name = format!("{}set${}", self.prefix, set.name);
            let places = set_operations::operation(body.kind, quantifier).map(|place| {
                (
                    body.operator_span.clone(),
                    LiteralValue::Int(PyInt::from(place)),
                )
            });
            let operands = (body.operands.iter())
                .map(|operand| ast.get(*operand))
                .map(|node| {
                    let name = node.relation_name.as_str();
                    (node.span.clone(), LiteralValue::Str(name.into()))
                })
                .collect::<Vec<_>>();
            let arguments = (places.into_iter().chain(operands))
                .map(|(span, value)| Expr::LiteralExpr(ast.push(LiteralExpr { span, value })))
                .collect();
            // A second definition of one name is one error, at its view.
            if first {
                push_source(
                    ast,
                    file,
                    &body.operator_span,
                    &name,
                    None,
                    FILE_SET,
                    arguments,
                );
            }
            let view = projection(ast, &set.span, &set.name, set.kind, name, columns);
            file.definitions.push(view);
        }
    }
}

/// The names of the columns of a set operation, those of its first operand; none where that
/// operand or a name is missing, which analysis reports.
fn set_columns(ast: &Ast, definitions: &[Definition], body: &SetOperationBody) -> Vec<String> {
    let mut first = body.operands.first().copied();
    let mut seen = BTreeSet::new();
    while let Some(operand) = first {
        let name = &ast.get(operand).relation_name;
        if !seen.insert(name) {
            return Vec::new();
        }
        let named = |definition: &Definition| match definition {
            Definition::SourceDef(id) => ast.get(*id).name == *name,
            Definition::TableDef(id) => ast.get(*id).name == *name,
            Definition::QueryDef(id) => ast.get(*id).name == *name,
            Definition::SetRelationDef(id) => ast.get(*id).name == *name,
            _ => false,
        };
        let items = match definitions.iter().find(|item| named(item)) {
            Some(Definition::TableDef(id)) => &ast.get(*id).select_items,
            Some(Definition::QueryDef(id)) => &ast.get(*id).select_items,
            Some(Definition::SetRelationDef(id)) => {
                let node: &SetRelationDef = ast.get(*id);
                first = ast.get(node.body).operands.first().copied();
                continue;
            }
            Some(Definition::SourceDef(id)) => {
                let shape = ast.get(*id).shape_name.as_ref();
                let shape = definitions.iter().find_map(|item| match item {
                    Definition::ShapeDef(id) if Some(&ast.get(*id).name) == shape => Some(*id),
                    _ => None,
                });
                let fields = shape.into_iter().flat_map(|id| ast.get(id).fields());
                return fields.map(|field| ast.get(field).name.clone()).collect();
            }
            _ => return Vec::new(),
        };
        let mut names: Vec<String> = Vec::new();
        for name in items
            .iter()
            .filter_map(|item| _projection_output_name(ast, *item))
        {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        return names;
    }
    Vec::new()
}

/// A source of `connector` that names no table.
fn push_source(
    ast: &mut Ast,
    file: &mut Script,
    span: &Span,
    name: &str,
    shape_name: Option<String>,
    connector: &str,
    arguments: Vec<Expr>,
) {
    let callee = NameOrDotted::NameExpr(ast.push(NameExpr {
        span: span.clone(),
        name: connector.to_owned(),
    }));
    let connector = Expr::CallExpr(ast.push(CallExpr {
        span: span.clone(),
        callee,
        arguments,
        aggregate_order_by: Vec::new(),
        by: None,
    }));
    file.definitions
        .push(Definition::SourceDef(ast.push(SourceDef {
            span: span.clone(),
            name: name.to_owned(),
            shape_name,
            connector,
        })));
}

/// The table or query `name` that selects `columns` of the relation `source`, each by its name.
fn projection(
    ast: &mut Ast,
    span: &Span,
    name: &str,
    kind: ModuleDeclarationKind,
    source: String,
    columns: Vec<String>,
) -> Definition {
    let mut select_items = Vec::new();
    for column in columns {
        // Qualified: a constant of the file can have the name of a column.
        let expression = Expr::DottedNameExpr(ast.push(DottedNameExpr {
            span: span.clone(),
            parts: vec![source.clone(), column.clone()],
        }));
        select_items.push(ast.push(SelectItem {
            span: span.clone(),
            alias: Some(column),
            expression,
        }));
    }
    select_from(ast, span.clone(), name, kind, source, select_items)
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
    // The number of its rows, then the place of each column that is a key of them.
    let body = ast.get(node.body);
    let facts: Vec<usize> = std::iter::once(body.rows.len())
        .chain(written_keys(ast, body))
        .collect();
    let arguments = (facts.into_iter())
        .map(|fact| {
            Expr::LiteralExpr(ast.push(LiteralExpr {
                span: span.clone(),
                value: LiteralValue::Int(PyInt::from(fact)),
            }))
        })
        .collect();
    push_source(
        ast,
        file,
        &span,
        &name,
        Some(name.clone()),
        FILE_VALUES,
        arguments,
    );
    select_from(ast, span, &node.name, node.kind, name, select_items)
}

/// A table or query that selects `select_items` from the relation `source`.
fn select_from(
    ast: &mut Ast,
    span: Span,
    name: &str,
    kind: ModuleDeclarationKind,
    source: String,
    select_items: Vec<Id<SelectItem>>,
) -> Definition {
    let from_clause = SelectFrom::FromClause(ast.push(FromClause {
        span: span.clone(),
        source_name: source,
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
    match _relation_block_view(ast, span, name, kind, RelationBody::SelectBody(body), &[])
        .expect("a projection of the declared header")
    {
        View::TableDef(id) => Definition::TableDef(id),
        View::QueryDef(id) => Definition::QueryDef(id),
        _ => unreachable!("SELECT view"),
    }
}
