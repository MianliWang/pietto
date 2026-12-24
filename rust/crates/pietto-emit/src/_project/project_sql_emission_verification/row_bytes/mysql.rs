//! MySQL relation forms of the re-read: stored relations, NULL extensions, semijoin rules.

use super::*;

use crate::_project::project_sql_emission_guards::{fails_itself, raises_itself};

impl RowBytes<'_> {
    fn told_column(&mut self, alias: &str, name: &str, subject: &RenderSubject) -> Check<()> {
        self.ident("kept_scope", subject, alias)?;
        self.syn("kept_qualifier", subject, ".")?;
        self.ident("kept_column", subject, name)
    }

    fn told(&self, unit: &Unit) -> Vec<Told> {
        self.guards.told.get(unit).cloned().unwrap_or_default()
    }

    /// The name of a column that an output of `unit` passes on, in a guard's second value too.
    pub(super) fn passed(
        &mut self,
        role: &str,
        unit: &Unit,
        position: usize,
        read: &rows::StageColumn,
    ) -> Check<()> {
        let bare = self.guards.bare_outputs.get(&(unit.clone(), position));
        let name = bare.filter(|_| self.bare).unwrap_or(&read.name).clone();
        self.ident(role, &sub(&read.terminal), &name)
    }

    fn kept_tests(&mut self, tests: &KeptTests, alias: &str, subject: &RenderSubject) -> Check<()> {
        for (test, after) in tests {
            let (Test::Kept(.., missing) | Test::Condition(_, missing)) = test;
            let mut before = "(";
            for (symbol, column) in missing {
                let terminal = sub(&column.terminal);
                self.syn("kept_missing", subject, before)?;
                self.ident("kept_scope", &terminal, &symbol.name)?;
                self.syn("kept_qualifier", subject, ".")?;
                self.ident("kept_missing_column", &terminal, &column.name)?;
                before = " IS NULL AND ";
            }
            if !missing.is_empty() {
                self.syn("kept_missing", subject, " IS NULL OR ")?;
            }
            match test {
                Test::Kept(symbol, _, place, _) => {
                    self.told_column(&symbol.name, &kept_name(*place), subject)?;
                }
                Test::Condition(value, _) => {
                    let around = (self.asking, self.testing, self.repeating);
                    (self.asking, self.testing, self.repeating) = (true, false, false);
                    let checked = self.scalar(value, alias);
                    (self.asking, self.testing, self.repeating) = around;
                    checked?;
                }
            }
            if !missing.is_empty() {
                self.syn("kept_missing", subject, ")")?;
            }
            match *after {
                "" => {}
                IS_TRUE => self.syn("kept_true", subject, after)?,
                _ => self.syn("kept_and", subject, after)?,
            }
        }
        Ok(())
    }

    /// A guard's second value: with no failure of Pietto's, and no warning of MySQL's.
    fn without(&mut self, read: impl FnOnce(&mut Self) -> Check<()>) -> Check<()> {
        let around = (self.bare, self.testing, self.repeating);
        (self.bare, self.testing, self.repeating) = (true, true, true);
        let checked = read(self);
        (self.bare, self.testing, self.repeating) = around;
        checked
    }

    /// A value that Pietto computes only for a row that passes `tests`, where it has some. Where a
    /// row can be missing from a JOIN, MySQL's own value stands for the other rows.
    pub(super) fn kept_case(
        &mut self,
        tests: Option<&KeptTests>,
        alias: &str,
        subject: &RenderSubject,
        value: impl Fn(&mut Self) -> Check<()>,
    ) -> Check<()> {
        // A test asks only what the tests before it have shown.
        let Some(tests) = tests.filter(|_| !self.bare && !self.asking) else {
            return value(self);
        };
        if !self.guards.outer {
            self.syn("kept_open", subject, "CASE WHEN ")?;
            self.kept_tests(tests, alias, subject)?;
            self.syn("kept_then", subject, " THEN ")?;
            value(self)?;
            return self.syn("kept_close", subject, " END");
        }
        self.syn("kept_open", subject, "IF(")?;
        self.kept_tests(tests, alias, subject)?;
        self.syn("kept_then", subject, ", ")?;
        value(self)?;
        self.syn("kept_else", subject, ", ")?;
        self.without(value)?;
        self.syn("kept_close", subject, ")")
    }

    /// Those columns again, where the unit selects from a derived table that has them.
    pub(super) fn told_of_table(&mut self, unit: &Unit, alias: &str) -> Check<()> {
        for told in self.told(unit) {
            let subject = unit_subject(unit)?;
            self.syn("kept_item", &subject, ", ")?;
            self.told_column(alias, &told.name(), &subject)?;
            self.syn("kept_alias", &subject, " AS ")?;
            self.ident("kept_column", &subject, &told.name())?;
        }
        Ok(())
    }

    /// Those columns of a set: `alias` is an operand's, or that of the table of all their rows.
    pub(super) fn told_of_set(
        &mut self,
        unit: &Arc<SetBody>,
        alias: &str,
        operand: Option<&SetOperandBody>,
        grouped: bool,
    ) -> Check<()> {
        let set = Unit::Set(unit.clone());
        let subject = unit_subject(&set)?;
        let (open, close) = if grouped {
            (", ANY_VALUE(", ") AS ")
        } else {
            (", ", " AS ")
        };
        for told in self.told(&set) {
            let Told::Kept(place, tests) = &told else {
                return Err("ValueError: bare column of a set");
            };
            self.syn("kept_item", &subject, open)?;
            // An operand whose rows no such condition removes has no such column.
            let asked = match operand {
                None => Some(*place),
                Some(of) => (tests.iter()).find_map(|(test, _)| match test {
                    Test::Kept(symbol, _, place, _) => {
                        (symbol.name == of.symbol.name).then_some(*place)
                    }
                    Test::Condition(..) => None,
                }),
            };
            match asked {
                Some(place) => self.told_column(alias, &kept_name(place), &subject)?,
                None => self.syn("kept_all", &subject, "TRUE")?,
            }
            self.syn("kept_alias", &subject, close)?;
            self.ident("kept_column", &subject, &told.name())?;
        }
        Ok(())
    }

    /// The last keys of the groups, or of a partition, of a CTE with those columns: each `kept` of
    /// what it reads that one of them asks.
    pub(super) fn kept_keys(
        &mut self,
        unit: &Unit,
        alias: &str,
        subject: &RenderSubject,
    ) -> Check<()> {
        for told in self.told(unit) {
            let Told::Kept(_, tests) = told else { continue };
            for (test, _) in &tests {
                let Test::Kept(_, _, place, _) = test else {
                    continue;
                };
                self.syn("kept_key", subject, ", ")?;
                self.told_column(alias, &kept_name(*place), subject)?;
            }
        }
        Ok(())
    }

    /// The last columns of a CTE, for the guards of its readers. `output` reads one of its others.
    pub(super) fn told_items(
        &mut self,
        unit: &Unit,
        alias: &str,
        output: impl Fn(&mut Self, usize) -> Check<()>,
    ) -> Check<()> {
        for told in self.told(unit) {
            let subject = unit_subject(unit)?;
            self.syn("kept_item", &subject, ", ")?;
            match &told {
                Told::Kept(_, tests) => self.kept_tests(tests, alias, &subject)?,
                Told::Bare(position) => self.without(|r| output(r, *position))?,
            }
            self.syn("kept_alias", &subject, " AS ")?;
            self.ident("kept_column", &subject, &told.name())?;
        }
        Ok(())
    }
}

