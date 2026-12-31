//! How a statement writes the groups of several grouping sets: PostgreSQL by its own clause, MySQL by
//! as few SELECTs with `WITH ROLLUP` as hold every set, under UNION ALL
//! (`pietto_semantic::semantic::grouping_sets::chains`).
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan_aggregation::{
    ProjectSQLAggregate, ProjectSQLAggregation,
};
use pietto_semantic::semantic::grouping_sets::{Chain, chains};

use super::project_sql_emission_aggregation::{
    AggregateStage, AggregateValueColumn, COUNTING_FUNCTIONS, StageKey, function_name, ranks,
};
use super::project_sql_emission_ast::{Producer, RowBody, RowColumn, Unit};
use super::project_sql_emission_joins::{JoinOutput, value_id};
use super::project_sql_emission_rendering::{captures, merged_inputs, reads_only};
use super::project_sql_emission_rows::{PlanRef, RowValue};
use super::project_sql_emission_unread::scanned;
use crate::py::ResultColumnOrResultGroupColumn::ResultColumn;

/// The SELECTs whose UNION ALL gives MySQL the grouping sets `sets`, each a rollup or one set. Values
/// `ranked` inside their group stand in one SELECT for each set.
pub(super) fn set_selects(sets: &[Vec<usize>], ranked: bool) -> Vec<Chain> {
    if ranked {
        return sets.iter().cloned().map(Chain::alone).collect();
    }
    let single = |chain: &Chain| {
        let sets = chain
            .lengths
            .iter()
            .map(|length| &chain.keys[..*length])
            .map(<[usize]>::to_vec);
        sets.map(Chain::alone).collect::<Vec<_>>()
    };
    (chains(sets).into_iter())
        .flat_map(|chain| {
            if chain.rolls_up() {
                vec![chain]
            } else {
                single(&chain)
            }
        })
        .collect()
}

/// Whether the rows of a SELECT stand beside one row, as MySQL gives none for the set of no key under
/// WITH ROLLUP where the input has none.
pub(super) fn beside_one_row(select: &Chain) -> bool {
    select.rolls_up() && select.lengths.contains(&0)
}

/// Whether `column` shows a key that every row of a SELECT totals.
pub(super) fn is_totalled(column: &RowColumn, select: &Chain) -> bool {
    matches!(column, RowColumn::AggregateKey(key)
        if usize::try_from(key.ordinal).is_ok_and(|key| !select.keys.contains(&key)))
}

/// Whether the SELECTs of a stage have the column [`SET_NUMBER`], each under the one UNION ALL.
pub(super) fn numbers_sets(selects: &[Chain]) -> bool {
    (selects.iter())
        .any(|select| select.rolls_up() && select.numbers().is_some() && !beside_one_row(select))
}

/// The column by which HAVING tells the rows of one set from those of another: MySQL knows no computed
/// key there, but the column of an output (error 1054).
pub(super) const SET_NUMBER: &str = "grouping_set";

/// How many SELECTs beside the first write the grouping sets `sets` of the aggregates `functions`.
pub fn further_selects(family: &str, sets: &[Vec<usize>], functions: &[String]) -> usize {
    if family != "mysql" || sets.is_empty() {
        return 0;
    }
    set_selects(sets, ranks(functions)).len().saturating_sub(1)
}

/// How many SELECTs write the grouping sets of the retained `stage`, whose aggregates are `values`.
pub(super) fn planned_selects(
    ast: &Ast,
    family: &str,
    stage: &ProjectSQLAggregation,
    values: &[Arc<ProjectSQLAggregate>],
) -> usize {
    if family != "mysql" || stage.sets.is_empty() {
        return 1;
    }
    let names = values
        .iter()
        .filter_map(|value| function_name(ast, &value.source));
    set_selects(&stage.sets, ranks(names)).len()
}

