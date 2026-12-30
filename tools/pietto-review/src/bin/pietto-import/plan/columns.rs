//! Only resolve names we can place in one FROM scope. Losing a predicate,
//! a lock or a nested read forces the whole statement back to manual analysis.
use pietto_import::convert::{plain_table, select_only, value_function};
use pietto_import::parse::preserve_tokens;
use sqlparser::ast::{
    Expr, FunctionArg, FunctionArgExpr, FunctionArguments, GroupByExpr, Ident, JoinConstraint,
    JoinOperator, OrderByExpr, OrderByKind, OrderBySort, Query, SelectItem, TableFactor,
    UnaryOperator, Value,
};

#[derive(Default)]
struct Scope<'a> {
    dialect: &'a str,
    aliases: Vec<String>,
    columns: Vec<Vec<String>>,
}

pub(super) fn simple(id: &Ident) -> Option<String> {
    // Avoid applying one engine's identifier-folding rule to another.
    let s = &id.value;
    (id.quote_style.is_none()
        && s.len() <= 63
        && !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c == b'_' || c.is_ascii_digit()))
    .then(|| s.clone())
}

pub(super) fn integer(e: &Expr) -> Option<i64> {
    let (sign, number) = match e {
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => (-1, expr.as_ref()),
        Expr::UnaryOp {
            op: UnaryOperator::Plus,
            expr,
        } => (1, expr.as_ref()),
        _ => (1, e),
    };
    let Expr::Value(v) = number else { return None };
    let Value::Number(s, false) = &v.value else {
        return None;
    };
    i64::try_from(sign * i128::from(s.parse::<u64>().ok()?)).ok()
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Aggregate {
    Count,
    Min,
    Max,
    Sum,
}

/// The only wildcard with no hidden column reads is COUNT(*).
pub(super) fn aggregate(expr: &Expr) -> Option<(Aggregate, Option<&Expr>)> {
    let Expr::Function(f) = expr else { return None };
    let FunctionArguments::List(args) = &f.args else {
        return None;
    };
    if f.uses_odbc_syntax
        || !matches!(f.parameters, FunctionArguments::None)
        || !f.within_group.is_empty()
        || f.filter.is_some()
        || f.over.is_some()
        || f.null_treatment.is_some()
        || !args.clauses.is_empty()
        || args.duplicate_treatment.is_some()
    {
        return None;
    }
    let op = match f.name.to_string().to_ascii_lowercase().as_str() {
        "count" => Aggregate::Count,
        "sum" => Aggregate::Sum,
        "min" => Aggregate::Min,
        "max" => Aggregate::Max,
        _ => return None,
    };
    let [FunctionArg::Unnamed(arg)] = args.args.as_slice() else {
        return None;
    };
    match arg {
        FunctionArgExpr::Wildcard if op == Aggregate::Count => Some((op, None)),
        FunctionArgExpr::Expr(e @ Expr::CompoundIdentifier(_)) => Some((op, Some(e))),
        _ => None,
    }
}

/// Bind an ORDER BY key to an output slot. An alias or ordinal causes no
/// additional source read. Refuse ambiguous labels and hidden sort keys.
fn order_slot(e: &Expr, items: &[SelectItem]) -> Option<usize> {
    match e {
        Expr::Value(_) => usize::try_from(integer(e)?)
            .ok()?
            .checked_sub(1)
            .filter(|i| *i < items.len()),
        Expr::CompoundIdentifier(_) => items.iter().position(|item| {
            matches!(item,
            SelectItem::UnnamedExpr(x) | SelectItem::ExprWithAlias { expr: x, .. } if x == e)
        }),
        Expr::Identifier(id) => {
            let name = simple(id)?;
            let mut found = None;
            for (i, item) in items.iter().enumerate() {
                let label = match item {
                    SelectItem::ExprWithAlias { alias, .. } => alias,
                    SelectItem::UnnamedExpr(Expr::CompoundIdentifier(ids)) => ids.last()?,
                    _ => return None,
                };
                if simple(label)? != name {
                    continue;
                }
                if found.is_some() || !matches!(item, SelectItem::ExprWithAlias { .. }) {
                    return None;
                }
                found = Some(i);
            }
            found
        }
        _ => None,
    }
}

pub(super) fn ordering(q: &Query) -> Option<Vec<(usize, &OrderByExpr)>> {
    let Some(order) = &q.order_by else {
        return Some(Vec::new());
    };
    let OrderByKind::Expressions(keys) = &order.kind else {
        return None;
    };
    if order.interpolate.is_some() || keys.len() > 16 {
        return None;
    }
    let items = &q.body.as_select()?.projection;
    keys.iter()
        .map(|key| {
            if key.with_fill.is_some() || matches!(key.options.sort, Some(OrderBySort::Using(_))) {
                return None;
            }
            Some((order_slot(&key.expr, items)?, key))
        })
        .collect()
}

impl Scope<'_> {
    fn add(&mut self, table: &TableFactor) -> Option<()> {
        let (name, alias) = plain_table(table).ok()?;
        let parts = name
            .0
            .iter()
            .map(|p| simple(p.as_ident()?))
            .collect::<Option<Vec<_>>>()?;
        if parts.len() != 2 {
            return None;
        }
        let key = match alias {
            Some(a) if a.columns.is_empty() && a.at.is_none() => simple(&a.name)?,
            None => parts.last()?.clone(),
            _ => return None,
        };
        if self.aliases.contains(&key) {
            return None;
        }
        self.aliases.push(key);
        self.columns.push(vec![]);
        Some(())
    }

    fn read(&mut self, e: &Expr) -> Option<()> {
        let (index, id) = match e {
            Expr::Identifier(id) if self.aliases.len() == 1 && !value_function(id) => {
                // In MySQL these unqualified names read the clock even with a matching column.
                if self.dialect == "mysql"
                    && matches!(id.value.as_str(), "utc_date" | "utc_time" | "utc_timestamp")
                {
                    return None;
                }
                (0, id)
            }
            Expr::CompoundIdentifier(parts) => {
                let [alias, id] = parts.as_slice() else {
                    return None;
                };
                let name = simple(alias)?;
                (self.aliases.iter().position(|k| *k == name)?, id)
            }
            Expr::Nested(x) | Expr::IsNull(x) | Expr::IsNotNull(x) => return self.read(x),
            Expr::BinaryOp { left, right, .. } => {
                self.read(left)?;
                return self.read(right);
            }
            Expr::UnaryOp { .. } if self.dialect == "sqlite" && integer(e).is_some() => {
                return Some(());
            }
            // SQLite can resolve TRUE and FALSE as column names before treating them as literals.
            Expr::Value(v) if self.dialect == "sqlite" && matches!(v.value, Value::Boolean(_)) => {
                return None;
            }
            // ANSI_QUOTES changes a double-quoted string into an identifier.
            Expr::Value(v)
                if self.dialect == "mysql" && matches!(v.value, Value::DoubleQuotedString(_)) =>
            {
                return None;
            }
            Expr::Value(_) => return Some(()),
            _ => return None,
        };
        let name = simple(id)?;
        self.columns[index].push(name);
        Some(())
    }
}

