//! Whether an aggregate reads each stored row at most once, asked relation by relation.
//!
//! A reader of a relation takes some of its columns and holds others constant, as its GROUP BY
//! keys. The answer is yes, by the declared keys that prove it, or no, because of a JOIN. It is
//! the proof of one query: only an input counts as one row where the same question about the
//! columns read from it has the answer yes. Files and projects describe their relations
//! ([`Relations`]) and ask the same [`Once`]; nothing but the answers crosses a relation's border.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::mem;
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind as Kind, AuthoredWindowFrameExclusion as Exclusion, CallExpr,
    CapturedFieldExpr, Expr, Id, LiteralValue, WindowExpr, WindowFrameBoundKind as Bound,
    WindowFrameUnit,
};
use pietto_diag::errors::Diagnostic;

use super::{
    Closure, FileRows, Named, OneValue, OrderedRelation, ROW, RowFacts, RowFieldFact, RowJoin,
    RowRule, any_expression, any_output, any_value, captured_name, close, constant, flag_atom,
    joined_name, joined_rows, renamed, row_of, same_value, whole_input, whole_row,
};
use crate::py::{SourceDefOrTableDefOrQueryDef as Relation, TableDefOrQueryDef};
use crate::semantic::aggregates::{
    COUNT_AGGREGATE_NAME, GROUP_TEST_AGGREGATE_NAMES, MAX_AGGREGATE_NAME, MIN_AGGREGATE_NAME,
    ORDERED_VALUE_AGGREGATE_NAMES, STRING_AGGREGATE_NAME, SUM_AGGREGATE_NAME, branch_values,
    callee_name, child_expressions, counts_each_row, list_generator_of,
    semantic_aggregate_call_name, simple_callee,
};
use crate::semantic::grouping_sets::{is_flag, sets_of, together as sets_read_together};
use crate::semantic::join_fanout::{FanOutProof, OfValue};
use crate::semantic::join_rows::{
    _null_propagating_call, _only_null, _syntax, _unknown, Atom, IntConst, LeafKey, Literal, Shape,
    Values, always_null, expression_values, never_true,
};
use crate::semantic::member_reads::{CallKey, ModelReads, call_key, paths_relied};
use crate::semantic::model_members::is_hidden_query;
use crate::semantic::premises::{PremiseRole, SourceKey};
use crate::semantic::source_connectors::_callee_name;

/// The questions that one answer may rest on; the answer to one that rests on more is not known.
const QUESTIONS: usize = 4096;

/// The most values of one conditional that are read with the test of each.
const BRANCHES: usize = 256;

/// The most combinations of the values of its conditionals by which one value is judged.
const CASES: usize = 64;

/// The same of several columns, or windows, that are read together: each combination is a question
/// about them.
const COLUMN_CASES: usize = 8;

/// The most groups of these where they are more, by the values that they read alike.
const GROUPS: usize = 32;

/// The most values of a `coalesce` that one behind them is said to replace: less proves no more.
const REPLACED: usize = 8;

/// The most cases that show the same stored values which are judged each by itself.
const ALIKE: usize = 8;

/// The aggregate windows that can show one value on every row of a partition.
const TOTALS: [&str; 5] = ["sum", "count", "avg", "min", "max"];

/// The windows that show the value of a row that their frame names, one for many rows.
const PICKS: [&str; 3] = ["first_value", "last_value", "nth_value"];

/// What a reader asks of a relation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    Columns(Columns),
    Value(Value),
    Fixed(Fixed),
    List(List),
}

/// Whether the rows with one value in each of `held` show one value of `column`, or of a
/// conditional in it: a `max` of it over them is that value then, and no new one. The proof has the
/// keys that say so.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Fixed {
    pub column: String,
    pub held: BTreeSet<String>,
}

/// What a `sum` reads of the elements of one list of its row.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct List {
    pub column: Expr,
    pub fields: BTreeSet<String>,
}

/// The columns of a relation that a reader takes: does it read each stored row behind `read` once?
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Columns {
    pub read: BTreeSet<String>,
    /// Those with one value in all the rows that it reads together.
    pub held: BTreeSet<String>,
    /// Those that are not None in any row that it reads.
    pub filled: BTreeSet<String>,
    /// Only for a relation that has several grouping sets behind it.
    pub sets: Option<Box<OfSets>>,
    /// The columns by whose values alone it tells two rows apart, as GROUP BY and DISTINCT do.
    pub apart: Option<BTreeSet<String>>,
    /// Whether it reads them in the test of a constant, which is a value of the row that they are
    /// of: so is a constant in one of them.
    pub tests: bool,
    /// Whether it reads them beside a value of another row, as `price * qty`: what stands there for
    /// a missing `qty`, as the `0` of `coalesce(qty, 0)`, is a value of the row of `qty` then.
    pub beside: bool,
    /// Whether it adds up the one that it reads, so that a row with 0 there is as good as none.
    pub zero: bool,
}

/// What a reader of [`Columns`] knows of the grouping sets of its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct OfSets {
    /// The columns that have one value in all of the rows.
    pub values: BTreeMap<String, OneValue>,
    /// The one set whose rows it reads, as places among the keys.
    pub set: Option<Vec<usize>>,
}

/// The value that an aggregate or a window of a relation reads from the relation's own input.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Value {
    pub value: Expr,
    /// The GROUP BY or PARTITION BY keys.
    pub held: Vec<Expr>,
    /// Whether it reads the groups of the relation, as a window does, not the rows before them.
    pub groups: bool,
    /// Whether it is a `sum`, which is one of the rows of each branch of a conditional and one of
    /// the others: a constant branch counts its rows.
    pub sum: bool,
    /// Whether it is the `sum` of a group, which a row with 0 leaves as it is.
    pub zero: bool,
    /// More fields that are held, by their names in the rows that it reads.
    pub names: BTreeSet<String>,
    /// The fields of an earlier query that groups by these alone, if it reads the groups of one.
    pub apart: Option<BTreeSet<String>>,
    /// Whether it asks for the rows of the inputs whose fields `value` names, and for no stored row
    /// behind them: a measure of a model is a total over the rows of its relation.
    pub rows: bool,
    /// Whether a row counts only where `value` is not None.
    pub filled: bool,
}

/// The proof that rows are read once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proof {
    /// The declared keys that it rests on.
    pub keys: Vec<SourceKey>,
    /// The held columns that it needs.
    pub held: BTreeSet<String>,
    /// The fields that a `let` captures, as in `RowFacts::outer`, of which the row has one value.
    pub outer: BTreeSet<String>,
    /// What a `let` shows is one of these captured fields: a value of the outer row, which must be
    /// there once, and none of its own row.
    pub captured: Option<BTreeSet<String>>,
}

impl Proof {
    /// Of the rows that have the one value or the other; whether both are of one kind of row, the
    /// relation's own or the one that it captures.
    #[must_use]
    fn join(&mut self, other: &Self) -> bool {
        self.keys.extend(&other.keys);
        self.held.extend(other.held.iter().cloned());
        self.outer.retain(|name| other.outer.contains(name));
        match (&mut self.captured, &other.captured) {
            (None, None) => true,
            (Some(fields), Some(more)) => {
                fields.retain(|name| more.contains(name));
                !fields.is_empty()
            }
            _ => false,
        }
    }
}

/// Where rows are repeated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeats<R> {
    pub relation: R,
    pub cause: Cause,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The relation reads them repeated from its input `place`; `answer` is that answer's place
    /// among those of the memo. Where `alone`, its own JOINs would repeat none of them.
    Input {
        place: usize,
        answer: usize,
        alone: bool,
    },
    /// Its JOINs show a row of `repeated` once for each row of `repeating`.
    Joins {
        repeated: Vec<Side>,
        repeating: Vec<Side>,
    },
    /// Each row of a partition shows the value of this window.
    Window(Id<WindowExpr>),
    /// It has the groups of several grouping sets, and its reader takes rows of these together, as
    /// places among its sets.
    Sets(Vec<usize>),
    /// The facts of the relation are not known.
    Unknown,
}

/// One input of a JOIN that repeats rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub place: usize,
    /// The fields of a key that holds for each row, and the output that shows each.
    pub key: Option<Vec<(String, Option<String>)>>,
}

pub type Answer<R> = Result<Arc<Proof>, Arc<Repeats<R>>>;

/// The keys by which the JOINs of a query themselves show each row that an aggregate of it reads
/// once, if they do: that of its whole argument, or that of the inputs at some places which one
/// value of it reads, the argument itself or a branch of it.
pub type Own<'o> = dyn Fn(Expr, Option<(Expr, &BTreeSet<usize>)>) -> Option<Vec<SourceKey>> + 'o;

/// The proofs that an answer yes is made of.
type Proofs<R> = Result<Vec<Arc<Proof>>, Arc<Repeats<R>>>;

/// What the rows of a relation are made of.
#[derive(Clone, Debug)]
pub enum Body<R> {
    /// Rows that are themselves: of a source, VALUES, a list, a table function, a walk.
    Own,
    Select(Select<R>),
    /// The rows of each of `branches`, with its column for each of `columns`. An `except` or
    /// `intersect` has the one that its rows come from.
    Branches {
        columns: Vec<String>,
        branches: Vec<(R, Vec<String>)>,
        distinct: bool,
    },
    Unknown,
}

