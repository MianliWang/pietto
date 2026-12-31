//! The checker's reading of a GROUP BY whose items give several sets of its keys.
use std::collections::BTreeSet;

use pietto_ast::ast_nodes::{
    ComparisonExpr, Expr as Node, GroupByClause, GroupingSet, GroupingSets, GroupingSetsKind, Id,
};
use sqlparser::ast::{Expr, FunctionArgExpr, Spanned};
use sqlparser::tokenizer::Span;

use super::{
    Checker, Clauses, GroupKey, Kind, MISMATCH, Place, Reads, Scope, Val, Worth, mismatch, sure,
    val,
};
use crate::refusal::{At, Located};

/// An item of the module's `group by` that gives several sets, with the keys of each of its lists
/// by their positions in the clause.
pub(super) struct Form {
    kind: GroupingSetsKind,
    place: Place,
    lists: Vec<Vec<usize>>,
}

/// The items of the SQL's clause.
#[derive(Default)]
pub(super) struct Items<'q> {
    /// Each key in the order of the text, and the first position that it has in the module.
    pub(super) keys: Vec<(&'q Expr, usize)>,
    /// Of each item the keys in its lists. A plain key has no kind.
    lists: Vec<(Option<GroupingSetsKind>, Vec<Vec<usize>>)>,
}

/// An item with several sets: its kind in the module, its keys, and the keys of each list.
type Wanted<'q> = (GroupingSetsKind, Vec<&'q Expr>, Vec<Vec<usize>>);

/// The kind that the module has for an item, and its lists of keys, counted from `from`. A step of
/// several keys has no form there: each set stands for itself then.
fn wanted(item: &Expr, from: usize) -> Option<Wanted<'_>> {
    use GroupingSetsKind::{Cube, Rollup, Sets};
    let (kind, steps) = match item {
        Expr::GroupingSets(sets) => (Sets, sets),
        Expr::Rollup(steps) => (Rollup, steps),
        Expr::Cube(steps) => (Cube, steps),
        _ => return None,
    };
    let mut positions = from..;
    let lists: Vec<Vec<usize>> = (steps.iter())
        .map(|step| positions.by_ref().take(step.len()).collect())
        .collect();
    let single = steps.iter().all(|step| step.len() == 1);
    let all = lists.len();
    let (kind, lists) = match kind {
        Sets => (Sets, lists),
        _ if single => (kind, vec![lists.concat()]),
        Rollup => (
            Sets,
            (0..=all).map(|less| lists[..all - less].concat()).collect(),
        ),
        // The bits of `without` say which steps a set leaves out, the first by the highest.
        Cube if all <= 8 => {
            let set = |without: usize| {
                let has = |(at, _): &(usize, &Vec<usize>)| without >> (all - 1 - at) & 1 == 0;
                (lists.iter().enumerate().filter(has))
                    .flat_map(|(_, step)| step.clone())
                    .collect()
            };
            (Sets, (0..1 << all).map(set).collect())
        }
        Cube => return None,
    };
    Some((kind, steps.iter().flatten().collect(), lists))
}

impl<'a> Checker<'a> {
    pub(super) fn group_forms(&self, clause: Option<Id<GroupByClause>>) -> Vec<Form> {
        let position = |key: &i64| usize::try_from(*key).unwrap_or(usize::MAX);
        let form = |id: Id<GroupingSets>| {
            let form = self.get(id);
            let list = |set: Id<GroupingSet>| self.get(set).keys.iter().map(position).collect();
            Form {
                kind: form.kind,
                place: self.place_of(id),
                lists: form.sets.iter().map(|set| list(*set)).collect(),
            }
        };
        (clause.iter().flat_map(|c| &self.get(*c).grouping_sets))
            .map(|id| form(*id))
            .collect()
    }

