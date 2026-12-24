//! Mirror of `pietto.sql.joins` (`src/pietto/sql/joins.py`, 215 lines; Pietto 191f0eed).
//! `ASOF_BESIDE_FULL` (a Python `ContextVar`) is the explicit `asof_beside_full` argument of
//! `render_join_sql` (blueprint 3.3: no ambient state).

use std::sync::Arc;

use pietto_ir::ir::model::{
    _field_refs, _input_of, BinaryIR, CallIR, ComparisonIR, ExistsIR, ExpressionIR, FieldRefIR,
    IsNullIR, JoinIR, JoinKindIR, LiteralIR, RelationIR, StaticValue, SymbolId, SymbolNamespace,
    TypeKindIR, UnaryIR,
};

use crate::sql::expressions::{refuse_text_null_condition, render_expression_sql};
use crate::sql::mysql_expressions::with_semijoin;
use crate::sql::render::{SqlError, SqlResultOf, quote_identifier, value_error};

/// py: `sql/joins.py:28`
pub fn _join_keyword(kind: JoinKindIR) -> Option<&'static str> {
    Some(match kind {
        JoinKindIR::Inner => "INNER JOIN",
        JoinKindIR::Left => "LEFT JOIN",
        JoinKindIR::Right => "RIGHT JOIN",
        JoinKindIR::Full => "FULL JOIN",
        JoinKindIR::Cross => "CROSS JOIN",
        _ => return None,
    })
}

/// py: `sql/joins.py:35`
pub fn _exists_keyword(kind: JoinKindIR) -> Option<&'static str> {
    match kind {
        JoinKindIR::Semi => Some("EXISTS"),
        JoinKindIR::Anti => Some("NOT EXISTS"),
        _ => None,
    }
}

/// The SQL of an equality of these two sides.
pub type Equality = fn([&ExpressionIR; 2]) -> SqlResultOf<String>;

/// py: `sql/joins.py:39`: what one SQL target lends the shared JOIN algorithm.
#[derive(Clone, Copy)]
pub struct JoinTarget<'a> {
    pub name: &'static str,
    pub render: &'a dyn Fn(&ExpressionIR) -> SqlResultOf<String>,
    /// An equality of a relationship, where the target does not write `=` between its sides.
    pub equality: Option<Equality>,
    /// The exception class the target raises, as a constructor.
    pub error: fn(String) -> SqlError,
    pub refuse_condition: fn(&ExpressionIR) -> SqlResultOf<()>,
    pub native_full: bool,
    pub quote: fn(&str) -> SqlResultOf<String>,
}

fn postgres_error(message: String) -> SqlError {
    value_error(message)
}

/// py: `sql/joins.py:50`
pub const POSTGRESQL: JoinTarget = JoinTarget {
    name: "PostgreSQL",
    render: &render_expression_sql,
    equality: None,
    error: postgres_error,
    refuse_condition: refuse_text_null_condition,
    native_full: true,
    quote: quote_identifier,
};

