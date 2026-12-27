//! What the condition of a JOIN says of values that are computed: a key field that an expression
//! over the other inputs fills, and the one key of several inputs that FULL JOINs give.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind as Kind, Expr, LiteralValue};

use super::{RowFacts, RowJoin, RowRule, equality, is_opaque, row_of, whole_input};
use crate::semantic::aggregates::child_expressions;
use crate::semantic::join_fanout::{_and_tree, keeps_key_distinctions};
use crate::semantic::premises::SourceKey;
use crate::semantic::source_connectors::_callee_name;

/// The name and the type of the field that an expression reads, if it is one.
type Typed<'a> = &'a dyn Fn(Expr) -> Option<(String, Option<String>)>;

/// What the `==` tests of the condition of a JOIN say of values that are computed from fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComputedKeys {
    /// Each field that a test makes the value of an expression, as `days.month ==
    /// date_trunc("month", orders.placed)`, with the fields that this reads.
    pub filled: Vec<(String, Vec<String>)>,
    /// The two `Int` fields of a test that adds a constant to one, as `prev.month == monthly.month -
    /// 12`: each says what the other is, but the two are not equal.
    pub shifted: Vec<(String, String)>,
    /// Where the condition is nothing but tests of a field of its input with one of an input before
    /// it, or with the `coalesce` of several: that field, and these.
    pub merged: Vec<(String, BTreeSet<String>)>,
}

impl ComputedKeys {
    /// What the tests that read only the fields `of` say.
    pub(super) fn of_names(&self, of: &dyn Fn(&String) -> bool) -> Self {
        Self {
            filled: (self.filled.iter())
                .filter(|(name, reads)| of(name) && reads.iter().all(of))
                .cloned()
                .collect(),
            shifted: (self.shifted.iter())
                .filter(|(left, right)| of(left) && of(right))
                .cloned()
                .collect(),
            merged: (self.merged.iter())
                .filter(|(name, others)| of(name) && others.iter().all(of))
                .cloned()
                .collect(),
        }
    }
}

/// What the condition `on` says of computed values, where `field` gives the name and the type of
/// one that an expression reads and `own` is the binding of the JOIN's input.
#[must_use]
pub fn computed_keys(ast: &Ast, on: Option<Expr>, own: &str, field: Typed<'_>) -> ComputedKeys {
    let tests: Vec<Expr> = (on.into_iter())
        .flat_map(|on| _and_tree(ast, on))
        .filter(|test| !is_and(ast, *test))
        .collect();
    let row = row_of(own);
    let merged = |test: &Expr| {
        let (left, right) = equality(ast, *test)?;
        let (left, right) = (one_of(ast, left, field)?, one_of(ast, right, field)?);
        let is_own = |(name, _): &(String, _)| name.starts_with(&row);
        let (own, others) = if left.iter().any(is_own) {
            (left, right)
        } else {
            (right, left)
        };
        let [own] = &*own else { return None };
        let (name, kind) = own;
        let alike = |(_, other): &(_, Option<String>)| {
            keeps_key_distinctions(kind.as_deref(), other.as_deref())
        };
        let apart = is_own(own) && !others.iter().any(is_own);
        (apart && others.iter().all(alike)).then(|| {
            let others = others.iter().map(|(name, _)| name.clone());
            (name.clone(), others.collect())
        })
    };
    ComputedKeys {
        merged: (tests.iter().map(merged).collect::<Option<_>>()).unwrap_or_default(),
        shifted: (tests.iter())
            .filter_map(|test| shifted(ast, *test, field))
            .collect(),
        filled: (tests.iter())
            .filter_map(|test| equality(ast, *test))
            .flat_map(|(left, right)| [(left, right), (right, left)])
            .filter_map(|(side, other)| filled_by(ast, side, other, field))
            .collect(),
    }
}

/// A key of the rows of several inputs that tests of `==` alone join, as each FULL JOIN of totals by
/// one name: the first of `parts` that is not None, for each of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedKey {
    pub parts: Vec<BTreeSet<String>>,
    /// All that one row of these inputs has.
    agreed: Arc<Vec<String>>,
    relied: Vec<SourceKey>,
}

