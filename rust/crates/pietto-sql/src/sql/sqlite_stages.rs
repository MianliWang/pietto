#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: an operand of a checked operation stands several times in SQLite SQL, for the check and
//! for the value, and SQLite runs an `any(...)` inside it at each place. A relation that would do
//! so reads its rows from one more CTE, which computes each such value once, as a column. So does
//! one with a window beside an `any(...)` over another CTE: SQLite finds the rows of a CTE by an
//! index that it builds while it reads the rows of a SELECT, and not once their windows are done.
//! Nor does it for a value that it totals by group. So such a test in a total is a column too, and
//! the groups of a WHERE or a JOIN that total one of a CTE below read the rows from one more CTE.
//!
//! A `having` that is more than a comparison of outputs stands above the groups
//! (`window_stages`), where SQLite may compute an output of a group before it. The groups take
//! those tests too ([`with_group_tests`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ir::ir::model::{
    ExpressionIR, FieldId, FieldRefIR, FilterIR, JoinKindIR, LiteralIR, ProjectionIR, RelationIR,
    RelationSourceIR, ResultPredicateIR, RowSchemaIR, StaticValue, SymbolId, SymbolNamespace,
    WindowSpecIR,
};
use pietto_semantic::semantic::window_stages::is_window_stage;

use crate::sql::filter_guards::{GUARD_SIZE, computes};
use crate::sql::latest_rows::{all_of, both};
use crate::sql::mysql_ctes::map_fields;
use crate::sql::mysql_filters::{LITERALS, computed, output_of, take};
use crate::sql::relations::{Relations, generated, int_type, is_key, is_window, taken};
use crate::sql::render::{SqlResultOf, from_py_error};
use crate::sql::sqlite_ctes::{
    Columns, Select, aggregated, call_reads, finds, reads_all, row_wise, shared,
};
use crate::sql::sqlite_order::{Expected, Plan};
use crate::sql::sqlite_relations::{
    File, checked, fails, holds_aggregate, holds_exists, joined, one_sided, skips_beside_null,
    tests,
};

/// The most columns of a SQLite SELECT.
pub(crate) const COLUMNS: usize = 2000;

/// See [`with_group_tests`].
pub(crate) type Alone = HashMap<Arc<SymbolId>, Vec<ExpressionIR>>;

/// The relations of a statement, where the groups of a query have the tests of its `having` that
/// stand above them, all or none, if an output can fail: SQLite computes each output of groups with
/// a HAVING before the tests that stay above. They come after the groups' own, but each with a check
/// after all others, which may protect it. And the queries whose groups have none where something
/// can fail, their tests in the same order, each with those that read group keys alone and cannot
/// fail.
pub(crate) fn with_group_tests(
    mut statement: Vec<Arc<RelationIR>>,
) -> (Vec<Arc<RelationIR>>, Alone) {
    let mut alone = Alone::new();
    for at in 1..statement.len() {
        let (below, above) = statement.split_at_mut(at);
        let reader = &above[0];
        let mut groups = below.iter_mut();
        let groups = groups.find(|item| item.symbol == reader.source.target);
        let (Some(filter), Some(groups)) = (&reader.filter, groups) else {
            continue;
        };
        // The groups compute an aggregate in any case.
        let fails = |value: &ExpressionIR| {
            computes(value, |part| {
                !matches!(part, ExpressionIR::AggregateCallIR(_)) && fails(part)
            })
        };
        let outputs = || groups.projections.iter().map(|item| &item.expression);
        // `output_of` finds a column by its name alone, which two inputs can share.
        if !reader.joins.is_empty()
            || !is_window_stage(&groups.name)
            || groups.group_keys.is_empty()
            || !groups.grouping_sets.is_empty()
            || outputs().any(is_window)
        {
            continue;
        }
        let asked = tests(&filter.expression);
        // The value of a single test protects nothing.
        let protects = outputs().any(fails);
        if !protects && (asked.len() < 2 || !asked.iter().any(|test| fails(test))) {
            continue;
        }
        let mut left = [GUARD_SIZE, LITERALS];
        let copy = |test| {
            let test = computed(test, groups, output_of);
            (!holds_exists(&test) && take(&mut left, &test).is_some()).then_some(test)
        };
        let copies: Option<Vec<_>> = asked.iter().copied().map(copy).collect();
        let Some(copies) = copies.filter(|_| protects) else {
            let over = |test: &ExpressionIR| computed(test, groups, output_of);
            let more = asked.len() > 1;
            let asked = asked.into_iter().cloned();
            let (last, first): (Vec<_>, Vec<_>) = asked.partition(|test| fails(&over(test)));
            let of_keys = |test: &&ExpressionIR| {
                let test = over(test);
                more && !checked(&test) && !holds_aggregate(&test)
            };
            let keys = first.iter().filter(of_keys).cloned().collect();
            alone.insert(reader.symbol.clone(), keys);
            let span = filter.span.clone();
            let filter = first.into_iter().chain(last).reduce(both);
            let filter = filter.map(|expression| Arc::new(FilterIR { expression, span }));
            Arc::make_mut(&mut above[0]).filter = filter;
            continue;
        };
        let own = groups.result_predicate.iter();
        let own = own.flat_map(|own| tests(&own.expression)).cloned();
        let (last, first): (Vec<_>, Vec<_>) = own.chain(copies).partition(fails);
        if let Some(expression) = first.into_iter().chain(last).reduce(both) {
            let span = filter.span.clone();
            let having = Some(Arc::new(ResultPredicateIR { expression, span }));
            Arc::make_mut(groups).result_predicate = having;
        }
    }
    (statement, alone)
}

