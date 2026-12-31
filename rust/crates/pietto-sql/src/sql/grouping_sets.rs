//! How each target writes a relation with several grouping sets (`RelationIR::grouping_sets`).
//! PostgreSQL has the clause itself. MySQL has `WITH ROLLUP`, which gives a chain of sets, each
//! part of the one before: as few of those as hold every set stand under UNION ALL. SQLite has
//! neither, and one SELECT for each set stands there.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::Arc;

use pietto_ir::ir::model::{
    _field_refs, AggregateCallIR, ExpressionIR, FieldRefIR, GROUPING_FLAG_FUNCTIONS, LiteralIR,
    NullabilityIR, ProjectionIR, RelationIR, StaticValue, TypeRefIR,
};

use pietto_semantic::semantic::grouping_sets::Chain;

use crate::sql::expressions::_builtin_type_name;
use crate::sql::filter_guards::parsed;
use crate::sql::joins::JoinTarget;
use crate::sql::mysql_ctes::{aside, called, coalesce, coalesced, none};
use crate::sql::mysql_nulls::typed;
use crate::sql::relations::{Relations, casefold, generated, int_type, is_key, source_order};
use crate::sql::render::SqlResultOf;
use crate::sql::sqlite_stages::numbered;
use crate::sql::window_strategy::_runtime_semantic_value;

/// The value of a key in a total over it, which only the SELECT of one set writes: NULL.
pub(crate) const TOTALLED: &str = "totalled";

/// Between the SELECTs of the sets, whose rows never come twice.
pub(crate) const AND_THE_ROWS_OF: &str = "\nUNION ALL\n";

/// The GROUP BY of PostgreSQL over the texts of the keys.
pub(crate) fn clause(sets: &[Vec<usize>], keys: &[String]) -> String {
    let listed = |set: &[usize]| {
        let names: Vec<&str> = (set.iter())
            .filter_map(|key| keys.get(*key).map(String::as_str))
            .collect();
        format!("({})", names.join(", "))
    };
    let all: Vec<usize> = (0..keys.len()).collect();
    if sets.len() == keys.len() + 1
        && (sets.iter().enumerate()).all(|(at, set)| all.get(..keys.len() - at) == Some(&**set))
    {
        return format!("    ROLLUP {}", listed(&all));
    }
    if sets.len().is_power_of_two()
        && sets.len().trailing_zeros() as usize == keys.len()
        && keys.len() > 1
    {
        return format!("    CUBE {}", listed(&all));
    }
    let sets: Vec<String> = (sets.iter())
        .map(|set| format!("        {}", listed(set)))
        .collect();
    format!("    GROUPING SETS (\n{}\n    )", sets.join(",\n"))
}

/// The column by which a statement tells the rows of one set of a chain from those of another. No
/// output of `relation` has the name.
pub(crate) fn set_name(relation: &RelationIR) -> String {
    let names = relation
        .projections
        .iter()
        .filter_map(|item| item.name.as_deref());
    generated(
        numbered("__pietto_set", "_"),
        &mut names.map(casefold).collect(),
    )
}

/// `relation` as the rows of one chain, a `WITH ROLLUP`: a key that it lacks is None in all of them.
/// With `set` it selects the column of that [`set_name`] too.
pub(crate) fn rollup(relation: &RelationIR, chain: &Chain, set: Option<&str>) -> RelationIR {
    let mut own = relation.clone();
    own.group_keys = (chain.keys.iter())
        .filter_map(|key| relation.group_keys.get(*key).cloned())
        .collect();
    own.grouping_sets = (chain.lengths.iter())
        .map(|length| (0..*length).collect())
        .collect();
    let kept = |value: &ExpressionIR| holds(&own.group_keys, value);
    let mut projections = relation.projections.clone();
    for item in &mut projections {
        let value = match &item.expression {
            ExpressionIR::AggregateCallIR(call) if is_flag(call) => {
                let mut flag = AggregateCallIR::clone(call);
                for key in flag.arguments.iter_mut().filter(|key| !kept(key)) {
                    *key = totalled(key);
                }
                ExpressionIR::AggregateCallIR(Arc::new(flag))
            }
            ExpressionIR::AggregateCallIR(_) => continue,
            key if kept(key) || !holds(&relation.group_keys, key) => continue,
            key => totalled(key),
        };
        Arc::make_mut(item).expression = value;
    }
    if let Some(set) = set {
        projections.extend(set_column(relation, own.group_keys.clone(), set));
    }
    own.projections = projections;
    own
}

