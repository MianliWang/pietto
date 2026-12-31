//! Writes what a query reads of models (Q15) as the longer query an author would write: each path as
//! a LEFT JOIN, each dimension and measure as its expression over the row it belongs to. It runs on
//! names and `def` calls already resolved, beside the split of windows and before types, so
//! typing, lowering, the verifier, the replay and every emitter read plain queries.
//!
//! It knows names and what a declaration says of a field. Whether a path reaches one row and whether
//! an aggregate reads each row once is judged of the query it wrote, from [`ModelReads`].
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, BinaryExpr, CallExpr, CheckRuleDef, ComparisonExpr,
    ConditionalExpr, Definition, DottedNameExpr, Expr, FromClause, GeneratorExpr, GroupByItem, Id,
    IsNullExpr, JoinClause, JoinOnClause, LetBinding, LetClause, LiteralExpr, LiteralValue,
    ModelDef, ModelItem, NameExpr, NameOrDotted, Node, NodeId, NodeKind, QueryDef,
    RelationshipTemplate, Script, SelectBody, SelectFrom, SelectItem, ShapeDef, Span, TableDef,
    TypeDef, WindowExpr,
};
use pietto_ast::codec::encode_shape;
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

use crate::_generated_names::{casefold, generated_name};
use crate::py::{TableDefOrQueryDef, diagnostic, span};
use crate::semantic::aggregates::{
    GROUP_TEST_AGGREGATE_NAMES, MAX_AGGREGATE_NAME, MIN_AGGREGATE_NAME,
    ORDERED_VALUE_AGGREGATE_NAMES, callee_name, child_expressions, contains_semantic_aggregate,
    semantic_aggregate_call_name, value_over_no_rows,
};
use crate::semantic::analyzer::{_diagnostic_order, _within};
use crate::semantic::any_values::unread_field_message;
use crate::semantic::constructor_calls::_within as _within_span;
use crate::semantic::emission_warnings::{_holds_span, _inside};
use crate::semantic::existence_generators::{AnyUseInfo, rebound_use};
use crate::semantic::generators::{
    GROUP_SOURCE, generator_of, joined_test_diagnostic, sum_in_argument,
};
use crate::semantic::grouping_sets::{in_every_set, is_flag};
use crate::semantic::inline_functions::{
    _MAX_EXPANSION_DEPTH, _MAX_EXPANSION_NODES, _children, _expands, _last_occurrence, _measure,
    _rebuild, _size_diagnostic, _total_diagnostic, _tree_nodes, _two_value_extremum,
    OccurrenceObserver,
};
use crate::semantic::known_values::{
    Kind, Known, is_none_without, known, of_member, over_a_path, set_fields, shape_fields, sum_zero,
};
use crate::semantic::measure_plans::{
    Branch, Form, KeyProof, MeasurePlan, OneRow, QueryProofs, prove, strict_key_relied,
};
use crate::semantic::measure_quotients::none_over_zero;
use crate::semantic::model_members::is_hidden_query;
use crate::semantic::models::{MEASURE_FUNCTION_NAMES, ModelFact, ModelModule, ModelRows};
use crate::semantic::premises::{PremiseRole, SourceKey};
use crate::semantic::relationship_predicates::_scalar_contracts;
use crate::semantic::set_operations::operand_names;
use crate::semantic::total_order::once::is_asked;
use crate::semantic::total_order::{JoinedRows, RowFacts, RowJoin, equality, path_keys};
use crate::semantic::window_stages::totals::QueryTotals;
use crate::semantic::window_stages::{body_of, is_stage_of};

pub(crate) mod rollups;
pub mod totals;

/// A declaration, by its module, `None` in a file, its kind and its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Declared {
    pub module: Option<PyStr>,
    pub kind: &'static str,
    pub name: String,
}

/// A relation that a query can read.
#[derive(Clone, Debug, Default)]
pub struct Relation {
    pub declared: Declared,
    /// Its model, if it has members.
    pub model: Declared,
    pub fields: IndexMap<String, Known>,
    /// Those of its model, if the query's module sees one.
    pub members: HashMap<String, Member>,
}

/// One member of the model of a relation. `own` is the name by which its text reads that
/// relation's row.
#[derive(Clone, Debug)]
pub enum Member {
    Path {
        own: String,
        /// The relation it leads to, as [`Relations`] finds it, and as a JOIN of the reading query
        /// can name it.
        relation: String,
        target: String,
        /// Its condition, without a relationship's name.
        predicate: Expr,
    },
    /// A dimension or a measure.
    Value { own: String, value: Expr },
}

/// The relation that a JOIN of the query or a path names so.
pub type Relations<'a> = &'a dyn Fn(&mut Ast, &str) -> Option<Arc<Relation>>;

/// What a field or a member is that names, which start at the row of the relation of a FROM or JOIN,
/// lead to, and whether it is a measure; `None` where they lead to none.
pub type RowNames<'a> = &'a dyn Fn(&Ast, &str, &[String]) -> Option<(Known, bool)>;

/// How a query is read.
pub struct ReadRules<'a> {
    /// Gains what a query without a read of a member has too.
    pub remedies: &'a RefCell<BTreeMap<CallKey, Vec<String>>>,
    pub relations: Relations<'a>,
    /// What a field or member of such a relation is, without expanding its text.
    pub names: RowNames<'a>,
    /// Its header parameters, which hide a member of their name as they hide a field.
    pub parameters: &'a BTreeSet<String>,
    /// Each `any(...)` of the query, and each JOIN that one was lowered to, with it as it is written.
    pub tests: &'a HashMap<NodeId, Id<AnyExpr>>,
    /// The next number that no copied node of the script has (`Span::occurrence`).
    pub occurrences: &'a Cell<u32>,
    /// The nodes that the texts written into the script add.
    pub expanded: &'a Cell<i64>,
}

/// Where a query reads a field over a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// `let`, `where`, or a value that each row shows.
    Row,
    /// A GROUP BY key, or a `let` that is one, and what a query with GROUP BY shows of it.
    Key,
    /// The argument of an aggregate that the query writes.
    Aggregate,
    /// Inside `any(...)`.
    Test,
    /// The expression of a measure.
    Measure,
}

/// One path that the query reads, as one LEFT JOIN however often it is read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathUse {
    /// The binding from which the author's names lead here, and each path on the way.
    pub from: String,
    pub path: Vec<String>,
    /// The binding whose row the path starts at, and its own.
    pub source: String,
    pub binding: String,
    /// The model that declares the path's last step, and the relation that it leads to.
    pub model: Declared,
    pub target: Declared,
    /// That relation as [`Relations`] finds it.
    pub relation: String,
    /// Each read of its row and of the rows behind it, as it is written.
    pub reads: Vec<(Span, Place, String)>,
}

/// One aggregate of a measure in the query.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MeasureCall {
    /// Its place, whose `occurrence` no other node of the script has: later passes copy the node and
    /// keep it.
    pub span: Span,
    /// The binding whose rows it reads.
    pub binding: String,
    /// The aggregate must read each such row once.
    pub row: RowsRead,
    /// What a `sum` is where a part of a merged plan has no group for a key: 0 of its type.
    pub zero: Option<Expr>,
    /// The authored operation, before a joined group test can become a count.
    aggregate: &'static str,
    role: rollups::Role,
}

impl MeasureCall {
    /// What tells it from another aggregate of the same text: whose rows it reads, and whether one read
    /// twice counts twice.
    #[must_use]
    pub fn reads(&self) -> String {
        format!("\n{} {}", self.binding, self.row.free)
    }
}

/// The rows of inputs that an aggregate must read once each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RowsRead {
    /// What reads a field of each.
    pub fields: Expr,
    /// Whether these are None nowhere but where a JOIN left the row out, which counts nothing.
    pub present: bool,
    /// Whether a row that is read twice changes nothing: the aggregate tests the rows of a group.
    pub free: bool,
}

/// A field of a row, by the input of the query and each path of a model that lead to it.
pub type RowField = (Vec<String>, String);

/// The way of a [`RowField`] to `binding`, an input or one of `paths`.
fn way_to<'p>(mut paths: impl Iterator<Item = &'p PathUse>, binding: &str) -> Vec<String> {
    let path = paths.find(|path| path.binding == binding);
    path.map_or_else(
        || vec![binding.to_owned()],
        |path| [&[path.from.clone()][..], &path.path].concat(),
    )
}

/// One read of a member whose expression aggregates.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MeasureRead {
    /// The member and its model.
    pub name: String,
    pub model: Declared,
    /// The binding from which the author's names lead to it, and each path on the way.
    pub from: String,
    pub path: Vec<String>,
    /// As it is written, and where.
    pub text: String,
    pub site: Span,
    /// The output that it is part of; `None` in `having`.
    pub output: Option<String>,
    /// The aggregate that it is, where it is one alone.
    pub aggregate: Option<String>,
    pub calls: Vec<MeasureCall>,
    /// The place of its one aggregate in the measure, where a total reads the measure divided.
    part: Option<usize>,
    /// The whole SELECT item is this member, possibly under an alias.
    selected: bool,
}

/// An aggregate that a query writes and that adds up nothing of a row: `count()`, or one of
/// constants, as `count(1 if paid else None)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RowCount {
    pub span: Span,
    /// As a message names it.
    pub text: String,
    /// A field of each input whose rows it counts; the inputs that only measures read are none of
    /// them.
    pub rows: RowsRead,
    /// The paths that it reads itself, by their bindings: it counts their rows, as the author wrote.
    pub own: BTreeSet<String>,
}

/// A GROUP BY key of a query, by the last word of what the author writes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GroupKey {
    pub name: String,
    /// The bindings that it reads.
    pub reads: BTreeSet<String>,
    /// Whether a grouping set lacks it: a row stands in the groups of each set.
    pub totalled: bool,
}

/// What one query reads of models.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QueryReads {
    /// The table or query, or the relation `let`, which is `local`.
    pub name: String,
    pub local: bool,
    pub span: Span,
    pub keys: Vec<GroupKey>,
    pub paths: Vec<PathUse>,
    pub measures: Vec<MeasureRead>,
    /// For each read of a member of a row that a JOIN may miss, the fields that say whether it is
    /// there.
    pub present: Vec<(Span, Vec<RowField>)>,
    /// Each aggregate that the query writes and that counts its rows.
    pub counts: Vec<RowCount>,
    /// Every other aggregate that it writes.
    pub plain: Vec<Span>,
    /// Each `first` and `last` that reads no path, where every JOIN is that of a path that measures
    /// alone read: such a value takes no JOIN rows, and a plan can give it a query without them.
    pub joinless: BTreeSet<CallKey>,
    /// Beside one, each aggregate that reads a path.
    pub over_paths: BTreeSet<CallKey>,
    /// Each read of a member.
    pub sites: Vec<Span>,
    /// Whether it has a JOIN.
    pub joined: bool,
    /// The input that the query reads `from`, its relation, and a measure that counts its rows.
    pub from: String,
    pub relation: Declared,
    /// The relation of each input.
    pub inputs: BTreeMap<String, Declared>,
    pub counted: Option<String>,
    /// The queries that compute its measures, the first with a row for each group; none where it is
    /// one SELECT.
    pub branches: Vec<Branch>,
    /// Which of them computes each measure; `None` where several do.
    pub placed: Vec<Option<usize>>,
    /// What the declared keys say of its paths and measures, where it has branches.
    pub proofs: QueryProofs,
    /// The private relations written for it.
    pub private: Vec<String>,
}

impl QueryReads {
    /// Whether `relation`, which stands at `span`, is this query or one written for it. Two blocks
    /// can have a relation `let` of one name.
    #[must_use]
    pub fn is_of(&self, relation: &str, span: &Span) -> bool {
        let start = |span: &Span| (span.line, span.column);
        let end = |span: &Span| (span.end_line, span.end_column);
        (self.name == relation
            || is_stage_of(relation, &self.name)
            || self.private.iter().any(|own| own == relation))
            && start(span) <= start(&self.span)
            && end(&self.span) <= end(span)
    }

    /// The fields of the keys by which its plan finds the rows of `read` again, each None in no row;
    /// its text need not read them.
    #[must_use]
    pub fn key_fields(&self, read: &MeasureRead) -> Vec<RowField> {
        let of = |branch: &&Branch| (read.calls.iter()).any(|call| call.binding == branch.binding);
        (self.branches.iter().filter(of))
            .flat_map(|branch| {
                let way = way_to(self.paths.iter(), &branch.binding);
                let fields = branch.key.iter();
                fields.map(move |field| (way.clone(), field.clone()))
            })
            .collect()
    }

    /// The places of the reads that together are the one at `place`, in the order of its aggregates:
    /// where a total divides a measure, each of them has a read, and an average one for its sum and
    /// one for its count.
    #[must_use]
    pub fn parts_of(&self, place: usize) -> Vec<usize> {
        let Some(own) = (self.measures.get(place)).filter(|read| read.part.is_some()) else {
            return vec![place];
        };
        let of_own = |read: &MeasureRead| {
            (&read.from, &read.path, &read.name) == (&own.from, &own.path, &own.name)
        };
        let parts: BTreeMap<usize, usize> = (self.measures.iter().enumerate().rev())
            .filter(|(_, read)| of_own(read))
            .filter_map(|(place, read)| Some((read.part?, place)))
            .collect();
        parts.into_values().collect()
    }

    /// The branch that computes the measure at `place`; `None` where several do.
    #[must_use]
    pub fn branch_of(&self, place: usize) -> Option<usize> {
        let branch = |place: usize| self.placed.get(place).copied().unwrap_or(Some(0));
        let mut found = self.parts_of(place).into_iter().map(branch);
        let first = found.next().flatten()?;
        found.all(|other| other == Some(first)).then_some(first)
    }

    /// The first measure that a branch of its own computes.
    #[must_use]
    pub fn first_split(&self) -> Option<&MeasureRead> {
        let direct = |place: &Option<usize>| {
            let branch = place.and_then(|place| self.branches.get(place));
            branch.is_some_and(|branch| branch.form == Some(Form::Direct))
        };
        let mut measures = self.measures.iter().zip(&self.placed);
        measures
            .find(|(_, place)| !direct(place))
            .map(|(read, _)| read)
    }

    /// Whether `inputs` are those of the query as one SELECT.
    #[must_use]
    pub fn has_inputs(&self, inputs: &[(String, Arc<RowFacts>)]) -> bool {
        let has = |name: &String| inputs.iter().any(|(binding, _)| binding == name);
        has(&self.from) && self.paths.iter().all(|path| has(&path.binding))
    }

    /// Whether it has rows that only measures read, which it cannot hold beside the others.
    #[must_use]
    pub fn repeats_alone(&self, inputs: &[(String, Arc<RowFacts>)], joins: &[RowJoin]) -> bool {
        (self.paths.iter()).any(|path| {
            Self::of_measures_alone(path)
                && inputs.iter().any(|(binding, _)| *binding == path.binding)
                && path_keys(inputs, joins, &path.source, &path.binding).is_none()
        })
    }

    /// Whether nothing but measures reads the rows of `path`.
    #[must_use]
    pub fn of_measures_alone(path: &PathUse) -> bool {
        path.reads
            .iter()
            .all(|(_, place, _)| *place == Place::Measure)
    }
}

/// Whether `join` is that of a path, whose place is the read of it and not a JOIN's own.
#[must_use]
pub fn is_path_join(ast: &Ast, join: Id<JoinClause>) -> bool {
    let node = ast.get(join);
    // A branch of a measure plan leaves out the rows that reach none of its relation.
    matches!(node.kind, AuthoredJoinKind::Left | AuthoredJoinKind::Inner)
        && node.span.occurrence != 0
}

/// The key of a node among the reads: its place, with the copy that it is.
pub type CallKey = (u32, u32, u32);

#[must_use]
pub fn call_key(span: &Span) -> CallKey {
    (span.line, span.column, span.occurrence)
}

/// What the queries of one script read of models, for the readers of the queries written for them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ModelReads {
    pub queries: Vec<QueryReads>,
    /// The queries with totals, whose relations stand among [`Self::queries`] where they read members.
    pub totals: Vec<QueryTotals>,
    /// Those that read what no query can, by their places.
    pub refused: Vec<Span>,
    /// The aggregates that must read each row of an input once: those rows, and the query
    /// and the measure that has it, or `None` for a `count()` that the query writes.
    pub calls: BTreeMap<CallKey, (RowsRead, usize, Option<usize>)>,
    /// The aggregates of queries that a measure of the input that they read has too, with those
    /// measures.
    pub remedies: BTreeMap<CallKey, Vec<String>>,
    /// Those of a file that do not: their measures need a plan of several SELECTs. A project asks
    /// its completed semantics.
    pub apart: Vec<CallKey>,
    /// The other aggregates of each query that is one SELECT: a path to many rows that measures alone
    /// read repeats theirs, until the query is several.
    pub plain: BTreeMap<CallKey, usize>,
    /// The aggregates that a window reads again, each with the one whose text it repeats.
    pub copies: BTreeMap<CallKey, CallKey>,
    /// What the analysis of a project reported with each query as one SELECT, where one is several
    /// now: the author wrote those.
    pub reported: Option<Arc<Vec<Arc<Diagnostic>>>>,
}

impl ModelReads {
    pub fn push(&mut self, query: QueryReads) {
        let place = self.queries.len();
        for (measure, read) in query.measures.iter().enumerate() {
            for call in &read.calls {
                (self.calls).insert(call_key(&call.span), (call.row, place, Some(measure)));
            }
        }
        if query.paths.iter().any(QueryReads::of_measures_alone) {
            for count in &query.counts {
                (self.calls).insert(call_key(&count.span), (count.rows, place, None));
            }
            (self.plain).extend(query.plain.iter().map(|site| (call_key(site), place)));
        }
        self.queries.push(query);
    }

    /// The text `text` of `value` with what each aggregate of a measure in it reads ([`MeasureCall::reads`]):
    /// a `count()` of a measure is no `count()` of the query, nor one of another input.
    #[must_use]
    pub fn told_apart(&self, ast: &Ast, value: Expr, mut text: String) -> String {
        if self.calls.is_empty() {
            return text;
        }
        for node in _tree_nodes(ast, value.raw()) {
            let Some(call) = ast.cast::<CallExpr>(node) else {
                continue;
            };
            let key = call_key(&ast.get(call).span);
            if let Some((query, measure, place)) = self.place_of(key) {
                text.push_str(&self.queries[query].measures[measure].calls[place].reads());
            }
        }
        text
    }

    /// Whether [`Self::waits`] asks for rows.
    #[must_use]
    pub fn can_wait(&self) -> bool {
        !self.plain.is_empty()
    }

    /// Notes that the query at `place` is several now, by `proofs` what its declared keys say.
    pub fn split(&mut self, place: usize, plan: &MeasurePlan, proofs: &QueryProofs) {
        let Some(query) = self.queries.get_mut(place) else {
            return;
        };
        query.branches.clone_from(&plan.branches);
        query.placed.clone_from(&plan.placed);
        query.proofs.clone_from(proofs);
        // The branch of what the query itself writes has no path that measures alone read.
        self.plain.retain(|_, own| *own != place);
        (self.calls).retain(|_, (_, own, measure)| *own != place || measure.is_some());
    }

    /// Whether the aggregate at `key` has an answer that waits for the plan of its query, whose rows
    /// `rows` gives: that of a measure, and any beside rows that only measures read.
    pub fn waits(&self, key: CallKey, rows: impl FnOnce() -> Option<JoinedRows>) -> bool {
        self.reads_at(key).is_some()
            || (self.plain.get(&self.own(key)))
                .and_then(|query| self.queries.get(*query).zip(rows()))
                .is_some_and(|(query, (inputs, joins))| query.repeats_alone(&inputs, &joins))
    }

    /// Whether the `first` or `last` at `key` waits for the plan of its query, which gives it one
    /// without a JOIN ([`QueryReads::joinless`]).
    #[must_use]
    pub fn joinless(&self, key: CallKey) -> bool {
        let key = self.own(key);
        let mut queries = self.queries.iter();
        queries.any(|query| query.branches.is_empty() && query.joinless.contains(&key))
    }

    /// The aggregates below `root` that are [`Self::joinless`].
    #[must_use]
    pub fn joinless_below(&self, ast: &Ast, root: NodeId) -> Vec<Id<CallExpr>> {
        if self.queries.iter().all(|query| query.joinless.is_empty()) {
            return Vec::new();
        }
        (_tree_nodes(ast, root).into_iter())
            .filter_map(|node| ast.cast::<CallExpr>(node))
            .filter(|call| self.joinless(call_key(&ast.get(*call).span)))
            .collect()
    }

    /// Whether the relation `name` at `span` is of a query that reads a path.
    #[must_use]
    pub fn reads_paths(&self, name: &str, span: &Span) -> bool {
        let mut queries = self.queries.iter();
        queries.any(|query| !query.paths.is_empty() && query.is_of(name, span))
    }

    /// The aggregates of the measures of the query at `place` that are apart ([`Self::apart`]), by the
    /// places of the measure and the call; `None` where no aggregate of the query is.
    #[must_use]
    pub fn apart_of(&self, place: usize) -> Option<Vec<(usize, usize)>> {
        self.apart_among(place, &self.apart)
    }

    /// [`Self::apart_of`], of the aggregates `apart`.
    #[must_use]
    pub fn apart_among(&self, place: usize, apart: &[CallKey]) -> Option<Vec<(usize, usize)>> {
        let own = |key: &&CallKey| {
            let key = self.own(**key);
            let query = self.calls.get(&key).map(|(_, query, _)| query);
            query.or_else(|| self.plain.get(&key)) == Some(&place)
        };
        let mut found = apart.iter().filter(own).peekable();
        found.peek()?;
        let mut places: Vec<_> = found
            .filter_map(|key| self.place_of(*key))
            .map(|(_, measure, call)| (measure, call))
            .collect();
        places.sort_unstable();
        places.dedup();
        Some(places)
    }

