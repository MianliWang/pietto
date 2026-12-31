//! Data rules (Q16a): the `check NAME:` blocks a module declares, and the rules that its
//! declarations imply, by kind, name and order (the rule catalog).
//!
//! A check is analysed as the queries that hold it ([`hidden_queries`]), in a copy of its script:
//! - `check NAME`, its body. Where the body does not group, the condition filters these rows as a
//!   further WHERE, or as a QUALIFY where it reads a window output, each other output it reads
//!   replaced by a copy of the value the output selects. In the test of an `any(...)` the copy reads
//!   the names that a row could hide through further `let`s of the body.
//! - `check NAME ensure`, where the body groups (a `group by`, or an aggregate in its select or
//!   condition): the groups of `check NAME`, which also selects each aggregate, group test and
//!   group key the condition reads, filtered by the condition, which reads those by name. Where the
//!   body selects a window that the condition does not read: the body's input filtered by the
//!   condition. The window has the rows that violate the check too, so `check NAME` keeps the body's
//!   own filter, and has the condition as an output.
//! - `check NAME probe`, the body's input with the tests the analysis adds, where it adds one: where
//!   the condition reads an output that is not a field read, an `INPUT.NAME is None` for each input
//!   shows whether that input has a field NAME, which makes the read ambiguous; an `is None` of each
//!   field the select reads refuses a nested relation field; and the body's own WHERE is tested
//!   alone beside them. The probe adds no name, so it cannot collide with a name of the body.
//!
//! The condition stands alone where it is tested, or as `WHERE and CONDITION` beside the body's own
//! WHERE, at a span that no authored node has, and the added tests are joined as a balanced tree,
//! so a check exceeds the analysis's expression-level limit only where the same query would. The
//! names of these queries and of the outputs they add hold a space, so no declaration reads them.
//! The module's own analysis never sees a check; the diagnostics of these queries that fall inside
//! a check are the check's ([`check_diagnostics`]), and an error that the analysis cannot place
//! refuses the check.
//!
//! [`violation_queries`] writes the rules that have no fixed SQL shape as such queries again, which
//! keep the rows or groups where the condition is false or None.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AstNode, BinaryExpr, BlockRelationDef, CallExpr, CheckDef, CheckRuleDef,
    Definition, DottedNameExpr, EnumDef, Expr, FieldDef, FromClause, Id, IsNullExpr, LetBinding,
    LetClause, LiteralExpr, LiteralValue, ModuleDeclarationKind, ModuleStatement, NameExpr,
    NameOrDotted, NodeId, Nullability, QualifyClause, QueryDef, RelationBody, RelationshipTemplate,
    Script, SelectBody, SelectFrom, SelectItem, ShapeDef, ShapeItem, SourceDef, Span, TypeDef,
    TypeExpr, UnaryExpr, WhereClause,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::py::TableDefOrQueryDef;
use crate::semantic::aggregates::{
    aggregates_rows, child_expressions, expressions_below, is_semantic_aggregate_call,
};
use crate::semantic::expressions::{
    _span_location, Diags, order_output_ambiguity_diagnostic, with_way, without_hint,
};
use crate::semantic::generators::GROUP_SOURCE;
use crate::semantic::group_by::{_let_value, no_key_hint};
use crate::semantic::grouping_sets::is_flag;
use crate::semantic::inline_functions::{
    _expands, _measure, _rebuild, _total_diagnostic, _tree_nodes,
};
use crate::semantic::joins::{_diagnostic, _or_names, ambiguous_field};
use crate::semantic::member_reads::{inputs_of, is_total, reads_a_relation};
use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowSchema, SemanticModel, TypeKind,
};
use crate::semantic::model_members::{HiddenModels, Reached, read_models};
use crate::semantic::models::file_module;
use crate::semantic::modern_inputs::_lexical_any_scopes;
use crate::semantic::null_warnings::not_in_message;
use crate::semantic::source_connectors::is_values;
use crate::semantic::totalled_keys::parts_of;
use crate::semantic::window_stages::windows_in;

/// PIE-S2808: a check that is not valid as a check (its condition is not Bool or reads a name
/// outside its groups, or its select holds a nested relation).
pub const CHECK_INVALID: &str = "PIE-S2808";

/// The hidden output that keeps a query with an empty select valid, and the prefix of each
/// aggregate a grouped condition reads (`ensure value N`).
const VALUE: &str = "ensure value";
/// The output that holds a condition which another query tests. It stands beside the outputs of its
/// body, one of which may be [`VALUE`].
const TEST: &str = "ensure test";
/// The prefix of each `let` that an output's value reads in the test of an `any(...)`
/// (`ensure row N`).
const ROW: &str = "ensure row";
/// The prefix of each group key a grouped condition reads (`ensure key N`).
const KEY: &str = "ensure key";
/// The bytes that PostgreSQL keeps of an output's name, the fewest that a target keeps.
const OUTPUT_NAME_BYTES: usize = 63;
/// The nodes that the violation queries of one analysis add, or as many as the file or the project
/// has: the queries of all its rules may be far more, the more fields its sources have.
pub const BATCH_NODES: usize = 100_000;
/// The value that a type's `ensure` reads.
const SELF: &str = "self";
/// The field the probe query reads of its FROM input, which no input has.
const NO_FIELD: &str = "ensure probe";
/// `Invalid operands for operator and: expected Bool operands`, at a test the analysis adds.
const AND_OPERANDS: &str = "PIE-S2105";
/// `Expected Bool expression in where clause` (or `qualify clause`), at the expression.
const NOT_BOOL: &str = "PIE-S2202";
/// `Unknown field: ...`, among others.
const UNKNOWN_FIELD: &str = "PIE-S2102";
const UNKNOWN_RELATION: &str = "PIE-S2301";
/// The recursion limit's error, over one whole file: it stands in no check, though a check may
/// start the file.
pub(crate) const RECURSION_LIMIT: &str = "PIE-S2006";
/// A SQL emission warning: it describes the query that holds a check, not the check's own SQL,
/// whose emission refuses what it cannot write.
pub(crate) const EMISSION_WARNING: &str = "PIE-S2385";
/// The WHERE warning that a test drops the rows a LEFT JOIN did not match: a check's condition
/// drops no row, and a row where it is None violates the check.
const LEFT_JOIN_WHERE: &str = "PIE-S2383";
/// The `not in` warning, which names the reads that may be None.
const NOT_IN_NONE: &str = "PIE-S2384";
/// What a QUALIFY refuses that a WHERE admits, by the code and the words of its QUALIFY refusal
/// (other refusals of the same code stay as they are), and what the refusal names; a nested
/// relation field is [`after_the_window`]'s own case.
const AFTER_THE_WINDOW: [(&str, &str, &str); 5] = [
    (
        "PIE-S2334",
        "ANY is not supported in this context",
        "`any(...)`",
    ),
    (
        "PIE-S2387",
        "`now()` is available only in a SELECT item or a WHERE comparison",
        "`now()`",
    ),
    ("PIE-S2348", ", not in QUALIFY.", "a `scalar` relation read"),
    (
        "PIE-S2349",
        ", not in QUALIFY.",
        "an `exists` relation read",
    ),
    ("PIE-S2350", ", not in QUALIFY.", "an `in` relation read"),
];

/// The query that holds check `name`'s body; its other queries add ` ensure` and ` probe`.
fn body_query(name: &str) -> String {
    format!("check {name}")
}

/// Whether the relation `name` holds the body of a check.
pub(super) fn is_check_body(name: &str) -> bool {
    name.starts_with("check ")
}

/// The private read of a group key or aggregate in `ensure`. Neither spelling is a source name.
pub(super) fn grouped_column(ast: &Ast, value: Expr) -> Option<&str> {
    let Expr::NameExpr(id) = value else {
        return None;
    };
    let name = ast.get(id).name.as_str();
    (name.starts_with(VALUE) || name.starts_with(KEY)).then_some(name)
}

/// A check whose queries are analysed, and where those queries test it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckSite {
    pub name: String,
    pub span: Span,
    pub ensure: Span,
    /// Where a condition that is not Bool is refused: the condition itself, which a WHERE,
    /// QUALIFY or the filter of the groups holds alone (PIE-S2202 there), or beside the body's
    /// WHERE the span of `WHERE and CONDITION`, which no authored node has (PIE-S2105 there).
    test: Span,
    /// The span of the probe query's `WHERE and TESTS`, which no authored node has, where a
    /// body's WHERE that is not Bool is refused alone, and the body's WHERE.
    filter: Option<(Span, Span)>,
    /// Each select item that reads a field: the span of its `is None` test in the probe query,
    /// which a nested relation field refuses (PIE-S2805), the item's span and the field as written.
    carried: Vec<(Span, Span, String)>,
    /// The span of the probe query's read of a field no input has, which its analysis refuses:
    /// the evidence that the probe's tests were analysed.
    analysed: Option<Span>,
    /// The outputs the condition reads that an input field may also name.
    probes: Vec<Probe>,
    /// The window output a condition reads first: such a condition is a QUALIFY.
    window: Option<String>,
    /// The outputs an ungrouped condition reads, which its WHERE or QUALIFY holds as copies of
    /// their values, at the outputs' spans.
    copied: Vec<Span>,
    /// The measure in the condition that made the body a single group.
    measure: Option<(String, Span)>,
    /// What a grouped condition reads.
    groups: Option<Groups>,
}

impl CheckSite {
    /// The site of `check`, whose condition is at `ensure`, before any query tests it.
    fn new(check: &CheckRuleDef, ensure: &Span) -> Self {
        Self {
            name: check.name.clone(),
            span: check.span.clone(),
            ensure: ensure.clone(),
            test: point(ensure, 0),
            filter: None,
            carried: Vec::new(),
            analysed: None,
            probes: Vec::new(),
            window: None,
            copied: Vec::new(),
            measure: None,
            groups: None,
        }
    }
}

/// An output the condition reads, and whether an input field also has its name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Probe {
    /// For each FROM and JOIN input in order: the span of its `INPUT.NAME is None`, which an input
    /// without the field refuses (PIE-S2102), and the reads' ambiguity as that input's field
    /// (none where the output selects that very field).
    inputs: Vec<(Span, Vec<Arc<Diagnostic>>)>,
}

/// An output the condition reads that an input field may also name: its name, the condition's
/// reads of it, and the field it selects where it selects `INPUT.NAME`.
type Probed = (String, Vec<Id<NameExpr>>, Option<String>);

/// What a grouped condition reads: the group keys, the select's outputs and aggregates.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Groups {
    keys: Vec<String>,
    outputs: Vec<String>,
    /// The aggregates of the condition, which read the rows of a group.
    aggregates: Vec<Span>,
    /// Each of its tests of the rows of a path, which no group has, with the path and its place.
    paths: Vec<(Span, String, Span)>,
}

/// A script whose checks stand as the queries that hold them.
#[derive(Debug, Clone)]
pub struct HiddenChecks {
    /// The script, each check replaced by its queries (a check with a duplicate name by none).
    pub script: Id<Script>,
    /// The checks whose queries the script holds, in source order.
    pub sites: Vec<CheckSite>,
    /// What the checks' names and selects refuse before any analysis.
    pub diagnostics: Diags,
}