/// py: `sql/joins.py:69`: the FROM line, one line per row JOIN and the pending filters. On MySQL,
/// `nullable` says that an outer JOIN of a reader NULL-extends these rows.
pub fn render_join_sql(
    relation: &RelationIR,
    inputs: &[String],
    target: &JoinTarget,
    full_as: Option<JoinKindIR>,
    asof_beside_full: bool,
    nullable: bool,
) -> SqlResultOf<(Vec<String>, Vec<String>)> {
    let mut lines = vec![format!("FROM {}", inputs[0])];
    let mut pending: Vec<String> = Vec::new();
    for (position, join) in relation.joins.iter().enumerate() {
        let mut kind = join.kind;
        if kind == JoinKindIR::Full {
            let binding = &relation.inputs[join.target_input as usize].binding;
            if !pending.is_empty() {
                return Err((target.error)(format!(
                    "A SEMI or ANTI JOIN before FULL JOIN {binding} is not available in {} emission yet",
                    target.name
                )));
            }
            if full_join_key(join).is_none() {
                return Err((target.error)(format!(
                    "{} FULL JOIN {binding} needs an ON made only of equalities between Int fields of its two \
                     sides; Pietto does not rewrite other FULL JOIN conditions yet",
                    target.name
                )));
            }
            if !target.native_full {
                let Some(full_as) = full_as else {
                    return Err((target.error)(format!("{} has no FULL JOIN", target.name)));
                };
                kind = full_as;
            }
        }
        // On MySQL: whether an outer JOIN, this one or a later one, takes this JOIN's tests.
        let outer = !target.native_full
            && (nullable
                || matches!(kind, JoinKindIR::Left | JoinKindIR::Right)
                || (relation.joins[position + 1..].iter())
                    .any(|later| matches!(later.kind, JoinKindIR::Right | JoinKindIR::Full)));
        if let Some(condition) = &join.condition {
            (target.refuse_condition)(condition)?;
        }
        let mut conjuncts = Vec::new();
        for hop in &join.hops {
            for equality in &hop.equalities {
                let sides = [&equality.left, &equality.right]
                    .map(|field| ExpressionIR::FieldRefIR(field.clone()));
                conjuncts.push(match target.equality {
                    Some(equality) => equality(sides.each_ref())?,
                    None => format!(
                        "{} = {}",
                        (target.render)(&sides[0])?,
                        (target.render)(&sides[1])?
                    ),
                });
            }
        }
        if let Some(condition) = &join.condition {
            // A latest row and an existence test hold the condition in a WHERE of their own.
            let on = join.latest.is_none() && _exists_keyword(kind).is_none();
            conjuncts.push(if on && target.name == POSTGRESQL.name {
                (target.render)(&null_safe_equalities(condition, join.target_input))?
            } else if target.native_full {
                (target.render)(condition)?
            } else {
                let render = |of| (target.render)(&compared_existence(condition, outer && on, of));
                if _exists_keyword(kind).is_none() {
                    render(ConditionOf::Statement)?
                } else {
                    with_semijoin(|| render(ConditionOf::Rerun))?
                }
            });
        }
        let joined = &inputs[join.target_input as usize];
        if let Some(latest) = &join.latest {
            if !target.native_full
                && !asof_beside_full
                && relation
                    .joins
                    .iter()
                    .any(|other| other.kind == JoinKindIR::Full)
            {
                // Only the paired S25 forms have run an asof JOIN beside MySQL's FULL JOIN emulation.
                return Err((target.error)(format!(
                    "{} has no ASOF JOIN in a relation with a FULL JOIN yet; emit with --dialect postgres",
                    target.name
                )));
            }
            // The latest matching row: the declared unique of the keys and the time makes it one row.
            let alias = (target.quote)(&relation.inputs[join.target_input as usize].binding)?;
            let time = (target.render)(&ExpressionIR::FieldRefIR(latest.clone()))?;
            // MySQL pushes the LIMIT of the statement below an inner JOIN whose ON reads nothing of
            // the joined row, and so counts rows that the JOIN drops. Every row passes this test. A
            // paired form has no LIMIT.
            let on = if kind != JoinKindIR::Inner || target.native_full || asof_beside_full {
                "TRUE".to_owned()
            } else {
                format!("NULLIF({time}, {time}) IS NULL")
            };
            lines.push(format!(
                "{} LATERAL (SELECT * FROM {joined} WHERE {} ORDER BY {time} DESC LIMIT 1) AS {alias} ON {on}",
                keyword(kind)?,
                render_conjunction_sql(&conjuncts)
            ));
            continue;
        }
        if let Some(keyword) = _exists_keyword(kind) {
            // A semijoin that reads no earlier input is compared too (see `compared_existence`).
            let rowless = rowless(join);
            let test = format!(
                "(SELECT 1 FROM {joined} WHERE {})",
                render_conjunction_sql(&conjuncts)
            );
            pending.push(match (outer, kind) {
                (true, JoinKindIR::Semi) => format!("EXISTS {test} <> 0"),
                (true, _) => format!("NOT (EXISTS {test} <> 0)"),
                (false, JoinKindIR::Semi) if !target.native_full && rowless => {
                    format!("EXISTS {test} <> 0")
                }
                (false, _) => format!("{keyword} {test}"),
            });
            continue;
        }
        if kind == JoinKindIR::Cross {
            lines.push(format!("{} {joined}", keyword(kind)?));
            continue;
        }
        if kind == JoinKindIR::Right {
            conjuncts.append(&mut pending);
        }
        lines.push(format!(
            "{} {joined} ON {}",
            keyword(kind)?,
            render_conjunction_sql(&conjuncts)
        ));
    }
    Ok((lines, pending))
}

