#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: the tests of a reader in the relation that MySQL stores for it.
//!
//! MySQL computes a relation of groups or windows whole before its reader tests a row, and Pietto's
//! SQL fails for a zero divisor also in a group that the reader leaves out: `v = a / b` beside
//! `m = max(b)` where the reader asks `m != 0`. PostgreSQL moves such a test into the relation, and
//! MySQL some of them, by its settings. Here the relation takes a copy of each test that may leave
//! out a row for which it could fail: in its WHERE a test of its keys, which `filter_guards` then
//! has as one of its own, and in its HAVING a test of anything else.
//!
//! MySQL adds the tests that it moves behind that HAVING, where a NULL does not end the AND: it
//! computes `100 / count(b)` for a group whose test before is None. A relation with a HAVING beside
//! a test that can fail therefore has all of them from here, as one test that is TRUE or FALSE.
// server fault: groups-computed-before-the-test-of-their-reader, null-before-a-test-added-to-a-having

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    ExistsIR, ExpressionIR, FieldRefIR, FilterIR, JoinIR, JoinKindIR, RelationIR,
    ResultPredicateIR, SourceSpan, SymbolId,
};

use crate::sql::filter_guards::{
    GUARD_SIZE, Input, Name, Origin, columns, computes, fails_early, inputs, is_column, is_grouped,
    is_one, leaves_out, logical, named, pushing_keys, same, source, tests_of, truth,
};
use crate::sql::joins::{ConditionOf, joined_tests};
use crate::sql::mysql_ctes::{Nulls, input_ordinal, is_null, merges};
use crate::sql::mysql_durations::read_through;
use crate::sql::mysql_expressions::{
    fails_itself, raises_itself, render_mysql_expression, without_plus,
};
use crate::sql::relations::{_exists_reads, is_window, source_order};

/// A test that a row of a relation must pass for the one reader of the relation to show it.
#[derive(Clone, Copy)]
struct Asked<T = ExpressionIR> {
    /// Over the outputs of the relation.
    test: T,
    /// Whether MySQL moves one of its place into a relation that it stores, whatever stands before it.
    moves: bool,
    /// Whether MySQL leaves this one in a relation above, where it can fail (`moved`).
    left: bool,
    /// Whether it takes a column of this one, or of one before it, for no key of a relation above.
    unseen: bool,
    /// The place of its condition among those of the row: a guard holds tests of the earlier ones,
    /// and those before it in its own.
    level: usize,
}

/// All of them in the order of the reader. None is a test of anything else.
type Shown = Vec<Option<Asked>>;

/// How the statement reads a relation.
struct Read {
    /// None where the tests are too large.
    shown: Option<Shown>,
    /// Whether MySQL moves a test of the relation itself on once it has merged the relation into its
    /// reader: not from the table of an outer JOIN nor from an antijoin.
    moves: bool,
    /// Whether one place reads it, and each reader above. MySQL moves nothing into what two read.
    once: bool,
}

/// How many literals the copies of one relation may hold.
pub const LITERALS: usize = 2_000;

/// The outputs that are the same column as an earlier one of their relation, with its name.
type Renamed = HashMap<Name, String>;

/// Those of a statement, and those that MySQL takes for the same column too. It compares items: a
/// merged relation has one for each output, or the one below where that is of another merged one.
struct Names {
    all: Renamed,
    seen: Renamed,
}

fn origin(relation: &RelationIR, column: &ExpressionIR, renamed: &Renamed) -> Option<Origin> {
    let (input, name) = source(relation, column)?;
    Some((input, renamed.get(&name).cloned().unwrap_or(name.1)))
}

/// Those of a statement, whose relations come after those that they read, where both the relation
/// and that of the column are `of` some.
fn renamed(statement: &[&Arc<RelationIR>], of: &dyn Fn(&SymbolId) -> bool) -> Renamed {
    let mut found = Renamed::new();
    for relation in statement.iter().filter(|relation| of(&relation.symbol)) {
        let mut first = HashMap::new();
        for item in &relation.projections {
            let value = without_plus(&item.expression);
            let read = source(relation, value).filter(|(_, (read, _))| of(read));
            let column = read.and_then(|_| origin(relation, value, &found));
            let Some((column, name)) = column.zip(item.name.as_ref()) else {
                continue;
            };
            let known = first.entry(column).or_insert(name);
            if *known != name {
                found.insert((relation.symbol.clone(), name.clone()), known.to_string());
            }
        }
    }
    found
}