/// Whether a test reads only its own relation and those of the tests inside it, and no
/// capturing let that reads its row.
pub(super) fn reads_no_row(read: &SQLBlockRead) -> bool {
    let values = read.operands.iter().chain(&read.predicate);
    !captures(&read.target.producer) && reads_only(&read.target.symbol, values)
}

/// Whether a test reads the row that it tests through a capturing let that MySQL does not merge.
/// As a semijoin or an antijoin, such a test reads the let's rows of another tested row once a
/// hash join of the tested rows has left memory.
fn keeps_rows_of_each(read: &SQLBlockRead) -> bool {
    let mut level = match &read.target.producer {
        Producer::Unit(unit) if captures(&read.target.producer) => Some(unit.clone()),
        _ => None,
    };
    while let Some(unit) = level {
        if stored_rows(&unit, false).is_some() {
            return true;
        }
        level = scan_input(&unit).filter(_inline_body);
    }
    false
}

/// Whether these values read no row but that of `own` and those of the tests inside them.
pub(super) fn reads_only<'a>(
    own: &Arc<SQLSymbol>,
    values: impl Iterator<Item = &'a RowValue>,
) -> bool {
    let nodes: Vec<RowValue> = values.flat_map(rows::value_nodes).collect();
    let mut tests = Vec::new();
    for node in &nodes {
        if let RowValue::SQLBlockRead(inner) = node {
            tests.push(inner);
        }
    }
    !tests.iter().any(|test| captures(&test.target.producer))
        && nodes.iter().all(|node| match node {
            RowValue::SQLStageReference(reference) => {
                (reference.scope.as_ref()).is_some_and(|scope| {
                    Arc::ptr_eq(scope, own)
                        || (tests.iter()).any(|test| Arc::ptr_eq(scope, &test.target.symbol))
                })
            }
            RowValue::SQLCapturedReference(_) => false,
            _ => true,
        })
}

/// Whether a producer is a capturing let whose body reads a field of the row it captures.
pub(super) fn captures(producer: &Producer) -> bool {
    use crate::_project::project_sql_emission_ast::{inline_values, spliced_value_nodes};
    matches!(producer, Producer::Unit(unit) if _inline_body(unit)
        && (spliced_value_nodes(&inline_values(unit)).iter())
            .any(|node| matches!(node, RowValue::SQLCapturedReference(_))))
}

