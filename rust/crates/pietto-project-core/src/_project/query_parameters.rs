//! Mirror of `pietto._project.query_parameters` (`src/pietto/_project/query_parameters.py`, 743 lines; Pietto 191f0eed).
//!
//! Entry-query header parameters: declarations, positions and dependence.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, BlockRelationDef, CallExpr, Definition, Expr, FieldValue, FromClause, GroupByClause, Id,
    JoinClause, LetBinding, LetClause, LimitClause, LiteralExpr, LiteralValue, NameExpr,
    NameOrDotted, NamedWindowDeclaration, NodeId, NodeKind, Nullability, OrderByClause,
    ParameterRefExpr, QualifyClause, QueryDef, QueryLetDeclaration, QueryParameter, RelationBody,
    SatisfyingClause, Script, SelectFrom, SelectItem, SetRelationDef, Span, TableDef, TypeExpr,
    WhereClause, WindowExpr,
};
use pietto_ast::syntax_admission::admitted_header;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::_project::module_catalog::{
    ProjectDeclarationOccurrence, ProjectModuleCatalog, ProjectModuleCatalogSet,
    RelationReadExpression,
};
use crate::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionEnvironment, ProjectModuleRelationResolutionSet,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccurrenceDefinition;

/// py: `_project/query_parameters.py:72`
pub const MAX_QUERY_PARAMETERS: i64 = 64;
/// py: `_project/query_parameters.py:73`
pub const DECLARATION_CODE: &str = "PIE-S2353";
/// py: `_project/query_parameters.py:74`
pub const COLLISION_CODE: &str = "PIE-S2354";
/// py: `_project/query_parameters.py:75`
pub const POSITION_CODE: &str = "PIE-S2355";
/// py: `_project/query_parameters.py:76`
pub const INPUT_CODE: &str = "PIE-S2356";
/// py: `_project/query_parameters.py:77`
pub const COUNT_CODE: &str = "PIE-S2358";
/// py: `_project/query_parameters.py:78`
pub const COUNT_MESSAGE: &str = "A window count parameter must be declared Int, not Int | None.";
/// py: `_project/query_parameters.py:79`
pub const COLLISION_MESSAGE: &str =
    "Query parameter name is also a field, let, relation, output or window name.";
/// py: `_project/query_parameters.py:82`
pub const INPUT_MESSAGE: &str = "A query with parameters cannot be the input of another relation.";
/// py: `_project/query_parameters.py:83`
pub const _POSITION_MESSAGE: &str = "Query parameters are not available in this position.";
/// py: `_project/query_parameters.py:86`
pub const _LET_AGGREGATES: &[&str] = &["count", "avg", "min", "max"];
/// py: `_project/query_parameters.py:90`: scalar builtins and the argument
/// positions that carry a value (`None`: all).
pub const _VALUE_ARGUMENTS: &[(&str, Option<&[usize]>)] = &[
    ("lower", Some(&[0])),
    ("upper", Some(&[0])),
    ("trim", Some(&[0])),
    ("contains", Some(&[0, 1])),
    ("matches", Some(&[0, 1])),
    ("starts_with", Some(&[0])),
    ("ends_with", Some(&[0])),
    ("nullif", Some(&[0, 1])),
    ("coalesce", None),
    ("sign", Some(&[0])),
];
/// py: `_project/query_parameters.py:102`: operators a parameter value may
/// pass through on its way to a row result.
pub const _SCALAR_OPERATORS: &[NodeKind] = &[
    NodeKind::UnaryExpr,
    NodeKind::BinaryExpr,
    NodeKind::ComparisonExpr,
    NodeKind::IsNullExpr,
    NodeKind::BetweenExpr,
    NodeKind::ConditionalExpr,
    NodeKind::MembershipExpr,
    NodeKind::CastExpr,
];
/// py: `_project/query_parameters.py:114`
pub const _WINDOW_VALUE_POSITIONS: &[(&str, &[usize])] = &[
    ("lag", &[0, 2]),
    ("lead", &[0, 2]),
    ("first_value", &[0]),
    ("last_value", &[0]),
    ("nth_value", &[0]),
];
/// py: `_project/query_parameters.py:121`
pub const _WINDOW_COUNT_POSITIONS: &[(&str, usize)] =
    &[("lag", 1), ("lead", 1), ("ntile", 0), ("nth_value", 1)];

/// `name in SEMANTIC_AGGREGATE_NAMES` (`semantic/aggregates.py:97`).
// shortcut: the 191f0eed value, copied while sem1's SEMANTIC_AGGREGATE_NAMES is a placeholder; call it once it lands.
fn semantic_aggregate_name(name: &str) -> bool {
    matches!(
        name,
        "avg"
            | "count"
            | "count_distinct"
            | "first"
            | "last"
            | "max"
            | "median"
            | "min"
            | "pstdev"
            | "pvariance"
            | "quantile"
            | "stddev"
            | "string_agg"
            | "sum"
            | "variance"
    )
}