/// What a relation computes a column from that a test of it reads.
pub type ValueOf = for<'a> fn(&'a RelationIR, &'a ExpressionIR) -> Option<&'a ExpressionIR>;

/// The output of a relation that a column of its reader names.
pub fn output_of<'a>(
    relation: &'a RelationIR,
    column: &'a ExpressionIR,
) -> Option<&'a ExpressionIR> {
    let name = match column {
        ExpressionIR::FieldRefIR(field) => &field.name,
        ExpressionIR::AnyFieldIR(field) => &field.name,
        _ => return None,
    };
    let mut outputs = relation.projections.iter();
    let output = outputs.find(|item| item.name.as_ref() == Some(name))?;
    Some(&output.expression)
}

/// The column or output that the QUALIFY of a relation names.
fn own_value<'a>(relation: &'a RelationIR, column: &'a ExpressionIR) -> Option<&'a ExpressionIR> {
    is_column(column).then(|| named(relation, column))
}

/// A test of the outputs of a relation over what the relation computes them from.
pub fn computed(test: &ExpressionIR, relation: &RelationIR, value_of: ValueOf) -> ExpressionIR {
    match value_of(relation, test) {
        Some(value) => read_through(test, value),
        None => test.map_expression_fields(|part| computed(part, relation, value_of)),
    }
}

/// Takes the size of a test from what is `left` for names and operations, and for literals. None
/// where that is too little.
pub fn take(left: &mut [usize; 2], test: &ExpressionIR) -> Option<()> {
    for item in source_order(vec![test.clone()]) {
        let left = &mut left[usize::from(matches!(item, ExpressionIR::LiteralIR(_)))];
        *left = left.checked_sub(1)?;
    }
    Some(())
}

/// Whether an expression holds an `any`: MySQL may refuse a second read of its relation.
pub fn reads_relation(expression: &ExpressionIR) -> bool {
    source_order(vec![expression.clone()]).any(|item| matches!(item, ExpressionIR::ExistsIR(_)))
}

/// A test of a relation's own condition for its inputs.
fn own_test(test: &ExpressionIR, moves: bool, level: usize) -> Option<Asked<&ExpressionIR>> {
    Some(Asked {
        test,
        moves,
        left: false,
        unseen: false,
        level,
    })
}

/// Those tests that read one input of a relation alone.
fn of_input<'a>(
    relation: &RelationIR,
    input: &Input,
    tests: impl Iterator<Item = Option<Asked<&'a ExpressionIR>>>,
) -> Shown {
    let is_of =
        |column: &ExpressionIR| source(relation, column).is_some_and(|(of, _)| of == *input);
    let reads = |test: &ExpressionIR| {
        let columns = columns(test);
        !columns.is_empty() && columns.into_iter().all(is_of) && !reads_relation(test)
    };
    let asked = |asked: Asked<&ExpressionIR>| {
        let test = Some(asked.test).filter(|test| reads(test))?.clone();
        Some(Asked {
            test,
            moves: asked.moves,
            left: asked.left,
            unseen: asked.unseen,
            level: asked.level,
        })
    };
    tests.map(|test| test.and_then(asked)).collect()
}

/// Where a relation can test its rows for a reader.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Before it groups them and computes its windows.
    Rows,
    Groups,
}

/// The place of a test that reads `values` among the outputs of a relation with these
/// `pushing_keys`, those of its groups first, where two columns of one `origin` are one.
fn place(
    relation: &RelationIR,
    keys: &[Vec<ExpressionIR>],
    grouped: bool,
    values: &[&ExpressionIR],
    origin: &dyn Fn(&ExpressionIR) -> Option<Origin>,
) -> Option<Place> {
    let are_keys = |keys: &Vec<ExpressionIR>| {
        let mut values = values.iter();
        values.all(|value| (keys.iter()).any(|key| is_one(named(relation, key), value, origin)))
    };
    let (groups, windows) = keys.split_at(usize::from(grouped));
    if !windows.iter().all(are_keys) {
        None
    } else if groups.iter().all(are_keys) {
        Some(Place::Rows)
    } else {
        let has_window = |value: &&ExpressionIR| {
            source_order(vec![(*value).clone()]).any(|item| is_window(&item))
        };
        (!values.iter().any(has_window)).then_some(Place::Groups)
    }
}

