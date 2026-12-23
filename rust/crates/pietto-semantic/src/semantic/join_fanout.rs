//! Mirror of `pietto.semantic.join_fanout` (`src/pietto/semantic/join_fanout.py`, 805 lines; Pietto 191f0eed).
//!
//! The conservative fan-out rule for aggregates over single-file JOIN rows.
//! Python's `id()`-keyed maps are keyed by node ids; input positions stay `i64`.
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

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CallExpr, Definition, Expr, Id, NameOrDotted, NodeId, SelectItem,
    SourceDef, TypeDef, TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::py::{SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use crate::semantic::aggregates::{
    AVG_AGGREGATE_NAME, COUNT_AGGREGATE_NAME, COUNT_DISTINCT_AGGREGATE_NAME,
    FLOAT_STATISTIC_AGGREGATE_NAMES, MAX_AGGREGATE_NAME, MIN_AGGREGATE_NAME,
    ORDERED_VALUE_AGGREGATE_NAMES, SUM_AGGREGATE_NAME, aggregate_composition_leaves,
    child_expressions, semantic_aggregate_call_name,
};
use crate::semantic::model::{
    EffectiveNullability, JoinFieldRef, JoinInfo, RelationJoinsInfo, RelationshipCallInfo,
    ResolvedType, RowSchema, TypeKind,
};
use crate::semantic::relationship_predicates::mandatory_field_equalities;

/// `JoinFieldRef` pairs of one `on`.
type Pairs = Vec<(Arc<JoinFieldRef>, Arc<JoinFieldRef>)>;

/// py: `semantic/join_fanout.py:53`
pub const _NOT_FACTORS: &[AuthoredJoinKind] = &[AuthoredJoinKind::Semi, AuthoredJoinKind::Anti];

/// py: `semantic/join_fanout.py:58` — the aggregates whose value is a
/// function of the set of non-NULL argument values of a group.
pub const _SET_INSENSITIVE: &[&str] = &[
    MIN_AGGREGATE_NAME,
    MAX_AGGREGATE_NAME,
    COUNT_DISTINCT_AGGREGATE_NAME,
];

/// py: `semantic/join_fanout.py:65` — the aggregates that skip every row
/// whose argument is NULL (the Float statistics too: [`is_null_skipping`]).
pub const _NULL_SKIPPING: &[&str] = &[COUNT_AGGREGATE_NAME, SUM_AGGREGATE_NAME, AVG_AGGREGATE_NAME];

fn is_null_skipping(name: &str) -> bool {
    _NULL_SKIPPING.contains(&name) || FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&name)
}

/// py: `semantic/join_fanout.py:82` — the end of every PIE-S2381 message.
pub const TWO_LEVEL_ROUTE: &str = "; two-level route: group a first query by a unique key of each input the aggregate reads and by every other field that query selects, select an aggregate such as `count()` in it too, then aggregate in a second query that reads `from` it";

/// py: `semantic/join_fanout.py:90` — each key field needs one reached
/// determinant; `nulls` holds the inputs NULL-extended in the only rows
/// where the dependency fails.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _KeyDependency {
    pub determinants: Vec<BTreeSet<i64>>,
    pub target: i64,
    pub nulls: BTreeSet<i64>,
}
impl _KeyDependency {
    /// py: line 102
    pub fn ready(&self, reached: &BTreeSet<i64>) -> bool {
        self.determinants
            .iter()
            .all(|candidates| !candidates.is_disjoint(reached))
    }
}

fn position(value: i64) -> usize {
    usize::try_from(value).expect("an input position")
}

fn source_of(relation: &SourceDefOrTableDefOrQueryDef) -> Option<Id<SourceDef>> {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => Some(*id),
        _ => None,
    }
}

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_definition {
    ($ast:expr, $definition:expr, |$b:ident| $e:expr) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let $b = $ast.get(*id);
                $e
            }
        }
    };
}

