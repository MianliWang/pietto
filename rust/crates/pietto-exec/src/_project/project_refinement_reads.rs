//! The relations of R2's pages on MySQL 8.4.12, each read so that the server returns its rows.
//!
//! MySQL merges a CTE of plain rows into each of its readers and computes the others once, into
//! one temporary table. Some statements then go wrong. The emitter has a rule for each kind that
//! it writes (`rerun_relations`, `compares`, `mysql_copies`). The pages have relations of their
//! own, so they ask the same questions about their own SQL, and one more about the recursion that
//! only they write:
//!
//! - where MySQL runs the JOINs of a merged relation once per row of a reader, it can lose or
//!   repeat rows (`misruns`), so that relation ends in a LIMIT and is computed once;
//! - where a recursive member reads a merged relation with JOINs or tests, MySQL runs them again
//!   in each round and can lose or repeat rows, so that relation ends in a LIMIT as well;
//! - where a test reads no field of the tested row, MySQL can drop the filter of a test beside
//!   it, so such a test is compared with 0, which MySQL computes once;
//! - where a statement reads a stored relation twice, MySQL can lose the rows of the second read,
//!   fail (errors 1112, 1114 and 1146) or lose the connection, so each read has its own.
//!
//! A page orders its rows by their keys, tied ones as well, so the relations of a page may be
//! computed in any order and more than once.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_rendering::{
    INNER_JOIN, Joins, NO_JOINS, OUTER_JOIN, both, misruns, test_joins,
};
use pietto_emit::_project::project_sql_emission_rows::{RowValue, value_nodes};

use crate::_project::project_refinement_rendering::{
    Arg, CTE, Expr, Join, Order, Relation, Select, SetQuery, Source, Statement, Syntax, integer,
    syntax_work,
};
use crate::py::{IntOrExpr, SelectOrSetQuery, ValueError};

/// What MySQL does with a CTE.
#[derive(Clone, Copy, PartialEq)]
enum Kept {
    /// It merges it into each reader.
    Merged,
    /// It computes it once, one row whatever the relation reads.
    Row,
    /// It keeps its rows in one table for every reader.
    Table,
}

fn kept(query: &SelectOrSetQuery) -> Kept {
    let SelectOrSetQuery::Select(select) = query else {
        return Kept::Table;
    };
    let holds = |kinds: &[&str]| select.columns.iter().any(|(_, value)| holds(value, kinds));
    let grouped = !select.groups.is_empty();
    if grouped
        || select.distinct
        || select.limit.is_some()
        || holds(&["window", "scalar_query", "exists"])
    {
        Kept::Table
    } else if holds(&["original_aggregate"]) {
        Kept::Row
    } else {
        Kept::Merged
    }
}

/// Whether `value` holds an expression of one of `kinds`.
fn holds(value: &Expr, kinds: &[&str]) -> bool {
    kinds.contains(&value.kind.as_str())
        || value.args.iter().any(|arg| match arg {
            Arg::Expr(e) => holds(e, kinds),
            Arg::Exprs(items) => items.iter().any(|e| holds(e, kinds)),
            Arg::Orders(items) => items.iter().any(|o| holds(&o.value, kinds)),
            _ => false,
        })
}

/// The JOINs of the merged relations of a statement, by name.
type Counted<'a> = HashMap<&'a str, Joins>;