/// The fields of a `QueryDef` that `_header_bodies` builds for the entry
/// query and each FROM-based relation let of it. Python builds a fresh
/// `QueryDef` from the body's fields; no reader keys by that node's identity,
/// so this view of the same field values stands in for it.
#[derive(Clone, Debug)]
pub struct HeaderBody {
    pub name: String,
    pub parameters: Vec<Id<QueryParameter>>,
    pub from_clause: Id<FromClause>,
    pub where_clause: Option<Id<WhereClause>>,
    pub group_by_clause: Option<Id<GroupByClause>>,
    pub select_items: Vec<Id<SelectItem>>,
    pub order_by_clause: Option<Id<OrderByClause>>,
    pub limit_clause: Option<Id<LimitClause>>,
    pub satisfying_clause: Option<Id<SatisfyingClause>>,
    pub qualify_clause: Option<Id<QualifyClause>>,
    pub let_clause: Option<Id<LetClause>>,
    pub named_windows: Vec<Id<NamedWindowDeclaration>>,
    pub join_clauses: Vec<Id<JoinClause>>,
    pub naming_declarations: Vec<Id<QueryLetDeclaration>>,
}

impl HeaderBody {
    /// The fields of an authored `QueryDef`.
    #[must_use]
    pub fn of_query(ast: &Ast, query: Id<QueryDef>) -> Self {
        let q = ast.get(query);
        Self {
            name: q.name.clone(),
            parameters: q.parameters.clone(),
            from_clause: q.from_clause,
            where_clause: q.where_clause,
            group_by_clause: q.group_by_clause,
            select_items: q.select_items.clone(),
            order_by_clause: q.order_by_clause,
            limit_clause: q.limit_clause,
            satisfying_clause: q.satisfying_clause,
            qualify_clause: q.qualify_clause,
            let_clause: q.let_clause,
            named_windows: q.named_windows.clone(),
            join_clauses: q.join_clauses.clone(),
            naming_declarations: q.naming_declarations.clone(),
        }
    }
}

/// py: `_project/query_parameters.py:124`: the admitted bare reads of one
/// window call: (value or default, counts).
pub fn _window_parameter_arguments(
    ast: &Ast,
    window: Id<WindowExpr>,
) -> (Vec<Id<ParameterRefExpr>>, Vec<Id<ParameterRefExpr>>) {
    let window = ast.get(window);
    let name = window.identity.name.as_str();
    let arguments = &ast.get(window.call).arguments;
    let reads = |positions: &[usize]| -> Vec<Id<ParameterRefExpr>> {
        positions
            .iter()
            .filter_map(|&position| match arguments.get(position) {
                Some(Expr::ParameterRefExpr(read)) => Some(*read),
                _ => None,
            })
            .collect()
    };
    let values = _WINDOW_VALUE_POSITIONS
        .iter()
        .find(|(key, _)| *key == name)
        .map_or(&[][..], |(_, positions)| positions);
    let count = _WINDOW_COUNT_POSITIONS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, position)| *position);
    (reads(values), reads(count.as_slice()))
}

/// py: `_project/query_parameters.py:147`
pub fn _diagnostic(code: &str, message: &str, span: &Span) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        Arc::new(SourceLocation::new(
            span.path.as_deref().cloned(),
            i64::from(span.line),
            i64::from(span.column),
            Some(i64::from(span.end_line)),
            Some(i64::from(span.end_column)),
        )),
        None,
    ))
}

fn node_span(ast: &Ast, node: NodeId) -> &Span {
    ast.node(node)
        .span()
        .expect("query parameter diagnostics name Node spans")
}

/// py: `_project/query_parameters.py:162`: whether a relation-body owner
/// reads the header of `entry`: the entry query itself and each of its own
/// relation lets (Phase70 S11).
pub fn reads_header(
    owner: &Arc<ProjectDeclarationOccurrence>,
    entry: &Arc<ProjectDeclarationOccurrence>,
) -> bool {
    Arc::ptr_eq(owner, entry)
        || (entry.let_position.is_none()
            && owner.let_position.is_some()
            && owner.identity.module_path == entry.identity.module_path
            && owner.module_position == entry.module_position
            && owner.declaration_position == entry.declaration_position)
}

