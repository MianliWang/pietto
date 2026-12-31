//! Splits a query whose windows need another row than the one it reads into the longer queries
//! an author would write: the rows or groups the windows read, the windows, and the values
//! computed over them. It runs on names and `def` calls already resolved, so typing, lowering,
//! the verifier, the replay and every emitter read plain queries.
//!
//! A query is split only where a single one has no form for it, so that no other SQL changes:
//! - a window call inside a larger expression;
//! - a window over grouped rows whose key or value is no output that is a field or an aggregate;
//! - a value that `lag`, `lead`, `first_value`, `last_value`, `nth_value` or, in a project, an
//!   aggregate window computes;
//! - a computed window key over joined rows;
//! - a `having` test that is more than a comparison of outputs, which filters the groups from
//!   above, before any window, and behind it each one that reads an output that computes;
//! - in a project, a name in `qualify` for a computed key, a key that is no output, or an output
//!   that computes its value;
//! - several grouping sets (`sets`): the groups stand in a query of their own, which selects keys,
//!   flags and aggregates, keeping a round of an average with its guard in a project.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

pub mod rows;
pub mod sets;
pub mod totals;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AstError, BinaryExpr, BlockRelationDef, CallExpr, Definition, DottedNameExpr,
    Expr, FromClause, Id, LetBinding, LetClause, NameExpr, NameOrDotted, NamedWindowDeclaration,
    Node, NodeId, NodeKind, OrderItem, QueryDef, RelationBody, SatisfyingClause, Script,
    SelectBody, SelectFrom, SelectItem, Span, TableDef, WhereClause, WindowExpr, WindowSpec,
};
use pietto_ast::codec::encode_shape;
use pietto_diag::errors::{Diagnostic, Severity};

use crate::_generated_names::{casefold, generated_name};
use crate::py::{
    LetBindingOrSelectItem, NameExprOrDottedNameExpr as Field, TableDefOrQueryDef, diagnostic, span,
};
use crate::semantic::aggregates::{
    _count_expression_shape, _numeric_literal_argument_shape, FLOAT_STATISTIC_AGGREGATE_NAMES,
    MAX_AGGREGATE_NAME, MIN_AGGREGATE_NAME, accepts_argument_form,
    aggregate_alias_required_diagnostic, aggregate_reads_let_values, callee_name,
    is_field_arithmetic, is_semantic_aggregate_call, semantic_aggregate_call_name, simple_callee,
};
use crate::semantic::any_values::unread_field_message;
use crate::semantic::existence_generators::{
    _conjuncts, AnyUseInfo, existence_join, existence_test,
};
use crate::semantic::expressions::{
    as_written, is_unknown_function_call, order_output_ambiguity_diagnostic,
};
use crate::semantic::group_by::{
    _grouped_order_by_unsupported_diagnostic, _unknown_field_diagnostic, no_key_hint,
};
use crate::semantic::grouping_sets::{is_flag, sets_of};
use crate::semantic::inline_functions::{_children, _last_occurrence, _tree_nodes};
use crate::semantic::joins::{_or_names, UNTYPED_ON};
use crate::semantic::known_values::Known;
use crate::semantic::let_bindings::{
    _exceeds, _inline_expansion_diagnostic, _invalid_let_name_diagnostic, _selects_binding,
    Measured, measure,
};
use crate::semantic::measure_plans::{PlanRules, Plans, split_measures};
use crate::semantic::member_reads::{CallKey, ModelReads, call_key, show_let_names, with_reads};
use crate::semantic::model::CheckMode;
use crate::semantic::relation_schemas::{_projection_output_name, _unnamed_projection_diagnostic};
use crate::semantic::relations::_HIDING_KINDS;
use crate::semantic::satisfying::{_ALLOWED_COMPARISON_OPERATORS, _unsupported_output_diagnostic};
use crate::semantic::window_analysis::_WINDOW_AGGREGATE_NAMES;
use crate::semantic::window_semantics::WINDOW_FUNCTION_NAMES;

/// One input of the query: its binding and the names of its known fields.
pub struct StageInput {
    pub binding: String,
    pub fields: BTreeSet<String>,
}

/// How the caller reads the query.
pub struct StageRules<'a> {
    /// A project's aggregate windows take a field where a file's take an expression.
    pub project: bool,
    /// Ends each private relation name; unique among the queries of the caller.
    pub key: &'a str,
    pub inputs: &'a [StageInput],
    /// The next number that no copied node of the caller's script has (`Span::occurrence`).
    pub occurrences: &'a Cell<u32>,
    /// Why the caller cannot hold the query in a relation of its own, if it cannot.
    pub unsplittable: Option<&'a str>,
    /// What the queries of the caller's script read of models.
    pub reads: &'a ModelReads,
    /// Gains the place of each call beside that of its copy ([`ModelReads::copied`]).
    pub copies: &'a RefCell<Vec<(CallKey, CallKey)>>,
}

pub enum Staged {
    /// The query as written.
    Whole,
    Split {
        /// Each private relation below the query, in the order that they read each other.
        below: Vec<(String, Id<SelectBody>)>,
        /// The query, now over the last of them.
        owner: NodeId,
    },
    Refused(Vec<Arc<Diagnostic>>),
}

type Lowered<T> = Result<T, Arc<Diagnostic>>;

/// The first part of a private relation's name: `$` cannot occur in a source identifier.
const ROWS: &str = "$rows$";
const GROUPS: &str = "$groups$";
const WINDOWS: &str = "$windows$";
/// These two are followed by a number and `$`: the queries of a [`crate::semantic::measure_plans`].
pub(crate) const MEASURES: &str = "$measures";
pub(crate) const ANCHORS: &str = "$anchors";
/// The groups of a query with [`totals`].
const GROUPED: &str = "$grouped$";
/// A number and `$` follow, one for each set of `by` keys.
const TOTAL: &str = "$total";

/// The query that computes the measures of one set of total keys.
pub(super) fn is_total_stage(name: &str) -> bool {
    name.starts_with(TOTAL)
}

/// Whether the pass wrote the relation `name`, which owns no artifact and has no name in public.
#[must_use]
pub fn is_window_stage(name: &str) -> bool {
    stage_over(name).is_some()
}

/// Whether the relation `name` holds the groups that a test of `having`, or of the `ensure` of a
/// check, reads.
pub(super) fn holds_groups(name: &str) -> bool {
    name.starts_with(GROUPS) || crate::semantic::data_rules::is_check_body(name)
}

/// Whether the relation `name` is a part of a query that several SELECTs over its rows compute: its
/// measures or its totals.
#[must_use]
pub fn is_measure_part(name: &str) -> bool {
    let part = |name: &str| {
        let mut prefixes = [MEASURES, ANCHORS, GROUPED, TOTAL].iter();
        prefixes.any(|prefix| name.starts_with(prefix))
    };
    part(name) || stages_over(name).any(part)
}

/// Whether the pass wrote the JOIN input `binding` for an `any(...)` of a WHERE
/// ([`tests_as_joins`]).
#[must_use]
pub fn is_test_input(binding: &str) -> bool {
    // `$` cannot occur in a source identifier.
    binding.contains('$')
}

/// The key ([`StageRules::key`]) of the author's query for which the passes wrote the relation `name`.
#[must_use]
pub fn stage_key(name: &str) -> Option<&str> {
    stages_over(name).last()
}

/// Whether the relation `name` was written for the query with the key `query`, or for one that was.
#[must_use]
pub fn is_stage_of(name: &str, query: &str) -> bool {
    stages_over(name).any(|own| own == query)
}

/// The key of the query for which the relation `name` was written, and so on: a part of a query with
/// totals is a query with windows and measures again.
fn stages_over(name: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(stage_over(name), |key| stage_over(key))
}

fn stage_over(name: &str) -> Option<&str> {
    let numbered = |prefix: &&str| {
        let rest = name.strip_prefix(prefix)?;
        (rest.trim_start_matches(|digit: char| digit.is_ascii_digit())).strip_prefix('$')
    };
    [ROWS, GROUPS, WINDOWS, GROUPED]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .or_else(|| {
            [MEASURES, ANCHORS, TOTAL, totals::CHECK_TOTAL]
                .iter()
                .find_map(numbered)
        })
}

/// See the module. `owner` is a table, a query or the body of a relation `let`.
pub fn split_windows(
    ast: &mut Ast,
    owner: NodeId,
    rules: &StageRules<'_>,
    known: impl FnOnce(&mut Ast, &SelectBody) -> HashMap<String, Known>,
) -> Staged {
    let Some(body) = body_of(ast, owner) else {
        return Staged::Whole;
    };
    let mut query = Query::read(ast, &body, rules);
    let mut nested = query.outputs.iter().any(|item| item.role == Role::Mixed);
    // Aggregates without GROUP BY stand beside no window in any query.
    let one_row = query.grouped && body.group_by_clause.is_none();
    let mut below = query.sets || (nested || !one_row) && query.needs_below(ast, &body);
    if !nested && !below {
        nested = query.windows_hide_key(ast) || query.qualify_reads_no_column(ast, &body);
    }
    if !nested && !below {
        return Staged::Whole;
    }
    // Refused as they stand: groups without an aggregate (PIE-S2320), and an aggregate in a
    // window of `qualify` over rows (PIE-S2311).
    if !nested && body.group_by_clause.is_some() != query.aggregates(ast, &body) {
        return Staged::Whole;
    }
    let conflicts = query.let_conflicts(ast, &body);
    if !conflicts.is_empty() {
        return Staged::Refused(conflicts);
    }
    if let Err(refusal) = (query.expand_lets(ast)).and_then(|()| query.find_columns(ast)) {
        return refused(refusal);
    }
    if query.sets {
        // The query over the groups of the sets is one over rows, and is split as such.
        nested = false;
        query.used_windows.clone_from(&body.named_windows);
    }
    below = below || nested && !one_row && query.reads_no_column(ast, &body);
    let names =
        (body.group_by_clause.is_some() && query.mixes_means(ast)).then(|| totals::TotalNames {
            known: known(ast, &body),
            ..totals::TotalNames::default()
        });
    match query.split(ast, owner, &body, nested, below, names.as_ref()) {
        Ok(staged) => staged,
        Err(refusal) => refused(refusal),
    }
}

/// The refusal of a query by the names that its author gave each `let`.
fn refused(refusal: Arc<Diagnostic>) -> Staged {
    let mut refusals = vec![refusal];
    show_let_names(&mut refusals);
    Staged::Refused(refusals)
}

/// `owner`, a table or a query, with each `any(...)` that its WHERE takes as a test written as
/// the SEMI or ANTI JOIN that it is, or `None` where it holds another `any`. `fields_of` gives
/// the fields of a relation that the query can name.
pub fn tests_as_joins(
    ast: &mut Ast,
    owner: NodeId,
    rules: &StageRules<'_>,
    fields_of: &dyn Fn(&Ast, &str) -> Option<BTreeSet<String>>,
) -> Lowered<Option<NodeId>> {
    let Some(mut body) = body_of(ast, owner) else {
        return Ok(None);
    };
    let Some(clause) = body.where_clause else {
        return Ok(None);
    };
    let mut query = Query::read(ast, &body, rules);
    query.expand_lets(ast)?;
    let clause = ast.get(clause).clone();
    let mut kept = Vec::new();
    for test in _conjuncts(ast, clause.expression) {
        let Some((negative, any)) = existence_test(ast, test) else {
            kept.push(test);
            continue;
        };
        let node = ast.get(any).clone();
        let nodes = _tree_nodes(ast, node.predicate.raw());
        // A JOIN's input can share no name with a `let`.
        if (nodes.iter()).any(|node| ast.kind(*node) == NodeKind::AnyExpr)
            || query.lets.contains_key(&node.relation_name)
        {
            return Ok(None);
        }
        // A call of a relationship takes a row by the name of its input.
        let rows: HashSet<Expr> = (nodes.into_iter())
            .filter_map(|node| ast.cast::<CallExpr>(node))
            .filter(|call| is_unknown_function_call(ast, *call))
            .flat_map(|call| ast.get(call).arguments.iter().copied())
            .collect();
        let Some(fields) = fields_of(ast, &node.relation_name) else {
            return Err(Arc::new(diagnostic(
                &node.relation_span,
                "PIE-S2301",
                Severity::Error,
                format!("Unknown relation: {}", node.relation_name),
                None,
            )));
        };
        // `$` cannot occur in a source identifier.
        let binding = format!("{}${}", node.binding_name, body.join_clauses.len());
        let input = StageInput { binding, fields };
        let predicate = rewrite_value(ast, node.predicate, &mut |ast, leaf| {
            if let Expr::NameExpr(id) = leaf
                && rows.contains(&leaf)
            {
                let mut row = ast.get(id).clone();
                if row.name == node.binding_name {
                    row.name.clone_from(&input.binding);
                    return Ok(Some(Expr::NameExpr(ast.push(row))));
                }
                if rules.inputs.iter().any(|input| input.binding == row.name) {
                    return Ok(Some(leaf));
                }
            }
            query.of_input(ast, leaf, Some((&node.binding_name, &input)))
        })?;
        let span = span(ast, test.raw()).clone();
        let join = existence_join(ast, any, negative, input.binding, predicate, span);
        body.join_clauses.push(join);
    }
    let kept = conjunction(ast, kept).map(|expression| WhereClause {
        expression,
        ..clause
    });
    let where_clause = kept.map(|clause| ast.push(clause));
    let joins = body.join_clauses;
    let owner = if let Some(id) = ast.cast::<TableDef>(owner) {
        let mut node = ast.get(id).clone();
        (node.where_clause, node.join_clauses) = (where_clause, joins);
        ast.push(node).raw()
    } else if let Some(id) = ast.cast::<QueryDef>(owner) {
        let mut node = ast.get(id).clone();
        (node.where_clause, node.join_clauses) = (where_clause, joins);
        ast.push(node).raw()
    } else {
        return Ok(None);
    };
    let nodes = _tree_nodes(ast, owner);
    let another = (nodes.into_iter()).any(|node| ast.kind(node) == NodeKind::AnyExpr);
    Ok((!another).then_some(owner))
}

/// The body of `owner`, a table or a query, or `owner` where it is a body already.
pub fn select_body(ast: &mut Ast, owner: NodeId) -> Option<Id<SelectBody>> {
    match ast.cast::<SelectBody>(owner) {
        Some(body) => Some(body),
        None => body_of(ast, owner).map(|body| ast.push(body)),
    }
}

/// The body of `owner` in the one form that all three share.
pub fn body_of(ast: &Ast, owner: NodeId) -> Option<SelectBody> {
    macro_rules! shared {
        ($node:expr, $from:expr) => {{
            let node = $node;
            SelectBody {
                span: node.span.clone(),
                from_clause: $from,
                where_clause: node.where_clause,
                group_by_clause: node.group_by_clause,
                select_items: node.select_items.clone(),
                order_by_clause: node.order_by_clause,
                limit_clause: node.limit_clause,
                satisfying_clause: node.satisfying_clause,
                qualify_clause: node.qualify_clause,
                let_clause: node.let_clause,
                named_windows: node.named_windows.clone(),
                join_clauses: node.join_clauses.clone(),
                distinct_clause: node.distinct_clause,
                naming_declarations: node.naming_declarations.clone(),
                join_filters: node.join_filters.clone(),
            }
        }};
    }
    if let Some(id) = ast.cast::<TableDef>(owner) {
        let node = ast.get(id);
        Some(shared!(node, SelectFrom::FromClause(node.from_clause)))
    } else if let Some(id) = ast.cast::<QueryDef>(owner) {
        let node = ast.get(id);
        Some(shared!(node, SelectFrom::FromClause(node.from_clause)))
    } else if let Some(id) = ast.cast::<BlockRelationDef>(owner) {
        match ast.get(id).body {
            RelationBody::SelectBody(body) => Some(ast.get(body).clone()),
            _ => None,
        }
    } else {
        ast.cast::<SelectBody>(owner).map(|id| ast.get(id).clone())
    }
}

