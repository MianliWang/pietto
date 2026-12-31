//! Writes a query that reads `total(e)` or `total(e, by k)` as the longer queries an author would
//! write: its groups, one relation for each set of `by` keys over the same rows, and a query that
//! joins them. It runs on names and `def` calls already resolved, before members are written out
//! and before the splits of measures and windows, so that each of the three is a plain query for them:
//! a total has the plan that its aggregates have in a query of its own, never a sum of groups.
//!
//! A value goes whole to the relation that all of it is read from, so that a `round` stays beside
//! the quotient that it rounds. When a round or a guard spans relations, its scalar operations
//! must stay together above the join. Only their aggregate and key inputs become columns.
use std::cell::RefCell;

use pyvalue::PyInt;

use pietto_ast::ast_nodes::{
    AstNode, AuthoredJoinKind, ComparisonExpr, ConditionalExpr, GroupByClause, GroupByItem,
    JoinClause, JoinOnClause, LiteralExpr, LiteralValue,
};

use super::*;
use crate::semantic::aggregates::{
    child_expressions, invalid_context_message, mixed_projection_diagnostic,
    nested_aggregate_diagnostic,
};
use crate::semantic::decimal_quotients::{self, Core, Part};
use crate::semantic::decimal_types::{self, DecimalType};
use crate::semantic::expressions::_decimal_part;
use crate::semantic::generators::is_argument_let;
use crate::semantic::grouping_sets::{written_name, written_sets};
use crate::semantic::known_values::{Kind, Known, known_through, round_spec, written};
use crate::semantic::models::{MEASURE_FUNCTION_NAMES, NESTED_TOTAL};
use crate::semantic::window_analysis::{_NO_GROUP_HIDDEN_WINDOW, _unsupported_computation};

/// What the caller knows of the names of a query with totals, each as the query writes it.
#[derive(Default)]
pub struct TotalNames {
    /// Those that read a measure.
    pub measures: HashSet<String>,
    /// The way from an input to what a name reads: two spellings of one field have one.
    pub ways: HashMap<String, String>,
    /// What the names are, as far as the texts of the declarations say.
    pub known: HashMap<String, Known>,
    /// Measures containing a fraction. Their aggregate inputs must still be
    /// read through the model, with the plan and paths of that measure.
    pub fractions: HashMap<String, Expr>,
    /// The operands of quotients and averages in the expanded measures.
    pub member_kinds: HashMap<Expr, Kind>,
}

pub struct TotalRules<'a> {
    pub stages: &'a StageRules<'a>,
    pub names: &'a TotalNames,
}

/// A query with totals, over the relations that compute them.
pub struct Totalled {
    /// Each private relation, before those that read it.
    pub below: Vec<(String, Id<SelectBody>)>,
    /// The query, now over them, and its inputs.
    pub owner: NodeId,
    pub inputs: Vec<StageInput>,
    /// Each JOIN and each `any(...)` of the query beside its copy in a private relation: the
    /// records of where a test reads another relation need one for each.
    pub copies: Vec<(NodeId, NodeId)>,
    pub totals: QueryTotals,
}

/// What computes a query with totals.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QueryTotals {
    /// The table or query, or the relation `let`, which is `local`, once the caller has said it.
    pub name: String,
    pub local: bool,
    pub span: Span,
    /// The relation of its groups, then each of its totals, with the names of the keys of each.
    /// Empty when only unused window declarations have totals to check.
    pub relations: Vec<(String, Vec<String>)>,
    /// First use of each total, in the order of the joins (excluding the groups).
    pub total_sites: Vec<Place>,
    /// Whether the first computes more than the groups.
    pub aggregates: bool,
    pub reads: Vec<TotalRead>,
    /// Errors of the original scope. The rewritten relations still need checking.
    pub errors: Vec<Arc<Diagnostic>>,
    /// The place of each name of which another stands in the relations, and that one: two reads of one
    /// value have one column.
    pub shared: Vec<(Place, Span)>,
}

impl QueryTotals {
    /// A malformed call already has its own error before the scope of the
    /// hidden window is checked. Other errors in the query are independent.
    pub fn diagnostics<'a>(
        &'a self,
        reported: &'a [Arc<Diagnostic>],
    ) -> impl Iterator<Item = Arc<Diagnostic>> + 'a {
        self.errors
            .iter()
            .filter(move |error| {
                let at = &error.location;
                match error.code.as_str() {
                    "PIE-S2103" => !reported
                        .iter()
                        .any(|known| known.severity == Severity::Error && known.location == *at),
                    // A field alongside a window can cause the same mixed
                    // projection error at the private aggregate already.
                    "PIE-S2312" => !reported.iter().any(|known| {
                        let other = &known.location;
                        known.code == error.code
                            && other.path == at.path
                            && other.line == at.line
                            && other.column == at.column
                    }),
                    // A read that stays in a private relation can still
                    // report the same ambiguity in the normal member pass.
                    _ => !reported.contains(error),
                }
            })
            .cloned()
    }
}

/// The line and the column of a name.
pub type Place = (u32, u32);

/// One read of a measure, in the order of the query.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TotalRead {
    /// The output that it is part of; `None` in `having`.
    pub output: Option<String>,
    /// As the query writes it.
    pub text: String,
    /// Source use, then the position within a referenced output.
    pub site: (Place, Place),
    /// The way to it from an input, in the relation at `relation` of [`QueryTotals::relations`].
    pub way: String,
    pub relation: usize,
    /// Each use in a selected model member, before equal columns are shared.
    pub(crate) components: Vec<(usize, crate::semantic::member_reads::rollups::Role)>,
}

/// The binding of the groups in the query above: `$` cannot occur in a source identifier.
const OF_GROUPS: &str = "$g";
/// The same of its totals, with a number.
const OF_TOTAL: &str = "$t";

/// A private relation used only to type a total in an unreferenced window.
pub(super) const CHECK_TOTAL: &str = "$total_check";

#[must_use]
pub fn checks_unused_total(name: &str) -> bool {
    name.starts_with(CHECK_TOTAL)
}

/// Whether the JOIN input `binding` is a relation of totals, whose rows several groups share.
#[must_use]
pub fn is_total_input(binding: &str) -> bool {
    binding.starts_with(OF_TOTAL)
}

/// One relation of totals over the same `by` keys.
#[derive(Default)]
struct Over {
    first: Place,
    /// The place of each key in GROUP BY, with the name after `by` where it is the same text: an
    /// editor finds the type of that name by its place.
    keys: BTreeMap<usize, Option<Expr>>,
    stage: Stage,
}

/// The relations below the query while they gain columns.
#[derive(Default)]
struct Below {
    groups: Stage,
    totals: Vec<Over>,
    /// The names of the outputs and of all columns, in lower case: the query above reads each
    /// column by its bare name.
    names: BTreeSet<String>,
    /// The value of each column, by its relation and its shape.
    values: HashMap<(usize, String), Expr>,
    shared: Vec<(Place, Span)>,
}

/// Which relation gives all that a value reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Home {
    Constant,
    Groups,
    Total(usize),
    /// Two of them, or a window over their rows.
    Above,
}

/// `owner`, a table, a query or a body, without a `total(...)`, or `None` where it has none. The
/// module has no `total` of its own.
///
/// # Errors
/// PIE-S2908 where a total takes what is none, PIE-S2308 where it stands among the rows, and what
/// the query over the relations cannot hold.
pub fn split_totals(
    ast: &mut Ast,
    owner: NodeId,
    rules: &TotalRules<'_>,
) -> Result<Option<Totalled>, Vec<Arc<Diagnostic>>> {
    match split_for_check(ast, owner, rules, Vec::new())? {
        Some(found) if !found.totals.errors.is_empty() => Err(found.totals.errors),
        other => Ok(other),
    }
}

/// During semantic checking, keep the relations even after a recoverable
/// error in a clause. Both checkers must report the errors of the original
/// scope as well as those they find in the relations.
pub(crate) fn split_for_check(
    ast: &mut Ast,
    owner: NodeId,
    rules: &TotalRules<'_>,
    errors: Vec<Arc<Diagnostic>>,
) -> Result<Option<Totalled>, Vec<Arc<Diagnostic>>> {
    let Some(body) = body_of(ast, owner).filter(|body| reads_total(ast, body)) else {
        return Ok(None);
    };
    let mut query = Query::read(ast, &body, rules.stages);
    let unused_only = query.used_windows.len() < body.named_windows.len()
        && !values(&body, &query.used_windows)
            .into_iter()
            .any(|root| !totals_in(ast, root).is_empty());
    // A total is an aggregate, and a measure's name says nothing of its value here.
    query.grouped = true;
    let mut writer = Writer {
        query,
        names: rules.names,
        body: &body,
        items: Vec::new(),
        sets: Vec::new(),
        below: RefCell::default(),
        copies: RefCell::default(),
        output: RefCell::default(),
        reads: RefCell::default(),
        aliases: RefCell::default(),
        errors: RefCell::new(errors),
    };
    writer.group_keys(ast);
    if !unused_only {
        writer.check_clauses(ast);
    }
    let conflicts = writer.query.let_conflicts(ast, &body);
    if !conflicts.is_empty() {
        writer.errors.borrow_mut().extend(conflicts);
        return Err(writer.diagnostics());
    }
    writer
        .query
        .expand_lets(ast)
        .and_then(|()| writer.split(ast, owner, unused_only))
        .map_err(|refusal| {
            writer.errors.borrow_mut().push(refusal);
            writer.diagnostics()
        })
}

