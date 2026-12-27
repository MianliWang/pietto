//! Mirror of `pietto.semantic.inline_functions` (`src/pietto/semantic/inline_functions.py`, 1344 lines; Pietto 191f0eed).
//!
//! Python's `id(node)` is the [`NodeId`]: `_rebuild` keeps an unchanged
//! subtree's id and gives every rebuilt node a new one. The `ContextVar` of
//! `copy_imported` is the caller's [`ShadowScope`].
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

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, CastExpr, Definition, Expr, FieldValue, FunctionDef, Id, ModuleDeclarationKind,
    ModuleStatement, NameOrDotted, NodeId, NodeKind, Nullability, Script, Span, TypeExpr,
    WindowExpr,
};
use pietto_ast::inline_argument::InlinedArgument;
use pietto_diag::errors::Diagnostic;

use crate::_builtin_shadows::{ShadowScope, copy_imported};
use crate::semantic::analyzer::_decimal_precision_scale_fact;
use crate::semantic::constant_expressions::{
    as_float, constant_value, fold_constants, fold_expression, free_constant,
};
use crate::semantic::decimal_types::{DecimalType, Digits};
use crate::semantic::expressions::{_is_null_literal, declaring_digits};
use crate::semantic::window_stages::is_window_value;

/// py: `semantic/inline_functions.py:84`
pub const _SCALAR_TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Date",
    "Timestamp",
    "Duration",
    "Instant",
    "UUID",
];

/// py: `semantic/inline_functions.py:88` — every name a call may already
/// denote; a def never shadows one, except `concat`, which a `def concat`
/// keeps, as `def Float` does (`shadowed_builtin_names`), and the grouping flags.
pub static _RESERVED_NAMES: std::sync::LazyLock<std::collections::BTreeSet<String>> =
    std::sync::LazyLock::new(|| {
        use crate::semantic::{aggregates, catalog, window_semantics};
        catalog::BUILTIN_FUNCTIONS
            .keys()
            .map(String::as_str)
            .chain(catalog::SPECIAL_BUILTIN_FUNCTION_NAMES.iter().copied())
            .chain(aggregates::SEMANTIC_AGGREGATE_NAMES.iter().copied())
            .chain(aggregates::GROUP_TEST_AGGREGATE_NAMES.iter().copied())
            .chain(window_semantics::WINDOW_FUNCTION_NAMES.iter().copied())
            .chain(["generate_series"])
            .filter(|name| *name != "concat" && !catalog::GROUPING_FLAG_NAMES.contains(name))
            .map(str::to_owned)
            .collect()
    });

/// py: `semantic/inline_functions.py:100`
pub const _NEW_BUILTIN_RENAMES: &[(&str, &str)] = &[
    (
        "stddev",
        "Rename this def: `stddev` is now the built-in sample standard deviation aggregate, and a call to stddev always means it.",
    ),
    (
        "lpad",
        "Rename this def: `lpad` is now the built-in left pad of Text, and a call to lpad always means it.",
    ),
    (
        "add_months",
        "Rename this def: `add_months` is now the built-in month arithmetic on Date and Timestamp, and a call to add_months always means it.",
    ),
    (
        "second",
        "Rename this def: `second` is now the built-in second of a Timestamp, and a call to second always means it.",
    ),
    (
        "microsecond",
        "Rename this def: `microsecond` is now the built-in microsecond of a Timestamp, and a call to microsecond always means it.",
    ),
    (
        "quarter",
        "Rename this def: `quarter` is now the built-in quarter of a Date or Timestamp, and a call to quarter always means it.",
    ),
    (
        "weekday",
        "Rename this def: `weekday` is now the built-in day of the week of a Date or Timestamp, and a call to weekday always means it.",
    ),
    (
        "day_of_year",
        "Rename this def: `day_of_year` is now the built-in day of the year of a Date or Timestamp, and a call to day_of_year always means it.",
    ),
    (
        "iso_year",
        "Rename this def: `iso_year` is now the built-in ISO year of a Date or Timestamp, and a call to iso_year always means it.",
    ),
    (
        "iso_week",
        "Rename this def: `iso_week` is now the built-in ISO week of a Date or Timestamp, and a call to iso_week always means it.",
    ),
    (
        "months_between",
        "Rename this def: `months_between` is now the built-in count of whole months between two Dates or two Timestamps, and a call to months_between always means it.",
    ),
    (
        "microseconds",
        "Rename this def: `microseconds` is now the built-in Duration of a number of microseconds, and a call to microseconds always means it.",
    ),
    (
        "milliseconds",
        "Rename this def: `milliseconds` is now the built-in Duration of a number of milliseconds, and a call to milliseconds always means it.",
    ),
    (
        "seconds",
        "Rename this def: `seconds` is now the built-in Duration of a number of seconds, and a call to seconds always means it.",
    ),
    (
        "minutes",
        "Rename this def: `minutes` is now the built-in Duration of a number of minutes, and a call to minutes always means it.",
    ),
    (
        "hours",
        "Rename this def: `hours` is now the built-in Duration of a number of hours, and a call to hours always means it.",
    ),
    (
        "days",
        "Rename this def: `days` is now the built-in Duration of a number of days, and a call to days always means it.",
    ),
    (
        "weeks",
        "Rename this def: `weeks` is now the built-in Duration of a number of weeks, and a call to weeks always means it.",
    ),
    (
        "total_seconds",
        "Rename this def: `total_seconds` is now the built-in number of seconds of a Duration, and a call to total_seconds always means it.",
    ),
    (
        "local",
        "Rename this def: `local` is now the built-in Timestamp of an Instant in a time zone, and a call to local always means it.",
    ),
    (
        "instant",
        "Rename this def: `instant` is now the built-in Instant of a Timestamp in a time zone, and a call to instant always means it.",
    ),
    (
        "date_bin",
        "Rename this def: `date_bin` is now the built-in fixed-width bucket of a Timestamp, and a call to date_bin always means it.",
    ),
    (
        "median",
        "Rename this def: `median` is now the built-in interpolated median aggregate, and a call to median always means it.",
    ),
    (
        "quantile",
        "Rename this def: `quantile` is now the built-in interpolated quantile aggregate, and a call to quantile always means it.",
    ),
    (
        "first",
        "Rename this def: `first` is now the built-in ordered first-value aggregate, and a call to first always means it.",
    ),
    (
        "last",
        "Rename this def: `last` is now the built-in ordered last-value aggregate, and a call to last always means it.",
    ),
    (
        "now",
        "Rename this def: `now` has become the built-in UTC time of the running query, and a call to now always means it.",
    ),
    (
        "variance",
        "Rename this def: `variance` is now the built-in sample variance aggregate, and a call to variance always means it.",
    ),
    (
        "pvariance",
        "Rename this def: `pvariance` is now the built-in population variance aggregate, and a call to pvariance always means it.",
    ),
    (
        "pstdev",
        "Rename this def: `pstdev` is now the built-in population standard deviation aggregate, and a call to pstdev always means it.",
    ),
    (
        "any",
        "Rename this def: `any` is the built-in test of a relation or of a group, and a call to any always means it.",
    ),
    (
        "all",
        "Rename this def: `all` is now the built-in test of a group, and a call to all always means it.",
    ),
];

/// py: `semantic/inline_functions.py:130`
pub const _SHADOWABLE_NAMES: &[&str] = &["Decimal", "Float", "Text", "concat"];

/// py: `semantic/inline_functions.py:133`
pub const _MAX_EXPANSION_NODES: i64 = 1000;

/// py: `semantic/inline_functions.py:134`
pub const _MAX_EXPANSION_DEPTH: i64 = 64;

/// The most nodes that the expansions of one file or project add to it: those of `def` calls and
/// of two-argument `max` and `min` calls, and the outputs that the conditions of check blocks
/// read. A node takes 1 to 2 KB through emission.
pub const _MAX_EXPANDED_NODES: i64 = 1_000_000;

/// py: `semantic/inline_functions.py:137` — positions whose hand-written
/// form is a literal, a field or a window call that Pietto checks by its own
/// rule; a def call there is refused.
pub const _REFUSED_POSITIONS: &[(NodeKind, &str)] = &[
    (NodeKind::WindowExpr, "in a window computation"),
    (NodeKind::NamedWindowDeclaration, "in a window computation"),
    (
        NodeKind::TableFunctionFromClause,
        "in a table-function input",
    ),
    (NodeKind::LimitClause, "in LIMIT"),
    (NodeKind::ValuesBody, "in a VALUES row"),
    (NodeKind::SourceDef, "in a source connector"),
    (NodeKind::TypeArgument, "in a type argument"),
];

fn refused_position(kind: NodeKind) -> Option<&'static str> {
    _REFUSED_POSITIONS
        .iter()
        .find(|(item, _)| *item == kind)
        .map(|(_, position)| *position)
}

/// py: `semantic/inline_functions.py:148`
pub const _AS_TABLE_FUNCTION: &str = "as a table function";

/// py: `semantic/inline_functions.py:149`
pub const _RELATION_READS: &[NodeKind] = &[
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
];

/// py: `semantic/inline_functions.py:150`
#[allow(non_snake_case)] // Python's mapping name kept (RS-6)
pub fn _NULLABILITY(
    nullability: pietto_ast::ast_nodes::Nullability,
) -> crate::semantic::model::EffectiveNullability {
    use crate::semantic::model::EffectiveNullability;
    use pietto_ast::ast_nodes::Nullability;
    match nullability {
        Nullability::NotNull => EffectiveNullability::NonNull,
        Nullability::Nullable => EffectiveNullability::Nullable,
        Nullability::Implicit => panic!("KeyError: <Nullability.IMPLICIT: 'implicit'>"),
    }
}

