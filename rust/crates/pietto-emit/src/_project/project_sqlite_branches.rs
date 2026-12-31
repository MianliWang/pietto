//! Branches in a later SELECT that alone ask for a value of an earlier one.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::LiteralValue;
use pietto_plan::_project::project_sql_plan_reads::{Branches, branch_values};

use super::{Got, Missing, ProjectSQLPlan, Ref, Subjects, subject_ref};
use crate::_project::project_sqlite_sql::{
    _children, CHECKED_INT, SQLiteExpression as E, SQLiteLiteral, SQLiteLogical, SQLiteScalar,
    SQLiteSelect, checked, over_columns, small,
};

/// The aliases of a subquery in a moved test are local to its SELECT. Each copy
/// owns a fresh input. Its relation, if there is one, must already be in scope.
fn aliases(
    tree: &SQLiteSelect,
    reader: usize,
    at: usize,
    test: &E,
    copies: &mut Vec<(usize, usize)>,
) -> Option<HashMap<i64, i64>> {
    let source = tree.relations.get(reader).map_or(tree, |r| &r.select);
    let target = &tree.relations.get(at)?.select;
    let mut aliases = HashMap::new();
    let mut open = vec![test.clone()];
    while let Some(node) = open.pop() {
        open.extend(_children(&node));
        let old = match node {
            E::SQLiteExists(n) => n.input,
            E::SQLiteRelationMembership(n) => n.column.input,
            E::SQLiteRelationScalar(n) => n.column.input,
            _ => continue,
        };
        let input = usize::try_from(old).ok()?;
        if source
            .reads
            .get(&input)
            .is_some_and(|relation| *relation >= at)
        {
            return None;
        }
        let new = 1 + target.joins.len() + target.nested.len() + copies.len();
        aliases.insert(old, i64::try_from(new).ok()?);
        copies.push((reader, input));
    }
    Some(aliases)
}

/// Write each test over the columns that compute it, down to and including the SELECT
/// giving the value. This carries the reader's own conversions and Decimal scales.
fn earlier(
    tree: &SQLiteSelect,
    mut reader: usize,
    at: usize,
    mut test: E,
    copies: &mut Vec<(usize, usize)>,
) -> Option<(E, Vec<E>)> {
    if reader <= at {
        return None;
    }
    let (home, mut original) = (reader, reader);
    let mut remap = aliases(tree, reader, at, &test, copies)?;
    let mut filters = Some(Vec::new());
    while reader > at {
        let select = tree.relations.get(reader).map_or(tree, |r| &r.select);
        // The SELECT that holds the test runs it for each row, also where it counts or groups them.
        let per_row = reader == home || select.per_row();
        if !select.joins.is_empty() || select.distinct.is_some() || !per_row {
            return None;
        }
        // A test that itself can fail must not run before the filters of its readers.
        // A conditional in the filter itself has no such filter ahead of it.
        if select.limit.is_some() {
            filters = None;
        } else if let Some(filter) = &select.r#where
            && !holds(filter, test.subject())
            && let Some(filters) = &mut filters
        {
            filters.push(filter.clone());
        }
        let first = reader == original;
        reader = *select.reads.get(&0)?;
        let below = &tree.relations.get(reader)?.select;
        let alias = |old| {
            if first {
                remap.get(&old).copied()
            } else {
                Some(old)
            }
        };
        // A later let can itself be the test that reads another table.
        if reader > at
            && let E::SQLiteColumn(column) = &test
            && column.input == 0
            && let Some(result) = below.results.get(usize::try_from(column.field).ok()?)
            && matches!(
                &result.value,
                E::SQLiteExists(_) | E::SQLiteRelationMembership(_)
            )
        {
            test = result.value.clone();
            original = reader;
            remap = aliases(tree, reader, at, &test, copies)?;
        } else {
            test = over_columns(&test, below, Some(&alias))?;
        }
        if !small(std::slice::from_ref(&test)) {
            return None;
        }
        let over = |node: &E| over_columns(node, below, Some(&|_| None));
        filters = filters
            .and_then(|values| values.iter().map(over).collect())
            .filter(|values: &Vec<_>| small(values));
    }
    if reader != at {
        return None;
    }
    match filters {
        Some(filters) => Some((test, filters)),
        None if !checked(&test) => Some((test, Vec::new())),
        None => None,
    }
}

fn holds(value: &E, subject: usize) -> bool {
    value.subject() == subject || _children(value).iter().any(|child| holds(child, subject))
}

/// A test that is NULL takes the second branch, too.
fn guarded(test: E, taken: bool, value: E) -> E {
    let subject = value.subject();
    let text = matches!(&value, E::SQLiteScalar(n) if n.text && n.function != "same_value");
    let none = E::SQLiteLiteral(Arc::new(SQLiteLiteral {
        value: LiteralValue::None,
        subject,
    }));
    let (yes, no) = if taken { (value, none) } else { (none, value) };
    E::SQLiteScalar(Arc::new(SQLiteScalar {
        function: "conditional".to_owned(),
        arguments: vec![test, yes, no],
        text,
        subject,
    }))
}