/// The column `name`, a [`set_name`], over `keys`, 0 without any.
pub(crate) fn set_column(
    relation: &RelationIR,
    keys: Vec<ExpressionIR>,
    name: &str,
) -> Option<Arc<ProjectionIR>> {
    let first = relation.projections.first()?;
    let value_type = int_type();
    let span = first.span.clone();
    let expression = if keys.is_empty() {
        ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: span.clone(),
            value_type,
            value: StaticValue::Int(0.into()),
        }))
    } else {
        ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
            span: span.clone(),
            value_type,
            function: "grouping_id".to_owned(),
            arguments: keys,
            order_by: Vec::new(),
            or_zero: false,
        }))
    };
    Some(Arc::new(ProjectionIR {
        name: Some(name.to_owned()),
        expression,
        type_ref: None,
        span,
    }))
}

/// Whether `value` is one of `keys`. An output of the groups that is no key and no aggregate reads no
/// row, as the 1 by which `filter_guards` says that a row is there: each set has it.
fn holds(keys: &[ExpressionIR], value: &ExpressionIR) -> bool {
    keys.iter().any(|key| is_key(key, value))
}

/// None in the place of `key`.
fn totalled(key: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
        span: key.span().clone(),
        value_type: key.value_type().clone(),
        function: TOTALLED.to_owned(),
        arguments: Vec::new(),
        order_by: Vec::new(),
        or_zero: false,
    }))
}

/// `relation` with each key that is the same for every row as a value that no server takes for a
/// constant, which it would show in a total over the key too.
pub(crate) fn without_constant_keys(relation: &RelationIR) -> RelationIR {
    let mut own = relation.clone();
    let reads = |node| {
        matches!(
            node,
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
        )
    };
    for (at, key) in relation.group_keys.iter().enumerate() {
        if !source_order(vec![key.clone()]).any(reads) {
            replace_key(&mut own, at, key, &coalesced(key));
        }
    }
    own
}

/// The nodes of a key, read through the relations below, up to which it is compared with another.
const READ: usize = 500;

/// `relation` with each key that MySQL takes for one before it, once it has merged the relations
/// below, as another value of its own: two that are one column of a table, or one value of it. MySQL
/// calls the second no total in a total over it, and shows its value there.
// server fault: two-keys-of-one-item-under-rollup
pub(crate) fn without_equal_keys(relation: &RelationIR, relations: &Relations) -> RelationIR {
    // A key is one more argument of a COALESCE each time that MySQL has it already. One of them can
    // be the COALESCE of a column before this. MySQL computes one of a `constant` time also for a row
    // that an outer JOIN lacks, so such a key stands in a NULLIF each time.
    // server fault: constant-of-a-missing-row
    let times = |value: &ExpressionIR, count: usize, constant: bool| {
        let name = _builtin_type_name(value);
        if constant && matches!(name, Some("Date" | "Timestamp" | "Instant")) {
            let nullif = |value: ExpressionIR, _| {
                called("nullif", vec![value.clone(), none(&value)], &value)
            };
            return (1..count).fold(value.clone(), nullif);
        }
        match count {
            1 => value.clone(),
            _ => coalesce(vec![value.clone(); count]),
        }
    };
    let mut own = relation.clone();
    let (mut read, mut long) = (Vec::new(), 1);
    for (at, key) in relation.group_keys.iter().enumerate() {
        let (mut count, mut constant) = (1, false);
        if let Some(below) = read_below(key, relations, ExpressionIR::clone) {
            constant = _field_refs(&[&below]).is_empty();
            // MySQL compares their SQL, which does not tell a value that can be None behind a JOIN. It
            // tells `NOT (NOT k)` from a test `k` of a relation below. `aside` does not, so that key gets
            // a COALESCE without need.
            let read_as = |count| {
                let value = times(&below, count, constant);
                aside(&value).ok_or_else(|| _runtime_semantic_value(&parsed(&value)))
            };
            while read.contains(&read_as(count)) {
                count += 1;
            }
            read.push(read_as(count));
        } else {
            // Long ones are compared with none: each has a number of arguments of its own.
            count = long;
            long = long.max(2) + 1;
        }
        replace_key(&mut own, at, key, &times(key, count, constant));
    }
    own
}

