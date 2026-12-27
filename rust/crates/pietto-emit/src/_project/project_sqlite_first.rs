//! native: the tests of a project's SQLite statement that its SQL makes earlier than the query, as
//! SQLite does not do it by itself.
//!
//! - A test of a WHERE that reads only the rows before an asof JOIN also leaves them out of the
//!   window that finds the latest rows, where it looks for few: `asof_tests`. One of a later query
//!   goes into the query of that JOIN first.
//! - An `or` over more than one input gives each input the tests that its branches make of that
//!   input alone, and has those of two inputs that all of them share beside it: `factored`. SQLite
//!   finds no row by a test inside an `or` of several inputs.
//!
//! None does so in a statement with a test that can fail, by itself or by a value that it reads
//! (`settled`): SQLite could then run that one for a row that another test leaves out. The tree of the artifact keeps the query's own places, and the renderer writes this one.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pietto_sql::sql::early_tests::COUNTS;

use super::project_sqlite_sql::{
    _children, SQLiteExpression as E, SQLiteLogical, SQLiteScalar, SQLiteSelect, aggregated,
    chained_depth, checked, condition_text, merged_depth, recomputed, subquery,
};

/// The levels of SQLite's 1,000 up to which a statement may grow by these tests.
const DEEP: i64 = 400;

/// Whether each output of each relation of a statement has a value for every row, whatever row a test
/// leaves out below.
type Certain = Vec<Vec<bool>>;

fn certain(ast: &SQLiteSelect) -> Certain {
    let mut all = Certain::new();
    for relation in &ast.relations {
        let select = &relation.select;
        let outputs = (select.results.iter())
            .map(|result| sure(select, &result.value, &all))
            .collect();
        all.push(outputs);
    }
    all
}

/// Whether `node`, over the inputs of `select`, cannot fail, and nor can a value of a relation that it
/// reads. An aggregate and a window have computed theirs before any test of them.
fn sure(select: &SQLiteSelect, node: &E, certain: &Certain) -> bool {
    let mut open = vec![node.clone()];
    while let Some(node) = open.pop() {
        match &node {
            E::SQLiteColumn(column) => {
                let input = usize::try_from(column.input).ok();
                let read = input.and_then(|input| certain.get(*select.reads.get(&input)?));
                let field = usize::try_from(column.field).ok();
                if read.is_some_and(|read| {
                    !field.is_some_and(|field| read.get(field).copied().unwrap_or(false))
                }) {
                    return false;
                }
            }
            E::SQLiteAggregate(_) | E::SQLiteWindow(_) => {}
            _ => open.extend(_children(&node)),
        }
    }
    !checked(node)
}

