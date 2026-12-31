//! A small, explicit T-SQL report language. Never print a subtree as target SQL.
//! The ordinary target importer binds the rendered text again and checks its own
//! rules, including the order proof required for a LIMIT.
use sqlparser::ast::{
    BinaryOperator, Distinct, DuplicateTreatment, Expr, Function, FunctionArg, FunctionArgExpr,
    FunctionArguments, GroupByExpr, Ident, InTarget, JoinConstraint, JoinOperator, OrderByExpr,
    OrderByKind, OrderBySort, Query, SelectItem, Spanned, TableFactor, TableWithJoins, Top,
    TopQuantity, UnaryOperator, Value,
};
use sqlparser::tokenizer::Span;

use super::{Change, Translation};
use crate::convert::{Field, Source, logical, plain_table, value_function};
use crate::parse;
use crate::refusal::{At, Located, Refusal, clauses, expression};

const UNSUPPORTED: &str = "sql_unsupported";

pub(super) fn translate(
    sql: &str,
    target: &str,
    database: &str,
    sources: &[Source],
) -> Located<Translation> {
    if !matches!(target, "postgres" | "mysql" | "duckdb" | "sqlite") {
        return Err("sql_dialect".into());
    }
    parse::parsed(sql, "tsql", |statements| {
        let query = parse::only(statements)?;
        let mut report = Report {
            target,
            database,
            sources,
            bindings: Vec::new(),
            changes: Vec::new(),
        };
        let text = report
            .select(query, sql)
            .map_err(|r| r.found_in(sql, "tsql").at_span(query.span(), "SELECT"))?;
        parse::check_spaces(sql, "tsql")?;
        parse::check_tokens(sql, query, "tsql", true).at(query, "SQL text")?;
        if text.len() > parse::SQL_BYTES {
            return Err("sql_limit").at(query, "normalized SQL over 64 KiB");
        }
        // FROM is bound before SELECT. Review the changes in the author's order.
        report.changes.sort_by_key(|c| c.span.start);
        Ok(Translation {
            sql: text,
            changes: report.changes,
        })
    })
}

struct Report<'a> {
    target: &'a str,
    database: &'a str,
    sources: &'a [Source],
    bindings: Vec<(String, &'a Source)>,
    changes: Vec<Change>,
}

// A column of another type can be carried through or tested for NULL.
// Comparing even two text columns would assume collation and padding rules.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Integer,
    Other,
}

struct Output<'a> {
    name: &'a str,
    kind: Kind,
    key: Option<String>,
}

