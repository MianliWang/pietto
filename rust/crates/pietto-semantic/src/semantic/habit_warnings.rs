//! Mirror of `pietto.semantic.habit_warnings` (`src/pietto/semantic/habit_warnings.py`, 230 lines; Pietto 191f0eed).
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

/// py: `semantic/habit_warnings.py:42`
pub const _NULL_OPTION: &str = "A `None` option never matches: SQL tests `x == None`, which is never true; to match None too, write `x == \"a\" or x is None`";

/// py: `semantic/habit_warnings.py:46`
pub const _NULL_NOT_IN_OPTION: &str = "A `None` option makes `not in` never true: SQL tests `x != None`, which is never true; write `x != \"a\" and x is not None`";

use std::cell::LazyCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, FieldValue, FunctionDef, Id, JoinClause, LetClause, LiteralValue,
    NameOrDotted, Node, NodeId, QualifyClause, RelationBody, Script, SelectFrom, SelectItem, Span,
};
use pietto_diag::errors::{Diagnostic, Fix, Severity, SourceLocation};

use crate::semantic::aggregates::{
    _generator_argument, semantic_aggregate_call_name, simple_callee,
};
use crate::semantic::catalog::DURATION_UNITS;
use crate::semantic::constant_expressions::{fold_expression, free_constant};
use crate::semantic::data_rules::grouped_column;
use crate::semantic::expressions::{
    _bare_names, _callee_name, _is_canonical_builtin, TypeExpansions, always_null, as_written,
    expression_text, infer_row_expression, round_of_a_rounded_quotient, with_operand_fix,
    written_name,
};
use crate::semantic::inline_functions::{DefTemplate, def_body_schemas};
use crate::semantic::joins::_expression_nodes;
use crate::semantic::member_reads::{ModelReads, call_key};
use crate::semantic::model::{SemanticModel, ValueType, ValueTypeKind};
use crate::semantic::source_connectors::_SQLITE_TABLE;
use crate::semantic::window_stages::is_window_stage;

/// Who reads a warning: each way that its text names checks and emits there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    File,
    /// A LEGACY_FLAT project, which checks as a file does but refuses JOINs and generators.
    LegacyFlat,
    /// An EXPLICIT_MODULES project, where some call may pass a query's header parameter to a
    /// `def` that divides ([`passes_parameter`]).
    Project {
        passes_parameter: bool,
    },
}

/// A location as `_key` compares it: (path, line, column, end line, end column).
pub type Key = (Option<pyvalue::PyStr>, i64, i64, Option<i64>, Option<i64>);

/// py: `semantic/habit_warnings.py:52` — the S4 warnings of `parsed`, in
/// source order of each walk: tables and queries as `analyzed` types them,
/// then each `def` body over its declared parameters, as `templates` hold it.
/// A `def` body is reported where it is written, not at a call. PIE-S2388
/// names the conditional count, which a LEGACY_FLAT project does not have.
pub fn habit_warnings(
    ast: &Ast,
    parsed: Id<Script>,
    analyzed: Id<Script>,
    model: &Arc<SemanticModel>,
    diagnostics: &[Arc<Diagnostic>],
    templates: &IndexMap<String, Arc<DefTemplate>>,
    single_file: bool,
) -> Vec<Arc<Diagnostic>> {
    let functions = def_bodies(ast, parsed, templates);
    let calls = def_calls(
        ast,
        parsed,
        &(functions.iter())
            .map(|(id, _)| ast.get(*id).name.as_str())
            .collect(),
    );
    script_warnings(
        ast,
        analyzed,
        &functions,
        &calls,
        &model.model_reads,
        &model.expression_value_types,
        &model.type_expansions,
        &error_keys(diagnostics),
        if single_file {
            Reader::File
        } else {
            Reader::LegacyFlat
        },
        reads_sqlite(ast, analyzed),
    )
}

/// Each def that `script` writes with its body as a call stands for it, which `templates` hold: with
/// its constants, conversions, `max(a, b)` and calls of other `def`s written out.
pub fn def_bodies(
    ast: &Ast,
    script: Id<Script>,
    templates: &IndexMap<String, Arc<DefTemplate>>,
) -> Vec<(Id<FunctionDef>, Expr)> {
    (ast.get(script).definitions.iter())
        .filter_map(|item| match *item {
            Definition::FunctionDef(id) => Some(id),
            _ => None,
        })
        .map(|id| {
            let function = ast.get(id);
            let template = templates.get(&function.name);
            (id, template.map_or(function.body, |template| template.body))
        })
        .collect()
}

