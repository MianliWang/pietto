//! Mirror of `pietto.semantic.emission_warnings` (`src/pietto/semantic/emission_warnings.py`, 940 lines; Pietto 191f0eed).
//!
//! Single-file warnings (PIE-S2385) for completed facts that cannot emit.
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // Python signatures kept (RS-6)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, FieldValue, FromClause, Id, LetBinding, LiteralValue,
    NodeId, NodeKind, Script, SetOperationKind, SetOperationQuantifier, SourceDef, Span, TypeExpr,
    WindowExpr, WindowFrameBound, WindowFrameUnit,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::PyInt;

use crate::py::{
    SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef, ValidatedFrameOrValidatedFrameNotApplicable,
};
use crate::semantic::aggregates::{child_expressions, has_unknown_field_reference};
use crate::semantic::expressions::{_canonical_resolved_type, _relation_projection_output_name};
use crate::semantic::joins::_conjuncts;
use crate::semantic::model::{
    LetScopeSemanticInfo, RelationJoinsInfo, RelationshipCallInfo, ResolvedType, TypeKind,
    ValueType,
};
use crate::semantic::relations::RelationDefinition;
use crate::semantic::set_operations::SetSources;
use crate::semantic::source_connectors::{connector_target, is_values};
use crate::semantic::window_semantics::{
    AggregateWindowAnalysis, ValidatedWindowSpecification, WindowExpressionAnalysis,
    WindowNthDirection, WindowNullTreatment,
};

type TypeExpansions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;
type ValueTypes = IndexMap<Expr, Arc<ValueType>>;
type Lets = IndexMap<String, Id<LetBinding>>;

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_definition {
    ($ast:expr, $definition:expr, |$b:ident| $e:expr) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => {
                let $b = $ast.get(id);
                $e
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let $b = $ast.get(id);
                $e
            }
        }
    };
}

fn definitions(ast: &Ast, script: Id<Script>) -> Vec<TableDefOrQueryDef> {
    ast.get(script)
        .definitions
        .iter()
        .filter_map(|item| TableDefOrQueryDef::of(*item))
        .collect()
}

fn relation_raw(relation: &RelationDefinition) -> NodeId {
    match relation {
        RelationDefinition::SourceDef(id) => id.raw(),
        RelationDefinition::TableDef(id) => id.raw(),
        RelationDefinition::QueryDef(id) => id.raw(),
    }
}

fn input_relation(relation: &SourceDefOrTableDefOrQueryDef) -> RelationDefinition {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => RelationDefinition::SourceDef(*id),
        SourceDefOrTableDefOrQueryDef::TableDef(id) => RelationDefinition::TableDef(*id),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => RelationDefinition::QueryDef(*id),
    }
}

fn owner_of(relation: &RelationDefinition) -> Option<TableDefOrQueryDef> {
    match relation {
        RelationDefinition::SourceDef(_) => None,
        RelationDefinition::TableDef(id) => Some(TableDefOrQueryDef::TableDef(*id)),
        RelationDefinition::QueryDef(id) => Some(TableDefOrQueryDef::QueryDef(*id)),
    }
}

/// An int literal's value; one beyond `i128` saturates.
///
/// shortcut: a literal beyond i128 saturates, which only range membership
/// reads (the 32-bit bounds); keep it while no caller needs the exact value.
fn int_value(value: &PyInt) -> i128 {
    let text = value.decimal_unlimited();
    text.parse().unwrap_or(if text.starts_with('-') {
        i128::MIN
    } else {
        i128::MAX
    })
}

/// py: `semantic/emission_warnings.py:61` — PIE-S2385 from complete
/// semantic window, JOIN and expression facts only.
pub fn emission_warnings(
    ast: &Ast,
    script: Id<Script>,
    window_expression_analyses: &IndexMap<Id<WindowExpr>, Arc<WindowExpressionAnalysis>>,
    aggregate_window_analyses: &IndexMap<Id<WindowExpr>, Arc<AggregateWindowAnalysis>>,
    relation_joins: &IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    let_scopes: &IndexMap<TableDefOrQueryDef, Arc<LetScopeSemanticInfo>>,
    type_expansions: &TypeExpansions,
    expression_value_types: &ValueTypes,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    set_inputs: &SetSources,
    relationship_calls: &[Arc<RelationshipCallInfo>],
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let errors: Vec<Arc<SourceLocation>> = reported
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| item.location.clone())
        .collect();
    let one_int_key = |specification: &ValidatedWindowSpecification| {
        matches!(specification.resolved.order_by[..], [key]
        if _canonical(
            ast,
            expression_value_types.get(&ast.get(key).expression),
            "Int",
                type_expansions,
        ))
    };
    let windows: Vec<WindowWarningFacts> = window_expression_analyses
        .values()
        .map(|analysis| {
            let modifiers = analysis
                .navigation_fact
                .as_ref()
                .map(|fact| fact.modifiers.clone())
                .or_else(|| {
                    analysis
                        .frame_value_fact
                        .as_ref()
                        .map(|fact| fact.modifiers.clone())
                });
            WindowWarningFacts {
                span: crate::py::span(ast, analysis.semantic_fact.expression.raw()).clone(),
                modifiers: Some(
                    modifiers.map(|modifiers| (modifiers.null_treatment, modifiers.nth_direction)),
                ),
                frame: frame_facts(ast, &analysis.validated_specification.frame),
                one_int_key: one_int_key(&analysis.validated_specification),
            }
        })
        .chain(
            aggregate_window_analyses
                .values()
                .map(|analysis| WindowWarningFacts {
                    span: crate::py::span(ast, analysis.semantic_fact.expression.raw()).clone(),
                    modifiers: None,
                    frame: frame_facts(ast, &analysis.validated_specification.frame),
                    one_int_key: one_int_key(&analysis.validated_specification),
                }),
        )
        .collect();
    let families = _table_families(ast, script, relation_joins, from_resolutions, set_inputs);
    let (mysql, sqlite) = (readers(&families, "mysql"), readers(&families, "sqlite"));
    let mut found = _window_warnings(&windows, &errors);
    for definition in definitions(ast, script) {
        if let Some(info) = relation_joins.get(&definition) {
            found.extend(_full_join_warnings(
                ast,
                info,
                relationship_calls,
                type_expansions,
                expression_value_types,
                match families.get(&definition.raw()).copied().flatten() {
                    Some("redshift") => FullJoinOn {
                        any_type: true,
                        tests: false,
                    },
                    Some("snowflake" | "bigquery" | "trino") => FullJoinOn {
                        any_type: true,
                        tests: true,
                    },
                    // Literal rows alone, which each dialect takes.
                    None => FullJoinOn {
                        any_type: false,
                        tests: true,
                    },
                    Some(_) => FullJoinOn::default(),
                },
            ));
        }
    }
    found.extend(_all_null_relation_reads(
        ast,
        script,
        relation_joins,
        let_scopes,
        from_resolutions,
        set_inputs,
        &mysql,
        &sqlite,
        reported,
    ));
    let mut refused = _expression_warnings(
        ast,
        script,
        let_scopes,
        &mysql,
        &sqlite,
        expression_value_types,
        type_expansions,
        &errors,
    );
    for definition in definitions(ast, script) {
        // SQLite and the warehouses refuse such an expression by rules of their own.
        let family = families.get(&definition.raw()).copied().flatten();
        if family.is_none_or(|family| family == "postgres") {
            continue;
        }
        // The warnings stand in source order.
        let span = crate::py::span(ast, definition.raw());
        let start = (i64::from(span.line), i64::from(span.column));
        let first =
            refused.partition_point(|item| (item.location.line, item.location.column) < start);
        for warning in &mut refused[first..] {
            if !_holds_span(span, &warning.location) {
                break;
            }
            let detail = warning.message.as_str().unwrap_or_default();
            if detail.contains("PostgreSQL") {
                Arc::make_mut(warning).message =
                    warning_text("its target has no SQL for this expression").into();
            }
        }
    }
    found.extend(refused);
    found.extend(_hidden_table_warnings(
        ast,
        script,
        relation_joins,
        let_scopes,
        from_resolutions,
        set_inputs,
        &errors,
    ));
    found
}

