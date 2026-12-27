//! Mirror of `pietto._project.row_expression_type_facts` (`src/pietto/_project/row_expression_type_facts.py`, 1007 lines; Pietto 191f0eed).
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

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CapturedFieldExpr, CollectRelationExpr, Expr, Id, NameOrDotted, NodeId,
    WindowExpr,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::semantic::aggregates::{
    child_expressions, contains_semantic_aggregate, expressions_below, list_generator_of,
};
use pietto_semantic::semantic::decimal_types::Digits;
use pietto_semantic::semantic::expressions::{
    _builtin_value_type, _reads_only_null, NameExprs, NameTypes, TypeMap, always_null,
    infer_row_expression,
};
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};

use crate::_project::let_scope_facts::ProjectRelationLetScopeFacts;
use crate::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowSchema,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652 as SymbolDefinition, NameExprOrDottedNameExpr,
    TableDefOrQueryDef, ValueTypeOrDiagnostic,
};

type Captured = IndexMap<Id<CapturedFieldExpr>, ValueTypeOrDiagnostic>;

/// `definition.<field>` of a table or query definition.
macro_rules! body {
    ($ast:expr, $definition:expr, $field:ident) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => &$ast.get(*id).$field,
            TableDefOrQueryDef::QueryDef(id) => &$ast.get(*id).$field,
        }
    };
}

fn name_or_dotted(key: NameOrDotted) -> Expr {
    match key {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// `type(leaf) in {NameExpr, DottedNameExpr}`
fn is_name_or_dotted(leaf: Expr) -> bool {
    matches!(leaf, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
}

/// `definition.from_clause.binding_name or definition.from_clause.source_name`
fn from_source(ast: &Ast, definition: &TableDefOrQueryDef) -> String {
    let from = ast.get(*body!(ast, definition, from_clause));
    from.binding_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| from.source_name.clone())
}

fn select_expressions(ast: &Ast, definition: &TableDefOrQueryDef) -> Vec<Expr> {
    body!(ast, definition, select_items)
        .iter()
        .map(|item| ast.get(*item).expression)
        .collect()
}

fn let_expressions(ast: &Ast, definition: &TableDefOrQueryDef) -> Vec<Expr> {
    body!(ast, definition, let_clause).map_or_else(Vec::new, |clause| {
        ast.get(clause)
            .bindings
            .iter()
            .map(|binding| ast.get(*binding).expression)
            .collect()
    })
}

/// py: `_project/row_expression_type_facts.py:60`
pub const _PROJECT_BUILTIN_TYPE_NAMES: &[&str] = &[
    "Any",
    "Bool",
    "Bytes",
    "Date",
    "Decimal",
    "Duration",
    "Float",
    "Instant",
    "Int",
    "Json",
    "Text",
    "Timestamp",
    "UUID",
];

/// py: `_project/row_expression_type_facts.py:75`
pub static _UNKNOWN_PROJECT_FIELD_VALUE_TYPE: LazyLock<Arc<ValueType>> = LazyLock::new(|| {
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: "<unknown>".to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::Unknown,
        kind: ValueTypeKind::Unknown,
        digits: Default::default(),
    })
});

/// py: `_project/row_expression_type_facts.py:83`
pub const NESTED_IN_SCALAR_READ: &str = "a scalar read";

/// py: `_project/row_expression_type_facts.py:84`
pub const NESTED_IN_IN_READ: &str = "an in read";

/// py: `_project/row_expression_type_facts.py:87`
pub fn is_nested_relation_field(field: Option<&Arc<ProjectRowField>>) -> bool {
    field.is_some_and(|field| field.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation)
}

/// py: `_project/row_expression_type_facts.py:96` — keyed by node identity (`id(node)`).
pub fn nested_reference_positions(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
) -> IndexMap<NodeId, String> {
    let mut positions: IndexMap<NodeId, String> = IndexMap::new();
    for (expression, label) in _body_places(ast, definition) {
        let mut pending = vec![(expression, label)];
        while let Some((node, mut place)) = pending.pop() {
            match node {
                Expr::WindowExpr(_) => "a window".clone_into(&mut place),
                Expr::AnyExpr(_) => "an ANY test".clone_into(&mut place),
                _ => {}
            }
            positions.entry(node.raw()).or_insert_with(|| place.clone());
            pending.extend(
                _place_children(ast, node)
                    .into_iter()
                    .map(|child| (child, place.clone())),
            );
        }
    }
    positions
}