/// The calls that `script` writes of the defs `named`: analysis types a def's body at each,
/// where nothing is written.
pub fn def_calls(ast: &Ast, script: Id<Script>, named: &HashSet<&str>) -> BTreeSet<Span> {
    if named.is_empty() {
        return BTreeSet::new();
    }
    script_nodes(ast, script)
        .into_iter()
        .filter_map(|node| ast.cast::<pietto_ast::ast_nodes::CallExpr>(node))
        .filter(|call| {
            matches!(ast.get(*call).callee, NameOrDotted::NameExpr(callee)
                if named.contains(ast.get(callee).name.as_str()))
        })
        .map(|call| ast.get(call).span.clone())
        .collect()
}

/// Every node of the definitions of `script`.
pub fn script_nodes(ast: &Ast, script: Id<Script>) -> Vec<NodeId> {
    let definitions = ast.get(script).definitions.iter();
    _nodes(ast, &definitions.map(|item| item.raw()).collect::<Vec<_>>())
}

/// Where each error of `diagnostics` stands.
pub fn error_keys(diagnostics: &[Arc<Diagnostic>]) -> HashSet<Key> {
    diagnostics
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| location_key(&item.location))
        .collect()
}

/// The S4 warnings of one script with its def `calls` inlined and what it `reads` of models written
/// out: its tables and queries as `types` types them, then the body of each of `functions`
/// ([`def_bodies`]).
pub fn script_warnings(
    ast: &Ast,
    script: Id<Script>,
    functions: &[(Id<FunctionDef>, Expr)],
    calls: &BTreeSet<Span>,
    reads: &ModelReads,
    types: &IndexMap<Expr, Arc<ValueType>>,
    expansions: &TypeExpansions,
    errors: &HashSet<Key>,
    reader: Reader,
    sqlite: bool,
) -> Vec<Arc<Diagnostic>> {
    let nodes = script_nodes(ast, script);
    let written = |ast: &Ast, nodes: &[NodeId]| -> Vec<Expr> {
        (nodes.iter())
            .filter_map(|node| Expr::of(ast, *node))
            .filter(|node| {
                let span = crate::py::span(ast, node.raw());
                // The model has the warning about an aggregate of a measure, if the author wrote it.
                let of_measure = || {
                    matches!(node, Expr::CallExpr(_)) && reads.place_of(call_key(span)).is_some()
                };
                span.occurrence == 0 && !calls.contains(span) && !of_measure()
            })
            .collect()
    };
    let places = Places::of(ast, &nodes);
    let mut found = _warnings(
        ast,
        &written(ast, &nodes),
        types,
        expansions,
        &places,
        errors,
        reader,
        sqlite,
    );
    let mut folded = None;
    let ids: Vec<_> = functions.iter().map(|(function, _)| *function).collect();
    let schemas = def_body_schemas(ast, script, &ids).into_iter();
    for ((_, schema), &(_, body)) in schemas.zip(functions) {
        let rounds = |node: &NodeId| {
            (ast.cast(*node)).is_some_and(|call| _callee_name(ast, call) == "round")
        };
        // A `round` reads the constants of the body as each call does.
        let (ast, body) = if _nodes(ast, &[body.raw()]).iter().any(rounds) {
            let folded = folded.get_or_insert_with(|| ast.clone());
            let body = fold_expression(folded, body, true);
            (&*folded, body)
        } else {
            (ast, body)
        };
        let mut types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
        infer_row_expression(
            ast,
            body,
            &schema,
            &mut types,
            &mut Vec::new(),
            true,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            &[],
        );
        let nodes = written(ast, &_nodes(ast, &[body.raw()]));
        let places = Places {
            parameters: Some(
                (schema.fields.values())
                    .filter(|field| field.resolved_type.name == "Int")
                    .map(|field| field.name.as_str())
                    .collect(),
            ),
            ..Places::default()
        };
        found.extend(_warnings(
            ast, &nodes, &types, expansions, &places, errors, reader, sqlite,
        ));
    }
    found.extend(sum_tests(ast, script, calls, errors));
    if reader == Reader::File {
        found.extend(bare_decimal_warnings(ast, &nodes, types, expansions));
    }
    // One written expression that analysis reads twice is reported once, and so are the divisions
    // of one chain, which stand at one place: the innermost is the first to write otherwise, and
    // each has quick fixes of its own.
    let mut once: IndexMap<_, (Arc<Diagnostic>, IndexSet<Fix>)> = IndexMap::new();
    for warning in found {
        let place = (warning.code.clone(), location_key(&warning.location));
        let fixes = warning.fixes.clone();
        let entry = once
            .entry(place)
            .or_insert_with(|| (Arc::clone(&warning), IndexSet::new()));
        entry.0 = warning;
        entry.1.extend(fixes);
    }
    once.into_values()
        .map(|(warning, fixes)| {
            let mut warning = Arc::unwrap_or_clone(warning);
            warning.fixes = fixes.into_iter().collect();
            Arc::new(warning)
        })
        .collect()
}

