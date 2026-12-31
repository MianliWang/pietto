//! The latest rows of an asof JOIN, found with one window over both relations.

use super::joins::{join_items, shown_columns};
use super::*;

use crate::_project::project_asof_joins::{LatestRows, LatestTest};
use crate::_project::project_sql_emission_extremes::misread_bound;
use crate::_project::project_sql_emission_rows::SQLStageReference;

/// `scope`.`name`, a name that the window generates.
fn column(w: &mut _Writer<'_>, scope: &str, name: &str, role: &str, of: &Subject) -> Raises<()> {
    w.identifier(scope, "asof_scope", of)?;
    w.syntax(".", "asof_qualifier", of)?;
    w.identifier(name, role, of)
}

/// Where the keys of one test take the binary COLLATE.
struct Marks {
    /// The earlier and the joined key where they enter the window, whose names then have the
    /// collation: as the columns of a set that compares its rows.
    entered: [bool; 2],
    /// Each side of the window's own equalities on MySQL, where a column has another collation.
    equal: bool,
}

fn marks(w: &_Writer<'_>, key: &LatestTest) -> Marks {
    let keys = [&key.earlier, &key.joined].map(|read| Some(&*read.realization));
    let enters = |key| rows::set_collates(w.family(), true, key, &keys);
    Marks {
        entered: keys.map(enters),
        equal: w.family() == "mysql" && keys.into_iter().flatten().any(rows::own_collation),
    }
}

/// A key or time of an input, read as `scope`.
fn field(
    w: &mut _Writer<'_>,
    scope: &str,
    read: &SQLStageReference,
    role: &str,
    of: &Subject,
) -> Raises<()> {
    w.char_open(read.column.char_source(), of)?;
    w.identifier(scope, "asof_scope", &Subject::from(&read.port))?;
    w.syntax(".", "asof_qualifier", of)?;
    w.identifier(
        &read.column.name,
        role,
        &Subject::from(&read.column.terminal),
    )?;
    w.char_close(read.column.char_source(), of)
}

/// The first number where the time of an input is not None, else the second. PostgreSQL computes it
/// for each row: it folds an IS NULL that a constraint of the column answers.
fn present(
    w: &mut _Writer<'_>,
    scope: &str,
    time: &SQLStageReference,
    [yes, no]: [u8; 2],
    of: &Subject,
) -> Raises<()> {
    w.syntax("CASE WHEN ", "asof_side_value", of)?;
    field(w, scope, time, "asof_time", of)?;
    w.syntax(" = ", "asof_operator", of)?;
    field(w, scope, time, "asof_time", of)?;
    let numbers = format!(" THEN {yes} ELSE {no} END");
    w.syntax(&numbers, "asof_side_value", of)
}

