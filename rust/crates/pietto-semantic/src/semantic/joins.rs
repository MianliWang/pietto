//! Mirror of `pietto.semantic.joins` (`src/pietto/semantic/joins.py`, 1272 lines; Pietto 191f0eed).
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // Python signatures kept (RS-6)

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, DottedNameExpr, Expr, Id, JoinClause, NameOrDotted, NodeId,
    NodeKind, Script, ShapeDef, ShapeItem, SourceDef, Span,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::_builtin_shadows::ShadowScope;
use crate::_flat_relational_admission::availability_diagnostic;
use crate::py::{RelationDefinitionOrDiagnostic, SourceDefOrTableDefOrQueryDef};
use crate::semantic::aggregates::{
    child_expressions, contains_semantic_aggregate, first_semantic_aggregate_call,
};
use crate::semantic::existence_generators::written_read;
use crate::semantic::expressions::{
    _UNKNOWN_VALUE_TYPE, _canonical_resolved_type, Infer, TypeExpansions, TypeMap, ValueTypes,
    infer_row_expression_in, is_unknown_function_call_in, with_way,
};
use crate::semantic::model::{
    EffectiveNullability, JoinFieldRef, JoinInfo, JoinInputInfo, RelationJoinsInfo, RowField,
    RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::predicate_checks::_check_bool_expression_in;
use crate::semantic::premises::{PremiseRole, Reliance, SourceKey, rely};
use crate::semantic::relations::{_HIDING_KINDS, RelationDefinition, join_target};
use crate::semantic::relationship_predicates::RelationshipCallFailure;
use crate::semantic::set_operations::operand_names;
use crate::semantic::source_connectors::is_set;
use crate::semantic::window_stages::is_window_stage;

/// py: `semantic/joins.py:84`
pub type DerivedRelation = crate::py::TableDefOrQueryDef;

/// py: `semantic/joins.py:88`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StructuredJoin {
    pub ordinal: i64,
    pub clause: Id<JoinClause>,
    pub mode: String,
}

/// py: `semantic/joins.py:98`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JoinStructure {
    pub inputs: Vec<Arc<JoinInputInfo>>,
    pub joins: Vec<Arc<StructuredJoin>>,
}

/// py: `semantic/joins.py:106`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRows {
    pub tail: Arc<RowSchema>,
    pub on: Vec<Arc<RowSchema>>,
}

/// py: `semantic/joins.py:120`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinChecks {
    pub facts: IndexMap<DerivedRelation, Arc<RelationJoinsInfo>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub reads: Vec<Arc<Diagnostic>>,
    pub unanalysed: Vec<Span>,
    pub unexplained: Vec<(Arc<Diagnostic>, Vec<Span>)>,
    /// The keys by which each asof JOIN keeps one row.
    pub reliances: IndexMap<DerivedRelation, Vec<Reliance<SourceKey>>>,
}

/// The fields `TableDef` and `QueryDef` share that the JOIN checks read.
struct Rel<'a> {
    span: &'a Span,
    from_clause: Id<pietto_ast::ast_nodes::FromClause>,
    join_clauses: &'a [Id<JoinClause>],
    select_items: &'a [Id<pietto_ast::ast_nodes::SelectItem>],
    group_by_clause: Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
    order_by_clause: Option<Id<pietto_ast::ast_nodes::OrderByClause>>,
    where_clause: Option<Id<pietto_ast::ast_nodes::WhereClause>>,
    let_clause: Option<Id<pietto_ast::ast_nodes::LetClause>>,
    qualify_clause: Option<Id<pietto_ast::ast_nodes::QualifyClause>>,
    named_windows: &'a [Id<pietto_ast::ast_nodes::NamedWindowDeclaration>],
}

fn rel(ast: &Ast, definition: DerivedRelation) -> Rel<'_> {
    macro_rules! view {
        ($node:expr) => {{
            let node = $node;
            Rel {
                span: &node.span,
                from_clause: node.from_clause,
                join_clauses: &node.join_clauses,
                select_items: &node.select_items,
                group_by_clause: node.group_by_clause,
                order_by_clause: node.order_by_clause,
                where_clause: node.where_clause,
                let_clause: node.let_clause,
                qualify_clause: node.qualify_clause,
                named_windows: &node.named_windows,
            }
        }};
    }
    match definition {
        DerivedRelation::TableDef(id) => view!(ast.get(id)),
        DerivedRelation::QueryDef(id) => view!(ast.get(id)),
    }
}

fn from_name(ast: &Ast, definition: DerivedRelation) -> String {
    let from = ast.get(rel(ast, definition).from_clause);
    from.binding_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| from.source_name.clone())
}

pub(crate) fn relation_of(definition: Definition) -> Option<SourceDefOrTableDefOrQueryDef> {
    match definition {
        Definition::SourceDef(id) => Some(SourceDefOrTableDefOrQueryDef::SourceDef(id)),
        Definition::TableDef(id) => Some(SourceDefOrTableDefOrQueryDef::TableDef(id)),
        Definition::QueryDef(id) => Some(SourceDefOrTableDefOrQueryDef::QueryDef(id)),
        _ => None,
    }
}

fn relation_name(ast: &Ast, relation: &SourceDefOrTableDefOrQueryDef) -> String {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => ast.get(*id).name.clone(),
        SourceDefOrTableDefOrQueryDef::TableDef(id) => ast.get(*id).name.clone(),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => ast.get(*id).name.clone(),
    }
}

fn relation_raw(relation: &SourceDefOrTableDefOrQueryDef) -> NodeId {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::TableDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => id.raw(),
    }
}

fn from_definition(relation: RelationDefinition) -> SourceDefOrTableDefOrQueryDef {
    match relation {
        RelationDefinition::SourceDef(id) => SourceDefOrTableDefOrQueryDef::SourceDef(id),
        RelationDefinition::TableDef(id) => SourceDefOrTableDefOrQueryDef::TableDef(id),
        RelationDefinition::QueryDef(id) => SourceDefOrTableDefOrQueryDef::QueryDef(id),
    }
}

fn derived_of(relation: &SourceDefOrTableDefOrQueryDef) -> Option<DerivedRelation> {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(_) => None,
        SourceDefOrTableDefOrQueryDef::TableDef(id) => Some(DerivedRelation::TableDef(*id)),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => Some(DerivedRelation::QueryDef(*id)),
    }
}

/// The row of a relation (the Python `schema_of` closure).
pub type SchemaOf<'a> = dyn Fn(&SourceDefOrTableDefOrQueryDef) -> Arc<RowSchema> + 'a;

fn schema_lookup<'a>(
    source_row_schemas: &'a IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &'a IndexMap<DerivedRelation, Arc<RowSchema>>,
) -> impl Fn(&SourceDefOrTableDefOrQueryDef) -> Arc<RowSchema> + 'a {
    move |relation| match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => source_row_schemas[id].clone(),
        other => relation_row_schemas[&derived_of(other).expect("a derived relation")].clone(),
    }
}

fn unknown_row() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        is_unknown: true,
        ..RowSchema::default()
    })
}

fn index(ordinal: i64) -> usize {
    usize::try_from(ordinal).expect("an input ordinal")
}

/// py: `semantic/joins.py:137`
pub fn build_join_structures(
    ast: &Ast,
    script: Id<Script>,
    relation_symbols: &IndexMap<String, Definition>,
) -> (
    IndexMap<DerivedRelation, Arc<JoinStructure>>,
    IndexMap<Id<JoinClause>, RelationDefinition>,
    Vec<Arc<Diagnostic>>,
) {
    let mut structures = IndexMap::new();
    let mut targets = IndexMap::new();
    let mut diagnostics = Vec::new();
    let names = OnceCell::new();
    for &item in &ast.get(script).definitions {
        let Some(definition) = DerivedRelation::of(item) else {
            continue;
        };
        if rel(ast, definition).join_clauses.is_empty() {
            continue;
        }
        let mut found: Vec<Arc<Diagnostic>> = Vec::new();
        let structure = _structure(
            ast,
            definition,
            relation_symbols,
            &mut found,
            &mut targets,
            &names,
        );
        found.extend(_window_diagnostics(ast, definition));
        found.extend(_grouping_diagnostics(ast, definition));
        let clean = found.is_empty();
        diagnostics.extend(found);
        if let Some(structure) = structure
            && clean
        {
            structures.insert(definition, Arc::new(structure));
        }
    }
    (structures, targets, diagnostics)
}

