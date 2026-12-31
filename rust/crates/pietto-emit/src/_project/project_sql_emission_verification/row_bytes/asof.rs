//! Re-read of the window that finds the latest rows of an asof JOIN.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::joins::shown_columns;
use super::*;
use crate::_project::project_asof_joins::{LatestRows, LatestTest};
use crate::_project::project_sql_emission_extremes::misread_bound;
use crate::_project::project_sql_emission_rows::SQLStageReference;

/// One read of a generated column, one of an input's key or time, a generated name, or syntax.
enum Part<'a> {
    Read(&'a str, &'static str, &'a str),
    Field(&'a str, &'static str, &'a SQLStageReference),
    Name(&'static str, &'a str),
    Text(&'static str, &'a str),
    /// The binary COLLATE after a key, where it takes one.
    Collate(bool),
    /// Another read of an input, with the use that names it.
    Input(&'a JoinInput, &'a str, RenderSubject),
}
use Part::{Collate, Field, Input, Name, Read, Text};

/// A value of a row of the window, which PostgreSQL reads from the one side of a FULL JOIN that has it.
fn either<'a>(pg: bool, own: Vec<Part<'a>>, role: &'static str, name: &'a str) -> Vec<Part<'a>> {
    if !pg {
        return own;
    }
    let mut parts = vec![Text("asof_either", "COALESCE(")];
    parts.extend(own);
    parts.extend([
        Text("asof_either", ", "),
        Read("j", role, name),
        Text("asof_either", ")"),
    ]);
    parts
}

/// The number of a side, which PostgreSQL computes from the time of each row.
fn present<'a>(
    scope: &'a str,
    time: &'a SQLStageReference,
    numbers: &'static str,
) -> [Part<'a>; 5] {
    let read = || Field(scope, "asof_time", time);
    [
        Text("asof_side_value", "CASE WHEN "),
        read(),
        Text("asof_operator", " = "),
        read(),
        Text("asof_side_value", numbers),
    ]
}

