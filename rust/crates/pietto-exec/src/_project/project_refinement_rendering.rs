//! Mirror of `pietto._project.project_refinement_rendering` (`src/pietto/_project/project_refinement_rendering.py`, 506 lines; Pietto 191f0eed).
//!
//! `_ClockWriter` is emit's `_Writer` with `clock_index` set (emit2 carries the override).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock};

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission_aggregation::AggregateValueColumn;
use pietto_emit::_project::project_sql_emission_rendering::{
    _Writer, _aggregate_value, Kept, MysqlNeeds, RenderedSQL, RenderingEvent, SQLSizeLimit,
    Subject, mysql_hint, reads_in_order, spaced,
};
use pietto_emit::_project::project_sql_emission_results::ResultLimit;
use pietto_emit::_project::project_sql_emission_rows::{
    RowValue, SQLOperation, SQLParameterRead, binary_collate, constant_of, value_nodes as row_nodes,
};
use pietto_emit::_project::project_sql_emission_windows::{SPELLING, WindowColumn};
use pietto_plan::_project::project_sql_emission_parameters::{
    DecimalValue, NativeUse, PyValue, SQLParameter, ValueNode, value_nodes,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_sql::sql::null_order::NullPlace;

use crate::_project::project_execution_binding_verification::{
    UseOwner, artifact_arguments, use_owner,
};
use crate::_project::project_guard_program::{GuardControl, GuardStatement};
use crate::_project::project_refinement::statement_units;
use crate::_project::project_refinement_forms::Text;
use crate::_project::project_refinement_order::{Coordinate, KeyOrder};
use crate::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact, IntOrExpr,
    SelectOrSetQuery, ValueError,
};

/// One member of `Expr.args`: the Python tuple holds these, by `kind` (see `render`).
#[derive(Debug, Clone)]
pub enum Arg {
    None,
    Bool(bool),
    Int(i64),
    Str(String),
    Expr(Arc<Expr>),
    /// A nested tuple of expressions (`window` partitions).
    Exprs(Vec<Arc<Expr>>),
    /// A nested tuple of order items (`window` orders).
    Orders(Vec<Arc<Order>>),
    /// The query of `scalar_query` / `exists`.
    Query(SelectOrSetQuery),
    /// An original emitted value (`original_scalar`).
    Value(RowValue),
    /// An original aggregate column (`original_aggregate`).
    Aggregate(Arc<AggregateValueColumn>),
    /// An original window column (`window`).
    Window(Arc<WindowColumn>),
    /// A guard control (`guard_control`).
    Control(Arc<GuardControl>),
}

/// The identity of a row value's node (Python `is`).
pub fn same_row_value(a: &RowValue, b: &RowValue) -> bool {
    use RowValue as V;
    match (a, b) {
        (V::SQLNull(x), V::SQLNull(y)) => Arc::ptr_eq(x, y),
        (V::SQLAnchor(x), V::SQLAnchor(y)) => Arc::ptr_eq(x, y),
        (V::SQLUnary(x), V::SQLUnary(y)) => Arc::ptr_eq(x, y),
        (V::SQLParameterRead(x), V::SQLParameterRead(y)) => Arc::ptr_eq(x, y),
        (V::SQLStageReference(x), V::SQLStageReference(y)) => Arc::ptr_eq(x, y),
        (V::SQLOperation(x), V::SQLOperation(y)) => Arc::ptr_eq(x, y),
        (V::SQLBlockRead(x), V::SQLBlockRead(y)) => Arc::ptr_eq(x, y),
        (V::SQLCapturedReference(x), V::SQLCapturedReference(y)) => Arc::ptr_eq(x, y),
        (V::SQLListOperation(x), V::SQLListOperation(y)) => Arc::ptr_eq(x, y),
        _ => false,
    }
}

/// Equality is refinement_verification's `_same`: exact primitive types, closed syntax by value,
/// original objects by identity (Python `==` would also equate `1` and `True`; no caller mixes them).
impl PartialEq for Arg {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::Expr(a), Self::Expr(b)) => a == b,
            (Self::Exprs(a), Self::Exprs(b)) => a == b,
            (Self::Orders(a), Self::Orders(b)) => a == b,
            (Self::Query(a), Self::Query(b)) => a == b,
            (Self::Value(a), Self::Value(b)) => same_row_value(a, b),
            (Self::Aggregate(a), Self::Aggregate(b)) => Arc::ptr_eq(a, b),
            (Self::Window(a), Self::Window(b)) => Arc::ptr_eq(a, b),
            (Self::Control(a), Self::Control(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// py: `_project/project_refinement_rendering.py:19`
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: String,
    pub args: Vec<Arg>,
}
impl Expr {
    pub fn new(kind: &str, args: Vec<Arg>) -> Arc<Self> {
        Arc::new(Self {
            kind: kind.to_owned(),
            args,
        })
    }

    /// The answers for which the parts of this value keep a row, by those for which it does.
    pub fn kept(&self, kept: Kept) -> Kept {
        match self.kind.as_str() {
            "and" | "or" | "original_scalar" => kept,
            "not" => kept.negated(),
            _ => Kept::Any,
        }
    }
}

/// py: `_project/project_refinement_rendering.py:25`
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub value: Arc<Expr>,
    pub order: KeyOrder,
}

/// py: `_project/project_refinement_rendering.py:31`
#[derive(Debug, Clone, PartialEq)]
pub struct Relation {
    pub name: Vec<String>,
    pub alias: String,
}

/// A `FROM` item: `Relation | Join`.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Relation(Arc<Relation>),
    Join(Arc<Join>),
}

/// py: `_project/project_refinement_rendering.py:37`
#[derive(Debug, Clone, PartialEq)]
pub struct Join {
    pub left: Source,
    pub right: Source,
    pub kind: String,
    pub condition: Option<Arc<Expr>>,
}

/// py: `_project/project_refinement_rendering.py:45`
#[derive(Debug, Clone, PartialEq)]
pub struct Select {
    pub columns: Vec<(String, Arc<Expr>)>,
    pub source: Option<Source>,
    pub r#where: Option<Arc<Expr>>,
    pub groups: Vec<Arc<Expr>>,
    pub orders: Vec<Arc<Order>>,
    pub limit: Option<IntOrExpr>,
    pub offset: IntOrExpr,
    pub distinct: bool,
}
impl Select {
    /// `Select(columns, source)` with every default (no WHERE, groups, orders, LIMIT, OFFSET 0).
    pub fn new(columns: Vec<(String, Arc<Expr>)>, source: Option<Source>) -> Self {
        Self {
            columns,
            source,
            r#where: None,
            groups: Vec::new(),
            orders: Vec::new(),
            limit: None,
            offset: IntOrExpr::Int(0),
            distinct: false,
        }
    }