/// py: `_project/query_parameters.py:177`: the entry query and each
/// FROM-based relation let of it, every one as a query carrying the header,
/// so a let reads it under the entry's rules.
pub fn _header_bodies(ast: &Ast, definition: Definition) -> Vec<HeaderBody> {
    if let Definition::QueryDef(query) = definition
        && !ast.get(query).parameters.is_empty()
    {
        return vec![HeaderBody::of_query(ast, query)];
    }
    let Definition::BlockRelationDef(block_id) = definition else {
        return Vec::new();
    };
    let block: &BlockRelationDef = ast.get(block_id);
    // An unadmitted header reports only PIE-S2346.
    if block.parameters.is_empty() || !admitted_header(ast, block_id.raw()) {
        return Vec::new();
    }
    let mut bodies = vec![(block.name.clone(), block.body)];
    bodies.extend(block.let_relations.iter().map(|item| {
        let item = ast.get(*item);
        (item.name.clone(), item.body)
    }));
    bodies
        .into_iter()
        .filter_map(|(name, body)| {
            let RelationBody::SelectBody(body) = body else {
                return None;
            };
            let body = ast.get(body);
            let SelectFrom::FromClause(from_clause) = body.from_clause else {
                return None;
            };
            Some(HeaderBody {
                name,
                parameters: block.parameters.clone(),
                from_clause,
                where_clause: body.where_clause,
                group_by_clause: body.group_by_clause,
                select_items: body.select_items.clone(),
                order_by_clause: body.order_by_clause,
                limit_clause: body.limit_clause,
                satisfying_clause: body.satisfying_clause,
                qualify_clause: body.qualify_clause,
                let_clause: body.let_clause,
                named_windows: body.named_windows.clone(),
                join_clauses: body.join_clauses.clone(),
                naming_declarations: body.naming_declarations.clone(),
            })
        })
        .collect()
}

/// The sort key `(line, column, code, end_line or 0, end_column or 0)`.
fn sort_by_position(found: &mut [Arc<Diagnostic>]) {
    found.sort_by(|left, right| {
        let key = |item: &Arc<Diagnostic>| {
            (
                item.location.line,
                item.location.column,
                item.code.clone(),
                item.location.end_line.unwrap_or(0),
                item.location.end_column.unwrap_or(0),
            )
        };
        key(left).cmp(&key(right))
    });
}

/// py: `_project/query_parameters.py:208`: declaration and position errors
/// of every entry-query header, sorted; the relation lets of an entry query
/// follow the same position rules.
///
/// The optional output retains the actual position occurrences for the
/// caller that must recheck them after canonical query naming.
pub fn query_parameter_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    mut position_diagnostics_out: Option<&mut Vec<Arc<Diagnostic>>>,
) -> Vec<Arc<Diagnostic>> {
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    for definition in &ast.get(script).definitions {
        let bodies = _header_bodies(ast, *definition);
        if let Some(first) = bodies.first() {
            found.extend(_declaration_diagnostics(ast, first));
        }
        for body in &bodies {
            found.extend(_position_diagnostics(
                ast,
                body,
                position_diagnostics_out.as_deref_mut(),
            ));
            // An unaliased read would name its output after the parameter.
            for item in &body.select_items {
                let item = ast.get(*item);
                if item.alias.is_none()
                    && let Expr::ParameterRefExpr(read) = item.expression
                {
                    found.push(_diagnostic(
                        COLLISION_CODE,
                        COLLISION_MESSAGE,
                        &ast.get(read).span,
                    ));
                }
            }
        }
    }
    sort_by_position(&mut found);
    found
}

/// py: `_project/query_parameters.py:250`: header collisions with relation
/// names normalization removes unbound.
///
/// # Panics
/// When the two scripts do not pair up (`zip(strict=True)`'s `ValueError`).
pub fn query_parameter_unbound_naming_diagnostics(
    ast: &Ast,
    authored: Id<Script>,
    normalized: Id<Script>,
) -> Vec<Arc<Diagnostic>> {
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    let (authored, normalized) = (ast.get(authored), ast.get(normalized));
    assert_eq!(
        authored.definitions.len(),
        normalized.definitions.len(),
        "zip() arguments differ in length"
    );
    for (raw_definition, normalized_definition) in
        authored.definitions.iter().zip(&normalized.definitions)
    {
        let raws = _header_bodies(ast, *raw_definition);
        let currents = _header_bodies(ast, *normalized_definition);
        assert_eq!(
            raws.len(),
            currents.len(),
            "zip() arguments differ in length"
        );
        for (raw, current) in raws.iter().zip(&currents) {
            let mut retained: BTreeSet<&str> = BTreeSet::new();
            if let Some(clause) = current.let_clause {
                retained.extend(
                    ast.get(clause)
                        .bindings
                        .iter()
                        .map(|binding| ast.get(*binding).name.as_str()),
                );
            }
            if let Some(name) = &ast.get(current.from_clause).binding_name {
                retained.insert(name);
            }
            for clause in &current.join_clauses {
                retained.insert(&ast.get(*clause).target_binding_name);
            }
            for clause in &current.join_clauses {
                if let Some(name) = &ast.get(*clause).source_binding_name {
                    retained.insert(name);
                }
            }
            let names: BTreeSet<&str> = raw
                .naming_declarations
                .iter()
                .map(|item| ast.get(*item).name.as_str())
                .filter(|name| !retained.contains(name))
                .collect();
            for parameter in &raw.parameters {
                let parameter = ast.get(*parameter);
                if names.contains(parameter.name.as_str()) {
                    found.push(_diagnostic(
                        COLLISION_CODE,
                        COLLISION_MESSAGE,
                        &parameter.span,
                    ));
                }
            }
        }
    }
    sort_by_position(&mut found);
    found
}

