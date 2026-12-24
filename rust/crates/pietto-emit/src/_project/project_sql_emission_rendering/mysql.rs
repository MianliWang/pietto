//! MySQL relation forms: merges, NULL-extension markers, stored relations read twice, copies, semijoins.

use super::*;

use pietto_semantic::semantic::join_rows::_null_propagating_call;

use crate::_project::project_sql_emission_guards::{fails_itself, raises_itself};

fn told_column(w: &mut _Writer<'_>, alias: &str, name: &str, subject: &Subject) -> Raises<()> {
    w.identifier(alias, "kept_scope", subject)?;
    w.syntax(".", "kept_qualifier", subject)?;
    w.identifier(name, "kept_column", subject)
}

/// The tests of a guard or of a `kept` column, with their failures: a row at fault passes the tests
/// before, so the condition itself fails for it, which NULL would hide.
fn kept_tests(
    w: &mut _Writer<'_>,
    tests: &KeptTests,
    alias: &str,
    subject: &Subject,
) -> Raises<()> {
    for (test, after) in tests {
        let (Test::Kept(.., missing) | Test::Condition(_, missing)) = test;
        for (position, (symbol, column)) in missing.iter().enumerate() {
            let open = if position == 0 { "(" } else { " IS NULL AND " };
            let terminal = Subject::from(&column.terminal);
            w.syntax(open, "kept_missing", subject)?;
            w.identifier(&symbol.name, "kept_scope", &terminal)?;
            w.syntax(".", "kept_qualifier", subject)?;
            w.identifier(&column.name, "kept_missing_column", &terminal)?;
        }
        if !missing.is_empty() {
            w.syntax(" IS NULL OR ", "kept_missing", subject)?;
        }
        match test {
            Test::Kept(symbol, _, place, _) => {
                told_column(w, &symbol.name, &kept_name(*place), subject)?;
            }
            Test::Condition(value, _) => {
                let around = (w.asking, w.testing, w.repeating);
                (w.asking, w.testing, w.repeating) = (true, false, false);
                let written = w.scalar(value, alias);
                (w.asking, w.testing, w.repeating) = around;
                written?;
            }
        }
        if !missing.is_empty() {
            w.syntax(")", "kept_missing", subject)?;
        }
        if !after.is_empty() {
            let role = if *after == IS_TRUE {
                "kept_true"
            } else {
                "kept_and"
            };
            w.syntax(after, role, subject)?;
        }
    }
    Ok(())
}

/// What stands for the value that `write` writes where the tests of its guard remove the row: of the
/// same type, and NULL where the value is NULL for a missing row, by which MySQL joins a LEFT JOIN
/// as an inner one. It neither fails nor warns, since the MySQL route refuses a warning: what could
/// computes with zeros.
fn bare(w: &mut _Writer<'_>, write: impl FnOnce(&mut _Writer<'_>) -> Raises<()>) -> Raises<()> {
    let around = (w.bare, w.testing, w.repeating);
    (w.bare, w.testing, w.repeating) = (true, true, true);
    let written = write(w);
    (w.bare, w.testing, w.repeating) = around;
    written
}