/// Whether a def that `script` inlines at one of `calls` divides by or into a header parameter.
#[must_use]
pub fn passes_parameter(ast: &Ast, script: Id<Script>, calls: &BTreeSet<Span>) -> bool {
    let calls: HashSet<Key> = calls.iter().map(span_key).collect();
    script_nodes(ast, script).into_iter().any(|node| {
        matches!(ast.node(node), Node::BinaryExpr(item) if item.operator == "/")
            && calls.contains(&span_key(crate::py::span(ast, node)))
            && _nodes(ast, &[node])
                .into_iter()
                .any(|node| matches!(ast.node(node), Node::ParameterRefExpr(_)))
    })
}

/// Whether a source of `script` is a SQLite table, whose SQL divides no Decimal.
pub fn reads_sqlite(ast: &Ast, script: Id<Script>) -> bool {
    (ast.get(script).definitions.iter()).any(|definition| {
        matches!(definition, Definition::SourceDef(source)
            if matches!(ast.get(*source).connector, Expr::CallExpr(connector)
                if _callee_name(ast, connector) == _SQLITE_TABLE))
    })
}

/// The expressions whose place decides which way works there.
#[derive(Default)]
struct Places<'a> {
    /// The whole value of each SELECT item.
    items: HashSet<NodeId>,
    /// Every expression of a relation that joins.
    joined: HashSet<NodeId>,
    /// The field behind each name in a SELECT item that a `let` of its relation binds to one.
    lets: HashMap<NodeId, String>,
    /// Each read of a header parameter, by its name or by that of a `let`.
    headers: HashSet<NodeId>,
    /// In the body of a def, its Int parameters.
    parameters: Option<HashSet<&'a str>>,
}

impl Places<'_> {
    fn of(ast: &Ast, nodes: &[NodeId]) -> Self {
        let mut found = Self::default();
        for node in nodes {
            let (items, joins, lets): (&[Id<SelectItem>], &[Id<JoinClause>], _) = match ast
                .node(*node)
            {
                Node::TableDef(item) => (&item.select_items, &item.join_clauses, item.let_clause),
                Node::QueryDef(item) => (&item.select_items, &item.join_clauses, item.let_clause),
                Node::SelectBody(item) => (&item.select_items, &item.join_clauses, item.let_clause),
                Node::ParameterRefExpr(_) => {
                    found.headers.insert(*node);
                    continue;
                }
                _ => continue,
            };
            let values: Vec<NodeId> = (items.iter())
                .map(|item| ast.get(*item).expression.raw())
                .collect();
            let own = LazyCell::new(|| own_nodes(ast, *node));
            if let Some(clause) = lets {
                // A `let` reads only those before it.
                let mut fields: HashMap<&str, &str> = HashMap::new();
                let mut headers: HashSet<&str> = HashSet::new();
                for binding in &ast.get(clause).bindings {
                    let binding = ast.get(*binding);
                    let reads_header = |node| match ast.node(node) {
                        Node::ParameterRefExpr(_) => true,
                        Node::NameExpr(item) => headers.contains(item.name.as_str()),
                        _ => false,
                    };
                    if (_nodes(ast, &[binding.expression.raw()]).into_iter()).any(reads_header) {
                        headers.insert(&binding.name);
                    }
                    let field = match binding.expression {
                        Expr::NameExpr(id) => {
                            let name = ast.get(id).name.as_str();
                            fields.get(name).copied().unwrap_or(name)
                        }
                        Expr::DottedNameExpr(id) => match ast.get(id).parts.last() {
                            Some(name) => name,
                            None => continue,
                        },
                        _ => continue,
                    };
                    fields.insert(&binding.name, field);
                }
                for node in _nodes(ast, &values) {
                    if let Some(Expr::NameExpr(name)) = Expr::of(ast, node)
                        && let Some(field) = fields.get(ast.get(name).name.as_str())
                    {
                        found.lets.insert(node, (*field).to_owned());
                    }
                }
                if !headers.is_empty() {
                    found.headers.extend(own.iter().filter(|node| {
                        matches!(ast.node(**node), Node::NameExpr(item)
                            if headers.contains(item.name.as_str()))
                    }));
                }
            }
            if !joins.is_empty() {
                found.joined.extend(own.iter());
            }
            found.items.extend(values);
        }
        found
    }
}

/// Every node of a relation but for those of the relations that it declares.
fn own_nodes(ast: &Ast, relation: NodeId) -> Vec<NodeId> {
    let fields = ast.fields(relation).into_iter().rev();
    walked(
        ast,
        fields
            .filter(|(name, _)| *name != "naming_declarations")
            .map(|(_, value)| value)
            .collect(),
    )
}