/// A test of a reader over what the relation computes its outputs from.
struct Moved {
    test: ExpressionIR,
    place: Place,
    /// `Asked::moves`, where MySQL cannot leave it behind for the tests before it (`moved`).
    moves: bool,
    /// `Asked::left`, `Asked::unseen` and `Asked::level` for a relation below.
    left: bool,
    unseen: bool,
    level: usize,
    /// The parts that Pietto's SQL can fail for.
    faults: Vec<ExpressionIR>,
    /// Whether MySQL can fail for it, by one of these or by a number outside its type, and whether
    /// for a part that no output computes.
    fails: bool,
    adds: bool,
    /// Whether the reader's test `chooses` among the outputs.
    chooses: bool,
    /// Whether a test of the groups stands before it.
    behind: bool,
}

/// The tests that a relation can have for its reader, after those of its own QUALIFY behind a
/// HAVING, which MySQL moves as it does a reader's. None where they are too large for a copy.
/// `raising` is None where the relation takes none, and only those that it reads can.
///
/// MySQL leaves a test in the reader where the guard around a value in it holds one before it that
/// it leaves there, or where it takes the key for another column. A copy without the tests before
/// it would then fail for a row that these remove, so one that can fail for a part of its own does
/// not count as moved there, nor does one that can fail after it.
fn moved(
    relation: &RelationIR,
    shown: &Shown,
    raising: Option<&HashSet<Name>>,
    names: &Names,
) -> Option<Vec<Option<Moved>>> {
    let has_having = relation.result_predicate.is_some();
    let qualify = relation.qualify.iter().filter(|_| has_having);
    let qualify: Vec<_> = qualify
        .flat_map(|qualify| tests_of(&qualify.expression))
        .collect();
    let qualify = qualify.iter();
    let qualify = qualify.map(|test| Some((own_test(test, true, 0)?, own_value as ValueOf)));
    let takes = relation.limit.is_none() && (has_having || relation.qualify.is_none());
    let shown = shown.iter().map(|asked| {
        let asked = asked.as_ref().filter(|_| takes)?;
        // MySQL moves nothing into one with a QUALIFY where that ends in a LIMIT (`Ctes::kept`).
        let moves = asked.moves && relation.qualify.is_none();
        let asked = Asked {
            test: &asked.test,
            moves,
            left: asked.left,
            unseen: asked.unseen,
            level: asked.level,
        };
        Some((asked, output_of as ValueOf))
    });
    let asked: Vec<_> = qualify.chain(shown).collect();
    if asked.is_empty() {
        return Some(Vec::new());
    }
    let (keys, grouped) = (pushing_keys(relation), is_grouped(relation));
    let outputs = relation.projections.iter().map(|item| &item.expression);
    let outputs = outputs.chain(&relation.group_keys);
    let outputs = outputs.filter(|_| raising.is_some());
    let outputs: Vec<_> = outputs.flat_map(always).collect();
    let is_output = |part: &ExpressionIR| outputs.iter().any(|output| same(output, part));
    let mut room = [GUARD_SIZE, LITERALS];
    let mut found = Vec::new();
    let mut behind = has_having;
    // Whether one so far has no copy here, the lowest level of those of them that read this relation
    // alone, whether MySQL takes a column of one for no key, and whether it leaves one in the reader.
    let (mut misses, mut stays, mut unseen, mut skipped) = (false, usize::MAX, false, false);
    for asked in asked {
        let Some((asked, value_of)) = asked else {
            misses = true;
            found.push(None);
            continue;
        };
        let read = columns(asked.test).into_iter();
        let read: Option<Vec<_>> = read.map(|column| value_of(relation, column)).collect();
        let placed = |renamed| {
            let origin = |column: &ExpressionIR| origin(relation, column, renamed);
            place(relation, &keys, grouped, read.as_ref()?, &origin)
        };
        let Some(place) = placed(&names.all) else {
            misses = true;
            stays = stays.min(asked.level);
            found.push(None);
            continue;
        };
        unseen |= asked.unseen || placed(&names.seen) != Some(place);
        let chooses = chooses(asked.test);
        let test = computed(asked.test, relation, value_of);
        take(&mut room, &test)?;
        let faults = raising.map(|raising| faults(relation, &test, raising, raises_itself));
        let faults: Vec<_> = faults.into_iter().flatten().collect();
        let fails = raising.is_some_and(|raising| can_fail(relation, &test, raising));
        let adds = raising.is_some_and(|raising| adds(relation, &test, raising, &is_output));
        let is_guarded = stays <= asked.level && computes(asked.test, raises_itself);
        let left = asked.left || is_guarded || misses && unseen;
        skipped |= asked.moves && adds && left;
        let moves = asked.moves && !(skipped && fails);
        if adds && !moves {
            misses = true;
            stays = stays.min(asked.level);
        }
        found.push((!reads_relation(&test)).then_some(Moved {
            place,
            moves,
            left,
            unseen,
            level: asked.level,
            chooses,
            behind,
            fails,
            adds,
            faults,
            test,
        }));
        behind |= place == Place::Groups;
    }
    Some(found)
}