fn where_expression(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<(NodeId, Expr)> {
    of_definition!(ast, definition, |b| b
        .where_clause
        .map(|clause| (clause.raw(), ast.get(clause).expression)))
}

/// `info.field_reads.get(node)` for a `NameExpr` or `DottedNameExpr` node.
fn field_read(info: &RelationJoinsInfo, node: Expr) -> Option<&Arc<JoinFieldRef>> {
    matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        .then(|| info.field_reads.get(&node))
        .flatten()
}

/// py: `semantic/join_fanout.py:105` — one PIE-S2381 per refused aggregate
/// call, one inside a scalar composition included, in select order.
pub fn join_fanout_diagnostics(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    info: &Arc<RelationJoinsInfo>,
    type_symbols: &IndexMap<String, Definition>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    let_expressions: &IndexMap<String, Expr>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    relationship_calls: &[Arc<RelationshipCallInfo>],
) -> Vec<Arc<Diagnostic>> {
    // Factors: the FROM input and every JOIN target other than SEMI and ANTI.
    let mut factors: BTreeSet<i64> = BTreeSet::from([0]);
    factors.extend(
        info.joins
            .iter()
            .filter(|join| !_NOT_FACTORS.contains(&join.kind))
            .map(|join| join.target_input),
    );
    let keys: Vec<Vec<Vec<String>>> = info
        .inputs
        .iter()
        .map(|item| _declared_keys(ast, &item.relation, type_symbols))
        .collect();
    let on_pairs = _on_pairs(ast, info);
    let types = _field_types(ast, info, type_expansions);
    let anti_joins = _anti_join_dependencies(ast, definition, info, source_row_schemas);
    let mut key_dependencies = _predicate_key_dependencies(
        ast,
        definition,
        info,
        &keys,
        &on_pairs,
        &types,
        relationship_calls,
    );
    key_dependencies.extend(anti_joins.iter().cloned());
    // The inputs NULL-extended on every row WHERE keeps.
    let nulled = _null_followers(
        &anti_joins
            .iter()
            .map(|dependency| dependency.target)
            .collect(),
        info,
        &on_pairs,
        false,
    );
    let protected = _group_protection(
        ast,
        definition,
        info,
        &keys,
        &factors,
        source_row_schemas,
        let_expressions,
    );
    let mut diagnostics = Vec::new();
    let select_items = of_definition!(ast, definition, |b| b.select_items.clone());
    // An aggregate inside a composition reads the same JOIN rows as one alone.
    let leaves = select_items
        .iter()
        .map(|&item| ast.get(item))
        .filter(|item| item.alias.is_some())
        .flat_map(|item| aggregate_composition_leaves(ast, item.expression).unwrap_or_default());
    for leaf in leaves {
        let Some(name) = semantic_aggregate_call_name(ast, leaf) else {
            continue;
        };
        let Expr::CallExpr(call) = leaf else {
            continue;
        };
        let arguments = &ast.get(call).arguments;
        if name == COUNT_AGGREGATE_NAME && arguments.is_empty() {
            // count() counts JOIN rows by definition.
            continue;
        }
        if _SET_INSENSITIVE.contains(&name.as_str()) {
            continue;
        }
        if ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str()) {
            // A single file refuses `first` and `last` over any JOIN rows (PIE-S2334 of
            // ordered_values.rs), so no remedy here could admit them; judge them again once a
            // single file admits them over JOIN rows, as a project does.
            continue;
        }
        let mut seed = _argument_inputs(ast, call, info, let_expressions);
        seed.extend(protected.iter().copied());
        // The direct field argument of an aggregate that skips NULL arguments.
        let read = match arguments.first() {
            Some(&argument) if is_null_skipping(&name) => {
                _renamed_field(ast, argument, info, let_expressions)
            }
            _ => None,
        };
        let usable = _usable_dependencies(read.as_ref(), info, &on_pairs, &key_dependencies);
        if factors.is_subset(&_closure(&seed, &usable)) {
            continue;
        }
        let message = _message(
            ast,
            info,
            &factors,
            &seed,
            &usable,
            &keys,
            &on_pairs,
            &types,
            read.as_ref(),
            &nulled,
        );
        diagnostics.push(Arc::new(crate::py::diagnostic(
            &ast.get(call).span,
            "PIE-S2381",
            Severity::Error,
            message + TWO_LEVEL_ROUTE,
            None,
        )));
    }
    diagnostics
}

