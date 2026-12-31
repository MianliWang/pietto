//! Decide SQLite materialization, join order and sort keys before rendering.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// Count distinct input occurrences separately from the additional reads that a
/// grouping set or asof join emits. Narrowing RIGHT/FULL joins changes neither.
fn readers(ast: &SQLiteSelect) -> (Vec<usize>, Vec<bool>) {
    let mut inputs = vec![0; ast.relations.len()];
    let mut shared = vec![false; ast.relations.len()];
    for select in ast.selects() {
        for (&alias, &relation) in &select.reads {
            inputs[relation] += 1;
            shared[relation] |=
                inputs[relation] > 1 || select.arms() > 1 || select.read_again(alias);
        }
    }
    (inputs, shared)
}

/// The relations that SQLite must compute once, before anything reads them. It otherwise writes a
/// relation into its reader, or runs it again for each row that an `EXISTS` tests. And those that
/// join one row more ([`keep_rows`]).
pub(super) fn fences(ast: &SQLiteSelect) -> [Vec<bool>; 2] {
    let (readers, shared) = readers(ast);
    choose_fences(ast, &readers, shared)
}

fn choose_fences(ast: &SQLiteSelect, readers: &[usize], mut fenced: Vec<bool>) -> [Vec<bool>; 2] {
    /// What a reader gets that takes the relation in.
    struct Inlined {
        columns: Vec<Cost>,
        /// Its clauses, which SQLite joins to those of the reader by ANDs, and their number.
        clauses: (Cost, i64),
        tables: i64,
        /// The SELECTs of its UNION ALL, into each of which SQLite writes a reader.
        arms: i64,
        /// Each of its rows is a row of its inputs, so SQLite can write it into a reader that
        /// groups them.
        row_wise: bool,
        /// Its rows need more than one pass over one table.
        work: bool,
        /// How SQLite reads the relations that it joins, which it would pair with those of the
        /// reader. As if one groups where its FROM input is found by a value that no index holds,
        /// so that SQLite can start from it alone, and where it holds an asof JOIN, before which
        /// SQLite would put the other inputs of the reader, and pair them with the earlier rows.
        pairs: Rows,
        /// It leaves out rows for which a reader's check could fail.
        drops: bool,
        /// An `EXISTS` of one of its values finds the rows of a relation by a value of the row.
        tests: bool,
        /// A set operation of few rows: its operands are literal rows, one total or up to [`EARLY`]
        /// rows each. One is enough for an INTERSECT.
        small: bool,
    }
    let expected = expected(ast, &fenced);
    let Expected {
        rows,
        few,
        narrow,
        origins,
    } = &expected;
    let mut below: Vec<Inlined> = Vec::new();
    for (at, select) in ast.selects().enumerate() {
        let outer = 1 + select.joins.len();
        let reads = || {
            (select.reads.iter())
                .filter_map(|(alias, n)| below.get(*n).map(|relation| (*alias, *n, relation)))
        };
        let costs = |fenced: &[bool], nodes: &[SQLiteExpression]| -> Vec<Cost> {
            let column = |column: &SQLiteColumn| {
                usize::try_from(column.input)
                    .ok()
                    .and_then(|alias| select.reads.get(&alias))
                    .filter(|n| !fenced[**n])
                    .and_then(|n| {
                        below
                            .get(*n)?
                            .columns
                            .get(usize::try_from(column.field).ok()?)
                    })
                    .copied()
                    .unwrap_or(if column.converts() {
                        Cost::CONVERTED
                    } else {
                        Cost::COLUMN
                    })
            };
            (nodes.iter())
                .map(|node| Cost::of(node, &column, &|column| never_null(select, column)))
                .collect()
        };
        if !select.grouping_sets.is_empty() {
            // Computed once, a relation that the grouping sets alone read would run its checks also
            // for a row that an aggregate leaves out.
            let always = select.always();
            for (_, n, relation) in reads() {
                fenced[n] &= readers[n] > 1
                    || ((0..).zip(&relation.columns))
                        .all(|(at, column)| !column.checks || always.contains(&at));
            }
        }
        // SQLite may run a test of the reader before one that the relation makes.
        let on = select.joins.iter().filter_map(|join| join.on.as_ref());
        let own = select.r#where.iter().chain(on).any(checked)
            || (!select.nested.is_empty() && select.roots().iter().any(checked));
        let tested = select.tested();
        // The inputs that an EXISTS tests for each row, and by which columns it finds their rows.
        // A subquery that reads nothing of its row runs once.
        let mut repeated = BTreeMap::new();
        let mut pending = select.roots();
        while let Some(node) = pending.pop() {
            if let E::SQLiteExists(n) = &node
                && n.predicate.is_some()
            {
                repeated.insert(n.input, finds(n));
            }
            pending.extend(_children(&node));
        }
        let narrow = &narrow[at];
        if !select.joins.is_empty() {
            let taken = taken(&ast.relations, &fenced);
            for (n, _) in Order::of(ast, &taken, &expected, at).elsewhere() {
                // Computed once it would run its checks also for a row that the reader leaves out.
                fenced[n] |= !below[n].columns.iter().any(|column| column.checks);
            }
        }
        let taken = taken(&ast.relations, &fenced);
        let behind = if select.joins.is_empty() {
            Vec::new()
        } else {
            let steps = ast.selects().map(authored).collect();
            let mut order = Order::with(ast, &taken, &expected, at, steps);
            order.walk(at, true);
            order.written.behind
        };
        // SQLite adds the first of the `parts` to the HAVING of the groups, behind their own tests
        // but for one with a subquery, where it reads an aggregate. So it does through a SELECT
        // that computes with their values ([`test_groups`]).
        let last = |alias: usize, mut n: usize| {
            let alone = select.alone && alias == 0;
            let Some(tests) = select.r#where.as_ref().filter(|_| alone) else {
                return false;
            };
            let [mut taken, _] = parts(tests, ast, n);
            loop {
                let from = &ast.relations[n].select;
                let read: Reads = taken.into_iter().flat_map(columns).collect();
                let read = read.into_iter().filter(|(input, _)| *input == 0);
                taken = read
                    .map(|(_, at)| &from.results[index(at, from.results.len())].value)
                    .collect();
                match from.reads.get(&0) {
                    Some(below) if from.group_by.is_empty() => n = *below,
                    _ => {
                        let own = from
                            .having
                            .iter()
                            .any(|own| subquery(own, &|column| recomputed(ast, from, column)));
                        return !own && taken.into_iter().any(totals);
                    }
                }
            }
        };
        for (alias, n, relation) in reads() {
            let checks = own
                || ((0..).zip(&relation.columns))
                    .any(|(at, column)| column.checks && tested.contains(&(count(alias), at)));
            // No index holds the values that a relation computes for each row, until SQLite
            // computes the relation by itself.
            let computed = |(column, _): &(&SQLiteColumn, &SQLiteExpression)| {
                let column = usize::try_from(column.field).map(|at| relation.columns.get(at));
                matches!(column, Ok(Some(cost)) if cost.plain > 1)
            };
            // SQLite indexes no relation for a RIGHT or FULL JOIN.
            let join = (alias.checked_sub(1).and_then(|at| select.joins.get(at)))
                .filter(|join| join.kind == "LEFT" || narrow.contains(&alias));
            let joined = (join.and_then(|join| join.on.as_ref()))
                .map_or_else(Vec::new, |on| sought(on, count(alias)));
            // Where a test compares two calculations no index finds the rows of either input, so
            // SQLite has to start from the other one, unless the same `on` finds a row of one of them
            // by its key. In the statement's own SELECT a test with nothing beside it runs for each
            // row of the relation, and so does the check in the column that it reads. A reader could
            // leave out rows of any other SELECT, before SQLite runs the test.
            let union = ast.relations[n].select.union_all().is_some();
            let by_key = |input: usize, on| {
                (sought(on, count(input)).into_iter())
                    .any(|(own, _)| keyed(ast, &fenced, select, own))
            };
            let started: Vec<_> = (narrow.iter())
                .filter_map(|joined| Some((*joined, select.joins[*joined - 1].on.as_ref()?)))
                .filter(|(joined, on)| !by_key(alias, on) && !by_key(*joined, on))
                .flat_map(|(_, on)| sought(on, count(alias)))
                .filter(|(_, value)| union || matches!(value, E::SQLiteDecimal(_)))
                .filter(|(own, value)| {
                    let own = E::SQLiteColumn(Arc::new((*own).clone()));
                    calculated(ast, &fenced, select, &own)
                        && calculated(ast, &fenced, select, value)
                })
                .collect();
            let every = at == ast.relations.len()
                && select.r#where.is_none()
                && matches!(&select.joins[..], [join] if !matches!(join.on, Some(E::SQLiteLogical(_))));
            let runs = |field: i64| every && started.iter().any(|(own, _)| own.field == field);
            let starts = !started.is_empty()
                && ((0..).zip(&relation.columns)).all(|(at, column)| !column.checks || runs(at));
            let fixed = behind.get(at).is_some_and(|behind| behind.contains(&alias));
            let late = |(column, _): &(&SQLiteColumn, &SQLiteExpression)| {
                late(
                    &ast.relations,
                    &taken,
                    &behind,
                    select,
                    column,
                    false,
                    fixed,
                )
            };
            let beside = few[at].iter().any(|other| *other != alias);
            // In the first operand of a UNION ALL that it writes into the reader, SQLite forgets
            // that the JOIN is a CROSS JOIN. Computed once it would run its checks also for a row
            // that the reader leaves out.
            let guarded = relation.columns.iter().any(|column| column.checks);
            let mut first = (fixed && !guarded).then_some(n);
            let mut forgets = false;
            while let Some(at) = first.filter(|at| taken[*at]) {
                let select = &ast.relations[at].select;
                forgets |= select.union_all().is_some();
                first = select.reads.get(&0).copied();
            }
            // SQLite may read such a set for each row of another input, and then computes it again.
            let small = relation.small && !guarded && !select.joins.is_empty();
            let again = forgets
                || small
                || (repeated.get(&count(alias))).is_some_and(|sought| relation.work || *sought)
                || starts
                || joined.iter().any(computed)
                || (!joined.is_empty() && joined.iter().all(late) && narrow.contains(&alias))
                || match relation.pairs {
                    Rows::Joined => false,
                    Rows::Whole => beside,
                    Rows::Few => !select.joins.is_empty(),
                };
            fenced[n] |= (relation.drops && checks && !last(alias, n)) || again;
        }
        let tables = |fenced: &[bool]| {
            if select.set.is_some() {
                let taken = reads().filter(|(_, n, _)| !fenced[*n]);
                return taken.map(|(_, _, below)| below.tables).max().unwrap_or(1);
            }
            count(outer + select.nested.len() + select.asof_rows())
                + (reads().filter(|(_, n, _)| !fenced[*n]))
                    .map(|(_, _, relation)| relation.tables - 1)
                    .sum::<i64>()
        };
        let roots = select.roots();
        let (values, rest) = roots.split_at(select.results.len());
        // A column of a set operation costs what the most costly operand gives it.
        let outputs = |fenced: &[bool]| match &select.set {
            None => costs(fenced, values),
            Some(set) => {
                let operands: Vec<_> = (set.operands.iter())
                    .map(|operand| costs(fenced, &operand.values))
                    .collect();
                let field = |value: &SQLiteExpression| match value {
                    E::SQLiteColumn(column) => {
                        (set.columns.iter()).position(|own| count(own.position) == column.field)
                    }
                    _ => None,
                };
                let most = |at: usize| {
                    (operands.iter().filter_map(|costs| costs.get(at).copied()))
                        .fold(Cost::COLUMN, Cost::most)
                };
                (values.iter())
                    .map(|value| field(value).map_or(Cost::COLUMN, most))
                    .collect()
            }
        };
        let written = |mut costs: Vec<Cost>| {
            for (cost, result) in costs.iter_mut().zip(&select.results) {
                if result.decimal.is_some() {
                    cost.written = (cost.plain.saturating_mul(DECIMAL_READS)).max(cost.written);
                }
            }
            costs
        };
        // A relation that SQLite computes once runs its checks for each row, also for one that a
        // test of the reader leaves out.
        let runs = |relation: &Inlined| {
            let always = select.always();
            (0..)
                .zip(&relation.columns)
                .all(|(at, cost)| !cost.checks || always.contains(&at))
        };
        if let Some((_, n, relation)) = reads().next()
            && relation.row_wise
            && runs(relation)
        {
            let nodes = |fenced: &[bool]| Cost::sum(costs(fenced, &roots)).written;
            let mut once = fenced.clone();
            once[n] = true;
            // SQLite builds no index for a test that an aggregate runs. With a LIMIT or a HAVING
            // it can leave out rows, whose checks would run.
            let every = select.groups_all();
            let alone = select.inputs().len() == 1 && select.r#where.is_none();
            let checks = || relation.columns.iter().any(|column| column.checks);
            fenced[n] |= (relation.tests && alone && (every || !checks()))
                && select.totals_test(&relation.columns)
                || every && relation.tables <= ORDERED && nodes(&fenced) - nodes(&once) > REPEATED;
        }
        // A limit of SQLite like those below, so also for a relation whose checks the reader guards.
        let again = |cost: &Cost| cost.tests[1] - cost.tests[2] > TESTS;
        if costs(&fenced, &roots).iter().any(again) {
            for (_, n, relation) in reads() {
                fenced[n] |= relation.columns.iter().any(|column| column.tests[0] > 1);
            }
        }
        let clauses = |fenced: &[bool]| {
            let taken = reads().filter(|(_, n, _)| !fenced[*n]);
            let own = (Cost::sum(costs(fenced, rest)), count(rest.len()));
            taken.fold(own, |(all, n), (_, _, relation)| {
                let (more, ands) = relation.clauses;
                (Cost::sum([all, more]), n + ands)
            })
        };
        let (tests, ands) = clauses(&fenced);
        let values_costs = written(outputs(&fenced));
        let all = Cost::sum(values_costs.into_iter().chain([tests]));
        let depth = all.depth.max(tests.depth + ands);
        // SQLite may still take in a value whose check the reader guards. The count is high, since
        // it repeats what each operation over a checked value reads.
        let every = outer == 1
            && select.nested.is_empty()
            && select.r#where.is_none()
            && select.limit.is_none();
        let guards = reads().any(|(_, n, relation)| {
            !fenced[n]
                && relation.columns.iter().any(|column| column.checks)
                && !(every && runs(relation))
        });
        let most = if guards { INLINED * REPEATS } else { INLINED };
        let arms = |fenced: &[bool]| {
            let taken = reads()
                .filter(|(_, n, _)| !fenced[*n])
                .map(|(_, _, below)| below.arms);
            match &select.set {
                None => taken.fold(count(select.arms()), i64::saturating_mul),
                Some(set) if set.compares() => 1,
                Some(set) => count(set.operands.len()) + taken.map(|arms| arms - 1).sum::<i64>(),
            }
        };
        let repeats = if select.set.is_none() {
            arms(&fenced)
        } else {
            1
        };
        if all.written.saturating_mul(repeats) > most
            || depth > INLINED_DEPTH
            || tables(&fenced) > JOINED
        {
            for (_, n, _) in reads() {
                fenced[n] = true;
            }
        }
        let inherited = |f: &dyn Fn(&Inlined) -> bool| {
            reads().any(|(_, n, relation)| !fenced[n] && f(relation))
        };
        let inlined = Inlined {
            columns: outputs(&fenced),
            clauses: clauses(&fenced),
            tables: tables(&fenced),
            arms: arms(&fenced),
            row_wise: select.row_wise(),
            work: !select.row_wise()
                || !select.joins.is_empty()
                || !select.nested.is_empty()
                || inherited(&|relation| relation.work),
            pairs: if select.union_all().is_some() {
                // SQLite writes each operand into the reader, with its JOINs.
                (reads().filter(|(_, n, _)| !fenced[*n]))
                    .map(|(_, _, relation)| {
                        let guarded = relation.columns.iter().any(|column| column.checks);
                        match relation.tables {
                            2.. if !guarded => relation.pairs.max(Rows::Whole),
                            _ => relation.pairs,
                        }
                    })
                    .fold(Rows::Joined, Ord::max)
            } else if !select.row_wise() {
                Rows::Joined
            } else if select.joins.iter().any(|join| join.asof())
                || (!select.joins.is_empty() && unindexed(origins, select, 0))
            {
                Rows::Few
            } else {
                let own = (select.reads.range(..=select.joins.len()))
                    .filter(|_| !select.joins.is_empty())
                    .map(|(_, relation)| rows[*relation]);
                let taken = reads().filter(|(_, n, _)| !fenced[*n]);
                own.chain(taken.map(|(_, _, relation)| relation.pairs))
                    .fold(Rows::Joined, Ord::max)
            },
            drops: select.r#where.is_some()
                || select.having.is_some()
                || select.qualify.is_some()
                || select.limit.is_some()
                || !select.joins.is_empty()
                || (select.set.iter()).any(|set| set.operation != SetOperationKind::Union)
                || inherited(&|relation| relation.drops),
            tests: (reads()).any(|(alias, ..)| repeated.get(&count(alias)) == Some(&true))
                || inherited(&|relation| relation.tests),
            small: match &select.set {
                Some(set) => {
                    let few = |at: &usize| below[*at].small || limited(&ast.relations[*at].select);
                    let few = |alias| {
                        select.values.contains_key(&alias)
                            || select.reads.get(&alias).is_some_and(few)
                    };
                    let mut operands = 1..=set.operands.len();
                    match set.operation {
                        SetOperationKind::Intersect => operands.any(few),
                        _ => operands.all(few),
                    }
                }
                None => {
                    select.row_wise()
                        && select.joins.is_empty()
                        && (select.reads.get(&0)).is_some_and(|at| below[*at].small)
                }
            },
        };
        below.push(inlined);
    }
    let guarded = |at: usize| below[at].columns.iter().any(|column| column.checks);
    let joined = keep_rows(ast, guarded, &mut fenced);
    [fenced, joined]
}