/// The relations of a statement with the CTEs of such rows, each right before its reader, and the
/// places of those.
pub(crate) fn staged(
    statement: Vec<Arc<RelationIR>>,
    file: File<'_>,
) -> SqlResultOf<(Vec<Arc<RelationIR>>, BTreeSet<usize>)> {
    // A reader finds these joins by a later input. Give SQLite the raw fields to index,
    // keeping checks above the rows, where the reader can still leave them out.
    let checked_join = |cte: &RelationIR| {
        !cte.joins.is_empty() && cte.projections.iter().any(|item| checked(&item.expression))
    };
    let mut late = BTreeSet::new();
    if statement.iter().rev().skip(1).any(|cte| checked_join(cte)) {
        let selects = Select::all(&statement);
        let once = shared(&selects);
        let plan = Plan {
            selects: &selects,
            columns: &Columns::of(&selects, file.sources),
            expected: &Expected::of(&selects, &once),
            once: &once,
        };
        for at in 0..selects.len() {
            late.extend(
                plan.elsewhere(at)
                    .into_iter()
                    .filter(|cte| checked_join(&statement[*cte])),
            );
        }
    }
    let mut used = taken(file.sources, file.relations);
    let (mut found, mut stages) = (Vec::new(), BTreeSet::new());
    let mut tested = Tested::new();
    for (at, relation) in statement.into_iter().enumerate() {
        // The SELECTs of the grouping sets read the rows of one WHERE and one JOIN.
        let several = !relation.grouping_sets.is_empty()
            && (relation.filter.is_some() || !relation.joins.is_empty());
        let split = several || late.contains(&at) || totals_test(&relation, &tested);
        if row_wise(&relation) && relation.limit.is_none() {
            tested.extend(tests_of(&relation, file.relations, &tested));
        }
        let Some(stage) = Stage::of(&relation, file.relations, split, &mut used)? else {
            found.push(relation);
            continue;
        };
        stages.insert(found.len());
        found.extend([stage.rows, stage.rest].map(Arc::new));
    }
    Ok((found, stages))
}

