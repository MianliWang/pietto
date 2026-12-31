//! Function calls (dates, `round`, text) and the clock.

use super::*;

use pietto_sql::sql::expressions::{_DATE_PARTS, lookup};
use pietto_sql::sql::failures::{
    DATE_OUT_OF_RANGE, LPAD_RESULT_LIMIT, MYSQL_DATE_OUT_OF_RANGE, MYSQL_DATE_RAISE,
    MYSQL_TIMESTAMP_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE, mysql_raise,
};
use pietto_sql::sql::mysql_expressions::_DATE_PARTS as MYSQL_DATE_PARTS;

/// A family-specific spelling for a scalar call.
fn call_spelling(family: &str, name: &str) -> Option<&'static str> {
    let table: &[(&str, &'static str)] = match family {
        "postgres" => &[
            ("lower", "lower"),
            ("upper", "upper"),
            ("trim", "trim"),
            ("len", "length"),
            ("replace", "replace"),
            ("abs", "abs"),
            ("nullif", "NULLIF"),
            ("coalesce", "COALESCE"),
            // PostgreSQL concat() skips NULL; `||` is NULL when any argument is.
            ("concat", ""),
        ],
        "mysql" => &[
            ("lower", "LOWER"),
            ("upper", "UPPER"),
            ("trim", "TRIM"),
            ("len", "CHAR_LENGTH"),
            ("replace", "REPLACE"),
            ("concat", "CONCAT"),
            ("abs", "ABS"),
            ("nullif", "NULLIF"),
            ("coalesce", "COALESCE"),
        ],
        _ => return None,
    };
    table.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// The UTF-8 bytes of a letter, as in a MySQL hexadecimal literal.
fn utf8_hex(letter: char) -> String {
    letter
        .encode_utf8(&mut [0; 4])
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `value` is a `now()` read, the statement clock (`project_refinement_rendering._now`).
pub fn now(value: &RowValue) -> bool {
    matches!(value, RowValue::SQLOperation(operation)
        if operation.kind == "scalar_call"
            && operation.original.callee_name() == Some("now")
            && operation.operands.is_empty())
}

/// A PostgreSQL constant of the type `tag` that COALESCE writes for a NULL key of a `same_value`,
/// whose NULL tests are compared beside it.
fn null_stand_in(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "Int" | "Float" | "Decimal" | "Duration" => "0",
        "Bool" => "FALSE",
        "Text" | "Bytes" => "''",
        "Date" | "Timestamp" | "Instant" => "'1970-01-01'",
        "UUID" => "'00000000-0000-0000-0000-000000000000'",
        _ => return None,
    })
}