/// Fences each relation for which SQLite up to 3.53.4 would lose rows. It writes a SELECT with several
/// inputs into each operand of a UNION ALL that one of them is, and copies the others, also those that
/// it computes once. In a copy the `on` of an INNER JOIN leaves out the rows that a later RIGHT or FULL
/// JOIN keeps. 3.54.1 does not. A `guarded` relation has a column with a check, which it would run also
/// for a row that the reader leaves out if SQLite computed it once. So the UNION ALL below it gets the
/// fence, if that has no check.
///
/// SQLite up to 3.54.1 can also lose the `where` and the computed values of a relation of one input.
/// Where it writes that into a JOIN before a RIGHT or FULL one, it marks them as parts of this JOIN. A
/// test that needs a row of an input between the two makes the RIGHT or FULL JOIN a narrower one, but the
/// marks stay. An outer JOIN in the relation below then takes them for its own ([`strays`]). It writes no
/// relation of two inputs there, so such a relation joins one row more: those are what this gives. SQLite
/// computes the relation by itself where the RIGHT or FULL JOIN stays, so a `guarded` one stays as it is,
/// and the first one below it that is not gets the fence.
fn keep_rows(
    ast: &SQLiteSelect,
    guarded: impl Fn(usize) -> bool,
    fenced: &mut [bool],
) -> Vec<bool> {
    let selects: Vec<_> = ast.selects().collect();
    // Whether a relation or one below it has such JOINs, and which to fence so that its reader gets no
    // UNION ALL.
    let (mut keeps, mut unions): (Vec<bool>, Vec<Vec<usize>>) = (Vec::new(), Vec::new());
    let behind = |select: &&SQLiteSelect| select.joins.iter().skip(1).any(keeps_right);
    let asked = match selects.iter().any(behind) {
        true => asked(&selects, fenced),
        false => BTreeSet::new(),
    };
    // The row counts as one of the tables that SQLite joins.
    let mut tables: usize = (selects.iter())
        .map(|select| select.inputs().len() + select.asof_rows())
        .sum();
    let mut joined = vec![false; fenced.len()];
    for (at, select) in selects.iter().enumerate() {
        let inputs = || select.reads.range(..=select.joins.len());
        for (alias, n) in inputs() {
            if narrowed(select, *alias, |input| asked.contains(&(at, input)))
                && strays(&selects, fenced, *n, *alias == 0)
            {
                let mut chain = std::iter::successors(Some(*n), |at| only_input(selects[*at]));
                let first = chain.find(|at| !guarded(*at)).unwrap_or(*n);
                if first == *n && count(tables) < JOINED {
                    joined[first] = true;
                    tables += 1;
                } else {
                    fenced[first] = true;
                }
            }
        }
        let duplicated = duplicated(&selects, fenced, at);
        for (alias, n) in inputs().filter(|_| duplicated) {
            let mut others = inputs().filter(|(other, _)| *other != alias);
            if merged(&selects[at..], *alias)
                && (kept(&select.joins[..alias.saturating_sub(1)])
                    || others.any(|(_, other)| keeps[*other]))
            {
                for n in &unions[*n] {
                    fenced[*n] = true;
                }
            }
        }
        keeps.push(kept(&select.joins) || select.below().any(|n| keeps[*n]));
        let below: Vec<_> = (inputs().filter(|_| select.row_wise()))
            .flat_map(|(_, n)| unions[*n].iter().copied())
            .filter(|n| !fenced[*n])
            .collect();
        let lower = guarded(at) && !below.iter().any(|n| guarded(*n));
        unions.push(match fenced.get(at) {
            Some(false) if select.union_all().is_some() || !below.is_empty() && !lower => vec![at],
            Some(false) => below,
            _ => Vec::new(),
        });
    }
    let once = |(joined, fenced): (bool, &bool)| joined && !fenced;
    joined.into_iter().zip(&*fenced).map(once).collect()
}

/// The inputs of each SELECT that tests of later ones read through its results. SQLite can run such a test
/// there.
fn asked(selects: &[&SQLiteSelect], fenced: &[bool]) -> BTreeSet<(usize, i64)> {
    let (mut found, mut seen) = (BTreeSet::new(), BTreeSet::new());
    let below = |select: &SQLiteSelect, (input, field): (i64, i64)| {
        let at = select.reads.get(&usize::try_from(input).ok()?)?;
        Some((*at, usize::try_from(field).ok()?))
    };
    let mut open: Vec<_> = (selects.iter())
        .flat_map(|select| (select.tested().into_iter()).filter_map(|read| below(select, read)))
        .collect();
    while let Some((at, field)) = open.pop() {
        let select = selects[at];
        let total = |result: &Arc<SQLiteResult>| totals(&result.value);
        let grouped = !select.group_by.is_empty() || select.results.iter().any(total);
        if fenced[at] || grouped || select.limit.is_some() || !seen.insert((at, field)) {
            continue;
        }
        let values = match &select.results[field].value {
            E::SQLiteColumn(own) if select.set.is_some() => select.given(own),
            value => vec![value],
        };
        for read in values.into_iter().flat_map(columns) {
            found.insert((at, read.0));
            open.extend(below(select, read));
        }
    }
    found
}

