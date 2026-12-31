//! native: the single-file SQL of a backward asof JOIN (`docs/language.md`, Backward asof JOIN):
//! each earlier row with every joined row of its keys and their latest time at or before its own.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod matches;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ir::ir::model::{
    _field_refs, _input_of, BetweenIR, BinaryIR, ComparisonIR, ExpressionIR, FieldId, FieldRefIR,
    FilterIR, JoinIR, JoinKindIR, MembershipIR, OrderItemIR, ProjectionIR, RelationIR, RowSchemaIR,
    SymbolId, SymbolNamespace, TypeKindIR, UnaryIR,
};

use crate::sql::early_tests::{Certain, never_fails, simple};
use crate::sql::joins::{JoinTarget, MYSQL, render_conjunction_sql, render_join_sql};
use crate::sql::mysql_ctes::{called, map_fields};
use crate::sql::mysql_expressions::{canonical_key, hold_numbers, is_builtin, is_enum, is_text};
use crate::sql::mysql_relations::{_full_outer_stage, _join_aliases, joined_prefix};
use crate::sql::relations::{
    _read_targets, Relations, Sources, casefold, generated, int_type, is_window,
    relation_expressions, source_order, taken,
};
use crate::sql::render::{SqlError, SqlResultOf, from_py_error};
use crate::sql::sqlite_render::check_derived_name;

/// The most columns of a SQLite result or derived table.
const SQLITE_COLUMNS: usize = 2000;

/// A column that no reader needs. MySQL sorts rows with all their columns, and none larger than its
/// sort buffer, 256 KiB (error 1038), but by their position where a column can hold more than
/// 70,000 bytes.
const SORTED_BY_POSITION: &str = "CAST(NULL AS CHAR(100000))";

/// How the PostgreSQL or MySQL SQL of an asof JOIN finds the latest rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LatestRows {
    /// With a window over the earlier rows and the joined ones, which leaves out the joined rows
    /// after the last earlier row of their keys and reads the earlier rows once more for that.
    #[default]
    Window,
    /// With that window over earlier rows that PostgreSQL stores for its two reads (`native_form`).
    StoredWindow,
    /// With a window over every joined row.
    WholeWindow,
    /// With a subquery for each earlier row beside its columns: for a key that no window compares
    /// as `=` does (`Ctes::latest_rows`).
    EachRow,
    /// With that subquery, and with joined rows that MySQL is to hash (`hashed_rows`).
    HashedRows,
    /// With that subquery in the `ON`, which MySQL runs more often but which nests fewest SELECTs:
    /// where it cannot take those of the other forms.
    InOn,
}

impl LatestRows {
    /// How often the SQL reads the earlier relation.
    pub fn reads(self) -> usize {
        if self == Self::Window { 2 } else { 1 }
    }
}

/// The frame of the window. It is the short form of ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT
/// ROW, which an authored frame never has: over rows of one time and side this window has one
/// value, so it picks among no tied rows (`mysql_relations::picks_tied_rows`).
pub const EVERY_EARLIER_ROW: &str = "ROWS UNBOUNDED PRECEDING";

/// The end of the subquery of an asof JOIN.
pub const LAST_TIME: &str = " DESC LIMIT 1)";

/// The operands of a test of the JOIN's `on`.
struct Sides {
    earlier: ExpressionIR,
    joined: ExpressionIR,
}

fn refused(target: &JoinTarget) -> SqlError {
    (target.error)(
        "An asof JOIN compares fields of its two sides, the times as two Dates or two Timestamps"
            .to_owned(),
    )
}

/// The keys of the JOIN and its time.
fn tests(join: &JoinIR, target: &JoinTarget) -> SqlResultOf<(Vec<Sides>, Sides)> {
    let (mut keys, mut time) = (Vec::new(), None);
    let mut pending = Vec::from_iter(&join.condition);
    while let Some(node) = pending.pop() {
        match node {
            ExpressionIR::BinaryIR(both) if both.operator == "and" => {
                pending.extend([&both.right, &both.left]);
            }
            ExpressionIR::ComparisonIR(test) => {
                let swapped = (_field_refs(&[&test.left]).iter())
                    .any(|field| _input_of(field) == Some(join.target_input));
                let (earlier, joined) = if swapped {
                    (test.right.clone(), test.left.clone())
                } else {
                    (test.left.clone(), test.right.clone())
                };
                let sides = Sides { earlier, joined };
                if test.operator == "==" {
                    keys.push(sides);
                } else {
                    time = Some(sides);
                }
            }
            _ => return Err(refused(target)),
        }
    }
    Ok((keys, time.ok_or_else(|| refused(target))?))
}

/// What the `on` of an asof JOIN compares of the rows before it: its keys, and its time.
pub(crate) fn earlier_sides(join: &JoinIR) -> Option<(Vec<ExpressionIR>, ExpressionIR)> {
    let (keys, time) = tests(join, &MYSQL).ok()?;
    let keys = keys.into_iter().map(|key| key.earlier).collect();
    Some((keys, time.earlier))
}

/// The column `name` of `alias`, a derived table of SQLite SQL, which holds values of `like`.
fn column(like: &ExpressionIR, alias: &str, name: &str) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: like.span().clone(),
        value_type: like.value_type().clone(),
        name: name.to_owned(),
        qualifier: vec![alias.to_owned()],
        field: None,
    }))
}

/// The field as one of type Int, which the target compares as it stands.
fn as_number(field: &ExpressionIR) -> ExpressionIR {
    match field {
        ExpressionIR::FieldRefIR(field) => ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            value_type: int_type(),
            ..(**field).clone()
        })),
        other => other.clone(),
    }
}

/// The comparison as any condition of the target writes it.
fn compared(left: &ExpressionIR, operator: &str, right: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
        span: left.span().clone(),
        value_type: left.value_type().clone(),
        left: left.clone(),
        operator: operator.to_owned(),
        right: right.clone(),
    }))
}

/// `base` as an alias that no input of the relation has, in any case.
fn alias(relation: &RelationIR, base: &str) -> String {
    let aliases = _join_aliases(relation);
    free(
        base,
        &mut aliases.iter().map(|name| casefold(name)).collect(),
    )
}

/// `base`, or with the first number that makes it a name not in `used`.
fn free(base: &str, used: &mut BTreeSet<String>) -> String {
    let names = std::iter::once(base.to_owned()).chain((2..).map(|n| format!("{base}{n}")));
    generated(names, used)
}

/// The same. `next` holds the number after the last one given for each base: those before it are taken.
fn numbered(
    base: &'static str,
    used: &mut BTreeSet<String>,
    next: &mut HashMap<&'static str, u64>,
) -> String {
    let from = next.entry(base).or_insert(1);
    loop {
        let name = match *from {
            1 => base.to_owned(),
            n => format!("{base}{n}"),
        };
        *from += 1;
        if used.insert(casefold(&name)) {
            return name;
        }
    }
}

/// The SQL type of the times on MySQL and SQLite.
fn time_type(target: &JoinTarget, time: &ExpressionIR) -> SqlResultOf<&'static str> {
    let value_type = time.value_type();
    match value_type.canonical_name.as_str() {
        _ if value_type.canonical_kind != TypeKindIR::Builtin => Err(refused(target)),
        "Timestamp" | "Date" if target.name == "SQLite" => Ok("TEXT"),
        "Timestamp" | "Instant" => Ok("DATETIME(6)"),
        "Date" => Ok("DATE"),
        _ => Err(refused(target)),
    }
}