    /// Pairs the items of a GROUP BY with those of the module. `rolled` is the place of the keys
    /// that MySQL's `WITH ROLLUP` follows.
    pub(super) fn items<'q>(
        &mut self,
        keys: &'q [Expr],
        rolled: Option<Span>,
        of: &Clauses,
    ) -> Located<Items<'q>> {
        let mut made = Items::default();
        let mut forms = of.forms.iter();
        let mut next = 0;
        let sql: Vec<_> = match rolled {
            Some(span) => {
                let all = vec![(0..keys.len()).collect()];
                vec![(
                    span,
                    Some((GroupingSetsKind::Rollup, keys.iter().collect(), all)),
                )]
            }
            None => keys.iter().map(|key| (key.span(), None)).collect(),
        };
        for ((span, item), key) in sql.into_iter().zip(keys) {
            let from = made.keys.len();
            let Some((kind, own, lists)) = item.or_else(|| wanted(key, from)) else {
                sure(
                    !of.forms
                        .iter()
                        .flat_map(|f| &f.lists)
                        .any(|l| l.contains(&next)),
                )?;
                made.keys.push((key, next));
                made.lists.push((None, vec![vec![from]]));
                next += 1;
                continue;
            };
            let form = forms.next().ok_or(MISMATCH)?;
            sure(form.kind == kind && form.lists.len() == lists.len()).at(key, "grouping set")?;
            let mut first = vec![None; own.len()];
            for (list, written) in lists.iter().zip(&form.lists) {
                sure(list.len() == written.len()).at(key, "grouping set")?;
                for (one, position) in list.iter().zip(written) {
                    sure(*position == next)?;
                    let name = |at: usize| of.keys.get(at).map(|key| self.name(key));
                    // A key that the SQL has once stands in each of its sets by one name.
                    let known = first
                        .get_mut(one - from)
                        .ok_or(MISMATCH)?
                        .get_or_insert(next);
                    sure(name(*known).is_some() && name(*known) == name(next))?;
                    next += 1;
                }
            }
            for (key, first) in own.into_iter().zip(first) {
                made.keys.push((key, first.ok_or(MISMATCH)?));
            }
            made.lists.push((Some(kind), lists));
            let nested = rolled.is_some() && self.top_group != rolled;
            let found = self.found("M29", span, form.place);
            if nested {
                found.premises.insert("rollup_values");
            }
        }
        sure(next == of.keys.len() && forms.next().is_none())?;
        Ok(made)
    }

    /// `GROUPING(a, b)` with its `grouping_id(a, b)`.
    pub(super) fn grouping(
        &mut self,
        args: &[&FunctionArgExpr],
        node: Node,
        scope: &Scope<'_, '_>,
        reads: Reads,
    ) -> Located<Val> {
        let flags = &self.call(node, "grouping_id")?.arguments;
        sure(reads == Reads::Groups && args.len() == flags.len())?;
        for (arg, flag) in args.iter().zip(flags) {
            let FunctionArgExpr::Expr(key) = arg else {
                return mismatch();
            };
            sure(
                scope
                    .keys
                    .iter()
                    .any(|k| self.same(k.expr, super::bare(key), scope)),
            )?;
            self.at_node(key, *flag, scope, reads)?;
        }
        Ok(Val {
            worth: Worth::Nonnegative,
            ..val(Kind::Int, 0, false)
        })
    }

    /// Whether the node is `count() > 0`, which leaves out the total of an empty input.
    pub(super) fn some_row(&self, node: Node) -> Located<()> {
        let Node::ComparisonExpr(id) = node else {
            return mismatch();
        };
        let test: &ComparisonExpr = self.get(id);
        let zero = test.operator == ">" && self.integer(test.right) == Some(0);
        sure(zero && self.call(test.left, "count")?.arguments.is_empty())
    }
}

impl Items<'_> {
    /// Whether an item gives several sets.
    pub(super) fn several(&self) -> bool {
        self.lists.iter().any(|(kind, _)| kind.is_some())
    }

    /// Whether one of the sets has no key.
    pub(super) fn total(&self) -> bool {
        let empty = |(kind, lists): &(Option<GroupingSetsKind>, Vec<Vec<usize>>)| match kind {
            Some(GroupingSetsKind::Sets) => lists.iter().any(Vec::is_empty),
            kind => kind.is_some(),
        };
        !self.lists.is_empty() && self.lists.iter().all(empty)
    }

    /// Marks each of the `keys` that some set lacks: it is NULL there.
    pub(super) fn lacking(&self, keys: &mut [GroupKey<'_>]) {
        let mut fixed: BTreeSet<String> = BTreeSet::new();
        for (kind, lists) in &self.lists {
            if matches!(
                kind,
                Some(GroupingSetsKind::Rollup | GroupingSetsKind::Cube)
            ) {
                continue;
            }
            let names = |list: &Vec<usize>| -> BTreeSet<String> {
                list.iter()
                    .filter_map(|k| Some(keys.get(*k)?.name.clone()))
                    .collect()
            };
            let each = lists.iter().map(names);
            fixed.extend(each.reduce(|all, set| &all & &set).unwrap_or_default());
        }
        for key in keys {
            key.val.nullable |= !fixed.contains(&key.name);
        }
    }
}

