//! native: how SQLite must read the tables and queries that a single-file statement defines as
//! CTEs. SQLite writes a CTE that is read once into its reader, or runs it again for each row that
//! an `EXISTS` tests, so a CTE is `MATERIALIZED` where that would repeat its work, run a check of
//! the reader on a row that the CTE leaves out, lose rows or pass a limit. It gives a computed
//! column no type affinity and finds no rows by it in an index, so such a column that a reader finds
//! rows by has a CAST to its own type. The order of the JOINs is in `sqlite_order`. A SQLite project
//! follows the same rules (`project_sqlite_sql`: `fences` and `casts`), over the project's own plan.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, BinaryIR, CallIR, ExistsIR, ExpressionIR, JoinIR, JoinKindIR, LiteralIR,
    NullabilityIR, OrderDirectionIR, ProjectionIR, RelationIR, RowSchemaIR, SetIR, SetOperandIR,
    StaticValue, SymbolId,
};
use pietto_semantic::semantic::source_connectors::FILE_VALUES;

use crate::sql::filter_guards::named;
use crate::sql::grouping_sets::is_flag;
use crate::sql::latest_rows::asof_rows;
use crate::sql::mysql_ctes::map_expressions;
use crate::sql::mysql_expressions::is_literal;
use crate::sql::mysql_filters::{computed, output_of};
use crate::sql::relations::{
    _read_targets, Sources, int_type, is_key, is_window, relation_expressions, set_reads,
    source_order,
};
use crate::sql::sqlite_constants::{self, Role, Statement, Values};
use crate::sql::sqlite_order::{Expected, JoinOrder, Plan, Unique, sides};
use crate::sql::sqlite_relations::{
    File, TABLES, call_form, can_skip, fails, floated, folded, guard_column, holds_aggregate,
    holds_exists, is_test, own_levels, read_as, tests,
};
use crate::sql::sqlite_render::{EARLY, moves_null};
use crate::sql::sqlite_stages::{Alone, skips};

/// How often a checked value or a `Float` total repeats what it reads, at most.
const REPEATS: usize = 8;
/// The nodes of a call that stands over its operands ([`Ctes::recomputes`]), about.
const STAGED: usize = 150;
/// The nodes and the levels up to which SQLite may write a CTE into its reader.
const INLINED: usize = 32_768;
const INLINED_DEPTH: usize = 500;
/// The nodes above which a SELECT that groups all rows of a CTE takes longer with the values of the
/// CTE written into each total than with a CTE computed once.
const REPEATED: usize = 800;
/// The tables of a CTE up to which SQLite joins them in the same order with that rule and without
/// it. For seven, 3.53 took an order up to 34 times as slow for the CTE alone, where a repeated
/// value costs up to 3 times.
const ORDERED: usize = 6;
/// The tests that ANDs and ORs may join again where SQLite writes a CTE into its reader. It combines
/// each two equal ones of the sides of an OR, and with 90 of them 3.53 takes gigabytes before it runs.
const TESTS: usize = 40;

/// The relations of `statement` with the outputs that it reads, as in project SQL, and without the
/// relations that only the other outputs read. SQLite computes each column of a CTE that it
/// materializes, with its checks.
pub(crate) fn read_outputs(
    mut statement: Vec<Arc<RelationIR>>,
    file: File<'_>,
) -> Vec<Arc<RelationIR>> {
    let (mut targets, mut read) = (HashSet::new(), HashSet::new());
    let mut found = Vec::new();
    while let Some(mut relation) = statement.pop() {
        if !found.is_empty() {
            if !targets.contains(&relation.symbol) {
                continue;
            }
            // DISTINCT and VALUES keep complete rows. A walk must still
            // authorize every endpoint field when only its depth is read.
            if relation.distinct.is_none()
                && !file.blocks.values.contains_key(&relation.name)
                && !file.blocks.walk_layers.contains(&relation.name)
            {
                let owner = Some(relation.symbol.clone());
                let read = |name: &String| read.contains(&(owner.clone(), name.clone()));
                relation = Arc::new(match &relation.set {
                    Some(set) => with_columns(&relation, set, &read),
                    None => with_outputs(&relation, &read),
                });
            }
        }
        targets.extend(_read_targets(&relation));
        read.extend(fields_read(&relation));
        found.push(relation);
    }
    found.reverse();
    found
}

/// The fields of sources and outputs of other relations that `relation` reads, each with its owner.
pub(crate) fn fields_read(
    relation: &RelationIR,
) -> impl Iterator<Item = (Option<Arc<SymbolId>>, String)> {
    let operands = relation.set.iter().flat_map(|set| &set.operands);
    let columns = operands.flat_map(|operand| {
        let owner = Some(operand.source.target.clone());
        let columns = operand.columns.iter().flatten();
        columns.map(move |column| (owner.clone(), column.name.clone()))
    });
    let nodes = source_order(relation_expressions(relation));
    columns.chain(nodes.filter_map(|node| match node {
        ExpressionIR::FieldRefIR(read) => {
            let field = read.field.as_ref()?;
            Some((field.owner.clone(), field.name.clone()))
        }
        ExpressionIR::AnyFieldIR(read) => Some((Some(read.relation.clone()), read.name.clone())),
        _ => None,
    }))
}

/// A set with the columns that are `read`, or with its first one. One that compares rows reads all.
fn with_columns(relation: &RelationIR, set: &SetIR, read: &dyn Fn(&String) -> bool) -> RelationIR {
    let mut relation = relation.clone();
    if set.compares() {
        return relation;
    }
    let mut kept: Vec<bool> = (relation.row_schema.fields.iter())
        .map(|column| read(&column.name))
        .collect();
    if let (false, Some(first)) = (kept.contains(&true), kept.first_mut()) {
        *first = true;
    }
    fn of<T: Clone>(kept: &[bool], columns: &[T]) -> Vec<T> {
        let columns = columns.iter().zip(kept).filter(|(_, kept)| **kept);
        columns.map(|(column, _)| column.clone()).collect()
    }
    let operands = set.operands.iter().map(|operand| SetOperandIR {
        source: operand.source.clone(),
        columns: of(&kept, &operand.columns),
    });
    relation.projections = of(&kept, &relation.projections);
    relation.row_schema = Arc::new(RowSchemaIR {
        fields: of(&kept, &relation.row_schema.fields),
        is_unknown: relation.row_schema.is_unknown,
    });
    relation.set = Some(Arc::new(SetIR {
        operands: operands.collect(),
        ..set.clone()
    }));
    relation
}

/// `relation` with the outputs that are `read` and those that its own clauses name.
fn with_outputs(relation: &RelationIR, read: &dyn Fn(&String) -> bool) -> RelationIR {
    let mut relation = relation.clone();
    if !relation.named_windows.is_empty() {
        // The use of a named window counts the outputs. SQLite's SQL writes each window in place.
        relation = map_expressions(&relation, &mut |node| match node {
            ExpressionIR::WindowCallIR(call) if call.named_use.is_some() => {
                let mut call = (**call).clone();
                call.named_use = None;
                Some(ExpressionIR::WindowCallIR(Arc::new(call)))
            }
            ExpressionIR::AggregateWindowCallIR(call) if call.named_use.is_some() => {
                let mut call = (**call).clone();
                call.named_use = None;
                Some(ExpressionIR::AggregateWindowCallIR(Arc::new(call)))
            }
            _ => None,
        });
        relation.named_windows.clear();
    }
    let own: HashSet<_> = source_order(relation_expressions(&relation))
        .filter_map(|node| match node {
            ExpressionIR::FieldRefIR(read) if read.field.is_none() => Some(read.name.clone()),
            _ => None,
        })
        .collect();
    let outputs = std::mem::take(&mut relation.projections);
    // One SELECT stands for each grouping set, and that of the set of no key groups by nothing.
    let sets = &relation.grouping_sets;
    let single = (relation.group_keys.is_empty() || sets.iter().any(Vec::is_empty))
        && outputs.iter().any(|x| totals(&x.expression));
    let kept = |output: &&Arc<ProjectionIR>| {
        (output.name.as_ref()).is_none_or(|name| own.contains(name) || read(name))
            || (relation.order_by.iter()).any(|item| is_key(&output.expression, &item.expression))
    };
    let mut found: Vec<_> = outputs.iter().filter(kept).cloned().collect();
    let stands = |output: &Arc<ProjectionIR>| {
        // A flag is a constant in the SELECT of its set.
        let flag =
            matches!(&output.expression, ExpressionIR::AggregateCallIR(call) if is_flag(call));
        !single || (totals(&output.expression) && !flag)
    };
    if !found.iter().any(stands) {
        // A SELECT needs an output, and one row of all needs an aggregate.
        found.extend(outputs.iter().find(|output| stands(output)).map(|output| {
            let (span, value_type) = (output.span.clone(), int_type());
            // Grouping sets stand over keys and aggregates alone.
            let expression = if single || !sets.is_empty() {
                ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
                    span,
                    value_type,
                    function: "count".to_owned(),
                    arguments: Vec::new(),
                    order_by: Vec::new(),
                    or_zero: false,
                }))
            } else {
                ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    span,
                    value_type,
                    value: StaticValue::Int(1),
                }))
            };
            Arc::new(ProjectionIR {
                expression,
                ..(**output).clone()
            })
        }));
    }
    relation.projections = found;
    relation
}

/// An input of a SELECT: one of its FROM and its JOINs, or the relation of an `any(...)`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Input<'a> {
    From(i64),
    Any(&'a str),
}

/// The input and the name of a field that an expression is.
pub(crate) fn field(expression: &ExpressionIR) -> Option<(Input<'_>, &str)> {
    match expression {
        ExpressionIR::FieldRefIR(read) => {
            let field = read.field.as_ref()?;
            Some((Input::From(field.input.unwrap_or(0)), &field.name))
        }
        ExpressionIR::AnyFieldIR(read) => Some((Input::Any(&read.binding), &read.name)),
        _ => None,
    }
}

/// The last input that `node` reads, that of an `any(...)` after all others. None for a constant.
pub(crate) fn last_input(node: &ExpressionIR) -> Option<i64> {
    match node {
        // A name that is no field is an output of the one relation that a QUALIFY tests.
        ExpressionIR::FieldRefIR(read) => {
            Some((read.field.as_ref().and_then(|field| field.input)).unwrap_or(0))
        }
        ExpressionIR::AnyFieldIR(_) => Some(i64::MAX),
        _ => (node.nested_expressions().into_iter().filter_map(last_input)).max(),
    }
}

/// The two sides of an equality.
pub(crate) type Equality = (ExpressionIR, ExpressionIR);

/// The equalities that `and` joins at the top of `test`.
fn add_equalities(test: &ExpressionIR, found: &mut Vec<Equality>) {
    match test {
        ExpressionIR::BinaryIR(node) if node.operator == "and" => {
            add_equalities(&node.left, found);
            add_equalities(&node.right, found);
        }
        ExpressionIR::ComparisonIR(node) if node.operator == "==" => {
            found.push((node.left.clone(), node.right.clone()));
        }
        ExpressionIR::CallIR(call) if call.callee == "same_value" => {
            if let [left, right] = &call.arguments[..] {
                found.push((left.clone(), right.clone()));
            }
        }
        _ => {}
    }
}

/// Those of `test`.
pub(crate) fn equalities(test: &ExpressionIR) -> Vec<Equality> {
    let mut found = Vec::new();
    add_equalities(test, &mut found);
    found
}

/// The equalities of the `on` of a JOIN.
pub(crate) fn joined(join: &JoinIR) -> Vec<Equality> {
    let hops = join.hops.iter().flat_map(|hop| &hop.equalities);
    let mut found: Vec<_> = hops
        .map(|test| {
            let [left, right] = [&test.left, &test.right].map(|side| side.clone());
            (
                ExpressionIR::FieldRefIR(left),
                ExpressionIR::FieldRefIR(right),
            )
        })
        .collect();
    if let Some(condition) = &join.condition {
        add_equalities(condition, &mut found);
    }
    found
}

/// The columns of `input` that `tests` compare with a value of another input, and those values.
/// SQLite finds rows by them in an index, for a CTE that it computed in one that it builds.
pub(crate) fn sought<'t>(
    tests: &'t [Equality],
    input: Input<'_>,
) -> Vec<(&'t str, &'t ExpressionIR)> {
    fn other(value: &ExpressionIR, input: Input<'_>) -> bool {
        match field(value) {
            Some((of, _)) => of != input,
            None => (value.nested_expressions().into_iter()).any(|value| other(value, input)),
        }
    }
    (tests.iter())
        .flat_map(|(left, right)| [(left, right), (right, left)])
        .filter_map(|(own, value)| match field(own) {
            Some((of, name)) if of == input && other(value, input) => Some((name, value)),
            _ => None,
        })
        .collect()
}

/// Whether an `EXISTS` finds its rows by a value of the row that it tests.
pub(crate) fn finds(test: &ExistsIR) -> bool {
    let found = equalities(&test.predicate);
    !sought(&found, Input::Any(&test.binding)).is_empty()
}

/// What an expression costs where SQLite writes a CTE into its reader: the nodes with and without
/// the repeats of a checked value, the levels, whether it holds a check, and whether an `any(...)`
/// in it finds its rows by a value of the row.
#[derive(Clone, Copy, Default)]
struct Cost {
    plain: usize,
    written: usize,
    depth: usize,
    checks: bool,
    finds: bool,
    /// Whether it reads a column that a CTE computes.
    computed: bool,
    /// The tests that its ANDs and ORs join, those of the columns that they read, and the most of
    /// one such column.
    tests: [usize; 3],
}

/// Whether the SQL of `node` holds a check that runs with a row of its SELECT. One of an aggregate
/// runs once for the group.
fn checked(node: &ExpressionIR) -> bool {
    !matches!(node, ExpressionIR::AggregateCallIR(_))
        && (fails(node) || node.nested_expressions().into_iter().any(checked))
}

/// Whether `node` holds an aggregate.
fn totals(node: &ExpressionIR) -> bool {
    matches!(node, ExpressionIR::AggregateCallIR(_))
        || node.nested_expressions().into_iter().any(totals)
}