/// The conjuncts of a condition, in their order.
pub(crate) fn conjuncts(condition: &ExpressionIR) -> Vec<&ExpressionIR> {
    let (mut found, mut pending) = (Vec::new(), vec![condition]);
    while let Some(item) = pending.pop() {
        match item {
            ExpressionIR::BinaryIR(both) if both.operator == "and" => {
                pending.extend([&both.right, &both.left]);
            }
            _ => found.push(item),
        }
    }
    found
}

pub(crate) fn both(left: ExpressionIR, right: ExpressionIR) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: left.span().clone(),
        value_type: left.value_type().clone(),
        left,
        operator: "and".to_owned(),
        right,
    }))
}

/// The form of the asof JOIN at `position` on PostgreSQL, which computes the rows before the JOIN
/// for each read of the window. It is to compute their `any` tests once. And it stores a relation of
/// the file that is read twice, with all its rows, so it stores in place of that the rows that a
/// test or JOIN of them leaves: but one with an asof JOIN it stores in any case. And where an `in`
/// or a bound chooses the keys, it counts the joined rows of those alone only beside stored rows.
pub fn native_form(
    relation: &RelationIR,
    position: usize,
    relations: &Relations,
    target: &JoinTarget,
) -> SqlResultOf<LatestRows> {
    let (earlier, _) = earlier_rows(relation, position, true)?;
    let join = (relation.joins.get(position)).ok_or_else(|| refused(target))?;
    let few = tests(join, target)?.0.iter().any(|key| {
        let held = key_tests(&earlier, &key.earlier, &key.earlier, relations, true);
        held.iter().any(|test| match test {
            ExpressionIR::MembershipIR(test) => !test.negated,
            ExpressionIR::ComparisonIR(test) => !matches!(&*test.operator, "==" | "!="),
            _ => true,
        })
    });
    let filter = earlier.filter.iter().map(|filter| &filter.expression);
    let mut tests = (earlier.joins.iter())
        .filter_map(|join| join.condition.as_ref())
        .chain(filter)
        .peekable();
    let mut inputs = earlier.inputs.iter();
    let file = inputs.any(|input| {
        (relations.get(&input.target))
            .is_some_and(|item| item.joins.iter().all(|join| join.latest.is_none()))
    });
    Ok(
        if few || file && tests.peek().is_some() || tests.any(holds_any) {
            LatestRows::StoredWindow
        } else {
            LatestRows::Window
        },
    )
}

/// The rows before the asof JOIN at `position` as a relation without outputs, and the WHERE that
/// the rest keeps. A test of the WHERE that reads only these rows goes with them, so that the
/// window holds no row that it removes: one with an `any` only on PostgreSQL (`native`), as it has
/// rules of its own where MySQL runs it, and none before a RIGHT or FULL JOIN, which also returns
/// rows without them.
pub fn earlier_rows(
    relation: &RelationIR,
    position: usize,
    native: bool,
) -> SqlResultOf<(RelationIR, Option<Arc<FilterIR>>)> {
    let mut earlier = joined_prefix(relation, position)?;
    let later = relation.joins.get(position..).unwrap_or_default();
    let Some(filter) = (relation.filter.as_ref()).filter(|_| !returns_unmatched(later)) else {
        return Ok((earlier, relation.filter.clone()));
    };
    let reads_earlier = |test: &&ExpressionIR| {
        goes_before(relation, position, test) && (native || !holds_any(test))
    };
    let (tests, rest): (Vec<_>, Vec<_>) = conjuncts(&filter.expression)
        .into_iter()
        .partition(reads_earlier);
    if tests.is_empty() {
        return Ok((earlier, relation.filter.clone()));
    }
    earlier.filter = all_of(tests, filter);
    Ok((earlier, all_of(rest, filter)))
}

/// Whether PostgreSQL's SQL makes a test of the WHERE of `relation` before its JOIN at `position`
/// ([`earlier_rows`]).
pub(crate) fn goes_before(relation: &RelationIR, position: usize, test: &ExpressionIR) -> bool {
    // A field of the relation that an `any` reads names no input.
    let fields = _field_refs(&[test]);
    let mut inputs = fields.iter().filter_map(_input_of).peekable();
    inputs.peek().is_some()
        && inputs.all(|input| input <= position as i64)
        && !returns_unmatched(relation.joins.get(position..).unwrap_or_default())
}

/// `tests` of the WHERE `filter` as one of their own.
pub(crate) fn all_of(tests: Vec<&ExpressionIR>, filter: &FilterIR) -> Option<Arc<FilterIR>> {
    let expression = tests.into_iter().cloned().reduce(both)?;
    let span = filter.span.clone();
    Some(Arc::new(FilterIR { expression, span }))
}

/// A condition in which PostgreSQL does not see that a row without a match fails it.
fn opaque(condition: &str) -> String {
    format!("CASE WHEN {condition} THEN 1 ELSE 0 END <> 0")
}

/// Makes the asof JOIN that `rest` starts with a LEFT JOIN that PostgreSQL keeps, and gives the
/// tests that the WHERE needs for that beside those that `rest` keeps. In an INNER JOIN, or a LEFT
/// one of whose joined rows a test is true, PostgreSQL may read the joined rows first and the
/// window again for each: it expects few where they pass tests that it has no statistics of. A RIGHT
/// or FULL JOIN after it also returns rows without a match, so before one an INNER JOIN stays.
pub fn outer_join_tests(rest: &mut RelationIR, target: &JoinTarget) -> SqlResultOf<Vec<String>> {
    let mut found = Vec::new();
    let unmatched = returns_unmatched(rest.joins.get(1..).unwrap_or_default());
    if let Some(join) = rest.joins.first_mut().filter(|_| !unmatched)
        && join.kind == JoinKindIR::Inner
    {
        let time = (target.render)(&tests(join, target)?.1.joined)?;
        found.push(opaque(&format!("{time} IS NOT NULL")));
        Arc::make_mut(join).kind = JoinKindIR::Left;
    }
    if let Some(filter) = rest.filter.take() {
        let (joined, others): (Vec<_>, Vec<_>) = (conjuncts(&filter.expression).into_iter())
            .partition(|test| {
                (_field_refs(&[*test]).iter()).any(|field| _input_of(field) == Some(1))
                    && !holds_any(test)
            });
        for test in joined {
            (target.refuse_condition)(test)?;
            found.push(opaque(&(target.render)(test)?));
        }
        rest.filter = all_of(others, &filter);
    }
    Ok(found)
}

/// Whether the last of `joins` can return rows without a match in those before it.
fn returns_unmatched(joins: &[Arc<JoinIR>]) -> bool {
    (joins.iter()).any(|join| matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full))
}

