#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: what MySQL makes of the relations that a statement defines as CTEs.
//!
//! MySQL merges a CTE into its reader when it has no DISTINCT, GROUP BY, LIMIT or window and no
//! output with a subquery beside a column of its row that is not a constant, as no column of the
//! derived table of a FULL JOIN is. Its columns then are no columns any more, and MySQL 8.4
//! misreads some of them: it takes a key for an output (`Reader::names_apart`), does not find a
//! key in a HAVING (`Reader::misreads`) and computes a column for a row that an outer JOIN left
//! out, where the column is NULL. Such a column's CTE stays apart from a reader that reads it in
//! another way than MySQL was seen to read right (`reads_right`). MySQL misreads a CTE that it
//! does not merge too, by a hash key that it gives the CTE (`Ctes::hashes_apart`).

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use pietto_ir::ir::model::{
    _field_refs, BinaryIR, CallIR, ComparisonIR, ExistsIR, ExpressionIR, FieldId, FieldRefIR,
    FieldRefRewrite, IsNullIR, JoinIR, JoinKindIR, LiteralIR, MembershipIR, NamedWindowLocalSpecIR,
    NullabilityIR, RelationIR, StaticValue, SymbolId, SymbolNamespace, TypeKindIR, TypeRefIR,
    field_rewrite, rewrite_local_spec,
};

use crate::sql::expressions::_builtin_type_name;
use crate::sql::joins::{_exists_keyword, ConditionOf, full_join_key, joined_tests, rowless};
use crate::sql::mysql_expressions::{
    _FUNCTION_ARITIES, holds, is_choice, is_computed_once, is_double_key, is_guard, is_literal,
    is_split, render_mysql_expression, with_reader,
};
use crate::sql::mysql_extremes::{Comparison, Computed, Held, Test, misread};
use crate::sql::mysql_guards::{Reading, Told, guard_tested, keep};
use crate::sql::mysql_laterals::{Select, kept_apart};
use crate::sql::mysql_relations::{_join_aliases, _relation_input_sql};
use crate::sql::mysql_zeros::{Kept, Operand, ZeroTest, range_test, zero_test};
use crate::sql::relations::{
    _exists_reads, _relation_uses_qualified_fields, Relations, Sources, casefold, generated,
    is_window, relation_expressions, source_order,
};
use crate::sql::render::statement;
use crate::sql::window_strategy::{_runtime_semantic_value, window_spec_of};

/// What MySQL makes of the relations of an emission's statements, decided once for each.
#[derive(Debug, Default)]
pub struct Ctes {
    described: HashMap<Arc<SymbolId>, Described>,
    /// The relations that MySQL would merge and must not: their CTEs end in a LIMIT.
    pub kept: HashSet<Arc<SymbolId>>,
    /// Those of them that only `Ctes::rerun` keeps.
    pub rerun: HashSet<Arc<SymbolId>>,
    /// What MySQL must not merge beside a LATERAL table, each with whether it ends in the LIMIT,
    /// and in `KEPT_APART` otherwise (`mysql_laterals`).
    pub apart: HashMap<Part, bool>,
}

/// A relation, or the inputs before its last JOINs, as many as are given.
pub type Part = (Arc<SymbolId>, Option<usize>);

/// What MySQL makes of one relation, in whichever statement.
#[derive(Debug)]
struct Described {
    /// The relation as its SQL is written.
    relation: Arc<RelationIR>,
    /// Whether MySQL merges its CTE into a reader.
    merges: bool,
    columns: HashMap<String, Column>,
    /// The types of its outputs that `Ctes::type_of` finds.
    types: HashMap<String, Stated>,
    /// What it tells a reader that MySQL merges it into.
    told: Told,
    /// The CTEs that MySQL must not merge into it.
    kept: HashSet<Arc<SymbolId>>,
    /// The CTEs that MySQL must not push its conditions into.
    limited: HashSet<Arc<SymbolId>>,
    /// The relations that it reads, once for each read.
    reads: Vec<Arc<SymbolId>>,
    /// The columns of CTEs that it compares by equality.
    compared: Vec<CteColumn>,
    /// Whether MySQL may know a row that it reads beforehand, and drop the keys of that row.
    fixed: bool,
    /// The JOINs of its SQL (`Ctes::chains`), but for its tests.
    joins: Joins,
}

/// The JOINs that MySQL runs as one once it has merged each CTE that it can: the outer ones, all of
/// them with the semijoins, and the antijoins. Two of each are enough to know.
type Joins = [usize; 3];

const NO_JOINS: Joins = [0; 3];

/// What SQL that is the build input of an antijoin runs beside: the antijoin.
const BUILT: Joins = [0, 1, 0];

fn both(one: Joins, other: Joins) -> Joins {
    std::array::from_fn(|kind| (one[kind] + other[kind]).min(2))
}

/// Whether MySQL 8.4.12 can return wrong rows where it runs these JOINs once per outer row: when
/// it runs a hash join again whose build input is an outer hash join or a hash antijoin, that
/// input's first row is the last one of the run before (b-myd/REPORT.md 1.3, b-en14/PREP.md 3).
/// Antijoins alone build on the tables that they test.
fn misruns([outer, joins, anti]: Joins) -> bool {
    outer > 0 && joins > 1 || anti > 0 && joins > 0
}

/// The JOIN that MySQL makes of a test.
fn tested(semijoin: bool) -> Joins {
    if semijoin { [0, 1, 0] } else { [0, 0, 1] }
}

/// The JOINs that a test adds with those `inside` its SQL: a semijoin's stand beside its reader's,
/// but an antijoin's SQL is its build input.
fn test_joins(semijoin: bool, inside: Joins) -> Joins {
    if semijoin {
        both(tested(true), inside)
    } else if misruns(both(BUILT, inside)) {
        both(tested(false), BUILT)
    } else {
        tested(false)
    }
}

/// The JOINs that the tests of a condition add. `joins` gives those that a relation brings.
fn condition_joins(
    condition: Option<&ExpressionIR>,
    of: ConditionOf,
    joins: &dyn Fn(&SymbolId) -> Joins,
) -> Joins {
    let tests = condition.map_or(Vec::new(), |item| joined_tests(item, of));
    tests.into_iter().fold(NO_JOINS, |count, (test, semijoin)| {
        let inside = condition_joins(Some(&test.predicate), ConditionOf::Any, joins);
        both(
            count,
            test_joins(semijoin, both(joins(&test.target), inside)),
        )
    })
}

/// A CTE that MySQL does not merge, and the name of one of its columns.
type CteColumn = (Arc<SymbolId>, String);

pub(super) fn digest(value: &impl Hash) -> u64 {
    let mut digest = DefaultHasher::new();
    value.hash(&mut digest);
    digest.finish()
}

/// A column of a table or a relation as MySQL finds it in a reader.
#[derive(Debug, Clone, Default)]
pub struct Column {
    /// The alias of the table that stores it, below the merged CTEs; None for a column that
    /// MySQL computes in the reader.
    table: Option<String>,
    /// The CTE that stores it.
    cte: Option<CteColumn>,
    /// For a computed column that reads no other, a digest of its SQL and whether that is a plain
    /// constant.
    constant: Option<(u64, bool)>,
    /// Whether it is computed from a computed constant that an outer JOIN below may leave out.
    holds_lost: bool,
    /// A digest of its SQL after MySQL merges the CTEs below it, with each stored column known by
    /// the alias of its table where a CTE reads it; None after a FULL JOIN.
    merged: Option<u64>,
    /// Whether it is computed and may have a value in a row whose stored columns are all NULL.
    filled: bool,
    /// For such a column, the outer JOINs, of the reader or below, that may leave out its row,
    /// each known by the inputs through which the reader reaches it (`Reader::column`).
    lost: BTreeSet<u64>,
    /// The CTEs that such an outer JOIN reads, whose rows it leaves out.
    lost_by: HashSet<Arc<SymbolId>>,
    /// The stored tables, likewise known, without whose row MySQL knows that it is NULL: by an
    /// operand that no choice (`is_choice`) holds. For each, the outer JOINs, likewise known, that
    /// may leave out that row. None where there are too many to tell apart.
    nulls: BTreeMap<u64, BTreeSet<u64>>,
    /// The CTEs, or derived tables in them, where MySQL would compute such a column for a
    /// condition on this one.
    pub limited: HashSet<Arc<SymbolId>>,
}

/// The outer JOINs, and the tables, that a column tells apart; beyond, it keeps one JOIN that no
/// condition removes.
const JOINS: usize = 16;

impl Column {
    /// A column that the table `alias` of the reader stores.
    fn stored(alias: &str) -> Column {
        Column {
            table: Some(alias.to_owned()),
            nulls: BTreeMap::from([(0, BTreeSet::new())]),
            ..Column::default()
        }
    }

    fn is_lost(&self) -> bool {
        !self.lost.is_empty()
    }

    /// Whether it is, or `holds_lost`, a constant that MySQL computes, such as `-1`.
    fn is_computed_constant(&self) -> bool {
        self.holds_lost || matches!(self.constant, Some((_, false)))
    }

    /// Whether MySQL forgets that it is NULL for such a row when it pushes a condition on it
    /// down. It does not for a constant.
    fn forgotten(&self) -> bool {
        self.is_lost() && self.constant.is_none()
    }
}

impl Ctes {
    /// The relations of one statement as its SQL is written, or, with the ones to keep apart from
    /// their readers in it (`kept`), what the statement is described anew from. Each
    /// relation comes after those it reads, the SELECT itself last.
    pub fn statement(
        &mut self,
        statement: &[&Arc<RelationIR>],
        sources: &Sources,
        relations: &Relations,
    ) -> Result<Vec<Arc<RelationIR>>, Box<Self>> {
        let mut written = Vec::new();
        let mut kept = self.kept.clone();
        for item in statement {
            if !self.described.contains_key(&item.symbol) {
                let described = self.describe(item, sources, relations);
                self.described.insert(item.symbol.clone(), described);
            }
            let described = &self.described[&item.symbol];
            written.push(described.relation.clone());
            kept.extend(described.kept.iter().cloned());
        }
        guard_tested(&mut written, &|relation| self.told(relation));
        let mut rerun = self.rerun.clone();
        if kept.len() == self.kept.len() {
            rerun.extend(self.rerun(&written));
            kept.extend(rerun.iter().cloned());
        }
        let mut apart = self.apart.clone();
        if kept.len() == self.kept.len() {
            for (part, limit) in self.laterals(&written) {
                *apart.entry(part).or_default() |= limit;
            }
        }
        if kept.len() > self.kept.len() || apart != self.apart {
            return Err(Box::new(Self {
                kept,
                rerun,
                apart,
                ..Self::default()
            }));
        }
        self.hashes_apart(&mut written);
        self.zeros_apart(&mut written);
        self.zeros_in_order(&mut written);
        // After them: a sum with zero gives MySQL no column to look up by.
        equalities_apart(&mut written);
        memberships_apart(&mut written);
        // After `equalities_apart`, which looks for equalities of two columns.
        self.pushes_apart(&mut written);
        // Last: it reads the conditions as the passes before it write them.
        self.extremes_apart(&mut written);
        Ok(written)
    }

    fn describe(
        &self,
        relation: &Arc<RelationIR>,
        sources: &Sources,
        relations: &Relations,
    ) -> Described {
        // The alias of the FROM input where its SQL has no JOINs.
        let from = |relation: &RelationIR| match _relation_input_sql(
            &relation.source.target,
            sources,
            relations,
        ) {
            Ok((_, name)) if !_relation_uses_qualified_fields(relation) => name,
            _ => relation.source.name.clone(),
        };
        let relation = &grouped_distinct(relation);
        let relation = &self.reader(relation, &from(relation)).nullifs_coalesced();
        let mut written = match self.reader(relation, &from(relation)).names_apart() {
            Some(apart) => Arc::new(apart),
            None => relation.clone(),
        };
        if counts_by_index(&written) {
            let keys = written.group_keys.iter().filter(|key| is_field(key));
            let keys: Vec<_> = keys.map(coalesced).collect();
            Arc::make_mut(&mut written).group_keys.extend(keys);
        }
        let from = from(&written);
        let reader = self.reader(&written, &from);
        // An output reads its fields after every JOIN, a field of a FULL JOIN's derived table as
        // a column of that table, which is no constant to MySQL.
        let joins = written.joins.len();
        let constant = |field: &FieldRefIR| reader.column(field, joins).constant.is_some();
        let merges = merges(&written, &constant)
            && !self.kept.contains(&relation.symbol)
            && !self.apart.contains_key(&(relation.symbol.clone(), None));
        let columns = (written.projections.iter())
            .filter_map(|item| Some((item.name.clone()?, reader.output(&item.expression, merges))))
            .collect();
        let types = (written.projections.iter())
            .filter_map(|item| {
                Some((
                    item.name.clone()?,
                    self.type_of(&written, &item.expression)?,
                ))
            })
            .collect();
        let (kept, limited) = reader.apart();
        let (reads, compared) = (reader.reads(), reader.compared());
        let fixed = reader.fixed();
        let (_, chained) = self.chains(&written, false, &|input| self.joins(input));
        let apart = self.apart.get(&(relation.symbol.clone(), None));
        // The CTE of a QUALIFY ends in a LIMIT too.
        let read = if merges {
            Reading::Merged
        } else if written.limit.is_some()
            || written.qualify.is_some()
            || self.kept.contains(&relation.symbol)
            || apart.is_some_and(|limit| *limit || !written.order_by.is_empty())
        {
            Reading::Stored
        } else {
            Reading::Pushed
        };
        let filled = |field: &FieldRefIR| reader.column(field, joins).filled;
        let (relation, told) = keep(&written, read, &|relation| self.told(relation), &filled);
        Described {
            relation,
            merges,
            columns,
            types,
            told,
            kept,
            limited,
            reads,
            compared,
            fixed,
            joins: chained,
        }
    }