/// `owner` with `body` in place of its own, which reads the private relation `from`.
fn with_body(ast: &mut Ast, owner: NodeId, from: Id<FromClause>, body: SelectBody) -> NodeId {
    macro_rules! moved {
        ($node:expr) => {{
            let mut node = $node;
            node.from_clause = from;
            node.where_clause = body.where_clause;
            node.group_by_clause = None;
            node.select_items = body.select_items;
            node.order_by_clause = body.order_by_clause;
            node.limit_clause = body.limit_clause;
            node.satisfying_clause = None;
            node.qualify_clause = body.qualify_clause;
            node.let_clause = body.let_clause;
            node.named_windows = body.named_windows;
            node.join_clauses = body.join_clauses;
            node.distinct_clause = body.distinct_clause;
            node.naming_declarations = Vec::new();
            node.join_filters = Vec::new();
            node
        }};
    }
    if let Some(id) = ast.cast::<TableDef>(owner) {
        let node = moved!(ast.get(id).clone());
        ast.push(node).raw()
    } else if let Some(id) = ast.cast::<QueryDef>(owner) {
        let node = moved!(ast.get(id).clone());
        ast.push(node).raw()
    } else {
        ast.push(body).raw()
    }
}

/// `body` as a table of a single file.
#[must_use]
pub fn stage_table(ast: &Ast, name: &str, body: Id<SelectBody>) -> Option<TableDef> {
    let body = ast.get(body).clone();
    let SelectFrom::FromClause(from_clause) = body.from_clause else {
        return None;
    };
    Some(TableDef {
        span: body.span,
        name: name.to_owned(),
        from_clause,
        where_clause: body.where_clause,
        group_by_clause: body.group_by_clause,
        select_items: body.select_items,
        order_by_clause: body.order_by_clause,
        limit_clause: body.limit_clause,
        satisfying_clause: body.satisfying_clause,
        qualify_clause: body.qualify_clause,
        let_clause: body.let_clause,
        named_windows: body.named_windows,
        join_clauses: body.join_clauses,
        distinct_clause: body.distinct_clause,
        naming_declarations: body.naming_declarations,
        join_filters: body.join_filters,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// No window.
    Row,
    /// A window call alone.
    Window,
    /// A window call inside a larger expression.
    Mixed,
}

#[derive(Clone)]
pub(crate) struct Output {
    item: Id<SelectItem>,
    name: Option<String>,
    value: Expr,
    role: Role,
}

/// Where a grouped query writes a value: whether a bare name there can be an output's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Clause {
    /// No output, but a key or a field.
    Select,
    /// An output before a key or a field of its name.
    Having,
    /// Either, and an error where the two differ.
    Qualify,
    Window,
}

/// The tests that stay in `having`, and those of the query above it.
type HavingTests = (Option<Id<SatisfyingClause>>, Option<Id<WhereClause>>);

pub(crate) struct Query<'a> {
    rules: &'a StageRules<'a>,
    grouped: bool,
    joined: bool,
    lets: IndexMap<String, Expr>,
    /// Their names, in lower case.
    let_names: BTreeSet<String>,
    /// Each `let` with the ones that it reads written in place, once a split needs them.
    let_values: BTreeMap<String, Expr>,
    /// How many nodes each of those has.
    let_sizes: BTreeMap<String, usize>,
    /// Those `let`s as a single file measures them, for their levels.
    let_levels: Measured,
    /// How many nodes the pass has written out for `let` names: see [`Query::write_out`].
    written: Cell<usize>,
    /// Whether the GROUP BY has several grouping sets.
    sets: bool,
    /// The names of the bare GROUP BY keys.
    keys: BTreeSet<String>,
    /// The value of each computed key, as a shape, and the key's name.
    key_values: Vec<(String, String)>,
    /// Written values of computed keys that still carry argument checks.
    checks: RefCell<IndexMap<Expr, Expr>>,
    /// The field of each other key, and the key as `group by` writes it.
    key_fields: Vec<(String, Expr)>,
    outputs: Vec<Output>,
    /// The names of the outputs without a window that are columns of the lowest query of a split:
    /// not of a constant outside the group keys, nor of the second name of one value.
    columns: BTreeSet<String>,
    windows: Vec<Id<WindowExpr>>,
    /// The named windows that a window call reads, directly or through another one.
    used_windows: Vec<Id<NamedWindowDeclaration>>,
}

/// One of the queries that the pass writes, while it still gains columns.
#[derive(Default)]
pub(crate) struct Stage {
    pub(crate) items: Vec<Id<SelectItem>>,
    /// The column that holds each value, by the shape that all its spellings share.
    pub(crate) columns: IndexMap<String, String>,
    checks: Vec<(Expr, Expr)>,
    /// The names taken, in lower case.
    pub(crate) used: BTreeSet<String>,
}

impl Stage {
    /// The column that holds `value`, one for all values of the shape `key`. It takes the name and
    /// the place of the output `wanted`, or a readable name that no output has. The author wrote
    /// `read` where it is read.
    fn column(
        &mut self,
        ast: &mut Ast,
        value: Expr,
        key: String,
        read: Expr,
        wanted: Option<&Output>,
        outputs: &BTreeSet<String>,
    ) -> Expr {
        let name = match self.columns.get_full(&key) {
            Some((index, _, name)) => {
                // Each name and its item entered this stage together.
                let held = ast.get(self.items[index]).expression;
                if has_contract(ast, value) || has_contract(ast, held) {
                    self.checks.push((held, value));
                }
                name.clone()
            }
            None => {
                let (name, span) = match wanted.and_then(|item| item.name.as_ref().zip(Some(item)))
                {
                    Some((name, output)) => {
                        self.used.insert(casefold(name));
                        (name.clone(), ast.get(output.item).span.clone())
                    }
                    None => (
                        self.free_name(&readable_name(ast, value), outputs),
                        span(ast, value.raw()).clone(),
                    ),
                };
                // The query above checks a `def` argument where it reads the column.
                let value = match value {
                    Expr::WindowExpr(id) if !ast.inlined_arguments(value).is_empty() => {
                        let window = ast.get(id).clone();
                        Expr::WindowExpr(ast.push(window))
                    }
                    value => value,
                };
                let plain = matches!(value, Expr::NameExpr(id) if ast.get(id).name == name);
                let item = SelectItem {
                    span,
                    alias: (!plain).then(|| name.clone()),
                    expression: value,
                };
                self.items.push(ast.push(item));
                self.columns.insert(key, name.clone());
                name
            }
        };
        let same = matches!(as_written(ast, read), Expr::NameExpr(id) if ast.get(id).name == name);
        let span = span(ast, read.raw()).clone();
        let column = ast.push(NameExpr { span, name });
        if !same {
            ast.note_written(column.raw(), read.raw());
        }
        Expr::NameExpr(column)
    }

    /// Only after resolving all names. A later call must not make the plain
    /// field that it reads ambiguous with an output of the same name.
    fn finish(self, ast: &mut Ast) -> Vec<Id<SelectItem>> {
        for (held, value) in self.checks {
            // Normalizing field spellings preserves expression positions. The
            // outer query checks a parameter around a window on its own read.
            let skip = usize::from(matches!(value, Expr::WindowExpr(_)));
            let nodes = _tree_nodes(ast, held.raw());
            let pairs = nodes.into_iter().zip(_tree_nodes(ast, value.raw()));
            for (left, right) in pairs.skip(skip) {
                if let (Some(held), Some(argument)) = (Expr::of(ast, left), Expr::of(ast, right)) {
                    ast.share_argument(held, argument);
                }
            }
        }
        self.items
    }

    pub(crate) fn free_name(&mut self, base: &str, outputs: &BTreeSet<String>) -> String {
        // One more candidate than there are names is never taken.
        let most = self.used.len() + outputs.len() + 2;
        let numbered = |n: usize| {
            let number = format!("_{n}");
            let mut name = base.to_owned();
            name.truncate(name.floor_char_boundary(LONGEST - number.len()));
            name + &number
        };
        let candidates = std::iter::once(base.to_owned())
            .chain((2..=most).map(numbered))
            .filter(|name| !outputs.contains(&casefold(name)));
        generated_name(candidates, &mut self.used).unwrap_or_else(|_| format!("{base}_{most}"))
    }
}

fn has_contract(ast: &Ast, value: Expr) -> bool {
    _tree_nodes(ast, value.raw())
        .into_iter()
        .filter_map(|id| Expr::of(ast, id))
        .any(|part| !ast.inlined_arguments(part).is_empty())
}

/// `value` without its places.
pub(crate) fn shape(ast: &Ast, value: Expr) -> String {
    encode_shape(ast, value.raw()).unwrap_or_else(|_| format!("{value:?}"))
}

/// A name that says what `value` is, short enough for each target's limit.
pub(crate) fn readable_name(ast: &Ast, value: Expr) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut next = Some(value);
    while let Some(value) = next.take() {
        match value {
            Expr::NameExpr(id) => parts.push(ast.get(id).name.clone()),
            Expr::DottedNameExpr(id) => parts.extend(ast.get(id).parts.last().cloned()),
            Expr::WindowExpr(id) => next = Some(Expr::CallExpr(ast.get(id).call)),
            Expr::CallExpr(id) => {
                parts.push(callee_name(ast, id).replace('.', "_"));
                next = ast.get(id).arguments.first().copied();
            }
            _ => {}
        }
    }
    // A window key that a project has bound already has a private name.
    let mut name = parts.join("_").replace('$', "");
    if name.is_empty() {
        "value".clone_into(&mut name);
    }
    name.truncate(name.floor_char_boundary(40));
    name
}

/// `root` with each node that `replace` answers for replaced whole, from the top. `reads` gains each
/// `any(...)` and JOIN above such a node with its copy.
pub(crate) fn rewrite(
    ast: &mut Ast,
    root: NodeId,
    replace: &mut dyn FnMut(&mut Ast, NodeId) -> Lowered<Option<NodeId>>,
    reads: Option<&mut Vec<(NodeId, NodeId)>>,
) -> Lowered<NodeId> {
    rewrite_nodes::<false>(ast, root, replace, reads)
}

/// A postorder replacement sees all the changes to its operands first.
fn rewrite_nodes<const POSTORDER: bool>(
    ast: &mut Ast,
    root: NodeId,
    replace: &mut dyn FnMut(&mut Ast, NodeId) -> Lowered<Option<NodeId>>,
    mut reads: Option<&mut Vec<(NodeId, NodeId)>>,
) -> Lowered<NodeId> {
    let mut done: Vec<NodeId> = Vec::new();
    let mut pending: Vec<(NodeId, Option<Vec<NodeId>>)> = vec![(root, None)];
    while let Some((node, children)) = pending.pop() {
        let Some(children) = children else {
            if !POSTORDER && let Some(new) = replace(ast, node)? {
                let new = with_contracts(ast, node, new);
                done.push(new);
                continue;
            }
            let children = _children(ast, node);
            pending.push((node, Some(children.clone())));
            pending.extend(children.into_iter().rev().map(|child| (child, None)));
            continue;
        };
        let rebuilt = done.split_off(done.len() - children.len());
        let mut new = node;
        if rebuilt != children {
            let call = ast.kind(node) == NodeKind::CallExpr;
            let mut next = rebuilt.into_iter();
            new = ast
                .replace_children(node, &mut |field, old| {
                    if call && field == "callee" {
                        old
                    } else {
                        next.next().unwrap_or(old)
                    }
                })
                .map_err(|error| refusal(ast, node, error.to_string()))?;
        }
        if POSTORDER && let Some(replacement) = replace(ast, new)? {
            new = replacement;
        }
        if new == node {
            done.push(node);
            continue;
        }
        let new = with_contracts(ast, node, new);
        if let Some(reads) = reads.as_deref_mut()
            && matches!(ast.kind(node), NodeKind::AnyExpr | NodeKind::JoinClause)
        {
            reads.push((node, new));
        }
        done.push(new);
    }
    Ok(done.pop().unwrap_or(root))
}