/// The operands of a call that writes one of them several times, in the order of its SQL.
pub(crate) fn call_reads(node: &ExpressionIR) -> Option<Vec<usize>> {
    let ExpressionIR::CallIR(call) = node else {
        return None;
    };
    match call.callee.as_str() {
        "lpad" => Some(vec![0, 0]),
        "replace" => Some(vec![0, 1, 2, 2]),
        _ => {
            let form = call_form(call, false);
            form.map(|(reads, _)| reads.iter().map(|(_, at)| *at).collect())
        }
    }
}

/// The operands that the SQL of a calendar call or of an operation with a `Duration` writes more than
/// once.
fn again(call: &CallIR, guarded: bool) -> BTreeSet<usize> {
    let mut seen = BTreeSet::new();
    let (reads, _) = call_form(call, guarded).unwrap_or_default();
    let reads = reads.into_iter().map(|(_, at)| at);
    reads.filter(|at| !seen.insert(*at)).collect()
}

/// The parts of `node` that SQLite runs whenever it runs `node`: not a branch, and not what stands
/// behind a test that can decide alone.
fn run(node: &ExpressionIR) -> Vec<&ExpressionIR> {
    let parts = node.nested_expressions().into_iter();
    match node {
        ExpressionIR::AggregateCallIR(n) if n.function == "filtered_sum" => parts.skip(1).collect(),
        ExpressionIR::MembershipIR(_) => parts.take(1).collect(),
        _ => parts.filter(|part| !skips(node, part)).collect(),
    }
}

/// The columns of the one input of a SELECT that SQLite reads whenever it runs `nodes`.
fn columns_run(mut nodes: Vec<&ExpressionIR>) -> BTreeSet<&str> {
    // SQLite runs every aggregate of a group, whatever branch of an output reads it.
    let mut open = nodes.clone();
    while let Some(node) = nodes.pop() {
        nodes.extend(node.nested_expressions());
        if matches!(node, ExpressionIR::AggregateCallIR(_)) {
            open.push(node);
        }
    }
    let mut found = BTreeSet::new();
    while let Some(node) = open.pop() {
        if let Some((_, name)) = field(node) {
            found.insert(name);
        }
        open.extend(run(node));
    }
    found
}

impl Cost {
    const COLUMN: Self = Self {
        plain: 1,
        written: 1,
        depth: 1,
        checks: false,
        finds: false,
        computed: false,
        tests: [1, 0, 0],
    };

    fn sum(costs: impl IntoIterator<Item = Self>) -> Self {
        costs.into_iter().fold(Self::default(), |a, b| Self {
            plain: a.plain.saturating_add(b.plain),
            written: a.written.saturating_add(b.written),
            depth: a.depth.max(b.depth),
            checks: a.checks || b.checks,
            finds: a.finds || b.finds,
            computed: a.computed || b.computed,
            tests: [
                a.tests[0].saturating_add(b.tests[0]),
                a.tests[1].saturating_add(b.tests[1]),
                a.tests[2].max(b.tests[2]),
            ],
        })
    }

    /// `test`: `node` is a condition, or a side of its ANDs and ORs.
    fn of(node: &ExpressionIR, test: bool, column: &dyn Fn(Input<'_>, &str) -> Self) -> Self {
        if let Some((input, name)) = field(node) {
            // A column of a CTE is the expression that it names there.
            let cost = column(input, name);
            let [tests, ..] = cost.tests;
            let read = if tests > 1 { tests } else { 0 };
            return Self {
                plain: cost.written,
                computed: cost.plain > 1,
                tests: [tests, read, read],
                ..cost
            };
        }
        let reads = call_reads(node);
        let children = node.nested_expressions().into_iter();
        // As `_Statement::value_sql` passes it on.
        let tests = |child: &ExpressionIR| match node {
            ExpressionIR::BinaryIR(n) => test && connects(n) && !checked(&n.right),
            ExpressionIR::UnaryIR(n) => test && n.operator == "not",
            ExpressionIR::ConditionalIR(n) => std::ptr::eq(child, &n.condition),
            ExpressionIR::ExistsIR(_) => true,
            _ => false,
        };
        let children = children.map(|child| Self::of(child, tests(child), column));
        let children: Vec<_> = children.collect();
        let below = Self::sum(children.iter().copied());
        // Such a call computes each of its operands once.
        let computed = |at: &usize| children.get(*at).is_some_and(|child| child.computed);
        let staged =
            matches!(node, ExpressionIR::CallIR(call) if again(call, true).iter().any(computed));
        let children = match staged {
            true => vec![Self::COLUMN; children.len()],
            false => children,
        };
        let operands = Self::sum(children.iter().copied()).plain;
        let once = match staged {
            true => below.plain.saturating_add(STAGED),
            false => 1,
        };
        let read =
            reads.map(|reads| Self::sum(reads.iter().filter_map(|at| children.get(*at)).copied()));
        let totals = matches!(node, ExpressionIR::AggregateCallIR(_)) || is_window(node);
        // The CASE of a range that is a value keeps a check of its upper bound from a row.
        let range = |upper: &ExpressionIR| {
            !test && !aggregated(upper) && children.last().is_some_and(|upper| upper.checks)
        };
        let own = checked(node) || matches!(node, ExpressionIR::BetweenIR(n) if range(&n.upper));
        // Its SQL can read both operands in a test first (`_Statement::skips`).
        let first = |n: &BinaryIR| {
            !connects(n)
                && (children[0].checks && can_skip(&n.left, &n.right)
                    || children[1].checks && can_skip(&n.right, &n.left))
        };
        let repeats = if own || totals {
            REPEATS.saturating_mul(operands)
        } else if matches!(node, ExpressionIR::BinaryIR(n) if first(n)) {
            operands
        } else {
            read.map_or(0, |read| read.plain)
        };
        Self {
            plain: read.unwrap_or(below).plain.saturating_add(once),
            written: below.written.saturating_add(repeats).saturating_add(1),
            depth: below.depth + own_levels(node) + 3 * usize::from(staged),
            checks: own || below.checks,
            finds: below.finds || matches!(node, ExpressionIR::ExistsIR(test) if finds(test)),
            computed: below.computed,
            tests: match node {
                ExpressionIR::BinaryIR(n) if matches!(&*n.operator, "and" | "or") => below.tests,
                _ => Self::COLUMN.tests,
            },
        }
    }
}

/// One SELECT of a statement, with the CTEs that it reads.
pub(crate) struct Select<'a> {
    pub relation: &'a RelationIR,
    pub reads: Vec<(Input<'a>, usize)>,
    /// The `any(...)` tests of its expressions, those inside one another too.
    exists: Vec<&'a ExistsIR>,
    /// Its outputs, and what its other clauses write.
    outputs: Vec<&'a ExpressionIR>,
    rest: Vec<&'a ExpressionIR>,
}

/// Whether `node` holds an aggregate or a window.
pub(crate) fn aggregated(node: &ExpressionIR) -> bool {
    matches!(node, ExpressionIR::AggregateCallIR(_))
        || is_window(node)
        || node.nested_expressions().into_iter().any(aggregated)
}

/// Whether each row, but for a LIMIT, is a row of the inputs, with values computed from it alone.
pub(crate) fn row_wise(relation: &RelationIR) -> bool {
    relation.qualify.is_none() && tests_only(relation)
}

/// The same, also with a QUALIFY where no window is left. That is a WHERE of a SELECT around the rest.
fn tests_only(relation: &RelationIR) -> bool {
    let qualify = relation.qualify.iter().map(|test| &test.expression);
    let mut values = (relation.projections.iter().map(|output| &output.expression)).chain(qualify);
    relation.set.is_none()
        && relation.group_keys.is_empty()
        && relation.distinct.is_none()
        && !values.any(aggregated)
}

/// The value that a key of the ORDER BY of `relation` sorts by, also where it names an output.
pub(crate) fn order_value<'a>(relation: &'a RelationIR, key: &'a ExpressionIR) -> &'a ExpressionIR {
    let ExpressionIR::FieldRefIR(read) = key else {
        return key;
    };
    let named = |item: &&Arc<ProjectionIR>| item.name.as_ref() == Some(&read.name);
    (relation.projections.iter().find(named))
        .filter(|_| read.field.is_none())
        .map_or(key, |output| &output.expression)
}

/// How many parts of `condition` SQLite can find rows by for one value after another: the lists, and
/// each `or`, of which it makes one.
fn listed(condition: &ExpressionIR) -> usize {
    (tests(condition).into_iter())
        .filter(|test| match test {
            ExpressionIR::MembershipIR(test) => !test.negated,
            ExpressionIR::BinaryIR(node) => node.operator == "or",
            _ => false,
        })
        .count()
}

/// How a key sorts: whether descending, and whether it puts NULL first.
pub(crate) type Way = (bool, bool);

pub(crate) fn way(direction: OrderDirectionIR, nulls_first: bool) -> Way {
    (direction == OrderDirectionIR::Desc, nulls_first)
}

/// The ORDER BY keys of a DISTINCT over a table for which SQLite 3.53.1 can lose rows
/// (`project_sqlite_sql`: `skipped`): those that can hold NULL and put it elsewhere than an index
/// does. The key has a `+` there, or before an [`early`] end the output, which keeps the order of the
/// index. A Float output adds 0, so SQLite reads no index in its order.
pub(crate) fn null_keys(relation: &RelationIR) -> Vec<&ExpressionIR> {
    (relation.order_by.iter())
        .filter(|item| {
            relation.distinct.is_some() && moves_null(way(item.direction, item.nulls_first))
        })
        .map(|item| order_value(relation, &item.expression))
        .filter(|key| {
            let value = key.value_type();
            value.nullability != NullabilityIR::NonNull && value.canonical_name != "Float"
        })
        .collect()
}

/// Whether a LIMIT can end the SELECT early in the order of an index.
pub(crate) fn early(relation: &RelationIR) -> bool {
    (relation.limit.iter()).any(|limit| limit.value <= EARLY)
}

/// Whether two sort keys can be the same one: no two different fields.
pub(crate) fn same_key(one: &ExpressionIR, other: &ExpressionIR) -> bool {
    match (one, other) {
        (ExpressionIR::FieldRefIR(_), _) | (_, ExpressionIR::FieldRefIR(_)) => is_key(one, other),
        _ => true,
    }
}

/// Whether SQLite keeps the order of the rows for `node`: a window, or an aggregate other than a
/// COUNT, a MIN and a MAX.
fn needs_order(node: &ExpressionIR) -> bool {
    let call = match node {
        ExpressionIR::AggregateCallIR(call) => !matches!(
            call.function.as_str(),
            "count"
                | "count_distinct"
                | "filtered_count"
                | "group_any"
                | "group_all"
                | "min"
                | "max"
        ),
        _ => is_window(node),
    };
    call || node.nested_expressions().into_iter().any(needs_order)
}

/// Whether `and` joins in the test of a HAVING or a QUALIFY one that reads only keys, by which SQLite
/// may leave rows out before it computes their values.
fn reads_keys(test: &ExpressionIR) -> bool {
    tests(test).into_iter().any(|test| !aggregated(test))
}

/// Whether SQLite reads all rows of `relation` before a LIMIT. In the order of a field it may read
/// them by an index, and stop.
pub(crate) fn reads_all(relation: &RelationIR) -> bool {
    let first = relation.order_by.first();
    relation.limit.is_none()
        || first.is_some_and(|item| {
            !matches!(
                order_value(relation, &item.expression),
                ExpressionIR::FieldRefIR(_)
            )
        })
}

pub(crate) fn is_exists(kind: JoinKindIR) -> bool {
    matches!(kind, JoinKindIR::Semi | JoinKindIR::Anti)
}

impl<'a> Select<'a> {
    fn new(relation: &'a RelationIR, ctes: &HashMap<&Arc<SymbolId>, usize>) -> Self {
        let outputs: Vec<_> = (relation.projections.iter())
            .map(|item| &item.expression)
            .collect();
        let rest: Vec<_> = (relation.joins.iter())
            .filter_map(|join| join.condition.as_ref())
            .chain(relation.filter.iter().map(|item| &item.expression))
            .chain(&relation.group_keys)
            .chain(
                (relation.result_predicate.iter())
                    .map(|item| &item.expression)
                    .chain(relation.qualify.iter().map(|item| &item.expression)),
            )
            .chain(relation.order_by.iter().map(|item| &item.expression))
            .collect();
        let mut exists = Vec::new();
        let mut open = [&outputs[..], &rest[..]].concat();
        while let Some(node) = open.pop() {
            if let ExpressionIR::ExistsIR(test) = node {
                exists.push(&**test);
                open.push(&test.predicate);
            } else {
                open.extend(node.nested_expressions());
            }
        }
        let from = if relation.set.is_some() {
            let operands = (0..).map(Input::From).zip(set_reads(relation));
            operands.collect()
        } else if relation.joins.is_empty() {
            vec![(Input::From(0), &relation.source.target)]
        } else {
            let inputs = relation.inputs.iter();
            inputs
                .map(|input| (Input::From(input.ordinal), &input.target))
                .collect()
        };
        let any = exists
            .iter()
            .map(|test| (Input::Any(&test.binding), &test.target));
        let reads = (from.into_iter().chain(any))
            .filter_map(|(input, target)| Some((input, *ctes.get(target)?)))
            .collect();
        Self {
            relation,
            reads,
            exists,
            outputs,
            rest,
        }
    }

    /// Those of a statement, each behind the ones that it reads.
    pub fn all(statement: &'a [Arc<RelationIR>]) -> Vec<Self> {
        let ctes = (statement.iter().enumerate())
            .map(|(at, item)| (&item.symbol, at))
            .collect();
        (statement.iter())
            .map(|item| Self::new(item, &ctes))
            .collect()
    }