/// What the ON of a FULL JOIN takes in the SQL of a relation. PostgreSQL, MySQL and SQLite have the
/// default: equalities between Int fields of its two sides, by `==` or `same_value`.
#[derive(Debug, Clone, Copy, Default)]
pub struct FullJoinOn {
    /// `==` between fields of any type instead.
    pub any_type: bool,
    /// Any other tests beside one such equality.
    pub tests: bool,
}

/// py: `semantic/emission_warnings.py:147` — mirror PostgreSQL's FULL JOIN
/// rule (sql/joins.py): no `where [not] any(...)` filter may be pending
/// before it, and each `and` conjunct of its `on`, a relationship call read
/// as its body, must equate, by `==` or `same_value`, an Int field of the
/// target with an Int field of an earlier input. `on` says what the SQL of
/// other targets takes (sql/warehouse.rs).
pub fn _full_join_warnings(
    ast: &Ast,
    info: &Arc<RelationJoinsInfo>,
    relationship_calls: &[Arc<RelationshipCallInfo>],
    type_expansions: &TypeExpansions,
    expression_value_types: &ValueTypes,
    on: FullJoinOn,
) -> Vec<Arc<Diagnostic>> {
    let expanded: HashMap<NodeId, Expr> = relationship_calls
        .iter()
        .map(|call| (call.call.raw(), call.expanded))
        .collect();
    let mut found = Vec::new();
    let mut pending = false;
    for join in &info.joins {
        if matches!(join.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti) {
            // A `where [not] any(...)` before a later JOIN; a RIGHT JOIN takes
            // it into its ON, a FULL JOIN cannot.
            pending = true;
            continue;
        }
        if join.kind == AuthoredJoinKind::Right {
            pending = false;
        }
        if join.kind != AuthoredJoinKind::Full {
            continue;
        }
        if pending {
            found.push(_warning(
                ast,
                join.clause.raw(),
                "a `where any(...)` or `where not any(...)` filter comes before this FULL JOIN",
            ));
        }
        let equality_ids: HashSet<NodeId> = join
            .equalities
            .iter()
            .map(|item| item.comparison.raw())
            .collect();
        for equality in &join.equalities {
            if !on.any_type
                && !(_canonical(ast, Some(&equality.left_type), "Int", type_expansions)
                    && _canonical(ast, Some(&equality.right_type), "Int", type_expansions))
            {
                found.push(_warning(ast, equality.comparison.raw(), _FULL_TYPES));
            }
        }
        let conditions = join
            .condition
            .map(|condition| _conjuncts(ast, condition))
            .unwrap_or_default();
        let mut keyed = !join.equalities.is_empty();
        let mut refused = Vec::new();
        for condition in conditions {
            if equality_ids.contains(&condition.raw()) {
                continue;
            }
            let parts = match expanded.get(&condition.raw()) {
                Some(expansion) => _conjuncts(ast, *expansion),
                None => vec![condition],
            };
            let mut detail = None;
            for part in parts {
                let refusal = _full_conjunct_detail(
                    ast,
                    part,
                    join.target_input,
                    info,
                    type_expansions,
                    expression_value_types,
                    on,
                );
                keyed |= refusal.is_none();
                detail = detail.or(refusal);
            }
            if let Some(detail) = detail {
                refused.push(_warning(ast, condition.raw(), detail));
            }
        }
        if !(on.tests && keyed) {
            found.extend(refused);
        }
    }
    found
}

/// py: `semantic/emission_warnings.py:209`
pub const _FULL_TYPES: &str = "this FULL JOIN equality is not between canonical Int fields";

/// py: `semantic/emission_warnings.py:210`
pub const _FULL_FORM: &str =
    "this FULL JOIN condition is not an equality between Int fields of its two sides";

/// The same where a key can have any type.
pub const _FULL_KEYS: &str = "this FULL JOIN condition is not `==` between fields of its two sides";

/// py: `semantic/emission_warnings.py:215`
pub fn _full_conjunct_detail(
    ast: &Ast,
    condition: Expr,
    target: i64,
    info: &Arc<RelationJoinsInfo>,
    type_expansions: &TypeExpansions,
    expression_value_types: &ValueTypes,
    on: FullJoinOn,
) -> Option<&'static str> {
    let form = if on.any_type { _FULL_KEYS } else { _FULL_FORM };
    let sides = match condition {
        Expr::ComparisonExpr(id) if ast.get(id).operator == "==" => {
            Some((ast.get(id).left, ast.get(id).right))
        }
        Expr::CallExpr(id) => match (ast.get(id).callee, ast.get(id).arguments.as_slice()) {
            (pietto_ast::ast_nodes::NameOrDotted::NameExpr(name), [left, right])
                if !on.any_type && ast.get(name).name == "same_value" =>
            {
                Some((*left, *right))
            }
            _ => None,
        },
        _ => None,
    };
    let Some((left_side, right_side)) = sides else {
        return Some(form);
    };
    let (Some(left), Some(right)) = (
        info.field_reads.get(&left_side),
        info.field_reads.get(&right_side),
    ) else {
        return Some(form);
    };
    if [left.input, right.input]
        .iter()
        .filter(|input| **input == target)
        .count()
        != 1
    {
        return Some(form);
    }
    if !on.any_type
        && ![left_side, right_side].iter().all(|side| {
            _canonical(
                ast,
                expression_value_types.get(side),
                "Int",
                type_expansions,
            )
        })
    {
        return Some(_FULL_TYPES);
    }
    None
}

/// py: `semantic/emission_warnings.py:237` — PostgreSQL types a CASE,
/// COALESCE or NULLIF of only NULL values as text.
pub const _TEXT_NULL: &str =
    "PostgreSQL types a CASE, coalesce or nullif of only None values as text";

/// py: `semantic/emission_warnings.py:239` — functions whose PostgreSQL
/// forms take no text (sql/expressions.py).
pub const _NON_TEXT_FUNCTIONS: &[&str] = &[
    "abs",
    "sign",
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "add_months",
    "second",
    "microsecond",
    "quarter",
    "weekday",
    "day_of_year",
    "iso_year",
    "iso_week",
    "months_between",
];

/// py: `semantic/emission_warnings.py:242`
pub const _INT32: std::ops::Range<i128> = -(1 << 31)..(1 << 31);

/// The state `_expression_warnings` keeps for one relation.
struct Relation<'a> {
    ast: &'a Ast,
    lets: Lets,
    all_null: HashMap<NodeId, bool>,
    seen: HashSet<NodeId>,
    found: &'a mut Vec<Arc<Diagnostic>>,
    errors: &'a [Arc<SourceLocation>],
    expression_value_types: &'a ValueTypes,
    type_expansions: &'a TypeExpansions,
}

