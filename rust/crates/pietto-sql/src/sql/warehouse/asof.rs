//! A backward ASOF join uses one interval per distinct right-hand date.
//! Joining the actual table on that date retains every tied latest row.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::{ALIAS, Dialect, Expr, Input, Join, JoinKind, Kind, Result, Term, check_size};

impl Join {
    pub(super) fn asof(&self, sql: &mut String, d: Dialect, pairs: &[(Expr, Expr)]) -> Result<()> {
        let keyword = match self.kind {
            JoinKind::Inner => "\nINNER JOIN ",
            JoinKind::Left => "\nLEFT JOIN ",
            _ => return Err("Expected an inner or left ASOF join."),
        };
        let ((earlier, later), keys) = pairs.split_last().ok_or("Missing ASOF time comparison.")?;
        if !matches!(self.input, Input::Table(_))
            || !(1..=32).contains(&keys.len())
            || later.kind != Kind::Date
            || pairs.iter().any(|(a, b)| {
                a.kind != b.kind
                    || !matches!(a.term, Term::Column(0, _))
                    || !matches!(b.term, Term::Column(1, _))
            })
        {
            return Err(
                "Use 1 to 32 direct equality keys and two Date columns for an ASOF join to a table.",
            );
        }
        let table = self.input.render(d, 0)?;
        let mut fields = Vec::new();
        let mut partition = Vec::new();
        let mut first = Vec::new();
        let mut last = Vec::new();
        for (i, (left, right)) in keys.iter().enumerate() {
            let read = right.key(d)?;
            fields.push(format!("{read} AS k{i}"));
            partition.push(format!("k{i}"));
            first.push(format!("{} = a.k{i}", left.key(d)?));
            last.push(format!("{read} = a.k{i}"));
        }
        let day = later.render(d)?;
        let at = earlier.render(d)?;
        fields.push(format!("{day} AS d0"));
        first.push(format!("{at} >= a.d0"));
        first.push(format!("({at} < a.d1 OR a.d1 IS NULL)"));
        last.push(format!("{day} = a.d0"));
        // The extra read sees only the keys and the date already used by ON.
        let by = partition.join(", ");
        sql.push_str(&format!(
            "{keyword}(SELECT {by}, d0, LEAD(d0) OVER (PARTITION BY {by} ORDER BY d0 ASC) AS d1\nFROM (SELECT DISTINCT {} FROM {table} AS {ALIAS}1 WHERE {day} IS NOT NULL) AS dates) AS a ON {}{keyword}{table} AS {ALIAS}1 ON {}",
            fields.join(", "),
            first.join(" AND "),
            last.join(" AND "),
        ));
        check_size(sql.len())
    }
}
