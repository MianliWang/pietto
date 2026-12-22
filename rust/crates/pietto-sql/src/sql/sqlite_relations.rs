//! Mirror of `pietto.sql.sqlite_relations` (`src/pietto/sql/sqlite_relations.py`, 402 lines;
//! Pietto 191f0eed): SQLite rendering of one flat single-file relation SELECT (D78.01, PL.47),
//! every field qualified with the table name; each other form raises `SqliteRenderError`.

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, CallIR, ExpressionIR, FieldId, NullabilityIR, OrderDirectionIR, OrderItemIR,
    ProjectionIR, RelationIR, SourceIR, StaticValue, SymbolId, TypeKindIR, TypeRefIR,
    aggregate_call_contract,
};

use crate::sql::relations::{Sources, select_keyword};
use crate::sql::render::{SqlError, SqlResultOf};
use crate::sql::sqlite_render::{quote_identifier, render_literal, sqlite_error};

/// py: `sql/sqlite_relations.py:52`
pub const _VALUE_TYPES: &[&str] = &["Int", "Text", "Bool", "Float"];
/// py: `sql/sqlite_relations.py:53`
pub const _EXTREMA_TYPES: &[&str] = &["Int", "Float"];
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

fn null_literal(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::LiteralIR(literal) if matches!(literal.value, StaticValue::None))
}

fn typed_or_null(expression: &ExpressionIR, expected: &str) -> bool {
    null_literal(expression) || expression.value_type().canonical_name == expected
}