    pub fn reader<'a>(&'a self, relation: &'a RelationIR, from: &'a str) -> Reader<'a> {
        let mut reader = Reader {
            ctes: self,
            relation,
            from,
            chains: self.chains(relation, false, &|input| self.joins(input)).0,
            removed: HashMap::new(),
            rejected: HashSet::new(),
            keys: OnceCell::new(),
        };
        (reader.removed, reader.rejected) = reader.removed();
        reader
    }

    /// The column `name` of `target`, which its reader knows by `alias`.
    fn column(&self, target: &Arc<SymbolId>, name: &str, alias: &str) -> Column {
        let cte = self.described.get(target);
        let found = cte.and_then(|cte| cte.columns.get(name));
        let column = found.cloned().unwrap_or_default();
        if cte.is_some_and(|cte| cte.merges) {
            return column;
        }
        Column {
            cte: cte.map(|_| (target.clone(), name.to_owned())),
            merged: Some(digest(&(alias, name))),
            limited: column.limited,
            ..Column::stored(alias)
        }
    }

    fn told(&self, relation: &SymbolId) -> Option<&Told> {
        self.described.get(relation).map(|cte| &cte.told)
    }

    /// Whether MySQL merges the CTE of `relation` into its readers, as described; a relation not
    /// described counts as one that it stores.
    pub fn merges(&self, relation: &SymbolId) -> bool {
        self.described.get(relation).is_some_and(|cte| cte.merges)
    }

    /// The CTEs of `statement` that MySQL must materialize as they are: those kept apart, and
    /// those that it must not push a condition into.
    pub fn limited(&self, statement: &[Arc<RelationIR>]) -> HashSet<Arc<SymbolId>> {
        (statement.iter())
            .flat_map(|item| &self.described[&item.symbol].limited)
            .chain(&self.kept)
            .chain(
                (self.apart.iter()).filter_map(|((relation, inputs), limit)| {
                    (*limit && inputs.is_none()).then_some(relation)
                }),
            )
            .cloned()
            .collect()
    }

    /// The CTEs that MySQL may merge into the NULL-extended side of an outer JOIN of one of
    /// `statement`, at once or through another such CTE, those of `apart` among them.
    pub fn nullable(&self, statement: &[Arc<RelationIR>]) -> HashSet<Arc<SymbolId>> {
        let mut found = HashSet::new();
        for reader in statement.iter().rev() {
            let nullable = found.contains(&reader.symbol);
            let from = std::iter::once((&reader.source.target, None));
            let joined = reader.joins.iter().map(|join| {
                let input = &reader.inputs[join.target_input as usize];
                (&input.target, Some(join.kind))
            });
            for (position, (target, kind)) in from.chain(joined).enumerate() {
                let extended = is_extended(reader, position, kind);
                let row = kind.is_none_or(|kind| _exists_keyword(kind).is_none());
                if row && self.merged(target) && (nullable || extended) {
                    found.insert(target.clone());
                }
            }
        }
        found
    }

    /// The JOINs that a relation brings to its reader, but for its tests: none if MySQL stores it.
    fn joins(&self, relation: &SymbolId) -> Joins {
        let cte = self.described.get(relation).filter(|cte| cte.merges);
        cte.map_or(NO_JOINS, |cte| cte.joins)
    }

    /// Whether MySQL would merge the CTE of `relation`, `apart` or not.
    fn merged(&self, relation: &Arc<SymbolId>) -> bool {
        self.merges(relation)
            || self.apart.contains_key(&(relation.clone(), None)) && !self.kept.contains(relation)
    }

    /// The position of the first JOIN of `relation` whose earlier inputs its SQL reads from a
    /// derived table of their own, that after the last JOIN for the WHERE, and whether the
    /// derived table ends in a LIMIT.
    pub fn chain(&self, relation: &RelationIR) -> Option<(usize, bool)> {
        let (chains, _) = self.chains(relation, false, &|input| self.joins(input));
        chains.first().copied()
    }

    /// The position of each such JOIN, and the JOINs of the relation after its last derived table,
    /// with its semijoins and antijoins where its tests are not compared (`tests`). MySQL runs the
    /// earlier inputs of a RIGHT JOIN once per row of the joined one, and those of a FULL JOIN in
    /// the second part of its emulation, so where these JOINs are ones that it `misruns` they end
    /// in a LIMIT. The inputs of `apart` end as it says. `joins` gives those that an input brings.
    fn chains(
        &self,
        relation: &RelationIR,
        tests: bool,
        joins: &dyn Fn(&SymbolId) -> Joins,
    ) -> (Vec<(usize, bool)>, Joins) {
        // A later part of the relation's SQL holds its last JOINs.
        let apart = |position: usize| {
            let after = relation.joins.len() - position;
            let part = (relation.symbol.clone(), Some(after));
            self.apart.get(&part).copied().filter(|_| position > 0)
        };
        let (mut found, mut count) = (Vec::new(), joins(&relation.source.target));
        for (position, join) in relation.joins.iter().enumerate() {
            let rerun = extends(join) && misruns(count);
            if rerun || apart(position).is_some() {
                found.push((position, rerun || apart(position) == Some(true)));
                count = NO_JOINS;
            }
            if join.kind == JoinKindIR::Full {
                // The derived table of its emulation holds it.
                count = NO_JOINS;
                continue;
            }
            let bare = tests && !relation.joins[position..].iter().any(|join| extends(join));
            let input = joins(&relation.inputs[join.target_input as usize].target);
            let tested = |of| condition_joins(join.condition.as_ref(), of, joins);
            if _exists_keyword(join.kind).is_some() {
                let semijoin = join.kind == JoinKindIR::Semi;
                if bare && !(semijoin && rowless(join)) {
                    let inside = both(input, tested(ConditionOf::Rerun));
                    count = both(count, test_joins(semijoin, inside));
                }
                continue;
            }
            let outer = matches!(join.kind, JoinKindIR::Left | JoinKindIR::Right);
            count = both(count, both([usize::from(outer), 1, 0], input));
            if bare && !outer {
                count = both(count, tested(ConditionOf::Statement));
            }
        }
        if let Some(limit) = apart(relation.joins.len()) {
            found.push((relation.joins.len(), limit));
            count = NO_JOINS;
        }
        if tests {
            let filter = relation.filter.as_ref().map(|item| &item.expression);
            count = both(
                count,
                condition_joins(filter, ConditionOf::Statement, joins),
            );
        }
        (found, count)
    }

    /// What `mysql_laterals` keeps apart in `statement`.
    fn laterals(&self, statement: &[Arc<RelationIR>]) -> HashMap<Part, bool> {
        let latest = |item: &Arc<RelationIR>| item.joins.iter().any(|join| join.latest.is_some());
        if !statement.iter().any(latest) {
            return HashMap::new();
        }
        let mut laterals = Laterals::default();
        let nullable = self.nullable(statement);
        for item in statement {
            let merges = self.merged(&item.symbol);
            // The inputs that end in a LIMIT anyway.
            let part = |position| (item.symbol.clone(), Some(item.joins.len() - position));
            let (chains, _) = self.chains(item, false, &|input| self.joins(input));
            let (apart, limited): (Vec<_>, Vec<_>) = (chains.iter().map(|(position, _)| *position))
                .partition(|position| self.apart.contains_key(&part(*position)));
            laterals.relation(
                item,
                merges,
                !nullable.contains(&item.symbol),
                &limited,
                &apart,
            );
        }
        let found = kept_apart(&laterals.selects);
        (found.into_iter())
            .filter_map(|(select, limit)| Some((laterals.parts.remove(&select)?, limit)))
            .collect()
    }

    /// The CTEs of `statement` whose JOINs MySQL `misruns` once merged, as an outer JOIN
    /// NULL-extends them or an `any` whose test reads the outer row, or a semi or anti JOIN, reads
    /// them. They are found in the order of their definitions, as the JOINs of one that ends in a
    /// LIMIT count no more in its readers.
    fn rerun(&self, statement: &[Arc<RelationIR>]) -> HashSet<Arc<SymbolId>> {
        let nullable = self.nullable(statement);
        let limited = self.limited(statement);
        // Each relation that SQL reads which MySQL may run once per outer row, and the tests that
        // MySQL joins beside it there.
        let mut read: HashMap<Arc<SymbolId>, Joins> = HashMap::new();
        let mut rerun = |target: &Arc<SymbolId>, tests: Vec<(&Arc<ExistsIR>, bool)>| {
            // The SQL of an antijoin, as its build input, runs apart from the rest.
            let mut inputs = vec![(target, NO_JOINS, tests)];
            while let Some((target, mut beside, mut pending)) = inputs.pop() {
                let mut targets = vec![target];
                while let Some((test, semijoin)) = pending.pop() {
                    beside = both(beside, tested(semijoin));
                    let inside = joined_tests(&test.predicate, ConditionOf::Any);
                    if semijoin {
                        targets.push(&test.target);
                        pending.extend(inside);
                    } else {
                        inputs.push((&test.target, BUILT, inside));
                    }
                }
                for target in targets {
                    let known = read.entry(target.clone()).or_default();
                    *known = std::array::from_fn(|kind| beside[kind].max(known[kind]));
                }
            }
        };
        for reader in statement {
            if is_extended(reader, 0, None) {
                rerun(&reader.source.target, Vec::new());
            }
            for (position, join) in reader.joins.iter().enumerate() {
                let target = &reader.inputs[join.target_input as usize].target;
                if _exists_keyword(join.kind).is_none() {
                    if is_extended(reader, position + 1, Some(join.kind)) {
                        rerun(target, Vec::new());
                    }
                } else if !rowless(join) {
                    let condition = join.condition.as_ref();
                    rerun(
                        target,
                        condition.map_or(Vec::new(), |item| joined_tests(item, ConditionOf::Rerun)),
                    );
                }
            }
            for test in _exists_reads(reader) {
                if !test.captures.is_empty() {
                    rerun(
                        &test.target,
                        joined_tests(&test.predicate, ConditionOf::Any),
                    );
                }
            }
        }
        let mut counted: HashMap<&SymbolId, Joins> = HashMap::new();
        let mut found = HashSet::new();
        for item in statement {
            let symbol = &*item.symbol;
            if !self.merges(symbol) || limited.contains(symbol) {
                continue;
            }
            let of = |input: &SymbolId| counted.get(input).copied().unwrap_or_default();
            let (_, joins) = self.chains(item, !nullable.contains(symbol), &of);
            let beside = read.get(&item.symbol);
            if joins != NO_JOINS && beside.is_some_and(|&beside| misruns(both(joins, beside))) {
                found.insert(item.symbol.clone());
            } else {
                counted.insert(symbol, joins);
            }
        }
        found
    }

    /// Write the Floats that an equality compares as sums with 0.0 where MySQL may look one of
    /// them up in a temporary table: over the rows of a relation that MySQL stores, and in an
    /// `any` that compares two columns, or a column of the row outside with a constant. MySQL 8.4
    /// keeps -0.0 apart from 0.0 in some of those tables, and the sum is 0.0 for both. The rows of
    /// source tables, joined or not, keep the bare columns and so their indexes.
    fn zeros_apart(&self, statement: &mut [Arc<RelationIR>]) {
        let limited = self.limited(statement);
        let mut stored = HashSet::new();
        for item in statement {
            // Its clauses read its own outputs by name alone.
            let name = item.name.clone();
            with_reader(&name, || {
                let reads = |any: bool| {
                    (item.joins.iter())
                        .filter(|join| _exists_keyword(join.kind).is_some() == any)
                        .any(|join| {
                            stored.contains(&item.inputs[join.target_input as usize].target)
                        })
                };
                // MySQL stores the derived table of a chain.
                let rows = stored.contains(&item.source.target)
                    || reads(false)
                    || self.chain(item).is_some()
                    || (item.joins.iter())
                        .any(|join| join.latest.is_some() || join.kind == JoinKindIR::Full);
                let tests = rows || reads(true);
                let mut apart = (**item).clone();
                // MySQL stores the rows that a QUALIFY tests.
                let qualify = apart.qualify.take().map(|mut item| {
                    let part = &mut Arc::make_mut(&mut item).expression;
                    *part = zeros_apart(part, &stored, true, None);
                    item
                });
                for place in places(&mut apart) {
                    match place {
                        Place::Expression(part) => *part = zeros_apart(part, &stored, rows, None),
                        Place::Condition(part, any) => {
                            let over_stored = if any.is_some() { tests } else { rows };
                            *part = zeros_apart(part, &stored, over_stored, any.map(Own::Input));
                        }
                        // A relationship's equalities are lowered into the condition of its JOIN, and
                        // the keys of a named window are fields.
                        Place::Field(_) | Place::Window(_) => {}
                    }
                }
                apart.qualify = qualify;
                if rows || limited.contains(&item.symbol) || !self.merges(&item.symbol) {
                    stored.insert(item.symbol.clone());
                }
                if apart != **item {
                    *item = Arc::new(apart);
                }
            });
        }
    }

    /// Write the relations of a statement so that MySQL takes no hash key for a sorted index.
    /// MySQL 8.4 hashes a CTE that the statement reads more than once by each column that a
    /// condition compares by equality. Then it may group or sort by that key, which gives the
    /// wrong groups or top rows, or read a range of it, which fails with error 1112 or brings
    /// the server down.
    fn hashes_apart(&self, statement: &mut [Arc<RelationIR>]) {
        let mut times: HashMap<&Arc<SymbolId>, usize> = HashMap::new();
        for (later, item) in statement.iter().rev().enumerate() {
            let described = &self.described[&item.symbol];
            let merged = described.merges && later > 0;
            let own = if merged {
                times.get(&item.symbol).copied()
            } else {
                Some(1)
            };
            for target in &described.reads {
                let count = times.entry(target).or_default();
                *count = count.saturating_add(own.unwrap_or(0));
            }
        }
        let hashed: HashSet<&CteColumn> = (statement.iter())
            .flat_map(|item| &self.described[&item.symbol].compared)
            .filter(|(cte, _)| times.get(cte).is_some_and(|count| *count > 1))
            .collect();
        if hashed.is_empty() {
            return;
        }
        for item in statement {
            let reader = self.reader(item, "");
            let is_hashed = |key: &ExpressionIR| {
                let column = match key {
                    ExpressionIR::FieldRefIR(key) => reader.column(key, item.joins.len()),
                    ExpressionIR::AnyFieldIR(key) => self.column(&key.relation, &key.name, ""),
                    _ => return false,
                };
                column.cte.is_some_and(|column| hashed.contains(&column))
            };
            let grouped = !item.group_keys.is_empty();
            let top = !grouped && item.limit.is_some() && item.qualify.is_none();
            let order = item.order_by.iter().filter(|_| top);
            let keys: Vec<_> = (item.group_keys.iter())
                .chain(order.map(|key| &key.expression))
                .collect();
            // MySQL reads them by the hash key when it drops every other key, as one that is a
            // constant or equals a hashed column, and for groups also every other table, or
            // needs only the first groups in the order of the keys.
            let fixed = self.described[&item.symbol].fixed;
            let first =
                item.limit.is_some() && (item.order_by.iter()).all(|key| is_field(&key.expression));
            let alone = (fixed
                || (keys.iter()).all(|key| {
                    is_hashed(key) || reader.is_constant(key) || reader.equals(key, &is_hashed)
                }))
                && (fixed || first || item.joins.is_empty());
            // For the top rows, also of groups, the first such key whatever the other keys:
            // MySQL may drop those of a table that it joins by its unique key on the hashed one.
            let rows = item.limit.is_some() && (top || grouped && !item.order_by.is_empty());
            let count = if alone { keys.len() } else { usize::from(rows) };
            let mut apart = (**item).clone();
            let hashed_keys = (keys.iter().enumerate()).filter(|(_, key)| is_hashed(key));
            for (position, key) in hashed_keys.take(count) {
                let key = coalesced(key);
                if top {
                    Arc::make_mut(&mut apart.order_by[position]).expression = key;
                } else if !(apart.group_keys.iter())
                    .any(|known| placeless(known) == placeless(&key))
                {
                    apart.group_keys.push(key);
                }
            }
            for place in places(&mut apart) {
                match place {
                    Place::Expression(part) => {
                        *part = range_apart(part, &is_hashed, false, false, false);
                    }
                    Place::Condition(part, any) => {
                        *part = range_apart(part, &is_hashed, true, any.is_some(), false);
                    }
                    Place::Field(_) | Place::Window(_) => {}
                }
            }
            if apart != **item {
                *item = Arc::new(apart);
            }
        }
    }

    /// Write what MySQL may take from the wrong keys of an index (`mysql_extremes`) so that it reads
    /// the rows. The conditions that count are those of the relation and of the relations below it
    /// that MySQL merges, down to the table.
    fn extremes_apart(&self, statement: &mut [Arc<RelationIR>]) {
        let mut merged: HashMap<Arc<SymbolId>, Rows> = HashMap::new();
        for item in statement {
            let source = &item.source.target;
            let below = merged.get(source);
            if !item.joins.is_empty() || below.is_none() && self.described.contains_key(source) {
                continue;
            }
            let mut rows = below.cloned().unwrap_or_default();
            if let Some(filter) = &item.filter {
                rows.tests.push(Arc::new(rows.test(&filter.expression)));
            }
            if self.merges(&item.symbol) {
                let columns = (item.projections.iter())
                    .filter_map(|item| Some((item.name.clone()?, rows.read(&item.expression))))
                    .collect();
                rows.columns = Some(columns);
                merged.insert(item.symbol.clone(), rows);
            } else if let Some(apart) = rows.apart(item) {
                *item = Arc::new(apart);
            }
        }
    }

    /// Write the equalities of a Float with a value that can be zero so that MySQL answers none from an
    /// index that it reads in order (`mysql_zeros`): the SQL of the relations holds an ORDER BY, a MIN
    /// or a MAX. `mysql_relations::read_group_keys` can write a MIN for a computed key and for a key
    /// that a HAVING reads.
    fn zeros_in_order(&self, statement: &mut [Arc<RelationIR>]) {
        let ordered = |item: &Arc<RelationIR>| {
            let mut parts = item.projections.iter().map(|item| &item.expression);
            let mut keys = item.group_keys.iter();
            let having = item.result_predicate.as_ref();
            !item.order_by.is_empty()
                || keys.any(|key| !matches!(key, ExpressionIR::FieldRefIR(_)))
                || having.is_some_and(|item| reads_column(&item.expression))
                || item.joins.iter().any(|join| join.latest.is_some())
                || parts.any(|output| {
                    source_order(vec![output.clone()]).any(|item| {
                        matches!(item, ExpressionIR::AggregateCallIR(call)
                            if matches!(call.function.as_str(), "min" | "max"))
                    })
                })
        };
        if !statement.iter().any(ordered) {
            return;
        }
        for item in statement {
            // Its clauses read its own outputs by name alone.
            let name = item.name.clone();
            with_reader(&name, || {
                let mut apart = (**item).clone();
                let type_of = |part: &ExpressionIR| self.type_of(item, part);
                let is_constant = |part: &ExpressionIR| match part {
                    ExpressionIR::AnyFieldIR(field) => {
                        let column = self.column(&field.relation, &field.name, "");
                        column.constant.is_some()
                    }
                    _ => self.reader(item, "").is_constant(part),
                };
                let tests =
                    |part: &ExpressionIR, kept| zero_tests(part, &type_of, &is_constant, kept);
                let qualify = apart.qualify.take().map(|mut item| {
                    let part = &mut Arc::make_mut(&mut item).expression;
                    *part = tests(part, Kept::True);
                    item
                });
                for place in places(&mut apart) {
                    match place {
                        // An `any` in it has a condition of its own.
                        Place::Expression(part) => *part = tests(part, Kept::Any),
                        Place::Condition(part, _) => *part = tests(part, Kept::True),
                        Place::Field(_) | Place::Window(_) => {}
                    }
                }
                apart.qualify = qualify;
                if apart != **item {
                    *item = Arc::new(apart);
                }
            });
        }
    }

    /// The type of an expression of `relation`, None where the source of a column does not state
    /// it. A reader of a relation over such a source knows the type of none of its outputs.
    fn type_of(&self, relation: &RelationIR, expression: &ExpressionIR) -> Option<Stated> {
        match _builtin_type_name(expression) {
            Some("Text") if zero_operand(expression) == Operand::Zero => {
                return Some(Stated::ZeroText);
            }
            Some("Float") => return Some(Stated::Float),
            Some("Int" | "Decimal") => return Some(Stated::Number),
            Some("Any") => {}
            None if expression.value_type().canonical_kind == TypeKindIR::Unknown => {}
            _ => return Some(Stated::Other),
        }
        let (target, name) = match expression {
            ExpressionIR::FieldRefIR(field) => {
                let input = input_ordinal(field).and_then(|input| relation.inputs.get(input));
                let target = input.map_or(&relation.source.target, |input| &input.target);
                (target, &field.name)
            }
            ExpressionIR::AnyFieldIR(field) => (&field.relation, &field.name),
            _ => return None,
        };
        self.described.get(target)?.types.get(name).copied()
    }
}