/// The tests that hold `key` of `rows`, a field, in `column`: each comparison with constants of the
/// rows, of a field that is equal to it there, or of the table of the file that it comes from.
/// Without `own` those that `rows` itself has are left out. A row that fails one has no key, and so
/// no match. Of an equal field only `==` and `in` are taken, where [`compare_alike`] has their type.
fn key_tests(
    rows: &RelationIR,
    key: &ExpressionIR,
    column: &ExpressionIR,
    relations: &Relations,
    own: bool,
) -> Vec<ExpressionIR> {
    let mut found = Vec::new();
    let mut reads = Vec::new();
    if let ExpressionIR::FieldRefIR(field) = key {
        reads.push((rows, field, true));
    }
    let mut at = 0;
    while let Some(&(relation, field, same)) = reads.get(at) {
        at += 1;
        let Some(id) = &field.field else { continue };
        let is = |side: &ExpressionIR| matches!(side, ExpressionIR::FieldRefIR(read) if read.field.as_ref() == Some(id));
        for test in row_tests(relation) {
            let test = match test {
                ExpressionIR::ComparisonIR(test) if is(&test.left) || is(&test.right) => {
                    let other = if is(&test.left) {
                        &test.right
                    } else {
                        &test.left
                    };
                    let equal = test.operator == "==";
                    if let (ExpressionIR::FieldRefIR(other), true) = (other, equal)
                        && compare_alike(&test.left, &test.right)
                        && !(reads.iter()).any(|(_, read, _)| read.field == other.field)
                    {
                        reads.push((relation, other, false));
                    }
                    if !constant(other) || !(same || equal) {
                        continue;
                    }
                    let side = |side| if is(side) { column } else { side };
                    compared(side(&test.left), &test.operator, side(&test.right))
                }
                ExpressionIR::MembershipIR(test)
                    if is(&test.value)
                        && test.options.iter().all(constant)
                        && (same || !test.negated) =>
                {
                    ExpressionIR::MembershipIR(Arc::new(MembershipIR {
                        value: column.clone(),
                        ..(**test).clone()
                    }))
                }
                ExpressionIR::BetweenIR(test)
                    if same
                        && is(&test.value)
                        && constant(&test.lower)
                        && constant(&test.upper) =>
                {
                    ExpressionIR::BetweenIR(Arc::new(BetweenIR {
                        value: column.clone(),
                        ..(**test).clone()
                    }))
                }
                _ => continue,
            };
            if own || !std::ptr::eq(relation, rows) {
                found.push(test);
            }
        }
        let input = id
            .input
            .and_then(|input| relation.inputs.get(input as usize));
        let target = input.map_or(&relation.source.target, |input| &input.target);
        if let Some(table) = relations.get(target)
            && let Some(ExpressionIR::FieldRefIR(field)) = (table.projections.iter())
                .find(|output| output.name.as_ref() == Some(&id.name))
                .map(|output| &output.expression)
        {
            reads.push((table, field, same));
        }
    }
    found
}

/// Whether two columns that are equal in PostgreSQL also compare with constants alike. Columns of
/// two kinds can have one declared type: a Text or an enum in two collations, a Timestamp with a
/// zone and without one, and an Any of any two types.
fn compare_alike(left: &ExpressionIR, right: &ExpressionIR) -> bool {
    (["Int", "Decimal", "Date", "UUID"].iter())
        .any(|name| is_builtin(left, name) && is_builtin(right, name))
}

/// The tests that each row of `relation` passes: those of the WHERE and of each INNER JOIN.
fn row_tests(relation: &RelationIR) -> impl Iterator<Item = &ExpressionIR> {
    let inner = (relation.joins.iter()).filter(|join| join.kind == JoinKindIR::Inner);
    (inner.filter_map(|join| join.condition.as_ref()))
        .chain(relation.filter.iter().map(|filter| &filter.expression))
        .flat_map(conjuncts)
}

fn constant(side: &ExpressionIR) -> bool {
    _field_refs(&[side]).is_empty() && !holds_any(side)
}

/// Whether MySQL is to hash the joined rows of the asof JOIN at `position`, of the form `EachRow`. It
/// compares no key without a type by its plain column, so an index can give it the rows of the other
/// keys or of the time alone, which many rows can share, for each earlier row. One row or those of a
/// LIMIT are better off with that, and so are all under a later RIGHT JOIN, where MySQL hashes no
/// pair of this JOIN.
pub fn hashed_rows(
    relation: &RelationIR,
    position: usize,
    relations: &Relations,
    unique: &HashMap<Arc<SymbolId>, Vec<Vec<String>>>,
    target: &JoinTarget,
) -> SqlResultOf<bool> {
    let join = (relation.joins.get(position)).ok_or_else(|| refused(target))?;
    let later = relation.joins.get(position + 1..).unwrap_or_default();
    let mut keys = tests(join, target)?.0.into_iter();
    let (earlier, _) = earlier_rows(relation, position, false)?;
    Ok(
        keys.any(|key| typeless(&key.earlier) || typeless(&key.joined))
            && !returns_unmatched(later)
            && !is_chosen(&earlier, &HashSet::new(), relations, unique),
    )
}

fn typeless(side: &ExpressionIR) -> bool {
    is_builtin(side, "Any") || is_builtin(side, "Json")
}

/// Whether a LIMIT chooses the rows of `rows`, or tests for the values of a unique key of the source
/// that it starts from do: its own, and those of its reader for the outputs `held`.
fn is_chosen(
    rows: &RelationIR,
    held: &HashSet<&String>,
    relations: &Relations,
    unique: &HashMap<Arc<SymbolId>, Vec<Vec<String>>>,
) -> bool {
    fn first(side: &ExpressionIR) -> Option<&String> {
        let ExpressionIR::FieldRefIR(read) = side else {
            return None;
        };
        let id = read.field.as_ref()?;
        id.input.is_none_or(|input| input == 0).then_some(&id.name)
    }
    let source = &rows.source.target;
    let tested = row_tests(rows).filter_map(|test| match test {
        ExpressionIR::ComparisonIR(test) if test.operator != "==" => None,
        ExpressionIR::ComparisonIR(test) if constant(&test.left) => first(&test.right),
        ExpressionIR::ComparisonIR(test) if constant(&test.right) => first(&test.left),
        ExpressionIR::MembershipIR(test) if !test.negated && test.options.iter().all(constant) => {
            first(&test.value)
        }
        _ => None,
    });
    let passed = (rows.projections.iter())
        .filter(|output| (output.name.as_ref()).is_some_and(|name| held.contains(name)))
        .filter_map(|output| first(&output.expression));
    let held: HashSet<&String> = tested.chain(passed).collect();
    let mut keys = unique.get(source).into_iter().flatten();
    rows.limit.is_some()
        || keys.any(|key| key.iter().all(|field| held.contains(field)))
        || (relations.get(source)).is_some_and(|table| is_chosen(table, &held, relations, unique))
}

fn holds_any(test: &ExpressionIR) -> bool {
    source_order(vec![test.clone()]).any(|part| matches!(part, ExpressionIR::ExistsIR(_)))
}

/// Whether a test holds an `any` over a table or a query of the file, not a source.
pub(crate) fn reads_table(test: &ExpressionIR) -> bool {
    source_order(vec![test.clone()])
        .any(|part| matches!(part, ExpressionIR::ExistsIR(any) if any.connector.is_none()))
}