/// py: `semantic/join_fanout.py:184` — the field sets of a source shape's
/// `unique` items in declaration order, or the output keys of a grouped
/// table or query.
pub fn _declared_keys(
    ast: &Ast,
    relation: &SourceDefOrTableDefOrQueryDef,
    type_symbols: &IndexMap<String, Definition>,
) -> Vec<Vec<String>> {
    let source = match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => *id,
        SourceDefOrTableDefOrQueryDef::TableDef(id) => {
            return _grouped_keys(ast, &TableDefOrQueryDef::TableDef(*id));
        }
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => {
            return _grouped_keys(ast, &TableDefOrQueryDef::QueryDef(*id));
        }
    };
    let Some(shape_name) = &ast.get(source).shape_name else {
        return Vec::new();
    };
    let Some(Definition::ShapeDef(shape)) = type_symbols.get(shape_name) else {
        return Vec::new();
    };
    ast.get(*shape)
        .uniques()
        .into_iter()
        .map(|unique| ast.get(unique).field_names.clone())
        .collect()
}

/// py: `semantic/join_fanout.py:201` — the output names of every GROUP BY
/// key of a grouped relation, each key selected as its plain read.
pub fn _grouped_keys(ast: &Ast, relation: &TableDefOrQueryDef) -> Vec<Vec<String>> {
    let (clause, select_items) = of_definition!(ast, relation, |b| (
        b.group_by_clause,
        b.select_items.clone()
    ));
    let Some(clause) = clause else {
        return Vec::new();
    };
    let mut names: IndexSet<String> = IndexSet::new();
    for &group in &ast.get(clause).items {
        let written = _field_text(ast, ast.get(group).key);
        let selected: Vec<String> = select_items
            .iter()
            .filter(|&&item| {
                NameOrDotted::of(ast, ast.get(item).expression.raw())
                    .is_some_and(|read| _field_text(ast, read) == written)
            })
            .filter_map(|&item| _output_name(ast, item))
            .collect();
        if selected.is_empty() {
            return Vec::new();
        }
        names.extend(selected);
    }
    vec![names.into_iter().collect()]
}

/// py: `semantic/join_fanout.py:230`
pub fn _field_text(ast: &Ast, expression: NameOrDotted) -> String {
    match expression {
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
    }
}

/// py: `semantic/join_fanout.py:236`
pub fn _output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    let item = ast.get(item);
    if let Some(alias) = &item.alias {
        return Some(alias.clone());
    }
    match item.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    }
}

/// py: `semantic/join_fanout.py:246` — per JOIN ordinal, the top-level `==`
/// conjuncts of its `on` between two field reads of different inputs.
pub fn _on_pairs(ast: &Ast, info: &Arc<RelationJoinsInfo>) -> IndexMap<i64, Pairs> {
    let mut pairs: IndexMap<i64, Pairs> = IndexMap::new();
    for join in &info.joins {
        let Some(clause) = ast.get(join.clause).on_clause else {
            continue;
        };
        let found = pairs.entry(join.ordinal).or_default();
        for node in _and_tree(ast, ast.get(clause).expression) {
            let Expr::ComparisonExpr(id) = node else {
                continue;
            };
            let node = ast.get(id);
            if node.operator != "==" {
                continue;
            }
            if let (Some(left), Some(right)) = (
                info.field_reads.get(&node.left),
                info.field_reads.get(&node.right),
            ) && left.input != right.input
            {
                found.push((left.clone(), right.clone()));
            }
        }
    }
    pairs
}

/// py: `keeps_key_distinctions` — whether an `==` of a field of type `left`
/// with one of type `right` can match a unique key of either: the same type,
/// an Int and a Decimal, or a Date and a Timestamp. A Float against an Int or
/// a Decimal compares in binary64, and an `Any` may hold such a Float, so
/// neither matches a key (PL.134).
pub fn keeps_key_distinctions(left: Option<&str>, right: Option<&str>) -> bool {
    let Some(left) = left.filter(|left| *left != "Any") else {
        return false;
    };
    Some(left) == right
        || matches!(
            (left, right),
            ("Int", Some("Decimal"))
                | ("Decimal", Some("Int"))
                | ("Date", Some("Timestamp"))
                | ("Timestamp", Some("Date"))
        )
}