/// Whether the SQL of `node` writes an operand more than once.
fn repeats(node: &ExpressionIR) -> bool {
    match node {
        ExpressionIR::BinaryIR(n) if matches!(n.operator.as_str(), "and" | "or") => {
            checked(&n.right)
        }
        ExpressionIR::BinaryIR(n) => fails(node) || skips_beside_null([&n.left, &n.right]),
        ExpressionIR::BetweenIR(n) => checked(&n.upper),
        ExpressionIR::AggregateCallIR(call) if call.function == "sum" => {
            !call.arguments.first().is_some_and(one_sided)
        }
        ExpressionIR::AggregateWindowCallIR(call) => match call.arguments.first() {
            Some(value) => match call.function.as_str() {
                "sum" => true,
                function => function == "avg" && value.value_type().canonical_name == "Float",
            },
            None => false,
        },
        ExpressionIR::CallIR(call) => {
            let twice = |reads: Vec<usize>| {
                let places: BTreeSet<_> = reads.iter().collect();
                places.len() < reads.len()
            };
            call.callee != "abs" && fails(node)
                || call_reads(node).is_some_and(twice)
                || joined(call).is_some_and(skips_beside_null)
        }
        _ => fails(node),
    }
}

/// Whether the SQL of `node` can leave out its operand `child` for a row.
pub(crate) fn skips(node: &ExpressionIR, child: &ExpressionIR) -> bool {
    let is = |operand: &ExpressionIR| std::ptr::eq(operand, child);
    match node {
        ExpressionIR::ConditionalIR(n) => !is(&n.condition),
        ExpressionIR::BinaryIR(n) => matches!(n.operator.as_str(), "and" | "or") && is(&n.right),
        ExpressionIR::BetweenIR(n) => is(&n.upper),
        ExpressionIR::CallIR(call) => {
            call.callee == "coalesce" && !call.arguments.first().is_some_and(is)
        }
        ExpressionIR::ExistsIR(_) => true,
        _ => false,
    }
}

pub(crate) fn holds_window(node: &ExpressionIR) -> bool {
    is_window(node) || node.nested_expressions().into_iter().any(holds_window)
}

/// Whether `node` holds an `any(...)` over one of `relations`.
fn tests_cte(node: &ExpressionIR, relations: &Relations) -> bool {
    match node {
        ExpressionIR::ExistsIR(test) => relations.contains_key(&test.target),
        _ => (node.nested_expressions().into_iter()).any(|part| tests_cte(part, relations)),
    }
}

/// The columns of CTEs that hold an `any(...)` over a CTE.
type Tested = HashSet<(Arc<SymbolId>, String)>;

/// Whether `node` holds an `any(...)` over a CTE that finds its rows by a value of the row.
fn finds_cte(node: &ExpressionIR, relations: &Relations) -> bool {
    match node {
        ExpressionIR::ExistsIR(test) => relations.contains_key(&test.target) && finds(test),
        _ => (node.nested_expressions().into_iter()).any(|part| finds_cte(part, relations)),
    }
}

/// Whether `node` reads one of `tested` from an input that is not `apart`.
fn reads_test(node: &ExpressionIR, tested: &Tested, apart: &dyn Fn(i64) -> bool) -> bool {
    match node {
        ExpressionIR::ExistsIR(_) => false,
        ExpressionIR::FieldRefIR(read) => (read.field.as_ref()).is_some_and(|field| {
            let owner = field.owner.clone();
            !apart(field.input.unwrap_or(0))
                && owner.is_some_and(|owner| tested.contains(&(owner, field.name.clone())))
        }),
        _ => (node.nested_expressions().into_iter()).any(|part| reads_test(part, tested, apart)),
    }
}

/// The outputs of `relation` that hold such a test or read one.
fn tests_of(relation: &RelationIR, relations: &Relations, tested: &Tested) -> Tested {
    (relation.projections.iter())
        .filter(|item| {
            finds_cte(&item.expression, relations)
                || reads_test(&item.expression, tested, &|_| false)
        })
        .filter_map(|item| Some((relation.symbol.clone(), item.name.clone()?)))
        .collect()
}