impl<R: Clone> Body<R> {
    /// The relations that it reads.
    #[must_use]
    pub fn inputs(&self) -> Vec<R> {
        match self {
            Self::Own | Self::Unknown => Vec::new(),
            Self::Select(select) => select
                .inputs
                .iter()
                .map(|(_, input)| input.clone())
                .collect(),
            Self::Branches { branches, .. } => {
                branches.iter().map(|(branch, _)| branch.clone()).collect()
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Select<R> {
    pub definition: TableDefOrQueryDef,
    /// The binding of each input, in the order of FROM and the JOINs.
    pub inputs: Vec<(String, R)>,
    pub joins: Vec<RowJoin>,
    /// As [`OrderedRelation`] reads them.
    pub captured: HashMap<Id<CapturedFieldExpr>, RowFieldFact>,
    pub reads: HashMap<Expr, Vec<(String, String)>>,
    pub calls: HashMap<Expr, Expr>,
    /// The one of its grouping sets that is read, if it is one.
    pub set: Option<Vec<usize>>,
    /// Those of `definition`, which each question about its rows reads.
    pub named: Named,
}

/// The relations of a file or a project.
pub trait Relations {
    type Id: Clone + Eq + Hash;
    /// What the rows of `relation` are made of.
    fn body(&mut self, relation: &Self::Id) -> Arc<Body<Self::Id>>;
    /// The fields of its rows, if known: what else is said of them may be missing.
    fn fields(&mut self, relation: &Self::Id) -> Option<Arc<RowFacts>>;
    /// Whether its rows have the field `name`, as far as is known.
    fn has_field(&mut self, relation: &Self::Id, name: &str) -> bool {
        (self.fields(relation)).is_some_and(|rows| rows.open || rows.fields.contains_key(name))
    }
    /// The facts of its rows, if known.
    fn rows(&mut self, ast: &Ast, relation: &Self::Id) -> Option<Arc<RowFacts>>;
    /// The relation whose rows `read` collects into a list.
    fn collected(&mut self, _read: Expr) -> Option<Self::Id> {
        None
    }
}

/// The answers so far.
#[derive(Debug)]
pub struct Memo<R> {
    bodies: HashMap<R, Arc<Body<R>>>,
    /// Whether a relation or one that it reads can show a stored row twice.
    repeating: HashMap<R, bool>,
    /// Whether it or one that it reads has several grouping sets.
    sets: HashMap<R, bool>,
    /// The fields of what a relation reads, of all its JOIN rows.
    named: HashMap<R, Arc<RowFacts>>,
    /// The constants that some rows of a relation have in a column.
    constants: HashMap<(R, String), Constant>,
    /// For a relation the rules by which an input of it fixes, in some rows, a field that leads on
    /// to others, and what these rest on.
    led: HashMap<R, (Vec<RowRule>, Rests)>,
    /// The facts of the JOIN rows that a reader takes, by what is left of each JOIN.
    joined: HashMap<(R, Vec<Kind>, BTreeSet<usize>), Arc<RowFacts>>,
    /// The names of the fields of each input of a relation with a JOIN, as [`whole_input`].
    wholes: HashMap<(R, usize), Arc<Vec<String>>>,
    tests: Tests,
    needs: Needs,
    answers: Answers<R>,
    /// The names of the relations that a set operation or an `in` reads by their columns.
    pub(super) counted: Option<HashSet<String>>,
    /// The aggregates of the relation whose refusals were asked for last.
    pub(super) asked: Option<(TableDefOrQueryDef, Arc<[Asked]>)>,
}

/// Whether each test, read with `let` names or without, is never true, by what its fields can be.
type Tests = RefCell<HashMap<(Expr, bool), Test>>;

/// The fields without which each value of a relation is None.
type Needs = RefCell<NeededFields>;

#[derive(Debug, Default)]
struct NeededFields {
    fields: HashMap<(TableDefOrQueryDef, Expr), Vec<String>>,
    /// What each value of `last` is without each field.
    known: HashMap<String, Possible>,
    last: Option<TableDefOrQueryDef>,
}

#[derive(Debug)]
struct Test {
    fields: Vec<String>,
    never: HashMap<Vec<Values>, bool>,
}

/// Each with the questions that it rests on.
type Answers<R> = IndexMap<(R, Ask), (Answer<R>, Rests)>;

/// The answers that one is made of.
#[derive(Clone, Debug, Default)]
struct Rests {
    /// Their places in the memo.
    read: Vec<usize>,
    /// No fewer than the questions that they rest on, or more than [`QUESTIONS`].
    most: usize,
}

impl Rests {
    fn extend(&mut self, more: &Self) {
        self.read.extend(&more.read);
        self.most = self.most.saturating_add(more.most);
    }
}

impl<R> Default for Memo<R> {
    fn default() -> Self {
        Self {
            bodies: HashMap::new(),
            repeating: HashMap::new(),
            sets: HashMap::new(),
            named: HashMap::new(),
            constants: HashMap::new(),
            led: HashMap::new(),
            joined: HashMap::new(),
            wholes: HashMap::new(),
            tests: Tests::default(),
            needs: Needs::default(),
            answers: IndexMap::new(),
            counted: None,
            asked: None,
        }
    }
}

impl<R: Eq + Hash> Memo<R> {
    /// The place of an answer and the answer, if it is known.
    fn known(&self, item: &(R, Ask), rests: &mut Rests) -> Option<(usize, &Answer<R>)> {
        let (place, _, (answer, own)) = self.answers.get_full(item)?;
        rests.read.push(place);
        rests.most = rests.most.saturating_add(own.most);
        Some((place, answer))
    }

    /// Whether an answer rests on [`QUESTIONS`] at most, each counted once.
    fn bounded(&self, rests: &Rests) -> bool {
        if rests.most < QUESTIONS {
            return true;
        }
        let mut seen: HashSet<usize> = HashSet::new();
        let mut pending = rests.read.clone();
        while let Some(place) = pending.pop() {
            if !seen.insert(place) {
                continue;
            }
            if seen.len() > QUESTIONS {
                return false;
            }
            if let Some((_, (_, rests))) = self.answers.get_index(place) {
                pending.extend(&rests.read);
            }
        }
        true
    }

    /// The relations through which `repeats` came, the one that has the JOIN last.
    #[must_use]
    pub fn chain<'a>(&'a self, repeats: &'a Repeats<R>) -> Vec<&'a Repeats<R>> {
        let mut chain = vec![repeats];
        while let Some(Cause::Input { answer, .. }) = chain.last().map(|last| &last.cause) {
            let Some((_, (Err(next), _))) = self.answers.get_index(*answer) else {
                break;
            };
            chain.push(next);
        }
        chain
    }
}

/// One aggregate or aggregate window of a relation that must read each row once.
#[derive(Clone, Debug)]
pub struct Asked {
    pub site: Expr,
    pub ask: Ask,
    /// Of a measure, what it adds: the keys that say the stored rows behind that are read once are
    /// its premises too. No answer no, which the model has had.
    pub adds: Option<Ask>,
    /// Whether a row that is read twice changes nothing, so that there is nothing to answer.
    pub free: bool,
}

/// Every aggregate and aggregate window whose value `definition` selects or tests, in source
/// order, without those that a repeated row does not change: `count()` counts the rows that the
/// query names, and `min`, `max`, `count_distinct`, `any` and `all` read a set of values. `first`
/// and `last` prove their order. One that `models` has as part of a measure asks for the rows of the
/// measure's relation, `count()` too.
#[must_use]
pub fn asked(ast: &Ast, definition: TableDefOrQueryDef, models: &ModelReads) -> Vec<Asked> {
    let asks = |node| {
        matches!(node, Expr::WindowExpr(_))
            || semantic_aggregate_call_name(ast, node).is_some()
            || ask_of_list(ast, node).is_some()
    };
    if !any_value(ast, definition, &asks) {
        return Vec::new();
    }
    let (empty, captured, reads) = (RowFacts::default(), HashMap::new(), HashMap::new());
    let calls = HashMap::new();
    let relation = OrderedRelation::new(ast, definition, &empty, &captured, &reads, &calls);
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut pending: Vec<Expr> = (relation.outputs.values().copied())
        .chain(relation.qualify)
        .collect();
    while let Some(node) = pending.pop() {
        let node = relation.resolve(node, false);
        if !seen.insert(node) {
            continue;
        }
        if let Some(list) = ask_of_list(ast, node) {
            found.push(Asked {
                site: node,
                ask: Ask::List(list),
                adds: None,
                free: false,
            });
            continue;
        }
        let ask = match node {
            Expr::CallExpr(call) if semantic_aggregate_call_name(ast, node).is_some() => {
                let models = models.rows_of(&ast.get(call).span);
                let name = semantic_aggregate_call_name(ast, node).unwrap_or_default();
                let rows = models.filter(|_| counts_each_row(&name));
                // One question for the groups of each grouping set.
                for group in relation.keys_of_groups() {
                    let own = ask_of_call(ast, call, Some(&group.keys)).map(Ask::Value);
                    let measured = rows.as_ref().map(|rows| {
                        Ask::Value(Value {
                            value: rows.fields,
                            held: group.keys,
                            groups: false,
                            sum: false,
                            zero: false,
                            names: BTreeSet::new(),
                            apart: None,
                            rows: true,
                            filled: rows.present,
                        })
                    });
                    let (ask, adds) = match measured {
                        Some(ask) => (Some(ask), own),
                        None => (own, None),
                    };
                    found.extend(ask.map(|ask| Asked {
                        site: node,
                        ask,
                        adds,
                        free: rows.is_some_and(|rows| rows.free),
                    }));
                }
                continue;
            }
            Expr::WindowExpr(window) => Some(ask_of_window(ast, &relation, window)),
            _ => None,
        };
        match ask {
            Some(ask) => found.extend(ask.map(|ask| Asked {
                site: node,
                ask: Ask::Value(ask),
                adds: None,
                free: false,
            })),
            None => pending.extend(child_expressions(ast, node)),
        }
    }
    found.sort_by_key(|asked| {
        let span = crate::py::span(ast, asked.site.raw());
        (span.line, span.column)
    });
    found
}

/// Whether a repeated row changes an aggregate, as [`asked`] tells them.
#[must_use]
pub fn is_asked(ast: &Ast, call: Id<CallExpr>) -> bool {
    ask_of_call(ast, call, None).is_some()
}

/// The question of a `sum` over the elements of a list, if it adds a field of them.
fn ask_of_list(ast: &Ast, node: Expr) -> Option<List> {
    let generator = ast.get(list_generator_of(ast, node)?);
    let Expr::CallExpr(call) = node else {
        return None;
    };
    let mut fields = BTreeSet::new();
    let mut pending = vec![generator.body];
    while let Some(node) = pending.pop() {
        match node {
            Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
                [row, field] if *row == generator.binding_name => _ = fields.insert(field.clone()),
                _ => {}
            },
            _ => pending.extend(child_expressions(ast, node)),
        }
    }
    let sum = simple_callee(ast, call) == Some(SUM_AGGREGATE_NAME);
    (sum && !fields.is_empty()).then(|| {
        Some(List {
            column: Expr::DottedNameExpr(generator.source_read?),
            fields,
        })
    })?
}

/// The question of one aggregate call, if it has one.
fn ask_of_call(ast: &Ast, call: Id<CallExpr>, group: Option<&[Expr]>) -> Option<Value> {
    let name = semantic_aggregate_call_name(ast, Expr::CallExpr(call))?;
    let arguments = &ast.get(call).arguments;
    let value = *arguments.first().filter(|_| counts_each_row(&name))?;
    Some(Value {
        value,
        held: group.unwrap_or_default().to_vec(),
        groups: false,
        sum: name == SUM_AGGREGATE_NAME,
        zero: name == SUM_AGGREGATE_NAME,
        names: BTreeSet::new(),
        apart: None,
        rows: false,
        filled: true,
    })
}

fn ask_of_window(
    ast: &Ast,
    relation: &OrderedRelation<'_>,
    window: Id<WindowExpr>,
) -> Option<Value> {
    let name = ast.get(window).identity.name.as_str();
    let value = *(ast.get(ast.get(window).call).arguments.first())
        .filter(|_| [SUM_AGGREGATE_NAME, COUNT_AGGREGATE_NAME, "avg"].contains(&name))?;
    Some(Value {
        value,
        held: relation.specification(window).0,
        groups: relation.group.is_some(),
        sum: name == SUM_AGGREGATE_NAME,
        zero: false,
        names: BTreeSet::new(),
        apart: None,
        rows: false,
        filled: true,
    })
}

/// Asks and remembers.
pub struct Once<'a, S: Relations> {
    pub ast: &'a Ast,
    pub relations: &'a mut S,
    pub memo: &'a mut Memo<S::Id>,
}

/// The proofs that some rows are read once, or what repeats them, if that is known.
type Judged<R> = Result<Vec<Arc<Proof>>, Option<Arc<Repeats<R>>>>;

/// The questions about inputs that must be answered first.
type Asks<R> = Vec<(R, Ask)>;

/// The declared keys that fix a value, and every name that this needs.
type Needed = (Vec<SourceKey>, HashSet<String>);

/// The declared keys that make a value that of some groups, and whether they do in each.
type Shown = (Vec<SourceKey>, bool);

enum Missing<R> {
    /// A yes to it is the answer.
    Same((R, Ask)),
    All(Asks<R>),
}

/// What is known of the answer to a question that waits for others.
struct Open<R> {
    /// A yes to it is the answer.
    same: Option<(R, Ask)>,
    /// The values that it reads, the number of those that are read once, and their proof.
    values: Option<Arc<Cases>>,
    proved: usize,
    proof: Option<Proof>,
    rests: Rests,
}

impl<R> Default for Open<R> {
    fn default() -> Self {
        Self {
            same: None,
            values: None,
            proved: 0,
            proof: None,
            rests: Rests::default(),
        }
    }
}

impl<S: Relations> Once<'_, S> {
    /// Whether `relation`, or one that it reads, can show a stored row twice: it has a JOIN, a
    /// window that shows one total on several rows, or the rows of a `let` for each outer row.
    pub fn repeating(&mut self, relation: &S::Id) -> bool {
        let mut pending = vec![(relation.clone(), false)];
        while let Some((node, entered)) = pending.pop() {
            if !entered && self.memo.repeating.contains_key(&node) {
                continue;
            }
            let body = self.body(&node);
            let inputs = body.inputs();
            if !entered {
                // What reads itself is an error, and may repeat.
                self.memo.repeating.insert(node.clone(), true);
                pending.push((node, true));
                pending.extend(inputs.into_iter().map(|input| (input, false)));
                continue;
            }
            let of_input = (inputs.iter())
                .any(|input| self.memo.repeating.get(input).copied().unwrap_or(true));
            let own = || match &*body {
                Body::Select(select) => {
                    let joins = |join: &RowJoin| !matches!(join.kind, Kind::Semi | Kind::Anti);
                    !select_sets(self.ast, select).is_empty()
                        || select.joins.iter().any(joins)
                        || !select.captured.is_empty()
                        || any_value(
                            self.ast,
                            select.definition,
                            &|node| matches!(node, Expr::WindowExpr(window) if shows_one(self.ast, window)),
                        )
                }
                Body::Unknown => true,
                _ => false,
            };
            let repeats = of_input || own();
            self.memo.repeating.insert(node, repeats);
        }
        (self.memo.repeating.get(relation).copied()).unwrap_or(true)
    }

    /// Whether an input of `relation` can show a stored row twice.
    pub fn repeating_input(&mut self, relation: &S::Id) -> bool {
        let inputs = self.body(relation).inputs();
        inputs.iter().any(|input| self.repeating(input))
    }

    /// The answers to `asks` about `relation`. `own` has the proof of its own query for one of them,
    /// if there is one: that a row of an input is there once.
    pub fn answers(
        &mut self,
        relation: &S::Id,
        asks: Vec<Asked>,
        own: &Own<'_>,
    ) -> Vec<(Expr, Answer<S::Id>)> {
        let proof = |keys| {
            Ok(Arc::new(Proof {
                keys,
                ..Proof::default()
            }))
        };
        let (free, asks): (Vec<_>, Vec<_>) = asks.into_iter().partition(|asked| asked.free);
        let mut found: Vec<_> = (free.into_iter())
            .map(|asked| (asked.site, proof(Vec::new())))
            .collect();
        if !self.repeating(relation) {
            // The rows of a list are those of a relation that this one does not read itself.
            found.extend(asks.into_iter().map(|asked| {
                let answer = match asked.ask {
                    Ask::List(_) => self.answer(relation, asked.ask),
                    _ => proof(Vec::new()),
                };
                (asked.site, answer)
            }));
            return found;
        }
        let mut owned: Vec<_> = (asks.iter())
            .map(|asked| own(asked.site, None).filter(|_| !asked.is_of_rows()))
            .collect();
        // It takes a constant that an input shows for a value of the row of that input, and what a
        // value reads in some rows for what it reads in all.
        self.own_values(relation, &asks, &mut owned, own);
        let inputs = if owned.iter().all(Option::is_none) {
            vec![None; asks.len()]
        } else if self.repeating_input(relation) {
            self.inputs_once(relation, &asks, &owned)
        } else {
            vec![Some(Vec::new()); asks.len()]
        };
        let answers = (asks.into_iter().zip(owned.into_iter().zip(inputs))).map(|(asked, own)| {
            let answer = match own {
                (Some(mut keys), Some(more)) => {
                    keys.extend(more);
                    proof(keys)
                }
                _ => self.answer(relation, asked.ask),
            };
            let answer = match (answer, asked.adds) {
                (Ok(own), Some(adds)) => match self.answer(relation, adds) {
                    Ok(more) => {
                        let mut keys = own.keys.clone();
                        keys.extend(more.keys.iter().filter(|key| !own.keys.contains(key)));
                        proof(keys)
                    }
                    Err(_) => Ok(own),
                },
                (answer, _) => answer,
            };
            (asked.site, answer)
        });
        found.extend(answers);
        found
    }

    /// For each of `asks` that is `owned`, the keys by which each input shows the rows behind what
    /// the ask reads of it once, whatever is held; `None` where that does not prove it.
    fn inputs_once(
        &mut self,
        relation: &S::Id,
        asks: &[Asked],
        owned: &[Option<Vec<SourceKey>>],
    ) -> Vec<Option<Vec<SourceKey>>> {
        let body = self.body(relation);
        let Body::Select(select) = &*body else {
            return vec![None; asks.len()];
        };
        let fields: Vec<_> = (asks.iter().zip(owned))
            .map(|(asked, own)| match (&asked.ask, own) {
                (Ask::Value(value), Some(_)) => self.field(select, value.value),
                _ => None,
            })
            .collect();
        let facts =
            if (fields.iter().zip(owned)).all(|(field, own)| field.is_some() || own.is_none()) {
                None
            } else {
                self.named(relation, select)
            };
        let rows = facts.as_ref().map(|facts| rows_of(self.ast, select, facts));
        (asks.iter().zip(owned).zip(fields))
            .map(|((asked, own), field)| {
                let (Ask::Value(value), Some(_)) = (&asked.ask, own) else {
                    return None;
                };
                let read = match (field, &rows) {
                    (Some(field), _) => vec![(field, false)],
                    (None, None) => return None,
                    (None, Some(rows)) => {
                        let Cases::Each(cases) = self.cases(select, rows, &asked.ask) else {
                            return None;
                        };
                        let mut fields = Vec::new();
                        for case in &cases {
                            let read = Read::of(rows, case, value.groups);
                            if !case.picks.is_empty() || !case.stands.is_empty() || !read.is_plain()
                            {
                                return None;
                            }
                            let read = parts(select, &read.fields)?.into_iter();
                            fields.extend(read.map(|read| (read, case.constant)));
                        }
                        fields
                    }
                };
                let mut keys = Vec::new();
                for ((place, fields), tests) in read {
                    if unnested(select, place).is_some() {
                        return None;
                    }
                    let (place, read) = listed(select, place, fields);
                    let ask = Ask::Columns(Columns {
                        read,
                        tests,
                        ..Columns::default()
                    });
                    let answer = self.answer(&select.inputs.get(place)?.1, ask).ok()?;
                    keys.extend(answer.captured.is_none().then_some(&answer.keys)?);
                }
                Some(keys)
            })
            .collect()
    }

    /// The values that `ask` can read in a row of `relation`, which reads `select`.
    fn cases(
        &mut self,
        select: &Select<S::Id>,
        relation: &OrderedRelation<'_>,
        ask: &Ask,
    ) -> Cases {
        let values: Vec<Expr> = match ask {
            Ask::Value(value) => vec![value.value],
            Ask::Columns(columns) => (columns.read.iter())
                .filter_map(|name| relation.outputs.get(name).copied())
                .collect(),
            Ask::Fixed(_) | Ask::List(_) => Vec::new(),
        };
        // Beside nothing else, a constant leaves nothing to read.
        let alone = matches!(&*values, [value] if relation.field(*value).is_some())
            || matches!(ask, Ask::Columns(columns) if columns.tests);
        let constants = if alone {
            Constants::new()
        } else {
            self.constants(select, relation, &values)
        };
        cases(relation, ask, &constants)
    }

    /// Puts in the place of the proof in `owned` of each of `asks` that reads [`Families::less`] in
    /// some rows the proofs of `own` for each value that it can read, if it has all of them.
    fn own_values(
        &mut self,
        relation: &S::Id,
        asks: &[Asked],
        owned: &mut [Option<Vec<SourceKey>>],
        own: &Own<'_>,
    ) {
        let body = self.body(relation);
        let Body::Select(select) = &*body else {
            return;
        };
        let ast = self.ast;
        let chooses = any_value(ast, select.definition, &|node| match node {
            Expr::ConditionalExpr(_) => true,
            Expr::CallExpr(id) => ["coalesce", "nullif"].contains(&_callee_name(ast, id).as_str()),
            _ => false,
        });
        let is_own = |(_, input): &(String, S::Id)| matches!(*self.body(input), Body::Own);
        if !chooses && select.inputs.iter().all(is_own) {
            return;
        }
        let mut read = Vec::new();
        for (asked, keys) in asks.iter().zip(owned) {
            if let (Ask::Value(value), true) = (&asked.ask, keys.is_some())
                && self.field(select, value.value).is_none()
            {
                read.push((asked.site, value.value, keys));
            }
        }
        if read.is_empty() {
            return;
        }
        let facts = self.named(relation, select);
        let rows = facts.as_ref().map(|facts| rows_of(self.ast, select, facts));
        let Some(rows) = rows else {
            read.into_iter().for_each(|(.., keys)| *keys = None);
            return;
        };
        // Of all at once: a query can have thousands of totals.
        let values: Vec<Expr> = read.iter().map(|(_, value, _)| *value).collect();
        let constants = self.constants(select, &rows, &values);
        let mut families = Families::new(&rows, &constants);
        for (site, value, keys) in read {
            if rows.field(value).is_some() {
                continue;
            }
            if let Some(read) = families.less(select, value) {
                let proved: Option<Vec<_>> = (read.iter())
                    .map(|(value, places)| own(site, Some((*value, places.as_ref()?))))
                    .collect();
                let mut seen = HashSet::new();
                *keys = proved.map(|keys| {
                    let mut keys = keys.concat();
                    keys.retain(|key| seen.insert(*key));
                    keys
                });
            }
        }
    }

    /// The fields of each of the values that `ask` can read in a row, if they are known.
    pub(super) fn fields_by_case(
        &mut self,
        select: &Select<S::Id>,
        relation: &OrderedRelation<'_>,
        ask: &Ask,
    ) -> Option<Vec<BTreeSet<String>>> {
        let fields = |case: Case| {
            (case.parts.into_iter())
                .flat_map(|(_, part)| fields_of(relation, part, true))
                .collect()
        };
        match self.cases(select, relation, ask) {
            Cases::Each(cases) => Some(cases.into_iter().map(fields).collect()),
            Cases::Columns(_) | Cases::Unknown => None,
        }
    }

    /// The relation and its column that the field `name` of the rows of `select` shows.
    fn source(&mut self, select: &Select<S::Id>, name: &str) -> Option<(S::Id, String)> {
        let (place, field) = parts(select, &IndexSet::from([name.to_owned()]))?.pop_first()?;
        let column = field.first()?.clone();
        let Some((owner, list)) = unnested(select, place) else {
            return Some((select.inputs.get(place)?.1.clone(), column));
        };
        let owner = select.inputs.get(owner)?.1.clone();
        (self.elements(&owner, &list, &field, false)).map(|(relation, _)| (relation, column))
    }

    /// The fields read by `values` that show a constant in some rows.
    fn constants(
        &mut self,
        select: &Select<S::Id>,
        relation: &OrderedRelation<'_>,
        values: &[Expr],
    ) -> Constants {
        loop {
            match self.known_constants(select, relation, values) {
                Ok(found) => return found,
                Err(missing) => self.find_constants(missing),
            }
        }
    }

    /// The same, or the columns of inputs of which that is to be found first.
    fn known_constants(
        &mut self,
        select: &Select<S::Id>,
        relation: &OrderedRelation<'_>,
        values: &[Expr],
    ) -> Result<Constants, Vec<(S::Id, String)>> {
        let (mut constants, mut missing) = (Constants::new(), Vec::new());
        for name in values
            .iter()
            .flat_map(|value| fields_of(relation, *value, true))
        {
            let known = self.source(select, &name).map(|read| {
                let known = self.memo.constants.get(&read).copied();
                known.ok_or(read)
            });
            match known {
                Some(Ok(Constant::Never)) => {}
                Some(Ok(shown)) => _ = constants.insert(name, shown),
                None => _ = constants.insert(name, Constant::Plain),
                Some(Err(read)) => missing.push(read),
            }
        }
        if missing.is_empty() {
            Ok(constants)
        } else {
            Err(missing)
        }
    }

    /// Remembers what constants some rows have in each of `columns` of a relation, as `high = 1 if
    /// test else 0`, also one of an earlier relation. What is not known may be one.
    fn find_constants(&mut self, columns: Vec<(S::Id, String)>) {
        // The columns of one relation together, which reads its rows for all.
        let grouped = |columns: Vec<(S::Id, String)>| {
            let mut grouped: IndexMap<S::Id, Vec<String>> = IndexMap::new();
            for (relation, column) in columns {
                grouped.entry(relation).or_default().push(column);
            }
            grouped
                .into_iter()
                .map(|(relation, columns)| (relation, columns, false))
        };
        let mut pending: Vec<_> = grouped(columns).collect();
        while let Some((relation, mut columns, entered)) = pending.pop() {
            columns.retain(|column| {
                let item = (relation.clone(), column.clone());
                entered || !self.memo.constants.contains_key(&item)
            });
            if columns.is_empty() {
                continue;
            }
            let found = match &*self.body(&relation) {
                Body::Own => Ok(vec![Constant::Never; columns.len()]),
                Body::Unknown => Ok(vec![Constant::Plain; columns.len()]),
                Body::Branches {
                    columns: names,
                    branches,
                    ..
                } => {
                    let mut missing = Vec::new();
                    let shown = columns.iter().map(|column| {
                        let place = names.iter().position(|name| name == column);
                        let kinds = branches.iter().filter_map(|(branch, names)| {
                            let name = names.get(place?)?;
                            let read = (branch.clone(), name.clone());
                            let known = self.memo.constants.get(&read).copied();
                            if known.is_none() {
                                missing.push(read);
                            }
                            known
                        });
                        let union = |left, right| match (left, right) {
                            // A fallback may be a plain constant in just one branch.
                            (Constant::Absent, Constant::Absent) => Constant::Absent,
                            (Constant::Absent, Constant::Never)
                            | (Constant::Never, Constant::Absent) => Constant::Partial,
                            (Constant::Absent | Constant::Partial, Constant::Default)
                            | (Constant::Default, Constant::Absent | Constant::Partial) => {
                                Constant::Plain
                            }
                            _ => left.max(right),
                        };
                        kinds.reduce(union).unwrap_or(Constant::Plain)
                    });
                    let shown = shown.collect();
                    if missing.is_empty() {
                        Ok(shown)
                    } else {
                        Err(missing)
                    }
                }
                Body::Select(select) => self.shown_constants(&relation, select, &columns),
            };
            let found = found.unwrap_or_else(|missing| {
                pending.push((relation.clone(), columns.clone(), true));
                pending.extend(grouped(missing));
                // What reads itself is an error.
                vec![Constant::Plain; columns.len()]
            });
            let items = columns.into_iter().map(|column| (relation.clone(), column));
            self.memo.constants.extend(items.zip(found));
        }
    }

    /// What constants some rows of `id` have in each of `columns`, or the columns of inputs of which
    /// that is to be found first.
    fn shown_constants(
        &mut self,
        id: &S::Id,
        select: &Select<S::Id>,
        columns: &[String],
    ) -> Result<Vec<Constant>, Vec<(S::Id, String)>> {
        let Some(facts) = self.named(id, select) else {
            return Ok(vec![Constant::Plain; columns.len()]);
        };
        let relation = rows_of(self.ast, select, &facts);
        let output = |column: &String| relation.outputs.get(column).copied();
        let values: Vec<Expr> = columns.iter().filter_map(output).collect();
        let constants = self.known_constants(select, &relation, &values)?;
        let mut families = Families::new(&relation, &constants);
        let shown = columns.iter().map(|column| {
            output(column).map_or(Constant::Plain, |value| {
                // Whether a captured field shows one its reader does not say.
                let mut read = Read::default();
                read.take(&relation, vec![value], true);
                match read.captured.is_empty() {
                    true => {
                        let cases = families.family(value, false);
                        if !cases.is_empty() && cases.iter().all(|case| case.none) {
                            Constant::Absent
                        } else {
                            match constant_of(&cases) {
                                Constant::Never if families.missing(value) => Constant::Partial,
                                Constant::Default if families.missing(value) => Constant::Plain,
                                kind => kind,
                            }
                        }
                    }
                    false => Constant::Plain,
                }
            })
        });
        Ok(shown.collect())
    }

    /// The field of one input of a JOIN that `value` names, by its place.
    fn field(&mut self, select: &Select<S::Id>, value: Expr) -> Option<(usize, BTreeSet<String>)> {
        let written = joined_name(self.ast, value).filter(|_| !select.joins.is_empty())?;
        let (binding, field) = written.split_once('.')?;
        let place = (select.inputs.iter()).position(|(name, _)| name == binding)?;
        (self
            .relations
            .has_field(&select.inputs.get(place)?.1, field))
        .then(|| (place, BTreeSet::from([field.to_owned()])))
    }

    /// The inputs of `select` with the facts of their rows, if all are known.
    fn inputs(&mut self, select: &Select<S::Id>) -> Option<Vec<(String, Arc<RowFacts>)>> {
        (select.inputs.iter())
            .map(|(binding, input)| Some((binding.clone(), self.relations.rows(self.ast, input)?)))
            .collect()
    }

    /// The fields of what `relation` reads, of all its JOIN rows, if all are known.
    pub(super) fn named(
        &mut self,
        relation: &S::Id,
        select: &Select<S::Id>,
    ) -> Option<Arc<RowFacts>> {
        if let Some(known) = self.memo.named.get(relation) {
            return Some(Arc::clone(known));
        }
        let mut inputs = (select.inputs.iter())
            .map(|(binding, input)| Some((binding.clone(), self.relations.fields(input)?)))
            .collect::<Option<Vec<_>>>()?;
        let rows = if select.joins.is_empty() {
            inputs.pop()?.1
        } else {
            Arc::new(joined_rows(&inputs, &select.joins))
        };
        (self.memo.named).insert(relation.clone(), Arc::clone(&rows));
        Some(rows)
    }

    /// The facts of the JOIN rows of `relation` that are `kept`.
    fn joined(
        &mut self,
        relation: &S::Id,
        kept: &Kept,
        inputs: &[(String, Arc<RowFacts>)],
    ) -> Arc<RowFacts> {
        if let ([(_, rows)], []) = (inputs, &*kept.joins) {
            return Arc::clone(rows);
        }
        let kinds = kept.joins.iter().map(|join| join.kind).collect();
        let known = (self.memo.joined).entry((relation.clone(), kinds, kept.absent.clone()));
        Arc::clone(known.or_insert_with(|| Arc::new(kept.rows(inputs))))
    }

    pub(super) fn body(&mut self, relation: &S::Id) -> Arc<Body<S::Id>> {
        if let Some(body) = self.memo.bodies.get(relation) {
            return Arc::clone(body);
        }
        let body = self.relations.body(relation);
        (self.memo.bodies).insert(relation.clone(), Arc::clone(&body));
        body
    }

    /// The answer to `ask` about `relation`.
    pub fn answer(&mut self, relation: &S::Id, ask: Ask) -> Answer<S::Id> {
        let unknown = |relation: &S::Id| {
            Err(Arc::new(Repeats {
                relation: relation.clone(),
                cause: Cause::Unknown,
            }))
        };
        let root = (relation.clone(), ask);
        let mut pending = vec![(root.clone(), Open::default())];
        let mut waiting: HashSet<(S::Id, Ask)> = HashSet::new();
        while let Some((next, mut open)) = pending.pop() {
            if self.memo.answers.contains_key(&next) {
                continue;
            }
            let step = match open.same.take() {
                Some(item) => self.yes(&item, &mut open.rests).map(|proof| Ok(Ok(proof))),
                None => None,
            };
            let step = step.unwrap_or_else(|| self.step(&next.0, &next.1, &mut open));
            let answer = match step {
                Ok(answer) if self.memo.bounded(&open.rests) => answer,
                Ok(_) => unknown(&next.0),
                Err(missing) => {
                    let missing = match missing {
                        Missing::Same(item) => {
                            open.same = Some(item.clone());
                            vec![item]
                        }
                        Missing::All(items) => items,
                    };
                    waiting.insert(next.clone());
                    pending.push((next, open));
                    for item in missing {
                        if waiting.contains(&item) {
                            // It reads itself, which is an error of its own.
                            let answer = (unknown(&item.0), Rests::default());
                            self.memo.answers.insert(item, answer);
                        } else {
                            pending.push((item, Open::default()));
                        }
                    }
                    continue;
                }
            };
            waiting.remove(&next);
            open.rests.most = (open.rests.most + 1).min(QUESTIONS);
            self.memo.answers.insert(next, (answer, open.rests));
        }
        (self.memo.answers.get(&root))
            .map_or_else(|| unknown(relation), |(answer, _)| answer.clone())
    }

    /// The answer to one question from those to the questions about its inputs, with what `open`
    /// knows of it.
    fn step(
        &mut self,
        relation: &S::Id,
        ask: &Ask,
        open: &mut Open<S::Id>,
    ) -> Result<Answer<S::Id>, Missing<S::Id>> {
        if let Ask::Fixed(fixed) = ask {
            return (self.fixes(relation, fixed, &mut open.rests)).map_err(Missing::All);
        }
        if let (Body::Select(select), Ask::List(list)) = (&*self.body(relation), ask) {
            return self.list(relation, select, list, &mut open.rests);
        }
        if !self.repeating(relation) {
            return Ok(Ok(Arc::default()));
        }
        match (&*self.body(relation), ask) {
            (Body::Own, _) => Ok(Ok(Arc::default())),
            (Body::Select(select), Ask::Columns(columns))
                if !select_sets(self.ast, select).is_empty() =>
            {
                self.groups_of_sets(relation, select, columns, open)
            }
            (
                Body::Branches {
                    columns,
                    branches,
                    distinct,
                },
                Ask::Columns(asked),
            ) => {
                let columns = (columns.as_slice(), *distinct);
                self.branches(relation, columns, branches, asked, &mut open.rests)
            }
            (Body::Select(select), _) => self.select(relation, select, ask, open),
            _ => Ok(Err(Arc::new(Repeats {
                relation: relation.clone(),
                cause: Cause::Unknown,
            }))),
        }
    }

    /// Whether `relation`, or one that it reads, has several grouping sets.
    fn has_sets(&mut self, relation: &S::Id) -> bool {
        let mut pending = vec![(relation.clone(), false)];
        while let Some((node, entered)) = pending.pop() {
            if !entered && self.memo.sets.contains_key(&node) {
                continue;
            }
            let body = self.body(&node);
            let inputs = body.inputs();
            let known = |input: &S::Id| self.memo.sets.get(input).copied().unwrap_or_default();
            let found = matches!(&*body, Body::Select(select) if !select_sets(self.ast, select).is_empty())
                || inputs.iter().any(known);
            self.memo.sets.insert(node.clone(), found);
            if !entered && !found {
                pending.push((node, true));
                pending.extend(inputs.into_iter().map(|input| (input, false)));
            }
        }
        (self.memo.sets.get(relation).copied()).unwrap_or_default()
    }

    /// Whether the rows of `relation`, the groups of several grouping sets, show each stored row
    /// behind `asked` once: the reader takes the rows of one set at a time, and among those of each
    /// set, which are the groups of its keys, it reads one row once.
    fn groups_of_sets(
        &mut self,
        relation: &S::Id,
        select: &Select<S::Id>,
        asked: &Columns,
        open: &mut Open<S::Id>,
    ) -> Result<Answer<S::Id>, Missing<S::Id>> {
        if let Some(set) = asked.sets.as_ref().and_then(|sets| sets.set.as_ref()) {
            let select = Select {
                set: Some(set.clone()),
                ..select.clone()
            };
            return self.select(relation, &select, &Ask::Columns(asked.clone()), open);
        }
        let no = |cause| {
            Ok(Err(Arc::new(Repeats {
                relation: relation.clone(),
                cause,
            })))
        };
        let Some(facts) = self.named(relation, select) else {
            return no(Cause::Unknown);
        };
        let rows = rows_of(self.ast, select, &facts);
        let (several, read) = rows.sets_together(asked);
        if !several.is_empty() {
            return no(Cause::Sets(several));
        }
        // A key outside a set is None in its rows: it holds nothing together, and shows no row.
        let keys: Vec<String> = (rows.group.iter().flatten())
            .map(|key| rows.atom(*key, false))
            .collect();
        let mut proof = Proof::default();
        for place in read {
            let set = rows.sets.get(place).cloned().unwrap_or_default();
            let within = |name: &&String| {
                let atom = rows
                    .outputs
                    .get(*name)
                    .map(|value| rows.atom(*value, false));
                let place = keys.iter().position(|key| Some(key) == atom.as_ref());
                place.is_none_or(|place| set.contains(&place))
            };
            let of = |names: &BTreeSet<String>| names.iter().filter(within).cloned().collect();
            let ask = Columns {
                read: of(&asked.read),
                held: of(&asked.held),
                filled: of(&asked.filled),
                apart: asked.apart.as_ref().map(of),
                sets: Some(Box::new(OfSets {
                    values: BTreeMap::new(),
                    set: Some(set.clone()),
                })),
                tests: asked.tests,
                beside: asked.beside,
                zero: asked.zero,
            };
            if ask.read.is_empty() {
                continue;
            }
            let item = (relation.clone(), Ask::Columns(ask));
            match self.memo.known(&item, &mut open.rests) {
                // The next one is asked where this one says yes.
                None => return Err(Missing::All(vec![item])),
                Some((_, Ok(found))) if found.captured.is_some() => return no(Cause::Unknown),
                Some((_, Ok(found))) => {
                    proof.keys.extend(found.keys.iter().copied());
                    proof.held.extend(found.held.iter().cloned());
                }
                Some((_, Err(repeats))) => return Ok(Err(Arc::clone(repeats))),
            }
        }
        let mut seen = HashSet::new();
        proof.keys.retain(|key| seen.insert(*key));
        // What tells the sets apart is needed too.
        proof.held.extend(asked.held.iter().cloned());
        Ok(Ok(Arc::new(proof)))
    }

    /// The relation that the list `column` of `relation` holds, and what is asked of it for `fields`
    /// of the elements.
    fn elements(
        &mut self,
        relation: &S::Id,
        column: &str,
        fields: &BTreeSet<String>,
        beside: bool,
    ) -> Option<(S::Id, Ask)> {
        let (mut relation, mut column) = (relation.clone(), column.to_owned());
        loop {
            let body = self.body(&relation);
            let Body::Select(select) = &*body else {
                return None;
            };
            let facts = self.named(&relation, select)?;
            let rows = rows_of(self.ast, select, &facts);
            let value = rows.resolve(*rows.outputs.get(&column)?, false);
            if let Expr::CollectRelationExpr(_) = value {
                let read = Columns {
                    read: fields.clone(),
                    beside,
                    ..Columns::default()
                };
                return Some((self.relations.collected(value)?, Ask::Columns(read)));
            }
            let field = rows.direct_field(value)?;
            let (place, field) = parts(select, &IndexSet::from([field]))?.pop_first()?;
            relation = select.inputs.get(place)?.1.clone();
            column = field.first()?.clone();
        }
    }

    /// Whether the elements of a list show each stored row once.
    fn list(
        &mut self,
        id: &S::Id,
        select: &Select<S::Id>,
        list: &List,
        rests: &mut Rests,
    ) -> Result<Answer<S::Id>, Missing<S::Id>> {
        let no = |cause| {
            Err(Arc::new(Repeats {
                relation: id.clone(),
                cause,
            }))
        };
        let read = self.named(id, select).and_then(|facts| {
            let field = rows_of(self.ast, select, &facts).direct_field(list.column)?;
            parts(select, &IndexSet::from([field]))?.pop_first()
        });
        let item = read.and_then(|(place, field)| {
            let input = select.inputs.get(place)?.1.clone();
            Some((
                place,
                self.elements(&input, field.first()?, &list.fields, false)?,
            ))
        });
        let Some((place, item)) = item else {
            return Ok(no(Cause::Unknown));
        };
        match self.memo.known(&item, rests) {
            None => Err(Missing::All(vec![item])),
            // A value of the row that the list's own rows capture is there for each element.
            Some((_, Ok(proof))) if proof.captured.is_some() => Ok(no(Cause::Unknown)),
            Some((_, Ok(proof))) => Ok(Ok(Arc::clone(proof))),
            Some((answer, Err(_))) => Ok(no(Cause::Input {
                place,
                answer,
                alone: true,
            })),
        }
    }

    /// Each branch must read its rows once. Two branches that hold one row are two rows of the
    /// union, as it says.
    fn branches(
        &mut self,
        relation: &S::Id,
        (columns, distinct): (&[String], bool),
        branches: &[(S::Id, Vec<String>)],
        asked: &Columns,
        rests: &mut Rests,
    ) -> Result<Answer<S::Id>, Missing<S::Id>> {
        let mut proof = Proof::default();
        for (place, (branch, names)) in branches.iter().enumerate() {
            let own: BTreeMap<&String, &String> = columns.iter().zip(names).collect();
            let of = |names: &BTreeSet<String>| -> BTreeSet<String> {
                let names = names.iter().filter_map(|name| own.get(name));
                names.map(|name| (*name).clone()).collect()
            };
            let ask = Columns {
                read: of(&asked.read),
                held: of(&asked.held),
                filled: of(&asked.filled),
                sets: asked.sets.as_ref().map(|sets| {
                    let values = (sets.values.iter())
                        .filter_map(|(name, value)| Some(((*own.get(name)?).clone(), *value)));
                    Box::new(OfSets {
                        values: values.collect(),
                        set: None,
                    })
                }),
                apart: match &asked.apart {
                    Some(apart) => Some(of(apart)),
                    None => distinct.then(|| names.iter().cloned().collect()),
                },
                tests: asked.tests,
                beside: asked.beside,
                zero: asked.zero,
            };
            // The reader takes no row of a branch that has None there.
            let rows = self.relations.rows(self.ast, branch);
            if rows.is_some_and(|rows| !rows.nulls.is_disjoint(&ask.filled)) {
                continue;
            }
            let item = (branch.clone(), Ask::Columns(ask));
            match self.memo.known(&item, rests) {
                // The next one is asked where this one says yes.
                None => return Err(Missing::All(vec![item])),
                Some((_, Ok(found))) if found.captured.is_some() => {
                    return Ok(Err(Arc::new(Repeats {
                        relation: relation.clone(),
                        cause: Cause::Unknown,
                    })));
                }
                Some((_, Ok(found))) => {
                    proof.keys.extend(found.keys.iter().copied());
                    let held = |name: &&String| {
                        own.get(name).is_some_and(|name| found.held.contains(*name))
                    };
                    proof.held.extend(asked.held.iter().filter(held).cloned());
                }
                Some((answer, Err(_))) => {
                    return Ok(Err(Arc::new(Repeats {
                        relation: relation.clone(),
                        cause: Cause::Input {
                            place,
                            answer,
                            alone: true,
                        },
                    })));
                }
            }
        }
        let mut seen = HashSet::new();
        proof.keys.retain(|key| seen.insert(*key));
        Ok(Ok(Arc::new(proof)))
    }

    /// The answer that needs only the names of what `select` reads: a new value of its own row, or
    /// one input that shows the rows once whatever is held.
    fn short(
        &mut self,
        id: &S::Id,
        select: &Select<S::Id>,
        ask: &Ask,
        rests: &mut Rests,
    ) -> Result<Option<Arc<Proof>>, Missing<S::Id>> {
        if let Ask::Columns(columns) = ask
            && any_output(self.ast, select.definition, &columns.read, &|value| {
                is_new(self.ast, value)
            })
        {
            return Ok(Some(Arc::default()));
        }
        if let (
            [(_, input)],
            Ask::Columns(Columns {
                read,
                apart: None,
                tests,
                beside,
                zero,
                ..
            }),
        ) = (&*select.inputs, ask)
            && let Some(read) = renamed(self.ast, select.definition, read, &mut |name| {
                self.relations.has_field(input, name)
            })
        {
            let (tests, beside, zero) = (*tests, *beside, *zero);
            let ask = Columns {
                read,
                tests,
                beside,
                zero,
                ..Columns::default()
            };
            return self.shown(input, ask, rests);
        }
        if matches!(ask, Ask::Value(Value { rows: true, .. })) {
            return Ok(select.joins.is_empty().then(Arc::default));
        }
        let Some(facts) = self.named(id, select) else {
            return Ok(None);
        };
        let relation = rows_of(self.ast, select, &facts);
        let Cases::Each(cases) = self.cases(select, &relation, ask) else {
            return Ok(None);
        };
        // The facts of the rows say what a `max(x)` shows.
        if cases.len() > 1 || cases.iter().any(|case| !case.picks.is_empty()) {
            return Ok(None);
        }
        let Some(case) = cases.first() else {
            return Ok(Some(Arc::default()));
        };
        let groups = after_groups(ask);
        let read = Read::of(&relation, case, groups);
        if read.own {
            return Ok(Some(Arc::default()));
        }
        if !read.is_plain() {
            return Ok(None);
        }
        let apart = matches!(ask, Ask::Columns(columns)
            if columns.apart.is_some() || relation.distinct || relation.group.is_some());
        let ([(_, input)], []) = (&*select.inputs, &*select.joins) else {
            return Ok(None);
        };
        if apart || groups && relation.group.is_some() {
            return Ok(None);
        }
        let ask = Columns {
            read: read.fields.into_iter().collect(),
            tests: case.constant,
            beside: case.beside,
            zero: case.zero,
            ..Columns::default()
        };
        self.shown(input, ask, rests)
    }

    /// Whether `input` shows the rows behind the columns of `ask` once whatever is held.
    fn shown(
        &self,
        input: &S::Id,
        ask: Columns,
        rests: &mut Rests,
    ) -> Result<Option<Arc<Proof>>, Missing<S::Id>> {
        let item = (input.clone(), Ask::Columns(ask));
        if self.memo.answers.contains_key(&item) {
            Ok(self.yes(&item, rests))
        } else {
            Err(Missing::Same(item))
        }
    }

    /// The proof of a question that has the answer yes.
    fn yes(&self, item: &(S::Id, Ask), rests: &mut Rests) -> Option<Arc<Proof>> {
        let (_, Ok(found)) = self.memo.known(item, rests)? else {
            return None;
        };
        (found.captured.is_none()).then(|| Arc::clone(found))
    }

    /// The proofs that `lag` and `lead`, as `windows`, take each stored row once. No reader of
    /// `id` holds anything of the rows that they take, so it must be once among all of them.
    fn moved(
        &self,
        id: &S::Id,
        relation: &OrderedRelation<'_>,
        windows: &[Id<WindowExpr>],
        rests: &mut Rests,
    ) -> Result<Proofs<S::Id>, Asks<S::Id>> {
        let (mut proofs, mut missing, mut repeated) = (Vec::new(), Vec::new(), None);
        for window in windows {
            let arguments = &self.ast.get(self.ast.get(*window).call).arguments;
            // The value and the default, without the number of rows between.
            for value in [arguments.first(), arguments.get(2)].into_iter().flatten() {
                let ask = Ask::Value(Value {
                    value: *value,
                    held: Vec::new(),
                    groups: relation.group.is_some(),
                    sum: false,
                    zero: false,
                    names: BTreeSet::new(),
                    apart: None,
                    rows: false,
                    filled: true,
                });
                let item = (id.clone(), ask);
                match self.memo.known(&item, rests) {
                    None => missing.push(item),
                    Some((_, Ok(proof))) => proofs.push(Arc::clone(proof)),
                    Some((_, Err(repeats))) => repeated = repeated.or(Some(Arc::clone(repeats))),
                }
            }
        }
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(repeated.map_or(Ok(proofs), Err))
    }

    fn select(
        &mut self,
        id: &S::Id,
        select: &Select<S::Id>,
        ask: &Ask,
        open: &mut Open<S::Id>,
    ) -> Result<Answer<S::Id>, Missing<S::Id>> {
        let columns = match ask {
            Ask::Columns(columns) => Some(columns),
            _ => None,
        };
        if select.captured.is_empty()
            && open.values.is_none()
            && let Some(proof) = self.short(id, select, ask, &mut open.rests)?
        {
            return Ok(Ok(proof));
        }
        // A relation of one row shows it once.
        let one = columns.is_some()
            && (self.relations.rows(self.ast, id))
                .is_some_and(|rows| rows.at_most.is_some_and(|most| most <= 1));
        if one && select.captured.is_empty() {
            return Ok(Ok(Arc::default()));
        }
        let unknown = || {
            Ok(if one {
                Ok(Arc::default())
            } else {
                Err(Arc::new(Repeats {
                    relation: id.clone(),
                    cause: Cause::Unknown,
                }))
            })
        };
        let Some(inputs) = self.inputs(select) else {
            return unknown();
        };
        // Of all JOIN rows: among those that one value leaves, another may be None in each.
        let facts = self.joined(id, &Kept::all(select), &inputs);
        let values = match &open.values {
            Some(values) => Arc::clone(values),
            None => {
                let rows = rows_of(self.ast, select, &facts);
                // An output that is never None may be known so from more than the rows of the JOINs.
                // One that these say it of already would only make each case larger.
                let known = columns
                    .zip(self.relations.fields(id))
                    .map(|(columns, own)| {
                        let never = |name: &&String| {
                            let field = own.fields.get(*name);
                            field.is_some_and(|field| !field.may_be_none)
                                && !(rows.outputs.get(*name)).is_some_and(|value| {
                                    is_never_none(&rows, *value, &mut HashMap::new())
                                })
                        };
                        let mut columns = columns.clone();
                        let more = columns.read.iter().filter(never).cloned();
                        columns.filled.extend(more.collect::<Vec<_>>());
                        Ask::Columns(columns)
                    });
                let values = self.cases(select, &rows, known.as_ref().unwrap_or(ask));
                let values = Arc::new(values);
                Arc::clone(open.values.insert(values))
            }
        };
        let cases = match &*values {
            Cases::Each(cases) => cases,
            Cases::Columns(names) => return self.each_column(id, columns, names, &mut open.rests),
            Cases::Unknown => return unknown(),
        };
        let rows = Rows {
            relation: id,
            all: &facts,
            inputs: &inputs,
        };
        for alike in alike(cases).into_iter().skip(open.proved) {
            let found = match &*alike {
                [case] => self.judged(select, ask, case, &rows, &mut open.rests)?,
                alike => self.judged_alike(select, ask, alike, &rows, &mut open.rests)?,
            };
            let proofs = match found {
                Ok(proofs) => proofs,
                Err(_) if one => return Ok(Ok(Arc::default())),
                Err(Some(repeats)) => return Ok(Err(repeats)),
                Err(None) => return unknown(),
            };
            open.proved += 1;
            for proof in proofs {
                let Some(all) = &mut open.proof else {
                    open.proof = Some(Proof::clone(&proof));
                    continue;
                };
                if !all.join(&proof) {
                    return unknown();
                }
            }
        }
        // A `let` makes a value of its own row for the values that it captures.
        let mut all = open.proof.take().unwrap_or_else(|| Proof {
            outer: (select.captured.keys())
                .map(|read| captured_name(self.ast, *read))
                .collect(),
            ..Proof::default()
        });
        let mut seen = HashSet::new();
        all.keys.retain(|key| seen.insert(*key));
        Ok(Ok(Arc::new(all)))
    }

    /// Whether the rows with `case`, one of the values that `ask` can read in a row, are read once.
    fn judged(
        &mut self,
        select: &Select<S::Id>,
        ask: &Ask,
        case: &Case,
        rows: &Rows<'_, S::Id>,
        rests: &mut Rests,
    ) -> Result<Judged<S::Id>, Missing<S::Id>> {
        let mut found = Err(None);
        for case in case.readings() {
            let settled = self.settled(select, &case, rows, false, rests);
            let mut proofs = Vec::new();
            let mut repeated = None;
            for case in settled.map_err(Missing::All)? {
                match self.case(rows.relation, select, ask, &case, rows.inputs, rests) {
                    Err(missing) => return Err(Missing::All(missing)),
                    Ok(Ok(more)) => proofs.extend(more),
                    Ok(Err(repeats)) => {
                        repeated = Some(repeats);
                        break;
                    }
                }
            }
            match (repeated, &found) {
                (None, _) => return Ok(Ok(proofs)),
                (Some(repeats), Err(None)) => found = Err(Some(repeats)),
                (Some(_), _) => {}
            }
        }
        Ok(found)
    }

    /// The same of cases that show the same stored values: by what is true of all of them, or of each
    /// by itself where no stored row is in the rows of two.
    fn judged_alike(
        &mut self,
        select: &Select<S::Id>,
        ask: &Ask,
        alike: &[Case],
        rows: &Rows<'_, S::Id>,
        rests: &mut Rests,
    ) -> Result<Judged<S::Id>, Missing<S::Id>> {
        // One that no row has is there in none.
        let has_rows =
            |case: &&Case| (self.facts_of(rows.relation, select, case, rows.inputs)).is_some();
        let alike: Vec<Case> = alike.iter().filter(has_rows).cloned().collect();
        let Some((first, others)) = alike.split_first() else {
            return Ok(Ok(vec![Arc::default()]));
        };
        let relation = rows_of(self.ast, select, rows.all);
        let constants = Constants::new();
        let both = Families::new(&relation, &constants).merged(others.to_vec(), first.clone());
        let found = self.judged(select, ask, &both, rows, rests)?;
        if found.is_ok() {
            return Ok(found);
        }
        for (at, one) in alike.iter().enumerate() {
            for other in alike.iter().skip(at + 1) {
                if !self.is_apart(select, ask, (one, other), &both, rows) {
                    return Ok(found);
                }
            }
        }
        let mut proofs = Vec::new();
        for case in &alike {
            match self.judged(select, ask, case, rows, rests)? {
                Ok(more) => proofs.extend(more),
                Err(_) => return Ok(found),
            }
        }
        Ok(Ok(proofs))
    }

    /// Whether no stored row that `both` shows, among the rows that agree on what is held, is in a
    /// row with `one` and in another one with `other`: these agree on a field, or on whether a LEFT
    /// JOIN matched, that is None with the one and not with the other.
    fn is_apart(
        &mut self,
        select: &Select<S::Id>,
        ask: &Ask,
        (one, other): (&Case, &Case),
        both: &Case,
        rows: &Rows<'_, S::Id>,
    ) -> bool {
        let of = |case, needs| {
            let mut relation = rows_of(self.ast, select, rows.all);
            relation.take(case, needs);
            relation
        };
        let needs = &self.memo.needs;
        let (one, other, both_rows) = (of(one, needs), of(other, needs), of(both, needs));
        // What a group or a window shows is of other rows.
        let grouped = after_groups(ask) && both_rows.group.is_some();
        let fields: Option<IndexSet<String>> = (both.parts.values())
            .map(|part| {
                both_rows
                    .field(*part)
                    .filter(|_| !grouped && both.picks.is_empty())
            })
            .collect();
        let Some(parts) = fields.and_then(|fields| parts(select, &fields)) else {
            return false;
        };
        let mut given: Vec<String> = both_rows.fixed.iter().cloned().collect();
        match ask {
            Ask::Value(value) => {
                let outputs = value.groups && both_rows.group.is_some();
                given.extend((value.held.iter()).flat_map(|key| both_rows.told(*key, outputs)));
            }
            Ask::Columns(columns) => {
                let held = (columns.held.iter()).filter_map(|name| both_rows.outputs.get(name));
                given.extend(held.flat_map(|value| both_rows.told(*value, false)));
            }
            Ask::Fixed(_) | Ask::List(_) => return false,
        }
        // The rows of a `let` that captures are asked for one outer row alone.
        let joined = !select.joins.is_empty() && select.captured.is_empty();
        for place in parts.keys() {
            let input = (select.inputs.get(*place)).zip(rows.inputs.get(*place));
            // Another table can show the stored row in several rows of its own.
            let Some(((_, input), (binding, facts))) = input else {
                return false;
            };
            if !joined || self.repeating(input) {
                return false;
            }
            given.extend(whole_input(binding, facts).iter().cloned());
        }
        let closure = both_rows.close(both_rows.rules.iter(), given);
        let absent = |relation: &OrderedRelation<'_>, name: &str| relation.nulls.contains(name);
        let differ = |left: &OrderedRelation<'_>, right: &OrderedRelation<'_>| {
            let mut known = closure.known.iter();
            known.any(|name| absent(left, name) && right.is_present(name))
                || select.joins.iter().any(|join| {
                    let Some((binding, facts)) = rows.inputs.get(join.target) else {
                        return false;
                    };
                    let mut others = select
                        .joins
                        .iter()
                        .filter(|other| other.target != join.target);
                    let reads = join.reads.iter().flatten();
                    let list = join.unnests.as_ref().map(|(place, _)| place);
                    join.kind == Kind::Left
                        && join.reads.is_some()
                        && reads.chain(&facts.outer).all(|name| closure.knows(name))
                        && list.is_none_or(|place| parts.contains_key(place))
                        && !others.any(|other| other.extends(join.target))
                        && (facts.fields.iter()).any(|(name, field)| {
                            !field.may_be_none && absent(left, &format!("{binding}.{name}"))
                        })
                        && (facts.fields.keys())
                            .any(|name| right.is_present(&format!("{binding}.{name}")))
                })
        };
        differ(&one, &other) || differ(&other, &one)
    }

    /// The answer to a question about a fixed column.
    fn fixes(
        &mut self,
        id: &S::Id,
        fixed: &Fixed,
        rests: &mut Rests,
    ) -> Result<Answer<S::Id>, Asks<S::Id>> {
        let no = || {
            Ok(Err(Arc::new(Repeats {
                relation: id.clone(),
                cause: Cause::Unknown,
            })))
        };
        let body = self.body(id);
        let select = match &*body {
            Body::Own => return no(),
            Body::Unknown => return Ok(Ok(Arc::default())),
            Body::Branches {
                columns, branches, ..
            } => {
                for (branch, names) in branches {
                    let own = |name: &String| {
                        let place = columns.iter().position(|column| column == name)?;
                        names.get(place).cloned()
                    };
                    let Some(column) = own(&fixed.column) else {
                        continue;
                    };
                    let held = fixed.held.iter().filter_map(own).collect();
                    let item = (branch.clone(), Ask::Fixed(Fixed { column, held }));
                    match self.memo.known(&item, rests) {
                        None => return Err(vec![item]),
                        Some((_, Err(_))) => {}
                        Some((_, Ok(proof))) => {
                            let held = |name: &&String| {
                                own(name).is_some_and(|name| proof.held.contains(&name))
                            };
                            return Ok(Ok(Arc::new(Proof {
                                keys: proof.keys.clone(),
                                held: fixed.held.iter().filter(held).cloned().collect(),
                                ..Proof::default()
                            })));
                        }
                    }
                }
                return no();
            }
            Body::Select(select) => select,
        };
        let Some(inputs) = self.inputs(select) else {
            return Ok(Ok(Arc::default()));
        };
        let all = self.joined(id, &Kept::all(select), &inputs);
        let rows = Rows {
            relation: id,
            all: &all,
            inputs: &inputs,
        };
        let facts = self.joined(id, &Kept::matched(select), &inputs);
        let mut relation = rows_of(self.ast, select, &facts);
        relation.all = &all;
        let Some(value) = relation.outputs.get(&fixed.column) else {
            return Ok(Ok(Arc::default()));
        };
        let constants = Constants::new();
        let cases = Families::new(&relation, &constants).shown(*value);
        'cases: for case in cases.iter().filter(|case| !case.parts.is_empty()) {
            let mut proof = Proof::default();
            // Each part by itself: one of the values that it can show is enough.
            for (name, part) in &case.parts {
                let mut one = case.clone();
                one.parts = IndexMap::from([(name.clone(), *part)]);
                one.picks.retain(|pick| pick.name == *name);
                let mut found = false;
                for one in self.settled(select, &one, &rows, true, rests)? {
                    let mut relation = rows_of(self.ast, select, &facts);
                    relation.all = &all;
                    relation.take(&one, &self.memo.needs);
                    let held: Vec<(String, &String)> = (fixed.held.iter())
                        .filter_map(|name| Some((*relation.outputs.get(name)?, name)))
                        .flat_map(|(value, name)| {
                            let shown = shown_by(&relation, value, false).into_iter();
                            let own = relation.atom(value, false);
                            (shown.chain([own])).map(move |atom| (atom, name))
                        })
                        .collect();
                    let mut rules = relation.row_rules();
                    rules.extend(relation.numbered(relation.used_windows()));
                    let given = (held.iter().map(|(atom, _)| atom.clone()))
                        .chain(relation.qualified(&one.tests))
                        .chain(relation.fixed.iter().cloned());
                    let agreed = self.agreed(
                        select,
                        &relation,
                        (rules, given.collect()),
                        &one,
                        &rows,
                        rests,
                    )?;
                    if let Some((keys, names)) = agreed {
                        let used = held.into_iter();
                        let used = used.filter(|(atom, _)| names.contains(atom));
                        proof.held.extend(used.map(|(_, name)| name.clone()));
                        proof.keys.extend(one.keys.into_iter().chain(keys));
                        found = true;
                        break;
                    }
                }
                if !found {
                    continue 'cases;
                }
            }
            let mut seen = HashSet::new();
            proof.keys.retain(|key| seen.insert(*key));
            return Ok(Ok(Arc::new(proof)));
        }
        no()
    }