    /// Make this the DISTINCT of its columns, of `rows` where MySQL may miss some of them among the
    /// keys of an index (`misread_rows`): the first column is then a CASE that always gives it.
    pub fn make_distinct(&mut self, rows: bool) {
        self.distinct = true;
        if let Some((_, read)) = self.columns.first_mut().filter(|_| rows) {
            let parts = [conjunction([]), read.clone(), Expr::new("null", Vec::new())];
            *read = Expr::new("case", parts.map(Arg::Expr).to_vec());
        }
    }
}

/// py: `_project/project_refinement_rendering.py:57`
#[derive(Debug, Clone, PartialEq)]
pub struct SetQuery {
    pub left: SelectOrSetQuery,
    pub right: SelectOrSetQuery,
    pub kind: String,
    pub quantifier: String,
}

/// py: `_project/project_refinement_rendering.py:65`
#[derive(Debug, Clone, PartialEq)]
pub struct CTE {
    pub name: String,
    pub columns: Vec<String>,
    pub query: SelectOrSetQuery,
}

/// py: `_project/project_refinement_rendering.py:72`
#[derive(Debug, Clone, PartialEq)]
pub struct Statement {
    pub ctes: Vec<Arc<CTE>>,
    pub query: Arc<Select>,
}

/// `ParameterUse.owner`: an original use's slot or header parameter, the clock's `0`, a page
/// value's index or a guard control. Equality is the collision check's `is` or `==`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum UseOwnerValue {
    Original(UseOwner),
    Index(i64),
    Control(Arc<GuardControl>),
}