/// Whether SQLite can take the next RIGHT or FULL JOIN behind the input `alias` for a narrower one, because
/// a test needs a row of an input between the two: a test of `select`, or one of a later SELECT that has
/// `asked` for it. It takes no relation into a SELECT that compares its rows and has such a JOIN.
fn narrowed(select: &SQLiteSelect, alias: usize, asked: impl Fn(i64) -> bool) -> bool {
    let next = (select.joins.iter().skip(alias).position(keeps_right)).unwrap_or(0);
    let compares = select.distinct.is_some() && select.per_row();
    let needs = |test: &SQLiteExpression, alias: i64| {
        !matches!(test, E::SQLiteIsNull(n) if !n.negated)
            && columns(test).iter().any(|(input, _)| *input == alias)
    };
    !compares
        && (count(alias + 1)..=count(alias + next)).any(|alias| {
            let mut own = select.r#where.iter().flat_map(conjuncts);
            asked(alias) || own.any(|test| needs(test, alias))
        })
}

fn keeps_right(join: &Arc<SQLiteJoin>) -> bool {
    matches!(join.kind.as_str(), "RIGHT" | "FULL")
}

/// The relation that is the one input of `select`, if each row of that is one of its rows.
fn only_input(select: &SQLiteSelect) -> Option<usize> {
    let one = select.row_wise() && select.joins.is_empty();
    select.reads.get(&0).filter(|_| one).copied()
}