/// A value, under a guard where it has `tests`.
pub(super) fn guarded(
    w: &mut _Writer<'_>,
    tests: Option<&KeptTests>,
    alias: &str,
    subject: &Subject,
    value: impl Fn(&mut _Writer<'_>) -> Raises<()>,
) -> Raises<()> {
    let Some(tests) = tests.filter(|_| !w.bare && !w.asking) else {
        return value(w);
    };
    let outer = w.guards.outer;
    w.syntax(
        if outer { "IF(" } else { "CASE WHEN " },
        "kept_open",
        subject,
    )?;
    kept_tests(w, tests, alias, subject)?;
    w.syntax(if outer { ", " } else { " THEN " }, "kept_then", subject)?;
    value(w)?;
    if outer {
        w.syntax(", ", "kept_else", subject)?;
        bare(w, value)?;
    }
    w.syntax(if outer { ")" } else { " END" }, "kept_close", subject)
}

/// The columns for the guards of its readers that a unit reads itself from a derived table.
pub(super) fn told_of_table(w: &mut _Writer<'_>, unit: &Unit, alias: &str) -> Raises<()> {
    for told in w.guards.told.get(unit).cloned().unwrap_or_default() {
        let subject = unit_subject(unit)?;
        w.syntax(", ", "kept_item", &subject)?;
        told_column(w, alias, &told.name(), &subject)?;
        w.syntax(" AS ", "kept_alias", &subject)?;
        w.identifier(&told.name(), "kept_column", &subject)?;
    }
    Ok(())
}

/// The `kept` columns of a set, as an operand gives them or, with None, as the table does that
/// holds the rows of all.
pub(super) fn told_of_set(
    w: &mut _Writer<'_>,
    unit: &Arc<SetBody>,
    alias: &str,
    operand: Option<&SetOperandBody>,
    grouped: bool,
) -> Raises<()> {
    let set = Unit::Set(unit.clone());
    let subject = unit_subject(&set)?;
    for told in w.guards.told.get(&set).cloned().unwrap_or_default() {
        let Told::Kept(_, tests) = &told else {
            continue;
        };
        let read = match operand {
            None => Some(told.name()),
            Some(operand) => tests.iter().find_map(|(test, _)| match test {
                Test::Kept(symbol, _, place, _) if *symbol == operand.symbol => {
                    Some(kept_name(*place))
                }
                _ => None,
            }),
        };
        w.syntax(
            if grouped { ", ANY_VALUE(" } else { ", " },
            "kept_item",
            &subject,
        )?;
        match read {
            Some(name) => told_column(w, alias, &name, &subject)?,
            None => w.syntax("TRUE", "kept_all", &subject)?,
        }
        w.syntax(
            if grouped { ") AS " } else { " AS " },
            "kept_alias",
            &subject,
        )?;
        w.identifier(&told.name(), "kept_column", &subject)?;
    }
    Ok(())
}

/// What the CTE that the groups or the windows of a unit read tells for each `kept` of the unit, as
/// their last keys: the unit has no condition of its own.
pub(super) fn kept_keys(
    w: &mut _Writer<'_>,
    unit: &Unit,
    alias: &str,
    subject: &Subject,
) -> Raises<()> {
    for told in w.guards.told.get(unit).cloned().unwrap_or_default() {
        let Told::Kept(_, tests) = told else { continue };
        for (test, _) in tests {
            if let Test::Kept(_, _, place, _) = test {
                w.syntax(", ", "kept_key", subject)?;
                told_column(w, alias, &kept_name(place), subject)?;
            }
        }
    }
    Ok(())
}

/// The columns of a unit for the guards of its readers, after its others. `output` writes the one at
/// a position.
pub(super) fn told_items(
    w: &mut _Writer<'_>,
    unit: &Unit,
    alias: &str,
    output: impl Fn(&mut _Writer<'_>, usize) -> Raises<()>,
) -> Raises<()> {
    for told in w.guards.told.get(unit).cloned().unwrap_or_default() {
        let subject = unit_subject(unit)?;
        w.syntax(", ", "kept_item", &subject)?;
        match &told {
            Told::Kept(_, tests) => kept_tests(w, tests, alias, &subject)?,
            Told::Bare(position) => bare(w, |w| output(w, *position))?,
        }
        w.syntax(" AS ", "kept_alias", &subject)?;
        w.identifier(&told.name(), "kept_column", &subject)?;
    }
    Ok(())
}

/// Each input of a JOIN, whether the JOIN NULL-extends it, and the columns that it publishes.
#[allow(clippy::type_complexity)] // the three facts of each side
fn join_sides(join: &JoinBody) -> [(&Arc<JoinInput>, bool, Vec<&Arc<JoinColumn>>); 2] {
    use AuthoredJoinKind::{Full, Left, Right};
    let (left, right) = &join.inputs;
    [
        (left, matches!(join.kind(), Right | Full)),
        (right, matches!(join.kind(), Left | Full)),
    ]
    .map(|(input, extended)| {
        let own = |column: &&Arc<JoinColumn>| {
            (column.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol))
        };
        let columns = (join.columns.iter())
            .filter_map(|column| match column {
                JoinOutput::Column(column) => Some(column),
                _ => None,
            })
            .filter(own)
            .collect();
        (input, extended, columns)
    })
}

/// The units that MySQL may merge into the NULL-extended side of an outer JOIN, at once or through
/// another such unit. It merges no UNION ALL, grouping, window, DISTINCT or LIMIT.
pub(super) fn nullable_units(units: &[Unit]) -> HashSet<Unit> {
    let mut pending = Vec::new();
    for unit in units {
        if let Unit::Join(join) = unit {
            let sides = join_sides(join).into_iter();
            pending
                .extend(sides.filter_map(|(i, extended, _)| extended.then(|| i.producer.clone())));
        }
    }
    let mut found = HashSet::new();
    while let Some(producer) = pending.pop() {
        let Producer::Unit(unit) = producer else {
            continue;
        };
        if let Some(inputs) = merged_inputs(&unit)
            && found.insert(unit)
        {
            pending.extend(inputs);
        }
    }
    found
}

/// The inputs of a unit that MySQL may merge into its reader, None for one that it never merges:
/// a UNION ALL, grouping, window, DISTINCT or LIMIT.
fn merged_inputs(unit: &Unit) -> Option<Vec<Producer>> {
    match unit {
        Unit::Row(body) if body.aggregation.is_none() && body.window.is_none() => {
            Some(scanned(body).map(Producer::Unit).into_iter().collect())
        }
        Unit::Result(body) if body.distinct.is_none() && body.limit.is_none() => {
            Some(vec![Producer::Unit(Unit::Row(body.scan.body.clone()))])
        }
        Unit::Join(join) if join.kind() != AuthoredJoinKind::Full => {
            let (left, right) = &join.inputs;
            let mut inputs = vec![left.producer.clone()];
            // The right input of a semi JOIN stands in its subquery.
            if join.membership.is_none() {
                inputs.push(right.producer.clone());
            }
            Some(inputs)
        }
        _ => None,
    }
}

/// The unit that a row body reads, None for a table.
pub(in crate::_project) fn scanned(body: &RowBody) -> Option<Unit> {
    match &body.scan {
        Scan::Named(scan) => Some(scan.body.clone()),
        Scan::Stage(scan) => Some(Unit::Row(scan.body.clone())),
        Scan::Join(scan) => Some(Unit::Join(scan.body.clone())),
        Scan::Result(scan) => Some(Unit::Row(scan.body.clone())),
        Scan::Source(_) => None,
    }
}

/// The JOINs of the SQL that MySQL runs as one once it has merged each CTE that it can: the outer
/// ones, all of them with the semijoins, and the antijoins. Two of each are enough to know.
/// R2's pages count those of their own SQL and ask the same questions.
pub type Joins = [usize; 3];

pub const NO_JOINS: Joins = [0; 3];

/// The JOIN of an INNER or CROSS JOIN, and of a LEFT or RIGHT one.
pub const INNER_JOIN: Joins = [0, 1, 0];
pub const OUTER_JOIN: Joins = [1, 1, 0];

pub fn both(one: Joins, other: Joins) -> Joins {
    std::array::from_fn(|kind| (one[kind] + other[kind]).min(2))
}

/// Whether MySQL 8.4.12 can return wrong rows where it runs these JOINs once per outer row. When
/// it runs a hash join again whose build input is an outer hash join or a hash antijoin, that
/// input's first row is the last one of the run before, so rows are lost or repeated
/// (b-myd/REPORT.md 1.3, b-en14/PREP.md 3). Antijoins alone build on the tables that they test.
pub fn misruns([outer, joins, anti]: Joins) -> bool {
    outer > 0 && joins > 1 || anti > 0 && joins > 0
}

/// The JOINs that a test adds whose SQL holds the JOINs `inside`: those of a semijoin's SQL stand
/// beside its reader's, but an antijoin's SQL is its build input.
pub fn test_joins(inside: Joins, semijoin: bool) -> Joins {
    if semijoin {
        both(tested(true), inside)
    } else if misruns(both(BUILT, inside)) {
        both(tested(false), BUILT)
    } else {
        tested(false)
    }
}

/// Counts the `Joins` of a statement's units in the order of their definitions.
struct JoinCount<'a> {
    ast: &'a Ast,
    nullable: &'a HashSet<Unit>,
    /// The units that end in a LIMIT, whose JOINs run apart from their readers'.
    stored: &'a HashSet<Unit>,
    counted: HashMap<Unit, Joins>,
}

impl JoinCount<'_> {
    fn unit(&self, unit: &Unit) -> Joins {
        if let Some(joins) = self.counted.get(unit) {
            return *joins;
        }
        // A relation with a subquery output counts as merged: MySQL merges it where the output
        // reads no column of the row, or only constants.
        let inputs = merged_inputs(unit).filter(|_| !self.stored.contains(unit));
        let Some(inputs) = inputs else {
            return NO_JOINS;
        };
        let read = (inputs.iter()).fold(NO_JOINS, |joins, input| both(joins, self.producer(input)));
        // Inside an outer JOIN each test compares with 0, so MySQL makes no JOIN of it.
        let bare = !self.nullable.contains(unit);
        let own = match unit {
            Unit::Join(join) if join.membership.is_none() => {
                use AuthoredJoinKind::{Left, Right};
                if matches!(join.kind(), Left | Right) {
                    OUTER_JOIN
                } else {
                    let on = join.predicate.as_ref().filter(|_| bare);
                    both(INNER_JOIN, self.tests(on, Place::Once))
                }
            }
            Unit::Join(join) if bare => {
                let semijoin = join.membership == Some("exists");
                if semijoin && rowless(join) {
                    NO_JOINS
                } else {
                    let right = &join.inputs.1.producer;
                    self.test(right, join.predicate.as_ref(), Place::Rerun, semijoin)
                }
            }
            Unit::Row(body) if bare => {
                self.tests(body.predicate.as_ref().map(|p| &p.value), where_place(body))
            }
            _ => NO_JOINS,
        };
        both(read, own)
    }

    fn producer(&self, producer: &Producer) -> Joins {
        match producer {
            Producer::Unit(unit) => self.unit(unit),
            _ => NO_JOINS,
        }
    }

    /// The JOINs that a test of `producer` on `condition` adds.
    fn test(
        &self,
        producer: &Producer,
        condition: Option<&RowValue>,
        place: Place,
        semijoin: bool,
    ) -> Joins {
        let inside = both(self.producer(producer), self.tests(condition, place));
        test_joins(inside, semijoin)
    }

    fn tests(&self, condition: Option<&RowValue>, place: Place) -> Joins {
        let (_, tests) = split_tests(self.ast, condition, place);
        (tests.into_iter()).fold(NO_JOINS, |joins, (read, semijoin)| {
            let (target, condition) = (&read.target.producer, read.predicate.as_ref());
            both(joins, self.test(target, condition, Place::Test, semijoin))
        })
    }
}