impl Relation<'_> {
    fn value(&self, node: Expr) -> Expr {
        let mut node = node;
        let mut active: HashSet<String> = HashSet::new();
        while let Expr::NameExpr(id) = node {
            let name = &self.ast.get(id).name;
            let Some(binding) = self.lets.get(name) else {
                break;
            };
            if !active.insert(name.clone()) {
                break;
            }
            node = self.ast.get(*binding).expression;
        }
        node
    }

    fn null(&self, node: Expr) -> bool {
        matches!(self.value(node), Expr::LiteralExpr(id)
            if matches!(self.ast.get(id).value, LiteralValue::None))
    }

    /// A CASE, coalesce or nullif of only None values (is_untyped_null in
    /// sql/expressions.py), which PostgreSQL types as text.
    fn text_null(&mut self, node: Expr) -> bool {
        let ast = self.ast;
        let node = self.value(node);
        if matches!(node, Expr::LiteralExpr(_)) {
            return false;
        }
        let mut visiting: HashSet<NodeId> = HashSet::new();
        let mut pending = vec![node];
        while let Some(&item) = pending.last() {
            if self.all_null.contains_key(&item.raw()) {
                pending.pop();
                continue;
            }
            let children: Vec<Expr> = match item {
                Expr::ConditionalExpr(id) => vec![ast.get(id).when_true, ast.get(id).when_false],
                Expr::CallExpr(id)
                    if matches!(ast.get(id).callee, pietto_ast::ast_nodes::NameOrDotted::NameExpr(callee)
                        if matches!(ast.get(callee).name.as_str(), "coalesce" | "nullif"))
                        && !ast.get(id).arguments.is_empty() =>
                {
                    ast.get(id).arguments.clone()
                }
                _ => {
                    let null = matches!(item, Expr::LiteralExpr(id)
                        if matches!(ast.get(id).value, LiteralValue::None));
                    self.all_null.insert(item.raw(), null);
                    pending.pop();
                    continue;
                }
            };
            let values: Vec<Expr> = children
                .into_iter()
                .map(|child| self.value(child))
                .collect();
            let waiting: Vec<Expr> = values
                .iter()
                .copied()
                .filter(|child| {
                    !self.all_null.contains_key(&child.raw()) && !visiting.contains(&child.raw())
                })
                .collect();
            if !waiting.is_empty() && !visiting.contains(&item.raw()) {
                visiting.insert(item.raw());
                pending.extend(waiting);
                continue;
            }
            let all = values
                .iter()
                .all(|child| self.all_null.get(&child.raw()).copied().unwrap_or(false));
            self.all_null.insert(item.raw(), all);
            visiting.remove(&item.raw());
            pending.pop();
        }
        self.all_null[&node.raw()]
    }

    /// The type name of an operand PostgreSQL cannot read as text.
    fn typed(&self, node: Expr) -> Option<String> {
        if self.null(node) {
            return None;
        }
        let value_type = self
            .expression_value_types
            .get(&self.value(node))
            .or_else(|| self.expression_value_types.get(&node))?;
        let resolved = _canonical_resolved_type(self.ast, value_type, Some(self.type_expansions))?;
        if matches!(resolved.kind, TypeKind::Enum | TypeKind::Unknown)
            || (resolved.kind == TypeKind::Builtin
                && matches!(resolved.name.as_str(), "Text" | "Any"))
        {
            return None;
        }
        Some(resolved.name.clone())
    }

    fn beside_typed(&mut self, node: Expr, construct: &str, operands: &[Expr]) {
        let mut any_null = false;
        for item in operands {
            if self.text_null(*item) {
                any_null = true;
                break;
            }
        }
        if any_null && let Some(name) = operands.iter().find_map(|item| self.typed(*item)) {
            self.report(
                node.raw(),
                &format!("{_TEXT_NULL}, and {construct} has no common type for text and {name}"),
            );
        }
    }

    fn any_text_null(&mut self, operands: &[Expr]) -> bool {
        for item in operands {
            if self.text_null(*item) {
                return true;
            }
        }
        false
    }

    fn report(&mut self, node: NodeId, detail: &str) {
        // Not beside an error of the node or of an expression around it.
        let span = crate::py::span(self.ast, node);
        if !self.seen.contains(&node)
            && !self
                .errors
                .iter()
                .any(|item| _holds_span(span, item) || _inside(span, item))
        {
            self.seen.insert(node);
            self.found.push(_warning(self.ast, node, detail));
        }
    }
}