/// The body of the SELECT number `at` of the grouping sets of `body`: the keys of its own GROUP BY, and
/// its own writing of each value.
pub(super) fn set_body(
    body: &RowBody,
    stage: &AggregateStage,
    at: usize,
    select: &Chain,
) -> RowBody {
    let columns: Vec<RowColumn> = (body.columns.iter())
        .map(|column| match column {
            RowColumn::AggregateValue(value) => RowColumn::AggregateValue(value.written(at)),
            column => column.clone(),
        })
        .collect();
    let values = columns.iter().filter_map(|column| match column {
        RowColumn::AggregateValue(value) if value.flags.is_empty() => Some(value.clone()),
        _ => None,
    });
    let own = AggregateStage {
        keys: (select.keys.iter())
            .filter_map(|key| stage.keys.get(*key).cloned())
            .collect(),
        values: values.collect(),
        sets: Vec::new(),
        ..stage.clone()
    };
    RowBody {
        aggregation: Some(Arc::new(own)),
        columns,
        ..body.clone()
    }
}

/// What `column` is over no row, where that is not None.
pub(super) fn empty_value(column: &AggregateValueColumn) -> Option<String> {
    match column.function.as_str() {
        "grouping" | "group_all" => Some("1".to_owned()),
        "grouping_id" => Some(((1_i64 << column.flags.len().min(62)) - 1).to_string()),
        "group_any" | "filtered_count" | "filtered_sum" => Some("0".to_owned()),
        "sum" if column.or_zero => Some("0".to_owned()),
        function if COUNTING_FUNCTIONS.contains(&function) => Some("0".to_owned()),
        _ => None,
    }
}

/// The bit of the key number `at` that a flag reads: the first key has the highest.
pub(super) fn flag_bit(column: &AggregateValueColumn, at: usize) -> i64 {
    1 << (column.flags.len().saturating_sub(at + 1)).min(62)
}

/// How GROUP BY names the `sets` over `keys` keys: its opening, and whether each set follows it in
/// parentheses of its own, in place of the keys.
pub(super) fn sets_spelling(keys: usize, sets: &[Vec<usize>]) -> (&'static str, bool) {
    let all: Vec<usize> = (0..keys).collect();
    let rollup = (0..=keys).rev().map(|length| &all[..length]);
    if sets.iter().map(Vec::as_slice).eq(rollup) {
        return ("ROLLUP (", false);
    }
    // PostgreSQL takes 12 keys in a CUBE; 256 sets hold 8.
    let several = |at: usize| sets[..at].contains(&sets[at]);
    let every = u32::try_from(keys)
        .ok()
        .and_then(|keys| 1_usize.checked_shl(keys));
    if keys > 1 && Some(sets.len()) == every && !(0..sets.len()).any(several) {
        return ("CUBE (", false);
    }
    ("GROUPING SETS (", true)
}

/// What stands around the keys of a flag.
pub(super) fn flag_affixes(family: &str, bool: bool) -> (&'static str, &'static str) {
    match (family, bool) {
        (_, true) => ("(GROUPING(", ") = 1)"),
        // PostgreSQL's is an int4.
        ("postgres", _) => ("CAST(GROUPING(", ") AS pg_catalog.int8)"),
        _ => ("GROUPING(", ")"),
    }
}

/// Which keys of `stage`, of the rows of `body`, MySQL could take for one, by the number of those
/// before each: two that are one column of a table once it has merged the relations below, or two
/// values that one of those computes. It then shows a value of the second in a total over it and calls
/// it no total. Another item for each, of the same value, keeps them apart.
// server fault: two-keys-of-one-item-under-rollup
pub(super) fn same_items(body: &RowBody, stage: &AggregateStage) -> Vec<usize> {
    let origins: Vec<Option<PlanRef>> = (stage.keys.iter())
        .map(|key| match key {
            StageKey::Key(key) => origin(scanned(&body.scan), key.read.terminal.clone()),
            StageKey::Group(_) => None,
        })
        .collect();
    let before = |at: usize| {
        origins[..at]
            .iter()
            .filter(|own| **own == origins[at])
            .count()
    };
    (0..origins.len()).map(before).collect()
}