impl MergedKey {
    /// The rule of the rows that show `parts`, by the names of those that have a value for each.
    pub(super) fn rule(&self, shown: &HashMap<BTreeSet<String>, String>) -> Option<RowRule> {
        let given: Option<Vec<String>> = (self.parts.iter())
            .map(|part| shown.get(part).cloned())
            .collect();
        Some(RowRule {
            given: given?,
            agreed: Arc::clone(&self.agreed),
            not_none: true,
            relied: self.relied.clone(),
        })
    }
}

/// The merged keys of the first inputs, and the rules of the JOIN that follows them: its row meets
/// one row of theirs.
pub(super) fn merged_keys(
    inputs: &[(String, Arc<RowFacts>)],
    joins: &[RowJoin],
) -> (Vec<MergedKey>, Vec<RowRule>) {
    let (mut found, mut rules) = (Vec::new(), Vec::new());
    let keys_of = |place: usize| -> Vec<(Vec<String>, Vec<SourceKey>)> {
        let Some((binding, rows)) = inputs.get(place).filter(|(_, rows)| rows.outer.is_empty())
        else {
            return Vec::new();
        };
        (rows.rules.iter())
            .filter(|rule| rule.is_key() && !rule.given.is_empty())
            .map(|rule| {
                let names = rule.given.iter().map(|name| format!("{binding}.{name}"));
                (names.collect(), rule.relied.clone())
            })
            .collect()
    };
    let one = |(names, relied): (Vec<String>, Vec<SourceKey>)| {
        let parts = names.into_iter().map(|name| BTreeSet::from([name]));
        (parts.collect::<Vec<_>>(), relied)
    };
    let mut keys: Vec<_> = keys_of(0).into_iter().map(one).collect();
    for join in joins {
        if matches!(join.kind, Kind::Semi | Kind::Anti) {
            continue;
        }
        let tests = &join.computed.merged;
        if keys.is_empty() || tests.is_empty() || join.asof || join.unnests.is_some() {
            break;
        }
        let compared = |part: &BTreeSet<String>| tests.iter().any(|(_, others)| others == part);
        let Some((parts, mut relied)) =
            (keys.into_iter()).find(|(parts, _)| parts.iter().all(compared))
        else {
            break;
        };
        let whole = |last: usize| -> Arc<Vec<String>> {
            let before = inputs.iter().take(last);
            let names = before.map(|(binding, rows)| whole_input(binding, rows));
            Arc::new(names.flat_map(|names| Vec::clone(&names)).collect())
        };
        if parts.iter().any(|part| part.len() > 1)
            && matches!(join.kind, Kind::Inner | Kind::Right)
            && let Some((own, _)) = inputs.get(join.target)
        {
            rules.push(RowRule {
                given: vec![row_of(own)],
                agreed: whole(join.target),
                not_none: false,
                relied: relied.clone(),
            });
        }
        let own = |name: &String| tests.iter().any(|(own, _)| own == name);
        let Some((_, more)) =
            (keys_of(join.target).into_iter()).find(|(names, _)| names.iter().all(own))
        else {
            break;
        };
        relied.extend(more);
        let parts: Vec<BTreeSet<String>> = (tests.iter())
            .map(|(own, others)| others.iter().chain([own]).cloned().collect())
            .collect();
        found.push(MergedKey {
            parts: parts.clone(),
            agreed: whole(join.target + 1),
            relied: relied.clone(),
        });
        keys = vec![(parts, relied)];
    }
    (found, rules)
}

/// The two fields of `test`, an `==` of two `Int`s of which one has a constant added or taken away.
fn shifted(ast: &Ast, test: Expr, field: Typed<'_>) -> Option<(String, String)> {
    let sides = equality(ast, test)?;
    let own = (unshifted(ast, sides.0), unshifted(ast, sides.1));
    (own != sides).then_some(())?;
    let ((left, kind), (right, other)) = (field(own.0)?, field(own.1)?);
    (kind.as_deref() == Some("Int") && other == kind).then_some((left, right))
}