/// The script's check blocks, in source order.
#[must_use]
pub fn checks(ast: &Ast, script: Id<Script>) -> Vec<Id<CheckRuleDef>> {
    ast.get(script)
        .definitions
        .iter()
        .filter_map(|definition| match *definition {
            Definition::CheckRuleDef(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// Where `script` writes the tests that only the statements of a data rule hold: its check
/// blocks, the `check` items of its shapes and its types, whose `ensure` is a rule.
#[must_use]
pub fn rule_texts(ast: &Ast, script: Id<Script>) -> BTreeSet<Span> {
    let mut texts = Vec::new();
    for definition in &ast.get(script).definitions {
        match *definition {
            Definition::CheckRuleDef(_) | Definition::TypeDef(_) => texts.push(definition.raw()),
            Definition::ShapeDef(shape) => {
                texts.extend(ast.get(shape).checks().into_iter().map(Id::raw));
            }
            _ => {}
        }
    }
    (texts.into_iter())
        .map(|text| crate::py::span(ast, text).clone())
        .collect()
}

/// `script` without its check blocks: the one every other analysis reads.
pub fn without_checks(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    if checks(ast, script).is_empty() {
        return script;
    }
    let mut copy = ast.get(script).clone();
    copy.definitions
        .retain(|definition| !matches!(definition, Definition::CheckRuleDef(_)));
    ast.push(copy)
}

/// `script` with each check block standing as the queries that hold it; `None` when it has none.
/// `taken` holds the names a check may not take: the relations of its module and the checks
/// before it (a schema-1 project's modules share one namespace, and so one `taken`). `expanded`
/// counts the nodes that the outputs that the conditions read add.
pub fn hidden_queries(
    ast: &mut Ast,
    script: Id<Script>,
    taken: &mut HashSet<String>,
    expanded: &Cell<i64>,
    reached: ModelNames<'_>,
) -> Option<HiddenChecks> {
    let checks = checks(ast, script);
    if checks.is_empty() {
        return None;
    }
    let mut diagnostics = Vec::new();
    let mut hidden: Vec<(Id<CheckRuleDef>, Vec<Definition>)> = Vec::new();
    let mut sites = Vec::new();
    for check in checks {
        let node = ast.get(check).clone();
        if !taken.insert(node.name.clone()) {
            diagnostics.push(Arc::new(crate::py::diagnostic(
                &node.span,
                "PIE-S2001",
                Severity::Error,
                format!("Duplicate symbol name in check namespace: {}", node.name),
                None,
            )));
            continue;
        }
        let mut nested = false;
        for &item in &ast.get(node.body).select_items {
            let item = ast.get(item);
            if matches!(item.expression, Expr::CollectRelationExpr(_)) {
                let reads = name_reads(ast, node.ensure);
                let name = output_name(ast, item);
                nested |= (reads.iter()).any(|&read| Some(&ast.get(read).name) == name.as_ref());
                diagnostics.push(Arc::new(crate::py::diagnostic(
                    &item.span,
                    CHECK_INVALID,
                    Severity::Error,
                    format!(
                        "Check {} selects a collect output; the rows of a check are relation \
                         rows, so select values, not nested relations",
                        node.name
                    ),
                    None,
                )));
            }
        }
        // The condition would hold a copy of the nested relation, which only a SELECT item reads.
        if nested {
            continue;
        }
        match check_queries(ast, &node, &mut diagnostics, expanded, reached) {
            Ok((queries, site)) => {
                sites.push(site);
                hidden.push((check, queries));
            }
            Err(past_the_limit) => diagnostics.push(past_the_limit),
        }
    }
    let mut copy = ast.get(script).clone();
    copy.definitions = copy
        .definitions
        .iter()
        .flat_map(|definition| match definition {
            Definition::CheckRuleDef(id) => hidden
                .iter()
                .find(|(check, _)| check == id)
                .map(|(_, queries)| queries.clone())
                .unwrap_or_default(),
            other => vec![*other],
        })
        .collect();
    Some(HiddenChecks {
        script: ast.push(copy),
        sites,
        diagnostics,
    })
}

/// The tables and queries of the script and the tables and queries it imports: a check may not
/// take one of their names (R-2).
#[must_use]
pub fn relation_names(ast: &Ast, script: Id<Script>) -> HashSet<String> {
    let node = ast.get(script);
    let mut names: HashSet<String> = node
        .definitions
        .iter()
        .filter_map(|definition| match *definition {
            Definition::TableDef(id) => Some(ast.get(id).name.clone()),
            Definition::QueryDef(id) => Some(ast.get(id).name.clone()),
            Definition::SetRelationDef(id) => Some(ast.get(id).name.clone()),
            Definition::BlockRelationDef(id) => Some(ast.get(id).name.clone()),
            _ => None,
        })
        .collect();
    for statement in &node.module_statements {
        if let ModuleStatement::ImportStatement(id) = *statement {
            for &item in &ast.get(id).items {
                let item = ast.get(item);
                if matches!(
                    item.declaration_kind,
                    ModuleDeclarationKind::Table | ModuleDeclarationKind::Query
                ) {
                    names.insert(
                        item.local_name
                            .clone()
                            .unwrap_or_else(|| item.exported_name.clone()),
                    );
                }
            }
        }
    }
    names
}

/// The queries that hold `check`, and where they test it, or why its condition is not expanded.
fn check_queries(
    ast: &mut Ast,
    check: &CheckRuleDef,
    diagnostics: &mut Diags,
    expanded: &Cell<i64>,
    reached: ModelNames<'_>,
) -> Result<(Vec<Definition>, CheckSite), Arc<Diagnostic>> {
    let mut body = ast.get(check.body).clone();
    let ensure = crate::py::span(ast, check.ensure.raw()).clone();
    let mut site = CheckSite::new(check, &ensure);
    let mut next = after(&ensure);
    let mut copies = 0;
    let mut queries = Vec::new();
    if groups(ast, &body, check.ensure, reached, &mut site) {
        let condition = grouped_condition(
            ast,
            check,
            &mut body,
            reached,
            &mut next,
            &mut copies,
            &mut site,
            diagnostics,
        );
        if let Some(groups) = &mut site.groups {
            groups.paths = tested_paths(ast, &body, check.ensure, reached);
        }
        site.test = crate::py::span(ast, condition.raw()).clone();
        let select = marker(ast, next());
        let filter = filter_body(ast, check, condition, vec![select]);
        let name = format!("{} ensure", body_query(&check.name));
        queries.push(relation(ast, &check.span, name, filter));
    } else {
        queries.extend(ungrouped_condition(
            ast,
            check,
            &mut body,
            &mut next,
            &mut copies,
            &mut site,
            expanded,
        )?);
    }
    if body.select_items.is_empty() {
        let at = next();
        body.select_items.push(marker(ast, at));
    }
    queries.insert(0, relation(ast, &check.span, body_query(&check.name), body));
    Ok((queries, site))
}

/// The spans of the nodes that the analysis adds: each its own after the condition at `ensure`, so
/// it stands after every step of the body (a `let` before the FROM names a relation).
pub(crate) fn after(ensure: &Span) -> impl FnMut() -> Span + use<> {
    let after = point(
        &Span {
            line: ensure.end_line,
            column: ensure.end_column,
            ..ensure.clone()
        },
        0,
    );
    let occurrence = ensure.occurrence;
    let mut offset = 0;
    move || {
        offset += 1;
        Span {
            occurrence,
            ..point(&after, offset)
        }
    }
}

/// What names lead to from a relation, as a module calls it, through its model.
pub type ModelNames<'a> = &'a dyn Fn(&str, &[String]) -> Option<Reached>;

/// What `parts` lead to from the inputs of `body`.
fn reached_from(
    ast: &Ast,
    body: &SelectBody,
    reached: ModelNames<'_>,
    parts: &[String],
) -> Option<Reached> {
    let (inputs, _) = inputs_of(ast, body);
    let of = |relation: &String, parts| reached(&named_relation(ast, body, relation), parts);
    match parts.split_first() {
        Some((first, rest)) if !rest.is_empty() && inputs.contains_key(first) => {
            of(&inputs[first], rest)
        }
        _ => inputs.values().find_map(|relation| of(relation, parts)),
    }
}

/// [`Groups::paths`] of the condition `ensure` over `body`.
fn tested_paths(
    ast: &Ast,
    body: &SelectBody,
    ensure: Expr,
    reached: ModelNames<'_>,
) -> Vec<(Span, String, Span)> {
    (_tree_nodes(ast, ensure.raw()).into_iter())
        .filter_map(|node| Some(ast.get(ast.cast::<AnyExpr>(node)?)))
        .filter(|test| {
            let parts: Vec<String> = test.relation_name.split('.').map(str::to_owned).collect();
            reached_from(ast, body, reached, &parts) == Some(Reached::Path)
        })
        .map(|test| {
            let place = test.relation_span.clone();
            (test.span.clone(), test.relation_name.clone(), place)
        })
        .collect()
}

/// What each `let` of `body` names.
fn let_values(ast: &Ast, body: &SelectBody) -> IndexMap<String, Expr> {
    let naming = body.naming_declarations.iter().map(|&own| ast.get(own));
    let naming = naming.map(|own| (own.name.clone(), own.expression));
    let bindings = (body.let_clause.iter()).flat_map(|&clause| &ast.get(clause).bindings);
    let bindings = bindings.map(|&own| ast.get(own));
    naming
        .chain(bindings.map(|own| (own.name.clone(), own.expression)))
        .collect()
}

/// The names of the `let`s of `body`.
fn let_names(ast: &Ast, body: &SelectBody) -> Vec<String> {
    let_values(ast, body).into_keys().collect()
}

/// The [`let_names`] that are values: a `let` can also name an input, whose name a field may have too.
fn value_names(ast: &Ast, body: &SelectBody) -> Vec<String> {
    let (inputs, _) = inputs_of(ast, body);
    let mut names = let_names(ast, body);
    names.retain(|name| !inputs.contains_key(name));
    names
}

/// The first read of a measure below `value`, but of the names `hidden`.
fn measure_in<'a>(
    ast: &'a Ast,
    body: &SelectBody,
    reached: ModelNames<'_>,
    value: Expr,
    hidden: &[String],
) -> Option<(&'a [String], Expr)> {
    expressions_below(ast, value).find_map(|part| {
        let parts = match part {
            Expr::NameExpr(id) if !hidden.contains(&ast.get(id).name) => {
                std::slice::from_ref(&ast.get(id).name)
            }
            Expr::DottedNameExpr(id) => ast.get(id).parts.as_slice(),
            _ => return None,
        };
        (reached_from(ast, body, reached, parts) == Some(Reached::Measure)).then_some((parts, part))
    })
}

/// Whether a call of a check stands for the rows of a group: an aggregate, or a `max(a, b)` or
/// `min(a, b)` of a measure, which only an output reads. No other `max(a, b)` makes a body group.
fn of_a_group(
    ast: &Ast,
    body: &SelectBody,
    reached: ModelNames<'_>,
    call: Expr,
    hidden: &[String],
) -> bool {
    aggregates_rows(ast, call)
        || is_semantic_aggregate_call(ast, call)
            && measure_in(ast, body, reached, call, hidden).is_some()
}

/// Whether an output of `body` has such a call. A flag, as `grouping(k)`, is none.
fn selects_of_a_group(ast: &Ast, body: &SelectBody, reached: ModelNames<'_>) -> bool {
    let hidden = let_names(ast, body);
    let outputs = body.select_items.iter().map(|&item| ast.get(item));
    outputs
        .flat_map(|output| expressions_below(ast, output.expression))
        .any(|part| !is_flag(ast, part) && of_a_group(ast, body, reached, part, &hidden))
}

/// Whether a check groups, and where its condition alone makes it group.
fn groups(
    ast: &Ast,
    body: &SelectBody,
    ensure: Expr,
    reached: ModelNames<'_>,
    site: &mut CheckSite,
) -> bool {
    if body.group_by_clause.is_some()
        || selects_of_a_group(ast, body, reached)
        || !group_reads(ast, body, reached, ensure, false).is_empty()
    {
        return true;
    }
    let mut hidden = let_names(ast, body);
    let mut items = body.select_items.iter().map(|&item| ast.get(item));
    if items.any(|item| measure_in(ast, body, reached, item.expression, &hidden).is_some()) {
        return true;
    }
    hidden.extend(output_names(ast, body));
    site.measure = measure_in(ast, body, reached, ensure, &hidden)
        .map(|(parts, part)| (parts.join("."), crate::py::span(ast, part.raw()).clone()));
    site.measure.is_some()
}

/// The nodes that [`ungrouped_reads`] adds to the condition of `check`: a copy takes the place of
/// each read of an output.
fn copied_nodes(ast: &Ast, check: &CheckRuleDef, body: &SelectBody) -> i64 {
    let reads = name_reads(ast, check.ensure);
    let mut seen = HashSet::new();
    let mut nodes = 0_i64;
    for &item in &body.select_items {
        let item = ast.get(item);
        let Some(name) = output_name(ast, item) else {
            continue;
        };
        let read = (reads.iter())
            .filter(|&&read| ast.get(read).name == name)
            .count() as i64;
        if read > 0 && !holds_window(ast, item.expression) && seen.insert(name) {
            let added = _measure(ast, item.expression).nodes - 1;
            nodes = nodes.saturating_add(added.saturating_mul(read));
        }
    }
    nodes
}

/// Whether an output is known only after the window: it is a window call or computes with one.
fn holds_window(ast: &Ast, output: Expr) -> bool {
    !windows_in(ast, output.raw()).is_empty()
}

/// The condition of a check whose body does not group, over the rows of its body: each output it
/// reads, but a window output, replaced by a copy of its value (`site.window` and `site.copied`
/// say which), and the outputs it reads that an input field may also name. `body` gains the `let`s
/// that such a copy reads ([`beside_rows`]).
fn ungrouped_reads(
    ast: &mut Ast,
    check: &CheckRuleDef,
    body: &mut SelectBody,
    copies: &mut u32,
    site: &mut CheckSite,
) -> (Expr, Vec<Probed>) {
    // The outputs the condition may read, but for each that selects a field under its own name
    // (`itself`): outside the test of an `any(...)` that name reads the field.
    let mut outputs: Vec<(String, Expr, bool)> = Vec::new();
    let mut itself: Vec<(String, Expr)> = Vec::new();
    for &item in &body.select_items {
        let item = ast.get(item);
        let Some(name) = output_name(ast, item) else {
            continue;
        };
        if matches!(item.expression, Expr::NameExpr(id) if ast.get(id).name == name) {
            itself.push((name, item.expression));
        } else {
            outputs.push((name, item.expression, holds_window(ast, item.expression)));
        }
    }
    let reads = name_reads(ast, check.ensure);
    site.window = outputs.iter().find_map(|(name, _, window)| {
        (*window && reads.iter().any(|&read| ast.get(read).name == *name)).then(|| name.clone())
    });
    let windowed = site.window.is_some();
    let mut probed: Vec<Probed> = Vec::new();
    for (name, expression, window) in &outputs {
        let reads: Vec<Id<NameExpr>> = reads
            .iter()
            .copied()
            .filter(|&read| ast.get(read).name == *name)
            .collect();
        if *window || reads.is_empty() || probed.iter().any(|(probed, ..)| probed == name) {
            continue;
        }
        // `select b.NAME` selects the field `b.NAME` itself.
        let field = match *expression {
            Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
                [_, last] if last == name => Some(ast.get(id).parts.join(".")),
                _ => None,
            },
            _ => None,
        };
        probed.push((name.clone(), reads, field));
    }
    // A QUALIFY refuses a name that is both an input field and an output, even an output that
    // selects that very field, and the row of an `any(...)` may have a field of that name: such a
    // read of the FROM input's field is written as one. A let's name is no input field, and both
    // read it.
    let input = (body.join_clauses.is_empty()).then(|| from_binding(ast, body));
    let (inputs, _) = inputs_of(ast, body);
    let lets = value_names(ast, body);
    let names: HashMap<Expr, Vec<Id<AnyExpr>>> =
        outer_names(ast, check.ensure).into_iter().collect();
    let mut hidden = IndexSet::new();
    let mut copied = Vec::new();
    let condition = replace(ast, check.ensure, &mut |ast, node| {
        let read = ast.cast::<NameExpr>(node)?;
        let tests = names.get(&Expr::NameExpr(read))?;
        let NameExpr { span, name } = ast.get(read).clone();
        let itself = (itself.iter()).find(|(own, _)| *own == name && !lets.contains(own));
        if itself.is_some()
            && let Some(input) = &input
            && (windowed || !tests.is_empty())
            && !is_a_row(ast, tests, input)
        {
            let parts = vec![input.clone(), name];
            let read = ast.push(DottedNameExpr { span, parts }).raw();
            ast.note_written(read, node);
            return Some(read);
        }
        let value = match itself {
            Some((_, field)) => (!tests.is_empty()).then_some(*field)?,
            None => {
                let mut outputs = outputs.iter().filter(|(_, _, window)| !window);
                outputs.find(|(output, ..)| *output == name)?.1
            }
        };
        copied.push(crate::py::span(ast, value.raw()).clone());
        let value = beside_rows(ast, value, tests, &inputs, &lets, &mut hidden);
        Some(copy(ast, value, copies).raw())
    });
    site.copied = copied;
    if !hidden.is_empty() {
        let mut clause = match body.let_clause {
            Some(clause) => ast.get(clause).clone(),
            None => LetClause {
                span: site.ensure.clone(),
                bindings: Vec::new(),
            },
        };
        for (position, part) in hidden.into_iter().enumerate() {
            // A `let` stands before what reads it, here where no authored node does.
            let mut span = point(crate::py::span(ast, part.raw()), 0);
            span.column = span.column.saturating_sub(1);
            span.end_column = span.column;
            let expression = copy(ast, part, copies);
            clause.bindings.push(ast.push(LetBinding {
                span,
                name: format!("{ROW} {}", position + 1),
                expression,
            }));
        }
        body.let_clause = Some(ast.push(clause));
    }
    (condition, probed)
}

/// `value`, which an output selects, as a condition reads it in `tests`. There the name of a row hides
/// the input or the path that `value` reads by it, and a field of a row makes a bare name ambiguous.
/// So `hidden` gains each part of `value` with such a name, for a `let` of the query (`ensure row N`),
/// which reads the query's own input wherever its name stands. No `let` holds a row, so a call that
/// takes the row of one of the `inputs`, as a relationship does, is one part.
fn beside_rows(
    ast: &mut Ast,
    value: Expr,
    tests: &[Id<AnyExpr>],
    inputs: &IndexMap<String, String>,
    lets: &[String],
    hidden: &mut IndexSet<Expr>,
) -> Expr {
    if tests.is_empty() {
        return value;
    }
    let hides = |name: Expr| match parts_of(ast, name) {
        Some([name]) => !lets.contains(name) || is_a_row(ast, tests, name),
        Some([first, ..]) => is_a_row(ast, tests, first),
        _ => false,
    };
    let takes_a_row = |call: Id<CallExpr>| {
        let mut names = (ast.get(call).arguments.iter()).filter_map(|&name| parts_of(ast, name));
        names.any(|name| matches!(name, [name] if inputs.contains_key(name)))
    };
    let mut parts = HashSet::new();
    let mut pending = vec![value];
    while let Some(part) = pending.pop() {
        let relation = match part {
            Expr::AnyExpr(id) => ast.get(id).relation_name.split('.').next(),
            _ => None,
        };
        let whole = matches!(part, Expr::CallExpr(call) if takes_a_row(call));
        if relation.is_none() && !whole && parts_of(ast, part).is_none() {
            pending.extend(child_expressions(ast, part));
        } else if relation.is_some_and(|first| is_a_row(ast, tests, first))
            || (outer_names(ast, part).into_iter()).any(|(name, _)| hides(name))
        {
            parts.insert(part);
        }
    }
    replace(ast, value, &mut |ast, node| {
        let part = Expr::of(ast, node).filter(|part| parts.contains(part))?;
        let (position, _) = hidden.insert_full(part);
        let read = ast.push(NameExpr {
            span: crate::py::span(ast, node).clone(),
            name: format!("{ROW} {}", position + 1),
        });
        ast.note_written(read.raw(), node);
        Some(read.raw())
    })
}

/// Where the body does not group, its WHERE (its QUALIFY where the condition reads a window
/// output) also filters by the condition ([`ungrouped_reads`]); and the probe query, where the
/// analysis adds a test ([`probe_query`]).
#[allow(clippy::too_many_arguments)] // the parts of one check's queries
fn ungrouped_condition(
    ast: &mut Ast,
    check: &CheckRuleDef,
    body: &mut SelectBody,
    next: &mut dyn FnMut() -> Span,
    copies: &mut u32,
    site: &mut CheckSite,
    expanded: &Cell<i64>,
) -> Result<Vec<Definition>, Arc<Diagnostic>> {
    if !_expands(expanded, copied_nodes(ast, check, body)) {
        let subject = body_query(&check.name);
        return Err(_total_diagnostic(ast, &subject, site.ensure.clone()));
    }
    let (condition, probed) = ungrouped_reads(ast, check, body, copies, site);
    let windowed = site.window.is_some();
    site.test = crate::py::span(ast, condition.raw()).clone();
    // A select item that reads a nested relation field gives a check no relation row: its
    // `is None` test refuses such a field (beside a window the body itself refuses it).
    let mut carried: Vec<Expr> = Vec::new();
    if !windowed {
        for &item in &body.select_items {
            let item = ast.get(item).clone();
            let parts = match item.expression {
                Expr::NameExpr(id) => vec![ast.get(id).name.clone()],
                Expr::DottedNameExpr(id) => ast.get(id).parts.clone(),
                _ => continue,
            };
            let at = next();
            let field = parts.join(".");
            let read = if let [name] = parts.as_slice() {
                Expr::NameExpr(ast.push(NameExpr {
                    span: at.clone(),
                    name: name.clone(),
                }))
            } else {
                Expr::DottedNameExpr(ast.push(DottedNameExpr {
                    span: at.clone(),
                    parts,
                }))
            };
            carried.push(Expr::IsNullExpr(ast.push(IsNullExpr {
                span: at.clone(),
                value: read,
                negated: false,
            })));
            site.carried.push((at, item.span, field));
        }
    }
    // The condition stands alone, or beside the body's own WHERE, which the probe query then
    // tests alone: `WHERE and CONDITION` is refused for either one.
    let own_clause = body.where_clause;
    let mut own_where = None;
    if windowed {
        body.qualify_clause = Some(ast.push(QualifyClause {
            span: site.ensure.clone(),
            expression: condition,
        }));
    } else if let Some(clause) = body.where_clause {
        let clause = ast.get(clause).clone();
        let span = crate::py::span(ast, clause.expression.raw()).clone();
        // At the condition, so that its refusal holds none of the WHERE's warnings.
        site.test = point(&site.ensure, 0);
        let expression = and(ast, clause.expression, condition, &site.test);
        own_where = Some((clause.expression, span));
        body.where_clause = Some(ast.push(WhereClause {
            span: clause.span,
            expression,
        }));
    } else {
        body.where_clause = Some(ast.push(WhereClause {
            span: site.ensure.clone(),
            expression: condition,
        }));
    }
    let mut queries = Vec::new();
    // A window that the condition does not read has the rows that violate the check too.
    if !windowed
        && (body.select_items.iter()).any(|&item| holds_window(ast, ast.get(item).expression))
        && let Some(filter) = std::mem::replace(&mut body.where_clause, own_clause)
    {
        let filter = copy_id(ast, filter, copies);
        queries.push(over_input(ast, check, body, "ensure", filter, next, copies));
        select_test(ast, body, &site.ensure, condition);
    }
    if !probed.is_empty() || !carried.is_empty() || own_where.is_some() {
        queries.push(probe_query(
            ast, check, body, &probed, carried, own_where, next, copies, site,
        ));
    }
    Ok(queries)
}

/// The query `check NAME PART` of the input of `body`, copied: its FROM, JOINs, filters and lets,
/// filtered by `filter`.
fn over_input(
    ast: &mut Ast,
    check: &CheckRuleDef,
    body: &SelectBody,
    part: &str,
    filter: Id<WhereClause>,
    next: &mut dyn FnMut() -> Span,
    copies: &mut u32,
) -> Definition {
    let mut query = body.clone();
    query.from_clause = match body.from_clause {
        SelectFrom::FromClause(id) => SelectFrom::FromClause(copy_id(ast, id, copies)),
        SelectFrom::TableFunctionFromClause(id) => {
            SelectFrom::TableFunctionFromClause(copy_id(ast, id, copies))
        }
    };
    query.join_clauses = body
        .join_clauses
        .iter()
        .map(|&join| {
            // An asof JOIN takes only tests written in its own `on`, which the body's has.
            let mut join = ast.get(join).clone();
            join.asof = false;
            let join = ast.push(join);
            copy_id(ast, join, copies)
        })
        .collect();
    query.join_filters = body
        .join_filters
        .iter()
        .map(|&filter| copy_id(ast, filter, copies))
        .collect();
    query.naming_declarations = body
        .naming_declarations
        .iter()
        .map(|&declaration| copy_id(ast, declaration, copies))
        .collect();
    query.let_clause = body.let_clause.map(|clause| copy_id(ast, clause, copies));
    query.where_clause = Some(filter);
    query.group_by_clause = None;
    query.satisfying_clause = None;
    query.qualify_clause = None;
    query.order_by_clause = None;
    query.limit_clause = None;
    query.distinct_clause = None;
    query.named_windows = Vec::new();
    let at = next();
    query.select_items = vec![marker(ast, at)];
    let name = format!("{} {part}", body_query(&check.name));
    relation(ast, &check.span, name, query)
}

/// The body's input ([`over_input`]) filtered by a balanced `or` of an `INPUT.NAME is None` for each
/// input and each output in `probed`, which an input without the field refuses, the `carried` tests,
/// and a read of a field no input has, which shows that these tests were analysed; beside a copy of
/// the body's own WHERE, as `WHERE and TESTS`.
#[allow(clippy::too_many_arguments)] // the parts of one check's queries
fn probe_query(
    ast: &mut Ast,
    check: &CheckRuleDef,
    body: &SelectBody,
    probed: &[Probed],
    carried: Vec<Expr>,
    own_where: Option<(Expr, Span)>,
    next: &mut dyn FnMut() -> Span,
    copies: &mut u32,
    site: &mut CheckSite,
) -> Definition {
    let from = from_binding(ast, body);
    let mut inputs = vec![from.clone()];
    inputs.extend(
        body.join_clauses
            .iter()
            .map(|&join| ast.get(join).target_binding_name.clone()),
    );
    let mut is_none = |ast: &mut Ast, input: &str, field: &str| {
        let at = next();
        let read = ast.push(DottedNameExpr {
            span: at.clone(),
            parts: vec![input.to_owned(), field.to_owned()],
        });
        let test = Expr::IsNullExpr(ast.push(IsNullExpr {
            span: at.clone(),
            value: Expr::DottedNameExpr(read),
            negated: false,
        }));
        (at, test)
    };
    let (analysed, first) = is_none(ast, &from, NO_FIELD);
    let span = analysed.clone();
    site.analysed = Some(analysed);
    let rows: HashMap<Expr, Vec<Id<AnyExpr>>> =
        outer_names(ast, check.ensure).into_iter().collect();
    let mut tests = vec![first];
    for (name, reads, field) in probed {
        let mut found = Vec::new();
        for input in &inputs {
            let (at, test) = is_none(ast, input, name);
            tests.push(test);
            let qualified = format!("{input}.{name}");
            let ambiguous = if field.as_ref() == Some(&qualified) {
                Vec::new()
            } else {
                (reads.iter())
                    .map(|&read| {
                        let tests = rows.get(&Expr::NameExpr(read));
                        let readable = tests.is_none_or(|tests| !is_a_row(ast, tests, input));
                        order_output_ambiguity_diagnostic(ast, read, &qualified, readable)
                    })
                    .collect()
            };
            found.push((at, ambiguous));
        }
        site.probes.push(Probe { inputs: found });
    }
    tests.extend(carried);
    let mut expression = balanced_or(ast, &tests).unwrap_or(first);
    if let Some((own, own_span)) = own_where {
        let own = copy(ast, own, copies);
        // At the WHERE, whose warnings its refusal holds, as a query's refusal of it does.
        let at = point(&own_span, 0);
        expression = and(ast, own, expression, &at);
        site.filter = Some((at, own_span));
    }
    let filter = ast.push(WhereClause { span, expression });
    over_input(ast, check, body, "probe", filter, next, copies)
}

/// Where the body groups, the condition over its groups: each aggregate and group test it reads,
/// and each group key it reads, becomes an output of the body's query, which it reads by name.
#[allow(clippy::too_many_arguments)] // the parts of one check's queries
fn grouped_condition(
    ast: &mut Ast,
    check: &CheckRuleDef,
    body: &mut SelectBody,
    reached: ModelNames<'_>,
    next: &mut dyn FnMut() -> Span,
    copies: &mut u32,
    site: &mut CheckSite,
    diagnostics: &mut Diags,
) -> Expr {
    let keys = group_keys(ast, body);
    let input = from_binding(ast, body);
    let outputs: Vec<(String, Expr)> = body
        .select_items
        .iter()
        .filter_map(|&item| {
            let item = ast.get(item);
            Some((output_name(ast, item)?, item.expression))
        })
        .collect();
    let mut aggregates: Vec<(NodeId, String, Span)> = Vec::new();
    let reads = group_reads(ast, body, reached, check.ensure, true);
    for (position, aggregate) in reads.into_iter().enumerate() {
        let name = format!("{VALUE} {}", position + 1);
        let span = crate::py::span(ast, aggregate.raw()).clone();
        body.select_items.push(ast.push(SelectItem {
            span: span.clone(),
            alias: Some(name.clone()),
            expression: aggregate,
        }));
        aggregates.push((aggregate.raw(), name, span));
    }
    // Diagnostics and editor fixes must see the expression at the read, including
    // other aggregates and group keys in the fallback of a coalesce.
    let read = |ast: &mut Ast, node: NodeId, name| {
        let span = crate::py::span(ast, node).clone();
        let column = ast.push(NameExpr { span, name }).raw();
        ast.note_written(column, node);
        Some(column)
    };
    let condition = replace(ast, check.ensure, &mut |ast, node| {
        let (_, name, _) = aggregates.iter().find(|(raw, _, _)| *raw == node)?;
        read(ast, node, name.clone())
    });
    // The reads of a group key ([`keys_read`]). A name that another output also has is ambiguous, as
    // in an ORDER BY, and so is one of several keys, unless an output of that name selects one.
    let mut key_reads: Vec<(NodeId, usize)> = Vec::new();
    // The reads of an output, or of the value of a `let`, which no group has, in the test of an
    // `any(...)`, whose row may have a field of its name.
    let mut tested: HashSet<NodeId> = HashSet::new();
    let lets = value_names(ast, body);
    for (read, tests) in outer_names(ast, condition) {
        let node = read.raw();
        let name = ast.cast::<NameExpr>(node);
        let Some(read) = parts_of(ast, read).map(<[String]>::to_vec) else {
            continue;
        };
        let mut names = outputs.iter().map(|(output, _)| output).chain(&lets);
        if !tests.is_empty() && names.any(|name| read == [name.as_str()]) {
            tested.insert(node);
        }
        let found = keys_read(ast, body, &keys, &read);
        let Some(mut index) = found.first().copied() else {
            continue;
        };
        if let Some(name) = name {
            let mut named = outputs.iter().filter(|(output, _)| *output == read[0]);
            let selected = |key: &&usize| {
                named.clone().all(|(_, value)| {
                    parts_of(ast, *value)
                        .is_some_and(|parts| keys_read(ast, body, &keys, parts).contains(key))
                })
            };
            let Some(&key) = found.iter().find(selected) else {
                let qualified = match keys[index].name() {
                    [field] => format!("{input}.{field}"),
                    parts => parts.join("."),
                };
                let first = qualified.split('.').next().unwrap_or_default();
                let readable = !is_a_row(ast, &tests, first);
                diagnostics.push(order_output_ambiguity_diagnostic(
                    ast, name, &qualified, readable,
                ));
                continue;
            };
            index = key;
            if found.len() > 1 && named.next().is_none() {
                let names = || found.iter().map(|&key| keys[key].name());
                let whole: Vec<String> = names().map(|name| name.join(".")).collect();
                let mut ways = _or_names(&whole);
                let mut first = names().map(|name| &name[0]);
                if let Some(row) = first.find(|name| is_a_row(ast, &tests, name)) {
                    ways += &format!(", and give the row {row} another name");
                }
                let message = ambiguous_field(ast, name, &ways);
                diagnostics.push(_diagnostic(&ast.get(name).span, "PIE-S2335", &message));
            }
        }
        key_reads.push((node, index));
    }
    let mut selected: Vec<usize> = Vec::new();
    for &(_, index) in &key_reads {
        if selected.contains(&index) {
            continue;
        }
        selected.push(index);
        let key = keys[index].written;
        let span = crate::py::span(ast, key.raw()).clone();
        let expression = copy(ast, key, copies);
        body.select_items.push(ast.push(SelectItem {
            span,
            alias: Some(format!("{KEY} {}", index + 1)),
            expression,
        }));
    }
    let condition = replace(ast, condition, &mut |ast, node| {
        if let Some((_, index)) = key_reads.iter().find(|(raw, _)| *raw == node) {
            return read(ast, node, format!("{KEY} {}", index + 1));
        }
        let output = ast
            .cast::<NameExpr>(node)
            .filter(|_| tested.contains(&node))?;
        let NameExpr { span, name } = ast.get(output).clone();
        let parts = vec![body_query(&check.name), name];
        let column = ast.push(DottedNameExpr { span, parts }).raw();
        ast.note_written(column, node);
        Some(column)
    });
    // A grouped query outputs an aggregate: one that counts the rows where nothing else does.
    if !selects_of_a_group(ast, body, reached) {
        let at = next();
        let callee = ast.push(NameExpr {
            span: at.clone(),
            name: "count".to_owned(),
        });
        let count = ast.push(CallExpr {
            span: at.clone(),
            callee: NameOrDotted::NameExpr(callee),
            arguments: Vec::new(),
            aggregate_order_by: Vec::new(),
            by: None,
        });
        body.select_items.push(ast.push(SelectItem {
            span: at,
            alias: Some(VALUE.to_owned()),
            expression: Expr::CallExpr(count),
        }));
    }
    site.groups = Some(Groups {
        keys: keys.iter().map(|key| key.name().join(".")).collect(),
        outputs: outputs.into_iter().map(|(name, _)| name).collect(),
        aggregates: aggregates.into_iter().map(|(_, _, span)| span).collect(),
        paths: Vec::new(),
    });
    condition
}

/// The body of the query that filters the groups or the rows of check `check`'s body by `test`.
fn filter_body(
    ast: &mut Ast,
    check: &CheckRuleDef,
    test: Expr,
    select_items: Vec<Id<SelectItem>>,
) -> SelectBody {
    let ensure = crate::py::span(ast, check.ensure.raw()).clone();
    let from_clause = ast.push(FromClause {
        span: ensure.clone(),
        source_name: body_query(&check.name),
        binding_name: None,
    });
    let where_clause = ast.push(WhereClause {
        span: ensure,
        expression: test,
    });
    SelectBody {
        span: check.span.clone(),
        from_clause: SelectFrom::FromClause(from_clause),
        where_clause: Some(where_clause),
        group_by_clause: None,
        select_items,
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
    }
}

/// A query of `body`, as the parser writes one: a block relation where its FROM input is a
/// table function.
pub(crate) fn relation(ast: &mut Ast, span: &Span, name: String, body: SelectBody) -> Definition {
    match body.from_clause {
        SelectFrom::FromClause(from_clause) => Definition::QueryDef(ast.push(QueryDef {
            span: span.clone(),
            name,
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
            parameters: Vec::new(),
        })),
        SelectFrom::TableFunctionFromClause(_) => {
            let body = ast.push(body);
            Definition::BlockRelationDef(ast.push(BlockRelationDef {
                span: span.clone(),
                name,
                kind: ModuleDeclarationKind::Query,
                parameters: Vec::new(),
                let_relations: Vec::new(),
                body: RelationBody::SelectBody(body),
            }))
        }
    }
}

/// The span of no authored node: zero width, `offset` columns after `span`'s start.
fn point(span: &Span, offset: u32) -> Span {
    Span {
        path: span.path.clone(),
        line: span.line,
        column: span.column.saturating_add(offset),
        end_line: span.line,
        end_column: span.column.saturating_add(offset),
        occurrence: 0,
    }
}

fn literal_true(ast: &mut Ast, span: &Span) -> Expr {
    Expr::LiteralExpr(ast.push(LiteralExpr {
        span: span.clone(),
        value: LiteralValue::Bool(true),
    }))
}

pub(crate) fn and(ast: &mut Ast, left: Expr, right: Expr, span: &Span) -> Expr {
    Expr::BinaryExpr(ast.push(BinaryExpr {
        span: span.clone(),
        left,
        operator: "and".to_owned(),
        right,
    }))
}

/// `tests` joined by `or` as a balanced tree, each node at its first test's span: n tests add
/// O(log n) expression levels, where a chain would add n; `None` for no test.
fn balanced_or(ast: &mut Ast, tests: &[Expr]) -> Option<Expr> {
    let (left, right) = tests.split_at(tests.len() / 2);
    if left.is_empty() {
        return right.first().copied();
    }
    let left = balanced_or(ast, left)?;
    let right = balanced_or(ast, right)?;
    let span = crate::py::span(ast, left.raw()).clone();
    Some(Expr::BinaryExpr(ast.push(BinaryExpr {
        span,
        left,
        operator: "or".to_owned(),
        right,
    })))
}

/// The output that keeps a query of no other output valid.
pub(crate) fn marker(ast: &mut Ast, span: Span) -> Id<SelectItem> {
    let value = literal_true(ast, &span);
    ast.push(SelectItem {
        span,
        alias: Some(VALUE.to_owned()),
        expression: value,
    })
}

/// `expression` with each node that `with` maps replaced, bottom up.
fn replace(
    ast: &mut Ast,
    expression: Expr,
    with: &mut dyn FnMut(&mut Ast, NodeId) -> Option<NodeId>,
) -> Expr {
    let rebuilt = _rebuild(
        ast,
        expression.raw(),
        &mut |ast, original, rebuilt| {
            if original == rebuilt {
                with(ast, rebuilt).unwrap_or(rebuilt)
            } else {
                rebuilt
            }
        },
        None,
    );
    Expr::of(ast, rebuilt).unwrap_or(expression)
}

/// A copy of the tree at `raw` in new nodes, each span a later occurrence of its range, as an
/// inlined argument read twice is: a node the analysis reads twice is copied once more.
fn copy_raw(ast: &mut Ast, raw: NodeId, copies: &mut u32) -> NodeId {
    *copies += 1;
    let occurrence = *copies;
    _rebuild(
        ast,
        raw,
        &mut |ast, _, rebuilt| {
            let Some(mut span) = ast.node(rebuilt).span().cloned() else {
                return rebuilt;
            };
            span.occurrence += occurrence;
            ast.replace_span(rebuilt, span).unwrap_or(rebuilt)
        },
        None,
    )
}

fn copy(ast: &mut Ast, expression: Expr, copies: &mut u32) -> Expr {
    let copied = copy_raw(ast, expression.raw(), copies);
    Expr::of(ast, copied).unwrap_or(expression)
}

fn copy_id<T: AstNode>(ast: &mut Ast, id: Id<T>, copies: &mut u32) -> Id<T> {
    let copied = copy_raw(ast, id.raw(), copies);
    ast.cast::<T>(copied).unwrap_or(id)
}

/// The outermost calls [`of_a_group`], totals and group tests (`any(... for o in group)`) below
/// `ensure`, the condition over `body`, in source order: a window or another `any(...)` holds none,
/// since a window does not group and an `any(...)` tests a row. Where the body groups (`grouped`),
/// each `max(a, b)` or `min(a, b)` that an output can hold is one too: an output also reads the
/// `let` of a number, and computes the pair once. Any other pair is the conditional that it means.
fn group_reads(
    ast: &Ast,
    body: &SelectBody,
    reached: ModelNames<'_>,
    ensure: Expr,
    grouped: bool,
) -> Vec<Expr> {
    let mut hidden = let_names(ast, body);
    hidden.extend(output_names(ast, body));
    let mut found = Vec::new();
    let mut pending = vec![ensure];
    while let Some(expression) = pending.pop() {
        let test =
            matches!(expression, Expr::AnyExpr(id) if ast.get(id).relation_name == GROUP_SOURCE);
        let flag = is_flag(ast, expression) || is_total(ast, expression.raw());
        let pair = grouped
            && is_semantic_aggregate_call(ast, expression)
            && fits_an_output(ast, body, expression);
        if test || flag || pair || of_a_group(ast, body, reached, expression, &hidden) {
            found.push(expression);
            continue;
        }
        pending.extend(child_expressions(ast, expression).into_iter().rev());
    }
    found
}

/// Whether an output of `body`, which groups, can hold `value`: it reads no other relation, and the
/// condition reads none of its names as an output or a group key that is no field of that name.
fn fits_an_output(ast: &Ast, body: &SelectBody, value: Expr) -> bool {
    let (inputs, _) = inputs_of(ast, body);
    let keys = group_keys(ast, body);
    let reads_other = |read: Id<NameExpr>| {
        let name = &ast.get(read).name;
        let is_field = |parts: &[String]| match parts {
            [field] => field == name,
            [owner, field] => field == name && inputs.contains_key(owner),
            _ => false,
        };
        let read = keys_read(ast, body, &keys, std::slice::from_ref(name));
        let mut outputs = body.select_items.iter().map(|&item| ast.get(item));
        !read.iter().all(|&key| is_field(keys[key].name()))
            || outputs.any(|output| {
                output_name(ast, output).as_ref() == Some(name)
                    && !parts_of(ast, output.expression).is_some_and(is_field)
            })
    };
    let nodes = _tree_nodes(ast, value.raw());
    // An aggregate reads the rows of the group, where each name is a field.
    let of_rows: HashSet<NodeId> = (nodes.iter())
        .filter(|&&node| Expr::of(ast, node).is_some_and(|part| aggregates_rows(ast, part)))
        .flat_map(|&node| _tree_nodes(ast, node))
        .collect();
    let mut reads = name_reads(ast, value).into_iter();
    !reads.any(|read| !of_rows.contains(&read.raw()) && reads_other(read))
        && !nodes.into_iter().any(|node| reads_a_relation(ast, node))
}

/// A key of a GROUP BY.
struct GroupKey {
    /// Where it first stands.
    written: Expr,
    /// Each way in which it is written, the one that names its input first.
    ways: Vec<Vec<String>>,
}

impl GroupKey {
    fn name(&self) -> &[String] {
        &self.ways[0]
    }
}

/// The GROUP BY keys of `body`. Several grouping sets can list one key, each with or without the name
/// of its input before it.
fn group_keys(ast: &Ast, body: &SelectBody) -> Vec<GroupKey> {
    let (inputs, _) = inputs_of(ast, body);
    let mut keys: Vec<GroupKey> = Vec::new();
    for &item in (body.group_by_clause.iter()).flat_map(|&clause| &ast.get(clause).items) {
        let (written, way) = match ast.get(item).key {
            NameOrDotted::NameExpr(id) => (Expr::NameExpr(id), vec![ast.get(id).name.clone()]),
            NameOrDotted::DottedNameExpr(id) => {
                (Expr::DottedNameExpr(id), ast.get(id).parts.clone())
            }
        };
        match (keys.iter_mut()).find(|key| one_field(key.name(), &way, &inputs)) {
            Some(key) if key.ways.contains(&way) => {}
            Some(key) => {
                key.ways.push(way);
                key.ways.sort_by_key(|way| std::cmp::Reverse(way.len()));
            }
            None => keys.push(GroupKey {
                written,
                ways: vec![way],
            }),
        }
    }
    keys
}

/// The places in `keys`, the [`group_keys`] of `body`, of those that a condition over its groups reads
/// as `read`: the key written so, each with or without the name of the FROM input before it. A name
/// alone, which beside a JOIN may be a field of any input, else reads each key that ends in it, unless
/// a `let` gives it another value.
fn keys_read(ast: &Ast, body: &SelectBody, keys: &[GroupKey], read: &[String]) -> Vec<usize> {
    fn bare<'a>(parts: &'a [String], input: &str) -> &'a [String] {
        match parts {
            [owner, rest @ ..] if owner == input && !rest.is_empty() => rest,
            _ => parts,
        }
    }
    let input = from_binding(ast, body);
    let of_any_input =
        |key: &[String]| read.len() == 1 && key.len() > 1 && !body.join_clauses.is_empty();
    let places = |reads: &dyn Fn(&[String]) -> bool| -> Vec<usize> {
        let read = |key: &usize| keys[*key].ways.iter().any(|way| reads(way));
        (0..keys.len()).filter(read).collect()
    };
    let written = places(&|key| bare(key, &input) == bare(read, &input) && !of_any_input(key));
    let [name] = read else {
        return written;
    };
    if !written.is_empty() {
        return written;
    }
    let mut last = places(&|key| key.last() == Some(name));
    let (inputs, _) = inputs_of(ast, body);
    // A `let` can also name an input, which is no value.
    if !last.is_empty()
        && !inputs.contains_key(name)
        && let Some(value) = _let_value(ast, name, &let_values(ast, body))
    {
        let value = parts_of(ast, value);
        last.retain(|&key| value.is_some_and(|value| one_field(value, keys[key].name(), &inputs)));
    }
    last
}