/// `new` with the `def` parameters that `old`, which it stands for, is the argument of: typing
/// checks each argument where it is read.
fn with_contracts(ast: &mut Ast, old: NodeId, new: NodeId) -> NodeId {
    let (Some(from), Some(mut to)) = (Expr::of(ast, old), Expr::of(ast, new)) else {
        return new;
    };
    if from == to {
        return new;
    }
    // The author wrote no name there, so no message may.
    if matches!(to, Expr::NameExpr(_))
        && !matches!(from, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
    {
        ast.note_written(new, old);
    }
    // Substitution can bring the output's own contracts along. The call
    // that reads the output still has to check its argument as well.
    for argument in ast.inlined_arguments(from).to_vec() {
        if !ast.inlined_arguments(to).contains(&argument) {
            to = ast.with_inlined_argument(to, argument);
        }
    }
    to.raw()
}

fn rewrite_value(
    ast: &mut Ast,
    root: Expr,
    replace: &mut dyn FnMut(&mut Ast, Expr) -> Lowered<Option<Expr>>,
) -> Lowered<Expr> {
    let new = rewrite(
        ast,
        root.raw(),
        &mut |ast, node| match Expr::of(ast, node) {
            Some(value) => Ok(replace(ast, value)?.map(Expr::raw)),
            None => Ok(None),
        },
        None,
    )?;
    Ok(Expr::of(ast, new).unwrap_or(root))
}

fn refusal(ast: &Ast, at: NodeId, message: String) -> Arc<Diagnostic> {
    Arc::new(diagnostic(
        span(ast, at),
        "PIE-S2103",
        Severity::Error,
        message,
        None,
    ))
}

impl<'a> Query<'a> {
    pub(crate) fn read(ast: &Ast, body: &SelectBody, rules: &'a StageRules<'a>) -> Self {
        let lets: IndexMap<String, Expr> = body
            .let_clause
            .iter()
            .flat_map(|id| &ast.get(*id).bindings)
            .map(|id| (ast.get(*id).name.clone(), ast.get(*id).expression))
            .collect();
        let outputs: Vec<Output> = body
            .select_items
            .iter()
            .map(|&item| {
                let value = ast.get(item).expression;
                Output {
                    item,
                    name: _projection_output_name(ast, item),
                    value,
                    role: match value {
                        // The query above it checks the `def` parameter that the window fits.
                        Expr::WindowExpr(_) if ast.inlined_arguments(value).is_empty() => {
                            Role::Window
                        }
                        _ if windows_in(ast, value.raw()).is_empty() => Role::Row,
                        _ => Role::Mixed,
                    },
                }
            })
            .collect();
        let mut windows: Vec<Id<WindowExpr>> = body
            .select_items
            .iter()
            .flat_map(|item| windows_in(ast, item.raw()))
            .collect();
        windows.extend(
            body.qualify_clause
                .iter()
                .flat_map(|clause| windows_in(ast, clause.raw())),
        );
        let mut query = Self {
            rules,
            grouped: body.group_by_clause.is_some()
                || body
                    .select_items
                    .iter()
                    .any(|item| has_aggregate(ast, item.raw())),
            joined: !body.join_clauses.is_empty(),
            let_names: lets.keys().map(|name| casefold(name)).collect(),
            lets,
            let_values: BTreeMap::new(),
            let_sizes: BTreeMap::new(),
            let_levels: Measured::new(),
            written: Cell::new(0),
            sets: !sets_of(ast, body.group_by_clause).is_empty(),
            keys: BTreeSet::new(),
            key_values: Vec::new(),
            checks: RefCell::default(),
            key_fields: Vec::new(),
            outputs,
            columns: BTreeSet::new(),
            used_windows: used_windows(ast, body, &windows),
            windows,
        };
        for item in body
            .group_by_clause
            .iter()
            .flat_map(|id| &ast.get(*id).items)
        {
            let key = match ast.get(*item).key {
                NameOrDotted::NameExpr(id) => {
                    query.keys.insert(ast.get(id).name.clone());
                    Expr::NameExpr(id)
                }
                NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            };
            if let Some(field) = query.field(ast, key) {
                query.key_fields.push((field, key));
            }
        }
        query
    }

    /// PIE-S2329 for each `let` whose name an output of another value takes. The query that keeps
    /// the `let`s would not report it: it has no column for each output.
    fn let_conflicts(&self, ast: &Ast, body: &SelectBody) -> Vec<Arc<Diagnostic>> {
        let mut seen = BTreeSet::new();
        let mut conflicts = Vec::new();
        for &id in (body.let_clause.iter()).flat_map(|id| &ast.get(*id).bindings) {
            let name = &ast.get(id).name;
            // That query reports a second `let` of a name and one with an input's name.
            let refused = !seen.insert(name)
                || (self.rules.inputs.iter())
                    .any(|input| input.binding == *name || input.fields.contains(name));
            let taken = body.select_items.iter().any(|&item| {
                _projection_output_name(ast, item).as_ref() == Some(name)
                    && !_selects_binding(ast, item, name)
            });
            if taken && !refused {
                conflicts.push(_invalid_let_name_diagnostic(
                    ast,
                    &LetBindingOrSelectItem::LetBinding(id),
                    name,
                    "Let binding conflicts with projection output name",
                    "",
                ));
            }
        }
        conflicts
    }

    /// The windows whose call has the name of a window function: typing refuses another name,
    /// whatever the call reads.
    fn known_windows(&self, ast: &Ast) -> Vec<Id<WindowExpr>> {
        let mut windows = self.windows.clone();
        windows.retain(|id| is_window_function(&ast.get(*id).identity.name));
        windows
    }

    /// The partition and order keys of `windows` and of the named windows that are read.
    fn window_keys(&self, ast: &Ast, windows: &[Id<WindowExpr>]) -> Vec<Expr> {
        (windows.iter().map(|id| ast.get(*id).spec))
            .chain(self.used_windows.iter().filter_map(|id| ast.get(*id).spec))
            .flat_map(|spec| {
                let spec = ast.get(spec);
                (spec.partition_by.iter().copied())
                    .chain(spec.order_by.iter().map(|item| ast.get(*item).expression))
            })
            .collect()
    }

    /// Whether the windows need a query below theirs.
    fn needs_below(&self, ast: &Ast, body: &SelectBody) -> bool {
        let windows = self.known_windows(ast);
        let key = (self.window_keys(ast, &windows).into_iter()).any(|key| {
            sets::is_constant_flag(ast, key)
                || self.reads_row(ast, key) && !self.single_query_key(ast, key)
        });
        let having = body.group_by_clause.and(body.satisfying_clause);
        let having = having.is_some_and(|clause| {
            let tests = _conjuncts(ast, ast.get(clause).expression);
            tests.into_iter().any(|test| !self.plain_test(ast, test))
        });
        let qualify = (body.qualify_clause)
            .filter(|_| !self.windows.is_empty())
            .is_some_and(|clause| {
                leaves(ast, ast.get(clause).expression).any(|leaf| {
                    // `qualify` reads the grouped rows by their columns.
                    self.grouped && is_semantic_aggregate_call(ast, leaf)
                        || self.rules.project && !self.qualify_column(ast, leaf)
                })
            });
        having
            || qualify
            || key
            || windows.iter().any(|&window| {
                let node = ast.get(window);
                let name = node.identity.name.as_str();
                window_values(ast, window).any(|value| {
                    self.reads_row(ast, value) && !self.single_query_value(ast, value, name)
                })
            })
    }

    /// Whether `having` itself takes `test`: a comparison of selected outputs, literals and
    /// parameters, alone or under `and` and `or`.
    fn plain_test(&self, ast: &Ast, test: Expr) -> bool {
        // `having` refuses a read of another relation by that name.
        if leaves(ast, test).any(|leaf| {
            matches!(
                leaf,
                Expr::AnyExpr(_)
                    | Expr::RelationMembershipExpr(_)
                    | Expr::RelationExistsExpr(_)
                    | Expr::RelationScalarExpr(_)
                    | Expr::CollectRelationExpr(_)
                    | Expr::CapturedFieldExpr(_)
            )
        }) {
            return true;
        }
        match test {
            Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
                let node = ast.get(id);
                self.plain_test(ast, node.left) && self.plain_test(ast, node.right)
            }
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                _ALLOWED_COMPARISON_OPERATORS.contains(&node.operator.as_str())
                    && self.plain_operand(ast, node.left)
                    && self.plain_operand(ast, node.right)
            }
            _ => self.plain_operand(ast, test),
        }
    }

    /// Whether `test` computes a value, or reads an output that does: it can fail for a group that
    /// another test leaves out.
    fn computes(&self, ast: &Ast, test: Expr) -> bool {
        let mut pending = vec![test.raw()];
        while let Some(node) = pending.pop() {
            let computes = match Expr::of(ast, node) {
                Some(Expr::NameExpr(id)) => {
                    (self.output(&ast.get(id).name)).is_some_and(|output| {
                        !self.is_field(ast, output.value)
                            && !is_semantic_aggregate_call(ast, output.value)
                    })
                }
                Some(value) if is_leaf(ast, value) => false,
                Some(Expr::CallExpr(_)) => true,
                Some(Expr::BinaryExpr(id))
                    if !matches!(ast.get(id).operator.as_str(), "and" | "or") =>
                {
                    true
                }
                Some(Expr::UnaryExpr(id)) if ast.get(id).operator == "-" => true,
                _ => {
                    pending.extend(_children(ast, node));
                    false
                }
            };
            if computes {
                return true;
            }
        }
        false
    }

    /// Whether `test` reads outputs alone: `having` refuses any other name, and another relation.
    fn reads_outputs(&self, ast: &Ast, test: Expr) -> bool {
        leaves(ast, test).all(|leaf| match leaf {
            Expr::NameExpr(id) => self.output(&ast.get(id).name).is_some(),
            leaf => matches!(leaf, Expr::CallExpr(_)),
        })
    }

    fn plain_operand(&self, ast: &Ast, value: Expr) -> bool {
        match value {
            Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => true,
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                let Some(output) = self.output(name) else {
                    let field = self.field(ast, value);
                    return !self.keys.contains(name)
                        && !(self.key_fields.iter()).any(|(key, _)| Some(key) == field.as_ref());
                };
                let computed = |key: &String| {
                    (self.lets.get(key)).is_some_and(|value| !self.is_field(ast, *value))
                };
                // Beside a computed key a project's `having` reads no value that is computed from
                // keys alone, but over joined rows. A file's reads each but the key by itself.
                output.role != Role::Row
                    || if self.rules.project {
                        self.joined
                            || self.is_field(ast, output.value)
                            || has_aggregate(ast, output.value.raw())
                            || !self.keys.iter().any(computed)
                    } else {
                        !matches!(output.value, Expr::NameExpr(id) if self.keys.contains(&ast.get(id).name) && computed(&ast.get(id).name))
                    }
            }
            // `sum(revenue)` of a `let` stands for the output that selects the same.
            Expr::CallExpr(id) => match ast.get(id).arguments[..] {
                [Expr::NameExpr(argument)] => {
                    is_semantic_aggregate_call(ast, value)
                        && self.lets.contains_key(&ast.get(argument).name)
                        && self
                            .outputs
                            .iter()
                            .any(|output| shape(ast, output.value) == shape(ast, value))
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether a project's `qualify` itself reads `leaf`, or refuses it by its name: over rows
    /// all but a value that an output computes, over groups an output that is a field, an
    /// aggregate or, over joined rows, a value computed from aggregates, and a `let` name for a
    /// field that an output has.
    fn qualify_column(&self, ast: &Ast, leaf: Expr) -> bool {
        let name = match leaf {
            Expr::NameExpr(id) if self.ambiguous(ast, id, Clause::Qualify).is_some() => {
                return true;
            }
            Expr::NameExpr(id) => Some(&ast.get(id).name),
            Expr::DottedNameExpr(_) => None,
            _ => return true,
        };
        let bound = name.is_some_and(|name| self.lets.contains_key(name));
        if let Some(output) = name.filter(|_| !bound).and_then(|name| self.output(name)) {
            let value = output.value;
            // The query itself refuses a collected list there.
            return output.role != Role::Row
                || matches!(value, Expr::CollectRelationExpr(_))
                || self.is_field(ast, value)
                || if self.grouped {
                    is_semantic_aggregate_call(ast, value)
                        || self.joined && has_aggregate(ast, value.raw())
                } else {
                    matches!(value, Expr::NameExpr(_))
                };
        }
        if !self.grouped {
            return true;
        }
        match self.field(ast, leaf) {
            Some(field) => {
                !self.key_fields.iter().any(|(key, _)| *key == field)
                    || bound
                        && (self.outputs.iter())
                            .any(|output| self.field(ast, output.value).as_ref() == Some(&field))
            }
            None => !name.is_some_and(|name| self.keys.contains(name)),
        }
    }

    fn single_query_key(&self, ast: &Ast, key: Expr) -> bool {
        if self.grouped {
            return self.grouped_input(ast, key);
        }
        !self.joined || self.is_field(ast, key)
    }

    fn single_query_value(&self, ast: &Ast, value: Expr, name: &str) -> bool {
        // An aggregate window reads its groups by the names of their outputs. A qualified field is
        // one if the output has the name of the field, but not over joined rows. Only a project
        // reads there a `let` name that no output has.
        let aggregate = _WINDOW_AGGREGATE_NAMES.contains(&name);
        let reads = |leaf: Expr| match leaf {
            Expr::NameExpr(id)
                if aggregate
                    && self.lets.contains_key(&ast.get(id).name)
                    && self.output(&ast.get(id).name).is_none() =>
            {
                self.joined && self.rules.project && self.grouped_input(ast, leaf)
            }
            Expr::DottedNameExpr(id) if aggregate && !self.joined => (ast.get(id).parts.last())
                .and_then(|name| self.output(name))
                .is_some_and(|output| self.field(ast, output.value) == self.field(ast, leaf)),
            _ => self.grouped_input(ast, leaf),
        };
        // A single file adds up and counts the arithmetic that the aggregate takes.
        if !self.rules.project && matches!(name, "sum" | "avg" | "count") {
            return self.aggregate_takes(ast, name, value)
                && (!self.grouped
                    || leaves(ast, value).all(reads) && !has_aggregate(ast, value.raw()));
        }
        if self.grouped {
            reads(value)
        } else {
            self.is_field(ast, value)
        }
    }

    /// Whether the query has an aggregate call that is no window's.
    fn aggregates(&self, ast: &Ast, body: &SelectBody) -> bool {
        let clauses = [
            body.satisfying_clause.map(Id::raw),
            body.qualify_clause.map(Id::raw),
        ];
        (body.select_items.iter().map(|item| item.raw()))
            .chain(clauses.into_iter().flatten())
            .chain(self.used_windows.iter().map(|window| window.raw()))
            .any(|root| has_aggregate(ast, root))
    }

    /// Whether `sum`, `avg` or `count` takes `value`, each `let` name read as its value.
    fn aggregate_takes(&self, ast: &Ast, name: &str, value: Expr) -> bool {
        let (mut values, mut read) = (vec![value], BTreeSet::new());
        while let Some(value) = values.pop() {
            let (taken, _) = if name == "count" {
                _count_expression_shape(ast, value, true)
            } else {
                let (taken, field, _) = _numeric_literal_argument_shape(ast, value);
                (taken, field)
            };
            if !taken {
                return false;
            }
            values.extend(leaves(ast, value).filter_map(|leaf| match leaf {
                Expr::NameExpr(id) if read.insert(ast.get(id).name.clone()) => {
                    self.lets.get(&ast.get(id).name).copied()
                }
                _ => None,
            }));
        }
        true
    }

    /// The columns that a window of the grouped query itself reads: an output that is a field
    /// or an aggregate. A project over joined rows reads no output with the name of a `let`.
    fn grouped_input(&self, ast: &Ast, value: Expr) -> bool {
        let Expr::NameExpr(id) = value else {
            return false;
        };
        let name = &ast.get(id).name;
        if self.output(name).is_some() || !self.lets.contains_key(name) {
            let named = (self.outputs.iter()).filter(|item| item.name.as_ref() == Some(name));
            let named: Vec<&Output> = named.collect();
            // Two outputs of one name are an error of their own.
            return named.len() > 1
                || named.iter().all(|item| self.window_column(ast, item))
                    && (!named.is_empty() || !self.known(name));
        }
        // A `let` name for a field reads the output of that field. Where an input field has the
        // name of that output too, only a project over joined rows tells them apart.
        let field = self.field(ast, value);
        field.is_some()
            && self.outputs.iter().any(|item| {
                item.role == Role::Row
                    && self.field(ast, item.value) == field
                    && self.tells_apart(item, field.as_ref())
            })
    }

    /// Whether the grouped query itself tells `output`, which is `field`, from the other names.
    fn tells_apart(&self, output: &Output, field: Option<&String>) -> bool {
        let Some(name) = &output.name else {
            return false;
        };
        let same = |other: &&Output| other.name.as_ref() == Some(name);
        self.outputs.iter().filter(same).count() == 1
            && (self.joined && self.rules.project
                || (self.qualified(name)).is_none_or(|shadowed| Some(&shadowed) == field))
    }

    fn window_column(&self, ast: &Ast, output: &Output) -> bool {
        let named_let = (output.name.as_ref()).is_some_and(|name| self.lets.contains_key(name));
        output.role == Role::Row
            && (is_semantic_aggregate_call(ast, output.value)
                || self.is_field(ast, output.value)
                    && !(self.joined && self.rules.project && named_let))
    }

    /// Whether the query gives `name` a meaning below its outputs.
    fn known(&self, name: &str) -> bool {
        self.keys.contains(name)
            || self.lets.contains_key(name)
            || self
                .rules
                .inputs
                .iter()
                .any(|input| input.fields.contains(name))
    }

    fn output(&self, name: &str) -> Option<&Output> {
        self.outputs
            .iter()
            .find(|item| item.name.as_deref() == Some(name))
    }

    /// Whether `value` names a field, directly or through `let` names. The argument of a `def`
    /// that returns it still has a type to fit.
    fn is_field(&self, ast: &Ast, value: Expr) -> bool {
        self.field(ast, value).is_some()
    }

    /// The input and the name of the field that `value` names, if it names one.
    fn field(&self, ast: &Ast, value: Expr) -> Option<String> {
        if !ast.inlined_arguments(value).is_empty() {
            return None;
        }
        self.field_name(ast, value)
    }

    /// An inlined parameter has the same projection key as the field it reads.
    fn field_name(&self, ast: &Ast, value: Expr) -> Option<String> {
        match self.last_name(ast, value) {
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                if self.lets.contains_key(name) {
                    return None;
                }
                Some(self.qualified(name).unwrap_or_else(|| name.clone()))
            }
            Expr::DottedNameExpr(id) => Some(ast.get(id).parts.join(".")),
            _ => None,
        }
    }

    fn reads_row(&self, ast: &Ast, value: Expr) -> bool {
        reads_row(ast, value, &self.lets)
    }

    /// The values of the `let`s and of the computed keys, found once.
    pub(crate) fn expand_lets(&mut self, ast: &mut Ast) -> Lowered<()> {
        if !self.let_values.is_empty() {
            return Ok(());
        }
        for (name, bound) in &self.lets {
            if self.reads_ahead(ast, *bound) {
                continue;
            }
            let size = self.size(ast, *bound);
            let (nodes, levels, ..) = measure(ast, *bound, &self.let_levels, false);
            let bound = self.expanded(ast, *bound)?;
            (self.let_levels).insert(name.clone(), (nodes, levels + 1, None));
            self.let_values.insert(name.clone(), bound);
            self.let_sizes.insert(name.clone(), size);
        }
        let values = &self.let_values;
        (self.lets).retain(|name, _| values.contains_key(name));
        for (place, (name, value)) in self.lets.iter().enumerate() {
            // In a total over it a key is None, and what other keys give, or a constant, is not: with
            // several sets such a key is read by its name alone.
            let computable = self.sets && self.reads_keys(ast, *value, place);
            if self.keys.contains(name) && !self.is_field(ast, *value) && !computable {
                let value = self.expanded(ast, *value)?;
                self.key_values.push((shape(ast, value), name.clone()));
            }
        }
        Ok(())
    }

    /// Whether `value` reads a `let` without a value: its own, a later one or one that does. The
    /// query has that error where the author wrote it, and a window has no part of it.
    fn reads_ahead(&self, ast: &Ast, value: Expr) -> bool {
        let nodes = _tree_nodes(ast, value.raw());
        let rows: HashSet<&str> = (nodes.iter())
            .filter_map(|node| ast.cast::<AnyExpr>(*node))
            .map(|id| ast.get(id).binding_name.as_str())
            .collect();
        nodes.iter().any(|node| {
            ast.cast::<NameExpr>(*node).is_some_and(|id| {
                let name = ast.get(id).name.as_str();
                !rows.contains(name)
                    && self.lets.contains_key(name)
                    && !self.let_values.contains_key(name)
            })
        })
    }

    /// Whether `qualify` reads the groups by a name or a value that the grouped query itself has
    /// no column for, but a query over its windows has: the value of a computed key, written out,
    /// or a `let` name that [`Query::hides_key`].
    fn qualify_reads_no_column(&mut self, ast: &mut Ast, body: &SelectBody) -> bool {
        let Some(clause) = (body.qualify_clause)
            .filter(|_| body.group_by_clause.is_some() && !self.windows.is_empty())
        else {
            return false;
        };
        if self.lets.is_empty() || self.expand_lets(ast).is_err() {
            return false;
        }
        let mut pending = vec![ast.get(clause).expression.raw()];
        while let Some(node) = pending.pop() {
            if let Some(value) = Expr::of(ast, node) {
                // The query itself reads a value of keys, and it reports a name with two meanings.
                if let Ok(Some(_)) = self.key_of(ast, value, Clause::Qualify)
                    && !self.reads_keys(ast, value, self.lets.len())
                {
                    return true;
                }
                if is_leaf(ast, value) {
                    if self.hides_key(ast, value, Clause::Qualify) {
                        return true;
                    }
                    continue;
                }
            }
            pending.extend(_children(ast, node));
        }
        false
    }

    /// Whether a window of a project reads a key by a `let` name that [`Query::hides_key`].
    fn windows_hide_key(&self, ast: &Ast) -> bool {
        let windows = self.known_windows(ast);
        (self.window_keys(ast, &windows).into_iter())
            .chain(windows.iter().flat_map(|id| window_values(ast, *id)))
            .flat_map(|value| leaves(ast, value))
            .any(|leaf| self.hides_key(ast, leaf, Clause::Window))
    }

    /// Whether a grouped query of a project cannot itself read `leaf` of `clause`, a `let` name for
    /// a key. A window reads the first output of that field, `qualify` any, where no other field
    /// has its name. Over joined rows both read the only one, and if that has the name of the `let`
    /// itself, `qualify` finds two meanings.
    fn hides_key(&self, ast: &Ast, leaf: Expr, clause: Clause) -> bool {
        let Expr::NameExpr(id) = leaf else {
            return false;
        };
        let name = &ast.get(id).name;
        let Some(field) = (self.field(ast, leaf)).filter(|field| {
            self.rules.project
                && self.lets.contains_key(name)
                && self.key_fields.iter().any(|(key, _)| key == field)
        }) else {
            return false;
        };
        let mut found = (self.outputs.iter())
            .filter(|item| self.field(ast, item.value).as_ref() == Some(&field));
        if self.output(name).is_some() {
            return self.joined && clause == Clause::Qualify && found.count() == 1;
        }
        if self.joined {
            found.count() != 1
        } else if clause == Clause::Window {
            !found
                .next()
                .is_some_and(|item| self.tells_apart(item, Some(&field)))
        } else {
            !found.any(|item| self.tells_apart(item, Some(&field)))
        }
    }

    /// How many nodes [`Query::expanded`] gives `value`.
    fn size(&self, ast: &Ast, value: Expr) -> usize {
        (_tree_nodes(ast, value.raw()).into_iter())
            .map(|node| self.weight(ast, node))
            .fold(0, usize::saturating_add)
    }

    /// How many nodes [`Query::expanded`] gives `node` itself.
    fn weight(&self, ast: &Ast, node: NodeId) -> usize {
        match Expr::of(ast, node) {
            Some(Expr::NameExpr(id)) => *self.let_sizes.get(&ast.get(id).name).unwrap_or(&1),
            _ => 1,
        }
    }

    /// `value` with each `let` name replaced by its value, and a field of the only input by its
    /// bare name. Two reads of one `let` share its nodes: see [`Query::copied`].
    fn expanded(&self, ast: &mut Ast, value: Expr) -> Lowered<Expr> {
        rewrite_value(ast, value, &mut |ast, value| {
            Ok(match value {
                Expr::NameExpr(id) => self.let_values.get(&ast.get(id).name).copied(),
                // The list that a generator reads is a qualified name in the syntax.
                Expr::GeneratorExpr(_) => Some(value),
                Expr::DottedNameExpr(id)
                    if !self.joined
                        && ast.get(id).parts.len() == 2
                        && self
                            .rules
                            .inputs
                            .iter()
                            .any(|input| input.binding == ast.get(id).parts[0]) =>
                {
                    let node = ast.get(id);
                    let (span, name) = (node.span.clone(), node.parts[1].clone());
                    Some(Expr::NameExpr(ast.push(NameExpr { span, name })))
                }
                _ => None,
            })
        })
    }

    /// `leaf` with the binding of the input that it reads: in an `any(...)` whose rows have the
    /// name and the input of `rows`, where a `let` name stands for its value, or in such a value.
    fn of_input(
        &self,
        ast: &mut Ast,
        leaf: Expr,
        rows: Option<(&str, &StageInput)>,
    ) -> Lowered<Option<Expr>> {
        let read = match leaf {
            Expr::NameExpr(id) => vec![ast.get(id).name.clone()],
            Expr::DottedNameExpr(id) => ast.get(id).parts.clone(),
            _ => return Ok(None),
        };
        if let ([name], Some((written, _))) = (&read[..], rows)
            && name != written
            && self.lets.contains_key(name)
        {
            let value = self.write_out(ast, leaf)?;
            let value = rewrite_value(ast, value, &mut |ast, leaf| self.of_input(ast, leaf, None))?;
            ast.note_written(value.raw(), leaf.raw());
            return Ok(Some(value));
        }
        let inputs = (self.rules.inputs.iter())
            .map(|input| (&*input.binding, input))
            .filter(|(name, _)| rows.is_none_or(|(written, _)| *name != written));
        let found: Vec<_> = inputs
            .chain(rows)
            .filter(|(written, input)| match &read[..] {
                [name] => input.fields.contains(name),
                [head, name] => head == written && input.fields.contains(name),
                _ => false,
            })
            .collect();
        let name = read.last().cloned().unwrap_or_default();
        let span = span(ast, leaf.raw()).clone();
        if let [(_, input)] = &found[..] {
            let parts = vec![input.binding.clone(), name];
            let written = read == parts;
            let node = ast.push(DottedNameExpr { span, parts });
            if !written {
                ast.note_written(node.raw(), leaf.raw());
            }
            return Ok(Some(Expr::DottedNameExpr(node)));
        }
        let names: Vec<String> = (found.iter())
            .map(|(written, _)| format!("{written}.{name}"))
            .collect();
        Err(Arc::new(diagnostic(
            &span,
            "PIE-S2102",
            Severity::Error,
            unread_field_message(&read.join("."), &names),
            None,
        )))
    }

    /// The input fields that a bare `name` can read, each with its binding.
    fn holders(&self, name: &str) -> Vec<String> {
        (self.rules.inputs.iter())
            .filter(|input| input.fields.contains(name))
            .map(|input| format!("{}.{name}", input.binding))
            .collect()
    }

    /// The input field that a bare `name` reads, with its binding.
    fn qualified(&self, name: &str) -> Option<String> {
        <[String; 1]>::try_from(self.holders(name))
            .ok()
            .map(|[field]| field)
    }

    /// Whether an output's name wins over the input fields that have it: in the `qualify` of a
    /// project over the groups of a JOIN.
    fn output_wins(&self, clause: Clause) -> bool {
        clause == Clause::Qualify && self.grouped && self.joined && self.rules.project
    }

    /// Why `id` reads nothing where an output's name can stand (`Clause::Select` is the
    /// `order by` of rows): an input field has it too, or two have it.
    fn ambiguous(&self, ast: &Ast, id: Id<NameExpr>, clause: Clause) -> Option<Arc<Diagnostic>> {
        let name = &ast.get(id).name;
        if self.lets.contains_key(name) {
            return None;
        }
        let output = self.output(name).map(|output| output.value);
        if output.is_some() && self.output_wins(clause) {
            return None;
        }
        let fields = self.holders(name);
        if let [field] = &fields[..] {
            let same = self.field(ast, output?).as_ref() == Some(field);
            // Over groups only `qualify` reads a qualified name, and only a key's.
            let key = self.key_fields.iter().any(|(key, _)| key == field);
            let readable = !self.grouped || clause == Clause::Qualify && key;
            return (!same).then(|| order_output_ambiguity_diagnostic(ast, id, field, readable));
        }
        (!fields.is_empty()).then(|| {
            Arc::new(diagnostic(
                &ast.get(id).span,
                "PIE-S2335",
                Severity::Error,
                format!("Ambiguous field: {name}; write {}", _or_names(&fields)),
                None,
            ))
        })
    }

    /// The output that the bare name `id` reads in `clause` of a grouped query, if it reads one.
    fn output_read(&self, ast: &Ast, id: Id<NameExpr>, clause: Clause) -> Lowered<Option<&Output>> {
        let name = &ast.get(id).name;
        match clause {
            Clause::Select => Ok(None),
            Clause::Having => Ok(self.output(name)),
            Clause::Qualify | Clause::Window => match self.ambiguous(ast, id, clause) {
                Some(refusal) => Err(refusal),
                None => Ok(self
                    .output(name)
                    .filter(|_| self.output_wins(clause) || !self.keys.contains(name))),
            },
        }
    }

    fn last_name(&self, ast: &Ast, value: Expr) -> Expr {
        let mut value = value;
        for _ in 0..self.lets.len() {
            match value {
                Expr::NameExpr(id) => match self.lets.get(&ast.get(id).name) {
                    Some(bound) => value = *bound,
                    None => break,
                },
                _ => break,
            }
        }
        value
    }
}

/// The names, aggregates and reads of other relations in `value` that a query below can hold as
/// columns.
fn is_leaf(ast: &Ast, value: Expr) -> bool {
    match value {
        Expr::NameExpr(_)
        | Expr::DottedNameExpr(_)
        | Expr::AnyExpr(_)
        | Expr::RelationMembershipExpr(_)
        | Expr::RelationExistsExpr(_)
        | Expr::RelationScalarExpr(_)
        | Expr::CollectRelationExpr(_)
        | Expr::CapturedFieldExpr(_)
        | Expr::GeneratorExpr(_)
        | Expr::WindowExpr(_) => true,
        Expr::CallExpr(id) => {
            is_semantic_aggregate_call(ast, value)
                || (ast.get(id).arguments.iter()).any(|item| matches!(item, Expr::GeneratorExpr(_)))
        }
        _ => false,
    }
}

/// A group average, distinct from an average computed by a window.
fn has_mean(ast: &Ast, value: Expr) -> bool {
    leaves(ast, value)
        .any(|leaf| matches!(leaf, Expr::CallExpr(id) if simple_callee(ast, id) == Some("avg")))
}

/// Whether `value` is a `round` that reads a group average.
pub(crate) fn rounds_mean(ast: &Ast, value: Expr) -> bool {
    matches!(value, Expr::CallExpr(id) if simple_callee(ast, id) == Some("round"))
        && has_mean(ast, value)
}

/// Whether `value` reads aggregates and nothing else of the groups: no key and no flag.
fn reads_aggregates(ast: &Ast, value: Expr) -> bool {
    let mut leaves = leaves(ast, value).peekable();
    leaves.peek().is_some()
        && leaves.all(|leaf| is_semantic_aggregate_call(ast, leaf) && !is_flag(ast, leaf))
}

/// Whether `value`, its `let` names resolved, reads the row or the group.
pub(super) fn reads_row(ast: &Ast, value: Expr, lets: &IndexMap<String, Expr>) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        for leaf in leaves(ast, value) {
            match leaf {
                Expr::NameExpr(id) => match lets.get(&ast.get(id).name) {
                    Some(bound) => {
                        if seen.insert(ast.get(id).name.clone()) {
                            pending.push(*bound);
                        }
                    }
                    None => return true,
                },
                _ => return true,
            }
        }
    }
    false
}