    /// Its own conditions.
    fn clauses(&self) -> impl Iterator<Item = &'a ExpressionIR> {
        let relation = self.relation;
        (relation.filter.iter().map(|item| &item.expression))
            .chain((relation.joins.iter()).filter_map(|join| join.condition.as_ref()))
            .chain(
                relation
                    .result_predicate
                    .iter()
                    .map(|item| &item.expression),
            )
            .chain(relation.qualify.iter().map(|item| &item.expression))
    }

    /// Its conditions, with those of its `any(...)` and the outputs that a HAVING or a QUALIFY can
    /// read.
    fn conditions(&self) -> impl Iterator<Item = &'a ExpressionIR> {
        let relation = self.relation;
        (self.clauses())
            .chain(self.exists.iter().map(|test| &test.predicate))
            .chain(
                (self.outputs.iter().copied())
                    .filter(|_| relation.result_predicate.is_some() || relation.qualify.is_some()),
            )
    }

    pub fn cte(&self, input: Input<'_>) -> Option<usize> {
        let read = self.reads.iter().find(|(read, _)| *read == input);
        read.map(|(_, cte)| *cte)
    }

    fn needs_order(&self) -> bool {
        (self.outputs.iter().chain(&self.rest)).any(|node| needs_order(node))
    }

    /// The group keys in whose order SQLite can read the rows of a CTE, each with how that one sorts.
    /// SQLite writes a CTE into its reader and drops an ORDER BY without a LIMIT, but not that of a
    /// CTE that groups, nor where something [`needs_order`]. A set operation that compares its rows it
    /// sorts by each column, NULL first.
    fn sorted(&self, selects: &[Self], materialized: &BTreeSet<usize>) -> Vec<(ExpressionIR, Way)> {
        let ordered = self.needs_order();
        let sorts = |key: &ExpressionIR| {
            let (mut select, mut value) = (self, key);
            loop {
                let (input, name) = field(value)?;
                let cte = select.cte(input)?;
                select = &selects[cte];
                let relation = select.relation;
                if relation.set.as_ref().is_some_and(|set| set.compares()) {
                    return Some(vec![(key.clone(), (false, true))]);
                }
                let named = |item: &&Arc<ProjectionIR>| item.name.as_deref() == Some(name);
                value = &relation.projections.iter().find(named)?.expression;
                let once = materialized.contains(&cte);
                let kept =
                    ordered || once || relation.limit.is_some() || !relation.group_keys.is_empty();
                if kept && !relation.order_by.is_empty() {
                    let ways: Vec<_> = (relation.order_by.iter())
                        .filter(|item| same_key(order_value(relation, &item.expression), value))
                        .map(|item| (key.clone(), way(item.direction, item.nulls_first)))
                        .collect();
                    return Some(ways);
                }
                if once || !select.row_wise() {
                    return None;
                }
            }
        };
        (self.relation.group_keys.iter().filter_map(sorts).flatten()).collect()
    }

    /// How often it reads `cte`. An asof JOIN reads its input and those before it more than once.
    fn times(&self, cte: usize) -> usize {
        let again = |input| {
            let later = |join: &&Arc<JoinIR>| {
                join.latest.is_some() && matches!(input, Input::From(at) if at <= join.target_input)
            };
            usize::from(self.relation.joins.iter().any(|join| later(&join)))
        };
        let reads = self.reads.iter().filter(|(_, read)| *read == cte);
        let reads: usize = reads.map(|(input, _)| 1 + again(*input)).sum();
        // One SELECT for each grouping set.
        reads.saturating_mul(self.relation.grouping_sets.len().max(1))
    }

    /// Whether it groups, totals or compares every row of its one input. SQLite moves a term of the
    /// HAVING that reads no total into the WHERE, and stops early for a LIMIT in the order of a key.
    fn groups_all(&self) -> bool {
        let relation = self.relation;
        let order = || relation.order_by.iter().map(|item| &item.expression);
        relation.joins.is_empty()
            && self.exists.is_empty()
            && relation.filter.is_none()
            && !(relation.result_predicate.iter()).any(|having| reads_keys(&having.expression))
            && (relation.limit.is_none() || order().any(totals))
            && (!relation.group_keys.is_empty()
                || relation.distinct.is_some()
                || self.outputs.iter().any(|output| totals(output)))
    }

    /// Whether a test of its own can fail, so that no row that a CTE leaves out may reach it.
    fn fails(&self) -> bool {
        let relation = self.relation;
        (relation.filter.iter().map(|filter| &filter.expression))
            .chain((relation.joins.iter()).filter_map(|join| join.condition.as_ref()))
            .any(checked)
            || (!self.exists.is_empty()
                && (self.outputs.iter().chain(&self.rest)).any(|node| checked(node)))
    }

    /// The columns that its tests read. SQLite can run them before the tests of a CTE that it takes
    /// in, and computes the outputs only for the rows that pass both.
    fn tested(&self) -> Vec<(Input<'_>, &str)> {
        let relation = self.relation;
        let mut open: Vec<_> = (relation.filter.iter().map(|item| &item.expression))
            .chain(
                relation
                    .result_predicate
                    .iter()
                    .map(|item| &item.expression),
            )
            .chain(
                relation
                    .joins
                    .iter()
                    .filter_map(|join| join.condition.as_ref()),
            )
            .chain(self.exists.iter().map(|test| &test.predicate))
            .collect();
        let hops = relation.joins.iter().flat_map(|join| &join.hops);
        let keys = hops.flat_map(|hop| &hop.equalities);
        let mut found: Vec<_> = (keys.flat_map(|test| [&test.left, &test.right]))
            .chain(
                relation
                    .joins
                    .iter()
                    .filter_map(|join| join.latest.as_ref()),
            )
            .filter_map(|read| {
                let field = read.field.as_ref()?;
                Some((Input::From(field.input.unwrap_or(0)), &*field.name))
            })
            .collect();
        while let Some(node) = open.pop() {
            found.extend(field(node));
            open.extend(node.nested_expressions());
        }
        found
    }

    /// Whether it tests its rows.
    fn tests_rows(&self) -> bool {
        let relation = self.relation;
        relation.filter.is_some()
            || relation.result_predicate.is_some()
            || !relation.joins.is_empty()
            || !self.exists.is_empty()
    }

    /// The columns of its FROM that SQLite computes for every row, where it computes `outputs` for
    /// each row of this SELECT, and `once` where it computes the SELECT once. None where it may
    /// leave rows of that unread.
    fn every_row(&self, outputs: &BTreeSet<&str>, once: bool) -> Option<BTreeSet<&'a str>> {
        let relation = self.relation;
        let single = relation.group_keys.is_empty() && !self.outputs.iter().any(|x| totals(x));
        let having = relation
            .result_predicate
            .iter()
            .map(|item| &item.expression);
        let qualify = relation.qualify.iter().map(|item| &item.expression);
        let keys = having.chain(qualify).any(reads_keys);
        let read = match &relation.filter {
            _ if !reads_all(relation) || keys => return None,
            // The tests stand in the author's order, and the rows that pass them read the rest.
            Some(filter) => tests(&filter.expression).into_iter().take(1).collect(),
            // It sorts by the keys of every row, and computes the outputs of those that it may keep,
            // but those of every row in a CTE that is MATERIALIZED.
            None if relation.limit.is_some() && single && !once => (relation.order_by.iter())
                .map(|item| order_value(relation, &item.expression))
                .collect(),
            None => (relation.projections.iter())
                .filter(|item| {
                    item.name
                        .as_deref()
                        .is_some_and(|name| outputs.contains(name))
                })
                .map(|item| &item.expression)
                .chain(self.rest.iter().copied())
                .collect(),
        };
        Some(columns_run(read))
    }

    /// The inputs with a LIMIT that a JOIN keeps from being the first one that SQLite reads. It
    /// computes such a relation once, before it reads the others.
    fn limited(&self, selects: &[Self]) -> Vec<usize> {
        let joins = &self.relation.joins;
        let later = |input: &Input<'_>| {
            let Input::From(at) = *input else {
                return false;
            };
            joins.iter().any(|join| match join.kind {
                JoinKindIR::Left | JoinKindIR::Cross => join.target_input == at,
                JoinKindIR::Right | JoinKindIR::Full => join.target_input >= at,
                _ => false,
            })
        };
        (self.reads.iter())
            .filter(|(input, cte)| selects[*cte].relation.limit.is_some() && later(input))
            .map(|(_, cte)| *cte)
            .collect()
    }

    /// Whether an aggregate reads one of `columns`, those of its one input, that holds a test.
    fn totals_test(&self, columns: &HashMap<String, Cost>) -> bool {
        let nodes = self.outputs.iter().chain(&self.rest);
        let mut open: Vec<_> = nodes.map(|node| (*node, false)).collect();
        while let Some((node, inside)) = open.pop() {
            let read = field(node).filter(|_| inside);
            if read.is_some_and(|(_, name)| columns.get(name).is_some_and(|cost| cost.finds)) {
                return true;
            }
            let inside = inside || matches!(node, ExpressionIR::AggregateCallIR(_));
            open.extend(
                node.nested_expressions()
                    .into_iter()
                    .map(|node| (node, inside)),
            );
        }
        false
    }

    /// Whether each row is a row of the inputs, with values computed from it alone.
    pub fn row_wise(&self) -> bool {
        row_wise(self.relation) && self.relation.limit.is_none()
    }

    /// Whether SQLite writes it into its reader.
    fn inlines(&self) -> bool {
        tests_only(self.relation) && self.relation.limit.is_none()
    }

    /// The CTEs that its FROM or its set operation reads, by input.
    fn inputs(&self) -> Vec<(usize, usize)> {
        let joins = &self.relation.joins;
        let exists = |at: usize| at > 0 && joins.get(at - 1).is_some_and(|x| is_exists(x.kind));
        (self.reads.iter())
            .filter_map(|(input, cte)| match input {
                Input::From(at) => Some((usize::try_from(*at).ok()?, *cte)),
                Input::Any(_) => None,
            })
            .filter(|(at, _)| !exists(*at))
            .collect()
    }

    /// Whether SQLite moves its inputs among those of the reader that it writes it into.
    pub fn joins_freely(&self) -> bool {
        let outer = |kind| matches!(kind, JoinKindIR::Right | JoinKindIR::Full);
        self.row_wise() && !self.relation.joins.iter().any(|join| outer(join.kind))
    }

    /// Whether SQLite runs a test of the reader in it.
    pub fn takes_tests(&self) -> bool {
        let relation = self.relation;
        relation.set.is_none()
            && relation.group_keys.is_empty()
            && relation.qualify.is_none()
            && relation.limit.is_none()
            && !self.outputs.iter().any(|output| aggregated(output))
    }

    /// Whether SQLite joins a test of the reader to its conditions, or to those of its operands.
    pub fn joins_tests(&self) -> bool {
        self.relation.limit.is_none()
            && self.relation.group_keys.is_empty()
            && !self.outputs.iter().any(|output| totals(output))
    }

    /// The value of its output `name`. None for a set operation, whose operands compute it.
    pub fn output(&self, name: &str) -> Option<&'a ExpressionIR> {
        if self.relation.set.is_some() {
            return None;
        }
        let named = |item: &&Arc<ProjectionIR>| item.name.as_deref() == Some(name);
        let output = self.relation.projections.iter().find(named)?;
        Some(&output.expression)
    }

    /// The table or CTE that its FROM reads as `input`.
    pub fn target(&self, input: i64) -> Option<&'a Arc<SymbolId>> {
        let relation = self.relation;
        if relation.joins.is_empty() {
            return (input == 0).then_some(&relation.source.target);
        }
        let read = relation.inputs.iter().find(|read| read.ordinal == input)?;
        Some(&read.target)
    }

    /// Whether SQLite writes it into any reader: a SELECT of one table without an order, but not a
    /// VALUES.
    fn merges(&self, sources: &Sources) -> bool {
        self.row_wise() && self.relation.order_by.is_empty() && !is_values(self.relation, sources)
    }

    /// The tables of the FROM, and the rows beside an asof JOIN.
    fn tables(&self) -> usize {
        self.relation.inputs.len().max(1) + asof_rows(self.relation)
    }

    /// The tests by which it finds the rows of an input: those of a JOIN, and of an `EXISTS`.
    fn tests(&self) -> impl Iterator<Item = (Input<'a>, JoinKindIR, Vec<Equality>)> {
        let joins = (self.relation.joins.iter()).map(|join| {
            // An asof JOIN of either kind finds the last time of the earlier rows by their keys.
            let asof = join.latest.is_some();
            let kind = if asof { JoinKindIR::Inner } else { join.kind };
            (Input::From(join.target_input), kind, joined(join))
        });
        let exists = self.exists.iter().map(|test| {
            let found = equalities(&test.predicate);
            (Input::Any(&test.binding), JoinKindIR::Semi, found)
        });
        joins.chain(exists)
    }
}

/// What the reader of a CTE gets that SQLite writes the CTE into.
struct Inlined {
    columns: HashMap<String, Cost>,
    /// Its clauses, which SQLite joins to those of the reader by ANDs, and their number.
    clauses: (Cost, usize),
    tables: usize,
    /// Each of its rows is a row of its inputs, so SQLite can write it into a reader that groups
    /// them.
    row_wise: bool,
    /// Its rows need more than one pass over one table.
    work: bool,
    /// It joins CTEs that SQLite would pair with those of the reader. Or it holds an asof JOIN,
    /// before which SQLite would put the other inputs of the reader, and pair them with the
    /// earlier rows.
    pairs: bool,
    /// It leaves out rows for which a check of the reader could fail.
    drops: bool,
    /// An `EXISTS` of one of its values finds the rows of a CTE by a value of the row.
    tests: bool,
}