/// The CTEs whose own SQL in the WITH list holds a parameter token, those whose SQL picks among
/// tied rows (an authored LIMIT, a window over the order of tied rows or a ROWS frame, but for the
/// `settled` ones), and those that end in the LIMIT which keeps every row.
pub(super) fn body_facts(
    ctes: &[Unit],
    rendered: &RenderedSQL,
    settled: &HashSet<RenderSubject>,
) -> [HashSet<usize>; 3] {
    use crate::_project::project_sql_emission_rendering::MYSQL_TIED_WINDOWS;
    let names: HashMap<&str, usize> = (ctes.iter().enumerate())
        .filter_map(|(i, unit)| Some((unit.symbol()?.name.as_str(), i)))
        .collect();
    let (mut body, mut previous) = (None, "");
    let [mut parameters, mut tied, mut limited] = <[HashSet<usize>; 3]>::default();
    for event in &rendered.events {
        let text = rendered.sql.get(event.start as usize..event.end as usize);
        let text = text
            .and_then(|text| std::str::from_utf8(text).ok())
            .unwrap_or("");
        match event.role.as_str() {
            "cte_name" => body = names.get(text.trim_matches('`')).copied(),
            "with_body" => body = None,
            _ if event.kind == "parameter" => parameters.extend(body),
            "limit" | "window_open" | "window_frame_unit" if settled.contains(&event.subject) => {}
            "limit" => tied.extend(body),
            "window_open" | "window_frame_unit"
                if MYSQL_TIED_WINDOWS.contains(&text) || text.starts_with("ROWS") =>
            {
                tied.extend(body)
            }
            "cte_body_close" if previous == "every_row" => limited.extend(body),
            _ => {}
        }
        previous = &event.role;
    }
    [parameters, tied, limited]
}

/// Whether MySQL reads a value from a subquery: another relation's, or the derived table of a
/// `lpad` with a computed text or width.
fn reads_subquery(node: &RowValue) -> bool {
    match node {
        RowValue::SQLBlockRead(_) => true,
        RowValue::SQLOperation(call) => {
            call.original.callee_name() == Some("lpad")
                && call.operands.iter().take(2).any(calls::pad_column)
        }
        _ => false,
    }
}

/// Whether MySQL stores a CTE unit in a temporary table: None when it merges the unit into
/// its readers, else whether the table can hold more than one row (`every_row`: the unit ends
/// in that LIMIT or in HAVING TRUE).
pub(super) fn stored_rows(unit: &Unit, every_row: bool) -> Option<bool> {
    let subquery = |column: &RowColumn| match column {
        RowColumn::Value(c) => rows::value_nodes(&c.value).iter().any(reads_subquery),
        _ => false,
    };
    match unit {
        _ if every_row => Some(true),
        Unit::Row(body) => match &body.aggregation {
            Some(aggregation) => Some(!aggregation.keys.is_empty()),
            // A SUM window of Int is written in a derived table of its own, which MySQL keeps
            // apart for each read of its merged CTE: b-marker-r4check/out/acc-sum.jsonl,
            // right under every accelerant.
            None => (body.window.is_some()
                && !(body.columns.iter())
                    .any(|c| matches!(c, RowColumn::Window(c) if checked_outside(c)))
                || body.columns.iter().any(subquery))
            .then_some(true),
        },
        Unit::Result(body) => (body.distinct.is_some() || body.limit.is_some()).then_some(true),
        Unit::Join(body) => (body.kind() == AuthoredJoinKind::Full).then_some(true),
        Unit::Set(_) => Some(true),
        Unit::Values(body) => Some(!body.rows.is_empty()),
    }
}

/// The CTEs that a statement which reads its CTEs so reads by name more than once and that MySQL
/// stores with more than one row; None where MySQL 8.4.12 can lose rows. `reads` lists the CTEs
/// that each body reads, the final body last; a read through a merged CTE counts once for each read
/// of it, a copy of a CTE's SQL is a read where it stands, and a CTE that copies stand for is
/// itself read nowhere. MySQL loses rows of a second read of the bare name of such a table once it
/// leaves memory, so `form` says for a count of reads whether copies of its SQL stand for the CTE,
/// or its name in a SELECT with a LIMIT, or, None, that no form is right.
///
/// Also those that MySQL stores only as a LIMIT ends them: it would merge them and so compute each
/// again for each read, and what they pick among tied rows could differ (`unsettled`).
#[allow(clippy::type_complexity)] // the two sets of the statement
pub(super) fn reads_hold(
    reads: &[Vec<usize>],
    copied: &HashSet<usize>,
    unsettled: &HashSet<usize>,
    stored: impl Fn(usize) -> Option<bool>,
    form: impl Fn(usize, usize) -> Option<bool>,
) -> Option<(HashSet<usize>, HashSet<usize>)> {
    let last = reads.len() - 1;
    let mut times = vec![0usize; reads.len()];
    times[last] = 1;
    let mut stored: Vec<_> = (0..last).map(stored).collect();
    let [mut shared, mut kept] = <[HashSet<usize>; 2]>::default();
    for reader in (0..reads.len()).rev() {
        if reader < last
            && times[reader] > 1
            && stored[reader].is_none()
            && unsettled.contains(&reader)
        {
            stored[reader] = Some(true);
            kept.insert(reader);
        }
        let each = if copied.contains(&reader) {
            0
        } else if reader == last || stored[reader].is_some() {
            times[reader].min(1)
        } else {
            times[reader]
        };
        for &read in &reads[reader] {
            times[read] = (times[read] + each).min(COPIES + 1);
        }
    }
    for (i, &times) in times[..last].iter().enumerate() {
        let copy = copied.contains(&i);
        let often = stored[i] == Some(true) && times > 1;
        if often && !copy {
            shared.insert(i);
        }
        if if often {
            form(i, times) != Some(copy)
        } else {
            copy
        } {
            return None;
        }
    }
    Some((shared, kept))
}