/// py: `semantic/emission_warnings.py:245` — mirror the PostgreSQL
/// expression refusals (sql/expressions.py) on each expression a relation's
/// SQL renders, a `let:` name read as its value. A relation that reads a
/// MySQL table is left to that target. SQLite types no value and its integers
/// have 64 bits, so it takes some of these expressions.
pub fn _expression_warnings(
    ast: &Ast,
    script: Id<Script>,
    let_scopes: &IndexMap<TableDefOrQueryDef, Arc<LetScopeSemanticInfo>>,
    mysql: &HashSet<NodeId>,
    sqlite: &HashSet<NodeId>,
    expression_value_types: &ValueTypes,
    type_expansions: &TypeExpansions,
    errors: &[Arc<SourceLocation>],
) -> Vec<Arc<Diagnostic>> {
    use pietto_ast::ast_nodes::NameOrDotted;
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    let mut seen: HashSet<NodeId> = HashSet::new();
    for definition in definitions(ast, script) {
        // A relation with an error emits nothing; it gets no warning either.
        if mysql.contains(&definition.raw())
            || errors
                .iter()
                .any(|item| _holds(ast, definition.raw(), item))
        {
            continue;
        }
        let sqlite = sqlite.contains(&definition.raw());
        let mut relation = Relation {
            ast,
            lets: _let_values(ast, let_scopes.get(&definition)),
            all_null: HashMap::new(),
            seen: std::mem::take(&mut seen),
            found: &mut found,
            errors,
            expression_value_types,
            type_expansions,
        };
        for node in _rendered_nodes(ast, &definition, &relation.lets) {
            match node {
                Expr::UnaryExpr(id) => {
                    let unary = ast.get(id);
                    if unary.operator == "-" && relation.null(unary.operand) {
                        relation.report(
                            node.raw(),
                            "PostgreSQL cannot type operator - when every operand is None",
                        );
                    } else if relation.text_null(unary.operand) {
                        relation.report(
                            node.raw(),
                            &format!(
                                "{_TEXT_NULL}, which operator {} does not take",
                                unary.operator
                            ),
                        );
                    }
                }
                Expr::BinaryExpr(id) => {
                    let binary = ast.get(id);
                    if !matches!(binary.operator.as_str(), "and" | "or")
                        && relation.null(binary.left)
                        && relation.null(binary.right)
                    {
                        relation.report(
                            node.raw(),
                            &format!(
                                "PostgreSQL cannot type operator {} when every operand is None",
                                binary.operator
                            ),
                        );
                    } else if relation.text_null(binary.left) || relation.text_null(binary.right) {
                        relation.report(
                            node.raw(),
                            &format!(
                                "{_TEXT_NULL}, which operator {} does not take",
                                binary.operator
                            ),
                        );
                    }
                }
                Expr::ComparisonExpr(id) => {
                    let comparison = ast.get(id);
                    if !matches!(comparison.operator.as_str(), "like" | "not like") {
                        relation.beside_typed(
                            node,
                            &format!("operator {}", comparison.operator),
                            &[comparison.left, comparison.right],
                        );
                    }
                }
                Expr::BetweenExpr(id) => {
                    let between = ast.get(id);
                    relation.beside_typed(
                        node,
                        "operator between",
                        &[between.value, between.lower, between.upper],
                    );
                }
                Expr::MembershipExpr(id) => {
                    let membership = ast.get(id);
                    if !sqlite && !membership.options.is_empty() {
                        let mut operands = vec![membership.value];
                        operands.extend(membership.options.iter().copied());
                        relation.beside_typed(
                            node,
                            if membership.negated {
                                "operator not in"
                            } else {
                                "operator in"
                            },
                            &operands,
                        );
                    }
                }
                Expr::ConditionalExpr(id) => {
                    let conditional = ast.get(id);
                    if relation.text_null(conditional.condition) {
                        relation.report(
                            node.raw(),
                            &format!("{_TEXT_NULL}, which a condition does not take"),
                        );
                    } else if !sqlite {
                        relation.beside_typed(
                            node,
                            "a conditional",
                            &[conditional.when_true, conditional.when_false],
                        );
                    }
                }
                Expr::CallExpr(id) => {
                    let call = ast.get(id);
                    let NameOrDotted::NameExpr(callee) = call.callee else {
                        continue;
                    };
                    let name = ast.get(callee).name.as_str();
                    let arguments = &call.arguments;
                    if name == "same_value" || !sqlite && matches!(name, "coalesce" | "nullif") {
                        relation.beside_typed(node, name, arguments);
                    } else if name == "count" && arguments.len() == 1 {
                        let argument = arguments[0];
                        let counted = expression_value_types
                            .get(&relation.value(argument))
                            .or_else(|| expression_value_types.get(&argument));
                        let resolved = counted.and_then(|counted| {
                            _canonical_resolved_type(ast, counted, Some(type_expansions))
                        });
                        if resolved.is_some_and(|resolved| resolved.kind == TypeKind::Shape) {
                            relation.report(
                                node.raw(),
                                "PostgreSQL emission counts only a field of a built-in type, not \
                                 one of a shape",
                            );
                        }
                    } else if _NON_TEXT_FUNCTIONS.contains(&name)
                        && relation.any_text_null(arguments)
                    {
                        relation.report(
                            node.raw(),
                            &format!("{_TEXT_NULL}, which function {name} does not take"),
                        );
                    } else if name == "lpad"
                        && relation.any_text_null(arguments.get(1..2).unwrap_or_default())
                    {
                        relation.report(
                            node.raw(),
                            &format!("{_TEXT_NULL}, which function lpad does not take"),
                        );
                    } else if name == "lpad"
                        && arguments.get(1..2).unwrap_or_default().iter().any(|item| {
                            // A width that is not a literal is left to run time.
                            !_INT32.contains(
                                &_signed_int_literal(ast, *item, &|expression| {
                                    relation.value(expression)
                                })
                                .unwrap_or(0),
                            )
                        })
                    {
                        relation.report(
                            node.raw(),
                            "this lpad width is outside PostgreSQL's 32-bit integer range",
                        );
                    } else if name == "substr"
                        && !sqlite
                        && arguments
                            .get(1..)
                            .unwrap_or_default()
                            .iter()
                            .any(|item| _int_literal_outside(ast, *item, &_INT32))
                    {
                        relation.report(
                            node.raw(),
                            "this substr index is outside PostgreSQL's 32-bit integer range",
                        );
                    }
                }
                Expr::CastExpr(id) => {
                    let value = ast.get(id).value;
                    let value_type = expression_value_types
                        .get(&relation.value(value))
                        .or_else(|| expression_value_types.get(&value));
                    let target = ast.get(ast.get(id).target);
                    let decimal = target.name != "Text"
                        && _canonical(ast, value_type, "Decimal", type_expansions);
                    // A field of unknown type is left to gradual typing.
                    if !decimal
                        && !_canonical(ast, value_type, "Int", type_expansions)
                        && !has_unknown_field_reference(ast, value, Some(expression_value_types))
                    {
                        let decimal = if target.name == "Text" {
                            ""
                        } else {
                            " or Decimal"
                        };
                        relation.report(
                            node.raw(),
                            &format!(
                                "PostgreSQL emission converts only a value known to be \
                                 Int{decimal} to {}",
                                target.name
                            ),
                        );
                    } else if decimal
                        && !target.arguments.is_empty()
                        && value_type.is_some_and(|value_type| value_type.digits.0.is_none())
                    {
                        relation.report(
                            node.raw(),
                            "Decimal(x, p, s) reads a field declared as a bare Decimal, whose \
                             digits it does not know",
                        );
                    }
                }
                Expr::WindowExpr(id) => {
                    let window = ast.get(id);
                    let name = window.identity.name.as_str();
                    let position = usize::from(name != "ntile");
                    let arguments = &ast.get(window.call).arguments;
                    if !sqlite
                        && matches!(name, "ntile" | "lag" | "lead" | "nth_value")
                        && position < arguments.len()
                        && _int_literal_outside(ast, arguments[position], &(0..(1 << 31)))
                    {
                        relation.report(
                            node.raw(),
                            &format!(
                                "this {name} integer argument is outside PostgreSQL's 32-bit \
                                 integer range"
                            ),
                        );
                    }
                }
                _ => {}
            }
        }
        let (where_clause, joins, qualify_clause, select_items) =
            of_definition!(ast, definition, |b| (
                b.where_clause.map(|clause| ast.get(clause).expression),
                b.join_clauses.clone(),
                b.qualify_clause.map(|clause| ast.get(clause).expression),
                b.select_items.clone(),
            ));
        let clauses: Vec<Option<Expr>> = std::iter::once(where_clause)
            .chain(
                joins
                    .iter()
                    .map(|join| ast.get(*join).on_clause.map(|on| ast.get(on).expression)),
            )
            .chain(std::iter::once(qualify_clause))
            .collect();
        for expression in clauses.into_iter().flatten() {
            if relation.text_null(expression) {
                relation.report(
                    expression.raw(),
                    &format!("{_TEXT_NULL}, which a condition does not take"),
                );
            }
        }
        if let Some(qualify) = qualify_clause {
            // QUALIFY reads the SELECT outputs through a derived table, whose NULL
            // outputs PostgreSQL types as text, as it does a CTE's. SQLite types none, and takes
            // the output alone as a condition, in `is None` or beside others of them.
            let nones: HashSet<String> = (select_items.iter())
                .filter(|item| {
                    let expression = ast.get(**item).expression;
                    _untyped_all_null_output(ast, expression, &relation.lets, errors)
                })
                .filter_map(|item| _relation_projection_output_name(ast, *item))
                .filter(|name| !relation.lets.contains_key(name))
                .collect();
            let is_none = |node: &Expr| matches!(node, Expr::NameExpr(id) if nones.contains(&ast.get(*id).name));
            // Also a comparison of such outputs alone.
            let alone = |node| child_expressions(ast, node).iter().all(is_none);
            let takes_none = |node| match node {
                Expr::IsNullExpr(_) => true,
                Expr::UnaryExpr(id) => ast.get(id).operator == "not",
                Expr::BinaryExpr(id) => matches!(ast.get(id).operator.as_str(), "and" | "or"),
                Expr::ComparisonExpr(id) => {
                    !matches!(ast.get(id).operator.as_str(), "like" | "not like") && alone(node)
                }
                Expr::MembershipExpr(_) => alone(node),
                Expr::CallExpr(id) => {
                    matches!(ast.get(id).callee, NameOrDotted::NameExpr(callee)
                        if ast.get(callee).name == "same_value")
                        && alone(node)
                }
                _ => false,
            };
            let mut read: HashSet<String> = HashSet::new();
            let mut pending = vec![qualify];
            pending.retain(|whole| !(sqlite && is_none(whole)));
            while let Some(node) = pending.pop() {
                match node {
                    Expr::NameExpr(id) => {
                        read.insert(ast.get(id).name.clone());
                    }
                    Expr::AnyExpr(_) | Expr::WindowExpr(_) => {}
                    _ => {
                        let mut parts = child_expressions(ast, node);
                        parts.retain(|part| {
                            !(sqlite && takes_none(node) && matches!(part, Expr::NameExpr(_)))
                        });
                        pending.extend(parts);
                    }
                }
            }
            for item in select_items {
                let name = _relation_projection_output_name(ast, item);
                let expression = ast.get(item).expression;
                if let Some(name) = name
                    && read.contains(&name)
                    && nones.contains(&name)
                {
                    relation.report(
                        expression.raw(),
                        &format!(
                            "`{name}` is an untyped all-None output that its QUALIFY stage reads"
                        ),
                    );
                }
            }
        }
        seen = std::mem::take(&mut relation.seen);
    }
    found.sort_by_key(|item| (item.location.line, item.location.column));
    found
}