impl Checker<'_> {
    /// No unresolved computation of the same kind on an input of a subtotal key.
    /// In particular a server can compare after folding constants and Boolean tests.
    pub(super) fn distinct_from_keys(
        &self,
        sql: &Expr,
        keys: &[GroupKey<'_>],
        scope: &Scope<'_, '_>,
    ) -> Located<()> {
        use sqlparser::ast::{BinaryOperator as B, UnaryOperator as U};
        let truth = |e: &Expr| {
            !super::operands(e).is_empty()
                || matches!(
                    e,
                    Expr::BinaryOp {
                        op: B::And | B::Or,
                        ..
                    } | Expr::UnaryOp { op: U::Not, .. }
                )
        };
        let field = |e: &Expr| self.resolve(e, scope).map(|(_, _, c)| c.val.kind);
        let removable = |e: &Expr| {
            matches!(e, Expr::UnaryOp { op: U::Plus, .. } | Expr::Cast { .. })
                || matches!(e, Expr::Case {operand: None, conditions,..} if conditions.iter().any(|w|
                !super::contains(&w.condition, &mut |part| matches!(part, Expr::Identifier(_) | Expr::CompoundIdentifier(_)))))
        };
        for key in keys {
            let other = key.expr;
            let same_form = match (sql, other) {
                _ if field(sql).is_some() || field(other).is_some() => {
                    scope.keys.is_empty()
                        && (removable(sql)
                            || removable(other)
                            || self.from.dialect == "postgres"
                                && (truth(sql) && field(other) == Some(Kind::Bool)
                                    || truth(other) && field(sql) == Some(Kind::Bool)))
                }
                _ if removable(sql) || removable(other) || truth(sql) && truth(other) => true,
                (Expr::Function(a), Expr::Function(b)) => {
                    super::function_name(a) == super::function_name(b)
                }
                (Expr::Extract { field: a, .. }, Expr::Extract { field: b, .. }) => a == b,
                (Expr::BinaryOp { op: a, .. }, Expr::BinaryOp { op: b, .. }) => a == b,
                _ => std::mem::discriminant(sql) == std::mem::discriminant(other),
            };
            if same_form && !super::totals(sql) {
                let shared = super::contains(other, &mut |part| {
                    field(part).is_some()
                        && super::contains(sql, &mut |e| {
                            field(e).is_some() && self.same(e, part, scope)
                        })
                });
                sure(!shared).at(sql, "ambiguous subtotal key")?;
            }
        }
        Ok(())
    }

    /// Retain the complete expression tree, replacing column names by bindings.
    /// Two different keys may have the same leaves or the same MySQL comparison summary.
    pub(super) fn bound_key(&self, sql: &Expr, scope: &Scope<'_, '_>) -> Option<Expr> {
        use sqlparser::ast::{FunctionArg, FunctionArguments, Ident, InTarget, ObjectName};
        let mut key = super::bare(sql).clone();
        let bind = |part: &mut Expr| {
            *part = self.bound_key(part, scope)?;
            Some(())
        };
        match &mut key {
            Expr::Identifier(_) | Expr::CompoundIdentifier(_) => {
                let (depth, table, column) = self.resolve(&key, scope)?;
                key = Expr::CompoundIdentifier(vec![
                    Ident::new(depth.to_string()),
                    Ident::new(&table.binding),
                    Ident::new(&column.name),
                ]);
            }
            Expr::Function(f) => {
                let FunctionArguments::List(args) = &mut f.args else {
                    return None;
                };
                for arg in &mut args.args {
                    let FunctionArg::Unnamed(FunctionArgExpr::Expr(e)) = arg else {
                        return None;
                    };
                    bind(e)?;
                }
                let [name] = f.name.0.as_slice() else {
                    return None;
                };
                let name = name.as_ident().filter(|i| i.quote_style.is_none())?;
                f.name = ObjectName::from(vec![Ident::new(name.value.to_ascii_lowercase())]);
            }
            Expr::Case {
                operand,
                conditions,
                else_result,
                ..
            } => {
                for e in operand.iter_mut().chain(else_result) {
                    bind(e)?;
                }
                for when in conditions {
                    bind(&mut when.condition)?;
                    bind(&mut when.result)?;
                }
            }
            Expr::BinaryOp { left, right, .. } => {
                bind(left)?;
                bind(right)?;
            }
            Expr::Cast { expr, kind, .. } => {
                if *kind == sqlparser::ast::CastKind::DoubleColon {
                    *kind = sqlparser::ast::CastKind::Cast;
                }
                bind(expr)?;
            }
            Expr::UnaryOp { expr, .. }
            | Expr::IsNull(expr)
            | Expr::IsNotNull(expr)
            | Expr::Trim { expr, .. }
            | Expr::Extract { expr, .. }
            | Expr::Substring { expr, .. } => bind(expr)?,
            Expr::Between {
                expr, low, high, ..
            } => {
                bind(expr)?;
                bind(low)?;
                bind(high)?;
            }
            Expr::Like { expr, pattern, .. } => {
                bind(expr)?;
                bind(pattern)?;
            }
            Expr::In {
                expr,
                target: InTarget::List(list),
                ..
            } => {
                bind(expr)?;
                for e in list {
                    bind(e)?;
                }
            }
            _ => {}
        }
        Some(key)
    }
}