pub(crate) fn leaves(ast: &Ast, value: Expr) -> impl Iterator<Item = Expr> + use<> {
    let (mut found, mut pending) = (Vec::new(), vec![value.raw()]);
    while let Some(node) = pending.pop() {
        match Expr::of(ast, node) {
            Some(value) if is_leaf(ast, value) => found.push(value),
            _ => pending.extend(_children(ast, node)),
        }
    }
    found.into_iter()
}

/// See [`Query::used_windows`].
fn used_windows(
    ast: &Ast,
    body: &SelectBody,
    windows: &[Id<WindowExpr>],
) -> Vec<Id<NamedWindowDeclaration>> {
    let bases = windows.iter().filter_map(|id| ast.get(*id).base);
    based_windows(
        ast,
        body,
        bases.map(|base| ast.get(base).name.as_str()).collect(),
    )
}

/// The named windows called `pending` with those that they are based on, in the written order.
fn based_windows<'a>(
    ast: &'a Ast,
    body: &SelectBody,
    mut pending: Vec<&'a str>,
) -> Vec<Id<NamedWindowDeclaration>> {
    if pending.is_empty() {
        return Vec::new();
    }
    // Keep every edge until named-window resolution diagnoses duplicate names.
    let mut bases = HashMap::<&str, Vec<&str>>::new();
    for node in body.named_windows.iter().map(|id| ast.get(*id)) {
        if let Some(base) = node.base {
            bases
                .entry(&node.name)
                .or_default()
                .push(&ast.get(base).name);
        }
    }
    let mut read = HashSet::new();
    while let Some(name) = pending.pop() {
        if read.insert(name)
            && let Some(names) = bases.get(name)
        {
            pending.extend_from_slice(names);
        }
    }
    let mut used = body.named_windows.clone();
    used.retain(|id| read.contains(ast.get(*id).name.as_str()));
    used
}

pub(crate) fn windows_in(ast: &Ast, root: NodeId) -> Vec<Id<WindowExpr>> {
    _tree_nodes(ast, root)
        .into_iter()
        .filter_map(|node| ast.cast::<WindowExpr>(node))
        .collect()
}

/// An aggregate call that is no window's; a flag of a key is none.
#[must_use]
pub fn has_aggregate(ast: &Ast, root: NodeId) -> bool {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if let Some(window) = ast.cast::<WindowExpr>(node) {
            let window = ast.get(window);
            pending.push(window.spec.raw());
            pending.extend(ast.get(window.call).arguments.iter().map(|item| item.raw()));
            continue;
        }
        let call = Expr::of(ast, node).filter(|value| !is_flag(ast, *value));
        if call.is_some_and(|value| is_semantic_aggregate_call(ast, value)) {
            return true;
        }
        pending.extend(_children(ast, node));
    }
    false
}

fn is_window_function(name: &str) -> bool {
    WINDOW_FUNCTION_NAMES.contains(&name) || _WINDOW_AGGREGATE_NAMES.contains(&name)
}

/// Whether argument `index` of the window function `name` is a value of a row: no offset, bucket
/// count or position, which are literals.
#[must_use]
pub fn is_window_value(name: &str, index: usize) -> bool {
    match name {
        "lag" | "lead" => index != 1,
        "ntile" => false,
        "nth_value" => index == 0,
        _ => true,
    }
}

fn window_values(ast: &Ast, window: Id<WindowExpr>) -> impl Iterator<Item = Expr> {
    let node = ast.get(window);
    let arguments = &ast.get(node.call).arguments;
    let found: Vec<Expr> = arguments
        .iter()
        .enumerate()
        .filter(|(index, _)| is_window_value(&node.identity.name, *index))
        .map(|(_, item)| *item)
        .collect();
    found.into_iter()
}

/// The queries being written.
struct Stages {
    /// The rows or groups that the windows read, where the query's own input does not do.
    base: Option<Stage>,
    windows: Stage,
    /// Whether a query over the windows computes with them or tests them.
    computed: bool,
    /// The outputs' names, in lower case.
    outputs: BTreeSet<String>,
    /// The mixed outputs that `qualify` reads.
    shared: Vec<String>,
}