/// py: `semantic/joins.py:179`
pub fn _structure(
    ast: &Ast,
    definition: DerivedRelation,
    relation_symbols: &IndexMap<String, Definition>,
    found: &mut Vec<Arc<Diagnostic>>,
    targets: &mut IndexMap<Id<JoinClause>, RelationDefinition>,
    names: &OnceCell<DeclaredNames>,
) -> Option<JoinStructure> {
    let rel = rel(ast, definition);
    let from = from_name(ast, definition);
    let from_relation = relation_symbols
        .get(&ast.get(rel.from_clause).source_name)
        .and_then(|item| relation_of(*item));
    // A FROM input that names no relation already has its own error.
    let mut inputs: Vec<Option<Arc<JoinInputInfo>>> = vec![from_relation.map(|relation| {
        Arc::new(JoinInputInfo {
            ordinal: 0,
            binding: from.clone(),
            relation,
            clause: None,
            visible: true,
        })
    })];
    let mut joins: Vec<Arc<StructuredJoin>> = Vec::new();
    for (position, &clause) in rel.join_clauses.iter().enumerate() {
        let ordinal = position + 1;
        let node = ast.get(clause);
        let mut opened: Vec<Option<Arc<Diagnostic>>> = Vec::new();
        let resolved = match join_target(ast, clause, relation_symbols) {
            RelationDefinitionOrDiagnostic::Diagnostic(diagnostic) => {
                found.push(diagnostic);
                inputs.push(None);
                false
            }
            RelationDefinitionOrDiagnostic::RelationDefinition(target) => {
                targets.insert(clause, target);
                let relation = from_definition(target);
                inputs.push(Some(Arc::new(JoinInputInfo {
                    ordinal: i64::try_from(ordinal).expect("an ordinal"),
                    binding: node.target_binding_name.clone(),
                    relation: relation.clone(),
                    clause: Some(clause),
                    visible: !_HIDING_KINDS.contains(&node.kind),
                })));
                if ordinal == 1
                    && let Some(first) = &inputs[0]
                {
                    opened.push(_unknown_fields_diagnostic(
                        ast,
                        clause,
                        &first.relation,
                        &from,
                        relation_symbols,
                    ));
                }
                opened.push(_unknown_fields_diagnostic(
                    ast,
                    clause,
                    &relation,
                    &node.target_relation_name,
                    relation_symbols,
                ));
                // A self-join of a source without a shape says so for each input.
                found.extend(opened.iter().flatten().cloned());
                true
            }
        };
        let named = _binding_name_diagnostic(ast, definition, ordinal, names);
        let combined = _combination_diagnostic(ast, clause, &rel.join_clauses[..ordinal - 1]);
        found.extend(named.iter().chain(combined.iter()).cloned());
        if !resolved || opened.iter().any(Option::is_some) || combined.is_some() {
            continue;
        }
        if node.on_clause.is_none() && node.kind != AuthoredJoinKind::Cross {
            // A FROM input that names no relation already has its own error.
            if let Some(first) = &inputs[0] {
                found.push(_without_on_diagnostic(ast, clause, first));
            }
            continue;
        }
        // A JOIN reads the accumulated row rooted at the FROM input.
        joins.push(Arc::new(StructuredJoin {
            ordinal: i64::try_from(ordinal).expect("an ordinal"),
            clause,
            mode: if node.kind == AuthoredJoinKind::Cross {
                "M5"
            } else {
                "M3"
            }
            .to_owned(),
        }));
    }
    let complete: Vec<Arc<JoinInputInfo>> = inputs.iter().flatten().cloned().collect();
    if joins.len() != rel.join_clauses.len() || complete.len() != inputs.len() {
        return None;
    }
    Some(JoinStructure {
        inputs: complete,
        joins,
    })
}

/// py: `semantic/joins.py:262`
#[must_use]
pub fn _visible_before(ast: &Ast, definition: DerivedRelation, ordinal: i64) -> Vec<i64> {
    let clauses = rel(ast, definition).join_clauses;
    std::iter::once(0)
        .chain(
            clauses[..index(ordinal - 1)]
                .iter()
                .enumerate()
                .filter(|(_, clause)| !_HIDING_KINDS.contains(&ast.get(**clause).kind))
                .map(|(position, _)| i64::try_from(position + 1).expect("an ordinal")),
        )
        .collect()
}

/// py: `semantic/joins.py:273`
#[must_use]
pub fn _without_on_diagnostic(
    ast: &Ast,
    clause: Id<JoinClause>,
    source: &JoinInputInfo,
) -> Arc<Diagnostic> {
    let node = ast.get(clause);
    let message = if node.asof {
        crate::_asof_join::missing_on_message(&source.binding, &node.target_binding_name)
    } else {
        format!(
            "JOIN {}: write `on` with the condition that matches {} to {}",
            node.target_binding_name, source.binding, node.target_relation_name
        )
    };
    _diagnostic(&node.span, "PIE-S2335", &message)
}

/// The first source without a shape that `relation` reads: the fields of `relation` are not known.
pub(crate) fn source_without_shape(
    ast: &Ast,
    relation: &SourceDefOrTableDefOrQueryDef,
    relation_symbols: &IndexMap<String, Definition>,
) -> Option<Id<SourceDef>> {
    _reads(ast, relation, relation_symbols)
        .into_iter()
        .find_map(|item| match item {
            SourceDefOrTableDefOrQueryDef::SourceDef(id)
                if ast.get(id).shape_name.is_none() && !is_set(ast, id) =>
            {
                Some(id)
            }
            _ => None,
        })
}

/// py: `semantic/joins.py:288`
#[must_use]
pub fn _unknown_fields_diagnostic(
    ast: &Ast,
    clause: Id<JoinClause>,
    relation: &SourceDefOrTableDefOrQueryDef,
    name: &str,
    relation_symbols: &IndexMap<String, Definition>,
) -> Option<Arc<Diagnostic>> {
    let root = source_without_shape(ast, relation, relation_symbols)?;
    Some(availability_diagnostic(
        &ast.get(clause).span,
        format!(
            "A JOIN over {name}, whose fields are not known, is not available in single files yet; \
             give source {} a shape.",
            ast.get(root).name
        ),
    ))
}

/// py: `semantic/joins.py:314`
#[must_use]
pub fn _reads(
    ast: &Ast,
    relation: &SourceDefOrTableDefOrQueryDef,
    relation_symbols: &IndexMap<String, Definition>,
) -> Vec<SourceDefOrTableDefOrQueryDef> {
    let mut out = Vec::new();
    let mut pending = vec![relation.clone()];
    let mut seen: HashSet<NodeId> = HashSet::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(relation_raw(&current)) {
            continue;
        }
        out.push(current.clone());
        let names: Vec<&str> = match (&current, derived_of(&current)) {
            (_, Some(definition)) => {
                let rel = rel(ast, definition);
                std::iter::once(&*ast.get(rel.from_clause).source_name)
                    .chain(
                        rel.join_clauses
                            .iter()
                            .map(|&clause| &*ast.get(clause).target_relation_name),
                    )
                    .collect()
            }
            (SourceDefOrTableDefOrQueryDef::SourceDef(source), None) => {
                operand_names(ast, *source).map(|(_, name)| name).collect()
            }
            _ => continue,
        };
        pending.extend(names.into_iter().rev().filter_map(|name| {
            relation_symbols
                .get(name)
                .and_then(|item| relation_of(*item))
        }));
    }
    out
}

/// The names that the files of an arena declare, each with its places and whether only the query
/// around that place sees it, for the name of a second read.
pub type DeclaredNames = HashMap<String, Vec<(Span, bool)>>;