/// Tests, each with whether MySQL makes a semijoin of it, or else an antijoin.
type Tests = Vec<(Arc<SQLBlockRead>, bool)>;

/// The JOIN that MySQL makes of a test.
fn tested(semijoin: bool) -> Joins {
    if semijoin { [0, 1, 0] } else { [0, 0, 1] }
}

/// What SQL that is the build input of an antijoin runs beside: the antijoin.
const BUILT: Joins = [0, 1, 0];

/// Where a condition outside an outer JOIN stands: in an ON or a WHERE that MySQL runs once, in a
/// test (its own condition), or in the ON of a semi or anti JOIN or the WHERE of a let that
/// captures a row, which MySQL may run once per outer row as it may a test.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
    Once,
    Test,
    Rerun,
}

/// The place of the WHERE of a row body: the body of a let that captures a row has no name.
pub(super) fn where_place(body: &RowBody) -> Place {
    if body.symbol.is_none() && !body.r#final {
        Place::Rerun
    } else {
        Place::Once
    }
}

/// The tests of a condition that MySQL would make semijoins or antijoins, as `semijoins` gives
/// them: those that compare with 0, so that it makes none, and the others. Beside a semijoin of a
/// test that reads no outer row, MySQL 8.4 loses the conditions of other semijoins; and where it
/// runs an antijoin beside a semijoin once per outer row, it `misruns` them. `stored_each_row` has
/// its own reason.
pub(super) fn split_tests(
    ast: &Ast,
    condition: Option<&RowValue>,
    place: Place,
) -> (Vec<Arc<SQLBlockRead>>, Tests) {
    let (mut compared, mut joined) = (Vec::new(), Vec::new());
    for (read, semijoin) in condition.map_or(Vec::new(), |item| semijoins(ast, item, false)) {
        if place != Place::Test && (semijoin && uncorrelated(&read) || stored_each_row(&read)) {
            compared.push(read);
        } else {
            joined.push((read, semijoin));
        }
    }
    if place != Place::Once && joined.iter().any(|(_, semijoin)| *semijoin) {
        joined.retain(|(read, semijoin)| {
            if !semijoin {
                compared.push(read.clone());
            }
            *semijoin
        });
    }
    (compared, joined)
}

/// The relations that MySQL would run once per outer row with JOINs in their SQL that it
/// `misruns`, the tests beside them included. Each ends in a LIMIT, so MySQL computes it once.
/// They are found in the order of their definitions, as the JOINs of one that is stored count no
/// more in its readers. `stored` are the relations that end in a LIMIT anyway.
fn rerun_relations(
    ast: &Ast,
    units: &[Unit],
    nullable: &HashSet<Unit>,
    stored: &HashSet<Unit>,
) -> HashSet<Unit> {
    // Each relation that SQL reads which MySQL may run once per outer row, and the tests that MySQL
    // joins beside it there.
    let mut read: HashMap<Unit, Joins> = HashMap::new();
    let mut rerun = |producer: &Producer, condition: Option<&RowValue>, place: Place| {
        let (_, tests) = split_tests(ast, condition, place);
        // The SQL of an antijoin, as its build input, runs apart from the rest.
        let mut inputs = vec![(NO_JOINS, vec![(producer.clone(), tests)])];
        while let Some((mut beside, mut pending)) = inputs.pop() {
            let mut relations = Vec::new();
            while let Some((producer, mut tests)) = pending.pop() {
                if let Producer::Unit(body) = &producer
                    && inline_body(body)
                    && !nullable.contains(body)
                {
                    for level in inline_chain(body) {
                        if let Unit::Row(level) = &level {
                            let condition = level.predicate.as_ref().map(|p| &p.value);
                            tests.extend(split_tests(ast, condition, Place::Rerun).1);
                        }
                    }
                }
                for (test, semijoin) in tests {
                    beside = both(beside, tested(semijoin));
                    let (_, inside) = split_tests(ast, test.predicate.as_ref(), Place::Test);
                    let inside = (test.target.producer.clone(), inside);
                    if semijoin {
                        pending.push(inside);
                    } else {
                        inputs.push((BUILT, vec![inside]));
                    }
                }
                relations.extend(relation_read(&producer));
            }
            for relation in relations {
                let known = read.entry(relation).or_default();
                *known = std::array::from_fn(|kind| beside[kind].max(known[kind]));
            }
        }
    };
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        for (input, extended, _) in join_sides(join) {
            if extended {
                rerun(&input.producer, None, Place::Once);
            }
        }
        let right = &join.inputs.1.producer;
        if join.membership.is_some() && !rowless(join) {
            // Also where it compares with 0: the tests inside it are semijoins still.
            rerun(right, join.predicate.as_ref(), Place::Rerun);
        } else if lateral_body(join).is_some() {
            rerun(right, None, Place::Once);
        }
    }
    for root in row_value_roots(units) {
        let ValueRoot::Value(value) = root else {
            continue;
        };
        for node in spliced_value_nodes(&[value]) {
            // MySQL may also run an `in` whose relation reads no outer row once per outer row, as
            // the EXISTS that it makes of it: b-en14/runs/r2/uncorrelated_in.sql.
            if let RowValue::SQLBlockRead(read) = &node
                && !uncorrelated(read)
            {
                rerun(&read.target.producer, read.predicate.as_ref(), Place::Test);
            }
        }
    }
    let mut count = JoinCount {
        ast,
        nullable,
        stored,
        counted: HashMap::new(),
    };
    let mut found = HashSet::new();
    for unit in units {
        let mut joins = count.unit(unit);
        if joins != NO_JOINS
            && read
                .get(unit)
                .is_some_and(|&beside| misruns(both(joins, beside)))
        {
            found.insert(unit.clone());
            joins = NO_JOINS;
        }
        count.counted.insert(unit.clone(), joins);
    }
    found
}

/// The relation that a read names, or that the body of the let that it reads names.
fn relation_read(producer: &Producer) -> Option<Unit> {
    let Producer::Unit(unit) = producer else {
        return None;
    };
    if !inline_body(unit) {
        return Some(unit.clone());
    }
    match inline_chain(unit).first() {
        Some(Unit::Row(body)) => scanned(body),
        _ => None,
    }
}

/// Whether a semi or anti JOIN reads no column of its left input.
pub(super) fn rowless(join: &JoinBody) -> bool {
    let right = &join.inputs.1;
    join.equalities.is_empty()
        && !captures(&right.producer)
        && reads_only(&right.symbol, join.predicate.iter())
}

/// The LATERAL bodies without LIMIT that MySQL does not merge into their JOIN, as a column reads
/// both a field and a subquery. It pushes the conditions of a reader into them.
fn unmerged_lets(units: &[Unit]) -> HashSet<Unit> {
    let mixed = |column: &RowColumn| {
        let RowColumn::Value(column) = column else {
            return false;
        };
        let nodes = rows::rendered_value_nodes(&column.value);
        let has = |wanted: fn(&RowValue) -> bool| nodes.iter().any(wanted);
        has(rows::mysql_subquery)
            && has(|node| {
                matches!(
                    node,
                    RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
                )
            })
    };
    (units.iter())
        .filter_map(|unit| match unit {
            Unit::Join(join) => lateral_body(join),
            _ => None,
        })
        .filter(|body| {
            let levels = inline_chain(body);
            !limited(body)
                && (levels.iter())
                    .any(|unit| matches!(unit, Unit::Row(u) if u.columns.iter().any(mixed)))
        })
        .cloned()
        .collect()
}