/// Whether a test is not true where the columns that `missing` finds are None.
fn fails_without(test: &ExpressionIR, missing: &dyn Fn(&FieldRefIR) -> bool) -> bool {
    let is_null = |value| is_null(value, Nulls::Any, missing);
    match test {
        ExpressionIR::BinaryIR(node) if node.operator == "or" => {
            fails_without(&node.left, missing) && fails_without(&node.right, missing)
        }
        ExpressionIR::IsNullIR(node) => node.negated && is_null(&node.value),
        ExpressionIR::UnaryIR(not) => match &not.operand {
            ExpressionIR::IsNullIR(node) => !node.negated && is_null(&node.value),
            _ => is_null(test),
        },
        _ => is_null(test),
    }
}

/// The tests of other relations from which MySQL moves nothing: it joins them as antijoins, or
/// inside one, and as semijoins where the relation is in a place that it moves nothing from.
fn left_behind(relation: &RelationIR, moves: bool) -> HashSet<*const ExistsIR> {
    let inner = |join: &&Arc<JoinIR>| join.kind == JoinKindIR::Inner;
    let ons = relation.joins.iter().filter(inner);
    let ons = ons.filter_map(|join| join.condition.as_ref());
    let filter = relation.filter.iter().map(|filter| &filter.expression);
    let mut pending: Vec<_> = (ons.chain(filter))
        .flat_map(|condition| joined_tests(condition, ConditionOf::Statement))
        .map(|(test, semijoin)| (test, semijoin && moves))
        .collect();
    let mut found = HashSet::new();
    while let Some((test, moves)) = pending.pop() {
        if !moves {
            found.insert(Arc::as_ptr(test));
        }
        let inside = joined_tests(&test.predicate, ConditionOf::Any).into_iter();
        pending.extend(inside.map(|(test, semijoin)| (test, semijoin && moves)));
    }
    found
}

/// Whether MySQL can fail for a test, by the columns `raising` too: not for what an aggregate reads
/// nor for a group key, which it computes for each row in any case.
fn can_fail(relation: &RelationIR, test: &ExpressionIR, raising: &HashSet<Name>) -> bool {
    if (relation.group_keys.iter()).any(|key| same(named(relation, key), test)) {
        return false;
    }
    fails_itself(test) && !columns(test).is_empty()
        || source(relation, test).is_some_and(|(_, name)| raising.contains(&name))
        || !matches!(test, ExpressionIR::AggregateCallIR(_))
            && (test.nested_expressions().into_iter()).any(|part| can_fail(relation, part, raising))
}

/// Where a test stands in the source of a clause, None for one from elsewhere.
fn place_in(clause: &SourceSpan, test: &ExpressionIR) -> Option<(i64, i64)> {
    let start = |span: &SourceSpan| (span.line, span.column);
    let test = test.span();
    (test.path == clause.path && start(clause) <= start(test)).then(|| start(test))
}

/// Whether a test of the query over the groups of a `having` is of the same `having` as one of the
/// relation's own, and stands before it.
fn is_before(relation: &RelationIR, test: &ExpressionIR, own: &ExpressionIR) -> bool {
    relation.result_predicate.as_ref().is_some_and(|having| {
        let places = place_in(&having.span, test).zip(place_in(&having.span, own));
        places.is_some_and(|(test, own)| test < own)
    })
}

/// The tests of a relation's HAVING that its WHERE needs too, where MySQL moves one of the keys that
/// can fail there: those of the keys. One that can fail itself is among them only behind each
/// before it, or where that test computes the same, and none that such a test `is_before`.
fn keys_first(
    relation: &RelationIR,
    own: &[Option<Moved>],
    raising: &HashSet<Name>,
) -> Vec<ExpressionIR> {
    let moved = own.iter().flatten();
    let moved: Vec<_> = moved
        .filter(|moved| moved.fails && moved.place == Place::Rows)
        .map(|moved| moved.test.clone())
        .collect();
    let known = source_order(moved.clone());
    let known: HashSet<_> = known
        .filter_map(|part| render_mysql_expression(&part).ok())
        .collect();
    let is_known =
        |part: &ExpressionIR| render_mysql_expression(part).is_ok_and(|part| known.contains(&part));
    let having = relation
        .result_predicate
        .iter()
        .filter(|_| !known.is_empty());
    let mut found = Vec::new();
    let mut complete = true;
    for test in having.flat_map(|having| tests_of(&having.expression)) {
        let precedes = !moved.iter().all(|moved| is_before(relation, moved, &test));
        let read = columns(&test);
        let is_key = |column: &&ExpressionIR| !matches!(column, ExpressionIR::AggregateCallIR(_));
        let of_keys = !read.is_empty() && read.iter().all(is_key) && !reads_relation(&test);
        if precedes && of_keys && (complete || !adds(relation, &test, raising, &is_known)) {
            found.push(test);
        } else {
            complete = false;
        }
    }
    found
}

