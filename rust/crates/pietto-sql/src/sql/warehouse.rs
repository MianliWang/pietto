//! Native, compile-only targets. The file and project adapters resolve every field to a
//! numbered input before constructing a statement. No user-written SQL enters the tree.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod asof;
mod file;
mod parameters;
mod predicates;
mod values;
mod windows;
use crate::sql::sqlite_range as range;
pub use file::emit_file;
pub use parameters::ParameterUse;
pub use predicates::MEMBERS;
use std::collections::HashSet;
use std::fmt::Write;
use std::sync::Arc;
pub use windows::Frame;
use windows::Window;

pub type Result<T> = std::result::Result<T, &'static str>;

/// The bound of a Text literal, which the adapters check before they copy one.
pub const TEXT_BYTES: usize = 16_384;
pub const TEXT: &str = "Text literals must be NUL-free and at most 16 KiB.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Snowflake,
    BigQuery,
    Trino,
    Redshift,
}

impl Dialect {
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "snowflake" => Some(Self::Snowflake),
            "bigquery" => Some(Self::BigQuery),
            "trino" => Some(Self::Trino),
            "redshift" => Some(Self::Redshift),
            _ => None,
        }
    }

    pub const fn family(self) -> &'static str {
        match self {
            Self::Snowflake => "snowflake",
            Self::BigQuery => "bigquery",
            Self::Trino => "trino",
            Self::Redshift => "redshift",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Snowflake => "Snowflake",
            Self::BigQuery => "BigQuery",
            Self::Trino => "Trino",
            Self::Redshift => "Redshift",
        }
    }

    fn identifier(self, name: &str, project: bool) -> Result<String> {
        // The intersection of ordinary quoted column names. BigQuery additionally
        // permits dashes inside the cloud project component of a qualified path.
        let dash = self == Self::BigQuery && project;
        if name.is_empty()
            || name.len() > 127
            || name.ends_with('-')
            || !name.bytes().enumerate().all(|(i, c)| {
                c == b'_'
                    || c.is_ascii_alphabetic()
                    || i > 0 && (c.is_ascii_digit() || dash && c == b'-')
            })
        {
            return Err("Expected a simple identifier of at most 127 bytes.");
        }
        if self == Self::Redshift && name.bytes().any(|c| c.is_ascii_uppercase()) {
            return Err("Use lowercase identifiers on Redshift to avoid case folding.");
        }
        Ok(if self == Self::BigQuery {
            format!("`{name}`")
        } else {
            format!("\"{name}\"")
        })
    }

    pub fn table(self, name: &str) -> Result<String> {
        let parts: Vec<_> = name.split('.').take(4).collect();
        if parts.len() > 3 {
            return Err("A table path needs one to three identifiers.");
        }
        let quoted = parts
            .iter()
            .enumerate()
            .map(|(i, p)| self.identifier(p, i == 0 && parts.len() == 3))
            .collect::<Result<Vec<_>>>()?;
        if self == Self::BigQuery {
            Ok(format!("`{name}`"))
        } else {
            Ok(quoted.join("."))
        }
    }

    pub fn check_names<'a>(self, names: impl Iterator<Item = &'a str>) -> Result<()> {
        let mut seen = HashSet::new();
        for name in names {
            self.identifier(name, false)?;
            if !seen.insert(if self == Self::Snowflake {
                name.to_owned()
            } else {
                name.to_ascii_lowercase()
            }) {
                return Err("Column names collide under the target's identifier rules.");
            }
        }
        Ok(())
    }

    fn text(self, value: &str) -> Result<String> {
        if value.len() > TEXT_BYTES || value.contains('\0') {
            return Err(TEXT);
        }
        if value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" -_".contains(&b))
        {
            return Ok(format!("'{value}'"));
        }
        // No common backslash or quote mode. Hex carries exactly the UTF-8 bytes.
        let mut hex = String::with_capacity(2 * value.len());
        for b in value.as_bytes() {
            write!(hex, "{b:02x}").map_err(|_| "Cannot encode the text literal.")?;
        }
        Ok(match self {
            Self::Snowflake => format!("TO_VARCHAR(TO_BINARY('{hex}', 'HEX'), 'UTF-8')"),
            Self::BigQuery => format!("CAST(FROM_HEX('{hex}') AS STRING)"),
            Self::Trino => format!("from_utf8(from_hex('{hex}'))"),
            Self::Redshift => format!("FROM_VARBYTE(TO_VARBYTE('{hex}', 'hex'), 'utf8')"),
        })
    }

    /// With at most i64::MAX rows, every partial sum has absolute
    /// value below 2^126 (38 decimal digits), even before cancellation.
    /// Narrow only the finished sum. A missing total means zero.
    fn integer_sum(self, value: &str, over: &str) -> String {
        let (wide, result) = match self {
            Self::BigQuery => ("BIGNUMERIC", "INT64"),
            Self::Trino | Self::Redshift => ("DECIMAL(38,0)", "BIGINT"),
            Self::Snowflake => {
                // Snowflake BIGINT aliases NUMBER(38,0). Use a zero divisor
                // outside the signed range and exact division by one inside.
                let sum = format!("COALESCE(SUM(CAST({value} AS NUMBER(38,0))){over}, 0)");
                return format!(
                    "CAST({sum} / (CASE WHEN {sum} BETWEEN {} AND {} THEN 1 ELSE 0 END) AS NUMBER(19,0))",
                    i64::MIN,
                    i64::MAX
                );
            }
        };
        format!("COALESCE(CAST(SUM(CAST({value} AS {wide})){over} AS {result}), 0)")
    }

    fn bytes(self, value: &str) -> String {
        match self {
            Self::Snowflake => format!("TO_BINARY({value}, 'UTF-8')"),
            Self::BigQuery => format!("CAST({value} AS BYTES)"),
            Self::Trino => format!("to_utf8({value})"),
            Self::Redshift => format!("TO_VARBYTE({value}, 'utf8')"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    Bool,
    Text,
    Date,
    Decimal { precision: i64, scale: i64 },
}

impl Kind {
    pub fn named(
        name: &str,
        digits: pietto_semantic::semantic::decimal_types::Digits,
    ) -> Result<Self> {
        match name {
            "Int" => Ok(Self::Int),
            "Bool" => Ok(Self::Bool),
            "Text" => Ok(Self::Text),
            "Date" => Ok(Self::Date),
            "Decimal" => {
                let value = digits.0.ok_or("Specify Decimal precision and scale.")?;
                if !(1..=18).contains(&value.precision)
                    || !(0..=value.precision.min(9)).contains(&value.scale)
                {
                    return Err("Use Decimal with up to 18 digits and 9 decimal places.");
                }
                Ok(Self::Decimal {
                    precision: value.precision,
                    scale: value.scale,
                })
            }
            _ => Err("This column type has no warehouse representation."),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: Kind,
    term: Term,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Term {
    Column(usize, String),
    Parameter(usize),
    Integer(i64),
    Boolean(bool),
    Text(Arc<str>),
    Decimal(Arc<str>),
    Date(pietto_ast::ast_nodes::Date),
    Conditional(Arc<Expr>, Arc<Expr>, Arc<Expr>),
    Membership(Arc<Expr>, Arc<[Expr]>, bool),
    IsNull(Arc<Expr>, bool),
    Not(Arc<Expr>),
    Binary(Arc<Expr>, &'static str, Arc<Expr>),
    Aggregate(&'static str, Option<Arc<Expr>>),
    Window(Arc<Window>),
}

impl Expr {
    pub fn column(kind: Kind, input: usize, name: &str) -> Self {
        Self {
            kind,
            term: Term::Column(input, name.to_owned()),
        }
    }
    pub fn int(n: i64) -> Self {
        Self {
            kind: Kind::Int,
            term: Term::Integer(n),
        }
    }
    pub fn boolean(b: bool) -> Self {
        Self {
            kind: Kind::Bool,
            term: Term::Boolean(b),
        }
    }
    pub fn text(text: &str) -> Self {
        Self {
            kind: Kind::Text,
            term: Term::Text(text.into()),
        }
    }
    pub fn is_null(self, negated: bool) -> Self {
        Self {
            kind: Kind::Bool,
            term: Term::IsNull(Arc::new(self), negated),
        }
    }
    pub fn negate(self) -> Result<Self> {
        if self.kind != Kind::Bool {
            return Err("NOT needs a Boolean value.");
        }
        Ok(Self {
            kind: Kind::Bool,
            term: Term::Not(Arc::new(self)),
        })
    }
    pub fn binary(self, op: &str, other: Self) -> Result<Self> {
        if self.kind == Kind::Int && other.kind == Kind::Int {
            let operator = match op {
                "+" => Some("+"),
                "-" => Some("-"),
                "*" => Some("*"),
                _ => None,
            };
            if let Some(operator) = operator {
                let bounds = range::combine(operator, &[self.bounds(), other.bounds()]);
                if !range::inside(&bounds) {
                    return Err("Cannot prove this operation stays in signed 64-bit range.");
                }
                return Ok(Self {
                    kind: Kind::Int,
                    term: Term::Binary(Arc::new(self), operator, Arc::new(other)),
                });
            }
        }
        let (left, other) = self.comparable(other)?;
        let ordered = left.kind != Kind::Bool;
        let operator = match op {
            "and" if !ordered => "AND",
            "or" if !ordered => "OR",
            "==" | "=" => "=",
            "!=" | "<>" => "<>",
            ">" if ordered => ">",
            "<" if ordered => "<",
            ">=" if ordered => ">=",
            "<=" if ordered => "<=",
            _ => return Err("This operator has no exact warehouse lowering."),
        };
        Ok(Self {
            kind: Kind::Bool,
            term: Term::Binary(Arc::new(left), operator, Arc::new(other)),
        })
    }

    // These bounds apply to non-NULL results only. Each child operation has
    // already passed its own check, including operations under a CASE.
    fn bounds(&self) -> range::Bounds {
        match &self.term {
            Term::Integer(n) => (i128::from(*n), i128::from(*n)),
            Term::Conditional(_, yes, no) => {
                let (a, b) = yes.bounds();
                let (c, d) = no.bounds();
                (a.min(c), b.max(d))
            }
            Term::Binary(left, op, right) => range::combine(op, &[left.bounds(), right.bounds()]),
            Term::Aggregate("COUNT" | "COUNT DISTINCT", _) => (0, range::MAX_INT),
            Term::Window(w) if matches!(w.name, "ROW_NUMBER" | "RANK" | "DENSE_RANK" | "NTILE") => {
                (1, range::MAX_INT)
            }
            Term::Window(w) if w.name == "COUNT" => (0, range::MAX_INT),
            _ => (range::MIN_INT, range::MAX_INT),
        }
    }

    pub fn fill_int(self, fallback: Self) -> Result<Self> {
        if self.kind != Kind::Int
            || !matches!(self.term, Term::Column(..))
            || !matches!(fallback.term, Term::Integer(_))
        {
            return Err("Expected an integer column and an integer literal.");
        }
        self.clone().is_null(true).choose(self, fallback)
    }

    fn integer_summand(&self) -> bool {
        match &self.term {
            Term::Column(..) => true,
            Term::Conditional(test, yes, no) => {
                matches!(test.term, Term::Column(..))
                    && matches!(yes.term, Term::Integer(_))
                    && matches!(no.term, Term::Integer(_))
            }
            _ => false,
        }
    }

    pub fn aggregate(function: &str, arg: Option<Self>) -> Result<Self> {
        let (kind, name) = match (function, arg.as_ref().map(|a| a.kind)) {
            ("count", _) => (Kind::Int, "COUNT"),
            ("count_distinct", Some(_)) => (Kind::Int, "COUNT DISTINCT"),
            ("sum", Some(Kind::Int)) if arg.as_ref().is_some_and(Self::integer_summand) => {
                (Kind::Int, "SUM")
            }
            ("min", Some(k @ (Kind::Int | Kind::Decimal { .. } | Kind::Date))) => (k, "MIN"),
            ("max", Some(k @ (Kind::Int | Kind::Decimal { .. } | Kind::Date))) => (k, "MAX"),
            _ => return Err("This aggregate has no exact warehouse lowering."),
        };
        Ok(Self {
            kind,
            term: Term::Aggregate(name, arg.map(Arc::new)),
        })
    }

    /// A comparison under OR cannot prove that an outer join has an equality
    /// key. Compare the numbered inputs, including two uses of one table.
    fn joins_on_key(&self, right: usize) -> bool {
        match &self.term {
            Term::Binary(a, "AND", b) => a.joins_on_key(right) || b.joins_on_key(right),
            Term::Binary(a, "=", b) => matches!((&a.term, &b.term),
                (Term::Column(i, _), Term::Column(j, _))
                    if (*i == right && *j < right) || (*j == right && *i < right)),
            _ => false,
        }
    }

    /// Redshift, as PostgreSQL 8.0, plans a full join only over such equalities.
    fn joins_on_keys_only(&self, right: usize) -> bool {
        match &self.term {
            Term::Binary(a, "AND", b) => a.joins_on_keys_only(right) && b.joins_on_keys_only(right),
            _ => self.joins_on_key(right),
        }
    }

    fn key(&self, d: Dialect) -> Result<String> {
        let text = self.render(d)?;
        Ok(if self.kind == Kind::Text {
            d.bytes(&text)
        } else {
            text
        })
    }

    fn render(&self, d: Dialect) -> Result<String> {
        let value = match &self.term {
            Term::Column(i, name) => format!("{ALIAS}{i}.{}", d.identifier(name, false)?),
            Term::Parameter(i) => format!("\0{i}\0"),
            Term::Boolean(true) => "TRUE".into(),
            Term::Boolean(false) => "FALSE".into(),
            Term::Integer(i64::MIN) => {
                format!("CAST('{}' AS {})", i64::MIN, d.integer_type())
            }
            Term::Integer(n) => n.to_string(),
            Term::Text(s) => d.text(s)?,
            Term::Decimal(n) => self.decimal_sql(d, n)?,
            Term::Date(date) => {
                let day = date.isoformat();
                if d == Dialect::Snowflake {
                    format!("TO_DATE('{day}', 'YYYY-MM-DD')")
                } else {
                    format!("DATE '{day}'")
                }
            }
            Term::Conditional(test, yes, no) => format!(
                "(CASE WHEN {} THEN {} ELSE {} END)",
                test.render(d)?,
                yes.render(d)?,
                no.render(d)?
            ),
            Term::Membership(key, values, negated) => {
                Self::membership_sql(d, key, values, *negated)?
            }

            Term::IsNull(a, negated) => {
                let test = if *negated { "IS NOT NULL" } else { "IS NULL" };
                format!("({} {test})", a.render(d)?)
            }
            Term::Not(a) => format!("(NOT {})", a.render(d)?),
            // Small literals and both arms of a CASE can otherwise select
            // 32-bit arithmetic before the target sees the outer expression.
            Term::Binary(a, op, b) if self.kind == Kind::Int => {
                let ty = d.integer_type();
                format!(
                    "(CAST({} AS {ty}) {op} CAST({} AS {ty}))",
                    a.render(d)?,
                    b.render(d)?
                )
            }
            Term::Binary(a, op, b) => format!("({} {op} {})", a.key(d)?, b.key(d)?),
            Term::Aggregate("SUM", Some(a)) => d.integer_sum(&a.render(d)?, ""),
            Term::Aggregate("COUNT", None) => "COUNT(*)".into(),
            Term::Aggregate("COUNT DISTINCT", Some(a)) => format!("COUNT(DISTINCT {})", a.key(d)?),
            Term::Aggregate(name, Some(a)) => format!("{name}({})", a.render(d)?),
            Term::Aggregate(_, None) => return Err("Missing aggregate argument."),
            Term::Window(window) => window.render(d)?,
        };
        check_size(value.len())?;
        Ok(value)
    }
}

#[derive(Debug)]
pub enum Input {
    Table(String),
    Step(usize),
    Subquery(Box<Select>),
    Integers(Vec<String>, Vec<Vec<Option<i64>>>),
}

#[derive(Debug, Clone, Copy)]
pub enum JoinKind {
    Inner,
    Left,
    Right,
    Full,
    Cross,
}

#[derive(Debug)]
pub struct Join {
    pub kind: JoinKind,
    pub input: Input,
    pub on: JoinOn,
}

#[derive(Debug)]
pub enum JoinOn {
    Test(Option<Expr>),
    /// Equality keys, then the two dates. In each pair the earlier input comes first.
    Latest(Vec<(Expr, Expr)>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Order {
    pub expr: Expr,
    pub descending: bool,
    pub nulls_first: bool,
}

impl Order {
    fn direction(&self, sql: &mut String) {
        sql.push_str(if self.descending { " DESC" } else { " ASC" });
        sql.push_str(if self.nulls_first {
            " NULLS FIRST"
        } else {
            " NULLS LAST"
        });
    }
}

#[derive(Debug)]
pub struct Select {
    pub from: Input,
    pub joins: Vec<Join>,
    pub filter: Option<Expr>,
    pub group: Vec<Expr>,
    pub having: Option<Expr>,
    pub columns: Vec<(String, Expr)>,
    pub distinct: bool,
    pub order: Vec<Order>,
    pub limit: Option<u64>,
}

/// The first part of every input alias until `Select::append` knows the names of its outputs.
/// Identifiers, text literals and generated SQL cannot otherwise contain it.
const ALIAS: char = '\u{1}';

fn check_size(size: usize) -> Result<()> {
    if size > 1_000_000 {
        return Err("Warehouse statement exceeds 1,000,000 bytes.");
    }
    Ok(())
}

impl Input {
    fn render(&self, d: Dialect, position: usize) -> Result<String> {
        match self {
            Self::Table(name) => {
                if !name.contains('.') && name.to_ascii_lowercase().starts_with("_pietto_step_") {
                    return Err("Qualify tables that can collide with a local query name.");
                }
                d.table(name)
            }
            Self::Step(index) if *index < position => Ok(format!("_pietto_step_{index}")),
            Self::Step(_) => Err("A query needs an earlier input."),
            Self::Integers(names, rows) => values::render(d, names, rows),
            Self::Subquery(query) => {
                let mut sql = String::from("(\n");
                query.append(&mut sql, d, position)?;
                sql.push_str("\n)");
                Ok(sql)
            }
        }
    }
}

fn predicate(sql: &mut String, d: Dialect, clause: &str, expr: &Expr) -> Result<()> {
    if expr.kind != Kind::Bool {
        return Err("A predicate needs a Boolean value.");
    }
    sql.push_str(clause);
    sql.push_str(&expr.render(d)?);
    check_size(sql.len())
}

impl Select {
    /// Redshift computes RANK in a signed 32-bit integer. A LIMIT on
    /// this SELECT applies *after* its windows. Only a prior limit bounds
    /// their inputs, and another join could multiply even those rows.
    fn check_redshift_rank(&self, bounded: &[bool]) -> Result<bool> {
        let input_fits = self.joins.is_empty()
            && match &self.from {
                Input::Step(i) => bounded
                    .get(*i)
                    .copied()
                    .ok_or("A query needs an earlier input.")?,
                Input::Integers(_, rows) => rows.len() <= i32::MAX as usize,
                Input::Table(_) => false,
                Input::Subquery(query) => query.check_redshift_rank(bounded)?,
            };
        if !input_fits
            && self
                .columns
                .iter()
                .any(|(_, e)| matches!(&e.term, Term::Window(w) if w.name == "RANK"))
        {
            return Err(
                "Redshift RANK needs an input of at most 2,147,483,647 rows. Limit an earlier relation or use literal rows.",
            );
        }
        let single = self.group.is_empty()
            && self
                .columns
                .iter()
                .any(|(_, e)| matches!(e.term, Term::Aggregate(..)));
        Ok(input_fits || single || self.limit.is_some_and(|n| n <= i32::MAX as u64))
    }

    fn append(&self, sql: &mut String, d: Dialect, position: usize) -> Result<()> {
        if self.columns.is_empty() || self.columns.len() > 1024 || self.joins.len() > 32 {
            return Err("Expected 1 to 1,024 columns and at most 32 joins.");
        }
        d.check_names(self.columns.iter().map(|(name, _)| name.as_str()))?;
        let start = sql.len();
        // For a projection of columns, grouping by both each Text and its UTF-8
        // bytes implements row DISTINCT even under a case-insensitive collation.
        let group_distinct =
            self.distinct && self.columns.iter().any(|(_, e)| e.kind == Kind::Text);
        if group_distinct
            && (!self.group.is_empty()
                || self.having.is_some()
                || self
                    .columns
                    .iter()
                    .any(|(_, e)| !matches!(e.term, Term::Column(..))))
        {
            return Err("DISTINCT on Text requires an ungrouped projection of columns.");
        }
        sql.push_str(if self.distinct && !group_distinct {
            "SELECT DISTINCT "
        } else {
            "SELECT "
        });
        for (i, (name, expr)) in self.columns.iter().enumerate() {
            if i > 0 {
                sql.push_str(", ");
            }
            let value = expr.render(d)?;
            // Redshift gives a plain string literal no type, so a later step could not convert it.
            if d == Dialect::Redshift && value.starts_with('\'') {
                let width = (value.len() - 2).max(1);
                sql.push_str(&format!("CAST({value} AS VARCHAR({width}))"));
            } else {
                sql.push_str(&value);
            }
            sql.push_str(" AS ");
            sql.push_str(&d.identifier(name, false)?);
            check_size(sql.len())?;
        }
        self.check_ties(d)?;
        sql.push_str("\nFROM ");
        sql.push_str(&self.from.render(d, position)?);
        sql.push_str(&format!(" AS {ALIAS}0"));
        for (i, j) in self.joins.iter().enumerate() {
            let on = match &j.on {
                JoinOn::Latest(pairs) => {
                    if self.joins.len() != 1 {
                        return Err("An ASOF join needs exactly two inputs.");
                    }
                    j.asof(sql, d, pairs)?;
                    continue;
                }
                JoinOn::Test(test) => test,
            };
            sql.push_str(match j.kind {
                JoinKind::Inner => "\nINNER JOIN ",
                JoinKind::Left => "\nLEFT JOIN ",
                JoinKind::Right => "\nRIGHT JOIN ",
                JoinKind::Full => "\nFULL JOIN ",
                JoinKind::Cross => "\nCROSS JOIN ",
            });
            sql.push_str(&j.input.render(d, position)?);
            sql.push_str(&format!(" AS {ALIAS}{}", i + 1));
            match (&j.kind, on) {
                (JoinKind::Cross, None) => {}
                (JoinKind::Cross, Some(_)) | (_, None) => return Err("Unexpected join condition."),
                (JoinKind::Left | JoinKind::Right | JoinKind::Full, Some(on))
                    if !on.joins_on_key(i + 1) =>
                {
                    return Err("An outer join needs an equality between its two inputs.");
                }
                (JoinKind::Full, Some(on))
                    if d == Dialect::Redshift && !on.joins_on_keys_only(i + 1) =>
                {
                    return Err(
                        "A Redshift FULL JOIN takes only equalities between its two inputs.",
                    );
                }
                (_, Some(on)) => predicate(sql, d, " ON ", on)?,
            }
        }
        if let Some(expr) = &self.filter {
            predicate(sql, d, "\nWHERE ", expr)?;
        }
        let projection_keys = self
            .columns
            .iter()
            .filter(|_| group_distinct)
            .map(|(_, e)| e);
        for (i, key) in self.group.iter().chain(projection_keys).enumerate() {
            if !matches!(key.term, Term::Column(..)) {
                return Err("Expected direct column grouping keys.");
            }
            sql.push_str(if i == 0 { "\nGROUP BY " } else { ", " });
            let field = key.render(d)?;
            sql.push_str(&field);
            if key.kind == Kind::Text {
                // Keep the column available to SELECT, and split any collation ties
                // using the exact bytes (including trailing spaces).
                sql.push_str(", ");
                sql.push_str(&d.bytes(&field));
            }
            check_size(sql.len())?;
        }
        if let Some(expr) = &self.having {
            predicate(sql, d, "\nHAVING ", expr)?;
        }
        for (i, order) in self.order.iter().enumerate() {
            sql.push_str(if i == 0 { "\nORDER BY " } else { ", " });
            if self.distinct || matches!(order.expr.term, Term::Window(_)) {
                let col = self
                    .columns
                    .iter()
                    .position(|(_, expr)| expr == &order.expr)
                    .ok_or(if self.distinct {
                        "A DISTINCT sort must name an output."
                    } else {
                        "A window sort must name a selected window."
                    })?;
                if group_distinct {
                    sql.push_str(&order.expr.key(d)?);
                } else {
                    sql.push_str(&(col + 1).to_string());
                }
            } else {
                if matches!(
                    order.expr.term,
                    Term::Integer(_)
                        | Term::Parameter(_)
                        | Term::Boolean(_)
                        | Term::Text(_)
                        | Term::Date(_)
                        | Term::Decimal(_)
                ) {
                    return Err("A literal is not an ordering column.");
                }
                sql.push_str(&order.expr.key(d)?);
            }
            order.direction(sql);
            check_size(sql.len())?;
        }
        if let Some(n) = self.limit {
            if n > i32::MAX as u64 {
                return Err("A LIMIT is at most 2,147,483,647.");
            }
            sql.push_str(&format!("\nLIMIT {n}"));
        }
        // After the SELECT list BigQuery, and in ORDER BY Trino, reads `t0.id` as a field of an
        // output called t0.
        let output = |alias: String| {
            (self.columns.iter()).any(|(name, _)| name.eq_ignore_ascii_case(&alias))
        };
        let mut prefix = String::from("t");
        while (0..=self.joins.len()).any(|i| output(format!("{prefix}{i}"))) {
            prefix.push('_');
        }
        let text = sql.split_off(start).replace(ALIAS, &prefix);
        sql.push_str(&text);
        check_size(sql.len())
    }
}

/// No result column of BigQuery can begin with one of these, in any case. A source column can,
/// for example the pseudocolumn _PARTITIONDATE.
const BIGQUERY_PREFIXES: [&str; 9] = [
    "_table_",
    "_file_",
    "_partition",
    "_row_timestamp",
    "__root__",
    "_colidentifier",
    "_change_sequence_number",
    "_change_type",
    "_change_timestamp",
];

/// Acyclic statements in dependency order. Only the final SELECT is public.
pub fn render(
    d: Dialect,
    steps: &[Select],
    parameters: &[Kind],
) -> Result<(String, Vec<ParameterUse>)> {
    let (last, prior) = steps.split_last().ok_or("Missing warehouse SELECT.")?;
    if steps.len() > 64 {
        return Err("At most 64 query steps are supported.");
    }
    if d == Dialect::BigQuery
        && last.columns.iter().any(|(name, _)| {
            let name = name.to_ascii_lowercase();
            BIGQUERY_PREFIXES.iter().any(|p| name.starts_with(p))
        })
    {
        return Err(
            "BigQuery reserves output names that begin with _TABLE_, _FILE_, _PARTITION, _ROW_TIMESTAMP, __ROOT__, _COLIDENTIFIER, _CHANGE_SEQUENCE_NUMBER, _CHANGE_TYPE or _CHANGE_TIMESTAMP. Choose another output name.",
        );
    }
    if d == Dialect::Redshift {
        let mut bounded = Vec::with_capacity(steps.len());
        for step in steps {
            bounded.push(step.check_redshift_rank(&bounded)?);
        }
    }
    let mut sql = String::new();
    for (i, step) in prior.iter().enumerate() {
        sql.push_str(if i == 0 { "WITH " } else { ",\n" });
        sql.push_str(&format!("_pietto_step_{i} AS (\n"));
        step.append(&mut sql, d, i)?;
        sql.push_str("\n)");
    }
    if !prior.is_empty() {
        sql.push('\n');
    }
    last.append(&mut sql, d, prior.len())?;
    parameters::finish(d, sql, parameters)
}