/// PIE-S2114 for each quotient and average of a bare `Decimal`. A `Decimal` parameter of a `def`
/// has the digits of its argument, so what its body computes is reported at the call.
fn bare_decimal_warnings(
    ast: &Ast,
    nodes: &[NodeId],
    types: &IndexMap<Expr, Arc<ValueType>>,
    expansions: &TypeExpansions,
) -> Vec<Arc<Diagnostic>> {
    let bare = |value: Expr| {
        let found = types.get(&value);
        let expansions = Some(expansions);
        found.is_some_and(|found| {
            found.digits.0.is_none() && _is_canonical_builtin(ast, found, "Decimal", expansions)
        })
    };
    let warned = |node: Expr| {
        let operation = match node {
            Expr::BinaryExpr(id) if ast.get(id).operator == "/" => {
                let operands = [ast.get(id).left, ast.get(id).right];
                let null = operands
                    .iter()
                    .any(|operand| always_null(ast, *operand, None));
                (bare(node) && !null).then_some("/")
            }
            Expr::CallExpr(id) => match (ast.get(id).callee, &ast.get(id).arguments[..]) {
                (NameOrDotted::NameExpr(callee), &[value]) if ast.get(callee).name == "avg" => {
                    bare(value).then_some("avg")
                }
                _ => None,
            },
            _ => None,
        };
        let message = format!(
            "`{}` of a `Decimal` that declares no digits can differ between targets; declare \
             `Decimal(p, s)` to get one answer on every target",
            operation?
        );
        let span = crate::py::span(ast, node.raw());
        Some(_warning("PIE-S2114", &message, span))
    };
    let nodes = nodes.iter().filter_map(|node| Expr::of(ast, *node));
    nodes.filter_map(warned).collect()
}

/// py: `semantic/habit_warnings.py:112`
fn _warnings(
    ast: &Ast,
    nodes: &[Expr],
    types: &IndexMap<Expr, Arc<ValueType>>,
    expansions: &TypeExpansions,
    places: &Places<'_>,
    errors: &HashSet<Key>,
    reader: Reader,
    sqlite: bool,
) -> Vec<Arc<Diagnostic>> {
    let mut found = Vec::new();
    // A window call counts within its frame, where no generator is written.
    let mut windowed: HashSet<NodeId> = HashSet::new();
    for node in nodes {
        let span = crate::py::span(ast, node.raw());
        match *node {
            Expr::WindowExpr(id) => {
                windowed.insert(ast.get(id).call.raw());
            }
            Expr::BinaryExpr(id)
                if ast.get(id).operator == "/"
                    && [ast.get(id).left, ast.get(id).right]
                        .into_iter()
                        .all(|operand| {
                            !always_null(ast, operand, None)
                                && _is_int(ast, types.get(&operand), expansions)
                        }) =>
            {
                let operands = [ast.get(id).left, ast.get(id).right];
                let (message, conversions) = _int_division(ast, operands, reader, places);
                let mut warning = _warning("PIE-S2106", &message, span);
                for (name, side) in conversions {
                    if sqlite && name == "Decimal" {
                        continue;
                    }
                    let part = operands[side];
                    if let Some(written) = expression_text(ast, part, None) {
                        let text = format!("{name}({written})");
                        let title = format!("Write {text} for {written}");
                        let place = (Expr::BinaryExpr(id), part);
                        warning = with_operand_fix(ast, warning, title, place, text);
                    }
                }
                found.push(warning);
            }
            Expr::MembershipExpr(id) => {
                let membership = ast.get(id);
                if !_is_null(ast, membership.value)
                    && membership
                        .options
                        .iter()
                        .any(|option| _is_null(ast, *option))
                    && !membership
                        .options
                        .iter()
                        .all(|option| _is_null(ast, *option))
                    && !errors.contains(&span_key(span))
                {
                    let message = if membership.negated {
                        _NULL_NOT_IN_OPTION
                    } else {
                        _NULL_OPTION
                    };
                    found.push(_warning("PIE-S2107", message, span));
                }
            }
            Expr::CallExpr(id)
                if matches!(ast.get(id).callee, NameOrDotted::NameExpr(callee)
                    if ast.get(callee).name == "round")
                    && !errors.contains(&span_key(span)) =>
            {
                let twice = round_of_a_rounded_quotient(ast, id, types, Some(expansions));
                if let Some(message) = twice {
                    found.push(_warning("PIE-S2115", &message, span));
                }
            }
            Expr::CallExpr(id) if reader != Reader::LegacyFlat && !windowed.contains(&id.raw()) => {
                let call = ast.get(id);
                if let NameOrDotted::NameExpr(callee) = call.callee
                    && ast.get(callee).name == "count"
                    && let [argument] = call.arguments[..]
                    && let Some(field) = match argument {
                        Expr::NameExpr(name) => Some(NameOrDotted::NameExpr(name)),
                        Expr::DottedNameExpr(name) => Some(NameOrDotted::DottedNameExpr(name)),
                        _ => None,
                    }
                    && written_name(ast, argument).is_some()
                    && _is_bool(ast, types.get(&argument), expansions)
                    && !errors.contains(&span_key(span))
                {
                    let message = _count_bool(ast, field, id.raw(), places);
                    found.push(_warning("PIE-S2388", &message, span));
                }
            }
            _ => {}
        }
    }
    found
}

