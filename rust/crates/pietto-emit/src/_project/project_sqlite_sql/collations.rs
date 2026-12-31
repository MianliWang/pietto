//! Keep the indexes of an `or` that compares texts or times.
//!
//! SQLite 3.53.2 looks for no index in an `or` in which it sees a COLLATE, neither for one column
//! nor for each branch. It does not see the collation that a column brings from a subquery in FROM,
//! and it still reads the table of such a subquery through its own indexes. So the SQL reads the
//! inputs that such an `or` compares through a subquery that gives their texts the BINARY
//! collation, and writes no COLLATE after these.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// What the SQL of one SELECT leaves to the subqueries around its inputs.
#[derive(Default)]
pub(super) struct Collated {
    /// The fields that the SELECT reads of each input with a subquery, and whether each is a text.
    /// All of these bring the BINARY collation: SQLite looks up the one that the table declares for
    /// any other column of a subquery, and a connection can lack it.
    fields: BTreeMap<i64, BTreeMap<i64, bool>>,
    /// The comparisons whose sides change, by their subject. SQLite compares by the collation of the
    /// left one, and finds no row of the right input of a LEFT JOIN through a subquery. A column that
    /// a constant fixes stands on the right of an `==`: on the left SQLite 3.53.2 counts the constant
    /// twice, and can take its index before one that finds fewer rows. Where constants fix both, that
    /// of the later input does, and in an EXISTS its own one.
    turned: BTreeSet<Subject>,
    /// The comparisons in the `or`s, by their subject.
    within: BTreeSet<Subject>,
    /// The lists that stand for some of the `or`s ([`Or::list`]), by the subject of the `or`.
    lists: BTreeMap<Subject, SQLiteExpression>,
    /// Those with a column that brings no collation. Beside one that does and without a COLLATE,
    /// SQLite looks up the collation that the table declares for it.
    open: BTreeSet<Subject>,
    /// A check stands before a constant ([`late`]). SQLite carries the constant to other inputs
    /// through an equality without a COLLATE, and would skip the check for the rows that it does not
    /// find. So only the comparisons in the `or`s leave theirs out.
    late: bool,
}

impl Collated {
    /// The fields in the subquery around `input`.
    pub(super) fn input(&self, input: i64) -> Option<&BTreeMap<i64, bool>> {
        self.fields.get(&input)
    }

    /// Whether `value` needs no COLLATE in the comparison of the `subject`: it is a column that brings
    /// it, as each other column there does, or the comparison stands in one of the `or`s, whose values
    /// show no other collation.
    pub(super) fn by_bytes(&self, value: &SQLiteExpression, subject: Subject) -> bool {
        self.within(subject)
            || !self.late
                && !self.open.contains(&subject)
                && column(value).is_some_and(|column| self.brings(column))
    }

    /// Whether a check stands before a constant, also one in an `EXISTS`.
    pub(super) fn waits(&self) -> bool {
        self.late
    }

    /// Whether the comparison of the `subject` stands in one of the `or`s.
    pub(super) fn within(&self, subject: Subject) -> bool {
        self.within.contains(&subject)
    }

    /// The list that stands for the `or` of the `subject`.
    pub(super) fn list(&self, subject: Subject) -> Option<&SQLiteExpression> {
        self.lists.get(&subject)
    }

    fn brings(&self, column: &SQLiteColumn) -> bool {
        (self.input(column.input)).is_some_and(|fields| fields.get(&column.field) == Some(&true))
    }

    pub(super) fn turns(&self, subject: Subject) -> bool {
        self.turned.contains(&subject)
    }

    /// Adds what the parts of `test` need that `or` can change.
    fn add(&mut self, or: &Or<'_>, test: &SQLiteExpression) {
        for part in conjuncts(test) {
            if let Some(list) = or.list(part) {
                self.lists.insert(part.subject(), list);
                continue;
            }
            let mut or = or.clone();
            // One that compares only computed values needs no subquery, and an index can hold these.
            if is_or(part)
                && or.guarded(part)
                && or.clears(part)
                && (or.inputs.is_empty() && reads(part, &|_| true) || !finds(part).is_empty())
            {
                for input in or.inputs {
                    self.fields.entry(input).or_default();
                }
                self.turned.extend(or.turned);
                self.within.extend(or.within);
            }
        }
    }
}

