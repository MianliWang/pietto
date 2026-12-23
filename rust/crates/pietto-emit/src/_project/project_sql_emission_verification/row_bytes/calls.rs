//! Re-read of function calls.

use super::*;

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

impl RowBytes<'_> {
    pub(super) fn scalar_call(
        &mut self,
        value: &Arc<SQLOperation>,
        alias: &str,
        start: i64,
    ) -> Check<()> {
        let reference = sub(value.original.original_ref());
        let operands = &value.operands;
        let at = |i: usize| operands.get(i).ok_or("IndexError");
        let tag = value.realization.tag.as_str();
        let name = value
            .original
            .callee_name()
            .ok_or("AttributeError: callee")?;
        let spelling = call_spelling(self.family, name)?;
        let pg = self.pg();
        let family_error = "ValueError: scalar call family";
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
                let (p, s) = rows::_decimal_parameters(self.family, &value.realization)
                    .ok_or("ValueError: Decimal round")?;
                self.syn("scalar_call_open", &reference, "CAST(ROUND(")?;
                self.scalar(at(0)?, alias)?;
                match operands.len() {
                    1 => {}
                    2 => {
                        self.syn("scalar_call_separator", &reference, ", ")?;
                        self.scalar(at(1)?, alias)?;
                    }
                    _ => return Err("ValueError: scalar call arity"),
                }
                self.syn(
                    "scalar_call_close",
                    &reference,
                    &format!(") AS DECIMAL({p},{s}))"),
                )?;
            }
            "round" if self.family == "mysql" && tag == "Float" && operands.len() == 1 => {
                self.syn("scalar_call_open", &reference, "(CASE WHEN ABS(")?;
                self.scalar(at(0)?, alias)?;
                for separator in [
                    " - TRUNCATE(",
                    ", 0)) >= 0.5 THEN TRUNCATE(",
                    ", 0) + CASE WHEN ",
                    " < 0 THEN -1.0 ELSE 1.0 END ELSE TRUNCATE(",
                ] {
                    self.syn("scalar_call_separator", &reference, separator)?;
                    self.scalar(at(0)?, alias)?;
                }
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
                        for (role, text) in [
                            ("scalar_call_open", "(CASE WHEN abs(("),
                            ("scalar_call_separator", ") - trunc("),
                            ("scalar_call_separator", ") ) >= 0.5 THEN trunc("),
                            ("scalar_call_separator", " ) + (CASE WHEN "),
                            (
                                "scalar_call_separator",
                                " < 0 THEN -1.0 ELSE 1.0 END) ELSE trunc(",
                            ),
                        ] {
                            self.syn(role, &reference, text)?;
                            self.scalar(at(0)?, alias)?;
                        }
                        self.syn("scalar_call_close", &reference, " ) END)")?;
                    }
                    _ => return Err("ValueError: scalar call arity"),
                }
            }
            "lpad" | "add_months" => {
                let (mut texts, positions): (&[&str], &[usize]) = if name == "lpad" {
                    (
                        &[
                            "(CASE WHEN length(",
                            ") >= ",
                            " THEN ",
                            " ELSE lpad(",
                            ", CAST(",
                            " AS pg_catalog.int4), ",
                            ") END)",
                        ],
                        &[0, 1, 0, 0, 1, 2],
                    )
                } else {
                    (
                        &[
                            "CAST((",
                            " + make_interval(months => CAST(",
                            " AS pg_catalog.int4))) AS date)",
                        ],
                        &[0, 1],
                    )
                };
                if self.family == "mysql" && name == "lpad" {
                    texts = &[
                        "CASE WHEN CHAR_LENGTH(",
                        ") >= ",
                        " THEN ",
                        " ELSE LPAD(",
                        ", ",
                        ", ",
                        ") END",
                    ];
                } else if self.family == "mysql" && name == "add_months" {
                    texts = &["DATE_ADD(", ", INTERVAL ", " MONTH)"];
                } else if !pg {
                    return Err(family_error);
                }
                if Some(operands.len()) != positions.iter().max().map(|max| max + 1) {
                    return Err(family_error);
                }
                for (index, text) in texts.iter().enumerate() {
                    let role = if index == 0 {
                        "scalar_call_open"
                    } else if index == positions.len() {
                        "scalar_call_close"
                    } else {
                        "scalar_call_separator"
                    };
                    self.syn(role, &reference, text)?;
                    if index < positions.len() {
                        self.scalar(at(positions[index])?, alias)?;
                    }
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
                let date = tag == "Date";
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
                self.syn("scalar_call_open", &reference, "(")?;
                self.scalar(at(0)?, alias)?;
                let operator = if pg {
                    " IS NOT DISTINCT FROM "
                } else {
                    " <=> "
                };
                self.syn("scalar_call_separator", &reference, operator)?;
                self.scalar(at(1)?, alias)?;
                self.syn("scalar_call_close", &reference, ")")?;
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
                self.scalar(at(0)?, alias)?;
                self.syn(
                    "scalar_call_separator",
                    &reference,
                    if pg { " ~ " } else { ", " },
                )?;
                self.scalar(at(1)?, alias)?;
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
                if name == "contains" {
                    let opening = if pg { "(strpos(" } else { "(INSTR(" };
                    self.syn("scalar_call_open", &reference, opening)?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("scalar_call_separator", &reference, ", ")?;
                    self.scalar(at(1)?, alias)?;
                    self.syn("scalar_call_close", &reference, ") > 0)")?;
                } else {
                    let function = match (name, pg) {
                        ("starts_with", true) => "left",
                        ("starts_with", false) => "LEFT",
                        (_, true) => "right",
                        (_, false) => "RIGHT",
                    };
                    self.syn("scalar_call_open", &reference, &format!("({function}("))?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("scalar_call_separator", &reference, ", ")?;
                    let length = if pg { "length(" } else { "CHAR_LENGTH(" };
                    self.syn("scalar_call_nested_open", &reference, length)?;
                    self.scalar(at(1)?, alias)?;
                    self.syn("scalar_call_nested_close", &reference, ")")?;
                    self.syn("scalar_call_operator", &reference, " ) = ")?;
                    self.scalar(at(1)?, alias)?;
                    self.syn("scalar_call_close", &reference, ")")?;
                }
            }
            "sign" | "year" | "month" | "day" | "hour" | "minute" => {
                if pg && name != "sign" {
                    let open = format!("CAST(EXTRACT({} FROM ", name.to_uppercase());
                    self.syn("scalar_call_open", &reference, &open)?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("scalar_call_close", &reference, ") AS pg_catalog.int8)")?;
                } else {
                    let function = if pg {
                        name.to_owned()
                    } else {
                        name.to_uppercase()
                    };
                    let cast = if pg { "pg_catalog.int8" } else { "SIGNED" };
                    self.syn("scalar_call_open", &reference, &format!("CAST({function}("))?;
                    self.scalar(at(0)?, alias)?;
                    self.syn("scalar_call_close", &reference, &format!(") AS {cast})"))?;
                }
            }
            _ => {
                let Some(spelling) = spelling.filter(|_| !operands.is_empty()) else {
                    return Err("ValueError: scalar call spelling");
                };
                let (opening, closing) = if name == "concat" && self.family == "mysql" {
                    // CONCAT metadata depends on storage widths and literal bytes.
                    let Some(width) = value
                        .realization
                        .domain
                        .get("max_characters")
                        .and_then(rows::int_wide)
                        .filter(|w| (0..=16383).contains(w))
                    else {
                        return Err("ValueError: concat width");
                    };
                    (
                        "CAST(CONCAT(".to_owned(),
                        format!(
                            ") AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
                        ),
                    )
                } else if name == "nullif" && self.family == "mysql" && tag == "Timestamp" {
                    // MySQL types this NULLIF as VARCHAR; the cast of its
                    // text is the DATETIME(6) the realization claims.
                    (
                        "CAST(CAST(NULLIF(".to_owned(),
                        ") AS CHAR) AS DATETIME(6))".to_owned(),
                    )
                } else {
                    (format!("{spelling}("), ")".to_owned())
                };
                self.syn("scalar_call_open", &reference, &opening)?;
                let separator = if spelling.is_empty() { " || " } else { ", " };
                for position in 0..operands.len() {
                    if position > 0 {
                        self.syn("scalar_call_separator", &reference, separator)?;
                    }
                    self.operand(value, position, alias)?;
                }
                self.syn("scalar_call_close", &reference, &closing)?;
            }
        }
        self.span("scalar_call", &reference, start);
        Ok(())
    }
}