/// Whether `one` and `other` read one field: a path with no input before it is of the only input that
/// has it (PIE-S2905).
fn one_field(one: &[String], other: &[String], inputs: &IndexMap<String, String>) -> bool {
    let ((own, one), (input, other)) = (of_input(one, inputs), of_input(other, inputs));
    one == other && (own.is_none() || input.is_none() || own == input)
}

/// The input of `inputs` that `parts` starts with, and the names behind it. A name alone is a field.
fn of_input<'a>(
    parts: &'a [String],
    inputs: &IndexMap<String, String>,
) -> (Option<&'a String>, &'a [String]) {
    match parts {
        [input, path @ ..] if !path.is_empty() && inputs.contains_key(input) => (Some(input), path),
        _ => (None, parts),
    }
}

/// The names below `expression`, in source order, but those of a row: what an `any(...)` binds hides any
/// other of that name in its parentheses, and nowhere else. Each with the tests around it.
fn outer_names(ast: &Ast, expression: Expr) -> Vec<(Expr, Vec<Id<AnyExpr>>)> {
    (_lexical_any_scopes(ast, expression.raw(), None).into_iter())
        .filter_map(|(node, tests)| Some((Expr::of(ast, node)?, tests)))
        .filter(|(name, tests)| {
            (parts_of(ast, *name).and_then(<[String]>::first))
                .is_some_and(|first| !is_a_row(ast, tests, first))
        })
        .collect()
}