/// What the SQL of a value holds, with that of the columns of CTEs that SQLite writes into it.
#[derive(Clone, Copy, Default)]
pub(crate) struct Holds {
    pub check: bool,
    /// A subquery of the row: an `any(...)`, a call over its operands ([`Ctes::recomputes`]),
    /// or a column whose `and` or `or` has a right side in a subquery ([`guards`]).
    pub stage: bool,
    /// A column of a CTE that SQLite does not write into every reader, or an output that a QUALIFY
    /// tests. SQLite takes the tests of the reader into such a relation, the last one first.
    taken: bool,
    /// A column that SQLite computes at each place where a reader writes it.
    computed: bool,
    /// Such a column, or one that is a constant: no column of a table.
    derived: bool,
    /// A subquery of the row that SQLite does not see: that of a call over its operands, or one that
    /// comes in with a column.
    pub unseen: bool,
    /// A column whose value SQLite reads as a part that [`copied`] finds.
    copied: bool,
    /// The `or`s, those that come in with a column too. A chain of them is one.
    ors: usize,
}

impl Holds {
    fn of(node: &ExpressionIR, columns: &Recomputed) -> Self {
        if let Some(read) = column(node) {
            return columns.get(&read).copied().unwrap_or_default();
        }
        let hidden = matches!(node, ExpressionIR::CallIR(call) if recomputes(call, true, columns));
        let own = Self {
            check: fails(node),
            stage: hidden,
            unseen: hidden,
            ors: usize::from(is_or(node)),
            ..Self::default()
        };
        let parts = node.nested_expressions().into_iter();
        let of = |part: &ExpressionIR| match node {
            ExpressionIR::ConditionalIR(n) if std::ptr::eq(part, &n.condition) => {
                Self::part(part, columns)
            }
            _ => Self::of(part, columns),
        };
        let all = parts.map(of).fold(own, Self::or);
        let chained = (node.nested_expressions().into_iter())
            .filter(|part| is_or(node) && is_or(part))
            .count();
        let exists = matches!(node, ExpressionIR::ExistsIR(_));
        Self {
            stage: exists || all.stage,
            unseen: all.unseen && !exists,
            copied: false,
            ors: all.ors.saturating_sub(chained),
            ..all
        }
    }

    /// Those of `test`, a condition or a part of one, whose own ORs do not count. One whose right side
    /// has a check of its own is a CASE.
    fn part(test: &ExpressionIR, columns: &Recomputed) -> Self {
        match test {
            ExpressionIR::BinaryIR(node) if connects(node) && !checked(&node.right) => {
                Self::part(&node.left, columns).or(Self::part(&node.right, columns))
            }
            ExpressionIR::UnaryIR(node) if node.operator == "not" => {
                Self::part(&node.operand, columns)
            }
            _ => Self::of(test, columns),
        }
    }

    /// Those of an output `value` as a column of the reader. `merged`: of one of [`written`].
    fn output(value: &ExpressionIR, columns: &Recomputed, merged: bool) -> Self {
        let mut own = Self::of(value, columns);
        own.stage |= merged && guards(value, columns);
        Self {
            unseen: own.unseen || own.stage,
            copied: copied(value, columns),
            ..own
        }
    }

    /// Those of a column that SQLite computes before the reader, but by which it can test the rows
    /// of the relation: a key of a window, or one of the rows that a set or a DISTINCT compares.
    fn before(self) -> Self {
        Self {
            taken: true,
            unseen: self.unseen,
            copied: self.copied,
            ors: self.ors,
            ..Self::default()
        }
    }

    /// Whether SQLite would run a check of a later part of a condition before a part with it.
    /// `left`: of the `on` of a LEFT JOIN. SQLite may build an index for that, which holds only the
    /// rows that pass the parts over columns of the table alone.
    pub fn overtaken(self, left: bool) -> bool {
        self.stage || self.taken || left && self.derived
    }

    fn or(self, other: Self) -> Self {
        Self {
            check: self.check || other.check,
            stage: self.stage || other.stage,
            taken: self.taken || other.taken,
            computed: self.computed || other.computed,
            derived: self.derived || other.derived,
            unseen: self.unseen || other.unseen,
            copied: self.copied || other.copied,
            ors: self.ors.saturating_add(other.ors),
        }
    }
}

/// The columns of the CTEs that SQLite computes with their reader, and those by which it can test
/// the rows of others.
type Recomputed = HashMap<(Option<Arc<SymbolId>>, String), Holds>;

/// The relation and the name of a column that `node` reads. An output that a QUALIFY tests has no
/// relation.
fn column(node: &ExpressionIR) -> Option<(Option<Arc<SymbolId>>, String)> {
    match node {
        ExpressionIR::FieldRefIR(read) => Some(match &read.field {
            Some(field) => (Some(field.owner.clone()?), field.name.clone()),
            None => (None, read.name.clone()),
        }),
        ExpressionIR::AnyFieldIR(read) => Some((Some(read.relation.clone()), read.name.clone())),
        _ => None,
    }
}

/// Whether `node` is an `and` or an `or`.
fn connects(node: &BinaryIR) -> bool {
    matches!(node.operator.as_str(), "and" | "or")
}

/// Whether `node` reads a column with a check, which SQLite then computes with it. It computes one
/// of an aggregate or a window before, and one of an `EXISTS` in a subquery.
fn reads_check(node: &ExpressionIR, columns: &Recomputed) -> bool {
    fn reads(node: &ExpressionIR, columns: &Recomputed) -> bool {
        match column(node) {
            Some(read) => columns.get(&read).is_some_and(|held| held.check),
            None if matches!(node, ExpressionIR::ExistsIR(_)) => false,
            None => (node.nested_expressions().into_iter()).any(|node| reads(node, columns)),
        }
    }
    !columns.is_empty() && !aggregated(node) && reads(node, columns)
}

/// Whether an output `node` of one of [`written`] has a side of its ANDs and ORs in a subquery, as
/// `_Statement::value_sql` writes it.
fn guards(node: &ExpressionIR, columns: &Recomputed) -> bool {
    match node {
        ExpressionIR::BinaryIR(n) if connects(n) && !checked(&n.right) => {
            reads_check(&n.right, columns) || guards(&n.left, columns) || guards(&n.right, columns)
        }
        ExpressionIR::UnaryIR(n) if n.operator == "not" => guards(&n.operand, columns),
        _ => false,
    }
}

/// Whether `test` can be a part of a condition that an index could serve. Where SQLite finds the rows
/// of an `OR` by several indexes, it writes each other such part into every branch, but none in
/// which it sees a subquery: it writes a subquery once, and reads the row there in the index of the
/// first branch.
fn copied(test: &ExpressionIR, columns: &Recomputed) -> bool {
    // An index can hold an expression too.
    let finds = |side| last_input(side).is_some() && !Holds::of(side, columns).unseen;
    match test {
        ExpressionIR::BinaryIR(node) => match node.operator.as_str() {
            "and" => copied(&node.left, columns) || copied(&node.right, columns),
            operator => operator == "or",
        },
        ExpressionIR::ComparisonIR(_)
        | ExpressionIR::BetweenIR(_)
        | ExpressionIR::MembershipIR(_) => test.nested_expressions().into_iter().any(finds),
        ExpressionIR::CallIR(call) if call.callee == "same_value" => {
            call.arguments.iter().any(finds)
        }
        _ => {
            let read = column(test).and_then(|read| columns.get(&read));
            read.is_some_and(|held| held.copied)
        }
    }
}

fn is_or(node: &ExpressionIR) -> bool {
    matches!(node, ExpressionIR::BinaryIR(test) if test.operator == "or")
}

/// [`Ctes::recomputes`] over these `columns`.
fn recomputes(call: &CallIR, guarded: bool, columns: &Recomputed) -> bool {
    fn reads(node: &ExpressionIR, columns: &Recomputed) -> bool {
        column(node).is_some_and(|read| columns.get(&read).is_some_and(|held| held.computed))
            || (node.nested_expressions().into_iter()).any(|node| reads(node, columns))
    }
    !columns.is_empty()
        && (again(call, guarded).iter())
            .filter_map(|at| call.arguments.get(*at))
            .any(|operand| reads(operand, columns))
}

/// Where the condition being written stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The WHERE or the HAVING of a SELECT.
    Own,
    /// The `on` of one of its JOINs.
    On,
    /// An `any(...)`.
    Any,
    /// That of a semi JOIN of this input, which stands in the WHERE.
    Semi(i64),
    /// The QUALIFY, over the SELECT without it.
    Derived,
}

/// The inputs of a SELECT by which a test can lose the partners of a RIGHT or FULL JOIN. SQLite 3.39
/// to 3.53.4 copies each test that an index could serve into the branches of an `or` in an earlier
/// `on`, or in the WHERE of a relation that it writes into an earlier JOIN. The rows that it leaves out
/// there never reach that JOIN, which gives their partners as rows without one. So a test that holds
/// where the inputs are NULL finds these too.
#[derive(Clone)]
struct Forgotten<'a> {
    /// Its own before the last such JOIN, if SQLite can find the rows of one of them by an `or`.
    before: i64,
    /// Those that read a CTE with such inputs into which SQLite writes a test.
    read: Vec<Input<'a>>,
}

impl<'a> Forgotten<'a> {
    fn is_empty(&self) -> bool {
        self.before == 0 && self.read.is_empty()
    }

    /// Those of each SELECT of the statement.
    fn all(selects: &[Select<'a>], materialized: &BTreeSet<usize>) -> Vec<Self> {
        let mut found: Vec<Self> = Vec::new();
        // Those of one input whose WHERE brings an `or` into the JOIN that reads them.
        let mut split: Vec<bool> = Vec::new();
        for (at, select) in selects.iter().enumerate() {
            let joins = &select.relation.joins;
            let brings = |input: i64| {
                (select.cte(Input::From(input)))
                    .is_some_and(|cte| cte < at && !materialized.contains(&cte) && split[cte])
            };
            let outer =
                |join: &Arc<JoinIR>| matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full);
            let last = joins.iter().rposition(outer).unwrap_or(0);
            let own = joins[..last].iter().any(|join| {
                (join.condition.iter().flat_map(tests)).any(is_or) || brings(join.target_input)
            });
            let takes = |cte: usize| {
                cte < at
                    && !materialized.contains(&cte)
                    && selects[cte].relation.limit.is_none()
                    && !found[cte].is_empty()
            };
            let read = (select.reads.iter())
                .filter(|(_, cte)| takes(*cte))
                .map(|(input, _)| *input)
                .collect();
            let filter = (select.relation.filter.iter()).map(|filter| &filter.expression);
            let alone = joins.is_empty() && (filter.flat_map(tests).any(is_or) || brings(0));
            split.push(alone);
            found.push(Self {
                before: if own { joins[last].target_input } else { 0 },
                read,
            });
        }
        found
    }
}

/// A column by the SELECT that reads its table or computes it, its input there and its name.
type Base<'a> = (usize, Option<Input<'a>>, &'a str);

/// The column that the field `name` of `input` of the SELECT `at` passes on.
fn base<'a>(
    selects: &[Select<'a>],
    mut at: usize,
    mut input: Input<'a>,
    mut name: &'a str,
) -> Base<'a> {
    loop {
        let Some(cte) = selects.get(at).and_then(|select| select.cte(input)) else {
            return (at, Some(input), name);
        };
        match selects[cte].output(name).and_then(field) {
            Some(below) => (at, (input, name)) = (cte, below),
            None => return (cte, None, name),
        }
    }
}

/// The columns for which SQLite can write a constant: those of a CTE that read no other column, and
/// those that a test equates with such a value.
fn constants<'a>(selects: &[Select<'a>]) -> BTreeSet<Base<'a>> {
    let mut found = BTreeSet::new();
    loop {
        let before = found.len();
        for (at, select) in selects.iter().enumerate() {
            let fixed = |value: &'a ExpressionIR| {
                let given = |input, name| found.contains(&base(selects, at, input, name));
                !aggregated(value) && !waits(value, &given)
            };
            let mut more: Vec<_> = (select.relation.projections.iter())
                .filter(|item| fixed(&item.expression))
                .filter_map(|item| Some((at, None, item.name.as_deref()?)))
                .collect();
            let any = select.exists.iter().map(|test| &test.predicate);
            for [left, right] in (select.clauses().chain(any).flat_map(tests)).filter_map(sides) {
                for (own, value) in [(left, right), (right, left)] {
                    if let Some((input, name)) = field(own)
                        && fixed(value)
                    {
                        more.push(base(selects, at, input, name));
                    }
                }
            }
            found.extend(more);
        }
        if found.len() == before {
            return found;
        }
    }
}

/// Whether SQLite can run `test` only once it has read a column that is not `own`, as those are for which
/// it writes a constant. Each branch of an `or` has to say so, for SQLite leaves out one that it can
/// decide by itself. It knows that a field which the file declares NOT NULL is no NULL, and drops what
/// stands beside a 0 in an `and`.
fn waits<'a>(test: &'a ExpressionIR, own: &dyn Fn(Input<'a>, &'a str) -> bool) -> bool {
    let more = |test: &'a ExpressionIR| waits(test, own);
    match test {
        ExpressionIR::IsNullIR(_) => false,
        // Beside its test it lists each field of the row around it that this reads.
        ExpressionIR::ExistsIR(any) => more(&any.predicate),
        _ if folded(test).is_some() => false,
        ExpressionIR::BinaryIR(node) if node.operator == "or" => {
            more(&node.left) && more(&node.right)
        }
        _ => match field(test) {
            Some((input, name)) => !own(input, name),
            None => test.nested_expressions().into_iter().any(more),
        },
    }
}

/// A column by the place of its SELECT, its input there and its name.
type Column<'a> = (usize, Input<'a>, &'a str);

/// The outputs of a SELECT that its own QUALIFY reads, as an input of it.
const OUTPUTS: Input<'static> = Input::From(-1);

/// The column that `node` is, also one of the [`OUTPUTS`].
fn read(node: &ExpressionIR) -> Option<(Input<'_>, &str)> {
    field(node).or_else(|| match node {
        ExpressionIR::FieldRefIR(read) if read.field.is_none() => Some((OUTPUTS, &*read.name)),
        _ => None,
    })
}

/// A statement of which SQLite computes the CTEs `once` by themselves. It can find the rows of the `looped`
/// inputs by a list, and `listed` CTEs bring one into such a JOIN.
struct Conditions<'s, 'a> {
    selects: &'s [Select<'a>],
    once: &'s BTreeSet<usize>,
    looped: &'s [Vec<(i64, bool)>],
    listed: &'s BTreeSet<usize>,
    forgotten: &'s [Forgotten<'a>],
}