struct SumInput<'a> {
    root: NodeId,
    stage: Option<&'a [Id<SelectItem>]>,
    outputs: HashMap<Expr, Expr>,
}

/// Only bare names in this SELECT's QUALIFY can refer to its own output.
/// A let keeps its binding, and an ambiguous name has no replacement.
fn qualify_outputs(
    ast: &Ast,
    items: &[Id<SelectItem>],
    clause: Id<QualifyClause>,
    lets: Option<Id<LetClause>>,
) -> HashMap<Expr, Expr> {
    let mut names = HashMap::new();
    for item in items.iter().map(|id| ast.get(*id)) {
        if let Some(alias) = &item.alias {
            names
                .entry(alias)
                .and_modify(|v| *v = None)
                .or_insert(Some(item.expression));
        }
    }
    for binding in lets.iter().flat_map(|id| &ast.get(*id).bindings) {
        names.remove(&ast.get(*binding).name);
    }
    _bare_names(ast, ast.get(clause).expression)
        .into_iter()
        .filter_map(|id| {
            let value = names.get(&ast.get(id).name).copied().flatten()?;
            Some((Expr::NameExpr(id), value))
        })
        .collect()
}

/// A file emits private window inputs as tables, a project as lets inside
/// one declaration. Associate each SELECT with its own input in that scope.
fn sum_inputs<'a>(ast: &'a Ast, script: Id<Script>) -> Vec<SumInput<'a>> {
    let mut inputs = Vec::new();
    let mut stages = HashMap::new();
    let mut select = |scope,
                      root,
                      name: &'a str,
                      from: SelectFrom,
                      items: &'a [Id<SelectItem>],
                      qualify: Option<Id<QualifyClause>>,
                      lets| {
        let source = match from {
            SelectFrom::FromClause(id) => Some(ast.get(id).source_name.as_str()),
            SelectFrom::TableFunctionFromClause(_) => None,
        };
        if is_window_stage(name) {
            stages.insert((scope, name), items);
        }
        let outputs = qualify
            .map(|id| qualify_outputs(ast, items, id, lets))
            .unwrap_or_default();
        inputs.push((root, source.map(|name| (scope, name)), outputs));
    };
    for def in &ast.get(script).definitions {
        let root = def.raw();
        match def {
            Definition::TableDef(id) => {
                let node = ast.get(*id);
                select(
                    None,
                    root,
                    &node.name,
                    SelectFrom::FromClause(node.from_clause),
                    &node.select_items,
                    node.qualify_clause,
                    node.let_clause,
                );
            }
            Definition::QueryDef(id) => {
                let node = ast.get(*id);
                select(
                    None,
                    root,
                    &node.name,
                    SelectFrom::FromClause(node.from_clause),
                    &node.select_items,
                    node.qualify_clause,
                    node.let_clause,
                );
            }
            Definition::BlockRelationDef(id) => {
                let block = ast.get(*id);
                let mut body = |name: &'a str, body| {
                    if let RelationBody::SelectBody(id) = body {
                        let node = ast.get(id);
                        select(
                            Some(root),
                            id.raw(),
                            name,
                            node.from_clause,
                            &node.select_items,
                            node.qualify_clause,
                            node.let_clause,
                        );
                    }
                };
                for id in &block.let_relations {
                    let local = ast.get(*id);
                    body(&local.name, local.body);
                }
                body(&block.name, block.body);
            }
            _ => {}
        }
    }
    inputs
        .into_iter()
        .map(|(root, source, outputs)| SumInput {
            root,
            stage: source.and_then(|key| stages.get(&key).copied()),
            outputs,
        })
        .collect()
}