/// What the type of a value is to a test for zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stated {
    Float,
    Number,
    /// A text literal that reads as zero. MySQL takes it for the number beside a Float.
    ZeroText,
    Other,
}

/// The rows of a table that a relation reads, through relations that MySQL merges.
#[derive(Clone, Default)]
struct Rows {
    /// The columns of the relation, None for those of the table.
    columns: Option<HashMap<String, Computed<String>>>,
    /// The conditions so far, on the columns of the table.
    tests: Vec<Arc<Test<String>>>,
}

impl Rows {
    fn read(&self, value: &ExpressionIR) -> Computed<String> {
        match value {
            ExpressionIR::UnaryIR(node) if node.operator == "+" => self.read(&node.operand),
            ExpressionIR::FieldRefIR(field) => match &self.columns {
                None => Computed::Column(field.name.clone()),
                Some(columns) => (columns.get(&field.name).cloned()).unwrap_or(Computed::Value),
            },
            ExpressionIR::ExistsIR(_) => Computed::Value,
            _ => Computed::of(self.reads(value.nested_expressions())),
        }
    }

    fn reads<'a>(
        &self,
        values: impl IntoIterator<Item = &'a ExpressionIR>,
    ) -> Vec<Computed<String>> {
        values.into_iter().map(|item| self.read(item)).collect()
    }

    fn test(&self, condition: &ExpressionIR) -> Test<String> {
        let compare = |comparison, operands: Vec<&ExpressionIR>| {
            Test::comparison(
                comparison,
                self.reads(operands.iter().copied()),
                |column, at| held(comparison, operands[column], operands[at]),
            )
        };
        match condition {
            ExpressionIR::UnaryIR(node) if node.operator == "not" => !self.test(&node.operand),
            ExpressionIR::BinaryIR(node) if node.operator == "and" => {
                Test::All(vec![self.test(&node.left), self.test(&node.right)])
            }
            ExpressionIR::BinaryIR(node) if node.operator == "or" => {
                Test::Any(vec![self.test(&node.left), self.test(&node.right)])
            }
            ExpressionIR::ComparisonIR(node) => {
                compare(Comparison::Pair, vec![&node.left, &node.right])
            }
            ExpressionIR::CallIR(call) if call.callee == "same_value" => {
                compare(Comparison::Same, call.arguments.iter().collect())
            }
            ExpressionIR::MembershipIR(node) => {
                let operands = std::iter::once(&node.value).chain(&node.options);
                let list = compare(Comparison::Among, operands.collect());
                if node.negated { !list } else { list }
            }
            ExpressionIR::BetweenIR(node) => compare(
                Comparison::Between,
                vec![&node.value, &node.lower, &node.upper],
            ),
            ExpressionIR::IsNullIR(node) => {
                let null = Test::null(self.read(&node.value));
                if node.negated { !null } else { null }
            }
            _ => Test::value(self.read(condition)),
        }
    }

    /// `relation` where MySQL may take from the wrong keys of an index what it reads: a MIN, MAX or
    /// COUNT(DISTINCT) reads the COALESCE of its column, and a DISTINCT is the GROUP BY of its
    /// columns (`mysql_relations` counts the rows of each group in its HAVING).
    fn apart(&self, relation: &RelationIR) -> Option<RelationIR> {
        let column = |value: &ExpressionIR| match self.read(value) {
            Computed::Column(column) => Some(column),
            _ => None,
        };
        let (mut aggregates, mut counted, mut extremes) = (false, false, Vec::new());
        for item in source_order(relation_expressions(relation)) {
            let ExpressionIR::AggregateCallIR(call) = item else {
                continue;
            };
            match call.function.as_str() {
                "min" | "max" => extremes.extend(call.arguments.first().and_then(column)),
                "count_distinct" | "count_distinct_tuple" => counted = true,
                // MySQL reads the rows for any other aggregate.
                _ => return None,
            }
            aggregates = true;
        }
        let grouped = !relation.group_keys.is_empty();
        let mut apart = relation.clone();
        if !aggregates {
            if relation.distinct.is_none() || relation.qualify.is_some() || grouped {
                return None;
            }
            let outputs = relation.projections.iter().map(|item| &item.expression);
            apart.group_keys = outputs.cloned().collect();
        } else if !grouped && !counted {
            return None;
        }
        // A key that is no column gives MySQL no key of an index.
        let keys: Option<Vec<_>> = apart.group_keys.iter().map(column).collect();
        let tests = self.tests.iter().map(|test| &**test);
        if !misread(tests, &keys?, &extremes) {
            return None;
        }
        let mut read = |item: &ExpressionIR| match item {
            ExpressionIR::AggregateCallIR(call) => {
                let mut call = (**call).clone();
                if let Some(first) = call.arguments.first_mut()
                    && column(first).is_some()
                {
                    *first = coalesce(vec![first.clone()]);
                }
                Some(ExpressionIR::AggregateCallIR(Arc::new(call)))
            }
            _ => None,
        };
        for place in places(&mut apart) {
            match place {
                Place::Expression(part) => *part = part.rewrite(&mut read),
                Place::Window(part) => *part = rewrite_local_spec(part, &mut read),
                Place::Condition(..) | Place::Field(_) => {}
            }
        }
        Some(apart)
    }
}

/// How each MySQL type that a source may give `column` holds the constant beside it: an Int can
/// be UNSIGNED, a Float a FLOAT, a Text a CHAR(1), and a Timestamp a TIMESTAMP, which begins in 1970
/// and ends in 2038.
fn held(comparison: Comparison, column: &ExpressionIR, constant: &ExpressionIR) -> Held {
    let of = |types: &[&str]| is_type(column.value_type(), types);
    let time = |year: Option<i32>| {
        !of(&["Timestamp", "Any"]) || year.is_some_and(|year| (1971..2038).contains(&year))
    };
    let every_type = match constant {
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Int(value) => *value >= 0,
            StaticValue::Float(value) => *value >= 0.0,
            StaticValue::Decimal(value) => value.to_f64() >= 0.0,
            StaticValue::Date(year, _, _) => time(Some(*year)),
            StaticValue::DateTime(at) => time(Some(at.date.year.into())),
            StaticValue::Str(text) => time(text.get(..4).and_then(|year| year.parse().ok())),
            StaticValue::None | StaticValue::Bool(_) => false,
        },
        _ => false,
    };
    let cut = of(&["Float", "Any"]) && rounds_single(constant)
        || of(&["Text", "Any"]) && is_longer_text(constant);
    match (every_type, holds(column, constant) && !cut) {
        (false, _) if comparison == Comparison::Between => Held::Not,
        (_, true) => Held::Exactly,
        _ => Held::Rounded,
    }
}

/// Whether a CHAR(1) of any character set may not hold a text. A CHAR drops the spaces at its end.
fn is_longer_text(constant: &ExpressionIR) -> bool {
    let ExpressionIR::LiteralIR(literal) = constant else {
        return false;
    };
    matches!(&literal.value, StaticValue::Str(text)
        if text.len() > 1 || text.ends_with(' '))
}

/// Whether a FLOAT has another value for a number.
fn rounds_single(number: &ExpressionIR) -> bool {
    let value = match number {
        ExpressionIR::UnaryIR(node) if node.operator == "-" => return rounds_single(&node.operand),
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Int(value) => *value as f64,
            StaticValue::Float(value) => *value,
            StaticValue::Decimal(value) => value.to_f64(),
            _ => return false,
        },
        _ => return false,
    };
    f64::from(value as f32) != value
}

/// Reads the relations of a statement as the SELECTs of `mysql_laterals`: the inputs through each
/// JOIN of a relation, and the relation.
#[derive(Default)]
struct Laterals {
    selects: Vec<Select>,
    parts: HashMap<usize, Part>,
    /// The SELECT of each relation.
    at: HashMap<Arc<SymbolId>, usize>,
    /// The outer JOINs that may fill an output of a relation that MySQL merges with NULL.
    outputs: HashMap<(Arc<SymbolId>, String), BTreeSet<usize>>,
    /// Those of the relation at hand, by the input that they fill.
    inputs: HashMap<i64, BTreeSet<usize>>,
}

impl Laterals {
    /// `bare`: no outer JOIN of a reader takes its tests. `limited` and `apart` are the positions
    /// of its JOINs whose earlier inputs a derived table holds.
    fn relation(
        &mut self,
        relation: &Arc<RelationIR>,
        merges: bool,
        bare: bool,
        limited: &[usize],
        apart: &[usize],
    ) {
        for test in _exists_reads(relation) {
            let mut select = Select::default();
            self.test(&test, &mut select);
            self.selects.push(select);
        }
        self.inputs.clear();
        let mut read = self.at.get(&relation.source.target).copied();
        for (position, join) in relation.joins.iter().enumerate() {
            let mut select = Select {
                reads: read.into_iter().collect(),
                merges: join.kind != JoinKindIR::Full && !limited.contains(&(position + 1)),
                ..Select::default()
            };
            // An outer JOIN after it takes its tests, unless a derived table holds it.
            let later = (position + 1..relation.joins.len())
                .take_while(|next| !limited.contains(next) && !apart.contains(next))
                .any(|next| extends(&relation.joins[next]));
            self.join(relation, join, bare && !later, &mut select);
            let index = self.selects.len();
            for input in join.null_extends.iter().filter(|_| select.outer) {
                self.inputs.entry(*input).or_default().insert(index);
            }
            let after = relation.joins.len() - position - 1;
            let part = (relation.symbol.clone(), Some(after));
            self.parts.insert(index, part);
            self.selects.push(select);
            read = Some(index);
        }
        let mut select = Select {
            reads: read.into_iter().collect(),
            merges,
            ..Select::default()
        };
        if let Some(filter) = &relation.filter {
            self.condition(&filter.expression, &|_| true, &mut select);
            if bare {
                self.tests(&filter.expression, ConditionOf::Statement, &mut select);
            }
        }
        for item in relation.projections.iter().filter(|_| merges) {
            let mut output = Select::default();
            self.condition(&item.expression, &|_| true, &mut output);
            if let Some(name) = &item.name {
                let name = (relation.symbol.clone(), name.clone());
                self.outputs.insert(name, output.tested);
            }
        }
        let index = self.selects.len();
        self.at.insert(relation.symbol.clone(), index);
        self.parts.insert(index, (relation.symbol.clone(), None));
        self.selects.push(select);
    }