/// py: `_project/query_parameters.py:306`: the (precision, scale) of a
/// `Decimal(p, s)` parameter type: two positional integer literals,
/// `1 <= p <= 65` and `0 <= s <= min(p, 30)`.
pub fn declared_decimal(ast: &Ast, declared: Id<TypeExpr>) -> Option<(i64, i64)> {
    let declared = ast.get(declared);
    if declared.name != "Decimal" || declared.arguments.len() != 2 {
        return None;
    }
    // `None` stands for an int past i64, which is outside every range below.
    let values: Vec<Option<i64>> = declared
        .arguments
        .iter()
        .filter_map(|argument| {
            let argument = ast.get(*argument);
            if argument.name.is_some() {
                return None;
            }
            let Expr::LiteralExpr(literal) = argument.value else {
                return None;
            };
            let literal: &LiteralExpr = ast.get(literal);
            match &literal.value {
                LiteralValue::Int(value) => Some(value.decimal_unlimited().parse::<i64>().ok()),
                _ => None,
            }
        })
        .collect();
    let [Some(precision), Some(scale)] = values[..] else {
        return None;
    };
    if !((1..=65).contains(&precision) && 0 <= scale && scale <= precision.min(30)) {
        return None;
    }
    Some((precision, scale))
}

/// py: `_project/query_parameters.py:328`
pub fn _declaration_diagnostics(ast: &Ast, definition: &HeaderBody) -> Vec<Arc<Diagnostic>> {
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (ordinal, parameter) in definition.parameters.iter().enumerate() {
        let parameter = ast.get(*parameter);
        let declared_id = parameter.r#type;
        let declared = ast.get(declared_id);
        if ordinal as i64 >= MAX_QUERY_PARAMETERS {
            found.push(_diagnostic(
                DECLARATION_CODE,
                &format!("A query declares at most {MAX_QUERY_PARAMETERS} parameters."),
                &parameter.span,
            ));
        }
        let known = pietto_semantic::semantic::expressions::QUERY_PARAMETER_TYPES
            .contains(&declared.name.as_str());
        if !known || (!declared.arguments.is_empty() && declared.name != "Decimal") {
            found.push(_diagnostic(
                DECLARATION_CODE,
                "Query parameter type must be Bool, Int, Float, Text, \
                 Decimal(p, s), Date, Timestamp or UUID.",
                &parameter.span,
            ));
        } else if declared.name == "Decimal" && declared_decimal(ast, declared_id).is_none() {
            found.push(_diagnostic(
                DECLARATION_CODE,
                "A Decimal query parameter is declared Decimal(p, s) with \
                 integer literals 1 <= p <= 65 and 0 <= s <= min(p, 30).",
                &parameter.span,
            ));
        }
        if seen.contains(parameter.name.as_str()) {
            found.push(_diagnostic(
                "PIE-S2001",
                &format!(
                    "Duplicate parameter name in query {}: {}",
                    definition.name, parameter.name
                ),
                &parameter.span,
            ));
        }
        seen.insert(&parameter.name);
    }
    found
}

/// py: `_project/query_parameters.py:374`: let and output names whose value
/// reads a parameter, directly or not.
///
/// A row expression sees input fields and lets, never a SELECT output, so
/// an output only taints the clauses that resolve output names.
pub fn _dependent_names(
    ast: &Ast,
    definition: &HeaderBody,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut lets: BTreeSet<String> = BTreeSet::new();
    if let Some(clause) = definition.let_clause {
        for binding in &ast.get(clause).bindings {
            let binding = ast.get(*binding);
            if _reads(ast, binding.expression.raw(), &lets) {
                lets.insert(binding.name.clone());
            }
        }
    }
    let mut outputs: BTreeSet<String> = BTreeSet::new();
    for item in &definition.select_items {
        let item = ast.get(*item);
        let name = match (&item.alias, item.expression) {
            (Some(alias), _) => Some(alias.clone()),
            (None, Expr::NameExpr(name)) => Some(ast.get(name).name.clone()),
            (None, _) => None,
        };
        if let Some(name) = name
            && _reads(ast, item.expression.raw(), &lets)
        {
            outputs.insert(name);
        }
    }
    (lets, outputs)
}