/// Keep one copy of the checked value even when several different branches ask for it.
fn asked(
    tree: &SQLiteSelect,
    tests: &HashMap<Arc<Ref>, (usize, E)>,
    at: usize,
    paths: &[Branches],
    value: &E,
    copies: &mut Vec<(usize, usize)>,
) -> Option<E> {
    let mut branch = |path: &Branches, mut result| {
        for (condition, taken) in path.iter().rev() {
            let (reader, test) = tests.get(condition)?;
            let (test, filters) = earlier(tree, *reader, at, test.clone(), copies)?;
            result = guarded(test, *taken, result);
            for filter in filters {
                result = guarded(filter, true, result);
            }
        }
        Some(result)
    };
    if let [path] = paths {
        return branch(path, value.clone());
    }
    let subject = value.subject();
    let flag = E::SQLiteLiteral(Arc::new(SQLiteLiteral {
        value: LiteralValue::Bool(true),
        subject,
    }));
    let mut asks = paths.iter().map(|path| branch(path, flag.clone()));
    let mut test = asks.next()??;
    for ask in asks {
        test = E::SQLiteLogical(Arc::new(SQLiteLogical {
            operator: "OR".to_owned(),
            left: test,
            right: ask?,
            subject,
        }));
    }
    Some(guarded(test, true, value.clone()))
}

/// A chain of Int operations on already guarded operands propagates NULL without
/// another copy of the test. A different operand can have a check of its own.
fn guarded_inputs(
    node: &E,
    select: &SQLiteSelect,
    paths: &[Branches],
    guards: &HashMap<(usize, usize), &[Branches]>,
) -> bool {
    match node {
        E::SQLiteColumn(n) => {
            return select
                .relation_column(n)
                .is_some_and(|input| guards.get(&input) == Some(&paths));
        }
        E::SQLiteArithmetic(_) | E::SQLiteNegative(_) | E::SQLiteAbs(_) => {}
        E::SQLiteScalar(n) if CHECKED_INT.iter().any(|(_, name)| *name == n.function) => {}
        _ => return false,
    }
    _children(node)
        .iter()
        .all(|child| guarded_inputs(child, select, paths, guards))
}

/// The test of each conditional has already been checked and lowered in its own SELECT.
/// Look up that exact expression, before adding any copies.
pub(super) fn guard(
    tree: &mut SQLiteSelect,
    plan: &ProjectSQLPlan,
    subjects: &Subjects,
) -> Got<()> {
    let reads = branch_values(plan);
    if tree.relations.is_empty() || reads.is_empty() {
        return Ok(());
    }
    let mut tests = HashMap::new();
    for (at, select) in tree.selects().enumerate() {
        let mut open = select.roots();
        while let Some(node) = open.pop() {
            if let E::SQLiteScalar(scalar) = &node
                && scalar.function == "conditional"
                && let Some(test) = scalar.arguments.first()
                && let Some(id) = subject_ref(subjects, test.subject())
            {
                tests.insert(id.clone(), (at, test.clone()));
            }
            open.extend(_children(&node));
        }
    }
    let mut changes = Vec::new();
    let mut moved = Vec::new();
    let mut guards = HashMap::new();
    for (at, relation) in tree.relations.iter().enumerate() {
        if !relation.select.row_wise() {
            continue;
        }
        let mut copies = Vec::new();
        for (field, result) in relation.select.results.iter().enumerate() {
            let value = &result.value;
            let Some(paths) = subject_ref(subjects, value.subject()).and_then(|id| reads.get(id))
            else {
                continue;
            };
            if guarded_inputs(value, &relation.select, paths, &guards) {
                guards.insert((at, field), paths.as_slice());
            } else if checked(value) {
                let before = copies.len();
                if let Some(value) = asked(tree, &tests, at, paths, value, &mut copies) {
                    changes.push((at, field, value));
                    guards.insert((at, field), paths.as_slice());
                } else {
                    copies.truncate(before);
                }
            }
        }
        moved.extend(
            copies
                .into_iter()
                .map(|(reader, input)| (at, reader, input)),
        );
    }
    for (at, reader, input) in moved {
        let from = tree.relations.get(reader).map_or(&*tree, |r| &r.select);
        let offset = input.checked_sub(1 + from.joins.len()).ok_or(Missing)?;
        let nested = from.nested.get(offset).ok_or(Missing)?.clone();
        let values = from.values.get(&input).cloned();
        let read = from.reads.get(&input).copied();
        let column = |alias: usize| i64::try_from(alias).map_err(|_| Missing);
        let old = column(input)?;
        let texts: Vec<_> = (from.texts.iter())
            .filter(|(alias, _)| *alias == old)
            .map(|(_, field)| *field)
            .collect();
        let target = &mut tree.relations[at].select;
        let alias = 1 + target.joins.len() + target.nested.len();
        let new = column(alias)?;
        (target.texts).extend(texts.into_iter().map(|field| (new, field)));
        target.nested.push(nested);
        if let Some(values) = values {
            target.values.insert(alias, values);
        }
        if let Some(read) = read {
            target.reads.insert(alias, read);
        }
    }
    for (at, field, value) in changes {
        Arc::make_mut(&mut tree.relations[at].select.results[field]).value = value;
    }
    Ok(())
}