    /// The keys that leave one value to `case` in some of the rows that agree on `given`, and every
    /// name that this needs; `None` where nothing does. An input too may fix one of its fields in
    /// some rows, as a conditional or from the `coalesce(id, 0)` that it shows.
    fn agreed(
        &mut self,
        select: &Select<S::Id>,
        relation: &OrderedRelation<'_>,
        (mut rules, given): (Vec<RowRule>, Vec<String>),
        case: &Case,
        rows: &Rows<'_, S::Id>,
        rests: &mut Rests,
    ) -> Result<Option<Needed>, Asks<S::Id>> {
        // The fields that may lead on: what is read, keys, and what a JOIN compares.
        fn of(names: &[String]) -> Option<&str> {
            Some(names.first()?.split_once('.')?.0)
        }
        let leads = |rule: &&RowRule| {
            let last = rule.agreed.last();
            last.is_some_and(|name| name == ROW || name.ends_with('.'))
                || of(&rule.given) != of(&rule.agreed)
        };
        let of_windows: Vec<Expr> = (case.parts.values())
            .flat_map(|part| match part {
                Expr::WindowExpr(window) => relation.window_reads(*window),
                _ => Vec::new(),
            })
            .collect();
        let constants = self.constants(select, relation, &of_windows);
        let read = (case.parts.values().copied())
            .filter(|part| !matches!(part, Expr::WindowExpr(_)))
            .chain(of_windows);
        let read = read.flat_map(|value| fields_of(relation, value, true));
        let given_of = (rules.iter().filter(leads)).flat_map(|rule| rule.given.iter().cloned());
        let leading: HashSet<String> = given_of.collect();
        let given_of = (rules.iter().filter(leads)).flat_map(|rule| rule.given.iter().cloned());
        let names: IndexSet<String> = read.chain(given_of).collect();
        // What was found of them for another value.
        if let Some((found, own)) = self.memo.led.get(rows.relation) {
            rules.extend(found.iter().cloned());
            rests.extend(own);
        }
        let places: HashMap<&str, usize> = (select.inputs.iter().enumerate())
            .map(|(place, (binding, _))| (binding.as_str(), place))
            .collect();
        let place_of = |name: &str| match name.split_once('.') {
            Some((binding, _)) if relation.joined => places.get(binding).copied(),
            _ => (!relation.joined).then_some(0),
        };
        let mut open: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for name in names {
            let place = place_of(&name).filter(|_| relation.input.fields.contains_key(&name));
            if let Some(place) = place {
                open.entry(place).or_default().push(name);
            }
        }
        open.retain(|place, _| {
            (select.inputs.get(*place))
                .is_some_and(|(_, input)| !matches!(*self.body(input), Body::Own))
        });
        // How much was known of each input when it was asked.
        let mut asked: HashMap<usize, usize> = HashMap::new();
        loop {
            let closure = close(rules.iter(), |_| true, given.iter().cloned());
            if let Some(needed) = agreed_by(relation, case, &closure, Some(&constants)) {
                return Ok(Some(closure.trace(needed)));
            }
            let mut known: HashMap<usize, usize> = HashMap::new();
            for place in closure.known.iter().filter_map(|name| place_of(name)) {
                *known.entry(place).or_default() += 1;
            }
            let (mut more, mut missing) = (Vec::new(), Vec::new());
            for (place, names) in &open {
                let (Some(count), Some((binding, input))) =
                    (known.get(place), select.inputs.get(*place))
                else {
                    continue;
                };
                if asked.insert(*place, *count) == Some(*count) {
                    continue;
                }
                let held = known_fields(&closure, relation.joined, rows.inputs, *place);
                if held.is_empty() {
                    continue;
                }
                let named = |name: &String| match relation.joined {
                    true => format!("{binding}.{name}"),
                    false => name.clone(),
                };
                for name in names.iter().filter(|name| !closure.knows(name)) {
                    let column = name.split_once('.').filter(|_| relation.joined);
                    let fixed = Fixed {
                        column: column.map_or(name.as_str(), |(_, field)| field).to_owned(),
                        held: held.clone(),
                    };
                    let item = (input.clone(), Ask::Fixed(fixed));
                    let mut own = Rests::default();
                    let rule = match self.memo.known(&item, &mut own) {
                        None => {
                            missing.push(item);
                            continue;
                        }
                        Some((_, Err(_))) => None,
                        Some((_, Ok(proof))) => Some(RowRule {
                            given: proof.held.iter().map(named).collect(),
                            agreed: Arc::new(vec![name.clone()]),
                            not_none: false,
                            relied: proof.keys.clone(),
                        }),
                    };
                    rests.extend(&own);
                    let Some(rule) = rule else { continue };
                    if leading.contains(name) {
                        let led = self.memo.led.entry(rows.relation.clone()).or_default();
                        led.0.push(rule.clone());
                        led.1.extend(&own);
                    }
                    more.push(rule);
                }
            }
            if !missing.is_empty() {
                return Err(missing);
            }
            if more.is_empty() {
                return Ok(None);
            }
            rules.extend(more);
        }
    }