/// Whether an outer JOIN below the relation `at` of one input takes its `where`, or a value that it
/// computes, for its own ([`keep_rows`]): a RIGHT or FULL JOIN below the `first` input of the reader, and a
/// LEFT JOIN below any if the `where` reads its right side.
fn strays(selects: &[&SQLiteSelect], fenced: &[bool], at: usize, first: bool) -> bool {
    let select = selects[at];
    let Some(below) = only_input(select).filter(|_| !fenced[at]) else {
        return false;
    };
    let passed =
        |value: &SQLiteExpression| matches!(value, E::SQLiteColumn(own) if !own.converts());
    let computes = !select.results.iter().all(|result| passed(&result.value));
    first && (select.r#where.is_some() || computes) && leads(selects, fenced, below)
        || (select.r#where.iter()).any(|test| filled(selects, fenced, select, test))
        || strays(selects, fenced, below, first)
}

/// Whether SQLite can write the relation `at` into the first input of a reader with a RIGHT or FULL JOIN.
fn leads(selects: &[&SQLiteSelect], fenced: &[bool], at: usize) -> bool {
    let select = selects[at];
    let below = |alias| (select.reads.get(&alias)).is_some_and(|at| leads(selects, fenced, *at));
    !fenced[at]
        && match select.union_all() {
            Some(set) => (1..=set.operands.len()).any(below),
            None => select.row_wise() && (select.joins.iter().any(keeps_right) || below(0)),
        }
}

/// Whether `value`, which `select` reads, holds a column of the right side of a LEFT JOIN there, or of one
/// in a relation that SQLite can write into any input of a reader. It writes none with a RIGHT or FULL JOIN
/// into a later input.
fn filled(
    selects: &[&SQLiteSelect],
    fenced: &[bool],
    select: &SQLiteSelect,
    value: &SQLiteExpression,
) -> bool {
    let E::SQLiteColumn(column) = value else {
        return (_children(value).iter()).any(|value| filled(selects, fenced, select, value));
    };
    let mut joins = (1..).zip(&select.joins);
    let joined = |_: &_| select.set.is_some() || column.input <= count(select.joins.len());
    joins.any(|(alias, join)| alias == column.input && join.kind == "LEFT")
        || (select.relation_column(column).filter(joined)).is_some_and(|(at, field)| {
            let below = selects[at];
            let value = &below.results[field].value;
            let given = match value {
                E::SQLiteColumn(own) if below.union_all().is_some() => below.given(own),
                _ if below.row_wise() && !below.joins.iter().any(keeps_right) => vec![value],
                _ => Vec::new(),
            };
            !fenced[at] && (given.into_iter()).any(|value| filled(selects, fenced, below, value))
        })
}

/// Whether a RIGHT or FULL JOIN stands behind an INNER one with an `on`, and so keeps rows for which
/// that is not true. The SQL of each asof JOIN is such an INNER one.
fn kept(joins: &[Arc<SQLiteJoin>]) -> bool {
    let last = (joins.iter()).rposition(|join| matches!(join.kind.as_str(), "RIGHT" | "FULL"));
    let inner = |join: &Arc<SQLiteJoin>| join.asof() || join.kind == "INNER" && join.on.is_some();
    joins.iter().take(last.unwrap_or(0)).any(inner)
}

/// Whether SQLite copies the SELECT `at` for the operands of a UNION ALL: it has several inputs, and
/// neither it nor a reader that SQLite writes it into groups or compares its rows.
fn duplicated(selects: &[&SQLiteSelect], fenced: &[bool], mut at: usize) -> bool {
    if selects[at].joins.is_empty() {
        return false;
    }
    // It is the one input of such a reader.
    while fenced.get(at) == Some(&false)
        && selects[at].row_wise()
        && selects[at].order_by.is_empty()
        && let Some(reader) = selects.iter().position(|reader| {
            let alone = reader.joins.is_empty() && reader.set.is_none();
            alone && reader.reads.get(&0) == Some(&at)
        })
    {
        at = reader;
    }
    let last = selects[at];
    // SQLite computes a window in a SELECT of its own, before it compares rows.
    let compares = last.distinct.is_some() && last.per_row();
    !compares && last.group_by.is_empty() && !last.roots().iter().any(totals)
}

/// Whether SQLite can write a UNION ALL into the first of `selects` as its input `alias`: no outer JOIN
/// fills this input, or those before it, with NULL, or a test can leave out such rows. For a LEFT JOIN
/// only a test that reads its input or a later one can. SQLite may run that of a later SELECT here.
fn merged(selects: &[&SQLiteSelect], alias: usize) -> bool {
    let select = selects[0];
    let any = |from: usize, kinds: &[&str]| {
        let mut joins = select.joins.iter().skip(from);
        joins.any(|join| kinds.contains(&join.kind.as_str()))
    };
    let left = alias > 0 && select.joins[alias - 1].kind == "LEFT";
    let outer = any(alias.saturating_sub(1), &["RIGHT", "FULL"]);
    let reads = |test| (columns(test).iter()).any(|(input, _)| *input >= count(alias));
    (select.r#where.iter()).any(|test| !left || outer || reads(test))
        || (selects[1..].iter()).any(|select| {
            select.r#where.is_some() || !select.joins.is_empty() || !select.nested.is_empty()
        })
        || !outer && (!left || any(alias, &["INNER"]))
}

/// Whether SQLite has a calculation in the place of `value`, which `select` reads, once it has
/// written the relations below into the SELECT. An index holds only a column.
fn calculated(
    ast: &SQLiteSelect,
    fenced: &[bool],
    select: &SQLiteSelect,
    value: &SQLiteExpression,
) -> bool {
    let E::SQLiteColumn(column) = value else {
        return true;
    };
    if column.converts() {
        return true;
    }
    let Some((at, field)) = select
        .relation_column(column)
        .filter(|(at, _)| !fenced[*at])
    else {
        return false;
    };
    let below = &ast.relations[at].select;
    let value = &below.results[field].value;
    match value {
        E::SQLiteColumn(own) if below.union_all().is_some() => {
            (below.given(own).into_iter()).any(|value| calculated(ast, fenced, below, value))
        }
        _ => below.row_wise() && calculated(ast, fenced, below, value),
    }
}

/// Whether at most one row of a table, or of each operand of a UNION ALL, holds a value of `column`,
/// which `select` reads: a unique field of the table, also through relations that SQLite writes
/// into the SELECT.
fn keyed(
    ast: &SQLiteSelect,
    fenced: &[bool],
    select: &SQLiteSelect,
    column: &SQLiteColumn,
) -> bool {
    if column.converts() {
        return false;
    }
    let Some((at, field)) = select.relation_column(column) else {
        return select.unique.contains(&(column.input, column.field));
    };
    let below = &ast.relations[at].select;
    let own = |value: &SQLiteExpression| matches!(value, E::SQLiteColumn(own) if keyed(ast, fenced, below, own));
    match &below.results[field].value {
        _ if fenced[at] => false,
        E::SQLiteColumn(column) if below.union_all().is_some() => {
            below.given(column).into_iter().all(own)
        }
        value => below.row_wise() && below.joins.is_empty() && own(value),
    }
}

/// Whether a relation has literal rows, one total or up to [`EARLY`] rows.
fn limited(select: &SQLiteSelect) -> bool {
    let total = select.group_by.is_empty() && select.results.iter().any(|r| totals(&r.value));
    let literal = select.joins.is_empty() && select.values.contains_key(&0);
    total || literal || select.early()
}

/// Write each relation and each JOIN the way that its reads need.
pub fn fence(ast: &mut SQLiteSelect) {
    // Derive the sort facts before narrowing any outer joins.
    ast.page_order = page_order(ast);
    // SQLite builds no index for a RIGHT or FULL JOIN. It takes one that adds no row for an INNER
    // JOIN by a test in the WHERE of its SELECT, but not by one in the `on` of a later JOIN, and it
    // writes no relation with one into the reader whose test it is.
    let (readers, shared) = readers(ast);
    let inner = narrow(ast, &open(ast, &shared));
    for (at, inner) in inner.into_iter().enumerate() {
        let joins = match ast.relations.get_mut(at) {
            Some(relation) => &mut relation.select.joins,
            None => &mut ast.joins,
        };
        for alias in inner {
            let join = &mut joins[alias - 1];
            if matches!(join.kind.as_str(), "RIGHT" | "FULL") {
                Arc::make_mut(join).kind = "INNER".to_owned();
            }
        }
    }
    let [fences, joined] = choose_fences(ast, &readers, shared);
    for ((relation, &fenced), joined) in ast.relations.iter_mut().zip(&fences).zip(joined) {
        relation.materialized = fenced;
        relation.joins_one = joined;
    }
    let casts = casts(ast, &fences);
    for (relation, cast) in ast.relations.iter_mut().zip(casts) {
        relation.cast = cast;
    }
}

/// The inputs of the INNER JOINs.
fn inner(select: &SQLiteSelect) -> BTreeSet<usize> {
    ((1..).zip(&select.joins))
        .filter_map(|(alias, join)| (join.kind == "INNER").then_some(alias))
        .collect()
}

/// What `of` gives for the columns without which `test` is not true, or, for `null`, without which it
/// is NULL. It gets each column with what the test asks of it: to be true, or not NULL.
pub(super) fn needed<T: Ord + Clone>(
    test: &SQLiteExpression,
    null: bool,
    of: &mut dyn FnMut(&SQLiteColumn, bool) -> BTreeSet<T>,
) -> BTreeSet<T> {
    let mut both = |left, right, null| (needed(left, null, of), needed(right, null, of));
    match test {
        E::SQLiteColumn(n) => of(n, null),
        // NULL AND false is false, NULL OR true is true.
        E::SQLiteLogical(n) => {
            let (left, right) = both(&n.left, &n.right, null);
            if n.operator == "AND" && !null {
                &left | &right
            } else {
                &left & &right
            }
        }
        E::SQLiteComparison(n) => {
            let (left, right) = both(&n.left, &n.right, true);
            &left | &right
        }
        E::SQLiteArithmetic(n) => {
            let (left, right) = both(&n.left, &n.right, true);
            &left | &right
        }
        E::SQLiteNot(n) => needed(&n.operand, true, of),
        E::SQLiteNegative(n) => needed(&n.operand, true, of),
        E::SQLiteScaled(n) => needed(&n.operand, true, of),
        E::SQLiteBetween(n) => needed(&n.value, true, of),
        E::SQLiteMembership(n) if !n.options.is_empty() => needed(&n.value, true, of),
        E::SQLiteIsNull(n) if n.negated && !null => needed(&n.operand, true, of),
        _ => BTreeSet::new(),
    }
}

/// What the tests in the JOINs `inner` of `select` and in its `where` need, so that no row passes
/// where it is NULL.
fn strict<T: Ord + Clone>(
    select: &SQLiteSelect,
    inner: &BTreeSet<usize>,
    of: impl Fn(&SQLiteColumn) -> T,
) -> BTreeSet<T> {
    (inner.iter())
        .filter_map(|alias| select.joins.get(alias - 1)?.on.as_ref())
        .chain(&select.r#where)
        .flat_map(|test| needed(test, false, &mut |column, _| BTreeSet::from([of(column)])))
        .collect()
}

/// A page may stop after fewer rows once its ORDER BY uses an index. Even
/// a proven non-null key cannot justify skipping a failure in a different
/// result, predicate, JOIN or contributing relation. Plain arithmetic here
/// has already passed the per-operation range proofs. An unproved operation
/// has a checked scalar or decimal recipe instead.
pub(super) fn page_value(value: &SQLiteExpression) -> bool {
    (match value {
        E::SQLiteColumn(c) => !c.converts(),
        E::SQLiteLiteral(_) | E::SQLiteParameter(_) | E::SQLiteUuid(_) => true,
        E::SQLiteScalar(call) => matches!(
            call.function.as_str(),
            "coalesce" | "same_value" | "conditional" | "nullif"
        ),
        E::SQLiteComparison(_)
        | E::SQLiteBetween(_)
        | E::SQLiteMembership(_)
        | E::SQLiteLogical(_)
        | E::SQLiteIsNull(_)
        | E::SQLiteNot(_)
        | E::SQLiteArithmetic(_)
        | E::SQLiteNegative(_)
        | E::SQLiteAbs(_) => true,
        _ => false,
    }) && _children(value).iter().all(page_value)
}

/// Non-nullness at one expression occurrence. A coalesce needs any one
/// argument, while a strict operation needs all operands. A parameter is
/// not a literal, even when this compilation supplied its default.
pub(super) fn non_null(value: &SQLiteExpression, field: &impl Fn(&SQLiteColumn) -> Proof) -> Proof {
    let proof = |v| non_null(v, field);
    match value {
        E::SQLiteColumn(c) => field(c),
        E::SQLiteLiteral(_) if !is_null(value) => Proof::EveryState,
        E::SQLiteIsNull(_) | E::SQLiteUuid(_) => Proof::EveryState,
        E::SQLiteScalar(call) => match (call.function.as_str(), call.arguments.as_slice()) {
            ("same_value", _) => Proof::EveryState,
            ("coalesce", args) => args.iter().map(proof).max().unwrap_or(Proof::Unknown),
            ("conditional", [_, yes, no]) => proof(yes).min(proof(no)),
            // A result outside the range of its type is no NULL: the statement fails.
            (name, args) if fails(name) || calendar_levels(name).is_some() => {
                args.iter().map(proof).min().unwrap_or(Proof::Unknown)
            }
            _ => Proof::Unknown,
        },
        E::SQLiteComparison(_)
        | E::SQLiteBetween(_)
        | E::SQLiteMembership(_)
        | E::SQLiteLogical(_)
        | E::SQLiteNot(_)
        | E::SQLiteArithmetic(_)
        | E::SQLiteNegative(_)
        | E::SQLiteAbs(_) => _children(value)
            .iter()
            .map(proof)
            .min()
            .unwrap_or(Proof::Unknown),
        _ => Proof::Unknown,
    }
}

/// Whether the first order key of the final page is that of a relation with a LIMIT, whose order keeps
/// its NULLS words. SQLite takes the rows as they come only by the same words.
fn comes_ordered(ast: &SQLiteSelect) -> bool {
    let column = |select: &SQLiteSelect| match select.order_by.first().map(|key| select.key(key)) {
        Some(E::SQLiteColumn(column)) => Some((column.input, column.field)),
        _ => None,
    };
    let below = match ast.order_by.first().map(|key| ast.key(key)) {
        Some(E::SQLiteColumn(column)) => ast.relation_column(column),
        _ => None,
    };
    below.is_some_and(|(relation, field)| {
        let select = &ast.relations[relation].select;
        let own = select.results.get(field).map(|result| &result.value);
        select.limit.is_some()
            && matches!(own, Some(E::SQLiteColumn(own)) if column(select) == Some((own.input, own.field)))
    })
}

/// Non-nullness of each order key on the final page. Keep the order and
/// its tie proofs. A relation exports the facts of its own projection,
/// including any null extension between that projection and the next.
fn page_order(ast: &SQLiteSelect) -> Vec<Proof> {
    if ast.limit.is_none() || ast.order_by.is_empty() || comes_ordered(ast) {
        return Vec::new();
    }
    let mut outputs: Vec<Vec<Proof>> = Vec::new();
    for select in ast.selects() {
        if !select.per_row()
            || select.distinct.is_some()
            || wrapped(select)
            || select.joins.iter().any(|join| join.asof())
            || !select.roots().iter().all(page_value)
        {
            return Vec::new();
        }
        // A RIGHT or FULL join can null-extend every earlier input,
        // including facts from the ON of an earlier inner join. Only a
        // test after the extension can establish those facts again.
        let reset = select
            .joins
            .iter()
            .rposition(|j| matches!(j.kind.as_str(), "RIGHT" | "FULL"))
            .map_or(0, |i| i + 1);
        let mut active = inner(select);
        active.retain(|at| *at > reset);
        let tested = strict(select, &active, |c| (c.input, c.field));
        let field = |c: &SQLiteColumn| {
            let key = (c.input, c.field);
            if tested.contains(&key) {
                return Proof::EveryState;
            }
            let Ok(at) = usize::try_from(c.input) else {
                return Proof::Unknown;
            };
            if at < reset
                || at
                    .checked_sub(1)
                    .and_then(|i| select.joins.get(i))
                    .is_some_and(|j| matches!(j.kind.as_str(), "LEFT" | "FULL"))
            {
                return Proof::Unknown;
            }
            if let Some((relation, column)) = select.relation_column(c) {
                return outputs
                    .get(relation)
                    .and_then(|row| row.get(column))
                    .copied()
                    .unwrap_or(Proof::Unknown);
            }
            if select.known.contains(&key) {
                Proof::Declared
            } else {
                Proof::Unknown
            }
        };
        if std::ptr::eq(ast, select) {
            return ast
                .order_by
                .iter()
                .map(|key| non_null(ast.key(key), &field))
                .collect();
        }
        outputs.push(
            select
                .results
                .iter()
                .map(|r| non_null(&r.value, &field))
                .collect(),
        );
    }
    Vec::new()
}

/// The inputs of outer JOINs, by their SELECT, that the tests need: where such an input is NULL, no
/// row passes them all.
struct Needs<'a> {
    selects: Vec<&'a SQLiteSelect>,
    open: &'a [bool],
    /// The answers for the columns of the relations, so that each is looked at once.
    seen: BTreeMap<(usize, usize, bool), BTreeSet<(usize, i64)>>,
    found: BTreeSet<(usize, i64)>,
}

impl<'a> Needs<'a> {
    /// Adds what `test` needs, which the SELECT `at` runs.
    fn test(&mut self, at: usize, test: Option<&SQLiteExpression>) {
        let of = &mut |column: &SQLiteColumn, null| self.column(at, column, null);
        let found = test.map(|test| needed(test, false, of));
        self.found.extend(found.into_iter().flatten());
    }

    /// The inputs without which `column` is not true, or, for `null`, without which it is NULL:
    /// its own, and those in the relations that compute it and are `open`.
    fn column(&mut self, at: usize, column: &SQLiteColumn, null: bool) -> BTreeSet<(usize, i64)> {
        let select: &'a SQLiteSelect = self.selects[at];
        let mut found = BTreeSet::new();
        for value in select.given(column) {
            if let E::SQLiteColumn(column) = value {
                found.extend(self.column(at, column, null));
            }
        }
        if select.joins.iter().any(|join| join.kind != "INNER") {
            found.insert((at, column.input));
        }
        let relation = select.relation_column(column);
        if let Some((relation, field)) = relation.filter(|(relation, _)| self.open[*relation]) {
            let key = (relation, field, null);
            if !self.seen.contains_key(&key) {
                let value = &self.selects[relation].results[field].value;
                let below = needed(value, null, &mut |column, null| {
                    self.column(relation, column, null)
                });
                self.seen.insert(key, below);
            }
            found.extend(&self.seen[&key]);
        }
        found
    }
}

/// The JOINs of each SELECT that add no row with NULL for one side, or whose NULL rows a later test
/// leaves out: one in the `where`, in the `on` of a later JOIN of these, or, for a relation that is
/// `open`, in its reader. Each stands for an INNER one, also for SQLite.
fn narrow(ast: &SQLiteSelect, open: &[bool]) -> Vec<BTreeSet<usize>> {
    let selects: Vec<_> = ast.selects().collect();
    let mut narrow = vec![BTreeSet::new(); selects.len()];
    let mut needs = Needs {
        selects,
        open,
        seen: BTreeMap::new(),
        found: BTreeSet::new(),
    };
    // A relation stands before its reader.
    for (at, narrow) in narrow.iter_mut().enumerate().rev() {
        let select = needs.selects[at];
        needs.test(at, select.r#where.as_ref());
        for (last, join) in select.joins.iter().enumerate().rev() {
            let needed = |input| needs.found.contains(&(at, count(input)));
            let found = match join.kind.as_str() {
                "INNER" => true,
                "LEFT" => needed(last + 1),
                "RIGHT" => (0..=last).any(needed),
                "FULL" => needed(last + 1) && (0..=last).any(needed),
                _ => false,
            };
            if found {
                narrow.insert(last + 1);
                needs.test(at, join.on.as_ref());
            }
        }
    }
    narrow
}

/// The relations in which a test of their one reader leaves out rows as in the reader itself, and
/// SQLite runs it there: those not `stored` whose rows no other one of their rows changes. It runs
/// it in each operand of a set operation that numbers no copies.
fn open(ast: &SQLiteSelect, stored: &[bool]) -> Vec<bool> {
    (ast.relations.iter().zip(stored))
        .map(|(SQLiteRelation { select, .. }, stored)| {
            !stored
                && (select.set.as_ref()).map_or_else(|| select.unlimited(), |set| !set.numbers())
        })
        .collect()
}

/// The SELECTs whose rows a JOIN or an `EXISTS` looks for, also in what reads them.
pub(super) fn looked_for(ast: &SQLiteSelect) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let selects: Vec<_> = ast.selects().collect();
    // A reader stands behind what it reads.
    for (at, select) in selects.iter().enumerate().rev() {
        let tests = select.set.is_none() && !select.nested.is_empty();
        if found.contains(&at) || !select.joins.is_empty() || tests {
            found.extend(select.reads.values());
        }
    }
    found
}

/// Up to [`COMPOUND`] of the tables whose rows the first operand of the set operation that `select`
/// reads is made of.
pub(super) fn first_tables<'a>(
    ast: &'a SQLiteSelect,
    select: &'a SQLiteSelect,
) -> BTreeSet<&'a str> {
    let mut tables: BTreeSet<_> = (select.nested.iter().take(1))
        .map(|input| input.table.as_str())
        .collect();
    let mut open: Vec<_> = select.reads.get(&1).into_iter().collect();
    let mut seen = BTreeSet::new();
    while let Some(at) = open.pop() {
        if seen.insert(at) {
            let below = &ast.relations[*at].select;
            tables.insert(&below.table);
            tables.extend(below.joins.iter().map(|join| join.table.as_str()));
            // The operands of a set that are sources are inputs of its own.
            let operands = below.nested.iter().filter(|_| below.set.is_some());
            tables.extend(operands.map(|operand| operand.table.as_str()));
            open.extend(below.below());
        }
    }
    tables.remove("");
    tables.into_iter().take(COMPOUND).collect()
}

/// Which relations SQLite writes into their readers and then moves the inputs of: those not `stored`
/// whose rows are rows of their inputs, or of the operands of a UNION ALL. It can write one with a
/// RIGHT or FULL JOIN in too.
fn taken(relations: &[SQLiteRelation], stored: &[bool]) -> Vec<bool> {
    let outer = |join: &Arc<SQLiteJoin>| matches!(join.kind.as_str(), "RIGHT" | "FULL");
    (relations.iter().zip(stored))
        .map(|(SQLiteRelation { select, .. }, stored)| {
            !stored
                && (select.row_wise() && !select.joins.iter().any(outer)
                    || select.union_all().is_some())
        })
        .collect()
}

/// Whether SQLite, which writes a relation with LEFT JOINs into its reader, must read the FROM
/// input of the relation before the rows of `column`. A reader that finds the relation by it alone
/// takes the product of both. SQLite reads no right side of a LEFT JOIN before the left one, but
/// where a comparison that no NULL passes makes it an INNER JOIN. `found` says that a reader of
/// this SELECT compares the column so, and `fixed` that the SQL writes the JOIN of the relation as
/// CROSS JOIN. SQLite then reads no input after an outer JOIN in the relation before the FROM one.
fn late(
    relations: &[SQLiteRelation],
    taken: &[bool],
    behind: &[BTreeSet<usize>],
    select: &SQLiteSelect,
    column: &SQLiteColumn,
    found: bool,
    fixed: bool,
) -> bool {
    let input = index(column.input, select.inputs().len());
    let Some(at) = select.reads.get(&input).filter(|at| taken[**at]) else {
        return false;
    };
    let below = &relations[*at].select;
    let result = &below.results[index(column.field, below.results.len())];
    let E::SQLiteColumn(own) = &result.value else {
        return false;
    };
    let field = |column: &SQLiteColumn| (column.input, column.field);
    let found = found || strict(select, &inner(select), field).contains(&field(column));
    if below.set.is_some() {
        return (below.given(own).into_iter()).any(|value| {
            matches!(value, E::SQLiteColumn(own)
                if late(relations, taken, behind, below, own, found, fixed))
        });
    }
    let own_input = index(own.input, below.joins.len() + 1);
    // SQLite looks at the inputs in their order: it makes a LEFT JOIN an INNER one, or takes a
    // relation in and starts again. The `on` of the first can so change the JOINs before it.
    let mut inner = inner(below);
    let mut open: BTreeSet<_> = (1..=below.joins.len())
        .filter(|alias| below.reads.get(alias).is_some_and(|at| taken[*at]))
        .collect();
    let mut again = true;
    while again {
        again = false;
        for alias in 1..=below.joins.len() {
            if (found && alias == own_input)
                || strict(below, &inner, |column| column.input).contains(&count(alias))
            {
                inner.insert(alias);
            }
            if open.remove(&alias) {
                again = true;
                break;
            }
        }
    }
    // Whether SQLite can go from each input to the FROM input by the tests alone: by an `==` on a
    // field, and over no CROSS JOIN, also none that `behind` makes.
    let mut free = vec![true];
    for (alias, join) in (1..=own_input).zip(&below.joins) {
        let linked = (join.on.as_ref()).is_some_and(|on| {
            (0..alias).any(|other| free[other] && !sought(on, count(other)).is_empty())
        });
        let moves = |alias| inner.contains(&alias) && !behind[*at].contains(&alias);
        free.push(linked && moves(alias) && (!fixed || (1..alias).all(moves)));
    }
    !free[own_input] || late(relations, taken, behind, below, own, found, fixed)
}

/// Where the values of a column come from.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    /// A column of a table, also of one that relations pass on.
    Table,
    /// The same of literal rows, whose columns have no type affinity.
    Values,
    /// The relation that computes it, and its position there.
    Computed(usize, usize),
}