/// A PostgreSQL JOIN condition with each conjunct `same_value` of the joined relation and earlier
/// inputs written as equalities, `(a IS NULL) = (b IS NULL) AND COALESCE(a, c) = COALESCE(b, c)`.
/// PostgreSQL sorts and hashes both sides by those; by `IS NOT DISTINCT FROM` it joins only row by
/// row, and no FULL JOIN.
fn null_safe_equalities(condition: &ExpressionIR, target_input: i64) -> ExpressionIR {
    match condition {
        ExpressionIR::BinaryIR(node) if node.operator == "and" => {
            ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left: null_safe_equalities(&node.left, target_input),
                right: null_safe_equalities(&node.right, target_input),
                ..(**node).clone()
            }))
        }
        ExpressionIR::CallIR(call) if call.callee == "same_value" => {
            let [left, right] = call.arguments.as_slice() else {
                return condition.clone();
            };
            let (Some(one), Some(other)) =
                (one_side(left, target_input), one_side(right, target_input))
            else {
                return condition.clone();
            };
            let Some(value) = null_stand_in(left).filter(|_| one != other) else {
                return condition.clone();
            };
            let (span, value_type) = (&call.span, &call.value_type);
            let equal = |part: &dyn Fn(&ExpressionIR) -> ExpressionIR| {
                ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                    span: span.clone(),
                    value_type: value_type.clone(),
                    left: part(left),
                    operator: "==".to_owned(),
                    right: part(right),
                }))
            };
            ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                span: span.clone(),
                value_type: value_type.clone(),
                left: equal(&|side| {
                    ExpressionIR::IsNullIR(Arc::new(IsNullIR {
                        span: span.clone(),
                        value_type: value_type.clone(),
                        value: side.clone(),
                        negated: false,
                    }))
                }),
                operator: "and".to_owned(),
                right: equal(&|side| {
                    let callee = "coalesce".to_owned();
                    ExpressionIR::CallIR(Arc::new(CallIR {
                        span: span.clone(),
                        value_type: side.value_type().clone(),
                        callee_symbol: Some(Arc::new(SymbolId {
                            namespace: SymbolNamespace::Callable,
                            name: callee.clone(),
                        })),
                        callee,
                        arguments: vec![
                            side.clone(),
                            ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                                span: span.clone(),
                                value_type: side.value_type().clone(),
                                value: value.clone(),
                            })),
                        ],
                    }))
                }),
            }))
        }
        _ => condition.clone(),
    }
}

/// Whether `value` reads the joined relation (`true`) or earlier inputs. None for one that reads
/// both, no input, or another relation by `any`.
fn one_side(value: &ExpressionIR, target_input: i64) -> Option<bool> {
    let mut side = None;
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            ExpressionIR::ExistsIR(_) => return None,
            ExpressionIR::FieldRefIR(field) => {
                let joined = _input_of(field) == Some(target_input);
                if side.replace(joined).is_some_and(|other| other != joined) {
                    return None;
                }
            }
            _ => pending.extend(value.nested_expressions()),
        }
    }
    side
}

/// The value that stands for NULL in the keys of `null_safe_equalities`; any value of the type does,
/// as the first equality keeps NULL apart. None for other types, which keep `IS NOT DISTINCT FROM`.
fn null_stand_in(value: &ExpressionIR) -> Option<StaticValue> {
    let value_type = value.value_type();
    if value_type.canonical_kind != TypeKindIR::Builtin {
        return None;
    }
    Some(match value_type.canonical_name.as_str() {
        "Int" | "Float" | "Decimal" => StaticValue::Int(0),
        "Bool" => StaticValue::Bool(false),
        "Text" | "Bytes" => StaticValue::Str("".into()),
        "UUID" => StaticValue::Str("00000000-0000-0000-0000-000000000000".into()),
        "Date" | "Timestamp" => StaticValue::Date(1970, 1, 1),
        _ => return None,
    })
}

/// Whether a SEMI or ANTI JOIN reads no earlier input.
pub fn rowless(join: &JoinIR) -> bool {
    join.hops.is_empty()
        && (_field_refs(&join.condition.iter().collect::<Vec<_>>()).iter())
            .all(|field| _input_of(field) == Some(join.target_input))
}