    /// `case` with each value of a group or a partition that its keys fix as that value, since many
    /// groups may show it, of every row that WHERE keeps, whatever the reader takes. What a `max`
    /// shows for a group is one of the rows that pass its own tests; a window shows it on the
    /// others too. Where only some of the groups fix it, as those without None in a unique key, or
    /// an earlier relation one value of a conditional, the case that it is another one stands beside
    /// it: of an aggregate only where `new`, as a new value of a group is there once.
    fn settled(
        &mut self,
        select: &Select<S::Id>,
        case: &Case,
        rows: &Rows<'_, S::Id>,
        new: bool,
        rests: &mut Rests,
    ) -> Result<Vec<Case>, Asks<S::Id>> {
        let mut settled = vec![Case {
            picks: Vec::new(),
            ..case.clone()
        }];
        for pick in &case.picks {
            // What is read in its place; its own value where nothing is.
            let mut readings: Vec<Option<Case>> = Vec::new();
            for shown in self.settled(select, &pick.shown, rows, true, rests)? {
                let fixed = self.fixed(select, pick, &shown, rows, rests)?;
                let always = fixed.as_ref().is_some_and(|(_, always)| *always);
                if !always && (new || pick.window.is_some()) {
                    readings.push(None);
                }
                let Some((keys, _)) = fixed else { continue };
                // Each row of a partition shows the value, that of its own row by these keys. A field
                // that all of them have is None in no row that counts; a conditional may be.
                let field = |value| shown.parts.values().any(|part| part == value);
                let (keys, own) = match pick.window {
                    Some(_) => {
                        let fields = shown.filled.iter().all(field);
                        (keys, always && pick.counts && fields)
                    }
                    None => (Vec::new(), false),
                };
                readings.push(Some(Case {
                    keys: [shown.keys, keys].concat(),
                    filled: if own { shown.filled } else { Vec::new() },
                    ..shown
                }));
            }
            if settled.len() > 1 && settled.len() * readings.len() > COLUMN_CASES {
                // What is read beside it proves no more alone.
                for case in &mut settled {
                    case.parts.shift_remove(&pick.name);
                }
                continue;
            }
            let each = settled.iter().flat_map(|case| {
                readings.iter().map(|reading| {
                    let mut case = case.clone();
                    if let Some(shown) = reading {
                        case.parts.shift_remove(&pick.name);
                        case.parts.extend(shown.parts.clone());
                        case.keys.extend(&shown.keys);
                        case.filled.extend(&shown.filled);
                        case.constant |= shown.constant;
                    }
                    case
                })
            });
            settled = either(Vec::new(), each.collect());
        }
        Ok(settled)
    }

    /// The declared keys that make `shown` the value of `pick`, if those of its group or partition
    /// fix it in some of them, and whether they do in each.
    fn fixed(
        &mut self,
        select: &Select<S::Id>,
        pick: &Pick,
        shown: &Case,
        rows: &Rows<'_, S::Id>,
        rests: &mut Rests,
    ) -> Result<Option<Shown>, Asks<S::Id>> {
        let ast = self.ast;
        let of = |needs: &Needs, facts, some: bool| {
            let mut relation = rows_of(ast, select, facts);
            relation.all = rows.all;
            let outputs = pick.window.is_some() && relation.group.is_some();
            let keys = match pick.window {
                Some(window) => relation.specification(window).0,
                None => relation.group.clone().unwrap_or_default(),
            };
            let mut given: Vec<String> = Vec::new();
            for key in keys {
                // By all rows of the group, also those that the aggregate leaves out.
                given.extend(relation.told(key, outputs));
                if some {
                    given.extend(shown_by(&relation, key, outputs));
                }
            }
            let rules = match pick.window {
                Some(_) => relation.row_rules(),
                None => {
                    relation.take(shown, needs);
                    relation.rules.clone()
                }
            };
            given.extend(relation.fixed.iter().cloned());
            (relation, rules, given)
        };
        let (relation, rules, given) = of(&self.memo.needs, rows.all, false);
        let each = relation.close(rules.iter(), given);
        if let Some(needed) = agreed_by(&relation, shown, &each, None) {
            return Ok(Some((each.relied(needed), true)));
        }
        let matched = self.joined(rows.relation, &Kept::matched(select), rows.inputs);
        let (relation, rules, given) = of(&self.memo.needs, &matched, true);
        let some = (rules, given);
        let agreed = self.agreed(select, &relation, some, shown, rows, rests)?;
        Ok(agreed.map(|(keys, _)| (keys, false)))
    }

    /// The rules of the outputs `names` that are `max(x)` or the like of a field `x` which the keys
    /// of each group or partition fix: rows that agree on one agree on the other.
    fn alike(
        &mut self,
        select: &Select<S::Id>,
        relation: &OrderedRelation<'_>,
        names: &BTreeSet<String>,
        rows: &Rows<'_, S::Id>,
        rests: &mut Rests,
    ) -> Result<Vec<RowRule>, Asks<S::Id>> {
        let constants = Constants::new();
        let mut rules = Vec::new();
        for value in names.iter().filter_map(|name| relation.outputs.get(name)) {
            let value = relation.resolve(*value, false);
            let shown = pick_of(self.ast, value).filter(|(_, window)| match window {
                // A frame can hold no row, and none that is the second.
                Some(window) => {
                    relation.authored_frame(*window).is_none()
                        && self.ast.get(*window).identity.name != "nth_value"
                }
                // `any(x)` is no `x` where that is None.
                None => semantic_aggregate_call_name(self.ast, value)
                    .is_some_and(|name| !GROUP_TEST_AGGREGATE_NAMES.contains(&name.as_str())),
            });
            let Some(field) = shown.and_then(|(shown, _)| relation.field(shown)) else {
                continue;
            };
            let family = Families::new(relation, &constants).family(value, false);
            for pick in family.iter().flat_map(|case| &case.picks) {
                let fixed = self.fixed(select, pick, &pick.shown, rows, rests)?;
                if let Some((keys, true)) = fixed {
                    for (one, other) in [(&pick.name, &field), (&field, &pick.name)] {
                        rules.push(RowRule {
                            given: vec![one.clone()],
                            agreed: Arc::new(vec![other.clone()]),
                            not_none: false,
                            relied: keys.clone(),
                        });
                    }
                }
            }
        }
        Ok(rules)
    }

    /// Whether what a reader takes of `columns` together is read once, as each alone is: too many
    /// values of theirs stand beside each other to ask about each. A row reads something of a
    /// column without a constant, or else of one of the others.
    fn each_column(
        &mut self,
        id: &S::Id,
        columns: Option<&Columns>,
        names: &[(String, Constant)],
        rests: &mut Rests,
    ) -> Result<Answer<S::Id>, Missing<S::Id>> {
        let mut all: Option<Proof> = None;
        let mut repeated = None;
        let unknown = || {
            Err(Arc::new(Repeats {
                relation: id.clone(),
                cause: Cause::Unknown,
            }))
        };
        for (name, constant) in names {
            let ask = Columns {
                read: BTreeSet::from([name.clone()]),
                ..columns.cloned().unwrap_or_default()
            };
            // What stands for a missing value of it is a value of its row beside the others: those
            // that are no constant in any row say what row that is where an outer JOIN has none.
            if *constant == Constant::Default {
                let values = names.iter().filter(|(_, kind)| *kind == Constant::Never);
                let mut read: BTreeSet<String> = values.map(|(name, _)| name.clone()).collect();
                read.insert(name.clone());
                let beside = Columns {
                    read: if read.len() < names.len() {
                        read
                    } else {
                        ask.read.clone()
                    },
                    beside: true,
                    ..ask.clone()
                };
                let item = (id.clone(), Ask::Columns(beside));
                match self.memo.known(&item, rests) {
                    None => return Err(Missing::All(vec![item])),
                    Some((_, Ok(proof))) => return Ok(Ok(Arc::clone(proof))),
                    Some((_, Err(_))) => {}
                }
            }
            let item = (id.clone(), Ask::Columns(ask));
            match (self.memo.known(&item, rests), &mut all) {
                (None, _) => return Err(Missing::All(vec![item])),
                (Some((_, Ok(proof))), _) if *constant == Constant::Never => {
                    return Ok(Ok(Arc::clone(proof)));
                }
                (Some((_, Ok(proof))), None) => all = Some(Proof::clone(proof)),
                (Some((_, Ok(proof))), Some(all)) => {
                    if !all.join(proof) {
                        return Ok(unknown());
                    }
                }
                (Some((_, Err(repeats))), _) => {
                    repeated = repeated.or(Some(Arc::clone(repeats)));
                }
            }
        }
        Ok(match (repeated, all) {
            (Some(repeats), _) => Err(repeats),
            (None, Some(proof)) => Ok(Arc::new(proof)),
            (None, None) => unknown(),
        })
    }

    /// The facts of the JOIN rows that have `case`; `None` where none has it.
    fn facts_of(
        &mut self,
        id: &S::Id,
        select: &Select<S::Id>,
        case: &Case,
        inputs: &[(String, Arc<RowFacts>)],
    ) -> Option<Arc<RowFacts>> {
        let mut kept = Kept::all(select);
        let mut facts = self.joined(id, &kept, inputs);
        // Each round leaves out one kind of row at least of a JOIN.
        while kept.joins.iter().any(|join| kept.is_open(join)) {
            let mut relation = rows_of(self.ast, select, &facts);
            relation.take(case, &self.memo.needs);
            let next = kept.reduced(&relation, inputs, case, &self.memo.tests, None)?;
            if next.same(&kept) {
                break;
            }
            kept = next;
            facts = self.joined(id, &kept, inputs);
        }
        Some(facts)
    }

    /// The proofs that `case`, one of the values that `ask` can read in a row, is read once.
    fn case(
        &mut self,
        id: &S::Id,
        select: &Select<S::Id>,
        ask: &Ask,
        case: &Case,
        inputs: &[(String, Arc<RowFacts>)],
        rests: &mut Rests,
    ) -> Result<Proofs<S::Id>, Asks<S::Id>> {
        let columns = match ask {
            Ask::Columns(columns) => Some(columns),
            _ => None,
        };
        let no = |cause: Cause| {
            Ok(Err(Arc::new(Repeats {
                relation: id.clone(),
                cause,
            })))
        };
        let Some(facts) = self.facts_of(id, select, case, inputs) else {
            return Ok(Ok(vec![Arc::default()]));
        };
        let mut relation = rows_of(self.ast, select, &facts);
        relation.take(case, &self.memo.needs);
        if let Some(sets) = columns.and_then(|columns| columns.sets.as_ref()) {
            relation.take_values(&sets.values);
        }
        let groups = after_groups(ask);
        let read = Read::of(&relation, case, groups);
        // A new value of the relation's own row, or a constant, which counts its rows.
        if read.own || read.is_empty() {
            return Ok(Ok(Vec::new()));
        }
        if columns.is_some() && read.is_captured() {
            return Ok(Ok(vec![Arc::new(Proof {
                keys: case.keys.clone(),
                captured: Some(read.captured),
                ..Proof::default()
            })]));
        }
        if !read.moved.is_empty() {
            match self.moved(id, &relation, &read.moved, rests)? {
                Ok(proofs) => return Ok(Ok(proofs)),
                Err(repeats) if read.fields.is_empty() && read.windows.is_empty() => {
                    return Ok(Err(repeats));
                }
                Err(_) => {}
            }
        }

        let mut held: IndexMap<String, Option<&String>> = IndexMap::new();
        match ask {
            Ask::Columns(columns) => {
                for name in &columns.held {
                    if let Some(value) = relation.outputs.get(name) {
                        let told = relation.told(*value, false).into_iter();
                        held.extend(told.map(|value| (value, Some(name))));
                    }
                }
            }
            Ask::Fixed(_) | Ask::List(_) => {}
            Ask::Value(value) => {
                let outputs = value.groups && relation.group.is_some();
                for key in &value.held {
                    let told = relation.told(*key, outputs).into_iter();
                    held.extend(told.map(|value| (value, None)));
                }
                held.extend(value.names.iter().map(|name| (name.clone(), None)));
            }
        }
        let mut given: Vec<String> = held.keys().cloned().collect();
        given.extend(relation.fixed.iter().cloned());
        let mut rules = if groups {
            relation.row_rules()
        } else {
            relation.rules.clone()
        };
        if columns.is_some() {
            rules.extend(relation.numbered(relation.used_windows()));
            given.extend(relation.qualified(&case.tests));
        }
        let mut alike = Vec::new();
        if let Some(columns) = columns {
            let names = columns.held.iter().chain(columns.apart.iter().flatten());
            let names = names.cloned().collect();
            let rows = Rows {
                relation: id,
                all: &self.joined(id, &Kept::all(select), inputs),
                inputs,
            };
            alike = self.alike(select, &relation, &names, &rows, rests)?;
            rules.extend(alike.iter().cloned());
        }

        let joined = !select.joins.is_empty();
        for window in &read.windows {
            let (partition, _) = relation.specification(*window);
            let outputs = relation.group.is_some();
            given.extend(
                partition
                    .into_iter()
                    .flat_map(|key| relation.told(key, outputs)),
            );
        }
        let Some(mut parts) = parts(select, &read.fields) else {
            return no(Cause::Unknown);
        };
        let mut lists = Vec::new();
        for (place, fields) in &parts {
            let Some((source, list)) = unnested(select, *place) else {
                continue;
            };
            let input = select.inputs.get(source).map(|(_, input)| input.clone());
            let Some(item) =
                input.and_then(|input| self.elements(&input, &list, fields, case.beside))
            else {
                return no(Cause::Unknown);
            };
            match self.memo.known(&item, rests) {
                None => lists.push(item),
                Some((_, Ok(proof))) if proof.captured.is_some() => return no(Cause::Unknown),
                Some((_, Ok(_))) => {}
                Some((answer, Err(_))) => {
                    return no(Cause::Input {
                        place: *place,
                        answer,
                        alone: false,
                    });
                }
            }
        }
        if !lists.is_empty() {
            return Err(lists);
        }
        let apart = apart(&relation, select, &parts, ask, &alike, groups, &given);
        let mut answered: BTreeSet<usize> = BTreeSet::new();
        let mut seeds: Vec<RowRule> = Vec::new();
        let mut zero = case.zero;
        loop {
            let closure = close(
                rules.iter().chain(&seeds),
                |name| relation.is_present(name),
                given.iter().cloned(),
            );
            let proved = |closure: &Closure<'_>| {
                Some(closure.trace(whole(&relation, closure, ask, groups)?))
            };
            let found = proved(&closure);
            // With a key, an input that is asked too may show that the proof needs none.
            let keyless = found.as_ref().is_some_and(|(keys, _)| keys.is_empty());
            let without = found.as_ref().filter(|_| !keyless).map(|_| {
                close(
                    (rules.iter().chain(&seeds)).filter(|rule| rule.relied.is_empty()),
                    |name| relation.is_present(name),
                    given.iter().cloned(),
                )
            });
            let known = |place: usize| {
                known_fields(without.as_ref().unwrap_or(&closure), joined, inputs, place)
            };
            let mut missing = Vec::new();
            let mut more = Vec::new();
            let mut repeated: Option<(usize, usize)> = None;
            // An input that shows a captured field, and the inputs that have it.
            let mut outer: Option<(usize, Vec<(usize, String)>)> = None;
            for (place, fields) in &parts {
                let Some((binding, rows)) = inputs.get(*place) else {
                    continue;
                };
                let row = if joined {
                    row_of(binding)
                } else {
                    ROW.to_owned()
                };
                if keyless || answered.contains(place) || found.is_none() && closure.knows(&row) {
                    continue;
                }
                let (source, read) = listed(select, *place, fields.clone());
                let (Some((owner, facts)), Some((_, input))) =
                    (inputs.get(source), select.inputs.get(source))
                else {
                    continue;
                };
                let named = |name: &String| {
                    if joined {
                        format!("{owner}.{name}")
                    } else {
                        name.clone()
                    }
                };
                let whole = if joined {
                    let known = self.memo.wholes.entry((id.clone(), *place));
                    Arc::clone(known.or_insert_with(|| whole_input(binding, rows)))
                } else {
                    Arc::new(vec![ROW.to_owned()])
                };
                // What is said of the rows of a `let` holds among those of one outer row. A stored
                // row that it shows has one value of `proof.outer`, whatever outer row shows it.
                let seed = |agreed: Arc<Vec<String>>, proof: &Proof| {
                    let rule = |given: Vec<String>, agreed| RowRule {
                        given: proof.held.iter().map(named).chain(given).collect(),
                        agreed,
                        not_none: false,
                        relied: proof.keys.clone(),
                    };
                    let others = facts.outer.difference(&proof.outer).cloned();
                    let equal = (!proof.outer.is_empty())
                        .then(|| Arc::new(proof.outer.iter().cloned().collect()));
                    (equal.map(|equal| rule(Vec::new(), equal)).into_iter())
                        .chain([rule(others.collect(), agreed)])
                };
                if matches!(ask, Ask::Value(Value { rows: true, .. })) || !self.repeating(input) {
                    answered.insert(*place);
                    more.extend(seed(whole, &Proof::default()));
                    continue;
                }
                let apart = (apart.as_ref().filter(|_| source == *place))
                    .map(|apart| apart.get(place).cloned().unwrap_or_default());
                let whole = apart
                    .as_ref()
                    .map_or(whole, |apart| Arc::new(apart.iter().map(named).collect()));
                let filled = |name: &&String| {
                    (facts.fields.get(*name)).is_some_and(|field| field.may_be_none)
                        && relation.is_present(&named(name))
                };
                let sets = self.has_sets(input).then(|| {
                    let names = facts.fields.keys().filter_map(|name| {
                        let row = named(name);
                        let null = relation.nulls.contains(&row).then_some(OneValue::None);
                        let value = null.or_else(|| relation.truth.get(&row).copied());
                        Some((name.clone(), value?))
                    });
                    Box::new(OfSets {
                        values: names.collect(),
                        set: None,
                    })
                });
                let item = (
                    input.clone(),
                    Ask::Columns(Columns {
                        read,
                        held: known(source),
                        filled: facts.fields.keys().filter(filled).cloned().collect(),
                        sets,
                        apart,
                        tests: case.constant,
                        beside: case.beside,
                        zero,
                    }),
                );
                match self.memo.known(&item, rests) {
                    None => missing.push(item),
                    Some((_, Ok(found))) => match &found.captured {
                        None => {
                            answered.insert(*place);
                            more.extend(seed(whole, found));
                        }
                        Some(captured) => {
                            let read = captured.iter().map(|name| {
                                let (binding, field) = name.split_once('.')?;
                                let mut names = select.inputs.iter().map(|(name, _)| name);
                                let place = names.position(|name| name == binding)?;
                                Some((place, field.to_owned()))
                            });
                            let Some(read) = read.collect::<Option<Vec<_>>>() else {
                                return no(Cause::Unknown);
                            };
                            outer.get_or_insert((*place, read));
                        }
                    },
                    Some((answer, Err(_))) => {
                        repeated.get_or_insert((*place, answer));
                    }
                }
            }
            if !missing.is_empty() {
                return Err(missing);
            }
            // It is read as often as the row that has the captured field, whatever that is.
            if let Some((place, read)) = outer {
                zero = false;
                parts.remove(&place);
                for (place, field) in read {
                    parts.entry(place).or_default().insert(field);
                }
                seeds.extend(more);
                continue;
            }
            if let Some((mut keys, mut names)) = found.filter(|_| more.is_empty()) {
                let mut dropped: Vec<SourceKey> = Vec::new();
                for key in keys.clone() {
                    dropped.push(key);
                    let kept =
                        |rule: &&RowRule| !rule.relied.iter().any(|key| dropped.contains(key));
                    let rest = close(
                        rules.iter().chain(&seeds).filter(kept),
                        |name| relation.is_present(name),
                        given.iter().cloned(),
                    );
                    match proved(&rest) {
                        Some(less) if less.0.iter().all(|key| keys.contains(key)) => {
                            (keys, names) = less;
                        }
                        _ => {
                            dropped.pop();
                        }
                    }
                }
                let used = |(atom, name): (&String, &Option<&String>)| {
                    name.filter(|_| names.contains(atom)).cloned()
                };
                // One stored row that two outer rows show has a captured value of both.
                let equal = &relation.equal_outer;
                let mut outer = BTreeSet::new();
                if !equal.is_empty() {
                    let alike = (relation.fixed.iter())
                        .filter(|name| equal.iter().all(|(field, _)| field != *name));
                    let alike = close(
                        rules.iter().chain(&seeds),
                        |name| relation.is_present(name),
                        alike.cloned(),
                    );
                    for (field, name) in equal {
                        let known = alike.knows(field).then(|| vec![field.clone()]);
                        if let Some(needed) = known.or_else(|| whole_row(&alike)) {
                            keys.extend(alike.relied(needed));
                            outer.insert(name.clone());
                        }
                    }
                }
                return Ok(Ok(vec![Arc::new(Proof {
                    keys: keys.into_iter().chain(case.keys.iter().copied()).collect(),
                    held: held.iter().filter_map(used).collect(),
                    outer,
                    captured: None,
                })]));
            }
            if more.is_empty() {
                if let Some((place, answer)) = repeated {
                    let rows = parts.keys().filter_map(|place| inputs.get(*place));
                    let once = close(
                        rules.iter().chain(&seeds),
                        |name| relation.is_present(name),
                        (given.iter().cloned()).chain(rows.flat_map(|(binding, rows)| {
                            if joined {
                                Vec::clone(&whole_input(binding, rows))
                            } else {
                                vec![ROW.to_owned()]
                            }
                        })),
                    );
                    return no(Cause::Input {
                        place,
                        answer,
                        alone: proved(&once).is_some(),
                    });
                }
                if let ([window, ..], true) = (&*read.windows, read.fields.is_empty()) {
                    return no(Cause::Window(*window));
                }
                if parts.is_empty() {
                    return no(Cause::Unknown);
                }
                return no(repeating_joins(&relation, inputs, select, &parts, &closure));
            }
            seeds.extend(more);
        }
    }
}