/// The rows before the asof JOIN at `position` as [`earlier_rows`] has them, the relation from that
/// JOIN on, which reads them from a derived table `name`, and the field that each column of that
/// table holds.
fn split(
    relation: &RelationIR,
    position: usize,
    name: &str,
    native: bool,
) -> SqlResultOf<(RelationIR, RelationIR, IndexMap<String, Arc<FieldRefIR>>)> {
    let (earlier, filter) = earlier_rows(relation, position, native)?;
    let rest = RelationIR {
        filter,
        ..relation.clone()
    };
    let (rest, ports) = _full_outer_stage(&rest, position, name)?;
    Ok((earlier, rest, ports))
}

/// Splits each relation whose LIMIT leaves rows by the order of those before its asof JOIN: a
/// relation of its own holds the first of them, as many as the LIMIT, since a window over every
/// earlier row would do the work of the whole table for a few. Each of them has a row in the result,
/// so no other one can be among the first there. A server computes the new relation once, so both
/// reads of a window see the same rows where some tie. For an INNER JOIN try counting
/// only rows with a match (`matches::page`).
///
/// Off PostgreSQL also each relation whose WHERE tests those rows alone with an `any(...)`, which
/// `earlier_rows` leaves behind the window there: the relation of its own holds the rows that pass.
/// Not one that another relation reads: MySQL writes the relations below it again for each read.
pub fn limit_first(relations: &mut Relations, sources: &Sources, native: bool) {
    let mut used = taken(sources, relations);
    let aliases = relations.values().flat_map(|item| _join_aliases(item));
    used.extend(aliases.map(|name| casefold(&name)));
    let read: BTreeSet<_> = relations
        .values()
        .flat_map(|item| _read_targets(item))
        .collect();
    let mut all = Relations::new();
    let mut next = HashMap::new();
    let certain = Certain::new(relations, simple);
    for (symbol, relation) in relations.iter() {
        if !read.contains(symbol)
            && let Some(page) = matches::page(relation, sources, native, &mut used, &mut next)
        {
            all.extend(page);
            continue;
        }
        let bounded = leaves_earlier_rows(relation);
        let tested = || {
            let own = !native && !read.contains(symbol);
            let place = own.then(|| tests_earlier_rows(relation)).flatten();
            place.filter(|_| certain.statement(relation))
        };
        let Some(position) = bounded.or_else(tested) else {
            all.insert(symbol.clone(), relation.clone());
            continue;
        };
        let name = numbered("__pietto_first", &mut used, &mut next);
        // A relation that this refuses, its SQL refuses too.
        let first = first_rows(relation, position, &name, native, bounded.is_some());
        let (first, rest) = match first {
            Ok(Some((first, rest))) => (Some(Arc::new(first)), Arc::new(rest)),
            _ => (None, relation.clone()),
        };
        all.extend(first.map(|item| (item.symbol.clone(), item)));
        all.insert(symbol.clone(), rest);
    }
    *relations = all;
}

/// The position of the asof JOIN of a relation whose LIMIT may count rows before it: no part after
/// that JOIN removes or joins rows of the result, or computes a value from several of them.
fn leaves_earlier_rows(relation: &RelationIR) -> Option<usize> {
    let position = (relation.joins.iter()).position(|join| join.latest.is_some())?;
    let several =
        |part: ExpressionIR| is_window(&part) || matches!(part, ExpressionIR::AggregateCallIR(_));
    let earlier = |item: &Arc<OrderItemIR>| {
        (_field_refs(&[&item.expression]).iter())
            .all(|field| _input_of(field).is_some_and(|input| input <= position as i64))
    };
    let leaves = relation.limit.is_some()
        && relation.order_by.iter().all(earlier)
        && (relation.joins.iter().skip(position)).all(|join| join.kind == JoinKindIR::Left)
        && relation
            .joins
            .iter()
            .all(|join| join.kind != JoinKindIR::Full)
        // No single file has DISTINCT after a JOIN, or groups without an aggregate, yet.
        && relation.distinct.is_none()
        && relation.group_keys.is_empty()
        && !source_order(relation_expressions(relation)).any(several);
    leaves.then_some(position)
}

/// The position of the asof JOIN of a relation whose WHERE holds an `any(...)` over a table that reads
/// only the rows before it and cannot fail.
fn tests_earlier_rows(relation: &RelationIR) -> Option<usize> {
    let position = (relation.joins.iter()).position(|join| join.latest.is_some())?;
    // MySQL refuses an asof JOIN beside a FULL JOIN by the relation that holds both.
    if (relation.joins.iter()).any(|join| join.kind == JoinKindIR::Full) {
        return None;
    }
    let (earlier, _) = earlier_rows(relation, position, true).ok()?;
    let filter = earlier.filter?;
    let mut tests = (conjuncts(&filter.expression).into_iter())
        .filter(|test| holds_any(test))
        .peekable();
    tests.peek()?;
    tests.all(never_fails).then_some(position)
}

/// Select fields from the inputs under the given names.
fn project(columns: IndexMap<String, Arc<FieldRefIR>>) -> Vec<Arc<ProjectionIR>> {
    columns
        .into_iter()
        .map(|(name, field)| {
            Arc::new(ProjectionIR {
                name: Some(name),
                span: field.span.clone(),
                expression: ExpressionIR::FieldRefIR(field),
                type_ref: None,
            })
        })
        .collect()
}

/// The first rows before the asof JOIN at `position`, all of those that pass its tests where the LIMIT
/// is not `bounded` to them, as the relation `name`, and the relation from that JOIN on. A LIMIT needs
/// that no test of the WHERE is left to the latter.
fn first_rows(
    relation: &RelationIR,
    position: usize,
    name: &str,
    native: bool,
    bounded: bool,
) -> SqlResultOf<Option<(RelationIR, RelationIR)>> {
    let (earlier, rest, ports) = split(relation, position, name, native || !bounded)?;
    if bounded && rest.filter.is_some() {
        return Ok(None);
    }
    let mut first = RelationIR {
        symbol: rest.source.target.clone(),
        name: name.to_owned(),
        projections: project(ports),
        row_schema: Arc::new(RowSchemaIR {
            fields: Vec::new(),
            is_unknown: false,
        }),
        order_by: if bounded {
            relation.order_by.clone()
        } else {
            Vec::new()
        },
        limit: relation.limit.clone().filter(|_| bounded),
        ..earlier
    };
    if position == 0 {
        // The fields of a relation without JOINs name no input.
        first.inputs = Vec::new();
        first = map_fields(&first, &mut |field| {
            let id = FieldId {
                input: None,
                ..(**field.field.as_ref()?).clone()
            };
            Some(Arc::new(FieldRefIR {
                field: Some(Arc::new(id)),
                ..(**field).clone()
            }))
        });
    }
    first.__post_init__().map_err(from_py_error)?;
    Ok(Some((first, rest)))
}

/// A relation from its asof JOIN on, which reads the rows before that JOIN from a derived table.
pub struct Stage {
    pub rest: RelationIR,
    /// The SQL of the derived table.
    pub earlier: String,
    /// The field that each of its columns holds which `rest` reads.
    pub ports: IndexMap<String, Arc<FieldRefIR>>,
}