/// Whether one of `tests` binds its row as `name`.
fn is_a_row(ast: &Ast, tests: &[Id<AnyExpr>], name: &str) -> bool {
    (tests.iter()).any(|&test| ast.get(test).binding_name == name)
}

/// The bare names among the [`outer_names`] of `expression`.
fn name_reads(ast: &Ast, expression: Expr) -> Vec<Id<NameExpr>> {
    (outer_names(ast, expression).into_iter())
        .filter_map(|(name, _)| match name {
            Expr::NameExpr(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// The name a body's rows have its FROM input's fields under.
fn from_binding(ast: &Ast, body: &SelectBody) -> String {
    match body.from_clause {
        SelectFrom::FromClause(id) => {
            let from = ast.get(id);
            from.binding_name
                .clone()
                .unwrap_or_else(|| from.source_name.clone())
        }
        SelectFrom::TableFunctionFromClause(id) => ast.get(id).binding_name.clone(),
    }
}

/// The output name of a select item: its alias, else the last part of the field it reads.
fn output_name(ast: &Ast, item: &SelectItem) -> Option<String> {
    if let Some(alias) = &item.alias {
        return Some(alias.clone());
    }
    match item.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    }
}

/// The diagnostics of the checks at `sites` among `found`, those the analysis of their queries
/// reported inside them, deduplicated: a refusal of what the analysis tests is the refusal of
/// what it tests (the condition, PIE-S2808; the body's WHERE, PIE-S2202 as a query's; a nested
/// relation field, PIE-S2808), and the probe query's tests tell whether an output read is
/// ambiguous, PIE-S2102 as an ORDER BY reports it. A read that a grouped condition cannot make is
/// PIE-S2808, and so is what a condition after a window reads that its QUALIFY refuses. A SQL
/// emission warning is dropped, and so is the WHERE warning PIE-S2383 at the condition or at an
/// output it reads. Any other error at a node the analysis added, or of the probe query, refuses
/// its check (PIE-S2808) when nothing else does; so does an error that the analysis reports
/// outside every check and `own`, the analysis of the module or project without its checks, does
/// not report, such as the recursion limit's PIE-S2006, for every check. That limit in `own` is the
/// checks' too, whichever file each names as the one that nests deepest. So no error of the analysis
/// is dropped.
#[must_use]
pub fn check_diagnostics(
    sites: &[CheckSite],
    found: &[Arc<Diagnostic>],
    own: &[Arc<Diagnostic>],
) -> Diags {
    let own: HashSet<&Diagnostic> = own.iter().map(|diagnostic| &**diagnostic).collect();
    let own_limit = own.iter().any(|own| own.code == RECURSION_LIMIT);
    let outside = found.iter().find(|diagnostic| {
        diagnostic.severity == Severity::Error
            && !sites.iter().any(|site| within(site, diagnostic))
            && !own.contains(&***diagnostic)
            && !(own_limit && diagnostic.code == RECURSION_LIMIT)
    });
    let mut out: IndexSet<Arc<Diagnostic>> = IndexSet::new();
    for site in sites {
        let here: Vec<&Arc<Diagnostic>> = found
            .iter()
            .filter(|diagnostic| within(site, diagnostic))
            .collect();
        let at_point = |span: &Span| {
            here.iter()
                .filter(|diagnostic| at(span, &diagnostic.location))
                .collect::<Vec<_>>()
        };
        let unknown = |span: &Span| {
            at_point(span)
                .iter()
                .any(|diagnostic| diagnostic.code == UNKNOWN_FIELD)
        };
        // The probe query refuses a body's WHERE that is not Bool where it tests it alone.
        let own_where_refused = site.filter.as_ref().is_some_and(|(test, _)| {
            at_point(test)
                .iter()
                .any(|diagnostic| diagnostic.code == AND_OPERANDS)
        });
        let mut kept: Vec<Arc<Diagnostic>> = Vec::new();
        // An error of the analysis that no rule below places in the check.
        let mut unplaced: Option<&Arc<Diagnostic>> = None;
        // The first input whose `INPUT.NAME is None` the analysis does not refuse has the field.
        if site.analysed.as_ref().is_some_and(unknown) {
            for probe in &site.probes {
                if let Some((_, ambiguous)) = probe.inputs.iter().find(|(test, _)| !unknown(test)) {
                    kept.extend(ambiguous.iter().cloned());
                }
            }
        }
        let answers: Vec<&Span> = site
            .analysed
            .iter()
            .chain(
                site.probes
                    .iter()
                    .flat_map(|probe| probe.inputs.iter().map(|(test, _)| test)),
            )
            .collect();
        // The probe query says what its tests refuse; an error it reports of itself is unplaced.
        let probe = format!("{} probe", body_query(&site.name));
        for &diagnostic in &here {
            let location = &diagnostic.location;
            let error = diagnostic.severity == Severity::Error;
            if diagnostic.code == EMISSION_WARNING
                || (diagnostic.code == LEFT_JOIN_WHERE
                    && std::iter::once(&site.ensure)
                        .chain(&site.copied)
                        .any(|span| inside(span, location)))
            {
                continue;
            }
            if diagnostic
                .message
                .as_str()
                .is_some_and(|message| message.contains(&probe))
            {
                if error {
                    unplaced.get_or_insert(diagnostic);
                }
                continue;
            }
            // The condition where it is tested: alone (a WHERE or QUALIFY that is not Bool), or
            // beside the body's WHERE, unless the probe query refuses that WHERE alone.
            let tested = if zero_width(location) {
                AND_OPERANDS
            } else {
                NOT_BOOL
            };
            if diagnostic.code == tested && at(&site.test, location) {
                if !(zero_width(location) && own_where_refused) {
                    kept.push(Arc::new(crate::py::diagnostic(
                        &site.ensure,
                        CHECK_INVALID,
                        Severity::Error,
                        format!(
                            "The ensure condition of check {} must be Bool; a row violates the \
                             check where it is false or None",
                            site.name
                        ),
                        None,
                    )));
                }
                continue;
            }
            if zero_width(location) {
                let refused = diagnostic.code == AND_OPERANDS;
                if let Some((_, clause)) = site
                    .filter
                    .as_ref()
                    .filter(|(test, _)| refused && at(test, location))
                {
                    // The text a query's WHERE that is not Bool has (`predicate_checks.rs`).
                    let refusal = Arc::new(crate::py::diagnostic(
                        clause,
                        NOT_BOOL,
                        Severity::Error,
                        "Expected Bool expression in where clause",
                        None,
                    ));
                    // The way at an operator ends in the name of its operand.
                    let way = (diagnostic.suggestion.as_ref()).and_then(|way| way.as_str());
                    let way = way.and_then(|way| way.split(" for `").next());
                    let way = way.map(str::to_owned);
                    kept.push(with_way(refusal, way));
                } else if let Some((_, item, field)) = site
                    .carried
                    .iter()
                    .find(|(test, _, _)| diagnostic.code == "PIE-S2805" && at(test, location))
                {
                    kept.push(Arc::new(crate::py::diagnostic(
                        item,
                        CHECK_INVALID,
                        Severity::Error,
                        format!(
                            "Check {} selects nested relation field {field}; the rows of a check \
                             are relation rows, so select values, not nested relations",
                            site.name
                        ),
                        None,
                    )));
                } else if error
                    // A probe test refused as an unknown or a nested field answers it.
                    && !(matches!(diagnostic.code.as_str(), UNKNOWN_FIELD | "PIE-S2805")
                        && answers.iter().any(|span| at(span, location)))
                {
                    unplaced.get_or_insert(diagnostic);
                }
                continue;
            }
            // Read in the condition or in an output it reads.
            if let Some(window) = &site.window
                && std::iter::once(&site.ensure)
                    .chain(&site.copied)
                    .any(|span| inside(span, location))
                && let Some(what) = after_the_window(diagnostic)
            {
                kept.push(Arc::new(Diagnostic {
                    code: CHECK_INVALID.to_owned(),
                    message: format!(
                        "The ensure condition of check {} reads window output {window}, so it is \
                         tested after the window, where {what} is not available; select the \
                         window in a query and check that query's rows",
                        site.name
                    )
                    .into(),
                    suggestion: None,
                    ..(**diagnostic).clone()
                }));
                continue;
            }
            if let Some(groups) = &site.groups
                && inside(&site.ensure, location)
                && !groups.aggregates.iter().any(|span| inside(span, location))
                && let Some((read, place)) = outside_the_groups(site, groups, diagnostic)
            {
                kept.push(outside_group_read(site, groups, diagnostic, read, place));
                continue;
            }
            kept.extend(renamed(site, diagnostic));
        }
        // The body can fail at the added count() before the filter gets to the measure.
        if let Some(diagnostic) = unplaced
            && diagnostic.code == "PIE-S2312"
            && let (Some(groups), Some((read, place))) = (&site.groups, &site.measure)
            && !kept.iter().any(|kept| kept.severity == Severity::Error)
        {
            kept.push(outside_group_read(
                site,
                groups,
                diagnostic,
                read,
                Some(place),
            ));
        }
        if let Some(diagnostic) = unplaced.or(outside)
            && !kept.iter().any(|kept| kept.severity == Severity::Error)
        {
            // Its queries named as the check.
            let check = body_query(&site.name);
            let message = diagnostic
                .message
                .as_str()
                .unwrap_or_default()
                .replace(&probe, &check)
                .replace(&format!("{check} ensure"), &check);
            kept.push(Arc::new(crate::py::diagnostic(
                &site.ensure,
                CHECK_INVALID,
                Severity::Error,
                format!(
                    "Check {} could not be analysed as a check: {} {message}",
                    site.name, diagnostic.code
                ),
                None,
            )));
        }
        // An output's read is checked at its item and in the WHERE's copy, which alone names a near
        // field: the error with the name stands for both.
        let bare: HashSet<Diagnostic> = kept
            .iter()
            .filter_map(|diagnostic| {
                Some(Diagnostic {
                    message: without_hint(diagnostic)?,
                    suggestion: None,
                    ..(**diagnostic).clone()
                })
            })
            .collect();
        kept.retain(|diagnostic| !bare.contains(&**diagnostic));
        out.extend(kept);
    }
    out.into_iter().collect()
}

/// Whether the analysis reports `diagnostic` in the check at `site`.
#[must_use]
pub fn within(site: &CheckSite, diagnostic: &Diagnostic) -> bool {
    diagnostic.code != RECURSION_LIMIT
        && (inside(&site.span, &diagnostic.location) || added(site, &diagnostic.location))
}

fn outside_group_read(
    site: &CheckSite,
    groups: &Groups,
    diagnostic: &Arc<Diagnostic>,
    read: &str,
    place: Option<&Span>,
) -> Arc<Diagnostic> {
    let listed = |names: &[String]| {
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    Arc::new(Diagnostic {
        code: CHECK_INVALID.to_owned(),
        message: format!(
            "The ensure condition of check {} reads {read} outside its groups: with \
             group by or an aggregate it reads only the group keys ({}), the \
             select's outputs ({}) and aggregates",
            site.name,
            listed(&groups.keys),
            listed(&groups.outputs)
        )
        .into(),
        location: place.map_or_else(|| Arc::clone(&diagnostic.location), _span_location),
        suggestion: None,
        ..(**diagnostic).clone()
    })
}

/// The field that `diagnostic` does not find beside `groups`, or the path, whose own place this gives.
fn outside_the_groups<'d>(
    site: &CheckSite,
    groups: &'d Groups,
    diagnostic: &'d Diagnostic,
) -> Option<(&'d str, Option<&'d Span>)> {
    if diagnostic.code == UNKNOWN_FIELD {
        let message = diagnostic.message.as_str()?;
        let read = message.strip_prefix("Unknown field: ").or_else(|| {
            // A `let`, which the test of an `any(...)` reads of the groups.
            let read = message.strip_prefix("Unknown or unavailable field in ANY predicate: ")?;
            read.strip_prefix(body_query(&site.name).as_str())?
                .strip_prefix('.')
        })?;
        return Some((read.split(';').next().unwrap_or(read).trim(), None));
    }
    let mut paths = groups
        .paths
        .iter()
        .filter(|_| diagnostic.code == UNKNOWN_RELATION);
    let (_, path, place) = paths.find(|(test, ..)| inside(test, &diagnostic.location))?;
    Some((path, Some(place)))
}

/// What a condition after a window holds that `diagnostic` refuses as its QUALIFY refuses it.
fn after_the_window(diagnostic: &Diagnostic) -> Option<String> {
    let message = diagnostic.message.as_str()?;
    if diagnostic.code == "PIE-S2805" {
        let (field, _) = message
            .strip_prefix("Nested relation field ")?
            .split_once(" cannot be read in QUALIFY:")?;
        return Some(format!("nested relation field {field}"));
    }
    AFTER_THE_WINDOW
        .iter()
        .find(|(code, text, _)| diagnostic.code == *code && message.contains(text))
        .map(|(_, _, what)| (*what).to_owned())
}

/// `diagnostic` in the names `site`'s check was written with: the query that filters its groups
/// named as the check, and each group key that query reads as written in `group by`. A `not in`
/// warning names the reads it lists as the condition has them, where an aggregate or group test
/// is a call, not a read, so one that lists only those is dropped (`None`).
fn renamed(site: &CheckSite, diagnostic: &Arc<Diagnostic>) -> Option<Arc<Diagnostic>> {
    let check = body_query(&site.name);
    let Some(message) = diagnostic.message.as_str() else {
        return Some(Arc::clone(diagnostic));
    };
    // Subtotals refuse a `let` in a `max(a, b)` as an unknown field.
    let read = (message.strip_prefix("Unknown field: ")).and_then(|read| read.split_once("; "));
    if let Some((name, _)) = read.filter(|(name, hint)| *hint == no_key_hint(name))
        && inside(&site.ensure, &diagnostic.location)
    {
        let hint = format!("add {name} to `group by`");
        return Some(Arc::new(Diagnostic {
            code: "PIE-S2318".to_owned(),
            message: format!("Grouped projection is not a GROUP BY key: {name}; {hint}").into(),
            suggestion: Some(hint.into()),
            ..(**diagnostic).clone()
        }));
    }
    let mut renamed = message.replace(&format!("{check} ensure"), &check);
    if let Some(groups) = &site.groups {
        let key = |name: &str| {
            let index: usize = name.strip_prefix(KEY)?.trim_start().parse().ok()?;
            groups.keys.get(index.checked_sub(1)?)
        };
        let listed = (diagnostic.code == NOT_IN_NONE)
            .then(|| {
                renamed
                    .strip_prefix("`not in` is never True when ")?
                    .split_once(" is None: ")
            })
            .flatten();
        if let Some((names, _)) = listed {
            let mut kept: Vec<String> = Vec::new();
            for name in names.split(" or ").map(|name| name.trim_matches('`')) {
                let name = match key(name) {
                    Some(key) => key.as_str(),
                    None if name.starts_with(VALUE) => continue,
                    None => name,
                };
                if !kept.iter().any(|kept| kept == name) {
                    kept.push(name.to_owned());
                }
            }
            if kept.is_empty() {
                return None;
            }
            renamed = not_in_message(&kept);
        } else {
            // The highest index first: `ensure key 1` is a prefix of `ensure key 10`.
            for (index, key) in groups.keys.iter().enumerate().rev() {
                renamed = renamed.replace(&format!("{KEY} {}", index + 1), key);
            }
        }
    }
    if renamed == message {
        return Some(Arc::clone(diagnostic));
    }
    Some(Arc::new(Diagnostic {
        message: renamed.into(),
        ..(**diagnostic).clone()
    }))
}

fn same_path(span: &Span, location: &SourceLocation) -> bool {
    span.path.as_deref() == location.path.as_ref()
}

/// Whether `location` starts inside `span`.
fn inside(span: &Span, location: &SourceLocation) -> bool {
    let start = (i64::from(span.line), i64::from(span.column));
    let end = (i64::from(span.end_line), i64::from(span.end_column));
    same_path(span, location)
        && start <= (location.line, location.column)
        && (location.line, location.column) < end
}

/// Whether `location` is `span`.
fn at(span: &Span, location: &SourceLocation) -> bool {
    same_path(span, location)
        && (location.line, location.column) == (i64::from(span.line), i64::from(span.column))
        && location.end_line == Some(i64::from(span.end_line))
        && location.end_column == Some(i64::from(span.end_column))
}

/// Whether `location` has no width: no authored node has such a span.
pub(crate) fn zero_width(location: &SourceLocation) -> bool {
    location.end_line == Some(location.line) && location.end_column == Some(location.column)
}

/// Whether `diagnostic` is an error of what an author wrote. The probe query of a check always has
/// one of its own, which must not keep a later step of the analysis from the rest of the program.
#[must_use]
pub fn written_error(diagnostic: &Arc<Diagnostic>) -> bool {
    diagnostic.severity == Severity::Error && !zero_width(&diagnostic.location)
}

/// Whether `location` is a node that the analysis of `site` added after its condition.
fn added(site: &CheckSite, location: &SourceLocation) -> bool {
    same_path(&site.ensure, location)
        && zero_width(location)
        && location.line == i64::from(site.ensure.end_line)
        && location.column > i64::from(site.ensure.end_column)
}

/// The kinds of rule (`docs/spec/diagnostics.md`, data rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleKind {
    /// A declared `check` block.
    Check,
    /// A field whose type admits no None.
    NotNull,
    /// A shape's `unique(...)` key.
    Unique,
    /// A shape's `check(...)` item.
    ShapeCheck,
    /// A type alias's `ensure` on a field of that alias.
    TypeEnsure,
    /// A field of an enum type.
    Enum,
    /// A field whose domain an emission contract narrows.
    Domain,
}

impl RuleKind {
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::NotNull => "not_null",
            Self::Unique => "unique",
            Self::ShapeCheck => "shape_check",
            Self::TypeEnsure => "type_ensure",
            Self::Enum => "enum",
            Self::Domain => "domain",
        }
    }
}