/// What a condition belongs to: an ON or a WHERE that MySQL runs once, an `any`, or a SEMI or ANTI
/// JOIN, which MySQL may run once per outer row as it may an `any`.
#[derive(Clone, Copy, PartialEq)]
pub enum ConditionOf {
    Statement,
    Any,
    Rerun,
}

/// The existence tests that MySQL would make semijoins (true) or antijoins: the conjuncts of a
/// condition once each NOT is pushed in.
fn conjunct_tests(condition: &ExpressionIR) -> Vec<(&Arc<ExistsIR>, bool)> {
    let (mut found, mut pending) = (Vec::new(), vec![(condition, true)]);
    while let Some((item, holds)) = pending.pop() {
        match item {
            ExpressionIR::ExistsIR(test) => found.push((test, holds)),
            ExpressionIR::UnaryIR(node) if node.operator == "not" => {
                pending.push((&node.operand, !holds));
            }
            ExpressionIR::BinaryIR(node) if node.operator == if holds { "and" } else { "or" } => {
                pending.extend([(&node.left, holds), (&node.right, holds)]);
            }
            _ => {}
        }
    }
    found
}

/// Which `conjunct_tests` of a condition outside an outer JOIN compare with 0, so that MySQL joins
/// them not: a semijoin that reads no outer row, but in an `any`, and an antijoin beside another
/// semijoin where MySQL may run the two once per outer row.
fn compares(condition: &ExpressionIR, of: ConditionOf) -> impl Fn(&ExistsIR, bool) -> bool {
    let alone = move |test: &ExistsIR| of != ConditionOf::Any && test.captures.is_empty();
    let beside = of != ConditionOf::Statement
        && (conjunct_tests(condition).iter()).any(|(test, semijoin)| *semijoin && !alone(test));
    move |test, semijoin| if semijoin { alone(test) } else { beside }
}

/// The `conjunct_tests` of a condition outside an outer JOIN that MySQL joins.
pub fn joined_tests(condition: &ExpressionIR, of: ConditionOf) -> Vec<(&Arc<ExistsIR>, bool)> {
    let compares = compares(condition, of);
    let mut found = conjunct_tests(condition);
    found.retain(|(test, semijoin)| !compares(test, *semijoin));
    found
}

/// A MySQL condition with `<> 0` after each existence test that MySQL would join inside an outer
/// JOIN, and after each other one that `compares`. Inside an outer JOIN MySQL 8.4 loses the other
/// conditions of a semijoin, repeats the rows that match more than once, or applies to the JOIN an
/// equality that it takes from an antijoin; beside the semijoin of a test that reads no outer row it
/// loses the conditions of the other semijoins; and an antijoin beside a semijoin can lose and
/// repeat rows where it runs once per outer row (`mysql_ctes::misruns`).
pub fn compared_existence(condition: &ExpressionIR, outer: bool, of: ConditionOf) -> ExpressionIR {
    let compares = compares(condition, of);
    compared(condition, true, &|test, semijoin| {
        outer || compares(test, semijoin)
    })
}

fn compared(
    condition: &ExpressionIR,
    holds: bool,
    compares: &dyn Fn(&ExistsIR, bool) -> bool,
) -> ExpressionIR {
    match condition {
        ExpressionIR::ExistsIR(test) if compares(test, holds) => {
            ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                span: test.span.clone(),
                value_type: test.value_type.clone(),
                left: condition.clone(),
                operator: "!=".to_owned(),
                right: ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    span: test.span.clone(),
                    value_type: test.value_type.clone(),
                    value: StaticValue::Int(0),
                })),
            }))
        }
        ExpressionIR::UnaryIR(node) if node.operator == "not" => {
            ExpressionIR::UnaryIR(Arc::new(UnaryIR {
                operand: compared(&node.operand, !holds, compares),
                ..(**node).clone()
            }))
        }
        ExpressionIR::BinaryIR(node) if node.operator == if holds { "and" } else { "or" } => {
            ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left: compared(&node.left, holds, compares),
                right: compared(&node.right, holds, compares),
                ..(**node).clone()
            }))
        }
        _ => condition.clone(),
    }
}

/// `_JOIN_KEYWORDS[kind]`; a KeyError in Python, which no emitted IR reaches.
fn keyword(kind: JoinKindIR) -> SqlResultOf<&'static str> {
    Ok(_join_keyword(kind).unwrap_or_else(|| panic!("KeyError: {kind:?}")))
}

