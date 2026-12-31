//! Effective window specifications shared by the file IR and the project plan.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::{Arc, Dialect, Expr, Input, Kind, Order, Result, Select, Term, check_size};
use pietto_ast::ast_nodes::{WindowFrameBoundKind as Edge, WindowFrameUnit as Unit};

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub unit: Unit,
    pub start: (Edge, Option<i64>),
    pub end: (Edge, Option<i64>),
}

impl Frame {
    fn edge((kind, n): (Edge, Option<i64>)) -> Result<String> {
        Ok(match (kind, n) {
            (Edge::UnboundedPreceding, None) => "UNBOUNDED PRECEDING".into(),
            (Edge::UnboundedFollowing, None) => "UNBOUNDED FOLLOWING".into(),
            (Edge::CurrentRow, None) | (Edge::OffsetPreceding | Edge::OffsetFollowing, Some(0)) => {
                "CURRENT ROW".into()
            }
            (Edge::OffsetPreceding, Some(n @ 1..=2_147_483_647)) => format!("{n} PRECEDING"),
            (Edge::OffsetFollowing, Some(n @ 1..=2_147_483_647)) => format!("{n} FOLLOWING"),
            _ => return Err("A ROWS offset must be an integer from 0 to 2,147,483,647."),
        })
    }