/// What the rules read of the analysis that checked their module: a file's, or a project's.
pub trait RuleFacts {
    /// The shape of `source`, wherever it is declared.
    fn shape(&self, ast: &Ast, source: Id<SourceDef>) -> Option<Id<ShapeDef>>;
    /// Whether `field` of the shape of `source` admits no None.
    fn non_null(&self, ast: &Ast, source: Id<SourceDef>, field: Id<FieldDef>) -> bool;
    /// The alias or enum that a type names, and nothing for any other type.
    fn named_type(&self, ast: &Ast, type_expr: Id<TypeExpr>) -> Option<NamedType>;
    /// The fields of the relation `name`, but for its nested relations.
    fn fields(&self, name: &str) -> Vec<String>;
    /// Whether two sources' fields, each `(SOURCE, FIELD)`, have one type.
    fn same_type(&self, ast: &Ast, one: (&str, &str), other: (&str, &str)) -> bool;
    /// The source that the module declares or imports as `name`.
    fn source_of(&self, name: &str) -> Option<Id<SourceDef>>;
    /// The relationship that the module declares or imports as `name`.
    fn relationship(&self, ast: &Ast, name: &str) -> Option<Id<RelationshipTemplate>>;
    /// The models that the module can read, and its place among their modules.
    fn models(&self, ast: &Ast) -> Option<(Arc<HiddenModels>, usize)>;
    /// Whether the domain of a field is narrower than what its column can hold.
    fn has_domain(&self, _ast: &Ast, _source: Id<SourceDef>, _field: &str) -> bool {
        false
    }
}