/// py: `semantic/inline_functions.py:158`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefTemplate {
    pub function: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>,
    pub body: pietto_ast::ast_nodes::Expr,
    pub size: std::sync::Arc<crate::semantic::inline_functions::_Size>,
}

/// py: `semantic/inline_functions.py:168` — check every `def` and replace
/// every call to one by its expansion.
///
/// `imported` holds the defs another module declares, by the name this
/// module binds them to; their calls expand as a local def's do, and their
/// bodies are not checked again. `failed` holds, likewise, those that failed
/// their own module's checks: a call of one, or of a def that calls one,
/// adds no error, and with any of them only the defs of this module are
/// checked and nothing is inlined. Without an error, `templates_out`
/// receives each def of this module. The result normalizes unshadowed
/// `Float` calls and drops the `def` declarations; any error leaves it
/// unusable for later readers. `scope` is the caller's `builtin_shadows`
/// scope (`copy_imported`, and the typing of each def body).
///
/// # Panics
/// `AssertionError` when a def is left without a template, and what a
/// rebuilt node's `__post_init__` raises, as Python does.
pub fn inline_functions(
    ast: &mut Ast,
    scope: &ShadowScope,
    script: Id<Script>,
    occurrence_observer: Option<OccurrenceObserver<'_>>,
    imported: &IndexMap<String, Arc<DefTemplate>>,
    failed: &IndexMap<String, Id<FunctionDef>>,
    templates_out: Option<&mut IndexMap<String, Arc<DefTemplate>>>,
    expanded: &Cell<i64>,
) -> (Id<Script>, Vec<Arc<Diagnostic>>) {
    use crate::semantic::constructor_calls::normalize_float_calls;
    use crate::semantic::relationship_predicates::deferred_row_calls;

    let mut occurrence_observer = occurrence_observer;
    let (script, constructor_diagnostics) = normalize_float_calls(
        ast,
        script,
        occurrence_observer
            .as_mut()
            .map(|observer| &mut **observer as OccurrenceObserver<'_>),
        expanded,
    );
    if !constructor_diagnostics.is_empty() {
        return (script, constructor_diagnostics);
    }
    // A `def` body and argument hold their constants as one literal, as each expression does.
    let callables: BTreeSet<String> = (ast.get(script).definitions.iter())
        .filter_map(|item| match item {
            Definition::FunctionDef(id) => Some(ast.get(*id).name.clone()),
            _ => None,
        })
        .chain(imported.keys().cloned())
        .collect();
    let script = fold_constants(
        ast,
        script,
        &callables,
        occurrence_observer
            .as_mut()
            .map(|observer| &mut **observer as OccurrenceObserver<'_>),
    );
    let deferred = deferred_row_calls(ast, script);
    let definitions = ast.get(script).definitions.clone();
    if imported.is_empty()
        && !definitions
            .iter()
            .any(|item| matches!(item, Definition::FunctionDef(_)))
    {
        return (script, Vec::new());
    }
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    let mut callable_names: HashSet<String> = HashSet::new();
    let mut defined: IndexMap<String, Id<FunctionDef>> = IndexMap::new();
    for definition in &definitions {
        let name = match *definition {
            Definition::FunctionDef(id) => ast.get(id).name.clone(),
            Definition::ConstraintDef(id) => ast.get(id).name.clone(),
            Definition::DeriveDef(id) => ast.get(id).name.clone(),
            _ => continue,
        };
        if callable_names.contains(&name) {
            found.push(_diagnostic(
                ast,
                "PIE-S2001",
                &format!("Duplicate symbol name in callable namespace: {name}"),
                span_of(ast, definition.raw()),
            ));
            continue;
        }
        callable_names.insert(name.clone());
        if let Definition::FunctionDef(id) = *definition {
            defined.insert(name, id);
        }
    }
    let shapes = _shape_names(ast, script);
    let aliases = _scalar_aliases(ast, script);
    let replaced = replaced_types(ast, script);
    for &function in defined.values() {
        found.extend(_signature_diagnostics(
            ast, function, &shapes, &aliases, &replaced,
        ));
        found.extend(_body_form_diagnostics(ast, function));
    }
    found.extend(_recursion_diagnostics(ast, &defined));
    // Each imported def under the name this module calls it by (the key is
    // the name `replace(template.function, name=name)` gives it).
    let mut callable_defs: IndexMap<String, Id<FunctionDef>> = imported
        .iter()
        .map(|(name, template)| (name.clone(), template.function))
        .collect();
    callable_defs.extend(
        defined
            .iter()
            .map(|(name, function)| (name.clone(), *function)),
    );
    // A def body is walked as its expansion is, so a call in a type argument
    // is refused there too.
    let bodies: Vec<NodeId> = defined
        .values()
        .map(|function| ast.get(*function).body.raw())
        .collect();
    found.extend(_position_diagnostics(ast, &bodies, &callable_defs));
    if !found.is_empty() {
        return (script, _ordered(&found));
    }
    // A def reads each alias in its signature as the type it expands to.
    let defined: IndexMap<String, Id<FunctionDef>> = defined
        .iter()
        .map(|(name, function)| (name.clone(), _with_alias_bases(ast, *function, &aliases)))
        .collect();
    callable_defs.extend(
        defined
            .iter()
            .map(|(name, function)| (name.clone(), *function)),
    );
    // Without a template, each call of a failed def is refused unreported.
    callable_defs.extend(
        failed
            .iter()
            .map(|(name, function)| (name.clone(), *function)),
    );

    let mut templates: IndexMap<String, (Expr, Arc<_Size>)> = imported
        .iter()
        .map(|(name, template)| (name.clone(), (template.body, template.size.clone())))
        .collect();
    // Above every occurrence the script holds already, such as a comparison
    // chain's copy of an inner operand, so each copy made here is a new node.
    let occurrences = Cell::new(1 + _last_occurrence(ast, script.raw()));
    let observer = RefCell::new(occurrence_observer);
    let imported_names: BTreeSet<String> = imported.keys().cloned().collect();
    let none_deferred = BTreeSet::new();
    for function in _callee_order(ast, &defined) {
        let name = ast.get(function).name.clone();
        let mut expansion = _Expansion::new(
            &callable_defs,
            &templates,
            &mut found,
            &occurrences,
            &none_deferred,
            &imported_names,
            &observer,
            scope,
            expanded,
        );
        let body = ast.get(function).body;
        let body = expansion.expand(ast, body);
        if expansion.full {
            break;
        }
        if expansion.failed {
            continue;
        }
        // The body of a def that calls another folds with what the call stands for.
        let body = fold_expression(ast, body, false);
        let body = declared_constant(ast, body, ast.get(function).return_type);
        let size = _measure(ast, body);
        if size.nodes > _MAX_EXPANSION_NODES || size.depth > _MAX_EXPANSION_DEPTH {
            found.push(_size_diagnostic(
                ast,
                &format!("def {name}"),
                size.nodes,
                size.depth,
                span_of(ast, body.raw()),
            ));
            continue;
        }
        let before = found.len();
        _check_body(ast, scope, function, body, &mut found);
        if found.len() == before {
            // Measured once here, not at every call.
            templates.insert(name, (body, size));
        }
    }
    if !found.is_empty() || !failed.is_empty() {
        return (script, _ordered(&found));
    }
    if templates.len() != callable_defs.len() {
        // A def without a template reported why above; none is dropped
        // unchecked.
        panic!("AssertionError: Every def is checked before it is inlined.");
    }
    let others: Vec<Definition> = definitions
        .iter()
        .filter(|item| !matches!(item, Definition::FunctionDef(_)))
        .copied()
        .collect();
    let relationship_templates = ast.get(script).relationship_templates.clone();
    let roots: Vec<NodeId> = others
        .iter()
        .map(|item| item.raw())
        .chain(relationship_templates.iter().map(|item| item.raw()))
        .collect();
    found.extend(_position_diagnostics(ast, &roots, &callable_defs));
    if !found.is_empty() {
        return (script, _ordered(&found));
    }
    if let Some(templates_out) = templates_out {
        for (name, function) in &defined {
            let (body, size) = templates[name].clone();
            templates_out.insert(
                name.clone(),
                Arc::new(DefTemplate {
                    function: *function,
                    body,
                    size,
                }),
            );
        }
    }

    let mut expansion = _Expansion::new(
        &callable_defs,
        &templates,
        &mut found,
        &occurrences,
        &deferred,
        &imported_names,
        &observer,
        scope,
        expanded,
    );
    let definitions: Vec<Definition> = others
        .iter()
        .map(|item| {
            let raw = expansion.expand_tree(ast, item.raw());
            Definition::of(ast, raw).expect("an expanded definition is a definition")
        })
        .collect();
    let relationship_templates: Vec<_> = relationship_templates
        .iter()
        .map(|item| {
            let raw = expansion.expand_tree(ast, item.raw());
            ast.cast(raw).expect("an expanded template is a template")
        })
        .collect();
    if !found.is_empty() {
        return (script, _ordered(&found));
    }
    let mut node = ast.get(script).clone();
    node.definitions = definitions;
    node.relationship_templates = relationship_templates;
    let script = ast
        .push_checked(node)
        .unwrap_or_else(|error| panic!("replace() raised: {error}"));
    let mut watch = observing(&observer);
    let script = fold_constants(ast, script, &BTreeSet::new(), Some(&mut watch));
    (script, Vec::new())
}

/// A number constant `value` in a place that declares its type: beside a Float it would be a
/// Float, so a `Float` place reads it as one, and a `Decimal` one names its type.
fn declared_constant(ast: &mut Ast, value: Expr, declared: Id<TypeExpr>) -> Expr {
    match ast.get(declared).name.as_str() {
        "Float" => as_float(ast, value),
        "Decimal" if free_constant(ast, value).is_some() => decimal_of(ast, value, declared),
        _ => value,
    }
}

/// `argument` as a parameter of the type `declared` reads it; a parameter that names its digits
/// reads any argument but null as `Decimal(argument, p, s)`.
///
/// # Errors
/// What a constant needs that the digits of the parameter do not hold.
fn parameter_argument(
    ast: &mut Ast,
    argument: Expr,
    declared: Id<TypeExpr>,
) -> Result<Expr, String> {
    let (Some(digits), _) = _decimal_precision_scale_fact(ast, declared) else {
        return Ok(declared_constant(ast, argument, declared));
    };
    if _is_null_literal(ast, argument) {
        return Ok(argument);
    }
    if let Some(value) = constant_value(ast, argument)
        && let Some(needs) = value.misfit(digits.precision, digits.scale)
    {
        return Err(needs);
    }
    Ok(decimal_of(ast, argument, declared))
}

/// `value` as the `Decimal` or `Decimal(p, s)` that `declared` writes.
fn decimal_of(ast: &mut Ast, value: Expr, declared: Id<TypeExpr>) -> Expr {
    let span = span_of(ast, value.raw());
    let mut target = ast.get(declared).clone();
    target.nullability = Nullability::Implicit;
    let target = checked(ast, target);
    Expr::CastExpr(checked(
        ast,
        CastExpr {
            span,
            value,
            target,
        },
    ))
}

/// The span of the node `raw` names.
fn span_of(ast: &Ast, raw: NodeId) -> Span {
    ast.node(raw)
        .span()
        .expect("an ast_nodes Node has a span")
        .clone()
}

/// `replace(node, span=span)`.
fn replace_span(ast: &mut Ast, raw: NodeId, span: Span) -> NodeId {
    ast.replace_span(raw, span)
        .unwrap_or_else(|error| panic!("replace() raised: {error}"))
}

/// py: `semantic/inline_functions.py:329` — whether a module may not bind
/// an imported def to `name`: a built-in function's name, also one that only
/// the module's own def may keep.
pub fn reserved_import_name(name: &str) -> bool {
    _RESERVED_NAMES.contains(name) || _SHADOWABLE_NAMES.contains(&name)
}

/// py: `semantic/inline_functions.py:336` — keep only the first of equal
/// diagnostics located in a def call, a two-argument `max` or `min` call or a
/// comparison chain's inner operand. `script` is the parsed script.
pub fn drop_repeated_call_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    diagnostics: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    _drop_repeats(ast, script, diagnostics, true)
}

/// py: `semantic/inline_functions.py:358` — keep only the first of equal
/// diagnostics located in a comparison chain's inner operand, for the checks
/// that refuse a script before analysis.
pub fn drop_repeated_operand_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    diagnostics: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    _drop_repeats(ast, script, diagnostics, false)
}

