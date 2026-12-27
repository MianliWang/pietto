//! Outer JOINs that a later condition narrows on PostgreSQL.
//!
//! PostgreSQL finds such a JOIN by itself, but not through the CASE that `filter_guards` writes around a
//! value of an input that is a JOIN itself. In a statement with such a CASE each outer JOIN is written
//! as the one that is left of it, also by the ON of a later INNER JOIN.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ir::ir::model::{ExpressionIR, JoinIR, JoinKindIR, RelationIR};

use crate::sql::joins::full_join_key;

/// `relation` of a PostgreSQL statement with each outer JOIN as the JOIN that its conditions leave of it.
/// One before a RIGHT or FULL JOIN stays, and each one beside a semi, anti or asof JOIN.
pub(crate) fn without_outer(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    use JoinKindIR::{Cross, Full, Inner, Left, Right};
    let plain = |join: &Arc<JoinIR>| {
        join.latest.is_none() && matches!(join.kind, Cross | Full | Inner | Left | Right)
    };
    let mut written = relation.clone();
    if !relation.joins.iter().all(plain) {
        return written;
    }
    for at in (0..relation.joins.len()).rev() {
        written = without_orphan(&written, at).unwrap_or(written);
        if matches!(written.joins[at].kind, Right | Full) {
            break;
        }
    }
    written
}

/// `relation` with its outer JOIN at a position as the JOIN that its conditions leave of it.
fn without_orphan(relation: &Arc<RelationIR>, at: usize) -> Option<Arc<RelationIR>> {
    use JoinKindIR::{Full, Inner, Left, Right};
    let join = relation.joins.get(at)?;
    if join.kind == Full {
        full_join_key(join)?;
    }
    let target = join.target_input;
    // The later JOINs that keep no earlier row without a partner.
    let later = relation.joins[at + 1..].iter();
    let inner = || (later.clone()).filter(|join| join.kind == Inner);
    let drops = |missing: &dyn Fn(i64) -> bool| {
        let conditions = (relation.filter.iter().map(|filter| &filter.expression))
            .chain(inner().filter_map(|join| join.condition.as_ref()));
        let hops = inner().flat_map(|join| &join.hops);
        let mut pairs = hops.flat_map(|hop| &hop.equalities);
        let read = |input: Option<i64>| input.is_some_and(missing);
        conditions.into_iter().any(|test| untrue(test, missing))
            || pairs.any(|pair| {
                let sides = [&pair.left, &pair.right];
                (sides.iter()).any(|side| read(side.field.as_ref().and_then(|field| field.input)))
            })
    };
    // Whether it makes rows that lack the earlier inputs, and rows that lack the joined one.
    let made = [
        matches!(join.kind, Right | Full),
        matches!(join.kind, Left | Full),
    ];
    let (kind, extended): (_, fn(i64, i64) -> bool) = match [
        made[0] && !drops(&|input| input < target),
        made[1] && !drops(&|input| input == target),
    ] {
        stay if stay == made => return None,
        [false, false] => (Inner, |_, _| false),
        [false, true] => (Left, |input, target| input == target),
        [true, _] => (Right, |input, target| input < target),
    };
    let mut written = relation.clone();
    let join = Arc::make_mut(&mut Arc::make_mut(&mut written).joins[at]);
    join.kind = kind;
    join.null_extends.retain(|input| extended(*input, target));
    Some(written)
}

/// Whether a condition is NULL or False where the columns of the `missing` inputs are NULL.
fn untrue(test: &ExpressionIR, missing: &dyn Fn(i64) -> bool) -> bool {
    match test {
        ExpressionIR::BinaryIR(both) if both.operator == "and" => {
            untrue(&both.left, missing) || untrue(&both.right, missing)
        }
        ExpressionIR::BinaryIR(either) if either.operator == "or" => {
            untrue(&either.left, missing) && untrue(&either.right, missing)
        }
        ExpressionIR::IsNullIR(test) if test.negated => is_null(&test.value, missing),
        _ => is_null(test, missing),
    }
}

/// Whether a value is NULL there.
fn is_null(value: &ExpressionIR, missing: &dyn Fn(i64) -> bool) -> bool {
    match value {
        ExpressionIR::FieldRefIR(read) => {
            (read.field.as_ref()).is_some_and(|field| field.input.is_some_and(missing))
        }
        ExpressionIR::ComparisonIR(node) => {
            is_null(&node.left, missing) || is_null(&node.right, missing)
        }
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
            is_null(&node.left, missing) && is_null(&node.right, missing)
        }
        ExpressionIR::BinaryIR(node) => {
            is_null(&node.left, missing) || is_null(&node.right, missing)
        }
        ExpressionIR::UnaryIR(node) => is_null(&node.operand, missing),
        ExpressionIR::CastIR(node) => is_null(&node.value, missing),
        ExpressionIR::BetweenIR(node) => is_null(&node.value, missing),
        ExpressionIR::MembershipIR(node) => {
            !node.options.is_empty() && is_null(&node.value, missing)
        }
        _ => false,
    }
}