/// What stands in a statement, as [`Conditions`] gives it.
#[derive(Clone, Copy)]
enum Node<'a> {
    Value(&'a ExpressionIR),
    /// The same in a call that the SQL adds: a CAST of an Int beside a Float, or a COALESCE in the tests of
    /// a `looped` input ([`filled`](crate::sql::sqlite_relations)).
    Within(&'a ExpressionIR),
    /// The column that an operand of a set operation gives, or the NULL that it has there.
    Column(Input<'a>, &'a str),
    Null,
}

impl<'a> Statement for Conditions<'_, 'a> {
    type Input = Input<'a>;
    type Name = &'a str;
    type Node = Node<'a>;

    fn selects(&self) -> Vec<[Vec<Node<'a>>; 2]> {
        let of = |(at, select): (usize, &Select<'a>)| {
            let relation = select.relation;
            let node = |filled| match filled {
                true => Node::Within,
                false => Node::Value,
            };
            let looped = |input| self.looped[at].iter().any(|(own, _)| *own == input);
            let on = (relation.joins.iter())
                .filter_map(|join| join.condition.as_ref().map(node(looped(join.target_input))));
            let filter = relation.filter.iter().map(|filter| &filter.expression);
            let having = relation
                .result_predicate
                .iter()
                .map(|test| &test.expression);
            let qualify = relation.qualify.iter().map(|test| &test.expression);
            let tests = (filter.map(node(self.listed.contains(&at))))
                .chain(on)
                .chain(having.chain(qualify).map(Node::Value));
            let values = (select.outputs.iter().copied())
                .chain(&relation.group_keys)
                .chain(relation.order_by.iter().map(|item| &item.expression));
            [tests.collect(), values.map(Node::Value).collect()]
        };
        self.selects.iter().enumerate().map(of).collect()
    }

    fn column(&self, at: usize, node: &Node<'a>) -> Option<Column<'a>> {
        let (input, name) = match *node {
            Node::Value(value) => read(value)?,
            Node::Column(input, name) => (input, name),
            _ => return None,
        };
        Some((at, input, name))
    }

    fn operands(&self, node: &Node<'a>) -> Vec<Node<'a>> {
        match *node {
            // Its captures name fields of its test once more.
            Node::Value(ExpressionIR::ExistsIR(test)) => vec![Node::Value(&test.predicate)],
            Node::Value(value) => {
                let operands = value.nested_expressions();
                let tag = is_test(value)
                    .then(|| read_as(operands.iter().copied()))
                    .flatten();
                let of = |operand| match floated(operand, tag) {
                    true => Node::Within(operand),
                    false => Node::Value(operand),
                };
                operands.into_iter().map(of).collect()
            }
            Node::Within(value) => vec![Node::Value(value)],
            Node::Column(..) | Node::Null => Vec::new(),
        }
    }

    fn role(&self, node: &Node<'a>) -> Role {
        let Node::Value(value) = *node else {
            return Role::Computes;
        };
        match value {
            ExpressionIR::BinaryIR(node) if node.operator == "and" => Role::And,
            ExpressionIR::BinaryIR(node) if node.operator == "or" => Role::Or,
            ExpressionIR::UnaryIR(node) if node.operator == "not" => Role::Or,
            ExpressionIR::ExistsIR(_) => Role::Asks,
            ExpressionIR::ComparisonIR(test) if test.operator.ends_with("like") => Role::Computes,
            _ if sides(value).is_some() => Role::Equal,
            ExpressionIR::IsNullIR(_) => Role::Null,
            ExpressionIR::ComparisonIR(_)
            | ExpressionIR::BetweenIR(_)
            | ExpressionIR::MembershipIR(_) => Role::Tests,
            _ => Role::Computes,
        }
    }

    fn given(&self, &(at, input, name): &Column<'a>) -> Values<Self> {
        let open = |cte: &usize| !self.once.contains(cte) && self.selects[*cte].joins_tests();
        let below = match input == OUTPUTS {
            true => Some(at),
            false => self.selects[at].cte(input).filter(open),
        };
        let Some(at) = below else {
            return Vec::new();
        };
        let (select, relation) = (&self.selects[at], self.selects[at].relation);
        let Some(set) = &relation.set else {
            let value = select.output(name).filter(|value| !aggregated(value));
            return value
                .map(|value| (at, Node::Value(value)))
                .into_iter()
                .collect();
        };
        let fields = &relation.row_schema.fields;
        let place = fields.iter().position(|own| own.name == name);
        let of = |(input, operand): (i64, &'a SetOperandIR)| {
            let own = place.and_then(|place| operand.columns.get(place)?.as_ref());
            let own = own.map(|own| Node::Column(Input::From(input), &own.name));
            (at, own.unwrap_or(Node::Null))
        };
        (0..).zip(&set.operands).map(of).collect()
    }

    /// As [`Ctes::forgets`] finds it.
    fn hides(&self, at: usize) -> bool {
        !self.forgotten[at].is_empty()
    }
}

/// The CTEs of one statement.
#[derive(Default)]
pub(crate) struct Ctes<'a> {
    selects: Vec<Select<'a>>,
    columns: Columns,
    expected: Expected,
    /// Those that SQLite computes once, before anything reads them.
    materialized: BTreeSet<usize>,
    /// Those of one input that join one row more ([`keep_rows`]).
    joined: BTreeSet<usize>,
    /// The computed columns of each that a reader finds rows by.
    casts: Vec<BTreeSet<String>>,
    recomputed: Recomputed,
    /// Those of [`written`].
    merged: BTreeSet<usize>,
    /// The INNER JOINs of each SELECT that are written as CROSS JOIN, by input. The statement's
    /// own SELECT is the last.
    behind: Vec<JoinOrder>,
    /// The group keys of each SELECT in whose order SQLite can read the rows of a CTE.
    sorted: Vec<Vec<(ExpressionIR, Way)>>,
    /// The inputs of the outer JOINs of each SELECT whose rows SQLite can find by a list, and whether
    /// by a second one too.
    looped: Vec<Vec<(i64, bool)>>,
    /// Those of which SQLite writes a list into an outer JOIN that finds rows by another too.
    listed: BTreeSet<usize>,
    /// The `or`s in the conditions of the statement, whose rows SQLite can find by several indexes.
    ors: usize,
    /// Of each SELECT, whether SQLite joins its conditions with those of a CTE of which one holds a
    /// check, and whether one of them all does.
    failing: Vec<(bool, bool)>,
    /// By which inputs of each SELECT a test can lose rows ([`Self::forgets`]), and the [`constants`]
    /// where there are such inputs.
    forgotten: Vec<Forgotten<'a>>,
    constants: BTreeSet<Base<'a>>,
    /// The columns whose constants SQLite must carry nowhere, and those that a CTE gives as constants
    /// ([`sqlite_constants::called`]).
    called: [BTreeSet<Column<'a>>; 2],
}

impl<'a> Ctes<'a> {
    /// Of a statement whose CTEs are all of `statement` but the last, each after those it reads.
    /// `stages`: those of the rows that the next relation reads (`staged`). SQLite computes such a
    /// CTE by itself where its reader needs each column that can fail or holds an `any(...)` for
    /// every row.
    pub fn of(
        statement: &'a [Arc<RelationIR>],
        file: File<'_>,
        stages: &BTreeSet<usize>,
        alone: &Alone,
    ) -> Self {
        let sources = file.sources;
        let selects = Select::all(statement);
        let columns = Columns::of(&selects, sources);
        let mut materialized = materialized(&selects, &columns, stages, alone);
        let once = &materialized | &selects.iter().flat_map(|s| s.limited(&selects)).collect();
        let whole = whole(&selects, &once);
        let stored = |at: usize| {
            let (rows, reader) = (&selects[at], &selects[at + 1]);
            let once = once.contains(&(at + 1));
            let read = whole
                .get(&(at + 1))
                .and_then(|outputs| reader.every_row(outputs, once));
            read.is_some_and(|read| {
                (rows.relation.projections.iter()).all(|output| {
                    let value = &output.expression;
                    let below = field(value).and_then(|(input, _)| rows.cte(input));
                    below.is_some_and(|cte| materialized.contains(&cte))
                        || !columns.is_heavy(rows, value)
                        || (output.name.as_deref()).is_some_and(|name| read.contains(name))
                })
            })
        };
        let once: Vec<_> = stages.iter().copied().filter(|at| stored(*at)).collect();
        materialized.extend(once);
        let mut casts = columns.casts(&selects);
        let joined = keep_rows(&selects, &mut materialized, &mut casts);
        let merged = written(&selects, sources, &materialized);
        let recomputed = recomputed(&selects, sources, &materialized, &merged);
        let ors = (selects.iter().flat_map(Select::conditions))
            .map(|test| Holds::of(test, &recomputed).ors)
            .sum();
        // How many lists each CTE has that SQLite writes into its reader. None for one that it does not.
        let mut lists: Vec<Option<usize>> = Vec::new();
        for (at, select) in selects.iter().enumerate() {
            let whole = materialized.contains(&at)
                || !select.row_wise()
                || !select.relation.joins.is_empty();
            let below = select.cte(Input::From(0)).and_then(|cte| lists[cte]);
            let own = select.relation.filter.iter();
            let own = own.map(|filter| listed(&filter.expression)).sum::<usize>();
            lists.push((!whole).then(|| own + below.unwrap_or(0)));
        }
        let mut looped = Vec::new();
        let mut chained = BTreeSet::new();
        for select in &selects {
            let mut found = Vec::new();
            for join in &select.relation.joins {
                if !matches!(join.kind, JoinKindIR::Left | JoinKindIR::Full) {
                    continue;
                }
                let mut below = select.cte(Input::From(join.target_input));
                let count = join.condition.as_ref().map_or(0, listed)
                    + below.and_then(|cte| lists[cte]).unwrap_or(0);
                if count > 0 {
                    found.push((join.target_input, count > 1));
                }
                while let Some(cte) = below.filter(|cte| count > 1 && lists[*cte].is_some()) {
                    chained.insert(cte);
                    below = selects[cte].cte(Input::From(0));
                }
            }
            looped.push(found);
        }
        let mut failing: Vec<(bool, bool)> = Vec::new();
        for select in &selects {
            let joins = |cte: &usize| !materialized.contains(cte) && selects[*cte].joins_tests();
            let below = (select.reads.iter()).any(|(_, cte)| joins(cte) && failing[*cte].1);
            let mut tests = (select
                .relation
                .filter
                .iter()
                .map(|filter| &filter.expression))
            .chain(
                select
                    .relation
                    .joins
                    .iter()
                    .flat_map(|join| &join.condition),
            );
            let own = tests.any(|test| Holds::of(test, &recomputed).check);
            failing.push((below, below || own));
        }
        let expected = Expected::of(&selects, &materialized);
        let plan = Plan {
            selects: &selects,
            columns: &columns,
            expected: &expected,
            once: &materialized,
        };
        let forgotten = Forgotten::all(&selects, &materialized);
        let constants = match forgotten.iter().any(|inputs| inputs.before > 0) {
            true => constants(&selects),
            false => BTreeSet::new(),
        };
        Self {
            called: sqlite_constants::called(&Conditions {
                selects: &selects,
                once: &materialized,
                looped: &looped,
                listed: &chained,
                forgotten: &forgotten,
            }),
            forgotten,
            constants,
            looped,
            listed: chained,
            sorted: (selects.iter())
                .map(|select| select.sorted(&selects, &materialized))
                .collect(),
            merged,
            recomputed,
            casts,
            behind: plan.behind(file),
            materialized,
            joined,
            expected,
            columns,
            selects,
            ors,
            failing,
        }
    }

    /// Whether SQLite joins the conditions of the SELECT `at` with those of a CTE of which one holds
    /// a check, and whether one of them all does.
    pub fn failing(&self, at: usize) -> (bool, bool) {
        self.failing.get(at).copied().unwrap_or_default()
    }

    /// Whether another test reads the column that this one compares with a constant.
    pub fn guards(&self, at: usize, column: &ExpressionIR) -> bool {
        let Some(column) = field(column) else {
            return true;
        };
        guard_column(
            &self.selects[at],
            column,
            |select| select.clauses().collect(),
            |select, input| {
                let at = select.cte(input)?;
                (!self.is_materialized(at)).then(|| &self.selects[at])
            },
            |select, name| select.output(name),
            |node| field(node),
            |node| node.nested_expressions(),
        )
    }

    /// Whether SQLite must carry the constant nowhere that a condition of the SELECT `at` compares `column`
    /// with ([`sqlite_constants::called`]).
    pub fn calls(&self, at: usize, column: &ExpressionIR) -> bool {
        read(column).is_some_and(|(input, name)| self.called[0].contains(&(at, input, name)))
    }

    /// Whether SQLite can take `value` of the SELECT `at` for a constant, also by a column of a CTE.
    pub fn gives(&self, at: usize, value: &ExpressionIR) -> bool {
        let conditions = Conditions {
            selects: &self.selects,
            once: &self.materialized,
            looped: &self.looped,
            listed: &self.listed,
            forgotten: &self.forgotten,
        };
        sqlite_constants::fixed(&conditions, at, &Node::Value(value), &self.called[1])
    }

    /// Whether a condition of the relation `target` holds a check.
    pub fn fails_in(&self, target: &Arc<SymbolId>) -> bool {
        let at = (self.selects.iter()).position(|select| select.relation.symbol == *target);
        at.is_some_and(|at| self.failing(at).1)
    }

    /// Those that a QUALIFY of `relation`, the SELECT `at`, reads, with its outputs. It reads a field of an
    /// input by such an output too.
    pub fn qualified<'b>(&self, at: usize, relation: &'b RelationIR) -> Ctes<'b>
    where
        'a: 'b,
    {
        let outputs = relation.projections.iter().filter_map(|output| {
            let held = Holds::output(&output.expression, &self.recomputed, false);
            Some(((None, output.name.clone()?), held.before()))
        });
        let mut called: [BTreeSet<Column<'b>>; 2] = self.called.clone();
        for own in &mut called {
            let ports = relation.projections.iter().filter_map(|output| {
                let (input, name) = read(&output.expression)?;
                let port = (at, OUTPUTS, output.name.as_deref()?);
                own.contains(&(at, input, name)).then_some(port)
            });
            let ports: Vec<_> = ports.collect();
            own.extend(ports);
        }
        Ctes {
            recomputed: self.recomputed.clone().into_iter().chain(outputs).collect(),
            ors: self.ors,
            forgotten: self.forgotten.clone(),
            called,
            ..Ctes::default()
        }
    }

    /// The inputs of the outer JOINs of the SELECT at `position` whose rows SQLite can find by a list,
    /// and whether by a second one too.
    pub fn looped(&self, position: usize) -> &[(i64, bool)] {
        self.looped.get(position).map_or(&[], |inputs| inputs)
    }

    /// Whether SQLite writes a list of the CTE into an outer JOIN that finds rows by another too.
    pub fn is_listed(&self, cte: usize) -> bool {
        self.listed.contains(&cte)
    }

    /// The `keys` that stand behind a `+` in the SELECT `at` ([`Plan::mixed`]).
    pub fn mixed(
        &self,
        at: usize,
        keys: &[&ExpressionIR],
        early: bool,
        unique: &Unique,
    ) -> BTreeSet<usize> {
        let plan = Plan {
            selects: &self.selects,
            columns: &self.columns,
            expected: &self.expected,
            once: &self.materialized,
        };
        plan.mixed(at, keys, early, unique)
    }

    pub fn is_materialized(&self, cte: usize) -> bool {
        self.materialized.contains(&cte)
    }

    /// Whether the SELECT of the CTE joins one row more: that around its QUALIFY (`outer`), or the one of
    /// a CTE without.
    pub fn joins_one(&self, cte: usize, outer: bool) -> bool {
        self.joined.contains(&cte) && self.selects[cte].relation.qualify.is_some() == outer
    }

    /// Whether the CTE is one of [`written`].
    pub fn is_merged(&self, cte: usize) -> bool {
        self.merged.contains(&cte)
    }

    /// Whether a reader of the CTE finds rows by its computed column `name`.
    pub fn casts(&self, cte: usize, name: &str) -> bool {
        self.casts
            .get(cte)
            .is_some_and(|names| names.contains(name))
    }

    /// Whether the SQL of `call` writes an operand several times that holds a computed column of a
    /// CTE which SQLite writes into its reader. It would compute the column at each of these
    /// places, so a chain of tables that each move the time of the one before would take six times
    /// as long with each. The call then stands over its operands, in a subquery that computes each
    /// of them once.
    pub fn recomputes(&self, call: &CallIR, guarded: bool) -> bool {
        recomputes(call, guarded, &self.recomputed)
    }

    /// What the SQL of `test`, a part of a condition, holds.
    pub fn holds(&self, test: &ExpressionIR) -> Holds {
        Holds::part(test, &self.recomputed)
    }

    /// Whether `node` reads a column with a check that SQLite computes with it.
    pub fn fails(&self, node: &ExpressionIR) -> bool {
        reads_check(node, &self.recomputed)
    }

    /// Whether SQLite can lose the partners of a RIGHT or FULL JOIN by `test`, a part of a condition
    /// at `place` of the SELECT `at` ([`Forgotten`]). It copies none with a subquery.
    pub fn forgets(&self, at: usize, place: Place, test: &ExpressionIR) -> bool {
        let Some(forgotten) = self.forgotten.get(at).filter(|own| !own.is_empty()) else {
            return false;
        };
        let nodes: Vec<_> = source_order(vec![test.clone()]).collect();
        let read: BTreeSet<_> = nodes
            .iter()
            .filter_map(field)
            .map(|(input, _)| input)
            .collect();
        // SQLite copies no test that waits for another input.
        let enough = |own: &dyn Fn(Input<'_>) -> bool| {
            let given = |input, name| {
                own(input) || (self.constants).contains(&base(&self.selects, at, input, name))
            };
            read.iter().any(|input| own(*input)) && !waits(test, &given)
        };
        let early =
            || enough(&|input| matches!(input, Input::From(input) if input < forgotten.before));
        // It writes a test of one CTE into that.
        let below = || (forgotten.read.iter()).any(|own| enough(&|input| input == *own));
        // It makes a JOIN of an EXISTS, so the parts of its test can stand in the WHERE.
        let asked = |input: &Input<'_>| match place {
            Place::Any => matches!(input, Input::Any(_)),
            Place::Semi(own) => *input == Input::From(own),
            _ => false,
        };
        let own = || (forgotten.read.iter()).any(|input| asked(input) && read.contains(input));
        let copied = match place {
            Place::On => below(),
            Place::Derived => true,
            _ => early() || below() || own(),
        };
        let answers = |node: &ExpressionIR| match node {
            ExpressionIR::IsNullIR(_)
            | ExpressionIR::CallIR(_)
            | ExpressionIR::ConditionalIR(_) => true,
            // An output that a QUALIFY reads, which the SELECT without it can compute.
            ExpressionIR::FieldRefIR(read) if read.field.is_none() => place == Place::Derived,
            node => field(node).is_some_and(|(input, name)| self.computes(at, input, name)),
        };
        copied
            && !matches!(test, ExpressionIR::IsNullIR(node) if node.negated)
            && nodes.iter().any(answers)
            && !holds_exists(test)
    }

    /// Whether a CTE computes the output `name` that the SELECT `at` reads of `input`. A literal does not
    /// count: it is one value for all rows, so by it a test leaves out all of them or none.
    fn computes(&self, at: usize, input: Input<'_>, name: &str) -> bool {
        let Some(cte) = self.selects.get(at).and_then(|select| select.cte(input)) else {
            return false;
        };
        let output = self.selects[cte].output(name);
        !output.is_some_and(is_literal)
            && (output.and_then(field)).is_none_or(|(input, name)| self.computes(cte, input, name))
    }

    /// Whether SQLite would lose rows by `test`, a part of a condition, which it [copies](copied) beside
    /// another `or`: it holds a subquery, and SQLite sees none.
    pub fn loses(&self, test: &ExpressionIR) -> bool {
        let held = self.holds(test);
        (self.ors > 1 || self.ors > held.ors)
            && held.unseen
            && !holds_exists(test)
            && copied(test, &self.recomputed)
    }

    /// The operand of the comparison `test` whose subquery costs no search. SQLite finds rows by a
    /// column of a table, and by one of a CTE that it computes first, but by no other value. Where
    /// it reads the inputs in the order of the JOINs, as beside a LEFT JOIN (`left`), it finds
    /// those of the last one.
    pub fn unsearched<'t>(&self, test: &'t ExpressionIR, left: bool) -> Option<&'t ExpressionIR> {
        let searched = |node: &ExpressionIR| {
            let read = column(node).map(|read| self.recomputed.get(&read));
            read.is_some_and(|held| held.is_none_or(|held| held.taken || !held.computed))
        };
        (test.nested_expressions().into_iter())
            .filter_map(|node| Some((node, last_input(node)?)))
            .min_by_key(|(node, input)| {
                let searched = searched(node);
                let ordered = searched && (left || *input == i64::MAX);
                let input = if ordered { *input } else { 0 };
                (searched, input, !self.holds(node).check)
            })
            .map(|(node, _)| node)
    }

    pub fn join_order(&self, select: usize) -> &JoinOrder {
        &self.behind[select]
    }

    pub fn sorted(&self, select: usize) -> &[(ExpressionIR, Way)] {
        self.sorted.get(select).map_or(&[], |keys| keys)
    }
}