/// py: `semantic/inline_functions.py:370`
pub fn _drop_repeats(
    ast: &Ast,
    script: Id<Script>,
    diagnostics: &[Arc<Diagnostic>],
    calls: bool,
) -> Vec<Arc<Diagnostic>> {
    type Range = ((i64, i64), (i64, i64));
    let distinct: HashSet<&Diagnostic> = diagnostics.iter().map(|item| &**item).collect();
    if distinct.len() == diagnostics.len() {
        return diagnostics.to_vec();
    }
    let defined: IndexMap<String, Id<FunctionDef>> = if calls {
        ast.get(script)
            .definitions
            .iter()
            .filter_map(|item| match item {
                Definition::FunctionDef(id) => Some((ast.get(*id).name.clone(), *id)),
                _ => None,
            })
            .collect()
    } else {
        IndexMap::new()
    };
    // A chain operand's copies are the parsed nodes of a nonzero occurrence;
    // the operand itself is the node of the same text that comes first.
    let copied: HashSet<_Text> = _tree_nodes(ast, script.raw())
        .into_iter()
        .filter_map(|node| ast.node(node).span())
        .filter(|span| span.occurrence != 0)
        .map(_text)
        .collect();
    // The outermost repeated text of each file; any two do not overlap or are
    // the same text.
    let mut ranges: HashMap<Option<pyvalue::PyStr>, Vec<Range>> = HashMap::new();
    let mut pending = vec![script.raw()];
    while let Some(value) = pending.pop() {
        let span = ast.node(value).span();
        if _def_call_name(ast, value, &defined).is_none()
            && !_two_value_extremum(ast, value)
            && span.is_none_or(|span| !copied.contains(&_text(span)))
        {
            pending.extend(_children(ast, value));
            continue;
        }
        let span = span.expect("a call or a copied text is a Node");
        ranges
            .entry(span.path.as_deref().cloned())
            .or_default()
            .push((
                (span.line.into(), span.column.into()),
                (span.end_line.into(), span.end_column.into()),
            ));
    }
    // Analysis does not return diagnostics in source order, so each repeat
    // is placed on its own, by a binary search over the starts.
    for spans in ranges.values_mut() {
        spans.sort_unstable();
    }
    let mut seen: HashSet<&Diagnostic> = HashSet::new();
    let mut kept: Vec<Arc<Diagnostic>> = Vec::new();
    for diagnostic in diagnostics {
        if seen.contains(&**diagnostic) {
            let location = &diagnostic.location;
            let at = (location.line, location.column);
            if let Some(spans) = ranges.get(&location.path) {
                // The last repeated text that starts at or before the diagnostic.
                let index = spans.partition_point(|(start, _)| *start <= at);
                if index > 0 && at < spans[index - 1].1 {
                    continue;
                }
            }
        }
        seen.insert(diagnostic);
        kept.push(diagnostic.clone());
    }
    kept
}

/// `_text`'s value: a span's path and range.
pub type _Text = (Option<Arc<pyvalue::PyStr>>, u32, u32, u32, u32);

/// py: `semantic/inline_functions.py:425` — the source text `span` covers,
/// the same for each of its occurrences.
pub fn _text(span: &Span) -> _Text {
    (
        span.path.clone(),
        span.line,
        span.column,
        span.end_line,
        span.end_column,
    )
}

/// py: `semantic/inline_functions.py:431` — the greatest span occurrence of
/// a node in `root`, 0 for none (ported by lane sem1 for `constructor_calls`
/// and `_asof_join`).
pub fn _last_occurrence(
    ast: &pietto_ast::ast_nodes::Ast,
    root: pietto_ast::ast_nodes::NodeId,
) -> u32 {
    _tree_nodes(ast, root)
        .into_iter()
        .filter_map(|node| ast.node(node).span())
        .map(|span| span.occurrence)
        .max()
        .unwrap_or(0)
}

/// py: `semantic/inline_functions.py:440` — replace each call to a checked
/// `def` by its body, bottom up.
pub struct _Expansion<'a, 'o> {
    pub deferred: &'a BTreeSet<NodeId>,
    /// The names of the defs that another module declares.
    pub imported: &'a BTreeSet<String>,
    pub occurrence_observer: &'a RefCell<Option<OccurrenceObserver<'o>>>,
    pub defined: &'a IndexMap<String, Id<FunctionDef>>,
    pub templates: &'a IndexMap<String, (Expr, Arc<_Size>)>,
    pub found: &'a mut Vec<Arc<Diagnostic>>,
    pub occurrences: &'a Cell<u32>,
    pub failed: bool,
    /// Each node that is or holds a call left unexpanded; a parent is marked
    /// from its children alone.
    pub unexpanded: HashSet<NodeId>,
    pub scope: &'a ShadowScope,
    /// The nodes that the expansions have added so far, over every file of a project.
    pub expanded: &'a Cell<i64>,
    /// Whether a call passed [`_MAX_EXPANDED_NODES`]: no call after it is expanded or reported.
    pub full: bool,
}

impl<'a, 'o> _Expansion<'a, 'o> {
    /// py: line 443
    pub fn new(
        defined: &'a IndexMap<String, Id<FunctionDef>>,
        templates: &'a IndexMap<String, (Expr, Arc<_Size>)>,
        found: &'a mut Vec<Arc<Diagnostic>>,
        occurrences: &'a Cell<u32>,
        deferred: &'a BTreeSet<NodeId>,
        imported: &'a BTreeSet<String>,
        occurrence_observer: &'a RefCell<Option<OccurrenceObserver<'o>>>,
        scope: &'a ShadowScope,
        expanded: &'a Cell<i64>,
    ) -> Self {
        Self {
            deferred,
            imported,
            occurrence_observer,
            defined,
            templates,
            found,
            occurrences,
            failed: false,
            unexpanded: HashSet::new(),
            scope,
            expanded,
            full: false,
        }
    }