/// The let body that a JOIN reads LATERAL.
pub(super) fn lateral_body(join: &JoinBody) -> Option<&Unit> {
    match &join.inputs.1.producer {
        Producer::Unit(unit) if inline_body(unit) => Some(unit),
        _ => None,
    }
}

pub(super) fn limited(unit: &Unit) -> bool {
    matches!(unit, Unit::Result(body) if body.limit.is_some())
}

/// The units that MySQL must not merge beside a LATERAL table: `mysql_laterals::kept_apart` of
/// the statement, each with whether it ends in the LIMIT that keeps every row, and in
/// `HAVING TRUE` otherwise. `nullable` are its `nullable_units`, and `stored` the units that end
/// in that LIMIT anyway.
pub fn laterals_apart(
    ast: &Ast,
    units: &[Unit],
    nullable: &HashSet<Unit>,
    stored: &HashSet<Unit>,
) -> HashMap<Unit, bool> {
    let mut laterals = Laterals {
        ast,
        nullable,
        stored,
        selects: Vec::new(),
        at: HashMap::new(),
        filled: HashMap::new(),
    };
    for unit in units {
        laterals.unit(unit);
    }
    let found = mysql_laterals::kept_apart(&laterals.selects);
    (laterals.at.into_iter())
        .filter_map(|(unit, at)| {
            // No HAVING can follow an ORDER BY.
            let ordered = matches!(&unit, Unit::Result(body) if body.order.is_some());
            let limit = *found.get(&at)? || ordered;
            Some((unit, limit))
        })
        .collect()
}

/// Reads the units of a statement as the SELECTs of `mysql_laterals`.
struct Laterals<'a> {
    ast: &'a Ast,
    nullable: &'a HashSet<Unit>,
    stored: &'a HashSet<Unit>,
    selects: Vec<Select>,
    at: HashMap<Unit, usize>,
    /// The outer JOINs that may fill a column with NULL, by its terminal.
    filled: HashMap<PlanRef, BTreeSet<usize>>,
}

impl Laterals<'_> {
    fn unit(&mut self, unit: &Unit) {
        for root in row_value_roots(std::slice::from_ref(unit)) {
            let ValueRoot::Value(value) = root else {
                continue;
            };
            for node in spliced_value_nodes(&[value]) {
                if let RowValue::SQLBlockRead(read) = &node {
                    let mut select = Select::default();
                    self.test(read, &mut select);
                    self.selects.push(select);
                }
            }
        }
        let mut select = match unit {
            Unit::Join(join) => self.join(join, !self.nullable.contains(unit)),
            Unit::Row(body) => {
                let mut select = Select::default();
                if let Some(read) = scanned(body) {
                    self.relation(&Producer::Unit(read), &mut select, true, true);
                }
                if let Some(predicate) = &body.predicate {
                    select.tested.extend(self.columns(&predicate.value, true));
                    if !self.nullable.contains(unit) {
                        self.tests(&predicate.value, where_place(body), &mut select);
                    }
                }
                select
            }
            Unit::Result(body) => {
                let mut select = Select::default();
                let read = Producer::Unit(Unit::Row(body.scan.body.clone()));
                self.relation(&read, &mut select, true, true);
                select
            }
            Unit::Set(_) | Unit::Values(_) => return,
        };
        select.merges = merged_inputs(unit).is_some() && !self.stored.contains(unit);
        self.at.insert(unit.clone(), self.selects.len());
        if select.merges {
            self.publish(unit);
        }
        self.selects.push(select);
    }

    fn join(&mut self, join: &JoinBody, bare: bool) -> Select {
        use AuthoredJoinKind::{Cross, Inner};
        let (left, right) = &join.inputs;
        let on = join.predicate.as_ref();
        let inner = matches!(join.kind(), Inner | Cross);
        // An outer JOIN drops rows of the input that it fills with NULL alone.
        let sides = join_sides(join);
        let drops = |scope: Option<&Arc<SQLSymbol>>| {
            inner
                || scope.is_none_or(|scope| {
                    (sides.iter())
                        .any(|(input, extended, _)| *extended && Arc::ptr_eq(scope, &input.symbol))
                })
        };
        let mut select = Select::default();
        self.relation(&left.producer, &mut select, true, bare);
        let mut tested: BTreeSet<usize> = (join.equalities.iter())
            .flat_map(|pair| {
                [
                    (&pair.left_scope, &pair.left),
                    (&pair.right_scope, &pair.right),
                ]
            })
            .filter(|(scope, _)| join.membership.is_some() || drops(scope.as_ref()))
            .flat_map(|(_, column)| self.fills(&column.terminal))
            .collect();
        if let Some(membership) = join.membership {
            let mut test = Select {
                tested,
                ..Select::default()
            };
            self.relation(&right.producer, &mut test, true, true);
            if let Some(on) = on {
                test.tested.extend(self.columns(on, true));
                self.tests(on, Place::Rerun, &mut test);
            }
            if bare && membership == "exists" && !rowless(join) {
                select.joins = true;
                select.reads.extend(test.reads);
                select.tested.extend(test.tested);
            } else {
                self.selects.push(test);
            }
            return select;
        }
        for read in on.map_or(Vec::new(), read_columns) {
            if drops(read.scope.as_ref()) {
                tested.extend(self.fills(&read.column.terminal));
            }
        }
        select.tested.extend(tested);
        if let Some(on) = on.filter(|_| bare && inner) {
            self.tests(on, Place::Once, &mut select);
        }
        if let Some(body) = lateral_body(join)
            && self.refilled(body)
        {
            let mut table = Select::default();
            self.relation(&right.producer, &mut table, true, bare && inner);
            self.selects.push(table);
            select.refills = true;
            return select;
        }
        // MySQL merges the conditions of a LATERAL body into the ON.
        self.relation(&right.producer, &mut select, inner, bare && inner);
        select.outer = !inner;
        select.joins |= inner;
        select
    }

    /// Whether MySQL keeps the rows of a LATERAL body in a table that it fills for each outer row.
    fn refilled(&self, body: &Unit) -> bool {
        self.stored.contains(body)
            || (inline_chain(body).iter()).any(|level| merged_inputs(level).is_none())
    }

    /// What a read of a producer in a FROM brings into the SELECT that reads it, whose rows a
    /// condition of a let's body drops too where `captured`. `bare`: no outer JOIN takes the tests
    /// of that body.
    fn relation(&mut self, producer: &Producer, select: &mut Select, captured: bool, bare: bool) {
        let relation = relation_read(producer);
        select
            .reads
            .extend(relation.and_then(|unit| self.at.get(&unit)));
        let Producer::Unit(body) = producer else {
            return;
        };
        if !inline_body(body) {
            return;
        }
        let merges = !self.refilled(body);
        for level in inline_chain(body) {
            if let Unit::Row(level) = &level
                && let Some(predicate) = &level.predicate
            {
                (select.tested).extend(self.columns(&predicate.value, captured));
                if bare {
                    self.tests(&predicate.value, Place::Rerun, select);
                }
            }
            if merges {
                self.publish(&level);
            }
        }
    }

    /// The semijoins that MySQL makes of a condition's tests.
    fn tests(&mut self, condition: &RowValue, place: Place, select: &mut Select) {
        for (read, semijoin) in split_tests(self.ast, Some(condition), place).1 {
            if semijoin {
                select.joins = true;
                self.test(&read, select);
            }
        }
    }

    /// What the SQL of a test brings into the SELECT that MySQL merges it into.
    fn test(&mut self, read: &SQLBlockRead, select: &mut Select) {
        self.relation(&read.target.producer, select, true, true);
        // An `in` compares the one column of its relation.
        if let Producer::Unit(relation) = &read.target.producer
            && matches!(read.kind.as_str(), "in" | "not_in")
        {
            // `filled` holds the columns of a relation that MySQL merges.
            for (column, _) in self.published(relation) {
                select.tested.extend(self.fills(&column));
            }
        }
        if let Some(predicate) = &read.predicate {
            select.tested.extend(self.columns(predicate, true));
            self.tests(predicate, Place::Test, select);
        }
    }

    fn fills(&self, terminal: &PlanRef) -> BTreeSet<usize> {
        self.filled.get(terminal).cloned().unwrap_or_default()
    }

    /// The outer JOINs that may fill with NULL a column that a value reads outside its
    /// subqueries, those of a row that a let captures too where `captured`.
    fn columns(&self, value: &RowValue, captured: bool) -> BTreeSet<usize> {
        (read_columns(value).into_iter())
            .filter(|read| captured || !read.captured)
            .flat_map(|read| self.fills(&read.column.terminal))
            .collect()
    }

    fn publish(&mut self, unit: &Unit) {
        let columns = self.published(unit);
        self.filled.extend(columns);
    }

    /// The columns of a unit that MySQL merges, each with the outer JOINs that may fill it.
    fn published(&self, unit: &Unit) -> Vec<(PlanRef, BTreeSet<usize>)> {
        use crate::py::ResultColumnOrResultGroupColumn as R;
        let terminal = |column: &StageColumn| column.terminal.clone();
        match unit {
            Unit::Row(body) => (body.columns.iter())
                .filter_map(|column| match column {
                    RowColumn::Carry(c) => {
                        Some((terminal(&c.column), self.fills(&c.read.terminal)))
                    }
                    RowColumn::Value(c) => {
                        Some((terminal(&c.column), self.columns(&c.value, true)))
                    }
                    _ => None,
                })
                .collect(),
            Unit::Result(body) => (body.columns.iter())
                .filter_map(|column| match column {
                    R::ResultColumn(c) => Some((terminal(&c.column), self.fills(&c.read.terminal))),
                    R::ResultGroupColumn(_) => None,
                })
                .collect(),
            Unit::Join(join) => (join_sides(join).into_iter())
                .flat_map(|(_, extended, columns)| columns.into_iter().map(move |c| (c, extended)))
                .map(|(c, extended)| {
                    let mut outers = self.fills(&c.read.terminal);
                    outers.extend(self.at.get(unit).filter(|_| extended));
                    (terminal(&c.column), outers)
                })
                .collect(),
            Unit::Set(_) | Unit::Values(_) => Vec::new(),
        }
    }
}