    fn join(&mut self, relation: &RelationIR, join: &JoinIR, bare: bool, select: &mut Select) {
        let mut input = Select::default();
        (input.reads).extend(
            self.at
                .get(&relation.inputs[join.target_input as usize].target),
        );
        let test = _exists_keyword(join.kind).is_some();
        select.outer = join.latest.is_none() && !join.null_extends.is_empty();
        // An outer JOIN drops rows of the inputs that it fills with NULL alone.
        let outer = select.outer;
        let drops = |field: &FieldRefIR| {
            let input = field.field.as_ref().and_then(|field| field.input);
            !outer || input.is_none_or(|input| join.null_extends.contains(&input))
        };
        for equality in join.hops.iter().flat_map(|hop| &hop.equalities) {
            for field in [&equality.left, &equality.right] {
                let field = ExpressionIR::FieldRefIR(field.clone());
                self.condition(&field, &drops, &mut input);
            }
        }
        if let Some(condition) = &join.condition {
            self.condition(condition, &drops, &mut input);
            let of = if test {
                ConditionOf::Rerun
            } else {
                ConditionOf::Statement
            };
            // The condition of a test that compares with 1 has its own.
            if test || bare && !outer {
                self.tests(condition, of, &mut input);
            }
        }
        if join.latest.is_some() {
            select.refills = true;
        } else if !test || join.kind == JoinKindIR::Semi && bare && !rowless(join) {
            select.joins = input.joins || !outer;
            select.reads.extend(input.reads);
            select.tested = input.tested;
            return;
        }
        self.selects.push(input);
    }

    /// The outer JOINs whose rows filled with NULL a condition may drop, by the fields outside
    /// its tests that `drops` such rows.
    fn condition(
        &self,
        condition: &ExpressionIR,
        drops: &dyn Fn(&FieldRefIR) -> bool,
        select: &mut Select,
    ) {
        let mut pending = vec![condition];
        while let Some(item) = pending.pop() {
            if !matches!(item, ExpressionIR::ExistsIR(_)) {
                pending.extend(item.nested_expressions());
            }
            let output = match item {
                ExpressionIR::FieldRefIR(field) if drops(field) => {
                    let id = field.field.as_ref();
                    let input = id.and_then(|field| self.inputs.get(&field.input?));
                    select.tested.extend(input.into_iter().flatten());
                    id.and_then(|field| field.owner.clone())
                        .map(|owner| (owner, field.name.clone()))
                }
                ExpressionIR::AnyFieldIR(field) => {
                    Some((field.relation.clone(), field.name.clone()))
                }
                _ => None,
            };
            let below = output.and_then(|output| self.outputs.get(&output));
            select.tested.extend(below.into_iter().flatten());
        }
    }

    /// The semijoins that MySQL makes of a condition's tests.
    fn tests(&self, condition: &ExpressionIR, of: ConditionOf, select: &mut Select) {
        for (test, semijoin) in joined_tests(condition, of) {
            if semijoin {
                select.joins = true;
                self.test(test, select);
            }
        }
    }

    /// What the SQL of a test brings into the SELECT that MySQL merges it into.
    fn test(&self, test: &ExistsIR, select: &mut Select) {
        select.reads.extend(self.at.get(&test.target));
        self.condition(&test.predicate, &|_| true, select);
        self.tests(&test.predicate, ConditionOf::Any, select);
    }
}

/// A relation as a reader of the described relations that it reads.
pub struct Reader<'a> {
    ctes: &'a Ctes,
    pub(super) relation: &'a RelationIR,
    /// The alias of the FROM input of a relation without JOINs.
    from: &'a str,
    /// The positions of its JOINs whose earlier inputs a derived table holds, and whether that
    /// ends in a LIMIT (`Ctes::chains`).
    pub(super) chains: Vec<(usize, bool)>,
    /// The inputs whose left-out rows a condition removes (`Reader::removed`).
    removed: HashMap<usize, Option<usize>>,
    /// The outer JOINs below whose left-out rows a condition removes, as `Column::nulls` knows
    /// them.
    rejected: HashSet<u64>,
    /// Its `grouping_keys`, once asked for.
    keys: OnceCell<HashSet<ExpressionIR>>,
}