/// PIE-S2403 at each test for None of a `sum`, which is 0 over no rows, and at each `coalesce` that
/// gives one another value than 0. The private query of a window or of its groups has the sums that
/// stand beside one.
fn sum_tests(
    ast: &Ast,
    script: Id<Script>,
    calls: &BTreeSet<Span>,
    errors: &HashSet<Key>,
) -> Vec<Arc<Diagnostic>> {
    let mut found = Vec::new();
    for SumInput {
        root,
        stage,
        outputs,
    } in sum_inputs(ast, script)
    {
        let sum_and_count = |value: Expr| {
            let value = outputs.get(&value).copied().unwrap_or(value);
            // A grouped value may pass through both the groups and the windows.
            // The read still has the place and expression of the authored sum.
            if stage.is_some()
                && let Some(total) = sum_and_count(ast, as_written(ast, value))
            {
                return Some(total);
            }
            let read = match value {
                Expr::NameExpr(id) => Some(&ast.get(id).name),
                Expr::DottedNameExpr(id) => ast.get(id).parts.last(),
                _ => None,
            };
            let column = read.zip(stage).and_then(|(name, items)| {
                let mut items = items.iter().map(|item| ast.get(*item));
                items.find(|item| item.alias.as_ref() == Some(name))
            });
            // The private columns of a grouped check retain their authored calls.
            let original = if grouped_column(ast, value).is_some() {
                as_written(ast, value)
            } else {
                column.map_or(value, |item| item.expression)
            };
            sum_and_count(ast, original)
        };
        for node in _nodes(ast, &[root]) {
            let Some(value) = Expr::of(ast, node) else {
                continue;
            };
            let span = crate::py::span(ast, node);
            if span.occurrence != 0 || calls.contains(span) || errors.contains(&span_key(span)) {
                continue;
            }
            let warning = |message: &str| _warning("PIE-S2403", message, span);
            let (first, other) = match value {
                Expr::IsNullExpr(id) => (ast.get(id).value, None),
                Expr::CallExpr(id) if _callee_name(ast, id) == "coalesce" => {
                    let [first, second, rest @ ..] = &ast.get(id).arguments[..] else {
                        continue;
                    };
                    if zero_fallback(ast, *second, None) {
                        continue;
                    }
                    (*first, Some((*second, rest.is_empty())))
                }
                _ => continue,
            };
            let Some(total) = sum_and_count(first) else {
                continue;
            };
            // A diagnostic does not require a printable replacement. Count the same
            // expression in the same frame, even if we cannot reproduce its source.
            let (sum, count) = match total {
                SumText::Written(sum, count) => (sum, count),
                SumText::Window | SumText::Expression => {
                    let subject = if matches!(total, SumText::Window) {
                        "A window sum is never None since 0.2.9. To test for no values, compare \
                         the count of the same argument over the same window with 0"
                    } else {
                        "A sum over no rows is 0 since 0.2.9. To test for no values, compare \
                         the count of the same argument with 0"
                    };
                    found.push(warning(subject));
                    continue;
                }
            };
            if let Some((second, only)) = other {
                let message = format!(
                    "`coalesce({sum}, ...)` never gives its second value since 0.2.9: a sum over no rows is 0"
                );
                if only
                    && let Some(other) =
                        expression_text(ast, second, None).filter(|text| !text.contains('$'))
                {
                    let way = format!("({sum} if {count} > 0 else {other})");
                    let advice = format!("{message}; write `{sum} if {count} > 0 else {other}`");
                    let diagnostic = warning(&advice);
                    let at = Arc::clone(&diagnostic.location);
                    found.push(diagnostic.with_fix(format!("Write {way}"), at, way));
                } else {
                    // Replacing the whole call would discard later alternatives if the
                    // second value is itself None. Leave every fallback exactly as written.
                    let way = format!("{sum} if {count} > 0 else None");
                    let advice = format!("{message}. Write `{way}` for the first argument");
                    found.push(with_operand_fix(
                        ast,
                        warning(&advice),
                        format!("Write {way} for {sum}"),
                        (value, first),
                        way,
                    ));
                }
            } else if let Expr::IsNullExpr(id) = value {
                let (never, test) = if ast.get(id).negated {
                    ("always not None", "> 0")
                } else {
                    ("never None", "== 0")
                };
                let way = format!("{count} {test}");
                let diagnostic = warning(&format!(
                    "`{sum}` is {never} since 0.2.9: a sum over no rows is 0; to test whether \
                     it added anything, write `{way}`"
                ));
                let at = Arc::clone(&diagnostic.location);
                found.push(diagnostic.with_fix(format!("Write {way}"), at, way));
            }
        }
    }
    found
}