    /// The aggregate of a measure at `key`: the places of its query, of the measure and of the call.
    #[must_use]
    pub fn place_of(&self, key: CallKey) -> Option<(usize, usize, usize)> {
        let key = self.own(key);
        let (_, query, measure) = self.calls.get(&key)?;
        let measure = (*measure)?;
        let calls = &self.queries.get(*query)?.measures.get(measure)?.calls;
        let call = calls.iter().position(|call| call_key(&call.span) == key)?;
        Some((*query, measure, call))
    }

    /// What the keys serve by which the aggregate at `key` reads each row once.
    #[must_use]
    pub fn role_of(&self, key: CallKey) -> PremiseRole {
        match self.place_of(key) {
            Some(_) => PremiseRole::Measure,
            None => PremiseRole::FanOut,
        }
    }

    /// Notes that the aggregates of each pair, by their places, have one text and one meaning.
    pub fn copied(&mut self, pairs: Vec<(CallKey, CallKey)>) {
        for (before, after) in pairs {
            let own = self.own(before);
            if self.calls.contains_key(&own) || self.plain.contains_key(&own) {
                self.copies.insert(after, own);
            }
        }
    }

    /// The place of the aggregate that the one at `key` repeats, or its own.
    fn own(&self, key: CallKey) -> CallKey {
        self.copies.get(&key).copied().unwrap_or(key)
    }

    /// The rows that the aggregate at `span` must read once each.
    #[must_use]
    pub fn rows_of(&self, span: &Span) -> Option<RowsRead> {
        let key = self.own(call_key(span));
        self.calls.get(&key).map(|(rows, ..)| *rows)
    }

    /// The query with the aggregate at `key`, and the measure to name where it reads a row more than
    /// once: its own, or beside an aggregate of the query the first.
    #[must_use]
    pub fn reads_at(&self, key: CallKey) -> Option<(&QueryReads, &MeasureRead)> {
        let (_, query, measure) = self.calls.get(&self.own(key))?;
        let query = self.queries.get(*query)?;
        Some((query, query.measures.get(measure.unwrap_or_default())?))
    }
}

/// A query that read members, rewritten.
pub struct MemberReads {
    pub body: SelectBody,
    pub reads: QueryReads,
}

type Lowered<T> = Result<T, Vec<Arc<Diagnostic>>>;

/// Which row a name is read from.
#[derive(Clone)]
enum Row<'a> {
    /// The query: its inputs and `let` names.
    Query,
    /// The text of a member: the row `own` at `binding`; `other` is a path's own row there.
    Member {
        own: &'a str,
        binding: &'a str,
        relation: &'a str,
        other: Option<(&'a str, &'a str, &'a str)>,
    },
}

/// The row of an `any(...)`.
struct TestedRow {
    test: NodeId,
    /// As the author names it, and as the query that is written does.
    name: String,
    binding: String,
    /// As [`Relations`] finds it.
    relation: String,
}

enum Found {
    /// A field at a binding.
    Field(String, String),
    /// The expression of a member of the relation at a binding.
    Value {
        binding: String,
        relation: String,
        name: String,
        own: String,
        value: Expr,
    },
}

struct Reader<'a> {
    rules: &'a ReadRules<'a>,
    /// By the names that a JOIN or a path gives them.
    relations: HashMap<String, Arc<Relation>>,
    /// The relations that stand after the `in` of an `any(...)`.
    tested: HashSet<String>,
    /// The inputs whose rows a name can read, in the order of the query.
    inputs: IndexMap<String, String>,
    /// Whether the query reads JOIN rows.
    joined: bool,
    /// Those whose row can be missing beside a row of the query.
    missing: HashSet<String>,
    lets: BTreeSet<String>,
    /// The names of the outputs, which `having`, `qualify`, `order by` and a window read first.
    outputs: BTreeSet<String>,
    /// The `let`s that only GROUP BY reads, and aggregates.
    keys: BTreeSet<String>,
    /// The `let` of each dimension that is a GROUP BY key, by its binding and name, and what its read
    /// adds to [`QueryReads::present`].
    dimensions: HashMap<(String, String), (String, Vec<RowField>)>,
    paths: IndexMap<(String, String), PathUse>,
    joins: Vec<Id<JoinClause>>,
    /// The field of a path's row that its condition compares, by the path's binding: it is None only
    /// where the path reaches no row.
    matched: HashMap<String, String>,
    used: BTreeSet<String>,
    measures: Vec<MeasureRead>,
    /// Whether the query has a GROUP BY.
    grouped: bool,
    /// The members around the text that is written, by relation and name. A project can find one
    /// relation by several names.
    within: Vec<(Declared, String)>,
    /// How many nodes the text of the read has.
    nodes: i64,
    /// The read of the query that is written, as it is written.
    text: String,
    /// The output that is written.
    output: Option<String>,
    /// Those of [`QueryReads::present`] that the read that is written has, and those of the others.
    present: Vec<RowField>,
    guarded: Vec<(Span, Vec<RowField>)>,
    /// What stands for each name of the query, where that is another node.
    texts: HashMap<NodeId, NodeId>,
    /// The computed values that an aggregate or a window reads from a `let`, and the names of all
    /// `let`s that the reader writes.
    values: Vec<Id<LetBinding>>,
    written: BTreeSet<String>,
    /// The names that nothing the author wrote has.
    unknown: Vec<(Span, String)>,
    sites: Vec<Span>,
    /// The row of the `any(...)` whose JOIN is written.
    tested_row: Option<TestedRow>,
    /// Whether a measure tests the rows of a group of one relation.
    group_test: bool,
}

/// What the names of the `let`s that the compiler writes start with: not `$let$`, which starts those
/// of the relations of a file's blocks.
const LET: &str = "$value$";

/// What the name of the row of an `any(...)` starts with where the author gave it that of an input.
const ROW: &str = "$row$";

/// The longest name, in bytes, that each target takes.
const LONGEST_NAME: usize = 63;

const EXTREMES: [&str; 2] = [MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME];

/// The query `name`, `body`, as one that reads no member, or `None` where it reads none.
///
/// # Errors
/// PIE-S2905 and PIE-S2909 at the read; what a read cannot be written as.
pub fn read_members(
    ast: &mut Ast,
    name: &str,
    body: &SelectBody,
    rules: &ReadRules<'_>,
    mut observer: Option<OccurrenceObserver<'_>>,
) -> Lowered<Option<MemberReads>> {
    if is_hidden_query(name) {
        return Ok(None);
    }
    // Whether the query has JOIN rows is known once its paths are, and a test of a group is written
    // otherwise over them.
    let found = read_over(ast, name, body, rules, &mut observer, false)?;
    match found {
        Read::Joined => match read_over(ast, name, body, rules, &mut observer, true)? {
            Read::Members(found) => Ok(Some(*found)),
            _ => Ok(None),
        },
        Read::Members(found) => Ok(Some(*found)),
        Read::Nothing => Ok(None),
    }
}

/// What a query is without its reads of members.
enum Read {
    /// It has none.
    Nothing,
    Members(Box<MemberReads>),
    /// It tests a group of what turned out to be JOIN rows.
    Joined,
}

/// [`read_members`]; `joined` says that a path of the query gives it JOIN rows.
fn read_over(
    ast: &mut Ast,
    name: &str,
    body: &SelectBody,
    rules: &ReadRules<'_>,
    observer: &mut Option<OccurrenceObserver<'_>>,
    joined: bool,
) -> Lowered<Read> {
    let Some(mut reader) = Reader::of(ast, body, rules, joined) else {
        return Ok(Read::Nothing);
    };
    let clauses = clauses(body);
    let bindings = let_bindings(ast, body);
    let items = group_items(ast, body);
    reader.remedies(ast, &clauses);
    if !reader.reads_member(ast, body, &clauses)? {
        return Ok(Read::Nothing);
    }
    let next = reader.write(ast, body, &bindings, observer)?;
    if reader.group_test && !reader.joins.is_empty() {
        return Ok(Read::Joined);
    }
    reader.known_names()?;
    let keys = keys_read(ast, &items, &next);
    // What stands for a member of the query can be a `let` that the reader wrote.
    let bindings: Vec<_> = (next.let_clause.iter())
        .flat_map(|clause| ast.get(*clause).bindings.clone())
        .chain(bindings)
        .collect();
    let (counts, plain) = reader.aggregates(ast, &clauses, &bindings);
    let counted = reader.counted(ast);
    let (joinless, over_paths) = reader.joinless(ast, body, &next);
    let (from, relation) = (reader.inputs.first())
        .map(|(binding, relation)| (binding.clone(), relation.clone()))
        .unwrap_or_default();
    let relation = reader.relation(ast, &relation).declared.clone();
    let inputs: BTreeMap<_, _> = (reader.inputs.clone().into_iter())
        .map(|(binding, name)| (binding, reader.relation(ast, &name).declared.clone()))
        .collect();
    let joined = inputs.len() > 1 || !reader.joins.is_empty();
    Ok(Read::Members(Box::new(MemberReads {
        body: next,
        reads: QueryReads {
            name: name.to_owned(),
            local: false,
            span: body.span.clone(),
            keys,
            paths: reader.paths.into_values().collect(),
            measures: reader.measures,
            counts,
            plain,
            joinless,
            over_paths,
            sites: reader.sites,
            joined,
            present: reader.guarded,
            from,
            relation,
            inputs,
            counted,
            branches: Vec::new(),
            placed: Vec::new(),
            proofs: QueryProofs::default(),
            private: Vec::new(),
        },
    })))
}

fn let_bindings(ast: &Ast, body: &SelectBody) -> Vec<Id<LetBinding>> {
    (body.let_clause.iter())
        .flat_map(|clause| ast.get(*clause).bindings.clone())
        .collect()
}

fn group_items(ast: &Ast, body: &SelectBody) -> Vec<Id<GroupByItem>> {
    let group = body.group_by_clause;
    group.map_or_else(Vec::new, |clause| ast.get(clause).items.clone())
}

/// Disambiguate keys against the entire GROUP BY, even for a total that
/// uses just one of two paths ending in the same field.
pub(crate) fn measure_key_names(ast: &Ast, items: &[Id<GroupByItem>]) -> Vec<String> {
    let names: Vec<_> = items
        .iter()
        .map(|item| {
            let value = match ast.get(*item).key {
                NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
            };
            crate::semantic::grouping_sets::written_name(ast, value)
        })
        .collect();
    let mut paths: HashMap<&str, HashSet<&str>> = HashMap::new();
    for name in &names {
        paths.entry(short_key(name)).or_default().insert(name);
    }
    names
        .iter()
        .map(|name| {
            let key = short_key(name);
            if paths.get(key).is_some_and(|seen| seen.len() > 1) {
                name.clone()
            } else {
                key.to_owned()
            }
        })
        .collect()
}

fn short_key(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(_, field)| field)
}

/// The GROUP BY keys `items` of a query, with the bindings that each reads in `next`, the query as it
/// is.
fn keys_read(ast: &Ast, items: &[Id<GroupByItem>], next: &SelectBody) -> Vec<GroupKey> {
    let Some(clause) = next.group_by_clause.map(|clause| ast.get(clause)) else {
        return Vec::new();
    };
    let lets: HashMap<&String, NodeId> = (next.let_clause.iter())
        .flat_map(|clause| &ast.get(*clause).bindings)
        .map(|binding| ast.get(*binding))
        .map(|binding| (&binding.name, binding.expression.raw()))
        .collect();
    let (inputs, _) = inputs_of(ast, next);
    let written: Vec<_> = measure_key_names(ast, items)
        .into_iter()
        .zip(&clause.items)
        .map(|(name, key)| {
            let (mut read, mut seen) = (BTreeSet::new(), HashSet::new());
            let mut pending = vec![ast.get(*key).key.raw()];
            while let Some(root) = pending.pop() {
                for node in _tree_nodes(ast, root) {
                    match ast.node(node) {
                        Node::DottedNameExpr(node) => {
                            read.insert(node.parts[0].clone());
                        }
                        Node::NameExpr(node) if seen.insert(&node.name) => {
                            if let Some(value) = lets.get(&node.name) {
                                pending.push(*value);
                            } else if inputs.contains_key(&node.name) {
                                // The row that a relationship takes, as in `Active(orders)`.
                                read.insert(node.name.clone());
                            }
                        }
                        _ => {}
                    }
                }
            }
            (name, read)
        })
        .collect();
    let every = in_every_set(ast, clause, &written);
    // `grouping sets` writes a key once for each set that has it.
    let distinct: IndexSet<_> = written.iter().collect();
    (distinct.into_iter())
        .map(|key| GroupKey {
            name: key.0.clone(),
            reads: key.1.clone(),
            totalled: !every.contains(key),
        })
        .collect()
}

/// The inputs of `body` whose rows a name can read, with the relation of each, and those whose row can
/// be missing beside a row of the query. The rows of a table function have no relation.
pub(crate) fn inputs_of(
    ast: &Ast,
    body: &SelectBody,
) -> (IndexMap<String, String>, HashSet<String>) {
    let first = match body.from_clause {
        SelectFrom::FromClause(from) => {
            let from = ast.get(from);
            let binding = from.binding_name.as_ref().unwrap_or(&from.source_name);
            (binding.clone(), from.source_name.clone())
        }
        // Its one column has the name of the row.
        SelectFrom::TableFunctionFromClause(from) => {
            (ast.get(from).binding_name.clone(), String::new())
        }
    };
    let mut inputs = IndexMap::from([first]);
    let mut missing = HashSet::new();
    for join in &body.join_clauses {
        let node = ast.get(*join);
        match node.kind {
            AuthoredJoinKind::Semi | AuthoredJoinKind::Anti => continue,
            AuthoredJoinKind::Right => missing.extend(inputs.keys().cloned()),
            AuthoredJoinKind::Full => {
                missing.extend(inputs.keys().cloned());
                missing.insert(node.target_binding_name.clone());
            }
            AuthoredJoinKind::Left => {
                missing.insert(node.target_binding_name.clone());
            }
            _ => {}
        }
        inputs.insert(
            node.target_binding_name.clone(),
            node.target_relation_name.clone(),
        );
    }
    (inputs, missing)
}

/// The outputs of `body`, a table or query, whose inputs have what `names` says.
#[must_use]
pub fn select_fields(ast: &Ast, body: &SelectBody, names: RowNames<'_>) -> IndexMap<String, Known> {
    let (inputs, missing) = inputs_of(ast, body);
    // A `let` of a relation, as a project's body has it, stands for that relation.
    let naming = || body.naming_declarations.iter().map(|id| ast.get(*id));
    let relation = |name: &str| {
        let mut name = name.to_owned();
        for naming in naming().collect::<Vec<_>>().into_iter().rev() {
            if let (true, Expr::NameExpr(id)) = (naming.name == name, naming.expression) {
                name.clone_from(&ast.get(id).name);
            }
        }
        name
    };
    let inputs: IndexMap<String, String> = (inputs.into_iter())
        .map(|(binding, name)| (binding, relation(&name)))
        .collect();
    let row = match body.from_clause {
        SelectFrom::FromClause(_) => None,
        SelectFrom::TableFunctionFromClause(from) => {
            let from = ast.get(from);
            let first = ast.get(from.call).arguments.first();
            let kind = first.map_or(Kind::Other, |value| {
                known(ast, *value, &|_| Known::default()).kind
            });
            let never_none = true;
            Some((&from.binding_name, Known { never_none, kind }))
        }
    };
    let of_row = |lets: &HashMap<String, Known>, parts: &[String]| {
        if let [name] = parts {
            let row = row.as_ref().filter(|(row, _)| *row == name);
            if let Some(known) = lets.get(name).or(row.map(|(_, known)| known)) {
                return (*known, None);
            }
        }
        let read = |(binding, relation): (&String, &String), parts: &[String]| {
            let found = names(ast, relation, parts)?;
            Some(if missing.contains(binding) {
                over_a_path(found).0
            } else {
                found.0
            })
        };
        if let [first, rest @ ..] = parts
            && !rest.is_empty()
            && let Some(input) = inputs.get_key_value(first)
        {
            return (read(input, rest).unwrap_or_default(), None);
        }
        let mut owners = inputs
            .iter()
            .filter_map(|input| Some((read(input, parts)?, Some(input.0))));
        match (owners.next(), owners.next()) {
            (Some(known), None) => known,
            _ => (Known::default(), None),
        }
    };
    // A subtotal makes only its own key nullable. Supply the implicit binding of a short
    // name on both sides of the comparison, keeping the whole path after it.
    let key = |parts: &[String], implicit: Option<&String>| {
        implicit
            .into_iter()
            .chain(parts)
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut totalled = HashSet::new();
    if let Some(clause) = body.group_by_clause.map(|id| ast.get(id))
        && !clause.grouping_sets.is_empty()
    {
        let local = naming().map(|item| &item.name);
        let bindings = let_bindings(ast, body);
        let locals = local
            .chain(bindings.iter().map(|id| &ast.get(*id).name))
            .map(|name| (name.clone(), Known::default()))
            .collect();
        let keys: Vec<_> = clause
            .items
            .iter()
            .map(|item| {
                let parts = match ast.get(*item).key {
                    NameOrDotted::NameExpr(id) => std::slice::from_ref(&ast.get(id).name),
                    NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.as_slice(),
                };
                key(parts, of_row(&locals, parts).1)
            })
            .collect();
        let every = in_every_set(ast, clause, &keys);
        totalled.extend(keys.iter().filter(|key| !every.contains(*key)).cloned());
    }
    let field = |lets: &HashMap<String, Known>, parts: &[String]| {
        let (mut known, implicit) = of_row(lets, parts);
        if !totalled.is_empty() && totalled.contains(&key(parts, implicit)) {
            known.never_none = false;
        }
        known
    };
    let mut lets: HashMap<String, Known> = HashMap::new();
    for naming in naming().filter(|naming| !inputs.contains_key(&naming.name)) {
        let value = known(ast, naming.expression, &|parts| field(&lets, parts));
        lets.insert(naming.name.clone(), value);
    }
    for binding in (body.let_clause.iter()).flat_map(|clause| &ast.get(*clause).bindings) {
        let binding = ast.get(*binding);
        let value = known(ast, binding.expression, &|parts| field(&lets, parts));
        lets.insert(binding.name.clone(), value);
    }
    (body.select_items.iter())
        .filter_map(|item| {
            let item = ast.get(*item);
            let read = || parts_of(ast, item.expression.raw())?.pop();
            let name = item.alias.clone().or_else(read)?;
            Some((
                name,
                known(ast, item.expression, &|parts| field(&lets, parts)),
            ))
        })
        .collect()
}

/// `parts`, which the text of a member of the model `own` reads, without the name of the row.
#[must_use]
pub fn of_own_row<'p>(own: &str, parts: &'p [String]) -> &'p [String] {
    match parts {
        [row, rest @ ..] if row == own && !rest.is_empty() => rest,
        _ => parts,
    }
}

/// The `let`s that are read as GROUP BY keys alone, and in aggregates.
fn key_lets(
    ast: &Ast,
    body: &SelectBody,
    items: &[Id<GroupByItem>],
    bindings: &[Id<LetBinding>],
) -> BTreeSet<String> {
    let reads = |root: NodeId| -> Vec<String> {
        (_tree_nodes(ast, root).into_iter())
            .filter_map(|node| ast.cast::<NameExpr>(node))
            .map(|id| ast.get(id).name.clone())
            .collect()
    };
    let mut keys: BTreeSet<String> = (items.iter())
        .filter_map(|item| match ast.get(*item).key {
            NameOrDotted::NameExpr(id) => Some(ast.get(id).name.clone()),
            NameOrDotted::DottedNameExpr(_) => None,
        })
        .collect();
    for name in body
        .where_clause
        .iter()
        .flat_map(|clause| reads(clause.raw()))
    {
        keys.remove(&name);
    }
    for binding in bindings.iter().rev() {
        let binding = ast.get(*binding);
        if !keys.contains(&binding.name) {
            for name in reads(binding.expression.raw()) {
                keys.remove(&name);
            }
        }
    }
    keys
}

/// The clauses that read the rows of the query, without its authored JOINs.
fn clauses(body: &SelectBody) -> Vec<NodeId> {
    let mut found: Vec<NodeId> = Vec::new();
    found.extend(body.let_clause.map(Id::raw));
    found.extend(body.where_clause.map(Id::raw));
    found.extend(body.group_by_clause.map(Id::raw));
    found.extend(body.select_items.iter().map(|item| item.raw()));
    found.extend(body.satisfying_clause.map(Id::raw));
    found.extend(body.named_windows.iter().map(|window| window.raw()));
    found.extend(body.qualify_clause.map(Id::raw));
    found.extend(body.order_by_clause.map(Id::raw));
    found
}

/// `value` for one more place: a name is a node of its own there, as if written, since a window finds
/// what its value and each of its keys read by their nodes.
fn name_again(ast: &mut Ast, value: Expr) -> Expr {
    match value {
        Expr::NameExpr(id) => {
            let name = ast.get(id).clone();
            Expr::NameExpr(ast.push(name))
        }
        Expr::DottedNameExpr(id) => {
            let name = ast.get(id).clone();
            Expr::DottedNameExpr(ast.push(name))
        }
        _ => value,
    }
}

/// The clauses that read outputs first.
fn late(body: &SelectBody) -> [Option<NodeId>; 3] {
    [
        body.satisfying_clause.map(Id::raw),
        body.qualify_clause.map(Id::raw),
        body.order_by_clause.map(Id::raw),
    ]
}