/// The rows that the JOINs of `relation` give.
struct Rows<'r, R> {
    relation: &'r R,
    /// The facts of all of them.
    all: &'r RowFacts,
    inputs: &'r [(String, Arc<RowFacts>)],
}

/// The names of `closure` that leave one value to each part of `case`, or do so in some rows, where
/// `constants` has the fields that show a constant in some.
fn agreed_by(
    relation: &OrderedRelation<'_>,
    case: &Case,
    closure: &Closure<'_>,
    constants: Option<&Constants>,
) -> Option<Vec<String>> {
    let agreed = |value: Expr| relation.agreed(value, false, closure, false);
    let of = |part: Expr| {
        let window = match part {
            Expr::WindowExpr(window) => Some(window),
            _ => None,
        };
        // A partition by a conditional is one by each of its values, and by a constant of one.
        let some = || {
            let total = |window| is_total(relation, window);
            let window = window.filter(|window| total(*window) || !relation.walks(*window))?;
            let mut families = Families::new(relation, constants?);
            let mut reads = relation.window_reads(window);
            if total(window) {
                // One value of the partition, by whatever its rows are ordered.
                reads.truncate(reads.len() - relation.specification(window).1.len());
            }
            if total(window) || relation.shares_all(window) {
                let call = relation.ast.get(relation.ast.get(window).call);
                reads.drain(..call.arguments.len());
            }
            let needed: Option<Vec<_>> = (reads.into_iter())
                .map(|read| {
                    (families.family(read, false).iter()).find_map(|case| {
                        let parts = case.parts.values().map(|part| agreed(*part));
                        Some(parts.collect::<Option<Vec<_>>>()?.concat())
                    })
                })
                .collect();
            Some(needed?.concat())
        };
        // One row has one value of an aggregate or a window too.
        let shown = window.is_some() || semantic_aggregate_call_name(relation.ast, part).is_some();
        (agreed(part).or_else(some)).or_else(|| whole_row(closure).filter(|_| shown))
    };
    let needed: Option<Vec<_>> = case.parts.values().map(|part| of(*part)).collect();
    needed.map(|names| names.concat())
}

/// The functions whose value tells most of the values of their argument apart.
const TELLING: [&str; 21] = [
    "abs",
    "add_months",
    "coalesce",
    "concat",
    "days",
    "hours",
    "instant",
    "local",
    "lower",
    "lpad",
    "microseconds",
    "milliseconds",
    "minutes",
    "nullif",
    "replace",
    "round",
    "seconds",
    "total_seconds",
    "trim",
    "upper",
    "weeks",
];

/// The fields that `key`, if it is computed, fixes in some rows, as `coalesce(id, 0)` or `Text(id)`.
fn shown_by(relation: &OrderedRelation<'_>, key: Expr, outputs: bool) -> Vec<String> {
    let ast = relation.ast;
    let (mut fields, mut seen) = (Vec::new(), HashSet::new());
    let mut pending = vec![key];
    while let Some(node) = pending.pop() {
        let node = relation.resolve(node, outputs);
        if !seen.insert(node) {
            continue;
        }
        if let Some(field) = relation.direct_field(node) {
            fields.push(field);
            continue;
        }
        match node {
            Expr::ConditionalExpr(id) => {
                pending.extend([ast.get(id).when_true, ast.get(id).when_false]);
            }
            Expr::UnaryExpr(id) => pending.push(ast.get(id).operand),
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                let sides = [node.left, node.right];
                if ["+", "-", "*"].contains(&node.operator.as_str())
                    || node.operator == "/" && has_fraction(relation, sides.to_vec(), outputs)
                {
                    pending.extend(sides);
                }
            }
            Expr::CastExpr(id) => pending.push(ast.get(id).value),
            Expr::CallExpr(id) if callee_name(ast, id) == "coalesce" => {
                pending.extend(relation.coalesced(id, outputs, |name| relation.is_always(name)));
            }
            Expr::CallExpr(id) if TELLING.contains(&callee_name(ast, id).as_str()) => {
                pending.extend(ast.get(id).arguments.iter().copied());
            }
            _ => pending.extend(pick_of(ast, node).map(|(value, _)| value)),
        }
    }
    fields
}

/// Whether one of the numbers `pending` is a `Float` or a `Decimal`: `/` of two Ints drops the
/// fraction, by which it gathers many of them.
fn has_fraction(relation: &OrderedRelation<'_>, mut pending: Vec<Expr>, outputs: bool) -> bool {
    let ast = relation.ast;
    let is_fraction = |kind: &str| ["Float", "Decimal"].contains(&kind);
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        let node = relation.resolve(node, outputs);
        if !seen.insert(node) {
            continue;
        }
        let kind = match node {
            Expr::LiteralExpr(id) => match ast.get(id).value {
                LiteralValue::Float(_) | LiteralValue::Decimal(_) => Some("Float"),
                _ => None,
            },
            Expr::ParameterRefExpr(id) => Some(ast.get(id).type_name.as_str()),
            Expr::CastExpr(id) => Some(ast.get(ast.get(id).target).name.as_str()),
            _ => (relation.direct_field(node).as_ref())
                .and_then(|field| relation.input.fields.get(field)?.type_name.as_deref()),
        };
        if kind.is_some_and(is_fraction) {
            return true;
        }
        match node {
            Expr::UnaryExpr(id) => pending.push(ast.get(id).operand),
            Expr::BinaryExpr(id) => pending.extend([ast.get(id).left, ast.get(id).right]),
            Expr::ConditionalExpr(id) => {
                pending.extend([ast.get(id).when_true, ast.get(id).when_false]);
            }
            Expr::CallExpr(id) if TELLING.contains(&callee_name(ast, id).as_str()) => {
                pending.extend(ast.get(id).arguments.iter().copied());
            }
            _ => pending.extend(pick_of(ast, node).map(|(value, _)| value)),
        }
    }
    false
}

/// The fields of the input `place` that `closure` knows.
fn known_fields(
    closure: &Closure<'_>,
    joined: bool,
    inputs: &[(String, Arc<RowFacts>)],
    place: usize,
) -> BTreeSet<String> {
    let Some((binding, rows)) = inputs.get(place) else {
        return BTreeSet::new();
    };
    let names = closure.known.iter().map(|name| &**name);
    if joined {
        let row = row_of(binding);
        return (names.filter_map(|name| name.strip_prefix(&row)))
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
    }
    (names.filter(|name| rows.open || rows.fields.contains_key(*name)))
        .filter(|name| *name != ROW && !name.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// `fields` of the JOIN rows of `select` by the place of their input, if each is one of an input.
fn parts<R>(
    select: &Select<R>,
    fields: &IndexSet<String>,
) -> Option<BTreeMap<usize, BTreeSet<String>>> {
    let mut parts: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for name in fields {
        let (place, field) = if select.joins.is_empty() {
            (0, name.as_str())
        } else {
            let (binding, field) = name.split_once('.')?;
            let place = select.inputs.iter().position(|(name, _)| name == binding)?;
            (place, field)
        };
        parts.entry(place).or_default().insert(field.to_owned());
    }
    Some(parts)
}

/// The fields of each input by whose values alone the reader of `columns` tells the rows of the
/// relation apart: those of its GROUP BY keys, of its DISTINCT outputs, of what the reader itself
/// tells its rows apart by, or of the partition of a `row_number()` that is `given`, where `alike`
/// has the fields that some of them show; `None` where each JOIN row is one of its own.
fn apart<R>(
    relation: &OrderedRelation<'_>,
    select: &Select<R>,
    read: &BTreeMap<usize, BTreeSet<String>>,
    ask: &Ask,
    alike: &[RowRule],
    groups: bool,
    given: &[String],
) -> Option<BTreeMap<usize, BTreeSet<String>>> {
    let columns = match ask {
        Ask::Columns(columns) => Some(columns),
        _ => None,
    };
    let fields = |mut values: Vec<Expr>| {
        let mut read = Read::default();
        values.retain(|value| {
            let value = relation.atom(*value, false);
            // One that is held tells no rows apart, whatever it is computed from.
            if given.contains(&value) {
                return false;
            }
            let shown = alike.iter().find(|rule| rule.given[..] == [&*value]);
            read.fields
                .extend(shown.iter().flat_map(|rule| rule.agreed.iter().cloned()));
            shown.is_none()
        });
        read.take(relation, values, groups);
        read.is_plain().then_some(read.fields)
    };
    let shown = columns.and_then(|columns| match &columns.apart {
        Some(names) => Some(
            (names
                .iter()
                .filter_map(|name| relation.outputs.get(name).copied()))
            .collect(),
        ),
        None => (relation.distinct).then(|| relation.outputs.values().copied().collect()),
    });
    let keys = relation.group.clone().filter(|_| groups);
    let first = columns.and_then(|_| {
        (relation.used_windows().iter().copied())
            .filter(|window| relation.ast.get(*window).identity.name == "row_number")
            .find(|window| given.contains(&relation.atom(Expr::WindowExpr(*window), false)))
            .map(|window| relation.specification(window).0)
    });
    let names = match ask {
        Ask::Value(value) => value.apart.as_ref(),
        _ => None,
    };
    let mut fields = (names.map(|names| names.iter().cloned().collect()))
        .or_else(|| first.and_then(fields))
        .or_else(|| shown.and_then(fields))
        .or_else(|| keys.and_then(fields))?;
    let known = parts(select, &fields)?
        .into_keys()
        .all(|place| read.contains_key(&place));
    if !known {
        // What leads to those of the other inputs.
        let equal = select.joins.iter().flat_map(RowJoin::pairs);
        fields.extend(equal.flat_map(|(left, right)| [left.clone(), right.clone()]));
    }
    parts(select, &fields)
}

/// The input whose rows the `fields` of input `place` are read of: an element is read as often as
/// the row that has its list.
fn listed<R>(
    select: &Select<R>,
    place: usize,
    fields: BTreeSet<String>,
) -> (usize, BTreeSet<String>) {
    unnested(select, place).map_or((place, fields), |(source, list)| {
        (source, BTreeSet::from([list]))
    })
}

/// The input and its list whose elements the input `place` has as rows.
fn unnested<R>(select: &Select<R>, place: usize) -> Option<(usize, String)> {
    (select.joins.iter())
        .find(|join| join.target == place)
        .and_then(|join| join.unnests.clone())
}

/// The relation over JOIN rows `facts`.
pub(super) fn rows_of<'a, R>(
    ast: &'a Ast,
    select: &'a Select<R>,
    facts: &'a RowFacts,
) -> OrderedRelation<'a> {
    let relation = OrderedRelation::from_select(ast, select, facts, None);
    match &select.set {
        Some(set) => relation.of_set(set),
        None => relation,
    }
}

/// Inputs whose rows are fixed by one row of `from` after WHERE, even without the grouping
/// keys that the author may remove. Used only for advice about removing explicit JOINs.
pub(crate) fn fixed_inputs<R>(
    ast: &Ast,
    body: &Body<R>,
    inputs: &[(String, Arc<RowFacts>)],
    from: &str,
) -> BTreeSet<String> {
    let Body::Select(select) = body else {
        return BTreeSet::new();
    };
    let input = (inputs.iter().enumerate()).find(|(_, (name, _))| name == from);
    let Some((place, (_, rows))) = input else {
        return BTreeSet::new();
    };
    let mut kept = Kept::all(select);
    let tests = Tests::default();
    let case = Case::default();
    loop {
        let facts = kept.rows(inputs);
        let relation = rows_of(ast, select, &facts);
        if kept.joins.iter().any(|join| kept.is_open(join)) {
            let Some(next) = kept.reduced(&relation, inputs, &case, &tests, Some(place)) else {
                return inputs.iter().map(|(name, _)| name.clone()).collect();
            };
            if !next.same(&kept) {
                kept = next;
                continue;
            }
        }
        let own = whole_input(from, rows);
        let given = own.iter().chain(&relation.fixed).cloned();
        let closure = relation.close(relation.rules.iter(), given);
        return (inputs.iter())
            .filter(|(name, _)| closure.knows(&row_of(name)))
            .map(|(name, _)| name.clone())
            .collect();
    }
}

/// The grouping sets of a GROUP BY that has several, unless one of them is read alone.
fn select_sets<R>(ast: &Ast, select: &Select<R>) -> Vec<Vec<usize>> {
    if select.set.is_some() {
        return Vec::new();
    }
    of_definition!(ast, select.definition, |node| sets_of(
        ast,
        node.group_by_clause
    ))
}

/// The values that `ask` can read in a row.
#[derive(Debug)]
enum Cases {
    /// Those that are no constant.
    Each(Vec<Case>),
    /// Each combination of the values of its columns, which are too many: those that read
    /// something, each with whether a row can have a constant there.
    Columns(Vec<(String, Constant)>),
    Unknown,
}

/// The values that `ask` can read in a row of `relation`, of which no reader has left any out; each
/// of `constants` is a field that shows a constant in some rows.
fn cases(relation: &OrderedRelation<'_>, ask: &Ask, constants: &Constants) -> Cases {
    let ast = relation.ast;
    let mut families = Families::new(relation, constants);
    let mut cases = match ask {
        Ask::Value(value) => {
            (families.taken(value.value, value.filled, value.sum, value.zero)).cases
        }
        Ask::Columns(columns) => {
            let output = |name: &String| relation.outputs.get(name).copied();
            let values: Option<Vec<_>> = (columns.read.iter())
                .map(|name| Some((output(name)?, columns.filled.contains(name))))
                .collect();
            let Some(values) = values else {
                return Cases::Unknown;
            };
            let taken: Vec<Taken> = (values.iter())
                .map(|(value, filled)| families.taken(*value, *filled, false, columns.zero))
                .collect();
            // What stands beside a value for a column that is None in every row is of no row.
            let is_none = |filled: bool, taken: &Taken| {
                columns.beside && !filled && taken.cases.is_empty() && taken.constants.is_empty()
            };
            let mut read = values.iter().zip(&taken);
            if !values.is_empty() && read.all(|((_, filled), taken)| is_none(*filled, taken)) {
                return Cases::Unknown;
            }
            let constant = columns.tests || taken.iter().all(|taken| taken.cases.is_empty());
            let read: Vec<Vec<Case>> = (values.iter().zip(taken))
                .map(|((value, filled), taken)| match is_none(*filled, &taken) {
                    true => vec![Case::default()],
                    false => families.column(*value, taken, constant),
                })
                .collect();
            let several = read.iter().filter(|cases| cases.len() > 1).count() > 1;
            // What reads several columns makes one value of them.
            let mut cases = vec![Case::default()];
            for one in &read {
                let many = several && cases.len().saturating_mul(one.len()) > CASES;
                if !many {
                    cases = together(cases, one.clone(), usize::MAX);
                }
                if many || several && cases.len() > COLUMN_CASES {
                    let names = columns.read.iter().zip(&read);
                    let names =
                        names.filter(|(_, cases)| cases.iter().any(|case| !case.parts.is_empty()));
                    let names = names.map(|(name, cases)| (name.clone(), constant_of(cases)));
                    return Cases::Columns(names.collect());
                }
            }
            let mut cases = families.bounded(cases);
            for case in &mut cases {
                let others = (columns.filled.difference(&columns.read)).filter_map(output);
                case.filled.extend(others);
                // An aggregate has a value where one row of its group has.
                case.filled.retain(|value| {
                    !any_expression(ast, vec![*value], &|node| {
                        semantic_aggregate_call_name(ast, node).is_some()
                    })
                });
                if columns.tests || columns.beside {
                    if case.parts.is_empty() {
                        *case = case.standing();
                    }
                    case.beside = true;
                }
            }
            cases
        }
        Ask::Fixed(_) | Ask::List(_) => return Cases::Unknown,
    };
    cases.retain(|case| !case.parts.is_empty());
    Cases::Each(cases)
}

impl OrderedRelation<'_> {
    /// The rows of one of its grouping sets, `set`, which are those of a GROUP BY over its keys.
    fn of_set(mut self, set: &[usize]) -> Self {
        let keys = self.group.take().unwrap_or_default();
        let keys: Vec<Expr> = (set.iter())
            .filter_map(|place| keys.get(*place).copied())
            .collect();
        let names = keys.iter().map(|key| self.atom(*key, false)).collect();
        self.sets = Vec::new();
        self.flags = Vec::new();
        self.grouped = vec![RowRule::key(names, false, Vec::new())];
        self.group = Some(keys);
        self
    }

    /// Keeps the rows in which its outputs have `values`.
    fn take_values(&mut self, values: &BTreeMap<String, OneValue>) {
        for (name, value) in values {
            let Some(output) = self.outputs.get(name).copied() else {
                continue;
            };
            let output = self.resolve(output, false);
            let field = match value {
                OneValue::None => {
                    let name = self.atom(output, false);
                    self.fixed.insert(name.clone());
                    self.nulls.insert(name);
                    None
                }
                OneValue::Bool(true) => {
                    self.keep(output);
                    None
                }
                OneValue::Bool(false) => match self.tested(output) {
                    (value, false) => {
                        self.keep(value);
                        None
                    }
                    (value, true) => self.field(value),
                },
                OneValue::Level(_) => self.field(output),
            };
            self.truth.extend(field.map(|field| (field, *value)));
        }
    }

    /// The grouping sets of whose rows a reader of `columns` takes several together, by their
    /// places, and those of which it reads any.
    fn sets_together(&self, columns: &Columns) -> (Vec<usize>, Vec<usize>) {
        let keys: Vec<String> = (self.group.iter().flatten())
            .map(|key| self.atom(*key, false))
            .collect();
        let output = |name: &String| Some(self.atom(*self.outputs.get(name)?, false));
        let place = |name: &String| {
            let atom = output(name)?;
            keys.iter().position(|key| *key == atom)
        };
        let flag = |key: &String| flag_atom(std::slice::from_ref(key));
        let shows = |place: &usize| {
            let rule = |rule: &RowRule| {
                rule.given == keys[*place..=*place] && *rule.agreed == [flag(&keys[*place])]
            };
            self.grouped.iter().any(rule)
        };
        let mut known = BTreeMap::new();
        for (name, value) in columns.sets.iter().flat_map(|sets| &sets.values) {
            let number = match value {
                OneValue::None => {
                    known.extend(place(name).filter(shows).map(|place| (place, true)));
                    continue;
                }
                OneValue::Bool(value) => u64::from(*value),
                OneValue::Level(value) => *value,
            };
            let flag = self
                .outputs
                .get(name)
                .filter(|value| is_flag(self.ast, **value));
            let of = flag.map_or_else(Vec::new, |flag| child_expressions(self.ast, *flag));
            for (digit, key) in of.into_iter().rev().enumerate() {
                let atom = self.atom(key, false);
                let place = keys.iter().position(|key| *key == atom);
                known.extend(place.map(|place| (place, number >> digit & 1 == 1)));
            }
        }
        known.extend(
            columns
                .filled
                .iter()
                .filter_map(|name| Some((place(name)?, false))),
        );
        let held = columns.held.iter().filter_map(output);
        let closure = close(self.grouped.iter(), |_| true, held);
        let told = (keys.iter().enumerate())
            .filter(|(_, key)| closure.knows(&flag(key)))
            .map(|(place, _)| place)
            .collect();
        let read = sets_read_together(&self.sets, &known, &BTreeSet::new());
        let read = if read.is_empty() {
            let left = |set: &Vec<usize>| {
                (known.iter()).all(|(key, totalled)| set.contains(key) != *totalled)
            };
            (0..self.sets.len())
                .filter(|place| left(&self.sets[*place]))
                .collect()
        } else {
            read
        };
        (sets_read_together(&self.sets, &known, &told), read)
    }

    /// Keeps the rows that count with `case`.
    fn take(&mut self, case: &Case, needs: &Needs) {
        for test in case.tests.iter().chain(&case.kept) {
            self.keep(*test);
        }
        for value in &case.filled {
            let name = self.atom(*value, false);
            self.present.insert(name);
            let mut needs = needs.borrow_mut();
            let NeededFields {
                fields,
                known,
                last,
            } = &mut *needs;
            if last.replace(self.definition) != Some(self.definition) {
                known.clear();
            }
            let needed = fields
                .entry((self.definition, *value))
                .or_insert_with(|| self.needed(*value, known));
            self.present.extend(needed.iter().cloned());
        }
        for value in &case.empty {
            let name = self.atom(*value, false);
            self.fixed.insert(name.clone());
            self.nulls.insert(name);
        }
    }

    /// The fields without which `value` is None; `known` as in [`possible`], by the field.
    fn needed(&self, value: Expr, known: &mut HashMap<String, Possible>) -> Vec<String> {
        let mut read = Read::default();
        read.take(self, vec![value], false);
        let is_needed = |field: &String| {
            let missing = |name: &str| {
                if name == field {
                    _only_null()
                } else {
                    _unknown()
                }
            };
            let known = known.entry(field.clone()).or_default();
            always_null(&possible(self, value, true, &missing, known))
        };
        read.fields.into_iter().filter(is_needed).collect()
    }
}

