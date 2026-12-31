//! Re-read of function calls.

use super::*;

use pietto_sql::sql::failures::{
    DATE_OUT_OF_RANGE, LPAD_RESULT_LIMIT, MYSQL_DATE_OUT_OF_RANGE, MYSQL_DATE_RAISE,
    MYSQL_TIMESTAMP_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE, mysql_raise,
};

/// The verifier's own scalar-call spelling table (`KeyError` for another family).
fn call_spelling(family: &str, name: &str) -> Check<Option<&'static str>> {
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
        _ => return Err("KeyError: family"),
    };
    Ok(table.iter().find(|(k, _)| *k == name).map(|(_, v)| *v))
}

/// The verifier's own texts around the value of a calendar part.
fn part_spelling(name: &str, postgres: bool) -> Option<(&'static str, &'static str)> {
    if !postgres {
        let signed = ") AS SIGNED)";
        return Some(match name {
            "year" => ("CAST(YEAR(", signed),
            "quarter" => ("CAST(QUARTER(", signed),
            "month" => ("CAST(MONTH(", signed),
            "day" => ("CAST(DAY(", signed),
            "day_of_year" => ("CAST(DAYOFYEAR(", signed),
            "iso_year" => ("CAST(YEARWEEK(", ", 3) DIV 100 AS SIGNED)"),
            "iso_week" => ("CAST(WEEK(", ", 3) AS SIGNED)"),
            "weekday" => ("CAST(WEEKDAY(", signed),
            "hour" => ("CAST(HOUR(", signed),
            "minute" => ("CAST(MINUTE(", signed),
            "second" => ("CAST(SECOND(", signed),
            "microsecond" => ("CAST(MICROSECOND(", signed),
            "sign" => ("CAST(SIGN(", signed),
            _ => return None,
        });
    }
    let int8 = ") AS pg_catalog.int8)";
    Some(match name {
        "year" => ("CAST(date_part('year', ", int8),
        "quarter" => ("CAST(date_part('quarter', ", int8),
        "month" => ("CAST(date_part('month', ", int8),
        "day" => ("CAST(date_part('day', ", int8),
        "day_of_year" => ("CAST(date_part('doy', ", int8),
        "iso_year" => ("CAST(date_part('isoyear', ", int8),
        "iso_week" => ("CAST(date_part('week', ", int8),
        "weekday" => ("CAST(date_part('isodow', ", ") - 1 AS pg_catalog.int8)"),
        "hour" => ("CAST(date_part('hour', ", int8),
        "minute" => ("CAST(date_part('minute', ", int8),
        "second" => ("CAST(floor(EXTRACT(SECOND FROM ", ")) AS pg_catalog.int8)"),
        "microsecond" => (
            "CAST(EXTRACT(MICROSECONDS FROM ",
            ") % 1000000 AS pg_catalog.int8)",
        ),
        "sign" => ("CAST(sign(", int8),
        _ => return None,
    })
}

/// A MySQL `lpad` after `CASE WHEN CHAR_LENGTH(`: each operand's position (0 the text, 1 the
/// width, 2 the fill) and the text after it.
const PAD: [(usize, &str); 6] = [
    (0, ") >= "),
    (1, " THEN "),
    (0, " ELSE LPAD("),
    (0, ", "),
    (1, ", "),
    (2, ") END"),
];

/// The same where LPAD() can give NULL for a text past the server's packet, which then raises.
const GUARDED_PAD: [(usize, &str); 8] = [
    (0, ") >= "),
    (1, " THEN "),
    (0, " ELSE COALESCE(LPAD("),
    (0, ", "),
    (1, ", "),
    (2, "), CASE WHEN "),
    (0, " IS NOT NULL AND "),
    (
        1,
        " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(8 AS SIGNED) END) END",
    ),
];

/// Whether the text or width of a MySQL `lpad` is a column of the derived table `pad`: any but a
/// constant, a column read or a few operations on them, none an `lpad`.
pub(super) fn pad_column(operand: &RowValue) -> bool {
    let is_once = |node: &RowValue| match node {
        RowValue::SQLOperation(call) => call.original.callee_name() == Some("lpad"),
        RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_) => false,
        _ => chain_of(node).is_none(),
    };
    let nodes = rows::value_nodes(operand);
    nodes.len() > rows::PAD_PARTS || rows::reads_placeholder(operand) || nodes.iter().any(is_once)
}

