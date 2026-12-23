//! MySQL relation forms of the re-read: stored relations, NULL extensions, semijoin rules.

use super::*;

/// Whether a test reads only its own relation and those of the tests inside it, and no
/// capturing let that reads its row.
pub(super) fn reads_no_row(read: &SQLBlockRead) -> bool {
    let values = read.operands.iter().chain(&read.predicate);
    !captures(&read.target.producer) && reads_only(&read.target.symbol, values)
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

/// The CTEs whose own SQL in the WITH list holds a parameter token, and those whose SQL picks
/// among tied rows: an authored LIMIT, a window over the order of tied rows or a ROWS frame.
pub(super) fn body_facts(
    ctes: &[Unit],
    rendered: &RenderedSQL,
) -> (HashSet<usize>, HashSet<usize>) {
    use crate::_project::project_sql_emission_rendering::MYSQL_TIED_WINDOWS;
    let names: HashMap<&str, usize> = (ctes.iter().enumerate())
        .filter_map(|(i, unit)| Some((unit.symbol()?.name.as_str(), i)))
        .collect();
    let (mut body, mut parameters, mut tied) = (None, HashSet::new(), HashSet::new());
    for event in &rendered.events {
        let text = rendered.sql.get(event.start as usize..event.end as usize);
        let text = text
            .and_then(|text| std::str::from_utf8(text).ok())
            .unwrap_or("");
        match event.role.as_str() {
            "cte_name" => body = names.get(text.trim_matches('`')).copied(),
            "with_body" => body = None,
            _ if event.kind == "parameter" => parameters.extend(body),
            "limit" => tied.extend(body),
            "window_open" | "window_frame_unit"
                if MYSQL_TIED_WINDOWS.contains(&text) || text.starts_with("ROWS") =>
            {
                tied.extend(body)
            }
            _ => {}
        }
    }
    (parameters, tied)
}

/// Whether MySQL stores a CTE unit in a temporary table: None when it merges the unit into
/// its readers, else whether the table can hold more than one row (`every_row`: the unit ends
/// in that LIMIT).
pub(super) fn stored_rows(unit: &Unit, every_row: bool) -> Option<bool> {
    let reads_a_block = |column: &RowColumn| match column {
        RowColumn::Value(c) => (crate::_project::project_sql_emission_rows::value_nodes(&c.value))
            .iter()
            .any(|node| matches!(node, RowValue::SQLBlockRead(_))),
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
                || body.columns.iter().any(reads_a_block))
            .then_some(true),
        },
        Unit::Result(body) => (body.distinct.is_some() || body.limit.is_some()).then_some(true),
        Unit::Join(body) => (body.kind() == AuthoredJoinKind::Full).then_some(true),
        Unit::Set(_) => Some(true),
        Unit::Values(body) => Some(!body.rows.is_empty()),
    }
}

/// Whether no CTE that MySQL stores with more than one row is read more than once once the
/// merged CTEs stand in their readers, but through copies of its SQL, each a read where it
/// stands: then the statement reads it twice, by copies only, it is a UNION or a relation
/// whose SQL holds no parameter, nothing it reads picks among tied rows, and a CTE that copies
/// stand for is itself read nowhere. `reads` lists the CTEs that each body reads, the final
/// body last. MySQL 8.4.12 loses rows of a second read of such a table once it leaves memory;
/// two copies were right where it did, at about twice the time at most (the lane's REPORT.md,
/// rounds 4 and 5).
pub(super) fn reads_hold(
    reads: &[Vec<usize>],
    copied: &HashSet<usize>,
    stored: impl Fn(usize) -> Option<bool>,
    copyable: impl Fn(usize) -> bool,
) -> bool {
    let last = reads.len() - 1;
    let mut times = vec![0usize; reads.len()];
    times[last] = 1;
    for reader in (0..reads.len()).rev() {
        let each = if copied.contains(&reader) {
            0
        } else if reader == last || stored(reader).is_some() {
            times[reader].min(1)
        } else {
            times[reader]
        };
        for &read in &reads[reader] {
            times[read] = (times[read] + each).min(3);
        }
    }
    (0..last).all(|i| match stored(i) {
        Some(true) if copied.contains(&i) => times[i] == 2 && copyable(i),
        Some(true) => times[i] <= 1,
        _ => !copied.contains(&i),
    })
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
    let merged = match unit {
        Unit::Row(body) => body.aggregation.is_none() && body.window.is_none(),
        Unit::Result(body) => body.distinct.is_none() && body.limit.is_none(),
        Unit::Join(body) => body.kind() != AuthoredJoinKind::Full,
        Unit::Set(_) | Unit::Values(_) => false,
    };
    // An inline body is none of the ordered units.
    if merged && found.insert(unit.clone()) && _inline_body(unit) {
        extend_scan(unit, found);
    }
}