/// Every declared name of `ast` that a `let` for a relation may not have, found in one pass: a file
/// with many errors looks here once.
#[must_use]
pub fn declared_names(ast: &Ast) -> DeclaredNames {
    let mut names = DeclaredNames::new();
    for raw in ast.ids() {
        let node = ast.node(raw);
        let (name, of_query) = match node.kind() {
            NodeKind::SourceDef
            | NodeKind::TableDef
            | NodeKind::QueryDef
            | NodeKind::SetRelationDef
            | NodeKind::BlockRelationDef
            | NodeKind::LetRelationDef
            | NodeKind::ConstantDef => (node.text_field("name"), false),
            NodeKind::ImportItem => {
                let local = (node.text_field("local_name")).filter(|name| !name.is_empty());
                (local.or_else(|| node.text_field("exported_name")), false)
            }
            NodeKind::LetBinding
            | NodeKind::NamedWindowDeclaration
            | NodeKind::QueryLetDeclaration
            | NodeKind::QueryParameter => (node.text_field("name"), true),
            _ => continue,
        };
        if let (Some(name), Some(at)) = (name, node.span()) {
            (names.entry(name.to_owned()).or_default()).push((at.clone(), of_query));
        }
    }
    names
}

/// py: `semantic/joins.py:341`
#[must_use]
pub fn _binding_name_diagnostic(
    ast: &Ast,
    definition: DerivedRelation,
    ordinal: usize,
    names: &OnceCell<DeclaredNames>,
) -> Option<Arc<Diagnostic>> {
    binding_name_diagnostic(ast, definition, ordinal, true, names)
}

/// The error of the JOIN `ordinal` whose input has the name of an earlier one, `at_it` where the
/// message stands at that JOIN.
fn binding_name_diagnostic(
    ast: &Ast,
    definition: DerivedRelation,
    ordinal: usize,
    at_it: bool,
    names: &OnceCell<DeclaredNames>,
) -> Option<Arc<Diagnostic>> {
    let rel = rel(ast, definition);
    let clause = ast.get(rel.join_clauses[ordinal - 1]);
    let name = &clause.target_binding_name;
    let from = from_name(ast, definition);
    let bindings = || (rel.join_clauses.iter()).map(|&item| &ast.get(item).target_binding_name);
    // Every JOIN asks this, and few repeat a name.
    if *name != from && bindings().take(ordinal - 1).all(|own| own != name) {
        return None;
    }
    let (message, place) = if *name == from {
        (
            format!("JOIN binding cannot have the FROM input's name: {name}"),
            format!("the JOIN of `{name}`"),
        )
    } else {
        (
            format!("Duplicate JOIN binding name: {name}"),
            format!("the second JOIN of `{name}`"),
        )
    };
    let declared = names.get_or_init(|| declared_names(ast));
    let taken = |other: &String| {
        *other == from
            || bindings().any(|own| own == other)
            || (declared.get(other).into_iter().flatten()).any(|(at, of_query)| {
                at.path == rel.span.path
                    && (!of_query || crate::semantic::expressions::encloses(rel.span, at))
            })
    };
    // Each repeated input of the query gets a name of its own.
    let mut read = HashSet::from([&from]);
    let earlier = (bindings().take(ordinal - 1))
        .filter(|own| !read.insert(own))
        .count();
    let other = std::iter::once("other".to_owned())
        .chain((2..).map(|number| format!("other{number}")))
        .filter(|other| !taken(other))
        .nth(earlier)?;
    let relation = &clause.target_relation_name;
    let diagnostic = _diagnostic(
        clause.target_binding_span.as_ref().unwrap_or(&clause.span),
        "PIE-S2335",
        &message,
    );
    let join = if at_it {
        format!("before that JOIN, join `{other}`")
    } else {
        format!("before {place}, join `{other}` there")
    };
    let way = format!(
        "a second read of a relation needs its own name: write `let {other} = {relation}` {join} and \
         read its fields as `{other}.x`"
    );
    Some(with_way(diagnostic, Some(way)))
}

/// The error of a name that two inputs of `definition` have, one of which is the FROM input or an
/// input up to the JOIN `ordinal`: a project resolves neither, and stops at that JOIN. It is that
/// JOIN's own name where it repeats one, else the first that is repeated.
#[must_use]
pub fn repeated_binding(
    ast: &Ast,
    definition: DerivedRelation,
    ordinal: usize,
    names: &OnceCell<DeclaredNames>,
) -> Option<Arc<Diagnostic>> {
    let own = _binding_name_diagnostic(ast, definition, ordinal, names);
    own.or_else(|| {
        let from = from_name(ast, definition);
        let mut read = HashSet::from([&from]);
        let clauses = rel(ast, definition).join_clauses.iter();
        let mut bindings = clauses
            .map(|&item| &ast.get(item).target_binding_name)
            .enumerate();
        // One behind that JOIN counts where it repeats a name up to it.
        let (at, _) = bindings.find(|&(at, name)| {
            if at < ordinal {
                !read.insert(name)
            } else {
                read.contains(name)
            }
        })?;
        binding_name_diagnostic(ast, definition, at + 1, false, names)
    })
}

/// py: `semantic/joins.py:363`
#[must_use]
pub fn _combination_diagnostic(
    ast: &Ast,
    clause: Id<JoinClause>,
    earlier: &[Id<JoinClause>],
) -> Option<Arc<Diagnostic>> {
    let node = ast.get(clause);
    if node.asof && !crate::_asof_join::ASOF_KINDS.contains(&node.kind) {
        return Some(_diagnostic(
            &node.span,
            "PIE-S2336",
            crate::_asof_join::ASOF_KIND_MESSAGE,
        ));
    }
    if node.asof && earlier.iter().any(|&item| ast.get(item).asof) {
        return Some(_diagnostic(
            &node.span,
            "PIE-S2336",
            crate::_asof_join::ASOF_SECOND_MESSAGE,
        ));
    }
    if node.kind == AuthoredJoinKind::Cross && node.on_clause.is_some() {
        return Some(_diagnostic(
            &node.span,
            "PIE-S2336",
            "CROSS JOIN cannot have ON or VIA.",
        ));
    }
    None
}

/// py: `semantic/joins.py:380`
#[must_use]
pub fn _window_diagnostics(_ast: &Ast, _definition: DerivedRelation) -> Vec<Arc<Diagnostic>> {
    Vec::new()
}

/// py: `semantic/joins.py:386`
#[must_use]
pub fn _grouping_diagnostics(ast: &Ast, definition: DerivedRelation) -> Vec<Arc<Diagnostic>> {
    let rel = rel(ast, definition);
    let aggregates: Vec<bool> = rel
        .select_items
        .iter()
        .map(|&item| first_semantic_aggregate_call(ast, ast.get(item).expression).is_some())
        .collect();
    let Some(order) = rel.order_by_clause else {
        return Vec::new();
    };
    if rel.group_by_clause.is_some()
        || aggregates.is_empty()
        || !aggregates.iter().all(|&item| item)
    {
        return Vec::new();
    }
    vec![availability_diagnostic(
        &ast.get(order).span,
        "ORDER BY is not available after an ungrouped aggregate over JOIN rows: the result has one row; \
         remove `order by`.",
    )]
}

/// py: `semantic/joins.py:411`
#[must_use]
pub fn join_rows(
    ast: &Ast,
    structure: &JoinStructure,
    schema_of: &SchemaOf<'_>,
) -> Option<JoinRows> {
    let schemas = _input_schemas(structure, schema_of)?;
    Some(_joined_rows(ast, structure, &schemas, true))
}

/// py: `semantic/joins.py:431`
#[must_use]
pub fn join_input_row(
    ast: &Ast,
    structure: &JoinStructure,
    schema_of: &SchemaOf<'_>,
) -> Arc<RowSchema> {
    match _input_schemas(structure, schema_of) {
        None => unknown_row(),
        Some(schemas) => _joined_rows(ast, structure, &schemas, false).tail,
    }
}

