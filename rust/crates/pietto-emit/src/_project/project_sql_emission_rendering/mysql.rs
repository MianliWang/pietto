//! MySQL relation forms: merges, NULL-extension markers, stored relations read twice, copies, semijoins.

use super::*;
use crate::_project::project_sql_emission_ast::{Lost, OrCompiled};

use pietto_plan::_project::project_sql_plan::{CompiledSQLSource, ProjectSQLSourceBinding};
use pietto_semantic::semantic::join_rows::_null_propagating_call;
use pietto_sql::sql::mysql_lookups::Declared;

use crate::_project::project_sql_emission_contract::{BoundField, BoundSource};
use crate::_project::project_sql_emission_first::readers;
use crate::_project::project_sql_emission_guards::{fails_itself, known_number, raises_itself};

pub(super) fn told_column(
    w: &mut _Writer<'_>,
    alias: &str,
    name: &str,
    subject: &Subject,
) -> Raises<()> {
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
        for (position, (symbol, telling)) in missing.iter().enumerate() {
            let open = if position == 0 { "(" } else { " IS NULL AND " };
            let (name, of) = match telling {
                Telling::Column(column) => (&*column.name, Subject::from(&column.terminal)),
                Telling::Row(..) => (ROW, subject.clone()),
            };
            w.syntax(open, "kept_missing", subject)?;
            w.identifier(&symbol.name, "kept_scope", &of)?;
            w.syntax(".", "kept_qualifier", subject)?;
            w.identifier(name, "kept_missing_column", &of)?;
        }
        if !missing.is_empty() {
            w.syntax(" IS NULL OR ", "kept_missing", subject)?;
        }
        match test {
            Test::Kept(symbol, _, place, _) => {
                told_column(w, &symbol.name, &kept_name(*place), subject)?;
            }
            Test::Condition(value, _) => {
                guard_test(w, value, alias)?;
            }
        }
        if !missing.is_empty() {
            w.syntax(")", "kept_missing", subject)?;
        }
        if !after.is_empty() {
            let role = if is_true(after) {
                "kept_true"
            } else {
                "kept_and"
            };
            w.syntax(after, role, subject)?;
        }
    }
    Ok(())
}