fn extend_scan(unit: &Unit, found: &mut HashSet<Unit>) {
    let input = match unit {
        Unit::Result(body) => Unit::Row(body.scan.body.clone()),
        Unit::Row(body) => match &body.scan {
            Scan::Named(scan) => scan.body.clone(),
            Scan::Stage(scan) => Unit::Row(scan.body.clone()),
            Scan::Join(scan) => Unit::Join(scan.body.clone()),
            Scan::Result(scan) => Unit::Row(scan.body.clone()),
            Scan::Source(_) => return,
        },
        _ => return,
    };
    extend(&Producer::Unit(input), found);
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
                        read |= matches!(node, RowValue::SQLBlockRead(_));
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

/// The values that an outer JOIN NULL-extends. MySQL computes one of a unit that it merges for
/// a missing row as for any other, and a constant one only once. Each stands under the port
/// that reads it, with the first column of its input that is NULL in no other row, because the
/// ON compares it or else as declared; an input without such a column is in the set, and a
/// LIMIT keeps its unit from a merge. The units of `materialized` have such a LIMIT, and MySQL
/// computes none of their values again.
pub(super) fn extended_values(
    ast: &Ast,
    units: &[Unit],
    extended: &HashSet<Unit>,
    materialized: &HashSet<Unit>,
) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    use AuthoredJoinKind as Kind;
    // What each column of an extended unit reads, None for a value.
    let mut reads = HashMap::new();
    let mut reading = |column: &StageColumn, read: Option<&Arc<StageColumn>>| {
        let read = read.map(|read| read.terminal.clone());
        reads.insert(column.terminal.clone(), read);
    };
    for unit in extended.difference(materialized) {
        match unit {
            Unit::Row(body) => {
                for column in &body.columns {
                    match column {
                        RowColumn::Carry(c) => reading(&c.column, Some(&c.read)),
                        RowColumn::Value(c) => match &c.value {
                            RowValue::SQLStageReference(r) => reading(&c.column, Some(&r.column)),
                            _ => reading(&c.column, None),
                        },
                        _ => {}
                    }
                }
            }
            Unit::Result(body) => {
                for column in &body.columns {
                    if let R::ResultColumn(c) = column {
                        reading(&c.column, Some(&c.read));
                    }
                }
            }
            Unit::Join(body) => {
                let width = body.inputs.0.columns.len();
                for (position, column) in body.columns.iter().enumerate() {
                    let filled = if position < width {
                        Kind::Right
                    } else {
                        Kind::Left
                    };
                    if let JoinOutput::Column(c) = column
                        && body.kind() != filled
                    {
                        reading(&c.column, Some(&c.read));
                    }
                }
            }
            Unit::Set(_) | Unit::Values(_) => {}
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
            for (port, column) in input.ports.iter().zip(&input.columns) {
                let ReadColumn::StageColumn(column) = column else {
                    continue;
                };
                let mut terminal = &column.terminal;
                while let Some(Some(read)) = reads.get(terminal) {
                    terminal = read;
                }
                if reads.contains_key(terminal) {
                    values.push(port.clone());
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
                (None, Producer::Unit(unit)) if !values.is_empty() => {
                    stored.insert(unit.clone());
                }
                _ => {}
            }
        }
    }
    (markers, stored)
}