/// Whether the SQL of `node` holds a function or a subquery, but for those of a column.
fn computes(node: &ExpressionIR) -> bool {
    let own = match node {
        ExpressionIR::CallIR(call) => call.callee != "same_value",
        ExpressionIR::ComparisonIR(test) => test.operator.ends_with("like"),
        ExpressionIR::ExistsIR(_) => true,
        _ => fails(node) || aggregated(node),
    };
    own || node.nested_expressions().into_iter().any(computes)
}

/// The CTEs that SQLite writes into their reader, where a condition finds rows by the sides of an AND or
/// OR of an output. But not those over an ordered CTE that SQLite computes by itself, with each check
/// for every row, as it takes no part of a WHERE with a subquery into it. SQLite computes the ordered
/// CTE separately if the reader groups or has a function or a subquery in an output. A JOIN or an
/// ORDER BY of the reader ends the order below only if the reader does not [need it](Select::needs_order).
fn written(selects: &[Select<'_>], sources: &Sources, fenced: &BTreeSet<usize>) -> BTreeSet<usize> {
    let last = selects.len().saturating_sub(1);
    let merges = |at: usize| at < last && !fenced.contains(&at) && selects[at].merges(sources);
    // The CTEs whose rows it reads, but for those of an `any(...)`.
    let rows = |at: usize| {
        let reads = selects[at].reads.iter();
        reads.filter_map(|(input, cte)| matches!(input, Input::From(_)).then_some(*cte))
    };
    let (mut ordered, mut apart) = (BTreeSet::new(), BTreeSet::new());
    for (at, select) in selects.iter().enumerate() {
        let below =
            |cte: usize| !selects[cte].relation.order_by.is_empty() || ordered.contains(&cte);
        if merges(at) && select.relation.joins.is_empty() && rows(at).any(below) {
            ordered.insert(at);
        }
    }
    for (at, select) in selects.iter().enumerate().rev() {
        let relation = select.relation;
        let own = !relation.group_keys.is_empty() || select.outputs.iter().any(|x| computes(x));
        let passes = merges(at) || relation.set.is_some() && !fenced.contains(&at) && at < last;
        let ends = !relation.joins.is_empty() || !relation.order_by.is_empty();
        if select.needs_order() || !ends && (if passes { apart.contains(&at) } else { own }) {
            apart.extend(rows(at));
        }
    }
    let kept = |at: &usize| merges(*at) && !(ordered.contains(at) && apart.contains(at));
    (0..last).filter(kept).collect()
}

/// What the columns of the CTEs hold, under the names that they have in each CTE: those that SQLite
/// computes with their reader, and those of which it takes the tests of a reader. It writes the rows
/// of a `union all` into some readers and takes the tests of the others. `written`: those CTEs.
fn recomputed(
    selects: &[Select<'_>],
    sources: &Sources,
    fenced: &BTreeSet<usize>,
    written: &BTreeSet<usize>,
) -> Recomputed {
    let mut found = Recomputed::new();
    for (at, select) in selects.iter().enumerate() {
        let relation = select.relation;
        if fenced.contains(&at) {
            continue;
        }
        let merged = written.contains(&at);
        let mut own: HashMap<_, _> = match &relation.set {
            Some(set) if !set.compares() || relation.limit.is_none() => {
                (relation.row_schema.fields.iter().enumerate())
                    .filter_map(|(place, column)| {
                        let operands = set.operands.iter().filter_map(|operand| {
                            let own = operand.columns.get(place)?.as_ref()?;
                            let read = (Some(operand.source.target.clone()), own.name.clone());
                            found.get(&read).copied()
                        });
                        let holds = operands.reduce(Holds::or)?;
                        let compares = set.compares();
                        Some((&column.name, if compares { holds.before() } else { holds }))
                    })
                    .collect()
            }
            _ if select.row_wise() => (relation.projections.iter())
                .filter_map(|output| {
                    let value = &output.expression;
                    let holds = match column(value) {
                        Some(read) => found.get(&read).copied()?,
                        None => Holds {
                            computed: !matches!(value, ExpressionIR::LiteralIR(_)),
                            derived: true,
                            ..Holds::output(value, &found, merged)
                        },
                    };
                    Some((output.name.as_ref()?, holds))
                })
                .collect(),
            _ => {
                let open = relation.limit.is_none()
                    && relation.group_keys.is_empty()
                    && !select.outputs.iter().any(|x| totals(x));
                (relation.projections.iter())
                    .filter_map(|output| {
                        let held = Holds::output(&output.expression, &found, false);
                        // SQLite takes a test of a group key too, but none with a subquery.
                        let ors = held.ors;
                        let holds = if open {
                            held.before()
                        } else {
                            Holds {
                                ors,
                                ..Holds::default()
                            }
                        };
                        Some((output.name.as_ref()?, holds))
                    })
                    .collect()
            }
        };
        // SQLite takes no test into the rows of a LIMIT.
        if relation.limit.is_none() && !select.merges(sources) {
            for column in &relation.row_schema.fields {
                own.entry(&column.name).or_default().taken = true;
            }
        }
        let own: Vec<_> = (own.into_iter())
            .map(|(name, holds)| ((Some(relation.symbol.clone()), name.clone()), holds))
            .collect();
        found.extend(own);
    }
    found
}

/// The SELECTs of which SQLite computes every row, each with the outputs that it computes for every
/// row: the statement's own and those that it computes once with all of them, and one that such a
/// SELECT reads without a JOIN. By one of two tests SQLite may find the rows for the other.
fn whole<'a>(
    selects: &[Select<'a>],
    fenced: &BTreeSet<usize>,
) -> HashMap<usize, BTreeSet<&'a str>> {
    // Those whose rows a later relation tests.
    let (mut whole, mut tested) = (HashMap::new(), BTreeSet::new());
    for (at, select) in selects.iter().enumerate().rev() {
        let relation = select.relation;
        if fenced.contains(&at) || at + 1 == selects.len() {
            let names = relation.projections.iter().map(|output| &output.name);
            whole.insert(at, names.flatten().map(String::as_str).collect());
            tested.remove(&at);
        }
        if let Some(outputs) = whole.get(&at)
            && (relation.filter.iter()).all(|filter| tests(&filter.expression).len() == 1)
            && relation.joins.is_empty()
            && let Some(cte) = select.cte(Input::From(0))
            && let Some(read) = select.every_row(outputs, fenced.contains(&at))
        {
            let filtered = relation.filter.is_some() || tested.contains(&at);
            if !filtered || selects[cte].relation.filter.is_none() {
                whole.insert(cte, read);
            }
            if filtered {
                tested.insert(cte);
            }
        }
    }
    whole
}

/// The CTEs that the statement reads more than once.
pub(crate) fn shared(selects: &[Select]) -> BTreeSet<usize> {
    let times = |cte: usize| -> usize { selects.iter().map(|select| select.times(cte)).sum() };
    (0..selects.len()).filter(|cte| times(*cte) > 1).collect()
}

/// The CTEs that SQLite must compute once. One of `staged` and its reader are one relation of the
/// file, whose tests have no fixed order. SQLite adds the one part that the WHERE of a query
/// `alone` is to the HAVING of its groups, behind their own tests, where it reads an aggregate.
fn materialized(
    selects: &[Select],
    columns: &Columns,
    staged: &BTreeSet<usize>,
    alone: &Alone,
) -> BTreeSet<usize> {
    let mut fenced = shared(selects);
    let expected = Expected::of(selects, &fenced);
    let mut below: Vec<Inlined> = Vec::new();
    for (at, select) in selects.iter().enumerate() {
        let relation = select.relation;
        let reads: Vec<_> = (select.reads.iter())
            .filter_map(|(input, n)| Some((*input, *n, below.get(*n)?)))
            .collect();
        let costs = |fenced: &BTreeSet<usize>, nodes: &[&ExpressionIR]| -> Vec<Cost> {
            let column = |input: Input<'_>, name: &str| {
                (select.cte(input).filter(|n| !fenced.contains(n)))
                    .and_then(|n| below.get(n)?.columns.get(name).copied())
                    .unwrap_or(Cost::COLUMN)
            };
            let test = |node: &ExpressionIR| select.clauses().any(|own| std::ptr::eq(own, node));
            (nodes.iter().map(|node| Cost::of(node, test(node), &column))).collect()
        };
        // SQLite may run a test of the reader before one that the CTE makes.
        let reader = &selects[at..=at + usize::from(staged.contains(&at))];
        let own = reader.iter().any(Select::fails);
        let tested = select.tested();
        let later = reader[1..].iter().any(Select::tests_rows);
        let joins = &relation.joins;
        let tests: Vec<_> = select.tests().collect();
        // Computed once it would run its checks also for a row that the reader leaves out.
        let guarded = |cte: &Inlined| cte.columns.values().any(|column| column.checks);
        loop {
            let plan = Plan {
                selects,
                columns,
                expected: &expected,
                once: &fenced,
            };
            let mut elsewhere = plan.elsewhere(at).into_iter();
            let first = elsewhere.find(|cte| below.get(*cte).is_some_and(|cte| !guarded(cte)));
            let Some(cte) = first else { break };
            fenced.insert(cte);
        }
        for (input, n, cte) in &reads {
            let checks = own
                || (cte.columns.iter()).any(|(name, column)| {
                    let read = || tested.iter().any(|(at, read)| at == input && read == name);
                    column.checks && (later || read())
                });
            // No index holds the values that a CTE computes for each row, until SQLite computes
            // the CTE by itself. It indexes none for a RIGHT or FULL JOIN. A subquery that reads
            // nothing of its row runs once.
            let finds = |(_, kind, on): &(Input<'_>, JoinKindIR, Vec<Equality>)| {
                let sought = sought(on, *input);
                if is_exists(*kind) {
                    cte.work || !sought.is_empty()
                } else {
                    let computed =
                        |name: &str| (cte.columns.get(name)).is_some_and(|cost| cost.plain > 1);
                    matches!(kind, JoinKindIR::Inner | JoinKindIR::Left)
                        && sought.iter().any(|(name, _)| computed(name))
                }
            };
            let again = (tests.iter()).any(|test| test.0 == *input && finds(test))
                || (cte.pairs && !joins.is_empty());
            let last = alone.contains_key(&relation.symbol)
                && relation.filter.iter().any(|filter| {
                    let groups = selects[*n].relation;
                    holds_aggregate(&computed(&filter.expression, groups, output_of))
                });
            if (cte.drops && checks && !staged.contains(n) && !last) || again {
                fenced.insert(*n);
            }
        }
        // A CTE that SQLite computes once runs its checks for each row, also for one that a test
        // of the reader leaves out.
        let runs = |cte: &Inlined| {
            let always = columns_run([&select.outputs[..], &select.rest[..]].concat());
            (cte.columns.iter()).all(|(name, cost)| !cost.checks || always.contains(&**name))
        };
        if let Some((_, n, cte)) = reads.first()
            && cte.row_wise
            && runs(cte)
        {
            let nodes = |fenced: &BTreeSet<usize>| {
                Cost::sum(costs(fenced, &[&select.outputs[..], &select.rest].concat())).written
            };
            let once = &fenced | &BTreeSet::from([*n]);
            // SQLite builds no index for a test that an aggregate runs. With a LIMIT or a HAVING
            // it can leave out rows, whose checks would run.
            let every = select.groups_all();
            let alone = joins.is_empty() && select.exists.is_empty() && relation.filter.is_none();
            let checks = || cte.columns.values().any(|column| column.checks);
            if (cte.tests && alone && (every || !checks())) && select.totals_test(&cte.columns)
                || every && cte.tables <= ORDERED && nodes(&fenced) - nodes(&once) > REPEATED
            {
                fenced.insert(*n);
            }
        }
        // A limit of SQLite like those below, so also for a relation whose checks the reader guards.
        let again = |cost: &Cost| cost.tests[1] - cost.tests[2] > TESTS;
        if (costs(&fenced, &[&select.outputs[..], &select.rest].concat()).iter()).any(again) {
            let tests = |cte: &Inlined| cte.columns.values().any(|column| column.tests[0] > 1);
            fenced.extend(
                reads
                    .iter()
                    .filter(|(_, _, cte)| tests(cte))
                    .map(|(_, n, _)| *n),
            );
        }
        let taken = |fenced: &BTreeSet<usize>| -> Vec<&Inlined> {
            let taken = reads.iter().filter(|(_, n, _)| !fenced.contains(n));
            taken.map(|(_, _, cte)| *cte).collect()
        };
        let tables = |fenced: &BTreeSet<usize>| {
            let more = taken(fenced)
                .iter()
                .map(|cte| cte.tables - 1)
                .sum::<usize>();
            select.tables() + select.exists.len() + more
        };
        let clauses = |fenced: &BTreeSet<usize>| {
            let own = (Cost::sum(costs(fenced, &select.rest)), select.rest.len());
            taken(fenced).iter().fold(own, |(all, n), cte| {
                (Cost::sum([all, cte.clauses.0]), n + cte.clauses.1)
            })
        };
        let (rest, ands) = clauses(&fenced);
        let all = Cost::sum(costs(&fenced, &select.outputs).into_iter().chain([rest]));
        let depth = all.depth.max(rest.depth + ands);
        // SQLite may still take in a value whose check the reader guards. The count is high, since
        // it repeats what each operation over a checked value reads.
        let every = joins.is_empty()
            && select.exists.is_empty()
            && relation.filter.is_none()
            && relation.limit.is_none();
        let guards = taken(&fenced)
            .into_iter()
            .any(|cte| cte.columns.values().any(|column| column.checks) && !(every && runs(cte)));
        let most = if guards { INLINED * REPEATS } else { INLINED };
        if all.written > most || depth > INLINED_DEPTH || tables(&fenced) > TABLES {
            fenced.extend(reads.iter().map(|(_, n, _)| *n));
        }
        let inherits = |of: fn(&Inlined) -> bool| taken(&fenced).into_iter().any(of);
        let names = relation
            .projections
            .iter()
            .map(|output| output.name.clone());
        let inlined = Inlined {
            columns: (names.zip(costs(&fenced, &select.outputs)))
                .filter_map(|(name, cost)| Some((name?, cost)))
                .collect(),
            clauses: clauses(&fenced),
            tables: tables(&fenced),
            row_wise: select.row_wise(),
            work: !select.row_wise()
                || !joins.is_empty()
                || !select.exists.is_empty()
                || inherits(|cte| cte.work),
            pairs: select.row_wise()
                && (joins.iter().any(|join| join.latest.is_some())
                    || (relation.inputs.iter())
                        .any(|input| columns.pairs(select, Input::From(input.ordinal)))
                    || inherits(|cte| cte.pairs)),
            drops: relation.filter.is_some()
                || relation.result_predicate.is_some()
                || relation.qualify.is_some()
                || relation.limit.is_some()
                || !joins.is_empty()
                || inherits(|cte| cte.drops),
            tests: (select.exists.iter())
                .any(|test| finds(test) && select.cte(Input::Any(&test.binding)).is_some())
                || inherits(|cte| cte.tests),
        };
        below.push(inlined);
    }
    fenced
}