/// py: `_field_types` — the type name of each field read of a visible input,
/// an alias's expanded; a SEMI or ANTI input's fields have none.
pub fn _field_types(
    ast: &Ast,
    info: &Arc<RelationJoinsInfo>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
) -> HashMap<JoinFieldRef, String> {
    let mut types = HashMap::new();
    for reference in info.field_reads.values() {
        let binding = &info.inputs[position(reference.input)].binding;
        let Some(field) = info
            .row_schema
            .fields
            .get(&format!("{binding}.{}", reference.field))
        else {
            continue;
        };
        let mut resolved = Some(&field.resolved_type);
        if field.resolved_type.kind == TypeKind::TypeAlias {
            let alias: Id<TypeDef> = field
                .resolved_type
                .definition
                .and_then(|raw| ast.cast(raw))
                .expect("assert isinstance(resolved.definition, TypeDef)");
            resolved = type_expansions.get(&ast.get(alias).base);
        }
        if let Some(resolved) = resolved {
            types.insert((**reference).clone(), resolved.name.clone());
        }
    }
    types
}

/// py: `semantic/join_fanout.py:268` — for each field of `key` of input
/// `target`, the other inputs whose fields `pairs` equate with it in an `==`
/// that keeps the key's distinctions; None when a field has none.
pub fn _key_determinants(
    pairs: &[(Arc<JoinFieldRef>, Arc<JoinFieldRef>)],
    target: i64,
    key: &[String],
    types: &HashMap<JoinFieldRef, String>,
) -> Option<Vec<BTreeSet<i64>>> {
    let mut determinants = Vec::new();
    for field in key {
        let candidates: BTreeSet<i64> = pairs
            .iter()
            .flat_map(|(left, right)| [(left, right), (right, left)])
            .filter(|(own, other)| {
                own.input == target
                    && &own.field == field
                    && keeps_key_distinctions(
                        types.get(&***own).map(String::as_str),
                        types.get(&***other).map(String::as_str),
                    )
            })
            .map(|(_, other)| other.input)
            .collect();
        if candidates.is_empty() {
            return None;
        }
        determinants.push(candidates);
    }
    (!determinants.is_empty()).then_some(determinants)
}