impl Query<'_> {
    /// A declaration that no call reads stays where its names are, with its bases.
    fn unread_windows(&self, ast: &Ast, body: &SelectBody) -> Vec<Id<NamedWindowDeclaration>> {
        let used: HashSet<_> = self.used_windows.iter().copied().collect();
        let unread = (body.named_windows.iter())
            .filter(|id| !used.contains(id))
            .map(|id| ast.get(*id).name.as_str())
            .collect();
        based_windows(ast, body, unread)
    }

    fn split(
        &self,
        ast: &mut Ast,
        owner: NodeId,
        body: &SelectBody,
        nested: bool,
        below: bool,
        names: Option<&totals::TotalNames>,
    ) -> Lowered<Staged> {
        self.refuse_unsplittable(ast, body)?;
        self.refuse_unnamed(ast)?;
        let computed = !self.sets && (nested || body.qualify_clause.is_some());
        let mut stages = Stages {
            base: below.then(Stage::default),
            windows: Stage::default(),
            computed,
            outputs: self
                .outputs
                .iter()
                .filter_map(|item| item.name.as_deref().map(casefold))
                .collect(),
            shared: Vec::new(),
        };
        // Each output without a window is a column of the lowest query, in the select's order.
        let mut held: Vec<Option<Expr>> = Vec::new();
        for output in &self.outputs {
            let holds = output.role == Role::Row
                && output.name.is_some()
                && (below || computed)
                && (self.sets || self.row_column(ast, output.value))
                && (!self.sets || self.is_group_value(ast, output.value)?);
            held.push(if holds {
                let value = output.value;
                Some(self.hold(ast, &mut stages, value, value, Some(output), computed)?)
            } else {
                None
            });
        }
        let mut items = Vec::new();
        for (output, held) in self.outputs.clone().into_iter().zip(held) {
            let value = match held {
                Some(column) => column,
                None => self.over_windows(ast, &mut stages, output.value, &output, names)?,
            };
            items.push((output, value));
        }
        let (satisfying_clause, groups_filter) = self.having(ast, &mut stages, body)?;
        let mut qualify_clause = None;
        let filter = match body.qualify_clause {
            Some(clause) if self.sets => {
                let mut node = ast.get(clause).clone();
                node.expression = self.qualify_sets(ast, &mut stages, node.expression)?;
                qualify_clause = Some(ast.push(node));
                groups_filter
            }
            Some(clause) => {
                let value = ast.get(clause).expression;
                let expression = self.qualify(ast, &mut stages, value)?;
                let span = ast.get(clause).span.clone();
                Some(ast.push(WhereClause { span, expression }))
            }
            None if computed => None,
            None => groups_filter,
        };
        let order_by_clause = match body.order_by_clause {
            Some(clause) => {
                let mut node = ast.get(clause).clone();
                // A project takes a `let` name for a constant as a key, which orders no rows.
                node.items.retain(|item| {
                    let key = ast.get(*item).expression;
                    let constant = matches!(key, Expr::NameExpr(_)) && !self.reads_row(ast, key);
                    self.grouped || !self.rules.project || !constant
                });
                for item in &mut node.items {
                    *item = self.order_item(ast, &mut stages, *item)?;
                }
                (!node.items.is_empty()).then(|| ast.push(node))
            }
            None => None,
        };
        let (named_windows, unread) = if below {
            let mut moved = Vec::new();
            for &id in &self.used_windows {
                moved.push(self.named_window(ast, &mut stages, id)?);
            }
            (moved, self.unread_windows(ast, body))
        } else {
            (body.named_windows.clone(), Vec::new())
        };
        let mut let_clause = None;
        if !stages.shared.is_empty() {
            let mut bindings = Vec::new();
            for (output, value) in &mut items {
                let Some(name) = output
                    .name
                    .clone()
                    .filter(|name| output.role == Role::Mixed && stages.shared.contains(name))
                else {
                    continue;
                };
                let span = ast.get(output.item).span.clone();
                bindings.push(ast.push(LetBinding {
                    span: span.clone(),
                    name: name.clone(),
                    expression: *value,
                }));
                *value = Expr::NameExpr(ast.push(NameExpr { span, name }));
            }
            let_clause = Some(ast.push(LetClause {
                span: body.span.clone(),
                bindings,
            }));
        }
        let select_items = items
            .into_iter()
            .map(|(output, value)| {
                let mut node = ast.get(output.item).clone();
                let plain = matches!(value, Expr::NameExpr(id)
                    if Some(&ast.get(id).name) == output.name.as_ref());
                node.alias = if plain { None } else { output.name };
                node.expression = value;
                ast.push(node)
            })
            .collect();
        let last = |from_clause| SelectBody {
            span: body.span.clone(),
            from_clause: SelectFrom::FromClause(from_clause),
            where_clause: filter,
            group_by_clause: None,
            select_items,
            order_by_clause,
            limit_clause: body.limit_clause,
            satisfying_clause: None,
            qualify_clause,
            let_clause,
            named_windows: if computed {
                Vec::new()
            } else {
                named_windows.clone()
            },
            join_clauses: Vec::new(),
            distinct_clause: body.distinct_clause,
            naming_declarations: Vec::new(),
            join_filters: Vec::new(),
        };
        let mut written: Vec<(String, Id<SelectBody>)> = Vec::new();
        // The query's own input and clauses belong to the lowest one.
        let checked = self.checked_lets(ast, body.let_clause);
        let lowest = |select_items, named_windows| SelectBody {
            let_clause: checked,
            select_items,
            named_windows,
            order_by_clause: None,
            limit_clause: None,
            satisfying_clause,
            qualify_clause: None,
            distinct_clause: None,
            ..body.clone()
        };
        if let Some(base) = stages.base {
            let prefix = if self.grouped { GROUPS } else { ROWS };
            let select_items = base.finish(ast);
            let node = ast.push(lowest(select_items, unread));
            written.push((format!("{prefix}{}", self.rules.key), node));
        }
        if computed {
            let select_items = stages.windows.finish(ast);
            let node = match written.last() {
                None => lowest(select_items, named_windows.clone()),
                Some((name, _)) => SelectBody {
                    span: body.span.clone(),
                    from_clause: SelectFrom::FromClause(from(ast, body, name)),
                    where_clause: groups_filter,
                    group_by_clause: None,
                    select_items,
                    order_by_clause: None,
                    limit_clause: None,
                    satisfying_clause: None,
                    qualify_clause: None,
                    let_clause: None,
                    named_windows: named_windows.clone(),
                    join_clauses: Vec::new(),
                    distinct_clause: None,
                    naming_declarations: Vec::new(),
                    join_filters: Vec::new(),
                },
            };
            written.push((format!("{WINDOWS}{}", self.rules.key), ast.push(node)));
        }
        let Some((name, _)) = written.last() else {
            return Ok(Staged::Whole);
        };
        let from_clause = from(ast, body, name);
        let last = last(from_clause);
        Ok(Staged::Split {
            below: written,
            owner: with_body(ast, owner, from_clause, last),
        })
    }

    /// What no split can hold, at the first window that it would move.
    fn refuse_unsplittable(&self, ast: &Ast, body: &SelectBody) -> Lowered<()> {
        let mut pending: Vec<(NodeId, Option<String>)> = (body.select_items.iter())
            .map(|item| (item.raw(), None))
            .chain(body.qualify_clause.map(|clause| (clause.raw(), None)))
            .collect();
        while let Some((node, holder)) = pending.pop() {
            let value = Expr::of(ast, node);
            if let Some(Expr::WindowExpr(window)) = value {
                if let Some(holder) = holder {
                    return Err(refusal(
                        ast,
                        node,
                        format!(
                            "A window call cannot stand inside {holder}: select the window under \
                             a name in one query, and write {holder} over that name in another \
                             that reads it with `from`"
                        ),
                    ));
                }
                let window = ast.get(window);
                let holder = Some(format!("{}()", callee_name(ast, window.call)));
                let arguments = ast.get(window.call).arguments.iter().map(|item| item.raw());
                pending.extend(
                    arguments
                        .chain([window.spec.raw()])
                        .map(|item| (item, holder.clone())),
                );
                continue;
            }
            let holder = holder.or_else(|| match value {
                Some(Expr::CallExpr(id)) if is_leaf(ast, Expr::CallExpr(id)) => {
                    Some(format!("{}()", callee_name(ast, id)))
                }
                Some(value) if is_leaf(ast, value) => Some("a read of another relation".into()),
                _ => None,
            });
            pending.extend(
                _children(ast, node)
                    .into_iter()
                    .map(|child| (child, holder.clone())),
            );
        }
        match (self.rules.unsplittable, self.windows.first()) {
            (Some(why), _) if self.sets => Err(refusal(
                ast,
                body.group_by_clause.map_or(body.from_clause.raw(), Id::raw),
                format!(
                    "Several grouping sets need a query of their own, and {why}: write that in one \
                     query and the groups in another, of which one reads the other with `from`"
                ),
            )),
            (Some(why), None) => Err(refusal(
                ast,
                body.satisfying_clause
                    .map_or(body.from_clause.raw(), Id::raw),
                format!(
                    "This `having` needs a query of its own, and {why}: select the values that \
                     it reads under names, and filter in another query that reads it with `from`"
                ),
            )),
            (Some(why), Some(window)) => Err(refusal(
                ast,
                window.raw(),
                format!(
                    "A window over computed values, or inside an expression, needs a query of \
                     its own, and {why}: compute the values in one query, take the windows in \
                     another that reads it with `from`, and compute over them in a third"
                ),
            )),
            _ => Ok(()),
        }
    }

    /// An output that needs a name. The query itself would report it, and a column below has one.
    fn refuse_unnamed(&self, ast: &Ast) -> Lowered<()> {
        for output in self.outputs.iter().filter(|output| output.name.is_none()) {
            if let Expr::WindowExpr(window) = output.value {
                let name = callee_name(ast, ast.get(window).call);
                let message = format!(
                    "Unsupported window computation for function {name}: requires a direct \
                     selected output alias"
                );
                return Err(refusal(ast, window.raw(), message));
            }
            // Over rows a file's last query selects the value as the query itself does.
            if !self.grouped && !self.rules.project {
                continue;
            }
            let aggregate = leaves(ast, output.value).find_map(|leaf| match leaf {
                Expr::CallExpr(call) if is_semantic_aggregate_call(ast, leaf) => Some(call),
                _ => None,
            });
            if let Some(call) = aggregate {
                return Err(aggregate_alias_required_diagnostic(ast, call));
            }
            let unnamed = _unnamed_projection_diagnostic(ast, output.item, CheckMode::Strict);
            if let Some(unnamed) = unnamed {
                return Err(unnamed);
            }
        }
        Ok(())
    }

    /// `value`, which the author wrote as `read`, as a column of the lowest query, read where the
    /// final query reads it.
    fn hold(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        value: Expr,
        read: Expr,
        name: Option<&Output>,
        computed: bool,
    ) -> Lowered<Expr> {
        if self.sets && !self.is_group_value(ast, value)? {
            // The query of the groups holds no value that computes with them.
            return self.rewrite_columns(ast, value, &mut |ast, value| {
                if let Some(value) = self.constant(ast, value)? {
                    return Ok(Some(value));
                }
                if !self.is_group_value(ast, value)? {
                    return Ok(None);
                }
                let value = (self.key_of(ast, value, Clause::Select)?).unwrap_or(value);
                self.hold(ast, stages, value, value, None, computed)
                    .map(Some)
            });
        }
        let key = self.key(ast, value, Clause::Select)?;
        let value = match &mut stages.base {
            Some(base) => {
                let taken = self.taken(ast, value, &stages.outputs);
                base.column(ast, value, key.clone(), read, name, &taken)
            }
            None => value,
        };
        Ok(if computed {
            let taken = self.taken(ast, value, &stages.outputs);
            (stages.windows).column(ast, value, key, read, name, &taken)
        } else {
            value
        })
    }

    /// The names that a column of `value` may not take: `outputs`, and each `let` that begins with its
    /// readable name. The query that keeps the `let`s refuses the name of one for another value.
    fn taken<'n>(
        &self,
        ast: &Ast,
        value: Expr,
        outputs: &'n BTreeSet<String>,
    ) -> Cow<'n, BTreeSet<String>> {
        let name = casefold(&readable_name(ast, value));
        let lets = self.let_names.range(name.clone()..);
        let mut lets = lets.take_while(|own| own.starts_with(&name)).peekable();
        if matches!(value, Expr::NameExpr(_)) || lets.peek().is_none() {
            return Cow::Borrowed(outputs);
        }
        Cow::Owned(outputs.iter().chain(lets).cloned().collect())
    }

    /// Keep a calculation over aggregates intact. A round over an average
    /// needs the average itself and the precision of its argument. Where
    /// the guard uses keys or flags, keep it with the round in the groups.
    fn group_calculation(&self, ast: &Ast, value: Expr) -> bool {
        if reads_aggregates(ast, value) {
            return true;
        }
        let average =
            |leaf| matches!(leaf, Expr::CallExpr(id) if simple_callee(ast, id) == Some("avg"));
        if !leaves(ast, value).any(average)
            || !leaves(ast, value).all(|leaf| {
                is_semantic_aggregate_call(ast, leaf) || self.reads_keys(ast, leaf, self.lets.len())
            })
        {
            return false;
        }
        _tree_nodes(ast, value.raw()).into_iter().any(|node| {
            let Some(call) = ast.cast::<CallExpr>(node) else {
                return false;
            };
            simple_callee(ast, call) == Some("round")
                && ast
                    .get(call)
                    .arguments
                    .first()
                    .is_some_and(|&arg| !average(arg) && leaves(ast, arg).any(average))
        })
    }

    /// A branch that the reader can skip must keep its checks there. Stop at the
    /// aggregates, including a rounded average and the zero of an empty sum.
    fn rewrite_columns(
        &self,
        ast: &mut Ast,
        root: Expr,
        replace: &mut dyn FnMut(&mut Ast, Expr) -> Lowered<Option<Expr>>,
    ) -> Lowered<Expr> {
        if !self.sets || !self.rules.project {
            return rewrite_value(ast, root, replace);
        }
        let mut guarded = HashSet::new();
        rewrite_value(ast, root, &mut |ast, value| {
            if guarded.contains(&value)
                && !is_leaf(ast, value)
                && self.group_calculation(ast, value)
            {
                let direct = matches!(value, Expr::CallExpr(id)
                    if matches!(simple_callee(ast, id), Some("round" | "coalesce"))
                        && ast.get(id).arguments.iter().all(|arg|
                            matches!(arg, Expr::LiteralExpr(_)) || is_semantic_aggregate_call(ast, *arg)));
                if !direct {
                    return Ok(None);
                }
            }
            let column = replace(ast, value)?;
            if column.is_none() && !guarded.contains(&value) {
                let mut guard = |part: Expr| {
                    guarded.extend(
                        _tree_nodes(ast, part.raw())
                            .into_iter()
                            .filter_map(|node| Expr::of(ast, node)),
                    );
                };
                match value {
                    Expr::ConditionalExpr(id) => {
                        guard(ast.get(id).when_true);
                        guard(ast.get(id).when_false);
                    }
                    Expr::BinaryExpr(id)
                        if matches!(ast.get(id).operator.as_str(), "and" | "or") =>
                    {
                        guard(ast.get(id).right);
                    }
                    Expr::BetweenExpr(id) => guard(ast.get(id).upper),
                    Expr::CallExpr(id) if simple_callee(ast, id) == Some("coalesce") => {
                        ast.get(id)
                            .arguments
                            .iter()
                            .skip(1)
                            .copied()
                            .for_each(guard);
                    }
                    _ => {}
                }
            }
            Ok(column)
        })
    }

    /// Whether `value` is a key, a flag, an aggregate or a read that the query of the groups holds.
    /// In a project that query also computes what reads aggregates alone, so that an average is
    /// rounded once, with what stands around it.
    fn is_group_value(&self, ast: &mut Ast, value: Expr) -> Lowered<bool> {
        Ok(is_leaf(ast, value)
            || self.rules.project && self.group_calculation(ast, value)
            || self.key_of(ast, value, Clause::Select)?.is_some())
    }

    /// The shape of `value` of `clause`, each input field in it under the name of its input. A name
    /// that a window over groups cannot read stays as written, for the query to report.
    fn key(&self, ast: &mut Ast, value: Expr, clause: Clause) -> Lowered<String> {
        // Check the form of each aggregate, even inside a computed key.
        // Neither an implicit cast nor a call around a let is a field rename.
        for leaf in leaves(ast, value) {
            let Expr::CallExpr(id) = leaf else {
                continue;
            };
            let Some(&arg) = ast.get(id).arguments.first() else {
                continue;
            };
            let Some(name) = semantic_aggregate_call_name(ast, leaf) else {
                continue;
            };
            let refused_let = FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&name.as_str())
                && matches!(arg, Expr::NameExpr(id) if self.lets.contains_key(&ast.get(id).name))
                && !aggregate_reads_let_values(ast, &name, arg, Some(&self.lets));
            // A projected min/max can also read arithmetic of fields.
            let unsupported = has_contract(ast, arg)
                && !accepts_argument_form(ast, &name, arg, None)
                && !(matches!(name.as_str(), MIN_AGGREGATE_NAME | MAX_AGGREGATE_NAME)
                    && is_field_arithmetic(ast, arg));
            if refused_let || unsupported {
                return Ok(format!("{value:?}"));
            }
        }
        let value = rewrite_value(ast, value, &mut |ast, value| {
            let Expr::NameExpr(id) = value else {
                return Ok(None);
            };
            if self.grouped && clause == Clause::Window && self.ambiguous(ast, id, clause).is_some()
            {
                return Ok(None);
            }
            let Some(field) = self.field_name(ast, value) else {
                return Ok(None);
            };
            let span = ast.get(id).span.clone();
            let parts = field.split('.').map(str::to_owned).collect();
            Ok(Some(Expr::DottedNameExpr(
                ast.push(DottedNameExpr { span, parts }),
            )))
        })?;
        let text = shape(ast, value);
        Ok(self.rules.reads.told_apart(ast, value, text))
    }

    /// A total over a key has None for it, even if its let binds a constant.
    fn reads_group(&self, ast: &Ast, value: Expr) -> bool {
        let is_key =
            |leaf| matches!(leaf, Expr::NameExpr(id) if self.keys.contains(&ast.get(id).name));
        self.reads_row(ast, value) || self.sets && leaves(ast, value).any(is_key)
    }

    /// `value` without a row to read, as the final query writes it: its lets stand below.
    fn constant(&self, ast: &mut Ast, value: Expr) -> Lowered<Option<Expr>> {
        if self.reads_group(ast, value) {
            return Ok(None);
        }
        // The author's own nodes stay: a warning finds its value by them.
        let value = rewrite_value(ast, value, &mut |ast, value| match value {
            Expr::NameExpr(id) if self.let_values.contains_key(&ast.get(id).name) => {
                self.write_out(ast, value).map(Some)
            }
            _ => Ok(None),
        })?;
        Ok(Some(value))
    }

    /// A select item's value over the columns of the queries below the final one.
    fn over_windows(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        value: Expr,
        output: &Output,
        names: Option<&totals::TotalNames>,
    ) -> Lowered<Expr> {
        if let Some(value) = self.constant(ast, value)? {
            return Ok(value);
        }
        let whole = Some(output).filter(|output| output.role == Role::Window);
        let mut rounds = totals::Rounds::default();
        let mut together = HashSet::new();
        let value = self.rewrite_columns(ast, value, &mut |ast, value| {
            if let Some(names) = names
                && rounds_mean(ast, value)
            {
                let exact = self.protect(ast, value, Clause::Select, names, &mut rounds);
                if exact && self.sets && self.rules.project {
                    // A calculation over just the aggregates must not round the average below.
                    together.extend(_tree_nodes(ast, value.raw()));
                }
            }
            if let Some(input) = rounds.mean(ast, value) {
                let mean = self.mean(ast, value, input, |ast, part| {
                    self.hold(ast, stages, part, value, None, stages.computed)
                })?;
                return Ok(Some(mean));
            }
            if together.contains(&value.raw())
                && !is_leaf(ast, value)
                && self.key_of(ast, value, Clause::Select)?.is_none()
            {
                return Ok(None);
            }
            self.column_of(ast, stages, value, Clause::Select, value, whole)
        })?;
        let lowered = self.boundaries(ast, value.raw(), &rounds, None)?;
        Ok(Expr::of(ast, lowered).unwrap_or(value))
    }

    /// The column for a window, a name, an aggregate or a computed GROUP BY key of `clause`, which
    /// the author wrote as `read`.
    fn column_of(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        value: Expr,
        clause: Clause,
        read: Expr,
        name: Option<&Output>,
    ) -> Lowered<Option<Expr>> {
        let computed = stages.computed;
        if let Expr::WindowExpr(window) = value {
            let window = Expr::WindowExpr(self.window(ast, stages, window)?);
            if !computed {
                return Ok(Some(window));
            }
            // Over the query's own input the arguments still have their two spellings. The names of
            // a stage's columns are no input fields.
            let key = match stages.base {
                Some(_) => shape(ast, window),
                None => self.key(ast, window, Clause::Window)?,
            };
            let taken = self.taken(ast, window, &stages.outputs);
            let column = (stages.windows).column(ast, window, key, read, name, &taken);
            return Ok(Some(column));
        }
        if let Some(key) = self.key_of(ast, value, clause)? {
            return self.hold(ast, stages, key, read, None, computed).map(Some);
        }
        let whole = self.sets && self.rules.project && self.group_calculation(ast, value);
        if !is_leaf(ast, value) && !whole {
            return Ok(None);
        }
        if let Some(value) = self.constant(ast, value)? {
            return Ok(Some(value));
        }
        let value = self.resolved(ast, value, clause)?;
        self.hold(ast, stages, value, read, None, computed)
            .map(Some)
    }

    /// The name of the computed GROUP BY key whose value `value`, of `clause`, writes out.
    pub(crate) fn key_of(
        &self,
        ast: &mut Ast,
        value: Expr,
        clause: Clause,
    ) -> Lowered<Option<Expr>> {
        // A literal must stay written out, for example the places of round(). Inspect only
        // the spelling here: an expanded let can have many paths to one node.
        let mut plain = value;
        while let Expr::UnaryExpr(id) = plain
            && matches!(ast.get(id).operator.as_str(), "+" | "-")
        {
            plain = ast.get(id).operand;
        }
        if matches!(plain, Expr::LiteralExpr(_))
            || matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
            || !self.key_sized(ast, value, clause)?
        {
            return Ok(None);
        }
        let read = rewrite_value(ast, value, &mut |ast, leaf| match leaf {
            Expr::NameExpr(id) => {
                let output = self.output_read(ast, id, clause)?;
                Ok(output.map(|output| output.value))
            }
            leaf => Ok(is_leaf(ast, leaf).then_some(leaf)),
        })?;
        // In a total over this key, what other keys give still has a value.
        if self.sets && self.reads_keys(ast, read, self.lets.len()) {
            return Ok(None);
        }
        let expanded = self.expanded(ast, read)?;
        let written = shape(ast, expanded);
        // Grouping sets compare even aliases for duplicate keys. Only a computation
        // itself can replace a written expression (as in _resolve_group_keys).
        let found = self.key_values.iter().find(|(key, name)| {
            *key == written
                && self.lets.get(name).is_some_and(|value| {
                    !matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                })
        });
        let Some((_, name)) = found else {
            return Ok(None);
        };
        if has_contract(ast, read) {
            self.checks.borrow_mut().insert(value, read);
        }
        let (span, name) = (span(ast, value.raw()).clone(), name.clone());
        Ok(Some(Expr::NameExpr(ast.push(NameExpr { span, name }))))
    }

    /// Typing checks an inlined argument in its original row scope. Replacing
    /// a whole expression by a key name otherwise discards its inner checks.
    fn checked_lets(&self, ast: &mut Ast, clause: Option<Id<LetClause>>) -> Option<Id<LetClause>> {
        let mut lets = ast.get(clause?).clone();
        if self.checks.borrow().is_empty() {
            return clause;
        }
        for (i, &expression) in self.checks.borrow().values().enumerate() {
            let binding = LetBinding {
                span: span(ast, expression.raw()).clone(),
                name: format!("$key{i}"),
                expression,
            };
            lets.bindings.push(ast.push(binding));
        }
        Some(ast.push(lets))
    }

    /// Whether `value` of `clause`, with the value of each output that it reads, has the size of a
    /// computed key. Values that read each `let` twice grow fast, and the values of a long clause
    /// hold each other: only one of that size is worth a copy, and no count goes past the largest.
    fn key_sized(&self, ast: &Ast, value: Expr, clause: Clause) -> Lowered<bool> {
        let sizes = || (self.key_values.iter()).filter_map(|(_, name)| self.let_sizes.get(name));
        let Some(&largest) = sizes().max() else {
            return Ok(false);
        };
        let mut size = 0_usize;
        // Each node, and whether a name there can be an output's.
        let mut pending = vec![(value.raw(), true)];
        while let Some((node, mut outputs)) = pending.pop() {
            if let Some(read) = Expr::of(ast, node) {
                if let Expr::NameExpr(id) = read
                    && outputs
                    && let Some(output) = self.output_read(ast, id, clause)?
                {
                    pending.push((output.value.raw(), false));
                    continue;
                }
                outputs = outputs && !is_leaf(ast, read);
            }
            size = size.saturating_add(self.weight(ast, node));
            if size > largest {
                return Ok(false);
            }
            let children = _children(ast, node).into_iter().rev();
            pending.extend(children.map(|child| (child, outputs)));
        }
        Ok(sizes().any(|key| *key == size))
    }

    /// Whether an output computes with a window and a group average: a `round` of the outputs then
    /// takes the exact average, also over several grouping sets.
    pub(crate) fn mixes_means(&self, ast: &Ast) -> bool {
        (self.outputs.iter()).any(|item| item.role == Role::Mixed && has_mean(ast, item.value))
    }

    /// The GROUP BY key that is the field that `value` names.
    pub(crate) fn key_field(&self, ast: &mut Ast, value: Expr) -> Option<Expr> {
        let field = self.field(ast, value)?;
        let (_, key) = self.key_fields.iter().find(|(key, _)| *key == field)?;
        let at = span(ast, value.raw()).clone();
        match *key {
            Expr::NameExpr(id) => {
                let mut node = ast.get(id).clone();
                node.span = at;
                Some(Expr::NameExpr(ast.push(node)))
            }
            Expr::DottedNameExpr(id) => {
                let mut node = ast.get(id).clone();
                node.span = at;
                Some(Expr::DottedNameExpr(ast.push(node)))
            }
            _ => None,
        }
    }

    /// `value` of `clause` in the terms of the grouped query: the name of an output that it reads
    /// is what that selects, and a computed key's value is the key's name. Over rows a name reads
    /// the input alone.
    fn resolved(&self, ast: &mut Ast, value: Expr, clause: Clause) -> Lowered<Expr> {
        if !self.grouped {
            return Ok(value);
        }
        rewrite_value(ast, value, &mut |ast, value| {
            if let Some(key) = self.key_of(ast, value, clause)? {
                return Ok(Some(key));
            }
            let Expr::NameExpr(id) = value else {
                let key = self.key_field(ast, value);
                return Ok(key.or_else(|| is_leaf(ast, value).then_some(value)));
            };
            if let Some(output) = self.output_read(ast, id, clause)? {
                let (value, row) = (output.value, output.role == Role::Row);
                return Ok(Some(if row {
                    self.copied(ast, value)?
                } else {
                    Expr::NameExpr(id)
                }));
            }
            if self.keys.contains(&ast.get(id).name) {
                return Ok(Some(value));
            }
            if let Some(key) = self.key_field(ast, value) {
                return Ok(Some(key));
            }
            let name = &ast.get(id).name;
            if self.lets.contains_key(name) && !self.is_field(ast, value) {
                // A file's `qualify` reads a `let` over the keys alone.
                if clause == Clause::Qualify
                    && !self.rules.project
                    && self.reads_keys(ast, value, self.lets.len())
                {
                    let value = self.write_out(ast, value)?;
                    return self.resolved(ast, value, Clause::Select).map(Some);
                }
                let hint = no_key_hint(name);
                return Err(_unknown_field_diagnostic(ast, &Field::NameExpr(id), &hint));
            }
            Ok(Some(value))
        })
    }

    /// Whether `value`, its `let` names resolved, reads GROUP BY keys alone. It reads none of the
    /// `let` names from the one at `before` on.
    fn reads_keys(&self, ast: &Ast, value: Expr, before: usize) -> bool {
        // Each `let` once: values that read one twice grow fast.
        let mut seen = BTreeSet::new();
        let mut pending = vec![(value, before)];
        while let Some((value, before)) = pending.pop() {
            for leaf in leaves(ast, value) {
                if let Expr::NameExpr(id) = leaf {
                    let name = &ast.get(id).name;
                    if self.keys.contains(name) {
                        continue;
                    }
                    if !self.is_field(ast, leaf) {
                        match self.lets.get_full(name) {
                            Some((place, _, bound)) if place < before => {
                                if seen.insert(place) {
                                    pending.push((*bound, place));
                                }
                            }
                            _ => return false,
                        }
                        continue;
                    }
                }
                let field = self.field(ast, leaf);
                if field.is_none_or(|field| !self.key_fields.iter().any(|(key, _)| *key == field)) {
                    return false;
                }
            }
        }
        true
    }

    /// `value` with each `let` name replaced by its value, in nodes of its own. `let`s that read
    /// one twice grow fast: past the limit of a single file's expressions the query is refused, in
    /// a single file past the limit of their levels too.
    fn write_out(&self, ast: &mut Ast, value: Expr) -> Lowered<Expr> {
        let nodes = (self.written.get()).saturating_add(self.size(ast, value));
        self.written.set(nodes);
        let levels = if self.rules.project {
            0
        } else {
            measure(ast, value, &self.let_levels, false).1
        };
        if _exceeds(i64::try_from(nodes).unwrap_or(i64::MAX), levels) {
            return Err(_inline_expansion_diagnostic(ast, value.raw(), None, levels));
        }
        let value = self.expanded(ast, value)?;
        self.copied(ast, value)
    }

    /// [`copied`], of a value.
    fn copied(&self, ast: &mut Ast, value: Expr) -> Lowered<Expr> {
        let copy = copied(ast, value.raw(), self.rules.occurrences, None)?;
        let calls = |ast: &Ast, root| {
            let calls = _tree_nodes(ast, root).into_iter();
            calls
                .filter_map(|node| ast.cast::<CallExpr>(node))
                .map(|call| call_key(&ast.get(call).span))
                .collect::<Vec<_>>()
        };
        let pairs = calls(ast, value.raw()).into_iter().zip(calls(ast, copy));
        self.rules.copies.borrow_mut().extend(pairs);
        Ok(Expr::of(ast, copy).unwrap_or(value))
    }

    /// `window` over the columns of the query below, or as written where it reads the input.
    fn window(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        window: Id<WindowExpr>,
    ) -> Lowered<Id<WindowExpr>> {
        if stages.base.is_none() {
            return Ok(window);
        }
        let mut node = ast.get(window).clone();
        let mut call = ast.get(node.call).clone();
        for argument in &mut call.arguments {
            *argument = self.window_input(ast, stages, *argument)?;
        }
        node.call = ast.push(call);
        node.spec = self.spec(ast, stages, node.spec)?;
        Ok(ast.push(node))
    }

    fn named_window(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        window: Id<NamedWindowDeclaration>,
    ) -> Lowered<Id<NamedWindowDeclaration>> {
        let mut node = ast.get(window).clone();
        let Some(spec) = node.spec else {
            return Ok(window);
        };
        node.spec = Some(self.spec(ast, stages, spec)?);
        Ok(ast.push(node))
    }

    fn spec(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        spec: Id<WindowSpec>,
    ) -> Lowered<Id<WindowSpec>> {
        let mut node = ast.get(spec).clone();
        for key in &mut node.partition_by {
            *key = self.window_input(ast, stages, *key)?;
        }
        for item in &mut node.order_by {
            let mut order = ast.get(*item).clone();
            order.expression = self.window_input(ast, stages, order.expression)?;
            *item = ast.push(order);
        }
        // A frame's offset is a literal, or a `let` name for one.
        let frame = rewrite(
            ast,
            node.frame.raw(),
            &mut |ast, bound| match Expr::of(ast, bound) {
                Some(offset) => Ok(self.constant(ast, offset)?.map(Expr::raw)),
                None => Ok(None),
            },
            None,
        )?;
        node.frame = ast.cast(frame).unwrap_or(node.frame);
        Ok(ast.push(node))
    }

    /// A key or an argument of a window, whole, as one column of the query below.
    fn window_input(&self, ast: &mut Ast, stages: &mut Stages, value: Expr) -> Lowered<Expr> {
        if let Some(value) = self.constant(ast, value)?
            && !sets::is_constant_flag(ast, value)
        {
            return Ok(value);
        }
        let held = self.resolved(ast, value, Clause::Window)?;
        if stages.base.is_none()
            && held != value
            && matches!(held, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        {
            ast.note_written(held.raw(), value.raw());
        }
        self.hold(ast, stages, held, value, None, false)
    }

    /// A selected group key stays a column even when its `let` is constant: an order by its
    /// output name must still show that the order includes the key.
    fn row_column(&self, ast: &Ast, value: Expr) -> bool {
        matches!(value, Expr::NameExpr(id) if self.keys.contains(&ast.get(id).name))
            || self.reads_row(ast, value)
    }

    /// See [`Query::columns`].
    fn find_columns(&mut self, ast: &mut Ast) -> Lowered<()> {
        let mut held = BTreeSet::new();
        for output in &self.outputs {
            if let Some(name) = &output.name
                && output.role == Role::Row
                && self.row_column(ast, output.value)
                && held.insert(self.key(ast, output.value, Clause::Select)?)
            {
                self.columns.insert(name.clone());
            }
        }
        Ok(())
    }

    /// Whether `having`, or a window over groups, reads an output that is none of the columns.
    fn reads_no_column(&self, ast: &Ast, body: &SelectBody) -> bool {
        let having = body.satisfying_clause.map(|id| ast.get(id).expression);
        if having.is_some_and(|test| !self.reads_columns(ast, test, false)) {
            return true;
        }
        if !self.grouped {
            return false;
        }
        let windows = self.known_windows(ast);
        (self.window_keys(ast, &windows).into_iter()).any(|key| !self.reads_columns(ast, key, true))
            || windows.iter().any(|&window| {
                // An aggregate window reads a `let` name only over the joined rows of a project.
                let name = ast.get(window).identity.name.as_str();
                let lets =
                    !_WINDOW_AGGREGATE_NAMES.contains(&name) || self.joined && self.rules.project;
                window_values(ast, window).any(|value| !self.reads_columns(ast, value, lets))
            })
    }

    /// Whether each output without a window that `value` reads is one of the columns. With `lets`
    /// a `let` name for a field reads the one column of that field.
    fn reads_columns(&self, ast: &Ast, value: Expr, lets: bool) -> bool {
        leaves(ast, value).all(|leaf| {
            let name = match leaf {
                Expr::NameExpr(id) => &ast.get(id).name,
                // An aggregate window reads the output of a key by the key's qualified name.
                Expr::DottedNameExpr(id) => match ast.get(id).parts.last() {
                    Some(name) => name,
                    None => return true,
                },
                _ => return true,
            };
            if self.columns.contains(name) {
                return true;
            }
            if lets
                && self.lets.contains_key(name)
                && let Some(field) = self.field(ast, leaf)
            {
                let same = |item: &&Output| self.field(ast, item.value).as_ref() == Some(&field);
                return (self.outputs.iter().find(same))
                    .is_none_or(|item| self.tells_apart(item, Some(&field)));
            }
            (self.output(name)).is_none_or(|output| output.role != Role::Row)
        })
    }

    /// The tests that stay in `having`, and the others as the `where` of the query above: in both
    /// those that compute nothing first, and none that stays behind one that it may need.
    fn having(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        body: &SelectBody,
    ) -> Lowered<HavingTests> {
        let Some(clause) = body.satisfying_clause.filter(|_| stages.base.is_some()) else {
            return Ok((body.satisfying_clause, None));
        };
        // The groups are filtered before any window is computed.
        for leaf in leaves(ast, ast.get(clause).expression) {
            if let Expr::NameExpr(id) = leaf
                && (self.output(&ast.get(id).name)).is_some_and(|output| output.role != Role::Row)
            {
                return Err(_unsupported_output_diagnostic(ast, id));
            }
        }
        let mut conditions = _conjuncts(ast, ast.get(clause).expression);
        let stays =
            |test| !self.sets && self.plain_test(ast, test) && self.reads_columns(ast, test, false);
        if conditions.iter().all(|test| stays(*test)) {
            return Ok((Some(clause), None));
        }
        // The tests that compute nothing protect the others, which keep their order. So one that
        // computes stands above too where one before it does.
        conditions.sort_by_key(|test| self.computes(ast, *test));
        let (mut plain, mut above) = (Vec::new(), Vec::new());
        for test in conditions {
            let computes = self.computes(ast, test) && self.reads_outputs(ast, test);
            if stays(test) && (above.is_empty() || !computes) {
                plain.push(test);
            } else {
                above.push(test);
            }
        }
        let mut tests = Vec::new();
        for test in above {
            tests.push(rewrite_value(ast, test, &mut |ast, read| {
                let value = match self.key_of(ast, read, Clause::Having)? {
                    Some(key) => key,
                    None if !is_leaf(ast, read) => return Ok(None),
                    None => self.resolved(ast, read, Clause::Having)?,
                };
                match self.constant(ast, value)? {
                    Some(value) => Ok(Some(value)),
                    None => self.hold(ast, stages, value, read, None, false).map(Some),
                }
            })?);
        }
        let span = ast.get(clause).span.clone();
        let kept = conjunction(ast, plain).map(|expression| {
            let span = span.clone();
            ast.push(SatisfyingClause { span, expression })
        });
        let above =
            conjunction(ast, tests).map(|expression| ast.push(WhereClause { span, expression }));
        Ok((kept, above))
    }

    /// `qualify` as the final query's `where`.
    fn qualify(&self, ast: &mut Ast, stages: &mut Stages, value: Expr) -> Lowered<Expr> {
        rewrite_value(ast, value, &mut |ast, value| {
            if let Expr::NameExpr(id) = value {
                let name = ast.get(id).name.clone();
                if let Some(refusal) = self.ambiguous(ast, id, Clause::Qualify) {
                    return Err(refusal);
                }
                match self
                    .output(&name)
                    .filter(|_| !self.lets.contains_key(&name))
                {
                    Some(output) if output.role == Role::Mixed => {
                        stages.shared.push(name);
                        return Ok(Some(value));
                    }
                    Some(output) => {
                        let output = output.clone();
                        if !self.reads_row(ast, output.value) {
                            let value = self.copied(ast, output.value)?;
                            return self.constant(ast, value);
                        }
                        let name = Some(&output);
                        let column =
                            self.column_of(ast, stages, output.value, Clause::Select, value, name)?;
                        return match column {
                            Some(column) => Ok(Some(column)),
                            None => self
                                .hold(ast, stages, output.value, value, name, true)
                                .map(Some),
                        };
                    }
                    None => {}
                }
            }
            self.column_of(ast, stages, value, Clause::Qualify, value, None)
        })
    }

    /// `qualify` over the rows of several grouping sets: an output with a window keeps its name
    /// there.
    fn qualify_sets(&self, ast: &mut Ast, stages: &mut Stages, value: Expr) -> Lowered<Expr> {
        self.rewrite_columns(ast, value, &mut |ast, value| {
            if let Expr::NameExpr(id) = value {
                if let Some(refusal) = self.ambiguous(ast, id, Clause::Qualify) {
                    return Err(refusal);
                }
                let name = &ast.get(id).name;
                if !self.lets.contains_key(name)
                    && (self.output(name)).is_some_and(|output| output.role != Role::Row)
                {
                    return Ok(Some(value));
                }
            }
            self.column_of(ast, stages, value, Clause::Qualify, value, None)
        })
    }

    fn order_item(
        &self,
        ast: &mut Ast,
        stages: &mut Stages,
        item: Id<OrderItem>,
    ) -> Lowered<Id<OrderItem>> {
        let mut node = ast.get(item).clone();
        if let Expr::NameExpr(id) = node.expression
            && self.output(&ast.get(id).name).is_some()
        {
            let refusal = (!self.grouped)
                .then(|| self.ambiguous(ast, id, Clause::Select))
                .flatten();
            return refusal.map_or(Ok(item), Err);
        }
        if self.grouped {
            // A `let` name for a field reads an output of that field.
            if let Expr::NameExpr(id) = node.expression
                && self.lets.contains_key(&ast.get(id).name)
                && let Some(field) = self.field(ast, node.expression)
                && let Some(name) = (self.outputs.iter())
                    .filter(|output| self.field(ast, output.value).as_ref() == Some(&field))
                    .find_map(|output| output.name.clone())
            {
                let span = ast.get(id).span.clone();
                node.expression = Expr::NameExpr(ast.push(NameExpr { span, name }));
                return Ok(ast.push(node));
            }
            let refused = _grouped_order_by_unsupported_diagnostic(ast, node.expression.raw());
            return Err(if is_flag(ast, node.expression) {
                let message = "`order by` over groups reads the names of outputs: select the flag \
                               under a name, as in `total = grouping(...)`, and order by that name";
                Arc::new(Diagnostic {
                    message: message.into(),
                    ..(*refused).clone()
                })
            } else {
                refused
            });
        }
        node.expression = rewrite_value(ast, node.expression, &mut |ast, value| {
            self.column_of(ast, stages, value, Clause::Select, value, None)
        })?;
        Ok(ast.push(node))
    }
}