/// Where each name of a tree stands, and the rows of `any(...)` and of a generator that hide it.
struct Scopes {
    places: HashMap<NodeId, (Place, usize)>,
    /// The nodes of the windows.
    windowed: HashSet<NodeId>,
    /// The arguments of `grouping` and `grouping_id`, which name keys and no output.
    flagged: HashSet<NodeId>,
    /// A generator source must remain a dotted name, even in an invalid member.
    lists: HashSet<NodeId>,
    /// Each with the one that it stands in, and the `any(...)` or generator that it is of.
    /// A normalized group no longer hides bare fields: `x.x` now reads the field `x`.
    binders: Vec<(Option<String>, usize, NodeId)>,
}
impl Scopes {
    fn of(ast: &Ast, root: NodeId, place: Place) -> Self {
        let mut found = Self {
            places: HashMap::new(),
            windowed: HashSet::new(),
            flagged: HashSet::new(),
            lists: HashSet::new(),
            binders: vec![(None, 0, root)],
        };
        // The calls of windows, which take a value of each row and add up none of them.
        let mut calls = HashSet::new();
        let mut pending = vec![(root, place, 0)];
        while let Some((node, place, binder)) = pending.pop() {
            let mut children = _children(ast, node);
            let (mut place, mut binder) = (place, binder);
            if let Some(window) = ast.cast::<WindowExpr>(node) {
                calls.insert(ast.get(window).call.raw());
            } else if let Some(call) = ast.cast::<CallExpr>(node) {
                let callee = ast.get(call).callee.raw();
                children.retain(|child| *child != callee);
                if is_flag(ast, Expr::CallExpr(call)) {
                    found.flagged.extend(&children);
                } else if !calls.contains(&node)
                    && semantic_aggregate_call_name(ast, Expr::CallExpr(call)).is_some()
                {
                    place = Place::Aggregate;
                }
            } else if let Some(any) = ast.cast::<AnyExpr>(node) {
                place = Place::Test;
                let name = ast.get(any).binding_name.clone();
                found.binders.push((Some(name), binder, node));
                binder = found.binders.len() - 1;
            } else if let Some(generator) = ast.cast::<GeneratorExpr>(node) {
                let generator = ast.get(generator);
                found.lists.extend(generator.source_read.map(Id::raw));
                let name =
                    (generator.source != [GROUP_SOURCE]).then(|| generator.binding_name.clone());
                found.binders.push((name, binder, node));
                binder = found.binders.len() - 1;
            }
            found.places.insert(node, (place, binder));
            if matches!(
                ast.node(node),
                Node::WindowExpr(_) | Node::NamedWindowDeclaration(_)
            ) || found.windowed.contains(&node)
            {
                found.windowed.extend(&children);
            }
            pending.extend(children.into_iter().map(|child| (child, place, binder)));
        }
        found
    }

    /// Whether a name at `node` reads an output first: all in a `late` clause do, and in a window
    /// over groups.
    fn reads_output(
        &self,
        node: NodeId,
        parts: &[String],
        (late, grouped): (bool, bool),
        outputs: &BTreeSet<String>,
    ) -> bool {
        parts.len() == 1
            && !self.flagged.contains(&node)
            && (late || grouped && self.windowed.contains(&node))
            && outputs.contains(&parts[0])
    }

    /// The places of the rows around `node` in [`Self::binders`], the nearest first.
    fn around(&self, node: NodeId) -> impl Iterator<Item = usize> {
        let first = self.places.get(&node).map_or(0, |(_, binder)| *binder);
        std::iter::successors(Some(first), |binder| Some(self.binders[*binder].1))
            .take_while(|binder| *binder != 0)
    }

    /// The row that the first name `name` at `node` is.
    fn row(&self, node: NodeId, name: &str) -> Option<usize> {
        (self.around(node)).find(|binder| self.binders[*binder].0.as_deref() == Some(name))
    }

    /// Where `node` stands, if its first name is not that of a hidden row.
    fn place(&self, node: NodeId, name: &str) -> Option<Place> {
        let (place, _) = self.places.get(&node)?;
        self.row(node, name).is_none().then_some(*place)
    }
}

fn parts_of(ast: &Ast, node: NodeId) -> Option<Vec<String>> {
    if let Some(id) = ast.cast::<NameExpr>(node) {
        return Some(vec![ast.get(id).name.clone()]);
    }
    ast.cast::<DottedNameExpr>(node)
        .map(|id| ast.get(id).parts.clone())
}

impl<'a> Reader<'a> {
    /// The reader of `body` before it has read a name; `None` where no input has a member. `joined`
    /// as in [`read_over`].
    fn of(
        ast: &mut Ast,
        body: &SelectBody,
        rules: &'a ReadRules<'a>,
        joined: bool,
    ) -> Option<Self> {
        let (inputs, missing) = inputs_of(ast, body);
        let mut used: BTreeSet<String> = (body.join_clauses.iter())
            .map(|join| casefold(&ast.get(*join).target_binding_name))
            .collect();
        let relations: HashMap<String, Arc<Relation>> = (inputs.values())
            .filter_map(|name| Some((name.clone(), (rules.relations)(ast, name)?)))
            .collect();
        // What stands after `in`, if it is a relation.
        let mut tested = Vec::new();
        for root in clauses(body)
            .into_iter()
            .chain(body.join_clauses.iter().map(|join| join.raw()))
            .filter(|root| {
                ast.cast::<JoinClause>(*root).is_none() || rules.tests.contains_key(root)
            })
        {
            for node in _tree_nodes(ast, root) {
                match ast.node(node) {
                    Node::AnyExpr(node) => tested.push(node.relation_name.clone()),
                    Node::JoinClause(node) => tested.push(node.target_relation_name.clone()),
                    _ => {}
                }
            }
        }
        let tested = (tested.into_iter())
            .filter(|name| (rules.relations)(ast, name).is_some())
            .collect();
        if relations
            .values()
            .all(|relation| relation.members.is_empty())
        {
            return None;
        }
        let bindings = let_bindings(ast, body);
        let lets: BTreeSet<String> = (bindings.iter())
            .map(|binding| ast.get(*binding).name.clone())
            .collect();
        let items = group_items(ast, body);
        let keys = key_lets(ast, body, &items, &bindings);
        used.extend(
            (inputs.iter())
                .flat_map(|(binding, relation)| [binding, relation])
                .chain(&lets)
                .chain(rules.parameters)
                .map(|name| casefold(name)),
        );
        let clauses = clauses(body);
        // The name of a path is free: each read of it is rewritten or refused.
        let is_path = |name: &String| {
            (relations.values())
                .any(|relation| matches!(relation.members.get(name), Some(Member::Path { .. })))
        };
        for root in &clauses {
            for node in _tree_nodes(ast, *root) {
                let name = match ast.node(node) {
                    Node::NameExpr(node) => Some(&node.name),
                    Node::DottedNameExpr(node) => node.parts.first(),
                    Node::AnyExpr(node) => {
                        used.insert(casefold(&node.binding_name));
                        None
                    }
                    Node::GeneratorExpr(node) => {
                        used.insert(casefold(&node.binding_name));
                        None
                    }
                    _ => None,
                };
                used.extend(
                    name.filter(|name| !is_path(name))
                        .map(|name| casefold(name)),
                );
            }
        }
        let outputs = (body.select_items.iter())
            .filter_map(|item| {
                let item = ast.get(*item);
                let read = || parts_of(ast, item.expression.raw())?.pop();
                item.alias.clone().or_else(read)
            })
            .collect();
        // A project makes a JOIN of a test in WHERE, here or where windows need the groups below them.
        let joined = joined
            || !body.join_clauses.is_empty()
            || body.where_clause.is_some_and(|clause| {
                (_tree_nodes(ast, clause.raw()).into_iter())
                    .any(|node| ast.kind(node) == NodeKind::AnyExpr)
            });
        let written = lets.iter().map(|name| format!("{LET}{name}")).collect();
        Some(Self {
            rules,
            relations,
            tested,
            inputs,
            joined,
            missing,
            lets,
            outputs,
            keys,
            dimensions: HashMap::new(),
            paths: IndexMap::new(),
            joins: Vec::new(),
            matched: HashMap::new(),
            used,
            measures: Vec::new(),
            grouped: body.group_by_clause.is_some(),
            within: Vec::new(),
            nodes: 0,
            text: String::new(),
            output: None,
            present: Vec::new(),
            guarded: Vec::new(),
            texts: HashMap::new(),
            values: Vec::new(),
            written,
            unknown: Vec::new(),
            sites: Vec::new(),
            tested_row: None,
            group_test: false,
        })
    }

    fn relation(&mut self, ast: &mut Ast, name: &str) -> Arc<Relation> {
        if let Some(found) = self.relations.get(name) {
            return Arc::clone(found);
        }
        let found = (self.rules.relations)(ast, name).unwrap_or_default();
        (self.relations).insert(name.to_owned(), Arc::clone(&found));
        found
    }

    fn is_field(&self, relation: &str, name: &str) -> bool {
        (self.relations.get(relation)).is_some_and(|found| found.fields.contains_key(name))
    }

    fn member(&self, relation: &str, name: &str) -> Option<&Member> {
        self.relations.get(relation)?.members.get(name)
    }

    /// Where a value of a row that the query shows stands.
    fn shown(&self) -> Place {
        if self.grouped { Place::Key } else { Place::Row }
    }

    /// Whether the query reads a member at all; each name with two meanings, each path read as a
    /// value and each member in an authored `on` is refused.
    fn reads_member(&self, ast: &Ast, body: &SelectBody, clauses: &[NodeId]) -> Lowered<bool> {
        let mut found = false;
        let mut refused = Vec::new();
        let place = self.path_place(body);
        for (position, join) in body.join_clauses.iter().enumerate() {
            let Some(on) = ast.get(*join).on_clause else {
                continue;
            };
            // A filter between two JOINs stands before the JOINs of the paths.
            let early = position < place;
            if self.path_test(ast, join.raw(), &mut refused).is_some() {
                found = true;
                if early {
                    let message = "A filter between JOINs reads no path; test it in where";
                    refused.extend(refusal(ast, join.raw(), "PIE-S2909", message.to_owned()));
                }
            }
            let test = self
                .rules
                .tests
                .get(&join.raw())
                .map(|id| ast.get(*id).binding_name.as_str());
            found |= self.member_names(ast, on.raw(), (early, false), test, &mut refused);
        }
        let late = late(body);
        for clause in clauses {
            let late = late.contains(&Some(*clause));
            found |= self.member_names(ast, *clause, (false, late), None, &mut refused);
            for node in _tree_nodes(ast, *clause) {
                if ast.cast::<AnyExpr>(node).is_some() {
                    found |= self.path_test(ast, node, &mut refused).is_some();
                }
            }
        }
        if refused.is_empty() {
            Ok(found)
        } else {
            Err(refused)
        }
    }

    /// The measures of an input that have the text of an aggregate of the query over its fields.
    fn remedies(&self, ast: &Ast, clauses: &[NodeId]) {
        for node in clauses.iter().flat_map(|clause| _tree_nodes(ast, *clause)) {
            let Some(call) = ast.cast::<CallExpr>(node) else {
                continue;
            };
            if ast.get(call).arguments.is_empty()
                || semantic_aggregate_call_name(ast, Expr::CallExpr(call)).is_none()
            {
                continue;
            }
            let found: Vec<String> = (self.inputs.iter())
                .flat_map(|(binding, relation)| {
                    let own = |name: &str| {
                        let has = |relation: &&String| self.is_field(relation, name);
                        self.is_field(relation, name)
                            && self.inputs.values().filter(has).count() == 1
                    };
                    self.measures_like(ast, Expr::CallExpr(call), (binding, relation), &own)
                })
                .collect();
            if !found.is_empty() {
                let key = call_key(&ast.get(call).span);
                self.rules.remedies.borrow_mut().insert(key, found);
            }
        }
    }

    /// The measures of `relation` at `binding` that have the text `call`, whose bare names are fields
    /// there as `own` says.
    fn measures_like(
        &self,
        ast: &Ast,
        call: Expr,
        (binding, relation): (&str, &str),
        own: &dyn Fn(&str) -> bool,
    ) -> Vec<String> {
        let Some(found) = self.relations.get(relation) else {
            return Vec::new();
        };
        let Some(text) = field_shape(ast, call, binding, own) else {
            return Vec::new();
        };
        let mut names: Vec<String> = (found.members.iter())
            .filter(|(name, _)| !name.contains('$'))
            .filter(|(_, member)| match member {
                Member::Value { own: row, value } => {
                    let field = |name: &str| found.fields.contains_key(name);
                    field_shape(ast, *value, row, &field).as_ref() == Some(&text)
                }
                Member::Path { .. } => false,
            })
            .map(|(name, _)| format!("{binding}.{name}"))
            .collect();
        names.sort();
        names
    }

    /// The measure that counts the rows that the query reads `from`.
    fn counted(&self, ast: &Ast) -> Option<String> {
        let (binding, relation) = self.inputs.first()?;
        let members = &self.relations.get(relation)?.members;
        let mut names: Vec<&String> = (members.iter())
            .filter(|(name, _)| !name.contains('$'))
            .filter(|(_, member)| match member {
                Member::Value { value, .. } => {
                    matches!(value, Expr::CallExpr(call) if ast.get(*call).arguments.is_empty())
                        && semantic_aggregate_call_name(ast, *value).is_some()
                }
                Member::Path { .. } => false,
            })
            .map(|(name, _)| name)
            .collect();
        names.sort();
        names.first().map(|name| format!("{binding}.{name}"))
    }

    /// How many JOINs stand before those of the paths: up to the last that the author wrote.
    fn path_place(&self, body: &SelectBody) -> usize {
        (body.join_clauses.iter())
            .rposition(|join| !self.rules.tests.contains_key(&join.raw()))
            .map_or(0, |place| place + 1)
    }

    /// The input and the member behind the name after `in` of an `any(...)`, if it is a path.
    fn path_test(
        &self,
        ast: &Ast,
        test: NodeId,
        refused: &mut Vec<Arc<Diagnostic>>,
    ) -> Option<(String, String)> {
        let written = self.rules.tests.get(&test).map(|test| ast.get(*test));
        let source = match ast.node(test) {
            Node::AnyExpr(node) => &node.relation_name,
            Node::JoinClause(node) if written.is_some() => &node.target_relation_name,
            _ => return None,
        };
        if written.is_some_and(|written| written.relation_name != *source) {
            // A `let` of a relation, which is no path.
            return None;
        }
        let (input, name) = match source.split_once('.') {
            Some((input, name)) if self.inputs.contains_key(input) => (Some(input), name),
            Some((path, _)) => {
                refused.extend(chained(ast, test, source));
                return Some((path.to_owned(), String::new()));
            }
            None => (None, source.as_str()),
        };
        if name.contains('.') {
            refused.extend(chained(ast, test, source));
            return Some((name.to_owned(), String::new()));
        }
        let mut paths = (self.inputs.iter()).filter(|(binding, relation)| {
            input.is_none_or(|input| input == *binding)
                && matches!(self.member(relation, name), Some(Member::Path { .. }))
        });
        let first = paths.next()?.0.clone();
        let mut meanings = vec![format!("the path {first}.{name}")];
        meanings.extend(paths.map(|(binding, _)| format!("the path {binding}.{name}")));
        if input.is_none() && self.tested.contains(name) {
            meanings.push(format!("the relation {name}"));
        }
        if meanings.len() > 1 {
            refused.extend(ambiguous(ast, test, name, &meanings));
        }
        Some((first, name.to_owned()))
    }

    /// Whether a tree of the query reads a member: the `on` of an authored JOIN, or a clause,
    /// one of the [`late`] ones or not.
    fn member_names(
        &self,
        ast: &Ast,
        root: NodeId,
        (on, late): (bool, bool),
        test: Option<&str>,
        refused: &mut Vec<Arc<Diagnostic>>,
    ) -> bool {
        let scopes = Scopes::of(ast, root, Place::Row);
        let mut found = false;
        for node in _tree_nodes(ast, root) {
            let Some(parts) = parts_of(ast, node) else {
                continue;
            };
            if scopes.place(node, &parts[0]).is_none()
                || scopes.reads_output(node, &parts, (late, self.grouped), &self.outputs)
            {
                continue;
            }
            let meanings = self.meanings(ast, &scopes, node, &parts, test);
            let member = |meaning: &Meaning| match meaning {
                Meaning::Input(_, member) => *member,
                Meaning::Field(_) => false,
                Meaning::Path(_) | Meaning::Value(_) => true,
            };
            // An `on` reads no path, so a name that is also an input is that input there.
            if !meanings.iter().any(member) || on && !meanings.iter().all(member) {
                continue;
            }
            found = true;
            let name = parts.join(".");
            let texts: Vec<String> = meanings.iter().map(Meaning::text).collect();
            refused.extend(match &meanings[..] {
                [_, _, ..] => ambiguous(ast, node, &parts[0], &texts),
                _ if scopes.lists.contains(&node) => refusal(
                    ast,
                    node,
                    "PIE-S2909",
                    format!(
                        "{name} is no list of the row: only any(... for x in PATH) reads the rows of a \
                         path so, and an aggregate or a measure adds them up"
                    ),
                ),
                _ if on => refusal(
                    ast,
                    node,
                    "PIE-S2909",
                    format!(
                        "A JOIN's on reads fields only, and {name} reads a member; join that \
                         relation by name, or test it in where, a measure in having"
                    ),
                ),
                [Meaning::Path(path)] if parts.len() == 1 => refusal(
                    ast,
                    node,
                    "PIE-S2909",
                    format!("{path} is a path, not a value; read one of its fields"),
                ),
                _ => Vec::new(),
            });
        }
        found
    }

    /// Whether `name` is one of a `let` or a header parameter, which hides a member of that name where
    /// the name stands alone as a value. Before a dot and after the `in` of an `any(...)` stands no
    /// value, so a path is read there.
    fn hides_a_member(&self, name: &str) -> bool {
        self.lets.contains(name) || self.rules.parameters.contains(name)
    }

    /// What the first name of `parts` can mean in the query, in the order of its inputs.
    fn meanings(
        &self,
        ast: &Ast,
        scopes: &Scopes,
        node: NodeId,
        parts: &[String],
        test: Option<&str>,
    ) -> Vec<Meaning> {
        // A WHERE test may already stand in the ON of a SEMI or ANTI JOIN.
        let hidden = |input: &str| {
            test == Some(input)
                || scopes
                    .row(node, input)
                    .is_some_and(|row| ast.cast::<AnyExpr>(scopes.binders[row].2).is_some())
        };
        let first = &parts[0];
        // An input alone is its row, as a relationship takes it.
        if parts.len() == 1 && (self.hides_a_member(first) || self.inputs.contains_key(first)) {
            return Vec::new();
        }
        let mut found = Vec::new();
        if parts.len() > 1
            && let Some(relation) = self.inputs.get(first)
        {
            let member =
                !self.is_field(relation, &parts[1]) && self.member(relation, &parts[1]).is_some();
            found.push(Meaning::Input(first.clone(), member));
        }
        for (binding, relation) in &self.inputs {
            if parts.len() == 1 && hidden(binding) {
                continue;
            }
            if parts.len() == 1
                && (self.is_field(relation, first) || relation.is_empty() && binding == first)
            {
                found.push(Meaning::Field(format!("{binding}.{first}")));
                continue;
            }
            match self.member(relation, first) {
                Some(Member::Path { .. }) => {
                    found.push(Meaning::Path(format!("{binding}.{first}")));
                }
                Some(Member::Value { .. }) if parts.len() == 1 => {
                    found.push(Meaning::Value(format!("{binding}.{first}")));
                }
                _ => {}
            }
        }
        found
    }

    fn write(
        &mut self,
        ast: &mut Ast,
        body: &SelectBody,
        bindings: &[Id<LetBinding>],
        observer: &mut Option<OccurrenceObserver<'_>>,
    ) -> Lowered<SelectBody> {
        let mut next = body.clone();
        let shown = self.shown();
        // A key that is a dimension needs a `let`, as the author writes a computed key.
        let mut lifted: Vec<Id<LetBinding>> = Vec::new();
        for binding in bindings {
            let mut node = ast.get(*binding).clone();
            let key = self.keys.contains(&node.name);
            let place = if key { Place::Key } else { Place::Row };
            let value = self.expression(ast, node.expression.raw(), place, observer)?;
            node.expression = Expr::of(ast, value).unwrap_or(node.expression);
            node.name = self.written_let(&node.name);
            let written = ast.push(node);
            observe(ast, observer, binding.raw(), written.raw());
            lifted.push(written);
        }
        if let Some(clause) = body.where_clause {
            let id = self.expression(ast, clause.raw(), Place::Row, observer)?;
            next.where_clause = ast.cast(id);
        }
        if let Some(clause) = body.group_by_clause {
            let mut node = ast.get(clause).clone();
            for item in &mut node.items {
                let key: GroupByItem = ast.get(*item).clone();
                let written = key.key.raw();
                let value = self.expression(ast, written, Place::Key, observer)?;
                let key_expression = match Expr::of(ast, value) {
                    Some(Expr::NameExpr(id)) => NameOrDotted::NameExpr(id),
                    Some(Expr::DottedNameExpr(id)) => NameOrDotted::DottedNameExpr(id),
                    Some(computed) => {
                        let own = parts_of(ast, written).and_then(|mut parts| parts.pop());
                        let name = self.let_name(&own.unwrap_or_default());
                        if let Some(parts) = parts_of(ast, written) {
                            let at = key.span.clone();
                            let read = self.find(ast, &parts, &Row::Query, &at, Place::Key)?;
                            if let Some(Found::Value {
                                binding,
                                name: member,
                                ..
                            }) = read
                            {
                                let own = self.guarded.last().filter(|(site, _)| {
                                    (site.line, site.column) == (at.line, at.column)
                                });
                                let present = own.map_or_else(Vec::new, |own| own.1.clone());
                                (self.dimensions)
                                    .insert((binding, member), (name.clone(), present));
                            }
                        }
                        let at = key.span.clone();
                        lifted.push(ast.push(LetBinding {
                            span: at.clone(),
                            name: name.clone(),
                            expression: computed,
                        }));
                        let read = ast.push(NameExpr { span: at, name });
                        ast.note_written(read.raw(), written);
                        NameOrDotted::NameExpr(read)
                    }
                    None => key.key,
                };
                *item = ast.push(GroupByItem {
                    key: key_expression,
                    ..key
                });
            }
            next.group_by_clause = Some(ast.push(node));
        }
        for item in &mut next.select_items {
            let node: SelectItem = ast.get(*item).clone();
            let written =
                parts_of(ast, node.expression.raw()).and_then(|parts| parts.last().cloned());
            self.output = node.alias.clone().or_else(|| written.clone());
            let first = self.measures.len();
            let value = self.expression(ast, node.expression.raw(), shown, observer)?;
            if written.is_some()
                && let [read] = &mut self.measures[first..]
            {
                read.selected = true;
            }
            let changed = SelectItem {
                alias: node.alias.clone().or(written),
                expression: Expr::of(ast, value).unwrap_or(node.expression),
                ..node
            };
            *item = ast.push(changed);
        }
        self.output = None;
        macro_rules! clause {
            ($field:ident) => {
                if let Some(clause) = body.$field {
                    let id = self.rewritten(ast, clause.raw(), shown, observer, true)?;
                    next.$field = ast.cast(id);
                }
            };
        }
        clause!(satisfying_clause);
        clause!(qualify_clause);
        for window in &mut next.named_windows {
            let id = self.expression(ast, window.raw(), shown, observer)?;
            *window = ast.cast(id).unwrap_or(*window);
        }
        if let Some(clause) = body.order_by_clause {
            let unknown = self.unknown.len();
            let id = self.rewritten(ast, clause.raw(), shown, observer, true)?;
            next.order_by_clause = ast.cast(id);
            if self.grouped {
                // It reads outputs alone, and is refused for any other name.
                self.unknown.truncate(unknown);
            }
        }
        // They read no `let`, and one of the author may read them.
        lifted.splice(0..0, self.values.drain(..));
        if !lifted.is_empty() {
            let at = body.let_clause.map_or_else(
                || ast.get(lifted[0]).span.clone(),
                |clause| ast.get(clause).span.clone(),
            );
            next.let_clause = Some(ast.push(LetClause {
                span: at,
                bindings: lifted,
            }));
        }
        // Each `any(...)` behind the last JOIN that became one reads the row with its paths.
        let place = self.path_place(body);
        for position in place..next.join_clauses.len() {
            next.join_clauses[position] =
                self.lowered_test(ast, body.join_clauses[position], observer)?;
        }
        next.join_clauses
            .splice(place..place, self.joins.iter().copied());
        for item in &mut next.select_items {
            *item = self.without_generators(ast, *item, observer)?;
        }
        self.keep_outputs(ast, &mut next, observer);
        Ok(next)
    }