/// The `Stage` of the asof JOIN of `relation`, whose derived table is `name`. `inputs` holds the
/// table of each input with its alias.
///
/// The derived table holds each earlier row with the latest time of the joined relation for its
/// keys: with `LatestRows::EachRow` and `LatestRows::HashedRows` from a subquery, else the running
/// maximum over the times of both, a joined row (`side` 0) before an earlier one (`side` 1) of the
/// same time. So no server joins the earlier relation with the window, which PostgreSQL would
/// compute again for each earlier row where it expects few. The JOIN keeps its authored `on`, on
/// MySQL without the time test, and reads every joined row of that time. With
/// `LatestRows::StoredWindow` the earlier rows are a CTE in it.
pub fn latest_stage(
    relation: &RelationIR,
    relations: &Relations,
    form: LatestRows,
    name: &str,
    inputs: &[String],
    asof_beside_full: bool,
    target: &JoinTarget,
) -> SqlResultOf<Stage> {
    let (position, join) = (relation.joins.iter().enumerate())
        .find(|(_, join)| join.latest.is_some())
        .ok_or_else(|| refused(target))?;
    let (keys, time) = tests(join, target)?;
    let (before, joined) = (inputs.get(..=position))
        .zip(inputs.get(position + 1))
        .ok_or_else(|| refused(target))?;
    let quote = target.quote;
    let render = target.render;
    let named = |sql: String, name: &str| Ok::<_, SqlError>(format!("{sql} AS {}", quote(name)?));
    // The column `name` of the derived table `owner`, which holds values of `like`.
    let held = |like: &ExpressionIR, owner: &str, name: &str, input: Option<i64>| {
        ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            span: like.span().clone(),
            value_type: like.value_type().clone(),
            name: name.to_owned(),
            qualifier: vec![owner.to_owned()],
            field: Some(Arc::new(FieldId {
                owner: Some(Arc::new(SymbolId {
                    namespace: SymbolNamespace::Relation,
                    name: owner.to_owned(),
                })),
                name: name.to_owned(),
                input,
            })),
        }))
    };

    // Whether MySQL compares a key of the window under a COLLATE.
    let each_row = matches!(form, LatestRows::EachRow | LatestRows::HashedRows);
    let window = !target.native_full && !each_row;
    let marked = |key: &Sides| window && (is_text(&key.joined) || is_enum(&key.joined));
    let (earlier, mut rest, ports) = split(relation, position, name, target.native_full)?;
    if let Some(join) = rest.joins.first_mut().map(Arc::make_mut) {
        let (keys, Sides { joined, .. }) = tests(join, target)?;
        // A value that no index has. Bounds of a key that has a type on one side would keep one,
        // which MySQL searches for each earlier row.
        let hidden = |side: &ExpressionIR| {
            if form == LatestRows::HashedRows {
                called("coalesce", vec![side.clone()], side)
            } else {
                side.clone()
            }
        };
        let latest = held(&joined, name, "latest_t", Some(0));
        let latest = compared(&hidden(&joined), "==", &hidden(&latest));
        // The latest time is at or before the row's own, so only PostgreSQL needs the written test
        // of the time: a row without one comes last there, with the latest of all. MySQL looks the
        // rows up by plain columns, and beside a `>=` by one alone: by the time, which many rows can
        // share. So the test goes, and a key with a COLLATE is compared without it too, as numbers
        // are: equal bytes are equal under any collation.
        join.condition = join.condition.take().and_then(|on| {
            let written = |test: &&ExpressionIR| {
                let key = matches!(test, ExpressionIR::ComparisonIR(test) if test.operator == "==");
                key || target.native_full
            };
            // MySQL's SQL of two values without a type hides both itself.
            let tests = (conjuncts(&on).into_iter().filter(written)).map(|test| match test {
                ExpressionIR::ComparisonIR(key)
                    if !(typeless(&key.left) && typeless(&key.right)) =>
                {
                    compared(&hidden(&key.left), &key.operator, &hidden(&key.right))
                }
                _ => test.clone(),
            });
            let marked = (keys.iter().enumerate()).filter(|(_, key)| marked(key));
            let plain = marked.map(|(n, key)| {
                let own = held(&key.joined, name, &format!("k{}", n + 1), Some(0));
                compared(&as_number(&own), "==", &as_number(&key.joined))
            });
            tests.chain(plain).chain([latest]).reduce(both)
        });
        join.latest = None;
    }

    let (lines, mut where_) =
        render_join_sql(&earlier, before, target, None, asof_beside_full, false)?;
    if let Some(filter) = &earlier.filter {
        (target.refuse_condition)(&filter.expression)?;
        where_.push(render(&filter.expression)?);
    }
    let tested = |mut lines: Vec<String>, tests: &[String]| {
        if !tests.is_empty() {
            lines.push(format!("WHERE {}", render_conjunction_sql(tests)));
        }
        lines.join("\n")
    };
    let from = tested(lines.clone(), &where_);

    let mut own = Vec::new();
    for (port, field) in &ports {
        let field = ExpressionIR::FieldRefIR(field.clone());
        own.push(named(render(&field)?, port)?);
    }
    if each_row {
        own.push(named(
            last_time(relation, join, joined, target)?,
            "latest_t",
        )?);
        let earlier = format!("SELECT {}\n{from}", own.join(", "));
        return Ok(Stage {
            rest,
            earlier,
            ports,
        });
    }

    // A key as the window compares it.
    let key_sql = |value: &ExpressionIR| {
        let sql = render(value)?;
        Ok::<_, SqlError>(if target.native_full {
            sql
        } else {
            canonical_key(value, sql)
        })
    };
    let keys: Vec<(String, &Sides)> = (keys.iter().enumerate())
        .map(|(n, key)| (format!("k{}", n + 1), key))
        .collect();

    // The latest earlier time of each key: a later joined row is the latest of no earlier row.
    let mut reached = String::new();
    let stored = form == LatestRows::StoredWindow;
    // The CTE of the stored rows would hide a table of its name, which only the joined one can be.
    let mut stored_name = name.to_owned();
    if joined.starts_with(&quote(name)?) {
        stored_name.push_str("_rows");
    }
    let stored_rows = quote(&stored_name)?;
    if stored || form == LatestRows::Window {
        if stored {
            // Its rows have passed these.
            where_.clear();
        }
        let reach = alias(relation, "__pietto_reach");
        let (mut items, mut group, mut on) = (Vec::new(), Vec::new(), Vec::new());
        for (n, (column, key)) in keys.iter().enumerate() {
            // MySQL looks a GROUP BY key up among the outputs first, so no field has this name.
            let name = &format!("{reach}_{}", n + 1);
            if !target.native_full {
                hold_numbers(&reach, [(&**name, &key.earlier)]);
                if is_text(&key.earlier) {
                    crate::sql::mysql_expressions::hold_text_key(&reach, name);
                }
            }
            let sql = if stored {
                quote(column)?
            } else {
                key_sql(&key.earlier)?
            };
            // PostgreSQL expects all keys of the column in a CTE, and so the joined rows of all, where
            // it does not see a test that leaves few.
            if target.native_full {
                let read = if stored {
                    held(&key.earlier, &stored_name, column, None)
                } else {
                    key.earlier.clone()
                };
                for test in key_tests(&earlier, &key.earlier, &read, relations, stored) {
                    where_.push(render(&test)?);
                }
            }
            group.push(sql.clone());
            items.push(named(sql, name)?);
            on.push(render(&compared(
                &key.joined,
                "==",
                &held(&key.earlier, &reach, name, None),
            ))?);
        }
        let name = &format!("{reach}_t");
        let (t, lines) = if stored {
            (quote("t")?, vec![format!("FROM {stored_rows}")])
        } else {
            (render(&time.earlier)?, lines)
        };
        let from = tested(lines, &where_);
        items.push(named(format!("MAX({t})"), name)?);
        on.push(render(&compared(
            &time.joined,
            "<=",
            &held(&time.earlier, &reach, name, None),
        ))?);
        let group = if group.is_empty() {
            String::new()
        } else {
            format!("\nGROUP BY {}", group.join(", "))
        };
        reached = format!(
            "\nINNER JOIN (\nSELECT {}\n{from}{group}\n) AS {} ON {}",
            items.join(", "),
            quote(&reach)?,
            render_conjunction_sql(&on)
        );
    }

    for (name, key) in &keys {
        own.push(named(key_sql(&key.earlier)?, name)?);
    }
    own.push(named(render(&time.earlier)?, "t")?);
    let joined_time = render(&time.joined)?;

    let columns = (ports.keys())
        .chain((keys.iter()).filter_map(|(name, key)| marked(key).then_some(name)))
        .map(|port| quote(port))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(", ");
    let partition = (keys.iter())
        .map(|(name, _)| quote(name))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(", ");
    let partition = if partition.is_empty() {
        partition
    } else {
        format!("PARTITION BY {partition} ")
    };
    let [t, latest_t, side, times, rows] =
        ["t", "latest_t", "side", "__pietto_times", "__pietto_rows"].map(quote);
    let (t, latest_t, side) = (t?, latest_t?, side?);
    let mut wide = String::new();
    let both = if target.native_full {
        // PostgreSQL has no statistics for the columns of a UNION ALL, and so expects one row behind
        // two tests of them. A FULL JOIN keeps those of the earlier rows. No row passes its
        // condition, which PostgreSQL can hash and does not see to be false: it would cost a constant
        // one as the product of both sides, and folds an IS NULL that a constraint answers. The keys
        // are there for its row count: many rows share a time, but one joined row has these keys and
        // this time.
        let [first, later] = ["__pietto_earlier", "__pietto_later"].map(quote);
        let (first, later) = (first?, later?);
        let (mut either, mut other) = (vec![columns.clone()], Vec::new());
        let mut on = String::new();
        for (name, key) in &keys {
            let name = quote(name)?;
            either.push(format!(
                "COALESCE({first}.{name}, {later}.{name}) AS {name}"
            ));
            other.push(format!("{} AS {name}", key_sql(&key.joined)?));
            on.push_str(&format!("{first}.{name} = {later}.{name} AND "));
        }
        other.push(format!("{joined_time} AS {t}"));
        let own = format!("(\nSELECT {}\n{from}\n)", own.join(", "));
        let (with, own) = if stored {
            (
                format!("WITH {stored_rows} AS MATERIALIZED {own}\n"),
                stored_rows,
            )
        } else {
            (String::new(), own)
        };
        format!(
            "{with}SELECT {}, COALESCE({first}.{t}, {later}.{t}) AS {t}, {later}.{t} AS {latest_t}, \
             COALESCE({later}.{side}, 1) AS {side}\nFROM {own} AS {first}\n\
             FULL JOIN (\nSELECT {}, CASE WHEN {joined_time} = {joined_time} THEN 0 ELSE 1 END AS {side}\n\
             FROM {joined}{reached}\n) AS {later} ON {on}{first}.{t} = {later}.{t} \
             AND CASE WHEN {first}.{t} = {first}.{t} THEN 1 ELSE 0 END = {later}.{side}",
            either.join(", "),
            other.join(", "),
        )
    } else {
        let none = format!("CAST(NULL AS {})", time_type(target, &time.joined)?);
        own.push(named(none, "latest_t")?);
        own.push(named("1".to_owned(), "side")?);
        let mut other = vec!["NULL".to_owned(); ports.len()];
        for (_, key) in &keys {
            other.push(key_sql(&key.joined)?);
        }
        other.extend([joined_time.clone(), joined_time, "0".to_owned()]);
        if holds_documents(&ports, &keys) {
            own.push(named(SORTED_BY_POSITION.to_owned(), "wide")?);
            other.push("NULL".to_owned());
            wide = format!("{}, ", quote("wide")?);
        }
        format!(
            "SELECT {}\n{from}\nUNION ALL\nSELECT {}\nFROM {joined}{reached}",
            own.join(", "),
            other.join(", "),
        )
    };
    let earlier = format!(
        "SELECT {columns}, {latest_t}\nFROM (\n\
         SELECT {columns}, {wide}{side}, MAX({latest_t}) OVER ({partition}ORDER BY {t}, {side} {EVERY_EARLIER_ROW}) AS {latest_t}\nFROM (\n\
         {both}\n\
         ) AS {}\n) AS {}\n\
         WHERE {side} <> 0",
        times?, rows?,
    );
    Ok(Stage {
        rest,
        earlier,
        ports,
    })
}

