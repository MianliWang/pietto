//! MySQL relation forms: merges, NULL-extension markers, stored relations read twice, copies, semijoins.

use super::*;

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
        let inputs = match &unit {
            Unit::Row(body) if body.aggregation.is_none() && body.window.is_none() => {
                match &body.scan {
                    Scan::Named(scan) => vec![Producer::Unit(scan.body.clone())],
                    Scan::Stage(scan) => vec![Producer::Unit(Unit::Row(scan.body.clone()))],
                    Scan::Join(scan) => vec![Producer::Unit(Unit::Join(scan.body.clone()))],
                    Scan::Result(scan) => vec![Producer::Unit(Unit::Row(scan.body.clone()))],
                    Scan::Source(_) => Vec::new(),
                }
            }
            Unit::Result(body) if body.distinct.is_none() && body.limit.is_none() => {
                vec![Producer::Unit(Unit::Row(body.scan.body.clone()))]
            }
            Unit::Join(join) if join.kind() != AuthoredJoinKind::Full => {
                let (left, right) = &join.inputs;
                let mut inputs = vec![left.producer.clone()];
                // The right input of a semi JOIN stands in its subquery.
                if join.membership.is_none() {
                    inputs.push(right.producer.clone());
                }
                inputs
            }
            _ => continue,
        };
        if found.insert(unit) {
            pending.extend(inputs);
        }
    }
    found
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
        has(|node| matches!(node, RowValue::SQLBlockRead(_)))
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

/// Blocker details of `mysql_repeated_read`.
pub const MYSQL_STORED_READ_TWICE: &str = "relation_read_limit_exceeded";
pub const MYSQL_EVERY_ROW_READ_TWICE: &str = "outer_relation_read_limit_exceeded";

