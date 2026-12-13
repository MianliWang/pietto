//! Mirror of `pietto.sql.sqlite_relations` (`src/pietto/sql/sqlite_relations.py`, 402 lines;
//! Pietto 191f0eed): SQLite rendering of one flat single-file relation SELECT (D78.01, PL.47),
//! every field qualified with the table name; each other form raises `SqliteRenderError`.

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, ExpressionIR, FieldId, NullabilityIR, OrderDirectionIR, OrderItemIR,
    ProjectionIR, RelationIR, SourceIR, StaticValue, SymbolId, TypeKindIR, TypeRefIR,
};

use crate::sql::relations::Sources;
use crate::sql::render::{SqlError, SqlResultOf};
use crate::sql::sqlite_render::{quote_identifier, render_literal, sqlite_error};

/// py: `sql/sqlite_relations.py:52`
pub const _VALUE_TYPES: &[&str] = &["Int", "Text", "Bool", "Float"];
/// py: `sql/sqlite_relations.py:53`
pub const _EXTREMA_TYPES: &[&str] = &["Int", "Float"];
/// py: `sql/sqlite_relations.py:54`
pub const _DISTINCT_TYPES: &[&str] = &["Int", "Text", "Bool"];
/// py: `sql/sqlite_relations.py:55`
pub const _COMPARISONS: &[(&str, &str)] = &[
    ("==", "="),
    ("!=", "<>"),
    ("<", "<"),
    ("<=", "<="),
    (">", ">"),
    (">=", ">="),
];
/// py: `sql/sqlite_relations.py:56`
pub const _CONNECTIVES: &[(&str, &str)] = &[("and", "AND"), ("or", "OR")];
/// py: `sql/sqlite_relations.py:57`
pub const _EXTREMA: &[(&str, &str)] = &[("min", "MIN"), ("max", "MAX")];

/// py: `sql/sqlite_relations.py:60`: SQLite puts NULL first in ascending order; each key states
/// the place of NULL that PostgreSQL documents and the PostgreSQL emitter keeps (D78.02).
pub fn _directions(direction: OrderDirectionIR) -> &'static str {
    match direction {
        OrderDirectionIR::Asc => "ASC NULLS LAST",
        OrderDirectionIR::Desc => "DESC NULLS FIRST",
    }
}

/// py: `sql/sqlite_relations.py:66`: what each expression outside the subset is called in its
/// refusal.
pub fn _forms(expression: &ExpressionIR) -> &'static str {
    match expression {
        ExpressionIR::AnyFieldIR(_) | ExpressionIR::ExistsIR(_) => "`any(...)` read",
        ExpressionIR::BetweenIR(_) => "range comparison",
        ExpressionIR::CastIR(_) => "cast",
        ExpressionIR::ConditionalIR(_) => "conditional expression",
        ExpressionIR::MembershipIR(_) => "`in` test",
        ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_) => "window",
        other => other.class_name(),
    }
}

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