/// py: `semantic/join_fanout.py:288` — key proofs from required positive
/// equalities: ON's top-level `==` conjuncts, WHERE's of actual required
/// relationship calls.
pub fn _predicate_key_dependencies(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    info: &Arc<RelationJoinsInfo>,
    keys: &[Vec<Vec<String>>],
    on_pairs: &IndexMap<i64, Pairs>,
    types: &HashMap<JoinFieldRef, String>,
    calls: &[Arc<RelationshipCallInfo>],
) -> Vec<Arc<_KeyDependency>> {
    let from_clause = of_definition!(ast, definition, |b| b.from_clause.raw());
    let occurrences: HashMap<NodeId, i64> = info
        .inputs
        .iter()
        .map(|item| {
            let occurrence = if item.ordinal == 0 {
                from_clause
            } else {
                item.clause.expect("a JOIN input has its clause").raw()
            };
            (occurrence, item.ordinal)
        })
        .collect();
    let on_joins: IndexMap<NodeId, &Arc<JoinInfo>> = info
        .joins
        .iter()
        .filter_map(|join| {
            ast.get(join.clause)
                .on_clause
                .map(|clause| (clause.raw(), join))
        })
        .collect();
    let mut scopes: IndexMap<NodeId, Pairs> = on_joins
        .iter()
        .map(|(&clause, join)| (clause, on_pairs[&join.ordinal].clone()))
        .collect();
    let where_clause = where_expression(ast, definition);
    let owner = definition.raw();
    let mut present: HashMap<NodeId, HashSet<NodeId>> = HashMap::new();
    for call in calls {
        let Some((where_id, expression)) = where_clause else {
            continue;
        };
        if call.owner.raw() != owner
            || call.mandatory_equalities.is_empty()
            || call.context != where_id
        {
            continue;
        }
        let context_id = call.context;
        let mut arguments: BTreeSet<i64> = BTreeSet::new();
        let mut complete = true;
        for argument in &call.arguments {
            let ordinal = occurrences.get(&argument.occurrence);
            match ordinal {
                Some(&ordinal) if argument.relation == info.inputs[position(ordinal)].relation => {
                    arguments.insert(ordinal);
                }
                _ => {
                    complete = false;
                    break;
                }
            }
        }
        if !complete {
            continue;
        }
        let present = present.entry(context_id).or_insert_with(|| {
            _and_tree(ast, expression)
                .into_iter()
                .map(Expr::raw)
                .collect()
        });
        if !present.contains(&call.expanded.raw()) {
            continue;
        }
        let required: HashSet<NodeId> = mandatory_field_equalities(ast, call.expanded)
            .into_iter()
            .map(Id::raw)
            .collect();
        let pairs = scopes.entry(context_id).or_default();
        for &equality in &call.mandatory_equalities {
            let node = ast.get(equality);
            if let (Some(left), Some(right)) = (
                info.field_reads.get(&node.left),
                info.field_reads.get(&node.right),
            ) && required.contains(&equality.raw())
                && arguments.contains(&left.input)
                && arguments.contains(&right.input)
                && left.input != right.input
            {
                pairs.push((left.clone(), right.clone()));
            }
        }
    }
    let mut dependencies: Vec<Arc<_KeyDependency>> = Vec::new();
    for (context_id, pairs) in &scopes {
        let visible = || info.inputs.iter().filter(|item| item.visible);
        let targets: Vec<(i64, BTreeSet<i64>)> = if Some(*context_id) == where_clause.map(|w| w.0) {
            visible()
                .map(|item| (item.ordinal, BTreeSet::new()))
                .collect()
        } else {
            let join = on_joins[context_id];
            match join.kind {
                AuthoredJoinKind::Inner => visible()
                    .filter(|item| item.ordinal <= join.target_input)
                    .map(|item| (item.ordinal, BTreeSet::new()))
                    .collect(),
                AuthoredJoinKind::Left => std::iter::once((join.target_input, BTreeSet::new()))
                    .chain(
                        visible()
                            .filter(|item| item.ordinal < join.target_input)
                            .map(|item| (item.ordinal, BTreeSet::from([join.target_input]))),
                    )
                    .collect(),
                AuthoredJoinKind::Right => vec![(
                    join.target_input,
                    join.null_extends.iter().copied().collect(),
                )],
                _ => continue,
            }
        };
        for (target, nulls) in targets {
            for key in &keys[position(target)] {
                if let Some(determinants) = _key_determinants(pairs, target, key, types) {
                    dependencies.push(Arc::new(_KeyDependency {
                        determinants,
                        target,
                        nulls: nulls.clone(),
                    }));
                }
            }
        }
    }
    for join in &info.joins {
        if join.latest.is_some() {
            // An asof JOIN keeps at most one target row per earlier row: the
            // earlier inputs its `on` reads determine it.
            dependencies.push(Arc::new(_KeyDependency {
                determinants: _earlier_reads(ast, info, join)
                    .into_iter()
                    .map(|item| BTreeSet::from([item]))
                    .collect(),
                target: join.target_input,
                nulls: BTreeSet::new(),
            }));
        }
    }
    dependencies
}

/// The inputs before `join`'s own that its condition reads.
fn condition_reads(ast: &Ast, info: &RelationJoinsInfo, join: &JoinInfo) -> BTreeSet<i64> {
    let mut read = BTreeSet::new();
    let mut pending: Vec<Expr> = join.condition.into_iter().collect();
    while let Some(node) = pending.pop() {
        if let Some(reference) = field_read(info, node)
            && reference.input < join.target_input
        {
            read.insert(reference.input);
        }
        pending.extend(child_expressions(ast, node));
    }
    read
}

/// py: `semantic/join_fanout.py:410` — the earlier inputs a JOIN's `on`
/// reads, ascending.
pub fn _earlier_reads(ast: &Ast, info: &Arc<RelationJoinsInfo>, join: &Arc<JoinInfo>) -> Vec<i64> {
    condition_reads(ast, info, join).into_iter().collect()
}

/// py: `semantic/join_fanout.py:428` — inputs that WHERE keeps
/// NULL-extended on every row it keeps.
pub fn _anti_join_dependencies(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    info: &Arc<RelationJoinsInfo>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
) -> Vec<Arc<_KeyDependency>> {
    let Some((_, expression)) = where_expression(ast, definition) else {
        return Vec::new();
    };
    let left_targets: HashSet<i64> = info
        .joins
        .iter()
        .filter(|join| join.kind == AuthoredJoinKind::Left)
        .map(|join| join.target_input)
        .collect();
    let mut targets: IndexSet<i64> = IndexSet::new();
    for node in _and_tree(ast, expression) {
        let Expr::IsNullExpr(id) = node else {
            continue;
        };
        let node = ast.get(id);
        if node.negated {
            continue;
        }
        let Some(read) = info.field_reads.get(&node.value) else {
            continue;
        };
        if !left_targets.contains(&read.input) {
            continue;
        }
        let schema = source_of(&info.inputs[position(read.input)].relation)
            .and_then(|source| source_row_schemas.get(&source));
        if schema
            .and_then(|schema| schema.fields.get(&read.field))
            .is_some_and(|field| field.nullability == EffectiveNullability::NonNull)
        {
            targets.insert(read.input);
        }
    }
    targets
        .into_iter()
        .map(|target| {
            Arc::new(_KeyDependency {
                determinants: Vec::new(),
                target,
                nulls: BTreeSet::new(),
            })
        })
        .collect()
}