/// What an aggregate reads of a row: a conditional is an aggregate of the values that it can have,
/// each judged by itself.
#[derive(Default)]
struct Taken {
    /// The values that are no constant: a row has one of them.
    cases: Vec<Case>,
    /// The others.
    constants: Vec<Case>,
}

/// One value that a row can have, whose test keeps rows as a WHERE does.
#[derive(Clone, Debug, Default, PartialEq)]
struct Case {
    /// What it reads together, by the name of each value; nothing for a constant. What is read once
    /// with some of it is read once with all.
    parts: IndexMap<String, Expr>,
    /// True in every row that counts with it.
    tests: Vec<Expr>,
    /// The same of the row that an aggregate shows, by the fields before GROUP BY alone.
    kept: Vec<Expr>,
    /// Not None in any of them.
    filled: Vec<Expr>,
    /// Inputs needed in every row that counts, though different fields can say so.
    required: BTreeSet<String>,
    /// None in each of them.
    empty: Vec<Expr>,
    /// The declared keys that make a window's value one of `parts`.
    keys: Vec<SourceKey>,
    /// Those of `parts` that may be no new value.
    picks: Vec<Pick>,
    /// What a constant within it is read for, as the `0` of `coalesce(qty, 0)` for `qty`: it is a
    /// value of that row beside `parts`, and of none by itself.
    stands: IndexMap<String, Expr>,
    /// As in [`Columns`].
    beside: bool,
    /// Whether it is a constant, and `parts` what its test reads.
    constant: bool,
    /// Whether it is None, as is what an operator makes of it.
    none: bool,
    /// Whether it is a field of an input as it stands, of which a 0 adds nothing.
    zero: bool,
}

/// What an aggregate or a window shows where it is, as `max(x)`, one of the values that `x` has in
/// the rows of its group or partition.
#[derive(Clone, Debug, PartialEq)]
struct Pick {
    /// Its name among the parts.
    name: String,
    /// One value of a conditional `x`.
    shown: Case,
    window: Option<Id<WindowExpr>>,
    /// Whether it is None in no row that counts: the row that it shows has what `shown` says of its
    /// rows.
    counts: bool,
}

impl Case {
    /// The value that is there where each of the two is.
    fn and(mut self, other: &Self) -> Self {
        self.parts.extend(other.parts.clone());
        self.stands.extend(other.stands.clone());
        self.tests.extend(&other.tests);
        self.kept.extend(&other.kept);
        self.filled.extend(&other.filled);
        self.required.extend(other.required.iter().cloned());
        self.empty.extend(&other.empty);
        self.keys.extend(&other.keys);
        self.picks.extend(other.picks.iter().cloned());
        self.beside |= other.beside;
        self.constant |= other.constant;
        self.none |= other.none;
        self.zero |= other.zero;
        self
    }

    /// Whether `other` shows the same stored values as this one.
    fn is_alike(&self, other: &Self) -> bool {
        fn names(of: &IndexMap<String, Expr>, other: &IndexMap<String, Expr>) -> bool {
            of.len() == other.len() && of.keys().all(|name| other.contains_key(name))
        }
        let kind = |case: &Self| (case.constant, case.none, case.beside);
        kind(self) == kind(other)
            && names(&self.parts, &other.parts)
            && names(&self.stands, &other.stands)
            && self.picks == other.picks
    }

    /// Whether `other` is read once where this is: it reads no less, of no more rows.
    fn covers(&self, other: &Self) -> bool {
        (self.constant, self.none) == (other.constant, other.none)
            && self.parts.is_empty() == other.parts.is_empty()
            && self.parts.len() <= other.parts.len()
            && self.tests.iter().all(|test| other.tests.contains(test))
            && self.empty.iter().all(|value| other.empty.contains(value))
            && self.parts.keys().all(|name| other.parts.contains_key(name))
            && (self.stands.keys())
                .all(|name| other.parts.contains_key(name) || other.stands.contains_key(name))
            && self.kept.iter().all(|test| other.kept.contains(test))
            && self.filled.iter().all(|value| other.filled.contains(value))
            && self.required.is_subset(&other.required)
            && other.keys.iter().all(|key| self.keys.contains(key))
            && (self.beside || !other.beside)
            && (!self.zero || other.zero)
            && other.picks.iter().all(|pick| self.picks.contains(pick))
    }

    /// The ways to read it, of which one that is once is enough: its constants as none of a row,
    /// and as values of the rows that they are read for; and each value of an aggregate that counts
    /// by itself, since two of them may show two rows.
    fn readings(&self) -> impl Iterator<Item = Self> {
        let mut alone = self.clone();
        alone
            .picks
            .retain(|pick| self.parts.contains_key(&pick.name));
        alone.stands.clear();
        let stands = !self.stands.keys().all(|name| self.parts.contains_key(name));
        let shown = |pick: &Pick| Self {
            parts: (alone.parts.iter())
                .filter(|(name, _)| **name == pick.name)
                .map(|(name, part)| (name.clone(), *part))
                .collect(),
            picks: vec![pick.clone()],
            kept: pick.shown.tests.clone(),
            filled: [&*alone.filled, &pick.shown.filled].concat(),
            required: alone
                .required
                .union(&pick.shown.required)
                .cloned()
                .collect(),
            ..alone.clone()
        };
        let counted = (alone.picks.iter()).filter(|pick| pick.counts && pick.window.is_none());
        let shown: Vec<Self> = counted.map(shown).collect();
        let only = !shown.is_empty() && alone.parts.len() == 1;
        [(!only).then_some(alone), stands.then(|| self.standing())]
            .into_iter()
            .flatten()
            .chain(shown)
    }

    /// A constant that is read for it.
    fn replaced(&self) -> Self {
        let mut stands = self.parts.clone();
        stands.extend(self.stands.clone());
        Self {
            stands,
            picks: self.picks.clone(),
            keys: self.keys.clone(),
            ..Self::default()
        }
    }

    /// The names of what it reads and of what its constants are read for.
    fn names(&self) -> impl Iterator<Item = &String> {
        let stands = self.stands.keys();
        (self.parts.keys()).chain(stands.filter(|name| !self.parts.contains_key(*name)))
    }

    /// With each constant as a value of the rows that it is read for.
    fn standing(&self) -> Self {
        let mut read = self.clone();
        read.parts.extend(mem::take(&mut read.stands));
        read.beside = true;
        read
    }
}

/// Whether a value is a constant in some rows, and of which kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Constant {
    /// A column with no value, even before an outer JOIN fills its side with None.
    Absent,
    Never,
    /// No non-null constant, but a branch has no value for a fallback to stand for.
    Partial,
    /// Only what is read for a value that is None, as the `0` of `coalesce(qty, 0)`.
    Default,
    Plain,
}

/// The fields that show a constant in some rows.
type Constants = HashMap<String, Constant>;

/// Which constants a row can have.
fn constant_of(cases: &[Case]) -> Constant {
    let constants = (cases.iter()).filter(|case| case.parts.is_empty() && !case.none);
    let shown = constants.map(|case| match case.stands.is_empty() {
        true => Constant::Plain,
        false => Constant::Default,
    });
    shown.max().unwrap_or(Constant::Never)
}

/// `cases`, with those together that show the same stored values.
fn alike(cases: &[Case]) -> Vec<Vec<Case>> {
    let mut found: Vec<Vec<Case>> = Vec::new();
    for case in cases {
        let known = (found.iter_mut()).find(|known| known.iter().any(|one| one.is_alike(case)));
        match known {
            Some(known) => known.push(case.clone()),
            None => found.push(vec![case.clone()]),
        }
    }
    found
}

/// `cases` and `more`, without what another one covers.
fn either(mut cases: Vec<Case>, more: Vec<Case>) -> Vec<Case> {
    for case in more {
        if !cases.iter().any(|known| known.covers(&case)) {
            cases.retain(|known| !case.covers(known));
            cases.push(case);
        }
    }
    cases
}

/// What each of `cases` reads alike, which proves no more than any of them.
fn common(cases: &[&Case]) -> Case {
    let Some((first, others)) = cases.split_first() else {
        return Case::default();
    };
    let picks = |case: &'_ Case, name: &String| -> Vec<Pick> {
        let own = case.picks.iter().filter(|pick| pick.name == *name);
        own.cloned().collect()
    };
    let is_part = |name: &String| others.iter().all(|case| case.parts.contains_key(name));
    let is_read = |name: &String| {
        others.iter().all(|case| {
            (case.parts.contains_key(name) || case.stands.contains_key(name))
                && picks(case, name) == picks(first, name)
        })
    };
    let read = (first.parts.iter().chain(&first.stands)).filter(|(name, _)| is_read(name));
    let read = read.map(|(name, value)| (name.clone(), *value));
    let (parts, stands) =
        read.partition(|(name, _)| first.parts.contains_key(name) && is_part(name));
    let each = |of: fn(&Case) -> &Vec<Expr>| -> Vec<Expr> {
        let own = of(first).iter().copied();
        own.filter(|value| others.iter().all(|case| of(case).contains(value)))
            .collect()
    };
    Case {
        parts,
        stands,
        tests: each(|case| &case.tests),
        filled: each(|case| &case.filled),
        required: first
            .required
            .iter()
            .filter(|row| others.iter().all(|case| case.required.contains(*row)))
            .cloned()
            .collect(),
        empty: each(|case| &case.empty),
        keys: cases.iter().flat_map(|case| case.keys.clone()).collect(),
        picks: (first
            .picks
            .iter()
            .filter(|pick| is_read(&pick.name))
            .cloned())
        .collect(),
        beside: cases.iter().any(|case| case.beside),
        ..Case::default()
    }
}

/// `cases` in `most` groups at the most, each as what its cases read alike; `None` where values that
/// are read have nothing alike.
fn grouped(cases: &[&Case], most: usize) -> Option<Vec<Case>> {
    if cases.len() <= most {
        return Some(cases.iter().map(|case| Case::clone(case)).collect());
    }
    let mut names: IndexMap<&String, BTreeSet<usize>> = IndexMap::new();
    for (place, case) in cases.iter().enumerate() {
        for name in case.names() {
            names.entry(name).or_default().insert(place);
        }
    }
    // Names of which no case reads two, as `a` and `b` of `a if test else b`.
    let mut choices: Vec<(IndexSet<&String>, BTreeSet<usize>)> = Vec::new();
    for (name, own) in names {
        let mut known = choices.iter_mut();
        match known.find(|(_, places)| places.is_disjoint(&own)) {
            Some((choice, places)) => {
                choice.insert(name);
                places.extend(own);
            }
            None => choices.push((IndexSet::from([name]), own)),
        }
    }
    // By one value of each input of a JOIN, which says what row of it is read. Without a JOIN each
    // value can be of another row.
    let input = |name: &'_ String| name.split_once('.').map(|(input, _)| input.to_owned());
    let constant = |case: &&Case| usize::from(case.parts.is_empty());
    let mut places: Vec<usize> = cases.iter().map(constant).collect();
    let mut groups = IndexMap::from([((0, None), HashSet::new()), ((1, None), HashSet::new())]);
    for (choice, _) in &choices {
        let mut found = IndexMap::new();
        let mut split = Vec::new();
        for (case, place) in cases.iter().zip(&places) {
            let (_, known) = groups.get_index(*place)?;
            let is_open = |name: &&String| input(name).is_none_or(|input| !known.contains(&input));
            let read = (choice.iter().any(is_open))
                .then(|| case.names().find(|name| choice.contains(name)))
                .flatten();
            let group = found.entry((*place, read));
            split.push(group.index());
            group.or_insert_with(|| known.iter().cloned().chain(read.and_then(input)).collect());
        }
        if found.len() <= most {
            (groups, places) = (found, split);
        }
    }
    let mut alike: IndexMap<usize, Vec<&Case>> = IndexMap::new();
    for (case, place) in cases.iter().zip(places) {
        alike.entry(place).or_default().push(case);
    }
    let alike = alike.values().map(|group| {
        let read = common(group);
        if !read.parts.is_empty() || group.iter().all(|case| case.parts.is_empty()) {
            return Some(read);
        }
        Some(read.standing()).filter(|read| !read.parts.is_empty())
    });
    alike.collect()
}

/// Each of `left` with each of `right`, which one value reads together: None where one is None.
/// Where these are more than `most`, each of one side with what all of the other read: less proves
/// no more. But a constant reads nothing: it stands with each of the other side. Where that loses a
/// value, as the `a` and `b` of `a if test else b`, each group of the one with each of the other.
fn together(mut left: Vec<Case>, mut right: Vec<Case>, most: usize) -> Vec<Case> {
    let count = left.len() + right.len();
    left.retain(|case| !case.none);
    right.retain(|case| !case.none);
    let none = (left.len() + right.len() < count).then(|| Case {
        none: true,
        ..Case::default()
    });
    let plain = |cases: &[Case]| {
        matches!(cases, [case] if case.parts.is_empty() && case.tests.is_empty()
            && case.filled.is_empty() && case.required.is_empty()
            && case.empty.is_empty() && case.stands.is_empty())
    };
    let pairs = |left: &[Case], right: &[Case]| {
        let each = left
            .iter()
            .flat_map(|one| right.iter().map(|more| one.clone().and(more)));
        either(Vec::new(), each.collect())
    };
    let mut cases = if plain(&left) {
        right
    } else if plain(&right) {
        left
    } else if left.len().saturating_mul(right.len()) <= most {
        pairs(&left, &right)
    } else {
        let (one, more) = (constant_of(&left), constant_of(&right));
        let (side, other) = if one == Constant::Never || more != Constant::Never {
            (left, right)
        } else {
            (right, left)
        };
        let (constants, read): (Vec<_>, Vec<_>) =
            (side.into_iter()).partition(|case| case.parts.is_empty());
        let all: Vec<&Case> = other.iter().collect();
        let constants: Vec<&Case> = constants.iter().collect();
        let (beside, constant) = (common(&all), common(&constants));
        // Whether one of `cases` reads no more than all of them.
        let is_least = |cases: &[&Case], all: &Case| {
            let least = cases.iter().map(|case| case.names().count()).min();
            least.is_none_or(|least| least == all.names().count())
        };
        let mut groups = None;
        let count = read.len() + constants.len();
        if count.max(all.len()) <= 4 * GROUPS
            && !(is_least(&all, &beside) && is_least(&constants, &constant))
        {
            let side: Vec<&Case> = read.iter().chain(constants.iter().copied()).collect();
            let few = count.min(all.len()).min(GROUPS / 4);
            let of = |own: usize| match own <= few {
                true => few,
                false => GROUPS.min(4 * GROUPS / few),
            };
            groups = grouped(&side, of(count)).zip(grouped(&all, of(all.len())));
        }
        if let Some((side, other)) = groups {
            pairs(&side, &other)
        } else {
            let read = read.into_iter().map(|case| case.and(&beside)).collect();
            if constants.is_empty() {
                read
            } else {
                let more = other.iter().map(|case| constant.clone().and(case));
                either(read, more.collect())
            }
        }
    };
    cases.extend(none);
    cases
}

/// What the values of a relation read of its rows.
struct Families<'r, 'a> {
    relation: &'r OrderedRelation<'a>,
    /// The fields that show a constant in some rows.
    constants: &'r Constants,
    /// By each value, and whether a row counts only where it is not None: what a row can read
    /// together there.
    known: HashMap<(Expr, bool), Vec<Case>>,
    /// By each value, what is not None where it is not.
    present: HashMap<Expr, Vec<String>>,
    required: HashMap<(Expr, bool), Vec<String>>,
    /// The first expression of each value.
    first: HashMap<String, Expr>,
    /// What each value can be, for [`is_never_none`], and what it is without each field.
    sure: Possible,
    without: HashMap<String, Possible>,
    /// Each missing JOIN input makes all of its fields None throughout a chain of lets.
    without_row: HashMap<String, Possible>,
    /// Possibilities for a fallback, with a missing set branch taken as None.
    alternatives: Possible,
}

impl<'r, 'a> Families<'r, 'a> {
    fn new(relation: &'r OrderedRelation<'a>, constants: &'r Constants) -> Self {
        Self {
            relation,
            constants,
            known: HashMap::new(),
            present: HashMap::new(),
            required: HashMap::new(),
            first: HashMap::new(),
            sure: HashMap::new(),
            without: HashMap::new(),
            without_row: HashMap::new(),
            alternatives: HashMap::new(),
        }
    }

    /// `cases` that a row can have, where [`ALIKE`] at most show the same stored values: more of them
    /// are one, of which is known what is true of each. There is no bound on the ways by which a
    /// chain of choices comes to one value.
    fn bounded(&mut self, cases: Vec<Case>) -> Vec<Case> {
        let mut bounded: Vec<Case> = Vec::new();
        for mut case in cases {
            let alike = bounded.iter().filter(|known| known.is_alike(&case));
            if alike.count() < ALIKE {
                bounded.push(case);
                continue;
            }
            // In the place of the first of them.
            let place = bounded.iter().position(|known| known.is_alike(&case));
            let (alike, others) = (bounded.into_iter()).partition(|known| known.is_alike(&case));
            case = self.merged(alike, case);
            bounded = others;
            bounded.insert(place.unwrap_or_default(), case);
        }
        bounded
    }

    /// `case` with what is true in the rows of `alike` too.
    fn merged(&mut self, alike: Vec<Case>, mut case: Case) -> Case {
        for other in alike {
            self.weaken(&mut case, &other);
        }
        case
    }

    /// Leaves to `case` what is true in the rows of `other` too.
    fn weaken(&mut self, case: &mut Case, other: &Case) {
        let relation = self.relation;
        case.zero &= other.zero;
        // Different tests can require the same field, as in two branches testing a line's qty.
        let present = (case.filled != other.filled || case.tests != other.tests)
            .then(|| [&*case, other].map(|case| self.present(case)));
        // Preserve the input they all require even where the fields differ. Constants can
        // merge before column has added the fields read by their tests to parts.
        if relation.joined && (present.is_some() || case.required != other.required) {
            let own = self.required(case);
            let more = self.required(other);
            case.required = own.intersection(&more).cloned().collect();
        }
        let both = |own: &mut Vec<Expr>, others: &[Expr], split: &dyn Fn(Expr) -> Vec<Expr>| {
            if *own != others {
                let names: HashSet<String> = (others.iter().flat_map(|value| split(*value)))
                    .map(|value| relation.atom(value, false))
                    .collect();
                *own = (own.iter().flat_map(|value| split(*value)))
                    .filter(|value| names.contains(&relation.atom(*value, false)))
                    .collect();
            }
        };
        both(&mut case.tests, &other.tests, &|test| relation.tests(test));
        both(&mut case.kept, &other.kept, &|test| relation.tests(test));
        both(&mut case.empty, &other.empty, &|value| vec![value]);
        if let Some([own, more]) = present {
            let known = |value: &Expr, names: &HashSet<String>| {
                names.contains(&relation.atom(*value, false))
            };
            let mut filled: IndexSet<Expr> = (case.filled.iter())
                .filter(|value| known(value, &more))
                .chain(other.filled.iter().filter(|value| known(value, &own)))
                .copied()
                .collect();
            let parts = case.parts.values();
            filled.extend(parts.filter(|part| known(part, &own) && known(part, &more)));
            case.filled = filled.into_iter().collect();
        }
        let keys = other.keys.iter().filter(|key| !case.keys.contains(key));
        let keys: Vec<SourceKey> = keys.copied().collect();
        case.keys.extend(keys);
    }

    /// The JOIN inputs whose absence makes a test fail or a needed value None.
    fn required(&mut self, case: &Case) -> BTreeSet<String> {
        let relation = self.relation;
        let mut required = case.required.clone();
        let tests = case.tests.iter().map(|test| (*test, true));
        let filled = case.filled.iter().map(|value| (*value, false));
        for (value, test) in tests.chain(filled) {
            let rows = self.required.entry((value, test)).or_insert_with(|| {
                let inputs: BTreeSet<_> = fields_of(relation, value, true)
                    .iter()
                    .filter_map(|field| field.split_once('.').map(|(input, _)| row_of(input)))
                    .collect();
                inputs
                    .into_iter()
                    .filter(|row| {
                        let absent = |name: &str| {
                            if name.starts_with(row) {
                                _only_null()
                            } else {
                                _unknown()
                            }
                        };
                        let known = self.without_row.entry(row.clone()).or_default();
                        let values = possible(relation, value, true, &absent, known);
                        always_null(&values) || test && never_true(&values)
                    })
                    .collect()
            });
            required.extend(rows.iter().cloned());
        }
        required
    }

    /// A true test, like a value that is filled, cannot be None.
    fn present(&mut self, case: &Case) -> HashSet<String> {
        let relation = self.relation;
        let of = |value: &Expr| {
            let known = self.present.entry(*value).or_insert_with(|| {
                let needed = relation.needed(*value, &mut self.without).into_iter();
                needed.chain([relation.atom(*value, false)]).collect()
            });
            known.clone()
        };
        case.filled.iter().chain(&case.tests).flat_map(of).collect()
    }