/// What a row of each input must pass for its reader to show it, where a row of the reader itself
/// must pass `own`, and tests its `keys_first`, and whether MySQL moves tests from the place of the
/// input, where it `moves` those of the reader.
fn asked_of(
    relation: &RelationIR,
    own: &[Option<Moved>],
    keys_first: &[ExpressionIR],
    moves: bool,
) -> Vec<(Arc<SymbolId>, Shown, bool)> {
    let joins = &relation.joins[..];
    let mut filter = Vec::new();
    if let Some(own) = &relation.filter {
        filter = tests_of(&own.expression);
        // The query over the groups of a `having` tests in another order than the author's.
        if (filter.iter()).all(|test| place_in(&own.span, test).is_some()) {
            filter.sort_by_key(|test| place_in(&own.span, test));
        }
    }
    // A test of the keys holds for each row of a group. MySQL leaves one of the HAVING there.
    let having = relation.result_predicate.iter();
    let having: Vec<_> = having
        .flat_map(|having| tests_of(&having.expression))
        .collect();
    let of_having = |test| own_test(test, moves && keys_first.contains(test), joins.len());
    let mut having = having.iter().peekable();
    let mut tests: Vec<_> = filter
        .iter()
        .map(|test| own_test(test, moves, joins.len()))
        .collect();
    for moved in own {
        let moved = moved.as_ref();
        let precedes = |test| moved.is_some_and(|moved| is_before(relation, &moved.test, test));
        while let Some(test) = having.next_if(|test| !precedes(test)) {
            tests.push(of_having(test));
        }
        let of_rows = moved.filter(|moved| moved.place == Place::Rows);
        tests.push(of_rows.map(|moved| Asked {
            test: &moved.test,
            moves: moved.moves,
            left: moved.left,
            unseen: moved.unseen,
            level: joins.len() + 1 + moved.level,
        }));
    }
    tests.extend(having.map(of_having));
    let ons = joins.iter();
    let ons = ons.map(|join| join.condition.iter().flat_map(tests_of).collect::<Vec<_>>());
    let ons: Vec<_> = ons.collect();
    let fails_for = |test: &ExpressionIR, row: usize| {
        fails_without(test, &|field| input_ordinal(field).unwrap_or(0) == row)
    };
    // The tests that a row must pass behind each JOIN, by its position. An outer JOIN is an inner
    // one where such a test wants the row that it can leave out, and a FULL one keeps that row.
    let wanted = (tests.iter().flatten()).map(|asked| (joins.len(), asked.test));
    let mut wanted: Vec<_> = wanted.collect();
    let mut inner = vec![true; joins.len()];
    let mut extended = HashSet::new();
    for (position, join) in joins.iter().enumerate().rev() {
        let is_target = |row| usize::try_from(join.target_input) == Ok(row);
        let rows = (0..relation.inputs.len()).filter(|row| leaves_out(join, *row));
        let (target, before): (Vec<_>, Vec<_>) = rows.partition(|row| is_target(*row));
        let sides = [target, before].map(|rows| {
            let mut each = rows.iter();
            let wants = each.any(|row| wanted.iter().any(|(_, test)| fails_for(test, *row)));
            (rows, wants)
        });
        inner[position] = match join.kind {
            JoinKindIR::Left | JoinKindIR::Right => sides.iter().any(|(_, wants)| *wants),
            kind => !matches!(kind, JoinKindIR::Full | JoinKindIR::Anti),
        };
        let left_out = sides.into_iter().filter(|(_, wants)| !wants);
        extended.extend(left_out.flat_map(|(rows, _)| rows));
        if inner[position] || join.kind == JoinKindIR::Right {
            wanted.extend(ons[position].iter().map(|test| (position, test)));
        }
    }
    let of_row = |(input, target): (Input, Arc<SymbolId>)| {
        let row = input.place();
        // A row that is gone before the JOIN at `end` can give way to none, which must not be shown
        // either. No asof JOIN can find an earlier one: it takes the latest row of a source alone.
        let shown = |end: usize| {
            let last = joins[..end].iter().rposition(|join| leaves_out(join, row));
            last.is_none_or(|last| {
                (wanted.iter()).any(|(position, test)| *position > last && fails_for(test, row))
            })
        };
        // MySQL moves nothing into the table of an outer JOIN.
        let moves = moves && !extended.contains(&row);
        let ons = joins.iter().enumerate().flat_map(|(position, join)| {
            let is_target = usize::try_from(join.target_input) == Ok(row);
            let removes = match join.kind {
                JoinKindIR::Full => false,
                JoinKindIR::Anti => is_target,
                _ => inner[position] || leaves_out(join, row),
            };
            let removes = removes && shown(position);
            let moves = moves && join.kind != JoinKindIR::Anti;
            (ons[position].iter())
                .map(move |test| own_test(test, moves, position).filter(|_| removes))
        });
        let shown = shown(joins.len());
        let tests = tests.iter().map(|test| {
            let asked = test.filter(|_| shown)?;
            Some(Asked {
                moves: asked.moves && moves,
                ..asked
            })
        });
        let mut anti = joins.iter().filter(|join| join.kind == JoinKindIR::Anti);
        let is_anti = anti.any(|join| usize::try_from(join.target_input) == Ok(row));
        let asked = of_input(relation, &input, ons.chain(tests));
        (target, asked, moves && !is_anti)
    };
    inputs(relation).into_iter().map(of_row).collect()
}