impl<'a> _Writer<'a> {
    /// `_ClockWriter.scalar` of a `now()` read: the one statement-time parameter.
    pub(super) fn clock_read(&mut self, operation: &SQLOperation, index: i64) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(operation.original.original_ref());
        self.syntax(&format!("CAST(${index}"), "scalar_call_open", &reference)?;
        let suffix = parameters::anchor_suffix("pg_timestamp", None)?;
        self.syntax(&suffix, "scalar_call_close", &reference)?;
        self.enclose("scalar_call", &reference, start);
        self.clock_reads += 1;
        Ok(())
    }

    /// Whether the first argument of this MySQL call takes the binary COLLATE: INSTR compares by its
    /// collation, whatever the second's, and a NULLIF, REPLACE or LPAD has it, where our result is
    /// a binary Text.
    fn first_decides(&self, value: &SQLOperation) -> bool {
        self.family() == "mysql" && self.loses_collation(value, 0)
    }

    /// Whether an operand has the collation of a column that is no binary one, where our result is
    /// a binary Text.
    fn loses_collation(&self, value: &SQLOperation, position: usize) -> bool {
        !rows::own_collation(&value.realization) && self.own_text(&value.operands[position])
    }

    /// Whether an operand whose value a conditional, `coalesce` or `nullif` can give takes the
    /// binary COLLATE on PostgreSQL. It plans a CASE whose test it knows, and a NULLIF with NULL, as
    /// that operand alone, and sorts by the collation of what is left.
    pub(super) fn given_alone(&self, value: &SQLOperation, position: usize) -> bool {
        self.family() == "postgres" && self.loses_collation(value, position)
    }

    /// Whether the SQL of this value has the collation of a column that is no binary one.
    fn own_text(&self, value: &RowValue) -> bool {
        (rows::text_operands(self.ast, self.family(), std::slice::from_ref(value)).iter())
            .flatten()
            .any(|text| rows::own_collation(text))
    }

    /// Whether a binding can change the proven range of a `lpad` width: that of any computed value
    /// in a query with header parameters. Such a width stands under its guard, since no binding
    /// may change the statement.
    fn bound_width(&self, width: &RowValue) -> bool {
        self.parameterized && rows::constant_of(width).is_none() || self.varies(width)
    }

    /// Whether another value of a slot can change the width or the range of `value`.
    fn varies(&self, value: &RowValue) -> bool {
        self.slotted && rows::reads_computed_column(self.ast, value)
    }

    /// MySQL `lpad`: it keeps a longer text, which LPAD() cuts, and fails the statement where
    /// LPAD() gives NULL for a text past the server's packet. A computed text or width is a column
    /// of a derived table, so that MySQL computes it once.
    fn mysql_pad(&mut self, value: &SQLOperation, alias: &str) -> Raises<()> {
        let reference = Subject::from(value.original.original_ref());
        let [text, width, fill] = value.operands.as_slice() else {
            return Err(unrenderable("scalar call"));
        };
        if self.bare {
            self.syntax("LEFT(", "scalar_call_open", &reference)?;
            self.scalar(text, alias)?;
            self.syntax(", ", "scalar_call_separator", &reference)?;
            self.scalar(width, alias)?;
            return self.syntax(" * 0)", "scalar_call_close", &reference);
        }
        let (t, w) = (Some((text, "`text`")), Some((width, "`width`")));
        let f = Some((fill, ""));
        let mut parts = vec![("CASE WHEN CHAR_LENGTH(", t), (") >= ", w), (" THEN ", t)];
        parts.extend(
            if self.bound_width(width) || rows::mysql_guarded_pad(self.ast, self.family(), value) {
                vec![
                    (" ELSE COALESCE(LPAD(", t),
                    (", ", w),
                    (", ", f),
                    ("), CASE WHEN ", t),
                    (" IS NOT NULL AND ", w),
                    (
                        " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(8 AS SIGNED) END) END",
                        None,
                    ),
                ]
            } else {
                vec![(" ELSE LPAD(", t), (", ", w), (", ", f), (") END", None)]
            },
        );
        let columns: Vec<_> = [t, w]
            .into_iter()
            .flatten()
            .filter(|(operand, _)| !rows::repeated_in_place(operand))
            .collect();
        let derived = !columns.is_empty();
        if derived {
            self.syntax("(SELECT ", "scalar_call_open", &reference)?;
        }
        for (index, (part, operand)) in parts.into_iter().enumerate() {
            let role = match operand {
                Some(_) if index == 0 && !derived => "scalar_call_open",
                None if !derived => "scalar_call_close",
                _ => "scalar_call_separator",
            };
            self.syntax(part, role, &reference)?;
            match operand {
                // The fill, without a column, stands once.
                Some((operand, column))
                    if column.is_empty() || rows::repeated_in_place(operand) =>
                {
                    self.scalar(operand, alias)?;
                }
                Some((_, column)) => {
                    let read = format!("`pad`.{column}");
                    self.syntax(&read, "scalar_call_separator", &reference)?;
                }
                None => {}
            }
            // One branch of the CASE decides for all.
            self.collate(index == 2 && self.first_decides(value), &reference)?;
        }
        for (index, (operand, column)) in columns.into_iter().enumerate() {
            let part = if index == 0 { " FROM (SELECT " } else { ", " };
            self.syntax(part, "scalar_call_separator", &reference)?;
            self.scalar(operand, alias)?;
            let named = format!(" AS {column}");
            self.syntax(&named, "scalar_call_separator", &reference)?;
        }
        if derived {
            self.syntax(") AS `pad`)", "scalar_call_close", &reference)?;
        }
        Ok(())
    }

    /// `scalar` of one scalar call.
    pub(super) fn scalar_call(
        &mut self,
        value: &SQLOperation,
        alias: &str,
        start: i64,
        test: ZeroTest,
    ) -> Raises<()> {
        let family = self.family();
        let reference = Subject::from(value.original.original_ref());
        let operands = &value.operands;
        let tag = value.realization.tag.as_str();
        let name = value
            .original
            .callee_name()
            .ok_or_else(|| unrenderable("scalar call"))?;
        if !matches!(family, "postgres" | "mysql") {
            return Err(unrenderable("scalar call"));
        }
        if self.duration(value, alias)? {
            self.enclose("scalar_call", &reference, start);
            return Ok(());
        }
        let spelling = call_spelling(family, name);
        let postgres = family == "postgres";
        let date = tag == "Date";
        let unit = (name == "date_trunc" && operands.len() == 2)
            .then(|| rows::_static_literal_value(self.ast, &operands[0]))
            .flatten();
        // An operand that holds a placeholder has the order of `written_operand_order`. The bare form of
        // a guard holds none (`slot`).
        let placed = !self.bare && operands.iter().any(rows::holds_placeholder);
        // A second read of the value stands without the guard, as any other unit's call does.
        let unguarded = self.unguarded && !placed;
        let guarded_week = !unguarded && !self.bare && rows::week_unit(&unit);
        let counted = rows::mysql_counted_unit(&unit).filter(|_| family == "mysql");
        match name {
            "now" => {
                let opening = match family {
                    "postgres" => "(statement_timestamp() AT TIME ZONE 'UTC'",
                    "mysql" => "UTC_TIMESTAMP(6",
                    _ => return Err(unrenderable("scalar call")),
                };
                if !operands.is_empty() {
                    return Err(unrenderable("scalar call"));
                }
                self.syntax(opening, "scalar_call_open", &reference)?;
                self.syntax(")", "scalar_call_close", &reference)?;
            }
            "round" if family == "mysql" && tag == "Decimal" && matches!(operands.len(), 1 | 2) => {
                // MySQL infers a different scale when digits is a placeholder: the conversion
                // around every Decimal `round` gives it its own.
                self.syntax("ROUND(", "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                if operands.len() == 2 {
                    self.syntax(", ", "scalar_call_separator", &reference)?;
                    self.scalar(&operands[1], alias)?;
                }
                self.syntax(")", "scalar_call_close", &reference)?;
            }
            "round" if family == "mysql" && tag == "Float" && operands.len() == 1 => {
                // ROUND(DOUBLE) can take ties to even. Truncate first so
                // the fractional comparison uses the exact input value. The first
                // copy alone holds the guards of the Float operations in it.
                let outer = self.repeating;
                let parts = [
                    ("(CASE WHEN ABS(", "scalar_call_open"),
                    (" - TRUNCATE(", "scalar_call_separator"),
                    (", 0)) >= 0.5 THEN TRUNCATE(", "scalar_call_separator"),
                    (", 0) + CASE WHEN ", "scalar_call_separator"),
                    (
                        " < 0 THEN -1.0 ELSE 1.0 END ELSE TRUNCATE(",
                        "scalar_call_separator",
                    ),
                ];
                for ((part, role), operand) in parts.into_iter().zip(value.written()) {
                    self.syntax(part, role, &reference)?;
                    self.scalar(operand, alias)?;
                    self.repeating = true;
                }
                self.repeating = outer;
                self.syntax(", 0) END)", "scalar_call_close", &reference)?;
            }
            "round" => {
                if !postgres {
                    return Err(unrenderable("scalar call"));
                }
                match (operands.len(), tag) {
                    (2, _) => {
                        self.syntax("round(", "scalar_call_open", &reference)?;
                        self.scalar(&operands[0], alias)?;
                        self.syntax(", CAST(", "scalar_call_separator", &reference)?;
                        self.scalar(&operands[1], alias)?;
                        self.syntax(" AS pg_catalog.int4))", "scalar_call_close", &reference)?;
                    }
                    (1, "Decimal") => {
                        self.syntax("round(", "scalar_call_open", &reference)?;
                        self.scalar(&operands[0], alias)?;
                        self.syntax(")", "scalar_call_close", &reference)?;
                    }
                    (1, "Float") => {
                        let texts = [
                            ("(CASE WHEN abs((", "scalar_call_open"),
                            (") - trunc(", "scalar_call_separator"),
                            (") ) >= 0.5 THEN trunc(", "scalar_call_separator"),
                            (" ) + (CASE WHEN ", "scalar_call_separator"),
                            (
                                " < 0 THEN -1.0 ELSE 1.0 END) ELSE trunc(",
                                "scalar_call_separator",
                            ),
                        ];
                        for ((text, role), operand) in texts.into_iter().zip(value.written()) {
                            self.syntax(text, role, &reference)?;
                            self.scalar(operand, alias)?;
                        }
                        self.syntax(" ) END)", "scalar_call_close", &reference)?;
                    }
                    _ => return Err(unrenderable("scalar call")),
                }
            }
            "lpad" if !postgres => self.mysql_pad(value, alias)?,
            _ if let Some(unit) = counted => {
                let (epoch, failure) = if date {
                    ("DATE '0001-01-01'", MYSQL_DATE_OUT_OF_RANGE)
                } else {
                    (
                        "TIMESTAMP '0001-01-01 00:00:00.000000'",
                        MYSQL_TIMESTAMP_OUT_OF_RANGE,
                    )
                };
                self.syntax("CASE ", "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                let opening = format!(
                    " WHEN '{}' THEN DATE_ADD({epoch}, INTERVAL ",
                    unit.to_lowercase()
                );
                self.syntax(&opening, "scalar_call_separator", &reference)?;
                let (mut guard, mut end) = (String::new(), "");
                if guarded_week {
                    // DATE() is NULL for a row that an outer JOIN lacks, where MySQL 8.4.13 takes a
                    // comparison of a column that is never NULL for true.
                    // server fault: compared-time-without-its-row
                    self.syntax("CASE WHEN DATE(", "scalar_call_separator", &reference)?;
                    self.scalar(&operands[1], alias)?;
                    guard = format!(") < DATE '1000-01-06' THEN {} ELSE ", mysql_raise(failure));
                    end = " END";
                }
                let count = format!("{guard}TIMESTAMPDIFF({unit}, DATE '0001-01-01', ");
                self.syntax(&count, "scalar_call_separator", &reference)?;
                let outer = self.unguarded;
                self.unguarded |= guarded_week;
                self.scalar(value.repeats.first().unwrap_or(&operands[1]), alias)?;
                self.unguarded = outer;
                let closing = format!("){end} {unit}) END");
                self.syntax(&closing, "scalar_call_close", &reference)?;
            }
            _ if guarded_week || matches!(name, "lpad" | "add_months" | "months_between") => {
                let failure = if date {
                    DATE_OUT_OF_RANGE
                } else {
                    TIMESTAMP_OUT_OF_RANGE
                };
                let raise = if guarded_week {
                    let kind = if date { "DATE" } else { "TIMESTAMP" };
                    format!(" < {kind} '1000-01-06' THEN CAST('{failure}' || substr(CAST(")
                } else if postgres {
                    format!(
                        ", 0) AS pg_catalog.int4)) AND TIMESTAMP '9999-12-31 23:59:59.499999' THEN CAST('{failure}' || substr(CAST("
                    )
                } else {
                    format!(
                        ", TIMESTAMP '9999-12-31 23:59:59.499999') THEN {} ELSE ",
                        mysql_raise(MYSQL_TIMESTAMP_OUT_OF_RANGE)
                    )
                };
                let shifted = format!(
                    " AS pg_catalog.int4) END), TIMESTAMP '9000-01-01 12:00:00'), TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'), TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'), CAST((SELECT '{DATE_OUT_OF_RANGE}') || '' AS timestamp)), TIMESTAMP '9000-01-01 12:00:00') AS date) - 2921940)"
                );
                let (before, last, after) = (
                    format!(
                        ", 0), -108000) MONTH), INTERVAL {MYSQL_DATE_RAISE}(DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST("
                    ),
                    format!(", 0), 108000) MONTH), INTERVAL {MYSQL_DATE_RAISE}("),
                    ", DATE_SUB(DATE '9999-12-31', INTERVAL LEAST(GREATEST(",
                );
                let wide = name == "lpad"
                    && postgres
                    && operands.get(1).is_some_and(|width| {
                        placed && !rows::constant_width(operands)
                            || self.bound_width(width)
                            || rows::postgres_guarded_pad(&rows::realization_of(
                                self.ast, width, family,
                            ))
                    });
                let held = format!(
                    " BETWEEN 0 AND {} THEN CAST(",
                    rows::POSTGRES_PAD_CHARACTERS
                );
                let limit = format!(" THEN CAST('{LPAD_RESULT_LIMIT}' || left(");
                // The text before each operand of `written_operand_order`, then the closing text; a
                // form without the guard writes other operands, in an order of its own. lpad never
                // truncates a longer text, as both servers' LPAD() does. add_months reads its Date
                // once (`pietto_sql`'s `_render_call` says how it fails).
                let (texts, own): (&[&str], Option<&[usize]>) = match (name, family) {
                    // Of a width that int4 may not hold: a NULL text or width gives NULL. The
                    // failure reads both operands, or PostgreSQL would fold it while it plans.
                    ("lpad", "postgres") if wide && unguarded => (
                        &[
                            "(CASE WHEN length(",
                            ") >= ",
                            " THEN ",
                            " ELSE lpad(",
                            ", CASE WHEN ",
                            &held,
                            " AS pg_catalog.int4) END, ",
                            ") END)",
                        ],
                        Some(&[0, 1, 0, 0, 1, 1, 2]),
                    ),
                    ("lpad", "postgres") if wide => (
                        &[
                            "(CASE WHEN length(",
                            ") >= ",
                            " THEN ",
                            " ELSE lpad(",
                            ", CASE WHEN ",
                            &held,
                            " AS pg_catalog.int4) WHEN length(",
                            ") < ",
                            &limit,
                            ", CAST(",
                            " * 0 AS pg_catalog.int4)) AS pg_catalog.int4) END, ",
                            ") END)",
                        ],
                        None,
                    ),
                    ("lpad", "postgres") => (
                        &[
                            "(CASE WHEN length(",
                            ") >= ",
                            " THEN ",
                            " ELSE lpad(",
                            ", CAST(",
                            " AS pg_catalog.int4), ",
                            ") END)",
                        ],
                        None,
                    ),
                    // Only the week of 1000-01-01 starts before the first date.
                    ("date_trunc", _) if date => (
                        &[
                            "(CASE WHEN ",
                            &raise,
                            " AS pg_catalog.text), 1, 0) AS date) ELSE CAST(date_trunc(",
                            ", CAST(",
                            " AS timestamp)) AS date) END)",
                        ],
                        None,
                    ),
                    ("date_trunc", _) => (
                        &[
                            "(CASE WHEN ",
                            &raise,
                            " AS pg_catalog.text), 1, 0) AS timestamp) ELSE date_trunc(",
                            ", ",
                            ") END)",
                        ],
                        None,
                    ),
                    // The months between the two calendar months, less one where so many months
                    // put the first value after the second. date_part() is exact here, and half
                    // the time of EXTRACT, whose numeric arithmetic the statement does not need.
                    ("months_between", "postgres") => (
                        &[
                            "CAST(12 * (date_part('year', ",
                            ") - date_part('year', ",
                            ")) + date_part('month', ",
                            ") - date_part('month', ",
                            ") - CASE WHEN ",
                            " + make_interval(years => CAST(date_part('year', ",
                            ") - date_part('year', ",
                            ") AS pg_catalog.int4), months => CAST(date_part('month', ",
                            ") - date_part('month', ",
                            ") AS pg_catalog.int4)) > ",
                            " THEN 1 ELSE 0 END AS pg_catalog.int8)",
                        ],
                        None,
                    ),
                    // TIMESTAMPDIFF(MONTH, a, b) itself does not move the day to the end of a
                    // shorter month.
                    ("months_between", "mysql") => (
                        &[
                            "CAST(TIMESTAMPDIFF(MONTH, DATE '0001-01-01', ",
                            ") - TIMESTAMPDIFF(MONTH, DATE '0001-01-01', ",
                            ") - (DATE_ADD(",
                            ", INTERVAL TIMESTAMPDIFF(MONTH, DATE '0001-01-01', ",
                            ") - TIMESTAMPDIFF(MONTH, DATE '0001-01-01', ",
                            ") MONTH) > ",
                            ") AS SIGNED)",
                        ],
                        None,
                    ),
                    // PostgreSQL computes a call of literals while it plans, so an unguarded
                    // one wraps months that no result has.
                    ("add_months", "postgres") if unguarded && !date => (
                        &[
                            "(",
                            " + make_interval(months => CAST(",
                            " % 108000 AS pg_catalog.int4)))",
                        ],
                        Some(&[0, 1]),
                    ),
                    // The last timestamp moved back is no bound: it would refuse the last half
                    // second of a shorter month. The result itself, which PostgreSQL has, is one.
                    ("add_months", "postgres") if !date => (
                        &[
                            "(",
                            " + make_interval(months => CASE WHEN ",
                            " NOT BETWEEN -107999 AND 107999 OR ",
                            " + make_interval(months => CAST(GREATEST(",
                            ", 0) AS pg_catalog.int4)) NOT BETWEEN TIMESTAMP '1000-01-01' - make_interval(months => CAST(LEAST(",
                            &raise,
                            " AS pg_catalog.text) || CAST(",
                            " AS pg_catalog.text), 1, 0) AS pg_catalog.int4) ELSE CAST(",
                            " AS pg_catalog.int4) END))",
                        ],
                        None,
                    ),
                    ("add_months", "postgres") => (
                        &[
                            "(CAST(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE(",
                            " + make_interval(years => 8000, months => CASE WHEN ",
                            " NOT BETWEEN -108000 AND 108000 THEN 1200000 ELSE CAST(",
                            &shifted,
                        ],
                        None,
                    ),
                    ("add_months", "mysql") if self.bare => {
                        (&["DATE_ADD(", ", INTERVAL ", " * 0 MONTH)"], Some(&[0, 1]))
                    }
                    ("add_months", "mysql") if unguarded => {
                        (&["DATE_ADD(", ", INTERVAL ", " MONTH)"], Some(&[0, 1]))
                    }
                    ("add_months", "mysql") if !date => (
                        &[
                            "DATE_ADD(",
                            ", INTERVAL CASE WHEN ",
                            " NOT BETWEEN TIMESTAMPDIFF(MONTH, ",
                            ", TIMESTAMP '1000-01-01 00:00:00') AND TIMESTAMPDIFF(MONTH, ",
                            &raise,
                            " END MONTH)",
                        ],
                        None,
                    ),
                    ("add_months", "mysql") => (
                        &[
                            "DATE_ADD(DATE_SUB(DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST(",
                            &before,
                            ", 0), -108000) MONTH), DATE_ADD(DATE_SUB(DATE '9999-12-31', INTERVAL LEAST(GREATEST(",
                            &last,
                            after,
                            ", 0), 108000) MONTH)) + 6) - 9223372036854775807 DAY)) + 7) - 9223372036854775807 - 1 DAY), INTERVAL ",
                            " MONTH)",
                        ],
                        None,
                    ),
                    _ => return Err(unrenderable("scalar call")),
                };
                let constant = name != "lpad" || !wide;
                let order = rows::written_operand_order(
                    family,
                    "scalar_call",
                    Some(name),
                    tag,
                    operands.len(),
                    usize::from(constant),
                );
                let order = order.into_iter().map(|(position, _)| position).collect();
                let positions: Vec<usize> = own.map_or(order, <[usize]>::to_vec);
                let written = value.written();
                if operands.len() != if name == "lpad" { 3 } else { 2 }
                    || texts.len() != positions.len() + 1
                    || placed && (own.is_some() || written.len() != positions.len())
                {
                    return Err(unrenderable("scalar call"));
                }
                for (index, text) in texts.iter().enumerate() {
                    let role = if index == 0 {
                        "scalar_call_open"
                    } else if index == positions.len() {
                        "scalar_call_close"
                    } else {
                        "scalar_call_separator"
                    };
                    self.syntax(text, role, &reference)?;
                    if let Some(&position) = positions.get(index) {
                        let outer = self.unguarded;
                        self.unguarded |= positions[..index].contains(&position);
                        let operand = if placed {
                            written.get(index).copied()
                        } else {
                            operands.get(position)
                        };
                        self.scalar(operand.ok_or_else(|| unrenderable("scalar call"))?, alias)?;
                        self.unguarded = outer;
                    }
                }
            }
            "date_trunc" if family == "mysql" && operands.len() == 2 => {
                let literal = rows::_static_literal_value(self.ast, &operands[0]);
                let (unit, format) = rows::mysql_truncation_format(&literal)
                    .ok_or_else(|| unrenderable("scalar call"))?;
                let target = if tag == "Date" { "DATE" } else { "DATETIME(6)" };
                self.syntax("CASE ", "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                self.syntax(
                    &format!(" WHEN '{unit}' THEN CAST(DATE_FORMAT("),
                    "scalar_call_separator",
                    &reference,
                )?;
                self.scalar(&operands[1], alias)?;
                self.syntax(
                    &format!(", '{format}') AS {target}) END"),
                    "scalar_call_close",
                    &reference,
                )?;
            }
            "date_trunc" => {
                if !postgres || operands.len() != 2 {
                    return Err(unrenderable("scalar call"));
                }
                let opening = if date {
                    "CAST(date_trunc("
                } else {
                    "date_trunc("
                };
                self.syntax(opening, "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                let between = if date { ", CAST(" } else { ", " };
                self.syntax(between, "scalar_call_separator", &reference)?;
                self.scalar(&operands[1], alias)?;
                let close = if date { " AS timestamp))" } else { ")" };
                self.syntax(close, "scalar_call_close", &reference)?;
                if date {
                    self.syntax(" AS date)", "scalar_call_close", &reference)?;
                }
            }
            "substr" => {
                let [text, start, length] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let opening = if postgres { "substring(" } else { "SUBSTRING(" };
                self.syntax(opening, "scalar_call_open", &reference)?;
                self.scalar(text, alias)?;
                for (operand, separator) in [(start, " FROM "), (length, " FOR ")] {
                    self.syntax(
                        if postgres { separator } else { ", " },
                        "scalar_call_separator",
                        &reference,
                    )?;
                    if postgres {
                        self.syntax("CAST(", "scalar_call_index_cast_open", &reference)?;
                    }
                    self.scalar(operand, alias)?;
                    if postgres {
                        self.syntax(
                            " AS pg_catalog.int4)",
                            "scalar_call_index_cast_close",
                            &reference,
                        )?;
                    }
                }
                self.syntax(")", "scalar_call_close", &reference)?;
            }
            "len" => {
                let [text] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let spelling = spelling.ok_or_else(|| unrenderable("length"))?;
                self.syntax(&format!("CAST({spelling}("), "scalar_call_open", &reference)?;
                self.scalar(text, alias)?;
                let cast = if postgres {
                    "pg_catalog.int8"
                } else {
                    "SIGNED"
                };
                self.syntax(&format!(") AS {cast})"), "scalar_call_close", &reference)?;
            }
            "date_of" => {
                let [date] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                if postgres {
                    self.syntax("CAST(", "scalar_call_open", &reference)?;
                    self.scalar(date, alias)?;
                    self.syntax(" AS date)", "scalar_call_close", &reference)?;
                } else {
                    self.syntax("DATE(", "scalar_call_open", &reference)?;
                    self.scalar(date, alias)?;
                    self.syntax(")", "scalar_call_close", &reference)?;
                }
            }
            "same_value" => {
                let [left, right] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let collates = self.text_collates(rows::TextUse::Equal, operands);
                let keyed = (self.keyed.iter()).any(|key| std::ptr::eq(&**key, value));
                let zeroed = self.zeroed(value);
                let casts = rows::equality_operands(self.ast, family, value);
                let side = |w: &mut Self, position: usize| {
                    w.equality_side(casts[position], &reference, |w| {
                        w.operand(value, position, alias)
                    })
                };
                let stand_in = |operand| {
                    null_stand_in(&rows::realization_of(self.ast, operand, family).tag)
                        .filter(|_| keyed)
                };
                if let (Some(a), Some(b)) = (stand_in(left), stand_in(right)) {
                    self.syntax("((", "scalar_call_open", &reference)?;
                    for (position, text) in [
                        (0, " IS NULL) = ("),
                        (1, " IS NULL) AND COALESCE("),
                        (0, &format!(", {a}) = COALESCE(")),
                    ] {
                        side(self, position)?;
                        if !text.starts_with(" IS NULL") {
                            self.collate(collates[position], &reference)?;
                        }
                        self.syntax(text, "scalar_call_separator", &reference)?;
                    }
                    side(self, 1)?;
                    self.collate(collates[1], &reference)?;
                    self.syntax(&format!(", {b}))"), "scalar_call_close", &reference)?;
                } else if test != ZeroTest::Plain {
                    let role = "scalar_call_separator";
                    self.syntax("(", "scalar_call_open", &reference)?;
                    self.float_equality(test, name, [0, 1], role, &reference, |w, side| {
                        w.operand(value, side, alias)
                    })?;
                    self.syntax(")", "scalar_call_close", &reference)?;
                } else if self.looked.equates(value) {
                    let first = usize::from(self.looked.test(value) == Form::Turned);
                    self.syntax("(", "scalar_call_open", &reference)?;
                    side(self, first)?;
                    self.syntax(" = ", "scalar_call_separator", &reference)?;
                    side(self, 1 - first)?;
                    self.syntax(")", "scalar_call_close", &reference)?;
                // A sum with zero gives MySQL no column to look up by.
                } else if !zeroed && beside_equality(self.ast, &self.equated, operands) {
                    self.syntax("(COALESCE(", "scalar_call_open", &reference)?;
                    for (position, text) in [(0, ") <=> "), (1, " AND "), (0, " <=> COALESCE(")] {
                        side(self, position)?;
                        self.collate(collates[position], &reference)?;
                        self.syntax(text, "scalar_call_separator", &reference)?;
                    }
                    side(self, 1)?;
                    self.collate(collates[1], &reference)?;
                    self.syntax("))", "scalar_call_close", &reference)?;
                } else {
                    let operator = if postgres {
                        " IS NOT DISTINCT FROM "
                    } else {
                        " <=> "
                    };
                    self.syntax("(", "scalar_call_open", &reference)?;
                    side(self, 0)?;
                    self.collate(collates[0], &reference)?;
                    self.canonical_zero(zeroed, &reference)?;
                    self.syntax(operator, "scalar_call_separator", &reference)?;
                    side(self, 1)?;
                    self.collate(collates[1], &reference)?;
                    self.canonical_zero(zeroed, &reference)?;
                    self.syntax(")", "scalar_call_close", &reference)?;
                }
            }
            "matches" => {
                let [value, pattern] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let (open, operator, close) = if postgres {
                    ("(", " ~ ", ")")
                } else {
                    ("REGEXP_LIKE(", ", ", ", 'c')")
                };
                let collates = self.text_collates(rows::TextUse::Order, operands);
                self.syntax(open, "scalar_call_open", &reference)?;
                self.scalar(value, alias)?;
                self.collate(collates[0], &reference)?;
                self.syntax(operator, "scalar_call_separator", &reference)?;
                self.scalar(pattern, alias)?;
                self.collate(collates[1], &reference)?;
                self.syntax(close, "scalar_call_close", &reference)?;
            }
            "contains" | "starts_with" | "ends_with" => {
                if operands.len() != 2 {
                    return Err(unrenderable("scalar call"));
                }
                let collates = self.text_collates(rows::TextUse::Equal, operands);
                if name == "contains" {
                    let opening = if postgres { "(strpos(" } else { "(INSTR(" };
                    self.syntax(opening, "scalar_call_open", &reference)?;
                    self.scalar(&operands[0], alias)?;
                    self.collate(collates[0] || self.first_decides(value), &reference)?;
                    self.syntax(", ", "scalar_call_separator", &reference)?;
                    self.scalar(&operands[1], alias)?;
                    self.collate(collates[1], &reference)?;
                    self.syntax(") > 0)", "scalar_call_close", &reference)?;
                } else {
                    let written = value.written();
                    let mut function = if name == "starts_with" {
                        "left"
                    } else {
                        "right"
                    }
                    .to_owned();
                    if family == "mysql" {
                        function = function.to_uppercase();
                    }
                    self.syntax(&format!("({function}("), "scalar_call_open", &reference)?;
                    self.scalar(&operands[0], alias)?;
                    self.collate(collates[0], &reference)?;
                    self.syntax(", ", "scalar_call_separator", &reference)?;
                    let length = if postgres { "length(" } else { "CHAR_LENGTH(" };
                    self.syntax(length, "scalar_call_nested_open", &reference)?;
                    self.scalar(written[1], alias)?;
                    self.syntax(")", "scalar_call_nested_close", &reference)?;
                    self.syntax(" ) = ", "scalar_call_operator", &reference)?;
                    self.scalar(written[2], alias)?;
                    self.collate(collates[1], &reference)?;
                    self.syntax(")", "scalar_call_close", &reference)?;
                }
            }
            _ if name == "sign" || lookup(_DATE_PARTS, name).is_some() => {
                let [operand] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let (parts, sign, cast) = if postgres {
                    (_DATE_PARTS, "sign(", "pg_catalog.int8")
                } else {
                    (MYSQL_DATE_PARTS, "SIGN(", "SIGNED")
                };
                let (open, close) = lookup(parts, name).unwrap_or((sign, ")"));
                self.syntax(&format!("CAST({open}"), "scalar_call_open", &reference)?;
                self.scalar(operand, alias)?;
                self.syntax(
                    &format!("{close} AS {cast})"),
                    "scalar_call_close",
                    &reference,
                )?;
            }
            "lower" | "upper"
                if family == "mysql"
                    && operands.len() == 1
                    && rows::mysql_case(self.ast, name, &operands[0]) != rows::MysqlCase::Bare =>
            {
                // LOWER and UPPER cut a text at a letter whose pair is longer: replace those
                // letters first. The 17 of UPPER only where it did cut, if the operand can stand
                // in the SQL more than once. Each reads a copy, or it would change the operand.
                let function = spelling.ok_or_else(|| unrenderable("scalar call"))?;
                let letters = rows::mysql_longer_letters(name);
                let copied = format!("{function}(CAST(");
                let copy_close = " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin)";
                let replaced = format!("{function}({}", "REPLACE(".repeat(letters.len()));
                let mut replaced_close = String::new();
                for (letter, pair) in letters {
                    replaced_close.push_str(&format!(
                        ", _utf8mb4 X'{}', _utf8mb4 X'{}')",
                        utf8_hex(*letter),
                        utf8_hex(*pair)
                    ));
                }
                replaced_close.push(')');
                let (before, after) =
                    if rows::mysql_case(self.ast, name, &operands[0]) == rows::MysqlCase::Copied {
                        (vec![copied], copy_close.to_owned())
                    } else if name == "upper"
                        && !rows::mysql_reads_slot(&operands[0])
                        && rows::repeatable_scalar_operands(self.ast, operands)
                    {
                        // MySQL finds a missing row by an IF whose two values are NULL for it.
                        let [open, then, other, close] = match self.guards.outer {
                            true => ["IF(", ", ", ", ", ")"],
                            false => ["CASE WHEN ", " THEN ", " ELSE ", " END"],
                        };
                        (
                            vec![
                                format!("{open}CHAR_LENGTH({function}("),
                                ")) < CHAR_LENGTH(".to_owned(),
                                format!("){then}{replaced}"),
                                format!("{replaced_close}{other}{copied}"),
                            ],
                            format!("{copy_close}{close}"),
                        )
                    } else {
                        (vec![replaced], replaced_close)
                    };
                for (index, text) in before.iter().enumerate() {
                    let role = if index == 0 {
                        "scalar_call_open"
                    } else {
                        "scalar_call_separator"
                    };
                    self.syntax(text, role, &reference)?;
                    self.scalar(&operands[0], alias)?;
                    self.collate(self.own_text(&operands[0]), &reference)?;
                }
                self.syntax(&after, "scalar_call_close", &reference)?;
            }
            _ => {
                let Some(spelling) = spelling.filter(|_| !operands.is_empty()) else {
                    return Err(unrenderable("scalar call"));
                };
                let width = |realization: &rows::Realization| {
                    (realization.domain.get("max_characters")).and_then(rows::int_wide)
                };
                // Whether an operand can have more characters than `most`.
                let wider = |operand: &RowValue, most: i128| {
                    self.varies(operand)
                        || width(&rows::realization_of(self.ast, operand, family)) > Some(most)
                };
                let longer = name == "replace"
                    && (operands.iter().any(rows::reads_placeholder)
                        || wider(&operands[0], 0) && wider(&operands[2], 1));
                let (opening, closing) = if family == "mysql" && (name == "concat" || longer) {
                    // CONCAT metadata depends on storage widths and literal bytes, and MySQL
                    // types a REPLACE that adds characters too short: a stored one is cut.
                    let vary = operands.iter().any(|operand| self.varies(operand));
                    let Some(width) = rows::mysql_cast_width(value, vary) else {
                        return Err(unrenderable("scalar call"));
                    };
                    (
                        format!("CAST({spelling}("),
                        format!(
                            ") AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
                        ),
                    )
                } else if name == "nullif"
                    && family == "mysql"
                    && matches!(tag, "Timestamp" | "Instant")
                {
                    // server fault: nullif-of-a-time-loses-digits
                    // MySQL types this NULLIF as VARCHAR, and reads it as a number,
                    // losing digits, where a DATETIME is needed; cast its text.
                    (
                        "CAST(CAST(NULLIF(".to_owned(),
                        ") AS CHAR) AS DATETIME(6))".to_owned(),
                    )
                } else if name == "nullif" && family == "mysql" && tag == "Date" {
                    (
                        "CAST(CAST(NULLIF(".to_owned(),
                        ") AS CHAR) AS DATE)".to_owned(),
                    )
                } else if matches!(name, "lower" | "upper")
                    && let Some(own) = rows::case_collation(
                        family,
                        &rows::realization_of(self.ast, &operands[0], family),
                    )
                {
                    // Two named collations in one comparison are an error (42P21), so the binary
                    // one ends the value.
                    (
                        format!("({spelling}("),
                        format!(
                            " COLLATE pg_catalog.\"{}\") COLLATE \"C\")",
                            own.replace('"', "\"\"")
                        ),
                    )
                } else {
                    // The least Int has no absolute value.
                    let zero = self.bare && name == "abs" && tag == "Int";
                    let close = if zero { " * 0)" } else { ")" };
                    (format!("{spelling}("), close.to_owned())
                };
                self.syntax(&opening, "scalar_call_open", &reference)?;
                let separator = if spelling.is_empty() { " || " } else { ", " };
                // NULLIF compares its two values.
                let r#use = if name == "nullif" {
                    rows::TextUse::Equal
                } else {
                    rows::TextUse::Mix
                };
                let mut collates = self.text_collates(r#use, operands);
                collates[0] |= match name {
                    "lower" | "upper" => family == "mysql" && self.own_text(&operands[0]),
                    "nullif" => self.loses_collation(value, 0),
                    "replace" => !longer && self.first_decides(value),
                    _ => false,
                };
                for (position, collates) in collates.into_iter().enumerate() {
                    if position > 0 {
                        self.syntax(separator, "scalar_call_separator", &reference)?;
                    }
                    self.operand(value, position, alias)?;
                    let alone = name == "coalesce" && self.given_alone(value, position);
                    self.collate(collates || alone, &reference)?;
                }
                self.syntax(&closing, "scalar_call_close", &reference)?;
            }
        }
        self.enclose("scalar_call", &reference, start);
        Ok(())
    }
}