/// A sign, numeric cast or duration unit applied to a written zero is still zero. Do not round a
/// Decimal to Float or rely on the short text that a diagnostic can repeat.
/// Before constructors become casts, the caller supplies the names kept by local callables.
#[must_use]
pub fn zero_fallback(ast: &Ast, mut value: Expr, shadowed: Option<&BTreeSet<String>>) -> bool {
    let zero = |literal: &LiteralValue| match literal {
        LiteralValue::Int(number) => *number == pyvalue::PyInt::from(0),
        LiteralValue::Decimal(number) => number.is_zero(),
        LiteralValue::Float(number) => *number == 0.0,
        _ => false,
    };
    loop {
        match value {
            Expr::UnaryExpr(id) if matches!(ast.get(id).operator.as_str(), "+" | "-") => {
                value = ast.get(id).operand;
            }
            Expr::CastExpr(id)
                if matches!(
                    ast.get(ast.get(id).target).name.as_str(),
                    "Int" | "Float" | "Decimal"
                ) =>
            {
                value = ast.get(id).value;
            }
            Expr::CallExpr(id)
                if let Some(name) = simple_callee(ast, id)
                    && DURATION_UNITS.iter().any(|(unit, _)| *unit == name)
                    && let [count] = ast.get(id).arguments[..] =>
            {
                value = count;
            }
            Expr::CallExpr(id)
                if let Some(names) = shadowed
                    && let Some(name @ ("Float" | "Decimal")) = simple_callee(ast, id)
                    && !names.contains(name)
                    && let [first, ..] = ast.get(id).arguments[..] =>
            {
                if name == "Decimal"
                    && let Expr::LiteralExpr(literal) = first
                    && let LiteralValue::Str(text) = &ast.get(literal).value
                {
                    return crate::semantic::constructor_calls::written_decimal(text)
                        .is_ok_and(|(_, number)| zero(&number));
                }
                value = first;
            }
            Expr::LiteralExpr(id) => return zero(&ast.get(id).value),
            _ => return false,
        }
    }
}

enum SumText {
    Written(String, String),
    Window,
    Expression,
}

/// Recognize a row sum independently of the text available to the editor.
fn sum_and_count(ast: &Ast, value: Expr) -> Option<SumText> {
    let call = match value {
        Expr::CallExpr(call) => call,
        Expr::WindowExpr(window) => ast.get(window).call,
        _ => return None,
    };
    let named = semantic_aggregate_call_name(ast, Expr::CallExpr(call));
    if named.as_deref() != Some("sum") || _generator_argument(ast, call).is_some() {
        return None;
    }
    if matches!(value, Expr::WindowExpr(_)) {
        return Some(SumText::Window);
    }
    let Some(sum) = expression_text(ast, value, None).filter(|text| !text.contains('$')) else {
        return Some(SumText::Expression);
    };
    let count = format!("count{}", sum.strip_prefix("sum")?);
    Some(SumText::Written(sum, count))
}