/// Whether the groups of a WHERE or a JOIN total such a test of a CTE below. SQLite builds the
/// index for a value that an outer JOIN can make NULL, and computes the input of a RIGHT or FULL
/// JOIN before its reader, where no test turns the JOIN into an inner one.
fn totals_test(relation: &RelationIR, tested: &Tested) -> bool {
    if relation.group_keys.is_empty() || relation.filter.is_none() && relation.joins.is_empty() {
        return false;
    }
    let tests = relation.filter.is_some() || relation.result_predicate.is_some();
    let apart = |input| match &relation.joins[..] {
        [join] if !tests => match join.kind {
            JoinKindIR::Left => join.target_input == input,
            JoinKindIR::Right | JoinKindIR::Full => true,
            _ => false,
        },
        _ => false,
    };
    let mut open: Vec<_> = (relation.projections.iter().map(|item| &item.expression))
        .chain(
            relation
                .result_predicate
                .iter()
                .map(|item| &item.expression),
        )
        .chain(relation.qualify.iter().map(|item| &item.expression))
        .chain(relation.order_by.iter().map(|item| &item.expression))
        .collect();
    while let Some(node) = open.pop() {
        let total = matches!(node, ExpressionIR::AggregateCallIR(_));
        if total && reads_test(node, tested, &apart) {
            return true;
        }
        open.extend(node.nested_expressions());
    }
    false
}

/// Where an expression stands.
#[derive(Clone, Copy)]
struct Place {
    /// In a value of a row, and not of a group.
    row: bool,
    /// In an operand that the SQL writes more than once.
    again: bool,
    /// Where a row can leave it out.
    lazy: bool,
}

/// The values of a relation that its SQL would compute more than once.
struct Values<'a> {
    keys: &'a [ExpressionIR],
    relations: &'a Relations,
    found: Vec<&'a ExpressionIR>,
    /// Every row computes the expression that `find` reads.
    every: bool,
}

impl<'a> Values<'a> {
    /// A group has one value of a key, and an aggregate reads the rows.
    fn of_rows(&self, node: &ExpressionIR) -> bool {
        matches!(node, ExpressionIR::AggregateCallIR(_))
            || self.keys.iter().any(|key| is_key(key, node))
    }

    /// Adds those of `node`, each the widest part without a check, since a row that leaves the
    /// check out must not run it, or an `any(...)` with one that every row runs. Whether there is
    /// one.
    fn find(&mut self, node: &'a ExpressionIR, place: Place) -> bool {
        if !holds_exists(node) {
            return false;
        }
        let row = place.row || self.of_rows(node);
        let exists = matches!(node, ExpressionIR::ExistsIR(_));
        let whole = !checked(node) || (exists && self.every && !place.lazy);
        if row && place.again && whole && !aggregated(node) {
            if !self.found.contains(&node) {
                self.found.push(node);
            }
            return true;
        }
        if exists {
            return false;
        }
        // A `string_agg` takes no conditional, also not as such a column.
        let total = !self.keys.is_empty()
            && matches!(node, ExpressionIR::AggregateCallIR(call) if call.function != "string_agg");
        let again = (place.again && !is_window(node))
            || repeats(node)
            || (total && finds_cte(node, self.relations));
        let mut found = false;
        for child in node.nested_expressions() {
            let lazy = place.lazy || skips(node, child);
            found |= self.find(child, Place { row, again, lazy });
        }
        found
    }

    /// `node` with the column of each value in its place.
    fn read(
        &self,
        node: &ExpressionIR,
        row: bool,
        column: &dyn Fn(usize, &ExpressionIR) -> ExpressionIR,
    ) -> ExpressionIR {
        if !holds_exists(node) {
            return node.clone();
        }
        let row = row || self.of_rows(node);
        if row && let Some(at) = self.found.iter().position(|value| *value == node) {
            return column(at, node);
        }
        if matches!(node, ExpressionIR::ExistsIR(_)) {
            return node.clone();
        }
        let read = |child: &ExpressionIR| self.read(child, row, column);
        let over = |spec: &Arc<WindowSpecIR>| {
            let mut spec = (**spec).clone();
            for key in &mut spec.partition_by {
                *key = read(key);
            }
            for item in &mut spec.order_by {
                let item = Arc::make_mut(item);
                item.expression = read(&item.expression);
            }
            Arc::new(spec)
        };
        match node.map_expression_fields(read) {
            ExpressionIR::WindowCallIR(mut call) => {
                Arc::make_mut(&mut call).spec = over(&call.spec);
                ExpressionIR::WindowCallIR(call)
            }
            ExpressionIR::AggregateWindowCallIR(mut call) => {
                Arc::make_mut(&mut call).spec = over(&call.spec);
                ExpressionIR::AggregateWindowCallIR(call)
            }
            other => other,
        }
    }
}