/// The JOINs that MySQL runs as one for `select` once it has merged the relations that it reads.
fn joins(select: &Select, counted: &Counted<'_>) -> Joins {
    let read = (select.source.as_ref()).map_or(NO_JOINS, |item| source_joins(item, counted));
    both(read, tests(select.r#where.as_deref(), counted))
}

fn source_joins(item: &Source, counted: &Counted<'_>) -> Joins {
    match item {
        Source::Relation(relation) => match relation.name.as_slice() {
            [cte] => counted.get(cte.as_str()).copied().unwrap_or(NO_JOINS),
            _ => NO_JOINS,
        },
        Source::Join(join) => {
            let inner = matches!(join.kind.as_str(), "INNER" | "CROSS");
            let own = if inner { INNER_JOIN } else { OUTER_JOIN };
            let sides = both(
                source_joins(&join.left, counted),
                source_joins(&join.right, counted),
            );
            both(both(sides, own), tests(join.condition.as_deref(), counted))
        }
    }
}

/// The JOINs of the tests that a condition holds under AND.
fn tests(condition: Option<&Expr>, counted: &Counted<'_>) -> Joins {
    let Some(condition) = condition else {
        return NO_JOINS;
    };
    let test = |value: &Expr, semijoin| match value.args.first() {
        Some(Arg::Query(SelectOrSetQuery::Select(select))) if value.kind == "exists" => {
            test_joins(joins(select, counted), semijoin)
        }
        _ => NO_JOINS,
    };
    match (condition.kind.as_str(), condition.args.as_slice()) {
        ("and", args) => args.iter().fold(NO_JOINS, |found, arg| match arg {
            Arg::Expr(e) => both(found, tests(Some(e), counted)),
            _ => found,
        }),
        ("not", [Arg::Expr(e)]) => test(e, false),
        _ => test(condition, true),
    }
}

/// The recursive member of a CTE that reads itself.
fn recursive_member(cte: &CTE) -> Option<&SelectOrSetQuery> {
    let SelectOrSetQuery::SetQuery(set) = &cte.query else {
        return None;
    };
    let mut itself = false;
    named(&set.right, &mut |name| {
        itself |= name == cte.name;
        None
    });
    itself.then_some(&set.right)
}

/// The relations whose JOINs MySQL `misruns` in a subquery of the statement, and those with a
/// JOIN or a test that a recursive member reads.
fn misrun(statement: &Statement) -> HashSet<String> {
    let mut counted = Counted::new();
    // Readers follow what they read.
    for cte in &statement.ctes {
        if let SelectOrSetQuery::Select(select) = &cte.query
            && kept(&cte.query) == Kept::Merged
        {
            let joins = joins(select, &counted);
            counted.insert(&cte.name, joins);
        }
    }
    let mut found = HashSet::new();
    let last = SelectOrSetQuery::Select(statement.query.clone());
    for query in (statement.ctes.iter()).map(|cte| &cte.query).chain([&last]) {
        subqueries(query, &mut |select| {
            if misruns(joins(select, &counted)) {
                named(&SelectOrSetQuery::Select(select.clone()), &mut |name| {
                    let joined = counted.get(name).is_some_and(|joins| *joins != NO_JOINS);
                    joined.then(|| found.insert(name.to_owned()));
                    None
                });
            }
        });
    }
    // MySQL 8.4.12 and 8.4.13 repeat and lose rows of a hash antijoin inside a recursion.
    for member in (statement.ctes.iter()).filter_map(|cte| recursive_member(cte)) {
        named(member, &mut |name| {
            let joined = counted.get(name).is_some_and(|joins| *joins != NO_JOINS);
            joined.then(|| found.insert(name.to_owned()));
            None
        });
    }
    found
}

/// Whether each recursive member joins stored relations alone and tests nothing.
fn recursions_hold(statement: &Statement) -> bool {
    let stored: HashSet<&str> = (statement.ctes.iter())
        .filter(|cte| kept(&cte.query) == Kept::Table)
        .map(|cte| cte.name.as_str())
        .collect();
    (statement.ctes.iter()).all(|cte| {
        let mut holds = true;
        if let Some(member) = recursive_member(cte) {
            subqueries(member, &mut |_| holds = false);
            named(member, &mut |name| {
                holds &= stored.contains(name);
                None
            });
        }
        holds
    })
}

/// `statement` with a LIMIT that keeps every row at the end of each relation that is `misrun`: MySQL
/// computes such a relation once. A statement without one stays as it is.
fn settled(mut statement: Statement) -> Statement {
    // A relation that is computed once has no JOINs for the relations over it.
    loop {
        let found = misrun(&statement);
        if found.is_empty() {
            return statement;
        }
        for cte in &mut statement.ctes {
            if let SelectOrSetQuery::Select(select) = &cte.query
                && found.contains(&cte.name)
            {
                *cte = Arc::new(CTE {
                    query: SelectOrSetQuery::Select(Arc::new(Select {
                        limit: Some(IntOrExpr::Int(i64::MAX)),
                        ..(**select).clone()
                    })),
                    ..(**cte).clone()
                });
            }
        }
    }
}

/// `query` with each test of a WHERE that reads no field of the tested row compared with 0.
fn compared(query: &SelectOrSetQuery) -> SelectOrSetQuery {
    fn condition(item: &Arc<Expr>) -> Arc<Expr> {
        match (item.kind.as_str(), item.args.as_slice()) {
            ("and", args) => {
                let args = args.iter().map(|arg| match arg {
                    Arg::Expr(e) => Arg::Expr(condition(e)),
                    other => other.clone(),
                });
                Expr::new("and", args.collect())
            }
            ("exists", [Arg::Query(SelectOrSetQuery::Select(test))]) if rowless(test) => {
                Expr::new("<>", vec![Arg::Expr(item.clone()), Arg::Expr(integer(0))])
            }
            _ => item.clone(),
        }
    }
    match query {
        SelectOrSetQuery::Select(select) => SelectOrSetQuery::Select(Arc::new(Select {
            r#where: select.r#where.as_ref().map(condition),
            ..(**select).clone()
        })),
        SelectOrSetQuery::SetQuery(set) => SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
            left: compared(&set.left),
            right: compared(&set.right),
            ..(**set).clone()
        })),
    }
}