fn is_or(node: &SQLiteExpression) -> bool {
    matches!(node, E::SQLiteLogical(n) if n.operator == "OR")
}

/// The two columns of a `==` of texts or times.
fn tied(test: &SQLiteExpression) -> Option<(&SQLiteColumn, &SQLiteColumn)> {
    match test {
        E::SQLiteComparison(n) if n.operator == "=" && n.collate => {
            column(&n.left).zip(column(&n.right))
        }
        _ => None,
    }
}

/// The column that `value` is, also behind a `+`, which leaves it its collation.
pub(super) fn column(value: &SQLiteExpression) -> Option<&SQLiteColumn> {
    match value {
        E::SQLiteColumn(column) if !column.converts() => Some(column),
        E::SQLiteScalar(n) if n.function == "positive" => n.arguments.first().and_then(column),
        _ => None,
    }
}

/// Whether `value` is a CAST of a value of the row, which gives the collation of a column on.
fn casts(value: &SQLiteExpression) -> bool {
    matches!(value, E::SQLiteScalar(n) if n.function == "cast_text" && reads(value, &|_| true))
}

/// The inputs whose rows SQLite can find by `test`: it compares a column with values that no column of
/// the same input gives. An `or` finds those of an input that each branch finds. A check in the right
/// operand makes a CASE of an `and` or an `or`, which finds none.
fn finds(test: &SQLiteExpression) -> BTreeSet<i64> {
    let pairs = match test {
        E::SQLiteLogical(n) if checked(&n.right) => return BTreeSet::new(),
        E::SQLiteLogical(n) if n.operator == "OR" => return &finds(&n.left) & &finds(&n.right),
        E::SQLiteLogical(n) => return &finds(&n.left) | &finds(&n.right),
        E::SQLiteComparison(n) if n.operator != "<>" => {
            vec![(&n.left, vec![&n.right]), (&n.right, vec![&n.left])]
        }
        E::SQLiteBetween(n) => vec![
            (&n.value, vec![&n.lower]),
            (&n.value, vec![&n.upper]),
            (&n.lower, vec![&n.value]),
            (&n.upper, vec![&n.value]),
        ],
        E::SQLiteMembership(n) if !n.negated => vec![(&n.value, n.options.iter().collect())],
        E::SQLiteRelationMembership(n) if !n.negated => vec![(&n.value, Vec::new())],
        E::SQLiteIsNull(n) if !n.negated => vec![(&n.operand, Vec::new())],
        E::SQLiteScalar(n) => match (n.function.as_str(), n.arguments.as_slice()) {
            ("same_value" | "like", [left, right]) => {
                vec![(left, vec![right]), (right, vec![left])]
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let own = |(value, others): (&SQLiteExpression, Vec<&SQLiteExpression>)| match value {
        E::SQLiteColumn(n)
            if !n.converts()
                && !others
                    .iter()
                    .any(|value| reads(value, &|other| other.input == n.input)) =>
        {
            Some(n.input)
        }
        _ => None,
    };
    pairs.into_iter().filter_map(own).collect()
}

/// One `or` of a condition, and what has to change for it to show SQLite no COLLATE.
#[derive(Clone)]
struct Or<'a> {
    ast: &'a SQLiteSelect,
    held: &'a [Contents],
    select: &'a SQLiteSelect,
    /// The JOINs that stand for an INNER one.
    narrow: &'a BTreeSet<usize>,
    /// The input of the EXISTS whose predicate holds the `or`, if a subquery may stand around it.
    exists: Option<i64>,
    /// The right input of the LEFT JOIN whose `on` holds it.
    kept: Option<i64>,
    /// The inputs whose columns have to bring the collation.
    inputs: BTreeSet<i64>,
    turned: BTreeSet<Subject>,
    within: BTreeSet<Subject>,
}

impl Or<'_> {
    /// Whether no check in one branch can meet a row of another. SQLite runs each branch by itself
    /// where indexes find the rows of all, and [`Renderer::kept`] guards only so many.
    fn guarded(&self, node: &SQLiteExpression) -> bool {
        branches(node).len() <= GUARDED_PARTS
            || !Holds::of(self.ast, self.select, self.held, node).check
    }

    /// The list that `node` is, an `or` of `==` alone over one text or time of the right input of the LEFT
    /// JOIN. SQLite would make one too, but compares that by the collation of the column. Beside a test of
    /// another column an index of both serves a list, where without statistics SQLite takes none for the
    /// branches of an `or`. Not with a check, which would then run for a row that an earlier part takes.
    fn list(&self, node: &SQLiteExpression) -> Option<SQLiteExpression> {
        let input = self.kept.filter(|_| is_or(node))?;
        let (mut found, mut options) = (None::<&Arc<SQLiteColumn>>, Vec::new());
        let mut parts = vec![node];
        while let Some(part) = parts.pop() {
            let (left, right) = match part {
                E::SQLiteLogical(n) if is_or(part) => {
                    parts.extend([&n.right, &n.left]);
                    continue;
                }
                E::SQLiteComparison(n) if tied(part).is_some() => (&n.left, &n.right),
                _ => return None,
            };
            let own = |side: &SQLiteExpression| reads(side, &|column| column.input == input);
            let (value, option) = match own(left) {
                true => (left, right),
                false => (right, left),
            };
            let E::SQLiteColumn(value) = value else {
                return None;
            };
            let same = found.is_none_or(|found| found.field == value.field);
            if value.input != input || own(option) || !same {
                return None;
            }
            found = Some(value);
            options.push(option.clone());
        }
        let checks = Holds::of(self.ast, self.select, self.held, node).check;
        let value = E::SQLiteColumn(Arc::clone(found.filter(|_| !checks)?));
        Some(E::SQLiteMembership(Arc::new(SQLiteMembership {
            value,
            options,
            negated: false,
            collate: true,
            subject: node.subject(),
        })))
    }

    /// Whether a subquery may stand around `input`. On the right side of a LEFT JOIN the JOIN would
    /// find no row by a text that comes from one. SQLite gives a column named TRUE or FALSE another
    /// name there.
    fn free(&self, input: i64) -> bool {
        let Ok(at) = usize::try_from(input) else {
            return false;
        };
        let open = match at.checked_sub(1).map(|join| self.select.joins.get(join)) {
            None => true,
            Some(Some(join)) => {
                !outer(join, at, self.narrow)
                    || !self.select.distinct_rows()
                        && !(join.on.iter().flat_map(super::columns))
                            .any(|own| own.0 == input && self.select.texts.contains(&own))
            }
            Some(None) => self.exists == Some(input),
        };
        let inputs = self.select.inputs();
        let kept = |names: &&[String]| !names.iter().any(|name| is_truth_word(name));
        open && inputs.get(at).is_some_and(kept)
    }

    /// Whether `value` gives a comparison no collation but BINARY: a column of an input around which
    /// a subquery may stand, or a computed value, which has none.
    fn takes(&mut self, value: &SQLiteExpression) -> bool {
        let Some(column) = column(value) else {
            return self.clears(value);
        };
        let free = self.free(column.input);
        if free {
            self.inputs.insert(column.input);
        }
        free
    }

    /// Whether no COLLATE of `node` has to stay.
    fn clears(&mut self, node: &SQLiteExpression) -> bool {
        let kept = self.kept;
        let of_kept =
            |value: &SQLiteExpression| column(value).is_some_and(|n| Some(n.input) == kept);
        // The two sides of a comparison.
        let pair = match node {
            E::SQLiteComparison(n) if n.collate => Some((&n.left, &n.right)),
            E::SQLiteScalar(n) if n.text && n.function == "same_value" => {
                Some((&n.arguments[0], &n.arguments[1]))
            }
            _ => None,
        };
        if let Some((left, right)) = pair
            && (of_kept(left) || of_kept(right))
        {
            let other = if of_kept(left) { right } else { left };
            if of_kept(left) {
                self.turned.insert(node.subject());
            }
            self.within.insert(node.subject());
            return column(other).is_some() && self.takes(other);
        }
        let compared: Vec<_> = match node {
            E::SQLiteComparison(n) if n.collate => vec![&n.left, &n.right],
            E::SQLiteBetween(n) if n.collate && of_kept(&n.value) => {
                self.turned.insert(n.subject);
                self.within.insert(n.subject);
                return [&n.lower, &n.upper]
                    .into_iter()
                    .all(|bound| column(bound).is_some() && self.takes(bound));
            }
            E::SQLiteBetween(n) if n.collate => vec![&n.value, &n.lower, &n.upper],
            E::SQLiteMembership(n) if n.collate => {
                std::iter::once(&n.value).chain(&n.options).collect()
            }
            // Beside a computed value the SQL names the collation after the column of the list,
            // where SQLite does not see it.
            E::SQLiteRelationMembership(n) if n.collate => vec![&n.value],
            E::SQLiteScalar(n)
                if n.text && matches!(n.function.as_str(), "same_value" | "nullif") =>
            {
                n.arguments.iter().collect()
            }
            // GLOB compares by bytes, whatever collation its operand has.
            E::SQLiteScalar(n) if matches!(n.function.as_str(), "like" | "not like") => {
                self.within.insert(n.subject);
                return self.clears(&n.arguments[0]);
            }
            // Its predicate is no part of this `or`.
            E::SQLiteExists(_) | E::SQLiteRelationScalar(_) => return true,
            _ => {
                let stays = match node {
                    E::SQLiteAggregate(n) => n.collate,
                    E::SQLiteWindow(n) => n.collate,
                    _ => writes_again(node, &|n| recomputed(self.ast, self.select, n)),
                };
                return !stays && _children(node).iter().all(|child| self.clears(child));
            }
        };
        self.within.insert(node.subject());
        // The first of them that has a collation decides.
        let mut decide = (compared.iter()).filter(|value| column(value).is_some() || casts(value));
        !decide.next().is_some_and(|value| casts(value))
            && !matches!(node, E::SQLiteBetween(n) if casts(&n.upper))
            && compared.into_iter().all(|value| self.takes(value))
    }
}

/// Whether a check stands before one of `parts` that finds rows of one input by values that read no
/// row. It does before the first of them where `failing`.
fn late<'a>(
    parts: impl Iterator<Item = &'a SQLiteExpression>,
    mut failing: bool,
    check: &impl Fn(&SQLiteExpression) -> bool,
) -> bool {
    for part in parts {
        if failing && !finds(part).is_empty() && rows(part).len() == 1 {
            return true;
        }
        if (predicates(part).iter()).any(|test| late(conjuncts(test).into_iter(), failing, check)) {
            return true;
        }
        failing |= check(part);
    }
    false
}