impl Reader<'_> {
    /// The column that `field` reads where the first `joins` JOINs may have left its row out.
    pub fn column(&self, field: &FieldRefIR, joins: usize) -> Column {
        let relation = self.relation;
        let input = input_ordinal(field);
        let (target, alias) = match input.and_then(|input| relation.inputs.get(input)) {
            Some(item) => (&item.target, item.binding.as_str()),
            None => (&relation.source.target, self.from),
        };
        let mut column = self.ctes.column(target, &field.name, alias);
        // The outer JOINs below as this relation reaches them, through the input.
        let through = |joins: &BTreeSet<u64>| -> BTreeSet<u64> {
            joins.iter().map(|join| digest(&(input, join))).collect()
        };
        column.lost = through(&column.lost);
        column.lost.retain(|join| !self.rejected.contains(join));
        column.nulls = (column.nulls.iter())
            .map(|(table, joins)| (digest(&(input, table)), through(joins)))
            .collect();
        if input.is_some_and(|input| self.missing(input, joins)) {
            if column.filled {
                column.lost.insert(digest(&input));
                column.lost_by.insert(target.clone());
            }
            for joins in column.nulls.values_mut() {
                joins.insert(digest(&input));
            }
        }
        if self.in_full(field, joins) {
            // The derived table of the FULL JOIN stores it.
            if column.forgotten() {
                column.limited = HashSet::from([relation.symbol.clone()]);
            }
            column = Column {
                limited: column.limited,
                ..Column::stored("")
            };
        }
        if input.is_some_and(|input| self.in_chain(input, joins)) {
            // The derived table that `Ctes::chains` finds ends in a LIMIT.
            column = Column::stored("");
        }
        column
    }

    /// Whether one of the first `joins` JOINs may leave out the row of `input`, and no condition
    /// removes such a row later.
    fn missing(&self, input: usize, joins: usize) -> bool {
        let removed = self.removed.get(&input);
        (self.relation.joins.iter().take(joins).enumerate()).any(|(position, join)| {
            join.null_extends
                .iter()
                .any(|item| usize::try_from(*item) == Ok(input))
                && !removed.is_some_and(|by| by.is_none_or(|later| later > position))
        })
    }

    /// The inputs whose rows that an outer JOIN leaves out a condition removes, as a conjunct
    /// of it is NULL or FALSE without the row: MySQL then joins them as inner, and PostgreSQL
    /// keeps no such row either. MySQL knows that only where the conjunct is NULL without the row
    /// of one stored table (`Column::nulls`): not by a choice, nor by an `or` whose operands read
    /// two tables of the input. For each, None where the WHERE removes them, else the last inner
    /// JOIN whose ON does. Beside them, the outer JOINs below that such a conjunct removes: MySQL
    /// joins them as inner too once it merges their relations.
    fn removed(&self) -> (HashMap<usize, Option<usize>>, HashSet<u64>) {
        let relation = self.relation;
        let inner = (relation.joins.iter().enumerate())
            .filter(|(_, join)| join.kind == JoinKindIR::Inner)
            .filter_map(|(position, join)| Some((join.condition.as_ref()?, Some(position))));
        let filter = (relation.filter.iter()).map(|item| (&item.expression, None));
        let (mut found, mut rejected) = (HashMap::new(), HashSet::new());
        // The WHERE comes last and so decides.
        for (condition, position) in inner.chain(filter) {
            let mut pending = vec![condition];
            while let Some(item) = pending.pop() {
                if let ExpressionIR::BinaryIR(node) = item
                    && node.operator == "and"
                {
                    pending.extend([&node.left, &node.right]);
                    continue;
                }
                let tested = match item {
                    ExpressionIR::IsNullIR(test) if test.negated => &test.value,
                    _ => item,
                };
                // A derived table keeps its JOINs.
                let joins = position.unwrap_or(relation.joins.len());
                let fields = _field_refs(&[tested]);
                let tables: BTreeMap<_, _> = (fields.iter())
                    .flat_map(|field| {
                        let nulls = self.column(field, 0).nulls.into_iter();
                        nulls.map(move |(table, below)| (table, (field, below)))
                    })
                    .collect();
                for (table, (field, below)) in tables {
                    let input = input_ordinal(field);
                    let chained = input.is_some_and(|input| self.in_chain(input, joins));
                    if chained || !self.rejects(tested, table, 0) {
                        continue;
                    }
                    found.extend(input.map(|input| (input, position)));
                    if !self.in_full(field, joins) {
                        rejected.extend(below);
                    }
                }
            }
        }
        (found, rejected)
    }

    /// Whether MySQL knows that `expression` is NULL without the row of `table`, as
    /// `Column::nulls` knows it.
    fn rejects(&self, expression: &ExpressionIR, table: u64, joins: usize) -> bool {
        is_null(expression, false, &|field| {
            self.column(field, joins).nulls.contains_key(&table)
        })
    }

    /// Whether a FULL JOIN among the first `joins` JOINs holds the input of `field` in a derived
    /// table.
    fn in_full(&self, field: &FieldRefIR, joins: usize) -> bool {
        let mut full = (self.relation.joins.iter().take(joins))
            .filter(|join| join.kind == JoinKindIR::Full)
            .map(|join| usize::try_from(join.target_input));
        input_ordinal(field).is_some_and(|input| full.any(|last| last.is_ok_and(|n| input <= n)))
    }

    /// Whether the derived table of a chain before one of the first `joins` JOINs, or before the
    /// next, holds the input.
    fn in_chain(&self, input: usize, joins: usize) -> bool {
        (self.chains.iter()).any(|&(position, _)| input <= position && position <= joins)
    }

    /// An output as a column of the relation's readers.
    pub fn output(&self, output: &ExpressionIR, merges: bool) -> Column {
        let joins = self.relation.joins.len();
        let mut column = Column::default();
        if let ExpressionIR::FieldRefIR(field) = output {
            column = self.column(field, joins);
            if !merges && column.forgotten() {
                column.limited.insert(self.relation.symbol.clone());
            }
        }
        if !is_field(output) && merges {
            column = self.computed(output);
        }
        if !is_field(output) && !merges {
            let mut limited = HashSet::new();
            for field in _field_refs(&[output]) {
                let read = self.column(&field, joins);
                if read.forgotten() {
                    limited.insert(self.relation.symbol.clone());
                }
                limited.extend(read.limited);
            }
            // MySQL pushes a condition on a computed GROUP BY or PARTITION BY key down too.
            if !limited.is_empty() && self.is_key(output) {
                column.limited = limited;
            }
        }
        if column.lost.len() > JOINS {
            column.lost = BTreeSet::from([u64::MAX]);
        }
        for joins in column.nulls.values_mut() {
            if joins.len() > JOINS {
                joins.clear();
            }
        }
        column
    }

    /// Whether an expression is a GROUP BY key of the relation or a PARTITION BY key of one of
    /// its windows.
    pub fn is_key(&self, expression: &ExpressionIR) -> bool {
        (self.keys.get_or_init(|| grouping_keys(self.relation))).contains(&placeless(expression))
    }

    /// An output that is no field, as a column of a relation that MySQL merges.
    fn computed(&self, output: &ExpressionIR) -> Column {
        let joins = self.relation.joins.len();
        let mut column = Column::default();
        let (mut constant, mut known, mut nulls) = (true, true, BTreeMap::new());
        // Its SQL with the digest of what a field reads in place of the field.
        let shape = output.rewrite_field_refs(&mut |field| {
            let read = self.column(field, joins);
            column.holds_lost |= read.is_lost() && read.is_computed_constant();
            column.lost.extend(read.lost);
            column.lost_by.extend(read.lost_by);
            column.limited.extend(read.limited);
            nulls.extend(read.nulls);
            constant &= read.constant.is_some();
            known &= read.merged.is_some();
            Some(Arc::new(FieldRefIR {
                name: read.merged.unwrap_or_default().to_string(),
                qualifier: Vec::new(),
                ..(**field).clone()
            }))
        });
        let sql = aside(&shape);
        column.merged = sql.as_ref().filter(|_| known).map(digest);
        if constant {
            let plain = matches!(
                output,
                ExpressionIR::LiteralIR(_) | ExpressionIR::ExistsIR(_)
            );
            column.constant = sql.map(|sql| (digest(&sql), plain));
        }
        column.filled = !is_null(output, true, &|field| !self.column(field, 0).filled);
        if nulls.len() <= JOINS {
            nulls.retain(|table, _| self.rejects(output, *table, joins));
            column.nulls = nulls;
        }
        column
    }

    /// The relation with each `nullif` of numbers read through COALESCE, as
    /// `render_mysql_expression` writes one of a constant, where MySQL computes its first value
    /// once after it merges the CTEs below. A FULL JOIN's derived table needs none and may get
    /// it, which is the same value.
    fn nullifs_coalesced(&self) -> Arc<RelationIR> {
        let mut written = self.relation.clone();
        let mut rewrite = |item: &ExpressionIR| self.nullif_coalesced(item);
        for place in places(&mut written) {
            match place {
                Place::Expression(item) | Place::Condition(item, _) => {
                    *item = item.rewrite(&mut rewrite);
                }
                Place::Window(item) => *item = rewrite_local_spec(item, &mut rewrite),
                Place::Field(_) => {}
            }
        }
        Arc::new(written)
    }

    fn nullif_coalesced(&self, item: &ExpressionIR) -> Option<ExpressionIR> {
        let ExpressionIR::CallIR(call) = item else {
            return None;
        };
        let first = (call.arguments.first()).filter(|_| call.callee == "nullif")?;
        let constant = |item: &ExpressionIR| match item {
            ExpressionIR::FieldRefIR(field) => self.column(field, 0).constant,
            ExpressionIR::AnyFieldIR(field) => {
                (self.ctes.column(&field.relation, &field.name, "")).constant
            }
            _ => None,
        };
        let computed = match first {
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => {
                matches!(constant(first), Some((_, false)))
            }
            // `render_mysql_expression` does it for one that reads no column.
            _ => {
                !is_computed_once(first, &|_| false)
                    && is_computed_once(first, &|column| constant(column).is_some())
            }
        };
        (computed && is_type(&call.value_type, &["Int", "Float"])).then(|| {
            coalesce(vec![item.map_expression_fields(|part| {
                part.rewrite(&mut |part| self.nullif_coalesced(part))
            })])
        })
    }

    /// The relation with its keys written so that MySQL takes no output for one, or None when
    /// they are. MySQL looks a GROUP BY, ORDER BY or window key up among the outputs first. It
    /// knows an output that reads a merged CTE by the output's name and by the alias of the
    /// table below: it takes `t.x` for `l.y AS x` where the CTE of `l` reads a table `t`, and a
    /// bare `x` for `y AS x`. It refuses a bare key that is the name of two outputs but for
    /// their case.
    fn names_apart(&self) -> Option<RelationIR> {
        let relation = self.relation;
        // The outputs that are fields by name, each with the table below a merged CTE.
        let mut outputs: HashMap<String, Vec<(&FieldRefIR, Option<String>)>> = HashMap::new();
        for item in &relation.projections {
            if let (Some(name), ExpressionIR::FieldRefIR(field)) = (&item.name, &item.expression) {
                let same = outputs.entry(casefold(name)).or_default();
                same.push((field, self.below(field)));
            }
        }
        let mut qualified: HashSet<Arc<FieldId>> = HashSet::new();
        let mut renamed: BTreeMap<String, String> = BTreeMap::new();
        // The SQL of each output without qualifiers, which only a relation with JOINs needs.
        let mut bare: HashMap<Option<String>, Vec<&ExpressionIR>> = HashMap::new();
        for item in relation
            .projections
            .iter()
            .filter(|_| !relation.joins.is_empty())
        {
            let sql = unqualified(&item.expression);
            bare.entry(sql).or_default().push(&item.expression);
        }
        for (key, order) in self.keys() {
            let ExpressionIR::FieldRefIR(key) = &key else {
                let aliases = self.taken_within(&key, &bare).into_iter();
                renamed.extend(aliases.map(|alias| (alias, String::new())));
                continue;
            };
            let Some(same) = outputs.get(&casefold(&key.name)) else {
                continue;
            };
            let mut others = same.iter().filter(|(field, _)| field.field != key.field);
            let alias = key.qualifier.first().unwrap_or(&relation.source.name);
            let bare = key.qualifier.is_empty();
            let written = casefold(if bare && order { self.from } else { alias });
            let clash = (others.clone()).any(|(_, table)| table.as_ref() == Some(&written));
            if clash {
                renamed.insert(alias.clone(), String::new());
            }
            // `qualify_alias_captured_order_fields` qualifies an ORDER BY key.
            let taken = !order
                && (others.any(|(_, table)| table.is_some())
                    || same.iter().any(|(field, _)| field.field != same[0].0.field));
            if bare && (clash || taken) {
                qualified.extend(key.field.clone());
            }
        }
        if qualified.is_empty() && renamed.is_empty() {
            return None;
        }
        let tables = (outputs.into_values().flatten()).filter_map(|(_, table)| table);
        let mut used: BTreeSet<String> = (_join_aliases(relation).iter())
            .chain([&relation.source.name])
            .map(|alias| casefold(alias))
            .chain(tables)
            .collect();
        for alias in renamed.values_mut() {
            let more = (2..).map(|n| format!("__pietto_input{n}"));
            let candidates = std::iter::once("__pietto_input".to_owned()).chain(more);
            *alias = generated(candidates, &mut used);
        }
        let alias = |name: &String| renamed.get(name).unwrap_or(name).clone();
        let mut apart = map_fields(relation, &mut |field| {
            let qualifier = match field.qualifier.as_slice() {
                [name] => alias(name),
                [] if (field.field.iter()).any(|field| qualified.contains(field)) => {
                    alias(&relation.source.name)
                }
                _ => return None,
            };
            Some(Arc::new(FieldRefIR {
                qualifier: vec![qualifier],
                ..(**field).clone()
            }))
        });
        Arc::make_mut(&mut apart.source).name = alias(&relation.source.name);
        for input in &mut apart.inputs {
            Arc::make_mut(input).binding = alias(&input.binding);
        }
        Some(apart)
    }

    /// The table below a merged CTE that stores the column of `field`, case-folded.
    fn below(&self, field: &FieldRefIR) -> Option<String> {
        let cte = self.ctes.described.get(input_of(field, self.relation))?;
        let table = self.column(field, self.relation.joins.len()).table;
        table.filter(|_| cte.merges).map(|table| casefold(&table))
    }

    /// The keys of GROUP BY and of each window, and those of ORDER BY (true) unless a QUALIFY
    /// sorts outside its derived table.
    fn keys(&self) -> Vec<(ExpressionIR, bool)> {
        let relation = self.relation;
        let mut found: Vec<_> = (relation.group_keys.iter())
            .map(|key| (key.clone(), false))
            .collect();
        if relation.qualify.is_none() {
            let order = relation.order_by.iter().map(|item| &item.expression);
            found.extend(order.map(|key| (key.clone(), true)));
        }
        let windows = (relation.projections.iter().map(|item| &item.expression))
            .chain(relation.qualify.iter().map(|item| &item.expression));
        for item in source_order(windows.cloned().collect()) {
            let spec = match &item {
                ExpressionIR::WindowCallIR(call) => &call.spec,
                ExpressionIR::AggregateWindowCallIR(call) => &call.spec,
                _ => continue,
            };
            let order = spec.order_by.iter().map(|item| &item.expression);
            found.extend((spec.partition_by.iter().chain(order)).map(|key| (key.clone(), false)));
        }
        found
    }

    /// The aliases in a computed key that MySQL takes for an output: it takes `t.x + 1` for
    /// `l.x + 1` where the merged CTE of `l` reads a table `t`. `bare` holds the outputs by
    /// their SQL as `unqualified` writes it.
    fn taken_within(
        &self,
        key: &ExpressionIR,
        bare: &HashMap<Option<String>, Vec<&ExpressionIR>>,
    ) -> Vec<String> {
        let mut found = Vec::new();
        for output in bare.get(&unqualified(key)).into_iter().flatten() {
            let others = _field_refs(&[*output]);
            for (field, other) in _field_refs(&[key]).iter().zip(others) {
                found.extend((field.qualifier.first().cloned()).filter(|alias| {
                    field.field != other.field && self.below(&other) == Some(casefold(alias))
                }));
            }
        }
        found
    }

    /// Whether the derived table of its QUALIFY ends in a LIMIT, since MySQL may push the predicate
    /// into that (`Column::limited`).
    pub(super) fn limits_qualify(&self) -> bool {
        let outputs = &self.relation.projections;
        self.relation.qualify.iter().any(|item| {
            _field_refs(&[&item.expression]).iter().any(|field| {
                let output = (outputs.iter()).find(|output| {
                    field.field.is_none() && output.name.as_ref() == Some(&field.name)
                });
                let read = ExpressionIR::FieldRefIR(field.clone());
                let column = self.output(output.map_or(&read, |output| &output.expression), false);
                !column.limited.is_empty()
            })
        })
    }

    /// The CTEs that MySQL must not merge into the relation, and those that it must not push a
    /// condition of the relation into.
    fn apart(&self) -> (HashSet<Arc<SymbolId>>, HashSet<Arc<SymbolId>>) {
        let relation = self.relation;
        let joins = relation.joins.len();
        let (mut kept, mut limited) = (HashSet::new(), HashSet::new());
        let on = (relation.joins.iter().enumerate())
            .filter_map(|(before, join)| Some((join.condition.as_ref()?, before)));
        let filter = relation.filter.iter().map(|item| (&item.expression, joins));
        for (condition, joins) in on.chain(filter) {
            for field in _field_refs(&[condition]) {
                if !self.in_full(&field, joins) {
                    limited.extend(self.column(&field, joins).limited);
                }
            }
        }
        // MySQL pushes the condition of an `any` down as well.
        let mut windows = Vec::new();
        for item in source_order(relation_expressions(relation)) {
            if let ExpressionIR::AnyFieldIR(field) = &item {
                limited.extend(self.ctes.column(&field.relation, &field.name, "").limited);
            } else if is_window(&item) {
                windows.push(item);
            }
        }
        for (before, join) in relation.joins.iter().enumerate() {
            // The emulation of a FULL JOIN asks whether its key is NULL.
            if join.kind == JoinKindIR::Full
                && let Some((key, false)) = full_join_key(join)
                && let Some((_, false)) = self.column(&key, before).constant
            {
                kept.insert(input_of(&key, relation).clone());
            }
        }
        self.reads_apart(&mut kept);
        // A Float key of PARTITION BY is a sum in the SQL, as one of GROUP BY is (`canonical_key`),
        // and MySQL takes a sum for another of the same value.
        let partitions = (windows.iter())
            .flat_map(|window| &window_spec_of(window).partition_by)
            .map(|key| self.named(key))
            .filter(|key| is_double_key(key));
        let keys: Vec<_> = relation.group_keys.iter().chain(partitions).collect();
        self.alike(&keys, &mut kept);
        if relation.qualify.is_none() {
            let order = relation
                .order_by
                .iter()
                .map(|item| self.named(&item.expression));
            self.alike(&order.collect::<Vec<_>>(), &mut kept);
        }
        (kept, limited)
    }

    /// The output that a bare key names, as an ORDER BY or QUALIFY key may, else the key.
    pub(super) fn named<'b>(&'b self, key: &'b ExpressionIR) -> &'b ExpressionIR {
        let ExpressionIR::FieldRefIR(field) = key else {
            return key;
        };
        if field.field.is_some() || !field.qualifier.is_empty() {
            return key;
        }
        (self.relation.projections.iter())
            .find(|output| output.name.as_ref() == Some(&field.name))
            .map(|output| &output.expression)
            .filter(|output| !matches!(output, ExpressionIR::FieldRefIR(other) if other.field.is_none()))
            .unwrap_or(key)
    }

    /// Keep apart the CTEs whose lost columns the relation reads otherwise than `reads_right`
    /// admits.
    fn reads_apart(&self, kept: &mut HashSet<Arc<SymbolId>>) {
        let relation = self.relation;
        let all = relation.joins.len();
        let at = |clause, joins| Use {
            clause,
            read: Read::Whole,
            joins,
            any: false,
            names: false,
        };
        let outputs = relation.projections.iter().map(|item| &item.expression);
        let mut pending: Vec<_> = outputs
            .map(|item| (item, at(Clause::Output, all)))
            .collect();
        let conditions = (relation.filter.iter().map(|item| &item.expression)).chain(
            relation
                .result_predicate
                .iter()
                .map(|item| &item.expression),
        );
        pending.extend(conditions.map(|item| (item, at(Clause::Condition, all))));
        let qualify = Use {
            names: true,
            ..at(Clause::Condition, all)
        };
        pending.extend(
            relation
                .qualify
                .iter()
                .map(|item| (&item.expression, qualify)),
        );
        for (before, join) in relation.joins.iter().enumerate() {
            let any = _exists_keyword(join.kind).is_some();
            let on = Use {
                any,
                ..at(Clause::Condition, before)
            };
            pending.extend(join.condition.iter().map(|item| (item, on)));
            let read = Read::Compared {
                equal: true,
                literal: false,
            };
            for equality in join.hops.iter().flat_map(|hop| &hop.equalities) {
                self.check(&equality.left, Use { read, ..on }, kept);
                self.check(&equality.right, Use { read, ..on }, kept);
            }
            if let Some(latest) = &join.latest {
                self.check(
                    latest,
                    Use {
                        read: Read::Other,
                        ..on
                    },
                    kept,
                );
            }
        }
        let mut keys: Vec<_> = relation.group_keys.iter().collect();
        for window in &relation.named_windows {
            let spec = &window.local_spec;
            keys.extend(&spec.partition_by);
            keys.extend(spec.order_by.iter().map(|item| &item.expression));
        }
        pending.extend(keys.into_iter().map(|key| (key, at(Clause::Key, all))));
        let order = Use {
            names: true,
            ..at(Clause::Key, all)
        };
        let order_by = relation
            .order_by
            .iter()
            .filter(|_| relation.qualify.is_none());
        pending.extend(order_by.map(|item| (&item.expression, order)));
        while let Some((item, at)) = pending.pop() {
            let with = |read| Use { read, ..at };
            let whole = at.read == Read::Whole && at.clause == Clause::Condition;
            match item {
                // A bare name of an ORDER BY or QUALIFY may read an output.
                ExpressionIR::FieldRefIR(field) => match self.named(item) {
                    ExpressionIR::FieldRefIR(output) if at.names => self.check(output, at, kept),
                    output if at.names => pending.push((output, Use { names: false, ..at })),
                    _ => self.check(field, at, kept),
                },
                ExpressionIR::BinaryIR(node)
                    if whole && matches!(&*node.operator, "and" | "or") =>
                {
                    pending.extend([(&node.left, at), (&node.right, at)]);
                }
                ExpressionIR::IsNullIR(test) => {
                    pending.push((&test.value, with(Read::NullTest)));
                }
                ExpressionIR::ComparisonIR(node) => {
                    for (one, other) in [(&node.left, &node.right), (&node.right, &node.left)] {
                        let literal = matches!(other, ExpressionIR::LiteralIR(_));
                        let equal = is_equality(node);
                        pending.push((one, with(Read::Compared { equal, literal })));
                    }
                }
                // MySQL takes `x in (y)` for `x = y`.
                ExpressionIR::MembershipIR(node) if node.options.len() == 1 => {
                    let (value, option) = (&node.value, &node.options[0]);
                    for (one, other) in [(value, option), (option, value)] {
                        let literal = matches!(other, ExpressionIR::LiteralIR(_));
                        pending.push((
                            one,
                            with(Read::Compared {
                                equal: true,
                                literal,
                            }),
                        ));
                    }
                }
                ExpressionIR::MembershipIR(_) => {
                    let parts = item.expression_fields().into_iter();
                    pending.extend(parts.map(|part| (part, with(Read::Options))));
                }
                ExpressionIR::CallIR(call) if call.callee == "same_value" => {
                    for argument in &call.arguments {
                        pending.push((argument, with(Read::SameValue)));
                    }
                }
                ExpressionIR::AggregateCallIR(call) => {
                    let extreme = matches!(&*call.function, "min" | "max");
                    let read = Read::Argument {
                        window: false,
                        extreme,
                    };
                    pending.extend(call.arguments.iter().map(|part| (part, with(read))));
                    let order = call.order_by.iter().map(|item| &item.expression);
                    pending.extend(order.map(|part| (part, with(Read::Within))));
                }
                // Its arguments, then the keys of its window.
                ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_) => {
                    let arguments = item.expression_fields().len();
                    let extreme = matches!(item, ExpressionIR::AggregateWindowCallIR(call)
                        if matches!(&*call.function, "min" | "max"));
                    let read = Read::Argument {
                        window: true,
                        extreme,
                    };
                    let key = Use {
                        clause: Clause::Key,
                        read: Read::Whole,
                        ..at
                    };
                    for (position, part) in item.nested_expressions().into_iter().enumerate() {
                        pending.push((
                            part,
                            if position < arguments {
                                with(read)
                            } else {
                                key
                            },
                        ));
                    }
                }
                ExpressionIR::ExistsIR(test) => {
                    let any = Use {
                        clause: Clause::Condition,
                        read: Read::Whole,
                        any: true,
                        names: false,
                        ..at
                    };
                    pending.push((&test.predicate, any));
                    let captures = test.captures.iter();
                    pending.extend(captures.map(|part| {
                        (
                            part,
                            Use {
                                read: Read::Within,
                                ..any
                            },
                        )
                    }));
                }
                ExpressionIR::BinaryIR(_)
                | ExpressionIR::UnaryIR(_)
                | ExpressionIR::CastIR(_)
                | ExpressionIR::ConditionalIR(_)
                | ExpressionIR::BetweenIR(_)
                | ExpressionIR::CallIR(_) => {
                    let parts = item.expression_fields().into_iter();
                    pending.extend(parts.map(|part| (part, with(Read::Within))));
                }
                // The row of an `any` is one of the relation that it reads.
                ExpressionIR::AnyFieldIR(field) => check_column(
                    self.ctes.column(&field.relation, &field.name, ""),
                    &field.relation,
                    &field.value_type,
                    Use { any: false, ..at },
                    kept,
                ),
                ExpressionIR::LiteralIR(_) => {}
                // A kind of expression that `reads_right` does not know reads no column right.
                ExpressionIR::ExpressionIRBase(_) => {
                    let parts = item.nested_expressions().into_iter();
                    pending.extend(parts.map(|part| (part, with(Read::Other))));
                }
            }
        }
    }

    /// Keep the CTE of a lost column that the relation reads `at` where `reads_right` does not
    /// admit the read.
    fn check(&self, field: &FieldRefIR, at: Use, kept: &mut HashSet<Arc<SymbolId>>) {
        let column = self.column(field, at.joins);
        check_column(
            column,
            input_of(field, self.relation),
            &field.value_type,
            at,
            kept,
        );
    }

    /// Keep apart two of `keys` that MySQL takes for one, as they are one expression after its
    /// merges, the same constant or a column computed alike, but may differ where an outer JOIN
    /// leaves out a row: not two columns of one input that only this relation's JOINs leave out.
    fn alike(&self, keys: &[&ExpressionIR], kept: &mut HashSet<Arc<SymbolId>>) {
        let relation = self.relation;
        let joins = relation.joins.len();
        // Keys of one input that only this relation's JOINs leave out are left out together.
        let together = |one: &FieldRefIR, other: &FieldRefIR| {
            input_ordinal(one) == input_ordinal(other)
                && !self.column(one, 0).is_lost()
                && !self.column(other, 0).is_lost()
        };
        let mut forms: HashMap<String, &FieldRefIR> = HashMap::new();
        for key in keys {
            let ExpressionIR::FieldRefIR(key) = key else {
                continue;
            };
            let column = self.column(key, joins);
            let form = match (&column.constant, column.merged) {
                (Some((constant, _)), _) => constant.to_string(),
                (None, Some(merged)) if column.table.is_none() => {
                    format!("{:?} {merged}", input_ordinal(key))
                }
                _ => continue,
            };
            let Some(first) = forms.get(&form).copied() else {
                forms.insert(form, key);
                continue;
            };
            // One column, whatever each of its places in the source calls it.
            if first.field.is_some() && first.field == key.field {
                continue;
            }
            let first_lost = self.column(first, joins).is_lost();
            if column.is_lost() && first_lost && together(first, key) {
                continue;
            }
            if column.is_lost() {
                kept.insert(input_of(key, relation).clone());
            } else if first_lost {
                kept.insert(input_of(first, relation).clone());
            }
        }
    }

    /// Whether MySQL refuses or misreads a key in the HAVING `having`. It finds a key there as a
    /// SELECT item, else as the one GROUP BY key of that column name in a table. A computed
    /// column of a merged CTE is in no table: a bare one is only found as the one output of its
    /// name, and beside an aggregate a qualified one is read from another row.
    pub fn misreads(&self, having: &ExpressionIR) -> bool {
        let relation = self.relation;
        let mut keys = Vec::new();
        let mut aggregate = false;
        let mut pending = vec![having];
        while let Some(expression) = pending.pop() {
            match expression {
                ExpressionIR::AggregateCallIR(_) => aggregate = true,
                ExpressionIR::FieldRefIR(key) => keys.push(key),
                _ => pending.extend(expression.expression_fields()),
            }
        }
        keys.into_iter().any(|key| {
            let alike = |name: &str| casefold(name) == casefold(&key.name);
            let reads_key = |item: &ExpressionIR| {
                matches!(item, ExpressionIR::FieldRefIR(field) if field.field == key.field)
            };
            let computed = self.column(key, relation.joins.len()).table.is_none();
            if key.qualifier.is_empty() {
                let named: Vec<bool> = (relation.projections.iter())
                    .filter(|item| item.name.as_deref().is_some_and(alike))
                    .map(|item| reads_key(&item.expression))
                    .collect();
                return computed && (named.is_empty() || named.contains(&false));
            }
            let selected = (relation.projections.iter()).any(|item| reads_key(&item.expression));
            let twin = relation.group_keys.iter().any(|other| {
                !reads_key(other)
                    && matches!(other, ExpressionIR::FieldRefIR(field) if alike(&field.name))
            });
            !selected && (computed || twin) || computed && aggregate
        })
    }

    /// The relations of the file that it reads, once for each read. The emulation of a FULL JOIN
    /// reads the inputs through it twice.
    fn reads(&self) -> Vec<Arc<SymbolId>> {
        let relation = self.relation;
        let mut found = Vec::new();
        if relation.inputs.is_empty() {
            found.push(relation.source.target.clone());
        }
        for input in &relation.inputs {
            let full = (relation.joins.iter())
                .any(|join| join.kind == JoinKindIR::Full && input.ordinal <= join.target_input);
            found.extend(std::iter::repeat_n(
                input.target.clone(),
                if full { 2 } else { 1 },
            ));
        }
        found.extend(
            _exists_reads(relation)
                .iter()
                .map(|test| test.target.clone()),
        );
        found.retain(|target| self.ctes.described.contains_key(target));
        found
    }

    fn is_constant(&self, expression: &ExpressionIR) -> bool {
        self.output(expression, true).constant.is_some()
    }

    /// Whether it compares a column with a constant by equality, or reads a relation that does
    /// or that has one row.
    fn fixed(&self) -> bool {
        let relation = self.relation;
        let mut inputs = (relation.inputs.iter().map(|input| &input.target))
            .chain([&relation.source.target])
            .filter_map(|input| self.ctes.described.get(input));
        inputs.any(|cte| cte.merges && cte.fixed || is_single(&cte.relation))
            || (self.equalities()).any(|(one, _)| self.is_constant(one))
    }

    /// Whether it compares the column `key` by equality with one that is `wanted`.
    fn equals(&self, key: &ExpressionIR, wanted: &dyn Fn(&ExpressionIR) -> bool) -> bool {
        let same = |item: &ExpressionIR| match (item, key) {
            (ExpressionIR::FieldRefIR(item), ExpressionIR::FieldRefIR(key)) => {
                item.field == key.field
            }
            _ => false,
        };
        (self.equalities()).any(|(one, other)| same(one) && wanted(other))
    }

    /// The equalities of its ON and WHERE, each from both sides.
    fn equalities(&self) -> impl Iterator<Item = (&ExpressionIR, &ExpressionIR)> {
        let relation = self.relation;
        let on = relation
            .joins
            .iter()
            .filter_map(|join| join.condition.as_ref());
        let mut pending: Vec<_> = (relation.filter.iter().map(|item| &item.expression))
            .chain(on)
            .collect();
        let mut found = Vec::new();
        while let Some(item) = pending.pop() {
            match item {
                ExpressionIR::ExistsIR(_) => {}
                ExpressionIR::ComparisonIR(node) if is_equality(node) => {
                    found.extend([(&node.left, &node.right), (&node.right, &node.left)]);
                }
                ExpressionIR::MembershipIR(node) => {
                    found.extend(node.options.iter().map(|option| (option, &node.value)));
                }
                _ => pending.extend(item.expression_fields()),
            }
        }
        found.into_iter()
    }

    /// The columns of CTEs that a condition of it compares by equality.
    fn compared(&self) -> Vec<CteColumn> {
        let relation = self.relation;
        let on = relation
            .joins
            .iter()
            .filter_map(|join| join.condition.clone());
        let tests = source_order(relation_expressions(relation))
            .filter(|item| matches!(item, ExpressionIR::ExistsIR(_)));
        let conditions = (relation.filter.iter().map(|item| item.expression.clone()))
            .chain(on)
            .chain(tests);
        let mut found = Vec::new();
        for item in source_order(conditions.collect()) {
            let ExpressionIR::ComparisonIR(node) = &item else {
                continue;
            };
            if !is_equality(node) {
                continue;
            }
            for operand in [&node.left, &node.right] {
                let column = match operand {
                    ExpressionIR::FieldRefIR(key) => self.column(key, relation.joins.len()),
                    ExpressionIR::AnyFieldIR(key) => self.ctes.column(&key.relation, &key.name, ""),
                    _ => continue,
                };
                // MySQL may push the condition down, through any number of CTEs.
                let mut cte = column.cte;
                while let Some(column) = cte {
                    let below = self.ctes.described.get(&column.0);
                    let below = below.and_then(|cte| cte.columns.get(&column.1));
                    cte = below.and_then(|column| column.cte.clone());
                    found.push(column);
                }
            }
        }
        found
    }
}

