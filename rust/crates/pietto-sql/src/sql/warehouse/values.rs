//! The checker has already expanded literal walks. Preserve the rows, including
//! repeated paths, NULL vertices and the optional depth, on all four targets.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::{Dialect, Expr, Input, Kind, Result, Select, check_size};
use crate::sql::grouping_sets::AND_THE_ROWS_OF;
use std::fmt::Write;

impl Dialect {
    pub(super) fn integer_type(self) -> &'static str {
        match self {
            Self::Snowflake => "NUMBER(19,0)",
            Self::BigQuery => "INT64",
            Self::Redshift | Self::Trino => "BIGINT",
        }
    }
}

impl Select {
    pub fn integers(names: Vec<String>, rows: Vec<Vec<Option<i64>>>) -> Result<Self> {
        if names.is_empty()
            || names.len() > 1024
            || rows.len() > 1000
            || rows.iter().any(|row| row.len() != names.len())
        {
            return Err("Expected up to 1,000 integer rows of the declared width.");
        }
        let columns = names
            .iter()
            .map(|name| (name.clone(), Expr::column(Kind::Int, 0, name)))
            .collect();
        Ok(Self {
            from: Input::Integers(names, rows),
            joins: Vec::new(),
            filter: None,
            group: Vec::new(),
            having: None,
            columns,
            distinct: false,
            order: Vec::new(),
            limit: None,
        })
    }
}

pub(super) fn render(d: Dialect, names: &[String], rows: &[Vec<Option<i64>>]) -> Result<String> {
    let mut sql = String::from("(");
    let ty = d.integer_type();
    // Trino plans a stage for each SELECT of a union and by default takes 150. There the rows after
    // the first, which names the columns, are one VALUES list.
    let list = d == Dialect::Trino;
    for i in 0..rows.len().max(1) {
        if i == 1 || i > 1 && !list {
            sql.push_str(AND_THE_ROWS_OF);
        }
        sql.push_str(match i {
            1 if list => "VALUES (",
            2.. if list => ",\n(",
            _ => "SELECT ",
        });
        for (j, name) in names.iter().enumerate() {
            if j != 0 {
                sql.push_str(", ");
            }
            // Even the all-NULL case and the most negative Int have one
            // explicit type. Avoid parsing an out-of-range unsigned magnitude.
            sql.push_str("CAST(");
            if let Some(row) = rows.get(i)
                && let Some(n) = row.get(j).ok_or("Missing integer cell.")?
            {
                write!(sql, "'{n}'").map_err(|_| "Invalid integer.")?;
            } else {
                sql.push_str("NULL");
            }
            sql.push_str(" AS ");
            sql.push_str(ty);
            sql.push(')');
            if i == 0 {
                sql.push_str(" AS ");
                sql.push_str(&d.identifier(name, false)?);
            }
            check_size(sql.len())?;
        }
        if list && i > 0 {
            sql.push(')');
        }
    }
    if rows.is_empty() {
        // BigQuery takes no WHERE without a FROM.
        sql.push_str(" LIMIT 0");
    }
    sql.push(')');
    Ok(sql)
}
