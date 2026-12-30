//! Evaluate approved integer records and bounded intermediate results in SQL order.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{Aggregate, Field, Filter, Join, MAX_INPUTS, Operand, Output, R, Row, SHAPE};
use sqlparser::ast::OrderBySort;
use std::{cmp::Ordering, collections::BTreeMap};

const OUTPUT_ROWS: usize = 4096;
type Joined<'a> = [Option<&'a Row>; MAX_INPUTS];

impl Field {
    fn get(self, row: &Joined<'_>) -> Option<i64> {
        // The decoder checked every record against the same fields as the plan.
        row[self.input].and_then(|record| record[self.position])
    }
}

impl Operand {
    fn get(&self, row: &Joined<'_>) -> Option<i64> {
        match self {
            Self::Field(f) => f.get(row),
            Self::Literal(n) => Some(*n),
        }
    }
}

impl Filter {
    /// Only TRUE passes a WHERE. With AND and OR and no negation, FALSE
    /// and UNKNOWN can be rejected alike at each level of the predicate.
    fn passes(&self, row: &Joined<'_>) -> bool {
        match self {
            Self::And(a, b) => a.passes(row) && b.passes(row),
            Self::Or(a, b) => a.passes(row) || b.passes(row),
            Self::Null(f, is_null) => f.get(row).is_none() == *is_null,
            Self::Compare(a, test, b) => {
                a.get(row).zip(b.get(row)).is_some_and(|(x, y)| test(x, y))
            }
        }
    }
}

impl Output {
    fn value(&self, group: &[Joined<'_>]) -> R<Option<i64>> {
        let count = |n| i64::try_from(n).map(Some).map_err(|_| "federation_rows");
        let (op, field) = match self {
            Self::Column(f) => return Ok(f.get(group.first().ok_or(SHAPE)?)),
            Self::CountAll => return count(group.len()),
            Self::Fold(op, field) => (op, field),
        };
        let values = group.iter().filter_map(|row| field.get(row));
        match op {
            Aggregate::Count => count(values.count()),
            Aggregate::Min => Ok(values.min()),
            Aggregate::Max => Ok(values.max()),
            Aggregate::Sum => {
                // The SQL plan can visit rows in any order. Refuse even a
                // possible intermediate overflow before cancellation.
                let mut totals = [0_i64; 2];
                let mut seen = false;
                for n in values {
                    let part = &mut totals[usize::from(n < 0)];
                    *part = part.checked_add(n).ok_or("federation_overflow")?;
                    seen = true;
                }
                Ok(seen.then_some(totals[0] + totals[1]))
            }
        }
    }
}

impl Join {
    fn joined<'a>(&self, tables: &'a [Vec<Row>]) -> R<Vec<Joined<'a>>> {
        let (first, rest) = tables.split_first().ok_or(SHAPE)?;
        let mut rows = first
            .iter()
            .map(|row| {
                let mut cells = [None; MAX_INPUTS];
                cells[0] = Some(row);
                cells
            })
            .collect::<Vec<_>>();
        for (i, (step, table)) in self.joins.iter().zip(rest).enumerate() {
            let mut index = BTreeMap::<i64, Vec<&Row>>::new();
            for row in table {
                if let Some(key) = row[step.right] {
                    index.entry(key).or_default().push(row);
                }
            }
            let mut next = Vec::new();
            for mut row in rows {
                let matches = step.left.get(&row).and_then(|key| index.get(&key));
                if next.len() + matches.map_or(usize::from(step.outer), Vec::len) > OUTPUT_ROWS {
                    return Err("federation_rows");
                }
                if let Some(records) = matches {
                    for record in records {
                        row[i + 1] = Some(record);
                        next.push(row);
                    }
                } else if step.outer {
                    next.push(row);
                }
            }
            rows = next;
        }
        if let Some(test) = &self.filter {
            rows.retain(|row| test.passes(row));
        }
        Ok(rows)
    }

    fn compare(&self, a: &Row, b: &Row) -> Ordering {
        for (i, options) in &self.order {
            let desc = matches!(options.sort, Some(OrderBySort::Desc));
            let nulls_first = options.nulls_first.unwrap_or(!desc);
            let cmp = match (a[*i], b[*i]) {
                (Some(x), Some(y)) if desc => y.cmp(&x),
                (Some(x), Some(y)) => x.cmp(&y),
                (x, y) if nulls_first => x.cmp(&y),
                (x, y) => y.cmp(&x),
            };
            if !cmp.is_eq() {
                return cmp;
            }
        }
        Ordering::Equal
    }

    pub(in super::super) fn evaluate(&self, tables: &[Vec<Row>]) -> R<Vec<Row>> {
        let rows = self.joined(tables)?;
        let project = |members: &[Joined<'_>]| {
            self.projection
                .iter()
                .map(|p| p.value(members))
                .collect::<R<Row>>()
        };
        let mut result = match &self.groups {
            None => rows
                .iter()
                .map(|row| project(std::slice::from_ref(row)))
                .collect::<R<Vec<_>>>()?,
            Some(keys) if keys.is_empty() => vec![project(&rows)?],
            Some(keys) => {
                let mut groups = BTreeMap::<Row, Vec<_>>::new();
                for row in rows {
                    let key = keys.iter().map(|f| f.get(&row)).collect();
                    groups.entry(key).or_default().push(row);
                }
                groups
                    .values()
                    .map(|members| project(members))
                    .collect::<R<Vec<_>>>()?
            }
        };
        if !self.order.is_empty() {
            result.sort_by(|a, b| self.compare(a, b));
        }
        Ok(result)
    }
}