    /// `item` with each test of the rows of a group as one over JOIN rows, where a path is joined or
    /// a member stands for the field that a `sum` adds.
    fn without_generators(
        &mut self,
        ast: &mut Ast,
        item: Id<SelectItem>,
        observer: &mut Option<OccurrenceObserver<'_>>,
    ) -> Lowered<Id<SelectItem>> {
        let mut refused = Vec::new();
        let mut watch = |ast: &Ast, before: NodeId, after: NodeId| {
            observe(ast, observer, before, after);
        };
        let written = _rebuild(
            ast,
            item.raw(),
            &mut |ast, _, after| {
                let Some((call, generator)) = group_call(ast, after) else {
                    return after;
                };
                let added = ast.get(generator).body;
                if self.joins.is_empty()
                    && matches!(
                        added,
                        Expr::LiteralExpr(_) | Expr::NameExpr(_) | Expr::DottedNameExpr(_)
                    )
                {
                    return after;
                }
                let name = callee_name(ast, call);
                if GROUP_TEST_AGGREGATE_NAMES.contains(&&*name) {
                    // The query is read again where a measure has one, which stands over JOIN rows.
                    if !self.joins.is_empty() && !self.group_test {
                        let own = self
                            .inputs
                            .values()
                            .next()
                            .filter(|_| self.inputs.len() == 1);
                        let way = own.map_or_else(
                            || "join in one query, then group it in another that reads it with `from`".to_owned(),
                            |relation| {
                                let relation = own_name(relation);
                                format!("define it as a measure in a model of {relation} and read that")
                            },
                        );
                        refused.push(joined_test_diagnostic(ast, call, generator, &way));
                    }
                    return after;
                }
                sum_in_argument(ast, call, self.rules.occurrences).raw()
            },
            Some(&mut watch),
        );
        if refused.is_empty() {
            Ok(ast.cast(written).unwrap_or(item))
        } else {
            Err(refused)
        }
    }

    /// Refuses the names that only the JOIN of a path has: the author wrote no input with them.
    fn known_names(&self) -> Lowered<()> {
        let mut refused = Vec::new();
        for (at, name) in &self.unknown {
            let mut paths = self.paths.values();
            if let Some(path) = paths.find(|path| self.is_field(&path.relation, name)) {
                let way = format!("{}.{}.{name}", path.from, path.path.join("."));
                let message = format!("Unknown field: {name}; write {way}");
                refused.extend(refusal_at(at, "PIE-S2102", message));
            }
        }
        if refused.is_empty() {
            Ok(())
        } else {
            Err(refused)
        }
    }

    /// The name that the `let` `name` of the author has in the query that is written. One that takes the
    /// name of an input or of its field keeps it, and is refused as without a read of a member
    /// (PIE-S2329).
    fn written_let(&self, name: &str) -> String {
        let taken = |(binding, relation): (&String, &String)| {
            binding == name || self.is_field(relation, name)
        };
        if self.inputs.iter().any(taken) {
            name.to_owned()
        } else {
            format!("{LET}{name}")
        }
    }

    /// The name of a `let` that the reader writes for `name`; a message shows it without the prefix.
    fn let_name(&mut self, name: &str) -> String {
        let own = format!("{LET}{name}");
        let mut number = 0;
        let mut found = own.clone();
        while !self.written.insert(found.clone()) {
            number += 1;
            found = format!("{own} {number}");
        }
        found
    }

    /// A `let` of the query with the value `computed`, which reads no other one.
    fn lifted(&mut self, ast: &mut Ast, name: &str, computed: Expr, at: &Span) -> String {
        let name = self.let_name(name);
        self.values.push(ast.push(LetBinding {
            span: self.copy_of(at),
            name: name.clone(),
            expression: computed,
        }));
        name
    }

    /// A name in `order by`, `qualify` and a window reads an output first, but a JOIN of a path can
    /// bring in a field of that name, of which the author knows nothing: the value of the output
    /// stands there then. A window's output has no such value and stays, as does an `order by` of
    /// groups, which reads outputs alone.
    fn keep_outputs(
        &self,
        ast: &mut Ast,
        next: &mut SelectBody,
        observer: &mut Option<OccurrenceObserver<'_>>,
    ) {
        let hidden =
            |name: &str| (self.paths.values()).any(|path| self.is_field(&path.relation, name));
        // One that the author's own inputs have too is his to tell apart, but for the output that
        // shows it.
        let own = |ast: &Ast, name: &str, value: Expr| {
            let mut read = parts_of(ast, value.raw()).into_iter().flatten();
            read.next_back().is_some_and(|field| field == name)
                || !(self.inputs.values()).any(|relation| self.is_field(relation, name))
        };
        let values: HashMap<String, Expr> = (next.select_items.iter())
            .filter_map(|item| {
                let item = ast.get(*item);
                let name = item.alias.as_ref().filter(|name| hidden(name))?;
                let windows = _tree_nodes(ast, item.expression.raw())
                    .into_iter()
                    .any(|node| ast.cast::<WindowExpr>(node).is_some());
                (!windows && own(ast, name, item.expression))
                    .then(|| (name.clone(), item.expression))
            })
            .collect();
        if values.is_empty() {
            return;
        }
        let mut kept = |ast: &mut Ast, root: NodeId, late: bool| -> NodeId {
            let scopes = Scopes::of(ast, root, Place::Row);
            let mut watch = |ast: &Ast, before: NodeId, after: NodeId| {
                observe(ast, observer, before, after);
            };
            _rebuild(
                ast,
                root,
                &mut |ast, before, after| {
                    let Some(name) = ast.cast::<NameExpr>(before) else {
                        return after;
                    };
                    let name = ast.get(name).name.clone();
                    match values.get(&name) {
                        Some(value)
                            if (late || scopes.windowed.contains(&before))
                                && scopes.place(before, &name).is_some() =>
                        {
                            name_again(ast, *value).raw()
                        }
                        _ => after,
                    }
                },
                Some(&mut watch),
            )
        };
        for item in &mut next.select_items {
            let id = kept(ast, item.raw(), false);
            *item = ast.cast(id).unwrap_or(*item);
        }
        for window in &mut next.named_windows {
            let id = kept(ast, window.raw(), true);
            *window = ast.cast(id).unwrap_or(*window);
        }
        if let Some(clause) = next.qualify_clause {
            let id = kept(ast, clause.raw(), true);
            next.qualify_clause = ast.cast(id);
        }
        if let Some(clause) = next.order_by_clause.filter(|_| !self.grouped) {
            let id = kept(ast, clause.raw(), true);
            next.order_by_clause = ast.cast(id);
        }
    }

    /// The aggregates that the query writes: those that count its rows, each with a field of these,
    /// those of its inputs and of the paths that more than a measure reads, and the others.
    fn aggregates(
        &mut self,
        ast: &mut Ast,
        clauses: &[NodeId],
        bindings: &[Id<LetBinding>],
    ) -> (Vec<RowCount>, Vec<Span>) {
        let lets: HashMap<String, Expr> = (bindings.iter())
            .map(|binding| ast.get(*binding))
            .map(|binding| (binding.name.clone(), binding.expression))
            .collect();
        let mut nodes: IndexSet<NodeId> = IndexSet::new();
        let mut windowed = HashSet::new();
        for node in clauses.iter().flat_map(|clause| _tree_nodes(ast, *clause)) {
            if let Some(window) = ast.cast::<WindowExpr>(node) {
                windowed.insert(ast.get(window).call.raw());
            }
            nodes.insert(node);
        }
        let mut found: Vec<(Span, String, Vec<CallKey>)> = Vec::new();
        let mut others = Vec::new();
        for node in nodes {
            let Some(call) = ast
                .cast::<CallExpr>(node)
                .filter(|call| semantic_aggregate_call_name(ast, Expr::CallExpr(*call)).is_some())
            else {
                continue;
            };
            let at = ast.get(call).span.clone();
            // A check adds one that has no place in the text, so that its query has groups.
            if (at.line, at.column) == (at.end_line, at.end_column) {
                continue;
            }
            // A window over groups adds up no row.
            if windowed.contains(&node) || !counts_rows(ast, call, &lets, &self.texts) {
                others.push(at);
                continue;
            }
            let argument = ast.get(call).arguments.is_empty();
            let dots = if argument { "" } else { "..." };
            let text = format!("{}({dots})", callee_name(ast, call));
            let read = names_below(ast, node, &lets);
            let read = read.into_iter().map(|node| call_key(span(ast, node)));
            found.push((at, text, read.collect()));
        }
        let Some((at, ..)) = found.first().cloned() else {
            return (Vec::new(), others);
        };
        let read: Vec<(String, String)> = (self.inputs.iter())
            .map(|(binding, relation)| (binding.clone(), relation.clone()))
            .chain(
                (self.paths.values())
                    .filter(|path| !QueryReads::of_measures_alone(path))
                    .map(|path| (path.binding.clone(), path.relation.clone())),
            )
            .collect();
        let mut rows: Option<Expr> = None;
        for (binding, relation) in read {
            let field = self.row(ast, &binding, &relation, &at).fields;
            rows = Some(match rows {
                None => field,
                Some(left) => Expr::BinaryExpr(ast.push(BinaryExpr {
                    span: at.clone(),
                    operator: "+".to_owned(),
                    left,
                    right: field,
                })),
            });
        }
        let Some(fields) = rows else {
            return (Vec::new(), others);
        };
        let rows = RowsRead {
            fields,
            present: false,
            free: false,
        };
        let counts = (found.into_iter())
            .map(|(span, text, read)| RowCount {
                span,
                text,
                rows,
                own: (self.paths.values())
                    .filter(|path| {
                        let mut reads = path.reads.iter();
                        reads.any(|(at, ..)| read.contains(&call_key(at)))
                    })
                    .map(|path| path.binding.clone())
                    .collect(),
            })
            .collect();
        (counts, others)
    }

    /// [`QueryReads::joinless`] and [`QueryReads::over_paths`] of `next`, which `body` is now.
    fn joinless(
        &self,
        ast: &Ast,
        body: &SelectBody,
        next: &SelectBody,
    ) -> (BTreeSet<CallKey>, BTreeSet<CallKey>) {
        let (mut joinless, mut over_paths) = (BTreeSet::new(), BTreeSet::new());
        let alone = self.paths.values().all(QueryReads::of_measures_alone);
        if self.joins.is_empty() || !body.join_clauses.is_empty() || !alone {
            return (joinless, over_paths);
        }
        let lets: HashMap<String, Expr> = (next.let_clause.iter())
            .flat_map(|clause| &ast.get(*clause).bindings)
            .map(|binding| ast.get(*binding))
            .map(|binding| (binding.name.clone(), binding.expression))
            .collect();
        let bindings: HashSet<&str> = self.paths.values().map(|path| &*path.binding).collect();
        for node in clauses(next)
            .into_iter()
            .flat_map(|clause| _tree_nodes(ast, clause))
        {
            let Some(call) = ast.cast::<CallExpr>(node) else {
                continue;
            };
            let Some(name) = semantic_aggregate_call_name(ast, Expr::CallExpr(call)) else {
                continue;
            };
            let mut read = names_below(ast, node, &lets).into_iter();
            let key = call_key(&ast.get(call).span);
            if read.any(|node| {
                parts_of(ast, node).is_some_and(|parts| bindings.contains(parts[0].as_str()))
            }) {
                over_paths.insert(key);
            } else if ORDERED_VALUE_AGGREGATE_NAMES.contains(&name.as_str()) {
                joinless.insert(key);
            }
        }
        if joinless.is_empty() {
            over_paths.clear();
        }
        (joinless, over_paths)
    }

    /// The row at `binding`.
    fn row(&mut self, ast: &mut Ast, binding: &str, relation: &str, at: &Span) -> RowsRead {
        let known = self.present_field(ast, binding, relation);
        let present = known.is_some();
        let first = || self.relation(ast, relation).fields.keys().next().cloned();
        let field = known.or_else(first).unwrap_or_else(|| binding.to_owned());
        RowsRead {
            fields: self.field(ast, binding.to_owned(), field, at),
            present,
            free: false,
        }
    }

    /// A field at `binding` that is None only where a JOIN found no row.
    fn present_field(&mut self, ast: &mut Ast, binding: &str, relation: &str) -> Option<String> {
        let found = self.relation(ast, relation);
        let mut fields = found.fields.iter();
        (fields
            .find(|(_, known)| known.never_none)
            .map(|(name, _)| name.clone()))
        .or_else(|| self.matched.get(binding).cloned())
    }

    /// A SEMI or ANTI JOIN of an `any(...)`, whose relation may be a path.
    fn lowered_test(
        &mut self,
        ast: &mut Ast,
        join: Id<JoinClause>,
        observer: &mut Option<OccurrenceObserver<'_>>,
    ) -> Lowered<Id<JoinClause>> {
        let mut node = ast.get(join).clone();
        let Some(on) = node.on_clause else {
            return Ok(join);
        };
        let written = ast.get(on).expression;
        let binding = node.target_binding_name.clone();
        let relation = self.tested_relation(ast, join.raw());
        self.tested_row = (self.rules.tests.get(&join.raw())).map(|test| TestedRow {
            test: join.raw(),
            name: ast.get(*test).binding_name.clone(),
            binding: binding.clone(),
            relation,
        });
        let test = self.expression(ast, written.raw(), Place::Test, observer);
        self.tested_row = None;
        let mut test = test?;
        let at = (self.rules.tests.get(&join.raw())).map_or_else(
            || node.span.clone(),
            |test| ast.get(*test).relation_span.clone(),
        );
        if let Some((relation, matches)) = self.path_rows(ast, join.raw(), &binding, &at)? {
            node.target_relation_name = relation;
            test = conjunction(ast, matches, test);
        }
        node.on_clause = Some(ast.push(JoinOnClause {
            span: ast.get(on).span.clone(),
            expression: Expr::of(ast, test).unwrap_or(written),
        }));
        let next = ast.push(node);
        if let Some(written) = ast.written(join.raw()) {
            ast.note_written(next.raw(), written);
        }
        observe(ast, observer, join.raw(), next.raw());
        Ok(next)
    }

    /// The relation, as [`Relations`] finds it, whose rows the `any(...)` or its JOIN `test` reads.
    fn tested_relation(&mut self, ast: &mut Ast, test: NodeId) -> String {
        let path =
            (self.path_test(ast, test, &mut Vec::new())).and_then(|(input, name)| {
                match self.member(self.inputs.get(&input)?, &name)? {
                    Member::Path { relation, .. } => Some(relation.clone()),
                    Member::Value { .. } => None,
                }
            });
        let named = || match ast.node(test) {
            Node::AnyExpr(node) => node.relation_name.clone(),
            Node::JoinClause(node) => node.target_relation_name.clone(),
            _ => String::new(),
        };
        let relation = path.unwrap_or_else(named);
        self.relation(ast, &relation);
        relation
    }

    /// The relation behind the path that the `any(...)` `test` names, and the condition that a row
    /// of it, at `binding`, is one that the path reaches.
    fn path_rows(
        &mut self,
        ast: &mut Ast,
        test: NodeId,
        binding: &str,
        at: &Span,
    ) -> Lowered<Option<(String, Expr)>> {
        let mut refused = Vec::new();
        let found = self.path_test(ast, test, &mut refused);
        if !refused.is_empty() {
            return Err(refused);
        }
        let Some((input, name)) = found else {
            return Ok(None);
        };
        let relation = self.inputs.get(&input).cloned().unwrap_or_default();
        let Some(Member::Path {
            own,
            relation: reached,
            target,
            predicate,
        }) = self.member(&relation, &name).cloned()
        else {
            return Ok(None);
        };
        self.relation(ast, &reached);
        let row = Row::Member {
            own: &own,
            binding: &input,
            relation: &relation,
            other: Some((&name, binding, &reached)),
        };
        let matches = self.member_text(ast, predicate, &row, at, Place::Test, None)?;
        self.sites.push(at.clone());
        Ok(Some((target, matches)))
    }

    fn expression(
        &mut self,
        ast: &mut Ast,
        root: NodeId,
        place: Place,
        observer: &mut Option<OccurrenceObserver<'_>>,
    ) -> Lowered<NodeId> {
        self.rewritten(ast, root, place, observer, false)
    }

    /// `root`, a clause or an expression of the query, without its reads of members, each field
    /// with its input's name: a path's relation may have a field of the same name.
    fn rewritten(
        &mut self,
        ast: &mut Ast,
        root: NodeId,
        place: Place,
        observer: &mut Option<OccurrenceObserver<'_>>,
        late: bool,
    ) -> Lowered<NodeId> {
        let scopes = Scopes::of(ast, root, place);
        let rows = self.rows_of_tests(ast, &scopes);
        let mut failed = None;
        // A comparison chain holds its inner operand twice, as one node.
        let mut done: HashMap<NodeId, NodeId> = HashMap::new();
        let mut watch = |ast: &Ast, before: NodeId, after: NodeId| {
            if let Some(observer) = observer.as_mut() {
                observer(ast, before, after);
            }
        };
        let result = _rebuild(
            ast,
            root,
            &mut |ast, before, after| {
                if failed.is_some() {
                    return after;
                }
                if let Some(done) = done.get(&before) {
                    return *done;
                }
                let next = if let Some(any) = ast.cast::<AnyExpr>(after) {
                    let row = rows.values().find(|row| row.test == before);
                    let name = row.map(|row| row.binding.clone());
                    self.any_over_path(ast, before, any, name)
                } else if let Some(parts) = parts_of(ast, before) {
                    let late = (late, self.grouped);
                    let next = if let Some(row) = scopes.row(before, &parts[0]) {
                        match rows.get(&row) {
                            Some(row) => self.of_row_itself(ast, before, &parts, row),
                            None => Ok(after),
                        }
                    } else if scopes.reads_output(before, &parts, late, &self.outputs) {
                        Ok(after)
                    } else {
                        let place = scopes
                            .places
                            .get(&before)
                            .map_or(place, |(place, _)| *place);
                        let around = (scopes.around(before)).filter_map(|row| rows.get(&row));
                        let around: Vec<&TestedRow> = around.collect();
                        let windowed = scopes.windowed.contains(&before);
                        match self.of_tested_row(ast, before, &parts, &around, place, windowed) {
                            Some(next) => next,
                            None => self.name(ast, before, &parts, place, windowed),
                        }
                    };
                    // A measure can be the argument of a def, including
                    // inside a total. Check the expression replacing its name.
                    next.map(|next| _scalar_contracts(ast, before, next))
                        .inspect(|next| {
                            done.insert(before, *next);
                        })
                } else if let Some(call) = ast.cast::<CallExpr>(after)
                    && let Some(part) = callee_name(ast, call).strip_prefix("$part")
                {
                    self.project_measure(ast, call, part)
                } else {
                    Ok(_scalar_contracts(ast, before, after))
                };
                next.unwrap_or_else(|refused| {
                    failed = Some(refused);
                    after
                })
            },
            Some(&mut watch),
        );
        self.texts
            .extend(done.into_iter().filter(|(before, after)| before != after));
        failed.map_or(Ok(result), Err)
    }

    /// The rows of the `any(...)`s of a tree, by the places of their binders in `scopes`.
    fn rows_of_tests(&mut self, ast: &mut Ast, scopes: &Scopes) -> HashMap<usize, TestedRow> {
        let mut found = HashMap::new();
        for (place, (name, _, test)) in scopes.binders.iter().enumerate().skip(1) {
            let (Some(name), Some(_)) = (name, ast.cast::<AnyExpr>(*test)) else {
                continue;
            };
            // The fields of the input are written beside those of the row.
            let binding = if self.inputs.contains_key(name) {
                format!("{ROW}{name}")
            } else {
                name.clone()
            };
            let relation = self.tested_relation(ast, *test);
            let row = TestedRow {
                test: *test,
                name: name.clone(),
                binding,
                relation,
            };
            found.insert(place, row);
        }
        found
    }

