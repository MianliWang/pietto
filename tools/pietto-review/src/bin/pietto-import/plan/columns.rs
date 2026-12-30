//! Only resolve names we can place in one FROM scope. Losing a predicate,
//! a lock or a nested read forces the whole statement back to manual analysis.
use pietto_import::convert::{plain_table, select_only, value_function};
use pietto_import::parse::preserve_tokens;
use sqlparser::ast::{
    Expr, GroupByExpr, Ident, JoinConstraint, JoinOperator, Query, SelectItem, TableFactor, Value,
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
    if q.order_by.is_some()
        || !matches!(&s.group_by,GroupByExpr::Expressions(v,m) if v.is_empty()&&m.is_empty())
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
    for item in &s.projection {
        match item {
            SelectItem::UnnamedExpr(expr) | SelectItem::ExprWithAlias { expr, .. } => {
                scope.read(expr)?
            }
            _ => return None,
        }
    }
    preserve_tokens(sql, q, dialect).ok()?;
    // Keep every occurrence in the report. The manifest itself lists each
    // physical column only once.
    Some(scope.columns)
}