/// Whether MySQL stores the rows of a relation before it reads them. One with a `distinct` and no
/// other of these computes nothing: a file refuses it.
fn is_stored(relation: &RelationIR) -> bool {
    !pushing_keys(relation).is_empty()
}

/// The parts of a value of a relation that `can_fail`, or that read one of the columns `raising`.
fn faults<'a>(
    relation: &'a RelationIR,
    value: &ExpressionIR,
    raising: &'a HashSet<Name>,
    can_fail: fn(&ExpressionIR) -> bool,
) -> impl Iterator<Item = ExpressionIR> + use<'a> {
    source_order(vec![value.clone()]).filter(move |item| {
        can_fail(item) && !columns(item).is_empty()
            || source(relation, item).is_some_and(|(_, name)| raising.contains(&name))
    })
}

/// The part of a value that MySQL computes first where it computes the others only if that asks for
/// them.
fn asking(value: &ExpressionIR) -> Option<&ExpressionIR> {
    match value {
        ExpressionIR::ConditionalIR(node) => Some(&node.condition),
        ExpressionIR::BinaryIR(node) if matches!(node.operator.as_str(), "and" | "or") => {
            Some(&node.left)
        }
        ExpressionIR::CallIR(call) if call.callee == "coalesce" => call.arguments.first(),
        _ => None,
    }
}

/// Whether MySQL computes a part of a value only where another part asks for it.
fn chooses(value: &ExpressionIR) -> bool {
    source_order(vec![value.clone()]).any(|item| asking(&item).is_some())
}

/// The value and its parts that MySQL computes wherever it computes the value.
fn always(value: &ExpressionIR) -> Vec<&ExpressionIR> {
    let parts = asking(value).map_or_else(|| value.nested_expressions(), |first| vec![first]);
    let mut found = vec![value];
    found.extend(parts.into_iter().flat_map(always));
    found
}

/// Whether MySQL can fail for a part of a value that is in none of those `known`.
fn adds(
    relation: &RelationIR,
    value: &ExpressionIR,
    raising: &HashSet<Name>,
    known: &dyn Fn(&ExpressionIR) -> bool,
) -> bool {
    let Some(first) = faults(relation, value, raising, fails_itself).next() else {
        return false;
    };
    let mut parts = value.nested_expressions().into_iter();
    !known(value) && (first == *value || parts.any(|part| adds(relation, part, raising, known)))
}