/// `key` over the columns that the relations below read, each with the places of the inputs on the
/// way to it, and `nullable`; None for a long one. `as_read` gives the form in which each relation has
/// its expression.
pub(crate) fn read_below(
    key: &ExpressionIR,
    relations: &Relations,
    as_read: fn(&ExpressionIR) -> ExpressionIR,
) -> Option<ExpressionIR> {
    let at_input = |read: &Arc<FieldRefIR>, way: &[String]| {
        let place = read.field.as_ref().and_then(|field| field.input);
        Arc::new(FieldRefIR {
            qualifier: [way, &[place.unwrap_or(0).to_string()]].concat(),
            ..(**read).clone()
        })
    };
    let mut key = as_read(key).rewrite_field_refs(&mut |read| Some(at_input(read, &[])));
    loop {
        let mut below = false;
        let mut room = Some(READ);
        key = key.rewrite(&mut |node| {
            room?;
            let ExpressionIR::FieldRefIR(read) = node else {
                return None;
            };
            let field = read.field.as_ref()?;
            let relation = relations.get(field.owner.as_ref()?)?;
            // The rows of a set operation have columns of their own.
            let mut outputs = relation
                .projections
                .iter()
                .filter(|_| relation.set.is_none());
            let output = outputs.find(|item| item.name.as_deref() == Some(&*field.name))?;
            below = true;
            let value = &output.expression;
            let nodes = source_order(vec![value.clone()]).take(READ + 1).count();
            room = room.and_then(|room| room.checked_sub(nodes));
            room?;
            let value = as_read(value);
            Some(value.rewrite_field_refs(&mut |own| Some(at_input(own, &read.qualifier))))
        });
        room?;
        if !below {
            return Some(_runtime_semantic_value(&nullable(&key)));
        }
        if source_order(vec![key.clone()]).nth(READ).is_some() {
            return None;
        }
    }
}

/// `value` with the type of each value in it as one that can be None. A `round(u.x)` can be behind an
/// outer JOIN where the `round(x)` of `u` itself is not, and MySQL has one item for both.
fn nullable(value: &ExpressionIR) -> ExpressionIR {
    let value_type = TypeRefIR {
        nullability: NullabilityIR::Nullable,
        ..(**value.value_type()).clone()
    };
    typed(value.map_expression_fields(nullable), Arc::new(value_type))
}

/// Refuses two of the texts `keys` that are one: a server tells keys apart by their text, and would
/// give one of them the sets of the other.
pub(crate) fn told_apart(
    relation: &RelationIR,
    keys: &[String],
    target: &JoinTarget,
) -> SqlResultOf<()> {
    let mut seen = std::collections::HashSet::new();
    if relation.grouping_sets.is_empty() || keys.iter().all(|key| seen.insert(key)) {
        return Ok(());
    }
    Err((target.error)(format!(
        "{} tells the keys of several grouping sets apart by their SQL, and two of them are one \
         text; group by one of them",
        target.name
    )))
}