/// py: `_project/row_expression_type_facts.py:119`
pub fn _body_places(ast: &Ast, definition: &TableDefOrQueryDef) -> Vec<(Expr, String)> {
    let mut places: Vec<(Expr, String)> = Vec::new();
    let mut add = |expression: Expr, label: &str| places.push((expression, label.to_owned()));
    for expression in let_expressions(ast, definition) {
        add(expression, "a row let");
    }
    for join in body!(ast, definition, join_clauses) {
        if let Some(on) = ast.get(*join).on_clause {
            add(ast.get(on).expression, "JOIN ON");
        }
    }
    if let Some(clause) = *body!(ast, definition, where_clause) {
        add(ast.get(clause).expression, "WHERE");
    }
    for expression in select_expressions(ast, definition) {
        add(expression, "a SELECT expression");
    }
    if let Some(clause) = *body!(ast, definition, group_by_clause) {
        for key in &ast.get(clause).items {
            add(name_or_dotted(ast.get(*key).key), "GROUP BY");
        }
    }
    if let Some(clause) = *body!(ast, definition, satisfying_clause) {
        add(ast.get(clause).expression, "HAVING");
    }
    for window in body!(ast, definition, named_windows) {
        if let Some(spec) = ast.get(*window).spec {
            let spec = ast.get(spec);
            for value in &spec.partition_by {
                add(*value, "a window");
            }
            for order in &spec.order_by {
                add(ast.get(*order).expression, "a window");
            }
        }
    }
    if let Some(clause) = *body!(ast, definition, qualify_clause) {
        add(ast.get(clause).expression, "QUALIFY");
    }
    if let Some(clause) = *body!(ast, definition, order_by_clause) {
        for order in &ast.get(clause).items {
            add(ast.get(*order).expression, "ORDER BY");
        }
    }
    places
}

/// py: `_project/row_expression_type_facts.py:154`
pub fn _place_children(ast: &Ast, node: Expr) -> Vec<Expr> {
    match node {
        Expr::WindowExpr(id) => {
            let window = ast.get(id);
            let spec = ast.get(window.spec);
            let mut children = vec![Expr::CallExpr(window.call)];
            children.extend(spec.partition_by.iter().copied());
            children.extend(spec.order_by.iter().map(|item| ast.get(*item).expression));
            children
        }
        Expr::AnyExpr(id) => vec![ast.get(id).predicate],
        _ => child_expressions(ast, node),
    }
}

/// py: `_project/row_expression_type_facts.py:168`
///
/// # Panics
/// Python's `TypeError` for a leaf that is no name or read.
pub fn nested_reference_text(ast: &Ast, leaf: Expr) -> String {
    match leaf {
        Expr::NameExpr(id) => ast.get(id).name.clone(),
        Expr::DottedNameExpr(id) => ast.get(id).parts.join("."),
        Expr::CapturedFieldExpr(id) => {
            let node = ast.get(id);
            format!("{}.{}", node.capture, node.field)
        }
        Expr::RelationScalarExpr(id) => {
            let node = ast.get(id);
            format!("{}.{}", node.relation_name, node.column_name)
        }
        _ => panic!("A nested field reference is a name or a read."),
    }
}

/// py: `_project/row_expression_type_facts.py:182`
pub static NESTED_CARRY_REFUSALS: LazyLock<IndexMap<String, (String, String)>> = LazyLock::new(
    || {
        [
            (
                "relation let",
                "cannot be selected in a relation let: select it in the table or query itself.",
                "Select only the scalar fields you need in the let.",
            ),
            (
                "right or full join",
                "cannot be selected beside a RIGHT or FULL JOIN: such a JOIN does not carry a collected relation.",
                "Use a cross, inner or left join to keep the nested field.",
            ),
            (
                "grouped",
                "cannot be selected in a table or query with GROUP BY or an aggregate: it is no group key and has no aggregate.",
                "Group in another table or query and join it here.",
            ),
            (
                "distinct",
                "cannot be part of SELECT DISTINCT: a collected relation has no equality.",
                "Make the scalar rows distinct in another table or query and join it here.",
            ),
            (
                "window",
                "cannot be selected beside a window or QUALIFY yet.",
                "Compute the window in another table or query and join it here.",
            ),
        ]
        .into_iter()
        .map(|(key, message, suggestion)| {
            (key.to_owned(), (message.to_owned(), suggestion.to_owned()))
        })
        .collect()
    },
);

/// py: `_project/row_expression_type_facts.py:208`
pub fn is_nested_carry_item(ast: &Ast, leaf: Expr, definition: &TableDefOrQueryDef) -> bool {
    ast.inlined_arguments(leaf).is_empty() && select_expressions(ast, definition).contains(&leaf)
}

/// py: `_project/row_expression_type_facts.py:214`
pub fn is_nested_group_key(ast: &Ast, leaf: Expr, definition: &TableDefOrQueryDef) -> bool {
    if !is_name_or_dotted(leaf) || !body!(ast, definition, join_clauses).is_empty() {
        return false;
    }
    let Some(clause) = *body!(ast, definition, group_by_clause) else {
        return false;
    };
    let last = |expression: Expr| {
        let text = nested_reference_text(ast, expression);
        text.rsplit('.').next().unwrap_or_default().to_owned()
    };
    let name = last(leaf);
    ast.get(clause).items.iter().any(|item| {
        let key = name_or_dotted(ast.get(*item).key);
        key == leaf || last(key) == name
    })
}