/// A declared type that a field's type names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedType {
    Alias(Id<TypeDef>),
    Enum(Id<EnumDef>),
}

/// The facts of a file or of a schema-1 project: `script` is the script as parsed.
pub struct FileFacts<'a> {
    pub model: &'a SemanticModel,
    pub script: Id<Script>,
}

impl FileFacts<'_> {
    /// The row of the relation `name`, where the analysis knows it.
    #[must_use]
    pub fn row(&self, name: &str) -> Option<&RowSchema> {
        let relation = *self.model.relation_symbols.get(name)?;
        let row = match relation {
            Definition::SourceDef(source) => self.model.source_row_schemas.get(&source),
            _ => self
                .model
                .relation_row_schemas
                .get(&TableDefOrQueryDef::of(relation)?),
        };
        row.map(|row| &**row)
    }

    fn type_of(&self, ast: &Ast, (source, field): (&str, &str)) -> Option<&Arc<ResolvedType>> {
        let Some(&Definition::SourceDef(source)) = self.model.relation_symbols.get(source) else {
            return None;
        };
        let field = self
            .model
            .source_row_schemas
            .get(&source)?
            .fields
            .get(field)?;
        let type_expr = ast.get(field.definition?).type_expr;
        self.model.type_expansions.get(&type_expr)
    }
}

impl RuleFacts for FileFacts<'_> {
    fn models(&self, ast: &Ast) -> Option<(Arc<HiddenModels>, usize)> {
        let models = || read_models(ast, vec![file_module(ast, self.script)]);
        (!ast.get(self.script).models.is_empty()).then(|| (Arc::new(models()), 0))
    }

    fn shape(&self, ast: &Ast, source: Id<SourceDef>) -> Option<Id<ShapeDef>> {
        let name = ast.get(source).shape_name.as_ref()?;
        match self.model.type_symbols.get(name)? {
            Definition::ShapeDef(shape) => Some(*shape),
            _ => None,
        }
    }

    fn non_null(&self, ast: &Ast, _source: Id<SourceDef>, field: Id<FieldDef>) -> bool {
        let type_expr = ast.get(field).type_expr;
        self.model.type_nullability.get(&type_expr) == Some(&EffectiveNullability::NonNull)
    }

    fn named_type(&self, ast: &Ast, type_expr: Id<TypeExpr>) -> Option<NamedType> {
        let resolved = self.model.type_resolutions.get(&type_expr)?;
        let definition = resolved.definition?;
        match resolved.kind {
            TypeKind::TypeAlias => ast.cast(definition).map(NamedType::Alias),
            TypeKind::Enum => ast.cast(definition).map(NamedType::Enum),
            _ => None,
        }
    }

    fn fields(&self, name: &str) -> Vec<String> {
        self.row(name)
            .into_iter()
            .flat_map(|row| row.fields.values())
            .filter(|field| field.elements.is_none())
            .map(|field| field.name.clone())
            .collect()
    }

    fn same_type(&self, ast: &Ast, one: (&str, &str), other: (&str, &str)) -> bool {
        self.type_of(ast, one)
            .is_some_and(|found| Some(found) == self.type_of(ast, other))
    }

    fn source_of(&self, name: &str) -> Option<Id<SourceDef>> {
        match self.model.relation_symbols.get(name)? {
            Definition::SourceDef(source) => Some(*source),
            _ => None,
        }
    }

    fn relationship(&self, ast: &Ast, name: &str) -> Option<Id<RelationshipTemplate>> {
        relationship(ast, self.script, name)
    }
}

/// The relationship that `script` declares as `name`.
#[must_use]
pub fn relationship(ast: &Ast, script: Id<Script>, name: &str) -> Option<Id<RelationshipTemplate>> {
    let templates = &ast.get(script).relationship_templates;
    templates
        .iter()
        .copied()
        .find(|&template| ast.get(template).name == name)
}

/// The form of a declared check: the canonical coverage of a relationship, or any other query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckForm {
    References,
    Query,
}

impl CheckForm {
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::References => "references",
            Self::Query => "query",
        }
    }
}

/// One rule of the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRule {
    pub kind: RuleKind,
    /// The rule's name, which no other rule of its module has: a declared check's, else
    /// `SOURCE.ITEM` or `SOURCE.FIELD.WORD[.NAME]`, and `.N` after the N-th alias of one name in
    /// a field's chain.
    pub name: String,
    /// The relation whose rows the rule constrains: a source, or a check's FROM input.
    pub subject: String,
    /// The fields the rule reads where it names them: a key's, a field's, the child fields of a
    /// coverage.
    pub fields: Vec<String>,
    /// A declared check's form; `None` for a derived rule.
    pub form: Option<CheckForm>,
    /// What a check of the form `references` states.
    pub coverage: Option<Coverage>,
    /// The declaration the rule comes from.
    pub declaration: NodeId,
}

/// The canonical coverage: each row of the subject has a match in `parent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage {
    /// The relationship by which each row of the subject has a match, as the check names it.
    pub relationship: String,
    /// The relation whose rows match.
    pub parent: String,
    /// The equalities of the relationship in order, each a child field and a parent field.
    pub fields: Vec<(String, String)>,
    /// The child fields whose None the condition allows, in the order it tests them.
    pub guarded: Vec<String>,
    /// Whether the shape of `parent` declares a `unique(...)` over some of these fields of it, as
    /// [`data_rules`] finds: then a row has at most one match. It chooses between two right texts.
    pub keyed: bool,
}

/// The name of the rule that `field` of `source` is never None.
#[must_use]
pub fn not_null_name(source: &str, field: &str) -> String {
    format!("{source}.{field}.not_null")
}

/// The name of the rule of `key`, a `unique(...)` of the shape of `source`.
#[must_use]
pub fn unique_name(source: &str, key: &str) -> String {
    format!("{source}.{key}")
}

/// The rule catalog of an analysed file: for each source in declaration order, its fields' rules
/// in field order (not None, each alias's ensure from the field's own alias down, the enum, the
/// contract's domain), then its shape's keys and checks in item order; then the declared checks of
/// `parsed` in source order. `script` and `facts` are the analysis's; `parsed` is the script as
/// parsed.
#[must_use]
pub fn data_rules(
    ast: &Ast,
    script: Id<Script>,
    facts: &dyn RuleFacts,
    parsed: Id<Script>,
) -> Vec<DataRule> {
    let mut rules = Vec::new();
    for definition in &ast.get(script).definitions {
        let Definition::SourceDef(source) = *definition else {
            continue;
        };
        // `check` holds the literals of a VALUES body to their types.
        let stored = !is_values(ast, source);
        let Some(shape) = facts.shape(ast, source).filter(|_| stored) else {
            continue;
        };
        let subject = ast.get(source).name.clone();
        let rule = |kind, name: String, fields: Vec<String>, declaration| DataRule {
            kind,
            name,
            subject: subject.clone(),
            fields,
            form: None,
            coverage: None,
            declaration,
        };
        for field in ast.get(shape).fields() {
            let field_node = ast.get(field);
            let name = &field_node.name;
            let type_expr = field_node.type_expr;
            if ast.get(type_expr).nullability != Nullability::Nullable
                && facts.non_null(ast, source, field)
            {
                rules.push(rule(
                    RuleKind::NotNull,
                    not_null_name(&subject, name),
                    vec![name.clone()],
                    field.raw(),
                ));
            }
            let mut seen = HashSet::new();
            let mut aliases: HashMap<&str, usize> = HashMap::new();
            let mut at = type_expr;
            while seen.insert(at) {
                match facts.named_type(ast, at) {
                    Some(NamedType::Alias(definition)) => {
                        let alias = ast.get(definition);
                        let named = aliases.entry(&alias.name).or_default();
                        *named += 1;
                        if !alias.ensures.is_empty() {
                            let mut rule_name = format!("{subject}.{name}.type.{}", alias.name);
                            // An alias of another module may have the name of one before it, with
                            // or without an `ensure`.
                            if *named > 1 {
                                rule_name += &format!(".{named}");
                            }
                            rules.push(rule(
                                RuleKind::TypeEnsure,
                                rule_name,
                                vec![name.clone()],
                                definition.raw(),
                            ));
                        }
                        at = alias.base;
                    }
                    Some(NamedType::Enum(definition)) => {
                        rules.push(rule(
                            RuleKind::Enum,
                            format!("{subject}.{name}.enum.{}", ast.get(definition).name),
                            vec![name.clone()],
                            definition.raw(),
                        ));
                        break;
                    }
                    None => break,
                }
            }
            if facts.has_domain(ast, source, name) {
                rules.push(rule(
                    RuleKind::Domain,
                    format!("{subject}.{name}.domain"),
                    vec![name.clone()],
                    field.raw(),
                ));
            }
        }
        for item in &ast.get(shape).items {
            match *item {
                ShapeItem::UniqueDef(key) => {
                    let key_node = ast.get(key);
                    rules.push(rule(
                        RuleKind::Unique,
                        unique_name(&subject, &key_node.name),
                        key_node.field_names.clone(),
                        key.raw(),
                    ));
                }
                ShapeItem::CheckDef(check) => rules.push(rule(
                    RuleKind::ShapeCheck,
                    format!("{subject}.{}", ast.get(check).name),
                    Vec::new(),
                    check.raw(),
                )),
                ShapeItem::FieldDef(_) | ShapeItem::IndexDef(_) => {}
            }
        }
    }
    for check in checks(ast, parsed) {
        let mut coverage = coverage(ast, &|name| facts.relationship(ast, name), check);
        if let Some(states) = &mut coverage {
            let parent = facts.source_of(&states.parent);
            let shape = parent.and_then(|parent| facts.shape(ast, parent));
            let keys = shape.map_or_else(Vec::new, |shape| ast.get(shape).uniques());
            let equal = |name: &String| states.fields.iter().any(|(_, of)| of == name);
            states.keyed = (keys.into_iter()).any(|key| ast.get(key).field_names.iter().all(equal));
        }
        let node = ast.get(check);
        let body = ast.get(node.body);
        let subject = match body.from_clause {
            SelectFrom::FromClause(id) => named_relation(ast, body, &ast.get(id).source_name),
            SelectFrom::TableFunctionFromClause(id) => ast.get(id).binding_name.clone(),
        };
        rules.push(DataRule {
            kind: RuleKind::Check,
            name: node.name.clone(),
            subject,
            fields: (coverage.iter())
                .flat_map(|coverage| coverage.fields.iter().map(|(child, _)| child.clone()))
                .collect(),
            form: Some(match coverage {
                Some(_) => CheckForm::References,
                None => CheckForm::Query,
            }),
            coverage,
            declaration: check.raw(),
        });
    }
    rules
}