/// What a relation reads: a relation, or nothing (`None`).
type Read = Option<RelationDefinition>;

/// The operands of the set operation whose private source `read` is.
fn set_reads<'a>(
    set_inputs: &'a SetSources,
    read: &Read,
) -> Option<impl Iterator<Item = Read> + use<'a>> {
    let Some(RelationDefinition::SourceDef(source)) = read else {
        return None;
    };
    let operands = &set_inputs.get(source)?.operands;
    Some((operands.iter()).map(|operand| operand.relation.as_ref().map(input_relation)))
}

/// py: `semantic/emission_warnings.py:532` — mirror the PostgreSQL CTE rule
/// (sql/relations.py): a CTE takes the place of a table named without a
/// schema in the CTEs after it and in the main SELECT. A relation with an
/// error emits nothing; it gets no warning either. SQLite's SQL gives such a
/// CTE another name, a warehouse's SQL numbers its own, and MySQL's rule is
/// left to that target.
pub fn _hidden_table_warnings(
    ast: &Ast,
    script: Id<Script>,
    relation_joins: &IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    let_scopes: &IndexMap<TableDefOrQueryDef, Arc<LetScopeSemanticInfo>>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    set_inputs: &SetSources,
    errors: &[Arc<SourceLocation>],
) -> Vec<Arc<Diagnostic>> {
    let mut named: HashMap<String, RelationDefinition> = HashMap::new();
    for item in &ast.get(script).definitions {
        let relation = match *item {
            Definition::SourceDef(id) => RelationDefinition::SourceDef(id),
            Definition::TableDef(id) => RelationDefinition::TableDef(id),
            Definition::QueryDef(id) => RelationDefinition::QueryDef(id),
            _ => continue,
        };
        let name = match relation {
            RelationDefinition::SourceDef(id) => ast.get(id).name.clone(),
            RelationDefinition::TableDef(id) => ast.get(id).name.clone(),
            RelationDefinition::QueryDef(id) => ast.get(id).name.clone(),
        };
        named.insert(name, relation);
    }
    let table_of = |source: Id<SourceDef>| {
        let (family, name) = connector_target(ast, ast.get(source).connector);
        name.filter(|name| family == Some("postgres") && !name.contains('.'))
    };
    // Only a relation named as a table a source names without a schema can
    // hide it; most files have none, and need no walk of each statement.
    if !ast.get(script).definitions.iter().any(|item| match item {
        Definition::SourceDef(id) => table_of(*id)
            .and_then(|table| named.get(&table))
            .is_some_and(|relation| owner_of(relation).is_some()),
        _ => false,
    }) {
        return Vec::new();
    }

    let mut cached: HashMap<NodeId, Arc<Vec<Read>>> = HashMap::new();
    // What the relation reads, in order: FROM or each operand of a set, each JOIN input, each ANY.
    let mut reads = |relation: TableDefOrQueryDef| -> Arc<Vec<Read>> {
        cached
            .entry(relation.raw())
            .or_insert_with(|| {
                let lets = _let_values(ast, let_scopes.get(&relation));
                let from = of_definition!(ast, relation, |b| b.from_clause);
                let from = from_resolutions.get(&from).cloned();
                let mut found = match set_reads(set_inputs, &from) {
                    Some(operands) => operands.collect(),
                    None => vec![from],
                };
                if let Some(info) = relation_joins.get(&relation) {
                    found.extend(
                        info.inputs
                            .iter()
                            .skip(1)
                            .map(|item| Some(input_relation(&item.relation))),
                    );
                }
                for node in _rendered_nodes(ast, &relation, &lets) {
                    if let Expr::AnyExpr(id) = node {
                        let target = &ast.get(id).relation_name;
                        let value = lets.get(target).map(|binding| ast.get(*binding).expression);
                        let name = match value {
                            Some(Expr::NameExpr(name)) => ast.get(name).name.clone(),
                            _ => target.clone(),
                        };
                        found.push(named.get(&name).cloned());
                    }
                }
                Arc::new(found)
            })
            .clone()
    };

    let mut found = Vec::new();
    for relation in definitions(ast, script) {
        if errors.iter().any(|item| _holds(ast, relation.raw(), item)) {
            continue;
        }
        let mut order: Vec<TableDefOrQueryDef> = Vec::new();
        let mut active: HashSet<NodeId> = HashSet::from([relation.raw()]);
        let mut stack: Vec<(Arc<Vec<Read>>, usize)> = vec![(reads(relation), 0)];
        let mut parents: Vec<TableDefOrQueryDef> = Vec::new();
        while let Some((items, position)) = stack.last_mut() {
            let next = items[*position..]
                .iter()
                .enumerate()
                .find_map(|(offset, child)| {
                    child
                        .as_ref()
                        .and_then(owner_of)
                        .filter(|child| !active.contains(&child.raw()))
                        .map(|child| (offset, child))
                });
            match next {
                Some((offset, child)) => {
                    // Each relation is defined once, after the ones it reads.
                    *position += offset + 1;
                    active.insert(child.raw());
                    parents.push(child);
                    let child_reads = reads(child);
                    stack.push((child_reads, 0));
                }
                None => {
                    stack.pop();
                    if let Some(parent) = parents.pop() {
                        order.push(parent);
                    }
                }
            }
        }
        // The first CTE of each name, by its place in the statement.
        let mut first: HashMap<String, usize> = HashMap::new();
        for (index, item) in order.iter().enumerate() {
            let name = of_definition!(ast, *item, |b| b.name.clone());
            first.entry(name).or_insert(index);
        }
        let readers: Vec<TableDefOrQueryDef> = order
            .iter()
            .copied()
            .chain(std::iter::once(relation))
            .collect();
        let mut hidden: Option<String> = None;
        'search: for (index, reader) in readers.into_iter().enumerate() {
            for target in reads(reader).iter() {
                let Some(RelationDefinition::SourceDef(source)) = target else {
                    continue;
                };
                hidden = table_of(*source)
                    .filter(|table| first.get(table).copied().unwrap_or(index) < index);
                if hidden.is_some() {
                    break 'search;
                }
            }
        }
        if let Some(table) = hidden {
            found.push(_warning(
                ast,
                relation.raw(),
                &format!(
                    "its SQL defines relation {table} as a CTE, which would hide table {table} \
                     read in the same SQL"
                ),
            ));
        }
    }
    found
}