/// py: `_project/row_expression_type_facts.py:233`
pub fn nested_carry_refusal(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    relation_let: bool,
    leaf: Option<Expr>,
) -> Option<String> {
    if relation_let {
        return Some("relation let".to_owned());
    }
    let joins = body!(ast, definition, join_clauses);
    if joins.iter().any(|join| {
        matches!(
            ast.get(*join).kind,
            AuthoredJoinKind::Right | AuthoredJoinKind::Full
        )
    }) {
        return Some("right or full join".to_owned());
    }
    let mut expressions = select_expressions(ast, definition);
    expressions.extend(let_expressions(ast, definition));
    expressions.extend(
        joins
            .iter()
            .filter_map(|join| ast.get(*join).on_clause)
            .map(|on| ast.get(on).expression),
    );
    if let Some(clause) = *body!(ast, definition, where_clause) {
        expressions.push(ast.get(clause).expression);
    }
    if let Some(clause) = *body!(ast, definition, satisfying_clause) {
        expressions.push(ast.get(clause).expression);
    }
    if let Some(clause) = *body!(ast, definition, order_by_clause) {
        expressions.extend(
            ast.get(clause)
                .items
                .iter()
                .map(|item| ast.get(*item).expression),
        );
    }
    let keyed = leaf.is_some() && joins.is_empty();
    if (body!(ast, definition, group_by_clause).is_some()
        || expressions
            .iter()
            .any(|item| contains_semantic_aggregate(ast, *item)))
        && !(keyed && leaf.is_some_and(|leaf| is_nested_group_key(ast, leaf, definition)))
    {
        return Some("grouped".to_owned());
    }
    if body!(ast, definition, distinct_clause).is_some() && !keyed {
        return Some("distinct".to_owned());
    }
    if body!(ast, definition, qualify_clause).is_some()
        || expressions.iter().any(|item| _contains_window(ast, *item))
    {
        return Some("window".to_owned());
    }
    None
}

/// py: `_project/row_expression_type_facts.py:279`
pub fn admits_nested_carry(
    ast: &Ast,
    leaf: Expr,
    definition: &TableDefOrQueryDef,
    relation_let: bool,
) -> bool {
    is_name_or_dotted(leaf)
        && is_nested_carry_item(ast, leaf, definition)
        && nested_carry_refusal(ast, definition, relation_let, Some(leaf)).is_none()
}

/// py: `_project/row_expression_type_facts.py:290`
pub fn admits_nested_key(
    ast: &Ast,
    leaf: Expr,
    definition: &TableDefOrQueryDef,
    relation_let: bool,
) -> bool {
    !relation_let
        && is_name_or_dotted(leaf)
        && body!(ast, definition, group_by_clause).is_some_and(|clause| {
            ast.get(clause)
                .items
                .iter()
                .any(|item| name_or_dotted(ast.get(*item).key) == leaf)
        })
        && is_nested_group_key(ast, leaf, definition)
        && nested_carry_refusal(ast, definition, false, Some(leaf)).is_none()
}

/// py: `_project/row_expression_type_facts.py:306`
pub fn list_operands(ast: &Ast, expression: Expr) -> Vec<Expr> {
    let mut found: Vec<Expr> = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if let Expr::CallExpr(id) = node {
            let read =
                list_generator_of(ast, node).and_then(|generator| ast.get(generator).source_read);
            if let Some(read) = read {
                found.push(Expr::DottedNameExpr(read));
            } else {
                let call = ast.get(id);
                if let NameOrDotted::NameExpr(callee) = call.callee
                    && ast.get(callee).name == "len"
                    && call.arguments.len() == 1
                    && is_name_or_dotted(call.arguments[0])
                {
                    found.push(call.arguments[0]);
                }
            }
        }
        pending.extend(child_expressions(ast, node));
    }
    found
}

/// py: `_project/row_expression_type_facts.py:330`
pub fn reads_collected_list(
    ast: &Ast,
    expression: Expr,
    input_schema: &Arc<ProjectRowSchema>,
) -> bool {
    list_operands(ast, expression).into_iter().any(|operand| {
        let name = match operand {
            Expr::DottedNameExpr(id) if ast.get(id).parts.len() == 2 => &ast.get(id).parts[1],
            Expr::NameExpr(id) => &ast.get(id).name,
            _ => return false,
        };
        is_nested_relation_field(input_schema.fields.get(name))
    })
}

/// py: `_project/row_expression_type_facts.py:348`
pub fn admits_list_operand(
    ast: &Ast,
    leaf: Expr,
    definition: &TableDefOrQueryDef,
    relation_let: bool,
) -> bool {
    !matches!(leaf, Expr::NameExpr(_)) && _in_list_place(ast, leaf, definition, relation_let)
}

/// py: `_project/row_expression_type_facts.py:364`
pub fn _in_list_place(
    ast: &Ast,
    leaf: Expr,
    definition: &TableDefOrQueryDef,
    relation_let: bool,
) -> bool {
    let mut places = select_expressions(ast, definition);
    places.extend(let_expressions(ast, definition));
    if let Some(clause) = *body!(ast, definition, where_clause) {
        places.push(ast.get(clause).expression);
    }
    !relation_let
        && body!(ast, definition, join_clauses).is_empty()
        && nested_carry_refusal(ast, definition, false, None).is_none()
        && places
            .into_iter()
            .any(|place| list_operands(ast, place).contains(&leaf))
}

