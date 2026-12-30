//! One NULL order on every target: `None` sorts last in both directions, or first where the
//! order says `nulls first`.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::sync::Arc;

use pietto_ir::ir::model::{
    ExpressionIR, FieldId, NamedWindowUseIR, NullabilityIR, OrderDirectionIR, OrderItemIR,
    RelationIR, WindowOrderItemIR, WindowSpecIR,
};

use crate::sql::mysql_expressions::{BINARY_COLLATE, enum_place, is_enum, is_text};
use crate::sql::render::SqlResultOf;

/// What a target's own order does with NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NullOrderDialect {
    /// NULL sorts as the greatest value; `NULLS FIRST` and `NULLS LAST` place it.
    PostgreSql,
    /// NULL sorts as the least value, and only a key of its own places it.
    MySql,
    /// A terminal SQLite order for which changing the access path preserves evaluation.
    SqlitePage,
    /// The place is always written, including inside a SQLite window.
    Written,
}

/// The SQL that places `None` beside one sort key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NullPlace {
    /// The plain key already sorts correctly.
    Native,
    /// An explicit `NULLS FIRST`.
    First,
    /// An explicit `NULLS LAST`.
    Last,
    /// A separate sort key on `key IS NULL`.
    Test(OrderDirectionIR),
}

impl NullPlace {
    /// Direction of the auxiliary key when one is required.
    #[must_use]
    pub const fn test_direction(self) -> Option<OrderDirectionIR> {
        match self {
            Self::Test(dir) => Some(dir),
            Self::Native | Self::First | Self::Last => None,
        }
    }

    /// Placement following the main key's direction.
    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::First => " NULLS FIRST",
            Self::Last => " NULLS LAST",
            Self::Native | Self::Test(_) => "",
        }
    }

    /// Render the auxiliary comparison, if any, and the suffix of the main key.
    #[must_use]
    pub const fn sql_parts(self) -> (Option<&'static str>, &'static str) {
        let test = match self.test_direction() {
            Some(OrderDirectionIR::Desc) => Some(" IS NULL DESC"),
            Some(OrderDirectionIR::Asc) => Some(" IS NULL"),
            None => None,
        };
        (test, self.suffix())
    }
}

/// How a target sorts by a key with `None` last, or first for `nulls_first`.
///
/// The one place where a key that is never `None` keeps the target's plain order. A field that
/// only a declaration says is never `None` relies on that promise here.
#[must_use]
pub const fn null_order_sql(
    dialect: NullOrderDialect,
    descending: bool,
    nulls_first: bool,
    may_be_none: bool,
) -> NullPlace {
    match dialect {
        NullOrderDialect::MySql if may_be_none && nulls_first == descending => {
            NullPlace::Test(if descending {
                OrderDirectionIR::Desc
            } else {
                OrderDirectionIR::Asc
            })
        }
        NullOrderDialect::MySql => NullPlace::Native,
        NullOrderDialect::PostgreSql if !may_be_none || nulls_first == descending => {
            NullPlace::Native
        }
        NullOrderDialect::SqlitePage if !may_be_none => NullPlace::Native,
        NullOrderDialect::PostgreSql | NullOrderDialect::SqlitePage | NullOrderDialect::Written => {
            if nulls_first {
                NullPlace::First
            } else {
                NullPlace::Last
            }
        }
    }
}

pub(crate) fn key_order(
    dialect: NullOrderDialect,
    key: &ExpressionIR,
    direction: OrderDirectionIR,
    nulls_first: bool,
) -> NullPlace {
    let may_be_none = key.value_type().nullability != NullabilityIR::NonNull;
    null_order_sql(
        dialect,
        direction == OrderDirectionIR::Desc,
        nulls_first,
        may_be_none,
    )
}

/// Whether `item` sorts by a test for NULL before its key.
pub(crate) fn order_key_test(dialect: NullOrderDialect, item: &OrderItemIR) -> bool {
    key_order(dialect, &item.expression, item.direction, item.nulls_first)
        .test_direction()
        .is_some()
}

/// The sort key or keys of `key`, whose SQL is `sql`, rendered as an operand if `nested`. MySQL
/// sorts a Text by its code points, whatever the column's collation, and an enum by its declaration.
pub(crate) fn order_key_sql(
    dialect: NullOrderDialect,
    key: &ExpressionIR,
    sql: &str,
    nested: bool,
    direction: OrderDirectionIR,
    nulls_first: bool,
) -> SqlResultOf<String> {
    let (test, place) = key_order(dialect, key, direction, nulls_first).sql_parts();
    let test = match test {
        None => String::new(),
        Some(test) if nested || matches!(key, ExpressionIR::FieldRefIR(_)) => {
            format!("{sql}{test}, ")
        }
        Some(test) => format!("({sql}){test}, "),
    };
    let sql = match dialect {
        NullOrderDialect::MySql if is_text(key) => format!("{sql}{BINARY_COLLATE}"),
        NullOrderDialect::MySql if is_enum(key) => enum_place(key, sql)?,
        _ => sql.to_owned(),
    };
    Ok(format!("{test}{sql} {}{place}", direction.value()))
}

/// The order keys of one SELECT that its WHERE proves are never `None`.
struct TestedKeys {
    dialect: NullOrderDialect,
    fields: HashSet<Arc<FieldId>>,
}