    /// py: line 467
    pub fn expand(&mut self, ast: &mut Ast, expression: Expr) -> Expr {
        let raw = self.expand_tree(ast, expression.raw());
        Expr::of(ast, raw).expect("an expansion is an expression")
    }

    /// py: line 470
    pub fn expand_tree(&mut self, ast: &mut Ast, value: NodeId) -> NodeId {
        let mut watch = observing(self.occurrence_observer);
        _rebuild(
            ast,
            value,
            &mut |ast, original, rebuilt| self._visit(ast, original, rebuilt),
            Some(&mut watch),
        )
    }

    /// py: line 475
    pub fn _visit(&mut self, ast: &mut Ast, original: NodeId, rebuilt: NodeId) -> NodeId {
        let result = self._expand_call(ast, original, rebuilt);
        if result == rebuilt && self._holds_unexpanded(ast, rebuilt) {
            self.unexpanded.insert(rebuilt);
        }
        result
    }

    /// py: line 481
    pub fn _holds_unexpanded(&self, ast: &Ast, node: NodeId) -> bool {
        _children(ast, node)
            .iter()
            .any(|child| self.unexpanded.contains(child))
    }

    /// py: line 491
    pub fn _refuse(&mut self, call: Id<CallExpr>) -> NodeId {
        self.failed = true;
        self.unexpanded.insert(call.raw());
        call.raw()
    }

    /// py: line 496
    pub fn _expand_call(&mut self, ast: &mut Ast, original: NodeId, rebuilt: NodeId) -> NodeId {
        use crate::semantic::aggregates::INTERNAL_ORDER_ONLY;

        if self.deferred.contains(&original) {
            return rebuilt;
        }
        let Some(call) = ast.cast::<CallExpr>(rebuilt) else {
            return rebuilt;
        };
        let NameOrDotted::NameExpr(callee) = ast.get(call).callee else {
            return rebuilt;
        };
        // The key is the def's name (an imported or failed def is renamed to it).
        let name = ast.get(callee).name.clone();
        let Some(&function) = self.defined.get(&name) else {
            return rebuilt;
        };
        if self.full {
            return self._refuse(call);
        }
        let call_span = ast.get(call).span.clone();
        // Syntax admission knows the spelling `total`. Only after binding
        // can we tell that this call names a def, which takes no group keys.
        if let Some(by) = ast.get(call).by {
            self.found.push(_diagnostic(
                ast,
                "PIE-S2908",
                pietto_ast::syntax_admission::BY_OUTSIDE_TOTAL,
                ast.get(by).span.clone(),
            ));
            return self._refuse(call);
        }
        if !ast.get(call).aggregate_order_by.is_empty() {
            self._refuse(call);
            self.found.push(_diagnostic(
                ast,
                "PIE-S2104",
                INTERNAL_ORDER_ONLY,
                call_span,
            ));
            return rebuilt;
        }
        let Some((template, size)) = self.templates.get(&name).cloned() else {
            // The callee failed its own checks, which reported it.
            return self._refuse(call);
        };
        let arguments = ast.get(call).arguments.clone();
        if arguments
            .iter()
            .any(|argument| self.unexpanded.contains(&argument.raw()))
        {
            // An inner call failed and reported why.
            return self._refuse(call);
        }
        let parameters = ast.get(function).parameters.clone();
        if arguments.len() != parameters.len() {
            self._refuse(call);
            self.found.push(_diagnostic(
                ast,
                "PIE-S2395",
                &format!(
                    "Invalid arguments for def {name}: expected {}, got {}",
                    parameters.len(),
                    arguments.len()
                ),
                call_span,
            ));
            return rebuilt;
        }
        let reads: Vec<(usize, String)> = parameters
            .iter()
            .zip(&arguments)
            .enumerate()
            .filter(|(_, (_, argument))| {
                _tree_nodes(ast, argument.raw())
                    .into_iter()
                    .any(|node| _RELATION_READS.contains(&ast.kind(node)))
            })
            .map(|(index, (parameter, _))| (index + 1, ast.get(*parameter).name.clone()))
            .collect();
        if !reads.is_empty() {
            // A relation read's SQL alias follows its source position, which
            // a body that repeats or reorders its parameters would change.
            self._refuse(call);
            for (position, parameter) in reads {
                self.found.push(_diagnostic(
                    ast,
                    "PIE-S2395",
                    &format!(
                        "Invalid argument for def {name} at position {position} ({parameter}): an argument cannot read a relation (exists, scalar or in) yet"
                    ),
                    call_span.clone(),
                ));
            }
            return rebuilt;
        }
        // Each argument carries the parameter it must fit, so wherever its
        // expansion is typed, the argument is checked against it.
        let mut annotated_arguments: IndexMap<String, Expr> = IndexMap::new();
        for (index, (parameter, argument)) in parameters.iter().zip(&arguments).enumerate() {
            let declared = ast.get(*parameter).r#type;
            let argument = match parameter_argument(ast, *argument, declared) {
                Ok(argument) => argument,
                Err(needs) => {
                    let parameter = &ast.get(*parameter).name;
                    let message = format!(
                        "Invalid argument for def {name} at position {} ({parameter}): it {needs}",
                        index + 1
                    );
                    let span = span_of(ast, argument.raw());
                    let refusal = _diagnostic(ast, "PIE-S2395", &message, span);
                    self.found
                        .push(declaring_digits(ast, refusal, &needs, declared));
                    return self._refuse(call);
                }
            };
            let parameter = ast.get(*parameter);
            let type_expr = ast.get(parameter.r#type);
            let slot = InlinedArgument {
                call: call_span.clone(),
                function: name.clone(),
                position: u32::try_from(index + 1).expect("a call has under 2**32 arguments"),
                parameter: parameter.name.clone(),
                type_name: type_expr.name.clone(),
                nullable: type_expr.nullability == Nullability::Nullable,
            };
            let parameter_name = parameter.name.clone();
            let annotated = ast.with_inlined_argument(argument, slot);
            if let Some(observer) = self.occurrence_observer.borrow_mut().as_mut() {
                observer(ast, argument.raw(), annotated.raw());
            }
            annotated_arguments.insert(parameter_name, annotated);
        }
        let (mut nodes, mut depth, mut written) = (size.nodes, size.depth, 0);
        for (parameter, argument) in &annotated_arguments {
            let (uses, deepest) = size.names.get(parameter).copied().unwrap_or((0, 0));
            let argument_size = _measure(ast, *argument);
            nodes += uses * (argument_size.nodes - 1);
            // The first use of an argument is the argument itself.
            written += uses.min(1) * argument_size.nodes;
            depth = std::cmp::max(depth, deepest + argument_size.depth - 1);
        }
        if nodes > _MAX_EXPANSION_NODES || depth > _MAX_EXPANSION_DEPTH {
            self._refuse(call);
            self.found.push(_size_diagnostic(
                ast,
                &format!("def {name}"),
                nodes,
                depth,
                call_span,
            ));
            return rebuilt;
        }
        if !_expands(self.expanded, nodes - written) {
            self.full = true;
            self.found
                .push(_total_diagnostic(ast, &format!("def {name}"), call_span));
            return self._refuse(call);
        }
        let called = span_of(ast, callee.raw());
        let mut substitute = _substitution(
            ast,
            annotated_arguments,
            template,
            call_span,
            called,
            self.occurrences,
            self.occurrence_observer,
            self.imported.contains(&name),
            self.scope,
        );
        let mut watch = observing(self.occurrence_observer);
        _rebuild(ast, template.raw(), &mut substitute, Some(&mut watch))
    }
}

/// The observer `_rebuild` is given: the one shared observer, if any, each
/// rebuild of an expansion reports to (Python passes the same callable).
fn observing<'r, 'o>(
    observer: &'r RefCell<Option<OccurrenceObserver<'o>>>,
) -> impl FnMut(&Ast, NodeId, NodeId) + 'r {
    move |ast, original, result| {
        if let Some(observer) = observer.borrow_mut().as_mut() {
            observer(ast, original, result);
        }
    }
}

/// py: `semantic/inline_functions.py:609`
pub fn _size_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    subject: &str,
    nodes: i64,
    depth: i64,
    span: pietto_ast::ast_nodes::Span,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    _diagnostic(
        ast,
        "PIE-S2399",
        &format!(
            "The expansion of {subject} has {nodes} expression nodes nested {depth} deep; an expansion, with its arguments, has at most {_MAX_EXPANSION_NODES} nodes nested at most {_MAX_EXPANSION_DEPTH} deep"
        ),
        span,
    )
}

/// Counts the `nodes` that an expansion adds; false, and not counted, where they would pass
/// [`_MAX_EXPANDED_NODES`].
pub fn _expands(expanded: &Cell<i64>, nodes: i64) -> bool {
    let total = expanded.get().saturating_add(nodes);
    let fits = total <= _MAX_EXPANDED_NODES;
    if fits {
        expanded.set(total);
    }
    fits
}

/// The expansion of `subject` passes [`_MAX_EXPANDED_NODES`].
pub fn _total_diagnostic(ast: &Ast, subject: &str, span: Span) -> Arc<Diagnostic> {
    _diagnostic(
        ast,
        "PIE-S2399",
        &format!(
            "With the expansion of {subject}, the def, max and min calls and the check conditions of this input add more than {_MAX_EXPANDED_NODES} expression nodes, the most that one file or project may add"
        ),
        span,
    )
}