/// py: `_project/row_expression_type_facts.py:380`
pub fn _contains_window(ast: &Ast, expression: Expr) -> bool {
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if matches!(node, Expr::WindowExpr(_)) {
            return true;
        }
        pending.extend(child_expressions(ast, node));
    }
    false
}

/// py: `_project/row_expression_type_facts.py:390`
pub fn nested_reference_diagnostic(
    ast: &Ast,
    leaf: Expr,
    definition: &TableDefOrQueryDef,
    root: Option<Expr>,
    relation_let: bool,
) -> Arc<Diagnostic> {
    if let Expr::NameExpr(id) = leaf
        && _in_list_place(ast, leaf, definition, relation_let)
    {
        let source = from_source(ast, definition);
        let hint = format!("write `len({source}.{})`", ast.get(id).name);
        return _error(
            ast,
            "PIE-S2334",
            &format!("len reads a row's collected list through its row; {hint}"),
            leaf.raw(),
            &hint,
        );
    }
    if is_nested_carry_item(ast, leaf, definition) {
        if let Some(refusal) = nested_carry_refusal(ast, definition, relation_let, Some(leaf)) {
            let (message, suggestion) = &NESTED_CARRY_REFUSALS[&refusal];
            return _error(
                ast,
                "PIE-S2805",
                &format!(
                    "Nested relation field {} {message}",
                    nested_reference_text(ast, leaf)
                ),
                leaf.raw(),
                suggestion,
            );
        }
        return _error(
            ast,
            "PIE-S2805",
            &format!(
                "Nested relation field {} cannot be selected here yet: only the table or query \
                 that collects it outputs it.",
                nested_reference_text(ast, leaf)
            ),
            leaf.raw(),
            "Select only the scalar fields you need here.",
        );
    }
    let positions = nested_reference_positions(ast, definition);
    let position = positions
        .get(&leaf.raw())
        .or_else(|| root.and_then(|root| positions.get(&root.raw())))
        .map_or("a SELECT expression", String::as_str);
    let suggestion = list_suggestion(ast, leaf, definition, root, relation_let);
    nested_value_diagnostic(ast, leaf, position, None, suggestion.as_deref())
}

/// py: `_project/row_expression_type_facts.py:454`
pub fn list_suggestion(
    ast: &Ast,
    leaf: Expr,
    definition: &TableDefOrQueryDef,
    root: Option<Expr>,
    relation_let: bool,
) -> Option<String> {
    let text = nested_reference_text(ast, leaf);
    let joined = !body!(ast, definition, join_clauses).is_empty();
    let counted = match leaf {
        Expr::NameExpr(_) if joined => None,
        Expr::NameExpr(_) => Some(format!("{}.{text}", from_source(ast, definition))),
        _ => Some(text.clone()),
    };
    let mut pending: Vec<Expr> = root.into_iter().collect();
    pending.extend(
        _body_places(ast, definition)
            .into_iter()
            .map(|(expression, _)| expression),
    );
    let mut listed = false;
    while let Some(node) = pending.pop() {
        if let Expr::CallExpr(id) = node {
            let call = ast.get(id);
            // shortcut: `node.arguments == (leaf,)` by identity; Python also takes a
            // structurally equal copy, which no caller passes (each leaf is read from this tree).
            if let NameOrDotted::NameExpr(callee) = call.callee
                && matches!(ast.get(callee).name.as_str(), "count" | "len")
                && call.arguments == [leaf]
            {
                if ast.get(callee).name == "count"
                    && let Some(counted) = &counted
                {
                    return Some(format!("Count the list with `len({counted})`."));
                }
                listed = true;
            }
        }
        listed = listed
            || list_generator_of(ast, node).is_some_and(|generator| {
                ast.get(generator).source_read.map(Expr::DottedNameExpr) == Some(leaf)
            });
        pending.extend(_place_children(ast, node));
    }
    if !listed {
        return None;
    }
    if joined
        && !relation_let
        && is_name_or_dotted(leaf)
        && nested_carry_refusal(ast, definition, false, None).is_none()
    {
        let example = match text.rsplit_once('.') {
            Some((_, last)) => format!(", as in `{last} = {text}`,"),
            None => String::new(),
        };
        return Some(format!(
            "A table or query with a JOIN reads no list yet: select the list as it is \
             here{example} and read it with `len`, `sum` or `any` in a later table or query \
             that reads it with `from`."
        ));
    }
    Some(
        "Read the list with `len`, `sum` or `any` in a SELECT item, a row `let` or the WHERE \
         of a table or query without JOIN, GROUP BY, an aggregate, DISTINCT, a window or \
         QUALIFY, and order or group by that output in a later table or query that reads it \
         with `from`."
            .to_owned(),
    )
}