    /// The values of `of`, with a constant as one that reads nothing. Where every value that is read
    /// is `constant`, as in `high = 1 if test else 0`, the tests say what row has it, and one in a
    /// field that they read is of the row of that field.
    fn column(&mut self, value: Expr, of: Taken, constant: bool) -> Vec<Case> {
        let Taken {
            mut cases,
            mut constants,
        } = of;
        if constants.iter().all(|case| !case.stands.is_empty()) {
            cases = either(cases, constants);
        } else if constant || constants.len() == 1 {
            cases.append(&mut constants);
        } else {
            cases.push(Case::default());
        }
        if constant {
            let constants = Constants::new();
            let mut families = Families::new(self.relation, &constants);
            for test in self.tests(value) {
                let read = families.family(test, false);
                cases = together(cases, read, CASES);
            }
            for case in &mut cases {
                case.constant = !case.parts.is_empty();
            }
        }
        cases
    }

    /// The same of what an aggregate or a window reads.
    fn shown(&mut self, value: Expr) -> Vec<Case> {
        let of = self.taken(value, true, false, false);
        let constant = of.cases.is_empty();
        self.column(value, of, constant)
    }

    /// The places of the inputs of `select` that each value of `value` reads, with the branch of it
    /// that has it, where one reads fewer than its branch does, as `lower(a.x if test else b.y)`
    /// and a field that is a constant in some rows do. The proof of the JOINs themselves takes a
    /// branch for one value of all that it reads.
    fn less<R>(
        &mut self,
        select: &Select<R>,
        value: Expr,
    ) -> Option<Vec<(Expr, Option<BTreeSet<usize>>)>> {
        let relation = self.relation;
        let inputs =
            |fields| parts(select, &fields).map(|parts| parts.into_keys().collect::<BTreeSet<_>>());
        let bound = |value| Some(relation.resolve(value, false)).filter(|bound| *bound != value);
        let branches = branch_values(relation.ast, value, bound).unwrap_or_else(|| vec![value]);
        let (mut reads, mut less) = (Vec::new(), false);
        for branch in branches {
            let all = inputs(fields_of(relation, branch, true).into_iter().collect());
            for case in self.taken(branch, true, false, false).cases {
                let read = case.parts.values().chain(case.stands.values());
                let read = read.flat_map(|part| fields_of(relation, *part, true));
                let read = (branch, inputs(read.collect()));
                less |= read.1 != all;
                if !reads.contains(&read) {
                    reads.push(read);
                }
            }
        }
        less.then_some(reads)
    }

    /// The values of which `node`, a conditional, a `coalesce` or a `nullif`, shows one in a row:
    /// each with a test that is true there, and what is None there and what is not.
    fn choices(&mut self, node: Expr) -> Vec<(Expr, Case)> {
        let relation = self.relation;
        let ast = relation.ast;
        match node {
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                let mut other = Case::default();
                if let Expr::IsNullExpr(test) = self.relation.resolve(node.condition, false) {
                    let test = ast.get(test);
                    let said = if test.negated {
                        &mut other.empty
                    } else {
                        &mut other.filled
                    };
                    said.push(test.value);
                }
                let tests = vec![node.condition];
                let own = Case {
                    tests,
                    ..Case::default()
                };
                vec![(node.when_true, own), (node.when_false, other)]
            }
            Expr::CallExpr(id) if _callee_name(ast, id) == "coalesce" => {
                let filled = |value: &Expr| is_never_none(relation, *value, &mut self.sure);
                // It shows none behind the first that is never None.
                let values = &ast.get(id).arguments;
                let last = values.len().saturating_sub(1);
                let last = (values.iter().take(last)).position(filled).unwrap_or(last);
                (values.iter().take(last + 1).enumerate())
                    .map(|(place, value)| {
                        let own = Case {
                            filled: (place < last).then_some(*value).into_iter().collect(),
                            empty: values.iter().take(place.min(REPLACED)).copied().collect(),
                            ..Case::default()
                        };
                        (*value, own)
                    })
                    .collect()
            }
            // `nullif(x, y)` is `x` where the test `x == y` does not hold.
            Expr::CallExpr(id) if _callee_name(ast, id) == "nullif" => {
                let value = ast.get(id).arguments.first();
                value.map(|x| (*x, Case::default())).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// Could a whole branch have no value to replace? A written condition may rule out a
    /// stand-in, but never removes the other branch from the proof: literals can be rebound.
    fn missing(&mut self, value: Expr) -> bool {
        let relation = self.relation;
        let ast = relation.ast;
        let atom = |node| relation.atom(node, false);
        let describe = |node: &Expr| {
            let node = relation.resolve(*node, false);
            if let Some(field) = relation.direct_field(node) {
                let values = match self.constants.get(&field) {
                    Some(Constant::Absent | Constant::Partial) => _only_null(),
                    _ if relation.is_always(&field) => Values::from([Atom::Value]),
                    _ => _unknown(),
                };
                return Ok(Shape::Leaf(values, None));
            }
            let shape = _syntax(ast, node, &mut |_| Ok((_unknown(), None)))?;
            if let Shape::Operation(_, token, args) = &shape
                && matches!(token.as_str(), "nullif" | "!=" | "<" | ">")
                && matches!(args.as_slice(), [x, y] if atom(*x) == atom(*y))
            {
                if token == "nullif" {
                    return Ok(Shape::Literal(Literal::None));
                }
                return Ok(Shape::Leaf(
                    Values::from([Atom::Bool(false), Atom::Null]),
                    None,
                ));
            }
            Ok(shape)
        };
        let mut guarded = |node: &Expr| {
            // A test and its value read the same row. Try the tested expression both
            // missing and present: qty + 1 if qty is None else None has no value.
            if let Expr::ConditionalExpr(id) = relation.resolve(*node, false) {
                let mut pending = vec![ast.get(id).condition];
                let mut seen = HashSet::new();
                while let Some(test) = pending.pop() {
                    let test = relation.resolve(test, false);
                    if !seen.insert(test) {
                        continue;
                    }
                    let Expr::IsNullExpr(test) = test else {
                        pending.extend(child_expressions(ast, test));
                        continue;
                    };
                    let name = atom(ast.get(test).value);
                    let empty = |state: Atom| {
                        let mut given = |value: &Expr| {
                            if atom(*value) == name {
                                Ok(Shape::Leaf(Values::from([state.clone()]), None))
                            } else {
                                describe(value)
                            }
                        };
                        expression_values(node, &mut given, &mut HashMap::new())
                            .is_ok_and(|values| always_null(&values))
                    };
                    if empty(Atom::Value) && empty(Atom::Null) {
                        return Ok(Shape::Literal(Literal::None));
                    }
                }
            }
            describe(node)
        };
        expression_values(&value, &mut guarded, &mut self.alternatives)
            .is_ok_and(|values| always_null(&values))
    }

    /// What a constant is read for that is each of `choices` of `node`: in a `coalesce` for the
    /// values before it, by what these read together in a row, unless one is a None of the program.
    fn replaced(&mut self, node: Expr, choices: &[(Expr, Case)]) -> Vec<Vec<Case>> {
        let mut before = Vec::new();
        let mut replaces = matches!(node, Expr::CallExpr(_));
        let of = |(value, _): &(Expr, Case)| {
            let replaced = before.clone();
            let mut read = if replaces {
                self.family(*value, false)
            } else {
                Vec::new()
            };
            replaces = replaces && !read.iter().any(|case| case.none) && !self.missing(*value);
            read.retain(|case| !case.parts.is_empty());
            before = match (replaces, before.is_empty()) {
                (false, _) => Vec::new(),
                (true, true) => read,
                (true, false) if read.is_empty() => mem::take(&mut before),
                (true, false) => together(mem::take(&mut before), read, CASES),
            };
            replaced
        };
        choices.iter().map(of).collect()
    }

    /// The test of each conditional and `nullif` within `value`.
    fn tests(&self, value: Expr) -> Vec<Expr> {
        let ast = self.relation.ast;
        let (mut tests, mut seen) = (Vec::new(), HashSet::new());
        let mut pending = vec![value];
        while let Some(node) = pending.pop() {
            let node = self.relation.resolve(node, false);
            if !seen.insert(node) {
                continue;
            }
            match node {
                Expr::ConditionalExpr(id) => {
                    let node = ast.get(id);
                    tests.push(node.condition);
                    pending.extend([node.when_false, node.when_true, node.condition]);
                }
                Expr::CallExpr(id) if _callee_name(ast, id) == "nullif" => {
                    tests.extend(ast.get(id).arguments.get(1));
                    pending.extend(child_expressions(ast, node));
                }
                _ => pending.extend(child_expressions(ast, node)),
            }
        }
        tests
    }

    /// Of `value`; where `filled`, a row counts only where it is not None. `sum` and `zero` as in
    /// [`Value`].
    fn taken(&mut self, value: Expr, filled: bool, sum: bool, zero: bool) -> Taken {
        let relation = self.relation;
        let ast = relation.ast;
        let mut taken = Taken::default();
        let nothing = |value: Expr| {
            relation.is_none(value)
                || matches!(relation.resolve(value, false), Expr::LiteralExpr(id)
                    if sum || zero && is_zero(&ast.get(id).value))
        };
        let mut pending = vec![(value, Case::default(), filled)];
        while let Some((value, mut case, filled)) = pending.pop() {
            let value = relation.resolve(value, false);
            let node = value;
            let split = pending.len() + taken.cases.len() + taken.constants.len() < BRANCHES;
            let choices = if split {
                self.choices(value)
            } else {
                Vec::new()
            };
            if !choices.is_empty() {
                // Where it has a value, that is one of `x if test else None`.
                if filled && !sum && choices.iter().any(|(value, _)| relation.is_none(*value)) {
                    case.filled.push(value);
                }
                let replaced = self.replaced(node, &choices);
                for ((value, own), replaced) in choices.into_iter().zip(replaced).rev() {
                    let filled = filled || own.filled.contains(&value);
                    // `Columns::filled` has no column that is never None, which a 0 can be of.
                    if (filled || zero) && nothing(value) {
                        continue;
                    }
                    let case = case.clone().and(&own);
                    let read = |case: &Case| case.parts.is_empty() && !case.none;
                    if !replaced.is_empty() && self.family(value, false).iter().all(read) {
                        let of = replaced
                            .iter()
                            .map(|read| (value, case.clone().and(&read.replaced()), filled));
                        pending.extend(of);
                    } else {
                        pending.push((value, case, filled));
                    }
                }
                continue;
            }
            match value {
                Expr::GeneratorExpr(id) if filled && ast.get(id).source_read.is_none() => {
                    case.tests.extend(ast.get(id).condition);
                    pending.push((ast.get(id).body, case, filled));
                }
                _ => {
                    if filled {
                        case.filled.push(value);
                    }
                    let family = self.family(value, filled);
                    let needed = if filled && family.iter().any(|more| !more.picks.is_empty()) {
                        self.needed(value)
                    } else {
                        HashSet::new()
                    };
                    for more in family.iter().filter(|more| !more.none) {
                        let mut case = case.clone().and(more);
                        for pick in &mut case.picks {
                            pick.counts |= needed.contains(&pick.name);
                        }
                        if case.parts.is_empty() {
                            taken.constants.push(case);
                        } else {
                            case.zero = zero && relation.direct_field(value).is_some();
                            taken.cases.push(case);
                        }
                    }
                }
            }
        }
        for cases in [&mut taken.cases, &mut taken.constants] {
            *cases = self.bounded(mem::take(cases));
        }
        taken
    }

    /// The names of the values that are None in no row where `value` is not; `any(x)` is no `x`
    /// where that is None.
    fn needed(&self, value: Expr) -> HashSet<String> {
        let relation = self.relation;
        let ast = relation.ast;
        let (mut names, mut seen) = (HashSet::new(), HashSet::new());
        let mut pending = vec![value];
        while let Some(node) = pending.pop() {
            let node = relation.resolve(node, false);
            if !seen.insert(node) {
                continue;
            }
            if is_strict(ast, node) {
                pending.extend(child_expressions(ast, node));
            } else if matches!(node, Expr::WindowExpr(_))
                || semantic_aggregate_call_name(ast, node)
                    .is_some_and(|name| !GROUP_TEST_AGGREGATE_NAMES.contains(&name.as_str()))
            {
                names.insert(relation.atom(node, false));
            }
        }
        names
    }

    /// The operands of `node`, and in the place of one that is an operator too, its own: a long sum
    /// is one value of all that it adds.
    fn operands(&self, node: Expr) -> Vec<Expr> {
        let relation = self.relation;
        let is_operator = |node: Expr| {
            matches!(node, Expr::BinaryExpr(_))
                && is_strict(relation.ast, node)
                && !relation.reads.contains_key(&node)
        };
        let mut found = Vec::new();
        let mut pending = child_expressions(relation.ast, node);
        pending.reverse();
        while let Some(operand) = pending.pop() {
            if is_operator(node) && is_operator(operand) {
                pending.extend(child_expressions(relation.ast, operand).into_iter().rev());
            } else {
                found.push(operand);
            }
        }
        found
    }

    /// What `value` reads together in a row, by the value that each conditional within it has there.
    /// Where `filled`, a row counts only where it is not None, and no operand of an operator is None
    /// there either.
    fn family(&mut self, value: Expr, filled: bool) -> Vec<Case> {
        let relation = self.relation;
        let value = relation.resolve(value, false);
        let mut pending = vec![((value, filled), false)];
        while let Some((at, entered)) = pending.pop() {
            let (node, filled) = at;
            if !entered && self.known.contains_key(&at) {
                continue;
            }
            let choices = self.choices(node);
            let read = match node {
                _ if relation.direct_field(node).is_some() => None,
                Expr::LiteralExpr(id)
                    if matches!(relation.ast.get(id).value, LiteralValue::None) =>
                {
                    let none = Case {
                        none: true,
                        ..Case::default()
                    };
                    self.known.insert(at, vec![none]);
                    continue;
                }
                Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => Some(Vec::new()),
                Expr::DottedNameExpr(_) if relation.is_enum_member(node) => Some(Vec::new()),
                _ if !choices.is_empty() => Some(choices.iter().map(|(value, _)| *value).collect()),
                _ => match relation.reads.get(&node) {
                    // A value that depends on no field of the row.
                    Some(fields) if fields.is_empty() => Some(Vec::new()),
                    Some(_) => None,
                    None if super::is_opaque(node)
                        || matches!(node, Expr::CapturedFieldExpr(_))
                        || semantic_aggregate_call_name(relation.ast, node).is_some() =>
                    {
                        None
                    }
                    None => Some(self.operands(node)),
                },
            };
            let own = || Case {
                parts: IndexMap::from([(relation.atom(node, false), node)]),
                ..Case::default()
            };
            let Some(read) = read else {
                let mut family = self.picked(node, &own()).unwrap_or_else(|| vec![own()]);
                let field = relation.direct_field(node);
                match field.and_then(|field| self.constants.get(&field)) {
                    // As for a written None, a fallback cannot stand for a row of this field.
                    Some(Constant::Absent) => {
                        family = vec![Case {
                            none: true,
                            ..Case::default()
                        }];
                    }
                    Some(Constant::Plain) => family.push(Case::default()),
                    Some(Constant::Default) => family.push(own().replaced()),
                    Some(Constant::Never | Constant::Partial) | None => {}
                }
                self.known.insert(at, family);
                continue;
            };
            let filled = filled && (!choices.is_empty() || is_strict(relation.ast, node));
            let shown = |place: usize, value: Expr| {
                filled || (choices.get(place)).is_some_and(|(_, own)| own.filled.contains(&value))
            };
            let read: Vec<(Expr, bool)> = (read.into_iter().enumerate())
                .map(|(place, value)| (relation.resolve(value, false), shown(place, value)))
                .collect();
            if !entered {
                // What reads itself, which is an error, has a value of its own.
                self.known.insert(at, vec![own()]);
                pending.push((at, true));
                pending.extend(read.into_iter().map(|operand| (operand, false)));
                continue;
            }
            let mut read: Vec<Vec<Case>> = (read.iter())
                .filter_map(|operand| self.known.get(operand).cloned())
                .collect();
            let mut family = if choices.is_empty() {
                if !is_strict(relation.ast, node) {
                    // What has a value of its own there.
                    for case in read.iter_mut().flatten() {
                        case.none = false;
                    }
                }
                let read = read.into_iter();
                read.fold(vec![Case::default()], |all, one| together(all, one, CASES))
            } else {
                // A constant reads nothing, whatever is true where it is shown.
                let replaced = self.replaced(node, &choices);
                let shown = read.into_iter().zip(&choices).zip(replaced);
                let shown = shown.map(|((cases, (value, own)), replaced)| {
                    let mut own = own.clone();
                    if filled && !own.filled.contains(value) {
                        own.filled.push(*value);
                    }
                    let filled = own.filled.contains(value);
                    let mut shown = Vec::new();
                    for case in cases {
                        if !case.parts.is_empty() {
                            shown.push(case.and(&own));
                        } else if case.none {
                            shown.extend((!filled).then_some(case));
                        } else {
                            let case = Case {
                                stands: case.stands,
                                picks: case.picks,
                                ..Case::default()
                            };
                            if replaced.is_empty() {
                                shown.push(case);
                            } else {
                                let of = replaced.iter().map(|read| read.replaced());
                                shown.extend(of.map(|read| case.clone().and(&read)));
                            }
                        }
                    }
                    shown
                });
                either(Vec::new(), self.bounded(shown.flatten().collect()))
            };
            // A value that is read again, as `coalesce(x, 0) + coalesce(x, 0)`, makes no more cases.
            for case in &mut family {
                for said in [&mut case.tests, &mut case.filled, &mut case.empty] {
                    let own: IndexSet<Expr> = (said.iter())
                        .map(|value| {
                            let name = relation.atom(*value, false);
                            *self.first.entry(name).or_insert(*value)
                        })
                        .collect();
                    *said = own.into_iter().collect();
                }
            }
            self.known.insert(at, family);
        }
        self.known
            .get(&(value, filled))
            .cloned()
            .unwrap_or_default()
    }

    /// What `node` shows, which is `own`, by each value that its argument has, where it shows one of
    /// them.
    fn picked(&mut self, node: Expr, own: &Case) -> Option<Vec<Case>> {
        let (value, window) = pick_of(self.relation.ast, node)?;
        let shown = self.shown(value).into_iter().map(|shown| {
            if shown.parts.is_empty() {
                return match shown.stands.is_empty() {
                    true => Case::default(),
                    false => own.replaced(),
                };
            }
            Case {
                picks: vec![Pick {
                    name: own.parts.keys().next().cloned().unwrap_or_default(),
                    shown,
                    window,
                    counts: false,
                }],
                ..own.clone()
            }
        });
        Some(either(Vec::new(), shown.collect()))
    }
}

/// Whether what `ask` reads stands in the rows after GROUP BY and the windows.
fn after_groups(ask: &Ask) -> bool {
    match ask {
        Ask::List(_) => false,
        Ask::Value(value) => value.groups,
        _ => true,
    }
}

/// What some values read together.
#[derive(Default)]
struct Read {
    fields: IndexSet<String>,
    /// The windows that show one value on each row of a partition.
    windows: Vec<Id<WindowExpr>>,
    /// Those that take a value of another row, each row's once.
    moved: Vec<Id<WindowExpr>>,
    /// Whether one is a new value of the row that it stands in: an aggregate of its group, or a
    /// window that has its own value there.
    own: bool,
    /// Whether what one reads is not known.
    opaque: bool,
    /// The captured fields.
    captured: BTreeSet<String>,
}

impl Read {
    fn of(relation: &OrderedRelation<'_>, case: &Case, groups: bool) -> Self {
        let mut read = Self::default();
        read.take(relation, case.parts.values().copied().collect(), groups);
        read
    }

    /// Whether it is fields and constants.
    fn is_plain(&self) -> bool {
        let others = self.own || self.opaque || !self.captured.is_empty();
        !others && self.windows.is_empty() && self.moved.is_empty()
    }

    fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.is_plain()
    }

    /// Whether it is a captured field and nothing of its own row.
    fn is_captured(&self) -> bool {
        let others = self.own || self.opaque || !self.fields.is_empty();
        !self.captured.is_empty() && !others && self.windows.is_empty() && self.moved.is_empty()
    }

    /// Where `groups`, the values `pending` stand in the rows after GROUP BY and the windows.
    fn take(&mut self, relation: &OrderedRelation<'_>, mut pending: Vec<Expr>, groups: bool) {
        let ast = relation.ast;
        let mut seen = HashSet::new();
        while let Some(node) = pending.pop() {
            let node = relation.resolve(node, false);
            if !seen.insert(node) {
                continue;
            }
            if let Some(field) = relation.direct_field(node) {
                // What a path of a model gives beside a row is one value of that row: no row of its
                // own that the aggregate adds.
                if !is_hidden_query(&field) {
                    self.fields.insert(field);
                }
                continue;
            }
            if groups && semantic_aggregate_call_name(ast, node).is_some() {
                // A flag says which set the row is of, and is no value of its groups.
                self.own |= !is_flag(ast, node);
                continue;
            }
            match node {
                Expr::WindowExpr(window) if is_total(relation, window) => self.windows.push(window),
                Expr::WindowExpr(window)
                    if ["lag", "lead"].contains(&ast.get(window).identity.name.as_str()) =>
                {
                    self.moved.push(window);
                }
                Expr::WindowExpr(_) => self.own = true,
                Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => {}
                Expr::CapturedFieldExpr(read) => {
                    self.captured.insert(captured_name(ast, read));
                }
                Expr::DottedNameExpr(_) if relation.is_enum_member(node) => {}
                // A window of `qualify` reads the outputs too.
                Expr::NameExpr(_) if relation.resolve(node, true) != node => {
                    pending.push(relation.resolve(node, true));
                }
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => self.opaque = true,
                _ if relation.reads.contains_key(&node) => {
                    for (input, field) in &relation.reads[&node] {
                        self.fields.insert(if relation.joined {
                            format!("{input}.{field}")
                        } else {
                            field.clone()
                        });
                    }
                }
                Expr::GeneratorExpr(_) => pending.extend(child_expressions(ast, node)),
                _ if super::is_opaque(node) => self.opaque = true,
                _ => pending.extend(child_expressions(ast, node)),
            }
        }
    }
}

/// The argument of an aggregate or a window that shows one of its values, and the window.
fn pick_of(ast: &Ast, node: Expr) -> Option<(Expr, Option<Id<WindowExpr>>)> {
    let (one, call, window) = match node {
        Expr::CallExpr(call) => (picks(&semantic_aggregate_call_name(ast, node)?), call, None),
        Expr::WindowExpr(window) => {
            let name = ast.get(window).identity.name.as_str();
            let one = PICKS.contains(&name) || picks(name);
            (one, ast.get(window).call, Some(window))
        }
        _ => return None,
    };
    Some((*ast.get(call).arguments.first().filter(|_| one)?, window))
}

/// Whether an operator, a conversion or a function is None where an operand is.
pub(super) fn is_strict(ast: &Ast, node: Expr) -> bool {
    match node {
        Expr::UnaryExpr(_) | Expr::CastExpr(_) => true,
        Expr::CallExpr(id) => _null_propagating_call(&_callee_name(ast, id)),
        Expr::BinaryExpr(id) => !["and", "or"].contains(&ast.get(id).operator.as_str()),
        _ => false,
    }
}

/// Whether a number that is written is 0. A saved query binds no other one to such a 0
/// (`_other_zero` of its binding check).
fn is_zero(value: &LiteralValue) -> bool {
    match value {
        LiteralValue::Int(number) => IntConst::from_pyint(number).decimal() == "0",
        LiteralValue::Decimal(number) => number.is_zero(),
        LiteralValue::Float(number) => *number == 0.0,
        _ => false,
    }
}

/// Whether an aggregate shows one of the values of its group: the least of values that the keys of
/// the group fix is that value, no new one.
fn picks(name: &str) -> bool {
    [MIN_AGGREGATE_NAME, MAX_AGGREGATE_NAME].contains(&name)
        || GROUP_TEST_AGGREGATE_NAMES.contains(&name)
        || ORDERED_VALUE_AGGREGATE_NAMES.contains(&name)
}

/// Whether an output is a new value of its group; a flag is one value for all groups of a set.
fn is_new(ast: &Ast, output: Expr) -> bool {
    !is_flag(ast, output)
        && semantic_aggregate_call_name(ast, output).is_some_and(|name| !picks(&name))
}

/// Whether many rows can show one value of a window.
fn shows_one(ast: &Ast, window: Id<WindowExpr>) -> bool {
    let name = ast.get(window).identity.name.as_str();
    TOTALS.contains(&name) || PICKS.contains(&name)
}

/// Whether the rows of a partition show one value of a window, or several do.
fn is_total(relation: &OrderedRelation<'_>, window: Id<WindowExpr>) -> bool {
    let ast = relation.ast;
    if !TOTALS.contains(&ast.get(window).identity.name.as_str()) {
        return shows_one(ast, window);
    }
    let whole = match relation.frame(window) {
        Some((_, [Bound::UnboundedPreceding, Bound::UnboundedFollowing])) => true,
        // Without an order all rows of the partition are peers.
        frame => {
            relation.specification(window).1.is_empty()
                && frame.is_none_or(|(unit, _)| unit != WindowFrameUnit::Rows)
        }
    };
    whole
        && (relation.authored_frame(window))
            .is_none_or(|frame| matches!(frame.exclusion, Exclusion::Omitted | Exclusion::NoOthers))
}

/// Whether each row of a partition shows the same value of a window that [`shows_one`].
pub(super) fn is_one_value(relation: &OrderedRelation<'_>, window: Id<WindowExpr>) -> bool {
    let name = relation.ast.get(window).identity.name.as_str();
    TOTALS.contains(&name)
        || name == "first_value"
            && (relation.frame(window))
                .is_none_or(|(_, [start, _])| start == Bound::UnboundedPreceding)
}

/// Whether that value is a new one, and none that a row of the partition has.
pub(super) fn is_new_value(relation: &OrderedRelation<'_>, window: Id<WindowExpr>) -> bool {
    let name = relation.ast.get(window).identity.name.as_str();
    TOTALS.contains(&name) && !picks(name)
}

/// The fields that `expression` reads.
pub(super) fn fields_of(
    relation: &OrderedRelation<'_>,
    expression: Expr,
    lets: bool,
) -> Vec<String> {
    let mut fields = IndexSet::new();
    let mut seen = HashSet::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        let node = if lets {
            relation.resolve(node, false)
        } else {
            node
        };
        if !seen.insert(node) {
            continue;
        }
        match relation.direct_field(node) {
            Some(field) => {
                fields.insert(field);
            }
            None => pending.extend(child_expressions(relation.ast, node)),
        }
    }
    fields.into_iter().collect()
}