/// py: `sql/sqlite_relations.py:78`: one relation of the subset as a SELECT over its source.
pub fn render_sqlite_relation(relation: &RelationIR, sources: &Sources) -> SqlResultOf<String> {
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
    if relation.distinct.is_some()
        && relation
            .projections
            .iter()
            .any(|p| p.expression.value_type().canonical_name == "Bytes")
    {
        return Err(_unsupported("Bytes DISTINCT"));
    }
    let projection_sql = relation
        .projections
        .iter()
        .map(|projection| statement.projection(projection, aggregated.then_some(&group_fields[..])))
        .collect::<SqlResultOf<Vec<_>>>()?;
    let mut lines = vec![
        select_keyword(relation).to_owned(),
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
                // Use the output position for an alias, so a case-insensitive
                // SQLite lookup cannot bind it to another spelling.
                if relation.distinct.is_some()
                    && let ExpressionIR::FieldRefIR(key) = &item.expression
                    && key.field.is_none()
                    && key.qualifier.is_empty()
                    && let Some(index) = relation
                        .projections
                        .iter()
                        .position(|p| p.name.as_deref() == Some(key.name.as_str()))
                {
                    return Ok(format!("    {} {}", index + 1, _directions(item.direction)));
                }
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
            (None, _) => self.render_value(expression, false, None, true)?,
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
        self.render_value(expression, nested, keys, false)
    }

    fn render_value(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[Arc<FieldId>]>,
        bytes_field: bool,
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
                if !(bytes_field
                    && reference.value_type.canonical_kind == TypeKindIR::Builtin
                    && reference.value_type.canonical_name == "Bytes")
                {
                    _value_type(&reference.value_type, &format!("field {}", field.name))?;
                }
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
                let bytes = matches!(operator, "=" | "<>")
                    && comparison.left.value_type().canonical_name == "Bytes"
                    && comparison.right.value_type().canonical_name == "Bytes";
                let left = self.render_value(&comparison.left, true, keys, bytes)?;
                let right = if bytes {
                    self.render_value(&comparison.right, true, keys, true)?
                } else {
                    self.comparison_operand(&comparison.left, &comparison.right, keys)?
                };
                format!("{left} {operator} {right}")
            }
            ExpressionIR::BetweenIR(range) => {
                let value = self.expression(&range.value, true, keys)?;
                let lower = self.comparison_operand(&range.value, &range.lower, keys)?;
                let upper = self.comparison_operand(&range.value, &range.upper, keys)?;
                format!("{value} BETWEEN {lower} AND {upper}")
            }
            ExpressionIR::MembershipIR(test) => {
                let value = self.expression(&test.value, true, keys)?;
                if test.options.is_empty() {
                    return Ok(if test.negated { "1" } else { "0" }.to_owned());
                }
                let options = test
                    .options
                    .iter()
                    .map(|item| self.comparison_operand(&test.value, item, keys))
                    .collect::<SqlResultOf<Vec<_>>>()?;
                let operator = if test.negated { "NOT IN" } else { "IN" };
                format!("{value} {operator} ({})", options.join(", "))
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
                let arg = &unary.operand;
                match (
                    unary.operator.as_str(),
                    arg.value_type().canonical_name.as_str(),
                ) {
                    ("not", _) => format!("NOT {}", self.expression(arg, true, keys)?),
                    ("+", "Float" | "Int") => format!("+{}", self.expression(arg, true, keys)?),
                    ("-", "Float") => format!("-1.0 * {}", self.expression(arg, true, keys)?),
                    ("-", "Int")
                        if let ExpressionIR::LiteralIR(literal) = arg
                            && let StaticValue::Int(n) = literal.value
                            && (0..=i128::from(i64::MAX) + 1).contains(&n) =>
                    {
                        format!("-{n}")
                    }
                    _ => {
                        return Err(sqlite_error(
                            "SQLite single-file SQL cannot prove that negating this Int stays in signed 64 bits",
                        ));
                    }
                }
            }
            ExpressionIR::CastIR(cast) => {
                let target = match (
                    cast.value.value_type().canonical_name.as_str(),
                    cast.value_type.canonical_name.as_str(),
                ) {
                    ("Int", "Float") => "REAL",
                    ("Int", "Text") => "TEXT",
                    _ => return Err(_unsupported("cast")),
                };
                format!(
                    "CAST({} AS {target})",
                    self.expression(&cast.value, true, keys)?
                )
            }
            ExpressionIR::IsNullIR(test) => {
                let operator = if test.negated {
                    "IS NOT NULL"
                } else {
                    "IS NULL"
                };
                format!(
                    "{} {operator}",
                    self.render_value(&test.value, true, keys, true)?
                )
            }
            ExpressionIR::AggregateCallIR(_) => {
                return Err(_unsupported("aggregate inside an expression"));
            }
            ExpressionIR::ConditionalIR(conditional) => {
                _value_type(&conditional.value_type, "a conditional")?;
                let tag = &conditional.value_type.canonical_name;
                if !typed_or_null(&conditional.condition, "Bool")
                    || !typed_or_null(&conditional.when_true, tag)
                    || !typed_or_null(&conditional.when_false, tag)
                {
                    return Err(_unsupported("conditional expression"));
                }
                let condition = self.option(&conditional.condition, keys)?;
                let yes = self.option(&conditional.when_true, keys)?;
                let no = self.option(&conditional.when_false, keys)?;
                format!("CASE WHEN {condition} THEN {yes} ELSE {no} END")
            }
            ExpressionIR::CallIR(call) => self.scalar(call, keys)?,
            other => return Err(_unsupported(_forms(other))),
        };
        Ok(if nested { format!("({sql})") } else { sql })
    }

    /// Only allow a bare NULL where its enclosing expression supplies the type.
    fn option(&self, arg: &ExpressionIR, keys: Option<&[Arc<FieldId>]>) -> SqlResultOf<String> {
        if null_literal(arg) {
            return Ok("NULL".to_owned());
        }
        self.expression(arg, true, keys)
    }

    fn scalar(&self, call: &CallIR, keys: Option<&[Arc<FieldId>]>) -> SqlResultOf<String> {
        let name = call.callee.as_str();
        let refused = || _unsupported(&format!("function {name}"));
        let args = call.arguments.as_slice();
        let admitted = match (name, args) {
            ("abs", [arg]) => arg.value_type().canonical_name == "Float",
            ("sign", [arg]) => arg.value_type().canonical_name == "Int",
            ("coalesce", [_, _, ..]) => {
                args.len() <= 1000
                    && args
                        .iter()
                        .all(|arg| typed_or_null(arg, &call.value_type.canonical_name))
            }
            ("concat", [_, _, ..]) => args.len() <= 500,
            ("same_value" | "nullif", [lhs, rhs]) => {
                (name == "nullif" && args.iter().any(null_literal))
                    || lhs.value_type().canonical_name == rhs.value_type().canonical_name
            }
            ("trim" | "lower" | "upper", [_]) | ("contains" | "starts_with", [_, _]) => true,
            ("ends_with", [_, ExpressionIR::LiteralIR(_)]) => true,
            // Only literals exclude embedded NUL in single-file mode.
            ("len", [ExpressionIR::LiteralIR(_)])
            | ("substr", [ExpressionIR::LiteralIR(_), _, _])
            | ("replace", [_, ExpressionIR::LiteralIR(_), _]) => true,
            _ => false,
        };
        if !admitted {
            return Err(refused());
        }
        _value_type(&call.value_type, "a function result")?;
        let sql = args
            .iter()
            .map(|arg| self.option(arg, keys))
            .collect::<SqlResultOf<Vec<_>>>()?;
        Ok(match name {
            "sign" => format!("SIGN({})", sql[0]),
            "abs" => format!("ABS({}) + 0.0", sql[0]),
            "coalesce" => format!("COALESCE({})", sql.join(", ")),
            "nullif" => format!("NULLIF({}, {})", sql[0], sql[1]),
            "same_value" => format!("{} IS NOT DISTINCT FROM {}", sql[0], sql[1]),
            "concat" => concat(&sql),
            "trim" => format!("TRIM({})", sql[0]),
            "lower" => format!("LOWER({})", sql[0]),
            "upper" => format!("UPPER({})", sql[0]),
            "len" => format!("LENGTH({})", sql[0]),
            "substr" => format!("SUBSTR({})", sql.join(", ")),
            // SQLite's REPLACE of an empty text returns its first argument and reads no NULL
            // replacement.
            "replace"
                if matches!(&args[1], ExpressionIR::LiteralIR(search)
                    if matches!(&search.value, StaticValue::Str(text) if text.is_empty()))
                    && args[2].value_type().nullability != NullabilityIR::NonNull =>
            {
                format!("CASE WHEN {} IS NOT NULL THEN {} END", sql[2], sql[0])
            }
            "replace" => format!("REPLACE({})", sql.join(", ")),
            "contains" => format!("INSTR({}, {}) > 0", sql[0], sql[1]),
            "starts_with" => format!("INSTR({}, {}) = 1", sql[0], sql[1]),
            // A source can contain NUL but a suffix literal cannot. Compare
            // the last bytes, including after any embedded NUL. Prefix a NUL
            // because SQLite returns NULL for substr of a zero-length blob.
            "ends_with" => format!(
                "SUBSTR(CAST(X'0000' || {0} AS BLOB), -LENGTH(CAST({1} AS BLOB)), LENGTH(CAST({1} AS BLOB))) = CAST({1} AS BLOB)",
                sql[0], sql[1]
            ),
            _ => return Err(refused()),
        })
    }

    fn comparison_operand(
        &self,
        value: &ExpressionIR,
        operand: &ExpressionIR,
        keys: Option<&[Arc<FieldId>]>,
    ) -> SqlResultOf<String> {
        if null_literal(operand) {
            return Ok("NULL".to_owned());
        }
        let sql = self.expression(operand, true, keys)?;
        let left = &value.value_type().canonical_name;
        let right = &operand.value_type().canonical_name;
        if left != right {
            return Err(sqlite_error(format!(
                "SQLite single-file SQL compares only values of one type; this comparison has {left} and {right}"
            )));
        }
        Ok(sql)
    }

    /// A group test, count or numeric aggregate over a checked row expression.
    fn _aggregate(&self, expression: &AggregateCallIR) -> SqlResultOf<String> {
        let function = expression.function.as_str();
        let arguments = &expression.arguments;
        if function == "string_agg" {
            if !matches!(arguments.as_slice(),[ExpressionIR::FieldRefIR(_),ExpressionIR::LiteralIR(delimiter)] if matches!(delimiter.value,StaticValue::Str(_)))
                || !aggregate_call_contract(
                    function,
                    arguments,
                    &expression.value_type,
                    &expression.order_by,
                    false,
                )
            {
                return Err(_unsupported("aggregate string_agg"));
            }
            let order = expression
                .order_by
                .iter()
                .map(|item| self.order_item(item, None))
                .collect::<SqlResultOf<Vec<_>>>()?
                .join(", ");
            return Ok(format!(
                "STRING_AGG({}, {} ORDER BY {order})",
                self.expression(&arguments[0], false, None)?,
                self.expression(&arguments[1], false, None)?
            ));
        }
        if expression.order_by.is_empty()
            && matches!(function, "filtered_count" | "group_any" | "group_all")
        {
            if !aggregate_call_contract(function, arguments, &expression.value_type, &[], false) {
                return Err(sqlite_error(format!(
                    "SQLite aggregate {function} violates its IR contract"
                )));
            }
            let test = self.expression(&arguments[0], false, None)?;
            return Ok(if function == "filtered_count" {
                format!("COUNT(CASE WHEN {test} THEN 1 END)")
            } else {
                crate::sql::expressions::render_group_test(function, &test)
            });
        }
        if !expression.order_by.is_empty()
            || !(matches!(function, "count" | "count_distinct" | "avg")
                || lookup(_EXTREMA, function).is_some())
        {
            return Err(_unsupported(&format!("aggregate {function}")));
        }
        if arguments
            .iter()
            .any(|arg| !matches!(arg, ExpressionIR::FieldRefIR(_)))
            && !aggregate_call_contract(function, arguments, &expression.value_type, &[], false)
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

// Keep nested calls logarithmic in arity for SQLite's expression-depth limit.
fn concat(args: &[String]) -> String {
    if args.len() <= 4 {
        return args.join(" || ");
    }
    let (left, right) = args.split_at(args.len() / 2);
    format!("({}) || ({})", concat(left), concat(right))
}

/// py: `sql/sqlite_relations.py:368`
pub fn _value_type(type_ref: &TypeRefIR, subject: &str) -> SqlResultOf<()> {
    if type_ref.canonical_kind != TypeKindIR::Builtin
        || !_VALUE_TYPES.contains(&type_ref.canonical_name.as_str())
    {
        return Err(sqlite_error(format!(
            "SQLite single-file SQL cannot use {subject} of type {} here. Use Int, Text, Bool or Float for general expressions",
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