/// py: `_project/row_expression_type_facts.py:521`
pub fn nested_value_diagnostic(
    ast: &Ast,
    leaf: Expr,
    position: &str,
    r#ref: Option<&str>,
    suggestion: Option<&str>,
) -> Arc<Diagnostic> {
    let reference = r#ref
        .filter(|text| !text.is_empty())
        .map_or_else(|| nested_reference_text(ast, leaf), str::to_owned);
    _error(
        ast,
        "PIE-S2805",
        &format!(
            "Nested relation field {reference} cannot be read in {position}: a collected \
             relation has no comparison, ordering, grouping or scalar value."
        ),
        leaf.raw(),
        suggestion.filter(|text| !text.is_empty()).unwrap_or(
            "Filter, order or group the collected rows inside the let that is collected.",
        ),
    )
}

/// py: `_project/row_expression_type_facts.py:542`
pub fn nested_order_diagnostic(ast: &Ast, leaf: Expr, place: &str) -> Arc<Diagnostic> {
    let role = if place == "GROUP BY" {
        "a GROUP BY key"
    } else {
        "part of SELECT DISTINCT"
    };
    _error(
        ast,
        "PIE-S2805",
        &format!(
            "Nested relation field {} cannot be {role}: the ORDER BY of its collected let does \
             not end in a declared unique key, so rows that tie have no promised order.",
            nested_reference_text(ast, leaf)
        ),
        leaf.raw(),
        "End the `order by` of the collected let with the fields of a `unique(...)` key of its \
         source, such as `id`.",
    )
}

/// py: `_project/row_expression_type_facts.py:558`
pub fn nested_distinct_diagnostic(
    ast: &Ast,
    expression: Id<CollectRelationExpr>,
) -> Arc<Diagnostic> {
    let name = &ast.get(expression).relation_name;
    _error(
        ast,
        "PIE-S2805",
        &format!(
            "Collect relation read {name} cannot be part of SELECT DISTINCT: a collected \
             relation has no equality."
        ),
        expression.raw(),
        "Make the rows distinct in another table or query, read it with `from` here, and \
         collect without DISTINCT.",
    )
}

/// py: `_project/row_expression_type_facts.py:573`
pub fn nested_set_operand_diagnostic(
    ast: &Ast,
    operand: NodeId,
    operand_name: &str,
    field_name: &str,
) -> Arc<Diagnostic> {
    _error(
        ast,
        "PIE-S2805",
        &format!(
            "Set operand {operand_name} outputs nested relation field {field_name}: a set \
             operation over a collected relation is not available."
        ),
        operand,
        "Leave the nested field out of the set operands.",
    )
}

/// py: `_project/row_expression_type_facts.py:588`
pub fn without_nested_window_refusal(
    ast: &Ast,
    diagnostics: &[Arc<Diagnostic>],
    window: Id<WindowExpr>,
    reason: &str,
    nested: &[Option<Arc<SourceLocation>>],
) -> Vec<Arc<Diagnostic>> {
    let kept = diagnostics.to_vec();
    let node = ast.get(window);
    let spec = ast.get(node.spec);
    let arguments = &ast.get(node.call).arguments;
    // Python's clamped `arguments[start:end]`.
    let slice = |start: usize, end: usize| {
        arguments[start.min(arguments.len())..end.min(arguments.len())].to_vec()
    };
    // The values read by each step `analyze_window_computation` refuses for a
    // value of no concrete type, by that refusal's reason.
    let step: Vec<Expr> = match reason {
        "window partition field type must be concrete" => spec.partition_by.clone(),
        "window order field type must be concrete" => spec
            .order_by
            .iter()
            .map(|item| ast.get(*item).expression)
            .collect(),
        "navigation value type must be concrete" | "frame-value input type must be concrete" => {
            slice(0, 1)
        }
        "navigation default type must be concrete" => slice(2, 3),
        _ => Vec::new(),
    };
    if let Some(last) = kept.last()
        && last.location == node_location(ast, node.call.raw())
        && step.iter().any(|value| {
            scalar_field_reference_leaves(ast, *value)
                .into_iter()
                .any(|leaf| {
                    let raw = match leaf {
                        NameExprOrDottedNameExpr::NameExpr(id) => id.raw(),
                        NameExprOrDottedNameExpr::DottedNameExpr(id) => id.raw(),
                    };
                    nested.contains(&Some(node_location(ast, raw)))
                })
        })
    {
        return kept[..kept.len() - 1].to_vec();
    }
    kept
}

/// py: `_project/row_expression_type_facts.py:627`
pub fn node_location(ast: &Ast, node: NodeId) -> Arc<SourceLocation> {
    pietto_semantic::py::location(pietto_semantic::py::span(ast, node))
}

/// py: `_project/row_expression_type_facts.py:638`
pub fn _error(
    ast: &Ast,
    code: &str,
    message: &str,
    node: NodeId,
    suggestion: &str,
) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        node_location(ast, node),
        Some(pyvalue::PyStr::from(suggestion)),
    ))
}

/// py: `_project/row_expression_type_facts.py:648`
pub fn scalar_field_reference_leaves(ast: &Ast, expression: Expr) -> Vec<NameExprOrDottedNameExpr> {
    expressions_below(ast, expression)
        .filter_map(|node| match node {
            Expr::NameExpr(id) => Some(NameExprOrDottedNameExpr::NameExpr(id)),
            Expr::DottedNameExpr(id) => Some(NameExprOrDottedNameExpr::DottedNameExpr(id)),
            _ => None,
        })
        .collect()
}

