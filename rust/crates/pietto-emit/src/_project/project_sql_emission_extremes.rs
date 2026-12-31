//! native: the `min`, `max` and `count_distinct` columns and the DISTINCTs that MySQL may take from
//! the wrong keys of an index (`pietto_sql::sql::mysql_extremes`), for the renderer and the verifier.
//!
//! MySQL finds the keys of `status = 'open' COLLATE utf8mb4_0900_bin` by the collation of the column,
//! which can hold `Open` for equal too, and the test that remains fails for that key. No other
//! comparison of such a column finds keys, and none does under a COLLATE of its own. The lookup of a
//! MIN or MAX without GROUP BY takes only a column that the SELECT reads from the table itself. All
//! this was measured on 8.4.13.1.
// server fault: group-read-from-one-key

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_sql::sql::mysql_extremes::{Comparison, Computed, Held, Test, any_other, misread};

use super::project_asof_joins::LatestTest;
use super::project_sql_emission_aggregation::{
    AggregateStage, AggregateValueColumn, DISTINCT_FUNCTIONS, StageKey,
};
use super::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, RowPredicate, Scan, Unit, inline_chain,
};
use super::project_sql_emission_captured::is_equality;
use super::project_sql_emission_enums as enums;
use super::project_sql_emission_grouping_sets::is_of_table;
use super::project_sql_emission_guards::conjuncts;
use super::project_sql_emission_joins::{JoinBody, JoinInput, JoinOutput};
use super::project_sql_emission_orphans::{can_lack, lacks};
use super::project_sql_emission_rendering::{
    lateral_body, merged_inputs, merges_let, scanned, uncorrelated,
};
use super::project_sql_emission_results::RowResultBody;
use super::project_sql_emission_rows::{
    self as rows, PlanRef, RowValue, SQLOperation, SQLStageReference, StageColumn, realization_of,
};
use crate::py::ResultColumnOrResultGroupColumn;

/// The `min`, `max` and `count_distinct` columns of `body` that a statement writes over the COALESCE
/// of their column, none on PostgreSQL.
pub fn misread_extremes(ast: &Ast, family: &str, body: &RowBody) -> Vec<Arc<AggregateValueColumn>> {
    let Some(stage) = body.aggregation.as_ref().filter(|_| family == "mysql") else {
        return Vec::new();
    };
    let mut found = misread_groups(ast, stage, body).unwrap_or_default();
    let mut extremes = (body.columns.iter())
        .filter_map(|column| match column {
            RowColumn::AggregateValue(column) if is_extreme(column) => Some(column.clone()),
            _ => None,
        })
        .peekable();
    if stage.keys.is_empty() && extremes.peek().is_some() {
        let (rounds, passes) = looks_past(ast, body);
        let of_table = |column: &AggregateValueColumn| {
            let read = column.argument.as_ref();
            (read.and_then(|value| stage_column(ast, value)))
                .is_some_and(|read| is_of_table(body, &read.column.terminal))
        };
        found.extend(extremes.filter(|column| rounds || passes && of_table(column)));
    }
    found
}

fn is_extreme(column: &AggregateValueColumn) -> bool {
    matches!(&*column.function, "min" | "max")
}

/// Whether a statement counts the rows of each group of `body`, of which it computes no value: MySQL may
/// miss some of them among the keys of an index, as it may rows of a DISTINCT. It reads the rows where
/// GROUP BY has a key in a COLLATE or a sum.
pub fn misread_keys(ast: &Ast, family: &str, body: &RowBody) -> bool {
    let computed = |column: &RowColumn| matches!(column, RowColumn::AggregateValue(column) if column.flags.is_empty());
    let is_column = |key: &StageKey| matches!(key, StageKey::Key(key) if rows::mysql_shown_key(family, &key.read).is_none());
    (body.aggregation.as_ref().filter(|_| family == "mysql")).is_some_and(|stage| {
        !body.columns.iter().any(computed)
            && stage.keys.iter().all(is_column)
            && misread_groups(ast, stage, body).is_some()
    })
}