/// What a check of the coverage form states, `None` for any other check: a body that is `from S`
/// alone, and a condition `any(R(S, p) for p in P)`, or that `any` after `S.f is None or ...`
/// over child fields of R, with R a relationship of the module whose body equates fields of its
/// first parameter, the child, with fields of its second (Q16a (6)). `relationship` finds the one
/// that the module declares or imports by a name.
pub fn coverage(
    ast: &Ast,
    relationship: &dyn Fn(&str) -> Option<Id<RelationshipTemplate>>,
    check: Id<CheckRuleDef>,
) -> Option<Coverage> {
    let node = ast.get(check);
    let body = ast.get(node.body);
    let SelectFrom::FromClause(from) = body.from_clause else {
        return None;
    };
    let alone = body.where_clause.is_none()
        && body.group_by_clause.is_none()
        && body.select_items.is_empty()
        && body.satisfying_clause.is_none()
        && body.let_clause.is_none()
        && body.named_windows.is_empty()
        && body.join_clauses.is_empty()
        && body.naming_declarations.is_empty()
        && body.join_filters.is_empty();
    if !alone {
        return None;
    }
    let from = ast.get(from);
    let subject = from.binding_name.as_deref().unwrap_or(&from.source_name);
    // `a or b or c` is ((a or b) or c): the terms in order.
    let mut terms = Vec::new();
    let mut at = node.ensure;
    while let Expr::BinaryExpr(id) = at {
        let or = ast.get(id);
        if or.operator != "or" {
            break;
        }
        terms.push(or.right);
        at = or.left;
    }
    terms.push(at);
    terms.reverse();
    let (&last, guards) = terms.split_last()?;
    let Expr::AnyExpr(any) = last else {
        return None;
    };
    let any = ast.get(any);
    let Expr::CallExpr(call) = any.predicate else {
        return None;
    };
    let call = ast.get(call);
    let NameOrDotted::NameExpr(callee) = call.callee else {
        return None;
    };
    let reads = |expression: &Expr, name: &str| matches!(expression, Expr::NameExpr(id) if ast.get(*id).name == name);
    let [child, parent] = call.arguments.as_slice() else {
        return None;
    };
    if !call.aggregate_order_by.is_empty()
        || !reads(child, subject)
        || !reads(parent, &any.binding_name)
    {
        return None;
    }
    let called = &ast.get(callee).name;
    let template = ast.get(relationship(called)?);
    let [child_parameter, parent_parameter] = template.parameters.as_slice() else {
        return None;
    };
    let (child_parameter, parent_parameter) = (
        &ast.get(*child_parameter).name,
        &ast.get(*parent_parameter).name,
    );
    let fields = correspondence(ast, template.body, child_parameter, parent_parameter)?;
    let mut guarded: Vec<String> = Vec::new();
    for guard in guards {
        let Expr::IsNullExpr(test) = *guard else {
            return None;
        };
        let test = ast.get(test);
        let field = match test.value {
            Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
                [owner, field] if owner == subject => field.clone(),
                _ => return None,
            },
            Expr::NameExpr(id) => ast.get(id).name.clone(),
            _ => return None,
        };
        if test.negated
            || guarded.contains(&field)
            || !fields.iter().any(|(child, _)| *child == field)
        {
            return None;
        }
        guarded.push(field);
    }
    Some(Coverage {
        relationship: called.clone(),
        parent: any.relation_name.clone(),
        fields,
        guarded,
        keyed: false,
    })
}

/// A check that each row of a source has a match in another one: both by their names, and the
/// fields that are equal, those of the first with those of the second.
pub type Reference = (String, String, Vec<(String, String)>);

/// What the checks of `script` in the coverage form state, as [`coverage`] finds it.
#[must_use]
pub fn references(
    ast: &Ast,
    script: Id<Script>,
    relationship: &dyn Fn(&str) -> Option<Id<RelationshipTemplate>>,
) -> Vec<Reference> {
    let checks = checks(ast, script).into_iter();
    checks
        .filter_map(|check| {
            let states = coverage(ast, relationship, check)?;
            let SelectFrom::FromClause(from) = ast.get(ast.get(check).body).from_clause else {
                return None;
            };
            let subject = ast.get(from).source_name.clone();
            Some((subject, states.parent, states.fields))
        })
        .collect()
}

/// The child and parent fields of a relationship body that is a conjunction of equalities, each
/// between a field of `child` and a field of `parent`, in order; `None` for any other body.
fn correspondence(
    ast: &Ast,
    body: Expr,
    child: &str,
    parent: &str,
) -> Option<Vec<(String, String)>> {
    let mut pending = vec![body];
    let mut fields = Vec::new();
    while let Some(expression) = pending.pop() {
        match expression {
            Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                let and = ast.get(id);
                pending.push(and.right);
                pending.push(and.left);
            }
            Expr::ComparisonExpr(id) if ast.get(id).operator == "==" => {
                let equal = ast.get(id);
                let field_of = |side: Expr| match side {
                    Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
                        [owner, field] => Some((owner.clone(), field.clone())),
                        _ => None,
                    },
                    _ => None,
                };
                let (left, right) = (field_of(equal.left)?, field_of(equal.right)?);
                fields.push(if left.0 == child && right.0 == parent {
                    (left.1, right.1)
                } else if right.0 == child && left.0 == parent {
                    (right.1, left.1)
                } else {
                    return None;
                });
            }
            _ => return None,
        }
    }
    Some(fields)
}

/// The queries of a rule's violating rows, in a script that [`violation_queries`] writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violations {
    /// The query whose rows violate the rule.
    pub rows: String,
    /// The query of the rule's body, whose groups or rows `rows` filters, if it is another
    /// ([`violation_queries`]).
    pub body: Option<String>,
    /// The query of the number of `rows`, in its one output `violations`, if it was asked for.
    pub count: Option<String>,
}

/// A script that holds the queries of the rows that violate some rules.
#[derive(Debug, Clone)]
pub struct ViolationQueries {
    /// The script without its checks, then the queries.
    pub script: Id<Script>,
    /// For each rule taken its queries; `None` for a rule that each target writes as a fixed shape:
    /// `not_null`, `unique`, `enum`, `domain`, and the coverage of a source by a source whose
    /// fields have the types of the child's.
    pub queries: Vec<Option<Violations>>,
    /// The refusals of each type among all of `rules` whose `ensure` reads more than its value.
    pub diagnostics: Diags,
}

/// The queries of the rows that violate `rules`, a selection of the catalog of `parsed` and
/// `facts` ([`data_rules`]): the rows, or groups, of a rule's body where its condition is false
/// or None, `not coalesce(CONDITION, False)`. A shape's `check(...)` and a type's `ensure`, the
/// latter as `FIELD is None or ENSURE`, hold the rows of their source. A violating row has the
/// outputs of the body's `select`, or without one the fields of its inputs
/// ([`input_outputs`]), or its group keys and the aggregates its condition reads.
///
/// With `staged`, a condition on rows is an output of one query and the test of another, which
/// more targets write than the test in a query's own `where`, after a JOIN above all. A lone
/// `any(...)` over an input without a JOIN needs none. A body that groups, or that selects a window
/// output which the condition does not read, has the two queries in any case, and so has one whose
/// condition holds a `max(a, b)` or a `min(a, b)`. With `counted`, each rule has the query of its count
/// too.
///
/// A query holds each field of its source, so the queries of a file grow with its rules times its
/// fields: the rules are taken in order until the queries hold more than `nodes` nodes, and at
/// least one is. The caller asks again for the rest, in another copy of the arena.
#[must_use]
pub fn violation_queries(
    ast: &mut Ast,
    parsed: Id<Script>,
    facts: &dyn RuleFacts,
    rules: &[DataRule],
    nodes: usize,
    staged: bool,
    counted: bool,
) -> ViolationQueries {
    let full = ast.len().saturating_add(nodes);
    let script = without_checks(ast, parsed);
    let mut copy = ast.get(script).clone();
    let constants: HashSet<String> = copy
        .constants
        .iter()
        .map(|&constant| ast.get(constant).name.clone())
        .collect();
    let mut aliases = HashSet::new();
    let diagnostics = rules
        .iter()
        .filter(|rule| rule.kind == RuleKind::TypeEnsure && aliases.insert(rule.declaration))
        .filter_map(|rule| ast.cast::<TypeDef>(rule.declaration))
        .flat_map(|alias| outside_reads(ast, alias, &constants))
        .collect();
    let models = facts.models(ast);
    let reached = |relation: &str, parts: &[String]| {
        let (models, module) = models.as_ref()?;
        models.reached(*module, relation, parts)
    };
    let mut copies = 0;
    let mut queries = Vec::new();
    for rule in rules {
        let check = match rule.kind {
            RuleKind::NotNull | RuleKind::Unique | RuleKind::Enum | RuleKind::Domain => None,
            RuleKind::Check if covers_a_source(ast, facts, rule) => None,
            RuleKind::Check => ast
                .cast::<CheckRuleDef>(rule.declaration)
                .map(|id| ast.get(id).clone()),
            RuleKind::ShapeCheck => ast.cast::<CheckDef>(rule.declaration).map(|item| {
                let fields: HashSet<String> = facts.fields(&rule.subject).into_iter().collect();
                let expression = ast.get(item).expression;
                let field = |name: &str| fields.contains(name).then(|| name.to_owned());
                let ensure = over_a_row(ast, expression, &rule.subject, &field, &mut copies);
                rows_check(ast, rule, ensure)
            }),
            RuleKind::TypeEnsure => ast.cast::<TypeDef>(rule.declaration).and_then(|alias| {
                let ensure = type_condition(ast, alias, rule, &mut copies)?;
                Some(rows_check(ast, rule, ensure))
            }),
        };
        queries.push(check.map(|check| {
            let (definitions, violations) =
                violating_rows(ast, facts, &reached, &check, staged, counted, &mut copies);
            copy.definitions.extend(definitions);
            violations
        }));
        if ast.len() > full {
            break;
        }
    }
    ViolationQueries {
        script: ast.push(copy),
        queries,
        diagnostics,
    }
}

/// The query `name` of the rows of `source`, whose outputs are its `fields`, for the rule at
/// `span`.
pub fn row_query(
    ast: &mut Ast,
    name: String,
    source: &str,
    fields: &[String],
    span: &Span,
) -> Definition {
    let mut next = after(span);
    let mut body = from_alone(ast, span, source);
    for field in fields {
        let expression = Expr::DottedNameExpr(ast.push(DottedNameExpr {
            span: next(),
            parts: vec![source.to_owned(), field.clone()],
        }));
        body.select_items.push(ast.push(SelectItem {
            span: next(),
            alias: Some(field.clone()),
            expression,
        }));
    }
    relation(ast, span, name, body)
}

/// The query `name` of the rows of `source` with the one output `value`, for the member of a model at
/// `span`.
pub fn value_query(
    ast: &mut Ast,
    name: String,
    source: &str,
    value: Expr,
    span: &Span,
) -> Definition {
    values_query(ast, name, source, vec![("value".to_owned(), value)], span)
}

/// Select model expressions as named outputs of a private query.
pub fn values_query(
    ast: &mut Ast,
    name: String,
    source: &str,
    values: Vec<(String, Expr)>,
    span: &Span,
) -> Definition {
    let mut body = from_alone(ast, span, source);
    for (alias, expression) in values {
        body.select_items.push(ast.push(SelectItem {
            span: span.clone(),
            alias: Some(alias),
            expression,
        }));
    }
    relation(ast, span, name, body)
}

/// The relation that a FROM or JOIN of `name` reads in `body`, where `let buyer = customers` names
/// a relation, which another `let` may name again.
fn named_relation(ast: &Ast, body: &SelectBody, name: &str) -> String {
    let named: HashMap<&str, &str> = body
        .naming_declarations
        .iter()
        .filter_map(|&declaration| {
            let declaration = ast.get(declaration);
            match declaration.expression {
                Expr::NameExpr(id) => Some((declaration.name.as_str(), ast.get(id).name.as_str())),
                _ => None,
            }
        })
        .collect();
    let mut relation = name;
    for _ in &named {
        match named.get(relation) {
            Some(read) => relation = read,
            None => break,
        }
    }
    relation.to_owned()
}

/// Whether `rule` is the coverage of a source by a source whose fields have the child's types.
fn covers_a_source(ast: &Ast, facts: &dyn RuleFacts, rule: &DataRule) -> bool {
    rule.coverage.as_ref().is_some_and(|coverage| {
        coverage.fields.iter().all(|(child, parent)| {
            facts.same_type(ast, (&rule.subject, child), (&coverage.parent, parent))
        })
    })
}

/// A copy of `expression`, which holds no `any(...)`, over a row of `source`: each name that
/// `field` maps reads that field.
fn over_a_row(
    ast: &mut Ast,
    expression: Expr,
    source: &str,
    field: &dyn Fn(&str) -> Option<String>,
    copies: &mut u32,
) -> Expr {
    let copied = copy(ast, expression, copies);
    replace(ast, copied, &mut |ast, node| {
        let read = ast.get(ast.cast::<NameExpr>(node)?).clone();
        let field = field(&read.name)?;
        Some(
            ast.push(DottedNameExpr {
                span: read.span,
                parts: vec![source.to_owned(), field],
            })
            .raw(),
        )
    })
}