/// py: `_project/row_expression_type_facts.py:665`
pub fn scalar_read_types_within(
    ast: &Ast,
    expression: Expr,
    read_types: Option<&TypeMap>,
) -> TypeMap {
    let mut result = TypeMap::new();
    let Some(read_types) = read_types.filter(|types| !types.is_empty()) else {
        return result;
    };
    for node in expressions_below(ast, expression) {
        if matches!(node, Expr::RelationScalarExpr(_))
            && let Some(typed) = read_types.get(&node)
        {
            result.insert(node, Arc::clone(typed));
        }
    }
    result
}

/// py: `_project/row_expression_type_facts.py:680`
pub fn project_row_field_to_semantic_value_type(
    field: &Arc<ProjectRowField>,
    effective_nullability: ProjectRowFieldNullability,
    shapes: bool,
) -> Arc<ValueType> {
    let resolved_type = _semantic_resolved_type(&field.resolved_type, shapes);
    if resolved_type.kind == TypeKind::Unknown {
        return Arc::clone(&_UNKNOWN_PROJECT_FIELD_VALUE_TYPE);
    }
    Arc::new(ValueType {
        resolved_type,
        nullability: _semantic_nullability(effective_nullability),
        kind: ValueTypeKind::Known,
        digits: field.resolved_type.digits,
    })
}

/// The kernel's `infer_row_expression` with the keywords these helpers pass.
fn infer(
    ast: &Ast,
    expression: Expr,
    row_schema: &RowSchema,
    value_types: &mut TypeMap,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    report_unknown_name: bool,
    field_qualifier: Option<&str>,
    bare_value_types: Option<&NameTypes>,
    bare_value_expressions: Option<&NameExprs>,
    suppressed_unknown_names: Option<&BTreeSet<String>>,
    relation_columns: Option<&TypeMap>,
    captured_value_types: Option<&Captured>,
) -> Arc<ValueType> {
    // shortcut: the skeleton-shaped bridge (an arena copy per call); move to
    // `infer_row_expression_in` once the callers hold a `&mut Ast`.
    infer_row_expression(
        ast,
        expression,
        row_schema,
        value_types,
        diagnostics,
        report_unknown_name,
        field_qualifier,
        bare_value_types,
        bare_value_expressions,
        suppressed_unknown_names,
        None,
        relation_columns,
        captured_value_types,
        &[],
    )
}

/// py: `_project/row_expression_type_facts.py:702`
pub fn build_project_row_expression_value_types(
    ast: &Ast,
    expressions: &[Expr],
    input_schema: &Arc<ProjectRowSchema>,
    relation_qualifier: Option<&str>,
    bare_value_types: Option<&NameTypes>,
    bare_value_expressions: Option<&NameExprs>,
    read_types: Option<&TypeMap>,
    captured_value_types: Option<&Captured>,
) -> TypeMap {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "row_expression_type_facts.build_project_row_expression_value_types",
    );
    let mut value_types = TypeMap::new();
    if input_schema.is_unknown {
        return value_types;
    }
    let row_schema = project_row_schema_to_semantic_row_schema(input_schema, false);
    for &expression in expressions {
        if contains_semantic_aggregate(ast, expression) {
            continue;
        }
        let mut scratch_value_types = scalar_read_types_within(ast, expression, read_types);
        let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
        let root_value_type = infer(
            ast,
            expression,
            &row_schema,
            &mut scratch_value_types,
            &mut diagnostics,
            !matches!(expression, Expr::NameExpr(_)),
            relation_qualifier,
            bare_value_types,
            bare_value_expressions,
            None,
            read_types,
            captured_value_types,
        );
        if !diagnostics.is_empty()
            || root_value_type.kind != ValueTypeKind::Known
            || !scratch_value_types.contains_key(&expression)
            || scratch_value_types
                .values()
                .any(|value_type| value_type.kind != ValueTypeKind::Known)
        {
            continue;
        }
        value_types.extend(scratch_value_types);
    }
    value_types
}

/// py: `_project/row_expression_type_facts.py:758`
pub fn untyped_null_parts(
    ast: &Ast,
    expression: Expr,
    value_types: &TypeMap,
    lets: &NameExprs,
) -> bool {
    let mut names: IndexMap<String, bool> = IndexMap::new();
    for (name, value) in lets {
        let null = always_null(ast, *value, Some(&names));
        names.insert(name.clone(), null);
    }
    let mut untyped = false;
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        let Some(value_type) = value_types.get(&node) else {
            return false;
        };
        if value_type.kind == ValueTypeKind::Known {
            pending.extend(child_expressions(ast, node));
        } else if _reads_only_null(ast, node, lets) || always_null(ast, node, Some(&names)) {
            untyped = true;
        } else {
            return false;
        }
    }
    untyped
}