/// The column of a table, or of a relation that MySQL stores, that the column `terminal` of `producer`
/// is; none for a computed value.
fn origin(mut producer: Producer, mut terminal: PlanRef) -> Option<PlanRef> {
    loop {
        let Producer::Unit(unit) = &producer else {
            return Some(terminal);
        };
        (producer, terminal) = match given(unit, &terminal)? {
            Given::Column(producer, terminal) => (producer, terminal),
            Given::Value(_) => return None,
            Given::Own => return Some(terminal),
        };
    }
}

/// Whether the column `terminal` that a body reads is one of a table, through relations that MySQL merges.
pub(super) fn is_of_table(body: &RowBody, terminal: &PlanRef) -> bool {
    let (mut producer, mut terminal) = (scanned(&body.scan), terminal.clone());
    loop {
        let unit = match &producer {
            Producer::Source(_) => return true,
            Producer::Unit(unit) if merged_inputs(unit).is_some() => unit,
            _ => return false,
        };
        let Some(Given::Column(input, read)) = given(unit, &terminal) else {
            return false;
        };
        (producer, terminal) = (input, read);
    }
}

/// What a column of a unit is.
enum Given<'a> {
    /// A column of a relation that the unit reads.
    Column(Producer, PlanRef),
    /// A value of the row that it reads.
    Value(&'a RowValue),
    /// One of the unit itself, such as a group key.
    Own,
}

fn given<'a>(unit: &'a Unit, terminal: &PlanRef) -> Option<Given<'a>> {
    match unit {
        Unit::Row(body) => {
            let column =
                (body.columns.iter()).find(|column| column.column().terminal == *terminal)?;
            let read = match column {
                RowColumn::Carry(column) => &column.read.terminal,
                RowColumn::AggregateProjection(column) => &column.read.terminal,
                RowColumn::WindowProjection(column) => &column.read.terminal,
                RowColumn::Value(column) => match &column.value {
                    RowValue::SQLStageReference(read) => &read.column.terminal,
                    value => return Some(Given::Value(value)),
                },
                _ => return Some(Given::Own),
            };
            Some(Given::Column(scanned(&body.scan), read.clone()))
        }
        Unit::Result(body) => {
            let read = body.columns.iter().find_map(|column| match column {
                ResultColumn(own) if own.column.terminal == *terminal => Some(&own.read),
                _ => None,
            })?;
            let below = Unit::Row(body.scan.body.clone());
            Some(Given::Column(Producer::Unit(below), read.terminal.clone()))
        }
        Unit::Join(join) => {
            let column = join.columns.iter().find_map(|column| match column {
                JoinOutput::Column(column) if column.column.terminal == *terminal => Some(column),
                _ => None,
            })?;
            let mut sides = [&join.inputs.0, &join.inputs.1].into_iter();
            let side = sides.find(|side| {
                let scope = column.scope.as_ref();
                scope.is_some_and(|scope| Arc::ptr_eq(scope, &side.symbol))
            })?;
            Some(Given::Column(
                side.producer.clone(),
                column.read.terminal.clone(),
            ))
        }
        Unit::Set(_) | Unit::Values(_) => Some(Given::Own),
    }
}

/// The null tests, by the address of what they test, that MySQL must not know in the keys of the
/// grouping sets of `unit`. For a column that is NOT NULL it takes `x IS NULL` for a constant. Beside a JOIN
/// or a subquery, also one in a view, a key of constants alone that a GROUPING reads then ends the
/// server where no output shows it, and MySQL drops a test of it by a column of another table. It tests
/// `x <=> NULL` for each row, and knows `x IS NOT NULL` without harm.
// server fault: rollup-by-a-null-test-without-its-column, tested-key-known-under-rollup
pub(super) fn known_null_tests(ast: &Ast, unit: &Unit) -> Vec<usize> {
    let Unit::Row(body) = unit else {
        return Vec::new();
    };
    let Some(stage) = body
        .aggregation
        .as_ref()
        .filter(|stage| !stage.sets.is_empty())
    else {
        return Vec::new();
    };
    let selects = stage.selects();
    let any = |is: &dyn Fn(&RowColumn) -> bool| body.columns.iter().any(is);
    let mut found = Vec::new();
    for (at, key) in stage.keys.iter().enumerate() {
        let StageKey::Key(key) = key else { continue };
        let flagged = any(
            &|column| matches!(column, RowColumn::AggregateValue(value) if value.flags.contains(&at)),
        );
        // A rollup with more sets than the stage has tells them apart by a GROUPING of all its keys.
        let mut rollups = selects.iter().filter(|select| select.rolls_up());
        let asked = rollups
            .any(|select| select.keys.contains(&at) && (flagged || select.numbers().is_some()));
        let (input, mut tests) = (scanned(&body.scan), Vec::new());
        if asked && column_tests(ast, &input, &key.read.terminal, &mut tests) {
            found.extend(tests);
        }
    }
    found
}