/// Writes `new`, which has the values of the key `own` at `position`, wherever `relation` has that
/// key: its GROUP BY, its outputs and its flags.
pub(crate) fn replace_key(
    relation: &mut RelationIR,
    position: usize,
    own: &ExpressionIR,
    new: &ExpressionIR,
) {
    if let Some(key) = relation.group_keys.get_mut(position) {
        *key = new.clone();
    }
    for item in &mut relation.projections {
        let expression = &mut Arc::make_mut(item).expression;
        match expression {
            ExpressionIR::AggregateCallIR(call) if is_flag(call) => {
                for key in &mut Arc::make_mut(call).arguments {
                    if is_key(own, key) {
                        *key = new.clone();
                    }
                }
            }
            ExpressionIR::AggregateCallIR(_) => {}
            key if is_key(own, key) => *key = new.clone(),
            _ => {}
        }
    }
}

pub(crate) fn is_totalled(value: &ExpressionIR) -> bool {
    matches!(value, ExpressionIR::AggregateCallIR(call) if call.function == TOTALLED)
}

/// The groups of each set of `relation`, as relations with a plain GROUP BY.
pub(crate) fn branches(relation: &RelationIR) -> Vec<Arc<RelationIR>> {
    (relation.grouping_sets.iter())
        .map(|set| Arc::new(branch(relation, set)))
        .collect()
}

/// The groups of `set` alone: a key outside it is None, and each flag is the number that it is in
/// all of them.
fn branch(relation: &RelationIR, set: &[usize]) -> RelationIR {
    let mut branch = relation.clone();
    branch.grouping_sets = Vec::new();
    branch.group_keys = (set.iter())
        .filter_map(|key| relation.group_keys.get(*key).cloned())
        .collect();
    let kept = |value: &ExpressionIR| holds(&branch.group_keys, value);
    let mut projections = relation.projections.clone();
    for item in &mut projections {
        let value = match &item.expression {
            ExpressionIR::AggregateCallIR(call) if is_flag(call) => {
                let digits = (call.arguments.iter())
                    .fold(0_i64, |digits, key| digits << 1 | i64::from(!kept(key)));
                if call.function == "grouping" {
                    StaticValue::Bool(digits == 1)
                } else {
                    StaticValue::Int(digits.into())
                }
            }
            ExpressionIR::AggregateCallIR(_) => continue,
            key if kept(key) || !holds(&relation.group_keys, key) => continue,
            key => {
                let value = totalled(key);
                Arc::make_mut(item).expression = value;
                continue;
            }
        };
        let item = Arc::make_mut(item);
        item.expression = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: item.expression.span().clone(),
            value_type: item.expression.value_type().clone(),
            value,
        }));
    }
    branch.projections = projections;
    branch
}

pub(crate) fn is_flag(call: &AggregateCallIR) -> bool {
    GROUPING_FLAG_FUNCTIONS.contains(&call.function.as_str())
}

/// The value of an aggregate over no row, where that is not NULL.
pub(crate) fn of_no_row(call: &AggregateCallIR) -> Option<u64> {
    match call.function.as_str() {
        "count"
        | "count_distinct"
        | "count_distinct_tuple"
        | "filtered_count"
        | "filtered_sum"
        | "group_any" => Some(0),
        "group_all" | "grouping" => Some(1),
        "grouping_id" => Some((1 << call.arguments.len()) - 1),
        "sum" if call.or_zero => Some(0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(keys: usize) -> Vec<Vec<usize>> {
        (0..1_usize << keys)
            .map(|left_out| {
                let kept = |at: &usize| left_out >> (keys - 1 - at) & 1 == 0;
                (0..keys).filter(kept).collect()
            })
            .collect()
    }

    #[test]
    fn postgresql_has_a_word_for_the_usual_sets() {
        let keys = ["\"a\"".to_owned(), "\"b\"".to_owned()];
        let rollup = [vec![0, 1], vec![0], vec![]];
        assert_eq!(clause(&rollup, &keys), "    ROLLUP (\"a\", \"b\")");
        assert_eq!(clause(&cube(2), &keys), "    CUBE (\"a\", \"b\")");
        assert_eq!(
            clause(&rollup[..2], &keys),
            "    GROUPING SETS (\n        (\"a\", \"b\"),\n        (\"a\")\n    )"
        );
        assert_eq!(clause(&[vec![0], vec![]], &keys[..1]), "    ROLLUP (\"a\")");
    }
}