/// py: `semantic/join_fanout.py:467` — the dependencies that hold on the
/// rows this aggregate reads.
pub fn _usable_dependencies(
    read: Option<&Arc<JoinFieldRef>>,
    info: &Arc<RelationJoinsInfo>,
    on_pairs: &IndexMap<i64, Pairs>,
    dependencies: &[Arc<_KeyDependency>],
) -> Vec<Arc<_KeyDependency>> {
    dependencies
        .iter()
        .filter(|dependency| {
            dependency.nulls.is_empty()
                || read.is_some_and(|read| {
                    _null_followers(&dependency.nulls, info, on_pairs, false).contains(&read.input)
                })
        })
        .cloned()
        .collect()
}

/// py: `semantic/join_fanout.py:488` — `nulls` and each input NULL-extended
/// on every row where one of them is; with `full`, also such a FULL JOIN's
/// input.
pub fn _null_followers(
    nulls: &BTreeSet<i64>,
    info: &Arc<RelationJoinsInfo>,
    on_pairs: &IndexMap<i64, Pairs>,
    full: bool,
) -> BTreeSet<i64> {
    let mut followers = nulls.clone();
    for join in &info.joins {
        let kind = matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Left)
            || (full && join.kind == AuthoredJoinKind::Full);
        if kind
            && !followers.contains(&join.target_input)
            && on_pairs.get(&join.ordinal).is_some_and(|pairs| {
                pairs
                    .iter()
                    .flat_map(|(left, right)| [(left, right), (right, left)])
                    .any(|(own, other)| {
                        own.input == join.target_input && followers.contains(&other.input)
                    })
            })
        {
            followers.insert(join.target_input);
        }
    }
    followers
}

/// py: `semantic/join_fanout.py:522` — every node of the top-level `and`
/// chain, its `and` nodes included.
pub fn _and_tree(ast: &Ast, expression: Expr) -> Vec<Expr> {
    let mut nodes = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        nodes.push(node);
        if let Expr::BinaryExpr(id) = node {
            let node = ast.get(id);
            if node.operator == "and" {
                pending.extend([node.right, node.left]);
            }
        }
    }
    nodes
}

/// py: `semantic/join_fanout.py:535` — every factor with a strict key whose
/// fields are all GROUP BY keys.
pub fn _group_protection(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    info: &Arc<RelationJoinsInfo>,
    keys: &[Vec<Vec<String>>],
    factors: &BTreeSet<i64>,
    source_row_schemas: &IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    let_expressions: &IndexMap<String, Expr>,
) -> BTreeSet<i64> {
    let mut grouped: HashSet<(i64, String)> = HashSet::new();
    if let Some(clause) = of_definition!(ast, definition, |b| b.group_by_clause) {
        for &item in &ast.get(clause).items {
            let key = match ast.get(item).key {
                NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            };
            if let Some(read) = _renamed_field(ast, key, info, let_expressions) {
                grouped.insert((read.input, read.field.clone()));
            }
        }
    }
    let mut protected = BTreeSet::new();
    for &factor in factors {
        let Some(schema) = source_of(&info.inputs[position(factor)].relation)
            .and_then(|source| source_row_schemas.get(&source))
        else {
            continue;
        };
        for key in &keys[position(factor)] {
            if key
                .iter()
                .all(|name| grouped.contains(&(factor, name.clone())))
                && key.iter().all(|name| {
                    schema
                        .fields
                        .get(name)
                        .is_some_and(|field| field.nullability == EffectiveNullability::NonNull)
                })
            {
                protected.insert(factor);
                break;
            }
        }
    }
    protected
}

