//! A refusal: its word, the construct that it names and its place in the SQL text. A function
//! that reads one node gives the word; its caller, which holds the node, adds the rest.
use sqlparser::ast::{
    Distinct, Expr, ForClause, Ident, InTarget, LockType, Query, SelectFlavor, SetExpr, Spanned,
    Value,
};
use sqlparser::tokenizer::Span;

use crate::parse::place_of_words;

/// Lines and columns start at 1; a column counts characters. `span` ends after the last one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub word: &'static str,
    pub construct: Option<&'static str>,
    pub span: Option<Span>,
    /// The part of the contract that the word is about, such as `source lines, field qty`.
    pub part: Option<String>,
    /// The source, by its place among those of the statement, whose table has the column.
    pub source: Option<usize>,
}

/// A result, or a refusal with its place.
pub type Located<T> = Result<T, Refusal>;

impl From<&'static str> for Refusal {
    fn from(word: &'static str) -> Self {
        Self {
            word,
            construct: None,
            span: None,
            part: None,
            source: None,
        }
    }
}

/// For a caller that reports one word: the review tools' words, which are fewer.
impl From<Refusal> for &'static str {
    fn from(refusal: Refusal) -> Self {
        match refusal.word {
            "sql_literal" | "sql_year" | "sql_padded" | "sql_units" | "sql_enum"
            | "sql_collation" | "sql_precedence" | "sql_star" | "sql_rounding" | "sql_double"
            | "sql_no_alias" | "sql_no_output" | "sql_sets" => "sql_unsupported",
            "dbt_table" | "sql_alias_taken" | "contract_binding" | "query_taken" => "sql_source",
            // Some engine reads a part of the comment as SQL.
            "sql_comment" => "sql_conditional_comment",
            "sql_other_database" => "sql_source",
            "contract_column"
            | "sql_open_numeric"
            | "sql_invalid_numeric"
            | "sql_column_left_out"
            | "sql_column_name"
            | "sql_column_open"
            | "sql_column_part"
            | "sql_value_part"
            | "sql_nearer"
            | "sql_label" => "sql_column",
            "sql_cte_taken" | "contract_name" | "query_name" => "sql_identifier",
            "parameter_taken" => "sql_parameters",
            word => word,
        }
    }
}

#[cfg(test)]
impl PartialEq<&str> for Refusal {
    fn eq(&self, word: &&str) -> bool {
        <&str>::from(self.clone()) == *word
    }
}

impl Refusal {
    pub(crate) fn at_span(mut self, span: Span, construct: &'static str) -> Self {
        self.construct = self.construct.or(Some(construct));
        self.span = self.span.or(Some(span).filter(|s| *s != Span::empty()));
        self
    }

    /// The refusal of a part of the contract; an outer part goes before an inner one.
    pub fn of(mut self, kind: &str, name: &str) -> Self {
        self.part = Some(match self.part {
            Some(inner) => format!("{kind} {name}, {inner}"),
            None => format!("{kind} {name}"),
        });
        self
    }

    /// The place of a clause of which the parser keeps none: where the text spells its name.
    pub(crate) fn found_in(mut self, sql: &str, dialect: &str) -> Self {
        let clause = (self.construct).filter(|c| !c.contains(|c: char| c.is_ascii_lowercase()));
        self.span = (self.span).or_else(|| place_of_words(sql, dialect, clause?));
        self
    }
}

