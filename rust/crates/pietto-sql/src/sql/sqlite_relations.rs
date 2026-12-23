//! Mirror of `pietto.sql.sqlite_relations` (`src/pietto/sql/sqlite_relations.py`, 402 lines;
//! Pietto 191f0eed): SQLite rendering of one flat single-file relation SELECT (D78.01, PL.47),
//! every field qualified with the table name, or after a JOIN with its input's name; each other
//! form raises `SqliteRenderError`.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, BetweenIR, BinaryIR, CallIR, ExpressionIR, FieldId, FieldRefIR, JoinKindIR,
    NullabilityIR, OrderDirectionIR, OrderItemIR, ProjectionIR, RelationIR, SourceIR, StaticValue,
    SymbolId, TypeKindIR, TypeRefIR, aggregate_call_contract,
};

use crate::sql::joins::{JoinTarget, render_join_sql};
use crate::sql::relations::{Sources, casefold, generated, relation_expressions, select_keyword};
use crate::sql::render::{SqlError, SqlResultOf, write_expression, write_items};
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

/// The most tables that SQLite joins, the most levels that it reads in one expression, and the
/// most symbols that its parser holds at once.
const TABLES: usize = 64;
const LEVELS: usize = 1000;
const SYMBOLS: usize = 2500;
/// `abs` of the least integer: SQLite's own `integer overflow`.
const OVERFLOW: &str = "ABS(-9223372036854775807 - 1)";
const FINITE: &str = "BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308";

/// The levels of the SQL of `expression`, and the symbols that SQLite's parser holds at its
/// deepest place, or a few more of each.
fn depths(expression: &ExpressionIR) -> (usize, usize) {
    // The levels of this operation, and the symbols that stay open before its first operand and
    // before another: seven before `(right)` in `CASE WHEN left = 0 THEN 0 ELSE plain AND (right)`.
    let (own, first, other) = match expression {
        ExpressionIR::BinaryIR(node) if lookup(_CONNECTIVES, &node.operator).is_none() => (3, 5, 7),
        ExpressionIR::BinaryIR(node) if checked(&node.right) => (2, 4, 7),
        ExpressionIR::BinaryIR(_) => (1, 1, 3),
        ExpressionIR::BetweenIR(range) if checked(&range.upper) => (2, 5, 9),
        ExpressionIR::BetweenIR(_) | ExpressionIR::MembershipIR(_) => (1, 1, 6),
        ExpressionIR::ConditionalIR(_) => (1, 6, 5),
        ExpressionIR::UnaryIR(node)
            if node.operator == "-" && node.value_type.canonical_name == "Int" =>
        {
            (3, 6, 6)
        }
        ExpressionIR::CallIR(call) => match call.callee.as_str() {
            "concat" => {
                let n = call.arguments.len();
                let n = n.min(n.max(1).ilog2() as usize + 2);
                (n, n, 3 * n)
            }
            "abs" | "ends_with" => (2, 8, 8),
            _ => (2, 6, 6),
        },
        ExpressionIR::AggregateCallIR(_) => (1, 40, 40),
        _ => (1, 3, 3),
    };
    let nested = expression.nested_expressions().into_iter().map(depths);
    let deepest = nested.enumerate().fold((0, 0), |most, (n, operand)| {
        let before = if n == 0 { first } else { other };
        (most.0.max(operand.0), most.1.max(before + operand.1))
    });
    (own + deepest.0, deepest.1)
}

/// The tests that `and` joins at the top of `condition`.
fn tests(condition: &ExpressionIR) -> Vec<&ExpressionIR> {
    match condition {
        ExpressionIR::BinaryIR(node) if node.operator == "and" => {
            [tests(&node.left), tests(&node.right)].concat()
        }
        _ => vec![condition],
    }
}

fn holds_aggregate(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::AggregateCallIR(_))
        || (expression.nested_expressions().into_iter()).any(holds_aggregate)
}