/// `FIELD is None or ENSURE and ...`, the `ensure` clauses of `alias` over the field of `rule`.
fn type_condition(
    ast: &mut Ast,
    alias: Id<TypeDef>,
    rule: &DataRule,
    copies: &mut u32,
) -> Option<Expr> {
    let field = rule.fields.first()?;
    let read = |name: &str| (name == SELF).then(|| field.clone());
    let mut condition: Option<Expr> = None;
    for clause in ast.get(alias).ensures.clone() {
        let ensure = over_a_row(
            ast,
            ast.get(clause).expression,
            &rule.subject,
            &read,
            copies,
        );
        let at = crate::py::span(ast, ensure.raw()).clone();
        condition = Some(match condition {
            Some(before) => and(ast, before, ensure, &at),
            None => ensure,
        });
    }
    let condition = condition?;
    let span = crate::py::span(ast, condition.raw()).clone();
    let value = Expr::DottedNameExpr(ast.push(DottedNameExpr {
        span: span.clone(),
        parts: vec![rule.subject.clone(), field.clone()],
    }));
    let absent = Expr::IsNullExpr(ast.push(IsNullExpr {
        span: span.clone(),
        value,
        negated: false,
    }));
    Some(Expr::BinaryExpr(ast.push(BinaryExpr {
        span,
        left: absent,
        operator: "or".to_owned(),
        right: condition,
    })))
}

/// The refusals of the names in the `ensure` clauses of `alias` that are neither its value nor a
/// constant: over a row of a source such a name could read another field.
fn outside_reads(ast: &Ast, alias: Id<TypeDef>, constants: &HashSet<String>) -> Diags {
    let alias = ast.get(alias);
    let mut refusals = Vec::new();
    for &clause in &alias.ensures {
        let ensure = ast.get(clause).expression;
        for node in _tree_nodes(ast, ensure.raw()) {
            let name = match Expr::of(ast, node) {
                Some(Expr::NameExpr(id)) => {
                    let name = &ast.get(id).name;
                    if name == SELF || constants.contains(name) {
                        continue;
                    }
                    name.clone()
                }
                Some(Expr::DottedNameExpr(id)) => ast.get(id).parts.join("."),
                _ => continue,
            };
            refusals.push(Arc::new(crate::py::diagnostic(
                crate::py::span(ast, node),
                UNKNOWN_FIELD,
                Severity::Error,
                format!(
                    "Unknown field: {name}; the `ensure` of type {} reads only `self` and \
                     constants",
                    alias.name
                ),
                None,
            )));
        }
    }
    refusals
}

/// A derived rule as the check it states, `from SOURCE` and `ensure CONDITION`, whose FROM stands
/// before its condition.
fn rows_check(ast: &mut Ast, rule: &DataRule, ensure: Expr) -> CheckRuleDef {
    let span = crate::py::span(ast, ensure.raw()).clone();
    let body = from_alone(ast, &span, &rule.subject);
    let body = ast.push(body);
    CheckRuleDef {
        span,
        name: rule.name.clone(),
        body,
        ensure,
    }
}

/// The body `from SOURCE` of a query at `span`, whose FROM stands at its start.
pub(crate) fn from_alone(ast: &mut Ast, span: &Span, source: &str) -> SelectBody {
    let from_clause = ast.push(FromClause {
        span: Span {
            occurrence: span.occurrence,
            ..point(span, 0)
        },
        source_name: source.to_owned(),
        binding_name: None,
    });
    SelectBody {
        span: span.clone(),
        from_clause: SelectFrom::FromClause(from_clause),
        where_clause: None,
        group_by_clause: None,
        select_items: Vec::new(),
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
    }
}

/// The queries of the rows of `check` where its condition is false or None.
fn violating_rows(
    ast: &mut Ast,
    facts: &dyn RuleFacts,
    reached: ModelNames<'_>,
    check: &CheckRuleDef,
    staged: bool,
    counted: bool,
    copies: &mut u32,
) -> (Vec<Definition>, Violations) {
    let mut body = ast.get(check.body).clone();
    let ensure = crate::py::span(ast, check.ensure.raw()).clone();
    let mut site = CheckSite::new(check, &ensure);
    let mut next = after(&ensure);
    let rows = body_query(&check.name);
    let selected = !body.select_items.is_empty();
    // An output with no name, which only a body that does not group may have, has one here, which
    // the count of the rows needs.
    for (position, item) in body.select_items.iter_mut().enumerate() {
        let mut node = ast.get(*item).clone();
        if output_name(ast, &node).is_none() {
            node.alias = Some(unnamed(position));
            *item = ast.push(node);
        }
    }
    let windows =
        (body.select_items.iter()).any(|&item| holds_window(ast, ast.get(item).expression));
    let (outputs, condition) = if groups(ast, &body, check.ensure, reached, &mut site) {
        if !selected {
            body.select_items = key_outputs(ast, &body, copies);
        }
        let mut outputs = output_names(ast, &body);
        let condition = grouped_condition(
            ast,
            check,
            &mut body,
            reached,
            &mut next,
            copies,
            &mut site,
            &mut Vec::new(),
        );
        if !selected {
            let values = site.groups.iter().flat_map(|groups| &groups.aggregates);
            outputs.extend((1..=values.count()).map(|value| format!("{VALUE} {value}")));
        }
        (outputs, condition)
    } else {
        let (condition, _) = ungrouped_reads(ast, check, &mut body, copies, &mut site);
        let stands = matches!(condition, Expr::AnyExpr(_)) && body.join_clauses.is_empty();
        // A WHERE would take rows from the windows, whose values the violating rows show: the body
        // selects the condition beside them.
        // So it does with a pair. In a WHERE SQLite would compute its values for each row of the table first,
        // also for one that the body's own WHERE or an `or` of the condition leaves out.
        let pair = |call| is_semantic_aggregate_call(ast, call) && !aggregates_rows(ast, call);
        let staged = staged || expressions_below(ast, condition).any(pair);
        if site.window.is_none() && (windows || staged && !stands) {
            if !selected {
                body.select_items = input_outputs(ast, facts, &body, &mut next);
            }
            let outputs = output_names(ast, &body);
            select_test(ast, &mut body, &ensure, condition);
            let read = ast.push(NameExpr {
                span: next(),
                name: TEST.to_owned(),
            });
            (outputs, Expr::NameExpr(read))
        } else {
            let test = violated(ast, condition, &mut next);
            if site.window.is_some() {
                body.qualify_clause = Some(ast.push(QualifyClause {
                    span: ensure,
                    expression: test,
                }));
            } else {
                let expression = match body.where_clause {
                    Some(clause) => and(ast, ast.get(clause).expression, test, &next()),
                    None => test,
                };
                body.where_clause = Some(ast.push(WhereClause {
                    span: around(ast, &ensure, expression),
                    expression,
                }));
            }
            if !selected {
                body.select_items = input_outputs(ast, facts, &body, &mut next);
            }
            return with_count(ast, check, rows, body, counted);
        }
    };
    let test = violated(ast, condition, &mut next);
    let select = outputs
        .into_iter()
        .map(|name| {
            let span = next();
            let expression = Expr::NameExpr(ast.push(NameExpr {
                span: span.clone(),
                name: name.clone(),
            }));
            ast.push(SelectItem {
                span,
                alias: Some(name),
                expression,
            })
        })
        .collect();
    let filter = filter_body(ast, check, test, select);
    let name = format!("{rows} ensure");
    let (mut queries, violations) = with_count(ast, check, name, filter, counted);
    queries.insert(0, relation(ast, &check.span, rows.clone(), body));
    let body = Some(rows);
    (queries, Violations { body, ..violations })
}

/// Adds the condition of the check at `ensure` to the outputs of its `body`.
fn select_test(ast: &mut Ast, body: &mut SelectBody, ensure: &Span, condition: Expr) {
    let span = around(ast, ensure, condition);
    body.select_items.push(ast.push(SelectItem {
        span,
        alias: Some(TEST.to_owned()),
        expression: condition,
    }));
}

/// `ensure` widened to hold each `any()` of `expression`, as a clause that the parser reads holds
/// its own: the condition may read one that stands in the body's `where` or `select`.
fn around(ast: &Ast, ensure: &Span, expression: Expr) -> Span {
    let mut span = ensure.clone();
    for node in _tree_nodes(ast, expression.raw()) {
        if let Some(Expr::AnyExpr(any)) = Expr::of(ast, node) {
            let part = &ast.get(any).span;
            (span.line, span.column) = (span.line, span.column).min((part.line, part.column));
            let end = (span.end_line, span.end_column).max((part.end_line, part.end_column));
            (span.end_line, span.end_column) = end;
        }
    }
    span
}

/// The query `rows` of `body` for `check`, and with `counted` the query of the number of its rows,
/// in one output `violations`. The count reads the query `rows`: the analysis refuses an aggregate
/// over some inputs that `body` may select from, such as a set operation or `values`.
fn with_count(
    ast: &mut Ast,
    check: &CheckRuleDef,
    rows: String,
    body: SelectBody,
    counted: bool,
) -> (Vec<Definition>, Violations) {
    let mut queries = vec![relation(ast, &check.span, rows.clone(), body)];
    let count = counted.then(|| {
        let mut next = after(&check.span);
        let callee = ast.push(NameExpr {
            span: next(),
            name: "count".to_owned(),
        });
        let count = Expr::CallExpr(ast.push(CallExpr {
            span: next(),
            callee: NameOrDotted::NameExpr(callee),
            arguments: Vec::new(),
            aggregate_order_by: Vec::new(),
            by: None,
        }));
        let output = ast.push(SelectItem {
            span: next(),
            alias: Some("violations".to_owned()),
            expression: count,
        });
        let mut body = from_alone(ast, &check.span, &rows);
        body.select_items = vec![output];
        let name = format!("{rows} count");
        queries.push(relation(ast, &check.span, name.clone(), body));
        name
    });
    let body = None;
    (queries, Violations { rows, body, count })
}

/// The names of the outputs that `body` selects.
fn output_names(ast: &Ast, body: &SelectBody) -> Vec<String> {
    body.select_items
        .iter()
        .filter_map(|&item| output_name(ast, ast.get(item)))
        .collect()
}

/// `not coalesce(CONDITION, False)`: whether the condition is false or None. No `def` takes the
/// name of a built-in function. An `any(...)` is never None, and a database plans it as an
/// anti-join only where it stands alone after the `not`.
fn violated(ast: &mut Ast, condition: Expr, next: &mut dyn FnMut() -> Span) -> Expr {
    if matches!(condition, Expr::AnyExpr(_)) {
        return Expr::UnaryExpr(ast.push(UnaryExpr {
            span: next(),
            operator: "not".to_owned(),
            operand: condition,
        }));
    }
    let callee = ast.push(NameExpr {
        span: next(),
        name: "coalesce".to_owned(),
    });
    let otherwise = Expr::LiteralExpr(ast.push(LiteralExpr {
        span: next(),
        value: LiteralValue::Bool(false),
    }));
    let operand = Expr::CallExpr(ast.push(CallExpr {
        span: next(),
        callee: NameOrDotted::NameExpr(callee),
        arguments: vec![condition, otherwise],
        aggregate_order_by: Vec::new(),
        by: None,
    }));
    Expr::UnaryExpr(ast.push(UnaryExpr {
        span: next(),
        operator: "not".to_owned(),
        operand,
    }))
}

/// The outputs of an ungrouped body with no `select`: each field of each input that its condition
/// reads, named as the field, or `INPUT.FIELD` where two of these fields have one name in any
/// case; a nested relation field is none, and neither is a field of an input whose fields the
/// analysis does not know. With no output at all, the constant `ensure value`.
fn input_outputs(
    ast: &mut Ast,
    facts: &dyn RuleFacts,
    body: &SelectBody,
    next: &mut dyn FnMut() -> Span,
) -> Vec<Id<SelectItem>> {
    let mut inputs = Vec::new();
    if let SelectFrom::FromClause(id) = body.from_clause {
        inputs.push((from_binding(ast, body), ast.get(id).source_name.clone()));
    }
    for &join in &body.join_clauses {
        let join = ast.get(join);
        inputs.push((
            join.target_binding_name.clone(),
            join.target_relation_name.clone(),
        ));
    }
    let mut fields: Vec<(String, String)> = Vec::new();
    for (binding, relation) in inputs {
        let row = facts.fields(&named_relation(ast, body, &relation));
        fields.extend(row.into_iter().map(|field| (binding.clone(), field)));
    }
    let mut names: HashMap<String, usize> = HashMap::new();
    for (_, field) in &fields {
        *names.entry(field.to_lowercase()).or_default() += 1;
    }
    if fields.is_empty() {
        return vec![marker(ast, next())];
    }
    fields
        .into_iter()
        .enumerate()
        .map(|(position, (binding, field))| {
            let span = next();
            let alone = names.get(&field.to_lowercase()) == Some(&1);
            let alias = if alone {
                field.clone()
            } else {
                qualified_name(format!("{binding}.{field}"), position)
            };
            let expression = Expr::DottedNameExpr(ast.push(DottedNameExpr {
                span: span.clone(),
                parts: vec![binding, field],
            }));
            ast.push(SelectItem {
                span,
                alias: Some(alias),
                expression,
            })
        })
        .collect()
}

/// The name `INPUT.FIELD` of the output at `position`, or `output N` where a target would not keep
/// all of it: each part may be as long as a name can be.
fn qualified_name(name: String, position: usize) -> String {
    if name.len() > OUTPUT_NAME_BYTES {
        return unnamed(position);
    }
    name
}

/// The name of the output at `position`, which the check does not name.
fn unnamed(position: usize) -> String {
    format!("output {}", position + 1)
}

/// The outputs of a grouped body with no `select`: its group keys, each named as the field it
/// reads, or as written where two keys read fields of one name in any case ([`qualified_name`]) or
/// a condition does not read the key by that name ([`keys_read`]).
/// A key written as a name alone keeps it, as `select k` does: a `let` refuses an output that
/// takes its name for another value (PIE-S2329).
fn key_outputs(ast: &mut Ast, body: &SelectBody, copies: &mut u32) -> Vec<Id<SelectItem>> {
    let keys = group_keys(ast, body);
    let last = |key: &GroupKey| key.name().last().map(|name| name.to_lowercase());
    (keys.iter().enumerate())
        .map(|(position, key)| {
            let alone = keys.iter().filter(|other| last(other) == last(key)).count() == 1;
            let parts = key.name();
            let alias = match parts {
                [_] => None,
                [.., name]
                    if alone
                        && !keys_read(ast, body, &keys, std::slice::from_ref(name)).is_empty() =>
                {
                    Some(name.clone())
                }
                _ => Some(qualified_name(parts.join("."), position)),
            };
            let expression = copy(ast, key.written, copies);
            let span = crate::py::span(ast, expression.raw()).clone();
            ast.push(SelectItem {
                span,
                alias,
                expression,
            })
        })
        .collect()
}