/// `relation` where each order key that its WHERE tests `is not None`, as a top-level `and` test,
/// has the place that `dialect` gives `None` anyway. No row that is sorted holds None there, so
/// the key keeps the plain order, on no declaration's promise.
pub(crate) fn settle_tested_keys(
    dialect: NullOrderDialect,
    relation: &Arc<RelationIR>,
) -> Arc<RelationIR> {
    let mut fields = HashSet::new();
    let mut tests: Vec<_> = (relation.filter.iter()).map(|f| &f.expression).collect();
    while let Some(test) = tests.pop() {
        match test {
            ExpressionIR::BinaryIR(both) if both.operator == "and" => {
                tests.extend([&both.left, &both.right]);
            }
            ExpressionIR::IsNullIR(test) if test.negated => {
                if let ExpressionIR::FieldRefIR(read) = &test.value {
                    fields.extend(read.field.clone());
                }
            }
            _ => {}
        }
    }
    if fields.is_empty() {
        return relation.clone();
    }
    let tested = TestedKeys { dialect, fields };
    let mut settled = (**relation).clone();
    for output in &mut settled.projections {
        let output = Arc::make_mut(output);
        output.expression = tested.expression(&output.expression);
    }
    for window in &mut settled.named_windows {
        let spec = &mut Arc::make_mut(window).local_spec;
        tested.windows(&mut Arc::make_mut(spec).order_by);
    }
    if let Some(qualify) = &mut settled.qualify {
        let qualify = Arc::make_mut(qualify);
        qualify.expression = tested.expression(&qualify.expression);
    }
    tested.items(&mut settled.order_by);
    Arc::new(settled)
}

impl TestedKeys {
    fn settle(&self, key: &ExpressionIR, direction: OrderDirectionIR, nulls_first: &mut bool) {
        if self.holds(key) {
            let descending = direction == OrderDirectionIR::Desc;
            *nulls_first = descending == (self.dialect == NullOrderDialect::PostgreSql);
        }
    }

    fn holds(&self, value: &ExpressionIR) -> bool {
        matches!(value, ExpressionIR::FieldRefIR(read)
            if (read.field.as_ref()).is_some_and(|field| self.fields.contains(field)))
    }

    fn items(&self, items: &mut [Arc<OrderItemIR>]) {
        for item in items {
            let item = Arc::make_mut(item);
            self.settle(&item.expression, item.direction, &mut item.nulls_first);
        }
    }

    fn windows(&self, items: &mut [Arc<WindowOrderItemIR>]) {
        for item in items {
            let item = Arc::make_mut(item);
            self.settle(&item.expression, item.direction, &mut item.nulls_first);
        }
    }

    fn over(&self, spec: &mut Arc<WindowSpecIR>, named_use: &mut Option<Arc<NamedWindowUseIR>>) {
        self.windows(&mut Arc::make_mut(spec).order_by);
        if let Some(named) = named_use {
            let spec = &mut Arc::make_mut(named).local_spec;
            self.windows(&mut Arc::make_mut(spec).order_by);
        }
    }

    fn expression(&self, expression: &ExpressionIR) -> ExpressionIR {
        let mut expression = expression.map_expression_fields(|item| self.expression(item));
        match &mut expression {
            ExpressionIR::AggregateCallIR(call) => self.items(&mut Arc::make_mut(call).order_by),
            ExpressionIR::WindowCallIR(call) => {
                let call = Arc::make_mut(call);
                self.over(&mut call.spec, &mut call.named_use);
            }
            ExpressionIR::AggregateWindowCallIR(call) => {
                let call = Arc::make_mut(call);
                self.over(&mut call.spec, &mut call.named_use);
                // MySQL's MIN or MAX of a value that is never None needs no way around NULL.
                if self.dialect == NullOrderDialect::MySql
                    && matches!(call.function.as_str(), "min" | "max")
                {
                    for value in &mut call.arguments {
                        if self.holds(value)
                            && let ExpressionIR::FieldRefIR(read) = value
                        {
                            let value_type = &mut Arc::make_mut(read).value_type;
                            Arc::make_mut(value_type).nullability = NullabilityIR::NonNull;
                        }
                    }
                }
            }
            _ => {}
        }
        expression
    }
}

#[cfg(test)]
mod tests {
    use super::{NullOrderDialect, null_order_sql};

    #[test]
    fn each_target_places_none_where_the_order_says() {
        use NullOrderDialect::{MySql, PostgreSql, SqlitePage, Written};
        // (descending, nulls_first), then PostgreSQL's place, MySQL's test and the written place.
        for (descending, nulls_first, postgres, mysql, written) in [
            (false, false, "", Some(" IS NULL"), " NULLS LAST"),
            (true, false, " NULLS LAST", None, " NULLS LAST"),
            (false, true, " NULLS FIRST", None, " NULLS FIRST"),
            (true, true, "", Some(" IS NULL DESC"), " NULLS FIRST"),
        ] {
            let order = |dialect, may_be_none| {
                null_order_sql(dialect, descending, nulls_first, may_be_none).sql_parts()
            };
            assert_eq!(order(PostgreSql, true), (None, postgres));
            assert_eq!(order(MySql, true), (mysql, ""));
            assert_eq!(order(SqlitePage, true), (None, written));
            for dialect in [PostgreSql, MySql, SqlitePage] {
                assert_eq!(order(dialect, false), (None, ""));
            }
            for may_be_none in [true, false] {
                assert_eq!(order(Written, may_be_none), (None, written));
            }
        }
    }
}