/// Whether a test can run earlier in a statement, and no row fails it that did not: no test in it can
/// fail, one of an `any(...)` in a value too, and nor can a value of a relation that it reads beside
/// its first rows. SQLite looks up a key
/// that is tested for a constant by that constant in the other relations too: after a move it can
/// compute what it had left out.
pub(super) fn settled(ast: &SQLiteSelect) -> bool {
    if ast.selects().all(|select| select.joins.is_empty()) {
        return false; // and none can
    }
    let certain = certain(ast);
    let tests = |select: &SQLiteSelect| {
        (select.joins.iter().filter_map(|join| join.on.as_ref()))
            .chain(&select.r#where)
            .chain(&select.having)
            .all(|test| sure(select, test, &certain))
            && every(select.roots(), |node| {
                !matches!(node, E::SQLiteExists(_)) || sure(select, node, &certain)
            })
    };
    let mut beside = vec![true; ast.relations.len()];
    let reads = reads(ast);
    let mut next = ast.reads.get(&0).copied();
    while let Some(at) = next.filter(|at| reads[*at] == 1) {
        beside[at] = false;
        next = ast.relations[at].select.reads.get(&0).copied();
    }
    let values = |select: &SQLiteSelect| {
        let roots = select.roots();
        !roots.iter().any(checked)
            && every(roots, |node| {
                let function = match node {
                    E::SQLiteAggregate(node) => Some(&node.function),
                    E::SQLiteWindow(node) => Some(&node.function),
                    _ => None,
                };
                function.is_none_or(|name| {
                    COUNTS.contains(&name.as_str()) && !_children(node).iter().any(checked)
                })
            })
    };
    ast.selects().all(tests)
        && (ast.relations.iter().zip(beside)).all(|(item, beside)| !beside || values(&item.select))
}

/// Whether `holds` for each of these values and of those that they hold.
fn every(mut open: Vec<E>, holds: impl Fn(&E) -> bool) -> bool {
    while let Some(node) = open.pop() {
        if !holds(&node) {
            return false;
        }
        open.extend(_children(&node));
    }
    true
}

/// How many inputs read each relation.
fn reads(ast: &SQLiteSelect) -> Vec<usize> {
    let mut reads = vec![0; ast.relations.len()];
    for relation in ast.selects().flat_map(|select| select.reads.values()) {
        reads[*relation] += 1;
    }
    reads
}

/// The statement with these tests, None where it has none. It is one that is `settled`.
pub(super) fn tests_first(ast: &SQLiteSelect) -> Option<SQLiteSelect> {
    let mut first = ast.clone();
    let mut changed = moved(&mut first);
    for at in 0..=ast.relations.len() {
        changed |= split(&mut first, at);
    }
    let deepest = || (first.selects().map(merged_depth)).fold(chained_depth(&first), i64::max);
    (changed && deepest() <= DEEP).then_some(first)
}

/// The tests in the WHERE of `select` that read only the inputs before its asof JOIN `alias`, whose
/// window needs no other row, as the reads of the window write them: all where one `finds_few`, else
/// those that `help` it. A RIGHT or FULL JOIN after it also returns rows without these inputs.
pub(super) fn asof_tests(select: &SQLiteSelect, alias: usize) -> Vec<E> {
    if select
        .joins
        .iter()
        .skip(alias)
        .any(|join| extends(&join.kind))
    {
        return Vec::new();
    }
    let tests: Vec<_> = (select.r#where.iter().flat_map(|test| parts(test, "AND")))
        .filter(|test| inputs(select, test).is_some_and(|read| before(&read, alias)))
        .collect();
    let few = tests.iter().any(|test| finds_few(test));
    (tests.into_iter())
        .filter(|test| few || helps(select, alias, test))
        .map(unsought)
        .collect()
}

/// Whether the window of the asof JOIN `alias` of `select` gains by a test of the rows before it that
/// most of them can pass: one of columns that the window reads. These SQLite takes from an index
/// that has them all, and for another column it fetches each row from the table, which costs more
/// than such a test saves, but beside one that `finds_few`. Its read of the distinct keys leaves out
/// a LEFT JOIN whose table no later JOIN there reads, and with it the columns that this one compares.
fn helps(select: &SQLiteSelect, alias: usize, test: &E) -> bool {
    let mut read = BTreeSet::new();
    for (at, join) in select.joins.iter().enumerate().take(alias).rev() {
        let mut inputs = read.iter().map(|(input, _)| *input);
        if join.asof() || join.kind != "LEFT" || inputs.any(|input| input == at as i64 + 1) {
            read.extend(join.on.iter().flat_map(columns));
            read.extend((join.latest.iter()).map(|test| (test.earlier.input, test.earlier.field)));
        }
    }
    columns(test).is_subset(&read)
}

/// Whether a test looks for given values or for rows of another table. Most rows can pass any other.
fn finds_few(test: &E) -> bool {
    match test {
        E::SQLiteComparison(n) => n.operator == "=",
        E::SQLiteMembership(n) => !n.negated,
        E::SQLiteExists(_) => true,
        E::SQLiteLogical(n) if n.operator == "OR" => finds_few(&n.left) && finds_few(&n.right),
        E::SQLiteLogical(n) => finds_few(&n.left) || finds_few(&n.right),
        _ => false,
    }
}

/// The columns that a value reads, each by its input and its field.
fn columns(node: &E) -> BTreeSet<(i64, i64)> {
    let (mut found, mut open) = (BTreeSet::new(), vec![node.clone()]);
    while let Some(node) = open.pop() {
        if let E::SQLiteColumn(column) = &node {
            found.insert((column.input, column.field));
        }
        open.extend(_children(&node));
    }
    found
}

/// `test` with a `+` before each column that it compares with a bound, by which SQLite looks up no
/// row. It takes a range for few rows, and where most pass it looks each of these up by an index,
/// which costs more than to read them all.
fn unsought(test: &E) -> E {
    let apart = |side: &E| match side {
        E::SQLiteColumn(column) => E::SQLiteScalar(Arc::new(SQLiteScalar {
            function: "positive".to_owned(),
            arguments: vec![side.clone()],
            text: false,
            subject: column.subject,
        })),
        _ => side.clone(),
    };
    match test {
        E::SQLiteComparison(n) if !matches!(&*n.operator, "=" | "<>") => {
            let mut n = (**n).clone();
            (n.left, n.right) = (apart(&n.left), apart(&n.right));
            E::SQLiteComparison(Arc::new(n))
        }
        E::SQLiteBetween(n) => {
            let mut n = (**n).clone();
            n.value = apart(&n.value);
            E::SQLiteBetween(Arc::new(n))
        }
        E::SQLiteLogical(n) => {
            let mut n = (**n).clone();
            (n.left, n.right) = (unsought(&n.left), unsought(&n.right));
            E::SQLiteLogical(Arc::new(n))
        }
        E::SQLiteNot(n) => {
            let mut n = (**n).clone();
            n.operand = unsought(&n.operand);
            E::SQLiteNot(Arc::new(n))
        }
        _ => test.clone(),
    }
}

fn extends(kind: &str) -> bool {
    matches!(kind, "RIGHT" | "FULL")
}

fn before(read: &BTreeSet<i64>, alias: usize) -> bool {
    !read.is_empty()
        && read
            .iter()
            .all(|input| usize::try_from(*input).is_ok_and(|n| n < alias))
}

/// The operands of a chain of one operator, in their order.
fn parts<'e>(node: &'e E, operator: &str) -> Vec<&'e E> {
    let (mut found, mut pending) = (Vec::new(), vec![node]);
    while let Some(node) = pending.pop() {
        match node {
            E::SQLiteLogical(n) if n.operator == operator => pending.extend([&n.right, &n.left]),
            _ => found.push(node),
        }
    }
    found
}