/// The units whose rows an outer JOIN NULL-extends once MySQL has merged each CTE that it can:
/// one without UNION ALL, grouping, window, DISTINCT and LIMIT. From the last unit back, each
/// unit is judged before the units that it reads.
pub(super) fn extended_units(units: &[Unit]) -> HashSet<Unit> {
    let mut found = HashSet::new();
    for unit in units.iter().rev() {
        let inside = found.contains(unit);
        match unit {
            Unit::Join(join) => {
                let kind = join.kind();
                let full = kind == AuthoredJoinKind::Full;
                let (left, right) = &join.inputs;
                if inside && !full || full || kind == AuthoredJoinKind::Right {
                    extend(&left.producer, &mut found);
                }
                let row = join.membership.is_none();
                if inside && row || full || kind == AuthoredJoinKind::Left {
                    extend(&right.producer, &mut found);
                }
            }
            unit if inside => extend_scan(unit, &mut found),
            _ => {}
        }
    }
    found
}

fn extend(producer: &Producer, found: &mut HashSet<Unit>) {
    let Producer::Unit(unit) = producer else {
        return;
    };
    // An inline body is none of the ordered units.
    if merges(unit) && found.insert(unit.clone()) && _inline_body(unit) {
        extend_scan(unit, found);
    }
}

fn extend_scan(unit: &Unit, found: &mut HashSet<Unit>) {
    if let Some(input) = scan_input(unit) {
        extend(&Producer::Unit(input), found);
    }
}

fn merges(unit: &Unit) -> bool {
    match unit {
        Unit::Row(body) => body.aggregation.is_none() && body.window.is_none(),
        Unit::Result(body) => body.distinct.is_none() && body.limit.is_none(),
        Unit::Join(body) => body.kind() != AuthoredJoinKind::Full,
        Unit::Set(_) | Unit::Values(_) => false,
    }
}

/// The unit that a row or result body reads.
fn scan_input(unit: &Unit) -> Option<Unit> {
    match unit {
        Unit::Result(body) => Some(Unit::Row(body.scan.body.clone())),
        Unit::Row(body) => match &body.scan {
            Scan::Named(scan) => Some(scan.body.clone()),
            Scan::Stage(scan) => Some(Unit::Row(scan.body.clone())),
            Scan::Join(scan) => Some(Unit::Join(scan.body.clone())),
            Scan::Result(scan) => Some(Unit::Row(scan.body.clone())),
            Scan::Source(_) => None,
        },
        _ => None,
    }
}

/// The existence and membership tests that are conjuncts of a condition once each NOT is pushed
/// in, each with whether the condition wants it to hold: MySQL makes a semijoin of such a test,
/// and an antijoin of the others.
fn conjunct_tests(ast: &Ast, condition: &RowValue) -> Vec<(Arc<SQLBlockRead>, bool)> {
    let (mut found, mut pending) = (Vec::new(), vec![(condition, true)]);
    while let Some((value, holds)) = pending.pop() {
        match value {
            RowValue::SQLBlockRead(read) => match read.kind.as_str() {
                "exists" | "in" => found.push((read.clone(), holds)),
                "not_in" => found.push((read.clone(), !holds)),
                _ => {}
            },
            RowValue::SQLOperation(v) if v.kind == "not" => {
                pending.extend(v.operands.iter().map(|operand| (operand, !holds)));
            }
            RowValue::SQLOperation(v)
                if v.kind == "logical"
                    && v.original.operator(ast) == Some(if holds { "and" } else { "or" }) =>
            {
                pending.extend(v.operands.iter().map(|operand| (operand, holds)));
            }
            _ => {}
        }
    }
    found
}

/// Whether a semi or anti JOIN reads no column of its left input.
pub(super) fn reads_no_left(join: &JoinBody) -> bool {
    let right = &join.inputs.1;
    join.equalities.is_empty()
        && !captures(&right.producer)
        && reads_only(&right.symbol, join.predicate.iter())
}

/// What a condition belongs to: an ON or a WHERE that MySQL runs once, a test, or an ON or a WHERE
/// in SQL that MySQL may run again for each outer row, that of a semi or anti JOIN or of a let.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Of {
    Statement,
    Test,
    Rerun,
}

/// `conjunct_tests` outside an outer JOIN, each with whether it compares with 0 as well: a semijoin
/// that reads no row does in an ON or a WHERE, as does a test of which MySQL keeps rows for each
/// row, and an antijoin beside a semijoin does where MySQL may run the two again.
pub(super) fn compared_tests(
    ast: &Ast,
    condition: &RowValue,
    of: Of,
) -> Vec<(Arc<SQLBlockRead>, bool, bool)> {
    let mut beside = false;
    let mut found: Vec<_> = (conjunct_tests(ast, condition).into_iter())
        .map(|(read, semijoin)| {
            let compared =
                of != Of::Test && (semijoin && reads_no_row(&read) || keeps_rows_of_each(&read));
            beside |= semijoin && !compared;
            (read, semijoin, compared)
        })
        .collect();
    for (_, semijoin, compared) in &mut found {
        *compared |= !*semijoin && beside && of != Of::Statement;
    }
    found
}