/// `root` as if its text stood in a second place: each fact is one node's. A read of another
/// relation is one node in both places, unless `reads` gains it and each JOIN with their copies.
pub(crate) fn copied(
    ast: &mut Ast,
    root: NodeId,
    numbers: &Cell<u32>,
    mut reads: Option<&mut Vec<(NodeId, NodeId)>>,
) -> Lowered<NodeId> {
    let mut done: Vec<NodeId> = Vec::new();
    let mut pending = vec![(root, false)];
    let next = || {
        let number = numbers.get();
        numbers.set(number + 1);
        number
    };
    // What is written in the `on` of an asof JOIN has one number (`_asof_join::asof_form`).
    let mut asof: Option<(NodeId, u32)> = None;
    while let Some((node, entered)) = pending.pop() {
        if reads.is_none() && ast.kind(node) == NodeKind::AnyExpr {
            done.push(node);
            continue;
        }
        let children = _children(ast, node);
        if !entered {
            if asof.is_none() && matches!(ast.node(node), Node::JoinClause(join) if join.asof) {
                asof = Some((node, next()));
            }
            pending.push((node, true));
            pending.extend(children.into_iter().rev().map(|child| (child, false)));
            continue;
        }
        let mut copies = done.split_off(done.len() - children.len()).into_iter();
        let call = ast.kind(node) == NodeKind::CallExpr;
        let failed = |ast: &Ast, error: AstError| refusal(ast, node, error.to_string());
        let copy = ast
            .replace_children(node, &mut |field, old| {
                if call && field == "callee" {
                    old
                } else {
                    copies.next().unwrap_or(old)
                }
            })
            .map_err(|error| failed(ast, error))?;
        let Some(mut at) = ast.node(copy).span().cloned() else {
            done.push(copy);
            continue;
        };
        at.occurrence = asof.map_or_else(next, |(_, number)| number);
        asof = asof.filter(|(join, _)| *join != node);
        let copy = (ast.replace_span(copy, at)).map_err(|error| failed(ast, error))?;
        let copy = with_contracts(ast, node, copy);
        if let Some(reads) = reads.as_deref_mut()
            && matches!(ast.kind(node), NodeKind::AnyExpr | NodeKind::JoinClause)
        {
            reads.push((node, copy));
        }
        done.push(copy);
    }
    Ok(done.pop().unwrap_or(root))
}