/// Where a relation reads a field, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Use {
    clause: Clause,
    read: Read,
    /// The JOINs before the read.
    joins: usize,
    /// Whether an `any` reads it from its outer row.
    any: bool,
    /// Whether a bare name may name an output there.
    names: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clause {
    Output,
    /// A key of GROUP BY, ORDER BY or a window.
    Key,
    /// WHERE, ON, HAVING, QUALIFY or the predicate of an `any`.
    Condition,
}

/// The expression that reads a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    /// None: the field is the whole place, or a conjunct or disjunct of a condition.
    Whole,
    /// `is None` or `is not None`.
    NullTest,
    /// A comparison, an equality (also `!=`) or not, with a literal or not; an `in` with one
    /// option is an equality.
    Compared {
        equal: bool,
        literal: bool,
    },
    /// `in` with two or more options.
    Options,
    SameValue,
    /// An aggregate or window function, and whether it is `min` or `max`.
    Argument {
        window: bool,
        extreme: bool,
    },
    /// Arithmetic, a function, CASE, a cast, `not`, a range, or `and` and `or` that are not
    /// a condition themselves.
    Within,
    Other,
}

/// Whether MySQL 8.4 reads a lost column right in this way after it merges the column's CTE
/// into the reader. These are the reads that MySQL 8.4.12 was seen to read right, with
/// PostgreSQL's rows, in the statements of the lane's random programs that read such a column
/// so from a CTE that ends without the LIMIT, also under the forced optimizer settings where
/// sampled (for each form: statements, of them sampled), or in its probes; every other read
/// gets the LIMIT.
fn reads_right(column: &Column, at: Use, temporal: bool) -> bool {
    let constant = column.constant.is_some();
    let computed = column.is_computed_constant();
    // MySQL takes a computed key for another key of the same expression, and computes a
    // constant within an `any`, or a computed one in a condition, for the left-out row.
    if at.clause == Clause::Key && at.read != Read::Whole
        || constant && at.any
        || computed && at.clause == Clause::Condition
    {
        return false;
    }
    match at.read {
        // The whole output, key or condition: 20,343, 833 (keys alike: `Reader::alike`).
        Read::Whole => true,
        // 343, 13.
        Read::NullTest => true,
        // 5,477, 205; `min` and `max` of a `Date` or `Timestamp` take its value.
        Read::Argument {
            window: false,
            extreme,
        } => !(temporal && extreme),
        // 34, and `Date` and `Timestamp` probes; MySQL may take `min` and `max` from the first
        // row of the window where their argument is the expression of its ORDER BY key.
        Read::Argument {
            window: true,
            extreme,
        } => !extreme,
        // MySQL compares a `Date` or `Timestamp` within an expression as if the row were there.
        _ if temporal => false,
        // 3,040, 138.
        Read::Compared { literal: true, .. } => true,
        // 36, 3.
        Read::Compared { equal: false, .. } => true,
        // 716, 22; MySQL passes a constant on to the other column.
        Read::Compared { equal: true, .. } => !constant,
        // 2,714, 93.
        Read::Within => true,
        // Probes of plain constants against columns.
        Read::Options | Read::SameValue => true,
        Read::Other => false,
    }
}

/// Keep `cte`, whose lost `column` a relation reads `at`, or for a `Date` or `Timestamp` the CTEs
/// that lose it, where `reads_right` does not admit the read.
fn check_column(
    column: Column,
    cte: &Arc<SymbolId>,
    value_type: &TypeRefIR,
    at: Use,
    kept: &mut HashSet<Arc<SymbolId>>,
) {
    let temporal = is_type(value_type, &["Date", "Timestamp"]);
    if column.is_lost() && !reads_right(&column, at, temporal) {
        if temporal {
            kept.extend(column.lost_by);
        } else {
            kept.insert(cte.clone());
        }
    }
}

/// The SQL of an expression with its fields unqualified, case-folded.
fn unqualified(expression: &ExpressionIR) -> Option<String> {
    let bare = expression.rewrite_field_refs(&mut |field| {
        Some(Arc::new(FieldRefIR {
            qualifier: Vec::new(),
            ..(**field).clone()
        }))
    });
    aside(&bare).map(|sql| casefold(&sql))
}

/// The SQL of an expression that no statement holds, which the output limit does not count.
fn aside(expression: &ExpressionIR) -> Option<String> {
    statement(0, usize::MAX, || render_mysql_expression(expression)).ok()
}

/// Whether a JOIN NULL-extends the inputs before it.
fn extends(join: &JoinIR) -> bool {
    matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full)
}

fn is_field(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::FieldRefIR(_))
}