/// py: `semantic/inline_functions.py:621` — put each argument in place of
/// its parameter.
///
/// Every node keeps a real location: the expansion and every other body
/// node are at the call, and an argument, also when the body uses it again,
/// is at its own text. The nodes that a `max(a, b)` or `min(a, b)` call
/// writes no text for stay outside its arguments' text, at `called`, the
/// def's name (`written_extremum`). A copy differs from the original only in
/// an internal span `occurrence`. A body node of an `imported` def, and each
/// copy of one, stays bound in the module that declares it (`copy_imported`).
pub fn _substitution<'a, 'o>(
    ast: &Ast,
    arguments: IndexMap<String, Expr>,
    template: Expr,
    call: Span,
    called: Span,
    occurrences: &'a Cell<u32>,
    occurrence_observer: &'a RefCell<Option<OccurrenceObserver<'o>>>,
    imported: bool,
    scope: &'a ShadowScope,
) -> impl FnMut(&mut Ast, NodeId, NodeId) -> NodeId + 'a {
    use crate::semantic::constructor_calls::written_extremum;
    use pietto_ast::ast_nodes::{ConditionalExpr, NameExpr};

    let mut used: HashSet<String> = HashSet::new();
    let unwritten: HashSet<NodeId> = _tree_nodes(ast, template.raw())
        .into_iter()
        .filter_map(|node| ast.cast::<ConditionalExpr>(node))
        .filter_map(|node| written_extremum(ast, node))
        .flat_map(|written| written.3)
        .map(Expr::raw)
        .collect();
    move |ast: &mut Ast, original: NodeId, rebuilt: NodeId| -> NodeId {
        if let Some(name) = ast.cast::<NameExpr>(original) {
            let name = ast.get(name).name.clone();
            if let Some(&argument) = arguments.get(&name) {
                if used.insert(name) {
                    return argument.raw();
                }
                let mut watch = observing(occurrence_observer);
                return _rebuild(
                    ast,
                    argument.raw(),
                    &mut |ast, original, copy| copied(ast, scope, occurrences, original, copy),
                    Some(&mut watch),
                );
            }
        }
        let copy = if original == template.raw() && Expr::of(ast, rebuilt).is_some() {
            replace_span(ast, rebuilt, call.clone())
        } else if unwritten.contains(&original) {
            occurrence(ast, occurrences, rebuilt, &called)
        } else if ast.node(rebuilt).span().is_some() {
            occurrence(ast, occurrences, rebuilt, &call)
        } else {
            return rebuilt;
        };
        copy_imported(scope, ast, original, span_of(ast, copy), imported);
        copy
    }
}

/// `occurrence` of `_substitution`: `node` at `span`, as its next copy.
fn occurrence(ast: &mut Ast, occurrences: &Cell<u32>, node: NodeId, span: &Span) -> NodeId {
    let next = occurrences.get();
    occurrences.set(next + 1);
    replace_span(
        ast,
        node,
        Span {
            occurrence: next,
            ..span.clone()
        },
    )
}

/// `copied` of `_substitution`: each node of a repeated argument as a new
/// occurrence of its own text.
fn copied(
    ast: &mut Ast,
    scope: &ShadowScope,
    occurrences: &Cell<u32>,
    original: NodeId,
    copy: NodeId,
) -> NodeId {
    // Window frames and their bounds are AST values without a span.
    let Some(span) = ast.node(copy).span().cloned() else {
        return copy;
    };
    let new = occurrence(ast, occurrences, copy, &span);
    copy_imported(scope, ast, original, span_of(ast, new), false);
    let Some(mut expression) = Expr::of(ast, new) else {
        return new;
    };
    // An inner call's argument keeps the parameter it must fit.
    let original = Expr::of(ast, original).expect("a copy keeps its class");
    for slot in ast.inlined_arguments(original).to_vec() {
        expression = ast.with_inlined_argument(expression, slot);
    }
    expression.raw()
}

/// `occurrence_observer(ast, original, result)` of [`_rebuild`].
pub type OccurrenceObserver<'a> = &'a mut dyn FnMut(
    &pietto_ast::ast_nodes::Ast,
    pietto_ast::ast_nodes::NodeId,
    pietto_ast::ast_nodes::NodeId,
);

/// py: `semantic/inline_functions.py:697` — rebuild an AST bottom up without
/// recursion; `visit(ast, original, rebuilt)` may replace each node.
/// Unchanged subtrees keep their identity.
///
/// Python's tuples are not values here (a changed field is a new `Vec` in
/// the rebuilt node), so `occurrence_observer` sees nodes only; every
/// Python observer ignores the tuples it is shown.
///
/// # Panics
/// When a rebuilt node's `__post_init__` raises, as `replace()` would.
pub fn _rebuild(
    ast: &mut pietto_ast::ast_nodes::Ast,
    root: pietto_ast::ast_nodes::NodeId,
    visit: &mut dyn FnMut(
        &mut pietto_ast::ast_nodes::Ast,
        pietto_ast::ast_nodes::NodeId,
        pietto_ast::ast_nodes::NodeId,
    ) -> pietto_ast::ast_nodes::NodeId,
    mut occurrence_observer: Option<OccurrenceObserver<'_>>,
) -> pietto_ast::ast_nodes::NodeId {
    let mut children = Vec::new();
    let mut done: Vec<NodeId> = Vec::new();
    let mut pending = vec![(root, None)];
    while let Some((value, start)) = pending.pop() {
        let Some(start) = start else {
            let start = children.len();
            append_children(ast, value, &mut children);
            pending.push((value, Some(start)));
            pending.extend(children[start..].iter().rev().map(|&child| (child, None)));
            continue;
        };
        // Each child leaves one result in field order and removes its own children.
        let originals = &children[start..];
        let first = done.len() - originals.len();
        let rebuilt_children = &done[first..];
        let rebuilt = if rebuilt_children == originals {
            value
        } else {
            let mut next = rebuilt_children.iter().copied();
            let kind = ast.kind(value);
            ast.replace_children(value, &mut |field, old| {
                if is_callee(kind, field) {
                    old
                } else {
                    next.next().expect("one rebuilt child per child")
                }
            })
            .unwrap_or_else(|error| panic!("replace() raised: {error}"))
        };
        children.truncate(start);
        done.truncate(first);
        let result = visit(ast, value, rebuilt);
        if let Some(observer) = occurrence_observer.as_mut() {
            observer(ast, value, result);
        }
        done.push(result);
    }
    let [result] = done[..] else {
        unreachable!("one root")
    };
    result
}

/// py: `semantic/inline_functions.py:744` — the child nodes `_rebuild`
/// visits, in field order (tuples flattened).
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _children(
    ast: &pietto_ast::ast_nodes::Ast,
    value: pietto_ast::ast_nodes::NodeId,
) -> Vec<pietto_ast::ast_nodes::NodeId> {
    let mut out = Vec::new();
    append_children(ast, value, &mut out);
    out
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn append_children(ast: &Ast, value: NodeId, out: &mut Vec<NodeId>) {
    fn flatten(value: FieldValue, out: &mut Vec<NodeId>) {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => out.push(raw),
            FieldValue::Tuple(items) => {
                for item in items {
                    flatten(item, out);
                }
            }
        }
    }

    let node = ast.node(value);
    let kind = node.kind();
    node.visit_fields(&mut |name, field| {
        if !is_callee(kind, name) {
            flatten(field, out);
        }
    });
}

/// A called name is never a value, so a parameter of the same name cannot replace it.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn is_callee(kind: NodeKind, field: &str) -> bool {
    kind == NodeKind::CallExpr && field == "callee"
}

/// py: `semantic/inline_functions.py:764` — `root` and every AST node below it
/// that `_rebuild` visits, in source order: a cast's type arguments and a
/// window's specification too. (Python caches a script's walk on the script;
/// the walk is the same.)
pub fn _tree_nodes(
    ast: &pietto_ast::ast_nodes::Ast,
    root: pietto_ast::ast_nodes::NodeId,
) -> Vec<pietto_ast::ast_nodes::NodeId> {
    _walk(ast, root)
}

/// py: `semantic/inline_functions.py:779`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _walk(
    ast: &pietto_ast::ast_nodes::Ast,
    root: pietto_ast::ast_nodes::NodeId,
) -> Vec<pietto_ast::ast_nodes::NodeId> {
    let mut found = Vec::new();
    let mut pending = vec![root];
    while let Some(value) = pending.pop() {
        found.push(value);
        let start = pending.len();
        append_children(ast, value, &mut pending);
        pending[start..].reverse();
    }
    found
}

/// py: `semantic/inline_functions.py:793`
pub fn _two_value_extremum(ast: &Ast, node: NodeId) -> bool {
    let Some(call) = ast.cast::<CallExpr>(node) else {
        return false;
    };
    let call = ast.get(call);
    matches!(call.callee, NameOrDotted::NameExpr(callee)
        if matches!(ast.get(callee).name.as_str(), "max" | "min"))
        && call.arguments.len() == 2
}

/// py: `semantic/inline_functions.py:802`
pub fn _def_call_name(
    ast: &Ast,
    node: NodeId,
    defined: &IndexMap<String, Id<FunctionDef>>,
) -> Option<String> {
    let call = ast.cast::<CallExpr>(node)?;
    let NameOrDotted::NameExpr(callee) = ast.get(call).callee else {
        return None;
    };
    let name = &ast.get(callee).name;
    defined.contains_key(name).then(|| name.clone())
}