/// Those that MySQL may take from the keys of groups, None where it reads the rows.
fn misread_groups(
    ast: &Ast,
    stage: &AggregateStage,
    body: &RowBody,
) -> Option<Vec<Arc<AggregateValueColumn>>> {
    let extreme = is_extreme;
    let counted = |column: &AggregateValueColumn| DISTINCT_FUNCTIONS.contains(&&*column.function);
    let mut found: Vec<_> = (body.columns.iter())
        .filter_map(|column| match column {
            // A flag reads no row.
            RowColumn::AggregateValue(column) if column.flags.is_empty() => Some(column.clone()),
            _ => None,
        })
        .collect();
    // MySQL reads the rows for any other aggregate; `looks_past` tells of a MIN or MAX without GROUP
    // BY.
    if found
        .iter()
        .any(|column| !extreme(column) && !counted(column))
        || stage.keys.is_empty() && !found.iter().any(|column| counted(column))
    {
        return None;
    }
    let rows = Rows::of(ast, body.scan.clone(), body.predicate.as_deref())?;
    let mut keys = Vec::new();
    for key in &stage.keys {
        if let StageKey::Key(key) = key {
            let Computed::Column(column) = rows.column(&key.read.terminal) else {
                return None;
            };
            keys.push(column);
        }
    }
    let read = |column: &AggregateValueColumn| match (column.argument.as_ref())
        .map(|value| rows.read(value))
    {
        Some(Computed::Column(read)) => Some(read),
        _ => None,
    };
    let extremes: Vec<_> = (found.iter())
        .filter(|column| extreme(column))
        .filter_map(|column| read(column))
        .collect();
    if !misread(&rows.tests, &keys, &extremes) {
        return None;
    }
    found.retain(|column| read(column).is_some());
    Some(found)
}

/// Whether MySQL may look a MIN or MAX of `body` up in an index and find a row that it leaves out. First
/// as a condition of it, or of what MySQL merges into it, compares an Int column with a number that has
/// decimal places, or a DATETIME with a time of more, that MySQL knows before it looks: it looks for
/// the nearest Int or time. No project has a FLOAT, and `rows::char_extreme` tells of a CHAR. Second,
/// for a column of a table, where
/// - an equality of a Text `decides`, or
/// - an inner JOIN `can_miss`: MySQL does not ask the LATERAL table for the row that it finds.
///
/// MySQL looks nothing up in a table while a condition compares its column with one of another table. A
/// COALESCE costs nothing there, and MySQL can put a constant in the place of the other column.
// server fault: extreme-by-a-rounded-key, extreme-beside-a-lateral-table, extreme-by-another-collation
#[allow(clippy::mutable_key_type)] // plan objects hash by identity, not by interior state
fn looks_past(ast: &Ast, body: &RowBody) -> (bool, bool) {
    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = Vec::from_iter(scanned(body));
    while let Some(unit) = pending.pop() {
        let Some(inputs) = merged_inputs(&unit).filter(|_| seen.insert(unit.clone())) else {
            continue;
        };
        pending.extend(inputs.into_iter().filter_map(unit_of));
        merged.push(unit);
    }
    let conditions = merged.iter().filter_map(|unit| match unit {
        Unit::Join(join) => join.predicate.as_ref(),
        unit => predicate_of(unit).map(|predicate| &predicate.value),
    });
    let own = body.predicate.iter().map(|predicate| &predicate.value);
    let nodes: Vec<_> = conditions.chain(own).flat_map(rows::value_nodes).collect();
    let compared: Vec<_> = (nodes.iter())
        .filter_map(|node| match node {
            RowValue::SQLOperation(node) => Some((node, comparison_of(node)?)),
            _ => None,
        })
        .collect();
    let tested: Vec<_> = (nodes.iter())
        .filter_map(|node| match node {
            RowValue::SQLBlockRead(test) => Some(&test.target.symbol),
            _ => None,
        })
        .collect();
    // A column of the SELECT, not one of the rows that a test in the condition reads.
    let column_of = |value: &RowValue| {
        let column = stage_column(ast, value)?;
        let scope = column.scope.as_ref();
        let inside = scope.is_some_and(|scope| tested.iter().any(|test| Arc::ptr_eq(test, scope)));
        (!inside).then(|| column.column.terminal.clone())
    };
    let mut rows = Rows {
        ast,
        columns: None,
        tests: Vec::new(),
        known: Some(HashSet::new()),
    };
    while rows.learn(&merged, &compared, &column_of) {}
    let rounds = compared.iter().any(|(node, _)| {
        let is_column = |value: &RowValue| column_of(value).is_some();
        any_other(&node.operands, is_column, |column, other| {
            let of = |value| realization_of(ast, value, "mysql");
            let places = || rows::_decimal_parameters("mysql", &of(other));
            let rounds = if of(column).tag == "Int" {
                places().is_some_and(|(_, places)| places > 0)
            } else {
                !rows::time_held(ast, column, other)
            };
            rounds && rows.read(other) == Computed::Constant
        })
    });
    let inner = Inner::of(ast, body);
    let passes = inner.joins.iter().any(|join| can_miss(join))
        || (inner.conditions.iter()).any(|condition| rows.decides(condition, true));
    (rounds, passes)
}