/// py: `semantic/joins.py:447`
#[must_use]
pub fn joined_input_rows(
    ast: &Ast,
    definitions: &[Definition],
    structures: &IndexMap<DerivedRelation, Arc<JoinStructure>>,
    source_row_schemas: &IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<DerivedRelation, Arc<RowSchema>>,
) -> IndexMap<DerivedRelation, Arc<RowSchema>> {
    let schema_of = schema_lookup(source_row_schemas, relation_row_schemas);
    definitions
        .iter()
        .filter_map(|&item| DerivedRelation::of(item))
        .filter(|&definition| !rel(ast, definition).join_clauses.is_empty())
        .map(|definition| {
            let row = match structures.get(&definition) {
                Some(structure) => join_input_row(ast, structure, &schema_of),
                None => unknown_row(),
            };
            (definition, row)
        })
        .collect()
}

/// py: `semantic/joins.py:477`
#[must_use]
pub fn _input_schemas(
    structure: &JoinStructure,
    schema_of: &SchemaOf<'_>,
) -> Option<Vec<Arc<RowSchema>>> {
    let schemas: Vec<Arc<RowSchema>> = structure
        .inputs
        .iter()
        .map(|item| schema_of(&item.relation))
        .collect();
    if schemas.iter().any(|schema| schema.is_unknown) {
        return None;
    }
    Some(schemas)
}

/// py: `semantic/joins.py:487`
#[must_use]
pub fn _joined_rows(
    ast: &Ast,
    structure: &JoinStructure,
    schemas: &[Arc<RowSchema>],
    on: bool,
) -> JoinRows {
    let inputs = _Inputs::of(structure, schemas);
    let mut extended: HashSet<i64> = HashSet::new();
    let mut proven: HashSet<(i64, String)> = HashSet::new();
    let mut scope: Vec<i64> = vec![0];
    let mut on_rows: Vec<Arc<RowSchema>> = Vec::new();
    let row = |ordinals: &[i64],
               extended: &HashSet<i64>,
               proven: &HashSet<(i64, String)>|
     -> Arc<RowSchema> {
        let mut fields: IndexMap<String, Arc<RowField>> = IndexMap::new();
        for &ordinal in ordinals {
            let binding = &structure.inputs[index(ordinal)].binding;
            for (name, field) in &schemas[index(ordinal)].fields {
                let key = format!("{binding}.{name}");
                let nullability = if extended.contains(&ordinal) {
                    EffectiveNullability::Nullable
                } else if proven.contains(&(ordinal, name.clone())) {
                    EffectiveNullability::NonNull
                } else {
                    field.nullability
                };
                fields.insert(
                    key.clone(),
                    Arc::new(RowField {
                        name: key,
                        resolved_type: field.resolved_type.clone(),
                        nullability,
                        definition: field.definition,
                        elements: None,
                        digits: field.digits,
                    }),
                );
            }
        }
        Arc::new(RowSchema {
            fields,
            is_unknown: false,
            joined: true,
        })
    };
    for join in &structure.joins {
        let target = join.ordinal;
        let kind = ast.get(join.clause).kind;
        if on {
            let mut ordinals = scope.clone();
            ordinals.push(target);
            on_rows.push(row(&ordinals, &extended, &proven));
        }
        extended.extend(_null_extends(kind, target, &scope));
        if kind == AuthoredJoinKind::Inner {
            proven.extend(_null_proofs(ast, join, &inputs));
        }
        if !_HIDING_KINDS.contains(&kind) {
            scope.push(target);
        }
    }
    JoinRows {
        tail: row(&scope, &extended, &proven),
        on: on_rows,
    }
}

/// py: `semantic/joins.py:539`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _Inputs {
    pub infos: Vec<Arc<JoinInputInfo>>,
    pub schemas: Vec<Arc<RowSchema>>,
    pub ordinals: IndexMap<String, i64>,
    pub owners: IndexMap<String, Vec<i64>>,
}

impl _Inputs {
    /// py: line 548
    #[must_use]
    pub fn of(structure: &JoinStructure, schemas: &[Arc<RowSchema>]) -> Self {
        let mut owners: IndexMap<String, Vec<i64>> = IndexMap::new();
        for (ordinal, schema) in schemas.iter().enumerate() {
            for name in schema.fields.keys() {
                owners
                    .entry(name.clone())
                    .or_default()
                    .push(i64::try_from(ordinal).expect("an ordinal"));
            }
        }
        Self {
            infos: structure.inputs.clone(),
            schemas: schemas.to_vec(),
            ordinals: structure
                .inputs
                .iter()
                .map(|item| (item.binding.clone(), item.ordinal))
                .collect(),
            owners,
        }
    }

    /// py: line 560
    #[must_use]
    pub fn readable(&self, ordinal: i64, join: Option<i64>) -> bool {
        if Some(ordinal) == join {
            return true;
        }
        let visible = self.infos[index(ordinal)].visible;
        match join {
            None => visible,
            Some(join) => visible && ordinal < join,
        }
    }
}

/// py: `semantic/joins.py:571`
#[must_use]
pub fn _null_extends(kind: AuthoredJoinKind, target: i64, earlier: &[i64]) -> Vec<i64> {
    match kind {
        AuthoredJoinKind::Left => vec![target],
        AuthoredJoinKind::Right => earlier.to_vec(),
        AuthoredJoinKind::Full => earlier.iter().copied().chain([target]).collect(),
        _ => Vec::new(),
    }
}

/// py: `semantic/joins.py:586`
#[must_use]
pub fn _null_proofs(ast: &Ast, join: &StructuredJoin, inputs: &_Inputs) -> HashSet<(i64, String)> {
    let mut proven = HashSet::new();
    if let Some(on_clause) = ast.get(join.clause).on_clause {
        for conjunct in _conjuncts(ast, ast.get(on_clause).expression) {
            let operands = match conjunct {
                Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
                Expr::IsNullExpr(id) if ast.get(id).negated => vec![ast.get(id).value],
                _ => vec![conjunct],
            };
            for operand in operands {
                if let Some(leaf) = leaf_of(operand)
                    && let Read::One(read) = _read(ast, leaf, inputs, Some(join.ordinal), None)
                {
                    proven.insert((read.input, read.field.clone()));
                }
            }
        }
    }
    proven
}

/// py: `semantic/joins.py:606`
#[must_use]
pub fn _conjuncts(ast: &Ast, expression: Expr) -> Vec<Expr> {
    let mut conjuncts = Vec::new();
    let mut pending = vec![expression];
    while let Some(current) = pending.pop() {
        match current {
            Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                pending.extend([ast.get(id).right, ast.get(id).left]);
            }
            _ => conjuncts.push(current),
        }
    }
    conjuncts
}

fn leaf_of(expression: Expr) -> Option<NameOrDotted> {
    match expression {
        Expr::NameExpr(id) => Some(NameOrDotted::NameExpr(id)),
        Expr::DottedNameExpr(id) => Some(NameOrDotted::DottedNameExpr(id)),
        _ => None,
    }
}