/// Whether the condition of a test reads no row but those of the relations that the test names.
fn rowless(test: &Select) -> bool {
    fn aliases<'a>(item: &'a Source, own: &mut Vec<&'a str>) {
        match item {
            Source::Relation(relation) => own.push(&relation.alias),
            Source::Join(join) => {
                aliases(&join.left, own);
                aliases(&join.right, own);
            }
        }
    }
    fn reads(item: &Expr, own: &[&str]) -> bool {
        match (item.kind.as_str(), item.args.as_slice()) {
            ("ref", [Arg::Str(alias), ..]) => own.contains(&alias.as_str()),
            ("original_scalar", [Arg::Value(value), Arg::Str(alias)]) => {
                value_nodes(value).iter().all(|node| match node {
                    RowValue::SQLStageReference(field) => {
                        let scope = field.scope.as_ref().map_or(alias, |scope| &scope.name);
                        own.contains(&scope.as_str())
                    }
                    RowValue::SQLCapturedReference(_) | RowValue::SQLBlockRead(_) => false,
                    _ => true,
                })
            }
            (_, args) => args.iter().all(|arg| match arg {
                Arg::Expr(e) => reads(e, own),
                Arg::Exprs(items) => items.iter().all(|e| reads(e, own)),
                // No page has a test inside a test.
                Arg::Query(_) | Arg::Orders(_) => false,
                _ => true,
            }),
        }
    }
    let mut own = Vec::new();
    test.source.iter().for_each(|item| aliases(item, &mut own));
    test.r#where.iter().all(|item| reads(item, &own))
}

/// The page that MySQL runs for `statement`: its relations computed once where their JOINs need
/// it, its tests compared where they read no tested row, and one relation for each read of a
/// stored one. A statement that needs none of these stays as it is.
///
/// # Errors
/// `ValueError` REFINEMENT_RESOURCE_LIMIT when the relations hold more than `limit` nodes.
pub(crate) fn mysql_reads(statement: Statement, limit: i64) -> Result<Statement, ValueError> {
    let mut statement = settled(statement);
    for cte in &mut statement.ctes {
        *cte = Arc::new(CTE {
            query: compared(&cte.query),
            ..(**cte).clone()
        });
    }
    // The statement's own SELECT reads one relation and tests nothing.
    apart(statement, limit)
}

/// Whether MySQL returns the rows of a statement, as far as `mysql_reads` answers for it.
pub(crate) fn mysql_reads_hold(statement: &Statement) -> bool {
    misrun(statement).is_empty()
        && recursions_hold(statement)
        && (statement.ctes.iter()).all(|cte| compared(&cte.query) == cte.query)
        && reads_apart(statement)
}

