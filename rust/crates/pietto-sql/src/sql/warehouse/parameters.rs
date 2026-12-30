//! Project header reads become positional arguments in emitted SQL order.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::{Dialect, Expr, Kind, Result, Term, check_size};
use std::fmt::Write;
use std::ops::Range;

pub struct ParameterUse {
    pub parameter: usize,
    pub physical_type: &'static str,
    pub range: Range<usize>,
}

impl Expr {
    pub fn parameter(kind: Kind, ordinal: usize) -> Self {
        Self {
            kind,
            term: Term::Parameter(ordinal),
        }
    }
}

impl Kind {
    pub fn parameter_type(self, d: Dialect) -> Result<&'static str> {
        match (self, d) {
            (Self::Int, _) => Ok(d.integer_type()),
            (Self::Bool, Dialect::BigQuery) => Ok("BOOL"),
            (Self::Bool, _) => Ok("BOOLEAN"),
            (Self::Date, _) => Ok("DATE"),
            (Self::Text, Dialect::BigQuery) => Ok("STRING"),
            // A bare VARCHAR cast can truncate a Redshift value to 256 bytes.
            (Self::Text, Dialect::Redshift) => Ok("VARCHAR(65535)"),
            (Self::Text, _) => Ok("VARCHAR"),
            (Self::Decimal { .. }, _) => Err("Use Int, Bool, Date or Text query parameters."),
        }
    }
}

/// A trusted, decimal declaration ordinal between NULs is unambiguous:
/// identifiers, text literals and generated SQL cannot otherwise contain NUL.
/// Number after rendering, so moving or copying a fragment also moves or
/// copies its parameter use. A literal '?' or '$1' cannot create a slot.
pub(super) fn finish(
    d: Dialect,
    raw: String,
    parameters: &[Kind],
) -> Result<(String, Vec<ParameterUse>)> {
    let mut uses = Vec::new();
    if !raw.contains('\0') {
        return Ok((raw, uses));
    }
    let mut sql = String::with_capacity(raw.len());
    let mut parts = raw.split('\0');
    let missing = "Missing warehouse parameter declaration.";
    sql.push_str(parts.next().ok_or(missing)?);
    while let Some(ordinal) = parts.next() {
        let parameter = ordinal.parse::<usize>().map_err(|_| missing)?;
        let physical_type = parameters
            .get(parameter)
            .ok_or(missing)?
            .parameter_type(d)?;
        let position = uses.len() + 1;
        if position > 10_000 {
            return Err("At most 10,000 positional parameters per warehouse statement.");
        }
        sql.push_str("CAST(");
        let start = sql.len();
        if d == Dialect::Redshift {
            write!(sql, "${position}").map_err(|_| "Cannot write the parameter number.")?;
        } else {
            sql.push('?');
        }
        uses.push(ParameterUse {
            parameter,
            physical_type,
            range: start..sql.len(),
        });
        sql.push_str(" AS ");
        sql.push_str(physical_type);
        sql.push(')');
        sql.push_str(parts.next().ok_or(missing)?);
        check_size(sql.len())?;
    }
    Ok((sql, uses))
}