/// The columns of the row that `node` reads, without those of a relation that it reads as a whole.
fn rows(node: &SQLiteExpression) -> Reads {
    match node {
        E::SQLiteColumn(column) => [(column.input, column.field)].into(),
        E::SQLiteRelationMembership(n) => rows(&n.value),
        E::SQLiteRelationScalar(_) => Reads::new(),
        _ => _children(node).iter().flat_map(rows).collect(),
    }
}

/// The predicates of the outermost EXISTS in `node`.
fn predicates(node: &SQLiteExpression) -> Vec<SQLiteExpression> {
    match node {
        E::SQLiteExists(n) => n.predicate.iter().cloned().collect(),
        _ => _children(node).iter().flat_map(predicates).collect(),
    }
}

/// Whether a test of the statement that can fail reads a text or a time. SQLite writes a constant
/// that stands beside a bare column into the other tests of the column, and runs one of these that
/// reads no other column before any row. It does so within one WHERE, so an `any(...)` in an output of
/// the statement counts for itself alone. The set holds those of which it is true.
pub(super) fn risky(ast: &SQLiteSelect, held: &[Contents]) -> (bool, BTreeSet<Subject>) {
    let last = ast.relations.len();
    let mut tests = Vec::new();
    for (at, select) in ast.selects().enumerate() {
        let on = select.joins.iter().filter_map(|join| join.on.clone());
        let own = on
            .chain(select.r#where.clone())
            .chain(select.having.clone());
        tests.extend(own.map(|test| (at, test)));
        // A reader can take the outputs of a relation into its tests.
        if at < last {
            let shown: Vec<_> = select.roots().iter().flat_map(predicates).collect();
            tests.extend(shown.into_iter().map(|test| (at, test)));
        }
    }
    let keys = ast.group_by.iter().chain(&ast.order_by);
    let mut open: Vec<_> = (ast.results.iter().map(|result| result.value.clone()))
        .chain(keys.map(|key| key.value.clone()))
        .collect();
    let mut shown = BTreeSet::new();
    while let Some(node) = open.pop() {
        let E::SQLiteExists(n) = &node else {
            open.extend(_children(&node));
            continue;
        };
        let test = n
            .predicate
            .iter()
            .map(|test| (last, test.clone()))
            .collect();
        if fails_by_text(ast, held, test) {
            shown.insert(n.subject);
        }
    }
    (fails_by_text(ast, held, tests), shown)
}

/// Whether one of `tests`, each with the place of its SELECT, can fail and reads a text or a time.
fn fails_by_text(
    ast: &SQLiteSelect,
    held: &[Contents],
    mut tests: Vec<(usize, SQLiteExpression)>,
) -> bool {
    let selects: Vec<_> = ast.selects().collect();
    let mut open = Vec::new();
    while let Some((at, test)) = tests.pop() {
        tests.extend(predicates(&test).into_iter().map(|test| (at, test)));
        for part in conjuncts(&test) {
            if checked(part) || Holds::of(ast, selects[at], held, part).check {
                open.extend(super::columns(part).into_iter().map(|column| (at, column)));
            }
        }
    }
    let mut seen = BTreeSet::new();
    while let Some((at, column)) = open.pop() {
        let Some(select) = selects.get(at).filter(|_| seen.insert((at, column))) else {
            continue;
        };
        if select.texts.contains(&column) {
            return true;
        }
        // A value that a relation computes stands for the columns in it.
        let (input, field) = column;
        let below = (usize::try_from(input).ok()).and_then(|input| select.reads.get(&input));
        if let Some(below) = below
            && let Ok(field) = usize::try_from(field)
            && let Some(result) = ast.relations[*below].select.results.get(field)
        {
            open.extend(
                super::columns(&result.value)
                    .into_iter()
                    .map(|column| (*below, column)),
            );
        }
    }
    false
}

/// Which relations SQLite writes in where a JOIN can leave them without a row: into the right side of a
/// LEFT JOIN, the left side of a RIGHT or FULL one, or the right side of a FULL one of which it makes a
/// LEFT one. There it finds no row by a column that comes from a subquery, not even that of the JOIN.
fn right(ast: &SQLiteSelect, stored: &[bool], narrow: &[BTreeSet<usize>]) -> Vec<bool> {
    let selects: Vec<_> = ast.selects().collect();
    let mut found = vec![false; selects.len()];
    // A relation stands before its reader.
    for (at, select) in selects.into_iter().enumerate().rev() {
        let needs = select.r#where.as_ref().map_or_else(BTreeSet::new, |test| {
            planning::needed(test, false, &mut |column, _| BTreeSet::from([column.input]))
        });
        for (input, below) in &select.reads {
            let relation = &ast.relations[*below].select;
            let open = |(place, join): (usize, &Arc<SQLiteJoin>)| {
                !narrow[at].contains(&place)
                    && match join.kind.as_str() {
                        "LEFT" => place == *input,
                        "RIGHT" => place > *input,
                        // SQLite makes a LEFT one of it where the WHERE needs an earlier input.
                        "FULL" if place == *input => needs.iter().any(|need| *need < count(place)),
                        "FULL" => place > *input,
                        _ => false,
                    }
            };
            found[*below] |= !stored[*below]
                && relation.row_wise()
                && relation.joins.is_empty()
                && (found[at] || !select.distinct_rows() && (1..).zip(&select.joins).any(open));
        }
    }
    found
}

