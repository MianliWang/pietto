//! Typed warehouse predicates. Keep comparisons independent of session
//! date parsing, decimal rounding and implicit string collation.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::{Arc, Dialect, Expr, Kind, Result, Term, check_size};
use pietto_ast::ast_nodes::LiteralValue;
use pietto_semantic::semantic::constants::_temporal;
use pyvalue::decimal::PyDecimal;

pub const MEMBERS: &str = "`in` takes a direct column and 1 to 128 literals.";

impl Expr {
    pub fn date(text: &str) -> Result<Self> {
        let Some(LiteralValue::Date(day)) = _temporal("Date", text) else {
            return Err("Expected a valid date in YYYY-MM-DD form.");
        };
        if day.year < 1000 {
            return Err("The date is outside the Pietto range.");
        }
        Ok(Self {
            kind: Kind::Date,
            term: Term::Date(day),
        })
    }

    pub fn decimal(n: &PyDecimal) -> Result<Self> {
        // Bound the exponent before writing zeros for fixed-point SQL.
        let (_, digits, exponent) = n.as_tuple();
        if !(-9..=17).contains(&exponent) || digits.len() > 18 {
            return Err("The decimal literal exceeds warehouse precision or scale.");
        }
        let scale = (-exponent).max(0);
        let precision = (digits.len() as i64 + exponent.max(0)).max(scale);
        if precision > 18 {
            return Err("The decimal literal exceeds 18 digits.");
        }
        Ok(Self {
            kind: Kind::Decimal { precision, scale },
            term: Term::Decimal(n.format_f().into()),
        })
    }

    pub(super) fn decimal_sql(&self, d: Dialect, n: &str) -> Result<String> {
        let Kind::Decimal { precision, scale } = self.kind else {
            return Err("Missing decimal precision or scale.");
        };
        Ok(match d {
            Dialect::BigQuery => format!("NUMERIC '{n}'"),
            Dialect::Snowflake => format!("CAST('{n}' AS NUMBER({precision},{scale}))"),
            Dialect::Trino | Dialect::Redshift => {
                format!("CAST('{n}' AS DECIMAL({precision},{scale}))")
            }
        })
    }

    // All accepted numeric operands need at most 19 integer digits and
    // nine fractional digits. Their common exact type fits on every target.
    pub(super) fn comparable(self, rhs: Self) -> Result<(Self, Self)> {
        match (self.kind, rhs.kind) {
            (a, b) if a == b => Ok((self, rhs)),
            (Kind::Decimal { .. }, Kind::Int | Kind::Decimal { .. })
            | (Kind::Int, Kind::Decimal { .. }) => Ok((self, rhs)),
            (Kind::Date, _) if let Term::Text(s) = &rhs.term => Ok((self, Self::date(s)?)),
            (_, Kind::Date) if let Term::Text(s) = &self.term => Ok((Self::date(s)?, rhs)),
            _ => Err("The comparison needs compatible types."),
        }
    }

    pub fn choose(self, yes: Self, no: Self) -> Result<Self> {
        if self.kind != Kind::Bool || yes.kind != no.kind {
            return Err("A conditional needs a Boolean test and two like-typed results.");
        }
        Ok(Self {
            kind: yes.kind,
            term: Term::Conditional(Arc::new(self), Arc::new(yes), Arc::new(no)),
        })
    }

    pub fn between(self, lo: Self, hi: Self) -> Result<Self> {
        if !matches!(self.term, Term::Column(..)) {
            return Err("A range test needs a direct column.");
        }
        self.clone()
            .binary(">=", lo)?
            .binary("and", self.binary("<=", hi)?)
    }

    pub fn membership(self, options: Vec<Self>, negated: bool) -> Result<Self> {
        if !matches!(self.term, Term::Column(..)) || !(1..=128).contains(&options.len()) {
            return Err(MEMBERS);
        }
        let mut values = Vec::with_capacity(options.len());
        for option in options {
            if !matches!(
                option.term,
                Term::Boolean(_)
                    | Term::Date(_)
                    | Term::Integer(_)
                    | Term::Text(_)
                    | Term::Decimal(_)
            ) {
                return Err("Expected literal membership values.");
            }
            let (_, typed) = self.clone().comparable(option)?;
            values.push(typed);
        }
        Ok(Self {
            kind: Kind::Bool,
            term: Term::Membership(Arc::new(self), values.into(), negated),
        })
    }

    pub(super) fn membership_sql(
        d: Dialect,
        key: &Expr,
        values: &[Expr],
        negated: bool,
    ) -> Result<String> {
        let lhs = key.key(d)?;
        let mut sql = if negated {
            "(NOT (".to_owned()
        } else {
            "(".to_owned()
        };
        // Redshift documents IN on numbers, characters and dates. Spell out
        // equality on VARBYTE and Boolean columns. NOT encloses the whole
        // predicate so a NULL input also yields UNKNOWN for NOT IN.
        let expand = d == Dialect::Redshift && matches!(key.kind, Kind::Text | Kind::Bool);
        if !expand {
            sql.push_str(&lhs);
            sql.push_str(" IN (");
        }
        for (i, value) in values.iter().enumerate() {
            if i > 0 {
                sql.push_str(if expand { " OR " } else { ", " });
            }
            if expand {
                sql.push_str(&lhs);
                sql.push_str(" = ");
            }
            sql.push_str(&value.key(d)?);
            check_size(sql.len())?;
        }
        if !expand {
            sql.push(')');
        }
        sql.push_str(if negated { "))" } else { ")" });
        Ok(sql)
    }
}