/// The tests of a condition of which MySQL makes semijoins (true) or antijoins.
fn joined_tests(ast: &Ast, condition: Option<&RowValue>, of: Of) -> Vec<(Arc<SQLBlockRead>, bool)> {
    (condition
        .map_or(Vec::new(), |item| compared_tests(ast, item, of))
        .into_iter())
    .filter_map(|(read, semijoin, compared)| (!compared).then_some((read, semijoin)))
    .collect()
}

/// How many JOINs of each kind MySQL runs beside each other.
#[derive(Clone, Copy, Default, PartialEq)]
struct Merged {
    outer: usize,
    inner: usize,
    anti: usize,
}

impl Merged {
    fn add(&mut self, other: Self) {
        self.outer = self.outer.saturating_add(other.outer);
        self.inner = self.inner.saturating_add(other.inner);
        self.anti = self.anti.saturating_add(other.anti);
    }

    /// Whether an outer JOIN or an antijoin may be the build input of another JOIN than an
    /// antijoin beside it, or of one above, if it is the input of one.
    fn chained(mut self, input: bool) -> bool {
        self.inner += usize::from(input);
        let builders = self.outer + self.inner;
        self.outer > 0 && builders > 1 || self.anti > 0 && builders > 0
    }
}

/// Counts what stands beside each other in the merged SQL of relations.
struct Merging<'a> {
    ast: &'a Ast,
    extended: &'a HashSet<Unit>,
    /// The relations that MySQL runs apart from their readers, and the counts of the others.
    apart: HashSet<Unit>,
    known: HashMap<Unit, Merged>,
}

impl Merging<'_> {
    fn read(&self, producer: &Producer) -> Merged {
        match producer {
            Producer::Unit(unit) => {
                (self.known.get(unit).copied()).unwrap_or_else(|| self.of(unit))
            }
            _ => Merged::default(),
        }
    }

    /// The semijoins of these tests stand beside their reader's JOINs with all of their SQL. The
    /// SQL of an antijoin is an input of it.
    fn tests(&self, tests: Vec<(Arc<SQLBlockRead>, bool)>) -> Merged {
        let mut all = Merged::default();
        for (test, semijoin) in tests {
            let inside = joined_tests(self.ast, test.predicate.as_ref(), Of::Test);
            all.add(self.test(&test.target.producer, inside, semijoin));
        }
        all
    }

    fn test(
        &self,
        producer: &Producer,
        inside: Vec<(Arc<SQLBlockRead>, bool)>,
        semijoin: bool,
    ) -> Merged {
        let mut sql = self.read(producer);
        sql.add(self.tests(inside));
        if semijoin {
            sql.inner += 1;
            return sql;
        }
        Merged {
            anti: 1,
            inner: usize::from(sql.chained(true)),
            ..Merged::default()
        }
    }

    fn of(&self, unit: &Unit) -> Merged {
        let mut all = Merged::default();
        if self.apart.contains(unit) || !merges(unit) {
            return all;
        }
        if let Some(input) = scan_input(unit) {
            all.add(self.read(&Producer::Unit(input)));
        }
        // Inside an outer JOIN every test compares with 0, and MySQL makes no JOIN of it.
        let bare = !self.extended.contains(unit);
        match unit {
            Unit::Join(join) => {
                let (left, right) = (&join.inputs.0.producer, &join.inputs.1.producer);
                all.add(self.read(left));
                let on = join.predicate.as_ref();
                match join.membership {
                    Some(membership) => {
                        let semijoin = membership == "exists";
                        if bare && !(semijoin && reads_no_left(join)) {
                            let tests = joined_tests(self.ast, on, Of::Rerun);
                            all.add(self.test(right, tests, semijoin));
                        }
                    }
                    None => {
                        all.add(self.read(right));
                        if matches!(
                            join.kind(),
                            AuthoredJoinKind::Left | AuthoredJoinKind::Right
                        ) {
                            all.outer += 1;
                        } else {
                            all.inner += 1;
                            let on = on.filter(|_| bare);
                            all.add(self.tests(joined_tests(self.ast, on, Of::Statement)));
                        }
                    }
                }
            }
            Unit::Row(row) if bare => {
                let of = if _inline_body(unit) {
                    Of::Rerun
                } else {
                    Of::Statement
                };
                let condition = row.predicate.as_ref().map(|p| &p.value);
                all.add(self.tests(joined_tests(self.ast, condition, of)));
            }
            _ => {}
        }
        all
    }
}