/// Adds each CTE for which SQLite up to 3.53.4 would lose rows. It writes a SELECT with several inputs
/// into each operand of a UNION ALL that one of them is, and copies the others, also those that it
/// computes once. In a copy the `on` of an INNER JOIN leaves out the rows that a later RIGHT or FULL
/// JOIN keeps. 3.54.1 does not. A CTE with a check would run it also for a row that the reader leaves out
/// if SQLite computed it once. So the UNION ALL below it is the one to add, if that has no check. This then
/// has the `casts` of the columns that the CTE passes on, for the index that SQLite builds.
///
/// SQLite up to 3.54.1 can also lose the WHERE and the computed values of a CTE of one input. Where it
/// writes that into a JOIN before a RIGHT or FULL one, it marks them as parts of this JOIN. A test that
/// needs a row of an input between the two makes the RIGHT or FULL JOIN a narrower one, but the marks stay.
/// An outer JOIN in the CTE below then takes them for its own ([`strays`]). It writes no CTE of two inputs
/// there, so such a CTE joins one row more: those are what this gives. SQLite computes the CTE by itself
/// where the RIGHT or FULL JOIN stays, so one with a check stays as it is, and the first one below it that
/// has none is the one to add.
fn keep_rows(
    selects: &[Select],
    fenced: &mut BTreeSet<usize>,
    casts: &mut [BTreeSet<String>],
) -> BTreeSet<usize> {
    // Whether a CTE or one below it has such JOINs, and whether SQLite runs a check of these with the
    // reader.
    let (mut keeps, mut guarded): (Vec<bool>, Vec<bool>) = (Vec::new(), Vec::new());
    // Which to add so that the reader of a CTE gets no UNION ALL.
    let mut unions: Vec<Vec<usize>> = Vec::new();
    let behind = |select: &Select| select.relation.joins.iter().skip(1).any(keeps_right);
    let asked = match selects.iter().any(behind) {
        true => asked(selects, fenced),
        false => BTreeSet::new(),
    };
    // The row counts as one of the tables that SQLite joins.
    let tables: usize = (selects.iter())
        .map(|select| select.tables() + select.exists.len())
        .sum();
    let mut joined = BTreeSet::new();
    for (at, select) in selects.iter().enumerate() {
        let (relation, inputs) = (select.relation, select.inputs());
        for (input, n) in &inputs {
            if narrowed(relation, *input, |input| asked.contains(&(at, input)))
                && strays(selects, fenced, casts, *n, *input == 0)
            {
                let mut chain = std::iter::successors(Some(*n), |cte| only_input(&selects[*cte]));
                let first = chain.find(|cte| !guarded[*cte]).unwrap_or(*n);
                if first == *n && tables + joined.len() < TABLES {
                    joined.insert(first);
                } else {
                    fenced.insert(first);
                }
            }
        }
        let duplicated = duplicated(selects, fenced, at);
        for (input, n) in inputs.iter().filter(|_| duplicated) {
            let mut others = inputs.iter().filter(|(other, _)| other != input);
            if merged(&selects[at..], *input)
                && (kept(&relation.joins[..input.saturating_sub(1)])
                    || others.any(|(_, other)| keeps[*other]))
            {
                fenced.extend(&unions[*n]);
            }
        }
        keeps.push(kept(&relation.joins) || inputs.iter().any(|(_, n)| keeps[*n]));
        let mut taken = inputs.iter().filter(|(_, n)| !fenced.contains(n));
        let own = select.outputs.iter().any(|output| checked(output));
        guarded.push(own || taken.any(|(_, n)| guarded[*n]));
        let below: Vec<_> = (inputs.iter().filter(|_| select.inlines()))
            .flat_map(|(_, n)| unions[*n].iter().copied())
            .filter(|n| !fenced.contains(n))
            .collect();
        let lower = guarded[at] && !below.iter().any(|n| guarded[*n]);
        unions.push(match &relation.set {
            _ if fenced.contains(&at) => Vec::new(),
            Some(set) if !set.compares() && relation.limit.is_none() => vec![at],
            None if !below.is_empty() && !lower => vec![at],
            _ => below,
        });
    }
    for (at, below) in unions.iter().enumerate().rev() {
        if fenced.contains(&at) || !below.iter().any(|n| fenced.contains(n)) {
            continue;
        }
        for name in std::mem::take(&mut casts[at]) {
            let read = selects[at].output(&name).and_then(field);
            match read.and_then(|(input, name)| Some((selects[at].cte(input)?, name))) {
                Some((cte, name)) => casts[cte].insert(name.to_owned()),
                None => casts[at].insert(name),
            };
        }
    }
    &joined - fenced
}