/// Whether a JOIN that MySQL makes an inner one can read a LATERAL table which it fills for each row
/// around it. Of one that was a LEFT JOIN the SQL can store the rows for a value that a row left out has
/// (`null_extensions`).
fn can_miss(join: &JoinBody) -> bool {
    let computes = |level: &Unit| {
        let Unit::Row(row) = level else { return false };
        let mut columns = row.columns.iter();
        columns.any(|column| {
            matches!(column, RowColumn::Value(column)
                if !matches!(column.value, RowValue::SQLStageReference(_)))
        })
    };
    lateral_body(join).is_some_and(|body| {
        !merges_let(body)
            || join.kind() == AuthoredJoinKind::Left && inline_chain(body).iter().any(computes)
    })
}

fn unit_of(producer: Producer) -> Option<Unit> {
    match producer {
        Producer::Unit(unit) => Some(unit),
        _ => None,
    }
}

/// What drops rows of the SELECT of a body once MySQL has merged each relation that it can: the inner
/// JOINs and the conditions. MySQL also makes an inner JOIN of an outer one where such a condition
/// reads a column that the JOIN fills with NULL, but for `x IS NULL`. A condition on the side that an
/// outer JOIN can miss drops no row.
#[derive(Default)]
struct Inner {
    joins: Vec<Arc<JoinBody>>,
    conditions: Vec<RowValue>,
}

impl Inner {
    #[allow(clippy::mutable_key_type)] // plan objects hash by identity, not by interior state
    fn of(ast: &Ast, body: &RowBody) -> Self {
        let test = |predicate: &RowPredicate| predicate.value.clone();
        let mut found = Self::default();
        found.conditions.extend(body.predicate.as_deref().map(test));
        let (mut units, mut seen) = (Vec::new(), HashSet::new());
        let mut outer = Vec::new();
        let mut pending = Vec::from_iter(scanned(body));
        loop {
            while let Some(unit) = pending.pop() {
                let inputs = merged_inputs(&unit).filter(|_| seen.insert(unit.clone()));
                let Some(inputs) = inputs else { continue };
                found.conditions.extend(predicate_of(&unit).map(test));
                let mut missed = [false; 2];
                if let Unit::Join(join) = &unit {
                    missed = lacks(join.kind());
                    if missed.contains(&true) {
                        outer.push(join.clone());
                    } else {
                        found.join(join.clone());
                    }
                }
                let read = inputs.into_iter().zip(missed);
                pending
                    .extend(read.filter_map(|(input, missed)| unit_of(input).filter(|_| !missed)));
                units.push(unit);
            }
            let tested = found.tested(ast, &units);
            let inner: Vec<Arc<JoinBody>>;
            (inner, outer) = (outer.into_iter())
                .partition(|join| missed_columns(join).any(|column| tested.contains(column)));
            if inner.is_empty() {
                return found;
            }
            for join in inner {
                let (left, right) = &join.inputs;
                pending.extend(
                    [left, right]
                        .map(|input| input.producer.clone())
                        .into_iter()
                        .filter_map(unit_of),
                );
                found.join(join);
            }
        }
    }