    /// What replaces `parts`, a name of `row` itself.
    fn of_row_itself(
        &self,
        ast: &mut Ast,
        node: NodeId,
        parts: &[String],
        row: &TestedRow,
    ) -> Lowered<NodeId> {
        if let Some(name) = parts.get(1)
            && !self.is_field(&row.relation, name)
            && self.member(&row.relation, name).is_some()
        {
            let message = format!(
                "The row of any(...) has the fields of its relation alone, and {} is a member of \
                 its model; write what it computes",
                parts.join(".")
            );
            return Err(refusal(ast, node, "PIE-S2909", message));
        }
        if row.binding == parts[0] {
            return Ok(node);
        }
        Ok(row_name(ast, node, parts, &row.binding))
    }

    /// What replaces a bare name in an `any(...)` whose row has the field or hides an input.
    fn of_tested_row(
        &mut self,
        ast: &mut Ast,
        node: NodeId,
        parts: &[String],
        around: &[&TestedRow],
        place: Place,
        windowed: bool,
    ) -> Option<Lowered<NodeId>> {
        let [name] = parts else {
            return None;
        };
        if self.hides_a_member(name) || self.tested_row.is_none() && around.is_empty() {
            return None;
        }
        // A row hides both outer rows and the input of its name, even if it lacks the field.
        let mut hidden = HashSet::new();
        let mut rows: Vec<_> = around
            .iter()
            .copied()
            .chain(self.tested_row.iter())
            .filter(|row| hidden.insert(&row.name))
            .filter(|row| self.is_field(&row.relation, name))
            .collect();
        rows.reverse(); // Keep the outermost row first in diagnostics.
        let has = |relation: &String| {
            self.is_field(relation, name) || self.member(relation, name).is_some()
        };
        let mut inputs = self.inputs.iter().filter(|(_, relation)| has(relation));
        let visible: Vec<_> = inputs
            .clone()
            .filter(|(input, _)| !hidden.contains(input))
            .collect();
        if rows.is_empty() {
            let (input, _) = inputs.find(|(input, _)| hidden.contains(input))?;
            if let [(binding, _)] = visible.as_slice() {
                let qualified = [(*binding).clone(), name.clone()];
                return Some(self.name(ast, node, &qualified, place, windowed));
            }
            if visible.is_empty() {
                let message = format!(
                    "Unknown or unavailable field in ANY predicate: {name}; the row {input} hides the \
                     input {input}: give the row another name to read {input}.{name}"
                );
                return Some(Err(refusal(ast, node, "PIE-S2102", message)));
            }
        } else if let [row] = rows.as_slice()
            && visible.is_empty()
        {
            // A path may bring in a field of that name too.
            let binding = &row.binding;
            return Some(Ok(row_name(
                ast,
                node,
                &[binding.clone(), name.clone()],
                binding,
            )));
        }
        let mut owners: Vec<String> = visible
            .iter()
            .map(|(input, _)| format!("{input}.{name}"))
            .collect();
        owners.extend(rows.iter().map(|row| format!("{}.{name}", row.name)));
        let message = unread_field_message(name, &owners);
        Some(Err(refusal(ast, node, "PIE-S2102", message)))
    }

    fn any_over_path(
        &mut self,
        ast: &mut Ast,
        written: NodeId,
        any: Id<AnyExpr>,
        name: Option<String>,
    ) -> Lowered<NodeId> {
        let mut node = ast.get(any).clone();
        let binding = name.unwrap_or_else(|| node.binding_name.clone());
        let at = node.relation_span.clone();
        let rows = self.path_rows(ast, written, &binding, &at)?;
        if rows.is_none() && node.binding_name == binding {
            return Ok(any.raw());
        }
        node.binding_name = binding;
        if let Some((relation, matches)) = rows {
            let test = conjunction(ast, matches, node.predicate.raw());
            node.relation_name = relation;
            node.predicate = Expr::of(ast, test).unwrap_or(node.predicate);
        }
        Ok(ast.push(node).raw())
    }

    /// What replaces a name that the query reads.
    fn name(
        &mut self,
        ast: &mut Ast,
        node: NodeId,
        parts: &[String],
        place: Place,
        windowed: bool,
    ) -> Lowered<NodeId> {
        let at = span(ast, node).clone();
        let lifted = |ast: &mut Ast, name: String| {
            let read = ast.push(NameExpr {
                span: at.clone(),
                name,
            });
            ast.note_written(read.raw(), node);
            Ok(read.raw())
        };
        if parts.len() == 1 && self.lets.contains(&parts[0]) {
            let name = self.written_let(&parts[0]);
            return lifted(ast, name);
        }
        if parts.len() == 1
            && self.rules.parameters.contains(&parts[0])
            && !self.inputs.contains_key(&parts[0])
        {
            return Ok(node);
        }
        // The row of a table function goes by its name alone, which a field of a path can have too.
        if let [name] = parts
            && self.inputs.get(name).is_some_and(String::is_empty)
        {
            let field = self.field(ast, name.clone(), name.clone(), &at);
            ast.note_written(field.raw(), node);
            return Ok(field.raw());
        }
        self.text = parts.join(".");
        // A member of its own for an aggregate has the text of the one that the author reads.
        if self.text.contains('$')
            && let Some(read) = ast.written(node).and_then(|read| parts_of(ast, read))
        {
            self.text = read.join(".");
        }
        let Some(found) = self.find(ast, parts, &Row::Query, &at, place)? else {
            if let [name] = parts
                && !self.inputs.contains_key(name)
                && !self.rules.parameters.contains(name)
                && !(self.inputs.values()).any(|relation| self.is_field(relation, name))
            {
                self.unknown.push((at, name.clone()));
            }
            return Ok(node);
        };
        if parts.len() > 2 || matches!(found, Found::Value { .. }) || self.starts_a_path(parts) {
            self.sites.push(at.clone());
        }
        if let (Found::Value { binding, name, .. }, Place::Row | Place::Key) = (&found, place)
            && let Some((name, present)) = self
                .dimensions
                .get(&(binding.clone(), name.clone()))
                .cloned()
        {
            if !present.is_empty() {
                self.guarded.push((at.clone(), present));
            }
            return lifted(ast, name);
        }
        let read = Some(parts.join("."));
        let measures = self.measures.len();
        let dimension = match &found {
            Found::Value { binding, name, .. } => Some((binding.clone(), name.clone())),
            Found::Field(..) => None,
        };
        let written = self.found(ast, found, &at, place, read)?.raw();
        let present = std::mem::take(&mut self.present);
        // A window reads a computed value from a `let`, as the author writes one.
        if let (Some(dimension), true, Some(value)) = (
            dimension,
            windowed && !self.grouped && self.measures.len() == measures,
            Expr::of(ast, written).filter(|_| parts_of(ast, written).is_none()),
        ) {
            let name = self.lifted(ast, &dimension.1, value, &at);
            (self.dimensions).insert(dimension, (name.clone(), present.clone()));
            if !present.is_empty() {
                self.guarded.push((at.clone(), present));
            }
            return lifted(ast, name);
        }
        if !present.is_empty() {
            self.guarded.push((at.clone(), present));
        }
        // What stands for the read has its place, where a reader of types looks for it.
        let copied = span(ast, written).clone();
        let written = ast.replace_span(written, at.clone()).unwrap_or(written);
        for call in self
            .measures
            .last_mut()
            .into_iter()
            .flat_map(|read| &mut read.calls)
        {
            if call.span == copied {
                call.span.clone_from(&at);
            }
        }
        ast.note_written(written, node);
        Ok(written)
    }

    /// Whether the first name of `parts` is a path of an input.
    fn starts_a_path(&self, parts: &[String]) -> bool {
        parts.len() == 2 && !self.inputs.contains_key(&parts[0])
    }

    fn found(
        &mut self,
        ast: &mut Ast,
        found: Found,
        at: &Span,
        place: Place,
        read: Option<String>,
    ) -> Lowered<Expr> {
        match found {
            Found::Field(binding, field) => Ok(self.field(ast, binding, field, at)),
            Found::Value {
                binding,
                relation,
                name,
                own,
                value,
            } => {
                let row = Row::Member {
                    own: &own,
                    binding: &binding,
                    relation: &relation,
                    other: None,
                };
                let mut calls = Vec::new();
                let aggregate = semantic_aggregate_call_name(ast, value);
                self.enter(ast, (&relation, &name), value, at)?;
                let value = self.member_text(ast, value, &row, at, place, Some(&mut calls))?;
                self.within.pop();
                if calls.is_empty() {
                    return self.of_row(ast, value, (&binding, &relation), at);
                }
                if read.is_some() {
                    rollups::roles(ast, value, &mut calls);
                }
                let place = || self.copy_of(at);
                let value = none_over_zero(ast, value, &contains_semantic_aggregate, &place);
                if let Some(text) = read.filter(|_| !calls.is_empty()) {
                    for path in self.paths.values_mut() {
                        for (_, place, _) in path.reads.iter_mut().filter(|read| read.0 == *at) {
                            *place = Place::Measure;
                        }
                    }
                    let way = self.paths.values().find(|path| path.binding == binding);
                    let (from, path) = way.map_or_else(
                        || (binding.clone(), Vec::new()),
                        |way| (way.from.clone(), way.path.clone()),
                    );
                    let of = self.relation(ast, &relation);
                    self.measures.push(MeasureRead {
                        name,
                        model: of.model.clone(),
                        from,
                        path,
                        text,
                        site: at.clone(),
                        output: self.output.clone(),
                        aggregate,
                        calls,
                        part: None,
                        selected: false,
                    });
                }
                Ok(value)
            }
        }
    }

    /// Whether `value` is None wherever the row at `binding` is missing, and with it each row that a
    /// path reaches from there.
    fn goes_with(&self, ast: &Ast, value: Expr, binding: &str) -> bool {
        is_none_without(ast, value, &|row| {
            let mut row = row;
            while row != binding {
                match self.paths.values().find(|path| path.binding == row) {
                    Some(path) => row = &path.source,
                    None => return false,
                }
            }
            true
        })
    }

    /// The dimension `value` of the row at `binding`, which is None where a JOIN found no row,
    /// whatever it makes of fields that are None.
    fn of_row(
        &mut self,
        ast: &mut Ast,
        value: Expr,
        (binding, relation): (&str, &str),
        at: &Span,
    ) -> Lowered<Expr> {
        if !self.missing.contains(binding) || self.goes_with(ast, value, binding) {
            return Ok(value);
        }
        let present = self.present(ast, binding, relation, at)?;
        let condition = Expr::IsNullExpr(ast.push(IsNullExpr {
            span: self.copy_of(at),
            value: present,
            negated: true,
        }));
        let when_false = self.literal(ast, LiteralValue::None, at);
        Ok(Expr::ConditionalExpr(ast.push(ConditionalExpr {
            span: self.copy_of(at),
            when_true: value,
            condition,
            when_false,
        })))
    }

    /// Counts the text `value` of a member, which stands within the ones around it. One that reads
    /// itself is an error of its model.
    fn enter(
        &mut self,
        ast: &mut Ast,
        (relation, name): (&str, &str),
        value: Expr,
        at: &Span,
    ) -> Lowered<()> {
        let member = (
            self.relation(ast, relation).declared.clone(),
            name.to_owned(),
        );
        if self.within.contains(&member) {
            return Err(Vec::new());
        }
        let size = _measure(ast, value);
        if self.within.is_empty() {
            self.nodes = 0;
        }
        self.nodes += size.nodes;
        if !_expands(self.rules.expanded, size.nodes) {
            return Err(vec![_total_diagnostic(
                ast,
                &format!("member {name}"),
                at.clone(),
            )]);
        }
        let depth = i64::try_from(self.within.len()).unwrap_or(i64::MAX);
        if self.nodes > _MAX_EXPANSION_NODES || depth >= _MAX_EXPANSION_DEPTH {
            let subject = format!("member {name}");
            return Err(vec![_size_diagnostic(
                ast,
                &subject,
                self.nodes,
                size.depth.max(depth),
                at.clone(),
            )]);
        }
        self.within.push(member);
        Ok(())
    }

    fn field(&self, ast: &mut Ast, binding: String, field: String, at: &Span) -> Expr {
        let span = self.copy_of(at);
        let parts = vec![binding, field];
        Expr::DottedNameExpr(ast.push(DottedNameExpr { span, parts }))
    }

    /// The next copy of the text at `at`.
    fn copy_of(&self, at: &Span) -> Span {
        let occurrence = self.rules.occurrences.get();
        self.rules.occurrences.set(occurrence + 1);
        Span {
            occurrence,
            ..at.clone()
        }
    }

    /// What `parts` name in `row`, each path on the way joined; `None` where nothing of a model.
    fn find(
        &mut self,
        ast: &mut Ast,
        parts: &[String],
        row: &Row<'_>,
        at: &Span,
        place: Place,
    ) -> Lowered<Option<Found>> {
        let (binding, relation, rest) = match row {
            Row::Query => {
                if parts.len() > 1
                    && let Some(relation) = self.inputs.get(&parts[0])
                {
                    (parts[0].clone(), relation.clone(), &parts[1..])
                } else {
                    let has = |relation: &String| {
                        self.is_field(relation, &parts[0]) && parts.len() == 1
                            || self.member(relation, &parts[0]).is_some()
                    };
                    let mut owners = self.inputs.iter().filter(|(_, relation)| has(relation));
                    match (owners.next(), owners.next()) {
                        (Some((binding, relation)), None) => {
                            (binding.clone(), relation.clone(), parts)
                        }
                        // Two fields of one name: PIE-S2335 at the name as it stands.
                        _ => return Ok(None),
                    }
                }
            }
            Row::Member {
                own,
                binding,
                relation,
                other,
            } => {
                let mine = parts.len() > 1 && parts[0] == *own;
                let (binding, relation, rest) = match other {
                    Some((name, binding, relation)) if parts.len() > 1 && parts[0] == *name => {
                        ((*binding).to_owned(), (*relation).to_owned(), &parts[1..])
                    }
                    Some((_, binding, relation))
                        if parts.len() == 1 && self.is_field(relation, &parts[0]) =>
                    {
                        ((*binding).to_owned(), (*relation).to_owned(), parts)
                    }
                    _ => (
                        (*binding).to_owned(),
                        (*relation).to_owned(),
                        if mine { &parts[1..] } else { parts },
                    ),
                };
                // The `on` of a path reads fields alone: a member there is an error of the model, and
                // a path there would join itself without end.
                if other.is_some() && self.member(&relation, &rest[0]).is_some() {
                    return Err(Vec::new());
                }
                (binding, relation, rest)
            }
        };
        self.walk(ast, binding, relation, rest, at, place)
    }

    fn walk(
        &mut self,
        ast: &mut Ast,
        mut binding: String,
        mut relation: String,
        parts: &[String],
        at: &Span,
        place: Place,
    ) -> Lowered<Option<Found>> {
        let Some((last, steps)) = parts.split_last() else {
            return Ok(None);
        };
        // A name that the last relation does not have joins nothing and stays as it is.
        let mut reached = relation.clone();
        for step in steps {
            let Some(Member::Path { relation, .. }) = self.member(&reached, step) else {
                return Ok(None);
            };
            reached = relation.clone();
            self.relation(ast, &reached);
        }
        if !self.is_field(&reached, last)
            && !matches!(self.member(&reached, last), Some(Member::Value { .. }))
        {
            return Ok(None);
        }
        for step in steps {
            let Some(member) = self.member(&relation, step).cloned() else {
                return Ok(None);
            };
            let way = (binding.as_str(), relation.as_str(), step.as_str());
            (binding, relation) = self.path(ast, way, &member, at)?;
        }
        // A field at the row where the text starts was read with the way to that row.
        let mut reached = binding.clone();
        while !steps.is_empty()
            && let Some(path) = (self.paths.values_mut()).find(|path| path.binding == reached)
        {
            path.reads.push((at.clone(), place, self.text.clone()));
            reached.clone_from(&path.source);
        }
        if self.is_field(&relation, last) {
            return Ok(Some(Found::Field(binding, last.clone())));
        }
        Ok(match self.member(&relation, last).cloned() {
            Some(Member::Value { own, value }) => Some(Found::Value {
                binding,
                relation,
                name: last.clone(),
                own,
                value,
            }),
            _ => None,
        })
    }

    /// The binding of the rows that the path `name`, `member`, reaches from the row at `source`, of
    /// `relation`, and their relation.
    fn path(
        &mut self,
        ast: &mut Ast,
        (source, relation, name): (&str, &str, &str),
        member: &Member,
        at: &Span,
    ) -> Lowered<(String, String)> {
        let place = (source.to_owned(), name.to_owned());
        if let Some(path) = self.paths.get(&place) {
            return Ok((path.binding.clone(), path.relation.clone()));
        }
        let Member::Path {
            own,
            relation: reached,
            target,
            predicate,
        } = member
        else {
            return Err(Vec::new());
        };
        let before = self.paths.values().find(|path| path.binding == source);
        let (from, mut path) = before.map_or_else(
            || (source.to_owned(), Vec::new()),
            |path| (path.from.clone(), path.path.clone()),
        );
        path.push(name.to_owned());
        let whole = path.join("_");
        let candidates = ([name.to_owned(), whole.clone()].into_iter())
            .chain((2..100).map(|number| format!("{whole}_{number}")))
            .filter(|name| name.len() <= LONGEST_NAME)
            .chain((1..).map(|number| format!("path_{number}")));
        let binding = generated_name(candidates, &mut self.used)
            .map_err(|error| refusal_at(at, "PIE-S2905", error.message.to_string()))?;
        let row = Row::Member {
            own,
            binding: source,
            relation,
            other: Some((name, &binding, reached)),
        };
        let predicate = self.member_text(ast, *predicate, &row, at, Place::Row, None)?;
        if let Some(field) = compared(ast, predicate, &binding) {
            self.matched.insert(binding.clone(), field);
        }
        let span = self.copy_of(at);
        let on_clause = Some(ast.push(JoinOnClause {
            span: span.clone(),
            expression: predicate,
        }));
        let join = ast.push(JoinClause {
            span,
            kind: AuthoredJoinKind::Left,
            target_relation_name: target.clone(),
            target_binding_name: binding.clone(),
            source_binding_name: None,
            traversal_steps: Vec::new(),
            on_clause,
            target_binding_span: Some(at.clone()),
            uses_named_input: true,
            asof: false,
        });
        self.joins.push(join);
        let model = self.relation(ast, relation).model.clone();
        let leads = self.relation(ast, reached).declared.clone();
        self.missing.insert(binding.clone());
        self.paths.insert(
            place,
            PathUse {
                from,
                path,
                source: source.to_owned(),
                binding: binding.clone(),
                model,
                target: leads,
                relation: reached.clone(),
                reads: Vec::new(),
            },
        );
        Ok((binding, reached.clone()))
    }

    /// The text of a member at `at`, over the row that it reads there.
    fn member_text(
        &mut self,
        ast: &mut Ast,
        value: Expr,
        row: &Row<'_>,
        at: &Span,
        place: Place,
        mut calls: Option<&mut Vec<MeasureCall>>,
    ) -> Lowered<Expr> {
        for node in _tree_nodes(ast, value.raw()) {
            if reads_a_relation(ast, node) {
                // An error of its model.
                return Err(Vec::new());
            }
            if is_total(ast, node) {
                let message = format!(
                    "Measure {} takes a total, which stands in `select`, `having`, `qualify` and \
                     windows, outside every aggregate",
                    self.text
                );
                return Err(refusal_at(at, "PIE-S2909", message));
            }
        }
        let scopes = Scopes::of(ast, value.raw(), place);
        let mut failed = None;
        let result = _rebuild(
            ast,
            value.raw(),
            &mut |ast, before, after| {
                if failed.is_some() {
                    return after;
                }
                let next =
                    self.member_node(ast, before, after, row, at, (&scopes, place), &mut calls);
                next.unwrap_or_else(|refused| {
                    failed = Some(refused);
                    after
                })
            },
            None,
        );
        match failed {
            Some(refused) => Err(refused),
            None => Ok(Expr::of(ast, result).unwrap_or(value)),
        }
    }