/// py: `semantic/emission_warnings.py:647`
pub fn _int_literal_outside(ast: &Ast, expression: Expr, allowed: &std::ops::Range<i128>) -> bool {
    matches!(expression, Expr::LiteralExpr(id)
        if matches!(&ast.get(id).value, LiteralValue::Int(value) if !allowed.contains(&int_value(value))))
}

/// py: `semantic/emission_warnings.py:655` — the value of an Int literal
/// under unary signs, such as `-3000000000`, a `let:` name read as its
/// value (`_signed_int_literal` in sql/expressions.py).
pub fn _signed_int_literal(
    ast: &Ast,
    expression: Expr,
    value: &dyn Fn(Expr) -> Expr,
) -> Option<i128> {
    let mut sign: i128 = 1;
    let mut expression = value(expression);
    while let Expr::UnaryExpr(id) = expression {
        let unary = ast.get(id);
        match unary.operator.as_str() {
            "-" => sign = -sign,
            "+" => {}
            _ => break,
        }
        expression = value(unary.operand);
    }
    match expression {
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::Int(literal) => Some(int_value(literal).saturating_mul(sign)),
            _ => None,
        },
        _ => None,
    }
}

/// py: `semantic/emission_warnings.py:672` — each expression node the
/// relation's SQL renders, in source order: every clause but the `let:`
/// clause, whose names stand for their values where they are read. A
/// value's nodes are the same at each read, so a `let:` name is followed at
/// its first read only.
pub fn _rendered_nodes(ast: &Ast, definition: &TableDefOrQueryDef, lets: &Lets) -> Vec<Expr> {
    let pending = ast
        .fields(definition.raw())
        .into_iter()
        .filter(|(name, _)| !matches!(*name, "let_clause" | "naming_declarations"))
        .map(|(_, value)| value)
        .rev()
        .collect();
    rendered(ast, pending, lets, &mut HashSet::new())
}

/// The same for the parts of a relation that are `pending`, the last one first, and without the
/// values of the names that are `expanded` already.
fn rendered(
    ast: &Ast,
    mut pending: Vec<FieldValue>,
    lets: &Lets,
    expanded: &mut HashSet<String>,
) -> Vec<Expr> {
    let mut found = Vec::new();
    while let Some(item) = pending.pop() {
        let raw = match item {
            FieldValue::Leaf => continue,
            FieldValue::Tuple(items) => {
                pending.extend(items.into_iter().rev());
                continue;
            }
            FieldValue::Node(raw) => raw,
        };
        if ast.kind(raw) == NodeKind::TypeExpr {
            continue;
        }
        if let Some(expression) = Expr::of(ast, raw) {
            found.push(expression);
            if let Expr::NameExpr(id) = expression {
                let name = &ast.get(id).name;
                if let Some(binding) = lets.get(name) {
                    if expanded.insert(name.clone()) {
                        pending.push(FieldValue::Node(ast.get(*binding).expression.raw()));
                    }
                    continue;
                }
            }
        }
        pending.extend(ast.fields(raw).into_iter().map(|(_, value)| value).rev());
    }
    found
}

/// The family of the tables that each relation reads (`connector_target`), by identity: that of the
/// table at the end of its FROM chain or, where that ends at literal rows, of the first table that
/// a JOIN reads. `None` for literal rows alone, and an empty name for an unknown family. Each
/// relation is walked once, so a long chain of them stays linear.
pub fn _table_families(
    ast: &Ast,
    script: Id<Script>,
    relation_joins: &IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    set_inputs: &SetSources,
) -> HashMap<NodeId, Option<&'static str>> {
    // What a relation reads, the last one first.
    let reads = |relation: TableDefOrQueryDef| -> Vec<Read> {
        let from = from_resolutions.get(&of_definition!(ast, relation, |b| b.from_clause));
        let joined = relation_joins.get(&relation).into_iter();
        let joined = joined.flat_map(|info| info.inputs.iter().skip(1).rev());
        (joined.map(|item| Some(input_relation(&item.relation))))
            .chain([from.cloned()])
            .collect()
    };
    let mut families: HashMap<NodeId, Option<&'static str>> = HashMap::new();
    for definition in definitions(ast, script) {
        let mut pending = Vec::new();
        if !families.contains_key(&definition.raw()) {
            pending.push((definition.raw(), reads(definition)));
        }
        while let Some((owner, rest)) = pending.last_mut() {
            let owner = *owner;
            // A relation that is still open, in a cycle, tells nothing, as literal rows do.
            families.insert(owner, None);
            let Some(read) = rest.pop() else {
                pending.pop();
                continue;
            };
            if let Some(operands) = set_reads(set_inputs, &read) {
                // The first operand of a set tells its family, as FROM does beside a JOIN.
                let operands: Vec<Read> = operands.collect();
                rest.extend(operands.into_iter().rev());
                continue;
            }
            let family = match &read {
                Some(RelationDefinition::SourceDef(id)) if is_values(ast, *id) => None,
                Some(RelationDefinition::SourceDef(id)) => {
                    let (family, _) = connector_target(ast, ast.get(*id).connector);
                    Some(family.unwrap_or_default())
                }
                Some(relation) => match families.get(&relation_raw(relation)) {
                    Some(family) => *family,
                    None => {
                        // Read it first, then this read again.
                        let next = owner_of(relation).map(|next| (next.raw(), reads(next)));
                        rest.push(read);
                        pending.extend(next);
                        continue;
                    }
                },
                None => Some(""),
            };
            if family.is_some() {
                families.insert(owner, family);
                pending.pop();
            }
        }
    }
    families
}

/// The relations that read tables of `family`.
pub fn readers(families: &HashMap<NodeId, Option<&'static str>>, family: &str) -> HashSet<NodeId> {
    (families.iter())
        .filter(|(_, found)| **found == Some(family))
        .map(|(raw, _)| *raw)
        .collect()
}

/// The facts of one window analysis that PIE-S2385 reads.
#[derive(Debug, Clone)]
pub struct WindowWarningFacts {
    /// The span of `analysis.semantic_fact.expression`.
    pub span: Span,
    /// A window expression analysis's `(null_treatment, nth_direction)` of
    /// its navigation or frame-value modifiers, if any; `None` for an
    /// aggregate window analysis.
    pub modifiers: Option<Option<(Option<WindowNullTreatment>, Option<WindowNthDirection>)>>,
    /// A `ValidatedFrame`'s resolved unit and whether its start and its
    /// end have an offset; `None` for another frame.
    pub frame: Option<(Option<WindowFrameUnit>, bool, bool)>,
    /// Whether the window has one order key, an `Int`: the key of a RANGE offset.
    pub one_int_key: bool,
}

fn frame_facts(
    ast: &Ast,
    frame: &ValidatedFrameOrValidatedFrameNotApplicable,
) -> Option<(Option<WindowFrameUnit>, bool, bool)> {
    let offset = |bound: Option<Id<WindowFrameBound>>| {
        bound.is_some_and(|bound| ast.get(bound).offset.is_some())
    };
    match frame {
        ValidatedFrameOrValidatedFrameNotApplicable::ValidatedFrame(frame) => Some((
            frame.resolved.unit,
            offset(frame.resolved.start),
            offset(frame.resolved.end),
        )),
        ValidatedFrameOrValidatedFrameNotApplicable::ValidatedFrameNotApplicable(_) => None,
    }
}