    fn join(&mut self, join: Arc<JoinBody>) {
        self.conditions.extend(join.predicate.clone());
        self.joins.push(join);
    }

    /// The columns of `units` that a condition reads, or that one of those is computed from.
    #[allow(clippy::mutable_key_type)] // plan objects hash by identity, not by interior state
    fn tested(&self, ast: &Ast, units: &[Unit]) -> HashSet<PlanRef> {
        let pairs = self.joins.iter().flat_map(|join| &join.equalities);
        let mut found: HashSet<PlanRef> = pairs
            .flat_map(|pair| [&pair.left, &pair.right].map(|column| column.terminal.clone()))
            .collect();
        for test in self.conditions.iter().flat_map(|test| conjuncts(ast, test)) {
            let is_null = matches!(test, RowValue::SQLOperation(node)
                if node.kind == "null_test" && !node.original.negated(ast));
            found.extend(reads(test).into_iter().filter(|_| !is_null));
        }
        loop {
            let known = found.len();
            for (output, read) in units.iter().flat_map(computed_from) {
                if found.contains(&output) {
                    found.extend(read);
                }
            }
            if found.len() == known {
                return found;
            }
        }
    }
}

/// The columns of the input that an outer JOIN can miss.
fn missed_columns(join: &JoinBody) -> impl Iterator<Item = &PlanRef> {
    join.columns.iter().filter_map(|column| match column {
        JoinOutput::Column(column) if can_lack(join, column) => Some(&column.column.terminal),
        _ => None,
    })
}