/// Whether a column of a relation that MySQL merges is a constant but for null tests. Takes in those
/// that MySQL reads as `x IS NULL`. It parses each relation by itself, and moves no NOT of a reader into
/// the column.
fn column_tests(
    ast: &Ast,
    producer: &Producer,
    terminal: &PlanRef,
    found: &mut Vec<usize>,
) -> bool {
    let Producer::Unit(unit) = producer else {
        return false;
    };
    if merged_inputs(unit).is_none() {
        return false;
    }
    match given(unit, terminal) {
        Some(Given::Column(producer, terminal)) => column_tests(ast, &producer, &terminal, found),
        Some(Given::Value(value)) => value_tests(ast, unit, value, false, found),
        _ => false,
    }
}

/// `column_tests` of a value of the rows that `unit` reads. `negated`: whether MySQL moves a NOT into it.
fn value_tests(
    ast: &Ast,
    unit: &Unit,
    value: &RowValue,
    negated: bool,
    found: &mut Vec<usize>,
) -> bool {
    match value {
        RowValue::SQLStageReference(read) => match unit {
            Unit::Row(body) => {
                let input = scanned(&body.scan);
                column_tests(ast, &input, &read.column.terminal, found)
            }
            _ => false,
        },
        RowValue::SQLOperation(test) if test.kind == "null_test" => {
            // MySQL knows what null tests give, and so a null test of it.
            each_tests(ast, unit, &test.operands, false, found);
            if negated == test.original.negated(ast) {
                found.extend(test.operands.iter().map(value_id));
            }
            true
        }
        RowValue::SQLOperation(operation) => {
            // MySQL moves a NOT into an AND or an OR, and into nothing else.
            let negated = match operation.kind.as_str() {
                "not" => !negated,
                "logical" => negated,
                _ => false,
            };
            each_tests(ast, unit, &operation.operands, negated, found)
        }
        RowValue::SQLNull(_)
        | RowValue::SQLAnchor(_)
        | RowValue::SQLUnary(_)
        | RowValue::SQLParameterRead(_) => true,
        // It knows an `any` or an `in` that reads the row in the value that it looks for at most.
        RowValue::SQLBlockRead(read) => {
            each_tests(ast, unit, &read.operands, false, found)
                && !captures(&read.target.producer)
                && reads_only(&read.target.symbol, read.predicate.iter())
        }
        RowValue::SQLCapturedReference(_) | RowValue::SQLListOperation(_) => false,
    }
}

/// `value_tests` of each of these, whatever the ones before it are.
fn each_tests(
    ast: &Ast,
    unit: &Unit,
    values: &[RowValue],
    negated: bool,
    found: &mut Vec<usize>,
) -> bool {
    let mut all = true;
    for value in values {
        all &= value_tests(ast, unit, value, negated, found);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_holds_every_set_of_its_keys() {
        // 64 keys of every set, and the sets of a cube of three more.
        let cube = |plain: usize| -> Vec<Vec<usize>> {
            let own = |bits: usize| (0..3).filter(move |at| bits >> at & 1 == 1);
            (0..8)
                .map(|bits| (0..plain).chain(own(bits).map(|at| plain + at)).collect())
                .collect()
        };
        assert_eq!(sets_spelling(3, &cube(0)).0, "CUBE (");
        for plain in [1, 61, 64, 128] {
            let spelled = sets_spelling(plain + 3, &cube(plain));
            assert_eq!(spelled, ("GROUPING SETS (", true), "{plain}");
        }
    }
}