/// Another read of an input of the JOIN, as `scope` of `use`.
fn read(w: &mut _Writer<'_>, item: &JoinInput, scope: &str, r#use: &Subject) -> Raises<()> {
    let reference = Subject::from(&item.original.r#ref());
    match &item.producer {
        Producer::Source(bound) => {
            let relation = (item.source.as_ref()).ok_or_else(|| unrenderable("JOIN source"))?;
            let relation = Subject::from(relation);
            w.identifier(&bound.namespace, "asof_namespace", &relation)?;
            w.syntax(".", "asof_qualifier", &relation)?;
            w.identifier(&bound.name, "asof_relation", &relation)?;
        }
        Producer::Unit(unit) if !inline_body(unit) => {
            w.unit_read(unit, "asof_reference", &reference)?;
        }
        _ => return Err(unrenderable("asof JOIN input")),
    }
    w.syntax(" AS ", "asof_alias", r#use)?;
    w.identifier(scope, "asof_scope", r#use)?;
    match &item.producer {
        Producer::Unit(unit) => w.copy_columns(unit),
        _ => Ok(()),
    }
}

/// Keep orders that can match before counting the page. MIN ignores missing times
/// and the ordinary equalities reject missing keys, just as the final JOIN does.
fn first_matches(
    w: &mut _Writer<'_>,
    page: AsofPage,
    unit: &JoinBody,
    named: &[(String, LatestTest, Marks)],
    time: &LatestTest,
) -> Raises<()> {
    let (left, right) = &unit.inputs;
    let row = &left.symbol.name;
    let on = Subject::from(&unit.join.r#ref());
    w.syntax(" INNER JOIN (SELECT ", "asof_page_open", &on)?;
    for (name, key, _) in named {
        field(w, "y", &key.joined, "asof_key", &on)?;
        w.syntax(" AS ", "asof_alias", &on)?;
        w.identifier(name, "asof_key", &on)?;
        w.syntax(", ", "asof_separator", &on)?;
    }
    w.syntax("MIN(", "asof_bound", &on)?;
    field(w, "y", &time.joined, "asof_time", &on)?;
    w.syntax(") AS ", "asof_bound", &on)?;
    w.identifier("lo", "asof_time", &on)?;
    w.syntax(" FROM ", "asof_from", &on)?;
    read(w, right, "y", &Subject::from(&right.original.r#ref()))?;
    // A few earlier rows need no group of each other key. Without the time: where one key is
    // frequent and has no early price, MySQL would compare every pair.
    w.syntax(" WHERE EXISTS (SELECT 1 FROM ", "asof_keyed_open", &on)?;
    read(w, left, "e", &Subject::from(&left.original.r#ref()))?;
    for (n, (_, key, _)) in named.iter().enumerate() {
        let (text, role) = if n == 0 {
            (" WHERE ", "asof_where")
        } else {
            (" AND ", "asof_and")
        };
        w.syntax(text, role, &on)?;
        field(w, "e", &key.earlier, "asof_key", &on)?;
        w.syntax(" = ", "asof_operator", &on)?;
        field(w, "y", &key.joined, "asof_key", &on)?;
    }
    w.syntax(")", "asof_keyed_close", &on)?;
    for (n, (_, key, _)) in named.iter().enumerate() {
        let before = if n == 0 { " GROUP BY " } else { ", " };
        w.syntax(before, "asof_group", &on)?;
        field(w, "y", &key.joined, "asof_key", &on)?;
    }
    w.syntax(") AS ", "asof_bound_close", &on)?;
    w.identifier("lb", "asof_scope", &on)?;
    w.syntax(" ON ", "asof_on", &on)?;
    for (name, key, _) in named {
        field(w, row, &key.earlier, "asof_key", &on)?;
        w.syntax(" = ", "asof_operator", &on)?;
        column(w, "lb", name, "asof_key", &on)?;
        w.syntax(" AND ", "asof_and", &on)?;
    }
    field(w, row, &time.earlier, "asof_time", &on)?;
    w.syntax(" >= ", "asof_operator", &on)?;
    column(w, "lb", "lo", "asof_time", &on)?;
    for (n, (item, field)) in page.order.iter().enumerate() {
        let key = Subject::from(&item.item.r#ref());
        w.syntax(if n == 0 { " ORDER BY " } else { ", " }, "asof_order", &key)?;
        w.identifier(row, "asof_scope", &Subject::from(&field.r#match.r#ref()))?;
        w.syntax(".", "asof_qualifier", &key)?;
        w.identifier(
            &field.read.name,
            "asof_column",
            &Subject::from(&field.read.terminal),
        )?;
        w.syntax(direction(&item.direction)?, "asof_direction", &key)?;
    }
    let limit = Subject::from(&page.limit.limit.r#ref());
    let count = page
        .limit
        .count()
        .ok_or_else(|| unrenderable("asof LIMIT"))?;
    w.syntax(" LIMIT ", "asof_limit", &limit)?;
    w.emit(&count.to_string(), "literal", "asof_count", &limit)?;
    w.syntax(")", "asof_page_close", &on)
}

/// The FROM of an asof JOIN after its keyword. `w` holds each earlier row with the latest time of
/// the joined relation for its keys: the running maximum over the times of both relations, a joined
/// row (side 0) before an earlier one (side 1) of the same time. So the earlier relation is read
/// once, and no server joins it with the window, which PostgreSQL would compute again for each
/// earlier row where it expects few. The window reads in `lb` the last earlier time of each key, and
/// leaves out the joined rows after it: from the earlier relation, or on MySQL, which computes a
/// relation with an asof JOIN again for each read where it does not store it, from the first one of
/// the chain. A `lean` window of MySQL goes without.
///
/// PostgreSQL computes the window once, whatever its plan. An INNER JOIN could have the window on the
/// inner side of a nested loop, and so could a LEFT one after a later test of a joined field, which
/// makes it INNER. So the JOIN is a LEFT one of either kind, and no later test goes into it: its CTE
/// is stored, or ends in OFFSET 0 where it is `lean`, as nothing can read it twice (`only_scanned`).
pub(super) fn latest_rows(
    w: &mut _Writer<'_>,
    unit: &Arc<JoinBody>,
    LatestRows { tests, any }: &LatestRows,
    kind: &str,
    lean: bool,
) -> Raises<()> {
    let on = Subject::from(&unit.join.r#ref());
    let (left, right) = &unit.inputs;
    let (time, keys) = (tests.split_last()).ok_or_else(|| unrenderable("asof JOIN time"))?;
    let name = |w: &_Writer<'_>, keys: &[LatestTest]| -> Vec<(String, LatestTest, Marks)> {
        (keys.iter().enumerate())
            .map(|(n, key)| (format!("k{n}"), key.clone(), marks(w, key)))
            .collect()
    };
    let named = name(w, keys);
    // The names of the keys that the JOIN to the joined source reads: PostgreSQL has no statistics
    // for `k0`, a COALESCE, but for the earlier relation's own key, and none for a joined key that it
    // converts to the type of the other.
    let postgres = w.family() == "postgres";
    let letter = if postgres { "e" } else { "k" };
    let read_back: Vec<String> = (0..keys.len()).map(|n| format!("{letter}{n}")).collect();
    let (earlier, joined) = (&time.earlier, &time.joined);
    let own = || {
        shown_columns(unit).filter_map(|(position, column)| match column {
            JoinOutput::Column(field) => (field.scope.as_ref())
                .is_some_and(|scope| Arc::ptr_eq(scope, &left.symbol))
                .then_some(((position, column), field)),
            _ => None,
        })
    };
    let labels: Vec<&str> = own().map(|(_, field)| field.label.as_str()).collect();
    if labels.is_empty() {
        return Err(unrenderable("asof JOIN columns"));
    }
    w.syntax("(", "asof_open", &on)?;
    w.syntax("SELECT ", "asof_select", &on)?;
    for label in &labels {
        column(w, "u", label, "asof_column", &on)?;
        w.syntax(", ", "asof_separator", &on)?;
    }
    for name in &read_back {
        column(w, "u", name, "asof_key", &on)?;
        w.syntax(", ", "asof_separator", &on)?;
    }
    column(w, "u", "t", "asof_time", &on)?;
    w.syntax(", ", "asof_separator", &on)?;
    column(w, "u", "side", "asof_side", &on)?;
    let wide = w.family() == "mysql" && unit.mysql_sorts_wide_rows();
    if wide {
        w.syntax(", ", "asof_separator", &on)?;
        column(w, "u", "wide", "asof_column", &on)?;
    }
    w.syntax(", MAX(", "asof_window", &on)?;
    column(w, "u", "rt", "asof_time", &on)?;
    w.syntax(") OVER (", "asof_window", &on)?;
    for (n, (name, ..)) in named.iter().enumerate() {
        let before = if n == 0 { "PARTITION BY " } else { ", " };
        w.syntax(before, "asof_window", &on)?;
        column(w, "u", name, "asof_key", &on)?;
    }
    let order = if named.is_empty() {
        "ORDER BY "
    } else {
        " ORDER BY "
    };
    w.syntax(order, "asof_window", &on)?;
    column(w, "u", "t", "asof_time", &on)?;
    w.syntax(", ", "asof_window", &on)?;
    column(w, "u", "side", "asof_side", &on)?;
    let frame = " ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS ";
    w.syntax(frame, "asof_window", &on)?;
    w.identifier("best", "asof_time", &on)?;
    let rows = if w.asof_page.is_some() {
        " FROM ((SELECT "
    } else {
        " FROM (SELECT "
    };
    w.syntax(rows, "asof_rows", &on)?;
    join_items(
        w,
        &Unit::Join(unit.clone()),
        own().map(|(column, _)| column),
        None,
    )?;
    // PostgreSQL has no statistics for the columns of a UNION ALL, and so expects one row behind two
    // tests of them. A FULL JOIN keeps those of the earlier relation. No row passes its condition,
    // which PostgreSQL can hash and does not see to be false: it would cost a constant one as the
    // product of both sides. The keys are there for its row count: many rows share a time, and with
    // the time alone it expects a multiple of them, but one joined row has these keys and this time.
    let either = |w: &mut _Writer<'_>, text| w.syntax(text, "asof_either", &on);
    for ((name, key, marks), own) in named.iter().zip(&read_back) {
        if postgres {
            w.syntax(", ", "asof_separator", &on)?;
            field(w, &left.symbol.name, &key.earlier, "asof_key", &on)?;
            w.collate(marks.entered[0], &on)?;
            w.syntax(" AS ", "asof_alias", &on)?;
            w.identifier(own, "asof_key", &on)?;
        }
        w.syntax(", ", "asof_separator", &on)?;
        if postgres {
            either(w, "COALESCE(")?;
        }
        field(w, &left.symbol.name, &key.earlier, "asof_key", &on)?;
        w.collate(marks.entered[0], &on)?;
        if postgres {
            either(w, ", ")?;
            column(w, "j", name, "asof_key", &on)?;
            either(w, ")")?;
        }
        w.syntax(" AS ", "asof_alias", &on)?;
        w.identifier(name, "asof_key", &on)?;
    }
    w.syntax(", ", "asof_separator", &on)?;
    if postgres {
        either(w, "COALESCE(")?;
    }
    field(w, &left.symbol.name, earlier, "asof_time", &on)?;
    if postgres {
        either(w, ", ")?;
        column(w, "j", "t", "asof_time", &on)?;
        either(w, ")")?;
    }
    w.syntax(" AS ", "asof_alias", &on)?;
    w.identifier("t", "asof_time", &on)?;
    if postgres {
        w.syntax(", ", "asof_separator", &on)?;
        column(w, "j", "t", "asof_time", &on)?;
        w.syntax(" AS ", "asof_alias", &on)?;
        w.identifier("rt", "asof_time", &on)?;
        w.syntax(", ", "asof_separator", &on)?;
        either(w, "COALESCE(")?;
        column(w, "j", "side", "asof_side", &on)?;
        either(w, ", 1)")?;
        w.syntax(" AS ", "asof_alias", &on)?;
    } else {
        let physical = (parameters::HEADER_PHYSICAL.iter())
            .find(|(family, _)| *family == w.family())
            .and_then(|(_, tags)| {
                (tags.iter()).find(|(tag, _)| *tag == time.earlier.realization.tag)
            })
            .ok_or_else(|| unrenderable("asof JOIN time"))?;
        let anchor = parameters::anchor_suffix(physical.1, None)?;
        w.syntax(&format!(", CAST(NULL{anchor} AS "), "asof_null", &on)?;
        w.identifier("rt", "asof_time", &on)?;
        w.syntax(", 1 AS ", "asof_side_value", &on)?;
    }
    w.identifier("side", "asof_side", &on)?;
    if wide {
        // MySQL sorts rows by their position where a column can hold more than 70,000 bytes.
        w.syntax(", CAST(NULL AS CHAR(100000)) AS ", "asof_wide", &on)?;
        w.identifier("wide", "asof_column", &on)?;
    }
    w.syntax(" FROM ", "asof_from", &on)?;
    _join_relation(w, left)?;
    if let Some(page) = w.asof_page.take() {
        first_matches(w, page, unit, &named, time)?;
    }
    if postgres {
        w.syntax(" FULL JOIN (SELECT ", "asof_union", &on)?;
    } else {
        w.syntax(" UNION ALL SELECT ", "asof_union", &on)?;
        w.syntax(&"NULL, ".repeat(labels.len()), "asof_null", &on)?;
    }
    for (name, key, marks) in &named {
        field(w, "x", &key.joined, "asof_key", &on)?;
        w.collate(marks.entered[1], &on)?;
        if postgres {
            w.syntax(" AS ", "asof_alias", &on)?;
            w.identifier(name, "asof_key", &on)?;
        }
        w.syntax(", ", "asof_separator", &on)?;
    }
    field(w, "x", joined, "asof_time", &on)?;
    if postgres {
        w.syntax(" AS ", "asof_alias", &on)?;
        w.identifier("t", "asof_time", &on)?;
        w.syntax(", ", "asof_separator", &on)?;
        present(w, "x", joined, [0, 1], &on)?;
        w.syntax(" AS ", "asof_alias", &on)?;
        w.identifier("side", "asof_side", &on)?;
    } else {
        w.syntax(", ", "asof_separator", &on)?;
        field(w, "x", joined, "asof_time", &on)?;
        w.syntax(", 0", "asof_side_value", &on)?;
        if wide {
            w.syntax(", NULL", "asof_wide", &on)?;
        }
    }
    w.syntax(" FROM ", "asof_from", &on)?;
    read(w, right, "x", &Subject::from(&any.target.r#use.r#ref()))?;
    if postgres || !lean {
        let stored = |unit: &Unit| mysql::reads_stored_rows(w, unit);
        let own = postgres || matches!(&left.producer, Producer::Unit(unit) if stored(unit));
        let first = if own { None } else { unit.first_of_chain() };
        let (first, tests) = first.unwrap_or_else(|| (left.clone(), tests.clone()));
        let (time, keys) = (tests.split_last()).ok_or_else(|| unrenderable("asof JOIN time"))?;
        let named = name(w, keys);
        let misread = !own
            && !named.iter().any(|(.., marks)| marks.entered[0])
            && misread_bound(w.ast, &first, &tests);
        w.syntax(" INNER JOIN (SELECT ", "asof_bound_open", &on)?;
        for (name, key, marks) in &named {
            field(w, "e", &key.earlier, "asof_key", &on)?;
            w.collate(marks.entered[0], &on)?;
            w.syntax(" AS ", "asof_alias", &on)?;
            w.identifier(name, "asof_key", &on)?;
            w.syntax(", ", "asof_separator", &on)?;
        }
        let (open, close) = if misread {
            ("MAX(COALESCE(", ")) AS ")
        } else {
            ("MAX(", ") AS ")
        };
        w.syntax(open, "asof_bound", &on)?;
        field(w, "e", &time.earlier, "asof_time", &on)?;
        w.syntax(close, "asof_bound", &on)?;
        w.identifier("hi", "asof_time", &on)?;
        w.syntax(" FROM ", "asof_from", &on)?;
        read(w, &first, "e", &Subject::from(&first.original.r#ref()))?;
        // PostgreSQL expects all keys of the column in a CTE, and so the joined rows of all, where it
        // does not see a test that leaves few.
        let held = if postgres {
            unit.key_tests(w.ast)
        } else {
            Vec::new()
        };
        for (n, test) in held.iter().enumerate() {
            let (text, role) = if n == 0 {
                (" WHERE ", "asof_where")
            } else {
                (" AND ", "asof_and")
            };
            w.syntax(text, role, &on)?;
            w.scalar(test, "e")?;
        }
        for (n, (_, key, marks)) in named.iter().enumerate() {
            let before = if n == 0 { " GROUP BY " } else { ", " };
            w.syntax(before, "asof_group", &on)?;
            field(w, "e", &key.earlier, "asof_key", &on)?;
            w.collate(marks.entered[0], &on)?;
        }
        w.syntax(") AS ", "asof_bound_close", &on)?;
        w.identifier("lb", "asof_scope", &on)?;
        w.syntax(" ON ", "asof_on", &on)?;
        for (name, key, marks) in &named {
            field(w, "x", &key.joined, "asof_key", &on)?;
            w.collate(marks.equal || marks.entered[1], &on)?;
            w.syntax(" = ", "asof_operator", &on)?;
            column(w, "lb", name, "asof_key", &on)?;
            w.collate(marks.equal, &on)?;
            w.syntax(" AND ", "asof_and", &on)?;
        }
        field(w, "x", joined, "asof_time", &on)?;
        w.syntax(" <= ", "asof_operator", &on)?;
        column(w, "lb", "hi", "asof_time", &on)?;
    }
    if postgres {
        w.syntax(") AS ", "asof_union_close", &on)?;
        w.identifier("j", "asof_scope", &on)?;
        w.syntax(" ON ", "asof_on", &on)?;
        for (name, key, marks) in &named {
            field(w, &left.symbol.name, &key.earlier, "asof_key", &on)?;
            w.collate(marks.entered[0], &on)?;
            w.syntax(" = ", "asof_operator", &on)?;
            column(w, "j", name, "asof_key", &on)?;
            w.syntax(" AND ", "asof_and", &on)?;
        }
        field(w, &left.symbol.name, earlier, "asof_time", &on)?;
        w.syntax(" = ", "asof_operator", &on)?;
        column(w, "j", "t", "asof_time", &on)?;
        w.syntax(" AND ", "asof_and", &on)?;
        present(w, &left.symbol.name, earlier, [1, 0], &on)?;
        w.syntax(" = ", "asof_operator", &on)?;
        column(w, "j", "side", "asof_side", &on)?;
    }
    w.syntax(") AS ", "asof_rows_close", &on)?;
    w.identifier("u", "asof_scope", &on)?;
    w.syntax(") AS ", "asof_close", &on)?;
    w.identifier("w", "asof_scope", &on)?;
    let inner = postgres && unit.kind() == AuthoredJoinKind::Inner;
    let kind = if inner { "LEFT JOIN" } else { kind };
    w.syntax(&format!(" {kind} "), "join_kind", &on)?;
    _join_relation(w, right)?;
    w.syntax(" ON ", "join_on", &on)?;
    // Each authored test, read from the window's row; the time test is its latest time. A row
    // without a key matches nothing here, and one without a time by a test of its own, as
    // PostgreSQL orders it last.
    let test = |test: &LatestTest| Subject::from(test.comparison.original.original_ref());
    for ((_, key, marks), name) in named.iter().zip(&read_back) {
        field(w, &right.symbol.name, &key.joined, "asof_key", &on)?;
        w.collate(marks.equal || marks.entered[1], &on)?;
        w.syntax(" = ", "asof_operator", &test(key))?;
        column(w, "w", name, "asof_key", &on)?;
        w.collate(marks.equal, &on)?;
        w.syntax(" AND ", "asof_and", &on)?;
        if marks.equal {
            // Equal bytes are equal under any collation. MySQL looks the rows of the window up by
            // plain columns alone, so without this by the time only, which many rows can share.
            column(w, "w", name, "asof_key", &on)?;
            w.syntax(" = ", "asof_operator", &on)?;
            field(w, &right.symbol.name, &key.joined, "asof_key", &on)?;
            w.syntax(" AND ", "asof_and", &on)?;
        }
    }
    field(w, &right.symbol.name, joined, "asof_time", &on)?;
    w.syntax(" = ", "asof_operator", &test(time))?;
    column(w, "w", "best", "asof_time", &on)?;
    w.syntax(" AND ", "asof_and", &on)?;
    column(w, "w", "t", "asof_time", &on)?;
    w.syntax(" IS NOT NULL", "asof_present", &on)?;
    // PostgreSQL takes `= 1` for a rare value of a computed column.
    w.syntax(" WHERE ", "asof_where", &on)?;
    column(w, "w", "side", "asof_side", &on)?;
    w.syntax(" <> 0", "asof_side_value", &on)?;
    if inner {
        // PostgreSQL does not see that this test drops the rows without a match, which would make
        // the JOIN an INNER one, and takes it to keep nearly every row, as it does.
        w.syntax(" AND CASE WHEN ", "asof_match_open", &on)?;
        field(w, &right.symbol.name, joined, "asof_time", &on)?;
        w.syntax(" IS NULL THEN 0 ELSE 1 END <> 0", "asof_match_close", &on)?;
    }
    if postgres && lean {
        w.syntax(" OFFSET 0", "asof_fence", &on)?;
    }
    Ok(())
}