fn leaf_expr(leaf: NameOrDotted) -> Expr {
    match leaf {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// What `_read` finds: one field, the candidates of a bare name that is not one field
/// (none when no binding has it), or nothing for a dotted read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    One(Arc<JoinFieldRef>),
    Many(Vec<Arc<JoinFieldRef>>),
    Nothing,
}

/// py: `semantic/joins.py:620`
#[must_use]
pub fn _read(
    ast: &Ast,
    leaf: NameOrDotted,
    inputs: &_Inputs,
    join: Option<i64>,
    binder: Option<&str>,
) -> Read {
    match leaf {
        NameOrDotted::NameExpr(id) => {
            let name = &ast.get(id).name;
            // A missing field cannot fall back to the row hidden by the generator.
            // A field on both rows keeps the prefix condition's ambiguity.
            let hidden = binder.filter(|_| {
                join.is_some_and(|target| !inputs.schemas[index(target)].fields.contains_key(name))
            });
            let candidates: Vec<Arc<JoinFieldRef>> = inputs
                .owners
                .get(name)
                .into_iter()
                .flatten()
                .filter(|&&ordinal| inputs.readable(ordinal, join))
                .filter(|&&ordinal| Some(inputs.infos[index(ordinal)].binding.as_str()) != hidden)
                .map(|&ordinal| {
                    Arc::new(JoinFieldRef {
                        input: ordinal,
                        field: name.clone(),
                    })
                })
                .collect();
            if candidates.len() == 1 {
                Read::One(candidates[0].clone())
            } else {
                Read::Many(candidates)
            }
        }
        NameOrDotted::DottedNameExpr(id) => {
            if let [binding, name] = ast.get(id).parts.as_slice()
                && let Some(&ordinal) = inputs.ordinals.get(binding)
                && inputs.readable(ordinal, join)
                && inputs.schemas[index(ordinal)].fields.contains_key(name)
            {
                return Read::One(Arc::new(JoinFieldRef {
                    input: ordinal,
                    field: name.clone(),
                }));
            }
            Read::Nothing
        }
    }
}

/// py: `semantic/joins.py:647`
pub fn check_join_semantics(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    structures: &IndexMap<DerivedRelation, Arc<JoinStructure>>,
    relation_symbols: &IndexMap<String, Definition>,
    source_row_schemas: &IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
    relation_row_schemas: &IndexMap<DerivedRelation, Arc<RowSchema>>,
    expression_value_types: &mut ValueTypes,
    type_expansions: &TypeExpansions,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
    any_binders: Option<&IndexMap<String, String>>,
    type_symbols: Option<&IndexMap<String, Definition>>,
) -> JoinChecks {
    let schema_of = schema_lookup(source_row_schemas, relation_row_schemas);
    let rows: IndexMap<DerivedRelation, Option<JoinRows>> = structures
        .iter()
        .map(|(definition, structure)| (*definition, join_rows(ast, structure, &schema_of)))
        .collect();
    let mut facts = IndexMap::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut reads: IndexMap<Arc<SourceLocation>, Arc<Diagnostic>> = IndexMap::new();
    let mut unanalysed: Vec<Span> = Vec::new();
    let mut unexplained: Vec<(Arc<Diagnostic>, Vec<Span>)> = Vec::new();
    let mut reliances: IndexMap<DerivedRelation, Vec<Reliance<SourceKey>>> = IndexMap::new();
    let empty_binders = IndexMap::new();
    let empty_symbols = IndexMap::new();
    for item in ast.get(script).definitions.clone() {
        let Some(definition) = DerivedRelation::of(item) else {
            continue;
        };
        if rel(ast, definition).join_clauses.is_empty() {
            continue;
        }
        let structure = structures.get(&definition);
        let joined = rows.get(&definition).cloned().flatten();
        let (Some(structure), Some(joined)) = (structure, joined) else {
            // The private relations of a query have its place, and their errors say why.
            let clauses = rel(ast, definition).join_clauses.iter();
            let mut names = clauses.map(|join| &ast.get(*join).target_relation_name);
            if !names.any(|name| is_window_stage(name)) {
                unanalysed.push(rel(ast, definition).span.clone());
            }
            if let Some(structure) = structure {
                let relation = match definition {
                    DerivedRelation::TableDef(id) => SourceDefOrTableDefOrQueryDef::TableDef(id),
                    DerivedRelation::QueryDef(id) => SourceDefOrTableDefOrQueryDef::QueryDef(id),
                };
                let upstream: Vec<SourceDefOrTableDefOrQueryDef> =
                    _reads(ast, &relation, relation_symbols)
                        .into_iter()
                        .skip(1)
                        .collect();
                // A structured upstream relation whose row is unknown either
                // is explained the same way or reports this itself.
                let explained = upstream
                    .iter()
                    .filter_map(derived_of)
                    .any(|derived| structures.contains_key(&derived) && rows[&derived].is_none());
                if !explained {
                    let spans = upstream
                        .iter()
                        .map(|relation| crate::py::span(ast, relation_raw(relation)).clone())
                        .collect();
                    unexplained.push((
                        _unknown_row_diagnostic(ast, definition, structure, &schema_of),
                        spans,
                    ));
                }
            }
            continue;
        };
        let info = _relation_joins(
            ast,
            shadows,
            definition,
            structure,
            &joined,
            &schema_of,
            expression_value_types,
            type_expansions,
            &mut diagnostics,
            &mut reads,
            failed_relationship_calls,
            any_binders.unwrap_or(&empty_binders),
            type_symbols.unwrap_or(&empty_symbols),
            reliances.entry(definition).or_default(),
        );
        if let Some(info) = info {
            facts.insert(definition, Arc::new(info));
        }
    }
    JoinChecks {
        facts,
        diagnostics,
        reads: reads.into_values().collect(),
        unanalysed,
        unexplained,
        reliances,
    }
}

fn fail(
    ast: &Ast,
    reads: &mut IndexMap<Arc<SourceLocation>, Arc<Diagnostic>>,
    clean: &mut bool,
    leaf: NameOrDotted,
    code: &str,
    message: String,
    suggestion: Option<String>,
) {
    *clean = false;
    let location = _location(crate::py::span(ast, leaf.raw()));
    reads.entry(location.clone()).or_insert_with(|| {
        Arc::new(Diagnostic::new(
            code,
            Severity::Error,
            message,
            location,
            suggestion.map(pyvalue::PyStr::from),
        ))
    });
}

/// The refusal of `leaf`, which several inputs have as `fields`.
#[must_use]
pub fn ambiguous_field(ast: &Ast, leaf: impl Into<NameOrDotted>, fields: &str) -> String {
    let leaf = leaf.into();
    let name = _text(ast, leaf);
    let of_a_row = matches!(leaf, NameOrDotted::NameExpr(id) if {
        // `o.f` of a generator over the group stands as `f` at its place.
        let at = &ast.get(id).span;
        at.line == at.end_line && at.column as usize + name.chars().count() < at.end_column as usize
    });
    if of_a_row {
        format!(
            "Ambiguous field: {name}; a generator over the group names no input, so read {fields} \
             in a conditional, as `sum(VALUE if TEST else None)`"
        )
    } else {
        format!("Ambiguous field: {name}; write {fields}")
    }
}

/// py: `semantic/joins.py:735`
pub fn _relation_joins(
    ast: &mut Ast,
    shadows: &ShadowScope,
    definition: DerivedRelation,
    structure: &JoinStructure,
    rows: &JoinRows,
    schema_of: &SchemaOf<'_>,
    expression_value_types: &mut ValueTypes,
    type_expansions: &TypeExpansions,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    reads: &mut IndexMap<Arc<SourceLocation>, Arc<Diagnostic>>,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
    any_binders: &IndexMap<String, String>,
    type_symbols: &IndexMap<String, Definition>,
    reliances: &mut Vec<Reliance<SourceKey>>,
) -> Option<RelationJoinsInfo> {
    let inputs = &structure.inputs;
    let schemas: Vec<Arc<RowSchema>> = inputs
        .iter()
        .map(|item| schema_of(&item.relation))
        .collect();
    let found_inputs = _Inputs::of(structure, &schemas);
    let mut field_reads: IndexMap<Expr, Arc<JoinFieldRef>> = IndexMap::new();
    let mut clean = true;
    let failed_ids: HashSet<NodeId> = failed_relationship_calls
        .iter()
        .map(|failure| failure.expression.raw())
        .collect();
    for leaf in _leaves(ast, &_tail_expressions(ast, definition), &failed_ids) {
        match _read(ast, leaf, &found_inputs, None, None) {
            Read::One(read) => {
                field_reads.insert(leaf_expr(leaf), read);
            }
            Read::Many(candidates) if !candidates.is_empty() => {
                let message = ambiguous_field(ast, leaf, &_or_list(&candidates, inputs));
                fail(ast, reads, &mut clean, leaf, "PIE-S2335", message, None);
            }
            _ => {
                let NameOrDotted::DottedNameExpr(dotted) = leaf else {
                    continue;
                };
                let mut message = format!("Unknown field: {}", _text(ast, leaf));
                let parts = &ast.get(dotted).parts;
                let (qualifier, field) = if parts.len() == 2 {
                    (parts[0].clone(), parts[1].clone())
                } else {
                    (String::new(), String::new())
                };
                let mut suggestion = None;
                let bound = inputs.iter().position(|item| item.binding == qualifier);
                // Python's `o.placed_at.year`, and `placed_at.year` of one input's field.
                let way = crate::semantic::expressions::read_way(parts, |receiver| {
                    let (binding, name) = match receiver {
                        [name] => (None, name),
                        [binding, name] => (Some(binding), name),
                        _ => return None,
                    };
                    let mut fields = (inputs.iter().zip(&schemas))
                        .filter(|(item, _)| {
                            item.visible && binding.is_none_or(|binding| item.binding == *binding)
                        })
                        .filter_map(|(_, schema)| schema.fields.get(name));
                    let field = fields.next().filter(|_| fields.next().is_none())?;
                    Some(field.resolved_type.name.clone())
                });
                if let Some(way) = way {
                    message.push_str(&format!("; {way}"));
                    suggestion = Some(way);
                } else {
                    match bound.map(|position| (position, &inputs[position])) {
                        Some((_, bound)) if !bound.visible => {
                            let clause = bound
                                .clause
                                .expect("AssertionError: a hidden input is a JOIN target");
                            message.push_str(&format!(
                            "; {qualifier} is a {} JOIN binding, which only its own `on` can read",
                            ast.get(clause).kind.value().to_ascii_uppercase()
                        ));
                        }
                        None => {
                            let candidates: Vec<Arc<JoinFieldRef>> = inputs
                                .iter()
                                .filter(|item| {
                                    item.visible && relation_name(ast, &item.relation) == qualifier
                                })
                                .map(|item| {
                                    Arc::new(JoinFieldRef {
                                        input: item.ordinal,
                                        field: field.clone(),
                                    })
                                })
                                .collect();
                            if !candidates.is_empty() {
                                message.push_str(&format!(
                                    "; {qualifier} names a relation, not a binding: write {}",
                                    _or_list(&candidates, inputs)
                                ));
                            }
                        }
                        Some((position, _)) => {
                            let near = schemas
                                .get(position)
                                .filter(|schema| !schema.is_unknown)
                                .and_then(|schema| {
                                    crate::semantic::expressions::near_name(
                                        &field,
                                        schema.fields.keys().map(String::as_str),
                                    )
                                });
                            if let Some(near) = near {
                                let hint = crate::semantic::expressions::near_name_hint(&format!(
                                    "{qualifier}.{near}"
                                ));
                                message.push_str(&format!("; {hint}"));
                                suggestion = Some(hint);
                            }
                        }
                    }
                }
                fail(
                    ast,
                    reads,
                    &mut clean,
                    leaf,
                    "PIE-S2102",
                    message,
                    suggestion,
                );
            }
        }
    }
    let mut joins: Vec<Arc<JoinInfo>> = Vec::new();
    let mut latest: HashMap<i64, Arc<JoinFieldRef>> = HashMap::new();
    assert_eq!(
        structure.joins.len(),
        rows.on.len(),
        "zip() arguments differ in length"
    );
    for (join, on_row) in structure.joins.iter().zip(&rows.on) {
        let clause = ast.get(join.clause).clone();
        if let Some(on_clause) = clause.on_clause {
            let on_expression = ast.get(on_clause).expression;
            let mut on_reads: IndexMap<Expr, String> = IndexMap::new();
            let mut failed = !failed_ids.is_empty()
                && _expression_nodes(ast, on_expression)
                    .iter()
                    .any(|node| failed_ids.contains(&node.raw()));
            if failed {
                clean = false;
            }
            let row_arguments =
                _unknown_call_rows(ast, shadows, on_expression, &found_inputs, join.ordinal);
            let binder = any_binders
                .get(&clause.target_binding_name)
                .map(String::as_str);
            for leaf in _leaves(ast, &[on_expression], &failed_ids) {
                let read = _read(ast, leaf, &found_inputs, Some(join.ordinal), binder);
                if let Read::One(read) = &read {
                    field_reads.insert(leaf_expr(leaf), read.clone());
                    on_reads.insert(leaf_expr(leaf), _key(inputs, read));
                    continue;
                }
                if row_arguments.contains(&leaf.raw()) {
                    // A row argument of an unknown function, such as a
                    // relationship this file does not declare: typing reports
                    // the call (PIE-S2103), and the row is no field read.
                    continue;
                }
                failed = true;
                let written = written_read(ast, leaf, any_binders);
                let message = match &read {
                    Read::Many(candidates) if !candidates.is_empty() => {
                        let mut message = format!("JOIN ON reference is ambiguous: {written}");
                        let names: Vec<String> = candidates
                            .iter()
                            .map(|item| {
                                let binding = &inputs[index(item.input)].binding;
                                format!(
                                    "{}.{}",
                                    any_binders.get(binding).unwrap_or(binding),
                                    item.field
                                )
                            })
                            .collect();
                        // A binder named like another input leaves no spelling.
                        let distinct: HashSet<&String> = names.iter().collect();
                        if distinct.len() == names.len() {
                            message.push_str(&format!("; write {}", _or_names(&names)));
                        }
                        message
                    }
                    _ => match leaf {
                        NameOrDotted::DottedNameExpr(dotted)
                            if found_inputs
                                .ordinals
                                .get(&ast.get(dotted).parts[0])
                                .copied()
                                .unwrap_or(0)
                                > join.ordinal =>
                        {
                            format!("JOIN ON reference is forward: {written}")
                        }
                        _ => format!("JOIN ON reference is unknown: {written}"),
                    },
                };
                fail(ast, reads, &mut clean, leaf, "PIE-S2335", message, None);
            }
            let found = _type_join_on(
                ast,
                shadows,
                on_expression,
                _HIDING_KINDS.contains(&clause.kind),
                on_row,
                &on_reads,
                failed,
                &inputs[0].binding,
                expression_value_types,
                type_expansions,
                failed_relationship_calls,
            );
            clean = clean
                && !found
                    .iter()
                    .any(|diagnostic| diagnostic.severity == Severity::Error);
            let quiet = found.is_empty();
            diagnostics.extend(found);
            if clause.asof && !failed && quiet {
                // A conjunct with its own error gets no form message.
                match _asof_diagnostic(
                    ast,
                    definition,
                    join,
                    &found_inputs,
                    expression_value_types,
                    type_expansions,
                    type_symbols,
                ) {
                    AsofChecked::Refused(diagnostic) => {
                        diagnostics.push(diagnostic);
                        clean = false;
                    }
                    AsofChecked::Latest(read, key) => {
                        latest.insert(join.ordinal, read);
                        rely(reliances, key, PremiseRole::Asof);
                    }
                }
            }
        }
        joins.push(Arc::new(_join_info(
            ast,
            join,
            &_visible_before(ast, definition, join.ordinal),
            latest.get(&join.ordinal).cloned(),
        )));
    }
    if !clean {
        return None;
    }
    Some(RelationJoinsInfo {
        inputs: inputs.clone(),
        joins,
        row_schema: rows.tail.clone(),
        field_reads,
    })
}

/// py: `semantic/joins.py:895`
pub fn _type_join_on(
    ast: &mut Ast,
    shadows: &ShadowScope,
    expression: Expr,
    tested: bool,
    on_row: &RowSchema,
    read_keys: &IndexMap<Expr, String>,
    failed: bool,
    field_qualifier: &str,
    expression_value_types: &mut ValueTypes,
    type_expansions: &TypeExpansions,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> Vec<Arc<Diagnostic>> {
    let span = crate::py::span(ast, expression.raw()).clone();
    if contains_semantic_aggregate(ast, expression) {
        let place = if tested { "ANY predicates" } else { "JOIN ON" };
        return vec![_diagnostic(
            &span,
            "PIE-S2335",
            &format!("Aggregate expressions are unavailable in {place}."),
        )];
    }
    // Each read is typed as the binding field it resolved to.
    let mut reads_unknown = false;
    for (leaf, key) in read_keys {
        let read_type = _field_value_type(&on_row.fields[key]);
        reads_unknown = reads_unknown || read_type.kind == ValueTypeKind::Unknown;
        expression_value_types.insert(*leaf, read_type);
    }
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    let cx = Infer {
        field_qualifier: Some(field_qualifier),
        type_expansions: Some(type_expansions),
        ..Infer::new(shadows, on_row, false)
    };
    let value_type = if failed_relationship_calls.is_empty() {
        infer_row_expression_in(
            ast,
            expression,
            &cx,
            expression_value_types,
            &mut found,
            None,
            &[],
        )
    } else {
        let mut local_types = ValueTypes::failed(failed_relationship_calls);
        local_types.items.extend(
            expression_value_types
                .items
                .iter()
                .map(|(key, value)| (*key, value.clone())),
        );
        let value_type = infer_row_expression_in(
            ast,
            expression,
            &cx,
            &mut local_types,
            &mut found,
            None,
            &[],
        );
        expression_value_types.items.extend(local_types.items);
        // The binder reports each rejected call's errors itself.
        let failure_diagnostics: HashSet<*const Diagnostic> = failed_relationship_calls
            .iter()
            .flat_map(|failure| failure.diagnostics.iter().map(Arc::as_ptr))
            .collect();
        found.retain(|diagnostic| !failure_diagnostics.contains(&Arc::as_ptr(diagnostic)));
        value_type
    };
    let explained = value_type.kind == ValueTypeKind::Known
        || failed
        || found
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error);
    let not_bool = _check_bool_expression_in(
        ast,
        shadows,
        expression,
        if tested { "ANY" } else { "JOIN ON" },
        &expression_value_types.items,
        Some(type_expansions),
        explained,
        Some(on_row),
        None,
    );
    if let Some(not_bool) = not_bool {
        found.push(not_bool);
    } else if (value_type.kind == ValueTypeKind::Unknown || reads_unknown)
        && found.is_empty()
        && !failed
    {
        found.push(_diagnostic(&span, "PIE-S2202", UNTYPED_ON));
    }
    found
}

/// What `_asof_diagnostic` returns: the refusal, or the joined time field and the key that
/// leaves one latest row.
#[derive(Debug, Clone)]
pub enum AsofChecked {
    Refused(Arc<Diagnostic>),
    Latest(Arc<JoinFieldRef>, SourceKey),
}

/// py: `semantic/joins.py:976`
pub fn _asof_diagnostic(
    ast: &Ast,
    definition: DerivedRelation,
    join: &StructuredJoin,
    inputs: &_Inputs,
    expression_value_types: &TypeMap,
    type_expansions: &TypeExpansions,
    type_symbols: &IndexMap<String, Definition>,
) -> AsofChecked {
    use crate::py::AsofFormOrAsofRefusal;
    let clause = ast.get(join.clause);
    let earlier = _visible_before(ast, definition, join.ordinal);
    let names: Vec<String> = earlier
        .iter()
        .map(|&item| inputs.infos[index(item)].binding.clone())
        .collect();
    let form = match crate::_asof_join::asof_form(ast, join.clause, &names, &names[0]) {
        AsofFormOrAsofRefusal::AsofRefusal(refusal) => {
            return AsofChecked::Refused(_diagnostic(&refusal.span, "PIE-S2336", &refusal.message));
        }
        AsofFormOrAsofRefusal::AsofForm(form) => form,
    };
    let canonical = |leaf: Id<DottedNameExpr>| -> Option<String> {
        let found = _canonical_resolved_type(
            ast,
            &expression_value_types[&Expr::DottedNameExpr(leaf)],
            Some(type_expansions),
        )?;
        (found.kind == TypeKind::Builtin).then(|| found.name.clone())
    };
    for (left, right) in &form.keys {
        let message = crate::_asof_join::key_type_message(canonical(*left).as_deref())
            .or_else(|| crate::_asof_join::key_type_message(canonical(*right).as_deref()));
        if let Some(message) = message {
            return AsofChecked::Refused(_diagnostic(
                &crate::_asof_join::conjunct_span(ast, &(*left, *right)),
                "PIE-S2336",
                &message,
            ));
        }
    }
    let (left, right) = form.time;
    if let Some(message) = crate::_asof_join::time_type_message(
        canonical(left).as_deref(),
        canonical(right).as_deref(),
    ) {
        return AsofChecked::Refused(_diagnostic(
            &crate::_asof_join::conjunct_span(ast, &form.time),
            "PIE-S2336",
            &message,
        ));
    }
    let shape = match &inputs.infos[index(join.ordinal)].relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => ast
            .get(*id)
            .shape_name
            .as_ref()
            .and_then(|name| type_symbols.get(name))
            .and_then(|item| match item {
                Definition::ShapeDef(shape) => Some((*id, *shape)),
                _ => None,
            }),
        _ => None,
    };
    let Some((source, shape)) = shape else {
        return AsofChecked::Refused(_diagnostic(
            &clause.span,
            "PIE-S2386",
            crate::_asof_join::ASOF_SOURCE_MESSAGE,
        ));
    };
    let shape_node: &ShapeDef = ast.get(shape);
    let uniques: Vec<(String, Vec<String>)> = shape_node
        .uniques()
        .into_iter()
        .map(|item| {
            (
                ast.get(item).name.clone(),
                ast.get(item).field_names.clone(),
            )
        })
        .collect();
    let earlier_fields: Vec<(String, Vec<String>)> = earlier
        .iter()
        .map(|&item| {
            (
                inputs.infos[index(item)].binding.clone(),
                inputs.schemas[index(item)].fields.keys().cloned().collect(),
            )
        })
        .collect();
    let items: Vec<String> = shape_node
        .items
        .iter()
        .map(|item| match *item {
            ShapeItem::FieldDef(id) => ast.get(id).name.clone(),
            ShapeItem::CheckDef(id) => ast.get(id).name.clone(),
            ShapeItem::UniqueDef(id) => ast.get(id).name.clone(),
            ShapeItem::IndexDef(id) => ast.get(id).name.clone(),
        })
        .collect();
    let key = crate::_asof_join::unique_key(
        ast,
        &form,
        &names[0],
        &clause.target_binding_name,
        &shape_node.name,
        &uniques,
        &earlier_fields,
        &items,
    );
    match key {
        Err(message) => AsofChecked::Refused(_diagnostic(&clause.span, "PIE-S2386", &message)),
        Ok(key) => AsofChecked::Latest(
            Arc::new(JoinFieldRef {
                input: join.ordinal,
                field: ast.get(right).parts[1].clone(),
            }),
            (source, shape_node.uniques()[key]),
        ),
    }
}