/// The CTEs of a statement that no two reads may share: those that MySQL keeps in a table, and
/// those that it merges and that read one of them.
fn single(statement: &Statement) -> HashSet<&str> {
    let mut found = HashSet::new();
    // Readers follow what they read.
    for cte in &statement.ctes {
        let mut reads = kept(&cte.query) == Kept::Table;
        if kept(&cte.query) == Kept::Merged {
            named(&cte.query, &mut |name| {
                reads |= found.contains(name);
                None
            });
        }
        if reads {
            found.insert(cte.name.as_str());
        }
    }
    found
}

/// Whether no two reads of a MySQL statement share a table: what `apart` leaves.
fn reads_apart(statement: &Statement) -> bool {
    let single = single(statement);
    let mut reads = HashSet::new();
    let mut apart = true;
    let mut visit = |own: &str, query: &SelectOrSetQuery| {
        named(query, &mut |name| {
            apart &= name == own || !single.contains(name) || reads.insert(name.to_owned());
            None
        });
    };
    for cte in &statement.ctes {
        visit(&cte.name, &cte.query);
    }
    visit("", &SelectOrSetQuery::Select(statement.query.clone()));
    apart
}

/// `statement` with a relation of its own for each read of a `single` one. A statement that has
/// them stays as it is.
///
/// # Errors
/// `ValueError` REFINEMENT_RESOURCE_LIMIT when the relations hold more than `limit` nodes.
fn apart(statement: Statement, limit: i64) -> Result<Statement, ValueError> {
    if reads_apart(&statement) {
        return Ok(statement);
    }
    let single = single(&statement);
    let mut reads: HashMap<String, usize> = HashMap::new();
    let mut query = SelectOrSetQuery::Select(statement.query.clone());
    query = numbered(&query, ("", 1), &single, &mut reads);
    let SelectOrSetQuery::Select(query) = query else {
        return Ok(statement);
    };
    // Every reader of a relation stands after it: with the last one first, all reads of a
    // relation have their numbers when its turn comes.
    let (mut relations, mut work) = (Vec::new(), 0);
    for cte in statement.ctes.iter().rev() {
        let mut copies = Vec::new();
        for copy in 1..=reads.get(&cte.name).copied().unwrap_or(1) {
            let cte = CTE {
                name: copied(&cte.name, copy),
                columns: cte.columns.clone(),
                query: numbered(&cte.query, (&cte.name, copy), &single, &mut reads),
            };
            work += syntax_work(Syntax::Cte(&cte), limit - work)?;
            copies.push(Arc::new(cte));
        }
        relations.push(copies);
    }
    let ctes = relations.into_iter().rev().flatten().collect();
    Ok(Statement {
        ctes,
        query,
        recursive: statement.recursive,
    })
}

/// `query`, which belongs to a numbered copy of a relation, with the next number for each read of
/// a `single` relation. A relation that reads itself keeps to its copy.
fn numbered(
    query: &SelectOrSetQuery,
    (own, copy): (&str, usize),
    single: &HashSet<&str>,
    reads: &mut HashMap<String, usize>,
) -> SelectOrSetQuery {
    named(query, &mut |name| {
        if name == own {
            return Some(copied(name, copy));
        }
        single.contains(name).then(|| {
            let read = reads.entry(name.to_owned()).or_default();
            *read += 1;
            copied(name, *read)
        })
    })
}

/// The first copy of a relation keeps its name.
fn copied(name: &str, copy: usize) -> String {
    if copy == 1 {
        name.to_owned()
    } else {
        format!("{name}copy{copy}")
    }
}

/// Each subquery of `query`, those inside another first.
fn subqueries(query: &SelectOrSetQuery, visit: &mut dyn FnMut(&Arc<Select>)) {
    match query {
        SelectOrSetQuery::Select(select) => {
            select
                .columns
                .iter()
                .for_each(|(_, value)| within(value, visit));
            select
                .source
                .iter()
                .for_each(|item| conditions(item, visit));
            select.r#where.iter().for_each(|value| within(value, visit));
            select.groups.iter().for_each(|value| within(value, visit));
            select
                .orders
                .iter()
                .for_each(|item| within(&item.value, visit));
        }
        SelectOrSetQuery::SetQuery(set) => {
            subqueries(&set.left, visit);
            subqueries(&set.right, visit);
        }
    }
}