/// A value, for the rows that take one of the branches that read it (`branch_outputs`). A test that is
/// NULL takes the second branch, as in the conditional itself.
pub(super) fn branched(
    w: &mut _Writer<'_>,
    unit: &Unit,
    position: usize,
    alias: &str,
    subject: &Subject,
    value: impl Fn(&mut _Writer<'_>) -> Raises<()>,
) -> Raises<()> {
    let reads = w.branches.get(&(unit.clone(), position)).cloned();
    let Some(reads) = reads.filter(|_| !w.bare && !w.asking) else {
        return value(w);
    };
    let [branches] = &reads[..] else {
        w.syntax("CASE WHEN ", "branch_open", subject)?;
        for (at, branches) in reads.iter().enumerate() {
            if at > 0 {
                w.syntax(" OR ", "branch_or", subject)?;
            }
            branch_of(w, branches, alias, subject, |w| {
                w.syntax("TRUE", "branch_true", subject)
            })?;
        }
        w.syntax(" THEN ", "branch_then", subject)?;
        value(w)?;
        return w.syntax(" END", "branch_close", subject);
    };
    branch_of(w, branches, alias, subject, value)
}

fn guard_test(w: &mut _Writer<'_>, test: &RowValue, alias: &str) -> Raises<()> {
    let around = (w.asking, w.testing, w.repeating);
    (w.asking, w.testing, w.repeating) = (true, false, false);
    let result = w.scalar(test, alias);
    (w.asking, w.testing, w.repeating) = around;
    result
}

/// What `write` writes where a row takes each of the `branches`.
fn branch_of(
    w: &mut _Writer<'_>,
    branches: &Branches,
    alias: &str,
    subject: &Subject,
    write: impl Fn(&mut _Writer<'_>) -> Raises<()>,
) -> Raises<()> {
    for (test, taken) in branches {
        w.syntax("CASE WHEN ", "branch_open", subject)?;
        guard_test(w, test, alias)?;
        let text = if *taken { " THEN " } else { " THEN NULL ELSE " };
        w.syntax(text, "branch_then", subject)?;
    }
    write(w)?;
    for _ in branches {
        w.syntax(" END", "branch_close", subject)?;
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

/// The columns of a set for the guards of its readers, as an operand gives them or, with None, as the
/// table does that holds the rows of all.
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
        let (tests, all, role) = match &told {
            Told::Kept(_, tests) => (&tests[..], "TRUE", "kept_all"),
            Told::Row => (&[][..], ROW_VALUE, "kept_row"),
            Told::Bare(_) => continue,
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
            None => w.syntax(all, role, &subject)?,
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

/// The columns by which `kept_keys` groups the rows of `unit`.
pub(super) fn kept_places(w: &_Writer<'_>, unit: Option<&Unit>) -> Vec<usize> {
    let told = unit.and_then(|unit| w.guards.told.get(unit));
    let tests = told.into_iter().flatten().flat_map(|told| match told {
        Told::Kept(_, tests) => &tests[..],
        Told::Bare(_) | Told::Row => &[],
    });
    tests
        .filter_map(|(test, _)| match test {
            Test::Kept(_, _, place, _) => Some(*place),
            Test::Condition(..) => None,
        })
        .collect()
}

/// What the CTE that the groups or the windows of a unit read tells for each `kept` of the unit, as
/// their last keys: the unit has no condition of its own.
pub(super) fn kept_keys(
    w: &mut _Writer<'_>,
    unit: &Unit,
    alias: &str,
    subject: &Subject,
) -> Raises<()> {
    for place in kept_places(w, Some(unit)) {
        w.syntax(", ", "kept_key", subject)?;
        told_column(w, alias, &kept_name(place), subject)?;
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
            Told::Row => w.syntax(ROW_VALUE, "kept_row", &subject)?,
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
pub fn nullable_units(units: &[Unit]) -> HashSet<Unit> {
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

/// The units whose SELECT MySQL runs over one relation, once it has merged each unit that it can
/// into its readers. The operands of a set run apart, and so does the relation of a scalar read,
/// but for a capturing let; any other subquery counts as a JOIN.
pub fn alone_units(units: &[Unit]) -> HashSet<Unit> {
    let (mut joined, mut pending) = (HashSet::new(), Vec::new());
    for unit in units {
        let mut beside = matches!(unit, Unit::Join(_));
        for root in row_value_roots(std::slice::from_ref(unit)) {
            let ValueRoot::Value(value) = root else {
                continue;
            };
            for node in rows::value_nodes(&value) {
                let RowValue::SQLBlockRead(read) = node else {
                    continue;
                };
                let producer = &read.target.producer;
                if read.kind != "scalar"
                    || matches!(producer, Producer::Unit(unit) if inline_body(unit))
                {
                    beside = true;
                    pending.push(producer.clone());
                }
            }
        }
        let inputs = read_inputs(unit);
        let merges = |input: &Producer| matches!(input, Producer::Unit(input) if joined.contains(input) && merged_inputs(input).is_some());
        if beside || inputs.iter().any(merges) {
            joined.insert(unit.clone());
            pending.extend(inputs);
        }
    }
    while let Some(producer) = pending.pop() {
        let Producer::Unit(unit) = producer else {
            continue;
        };
        // MySQL runs a capturing let for each row that captures, past the let's own LIMIT.
        let inputs = if inline_body(&unit) {
            Some(read_inputs(&unit))
        } else {
            merged_inputs(&unit)
        };
        if let Some(inputs) = inputs
            && joined.insert(unit)
        {
            pending.extend(inputs);
        }
    }
    let alone = units.iter().filter(|unit| !joined.contains(*unit));
    alone.cloned().collect()
}

/// The relations of a statement that MySQL reads fast only while it stores them, for a key that it
/// builds itself or for their few rows. Once it has merged one, it searches the tables again for
/// each row of another relation where no index serves, or joins them as a product. Those with a
/// JOIN or a test of their own are so beside any other relation. One of a table alone is so where
/// more than equal columns join it, where it is a part of what an outer JOIN can miss, and where a
/// test or a let that captures reads it, unless once or by a declared key.
pub fn searched_units(ast: &Ast, units: &[Unit]) -> HashSet<Unit> {
    // The units that MySQL merges, each with whether it has more than one table, and the places
    // where one is read, each with whether one table alone is searched there too.
    let (mut several, mut pending): (HashMap<Unit, bool>, _) = (HashMap::new(), Vec::new());
    for unit in units {
        let inputs = read_inputs(unit);
        let joined = |input: &Producer| match input {
            Producer::Unit(input) => several.get(input) == Some(&true),
            _ => false,
        };
        let before = pending.len();
        for root in row_value_roots(std::slice::from_ref(unit)) {
            let ValueRoot::Value(value) = root else {
                continue;
            };
            for node in spliced_value_nodes(&[value]) {
                if let RowValue::SQLBlockRead(read) = &node {
                    let target = &read.target;
                    let once = !captures(&target.producer)
                        && reads_only(&target.symbol, read.predicate.iter())
                        || by_key(ast, read, &HashSet::new());
                    pending.push((target.producer.clone(), !once));
                }
            }
        }
        if let Unit::Join(join) = unit {
            let ranged = join.predicate.as_ref().is_some_and(|on| ranges(ast, on));
            for (input, extended, _) in join_sides(join) {
                let tested = join.membership.is_some() && Arc::ptr_eq(input, &join.inputs.1);
                let input = &input.producer;
                let one = ranged || (extended || tested) && joined(input) || captures(input);
                pending.push((input.clone(), one));
            }
        }
        let below = inputs.iter().any(joined);
        if let Unit::Row(body) = unit
            && let Some(test) = body.predicate.as_ref().map(|test| &test.value)
        {
            let ranged = below && ranges(ast, test);
            // Also in an `or`: MySQL asks a test for the rows before the relation's own test drops any.
            let asks = |node: &RowValue| matches!(node, RowValue::SQLBlockRead(read) if !uncorrelated(read));
            if ranged || rows::value_nodes(test).iter().any(asks) {
                pending.extend(inputs.iter().map(|input| (input.clone(), ranged)));
            }
        }
        // What reads a relation that MySQL stores anyway finds its rows by a key.
        let table = |input: &Producer| match input {
            Producer::Unit(input) => several.contains_key(input),
            _ => true,
        };
        let own = pending.len() > before;
        if merged_inputs(unit).is_some() && (own || inputs.is_empty() || inputs.iter().any(table)) {
            several.insert(unit.clone(), own || below);
        }
    }
    let (mut found, mut seen) = (HashSet::new(), HashSet::new());
    while let Some((producer, one)) = pending.pop() {
        let Producer::Unit(unit) = producer else {
            continue;
        };
        let inputs = if inline_body(&unit) {
            Some(read_inputs(&unit))
        } else {
            merged_inputs(&unit)
        };
        if let Some(inputs) = inputs
            && seen.insert((unit.clone(), one))
        {
            pending.extend(inputs.into_iter().map(|input| (input, one)));
            if several.get(&unit).is_some_and(|several| one || *several) {
                found.insert(unit);
            }
        }
    }
    found
}

/// Whether a condition compares two columns by anything but `==`. MySQL can then look for the range
/// anew for each row, by an index of the one table, where the JOIN has no index for its equality.
fn ranges(ast: &Ast, condition: &RowValue) -> bool {
    let reads = |value: &&RowValue| {
        (rows::value_nodes(value).iter()).any(|n| matches!(n, RowValue::SQLStageReference(_)))
    };
    (rows::value_nodes(condition).iter()).any(|node| {
        matches!(node, RowValue::SQLOperation(test) if test.kind == "comparison"
            && test.original.operator(ast) != Some("==")
            && test.operands.iter().filter(reads).count() > 1)
    })
}

/// The inputs of a unit that MySQL may merge into its reader, None for one that it never merges:
/// a UNION ALL, grouping, window, DISTINCT, LIMIT or HAVING.
pub(in crate::_project) fn merged_inputs(unit: &Unit) -> Option<Vec<Producer>> {
    let merges = match unit {
        Unit::Row(body) => {
            body.aggregation.is_none() && body.window.is_none() && body.apart.is_none()
        }
        Unit::Result(body) => body.distinct.is_none() && body.limit.is_none(),
        Unit::Join(join) => join.kind() != AuthoredJoinKind::Full,
        _ => false,
    };
    let mut inputs = merges.then(|| read_inputs(unit))?;
    // The right input of a semi JOIN stands in its subquery.
    if matches!(unit, Unit::Join(join) if join.membership.is_some()) {
        inputs.truncate(1);
    }
    Some(inputs)
}

/// What the one SELECT of a unit reads, but for tables; a set has a SELECT for each operand.
pub(in crate::_project) fn read_inputs(unit: &Unit) -> Vec<Producer> {
    match unit {
        Unit::Row(body) => {
            // Each rollup of grouping sets reads the input.
            let sets = body
                .aggregation
                .as_ref()
                .filter(|stage| !stage.sets.is_empty());
            let reads = sets.map_or(1, |stage| stage.selects().len());
            let read = scanned(body).map(Producer::Unit).into_iter();
            read.flat_map(|unit| std::iter::repeat_n(unit, reads))
                .collect()
        }
        Unit::Result(body) => vec![Producer::Unit(Unit::Row(body.scan.body.clone()))],
        Unit::Join(join) => {
            let (left, right) = &join.inputs;
            vec![left.producer.clone(), right.producer.clone()]
        }
        _ => Vec::new(),
    }
}

/// Whether a MySQL statement nests more SELECTs than MySQL takes in each of its forms, as each unit
/// is one around those whose rows it reads. To write so deep a statement takes seconds.
pub fn nests_too_deep(units: &[Unit]) -> bool {
    let mut nesting: HashMap<&Unit, usize> = HashMap::new();
    for unit in units {
        let inputs = match unit {
            Unit::Set(set) => (set.operands.iter())
                .map(|operand| operand.producer.clone())
                .collect(),
            _ => read_inputs(unit),
        };
        let inside = inputs.iter().filter_map(|input| match input {
            Producer::Unit(input) => nesting.get(input).copied(),
            _ => None,
        });
        nesting.insert(unit, 1 + inside.max().unwrap_or(0));
    }
    (units.last().and_then(|unit| nesting.get(unit))).is_some_and(|most| *most > MAX_NESTING)
}

/// What a stage lost that ends in `HAVING TRUE` or a LIMIT for it.
fn lost(unit: &Unit) -> Option<Lost> {
    match unit {
        Unit::Row(body) => body.apart,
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
        Scan::Input(input) => match &input.producer {
            Producer::Unit(unit) => Some(unit.clone()),
            _ => None,
        },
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
// server fault: hash-join-run-again
pub fn misruns([outer, joins, anti]: Joins) -> bool {
    outer > 0 && joins > 1 || anti > 0 && joins > 0
}

/// The JOINs that a test adds whose SQL holds the JOINs `inside`: those of a semijoin's SQL stand
/// beside its reader's, but an antijoin's SQL is its build input. A test whose own SQL holds an
/// antijoin counts too: MySQL joins it unless it makes that antijoin, which it does not of a
/// `not any` that reads no tested row or of a `not in` over a None (b-cx/REPORT-r2.md).
pub fn test_joins(inside: Joins, semijoin: bool) -> Joins {
    if semijoin {
        both(joined(true), inside)
    } else if misruns(both(BUILT, inside)) {
        both(joined(false), BUILT)
    } else {
        joined(false)
    }
}

/// Counts the `Joins` of a statement's units in the order of their definitions.
struct JoinCount<'a> {
    ast: &'a Ast,
    nullable: &'a HashSet<Unit>,
    /// The units that end in a LIMIT, whose JOINs run apart from their readers'.
    stored: &'a HashSet<Unit>,
    /// The asof JOINs that keep the latest-row test, a test of their condition. The window of
    /// another one is a table of its own, joined as any other.
    tested: &'a HashSet<Unit>,
    counted: HashMap<Unit, Joins>,
}

impl JoinCount<'_> {
    fn unit(&self, unit: &Unit) -> Joins {
        if let Some(joins) = self.counted.get(unit) {
            return *joins;
        }
        // A relation with a subquery output counts as merged: MySQL merges it where the output
        // reads no column of the row, or only constants. So does one that lost such an output: MySQL
        // stores it, but would search it for each row of another without the LIMIT of its readers.
        let inputs = merged_inputs(unit)
            .or_else(|| (lost(unit) == Some(Lost::Subquery)).then(|| read_inputs(unit)));
        let inputs = inputs.filter(|_| !self.stored.contains(unit));
        let Some(inputs) = inputs else {
            return NO_JOINS;
        };
        let read = (inputs.iter()).fold(NO_JOINS, |joins, input| both(joins, self.producer(input)));
        // Inside an outer JOIN each test compares with 0, so MySQL makes no JOIN of it.
        let bare = !self.nullable.contains(unit);
        let own = match unit {
            Unit::Join(join) if join.membership.is_none() => {
                use AuthoredJoinKind::{Left, Right};
                let window = join.latest.is_some() && !self.tested.contains(unit);
                if matches!(join.kind(), Left | Right) {
                    OUTER_JOIN
                } else {
                    let on = join.predicate.as_ref().filter(|_| bare && !window);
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
pub(in crate::_project) type Tests = Vec<(Arc<SQLBlockRead>, bool)>;

/// The JOIN that MySQL makes of a test.
fn joined(semijoin: bool) -> Joins {
    if semijoin { [0, 1, 0] } else { [0, 0, 1] }
}

/// What SQL that is the build input of an antijoin runs beside: the antijoin.
const BUILT: Joins = [0, 1, 0];

/// Where a condition outside an outer JOIN stands: in an ON or a WHERE that MySQL runs once, in a
/// test (its own condition), or in the ON of a semi or anti JOIN or the WHERE of a let that
/// captures a row, which MySQL may run once per outer row as it may a test.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::_project) enum Place {
    Once,
    Test,
    Rerun,
}

/// The place of the WHERE of a row body: the body of a let that captures a row has no name.
pub(in crate::_project) fn where_place(body: &RowBody) -> Place {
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
// server fault: test-lost-beside-a-rowless-one
pub(in crate::_project) fn split_tests(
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

/// The JOINs that MySQL makes of a query's tests, those of the tests inside its semijoins too.
fn joined_tests(ast: &Ast, tests: &Tests) -> Joins {
    (tests.iter()).fold(NO_JOINS, |joins, (test, semijoin)| {
        let (_, inside) = split_tests(ast, test.predicate.as_ref(), Place::Test);
        let inside = if *semijoin {
            joined_tests(ast, &inside)
        } else {
            NO_JOINS
        };
        both(both(joins, joined(*semijoin)), inside)
    })
}

/// Whether a test compares each field of a declared key of the table that its relation's rows are
/// from with a value of other rows, and MySQL finds the row of that table by an index
/// (`rows::indexed_equality`), not in rows that it `stores`.
fn by_key(ast: &Ast, test: &SQLBlockRead, stored: &HashSet<Unit>) -> bool {
    let read = |value: &RowValue| match value {
        RowValue::SQLStageReference(read)
            if (read.scope.as_ref())
                .is_some_and(|scope| Arc::ptr_eq(scope, &test.target.symbol)) =>
        {
            Some(read.column.clone())
        }
        _ => None,
    };
    let realized = |value: &RowValue| rows::realization_of(ast, value, "mysql");
    let mut compared = Vec::new();
    let mut pending: Vec<&RowValue> = test.predicate.iter().collect();
    while let Some(value) = pending.pop() {
        let RowValue::SQLOperation(item) = value else {
            continue;
        };
        match (item.original.operator(ast), item.operands.as_slice()) {
            (Some("and"), operands) => pending.extend(operands),
            (Some("=="), [one, other]) => {
                let casts = rows::equality_operands(ast, "mysql", item);
                for (at, (field, value)) in [(one, other), (other, one)].into_iter().enumerate() {
                    let cast =
                        casts[at].is_some() || rows::test_cast(ast, "mysql", item, at).is_some();
                    if !(rows::value_nodes(value).iter()).any(|node| read(node).is_some())
                        && rows::indexed_equality(&realized(field), &realized(value), cast)
                    {
                        compared.extend(read(field));
                    }
                }
            }
            _ => {}
        }
    }
    let mut producer = test.target.producer.clone();
    // An `in` compares the column at a position.
    if let (Producer::Unit(Unit::Row(body)), Some(position)) = (&producer, test.column) {
        let column = usize::try_from(position).ok();
        let column = match column.and_then(|at| body.columns.get(at)) {
            Some(RowColumn::Carry(column)) => Some(column.read.clone()),
            Some(RowColumn::Value(column)) => match &column.value {
                RowValue::SQLStageReference(read) => Some(read.column.clone()),
                _ => None,
            },
            _ => None,
        };
        compared.extend(column.filter(|_| member_indexed(ast, test)));
    }
    let (source, bound) = loop {
        let Producer::Unit(unit) = &producer else {
            break match (&test.target.source, producer) {
                (Some(source), Producer::Source(bound)) => (source.clone(), bound),
                _ => return false,
            };
        };
        // The rows of a JOIN are those of two tables, and those that MySQL stores have no index.
        let inputs =
            merged_inputs(unit).filter(|_| !matches!(unit, Unit::Join(_)) && !stores(unit, stored));
        let Some(inputs) = inputs else {
            return false;
        };
        if let Unit::Row(body) = unit
            && let Scan::Source(scan) = &body.scan
        {
            break (scan.source.clone(), scan.realization.clone());
        }
        let Some(below @ Producer::Unit(_)) = inputs.into_iter().next() else {
            return false;
        };
        producer = below;
    };
    let compared: Vec<_> = compared.into_iter().map(|column| (column, 1)).collect();
    keyed_rows(&source, &bound, &compared).is_some()
}

/// The rows of a table that these columns pick at most by a declared key, each with the number of its
/// values.
fn keyed_rows(
    source: &OrCompiled<ProjectSQLSourceBinding, CompiledSQLSource>,
    bound: &BoundSource,
    columns: &[(Arc<StageColumn>, usize)],
) -> Option<usize> {
    let keys = match source {
        OrCompiled::Project(source) => &source.source.active_properties.relational.keys,
        OrCompiled::Compiled(source) => &source.source.properties.relational.keys,
    };
    let values = |position: i64| {
        let of_table = |column: &StageColumn| {
            (column.field.as_ref()).is_some_and(|field| {
                field.ordinal == position
                    && (bound.fields.iter()).any(|known| Arc::ptr_eq(known, field))
            })
        };
        let own = columns.iter().filter(|(column, _)| of_table(column));
        own.map(|(_, values)| *values).min()
    };
    (keys.iter())
        .filter_map(|key| {
            (key.determinants.iter()).try_fold(1_usize, |rows, class| {
                let members = class.members.iter();
                let fewest = members.filter_map(|m| values(m.field_position)).min()?;
                Some(rows.saturating_mul(fewest))
            })
        })
        .min()
}

/// Whether MySQL stores the rows of a unit, as it ends in the LIMIT (`stored`) or for what it holds,
/// or may have to for a second read, as its WHERE picks among tied rows. `mysql_copies` tells which
/// have one, but a reader that ends in the LIMIT for this leaves the unit a single read.
fn stores(unit: &Unit, stored: &HashSet<Unit>) -> bool {
    if mysql_stored(unit, stored.contains(unit)).is_some() {
        return true;
    }
    let Unit::Row(body) = unit else {
        return false;
    };
    let picks = |unit: &Unit| {
        matches!(unit, Unit::Result(body)
            if body.limit.is_some() && !settled_limit(body))
    };
    let condition = body.predicate.as_ref().map(|item| item.value.clone());
    let nodes = spliced_value_nodes(condition.as_slice());
    nodes.iter().any(|node| {
        matches!(node, RowValue::SQLBlockRead(read)
            if matches!(&read.target.producer, Producer::Unit(body)
                if inline_body(body) && inline_chain(body).iter().any(picks)))
    })
}

/// What stands around the relation `unit` of one of `member_sets`. Where MySQL could lose a value of the
/// DISTINCT it reads the rows of each group to count them.
pub(in crate::_project) fn member_set(ast: &Ast, unit: &Unit) -> [&'static str; 2] {
    match unit {
        Unit::Row(body) if misread_rows(ast, "mysql", &body.scan, body.predicate.as_deref()) => {
            ["(SELECT * FROM ", " GROUP BY 1 HAVING COUNT(*) > 0)"]
        }
        _ => ["(SELECT DISTINCT * FROM ", ")"],
    }
}

/// Under `materialization=off` MySQL can rescan the whole relation of a NOT IN,
/// or of an IN outside a required conjunct, for each outer row. Give that read
/// a DISTINCT table of just its own column. Membership needs to know whether
/// there is a match, any NULL, or no row at all. None depends on multiplicity.
/// Never change the producer or another read of it, including a guarded R1.
///
/// MySQL builds the whole table however few rows ask. So a read for the `few_rows`
/// of the query keeps its relation, and so does one that an index answers
/// (`integer_members`). Both go by what the program declares, for the time alone.
pub(in crate::_project) fn member_sets(
    ast: &Ast,
    request: WriterRequest<'_>,
    units: &[Unit],
    limited: &HashSet<Unit>,
    stored: &HashSet<Unit>,
    compared: &mut Vec<Arc<SQLBlockRead>>,
) -> HashSet<Arc<SQLBlockRead>> {
    let mut sets = HashSet::new();
    let premises = match request {
        WriterRequest::Project(r) => &r.premises,
        WriterRequest::Compiled(r) => &r.premises,
    };
    // A caller may have budgeted exactly the previous statement or artifact.
    if premises.iter().any(|p| p.key == "resource_limits") {
        return sets;
    }
    let declared = lookups::declared(request, units);
    let few = few_rows(ast, units, limited);
    let mut selects = units.len();
    for unit in units {
        // Keep failures in their original order. Only plain scans and filters
        // participate. No joins, grouping, captures, windows or row selection.
        let Unit::Row(body) = unit else {
            return HashSet::new();
        };
        if inline_body(unit)
            || body.apart.is_some()
            || body.window.is_some()
            || body.aggregation.is_some()
            || !body.laterals.is_empty()
        {
            return HashSet::new();
        }
        let mut required = HashMap::new();
        let mut alternatives = Vec::new();
        if let Some(test) = &body.predicate {
            required.extend(semijoins(ast, &test.value, false));
            alternatives.extend(asked_for_true(&test.value));
        }
        // The reads inside another test, which can have many rows of its own.
        let mut inner = HashSet::new();
        for value in inline_values(unit).iter().flat_map(rows::value_nodes) {
            if fails_itself(ast, &value)
                || matches!(
                    value,
                    RowValue::SQLCapturedReference(_) | RowValue::SQLListOperation(_)
                )
            {
                return HashSet::new();
            }
            let RowValue::SQLBlockRead(read) = value else {
                continue;
            };
            selects += 1;
            if read.kind == "scalar"
                || matches!(request, WriterRequest::Project(r) if read.guarded(r))
                || matches!(&read.target.producer, Producer::Unit(target) if inline_body(target))
            {
                return HashSet::new();
            }
            // Nodes are visited before their predicates, so each nested test
            // also knows which of its inputs MySQL can join directly.
            if let Some(test) = &read.predicate {
                required.extend(semijoins(ast, test, false));
                alternatives.extend(asked_for_true(test));
                inner.extend(
                    rows::value_nodes(test)
                        .into_iter()
                        .filter_map(|node| match node {
                            RowValue::SQLBlockRead(read) => Some(read),
                            _ => None,
                        }),
                );
            }
            if required.get(&read) != Some(&true)
                && (inner.contains(&read) || !few.contains(unit))
                && matches!(&read.target.producer, Producer::Unit(target) if !limited.contains(target))
                && integer_members(
                    ast,
                    &read,
                    required.contains_key(&read),
                    alternatives.contains(&read),
                    &declared,
                )
            {
                sets.insert(read);
            }
        }
    }
    // In these plain statements each row unit, subquery and proposed set
    // adds one SELECT. Allow even the path that nests all of them.
    if selects + sets.len() > MAX_NESTING {
        return HashSet::new();
    }
    if !sets.is_empty()
        && let Some(test) = nested_lookup(ast, units, stored, &sets)
    {
        compared.push(test);
    }
    sets
}

/// Each `in` that `and` and `or` alone join to a condition: MySQL takes unknown for false there.
fn asked_for_true(condition: &RowValue) -> Vec<Arc<SQLBlockRead>> {
    match condition {
        RowValue::SQLBlockRead(read) if read.kind == "in" => vec![read.clone()],
        RowValue::SQLOperation(operation) if operation.kind == "logical" => {
            (operation.operands.iter())
                .flat_map(asked_for_true)
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The rows at most for which MySQL reads the relation of a membership again before it could build a
/// set of its values: over 20,000 to 1,000,000 rows without an index the two took as long for 5 to 50.
const FEW_ROWS: usize = 10;

/// The units that the query itself reads, one below the other, where `==` or `in` holds a declared
/// key of their table to few values, and else none: MySQL merges them and tests these rows alone. None
/// of them has another reader, such as a test, for which MySQL can compute each row of it.
fn few_rows(ast: &Ast, units: &[Unit], limited: &HashSet<Unit>) -> HashSet<Unit> {
    let times = readers(units);
    let merged = |unit: &Unit| !limited.contains(unit) && times.get(unit).is_none_or(|n| *n < 2);
    let (mut chain, mut held) = (HashSet::new(), Vec::new());
    let mut next = units.last().cloned();
    while let Some(unit) = next.filter(merged) {
        let Unit::Row(body) = &unit else {
            break;
        };
        chain.insert(unit.clone());
        let condition = body.predicate.as_ref().map(|test| &test.value);
        for test in condition.map_or(Vec::new(), |test| lookups::conjuncts(ast, test)) {
            let RowValue::SQLOperation(test) = test else {
                continue;
            };
            let (read, values) = match (test.original.operator(ast), test.operands.as_slice()) {
                (
                    Some("=="),
                    [RowValue::SQLStageReference(read), value]
                    | [value, RowValue::SQLStageReference(read)],
                ) => (read, std::slice::from_ref(value)),
                (_, [RowValue::SQLStageReference(read), values @ ..])
                    if test.kind == "membership" && !test.original.negated(ast) =>
                {
                    (read, values)
                }
                _ => continue,
            };
            if !values.iter().any(rows::_reads_row) {
                held.push((read.column.clone(), values.len()));
            }
        }
        if let Scan::Source(scan) = &body.scan
            && keyed_rows(&scan.source, &scan.realization, &held)
                .is_some_and(|rows| rows <= FEW_ROWS)
        {
            return chain;
        }
        next = scanned(body);
    }
    HashSet::new()
}

/// A source test `any(z.k == t.b and any(c.id == z.a for c in h) for z in u)`.
/// Its inner test looks up a stored, filtered relation. Merging the two tests
/// can scan all of u for each t. Comparing the inner EXISTS with zero leaves
/// its truth value intact and lets MySQL hash the outer equality instead.
fn nested_lookup(
    ast: &Ast,
    units: &[Unit],
    stored: &HashSet<Unit>,
    sets: &HashSet<Arc<SQLBlockRead>>,
) -> Option<Arc<SQLBlockRead>> {
    let predicate = |unit: &Unit| {
        let mut unit = unit.clone();
        while let Unit::Row(body) = unit {
            if let Some(filter) = &body.predicate {
                return Some(filter.value.clone());
            }
            unit = scanned(&body)?;
        }
        None
    };
    let RowValue::SQLBlockRead(outer) = predicate(units.last()?)? else {
        return None;
    };
    let RowValue::SQLOperation(both) = outer.predicate.as_ref()? else {
        return None;
    };
    // Recognize either spelling without reordering the authored operands.
    let ([key, RowValue::SQLBlockRead(inner)] | [RowValue::SQLBlockRead(inner), key]) =
        both.operands.as_slice()
    else {
        return None;
    };
    let Producer::Unit(target) = &inner.target.producer else {
        return None;
    };
    let equality = |value: &RowValue, own: &Arc<SQLSymbol>, parent: Option<&Arc<SQLSymbol>>| {
        let RowValue::SQLOperation(test) = value else {
            return false;
        };
        let [
            RowValue::SQLStageReference(left),
            RowValue::SQLStageReference(right),
        ] = test.operands.as_slice()
        else {
            return false;
        };
        let scopes = (left.scope.as_ref(), right.scope.as_ref());
        test.original.operator(ast) == Some("==")
            && left.realization.tag == "Int"
            && right.realization.tag == "Int"
            && (scopes == (Some(own), parent) || scopes == (parent, Some(own)))
    };
    if outer.kind != "exists"
        || outer.target.source.is_none()
        || inner.kind != "exists"
        || !stored.contains(target)
        || both.original.operator(ast) != Some("and")
        || !equality(key, &outer.target.symbol, None)
        || !equality(
            inner.predicate.as_ref()?,
            &inner.target.symbol,
            Some(&outer.target.symbol),
        )
    {
        return None;
    }
    matches!(predicate(target)?, RowValue::SQLBlockRead(read) if sets.contains(&read))
        .then(|| inner.clone())
}

/// A single named Int field, optionally behind a filter of its source.
/// A set over a computed column or a capturing let could force an earlier error.
fn integer_members(
    ast: &Ast,
    read: &SQLBlockRead,
    required: bool,
    alternative: bool,
    declared: &Declared<lookups::Table>,
) -> bool {
    let (Producer::Unit(Unit::Row(body)), [RowValue::SQLStageReference(left)]) =
        (&read.target.producer, read.operands.as_slice())
    else {
        return false;
    };
    let Some((_, right)) = rows::block_read_column(&read.target) else {
        return false;
    };
    let never_null = right.nullable == BoolOrStr::Bool(false);
    let ([RowColumn::Value(column)], [_]) = (body.columns.as_slice(), body.cte_columns.as_slice())
    else {
        return false;
    };
    let RowValue::SQLStageReference(member) = &column.value else {
        return false;
    };
    // Two never-null columns in a required NOT IN already allow an antijoin.
    if !matches!(read.kind.as_str(), "in" | "not_in")
        || left.realization.tag != "Int"
        || right.tag != "Int"
        || required && never_null && left.realization.nullable == BoolOrStr::Bool(false)
    {
        return false;
    }
    let source = match &body.scan {
        Scan::Source(_) => body,
        Scan::Stage(input) if body.predicate.is_none() => &input.body,
        _ => return false,
    };
    let Scan::Source(scan) = &source.scan else {
        return false;
    };
    // MySQL looks a value up in less time than it builds the set, and reads the relation once at most
    // for all NULLs outside. But where the column can hold a NULL and it has to tell unknown
    // from false it reads all NULLs of the index, or every row, again for each row outside.
    let begins = |field: &Arc<BoundField>| {
        lookups::begins_index(declared, &scan.realization, &[&field.column])
    };
    if (never_null || alternative)
        && member_indexed(ast, read)
        && member.column.field.as_ref().is_some_and(begins)
    {
        return false;
    }
    // A literal equality or another subquery in the source can itself be
    // part of the evidence for the statement's materialization switch.
    source
        .predicate
        .iter()
        .flat_map(|p| rows::value_nodes(&p.value))
        .all(|node| match node {
            RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => false,
            RowValue::SQLOperation(op) => match op.kind.as_str() {
                "logical" | "null_test" | "not" => true,
                "comparison" => matches!(op.original.operator(ast), Some("<" | "<=" | ">" | ">=")),
                _ => false,
            },
            _ => true,
        })
}

/// Whether MySQL finds the rows of the column that an `in` reads by an index.
fn member_indexed(ast: &Ast, test: &SQLBlockRead) -> bool {
    let (Some((_, column)), [value]) = (
        rows::block_read_column(&test.target),
        test.operands.as_slice(),
    ) else {
        return false;
    };
    let value = rows::realization_of(ast, value, "mysql");
    (rows::equality_types("mysql", &[&value, &column]))
        .is_ok_and(|casts| rows::indexed_equality(&column, &value, casts[1].is_some()))
}

/// Whether each test in the SQL of a unit that MySQL merges, and each inside one, is `by_key`, so
/// that it computes the unit's rows for one outer row by indexes alone.
fn tested_by_keys(ast: &Ast, unit: &Unit, stored: &HashSet<Unit>) -> bool {
    let mut level = Some(unit.clone());
    while let Some(unit) = level {
        if stores(&unit, stored) {
            return false;
        }
        if let Unit::Row(body) = &unit {
            let condition = body.predicate.as_ref().map(|p| &p.value);
            let (_, mut tests) = split_tests(ast, condition, where_place(body));
            while let Some((test, _)) = tests.pop() {
                if !by_key(ast, &test, stored) {
                    return false;
                }
                tests.extend(split_tests(ast, test.predicate.as_ref(), Place::Test).1);
            }
        }
        level = match merged_inputs(&unit).as_deref() {
            Some([Producer::Unit(input)]) if !matches!(unit, Unit::Join(_)) => Some(input.clone()),
            Some([]) => None,
            _ => return false,
        };
    }
    true
}

/// The relations that MySQL would run once per outer row with JOINs in their SQL that it
/// `misruns`, the tests beside them included. Each ends in a LIMIT, so MySQL computes it once.
/// They are found in the order of their definitions, as the JOINs of one that is stored count no
/// more in its readers. `stored` are the relations that end in a LIMIT anyway, and are among those
/// that this gives.
fn rerun_relations(
    ast: &Ast,
    units: &[Unit],
    nullable: &HashSet<Unit>,
    stored: &HashSet<Unit>,
    tested: &HashSet<Unit>,
) -> HashSet<Unit> {
    // Each relation that SQL reads which MySQL may run once per outer row, and the tests that MySQL
    // joins beside it there: all of them, and those of the query that reads it alone. These are
    // enough for the rows of a relation whose only JOINs are antijoins, but without its LIMIT
    // MySQL runs it for each row, which is slow but by an index: b-earlysql/REPORT.md. `scanned`
    // are those that one of these reads finds by no index, itself or in a relation that MySQL
    // merges them into.
    let mut read: HashMap<Unit, [Joins; 2]> = HashMap::new();
    let mut scanned: HashSet<Unit> = HashSet::new();
    let mut rerun = |producer: &Producer, condition: Option<&RowValue>, place, keyed: bool| {
        let (_, tests) = split_tests(ast, condition, place);
        // The SQL of an antijoin, as its build input, runs apart from the rest.
        let mut inputs = vec![(NO_JOINS, vec![(producer.clone(), tests, keyed)])];
        while let Some((mut beside, mut pending)) = inputs.pop() {
            let mut relations = Vec::new();
            while let Some((producer, mut tests, keyed)) = pending.pop() {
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
                let own = joined_tests(ast, &tests);
                for (test, semijoin) in tests {
                    beside = both(beside, joined(semijoin));
                    let (_, inside) = split_tests(ast, test.predicate.as_ref(), Place::Test);
                    let keyed = by_key(ast, &test, stored);
                    let inside = (test.target.producer.clone(), inside, keyed);
                    if semijoin {
                        pending.push(inside);
                    } else {
                        inputs.push((BUILT, vec![inside]));
                    }
                }
                relations.extend(relation_read(&producer).map(|relation| (relation, own, keyed)));
            }
            for (relation, own, keyed) in relations {
                let known = read.entry(relation.clone()).or_default();
                for (known, more) in known.iter_mut().zip([beside, own]) {
                    *known = std::array::from_fn(|kind| more[kind].max(known[kind]));
                }
                let mut merged = if keyed { Vec::new() } else { vec![relation] };
                while let Some(unit) = merged.pop() {
                    if scanned.insert(unit.clone()) && !stored.contains(&unit) {
                        let inputs = merged_inputs(&unit).unwrap_or_default().into_iter();
                        merged.extend(inputs.filter_map(|input| match input {
                            Producer::Unit(input) => Some(input),
                            _ => None,
                        }));
                    }
                }
            }
        }
    };
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        for (input, extended, _) in join_sides(join) {
            if extended {
                rerun(&input.producer, None, Place::Once, false);
            }
        }
        let right = &join.inputs.1.producer;
        if join.membership.is_some() && !rowless(join) {
            // Also where it compares with 0: the tests inside it are semijoins still.
            rerun(right, join.predicate.as_ref(), Place::Rerun, false);
        } else if lateral_body(join).is_some() {
            rerun(right, None, Place::Once, false);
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
                let (producer, condition) = (&read.target.producer, read.predicate.as_ref());
                rerun(producer, condition, Place::Test, by_key(ast, read, stored));
            }
        }
    }
    let mut count = JoinCount {
        ast,
        nullable,
        stored,
        tested,
        counted: HashMap::new(),
    };
    let mut found = stored.clone();
    for unit in units {
        let mut joins = count.unit(unit);
        // MySQL joins no test that holds an antijoin to the query around it, and one whose
        // `not any` it makes no antijoin of brings no JOIN there.
        let keyed = joins[1] == 0
            && joins[2] > 0
            && !scanned.contains(unit)
            && tested_by_keys(ast, unit, &found);
        if joins != NO_JOINS
            && read
                .get(unit)
                .is_some_and(|beside| misruns(both(joins, beside[usize::from(keyed)])))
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

/// The LATERAL bodies that are `unmerged`.
fn unmerged_lets(units: &[Unit]) -> HashSet<Unit> {
    let bodies = units.iter().filter_map(|unit| match unit {
        Unit::Join(join) => lateral_body(join),
        _ => None,
    });
    bodies.filter(|body| unmerged(body)).cloned().collect()
}

/// Whether MySQL does not merge a LATERAL body without LIMIT into its JOIN, as a column reads both a
/// field and a subquery, or the body has lost a `Lost::Value`. It pushes the conditions of a reader
/// into the first.
fn unmerged(body: &Unit) -> bool {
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
    let mixes = |unit: &Unit| matches!(unit, Unit::Row(u) if u.columns.iter().any(mixed));
    let keeps = |unit: &Unit| lost(unit) == Some(Lost::Value) || mixes(unit);
    !limited(body) && inline_chain(body).iter().any(keeps)
}

/// Whether MySQL merges a LATERAL body into its JOIN, as far as the body tells. It fills a table with the
/// rows of another one for each row around it.
pub(in crate::_project) fn merges_let(body: &Unit) -> bool {
    let merges = |level: &Unit| merged_inputs(level).is_some();
    !unmerged(body) && inline_chain(body).iter().all(merges)
}

/// The let body that a JOIN reads LATERAL.
pub(in crate::_project) fn lateral_body(join: &JoinBody) -> Option<&Unit> {
    match &join.inputs.1.producer {
        Producer::Unit(unit) if inline_body(unit) => Some(unit),
        _ => None,
    }
}

pub(super) fn limited(unit: &Unit) -> bool {
    matches!(unit, Unit::Result(body) if body.limit.is_some())
}

/// The units that MySQL must not merge: beside a LATERAL table, `mysql_laterals::kept_apart` of the
/// statement, and the stages that lost what kept them stored (`RowBody::apart`). Each with whether it
/// ends in the LIMIT that keeps every row, and in `HAVING TRUE` otherwise. `nullable` are its
/// `nullable_units`, and `stored` the units that end in that LIMIT anyway.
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
            let own = lost(&unit)
                .filter(|_| !stored.contains(&unit))
                .map(|lost| lost == Lost::Value);
            let limit = found.get(&at).copied().max(own)? || ordered;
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
    let summed = |column: &RowColumn| matches!(column, RowColumn::Window(c) if windowing::checked_outside(c));
    match unit {
        _ if limited => Some(true),
        // One row whatever it reads: r4-memmin2b.out, right under every accelerant.
        Unit::Row(body) if body.aggregation.as_ref().is_some_and(|a| a.keys.is_empty()) => {
            Some(false)
        }
        // A MySQL SUM window of Int stands in a derived table of its own, and MySQL merges its CTE:
        // b-marker-r4check/out/acc-sum.jsonl, right under every accelerant.
        Unit::Row(body) => (body.apart.is_some()
            || body.aggregation.is_some()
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
pub(in crate::_project) fn stored_readers(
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
pub(in crate::_project) fn reads_stored(
    unit: &Unit,
    readers: &HashSet<Unit>,
    limited: &HashSet<Unit>,
) -> bool {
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
// server fault: hash-key-read-as-an-index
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

/// The CTEs that a body reads, at once or through the CTEs that it reads, and itself.
fn reach(reads: &[Vec<usize>], from: usize) -> HashSet<usize> {
    let (mut found, mut pending) = (HashSet::from([from]), vec![from]);
    while let Some(body) = pending.pop() {
        pending.extend(reads[body].iter().filter(|&&read| found.insert(read)));
    }
    found
}

/// Whether MySQL computes this CTE with an asof JOIN.
fn over_asof(ctes: &[Unit], found: &Reads, i: usize) -> bool {
    (reach(&found.reads, i).iter())
        .any(|&read| matches!(&ctes[read], Unit::Join(join) if join.latest.is_some()))
}

/// The CTEs of a statement that its server must keep apart (`server_limits::cuts`): those that it
/// stores and those that it does not.
pub(super) fn merged_too_far(units: &[Unit], w: &_Writer<'_>) -> [Vec<Unit>; 2] {
    let Some((_, ctes)) = units.split_last() else {
        return Default::default();
    };
    let stores = |i: usize, often: bool| !often || !ctes.get(i).is_some_and(native_set);
    let mysql = w.family() == "mysql";
    let cuts = cuts(&w.chunks, mysql, w.binary_sources, stores, |i| {
        matches!(ctes.get(i), Some(Unit::Join(_)))
    });
    [cuts.stored, cuts.apart].map(|places| {
        (places.into_iter())
            .filter_map(|i| ctes.get(i).cloned())
            .collect()
    })
}

/// Whether a CTE is MySQL's own INTERSECT or EXCEPT: two copies of it lose rows as two reads of
/// its name do (r4-matrix-b.json; EN-1, m1-matrix-P.md).
// server fault: set-read-more-than-once
fn native_set(unit: &Unit) -> bool {
    matches!(unit, Unit::Set(set) if matches!(set.kind, SetOperationKind::Intersect | SetOperationKind::Except) && !sets::merges_floats(set))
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
    let twice = refused_read(ctes, &found)?;
    // The first JOIN that reads it, at once or through merged CTEs.
    let reaches = |reader: usize| {
        let mut pending = found.reads[reader].clone();
        while let Some(read) = pending.pop() {
            if read == twice {
                return true;
            }
            if merges(ctes, &found, read) {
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

/// The relations that MySQL computes each by itself, the statement too, that read `set`, at once or
/// through relations that it merges; none where one of them reads it twice.
pub fn mysql_set_readers(units: &[Unit], rendered: &RenderedSQL, set: &Unit) -> Vec<Unit> {
    let Some((_, ctes)) = units.split_last() else {
        return Vec::new();
    };
    let found = reads_of(ctes, &rendered.sql, &rendered.events, &HashSet::new());
    let merged = |i: usize| i < ctes.len() && merges(ctes, &found, i);
    let (mut readers, mut seen) = (Vec::new(), HashSet::new());
    let mut pending = Vec::from_iter(ctes.iter().position(|unit| unit == set));
    while let Some(read) = pending.pop() {
        for (reader, reads) in found.reads.iter().enumerate() {
            let times = reads.iter().filter(|&&own| own == read).count();
            if times == 0 || found.copied.contains(&reader) {
                continue;
            }
            if times > 1 || !seen.insert(reader) {
                return Vec::new();
            }
            if merged(reader) {
                pending.push(reader);
            } else {
                readers.push(units[reader].clone());
            }
        }
    }
    readers
}

/// Whether MySQL cannot take this statement as it reads its relations: `mysql_repeated_read`.
pub(super) fn repeats_read(units: &[Unit], w: &_Writer<'_>) -> bool {
    let read = units.split_last().and_then(|(_, ctes)| {
        refused_read(ctes, &reads_of(ctes, &w.chunks, &w.events, &w.settled))
    });
    read.is_some()
}

/// Whether MySQL merges a CTE into its readers.
fn merges(ctes: &[Unit], found: &Reads, i: usize) -> bool {
    mysql_stored(&ctes[i], found.limited.contains(&i)).is_none()
}

/// The CTE that `mysql_repeated_read` refuses.
fn refused_read(ctes: &[Unit], found: &Reads) -> Option<usize> {
    // Readers follow what they read; two reads are enough to refuse.
    let mut times = vec![0usize; ctes.len() + 1];
    times[ctes.len()] = 1;
    for reader in (0..=ctes.len()).rev() {
        let each = if found.copied.contains(&reader) {
            0
        } else {
            times[reader].min(1 + usize::from(reader < ctes.len() && merges(ctes, found, reader)))
        };
        for &read in &found.reads[reader] {
            times[read] = (times[read] + each).min(2);
        }
    }
    (0..ctes.len()).find(|&i| times[i] > 1 && native_set(&ctes[i]))
}

/// The asof JOINs with a window whose earlier relation is itself computed with an asof JOIN, which
/// MySQL would compute again for a second read, so that each step of a chain of such JOINs would
/// double the time; those earlier relations, but the ones that MySQL stores anyway; and those of them
/// that have to end in the LIMIT, so that MySQL computes them once and the bound of the window can
/// read them. The window of each other one takes its bound from the chain's first relation
/// (`first_of_chain`), which MySQL computes without an asof JOIN and stores in no table that the first
/// JOIN reads twice. A JOIN that keeps the latest-row test (`w.tested`) reads its earlier relation once.
pub(super) fn chained_windows(units: &[Unit], w: &_Writer<'_>) -> [HashSet<Unit>; 3] {
    let mut chains = <[HashSet<Unit>; 3]>::default();
    let Some((_, ctes)) = units.split_last() else {
        return chains;
    };
    let found = reads_of(ctes, &w.chunks, &w.events, &w.settled);
    let over_asof = |read: usize| over_asof(ctes, &found, read);
    for (i, unit) in ctes.iter().enumerate() {
        let Unit::Join(join) = unit else { continue };
        let window = join.latest.is_some() && !w.tested.contains(unit);
        if !window || !found.reads[i].iter().any(|&read| over_asof(read)) {
            continue;
        }
        chains[0].insert(unit.clone());
        let Producer::Unit(earlier) = &join.inputs.0.producer else {
            continue;
        };
        if reads_stored_rows(w, earlier) {
            continue;
        }
        chains[1].insert(earlier.clone());
        let bounded = (join.first_of_chain()).is_some_and(|(first, _)| match &first.producer {
            Producer::Unit(first) => {
                !reads_stored_rows(w, first)
                    && (ctes.iter().position(|unit| unit == first))
                        .is_some_and(|first| !over_asof(first))
            }
            _ => true,
        });
        if !bounded {
            chains[2].insert(earlier.clone());
        }
    }
    chains
}

/// Whether MySQL stores the rows of this relation, so that a second read does not compute them again.
pub(super) fn reads_stored_rows(w: &_Writer<'_>, unit: &Unit) -> bool {
    mysql_stored(unit, w.stored.contains(unit)) == Some(true)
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
/// of `Guards`, `rerun_relations`, `cut`, `laterals_apart` and `kept`, the last of `mysql_copies`),
/// which the set holds too. The last map is `laterals_apart`.
#[allow(clippy::type_complexity)] // the three maps of a statement
// server fault: constant-of-a-missing-row
pub fn null_extensions(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
    tested: &HashSet<Unit>,
    cut: &HashSet<Unit>,
    untold: &HashSet<Unit>,
    kept: &HashSet<Unit>,
) -> (
    HashMap<PlanRef, Arc<StageColumn>>,
    HashSet<Unit>,
    HashMap<Unit, bool>,
) {
    let mut stored = kept_apart(ast, units, merged);
    stored.extend(untold.iter().cloned());
    stored.extend(rerun_relations(ast, units, merged, &stored, tested));
    stored.extend(cut.iter().chain(kept).cloned());
    let apart = laterals_apart(ast, units, merged, &stored);
    stored.extend(limited_units(&apart));
    let (markers, _) = extension_pass(ast, units, merged, &stored, false);
    (markers, stored, apart)
}

/// The units of `laterals_apart` that end in the LIMIT.
pub fn limited_units(apart: &HashMap<Unit, bool>) -> impl Iterator<Item = Unit> {
    let limited = apart.iter().filter(|(_, limit)| **limit);
    limited.map(|(unit, _)| unit.clone())
}

/// The column that tells a missing row for each published value of a complete query, by the port of
/// the value: `null_extensions` before any LIMIT, and the same for each value for which Pietto's SQL
/// can fail, whose relation needs the LIMIT without that column.
pub fn missing_row_marks(
    ast: &Ast,
    family: &str,
    units: &[Unit],
) -> HashMap<PlanRef, Arc<StageColumn>> {
    if family != "mysql" {
        return HashMap::new();
    }
    extension_pass(ast, units, &nullable_units(units), &HashSet::new(), true).0
}

/// The units that a LIMIT keeps MySQL from merging for their values: `null_extensions`.
fn kept_apart(ast: &Ast, units: &[Unit], merged: &HashSet<Unit>) -> HashSet<Unit> {
    let (_, mut stored) = extension_pass(ast, units, merged, &HashSet::new(), false);
    stored.extend(unmerged_lets(units));
    stored
}

/// What a value of a relation is in a row whose columns are all NULL, as MySQL reads a row that an
/// outer JOIN misses, None where computing it can fail there.
#[derive(Clone, Copy)]
pub struct Absent {
    pub null: bool,
    /// The number that it is, where that is known.
    pub number: Option<f64>,
    /// Whether Pietto's SQL can fail to compute it for another row.
    pub raises: bool,
}

/// `Absent` of a value; `values` holds it for the columns that are values themselves.
pub fn absent(
    ast: &Ast,
    value: &RowValue,
    values: &HashMap<PlanRef, Option<Absent>>,
) -> Option<Absent> {
    let one = |null| Absent {
        null,
        number: known_number(ast, value, &[], &[]).filter(|_| !null),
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
        // server fault: never-null-behind-an-outer-join
        // MySQL takes a CASE of dates over columns without NULL for one without NULL there.
        ("conditional", [yes, _, no]) => {
            let tag = operation.realization.tag.as_str();
            *yes && *no
                && matches!(
                    tag,
                    "Int" | "Float" | "Decimal" | "Text" | "Bool" | "Duration"
                )
        }
        ("scalar_call", operands) => match operation.original.callee_name() {
            Some("nullif") => operands.first() == Some(&true),
            Some(name) => any && _null_propagating_call(name),
            None => false,
        },
        _ => false,
    };
    let raises = raises_itself(ast, value) || parts.iter().any(|part| part.raises);
    let numbers: Vec<_> = parts.iter().map(|part| part.number).collect();
    let number = known_number(ast, value, &numbers, &operands);
    (null || number.is_some() || !fails_itself(ast, value)).then_some(Absent {
        null,
        number,
        raises,
    })
}

/// `null_extensions` with the outputs of the `limited` relations taken as stored. With `raising` the
/// map also tells a missing row for each value for which Pietto's SQL can fail.
fn extension_pass(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
    limited: &HashSet<Unit>,
    raising: bool,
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
            // What the JOIN shows, and the key of the orphan test, which may be shown to nobody.
            let full = join.kind() == AuthoredJoinKind::Full;
            let key =
                (join.mysql_full_left_key()).filter(|_| full && Arc::ptr_eq(input, &join.inputs.0));
            let computed: Vec<(PlanRef, Option<Absent>)> = (columns.iter())
                .map(|c| (c.r#match.r#ref(), &*c.read))
                .chain(key.map(|(port, column)| (port.clone(), column)))
                .filter_map(|(port, column)| Some((port, *values.get(&column.terminal)?)))
                .collect();
            // server fault: never-null-behind-an-outer-join
            // In the SELECT of a FULL JOIN that keeps a row of this side, MySQL takes `(b * 2) IS
            // NULL` over a column without NULL for a constant, and can compute it before it has read
            // a row: b-strictval/REPORT.md. An IF hides the column, and costs no time there.
            let filled: Vec<PlanRef> = (computed.iter())
                .filter(|(_, state)| full || !state.is_some_and(|value| value.null))
                .map(|(port, _)| port.clone())
                .collect();
            // No filter of a let with a capture counts above its JOIN.
            let raises = lateral_body(join).is_none_or(|_| Arc::ptr_eq(input, &join.inputs.0))
                && (computed.iter()).any(|(_, state)| state.is_some_and(|value| value.raises));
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
            // A column that the JOIN reads, published or not.
            let columns = || {
                (input.ports.iter().zip(&input.columns)).filter_map(|(port, column)| match column {
                    StageColumnOrNestedRead::StageColumn(column)
                        if !values.contains_key(&column.terminal) =>
                    {
                        Some((port, column))
                    }
                    _ => None,
                })
            };
            // MySQL reads a column of the ON anyway.
            let marker = (columns().find(|(port, _)| matched.contains(port))).or_else(|| {
                columns().find(|(_, c)| c.realization().nullable == BoolOrStr::Bool(false))
            });
            if let Some((_, marker)) = marker {
                let raising = (computed.iter())
                    .filter(|(_, state)| raising && state.is_some_and(|value| value.raises))
                    .map(|(port, _)| port.clone());
                let told = filled.into_iter().chain(raising);
                markers.extend(told.map(|port| (port, marker.clone())));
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
// server fault: semijoin-inside-an-outer-join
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
pub(in crate::_project) fn uncorrelated(read: &SQLBlockRead) -> bool {
    let values = read.operands.iter().chain(&read.predicate);
    !captures(&read.target.producer) && reads_only(&read.target.symbol, values)
}

/// Whether a test reads a capturing let whose rows MySQL stores for each tested row. In a semijoin
/// or an antijoin, MySQL 8.4.12 drops the stored rows when it reads the next row of the tested
/// table. A hash join that has left memory reads those rows back from its files without that step,
/// and each is then tested by the rows of another: b-k4/live.
// server fault: lateral-rows-of-another-row
fn stored_each_row(read: &SQLBlockRead) -> bool {
    let producer = &read.target.producer;
    captures(producer)
        && matches!(producer, Producer::Unit(unit)
            if (inline_chain(unit).iter()).any(|level| mysql_stored(level, false).is_some()))
}

/// Whether these values read no row but that of `own` and those of the tests inside them.
pub fn reads_only<'a>(own: &Arc<SQLSymbol>, values: impl Iterator<Item = &'a RowValue>) -> bool {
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
pub(in crate::_project) fn captures(producer: &Producer) -> bool {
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