/// py: `semantic/joins.py:1038`
#[must_use]
pub fn _join_info(
    ast: &Ast,
    join: &StructuredJoin,
    earlier: &[i64],
    latest: Option<Arc<JoinFieldRef>>,
) -> JoinInfo {
    let clause = ast.get(join.clause);
    JoinInfo {
        ordinal: join.ordinal,
        clause: join.clause,
        kind: clause.kind,
        mode: join.mode.clone(),
        source_input: 0,
        source_inferred: false,
        target_input: join.ordinal,
        relationship: None,
        step: None,
        equalities: Vec::new(),
        condition: clause
            .on_clause
            .map(|on_clause| ast.get(on_clause).expression),
        null_extends: _null_extends(clause.kind, join.ordinal, earlier),
        latest,
    }
}

/// py: `semantic/joins.py:1064`
#[must_use]
pub fn _key(inputs: &[Arc<JoinInputInfo>], read: &JoinFieldRef) -> String {
    format!("{}.{}", inputs[index(read.input)].binding, read.field)
}

/// py: `semantic/joins.py:1068`
#[must_use]
pub fn _field_value_type(field: &RowField) -> Arc<ValueType> {
    if field.resolved_type.kind == TypeKind::Unknown {
        return _UNKNOWN_VALUE_TYPE.clone();
    }
    Arc::new(ValueType {
        resolved_type: field.resolved_type.clone(),
        nullability: field.nullability,
        kind: ValueTypeKind::Known,
        digits: field.digits,
    })
}