/// The PIE-S2106 message for a division of `operands`, and each conversion of one operand that
/// repairs it, by the operand's place. A number constant is read as a Float beside one.
fn _int_division(
    ast: &Ast,
    operands: [Expr; 2],
    reader: Reader,
    places: &Places<'_>,
) -> (String, Vec<(&'static str, usize)>) {
    let constants = operands.map(|operand| free_constant(ast, operand).is_some());
    let read: Vec<Expr> = (operands.into_iter())
        .flat_map(|operand| _expression_nodes(ast, operand))
        .collect();
    let mut header = (read.iter()).any(|node| places.headers.contains(&node.raw()));
    let project = matches!(reader, Reader::Project { .. });
    // A DuckDB project takes no Float of an Int constant, which a call can pass to a def. SQLite
    // divides no Decimal.
    let (mut way, mut float) = match constants {
        [true, true] if project => ("write the number itself, such as `Float(3.5)`", None),
        [true, false] if project => ("write `x / Float(y)`", Some(1)),
        _ => ("write `Float(x) / y`", Some(0)),
    };
    let decimal = !project || constants != [true; 2];
    let mut or = if decimal {
        ", or `Decimal(x) / y` except on SQLite,"
    } else {
        ","
    };
    if let (Reader::Project { passes_parameter }, Some(parameters)) = (reader, &places.parameters)
        && decimal
    {
        header = passes_parameter;
        if (read.iter()).all(|node| takes_float(ast, *node, parameters)) {
            way = "take the values as Float parameters, such as `x: Float`, and pass an Int `n` \
                   as `Float(n)`";
            or = ", or write `Decimal(x) / y` except on SQLite,";
            float = None;
        }
    }
    let column = if header {
        "; MySQL takes a header parameter there as a column, such as `d = p` in the query that \
         this one reads"
    } else {
        ""
    };
    let float = float.map(|side| ("Float", side));
    let conversions = float.into_iter().chain(decimal.then_some(("Decimal", 0)));
    (
        format!(
            "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); {way}{or} for a \
             fractional result{column}"
        ),
        conversions.filter(|_| !header).collect(),
    )
}

/// py: `semantic/habit_warnings.py:157`; no generator reads the group of JOIN rows yet
/// (PIE-S2334) nor the name of a `let` (PIE-S2102), and none stands beside another total
/// (PIE-S2310).
fn _count_bool(ast: &Ast, field: NameOrDotted, count: NodeId, places: &Places<'_>) -> String {
    let (node, written) = match field {
        NameOrDotted::NameExpr(id) => (id.raw(), ast.get(id).name.clone()),
        NameOrDotted::DottedNameExpr(id) => (id.raw(), ast.get(id).parts.join(".")),
    };
    let name = written.rsplit('.').next().unwrap_or_default();
    let joined = places.joined.contains(&count);
    let read = match places.lets.get(&node) {
        Some(field) if !joined => field,
        _ => name,
    };
    let sum = format!("`sum(1 for o in group if o.{read})`");
    let way = if joined {
        format!(
            "select {name} in a query that only joins, and {sum} by itself in one that reads it"
        )
    } else if places.items.contains(&count) {
        format!("write {sum}")
    } else {
        format!("select {sum} by itself and compute with it in a query that reads this one")
    };
    format!(
        "`count({written})` counts every row whose {name} is not None, False included; to count \
         the rows where it is True, {way}"
    )
}

/// Whether an Int operand that holds `node` in the body of a def can take the Int `parameters`
/// as Float ones: `%` and `sign` do not.
fn takes_float(ast: &Ast, node: Expr, parameters: &HashSet<&str>) -> bool {
    match node {
        Expr::NameExpr(id) => parameters.contains(&*ast.get(id).name),
        Expr::BinaryExpr(id) => ast.get(id).operator != "%",
        Expr::CallExpr(id) => matches!(
            &*_callee_name(ast, id),
            "abs" | "coalesce" | "max" | "min" | "nullif"
        ),
        Expr::LiteralExpr(_)
        | Expr::UnaryExpr(_)
        | Expr::ConditionalExpr(_)
        | Expr::ComparisonExpr(_)
        | Expr::MembershipExpr(_)
        | Expr::BetweenExpr(_)
        | Expr::IsNullExpr(_) => true,
        _ => false,
    }
}

fn known_builtin(
    ast: &Ast,
    value_type: Option<&Arc<ValueType>>,
    expansions: &TypeExpansions,
    name: &str,
) -> bool {
    value_type.is_some_and(|value_type| {
        value_type.kind == ValueTypeKind::Known
            && _is_canonical_builtin(ast, value_type, name, Some(expansions))
    })
}

/// py: `semantic/habit_warnings.py:167`
fn _is_bool(ast: &Ast, value_type: Option<&Arc<ValueType>>, expansions: &TypeExpansions) -> bool {
    known_builtin(ast, value_type, expansions, "Bool")
}

/// py: `semantic/habit_warnings.py:175`
fn _is_int(ast: &Ast, value_type: Option<&Arc<ValueType>>, expansions: &TypeExpansions) -> bool {
    known_builtin(ast, value_type, expansions, "Int")
}

/// py: `semantic/habit_warnings.py:183`
pub fn _is_null(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id)
        if matches!(ast.get(id).value, pietto_ast::ast_nodes::LiteralValue::None))
}

/// py: `semantic/habit_warnings.py:187` — every AST node at or below the
/// roots, parents before children (a call's callee too).
pub fn _nodes(ast: &Ast, roots: &[NodeId]) -> Vec<NodeId> {
    let roots = roots.iter().rev();
    walked(ast, roots.map(|raw| FieldValue::Node(*raw)).collect())
}

/// Every node at or below those of `pending`, whose last comes first.
fn walked(ast: &Ast, mut pending: Vec<FieldValue>) -> Vec<NodeId> {
    let mut found = Vec::new();
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => pending.extend(items.into_iter().rev()),
            FieldValue::Node(raw) => {
                found.push(raw);
                pending.extend(ast.fields(raw).into_iter().map(|(_, value)| value).rev());
            }
        }
    }
    found
}

fn location_key(location: &SourceLocation) -> Key {
    (
        location.path.clone(),
        location.line,
        location.column,
        location.end_line,
        location.end_column,
    )
}

fn span_key(span: &Span) -> Key {
    (
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    )
}

/// py: `semantic/habit_warnings.py:208` — a location or span as
/// (path, line, column, end line, end column).
pub fn _key(location: &crate::py::SourceLocationOrSpan) -> Key {
    match location {
        crate::py::SourceLocationOrSpan::SourceLocation(location) => location_key(location),
        crate::py::SourceLocationOrSpan::Span(span) => span_key(span),
    }
}

/// py: `semantic/habit_warnings.py:218`
pub fn _warning(code: &str, message: &str, span: &Span) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        span,
        code,
        Severity::Warning,
        message,
        None,
    ))
}