fn conditions(item: &Source, visit: &mut dyn FnMut(&Arc<Select>)) {
    if let Source::Join(join) = item {
        conditions(&join.left, visit);
        conditions(&join.right, visit);
        join.condition.iter().for_each(|value| within(value, visit));
    }
}

fn within(value: &Expr, visit: &mut dyn FnMut(&Arc<Select>)) {
    for arg in &value.args {
        match arg {
            Arg::Expr(e) => within(e, visit),
            Arg::Exprs(items) => items.iter().for_each(|e| within(e, visit)),
            Arg::Orders(items) => items.iter().for_each(|o| within(&o.value, visit)),
            Arg::Query(query) => {
                subqueries(query, visit);
                if let SelectOrSetQuery::Select(select) = query {
                    visit(select);
                }
            }
            _ => {}
        }
    }
}

/// Another name for a CTE that is read, None to keep it.
type Name<'a> = dyn FnMut(&str) -> Option<String> + 'a;

/// `query` with each name of a CTE that it reads as `name` says, in the order of its text.
fn named(query: &SelectOrSetQuery, name: &mut Name<'_>) -> SelectOrSetQuery {
    match query {
        SelectOrSetQuery::Select(select) => {
            let columns = (select.columns.iter())
                .map(|(label, value)| (label.clone(), expression(value, name)))
                .collect();
            SelectOrSetQuery::Select(Arc::new(Select {
                columns,
                source: select.source.as_ref().map(|item| source(item, name)),
                r#where: select.r#where.as_ref().map(|item| expression(item, name)),
                groups: select.groups.iter().map(|e| expression(e, name)).collect(),
                orders: select.orders.iter().map(|o| order(o, name)).collect(),
                limit: select.limit.as_ref().map(|item| bound(item, name)),
                offset: bound(&select.offset, name),
                distinct: select.distinct,
            }))
        }
        SelectOrSetQuery::SetQuery(set) => SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
            left: named(&set.left, name),
            right: named(&set.right, name),
            kind: set.kind.clone(),
            quantifier: set.quantifier.clone(),
        })),
    }
}

fn source(item: &Source, name: &mut Name<'_>) -> Source {
    match item {
        Source::Relation(relation) => {
            let new = match relation.name.as_slice() {
                [cte] => name(cte),
                _ => None,
            };
            Source::Relation(match new {
                Some(new) => Arc::new(Relation {
                    name: vec![new],
                    alias: relation.alias.clone(),
                }),
                None => relation.clone(),
            })
        }
        Source::Join(join) => Source::Join(Arc::new(Join {
            left: source(&join.left, name),
            right: source(&join.right, name),
            kind: join.kind.clone(),
            condition: join.condition.as_ref().map(|item| expression(item, name)),
        })),
    }
}

fn bound(item: &IntOrExpr, name: &mut Name<'_>) -> IntOrExpr {
    match item {
        IntOrExpr::Int(value) => IntOrExpr::Int(*value),
        IntOrExpr::Expr(value) => IntOrExpr::Expr(expression(value, name)),
    }
}

fn order(item: &Arc<Order>, name: &mut Name<'_>) -> Arc<Order> {
    Arc::new(Order {
        value: expression(&item.value, name),
        direction: item.direction.clone(),
    })
}