impl Origin {
    /// That of a column which `select` reads. `origins` are those of the relations before it.
    pub(super) fn of(origins: &[Vec<Self>], select: &SQLiteSelect, column: &SQLiteColumn) -> Self {
        let input = usize::try_from(column.input).unwrap_or(usize::MAX);
        match select.reads.get(&input).and_then(|at| origins.get(*at)) {
            Some(columns) => columns[index(column.field, columns.len())],
            None if select.values.contains_key(&input) => Self::Values,
            None => Self::Table,
        }
    }

    /// Those of the columns of each relation.
    fn relations(ast: &SQLiteSelect) -> Vec<Vec<Self>> {
        let mut origins: Vec<Vec<Self>> = Vec::new();
        for (at, SQLiteRelation { select, .. }) in ast.relations.iter().enumerate() {
            let columns = (select.results.iter().enumerate()).map(|(field, result)| {
                let computed = Self::Computed(at, field);
                match (&result.value, &select.set) {
                    // SQLite gives the column of a set operation an affinity if each operand has it.
                    (E::SQLiteColumn(own), Some(set)) => {
                        let zero = (set.columns.iter())
                            .any(|column| column.zero && count(column.position) == own.field);
                        let given = select.given(own);
                        let passes = |value: &&SQLiteExpression| passed(&origins, select, value);
                        match !zero && given.iter().all(passes) {
                            true => Self::Table,
                            false => computed,
                        }
                    }
                    (E::SQLiteColumn(below), None)
                        if !below.converts()
                            && select.grouping_sets.is_empty()
                            && !select.float_keys.contains(&(below.input, below.field))
                            && !select.float_picks.contains(&result.subject) =>
                    {
                        Self::of(&origins, select, below)
                    }
                    _ => computed,
                }
            });
            let columns = columns.collect();
            origins.push(columns);
        }
        origins
    }

    pub(super) fn computed(self) -> bool {
        matches!(self, Self::Computed(..))
    }
}

/// Whether `value`, which `select` reads, is a column of a table as it stands.
fn passed(origins: &[Vec<Origin>], select: &SQLiteSelect, value: &SQLiteExpression) -> bool {
    matches!(value, E::SQLiteColumn(column)
        if !column.converts() && Origin::of(origins, select, column) == Origin::Table)
}

/// The `keys` by which the SELECT `at` sorts, groups or compares its rows that SQLite must not take
/// from the order of a table. Where a unique field of a table is one and another key reads another
/// input or a subquery, it sorts less for a product of the inputs, which keeps the order of that field, than for
/// rows that it finds by an index of its own. The product looks cheap where it expects few rows of
/// one input. Not a key by which a reader's `where` picks rows of a relation: an index of the
/// table finds them. None where an [`early`](SQLiteSelect::early) end keeps the order of the first
/// and SQLite needs no product for it ([`Order::keeps`]).
pub(super) fn mixed(
    ast: &SQLiteSelect,
    stored: &[bool],
    at: usize,
    keys: &[&SQLiteExpression],
    early: bool,
) -> BTreeSet<usize> {
    let select = ast.selects().nth(at).unwrap_or(ast);
    let columns: Vec<_> = (keys.iter().enumerate())
        .filter_map(|(position, key)| match key {
            E::SQLiteColumn(key) if !key.converts() => Some((position, key)),
            _ => None,
        })
        .collect();
    if keys.len() < 2 || columns.is_empty() {
        return BTreeSet::new();
    }
    let picks = picked(ast);
    let picked = |key: &SQLiteColumn| {
        (select.results.iter().enumerate()).any(|(field, result)| {
            matches!(&result.value,
                E::SQLiteColumn(own) if (own.input, own.field) == (key.input, key.field))
                && picks.contains(&(at, field))
        })
    };
    let expected = expected(ast, stored);
    let taken = taken(&ast.relations, stored);
    let mut order = Order::of(ast, &taken, &expected, at);
    let read: BTreeSet<_> = keys.iter().flat_map(|key| order.read(at, key)).collect();
    // It stops late where a test leaves out rows before the last that it returns, but for a test that
    // reads the input of the first key alone, beside a subquery's own: SQLite runs it before it reads
    // the others. In a UNION ALL it reads the few rows for each row of every operand.
    let mut first = order.read(at, keys[0]);
    first.insert(usize::MAX);
    let stops = early
        && (0..order.parts.len()).all(|n| {
            let part = order.parts[n];
            order.selects[part].set.is_none()
                && (order.selects[part].r#where.iter())
                    .all(|test| order.read(part, test).is_subset(&first))
        });
    let ties = if stops { order.unique() } else { Vec::new() };
    let sorts = |key: &SQLiteColumn| {
        order.place(at, key).is_some_and(|(place, unique)| {
            order.tables[place] && !(stops && order.keeps(place, unique, &ties))
        })
    };
    // The order of a table gives no value of a subquery either.
    let other = read.len() > 1
        || (keys.iter()).any(|key| subquery(key, &|column| recomputed(ast, select, column)));
    let mixed = order.small.contains(&true) && other;
    let mut found: BTreeSet<_> = (columns.into_iter())
        .filter(|(_, key)| mixed && sorts(key) && !picked(key))
        .map(|(position, _)| position)
        .collect();
    let sorts = select.group_by.is_empty() && select.distinct.is_none();
    if sorts && ast.selects().any(|select| select.union_all().is_some()) {
        for alias in select.reads.range(..=select.joins.len()) {
            found.extend(mixed_below(ast, stored, select, *alias.0, keys, early));
        }
    }
    found
}

/// The [`mixed`] ones of `keys`, by which `select` sorts its rows, in the relation that it reads as
/// `alias`: SQLite sorts each operand of a set operation that compares its rows, and writes the sort
/// of a reader into each operand of a UNION ALL.
pub(super) fn mixed_below(
    ast: &SQLiteSelect,
    stored: &[bool],
    select: &SQLiteSelect,
    alias: usize,
    keys: &[&SQLiteExpression],
    early: bool,
) -> BTreeSet<usize> {
    let Some(at) = select.reads.get(&alias).copied().filter(|at| !stored[*at]) else {
        return BTreeSet::new();
    };
    let below = &ast.relations[at].select;
    let none = E::SQLiteLiteral(Arc::new(SQLiteLiteral {
        value: LiteralValue::None,
        subject: below.subject,
    }));
    let values: Vec<_> = (keys.iter())
        .map(|key| match key {
            E::SQLiteColumn(key) if key.input == count(alias) => {
                &below.results[index(key.field, below.results.len())].value
            }
            _ => &none,
        })
        .collect();
    if let Some(set) = below.union_all() {
        return ((1..).zip(&set.operands))
            .flat_map(|(alias, operand)| {
                let given = |value: &&SQLiteExpression| match value {
                    E::SQLiteColumn(own) => set.given(operand, own.field).map(lifted),
                    _ => None,
                };
                let values: Vec<_> = (values.iter())
                    .map(|value| given(value).unwrap_or(&none))
                    .collect();
                mixed_below(ast, stored, below, alias, &values, false)
            })
            .collect();
    }
    if !below.row_wise() || below.joins.is_empty() && below.reads.is_empty() {
        return BTreeSet::new();
    }
    mixed(ast, stored, at, &values, early)
}

/// The column behind `value`, which an operand of a set operation gives in the form of the others.
pub(super) fn lifted(value: &SQLiteExpression) -> &SQLiteExpression {
    match value {
        E::SQLiteScaled(n) => &n.operand,
        E::SQLiteDecimal(n) => n.operands.first().unwrap_or(value),
        _ => value,
    }
}

/// The columns of the relations, each by its position there, by which the `where` of a reader picks
/// rows, also through a set operation, into whose operands SQLite copies the test where they number
/// no copies.
fn picked(ast: &SQLiteSelect) -> BTreeSet<(usize, usize)> {
    let mut found = BTreeSet::new();
    let selects: Vec<_> = ast.selects().collect();
    // A reader stands behind what it reads.
    for (at, select) in selects.iter().enumerate().rev() {
        if let Some(test) = &select.r#where {
            found.extend((columns(test).into_iter()).filter_map(|(input, field)| {
                let relation = select.reads.get(&usize::try_from(input).ok()?)?;
                Some((*relation, usize::try_from(field).ok()?))
            }));
        }
        if (select.set.as_ref()).is_some_and(|set| !set.numbers()) {
            for (field, result) in select.results.iter().enumerate() {
                if let E::SQLiteColumn(own) = &result.value
                    && found.contains(&(at, field))
                {
                    found.extend(
                        (select.given(own).into_iter()).filter_map(|value| match value {
                            E::SQLiteColumn(column) => select.relation_column(column),
                            _ => None,
                        }),
                    );
                }
            }
        }
    }
    found
}