pub(crate) fn conjunction(ast: &mut Ast, tests: Vec<Expr>) -> Option<Expr> {
    tests.into_iter().reduce(|left, right| {
        let span = span(ast, left.raw()).clone();
        let operator = "and".to_owned();
        Expr::BinaryExpr(ast.push(BinaryExpr {
            span,
            operator,
            left,
            right,
        }))
    })
}

/// A read of the private relation `name`, at the place of the query's own input.
fn from(ast: &mut Ast, body: &SelectBody, name: &str) -> Id<FromClause> {
    let span: Span = span(ast, body.from_clause.raw()).clone();
    ast.push(FromClause {
        span,
        source_name: name.to_owned(),
        binding_name: None,
    })
}

/// What names the stages of each definition of a file: its own name, or its place among those that the
/// author wrote where another table or query has that name or a stage's would pass the 63 bytes of a
/// PostgreSQL name.
fn script_keys(ast: &Ast, script: Id<Script>) -> Vec<String> {
    keys_of(ast, script, WINDOWS.len())
}

/// [`script_keys`] of the relations of totals, whose own stages have two such prefixes.
pub(crate) fn total_keys(ast: &Ast, script: Id<Script>) -> Vec<String> {
    keys_of(ast, script, 2 * (MEASURES.len() + 4))
}

/// The keys where a stage's name has `more` bytes beside its key.
fn keys_of(ast: &Ast, script: Id<Script>, more: usize) -> Vec<String> {
    let names: Vec<Option<&str>> = (ast.get(script).definitions.iter())
        .map(|definition| TableDefOrQueryDef::of(*definition))
        .map(|owner| ast.node(owner?.raw()).text_field("name"))
        // A relation `let` is a table with a name of its place.
        .map(|name| name.filter(|name| !name.starts_with('$') || is_window_stage(name)))
        .collect();
    let mut uses: HashMap<String, usize> = HashMap::new();
    for name in names.iter().flatten() {
        *uses.entry(casefold(name)).or_default() += 1;
    }
    let own = |name: &&str| uses[&casefold(name)] == 1 && more + name.len() <= LONGEST;
    let mut position = 0;
    (names.into_iter())
        .map(|name| {
            let key = (name.filter(own)).map_or_else(|| position.to_string(), str::to_owned);
            position += usize::from(!name.is_some_and(is_window_stage));
            key
        })
        .collect()
}

/// The bytes of a PostgreSQL name.
const LONGEST: usize = 63;

/// A file whose queries [`split_script`] split.
pub struct SplitScript {
    pub script: Id<Script>,
    pub uses: Vec<Arc<AnyUseInfo>>,
    pub reads: ModelReads,
    /// Each `any(...)` beside its copy in a private relation, or in a query whose grouping sets are
    /// written out.
    pub copies: Vec<(NodeId, NodeId)>,
    /// Each query that no split can hold, still as written, and why.
    pub refused: Vec<(NodeId, Arc<Diagnostic>)>,
    /// The errors in the grouping sets of the queries, which read on without them.
    pub errors: Vec<Arc<Diagnostic>>,
}

/// [`split_measures`] by `plans` and [`split_windows`] over every table and query of a file, which
/// reads `reads` of its models. Each private relation is a table before its query, and an `any` that a
/// query's JOIN carries follows that JOIN.
pub fn split_script(
    ast: &mut Ast,
    script: Id<Script>,
    uses: &[Arc<AnyUseInfo>],
    mut reads: ModelReads,
    plans: &Plans,
) -> SplitScript {
    let mut definitions = Vec::new();
    let (mut refused, mut errors) = (Vec::new(), Vec::new());
    let mut copies = Vec::new();
    let calls = RefCell::default();
    let known = |ast: &mut Ast, body: &SelectBody| {
        crate::semantic::member_reads::totals::file_names(ast, script, body)
    };
    let mut split = false;
    let occurrences = Cell::new(1 + _last_occurrence(ast, script.raw()));
    let keys = script_keys(ast, script);
    // The number of a part has three digits at most, and a `$` stands behind it.
    let part_keys = keys_of(ast, script, MEASURES.len() + 4);
    for (position, definition) in ast.get(script).definitions.clone().into_iter().enumerate() {
        let Some(mut owner) = TableDefOrQueryDef::of(definition).map(|owner| owner.raw()) else {
            definitions.push(definition);
            continue;
        };
        let mut inputs = file_inputs(ast, script, owner);
        // Normalize the keys and flags once, before splitting the measures.
        let rules = StageRules {
            project: false,
            key: &keys[position],
            inputs: &inputs,
            occurrences: &occurrences,
            unsplittable: None,
            reads: &reads,
            copies: &calls,
        };
        let found = sets::written_out(ast, owner, &rules, &mut copies);
        if let Some((written, found)) = found {
            split = true;
            owner = written;
            errors.extend(found);
        }
        let mut private = Vec::new();
        let read = body_of(ast, owner).and_then(|body| {
            let name = ast.node(owner).text_field("name")?;
            let mut queries = reads.queries.iter();
            let place = queries.position(|query| query.is_of(name, &body.span))?;
            Some((place, body))
        });
        if let Some((place, body)) = &read
            && let Some(plan) = plans.get(place)
        {
            let rules = PlanRules {
                stage: &StageRules {
                    project: false,
                    key: &part_keys[position],
                    inputs: &inputs,
                    occurrences: &occurrences,
                    unsplittable: None,
                    reads: &reads,
                    copies: &calls,
                },
                query: &reads.queries[*place],
                plan,
            };
            match split_measures(ast, body, &rules, known) {
                Ok(found) => {
                    split = true;
                    reads.split(*place, &found, plan.proofs());
                    for (name, body) in found.below {
                        if let Some(table) = stage_table(ast, &name, body) {
                            definitions.push(Definition::TableDef(ast.push(table)));
                        }
                        private.push(name);
                    }
                    owner = with_reads(ast, owner, found.body);
                    inputs = found.inputs;
                    copies.extend(found.copies);
                }
                Err(why) => {
                    refused.push((definition.raw(), why));
                    definitions.push(definition);
                    continue;
                }
            }
        }
        let rules = StageRules {
            project: false,
            key: &keys[position],
            inputs: &inputs,
            occurrences: &occurrences,
            unsplittable: None,
            reads: &reads,
            copies: &calls,
        };
        let mut inputs = Vec::new();
        loop {
            let rules = StageRules {
                inputs: if inputs.is_empty() {
                    rules.inputs
                } else {
                    &inputs
                },
                ..rules
            };
            let (below, over) = match split_windows(ast, owner, &rules, known) {
                Staged::Whole => break,
                Staged::Refused(refusals) => {
                    refused.extend(refusals.into_iter().map(|why| (owner, why)));
                    break;
                }
                Staged::Split { below, owner } => (below, owner),
            };
            split = true;
            owner = over;
            let groups = groups_of_sets(ast, &below);
            for (name, body) in below {
                private.push(name.clone());
                if let Some(table) = stage_table(ast, &name, body) {
                    definitions.push(Definition::TableDef(ast.push(table)));
                }
            }
            if groups.is_empty() {
                break;
            }
            inputs = groups;
        }
        definitions.extend(Definition::of(ast, owner));
        if let Some((place, _)) = read {
            reads.queries[place].private = private;
        }
    }
    reads.copied(calls.take());
    if !split {
        return SplitScript {
            script,
            uses: uses.to_vec(),
            reads,
            copies,
            refused,
            errors,
        };
    }
    let uses = moved_uses(ast, &definitions, uses, &copies);
    let mut node = ast.get(script).clone();
    node.definitions = definitions;
    SplitScript {
        script: ast.push(node),
        uses,
        reads,
        copies,
        refused,
        errors,
    }
}

