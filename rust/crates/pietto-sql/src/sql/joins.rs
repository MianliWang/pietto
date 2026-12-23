//! Mirror of `pietto.sql.joins` (`src/pietto/sql/joins.py`, 215 lines; Pietto 191f0eed).
//! `ASOF_BESIDE_FULL` (a Python `ContextVar`) is the explicit `asof_beside_full` argument of
//! `render_join_sql` (blueprint 3.3: no ambient state).

use std::sync::Arc;

use pietto_ir::ir::model::{
    _field_refs, _input_of, BinaryIR, ComparisonIR, ExpressionIR, FieldRefIR, JoinIR, JoinKindIR,
    LiteralIR, RelationIR, StaticValue, TypeKindIR, UnaryIR,
};

use crate::sql::expressions::{refuse_text_null_condition, render_expression_sql};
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

/// py: `sql/joins.py:39`: what one SQL target lends the shared JOIN algorithm.
#[derive(Clone, Copy)]
pub struct JoinTarget<'a> {
    pub name: &'static str,
    pub render: &'a dyn Fn(&ExpressionIR) -> SqlResultOf<String>,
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
                let left = (target.render)(&ExpressionIR::FieldRefIR(equality.left.clone()))?;
                let right = (target.render)(&ExpressionIR::FieldRefIR(equality.right.clone()))?;
                conjuncts.push(format!("{left} = {right}"));
            }
        }
        if let Some(condition) = &join.condition {
            // A latest row and an existence test hold the condition in a WHERE of their own.
            let on = join.latest.is_none() && _exists_keyword(kind).is_none();
            conjuncts.push(if target.native_full {
                (target.render)(condition)?
            } else {
                (target.render)(&compared_existence(condition, false, outer && on))?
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
            let rowless = join.hops.is_empty()
                && (_field_refs(&join.condition.iter().collect::<Vec<_>>()).iter())
                    .all(|field| _input_of(field) == Some(join.target_input));
            let test = format!(
                "(SELECT 1 FROM {joined} WHERE {})",
                render_conjunction_sql(&conjuncts)
            );
            pending.push(match (outer, kind) {
                (true, JoinKindIR::Semi) => format!("EXISTS {test} = 1"),
                (true, _) => format!("NOT (EXISTS {test} = 1)"),
                (false, JoinKindIR::Semi) if !target.native_full && rowless => {
                    format!("EXISTS {test} = 1")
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

/// A MySQL condition with `= 1` after each existence test that MySQL would make a semijoin or an
/// antijoin (a conjunct, once each NOT is pushed in) inside an outer JOIN, and after each positive
/// one that reads no outer row anywhere. Inside an outer JOIN MySQL 8.4 loses the other conditions
/// of a semijoin, repeats the rows that match more than once, or applies to the JOIN an equality
/// that it takes from an antijoin; beside the semijoin of a test that reads no outer row it loses
/// the conditions of the other semijoins.
pub fn compared_existence(condition: &ExpressionIR, negated: bool, outer: bool) -> ExpressionIR {
    match condition {
        ExpressionIR::ExistsIR(test) if outer || !negated && test.captures.is_empty() => {
            ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                span: test.span.clone(),
                value_type: test.value_type.clone(),
                left: condition.clone(),
                operator: "==".to_owned(),
                right: ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    span: test.span.clone(),
                    value_type: test.value_type.clone(),
                    value: StaticValue::Int(1),
                })),
            }))
        }
        ExpressionIR::UnaryIR(node) if node.operator == "not" => {
            ExpressionIR::UnaryIR(Arc::new(UnaryIR {
                operand: compared_existence(&node.operand, !negated, outer),
                ..(**node).clone()
            }))
        }
        ExpressionIR::BinaryIR(node) if node.operator == if negated { "or" } else { "and" } => {
            ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left: compared_existence(&node.left, negated, outer),
                right: compared_existence(&node.right, negated, outer),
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

/// py: `sql/joins.py:170`: the earlier-input field of a FULL JOIN's first conjunct, if exact.
pub fn full_join_key(join: &JoinIR) -> Option<Arc<FieldRefIR>> {
    let mut sides: Vec<(ExpressionIR, ExpressionIR)> = join
        .hops
        .iter()
        .flat_map(|hop| hop.equalities.iter())
        .map(|equality| {
            (
                ExpressionIR::FieldRefIR(equality.left.clone()),
                ExpressionIR::FieldRefIR(equality.right.clone()),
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
                sides.push((comparison.left.clone(), comparison.right.clone()));
            }
            _ => return None,
        }
    }
    for (left, right) in &sides {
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
    let (left, right) = sides
        .first()
        .expect("IndexError: a FULL JOIN with no conjunct");
    let key = if _int_field_input(left) == Some(join.target_input) {
        right
    } else {
        left
    };
    match key {
        ExpressionIR::FieldRefIR(reference) => Some(reference.clone()),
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
    error: mysql_target_error,
    refuse_condition: mysql_refuse_condition,
    native_full: false,
    quote: mysql_quote,
};