/// Whether `body` calls `total` anywhere but in the `on` of a JOIN.
#[must_use]
pub fn reads_total(ast: &Ast, body: &SelectBody) -> bool {
    let mut roots = values(body, &body.named_windows);
    roots.extend(body.let_clause.map(Id::raw));
    roots.extend(body.where_clause.map(Id::raw));
    (roots.into_iter()).any(|root| !totals_in(ast, root).is_empty())
}

/// The clauses that read the groups.
fn values(body: &SelectBody, windows: &[Id<NamedWindowDeclaration>]) -> Vec<NodeId> {
    let mut roots: Vec<NodeId> = body.select_items.iter().map(|item| item.raw()).collect();
    roots.extend(body.satisfying_clause.map(Id::raw));
    roots.extend(windows.iter().map(|window| window.raw()));
    roots.extend(body.qualify_clause.map(Id::raw));
    roots.extend(body.order_by_clause.map(Id::raw));
    roots
}

fn totals_in(ast: &Ast, root: NodeId) -> Vec<Id<CallExpr>> {
    (_tree_nodes(ast, root).into_iter())
        .filter_map(|node| total(ast, Expr::of(ast, node)?))
        .collect()
}

/// The names in `value`, those in aggregates too.
fn names_in(ast: &Ast, value: Expr) -> impl Iterator<Item = Expr> + use<> {
    let names = _tree_nodes(ast, value.raw()).into_iter();
    let names: Vec<Expr> = names
        .filter_map(|node| Expr::of(ast, node))
        .filter(|value| matches!(value, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
        .collect();
    names.into_iter()
}

/// The nodes of the windows of `root`.
fn in_windows(ast: &Ast, root: NodeId) -> HashSet<NodeId> {
    (windows_in(ast, root).into_iter())
        .flat_map(|window| _tree_nodes(ast, window.raw()))
        .collect()
}

/// The call, where `value` is `total(...)`.
fn total(ast: &Ast, value: Expr) -> Option<Id<CallExpr>> {
    match value {
        Expr::CallExpr(id) if MEASURE_FUNCTION_NAMES.contains(&&*callee_name(ast, id)) => Some(id),
        _ => None,
    }
}

fn refused(ast: &Ast, at: NodeId, message: &str, hint: &str) -> Arc<Diagnostic> {
    Arc::new(diagnostic(
        span(ast, at),
        "PIE-S2908",
        Severity::Error,
        message.to_owned(),
        Some(hint.to_owned()),
    ))
}

fn key_of(ast: &Ast, item: Id<GroupByItem>) -> Expr {
    match ast.get(item).key {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// The text of a name.
fn name_text(ast: &Ast, value: Expr) -> Option<String> {
    match value {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => Some(ast.get(id).parts.join(".")),
        _ => None,
    }
}

struct Writer<'a> {
    query: Query<'a>,
    names: &'a TotalNames,
    body: &'a SelectBody,
    items: Vec<Id<GroupByItem>>,
    sets: Vec<Vec<usize>>,
    below: RefCell<Below>,
    copies: RefCell<Vec<(NodeId, NodeId)>>,
    /// The output that is written, and the measures read so far.
    output: RefCell<Option<String>>,
    reads: RefCell<Vec<TotalRead>>,
    /// A total can read an output in HAVING. Its copied measures still
    /// belong to this use, not to the earlier SELECT that defines it.
    aliases: RefCell<HashMap<Expr, Expr>>,
    errors: RefCell<Vec<Arc<Diagnostic>>>,
}

/// The private relations, the names of the keys of each, and what the query above reads.
#[derive(Default)]
struct Relations {
    below: Vec<(String, Id<SelectBody>)>,
    keys: Vec<Vec<String>>,
    joins: Vec<Id<JoinClause>>,
    inputs: Vec<StageInput>,
    aggregates: bool,
}

/// The averages to keep exact and the rounds whose operands must round
/// separately, including rounds inside a total or a model member.
#[derive(Default)]
pub(crate) struct Rounds {
    means: HashSet<Expr>,
    separate: HashSet<Span>,
    results: HashMap<Span, DecimalType>,
    // The quotient still truncates after its operands become private columns.
    integers: RefCell<HashSet<Span>>,
}

impl Writer<'_> {
    /// Whether `leaf` is a value of a group: a measure, or an aggregate that the query writes.
    fn is_group_value(&self, ast: &Ast, leaf: Expr) -> bool {
        // A flag of a grouping set says nothing of the rows.
        is_semantic_aggregate_call(ast, leaf) && !is_flag(ast, leaf)
            || name_text(ast, leaf).is_some_and(|name| self.names.measures.contains(&name))
    }

    /// Whether `leaf` is no name that reads nothing: typing says that of one.
    fn is_known(&self, ast: &Ast, leaf: Expr) -> bool {
        let Some(name) = name_text(ast, leaf) else {
            return true;
        };
        self.query.known(&name)
            || self.query.output(&name).is_some()
            || self.names.ways.contains_key(&name)
            || name.split_once('.').is_some_and(|(row, field)| {
                (self.query.rules.inputs.iter())
                    .any(|input| input.binding == row && input.fields.contains(field))
            })
    }

    /// We ask a total for its keys both on its own and as part of larger
    /// expressions. Report each invalid key once at the written location.
    fn diagnostics(&self) -> Vec<Arc<Diagnostic>> {
        let mut errors = self.errors.take();
        errors.sort_by_cached_key(crate::semantic::analyzer::_diagnostic_order);
        errors.dedup();
        errors
    }

    /// The final JOIN has rows even where the author wrote one group. Check what
    /// depends on that distinction before HAVING and QUALIFY move above it.
    fn check_clauses(&self, ast: &Ast) {
        let mut errors = self.errors.borrow_mut();
        let grouped = self.body.group_by_clause.is_some();
        if !grouped {
            if let Some(id) = self.body.satisfying_clause {
                errors.push(crate::semantic::satisfying::without_group(ast, id));
            }
            let outputs = &self.query.outputs;
            if let Some(window) = outputs.iter().find(|output| output.role != Role::Row) {
                let group = outputs.iter().find(|output| {
                    !totals_in(ast, output.value.raw()).is_empty()
                        || leaves(ast, output.value).any(|leaf| self.is_group_value(ast, leaf))
                });
                if let Some(output) = group {
                    errors.push(mixed_projection_diagnostic(ast, output.value));
                } else if self
                    .query
                    .used_windows
                    .iter()
                    .any(|id| !totals_in(ast, id.raw()).is_empty())
                {
                    errors.push(mixed_projection_diagnostic(ast, window.value));
                }
            }
        }
        let Some(clause) = self.body.qualify_clause else {
            return;
        };
        if !grouped {
            for window in windows_in(ast, clause.raw()) {
                _unsupported_computation(
                    ast,
                    window,
                    &_NO_GROUP_HIDDEN_WINDOW.reason,
                    &mut errors,
                    "PIE-S2103",
                    None,
                );
            }
        }
        // Without a window the project reports the missing window (PIE-S2331).
        let has_window = !self.query.windows.is_empty();
        if has_window && !grouped || !has_window && !self.query.rules.project {
            let test = ast.get(clause).expression;
            let mut pending = vec![test];
            while let Some(value) = pending.pop() {
                if total(ast, value).is_some() {
                    continue;
                }
                if is_semantic_aggregate_call(ast, value) {
                    let message = invalid_context_message(ast, value, "qualify clause");
                    errors.push(Arc::new(diagnostic(
                        span(ast, test.raw()),
                        "PIE-S2308",
                        Severity::Error,
                        message,
                        None,
                    )));
                    break;
                }
                pending.extend(child_expressions(ast, value).into_iter().rev());
            }
        }
    }

    /// A total where rows are read, as any aggregate there (PIE-S2308, PIE-S2311).
    fn refuse_places(&self, ast: &Ast) -> Lowered<()> {
        let places = [
            (self.body.let_clause.map(Id::raw), "let binding"),
            (self.body.where_clause.map(Id::raw), "where clause"),
        ];
        // A project puts an argument with an `any(...)` in a `let`.
        let bindings = (self.body.let_clause).map_or(&[][..], |clause| &ast.get(clause).bindings);
        let mut arguments = bindings.iter().filter(|item| is_argument_let(ast, **item));
        let nested = |item: &Id<_>| totals_in(ast, item.raw()).first().copied();
        if let Some(call) = arguments.find_map(nested) {
            return Err(nested_aggregate_diagnostic(ast, call));
        }
        for (root, place) in places {
            let found = root.and_then(|root| totals_in(ast, root).first().copied());
            if let Some(call) = found {
                return Err(Arc::new(diagnostic(
                    span(ast, call.raw()),
                    "PIE-S2308",
                    Severity::Error,
                    format!(
                        "Aggregate total() is not allowed in {place}: it reads the rows that \
                         `where` keeps; use it in `select`, `having` or `qualify`"
                    ),
                    None,
                )));
            }
        }
        for root in values(self.body, &self.body.named_windows) {
            // A window adds up values of the groups.
            let windows: HashSet<NodeId> = (windows_in(ast, root).into_iter())
                .map(|window| ast.get(window).call.raw())
                .collect();
            let nodes = _tree_nodes(ast, root).into_iter();
            let mut aggregates = nodes
                .filter(|node| !windows.contains(node))
                .filter_map(|node| Expr::of(ast, node))
                .filter(|value| is_semantic_aggregate_call(ast, *value));
            let nested = |value: Expr| totals_in(ast, value.raw()).first().copied();
            if let Some(call) = aggregates.find_map(nested) {
                return Err(nested_aggregate_diagnostic(ast, call));
            }
        }
        Ok(())
    }

    /// Resolve before expansion, while both the inputs and all the outputs are
    /// still visible. Never let the order of two same-named outputs break a tie.
    fn named(
        &self,
        ast: &mut Ast,
        value: Expr,
        clause: Clause,
        expand: bool,
    ) -> Lowered<Option<Expr>> {
        let output = match value {
            Expr::NameExpr(id) => self.query.output_read(ast, id, clause),
            Expr::DottedNameExpr(_) => Ok(None),
            _ => return Ok(None),
        };
        match output {
            Ok(Some(output)) => {
                let repeated = self
                    .query
                    .outputs
                    .iter()
                    .any(|other| other.item != output.item && other.name == output.name);
                if !repeated {
                    return if expand {
                        let copy = self.query.copied(ast, output.value)?;
                        let mut aliases = self.aliases.borrow_mut();
                        for leaf in leaves(ast, copy) {
                            aliases.insert(leaf, value);
                        }
                        Ok(Some(copy))
                    } else {
                        Ok(None)
                    };
                }
                // The repeated projection itself is diagnosed where it stands.
            }
            Ok(None) => {
                // A single group has no input fields for QUALIFY. Moving
                // such a read into SELECT would invent a mixed projection
                // and lose the error at the name itself.
                if expand
                    || self.body.group_by_clause.is_some()
                    || self.is_group_value(ast, value)
                    || self.query.reads_keys(ast, value, self.query.lets.len())
                {
                    return Ok(None);
                }
                let mut errors = self.errors.borrow_mut();
                if clause == Clause::Qualify {
                    errors.push(crate::semantic::expressions::_unknown_field_diagnostic(
                        ast, value,
                    ));
                } else if clause != Clause::Window
                    || !errors
                        .iter()
                        .any(|d| matches!(d.code.as_str(), "PIE-S2103" | "PIE-S2312"))
                {
                    return Ok(None);
                }
            }
            Err(error) => self.errors.borrow_mut().push(error),
        }
        // A group value for error recovery only. Neither of the conflicting
        // reads can be used to check the remaining expressions.
        let at = span(ast, value.raw()).clone();
        Ok(Some(written(ast, "count", Vec::new(), &|| self.place(&at))))
    }

    /// A total reads output names in HAVING, QUALIFY and windows. Its own
    /// aggregate arguments, like those of the query, still read input rows.
    fn named_totals(&self, ast: &mut Ast, root: NodeId, clause: Clause) -> Lowered<NodeId> {
        let read = in_windows(ast, root);
        let mut calls = HashSet::new();
        let mut reads = Vec::new();
        let mut named = |ast: &mut Ast, node| {
            let Some(value) = Expr::of(ast, node) else {
                return Ok(None);
            };
            if let Expr::WindowExpr(window) = value {
                calls.insert(ast.get(window).call.raw());
                return Ok(None);
            }
            let clause = if read.contains(&node) {
                Clause::Window
            } else {
                clause
            };
            if clause == Clause::Select || calls.contains(&node) {
                return Ok(None);
            }
            let Some(call) = total(ast, value) else {
                if let Some(name) = self.named(ast, value, clause, false)? {
                    return Ok(Some(name.raw()));
                }
                return Ok(is_leaf(ast, value).then_some(node));
            };
            let mut next = ast.get(call).clone();
            for argument in &mut next.arguments {
                *argument = rewrite_value(ast, *argument, &mut |ast, value| {
                    if let Some(name) = self.named(ast, value, clause, true)? {
                        return Ok(Some(name));
                    }
                    Ok(is_leaf(ast, value).then_some(value))
                })?;
            }
            let same = next.arguments == ast.get(call).arguments;
            Ok(Some(if same { node } else { ast.push(next).raw() }))
        };
        let rewritten = rewrite(ast, root, &mut named, Some(&mut reads));
        self.copies.borrow_mut().extend(reads);
        rewritten
    }

    /// What two spellings of one field share.
    fn way(&self, ast: &Ast, key: Expr) -> Option<String> {
        let field = self.query.field(ast, key)?;
        let read = name_text(ast, self.query.last_name(ast, key))?;
        Some(self.names.ways.get(&read).cloned().unwrap_or(field))
    }

    fn key_place(&self, ast: &Ast, key: Expr) -> Option<usize> {
        self.items.iter().position(|item| {
            let item = key_of(ast, *item);
            shape(ast, item) == shape(ast, key)
                || (self.way(ast, item)).is_some_and(|way| self.way(ast, key) == Some(way))
        })
    }

    /// The split precedes grouping normalization. Repeated occurrences of a key
    /// in explicit sets have one place, also in the document of the measures.
    fn group_keys(&mut self, ast: &Ast) {
        let Some(clause) = self.body.group_by_clause else {
            return;
        };
        let node = ast.get(clause);
        if node.grouping_sets.is_empty() {
            self.items.clone_from(&node.items);
            return;
        }
        let mut places = Vec::new();
        for item in &node.items {
            let place = self.key_place(ast, key_of(ast, *item)).unwrap_or_else(|| {
                self.items.push(*item);
                self.items.len() - 1
            });
            places.push(place);
        }
        // The full grouping check reports invalid sets at the authored clause.
        self.sets = written_sets(ast, clause, &places);
        self.query.sets = !self.sets.is_empty();
    }

    fn missing_key(&self, ast: &Ast, place: usize, key: Expr) -> Option<Arc<Diagnostic>> {
        let sets = &self.sets;
        let missing = sets.iter().find(|set| !set.contains(&place))?;
        let name = |at: &usize| written_name(ast, key_of(ast, self.items[*at]));
        let set = missing.iter().map(name).collect::<Vec<_>>().join(", ");
        let key_name = written_name(ast, key);
        let message = format!("In total(...) beside subtotals, the set ({set}) totals {key_name}");
        let shared = missing
            .iter()
            .find(|at| sets.iter().all(|set| set.contains(at)));
        let example = shared.map_or_else(String::new, |at| format!(", as in `by {}`", name(at)));
        let hint = format!("total by a key of every set{example}, or without `by`");
        Some(refused(ast, key.raw(), &message, &hint))
    }

    /// The place of the relation of the total `call` among those of the query, which it joins.
    fn over(&self, ast: &Ast, call: Id<CallExpr>) -> Lowered<usize> {
        let node = ast.get(call);
        let [value] = node.arguments[..] else {
            return Err(refused(
                ast,
                call.raw(),
                "total(...) takes one value",
                "write the keys behind `by`, as in `total(m, by k)`",
            ));
        };
        let nested = (_tree_nodes(ast, value.raw()).into_iter()).find(|node| {
            Expr::of(ast, *node).is_some_and(|value| {
                matches!(value, Expr::WindowExpr(_)) || total(ast, value).is_some()
            })
        });
        if let Some(node) = nested {
            return Err(refused(
                ast,
                node,
                NESTED_TOTAL,
                "write the total of the measure or aggregate alone, and compute with it beside",
            ));
        }
        let mut read = leaves(ast, value).peekable();
        let other = if read.peek().is_none() {
            Some(value)
        } else {
            read.find(|leaf| !self.is_group_value(ast, *leaf) && self.is_known(ast, *leaf))
        };
        if let Some(other) = other {
            let output = name_text(ast, other).filter(|name| {
                let output = self.query.output(name);
                output.is_some_and(|output| name_text(ast, output.value).is_none())
            });
            let hint = output.map_or_else(
                || "write an aggregate, as in `total(sum(x))`, or the name of a measure".to_owned(),
                |name| {
                    format!(
                        "`select` reads no output of the query: write what `{name}` is computed \
                         from in its place, as in `total(sum(x))`"
                    )
                },
            );
            return Err(refused(
                ast,
                other.raw(),
                "total(...) takes a measure, an aggregate or an expression of them",
                &hint,
            ));
        }
        let mut places = BTreeMap::new();
        for &key in node.by.map_or(&[][..], |keys| &ast.get(keys).keys) {
            let place = self.key_place(ast, key);
            let Some(place) = place else {
                let keys: Vec<String> = (self.items.iter())
                    .filter_map(|item| name_text(ast, key_of(ast, *item)))
                    .map(|name| format!("`{name}`"))
                    .collect();
                let hint = if keys.is_empty() {
                    "write `total(m)`, or add the key to `group by`".to_owned()
                } else {
                    format!("write {}, or add the key to `group by`", _or_names(&keys))
                };
                let message = "`by` in total(...) takes a GROUP BY key of the query";
                // Leave the invalid key out while checking other inputs.
                // No statement can be emitted with this error.
                self.errors
                    .borrow_mut()
                    .push(refused(ast, key.raw(), message, &hint));
                continue;
            };
            if let Some(error) = self.missing_key(ast, place, key) {
                self.errors.borrow_mut().push(error);
                continue;
            }
            let item = self
                .items
                .get(place)
                .map(|item| shape(ast, key_of(ast, *item)));
            places.insert(place, (item == Some(shape(ast, key))).then_some(key));
        }
        let totals = &mut self.below.borrow_mut().totals;
        let site = (node.span.line, node.span.column);
        for (place, over) in totals.iter_mut().enumerate() {
            if over.keys.keys().eq(places.keys()) {
                over.first = over.first.min(site);
                return Ok(place);
            }
        }
        let place = totals.len();
        totals.push(Over {
            first: site,
            keys: places,
            stage: Stage::default(),
        });
        Ok(place)
    }

    /// The home of `value`, whose names are those of the grouped query.
    fn home(&self, ast: &Ast, value: Expr) -> Lowered<Home> {
        let mut home = Home::Constant;
        let mut pending = vec![value.raw()];
        while let Some(node) = pending.pop() {
            let own = match Expr::of(ast, node) {
                Some(value) if total(ast, value).is_some() => match total(ast, value) {
                    Some(call) => Home::Total(self.over(ast, call)?),
                    None => Home::Above,
                },
                Some(Expr::WindowExpr(_)) => Home::Above,
                Some(value) if is_leaf(ast, value) => Home::Groups,
                _ => {
                    pending.extend(_children(ast, node));
                    continue;
                }
            };
            home = match home {
                Home::Constant => own,
                home if home == own => home,
                _ => Home::Above,
            };
        }
        Ok(home)
    }

    /// The column of the relation `home` that holds `value`, which the author wrote as `read`.
    fn column(
        &self,
        ast: &mut Ast,
        home: Home,
        value: Expr,
        read: Expr,
        wanted: Option<&Output>,
    ) -> Expr {
        let relation = match home {
            Home::Total(place) => place + 1,
            _ => 0,
        };
        self.read_measures(ast, relation, value);
        let key = self.key(ast, value);
        let below = &mut *self.below.borrow_mut();
        let place = |leaf: Expr| {
            let at = span(ast, leaf.raw());
            (at.line, at.column)
        };
        // Where a key computes what the author wrote, its name stands there. That place, and those of the
        // names that went with it, need what the `let` of the key reads, itself or through others.
        let let_of = |name: &Expr| match name {
            Expr::NameExpr(id) => self.query.lets.get(&ast.get(*id).name).copied(),
            _ => None,
        };
        let (keys, kept): (Vec<Expr>, Vec<Expr>) =
            names_in(ast, value).partition(|name| let_of(name).is_some());
        let kept: HashSet<Place> = kept.into_iter().map(place).collect();
        let authored = names_in(ast, read).filter(|name| let_of(name).is_none());
        let gone: BTreeSet<Place> = (authored.map(place))
            .filter(|name| !kept.contains(name))
            .collect();
        for bound in keys {
            let mut places = gone.clone();
            places.insert(place(bound));
            let (mut pending, mut seen) = (vec![bound], HashSet::new());
            while let Some(name) = pending.pop() {
                match let_of(&name) {
                    Some(text) if seen.insert(text) => pending.extend(names_in(ast, text)),
                    Some(_) => {}
                    None => {
                        let held = span(ast, name.raw());
                        (below.shared).extend(places.iter().map(|name| (*name, held.clone())));
                    }
                }
            }
        }
        if let Some(held) = below.values.get(&(relation, key.clone())) {
            let pairs = names_in(ast, value).zip(names_in(ast, *held));
            let pairs = pairs.filter(|(name, held)| place(*name) != place(*held));
            let pairs = pairs.map(|(name, held)| (place(name), span(ast, held.raw()).clone()));
            below.shared.extend(pairs);
        } else {
            below.values.insert((relation, key.clone()), value);
        }
        let stage = match home {
            Home::Total(place) => match below.totals.get_mut(place) {
                Some(over) => &mut over.stage,
                None => &mut below.groups,
            },
            _ => &mut below.groups,
        };
        let taken = self.query.taken(ast, value, &below.names);
        let mut column = stage.column(ast, value, key, read, wanted, &taken);
        // A project checks a private aggregate's result where it reads
        // the column. An argument around that aggregate inside total(...)
        // has no written call left at this read.
        if self.query.rules.project && matches!(home, Home::Total(_)) {
            for argument in ast.inlined_arguments(value).to_vec() {
                column = ast.with_inlined_argument(column, argument);
            }
        }
        if let Expr::NameExpr(id) = column {
            below.names.insert(casefold(&ast.get(id).name));
        }
        column
    }

    /// The shape of `value`, one for all spellings of the members and fields that it reads.
    fn key(&self, ast: &mut Ast, value: Expr) -> String {
        // A total keeps its own relation and parameter checks.
        if has_contract(ast, value) {
            return format!("{value:?}");
        }
        if self.names.ways.is_empty() {
            return shape(ast, value);
        }
        let named = rewrite_value(ast, value, &mut |ast, value| {
            let way = name_text(ast, value).and_then(|name| self.names.ways.get(&name));
            Ok(way.map(|way| {
                let (span, name) = (span(ast, value.raw()).clone(), way.clone());
                Expr::NameExpr(ast.push(NameExpr { span, name }))
            }))
        });
        shape(ast, named.unwrap_or(value))
    }

    /// Notes the measures that `relation` computes for `value`.
    fn read_measures(&self, ast: &Ast, relation: usize, value: Expr) {
        for leaf in leaves(ast, value) {
            let Some(name) = name_text(ast, leaf).filter(|name| self.names.measures.contains(name))
            else {
                continue;
            };
            let at = span(ast, leaf.raw());
            let source = self.aliases.borrow().get(&leaf).copied().unwrap_or(leaf);
            let site = span(ast, source.raw());
            let read = TotalRead {
                output: self.output.borrow().clone(),
                text: name_text(ast, as_written(ast, source)).unwrap_or_else(|| name.clone()),
                site: ((site.line, site.column), (at.line, at.column)),
                way: self.names.ways.get(&name).cloned().unwrap_or(name),
                relation,
                components: Vec::new(),
            };
            let mut reads = self.reads.borrow_mut();
            // `having` reads an output by its name.
            let same = |other: &TotalRead| {
                (other.site, &other.way, other.relation) == (read.site, &read.way, read.relation)
            };
            if !reads.iter().any(same) {
                reads.push(read);
            }
        }
    }

    /// `value` of `clause` over the columns of the relations below.
    fn lowered(&self, ast: &mut Ast, value: Expr, clause: Clause) -> Lowered<Expr> {
        let root = self.lowered_tree(ast, value.raw(), clause)?;
        Ok(Expr::of(ast, root).unwrap_or(value))
    }

    /// A guard must still guard the operations in its arms. A round must see the
    /// fraction as written, even across a total (which changes only the rows).
    fn together(ast: &Ast, value: Expr) -> bool {
        match value {
            Expr::ConditionalExpr(_) | Expr::BetweenExpr(_) => true,
            Expr::BinaryExpr(id) => matches!(ast.get(id).operator.as_str(), "and" | "or"),
            Expr::CallExpr(id) => callee_name(ast, id) == "coalesce",
            _ => false,
        }
    }

    fn protect(&self, ast: &mut Ast, value: Expr, clause: Clause, rounds: &mut Rounds) -> bool {
        self.query.protect(ast, value, clause, self.names, rounds) || Self::together(ast, value)
    }
}

impl Query<'_> {
    /// Only the single average of rule R needs two columns. A call, a conditional,
    /// or another fraction between it and the round keeps its own rounding.
    fn round_core(
        &self,
        ast: &mut Ast,
        value: Expr,
        names: &TotalNames,
        rounds: &mut Rounds,
        clause: Clause,
    ) -> Option<Core<Expr>> {
        let Expr::CallExpr(id) = value else {
            return None;
        };
        if callee_name(ast, id) != "round" {
            return None;
        }
        let argument = *ast.get(id).arguments.first()?;
        let field = |parts: &[String]| {
            names
                .known
                .get(&parts.join("."))
                .copied()
                .unwrap_or_default()
        };
        // A total keeps its argument's type even under a model's nullif guard.
        let inner = |part| match ast.get(total(ast, part)?).arguments[..] {
            [input] => Some(input),
            _ => None,
        };
        let kind = |input| {
            names.member_kinds.get(&input).copied().unwrap_or_else(|| {
                known_through(ast, input, &field, &inner, Some(&self.lets), None).kind
            })
        };
        let fraction = decimal_quotients::fraction(argument, &|&part| {
            if let Some(input) = inner(part) {
                return Part::Signed(input);
            }
            if let Some(body) = names.fraction(ast, part) {
                return Part::Signed(body);
            }
            // An Int quotient in a factor has already been truncated. It is
            // not a second Decimal fraction.
            if let Expr::BinaryExpr(id) = part
                && ast.get(id).operator == "/"
                && kind(ast.get(id).left) == Kind::Integer
                && kind(ast.get(id).right) == Kind::Integer
            {
                rounds
                    .integers
                    .borrow_mut()
                    .insert(ast.get(id).span.clone());
                return Part::Whole;
            }
            _decimal_part(ast, part)
        });
        if let Core::Average(input) = fraction.core {
            if !matches!(kind(input), Kind::Decimal(_)) {
                return None;
            }
            let digits = self.mean_digits(ast, id, &fraction, &kind);
            // A malformed average must be diagnosed as the authored avg.
            if !accepts_argument_form(ast, "avg", input, Some(&self.lets)) {
                return None;
            }
            if clause == Clause::Select
                && let Some(digits) = digits
            {
                rounds.results.insert(ast.get(id).span.clone(), digits);
            }
        }
        Some(fraction.core)
    }

    /// Rule R starts with the input of avg. Restore its digits after rounding,
    /// leaving the projected sum all the digits it needs.
    fn mean_digits(
        &self,
        ast: &Ast,
        id: Id<CallExpr>,
        fraction: &decimal_quotients::Fraction<Expr>,
        kind: &impl Fn(Expr) -> Kind,
    ) -> Option<DecimalType> {
        let (places, mode) = round_spec(ast, id, Some(&self.lets))?;
        let mut typed = fraction
            .read(|&part| kind(part).digits(ast, part).ok_or(()))
            .ok()?;
        let Core::Average(input) = typed.core else {
            return None;
        };
        let result = typed.at(places, mode).ok()?.digits;
        typed.core = Core::Quotient(decimal_types::sum(input).digits, decimal_types::INT);
        (typed.at(places, mode).ok()?.digits != result).then_some(result)
    }

    /// Notes how the query over the relations reads what the `round` `value` of `clause` takes: the sum
    /// and the count of its one average keep the exact value. Of several fractions each rounds first.
    pub(crate) fn note_round(
        &self,
        ast: &mut Ast,
        value: Expr,
        clause: Clause,
        names: &TotalNames,
        rounds: &mut Rounds,
    ) {
        match self.round_core(ast, value, names, rounds, clause) {
            Some(Core::Average(input)) => {
                rounds.means.insert(input);
            }
            Some(Core::Value(_)) => {
                rounds.separate.insert(span(ast, value.raw()).clone());
            }
            _ => {}
        }
    }

    pub(super) fn protect(
        &self,
        ast: &mut Ast,
        value: Expr,
        clause: Clause,
        names: &TotalNames,
        rounds: &mut Rounds,
    ) -> bool {
        match self.round_core(ast, value, names, rounds, clause) {
            Some(Core::Average(input)) if clause == Clause::Select => {
                rounds.means.insert(input);
                true
            }
            Some(Core::Quotient(..)) => true,
            Some(Core::Value(_)) => {
                rounds.separate.insert(span(ast, value.raw()).clone());
                false
            }
            _ => false,
        }
    }
}

impl TotalNames {
    fn fraction(&self, ast: &Ast, value: Expr) -> Option<Expr> {
        self.fractions.get(&name_text(ast, value)?).copied()
    }
}

impl Rounds {
    pub(crate) fn mean(&self, ast: &Ast, value: Expr) -> Option<Expr> {
        let Expr::CallExpr(id) = value else {
            return None;
        };
        let [input] = ast.get(id).arguments[..] else {
            return None;
        };
        (self.means.contains(&input) && simple_callee(ast, id) == Some("avg")).then_some(input)
    }
}

impl Writer<'_> {
    /// The text of a model measure at its read. Each aggregate is projected
    /// from that measure by the member reader of the appropriate relation.
    fn measure_parts(
        &self,
        ast: &mut Ast,
        home: Home,
        read: Expr,
        body: Expr,
        rounds: &mut Rounds,
        clause: Clause,
    ) -> Lowered<Expr> {
        let at = span(ast, read.raw()).clone();
        let mut index = 0;
        rewrite_value(ast, body, &mut |ast, leaf| {
            self.protect(ast, leaf, clause, rounds);
            if !is_semantic_aggregate_call(ast, leaf)
                || crate::semantic::inline_functions::_two_value_extremum(ast, leaf.raw())
            {
                // The cached body can occur twice in one expression, as in
                // total(pairs) / pairs with pairs = n / 2. Give scalar leaves
                // their own occurrences so rewrite also rebuilds their parents.
                if _children(ast, leaf.raw()).is_empty() {
                    return self.query.copied(ast, leaf).map(Some);
                }
                return Ok(None);
            }
            let part = index;
            index += 1;
            let project = |ast: &mut Ast, kind: &str| -> Lowered<Expr> {
                let name = format!("$part{part}{kind}");
                let member = self.query.copied(ast, read)?;
                let call = written(ast, &name, vec![member], &|| self.place(&at));
                Ok(self.column(ast, home, call, read, None))
            };
            if rounds.mean(ast, leaf).is_some() {
                let sum = project(ast, "sum")?;
                let count = project(ast, "count")?;
                return Ok(Some(self.query.average(ast, sum, count, &at)));
            }
            project(ast, "").map(Some)
        })
    }
}