/// The position of the first ORDER BY key of `select` of which SQLite 3.53.1 would lose the direction or
/// the place of NULL. Where the ORDER BY has the keys of the GROUP BY, and SQLite reads the rows of a
/// relation in the order of one of them, it returns the groups as they come and does not look which way
/// the relation sorts. With a `+` before one key the two lists differ, and SQLite sorts the groups. So
/// it does where they differ already, but two columns can be one of a relation further down.
pub(super) fn turned(ast: &SQLiteSelect, stored: &[bool], select: &SQLiteSelect) -> Option<usize> {
    let keys = &select.order_by;
    // A NULLS word that moves NULL from SQLite's own place is another list too.
    let moved = |key: &Arc<SQLiteKey>| moves_null(key.way());
    if keys.len() != select.group_by.len() || keys.iter().any(moved) {
        return None;
    }
    let mut nodes = select.roots();
    let mut ordered = false;
    while let Some(node) = nodes.pop() {
        ordered |= matches!(&node, E::SQLiteAggregate(n)
            if !matches!(lookup(FUNCTIONS, &n.function), Some("COUNT" | "MIN" | "MAX")));
        nodes.extend(_children(&node));
    }
    keys.iter().position(|key| {
        let mut select = select;
        let mut value = select.key(key);
        // SQLite writes a relation into its reader, also one with a FULL JOIN, and drops an ORDER BY
        // without a LIMIT, but not that of one that groups, nor for an aggregate for which the order
        // can matter.
        while let E::SQLiteColumn(column) = value
            && !column.converts()
            && let Some((at, field)) = select.relation_column(column)
        {
            select = &ast.relations[at].select;
            value = &select.results[index(count(field), select.results.len())].value;
            let kept =
                ordered || stored[at] || select.limit.is_some() || !select.group_by.is_empty();
            if kept && !select.order_by.is_empty() {
                return select.order_by.iter().any(|below| {
                    let same = match (select.key(below), value) {
                        (E::SQLiteColumn(a), E::SQLiteColumn(b)) => {
                            (a.input, a.field) == (b.input, b.field)
                        }
                        (E::SQLiteColumn(_), _) | (_, E::SQLiteColumn(_)) => false,
                        _ => true,
                    };
                    same && below.way() != key.way()
                });
            }
            // It sorts the rows that a set operation compares by each column, NULL first.
            if select.set.as_ref().is_some_and(SQLiteSet::compares) {
                return key.way().0;
            }
            if stored[at] || !select.row_wise() {
                return false;
            }
        }
        false
    })
}

/// The outputs of a `distinct` that SQLite must not take from the order of a table: the [`mixed`]
/// ones, and those of the [`null_keys`](SQLiteSelect::null_keys) before an `early` end ([`skipped`]).
pub(super) fn compared(
    ast: &SQLiteSelect,
    select: &SQLiteSelect,
    stored: &[bool],
    at: usize,
) -> BTreeSet<usize> {
    if select.distinct.is_none() {
        return BTreeSet::new();
    }
    let outputs: Vec<_> = select.results.iter().map(|result| &result.value).collect();
    let mut found = mixed(ast, stored, at, &outputs, select.early());
    if select.early() {
        found.extend(select.null_keys().filter_map(|(_, output)| output));
    }
    found
}

/// The `order by` keys of the SELECT `at` that stand with a `+`, without which SQLite 3.53.1 can lose
/// rows of a `distinct`. For a key that [moves NULL](SQLiteKey::moves_null) it reads an index in two
/// passes, one over the values and one over the NULLs. If the index sorts the outputs too, and
/// ANALYZE counted 12 rows or more for each of them, it jumps from value to value, and the jump that
/// finds no further one ends the read, also before the second pass. With the `+` SQLite sorts the
/// values that it finds. An `early` end needs the order of the index: there the output has the `+`
/// ([`compared`]), and nothing jumps. A `distinct` without an `order by` takes that of the relation
/// that SQLite writes into it.
pub(super) fn skipped(ast: &SQLiteSelect, at: usize) -> BTreeSet<usize> {
    let select = ast.selects().nth(at).unwrap_or(ast);
    if select.distinct.is_some() {
        return (select.null_keys())
            .filter(|(_, output)| output.is_none() || !select.early())
            .map(|(position, _)| position)
            .collect();
    }
    let taken = (ast.selects().filter(|select| select.distinct.is_some())).any(|mut reader| {
        while reader.order_by.is_empty()
            && reader.joins.is_empty()
            && let Some(below) = reader.reads.get(&0)
            && ast.relations[*below].select.row_wise()
        {
            if *below == at {
                return true;
            }
            reader = &ast.relations[*below].select;
        }
        false
    });
    (select.order_by.iter().enumerate())
        .filter(|(_, key)| taken && key.moves_null())
        .map(|(position, _)| position)
        .collect()
}

/// The columns that each relation computes and by which SQLite can find rows: those that an `on`,
/// a WHERE or an `EXISTS` compares, and the keys of the rows before an asof JOIN, which joins a
/// source. It can start from either side of an INNER JOIN, and it makes one of an outer JOIN whose
/// NULL rows another test leaves out. One without a CAST would lose its index to a column that
/// another reader gives one. A relation that passes such a column on passes its affinity on. The
/// CAST of a column of a `distinct` keeps SQLite from the order of a table ([`mixed`]). For a column
/// of a set operation the relation that computes it in an operand writes the CAST, where there is
/// one: SQLite writes a reader into the operands of a UNION ALL, and an index holds only a column.
pub(super) fn casts(ast: &SQLiteSelect, stored: &[bool]) -> Vec<BTreeSet<usize>> {
    let mut casts: Vec<_> = (ast.relations.iter().enumerate())
        .map(|(at, SQLiteRelation { select, .. })| compared(ast, select, stored, at))
        .collect();
    let origins = Origin::relations(ast);
    for select in ast.selects() {
        let mut found = |column: &SQLiteColumn| {
            let mut open = vec![Origin::of(&origins, select, column)];
            while let Some(origin) = open.pop() {
                let Origin::Computed(relation, field) = origin else {
                    continue;
                };
                let select = &ast.relations[relation].select;
                let value = &select.results[field].value;
                // The read of a `Decimal` is a CAST already.
                if matches!(value, E::SQLiteColumn(n) if n.cast()) || !casts[relation].insert(field)
                {
                    continue;
                }
                if let E::SQLiteColumn(own) = value {
                    open.extend(
                        (select.given(own).into_iter()).filter_map(|value| match value {
                            E::SQLiteColumn(n) if !n.converts() => {
                                Some(Origin::of(&origins, select, n))
                            }
                            _ => None,
                        }),
                    );
                }
            }
        };
        let on = select.joins.iter().filter_map(|join| join.on.as_ref());
        for test in on.chain(&select.r#where) {
            (0..=select.joins.len())
                .flat_map(|input| sought(test, count(input)))
                .for_each(|(column, _)| found(column));
        }
        for (_, keys) in select
            .joins
            .iter()
            .filter_map(|join| join.latest.split_last())
        {
            keys.iter().for_each(|key| found(&key.earlier));
        }
        let mut open = select.roots();
        while let Some(node) = open.pop() {
            if let E::SQLiteExists(n) = &node
                && let Some(predicate) = &n.predicate
            {
                (sought(predicate, n.input).into_iter()).for_each(|(column, _)| found(column));
            }
            open.extend(_children(&node));
        }
    }
    casts
}

/// How SQLite reads a relation.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rows {
    /// Its rows are rows of its tables.
    Joined,
    /// SQLite computes it by itself.
    Whole,
    /// It groups, of which SQLite expects at most 100 rows, or a test keeps those with one value
    /// of a window, of which it expects 20.
    Few,
}

/// How a test asks for one value of a column.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Asks {
    /// It is the test, a `Bool`.
    True,
    /// It equals a value that reads no input.
    Value,
    /// It equals a `Bool` constant, as at least half of the rows of one of its two values do.
    Bool,
}

/// The inputs of which a test keeps the rows with one value of a window, or with one `Bool` of a
/// relation that SQLite computes by itself. SQLite takes both for few rows.
struct Picks<'a> {
    selects: Vec<&'a SQLiteSelect>,
    /// The relations in which SQLite runs a test of the reader.
    open: Vec<bool>,
    /// The answers for the columns of the relations, so that each is looked at once.
    seen: BTreeMap<(usize, usize, Asks, bool), bool>,
    /// These inputs of each SELECT.
    found: Vec<BTreeSet<usize>>,
}