pub(crate) trait At<T> {
    /// The refusal at `node`, unless an inner node has named its construct or place before.
    fn at(self, node: &impl Spanned, construct: &'static str) -> Located<T>;

    fn at_name(self, name: &Ident, construct: &'static str) -> Located<T>;
}

impl<T, E: Into<Refusal>> At<T> for Result<T, E> {
    fn at(self, node: &impl Spanned, construct: &'static str) -> Located<T> {
        self.map_err(|e| e.into().at_span(node.span(), construct))
    }

    fn at_name(self, name: &Ident, construct: &'static str) -> Located<T> {
        self.map_err(|e| e.into().at_span(name.span, construct))
    }
}

/// What a report calls the expression.
pub(crate) fn expression(expr: &Expr) -> &'static str {
    match expr {
        Expr::Identifier(_) | Expr::CompoundIdentifier(_) => "column",
        Expr::Value(v) if matches!(v.value, Value::Placeholder(_)) => "parameter",
        Expr::Value(_) => "literal",
        Expr::TypedString(_) => "typed literal",
        Expr::Interval(_) => "INTERVAL",
        Expr::UnaryOp { expr, .. } if matches!(expr.as_ref(), Expr::Value(_)) => "literal",
        Expr::BinaryOp { .. } | Expr::UnaryOp { .. } => "operator",
        Expr::Function(_) => "function call",
        Expr::Cast { .. } | Expr::Convert { .. } => "CAST",
        Expr::Case { .. } => "CASE",
        Expr::Like { .. } | Expr::ILike { .. } => "LIKE",
        Expr::RLike { regexp: true, .. } => "REGEXP",
        Expr::RLike { .. } => "RLIKE",
        Expr::MatchAgainst { .. } => "MATCH",
        Expr::In { target, .. } => match target {
            InTarget::Subquery(_) => "IN subquery",
            _ => "IN list",
        },
        Expr::Between { .. } => "BETWEEN",
        Expr::Exists { .. } => "EXISTS",
        Expr::Subquery(_) => "scalar subquery",
        Expr::Extract { .. } => "EXTRACT",
        Expr::Substring { .. } => "SUBSTRING",
        Expr::Trim { .. } => "TRIM",
        Expr::IsNull(_) | Expr::IsNotNull(_) => "NULL test",
        Expr::IsTrue(_)
        | Expr::IsNotTrue(_)
        | Expr::IsFalse(_)
        | Expr::IsNotFalse(_)
        | Expr::IsUnknown(_)
        | Expr::IsNotUnknown(_) => "truth test",
        Expr::GroupingSets(_) | Expr::Cube(_) | Expr::Rollup(_) => "grouping set",
        Expr::Nested(inner) => expression(inner),
        _ => "expression",
    }
}

/// The clauses of a query for which the converter has no rule, wherever they stand.
pub(crate) fn clauses(query: &Query) -> Vec<(&'static str, Span)> {
    let whole = query.span();
    let mut found = Vec::new();
    if let SetExpr::Select(s) = query.body.as_ref() {
        let start = s.select_token.0.span;
        if let Some(qualify) = &s.qualify {
            found.push(("QUALIFY", qualify.span()));
        }
        if let Some(window) = s.named_window.first() {
            found.push(("WINDOW", window.span()));
        }
        // The parser keeps no place of some clauses: [`Refusal::found_in`] looks for their names.
        if s.into.is_some() {
            found.push(("INTO", Span::empty()));
        }
        if s.top.is_some() {
            found.push(("TOP", Span::empty()));
        }
        if s.distinct == Some(Distinct::All) {
            found.push(("SELECT ALL", start));
        }
        if s.flavor != SelectFlavor::Standard
            || !s.optimizer_hints.is_empty()
            || s.select_modifiers.is_some()
            || s.projection.is_empty()
            || s.exclude.is_some()
            || !s.lateral_views.is_empty()
            || s.prewhere.is_some()
            || !s.connect_by.is_empty()
            || !s.cluster_by.is_empty()
            || !s.distribute_by.is_empty()
            || !s.sort_by.is_empty()
            || s.value_table_mode.is_some()
        {
            found.push(("SELECT clause", start));
        }
    }
    if let Some(lock) = query.locks.first() {
        let clause = match lock.lock_type {
            LockType::Share => "FOR SHARE",
            LockType::Update => "FOR UPDATE",
        };
        found.push((clause, Span::empty()));
    }
    if let Some(output) = &query.for_clause {
        let clause = match output {
            ForClause::Browse => "FOR BROWSE",
            ForClause::Json { .. } => "FOR JSON",
            ForClause::Xml { .. } => "FOR XML",
        };
        found.push((clause, Span::empty()));
    }
    if query.settings.is_some() || query.format_clause.is_some() || !query.pipe_operators.is_empty()
    {
        found.push(("query clause", whole));
    }
    found
}