impl Query<'_> {
    /// Carry a Decimal average as its exact numerator and number of non-null
    /// inputs. Even though sum over no rows is zero, their average is None.
    pub(super) fn mean(
        &self,
        ast: &mut Ast,
        read: Expr,
        input: Expr,
        mut column: impl FnMut(&mut Ast, Expr) -> Lowered<Expr>,
    ) -> Lowered<Expr> {
        let at = span(ast, read.raw()).clone();
        let place = || self.place(&at);
        let other = self.copied(ast, input)?;
        let sum = written(ast, "sum", vec![input], &place);
        let count = written(ast, "count", vec![other], &place);
        // Both read the rows of the average, each once.
        let own = call_key(&at);
        let parts = [sum, count].map(|part| (own, call_key(span(ast, part.raw()))));
        self.rules.copies.borrow_mut().extend(parts);
        let left = column(ast, sum)?;
        let number = column(ast, count)?;
        Ok(self.average(ast, left, number, &at))
    }

    /// The average of `number` values that add up to `left`, None where there are none.
    pub(crate) fn average(&self, ast: &mut Ast, left: Expr, number: Expr, at: &Span) -> Expr {
        let place = || self.place(at);
        let zero = Expr::LiteralExpr(ast.push(LiteralExpr {
            span: place(),
            value: LiteralValue::Int(PyInt::from(0)),
        }));
        let right = written(ast, "nullif", vec![number, zero], &place);
        Expr::BinaryExpr(ast.push(BinaryExpr {
            span: place(),
            operator: "/".to_owned(),
            left,
            right,
        }))
    }
}