/// py: `_project/project_refinement_rendering.py:79`
pub struct ParameterUse {
    pub domain: String,
    pub owner: UseOwnerValue,
    pub index: i64,
    pub value: PyValue,
    pub original: Option<Arc<NativeUse>>,
}
impl PartialEq for ParameterUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ParameterUse {}
impl std::hash::Hash for ParameterUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_refinement_rendering.py:88`
pub struct NativeStatement {
    pub statement: Arc<Statement>,
    pub sql: Vec<u8>,
    pub uses: Vec<Arc<ParameterUse>>,
    pub arguments: Vec<PyValue>,
}
impl PartialEq for NativeStatement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for NativeStatement {}
impl std::hash::Hash for NativeStatement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A closed syntax node, as `syntax_work` walks it (`type(node) in syntax`).
#[derive(Clone, Copy)]
pub enum Syntax<'a> {
    Expr(&'a Expr),
    Order(&'a Order),
    Relation(&'a Relation),
    Join(&'a Join),
    Select(&'a Select),
    SetQuery(&'a SetQuery),
    Cte(&'a CTE),
    Statement(&'a Statement),
}

/// A `pending` entry of `syntax_work`: a syntax node, a Python tuple, or any other value.
enum Item<'a> {
    Syntax(Syntax<'a>),
    Tuple(Tuple<'a>),
    Leaf,
}

/// The tuples the closed syntax holds.
enum Tuple<'a> {
    Args(&'a [Arg]),
    Exprs(&'a [Arc<Expr>]),
    Orders(&'a [Arc<Order>]),
    Strs(&'a [String]),
    Columns(&'a [(String, Arc<Expr>)]),
    Column(&'a (String, Arc<Expr>)),
    Ctes(&'a [Arc<CTE>]),
}

impl<'a> Tuple<'a> {
    fn len(&self) -> usize {
        match self {
            Self::Args(t) => t.len(),
            Self::Exprs(t) => t.len(),
            Self::Orders(t) => t.len(),
            Self::Strs(t) => t.len(),
            Self::Columns(t) => t.len(),
            Self::Column(_) => 2,
            Self::Ctes(t) => t.len(),
        }
    }

    fn extend(&self, pending: &mut Vec<Item<'a>>) {
        match *self {
            Self::Args(t) => pending.extend(t.iter().map(arg_item)),
            Self::Exprs(t) => pending.extend(t.iter().map(|e| expr_item(e))),
            Self::Orders(t) => pending.extend(t.iter().map(|o| Item::Syntax(Syntax::Order(o)))),
            Self::Strs(t) => pending.extend(t.iter().map(|_| Item::Leaf)),
            Self::Columns(t) => pending.extend(t.iter().map(|c| Item::Tuple(Tuple::Column(c)))),
            Self::Column((_, e)) => pending.extend([Item::Leaf, expr_item(e)]),
            Self::Ctes(t) => pending.extend(t.iter().map(|c| Item::Syntax(Syntax::Cte(c)))),
        }
    }
}

fn expr_item(value: &Expr) -> Item<'_> {
    Item::Syntax(Syntax::Expr(value))
}

fn option_item(value: &Option<Arc<Expr>>) -> Item<'_> {
    value.as_deref().map_or(Item::Leaf, expr_item)
}

fn query_item(value: &SelectOrSetQuery) -> Item<'_> {
    match value {
        SelectOrSetQuery::Select(s) => Item::Syntax(Syntax::Select(s)),
        SelectOrSetQuery::SetQuery(s) => Item::Syntax(Syntax::SetQuery(s)),
    }
}

fn source_item(value: &Source) -> Item<'_> {
    match value {
        Source::Relation(r) => Item::Syntax(Syntax::Relation(r)),
        Source::Join(j) => Item::Syntax(Syntax::Join(j)),
    }
}

fn bound_item(value: &IntOrExpr) -> Item<'_> {
    match value {
        IntOrExpr::Int(_) => Item::Leaf,
        IntOrExpr::Expr(e) => expr_item(e),
    }
}

fn arg_item(value: &Arg) -> Item<'_> {
    match value {
        Arg::Expr(e) => expr_item(e),
        Arg::Exprs(t) => Item::Tuple(Tuple::Exprs(t)),
        Arg::Orders(t) => Item::Tuple(Tuple::Orders(t)),
        Arg::Query(q) => query_item(q),
        _ => Item::Leaf,
    }
}

impl<'a> Syntax<'a> {
    /// `getattr(node, f.name) for f in fields(node)`, in field order.
    fn fields(self) -> Vec<Item<'a>> {
        match self {
            Self::Expr(e) => vec![Item::Leaf, Item::Tuple(Tuple::Args(&e.args))],
            Self::Order(o) => vec![expr_item(&o.value), Item::Leaf],
            Self::Relation(r) => vec![Item::Tuple(Tuple::Strs(&r.name)), Item::Leaf],
            Self::Join(j) => vec![
                source_item(&j.left),
                source_item(&j.right),
                Item::Leaf,
                option_item(&j.condition),
            ],
            Self::Select(s) => vec![
                Item::Tuple(Tuple::Columns(&s.columns)),
                s.source.as_ref().map_or(Item::Leaf, source_item),
                option_item(&s.r#where),
                Item::Tuple(Tuple::Exprs(&s.groups)),
                Item::Tuple(Tuple::Orders(&s.orders)),
                s.limit.as_ref().map_or(Item::Leaf, bound_item),
                bound_item(&s.offset),
                Item::Leaf,
            ],
            Self::SetQuery(q) => vec![
                query_item(&q.left),
                query_item(&q.right),
                Item::Leaf,
                Item::Leaf,
            ],
            Self::Cte(c) => vec![
                Item::Leaf,
                Item::Tuple(Tuple::Strs(&c.columns)),
                query_item(&c.query),
            ],
            Self::Statement(s) => vec![
                Item::Tuple(Tuple::Ctes(&s.ctes)),
                Item::Syntax(Syntax::Select(&s.query)),
                Item::Leaf,
            ],
        }
    }
}

/// py: `_project/project_refinement_rendering.py:95`
/// Bound expanded native syntax, including repeated shared expression uses.
pub fn syntax_work(root: Syntax<'_>, limit: i64) -> Result<i64, ValueError> {
    syntax_resources(root, limit, i64::MAX)
}

/// `syntax_work` that also bounds each SELECT's and CTE's columns by `columns`
/// (refinement_verification's `_syntax_resources` walk).
pub fn syntax_resources(root: Syntax<'_>, limit: i64, columns: i64) -> Result<i64, ValueError> {
    let mut pending = vec![Item::Syntax(root)];
    let mut total = 0i64;
    let exceeded = || ValueError::new("REFINEMENT_RESOURCE_LIMIT");
    while let Some(node) = pending.pop() {
        match node {
            Item::Syntax(node) => {
                total += 1;
                if total > limit {
                    return Err(exceeded());
                }
                let width = match node {
                    Syntax::Select(s) => s.columns.len(),
                    Syntax::Cte(c) => c.columns.len(),
                    _ => 0,
                };
                if width as i64 > columns {
                    return Err(exceeded());
                }
                pending.extend(node.fields());
            }
            Item::Tuple(tuple) => {
                let n = tuple.len() as i64;
                if n > limit || pending.len() as i64 + n > 4 * limit {
                    return Err(exceeded());
                }
                tuple.extend(&mut pending);
            }
            Item::Leaf => {}
        }
    }
    Ok(total)
}

/// py: `_project/project_refinement_rendering.py:113`
pub fn r#ref(alias: &str, name: &str) -> Arc<Expr> {
    Expr::new(
        "ref",
        vec![Arg::Str(alias.to_owned()), Arg::Str(name.to_owned())],
    )
}

/// An aggregate of the emitted SQL. MySQL reads the argument of a `coalesced` one, of
/// `misread_extremes`, through a COALESCE.
pub fn original_aggregate(
    column: Arc<AggregateValueColumn>,
    alias: &str,
    coalesced: bool,
) -> Arc<Expr> {
    let alias = Arg::Str(alias.to_owned());
    Expr::new(
        "original_aggregate",
        vec![Arg::Aggregate(column), alias, Arg::Bool(coalesced)],
    )
}

/// py: `_project/project_refinement_rendering.py:117`
pub fn integer(value: i64) -> Arc<Expr> {
    Expr::new("integer", vec![Arg::Int(value)])
}

/// py: `_project/project_refinement_rendering.py:121`
/// `conjunction(*items)`: the `None` items are dropped (pass them as `Option`s through `flatten`).
pub fn conjunction(items: impl IntoIterator<Item = Arc<Expr>>) -> Arc<Expr> {
    let mut kept: Vec<Arc<Expr>> = items.into_iter().collect();
    if kept.len() == 1 {
        return kept.pop().expect("one item");
    }
    Expr::new("and", kept.into_iter().map(Arg::Expr).collect())
}

/// py: `_project/project_refinement_rendering.py:126`
pub fn disjunction(mut items: Vec<Arc<Expr>>) -> Arc<Expr> {
    if items.len() == 1 {
        return items.pop().expect("one item");
    }
    Expr::new("or", items.into_iter().map(Arg::Expr).collect())
}

/// The PostgreSQL type of a key column with this tag.
const POSTGRES_TYPES: &[(&str, &str)] = &[
    ("Int", "BIGINT"),
    ("Bool", "BOOLEAN"),
    ("Text", "TEXT"),
    ("Decimal", "NUMERIC"),
];

/// The NULL that a row of one UNION ALL branch holds in another branch's key. PostgreSQL gives
/// the first two branches their types before it reads a third, so there the NULL has a type.
pub fn absent_key(family: &str, branches: usize, key: &Coordinate) -> Arc<Expr> {
    let named = POSTGRES_TYPES.iter().find(|(tag, _)| *tag == key.tag);
    let typed = named.filter(|_| family == "postgres" && branches > 2);
    let typed = typed.map(|(_, name)| Arg::Str((*name).to_owned()));
    Expr::new("null", typed.into_iter().collect())
}

/// py: `_project/project_refinement_rendering.py:130`
pub fn null_equal(left: &Arc<Expr>, right: &Arc<Expr>) -> Arc<Expr> {
    let one = |kind: &str, a: &Arc<Expr>| Expr::new(kind, vec![Arg::Expr(a.clone())]);
    disjunction(vec![
        conjunction([
            one("is_not_null", left),
            one("is_not_null", right),
            Expr::new("=", vec![Arg::Expr(left.clone()), Arg::Expr(right.clone())]),
        ]),
        conjunction([one("is_null", left), one("is_null", right)]),
    ])
}

/// py: `_project/project_refinement_rendering.py:141`
/// Whether `value` is a `now()` read, the statement clock.
pub fn _now(value: &RowValue) -> bool {
    matches!(value, RowValue::SQLOperation(op) if op.kind == "scalar_call"
        && op.original.callee_name() == Some("now")
        && op.operands.is_empty())
}

/// A parameter or `now()` leaf of an original value (`_parameters`).
#[derive(Clone)]
pub enum ParameterLeaf {
    Read(Arc<SQLParameterRead>),
    Parameter(Arc<SQLParameter>),
    /// A `now()` read: the statement clock.
    Now(Arc<SQLOperation>),
}
impl ParameterLeaf {
    /// The subject of the event that the emitter's writer writes for the leaf.
    fn subject(&self) -> Subject {
        match self {
            Self::Read(read) => Subject::from(read.original.r#ref()),
            Self::Parameter(parameter) => Subject::from(&parameter.site),
            Self::Now(now) => Subject::from(now.original.original_ref()),
        }
    }

    /// Whether `event`, one of that subject, is the leaf's: its placeholder, or the opening of a
    /// `now()` read with its own.
    fn wrote(&self, event: &RenderingEvent) -> bool {
        match self {
            Self::Now(_) => event.role == "scalar_call_open",
            _ => event.kind == "parameter",
        }
    }

    /// `leaf.use` (a `now()` read has none).
    pub fn r#use(&self) -> Option<&Arc<NativeUse>> {
        match self {
            Self::Read(read) => Some(&read.r#use),
            Self::Parameter(parameter) => Some(&parameter.r#use),
            Self::Now(_) => None,
        }
    }
}

/// py: `_project/project_refinement_rendering.py:178`
/// The parameter and `now()` leaves of one original value.
pub fn _parameters(value: &RowValue) -> Vec<ParameterLeaf> {
    let leaves = |node: RowValue| match &node {
        RowValue::SQLParameterRead(read) => vec![ParameterLeaf::Read(read.clone())],
        RowValue::SQLOperation(operation) if _now(&node) => {
            vec![ParameterLeaf::Now(operation.clone())]
        }
        _ => (constant_of(&node).iter().flat_map(value_nodes))
            .filter_map(|leaf| match leaf {
                ValueNode::SQLParameter(parameter) => Some(ParameterLeaf::Parameter(parameter)),
                _ => None,
            })
            .collect(),
    };
    row_nodes(value).into_iter().flat_map(leaves).collect()
}

/// The parameter and `now()` leaves of an original aggregate.
pub(crate) fn aggregate_parameters(column: &AggregateValueColumn) -> Vec<ParameterLeaf> {
    let repeats =
        (column.repeats.iter()).flat_map(|(argument, test)| [Some(argument), test.as_ref()]);
    (column.argument.iter())
        .chain(&column.delimiter)
        .chain(&column.extra_arguments)
        .chain(repeats.flatten())
        .chain(column.order_by.iter().map(|order| &order.value))
        .flat_map(_parameters)
        .collect()
}

/// The leaves of a value, each under the subject of the event that the writer writes for it.
pub(crate) struct Leaves(HashMap<Subject, ParameterLeaf>);

#[allow(clippy::mutable_key_type)] // plan references hash by identity, not by interior state
impl Leaves {
    pub(crate) fn new(leaves: Vec<ParameterLeaf>) -> Self {
        let mut found = HashMap::new();
        for leaf in leaves {
            found.entry(leaf.subject()).or_insert(leaf);
        }
        Self(found)
    }

    /// The leaf that the writer wrote with `event`.
    pub(crate) fn of(&self, event: &RenderingEvent) -> Option<&ParameterLeaf> {
        (self.0.get(&event.subject)).filter(|leaf| leaf.wrote(event))
    }
}

/// The LIMIT of a relation, which a header parameter can give.
pub(crate) fn limit_count(limit: &ResultLimit) -> Result<IntOrExpr, Raised> {
    let count = limit
        .count()
        .ok_or_else(|| Raised::value_error("REFINEMENT_LIMIT"))?;
    Ok(match limit.parameter() {
        Some(read) => IntOrExpr::Expr(parameter_count(read)),
        None => IntOrExpr::Int(count),
    })
}

/// A header parameter that gives a LIMIT or the offset of a frame.
pub(crate) fn parameter_count(read: &Arc<SQLParameterRead>) -> Arc<Expr> {
    let read = Arg::Value(RowValue::SQLParameterRead(read.clone()));
    Expr::new("original_count", vec![read])
}

/// A header parameter as the emitter writes it for a count.
pub(crate) fn written_count(w: &mut _Writer<'_>, value: &RowValue) -> Result<(), Raised> {
    match value {
        RowValue::SQLParameterRead(read) => w.count(read),
        _ => Err(shape("original_count")),
    }
}

/// The end of the cast that reads a `rows::char_column` as text.
pub(crate) fn text_suffix(postgres: bool) -> &'static str {
    if postgres {
        " AS pg_catalog.text)"
    } else {
        " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    }
}

fn refused(code: &str) -> Raised {
    Raised::value_error(code)
}

/// An `Expr.args` member of the wrong type: Python's TypeError or AttributeError there.
fn shape(kind: &str) -> Raised {
    Raised::new("TypeError", &format!("refinement {kind} arguments"))
}

/// `str(value)` of a Decimal page value (an int's text too).
pub(crate) fn py_str(value: &PyValue) -> Result<String, Raised> {
    Ok(match value {
        PyValue::Decimal(DecimalValue::Finite(decimal)) => decimal.to_sci_string(),
        PyValue::Decimal(DecimalValue::Infinite { negative }) => {
            format!("{}Infinity", if *negative { "-" } else { "" })
        }
        PyValue::Decimal(DecimalValue::NaN {
            negative,
            signaling,
            payload,
        }) => format!(
            "{}{}NaN{}",
            if *negative { "-" } else { "" },
            if *signaling { "s" } else { "" },
            payload
        ),
        PyValue::Int(value) => value.decimal_unlimited(),
        PyValue::Str(value) => value.as_str().unwrap_or_default().to_owned(),
        // shortcut: no other page value type is a Decimal column's; widen with the reader.
        _ => return Err(shape("page")),
    })
}

/// The state of one `render` call (Python's closures over `w`, `uses`, ...).
struct Renderer<'a, 'w> {
    w: _Writer<'w>,
    subject: Subject,
    family: &'a str,
    uses: Vec<ParameterUse>,
    original_arguments: Vec<PyValue>,
    page_values: &'a [PyValue],
    page_base: i64,
    clock_index: i64,
    clock: Option<&'a PyValue>,
    guards: Option<&'a GuardStatement>,
    /// What the statement holds that its MySQL hint tells.
    needs: MysqlNeeds,
}

impl Renderer<'_, '_> {
    fn emit(&mut self, text: &str) -> Result<(), Raised> {
        self.w.emit(text, "syntax", "refinement", &self.subject)
    }

    fn ident(&mut self, value: &str) -> Result<(), Raised> {
        self.w.identifier(value, "refinement", &self.subject)
    }

    fn next_index(&self) -> i64 {
        self.uses.len() as i64 + 1
    }

    /// The uses of `leaves` that the writer wrote from its event `from` on.
    fn original_uses(&mut self, from: usize, leaves: Vec<ParameterLeaf>) -> Result<(), Raised> {
        let leaves = Leaves::new(leaves);
        for leaf in (self.w.events[from..].iter()).filter_map(|event| leaves.of(event)) {
            let Some(r#use) = leaf.r#use() else {
                let Some(clock) = self.clock else {
                    return Err(refused("REFINEMENT_STATEMENT_CLOCK"));
                };
                self.uses.push(ParameterUse {
                    domain: "clock".to_owned(),
                    owner: UseOwnerValue::Index(0),
                    index: self.clock_index,
                    value: clock.clone(),
                    original: None,
                });
                continue;
            };
            let index = if self.family == "postgres" {
                r#use.server_index
            } else {
                self.next_index()
            };
            let argument = usize::try_from(r#use.server_index - 1)
                .ok()
                .and_then(|i| self.original_arguments.get(i))
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?
                .clone();
            self.uses.push(ParameterUse {
                domain: "original".to_owned(),
                owner: UseOwnerValue::Original(use_owner(r#use)),
                index,
                value: argument,
                original: Some(r#use.clone()),
            });
        }
        Ok(())
    }

    fn exprs(&mut self, items: &[Arc<Expr>], separator: &str) -> Result<(), Raised> {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.emit(separator)?;
            }
            self.expression(Some(item))?;
        }
        Ok(())
    }

    fn orders(&mut self, items: &[Arc<Order>]) -> Result<(), Raised> {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.emit(", ")?;
            }
            self.order(item)?;
        }
        Ok(())
    }

    fn order(&mut self, item: &Order) -> Result<(), Raised> {
        let NullPlace { test, place } = item.order.place(self.family == "mysql");
        self.expression(Some(&item.value))?;
        if let Some(test) = test {
            self.emit(&format!("{test}, "))?;
            self.expression(Some(&item.value))?;
        }
        let direction = if item.order.descending { "DESC" } else { "ASC" };
        self.emit(&format!(" {direction}{place}"))
    }

    fn arg_expr(a: &[Arg], i: usize, kind: &str) -> Result<Option<Arc<Expr>>, Raised> {
        match a.get(i) {
            Some(Arg::Expr(e)) => Ok(Some(e.clone())),
            // `expression(<not an Expr>)`.
            Some(_) => Ok(None),
            None => Err(shape(kind)),
        }
    }

    /// A WHERE or an ON, which keeps a row where its value is TRUE.
    fn condition(&mut self, value: Option<&Arc<Expr>>) -> Result<(), Raised> {
        let kept = std::mem::replace(&mut self.w.kept, Kept::True);
        self.expression(value)?;
        self.w.kept = kept;
        Ok(())
    }

    fn expression(&mut self, value: Option<&Arc<Expr>>) -> Result<(), Raised> {
        let Some(value) = value else {
            return Err(refused("REFINEMENT_EXPRESSION"));
        };
        let (k, a) = (value.kind.as_str(), &value.args);
        let kept = self.w.kept;
        self.w.kept = value.kept(kept);
        self.kept_expression(k, a)?;
        self.w.kept = kept;
        Ok(())
    }

    fn kept_expression(&mut self, k: &str, a: &[Arg]) -> Result<(), Raised> {
        let sub = |i: usize| Self::arg_expr(a, i, k);
        match k {
            "ref" => {
                let (Some(Arg::Str(alias)), Some(Arg::Str(name))) = (a.first(), a.get(1)) else {
                    return Err(shape(k));
                };
                self.ident(alias)?;
                self.emit(".")?;
                self.ident(name)?;
            }
            "integer" => {
                let Some(Arg::Int(n)) = a.first() else {
                    return Err(refused("REFINEMENT_INTEGER"));
                };
                self.emit(&n.to_string())?;
            }
            "null" => match a.first() {
                Some(Arg::Str(name)) => self.emit(&format!("CAST(NULL AS {name})"))?,
                _ => self.emit("NULL")?,
            },
            "and" | "or" => {
                self.emit("(")?;
                if a.is_empty() {
                    self.emit(if k == "and" { "TRUE" } else { "FALSE" })?;
                } else {
                    let separator = if k == "and" { " AND " } else { " OR " };
                    for (i, _) in a.iter().enumerate() {
                        if i > 0 {
                            self.emit(separator)?;
                        }
                        self.expression(sub(i)?.as_ref())?;
                    }
                }
                self.emit(")")?;
            }
            "=" | "<>" | "<" | ">" | "<=" | ">=" | "+" | "-" => {
                self.emit("(")?;
                self.expression(sub(0)?.as_ref())?;
                self.emit(&format!(" {k} "))?;
                self.expression(sub(1)?.as_ref())?;
                self.emit(")")?;
            }
            "is_null" | "is_not_null" | "not" => {
                self.emit("(")?;
                if k == "not" {
                    self.emit("NOT ")?;
                }
                self.expression(sub(0)?.as_ref())?;
                if k != "not" {
                    self.emit(if k == "is_null" {
                        " IS NULL"
                    } else {
                        " IS NOT NULL"
                    })?;
                }
                self.emit(")")?;
            }
            "cast_integer" => {
                self.emit("CAST(")?;
                self.expression(sub(0)?.as_ref())?;
                self.emit(if self.family == "postgres" {
                    " AS BIGINT)"
                } else {
                    " AS SIGNED)"
                })?;
            }
            "collate_binary" => {
                self.expression(sub(0)?.as_ref())?;
                self.emit(binary_collate(self.family))?;
            }
            "cast_text" => {
                self.emit("CAST(")?;
                self.expression(sub(0)?.as_ref())?;
                self.emit(text_suffix(self.family == "postgres"))?;
            }
            "case" => {
                self.emit("CASE WHEN ")?;
                self.expression(sub(0)?.as_ref())?;
                self.emit(" THEN ")?;
                self.expression(sub(1)?.as_ref())?;
                self.emit(" ELSE ")?;
                self.expression(sub(2)?.as_ref())?;
                self.emit(" END")?;
            }
            "scalar_query" | "exists" => {
                let Some(Arg::Query(query)) = a.first() else {
                    return Err(shape(k));
                };
                self.emit(if k == "scalar_query" { "(" } else { "EXISTS (" })?;
                self.query(query)?;
                self.emit(")")?;
            }
            "original_scalar" => {
                let (Some(Arg::Value(original)), Some(Arg::Str(alias))) = (a.first(), a.get(1))
                else {
                    return Err(shape(k));
                };
                let from = self.w.events.len();
                self.w.scalar(original, alias)?;
                self.original_uses(from, _parameters(original))?;
            }
            "original_count" => {
                let Some(Arg::Value(original)) = a.first() else {
                    return Err(shape(k));
                };
                let from = self.w.events.len();
                written_count(&mut self.w, original)?;
                self.original_uses(from, _parameters(original))?;
            }
            "original_aggregate" => {
                let [
                    Arg::Aggregate(column),
                    Arg::Str(alias),
                    Arg::Bool(coalesced),
                ] = a
                else {
                    return Err(shape(k));
                };
                let from = self.w.events.len();
                _aggregate_value(&mut self.w, column, alias, None, *coalesced)?;
                self.original_uses(from, aggregate_parameters(column))?;
            }
            "window" => self.window(a)?,
            "number" | "count" => {
                let [counted @ .., Arg::Exprs(partitions), Arg::Orders(orders)] = a else {
                    return Err(shape(k));
                };
                self.emit(if k == "number" {
                    "ROW_NUMBER("
                } else {
                    "COUNT("
                })?;
                for (i, _) in counted.iter().enumerate() {
                    self.expression(sub(i)?.as_ref())?;
                }
                self.emit(")")?;
                self.over(partitions, orders, false)?;
            }
            "guard_control" => {
                let Some(guards) = self.guards.filter(|_| a.len() == 1) else {
                    return Err(refused("GUARD_CONTROL_CONTEXT"));
                };
                let Arg::Control(control) = &a[0] else {
                    return Err(refused("GUARD_CONTROL_IDENTITY"));
                };
                let positions: Vec<usize> = (0..guards.controls.len())
                    .filter(|&i| Arc::ptr_eq(&guards.controls[i], control))
                    .collect();
                let [position] = positions[..] else {
                    return Err(refused("GUARD_CONTROL_IDENTITY"));
                };
                let postgres = self.family == "postgres";
                let index = if postgres {
                    self.page_base + position as i64 + 1
                } else {
                    self.next_index()
                };
                self.emit(&if postgres {
                    format!("CAST(${index} AS BIGINT)")
                } else {
                    "?".to_owned()
                })?;
                self.uses.push(ParameterUse {
                    domain: "guard".to_owned(),
                    owner: UseOwnerValue::Control(control.clone()),
                    index,
                    value: PyValue::Int(pyvalue::PyInt::from(control.value)),
                    original: None,
                });
            }
            "page" | "page_limit" => self.page(k, a)?,
            _ => return Err(refused("REFINEMENT_EXPRESSION_KIND")),
        }
        Ok(())
    }

    fn window(&mut self, a: &[Arg]) -> Result<(), Raised> {
        let (
            Some(Arg::Window(original)),
            Some(Arg::Str(alias)),
            Some(Arg::Exprs(partitions)),
            Some(Arg::Orders(orders)),
            Some(Arg::Bool(whole_frame)),
        ) = (a.first(), a.get(1), a.get(2), a.get(3), a.get(4))
        else {
            return Err(shape("window"));
        };
        let original: &WindowColumn = original;
        // The original's result cast: a MySQL rank or bucket is SIGNED.
        if original.result_cast.is_some() {
            self.emit("CAST(")?;
        }
        let spelling = SPELLING
            .iter()
            .find(|(name, _)| *name == original.function)
            .map(|(_, spelling)| *spelling)
            .ok_or_else(|| Raised::new("KeyError", &original.function))?;
        self.emit(&format!("{spelling}("))?;
        for (i, arg) in original.arguments.iter().enumerate() {
            if i > 0 {
                self.emit(", ")?;
            }
            if let Some(read) = &arg.read {
                self.expression(Some(&r#ref(alias, &read.name)))?;
            } else if let Some(literal) = &arg.literal {
                self.emit(literal)?;
            } else if let Some(parameter) = &arg.parameter {
                let from = self.w.events.len();
                let reference = Subject::from(&original.window.r#ref());
                (self.w).window_parameter(parameter, &arg.role, &reference)?;
                self.original_uses(from, vec![ParameterLeaf::Read(parameter.clone())])?;
            } else {
                return Err(refused("REFINEMENT_NATIVE_SQL"));
            }
        }
        self.emit(")")?;
        self.over(partitions, orders, *whole_frame)?;
        if let Some(cast) = &original.result_cast {
            self.emit(&format!(" AS {cast})"))?;
        }
        Ok(())
    }

    fn over(
        &mut self,
        partitions: &[Arc<Expr>],
        orders: &[Arc<Order>],
        whole_frame: bool,
    ) -> Result<(), Raised> {
        self.emit(" OVER (")?;
        if !partitions.is_empty() {
            self.emit("PARTITION BY ")?;
            self.exprs(partitions, ", ")?;
        }
        if !orders.is_empty() {
            if !partitions.is_empty() {
                self.emit(" ")?;
            }
            self.emit("ORDER BY ")?;
            self.orders(orders)?;
        }
        if whole_frame {
            self.emit(" ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING")?;
        }
        self.emit(")")
    }

    fn page(&mut self, k: &str, a: &[Arg]) -> Result<(), Raised> {
        let (Some(Arg::Int(index)), Some(Arg::Str(tag))) = (a.first(), a.get(1)) else {
            return Err(shape(k));
        };
        let bound = |i: usize| match a.get(i) {
            Some(Arg::Int(n)) => Some(*n),
            _ => None,
        };
        let (precision, scale) = (bound(2), bound(3));
        let raw = usize::try_from(*index)
            .ok()
            .and_then(|i| self.page_values.get(i))
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        let postgres = self.family == "postgres";
        let wire = match raw {
            PyValue::None => PyValue::None,
            _ if tag == "Decimal" => PyValue::Str(pyvalue::PyStr::from(py_str(raw)?.as_str())),
            PyValue::Bool(b) if !postgres && tag == "Bool" => {
                PyValue::Int(pyvalue::PyInt::from(i64::from(*b)))
            }
            _ => raw.clone(),
        };
        let server_index = if postgres {
            self.page_base + index + 1
        } else {
            self.next_index()
        };
        // Explicit casts type NULL and Decimal controls; original binding sites and their
        // domains remain owned by S04.
        let names: &[(&str, &str)] = if postgres {
            POSTGRES_TYPES
        } else {
            &[
                ("Int", "SIGNED"),
                ("Bool", "SIGNED"),
                ("Text", "CHAR CHARACTER SET utf8mb4"),
            ]
        };
        let mut cast = names
            .iter()
            .find(|(name, _)| name == tag)
            .map(|(_, cast)| (*cast).to_owned());
        if tag == "Decimal" && !postgres {
            let (Some(precision), Some(scale)) = (precision, scale) else {
                return Err(refused("REFINEMENT_PAGE_TYPE"));
            };
            if !(1..=65).contains(&precision) || !(0..=precision.min(30)).contains(&scale) {
                return Err(refused("REFINEMENT_PAGE_TYPE"));
            }
            cast = Some(format!("DECIMAL({precision},{scale})"));
        }
        let Some(cast) = cast else {
            return Err(refused("REFINEMENT_PAGE_TYPE"));
        };
        if k == "page_limit" && !postgres {
            self.emit("?")?;
        } else {
            self.emit("CAST(")?;
            self.emit(&if postgres {
                format!("${server_index}")
            } else {
                "?".to_owned()
            })?;
            self.emit(&format!(" AS {cast})"))?;
        }
        self.uses.push(ParameterUse {
            domain: "page".to_owned(),
            owner: UseOwnerValue::Index(*index),
            index: server_index,
            value: wire,
            original: None,
        });
        Ok(())
    }

    fn source(&mut self, value: Option<&Source>) -> Result<(), Raised> {
        match value {
            Some(Source::Relation(relation)) => {
                for (i, part) in relation.name.iter().enumerate() {
                    if i > 0 {
                        self.emit(".")?;
                    }
                    self.ident(part)?;
                }
                self.emit(" AS ")?;
                self.ident(&relation.alias)?;
            }
            Some(Source::Join(join)) => {
                if !["INNER", "CROSS", "LEFT", "RIGHT", "FULL"].contains(&join.kind.as_str()) {
                    return Err(refused("REFINEMENT_JOIN_KIND"));
                }
                self.emit("(")?;
                self.source(Some(&join.left))?;
                self.emit(&format!(" {} JOIN ", join.kind))?;
                self.source(Some(&join.right))?;
                if join.kind != "CROSS" {
                    self.emit(" ON ")?;
                    self.condition(join.condition.as_ref())?;
                }
                self.emit(")")?;
            }
            None => return Err(refused("REFINEMENT_RELATION")),
        }
        Ok(())
    }

    fn query(&mut self, value: &SelectOrSetQuery) -> Result<(), Raised> {
        let select = match value {
            SelectOrSetQuery::SetQuery(set) => {
                if !["UNION", "INTERSECT", "EXCEPT"].contains(&set.kind.as_str())
                    || !["ALL", "DISTINCT"].contains(&set.quantifier.as_str())
                {
                    return Err(refused("REFINEMENT_SET_KIND"));
                }
                self.emit("(")?;
                self.query(&set.left)?;
                self.needs.sets |= set.kind != "UNION";
                self.emit(&format!(") {} {} (", set.kind, set.quantifier))?;
                self.query(&set.right)?;
                return self.emit(")");
            }
            SelectOrSetQuery::Select(select) => select,
        };
        self.emit("SELECT ")?;
        self.select(select)
    }

    /// What follows the SELECT.
    fn select(&mut self, value: &Select) -> Result<(), Raised> {
        if value.distinct {
            self.emit("DISTINCT ")?;
        }
        for (i, (name, expression)) in value.columns.iter().enumerate() {
            if i > 0 {
                self.emit(", ")?;
            }
            self.expression(Some(expression))?;
            self.emit(" AS ")?;
            self.ident(name)?;
        }
        if value.source.is_some() || self.guards.is_none() {
            self.emit(" FROM ")?;
            self.source(value.source.as_ref())?;
        }
        if let Some(condition) = &value.r#where {
            self.emit(" WHERE ")?;
            self.condition(Some(condition))?;
        }
        if !value.groups.is_empty() {
            self.emit(" GROUP BY ")?;
            self.exprs(&value.groups, ", ")?;
        }
        if !value.orders.is_empty() {
            self.emit(" ORDER BY ")?;
            self.orders(&value.orders)?;
        }
        if let Some(limit) = &value.limit {
            self.emit(" LIMIT ")?;
            let limit = match limit {
                IntOrExpr::Expr(e) => e.clone(),
                IntOrExpr::Int(n) => integer(*n),
            };
            self.expression(Some(&limit))?;
        }
        if !matches!(value.offset, IntOrExpr::Int(0)) {
            self.emit(" OFFSET ")?;
            let offset = match &value.offset {
                // The one of a frame that a header parameter gives.
                IntOrExpr::Expr(e) if self.guards.is_some() || e.kind == "original_count" => {
                    e.clone()
                }
                // `integer(<an Expr>)` is no integer.
                IntOrExpr::Expr(e) => Expr::new("integer", vec![Arg::Expr(e.clone())]),
                IntOrExpr::Int(n) => integer(*n),
            };
            self.expression(Some(&offset))?;
        }
        Ok(())
    }
}

/// How a page opens the body of a CTE: as the artifact's own statement opens that unit, which it may
/// have PostgreSQL keep apart (`server_limits::cuts`), as a page reads its columns no less often.
pub fn body_open(rendered: &RenderedSQL, name: &str) -> String {
    let bodies = (rendered.events.iter()).filter(|event| event.role == "cte_body_open");
    let open = (bodies.enumerate()).find(|(unit, _)| name.ends_with(&format!("_unit{unit}")));
    let text = open.and_then(|(_, event)| {
        let start = usize::try_from(event.start).ok()?;
        let text = rendered.sql.get(start..usize::try_from(event.end).ok()?)?;
        std::str::from_utf8(text).ok()
    });
    // A page lists the columns of every CTE, and the bracket closes that list.
    format!("){}", text.unwrap_or(" AS (").trim_start_matches(')'))
}

/// The emitter's writer, for the values of `artifact`.
pub(crate) fn value_writer(artifact: &Artifact) -> _Writer<'_> {
    static NO_ARENA: LazyLock<Ast> = LazyLock::new(Ast::default);
    match artifact.fields() {
        ArtifactFields::Project(a) => _Writer::new(&a.arena, &a.request),
        // The compiled renderer reads no project arena.
        ArtifactFields::Compiled(a) => _Writer::compiled(&NO_ARENA, &a.request),
    }
}

/// `value_writer` for the relations of a page, whose sources are read as text; `in_order` as in
/// `write`.
pub(crate) fn page_writer(artifact: &Artifact, in_order: bool) -> _Writer<'_> {
    let mut w = value_writer(artifact);
    w.read_text_sources();
    w.in_order = in_order;
    w.read_page(statement_units(artifact));
    w
}

/// The writer of a whole statement and where the hint of a MySQL one goes. `as_emitted` writes
/// each `now()` read as the emitted SQL does, and says whether its SELECTs stand alone; `in_order` a test of a Float for zero as in a
/// statement that reads an index in order.
fn write<'a>(
    statement: &Statement,
    artifact: &'a Artifact,
    page_values: &'a [PyValue],
    guards: Option<&'a GuardStatement>,
    clock: Option<&'a PyValue>,
    as_emitted: Option<bool>,
    in_order: bool,
) -> Result<(Renderer<'a, 'a>, usize), Raised> {
    let fields = artifact.fields();
    let family = fields.family();
    if clock.is_some() && (guards.is_some() || family != "postgres") {
        // A guard statement and MySQL SQL never bind a statement time.
        return Err(refused("REFINEMENT_STATEMENT_CLOCK"));
    }
    let subject = match fields {
        ArtifactFields::Project(a) => Subject::from(&a.request.plan()?.scope),
        ArtifactFields::Compiled(_) => Subject::CompiledScope,
    };
    let original_arguments = artifact_arguments(artifact)?;
    let page_base = fields
        .parameter_uses()
        .iter()
        .map(|u| u.server_index)
        .max()
        .unwrap_or(0);
    let clock_index = page_base + page_values.len() as i64 + 1;
    let mut w = page_writer(artifact, in_order);
    if clock.is_some() && as_emitted.is_none() {
        w.clock_index = Some(clock_index);
    }
    if let Some(alone) = as_emitted {
        w.read_as_emitted(statement_units(artifact), alone);
    }
    let mut r = Renderer {
        w,
        subject,
        family,
        uses: Vec::new(),
        original_arguments,
        page_values,
        page_base,
        clock_index,
        clock,
        guards,
        needs: MysqlNeeds::default(),
    };
    if !statement.ctes.is_empty() {
        r.emit("WITH ")?;
        for (i, cte) in statement.ctes.iter().enumerate() {
            if i > 0 {
                r.emit(", ")?;
            }
            r.ident(&cte.name)?;
            r.emit(" (")?;
            for (j, column) in cte.columns.iter().enumerate() {
                if j > 0 {
                    r.emit(", ")?;
                }
                r.ident(column)?;
            }
            r.emit(&body_open(fields.rendered(), &cte.name))?;
            r.query(&cte.query)?;
            r.emit(")")?;
        }
        r.emit(" ")?;
    }
    r.emit("SELECT ")?;
    let hint_at = r.w.chunks.len();
    r.select(&statement.query)?;
    Ok((r, hint_at))
}

/// `statement` written with each `now()` read as in the emitted SQL, with each test of a Float for
/// zero as `in_order` says and each comparison as in a SELECT that is `alone` or not.
pub(crate) fn as_emitted(
    statement: &Statement,
    artifact: &Artifact,
    page_values: &[PyValue],
    clock: Option<&PyValue>,
    in_order: bool,
    alone: bool,
) -> Result<Text, Raised> {
    let (r, _) = write(
        statement,
        artifact,
        page_values,
        None,
        clock,
        Some(alone),
        in_order,
    )?;
    Ok(Text {
        sql: r.w.chunks,
        events: r.w.events,
        values: r.w.expression_ranges,
    })
}

/// py: `_project/project_refinement_rendering.py:193`
/// Render checked syntax with distinct original-slot and page-use domains; `clock` is the
/// statement time an R2 page binds at every `now()` read. As an emitted statement, one that reads
/// an index in order is written again with its tests of a Float for zero.
pub fn render(
    statement: &Arc<Statement>,
    artifact: &Artifact,
    page_values: &[PyValue],
    guards: Option<&GuardStatement>,
    clock: Option<&PyValue>,
) -> Result<NativeStatement, Raised> {
    let family = artifact.fields().family();
    let written = |in_order| {
        write(
            statement,
            artifact,
            page_values,
            guards,
            clock,
            None,
            in_order,
        )
    };
    let (mut r, mut hint_at) = written(false)?;
    if r.w.zero_tests && reads_in_order(&r.w.chunks) {
        (r, hint_at) = written(true)?;
    }
    if family == "mysql" {
        // The hint tells what the whole statement holds.
        let hint = format!("{} ", mysql_hint(r.needs.read_in(&r.w.chunks)));
        r.w.chunks.splice(hint_at..hint_at, hint.into_bytes());
    }
    let clock_uses = r.uses.iter().filter(|u| u.domain == "clock").count() as i64;
    if clock.is_some() && !(0 < r.w.clock_reads && r.w.clock_reads == clock_uses) {
        return Err(refused("REFINEMENT_STATEMENT_CLOCK"));
    }
    let uses: Vec<Arc<ParameterUse>> = r.uses.into_iter().map(Arc::new).collect();
    let arguments = if family == "postgres" {
        let mut by_index: BTreeMap<i64, &Arc<ParameterUse>> = BTreeMap::new();
        for r#use in &uses {
            let first = by_index.entry(r#use.index).or_insert(r#use);
            if first.domain != r#use.domain || first.owner != r#use.owner {
                return Err(refused("REFINEMENT_PARAMETER_COLLISION"));
            }
        }
        if !by_index.keys().copied().eq(1..=by_index.len() as i64) {
            return Err(refused("REFINEMENT_PARAMETER_GAP"));
        }
        by_index.values().map(|u| u.value.clone()).collect()
    } else {
        uses.iter().map(|u| u.value.clone()).collect()
    };
    let sql = if family == "mysql" {
        spaced(r.w.chunks)
    } else {
        r.w.chunks
    };
    if sql.len() as i64 > r.w.limit {
        return Err(Raised::new(SQLSizeLimit::CLASS, "SQL byte limit exceeded."));
    }
    Ok(NativeStatement {
        statement: statement.clone(),
        sql,
        uses,
        arguments,
    })
}