/// Whether the MySQL SQL of `expression` is NULL where the fields that `null` finds are NULL;
/// without `choices`, whether it is so by an operand that no choice (`is_choice`) holds.
fn is_null(expression: &ExpressionIR, choices: bool, null: &dyn Fn(&FieldRefIR) -> bool) -> bool {
    let is = |item: &ExpressionIR| is_null(item, choices, null);
    match expression {
        _ if !choices && is_choice(expression) => false,
        ExpressionIR::FieldRefIR(field) => null(field),
        ExpressionIR::UnaryIR(node) => is(&node.operand),
        ExpressionIR::CastIR(node) => is(&node.value),
        ExpressionIR::ComparisonIR(node) => is(&node.left) || is(&node.right),
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
            is(&node.left) && is(&node.right)
        }
        ExpressionIR::BinaryIR(node) => is(&node.left) || is(&node.right),
        ExpressionIR::MembershipIR(node) => !node.options.is_empty() && is(&node.value),
        ExpressionIR::BetweenIR(node) => is(&node.value) || is(&node.lower) && is(&node.upper),
        ExpressionIR::ConditionalIR(node) if is_guard(node) => is(&node.when_true),
        // CASE takes the ELSE where the condition is NULL.
        ExpressionIR::ConditionalIR(node) => {
            (is(&node.condition) || is(&node.when_true)) && is(&node.when_false)
        }
        ExpressionIR::CallIR(node) => match &*node.callee {
            "coalesce" => node.arguments.iter().all(is),
            "nullif" => node.arguments.first().is_some_and(is),
            // Each of these is NULL where an argument is (`render_mysql_expression`).
            callee
                if matches!(callee, "concat" | "round" | "date_trunc")
                    || _FUNCTION_ARITIES.iter().any(|(name, _)| *name == callee) =>
            {
                node.arguments.iter().any(is)
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether a type is one of the builtin types `names`.
fn is_type(kind: &TypeRefIR, names: &[&str]) -> bool {
    kind.canonical_kind == TypeKindIR::Builtin && names.contains(&kind.canonical_name.as_str())
}

/// Whether a relation has at most one row: by its LIMIT, or as an aggregate without groups.
fn is_single(relation: &RelationIR) -> bool {
    let outputs = relation.projections.iter().map(|item| &item.expression);
    (relation.limit.as_ref()).is_some_and(|limit| limit.value < 2)
        || relation.group_keys.is_empty()
            && source_order(outputs.cloned().collect())
                .any(|item| matches!(item, ExpressionIR::AggregateCallIR(_)))
}

/// native: a DISTINCT with a Float has its outputs as GROUP BY keys too, and its SQL is that GROUP
/// BY, which gives the Float one zero.
fn grouped_distinct(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    let outputs = || relation.projections.iter().map(|item| &item.expression);
    if relation.distinct.is_none() || !outputs().any(is_double_key) {
        return relation.clone();
    }
    let mut grouped = (**relation).clone();
    grouped.group_keys = outputs().cloned().collect();
    Arc::new(grouped)
}

/// An expression without its places in the source and with each field by its identity alone. Two
/// spellings of one key have the same.
fn placeless(expression: &ExpressionIR) -> ExpressionIR {
    _runtime_semantic_value(&expression.rewrite_field_refs(&mut |field| {
        field.field.is_some().then(|| {
            Arc::new(FieldRefIR {
                qualifier: Vec::new(),
                ..(**field).clone()
            })
        })
    }))
}

/// The GROUP BY keys of a relation and the PARTITION BY keys of the windows in its outputs, each
/// `placeless`.
fn grouping_keys(relation: &RelationIR) -> HashSet<ExpressionIR> {
    let outputs = relation.projections.iter().map(|item| &item.expression);
    let windows = partition_keys(outputs).into_iter().flatten();
    (relation.group_keys.iter())
        .map(placeless)
        .chain(windows.map(|key| placeless(&key)))
        .collect()
}

/// The PARTITION BY keys of the windows in some expressions; None without a window.
pub(super) fn partition_keys<'a>(
    expressions: impl Iterator<Item = &'a ExpressionIR>,
) -> Option<Vec<ExpressionIR>> {
    let mut found = None;
    for item in source_order(expressions.cloned().collect()) {
        let spec = match &item {
            ExpressionIR::WindowCallIR(call) => &call.spec,
            ExpressionIR::AggregateWindowCallIR(call) => &call.spec,
            _ => continue,
        };
        let keys = spec.partition_by.iter().cloned();
        found.get_or_insert_with(Vec::new).extend(keys);
    }
    found
}

/// Whether a comparison is an equality, or is one under NOT.
fn is_equality(node: &ComparisonIR) -> bool {
    matches!(node.operator.as_str(), "==" | "!=")
}

/// The input of its relation that a field reads, or None without JOINs.
pub fn input_ordinal(field: &FieldRefIR) -> Option<usize> {
    let input = field.field.as_ref()?.input?;
    usize::try_from(input).ok()
}

/// Whether an outer JOIN of `reader` NULL-extends an input: the FROM input (position 0, no kind)
/// or that of the JOIN before `position`.
fn is_extended(reader: &RelationIR, position: usize, kind: Option<JoinKindIR>) -> bool {
    matches!(kind, Some(JoinKindIR::Left | JoinKindIR::Full))
        || (reader.joins[position..].iter())
            .any(|join| matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full))
}

/// The relation or source that a field of `reader` reads: its owner, or for a field of a row of
/// unknown type the FROM input.
pub fn input_of<'a>(field: &'a FieldRefIR, reader: &'a RelationIR) -> &'a Arc<SymbolId> {
    (field.field.as_ref())
        .and_then(|field| field.owner.as_ref())
        .unwrap_or(&reader.source.target)
}

/// Whether MySQL can merge a relation's CTE into a reader: it has no DISTINCT, GROUP BY, LIMIT
/// or QUALIFY and, in its outputs, no aggregate, window or `any` beside a field that does not
/// read a `constant`.
fn merges(relation: &RelationIR, constant: &dyn Fn(&FieldRefIR) -> bool) -> bool {
    let apart = |output: &ExpressionIR| {
        let has = |wanted: &dyn Fn(&ExpressionIR) -> bool| {
            source_order(vec![output.clone()]).any(|item| wanted(&item))
        };
        let row = |item: &ExpressionIR| matches!(item, ExpressionIR::FieldRefIR(field) if !constant(field));
        has(&is_window)
            || has(&|item| matches!(item, ExpressionIR::AggregateCallIR(_)))
            || has(&|item| matches!(item, ExpressionIR::ExistsIR(_))) && has(&row)
    };
    relation.distinct.is_none()
        && relation.limit.is_none()
        && relation.qualify.is_none()
        && relation.group_keys.is_empty()
        && !relation
            .projections
            .iter()
            .any(|item| apart(&item.expression))
}

/// Whether MySQL 8.4 may count distinct values by an index beside a window, where each count is
/// then 0: the relation has no JOIN, and its only aggregates are such counts.
fn counts_by_index(relation: &RelationIR) -> bool {
    let outputs = relation.projections.iter().map(|item| &item.expression);
    let having = relation
        .result_predicate
        .iter()
        .map(|item| &item.expression);
    let qualify = relation.qualify.iter().map(|item| &item.expression);
    let roots: Vec<_> = outputs.chain(having).chain(qualify).cloned().collect();
    let mut counts = source_order(roots.clone()).filter_map(|item| match item {
        ExpressionIR::AggregateCallIR(call) => Some(call.function.starts_with("count_distinct")),
        _ => None,
    });
    !relation.group_keys.is_empty()
        && relation.joins.is_empty()
        && source_order(roots).any(|item| is_window(&item))
        && counts.next() == Some(true)
        && counts.all(|distinct| distinct)
}

/// `COALESCE(x, x)`, which is `x` but to MySQL no column of an index.
pub(super) fn coalesced(value: &ExpressionIR) -> ExpressionIR {
    coalesce(vec![value.clone(), value.clone()])
}

/// The COALESCE of one or more values of one type.
fn coalesce(arguments: Vec<ExpressionIR>) -> ExpressionIR {
    let callee = "coalesce".to_owned();
    ExpressionIR::CallIR(Arc::new(CallIR {
        span: arguments[0].span().clone(),
        value_type: arguments[0].value_type().clone(),
        callee_symbol: Some(Arc::new(SymbolId {
            namespace: SymbolNamespace::Callable,
            name: callee.clone(),
        })),
        callee,
        arguments,
    }))
}

/// Write each `same_value` of two columns so that neither is a value that MySQL looks the other up
/// by, where the statement compares two columns of the type by `=`, or by `<>`, which NOT makes
/// `=`. Where an index lookup by `a <=> b` serves a table, MySQL 8.4 drops `a = b` there and keeps
/// two NULLs, or with batched key access pairs a NULL with a 0. The columns of the `same_value` can
/// be of a type that is never NULL only by the equality that MySQL drops.
fn equalities_apart(statement: &mut [Arc<RelationIR>]) {
    let mut types = HashSet::new();
    let mut equated = |sides: [&ExpressionIR; 2]| {
        let nullable =
            |side: &&ExpressionIR| side.value_type().nullability != NullabilityIR::NonNull;
        if sides.iter().any(nullable)
            && let Some(names) = column_types(sides)
        {
            types.extend(names.map(str::to_owned));
        }
    };
    for item in &*statement {
        let hops = item.joins.iter().flat_map(|join| &join.hops);
        for equality in hops.flat_map(|hop| &hop.equalities) {
            equated([
                &ExpressionIR::FieldRefIR(equality.left.clone()),
                &ExpressionIR::FieldRefIR(equality.right.clone()),
            ]);
        }
        for part in source_order(relation_expressions(item)) {
            match &part {
                ExpressionIR::ComparisonIR(node) if matches!(&*node.operator, "==" | "!=") => {
                    equated([&node.left, &node.right]);
                }
                ExpressionIR::MembershipIR(node) => {
                    for option in &node.options {
                        equated([&node.value, option]);
                    }
                }
                _ => {}
            }
        }
    }
    if types.is_empty() {
        return;
    }
    for item in statement {
        let mut apart = (**item).clone();
        for place in places(&mut apart) {
            if let Place::Expression(part) | Place::Condition(part, _) = place {
                *part = same_value_apart(part, &types);
            }
        }
        if apart != **item {
            *item = Arc::new(apart);
        }
    }
}

/// Write the column of the row outside that an IN of two or more options tests, within an `any` in
/// a GROUP BY key or in the argument of an aggregate beside one, so that it is no column. MySQL
/// 8.4.12 and 8.4.13.1 group in a temporary table and may plan the ranges of the relation of the
/// `any` again for each row; for such an IN, and for no other test, they then look for a range over
/// the column of the temporary table, and the connection is lost. The test never gives a range
/// there, so the form costs none.
fn memberships_apart(statement: &mut [Arc<RelationIR>]) {
    for item in statement {
        if item.group_keys.is_empty() {
            continue;
        }
        let mut apart = (**item).clone();
        for place in places(&mut apart) {
            if let Place::Expression(part) = place {
                *part = membership_apart(part, false);
            }
        }
        if apart != **item {
            *item = Arc::new(apart);
        }
    }
}

fn membership_apart(expression: &ExpressionIR, within_any: bool) -> ExpressionIR {
    let within_any = within_any || matches!(expression, ExpressionIR::ExistsIR(_));
    let apart = expression.map_expression_fields(|part| membership_apart(part, within_any));
    match &apart {
        // A column of the row of an `any` is an AnyFieldIR.
        ExpressionIR::MembershipIR(node)
            if within_any
                && node.options.len() > 1
                && matches!(without_plus(&node.value), ExpressionIR::FieldRefIR(_)) =>
        {
            ExpressionIR::MembershipIR(Arc::new(MembershipIR {
                value: coalesced(&node.value),
                ..(**node).clone()
            }))
        }
        _ => apart,
    }
}

/// The types of two columns.
fn column_types([left, right]: [&ExpressionIR; 2]) -> Option<[&str; 2]> {
    Some([column_type(left)?, column_type(right)?])
}

/// The type of a column.
fn column_type(value: &ExpressionIR) -> Option<&str> {
    match without_plus(value) {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => {
            Some(&value.value_type().canonical_name)
        }
        _ => None,
    }
}

/// A value without the unary plus before it, which MySQL leaves out.
fn without_plus(value: &ExpressionIR) -> &ExpressionIR {
    match value {
        ExpressionIR::UnaryIR(node) if node.operator == "+" => without_plus(&node.operand),
        _ => value,
    }
}

/// `a <=> b` of `equalities_apart` as `COALESCE(a, a) <=> b AND a <=> COALESCE(b, b)`, which
/// leaves MySQL an index lookup of either.
fn same_value_apart(expression: &ExpressionIR, types: &HashSet<String>) -> ExpressionIR {
    let apart = expression.map_expression_fields(|part| same_value_apart(part, types));
    let ExpressionIR::CallIR(call) = &apart else {
        return apart;
    };
    let [left, right] = call.arguments.as_slice() else {
        return apart;
    };
    if call.callee != "same_value"
        || !column_types([left, right])
            .is_some_and(|names| names.iter().any(|name| types.contains(*name)))
    {
        return apart;
    }
    let same = |left: ExpressionIR, right: ExpressionIR| {
        ExpressionIR::CallIR(Arc::new(CallIR {
            arguments: vec![left, right],
            ..(**call).clone()
        }))
    };
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: call.span.clone(),
        value_type: call.value_type.clone(),
        left: same(coalesced(left), right.clone()),
        operator: "and".to_owned(),
        right: same(left.clone(), coalesced(right)),
    }))
}

/// An expression with each field that `is_hashed` finds coalesced where MySQL may read a range of
/// it for each row: in a condition, where it is compared by order or by `!=` with another
/// column or tested by `is not None`, and in an `any`, with anything. `negated` is whether
/// `expression` stands under NOT.
fn range_apart(
    expression: &ExpressionIR,
    is_hashed: &dyn Fn(&ExpressionIR) -> bool,
    condition: bool,
    within_any: bool,
    negated: bool,
) -> ExpressionIR {
    let within_any = within_any || matches!(expression, ExpressionIR::ExistsIR(_));
    let not = matches!(expression, ExpressionIR::UnaryIR(node) if node.operator == "not");
    let apart = expression
        .map_expression_fields(|part| range_apart(part, is_hashed, condition, within_any, not));
    let (bounds, columns) = match &apart {
        // `not (a != b)` is an equality.
        ExpressionIR::ComparisonIR(node)
            if node.operator != "==" && !(negated && node.operator == "!=") =>
        {
            (vec![&node.left, &node.right], 2)
        }
        ExpressionIR::BetweenIR(node) => (vec![&node.value, &node.lower, &node.upper], 2),
        // `a is not None` is a range of `a` alone.
        ExpressionIR::IsNullIR(node) if node.negated != negated => (vec![&node.value], 1),
        _ => return apart,
    };
    let read = bounds.iter().filter(|bound| reads_column(bound)).count();
    if !within_any && (!condition || read < columns) {
        return apart;
    }
    apart.map_expression_fields(|bound| {
        if is_hashed(bound) {
            coalesced(bound)
        } else {
            bound.clone()
        }
    })
}

/// The relation whose rows an `any` or a semi or anti JOIN tests: by the name of the `any`, with
/// whether the rows outside it can be those of a stored relation, or as an input of the reader.
#[derive(Clone, Copy)]
enum Own<'a> {
    Any(&'a str, bool),
    Input(i64),
}

impl Own<'_> {
    /// Whether an expression reads a column of another row than this relation's.
    fn reads_outside(self, expression: &ExpressionIR) -> bool {
        source_order(vec![expression.clone()]).any(|item| match (&item, self) {
            (ExpressionIR::FieldRefIR(field), Own::Input(own)) => {
                input_ordinal(field) != usize::try_from(own).ok()
            }
            (ExpressionIR::AnyFieldIR(field), Own::Any(own, _)) => field.binding != own,
            (ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_), _) => true,
            _ => false,
        })
    }
}

