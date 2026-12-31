//! A statement of a project as [`pietto_sql::sql::sqlite_constants`] reads it.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_sql::sql::sqlite_constants::{self, Role, Statement, Values};

use super::*;

/// The statement that this writes.
struct Conditions<'r, 'a>(&'r Renderer<'a>);

/// The columns, each by its SELECT, its input and its field, whose constants SQLite must carry nowhere, and
/// those that a relation gives as constants.
pub(super) fn called(r: &Renderer) -> [BTreeSet<Base>; 2] {
    sqlite_constants::called(&Conditions(r))
}

/// Whether SQLite can take `value` of the SELECT being written for a constant, also by a column of a relation.
pub(super) fn gives(r: &Renderer, value: &SQLiteExpression) -> bool {
    sqlite_constants::fixed(&Conditions(r), r.place, value, &r.called[1])
}

impl Conditions<'_, '_> {
    fn select(&self, at: usize) -> &SQLiteSelect {
        let tree = self.0.tree;
        (tree.relations.get(at)).map_or(tree, |relation| &relation.select)
    }

    /// The relation that the SELECT `at` reads as `input`, and whether SQLite computes that by itself. None
    /// for a table.
    fn below(&self, at: usize, input: i64) -> Option<(usize, bool)> {
        let input = usize::try_from(input).ok()?;
        let below = *self.select(at).reads.get(&input)?;
        let relation = self.select(below);
        let total = |result: &Arc<SQLiteResult>| totals(&result.value);
        let closed = self.0.materialized.get(below) == Some(&true)
            || relation.limit.is_some()
            || !relation.group_by.is_empty()
            || relation.results.iter().any(total);
        Some((below, closed))
    }
}

/// `test`, whose values the SQL has in a COALESCE where it is `filled`.
fn filled(test: &SQLiteExpression, filled: bool) -> SQLiteExpression {
    if !filled {
        return test.clone();
    }
    E::SQLiteScalar(Arc::new(SQLiteScalar {
        function: "coalesce".to_owned(),
        arguments: vec![test.clone()],
        text: false,
        subject: test.subject(),
    }))
}

impl Statement for Conditions<'_, '_> {
    type Input = i64;
    type Name = i64;
    type Node = SQLiteExpression;

    fn selects(&self) -> Vec<[Vec<SQLiteExpression>; 2]> {
        let of = |(at, select): (usize, &SQLiteSelect)| {
            // Of an outer JOIN whose rows SQLite can find by a list ([`Renderer::side`]).
            let looped = |test: usize| {
                (self.0.written.steps[at].iter())
                    .filter(|step| step.outer() && !step.inner(&self.0.narrow[at]))
                    .filter(|step| step.tests.iter().any(|(own, _)| *own == test))
                    .any(|step| self.0.lists(select, step).1 > 0)
            };
            let on = (1..)
                .zip(&select.joins)
                .filter_map(|(input, join)| join.on.as_ref().map(|on| filled(on, looped(input))));
            let filter = select.r#where.iter();
            let tests = (filter.map(|test| filled(test, self.0.listed.contains(&at))))
                .chain(select.having.clone())
                .chain(on);
            let keys = select.group_by.iter().chain(&select.order_by);
            let values = (select.results.iter().map(|result| &result.value))
                .chain(keys.map(|key| &key.value));
            [tests.collect(), values.cloned().collect()]
        };
        self.0.tree.selects().enumerate().map(of).collect()
    }

    fn column(&self, at: usize, node: &SQLiteExpression) -> Option<Base> {
        match node {
            E::SQLiteColumn(n) if !n.converts() => Some((at, n.input, n.field)),
            _ => None,
        }
    }

    fn operands(&self, node: &SQLiteExpression) -> Vec<SQLiteExpression> {
        match node {
            // Such a read is a call over the column.
            E::SQLiteColumn(n) if n.converts() => vec![E::SQLiteColumn(Arc::new(SQLiteColumn {
                units: None,
                average: None,
                epoch: false,
                ..(**n).clone()
            }))],
            _ => _children(node),
        }
    }

    fn role(&self, node: &SQLiteExpression) -> Role {
        match node {
            E::SQLiteLogical(n) if n.operator == "AND" => Role::And,
            E::SQLiteLogical(_) | E::SQLiteNot(_) => Role::Or,
            E::SQLiteExists(_) | E::SQLiteRelationScalar(_) => Role::Asks,
            E::SQLiteComparison(n) if n.operator == "=" => Role::Equal,
            E::SQLiteScalar(n) if n.function == "same_value" => Role::Equal,
            E::SQLiteComparison(_)
            | E::SQLiteBetween(_)
            | E::SQLiteMembership(_)
            | E::SQLiteRelationMembership(_) => Role::Tests,
            E::SQLiteIsNull(_) => Role::Null,
            _ => Role::Computes,
        }
    }

    fn given(&self, &(at, input, field): &Base) -> Values<Self> {
        let below = self.below(at, input).filter(|(_, closed)| !closed);
        let Some(((below, _), field)) = below.zip(usize::try_from(field).ok()) else {
            return Vec::new();
        };
        let relation = self.select(below);
        let values = match relation.results.get(field).map(|result| &result.value) {
            Some(E::SQLiteColumn(own)) if relation.set.is_some() => relation.given(own),
            Some(value) if !aggregated(value) => vec![value],
            _ => Vec::new(),
        };
        (values.into_iter())
            .map(|value| (below, value.clone()))
            .collect()
    }

    /// As [`Renderer::loses`] finds it.
    fn hides(&self, at: usize) -> bool {
        let forgotten = &self.0.forgotten[at];
        forgotten.before > 0 || !forgotten.read.is_empty()
    }

    /// Those of [`Renderer::found`] before a column that an index can hold with it, so before none of a relation
    /// that SQLite computes by itself.
    fn signed(&self, at: usize, node: &SQLiteExpression) -> [bool; 2] {
        let [E::SQLiteColumn(left), E::SQLiteColumn(right)] = &_children(node)[..] else {
            return [false; 2];
        };
        let select = self.select(at);
        let tested = |column: &SQLiteColumn| column.input > count(select.joins.len());
        let later = |later: &SQLiteColumn, earlier: &SQLiteColumn| {
            tested(later) || !tested(earlier) && self.0.keeps(at, later.input, earlier.input)
        };
        let signs = |later| self.0.signs(select, [left, right], later);
        let [before, after] = match [later(left, right), later(right, left)] {
            // Of two `any(...)` one stands in the other.
            [true, true] => {
                let (one, other) = (signs([true, false]), signs([false, true]));
                [one[0] || other[0], one[1] || other[1]]
            }
            later => signs(later),
        };
        let held = |column: &SQLiteColumn| !matches!(self.below(at, column.input), Some((_, true)));
        [before && held(left), after && held(right)]
    }
}