/// What each value can be, as [`possible`] says for one `field`.
pub(super) type Possible = HashMap<Expr, crate::semantic::join_rows::Answer>;

/// What `expression` can be where `field` says what each field can. A condition of a JOIN reads
/// no `lets`. A number or a `Bool` that is written is one of any value: a saved query may bind
/// another one. `known` keeps the answer of each value for the next question with the same `lets`
/// and `field`: a chain of `let`s asks for each of its values.
pub(super) fn possible(
    relation: &OrderedRelation<'_>,
    expression: Expr,
    lets: bool,
    field: &dyn Fn(&str) -> Values,
    known: &mut Possible,
) -> Values {
    let resolve = |node: Expr| {
        if lets {
            relation.resolve(node, false)
        } else {
            node
        }
    };
    let mut describe = |node: &Expr| {
        let value = resolve(*node);
        if value != *node {
            return Ok(Shape::Pass(value));
        }
        if let Some(name) = relation.direct_field(value) {
            let key: Option<LeafKey> = (relation.input.fields.get_index_of(&name))
                .and_then(|place| Some((0, i64::try_from(place).ok()?)));
            return Ok(Shape::Leaf(field(&name), key));
        }
        // `same_value(...)` is False where one side alone is None.
        if let Some((left, right)) = same_value(relation.ast, value) {
            let [left, right] =
                [left, right].map(|side| match relation.direct_field(resolve(side)) {
                    Some(name) => field(&name),
                    None => constant(
                        relation.ast,
                        side,
                        None,
                        &resolve,
                        relation.captured,
                        &mut HashMap::new(),
                    )
                    .filter(|constant| !constant.may_be_none)
                    .map_or_else(_unknown, |_| Values::from([Atom::Value])),
                });
            let alone =
                |one: &Values, other: &Values| always_null(one) && !other.contains(&Atom::Null);
            if alone(&left, &right) || alone(&right, &left) {
                return Ok(Shape::Leaf(Values::from([Atom::Bool(false)]), None));
            }
        }
        let shape = _syntax(relation.ast, value, &mut |_| Ok((_unknown(), None)))?;
        Ok(match shape {
            Shape::Literal(Literal::Int(_) | Literal::Bool(_)) => Shape::Literal(Literal::Other),
            _ => shape,
        })
    };
    expression_values(&expression, &mut describe, known).unwrap_or_else(|_| _unknown())
}

/// Whether `value` is None in no row of `relation`; `known` as in [`possible`].
fn is_never_none(relation: &OrderedRelation<'_>, value: Expr, known: &mut Possible) -> bool {
    let field = |name: &str| match relation.is_always(name) {
        true => Values::from([Atom::Value]),
        false => _unknown(),
    };
    !possible(relation, value, true, &field, known).contains(&Atom::Null)
}

/// The JOINs of a relation as the rows that one reader takes have them.
struct Kept {
    joins: Vec<RowJoin>,
    /// The inputs that none of those rows has.
    absent: BTreeSet<usize>,
}

impl Kept {
    fn all<R>(select: &Select<R>) -> Self {
        Self {
            joins: select.joins.clone(),
            absent: BTreeSet::new(),
        }
    }

    /// The rows that have each input.
    fn matched<R>(select: &Select<R>) -> Self {
        let mut kept = Self::all(select);
        for join in &mut kept.joins {
            if matches!(join.kind, Kind::Left | Kind::Right | Kind::Full) {
                join.kind = Kind::Inner;
            }
        }
        kept
    }

    fn rows(&self, inputs: &[(String, Arc<RowFacts>)]) -> RowFacts {
        let mut facts = joined_rows(inputs, &self.joins);
        // Before the other rules, as they need no key.
        let mut rules = Vec::new();
        for (binding, rows) in self.absent.iter().filter_map(|place| inputs.get(*place)) {
            let whole = whole_input(binding, rows);
            facts.nulls.extend(whole.iter().cloned());
            rules.push(RowRule {
                given: Vec::new(),
                agreed: whole,
                not_none: false,
                relied: Vec::new(),
            });
        }
        rules.append(&mut facts.rules);
        rules.extend(self.sides(inputs));
        facts.rules = rules;
        facts
    }

    /// What a row that an outer JOIN keeps says of the field that a test compares with one of its
    /// own: whether it has a match follows from what the condition reads of it. Then the two are
    /// alike in each of its rows, and else the other is None in its one.
    fn sides(&self, inputs: &[(String, Arc<RowFacts>)]) -> Vec<RowRule> {
        let mut rules = Vec::new();
        for join in &self.joins {
            let own = inputs.get(join.target).map(|(own, _)| row_of(own));
            let (Some(own), Kind::Left | Kind::Right) = (own, join.kind) else {
                continue;
            };
            let left = join.kind == Kind::Left;
            let given = if left {
                join.reads.clone()
            } else {
                // Its own fields, where the condition is nothing but tests of these.
                let read = join.computed.merged.iter().map(|(name, _)| name.clone());
                let read: Vec<String> = read.collect();
                Some(if read.is_empty() {
                    vec![own.clone()]
                } else {
                    read
                })
            };
            let Some(given) = given else { continue };
            for (one, other) in join.pairs() {
                // A test of two fields of one side says nothing of the other.
                let field = match [one, other].map(|name| name.starts_with(&own)) {
                    [true, false] if left => one,
                    [false, true] if !left => one,
                    [true, false] | [false, true] => other,
                    _ => continue,
                };
                rules.push(RowRule {
                    given: given.clone(),
                    agreed: Arc::new(vec![field.clone()]),
                    not_none: false,
                    relied: Vec::new(),
                });
            }
        }
        rules
    }

    /// Whether `earlier`, of which these are some of the rows, has no others.
    fn same(&self, earlier: &Self) -> bool {
        let kinds = self.joins.iter().zip(&earlier.joins);
        self.absent.len() == earlier.absent.len()
            && kinds.into_iter().all(|(one, other)| one.kind == other.kind)
    }

    /// Whether `join` may still have two kinds of rows.
    fn is_open(&self, join: &RowJoin) -> bool {
        matches!(join.kind, Kind::Left | Kind::Right | Kind::Full)
            && !self.absent.contains(&join.target)
            && !(join.kind == Kind::Right && self.absent.contains(&0))
    }

    /// The same JOINs without the kinds of rows that the reader does not take: those where one
    /// value that it needs is None, or a condition is never true. `None` where it takes none.
    fn reduced(
        &self,
        relation: &OrderedRelation<'_>,
        inputs: &[(String, Arc<RowFacts>)],
        case: &Case,
        tests: &Tests,
        present: Option<usize>,
    ) -> Option<Self> {
        let places: HashMap<&str, usize> = (inputs.iter().enumerate())
            .map(|(place, (binding, _))| (binding.as_str(), place))
            .collect();
        let mut next = Self {
            joins: self.joins.clone(),
            absent: self.absent.clone(),
        };
        // What a later JOIN matches is one of the rows of an earlier one.
        for at in (0..next.joins.len()).rev() {
            let Some(join) = next.joins.get(at).filter(|join| next.is_open(join)) else {
                continue;
            };
            // The inputs that each row before `join` has: no JOIN can leave them out.
            let mut always = BTreeSet::from([0]);
            for earlier in next.joins.iter().filter(|one| one.target < join.target) {
                if matches!(earlier.kind, Kind::Right | Kind::Full) {
                    always.clear();
                }
                if matches!(earlier.kind, Kind::Inner | Kind::Cross | Kind::Right) {
                    always.insert(earlier.target);
                }
            }
            // Whether no row that is taken has no input of `nulls` and one of `target` as `shown`.
            let gone = |nulls: &dyn Fn(usize) -> bool, shown: bool| {
                // A row without the measured input cannot repeat a row of that input.
                if present.is_some_and(nulls) {
                    return true;
                }
                let field = |name: &str| {
                    let split = name.split_once('.');
                    let place = split.and_then(|(binding, _)| places.get(binding).copied());
                    let has =
                        |place: &usize| always.contains(place) || shown && *place == join.target;
                    let own = (place.filter(has))
                        .and_then(|place| inputs.get(place))
                        .zip(split)
                        .and_then(|((_, rows), (_, field))| rows.fields.get(field));
                    if place.is_some_and(nulls) {
                        return _only_null();
                    }
                    let may_be_none = match own {
                        Some(field) => field.may_be_none && !relation.present.contains(name),
                        None => !relation.is_present(name),
                    };
                    let mut values = Values::from([Atom::Value]);
                    if may_be_none {
                        values.insert(Atom::Null);
                    }
                    values
                };
                let values = RefCell::new(HashMap::new());
                let of = |value| possible(relation, value, true, &field, &mut values.borrow_mut());
                let null = |value: &Expr| always_null(&of(*value));
                let some = |value: &Expr| !of(*value).contains(&Atom::Null);
                let never = |test: Expr, lets: bool| {
                    let mut tests = tests.borrow_mut();
                    let known = tests.entry((test, lets)).or_insert_with(|| Test {
                        fields: fields_of(relation, test, lets),
                        never: HashMap::new(),
                    });
                    let values = known.fields.iter().map(|name| field(name)).collect();
                    *(known.never.entry(values)).or_insert_with(|| {
                        never_true(&if lets {
                            of(test)
                        } else {
                            possible(relation, test, lets, &field, &mut HashMap::new())
                        })
                    })
                };
                let absent = |name: &str| {
                    let binding = name.split_once('.').map(|(binding, _)| binding);
                    (binding.and_then(|binding| places.get(binding)))
                        .is_some_and(|place| nulls(*place))
                };
                case.required.iter().any(|row| absent(row))
                    || case.filled.iter().any(null)
                    || case.empty.iter().any(some)
                    || (case.tests.iter().chain(&case.kept).copied())
                        .chain(relation.r#where)
                        .any(|test| never(test, true))
                    || (next.joins.iter())
                        .filter(|later| {
                            later.target > join.target
                                && matches!(later.kind, Kind::Inner | Kind::Right | Kind::Semi)
                        })
                        .any(|later| {
                            later
                                .required()
                                .any(|(left, right)| absent(left) || absent(right))
                                || later.on.is_some_and(|on| never(on, false))
                        })
            };
            let (target, own) = (join.target, join.kind);
            let matched = !gone(&|_| false, true);
            let left = own != Kind::Right && !gone(&|place| place == target, false);
            let right = own != Kind::Left && !gone(&|place| place < target, true);
            let kind = match (matched, left, right) {
                (false, false, false) => {
                    // What is left are rows that a later JOIN keeps without any input before it.
                    let later = (next.joins.iter_mut())
                        .filter(|later| {
                            later.target > target && matches!(later.kind, Kind::Right | Kind::Full)
                        })
                        .min_by_key(|later| later.target)?;
                    later.kind = Kind::Right;
                    next.absent.extend(0..later.target);
                    continue;
                }
                (_, true, true) => own,
                (_, true, false) => Kind::Left,
                (_, false, true) => Kind::Right,
                (true, false, false) => Kind::Inner,
            };
            if let Some(join) = next.joins.get_mut(at) {
                join.kind = kind;
            }
            match (matched, left, right) {
                (false, true, false) => {
                    next.absent.insert(target);
                }
                (false, false, true) => next.absent.extend(0..target),
                _ => {}
            }
        }
        Some(next)
    }
}

/// The proof that the rows which agree are one row to the reader of `columns`.
fn whole(
    relation: &OrderedRelation<'_>,
    closure: &Closure<'_>,
    ask: &Ask,
    groups: bool,
) -> Option<Vec<String>> {
    let (columns, apart) = match ask {
        Ask::Columns(columns) => (Some(columns), None),
        Ask::Value(value) => (None, value.apart.as_ref()),
        _ => (None, None),
    };
    let agreed = |values: &[Expr]| {
        let agreed: Option<Vec<_>> = (values.iter())
            .map(|value| relation.agreed(*value, false, closure, false))
            .collect();
        agreed.map(|names| names.concat())
    };
    let shown = || {
        let values: Vec<Expr> = match &columns?.apart {
            Some(names) => (names.iter())
                .map(|name| relation.outputs.get(name).copied())
                .collect::<Option<_>>()?,
            None => (relation.distinct).then(|| relation.outputs.values().copied().collect())?,
        };
        agreed(&values)
    };
    whole_row(closure)
        .or_else(|| agreed(relation.group.as_ref().filter(|_| groups)?))
        .or_else(shown)
        .or_else(|| {
            let known = apart?.iter().all(|name| closure.knows(name));
            known.then(|| apart.into_iter().flatten().cloned().collect())
        })
}

/// The inputs whose rows the JOINs show again, and those for each of whose rows they do.
fn repeating_joins<R>(
    relation: &OrderedRelation<'_>,
    inputs: &[(String, Arc<RowFacts>)],
    select: &Select<R>,
    parts: &BTreeMap<usize, BTreeSet<String>>,
    closure: &Closure<'_>,
) -> Cause {
    let outputs: Vec<_> = (relation.outputs.iter())
        .map(|(output, value)| (output, relation.atom(*value, false)))
        .collect();
    let side = |place: usize| {
        let (binding, rows) = inputs.get(place)?;
        let filled = |field: &String| {
            rows.fields
                .get(field)
                .is_some_and(|field| !field.may_be_none)
        };
        let keys = rows.rules.iter().filter(|rule| {
            rule.is_key()
                && !rule.given.is_empty()
                && (!rule.not_none || rule.given.iter().all(filled))
                && rows.outer.is_empty()
        });
        let shown = |field: &String| {
            let name = format!("{binding}.{field}");
            // The other side of an equality of an `inner join` has its value.
            let others = (select.joins.iter().filter(|join| join.kind == Kind::Inner))
                .flat_map(|join| join.pairs())
                .filter_map(|(left, right)| match (*left == name, *right == name) {
                    (true, _) => Some(right),
                    (_, true) => Some(left),
                    _ => None,
                });
            let output = ([&name].into_iter().chain(others)).find_map(|name| {
                (outputs.iter())
                    .find_map(|(output, atom)| (atom == name).then(|| (*output).clone()))
            });
            (field.clone(), output)
        };
        // The first of which the relation shows the most.
        let hidden = |key: &Vec<(String, Option<String>)>| {
            key.iter().filter(|(_, output)| output.is_none()).count()
        };
        Some(Side {
            place,
            key: (keys.map(|rule| rule.given.iter().map(shown).collect())).min_by_key(hidden),
        })
    };
    let selects = |place: &usize| {
        (select.joins.iter())
            .any(|join| join.target == *place && matches!(join.kind, Kind::Semi | Kind::Anti))
    };
    let repeating = (0..inputs.len()).filter(|place| {
        (inputs.get(*place)).is_some_and(|(binding, _)| !closure.knows(&row_of(binding)))
            && !selects(place)
            && !parts.contains_key(place)
    });
    Cause::Joins {
        repeated: parts.keys().filter_map(|place| side(*place)).collect(),
        repeating: repeating.filter_map(side).collect(),
    }
}

impl Asked {
    /// Whether it asks for the rows of an input, as a measure does.
    fn is_of_rows(&self) -> bool {
        matches!(&self.ask, Ask::Value(value) if value.rows)
    }
}

/// Whether `site` lists texts: these have no product with a number of rows, which the refusal by the
/// JOINs of the query itself names as a way.
#[must_use]
pub fn lists_texts(ast: &Ast, site: Expr) -> bool {
    semantic_aggregate_call_name(ast, site).as_deref() == Some(STRING_AGGREGATE_NAME)
}

/// Whether the aggregates of a file read each stored row once.
pub struct FileOnce<'a> {
    ast: &'a Ast,
    reads: &'a ModelReads,
    rows: FileRows<'a>,
    memo: Memo<Relation>,
}

/// What the aggregates of one relation rest on and what for, the refusals of the others, and those
/// of measures that need rows of their own.
type FileProofs = (
    Vec<(SourceKey, PremiseRole)>,
    Vec<Arc<Diagnostic>>,
    Vec<CallKey>,
);

impl<'a> FileOnce<'a> {
    #[must_use]
    pub fn new(ast: &'a Ast, rows: FileRows<'a>, reads: &'a ModelReads) -> Self {
        Self {
            ast,
            reads,
            rows,
            memo: Memo::default(),
        }
    }

    /// As [`Once::answers`] of `definition`.
    pub fn answers(
        &mut self,
        definition: TableDefOrQueryDef,
        own: &Own<'_>,
    ) -> Vec<(Expr, Answer<Relation>)> {
        let asks = asked(self.ast, definition, self.reads);
        self.once().answers(&super::relation(definition), asks, own)
    }

    fn once(&mut self) -> Once<'_, FileRows<'a>> {
        Once {
            ast: self.ast,
            relations: &mut self.rows,
            memo: &mut self.memo,
        }
    }

    /// The relations through which `repeats` came, as [`Memo::chain`].
    #[must_use]
    pub fn chain<'r>(&'r self, repeats: &'r Repeats<Relation>) -> Vec<&'r Repeats<Relation>> {
        self.memo.chain(repeats)
    }

    /// The declared keys of the paths that `definition`, named `name`, reads, and of the rows that it
    /// names once.
    pub fn path_keys(&mut self, definition: TableDefOrQueryDef, name: &str) -> Vec<SourceKey> {
        let at = crate::py::span(self.ast, definition.raw());
        paths_relied(self.reads, (name, at), || self.rows.joined_rows(definition))
    }

    /// `own` has the proof of each aggregate over the JOINs of `definition` itself, for which a
    /// row of an input is one row, and `of_value` that of one value of it, as [`Own`]. Its refusal
    /// stands before what a relation that it reads repeats.
    pub fn proofs(
        &mut self,
        definition: TableDefOrQueryDef,
        own: Vec<(Expr, FanOutProof)>,
        of_value: &OfValue<'_>,
    ) -> FileProofs {
        let reader = super::relation(definition);
        if own.is_empty() && !self.once().repeating(&reader) {
            return FileProofs::default();
        }
        let (ast, reads) = (self.ast, self.reads);
        let key = |site: &Expr| call_key(crate::py::span(ast, site.raw()));
        let name = ast
            .node(definition.raw())
            .text_field("name")
            .unwrap_or_default();
        let of_paths = reads.reads_paths(name, crate::py::span(ast, definition.raw()));
        let rows = (of_paths || reads.can_wait()).then(|| self.rows.joined_rows(definition));
        let rows = rows.flatten();
        if of_paths && rows.is_none() && !self.rows.errors.is_empty() {
            // An error leaves the rows of the paths unknown, and it alone is to repair.
            return FileProofs::default();
        }
        let waits = |site: &Expr| reads.waits(key(site), || rows.clone());
        let mut own: IndexMap<Expr, FanOutProof> =
            (own.into_iter()).filter(|(site, _)| !waits(site)).collect();
        let mut apart = Vec::new();
        let proved = |site: Expr, value: Option<(Expr, &BTreeSet<usize>)>| match value {
            Some((value, places)) => of_value(site, value, places),
            None => own.get(&site)?.as_ref().ok().cloned(),
        };
        // One answer for the groups of each grouping set of a site.
        let mut answered: HashSet<Expr> = HashSet::new();
        for (site, answer) in self.answers(definition, &proved) {
            let again = !answered.insert(site);
            match answer {
                Ok(proof) if again => {
                    if let Some(Ok(keys)) = own.get_mut(&site) {
                        keys.extend(&proof.keys);
                    }
                }
                Ok(proof) => {
                    own.insert(site, Ok(proof.keys.clone()));
                }
                Err(_) if waits(&site) => {
                    if !apart.contains(&key(&site)) {
                        apart.push(key(&site));
                    }
                }
                Err(_) if again && matches!(own.get(&site), Some(Err(_))) => {}
                // Its own JOINs repeat the rows too, and its own refusal names them.
                Err(repeats)
                    if matches!(own.get(&site), Some(Err(_)))
                        && !lists_texts(self.ast, site)
                        && !matches!(repeats.cause, Cause::Input { alone: true, .. }) => {}
                Err(repeats) => {
                    let ast = self.ast;
                    let refused = self.once().refused(&reader, site, &repeats);
                    if let Some(refusal) = refused {
                        own.insert(site, Err(refusal.diagnostic(ast, site, "PIE-S2381")));
                    }
                }
            }
        }
        let (mut keys, mut refusals) = (Vec::new(), Vec::new());
        for (site, proof) in own {
            match proof {
                Ok(found) => {
                    let role = reads.role_of(key(&site));
                    keys.extend(found.into_iter().map(|key| (key, role)));
                }
                Err(refusal) => refusals.push(refusal),
            }
        }
        (keys, refusals, apart)
    }
}