/// The relations that end in the LIMIT because MySQL 8.4.12 returns wrong rows where it runs
/// their SQL again for each outer row: an outer JOIN or an antijoin stands in it with another
/// JOIN once MySQL has merged each CTE that it can. Such SQL is an input that an outer JOIN
/// NULL-extends, a test that reads the tested row (its `in` too) or a let's body, which each hold
/// the relations of the tests that MySQL joins too. Each relation is judged after those that it
/// reads, and what a stored one holds (`stored`, or found before) runs once.
pub(super) fn rerun_units(
    ast: &Ast,
    units: &[Unit],
    extended: &HashSet<Unit>,
    stored: &HashSet<Unit>,
) -> HashSet<Unit> {
    use crate::_project::project_sql_emission_ast::{
        ValueRoot, row_value_roots, spliced_value_nodes,
    };
    // Each SQL that MySQL may run again: what it reads, the joined tests of its condition and
    // whether it is the input of an antijoin.
    let mut reads: Vec<(Producer, Vec<(Arc<SQLBlockRead>, bool)>, bool)> = Vec::new();
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        let (left, right) = (&join.inputs.0.producer, &join.inputs.1.producer);
        let kind = join.kind();
        if matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full) {
            reads.push((left.clone(), Vec::new(), false));
        }
        let extends = matches!(kind, AuthoredJoinKind::Left | AuthoredJoinKind::Full);
        let body = matches!(right, Producer::Unit(unit) if _inline_body(unit));
        if join.membership.is_some() {
            // The tests of a semi JOIN's own condition, which no outer JOIN compares with 0.
            let on = join.predicate.as_ref();
            if !reads_no_left(join) {
                reads.push((right.clone(), joined_tests(ast, on, Of::Rerun), false));
            }
        } else if extends || body {
            reads.push((right.clone(), Vec::new(), false));
        }
    }
    for root in row_value_roots(units) {
        let ValueRoot::Value(value) = root else {
            continue;
        };
        for node in spliced_value_nodes(&[value]) {
            if let RowValue::SQLBlockRead(read) = node
                && !reads_no_row(&read)
            {
                let tests = joined_tests(ast, read.predicate.as_ref(), Of::Test);
                reads.push((read.target.producer.clone(), tests, false));
            }
        }
    }
    // The relations of each, with the tests that stand beside them.
    let mut rerun: HashMap<Unit, Vec<(Merged, bool)>> = HashMap::new();
    while let Some((producer, tests, input)) = reads.pop() {
        let mut beside = Merged::default();
        let (mut relations, mut pending) = (Vec::new(), vec![(producer, tests)]);
        while let Some((producer, mut tests)) = pending.pop() {
            let mut level = match producer {
                Producer::Unit(unit) => Some(unit),
                _ => None,
            };
            // The body of a let stands there in the relation's place.
            while let Some(body) = level.take_if(|unit| _inline_body(unit)) {
                if let Unit::Row(row) = &body
                    && !extended.contains(&body)
                {
                    let condition = row.predicate.as_ref().map(|p| &p.value);
                    tests.extend(joined_tests(ast, condition, Of::Rerun));
                }
                level = scan_input(&body);
            }
            relations.extend(level);
            for (test, semijoin) in tests {
                let inside = joined_tests(ast, test.predicate.as_ref(), Of::Test);
                let target = test.target.producer.clone();
                if semijoin {
                    beside.inner += 1;
                    pending.push((target, inside));
                } else {
                    beside.anti += 1;
                    reads.push((target, inside, true));
                }
            }
        }
        for relation in relations {
            rerun.entry(relation).or_default().push((beside, input));
        }
    }
    let mut merging = Merging {
        ast,
        extended,
        apart: stored.clone(),
        known: HashMap::new(),
    };
    let mut found = HashSet::new();
    for unit in units {
        let own = merging.of(unit);
        let chained = |&(mut beside, input): &(Merged, bool)| {
            beside.add(own);
            beside.chained(input)
        };
        if own != Merged::default() && rerun.get(unit).is_some_and(|read| read.iter().any(chained))
        {
            merging.apart.insert(unit.clone());
            found.insert(unit.clone());
        } else {
            merging.known.insert(unit.clone(), own);
        }
    }
    found
}

/// The units whose rows can come from a table that MySQL fills for the statement: a relation
/// that it stores (`every_row`: one that ends in that LIMIT), a window's, a LATERAL body or an
/// array's rows, which the unit reads itself or through relations that MySQL merges; and those
/// kept `apart`, which MySQL stores as they end in `KEPT_APART`.
pub(super) fn kept_rows(
    units: &[Unit],
    every_row: &HashSet<Unit>,
    apart: &HashMap<Unit, bool>,
) -> HashSet<Unit> {
    let mut found = HashSet::new();
    for unit in units {
        if apart.contains_key(unit)
            || (inputs_of(unit).iter()).any(|input| kept_input(input, &found, every_row))
        {
            found.insert(unit.clone());
        }
    }
    found
}

/// What a unit scans or joins.
fn inputs_of(unit: &Unit) -> Vec<Producer> {
    match unit {
        Unit::Join(join) => [&join.inputs.0, &join.inputs.1]
            .map(|input| input.producer.clone())
            .into(),
        _ => scan_input(unit).map(Producer::Unit).into_iter().collect(),
    }
}

/// Whether the rows of one input come from such a table; `kept` holds the units decided so far.
fn kept_input(input: &Producer, kept: &HashSet<Unit>, every_row: &HashSet<Unit>) -> bool {
    match input {
        Producer::Unit(input) => {
            let windowed = matches!(input, Unit::Row(body) if body.window.is_some());
            windowed
                || _inline_body(input)
                || kept.contains(input)
                || stored_rows(input, every_row.contains(input)).is_some()
        }
        Producer::Unnest(_) => true,
        Producer::Source(_) => false,
    }
}