/// py: `_project/query_parameters.py:398`: ordinals of the parameters
/// `root` reads, directly or through lets.
pub fn parameter_ordinals(ast: &Ast, definition: Id<QueryDef>, root: NodeId) -> BTreeSet<i64> {
    let bindings: &[Id<LetBinding>] = match ast.get(definition).let_clause {
        None => &[],
        Some(clause) => &ast.get(clause).bindings,
    };
    let mut found: BTreeSet<i64> = BTreeSet::new();
    let mut expanded: BTreeSet<&str> = BTreeSet::new();
    let mut pending: Vec<NodeId> = vec![root];
    while let Some(next) = pending.pop() {
        for node in _value_nodes(ast, next) {
            if let Some(read) = ast.cast::<ParameterRefExpr>(node) {
                found.insert(i64::from(ast.get(read).ordinal));
            } else if let Some(name) = ast.cast::<NameExpr>(node) {
                let name = ast.get(name).name.as_str();
                if !expanded.contains(name) {
                    expanded.insert(name);
                    pending.extend(
                        bindings
                            .iter()
                            .map(|binding| ast.get(*binding))
                            .filter(|binding| binding.name == name)
                            .map(|binding| binding.expression.raw()),
                    );
                }
            }
        }
    }
    found
}

/// py: `_project/query_parameters.py:416`
pub fn _reads(ast: &Ast, root: NodeId, dependent: &BTreeSet<String>) -> bool {
    _value_nodes(ast, root).into_iter().any(|node| {
        ast.kind(node) == NodeKind::ParameterRefExpr
            || ast
                .cast::<NameExpr>(node)
                .is_some_and(|name| dependent.contains(&ast.get(name).name))
    })
}

/// Whether some aggregate call outside a list generator appears in `root`.
fn reads_aggregate(ast: &Ast, root: NodeId) -> bool {
    _value_nodes(ast, root).into_iter().any(|node| {
        let Some(call) = ast.cast::<CallExpr>(node) else {
            return false;
        };
        let NameOrDotted::NameExpr(callee) = ast.get(call).callee else {
            return false;
        };
        semantic_aggregate_name(&ast.get(callee).name)
            && pietto_semantic::semantic::aggregates::list_generator_of(ast, Expr::CallExpr(call))
                .is_none()
    })
}