impl Picks<'_> {
    /// Whether `test` keeps such rows of an input of the SELECT `at`, which runs it where `runs`.
    fn test(&mut self, at: usize, test: &SQLiteExpression, runs: bool) -> bool {
        match test {
            E::SQLiteLogical(n) if n.operator == "AND" => {
                let left = self.test(at, &n.left, runs);
                self.test(at, &n.right, runs) || left
            }
            E::SQLiteColumn(n) => self.column(at, n, Asks::True, runs),
            _ => (equated(test).into_iter())
                .filter(|(_, value)| !reads(value, &|_| true))
                .fold(false, |found, (column, value)| {
                    let asks = match value {
                        E::SQLiteLiteral(n) if matches!(n.value, LiteralValue::Bool(_)) => {
                            Asks::Bool
                        }
                        _ => Asks::Value,
                    };
                    self.column(at, column, asks, runs) || found
                }),
        }
    }

    /// The same for a test of one column. Each SELECT on the way to the window has such an input:
    /// SQLite writes the relations between into their readers.
    fn column(&mut self, at: usize, column: &SQLiteColumn, asks: Asks, runs: bool) -> bool {
        fn windowed(node: &SQLiteExpression) -> bool {
            matches!(node, E::SQLiteWindow(_)) || _children(node).iter().any(windowed)
        }
        let Some((relation, field)) = self.selects[at].relation_column(column) else {
            return false;
        };
        let below = runs && self.open[relation];
        let key = (relation, field, asks, below);
        let found = self.seen.get(&key).copied().unwrap_or_else(|| {
            let select = self.selects[relation];
            let found = match &select.results[field].value {
                E::SQLiteColumn(own) if select.set.is_some() => (select.given(own).into_iter())
                    .fold(false, |found, value| match value {
                        E::SQLiteColumn(n) => self.column(relation, n, asks, below) || found,
                        _ => found,
                    }),
                value if asks == Asks::True => self.test(relation, value, below),
                E::SQLiteColumn(n) => self.column(relation, n, asks, below),
                value => windowed(value),
            };
            found || (asks == Asks::Bool && !select.row_wise())
        });
        self.seen.insert(key, found);
        if found && runs {
            self.found[at].extend(usize::try_from(column.input));
        }
        found
    }
}

/// What SQLite expects of the relations and the inputs that it reads.
struct Expected {
    rows: Vec<Rows>,
    /// The inputs of each SELECT of which it expects few rows, however many they have.
    few: Vec<BTreeSet<usize>>,
    /// The JOINs of each SELECT that stand for an INNER one ([`narrow`]).
    narrow: Vec<BTreeSet<usize>>,
    origins: Vec<Vec<Origin>>,
}

/// `stored` says which relations SQLite computes once, before anything reads them.
fn expected(ast: &SQLiteSelect, stored: &[bool]) -> Expected {
    let open = open(ast, stored);
    let narrow = narrow(ast, &open);
    let selects: Vec<_> = ast.selects().collect();
    let found = vec![BTreeSet::new(); selects.len()];
    let seen = BTreeMap::new();
    let mut picks = Picks {
        selects,
        open,
        seen,
        found,
    };
    let mut rows: Vec<Rows> = Vec::new();
    for (at, select) in ast.selects().enumerate() {
        let on = (narrow[at].iter()).filter_map(|alias| select.joins[*alias - 1].on.as_ref());
        let picked = (on.chain(&select.r#where))
            .filter(|test| picks.test(at, test, true))
            .count();
        let own = match select {
            _ if !select.group_by.is_empty()
                || (select.qualify.as_ref()).is_some_and(|test| test.operator == "=")
                || picked > 0 =>
            {
                Rows::Few
            }
            _ if !select.row_wise() => Rows::Whole,
            _ => Rows::Joined,
        };
        let below = select.reads.values().map(|below| rows[*below]);
        rows.push(below.fold(own, Ord::max));
    }
    let mut few = picks.found;
    for (select, few) in ast.selects().zip(&mut few) {
        few.extend(
            (select.reads.range(..=select.joins.len()))
                .filter(|(_, relation)| rows[**relation] == Rows::Few)
                .map(|(input, _)| *input),
        );
        // The rows of a set operation are those of its operands.
        if select.set.is_some()
            && (!few.is_empty() || (select.reads.values()).any(|below| rows[*below] == Rows::Few))
        {
            few.insert(0);
        }
    }
    Expected {
        rows,
        few,
        narrow,
        origins: Origin::relations(ast),
    }
}

/// Whether no index of a table holds the values that the rows of `input` are joined by.
fn unindexed(origins: &[Vec<Origin>], select: &SQLiteSelect, input: usize) -> bool {
    (select.joins.iter().filter_map(|join| join.on.as_ref()))
        .flat_map(|on| sought(on, count(input)))
        .any(|(column, _)| Origin::of(origins, select, column).computed())
}

/// An input in a FROM clause.
#[derive(Clone)]
pub(super) struct Step<'a> {
    pub(super) input: usize,
    /// The kind of the JOIN. Empty for the first input.
    pub(super) kind: &'a str,
    /// Its `on`, in parts where the inputs stand in another order than in the source, each with the
    /// JOIN that has it there.
    pub(super) tests: Vec<(usize, &'a SQLiteExpression)>,
}

impl Step<'_> {
    /// Whether it gives a row of the inputs before it that has no partner.
    pub(super) fn outer(&self) -> bool {
        matches!(self.kind, "LEFT" | "FULL")
    }

    /// Whether SQLite takes the JOIN for an INNER one, where those of the source in `narrow` are.
    pub(super) fn inner(&self, narrow: &BTreeSet<usize>) -> bool {
        !self.tests.is_empty() && (self.kind == "INNER" || narrow.contains(&self.input))
    }
}

/// How the SQL writes the FROM clause of each SELECT.
pub(super) struct Written<'a> {
    /// The inputs that must stand behind those before them.
    pub(super) behind: Vec<BTreeSet<usize>>,
    pub(super) steps: Vec<Vec<Step<'a>>>,
}

/// An `==` that finds the rows of an input by a value of others.
struct Tie {
    /// The input with which it stands.
    on: (usize, usize),
    /// The input, as its place in the list of [`Order`].
    place: usize,
    /// The inputs that the value reads.
    from: BTreeSet<usize>,
    /// Whether a relation computes the column, and the other one.
    computed: (bool, bool),
}

/// The inputs of one SELECT as SQLite sees them, in their order: those of a relation that it writes
/// into its reader stand in the place of the relation. It moves an INNER JOIN before others, and
/// starts from an input of which it expects few rows. It then pairs these with the rows of another
/// input that no test ties to them. So it can start from one of these inputs alone, where each other
/// that it can move is found by the values of that one. The JOINs that `behind` names must stand
/// behind the inputs before them, where SQLite keeps a CROSS JOIN. SQLite would also pair the few
/// rows with the inputs of a relation before the one by which its reader finds it, so beside few
/// rows the relation begins with that input.
struct Order<'a, 'b> {
    selects: Vec<&'a SQLiteSelect>,
    taken: &'b [bool],
    expected: &'b Expected,
    /// The places of each input of a SELECT, and its relation if SQLite writes it into the reader.
    places: BTreeMap<(usize, usize), (Range<usize>, Option<usize>)>,
    /// SELECTs in `places`, once each and in relation order.
    parts: Vec<usize>,
    /// Whether SQLite expects few rows of the input at a place, and whether it is a table.
    small: Vec<bool>,
    tables: Vec<bool>,
    ties: Vec<Tie>,
    /// The inputs that a column of a relation reads, so that each is looked at once.
    seen: BTreeMap<(usize, usize), BTreeSet<usize>>,
    /// The inputs that must stand behind those before them, and their places.
    written: Written<'a>,
    after: BTreeSet<usize>,
    /// The inputs before the next one that SQLite can move, and the one of few rows among them.
    free: Vec<usize>,
    start: Option<Range<usize>>,
    /// The place of the last `cross join`. What follows that stays behind the inputs before it, by
    /// itself, and can stand before it.
    crossed: usize,
    /// The JOINs of the relations around the next input, but for one that SQLite starts from.
    around: Vec<(usize, usize)>,
}

/// The inputs of `select` as the source has them.
fn authored(select: &SQLiteSelect) -> Vec<Step<'_>> {
    let from = Step {
        input: 0,
        kind: "",
        tests: Vec::new(),
    };
    let joins = (1..).zip(&select.joins).map(|(input, join)| Step {
        input,
        kind: &join.kind,
        tests: join.on.iter().map(|on| (input, on)).collect(),
    });
    std::iter::once(from).chain(joins).collect()
}

impl<'a, 'b> Order<'a, 'b> {
    /// The inputs of the SELECT `at` in order.
    fn of(ast: &'a SQLiteSelect, taken: &'b [bool], expected: &'b Expected, at: usize) -> Self {
        let mut steps = ast.selects().map(authored).collect();
        loop {
            let mut order = Self::with(ast, taken, expected, at, steps);
            let next = (order.elsewhere()).find_map(|(at, steps)| Some((at, steps?)));
            let Some((relation, sequence)) = next else {
                order.walk(at, true);
                return order;
            };
            steps = order.written.steps;
            steps[relation] = sequence;
        }
    }

    fn with(
        ast: &'a SQLiteSelect,
        taken: &'b [bool],
        expected: &'b Expected,
        at: usize,
        steps: Vec<Vec<Step<'a>>>,
    ) -> Self {
        let mut order = Self {
            selects: ast.selects().collect(),
            taken,
            expected,
            places: BTreeMap::new(),
            parts: Vec::new(),
            small: Vec::new(),
            tables: Vec::new(),
            ties: Vec::new(),
            seen: BTreeMap::new(),
            written: Written {
                behind: vec![BTreeSet::new(); ast.relations.len() + 1],
                steps,
            },
            after: BTreeSet::new(),
            free: Vec::new(),
            start: None,
            crossed: 0,
            around: Vec::new(),
        };
        order.list(at);
        order
            .parts
            .extend(order.places.keys().map(|(part, _)| *part));
        order.parts.dedup();
        for n in 0..order.parts.len() {
            order.tie(order.parts[n]);
        }
        order
    }

    fn list(&mut self, at: usize) {
        let select = self.selects[at];
        let narrow = &self.expected.narrow[at];
        for n in 0..self.written.steps[at].len() {
            let step = &self.written.steps[at][n];
            let (input, first) = (step.input, self.small.len());
            let moves = n == 0 || step.inner(narrow);
            let relation = (select.reads.get(&input).copied())
                .filter(|relation| moves && self.taken[*relation]);
            if let Some(relation) = relation {
                self.list(relation);
            } else {
                self.small.push(self.expected.few[at].contains(&input));
                self.tables.push(!select.reads.contains_key(&input));
            }
            let places = first..self.small.len();
            self.places.insert((at, input), (places, relation));
        }
    }

    fn tie(&mut self, at: usize) {
        let select = self.selects[at];
        let origins = &self.expected.origins;
        let computes = |column: &SQLiteColumn| Origin::of(origins, select, column).computed();
        let mut ties = Vec::new();
        let steps =
            (self.written.steps[at].iter()).filter(|step| step.inner(&self.expected.narrow[at]));
        for step in steps {
            for (column, value) in step.tests.iter().flat_map(|(_, on)| equated(on)) {
                let other = matches!(value, E::SQLiteColumn(other) if computes(other));
                ties.push((step.input, column, value, (computes(column), other)));
            }
        }
        for (input, column, value, computed) in ties {
            let from = self.read(at, value);
            if let Some((place, _)) = self.place(at, column)
                && !from.is_empty()
                && !from.contains(&place)
            {
                self.ties.push(Tie {
                    on: (at, input),
                    place,
                    from,
                    computed,
                });
            }
        }
    }