impl Writer<'_> {
    /// The scalar part of a single relation under a mixed round or guard.
    /// Keep each aggregate intact, including any arithmetic on its input rows.
    fn scalar(
        &self,
        ast: &mut Ast,
        home: Home,
        value: Expr,
        rounds: &mut Rounds,
        clause: Clause,
    ) -> Lowered<Expr> {
        rewrite_value(ast, value, &mut |ast, leaf| {
            self.protect(ast, leaf, clause, rounds);
            if let Some(body) = self.names.fraction(ast, leaf) {
                return self
                    .measure_parts(ast, home, leaf, body, rounds, clause)
                    .map(Some);
            }
            if !is_leaf(ast, leaf) {
                return Ok(None);
            }
            if let Some(input) = rounds.mean(ast, leaf) {
                let mean = self.query.mean(ast, leaf, input, |ast, value| {
                    Ok(self.column(ast, home, value, leaf, None))
                })?;
                return Ok(Some(mean));
            }
            Ok(Some(self.column(ast, home, leaf, leaf, None)))
        })
    }

    fn lowered_tree(&self, ast: &mut Ast, root: NodeId, clause: Clause) -> Lowered<NodeId> {
        let root = self.named_totals(ast, root, clause)?;
        let windowed = in_windows(ast, root);
        let mut calls: HashSet<NodeId> = HashSet::new();
        let mut together = HashSet::new();
        // PIE-S2390 reads a whole clause. A column for just one part can
        // separate a test of None from the grouping flag that guards it.
        if self.query.sets && matches!(clause, Clause::Having | Clause::Qualify) {
            let nodes = _tree_nodes(ast, root);
            let values = || nodes.iter().filter_map(|node| Expr::of(ast, *node));
            let flag = |value| match value {
                Expr::NameExpr(id) => self
                    .query
                    .output(&ast.get(id).name)
                    .is_some_and(|output| leaves(ast, output.value).any(|part| is_flag(ast, part))),
                _ => is_flag(ast, value),
            };
            let tests_none = |value| match value {
                Expr::IsNullExpr(_) | Expr::MembershipExpr(_) => true,
                Expr::CallExpr(id) => {
                    matches!(simple_callee(ast, id), Some("same_value" | "coalesce"))
                }
                _ => false,
            };
            if values().any(tests_none) && values().any(flag) {
                // A key alias keeps the name and place of its read.
                let scalar = values().filter(|value| !is_leaf(ast, *value) || flag(*value));
                together.extend(scalar.map(Expr::raw));
            }
        }
        let mut rounds = Rounds::default();
        let mut reads = Vec::new();
        let mut column = |ast: &mut Ast, node| {
            let Some(value) = Expr::of(ast, node) else {
                return Ok(None);
            };
            if let Expr::WindowExpr(window) = value {
                calls.insert(ast.get(window).call.raw());
                return Ok(None);
            }
            // The windows of the query above take columns.
            if calls.contains(&node) {
                return Ok(None);
            }
            let clause = if windowed.contains(&node) {
                Clause::Window
            } else {
                clause
            };
            let home = self.home(ast, value)?;
            let mut keep = together.contains(&node);
            if (home == Home::Above || keep)
                && self.protect(ast, value, clause, &mut rounds)
                && !keep
            {
                together.extend(_tree_nodes(ast, node));
                keep = true;
            }
            // A test reads columns, and is none.
            let test = matches!(clause, Clause::Having | Clause::Qualify)
                && match value {
                    Expr::BinaryExpr(_)
                    | Expr::ComparisonExpr(_)
                    | Expr::IsNullExpr(_)
                    | Expr::MembershipExpr(_)
                    | Expr::BetweenExpr(_) => true,
                    Expr::UnaryExpr(id) => ast.get(id).operator == "not",
                    _ => false,
                };
            Ok(match home {
                Home::Constant => Some(node),
                Home::Total(_) if keep => {
                    let Some(call) = total(ast, value) else {
                        return Ok(None);
                    };
                    let inner = self.untotalled(ast, Expr::CallExpr(call))?;
                    Some(self.scalar(ast, home, inner, &mut rounds, clause)?.raw())
                }
                Home::Total(_) if !test => {
                    let written = self.untotalled(ast, value)?;
                    Some(self.column(ast, home, written, value, None).raw())
                }
                Home::Groups if test => {
                    // A computed key is a column, even when its outer operator
                    // could otherwise be split between the two relations.
                    self.query
                        .key_of(ast, value, clause)?
                        .map(|key| self.column(ast, Home::Groups, key, value, None).raw())
                }
                Home::Groups => {
                    if keep
                        && !is_leaf(ast, value)
                        && self.query.key_of(ast, value, clause)?.is_none()
                    {
                        return Ok(None);
                    }
                    if let Expr::NameExpr(id) = value
                        && let Some(output) = self.query.output_read(ast, id, clause)?
                        && output.role != Role::Row
                    {
                        // `qualify` reads the output of a window by its name.
                        return if clause == Clause::Having {
                            Err(_unsupported_output_diagnostic(ast, id))
                        } else {
                            Ok(Some(node))
                        };
                    }
                    let written = self.query.resolved(ast, value, clause)?;
                    let key = matches!(written, Expr::NameExpr(id)
                        if self.query.keys.contains(&ast.get(id).name));
                    match self.home(ast, written)? {
                        // An output that it names reads a total.
                        Home::Total(_) | Home::Above => {
                            Some(self.lowered(ast, written, Clause::Select)?.raw())
                        }
                        Home::Constant => Some(written.raw()),
                        // A key is one column, whose read keeps the names that the author wrote.
                        Home::Groups if keep && !key => {
                            Some(self.scalar(ast, home, written, &mut rounds, clause)?.raw())
                        }
                        Home::Groups => {
                            let column = self.column(ast, Home::Groups, written, value, None);
                            Some(column.raw())
                        }
                    }
                }
                _ => None,
            })
        };
        let lowered = rewrite(ast, root, &mut column, Some(&mut reads))?;
        self.copies.borrow_mut().extend(reads);
        let mut reads = Vec::new();
        let rewritten = self
            .query
            .boundaries(ast, lowered, &rounds, Some(&mut reads));
        self.copies.borrow_mut().extend(reads);
        rewritten
    }
}