/// Whether `join` gives a row where its right input `at` has none.
fn outer(join: &SQLiteJoin, at: usize, narrow: &BTreeSet<usize>) -> bool {
    join.kind == "LEFT" && !narrow.contains(&at)
}

/// Those of each SELECT of `ast`. A subquery around the input of an EXISTS keeps SQLite from making a
/// JOIN of it, so where it can, none stands there beside an equality that finds its rows by a value of
/// the row around it. A SELECT with a RIGHT or FULL JOIN keeps its text: SQLite computes a subquery
/// around the right input of one first.
pub(super) fn collated(
    ast: &SQLiteSelect,
    held: &[Contents],
    stored: &[bool],
    narrow: &[BTreeSet<usize>],
    (risky, shown): (bool, &BTreeSet<Subject>),
) -> Vec<Collated> {
    let right = right(ast, stored, narrow);
    // The outputs that are a test of a reader, itself or through others.
    let mut filters = BTreeSet::new();
    let selects: Vec<_> = ast.selects().collect();
    for (at, select) in selects.into_iter().enumerate().rev() {
        let on = select.joins.iter().filter_map(|join| join.on.as_ref());
        let outputs = (select.results.iter().enumerate())
            .filter(|(field, _)| filters.contains(&(at, *field)))
            .map(|(_, result)| &result.value);
        let tests = on.chain(&select.r#where).flat_map(conjuncts).chain(outputs);
        let tested: Vec<_> = tests
            .filter_map(|test| match test {
                E::SQLiteColumn(column) => select.relation_column(column),
                _ => None,
            })
            .collect();
        filters.extend(tested);
    }
    let of = |((at, select), narrow): ((usize, &SQLiteSelect), &BTreeSet<usize>)| {
        let mut found = Collated::default();
        let fixed =
            |join: &Arc<SQLiteJoin>| join.asof() || matches!(join.kind.as_str(), "RIGHT" | "FULL");
        if right[at] || select.set.is_some() || select.joins.iter().any(fixed) {
            return found;
        }
        let or = |exists, kept| Or {
            ast,
            held,
            select,
            narrow,
            exists,
            kept,
            inputs: BTreeSet::new(),
            turned: BTreeSet::new(),
            within: BTreeSet::new(),
        };
        let outputs = (select.results.iter().enumerate())
            .filter(|(field, _)| filters.contains(&(at, *field)))
            .map(|(_, result)| &result.value);
        for test in select.r#where.iter().chain(&select.having).chain(outputs) {
            found.add(&or(None, None), test);
        }
        for (input, join) in (1..).zip(&select.joins) {
            if let Some(on) = &join.on {
                let kept = outer(join, input, narrow).then_some(count(input));
                found.add(&or(None, kept), on);
            }
        }
        // Each with whether SQLite makes a JOIN of it if it is an EXISTS.
        let mut open: Vec<_> = (select.roots().into_iter())
            .map(|root| (Some(&root) == select.r#where.as_ref(), root))
            .collect();
        while let Some((joins, node)) = open.pop() {
            let mut below = joins && matches!(&node, E::SQLiteLogical(n) if n.operator == "AND");
            if let E::SQLiteExists(n) = &node
                && let Some(predicate) = &n.predicate
            {
                let equal = |(column, value): (&SQLiteColumn, &SQLiteExpression)| {
                    column.input == n.input
                        && !column.converts()
                        && reads(value, &|_| true)
                        && !reads(value, &|other| other.input == n.input)
                };
                let alone = (conjuncts(predicate).into_iter())
                    .all(|part| !equated(part).into_iter().any(equal));
                // It makes none of one over a relation.
                let relation =
                    usize::try_from(n.input).is_ok_and(|input| select.reads.contains_key(&input));
                let open = (alone || !joins || relation).then_some(n.input);
                found.add(&or(open, None), predicate);
                below = true;
            }
            open.extend((_children(&node).into_iter()).map(|child| (below, child)));
        }
        let ons = |keeps: bool| {
            (1..)
                .zip(&select.joins)
                .filter(move |(at, join)| keeps || !outer(join, *at, narrow))
                .filter_map(|(_, join)| join.on.as_ref())
        };
        let parts = |keeps| {
            (select.r#where.iter())
                .chain(ons(keeps))
                .flat_map(conjuncts)
        };
        if !found.fields.is_empty() {
            // SQLite 3.53.2 derives no other `==` from one that shows a COLLATE. So an input that a
            // `==` ties to one with a subquery gets one too.
            loop {
                let more: Vec<_> = parts(true)
                    .filter_map(tied)
                    .flat_map(|(left, right)| {
                        [(left.input, right.input), (right.input, left.input)]
                    })
                    .filter(|(has, lacks)| {
                        found.fields.contains_key(has)
                            && !found.fields.contains_key(lacks)
                            && or(None, None).free(*lacks)
                    })
                    .collect();
                if more.is_empty() {
                    break;
                }
                (found.fields).extend(more.into_iter().map(|(_, input)| (input, BTreeMap::new())));
            }
            for (input, field) in select.roots().iter().flat_map(super::columns) {
                if let Some(fields) = found.fields.get_mut(&input) {
                    fields.insert(field, select.texts.contains(&(input, field)));
                }
            }
            let mut nodes = select.roots();
            while let Some(node) = nodes.pop() {
                let open = |value: &SQLiteExpression| {
                    column(value).is_some_and(|column| {
                        select.texts.contains(&(column.input, column.field))
                            && !found.brings(column)
                    })
                };
                let compared = match &node {
                    E::SQLiteComparison(_) | E::SQLiteBetween(_) | E::SQLiteMembership(_) => true,
                    E::SQLiteScalar(n) => n.function == "same_value",
                    _ => false,
                };
                if compared && _children(&node).iter().any(open) {
                    found.open.insert(node.subject());
                }
                nodes.extend(_children(&node));
            }
        }
        // SQLite carries no constant from or into the `on` of a JOIN that keeps rows without a
        // partner.
        let fixes = |part: &SQLiteExpression| match constant(part) {
            Some((E::SQLiteColumn(column), _, true)) => Some((column.input, column.field)),
            _ => None,
        };
        let fixed: BTreeSet<_> = parts(false).filter_map(fixes).collect();
        if !found.fields.is_empty() || !fixed.is_empty() {
            let check =
                |test: &SQLiteExpression| checked(test) || Holds::of(ast, select, held, test).check;
            // As [`Renderer::arm`] takes them: the WHERE before each `on`.
            let below = select.below().any(|below| held[*below].fails);
            let first = below || select.r#where.as_ref().is_some_and(check);
            found.late = late(ons(true).flat_map(conjuncts), first, &check)
                || late(select.r#where.iter().flat_map(conjuncts), below, &check);
        }
        for part in parts(false).filter(|_| !risky && !found.late) {
            if let Some((left, right)) = tied(part)
                && left.input != right.input
                && !found.brings(left)
                && fixed.contains(&(left.input, left.field))
                && (left.input > right.input || !fixed.contains(&(right.input, right.field)))
            {
                found.turned.insert(part.subject());
            }
        }
        let mut nodes: Vec<_> = (select.roots().into_iter())
            .map(|root| (risky, root))
            .collect();
        while let Some((mut risky, node)) = nodes.pop() {
            risky |= matches!(&node, E::SQLiteExists(n) if shown.contains(&n.subject));
            if let E::SQLiteExists(n) = &node
                && let Some(predicate) = &n.predicate
                && !(risky || found.late || checked(predicate))
            {
                let parts = conjuncts(predicate);
                let fixed: BTreeSet<_> = parts.iter().filter_map(|part| fixes(part)).collect();
                for part in parts {
                    if let Some((left, right)) = tied(part)
                        && left.input == n.input
                        && right.input != n.input
                        && !found.brings(left)
                        && fixed.contains(&(left.input, left.field))
                    {
                        found.turned.insert(part.subject());
                    }
                }
            }
            nodes.extend((_children(&node).into_iter()).map(|child| (risky, child)));
        }
        found
    };
    ast.selects().enumerate().zip(narrow).map(of).collect()
}