impl RowBytes<'_> {
    /// Whether a unit, also an inline body, which `kept_rows` does not see, reads kept rows.
    pub(super) fn reads_kept(&self, unit: &Unit) -> bool {
        (inputs_of(unit).iter()).any(|input| self.reads_kept_input(input))
    }

    pub(super) fn reads_kept_input(&self, input: &Producer) -> bool {
        kept_input(input, &self.kept, &self.stored)
    }
}

/// The LATERAL bodies that MySQL keeps as tables of their own although the let has no LIMIT: a
/// column of them holds a field and the read of another relation. MySQL pushes conditions into
/// such a table, out of the sight of its JOIN, unless it has a LIMIT.
pub(super) fn unmerged_bodies(units: &[Unit]) -> HashSet<Unit> {
    let mut found = HashSet::new();
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        let Producer::Unit(body) = &join.inputs.1.producer else {
            continue;
        };
        let limit = matches!(body, Unit::Result(result) if result.limit.is_some());
        if !_inline_body(body) || limit {
            continue;
        }
        let mut level = Some(body.clone());
        while let Some(unit) = level {
            if let Unit::Row(row) = &unit {
                for column in &row.columns {
                    let RowColumn::Value(column) = column else {
                        continue;
                    };
                    let (mut field, mut read) = (false, false);
                    for node in rows::rendered_value_nodes(&column.value) {
                        read |= reads_subquery(&node);
                        field |= matches!(
                            node,
                            RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
                        );
                    }
                    if field && read {
                        found.insert(body.clone());
                    }
                }
            }
            level = _inline_reads(&unit).map(Unit::Row);
        }
    }
    found
}

/// What MySQL finds for a value of a row that is not there, whose columns are all NULL.
#[derive(Clone, Copy, PartialEq)]
enum Filled {
    Null,
    Other,
    /// It can fail to compute the value.
    Unknown,
}

/// The calls that are NULL where any argument is.
const STRICT_CALLS: &[&str] = &[
    "lower",
    "upper",
    "trim",
    "len",
    "substr",
    "replace",
    "lpad",
    "concat",
    "contains",
    "starts_with",
    "ends_with",
    "matches",
    "abs",
    "sign",
    "round",
    "date_of",
    "date_trunc",
    "add_months",
    "months_between",
    "year",
    "month",
    "day",
    "quarter",
    "weekday",
    "day_of_year",
    "iso_year",
    "iso_week",
    "hour",
    "minute",
    "second",
    "microsecond",
];

/// `Filled` of a value whose operands are read first, and whether Pietto's SQL can fail to compute
/// it for another row; `known` has both for the columns that are values.
fn filled(ast: &Ast, value: &RowValue, known: &HashMap<PlanRef, (Filled, bool)>) -> (Filled, bool) {
    use Filled::{Null, Other, Unknown};
    let operation = match value {
        RowValue::SQLStageReference(read) => {
            return (known.get(&read.column.terminal).copied()).unwrap_or((Null, false));
        }
        RowValue::SQLCapturedReference(read) if !rows::mysql_field_column(&read.column) => {
            return (Unknown, false);
        }
        value if reads_subquery(value) => return (Unknown, false),
        RowValue::SQLListOperation(_) => return (Unknown, false),
        RowValue::SQLOperation(operation) => operation,
        _ => return (Other, false),
    };
    let mut checked = raises_itself(ast, value);
    let mut parts = Vec::new();
    for part in &operation.operands {
        let (part, fails) = filled(ast, part, known);
        checked |= fails;
        parts.push(part);
    }
    let null = |at: usize| parts.get(at) == Some(&Null);
    let is_null = match operation.kind.as_str() {
        "sign" | "not" | "cast" | "arithmetic" | "comparison" => null(0) || null(1),
        "logical" => null(0) && null(1),
        "between" => null(0),
        // With no option it is written as a constant.
        "membership" => null(0) && parts.len() > 1,
        // One of a Date or a Timestamp is not NULL to MySQL's comparisons.
        "conditional" => {
            ["Int", "Float", "Decimal", "Text", "Bool"].contains(&&*operation.realization.tag)
                && null(0)
                && null(2)
        }
        "scalar_call" => match operation.original.callee_name() {
            Some("nullif") => null(0),
            name => name.is_some_and(|name| STRICT_CALLS.contains(&name)) && parts.contains(&Null),
        },
        _ => false,
    };
    let found = if parts.contains(&Unknown) {
        Unknown
    } else if is_null {
        Null
    } else if fails_itself(ast, value) {
        Unknown
    } else {
        Other
    };
    (found, checked)
}