impl RowBytes<'_> {
    fn parts(&mut self, unit: &JoinBody, parts: &[Part<'_>]) -> Check<()> {
        let on = sub(&unit.join.r#ref());
        for part in parts {
            match part {
                Read(scope, role, name) => {
                    self.ident("asof_scope", &on, scope)?;
                    self.syn("asof_qualifier", &on, ".")?;
                    self.ident(role, &on, name)?;
                }
                Field(scope, role, read) => {
                    self.char_open(read.column.char_source(), &on)?;
                    self.ident("asof_scope", &sub(&read.port), scope)?;
                    self.syn("asof_qualifier", &on, ".")?;
                    self.ident(role, &sub(&read.column.terminal), &read.column.name)?;
                    self.char_close(read.column.char_source(), &on)?;
                }
                Name(role, name) => self.ident(role, &on, name)?,
                Text(role, text) => self.syn(role, &on, text)?,
                Collate(takes) => self.collate(*takes, &on)?,
                Input(item, scope, r#use) => self.asof_input(item, scope, r#use)?,
            }
        }
        Ok(())
    }

    fn asof_input(&mut self, item: &JoinInput, scope: &str, r#use: &RenderSubject) -> Check<()> {
        let reference = sub(&item.original.r#ref());
        let mut copied = false;
        match &item.producer {
            Producer::Source(bound) => {
                let relation = sub(item.source.as_ref().ok_or("ValueError: relation")?);
                self.ident("asof_namespace", &relation, &bound.namespace)?;
                self.syn("asof_qualifier", &relation, ".")?;
                self.ident("asof_relation", &relation, &bound.name)?;
            }
            Producer::Unit(unit) if !_inline_body(unit) => {
                copied = self.unit_read(unit, "asof_reference", &reference)?;
            }
            _ => return Err("ValueError: asof JOIN input"),
        }
        self.syn("asof_alias", r#use, " AS ")?;
        self.ident("asof_scope", r#use, scope)?;
        match &item.producer {
            Producer::Unit(unit) => self.copy_columns(unit, copied),
            _ => Ok(()),
        }
    }

    /// The order of the two sides, the frame, the bound and the tests of the last JOIN are what make
    /// the window's time the latest one: a row that leaves one of them out is refused.
    pub(super) fn latest_rows(
        &mut self,
        unit: &Arc<JoinBody>,
        LatestRows { tests, any }: &LatestRows,
        kind: &str,
    ) -> Check<()> {
        let on = sub(&unit.join.r#ref());
        let (last, keys) = tests.split_last().ok_or("ValueError: asof JOIN time")?;
        let names: Vec<String> = (0..keys.len()).map(|n| format!("k{n}")).collect();
        // PostgreSQL's JOIN to the joined source reads the earlier relation's own keys.
        let letter = if self.pg() { "e" } else { "k" };
        let read_back: Vec<String> = (0..keys.len()).map(|n| format!("{letter}{n}")).collect();
        let joined: Vec<&SQLStageReference> = keys.iter().map(|k| &*k.joined).collect();
        // A key whose column does not compare by code points, or not as its other side does,
        // enters the window with the COLLATE, and its generated names keep that collation. MySQL's
        // equalities have it on both sides besides where one column does not.
        let mark = |r: &Self, key: &LatestTest| {
            let names =
                [&key.earlier, &key.joined].map(|k| Self::collation_of(Some(&k.realization)));
            let differ = names[0] != names[1];
            let target = if r.pg() { "C" } else { "utf8mb4_0900_bin" };
            let enters = |name: &Option<String>| {
                name.as_deref()
                    .is_some_and(|name| !r.by_code_points(name) || differ && name != target)
            };
            let equal = !r.pg() && names.iter().flatten().any(|name| !r.by_code_points(name));
            (enters(&names[0]), enters(&names[1]), equal)
        };
        let marks: Vec<(bool, bool, bool)> = keys.iter().map(|key| mark(self, key)).collect();
        let (time, valid) = (&*last.earlier, &*last.joined);
        let (left, right) = (&*unit.inputs.0, &*unit.inputs.1);
        let row = &*unit.inputs.0.symbol.name;
        let anchor = match last.earlier.realization.tag.as_str() {
            "Date" => "DATE",
            "Timestamp" | "Instant" => "DATETIME(6)",
            _ => return Err("ValueError: asof JOIN time"),
        };
        let null = format!(", CAST(NULL AS {anchor}) AS ");
        const COMMA: Part<'static> = Text("asof_separator", ", ");
        const AND: Part<'static> = Text("asof_and", " AND ");
        const EQUAL: Part<'static> = Text("asof_operator", " = ");
        const AS: Part<'static> = Text("asof_alias", " AS ");
        // The columns of the earlier relation, which each row of the window carries.
        let (own, labels): (Vec<_>, Vec<&str>) = shown_columns(unit)
            .filter_map(|(position, column)| match column {
                JoinOutput::Column(field) => (field.scope.as_ref())
                    .is_some_and(|scope| Arc::ptr_eq(scope, &left.symbol))
                    .then_some(((position, column), field.label.as_str())),
                _ => None,
            })
            .unzip();
        if labels.is_empty() {
            return Err("ValueError: asof JOIN columns");
        }

        // With such a column MySQL sorts the rows by their position, not with all they hold.
        let wide = !self.pg() && unit.mysql_sorts_wide_rows();
        let mut parts = vec![Text("asof_open", "("), Text("asof_select", "SELECT ")];
        for label in &labels {
            parts.extend([Read("u", "asof_column", label), COMMA]);
        }
        for name in &read_back {
            parts.extend([Read("u", "asof_key", name), COMMA]);
        }
        parts.extend([
            Read("u", "asof_time", "t"),
            COMMA,
            Read("u", "asof_side", "side"),
        ]);
        if wide {
            parts.extend([COMMA, Read("u", "asof_column", "wide")]);
        }
        parts.extend([
            Text("asof_window", ", MAX("),
            Read("u", "asof_time", "rt"),
            Text("asof_window", ") OVER ("),
        ]);
        for (n, name) in names.iter().enumerate() {
            let text = if n > 0 { ", " } else { "PARTITION BY " };
            parts.extend([Text("asof_window", text), Read("u", "asof_key", name)]);
        }
        let order = if names.is_empty() {
            "ORDER BY "
        } else {
            " ORDER BY "
        };
        parts.extend([
            Text("asof_window", order),
            Read("u", "asof_time", "t"),
            Text("asof_window", ", "),
            Read("u", "asof_side", "side"),
            Text(
                "asof_window",
                " ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS ",
            ),
            Name("asof_time", "best"),
            Text(
                "asof_rows",
                if self.asof_page.is_some() {
                    " FROM ((SELECT "
                } else {
                    " FROM (SELECT "
                },
            ),
        ]);
        self.parts(unit, &parts)?;
        self.join_items(&Unit::Join(unit.clone()), own.into_iter(), None)?;

        let pg = self.pg();
        parts = Vec::new();
        for (((name, key), mark), read) in names.iter().zip(keys).zip(&marks).zip(&read_back) {
            let own = || vec![Field(row, "asof_key", &key.earlier), Collate(mark.0)];
            if pg {
                parts.push(COMMA);
                parts.extend(own());
                parts.extend([AS, Name("asof_key", read)]);
            }
            parts.push(COMMA);
            parts.extend(either(pg, own(), "asof_key", name));
            parts.extend([AS, Name("asof_key", name)]);
        }
        parts.push(COMMA);
        parts.extend(either(
            pg,
            vec![Field(row, "asof_time", time)],
            "asof_time",
            "t",
        ));
        parts.extend([AS, Name("asof_time", "t")]);
        if pg {
            parts.extend([
                COMMA,
                Read("j", "asof_time", "t"),
                AS,
                Name("asof_time", "rt"),
                COMMA,
                Text("asof_either", "COALESCE("),
                Read("j", "asof_side", "side"),
                Text("asof_either", ", 1)"),
                AS,
            ]);
        } else {
            parts.extend([
                Text("asof_null", &null),
                Name("asof_time", "rt"),
                Text("asof_side_value", ", 1 AS "),
            ]);
        }
        parts.push(Name("asof_side", "side"));
        if wide {
            parts.extend([
                Text("asof_wide", ", CAST(NULL AS CHAR(100000)) AS "),
                Name("asof_column", "wide"),
            ]);
        }
        parts.push(Text("asof_from", " FROM "));
        self.parts(unit, &parts)?;
        self.join_relation(left)?;

        if let Some(page) = self.asof_page.take() {
            // The lower bound is the first price per key. It must neither drop an
            // eligible order nor multiply one whose key has several prices.
            let mut first = vec![Text("asof_page_open", " INNER JOIN (SELECT ")];
            for (name, key) in names.iter().zip(keys) {
                first.extend([
                    Field("y", "asof_key", &key.joined),
                    AS,
                    Name("asof_key", name),
                    COMMA,
                ]);
            }
            first.extend([
                Text("asof_bound", "MIN("),
                Field("y", "asof_time", valid),
                Text("asof_bound", ") AS "),
                Name("asof_time", "lo"),
                Text("asof_from", " FROM "),
                Input(right, "y", sub(&right.original.r#ref())),
                Text("asof_keyed_open", " WHERE EXISTS (SELECT 1 FROM "),
                Input(left, "e", sub(&left.original.r#ref())),
            ]);
            // The equalities alone: a further test could leave out the key of an order.
            for (n, key) in keys.iter().enumerate() {
                let before = if n == 0 {
                    Text("asof_where", " WHERE ")
                } else {
                    AND
                };
                first.extend([
                    before,
                    Field("e", "asof_key", &key.earlier),
                    EQUAL,
                    Field("y", "asof_key", &key.joined),
                ]);
            }
            first.push(Text("asof_keyed_close", ")"));
            for (n, key) in keys.iter().enumerate() {
                let before = if n == 0 { " GROUP BY " } else { ", " };
                first.extend([
                    Text("asof_group", before),
                    Field("y", "asof_key", &key.joined),
                ]);
            }
            first.extend([
                Text("asof_bound_close", ") AS "),
                Name("asof_scope", "lb"),
                Text("asof_on", " ON "),
            ]);
            for (name, key) in names.iter().zip(keys) {
                first.extend([
                    Field(row, "asof_key", &key.earlier),
                    EQUAL,
                    Read("lb", "asof_key", name),
                    AND,
                ]);
            }
            first.extend([
                Field(row, "asof_time", time),
                Text("asof_operator", " >= "),
                Read("lb", "asof_time", "lo"),
            ]);
            self.parts(unit, &first)?;
            for (item, field) in &page.order {
                let key = sub(&item.item.r#ref());
                let before = if item.position == 0 {
                    " ORDER BY "
                } else {
                    ", "
                };
                self.syn("asof_order", &key, before)?;
                self.ident("asof_scope", &sub(&field.r#match.r#ref()), row)?;
                self.syn("asof_qualifier", &key, ".")?;
                self.ident("asof_column", &sub(&field.read.terminal), &field.read.name)?;
                self.syn("asof_direction", &key, direction(&item.direction)?)?;
            }
            let limit = sub(&page.limit.limit.r#ref());
            let count = page
                .limit
                .count()
                .ok_or("ValueError: asof LIMIT")?
                .to_string();
            self.syn("asof_limit", &limit, " LIMIT ")?;
            self.t
                .take("literal", "asof_count", &limit, Some(&count), false)?;
            self.syn("asof_page_close", &on, ")")?;
        }

        let nulls = "NULL, ".repeat(labels.len());
        parts = if pg {
            vec![Text("asof_union", " FULL JOIN (SELECT ")]
        } else {
            vec![
                Text("asof_union", " UNION ALL SELECT "),
                Text("asof_null", &nulls),
            ]
        };
        for ((name, key), mark) in names.iter().zip(&joined).zip(&marks) {
            parts.extend([Field("x", "asof_key", key), Collate(mark.1)]);
            if pg {
                parts.extend([AS, Name("asof_key", name)]);
            }
            parts.push(COMMA);
        }
        parts.push(Field("x", "asof_time", valid));
        if pg {
            parts.extend([AS, Name("asof_time", "t"), COMMA]);
            parts.extend(present("x", valid, " THEN 0 ELSE 1 END"));
            parts.extend([AS, Name("asof_side", "side")]);
        } else {
            parts.extend([
                COMMA,
                Field("x", "asof_time", valid),
                Text("asof_side_value", ", 0"),
            ]);
            if wide {
                parts.push(Text("asof_wide", ", NULL"));
            }
        }
        parts.extend([
            Text("asof_from", " FROM "),
            Input(right, "x", sub(&any.target.r#use.r#ref())),
        ]);
        self.parts(unit, &parts)?;

        parts = Vec::new();
        // Without the bound the window reads every joined row, which gives the same latest times.
        // Neither server may compute the relation of the bound again: PostgreSQL computes one that
        // two reads share once, and MySQL one that it stores. Else its window has that of the first
        // relation of a chain, where it holds each key and time of this one.
        let stored = |unit: &Unit| stored_rows(unit, self.stored.contains(unit)) == Some(true);
        let own = self.pg() || matches!(&left.producer, Producer::Unit(unit) if stored(unit));
        let bound = if own { None } else { unit.first_of_chain() };
        let bound = bound.unwrap_or_else(|| (unit.inputs.0.clone(), tests.clone()));
        let (first, tests) = &bound;
        let (hi, keys) = tests.split_last().ok_or("ValueError: asof JOIN time")?;
        if self.pg() || self.t.peek() == Some("asof_bound_open") {
            let marks: Vec<(bool, bool, bool)> = keys.iter().map(|key| mark(self, key)).collect();
            parts.push(Text("asof_bound_open", " INNER JOIN (SELECT "));
            for ((name, key), mark) in names.iter().zip(keys).zip(&marks) {
                parts.extend([
                    Field("e", "asof_key", &key.earlier),
                    Collate(mark.0),
                    AS,
                    Name("asof_key", name),
                    COMMA,
                ]);
            }
            let misread =
                !own && !marks.iter().any(|mark| mark.0) && misread_bound(self.ast, first, tests);
            let (open, close) = if misread {
                ("MAX(COALESCE(", ")) AS ")
            } else {
                ("MAX(", ") AS ")
            };
            parts.extend([
                Text("asof_bound", open),
                Field("e", "asof_time", &hi.earlier),
                Text("asof_bound", close),
                Name("asof_time", "hi"),
                Text("asof_from", " FROM "),
                Input(first, "e", sub(&first.original.r#ref())),
            ]);
            self.parts(unit, &std::mem::take(&mut parts))?;
            let held = if self.pg() {
                unit.key_tests(self.ast)
            } else {
                Vec::new()
            };
            for (n, test) in held.iter().enumerate() {
                let before = if n == 0 {
                    Text("asof_where", " WHERE ")
                } else {
                    AND
                };
                self.parts(unit, &[before])?;
                self.scalar(test, "e")?;
            }
            for (n, (key, mark)) in keys.iter().zip(&marks).enumerate() {
                let text = if n > 0 { ", " } else { " GROUP BY " };
                parts.extend([
                    Text("asof_group", text),
                    Field("e", "asof_key", &key.earlier),
                    Collate(mark.0),
                ]);
            }
            parts.extend([
                Text("asof_bound_close", ") AS "),
                Name("asof_scope", "lb"),
                Text("asof_on", " ON "),
            ]);
            for ((name, key), mark) in names.iter().zip(&joined).zip(&marks) {
                parts.extend([
                    Field("x", "asof_key", key),
                    Collate(mark.1 || mark.2),
                    EQUAL,
                    Read("lb", "asof_key", name),
                    Collate(mark.2),
                    AND,
                ]);
            }
            parts.extend([
                Field("x", "asof_time", valid),
                Text("asof_operator", " <= "),
                Read("lb", "asof_time", "hi"),
            ]);
        }
        if pg {
            // No row passes this condition, so the FULL JOIN has each row of both sides alone: the
            // side of a joined row is 0, and that of an earlier row with a time is 1.
            parts.extend([
                Text("asof_union_close", ") AS "),
                Name("asof_scope", "j"),
                Text("asof_on", " ON "),
            ]);
            for ((name, key), mark) in names.iter().zip(keys).zip(&marks) {
                parts.extend([
                    Field(row, "asof_key", &key.earlier),
                    Collate(mark.0),
                    EQUAL,
                    Read("j", "asof_key", name),
                    AND,
                ]);
            }
            parts.extend([
                Field(row, "asof_time", time),
                EQUAL,
                Read("j", "asof_time", "t"),
                AND,
            ]);
            parts.extend(present(row, time, " THEN 1 ELSE 0 END"));
            parts.extend([EQUAL, Read("j", "asof_side", "side")]);
        }
        parts.extend([
            Text("asof_rows_close", ") AS "),
            Name("asof_scope", "u"),
            Text("asof_close", ") AS "),
            Name("asof_scope", "w"),
        ]);
        self.parts(unit, &parts)?;

        // PostgreSQL may put the window on the inner side of an INNER JOIN's nested loop and compute
        // it for each row of the other: it has a LEFT JOIN and a test that drops the other rows.
        let inner = self.pg() && unit.kind() == AuthoredJoinKind::Inner;
        let kind = if inner { "LEFT JOIN" } else { kind };
        self.syn("join_kind", &on, &format!(" {kind} "))?;
        self.join_relation(right)?;
        self.syn("join_on", &on, " ON ")?;
        // The authored tests, each read from the window's row.
        let right = &right.symbol.name;
        let operator = |test: &LatestTest| sub(test.comparison.original.original_ref());
        for ((name, key), mark) in read_back.iter().zip(keys).zip(&marks) {
            let joined = Field(right, "asof_key", &key.joined);
            self.parts(unit, &[joined, Collate(mark.1 || mark.2)])?;
            self.syn("asof_operator", &operator(key), " = ")?;
            self.parts(unit, &[Read("w", "asof_key", name), Collate(mark.2), AND])?;
            if mark.2 {
                // The same test without the marks, which decides nothing beside the other.
                let joined = Field(right, "asof_key", &key.joined);
                self.parts(unit, &[Read("w", "asof_key", name), EQUAL, joined, AND])?;
            }
        }
        self.parts(unit, &[Field(right, "asof_time", valid)])?;
        self.syn("asof_operator", &operator(last), " = ")?;
        let close = [
            Read("w", "asof_time", "best"),
            AND,
            Read("w", "asof_time", "t"),
            Text("asof_present", " IS NOT NULL"),
            Text("asof_where", " WHERE "),
            Read("w", "asof_side", "side"),
            Text("asof_side_value", " <> 0"),
        ];
        self.parts(unit, &close)?;
        if inner {
            let matched = [
                Text("asof_match_open", " AND CASE WHEN "),
                Field(right, "asof_time", valid),
                Text("asof_match_close", " IS NULL THEN 0 ELSE 1 END <> 0"),
            ];
            self.parts(unit, &matched)?;
        }
        // PostgreSQL moves no later test into a relation with an OFFSET, nor into a stored one.
        let joined = Unit::Join(unit.clone());
        if self.lean.contains(&joined) && !self.cut.contains(&joined) {
            self.syn("asof_fence", &on, " OFFSET 0")?;
        }
        Ok(())
    }
}