/// The relations of a statement, each after those that it reads, where each that MySQL stores, or
/// that is one of `kept`, tests its rows as its one reader does.
pub fn filter_stored(
    statement: &[&Arc<RelationIR>],
    kept: &HashSet<Arc<SymbolId>>,
) -> Vec<Arc<RelationIR>> {
    // The columns that MySQL computes where it reads them.
    let mut raising = HashSet::new();
    let mut values: HashMap<_, Vec<_>> = HashMap::new();
    for relation in statement {
        let raises = |value: &&ExpressionIR| {
            let mut found = faults(relation, value, &raising, raises_itself);
            found.next().is_some()
        };
        let outputs = relation.projections.iter().map(|item| &item.expression);
        let found = outputs.chain(&relation.group_keys).filter(raises);
        let found: Vec<_> = found.cloned().collect();
        if !is_stored(relation) && !kept.contains(&relation.symbol) {
            let outputs = relation.projections.iter();
            let outputs = outputs.filter(|item| found.contains(&item.expression));
            raising.extend(
                outputs.filter_map(|item| Some((relation.symbol.clone(), item.name.clone()?))),
            );
        } else if !found.is_empty() {
            let found = found
                .iter()
                .flat_map(|value| faults(relation, value, &raising, raises_itself));
            values.insert(&relation.symbol, found.collect());
        }
    }
    let mut written: Vec<_> = statement.iter().map(|item| (*item).clone()).collect();
    if values.is_empty() && statement.iter().all(|item| item.result_predicate.is_none()) {
        return written;
    }
    let merged = statement.iter().filter(|item| merges(item, &|_| false));
    let merged: HashSet<&SymbolId> = merged.map(|item| &*item.symbol).collect();
    let is_merged = |symbol: &SymbolId| merged.contains(symbol) && !kept.contains(symbol);
    let names = Names {
        all: renamed(statement, &|_| true),
        seen: renamed(statement, &is_merged),
    };
    let mut reads: HashMap<Arc<SymbolId>, Read> = HashMap::new();
    for relation in written.iter_mut().rev() {
        // A total reads the rows that a test of its key would leave out.
        let several = !relation.grouping_sets.is_empty();
        let faulty = values.get(&relation.symbol).map_or(&[][..], Vec::as_slice);
        let takes = !several && (!faulty.is_empty() || relation.result_predicate.is_some());
        let Read { shown, moves, once } = reads.remove(&relation.symbol).unwrap_or(Read {
            shown: Some(Vec::new()),
            moves: true,
            once: true,
        });
        let shown = if several { Some(Vec::new()) } else { shown };
        let stored = is_stored(relation) || kept.contains(&relation.symbol);
        let moves = once && (moves || stored);
        let own =
            shown.and_then(|shown| moved(relation, &shown, takes.then_some(&raising), &names));
        let first = own
            .as_ref()
            .map_or_else(Vec::new, |own| keys_first(relation, own, &raising));
        let rows: Vec<_> = match &own {
            Some(own) => (asked_of(relation, own, &first, moves).into_iter())
                .map(|(target, tests, moves)| (target, Some(tests), moves))
                .collect(),
            None => {
                let inputs = inputs(relation).into_iter();
                inputs.map(|(_, target)| (target, None, false)).collect()
            }
        };
        let left_behind = left_behind(relation, moves);
        let any = _exists_reads(relation).into_iter().map(|read| {
            let input = Input::Any(read.binding.clone());
            let moves = once && !left_behind.contains(&Arc::as_ptr(&read));
            let tests = tests_of(&read.predicate);
            let tests = tests.iter().map(|test| own_test(test, moves, 0));
            let tests = of_input(relation, &input, tests);
            (read.target.clone(), Some(tests), moves)
        });
        for (target, shown, moves) in rows.into_iter().chain(any) {
            // One that two read shows a row to either.
            let two = || Read {
                shown: Some(Vec::new()),
                moves: false,
                once: false,
            };
            (reads.entry(target))
                .and_modify(|known| *known = two())
                .or_insert(Read { shown, moves, once });
        }
        let Some(own) = own.filter(|_| takes) else {
            continue;
        };
        filter(relation, own, first, &raising, faulty);
    }
    written
}

/// Adds a test to those of a clause.
fn and(known: Option<ExpressionIR>, test: ExpressionIR) -> Option<ExpressionIR> {
    Some(match known {
        Some(known) => logical(known, "and", test),
        None => test,
    })
}

fn add_filter(relation: &mut RelationIR, test: &ExpressionIR) {
    let known = relation.filter.as_ref();
    let known = known.map(|known| known.expression.clone());
    relation.filter = and(known, test.clone()).map(|expression| {
        Arc::new(FilterIR {
            expression,
            span: test.span().clone(),
        })
    });
}