/// `filled` of each value that a unit publishes, also of one that it passes on.
fn filled_columns(
    ast: &Ast,
    unit: &Unit,
    known: &HashMap<PlanRef, (Filled, bool)>,
) -> Vec<(PlanRef, (Filled, bool))> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    use AuthoredJoinKind as Kind;
    let mut found = Vec::new();
    let mut reading = |column: &StageColumn, read: &StageColumn| {
        let value = known.get(&read.terminal);
        found.extend(value.map(|value| (column.terminal.clone(), *value)));
    };
    match unit {
        Unit::Row(body) => {
            let mut values = Vec::new();
            for column in &body.columns {
                match column {
                    RowColumn::Carry(c) => reading(&c.column, &c.read),
                    RowColumn::Value(c) => match &c.value {
                        RowValue::SQLStageReference(r) => reading(&c.column, &r.column),
                        value => {
                            values.push((c.column.terminal.clone(), filled(ast, value, known)));
                        }
                    },
                    _ => {}
                }
            }
            found.extend(values);
        }
        Unit::Result(body) => {
            for column in &body.columns {
                if let R::ResultColumn(c) = column {
                    reading(&c.column, &c.read);
                }
            }
        }
        Unit::Join(body) => {
            let width = body.inputs.0.columns.len();
            for (position, column) in body.columns.iter().enumerate() {
                let extended = if position < width {
                    Kind::Right
                } else {
                    Kind::Left
                };
                if let JoinOutput::Column(c) = column
                    && body.kind() != extended
                {
                    reading(&c.column, &c.read);
                }
            }
        }
        Unit::Set(_) | Unit::Values(_) => {}
    }
    found
}

/// The values that an outer JOIN NULL-extends. MySQL computes one of a unit that it merges for
/// a missing row as for any other, and a constant one only once. Each that is not NULL there by
/// itself (`Filled`), and each of a FULL JOIN, whose test for NULL MySQL can compute before it has
/// read a row, stands under the port that reads it, with the first column of its input that is no
/// value and NULL in no other row, because the ON compares it or else as declared; an input
/// without such a column is in the set, as is one with a value for which Pietto's SQL can fail, since
/// no guard above the JOIN could tell a missing row; a LIMIT keeps its unit from a merge. The units of
/// `materialized` have such a LIMIT, and MySQL computes none of their values again.
pub(super) fn extended_values(
    ast: &Ast,
    units: &[Unit],
    extended: &HashSet<Unit>,
    materialized: &HashSet<Unit>,
) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
    use AuthoredJoinKind as Kind;
    let mut known = HashMap::new();
    for unit in units {
        // The body of a LATERAL let is none of the units: its levels, the innermost first.
        let mut levels = vec![unit.clone()];
        if let Unit::Join(join) = unit
            && let Producer::Unit(body) = &join.inputs.1.producer
            && _inline_body(body)
        {
            levels.push(body.clone());
            while let Some(inner) = levels.last().and_then(_inline_reads) {
                levels.push(Unit::Row(inner));
            }
        }
        for unit in levels.iter().rev() {
            if extended.contains(unit) && !materialized.contains(unit) {
                known.extend(filled_columns(ast, unit, &known));
            }
        }
    }
    let (mut markers, mut stored) = (HashMap::new(), HashSet::new());
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        let (left, right) = &join.inputs;
        let kept = match join.kind() {
            Kind::Left => vec![right],
            Kind::Right => vec![left],
            Kind::Full => vec![left, right],
            _ => continue,
        };
        // Only a FULL JOIN keeps a row of the side that its ON does not match.
        let matched = match join.kind() {
            Kind::Full => HashSet::new(),
            _ => {
                let predicate = join.predicate.as_ref();
                null_rejected_ports(ast, Kind::Inner, &join.equalities, predicate)
            }
        };
        for input in kept {
            let (mut values, mut compared, mut declared) = (Vec::new(), None, None);
            let mut checked = false;
            for (port, column) in input.ports.iter().zip(&input.columns) {
                let ReadColumn::StageColumn(column) = column else {
                    continue;
                };
                if let Some((value, fails)) = known.get(&column.terminal) {
                    if *value != Filled::Null || join.kind() == Kind::Full {
                        values.push(port.clone());
                    }
                    checked |= fails;
                } else if matched.contains(port) {
                    compared.get_or_insert(column.clone());
                } else if column.realization().nullable == BoolOrStr::Bool(false) {
                    declared.get_or_insert(column.clone());
                }
            }
            match (compared.or(declared), &input.producer) {
                (Some(marker), _) => {
                    markers.extend(values.into_iter().map(|port| (port, marker.clone())));
                }
                (None, Producer::Unit(unit))
                    if !values.is_empty() || checked && !_inline_body(unit) =>
                {
                    stored.insert(unit.clone());
                }
                _ => {}
            }
        }
    }
    (markers, stored)
}

#[cfg(test)]
mod tests {
    use super::STRICT_CALLS;
    use pietto_semantic::semantic::catalog::{BUILTIN_FUNCTIONS, SPECIAL_BUILTIN_FUNCTION_NAMES};

    #[test]
    fn each_function_of_the_registry_is_null_for_a_null_argument_or_named_here() {
        let names = BUILTIN_FUNCTIONS.keys().map(String::as_str);
        let mut others: Vec<_> = names
            .chain(SPECIAL_BUILTIN_FUNCTION_NAMES.iter().copied())
            .filter(|name| !STRICT_CALLS.contains(name))
            .collect();
        others.sort_unstable();
        assert_eq!(others, ["coalesce", "now", "nullif", "same_value"]);
    }
}