/// py: `semantic/inline_functions.py:809`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _Size {
    pub nodes: i64,
    pub depth: i64,
    pub names: indexmap::IndexMap<String, (i64, i64)>,
}

/// py: `semantic/inline_functions.py:818`
pub fn _measure(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
) -> std::sync::Arc<crate::semantic::inline_functions::_Size> {
    let (mut nodes, mut depth) = (0, 0);
    let mut names: indexmap::IndexMap<String, (i64, i64)> = indexmap::IndexMap::new();
    let mut pending = vec![(expression, 1)];
    while let Some((node, level)) = pending.pop() {
        nodes += 1;
        depth = std::cmp::max(depth, level);
        if let pietto_ast::ast_nodes::Expr::NameExpr(id) = node {
            let (uses, deepest) = names.entry(ast.get(id).name.clone()).or_insert((0, 0));
            *uses += 1;
            *deepest = std::cmp::max(*deepest, level);
        }
        pending.extend(
            _expression_children(ast, node)
                .into_iter()
                .map(|child| (child, level + 1)),
        );
    }
    std::sync::Arc::new(_Size {
        nodes,
        depth,
        names,
    })
}

/// py: `semantic/inline_functions.py:833`
pub fn _expression_children(
    ast: &pietto_ast::ast_nodes::Ast,
    node: pietto_ast::ast_nodes::Expr,
) -> Vec<pietto_ast::ast_nodes::Expr> {
    let mut found = Vec::new();
    let mut pending: Vec<pietto_ast::ast_nodes::NodeId> = _children(ast, node.raw());
    pending.reverse();
    while let Some(value) = pending.pop() {
        if let Some(expression) = pietto_ast::ast_nodes::Expr::of(ast, value) {
            found.push(expression);
        } else {
            pending.extend(_children(ast, value).into_iter().rev());
        }
    }
    found
}

/// py: `semantic/inline_functions.py:849` — local shapes and imported
/// shapes, which name row types.
pub fn _shape_names(ast: &Ast, script: Id<Script>) -> BTreeSet<String> {
    let script = ast.get(script);
    let mut names = BTreeSet::new();
    for definition in &script.definitions {
        if let Definition::ShapeDef(id) = definition {
            names.insert(ast.get(*id).name.clone());
        }
    }
    for statement in &script.module_statements {
        if let ModuleStatement::ImportStatement(id) = statement {
            for item in &ast.get(*id).items {
                let item = ast.get(*item);
                if item.declaration_kind == ModuleDeclarationKind::Shape {
                    names.insert(match &item.local_name {
                        Some(name) if !name.is_empty() => name.clone(),
                        _ => item.exported_name.clone(),
                    });
                }
            }
        }
    }
    names
}

/// The names of built-in types that the file declares or imports as types of its own.
fn replaced_types(ast: &Ast, script: Id<Script>) -> Vec<&'static str> {
    let script = ast.get(script);
    let declares = |name: &str| {
        (script.definitions.iter()).any(|definition| match definition {
            Definition::TypeDef(id) => ast.get(*id).name == name,
            Definition::EnumDef(id) => ast.get(*id).name == name,
            Definition::ShapeDef(id) => ast.get(*id).name == name,
            _ => false,
        }) || (script.module_statements.iter()).any(|statement| match statement {
            ModuleStatement::ImportStatement(id) => ast.get(*id).items.iter().any(|item| {
                let item = ast.get(*item);
                let local = item.local_name.as_deref().filter(|name| !name.is_empty());
                matches!(
                    item.declaration_kind,
                    ModuleDeclarationKind::Type
                        | ModuleDeclarationKind::Enum
                        | ModuleDeclarationKind::Shape
                ) && local.unwrap_or(&item.exported_name) == name
            }),
            _ => false,
        })
    };
    (crate::semantic::catalog::REPLACEABLE_TYPE_NAMES
        .iter()
        .copied())
    .filter(|name| declares(name))
    .collect()
}

/// py: `semantic/inline_functions.py:870`
pub fn _scalar_aliases(
    ast: &pietto_ast::ast_nodes::Ast,
    script: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>,
) -> indexmap::IndexMap<String, String> {
    use pietto_ast::ast_nodes::{Definition, ModuleStatement};
    use std::collections::{HashMap, HashSet};
    let replaced = replaced_types(ast, script);
    let script = ast.get(script);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for definition in &script.definitions {
        if let Definition::TypeDef(id) = definition {
            *counts.entry(ast.get(*id).name.as_str()).or_default() += 1;
        }
    }
    let mut imported: HashSet<&str> = HashSet::new();
    for statement in &script.module_statements {
        if let ModuleStatement::ImportStatement(id) = statement {
            for item in &ast.get(*id).items {
                let item = ast.get(*item);
                imported.insert(match &item.local_name {
                    Some(name) if !name.is_empty() => name.as_str(),
                    _ => item.exported_name.as_str(),
                });
            }
        }
    }
    let mut aliases: indexmap::IndexMap<
        &str,
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeDef>,
    > = indexmap::IndexMap::new();
    for definition in &script.definitions {
        if let Definition::TypeDef(id) = definition {
            let name = ast.get(*id).name.as_str();
            if counts[name] == 1 && !imported.contains(name) {
                aliases.insert(name, *id);
            }
        }
    }
    // Each alias is walked once: a chain stops at an alias already decided.
    let mut decided: indexmap::IndexMap<String, Option<String>> = indexmap::IndexMap::new();
    for name in aliases.keys() {
        let mut chain: indexmap::IndexSet<String> = indexmap::IndexSet::new();
        let mut current: Option<String> = Some((*name).to_owned());
        while let Some(name) = current.clone()
            && let Some(alias) = aliases.get(name.as_str())
            && !decided.contains_key(&name)
            && !chain.contains(&name)
        {
            chain.insert(name);
            let alias = ast.get(*alias);
            let base = ast.get(alias.base);
            current =
                (alias.ensures.is_empty() && base.arguments.is_empty()).then(|| base.name.clone());
        }
        let base = match &current {
            None => None,
            Some(current) if chain.contains(current) => None,
            Some(current) => match decided.get(current) {
                Some(base) => base.clone(),
                None => (_SCALAR_TYPES.contains(&current.as_str())
                    && !replaced.contains(&current.as_str()))
                .then(|| current.clone()),
            },
        };
        for name in chain {
            decided.insert(name, base.clone());
        }
    }
    decided
        .into_iter()
        .filter_map(|(name, base)| base.map(|base| (name, base)))
        .collect()
}

/// py: `semantic/inline_functions.py:912` — `function` with each alias in
/// its signature read as the type it expands to (a new `FunctionDef`, its
/// body shared, as `replace()` builds it).
pub fn _with_alias_bases(
    ast: &mut Ast,
    function: Id<FunctionDef>,
    aliases: &IndexMap<String, String>,
) -> Id<FunctionDef> {
    fn base(
        ast: &mut Ast,
        type_expr: Id<TypeExpr>,
        aliases: &IndexMap<String, String>,
    ) -> Id<TypeExpr> {
        let Some(name) = aliases.get(&ast.get(type_expr).name) else {
            return type_expr;
        };
        let mut node = ast.get(type_expr).clone();
        node.name = name.clone();
        checked(ast, node)
    }

    let mut node = ast.get(function).clone();
    node.parameters = node
        .parameters
        .iter()
        .map(|parameter| {
            let mut parameter = ast.get(*parameter).clone();
            parameter.r#type = base(ast, parameter.r#type, aliases);
            checked(ast, parameter)
        })
        .collect();
    node.return_type = base(ast, node.return_type, aliases);
    checked(ast, node)
}

/// A node `replace()` builds, its `__post_init__` checked.
fn checked<T: pietto_ast::ast_nodes::AstNode>(ast: &mut Ast, node: T) -> Id<T> {
    ast.push_checked(node)
        .unwrap_or_else(|error| panic!("replace() raised: {error}"))
}