    #[allow(clippy::too_many_arguments)] // the state of one walk
    fn member_node(
        &mut self,
        ast: &mut Ast,
        before: NodeId,
        after: NodeId,
        row: &Row<'_>,
        at: &Span,
        (scopes, read): (&Scopes, Place),
        calls: &mut Option<&mut Vec<MeasureCall>>,
    ) -> Lowered<NodeId> {
        if let Some(parts) = parts_of(ast, before) {
            // Whatever it names, an error of it in the query stands at the read.
            let here = |own: &Self, ast: &mut Ast| {
                let copied = ast.replace_span(after, own.copy_of(at));
                copied.map_err(|error| refusal_at(at, "PIE-S2908", error.to_string()))
            };
            let Some(place) = scopes.place(before, &parts[0]) else {
                return here(self, ast);
            };
            let place = if place == Place::Aggregate && read != Place::Aggregate {
                Place::Measure
            } else {
                place
            };
            let group = scopes
                .around(before)
                .find(|&row| scopes.binders[row].0.is_none());
            if let (
                [name],
                Row::Member {
                    own,
                    binding,
                    other,
                    ..
                },
            ) = (&parts[..], row)
                && group.is_none()
            {
                // A relationship takes a whole row. A measure can read a field of that name.
                let whole = match other {
                    Some((path, target, _)) if name == path => Some(*target),
                    _ => (name == own).then_some(*binding),
                };
                if let Some(binding) = whole {
                    let span = self.copy_of(at);
                    let name = binding.to_owned();
                    return Ok(ast.push(NameExpr { span, name }).raw());
                }
            }
            // Normalization removes the binder of `x.f`, but leaves it on `x.path.f`.
            let parts = if parts.len() > 2
                && let Some(group) = group
                && let Some(id) = ast.cast::<GeneratorExpr>(scopes.binders[group].2)
                && ast.get(id).binding_name == parts[0]
            {
                &parts[1..]
            } else {
                &parts[..]
            };
            let Some(found) = self.find(ast, parts, row, at, place)? else {
                return here(self, ast);
            };
            if let Found::Value {
                binding,
                relation,
                name,
                own,
                value,
            } = &found
            {
                if scopes.lists.contains(&before) {
                    return here(self, ast);
                }
                let row = Row::Member {
                    own,
                    binding,
                    relation,
                    other: None,
                };
                self.enter(ast, (relation, name), *value, at)?;
                let before = calls.as_ref().map(|calls| calls.len());
                let inner = calls.as_deref_mut();
                let text = self.member_text(ast, *value, &row, at, place, inner)?;
                self.within.pop();
                // What aggregates has said of each row whether it is there.
                if before != calls.as_ref().map(|calls| calls.len()) {
                    return Ok(text.raw());
                }
                return Ok(self.of_row(ast, text, (binding, relation), at)?.raw());
            }
            return self.found(ast, found, at, place, None).map(Expr::raw);
        }
        if ast.node(after).span().is_none() {
            return Ok(after);
        }
        let span = self.copy_of(at);
        let copy = ast
            .replace_span(after, span)
            .map_err(|error| refusal_at(at, "PIE-S2908", error.to_string()))?;
        let Some(call) = ast.cast::<CallExpr>(copy) else {
            return Ok(copy);
        };
        let Some(name) = semantic_aggregate_call_name(ast, Expr::CallExpr(call))
            .filter(|_| !_two_value_extremum(ast, call.raw()))
        else {
            return Ok(copy);
        };
        let Row::Member {
            binding, relation, ..
        } = row
        else {
            return Ok(copy);
        };
        let mut row = self.row(ast, binding, relation, at);
        let test = GROUP_TEST_AGGREGATE_NAMES.contains(&name.as_str());
        row.free = test;
        let call = if !test {
            self.over_rows(ast, call, &name, (binding, relation), at)?
        } else if self.joined {
            self.rows_that(ast, call, &name, (binding, relation), at)?
        } else {
            self.group_test = true;
            call
        };
        // One that counts the rows that pass a test is a count now.
        let total = semantic_aggregate_call_name(ast, Expr::CallExpr(call));
        let value = Expr::CallExpr(call);
        let (mut value, mut zero) = (value, None);
        if total.as_deref() == Some("sum") {
            let known = |parts: &[String]| self.field_known(parts);
            zero = Some(sum_zero(ast, call, &known, &|| self.copy_of(at)));
        } else if test && self.joined {
            // `any` is True where one row passes, and `all` where none fails.
            let operator = if name == "any" { ">" } else { "==" };
            let right = self.literal(ast, LiteralValue::Int(PyInt::from(0)), at);
            value = Expr::ComparisonExpr(ast.push(ComparisonExpr {
                span: self.copy_of(at),
                left: value,
                operator: operator.to_owned(),
                right,
            }));
        }
        if let Some(calls) = calls {
            calls.push(MeasureCall {
                span: ast.get(call).span.clone(),
                binding: (*binding).to_owned(),
                row,
                zero,
                aggregate: match name.as_str() {
                    "sum" => "sum",
                    "count" => "count",
                    _ => "other",
                },
                role: rollups::Role::Input,
            });
        }
        Ok(value.raw())
    }

    /// The rows at `binding` that pass the test of `call`, an `any(...)` over a group of JOIN rows, or
    /// that do not pass the one of an `all(...)`, counted: a test that is None does not pass.
    fn rows_that(
        &mut self,
        ast: &mut Ast,
        call: Id<CallExpr>,
        name: &str,
        (binding, relation): (&str, &str),
        at: &Span,
    ) -> Lowered<Id<CallExpr>> {
        let Some(generator) = generator_of(ast, call.raw()) else {
            return Ok(call);
        };
        let condition = ast.get(generator).body;
        let row = self.counted_row(ast, (binding, relation), at)?;
        let none = self.literal(ast, LiteralValue::None, at);
        let (when_true, when_false) = if name == "any" {
            (row, none)
        } else {
            (none, row)
        };
        let counted = Expr::ConditionalExpr(ast.push(ConditionalExpr {
            span: self.copy_of(at),
            when_true,
            condition,
            when_false,
        }));
        let mut node = ast.get(call).clone();
        node.callee = self.callee(ast, "count", at);
        node.arguments = vec![counted];
        Ok(ast.push(node))
    }

    /// The aggregate `call`, named `name`, over the rows at `binding`, as one that a query can have over
    /// JOIN rows: a test of a generator stands in its argument, and the row of the query beside a
    /// missing one counts nothing.
    fn over_rows(
        &mut self,
        ast: &mut Ast,
        call: Id<CallExpr>,
        name: &str,
        (binding, relation): (&str, &str),
        at: &Span,
    ) -> Lowered<Id<CallExpr>> {
        let mut node = ast.get(call).clone();
        let generator = group_call(ast, call.raw()).map(|(_, id)| ast.get(id).clone());
        let missing = self.missing.contains(binding);
        if missing && matches!(name, "first" | "last") {
            let relation = own_name(relation);
            return Err(refusal_at(
                at,
                "PIE-S2909",
                format!(
                    "{name}(...) takes the value of one row of {relation}, which a JOIN of this \
                     query may miss; read this measure in a query over {relation}"
                ),
            ));
        }
        let (mut value, mut test) = (node.arguments.first().copied(), None);
        if let Some(generator) = generator {
            let one = matches!(generator.body, Expr::LiteralExpr(id)
                if matches!(&ast.get(id).value, LiteralValue::Int(value) if *value == PyInt::from(1)));
            value = (!one).then_some(generator.body);
            test = generator.condition;
            if one {
                node.callee = self.callee(ast, "count", at);
            }
        }
        // The rows that count have a value; a missing one has none.
        if missing && value.is_none_or(|value| !self.goes_with(ast, value, binding)) {
            match value {
                None => value = Some(self.counted_row(ast, (binding, relation), at)?),
                Some(_) => {
                    let present = self.present(ast, binding, relation, at)?;
                    let there = Expr::IsNullExpr(ast.push(IsNullExpr {
                        span: self.copy_of(at),
                        value: present,
                        negated: true,
                    }));
                    test = Some(match test {
                        None => there,
                        Some(test) => {
                            let both = conjunction(ast, there, test.raw());
                            Expr::of(ast, both).unwrap_or(there)
                        }
                    });
                }
            }
        }
        if let Some(condition) = test {
            let when_true = match value {
                Some(value) => value,
                None => self.literal(ast, one(), at),
            };
            let when_false = self.literal(ast, LiteralValue::None, at);
            value = Some(Expr::ConditionalExpr(ast.push(ConditionalExpr {
                span: self.copy_of(at),
                when_true,
                condition,
                when_false,
            })));
        }
        if let Some(computed) =
            value.filter(|value| EXTREMES.contains(&name) && !is_field_text(ast, *value))
        {
            let name = self.lifted(ast, name, computed, at);
            let span = self.copy_of(at);
            value = Some(Expr::NameExpr(ast.push(NameExpr { span, name })));
        }
        match (value, node.arguments.is_empty()) {
            (Some(value), true) => node.arguments.push(value),
            (Some(value), false) => node.arguments[0] = value,
            (None, _) => node.arguments.clear(),
        }
        Ok(ast.push(node))
    }

    /// What `count` counts for each row that is there at `binding`.
    fn counted_row(
        &mut self,
        ast: &mut Ast,
        (binding, relation): (&str, &str),
        at: &Span,
    ) -> Lowered<Expr> {
        let field = self.present_field(ast, binding, relation);
        let found = self.relation(ast, relation);
        let known = field.and_then(|name| found.fields.get(&name));
        if known.is_some_and(|known| known.kind == Kind::Uncounted) {
            let one = self.literal(ast, one(), at);
            return self.of_row(ast, one, (binding, relation), at);
        }
        self.present(ast, binding, relation, at)
    }

    /// The read of [`Self::present_field`].
    fn present(
        &mut self,
        ast: &mut Ast,
        binding: &str,
        relation: &str,
        at: &Span,
    ) -> Lowered<Expr> {
        let Some(field) = self.present_field(ast, binding, relation) else {
            let relation = own_name(relation);
            return Err(refusal_at(
                at,
                "PIE-S2907",
                format!(
                    "This member reads rows of {relation}, which a JOIN of this query may miss, and \
                     no field of {relation} says whether its row is there: declare one that is \
                     never None, or read the member in a query over {relation}"
                ),
            ));
        };
        let way = way_to(self.paths.values(), binding);
        self.present.push((way, field.clone()));
        Ok(self.field(ast, binding.to_owned(), field, at))
    }

    fn field_known(&self, parts: &[String]) -> Known {
        let [binding, field] = parts else {
            return Known::default();
        };
        let path = self.paths.values().find(|path| path.binding == *binding);
        let relation = path.map_or_else(|| self.inputs.get(binding), |path| Some(&path.relation));
        let known = relation
            .and_then(|relation| self.relations.get(relation)?.fields.get(field).copied())
            .unwrap_or_default();
        Known {
            never_none: known.never_none && !self.missing.contains(binding),
            ..known
        }
    }

    fn callee(&self, ast: &mut Ast, name: &str, at: &Span) -> NameOrDotted {
        NameOrDotted::NameExpr(ast.push(NameExpr {
            span: self.copy_of(at),
            name: name.to_owned(),
        }))
    }

    fn literal(&self, ast: &mut Ast, value: LiteralValue, at: &Span) -> Expr {
        Expr::LiteralExpr(ast.push(LiteralExpr {
            span: self.copy_of(at),
            value,
        }))
    }
}

fn one() -> LiteralValue {
    LiteralValue::Int(PyInt::from(1))
}

/// Whether `min` and `max` take `value` over JOIN rows as it is written: a field, or one of some.
fn is_field_text(ast: &Ast, value: Expr) -> bool {
    match value {
        Expr::NameExpr(_) | Expr::DottedNameExpr(_) | Expr::LiteralExpr(_) => true,
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            is_field_text(ast, node.when_true) && is_field_text(ast, node.when_false)
        }
        _ => false,
    }
}

/// The names in `root`, and in the `let`s that it reads.
fn names_below(ast: &Ast, root: NodeId, lets: &HashMap<String, Expr>) -> Vec<NodeId> {
    let (mut found, mut seen) = (Vec::new(), HashSet::new());
    let mut pending = vec![root];
    while let Some(root) = pending.pop() {
        for node in _tree_nodes(ast, root) {
            if let Some(name) = ast.cast::<NameExpr>(node) {
                let name = &ast.get(name).name;
                pending.extend(
                    lets.get(name)
                        .filter(|_| seen.insert(name))
                        .map(|e| e.raw()),
                );
            }
            if parts_of(ast, node).is_some() {
                found.push(node);
            }
        }
    }
    found
}

/// Whether the aggregate `call` counts rows: a repeated one changes it, and it adds up nothing of a
/// row, but constants for those that pass a test. `texts` holds what stands for each member.
fn counts_rows(
    ast: &Ast,
    call: Id<CallExpr>,
    lets: &HashMap<String, Expr>,
    texts: &HashMap<NodeId, NodeId>,
) -> bool {
    if semantic_aggregate_call_name(ast, Expr::CallExpr(call)).is_none()
        || _two_value_extremum(ast, call.raw())
    {
        return false;
    }
    let Some(value) = ast.get(call).arguments.first() else {
        return true;
    };
    if !is_asked(ast, call) {
        return false;
    }
    let value = match group_call(ast, call.raw()) {
        Some((_, generator)) => ast.get(generator).body,
        None => *value,
    };
    let (mut pending, mut seen) = (vec![value], HashSet::new());
    while let Some(value) = pending.pop() {
        match value {
            Expr::ConditionalExpr(id) => {
                pending.extend([ast.get(id).when_true, ast.get(id).when_false]);
            }
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                let of_let = ast.cast::<NameExpr>(value.raw());
                let of_let = of_let.and_then(|id| lets.get(&ast.get(id).name).copied());
                let text = || Expr::of(ast, *texts.get(&value.raw())?);
                let Some(text) = of_let.or_else(text) else {
                    return false;
                };
                if seen.insert(text.raw()) {
                    pending.push(text);
                }
            }
            _ => pending.extend(child_expressions(ast, value)),
        }
    }
    true
}

/// `node` as an aggregate of a generator over the rows of the group.
fn group_call(ast: &Ast, node: NodeId) -> Option<(Id<CallExpr>, Id<GeneratorExpr>)> {
    let generator = generator_of(ast, node)?;
    let group = ast.get(generator).source == [GROUP_SOURCE];
    Some((ast.cast(node)?, group.then_some(generator)?))
}

/// Whether `node` reads the rows of a relation by its name, which no member does.
pub(crate) fn reads_a_relation(ast: &Ast, node: NodeId) -> bool {
    match ast.node(node) {
        Node::AnyExpr(node) => node.relation_name != GROUP_SOURCE,
        Node::RelationMembershipExpr(_)
        | Node::RelationExistsExpr(_)
        | Node::RelationScalarExpr(_)
        | Node::CollectRelationExpr(_) => true,
        _ => false,
    }
}

/// Whether `node` is a call of the built-in `total`: that of a `def` is written out.
#[must_use]
pub fn is_total(ast: &Ast, node: NodeId) -> bool {
    let call = ast.cast::<CallExpr>(node);
    call.is_some_and(|call| MEASURE_FUNCTION_NAMES.contains(&&*callee_name(ast, call)))
}

/// The name `node`, `parts`, of a row of an `any(...)`, as one of the row `binding`.
fn row_name(ast: &mut Ast, node: NodeId, parts: &[String], binding: &str) -> NodeId {
    let span = span(ast, node).clone();
    let written = match parts {
        [_] => ast
            .push(NameExpr {
                span,
                name: binding.to_owned(),
            })
            .raw(),
        _ => {
            let mut parts = parts.to_vec();
            binding.clone_into(&mut parts[0]);
            ast.push(DottedNameExpr { span, parts }).raw()
        }
    };
    ast.note_written(written, node);
    written
}

/// The field at `binding` that a top-level `==` of `on` compares with a value of another row.
fn compared(ast: &Ast, on: Expr, binding: &str) -> Option<String> {
    let mut pending = vec![on];
    while let Some(test) = pending.pop() {
        if let Expr::BinaryExpr(id) = test
            && ast.get(id).operator == "and"
        {
            pending.extend([ast.get(id).right, ast.get(id).left]);
        } else if let Some((left, right)) = equality(ast, test) {
            for side in [left, right] {
                if let Expr::DottedNameExpr(id) = side
                    && let [row, field] = &ast.get(id).parts[..]
                    && row == binding
                {
                    return Some(field.clone());
                }
            }
        }
    }
    None
}

/// What `value` says without its places, with each field of the row `row` by its name alone, a bare
/// name where `field` says so; `None` where it reads anything else.
fn field_shape(
    ast: &Ast,
    value: Expr,
    row: &str,
    field: &dyn Fn(&str) -> bool,
) -> Option<Vec<String>> {
    let mut found = Vec::new();
    for node in _tree_nodes(ast, value.raw()) {
        found.push(match ast.node(node) {
            Node::DottedNameExpr(node) => match &node.parts[..] {
                [first, name] if first == row => name.clone(),
                _ => return None,
            },
            Node::NameExpr(node) if field(&node.name) => node.name.clone(),
            Node::CallExpr(node) => match node.callee {
                NameOrDotted::NameExpr(callee) => format!("{}(", ast.get(callee).name),
                NameOrDotted::DottedNameExpr(_) => return None,
            },
            Node::BinaryExpr(node) => format!("({}", node.operator),
            Node::UnaryExpr(node) => format!("({} ", node.operator),
            Node::ComparisonExpr(node) => format!("({} ?", node.operator),
            Node::ConditionalExpr(_) | Node::LiteralExpr(_) | Node::IsNullExpr(_) => {
                encode_shape(ast, node)
                    .ok()
                    .filter(|_| ast.cast::<LiteralExpr>(node).is_some())
                    .unwrap_or_else(|| format!("{:?}", ast.kind(node)))
            }
            _ => return None,
        });
    }
    Some(found)
}

/// Says at each unknown field of `own` that is a member of a model which its module does not import
/// how to import it, where one model alone has it. `facts` are the models of the project.
pub fn hint_imports(
    ast: &Ast,
    modules: &[ModelModule],
    rows: &dyn ModelRows,
    facts: &[ModelFact],
    own: &mut [Arc<Diagnostic>],
) {
    let place = |path: Option<&PyStr>| modules.iter().position(|item| item.path.as_ref() == path);
    for item in own.iter_mut().filter(|item| item.code == "PIE-S2102") {
        let message = item.message.as_str().unwrap_or_default();
        let Some(read) = message.strip_prefix("Unknown field: ") else {
            continue;
        };
        let read = read.split(';').next().unwrap_or_default().to_owned();
        let member = |fact: &ModelFact| {
            let named = |name: &str| {
                (ast.get(fact.node).items.iter()).any(|item| match *item {
                    ModelItem::ModelPathDef(id) => ast.get(id).name == name,
                    ModelItem::ModelMemberDef(id) => ast.get(id).name == name,
                })
            };
            let other = fact.exported && fact.module.as_ref() != item.location.path.as_ref();
            (other.then(|| read.split('.').take(2).find(|name| named(name)))).flatten()
        };
        let mut models = (facts.iter()).filter_map(|fact| Some((fact, member(fact)?.to_owned())));
        let (Some((fact, member)), None) = (models.next(), models.next()) else {
            continue;
        };
        let name = &ast.get(fact.node).name;
        let (Some(reader), Some(of), Some(shown)) = (
            place(item.location.path.as_ref()),
            place(fact.module.as_ref()),
            fact.module.as_ref().and_then(PyStr::as_str),
        ) else {
            continue;
        };
        let Some(from) = rows.import_path(ast, reader, of) else {
            continue;
        };
        // The reader has it by another name, or its row under one.
        let own = (modules[reader].models.iter())
            .filter(|(_, own)| own.declared == (of, name.clone()))
            .map(|(local, _)| local)
            .min();
        if let Some(own) = own {
            if read.split('.').next() == Some(name) && own != name {
                let message = format!("Unknown field: {read}; {name} has the name {own} here");
                *item = Arc::new(Diagnostic {
                    message: message.into(),
                    suggestion: None,
                    ..(**item).clone()
                });
            }
            continue;
        }
        let declared = modules[of].relations.get(name);
        // The name that the module has the relation by already.
        let local = (modules[reader].relations.iter())
            .filter(|(_, relation)| declared == Some(*relation))
            .map(|(local, _)| local)
            .min();
        let place = local.map_or_else(String::new, |local| format!(" in place of {local}"));
        let renamed = (local.filter(|local| *local != name))
            .map_or_else(String::new, |local| format!(" as {local}"));
        let way = format!("from {from} import model {name}{renamed}");
        let message = format!(
            "Unknown field: {read}; {member} is a member of model {name} of {shown}; import that \
             model{place}: {way}"
        );
        *item = Arc::new(Diagnostic {
            message: message.into(),
            suggestion: Some(way.into()),
            ..(**item).clone()
        });
    }
}

/// `diagnostics` with the `let` names of the author in place of those that a query written without
/// its reads has.
pub fn show_let_names(diagnostics: &mut [Arc<Diagnostic>]) {
    let shown = |text: &PyStr| {
        let text = text.as_str()?;
        (text.contains(LET) || text.contains(ROW))
            .then(|| PyStr::from(text.replace(LET, "").replace(ROW, "").as_str()))
    };
    for item in diagnostics {
        let message = shown(&item.message);
        let suggestion = item.suggestion.as_ref().and_then(shown);
        if message.is_some() || suggestion.is_some() {
            let mut own = Diagnostic::clone(item);
            own.message = message.unwrap_or(own.message);
            own.suggestion = suggestion.or(own.suggestion);
            *item = Arc::new(own);
        }
    }
}

/// The measures `names` of one input, for an aggregate that reads its rows more than once. The
/// condition of a data rule (`tested`) reads a measure only as an output of the rule's body.
fn measure_remedy(names: &[String], tested: bool) -> String {
    let row = names
        .first()
        .and_then(|name| name.split('.').next())
        .unwrap_or_default();
    let measures = match names {
        [name] => format!("{name}, a measure that counts each {row} row once"),
        _ => format!(
            "one of {}, measures that count each {row} row once",
            names.join(", ")
        ),
    };
    if tested {
        format!("select {measures}, and test that output")
    } else {
        format!("read {measures}")
    }
}

/// The refusals of an aggregate for where it stands, and for what it takes.
const OF_AN_AGGREGATE: [&str; 4] = ["PIE-S2308", "PIE-S2311", "PIE-S2314", "PIE-S2315"];

/// `item`, which refuses an aggregate at its place, with the quick fix that reads the one measure of
/// `names` instead: no text says which of several the author means, and none is right where the
/// aggregate is `tested` ([`measure_remedy`]).
fn with_measure(item: Arc<Diagnostic>, names: &[String], tested: bool) -> Arc<Diagnostic> {
    let ([name], false) = (names, tested) else {
        return item;
    };
    let at = Arc::clone(&item.location);
    item.with_fix(format!("Read {name}"), at, name)
}