impl Report<'_> {
    fn change(&mut self, rule: &'static str, construct: &'static str, span: Span) {
        self.changes.push(Change {
            rule,
            construct,
            span,
        });
    }

    fn select(&mut self, query: &Query, sql: &str) -> Located<String> {
        if let Some(with) = &query.with {
            return Err(UNSUPPORTED).at(with, "WITH");
        }
        let s = query
            .body
            .as_select()
            .ok_or(UNSUPPORTED)
            .at(query, "query body")?;
        if let Some((name, span)) = clauses(query).into_iter().find(|(name, _)| *name != "TOP") {
            return Err(Refusal::from(UNSUPPORTED).at_span(span, name));
        }
        if query.limit_clause.is_some() || query.fetch.is_some() {
            return Err(UNSUPPORTED).at(query, "row limit");
        }
        let distinct = match s.distinct {
            None => false,
            Some(Distinct::Distinct) => true,
            _ => return Err(UNSUPPORTED).at(s, "DISTINCT"),
        };
        let limit = if let Some(top) = &s.top {
            let span = parse::place_of_words(sql, "tsql", "TOP").ok_or(UNSUPPORTED)?;
            let n = top_count(top)
                .filter(|_| query.order_by.is_some() && !(distinct && s.top_before_distinct))
                .ok_or_else(|| Refusal::from(UNSUPPORTED).at_span(span, "TOP"))?;
            self.change("top_limit", "TOP", span);
            format!(" LIMIT {n}")
        } else {
            String::new()
        };

        let [from] = s.from.as_slice() else {
            return Err(UNSUPPORTED).at(s, "FROM");
        };
        let tables = self.tables(from)?;
        let mut items = Vec::new();
        let mut outputs: Vec<Output<'_>> = Vec::new();
        for item in &s.projection {
            let (expr, alias) = match item {
                SelectItem::UnnamedExpr(expr) => (expr, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(alias)),
                SelectItem::Wildcard(_) | SelectItem::QualifiedWildcard(_, _) => {
                    return Err("sql_star").at(item, "*");
                }
                _ => return Err(UNSUPPORTED).at(item, "SELECT item"),
            };
            let (mut text, kind) = self.computed(expr, true)?;
            let key = self.sort_key(expr)?;
            if distinct && kind != Kind::Integer {
                return Err(UNSUPPORTED).at(expr, "DISTINCT on a non-integer");
            }
            let label = match alias {
                Some(id) => {
                    text.push_str(" AS ");
                    text.push_str(&self.identifier(id)?);
                    if id.span.start < expr.span().start {
                        return Err(UNSUPPORTED).at_name(id, "label before its value");
                    }
                    id
                }
                None => match expr {
                    Expr::Identifier(id) => id,
                    Expr::CompoundIdentifier(path) => path.last().ok_or(UNSUPPORTED)?,
                    _ => return Err(UNSUPPORTED).at(expr, "expression without an alias"),
                },
            };
            if outputs
                .iter()
                .any(|o| o.name.eq_ignore_ascii_case(&label.value))
            {
                return Err(UNSUPPORTED).at_name(label, "duplicate output label");
            }
            outputs.push(Output {
                name: &label.value,
                kind,
                key,
            });
            items.push(text);
        }
        let prefix = if distinct {
            "SELECT DISTINCT"
        } else {
            "SELECT"
        };
        let mut text = format!("{prefix} {} FROM {tables}", items.join(", "));
        if let Some(test) = &s.selection {
            text.push_str(" WHERE ");
            text.push_str(&self.test(test, false)?);
        }
        match &s.group_by {
            GroupByExpr::Expressions(keys, modifiers) if modifiers.is_empty() => {
                if !keys.is_empty() {
                    let mut fields = Vec::new();
                    for key in keys {
                        if !matches!(key, Expr::Identifier(_) | Expr::CompoundIdentifier(_)) {
                            return Err(UNSUPPORTED).at(key, "GROUP BY");
                        }
                        fields.push(self.integer(key, false)?);
                    }
                    text.push_str(" GROUP BY ");
                    text.push_str(&fields.join(", "));
                }
            }
            _ => return Err(UNSUPPORTED).at(&s.group_by, "GROUP BY"),
        }
        if let Some(test) = &s.having {
            text.push_str(" HAVING ");
            text.push_str(&self.test(test, true)?);
        }
        if let Some(order) = &query.order_by {
            let OrderByKind::Expressions(keys) = &order.kind else {
                return Err(UNSUPPORTED).at(order, "ORDER BY");
            };
            if order.interpolate.is_some() || keys.is_empty() {
                return Err(UNSUPPORTED).at(order, "ORDER BY");
            }
            let mut seen = std::collections::BTreeSet::new();
            let mut terms = Vec::new();
            for item in keys {
                let (term, key) = self.order(item, &outputs)?;
                if distinct && !outputs.iter().any(|o| o.key.as_ref() == Some(&key)) {
                    return Err(UNSUPPORTED).at(item, "ORDER BY outside DISTINCT outputs");
                }
                if !seen.insert(key) {
                    return Err(UNSUPPORTED).at(item, "duplicate ORDER BY key");
                }
                terms.push(term);
            }
            text.push_str(" ORDER BY ");
            text.push_str(&terms.join(", "));
        }
        text.push_str(&limit);
        Ok(text)
    }

    fn identifier(&mut self, id: &Ident) -> Located<String> {
        let name = parse::name(&id.value).at_name(id, "identifier")?;
        match id.quote_style {
            Some('[') => {}
            None if !value_function(id) && !reserved(name) => {}
            _ => return Err("sql_identifier").at_name(id, "identifier"),
        }
        self.change("identifier_quote", "identifier", id.span);
        let q = if self.target == "mysql" { '`' } else { '"' };
        Ok(format!("{q}{name}{q}"))
    }

    fn table(&mut self, factor: &TableFactor) -> Located<String> {
        if let TableFactor::Table { with_hints, .. } = factor
            && let Some(hint) = with_hints.first()
        {
            return Err(UNSUPPORTED).at(hint, "table hint");
        }
        let (name, alias) = plain_table(factor).at(factor, "table")?;
        let parts = name
            .0
            .iter()
            .map(|p| p.as_ident().ok_or("sql_identifier"))
            .collect::<Result<Vec<_>, _>>()
            .at(name, "table")?;
        let (namespace, relation, mut text) = match (self.target, parts.as_slice()) {
            ("postgres" | "mysql", [schema, table]) => {
                if self.target == "mysql" && schema.value != self.database {
                    return Err("sql_other_database").at_name(schema, "database");
                }
                (
                    schema.value.as_str(),
                    *table,
                    format!("{}.{}", self.identifier(schema)?, self.identifier(table)?),
                )
            }
            ("sqlite" | "duckdb", [table]) => (self.database, *table, self.identifier(table)?),
            _ => return Err("sql_source").at(name, "table"),
        };
        let mut found = self.sources.iter().filter(|s| {
            s.namespace.eq_ignore_ascii_case(namespace)
                && s.relation.eq_ignore_ascii_case(&relation.value)
        });
        let source = found.next().ok_or("sql_source").at(name, "table")?;
        if found.next().is_some() {
            return Err("sql_table_twice").at(name, "table");
        }
        if source.namespace != namespace || source.relation != relation.value {
            return Err("sql_source").at(name, "table");
        }
        let qualifier = if let Some(alias) = alias {
            if !alias.columns.is_empty() || alias.at.is_some() {
                return Err(UNSUPPORTED).at(alias, "table alias");
            }
            text.push_str(" AS ");
            text.push_str(&self.identifier(&alias.name)?);
            &alias.name
        } else {
            relation
        };
        if self
            .bindings
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(&qualifier.value))
        {
            return Err("sql_alias_taken").at_name(qualifier, "table alias");
        }
        self.bindings.push((qualifier.value.clone(), source));
        Ok(text)
    }

    fn tables(&mut self, from: &TableWithJoins) -> Located<String> {
        let mut text = self.table(&from.relation)?;
        for join in &from.joins {
            if join.global {
                return Err(UNSUPPORTED).at(join, "GLOBAL JOIN");
            }
            let (op, constraint) = match &join.join_operator {
                JoinOperator::Join(c) | JoinOperator::Inner(c) => (" JOIN ", c),
                JoinOperator::Left(c) | JoinOperator::LeftOuter(c) => (" LEFT JOIN ", c),
                JoinOperator::Right(c) | JoinOperator::RightOuter(c) => (" RIGHT JOIN ", c),
                // MySQL refuses the longer form and reads the shorter one as an inner join.
                JoinOperator::FullOuter(c) if self.target == "mysql" => (" FULL OUTER JOIN ", c),
                JoinOperator::FullOuter(c) => (" FULL JOIN ", c),
                _ => return Err(UNSUPPORTED).at(join, "JOIN"),
            };
            let JoinConstraint::On(test) = constraint else {
                return Err(UNSUPPORTED).at(join, "JOIN condition");
            };
            text.push_str(op);
            text.push_str(&self.table(&join.relation)?);
            text.push_str(" ON ");
            text.push_str(&self.test(test, false)?);
        }
        Ok(text)
    }

    fn column(&mut self, id: &Ident, qualifier: Option<&Ident>) -> Located<(String, Kind)> {
        let name = self.identifier(id)?;
        let text = match qualifier {
            Some(q) => format!("{}.{name}", self.identifier(q)?),
            None => name,
        };
        let (_, field) = self.bound(id, qualifier)?;
        let kind = if logical(field, self.target) == Some("Int")
            && field.decimal.is_none()
            && !field.passed_on()
        {
            Kind::Integer
        } else {
            Kind::Other
        };
        Ok((text, kind))
    }

    fn bound(&self, id: &Ident, qualifier: Option<&Ident>) -> Located<(&str, &Field)> {
        if let Some(q) = qualifier
            && !self.bindings.iter().any(|(name, _)| *name == q.value)
        {
            return Err("tsql_alias").at_name(q, "table alias");
        }
        let mut found = None;
        for (name, source) in &self.bindings {
            if qualifier.is_some_and(|q| q.value != *name) {
                continue;
            }
            let hidden = source
                .left_out
                .iter()
                .flatten()
                .filter(|(col, _)| col.eq_ignore_ascii_case(&id.value))
                .map(|_| None);
            let mut matches = source
                .fields
                .iter()
                .filter(|field| field.column.eq_ignore_ascii_case(&id.value))
                .map(Some)
                .chain(hidden);
            let Some(field) = matches.next() else {
                continue;
            };
            if matches.next().is_some() {
                return Err("tsql_column_case").at_name(id, "column");
            }
            if found.replace((name.as_str(), field)).is_some() {
                return Err("sql_ambiguous").at_name(id, "column");
            }
        }
        match found {
            Some((name, Some(field))) if field.column == id.value => Ok((name, field)),
            _ => Err("sql_column").at_name(id, "column"),
        }
    }

    // One searched CASE in an output or an aggregate argument. Conditions
    // read rows and the integral arms do not invoke string conversion.
    fn computed(&mut self, expr: &Expr, aggregates: bool) -> Located<(String, Kind)> {
        let Expr::Case {
            operand: None,
            conditions,
            else_result,
            ..
        } = expr
        else {
            return self.value(expr, aggregates);
        };
        if conditions.is_empty() {
            return Err(UNSUPPORTED).at(expr, "CASE");
        }
        let mut text = String::from("CASE");
        for when in conditions {
            text.push_str(" WHEN ");
            text.push_str(&self.test(&when.condition, false)?);
            text.push_str(" THEN ");
            text.push_str(&self.integer(&when.result, false)?);
        }
        if let Some(other) = else_result {
            text.push_str(" ELSE ");
            if matches!(other.as_ref(), Expr::Value(v) if v.value == Value::Null) {
                text.push_str("NULL");
            } else {
                text.push_str(&self.integer(other, false)?);
            }
        }
        text.push_str(" END");
        Ok((text, Kind::Integer))
    }

    fn value(&mut self, expr: &Expr, aggregates: bool) -> Located<(String, Kind)> {
        match expr {
            Expr::Identifier(id) => self.column(id, None),
            Expr::CompoundIdentifier(path) => match path.as_slice() {
                [q, id] => self.column(id, Some(q)),
                _ => Err(UNSUPPORTED).at(expr, "column path"),
            },
            Expr::Nested(inner) => {
                let (text, kind) = self.value(inner, aggregates)?;
                Ok((format!("({text})"), kind))
            }
            Expr::Function(f) if aggregates => self.aggregate(f).at(expr, "aggregate"),
            Expr::Value(_)
            | Expr::UnaryOp {
                op: UnaryOperator::Minus,
                ..
            } => {
                let n = literal(expr)
                    .ok_or(UNSUPPORTED)
                    .at(expr, expression(expr))?;
                self.change("int_literal", "integer literal", expr.span());
                Ok((n.to_string(), Kind::Integer))
            }
            _ => Err(UNSUPPORTED).at(expr, expression(expr)),
        }
    }

    fn integer(&mut self, expr: &Expr, aggregates: bool) -> Located<String> {
        let (text, kind) = self.value(expr, aggregates)?;
        if kind != Kind::Integer {
            return Err(UNSUPPORTED).at(expr, "non-integer operand");
        }
        Ok(text)
    }

    fn aggregate(&mut self, f: &Function) -> Located<(String, Kind)> {
        let [name] = f.name.0.as_slice() else {
            return Err(UNSUPPORTED.into());
        };
        let id = name.as_ident().ok_or(UNSUPPORTED)?;
        let FunctionArguments::List(args) = &f.args else {
            return Err(UNSUPPORTED.into());
        };
        if id.quote_style.is_some()
            || f.uses_odbc_syntax
            || f.parameters != FunctionArguments::None
            || f.filter.is_some()
            || f.null_treatment.is_some()
            || f.over.is_some()
            || !f.within_group.is_empty()
            || !args.clauses.is_empty()
        {
            return Err(UNSUPPORTED.into());
        }
        let name = id.value.to_ascii_uppercase();
        let function = match name.as_str() {
            "COUNT_BIG" => {
                self.change("count_big", "COUNT_BIG", id.span);
                "COUNT"
            }
            "COUNT" | "SUM" => {
                self.change("aggregate_range", "aggregate", id.span);
                name.as_str()
            }
            "MIN" | "MAX" => name.as_str(),
            _ => return Err(UNSUPPORTED).at_name(id, "function"),
        };
        let distinct = match args.duplicate_treatment {
            None => "",
            Some(DuplicateTreatment::Distinct) => "DISTINCT ",
            _ => return Err(UNSUPPORTED.into()),
        };
        let arg = match args.args.as_slice() {
            [FunctionArg::Unnamed(FunctionArgExpr::Wildcard)]
                if function == "COUNT" && distinct.is_empty() =>
            {
                "*".to_owned()
            }
            [FunctionArg::Unnamed(FunctionArgExpr::Expr(expr))] => {
                let (text, kind) = self.computed(expr, false)?;
                if kind != Kind::Integer && (function != "COUNT" || !distinct.is_empty()) {
                    return Err(UNSUPPORTED).at(expr, "non-integer aggregate argument");
                }
                text
            }
            _ => return Err(UNSUPPORTED.into()),
        };
        Ok((format!("{function}({distinct}{arg})"), Kind::Integer))
    }

    fn test(&mut self, expr: &Expr, aggregates: bool) -> Located<String> {
        let negation = |negated: bool| if negated { "NOT " } else { "" };
        match expr {
            Expr::Nested(inner) => Ok(format!("({})", self.test(inner, aggregates)?)),
            Expr::UnaryOp {
                op: UnaryOperator::Not,
                expr,
            } => Ok(format!("NOT ({})", self.test(expr, aggregates)?)),
            Expr::BinaryOp { left, op, right } => {
                use BinaryOperator::*;
                match op {
                    // Explicit parentheses are Nested nodes. AND precedes OR
                    // on every target. Do not turn a flat list into deep SQL.
                    And | Or => Ok(format!(
                        "{} {op} {}",
                        self.test(left, aggregates)?,
                        self.test(right, aggregates)?
                    )),
                    Eq | NotEq | Gt | GtEq | Lt | LtEq => Ok(format!(
                        "{} {op} {}",
                        self.integer(left, aggregates)?,
                        self.integer(right, aggregates)?
                    )),
                    _ => Err(UNSUPPORTED).at(expr, "operator"),
                }
            }
            Expr::IsNull(inner) | Expr::IsNotNull(inner) => {
                let (text, _) = self.value(inner, aggregates)?;
                let not = negation(matches!(expr, Expr::IsNotNull(_)));
                Ok(format!("{text} IS {not}NULL"))
            }
            Expr::Between {
                expr,
                negated,
                low,
                high,
            } => {
                let field = self.integer(expr, aggregates)?;
                let low = self.integer(low, aggregates)?;
                let high = self.integer(high, aggregates)?;
                Ok(format!(
                    "{field} {}BETWEEN {low} AND {high}",
                    negation(*negated)
                ))
            }
            Expr::In {
                expr,
                negated,
                target: InTarget::List(list),
                global: false,
            } if !list.is_empty() => {
                let field = self.integer(expr, aggregates)?;
                let values = list
                    .iter()
                    .map(|item| self.integer(item, aggregates))
                    .collect::<Located<Vec<_>>>()?;
                Ok(format!(
                    "{field} {}IN ({})",
                    negation(*negated),
                    values.join(", ")
                ))
            }
            _ => Err(UNSUPPORTED).at(expr, expression(expr)),
        }
    }

    // An ordinal, a label and a qualified or unqualified reference can
    // denote the same sort key. Keep the binding of each side of a self-join.
    // Use the source function even when two names normalize to COUNT. CASE
    // can be projected, but has no sort identity in this subset.
    fn sort_key(&self, expr: &Expr) -> Located<Option<String>> {
        let inner = bare(expr);
        let (name, field) = match inner {
            Expr::Identifier(id) => self.bound(id, None)?,
            Expr::CompoundIdentifier(path) => {
                let [q, id] = path.as_slice() else {
                    return Err(UNSUPPORTED).at(inner, "column path");
                };
                self.bound(id, Some(q))?
            }
            Expr::Function(f) => {
                let ([name], FunctionArguments::List(args)) = (f.name.0.as_slice(), &f.args) else {
                    return Err(UNSUPPORTED).at(inner, "aggregate");
                };
                let name = name
                    .as_ident()
                    .ok_or(UNSUPPORTED)?
                    .value
                    .to_ascii_uppercase();
                let distinct = if args.duplicate_treatment.is_some() {
                    "DISTINCT "
                } else {
                    ""
                };
                let argument = match args.args.as_slice() {
                    [FunctionArg::Unnamed(FunctionArgExpr::Wildcard)] => Some("*".to_owned()),
                    [FunctionArg::Unnamed(FunctionArgExpr::Expr(arg))] => self.sort_key(arg)?,
                    _ => return Err(UNSUPPORTED).at(inner, "aggregate"),
                };
                return Ok(argument.map(|a| format!("{name}({distinct}{a})")));
            }
            _ => return Ok(literal(inner).map(|n| n.to_string())),
        };
        Ok(Some(format!("{name}.{}", field.column)))
    }

    fn order(&mut self, item: &OrderByExpr, outputs: &[Output<'_>]) -> Located<(String, String)> {
        if item.options.nulls_first.is_some() || item.with_fill.is_some() {
            return Err(UNSUPPORTED).at(item, "ORDER BY");
        }
        let desc = match item.options.sort {
            Some(OrderBySort::Desc) => true,
            Some(OrderBySort::Asc) | None => false,
            _ => return Err(UNSUPPORTED).at(item, "ORDER BY"),
        };
        let expr = &item.expr;
        let label = match expr {
            Expr::Identifier(id) => outputs
                .iter()
                .find(|o| o.name.eq_ignore_ascii_case(&id.value)),
            _ => None,
        };
        let (key, identity) = match (expr, label) {
            (Expr::Identifier(id), Some(output)) => {
                if output.name != id.value || output.kind != Kind::Integer {
                    return Err(UNSUPPORTED).at(expr, "ORDER BY label");
                }
                (self.identifier(id)?, output.key.clone())
            }
            (Expr::Identifier(_) | Expr::CompoundIdentifier(_) | Expr::Function(_), _) => {
                let text = self.integer(expr, true)?;
                let key = self.sort_key(expr)?;
                (text, key)
            }
            (Expr::Value(_), _) => {
                let found = literal(expr).and_then(|n| {
                    let output = outputs.get(usize::try_from(n).ok()?.checked_sub(1)?)?;
                    (output.kind == Kind::Integer).then_some((n, output))
                });
                let Some((n, output)) = found else {
                    return Err(UNSUPPORTED).at(expr, "ORDER BY position");
                };
                // A position is no value that the target holds in another type.
                (n.to_string(), output.key.clone())
            }
            _ => return Err(UNSUPPORTED).at(expr, "ORDER BY"),
        };
        let identity = identity
            .ok_or(UNSUPPORTED)
            .at(expr, "ORDER BY expression")?;
        // T-SQL orders NULL below non-NULL in either direction. PostgreSQL
        // orders it above non-NULL and DuckDB has a configurable default.
        let direction = if desc { " DESC" } else { " ASC" };
        let nulls = match (self.target, desc) {
            ("postgres" | "duckdb", false) => " NULLS FIRST",
            ("postgres" | "duckdb", true) => " NULLS LAST",
            _ => "",
        };
        self.change("null_placement", "ORDER BY", expr.span());
        Ok((format!("{key}{direction}{nulls}"), identity))
    }
}