/// Whether a row of the window can be larger than MySQL's sort buffer: with a document, which has no
/// bound, or with more than three values of up to 64 KiB.
fn holds_documents(ports: &IndexMap<String, Arc<FieldRefIR>>, keys: &[(String, &Sides)]) -> bool {
    let carried = ports.values().cloned().map(ExpressionIR::FieldRefIR);
    let values = Vec::from_iter(carried.chain(keys.iter().map(|(_, key)| key.earlier.clone())));
    let count = |names: [&str; 2]| {
        let named = |value: &&ExpressionIR| names.iter().any(|name| is_builtin(value, name));
        values.iter().filter(named).count()
    };
    count(["Json", "Any"]) > 0 || count(["Text", "Bytes"]) > 3
}

/// `test` with a `+` before each column that it compares with a bound, by which SQLite looks up no
/// row. It takes a range for few rows, and where most pass it looks each of these up by an index,
/// which costs more than to read them all.
fn unsought(test: &ExpressionIR) -> ExpressionIR {
    let apart = |side: &ExpressionIR| match side {
        ExpressionIR::FieldRefIR(field) => ExpressionIR::UnaryIR(Arc::new(UnaryIR {
            span: field.span.clone(),
            value_type: field.value_type.clone(),
            operator: "+".to_owned(),
            operand: side.clone(),
        })),
        _ => side.clone(),
    };
    test.rewrite(&mut |node| match node {
        ExpressionIR::ComparisonIR(test) if !matches!(&*test.operator, "==" | "!=") => {
            Some(ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                left: apart(&test.left),
                right: apart(&test.right),
                ..(**test).clone()
            })))
        }
        ExpressionIR::BetweenIR(test) => Some(ExpressionIR::BetweenIR(Arc::new(BetweenIR {
            value: apart(&test.value),
            ..(**test).clone()
        }))),
        // The rows that an `any` looks up are its own.
        ExpressionIR::ExistsIR(_) => Some(node.clone()),
        _ => None,
    })
}