/// py: `_project/query_parameters.py:424`
pub fn _position_diagnostics(
    ast: &Ast,
    definition: &HeaderBody,
    position_diagnostics_out: Option<&mut Vec<Arc<Diagnostic>>>,
) -> Vec<Arc<Diagnostic>> {
    let (lets, outputs) = _dependent_names(ast, definition);
    let grouped = definition.group_by_clause.is_some()
        || definition.satisfying_clause.is_some()
        || definition.select_items.iter().any(|item| {
            let expression = ast.get(*item).expression;
            !matches!(expression, Expr::WindowExpr(_)) && reads_aggregate(ast, expression.raw())
        });
    let bindings: &[Id<LetBinding>] = match definition.let_clause {
        None => &[],
        Some(clause) => &ast.get(clause).bindings,
    };
    let mut binding_by_name: BTreeMap<&str, Expr> = BTreeMap::new();
    for binding in bindings {
        let binding = ast.get(*binding);
        binding_by_name
            .entry(binding.name.as_str())
            .or_insert(binding.expression);
    }
    let mut admitted: Vec<NodeId> = bindings
        .iter()
        .map(|binding| ast.get(*binding).expression.raw())
        .collect();
    let mut refused: Vec<NodeId> = Vec::new();
    // A computed LET group key reads only its LET port (JOIN keys: later).
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    if let Some(clause) = definition.group_by_clause {
        for item in &ast.get(clause).items {
            let computed_let = match ast.get(*item).key {
                NameOrDotted::NameExpr(name) if definition.join_clauses.is_empty() => {
                    let name = ast.get(name).name.as_str();
                    binding_by_name
                        .get(name)
                        .is_some_and(|bound| {
                            !matches!(bound, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                        })
                        .then_some(name)
                }
                _ => None,
            };
            match computed_let {
                Some(name) => {
                    keys.insert(name);
                }
                None => refused.push(item.raw()),
            }
        }
    }
    if let Some(clause) = definition.where_clause {
        admitted.push(ast.get(clause).expression.raw());
    }
    admitted.extend(definition.join_clauses.iter().filter_map(|clause| {
        ast.get(*clause)
            .on_clause
            .map(|on| ast.get(on).expression.raw())
    }));
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    let mut windowed: BTreeSet<NodeId> = BTreeSet::new();
    for item in &definition.select_items {
        let expression = ast.get(*item).expression;
        if let Expr::WindowExpr(window) = expression {
            if !grouped {
                let (values, counts) = _window_parameter_arguments(ast, window);
                windowed.extend(values.iter().chain(&counts).map(|read| read.raw()));
                for read in &counts {
                    let read = ast.get(*read);
                    if read.type_name != "Int" || read.nullability != Nullability::NotNull {
                        found.push(_diagnostic(COUNT_CODE, COUNT_MESSAGE, &read.span));
                    }
                }
            }
            refused.push(expression.raw());
        } else if !grouped {
            admitted.push(expression.raw());
        } else {
            let key = matches!(
                expression,
                Expr::NameExpr(name) if keys.contains(ast.get(name).name.as_str())
            );
            if !(key || _let_aggregate(ast, expression.raw())) {
                refused.push(expression.raw());
            }
        }
    }
    refused.extend(definition.named_windows.iter().map(|window| window.raw()));
    // SATISFYING, QUALIFY, ORDER BY and LIMIT also resolve SELECT output
    // names, so what they admit or refuse is checked against dependent
    // outputs too.
    let mut admitted_late: Vec<NodeId> = Vec::new();
    let mut late: Vec<NodeId> = Vec::new();
    if let Some(clause) = definition.satisfying_clause {
        admitted_late.push(ast.get(clause).expression.raw());
    }
    if let Some(clause) = definition.qualify_clause {
        admitted_late.push(ast.get(clause).expression.raw());
    }
    if let Some(clause) = definition.order_by_clause {
        for order in &ast.get(clause).items {
            let expression = ast.get(*order).expression;
            // A grouped ORDER key is a bare output name; an ungrouped one
            // must read a field, let or output (a constant key orders nothing).
            let refuse = if grouped {
                !matches!(expression, Expr::NameExpr(_))
            } else {
                !_value_nodes(ast, expression.raw()).into_iter().any(|node| {
                    matches!(
                        ast.kind(node),
                        NodeKind::NameExpr | NodeKind::DottedNameExpr
                    )
                })
            };
            if refuse {
                late.push(expression.raw());
            } else {
                admitted_late.push(expression.raw());
            }
        }
    }
    if let Some(clause) = definition.limit_clause {
        late.push(clause.raw());
    }

    // Beneath scalar operators and builtin value arguments a read stays
    // admitted; below any other expression (a window, a structural argument
    // or a relation read) it is refused.
    for (roots, out) in [(&admitted, &mut refused), (&admitted_late, &mut late)] {
        for root in roots {
            let mut pending: Vec<NodeId> = vec![*root];
            while let Some(node) = pending.pop() {
                let kind = ast.kind(node);
                if _SCALAR_OPERATORS.contains(&kind) {
                    pending.extend(_children(ast, node));
                } else if let Some(call) = ast.cast::<CallExpr>(node) {
                    if _let_aggregate(ast, node) {
                        continue;
                    }
                    let call = ast.get(call);
                    let values: Option<&[usize]> = match call.callee {
                        NameOrDotted::NameExpr(callee) => {
                            let callee = ast.get(callee).name.as_str();
                            _VALUE_ARGUMENTS
                                .iter()
                                .find(|(name, _)| *name == callee)
                                .map_or(Some(&[][..]), |(_, positions)| *positions)
                        }
                        NameOrDotted::DottedNameExpr(_) => Some(&[]),
                    };
                    for (index, argument) in call.arguments.iter().enumerate() {
                        if values.is_none_or(|values| values.contains(&index)) {
                            pending.push(argument.raw());
                        } else {
                            out.push(argument.raw());
                        }
                    }
                } else if !matches!(kind, NodeKind::ParameterRefExpr | NodeKind::NameExpr) {
                    out.extend(_children(ast, node));
                }
            }
        }
    }
    // A GROUP BY key is a bare name, never rewritten to a read.
    let mut names: BTreeSet<String> = lets;
    names.extend(
        definition
            .parameters
            .iter()
            .map(|parameter| ast.get(*parameter).name.clone()),
    );
    let names_and_outputs: BTreeSet<String> = names.union(&outputs).cloned().collect();
    let mut positions: Vec<Arc<Diagnostic>> = Vec::new();
    for (roots, visible) in [(&refused, &names), (&late, &names_and_outputs)] {
        for root in roots {
            for node in _value_nodes(ast, *root) {
                let hit = if ast.kind(node) == NodeKind::ParameterRefExpr {
                    !windowed.contains(&node)
                } else {
                    ast.cast::<NameExpr>(node)
                        .is_some_and(|name| visible.contains(&ast.get(name).name))
                };
                if hit {
                    positions.push(_diagnostic(
                        POSITION_CODE,
                        _POSITION_MESSAGE,
                        node_span(ast, node),
                    ));
                }
            }
        }
    }
    if let Some(out) = position_diagnostics_out {
        out.extend(positions.iter().cloned());
    }
    found.extend(positions);
    found
}

/// py: `_project/query_parameters.py:560`: count/avg/min/max over one bare
/// name (the LET it reads is checked).
pub fn _let_aggregate(ast: &Ast, node: NodeId) -> bool {
    let Some(call) = ast.cast::<CallExpr>(node) else {
        return false;
    };
    let call = ast.get(call);
    let NameOrDotted::NameExpr(callee) = call.callee else {
        return false;
    };
    _LET_AGGREGATES.contains(&ast.get(callee).name.as_str())
        && call.arguments.len() == 1
        && matches!(call.arguments[0], Expr::NameExpr(_))
}

/// py: `_project/query_parameters.py:574`: direct AST children, never a
/// call's callee name; a window frame's offsets are children of its window.
pub fn _children(ast: &Ast, node: NodeId) -> Vec<NodeId> {
    if let Some(call) = ast.cast::<CallExpr>(node) {
        return ast
            .get(call)
            .arguments
            .iter()
            .map(|item| item.raw())
            .collect();
    }
    let mut result: Vec<NodeId> = Vec::new();
    for (_, value) in ast.fields(node) {
        let items = match value {
            FieldValue::Tuple(items) => items,
            other => vec![other],
        };
        for child in items {
            if let FieldValue::Node(child) = child {
                match ast.kind(child) {
                    NodeKind::AuthoredWindowFrame | NodeKind::WindowFrameBound => {
                        result.extend(_children(ast, child));
                    }
                    _ => result.push(child),
                }
            }
        }
    }
    result
}

/// py: `_project/query_parameters.py:593`: every node below `root` in
/// authored order, without recursion.
pub fn _value_nodes(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    let mut result: Vec<NodeId> = Vec::new();
    let mut pending: Vec<NodeId> = vec![root];
    while let Some(node) = pending.pop() {
        result.push(node);
        pending.extend(_children(ast, node).into_iter().rev());
    }
    result
}

fn relation_read_raw(read: &RelationReadExpression) -> NodeId {
    match read {
        RelationReadExpression::AnyExpr(id) => id.raw(),
        RelationReadExpression::CollectRelationExpr(id) => id.raw(),
        RelationReadExpression::RelationExistsExpr(id) => id.raw(),
        RelationReadExpression::RelationMembershipExpr(id) => id.raw(),
        RelationReadExpression::RelationScalarExpr(id) => id.raw(),
    }
}

/// py: `_project/query_parameters.py:605`: header names colliding with any
/// other visible name, and inputs or relation reads naming a parameterized
/// query; both need resolved relation names and the completed field names
/// of each input, keyed by its owner occurrence.
///
/// Every relation body is read, relation lets and the body of a declaration
/// with lets included, each through its own scoped relation names; the
/// names of an entry query include those of each of its relation lets.
pub fn query_parameter_semantic_diagnostics(
    ast: &Ast,
    resolutions: Option<&Arc<ProjectModuleRelationResolutionSet>>,
    catalogs: Option<&Arc<ProjectModuleCatalogSet>>,
    input_fields: &IndexMap<Arc<ProjectDeclarationOccurrence>, BTreeSet<String>>,
) -> Vec<Arc<Diagnostic>> {
    let (Some(resolutions), Some(catalogs)) = (resolutions, catalogs) else {
        return Vec::new();
    };
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    for environment in &resolutions.environments {
        // An expression read binds its whole block like an input does.
        for item in &environment.expression_reads {
            if let Some(symbol) = &item.target_symbol
                && _parameterized(ast, &symbol.target_occurrence.definition)
            {
                found.push(_diagnostic(
                    INPUT_CODE,
                    INPUT_MESSAGE,
                    node_span(ast, relation_read_raw(&item.read.expression)),
                ));
            }
        }
        for catalog in catalogs.find_module_path(&environment.module.path) {
            for owner in catalog.relation_owners() {
                let definition = &owner.definition;
                for (name, span) in _relation_inputs(ast, definition) {
                    if environment
                        .find_scoped_relation_name(&owner, &name)
                        .iter()
                        .any(|symbol| _parameterized(ast, &symbol.target_occurrence.definition))
                    {
                        found.push(_diagnostic(INPUT_CODE, INPUT_MESSAGE, &span));
                    }
                }
                let OccurrenceDefinition::Definition(Definition::QueryDef(query)) = definition
                else {
                    continue;
                };
                if ast.get(*query).parameters.is_empty() {
                    continue;
                }
                let mut names =
                    _visible_names(ast, &owner, *query, environment, &catalog, input_fields);
                // Each relation let reads the header too: its name and every
                // name visible in its own body are collisions as well.
                for item in catalog.find_lets(owner.declaration_position) {
                    names.insert(item.identity.declared_name.clone());
                    if let OccurrenceDefinition::Definition(Definition::QueryDef(let_query)) =
                        &item.definition
                    {
                        names.extend(_visible_names(
                            ast,
                            &item,
                            *let_query,
                            environment,
                            &catalog,
                            input_fields,
                        ));
                    }
                }
                let mut seen: BTreeSet<&str> = BTreeSet::new();
                for parameter in &ast.get(*query).parameters {
                    let parameter = ast.get(*parameter);
                    if names.contains(&parameter.name) && !seen.contains(parameter.name.as_str()) {
                        found.push(_diagnostic(
                            COLLISION_CODE,
                            COLLISION_MESSAGE,
                            &parameter.span,
                        ));
                    }
                    seen.insert(&parameter.name);
                }
            }
        }
    }
    found.sort_by(|left, right| {
        let key = |item: &Arc<Diagnostic>| {
            (
                item.location.path.clone().unwrap_or_default(),
                item.location.line,
                item.location.column,
                item.code.clone(),
            )
        };
        key(left).cmp(&key(right))
    });
    found
}

/// py: `_project/query_parameters.py:682`
pub fn _parameterized(ast: &Ast, definition: &OccurrenceDefinition) -> bool {
    match definition {
        OccurrenceDefinition::Definition(Definition::QueryDef(query)) => {
            !ast.get(*query).parameters.is_empty()
        }
        _ => false,
    }
}

/// py: `_project/query_parameters.py:686`
pub fn _relation_inputs(ast: &Ast, definition: &OccurrenceDefinition) -> Vec<(String, Span)> {
    let (from_clause, join_clauses) = match definition {
        OccurrenceDefinition::Definition(Definition::TableDef(table)) => {
            let table: &TableDef = ast.get(*table);
            (table.from_clause, &table.join_clauses)
        }
        OccurrenceDefinition::Definition(Definition::QueryDef(query)) => {
            let query = ast.get(*query);
            (query.from_clause, &query.join_clauses)
        }
        OccurrenceDefinition::Definition(Definition::SetRelationDef(set)) => {
            let set: &SetRelationDef = ast.get(*set);
            return ast
                .get(set.body)
                .operands
                .iter()
                .map(|operand| {
                    let operand = ast.get(*operand);
                    (operand.relation_name.clone(), operand.span.clone())
                })
                .collect();
        }
        _ => return Vec::new(),
    };
    let from_clause = ast.get(from_clause);
    let mut inputs = vec![(from_clause.source_name.clone(), from_clause.span.clone())];
    inputs.extend(join_clauses.iter().map(|clause| {
        let clause = ast.get(*clause);
        (clause.target_relation_name.clone(), clause.span.clone())
    }));
    inputs
}

/// py: `_project/query_parameters.py:704`
pub fn _visible_names(
    ast: &Ast,
    owner: &Arc<ProjectDeclarationOccurrence>,
    definition: Id<QueryDef>,
    environment: &Arc<ProjectModuleRelationResolutionEnvironment>,
    catalog: &Arc<ProjectModuleCatalog>,
    input_fields: &IndexMap<Arc<ProjectDeclarationOccurrence>, BTreeSet<String>>,
) -> BTreeSet<String> {
    let definition = ast.get(definition);
    let mut names: BTreeSet<String> = environment
        .symbols
        .iter()
        .map(|symbol| symbol.local_name.clone())
        .collect();
    if let Some(clause) = definition.let_clause {
        names.extend(
            ast.get(clause)
                .bindings
                .iter()
                .map(|binding| ast.get(*binding).name.clone()),
        );
    }
    for item in &definition.select_items {
        let item = ast.get(*item);
        if let Some(alias) = &item.alias {
            names.insert(alias.clone());
        } else if let Expr::NameExpr(name) = item.expression {
            names.insert(ast.get(name).name.clone());
        } else if let Expr::DottedNameExpr(name) = item.expression {
            names.insert(ast.get(name).parts.last().expect("dotted parts").clone());
        }
    }
    names.extend(
        definition
            .named_windows
            .iter()
            .map(|window| ast.get(*window).name.clone()),
    );
    let from_clause = ast.get(definition.from_clause);
    if let Some(binding) = &from_clause.binding_name {
        // A FROM through `let r = relation` names its input r.
        names.insert(binding.clone());
    }
    for clause in &definition.join_clauses {
        names.insert(ast.get(*clause).target_binding_name.clone());
    }
    let mut symbols = environment.find_scoped_relation_name(owner, &from_clause.source_name);
    for clause in &definition.join_clauses {
        // An Unnest JOIN reads its occurrence by identity (D-S05-1).
        match catalog.find_unnest(ast, owner, *clause) {
            None => symbols.extend(
                environment
                    .find_scoped_relation_name(owner, &ast.get(*clause).target_relation_name),
            ),
            Some(unnest) => symbols.extend(environment.find_unnest_symbol(&unnest)),
        }
    }
    for symbol in symbols {
        // An input without a concrete completed output has no field names
        // here; it also leaves the completed result unsuccessful, so no
        // header name ever binds a read in its place.
        if let Some(fields) = input_fields.get(&symbol.target_occurrence) {
            names.extend(fields.iter().cloned());
        }
    }
    names
}
