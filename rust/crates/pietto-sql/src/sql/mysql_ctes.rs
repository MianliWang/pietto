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

use std::cell::{LazyCell, OnceCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use pietto_ir::ir::model::{
    _field_refs, _input_of, AggregateCallIR, BinaryIR, CallIR, ComparisonIR, ConditionalIR,
    DefinitionIR, ExistsIR, ExpressionIR, ExpressionRewrite, FieldId, FieldRefIR, FieldRefRewrite,
    IsNullIR, JoinIR, JoinKindIR, LiteralIR, MembershipIR, NamedWindowLocalSpecIR, NullabilityIR,
    ProjectionIR, RelationIR, ScriptIR, ShapeItemIR, StaticValue, SymbolId, SymbolNamespace,
    TypeKindIR, TypeRefIR, UnaryIR, field_rewrite, rewrite_local_spec,
};
use pietto_semantic::semantic::data_rules::Reference;
use pietto_semantic::semantic::source_connectors::{FILE_SET, FILE_VALUES};

use crate::sql::early_tests::Certain;
use crate::sql::expressions::_builtin_type_name;
use crate::sql::filter_guards::{
    Equated, Reading, Told, Valued, equated, guard_tested, has_outer_join, is_pushed_failing, keep,
    parsed, pushed_failing,
};
use crate::sql::grouping_sets::{is_flag, replace_key};
use crate::sql::joins::{
    _exists_keyword, ConditionOf, full_join_key, is_outer, joined_tests, rowless,
};
use crate::sql::latest_rows::{LatestRows, conjuncts, earlier_rows, earlier_sides};
use crate::sql::mysql_collations::TextColumns;
use crate::sql::mysql_expressions::{
    _FUNCTION_ARITIES, are_alike, beside_any, column, drop_plus, equals_bound, fails_itself,
    has_canonical_key, hold_again, hold_brought, hold_order, hold_text_columns, holds, is_builtin,
    is_choice, is_computed_once, is_enum, is_guard, is_literal, is_mysql_double, is_near_zero,
    is_split, is_text, is_walk_step, is_whole, late_outputs, marked, may_be_integer_column,
    nests_any, number_literal, render_mysql_expression, reruns, runs_again, sorted_extreme,
    with_reader, without_plus, written_alike,
};
use crate::sql::mysql_extremes::{Comparison, Computed, Held, Test, any_other, misread};
use crate::sql::mysql_filters::{filter_stored, reads_relation};
use crate::sql::mysql_lookups::Declared;
use crate::sql::mysql_paired::_sha256;
use crate::sql::mysql_pairs;
use crate::sql::mysql_relations::{_join_aliases, _relation_input_sql, flagged_keys, sets_alone};
use crate::sql::mysql_zeros::{Kept, Operand, ZeroTest, range_test, zero_test};
use crate::sql::null_order::{NullOrderDialect, key_order};
use crate::sql::relations::{
    _exists_reads, _read_targets, _relation_uses_qualified_fields, Relations, Sources, casefold,
    generated, is_window, relation_expressions, set_reads, source_order,
};
use crate::sql::render::statement;
use crate::sql::server_limits::compared_sql;
use crate::sql::sets::is_operand;
use crate::sql::window_strategy::{_runtime_semantic_value, window_spec_of};

/// What MySQL makes of the relations of an emission's statements, decided once for each.
#[derive(Debug, Default)]
pub struct Ctes {
    described: HashMap<Arc<SymbolId>, Described>,
    /// The relations that MySQL would merge and must not: their CTEs end in a LIMIT.
    pub kept: HashSet<Arc<SymbolId>>,
    /// The form of each asof JOIN that this statement changes, by its relation.
    latest: HashMap<Arc<SymbolId>, LatestRows>,
    /// What the file declares of its sources.
    pub declared: Arc<Declared<Arc<SymbolId>>>,
}

/// What the shapes of the sources of a file declare, and its checks `references`.
pub fn declared(script: &ScriptIR, references: &[Reference]) -> Declared<Arc<SymbolId>> {
    let shapes: HashMap<_, _> = (script.definitions.iter())
        .filter_map(|definition| match definition {
            DefinitionIR::ShapeIR(shape) => Some((&shape.symbol, shape)),
            _ => None,
        })
        .collect();
    let mut found = Declared::default();
    let mut sources = HashMap::new();
    for definition in &script.definitions {
        let DefinitionIR::SourceIR(source) = definition else {
            continue;
        };
        sources.insert(&*source.name, &source.symbol);
        let shape = source
            .shape_symbol
            .as_ref()
            .and_then(|shape| shapes.get(shape));
        let mut valued: Valued = Vec::new();
        for item in shape.iter().flat_map(|shape| &shape.items) {
            let (of, fields) = match item {
                ShapeItemIR::ShapeFieldIR(field) if field.nullability == NullabilityIR::NonNull => {
                    valued.push((field.name.clone(), field.type_ref.clone()));
                    continue;
                }
                ShapeItemIR::ShapeUniqueIR(key) => (&mut found.unique, &key.fields),
                ShapeItemIR::ShapeIndexIR(index) if index.predicate.is_none() => {
                    (&mut found.indexes, &index.fields)
                }
                _ => continue,
            };
            of.entry(source.symbol.clone())
                .or_default()
                .push(fields.clone());
        }
        let keys = found.unique.get(&source.symbol);
        let is_key = |name: &String| keys.into_iter().flatten().flatten().any(|key| key == name);
        valued.sort_by_key(|(name, _)| !is_key(name));
        found.valued.insert(source.symbol.clone(), valued);
    }
    found.references = (references.iter())
        .filter_map(|(child, parent, fields)| {
            let of = |name: &String| sources.get(&**name).map(|source| (*source).clone());
            Some((of(child)?, of(parent)?, fields.clone()))
        })
        .collect();
    found
}

/// How an alias of `own_input` begins.
const OWN_INPUT: &str = "__pietto_input";

/// The alias by which a SELECT reads its relation where MySQL could take a key of it for an output,
/// the `number`th of its statement. The statement may read a view that is made of another one of
/// Pietto, with such an alias in it: but that one has other `names`, as no view reads itself.
// server fault: key-taken-for-an-output
pub fn own_input(number: usize, names: impl IntoIterator<Item = String>) -> String {
    let names: Vec<_> = names.into_iter().collect();
    let digest = _sha256(&names.join(", "));
    format!("{OWN_INPUT}{number}_{}", &digest[..8])
}

/// What MySQL makes of one relation, in whichever statement.
#[derive(Debug)]
struct Described {
    /// The relation as the statement filters it (`filter_stored`).
    filtered: Arc<RelationIR>,
    /// The relation as its SQL is written.
    relation: Arc<RelationIR>,
    /// Whether MySQL merges its CTE into a reader, and whether it would but for `Ctes::kept`.
    merges: bool,
    mergeable: bool,
    columns: HashMap<String, Column>,
    /// The `Reader::witness` of its outputs that are `Column::witnessed`.
    witness: Option<Arc<FieldRefIR>>,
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
    /// The sets that MySQL can push a condition of its into, it itself among them.
    sets: HashSet<Arc<SymbolId>>,
    /// Whether MySQL can fail to compute a value of it or of a relation below it, or runs an outer
    /// JOIN there.
    uncertain: bool,
    /// The JOINs of its SQL (`Ctes::chains`), but for its tests.
    joins: Joins,
    /// The form of its asof JOIN (`Ctes::latest_rows`).
    latest: LatestRows,
    /// Whether its SQL computes an asof JOIN.
    asof: bool,
    /// The columns that it reads and that the statement compares with one of another table.
    equated: Equated,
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
// server fault: hash-join-run-again
fn misruns([outer, joins, anti]: Joins) -> bool {
    outer > 0 && joins > 1 || anti > 0 && joins > 0
}

/// The JOIN that MySQL makes of a test.
fn tested(semijoin: bool) -> Joins {
    if semijoin { [0, 1, 0] } else { [0, 0, 1] }
}

/// The JOINs that a test adds with those `inside` its SQL: a semijoin's stand beside its reader's,
/// but an antijoin's SQL is its build input. A test whose own SQL holds an antijoin counts too:
/// MySQL joins it unless it makes that antijoin, which it does not of a `not any` that reads no
/// tested row (b-cx/REPORT-r2.md).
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

/// The JOINs that MySQL makes of a query's tests, those of the tests inside its semijoins too.
fn query_joins(tests: &[(&Arc<ExistsIR>, bool)]) -> Joins {
    (tests.iter()).fold(NO_JOINS, |count, (test, semijoin)| {
        let inside = if *semijoin {
            query_joins(&joined_tests(&test.predicate, ConditionOf::Any))
        } else {
            NO_JOINS
        };
        both(both(count, tested(*semijoin)), inside)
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
    /// The source whose field it is, below the merged CTEs, and the field, where the rows are that
    /// source's.
    origin: Option<CteColumn>,
    /// The CTE that stores it.
    cte: Option<CteColumn>,
    /// For a computed column that reads no other, a digest of its SQL and whether that is a plain
    /// constant.
    constant: Option<(u64, bool)>,
    /// A literal that a comparison can also write directly on its other side.
    literal: Option<Arc<LiteralIR>>,
    /// Whether it is computed from a computed constant that an outer JOIN below may leave out.
    holds_lost: bool,
    /// A digest of its SQL after MySQL merges the CTEs below it, with each stored column known by
    /// the alias of its table where a CTE reads it; None after a FULL JOIN.
    merged: Option<u64>,
    /// For a computed column, a digest of that SQL without the names of its stored columns.
    shape: Option<u64>,
    /// Whether it is computed and may have a value in a row whose stored columns are all NULL.
    filled: bool,
    /// Whether it is a date or a time that would have one but asks the `Reader::witness`.
    witnessed: bool,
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
    /// Forgets the relations, whose SQL held the texts of another statement.
    pub fn clear(&mut self) {
        self.described.clear();
    }

    /// The facts of a statement in which `server_limits::cuts` stores the relations `kept` and the
    /// asof JOINs of others have the forms `latest`.
    pub fn keeping(
        kept: HashSet<Arc<SymbolId>>,
        latest: HashMap<Arc<SymbolId>, LatestRows>,
    ) -> Self {
        Self {
            kept,
            latest,
            ..Self::default()
        }
    }

    /// The relations of one statement as its SQL is written, or, with the ones to keep apart from
    /// their readers in it (`kept`), what the statement is described anew from. Each
    /// relation comes after those it reads, the SELECT itself last.
    pub fn statement(
        &mut self,
        statement: &[&Arc<RelationIR>],
        sources: &Sources,
        relations: &Relations,
    ) -> Result<Vec<Arc<RelationIR>>, Box<Self>> {
        let mut statement = null_tests_of_rows(statement);
        null_tests_of_keys(&mut statement);
        let statement: &[_] = &statement.iter().collect::<Vec<_>>();
        let stored =
            |item: &RelationIR| self.kept.contains(&item.symbol) || !merges(item, &|_| false);
        hold_brought(statement, &stored);
        hold_again(run_again(statement, &stored));
        let mut written = Vec::new();
        let mut kept = self.kept.clone();
        // The next step of a walk and the rows of the walk both read each of these steps. Merged,
        // each read would join all steps before it again, and MySQL could begin that JOIN at edges
        // that no seed reaches.
        let steps = statement.iter().map(|item| &item.symbol);
        kept.extend(steps.filter(|step| is_walk_step(step)).cloned());
        let filtered = filter_stored(statement, &mut kept, sources);
        let statement: Vec<_> = filtered.iter().collect();
        let plain: Vec<_> = (statement.iter().copied())
            .map(|item| without_pluses(item))
            .collect();
        let equated = equated(&plain.iter().collect::<Vec<_>>());
        let mut again = HashSet::new();
        for item in statement {
            // Another statement of the file can have described it, with other JOINs or filters.
            let reads = _read_targets(item);
            let own = equated
                .iter()
                .filter(|((of, _), _)| of == &item.symbol || reads.contains(of));
            let own = own.map(|(name, by)| (name.clone(), *by)).collect();
            let described = self.described.get(&item.symbol).filter(|described| {
                described.equated == own
                    && described.filtered == *item
                    && !reads.iter().any(|read| again.contains(read))
            });
            if described.is_none() {
                let described = self.describe(item, sources, relations, own);
                self.described.insert(item.symbol.clone(), described);
                again.insert(item.symbol.clone());
            }
            let described = &self.described[&item.symbol];
            written.push(described.relation.clone());
            kept.extend(described.kept.iter().cloned());
        }
        guard_tested(true, &mut written, &|relation| self.told(relation));
        if kept.len() == self.kept.len() {
            let rerun = self.rerun(&written);
            kept.extend(rerun.difference(&self.limited(&written)).cloned());
        }
        if kept.len() == self.kept.len() {
            kept.extend(self.unfound(&written, relations));
        }
        if kept.len() == self.kept.len() {
            self.compute_once(&written, &mut kept);
        }
        if kept.len() > self.kept.len() {
            return Err(Box::new(Self {
                kept,
                latest: self.latest.clone(),
                declared: self.declared.clone(),
                ..Self::default()
            }));
        }
        self.hashes_apart(&mut written);
        self.zeros_apart(&mut written, sources);
        self.zeros_in_order(&mut written);
        // After them: a sum with zero gives MySQL no column to look up by.
        equalities_apart(&mut written);
        memberships_apart(&mut written);
        // After `equalities_apart`, which looks for equalities of two columns.
        self.pushes_apart(&mut written);
        // After them all: an equality that one of them writes apart is none of two columns.
        self.keys_apart(&mut written, sources);
        // Last: it reads the conditions as the passes before it write them.
        self.extremes_apart(&mut written);
        self.lookups_apart(&mut written);
        self.pushed_nulls_apart(&mut written);
        self.null_days_apart(&mut written);
        let limited = self.limited(&written);
        let merged = |symbol: &Arc<SymbolId>| self.merges(symbol) && !limited.contains(symbol);
        // `mysql_relations` writes each of these with a derived table of the inputs before.
        let derived = |item: &RelationIR| {
            let kept = |join: &Arc<JoinIR>| join.kind == JoinKindIR::Full || join.latest.is_some();
            item.joins.iter().any(kept) || self.chain(item).is_some()
        };
        hold_text_columns(TextColumns::of(&written, sources, &merged, &derived));
        Ok(written)
    }

    /// Write the null test of a column by which MySQL reads a value that can fail out of a relation
    /// that it stores as `x <=> NULL` (`null_tests_apart`). Where a condition makes the outer JOIN
    /// around that relation inner, MySQL pushes the condition into it and takes an `x IS NULL` in
    /// it for a constant, as the value there is never NULL. It then computes x while it plans, over the
    /// row that the buffer of the open table still holds: the statement, and its EXPLAIN, ends with
    /// error 1690 for a row that a filter removes, from the second run on (b-tz05/r2/live/raw3.py).
    // server fault: pushed-null-test-computed-early
    fn pushed_nulls_apart(&self, statement: &mut [Arc<RelationIR>]) {
        if !has_outer_join(statement) {
            return;
        }
        let told = |relation: &SymbolId| self.told(relation);
        let pushed = pushed_failing(statement, &told);
        for item in statement.iter_mut() {
            let is_pushed =
                |value: &ExpressionIR| is_pushed_failing(item, &told, &pushed, without_plus(value));
            // MySQL matches a window key to its GROUP BY by the expression, including its tests.
            let apart =
                map_expressions(item, &mut |part| null_tests_apart(part, false, &is_pushed));
            if apart != **item {
                *item = Arc::new(apart);
            }
        }
    }

    /// Has MySQL store each relation that computes an asof JOIN and is read more than once: merged,
    /// each read would compute it again, so a chain of such relations would double the work at each
    /// step.
    fn compute_once(&self, statement: &[Arc<RelationIR>], kept: &mut HashSet<Arc<SymbolId>>) {
        let limited = self.limited(statement);
        let mut times: HashMap<&Arc<SymbolId>, usize> = HashMap::new();
        for item in statement.iter().rev() {
            let symbol = &item.symbol;
            let described = &self.described[symbol];
            // Nothing reads the last one.
            let count = times.get(symbol).copied().unwrap_or(1);
            let mut merged = described.merges && !limited.contains(symbol);
            if merged && described.asof && count > 1 {
                kept.insert(symbol.clone());
                merged = false;
            }
            let own = if merged { count } else { 1 };
            for read in &described.reads {
                let count = times.entry(read).or_default();
                *count = count.saturating_add(own);
            }
        }
    }

    /// Write the null test of a day or a time, by which MySQL reads the rows of a set that it stores, as
    /// `x <=> NULL`. Where the column is NOT NULL in every table of the set, MySQL makes the test
    /// `x = '0000-00-00'`, pushes it into the SELECTs of the set as text, and then refuses the date
    /// (error 1525) under NO_ZERO_DATE, which the default `sql_mode` has. It does so with a test that
    /// each row has to pass, of a column that no merged relation gives.
    // server fault: pushed-null-test-of-a-day
    fn null_days_apart(&self, statement: &mut [Arc<RelationIR>]) {
        if statement.iter().all(|item| item.set.is_none()) {
            return;
        }
        // The relations that read the rows of a set, through any number of others.
        let mut of_sets: HashSet<Arc<SymbolId>> = HashSet::new();
        for item in statement {
            let is_day = |value: &ExpressionIR| {
                let read = match without_plus(value) {
                    ExpressionIR::FieldRefIR(field) => input_of(field, item),
                    ExpressionIR::AnyFieldIR(field) => &field.relation,
                    _ => return false,
                };
                is_type(value.value_type(), &["Date", "Timestamp", "Instant"])
                    && of_sets.contains(read)
                    && !self.merges(read)
            };
            let mut apart = (**item).clone();
            for place in places(&mut apart) {
                match place {
                    Place::Expression(part) => *part = null_days(part, None, &is_day),
                    Place::Condition(part, any) => {
                        *part = null_days(part, any.map(|_| true), &is_day);
                    }
                    Place::Field(_) | Place::Window(_) => {}
                }
            }
            let filter = (apart.filter.iter_mut()).map(|item| &mut Arc::make_mut(item).expression);
            let qualify = apart.qualify.iter_mut();
            let qualify = qualify.map(|item| &mut Arc::make_mut(item).expression);
            for part in filter.chain(qualify) {
                *part = null_days(part, Some(true), &is_day);
            }
            let reads = &self.described[&item.symbol].reads;
            if item.set.is_some() || reads.iter().any(|read| of_sets.contains(read)) {
                of_sets.insert(item.symbol.clone());
            }
            if apart != **item {
                *item = Arc::new(apart);
            }
        }
    }

    fn describe(
        &self,
        relation: &Arc<RelationIR>,
        sources: &Sources,
        relations: &Relations,
        equated: Equated,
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
        let filtered = relation.clone();
        let relation = &grouped_distinct(relation);
        let relation = &self.reader(relation, &from(relation)).nullifs_coalesced();
        let table = |target: &Arc<SymbolId>| {
            let input = _relation_input_sql(target, sources, relations);
            input.map_or(String::new(), |(sql, _)| sql)
        };
        let plain = &without_pluses(relation);
        let mut written = match self
            .reader(plain, &from(plain))
            .names_apart(relation, &table)
        {
            Some(apart) => Arc::new(apart),
            None => relation.clone(),
        };
        if counts_by_index(&written) {
            let keys = written.group_keys.iter().map(without_plus);
            let keys = keys.filter(|key| is_field(key));
            let keys: Vec<_> = keys.map(coalesced).collect();
            Arc::make_mut(&mut written).group_keys.extend(keys);
        }
        let from = from(&written);
        let plain = &without_pluses(&written);
        let reader = self.reader(plain, &from);
        // An output reads its fields after every JOIN, a field of a FULL JOIN's derived table as
        // a column of that table, which is no constant to MySQL.
        let joins = written.joins.len();
        let constant = |field: &FieldRefIR| reader.column(field, joins).constant.is_some();
        let mergeable = merges(plain, &constant);
        let merges = mergeable && !self.kept.contains(&relation.symbol);
        let columns: HashMap<_, _> = (plain.projections.iter())
            .filter_map(|item| Some((item.name.clone()?, reader.output(&item.expression, merges))))
            .collect();
        let witness = (columns.values().any(|column| column.witnessed))
            .then(|| reader.witness().cloned())
            .flatten();
        let types = (plain.projections.iter())
            .filter_map(|item| Some((item.name.clone()?, self.type_of(plain, &item.expression)?)))
            .collect();
        let (mut kept, mut limited) = reader.apart();
        if let Some(earlier) = self.earlier(plain) {
            // The window's derived table reads the inputs before the asof JOIN.
            let (more, tested) = self.reader(&earlier, &from).apart();
            kept.extend(more);
            limited.extend(tested);
        }
        let (reads, compared) = (reader.reads(), reader.compared());
        let fixed = reader.fixed();
        let (sets, uncertain) = self.sets(&written, &reads, &mut limited);
        let (_, chained) = self.chains(&written, false, &|input| self.joins(input));
        let again = |read| {
            let cte = self.described.get(read);
            cte.is_some_and(|cte| cte.merges && cte.asof)
        };
        let asof =
            written.joins.iter().any(|join| join.latest.is_some()) || reads.iter().any(again);
        // The CTE of a QUALIFY ends in a LIMIT too.
        let read = if merges {
            Reading::Merged
        } else if written.limit.is_some()
            || written.qualify.is_some()
            || !written.grouping_sets.is_empty()
            || self.kept.contains(&relation.symbol)
            || limited.contains(&relation.symbol)
        {
            Reading::Stored
        } else {
            Reading::Pushed
        };
        let filled = |field: &FieldRefIR| reader.column(field, joins).filled;
        let latest = self.latest_rows(&written);
        let told = |relation: &SymbolId| self.told(relation);
        let valued = &self.declared.valued;
        let (relation, told) = keep(
            (true, true, None),
            &written,
            read,
            &told,
            &filled,
            &equated,
            valued,
        );
        Described {
            filtered,
            relation,
            merges,
            mergeable,
            columns,
            witness,
            types,
            told,
            kept,
            limited,
            reads,
            compared,
            fixed,
            sets,
            uncertain,
            joins: chained,
            latest,
            asof,
            equated,
        }
    }

    /// What `Described` says of the sets of `relation`. MySQL pushes a condition of a reader into each
    /// SELECT of a set, where it stands before the tests of the relations that MySQL merges there, and
    /// beside their outer JOINs and each `not any`, whose ON it keeps apart too. So a set over one of
    /// these or a value that can fail ends in a LIMIT, and one that a relation reads whose own
    /// conditions can fail (`limited`). No other relation has more than one SELECT (`filter_guards`,
    /// `mysql_pushed`).
    fn sets(
        &self,
        relation: &RelationIR,
        reads: &[Arc<SymbolId>],
        limited: &mut HashSet<Arc<SymbolId>>,
    ) -> (HashSet<Arc<SymbolId>>, bool) {
        let below = || reads.iter().filter_map(|read| self.described.get(read));
        let mut sets: HashSet<_> = below().flat_map(|cte| cte.sets.iter().cloned()).collect();
        let fails =
            |values: Vec<ExpressionIR>| source_order(values).any(|item| fails_itself(&item));
        let on = (relation.joins.iter()).filter_map(|join| join.condition.as_ref());
        let tests = (relation
            .filter
            .iter()
            .map(|item| &item.expression)
            .chain(on))
        .flat_map(|condition| joined_tests(condition, ConditionOf::Statement));
        let apart =
            |join: &Arc<JoinIR>| !join.null_extends.is_empty() || join.kind == JoinKindIR::Anti;
        let uncertain = relation.joins.iter().any(apart)
            || tests.into_iter().any(|(_, semijoin)| !semijoin)
            || fails(relation_expressions(relation))
            || below().any(|cte| cte.uncertain);
        if !sets.is_empty() {
            let on = relation
                .joins
                .iter()
                .filter_map(|join| join.condition.clone());
            let conditions = (relation.filter.iter().map(|item| item.expression.clone()))
                .chain(
                    relation
                        .result_predicate
                        .iter()
                        .map(|item| item.expression.clone()),
                )
                .chain(relation.qualify.iter().map(|item| item.expression.clone()))
                .chain(on);
            if fails(conditions.collect()) {
                limited.extend(sets.iter().cloned());
            }
        }
        if relation.set.is_some() {
            if uncertain {
                limited.insert(relation.symbol.clone());
            }
            sets.insert(relation.symbol.clone());
        }
        (sets, uncertain)
    }

    /// The rows before the asof JOIN of `relation` where its SQL has a derived table of them, as a
    /// relation that groups by its keys.
    fn earlier(&self, relation: &RelationIR) -> Option<RelationIR> {
        let position = (relation.joins.iter()).position(|join| join.latest.is_some())?;
        if self.latest_rows(relation) == LatestRows::InOn {
            return None;
        }
        // A relation that this refuses, its SQL refuses too.
        let (mut earlier, _) = earlier_rows(relation, position, false).ok()?;
        [earlier.group_keys, _] = asof_fields(relation);
        Some(earlier)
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
            witness: OnceCell::new(),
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
            origin: (cte.is_none()).then(|| (target.clone(), name.to_owned())),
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

    /// The form of the asof JOIN of `relation`. MySQL sorts the arrays and objects of a Json key as
    /// equals, and gives the column that holds both sides of a key one type, in which a value of a
    /// column of unknown type may be another one. So may one of two Decimals, which such a column
    /// surely holds up to 35 digits before the point: MySQL clamps it past 65 digits in all. A
    /// clamped value is no key of both sides, and `Window` leaves such a joined row out.
    pub fn latest_rows(&self, relation: &RelationIR) -> LatestRows {
        if let Some(described) = self.described.get(&relation.symbol) {
            return described.latest;
        }
        let [earlier, joined] = asof_fields(relation);
        let holds = |side: &[ExpressionIR], name| side.iter().any(|key| is_builtin(key, name));
        let any = |name| holds(&earlier, name) || holds(&joined, name);
        let wide = |key: &ExpressionIR| {
            let digits = key.value_type().digits.0;
            is_builtin(key, "Decimal") && digits.is_none_or(|held| held.precision - held.scale > 35)
        };
        let clamps = holds(&earlier, "Decimal")
            && holds(&joined, "Decimal")
            && earlier.iter().chain(&joined).any(wide);
        let form = self.latest.get(&relation.symbol).copied();
        let form = form.unwrap_or_default();
        let split = any("Json") || any("Any") || form == LatestRows::WholeWindow && clamps;
        if split && form != LatestRows::InOn {
            LatestRows::EachRow
        } else {
            form
        }
    }

    /// The CTEs of `statement` that MySQL must materialize as they are: those kept apart, and
    /// those that it must not push a condition into.
    pub fn limited(&self, statement: &[Arc<RelationIR>]) -> HashSet<Arc<SymbolId>> {
        // A condition of a reader below the totals of several grouping sets would change them.
        let sets = (statement.iter()).filter(|item| !item.grouping_sets.is_empty());
        (statement.iter())
            .flat_map(|item| &self.described[&item.symbol].limited)
            .chain(&self.kept)
            .chain(sets.map(|item| &item.symbol))
            .cloned()
            .collect()
    }

    /// The `Reader::witness` that the output `name` of `relation` needs.
    pub fn witness(&self, relation: &SymbolId, name: Option<&String>) -> Option<&Arc<FieldRefIR>> {
        let cte = self.described.get(relation)?;
        let name = name?;
        // `guard_tested` adds a copy to the columns described here.
        let copied = || cte.columns.get(cte.told.copied(name)?);
        let column = cte.columns.get(name).or_else(copied)?;
        cte.witness.as_ref().filter(|_| column.witnessed)
    }

    /// The CTEs that MySQL may merge into the NULL-extended side of an outer JOIN of one of
    /// `statement`, at once or through another such CTE.
    pub fn nullable(&self, statement: &[Arc<RelationIR>]) -> HashSet<Arc<SymbolId>> {
        self.extended(statement, |cte| cte.merges)
    }

    /// `Ctes::nullable` where MySQL merges the CTEs that `merges`.
    fn extended(
        &self,
        statement: &[Arc<RelationIR>],
        merges: impl Fn(&Described) -> bool,
    ) -> HashSet<Arc<SymbolId>> {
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
                let merges = self.described.get(target).is_some_and(&merges);
                if row && merges && (nullable || extended) {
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

    /// The position of the first JOIN of `relation` whose earlier inputs its SQL reads from a
    /// derived table of their own: a RIGHT or FULL JOIN or an asof JOIN.
    pub fn chain(&self, relation: &RelationIR) -> Option<usize> {
        let (chains, _) = self.chains(relation, false, &|input| self.joins(input));
        chains.first().map(|(position, _)| *position)
    }

    /// The position of each such JOIN and whether its derived table ends in a LIMIT, and not in a
    /// window beside the relation's WHERE. Then the JOINs of the relation after its last derived
    /// table, with its semijoins and antijoins where its tests are not compared (`tests`). The window of an asof JOIN holds the inputs before it in such a
    /// table. MySQL runs the earlier inputs of a RIGHT JOIN once per row of the joined one, and those
    /// of a FULL JOIN in the second part of its emulation, so where these JOINs are ones that it
    /// `misruns` they end in a LIMIT. `joins` gives those that an input brings.
    fn chains(
        &self,
        relation: &RelationIR,
        tests: bool,
        joins: &dyn Fn(&SymbolId) -> Joins,
    ) -> (Vec<(usize, bool)>, Joins) {
        let extends =
            |join: &Arc<JoinIR>| matches!(join.kind, JoinKindIR::Right | JoinKindIR::Full);
        let (mut found, mut count) = (Vec::new(), joins(&relation.source.target));
        for (position, join) in relation.joins.iter().enumerate() {
            let window = join.latest.is_some() && self.latest_rows(relation) != LatestRows::InOn;
            let rerun = extends(join) && misruns(count);
            if window || rerun {
                found.push((position, rerun));
                count = NO_JOINS;
            }
            if join.kind == JoinKindIR::Full {
                // The derived table of its emulation holds it.
                count = NO_JOINS;
                continue;
            }
            let bare = tests && !relation.joins[position..].iter().any(extends);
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
        if tests {
            let filter = relation.filter.as_ref().map(|item| &item.expression);
            count = both(
                count,
                condition_joins(filter, ConditionOf::Statement, joins),
            );
        }
        (found, count)
    }

    /// Whether a test compares each field of a declared key of the source that its relation's rows
    /// are from with a value of other rows, and MySQL finds the row of that table by an index: it
    /// compares a Text under a COLLATE, and a number as a Float or an unknown value beside one.
    fn by_key(&self, test: &ExistsIR) -> bool {
        let own = |item: &ExpressionIR| matches!(item, ExpressionIR::AnyFieldIR(field) if field.binding == test.binding);
        let indexed = |item: &ExpressionIR| {
            is_type(
                item.value_type(),
                &[
                    "Int",
                    "Decimal",
                    "Date",
                    "Timestamp",
                    "Instant",
                    "Bool",
                    "Bytes",
                ],
            )
        };
        let mut compared: HashSet<CteColumn> = HashSet::new();
        let mut pending = vec![&test.predicate];
        while let Some(item) = pending.pop() {
            match item {
                ExpressionIR::BinaryIR(node) if node.operator == "and" => {
                    pending.extend([&node.left, &node.right]);
                }
                // Beside an `Any` one side at most is a column (`mysql_pairs::keyless`).
                ExpressionIR::ComparisonIR(node)
                    if node.operator == "=="
                        && beside_any(&[&node.left, &node.right]).is_none() =>
                {
                    for (field, value) in [(&node.left, &node.right), (&node.right, &node.left)] {
                        if let ExpressionIR::AnyFieldIR(field) = field
                            && field.binding == test.binding
                            && indexed(&node.left)
                            && indexed(&node.right)
                            && !source_order(vec![value.clone()]).any(|item| own(&item))
                        {
                            compared.extend(match self.described.get(&test.target) {
                                // MySQL stores the rows of any other, without the index.
                                Some(cte) if cte.merges => {
                                    (cte.columns.get(&field.name)).and_then(|c| c.origin.clone())
                                }
                                Some(_) => None,
                                None => Some((test.target.clone(), field.name.clone())),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        self.hold_key(&compared)
    }

    /// Whether `fields` hold each field of a declared key of one source.
    fn hold_key(&self, fields: &HashSet<CteColumn>) -> bool {
        let held = |source, name: &String| fields.contains(&(Arc::clone(source), name.clone()));
        fields.iter().any(|(source, _)| {
            let keys = self.declared.unique.get(source).into_iter().flatten();
            keys.into_iter()
                .any(|key| key.iter().all(|name| held(source, name)))
        })
    }

    /// Whether the outputs of `relation`, which `statement` has written, hold such a key of the one
    /// source of its rows whose fields are never None, so that no two of them are equal.
    pub fn keyed_rows(&self, relation: &RelationIR) -> bool {
        let valued = |(source, name): &CteColumn| {
            let mut fields = self.declared.valued.get(source).into_iter().flatten();
            fields.any(|(field, _)| field == name)
        };
        self.described.get(&relation.symbol).is_some_and(|cte| {
            let origins = cte.columns.values().filter_map(|c| c.origin.clone());
            self.hold_key(&origins.filter(valued).collect())
        })
    }

    /// Whether each test in the SQL of a relation that MySQL merges, and each inside one, is
    /// `by_key`, so that it computes the relation's rows for one outer row by indexes alone.
    fn tested_by_keys(&self, relation: &SymbolId) -> bool {
        let mut below = self.described.get(relation);
        while let Some(cte) = below {
            let filter = cte.relation.filter.as_ref();
            let mut tests = filter.map_or(Vec::new(), |item| {
                joined_tests(&item.expression, ConditionOf::Statement)
            });
            if !cte.merges || !cte.relation.joins.is_empty() {
                return false;
            }
            while let Some((test, _)) = tests.pop() {
                if !self.by_key(test) {
                    return false;
                }
                tests.extend(joined_tests(&test.predicate, ConditionOf::Any));
            }
            below = self.described.get(&cte.relation.source.target);
        }
        true
    }

    /// The CTEs of `statement` whose JOINs MySQL `misruns` once merged, as an outer JOIN
    /// NULL-extends them or an `any` whose test reads the outer row, or a semi or anti JOIN, reads
    /// them. They are found in the order of their definitions, as the JOINs of one that ends in a
    /// LIMIT count no more in its readers. One that has the LIMIT for another reason is judged
    /// without it.
    fn rerun(&self, statement: &[Arc<RelationIR>]) -> HashSet<Arc<SymbolId>> {
        let nullable = self.nullable(statement);
        let unlimited = self.extended(statement, |cte| cte.mergeable);
        let limited = self.limited(statement);
        // Each relation that SQL reads which MySQL may run once per outer row, and the tests that
        // MySQL joins beside it there: all of them, and those of the query that reads it alone.
        // These are enough for the rows of a relation whose only JOINs are antijoins, but without
        // its LIMIT MySQL runs it for each row, which is slow but by an index:
        // b-earlysql/REPORT.md. `scanned` are those that one of these reads finds by no index,
        // itself or in a relation that MySQL merges them into.
        let mut read: HashMap<Arc<SymbolId>, [Joins; 2]> = HashMap::new();
        let mut scanned: HashSet<Arc<SymbolId>> = HashSet::new();
        let mut rerun = |target: &Arc<SymbolId>, tests: Vec<(&Arc<ExistsIR>, bool)>, keyed| {
            // The SQL of an antijoin, as its build input, runs apart from the rest.
            let mut inputs = vec![(target, NO_JOINS, tests, keyed)];
            while let Some((target, mut beside, mut pending, keyed)) = inputs.pop() {
                let mut targets = vec![(target, query_joins(&pending), keyed)];
                while let Some((test, semijoin)) = pending.pop() {
                    beside = both(beside, tested(semijoin));
                    let inside = joined_tests(&test.predicate, ConditionOf::Any);
                    let keyed = self.by_key(test);
                    if semijoin {
                        targets.push((&test.target, query_joins(&inside), keyed));
                        pending.extend(inside);
                    } else {
                        inputs.push((&test.target, BUILT, inside, keyed));
                    }
                }
                for (target, own, keyed) in targets {
                    let known = read.entry(target.clone()).or_default();
                    for (known, more) in known.iter_mut().zip([beside, own]) {
                        *known = std::array::from_fn(|kind| more[kind].max(known[kind]));
                    }
                    let mut merged = if keyed { Vec::new() } else { vec![target] };
                    while let Some(symbol) = merged.pop() {
                        if scanned.insert(symbol.clone())
                            && let Some(cte) = self.described.get(symbol).filter(|c| c.merges)
                        {
                            merged.push(&cte.relation.source.target);
                            let rows = (cte.relation.joins.iter())
                                .filter(|join| _exists_keyword(join.kind).is_none());
                            merged.extend(rows.map(|join| {
                                &cte.relation.inputs[join.target_input as usize].target
                            }));
                        }
                    }
                }
            }
        };
        for reader in statement {
            if is_extended(reader, 0, None) {
                rerun(&reader.source.target, Vec::new(), false);
            }
            for (position, join) in reader.joins.iter().enumerate() {
                let target = &reader.inputs[join.target_input as usize].target;
                if _exists_keyword(join.kind).is_none() {
                    if is_extended(reader, position + 1, Some(join.kind)) {
                        rerun(target, Vec::new(), false);
                    }
                } else if !rowless(join) {
                    let condition = join.condition.as_ref();
                    rerun(
                        target,
                        condition.map_or(Vec::new(), |item| joined_tests(item, ConditionOf::Rerun)),
                        false,
                    );
                }
            }
            for test in _exists_reads(reader) {
                if !test.captures.is_empty() {
                    rerun(
                        &test.target,
                        joined_tests(&test.predicate, ConditionOf::Any),
                        self.by_key(&test),
                    );
                }
            }
        }
        let mut counted: HashMap<&SymbolId, Joins> = HashMap::new();
        let mut found = HashSet::new();
        for item in statement {
            let symbol = &*item.symbol;
            if !(self.described.get(symbol)).is_some_and(|cte| cte.mergeable) {
                continue;
            }
            let limited = !self.merges(symbol) || limited.contains(symbol);
            let nullable = if limited { &unlimited } else { &nullable };
            let of = |input: &SymbolId| counted.get(input).copied().unwrap_or_default();
            let (_, joins) = self.chains(item, !nullable.contains(symbol), &of);
            // MySQL joins no test that holds an antijoin to the query around it, and one whose
            // `not any` it makes no antijoin of brings no JOIN there.
            let keyed = joins[1] == 0 && !scanned.contains(symbol) && self.tested_by_keys(symbol);
            let beside = (read.get(&item.symbol)).map(|beside| beside[usize::from(keyed)]);
            if joins != NO_JOINS && beside.is_some_and(|beside| misruns(both(joins, beside))) {
                found.insert(item.symbol.clone());
            } else if !limited {
                counted.insert(symbol, joins);
            }
        }
        found
    }

    /// The relations of two tables or more that MySQL must store, since an `Any` ties their tables to each
    /// other or to a reader, and MySQL would merge them into one that has other tables. By such a test it
    /// finds the rows of one side at most (`ties`), and it knows no cost of its hash. So it can pair the
    /// rows of tables that no test ties, and it hashes no table where it reads two for each row outside:
    /// behind an outer JOIN, and in an antijoin or an `any` that it runs again. The rows that it stores it
    /// computes once, and hashes. It computes them all, and may run each test for other rows than before,
    /// so none is stored in a statement that holds a value or a test which can fail
    /// (`Certain::every_row`).
    fn unfound(
        &self,
        statement: &[Arc<RelationIR>],
        relations: &Relations,
    ) -> HashSet<Arc<SymbolId>> {
        let certain = LazyCell::new(|| {
            let last = (statement.last()).map(|last| relations.get(&last.symbol).unwrap_or(last));
            // `date_trunc` has no week before 0001-01-01, and MySQL can refuse a pattern or give up on one.
            let certain = Certain::new(relations, |value| match value {
                ExpressionIR::CallIR(call) if matches!(&*call.callee, "date_trunc" | "matches") => {
                    false
                }
                _ => is_literal(value) || !fails_itself(value),
            });
            last.is_some_and(|last| certain.every_row(last))
        });
        let mut found = HashSet::new();
        let mut entries: HashMap<&SymbolId, Vec<Entry>> = HashMap::new();
        for item in statement.iter().rev() {
            let mut around = entries.remove(&*item.symbol).unwrap_or_default();
            if around.iter().any(|entry| leaves(item, entry)) && *certain {
                found.insert(item.symbol.clone());
                around.clear();
            }
            let joined = item.joins.iter().enumerate().map(|(at, join)| {
                let input = join.target_input as usize;
                (at + 1, input, &item.inputs[input].target, Some(join.kind))
            });
            for (position, input, target, kind) in
                std::iter::once((0, 0, &item.source.target, None)).chain(joined)
            {
                if !self.merges(target) {
                    continue;
                }
                let own = |side: &ExpressionIR| match side {
                    ExpressionIR::FieldRefIR(field) => input_ordinal(field).unwrap_or(0) == input,
                    _ => false,
                };
                let mut entry = Entry {
                    outside: is_extended(item, position, kind),
                    ..Entry::default()
                };
                for join in &item.joins {
                    // MySQL reads the rows before a LEFT JOIN first.
                    let reads =
                        join.target_input as usize == input || join.kind != JoinKindIR::Left;
                    if let Some(condition) = join.condition.as_ref().filter(|_| reads) {
                        entry.add(condition, &own, &|tie, at| tie.finds[at]);
                    }
                }
                for outer in &around {
                    entry.outside |= outer.outside;
                    entry.lost |= outer.lost;
                    let outputs = outer.names.iter().filter_map(|name| output(item, name));
                    let names = outputs.filter(|output| own(output)).filter_map(column);
                    entry.names.extend(names.map(|(_, name)| name.to_owned()));
                }
                entries.entry(target).or_default().push(entry);
            }
            for test in _exists_reads(item) {
                let Some(cte) = self.described.get(&test.target).filter(|cte| cte.merges) else {
                    continue;
                };
                let again = runs_again(&cte.relation.name);
                let own = |side: &ExpressionIR| matches!(side, ExpressionIR::AnyFieldIR(field) if field.binding == test.binding);
                let mut entry = Entry {
                    outside: again,
                    ..Entry::default()
                };
                // It compares two Floats there as sums (`zeros_apart`).
                entry.add(&test.predicate, &own, &|tie, at| {
                    tie.beside != Some(mysql_pairs::Operand::Double) && (again || tie.finds[at])
                });
                entries.entry(&cte.relation.symbol).or_default().push(entry);
            }
        }
        found
    }

    /// Write the Floats that an equality compares as sums with 0.0 where MySQL may look one of
    /// them up in a temporary table: over the rows of a relation that MySQL stores, and in an
    /// `any` that compares two columns, or a column of the row outside with a constant. MySQL 8.4
    /// keeps -0.0 apart from 0.0 in some of those tables, and the sum is 0.0 for both. The rows of
    /// source tables, joined or not, keep the bare columns and so their indexes; those of a VALUES
    /// body are stored.
    // server fault: two-zeros-in-a-lookup
    fn zeros_apart(&self, statement: &mut [Arc<RelationIR>], sources: &Sources) {
        let limited = self.limited(statement);
        let mut stored: HashSet<_> = (sources.iter())
            .filter(|(_, source)| matches!(&*source.connector.name, FILE_VALUES | FILE_SET))
            .map(|(symbol, _)| symbol.clone())
            .collect();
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
                // The derived table of a chain ends in a LIMIT, so MySQL stores it.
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
    /// wrong groups or top rows, or read a range of it, which fails with error 1112 or loses
    /// the connection.
    // server fault: hash-key-read-as-an-index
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
            let plain = &without_pluses(item);
            let reader = self.reader(plain, "");
            let is_hashed = |key: &ExpressionIR| {
                let column = match without_plus(key) {
                    ExpressionIR::FieldRefIR(key) => reader.column(key, item.joins.len()),
                    ExpressionIR::AnyFieldIR(key) => self.column(&key.relation, &key.name, ""),
                    _ => return false,
                };
                column.cte.is_some_and(|column| hashed.contains(&column))
            };
            let grouped = !item.group_keys.is_empty();
            let top = !grouped && item.limit.is_some() && item.qualify.is_none();
            let order = plain.order_by.iter().filter(|_| top);
            let keys: Vec<_> = (plain.group_keys.iter())
                .chain(order.map(|key| &key.expression))
                .collect();
            // MySQL reads them by the hash key when it drops every other key, as one that is a
            // constant or equals a hashed column, and for groups also every other table, or
            // needs only the first groups in the order of the keys.
            let fixed = self.described[&item.symbol].fixed;
            let first = item.limit.is_some()
                && (plain.order_by.iter()).all(|key| is_field(&key.expression));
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
                if !item.grouping_sets.is_empty() {
                    // One more key would be in no set: this one stands in place of its own, which the
                    // outputs have with its unary plus.
                    replace_key(&mut apart, position, &item.group_keys[position], &key);
                } else if top {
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
    /// the rows, also the greatest time of each key before an asof JOIN (`reached`). The conditions that
    /// count are those of the relation and of the relations below it that MySQL merges, down to the
    /// table.
    fn extremes_apart(&self, statement: &mut [Arc<RelationIR>]) {
        let mut merged: HashMap<Arc<SymbolId>, Rows> = HashMap::new();
        for item in statement {
            let source = &item.source.target;
            let below = merged.get(source);
            if below.is_none() && self.described.contains_key(source) {
                continue;
            }
            let mut rows = below.cloned().unwrap_or_default();
            if let Some((reached, time)) = self.reached(item)
                && reached.joins.is_empty()
            {
                rows.filter(&reached);
                if rows.apart(&reached).is_some() {
                    *item = Arc::new(time_apart(item, &time));
                }
                continue;
            }
            if !item.joins.is_empty() {
                continue;
            }
            rows.filter(item);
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

    /// Write a MIN or MAX without GROUP BY so that MySQL reads the rows where it can look up another
    /// value than the one that a condition names (`mysql_extremes`). The conditions that count are
    /// those of the relation, of its JOINs, and of the relations below it that MySQL merges.
    // server fault: extreme-by-another-collation
    fn lookups_apart(&self, statement: &mut [Arc<RelationIR>]) {
        for at in 0..statement.len() {
            let (below, item) = statement.split_at_mut(at);
            let item = &mut item[0];
            // Beside a text MySQL can only find a later time here, which leaves out fewer joined rows.
            if let Some((reached, time)) = self.reached(item)
                && reached.group_keys.is_empty()
                && rounds_key(&self.merged_into(&reached, below))
            {
                *item = Arc::new(time_apart(item, &time));
            }
            let has_total = || sets_alone(item).iter().any(|set| set.group_keys.is_empty());
            if self.merges(&item.symbol) || !item.group_keys.is_empty() && !has_total() {
                continue;
            }
            let apart = over_coalesce(item, &|function, value| {
                matches!(function, "min" | "max")
                    && matches!(without_plus(value), ExpressionIR::FieldRefIR(_))
            });
            if apart != **item
                && (rounds_key(&self.merged_into(item, below)) || self.finds_texts(item, below))
            {
                *item = Arc::new(apart);
            }
        }
    }

    /// The relation that gives the greatest time of each key before the asof JOIN of `relation`, and the
    /// column of that time. With `LatestRows::Window` the SQL leaves out the joined rows after it, all of
    /// them where MySQL loses the group.
    fn reached(&self, relation: &RelationIR) -> Option<(RelationIR, ExpressionIR)> {
        let mut reached = self.earlier(relation)?;
        if self.latest_rows(relation) != LatestRows::Window {
            return None;
        }
        let (keys, time) = earlier_sides(relation.joins.get(reached.joins.len())?)?;
        reached.group_keys = keys;
        reached.projections = vec![Arc::new(ProjectionIR {
            name: None,
            expression: ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
                span: time.span().clone(),
                value_type: time.value_type().clone(),
                function: "max".to_owned(),
                arguments: vec![time.clone()],
                order_by: Vec::new(),
                or_zero: false,
            })),
            type_ref: None,
            span: time.span().clone(),
        })];
        Some((reached, time))
    }

    /// Whether MySQL can look a MIN or MAX of `relation` up by an equality of a text in a column of a table.
    /// The tests that count are those of the relation and of the relations of `below` that MySQL merges
    /// into it. Those of an outer JOIN and of the side that it may leave out count only where a test that
    /// counts reads that side, other than as `x is None`. If that test fails without the row, MySQL makes
    /// an inner JOIN of it, and if not, it looks nothing up.
    fn finds_texts(&self, relation: &RelationIR, below: &[Arc<RelationIR>]) -> bool {
        // The relations whose tests count, and the outputs of relations that such a test reads.
        let mut counted = HashSet::from([relation.symbol.clone()]);
        let mut read = HashSet::new();
        for item in self.merged_into(relation, below) {
            if !counted.contains(&item.symbol) {
                continue;
            }
            let of_table = |column: &ExpressionIR, text: &ExpressionIR| {
                is_literal(text)
                    && matches!(column, ExpressionIR::FieldRefIR(field)
                        if !self.described.contains_key(input_of(field, item)))
            };
            let outputs = item.projections.iter().filter(|output| {
                let name = output.name.clone();
                name.is_some_and(|name| read.contains(&(item.symbol.clone(), name)))
            });
            let outputs: Vec<_> = outputs.map(|output| &output.expression).collect();
            let mut fields = _field_refs(&outputs);
            let mut tests: Vec<_> = (item.filter.iter())
                .map(|filter| &filter.expression)
                .collect();
            let joins = (item.joins.iter()).filter(|join| _exists_keyword(join.kind).is_none());
            // Those whose ON does not count so far.
            let mut others: Vec<_> = joins.collect();
            loop {
                if (tests.iter()).any(|test| finds_text(test, true, true, &of_table)) {
                    return true;
                }
                let mut parts: Vec<_> = tests.drain(..).flat_map(conjuncts).collect();
                parts.retain(|part| !matches!(part, ExpressionIR::IsNullIR(test) if !test.negated));
                fields.extend(_field_refs(&parts));
                let is_read =
                    |input: &i64| fields.iter().any(|field| _input_of(field) == Some(*input));
                let (inner, rest): (Vec<_>, _) = others.iter().copied().partition(|join| {
                    // A RIGHT JOIN may leave out what the JOINs before it give.
                    let mut later = others.iter().filter(|other| !Arc::ptr_eq(other, join));
                    let missed = &join.null_extends;
                    (missed.is_empty() || missed.iter().any(is_read))
                        && !later.any(|other| other.null_extends.contains(&join.target_input))
                });
                others = rest;
                if inner.is_empty() {
                    break;
                }
                tests.extend(inner.into_iter().filter_map(|join| join.condition.as_ref()));
            }
            let names = fields.iter();
            read.extend(names.map(|field| (input_of(field, item).clone(), field.name.clone())));
            let missed = |input| (others.iter()).any(|join| join.null_extends.contains(&input));
            let joined = item.inputs.iter().filter(|input| !missed(input.ordinal));
            counted.extend(joined.map(|input| input.target.clone()));
            if !missed(0) {
                counted.insert(item.source.target.clone());
            }
        }
        false
    }

    /// `relation` and those of `below` that MySQL can read in one SELECT with it, by FROM and JOINs.
    fn merged_into<'a>(
        &self,
        relation: &'a RelationIR,
        below: &'a [Arc<RelationIR>],
    ) -> Vec<&'a RelationIR> {
        let inputs = |relation: &'a RelationIR| {
            let joined = relation.inputs.iter().map(|input| &input.target);
            std::iter::once(&relation.source.target).chain(joined)
        };
        let mut read: HashSet<_> = inputs(relation).collect();
        let mut merged = vec![relation];
        for item in below.iter().rev() {
            if read.contains(&item.symbol) && (self.merges(&item.symbol) || may_merge(item)) {
                read.extend(inputs(item));
                merged.push(item);
            }
        }
        merged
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
        let ordered = statement.iter().any(ordered);
        hold_order(ordered);
        if !ordered {
            return;
        }
        for item in statement {
            // Its clauses read its own outputs by name alone.
            let name = item.name.clone();
            with_reader(&name, || {
                let mut apart = (**item).clone();
                let type_of = |part: &ExpressionIR| self.type_of(item, part);
                let tests = |part: &ExpressionIR, kept| zero_tests(part, &type_of, kept);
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
    /// Whether one of them finds the rows by a text (`finds_text`).
    texts: bool,
}

impl Rows {
    /// Adds the conditions of `relation`, which reads these rows.
    fn filter(&mut self, relation: &RelationIR) {
        let Some(filter) = &relation.filter else {
            return;
        };
        let texts = finds_text(&filter.expression, true, false, &|column, text| {
            matches!(self.read(column), Computed::Column(_))
                && self.read(text) == Computed::Constant
        });
        self.texts |= texts;
        self.tests.push(Arc::new(self.test(&filter.expression)));
    }

    fn read(&self, value: &ExpressionIR) -> Computed<String> {
        match value {
            ExpressionIR::UnaryIR(node) if node.operator == "+" => self.read(&node.operand),
            ExpressionIR::FieldRefIR(field) => match &self.columns {
                None => Computed::Column(field.name.clone()),
                Some(columns) => (columns.get(&field.name).cloned()).unwrap_or(Computed::Value),
            },
            ExpressionIR::ExistsIR(_) | ExpressionIR::AnyFieldIR(_) => Computed::Value,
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
        if let Some((comparison, operands)) = compared(condition) {
            let test = Test::comparison(
                comparison,
                self.reads(operands.iter().copied()),
                |column, at| held(comparison, operands[column], operands[at]),
            );
            let not_in = matches!(condition, ExpressionIR::MembershipIR(node) if node.negated);
            return if not_in { !test } else { test };
        }
        match condition {
            ExpressionIR::UnaryIR(node) if node.operator == "not" => !self.test(&node.operand),
            ExpressionIR::BinaryIR(node) if node.operator == "and" => {
                Test::All(vec![self.test(&node.left), self.test(&node.right)])
            }
            ExpressionIR::BinaryIR(node) if node.operator == "or" => {
                Test::Any(vec![self.test(&node.left), self.test(&node.right)])
            }
            ExpressionIR::IsNullIR(node) => {
                let null = Test::null(self.read(&node.value));
                if node.negated { !null } else { null }
            }
            _ => Test::value(self.read(condition)),
        }
    }

    /// `relation` where MySQL may take from the wrong keys of an index what it reads: a MIN, MAX or
    /// COUNT(DISTINCT) reads the COALESCE of its column, and a DISTINCT is the GROUP BY of its
    /// columns (`mysql_relations` counts the rows of each group in its HAVING). It takes nothing so under
    /// `WITH ROLLUP`.
    fn apart(&self, relation: &RelationIR) -> Option<RelationIR> {
        let texts = self.texts && relation.grouping_sets.is_empty();
        let apart = (self.misread(relation, texts)).or_else(|| {
            let is_misread = |set: &RelationIR| self.misread(set, self.texts).is_some();
            let sets = sets_alone(relation);
            sets.iter().any(is_misread).then(|| relation.clone())
        })?;
        let is_column = |value: &ExpressionIR| matches!(self.read(value), Computed::Column(_));
        Some(over_coalesce(&apart, &|_, value| is_column(value)))
    }

    /// `relation`, with the keys of its DISTINCT, where MySQL may take its groups from the wrong keys of an
    /// index. An equality of a text counts where `texts` says so.
    fn misread(&self, relation: &RelationIR, texts: bool) -> Option<RelationIR> {
        let column = |value: &ExpressionIR| match self.read(value) {
            Computed::Column(column) => Some(column),
            _ => None,
        };
        let (mut aggregates, mut counted, mut extremes) = (false, false, Vec::new());
        let mut as_texts = false;
        for item in source_order(relation_expressions(relation)) {
            let ExpressionIR::AggregateCallIR(call) = item else {
                continue;
            };
            match call.function.as_str() {
                "min" | "max" => extremes.extend(call.arguments.first().and_then(column)),
                "count_distinct" | "count_distinct_tuple" => counted = true,
                // It reads no row.
                "grouping" | "grouping_id" => continue,
                // MySQL reads the rows for any other aggregate.
                _ => return None,
            }
            let mut arguments = call.arguments.iter();
            as_texts |= arguments.any(|value| is_text(value) || is_enum(value));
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
        let keys = keys?;
        // Neither does the COLLATE of a text, or the sum of a Float key.
        let texts = texts
            && !as_texts
            && !(apart.group_keys.iter()).any(|key| has_canonical_key(key) || is_enum(key));
        let tests = self.tests.iter().map(|test| &**test);
        (texts || misread(tests, &keys, &extremes)).then_some(apart)
    }
}

/// `relation` with `time`, the one before its first asof JOIN, as a COALESCE there.
fn time_apart(relation: &RelationIR, time: &ExpressionIR) -> RelationIR {
    let mut apart = relation.clone();
    if let Some(join) = (apart.joins.iter_mut()).find(|join| join.latest.is_some()) {
        let join = Arc::make_mut(join);
        join.condition = join.condition.take().map(|on| {
            on.rewrite(&mut |item| match item {
                ExpressionIR::ComparisonIR(key) if key.operator == "==" => Some(item.clone()),
                item => (item == time).then(|| coalesce(vec![time.clone()])),
            })
        });
    }
    apart
}

/// `relation` where each aggregate whose name and argument pass `test` reads the COALESCE of it. A
/// flag names keys as the GROUP BY has them.
fn over_coalesce(relation: &RelationIR, test: &dyn Fn(&str, &ExpressionIR) -> bool) -> RelationIR {
    let mut read = |item: &ExpressionIR| match item {
        ExpressionIR::AggregateCallIR(call) => {
            let mut call = (**call).clone();
            if !is_flag(&call)
                && let Some(first) = call.arguments.first_mut()
                && test(&call.function, first)
            {
                *first = coalesce(vec![first.clone()]);
            }
            Some(ExpressionIR::AggregateCallIR(Arc::new(call)))
        }
        _ => None,
    };
    let mut apart = relation.clone();
    for place in places(&mut apart) {
        match place {
            Place::Expression(part) => *part = part.rewrite(&mut read),
            Place::Window(part) => *part = rewrite_local_spec(part, &mut read),
            Place::Condition(..) | Place::Field(_) => {}
        }
    }
    apart
}

/// A comparison of which MySQL can make ranges, and its operands.
fn compared(condition: &ExpressionIR) -> Option<(Comparison, Vec<&ExpressionIR>)> {
    Some(match condition {
        ExpressionIR::ComparisonIR(node) => (Comparison::Pair, vec![&node.left, &node.right]),
        ExpressionIR::CallIR(call) if call.callee == "same_value" => {
            (Comparison::Same, call.arguments.iter().collect())
        }
        ExpressionIR::MembershipIR(node) => {
            let operands = std::iter::once(&node.value).chain(&node.options);
            (Comparison::Among, operands.collect())
        }
        ExpressionIR::BetweenIR(node) => (
            Comparison::Between,
            vec![&node.value, &node.lower, &node.upper],
        ),
        _ => return None,
    })
}

/// Whether a condition that `compared` takes is an equality where it holds, or where it does not. A
/// list is one with each of its values, a range with two bounds that are one.
fn equates(condition: &ExpressionIR) -> Option<bool> {
    match condition {
        ExpressionIR::ComparisonIR(node) => match &*node.operator {
            "==" => Some(true),
            "!=" => Some(false),
            _ => None,
        },
        ExpressionIR::BetweenIR(node) => {
            (placeless(&node.lower) == placeless(&node.upper)).then_some(true)
        }
        _ => Some(true),
    }
}

/// Whether MySQL can find the rows where `condition` `holds`, or fails, by an equality of a text in a
/// column, by a list only where its text stands `alone`. An equality counts under OR too: MySQL leaves
/// out a side that it knows without a row, as the null test of a column that is NOT NULL, or an `any`
/// that reads no column of the row. `finds` takes the column and what stands beside it.
fn finds_text(
    condition: &ExpressionIR,
    holds: bool,
    alone: bool,
    finds: &dyn Fn(&ExpressionIR, &ExpressionIR) -> bool,
) -> bool {
    match condition {
        ExpressionIR::UnaryIR(node) if node.operator == "not" => {
            finds_text(&node.operand, !holds, alone, finds)
        }
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
            let found = |part: &ExpressionIR| finds_text(part, holds, alone, finds);
            found(&node.left) || found(&node.right)
        }
        _ => {
            let Some((_, operands)) = compared(condition) else {
                return false;
            };
            let [one, other, more @ ..] = &operands[..] else {
                return false;
            };
            let not_in = matches!(condition, ExpressionIR::MembershipIR(node) if node.negated);
            equates(condition) == Some(holds != not_in)
                && are_alike(&operands)
                && (!alone || more.iter().all(|more| placeless(more) == placeless(other)))
                && [(one, other), (other, one)]
                    .iter()
                    .any(|(column, text)| finds(without_plus(column), text))
        }
    }
}

/// Whether a condition of `relations`, which MySQL reads in one SELECT, compares a column with a
/// value that MySQL knows before it looks a MIN or MAX up, and for which it looks up another one.
fn rounds_key(relations: &[&RelationIR]) -> bool {
    let conditions = |relation: &RelationIR| {
        let filter = (relation.filter.iter()).map(|filter| filter.expression.clone());
        let on = (relation.joins.iter()).filter_map(|join| join.condition.clone());
        source_order(filter.chain(on).collect())
    };
    let parts: Vec<_> = (relations.iter())
        .flat_map(|relation| conditions(relation).map(move |part| (*relation, part)))
        .collect();
    let compared: Vec<_> = (parts.iter())
        .filter_map(|(relation, part)| Some((*relation, part, compared(part)?)))
        .collect();
    let mut known = Known::new();
    loop {
        let before = known.len();
        for relation in relations.iter().rev() {
            for output in &relation.projections {
                let (value, Some(name)) = (&output.expression, &output.name) else {
                    continue;
                };
                equate(&mut known, (&relation.symbol, name), relation, value);
            }
        }
        for (relation, part, (_, operands)) in &compared {
            let [one, other, more @ ..] = &operands[..] else {
                continue;
            };
            // `=`, and what MySQL makes of a list or a range of one value.
            let equal = match part {
                ExpressionIR::ComparisonIR(node) => matches!(&*node.operator, "==" | "!="),
                ExpressionIR::MembershipIR(_) | ExpressionIR::BetweenIR(_) => {
                    more.iter().all(|more| placeless(more) == placeless(other))
                }
                _ => false,
            };
            for (column, value) in [(one, other), (other, one)] {
                if equal && let Some(name) = column_of(column, relation) {
                    equate(&mut known, name, relation, value);
                }
            }
        }
        if known.len() == before {
            break;
        }
    }
    (compared.iter()).any(|(relation, _, (comparison, operands))| {
        let is_column = |value: &&ExpressionIR| column_of(value, relation).is_some();
        any_other(operands, is_column, |column, other| {
            Fixed::of(other, relation, &known)
                .is_some_and(|fixed| fixed.rounds(*comparison, column.value_type()))
        })
    })
}

/// A column, by the relation or source that has it.
type Owned<'a> = (&'a Arc<SymbolId>, &'a str);

/// The columns that MySQL knows as constants.
type Known<'a> = HashMap<Owned<'a>, Fixed>;

fn column_of<'a>(value: &'a ExpressionIR, reader: &'a RelationIR) -> Option<Owned<'a>> {
    match without_plus(value) {
        ExpressionIR::FieldRefIR(field) => Some((input_of(field, reader), &field.name)),
        _ => None,
    }
}

/// Has MySQL know the column `name` as `value`, which `reader` reads, or the other way round.
fn equate<'a>(
    known: &mut Known<'a>,
    name: Owned<'a>,
    reader: &'a RelationIR,
    value: &'a ExpressionIR,
) {
    if let Some(fixed) = Fixed::of(value, reader, known) {
        known.entry(name).or_insert(fixed);
    } else if let (Some(fixed), Some(column)) =
        (known.get(&name).copied(), column_of(value, reader))
    {
        known.insert(column, fixed);
    }
}

/// A value that MySQL knows before it reads a row: by the columns, of any type that the source may
/// give them, in whose index it looks for another value.
// server fault: extreme-by-a-rounded-key, char-key-without-its-end
#[derive(Clone, Copy, Default)]
struct Fixed {
    /// An INT, and one in a BETWEEN alone: MySQL works a number beside an INT out itself, but for
    /// a computed one, and one that the SQL writes in a CAST.
    int: bool,
    bound: bool,
    /// A FLOAT.
    float: bool,
    /// A DATE, or a DATETIME without fractions of a second.
    time: bool,
    /// A CHAR, which drops the spaces at the end of a text.
    text: bool,
}

impl Fixed {
    /// `value` as `reader` reads it, None where it takes a row. MySQL works out an `any` that reads
    /// no row of the relation first.
    fn of(value: &ExpressionIR, reader: &RelationIR, known: &Known) -> Option<Self> {
        match value {
            ExpressionIR::FieldRefIR(field) => {
                return known.get(&(input_of(field, reader), &*field.name)).copied();
            }
            ExpressionIR::AnyFieldIR(_) => return None,
            ExpressionIR::ExistsIR(any) => {
                return any.captures.is_empty().then(Self::default);
            }
            _ => {}
        }
        let mut time = false;
        for part in value.nested_expressions() {
            time |= Self::of(part, reader, known)?.time;
        }
        let is = |types: &[&str]| is_type(value.value_type(), types);
        // MySQL folds a single sign into a literal, but computes -(-3.5).
        let number = number_literal(value).filter(|_| {
            !is_near_zero(value)
                && !matches!(value, ExpressionIR::UnaryIR(sign)
                    if matches!(sign.operand, ExpressionIR::UnaryIR(_)))
        });
        let mut fixed = Self {
            int: number.is_none() && is(&["Decimal", "Float"]),
            bound: number.is_some_and(
                |number| !matches!(number, StaticValue::Decimal(number) if is_whole(number)),
            ),
            float: rounds_single(value).unwrap_or_else(|| is(&["Int", "Decimal", "Float"])),
            time,
            text: false,
        };
        match value {
            ExpressionIR::LiteralIR(literal) => match &literal.value {
                StaticValue::Str(text) => {
                    fixed.time = text.contains(':') && text.contains('.');
                    fixed.text = text.ends_with(' ');
                }
                StaticValue::DateTime(at) => fixed.time = at.microsecond > 0,
                _ => {}
            },
            ExpressionIR::CallIR(call) => match &*call.callee {
                "now" | "milliseconds" | "microseconds" => fixed.time = true,
                // The start of a second at most, and a day.
                "date_trunc" | "date_of" => fixed.time = false,
                _ => {}
            },
            _ => {}
        }
        Some(fixed)
    }

    /// Whether MySQL looks for another value than this in an index of a column of type `column`.
    fn rounds(self, comparison: Comparison, column: &TypeRefIR) -> bool {
        let of = |types: &[&str]| is_type(column, types);
        (self.int || self.bound && comparison == Comparison::Between)
            && (of(&["Any"]) || may_be_integer_column(column))
            || self.float && of(&["Float", "Any"])
            || self.time && of(&["Date", "Timestamp", "Instant", "Any"])
            || self.text && of(&["Text", "Any"])
    }
}

/// How each MySQL type that a source may give `column` holds the constant beside it: an Int can
/// be UNSIGNED, a Float a FLOAT, a Text a CHAR(1), and a Timestamp or an Instant a TIMESTAMP, which
/// begins in 1970 and ends in 2038.
fn held(comparison: Comparison, column: &ExpressionIR, constant: &ExpressionIR) -> Held {
    let of = |types: &[&str]| is_type(column.value_type(), types);
    let time = |year: Option<i32>| {
        !of(&["Timestamp", "Instant", "Any"])
            || year.is_some_and(|year| (1971..2038).contains(&year))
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
    let cut = of(&["Float", "Any"]) && rounds_single(constant) == Some(true)
        || of(&["Text", "Any"]) && is_longer_text(constant);
    // The SQL writes a Float literal as a DOUBLE, which a Float has.
    let double = matches!(number_literal(constant), Some(StaticValue::Float(_))) && of(&["Float"]);
    match (every_type, (double || holds(column, constant)) && !cut) {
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

/// Whether a FLOAT has another value for a literal number.
fn rounds_single(number: &ExpressionIR) -> Option<bool> {
    let value = match number {
        ExpressionIR::UnaryIR(node) if matches!(&*node.operator, "+" | "-") => {
            return rounds_single(&node.operand);
        }
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Int(value) => *value as f64,
            StaticValue::Float(value) => *value,
            StaticValue::Decimal(value) => value.to_f64(),
            _ => return None,
        },
        _ => return None,
    };
    Some(f64::from(value as f32) != value)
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
    /// Its `witness`, once asked for.
    witness: OnceCell<Option<Arc<FieldRefIR>>>,
}

/// A key of a relation, whether of its ORDER BY, and whether its SQL first asks if it is NULL.
struct Key {
    key: ExpressionIR,
    order: bool,
    null: bool,
}

/// The table that stores a column which MySQL reads through a merged relation, by its alias there.
struct Below {
    alias: String,
    /// Whether it is a source. That may be a view, which MySQL merges too, so that the table is one
    /// below the view, of whatever alias.
    source: bool,
}

impl Below {
    /// Whether MySQL may know the table by `alias`.
    fn is(&self, alias: &str) -> bool {
        self.source || self.alias == alias
    }
}

impl Reader<'_> {
    /// What the relation reads by its input at this position.
    pub(super) fn input(&self, position: usize) -> &SymbolId {
        let input = self.relation.inputs.get(position);
        input.map_or(&self.relation.source.target, |input| &input.target)
    }

    /// The column that `field` reads where the first `joins` JOINs may have left its row out.
    pub fn column(&self, field: &FieldRefIR, joins: usize) -> Column {
        let relation = self.relation;
        let input = input_ordinal(field);
        let (target, alias) = match input.and_then(|input| relation.inputs.get(input)) {
            Some(item) => (&item.target, item.binding.as_str()),
            None => (&relation.source.target, self.from),
        };
        let mut column = self.ctes.column(target, &field.name, alias);
        // The relation that computes it asks.
        column.witnessed = false;
        // The rows of a JOIN are those of two tables.
        column.origin.take_if(|_| !relation.joins.is_empty());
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
            // MySQL stores the derived table that `Ctes::chains` finds.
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
        is_null(expression, Nulls::Operand, &|field| {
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
        let mut shapes = Vec::new();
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
            shapes.push(read.shape);
            Some(Arc::new(FieldRefIR {
                name: read.merged.unwrap_or_default().to_string(),
                qualifier: Vec::new(),
                ..(**field).clone()
            }))
        });
        let sql = aside(&shape);
        column.merged = sql.as_ref().filter(|_| known).map(digest);
        column.shape = shape_of(output, shapes);
        if constant {
            // The SQL of a literal can be a call (`apart_text_literal`, a CAST to DECIMAL).
            let plain = |sql: &str| match output {
                ExpressionIR::ExistsIR(_) => true,
                ExpressionIR::LiteralIR(_) => !["CAST ", "JSON_VALUE "]
                    .iter()
                    .any(|call| sql.starts_with(call)),
                _ => false,
            };
            if let ExpressionIR::LiteralIR(literal) = output {
                column.literal = Some(literal.clone());
            }
            column.constant = sql.map(|sql| (digest(&sql), plain(&sql)));
        }
        let null = |field: &FieldRefIR| !self.column(field, 0).filled;
        let temporal = |value: &TypeRefIR| is_type(value, &["Date", "Timestamp", "Instant"]);
        if temporal(output.value_type()) {
            let surely = |field: &FieldRefIR| {
                let stored = self.column(field, 0).table.is_some();
                null(field) && (stored || temporal(&field.value_type))
            };
            let filled = !is_null(output, Nulls::Untested, &surely);
            // A constant stays one: MySQL reads it, and what is made of it, by rules of their own.
            column.witnessed = filled && column.constant.is_none() && self.witness().is_some();
            column.filled = filled && !column.witnessed;
        } else {
            column.filled = !is_null(output, Nulls::Any, &null);
        }
        // The CASE of a witness hides from MySQL what is NULL below.
        if nulls.len() <= JOINS && !column.witnessed {
            nulls.retain(|table, _| self.rejects(output, *table, joins));
            column.nulls = nulls;
        }
        column
    }

    /// A column of the outputs that is never None in a row of the relation, and that MySQL stores: it
    /// is NULL where an outer JOIN leaves the row out.
    fn witness(&self) -> Option<&Arc<FieldRefIR>> {
        self.witness.get_or_init(|| self.told_by()).as_ref()
    }

    /// `Reader::witness`, found.
    fn told_by(&self) -> Option<Arc<FieldRefIR>> {
        // The types with an `==` that MySQL writes as one, the shortest first.
        let types = [
            "Int",
            "Bool",
            "Date",
            "Timestamp",
            "Instant",
            "Decimal",
            "Text",
        ];
        let outputs = self.relation.projections.iter();
        let outputs: Vec<_> = outputs.map(|item| &item.expression).collect();
        let asked = |field: &Arc<FieldRefIR>| {
            let place = types
                .iter()
                .position(|name| is_type(&field.value_type, &[name]))?;
            (field.value_type.nullability == NullabilityIR::NonNull
                && self.column(field, 0).table.is_some())
            .then_some(place)
        };
        let fields = _field_refs(&outputs).into_iter().rev();
        (fields.filter_map(|field| Some((asked(&field)?, field))))
            .min_by_key(|(place, _)| *place)
            .map(|(_, field)| field)
    }

    /// The relation with each `nullif` of numbers read through COALESCE, as
    /// `render_mysql_expression` writes one of a constant, where MySQL computes its first value
    /// once after it merges the CTEs below. A FULL JOIN's derived table needs none and may get
    /// it, which is the same value.
    // server fault: nullif-of-a-computed-constant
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
        (computed && is_type(&call.value_type, &["Int", "Float", "Decimal"])).then(|| {
            coalesce(vec![item.map_expression_fields(|part| {
                part.rewrite(&mut |part| self.nullif_coalesced(part))
            })])
        })
    }

    /// `written`, the relation with its unary pluses, with its keys written so that MySQL takes no
    /// output for one, or None when they are. MySQL looks a GROUP BY, ORDER BY or window key up among the outputs first. It
    /// knows an output that reads a merged CTE by the output's name and by the alias of the
    /// table below: it takes `t.x` for `l.y AS x` where the CTE of `l` reads a table `t`, and a
    /// bare `x` for `y AS x`. It refuses a bare key that is the name of two outputs but for
    /// their case. It knows a computed output by its SQL below the merged CTEs, where each column
    /// has the name of the last output that shows it: it takes `x + 1`, or the `x IS NULL` that
    /// places None, for the `y + 1` of a CTE beside a `y AS x`.
    // server fault: key-taken-for-an-output
    fn names_apart(
        &self,
        written: &RelationIR,
        table: &dyn Fn(&Arc<SymbolId>) -> String,
    ) -> Option<RelationIR> {
        let relation = self.relation;
        // The outputs that are fields by name, each with the table below a merged CTE.
        let mut outputs: HashMap<String, Vec<(&FieldRefIR, Option<Below>)>> = HashMap::new();
        for item in &relation.projections {
            if let (Some(name), ExpressionIR::FieldRefIR(field)) = (&item.name, &item.expression) {
                let same = outputs.entry(casefold(name)).or_default();
                same.push((field, self.below(field)));
            }
        }
        let mut qualified: HashSet<Arc<FieldId>> = HashSet::new();
        let mut renamed: BTreeMap<String, String> = BTreeMap::new();
        let keys = self.keys();
        // The computed outputs by `Column::shape`, which only a computed key asks.
        let mut computed: HashMap<u64, Vec<&ExpressionIR>> = HashMap::new();
        let asked = keys.iter().any(|item| item.null || !is_field(&item.key));
        for item in relation.projections.iter().filter(|_| asked) {
            if let Some(shape) = self.output(&item.expression, true).shape {
                computed.entry(shape).or_default().push(&item.expression);
            }
        }
        for Key { key, order, null } in keys {
            if matches!(&key, ExpressionIR::FieldRefIR(output) if output.field.is_none()) {
                continue;
            }
            let test = null.then(|| is_null_test(&key));
            for form in test.iter().chain((!is_field(&key)).then_some(&key)) {
                let same = shape_of(form, vec![None; _field_refs(&[form]).len()]);
                let same = same.and_then(|shape| computed.get(&shape));
                if (same.into_iter().flatten()).any(|output| self.may_take(form, output)) {
                    for field in _field_refs(&[form]) {
                        qualified.extend(field.field.clone());
                        let alias = field.qualifier.first().unwrap_or(&relation.source.name);
                        renamed.insert(alias.clone(), String::new());
                    }
                }
            }
            let ExpressionIR::FieldRefIR(key) = &key else {
                continue;
            };
            let Some(same) = outputs.get(&casefold(&key.name)) else {
                continue;
            };
            let mut others = same.iter().filter(|(field, _)| field.field != key.field);
            let alias = key.qualifier.first().unwrap_or(&relation.source.name);
            let bare = key.qualifier.is_empty();
            let written = casefold(if bare && order { self.from } else { alias });
            let clash = (others.clone()).any(|(_, table)| table.iter().any(|it| it.is(&written)));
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
        let tables = (outputs.into_values().flatten()).filter_map(|(_, table)| Some(table?.alias));
        let mut used: BTreeSet<String> = (_join_aliases(relation).iter())
            .chain([&relation.source.name])
            .map(|alias| casefold(alias))
            .chain(tables)
            .collect();
        let names = match renamed.is_empty() {
            true => Vec::new(),
            false => self.names(table),
        };
        for alias in renamed.values_mut() {
            let candidates = (1..).map(|number| own_input(number, names.iter().cloned()));
            *alias = generated(candidates, &mut used);
        }
        let alias = |name: &String| renamed.get(name).unwrap_or(name).clone();
        let mut apart = map_fields(written, &mut |field| {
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

    /// What tells the relation from those of another statement, which can call another table by the
    /// name of a `table` below: the names below, those of the outputs and those that it reads.
    fn names(&self, table: &dyn Fn(&Arc<SymbolId>) -> String) -> Vec<String> {
        let (mut below, mut seen) = (BTreeSet::new(), HashSet::new());
        let mut pending = _read_targets(self.relation);
        while let Some(target) = pending.pop() {
            if seen.insert(target.clone()) {
                below.insert(table(&target));
                let cte = self.ctes.described.get(&target);
                pending.extend(cte.iter().flat_map(|cte| cte.reads.iter().cloned()));
            }
        }
        let outputs = self.relation.projections.iter();
        let outputs = outputs.filter_map(|item| item.name.clone());
        let read = relation_expressions(self.relation);
        let read = _field_refs(&read.iter().collect::<Vec<_>>());
        let read = read.iter().map(|field| {
            let of = field.qualifier.iter().chain([&field.name]);
            of.cloned().collect::<Vec<_>>().join(".")
        });
        let name = std::iter::once(self.relation.name.clone());
        below
            .into_iter()
            .chain(name)
            .chain(outputs)
            .chain(read)
            .collect()
    }

    /// Whether MySQL may take a computed key for an output of the same `Column::shape`: another
    /// value, whose columns come from tables that it may know by the aliases of the key's.
    fn may_take(&self, key: &ExpressionIR, output: &ExpressionIR) -> bool {
        let others = _field_refs(&[output]);
        placeless(&parsed(output)) != placeless(&parsed(key))
            && (is_field(output)
                || _field_refs(&[key])
                    .iter()
                    .zip(&others)
                    .all(|(field, other)| {
                        let alias = field.qualifier.first().map(|alias| casefold(alias));
                        self.below(other)
                            .is_some_and(|table| alias.is_none_or(|alias| table.is(&alias)))
                    }))
    }

    /// Whether MySQL can take the computed `key` for `other`, one of the same text: it knows a column that
    /// a merged CTE gives by its name there and by the alias of the table below, and `other` can read a
    /// column of that name from a table of that alias. No table below has an alias of `own_input`.
    pub fn is_taken_for(&self, key: &ExpressionIR, other: &ExpressionIR) -> bool {
        let text = |key: &ExpressionIR| {
            aside(&key.rewrite_field_refs(&mut |field| {
                Some(Arc::new(FieldRefIR {
                    name: casefold(&field.name),
                    qualifier: Vec::new(),
                    ..(**field).clone()
                }))
            }))
        };
        let (fields, others) = (_field_refs(&[key]), _field_refs(&[other]));
        let is_taken = |(field, other): (&Arc<FieldRefIR>, &Arc<FieldRefIR>)| {
            let alias = other.qualifier.first();
            let alias = alias.filter(|alias| !alias.starts_with(OWN_INPUT));
            let below = self.below(field).zip(alias.map(|alias| casefold(alias)));
            field.field == other.field
                || input_of(field, self.relation) != input_of(other, self.relation)
                    && below.is_some_and(|(table, alias)| table.is(&alias))
        };
        fields.iter().zip(&others).all(is_taken)
            && text(key).is_some_and(|key| text(other) == Some(key))
    }

    /// The table below a merged CTE, or that of a source, that stores the column of `field`.
    fn below(&self, field: &FieldRefIR) -> Option<Below> {
        let cte = self.ctes.described.get(input_of(field, self.relation));
        let column = self.column(field, self.relation.joins.len());
        let table = column.table.filter(|_| cte.is_none_or(|cte| cte.merges))?;
        Some(Below {
            source: column.cte.is_none() && !table.is_empty(),
            alias: casefold(&table),
        })
    }

    /// The keys of GROUP BY and of each window, and those of ORDER BY unless a QUALIFY sorts
    /// outside its derived table.
    fn keys(&self) -> Vec<Key> {
        let relation = self.relation;
        let ordered = |key: &ExpressionIR, direction, nulls_first, order| {
            let place = key_order(NullOrderDialect::MySql, key, direction, nulls_first);
            Key {
                key: key.clone(),
                order,
                null: place.test_direction().is_some(),
            }
        };
        let grouped = |key: &ExpressionIR| Key {
            key: key.clone(),
            order: false,
            null: false,
        };
        let mut found: Vec<_> = relation.group_keys.iter().map(grouped).collect();
        if relation.qualify.is_none() {
            found.extend(
                (relation.order_by.iter())
                    .map(|item| ordered(&item.expression, item.direction, item.nulls_first, true)),
            );
        }
        let windows = (relation.projections.iter().map(|item| &item.expression))
            .chain(relation.qualify.iter().map(|item| &item.expression));
        for item in source_order(windows.cloned().collect()) {
            let spec = match &item {
                ExpressionIR::WindowCallIR(call) => call.spec.clone(),
                // The SQL of an extreme can have its value for a last key.
                ExpressionIR::AggregateWindowCallIR(call) => {
                    sorted_extreme(call).map_or_else(|| call.spec.clone(), |call| call.spec)
                }
                _ => continue,
            };
            found.extend(spec.partition_by.iter().map(grouped));
            found
                .extend((spec.order_by.iter()).map(|item| {
                    ordered(&item.expression, item.direction, item.nulls_first, false)
                }));
        }
        found
    }

    /// Whether the derived table of its QUALIFY ends in a LIMIT, since MySQL may push the predicate
    /// into that (`Column::limited`).
    pub(super) fn limits_qualify(&self) -> bool {
        let outputs = &self.relation.projections;
        let mut qualify = self.relation.qualify.iter();
        qualify.any(|item| {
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
            .filter(|key| is_mysql_double(key));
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
            if at.clause == Clause::Condition
                && !at.any
                && let Some((_, operands)) = compared(item)
                && let [left, right] = operands[..]
            {
                self.comparison_apart([left, right], at.joins, kept);
            }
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

    /// MySQL folds a comparison of one expression with itself after merging the CTEs, even
    /// where an outer JOIN can leave out a literal on just one side. Compare the two spellings
    /// after the merge and the JOINs that can leave out each literal, in expression order.
    // server fault: two-constants-as-one-key
    fn comparison_apart(
        &self,
        sides: [&ExpressionIR; 2],
        joins: usize,
        kept: &mut HashSet<Arc<SymbolId>>,
    ) {
        // A plain comparison to a literal still sees the NULL of a missing row.
        // Each field already goes through the checks for its own use below.
        if sides
            .iter()
            .any(|side| matches!(side, ExpressionIR::LiteralIR(_)))
        {
            return;
        }
        let mut keep = None;
        let [(left, first), (right, second)] = sides.map(|side| {
            let mut missing = Vec::new();
            let merged = side.rewrite(&mut |part| {
                match part {
                    ExpressionIR::LiteralIR(_) => missing.push(BTreeSet::new()),
                    ExpressionIR::FieldRefIR(field) => {
                        let column = self.column(field, joins);
                        let literal = column.literal?;
                        if !column.lost.is_empty() {
                            keep = Some(input_of(field, self.relation).clone());
                        }
                        missing.push(column.lost);
                        return Some(ExpressionIR::LiteralIR(literal));
                    }
                    _ => {}
                }
                None
            });
            (merged, missing)
        });
        if let Some(input) = keep
            && first != second
            && let Some(sql) = aside(&left)
            && aside(&right).as_ref() == Some(&sql)
        {
            kept.insert(input);
        }
    }

    /// Keep apart two of `keys` that MySQL takes for one, as they are one expression after its
    /// merges, the same constant or a column computed alike, but may differ where an outer JOIN
    /// leaves out a row: not two columns of one input that only this relation's JOINs leave out.
    // server fault: two-constants-as-one-key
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
    // server fault: group-key-unknown-in-having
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
    /// reads the inputs through it twice, and an asof JOIN reads its earlier ones as often as its
    /// form does, with the `any` reads of their JOINs.
    pub(super) fn reads(&self) -> Vec<Arc<SymbolId>> {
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
        found.extend((_exists_reads(relation).iter()).map(|test| test.target.clone()));
        found.extend(set_reads(relation).cloned());
        for _ in 1..self.ctes.latest_rows(relation).reads() {
            found.extend(earlier_reads(relation));
        }
        found.retain(|target| self.ctes.described.contains_key(target));
        found
    }

    fn is_constant(&self, expression: &ExpressionIR) -> bool {
        self.output(expression, true).constant.is_some()
    }

    /// Whether a key of a `WITH ROLLUP` has to hide the column `field`, once MySQL has merged the relations
    /// below: a constant that is the `whole` key. And, where a HAVING reads the key (`tested`), a value behind
    /// an outer JOIN that MySQL computes while it plans, from constants or the one row that it reads of a table.
    pub fn hides(&self, field: &FieldRefIR, whole: bool, tested: bool) -> bool {
        let relation = self.relation;
        let column = self.column(field, relation.joins.len());
        let outer = || {
            (relation.joins.iter()).any(|join| is_outer(join.kind))
                || (0..relation.inputs.len().max(1))
                    .any(|input| self.ctes.joins(self.input(input))[0] > 0)
        };
        match column.constant {
            Some((_, plain)) => whole || tested && !plain && outer(),
            None => tested && column.table.is_none() && self.fixed() && outer(),
        }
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
                // MySQL may push the condition down, through any number of CTEs and into each
                // operand of a set.
                let mut ctes = Vec::from_iter(column.cte);
                while let Some(column) = ctes.pop() {
                    // A set can read a relation by many ways.
                    if found.contains(&column) {
                        continue;
                    }
                    if let Some(below) = self.ctes.described.get(&column.0) {
                        let set = set_reads(&below.relation);
                        ctes.extend(set.map(|operand| (operand.clone(), column.1.clone())));
                        ctes.extend((below.columns.get(&column.1)).and_then(|own| own.cte.clone()));
                    }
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
// server fault: constant-of-a-missing-row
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
        // 343, 13; a guard can put the `Date` or `Timestamp` of a condition into an IF.
        Read::NullTest => !(temporal && at.clause == Clause::Condition),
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

/// Keep `cte`, whose lost `column` a relation reads `at`, or for a date or a time the CTEs
/// that lose it, where `reads_right` does not admit the read.
fn check_column(
    column: Column,
    cte: &Arc<SymbolId>,
    value_type: &TypeRefIR,
    at: Use,
    kept: &mut HashSet<Arc<SymbolId>>,
) {
    let temporal = is_type(value_type, &["Date", "Timestamp", "Instant"]);
    if column.is_lost() && !reads_right(&column, at, temporal) {
        if temporal {
            kept.extend(column.lost_by);
        } else {
            kept.insert(cte.clone());
        }
    }
}

/// A digest of the SQL of an expression with its fields unqualified, case-folded.
fn unqualified(expression: &ExpressionIR) -> Option<u64> {
    let bare = expression.rewrite_field_refs(&mut |field| {
        Some(Arc::new(FieldRefIR {
            qualifier: Vec::new(),
            ..(**field).clone()
        }))
    });
    aside(&bare).map(|sql| digest(&casefold(&sql)))
}

/// `Column::shape` of an expression, but for a field, from those of its fields in their order.
fn shape_of(expression: &ExpressionIR, fields: Vec<Option<u64>>) -> Option<u64> {
    let mut fields = fields.into_iter();
    let shape = expression.rewrite_field_refs(&mut |field| {
        Some(Arc::new(FieldRefIR {
            name: (fields.next().flatten()).map_or("x".to_owned(), |shape| shape.to_string()),
            qualifier: Vec::new(),
            ..(**field).clone()
        }))
    });
    aside(&shape).map(|sql| digest(&sql))
}

/// `key IS NULL`.
fn is_null_test(key: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::IsNullIR(Arc::new(IsNullIR {
        span: key.span().clone(),
        value_type: key.value_type().clone(),
        value: key.clone(),
        negated: false,
    }))
}

/// The SQL of an expression as MySQL compares it with another one (`parsed`, `compared_sql`), which no
/// statement holds and the output limit does not count.
pub(crate) fn aside(expression: &ExpressionIR) -> Option<String> {
    let expression = parsed(expression);
    let sql = statement(0, usize::MAX, || render_mysql_expression(&expression)).ok()?;
    Some(compared_sql(&sql))
}

fn is_field(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::FieldRefIR(_))
}

/// What makes a value NULL.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Nulls {
    Any,
    /// An operand that no choice (`is_choice`) holds.
    Operand,
    /// Anything but a computed test. Without its row MySQL finds a comparison of NOT NULL columns
    /// TRUE or FALSE, `i <> 9` and `i <= 9` TRUE, and reads `b AND p` as two of them.
    // server fault: compared-time-without-its-row
    Untested,
}

/// Whether the MySQL SQL of `expression` is NULL, by one of `nulls`, where the fields that `null`
/// finds are NULL.
pub fn is_null(
    expression: &ExpressionIR,
    nulls: Nulls,
    null: &dyn Fn(&FieldRefIR) -> bool,
) -> bool {
    let is = |item: &ExpressionIR| is_null(item, nulls, null);
    let bool = || !is_field(expression) && is_type(expression.value_type(), &["Bool"]);
    match expression {
        _ if nulls == Nulls::Operand && is_choice(expression) => false,
        _ if nulls == Nulls::Untested && bool() => false,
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

/// native: a DISTINCT with a Float or a Text has its outputs as GROUP BY keys too, and its SQL is
/// that GROUP BY, which compares each by its `canonical_key`.
fn grouped_distinct(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    let outputs = || relation.projections.iter().map(|item| &item.expression);
    // The keys of a set are its own (`sets::mysql_operands`).
    if relation.distinct.is_none() || relation.set.is_some() || !outputs().any(has_canonical_key) {
        return relation.clone();
    }
    let mut grouped = (**relation).clone();
    grouped.group_keys = outputs().cloned().collect();
    Arc::new(grouped)
}

/// An expression without its places in the source and with each field by its identity alone. Two
/// spellings of one key have the same.
pub(super) fn placeless(expression: &ExpressionIR) -> ExpressionIR {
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
pub fn merges(relation: &RelationIR, constant: &dyn Fn(&FieldRefIR) -> bool) -> bool {
    let apart = |output: &ExpressionIR| {
        let has = |wanted: &dyn Fn(&ExpressionIR) -> bool| {
            source_order(vec![output.clone()]).any(|item| wanted(&item))
        };
        let row = |item: &ExpressionIR| matches!(item, ExpressionIR::FieldRefIR(field) if !constant(field));
        has(&is_window)
            || has(&|item| matches!(item, ExpressionIR::AggregateCallIR(_)))
            || has(&|item| matches!(item, ExpressionIR::ExistsIR(_))) && has(&row)
    };
    !is_operand(&relation.symbol)
        && relation.set.is_none()
        && relation.distinct.is_none()
        && relation.limit.is_none()
        && relation.qualify.is_none()
        && relation.group_keys.is_empty()
        && !relation
            .projections
            .iter()
            .any(|item| apart(&item.expression))
}

/// Whether MySQL merges a relation that `merges` takes for a stored one, where the database declares the
/// columns of its null tests NOT NULL, as only the server knows. MySQL takes such a test for a constant, and
/// nothing else of the row stands beside an `any` there.
fn may_merge(relation: &RelationIR) -> bool {
    let late = late_outputs(&relation.symbol);
    let is_late = |output: &Arc<ProjectionIR>| {
        output.name.as_ref().is_some_and(|name| late.contains(name))
            || !reads_relation(&output.expression)
    };
    !late.is_empty()
        && merges(relation, &|_| true)
        && !merges(relation, &|_| false)
        && relation.projections.iter().all(is_late)
}

/// `statement` with `x <=> NULL` for each `x IS NULL` in the outputs of the relations that it reads, where
/// MySQL `may_merge` one of these, so that it stores that one in any case. A statement without a JOIN,
/// groups, a `count_distinct` or a value that can fail has the same rows either way, once
/// `Ctes::lookups_apart` has seen to its MIN and MAX, and is faster over the merged one.
fn null_tests_of_rows(statement: &[&Arc<RelationIR>]) -> Vec<Arc<RelationIR>> {
    let mut written: Vec<_> = statement.iter().copied().cloned().collect();
    let read = statement.len().saturating_sub(1);
    let tells = |item: &Arc<RelationIR>| {
        !item.joins.is_empty()
            || !item.group_keys.is_empty()
            || !item.grouping_sets.is_empty()
            || (relation_expressions(item).into_iter()).any(|value| {
                source_order(vec![value.clone()]).any(|part| {
                    fails_itself(&part)
                        || matches!(&part, ExpressionIR::AggregateCallIR(call) if call.function.starts_with("count_distinct"))
                })
            })
    };
    if statement[..read].iter().any(|item| may_merge(item)) && written.iter().any(tells) {
        for item in (written[..read].iter_mut()).filter(|item| merges(item, &|_| true)) {
            for output in &mut Arc::make_mut(item).projections {
                let output = Arc::make_mut(output);
                output.expression = nulls_apart(&output.expression);
            }
        }
    }
    written
}

/// Writes `x <=> NULL` for each `x IS NULL` that gives one of the `flagged_keys` of a relation, in the
/// relations below it that MySQL can merge.
// server fault: rollup-by-a-null-test-without-its-column, tested-key-known-under-rollup
fn null_tests_of_keys(statement: &mut [Arc<RelationIR>]) {
    for at in 0..statement.len() {
        let reader = &statement[at];
        let mut read: Vec<_> = (flagged_keys(reader).iter())
            .flat_map(|(_, key)| columns_of(key, reader))
            .collect();
        let mut seen = HashSet::new();
        while let Some((owner, name)) = read.pop() {
            let mut below = statement[..at].iter_mut();
            let found = below.find(|item| item.symbol == owner);
            let Some(item) = found.filter(|item| merges(item, &|_| true)) else {
                continue;
            };
            let mut outputs = item.projections.iter();
            let output = outputs.position(|output| output.name.as_ref() == Some(&name));
            let Some(output) = output.filter(|_| seen.insert((owner, name))) else {
                continue;
            };
            let value = item.projections[output].expression.clone();
            read.extend(columns_of(&value, item));
            let apart = nulls_apart(&value);
            if apart != value {
                let outputs = &mut Arc::make_mut(item).projections;
                Arc::make_mut(&mut outputs[output]).expression = apart;
            }
        }
    }
}

/// The columns that `value` of `reader` reads, each by the relation or source that has it.
fn columns_of(value: &ExpressionIR, reader: &RelationIR) -> Vec<(Arc<SymbolId>, String)> {
    let fields = _field_refs(&[value]);
    (fields.iter())
        .map(|field| (input_of(field, reader).clone(), field.name.clone()))
        .collect()
}

/// `value` with `x <=> NULL` for each `x IS NULL` that MySQL finds in it.
pub(super) fn nulls_apart(value: &ExpressionIR) -> ExpressionIR {
    value.rewrite(&mut |part| null_tests_apart(part, false, &|_| true))
}

/// The relations of a statement, `relation` and what it reads, whose SELECT MySQL runs over one
/// relation, once it has merged each CTE that it can into its readers. A subquery counts as a
/// JOIN. MySQL stores the rows of a FULL JOIN, and what follows the last one is the SELECT of its
/// relation. `dependencies`: each after the ones it reads.
pub fn alone(relation: &Arc<RelationIR>, dependencies: &[Arc<RelationIR>]) -> HashSet<String> {
    let statement = || dependencies.iter().chain([relation]);
    let described: HashMap<_, _> = statement().map(|item| (&item.symbol, item)).collect();
    let merged = |symbol: &Arc<SymbolId>| {
        described
            .get(symbol)
            .filter(|item| merges(item, &|_| false))
    };
    let (mut joined, mut pending) = (HashSet::new(), Vec::new());
    for item in statement() {
        let reads = _read_targets(item);
        let full = (item.joins.iter()).rposition(|join| join.kind == JoinKindIR::Full);
        let rest = RelationIR {
            joins: item.joins[full.map_or(0, |full| full + 1)..].to_vec(),
            ..(**item).clone()
        };
        let beside = !rest.joins.is_empty()
            || !_exists_reads(&rest).is_empty()
            || full.is_none()
                && (reads.iter().filter_map(merged)).any(|read| joined.contains(&read.name));
        if beside {
            joined.insert(item.name.clone());
        }
        if beside || full.is_some() {
            pending.extend(reads);
        }
    }
    while let Some(symbol) = pending.pop() {
        if let Some(item) = merged(&symbol)
            && joined.insert(item.name.clone())
        {
            pending.extend(_read_targets(item));
        }
    }
    let alone = statement().map(|item| item.name.clone());
    alone.filter(|name| !joined.contains(name)).collect()
}

/// The relations of a statement, each after the ones it reads, whose rows MySQL finds again for each row
/// of another one: it merges their CTEs into an `any` that it makes no semijoin of (`joins::reruns`), or
/// into such a relation. It merges none that it has `stored`.
fn run_again(
    statement: &[&Arc<RelationIR>],
    stored: &dyn Fn(&RelationIR) -> bool,
) -> HashSet<String> {
    let mut again: HashSet<String> = HashSet::new();
    for item in statement.iter().rev() {
        let reads = if again.contains(&item.name) {
            _read_targets(item)
        } else {
            let tests = _exists_reads(item);
            if tests.is_empty() {
                continue;
            }
            let mut pending: Vec<_> = (item.joins.iter().filter(|join| !is_outer(join.kind)))
                .filter_map(|join| join.condition.as_ref())
                .chain(item.filter.iter().map(|filter| &filter.expression))
                .chain(item.qualify.iter().map(|filter| &filter.expression))
                .flat_map(|condition| joined_tests(condition, ConditionOf::Statement))
                .collect();
            let mut joined = HashSet::new();
            while let Some((test, semijoin)) = pending.pop() {
                if semijoin && !reruns(test, semijoin) {
                    joined.insert(Arc::as_ptr(test));
                    pending.extend(joined_tests(&test.predicate, ConditionOf::Any));
                }
            }
            (tests
                .iter()
                .filter(|test| !joined.contains(&Arc::as_ptr(test))))
            .map(|test| test.target.clone())
            .collect()
        };
        let merged = |item: &&&Arc<RelationIR>| reads.contains(&item.symbol) && !stored(item);
        again.extend(
            statement
                .iter()
                .filter(merged)
                .map(|item| item.name.clone()),
        );
    }
    again
}

/// How a reader finds the rows of a relation: the outputs by whose index MySQL finds them, and whether a
/// test of an `Any` compares another one.
#[derive(Default)]
struct Entry {
    names: HashSet<String>,
    lost: bool,
    /// Whether MySQL reads them for each row outside.
    outside: bool,
}

impl Entry {
    /// Adds the ties of a condition that compare an `own` column, whose rows the SQL `finds` by the side
    /// at that place or not.
    fn add(
        &mut self,
        condition: &ExpressionIR,
        own: &dyn Fn(&ExpressionIR) -> bool,
        finds: &dyn Fn(&Tie, usize) -> bool,
    ) {
        for tie in ties(condition) {
            for (at, side) in tie.sides.into_iter().enumerate() {
                let ties = own(side) && !own(tie.sides[1 - at]);
                match column(side).filter(|_| ties) {
                    Some((_, name)) if finds(&tie, at) => {
                        self.names.insert(name.to_owned());
                    }
                    Some(_) => self.lost |= tie.beside.is_some(),
                    None => {}
                }
            }
        }
    }
}

/// An equality that every row of a condition meets.
struct Tie<'a> {
    sides: [&'a ExpressionIR; 2],
    /// What it compares an `Any` with (`beside_any`).
    beside: Option<mysql_pairs::Operand>,
    /// Of each side, whether MySQL can find its rows by an index for a value of the other.
    finds: [bool; 2],
}

fn ties(condition: &ExpressionIR) -> impl Iterator<Item = Tie<'_>> {
    conjuncts(condition).into_iter().filter_map(|item| {
        let sides = match item {
            ExpressionIR::ComparisonIR(node) if node.operator == "==" => [&node.left, &node.right],
            ExpressionIR::CallIR(call) if call.callee == "same_value" => {
                [&call.arguments[0], &call.arguments[1]]
            }
            ExpressionIR::MembershipIR(node) if !node.negated && node.options.len() == 1 => {
                [&node.value, &node.options[0]]
            }
            ExpressionIR::BetweenIR(node) if equals_bound(node) => [&node.value, &node.lower],
            _ => return None,
        };
        let beside = beside_any(&sides);
        // As `mysql_pairs::keyless` writes them.
        let finds = sides.map(|side| {
            column(side).is_some()
                && match beside {
                    None => true,
                    Some(mysql_pairs::Operand::Any) => false,
                    Some(mysql_pairs::Operand::Text | mysql_pairs::Operand::Double) => {
                        !is_builtin(side, "Any")
                    }
                    Some(_) => is_builtin(side, "Any"),
                }
        });
        Some(Tie {
            sides,
            beside,
            finds,
        })
    })
}

/// The expression of the output `name` of a relation.
fn output<'a>(relation: &'a RelationIR, name: &str) -> Option<&'a ExpressionIR> {
    let mut outputs = relation.projections.iter();
    outputs
        .find(|output| output.name.as_deref() == Some(name))
        .map(|output| &output.expression)
}

/// Whether MySQL, which finds rows of a relation as `entry` says, then finds those of another table of
/// it by no index, though a test of an `Any` ties that one, or finds those of the first one so.
fn leaves(relation: &RelationIR, entry: &Entry) -> bool {
    if relation.joins.is_empty() {
        return false;
    }
    let inputs = |side: &ExpressionIR| -> Vec<usize> {
        let fields = _field_refs(&[side]);
        fields
            .iter()
            .filter_map(|field| input_ordinal(field))
            .collect()
    };
    let outputs = entry.names.iter().filter_map(|name| output(relation, name));
    let mut reached: HashSet<usize> = (outputs.filter(|item| column(item).is_some()))
        .flat_map(&inputs)
        .collect();
    let ties: Vec<_> = (relation
        .joins
        .iter()
        .filter_map(|join| join.condition.as_ref()))
    .flat_map(ties)
    .collect();
    let by_any = || ties.iter().filter(|tie| tie.beside.is_some());
    if reached.is_empty() {
        return entry.lost && (entry.outside || by_any().next().is_some());
    }
    let mut known = 0;
    while known < reached.len() {
        known = reached.len();
        for tie in &ties {
            for at in [0, 1] {
                let other = inputs(tie.sides[1 - at]);
                if tie.finds[at]
                    && !other.is_empty()
                    && other.iter().all(|input| reached.contains(input))
                {
                    reached.extend(inputs(tie.sides[at]));
                }
            }
        }
    }
    by_any()
        .flat_map(|tie| tie.sides)
        .flat_map(inputs)
        .any(|input| !reached.contains(&input))
}

/// Whether MySQL 8.4 may count distinct values by an index beside a window, where each count is
/// then 0: the relation has no JOIN, and its only aggregates are such counts.
// server fault: distinct-count-beside-a-window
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

/// The relations that the rows before the asof JOIN of a relation read, once for each read: the
/// inputs, and the `any` tests of their JOINs. One of the WHERE stays behind the window.
fn earlier_reads(relation: &RelationIR) -> Vec<Arc<SymbolId>> {
    let Some(position) = (relation.joins.iter()).position(|join| join.latest.is_some()) else {
        return Vec::new();
    };
    let tests = relation.joins[..position].iter();
    let tests = tests.filter_map(|join| join.condition.clone()).collect();
    let tested = source_order(tests).filter_map(|item| match item {
        ExpressionIR::ExistsIR(test) => Some(test.target.clone()),
        _ => None,
    });
    let inputs = relation.inputs[..=position].iter();
    inputs
        .map(|input| input.target.clone())
        .chain(tested)
        .collect()
}

/// The fields of the earlier inputs in the `on` of an asof JOIN, and those of the joined one.
fn asof_fields(relation: &RelationIR) -> [Vec<ExpressionIR>; 2] {
    let (mut earlier, mut joined) = (Vec::new(), Vec::new());
    for join in relation.joins.iter().filter(|join| join.latest.is_some()) {
        for field in _field_refs(&Vec::from_iter(&join.condition)) {
            let side = if _input_of(&field) == Some(join.target_input) {
                &mut joined
            } else {
                &mut earlier
            };
            side.push(ExpressionIR::FieldRefIR(field));
        }
    }
    [earlier, joined]
}

/// `COALESCE(x, x)`, which is `x` but to MySQL no column of an index.
pub(crate) fn coalesced(value: &ExpressionIR) -> ExpressionIR {
    coalesce(vec![value.clone(), value.clone()])
}

/// The COALESCE of one or more values of one type.
pub(crate) fn coalesce(arguments: Vec<ExpressionIR>) -> ExpressionIR {
    let like = arguments[0].clone();
    called("coalesce", arguments, &like)
}

/// The call of a function that has the type and the place of `like`.
pub fn called(callee: &str, arguments: Vec<ExpressionIR>, like: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::CallIR(Arc::new(CallIR {
        span: like.span().clone(),
        value_type: like.value_type().clone(),
        callee_symbol: Some(Arc::new(SymbolId {
            namespace: SymbolNamespace::Callable,
            name: callee.to_owned(),
        })),
        callee: callee.to_owned(),
        arguments,
    }))
}

/// Whether a CASE or COALESCE of its author gives a value. MySQL finds a value with a guard NULL
/// without the row where its parts are, and joins as an inner JOIN by a test that drops such rows:
/// a CASE around the guard would hide that (b-oldrows/d/nplan.py).
fn is_chosen(value: &ExpressionIR) -> bool {
    match value {
        ExpressionIR::ConditionalIR(node) => !is_guard(node) || is_chosen(&node.when_true),
        ExpressionIR::CallIR(call) => matches!(&*call.callee, "coalesce" | "min" | "max"),
        _ => false,
    }
}

/// `output`, of a relation that MySQL may merge into the side of an outer JOIN that can have no
/// row, so written that MySQL finds it NULL without the row. Over columns that are NOT NULL, which
/// only the server knows, MySQL 8.4 takes two kinds of value for one that is never NULL there: a
/// `x IS NULL`, also one that it makes of a NOT, which it takes for a constant, and a `Date` or
/// `Timestamp` that a CASE, COALESCE, LEAST or GREATEST chooses, where a reader compares it
/// (b-oldrows/d/nul.py, 8.4.13). It makes no constant of `x <=> NULL`, and a CASE with an ELSE NULL
/// can be NULL. Such a CASE around a value that has one without the row asks for the row:
/// `witness = witness` is not TRUE without it (b-oldrows/r2/forms.py; `witness <=> NULL` is not
/// TRUE there either).
// server fault: never-null-behind-an-outer-join
pub fn null_without_row(output: &ExpressionIR, witness: Option<&Arc<FieldRefIR>>) -> ExpressionIR {
    let written = nulls_apart(output);
    let chosen =
        is_chosen(output) && is_type(output.value_type(), &["Date", "Timestamp", "Instant"]);
    if !chosen && witness.is_none() {
        return written;
    }
    let span = output.span().clone();
    let bool_type = Arc::new(TypeRefIR {
        canonical_name: "Bool".into(),
        ..(**output.value_type()).clone()
    });
    let condition = match witness.cloned().map(ExpressionIR::FieldRefIR) {
        Some(witness) => ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
            span,
            value_type: bool_type,
            left: witness.clone(),
            operator: "==".to_owned(),
            right: witness,
        })),
        None => ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span,
            value_type: bool_type,
            value: StaticValue::Bool(true),
        })),
    };
    ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
        span: output.span().clone(),
        value_type: output.value_type().clone(),
        condition,
        when_true: written,
        when_false: none(output),
    }))
}

/// None, in the place of `like`.
pub(crate) fn none(like: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: like.span().clone(),
        value_type: like.value_type().clone(),
        value: StaticValue::None,
    }))
}

/// Rewrite `value` with `x <=> NULL` for each `x IS NULL` of an `x` in `tested` that MySQL finds in it,
/// also for the one that it makes of an `x IS NOT NULL` where the condition is `negated`.
pub(super) fn null_tests_apart(
    value: &ExpressionIR,
    negated: bool,
    tested: &dyn Fn(&ExpressionIR) -> bool,
) -> Option<ExpressionIR> {
    let negated = match value {
        ExpressionIR::IsNullIR(test) if (negated || !test.negated) && tested(&test.value) => {
            let tested = null_without_row(&test.value, None);
            let null = none(&tested);
            let same = called("same_value", vec![tested, null], value);
            return Some(if test.negated {
                marked("not", &same)
            } else {
                same
            });
        }
        ExpressionIR::UnaryIR(node) if node.operator == "not" => !negated,
        ExpressionIR::BinaryIR(node) if negated && matches!(&*node.operator, "and" | "or") => true,
        _ => return None,
    };
    Some(value.map_expression_fields(|part| {
        if negated && let Some(apart) = null_tests_apart(part, true, tested) {
            return apart;
        }
        part.rewrite(&mut |item| null_tests_apart(item, false, tested))
    }))
}

/// `value` with `x <=> NULL` for each `x IS NULL` of an `x` in `tested` that a row has to pass where
/// `value` is a condition that `holds`, or fails, and in the condition of each `any`.
fn null_days(
    value: &ExpressionIR,
    holds: Option<bool>,
    tested: &dyn Fn(&ExpressionIR) -> bool,
) -> ExpressionIR {
    let of_parts = |holds| value.map_expression_fields(|part| null_days(part, holds, tested));
    match value {
        ExpressionIR::ExistsIR(_) => of_parts(Some(true)),
        ExpressionIR::UnaryIR(node) if node.operator == "not" => {
            of_parts(holds.map(|holds| !holds))
        }
        ExpressionIR::BinaryIR(node)
            if matches!(
                (&*node.operator, holds),
                ("and", Some(true)) | ("or", Some(false))
            ) =>
        {
            of_parts(holds)
        }
        ExpressionIR::IsNullIR(test) if holds == Some(!test.negated) => {
            null_tests_apart(value, test.negated, tested).unwrap_or_else(|| value.clone())
        }
        _ => of_parts(None),
    }
}

/// Write each `same_value` of two columns so that neither is a value that MySQL looks the other up
/// by, where the statement compares two columns of the type by `=`, or by `<>`, which NOT makes
/// `=`. Where an index lookup by `a <=> b` serves a table, MySQL 8.4 drops `a = b` there and keeps
/// two NULLs, or with batched key access pairs a NULL with a 0. The columns of the `same_value` can
/// be of a type that is never NULL only by the equality that MySQL drops.
// server fault: equality-beside-a-null-safe-one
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
// server fault: list-in-a-replanned-range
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

/// The type of a column. An `Instant` is a `Timestamp` to MySQL, and one column can be both: `local`
/// and `instant` write no SQL (`read_as_held`).
fn column_type(value: &ExpressionIR) -> Option<&str> {
    match without_plus(value) {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => {
            Some(match &*value.value_type().canonical_name {
                "Instant" => "Timestamp",
                name => name,
            })
        }
        _ => None,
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

/// An expression with 0 added to each Float that it compares by equality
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
    let over_stored = |item: &ExpressionIR| {
        over_stored || matches!(own, Some(Own::Any(_, true))) && outside(&item)
    };
    // Beside an Int or a Decimal column too, which MySQL converts to the Float: in a semijoin
    // it looks the row outside up by any DOUBLE, a constant -0.0 among them.
    let equal = |values: &[&ExpressionIR]| {
        let floats: Vec<_> = (values.iter())
            .filter(|item| is_mysql_double(item))
            .collect();
        let beside = |item: &&ExpressionIR| floats.len() > usize::from(is_mysql_double(item));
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
        // that the range holds between two of its columns. That of an `Any` is written `=`.
        ExpressionIR::BetweenIR(node) => {
            let values = [&node.value, &node.lower, &node.upper];
            (equals_bound(node)
                || values.iter().any(|item| over_stored(item))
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
        if has_two_zeros(item) || casts && _builtin_type_name(item) == Some("Any") {
            canonical_zero(item)
        } else {
            item.clone()
        }
    })
}

/// Whether MySQL can keep -0.0 for a number. A literal has its sign in an operator before it, but
/// for the value of a constant.
fn has_two_zeros(value: &ExpressionIR) -> bool {
    match value {
        ExpressionIR::LiteralIR(literal) => {
            matches!(literal.value, StaticValue::Float(value) if value.is_sign_negative())
        }
        _ => is_mysql_double(value),
    }
}

/// An expression with each equality of a Float in it written as its `zero_test`.
fn zero_tests(
    expression: &ExpressionIR,
    type_of: &dyn Fn(&ExpressionIR) -> Option<Stated>,
    kept: Kept,
) -> ExpressionIR {
    let inside = match expression {
        ExpressionIR::ExistsIR(_) => Kept::True,
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => kept,
        ExpressionIR::UnaryIR(node) if node.operator == "not" => kept.negated(),
        _ => Kept::Any,
    };
    let apart = expression.map_expression_fields(|part| zero_tests(part, type_of, inside));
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
        ExpressionIR::BetweenIR(node) if equals_bound(node) => {
            ("==", &node.value, &node.lower, None)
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
    let copies_tests = untyped && nests_any(&sides);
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
            _ if copies_tests
                && (written_alike(right, upper)
                    || [bound, top] == [Operand::Zero; 2]
                        && _runtime_semantic_value(right) == _runtime_semantic_value(upper)) =>
            {
                coalesce(vec![compare(left, "==", right)])
            }
            // The SQL tests an `Any` with each bound by itself (`is_split`), and the sum of a JSON
            // value is another value.
            _ if is_split(node) => bounded(),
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
        // `mysql_pairs::keyless` looks neither side up by a zero in such a statement, and `!=` by no key.
        _ if untyped && beside_any(&[left, right]).is_some() => apart,
        // A column of no stated type can be a DATETIME, a YEAR, an ENUM or a JSON value, whose sum
        // is another value than the one that `=` compares with a constant.
        _ if untyped && operator == "same_value" => binary(
            bounded(),
            "or",
            binary(is_null(left), "and", is_null(right)),
        ),
        _ if untyped => bounded(),
        ZeroTest::Join => binary(bounded(), joined, zeros()),
        ZeroTest::Listed { .. } | ZeroTest::Twice | ZeroTest::Zeros => zeros(),
    }
}

/// Whether an expression is a `canonical_zero`.
fn is_zero_sum(value: &ExpressionIR) -> bool {
    matches!(value, ExpressionIR::BinaryIR(node) if node.operator == "+"
        && matches!(&node.right, ExpressionIR::LiteralIR(zero) if zero.value == StaticValue::Int(0)))
}

/// `value + 0`, which is 0.0 for both zeros.
fn canonical_zero(value: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: value.span().clone(),
        value_type: value.value_type().clone(),
        left: value.clone(),
        operator: "+".to_owned(),
        right: ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: value.span().clone(),
            value_type: value.value_type().clone(),
            // As `render::FILE_ONE_ZERO`.
            value: StaticValue::Int(0),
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

pub(super) fn reads_column(expression: &ExpressionIR) -> bool {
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
    map_expressions(relation, &mut field_rewrite(rewrite))
}

/// The relation with each expression through `rewrite`; the fields of a JOIN's equalities take
/// only another field.
pub fn map_expressions(relation: &RelationIR, rewrite: &mut ExpressionRewrite) -> RelationIR {
    let mut mapped = relation.clone();
    for place in places(&mut mapped) {
        match place {
            Place::Expression(item) | Place::Condition(item, _) => *item = item.rewrite(rewrite),
            Place::Field(item) => {
                if let Some(ExpressionIR::FieldRefIR(field)) =
                    rewrite(&ExpressionIR::FieldRefIR(item.clone()))
                {
                    *item = field;
                }
            }
            Place::Window(item) => *item = rewrite_local_spec(item, rewrite),
        }
    }
    mapped
}

/// The relations with each `not (a != b)` of an `Any` and a value of a stated type as `a == b`, which is True
/// for the same rows and None for the same: MySQL hashes no row by the form of such a `!=`, and looks none
/// up (`mysql_pairs::again`). A `not` around `and` or `or` goes to their parts. Two `Any` stay as they are,
/// since the forms of their `==` find no ENUM beside a number.
pub fn equalities_of_any(relations: &mut Relations) {
    for relation in relations.values_mut() {
        let mut parts = source_order(relation_expressions(relation));
        if parts.any(|item| denied_test(&item).is_some()) {
            *relation = Arc::new(map_expressions(relation, &mut equality_of_any));
        }
    }
}

fn equality_of_any(value: &ExpressionIR) -> Option<ExpressionIR> {
    denied_test(value).map(|test| test.rewrite(&mut equality_of_any))
}

/// The test that a `not` around such a `!=` makes, None of another expression.
fn denied_test(value: &ExpressionIR) -> Option<ExpressionIR> {
    match value {
        ExpressionIR::UnaryIR(node) if node.operator == "not" => denied(&node.operand),
        _ => None,
    }
}

/// `not condition` without the `not` of each such `!=` in it, None where it has none.
fn denied(condition: &ExpressionIR) -> Option<ExpressionIR> {
    match condition {
        ExpressionIR::ComparisonIR(node) if node.operator == "!=" => {
            use mysql_pairs::Operand::{Any, Double};
            let beside = beside_any(&[&node.left, &node.right])?;
            (!matches!(beside, Any | Double)).then(|| {
                ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                    operator: "==".to_owned(),
                    ..(**node).clone()
                }))
            })
        }
        ExpressionIR::BinaryIR(node) if matches!(&*node.operator, "and" | "or") => {
            let (left, right) = match (denied(&node.left), denied(&node.right)) {
                (None, None) => return None,
                (left, right) => (
                    left.unwrap_or_else(|| negated_test(&node.left)),
                    right.unwrap_or_else(|| negated_test(&node.right)),
                ),
            };
            let operator = if node.operator == "and" { "or" } else { "and" };
            Some(ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left,
                operator: operator.to_owned(),
                right,
                ..(**node).clone()
            })))
        }
        _ => None,
    }
}

fn negated_test(test: &ExpressionIR) -> ExpressionIR {
    match test {
        ExpressionIR::UnaryIR(node) if node.operator == "not" => node.operand.clone(),
        _ => ExpressionIR::UnaryIR(Arc::new(UnaryIR {
            span: test.span().clone(),
            value_type: test.value_type().clone(),
            operator: "not".to_owned(),
            operand: test.clone(),
        })),
    }
}

/// `relation` as MySQL's parser reads it, which drops a unary plus: the column behind one is a key,
/// an output or a side of an equality like any other.
fn without_pluses(relation: &RelationIR) -> Arc<RelationIR> {
    Arc::new(map_expressions(relation, &mut drop_plus))
}