/// Whether the window of the asof JOIN at `position` of `relation` gains on SQLite by a test of the
/// rows before it that most of them can pass: one of columns that the window reads. These SQLite
/// takes from an index that has them all, and for another column it fetches each row from the table,
/// which costs more than such a test saves, but beside one that `finds_few`. Its read of the distinct
/// keys leaves out a LEFT JOIN whose table no later JOIN there reads, and with it the columns that
/// this one compares.
pub(crate) fn helps_window(relation: &RelationIR, position: usize, test: &ExpressionIR) -> bool {
    let mut read: Vec<Arc<FieldRefIR>> = Vec::new();
    for (at, join) in relation.joins.iter().enumerate().take(position + 1).rev() {
        let mut inputs = read.iter().filter_map(_input_of);
        if at == position
            || join.kind != JoinKindIR::Left
            || inputs.any(|input| input == join.target_input)
        {
            read.extend(_field_refs(&Vec::from_iter(&join.condition)));
            let equal = join.hops.iter().flat_map(|hop| &hop.equalities);
            read.extend(equal.flat_map(|key| [key.left.clone(), key.right.clone()]));
        }
    }
    (_field_refs(&[test]).iter()).all(|field| read.iter().any(|own| own.field == field.field))
}

/// Whether a test looks for given values or for rows of another table. Most rows can pass any other.
pub(crate) fn finds_few(test: &ExpressionIR) -> bool {
    match test {
        ExpressionIR::ComparisonIR(test) => test.operator == "==",
        ExpressionIR::MembershipIR(test) => !test.negated,
        ExpressionIR::ExistsIR(_) => true,
        ExpressionIR::BinaryIR(both) if both.operator == "or" => {
            finds_few(&both.left) && finds_few(&both.right)
        }
        ExpressionIR::BinaryIR(both) if both.operator == "and" => {
            finds_few(&both.left) || finds_few(&both.right)
        }
        _ => false,
    }
}

/// One row before the derived table of an asof JOIN, where SQLite expects eight. Its search of the
/// table needs an index that it builds only for more earlier rows than one, and it expects one of
/// a value that few rows of an index share, or of a table that held one when ANALYZE last ran.
pub const EIGHT_ROWS: &str =
    "CROSS JOIN (SELECT 1 FROM (VALUES (1), (1), (1), (1), (1), (1), (1), (1)) LIMIT 1 + 0)";

/// The inputs of one row that SQLite's SQL of the asof JOIN of `relation` has: `EIGHT_ROWS`, and
/// one before a JOIN that follows.
pub fn asof_rows(relation: &RelationIR) -> usize {
    let asof = relation.joins.iter().position(|join| join.latest.is_some());
    asof.map_or(0, |at| 1 + usize::from(at + 1 < relation.joins.len()))
}