    fn sql(&self, d: Dialect, order: &[Order]) -> Result<Option<String>> {
        let start = Self::edge(self.start)?;
        let end = Self::edge(self.end)?;
        let all =
            self.start.0 == Edge::UnboundedPreceding && self.end.0 == Edge::UnboundedFollowing;
        if self.unit != Unit::Rows && (self.start.1.is_some() || self.end.1.is_some()) {
            return Err("Only ROWS frames admit offsets.");
        }
        // Snowflake takes no frame of more than 1,000 rows.
        if d == Dialect::Snowflake && self.start.1.unwrap_or(0) + self.end.1.unwrap_or(0) > 999 {
            return Err("The offsets of a Snowflake ROWS frame may add up to at most 999.");
        }
        if order.is_empty() {
            // Every row is a peer, so an offset-free RANGE or GROUPS is the partition.
            if self.unit == Unit::Rows && !all {
                return Err("A partial ROWS frame needs an order.");
            }
            return Ok(None);
        }
        let unit = if self.unit == Unit::Rows || all {
            "ROWS"
        } else {
            // Without offsets GROUPS and RANGE use exactly the same peer boundaries.
            if d == Dialect::Redshift {
                return Err("Redshift needs an explicit ROWS frame for an ordered window.");
            }
            if d == Dialect::BigQuery {
                // GoogleSQL has this frame when none is written, and then takes any order keys.
                if self.start.0 == Edge::UnboundedPreceding && self.end.0 == Edge::CurrentRow {
                    return Ok(None);
                }
                if !matches!(order, [o] if matches!(o.expr.kind, Kind::Int | Kind::Decimal { .. }))
                {
                    return Err("Use one numeric order key for a BigQuery RANGE frame.");
                }
            }
            "RANGE"
        };
        Ok(Some(format!("{unit} BETWEEN {start} AND {end}")))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Window {
    pub(super) name: &'static str,
    arguments: Vec<Expr>,
    partition: Vec<Expr>,
    order: Vec<Order>,
    frame: Option<Frame>,
    /// Whether rows tie in the order and the value depends on which of them comes first.
    tied: bool,
}

impl Expr {
    /// Both adapters supply the effective keys of this occurrence, also for
    /// named windows. The semantic layer checks whether ties change a result.
    pub fn window(
        function: &str,
        arguments: Vec<Self>,
        partition: Vec<Self>,
        order: Vec<Order>,
        frame: Option<Frame>,
        tied: bool,
    ) -> Result<Self> {
        let direct = |e: &Self| matches!(e.term, Term::Column(..));
        if !partition
            .iter()
            .chain(order.iter().map(|o| &o.expr))
            .all(direct)
        {
            return Err("A warehouse window needs direct partition and order keys.");
        }
        let positive = |e: &Self| matches!(e.term, Term::Integer(1..=2_147_483_647));
        let offset = |e: &Self| matches!(e.term, Term::Integer(0..=2_147_483_647));
        let (kind, name, framed) = match (function, arguments.as_slice()) {
            ("row_number", []) => (Kind::Int, "ROW_NUMBER", false),
            ("rank", []) => (Kind::Int, "RANK", false),
            ("dense_rank", []) => (Kind::Int, "DENSE_RANK", false),
            ("ntile", [n]) if positive(n) => (Kind::Int, "NTILE", false),
            ("lag" | "lead", [value, rest @ ..]) if direct(value) => {
                match rest {
                    [] => {}
                    [n] if offset(n) => {}
                    [n, fallback]
                        if offset(n)
                            && value.kind == fallback.kind
                            && matches!(
                                fallback.term,
                                Term::Integer(_) | Term::Boolean(_) | Term::Text(_)
                            ) => {}
                    _ => {
                        return Err(
                            "Use an offset from 0 to 2,147,483,647 and a matching integer, Boolean or text literal default.",
                        );
                    }
                }
                (
                    value.kind,
                    if function == "lag" { "LAG" } else { "LEAD" },
                    false,
                )
            }
            ("first_value", [v]) if direct(v) => (v.kind, "FIRST_VALUE", true),
            ("last_value", [v]) if direct(v) => (v.kind, "LAST_VALUE", true),
            ("nth_value", [v, n]) if direct(v) && positive(n) => (v.kind, "NTH_VALUE", true),
            ("count", []) => (Kind::Int, "COUNT", true),
            ("count", [v]) if direct(v) => (Kind::Int, "COUNT", true),
            ("sum", [v]) if direct(v) && v.kind == Kind::Int => (Kind::Int, "SUM", true),
            ("min" | "max", [v])
                if direct(v) && matches!(v.kind, Kind::Int | Kind::Decimal { .. } | Kind::Date) =>
            {
                (v.kind, if function == "min" { "MIN" } else { "MAX" }, true)
            }
            ("ntile" | "nth_value", [.., n]) if !positive(n) => {
                return Err("Use a count or position from 1 to 2,147,483,647.");
            }
            _ => return Err("This window function or argument has no warehouse lowering."),
        };
        if framed != frame.is_some()
            || order.is_empty() && !matches!(name, "COUNT" | "SUM" | "MIN" | "MAX")
        {
            return Err("Missing window order or inconsistent frame.");
        }
        Ok(Self {
            kind,
            term: Term::Window(Arc::new(Window {
                name,
                arguments,
                partition,
                order,
                frame,
                tied,
            })),
        })
    }

    // Lift the field, window and aggregate reads of QUALIFY into the inner
    // SELECT. An alias of a selected window must read its result, not run it again.
    fn above(&self, columns: &mut Vec<(String, Self)>) -> Result<Self> {
        let mut lift = |expr: &Self| expr.above(columns).map(Arc::new);
        let term = match &self.term {
            Term::Column(..) | Term::Window(_) | Term::Aggregate(..) => {
                if let Some((name, _)) = columns.iter().find(|(_, e)| e == self) {
                    return Ok(Self::column(self.kind, 0, name));
                }
                if columns.len() >= 1024 {
                    return Err("A step with a window filter reads at most 1,024 columns.");
                }
                let name = format!("v{}", columns.len());
                let read = Self::column(self.kind, 0, &name);
                columns.push((name, self.clone()));
                return Ok(read);
            }
            Term::Conditional(test, yes, no) => {
                Term::Conditional(lift(test)?, lift(yes)?, lift(no)?)
            }
            Term::Membership(value, options, negated) => {
                Term::Membership(lift(value)?, options.clone(), *negated)
            }
            Term::IsNull(value, negated) => Term::IsNull(lift(value)?, *negated),
            Term::Not(value) => Term::Not(lift(value)?),
            Term::Binary(left, op, right) => Term::Binary(lift(left)?, op, lift(right)?),
            value => value.clone(),
        };
        Ok(Self {
            kind: self.kind,
            term,
        })
    }
}

impl Window {
    pub(super) fn render(&self, d: Dialect) -> Result<String> {
        if d == Dialect::Snowflake
            && self.name == "NTH_VALUE"
            && matches!(
                self.arguments.get(1).map(|e| &e.term),
                Some(Term::Integer(1001..))
            )
        {
            return Err("Snowflake NTH_VALUE accepts positions up to 1,000.");
        }
        let mut over = String::from(" OVER (");
        for (i, key) in self.partition.iter().enumerate() {
            over.push_str(if i == 0 { "PARTITION BY " } else { ", " });
            over.push_str(&key.key(d)?);
            check_size(over.len())?;
        }
        if !self.partition.is_empty() && !self.order.is_empty() {
            over.push(' ');
        }
        let frame = match &self.frame {
            Some(frame) => Some(frame.sql(d, &self.order)?),
            None => None,
        };
        let aggregate = matches!(self.name, "COUNT" | "SUM" | "MIN" | "MAX");
        for (i, item) in self.order.iter().enumerate() {
            over.push_str(if i == 0 { "ORDER BY " } else { ", " });
            let key = item.expr.key(d)?;
            // BigQuery puts NULLs first for ASC and last for DESC. In a RANGE frame, written or
            // not, it takes no other place for them, so move them without a NULLS clause. SQLGlot
            // 30.41.0 says the same of every frame of an aggregate, so none has the clause.
            let moved = d == Dialect::BigQuery && item.descending == item.nulls_first;
            let (way, back) = if item.descending {
                ("DESC", "ASC")
            } else {
                ("ASC", "DESC")
            };
            match &frame {
                // This frame takes one numeric key.
                Some(Some(text)) if moved && text.starts_with("RANGE") => {
                    over.push_str(&format!("-CAST({key} AS NUMERIC) {back}"));
                }
                Some(text) if moved && (text.is_none() || aggregate) => {
                    let null = format!("({} IS NULL)", item.expr.render(d)?);
                    over.push_str(&format!("{null} {way}, {key} {way}"));
                }
                _ => {
                    over.push_str(&key);
                    item.direction(&mut over);
                }
            }
            check_size(over.len())?;
        }
        if let Some(Some(text)) = frame {
            over.push(' ');
            over.push_str(&text);
        }
        over.push(')');
        let args = self
            .arguments
            .iter()
            .map(|a| a.render(d))
            .collect::<Result<Vec<_>>>()?;
        let name = self.name;
        match (name, args.as_slice()) {
            ("COUNT", []) => Ok(format!("COUNT(*){over}")),
            ("SUM", [value]) => Ok(d.integer_sum(value, &over)),
            // Redshift has no third argument. A second read of a non-null
            // marker distinguishes a missing row from a row whose value is NULL.
            ("LAG" | "LEAD", [v, n, fallback]) if d == Dialect::Redshift => Ok(format!(
                "(CASE WHEN {name}(1, {n}){over} IS NULL THEN {fallback} ELSE {name}({v}, {n}){over} END)"
            )),
            _ => Ok(format!("{name}({}){over}", args.join(", "))),
        }
    }
}

impl Select {
    /// Trino sorts anew for some windows of one SELECT, also where all of them name one order, and
    /// takes the rows that tie in it as they come. The other targets promise nothing better, so
    /// one window of the SQL at most can depend on them. Snowflake's integer total writes its window
    /// twice, but the second one only tests the range.
    pub(super) fn check_ties(&self, d: Dialect) -> Result<()> {
        let mut tied = (self.columns.iter()).filter_map(|(_, value)| match &value.term {
            Term::Window(window) if window.tied => Some(window),
            _ => None,
        });
        let first = tied.next();
        if tied.next().is_some() {
            return Err(
                "Each window of a warehouse query may take the rows that tie in an order of its own. End the orders of these windows with a unique key, or number the rows in an earlier relation and order by that number.",
            );
        }
        // See the two windows that `Window::render` writes for a default.
        if d == Dialect::Redshift && first.is_some_and(|window| window.arguments.len() == 3) {
            return Err(
                "On Redshift the default of lag or lead takes a second window, which may take the rows that tie in another order. End the order with a unique key, or number the rows in an earlier relation and order by that number.",
            );
        }
        Ok(())
    }

    /// Filter after the windows and before DISTINCT, ORDER BY and LIMIT.
    /// Internal names cannot shadow a physical column or a user's output.
    pub fn qualify(mut self, predicate: Option<Expr>) -> Result<Self> {
        // A text order needs the byte key of the window result, not the
        // projected ordinal (which would use the session collation).
        if predicate.is_none()
            && !self
                .order
                .iter()
                .any(|o| o.expr.kind == Kind::Text && matches!(o.expr.term, Term::Window(_)))
        {
            return Ok(self);
        }
        let mut columns = Vec::with_capacity(self.columns.len());
        for (i, (name, value)) in self.columns.iter_mut().enumerate() {
            let public = std::mem::replace(name, format!("v{i}"));
            columns.push((public, Expr::column(value.kind, 0, name)));
        }
        let filter = predicate
            .map(|test| test.above(&mut self.columns))
            .transpose()?;
        let mut order = std::mem::take(&mut self.order);
        for key in &mut order {
            key.expr = key.expr.above(&mut self.columns)?;
        }
        let limit = self.limit.take();
        let distinct = std::mem::take(&mut self.distinct);
        Ok(Self {
            from: Input::Subquery(Box::new(self)),
            joins: Vec::new(),
            filter,
            group: Vec::new(),
            having: None,
            columns,
            distinct,
            order,
            limit,
        })
    }
}