/// The inputs of each SELECT that tests of later ones read through its outputs. SQLite can run such a test
/// there.
fn asked(selects: &[Select], fenced: &BTreeSet<usize>) -> BTreeSet<(usize, i64)> {
    let (mut found, mut seen, mut open) = (BTreeSet::new(), BTreeSet::new(), Vec::new());
    for select in selects {
        let below = |(input, name): (Input<'_>, &str)| Some((select.cte(input)?, name.to_owned()));
        open.extend(select.tested().into_iter().filter_map(below));
        // A QUALIFY tests outputs too.
        if select.relation.qualify.is_some() {
            let nodes = source_order(relation_expressions(select.relation));
            open.extend(nodes.filter_map(|node| below(field(&node)?)));
        }
    }
    while let Some((at, name)) = open.pop() {
        let (select, relation) = (&selects[at], selects[at].relation);
        if fenced.contains(&at) || !select.joins_tests() || !seen.insert((at, name.clone())) {
            continue;
        }
        if let Some(set) = &relation.set {
            let place = (relation.row_schema.fields.iter()).position(|own| own.name == name);
            open.extend((0..).zip(&set.operands).filter_map(|(input, operand)| {
                let own = operand.columns.get(place?)?.as_ref()?;
                Some((select.cte(Input::From(input))?, own.name.clone()))
            }));
        }
        for node in source_order(select.output(&name).into_iter().cloned().collect()) {
            let Some((input, name)) = field(&node) else {
                continue;
            };
            if let Input::From(input) = input {
                found.insert((at, input));
            }
            open.extend(select.cte(input).map(|cte| (cte, name.to_owned())));
        }
    }
    found
}

/// Whether SQLite can take the next RIGHT or FULL JOIN behind `input` for a narrower one, because a test
/// needs a row of an input between the two: a test of `relation`, or one of a later SELECT that has `asked`
/// for it.
fn narrowed(relation: &RelationIR, input: usize, asked: impl Fn(i64) -> bool) -> bool {
    let next = (relation.joins.iter().skip(input).position(keeps_right)).unwrap_or(0);
    let mut between = (input + 1..=input + next).filter_map(|input| i64::try_from(input).ok());
    let needs = |test: &ExpressionIR, input: i64| {
        !matches!(test, ExpressionIR::IsNullIR(node) if !node.negated)
            && source_order(vec![test.clone()])
                .any(|node| matches!(field(&node), Some((Input::From(at), _)) if at == input))
    };
    between.any(|input| {
        let mut own = (relation.filter.iter()).flat_map(|filter| tests(&filter.expression));
        relation.qualify.is_some() || asked(input) || own.any(|test| needs(test, input))
    })
}

fn keeps_right(join: &Arc<JoinIR>) -> bool {
    matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full)
}

/// The CTE that is the one input of `select`, if each row of that is one of its rows.
fn only_input(select: &Select) -> Option<usize> {
    let one = select.inlines() && select.relation.joins.is_empty();
    select.cte(Input::From(0)).filter(|_| one)
}

/// Whether an outer JOIN takes the WHERE of the CTE `at` of one input, or a value that it computes, for its
/// own ([`keep_rows`]): a RIGHT or FULL JOIN below the `first` input of the reader, and a LEFT JOIN below any
/// if the WHERE reads its right side. A CTE with a QUALIFY has one input too, the SELECT without it.
fn strays(
    selects: &[Select],
    fenced: &BTreeSet<usize>,
    casts: &[BTreeSet<String>],
    at: usize,
    first: bool,
) -> bool {
    let (select, relation) = (&selects[at], selects[at].relation);
    let alone = relation.joins.is_empty();
    if fenced.contains(&at) || !select.inlines() || !alone && relation.qualify.is_none() {
        return false;
    }
    let mut filter = relation.filter.iter().map(|filter| &filter.expression);
    let qualify = relation.qualify.iter().map(|test| test.expression.clone());
    let filters = relation.filter.is_some() || relation.qualify.is_some();
    let computes = !casts[at].is_empty() || select.outputs.iter().any(|x| field(x).is_none());
    first && (filters || computes) && leads(selects, fenced, at)
        || alone && filter.any(|test| filled(selects, fenced, at, test))
        || source_order(qualify.collect())
            .any(|test| filled(selects, fenced, at, named(relation, &test)))
        || only_input(select).is_some_and(|cte| strays(selects, fenced, casts, cte, first))
}

/// Whether SQLite can write the CTE `at` into the first input of a reader with a RIGHT or FULL JOIN.
fn leads(selects: &[Select], fenced: &BTreeSet<usize>, at: usize) -> bool {
    let (select, relation) = (&selects[at], selects[at].relation);
    let below =
        |input| (select.cte(Input::From(input))).is_some_and(|cte| leads(selects, fenced, cte));
    !fenced.contains(&at)
        && match &relation.set {
            Some(set) => {
                let operands = (0..).zip(&set.operands);
                !set.compares()
                    && relation.limit.is_none()
                    && operands.map(|(input, _)| input).any(below)
            }
            None => select.inlines() && (relation.joins.iter().any(keeps_right) || below(0)),
        }
}

/// Whether `value` of the SELECT `at` reads the right side of a LEFT JOIN there, or of one in a CTE that
/// SQLite can write into any input of a reader. It writes none with a RIGHT or FULL JOIN into a later
/// input.
fn filled(selects: &[Select], fenced: &BTreeSet<usize>, at: usize, value: &ExpressionIR) -> bool {
    let select = &selects[at];
    let left = |input| {
        let mut joins = select.relation.joins.iter();
        joins.any(|join| join.target_input == input && join.kind == JoinKindIR::Left)
    };
    source_order(vec![value.clone()]).any(|node| {
        matches!(field(&node), Some((Input::From(input), name))
            if left(input) || (select.cte(Input::From(input)))
                .is_some_and(|cte| passes(selects, fenced, cte, name)))
    })
}

/// The same for the column `name` of the CTE `at`.
fn passes(selects: &[Select], fenced: &BTreeSet<usize>, at: usize, name: &str) -> bool {
    let (select, relation) = (&selects[at], selects[at].relation);
    if fenced.contains(&at) {
        return false;
    }
    let Some(set) = &relation.set else {
        let value = (select.output(name)).filter(|_| !relation.joins.iter().any(keeps_right));
        return select.inlines() && value.is_some_and(|value| filled(selects, fenced, at, value));
    };
    let place = (relation.row_schema.fields.iter()).position(|own| own.name == name);
    !set.compares()
        && relation.limit.is_none()
        && (0..).zip(&set.operands).any(|(input, operand)| {
            let own = place.and_then(|place| operand.columns.get(place)?.as_ref());
            let cte = select.cte(Input::From(input));
            matches!((cte, own), (Some(cte), Some(own)) if passes(selects, fenced, cte, &own.name))
        })
}

/// Whether a RIGHT or FULL JOIN stands behind an INNER one, and so keeps rows for which the `on` of
/// that is not true. The SQL of each asof JOIN is such an INNER one.
fn kept(joins: &[Arc<JoinIR>]) -> bool {
    let outer = |join: &Arc<JoinIR>| matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full);
    let last = joins.iter().rposition(outer).unwrap_or(0);
    (joins.iter().take(last)).any(|join| join.kind == JoinKindIR::Inner || join.latest.is_some())
}

/// Whether SQLite copies the SELECT `at` for the operands of a UNION ALL: it has several inputs, and
/// neither it nor a reader that SQLite writes it into groups or compares its rows.
fn duplicated(selects: &[Select], fenced: &BTreeSet<usize>, mut at: usize) -> bool {
    if selects[at].relation.joins.is_empty() {
        return false;
    }
    // It is the one input of such a reader.
    while !fenced.contains(&at)
        && selects[at].row_wise()
        && selects[at].relation.order_by.is_empty()
        && let Some(reader) = selects.iter().position(|reader| {
            let alone = reader.relation.joins.is_empty() && reader.relation.set.is_none();
            alone && reader.cte(Input::From(0)) == Some(at)
        })
    {
        at = reader;
    }
    let (last, relation) = (&selects[at], selects[at].relation);
    // SQLite computes a window in a SELECT of its own, before it compares rows.
    let compares = relation.distinct.is_some() && !last.outputs.iter().any(|x| aggregated(x));
    let totals = (last.outputs.iter().chain(&last.rest)).any(|node| totals(node));
    !compares && relation.group_keys.is_empty() && !totals
}

/// Whether SQLite can write a UNION ALL into the first of `selects` as its `input`: no outer JOIN fills
/// this input, or those before it, with NULL, or a test can leave out such rows. For a LEFT JOIN only a
/// test that reads its input or a later one can. SQLite may run that of a later SELECT here.
fn merged(selects: &[Select], input: usize) -> bool {
    let joins = &selects[0].relation.joins;
    let any = |from: usize, kinds: &[JoinKindIR]| {
        (joins.iter().skip(from)).any(|join| kinds.contains(&join.kind))
    };
    let left = input > 0 && joins[input - 1].kind == JoinKindIR::Left;
    let outer = &[JoinKindIR::Right, JoinKindIR::Full];
    let outer = any(input.saturating_sub(1), outer);
    let own = i64::try_from(input).ok();
    let mut filter = selects[0].relation.filter.iter();
    filter.any(|test| !left || outer || last_input(&test.expression) >= own)
        || (selects.iter()).any(|select| select.relation.qualify.is_some())
        || (selects[1..].iter()).any(|select| {
            select.relation.filter.is_some()
                || !select.relation.joins.is_empty()
                || !select.exists.is_empty()
        })
        || !outer && (!left || any(input, &[JoinKindIR::Inner]))
}

/// Whether `relation` is a typed VALUES body.
fn is_values(relation: &RelationIR, sources: &Sources) -> bool {
    (sources.get(&relation.source.target))
        .is_some_and(|source| source.connector.name == FILE_VALUES)
}

/// What the CTEs of a statement do to their columns.
#[derive(Default)]
pub(crate) struct Columns {
    /// The columns that each computes, and does not only pass on from a table.
    computed: Vec<BTreeSet<String>>,
    /// Those of each whose value holds a check or an `any(...)`, where SQLite computes it only for
    /// a reader that needs it.
    heavy: Vec<BTreeSet<String>>,
    /// Whether each groups its rows, or reads one that does.
    groups: Vec<bool>,
}

impl Columns {
    pub fn of(selects: &[Select], sources: &Sources) -> Self {
        let mut columns = Self {
            computed: Vec::new(),
            heavy: Vec::new(),
            groups: Vec::new(),
        };
        for select in selects {
            let relation = select.relation;
            let values = relation.set.is_some() || is_values(relation, sources);
            // The SQL of an output that stands for rows that compare equal ends in `+ 0`.
            let one_zero = |value: &ExpressionIR| {
                value.value_type().canonical_name == "Float"
                    && (relation.distinct.is_some()
                        || relation.group_keys.iter().any(|key| is_key(key, value)))
            };
            let sorted = if early(relation) {
                null_keys(relation)
            } else {
                Vec::new()
            };
            let computed = (relation.projections.iter())
                .filter(|output| {
                    let value = &output.expression;
                    // A key is NULL in the SELECT of a set without it, so no column of one kind.
                    values
                        || !relation.grouping_sets.is_empty()
                        || field(value).is_none_or(|(input, name)| {
                            one_zero(value)
                                || sorted.iter().any(|key| is_key(key, value))
                                || columns.computes(select, input, name)
                        })
                })
                .filter_map(|output| output.name.clone())
                .collect();
            columns.computed.push(computed);
            let heavy = (relation.projections.iter())
                .filter(|output| select.row_wise() && columns.is_heavy(select, &output.expression))
                .filter_map(|output| output.name.clone())
                .collect();
            columns.heavy.push(heavy);
            let grouped = (select.reads.iter())
                .any(|(_, cte)| columns.groups.get(*cte).copied().unwrap_or(false));
            (columns.groups).push(!relation.group_keys.is_empty() || grouped);
        }
        columns
    }

    /// Whether the SQL of `node` in `select` holds a check or an `any(...)`, also one of a CTE that
    /// SQLite writes into it.
    fn is_heavy(&self, select: &Select, node: &ExpressionIR) -> bool {
        let below = field(node).and_then(|(input, name)| Some((select.cte(input)?, name)));
        fails(node)
            || matches!(node, ExpressionIR::ExistsIR(_))
            || below.is_some_and(|(cte, name)| {
                self.heavy
                    .get(cte)
                    .is_some_and(|names| names.contains(name))
            })
            || (node.nested_expressions().into_iter()).any(|child| self.is_heavy(select, child))
    }

    /// Whether the CTE at `input` of `select` computes its column `name`.
    pub fn computes(&self, select: &Select, input: Input<'_>, name: &str) -> bool {
        (select.cte(input)).is_some_and(|cte| {
            self.computed
                .get(cte)
                .is_some_and(|names| names.contains(name))
        })
    }

    /// The computed columns that SQLite can find the rows of each CTE by: those that an `EXISTS`
    /// or a LEFT JOIN compares for its own input, and an INNER JOIN, which it can turn around,
    /// for any.
    fn casts(&self, selects: &[Select]) -> Vec<BTreeSet<String>> {
        let mut casts = vec![BTreeSet::new(); selects.len()];
        for select in selects {
            for (own, kind, on) in select.tests() {
                for (input, cte) in &select.reads {
                    let finds = match kind {
                        JoinKindIR::Inner => {
                            matches!((input, own), (Input::From(at), Input::From(own)) if *at <= own)
                        }
                        JoinKindIR::Left | JoinKindIR::Semi | JoinKindIR::Anti => *input == own,
                        _ => false,
                    };
                    if !finds {
                        continue;
                    }
                    let names = sought(&on, *input).into_iter().map(|(name, _)| name);
                    let names = names.filter(|name| self.computes(select, *input, name));
                    if let Some(cast) = casts.get_mut(*cte) {
                        cast.extend(names.map(str::to_owned));
                    }
                }
            }
        }
        casts
    }

    fn groups(&self, select: &Select, input: Input<'_>) -> bool {
        (select.cte(input)).is_some_and(|cte| self.groups.get(cte).copied().unwrap_or(false))
    }

    /// Whether SQLite could pair the rows of `input` with those of a CTE that groups before it
    /// reads the table between them: it groups too, or no index of a table holds the values that
    /// it is joined by.
    fn pairs(&self, select: &Select, input: Input<'_>) -> bool {
        self.groups(select, input)
            || (select.relation.joins.iter())
                .filter(|join| join.latest.is_none() && !is_exists(join.kind))
                .any(|join| {
                    (sought(&joined(join), input).iter())
                        .any(|(name, _)| self.computes(select, input, name))
                })
    }
}