/// What the proofs of the models' paths say of the queries that read them, for `own`, what the
/// analysis of the queries reported, and that of the checks; `refused` says that a model has an error, `code` is that of an
/// aggregate that adds a row more than once.
///
/// Gives PIE-S2906 at a read of a path to many rows that has no one value there, and `code` at an
/// aggregate that counts rows which only such a path repeats. An error at a read of a refused model
/// is dropped, and one of an aggregate that a measure has too names it.
pub fn settle(
    ast: &Ast,
    facts: &[ModelFact],
    reads: &[Arc<ModelReads>],
    refused: bool,
    code: &str,
    mut own: [&mut Vec<Arc<Diagnostic>>; 2],
) -> Vec<Arc<Diagnostic>> {
    if refused {
        let sites: Vec<&Span> = (reads.iter())
            .flat_map(|reads| &reads.queries)
            .flat_map(|query| &query.sites)
            .collect();
        let unread: Vec<&Span> = reads.iter().flat_map(|reads| &reads.refused).collect();
        let kept = |item: &Arc<Diagnostic>| {
            let at = &item.location;
            !(sites.iter()).any(|site| _inside(site, at) || _holds_span(site, at))
                && !(unread.iter()).any(|span| _within(ast, at, (*span).clone()))
        };
        for own in own {
            own.retain(kept);
        }
        return Vec::new();
    }
    let rules = ast.ids().filter_map(|node| ast.cast::<CheckRuleDef>(node));
    let conditions: Vec<&Span> = rules
        .map(|rule| crate::py::span(ast, ast.get(rule).ensure.raw()))
        .collect();
    for item in (own.iter_mut().flat_map(|own| own.iter_mut())).filter(|item| item.code == code) {
        let at = |key: &CallKey| {
            (item.location.line, item.location.column) == (i64::from(key.0), i64::from(key.1))
        };
        let measures = (reads.iter()).flat_map(|reads| &reads.remedies);
        let Some((_, names)) = measures.into_iter().find(|(key, _)| at(key)) else {
            continue;
        };
        let message = item.message.as_str().unwrap_or_default();
        let (head, tail) = message.split_once("; ").unwrap_or((message, ""));
        let tested = conditions.iter().any(|at| _holds_span(at, &item.location));
        let remedy = measure_remedy(names, tested);
        let rest = if tail.is_empty() { "" } else { "; " };
        let message = format!("{head}; {remedy}{rest}{tail}");
        let named = Diagnostic {
            message: message.into(),
            ..(**item).clone()
        };
        *item = with_measure(Arc::new(named), names, tested);
    }
    let measures = || {
        (reads.iter())
            .flat_map(|reads| &reads.queries)
            .flat_map(|query| &query.measures)
    };
    // The query shows no aggregate at the read of a measure.
    for item in (own.iter_mut().flat_map(|own| own.iter_mut()))
        .filter(|item| OF_AN_AGGREGATE.contains(&&*item.code))
    {
        let at = (item.location.line, item.location.column);
        let mut read = measures()
            .filter(|read| at == (i64::from(read.site.line), i64::from(read.site.column)));
        let Some(read) = read.next() else { continue };
        let message = item.message.as_str().unwrap_or_default();
        let message = format!("Measure {}: {message}", read.text);
        *item = Arc::new(Diagnostic {
            message: message.into(),
            ..(**item).clone()
        });
    }
    let mut found = Vec::new();
    for query in reads.iter().flat_map(|reads| &reads.queries) {
        // The first step to many rows on the way to each binding, by its text and its relation, and
        // the bindings that such a step leads to.
        let mut many: HashMap<&str, (String, &str)> = HashMap::new();
        let mut repeats: HashSet<&str> = HashSet::new();
        for path in &query.paths {
            let step = path.path.join(".");
            let own = (facts.iter())
                .find(|fact| {
                    fact.module == path.model.module && ast.get(fact.node).name == path.model.name
                })
                .and_then(|fact| {
                    let name = path.path.last()?;
                    let mut paths = fact.paths.iter();
                    let step = paths.find(|step| ast.get(step.item).name == *name)?;
                    Some(fact.proofs(ast, step).one.is_none())
                });
            let own = own.unwrap_or(true);
            if own {
                repeats.insert(&path.binding);
            }
            let before = many.get(&*path.source).cloned();
            if let Some(step) = before.or_else(|| own.then(|| (step, &*path.target.name))) {
                many.insert(&path.binding, step);
            }
        }
        for path in &query.paths {
            let Some((way, relation)) = many.get(&*path.binding) else {
                continue;
            };
            for (span, place, text) in &path.reads {
                if matches!(place, Place::Row | Place::Test) {
                    found.extend(refusal_at(
                        span,
                        "PIE-S2906",
                        format!(
                            "{way} repeats {} rows: read {text} in an aggregate, in \
                             any(... for l in {way}) or as a GROUP BY key, or join {relation} by \
                             name for a row of the query for each row of it",
                            path.from
                        ),
                    ));
                }
            }
        }
        for count in &query.counts {
            let repeated = (query.paths.iter()).find(|path| {
                repeats.contains(&*path.binding)
                    && !QueryReads::of_measures_alone(path)
                    && !count.own.contains(&path.binding)
            });
            let Some(path) = repeated else {
                continue;
            };
            let at = |key: &CallKey| (key.0, key.1) == (count.span.line, count.span.column);
            let mut remedies = reads.iter().flat_map(|reads| &reads.remedies);
            let same = remedies.find(|(key, _)| at(key)).map(|(_, names)| names);
            let every = count.text == "count()";
            let measures = match (same, &query.counted) {
                (Some(names), _) => names.as_slice(),
                (None, Some(name)) if every => std::slice::from_ref(name),
                _ => &[],
            };
            let tested = conditions.iter().any(|at| _within_span(&count.span, at));
            // The last path to many rows that it reads: it counts these, not the query's.
            let counted = (query.paths.iter())
                .filter(|path| {
                    repeats.contains(&*path.binding) && count.own.contains(&path.binding)
                })
                .max_by_key(|path| path.path.len());
            let (read, end) = if tested {
                (", select it", " and test that output")
            } else {
                (" and read it", "")
            };
            let remedy = match (measures, counted) {
                ([], Some(own)) => format!(
                    "define a measure with this aggregate in a model of {}{read} as {}.NAME{end}",
                    own.target.name,
                    own.path.join(".")
                ),
                ([], None) => format!(
                    "define a measure {} in a model of {}{read}{end}",
                    if every {
                        "count()"
                    } else {
                        "with this aggregate"
                    },
                    query.from
                ),
                (names, _) => measure_remedy(names, tested),
            };
            let (way, relation) = (path.path.join("."), &path.target.name);
            let counted = counted.map_or_else(
                || "the rows that the query names".to_owned(),
                |own| format!("the rows of {}", own.path.join(".")),
            );
            let refusal = refusal_at(
                &count.span,
                code,
                format!(
                    "{} counts {counted}, and {way} repeats them, once for each of its rows of \
                     {relation}: {remedy}, or join {relation} by name to count the rows of the JOIN",
                    count.text
                ),
            );
            let refusal = refusal.into_iter();
            found.extend(refusal.map(|item| with_measure(item, measures, tested)));
        }
    }
    // One read has several where the query writes it again, and a check has several queries.
    let mut told = HashSet::new();
    found.retain(|item: &Arc<Diagnostic>| told.insert(Arc::clone(item)));
    found.sort_by_cached_key(_diagnostic_order);
    found
}

/// The declared keys by which each path that the relation `name` at `span` reads reaches one row at
/// most, a duplicate there repeats the rows of a query that names no JOIN; and those by which a
/// branch of a measure plan names each row once. `rows` gives the inputs and JOINs of the relation.
pub fn paths_relied(
    reads: &ModelReads,
    (name, span): (&str, &Span),
    rows: impl FnOnce() -> Option<JoinedRows>,
) -> Vec<SourceKey> {
    let query = reads.queries.iter().find(|query| query.is_of(name, span));
    let Some(query) = query.filter(|query| !query.paths.is_empty() || !query.branches.is_empty())
    else {
        return Vec::new();
    };
    let Some((inputs, joins)) = rows() else {
        return Vec::new();
    };
    let mut found: Vec<SourceKey> = (query.paths.iter())
        .filter_map(|path| path_keys(&inputs, &joins, &path.source, &path.binding))
        .flatten()
        .collect();
    let branch = query.branches.iter().find(|branch| branch.relation == name);
    if let Some(branch) = branch.filter(|branch| !branch.key.is_empty())
        && let Some((_, rows)) = (inputs.iter()).find(|(binding, _)| *binding == branch.binding)
    {
        found.extend(strict_key_relied(rows, &branch.key));
    }
    found
}

/// The member `measures` of the document of the statement that computes the query `name`, `local`
/// where it is a relation `let`; `None` where it reads no measure. `rows` gives the rows of one of
/// its SELECTs as those of JOINs of inputs. Only a model request supplies
/// `exact`, the selected columns with an exact numeric or duration type.
pub fn measures_document(
    ast: &Ast,
    reads: &ModelReads,
    (name, local): (&str, bool),
    exact: Option<&HashSet<String>>,
    rows: &mut dyn FnMut(&QueryReads) -> JoinedRows,
) -> Option<Value> {
    let mut totals = reads.totals.iter();
    if let Some(totals) = totals.find(|query| query.name == name && query.local == local) {
        return totals_document(ast, reads, totals, exact, rows);
    }
    let mut queries = reads.queries.iter();
    let query = queries.find(|query| query.name == name && query.local == local)?;
    if query.measures.is_empty() {
        return None;
    }
    let (branches, outputs) = measure_members(
        ast,
        query,
        &rows(query),
        Some(Form::Direct),
        0,
        exact.is_some(),
    );
    let plan = if query.branches.is_empty() {
        "direct"
    } else {
        "merged"
    };
    let rollups = exact.map(|exact| {
        let mut report = rollups::Report::default();
        for (index, (read, output)) in query.measures.iter().zip(&outputs).enumerate() {
            if read.selected {
                report.add(
                    read.output.as_deref(),
                    index,
                    false,
                    &[(0, rollups::Role::Whole)],
                    output,
                );
            }
        }
        ("rollups", report.document(exact))
    });
    let mut members = vec![
        ("plan", text(plan)),
        ("group_keys", texts(query.keys.iter().map(|key| &key.name))),
        (
            "branches",
            Value::Array(branches.into_iter().map(object).collect()),
        ),
        (
            "outputs",
            Value::Array(outputs.into_iter().map(|o| object(o.members)).collect()),
        ),
        ("totals", Value::Array(Vec::new())),
    ];
    members.extend(rollups);
    Some(object(members))
}

/// [`measures_document`] of a query whose groups and totals are relations of their own.
fn totals_document(
    ast: &Ast,
    reads: &ModelReads,
    totals: &QueryTotals,
    exact: Option<&HashSet<String>>,
    rows: &mut dyn FnMut(&QueryReads) -> JoinedRows,
) -> Option<Value> {
    let request = exact.is_some();
    if totals.reads.is_empty() {
        return None;
    }
    let of_relation = |(name, _): &(String, Vec<String>)| {
        let mut queries = reads.queries.iter();
        queries.find(|query| query.name == *name && query.is_of(name, &totals.span))
    };
    let queries: Vec<_> = totals.relations.iter().map(of_relation).collect();
    let (_, keys) = totals.relations.first()?;
    let (mut branches, mut found) = (Vec::new(), Vec::new());
    let mut outputs = Vec::new();
    for (place, (query, (_, by))) in queries.iter().zip(&totals.relations).enumerate() {
        let first = branches.len();
        let form = (place > 0 || totals.aggregates).then_some(Form::Direct);
        let (own, read) = if let Some(query) = query {
            measure_members(ast, query, &rows(query), form, first, request)
        } else {
            // Groups that read no member have the rows of the totals.
            let query = QueryReads {
                paths: Vec::new(),
                measures: Vec::new(),
                branches: Vec::new(),
                ..QueryReads::clone(queries.iter().flatten().next()?)
            };
            measure_members(ast, &query, &JoinedRows::default(), form, first, request)
        };
        outputs.push(read);
        for mut branch in own {
            if place > 0 {
                branch.push(("total_by", texts(by.iter())));
            }
            branches.push(object(branch));
        }
        if place > 0 {
            let entry = object(vec![
                ("by", texts(by.iter())),
                ("join", text(if by.is_empty() { "cross" } else { "keys" })),
                (
                    "branches",
                    Value::Array((first..branches.len()).map(number).collect()),
                ),
            ]);
            found.push((*totals.total_sites.get(place - 1)?, entry));
        }
    }
    // Only the totals list has source order. Branch numbers still refer to
    // the actual joins, even when a later expression was lowered first.
    found.sort_by_key(|(site, _)| *site);
    let mut report = rollups::Report::default();
    let projected: Vec<_> = totals
        .reads
        .iter()
        .filter_map(|read| {
            let query = queries.get(read.relation)?.as_ref()?;
            let of_read = |measure: &MeasureRead| {
                let mut way = vec![measure.from.clone()];
                way.extend(measure.path.iter().chain([&measure.name]).cloned());
                way.join(".") == read.way
            };
            let whole = |measure: &MeasureRead| measure.part.is_none() && of_read(measure);
            let place = (query.measures.iter().position(whole))
                .or_else(|| query.measures.iter().position(of_read))?;
            Some((read, outputs.get(read.relation)?.get(place)?))
        })
        .enumerate()
        .map(|(contribution, (read, data))| {
            if request {
                report.add(
                    read.output.as_deref(),
                    contribution,
                    read.relation != 0,
                    &read.components,
                    data,
                );
            }
            let mut members = data.members.clone();
            for (name, value) in &mut members {
                match *name {
                    "output" => *value = read.output.as_deref().map_or(Value::Null, text),
                    "read" => *value = text(&read.text),
                    _ => {}
                }
            }
            object(members)
        })
        .collect();
    let complete = projected.len() == totals.reads.len();
    let mut members = vec![
        ("plan", text("merged")),
        ("group_keys", texts(keys.iter())),
        ("branches", Value::Array(branches)),
        ("outputs", Value::Array(projected)),
        (
            "totals",
            Value::Array(found.into_iter().map(|(_, entry)| entry).collect()),
        ),
    ];
    if let Some(exact) = exact {
        let rollups = if complete {
            report.document(exact)
        } else {
            Value::Array(Vec::new())
        };
        members.push(("rollups", rollups));
    }
    Some(object(members))
}

fn text(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn texts<'a>(found: impl Iterator<Item = &'a String>) -> Value {
    Value::Array(found.map(|name| text(name)).collect())
}

fn number(place: usize) -> Value {
    Value::Int(PyInt::from(place))
}

fn object(members: Members) -> Value {
    let members = members.into_iter();
    Value::Object(
        members
            .map(|(name, value)| (Key::Str(PyStr::from(name)), value))
            .collect(),
    )
}