fn expression(item: &Arc<Expr>, name: &mut Name<'_>) -> Arc<Expr> {
    let args = (item.args.iter())
        .map(|arg| match arg {
            Arg::Expr(e) => Arg::Expr(expression(e, name)),
            Arg::Exprs(items) => Arg::Exprs(items.iter().map(|e| expression(e, name)).collect()),
            Arg::Orders(items) => Arg::Orders(items.iter().map(|o| order(o, name)).collect()),
            Arg::Query(query) => Arg::Query(named(query, name)),
            other => other.clone(),
        })
        .collect();
    Expr::new(&item.kind, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_project::project_refinement_rendering::r#ref;

    fn read(name: &str) -> Source {
        Source::Relation(Arc::new(Relation {
            name: vec![name.to_owned()],
            alias: "r".to_owned(),
        }))
    }

    fn plain(name: &str) -> Select {
        Select::new(vec![("a".to_owned(), r#ref("r", "a"))], Some(read(name)))
    }

    fn distinct(name: &str) -> Select {
        Select {
            distinct: true,
            ..plain(name)
        }
    }

    fn joined(left: &str, right: &str) -> Select {
        let join = Join {
            left: read(left),
            right: read(right),
            kind: "INNER".to_owned(),
            condition: None,
        };
        Select {
            source: Some(Source::Join(Arc::new(join))),
            ..plain(left)
        }
    }

    fn statement(ctes: Vec<(&str, SelectOrSetQuery)>, query: Select) -> Statement {
        let ctes = (ctes.into_iter())
            .map(|(name, query)| {
                Arc::new(CTE {
                    name: name.to_owned(),
                    columns: vec!["a".to_owned()],
                    query,
                })
            })
            .collect();
        Statement {
            ctes,
            query: Arc::new(query),
            recursive: false,
        }
    }

    fn select(query: Select) -> SelectOrSetQuery {
        SelectOrSetQuery::Select(Arc::new(query))
    }

    /// Each CTE as `name: what it reads`, then what the statement itself reads.
    fn reads(statement: &Statement) -> Vec<String> {
        let show = |own: &str, query: &SelectOrSetQuery| {
            let mut found = vec![format!("{own}:")];
            named(query, &mut |name| {
                found.push(name.to_owned());
                None
            });
            found.join(" ")
        };
        let mut found: Vec<String> = (statement.ctes.iter())
            .map(|cte| show(&cte.name, &cte.query))
            .collect();
        found.push(show("", &SelectOrSetQuery::Select(statement.query.clone())));
        found
    }

    #[test]
    fn a_kept_relation_is_defined_once_for_each_read() {
        // `both` is merged into its two readers, so `kept` is read twice through it.
        let query = statement(
            vec![
                ("source", select(plain("t"))),
                ("kept", select(distinct("source"))),
                ("both", select(joined("source", "kept"))),
            ],
            joined("both", "both"),
        );
        assert!(!reads_apart(&query));
        let done = apart(query, 1000).unwrap_or_else(|e| unreachable!("{}", e.0));
        assert!(reads_apart(&done));
        assert_eq!(
            reads(&done),
            [
                "source: t",
                "kept: source",
                "keptcopy2: source",
                "both: source kept",
                "bothcopy2: source keptcopy2",
                ": both bothcopy2",
            ]
        );
    }

    #[test]
    fn a_statement_without_such_a_read_stays_as_it_is() {
        // A relation of plain rows is merged; an aggregate without groups has one row.
        let total = Expr::new("original_aggregate", Vec::new());
        let one = Select::new(vec![("a".to_owned(), total)], Some(read("source")));
        let query = statement(
            vec![
                ("source", select(plain("t"))),
                ("one", select(one)),
                ("kept", select(distinct("source"))),
            ],
            Select {
                r#where: Some(Expr::new("exists", vec![Arg::Query(select(plain("kept")))])),
                ..joined("one", "one")
            },
        );
        assert!(apart(query.clone(), 1).is_ok_and(|done| done == query));
    }

    #[test]
    fn a_recursive_copy_reads_itself() {
        let fold = SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
            left: select(plain("source")),
            right: select(plain("fold")),
            kind: "union".to_owned(),
            quantifier: "all".to_owned(),
        }));
        let query = statement(
            vec![("source", select(plain("t"))), ("fold", fold)],
            joined("fold", "fold"),
        );
        assert_eq!(
            apart(query, 1000).map(|done| reads(&done)),
            Ok(vec![
                "source: t".to_owned(),
                "fold: source fold".to_owned(),
                "foldcopy2: source foldcopy2".to_owned(),
                ": fold foldcopy2".to_owned(),
            ])
        );
    }

    #[test]
    fn a_relation_whose_joins_run_per_row_is_computed_once() {
        // `chain` holds an outer JOIN beside another; `pair` does not.
        let joins = |outer: &str| {
            let mut select = joined("t", "u");
            if let Some(Source::Join(join)) = &select.source {
                select.source = Some(Source::Join(Arc::new(Join {
                    left: Source::Join(Arc::new(Join {
                        kind: outer.to_owned(),
                        ..(**join).clone()
                    })),
                    right: read("u"),
                    kind: "INNER".to_owned(),
                    condition: None,
                })));
            }
            select
        };
        let tested = |name: &str| Select {
            r#where: Some(Expr::new("exists", vec![Arg::Query(select(plain(name)))])),
            ..plain("t")
        };
        let ctes = || {
            vec![
                ("chain", select(joins("LEFT"))),
                ("pair", select(joins("INNER"))),
            ]
        };
        let limited = |query: Select| {
            let done = settled(statement(ctes(), query));
            assert!(misrun(&done).is_empty());
            let limit = |cte: &Arc<CTE>| match &cte.query {
                SelectOrSetQuery::Select(select) => select.limit.is_some(),
                SelectOrSetQuery::SetQuery(_) => false,
            };
            done.ctes.iter().map(limit).collect::<Vec<_>>()
        };
        assert_eq!(limited(tested("chain")), [true, false]);
        assert_eq!(limited(tested("pair")), [false, false]);
        // Read once, by a FROM.
        assert_eq!(limited(joined("chain", "pair")), [false, false]);
    }

    #[test]
    fn a_recursive_member_joins_stored_relations() {
        let next = |right| {
            let step = SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
                left: select(plain("t")),
                right: select(right),
                kind: "UNION".to_owned(),
                quantifier: "ALL".to_owned(),
            }));
            let ctes = vec![("next", select(joined("t", "t"))), ("pairs", step)];
            statement(ctes, plain("pairs"))
        };
        let merged = next(joined("pairs", "next"));
        assert!(!recursions_hold(&merged) && !mysql_reads_hold(&merged));
        let done = mysql_reads(merged, 1000).unwrap_or_else(|e| unreachable!("{}", e.0));
        assert!(mysql_reads_hold(&done));
        assert!((done.ctes.first()).is_some_and(|cte| kept(&cte.query) == Kept::Table));
        // A test of the member itself has no such form: no page writes one.
        let test = Expr::new("exists", vec![Arg::Query(select(plain("t")))]);
        let tested = Select {
            r#where: Some(Expr::new("not", vec![Arg::Expr(test)])),
            ..plain("pairs")
        };
        assert!(!mysql_reads_hold(&next(tested)));
        // No recursion: the relation stays merged.
        let once = next(joined("t", "next"));
        assert!(mysql_reads(once.clone(), 1000).is_ok_and(|done| done == once));
    }

    #[test]
    fn a_test_that_reads_no_tested_row_is_compared_with_0() {
        let test = |alias: &str| {
            let condition = Expr::new(
                "=",
                vec![Arg::Expr(r#ref("r", "a")), Arg::Expr(r#ref(alias, "a"))],
            );
            let test = Select {
                r#where: Some(condition),
                ..plain("u")
            };
            Expr::new("exists", vec![Arg::Query(select(test))])
        };
        let once = |test| Expr::new("<>", vec![Arg::Expr(test), Arg::Expr(integer(0))]);
        // The tested row is `t`'s; a test that must not hold is no semijoin.
        let not = Expr::new("not", vec![Arg::Expr(test("r"))]);
        let tests = |first| {
            let tests = [first, test("t"), not.clone()];
            let tested = Select {
                r#where: Some(Expr::new("and", tests.map(Arg::Expr).into())),
                ..plain("t")
            };
            statement(vec![("kept", select(tested))], plain("kept"))
        };
        assert!(!mysql_reads_hold(&tests(test("r"))));
        let done = mysql_reads(tests(test("r")), 1000);
        assert_eq!(done, Ok(tests(once(test("r")))));
        assert!(done.is_ok_and(|done| mysql_reads_hold(&done)));
    }

    #[test]
    fn copies_past_the_limit_are_refused() {
        // Each relation reads the one before it twice: 2^30 copies of the first.
        let names: Vec<String> = (0..31).map(|n| format!("unit{n}")).collect();
        let mut ctes = vec![("unit0", select(distinct("t")))];
        for pair in names.windows(2) {
            if let [before, name] = pair {
                ctes.push((name.as_str(), select(joined(before, before))));
            }
        }
        let query = statement(ctes, plain("unit30"));
        assert!(apart(query, 10_000).is_err_and(|e| e.0 == "REFINEMENT_RESOURCE_LIMIT"));
    }
}