impl Query<'_> {
    pub(crate) fn boundaries(
        &self,
        ast: &mut Ast,
        lowered: NodeId,
        rounds: &Rounds,
        reads: Option<&mut Vec<(NodeId, NodeId)>>,
    ) -> Lowered<NodeId> {
        if rounds.separate.is_empty() && rounds.results.is_empty() {
            return Ok(lowered);
        }
        // A projected average or quotient is now a name. If that leaves just
        // one quotient visible to round, keep the original boundary with an
        // identity on the value, so the remaining quotient rounds on its own.
        let mut boundary = |ast: &mut Ast, node| {
            let Some(id) = ast.cast::<CallExpr>(node) else {
                return Ok(None);
            };
            let call = ast.get(id);
            if callee_name(ast, id) != "round" {
                return Ok(None);
            }
            if let Some(digits) = rounds.results.get(&call.span) {
                let at = call.span.clone();
                let cast = crate::semantic::constants::decimal_cast(
                    ast,
                    Expr::CallExpr(id),
                    digits.precision,
                    digits.scale,
                    &|| self.place(&at),
                );
                return Ok(Some(cast.raw()));
            }
            if !rounds.separate.contains(&call.span) {
                return Ok(None);
            }
            let mut call = call.clone();
            let Some(arg) = call.arguments.first_mut() else {
                return Ok(None);
            };
            let integers = rounds.integers.borrow();
            let remaining = decimal_quotients::fraction(*arg, &|&part| {
                if let Expr::BinaryExpr(id) = part
                    && integers.contains(&ast.get(id).span)
                {
                    return Part::Whole;
                }
                _decimal_part(ast, part)
            });
            if !remaining.divides() {
                return Ok(None);
            }
            let place = || self.place(&call.span);
            let none = Expr::LiteralExpr(ast.push(LiteralExpr {
                span: place(),
                value: LiteralValue::None,
            }));
            *arg = written(ast, "coalesce", vec![*arg, none], &place);
            Ok(Some(ast.push(call).raw()))
        };
        // An outer cast must retain the digits and rounding of every inner call.
        rewrite_nodes::<true>(ast, lowered, &mut boundary, reads)
    }
}