fn bare(mut expr: &Expr) -> &Expr {
    while let Expr::Nested(inner) = expr {
        expr = inner;
    }
    expr
}

// A larger unsigned token has decimal type in T-SQL, even when prefixed by '-'.
fn literal(expr: &Expr) -> Option<i32> {
    let (value, sign) = match expr {
        Expr::Value(value) => (value, 1),
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => match expr.as_ref() {
            Expr::Value(value) => (value, -1),
            _ => return None,
        },
        _ => return None,
    };
    match &value.value {
        Value::Number(n, false) if n.bytes().all(|b| b.is_ascii_digit()) => {
            n.parse::<i32>().ok().map(|n| n * sign)
        }
        _ => None,
    }
}

fn top_count(top: &Top) -> Option<i32> {
    if top.percent || top.with_ties {
        return None;
    }
    let count = match top.quantity.as_ref()? {
        TopQuantity::Expr(expr) => literal(expr)?,
        TopQuantity::Constant(n) => i32::try_from(*n).ok()?,
    };
    (count > 0).then_some(count)
}

// Require brackets for SQL keywords apart from ordinary report names.
// The shared keyword table misses some SQL Server statement and hint words.
fn reserved(name: &str) -> bool {
    const EXTRA: &str = "BREAK BULK CHECKPOINT CONTAINSTABLE DBCC DISK DISTRIBUTED DUMP ERRLVL EXIT
         FILLFACTOR FREETEXT FREETEXTTABLE GOTO HOLDLOCK IDENTITYCOL LINENO NOCHECK NOLOCK
         NONCLUSTERED OPENDATASOURCE OPENQUERY OPENROWSET OPENXML READPAST READTEXT
         READUNCOMMITTED RECONFIGURE RESTORE REVERT ROWCOUNT ROWGUIDCOL ROWLOCK SAVE
         SECURITYAUDIT SEMANTICKEYPHRASETABLE SEMANTICSIMILARITYDETAILSTABLE
         SEMANTICSIMILARITYTABLE SETUSER SHUTDOWN TABLOCK TABLOCKX TEXTSIZE TSEQUAL
         UPDATETEXT UPDLOCK WRITETEXT XLOCK";
    let word = name.to_ascii_uppercase();
    match word.as_str() {
        "ID" | "LINES" | "NAME" | "REGION" | "YEAR" | "MONTH" | "DAY" | "DATE" | "VALUE"
        | "STATUS" | "COUNT" | "SUM" | "MIN" | "MAX" | "TYPE" | "NOTE" => false,
        other => {
            sqlparser::keywords::ALL_KEYWORDS
                .binary_search(&other)
                .is_ok()
                || EXTRA.split_ascii_whitespace().any(|s| s == other)
        }
    }
}

#[cfg(test)]
mod tests;