/// The window part of `emission_warnings`: a RANGE offset of each window
/// expression and aggregate window analysis, then IGNORE NULLS and FROM
/// LAST of each window expression analysis.
pub fn _window_warnings(
    windows: &[WindowWarningFacts],
    errors: &[Arc<SourceLocation>],
) -> Vec<Arc<Diagnostic>> {
    let mut found: Vec<Arc<Diagnostic>> = windows
        .iter()
        .filter_map(|window| _range_offset_warning(window, errors))
        .collect();
    for window in windows {
        let Some(Some((null_treatment, nth_direction))) = window.modifiers else {
            continue;
        };
        if null_treatment == Some(WindowNullTreatment::IgnoreNulls) {
            found.push(warning_at(&window.span, "this window uses IGNORE NULLS"));
        }
        if nth_direction == Some(WindowNthDirection::FromLast) {
            found.push(warning_at(&window.span, "this window uses FROM LAST"));
        }
    }
    found
}

/// py: `semantic/emission_warnings.py:734`
pub fn _range_offset_warning(
    window: &WindowWarningFacts,
    errors: &[Arc<SourceLocation>],
) -> Option<Arc<Diagnostic>> {
    if window.one_int_key || errors.iter().any(|error| _holds_span(&window.span, error)) {
        return None;
    }
    let (unit, start, end) = window.frame?;
    (unit == Some(WindowFrameUnit::Range) && (start || end)).then(|| {
        warning_at(
            &window.span,
            "this RANGE window frame has an offset, which needs one Int `order by` key",
        )
    })
}

/// py: `semantic/emission_warnings.py:759` — warn when an untyped all-NULL
/// output has any downstream relation reader.
///
/// PostgreSQL emission refuses such a read; MySQL emission refuses it only
/// after a FULL JOIN, which this does not see, so a relation that reads a
/// MySQL table is left to that target.
pub fn _all_null_relation_reads(
    ast: &Ast,
    script: Id<Script>,
    relation_joins: &IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    let_scopes: &IndexMap<TableDefOrQueryDef, Arc<LetScopeSemanticInfo>>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    set_inputs: &SetSources,
    mysql: &HashSet<NodeId>,
    sqlite: &HashSet<NodeId>,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let errors: Vec<Arc<SourceLocation>> = reported
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| item.location.clone())
        .collect();
    let mut outputs: Vec<(NodeId, String, Expr)> = Vec::new();
    for definition in definitions(ast, script) {
        if mysql.contains(&definition.raw()) {
            continue;
        }
        let lets = _let_values(ast, let_scopes.get(&definition));
        for item in of_definition!(ast, definition, |b| b.select_items.clone()) {
            let expression = ast.get(item).expression;
            if let Some(name) = _relation_projection_output_name(ast, item)
                && _untyped_all_null_output(ast, expression, &lets, &errors)
            {
                outputs.push((definition.raw(), name, expression));
            }
        }
    }
    let mut read: HashSet<NodeId> = HashSet::new();
    for definition in definitions(ast, script) {
        read.extend(
            inputs(ast, &definition, relation_joins, from_resolutions).map(|x| relation_raw(&x)),
        );
    }
    // SQLite types no column, so a reader fails there only where its SQL uses the output.
    let used = if outputs.iter().any(|(owner, ..)| sqlite.contains(owner)) {
        used_outputs(
            ast,
            script,
            relation_joins,
            let_scopes,
            from_resolutions,
            set_inputs,
            sqlite,
        )
    } else {
        HashSet::new()
    };
    let mut found = Vec::new();
    for (relation, name, expression) in outputs {
        let read = if sqlite.contains(&relation) {
            used.contains(&(relation, name.clone()))
        } else {
            read.contains(&relation)
        };
        if !read
            || errors
                .iter()
                .any(|error| _holds(ast, expression.raw(), error))
        {
            continue;
        }
        found.push(_warning(
            ast,
            expression.raw(),
            &format!("`{name}` is an untyped all-None output that another relation reads"),
        ));
    }
    found
}

/// The relations that a relation reads by FROM and its JOINs, but for the operands of a set.
fn inputs(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    relation_joins: &IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
) -> impl Iterator<Item = RelationDefinition> {
    let from = from_resolutions.get(&of_definition!(ast, *definition, |b| b.from_clause));
    let joined = relation_joins.get(definition).map(Arc::clone);
    let joined = joined.into_iter().flat_map(|info| info.inputs.clone());
    (from.cloned().into_iter()).chain(joined.map(|item| input_relation(&item.relation)))
}

/// The outputs that SQLite SQL uses, each as its relation and its name. A relation of another one
/// (`$...`) has no SQL of its own: that of its readers holds its clauses and leaves out the outputs
/// that nothing reads.
fn used_outputs(
    ast: &Ast,
    script: Id<Script>,
    relation_joins: &IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    let_scopes: &IndexMap<TableDefOrQueryDef, Arc<LetScopeSemanticInfo>>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    set_inputs: &SetSources,
    sqlite: &HashSet<NodeId>,
) -> HashSet<(NodeId, String)> {
    /// The clauses of a relation, or its output at a place.
    type Part = (TableDefOrQueryDef, Option<usize>);
    let width = |definition: TableDefOrQueryDef| -> usize {
        of_definition!(ast, definition, |b| b.select_items.len())
    };
    let every = |definition| (0..width(definition)).map(move |place| (definition, Some(place)));
    let (mut places, mut pending) = (HashMap::new(), Vec::<Part>::new());
    for definition in definitions(ast, script) {
        if !sqlite.contains(&definition.raw()) {
            continue;
        }
        let items = of_definition!(ast, definition, |b| &b.select_items);
        places.extend(items.iter().enumerate().filter_map(|(place, item)| {
            let name = _relation_projection_output_name(ast, *item)?;
            Some(((definition.raw(), name), (definition, Some(place))))
        }));
        if !of_definition!(ast, definition, |b| b.name.starts_with('$')) {
            pending.push((definition, None));
            pending.extend(every(definition));
        }
    }
    let mut lets: HashMap<NodeId, (Lets, HashSet<String>)> = HashMap::new();
    let (mut seen, mut used) = (HashSet::new(), HashSet::new());
    while let Some((definition, part)) = pending.pop() {
        if !seen.insert((definition.raw(), part)) {
            continue;
        }
        let from = of_definition!(ast, definition, |b| b.from_clause);
        let source = from_resolutions.get(&from).copied();
        if let Some(RelationDefinition::SourceDef(id)) = source
            && let Some(set) = set_inputs.get(&id)
        {
            // One that compares rows reads every column, by its place.
            let compares = set.kind != SetOperationKind::Union
                || set.quantifier == SetOperationQuantifier::Distinct;
            if compares && part.is_none() {
                pending.extend(every(definition));
            }
            for operand in set_reads(set_inputs, &source).into_iter().flatten() {
                pending.extend(operand.as_ref().and_then(owner_of).map(|item| (item, part)));
            }
            continue;
        }
        // What reads the inputs alone, and the clauses after SELECT, which read its outputs too.
        let (mut before, mut after) = (Vec::new(), Vec::new());
        if let Some(place) = part {
            // Operands of a set can differ in width, which is an error of its own.
            let item = of_definition!(ast, definition, |b| b.select_items.get(place).copied());
            before.extend(item.map(|item| FieldValue::Node(item.raw())));
        } else {
            let read = inputs(ast, &definition, relation_joins, from_resolutions);
            pending.extend(read.filter_map(|item| Some((owner_of(&item)?, None))));
            for (name, value) in ast.fields(definition.raw()) {
                match name {
                    "let_clause" | "naming_declarations" | "select_items" => {}
                    "from_clause" | "join_clauses" | "join_filters" | "where_clause"
                    | "group_by_clause" => {
                        before.push(value);
                    }
                    _ => after.push(value),
                }
            }
        }
        let (lets, expanded) = lets.entry(definition.raw()).or_insert_with(|| {
            (
                _let_values(ast, let_scopes.get(&definition)),
                HashSet::new(),
            )
        });
        let before = rendered(ast, before, lets, expanded);
        let after = rendered(ast, after, lets, expanded);
        let nodes = (before.into_iter().map(|node| (node, false)))
            .chain(after.into_iter().map(|node| (node, true)));
        let joins = relation_joins.get(&definition);
        let binding = ast.get(from).binding_name.as_ref();
        let binding = binding.unwrap_or(&ast.get(from).source_name);
        for (node, after) in nodes {
            let (input, name) = match node {
                Expr::NameExpr(id) if !lets.contains_key(&ast.get(id).name) => {
                    (None, &ast.get(id).name)
                }
                Expr::DottedNameExpr(id) => match &ast.get(id).parts[..] {
                    [input, name] => (Some(input), name),
                    _ => continue,
                },
                _ => continue,
            };
            if after && input.is_none() {
                pending.extend(places.get(&(definition.raw(), name.clone())));
            }
            let relation = match joins {
                Some(info) => info.field_reads.get(&node).and_then(|read| {
                    let input = info.inputs.iter().find(|item| item.ordinal == read.input)?;
                    Some(input_relation(&input.relation))
                }),
                None => source.filter(|_| input.is_none_or(|input| input == binding)),
            };
            if let Some(relation) = relation {
                let read = (relation_raw(&relation), name.clone());
                pending.extend(places.get(&read));
                used.insert(read);
            }
        }
    }
    used
}