/// A column that a value reads, with the alias of its input in a SELECT with more than one, and
/// whether it is one of a row that a let captures.
struct ReadColumn {
    scope: Option<Arc<SQLSymbol>>,
    column: Arc<StageColumn>,
    captured: bool,
}

/// The columns that a value reads outside its subqueries, an `in`'s own value included.
fn read_columns(value: &RowValue) -> Vec<ReadColumn> {
    let nodes = rows::rendered_value_nodes(value);
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(node) = nodes.get(at) {
        match node {
            RowValue::SQLStageReference(read) => {
                found.push(ReadColumn {
                    scope: read.scope.clone(),
                    column: read.column.clone(),
                    captured: false,
                });
            }
            RowValue::SQLCapturedReference(read) => {
                found.push(ReadColumn {
                    scope: Some(read.scope.clone()),
                    column: read.column.clone(),
                    captured: true,
                });
            }
            RowValue::SQLBlockRead(read) => {
                found.extend(read.operands.iter().flat_map(read_columns));
                at += rows::rendered_value_nodes(node).len();
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    found
}

/// Whether MySQL stores a CTE unit in a temporary table instead of merging it into its readers:
/// None when it merges it, else whether the table can hold more than one row. `limited` is a
/// unit that ends in `every_row` or `kept_apart`.
fn mysql_stored(unit: &Unit, limited: bool) -> Option<bool> {
    let subquery = |column: &RowColumn| {
        let RowColumn::Value(column) = column else {
            return false;
        };
        (rows::value_nodes(&column.value).iter()).any(rows::mysql_subquery)
    };
    let summed = |column: &RowColumn| {
        matches!(column, RowColumn::Window(c)
            if c.function == "sum" && !windowing::totals_float(c))
    };
    match unit {
        _ if limited => Some(true),
        // One row whatever it reads: r4-memmin2b.out, right under every accelerant.
        Unit::Row(body) if body.aggregation.as_ref().is_some_and(|a| a.keys.is_empty()) => {
            Some(false)
        }
        // A MySQL SUM window of Int stands in a derived table of its own, and MySQL merges its CTE:
        // b-marker-r4check/out/acc-sum.jsonl, right under every accelerant.
        Unit::Row(body) => (body.aggregation.is_some()
            || body.window.is_some() && !body.columns.iter().any(summed)
            || body.columns.iter().any(subquery))
        .then_some(true),
        Unit::Result(body) => (body.distinct.is_some() || body.limit.is_some()).then_some(true),
        Unit::Join(join) => (join.kind() == AuthoredJoinKind::Full).then_some(true),
        Unit::Set(_) => Some(true),
        // No row: r4-memmin2b.out, right under every accelerant.
        Unit::Values(body) => Some(!body.rows.is_empty()),
    }
}

/// The units that read, at once or through relations that MySQL merges, a relation that MySQL
/// keeps in a table of its own. MySQL can look up the rows of such a table by a value, and it
/// tells `-0.0` from `0.0` there when the session's temporary tables use MEMORY. Those kept `apart`
/// are among them, as MySQL stores each of them for its readers.
pub(super) fn stored_readers(
    units: &[Unit],
    limited: &HashSet<Unit>,
    apart: &HashMap<Unit, bool>,
) -> HashSet<Unit> {
    let mut found = HashSet::new();
    // Readers follow what they read.
    for unit in units {
        if apart.contains_key(unit) || reads_stored(unit, &found, limited) {
            found.insert(unit.clone());
        }
    }
    found
}

/// Whether `unit` is one of the `readers`, which hold those among the units that it reads.
pub(super) fn reads_stored(unit: &Unit, readers: &HashSet<Unit>, limited: &HashSet<Unit>) -> bool {
    let keeps = |input: &Producer| keeps(input, readers, limited);
    match unit {
        Unit::Row(body) => scanned(body).is_some_and(|input| keeps(&Producer::Unit(input))),
        Unit::Result(body) => keeps(&Producer::Unit(Unit::Row(body.scan.body.clone()))),
        Unit::Join(join) => keeps(&join.inputs.0.producer) || keeps(&join.inputs.1.producer),
        Unit::Set(_) | Unit::Values(_) => false,
    }
}

/// Whether the rows of `input` can come from a table that MySQL keeps for the statement.
pub(super) fn keeps(input: &Producer, readers: &HashSet<Unit>, limited: &HashSet<Unit>) -> bool {
    match input {
        Producer::Source(_) => false,
        Producer::Unnest(_) => true,
        Producer::Unit(input) => {
            readers.contains(input)
                || inline_body(input)
                // A SUM window stands in a derived table inside its merged CTE.
                || matches!(input, Unit::Row(body) if body.window.is_some())
                || mysql_stored(input, limited.contains(input)).is_some()
        }
    }
}

/// What a MySQL statement's tokens say of its CTEs: the CTEs that each body reads, by name or
/// by a copy of its SQL, the final body last; the CTEs that end in `every_row` or `kept_apart`;
/// the CTEs whose SQL stands in a copy, and those whose rows a read selects by name; the bodies that
/// hold a parameter; and those that pick among tied rows, with those whose picks a second
/// computation could change, as not each is a `settled_limit` or a `settled_window`.
struct Reads {
    reads: Vec<Vec<usize>>,
    limited: HashSet<usize>,
    copied: HashSet<usize>,
    shared: HashSet<usize>,
    parameters: HashSet<usize>,
    tied: HashSet<usize>,
    unsettled: HashSet<usize>,
}

/// The window functions whose values depend on the order of tied rows: two computations of a
/// relation with one, or with a ROWS frame, can differ.
pub const MYSQL_TIED_WINDOWS: &[&str] = &[
    "ROW_NUMBER(",
    "NTILE(",
    "LAG(",
    "LEAD(",
    "FIRST_VALUE(",
    "LAST_VALUE(",
    "NTH_VALUE(",
];

fn reads_of(
    ctes: &[Unit],
    sql: &[u8],
    events: &[Arc<RenderingEvent>],
    settled: &HashSet<Subject>,
) -> Reads {
    let names: HashMap<&str, usize> = (ctes.iter().enumerate())
        .filter_map(|(i, unit)| Some((unit.symbol()?.name.as_str(), i)))
        .collect();
    let named = |event: &RenderingEvent| {
        let text = sql.get(event.start as usize..event.end as usize)?;
        let text = std::str::from_utf8(text).ok()?;
        names.get(text.trim_matches('`')).copied()
    };
    let blocks: Vec<_> = ctes.iter().map(|unit| unit_subject(unit).ok()).collect();
    let last = ctes.len();
    let mut found = Reads {
        reads: vec![Vec::new(); last + 1],
        limited: HashSet::new(),
        copied: HashSet::new(),
        shared: HashSet::new(),
        parameters: HashSet::new(),
        tied: HashSet::new(),
        unsettled: HashSet::new(),
    };
    let text = |event: &RenderingEvent| sql.get(event.start as usize..event.end as usize);
    let (mut body, mut previous) = (last, "");
    for event in events {
        match event.role.as_str() {
            "cte_name" => body = named(event).unwrap_or(last),
            "with_body" => body = last,
            "cte_body_close" if matches!(previous, "every_row" | "kept_apart") => {
                found.limited.insert(body);
            }
            "copy_open" => {
                let copy = blocks
                    .iter()
                    .position(|b| b.as_ref() == Some(&event.subject));
                found.reads[body].extend(copy);
                found.copied.extend(copy);
            }
            role if event.kind == "identifier" && role.ends_with("_reference") => {
                found.reads[body].extend(named(event));
                if previous == "shared_open" {
                    found.shared.extend(named(event));
                }
            }
            _ if event.kind == "parameter" => {
                found.parameters.insert(body);
            }
            // An authored LIMIT, a window over the order of tied rows or a frame that counts rows.
            "limit" => {
                found.tied.insert(body);
                if !settled.contains(&event.subject) {
                    found.unsettled.insert(body);
                }
            }
            "window_open" | "window_frame_unit"
                if text(event).is_some_and(|t| {
                    MYSQL_TIED_WINDOWS.iter().any(|w| t == w.as_bytes()) || t.starts_with(b"ROWS")
                }) =>
            {
                found.tied.insert(body);
                if !settled.contains(&event.subject) {
                    found.unsettled.insert(body);
                }
            }
            _ => {}
        }
        previous = event.role.as_str();
    }
    found
}

/// How a MySQL statement, written without these forms, reads the CTEs that it reads more than once
/// and that MySQL stores in one temporary table, which can hold more than one row. The reads are
/// counted once MySQL has merged the other CTEs into their readers: a read through a merged CTE
/// counts once for each read of it. Once such a table leaves memory MySQL 8.4.12 loses rows of the
/// later reads of its bare name.
///
/// First, the CTEs whose SQL stands in place of each read: those of `laterals_apart`, which MySQL
/// would compute for each read that it merges, but for one whose copies could pick other tied rows
/// or would repeat a parameter. A copy's own reads count once for each copy.
///
/// Then those that `unit_read` reads by name, so MySQL computes each once: every other one but
/// MySQL's own INTERSECT and EXCEPT, which `mysql_repeated_read` refuses (b-tied/REPORT.md).
///
/// Last, the CTEs whose own SQL picks among tied rows and that MySQL would merge, so compute again
/// for each read, with other rows (b-en7/REPORT-r2.md): each is to end in `every_row`, so that
/// MySQL stores it. Not those whose every pick is settled: computed again they keep their rows, and
/// stored they would take no condition of a reader.
pub(super) fn mysql_copies(units: &[Unit], w: &_Writer<'_>) -> [HashSet<Unit>; 3] {
    let Some((_, ctes)) = units.split_last() else {
        return Default::default();
    };
    let found = reads_of(ctes, &w.chunks, &w.events, &w.settled);
    let mut times = vec![0usize; ctes.len() + 1];
    let [mut copied, mut shared, mut kept] = <[HashSet<usize>; 3]>::default();
    times[ctes.len()] = 1;
    for reader in (0..=ctes.len()).rev() {
        let (unit, tied) = (ctes.get(reader), found.tied.contains(&reader));
        let mut stored = unit.and_then(|unit| mysql_stored(unit, found.limited.contains(&reader)));
        if stored.is_none() && found.unsettled.contains(&reader) && times[reader] > 1 {
            kept.insert(reader);
            stored = Some(true);
        }
        if let Some(unit) = unit.filter(|_| stored == Some(true) && times[reader] > 1) {
            if w.apart.contains_key(unit)
                && mysql_stored(unit, false).is_none()
                && times[reader] <= COPIES
                && !tied
                && !found.parameters.contains(&reader)
            {
                copied.insert(reader);
            } else if !native_set(unit) {
                shared.insert(reader);
            }
        }
        let once = unit.is_none() || stored.is_some() && !copied.contains(&reader);
        let each = if once {
            times[reader].min(1)
        } else {
            times[reader]
        };
        for &read in &found.reads[reader] {
            times[read] = (times[read] + each).min(COPIES + 1);
        }
    }
    [copied, shared, kept].map(|of| of.into_iter().map(|i| ctes[i].clone()).collect())
}

/// Whether a CTE is MySQL's own INTERSECT or EXCEPT: two copies of it lose rows as two reads of
/// its name do (r4-matrix-b.json; EN-1, m1-matrix-P.md).
fn native_set(unit: &Unit) -> bool {
    matches!(unit, Unit::Set(set) if set.kind != SetOperationKind::Union && !sets::mysql_grouped(set))
}

/// Blocker detail of `mysql_repeated_read`.
pub const MYSQL_STORED_READ_TWICE: &str = "relation_read_limit_exceeded";

/// The first of MySQL's own INTERSECTs and EXCEPTs that a statement reads more than once, once
/// MySQL has merged the other CTEs into their readers (`mysql_copies`), with the first JOIN that
/// reads it. No form of two reads of it keeps every row. A copy is a read where it stands, and a
/// CTE that copies stand for is read nowhere else.
pub fn mysql_repeated_read(
    units: &[Unit],
    rendered: &RenderedSQL,
) -> Option<(Unit, Option<Arc<JoinBody>>)> {
    let (_, ctes) = units.split_last()?;
    let found = reads_of(ctes, &rendered.sql, &rendered.events, &HashSet::new());
    let merged = |i: usize| mysql_stored(&ctes[i], found.limited.contains(&i)).is_none();
    // Readers follow what they read; two reads are enough to refuse.
    let mut times = vec![0usize; ctes.len() + 1];
    times[ctes.len()] = 1;
    for reader in (0..=ctes.len()).rev() {
        let each = if found.copied.contains(&reader) {
            0
        } else {
            times[reader].min(1 + usize::from(reader < ctes.len() && merged(reader)))
        };
        for &read in &found.reads[reader] {
            times[read] = (times[read] + each).min(2);
        }
    }
    let twice = (0..ctes.len()).find(|&i| times[i] > 1 && native_set(&ctes[i]))?;
    // The first JOIN that reads it, at once or through merged CTEs.
    let reaches = |reader: usize| {
        let mut pending = found.reads[reader].clone();
        while let Some(read) = pending.pop() {
            if read == twice {
                return true;
            }
            if merged(read) {
                pending.extend(&found.reads[read]);
            }
        }
        false
    };
    let join = (units.iter().enumerate()).find_map(|(i, unit)| match unit {
        Unit::Join(join) if reaches(i) => Some(join.clone()),
        _ => None,
    });
    Some((ctes[twice].clone(), join))
}

/// Whether a MySQL statement reads more than once by name a relation that no second computation can
/// stand for, as it could give other rows or would repeat a parameter: one that picks among tied
/// rows or holds a parameter, itself or in a relation of its own reads that MySQL stores.
pub fn mysql_reads_once_computed(units: &[Unit], rendered: &RenderedSQL) -> bool {
    let Some((_, ctes)) = units.split_last() else {
        return false;
    };
    let found = reads_of(ctes, &rendered.sql, &rendered.events, &HashSet::new());
    let (mut seen, mut pending) = (found.shared.clone(), Vec::from_iter(&found.shared));
    while let Some(&body) = pending.pop() {
        let own = found.shared.contains(&body)
            || mysql_stored(&ctes[body], found.limited.contains(&body)).is_some();
        if found.tied.contains(&body) || own && found.parameters.contains(&body) {
            return true;
        }
        pending.extend(found.reads[body].iter().filter(|&&read| seen.insert(read)));
    }
    false
}

/// What the NULL-extended inputs of a MySQL statement's JOINs need. MySQL computes a value of a
/// relation that it merges where the value is read, so for a missing row too, and a constant value
/// once for the whole statement. The map gives the port of each published value that is not NULL
/// there by itself (`absent`), and of each one in a FULL JOIN, a column of the same input that is
/// NULL only for a missing row; the set holds the relations without such a column, and one that has
/// none and a value for which Pietto's SQL can fail: a guard above the JOIN could not tell its rows.
/// Such a relation ends in a LIMIT, so MySQL stores it, and the map takes its outputs as stored,
/// as it takes those of the other units that end in the same LIMIT (`unmerged_lets`, the `untold`
/// of `Guards`, `rerun_relations`, `laterals_apart` and `kept`, the last of `mysql_copies`), which
/// the set holds too. The last map is `laterals_apart`.
#[allow(clippy::type_complexity)] // the three maps of a statement
pub(super) fn null_extensions(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
    untold: &HashSet<Unit>,
    kept: &HashSet<Unit>,
) -> (
    HashMap<PlanRef, Arc<StageColumn>>,
    HashSet<Unit>,
    HashMap<Unit, bool>,
) {
    let mut stored = kept_apart(ast, units, merged);
    stored.extend(untold.iter().cloned());
    stored.extend(rerun_relations(ast, units, merged, &stored));
    stored.extend(kept.iter().cloned());
    let apart = laterals_apart(ast, units, merged, &stored);
    stored.extend(limited_units(&apart));
    let (markers, _) = extension_pass(ast, units, merged, &stored);
    (markers, stored, apart)
}

/// The units of `laterals_apart` that end in the LIMIT.
pub fn limited_units(apart: &HashMap<Unit, bool>) -> impl Iterator<Item = Unit> {
    let limited = apart.iter().filter(|(_, limit)| **limit);
    limited.map(|(unit, _)| unit.clone())
}

/// The units that a LIMIT keeps MySQL from merging for their values: `null_extensions`.
fn kept_apart(ast: &Ast, units: &[Unit], merged: &HashSet<Unit>) -> HashSet<Unit> {
    let (_, mut stored) = extension_pass(ast, units, merged, &HashSet::new());
    stored.extend(unmerged_lets(units));
    stored
}

/// What a value of a relation is in a row whose columns are all NULL, as MySQL reads a row that an
/// outer JOIN misses, None where computing it can fail there.
#[derive(Clone, Copy)]
struct Absent {
    null: bool,
    /// Whether Pietto's SQL can fail to compute it for another row.
    raises: bool,
}

/// `Absent` of a value; `values` holds it for the columns that are values themselves.
fn absent(
    ast: &Ast,
    value: &RowValue,
    values: &HashMap<PlanRef, Option<Absent>>,
) -> Option<Absent> {
    let one = |null| Absent {
        null,
        raises: false,
    };
    let operation = match value {
        RowValue::SQLStageReference(read) => {
            return (values.get(&read.column.terminal).copied()).unwrap_or(Some(one(true)));
        }
        // The row around is there, and a value of it can fail.
        RowValue::SQLCapturedReference(read) => {
            return rows::mysql_field_column(&read.column).then_some(one(false));
        }
        RowValue::SQLOperation(operation) if !rows::mysql_subquery(value) => operation,
        RowValue::SQLOperation(_) | RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => {
            return None;
        }
        _ => return Some(one(false)),
    };
    let parts: Vec<Absent> = (operation.operands.iter())
        .map(|operand| absent(ast, operand, values))
        .collect::<Option<_>>()?;
    let operands: Vec<bool> = parts.iter().map(|part| part.null).collect();
    let any = operands.contains(&true);
    let null = match (operation.kind.as_str(), operands.as_slice()) {
        ("sign" | "arithmetic" | "comparison" | "not" | "cast", _) => any,
        ("logical", operands) => !operands.contains(&false),
        ("between", [tested, ..]) => *tested,
        // An `in` of no option is a constant.
        ("membership", [tested, _, ..]) => *tested,
        // MySQL takes a CASE of dates over columns without NULL for one without NULL there.
        ("conditional", [yes, _, no]) => {
            let tag = operation.realization.tag.as_str();
            *yes && *no && matches!(tag, "Int" | "Float" | "Decimal" | "Text" | "Bool")
        }
        ("scalar_call", operands) => match operation.original.callee_name() {
            Some("nullif") => operands.first() == Some(&true),
            Some(name) => {
                any && (_null_propagating_call(name) || matches!(name, "round" | "date_trunc"))
            }
            None => false,
        },
        _ => false,
    };
    let raises = raises_itself(ast, value) || parts.iter().any(|part| part.raises);
    (null || !fails_itself(ast, value)).then_some(Absent { null, raises })
}

/// `null_extensions` with the outputs of the `limited` relations taken as stored.
fn extension_pass(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
    limited: &HashSet<Unit>,
) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    // The columns of merged relations that are values: `absent`.
    let mut values: HashMap<PlanRef, Option<Absent>> = HashMap::new();
    // Each unit after those that it reads; the body of a `let` stands in its reader.
    let levels = units.iter().flat_map(|unit| {
        let body = match unit {
            Unit::Join(join) => lateral_body(join),
            _ => None,
        };
        let body = body.map_or(Vec::new(), inline_chain);
        body.into_iter().chain([unit.clone()])
    });
    for unit in levels.filter(|unit| merged.contains(unit) && !limited.contains(unit)) {
        let passed = |column: &StageColumn, read: &StageColumn| {
            Some((column.terminal.clone(), *values.get(&read.terminal)?))
        };
        let found: Vec<_> = match &unit {
            Unit::Row(body) => (body.columns.iter())
                .filter_map(|column| match column {
                    RowColumn::Carry(c) => passed(&c.column, &c.read),
                    RowColumn::Value(c) => match &c.value {
                        RowValue::SQLStageReference(read) => passed(&c.column, &read.column),
                        value => Some((c.column.terminal.clone(), absent(ast, value, &values))),
                    },
                    _ => None,
                })
                .collect(),
            Unit::Result(body) => (body.columns.iter())
                .filter_map(|column| match column {
                    R::ResultColumn(c) => passed(&c.column, &c.read),
                    R::ResultGroupColumn(_) => None,
                })
                .collect(),
            Unit::Join(join) => (join_sides(join).into_iter())
                .filter(|(_, extended, _)| !extended)
                .flat_map(|(_, _, columns)| columns)
                .filter_map(|c| passed(&c.column, &c.read))
                .collect(),
            Unit::Set(_) | Unit::Values(_) => Vec::new(),
        };
        values.extend(found);
    }
    let (mut markers, mut stored) = (HashMap::new(), HashSet::new());
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        for (input, extended, columns) in join_sides(join) {
            let (computed, columns): (Vec<_>, Vec<_>) = (columns.into_iter())
                .partition(|column| values.contains_key(&column.read.terminal));
            // In the SELECT of a FULL JOIN that keeps a row of this side, MySQL takes `(b * 2) IS
            // NULL` over a column without NULL for a constant, and can compute it before it has read
            // a row: b-strictval/REPORT.md. An IF hides the column, and costs no time there.
            let full = join.kind() == AuthoredJoinKind::Full;
            let state = |column: &&Arc<JoinColumn>| values.get(&column.read.terminal).copied()?;
            let filled: Vec<_> = (computed.iter())
                .filter(|column| full || !state(column).is_some_and(|value| value.null))
                .collect();
            // No filter of a let with a capture counts above its JOIN.
            let raises = lateral_body(join).is_none_or(|_| Arc::ptr_eq(input, &join.inputs.0))
                && (computed.iter()).any(|column| state(column).is_some_and(|value| value.raises));
            if !extended || filled.is_empty() && !raises {
                continue;
            }
            // The ports that are not NULL in a matched row. A FULL JOIN also keeps the other rows.
            let matched = if join.kind() == AuthoredJoinKind::Full {
                HashSet::new()
            } else {
                let kind = AuthoredJoinKind::Inner;
                null_rejected_ports(ast, kind, &join.equalities, join.predicate.as_ref())
            };
            let declared =
                |c: &&&Arc<JoinColumn>| c.read.realization().nullable == BoolOrStr::Bool(false);
            // MySQL reads a column of the ON anyway.
            let marker = (columns.iter())
                .find(|c| matched.contains(&c.r#match.r#ref()))
                .or_else(|| columns.iter().find(declared));
            if let Some(marker) = marker {
                markers.extend((filled.iter()).map(|c| (c.r#match.r#ref(), marker.read.clone())));
            } else if let Producer::Unit(unit) = &input.producer {
                stored.insert(unit.clone());
            }
        }
    }
    (markers, stored)
}

/// The existence and membership tests that MySQL would make semijoins or antijoins, each with
/// whether it is a semijoin: each conjunct of a condition, once its NOTs are pushed in. Inside an
/// outer JOIN, MySQL 8.4 loses the other conditions of a semijoin, repeats the rows that match
/// more than once, or applies to the JOIN an equality that it takes from an antijoin.
pub(super) fn semijoins(
    ast: &Ast,
    condition: &RowValue,
    negated: bool,
) -> Vec<(Arc<SQLBlockRead>, bool)> {
    match condition {
        RowValue::SQLBlockRead(read)
            if matches!(read.kind.as_str(), "exists" | "in" | "not_in") =>
        {
            vec![(read.clone(), negated == (read.kind == "not_in"))]
        }
        RowValue::SQLOperation(operation)
            if operation.kind == "not"
                || operation.kind == "logical"
                    && operation.original.operator(ast)
                        == Some(if negated { "or" } else { "and" }) =>
        {
            let negated = negated != (operation.kind == "not");
            (operation.operands.iter())
                .flat_map(|operand| semijoins(ast, operand, negated))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whether a test reads no column of the row that it tests: its value, predicate and producer
/// read only its own relation and the relations of the tests inside it.
pub(super) fn uncorrelated(read: &SQLBlockRead) -> bool {
    let values = read.operands.iter().chain(&read.predicate);
    !captures(&read.target.producer) && reads_only(&read.target.symbol, values)
}

/// Whether a test reads a capturing let whose rows MySQL stores for each tested row. In a semijoin
/// or an antijoin, MySQL 8.4.12 drops the stored rows when it reads the next row of the tested
/// table. A hash join that has left memory reads those rows back from its files without that step,
/// and each is then tested by the rows of another: b-k4/live.
fn stored_each_row(read: &SQLBlockRead) -> bool {
    let producer = &read.target.producer;
    captures(producer)
        && matches!(producer, Producer::Unit(unit)
            if (inline_chain(unit).iter()).any(|level| mysql_stored(level, false).is_some()))
}

/// Whether these values read no row but that of `own` and those of the tests inside them.
pub(super) fn reads_only<'a>(
    own: &Arc<SQLSymbol>,
    values: impl Iterator<Item = &'a RowValue>,
) -> bool {
    let nodes: Vec<RowValue> = values.flat_map(rows::value_nodes).collect();
    let tests: Vec<&SQLBlockRead> = (nodes.iter())
        .filter_map(|node| match node {
            RowValue::SQLBlockRead(test) => Some(&**test),
            _ => None,
        })
        .collect();
    let read = |scope: &Arc<SQLSymbol>| {
        Arc::ptr_eq(scope, own)
            || (tests.iter()).any(|test| Arc::ptr_eq(scope, &test.target.symbol))
    };
    tests.iter().all(|test| !captures(&test.target.producer))
        && nodes.iter().all(|node| match node {
            RowValue::SQLStageReference(reference) => reference.scope.as_ref().is_some_and(read),
            RowValue::SQLCapturedReference(_) => false,
            _ => true,
        })
}

/// Whether a producer is a capturing let whose body reads a field of the row it captures.
pub(super) fn captures(producer: &Producer) -> bool {
    matches!(producer, Producer::Unit(unit) if inline_body(unit)
        && (spliced_value_nodes(&inline_values(unit)).iter())
            .any(|node| matches!(node, RowValue::SQLCapturedReference(_))))
}

impl _Writer<'_> {
    /// The name of a column that an output of `unit` passes on, or of the column that takes its
    /// place where a guard has the output as MySQL alone computes it.
    pub(super) fn passed(
        &mut self,
        unit: &Unit,
        position: usize,
        read: &StageColumn,
        role: &'static str,
    ) -> Raises<()> {
        let bare = (self.guards.bare_outputs.get(&(unit.clone(), position)))
            .filter(|_| self.bare)
            .cloned();
        let name = bare.as_ref().unwrap_or(&read.name);
        self.identifier(name, role, &Subject::from(&read.terminal))
    }
}