/// Whether MySQL stores a CTE unit in a temporary table instead of merging it into its readers:
/// None when it merges it, else whether the table can hold more than one row. `limited` is a
/// unit that ends in `every_row`.
fn mysql_stored(unit: &Unit, limited: bool) -> Option<bool> {
    let subquery = |column: &RowColumn| {
        let RowColumn::Value(column) = column else {
            return false;
        };
        rows::value_nodes(&column.value)
            .iter()
            .any(|node| matches!(node, RowValue::SQLBlockRead(_)))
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

/// What a MySQL statement's tokens say of its CTEs: the CTEs that each body reads, by name or
/// by a copy of its SQL, the final body last; the CTEs that end in `every_row`; the CTEs whose
/// SQL stands in a copy; the bodies that hold a parameter; and those that pick among tied rows.
struct Reads {
    reads: Vec<Vec<usize>>,
    limited: HashSet<usize>,
    copied: HashSet<usize>,
    parameters: HashSet<usize>,
    tied: HashSet<usize>,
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

fn reads_of(ctes: &[Unit], sql: &[u8], events: &[Arc<RenderingEvent>]) -> Reads {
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
        parameters: HashSet::new(),
        tied: HashSet::new(),
    };
    let text = |event: &RenderingEvent| sql.get(event.start as usize..event.end as usize);
    let (mut body, mut previous) = (last, "");
    for event in events {
        match event.role.as_str() {
            "cte_name" => body = named(event).unwrap_or(last),
            "with_body" => body = last,
            "cte_body_close" if previous == "every_row" => {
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
            }
            _ if event.kind == "parameter" => {
                found.parameters.insert(body);
            }
            // An authored LIMIT, a window over the order of tied rows or a frame that counts rows.
            "limit" => {
                found.tied.insert(body);
            }
            "window_open" | "window_frame_unit"
                if text(event).is_some_and(|t| {
                    MYSQL_TIED_WINDOWS.iter().any(|w| t == w.as_bytes()) || t.starts_with(b"ROWS")
                }) =>
            {
                found.tied.insert(body);
            }
            _ => {}
        }
        previous = event.role.as_str();
    }
    found
}

/// The CTEs that a body reads, at once or through the CTEs that it reads, and itself.
fn reach(reads: &[Vec<usize>], from: usize) -> HashSet<usize> {
    let (mut found, mut pending) = (HashSet::from([from]), vec![from]);
    while let Some(body) = pending.pop() {
        pending.extend(reads[body].iter().filter(|&&read| found.insert(read)));
    }
    found
}

/// The CTEs of a MySQL statement, written without copies, that the statement reads through
/// copies of their SQL instead: each CTE that MySQL stores in one temporary table, which can
/// hold more than one row, and that the statement reads twice once MySQL has merged the other
/// CTEs into their readers (a read through a merged CTE counts once for each read of it). Once
/// that table leaves memory MySQL 8.4.12 loses rows of the second read; two copies, which MySQL
/// computes and stores apart, were right where it lost them. A copy's own reads count once for
/// each copy, so the CTEs it reads may need copies too. Admitted, each measured right under
/// every accelerant at about twice the time at most (files of the lane's evidence directory):
/// two reads of a grouped, DISTINCT, windowed, set, VALUES, FULL JOIN or subquery-output
/// relation, or of one with Pietto's LIMIT, as both arms of a FULL JOIN, a self JOIN, two set
/// operands or two reads of a merged relation: r5/memmin-limit.json, r5/corpus-limit-*.jsonl;
/// copies of copies: r5/memmin-limit.json (chain); the time: r5/cost-limit.json, r5/limit1.json.
pub(super) fn mysql_copies(units: &[Unit], w: &_Writer<'_>) -> HashSet<Unit> {
    let Some((_, ctes)) = units.split_last() else {
        return HashSet::new();
    };
    let found = reads_of(ctes, &w.chunks, &w.events);
    let stored = |i: usize| mysql_stored(&ctes[i], found.limited.contains(&i));
    let copyable = |i: usize| {
        // Two computations of a relation that picks among tied rows may pick other rows.
        let tied = reach(&found.reads, i)
            .iter()
            .any(|j| found.tied.contains(j));
        !tied
            && match &ctes[i] {
                // Copies of MySQL's own INTERSECT and EXCEPT lose rows too: r4-matrix-b.json.
                Unit::Set(set) => set.kind == SetOperationKind::Union || sets::mysql_grouped(set),
                // A placeholder binds one value once.
                _ => !found.parameters.contains(&i),
            }
    };
    let (mut times, mut copied) = (vec![0usize; ctes.len() + 1], HashSet::new());
    times[ctes.len()] = 1;
    for reader in (0..=ctes.len()).rev() {
        // Two copies cost about twice the shared table at most, three up to 3.3 times: r5/cost-limit.json.
        if reader < ctes.len()
            && times[reader] == 2
            && stored(reader) == Some(true)
            && copyable(reader)
        {
            copied.insert(reader);
        }
        let once = reader == ctes.len() || stored(reader).is_some() && !copied.contains(&reader);
        let each = if once {
            times[reader].min(1)
        } else {
            times[reader]
        };
        for &read in &found.reads[reader] {
            times[read] = (times[read] + each).min(3);
        }
    }
    copied.into_iter().map(|i| ctes[i].clone()).collect()
}

/// The first CTE of a MySQL statement that MySQL stores in one temporary table, which can hold
/// more than one row, and that the statement reads more than once once MySQL has merged the
/// other CTEs into their readers (a read through a merged CTE counts once for each read of it),
/// with the blocker detail and the JOIN that reads it. Once that table leaves memory, MySQL
/// 8.4.12 loses rows of such reads or fails (r4-memmin2.out, r4-corpus-*.jsonl, REPORT.md). A
/// copy is a read where it stands, and a CTE that copies stand for is read nowhere else.
pub fn mysql_repeated_read(
    units: &[Unit],
    rendered: &RenderedSQL,
) -> Option<(Unit, &'static str, Option<Arc<JoinBody>>)> {
    let (_, ctes) = units.split_last()?;
    let found = reads_of(ctes, &rendered.sql, &rendered.events);
    let stored = |i: usize| mysql_stored(&ctes[i], found.limited.contains(&i));
    // Readers follow what they read; two reads are enough to refuse.
    let mut times = vec![0usize; ctes.len() + 1];
    times[ctes.len()] = 1;
    for reader in (0..=ctes.len()).rev() {
        let each = if found.copied.contains(&reader) {
            0
        } else if reader == ctes.len() || stored(reader).is_some() {
            times[reader].min(1)
        } else {
            times[reader]
        };
        for &read in &found.reads[reader] {
            times[read] = (times[read] + each).min(2);
        }
    }
    let twice = (0..ctes.len())
        .find(|&i| times[i] > 1 && stored(i) == Some(true) && !found.copied.contains(&i))?;
    // The first JOIN that reads it, at once or through merged CTEs.
    let reaches = |reader: usize| {
        let mut pending = found.reads[reader].clone();
        while let Some(read) = pending.pop() {
            if read == twice {
                return true;
            }
            if stored(read).is_none() {
                pending.extend(&found.reads[read]);
            }
        }
        false
    };
    let join = (units.iter().enumerate()).find_map(|(i, unit)| match unit {
        Unit::Join(join) if reaches(i) => Some(join.clone()),
        _ => None,
    });
    let detail = if found.limited.contains(&twice) {
        MYSQL_EVERY_ROW_READ_TWICE
    } else {
        MYSQL_STORED_READ_TWICE
    };
    Some((ctes[twice].clone(), detail, join))
}

/// What the NULL-extended inputs of a MySQL statement's JOINs need. MySQL computes a value of a
/// relation that it merges where the value is read, so for a missing row too, and a constant value
/// once for the whole statement. The map gives the port of each published value a column of the same
/// input that is NULL only for a missing row; the set holds the relations without such a column.
/// Such a relation ends in a LIMIT, so MySQL stores it, and the map takes its outputs as stored,
/// as it takes those of the LATERAL bodies that end in the same LIMIT (`unmerged_lets`), which
/// the set holds too.
pub(super) fn null_extensions(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
    let (_, mut stored) = extension_pass(ast, units, merged, &HashSet::new());
    stored.extend(unmerged_lets(units));
    let (markers, _) = extension_pass(ast, units, merged, &stored);
    (markers, stored)
}

/// `null_extensions` with the outputs of the `limited` relations taken as stored.
fn extension_pass(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
    limited: &HashSet<Unit>,
) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    // The terminal that a column of a merged relation passes on, None for a value.
    let mut sources = HashMap::new();
    let mut pass = |column: &StageColumn, read: Option<&StageColumn>| {
        let read = read.map(|read| read.terminal.clone());
        sources.insert(column.terminal.clone(), read);
    };
    for unit in merged.difference(limited) {
        match unit {
            Unit::Row(body) => body.columns.iter().for_each(|column| match column {
                RowColumn::Carry(c) => pass(&c.column, Some(&c.read)),
                RowColumn::Value(c) => match &c.value {
                    RowValue::SQLStageReference(read) => pass(&c.column, Some(&read.column)),
                    _ => pass(&c.column, None),
                },
                _ => {}
            }),
            Unit::Result(body) => body.columns.iter().for_each(|column| {
                if let R::ResultColumn(c) = column {
                    pass(&c.column, Some(&c.read));
                }
            }),
            Unit::Join(join) => {
                let kept = join_sides(join)
                    .into_iter()
                    .filter(|(_, extended, _)| !extended);
                (kept.flat_map(|(_, _, columns)| columns))
                    .for_each(|c| pass(&c.column, Some(&c.read)));
            }
            Unit::Set(_) | Unit::Values(_) => {}
        }
    }
    let value = |column: &StageColumn| {
        let mut terminal = &column.terminal;
        loop {
            match sources.get(terminal) {
                Some(Some(read)) => terminal = read,
                source => return source.is_some(),
            }
        }
    };
    let (mut markers, mut stored) = (HashMap::new(), HashSet::new());
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        for (input, extended, columns) in join_sides(join) {
            let (values, columns): (Vec<_>, Vec<_>) =
                columns.into_iter().partition(|c| value(&c.read));
            if !extended || values.is_empty() {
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
                markers.extend((values.iter()).map(|c| (c.r#match.r#ref(), marker.read.clone())));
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