/// py: `semantic/joins.py:1076`
#[must_use]
pub fn _tail_expressions(ast: &Ast, definition: DerivedRelation) -> Vec<Expr> {
    let rel = rel(ast, definition);
    let mut out: Vec<Expr> = Vec::new();
    if let Some(clause) = rel.let_clause {
        out.extend(
            ast.get(clause)
                .bindings
                .iter()
                .map(|&binding| ast.get(binding).expression),
        );
    }
    if let Some(clause) = rel.where_clause {
        out.push(ast.get(clause).expression);
    }
    if let Some(clause) = rel.group_by_clause {
        out.extend(
            ast.get(clause)
                .items
                .iter()
                .map(|&item| leaf_expr(ast.get(item).key)),
        );
    }
    out.extend(
        rel.select_items
            .iter()
            .map(|&item| ast.get(item).expression),
    );
    for &declaration in rel.named_windows {
        if let Some(spec) = ast.get(declaration).spec {
            let spec = ast.get(spec);
            out.extend(spec.partition_by.iter().copied());
            out.extend(spec.order_by.iter().map(|&item| ast.get(item).expression));
        }
    }
    if let Some(clause) = rel.qualify_clause {
        out.push(ast.get(clause).expression);
    }
    if let Some(order) = rel.order_by_clause
        && rel.group_by_clause.is_none()
    {
        out.extend(
            ast.get(order)
                .items
                .iter()
                .map(|&item| ast.get(item).expression),
        );
    }
    out
}