/// The JOINs of an asof JOIN in SQLite SQL. `earlier` holds the FROM line and the JOIN lines before
/// this JOIN, `joined` the joined table with its alias, `keyword` the JOIN's SQL word.
///
/// A derived table runs over the earlier keys and times (`side` 1) and the joined ones (`side` 0),
/// and carries the latest joined time of each key so far. A joined row at the time of an earlier one
/// sorts before it. The JOIN behind it reads every row of that time. Both are inside one derived
/// table.
///
/// Any plan that pairs the earlier and the joined rows by their keys alone takes the product of
/// both, so none may follow from the indexes and the statistics of the tables or from the reader's
/// tests. A LIMIT keeps a derived table apart: SQLite searches the joined rows after the window by
/// an index that it builds for them, and no test of the reader comes into the whole. CROSS JOIN
/// keeps the written order. A LEFT JOIN of the whole would not, as SQLite makes it an INNER one
/// where the WHERE tests a joined field, so the earlier keys and times that find nothing are rows of
/// the derived table.
pub fn window_lines(
    relation: &RelationIR,
    join: &JoinIR,
    keyword: &str,
    earlier: &[String],
    joined: &str,
    target: &JoinTarget,
) -> SqlResultOf<Vec<String>> {
    let (keys, time) = tests(join, target)?;
    let [times, reach, latest] =
        ["__pietto_times", "__pietto_reach", "__pietto_latest"].map(|base| alias(relation, base));
    let quote = target.quote;
    let render = |value: &ExpressionIR| (target.render)(value);
    let named = |sql: String, name: &str| Ok::<_, SqlError>(format!("{sql} AS {}", quote(name)?));
    let test = |left: &ExpressionIR, operator, right: &ExpressionIR| {
        render(&compared(left, operator, right))
    };
    // Each key with the name of its column.
    let keys: Vec<(String, &Sides)> = (keys.iter().enumerate())
        .map(|(n, key)| (format!("k{}", n + 1), key))
        .collect();
    let side = quote("side")?;

    let present = (keys.iter().map(|(_, key)| key))
        .chain([&&time])
        .map(|item| Ok(format!("{} IS NOT NULL", render(&item.earlier)?)))
        .collect::<SqlResultOf<Vec<_>>>()?;
    // The rows that the WHERE leaves out need no latest row. An `any` over a relation of the file stays
    // in the WHERE alone.
    let position = usize::try_from(join.target_input - 1).map_err(|_| refused(target))?;
    let filter = earlier_rows(relation, position, true)?.0.filter;
    let filter = filter.filter(|_| target.early);
    let tests: Vec<_> = (filter
        .iter()
        .flat_map(|filter| conjuncts(&filter.expression)))
    .filter(|test| !reads_table(test))
    .collect();
    let few = tests.iter().any(|test| finds_few(test));
    let tests = (tests.into_iter())
        .filter(|test| few || helps_window(relation, position, test))
        .map(|test| render(&unsought(test)))
        .collect::<SqlResultOf<Vec<_>>>()?;
    let known = [&present[..], &tests].concat();
    let known = format!(
        "{}\nWHERE {}",
        earlier.join("\n"),
        render_conjunction_sql(&known)
    );
    let mut earlier = earlier.join("\n");
    if !tests.is_empty() {
        earlier = format!("{earlier}\nWHERE {}", render_conjunction_sql(&tests));
    }

    // The latest earlier time of each key: a later joined row is the latest of no earlier row.
    let reached = {
        let (mut items, mut group, mut on) = (Vec::new(), Vec::new(), Vec::new());
        for (name, key) in &keys {
            group.push(render(&key.earlier)?);
            items.push(named(render(&key.earlier)?, name)?);
            on.push(test(
                &key.joined,
                "==",
                &column(&key.earlier, &reach, name),
            )?);
        }
        items.push(named(format!("MAX({})", render(&time.earlier)?), "t")?);
        on.push(test(
            &time.joined,
            "<=",
            &column(&time.earlier, &reach, "t"),
        )?);
        let group = if group.is_empty() {
            String::new()
        } else {
            format!("\nGROUP BY {}", group.join(", "))
        };
        format!(
            "\nINNER JOIN (\nSELECT {}\n{known}{group}\n) AS {} ON {}",
            items.join(", "),
            quote(&reach)?,
            render_conjunction_sql(&on)
        )
    };

    let (mut before, mut after, mut items) = (Vec::new(), Vec::new(), Vec::new());
    let (mut partition, mut back) = (Vec::new(), Vec::new());
    for (name, key) in &keys {
        before.push(named(render(&key.earlier)?, name)?);
        after.push(named(render(&key.joined)?, name)?);
        let all = render(&column(&key.earlier, &times, name))?;
        items.push(named(all.clone(), name)?);
        partition.push(all);
        back.push(test(
            &key.joined,
            "==",
            &column(&key.earlier, &latest, name),
        )?);
    }
    back.push(test(
        &time.joined,
        "==",
        &column(&time.joined, &latest, "latest_t"),
    )?);
    let outer = join.kind == JoinKindIR::Left;
    let mut moment = render(&time.earlier)?;
    if outer && !keys.is_empty() {
        // An earlier row with a NULL key matches nothing: such rows share few rows of the window.
        let present = render_conjunction_sql(&present[..keys.len()]);
        moment = format!("CASE WHEN {present} THEN {moment} END");
    }
    before.push(named(moment.clone(), "t")?);
    let none = format!("CAST(NULL AS {})", time_type(target, &time.joined)?);
    before.push(named(none, "latest_t")?);
    before.push(format!("1 AS {side}"));
    after.push(named(render(&time.joined)?, "t")?);
    after.push(named(render(&time.joined)?, "latest_t")?);
    after.push(format!("0 AS {side}"));
    let (at, sided) = (
        render(&column(&time.earlier, &times, "t"))?,
        format!("{}.{side}", quote(&times)?),
    );
    items.push(named(at.clone(), "t")?);
    items.push(format!("{sided} AS {side}"));
    let partition = if partition.is_empty() {
        String::new()
    } else {
        format!("PARTITION BY {} ", partition.join(", "))
    };
    let running = format!(
        "MAX({}) OVER ({partition}ORDER BY {at}, {sided} ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)",
        render(&column(&time.joined, &times, "latest_t"))?
    );
    items.push(named(running, "latest_t")?);

    let (_, name) = joined.rsplit_once(" AS ").ok_or_else(|| refused(target))?;
    let fields: BTreeSet<String> = source_order(relation_expressions(relation))
        .filter_map(|item| match item {
            ExpressionIR::FieldRefIR(field) if _input_of(&field) == Some(join.target_input) => {
                Some(field.field.as_ref()?.name.clone())
            }
            _ => None,
        })
        .collect();
    let mut used: BTreeSet<String> = fields.iter().map(|field| casefold(field)).collect();
    let mut read = Vec::new();
    for field in &fields {
        check_derived_name(field)?;
        let column = quote(field)?;
        read.push(format!("{name}.{column} AS {column}"));
    }
    let read = read.join(", ");
    // The earlier keys and time beside the joined fields, under names that none of these has.
    let (mut handed, mut on) = (Vec::new(), Vec::new());
    let earlier_keys = (keys.iter()).map(|(name, key)| Ok((name.as_str(), render(&key.earlier)?)));
    for item in earlier_keys.chain([Ok(("t", moment))]) {
        let (base, value) = item?;
        let names = std::iter::once(base.to_owned()).chain((2..).map(|n| format!("{base}_{n}")));
        let own = quote(&generated(names, &mut used))?;
        handed.push(format!("{}.{} AS {own}", quote(&latest)?, quote(base)?));
        on.push(format!("{name}.{own} IS {value}"));
    }
    if used.len() > SQLITE_COLUMNS {
        return Err((target.error)(format!(
            "SQLite reads at most {SQLITE_COLUMNS} columns from one table; the keys and the time of an asof JOIN count beside the fields that the query reads"
        )));
    }
    let keyword = if outer { keyword } else { "CROSS JOIN" };
    let latest = quote(&latest)?;
    let mut lines = vec![EIGHT_ROWS.to_owned()];
    lines.push(format!(
        "CROSS JOIN (\nSELECT {read}, {}\nFROM (\nSELECT {}\nFROM (\nSELECT DISTINCT {}\n{}\nUNION ALL\nSELECT {}\nFROM {joined}{reached}\n) AS {}\n) AS {latest}\n{keyword} (\nSELECT {read}\nFROM {joined}{reached}\nLIMIT -1\n) AS {name} ON {}\nWHERE {latest}.{side} <> 0\nLIMIT -1\n) AS {name} ON {}",
        handed.join(", "),
        items.join(", "),
        before.join(", "),
        if outer { &earlier } else { &known },
        after.join(", "),
        quote(&times)?,
        render_conjunction_sql(&back),
        render_conjunction_sql(&on)
    ));
    if asof_rows(relation) > 1 {
        // SQLite keeps an input after a CROSS JOIN behind those before it, but not behind the one
        // that it joins. It would pair each earlier row with the rows of a later input that a test
        // of the reader finds. One row more, by a CROSS JOIN of its own, ends that.
        lines.push("CROSS JOIN (SELECT 1)".to_owned());
    }
    Ok(lines)
}

/// The latest time of the joined relation of `join` for the keys of an earlier row, at or before its
/// own time: a subquery that is NULL where none matches.
fn last_time(
    relation: &RelationIR,
    join: &JoinIR,
    joined: &str,
    target: &JoinTarget,
) -> SqlResultOf<String> {
    let later = alias(relation, "__pietto_later");
    let of_later = |field: &Arc<FieldRefIR>| {
        Arc::new(FieldRefIR {
            qualifier: vec![later.clone()],
            ..(**field).clone()
        })
    };
    let (condition, time) = (join.condition.as_ref())
        .zip(join.latest.as_ref())
        .ok_or_else(|| refused(target))?;
    let condition = condition.rewrite_field_refs(&mut |field| {
        (_input_of(field) == Some(join.target_input)).then(|| of_later(field))
    });
    let binding = usize::try_from(join.target_input)
        .ok()
        .and_then(|input| relation.inputs.get(input))
        .ok_or_else(|| refused(target))?;
    let table = joined
        .strip_suffix(&(target.quote)(&binding.binding)?)
        .ok_or_else(|| refused(target))?;
    let found = (target.render)(&ExpressionIR::FieldRefIR(of_later(time)))?;
    let rows = format!("{table}{}", (target.quote)(&later)?);
    let subquery = |condition: &str| {
        format!("(SELECT {found} FROM {rows} WHERE {condition} ORDER BY {found}{LAST_TIME}")
    };
    match target.search {
        Some(search) => search(&condition, &binding.target, &later, &rows, &subquery),
        None => Ok(subquery(&(target.render)(&condition)?)),
    }
}

/// The test beside the JOIN's own condition that the joined row has the time of `last_time`. By an
/// index MySQL runs that subquery twice for each earlier row with `<=>`, and three times with `=`.
/// Where it is NULL, the JOIN's own condition leaves out each joined row with a NULL time.
pub fn latest_time(
    relation: &RelationIR,
    join: &JoinIR,
    time: &Arc<FieldRefIR>,
    joined: &str,
    target: &JoinTarget,
) -> SqlResultOf<String> {
    Ok(format!(
        "{} <=> {}",
        (target.render)(&ExpressionIR::FieldRefIR(time.clone()))?,
        last_time(relation, join, joined, target)?,
    ))
}