/// Whether the SQL of `expression` holds a check, so that it can fail the statement.
fn checked(expression: &ExpressionIR) -> bool {
    let int = expression.value_type().canonical_name == "Int";
    let own = match expression {
        ExpressionIR::BinaryIR(node) => lookup(_CONNECTIVES, &node.operator).is_none(),
        ExpressionIR::UnaryIR(node) => {
            int && node.operator == "-" && !matches!(node.operand, ExpressionIR::LiteralIR(_))
        }
        ExpressionIR::CallIR(call) => int && call.callee == "abs",
        ExpressionIR::AggregateCallIR(call) => match call.function.as_str() {
            "sum" | "filtered_sum" => true,
            "avg" => (call.arguments.iter()).any(|x| x.value_type().canonical_name == "Float"),
            _ => false,
        },
        _ => false,
    };
    own || expression.nested_expressions().into_iter().any(checked)
}

/// py: `sql/sqlite_relations.py:78`: one relation of the subset as a SELECT over its source or
/// a JOIN of sources.
pub fn render_sqlite_relation(relation: &RelationIR, sources: &Sources) -> SqlResultOf<String> {
    for join in &relation.joins {
        if join.latest.is_some() {
            return Err(_unsupported("asof JOIN"));
        }
        if matches!(join.kind, JoinKindIR::Semi | JoinKindIR::Anti) {
            return Err(_unsupported("`any(...)` read"));
        }
    }
    if relation.inputs.len() > TABLES {
        return Err(sqlite_error(format!(
            "SQLite joins at most {TABLES} tables in one SELECT"
        )));
    }
    let source = |target: &Arc<SymbolId>| {
        sources.get(target).ok_or_else(|| {
            sqlite_error(
                "SQLite single-file SQL reads a sqlite.table source directly; a table or query that reads another is not supported yet",
            )
        })
    };
    let inputs = if relation.joins.is_empty() {
        vec![Input::new(
            source(&relation.source.target)?,
            &relation.source.name,
            None,
        )?]
    } else {
        // SQLite compares names without regard to ASCII case.
        let mut names: BTreeSet<String> = relation
            .inputs
            .iter()
            .map(|i| casefold(&i.binding))
            .collect();
        let mut taken = BTreeSet::new();
        (relation.inputs.iter())
            .map(|input| {
                let binding = &input.binding;
                let name = if taken.insert(casefold(binding)) {
                    binding.clone()
                } else {
                    generated((2..).map(|n| format!("{binding}_{n}")), &mut names)
                };
                Input::new(source(&input.target)?, binding, Some(&name))
            })
            .collect::<SqlResultOf<Vec<_>>>()?
    };
    let statement = _Statement {
        inputs: &inputs,
        plain: false,
    };
    // SQLite joins each `on`, and each test of a HAVING that reads only keys, to the WHERE
    // condition with an AND.
    let filter = relation.filter.iter().map(|filter| &filter.expression);
    let on = (relation.joins.iter()).map(|join| join.condition.as_ref());
    let having = (relation.result_predicate.iter()).flat_map(|having| tests(&having.expression));
    let joined = (filter.map(Some).chain(on))
        .chain(having.filter(|test| !holds_aggregate(test)).map(Some))
        .map(|condition| condition.map_or(1, |condition| depths(condition).0))
        .reduce(|joined, levels| 1 + joined.max(levels));
    let expressions = relation_expressions(relation);
    let written = expressions.iter().map(depths);
    for (levels, symbols) in written.chain(joined.map(|levels| (levels, 0))) {
        // An aggregate with its checks takes fewer than 20 levels.
        if levels > LEVELS - 20 {
            return Err(sqlite_error(format!(
                "SQLite reads at most {LEVELS} levels in one expression, and each checked operation takes three; write a shorter expression"
            )));
        }
        if symbols > SYMBOLS - 20 {
            return Err(sqlite_error(
                "SQLite's parser cannot read tests and operations nested this deep in one another; write a shorter expression",
            ));
        }
    }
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
    let projection_sql = write_items(relation.projections.iter().map(|projection| {
        statement.projection(projection, aggregated.then_some(&group_fields[..]))
    }))?;
    let mut lines = vec![
        select_keyword(relation).to_owned(),
        projection_sql
            .iter()
            .map(|sql| format!("    {sql}"))
            .collect::<Vec<_>>()
            .join(",\n"),
    ];
    let tables: Vec<String> = inputs.iter().map(|input| input.table.clone()).collect();
    let target = JoinTarget {
        name: "SQLite",
        render: &|expression| statement.condition(expression, false, None),
        error: |message| sqlite_error(message),
        // SQLite takes a NULL where it takes a Boolean.
        refuse_condition: |_| Ok(()),
        native_full: true,
        quote: |name| quote_identifier(name, "input identifier"),
    };
    lines.extend(render_join_sql(relation, &tables, &target, None, false, false)?.0);
    if let Some(filter) = &relation.filter {
        lines.push(format!(
            "WHERE {}",
            statement.condition(&filter.expression, false, None)?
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
            statement.condition(condition, false, Some(&group_fields))?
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
        let items = relation.order_by.iter().map(|item| {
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
        });
        lines.extend(["ORDER BY".to_owned(), write_items(items)?.join(",\n")]);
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

/// One table that a statement reads.
struct Input {
    symbol: Arc<SymbolId>,
    binding: String,
    /// The table as FROM or a JOIN writes it, and the name that qualifies its fields.
    table: String,
    name: String,
}

impl Input {
    /// `alias` names the table in a JOIN; elsewhere the SQL writes the table's own name.
    fn new(source: &SourceIR, binding: &str, alias: Option<&str>) -> SqlResultOf<Self> {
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
        let table = quote_identifier(name, "table identifier")?;
        let (table, name) = match alias {
            None => (table.clone(), table),
            Some(alias) => {
                let alias = quote_identifier(alias, "input identifier")?;
                (format!("{table} AS {alias}"), alias)
            }
        };
        Ok(Self {
            symbol: source.symbol.clone(),
            binding: binding.to_owned(),
            table,
            name,
        })
    }
}

/// py: `sql/sqlite_relations.py:174`: the tables a statement reads, and how it renders
/// expressions.
#[derive(Clone, Copy)]
struct _Statement<'a> {
    inputs: &'a [Input],
    /// Write arithmetic without its checks, in the repeats of a checked value.
    plain: bool,
}

impl _Statement<'_> {
    /// The field that `reference` reads, and its input: the only one, or after a JOIN the one
    /// it names.
    fn field<'r>(&self, reference: &'r FieldRefIR) -> SqlResultOf<(&'r Arc<FieldId>, &Input)> {
        let joined = self.inputs.len() > 1;
        (reference.field.as_ref())
            .filter(|field| field.input.is_some() == joined)
            .and_then(|field| {
                let ordinal = usize::try_from(field.input.unwrap_or(0)).ok()?;
                Some((field, self.inputs.get(ordinal)?))
            })
            .filter(|(field, input)| {
                field.owner.as_ref() == Some(&input.symbol)
                    && (reference.qualifier.is_empty() && !joined
                        || reference.qualifier == [input.binding.clone()])
            })
            .ok_or_else(|| sqlite_error("SQLite single-file SQL reads only fields of its source"))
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

    /// An inclusive range. SQLite computes both bounds of a BETWEEN that is a value. In a
    /// `guarded` one the CASE keeps the checks of the upper bound from a row below the lower one:
    /// a range to NULL is 0 there and NULL elsewhere.
    fn between(
        &self,
        range: &BetweenIR,
        guarded: bool,
        keys: Option<&[Arc<FieldId>]>,
    ) -> SqlResultOf<String> {
        let above = |statement: &Self| {
            let value = statement.expression(&range.value, true, keys)?;
            let lower = statement.comparison_operand(&range.value, &range.lower, keys)?;
            Ok(format!("{value} BETWEEN {lower} AND"))
        };
        let checks = above(self)?;
        let upper = self.comparison_operand(&range.value, &range.upper, keys)?;
        if !guarded || self.plain || !checked(&range.upper) {
            return Ok(format!("{checks} {upper}"));
        }
        let plain = above(&self.unchecked())?;
        Ok(format!(
            "CASE {checks} NULL WHEN 0 THEN 0 ELSE {plain} {upper} END"
        ))
    }

    /// The condition of a WHERE, ON or HAVING. Its top ANDs and ranges stay plain: SQLite reads
    /// each part by itself, through an index where one fits, in an order of its own.
    fn condition(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[Arc<FieldId>]>,
    ) -> SqlResultOf<String> {
        limited(|| match expression {
            ExpressionIR::BinaryIR(node) if node.operator == "and" => {
                let left = self.condition(&node.left, true, keys)?;
                let right = self.condition(&node.right, true, keys)?;
                Ok(enclosed(format!("{left} AND {right}"), nested))
            }
            ExpressionIR::BetweenIR(range) => {
                Ok(enclosed(self.between(range, false, keys)?, nested))
            }
            _ => self.expression(expression, nested, keys),
        })
    }

    fn render_value(
        &self,
        expression: &ExpressionIR,
        nested: bool,
        keys: Option<&[Arc<FieldId>]>,
        bytes_field: bool,
    ) -> SqlResultOf<String> {
        limited(|| self.value_sql(expression, nested, keys, bytes_field))
    }

    fn value_sql(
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
                let (field, input) = self.field(reference)?;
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
                return Ok(format!("{}.{column}", input.name));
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
            ExpressionIR::BetweenIR(range) => self.between(range, true, keys)?,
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
            ExpressionIR::BinaryIR(binary) => match lookup(_CONNECTIVES, &binary.operator) {
                Some(operator) => {
                    let left = self.expression(&binary.left, true, keys)?;
                    let right = self.expression(&binary.right, true, keys)?;
                    if self.plain || !checked(&binary.right) {
                        format!("{left} {operator} {right}")
                    } else {
                        // SQLite computes both sides of an AND or OR that is a value. The CASE
                        // keeps the checks of the right one from a row that the left one decides.
                        let plain = self.unchecked().expression(&binary.left, true, keys)?;
                        let decided = match operator {
                            "AND" => "= 0 THEN 0",
                            _ => "<> 0 THEN 1",
                        };
                        format!("CASE WHEN {left} {decided} ELSE {plain} {operator} {right} END")
                    }
                }
                None => self.arithmetic(binary, keys)?,
            },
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
                    ("-", "Int") => {
                        self.int(|statement| Ok(format!("-{}", statement.option(arg, keys)?)))?
                    }
                    (operator, tag) => return Err(_unsupported(&format!("{operator} {tag}"))),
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
        Ok(enclosed(sql, nested))
    }

    /// Only allow a bare NULL where its enclosing expression supplies the type.
    fn option(&self, arg: &ExpressionIR, keys: Option<&[Arc<FieldId>]>) -> SqlResultOf<String> {
        if null_literal(arg) {
            return Ok("NULL".to_owned());
        }
        self.expression(arg, true, keys)
    }

    /// An `Int` operation. SQLite turns a result outside signed 64 bits into a REAL without an
    /// error. The operands run their own checks in the first read of `value`.
    fn int(&self, value: impl Fn(&Self) -> SqlResultOf<String>) -> SqlResultOf<String> {
        let checked = value(self)?;
        if self.plain {
            return Ok(checked);
        }
        let plain = value(&self.unchecked())?;
        Ok(format!(
            "CASE TYPEOF({checked}) WHEN 'real' THEN {OVERFLOW} ELSE {plain} END"
        ))
    }

    fn unchecked(&self) -> Self {
        Self {
            plain: true,
            ..*self
        }
    }

    /// Arithmetic of two numbers with the checks of PostgreSQL's operators. For a `Float` result
    /// SQLite returns an infinity past the finite range, a zero for a product or quotient that
    /// underflows and NULL for a zero divisor.
    fn arithmetic(&self, binary: &BinaryIR, keys: Option<&[Arc<FieldId>]>) -> SqlResultOf<String> {
        let operator = binary.operator.as_str();
        let operands = [&binary.left, &binary.right];
        let of = |names: &[&str]| {
            operands
                .iter()
                .all(|operand| names.iter().any(|name| typed_or_null(operand, name)))
        };
        let sides = |statement: &Self| -> SqlResultOf<_> {
            let [left, right] = operands.map(|operand| statement.option(operand, keys));
            Ok((left?, right?))
        };
        match (binary.value_type.canonical_name.as_str(), operator) {
            ("Int", "+" | "-" | "*") if of(&["Int"]) => {
                return self.int(|statement| {
                    let (left, right) = sides(statement)?;
                    Ok(format!("{left} {operator} {right}"))
                });
            }
            ("Float", "+" | "-" | "*" | "/") if of(&["Int", "Float"]) => {}
            _ => {
                let [left, right] = operands.map(|operand| &operand.value_type().canonical_name);
                return Err(_unsupported(&format!("{left} {operator} {right}")));
            }
        }
        let checked = sides(self)?;
        if self.plain {
            return Ok(format!("{} {operator} {}", checked.0, checked.1));
        }
        let plain = sides(&self.unchecked())?;
        let (left, right) = &plain;
        let value = format!("({left} {operator} {right})");
        // The sum of two finite values is NULL only for a NULL operand. It runs the checks
        // inside each operand once, left to right. The rest repeats plain values.
        let operands = if checked == plain {
            String::new()
        } else {
            format!("({} + {}) IS NULL THEN NULL WHEN ", checked.0, checked.1)
        };
        let underflow = format!("{value} = 0 THEN 'Pietto Float underflow' WHEN ");
        let (kept, causes) = match operator {
            "*" => (
                format!(" AND ({value} <> 0 OR {left} = 0 OR {right} = 0)"),
                underflow,
            ),
            "/" => (
                format!(" AND ({value} <> 0 OR {left} = 0)"),
                format!(
                    "{right} = 0 AND {left} IS NOT NULL THEN 'Pietto Float division by zero' WHEN {underflow}"
                ),
            ),
            _ => (String::new(), String::new()),
        };
        Ok(format!(
            "CASE WHEN {operands}{value} {FINITE}{kept} THEN {left} {operator} {right} ELSE JSON_EXTRACT('{{}}', CASE WHEN {causes}{value} IS NOT NULL THEN 'Pietto Float overflow' END) END"
        ))
    }

    fn scalar(&self, call: &CallIR, keys: Option<&[Arc<FieldId>]>) -> SqlResultOf<String> {
        let name = call.callee.as_str();
        let refused = || _unsupported(&format!("function {name}"));
        let args = call.arguments.as_slice();
        let admitted = match (name, args) {
            ("abs", [arg]) => matches!(arg.value_type().canonical_name.as_str(), "Float" | "Int"),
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
        let bytes = name == "same_value" && args[0].value_type().canonical_name == "Bytes";
        let sql = args
            .iter()
            .map(|arg| {
                if bytes {
                    self.render_value(arg, true, keys, true)
                } else {
                    self.option(arg, keys)
                }
            })
            .collect::<SqlResultOf<Vec<_>>>()?;
        Ok(match name {
            "sign" => format!("SIGN({})", sql[0]),
            // ABS of the least integer fails with SQLite's own `integer overflow`. A plain repeat
            // must not fail, as SQLite computes it for a row that takes another branch.
            "abs" if call.value_type.canonical_name == "Int" && self.plain => {
                format!("ABS(NULLIF({}, -9223372036854775807 - 1))", sql[0])
            }
            "abs" if call.value_type.canonical_name == "Int" => format!("ABS({})", sql[0]),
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
            && matches!(
                function,
                "sum" | "filtered_sum" | "filtered_count" | "group_any" | "group_all"
            )
        {
            if !aggregate_call_contract(function, arguments, &expression.value_type, &[], false) {
                return Err(sqlite_error(format!(
                    "SQLite aggregate {function} violates its IR contract"
                )));
            }
            if function == "sum" {
                return self.sum(&expression.value_type, |statement| {
                    statement.expression(&arguments[0], true, None)
                });
            }
            if function == "filtered_sum" {
                let sum = self.sum(&expression.value_type, |statement| {
                    Ok(format!(
                        "CASE WHEN {} THEN {} END",
                        statement.expression(&arguments[1], false, None)?,
                        statement.expression(&arguments[0], false, None)?
                    ))
                })?;
                return Ok(format!("COALESCE({sum}, 0)"));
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
            if !builtin("Float", NullabilityIR::Nullable) {
                return Err(sqlite_error(
                    "SQLite aggregate avg violates its IR contract",
                ));
            }
            if argument_type == "Float" {
                return self.accumulated("AVG", |statement| {
                    statement.expression(argument, false, None)
                });
            }
            if argument_type != "Int" {
                return Err(sqlite_error(
                    "SQLite aggregate avg supports only Int and Float fields",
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

    /// A `sum` of the row values that `value` writes, NULL where there is none. SQLite's own
    /// integer sum fails as soon as a partial sum leaves signed 64 bits. The sums of the high
    /// and the low 32 bits hold every partial sum, so this one is exact or, where the total
    /// itself leaves 64 bits, `integer overflow`.
    fn sum(
        &self,
        value_type: &TypeRefIR,
        value: impl Fn(&Self) -> SqlResultOf<String>,
    ) -> SqlResultOf<String> {
        if value_type.canonical_name != "Int" {
            return self.accumulated("SUM", value);
        }
        // Both sums read every row, so one of them runs the checks of the value.
        let high = format!("SUM({} >> 32)", value(self)?);
        let low = format!("SUM({} & 4294967295)", value(&self.unchecked())?);
        let top = format!("{high} + ({low} >> 32)");
        Ok(format!(
            "CASE WHEN {top} BETWEEN -2147483648 AND 2147483647 THEN (({top}) << 32) | ({low} & 4294967295) WHEN {high} IS NOT NULL THEN {OVERFLOW} END"
        ))
    }

    /// A `Float` `sum` or `avg`. Its input is finite, so an infinity, or NULL where there was a
    /// value to add, is an overflow.
    fn accumulated(
        &self,
        function: &str,
        value: impl Fn(&Self) -> SqlResultOf<String>,
    ) -> SqlResultOf<String> {
        let total = format!("{function}({})", value(self)?);
        let counted = value(&self.unchecked())?;
        Ok(format!(
            "CASE WHEN {total} {FINITE} THEN {total} ELSE JSON_EXTRACT('{{}}', CASE WHEN COUNT({counted}) > 0 THEN 'Pietto Float overflow' END) END"
        ))
    }
}

/// One expression, within the output limit.
fn limited(write: impl FnOnce() -> SqlResultOf<String>) -> SqlResultOf<String> {
    write_expression(write, || {
        sqlite_error(
            "One expression exceeds the 64 MiB output limit, as each checked operation repeats its operands; write a shorter expression",
        )
    })
}

fn enclosed(sql: String, nested: bool) -> String {
    if nested { format!("({sql})") } else { sql }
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