/// py: `semantic/joins.py:1121`
#[must_use]
pub fn _expression_nodes(ast: &Ast, root: Expr) -> Vec<Expr> {
    let mut out = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        out.push(node);
        match node {
            Expr::AnyExpr(id) => pending.push(ast.get(id).predicate),
            _ => pending.extend(child_expressions(ast, node)),
        }
    }
    out
}

/// py: `semantic/joins.py:1131`
#[must_use]
pub fn _unknown_call_rows(
    ast: &Ast,
    shadows: &ShadowScope,
    root: Expr,
    inputs: &_Inputs,
    join: i64,
) -> HashSet<NodeId> {
    let mut rows = HashSet::new();
    for node in _expression_nodes(ast, root) {
        let Expr::CallExpr(call) = node else {
            continue;
        };
        if !is_unknown_function_call_in(ast, shadows, call) {
            continue;
        }
        for &argument in &ast.get(call).arguments {
            if let Expr::NameExpr(name) = argument
                && let Some(&ordinal) = inputs.ordinals.get(&ast.get(name).name)
                && inputs.readable(ordinal, Some(join))
            {
                rows.insert(argument.raw());
            }
        }
    }
    rows
}

/// py: `semantic/joins.py:1147`
#[must_use]
pub fn _leaves(ast: &Ast, roots: &[Expr], failed_ids: &HashSet<NodeId>) -> Vec<NameOrDotted> {
    let mut out = Vec::new();
    let mut pending: Vec<Expr> = roots.iter().rev().copied().collect();
    while let Some(node) = pending.pop() {
        match node {
            Expr::NameExpr(id) => out.push(NameOrDotted::NameExpr(id)),
            Expr::DottedNameExpr(id) => out.push(NameOrDotted::DottedNameExpr(id)),
            Expr::WindowExpr(id) => {
                let window = ast.get(id);
                let spec = ast.get(window.spec);
                let children: Vec<Expr> = ast
                    .get(window.call)
                    .arguments
                    .iter()
                    .copied()
                    .chain(spec.partition_by.iter().copied())
                    .chain(spec.order_by.iter().map(|&item| ast.get(item).expression))
                    .collect();
                pending.extend(children.into_iter().rev());
            }
            Expr::CallExpr(id) if failed_ids.contains(&node.raw()) => {
                let children: Vec<Expr> = ast
                    .get(id)
                    .arguments
                    .iter()
                    .copied()
                    .filter(|argument| !matches!(argument, Expr::NameExpr(_)))
                    .collect();
                pending.extend(children.into_iter().rev());
            }
            _ => pending.extend(child_expressions(ast, node).into_iter().rev()),
        }
    }
    out
}

/// What a JOIN says whose condition reads a field that has no type.
pub(crate) const UNTYPED_ON: &str =
    "JOIN ON expression type is unavailable; the fields it reads need known types.";

/// The end of [`_unknown_row_diagnostic`]'s message.
pub(crate) const UNKNOWN_ROW: &str =
    "whose fields are not known, is not available in single files yet.";

/// py: `semantic/joins.py:1180`
#[must_use]
pub fn _unknown_row_diagnostic(
    ast: &Ast,
    definition: DerivedRelation,
    structure: &JoinStructure,
    schema_of: &SchemaOf<'_>,
) -> Arc<Diagnostic> {
    let item = structure
        .inputs
        .iter()
        .find(|item| schema_of(&item.relation).is_unknown)
        .expect("StopIteration: an input row is unknown");
    let clauses = rel(ast, definition).join_clauses;
    let clause = ast.get(clauses[index(item.ordinal.max(1) - 1)]);
    let name = if item.ordinal != 0 {
        &clause.target_relation_name
    } else {
        &item.binding
    };
    availability_diagnostic(&clause.span, format!("A JOIN over {name}, {UNKNOWN_ROW}"))
}

/// py: `semantic/joins.py:1200`
#[must_use]
pub fn join_post_pass(
    diagnostics: &[Arc<Diagnostic>],
    checks: &JoinChecks,
) -> Vec<Arc<Diagnostic>> {
    let failed: HashSet<&Arc<SourceLocation>> =
        checks.reads.iter().map(|read| &read.location).collect();
    let mut kept: Vec<Arc<Diagnostic>> = diagnostics
        .iter()
        .filter(|diagnostic| {
            !(matches!(diagnostic.code.as_str(), "PIE-S2102" | "PIE-S2380")
                && checks
                    .unanalysed
                    .iter()
                    .any(|span| _inside(&diagnostic.location, span)))
                && !(diagnostic.code == "PIE-S2102" && failed.contains(&diagnostic.location))
        })
        .cloned()
        .collect();
    kept.extend(checks.reads.iter().cloned());
    let errors: Vec<Arc<SourceLocation>> = kept
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .map(|diagnostic| diagnostic.location.clone())
        .collect();
    for (diagnostic, spans) in &checks.unexplained {
        if !errors
            .iter()
            .any(|location| spans.iter().any(|span| _inside(location, span)))
        {
            kept.push(diagnostic.clone());
        }
    }
    kept
}

/// py: `semantic/joins.py:1236`
#[must_use]
pub fn _inside(location: &SourceLocation, span: &Span) -> bool {
    location.path.as_ref() == span.path.as_deref()
        && (i64::from(span.line), i64::from(span.column)) <= (location.line, location.column)
        && (location.line, location.column) < (i64::from(span.end_line), i64::from(span.end_column))
}

/// py: `semantic/joins.py:1243` (`leaf` a [`NameOrDotted`] or the skeleton's union)
#[must_use]
pub fn _text(ast: &Ast, leaf: impl Into<NameOrDotted>) -> String {
    match leaf.into() {
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
    }
}

/// py: `semantic/joins.py:1247`
#[must_use]
pub fn _or_list(candidates: &[Arc<JoinFieldRef>], inputs: &[Arc<JoinInputInfo>]) -> String {
    let names: Vec<String> = candidates
        .iter()
        .map(|candidate| _key(inputs, candidate))
        .collect();
    _or_names(&names)
}

/// py: `semantic/joins.py:1255`
#[must_use]
pub fn _or_names(names: &[String]) -> String {
    if names.len() == 1 {
        return names[0].clone();
    }
    format!(
        "{} or {}",
        names[..names.len() - 1].join(", "),
        names[names.len() - 1]
    )
}

/// py: `semantic/joins.py:1259`
#[must_use]
pub fn _location(span: &Span) -> Arc<SourceLocation> {
    crate::py::location(span)
}

/// py: `semantic/joins.py:1269`
#[must_use]
pub fn _diagnostic(span: &Span, code: &str, message: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        _location(span),
        None,
    ))
}