    /// The place of the input whose column `column` is, and whether it is a unique field of a table.
    /// None for one that a relation computes.
    fn place(&self, at: usize, column: &SQLiteColumn) -> Option<(usize, bool)> {
        let input = usize::try_from(column.input).ok()?;
        let (places, relation) = self.places.get(&(at, input))?;
        let Some(relation) = relation else {
            let unique = &self.selects[at].unique;
            return Some((places.start, unique.contains(&(column.input, column.field))));
        };
        let results = &self.selects[*relation].results;
        match &results[index(column.field, results.len())].value {
            E::SQLiteColumn(below) if !below.converts() => self.place(*relation, below),
            _ => None,
        }
    }

    /// The places of the inputs that `node` reads.
    fn read(&mut self, at: usize, node: &SQLiteExpression) -> BTreeSet<usize> {
        let E::SQLiteColumn(column) = node else {
            return (_children(node).iter())
                .flat_map(|child| self.read(at, child))
                .collect();
        };
        let input = index(column.input, self.selects[at].inputs().len());
        match self.places.get(&(at, input)).cloned() {
            Some((_, Some(relation))) => {
                let results = &self.selects[relation].results;
                let field = index(column.field, results.len());
                if let Some(found) = self.seen.get(&(relation, field)) {
                    return found.clone();
                }
                let found = self.read(relation, &results[field].value);
                self.seen.insert((relation, field), found.clone());
                found
            }
            Some((places, None)) => places.collect(),
            // An input of an EXISTS.
            None => BTreeSet::from([usize::MAX]),
        }
    }

    /// The tables of which the `on` of a JOIN finds one row by a unique field, and the inputs that
    /// it reads for that.
    fn unique(&mut self) -> Vec<(usize, BTreeSet<usize>)> {
        let mut ties = Vec::new();
        for n in 0..self.parts.len() {
            let part = self.parts[n];
            let select = self.selects[part];
            for on in select.joins.iter().filter_map(|join| join.on.as_ref()) {
                for (column, value) in equated(on) {
                    if let Some((place, true)) = self.place(part, column) {
                        ties.push((place, self.read(part, value)));
                    }
                }
            }
        }
        ties
    }

    /// Whether SQLite can keep the order of a field of the table at `place` while it finds the rows
    /// of a relation by an index that it builds. It cannot where the field is `unique` and each row
    /// finds one row of each other table: it then keeps that order for a product alone.
    fn keeps(&self, place: usize, unique: bool, ties: &[(usize, BTreeSet<usize>)]) -> bool {
        let mut one: BTreeSet<_> = (0..self.tables.len())
            .filter(|other| *other == place || !self.tables[*other])
            .collect();
        while let Some((next, _)) =
            (ties.iter()).find(|(found, from)| !one.contains(found) && from.is_subset(&one))
        {
            one.insert(*next);
        }
        !unique || one.len() < self.tables.len()
    }

    /// The ties of a JOIN that find the rows of its input by those before it.
    fn own(&self, on: (usize, usize)) -> Vec<&Tie> {
        let places = &self.places[&on].0;
        let before = |tie: &Tie| tie.from.iter().all(|from| *from < places.start);
        (self.ties.iter())
            .filter(|tie| tie.on == on && places.contains(&tie.place) && before(tie))
            .collect()
    }

    /// Whether SQLite finds the rows of the inputs `found` by an index over values of `from` alone.
    fn finds(&self, found: &Range<usize>, from: &Range<usize>) -> bool {
        (self.ties.iter()).any(|tie| {
            found.contains(&tie.place) && tie.from.iter().all(|place| from.contains(place))
        })
    }

    /// The relations beside an input of few rows that begin before the first input by which their
    /// reader finds them, the outermost first, whose readers stand last. Each with its inputs from
    /// that one on, if they can stand so.
    fn elsewhere(&self) -> impl Iterator<Item = (usize, Option<Vec<Step<'a>>>)> {
        let few = self.small.contains(&true);
        (self.places.keys().rev().filter(move |_| few)).filter_map(|on| {
            let place = self.own(*on).iter().map(|tie| tie.place).min()?;
            let mut at = self.places[on].1?;
            loop {
                let input = (0..=self.selects[at].joins.len())
                    .find(|input| self.places[&(at, *input)].0.contains(&place))?;
                if self.written.steps[at][0].input != input {
                    return Some((at, self.sequence(at, input)));
                }
                at = self.places[&(at, input)].1?;
            }
        })
    }

    /// The inputs of the SELECT `at` from `first` on: each is the next one in the source of which an
    /// index finds the rows by those before it, or else one that a test ties to them. A JOIN that can
    /// add a row for those before it keeps its place, and so do the ones after it. None where a test
    /// could stand nowhere, as those of an outer JOIN that came first, and for a SELECT that has such
    /// steps already.
    fn sequence(&self, at: usize, first: usize) -> Option<Vec<Step<'a>>> {
        let narrow = &self.expected.narrow[at];
        let steps = &self.written.steps[at];
        let end = (steps.iter().skip(1))
            .take_while(|step| step.inner(narrow) || step.kind == "LEFT" && !step.tests.is_empty())
            .count();
        if steps[0].input != 0 || first > end || !steps[first].inner(narrow) {
            return None;
        }
        let inputs = |on: &SQLiteExpression| -> BTreeSet<usize> {
            let input = |input: &usize| reads(on, &|column| column.input == count(*input));
            (0..=end).filter(input).collect()
        };
        let mut open: Vec<_> = (steps[1..=end].iter())
            .filter(|step| step.inner(narrow))
            .flat_map(|step| step.tests.iter().map(|(join, on)| (*join, *on)))
            .flat_map(|(join, on)| conjuncts(on).into_iter().map(move |part| (join, part)))
            .map(|(join, part)| (inputs(part), (join, part)))
            .collect();
        let mut before = BTreeSet::from([first]);
        let mut found = vec![Step {
            input: first,
            kind: "",
            tests: Vec::new(),
        }];
        while found.len() <= end {
            // The next steps that can stand here, and whether an index finds the rows of each.
            let step = |input: usize| {
                let stands = |inputs: &BTreeSet<usize>| {
                    (inputs.iter()).all(|other| *other == input || before.contains(other))
                };
                let own = &steps[input];
                if input > 0 && !own.inner(narrow) {
                    let holds = own.tests.iter().all(|(_, on)| stands(&inputs(on)));
                    return holds.then(|| (true, own.clone()));
                }
                let here = || open.iter().filter(|(inputs, _)| stands(inputs));
                let tests: Vec<_> = here().map(|(_, test)| *test).collect();
                let sought = (tests.iter())
                    .flat_map(|(_, on)| sought(on, count(input)))
                    .any(|(column, _)| self.place(at, column).is_some());
                let step = Step {
                    input,
                    kind: "INNER",
                    tests,
                };
                (here().any(|(inputs, _)| inputs.contains(&input))).then_some((sought, step))
            };
            let (_, next) = (0..=end)
                .filter(|input| !before.contains(input))
                .filter_map(step)
                .min_by_key(|(found, _)| !found)?;
            before.insert(next.input);
            if next.kind == "INNER" {
                open.retain(|(inputs, _)| !inputs.is_subset(&before));
            }
            found.push(next);
        }
        found.extend_from_slice(&steps[end + 1..]);
        open.is_empty().then_some(found)
    }

    /// Whether the JOIN `on` must stand behind the inputs before it.
    fn waits(&self, on: (usize, usize), small: bool) -> bool {
        let places = &self.places[&on].0;
        let own = self.own(on);
        // SQLite would find the rows by an index of a table over the plain columns alone.
        let ways: BTreeSet<_> = own.iter().map(|tie| tie.computed).collect();
        // So it would by the values of one input before it reads another that keeps fewer rows: the
        // last one that stands behind, or the one that it starts from.
        let last = |tie: &&Tie| tie.from.intersection(&self.after).max().copied();
        let last = own.iter().filter_map(last).max().map(|last| last..last + 1);
        let split = (last.iter().chain(&self.start)).any(|input| {
            let reads = |tie: &&Tie| tie.from.iter().any(|from| input.contains(from));
            own.iter().any(reads) && !own.iter().all(reads)
        });
        // No index of a table holds the values of a column that a relation computes.
        let loose =
            |place: usize| (self.ties.iter()).any(|tie| tie.place == place && tie.computed.0);
        let start = self
            .start
            .iter()
            .filter(|start| small || !self.finds(places, start));
        let free = (self.free.iter()).filter(|place| {
            small && (loose(**place) || !self.finds(&(**place..**place + 1), places))
        });
        // A relation around the JOIN and not around the other input must be found by an input before
        // the JOIN, or the inputs before it would pair with those outside.
        let apart = |other: usize| {
            self.around.iter().all(|around| {
                self.places[around].0.start <= other
                    || (self.own(*around).iter()).any(|tie| tie.place < places.start)
            })
        };
        let paired = (start.map(|start| start.start))
            .chain(free.copied())
            .any(apart);
        (ways.len() > 1 || split || (paired && !own.is_empty()))
            && !(own.iter()).any(|tie| tie.from.range(..self.crossed).next().is_some())
    }

    /// Goes through the inputs of the SELECT `at`. `free` says whether SQLite can move its first.
    fn walk(&mut self, at: usize, free: bool) {
        let narrow = &self.expected.narrow[at];
        for place in 0..self.written.steps[at].len() {
            let step = &self.written.steps[at][place];
            let input = step.input;
            let on = (at, input);
            let (places, relation) = self.places[&on].clone();
            let small = self.small[places.clone()].contains(&true);
            let mut free = free;
            if place > 0 {
                if !step.inner(narrow) {
                    if step.kind == "CROSS" {
                        (self.free, self.start, self.crossed) = (Vec::new(), None, places.start);
                    }
                    continue;
                }
                free = !self.waits(on, small);
                if !free {
                    self.written.behind[at].insert(input);
                }
            }
            match relation {
                // SQLite starts from the relation, whatever stands before it.
                Some(relation) if place > 0 && small && free => {
                    let around = std::mem::take(&mut self.around);
                    let before = std::mem::take(&mut self.free);
                    self.walk(relation, true);
                    self.free.extend(before);
                    self.around = around;
                }
                Some(relation) => {
                    let around = self.around.len();
                    self.around.extend((place > 0).then_some(on));
                    self.walk(relation, free);
                    self.around.truncate(around);
                }
                None if free => self.free.push(places.start),
                None => {}
            }
            if place > 0 && !free {
                self.after.extend(places);
            } else if small && free {
                self.start = Some(places);
            }
        }
    }
}

/// Which relations SQLite computes once, before anything reads them.
pub(super) fn stored(ast: &SQLiteSelect) -> Vec<bool> {
    (ast.relations.iter())
        .map(|relation| relation.materialized)
        .collect()
}

/// The FROM clauses, their INNER joins and column origins for this one materialization plan.
pub(super) fn written<'a>(
    ast: &'a SQLiteSelect,
    stored: &[bool],
) -> (Written<'a>, Vec<BTreeSet<usize>>, Vec<Vec<Origin>>) {
    let taken = taken(&ast.relations, stored);
    let expected = expected(ast, stored);
    let selects = ast.relations.len() + 1;
    let mut written = Written {
        behind: vec![BTreeSet::new(); selects],
        steps: vec![Vec::new(); selects],
    };
    for at in (0..selects).rev() {
        // One that SQLite writes into its reader stands in the order of that.
        if written.steps[at].is_empty() {
            let mut order = Order::of(ast, &taken, &expected, at);
            for part in order.parts {
                written.behind[part] = std::mem::take(&mut order.written.behind[part]);
                written.steps[part] = std::mem::take(&mut order.written.steps[part]);
            }
        }
    }
    (written, expected.narrow, expected.origins)
}