/// An expression with `0.0` added to each Float that it compares by equality
/// (`Ctes::zeros_apart`): a column of a row that can be one of a `stored` relation with anything,
/// as `over_stored` says of the rows here; and in the test of an `own` relation two columns, or
/// one of a row outside, an Int or a Decimal too, with a DOUBLE.
fn zeros_apart(
    expression: &ExpressionIR,
    stored: &HashSet<Arc<SymbolId>>,
    over_stored: bool,
    own: Option<Own<'_>>,
) -> ExpressionIR {
    let (over_stored, own) = match expression {
        ExpressionIR::ExistsIR(any) => {
            let outside = over_stored || matches!(own, Some(Own::Any(_, true)));
            let own = Own::Any(&any.binding, outside);
            (stored.contains(&any.target), Some(own))
        }
        _ => (over_stored, own),
    };
    let apart =
        expression.map_expression_fields(|part| zeros_apart(part, stored, over_stored, own));
    if !over_stored && own.is_none() {
        return apart;
    }
    let outside = |item: &&ExpressionIR| own.is_some_and(|own| own.reads_outside(item));
    let double = has_two_zeros;
    let over_stored = |item: &ExpressionIR| {
        over_stored || matches!(own, Some(Own::Any(_, true))) && outside(&item)
    };
    // Beside an Int or a Decimal column too, which MySQL converts to the Float: in a semijoin
    // it looks the row outside up by any DOUBLE, a constant -0.0 among them, but no DOUBLE by a
    // DECIMAL, as which it reads a literal.
    let equal = |values: &[&ExpressionIR]| {
        let floats: Vec<_> = (values.iter()).filter(|item| double(item)).collect();
        let beside = |item: &&ExpressionIR| floats.len() > usize::from(double(item));
        floats.iter().any(|item| reads_column(item))
            && (values.iter().any(|item| over_stored(item))
                || values.iter().filter(|item| reads_column(item)).count() > 1)
            || values.iter().any(|item| outside(item) && beside(item))
    };
    let compared = match &apart {
        ExpressionIR::ComparisonIR(node) if matches!(&*node.operator, "==" | "!=") => {
            equal(&[&node.left, &node.right])
        }
        ExpressionIR::MembershipIR(node) => {
            let values: Vec<_> = std::iter::once(&node.value).chain(&node.options).collect();
            equal(&values)
        }
        ExpressionIR::CallIR(call) if call.callee == "same_value" => {
            equal(&call.arguments.iter().collect::<Vec<_>>())
        }
        // MySQL finds the rows of a range of one value by that value, those of a source table
        // only where the bounds are constants. In a stored one it also finds a row by a value
        // that the range holds between two of its columns.
        ExpressionIR::BetweenIR(node) => {
            let values = [&node.value, &node.lower, &node.upper];
            (values.iter().any(|item| over_stored(item))
                || !reads_column(&node.lower) && !reads_column(&node.upper))
                && equal(&values)
        }
        _ => false,
    };
    if !compared {
        return apart;
    }
    // The SQL casts an `Any` beside a DOUBLE to one (`mysql_pairs`), and that can be -0.0 too. Of a
    // split range it casts one only in the test with the DOUBLE, and the other compares its value.
    let casts = !matches!(&apart, ExpressionIR::BetweenIR(node) if is_split(node));
    apart.map_expression_fields(|item| {
        if double(item) || casts && _builtin_type_name(item) == Some("Any") {
            canonical_zero(item)
        } else {
            item.clone()
        }
    })
}

/// Whether MySQL can keep -0.0 for a number: it holds it as a DOUBLE. One that is written as a
/// number can be no zero but `0.0`, which MySQL reads as a DECIMAL.
fn has_two_zeros(value: &ExpressionIR) -> bool {
    !is_literal(value) && is_double_key(value)
}

/// An expression with each equality of a Float in it written as its `zero_test`.
fn zero_tests(
    expression: &ExpressionIR,
    type_of: &dyn Fn(&ExpressionIR) -> Option<Stated>,
    is_constant: &dyn Fn(&ExpressionIR) -> bool,
    kept: Kept,
) -> ExpressionIR {
    let inside = match expression {
        ExpressionIR::ExistsIR(_) => Kept::True,
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => kept,
        ExpressionIR::UnaryIR(node) if node.operator == "not" => kept.negated(),
        _ => Kept::Any,
    };
    let apart =
        expression.map_expression_fields(|part| zero_tests(part, type_of, is_constant, inside));
    let negated = |test: bool| if test { "!=" } else { "==" };
    let (operator, left, right, range) = match &apart {
        ExpressionIR::ComparisonIR(node) if is_equality(node) => {
            (&*node.operator, &node.left, &node.right, None)
        }
        ExpressionIR::MembershipIR(node) if node.options.len() == 1 => {
            (negated(node.negated), &node.value, &node.options[0], None)
        }
        ExpressionIR::CallIR(call) if call.callee == "same_value" && call.arguments.len() == 2 => {
            ("same_value", &call.arguments[0], &call.arguments[1], None)
        }
        ExpressionIR::BetweenIR(node) => ("==", &node.value, &node.lower, Some(node)),
        _ => return apart,
    };
    // A column of no stated type may be a Float beside a number, or beside a text that reads as
    // one. Two of them may be texts, which have no sum.
    let upper = range.map_or(right, |node| &node.upper);
    let types = [left, right, upper].map(type_of);
    let [value_type, bound_type, upper_type] = types;
    let is_float = |item: &ExpressionIR, stated: Option<Stated>, other: Option<Stated>| {
        let number = matches!(
            other,
            Some(Stated::Float | Stated::Number | Stated::ZeroText)
        );
        reads_column(item) && (stated == Some(Stated::Float) || stated.is_none() && number)
    };
    let reads_float = is_float(left, value_type, bound_type)
        || is_float(left, value_type, upper_type)
        || is_float(right, bound_type, value_type)
        || is_float(upper, upper_type, value_type);
    // A number, a text and a column of no stated type are not one value. The sum of a date, which
    // the column can be, compares otherwise than the date.
    let kind = |stated| match stated {
        Some(Stated::Float) => Some(Stated::Number),
        _ => stated,
    };
    // Nor has a text between two of them one type with both.
    let mixed = range.is_some() && value_type == Some(Stated::ZeroText);
    if !reads_float || mixed || kind(bound_type) != kind(upper_type) {
        return apart;
    }
    let is_text = types.contains(&Some(Stated::ZeroText));
    // Beside a DOUBLE the SQL casts an `Any` to one (`mysql_pairs`), whose sum is that value.
    let sides = [left, right, upper];
    let is_any = |item: &ExpressionIR| _builtin_type_name(item) == Some("Any");
    let double = sides.iter().any(|item| has_two_zeros(item));
    let untyped = (sides.iter().zip(types))
        .any(|(item, stated)| stated.is_none() && !(double && is_any(item)));
    // Each copy of an `any` holds its tests again, so an `any` in an `any` stands once. A test that
    // MySQL computes needs one copy, reads no index and compares each type as `=` does.
    let is_any_test = |item: &ExpressionIR| matches!(item, ExpressionIR::ExistsIR(_));
    let copies_tests = untyped
        && source_order(sides.map(Clone::clone).to_vec())
            .filter(is_any_test)
            .any(|item| {
                source_order(vec![item])
                    .skip(1)
                    .any(|part| is_any_test(&part))
            });
    // `Ctes::zeros_apart` has written it as sums, or as one beside a number that is no DOUBLE.
    if !untyped
        && sides.iter().any(|item| is_zero_sum(item))
        && (sides.iter()).all(|item| is_zero_sum(item) || !has_two_zeros(item))
    {
        return apart;
    }
    let binary = |left: ExpressionIR, operator: &str, right: ExpressionIR| {
        ExpressionIR::BinaryIR(Arc::new(BinaryIR {
            span: apart.span().clone(),
            value_type: apart.value_type().clone(),
            left,
            operator: operator.to_owned(),
            right,
        }))
    };
    let compare = |left: &ExpressionIR, operator: &str, right: &ExpressionIR| {
        ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
            span: apart.span().clone(),
            value_type: apart.value_type().clone(),
            left: left.clone(),
            operator: operator.to_owned(),
            right: right.clone(),
        }))
    };
    let is_null = |value: &ExpressionIR| {
        ExpressionIR::IsNullIR(Arc::new(IsNullIR {
            span: apart.span().clone(),
            value_type: apart.value_type().clone(),
            value: value.clone(),
            negated: false,
        }))
    };
    let (low, joined, high) = match operator {
        "!=" => ("<", "or", ">"),
        _ => (">=", "and", "<="),
    };
    let bounded = || {
        binary(
            compare(left, low, right),
            joined,
            compare(left, high, upper),
        )
    };
    let zeros = || match &apart {
        ExpressionIR::CallIR(_) => apart.map_expression_fields(canonical_zero),
        _ => compare(&canonical_zero(left), operator, &canonical_zero(right)),
    };
    let [value, bound] = [left, right].map(zero_operand);
    if let Some(node) = range {
        let top = zero_operand(upper);
        let alike = unqualified(right) == unqualified(upper);
        return match range_test(kept, value, bound, top) {
            ZeroTest::Plain => apart,
            _ if copies_tests => coalesce(vec![apart.clone()]),
            ZeroTest::Bounds if !untyped => bounded(),
            // MySQL takes a BETWEEN of one bound twice for an equality, but not one of two texts
            // such as '0' and '0.0', between which it compares a date otherwise than with each.
            _ if is_text && !alike && [bound, top] == [Operand::Zero; 2] => apart,
            _ if is_text || untyped && value_type.is_none() && alike => bounded(),
            // The parts of one BETWEEN have one type, by which MySQL compares a text as a number.
            _ => {
                let mut node = (**node).clone();
                node.upper = canonical_zero(upper);
                ExpressionIR::BetweenIR(Arc::new(node))
            }
        };
    }
    match zero_test(operator, kept, value, bound) {
        ZeroTest::Plain => apart,
        _ if copies_tests => coalesce(vec![apart.clone()]),
        ZeroTest::Bounds => bounded(),
        // A column of no stated type can be a DATETIME, a YEAR, an ENUM or a JSON value, whose sum
        // is another value than the one that `=` compares with a constant. MySQL compares it with
        // another column as a number, but for a JSON value, so there the sums give a JOIN its hash.
        _ if untyped => {
            let test = if operator == "same_value" {
                binary(
                    bounded(),
                    "or",
                    binary(is_null(left), "and", is_null(right)),
                )
            } else {
                bounded()
            };
            let columns = [value, bound] == [Operand::Field; 2];
            let stated = |item: &ExpressionIR| _builtin_type_name(item).is_some();
            if columns
                && operator != "!="
                && stated(left)
                && stated(right)
                && !is_constant(left)
                && !is_constant(right)
            {
                binary(test, "and", zeros())
            } else {
                test
            }
        }
        ZeroTest::Join => binary(bounded(), joined, zeros()),
        ZeroTest::Listed { .. } | ZeroTest::Zeros => zeros(),
    }
}

/// Whether an expression is a `canonical_zero`.
fn is_zero_sum(value: &ExpressionIR) -> bool {
    matches!(value, ExpressionIR::BinaryIR(node) if node.operator == "+"
        && matches!(&node.right, ExpressionIR::LiteralIR(zero) if zero.value == StaticValue::Float(0.0)))
}

/// `value + 0.0`, which is 0.0 for both zeros.
fn canonical_zero(value: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: value.span().clone(),
        value_type: value.value_type().clone(),
        left: value.clone(),
        operator: "+".to_owned(),
        right: ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: value.span().clone(),
            value_type: value.value_type().clone(),
            value: StaticValue::Float(0.0),
        })),
    }))
}

/// A single file has no bound value.
fn zero_operand(value: &ExpressionIR) -> Operand {
    let mut literal = value;
    while let ExpressionIR::UnaryIR(node) = literal
        && matches!(&*node.operator, "-" | "+")
    {
        literal = &node.operand;
    }
    match literal {
        ExpressionIR::LiteralIR(node) => {
            let number = match &node.value {
                StaticValue::Int(0) => Some(0.0),
                StaticValue::Str(text) => text.trim().parse().ok(),
                value => value.binary64(),
            };
            if number == Some(0.0) {
                Operand::Zero
            } else {
                Operand::Nonzero
            }
        }
        _ if matches!(
            value,
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
        ) =>
        {
            Operand::Field
        }
        _ if reads_column(value) => Operand::Row,
        _ => Operand::Constant,
    }
}

fn reads_column(expression: &ExpressionIR) -> bool {
    source_order(vec![expression.clone()]).any(|item| {
        matches!(
            item,
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
        )
    })
}

/// A place of a relation that holds field references.
enum Place<'a> {
    Expression(&'a mut ExpressionIR),
    /// The WHERE, or the condition of a JOIN, with its input where SQL writes that as an
    /// existence test.
    Condition(&'a mut ExpressionIR, Option<i64>),
    Field(&'a mut Arc<FieldRefIR>),
    Window(&'a mut Arc<NamedWindowLocalSpecIR>),
}

/// The places of a relation in the order in which the ports of a FULL JOIN number its fields.
fn places(relation: &mut RelationIR) -> Vec<Place<'_>> {
    let mut found = Vec::new();
    for item in &mut relation.projections {
        found.push(Place::Expression(&mut Arc::make_mut(item).expression));
    }
    for join in &mut relation.joins {
        let join = Arc::make_mut(join);
        for equality in (join.hops.iter_mut()).flat_map(|hop| &mut Arc::make_mut(hop).equalities) {
            let equality = Arc::make_mut(equality);
            found.push(Place::Field(&mut equality.left));
            found.push(Place::Field(&mut equality.right));
        }
        let any = _exists_keyword(join.kind).map(|_| join.target_input);
        found.extend((join.condition.iter_mut()).map(|item| Place::Condition(item, any)));
        found.extend(join.latest.iter_mut().map(Place::Field));
    }
    let filter = relation.filter.iter_mut();
    found.extend(filter.map(|item| Place::Condition(&mut Arc::make_mut(item).expression, None)));
    found.extend(relation.group_keys.iter_mut().map(Place::Expression));
    let having = relation.result_predicate.iter_mut();
    found.extend(having.map(|item| Place::Expression(&mut Arc::make_mut(item).expression)));
    let qualify = relation.qualify.iter_mut();
    found.extend(qualify.map(|item| Place::Expression(&mut Arc::make_mut(item).expression)));
    let windows = relation.named_windows.iter_mut();
    found.extend(windows.map(|item| Place::Window(&mut Arc::make_mut(item).local_spec)));
    let order = relation.order_by.iter_mut();
    found.extend(order.map(|item| Place::Expression(&mut Arc::make_mut(item).expression)));
    found
}

/// The relation with each field reference through `rewrite`.
pub fn map_fields(relation: &RelationIR, rewrite: &mut FieldRefRewrite) -> RelationIR {
    let mut mapped = relation.clone();
    for place in places(&mut mapped) {
        match place {
            Place::Expression(item) | Place::Condition(item, _) => {
                *item = item.rewrite_field_refs(rewrite);
            }
            Place::Field(item) => *item = rewrite(item).unwrap_or_else(|| item.clone()),
            Place::Window(item) => {
                *item = rewrite_local_spec(item, &mut field_rewrite(rewrite));
            }
        }
    }
    mapped
}