/// Adds to a relation those of its reader's tests that can leave out a row at fault: not one that
/// computes each of the `faulty`, which are the parts of its values that can fail. MySQL computes
/// in the relation each test that it moves there, but of the others one that can fail for a part of
/// its own comes only with all those before it, and may protect a value that a later test reads:
/// where it stays behind, so do those that can fail after it.
///
/// Where one of the HAVING can fail and MySQL moves another behind it, the relation has each test
/// that MySQL moves, and the HAVING is TRUE or FALSE: it ends the AND for all that comes behind.
fn filter(
    relation: &mut Arc<RelationIR>,
    tests: Vec<Option<Moved>>,
    keys_first: Vec<ExpressionIR>,
    raising: &HashSet<Name>,
    faulty: &[ExpressionIR],
) {
    let grouped = is_grouped(relation);
    let own = relation.result_predicate.clone();
    let can_fail = |test: &ExpressionIR| can_fail(relation, test, raising);
    let own_fails = own.as_ref().map(|own| can_fail(&own.expression));
    let in_having = |moved: &Moved| {
        // MySQL moves one of the keys into the WHERE too, the later relation's first. A test of the
        // groups before it is then in its guard.
        let in_where = moved.moves && (moved.faults.is_empty() || !moved.behind);
        moved.place == Place::Groups || grouped && moved.fails && !in_where
    };
    let protects = |moved: &Moved| {
        let holds = |fault| moved.faults.iter().any(|part| same(part, fault));
        !faulty.is_empty() && (moved.chooses || !faulty.iter().all(holds))
    };
    let kept = |closes: bool| {
        // Whether it has each test so far, and each that can fail for a part of its own.
        let (mut complete, mut each_adding) = (true, true);
        let kept = tests.iter().map(|moved| {
            let kept = moved.as_ref().is_some_and(|moved| {
                let follows = each_adding && (complete || !moved.adds);
                (closes || protects(moved)) && (moved.moves || follows || !moved.fails)
            });
            complete &= kept;
            each_adding &= kept || !moved.as_ref().is_some_and(|moved| moved.adds);
            kept
        });
        let mut kept: Vec<_> = kept.collect();
        // One with a divisor of its own stands behind each that MySQL moves before it.
        let divides = |moved: &Moved| {
            let mut own = moved.faults.iter();
            own.any(|part| !faulty.iter().any(|fault| same(part, fault)))
        };
        let last = kept
            .iter()
            .zip(&tests)
            .rposition(|(kept, moved)| *kept && moved.as_ref().is_some_and(divides));
        for (kept, moved) in kept.iter_mut().zip(&tests).take(last.unwrap_or(0)) {
            *kept |= moved.as_ref().is_some_and(|moved| moved.moves);
        }
        kept
    };
    let mut copied = kept(false);
    let copies =
        |(moved, copied): (&Option<Moved>, &bool)| *copied && moved.as_ref().is_some_and(in_having);
    let of_groups = || (tests.iter().flatten()).filter(|moved| moved.place == Place::Groups);
    let closes = of_groups().any(|moved| moved.moves)
        && (own.is_some() || tests.iter().zip(&copied).any(copies))
        && (own_fails == Some(true) || of_groups().any(|moved| moved.fails));
    if closes {
        copied = kept(true);
    }
    let copied = tests.into_iter().zip(copied);
    let copied = copied.filter_map(|(moved, copied)| moved.filter(|_| copied));
    let (groups, keys): (Vec<_>, Vec<_>) = copied.partition(in_having);
    let mut rows = keys_first;
    rows.extend(keys.into_iter().map(|moved| moved.test));
    // One that can fail, also for a key, comes last, and not before the HAVING.
    let fails = |test: &_| (faults(relation, test, raising, fails_itself).next()).is_some();
    rows.sort_by_cached_key(fails);
    let (last, first): (Vec<_>, Vec<_>) = groups.into_iter().partition(|moved| moved.fails);
    // `keep_groups` reads the keys of such a HAVING after the tests before them.
    let ends = closes || (last.iter()).any(|moved| fails_early(&moved.test, fails_itself));
    let relation = Arc::make_mut(relation);
    for test in &rows {
        add_filter(relation, test);
    }
    let copied = last.last().or(first.last());
    let copied = copied.map(|moved| moved.test.span());
    let Some(span) = copied.or(own.as_ref().map(|own| &own.span)).cloned() else {
        return;
    };
    let mut parts: Vec<_> = first.into_iter().map(|moved| moved.test).collect();
    // The others protect one of its own that can fail.
    let at = if own_fails == Some(true) {
        parts.len()
    } else {
        0
    };
    parts.splice(at..at, own.map(|own| own.expression.clone()));
    parts.extend(last.into_iter().map(|moved| moved.test));
    let having = parts.into_iter().fold(None, and);
    let having = having.map(|having| if ends { truth(having) } else { having });
    relation.result_predicate =
        having.map(|expression| Arc::new(ResultPredicateIR { expression, span }));
}