/// py: `semantic/emission_warnings.py:812` — whether the complete semantic
/// value is one PostgreSQL leaves untyped.
pub fn _untyped_all_null_output(
    ast: &Ast,
    expression: Expr,
    lets: &Lets,
    errors: &[Arc<SourceLocation>],
) -> bool {
    use pietto_ast::ast_nodes::NameOrDotted;
    if _has_error_dependency(ast, expression, lets, errors) {
        return false;
    }
    let (mut pending, mut followed) = (vec![expression], HashSet::new());
    while let Some(node) = pending.pop() {
        match node {
            Expr::LiteralExpr(id) => {
                if !matches!(ast.get(id).value, LiteralValue::None) {
                    return false;
                }
            }
            Expr::ConditionalExpr(id) => {
                let conditional = ast.get(id);
                pending.extend([conditional.when_true, conditional.when_false]);
            }
            Expr::CallExpr(id)
                if matches!(ast.get(id).callee, NameOrDotted::NameExpr(callee)
                    if matches!(ast.get(callee).name.as_str(), "coalesce" | "nullif"))
                    && !ast.get(id).arguments.is_empty() =>
            {
                pending.extend(&ast.get(id).arguments);
            }
            // A `let` that reads itself has an error, above.
            Expr::NameExpr(id) if lets.contains_key(&ast.get(id).name) => {
                let binding = lets[&ast.get(id).name];
                if followed.insert(binding) {
                    pending.push(ast.get(binding).expression);
                }
            }
            _ => return false,
        }
    }
    true
}

/// py: `semantic/emission_warnings.py:843`
pub fn _let_values(ast: &Ast, scope: Option<&Arc<LetScopeSemanticInfo>>) -> Lets {
    let Some(scope) = scope else {
        return IndexMap::new();
    };
    scope
        .bindings
        .iter()
        .filter(|binding| scope.value_types.contains_key(&ast.get(**binding).name))
        .map(|binding| (ast.get(*binding).name.clone(), *binding))
        .collect()
}

/// py: `semantic/emission_warnings.py:853`
pub fn _has_error_dependency(
    ast: &Ast,
    expression: Expr,
    lets: &Lets,
    errors: &[Arc<SourceLocation>],
) -> bool {
    // Each `let` value once: a chain of them that each read the last twice has a path to the first
    // for each of 2^n readings.
    let (mut pending, mut followed) = (vec![expression], HashSet::new());
    while let Some(node) = pending.pop() {
        if errors.iter().any(|error| _holds(ast, node.raw(), error)) {
            return true;
        }
        if let Expr::NameExpr(id) = node
            && let Some(binding) = lets.get(&ast.get(id).name)
        {
            if !followed.insert(*binding) {
                continue;
            }
            let binding_span = &ast.get(*binding).span;
            if errors.iter().any(|error| _holds_span(binding_span, error)) {
                return true;
            }
            pending.push(ast.get(*binding).expression);
            continue;
        }
        pending.extend(child_expressions(ast, node));
    }
    false
}

/// py: `semantic/emission_warnings.py:875`
pub fn _holds(ast: &Ast, node: NodeId, location: &Arc<SourceLocation>) -> bool {
    _holds_span(crate::py::span(ast, node), location)
}

/// py: `semantic/emission_warnings.py:879` — whether `span` lies in the
/// located expression.
pub fn _inside(span: &Span, location: &SourceLocation) -> bool {
    let (Some(end_line), Some(end_column)) = (location.end_line, location.end_column) else {
        return false;
    };
    location.path.as_ref() == span.path.as_deref()
        && (location.line, location.column) <= (i64::from(span.line), i64::from(span.column))
        && (i64::from(span.end_line), i64::from(span.end_column)) <= (end_line, end_column)
}

/// py: `semantic/emission_warnings.py:893`
pub fn _holds_span(span: &Span, location: &SourceLocation) -> bool {
    if location.path.as_ref() != span.path.as_deref()
        || (location.line, location.column) < (i64::from(span.line), i64::from(span.column))
    {
        return false;
    }
    // `location.end_line or location.line`: 0 is falsy.
    let end = (
        location
            .end_line
            .filter(|value| *value != 0)
            .unwrap_or(location.line),
        location
            .end_column
            .filter(|value| *value != 0)
            .unwrap_or(location.column),
    );
    end <= (i64::from(span.end_line), i64::from(span.end_column))
}

/// py: `semantic/emission_warnings.py:909`
pub fn _canonical(
    ast: &Ast,
    value: Option<&Arc<ValueType>>,
    name: &str,
    type_expansions: &TypeExpansions,
) -> bool {
    value
        .and_then(|value| _canonical_resolved_type(ast, value, Some(type_expansions)))
        .is_some_and(|resolved| resolved.kind == TypeKind::Builtin && resolved.name == name)
}

/// py: `semantic/emission_warnings.py:923`
pub fn _warning(ast: &Ast, node: NodeId, detail: &str) -> Arc<Diagnostic> {
    warning_at(crate::py::span(ast, node), detail)
}

fn warning_at(span: &Span, detail: &str) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        span,
        "PIE-S2385",
        Severity::Warning,
        warning_text(detail),
        None,
    ))
}

fn warning_text(detail: &str) -> String {
    format!(
        "Single-file SQL emission is unavailable because {detail}; this warning does not \
         change check's exit status, but emit-sql will refuse this relation."
    )
}