impl RowBytes<'_> {
    /// Whether the COLLATE ends the first argument of a MySQL call whose own collation decides it
    /// alone, whatever the others have: how INSTR compares and LOWER and UPPER map letters, and
    /// what the text of a NULLIF, REPLACE or LPAD has. A result that keeps that collation needs none.
    fn first_collated(&self, value: &SQLOperation) -> bool {
        let first = value
            .operands
            .first()
            .and_then(|v| self.operand_collation(v));
        let kept = Self::collation_of(Some(&value.realization));
        !self.pg() && kept != first && first.is_some_and(|name| !self.by_code_points(&name))
    }

    /// The collation of the column that the text of a PostgreSQL `lower` or `upper` comes from,
    /// where the SQL of the text has another one. Under these three only ASCII letters have a pair,
    /// as under the binary COLLATE.
    fn letters_collation(&self, text: &RowValue) -> Option<String> {
        let realization = rows::realization_of(self.ast, text, self.family);
        let origin = realization.origins.iter().next().filter(|_| self.pg())?;
        let plain = ["C", "POSIX", "ucs_basic"].contains(&origin.as_str());
        (!plain && Self::collation_of(Some(&realization)).as_ref() != Some(origin))
            .then(|| origin.clone())
    }

    /// Whether the characters or the range of `operand` are those of a column that a slot of an
    /// earlier stage can change.
    fn varies(&self, operand: &RowValue) -> bool {
        self.slotted && rows::reads_computed_column(self.ast, operand)
    }

    /// A computed text or width is a column of the derived table `pad`, written once behind the
    /// form that reads it; a column read or a constant stands in the form itself.
    fn mysql_pad(&mut self, value: &Arc<SQLOperation>, alias: &str) -> Check<()> {
        let reference = sub(value.original.original_ref());
        let operands: &[RowValue; 3] =
            (value.operands.as_slice().try_into()).map_err(|_| "ValueError: scalar call family")?;
        if self.bare {
            let [text, width, _] = operands;
            self.syn("scalar_call_open", &reference, "LEFT(")?;
            self.scalar(text, alias)?;
            self.syn("scalar_call_separator", &reference, ", ")?;
            self.scalar(width, alias)?;
            return self.syn("scalar_call_close", &reference, " * 0)");
        }
        let columns = ["`text`", "`width`"].into_iter().zip(operands);
        let columns: Vec<_> = columns.filter(|(_, operand)| pad_column(operand)).collect();
        let width = rows::realization_of(self.ast, &operands[1], self.family);
        let varies =
            self.parameterized && chain_of(&operands[1]).is_none() || self.varies(&operands[1]);
        let form: &[(usize, &str)] = match rows::proven_int_bounds(&width) {
            Some((_, 257..)) | None => &GUARDED_PAD,
            Some(_) if varies => &GUARDED_PAD,
            Some(_) => &PAD,
        };
        let between = "scalar_call_separator";
        let mut role = "scalar_call_open";
        if !columns.is_empty() {
            self.syn(role, &reference, "(SELECT ")?;
            role = between;
        }
        self.syn(role, &reference, "CASE WHEN CHAR_LENGTH(")?;
        for (index, (position, text)) in form.iter().enumerate() {
            let operand = &operands[*position];
            match (columns.iter()).find(|(_, column)| std::ptr::eq(*column, operand)) {
                Some((name, _)) => self.syn(between, &reference, &format!("`pad`.{name}"))?,
                None => self.scalar(operand, alias)?,
            }
            // The text of THEN, whose collation the other branch cannot change.
            self.collate(index == 2 && self.first_collated(value), &reference)?;
            let last = index + 1 == form.len() && columns.is_empty();
            let role = if last { "scalar_call_close" } else { between };
            self.syn(role, &reference, text)?;
        }
        for (index, (name, operand)) in columns.iter().enumerate() {
            let opening = if index == 0 { " FROM (SELECT " } else { ", " };
            self.syn(between, &reference, opening)?;
            self.scalar(operand, alias)?;
            self.syn(between, &reference, &format!(" AS {name}"))?;
        }
        if !columns.is_empty() {
            self.syn("scalar_call_close", &reference, ") AS `pad`)")?;
        }
        Ok(())
    }

    pub(super) fn scalar_call(
        &mut self,
        value: &Arc<SQLOperation>,
        alias: &str,
        start: i64,
        test: ZeroTest,
    ) -> Check<()> {
        let reference = sub(value.original.original_ref());
        let operands = &value.operands;
        let at = |i: usize| operands.get(i).ok_or("IndexError");
        let tag = value.realization.tag.as_str();
        let name = value
            .original
            .callee_name()
            .ok_or("AttributeError: callee")?;
        if self.duration(value, alias)? {
            self.span("scalar_call", &reference, start);
            return Ok(());
        }
        let spelling = call_spelling(self.family, name)?;
        let pg = self.pg();
        let family_error = "ValueError: scalar call family";
        let date = tag == "Date";
        let unit = if name == "date_trunc" {
            rows::_static_literal_value(self.ast, at(0)?)
        } else {
            None
        };
        // Each writing of an operand that holds a placeholder has its own, and its guard. In the bare form
        // of a guard NULL stands for it.
        let placed = !self.bare && operands.iter().any(rows::holds_placeholder);
        let read_before = self.guarded && !placed;
        let guarded_week = !read_before && !self.bare && rows::week_unit(&unit);
        let counted = rows::mysql_counted_unit(&unit).filter(|_| self.family == "mysql");
        match name {
            "now" => {
                let opening = match self.family {
                    "postgres" => "(statement_timestamp() AT TIME ZONE 'UTC'",
                    "mysql" => "UTC_TIMESTAMP(6",
                    _ => return Err(family_error),
                };
                if !operands.is_empty() {
                    return Err(family_error);
                }
                self.syn("scalar_call_open", &reference, opening)?;
                self.syn("scalar_call_close", &reference, ")")?;
            }
            "round" if self.family == "mysql" && tag == "Decimal" => {
                self.syn("scalar_call_open", &reference, "ROUND(")?;
                self.scalar(at(0)?, alias)?;
                match operands.len() {
                    1 => {}
                    2 => {
                        self.syn("scalar_call_separator", &reference, ", ")?;
                        self.scalar(at(1)?, alias)?;
                    }
                    _ => return Err("ValueError: scalar call arity"),
                }
                self.syn("scalar_call_close", &reference, ")")?;
            }
            "round" if self.family == "mysql" && tag == "Float" && operands.len() == 1 => {
                self.syn("scalar_call_open", &reference, "(CASE WHEN ABS(")?;
                self.scalar(at(0)?, alias)?;
                // No later copy holds the guards that the first one has.
                let outer = std::mem::replace(&mut self.repeating, true);
                let separators = [
                    " - TRUNCATE(",
                    ", 0)) >= 0.5 THEN TRUNCATE(",
                    ", 0) + CASE WHEN ",
                    " < 0 THEN -1.0 ELSE 1.0 END ELSE TRUNCATE(",
                ];
                for (separator, operand) in separators.into_iter().zip(&value.written()[1..]) {
                    self.syn("scalar_call_separator", &reference, separator)?;
                    self.scalar(operand, alias)?;
                }
                self.repeating = outer;
                self.syn("scalar_call_close", &reference, ", 0) END)")?;
            }
            "round" => {
                if !pg {
                    return Err(family_error);
                }
                match (operands.len(), tag) {
                    (2, _) => {
                        self.syn("scalar_call_open", &reference, "round(")?;
                        self.scalar(at(0)?, alias)?;
                        self.syn("scalar_call_separator", &reference, ", CAST(")?;
                        self.scalar(at(1)?, alias)?;
                        self.syn("scalar_call_close", &reference, " AS pg_catalog.int4))")?;
                    }
                    (1, "Decimal") => {
                        self.syn("scalar_call_open", &reference, "round(")?;
                        self.scalar(at(0)?, alias)?;
                        self.syn("scalar_call_close", &reference, ")")?;
                    }
                    (1, "Float") => {
                        let parts = [
                            ("scalar_call_open", "(CASE WHEN abs(("),
                            ("scalar_call_separator", ") - trunc("),
                            ("scalar_call_separator", ") ) >= 0.5 THEN trunc("),
                            ("scalar_call_separator", " ) + (CASE WHEN "),
                            (
                                "scalar_call_separator",
                                " < 0 THEN -1.0 ELSE 1.0 END) ELSE trunc(",
                            ),
                        ];
                        for ((role, text), operand) in parts.into_iter().zip(value.written()) {
                            self.syn(role, &reference, text)?;
                            self.scalar(operand, alias)?;
                        }
                        self.syn("scalar_call_close", &reference, " ) END)")?;
                    }
                    _ => return Err("ValueError: scalar call arity"),
                }
            }
            "lpad" if self.family == "mysql" => self.mysql_pad(value, alias)?,
            _ if let Some(unit) = counted => {
                if operands.len() != 2 {
                    return Err(family_error);
                }
                let epoch = if date {
                    "DATE '0001-01-01'"
                } else {
                    "TIMESTAMP '0001-01-01 00:00:00.000000'"
                };
                self.syn("scalar_call_open", &reference, "CASE ")?;
                self.scalar(at(0)?, alias)?;
                let opening = format!(
                    " WHEN '{}' THEN DATE_ADD({epoch}, INTERVAL ",
                    unit.to_lowercase()
                );
                self.syn("scalar_call_separator", &reference, &opening)?;
                let (mut count, mut closing) = (
                    format!("TIMESTAMPDIFF({unit}, DATE '0001-01-01', "),
                    format!(") {unit}) END"),
                );
                if guarded_week {
                    self.syn("scalar_call_separator", &reference, "CASE WHEN DATE(")?;
                    self.scalar(at(1)?, alias)?;
                    let failure = mysql_raise(if date {
                        MYSQL_DATE_OUT_OF_RANGE
                    } else {
                        MYSQL_TIMESTAMP_OUT_OF_RANGE
                    });
                    let guard = format!(") < DATE '1000-01-06' THEN {failure} ELSE ");
                    count.insert_str(0, &guard);
                    closing.insert_str(1, " END");
                }
                self.syn("scalar_call_separator", &reference, &count)?;
                let guarded = self.guarded;
                self.guarded |= guarded_week;
                self.scalar(value.repeats.first().map_or_else(|| at(1), Ok)?, alias)?;
                self.guarded = guarded;
                self.syn("scalar_call_close", &reference, &closing)?;
            }
            _ if guarded_week || matches!(name, "lpad" | "add_months" | "months_between") => {
                let fail = match (self.family, date) {
                    ("postgres", true) => format!("CAST('{DATE_OUT_OF_RANGE}' || substr(CAST("),
                    ("postgres", false) => {
                        format!("CAST('{TIMESTAMP_OUT_OF_RANGE}' || substr(CAST(")
                    }
                    _ => mysql_raise(MYSQL_TIMESTAMP_OUT_OF_RANGE),
                };
                let late = format!(
                    ", 0) AS pg_catalog.int4)) AND TIMESTAMP '9999-12-31 23:59:59.499999' THEN {fail}"
                );
                let bounded =
                    format!(", TIMESTAMP '9999-12-31 23:59:59.499999') THEN {fail} ELSE ");
                let (noon, above, below) = (
                    "TIMESTAMP '9000-01-01 12:00:00'",
                    "TIMESTAMP '18000-01-01'",
                    "TIMESTAMP '8999-12-31'",
                );
                let shifted = format!(
                    " AS pg_catalog.int4) END), {noon}), {above}), {below}), {above}), {below}), CAST((SELECT '{DATE_OUT_OF_RANGE}') || '' AS timestamp)), {noon}) AS date) - 2921940)"
                );
                let last = "DATE_SUB(DATE '9999-12-31', INTERVAL LEAST(GREATEST(";
                let before = "DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST(";
                let days = [
                    format!("DATE_ADD(DATE_SUB({before}"),
                    format!(", 0), -108000) MONTH), INTERVAL {MYSQL_DATE_RAISE}({before}"),
                    format!(", 0), -108000) MONTH), DATE_ADD({last}"),
                    format!(", 0), 108000) MONTH), INTERVAL {MYSQL_DATE_RAISE}("),
                    format!(", {last}"),
                ];
                let early = format!(
                    " < {} '1000-01-06' THEN {fail}",
                    if date { "DATE" } else { "TIMESTAMP" }
                );
                // A width that may leave int4 is read behind its own range.
                let wide = name == "lpad"
                    && pg
                    && ((placed || self.parameterized) && chain_of(at(1)?).is_none()
                        || self.varies(at(1)?)
                        || rows::proven_int_bounds(&rows::realization_of(
                            self.ast,
                            at(1)?,
                            self.family,
                        ))
                        .is_none_or(|(low, high)| low < -2_147_483_648 || high > 2_147_483_647));
                let failed = format!(" THEN CAST('{LPAD_RESULT_LIMIT}' || left(");
                // Each operand's position and the text after it.
                let (open, rest): (&str, &[(usize, &str)]) = match (name, self.family) {
                    ("lpad", "postgres") if wide && read_before => (
                        "(CASE WHEN length(",
                        &[
                            (0, ") >= "),
                            (1, " THEN "),
                            (0, " ELSE lpad("),
                            (0, ", CASE WHEN "),
                            (1, " BETWEEN 0 AND 268435454 THEN CAST("),
                            (1, " AS pg_catalog.int4) END, "),
                            (2, ") END)"),
                        ],
                    ),
                    ("lpad", "postgres") if wide => (
                        "(CASE WHEN length(",
                        &[
                            (0, ") >= "),
                            (1, " THEN "),
                            (0, " ELSE lpad("),
                            (0, ", CASE WHEN "),
                            (1, " BETWEEN 0 AND 268435454 THEN CAST("),
                            (1, " AS pg_catalog.int4) WHEN length("),
                            (0, ") < "),
                            (1, &failed),
                            (0, ", CAST("),
                            (1, " * 0 AS pg_catalog.int4)) AS pg_catalog.int4) END, "),
                            (2, ") END)"),
                        ],
                    ),
                    ("lpad", "postgres") => (
                        "(CASE WHEN length(",
                        &[
                            (0, ") >= "),
                            (1, " THEN "),
                            (0, " ELSE lpad("),
                            (0, ", CAST("),
                            (1, " AS pg_catalog.int4), "),
                            (2, ") END)"),
                        ],
                    ),
                    ("date_trunc", _) if date => (
                        "(CASE WHEN ",
                        &[
                            (1, &early),
                            (
                                1,
                                " AS pg_catalog.text), 1, 0) AS date) ELSE CAST(date_trunc(",
                            ),
                            (0, ", CAST("),
                            (1, " AS timestamp)) AS date) END)"),
                        ],
                    ),
                    ("date_trunc", _) => (
                        "(CASE WHEN ",
                        &[
                            (1, &early),
                            (
                                1,
                                " AS pg_catalog.text), 1, 0) AS timestamp) ELSE date_trunc(",
                            ),
                            (0, ", "),
                            (1, ") END)"),
                        ],
                    ),
                    ("months_between", "postgres") => (
                        "CAST(12 * (date_part('year', ",
                        &[
                            (1, ") - date_part('year', "),
                            (0, ")) + date_part('month', "),
                            (1, ") - date_part('month', "),
                            (0, ") - CASE WHEN "),
                            (0, " + make_interval(years => CAST(date_part('year', "),
                            (1, ") - date_part('year', "),
                            (
                                0,
                                ") AS pg_catalog.int4), months => CAST(date_part('month', ",
                            ),
                            (1, ") - date_part('month', "),
                            (0, ") AS pg_catalog.int4)) > "),
                            (1, " THEN 1 ELSE 0 END AS pg_catalog.int8)"),
                        ],
                    ),
                    ("months_between", "mysql") => (
                        "CAST(TIMESTAMPDIFF(MONTH, DATE '0001-01-01', ",
                        &[
                            (1, ") - TIMESTAMPDIFF(MONTH, DATE '0001-01-01', "),
                            (0, ") - (DATE_ADD("),
                            (0, ", INTERVAL TIMESTAMPDIFF(MONTH, DATE '0001-01-01', "),
                            (1, ") - TIMESTAMPDIFF(MONTH, DATE '0001-01-01', "),
                            (0, ") MONTH) > "),
                            (1, ") AS SIGNED)"),
                        ],
                    ),
                    ("add_months", "postgres") if read_before && !date => (
                        "(",
                        &[
                            (0, " + make_interval(months => CAST("),
                            (1, " % 108000 AS pg_catalog.int4)))"),
                        ],
                    ),
                    ("add_months", "postgres") if !date => (
                        "(",
                        &[
                            (0, " + make_interval(months => CASE WHEN "),
                            (1, " NOT BETWEEN -107999 AND 107999 OR "),
                            (0, " + make_interval(months => CAST(GREATEST("),
                            (
                                1,
                                ", 0) AS pg_catalog.int4)) NOT BETWEEN TIMESTAMP '1000-01-01' - make_interval(months => CAST(LEAST(",
                            ),
                            (1, &late),
                            (0, " AS pg_catalog.text) || CAST("),
                            (
                                1,
                                " AS pg_catalog.text), 1, 0) AS pg_catalog.int4) ELSE CAST(",
                            ),
                            (1, " AS pg_catalog.int4) END))"),
                        ],
                    ),
                    ("add_months", "postgres") => (
                        "(CAST(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE(",
                        &[
                            (0, " + make_interval(years => 8000, months => CASE WHEN "),
                            (1, " NOT BETWEEN -108000 AND 108000 THEN 1200000 ELSE CAST("),
                            (1, &shifted),
                        ],
                    ),
                    ("add_months", "mysql") if self.bare => {
                        ("DATE_ADD(", &[(0, ", INTERVAL "), (1, " * 0 MONTH)")])
                    }
                    ("add_months", "mysql") if read_before => {
                        ("DATE_ADD(", &[(0, ", INTERVAL "), (1, " MONTH)")])
                    }
                    ("add_months", "mysql") if !date => (
                        "DATE_ADD(",
                        &[
                            (0, ", INTERVAL CASE WHEN "),
                            (1, " NOT BETWEEN TIMESTAMPDIFF(MONTH, "),
                            (
                                0,
                                ", TIMESTAMP '1000-01-01 00:00:00') AND TIMESTAMPDIFF(MONTH, ",
                            ),
                            (0, &bounded),
                            (1, " END MONTH)"),
                        ],
                    ),
                    ("add_months", "mysql") => (
                        &days[0],
                        &[
                            (1, &days[1]),
                            (1, &days[2]),
                            (1, &days[3]),
                            (0, &days[4]),
                            (
                                1,
                                ", 0), 108000) MONTH)) + 6) - 9223372036854775807 DAY)) + 7) - 9223372036854775807 - 1 DAY), INTERVAL ",
                            ),
                            (1, " MONTH)"),
                        ],
                    ),
                    _ => return Err(family_error),
                };
                if Some(operands.len()) != rest.iter().map(|(position, _)| position + 1).max() {
                    return Err(family_error);
                }
                let written = value.written();
                self.syn("scalar_call_open", &reference, open)?;
                for (index, (position, text)) in rest.iter().enumerate() {
                    let guarded = self.guarded;
                    self.guarded |= rest[..index].iter().any(|(read, _)| read == position);
                    let operand = match placed {
                        true => *written.get(index).ok_or(family_error)?,
                        false => at(*position)?,
                    };
                    self.scalar(operand, alias)?;
                    self.guarded = guarded;
                    let role = if index + 1 == rest.len() {
                        "scalar_call_close"
                    } else {
                        "scalar_call_separator"
                    };
                    self.syn(role, &reference, text)?;
                }
            }
            "date_trunc" if self.family == "mysql" && operands.len() == 2 => {
                let literal = rows::_static_literal_value(self.ast, at(0)?);
                let (unit, format) = rows::mysql_truncation_format(&literal).ok_or(family_error)?;
                let target = if tag == "Date" { "DATE" } else { "DATETIME(6)" };
                self.syn("scalar_call_open", &reference, "CASE ")?;
                self.scalar(at(0)?, alias)?;
                self.syn(
                    "scalar_call_separator",
                    &reference,
                    &format!(" WHEN '{unit}' THEN CAST(DATE_FORMAT("),
                )?;
                self.scalar(at(1)?, alias)?;
                self.syn(
                    "scalar_call_close",
                    &reference,
                    &format!(", '{format}') AS {target}) END"),
                )?;
            }
            "date_trunc" => {
                if !pg || operands.len() != 2 {
                    return Err(family_error);
                }
                let opening = if date {
                    "CAST(date_trunc("
                } else {
                    "date_trunc("
                };
                self.syn("scalar_call_open", &reference, opening)?;
                self.scalar(at(0)?, alias)?;
                let between = if date { ", CAST(" } else { ", " };
                self.syn("scalar_call_separator", &reference, between)?;
                self.scalar(at(1)?, alias)?;
                let close = if date { " AS timestamp))" } else { ")" };
                self.syn("scalar_call_close", &reference, close)?;
                if date {
                    self.syn("scalar_call_close", &reference, " AS date)")?;
                }
            }
            "substr" => {
                let opening = if pg { "substring(" } else { "SUBSTRING(" };
                self.syn("scalar_call_open", &reference, opening)?;
                self.scalar(at(0)?, alias)?;
                for (position, separator) in [(1, " FROM "), (2, " FOR ")] {
                    let separator = if pg { separator } else { ", " };
                    self.syn("scalar_call_separator", &reference, separator)?;
                    if pg {
                        self.syn("scalar_call_index_cast_open", &reference, "CAST(")?;
                    }
                    self.scalar(at(position)?, alias)?;
                    if pg {
                        self.syn(
                            "scalar_call_index_cast_close",
                            &reference,
                            " AS pg_catalog.int4)",
                        )?;
                    }
                }
                self.syn("scalar_call_close", &reference, ")")?;
            }
            "len" => {
                let spelling = spelling.expect("assert spelling is not None");
                self.syn("scalar_call_open", &reference, &format!("CAST({spelling}("))?;
                self.scalar(at(0)?, alias)?;
                let cast = if pg { "pg_catalog.int8" } else { "SIGNED" };
                self.syn("scalar_call_close", &reference, &format!(") AS {cast})"))?;
            }
            "date_of" => {
                let (open, close) = if pg {
                    ("CAST(", " AS date)")
                } else {
                    ("DATE(", ")")
                };
                self.syn("scalar_call_open", &reference, open)?;
                self.scalar(at(0)?, alias)?;
                self.syn("scalar_call_close", &reference, close)?;
            }
            "same_value" => {
                if operands.len() != 2 {
                    return Err("ValueError: scalar call arity");
                }
                // An equality of COALESCE and one of the NULL tests, over a value of each type.
                let zero = |operand: &RowValue| {
                    let tag = &rows::realization_of(self.ast, operand, self.family).tag;
                    match tag.as_str() {
                        "Int" | "Float" | "Decimal" | "Duration" => Some("0"),
                        "Bool" => Some("FALSE"),
                        "Text" | "Bytes" => Some("''"),
                        "Date" | "Timestamp" | "Instant" => Some("'1970-01-01'"),
                        "UUID" => Some("'00000000-0000-0000-0000-000000000000'"),
                        _ => None,
                    }
                };
                let collates = self.collated_operands(true, false, operands);
                let keyed = (self.keyed.iter()).any(|key| Arc::ptr_eq(key, value));
                let between = "scalar_call_separator";
                let zeroed = self.zeroed(value);
                let casts = self.equality_operands(value)?;
                let side = |r: &mut Self, position: usize| {
                    r.equality_side(casts[position], &reference, |r| {
                        r.operand(value, position, alias)
                    })
                };
                match (zero(at(0)?), zero(at(1)?)) {
                    (Some(left), Some(right)) if keyed => {
                        self.syn("scalar_call_open", &reference, "((")?;
                        side(self, 0)?;
                        self.syn(between, &reference, " IS NULL) = (")?;
                        side(self, 1)?;
                        self.syn(between, &reference, " IS NULL) AND COALESCE(")?;
                        side(self, 0)?;
                        self.collate(collates[0], &reference)?;
                        self.syn(between, &reference, &format!(", {left}) = COALESCE("))?;
                        side(self, 1)?;
                        self.collate(collates[1], &reference)?;
                        self.syn("scalar_call_close", &reference, &format!(", {right}))"))?;
                    }
                    _ if test != ZeroTest::Plain => {
                        self.syn("scalar_call_open", &reference, "(")?;
                        self.float_equality(test, "same_value", between, &reference, |r, side| {
                            r.operand(value, side, alias)
                        })?;
                        self.syn("scalar_call_close", &reference, ")")?;
                    }
                    // The equality of the two columns stands beside it.
                    _ if self.looked.equates(value) => {
                        let turned = usize::from(self.looked.test(value) == Form::Turned);
                        self.syn("scalar_call_open", &reference, "(")?;
                        side(self, turned)?;
                        self.syn(between, &reference, " = ")?;
                        side(self, 1 - turned)?;
                        self.syn("scalar_call_close", &reference, ")")?;
                    }
                    // An index lookup by one column would stand for an equality of the two.
                    _ if !zeroed && beside_equality(self.ast, &self.equated, operands) => {
                        self.syn("scalar_call_open", &reference, "(COALESCE(")?;
                        side(self, 0)?;
                        self.collate(collates[0], &reference)?;
                        self.syn(between, &reference, ") <=> ")?;
                        side(self, 1)?;
                        self.collate(collates[1], &reference)?;
                        self.syn(between, &reference, " AND ")?;
                        side(self, 0)?;
                        self.collate(collates[0], &reference)?;
                        self.syn(between, &reference, " <=> COALESCE(")?;
                        side(self, 1)?;
                        self.collate(collates[1], &reference)?;
                        self.syn("scalar_call_close", &reference, "))")?;
                    }
                    _ => {
                        self.syn("scalar_call_open", &reference, "(")?;
                        side(self, 0)?;
                        self.collate(collates[0], &reference)?;
                        let operator = if pg {
                            " IS NOT DISTINCT FROM "
                        } else {
                            " <=> "
                        };
                        self.zero(zeroed, &reference)?;
                        self.syn(between, &reference, operator)?;
                        side(self, 1)?;
                        self.collate(collates[1], &reference)?;
                        self.zero(zeroed, &reference)?;
                        self.syn("scalar_call_close", &reference, ")")?;
                    }
                }
            }
            "matches" => {
                if operands.len() != 2 {
                    return Err("ValueError: scalar call arity");
                }
                self.syn(
                    "scalar_call_open",
                    &reference,
                    if pg { "(" } else { "REGEXP_LIKE(" },
                )?;
                let collates = self.collated_operands(false, true, operands);
                self.scalar(at(0)?, alias)?;
                self.collate(collates[0], &reference)?;
                self.syn(
                    "scalar_call_separator",
                    &reference,
                    if pg { " ~ " } else { ", " },
                )?;
                self.scalar(at(1)?, alias)?;
                self.collate(collates[1], &reference)?;
                self.syn(
                    "scalar_call_close",
                    &reference,
                    if pg { ")" } else { ", 'c')" },
                )?;
            }
            "contains" | "starts_with" | "ends_with" => {
                if operands.len() != 2 {
                    return Err("ValueError: scalar call arity");
                }
                let collates = self.collated_operands(true, false, operands);
                if name == "contains" {
                    let opening = if pg { "(strpos(" } else { "(INSTR(" };
                    self.syn("scalar_call_open", &reference, opening)?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates[0] || self.first_collated(value), &reference)?;
                    self.syn("scalar_call_separator", &reference, ", ")?;
                    self.scalar(at(1)?, alias)?;
                    self.collate(collates[1], &reference)?;
                    self.syn("scalar_call_close", &reference, ") > 0)")?;
                } else {
                    let written = value.written();
                    let function = match (name, pg) {
                        ("starts_with", true) => "left",
                        ("starts_with", false) => "LEFT",
                        (_, true) => "right",
                        (_, false) => "RIGHT",
                    };
                    self.syn("scalar_call_open", &reference, &format!("({function}("))?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates[0], &reference)?;
                    self.syn("scalar_call_separator", &reference, ", ")?;
                    let length = if pg { "length(" } else { "CHAR_LENGTH(" };
                    self.syn("scalar_call_nested_open", &reference, length)?;
                    self.scalar(written[1], alias)?;
                    self.syn("scalar_call_nested_close", &reference, ")")?;
                    self.syn("scalar_call_operator", &reference, " ) = ")?;
                    self.scalar(written[2], alias)?;
                    self.collate(collates[1], &reference)?;
                    self.syn("scalar_call_close", &reference, ")")?;
                }
            }
            _ if let Some((open, close)) = part_spelling(name, pg) => {
                self.syn("scalar_call_open", &reference, open)?;
                self.scalar(at(0)?, alias)?;
                self.syn("scalar_call_close", &reference, close)?;
            }
            "lower" | "upper"
                if self.family == "mysql"
                    && operands.len() == 1
                    && rows::mysql_case(self.ast, name, at(0)?) != rows::MysqlCase::Bare =>
            {
                let function = if name == "lower" { "LOWER" } else { "UPPER" };
                let letters = rows::mysql_longer_letters(name);
                let hex = |letter: char| {
                    let bytes = letter.to_string().into_bytes();
                    bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
                };
                let replace = format!("{function}({}", "REPLACE(".repeat(letters.len()));
                let pairs = letters
                    .iter()
                    .map(|(from, to)| {
                        format!(", _utf8mb4 X'{}', _utf8mb4 X'{}')", hex(*from), hex(*to))
                    })
                    .collect::<String>();
                let copy_end = " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin)";
                let collates = self.first_collated(value);
                if rows::mysql_case(self.ast, name, at(0)?) == rows::MysqlCase::Copied {
                    self.syn("scalar_call_open", &reference, &format!("{function}(CAST("))?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates, &reference)?;
                    self.syn("scalar_call_close", &reference, copy_end)?;
                } else if name == "upper"
                    && !rows::mysql_reads_slot(at(0)?)
                    && rows::repeatable_scalar_operands(self.ast, operands)
                {
                    let [open, then, other, close] = if self.guards.outer {
                        ["IF(", ", ", ", ", ")"]
                    } else {
                        ["CASE WHEN ", " THEN ", " ELSE ", " END"]
                    };
                    let open = format!("{open}CHAR_LENGTH(UPPER(");
                    self.syn("scalar_call_open", &reference, &open)?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates, &reference)?;
                    self.syn("scalar_call_separator", &reference, ")) < CHAR_LENGTH(")?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates, &reference)?;
                    self.syn(
                        "scalar_call_separator",
                        &reference,
                        &format!("){then}{replace}"),
                    )?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates, &reference)?;
                    self.syn(
                        "scalar_call_separator",
                        &reference,
                        &format!("{pairs}){other}UPPER(CAST("),
                    )?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates, &reference)?;
                    self.syn(
                        "scalar_call_close",
                        &reference,
                        &format!("{copy_end}{close}"),
                    )?;
                } else {
                    self.syn("scalar_call_open", &reference, &replace)?;
                    self.scalar(at(0)?, alias)?;
                    self.collate(collates, &reference)?;
                    self.syn("scalar_call_close", &reference, &format!("{pairs})"))?;
                }
            }
            _ => {
                let Some(spelling) = spelling.filter(|_| !operands.is_empty()) else {
                    return Err("ValueError: scalar call spelling");
                };
                // MySQL types CONCAT by its operands' storage, and a REPLACE that adds characters
                // too short; the cast gives the width that they reach.
                let characters = |operand: &RowValue| {
                    let realization = rows::realization_of(self.ast, operand, self.family);
                    (realization.domain.get("max_characters")).and_then(rows::int_wide)
                };
                let more = |operand: &RowValue, than: i128| {
                    characters(operand) > Some(than) || self.varies(operand)
                };
                let cast = name == "concat"
                    || name == "replace"
                        && (operands.iter().any(rows::reads_placeholder)
                            || more(at(0)?, 0) && more(at(2)?, 1));
                let (opening, closing) = if cast && self.family == "mysql" {
                    let vary = operands.iter().any(|operand| self.varies(operand));
                    let Some(width) = rows::mysql_cast_width(value, vary) else {
                        return Err("ValueError: text width");
                    };
                    (
                        format!("CAST({spelling}("),
                        format!(
                            ") AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
                        ),
                    )
                } else if name == "nullif" && self.family == "mysql" && tag == "Date" {
                    (
                        "CAST(CAST(NULLIF(".to_owned(),
                        ") AS CHAR) AS DATE)".to_owned(),
                    )
                } else if name == "nullif"
                    && self.family == "mysql"
                    && matches!(tag, "Timestamp" | "Instant")
                {
                    // MySQL types this NULLIF as VARCHAR; the cast of its
                    // text is the DATETIME(6) the realization claims.
                    (
                        "CAST(CAST(NULLIF(".to_owned(),
                        ") AS CHAR) AS DATETIME(6))".to_owned(),
                    )
                } else if matches!(name, "lower" | "upper")
                    && let Some(own) = self.letters_collation(at(0)?)
                {
                    let own = own.replace('"', "\"\"");
                    (
                        format!("({name}("),
                        format!(" COLLATE pg_catalog.\"{own}\") COLLATE \"C\")"),
                    )
                } else {
                    let close = self.of_zero(name == "abs" && tag == "Int");
                    (format!("{spelling}("), close.to_owned())
                };
                self.syn("scalar_call_open", &reference, &opening)?;
                let separator = if spelling.is_empty() { " || " } else { ", " };
                let mut collates = self.collated_operands(name == "nullif", false, operands);
                collates[0] |= (matches!(name, "nullif" | "lower" | "upper")
                    || name == "replace" && !cast)
                    && self.first_collated(value);
                for (position, collates) in collates.into_iter().enumerate() {
                    if position > 0 {
                        self.syn("scalar_call_separator", &reference, separator)?;
                    }
                    self.operand(value, position, alias)?;
                    let given = name == "coalesce" || name == "nullif" && position == 0;
                    let alone = given && self.collated_alone(value, at(position)?);
                    self.collate(collates || alone, &reference)?;
                }
                self.syn("scalar_call_close", &reference, &closing)?;
            }
        }
        self.span("scalar_call", &reference, start);
        Ok(())
    }
}