/// The columns of a unit that MySQL merges, each with those that it is computed from.
fn computed_from(unit: &Unit) -> Vec<(PlanRef, Vec<PlanRef>)> {
    let of = |column: &StageColumn, read: &StageColumn| {
        (column.terminal.clone(), vec![read.terminal.clone()])
    };
    match unit {
        Unit::Row(row) => (row.columns.iter())
            .filter_map(|column| match column {
                RowColumn::Carry(column) => Some(of(&column.column, &column.read)),
                RowColumn::Value(column) => {
                    Some((column.column.terminal.clone(), reads(&column.value)))
                }
                _ => None,
            })
            .collect(),
        Unit::Result(result) => (result.columns.iter())
            .filter_map(|column| match column {
                ResultColumnOrResultGroupColumn::ResultColumn(column) => {
                    Some(of(&column.column, &column.read))
                }
                ResultColumnOrResultGroupColumn::ResultGroupColumn(_) => None,
            })
            .collect(),
        Unit::Join(join) => (join.columns.iter())
            .filter_map(|column| match column {
                JoinOutput::Column(column) => Some(of(&column.column, &column.read)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The columns that a value reads.
fn reads(value: &RowValue) -> Vec<PlanRef> {
    let nodes = rows::value_nodes(value).into_iter();
    nodes
        .filter_map(|node| match node {
            RowValue::SQLStageReference(read) => Some(read.column.terminal.clone()),
            _ => None,
        })
        .collect()
}

/// Whether a statement writes the DISTINCT of `body` as a GROUP BY that counts the rows of each
/// group.
pub fn misread_distinct(ast: &Ast, family: &str, body: &RowResultBody) -> bool {
    use ResultColumnOrResultGroupColumn::ResultColumn;
    family == "mysql"
        && body.distinct.is_some()
        && Rows::of(ast, Scan::Result(body.scan.clone()), None).is_some_and(|rows| {
            let is_column = |column: &ResultColumnOrResultGroupColumn| match column {
                ResultColumn(column) => {
                    matches!(rows.column(&column.read.terminal), Computed::Column(_))
                }
                _ => false,
            };
            body.columns.iter().all(is_column) && misread(&rows.tests, &[], &[])
        })
}

/// Whether MySQL may miss some of the rows that `scan` and `predicate` leave where a page or the set of
/// a membership takes a DISTINCT of their columns.
pub fn misread_rows(
    ast: &Ast,
    family: &str,
    scan: &Scan,
    predicate: Option<&RowPredicate>,
) -> bool {
    family == "mysql"
        && Rows::of(ast, scan.clone(), predicate).is_some_and(|rows| misread(&rows.tests, &[], &[]))
}

/// Whether MySQL may take the greatest time of each key of `tests`, as an asof JOIN reads them from
/// `input`, from the wrong keys of an index. Without a key it can only find a later time than any row
/// has, which leaves out fewer joined rows.
pub(super) fn misread_bound(ast: &Ast, input: &Arc<JoinInput>, tests: &[LatestTest]) -> bool {
    let Some((time, keys)) = tests.split_last().filter(|(_, keys)| !keys.is_empty()) else {
        return false;
    };
    Rows::of(ast, Scan::Input(input.clone()), None).is_some_and(|rows| {
        let column = |test: &LatestTest| match rows.column(&test.earlier.column.terminal) {
            Computed::Column(column) if test.earlier.column.char_source().is_none() => Some(column),
            _ => None,
        };
        let keys: Option<Vec<_>> = keys.iter().map(column).collect();
        (keys.zip(column(time))).is_some_and(|(keys, time)| misread(&rows.tests, &keys, &[time]))
    })
}

/// The units from `scan` down to a table that MySQL reads as one SELECT, the nearest first. None
/// where it reads the rows of a JOIN or of a relation that it stores.
fn merged(mut scan: Scan) -> Option<Vec<Unit>> {
    let mut units = Vec::new();
    loop {
        let unit = match &scan {
            Scan::Source(_) => return Some(units),
            Scan::Join(_) => return None,
            Scan::Named(scan) => scan.body.clone(),
            Scan::Stage(scan) => Unit::Row(scan.body.clone()),
            Scan::Result(scan) => Unit::Row(scan.body.clone()),
            Scan::Input(input) => match &input.producer {
                Producer::Unit(unit) => unit.clone(),
                Producer::Source(_) => return Some(units),
                Producer::Unnest(_) => return None,
            },
        };
        scan = below(&unit)?;
        units.push(unit);
    }
}

/// What a unit that MySQL merges reads.
fn below(unit: &Unit) -> Option<Scan> {
    match unit {
        Unit::Row(row)
            if row.aggregation.is_none() && row.window.is_none() && row.laterals.is_empty() =>
        {
            Some(row.scan.clone())
        }
        Unit::Result(result) if result.distinct.is_none() && result.limit.is_none() => {
            Some(Scan::Result(result.scan.clone()))
        }
        _ => None,
    }
}

fn predicate_of(unit: &Unit) -> Option<&RowPredicate> {
    match unit {
        Unit::Row(row) => row.predicate.as_deref(),
        _ => None,
    }
}

/// The rows of a table that a unit reads, through units that MySQL merges.
struct Rows<'a> {
    ast: &'a Ast,
    /// The columns of the unit, None for those of the table.
    columns: Option<HashMap<PlanRef, Computed<PlanRef>>>,
    /// The conditions so far.
    tests: Vec<Test<PlanRef>>,
    /// Where MySQL looks a MIN or MAX up, the columns that it knows as constants. It then knows an
    /// uncorrelated subquery too.
    known: Option<HashSet<PlanRef>>,
}

impl<'a> Rows<'a> {
    /// The rows of `scan` where `predicate` holds, None where MySQL reads no table for them.
    fn of(ast: &'a Ast, scan: Scan, predicate: Option<&RowPredicate>) -> Option<Self> {
        let mut rows = Rows {
            ast,
            columns: None,
            tests: Vec::new(),
            known: None,
        };
        for unit in merged(scan)?.iter().rev() {
            rows.filter(predicate_of(unit));
            rows.columns = Some(rows.outputs(unit));
        }
        rows.filter(predicate);
        Some(rows)
    }

    fn filter(&mut self, predicate: Option<&RowPredicate>) {
        let test = predicate.map(|predicate| self.test(&predicate.value, true));
        self.tests.extend(test);
    }

    fn column(&self, terminal: &PlanRef) -> Computed<PlanRef> {
        if (self.known.as_ref()).is_some_and(|known| known.contains(terminal)) {
            return Computed::Constant;
        }
        match &self.columns {
            None => Computed::Column(terminal.clone()),
            Some(columns) => (columns.get(terminal).cloned()).unwrap_or(Computed::Value),
        }
    }

    /// The columns that `unit` gives the next one.
    fn outputs(&self, unit: &Unit) -> HashMap<PlanRef, Computed<PlanRef>> {
        match unit {
            Unit::Row(row) => (row.columns.iter())
                .filter_map(|column| match column {
                    RowColumn::Carry(column) => {
                        let read = self.column(&column.read.terminal);
                        Some((column.column.terminal.clone(), read))
                    }
                    RowColumn::Value(column) => {
                        Some((column.column.terminal.clone(), self.read(&column.value)))
                    }
                    _ => None,
                })
                .collect(),
            Unit::Result(result) => (result.columns.iter())
                .filter_map(|column| match column {
                    ResultColumnOrResultGroupColumn::ResultColumn(column) => {
                        let read = self.column(&column.read.terminal);
                        Some((column.column.terminal.clone(), read))
                    }
                    ResultColumnOrResultGroupColumn::ResultGroupColumn(_) => None,
                })
                .collect(),
            Unit::Join(join) => (join.columns.iter())
                .filter_map(|column| match column {
                    JoinOutput::Column(column) => {
                        let read = self.column(&column.read.terminal);
                        Some((column.column.terminal.clone(), read))
                    }
                    _ => None,
                })
                .collect(),
            _ => HashMap::new(),
        }
    }

    /// Whether MySQL knows more columns as constants than those of `known`: by the outputs of
    /// `units`, which it merges, or by a comparison that makes them equal to one.
    #[allow(clippy::mutable_key_type)] // plan objects hash by identity, not by interior state
    fn learn(
        &mut self,
        units: &[Unit],
        compared: &[(&Arc<SQLOperation>, Comparison)],
        column_of: &dyn Fn(&RowValue) -> Option<PlanRef>,
    ) -> bool {
        let mut found = Vec::new();
        for (output, read) in units.iter().flat_map(|unit| self.outputs(unit)) {
            match read {
                Computed::Constant => found.push(output),
                Computed::Column(read) if self.column(&output) == Computed::Constant => {
                    found.push(read);
                }
                _ => {}
            }
        }
        let joins = units.iter().filter_map(|unit| match unit {
            Unit::Join(join) => Some(join),
            _ => None,
        });
        for pair in joins.flat_map(|join| &join.equalities) {
            for (known, other) in [(&pair.left, &pair.right), (&pair.right, &pair.left)] {
                if self.column(&known.terminal) == Computed::Constant {
                    found.push(other.terminal.clone());
                }
            }
        }
        for (node, comparison) in compared {
            // `=`, and what MySQL makes of a list or a range of one value.
            let equal = match comparison {
                Comparison::Pair => matches!(node.original.operator(self.ast), Some("==" | "!=")),
                Comparison::Among | Comparison::Between => true,
                Comparison::Same => false,
            };
            if equal && self.reads(node).contains(&Computed::Constant) {
                found.extend(node.operands.iter().filter_map(column_of));
            }
        }
        let known = self.known.get_or_insert_default();
        let before = known.len();
        known.extend(found);
        known.len() > before
    }

    fn read(&self, value: &RowValue) -> Computed<PlanRef> {
        if let Some(read) = stage_column(self.ast, value) {
            return self.column(&read.column.terminal);
        }
        match value {
            RowValue::SQLOperation(node) => Computed::of(self.reads(node)),
            RowValue::SQLNull(_)
            | RowValue::SQLAnchor(_)
            | RowValue::SQLUnary(_)
            | RowValue::SQLParameterRead(_) => Computed::Constant,
            RowValue::SQLBlockRead(read) if self.known.is_some() && uncorrelated(read) => {
                Computed::Constant
            }
            RowValue::SQLStageReference(_)
            | RowValue::SQLBlockRead(_)
            | RowValue::SQLCapturedReference(_)
            | RowValue::SQLListOperation(_) => Computed::Value,
        }
    }

    fn reads(&self, node: &SQLOperation) -> Vec<Computed<PlanRef>> {
        (node.operands.iter())
            .map(|operand| self.read(operand))
            .collect()
    }

    /// `condition`, which has to be TRUE, or not to be where `holds` is false.
    fn test(&self, condition: &RowValue, holds: bool) -> Test<PlanRef> {
        let RowValue::SQLOperation(node) = condition else {
            return Test::value(self.read(condition));
        };
        if self.folds(node, holds) {
            return Test::Other;
        }
        let operands = &node.operands;
        let tests = || operands.iter().map(|operand| self.test(operand, holds));
        let operator = node.original.operator(self.ast);
        let test = match (node.kind.as_str(), operator) {
            ("logical", Some("and")) => Test::All(tests().collect()),
            ("logical", Some("or")) => Test::Any(tests().collect()),
            ("not", _) if operands.len() == 1 => !self.test(&operands[0], !holds),
            ("null_test", _) if operands.len() == 1 => Test::null(self.read(&operands[0])),
            // Of its two tests one reads the column in a CAST.
            _ if rows::split_range(self.ast, "mysql", node) => Test::Other,
            _ => match comparison_of(node) {
                Some(comparison) => {
                    let ordered = comparison == Comparison::Between
                        || matches!(operator, Some("<" | "<=" | ">" | ">="));
                    Test::comparison(comparison, self.reads(node), |column, constant| {
                        // An ENUM has each label, and MySQL compares the order of two as numbers.
                        if !ordered && enums::beside_labels(node, column) {
                            return Held::Exactly;
                        }
                        held(self.ast, &operands[column], &operands[constant])
                    })
                }
                None => Test::value(self.read(condition)),
            },
        };
        // IS NOT NULL and NOT IN.
        if matches!(node.kind.as_str(), "null_test" | "membership")
            && node.original.negated(self.ast)
        {
            !test
        } else {
            test
        }
    }

    /// Whether a test, which has to be TRUE or, without `holds`, not to be, is an equality of a Text column
    /// whose keys MySQL finds by the column's own collation.
    fn folds(&self, node: &SQLOperation, holds: bool) -> bool {
        let operands = &node.operands;
        let text = |at: usize| {
            let bound = operands
                .get(at)
                .filter(|bound| !rows::mysql_reads_slot(bound))?;
            rows::literal_text(self.ast, bound)
        };
        // MySQL makes an equality of a range of one text, but not of two `?`.
        let equal = match node.kind.as_str() {
            "between" => holds && text(1).is_some() && text(1) == text(2),
            _ => is_equality(self.ast, node, holds),
        };
        let collates = || rows::operand_collates(self.ast, "mysql", rows::TextUse::Equal, operands);
        equal
            && (operands.iter().zip(collates())).any(|(operand, collates)| {
                stage_column(self.ast, operand)
                    .is_some_and(|read| !collates && rows::own_collation(&read.realization))
            })
    }

    /// Whether MySQL looks a MIN or MAX up by such an equality, of a column of a table itself: not by a
    /// list of two. One under an OR counts too: MySQL drops each side that it finds false before it
    /// reads a row, such as `x IS NULL` over a column that is NOT NULL.
    fn decides(&self, condition: &RowValue, holds: bool) -> bool {
        let RowValue::SQLOperation(node) = condition else {
            return false;
        };
        let operands = &node.operands;
        match (node.kind.as_str(), node.original.operator(self.ast)) {
            ("not", _) => operands.iter().any(|operand| self.decides(operand, !holds)),
            ("logical", _) => operands.iter().any(|operand| self.decides(operand, holds)),
            _ => {
                let own = |read: &SQLStageReference| {
                    read.column.source_port.as_ref() == Some(&read.column.terminal)
                };
                (node.kind != "membership" || operands.len() == 2)
                    && self.folds(node, holds)
                    && (operands.iter())
                        .any(|operand| stage_column(self.ast, operand).is_some_and(own))
            }
        }
    }
}

/// The column that a value is, under no operation but a unary plus.
fn stage_column<'a>(ast: &Ast, value: &'a RowValue) -> Option<&'a SQLStageReference> {
    match value {
        RowValue::SQLStageReference(read) => Some(read),
        RowValue::SQLOperation(node)
            if node.kind == "sign" && node.original.operator(ast) == Some("+") =>
        {
            stage_column(ast, node.operands.first()?)
        }
        _ => None,
    }
}

fn comparison_of(node: &SQLOperation) -> Option<Comparison> {
    match node.kind.as_str() {
        "comparison" => Some(Comparison::Pair),
        "membership" => Some(Comparison::Among),
        "between" => Some(Comparison::Between),
        "scalar_call" => {
            (node.original.callee_name() == Some("same_value")).then_some(Comparison::Same)
        }
        _ => None,
    }
}

/// How the storage of a column holds the values that the constant beside it can have. A placeholder,
/// or what is computed from one, can have each value of its type: the SQL is the same whatever it is
/// bound to.
fn held(ast: &Ast, read: &RowValue, constant: &RowValue) -> Held {
    let of = |value| realization_of(ast, value, "mysql");
    let (column, value) = (of(read), of(constant));
    let bound = value.varies || rows::holds_placeholder(constant);
    // The digits before and after the point.
    let digits =
        |of| rows::_decimal_parameters("mysql", of).map(|(all, after)| (all - after, after));
    let ints = match bound {
        true => rows::signed_range(&value.storage),
        false => rows::proven_int_bounds(&value).or_else(|| rows::int_bounds(&value)),
    };
    match column.tag.as_str() {
        "Int" => match (
            rows::whole_range(read).or_else(|| rows::signed_range(&column.storage)),
            ints,
        ) {
            (Some((least, most)), Some((low, high))) if least <= low && high <= most => {
                Held::Exactly
            }
            _ => Held::Not,
        },
        "Decimal" => {
            let whole = |value: i64| value.unsigned_abs().to_string().len() as i64;
            let values = (ints.map(|(low, high)| (whole(low).max(whole(high)), 0)))
                .or_else(|| digits(&value));
            match (digits(&column), values) {
                (Some(held), Some(value)) if value.0 <= held.0 && value.1 <= held.1 => {
                    Held::Exactly
                }
                // What rounds up to one digit more is still held.
                (Some(held), Some(value)) if value.0 < held.0 => Held::Rounded,
                _ => Held::Not,
            }
        }
        // A DATETIME holds each day.
        "Timestamp" | "Instant" if value.tag == column.tag => {
            if rows::time_held(ast, read, constant) {
                Held::Exactly
            } else {
                Held::Rounded
            }
        }
        "Text" => match column.storage.get("length").and_then(rows::int_of) {
            // An index of a TEXT column holds a part of each value, which gives no keys.
            None => Held::Exactly,
            // A CHAR drops the spaces at its end.
            Some(length) => match rows::literal_text(ast, constant).filter(|_| !bound) {
                Some(text) if text.chars().count() as i64 <= length && !text.ends_with(' ') => {
                    Held::Exactly
                }
                _ => Held::Rounded,
            },
        },
        "Bool" | "Float" | "Date" | "Timestamp" | "Instant" | "UUID" => Held::Exactly,
        _ => Held::Rounded,
    }
}