/// The members of an object, in their order.
type Members = Vec<(&'static str, Value)>;

/// The branches of `query`, whose rows as one SELECT are those of `joins` of `inputs`, and each of its
/// reads of a measure. `whole` is the form of that one SELECT, and `first` the number of the first
/// branch.
fn measure_members(
    ast: &Ast,
    query: &QueryReads,
    (inputs, joins): &JoinedRows,
    whole: Option<Form>,
    first: usize,
    request: bool,
) -> (Vec<Members>, Vec<rollups::Read>) {
    let proofs = if query.branches.is_empty() {
        &prove(ast, query, inputs, joins)
    } else {
        &query.proofs
    };
    let optional = |found: Option<&str>| found.map_or(Value::Null, text);
    let declared = |of: &Declared| {
        object(vec![
            (
                "module",
                (of.module.clone()).map_or(Value::Null, Value::Str),
            ),
            ("kind", text(of.kind)),
            ("name", text(&of.name)),
        ])
    };
    let key = |key: Option<&KeyProof>| {
        key.map_or(Value::Null, |key| {
            object(vec![
                ("name", optional(key.name.as_deref())),
                ("fields", texts(key.fields.iter())),
            ])
        })
    };
    let paths = |of: &dyn Fn(&PathUse) -> bool| {
        let paths = query.paths.iter().zip(&proofs.paths);
        paths
            .filter(|(path, _)| of(path))
            .collect::<Vec<(&PathUse, &(OneRow, OneRow))>>()
    };
    let joined = |paths: Vec<(&PathUse, &(OneRow, OneRow))>| {
        let member = |(path, (there, _)): (&PathUse, &(OneRow, OneRow))| {
            object(vec![
                ("from", text(&path.from)),
                ("path", texts(path.path.iter())),
                ("cardinality", text(if there.one { "one" } else { "many" })),
                ("key", key(there.key.as_ref())),
            ])
        };
        Value::Array(paths.into_iter().map(member).collect())
    };
    let outputs = (query.measures.iter().enumerate())
        .map(|(place, read)| {
            let overlap = proofs.overlap_keys(query, place);
            let empty = read.aggregate.as_deref().and_then(value_over_no_rows);
            let branch = query.branch_of(place);
            // Keep the aggregate's private key while matching reads to branches.
            // The catalog only has the member that declared the aggregate.
            let member = totals::declared_member(&read.name);
            let members = vec![
                ("output", optional(read.output.as_deref())),
                (
                    "member",
                    object(vec![
                        (
                            "module",
                            (read.model.module.clone()).map_or(Value::Null, Value::Str),
                        ),
                        ("model", text(&read.model.name)),
                        ("name", text(member)),
                    ]),
                ),
                ("read", text(&read.text)),
                (
                    "branch",
                    branch.map_or(Value::Null, |branch| number(first + branch)),
                ),
                ("aggregate", optional(read.aggregate.as_deref())),
                ("empty", optional(empty)),
                ("additive", Value::Bool(overlap.is_empty())),
                ("overlap_keys", texts(overlap.into_iter())),
            ];
            let components = if request {
                rollups::components(proofs, query, place)
            } else {
                None
            };
            rollups::Read {
                members,
                components,
            }
        })
        .collect();
    // The input and the relation of the rows that a branch adds up.
    let anchor = |binding: &str| {
        let way = query.paths.iter().find(|path| path.binding == binding);
        let (from, path, relation) = way.map_or_else(
            || {
                let relation = query.inputs.get(binding).unwrap_or(&query.relation);
                (binding, Vec::new(), relation)
            },
            |way| (way.from.as_str(), way.path.clone(), &way.target),
        );
        object(vec![
            ("binding", text(from)),
            ("path", texts(path.iter())),
            ("relation", declared(relation)),
        ])
    };
    let branch = |(place, branch): (usize, &Branch)| {
        let way = |path: &PathUse| {
            let mut next = Some(branch.binding.as_str());
            while let Some(binding) = next.filter(|binding| *binding != path.binding) {
                let step = query.paths.iter().find(|path| path.binding == binding);
                next = step.map(|step| step.source.as_str());
            }
            next.is_some() && branch.form == Some(Form::Grain)
        };
        let reverse = (paths(&way).into_iter())
            .filter(|(_, (there, _))| !there.one)
            .map(|(path, (_, back))| {
                object(vec![
                    ("from", text(&path.from)),
                    ("path", texts(path.path.iter())),
                    ("key", key(back.key.as_ref())),
                ])
            })
            .collect();
        let grain = (!branch.key.is_empty()).then(|| proofs.grain(branch));
        vec![
            ("branch", number(first + place)),
            ("strategy", text(branch.form.map_or("spine", Form::value))),
            ("anchor", anchor(&branch.binding)),
            ("grain_key", key(grain.as_ref())),
            (
                "joins",
                joined(paths(&|path| branch.paths.contains(&path.binding))),
            ),
            ("reverse", Value::Array(reverse)),
            ("covers_groups", Value::Bool(branch.covers)),
        ]
    };
    let one = Branch {
        relation: query.name.clone(),
        form: whole,
        binding: query.from.clone(),
        key: Vec::new(),
        paths: query
            .paths
            .iter()
            .map(|path| path.binding.clone())
            .collect(),
        covers: true,
    };
    let branches = if query.branches.is_empty() {
        std::slice::from_ref(&one)
    } else {
        &query.branches[..]
    };
    (branches.iter().enumerate().map(branch).collect(), outputs)
}

/// What a name can mean, as a message names it.
enum Meaning {
    Input(String, bool),
    Field(String),
    Path(String),
    Value(String),
}
impl Meaning {
    fn text(&self) -> String {
        match self {
            Self::Input(name, _) => format!("the input {name}"),
            Self::Field(name) => format!("the field {name}"),
            Self::Path(name) => format!("the path {name}"),
            Self::Value(name) => format!("the member {name}"),
        }
    }
}

fn conjunction(ast: &mut Ast, left: Expr, right: NodeId) -> NodeId {
    let Some(right) = Expr::of(ast, right) else {
        return left.raw();
    };
    ast.push(BinaryExpr {
        span: span(ast, right.raw()).clone(),
        operator: "and".to_owned(),
        left,
        right,
    })
    .raw()
}

fn observe(
    ast: &Ast,
    observer: &mut Option<OccurrenceObserver<'_>>,
    before: NodeId,
    after: NodeId,
) {
    if let Some(observer) = observer.as_mut() {
        observer(ast, before, after);
    }
}

/// The name of a relation by which [`Relations`] finds it, without the way to it.
fn own_name(relation: &str) -> &str {
    relation.rsplit('\n').next().unwrap_or(relation)
}

/// The refusal of `any(... for x in way)` over more than one path.
fn chained(ast: &Ast, at: NodeId, way: &str) -> Vec<Arc<Diagnostic>> {
    let message = format!(
        "any(...) tests the rows of one path of an input, and {way} goes on from the rows of \
         another: join one of them by name"
    );
    refusal(ast, at, "PIE-S2909", message)
}

fn ambiguous(ast: &Ast, at: NodeId, name: &str, meanings: &[String]) -> Vec<Arc<Diagnostic>> {
    let after = |start: &str| meanings.iter().find_map(|text| text.strip_prefix(start));
    let other = ["the input ", "the relation "];
    let way = match (
        after("the path "),
        other.iter().any(|start| after(start).is_some()),
    ) {
        (Some(path), true) => {
            format!("write {path} for the path, or give the other one another name in a `let`")
        }
        _ => "write the input before it".to_owned(),
    };
    let message = format!("{name} can mean {}; {way}", meanings.join(" or "));
    refusal(ast, at, "PIE-S2905", message)
}

fn refusal(ast: &Ast, at: NodeId, code: &str, message: String) -> Vec<Arc<Diagnostic>> {
    refusal_at(span(ast, at), code, message)
}

fn refusal_at(at: &Span, code: &str, message: String) -> Vec<Arc<Diagnostic>> {
    vec![Arc::new(diagnostic(
        at,
        code,
        Severity::Error,
        message,
        None,
    ))]
}

/// What the queries of a file read of its models, and the file whose queries are written without it.
pub struct ScriptReads {
    pub script: Id<Script>,
    pub uses: Vec<Arc<AnyUseInfo>>,
    pub reads: ModelReads,
    /// The queries that read what no query can, with what each refuses.
    pub refused: Vec<(NodeId, Vec<Arc<Diagnostic>>)>,
}

/// The relations of a file and the members of `models`, as [`model_texts`] gives them, by their names.
struct FileRelations {
    definitions: HashMap<String, Definition>,
    shapes: HashMap<String, Id<ShapeDef>>,
    types: HashMap<String, Id<TypeDef>>,
    members: HashMap<String, HashMap<String, Member>>,
    found: RefCell<HashMap<String, Option<Arc<Relation>>>>,
    /// What the members are that a relation shows, by its name and theirs.
    known: RefCell<KnownMembers>,
    /// How many relations and members are read through one another.
    depth: Cell<usize>,
}

type KnownMembers = HashMap<(String, Vec<String>), Option<(Known, bool)>>;

/// How many relations and members are read through one another for what a column is. One behind more
/// of them may be anything.
pub const DEEPEST: usize = 100;

impl FileRelations {
    fn of(ast: &mut Ast, script: Id<Script>, models: &[Id<ModelDef>]) -> Self {
        let whole = ast.get(script).clone();
        let templates: HashMap<String, Id<RelationshipTemplate>> =
            (whole.relationship_templates.iter())
                .map(|id| (ast.get(*id).name.clone(), *id))
                .collect();
        let (mut definitions, mut shapes, mut types) = <(HashMap<_, _>, _, _)>::default();
        for definition in &whole.definitions {
            let name = match *definition {
                Definition::ShapeDef(id) => {
                    HashMap::insert(&mut shapes, ast.get(id).name.clone(), id);
                    continue;
                }
                Definition::TypeDef(id) => {
                    HashMap::insert(&mut types, ast.get(id).name.clone(), id);
                    continue;
                }
                Definition::SourceDef(id) => ast.get(id).name.clone(),
                Definition::TableDef(id) => ast.get(id).name.clone(),
                Definition::QueryDef(id) => ast.get(id).name.clone(),
                _ => continue,
            };
            definitions.insert(name, *definition);
        }
        let members = (models.iter())
            .map(|model| {
                let known = |name: &str| {
                    (definitions.contains_key(name)).then(|| (name.to_owned(), name.to_owned()))
                };
                let template =
                    |_: &Ast, _: usize, name: &str| templates.get(name).map(|found| (0, *found));
                let members = members_of(ast, *model, &known, 0, &template, false);
                (ast.get(*model).name.clone(), members)
            })
            .collect();
        FileRelations {
            definitions,
            shapes,
            types,
            members,
            found: RefCell::default(),
            known: RefCell::default(),
            depth: Cell::new(0),
        }
    }

    fn relation(&self, ast: &Ast, name: &str) -> Option<Arc<Relation>> {
        if let Some(found) = self.found.borrow().get(name) {
            return found.clone();
        }
        let definition = *self.definitions.get(name)?;
        // One that reads itself is an error.
        self.found.borrow_mut().insert(name.to_owned(), None);
        let kind = match definition {
            Definition::SourceDef(_) => "source",
            Definition::TableDef(_) => "table",
            _ => "query",
        };
        let depth = self.depth.get();
        self.depth.set(depth + 1);
        let fields = match definition {
            Definition::SourceDef(id) => {
                let types = |name: &str| self.types.get(name).copied();
                let shape = ast.get(id).shape_name.as_ref();
                let shape = shape.and_then(|name| self.shapes.get(name));
                let operands = (operand_names(ast, id))
                    .filter(|_| depth < DEEPEST)
                    .map(|(_, name)| self.relation(ast, name).map(|found| found.fields.clone()))
                    .map(Option::unwrap_or_default)
                    .collect();
                shape.map_or_else(
                    || set_fields(operands),
                    |shape| shape_fields(ast, *shape, &types),
                )
            }
            _ => body_of(ast, definition.raw()).map_or_else(IndexMap::new, |body| {
                select_fields(ast, &body, &|ast, name, parts| self.known(ast, name, parts))
            }),
        };
        self.depth.set(depth);
        let declared = |kind| Declared {
            module: None,
            kind,
            name: name.to_owned(),
        };
        let relation = Some(Arc::new(Relation {
            declared: declared(kind),
            model: declared("model"),
            fields,
            members: self.members.get(name).cloned().unwrap_or_default(),
        }));
        (self.found.borrow_mut()).insert(name.to_owned(), relation.clone());
        relation
    }

    /// As [`RowNames`].
    fn known(&self, ast: &Ast, name: &str, parts: &[String]) -> Option<(Known, bool)> {
        let depth = self.depth.get();
        if depth >= DEEPEST {
            return None;
        }
        let relation = self.relation(ast, name)?;
        let (first, rest) = parts.split_first()?;
        let Some(member) = relation.members.get(first) else {
            let field = relation.fields.get(first).map(|known| (*known, false));
            return field.filter(|_| rest.is_empty());
        };
        let key = (name.to_owned(), parts.to_vec());
        if let Some(found) = self.known.borrow().get(&key) {
            return *found;
        }
        self.known.borrow_mut().insert(key.clone(), None);
        self.depth.set(depth + 1);
        let found = match member {
            Member::Value { own, value } => rest.is_empty().then(|| {
                of_member(ast, *value, &|parts| {
                    let parts = of_own_row(own, parts);
                    self.known(ast, name, parts).unwrap_or_default()
                })
            }),
            Member::Path { relation, .. } => {
                let found = self.known(ast, relation, rest).filter(|_| !rest.is_empty());
                found.map(over_a_path)
            }
        };
        self.depth.set(depth);
        self.known.borrow_mut().insert(key, found);
        found
    }
}

/// The members of `model`, whose paths lead to relations that [`Relations`] and a JOIN of the reader
/// name as `relation` says, and whose conditions name the relationships that `template` finds from
/// the module `module`.
pub fn members_of(
    ast: &mut Ast,
    model: Id<ModelDef>,
    relation: &dyn Fn(&str) -> Option<(String, String)>,
    module: usize,
    template: Templates<'_>,
    imported: bool,
) -> HashMap<String, Member> {
    let model = ast.get(model).clone();
    let mut found = HashMap::new();
    for item in &model.items {
        let own = model.name.clone();
        match *item {
            ModelItem::ModelPathDef(id) => {
                let path = ast.get(id).clone();
                let Some((relation, target)) = relation(&path.relation_name) else {
                    continue;
                };
                let predicate = opened(ast, module, path.predicate, template, None);
                found.insert(
                    path.name,
                    Member::Path {
                        own,
                        relation,
                        target,
                        predicate,
                    },
                );
            }
            ModelItem::ModelMemberDef(id) => {
                let member = ast.get(id);
                let (name, mut value) = (member.name.clone(), member.expression);
                // The reader may have no relationship of this name, or a different one.
                // Local calls keep their ordinary predicate bindings and source records.
                if imported {
                    value = opened(ast, module, value, template, None);
                }
                if totals::calls_total(ast, value.raw()) {
                    value = totals::without_aggregates(ast, (&own, &name), value, &mut found);
                }
                found.insert(name, Member::Value { own, value });
            }
        }
    }
    found
}

/// A relationship, and the place of the module that declares it.
pub type Template = (usize, Id<RelationshipTemplate>);

/// The relationship that a module, by its place, calls so.
pub type Templates<'a> = &'a dyn Fn(&Ast, usize, &str) -> Option<Template>;

/// `predicate`, written in `module`, with the body of each relationship in the place of its call.
fn opened(
    ast: &mut Ast,
    module: usize,
    predicate: Expr,
    template: Templates<'_>,
    nesting: Option<(i64, &Cell<i64>)>,
) -> Expr {
    let mut visit = |ast: &mut Ast, _: NodeId, rebuilt: NodeId| {
        let Some(call) = ast.cast::<CallExpr>(rebuilt) else {
            return rebuilt;
        };
        let NameOrDotted::NameExpr(callee) = ast.get(call).callee else {
            return rebuilt;
        };
        let arguments: Option<Vec<String>> = (ast.get(call).arguments.iter())
            .map(|argument| match argument {
                Expr::NameExpr(id) => Some(ast.get(*id).name.clone()),
                _ => None,
            })
            .collect();
        let (Some((module, found)), Some(arguments)) =
            (template(ast, module, &ast.get(callee).name), arguments)
        else {
            return rebuilt;
        };
        // Model reads precede relationship composition. Bound the work of each outer call
        // until composition can report a cycle or an oversized body. Forwarding a call
        // adds depth only. Every branching body keeps at least one node in the result.
        let budget = Cell::new(_MAX_EXPANSION_NODES);
        let (depth, left) = nesting.unwrap_or((0, &budget));
        let body = ast.get(found).body;
        let forwards = matches!(body, Expr::CallExpr(id) if ast.get(id).arguments.iter()
            .all(|arg| matches!(arg, Expr::NameExpr(_))));
        if depth >= _MAX_EXPANSION_DEPTH || left.get() < i64::from(!forwards) {
            left.set(-1);
            return rebuilt;
        }
        left.set(left.get() - i64::from(!forwards));
        let body = opened(ast, module, body, template, Some((depth + 1, left)));
        if left.get() < 0 {
            // Discard the whole attempted expansion, including any completed siblings.
            return rebuilt;
        }
        let rows: HashMap<String, String> = (ast.get(found).parameters.iter())
            .map(|parameter| ast.get(*parameter).name.clone())
            .zip(arguments)
            .collect();
        _rebuild(
            ast,
            body.raw(),
            &mut |ast, _, rebuilt| {
                let span = span(ast, rebuilt).clone();
                match ast.node(rebuilt) {
                    Node::NameExpr(node) => match rows.get(&node.name) {
                        Some(name) => {
                            let name = name.clone();
                            ast.push(NameExpr { span, name }).raw()
                        }
                        None => rebuilt,
                    },
                    Node::DottedNameExpr(node) => match rows.get(&node.parts[0]) {
                        Some(row) => {
                            let mut parts = node.parts.clone();
                            parts[0].clone_from(row);
                            ast.push(DottedNameExpr { span, parts }).raw()
                        }
                        None => rebuilt,
                    },
                    _ => rebuilt,
                }
            },
            None,
        )
    };
    let raw = _rebuild(ast, predicate.raw(), &mut visit, None);
    Expr::of(ast, raw).unwrap_or(predicate)
}

/// Writes the queries of `script`, a file, without what they read of `models`; `templates` holds its
/// relationships as their readers see them.
pub fn read_script_members(
    ast: &mut Ast,
    script: Id<Script>,
    models: &[Id<ModelDef>],
    uses: &[Arc<AnyUseInfo>],
    tests: &HashMap<NodeId, Id<AnyExpr>>,
    observer: OccurrenceObserver<'_>,
    expanded: &Cell<i64>,
) -> ScriptReads {
    let mut relations = FileRelations::of(ast, script, models);
    let occurrences = Cell::new(1 + _last_occurrence(ast, script.raw()));
    let (mut reads, mut refused) = (ModelReads::default(), Vec::new());
    let remedies = RefCell::default();
    let (mut script, mut uses, mut tests) = (script, uses.to_vec(), tests.clone());
    if !totals::hides_total(ast, script) {
        let rules = ReadRules {
            remedies: &remedies,
            relations: &|ast, name| relations.relation(ast, name),
            names: &|ast, name, parts| relations.known(ast, name, parts),
            parameters: &BTreeSet::new(),
            tests: &tests,
            occurrences: &occurrences,
            expanded,
        };
        let shares = (models.iter()).any(|model| totals::calls_total(ast, model.raw()));
        let found = totals::script_totals(ast, script, &rules, &uses, shares, &mut *observer);
        for (owner, _) in &found.refused {
            reads.refused.push(span(ast, *owner).clone());
        }
        refused = found.refused;
        reads.totals = found.totals;
        if found.script != script {
            script = found.script;
            relations = FileRelations::of(ast, script, models);
        }
        (uses, tests) = (found.uses, found.tests);
    }
    let mut written = ast.get(script).clone();
    let mut owners: HashMap<NodeId, TableDefOrQueryDef> = HashMap::new();
    for definition in &mut written.definitions {
        let Some(owner) = TableDefOrQueryDef::of(*definition) else {
            continue;
        };
        if refused.iter().any(|(refused, _)| *refused == owner.raw()) {
            continue;
        }
        let (name, parameters) = match owner {
            TableDefOrQueryDef::TableDef(id) => (ast.get(id).name.clone(), BTreeSet::new()),
            TableDefOrQueryDef::QueryDef(id) => {
                let node = ast.get(id);
                let parameters = node.parameters.iter();
                let parameters = parameters.map(|id| ast.get(*id).name.clone()).collect();
                (node.name.clone(), parameters)
            }
        };
        let Some(body) = body_of(ast, owner.raw()) else {
            continue;
        };
        let rules = ReadRules {
            remedies: &remedies,
            relations: &|ast, name| relations.relation(ast, name),
            names: &|ast, name, parts| relations.known(ast, name, parts),
            parameters: &parameters,
            tests: &tests,
            occurrences: &occurrences,
            expanded,
        };
        match read_members(ast, &name, &body, &rules, Some(&mut *observer)) {
            Ok(None) => {}
            Ok(Some(found)) => {
                let next = with_reads(ast, owner.raw(), found.body);
                if let Some((next, node)) = Definition::of(ast, next)
                    .and_then(|next| Some((next, TableDefOrQueryDef::of(next)?)))
                {
                    owners.insert(owner.raw(), node);
                    *definition = next;
                    reads.push(found.reads);
                }
            }
            Err(found) => {
                reads.refused.push(body.span.clone());
                refused.push((owner.raw(), found));
            }
        }
    }
    reads.remedies = remedies.into_inner();
    if owners.is_empty() {
        return ScriptReads {
            script,
            uses,
            reads,
            refused,
        };
    }
    let uses = (uses.iter())
        .map(|used| match owners.get(&used.owner.raw()) {
            Some(owner) => rebound_use(ast, used, *owner),
            None => Arc::clone(used),
        })
        .collect();
    ScriptReads {
        script: ast.push(written),
        uses,
        reads,
        refused,
    }
}

/// `owner`, a table, a query or a body, with `body` in place of its own.
pub fn with_reads(ast: &mut Ast, owner: NodeId, body: SelectBody) -> NodeId {
    macro_rules! with {
        ($node:expr) => {{
            let mut node = $node;
            if let SelectFrom::FromClause(from) = body.from_clause {
                node.from_clause = from.into();
            }
            node.where_clause = body.where_clause;
            node.group_by_clause = body.group_by_clause;
            node.select_items = body.select_items;
            node.order_by_clause = body.order_by_clause;
            node.satisfying_clause = body.satisfying_clause;
            node.qualify_clause = body.qualify_clause;
            node.let_clause = body.let_clause;
            node.named_windows = body.named_windows;
            node.join_clauses = body.join_clauses;
            node
        }};
    }
    if let Some(id) = ast.cast::<TableDef>(owner) {
        let node = with!(ast.get(id).clone());
        ast.push(node).raw()
    } else if let Some(id) = ast.cast::<QueryDef>(owner) {
        let node = with!(ast.get(id).clone());
        ast.push(node).raw()
    } else {
        ast.push(body).raw()
    }
}

/// `script` with each `any(TEST for x in INPUT.NAME)` whose NAME is a path of INPUT's model, by what
/// `is_path` says of the relation of INPUT, or one path after another, as the test `any(TEST for x in ...)` of the rows of a
/// relation: `INPUT.NAME` names none, and a list of a row has no name of a path.
pub fn path_tests(
    ast: &mut Ast,
    script: Id<Script>,
    is_path: &dyn Fn(&str, &str) -> bool,
) -> Id<Script> {
    let mut selected: HashSet<NodeId> = HashSet::new();
    for owner in _tree_nodes(ast, script.raw()) {
        // The condition of a check reads the rows of its body.
        let check = ast.cast::<CheckRuleDef>(owner).map(|check| ast.get(check));
        let read = check.map_or(owner, |check| check.body.raw());
        let Some(body) = body_of(ast, read) else {
            continue;
        };
        let aliases: HashMap<&String, &String> = (body.naming_declarations.iter())
            .map(|id| ast.get(*id))
            .filter_map(|naming| match naming.expression {
                Expr::NameExpr(id) => Some((&naming.name, &ast.get(id).name)),
                _ => None,
            })
            .collect();
        let (inputs, _) = inputs_of(ast, &body);
        for node in _tree_nodes(ast, owner) {
            let Some(generator) = path_test_of(ast, node) else {
                continue;
            };
            let [first, second, ..] = &ast.get(generator).source[..] else {
                continue;
            };
            let is_path = |relation: &String, name: &str| {
                is_path(aliases.get(relation).copied().unwrap_or(relation), name)
            };
            let found = match inputs.get(first) {
                Some(relation) => is_path(relation, second),
                // One path after another, which the reader refuses.
                None => inputs.values().any(|relation| is_path(relation, first)),
            };
            if found {
                selected.insert(node);
            }
        }
    }
    if selected.is_empty() {
        return script;
    }
    let rebuilt = _rebuild(
        ast,
        script.raw(),
        &mut |ast, before, after| {
            if !selected.contains(&before) {
                return after;
            }
            let Some(generator) = path_test_of(ast, after) else {
                return after;
            };
            let generator = ast.get(generator).clone();
            let span = span(ast, after).clone();
            ast.push(AnyExpr {
                span,
                predicate: generator.body,
                binding_name: generator.binding_name,
                binding_span: generator.binding_span,
                relation_name: generator.source.join("."),
                relation_span: generator.source_span,
            })
            .raw()
        },
        None,
    );
    ast.cast(rebuilt).unwrap_or(script)
}

/// As [`path_tests`], of a file: by the paths of its own models.
pub fn file_path_tests(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    let paths: HashSet<(String, String)> = (ast.get(script).models.iter())
        .flat_map(|model| path_names(ast, *model))
        .collect();
    path_tests(ast, script, &|relation, name| {
        paths.contains(&(relation.to_owned(), name.to_owned()))
    })
}

/// The generator of `node` where it is `any(TEST for x in ...)`.
fn path_test_of(ast: &Ast, node: NodeId) -> Option<Id<GeneratorExpr>> {
    let generator = generator_of(ast, node)?;
    let call = ast.get(ast.cast::<CallExpr>(node)?);
    let NameOrDotted::NameExpr(callee) = call.callee else {
        return None;
    };
    (ast.get(callee).name == "any" && ast.get(generator).condition.is_none()).then_some(generator)
}

/// The paths of `model`, each with the name of the model.
#[must_use]
pub fn path_names(ast: &Ast, model: Id<ModelDef>) -> Vec<(String, String)> {
    let model = ast.get(model);
    (model.items.iter())
        .filter_map(|item| match *item {
            ModelItem::ModelPathDef(id) => Some((model.name.clone(), ast.get(id).name.clone())),
            ModelItem::ModelMemberDef(_) => None,
        })
        .collect()
}

/// What a module does to the names in its queries. Where a `def` call has an error, which the
/// analysis of the models' own queries reports, all calls stay, and the rest is done: a query that
/// reads another member knows no `any(...)` over a group as it is written.
pub type Normalize<'a> = &'a mut dyn FnMut(&mut Ast, Id<Script>) -> Id<Script>;

/// `models` with the constants and `def` calls of `script`, their module, read as in its queries,
/// which `normalize` reads.
pub fn model_texts(
    ast: &mut Ast,
    models: &[Id<ModelDef>],
    script: Id<Script>,
    normalize: Normalize<'_>,
) -> Vec<Id<ModelDef>> {
    if models.is_empty() {
        return Vec::new();
    }
    // One query holds the texts of a model, each as an output.
    let mut whole = ast.get(script).clone();
    whole.models.clear();
    (whole.definitions).retain(|definition| {
        !matches!(
            definition,
            Definition::TableDef(_)
                | Definition::QueryDef(_)
                | Definition::SetRelationDef(_)
                | Definition::BlockRelationDef(_)
        )
    });
    for &model in models {
        let node = ast.get(model).clone();
        let from_clause = ast.push(FromClause {
            span: node.span.clone(),
            source_name: node.name.clone(),
            binding_name: None,
        });
        let select_items = (node.items.iter())
            .map(|item| {
                let (span, name, expression) = match *item {
                    ModelItem::ModelPathDef(id) => {
                        let path = ast.get(id);
                        (path.span.clone(), path.name.clone(), path.predicate)
                    }
                    ModelItem::ModelMemberDef(id) => {
                        let member = ast.get(id);
                        (member.span.clone(), member.name.clone(), member.expression)
                    }
                };
                ast.push(SelectItem {
                    span,
                    alias: Some(name),
                    expression,
                })
            })
            .collect();
        let query = ast.push(QueryDef {
            span: node.span,
            name: node.name,
            from_clause,
            where_clause: None,
            group_by_clause: None,
            select_items,
            order_by_clause: None,
            limit_clause: None,
            satisfying_clause: None,
            qualify_clause: None,
            let_clause: None,
            named_windows: Vec::new(),
            join_clauses: Vec::new(),
            distinct_clause: None,
            naming_declarations: Vec::new(),
            join_filters: Vec::new(),
            parameters: Vec::new(),
        });
        whole.definitions.push(Definition::QueryDef(query));
    }
    let whole = ast.push(whole);
    let read = normalize(ast, whole);
    let queries: Vec<Id<QueryDef>> = (ast.get(read).definitions.iter())
        .filter_map(|definition| match *definition {
            Definition::QueryDef(id) => Some(id),
            _ => None,
        })
        .collect();
    if queries.len() != models.len() {
        return models.to_vec();
    }
    (models.iter().zip(queries))
        .map(|(&model, query)| {
            let texts: Vec<Expr> = (ast.get(query).select_items.iter())
                .map(|item| ast.get(*item).expression)
                .collect();
            let mut node = ast.get(model).clone();
            for (item, text) in node.items.iter_mut().zip(texts) {
                *item = match *item {
                    ModelItem::ModelPathDef(id) => {
                        let mut path = ast.get(id).clone();
                        path.predicate = text;
                        ModelItem::ModelPathDef(ast.push(path))
                    }
                    ModelItem::ModelMemberDef(id) => {
                        let mut member = ast.get(id).clone();
                        member.expression = text;
                        ModelItem::ModelMemberDef(ast.push(member))
                    }
                };
            }
            ast.push(node)
        })
        .collect()
}