/// py: `sql/sqlite_relations.py:78`: one relation of the subset as a SELECT over its source.
pub fn render_sqlite_relation(relation: &RelationIR, sources: &Sources) -> SqlResultOf<String> {
    if relation.distinct.is_some() {
        return Err(sqlite_error("single-file DISTINCT requires PostgreSQL"));
    }
    if !relation.inputs.is_empty() || !relation.joins.is_empty() {
        return Err(_unsupported("JOIN"));
    }
    let Some(source) = sources.get(&relation.source.target) else {
        return Err(sqlite_error(
            "SQLite single-file SQL reads a sqlite.table source directly; a table or query that reads another is not supported yet",
        ));
    };
    let statement = _Statement::new(source, &relation.source.name)?;
    if relation.qualify.is_some() {
        return Err(_unsupported("qualify"));
    }
    if !relation.named_windows.is_empty() {
        return Err(_unsupported("window"));
    }
    if relation.projections.is_empty() {
        return Err(sqlite_error(
            "SQLite relation emission requires projections",
        ));
    }
    let mut group_fields: Vec<Arc<FieldId>> = Vec::new();
    let mut group_sql = Vec::new();
    for key in &relation.group_keys {
        let ExpressionIR::FieldRefIR(field) = key else {
            return Err(sqlite_error("SQLite GROUP BY key must be a field"));
        };
        group_sql.push(statement.expression(key, false, None)?);
        let field = field.field.clone().expect("a rendered field has identity");
        if group_fields.contains(&field) {
            return Err(sqlite_error("SQLite GROUP BY keys must be unique"));
        }
        group_fields.push(field);
    }
    let aggregated = !group_fields.is_empty()
        || relation
            .projections
            .iter()
            .any(|projection| matches!(projection.expression, ExpressionIR::AggregateCallIR(_)));
    let projection_sql = relation
        .projections
        .iter()
        .map(|projection| statement.projection(projection, aggregated.then_some(&group_fields[..])))
        .collect::<SqlResultOf<Vec<_>>>()?;
    let mut lines = vec![
        "SELECT".to_owned(),
        projection_sql
            .iter()
            .map(|sql| format!("    {sql}"))
            .collect::<Vec<_>>()
            .join(",\n"),
        format!("FROM {}", statement.table),
    ];
    if let Some(filter) = &relation.filter {
        lines.push(format!(
            "WHERE {}",
            statement.expression(&filter.expression, false, None)?
        ));
    }
    if !group_sql.is_empty() {
        lines.extend([
            "GROUP BY".to_owned(),
            group_sql
                .iter()
                .map(|sql| format!("    {sql}"))
                .collect::<Vec<_>>()
                .join(",\n"),
        ]);
    }
    if let Some(predicate) = &relation.result_predicate {
        let condition = &predicate.expression;
        let condition_type = condition.value_type();
        if group_fields.is_empty()
            || condition_type.canonical_kind != TypeKindIR::Builtin
            || condition_type.canonical_name != "Bool"
        {
            return Err(_unsupported("having")); // `check` requires GROUP BY and a Bool
        }
        lines.push(format!(
            "HAVING {}",
            statement.expression(condition, false, Some(&group_fields))?
        ));
    }
    if !relation.order_by.is_empty() {
        let orderable: Option<Vec<&ExpressionIR>> = aggregated.then(|| {
            relation
                .projections
                .iter()
                .map(|projection| &projection.expression)
                .filter(|expression| {
                    matches!(
                        expression,
                        ExpressionIR::AggregateCallIR(_) | ExpressionIR::FieldRefIR(_)
                    )
                })
                .collect()
        });
        let items = relation
            .order_by
            .iter()
            .map(|item| {
                Ok(format!(
                    "    {}",
                    statement.order_item(item, orderable.as_deref())?
                ))
            })
            .collect::<SqlResultOf<Vec<_>>>()?;
        lines.extend(["ORDER BY".to_owned(), items.join(",\n")]);
    }
    if let Some(limit) = &relation.limit {
        // A Rust limit is an i64, so only a negative one leaves 0 to 2**63 - 1.
        if limit.value < 0 {
            return Err(sqlite_error(
                "SQLite relation limit is outside the supported range",
            ));
        }
        lines.push(format!("LIMIT {}", limit.value));
    }
    Ok(lines.join("\n"))
}

/// py: `sql/sqlite_relations.py:174`: the one source a statement reads, and how it renders
/// expressions.
pub struct _Statement {
    pub table: String,
    symbol: Arc<SymbolId>,
    binding: String,
}

impl _Statement {
    pub fn new(source: &SourceIR, binding: &str) -> SqlResultOf<Self> {
        let connector = &source.connector;
        let name = match connector.arguments.as_slice() {
            [StaticValue::Str(name)] if connector.name == "sqlite.table" => name,
            _ => {
                return Err(sqlite_error(
                    "SQLite relation emission requires sqlite.table(Text)",
                ));
            }
        };
        if name.contains('.') {
            return Err(sqlite_error("SQLite table name must be one bare <table>"));
        }
        Ok(Self {
            table: quote_identifier(name, "table identifier")?,
            symbol: source.symbol.clone(),
            binding: binding.to_owned(),
        })
    }

    /// One SELECT item; `group_fields` holds the GROUP BY fields of an aggregated relation,
    /// whose items are keys, aggregates or literals.
    pub fn projection(
        &self,
        projection: &ProjectionIR,
        group_fields: Option<&[Arc<FieldId>]>,
    ) -> SqlResultOf<String> {
        let Some(name) = &projection.name else {
            return Err(sqlite_error(
                "SQLite single-file SQL needs a name for each output",
            ));
        };
        let expression = &projection.expression;
        let sql = match (group_fields, expression) {
            (None, _) => self.expression(expression, false, None)?,
            (Some(_), ExpressionIR::AggregateCallIR(call)) => self._aggregate(call)?,
            (Some(_), ExpressionIR::LiteralIR(_)) => self.expression(expression, false, None)?,
            (Some(fields), ExpressionIR::FieldRefIR(field))
                if field
                    .field
                    .as_ref()
                    .is_some_and(|field| fields.contains(field)) =>
            {
                self.expression(expression, false, None)?
            }
            _ => {
                return Err(sqlite_error(
                    "SQLite output of an aggregated relation must be a GROUP BY key, an aggregate or a literal",
                ));
            }
        };
        Ok(format!(
            "{sql} AS {}",
            quote_identifier(name, "output identifier")?
        ))
    }