/// py: `sql/joins.py:162`
pub fn render_conjunction_sql(conjuncts: &[String]) -> String {
    if conjuncts.len() == 1 {
        return conjuncts[0].clone();
    }
    conjuncts
        .iter()
        .map(|conjunct| format!("({conjunct})"))
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// py: `sql/joins.py:170`: an earlier-input field of a FULL JOIN's ON, if the ON is exact: of its
/// first `==`, which leaves the field NULL only in an unmatched row. Without one, of its first
/// `same_value`, and `true`: a matched row can hold NULL there too.
pub fn full_join_key(join: &JoinIR) -> Option<(Arc<FieldRefIR>, bool)> {
    let mut sides: Vec<(ExpressionIR, ExpressionIR, bool)> = join
        .hops
        .iter()
        .flat_map(|hop| hop.equalities.iter())
        .map(|equality| {
            (
                ExpressionIR::FieldRefIR(equality.left.clone()),
                ExpressionIR::FieldRefIR(equality.right.clone()),
                false,
            )
        })
        .collect();
    let mut pending: std::collections::VecDeque<ExpressionIR> =
        join.condition.iter().cloned().collect();
    while let Some(node) = pending.pop_front() {
        match &node {
            ExpressionIR::BinaryIR(binary) if binary.operator == "and" => {
                pending.push_front(binary.right.clone());
                pending.push_front(binary.left.clone());
            }
            ExpressionIR::ComparisonIR(comparison) if comparison.operator == "==" => {
                sides.push((comparison.left.clone(), comparison.right.clone(), false));
            }
            ExpressionIR::CallIR(call) if call.callee == "same_value" => {
                let [left, right] = call.arguments.as_slice() else {
                    return None;
                };
                // MySQL's `coalesced` columns stand for the columns.
                let column = |side: &ExpressionIR| match side {
                    ExpressionIR::CallIR(call) if call.callee == "coalesce" => {
                        match call.arguments.as_slice() {
                            [value, same] if value == same => value.clone(),
                            _ => side.clone(),
                        }
                    }
                    _ => side.clone(),
                };
                sides.push((column(left), column(right), true));
            }
            _ => return None,
        }
    }
    for (left, right, _) in &sides {
        let inputs = [_int_field_input(left), _int_field_input(right)];
        if inputs.contains(&None)
            || inputs
                .iter()
                .filter(|input| **input == Some(join.target_input))
                .count()
                != 1
        {
            return None;
        }
    }
    let (left, right, null_safe) = sides
        .iter()
        .find(|(_, _, null_safe)| !null_safe)
        .or(sides.first())
        .expect("IndexError: a FULL JOIN with no conjunct");
    let key = if _int_field_input(left) == Some(join.target_input) {
        right
    } else {
        left
    };
    match key {
        ExpressionIR::FieldRefIR(reference) => Some((reference.clone(), *null_safe)),
        _ => unreachable!("an Int field input is a FieldRefIR"),
    }
}

/// py: `sql/joins.py:205`: the input of a resolved field reference of builtin Int type.
pub fn _int_field_input(expression: &ExpressionIR) -> Option<i64> {
    match expression {
        ExpressionIR::FieldRefIR(reference)
            if reference.value_type.canonical_kind == TypeKindIR::Builtin
                && reference.value_type.canonical_name == "Int" =>
        {
            reference.field.as_ref().and_then(|field| field.input)
        }
        _ => None,
    }
}

fn mysql_quote(name: &str) -> SqlResultOf<String> {
    crate::sql::mysql_render::quote(name, "relation identifier")
}

fn mysql_refuse_condition(_condition: &ExpressionIR) -> SqlResultOf<()> {
    // MySQL takes a NULL of any type where it takes a Boolean.
    Ok(())
}

fn mysql_target_error(message: String) -> SqlError {
    crate::sql::mysql_render::mysql_error(message)
}

/// py: `sql/joins.py:58`
pub const MYSQL: JoinTarget = JoinTarget {
    name: "MySQL",
    render: &crate::sql::mysql_expressions::render_mysql_expression,
    equality: Some(|sides| {
        crate::sql::mysql_expressions::tested("==", &sides, |sql| {
            format!("{} = {}", sql[0], sql[1])
        })
    }),
    error: mysql_target_error,
    refuse_condition: mysql_refuse_condition,
    native_full: false,
    quote: mysql_quote,
};