/// py: `semantic/inline_functions.py:927`
pub fn _signature_diagnostics(
    ast: &Ast,
    function: Id<FunctionDef>,
    shapes: &BTreeSet<String>,
    aliases: &IndexMap<String, String>,
    replaced: &[&str],
) -> Vec<Arc<Diagnostic>> {
    let node = ast.get(function);
    let mut found = Vec::new();
    if _RESERVED_NAMES.contains(&node.name) {
        let suggestion = _NEW_BUILTIN_RENAMES
            .iter()
            .find(|(name, _)| *name == node.name)
            .map(|(_, suggestion)| (*suggestion).to_owned());
        found.push(Arc::new(crate::py::diagnostic(
            &node.span,
            "PIE-S2398",
            pietto_diag::errors::Severity::Error,
            format!(
                "Def {} has the name of a built-in function; a def cannot shadow one",
                node.name
            ),
            suggestion,
        )));
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for parameter in &node.parameters {
        let parameter = ast.get(*parameter);
        if seen.contains(parameter.name.as_str()) {
            found.push(_diagnostic(
                ast,
                "PIE-S2001",
                &format!(
                    "Duplicate parameter name in def {}: {}",
                    node.name, parameter.name
                ),
                parameter.span.clone(),
            ));
        }
        seen.insert(&parameter.name);
        found.extend(_type_diagnostics(
            ast,
            function,
            parameter.r#type,
            &format!("parameter {}", parameter.name),
            shapes,
            aliases,
            replaced,
        ));
    }
    found.extend(_type_diagnostics(
        ast,
        function,
        node.return_type,
        "result",
        shapes,
        aliases,
        replaced,
    ));
    found
}

/// py: `semantic/inline_functions.py:968`
pub fn _type_diagnostics(
    ast: &Ast,
    function: Id<FunctionDef>,
    type_expr: Id<TypeExpr>,
    role: &str,
    shapes: &BTreeSet<String>,
    aliases: &IndexMap<String, String>,
    replaced: &[&str],
) -> Vec<Arc<Diagnostic>> {
    let node = ast.get(type_expr);
    let builtin =
        _SCALAR_TYPES.contains(&node.name.as_str()) && !replaced.contains(&node.name.as_str());
    if (builtin || aliases.contains_key(&node.name)) && node.arguments.is_empty() {
        return Vec::new();
    }
    let parameter = role != "result";
    if parameter && node.name == "Decimal" {
        return (_decimal_precision_scale_fact(ast, type_expr).1)
            .into_iter()
            .collect();
    }
    let name = &ast.get(function).name;
    let message = if shapes.contains(&node.name) {
        format!(
            "Def {name} {role} has row type {}; row-typed def parameters and results are not available yet",
            node.name
        )
    } else {
        let written = if node.arguments.is_empty() {
            node.name.clone()
        } else {
            format!("{}(...)", node.name)
        };
        let (last, rest) = _SCALAR_TYPES.split_last().expect("scalar types");
        format!(
            "Def {name} {role} has type {written}; a def parameter or result type is exactly {} or {last}, without arguments, or an alias of one declared in this file without arguments or `ensure`; a parameter may also be a Decimal(p, s)",
            rest.join(", ")
        )
    };
    vec![_diagnostic(ast, "PIE-S2397", &message, node.span.clone())]
}

/// py: `semantic/inline_functions.py:995` — a def body is one scalar
/// expression over its parameters; every parameter appears in it, so every
/// argument is checked at its call.
pub fn _body_form_diagnostics(ast: &Ast, function: Id<FunctionDef>) -> Vec<Arc<Diagnostic>> {
    use crate::semantic::aggregates::semantic_aggregate_call_name;

    let node = ast.get(function);
    let mut found = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    // Every node the expansion visits, a cast's type arguments among them.
    for raw in _tree_nodes(ast, node.body.raw()) {
        let Some(expression) = Expr::of(ast, raw) else {
            continue;
        };
        let form = match expression {
            Expr::NameExpr(id) => {
                used.insert(ast.get(id).name.clone());
                None
            }
            Expr::DottedNameExpr(id) => Some(format!(
                "the qualified name {}",
                ast.get(id).parts.join(".")
            )),
            _ => semantic_aggregate_call_name(ast, expression)
                .map(|name| format!("the aggregate {name}")),
        };
        // A window call cannot be written in a body (PIE-P1000), and the
        // admission gate refuses a relation read there (PIE-S2348 to PIE-S2350).
        if let Some(form) = form {
            found.push(_diagnostic(
                ast,
                "PIE-S2397",
                &format!(
                    "Def {} body uses {form}; a def body reads only its parameters and calls scalar functions",
                    node.name
                ),
                span_of(ast, raw),
            ));
        }
    }
    for parameter in &node.parameters {
        let parameter = ast.get(*parameter);
        if !used.contains(&parameter.name) {
            found.push(_diagnostic(
                ast,
                "PIE-S2397",
                &format!(
                    "Def {} parameter {} is not used in its body; every parameter must be used",
                    node.name, parameter.name
                ),
                parameter.span.clone(),
            ));
        }
    }
    found
}

/// py: `semantic/inline_functions.py:1036` — refuse a def call where the
/// hand-written form must be a literal, a field or a window call: inside a
/// window computation, as a table function or in its input, LIMIT, a VALUES
/// row, a source connector, a type argument, and the ORDER BY of a grouped
/// relation. The innermost such position names the refusal.
pub fn _position_diagnostics(
    ast: &Ast,
    roots: &[NodeId],
    defined: &IndexMap<String, Id<FunctionDef>>,
) -> Vec<Arc<Diagnostic>> {
    let mut found = Vec::new();
    let mut pending: Vec<(FieldValue, Option<&'static str>)> = roots
        .iter()
        .map(|root| (FieldValue::Node(*root), None))
        .collect();
    while let Some((value, position)) = pending.pop() {
        let raw = match value {
            FieldValue::Leaf => continue,
            FieldValue::Tuple(items) => {
                pending.extend(items.into_iter().map(|item| (item, position)));
                continue;
            }
            FieldValue::Node(raw) => raw,
        };
        let kind = ast.kind(raw);
        let mut position = refused_position(kind).or(position);
        if let Some(at) = position
            && let Some(name) = _def_call_name(ast, raw, defined)
        {
            found.push(_diagnostic(
                ast,
                "PIE-S2397",
                &format!("A def call is not available {at}: {name}"),
                span_of(ast, raw),
            ));
            continue;
        }
        if position == Some(_AS_TABLE_FUNCTION) {
            // The table function's own arguments are its input.
            position = refused_position(NodeKind::TableFunctionFromClause);
        }
        if let Some(window) = ast.cast::<WindowExpr>(raw) {
            let window = ast.get(window);
            if let Some(name) = _def_call_name(ast, window.call.raw(), defined) {
                found.push(_diagnostic(
                    ast,
                    "PIE-S2397",
                    &format!("A def call is not available in a window computation: {name}"),
                    span_of(ast, window.call.raw()),
                ));
                continue;
            }
            pending.push((FieldValue::Node(window.spec.raw()), position));
            // A value is a value of the row; an offset, a count and a position are literals.
            for (index, argument) in ast.get(window.call).arguments.iter().enumerate() {
                let value = is_window_value(&window.identity.name, index);
                let label = position.filter(|_| !value);
                pending.push((FieldValue::Node(argument.raw()), label));
            }
            continue;
        }
        let fields = ast.fields(raw);
        let body = matches!(
            kind,
            NodeKind::TableDef | NodeKind::QueryDef | NodeKind::SelectBody
        );
        let grouped = body
            && fields.iter().any(|(name, value)| {
                *name == "group_by_clause" && !matches!(value, FieldValue::Leaf)
            });
        for (name, child) in fields {
            if kind == NodeKind::CallExpr && name == "callee" {
                continue;
            }
            let label = if kind == NodeKind::TableFunctionFromClause && name == "call" {
                Some(_AS_TABLE_FUNCTION)
            } else if kind == NodeKind::WindowSpec && matches!(name, "partition_by" | "order_by") {
                None
            } else if name == "order_by_clause" && grouped {
                Some("in the ORDER BY of a grouped relation")
            } else {
                position
            };
            pending.push((child, label));
        }
    }
    found
}

/// py: `semantic/inline_functions.py:1088` — the defs `function` calls, in
/// body source order, once each.
pub fn _calls(
    ast: &Ast,
    function: Id<FunctionDef>,
    defined: &IndexMap<String, Id<FunctionDef>>,
) -> Vec<String> {
    let mut callees: indexmap::IndexSet<String> = indexmap::IndexSet::new();
    for node in _tree_nodes(ast, ast.get(function).body.raw()) {
        if let Some(name) = _def_call_name(ast, node, defined) {
            callees.insert(name);
        }
    }
    callees.into_iter().collect()
}

/// py: `semantic/inline_functions.py:1098` — one error per recursive group
/// of defs, at its first def in source order, naming a shortest call path
/// from it back to itself.
pub fn _recursion_diagnostics(
    ast: &Ast,
    defined: &IndexMap<String, Id<FunctionDef>>,
) -> Vec<Arc<Diagnostic>> {
    let edges: IndexMap<String, Vec<String>> = defined
        .iter()
        .map(|(name, function)| (name.clone(), _calls(ast, *function, defined)))
        .collect();
    let mut found = Vec::new();
    for group in _call_groups(&edges) {
        let name = group
            .iter()
            .min_by_key(|name| defined.get_index_of(name.as_str()))
            .expect("a group holds a def")
            .clone();
        if group.len() == 1 && !edges[&name].contains(&name) {
            continue;
        }
        let path = _shortest_cycle(&name, &edges, &group);
        found.push(_diagnostic(
            ast,
            "PIE-S2396",
            &format!(
                "Recursive def calls are not available: {}",
                path.join(" -> ")
            ),
            ast.get(defined[&name]).span.clone(),
        ));
    }
    found
}

/// py: `semantic/inline_functions.py:1120` — the strongly connected groups
/// of the call graph, by one iterative Tarjan pass.
pub fn _call_groups(edges: &IndexMap<String, Vec<String>>) -> Vec<BTreeSet<String>> {
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut low: HashMap<&str, usize> = HashMap::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut on_stack: HashSet<&str> = HashSet::new();
    let mut groups = Vec::new();
    for root in edges.keys() {
        if index.contains_key(root.as_str()) {
            continue;
        }
        let mut work: Vec<(&str, usize)> = vec![(root, 0)];
        while let Some(&(name, position)) = work.last() {
            if position == 0 {
                let next = index.len();
                index.insert(name, next);
                low.insert(name, next);
                stack.push(name);
                on_stack.insert(name);
            }
            let callees = &edges[name];
            if position < callees.len() {
                *work.last_mut().expect("a frame") = (name, position + 1);
                let callee = callees[position].as_str();
                if !index.contains_key(callee) {
                    work.push((callee, 0));
                } else if on_stack.contains(callee) {
                    low.insert(name, low[name].min(index[callee]));
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low.insert(parent, low[parent].min(low[name]));
            }
            if low[name] == index[name] {
                let mut group = BTreeSet::new();
                loop {
                    let member = stack.pop().expect("the group's root is on the stack");
                    on_stack.remove(member);
                    group.insert(member.to_owned());
                    if member == name {
                        break;
                    }
                }
                groups.push(group);
            }
        }
    }
    groups
}

/// py: `semantic/inline_functions.py:1165`
///
/// # Panics
/// `AssertionError` when `start` does not reach itself, as Python raises.
pub fn _shortest_cycle(
    start: &str,
    edges: &IndexMap<String, Vec<String>>,
    group: &BTreeSet<String>,
) -> Vec<String> {
    let mut previous: HashMap<&str, &str> = HashMap::new();
    let mut frontier: Vec<&str> = vec![start];
    while !frontier.is_empty() {
        let mut following = Vec::new();
        for &name in &frontier {
            for callee in &edges[name] {
                if callee == start {
                    let mut path = vec![start];
                    let mut at = name;
                    while at != start {
                        path.push(at);
                        at = previous[at];
                    }
                    let mut cycle = vec![start.to_owned()];
                    cycle.extend(path[1..].iter().rev().map(|item| (*item).to_owned()));
                    cycle.push(start.to_owned());
                    return cycle;
                }
                if group.contains(callee) && !previous.contains_key(callee.as_str()) {
                    previous.insert(callee, name);
                    following.push(callee.as_str());
                }
            }
        }
        frontier = following;
    }
    panic!("AssertionError: A recursive def reaches itself.");
}

/// py: `semantic/inline_functions.py:1187` — every def after the defs it
/// calls; otherwise in source order.
pub fn _callee_order(
    ast: &Ast,
    defined: &IndexMap<String, Id<FunctionDef>>,
) -> Vec<Id<FunctionDef>> {
    let edges: IndexMap<String, Vec<String>> = defined
        .iter()
        .map(|(name, function)| (name.clone(), _calls(ast, *function, defined)))
        .collect();
    let mut ordered: indexmap::IndexSet<&str> = indexmap::IndexSet::new();
    for root in defined.keys() {
        let mut pending: Vec<(&str, bool)> = vec![(root, false)];
        while let Some((name, ready)) = pending.pop() {
            if ordered.contains(name) {
                continue;
            }
            if ready {
                ordered.insert(name);
                continue;
            }
            pending.push((name, true));
            pending.extend(
                edges[name]
                    .iter()
                    .rev()
                    .map(|callee| (callee.as_str(), false)),
            );
        }
    }
    ordered.into_iter().map(|name| defined[name]).collect()
}

/// py: `semantic/inline_functions.py:1206`
pub fn def_body_schemas(
    ast: &pietto_ast::ast_nodes::Ast,
    script: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>,
    functions: &[pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>],
) -> Vec<(
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>,
    std::sync::Arc<crate::semantic::model::RowSchema>,
)> {
    let aliases = _scalar_aliases(ast, script);
    // `_parameter_schema(_with_alias_bases(definition, aliases))`,
    // without building the rebased copy that only this row reads.
    (functions.iter())
        .map(|id| (*id, parameter_schema(ast, *id, &aliases)))
        .collect()
}

/// py: `semantic/inline_functions.py:1218`
pub fn _parameter_schema(
    ast: &pietto_ast::ast_nodes::Ast,
    function: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>,
) -> std::sync::Arc<crate::semantic::model::RowSchema> {
    parameter_schema(ast, function, &indexmap::IndexMap::new())
}

/// `_parameter_schema` of `function` with each parameter type named as
/// `aliases` rebases it (`_with_alias_bases`).
fn parameter_schema(
    ast: &pietto_ast::ast_nodes::Ast,
    function: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FunctionDef>,
    aliases: &indexmap::IndexMap<String, String>,
) -> std::sync::Arc<crate::semantic::model::RowSchema> {
    use crate::semantic::model::{ResolvedType, RowField, RowSchema, TypeKind};
    let fields = ast
        .get(function)
        .parameters
        .iter()
        .map(|parameter| {
            let parameter = ast.get(*parameter);
            let r#type = ast.get(parameter.r#type);
            let name = aliases.get(&r#type.name).unwrap_or(&r#type.name).clone();
            (
                parameter.name.clone(),
                std::sync::Arc::new(RowField {
                    name: parameter.name.clone(),
                    resolved_type: std::sync::Arc::new(ResolvedType {
                        name,
                        kind: TypeKind::Builtin,
                        definition: None,
                    }),
                    nullability: _NULLABILITY(r#type.nullability),
                    definition: None,
                    elements: None,
                    digits: Digits(
                        _decimal_precision_scale_fact(ast, parameter.r#type)
                            .0
                            .map(|digits| DecimalType {
                                precision: digits.precision,
                                scale: digits.scale,
                            }),
                        false,
                    ),
                }),
            )
        })
        .collect();
    std::sync::Arc::new(RowSchema {
        fields,
        is_unknown: false,
        joined: false,
    })
}

/// py: `semantic/inline_functions.py:1233` — type the expanded body over the
/// declared parameters, each argument of a call in it fitting its parameter
/// as it does anywhere else. Its canonical type is the declared result type,
/// and it is never null when that says so. A body that is
/// always null fits only a nullable result; a body whose type stays unknown
/// without an error fits none. `scope` is the caller's `builtin_shadows`.
pub fn _check_body(
    ast: &mut Ast,
    scope: &ShadowScope,
    function: Id<FunctionDef>,
    body: Expr,
    found: &mut Vec<Arc<Diagnostic>>,
) {
    use crate::semantic::expressions::{Infer, ValueTypes, always_null, infer_row_expression_in};
    use crate::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};

    let schema = _parameter_schema(ast, function);
    let cx = Infer::new(scope, &schema, true);
    let before = found.len();
    let actual = infer_row_expression_in(ast, body, &cx, &mut ValueTypes::new(), found, None, &[]);
    if found.len() != before {
        // Each use of an argument that the body repeats is checked; its
        // mismatch is reported once, as analysis reports one at a call.
        let mut mismatches: HashSet<Arc<Diagnostic>> = HashSet::new();
        let added = found.split_off(before);
        for diagnostic in added {
            if diagnostic.code == "PIE-S2395" && !mismatches.insert(diagnostic.clone()) {
                continue;
            }
            found.push(diagnostic);
        }
        return;
    }
    let node = ast.get(function);
    let (name, written_body) = (node.name.clone(), node.body);
    let expected = _value_type(ast, node.return_type);
    let message = if actual.kind == ValueTypeKind::Unknown {
        if !always_null(ast, body, None) {
            format!(
                "Def {name} body type is not known, so it cannot match declared return type {}",
                expected.resolved_type.name
            )
        } else if expected.nullability == EffectiveNullability::NonNull {
            format!("Def {name} body is always null, but its declared return type is not null")
        } else {
            return;
        }
    } else if actual.resolved_type.kind != TypeKind::Builtin
        || actual.resolved_type.name != expected.resolved_type.name
    {
        format!(
            "Def {name} body type {} does not match declared return type {}",
            actual.resolved_type.name, expected.resolved_type.name
        )
    } else if expected.nullability == EffectiveNullability::NonNull
        && actual.nullability != EffectiveNullability::NonNull
    {
        if actual.nullability == EffectiveNullability::Nullable && always_null(ast, body, None) {
            // Such as `x + null`, typed as `x + x` is.
            found.push(_diagnostic(
                ast,
                "PIE-S2402",
                &format!(
                    "Def {name} body is always null, but its declared return type is not null"
                ),
                span_of(ast, written_body.raw()),
            ));
            return;
        }
        let found = if actual.nullability == EffectiveNullability::Nullable {
            "may be null"
        } else {
            // Unknown nullability: the checker does not prove it either way.
            "is not proven non-null"
        };
        format!(
            "Def {name} body {found}, but its declared return type is not null; add `| None` to the result type; a body is proven non-null when every value it reads is non-null, except through `nullif`, `matches`, and `/` or `%` by anything but a written number other than 0"
        )
    } else {
        return;
    };
    found.push(_diagnostic(
        ast,
        "PIE-S2402",
        &message,
        span_of(ast, written_body.raw()),
    ));
}

/// py: `semantic/inline_functions.py:1321`
pub fn _value_type(ast: &Ast, type_expr: Id<TypeExpr>) -> Arc<crate::semantic::model::ValueType> {
    use crate::semantic::model::{ResolvedType, TypeKind, ValueType, ValueTypeKind};
    let node = ast.get(type_expr);
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: node.name.clone(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability: _NULLABILITY(node.nullability),
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

/// py: `semantic/inline_functions.py:1328`
pub fn _ordered(
    found: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use pietto_ast::syntax_admission::source_order;
    let mut ordered = found.to_vec();
    ordered.sort_by(|left, right| source_order(left).cmp(&source_order(right)));
    ordered
}

/// py: `semantic/inline_functions.py:1332`
pub fn _diagnostic(
    _ast: &pietto_ast::ast_nodes::Ast,
    code: &str,
    message: &str,
    span: pietto_ast::ast_nodes::Span,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    std::sync::Arc::new(crate::py::diagnostic(
        &span,
        code,
        pietto_diag::errors::Severity::Error,
        message,
        None,
    ))
}