    /// One ORDER BY key; `orderable` holds the keys and aggregates an aggregated relation
    /// selects, which are its only ORDER BY keys.
    pub fn order_item(
        &self,
        item: &OrderItemIR,
        orderable: Option<&[&ExpressionIR]>,
    ) -> SqlResultOf<String> {
        let direction = _directions(item.direction);
        let key = &item.expression;
        let sql = match orderable {
            None => {
                if !matches!(key, ExpressionIR::FieldRefIR(_)) {
                    return Err(sqlite_error("SQLite ORDER BY key must be a field"));
                }
                self.expression(key, false, None)?
            }
            Some(orderable) if orderable.contains(&key) => match key {
                ExpressionIR::AggregateCallIR(call) => self._aggregate(call)?,
                _ => self.expression(key, false, None)?,
            },
            Some(_) => {
                return Err(sqlite_error(
                    "SQLite ORDER BY key of an aggregated relation must be a selected GROUP BY key or aggregate",
                ));
            }
        };
        Ok(format!("{sql} {direction}"))
    }

    /// One row expression of the subset; `keys` holds the GROUP BY fields of a HAVING
    /// condition, which reads those fields and aggregates and never an output alias or another
    /// field.
    pub fn expression(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[Arc<FieldId>]>,
    ) -> SqlResultOf<String> {
        let sql = match expression {
            ExpressionIR::AggregateCallIR(call) if keys.is_some() => {
                return self._aggregate(call);
            }
            ExpressionIR::FieldRefIR(reference) => {
                let field = match &reference.field {
                    Some(field)
                        if field.owner.as_ref() == Some(&self.symbol)
                            && field.input.is_none()
                            && (reference.qualifier.is_empty()
                                || reference.qualifier == [self.binding.clone()]) =>
                    {
                        field
                    }
                    _ => {
                        return Err(sqlite_error(
                            "SQLite single-file SQL reads only fields of its source",
                        ));
                    }
                };
                _value_type(&reference.value_type, &format!("field {}", field.name))?;
                if keys.is_some_and(|keys| !keys.contains(field)) {
                    return Err(sqlite_error(
                        "SQLite output of an aggregated relation must be a GROUP BY key, an aggregate or a literal",
                    ));
                }
                let column = quote_identifier(&field.name, "column identifier")?;
                return Ok(format!("{}.{column}", self.table));
            }
            ExpressionIR::LiteralIR(literal) => {
                if !matches!(literal.value, StaticValue::None) {
                    _value_type(&literal.value_type, "a literal")?;
                }
                return render_literal(&literal.value);
            }
            ExpressionIR::ComparisonIR(comparison) => {
                let Some(operator) = lookup(_COMPARISONS, &comparison.operator) else {
                    return Err(_unsupported(&format!("operator {}", comparison.operator)));
                };
                let left = self.expression(&comparison.left, true, keys)?;
                let right = self.expression(&comparison.right, true, keys)?;
                let types = (
                    &comparison.left.value_type().canonical_name,
                    &comparison.right.value_type().canonical_name,
                );
                if types.0 != types.1 {
                    return Err(sqlite_error(format!(
                        "SQLite single-file SQL compares only values of one type; this comparison has {} and {}",
                        types.0, types.1
                    )));
                }
                format!("{left} {operator} {right}")
            }
            ExpressionIR::BinaryIR(binary) => {
                let Some(operator) = lookup(_CONNECTIVES, &binary.operator) else {
                    return Err(_unsupported("arithmetic"));
                };
                let left = self.expression(&binary.left, true, keys)?;
                let right = self.expression(&binary.right, true, keys)?;
                format!("{left} {operator} {right}")
            }
            ExpressionIR::UnaryIR(unary) => {
                if unary.operator != "not" {
                    return Err(sqlite_error(
                        "SQLite single-file SQL has no arithmetic yet; a sign before a number is arithmetic too",
                    ));
                }
                format!("NOT {}", self.expression(&unary.operand, true, keys)?)
            }
            ExpressionIR::IsNullIR(test) => {
                let operator = if test.negated {
                    "IS NOT NULL"
                } else {
                    "IS NULL"
                };
                format!("{} {operator}", self.expression(&test.value, true, keys)?)
            }
            ExpressionIR::AggregateCallIR(_) => {
                return Err(_unsupported("aggregate inside an expression"));
            }
            ExpressionIR::CallIR(call) => {
                return Err(_unsupported(&format!("function {}", call.callee)));
            }
            other => return Err(_unsupported(_forms(other))),
        };
        Ok(if nested { format!("({sql})") } else { sql })
    }