impl Writer<'_> {
    /// `value` with what each `total(...)` takes in its place.
    fn untotalled(&self, ast: &mut Ast, value: Expr) -> Lowered<Expr> {
        rewrite_value(ast, value, &mut |ast, value| {
            let argument =
                total(ast, value).and_then(|call| ast.get(call).arguments.first().copied());
            // rewrite records the total as the spelling of a replacement name.
            // Its own argument must never point back to the call that contains it.
            match argument {
                Some(name @ Expr::NameExpr(_)) => {
                    let copy = self.query.copied(ast, name)?;
                    let mut aliases = self.aliases.borrow_mut();
                    if let Some(source) = aliases.get(&name).copied() {
                        aliases.insert(copy, source);
                    }
                    Ok(Some(copy))
                }
                other => Ok(other),
            }
        })
    }

    /// A backend can test WHERE before ON, in particular SQLite without
    /// automatic indexes. A guard on one group must never authorize arithmetic
    /// on an unrelated total. Use the very same null-aware key comparisons as
    /// the joins, keeping ON available to the index.
    fn matched_test(&self, ast: &mut Ast, value: Expr, joins: &[Id<JoinClause>]) -> Lowered<Expr> {
        let nodes = _tree_nodes(ast, value.raw());
        let mut guard = false;
        let mut divides = false;
        let mut branch = false;
        for node in nodes {
            let Some(expr) = Expr::of(ast, node) else {
                continue;
            };
            guard |= Self::together(ast, expr);
            match expr {
                Expr::ConditionalExpr(_) => branch = true,
                Expr::CallExpr(id) => branch |= callee_name(ast, id) == "coalesce",
                Expr::BinaryExpr(id) => {
                    divides |= matches!(ast.get(id).operator.as_str(), "/" | "%")
                }
                _ => {}
            }
        }
        if !(branch || guard && divides) {
            return Ok(value);
        }
        let mut tests = Vec::new();
        for &join in joins {
            if let Some(on) = ast.get(join).on_clause {
                let test = ast.get(on).expression;
                tests.push(self.query.copied(ast, test)?);
            }
        }
        let Some(condition) = conjunction(ast, tests) else {
            return Ok(value);
        };
        let at = span(ast, value.raw()).clone();
        let when_false = Expr::LiteralExpr(ast.push(LiteralExpr {
            span: self.place(&at),
            value: LiteralValue::Bool(false),
        }));
        Ok(Expr::ConditionalExpr(ast.push(ConditionalExpr {
            span: self.place(&at),
            condition,
            when_true: value,
            when_false,
        })))
    }

    fn split(&self, ast: &mut Ast, owner: NodeId, unused_only: bool) -> Lowered<Option<Totalled>> {
        self.refuse_places(ast)?;
        // Check the totals of unread declarations in isolation. Their aggregates
        // must neither group the rows nor add a JOIN to the author's query.
        let used: HashSet<_> = self.query.used_windows.iter().copied().collect();
        let mut windows = if unused_only {
            self.body.named_windows.clone()
        } else {
            self.query.unread_windows(ast, self.body)
        };
        for window in &mut windows {
            if totals_in(ast, window.raw()).is_empty() {
                continue;
            }
            if !used.contains(window) {
                self.lowered_tree(ast, window.raw(), Clause::Window)?;
            }
            // Keep the declaration over its original inputs. The private
            // columns that checked it do not exist in the query's JOIN.
            let mut inputs = |ast: &mut Ast, node| match Expr::of(ast, node) {
                Some(value) => self.untotalled(ast, value).map(|e| Some(e.raw())),
                None => Ok(None),
            };
            let node = rewrite(ast, window.raw(), &mut inputs, None)?;
            if let Some(next) = ast.cast::<NamedWindowDeclaration>(node) {
                *window = next;
            }
        }
        let mut checks = Vec::new();
        for (place, over) in self.below.take().totals.into_iter().enumerate() {
            let name = format!("{CHECK_TOTAL}{place}${}", self.query.rules.key);
            // over already checked the keys. Only the aggregate inputs need typing.
            checks.push((name, self.rows_of(ast, &[], over.stage.items)?));
        }
        self.reads.borrow_mut().clear();
        let (owner, mut found) = if unused_only {
            let body = SelectBody {
                named_windows: windows,
                ..self.body.clone()
            };
            (with_reads(ast, owner, body), Relations::default())
        } else {
            self.active(ast, owner, windows)?
        };
        let mut reads = self.reads.take();
        reads.sort_by_key(|read| read.site);
        let names = found.below.iter().map(|(name, _)| name.clone());
        let below = self.below.take();
        let totals = QueryTotals {
            span: self.body.span.clone(),
            name: String::new(),
            local: false,
            relations: names.zip(found.keys).collect(),
            total_sites: below.totals.iter().map(|over| over.first).collect(),
            aggregates: found.aggregates,
            reads,
            errors: self.diagnostics(),
            shared: below.shared,
        };
        found.below.extend(checks);
        Ok(Some(Totalled {
            below: found.below,
            owner,
            inputs: found.inputs,
            copies: self.copies.take(),
            totals,
        }))
    }

    fn active(
        &self,
        ast: &mut Ast,
        owner: NodeId,
        unread: Vec<Id<NamedWindowDeclaration>>,
    ) -> Lowered<(NodeId, Relations)> {
        let body = self.body;
        let outputs = self.query.outputs.clone();
        if let Some(why) = self.query.rules.unsplittable {
            let mut totals = (values(body, &self.query.used_windows).into_iter())
                .flat_map(|root| totals_in(ast, root));
            let at = totals.next().map_or(body.from_clause.raw(), Id::raw);
            return Err(refused(
                ast,
                at,
                &format!("A total needs relations of its own, and {why}"),
                "compute the total in a query of its own, and join it",
            ));
        }
        self.below.borrow_mut().names = (outputs.iter())
            .filter_map(|output| output.name.as_deref().map(casefold))
            .collect();
        for output in outputs.iter().filter(|output| output.name.is_none()) {
            if let Some(call) = totals_in(ast, output.item.raw()).first() {
                return Err(aggregate_alias_required_diagnostic(ast, *call));
            }
        }
        self.query.refuse_unnamed(ast)?;
        // Each output of the groups alone is their column of its name, before others need one.
        let mut held: Vec<Option<Expr>> = Vec::new();
        for output in &outputs {
            self.output.borrow_mut().clone_from(&output.name);
            let whole = output.name.is_some() && self.home(ast, output.value)? == Home::Groups;
            held.push(if whole {
                let value = self.query.resolved(ast, output.value, Clause::Select)?;
                Some(self.column(ast, Home::Groups, value, output.value, Some(output)))
            } else {
                None
            });
        }
        let mut select_items = Vec::new();
        for (output, held) in outputs.into_iter().zip(held) {
            self.output.borrow_mut().clone_from(&output.name);
            let value = match held {
                Some(column) => column,
                None => self.lowered(ast, output.value, Clause::Select)?,
            };
            let plain = matches!(value, Expr::NameExpr(id)
                if Some(&ast.get(id).name) == output.name.as_ref());
            let mut node = ast.get(output.item).clone();
            node.alias = if plain { None } else { output.name };
            node.expression = value;
            select_items.push(ast.push(node));
        }
        self.output.take();
        let mut where_clause = None;
        if let Some(clause) = body.satisfying_clause {
            let node = ast.get(clause).clone();
            let expression = self.lowered(ast, node.expression, Clause::Having)?;
            where_clause = Some((node.span, expression));
        }
        let mut qualify_clause = body.qualify_clause;
        if let Some(clause) = body.qualify_clause {
            let mut node = ast.get(clause).clone();
            node.expression = self.lowered(ast, node.expression, Clause::Qualify)?;
            qualify_clause = Some(ast.push(node));
        }
        let mut named_windows = Vec::new();
        for window in &self.query.used_windows {
            let node = self.lowered_tree(ast, window.raw(), Clause::Window)?;
            named_windows.extend(ast.cast::<NamedWindowDeclaration>(node));
        }
        let mut order_by_clause = body.order_by_clause;
        if let Some(clause) = body.order_by_clause {
            let mut node = ast.get(clause).clone();
            for item in &mut node.items {
                // A grouped query orders by its outputs, which `order_item` does not write.
                let mut unused = Stages {
                    base: None,
                    windows: Stage::default(),
                    computed: false,
                    outputs: BTreeSet::new(),
                    shared: Vec::new(),
                };
                *item = self.query.order_item(ast, &mut unused, *item)?;
            }
            order_by_clause = Some(ast.push(node));
        }
        let mut found = self.relations(ast, unread)?;
        let where_clause = match where_clause {
            Some((span, value)) => {
                let expression = self.matched_test(ast, value, &found.joins)?;
                Some(ast.push(WhereClause { span, expression }))
            }
            None => None,
        };
        let span = self.place(span(ast, body.from_clause.raw()));
        let from_clause = ast.push(FromClause {
            span,
            source_name: format!("{GROUPED}{}", self.query.rules.key),
            binding_name: Some(OF_GROUPS.to_owned()),
        });
        let above = SelectBody {
            from_clause: SelectFrom::FromClause(from_clause),
            where_clause,
            group_by_clause: None,
            select_items,
            order_by_clause,
            satisfying_clause: None,
            qualify_clause,
            let_clause: None,
            named_windows,
            join_clauses: std::mem::take(&mut found.joins),
            ..body.clone()
        };
        Ok((with_body(ast, owner, from_clause, above), found))
    }

    /// The groups and each relation of totals, the JOINs of the query above, and its inputs.
    fn relations(
        &self,
        ast: &mut Ast,
        unread: Vec<Id<NamedWindowDeclaration>>,
    ) -> Lowered<Relations> {
        let at = span(ast, self.body.from_clause.raw()).clone();
        let count = self.below.borrow().totals.len();
        let mut found = Relations::default();
        let mut totals = Vec::new();
        for place in 0..count {
            let binding = format!("{OF_TOTAL}{place}");
            let keys: Vec<(Id<GroupByItem>, Option<Expr>)> =
                (self.below.borrow().totals.get(place).iter())
                    .flat_map(|over| &over.keys)
                    .filter_map(|(key, named)| Some((*self.items.get(*key)?, *named)))
                    .collect();
            let mut on: Vec<Expr> = Vec::new();
            for (item, named) in &keys {
                let key = key_of(ast, *item);
                // Nothing else reads the name after `by`.
                let own = named.map_or_else(|| self.query.copied(ast, key), Ok)?;
                let left = self.column(ast, Home::Groups, key, key, None);
                let right = self.column(ast, Home::Total(place), own, key, None);
                let left = self.in_row(ast, OF_GROUPS, left, &at);
                let right = self.in_row(ast, &binding, right, &at);
                let known = name_text(ast, key).and_then(|key| self.names.known.get(&key));
                on.push(if known.is_some_and(|known| known.never_none) {
                    let (span, operator) = (self.place(&at), "==".to_owned());
                    Expr::ComparisonExpr(ast.push(ComparisonExpr {
                        span,
                        left,
                        operator,
                        right,
                    }))
                } else {
                    // The groups of None are one group.
                    written(ast, "same_value", vec![left, right], &|| self.place(&at))
                });
            }
            let on_clause = conjunction(ast, on).map(|expression| {
                let span = self.place(&at);
                ast.push(JoinOnClause { span, expression })
            });
            // Each group has its total: the same rows made both.
            let kind = if on_clause.is_some() {
                AuthoredJoinKind::Inner
            } else {
                AuthoredJoinKind::Cross
            };
            let name = format!("{TOTAL}{place}${}", self.query.rules.key);
            let span = self.place(&at);
            found.joins.push(ast.push(JoinClause {
                kind,
                target_relation_name: name.clone(),
                target_binding_name: binding.clone(),
                source_binding_name: None,
                traversal_steps: Vec::new(),
                on_clause,
                target_binding_span: Some(at.clone()),
                uses_named_input: true,
                asof: false,
                span,
            }));
            let keys: Vec<_> = keys.into_iter().map(|(item, _)| item).collect();
            totals.push((name, binding, keys));
        }
        let groups;
        (groups, found.aggregates) = self.groups(ast, unread);
        let name = format!("{GROUPED}{}", self.query.rules.key);
        let input = |binding: &str, stage: &Stage| StageInput {
            binding: binding.to_owned(),
            fields: stage.columns.values().cloned().collect(),
        };
        found.below.push((name, groups));
        let names = crate::semantic::member_reads::measure_key_names(ast, &self.items);
        found.keys.push(names.clone());
        (found.inputs).push(input(OF_GROUPS, &self.below.borrow().groups));
        for (place, (name, binding, keys)) in totals.into_iter().enumerate() {
            let items = match self.below.borrow_mut().totals.get_mut(place) {
                Some(over) => {
                    found.inputs.push(input(&binding, &over.stage));
                    let by = names
                        .iter()
                        .enumerate()
                        .filter(|(at, _)| over.keys.contains_key(at));
                    found.keys.push(by.map(|(_, name)| name.clone()).collect());
                    std::mem::take(&mut over.stage.items)
                }
                None => Vec::new(),
            };
            let body = self.rows_of(ast, &keys, items)?;
            found.below.push((name, body));
        }
        Ok(found)
    }

    /// The query itself, with the columns that the one above reads, and whether one is an aggregate.
    fn groups(
        &self,
        ast: &mut Ast,
        named_windows: Vec<Id<NamedWindowDeclaration>>,
    ) -> (Id<SelectBody>, bool) {
        let mut select_items = std::mem::take(&mut self.below.borrow_mut().groups.items);
        let aggregates = select_items.iter().any(|item| {
            leaves(ast, ast.get(*item).expression).any(|leaf| self.is_group_value(ast, leaf))
        });
        // A total in QUALIFY can be the only aggregate. If the private
        // projection reads a row it already reports the mix at the aggregate.
        if self.body.group_by_clause.is_none()
            && let Some(clause) = self.body.qualify_clause
            && let Some(window) = self
                .query
                .outputs
                .iter()
                .find(|output| output.role != Role::Row)
            && !self.errors.borrow().iter().any(|d| d.code == "PIE-S2312")
            && !totals_in(ast, clause.raw()).is_empty()
            && select_items.iter().all(|item| {
                leaves(ast, ast.get(*item).expression).all(|leaf| self.is_group_value(ast, leaf))
            })
        {
            self.errors
                .borrow_mut()
                .push(mixed_projection_diagnostic(ast, window.value));
        }
        if !aggregates {
            // Groups need an aggregate (PIE-S2320), and one row is one of an aggregate. Nothing reads
            // this one, so its place has no width: it is no `count()` of the author's.
            let mut totals = values(self.body, &self.query.used_windows).into_iter();
            let first = totals.find_map(|root| totals_in(ast, root).first().copied());
            let at = first.map_or(self.body.from_clause.raw(), Id::raw);
            let at = span(ast, at).clone();
            let at = Span {
                end_line: at.line,
                end_column: at.column,
                ..at
            };
            let value = written(ast, "count", Vec::new(), &|| self.place(&at));
            self.column(ast, Home::Groups, value, value, None);
            select_items.append(&mut self.below.borrow_mut().groups.items);
        }
        let let_clause = self.query.checked_lets(ast, self.body.let_clause);
        let groups = ast.push(SelectBody {
            let_clause,
            select_items,
            named_windows,
            order_by_clause: None,
            limit_clause: None,
            satisfying_clause: None,
            qualify_clause: None,
            distinct_clause: None,
            ..self.body.clone()
        });
        (groups, aggregates)
    }

    /// The rows of the query grouped by `keys` alone, with the `let`s that this reads: another
    /// would bring its paths along.
    fn rows_of(
        &self,
        ast: &mut Ast,
        keys: &[Id<GroupByItem>],
        select_items: Vec<Id<SelectItem>>,
    ) -> Lowered<Id<SelectBody>> {
        let body = self.body;
        let mut read: Vec<NodeId> = keys.iter().map(|item| item.raw()).collect();
        read.extend(select_items.iter().map(|item| item.raw()));
        read.extend(body.where_clause.map(Id::raw));
        read.extend(body.join_clauses.iter().map(|join| join.raw()));
        let mut names: HashSet<String> = HashSet::new();
        while let Some(root) = read.pop() {
            for node in _tree_nodes(ast, root) {
                // Before a dot stands an input or a path, also where a `let` has its name.
                let Some(id) = ast.cast::<NameExpr>(node) else {
                    continue;
                };
                let name = &ast.get(id).name;
                if names.insert(name.clone())
                    && let Some(value) = self.query.lets.get(name)
                {
                    read.push(value.raw());
                }
            }
        }
        let mut let_clause = None;
        if let Some(clause) = body.let_clause {
            let mut node = ast.get(clause).clone();
            (node.bindings).retain(|binding| names.contains(&ast.get(*binding).name));
            if !node.bindings.is_empty() {
                let clause = ast.push(node);
                let_clause = Some(self.copied(ast, clause)?);
            }
        }
        let mut items = Vec::new();
        for item in keys {
            items.push(self.copied(ast, *item)?);
        }
        let group_by_clause = (!items.is_empty()).then(|| {
            ast.push(GroupByClause {
                span: body.span.clone(),
                items,
                grouping_sets: Vec::new(),
            })
        });
        // Each query has a clause of its own, by which its facts are found.
        let from_clause = match body.from_clause {
            SelectFrom::FromClause(from) => SelectFrom::FromClause(self.copied(ast, from)?),
            SelectFrom::TableFunctionFromClause(from) => {
                SelectFrom::TableFunctionFromClause(self.copied(ast, from)?)
            }
        };
        let mut next = SelectBody {
            from_clause,
            select_items,
            let_clause,
            group_by_clause,
            named_windows: Vec::new(),
            order_by_clause: None,
            limit_clause: None,
            satisfying_clause: None,
            qualify_clause: None,
            distinct_clause: None,
            ..body.clone()
        };
        if let Some(clause) = &mut next.where_clause {
            *clause = self.copied(ast, *clause)?;
        }
        for join in &mut next.join_clauses {
            // The number of a JOIN tells that of a path from the author's.
            let copy = self.copied(ast, *join)?;
            let mut node = ast.get(copy).clone();
            node.span = ast.get(*join).span.clone();
            let copy = ast.push(node);
            self.copies.borrow_mut().push((join.raw(), copy.raw()));
            *join = copy;
        }
        Ok(ast.push(next))
    }

    /// The copy of a clause in another relation.
    fn copied<T: AstNode>(&self, ast: &mut Ast, node: Id<T>) -> Lowered<Id<T>> {
        let numbers = self.query.rules.occurrences;
        let copy = copied(
            ast,
            node.raw(),
            numbers,
            Some(&mut self.copies.borrow_mut()),
        )?;
        Ok(ast.cast(copy).unwrap_or(node))
    }

    fn place(&self, at: &Span) -> Span {
        self.query.place(at)
    }

    /// The column `name` of the input `binding`.
    fn in_row(&self, ast: &mut Ast, binding: &str, name: Expr, at: &Span) -> Expr {
        let Expr::NameExpr(id) = name else {
            return name;
        };
        let parts = vec![binding.to_owned(), ast.get(id).name.clone()];
        let span = self.place(at);
        Expr::DottedNameExpr(ast.push(DottedNameExpr { span, parts }))
    }
}

impl Query<'_> {
    /// `at` with a number that no other node of the script has.
    fn place(&self, at: &Span) -> Span {
        let occurrence = self.rules.occurrences.get();
        self.rules.occurrences.set(occurrence + 1);
        Span {
            occurrence,
            ..at.clone()
        }
    }
}