/// A relation in two: `rows` with the fields and the values that `rest` reads.
struct Stage {
    rows: RelationIR,
    rest: RelationIR,
}

impl Stage {
    /// Of a relation whose SQL would compute a value with an `any(...)` more than once, or one over
    /// a CTE of `relations` after a window or in a total by group, or which needs a separate SELECT for the rows it
    /// reads. A test of the WHERE stays with the rows, but for one with such a value, and those with
    /// a check beside it, which keep their order.
    fn of(
        relation: &RelationIR,
        relations: &Relations,
        split: bool,
        used: &mut BTreeSet<String>,
    ) -> SqlResultOf<Option<Self>> {
        let outputs = || relation.projections.iter().map(|item| &item.expression);
        let order: Vec<_> = (relation.order_by.iter().map(|item| &item.expression)).collect();
        let all = reads_all(relation);
        let mut values = Values {
            keys: &relation.group_keys,
            relations,
            found: Vec::new(),
            every: all,
        };
        let place = |row| Place {
            row,
            again: false,
            lazy: false,
        };
        let filter = relation.filter.as_deref();
        let mut named = Vec::new();
        for test in filter.iter().flat_map(|filter| tests(&filter.expression)) {
            let found = values.find(test, place(true));
            named.push((test, found));
            values.every &= !found && !checked(test);
        }
        let moved = named.iter().any(|(_, found)| *found);
        let (apart, kept): (Vec<_>, Vec<_>) =
            (named.into_iter()).partition(|(test, found)| *found || (moved && checked(test)));
        let conditions = |parts: Vec<(&ExpressionIR, bool)>| {
            let parts = parts.into_iter().map(|(test, _)| test).collect();
            filter.and_then(|filter| all_of(parts, filter))
        };
        let rows = relation.group_keys.is_empty() && !outputs().any(holds_aggregate);
        // A `qualify` leaves rows out before the `order by` reads its keys.
        values.every = all && apart.is_empty() && relation.qualify.is_none();
        let windowed = relation.qualify.is_some() || outputs().any(holds_window);
        let at = |value| Place {
            again: windowed && tests_cte(value, relations),
            ..place(rows)
        };
        for key in &order {
            values.find(key, at(key));
        }
        values.every = apart.is_empty() && (relation.limit.is_none() || row_wise(relation));
        let having = (relation.result_predicate.iter()).map(|item| &item.expression);
        let qualify = relation.qualify.iter().map(|item| &item.expression);
        for value in outputs()
            .chain(&relation.group_keys)
            .chain(having)
            .chain(qualify)
        {
            values.find(value, at(value));
        }
        if values.found.is_empty() && !split {
            return Ok(None);
        }

        let name = generated(numbered("__pietto_rows", ""), used);
        let symbol = Arc::new(SymbolId {
            namespace: SymbolNamespace::Relation,
            name: name.clone(),
        });
        let read = |like: &ExpressionIR, name: &str| {
            Arc::new(FieldRefIR {
                span: like.span().clone(),
                value_type: like.value_type().clone(),
                name: name.to_owned(),
                qualifier: Vec::new(),
                field: Some(Arc::new(FieldId {
                    owner: Some(symbol.clone()),
                    name: name.to_owned(),
                    input: None,
                })),
            })
        };
        let value = |at: usize| format!("__pietto_value_{}", at + 1);
        let column =
            |at: usize, like: &ExpressionIR| ExpressionIR::FieldRefIR(read(like, &value(at)));
        let of_values = |node: &ExpressionIR, row| values.read(node, row, &column);
        let mut rest = RelationIR {
            source: Arc::new(RelationSourceIR {
                target: symbol.clone(),
                name: name.clone(),
                span: relation.source.span.clone(),
            }),
            filter: conditions(apart.clone()),
            inputs: Vec::new(),
            joins: Vec::new(),
            ..relation.clone()
        };
        for item in &mut rest.projections {
            let item = Arc::make_mut(item);
            item.expression = of_values(&item.expression, rows);
        }
        if let Some(item) = &mut rest.filter {
            let item = Arc::make_mut(item);
            item.expression = of_values(&item.expression, true);
        }
        for key in &mut rest.group_keys {
            *key = of_values(key, true);
        }
        if let Some(item) = &mut rest.result_predicate {
            let item = Arc::make_mut(item);
            item.expression = of_values(&item.expression, rows);
        }
        if let Some(item) = &mut rest.qualify {
            let item = Arc::make_mut(item);
            item.expression = of_values(&item.expression, rows);
        }
        for item in &mut rest.order_by {
            let item = Arc::make_mut(item);
            item.expression = of_values(&item.expression, rows);
        }

        let mut names: BTreeSet<String> = (0..values.found.len()).map(value).collect();
        let mut columns: IndexMap<Arc<FieldId>, (String, Arc<FieldRefIR>)> = IndexMap::new();
        let rest = map_fields(&rest, &mut |field| {
            // Not an output that a key names, nor a value of the new CTE.
            let own = (field.field.as_ref()).filter(|id| id.owner.as_ref() != Some(&symbol))?;
            let (name, _) = columns.entry(own.clone()).or_insert_with(|| {
                let name = generated(numbered(&field.name, "_"), &mut names);
                (name, field.clone())
            });
            Some(read(&ExpressionIR::FieldRefIR(field.clone()), name))
        });
        if columns.len() + values.found.len() > COLUMNS {
            return Ok(None);
        }
        let output = |name: String, expression: ExpressionIR| {
            Arc::new(ProjectionIR {
                name: Some(name),
                span: expression.span().clone(),
                expression,
                type_ref: None,
            })
        };
        let columns = (columns.into_values())
            .map(|(name, field)| output(name, ExpressionIR::FieldRefIR(field)));
        let found =
            (values.found.iter().enumerate()).map(|(at, node)| output(value(at), (*node).clone()));
        let mut projections: Vec<_> = columns.chain(found).collect();
        if projections.is_empty() {
            // Constant keys and counts read no column of the rows.
            projections.push(output(
                value(0),
                ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    span: relation.source.span.clone(),
                    value_type: int_type(),
                    value: StaticValue::Int(1.into()),
                })),
            ));
        }
        let rows = RelationIR {
            symbol: symbol.clone(),
            name,
            filter: conditions(kept),
            distinct: None,
            projections,
            row_schema: Arc::new(RowSchemaIR {
                fields: Vec::new(),
                is_unknown: false,
            }),
            order_by: Vec::new(),
            limit: None,
            group_keys: Vec::new(),
            grouping_sets: Vec::new(),
            result_predicate: None,
            qualify: None,
            named_windows: Vec::new(),
            ..relation.clone()
        };
        rows.__post_init__().map_err(from_py_error)?;
        rest.__post_init__().map_err(from_py_error)?;
        Ok(Some(Self { rows, rest }))
    }
}

/// `base`, and then with a number after `between`.
pub(crate) fn numbered(base: &str, between: &str) -> impl Iterator<Item = String> {
    let more = (2..).map(move |n: u64| format!("{base}{between}{n}"));
    std::iter::once(base.to_owned()).chain(more)
}

#[cfg(test)]
#[path = "../../tests/sqlite_fixture/mod.rs"]
mod sqlite_fixture;

#[cfg(test)]
mod group_tests {
    use super::{sqlite_fixture::statement, with_group_tests};

    #[test]
    fn a_reader_with_a_join_gives_the_groups_no_test() {
        let has_test = |reader| {
            with_group_tests(statement(reader)).0[0]
                .result_predicate
                .is_some()
        };
        assert!(has_test("    where parts.total > 1"));
        // `total` of `others` is not that of the groups.
        assert!(!has_test(
            "    inner join others on others.k == parts.k\n    where others.total > 1"
        ));
    }
}