    /// One `count`, `count_distinct`, `min`, `max` or `avg` over a field of the source.
    fn _aggregate(&self, expression: &AggregateCallIR) -> SqlResultOf<String> {
        let function = expression.function.as_str();
        let arguments = &expression.arguments;
        if !expression.order_by.is_empty()
            || !(matches!(function, "count" | "count_distinct" | "avg")
                || lookup(_EXTREMA, function).is_some())
        {
            return Err(_unsupported(&format!("aggregate {function}")));
        }
        if arguments
            .iter()
            .any(|argument| !matches!(argument, ExpressionIR::FieldRefIR(_)))
        {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} reads a field of the source directly"
            )));
        }
        let builtin =
            |name: &str, nullability| _is_builtin(&expression.value_type, name, nullability);
        if function == "count" {
            if arguments.len() > 1 || !builtin("Int", NullabilityIR::NonNull) {
                return Err(sqlite_error(
                    "SQLite aggregate count violates its IR contract",
                ));
            }
            return match arguments.first() {
                None => Ok("COUNT(*)".to_owned()),
                Some(argument) => Ok(format!(
                    "COUNT({})",
                    self.expression(argument, false, None)?
                )),
            };
        }
        if arguments.len() != 1 {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} expects 1 argument"
            )));
        }
        let argument = &arguments[0];
        let argument_sql = self.expression(argument, false, None)?;
        let argument_type = argument.value_type().canonical_name.as_str();
        if function == "count_distinct" {
            if !_DISTINCT_TYPES.contains(&argument_type) {
                return Err(sqlite_error(
                    "SQLite aggregate count_distinct supports only Int, Text and Bool fields",
                ));
            }
            if !builtin("Int", NullabilityIR::NonNull) {
                return Err(sqlite_error(
                    "SQLite aggregate count_distinct violates its IR contract",
                ));
            }
            return Ok(format!("COUNT(DISTINCT {argument_sql})"));
        }
        if function == "avg" {
            if argument_type != "Int" {
                return Err(sqlite_error(
                    "SQLite aggregate avg supports only Int fields",
                ));
            }
            if !builtin("Float", NullabilityIR::Nullable) {
                return Err(sqlite_error(
                    "SQLite aggregate avg violates its IR contract",
                ));
            }
            // The language casts an Int to the target's binary64 before averaging.
            return Ok(format!("AVG(CAST({argument_sql} AS REAL))"));
        }
        if !_EXTREMA_TYPES.contains(&argument_type) {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} supports only Int and Float fields"
            )));
        }
        if !builtin(argument_type, NullabilityIR::Nullable) {
            return Err(sqlite_error(format!(
                "SQLite aggregate {function} violates its IR contract"
            )));
        }
        Ok(format!(
            "{}({argument_sql})",
            lookup(_EXTREMA, function).expect("an extremum")
        ))
    }
}

/// py: `sql/sqlite_relations.py:368`
pub fn _value_type(type_ref: &TypeRefIR, subject: &str) -> SqlResultOf<()> {
    if type_ref.canonical_kind != TypeKindIR::Builtin
        || !_VALUE_TYPES.contains(&type_ref.canonical_name.as_str())
    {
        return Err(sqlite_error(format!(
            "SQLite single-file SQL reads only Int, Text, Bool and Float values; {subject} has type {}",
            type_ref.declared_name
        )));
    }
    Ok(())
}

/// py: `sql/sqlite_relations.py:379`
pub fn _is_builtin(type_ref: &TypeRefIR, name: &str, nullability: NullabilityIR) -> bool {
    type_ref.canonical_kind == TypeKindIR::Builtin
        && type_ref.canonical_name == name
        && type_ref.nullability == nullability
}

/// py: `sql/sqlite_relations.py:387`
pub fn _unsupported(form: &str) -> SqlError {
    sqlite_error(format!("SQLite single-file SQL has no {form} yet"))
}