/// py: `semantic/join_fanout.py:571` — the field a GROUP BY key reads,
/// following `let:` names that rename one.
pub fn _renamed_field(
    ast: &Ast,
    expression: Expr,
    info: &Arc<RelationJoinsInfo>,
    let_expressions: &IndexMap<String, Expr>,
) -> Option<Arc<JoinFieldRef>> {
    let mut followed: HashSet<String> = HashSet::new();
    let mut expression = expression;
    while matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
        if let Some(read) = info.field_reads.get(&expression) {
            return Some(read.clone());
        }
        let Expr::NameExpr(id) = expression else {
            return None;
        };
        let name = &ast.get(id).name;
        let &next = let_expressions.get(name)?;
        if !followed.insert(name.clone()) {
            return None;
        }
        expression = next;
    }
    None
}

/// Only the aggregated value identifies the rows at risk of repetition.
/// A delimiter or an internal ordering key can read a different input.
pub fn _argument_inputs(
    ast: &Ast,
    call: Id<CallExpr>,
    info: &Arc<RelationJoinsInfo>,
    let_expressions: &IndexMap<String, Expr>,
) -> BTreeSet<i64> {
    let mut inputs = BTreeSet::new();
    let mut followed: HashSet<String> = HashSet::new();
    let mut pending: Vec<Expr> = ast
        .get(call)
        .arguments
        .first()
        .copied()
        .into_iter()
        .collect();
    while let Some(node) = pending.pop() {
        if !matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            pending.extend(child_expressions(ast, node));
            continue;
        }
        if let Some(read) = info.field_reads.get(&node) {
            inputs.insert(read.input);
        } else if let Expr::NameExpr(id) = node {
            let name = &ast.get(id).name;
            if let Some(&next) = let_expressions.get(name)
                && followed.insert(name.clone())
            {
                pending.push(next);
            }
        }
    }
    inputs
}

/// py: `semantic/join_fanout.py:624`
pub fn _closure(seed: &BTreeSet<i64>, key_dependencies: &[Arc<_KeyDependency>]) -> BTreeSet<i64> {
    let mut closed = seed.clone();
    let mut grown = true;
    while grown {
        grown = false;
        for dependency in key_dependencies {
            if !closed.contains(&dependency.target) && dependency.ready(&closed) {
                closed.insert(dependency.target);
                grown = true;
            }
        }
    }
    closed
}