/// `expression` without the `Int` constants that it adds or takes away: an `Int` is one value there
/// where the sum is one.
pub(super) fn unshifted(ast: &Ast, expression: Expr) -> Expr {
    let is_constant = |side: Expr| match side {
        Expr::LiteralExpr(id) => matches!(ast.get(id).value, LiteralValue::Int(_)),
        Expr::ParameterRefExpr(id) => ast.get(id).type_name == "Int",
        _ => false,
    };
    let mut current = expression;
    while let Expr::BinaryExpr(id) = current {
        let node = ast.get(id);
        if !["+", "-"].contains(&node.operator.as_str()) {
            break;
        }
        current = match (is_constant(node.left), is_constant(node.right)) {
            (false, true) => node.left,
            (true, false) => node.right,
            _ => break,
        };
    }
    current
}

/// The fields of which `expression` shows the first that is not None.
pub(super) fn one_of(
    ast: &Ast,
    expression: Expr,
    field: Typed<'_>,
) -> Option<Vec<(String, Option<String>)>> {
    let mut found = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            Expr::CallExpr(call) if _callee_name(ast, call) == "coalesce" => {
                pending.extend(ast.get(call).arguments.iter().rev());
            }
            _ => found.push(field(node)?),
        }
    }
    Some(found)
}

/// The field `side` and the fields that `other` reads, where rows that agree on these agree on the
/// field if the two are equal.
pub(super) fn filled_by(
    ast: &Ast,
    side: Expr,
    other: Expr,
    field: Typed<'_>,
) -> Option<(String, Vec<String>)> {
    let (name, kind) = field(side)?;
    let kind = kind.filter(|kind| kind != "Any")?;
    // Several of these can equal one `Float`.
    let exact = ["Int", "Decimal"];
    if field(other).is_some()
        || exact.contains(&kind.as_str()) && !is_one_of(ast, other, &exact, field)
    {
        return None;
    }
    let mut reads = IndexSet::new();
    let mut pending = vec![other];
    while let Some(node) = pending.pop() {
        match node {
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                let (name, kind) = field(node)?;
                kind.filter(|kind| kind != "Any")?;
                reads.insert(name);
            }
            Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => {}
            _ if is_opaque(node) || matches!(node, Expr::CapturedFieldExpr(_)) => return None,
            _ => pending.extend(child_expressions(ast, node)),
        }
    }
    (!reads.is_empty()).then(|| (name, reads.into_iter().collect()))
}

/// Whether `expression` is a number of one of `kinds`, of `Int` and `Decimal`.
pub(super) fn is_one_of(ast: &Ast, expression: Expr, kinds: &[&str], field: Typed<'_>) -> bool {
    let exact = |name: &str| kinds.contains(&name);
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                let kind = field(node).and_then(|(_, kind)| kind);
                if !kind.is_some_and(|kind| exact(&kind)) {
                    return false;
                }
            }
            Expr::LiteralExpr(id)
                if match ast.get(id).value {
                    LiteralValue::Int(_) => true,
                    LiteralValue::Decimal(_) => exact("Decimal"),
                    _ => false,
                } => {}
            Expr::ParameterRefExpr(id) if exact(&ast.get(id).type_name) => {}
            Expr::CastExpr(id) if exact(&ast.get(ast.get(id).target).name) => {}
            Expr::UnaryExpr(id) if ast.get(id).operator == "-" => pending.push(ast.get(id).operand),
            Expr::BinaryExpr(id) if ["+", "-", "*"].contains(&ast.get(id).operator.as_str()) => {
                pending.extend([ast.get(id).left, ast.get(id).right]);
            }
            Expr::ConditionalExpr(id) => {
                pending.extend([ast.get(id).when_true, ast.get(id).when_false]);
            }
            Expr::CallExpr(id) => match &*_callee_name(ast, id) {
                "coalesce" | "abs" => pending.extend(&ast.get(id).arguments),
                "year" | "quarter" | "month" | "day" | "day_of_year" | "iso_year" | "iso_week"
                | "weekday" | "hour" | "minute" | "second" | "len" | "months_between" => {}
                _ => return false,
            },
            _ => return false,
        }
    }
    true
}

fn is_and(ast: &Ast, test: Expr) -> bool {
    matches!(test, Expr::BinaryExpr(id) if ast.get(id).operator == "and")
}