fn chain(items: impl IntoIterator<Item = E>, operator: &str) -> Option<E> {
    items.into_iter().reduce(|left, right| {
        E::SQLiteLogical(Arc::new(SQLiteLogical {
            operator: operator.to_owned(),
            subject: right.subject(),
            left,
            right,
        }))
    })
}

/// The FROM and JOIN inputs that a test reads, None for one that can fail or that totals rows. The
/// rows of a relation that a subquery of it reads can fail.
fn inputs(select: &SQLiteSelect, test: &E) -> Option<BTreeSet<i64>> {
    if checked(test) || aggregated(test) {
        return None;
    }
    let mut found = BTreeSet::new();
    let mut open = vec![test.clone()];
    while let Some(node) = open.pop() {
        let nested = match &node {
            E::SQLiteExists(n) => Some(n.input),
            E::SQLiteRelationMembership(n) => Some(n.column.input),
            E::SQLiteRelationScalar(n) => Some(n.column.input),
            _ => None,
        };
        if nested.is_some_and(|input| {
            usize::try_from(input).is_ok_and(|input| select.reads.contains_key(&input))
        }) {
            return None;
        }
        if let E::SQLiteColumn(column) = &node
            && usize::try_from(column.input).is_ok_and(|n| n <= select.joins.len())
        {
            found.insert(column.input);
        }
        open.extend(_children(&node));
    }
    Some(found)
}

/// The SELECT at a place in rendering order, the statement's own last.
fn select(ast: &SQLiteSelect, at: usize) -> &SQLiteSelect {
    ast.relations
        .get(at)
        .map_or(ast, |relation| &relation.select)
}

fn select_mut(ast: &mut SQLiteSelect, at: usize) -> &mut SQLiteSelect {
    if at < ast.relations.len() {
        &mut ast.relations[at].select
    } else {
        ast
    }
}