/// A type for each part of an output that is only None. Nothing but a set operation reads that
/// output, and it writes a NULL of its column's type, so any type does here.
pub fn type_unread_none(value_types: &mut TypeMap) {
    let some = _builtin_value_type("Bool", EffectiveNullability::Nullable);
    for value in value_types.values_mut() {
        if value.kind != ValueTypeKind::Known {
            *value = Arc::clone(&some);
        }
    }
}

/// py: `_project/row_expression_type_facts.py:792`
pub fn untyped_null_type(
    ast: &Ast,
    expression: Expr,
    input_schema: &Arc<ProjectRowSchema>,
    let_scope: Option<&Arc<ProjectRelationLetScopeFacts>>,
    relation_qualifier: Option<&str>,
    read_types: Option<&TypeMap>,
    captured_value_types: Option<&Captured>,
) -> Option<(Arc<ProjectResolvedType>, ProjectRowFieldNullability)> {
    if input_schema.is_unknown {
        return None;
    }
    let let_types = let_scope
        .map(|scope| &scope.binding_value_types)
        .filter(|types| !types.is_empty());
    let mut lets = NameExprs::new();
    if let (Some(scope), Some(types)) = (let_scope, let_types) {
        for name in types.keys() {
            lets.insert(name.clone(), scope.binding_expressions[name]);
        }
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut value_types = scalar_read_types_within(ast, expression, read_types);
    let value_type = infer(
        ast,
        expression,
        &project_row_schema_to_semantic_row_schema(input_schema, false),
        &mut value_types,
        &mut diagnostics,
        true,
        relation_qualifier,
        let_types,
        let_types.map(|_| &lets),
        None,
        read_types,
        captured_value_types,
    );
    value_types.insert(expression, Arc::clone(&value_type));
    if !diagnostics.is_empty() || !untyped_null_parts(ast, expression, &value_types, &lets) {
        return None;
    }
    if value_type.kind == ValueTypeKind::Unknown {
        return Some((
            Arc::new(ProjectResolvedType {
                name: _UNKNOWN_PROJECT_FIELD_VALUE_TYPE.resolved_type.name.clone(),
                kind: ProjectResolvedTypeKind::Unknown,
                symbol: None,
                nested: None,
                digits: Digits::default(),
            }),
            ProjectRowFieldNullability::Nullable,
        ));
    }
    let resolved = &value_type.resolved_type;
    if resolved.kind != TypeKind::Builtin
        || !_PROJECT_BUILTIN_TYPE_NAMES.contains(&resolved.name.as_str())
    {
        return None;
    }
    let nullability = match value_type.nullability {
        EffectiveNullability::NonNull => ProjectRowFieldNullability::NonNull,
        EffectiveNullability::Nullable => ProjectRowFieldNullability::Nullable,
        EffectiveNullability::Unknown => ProjectRowFieldNullability::Unknown,
    };
    Some((
        Arc::new(ProjectResolvedType {
            name: resolved.name.clone(),
            kind: ProjectResolvedTypeKind::Builtin,
            symbol: None,
            nested: None,
            digits: value_type.column_digits(),
        }),
        nullability,
    ))
}

/// py: `_project/row_expression_type_facts.py:854`
pub fn reports_unfit_def_argument(
    ast: &Ast,
    expression: Expr,
    row_schema: &Arc<RowSchema>,
    relation_qualifier: Option<&str>,
    bare_value_types: Option<&NameTypes>,
    bare_value_expressions: Option<&NameExprs>,
    suppressed_unknown_names: Option<&BTreeSet<String>>,
    read_types: Option<&TypeMap>,
    captured_value_types: Option<&Captured>,
) -> bool {
    if ast.inlined_arguments(expression).is_empty() {
        return false;
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    infer(
        ast,
        expression,
        row_schema,
        &mut scalar_read_types_within(ast, expression, read_types),
        &mut diagnostics,
        true,
        relation_qualifier,
        bare_value_types,
        bare_value_expressions,
        suppressed_unknown_names,
        read_types,
        captured_value_types,
    );
    diagnostics
        .iter()
        .any(|item| item.severity == Severity::Error)
}

/// py: `_project/row_expression_type_facts.py:894`
pub fn project_row_schema_to_semantic_row_schema(
    input_schema: &Arc<ProjectRowSchema>,
    shapes: bool,
) -> Arc<RowSchema> {
    let row_field = |name: &str, field: &ProjectRowField, nullability, elements| {
        Arc::new(RowField {
            name: name.to_owned(),
            resolved_type: _semantic_resolved_type(&field.resolved_type, shapes),
            nullability: _semantic_nullability(nullability),
            definition: field.field_def,
            elements,
            digits: field.resolved_type.digits,
        })
    };
    let fields = input_schema
        .fields
        .iter()
        .map(|(name, field)| {
            // A collected relation's child fields, which `len`, `sum` and
            // `any` read; the field itself keeps no scalar type.
            let elements = field.resolved_type.nested.as_ref().map(|nested| {
                Arc::new(RowSchema {
                    fields: nested
                        .element_fields
                        .iter()
                        .map(|child| {
                            let name = &child.field.name;
                            let field =
                                row_field(name, &child.field, child.effective_nullability, None);
                            (name.clone(), field)
                        })
                        .collect(),
                    is_unknown: false,
                    joined: false,
                })
            });
            (
                name.clone(),
                row_field(name, field, field.nullability, elements),
            )
        })
        .collect();
    Arc::new(RowSchema {
        fields,
        is_unknown: false,
        joined: false,
    })
}

/// py: `_project/row_expression_type_facts.py:934` — `infer(row_schema, found)` types the
/// expression again into `found`.
pub fn add_shape_typed_diagnostics(
    input_schema: &Arc<ProjectRowSchema>,
    reported: &mut Vec<Arc<Diagnostic>>,
    start: usize,
    infer: &mut dyn FnMut(&Arc<RowSchema>, &mut Vec<Arc<Diagnostic>>),
) {
    if input_schema.is_unknown
        || !input_schema
            .fields
            .values()
            .any(|field| field.resolved_type.kind == ProjectResolvedTypeKind::Shape)
    {
        return;
    }
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    infer(
        &project_row_schema_to_semantic_row_schema(input_schema, true),
        &mut found,
    );
    merge_shape_typed_diagnostics(
        reported,
        i64::try_from(start).expect("a diagnostic index fits i64"),
        &found,
    );
}

/// Drops each repeat of a diagnostic and gives the number left. A record and an `any(...)` within
/// it hold the diagnostics of one failed call, and inference leaves each once, so what it adds
/// starts at this number.
pub(crate) fn each_diagnostic_once(diagnostics: &mut Vec<Arc<Diagnostic>>) -> usize {
    let mut seen = std::collections::HashSet::new();
    diagnostics.retain(|diagnostic| seen.insert(Arc::as_ptr(diagnostic)));
    diagnostics.len()
}

/// py: `_project/row_expression_type_facts.py:956`
pub fn merge_shape_typed_diagnostics(
    reported: &mut Vec<Arc<Diagnostic>>,
    start: i64,
    found: &[Arc<Diagnostic>],
) {
    let added: Vec<Arc<Diagnostic>> = found
        .iter()
        .filter(|item| !reported.contains(item))
        .cloned()
        .collect();
    if added.iter().any(|item| item.severity == Severity::Error) {
        let start = usize::try_from(start)
            .expect("a diagnostic index is non-negative")
            .min(reported.len());
        let earlier = reported[..start].to_vec();
        reported.truncate(start);
        reported.extend(found.iter().filter(|item| !earlier.contains(item)).cloned());
    } else {
        reported.extend(added);
    }
}

fn symbol_definition(definition: &SymbolDefinition) -> NodeId {
    match definition {
        SymbolDefinition::Definition(definition) => definition.raw(),
        SymbolDefinition::ValuesRelationDef(id) => id.raw(),
        SymbolDefinition::TableFunctionRelationDef(id) => id.raw(),
        SymbolDefinition::UnnestRelationDef(id) => id.raw(),
        SymbolDefinition::RelationshipTemplate(id) => id.raw(),
        SymbolDefinition::ConstantDef(id) => id.raw(),
        SymbolDefinition::ModelDef(id) => id.raw(),
    }
}

/// py: `_project/row_expression_type_facts.py:973`
pub fn _semantic_resolved_type(
    resolved_type: &Arc<ProjectResolvedType>,
    shapes: bool,
) -> Arc<ResolvedType> {
    if resolved_type.kind == ProjectResolvedTypeKind::NestedRelation {
        // A collected relation has no scalar value: the kernel never types it,
        // and the reference authorities refuse each read of it (PIE-S2805).
        return Arc::clone(&_UNKNOWN_PROJECT_FIELD_VALUE_TYPE.resolved_type);
    }
    if resolved_type.kind == ProjectResolvedTypeKind::Builtin
        && _PROJECT_BUILTIN_TYPE_NAMES.contains(&resolved_type.name.as_str())
    {
        return Arc::new(ResolvedType {
            name: resolved_type.name.clone(),
            kind: TypeKind::Builtin,
            definition: None,
        });
    }
    let kind = match resolved_type.kind {
        ProjectResolvedTypeKind::Enum => Some(TypeKind::Enum),
        ProjectResolvedTypeKind::Shape if shapes => Some(TypeKind::Shape),
        _ => None,
    };
    if let (Some(kind), Some(symbol)) = (kind, &resolved_type.symbol) {
        // An enum or shape, also through an alias of it, is that declaration,
        // as in a single file.
        return Arc::new(ResolvedType {
            name: resolved_type.name.clone(),
            kind,
            definition: Some(symbol_definition(&symbol.definition)),
        });
    }
    Arc::new(ResolvedType {
        name: resolved_type.name.clone(),
        kind: TypeKind::Unknown,
        definition: None,
    })
}

/// py: `_project/row_expression_type_facts.py:1000`
pub fn _semantic_nullability(nullability: ProjectRowFieldNullability) -> EffectiveNullability {
    match nullability {
        ProjectRowFieldNullability::NonNull => EffectiveNullability::NonNull,
        ProjectRowFieldNullability::Nullable => EffectiveNullability::Nullable,
        ProjectRowFieldNullability::Unknown => EffectiveNullability::Unknown,
    }
}