/// `uses`, the tests of other relations that JOINs of a file carry, where its queries are
/// `definitions` now: each at the JOINs that it stands in, those of `copies` too.
pub(crate) fn moved_uses(
    ast: &Ast,
    definitions: &[Definition],
    uses: &[Arc<AnyUseInfo>],
    copies: &[(NodeId, NodeId)],
) -> Vec<Arc<AnyUseInfo>> {
    let holders: HashMap<NodeId, (TableDefOrQueryDef, i64)> = definitions
        .iter()
        .filter_map(|definition| TableDefOrQueryDef::of(*definition))
        .flat_map(|owner| {
            let joins = body_of(ast, owner.raw()).map_or_else(Vec::new, |body| body.join_clauses);
            (1..)
                .zip(joins)
                .map(move |(place, join)| (join.raw(), (owner, place)))
        })
        .collect();
    // A test between two JOINs stands in each of the queries that have them.
    let mut moved = Vec::new();
    for used in uses {
        let mut clauses = vec![used.clause.raw()];
        for (before, after) in copies {
            if clauses.contains(before) {
                clauses.push(*after);
            }
        }
        for clause in clauses {
            let Some((owner, input_ordinal)) = holders.get(&clause) else {
                continue;
            };
            moved.push(if *owner == used.owner {
                Arc::clone(used)
            } else {
                Arc::new(AnyUseInfo {
                    owner: *owner,
                    clause: ast.cast(clause).unwrap_or(used.clause),
                    input_ordinal: *input_ordinal,
                    ..AnyUseInfo::clone(used)
                })
            });
        }
    }
    moved
}

/// The private relations of `below` that have the groups of several sets, as the inputs of the query
/// over them, which is split once more, as one over rows.
#[must_use]
pub fn groups_of_sets(ast: &Ast, below: &[(String, Id<SelectBody>)]) -> Vec<StageInput> {
    let groups = |body: &Id<SelectBody>| !sets_of(ast, ast.get(*body).group_by_clause).is_empty();
    (below.iter().filter(|(_, body)| groups(body)))
        .map(|(name, body)| StageInput {
            binding: name.clone(),
            fields: (ast.get(*body).select_items.iter())
                .filter_map(|item| _projection_output_name(ast, *item))
                .collect(),
        })
        .collect()
}

/// `diagnostics` without the refusals themselves and what each query that no split can hold reports
/// from its `select` on, in its named windows, or of a `select` without an aggregate: it was typed
/// as written, where its windows have no form.
pub fn drop_refused_queries(
    ast: &Ast,
    refused: &[(NodeId, Arc<Diagnostic>)],
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) {
    diagnostics.retain(|item| !refused.iter().any(|(_, why)| why == item));
    for &(owner, _) in refused {
        let Some(body) = body_of(ast, owner) else {
            continue;
        };
        let Some(select) = body.select_items.first() else {
            continue;
        };
        let (from, to) = (&ast.get(*select).span, span(ast, owner));
        let named = |item: &Diagnostic| {
            (body.named_windows.iter()).any(|window| within(&ast.get(*window).span, item))
        };
        diagnostics.retain(|item| {
            if named(item) {
                return false;
            }
            let at = (item.location.line, item.location.column);
            at > (i64::from(to.end_line), i64::from(to.end_column))
                || at < start(from) && !(item.code == "PIE-S2320" && at >= start(to))
        });
    }
}

/// One private relation, for the diagnostics of the query it was written for.
pub struct WrittenStage {
    private: String,
    /// The author's name for that query.
    name: String,
    path: Option<String>,
    span: Span,
    /// The names it gives to values that are more than a field of its input.
    computed: BTreeSet<String>,
    /// Where the author's `select` starts: a filter from behind it was a `having` or a `qualify`.
    select: Option<(i64, i64)>,
    filter: Option<Span>,
}
impl WrittenStage {
    /// The relation `private` that `definition` holds, of the query `name` at `span`.
    #[must_use]
    pub fn new(
        ast: &Ast,
        definition: NodeId,
        private: &str,
        name: &str,
        path: Option<String>,
        span: &Span,
    ) -> Self {
        let body = body_of(ast, definition);
        let items = body.as_ref().map_or(&[][..], |body| &body.select_items);
        let computed = |item: &Id<SelectItem>| {
            let name = _projection_output_name(ast, *item)?;
            let field = match ast.get(*item).expression {
                Expr::NameExpr(id) => ast.get(id).name == name,
                _ => false,
            };
            (!field).then_some(name)
        };
        Self {
            private: private.to_owned(),
            name: name.to_owned(),
            path,
            span: span.clone(),
            computed: items.iter().filter_map(computed).collect(),
            select: (items.iter()).map(|item| start(&ast.get(*item).span)).min(),
            filter: (body.as_ref().and_then(|body| body.where_clause))
                .map(|clause| ast.get(clause).span.clone()),
        }
    }

    /// Whether `diagnostic` stands in the author's query.
    fn holds(&self, diagnostic: &Diagnostic) -> bool {
        let named = (diagnostic.location.path.as_ref()).and_then(|path| path.as_str());
        (self.path.is_none() || named == self.path.as_deref()) && within(&self.span, diagnostic)
    }
}

/// How the message of a relation cycle begins.
const CYCLE: &str = "Relation cycle detected: ";

fn within(span: &Span, diagnostic: &Diagnostic) -> bool {
    let at = &diagnostic.location;
    let ends = (at.end_line.zip(at.end_column)).unwrap_or((at.line, at.column));
    (at.line, at.column) >= start(span)
        && ends <= (i64::from(span.end_line), i64::from(span.end_column))
}

fn start(span: &Span) -> (i64, i64) {
    (i64::from(span.line), i64::from(span.column))
}

/// The private relations of `split`, which [`split_script_windows`] made of `authored`.
#[must_use]
pub fn script_stages(ast: &Ast, authored: Id<Script>, split: Id<Script>) -> Vec<WrittenStage> {
    let keys = script_keys(ast, authored);
    let authored = &ast.get(authored).definitions;
    let own = |definition: &&Definition| {
        let name = ast.node(definition.raw()).text_field("name");
        !name.is_some_and(is_window_stage)
    };
    (ast.get(split).definitions.iter())
        .filter_map(|definition| {
            let private = ast.node(definition.raw()).text_field("name")?;
            let key = stage_key(private)?;
            // A name that is too long gives way to the place of its query.
            let place = keys.iter().position(|own| own == key);
            let query = match place {
                Some(place) => authored.get(place)?.raw(),
                None => authored.iter().filter(own).nth(key.parse().ok()?)?.raw(),
            };
            let name = ast.node(query).text_field("name")?;
            let span = span(ast, query);
            Some(WrittenStage::new(
                ast,
                definition.raw(),
                private,
                name,
                None,
                span,
            ))
        })
        .collect()
}

/// A shared column keeps its type for independent calls, even if one
/// argument failed. That occurrence is unknown to the calls around it,
/// including those checked in a different query of the split.
fn drop_enclosing_errors(ast: &Ast, diagnostics: &mut Vec<Arc<Diagnostic>>) {
    let mut errors = HashMap::new();
    for item in diagnostics.iter().filter(|item| item.code == "PIE-S2395") {
        errors
            .entry(&item.location)
            .or_insert_with(Vec::new)
            .push(item);
    }
    if errors.len() < 2 {
        return;
    }
    let shared: HashSet<_> = ast.shared_origins().collect();
    if shared.is_empty() {
        return;
    }
    let mut failed = HashSet::new();
    let mut arguments = Vec::new();
    for (id, slot) in ast.parameter_origins() {
        let Some(found) = errors.get(&crate::py::location(&slot.call)) else {
            continue;
        };
        let prefix = crate::semantic::expressions::parameter_error(slot);
        for item in found {
            if item.message.starts_with(&prefix) {
                if shared.contains(&id) {
                    failed.insert(id);
                }
                arguments.push((id, Arc::as_ptr(item)));
            }
        }
    }
    if failed.is_empty() {
        return;
    }
    let mut enclosing = HashSet::new();
    for (id, error) in arguments {
        if _tree_nodes(ast, id)
            .into_iter()
            .skip(1)
            .any(|part| failed.contains(&part))
        {
            enclosing.insert(error);
        }
    }
    diagnostics.retain(|item| !enclosing.contains(&Arc::as_ptr(item)));
}

/// `diagnostics` as if each query had stayed one: an error names the author's query and clause,
/// and what a query reports only because a private relation has an error is left out beside that
/// error.
pub fn settle_stage_diagnostics(
    ast: &Ast,
    stages: &[WrittenStage],
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) {
    if !stages.is_empty() {
        drop_enclosing_errors(ast, diagnostics);
    }
    for stage in stages {
        let holds = |diagnostic: &Diagnostic| {
            diagnostic.severity == Severity::Error && stage.holds(diagnostic)
        };
        let follows = |diagnostic: &Diagnostic| {
            (diagnostic.message.as_str()).is_some_and(|text| {
                text.ends_with("must be concrete")
                    || text == UNTYPED_ON
                    // A near name can follow as a hint.
                    || (text.strip_prefix("Unknown field: "))
                        .and_then(|text| text.split(';').next())
                        .is_some_and(|name| stage.computed.contains(name))
            })
        };
        if diagnostics.iter().any(|item| holds(item) && !follows(item)) {
            diagnostics.retain(|item| !(holds(item) && follows(item)));
        }
        let windows = stages.iter().find(|other| {
            other.private.starts_with(WINDOWS)
                && stage_key(&other.private) == stage_key(&stage.private)
                && other.path == stage.path
        });
        for diagnostic in diagnostics.iter_mut() {
            let Some(text) = diagnostic.message.as_str() else {
                continue;
            };
            let at = (diagnostic.location.line, diagnostic.location.column);
            // The way to write a test can follow as a hint.
            let refused = text.split(';').next().unwrap_or(text);
            let moved = refused.ends_with(" in where clause")
                && holds(diagnostic)
                && stage.select.is_some_and(|select| at > select);
            let mut message = if moved {
                let qualify = windows.is_some_and(|windows| {
                    !(windows.filter.as_ref()).is_some_and(|span| within(span, diagnostic))
                });
                let clause = if qualify { "qualify" } else { "having" };
                text.replace("where clause", &format!("{clause} clause"))
            } else if text.contains(&stage.private) {
                text.to_owned()
            } else {
                continue;
            };
            if message.contains(&stage.private) {
                let mut parts = message.split(&stage.private);
                let mut named = parts.next().unwrap_or_default().to_owned();
                for part in parts {
                    let longer =
                        part.starts_with(|next: char| next == '_' || next.is_alphanumeric());
                    named.push_str(if longer { &stage.private } else { &stage.name });
                    named.push_str(part);
                }
                message = named;
            }
            // A cycle through the query passes its private relations.
            if let Some(cycle) = message.strip_prefix(CYCLE) {
                let mut steps: Vec<&str> = cycle.split(" -> ").collect();
                steps.dedup();
                if steps.len() == 1 {
                    steps.push(steps[0]);
                }
                message = format!("{CYCLE}{}", steps.join(" -> "));
            }
            Arc::make_mut(diagnostic).message = message.into();
        }
    }
    // Two stages can report one fact, such as an output name that stands twice.
    for stage in stages {
        let mut seen = BTreeSet::new();
        diagnostics.retain(|item| {
            let at = &item.location;
            !stage.holds(item)
                || seen.insert((item.message.as_str().map(str::to_owned), at.line, at.column))
        });
        // Checking a later call on an earlier column must not move its
        // diagnostic ahead of another call. Leave other diagnostics in place.
        let argument = |item: &Diagnostic| item.code == "PIE-S2395" && stage.holds(item);
        let mut calls: Vec<_> = diagnostics
            .iter()
            .filter(|item| argument(item))
            .cloned()
            .collect();
        if calls.len() > 1 {
            calls.sort_by_key(|item| (item.location.line, item.location.column));
            for (item, call) in diagnostics
                .iter_mut()
                .filter(|item| argument(item))
                .zip(calls)
            {
                *item = call;
            }
        }
    }
}

/// The inputs of a file's table or query whose fields the file declares.
pub(crate) fn file_inputs(ast: &Ast, script: Id<Script>, owner: NodeId) -> Vec<StageInput> {
    let Some(body) = body_of(ast, owner) else {
        return Vec::new();
    };
    let SelectFrom::FromClause(from) = body.from_clause else {
        return Vec::new();
    };
    let from = ast.get(from);
    let first = (
        from.binding_name.as_ref().unwrap_or(&from.source_name),
        &from.source_name,
    );
    let joined = (body.join_clauses.iter())
        .map(|join| ast.get(*join))
        .filter(|join| !_HIDING_KINDS.contains(&join.kind))
        .map(|join| (&join.target_binding_name, &join.target_relation_name));
    std::iter::once(first)
        .chain(joined)
        .map(|(binding, relation)| StageInput {
            binding: binding.clone(),
            fields: file_fields(ast, script, relation),
        })
        .collect()
}

fn file_fields(ast: &Ast, script: Id<Script>, relation: &str) -> BTreeSet<String> {
    let definitions = &ast.get(script).definitions;
    let selected = |items: &[Id<SelectItem>]| {
        items
            .iter()
            .filter_map(|item| _projection_output_name(ast, *item))
            .collect()
    };
    for definition in definitions {
        match definition {
            Definition::TableDef(id) if ast.get(*id).name == relation => {
                return selected(&ast.get(*id).select_items);
            }
            Definition::QueryDef(id) if ast.get(*id).name == relation => {
                return selected(&ast.get(*id).select_items);
            }
            Definition::SourceDef(id) if ast.get(*id).name == relation => {
                let shape = ast.get(*id).shape_name.as_deref();
                return definitions
                    .iter()
                    .filter_map(|definition| match definition {
                        Definition::ShapeDef(id) if shape == Some(&ast.get(*id).name) => {
                            Some(ast.get(*id).fields())
                        }
                        _ => None,
                    })
                    .flatten()
                    .map(|field| ast.get(field).name.clone())
                    .collect();
            }
            _ => {}
        }
    }
    BTreeSet::new()
}