/// Moves each test of a WHERE that reads only the FROM input to the relation below whose asof JOIN
/// needs only the rows that pass it.
fn moved(ast: &mut SQLiteSelect) -> bool {
    let reads = reads(ast);
    // The relations that a test can enter, each after the one below it: an asof JOIN is there or
    // below. Nothing else reads one, and each of its rows is one of its inputs.
    let mut open = vec![false; ast.relations.len()];
    for (at, relation) in ast.relations.iter().enumerate() {
        let select = &relation.select;
        let below = select.reads.get(&0).is_some_and(|below| open[*below]);
        open[at] = reads[at] == 1
            && select.row_wise()
            && !select.joins.iter().any(|join| extends(&join.kind))
            && (below || select.joins.iter().any(|join| join.asof()));
    }
    let mut arrived: BTreeMap<usize, Vec<E>> = BTreeMap::new();
    for at in (0..=ast.relations.len()).rev() {
        let reader = select(ast, at);
        let Some(relation) = reader.reads.get(&0).copied().filter(|below| open[*below]) else {
            continue;
        };
        if reader.joins.iter().any(|join| extends(&join.kind)) {
            continue;
        }
        let (mut stay, mut found) = (Vec::new(), BTreeMap::<usize, Vec<E>>::new());
        let tests: Vec<_> = (reader.r#where.iter())
            .flat_map(|test| parts(test, "AND"))
            .collect();
        let alone = |test: &E| inputs(reader, test).is_some_and(|read| before(&read, 1));
        let few: BTreeSet<_> = (tests.iter())
            .filter(|test| finds_few(test) && alone(test))
            .filter_map(|test| Some(landed(ast, &open, relation, test, |_| true)?.0))
            .collect();
        for test in tests {
            let few = |at| few.contains(&at);
            let place = alone(test).then(|| landed(ast, &open, relation, test, few));
            match place.flatten() {
                Some((below, test)) => found.entry(below).or_default().push(test),
                None => stay.push(test.clone()),
            }
        }
        if found.is_empty() {
            continue;
        }
        select_mut(ast, at).r#where = chain(stay, "AND");
        for (below, tests) in found {
            arrived.entry(below).or_default().splice(0..0, tests);
        }
    }
    let changed = !arrived.is_empty();
    for (at, mut tests) in arrived {
        let below = select_mut(ast, at);
        let own = below.r#where.take();
        tests.extend((own.iter()).flat_map(|own| parts(own, "AND")).cloned());
        below.r#where = chain(tests, "AND");
    }
    changed
}

/// Where a test of the columns of a relation can go, and the test there: into the lowest of the
/// `open` relations that has it before its asof JOIN and gains by it. Each does where another test of
/// a `few` goes there too.
fn landed(
    ast: &SQLiteSelect,
    open: &[bool],
    relation: usize,
    test: &E,
    few: impl Fn(usize) -> bool,
) -> Option<(usize, E)> {
    let (mut next, mut test, mut place) = (Some(relation), test.clone(), None);
    while let Some(at) = next.filter(|at| open[*at]) {
        let below = &ast.relations[at].select;
        let Some(lower) = read_below(&test, below) else {
            break;
        };
        test = lower;
        let Some(read) = inputs(below, &test) else {
            break;
        };
        if let Some(asof) = below.joins.iter().position(|join| join.asof())
            && before(&read, asof + 1)
            && (few(at) || helps(below, asof + 1, &test))
        {
            place = Some((at, test.clone()));
        }
        next = below.reads.get(&0).copied().filter(|_| before(&read, 1));
    }
    place
}

/// The test of a relation's columns over what `select`, its SELECT, reads for them: None where it is
/// more than a column, and for a test of a kind that is not one of a few plain ones.
fn read_below(test: &E, select: &SQLiteSelect) -> Option<E> {
    let below = |node: &E| read_below(node, select);
    let all = |nodes: &[E]| nodes.iter().map(below).collect::<Option<Vec<E>>>();
    Some(match test {
        E::SQLiteColumn(column) => {
            let value = &select
                .results
                .get(usize::try_from(column.field).ok()?)?
                .value;
            match value {
                E::SQLiteColumn(_) if column.units.is_none() && column.average.is_none() => {
                    value.clone()
                }
                _ => return None,
            }
        }
        E::SQLiteLiteral(_) | E::SQLiteParameter(_) => test.clone(),
        E::SQLiteComparison(n) => {
            let mut n = (**n).clone();
            (n.left, n.right) = (below(&n.left)?, below(&n.right)?);
            E::SQLiteComparison(Arc::new(n))
        }
        E::SQLiteBetween(n) => {
            let mut n = (**n).clone();
            (n.value, n.lower, n.upper) = (below(&n.value)?, below(&n.lower)?, below(&n.upper)?);
            E::SQLiteBetween(Arc::new(n))
        }
        E::SQLiteMembership(n) => {
            let mut n = (**n).clone();
            (n.value, n.options) = (below(&n.value)?, all(&n.options)?);
            E::SQLiteMembership(Arc::new(n))
        }
        E::SQLiteScalar(n) => {
            let mut n = (**n).clone();
            n.arguments = all(&n.arguments)?;
            E::SQLiteScalar(Arc::new(n))
        }
        E::SQLiteLogical(n) => {
            let mut n = (**n).clone();
            (n.left, n.right) = (below(&n.left)?, below(&n.right)?);
            E::SQLiteLogical(Arc::new(n))
        }
        E::SQLiteNot(n) => {
            let mut n = (**n).clone();
            n.operand = below(&n.operand)?;
            E::SQLiteNot(Arc::new(n))
        }
        E::SQLiteIsNull(n) => {
            let mut n = (**n).clone();
            n.operand = below(&n.operand)?;
            E::SQLiteIsNull(Arc::new(n))
        }
        _ => return None,
    })
}

/// Splits each `or` in the WHERE and the `on` of a SELECT with more than one input.
fn split(ast: &mut SQLiteSelect, at: usize) -> bool {
    let of = select(ast, at);
    if of.joins.is_empty() {
        return false;
    }
    let one = |test: &E| -> Option<E> {
        let tests = parts(test, "AND");
        let split: Vec<_> = tests.iter().map(|test| factored(ast, of, test)).collect();
        if split.iter().all(Option::is_none) {
            return None;
        }
        let all = (tests.into_iter().zip(split))
            .flat_map(|(test, split)| split.unwrap_or_else(|| vec![test.clone()]));
        chain(all, "AND")
    };
    let filter = of.r#where.as_ref().and_then(one);
    let on: Vec<_> = (of.joins.iter())
        .map(|join| join.on.as_ref().and_then(one))
        .collect();
    let changed = filter.is_some() || on.iter().any(Option::is_some);
    let of = select_mut(ast, at);
    of.r#where = filter.or_else(|| of.r#where.take());
    for (join, on) in of.joins.iter_mut().zip(on) {
        if on.is_some() {
            Arc::make_mut(join).on = on;
        }
    }
    changed
}

/// The tests that together are true where `test`, an `or`, is: those of more than one input that all
/// its branches hold word for word, `test` itself, and for each input the `or` of what the branches
/// test of it alone. None where these are `test` alone. A shared test of one input stands in the
/// last of these: as a test of its own SQLite takes it for a rare one, and starts from its input
/// although another one is smaller.
fn factored(ast: &SQLiteSelect, select: &SQLiteSelect, test: &E) -> Option<Vec<E>> {
    let read = inputs(select, test)?;
    let branches = parts(test, "OR");
    if branches.len() < 2 || read.len() < 2 {
        return None;
    }
    // Each test of a branch with its inputs and its words.
    let known = |test| {
        let read = inputs(select, test).unwrap_or_default();
        (test, read, condition_text(ast, select, test))
    };
    let again = |column: &_| recomputed(ast, select, column);
    let branches: Vec<Vec<_>> = (branches.into_iter())
        .map(|branch| parts(branch, "AND").into_iter().map(known).collect())
        .collect();
    let (first, others) = branches.split_first()?;
    let mut found: Vec<E> = Vec::new();
    let mut words: BTreeSet<&[u8]> = BTreeSet::new();
    for (shared, read, own) in first {
        let holds = |branch: &Vec<(_, _, Vec<u8>)>| branch.iter().any(|(_, _, text)| text == own);
        if read.len() > 1 && others.iter().all(holds) && words.insert(own) {
            found.push((*shared).clone());
        }
    }
    found.push(test.clone());
    for input in read {
        let mut any: Vec<E> = Vec::new();
        let mut words: BTreeSet<Vec<&[u8]>> = BTreeSet::new();
        let every = branches.iter().all(|branch| {
            let own: Vec<_> = (branch.iter())
                .filter(|(test, read, _)| read.iter().eq([&input]) && !subquery(test, &again))
                .collect();
            if words.insert(own.iter().map(|(_, _, text)| &**text).collect()) {
                any.extend(chain(own.iter().map(|(test, _, _)| (*test).clone()), "AND"));
            }
            !own.is_empty()
        });
        if every {
            found.extend(chain(any, "OR"));
        }
    }
    (found.len() > 1).then_some(found)
}