pub(super) fn required(sql: &str, q: &Query, dialect: &str) -> Option<Vec<Vec<String>>> {
    let s = select_only(q).ok()?;
    let [from] = s.from.as_slice() else {
        return None;
    };
    let GroupByExpr::Expressions(groups, modifiers) = &s.group_by else {
        return None;
    };
    if !modifiers.is_empty()
        || (dialect != "sqlite" && (!groups.is_empty() || q.order_by.is_some()))
    {
        return None;
    }
    let mut scope = Scope {
        dialect,
        ..Scope::default()
    };
    scope.add(&from.relation)?;
    for j in &from.joins {
        use JoinOperator::*;
        if j.global {
            return None;
        }
        let (Join(c) | Inner(c) | Left(c) | LeftOuter(c) | Right(c) | RightOuter(c) | FullOuter(c)) =
            &j.join_operator
        else {
            return None;
        };
        let JoinConstraint::On(on) = c else {
            return None;
        };
        scope.add(&j.relation)?;
        scope.read(on)?;
    }
    if let Some(e) = &s.selection {
        scope.read(e)?;
    }
    for key in groups {
        if !matches!(key, Expr::CompoundIdentifier(_)) {
            return None;
        }
        scope.read(key)?;
    }
    for item in &s.projection {
        match item {
            SelectItem::ExprWithAlias {
                expr: e @ Expr::Function(_),
                ..
            } if dialect == "sqlite" => {
                if let (_, Some(arg)) = aggregate(e)? {
                    scope.read(arg)?;
                }
            }
            SelectItem::UnnamedExpr(expr) | SelectItem::ExprWithAlias { expr, .. } => {
                scope.read(expr)?
            }
            _ => return None,
        }
    }
    for (_, key) in ordering(q)? {
        if matches!(key.expr, Expr::CompoundIdentifier(_)) {
            scope.read(&key.expr)?;
        }
    }
    preserve_tokens(sql, q, dialect).ok()?;
    // Keep every occurrence in the report. The manifest itself lists each
    // physical column only once.
    Some(scope.columns)
}