/// py: `semantic/join_fanout.py:639` — why the aggregate may read repeated
/// rows, then the inputs whose grouping would close the rule.
pub fn _message(
    ast: &Ast,
    info: &Arc<RelationJoinsInfo>,
    factors: &BTreeSet<i64>,
    seed: &BTreeSet<i64>,
    key_dependencies: &[Arc<_KeyDependency>],
    keys: &[Vec<Vec<String>>],
    on_pairs: &IndexMap<i64, Pairs>,
    types: &HashMap<JoinFieldRef, String>,
    read: Option<&Arc<JoinFieldRef>>,
    nulled: &BTreeSet<i64>,
) -> String {
    let binding = |input: i64| info.inputs[position(input)].binding.clone();
    let reached = _closure(seed, key_dependencies);
    let repeating: Vec<&Arc<JoinInfo>> = info
        .joins
        .iter()
        .filter(|join| {
            !_NOT_FACTORS.contains(&join.kind)
                && !nulled.contains(&join.target_input)
                && _repeats(ast, info, join, factors, &reached)
        })
        .collect();
    let repeated: Vec<String> = repeating
        .iter()
        .map(|join| format!("JOIN {}", binding(join.target_input)))
        .collect::<IndexSet<String>>()
        .into_iter()
        .collect();

    // Group keys: the source factors, each dropped when the rest still close.
    let mut picked: Vec<i64> = info
        .inputs
        .iter()
        .enumerate()
        .filter(|(index, item)| {
            factors.contains(&i64::try_from(*index).expect("an input position"))
                && source_of(&item.relation).is_some()
        })
        .map(|(index, _)| i64::try_from(index).expect("an input position"))
        .collect();
    let grouped = |inputs: &[i64]| {
        let mut seeded = seed.clone();
        seeded.extend(inputs.iter().copied());
        factors.is_subset(&_closure(&seeded, key_dependencies))
    };
    if grouped(&picked) {
        for position in picked.clone() {
            let rest: Vec<i64> = picked
                .iter()
                .copied()
                .filter(|&other| other != position)
                .collect();
            if grouped(&rest) {
                picked = rest;
            }
        }
    } else {
        picked.clear();
    }

    let cause = if repeated.is_empty() {
        "An aggregate may read rows that a JOIN repeats".to_owned()
    } else {
        format!(
            "An aggregate may read rows repeated by {}",
            _and_list(&repeated)
        )
    };
    if !repeating.is_empty() && repeating.iter().all(|join| join.latest.is_some()) {
        // An asof JOIN already matches its keys in `on`.
        return format!(
            "{cause}; use `any(...)` for an input that only filters rows, or aggregate in a separate query first"
        );
    }
    if picked.is_empty() {
        return cause;
    }

    let skipped = |join: &JoinInfo| {
        let nulls: BTreeSet<i64> = if join.kind == AuthoredJoinKind::Left {
            BTreeSet::from([join.target_input])
        } else {
            join.null_extends.iter().copied().collect()
        };
        read.is_some_and(|read| _null_followers(&nulls, info, on_pairs, true).contains(&read.input))
    };
    let mut to_match: Vec<i64> = Vec::new();
    let mut unmatched: BTreeSet<i64> = BTreeSet::new();
    for &position in &picked {
        let joins: Vec<&Arc<JoinInfo>> = info
            .joins
            .iter()
            .filter(|join| {
                on_pairs.contains_key(&join.ordinal)
                    && !nulled.contains(&join.target_input)
                    && position <= join.target_input
                    && keys[self::position(position)].iter().any(|key| {
                        _key_determinants(&on_pairs[&join.ordinal], position, key, types).is_some()
                    })
            })
            .collect();
        let outer: Vec<&&Arc<JoinInfo>> = joins
            .iter()
            .filter(|join| {
                (join.kind == AuthoredJoinKind::Left && position != join.target_input)
                    || (join.kind == AuthoredJoinKind::Right && position == join.target_input)
            })
            .collect();
        if !outer.is_empty() {
            unmatched.extend(
                outer
                    .iter()
                    .filter(|join| !skipped(join))
                    .map(|join| join.ordinal),
            );
        } else if joins.is_empty()
            || !joins.iter().all(|join| {
                join.kind == AuthoredJoinKind::Full
                    || (join.kind == AuthoredJoinKind::Right && position < join.target_input)
            })
        {
            to_match.push(position);
        }
    }
    let mut remedies: Vec<String> = Vec::new();
    if !to_match.is_empty() {
        // Grouping by such a key would pass too, but would change the
        // result's grain, so the remedy keeps the authored GROUP BY.
        let noun = if to_match.len() == 1 {
            "a unique key"
        } else {
            "unique keys"
        };
        let names: Vec<String> = to_match.iter().map(|&item| binding(item)).collect();
        remedies.push(format!("match {noun} of {} in `on`", _and_list(&names)));
    }
    if !unmatched.is_empty() {
        let joins_text: Vec<String> = info
            .joins
            .iter()
            .filter(|join| unmatched.contains(&join.ordinal))
            .map(|join| format!("JOIN {}", binding(join.target_input)))
            .collect();
        let verb = if joins_text.len() == 1 {
            "keeps"
        } else {
            "keep"
        };
        remedies.push(format!(
            "read no row that {} {verb} without a match",
            _and_list(&joins_text)
        ));
    }
    remedies.push(
        "use `any(...)` for an input that only filters rows, or aggregate in a separate query first"
            .to_owned(),
    );
    format!("{cause}; {}", remedies.join(", "))
}

/// py: `semantic/join_fanout.py:774` — whether this JOIN may repeat rows
/// whose inputs `reached` determines.
pub fn _repeats(
    ast: &Ast,
    info: &Arc<RelationJoinsInfo>,
    join: &Arc<JoinInfo>,
    factors: &BTreeSet<i64>,
    reached: &BTreeSet<i64>,
) -> bool {
    let target = reached.contains(&join.target_input);
    let read = condition_reads(ast, info, join);
    if !read.is_empty() {
        return read.iter().any(|source| reached.contains(source) != target);
    }
    factors
        .iter()
        .any(|item| *item < join.target_input && reached.contains(item))
        != target
}

/// py: `semantic/join_fanout.py:803`
pub fn _and_list(items: &[String]) -> String {
    match items {
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => panic!("tuple index out of range"),
    }
}
