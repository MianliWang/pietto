//! `pietto.lineage.v1` (Q16b): the column lineage of a checked program's tables and queries,
//! with value and row roles, in single files and projects.
//!
//! One builder serves both modes. It walks the authored text of each relation, as the parser
//! wrote it in either mode, and looks every name up in the scope that text declares (inputs,
//! lets, outputs, binders); the declarations a name may reach outside its relation come from
//! [`LineageFacts`], which each mode answers from its own check (a file's flat namespace, a
//! project module's bindings). A checked program names nothing ambiguously (PIE-S2329, the
//! ambiguous-field diagnostics), so a lookup that finds no candidate or more than one, or an
//! authored read the walk does not place, is a defect of this builder: the build fails with
//! [`Incomplete`], never with a partial document.
//!
//! A value or row names its leaf and the hops of its paths in the relation's own text, each path
//! ending with the hop into the table or query it reads; the path inside that relation is its own,
//! at the output the hop names, so every hop is reachable by reference. Paths of one read to one
//! leaf with one transform are one value with the hops of each, so the document grows with the
//! program, not with the number of paths through it.
//!
//! Emission needs only which source fields each output's value reads. The same walk answers
//! that alone ([`LineageBuilder::field_sets`]): each relation's sets are built once and shared by
//! its readers, so the work grows with the text and not with what lies upstream of it.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CallExpr, Definition, Expr, FieldValue, Id, JoinClause, LetRelationDef,
    NameOrDotted, NamedWindowDeclaration, Node, NodeId, NodeKind, RelationBody, SelectFrom,
    SelectItem, SetOperationBody, SetOperationKind, Span, ValuesBody, WindowSpec,
};
use pietto_diag::errors::SourceLocation;
use pietto_semantic::semantic::aggregates::{GROUP_TEST_AGGREGATE_NAMES, SEMANTIC_AGGREGATE_NAMES};
use pietto_semantic::semantic::relation_schemas::_projection_output_name;
use pyvalue::PyStr;

/// The document's format marker.
pub const FORMAT: &str = "pietto.lineage.v1";

/// Reasons of an `unknown` read target (Q12 words, layer `lineage`).
pub const TABLE_FUNCTION_FIELD_UNREPRESENTABLE: &str = "table_function_field_unrepresentable";
/// A field of an unnested collection element.
pub const COLLECTION_FIELD_UNREPRESENTABLE: &str = "collection_field_unrepresentable";
/// A name read from a table or query whose row the check does not know (it reads a source
/// without a shape) and that names none of its outputs.
pub const RELATION_FIELD_UNREPRESENTABLE: &str = "relation_field_unrepresentable";
/// The column an `in` test reads from a relation without exactly one known column (emission
/// refuses such a test; its lineage does not name a column).
pub const MEMBERSHIP_COLUMN_UNREPRESENTABLE: &str = "membership_column_unrepresentable";

/// The coordinates of a package.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Package {
    pub namespace: String,
    pub name: String,
    pub version: String,
}

/// Where a declaration is written: its module (project-relative, `None` in a single file) and
/// the package that declares it (`None` outside packages).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place {
    pub module: Option<PyStr>,
    pub package: Option<Arc<Package>>,
}

/// One source field a value or row role reaches.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Leaf {
    pub place: Place,
    pub source: String,
    pub field: String,
}

/// How a path passes from one relation text to a declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HopKind {
    Let,
    RelationLet,
    Upstream,
    Import,
    Package,
}

impl HopKind {
    pub fn value(self) -> &'static str {
        match self {
            Self::Let => "let",
            Self::RelationLet => "relation_let",
            Self::Upstream => "upstream",
            Self::Import => "import",
            Self::Package => "package",
        }
    }
}

/// One hop: where the path leaves the current text (an authored read, or for rows the clause
/// that introduces an input) and the let or relation it enters.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hop {
    pub kind: HopKind,
    pub name: String,
    pub place: Place,
    pub location: Arc<SourceLocation>,
    /// The authored read the hop passes, when it passes one.
    pub read: Option<NodeId>,
    /// The output of the table or query the hop enters that the path reads, whose `values` or
    /// `rows` go on with it; `None` for a row of that relation's own `rows`, and for a let's hop,
    /// whose path goes on in the same list.
    pub output: Option<String>,
}

/// How an output's value depends on a leaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transform {
    Identity,
    Rename,
    Computed,
    Aggregate,
    Window,
    Conditional,
    Literal,
}

impl Transform {
    pub fn value(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Rename => "rename",
            Self::Computed => "computed",
            Self::Aggregate => "aggregate",
            Self::Window => "window",
            Self::Conditional => "conditional",
            Self::Literal => "literal",
        }
    }

    /// Composition keeps the stronger dependency: a value read only to decide a branch never
    /// flows, an aggregate or window summarizes rows, anything else computes.
    fn rank(self) -> u8 {
        match self {
            Self::Identity | Self::Rename | Self::Literal => 0,
            Self::Computed => 1,
            Self::Window => 2,
            Self::Aggregate => 3,
            Self::Conditional => 4,
        }
    }
}

/// A row role: what a read decides about the rows of a relation or of one output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Join,
    Filter,
    Group,
    Having,
    Qualify,
    Distinct,
    Order,
    LimitOrder,
    Exists,
    In,
    SetBranch,
    WindowPartition,
    WindowOrder,
}

impl Role {
    pub fn value(self) -> &'static str {
        match self {
            Self::Join => "join",
            Self::Filter => "filter",
            Self::Group => "group",
            Self::Having => "having",
            Self::Qualify => "qualify",
            Self::Distinct => "distinct",
            Self::Order => "order",
            Self::LimitOrder => "limit_order",
            Self::Exists => "exists",
            Self::In => "in",
            Self::SetBranch => "set_branch",
            Self::WindowPartition => "window_partition",
            Self::WindowOrder => "window_order",
        }
    }
}

/// A relationship a JOIN predicate calls.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Relationship {
    pub place: Place,
    pub name: String,
}

/// One leaf of an output's value; `leaf` is `None` only for a value that reads no field.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Value {
    pub leaf: Option<Arc<Leaf>>,
    pub transform: Transform,
    pub function: Option<String>,
    pub hops: Vec<Hop>,
    /// The authored read where the path starts, or the output for a value without a leaf.
    pub location: Arc<SourceLocation>,
}

/// One leaf a row role reads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    pub role: Role,
    pub leaf: Arc<Leaf>,
    pub hops: Vec<Hop>,
    /// Where the role is authored: the read, or the clause for `distinct` and `set_branch`.
    pub location: Arc<SourceLocation>,
    /// For `join`: the authored kind and the relationship whose body holds the read.
    pub join: Option<(String, Option<Arc<Relationship>>)>,
    /// Which read of a relationship's body this is, from 1 (0 for any other row): the body's
    /// reads all sit at the call, and each is a read of its own.
    occurrence: u32,
}

/// What one authored read names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Source(Arc<Leaf>),
    Relation {
        place: Place,
        relation: String,
        output: String,
    },
    Let(String),
    Parameter(String),
    Unknown(&'static str),
}

/// One authored read occurrence; its id is its position in [`Relation::reads`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Read {
    pub node: NodeId,
    pub location: Arc<SourceLocation>,
    pub target: Target,
}

/// A set of source fields, each by its number ([`FieldSets::number`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FieldSet(Vec<u64>);

impl FieldSet {
    pub fn insert(&mut self, number: usize) {
        let (word, bit) = (number / 64, number % 64);
        if self.0.len() <= word {
            self.0.resize(word + 1, 0);
        }
        if let Some(found) = self.0.get_mut(word) {
            *found |= 1 << bit;
        }
    }

    pub fn extend(&mut self, other: &Self) {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        for (into, from) in self.0.iter_mut().zip(&other.0) {
            *into |= from;
        }
    }
}

/// A source field: its module (`None` in a single file), source and name.
pub type Field = (Option<PyStr>, String, String);

/// What a builder of field sets built ([`LineageBuilder::field_sets`]).
#[derive(Default)]
pub struct FieldSets {
    built: HashMap<NodeId, Arc<Relation>>,
    numbers: HashMap<Field, usize>,
}

impl FieldSets {
    /// The number of a field that some built relation reads.
    pub fn number(&self, field: &Field) -> Option<usize> {
        self.numbers.get(field).copied()
    }
}

/// One output column, in select order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Output {
    /// `None` for a computed item without an alias (PIE-S2304), which no reader can name.
    pub name: Option<String>,
    pub location: Arc<SourceLocation>,
    pub values: Vec<Value>,
    pub rows: Vec<Row>,
    /// In a builder of field sets, which names no field in `values` and `rows`: the fields of the
    /// value.
    pub fields: FieldSet,
}

/// The lineage of one table or query (or, internally, of one relation let).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub place: Place,
    pub kind: String,
    pub name: String,
    pub location: Arc<SourceLocation>,
    pub reads: Vec<Read>,
    pub outputs: Vec<Output>,
    pub rows: Vec<Row>,
    /// Whether the check does not know its row: it reads a source without a shape (or such a
    /// relation), so a reader may name a column none of its outputs names.
    pub open: bool,
    /// Each named output's position.
    names: HashMap<String, usize>,
}

impl Relation {
    /// The output `name`; a checked relation names each output once.
    fn output(&self, name: &str) -> Option<&Output> {
        self.outputs.get(*self.names.get(name)?)
    }
}

/// Each named output's position ([`Relation::output`]).
fn named(outputs: &[Output]) -> HashMap<String, usize> {
    (outputs.iter().enumerate())
        .filter_map(|(position, output)| Some((output.name.clone()?, position)))
        .collect()
}

/// A defect of this builder (`internal_lineage_incomplete`): what it could not place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incomplete(pub String);

type Built<T> = Result<T, Incomplete>;

fn incomplete<T>(ast: &Ast, node: NodeId, what: &str) -> Built<T> {
    let at = ast
        .node(node)
        .span()
        .map(|span| format!(" at {}:{}", span.line, span.column))
        .unwrap_or_default();
    Err(Incomplete(format!("{what}{at}")))
}

/// The namespaces a relation's text reaches outside itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    Relation,
    Relationship,
    Function,
    Enum,
    Constant,
}

/// A declaration a name resolves to, and where it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub node: NodeId,
    pub place: Place,
}

/// The name resolutions of one check, as its mode made them.
pub trait LineageFacts {
    /// The declaration `name`, written in `module`, names in `namespace`, local or imported.
    fn lookup(&self, module: &Place, namespace: Namespace, name: &str) -> Option<Found>;
    /// The fields of the source declared at `source`, in declaration order; `None` for a source
    /// without a shape.
    fn source_fields(&self, source: &Found) -> Option<Arc<IndexSet<String>>>;
}

fn span_of(ast: &Ast, node: NodeId) -> Option<&Span> {
    ast.node(node).span()
}

fn location_of(ast: &Ast, node: NodeId, place: &Place) -> Arc<SourceLocation> {
    match span_of(ast, node) {
        Some(span) => Arc::new(SourceLocation::new(
            span.path
                .as_deref()
                .cloned()
                .or_else(|| place.module.clone()),
            i64::from(span.line),
            i64::from(span.column),
            Some(i64::from(span.end_line)),
            Some(i64::from(span.end_column)),
        )),
        None => Arc::new(SourceLocation::new(place.module.clone(), 0, 0, None, None)),
    }
}

fn start(ast: &Ast, node: NodeId) -> (u32, u32) {
    span_of(ast, node).map_or((0, 0), |span| (span.line, span.column))
}

fn authored(ast: &Ast, node: NodeId) -> bool {
    span_of(ast, node).is_some_and(|span| span.occurrence == 0)
}

/// The node kinds a census counts as possible reads.
fn census_kind(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::NameExpr
            | NodeKind::DottedNameExpr
            | NodeKind::ParameterRefExpr
            | NodeKind::CapturedFieldExpr
            | NodeKind::RelationScalarExpr
            | NodeKind::RelationMembershipExpr
    )
}

/// Every authored name-like node under `root`, in source order.
fn census(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    fn visit(ast: &Ast, value: &FieldValue, out: &mut Vec<NodeId>) {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => {
                if census_kind(ast.kind(*raw)) && authored(ast, *raw) {
                    out.push(*raw);
                }
                for (_, field) in ast.fields(*raw) {
                    visit(ast, &field, out);
                }
            }
            FieldValue::Tuple(items) => items.iter().for_each(|item| visit(ast, item, out)),
        }
    }
    let mut out = Vec::new();
    visit(ast, &FieldValue::Node(root), &mut out);
    out.sort_by_key(|node| {
        span_of(ast, *node).map(|span| (span.line, span.column, span.end_line, span.end_column))
    });
    out.dedup();
    out
}

/// What a relation input reads.
#[derive(Clone, Debug)]
enum Origin {
    /// `fields` is `None` for a source without a shape, whose every field name is accepted.
    Source {
        leaf: Place,
        source: String,
        fields: Option<Arc<IndexSet<String>>>,
    },
    Relation {
        hop: HopKind,
        name: String,
        place: Place,
        relation: Arc<Relation>,
    },
    /// An input whose fields reach no source field: a table function's one column, which its
    /// binding names, or the fields of an Unnest element (`None`: every name is accepted).
    Unknown {
        reason: &'static str,
        fields: Option<Arc<IndexSet<String>>>,
    },
}

impl Origin {
    /// Whether the input has the field: `Some` for a known schema, `None` for an unknown one.
    fn has_field(&self, name: &str) -> Option<bool> {
        match self {
            Self::Source {
                fields: Some(fields),
                ..
            }
            | Self::Unknown {
                fields: Some(fields),
                ..
            } => Some(fields.contains(name)),
            Self::Relation { relation, .. } => {
                let named = relation.names.contains_key(name);
                (named || !relation.open).then_some(named)
            }
            Self::Source { fields: None, .. } | Self::Unknown { fields: None, .. } => None,
        }
    }

    /// Whether the check knows no row of the input ([`Relation::open`]).
    fn open(&self) -> bool {
        match self {
            Self::Source { fields, .. } => fields.is_none(),
            Self::Relation { relation, .. } => relation.open,
            Self::Unknown { .. } => false,
        }
    }
}

/// One row input in scope.
#[derive(Clone, Debug)]
struct Input {
    binding: String,
    origin: Arc<Origin>,
    /// Where the input is introduced; a read before it cannot see it.
    from: (u32, u32),
}

/// A name a read resolved to.
#[derive(Clone, Debug)]
enum Res {
    NotRead,
    Field {
        input: Arc<Input>,
        field: String,
    },
    Let(usize),
    Output(usize),
    Parameter(String),
    /// A read whose origin is no source field and no input field (an `unknown` target).
    Unknown(&'static str),
}

/// The flows an expression yields.
#[derive(Clone, Debug, Default)]
struct Eval {
    values: Vec<Flow>,
    rows: Vec<Flow>,
    /// A read whose origin cannot be attributed (an `unknown` target).
    unknown: bool,
    /// In a builder of field sets, in place of `values` and `rows`: the fields of the values.
    fields: FieldSet,
}

impl Eval {
    fn extend(&mut self, other: Self) {
        self.values.extend(other.values);
        self.rows.extend(other.rows);
        self.unknown |= other.unknown;
        self.fields.extend(&other.fields);
    }

    /// Each flow once ([`merged`]).
    fn merged(mut self) -> Self {
        self.values = merged(self.values);
        self.rows = merged(self.rows);
        self
    }
}

/// One leaf reached by an expression, with what the path did to it. `leaf` is `None` for the
/// value of an aggregate or window call that reads no field (`count()`), which keeps its
/// function along the path.
#[derive(Clone, Debug)]
struct Flow {
    leaf: Option<Arc<Leaf>>,
    transform: Transform,
    function: Option<String>,
    hops: Vec<Hop>,
    location: Arc<SourceLocation>,
    role: Option<Role>,
    relationship: Option<Arc<Relationship>>,
    /// [`Row::occurrence`].
    occurrence: u32,
}

type Context = (Transform, Option<String>);

fn compose(outer: &Context, inner: &Context) -> Context {
    if inner.0.rank() > outer.0.rank() {
        inner.clone()
    } else {
        outer.clone()
    }
}

/// What `context` makes of a flow: the stronger dependency, for a flow that reads a field; a
/// flow that reads none keeps its aggregate or window function unless another aggregate or
/// window summarizes it.
fn composed(context: &Context, flow: &Flow) -> Context {
    let own = (flow.transform, flow.function.clone());
    if flow.leaf.is_some() || matches!(context.0, Transform::Aggregate | Transform::Window) {
        compose(context, &own)
    } else {
        own
    }
}

/// Items of one key are one item whose hops are those of each, each once, in first-seen order:
/// a let read twice by another let, a def that uses a parameter twice, a relation read along two
/// paths or a set operand read twice never multiplies a value, flow or row.
fn united<T, K: Eq + std::hash::Hash>(
    items: impl IntoIterator<Item = T>,
    key: impl Fn(&T) -> K,
    hops: impl Fn(&mut T) -> &mut Vec<Hop>,
) -> Vec<T> {
    let mut out: Vec<(T, HashSet<Hop>)> = Vec::new();
    let mut index: HashMap<K, usize> = HashMap::new();
    for mut item in items {
        let found = key(&item);
        match index
            .get(&found)
            .and_then(|position| out.get_mut(*position))
        {
            Some((into, seen)) => {
                for hop in std::mem::take(hops(&mut item)) {
                    if seen.insert(hop.clone()) {
                        hops(into).push(hop);
                    }
                }
            }
            None => {
                index.insert(found, out.len());
                let seen = hops(&mut item).iter().cloned().collect();
                out.push((item, seen));
            }
        }
    }
    out.into_iter().map(|(item, _)| item).collect()
}

/// The flows that reach one read from elsewhere (a let, an output, another relation, a def's
/// body): one per leaf, transform, function and role ([`united`]).
fn merged(flows: Vec<Flow>) -> Vec<Flow> {
    united(
        flows,
        |flow| {
            (
                flow.leaf.clone(),
                flow.transform,
                flow.function.clone(),
                Arc::clone(&flow.location),
                flow.role,
                flow.relationship.clone(),
                flow.occurrence,
            )
        },
        |flow| &mut flow.hops,
    )
}

/// One row per role, leaf, place, JOIN, body read and first hop (the clause that introduces
/// the input, whichever of its outputs the row reads) ([`united`]).
fn rows_united(rows: impl IntoIterator<Item = Row>) -> Vec<Row> {
    united(
        rows,
        |row| {
            (
                row.role,
                Arc::clone(&row.leaf),
                Arc::clone(&row.location),
                row.join.clone(),
                row.hops.first().map(|hop| Hop {
                    output: None,
                    ..hop.clone()
                }),
                row.occurrence,
            )
        },
        |row| &mut row.hops,
    )
}

/// Rows an input carries in ([`propagated`]), each once ([`rows_united`]).
fn carried(rows: &[Row], entry: &Hop, role: Option<Role>, relation: bool) -> Vec<Row> {
    rows_united(propagated(rows, entry, role, relation))
}

/// A value let: its name, the start of its declaration and its flows.
#[derive(Clone, Debug)]
struct Let {
    name: String,
    from: (u32, u32),
    eval: Eval,
}

/// The reads of one relation text (a top-level relation with its relation lets).
#[derive(Default)]
struct Registry {
    resolved: HashMap<NodeId, Res>,
    reads: Vec<Read>,
    skipped: HashSet<NodeId>,
    locals: HashMap<NodeId, Arc<Relation>>,
}

/// The lineage builder: one per check, shared by the relations of one document.
pub struct LineageBuilder<'a> {
    ast: &'a Ast,
    facts: &'a dyn LineageFacts,
    memo: HashMap<NodeId, Arc<Relation>>,
    active: Vec<NodeId>,
    /// Every built read's id within its relation.
    ids: HashMap<NodeId, i64>,
    /// In a builder of field sets: the number of each source field read so far.
    numbers: Option<HashMap<Field, usize>>,
}

/// A relation body's view of the select clauses of a TableDef, QueryDef or SelectBody.
struct Select<'s> {
    from: SelectFrom,
    naming: &'s [Id<pietto_ast::ast_nodes::QueryLetDeclaration>],
    joins: &'s [Id<JoinClause>],
    join_filters: &'s [Id<pietto_ast::ast_nodes::JoinFilterClause>],
    let_clause: Option<Id<pietto_ast::ast_nodes::LetClause>>,
    where_clause: Option<Id<pietto_ast::ast_nodes::WhereClause>>,
    group_by: Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
    select_items: &'s [Id<SelectItem>],
    named_windows: &'s [Id<NamedWindowDeclaration>],
    satisfying: Option<Id<pietto_ast::ast_nodes::SatisfyingClause>>,
    qualify: Option<Id<pietto_ast::ast_nodes::QualifyClause>>,
    order_by: Option<Id<pietto_ast::ast_nodes::OrderByClause>>,
    limit: Option<Id<pietto_ast::ast_nodes::LimitClause>>,
    distinct: Option<Id<pietto_ast::ast_nodes::DistinctClause>>,
}

macro_rules! select_of {
    ($node:expr, $from:expr) => {
        Select {
            from: $from,
            naming: &$node.naming_declarations,
            joins: &$node.join_clauses,
            join_filters: &$node.join_filters,
            let_clause: $node.let_clause,
            where_clause: $node.where_clause,
            group_by: $node.group_by_clause,
            select_items: &$node.select_items,
            named_windows: &$node.named_windows,
            satisfying: $node.satisfying_clause,
            qualify: $node.qualify_clause,
            order_by: $node.order_by_clause,
            limit: $node.limit_clause,
            distinct: $node.distinct_clause,
        }
    };
}

/// The text a relation's body is part of: the relation lets it may read and, inside a let,
/// the inputs its captures name.
#[derive(Clone, Default)]
struct Enclosing {
    lets: Vec<(String, Id<LetRelationDef>)>,
    captures: Vec<Arc<Input>>,
    /// A project module's table or query of the block form (relation lets, parameters or a block
    /// body), body and relation lets alike: its check inlines defs before it lowers the block and
    /// keeps no call there for a relationship (`check.rs` `_finish_selected_input`;
    /// `deferred_row_calls` reads tables and queries only), so a def takes every call of its name.
    defs_first: bool,
}

impl<'a> LineageBuilder<'a> {
    pub fn new(ast: &'a Ast, facts: &'a dyn LineageFacts) -> Self {
        Self {
            ast,
            facts,
            memo: HashMap::new(),
            active: Vec::new(),
            ids: HashMap::new(),
            numbers: None,
        }
    }

    /// A builder of each output's [`Output::fields`] and of no read, value or row, which keeps
    /// what an earlier one built over the same text ([`Self::into_field_sets`]).
    pub fn field_sets(ast: &'a Ast, facts: &'a dyn LineageFacts, kept: FieldSets) -> Self {
        Self {
            memo: kept.built,
            numbers: Some(kept.numbers),
            ..Self::new(ast, facts)
        }
    }

    pub fn into_field_sets(self) -> FieldSets {
        FieldSets {
            built: self.memo,
            numbers: self.numbers.unwrap_or_default(),
        }
    }

    /// Each built read's id within its relation.
    pub fn ids(&self) -> HashMap<NodeId, i64> {
        self.ids.clone()
    }

    /// The lineage of the top-level table or query declared at `definition` in `place`.
    ///
    /// # Errors
    /// [`Incomplete`] when a read cannot be placed.
    pub fn relation(&mut self, definition: NodeId, place: &Place) -> Built<Arc<Relation>> {
        if let Some(found) = self.memo.get(&definition) {
            return Ok(Arc::clone(found));
        }
        if self.active.contains(&definition) {
            return incomplete(self.ast, definition, "a relation that reads itself");
        }
        self.active.push(definition);
        let built = self.top_level(definition, place);
        self.active.pop();
        let relation = Arc::new(built?);
        self.memo.insert(definition, Arc::clone(&relation));
        Ok(relation)
    }

    fn top_level(&mut self, definition: NodeId, place: &Place) -> Built<Relation> {
        let ast = self.ast;
        let mut registry = Registry::default();
        let location = location_of(ast, definition, place);
        let (kind, name, (outputs, rows, open)) = match ast.node(definition) {
            Node::TableDef(node) => {
                let select = select_of!(node, SelectFrom::FromClause(node.from_clause));
                let walked = self.select(
                    &select,
                    place,
                    &node.name,
                    &Enclosing::default(),
                    &mut registry,
                )?;
                ("table".to_owned(), node.name.clone(), walked)
            }
            Node::QueryDef(node) => {
                let select = select_of!(node, SelectFrom::FromClause(node.from_clause));
                let walked = self.select(
                    &select,
                    place,
                    &node.name,
                    &Enclosing::default(),
                    &mut registry,
                )?;
                ("query".to_owned(), node.name.clone(), walked)
            }
            Node::BlockRelationDef(node) => {
                let enclosing = Enclosing {
                    lets: node
                        .let_relations
                        .iter()
                        .map(|item| (ast.get(*item).name.clone(), *item))
                        .collect(),
                    captures: Vec::new(),
                    defs_first: place.module.is_some(),
                };
                let walked = self.body(node.body, place, &node.name, &enclosing, &mut registry)?;
                (node.kind.value().to_owned(), node.name.clone(), walked)
            }
            Node::SetRelationDef(node) => {
                let walked =
                    self.set_operation(node.body, place, &Enclosing::default(), &mut registry)?;
                (node.kind.value().to_owned(), node.name.clone(), walked)
            }
            _ => return incomplete(ast, definition, "a relation of an unknown kind"),
        };
        let mut relation = Relation {
            place: place.clone(),
            kind,
            name,
            location,
            reads: Vec::new(),
            names: named(&outputs),
            outputs,
            rows,
            open,
        };
        if self.numbers.is_some() {
            return Ok(relation);
        }
        // The census: every authored name-like node of the text is a read the walk placed
        // exactly once, or a name the walk saw that reads no value.
        let mut placed: HashMap<NodeId, &Read> = HashMap::new();
        for read in &registry.reads {
            if placed.insert(read.node, read).is_some() {
                return incomplete(ast, read.node, "a read placed twice");
            }
        }
        for node in census(ast, definition) {
            match placed.remove(&node) {
                Some(read) => relation.reads.push(read.clone()),
                None if registry.skipped.contains(&node) => {}
                None => return incomplete(ast, node, "an authored read the walk did not place"),
            }
        }
        if let Some(node) = placed.keys().next() {
            return incomplete(ast, *node, "a read outside the relation's text");
        }
        for (id, read) in relation.reads.iter().enumerate() {
            self.ids.insert(read.node, id as i64);
        }
        Ok(relation)
    }

    fn body(
        &mut self,
        body: RelationBody,
        place: &Place,
        name: &str,
        enclosing: &Enclosing,
        registry: &mut Registry,
    ) -> Built<Walked> {
        match body {
            RelationBody::SelectBody(id) => {
                let node = self.ast.get(id);
                let select = select_of!(node, node.from_clause);
                self.select(&select, place, name, enclosing, registry)
            }
            RelationBody::SetOperationBody(id) => {
                self.set_operation(id, place, enclosing, registry)
            }
            RelationBody::ValuesBody(id) => Ok((
                self.values(id, place, name, enclosing, registry)?,
                Vec::new(),
                false,
            )),
        }
    }

    /// Typed VALUES: each column a literal; a row may read a parameter.
    fn values(
        &mut self,
        body: Id<ValuesBody>,
        place: &Place,
        name: &str,
        enclosing: &Enclosing,
        registry: &mut Registry,
    ) -> Built<Vec<Output>> {
        let ast = self.ast;
        let mut cx = Cx::new(place, name, enclosing);
        for row in &ast.get(body).rows {
            for value in ast.get(*row).values.clone() {
                self.eval(&mut cx, value, &CONTEXT, registry)?;
            }
        }
        Ok(ast
            .get(body)
            .columns
            .iter()
            .map(|column| {
                let location = location_of(ast, column.raw(), place);
                Output {
                    name: Some(ast.get(*column).name.clone()),
                    values: vec![Value {
                        leaf: None,
                        transform: Transform::Literal,
                        function: None,
                        hops: Vec::new(),
                        location: Arc::clone(&location),
                    }],
                    location,
                    rows: Vec::new(),
                    fields: FieldSet::default(),
                }
            })
            .collect())
    }

    /// The relation a relation name written in `place` reads, as an input origin.
    fn origin(
        &mut self,
        name: &str,
        at: NodeId,
        place: &Place,
        enclosing: &Enclosing,
        reader: &[Arc<Input>],
        registry: &mut Registry,
    ) -> Built<Arc<Origin>> {
        let ast = self.ast;
        if let Some((_, local)) = enclosing.lets.iter().find(|(local, _)| local == name) {
            let local = *local;
            if let Some(built) = registry.locals.get(&local.raw()) {
                return Ok(Arc::new(Origin::Relation {
                    hop: HopKind::RelationLet,
                    name: name.to_owned(),
                    place: place.clone(),
                    relation: Arc::clone(built),
                }));
            }
            let node = ast.get(local);
            if self.active.contains(&local.raw()) {
                return incomplete(ast, local.raw(), "a relation let that reads itself");
            }
            self.active.push(local.raw());
            // A let's captures name the inputs of the body that reads it.
            let inner = Enclosing {
                lets: enclosing.lets.clone(),
                captures: reader.to_vec(),
                defs_first: enclosing.defs_first,
            };
            let built = self.body(node.body, place, &node.name, &inner, registry);
            self.active.pop();
            let (outputs, rows, open) = built?;
            let relation = Arc::new(Relation {
                place: place.clone(),
                kind: "let".to_owned(),
                name: node.name.clone(),
                location: location_of(ast, local.raw(), place),
                reads: Vec::new(),
                names: named(&outputs),
                outputs,
                rows,
                open,
            });
            registry.locals.insert(local.raw(), Arc::clone(&relation));
            return Ok(Arc::new(Origin::Relation {
                hop: HopKind::RelationLet,
                name: name.to_owned(),
                place: place.clone(),
                relation,
            }));
        }
        let Some(found) = self.facts.lookup(place, Namespace::Relation, name) else {
            return incomplete(ast, at, &format!("an unresolved relation {name}"));
        };
        if let Node::SourceDef(source) = ast.node(found.node) {
            return Ok(Arc::new(Origin::Source {
                leaf: found.place.clone(),
                source: source.name.clone(),
                fields: self.facts.source_fields(&found),
            }));
        }
        let declared = ast
            .node(found.node)
            .text_field("name")
            .unwrap_or(name)
            .to_owned();
        let relation = self.relation(found.node, &found.place)?;
        let hop = if found.place.package != place.package {
            HopKind::Package
        } else if found.place.module != place.module {
            HopKind::Import
        } else {
            HopKind::Upstream
        };
        Ok(Arc::new(Origin::Relation {
            hop,
            name: declared,
            place: found.place,
            relation,
        }))
    }

    fn set_operation(
        &mut self,
        body: Id<SetOperationBody>,
        place: &Place,
        enclosing: &Enclosing,
        registry: &mut Registry,
    ) -> Built<Walked> {
        let ast = self.ast;
        let mut outputs: Vec<Output> = Vec::new();
        let mut rows = Vec::new();
        let mut open = false;
        let except = ast.get(body).kind == SetOperationKind::Except;
        for (branch, operand) in ast.get(body).operands.iter().enumerate() {
            // EXCEPT keeps rows of its first operand: the others give no value.
            let flows = !except || branch == 0;
            let name = ast.get(*operand).relation_name.clone();
            let origin = self.origin(&name, operand.raw(), place, enclosing, &[], registry)?;
            let clause = location_of(ast, operand.raw(), place);
            if let Origin::Source { fields: None, .. } = &*origin {
                // A source without a shape: its columns, and so the operation's row, are unknown.
                open = true;
                continue;
            }
            if self.numbers.is_some() {
                open |= origin.open();
                for (position, (name, fields)) in self.columns(&origin).into_iter().enumerate() {
                    if outputs.len() <= position {
                        outputs.push(Output {
                            name,
                            location: Arc::clone(&clause),
                            values: Vec::new(),
                            rows: Vec::new(),
                            fields: FieldSet::default(),
                        });
                    }
                    if flows && let Some(merged) = outputs.get_mut(position) {
                        merged.fields.extend(&fields);
                    }
                }
                continue;
            }
            if let Origin::Source {
                leaf,
                source,
                fields: Some(fields),
            } = &*origin
            {
                for (position, field) in fields.iter().enumerate() {
                    let leaf = Arc::new(Leaf {
                        place: leaf.clone(),
                        source: source.clone(),
                        field: field.clone(),
                    });
                    if outputs.len() <= position {
                        outputs.push(Output {
                            name: Some(field.clone()),
                            location: Arc::clone(&clause),
                            values: Vec::new(),
                            rows: Vec::new(),
                            fields: FieldSet::default(),
                        });
                    }
                    rows.push(Row {
                        role: Role::SetBranch,
                        leaf: Arc::clone(&leaf),
                        hops: Vec::new(),
                        location: Arc::clone(&clause),
                        join: None,
                        occurrence: 0,
                    });
                    if flows && let Some(merged) = outputs.get_mut(position) {
                        merged.values.push(Value {
                            transform: if merged.name.as_deref() == Some(field) {
                                Transform::Identity
                            } else {
                                Transform::Rename
                            },
                            leaf: Some(leaf),
                            function: None,
                            hops: Vec::new(),
                            location: Arc::clone(&clause),
                        });
                    }
                }
                continue;
            }
            let Origin::Relation {
                hop,
                name,
                place: target,
                relation,
            } = &*origin
            else {
                return incomplete(ast, operand.raw(), "a set operand of unknown columns");
            };
            let entry = Hop {
                kind: *hop,
                name: name.clone(),
                place: target.clone(),
                location: Arc::clone(&clause),
                read: None,
                output: None,
            };
            open |= relation.open;
            rows.extend(carried(&relation.rows, &entry, None, true));
            for (position, output) in relation.outputs.iter().enumerate() {
                if outputs.len() <= position {
                    outputs.push(Output {
                        name: output.name.clone(),
                        location: Arc::clone(&clause),
                        values: Vec::new(),
                        rows: Vec::new(),
                        fields: FieldSet::default(),
                    });
                }
                let reading = at_output(&entry, output.name.as_ref());
                for value in &output.values {
                    let Some(leaf) = &value.leaf else { continue };
                    rows.push(Row {
                        role: Role::SetBranch,
                        leaf: Arc::clone(leaf),
                        hops: prepend(&reading, &value.hops),
                        location: Arc::clone(&clause),
                        join: None,
                        occurrence: 0,
                    });
                }
                let own = carried(&output.rows, &reading, None, false);
                if !flows {
                    rows.extend(own);
                } else if let Some(merged) = outputs.get_mut(position) {
                    // A column's values start at the operand that introduces them.
                    merged
                        .values
                        .extend(output.values.iter().map(|value| Value {
                            hops: prepend(&reading, &value.hops),
                            location: Arc::clone(&clause),
                            ..value.clone()
                        }));
                    merged.rows.extend(own);
                }
            }
        }
        for output in &mut outputs {
            let values = united(
                std::mem::take(&mut output.values),
                |value| {
                    (
                        value.leaf.clone(),
                        value.transform,
                        value.function.clone(),
                        Arc::clone(&value.location),
                    )
                },
                |value| &mut value.hops,
            );
            output.values = operation_values(values);
        }
        Ok((outputs, rows_united(rows), open))
    }

    #[allow(clippy::too_many_lines)] // one clause after another, in source order
    fn select(
        &mut self,
        select: &Select<'_>,
        place: &Place,
        name: &str,
        enclosing: &Enclosing,
        registry: &mut Registry,
    ) -> Built<Walked> {
        let ast = self.ast;
        let mut cx = Cx::new(place, name, enclosing);
        cx.grouped = select.group_by.is_some();
        let mut rows: Vec<Row> = Vec::new();
        // A name for a relation (`let o = orders`) reads nothing and may precede FROM; then
        // FROM; then the value lets, JOINs and the WHEREs between them, in source order (the
        // generated layers of a recursive let carry no source order of their own).
        let mut steps: Vec<(NodeId, Step)> = Vec::new();
        for id in select.naming {
            let node = ast.get(*id);
            if let Expr::NameExpr(target) = node.expression
                && self.names_relation(&cx, &ast.get(target).name, start(ast, id.raw()))
            {
                registry.skipped.insert(target.raw());
                let relation = ast.get(target).name.clone();
                // `let buyer = c` over `let c = customers` names the input `c` names.
                let naming = cx
                    .naming
                    .iter()
                    .rev()
                    .find(|(local, _)| *local == relation)
                    .map_or(Naming::Relation(relation), |(_, naming)| naming.clone());
                cx.naming.push((node.name.clone(), naming));
            } else {
                steps.push((id.raw(), Step::Naming(*id)));
            }
        }
        steps.extend(select.joins.iter().map(|id| (id.raw(), Step::Join(*id))));
        steps.extend(
            select
                .join_filters
                .iter()
                .map(|id| (id.raw(), Step::Filter(ast.get(*id).expression))),
        );
        steps.sort_by_key(|(node, _)| start(ast, *node));
        let ordered =
            std::iter::once(Step::From(select.from)).chain(steps.into_iter().map(|(_, step)| step));
        for step in ordered {
            match step {
                Step::From(SelectFrom::FromClause(from)) => {
                    let source = ast.get(from).source_name.clone();
                    let binding = ast
                        .get(from)
                        .binding_name
                        .clone()
                        .unwrap_or_else(|| source.clone());
                    let origin = self.input_origin(&mut cx, &source, from.raw(), registry)?;
                    self.add_input(
                        &mut cx,
                        &mut rows,
                        binding,
                        origin,
                        from.raw(),
                        (0, 0),
                        None,
                    );
                }
                Step::From(SelectFrom::TableFunctionFromClause(from)) => {
                    let node = ast.get(from);
                    // The call's arguments are read in the outer scope (constants, parameters).
                    let call = node.call;
                    self.skip_callee(call, registry);
                    for argument in ast.get(call).arguments.clone() {
                        self.eval(&mut cx, argument, &(Transform::Computed, None), registry)?;
                    }
                    // Its one column is named as its binding.
                    let binding = node.binding_name.clone();
                    let origin = Arc::new(Origin::Unknown {
                        reason: TABLE_FUNCTION_FIELD_UNREPRESENTABLE,
                        fields: Some(Arc::new(IndexSet::from([binding.clone()]))),
                    });
                    self.add_input(
                        &mut cx,
                        &mut rows,
                        binding,
                        origin,
                        from.raw(),
                        (0, 0),
                        None,
                    );
                }
                Step::Naming(id) => {
                    let node = ast.get(id);
                    let at = start(ast, id.raw());
                    if let Expr::CallExpr(call) = node.expression
                        && matches!(ast.get(call).callee, NameOrDotted::NameExpr(name) if ast.get(name).name == "unnest")
                    {
                        // The argument reads a collected field; the elements' fields are
                        // not source rows.
                        self.skip_callee(call, registry);
                        for argument in ast.get(call).arguments.clone() {
                            self.eval(&mut cx, argument, &CONTEXT, registry)?;
                        }
                        cx.naming.push((node.name.clone(), Naming::Unnest));
                        continue;
                    }
                    // A single file's check moves value lets into the `let:` block before it
                    // inlines defs; a project module's check inlines them first.
                    let eval = if cx.place.module.is_none() {
                        self.clause(&mut cx, node.expression, registry)?
                    } else {
                        self.eval(&mut cx, node.expression, &CONTEXT, registry)?
                    };
                    cx.lets.push(Let {
                        name: node.name.clone(),
                        from: at,
                        eval,
                    });
                }
                Step::Join(id) => {
                    let node = ast.get(id);
                    let at = start(ast, id.raw());
                    let named = cx
                        .naming
                        .iter()
                        .any(|(local, _)| *local == node.target_relation_name);
                    let binding = if named {
                        node.target_relation_name.clone()
                    } else {
                        node.target_binding_name.clone()
                    };
                    let target = node.target_relation_name.clone();
                    let origin = self.input_origin(&mut cx, &target, id.raw(), registry)?;
                    // A semi or anti JOIN only tests whether a row matches.
                    let exists =
                        matches!(node.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti);
                    let kind = join_kind(node.kind, node.asof);
                    let role = if exists { Role::Exists } else { Role::Join };
                    let mut found = Vec::new();
                    self.add_input(
                        &mut cx,
                        &mut found,
                        binding,
                        origin,
                        id.raw(),
                        at,
                        Some(&kind),
                    );
                    rows.extend(found.into_iter().map(|mut row| {
                        if exists {
                            row.role = Role::Exists;
                            row.join = None;
                        }
                        row
                    }));
                    if let Some(on) = node.on_clause {
                        let expression = ast.get(on).expression;
                        let eval = self.clause(&mut cx, expression, registry)?;
                        rows.extend(row_entries(eval, role, Some(&kind)));
                    }
                    if exists {
                        // The tested rows add no input to the rows after the test.
                        cx.inputs.pop();
                    }
                }
                Step::Filter(expression) => {
                    let eval = self.clause(&mut cx, expression, registry)?;
                    rows.extend(row_entries(eval, Role::Filter, None));
                }
            }
        }
        let open = cx.inputs.iter().any(|input| input.origin.open());
        // The `let:` block.
        if let Some(clause) = select.let_clause {
            for binding in ast.get(clause).bindings.clone() {
                let node = ast.get(binding);
                let at = start(ast, binding.raw());
                let eval = self.clause(&mut cx, node.expression, registry)?;
                cx.lets.push(Let {
                    name: node.name.clone(),
                    from: at,
                    eval,
                });
            }
        }
        if let Some(clause) = select.where_clause {
            let expression = ast.get(clause).expression;
            let eval = self.clause(&mut cx, expression, registry)?;
            rows.extend(row_entries(eval, Role::Filter, None));
        }
        if let Some(clause) = select.group_by {
            for item in ast.get(clause).items.clone() {
                let key = match ast.get(item).key {
                    NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                    NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                };
                let eval = self.eval(&mut cx, key, &CONTEXT, registry)?;
                rows.extend(row_entries(eval, Role::Group, None));
            }
        }
        // A named window's reads are placed where a SELECT item first uses it, in that item's
        // scope (a window over groups reads the grouped outputs), or after the SELECT.
        cx.windows = select
            .named_windows
            .iter()
            .map(|id| (ast.get(*id).name.clone(), *id))
            .collect();
        // A window over groups reads the grouped outputs: its items come after the others.
        cx.outputs_visible = cx.grouped;
        let mut items: Vec<(usize, Id<SelectItem>)> =
            select.select_items.iter().copied().enumerate().collect();
        if cx.grouped {
            items.sort_by_key(|(_, item)| has_window(ast, ast.get(*item).expression.raw()));
        }
        let mut positions = Vec::new();
        for (position, item) in items {
            let expression = ast.get(item).expression;
            let output = _projection_output_name(ast, item);
            cx.select_item = true;
            let eval = self.clause(&mut cx, expression, registry);
            cx.select_item = false;
            let location = location_of(ast, item.raw(), place);
            cx.outputs.push(output_of(output, location, eval?));
            positions.push(position);
        }
        for window in select.named_windows {
            // The check takes any name in a window that no call uses, where it reads nothing; a
            // call that uses the window fails on such a name by itself.
            let before = registry.reads.len();
            if let Some(spec) = ast.get(*window).spec
                && self.window_spec_reads(&mut cx, spec, registry).is_err()
            {
                registry.reads.truncate(before);
                registry.skipped.extend(census(ast, spec.raw()));
            }
        }
        cx.outputs_visible = true;
        cx.after_select = true;
        if let Some(clause) = select.distinct {
            let location = location_of(ast, clause.raw(), place);
            let mut ordered: Vec<(&usize, &Output)> = positions.iter().zip(&cx.outputs).collect();
            ordered.sort_by_key(|(position, _)| **position);
            let mut kept = Vec::new();
            for (_, output) in ordered {
                for value in &output.values {
                    let Some(leaf) = &value.leaf else { continue };
                    kept.push(Row {
                        role: Role::Distinct,
                        leaf: Arc::clone(leaf),
                        hops: value.hops.clone(),
                        location: Arc::clone(&location),
                        join: None,
                        occurrence: 0,
                    });
                }
            }
            // A leaf that several outputs read is one row.
            rows.extend(rows_united(kept));
        }
        if let Some(clause) = select.satisfying {
            let expression = ast.get(clause).expression;
            let eval = self.clause(&mut cx, expression, registry)?;
            rows.extend(row_entries(eval, Role::Having, None));
        }
        if let Some(clause) = select.qualify {
            let expression = ast.get(clause).expression;
            let eval = self.clause(&mut cx, expression, registry)?;
            rows.extend(row_entries(eval, Role::Qualify, None));
        }
        let order = if select.limit.is_some() {
            Role::LimitOrder
        } else {
            Role::Order
        };
        if let Some(clause) = select.order_by {
            for item in ast.get(clause).items.clone() {
                let expression = ast.get(item).expression;
                let eval = self.eval(&mut cx, expression, &CONTEXT, registry)?;
                rows.extend(row_entries(eval, order, None));
            }
        }
        if let Some(clause) = select.limit {
            let expression = ast.get(clause).expression;
            self.eval(&mut cx, expression, &CONTEXT, registry)?;
        }
        let mut outputs: Vec<(usize, Output)> = positions.into_iter().zip(cx.outputs).collect();
        outputs.sort_by_key(|(position, _)| *position);
        Ok((
            outputs.into_iter().map(|(_, output)| output).collect(),
            rows,
            open,
        ))
    }

    /// An expression of a clause where the check binds relationship calls: JOIN ON, a WHERE
    /// before a JOIN (a JOIN ON once the check lowers its `any`), WHERE, QUALIFY, `having`, a
    /// SELECT item, the `let:` block and, in a single file, a value let (`modern_inputs.rs`
    /// `bind_script_relationship_predicates`, `relationship_predicates.rs` `deferred_row_calls`).
    fn clause(&mut self, cx: &mut Cx, expression: Expr, registry: &mut Registry) -> Built<Eval> {
        cx.relationships = true;
        let eval = self.eval(cx, expression, &CONTEXT, registry);
        cx.relationships = false;
        eval
    }

    fn input_origin(
        &mut self,
        cx: &mut Cx,
        relation: &str,
        at: NodeId,
        registry: &mut Registry,
    ) -> Built<Arc<Origin>> {
        // `let o = orders` names an input that FROM, a JOIN or a relation read introduces.
        let named = cx
            .naming
            .iter()
            .rev()
            .find(|(local, _)| local == relation)
            .map(|(_, naming)| naming.clone());
        let relation = match named {
            Some(Naming::Unnest) => {
                return Ok(Arc::new(Origin::Unknown {
                    reason: COLLECTION_FIELD_UNREPRESENTABLE,
                    fields: None,
                }));
            }
            Some(Naming::Relation(named)) => named,
            None => relation.to_owned(),
        };
        let place = cx.place.clone();
        let enclosing = cx.enclosing.clone();
        let reader = cx.inputs.clone();
        self.origin(&relation, at, &place, &enclosing, &reader, registry)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_input(
        &self,
        cx: &mut Cx,
        rows: &mut Vec<Row>,
        binding: String,
        origin: Arc<Origin>,
        clause: NodeId,
        from: (u32, u32),
        join_kind: Option<&str>,
    ) {
        let location = location_of(self.ast, clause, &cx.place);
        if let Origin::Relation {
            hop,
            name,
            place,
            relation,
        } = &*origin
        {
            let entry = Hop {
                kind: *hop,
                name: name.clone(),
                place: place.clone(),
                location: Arc::clone(&location),
                read: None,
                output: None,
            };
            rows.extend(
                carried(&relation.rows, &entry, None, true)
                    .into_iter()
                    .map(|mut row| {
                        if row.role == Role::Join && row.join.is_none() {
                            row.join = join_kind.map(|kind| (kind.to_owned(), None));
                        }
                        row
                    }),
            );
        }
        cx.inputs.push(Arc::new(Input {
            binding,
            origin,
            from,
        }));
    }

    /// Whether a naming declaration's bare name names a relation rather than a value: a
    /// relation, a relation let or another naming.
    fn names_relation(&self, cx: &Cx, name: &str, at: (u32, u32)) -> bool {
        let value = cx.lets.iter().any(|item| item.name == name)
            || cx
                .inputs
                .iter()
                .any(|input| input.from <= at && input.origin.has_field(name) == Some(true));
        !value
            && (cx.enclosing.lets.iter().any(|(local, _)| local == name)
                || cx.naming.iter().any(|(local, _)| local == name)
                || self
                    .facts
                    .lookup(&cx.place, Namespace::Relation, name)
                    .is_some())
    }

    fn window_spec_reads(
        &mut self,
        cx: &mut Cx,
        spec: Id<WindowSpec>,
        registry: &mut Registry,
    ) -> Built<()> {
        // A named window's reads are placed once, here; each use reads its flows again.
        let ast = self.ast;
        let node = ast.get(spec);
        for expression in node.partition_by.clone() {
            self.eval(cx, expression, &CONTEXT, registry)?;
        }
        for item in node.order_by.clone() {
            self.eval(cx, ast.get(item).expression, &CONTEXT, registry)?;
        }
        frame_reads(self, cx, spec, registry)
    }

    fn skip_callee(&self, call: Id<CallExpr>, registry: &mut Registry) {
        let callee = match self.ast.get(call).callee {
            NameOrDotted::NameExpr(id) => id.raw(),
            NameOrDotted::DottedNameExpr(id) => id.raw(),
        };
        registry.skipped.insert(callee);
    }

    #[allow(clippy::too_many_lines)] // one arm per expression class
    fn eval(
        &mut self,
        cx: &mut Cx,
        expression: Expr,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let ast = self.ast;
        let computed = compose(context, &(Transform::Computed, None));
        Ok(match expression {
            Expr::LiteralExpr(_) => Eval::default(),
            Expr::NameExpr(_)
            | Expr::DottedNameExpr(_)
            | Expr::ParameterRefExpr(_)
            | Expr::CapturedFieldExpr(_) => self.read(cx, expression, context, registry)?,
            Expr::UnaryExpr(id) => self.eval(cx, ast.get(id).operand, &computed, registry)?,
            Expr::CastExpr(id) => self.eval(cx, ast.get(id).value, &computed, registry)?,
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                let mut eval = self.eval(cx, node.left, &computed, registry)?;
                eval.extend(self.eval(cx, node.right, &computed, registry)?);
                eval
            }
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                let mut eval = self.eval(cx, node.left, &computed, registry)?;
                eval.extend(self.eval(cx, node.right, &computed, registry)?);
                eval
            }
            Expr::BetweenExpr(id) => {
                let node = ast.get(id);
                let mut eval = self.eval(cx, node.value, &computed, registry)?;
                eval.extend(self.eval(cx, node.lower, &computed, registry)?);
                eval.extend(self.eval(cx, node.upper, &computed, registry)?);
                eval
            }
            Expr::IsNullExpr(id) => self.eval(cx, ast.get(id).value, &computed, registry)?,
            Expr::MembershipExpr(id) => {
                let node = ast.get(id);
                let mut eval = self.eval(cx, node.value, &computed, registry)?;
                for option in node.options.clone() {
                    eval.extend(self.eval(cx, option, &computed, registry)?);
                }
                eval
            }
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                let mut eval = self.eval(cx, node.when_true, &computed, registry)?;
                let decides = compose(context, &(Transform::Conditional, None));
                eval.extend(self.eval(cx, node.condition, &decides, registry)?);
                eval.extend(self.eval(cx, node.when_false, &computed, registry)?);
                eval
            }
            Expr::CallExpr(id) => self.call(cx, id, context, registry)?,
            Expr::WindowExpr(id) => self.window(cx, id, context, registry)?,
            // `any(... for o in group)` tests the group only as a SELECT item's own test, not
            // inside another `any` (`generators.rs` `group_any_calls`); elsewhere `group` names
            // a relation.
            Expr::AnyExpr(id)
                if ast.get(id).relation_name == "group" && cx.select_item && !cx.in_any =>
            {
                // A test of the group: an aggregate over the input's rows.
                let node = ast.get(id);
                let Some(input) = cx.inputs.first() else {
                    return incomplete(ast, id.raw(), "a group test without an input");
                };
                let origin = Arc::clone(&input.origin);
                cx.binders.push(Arc::new(Input {
                    binding: node.binding_name.clone(),
                    origin,
                    from: (0, 0),
                }));
                let tested = compose(context, &(Transform::Aggregate, Some("any".to_owned())));
                cx.in_any = true;
                let predicate = self.eval(cx, node.predicate, &tested, registry);
                cx.in_any = false;
                cx.binders.pop();
                let mut eval = predicate?;
                if eval.values.is_empty() {
                    eval.values.push(leafless(
                        Transform::Aggregate,
                        "any",
                        ast,
                        id.raw(),
                        &cx.place,
                    ));
                }
                eval
            }
            Expr::AnyExpr(id) => {
                let node = ast.get(id);
                let origin = self.input_origin(cx, &node.relation_name, id.raw(), registry)?;
                let clause = location_of(ast, id.raw(), &cx.place);
                let mut eval = Eval::default();
                if let Origin::Relation {
                    hop,
                    name,
                    place,
                    relation,
                } = &*origin
                {
                    let entry = Hop {
                        kind: *hop,
                        name: name.clone(),
                        place: place.clone(),
                        location: Arc::clone(&clause),
                        read: None,
                        output: None,
                    };
                    eval.rows.extend(
                        carried(&relation.rows, &entry, Some(Role::Exists), true)
                            .into_iter()
                            .map(flow_of),
                    );
                }
                cx.binders.push(Arc::new(Input {
                    binding: node.binding_name.clone(),
                    origin,
                    from: (0, 0),
                }));
                let outer = std::mem::replace(&mut cx.in_any, true);
                let predicate = self.eval(cx, node.predicate, &computed, registry);
                cx.in_any = outer;
                cx.binders.pop();
                let mut predicate = predicate?;
                for flow in predicate.values.iter_mut().chain(predicate.rows.iter_mut()) {
                    flow.role = Some(Role::Exists);
                }
                eval.extend(predicate);
                eval
            }
            Expr::GeneratorExpr(id) => {
                // Reached only as a call's one argument; see `call`.
                return incomplete(ast, id.raw(), "a generator outside a call");
            }
            Expr::RelationScalarExpr(id) => {
                let node = ast.get(id);
                let origin = self.input_origin(cx, &node.relation_name, id.raw(), registry)?;
                let mut eval = self.relation_read(
                    cx,
                    expression,
                    &origin,
                    Some(&node.column_name),
                    context,
                    registry,
                )?;
                // The read relation's own row roles decide which row's value is read; they
                // enter at the read, which introduces the relation (`read: null`).
                if let Origin::Relation {
                    hop,
                    name,
                    place,
                    relation,
                } = &*origin
                {
                    let entry = Hop {
                        kind: *hop,
                        name: name.clone(),
                        place: place.clone(),
                        location: location_of(ast, id.raw(), &cx.place),
                        read: None,
                        output: None,
                    };
                    eval.rows.extend(
                        carried(&relation.rows, &entry, None, true)
                            .into_iter()
                            .map(flow_of),
                    );
                }
                eval
            }
            Expr::RelationMembershipExpr(id) => {
                let node = ast.get(id);
                let mut eval = self.eval(cx, node.value, &computed, registry)?;
                let origin = self.input_origin(cx, &node.relation_name, id.raw(), registry)?;
                // The relation's one column; emission refuses a test of another width.
                let column = match &*origin {
                    Origin::Relation { relation, .. } if relation.outputs.len() == 1 => relation
                        .outputs
                        .first()
                        .and_then(|output| output.name.clone()),
                    Origin::Source {
                        fields: Some(fields),
                        ..
                    } if fields.len() == 1 => fields.first().cloned(),
                    _ => None,
                };
                eval.extend(self.relation_read(
                    cx,
                    expression,
                    &origin,
                    column.as_deref(),
                    &computed,
                    registry,
                )?);
                if let Origin::Relation {
                    hop,
                    name,
                    place,
                    relation,
                } = &*origin
                {
                    let entry = Hop {
                        kind: *hop,
                        name: name.clone(),
                        place: place.clone(),
                        location: location_of(ast, id.raw(), &cx.place),
                        read: None,
                        output: None,
                    };
                    eval.rows.extend(
                        carried(&relation.rows, &entry, Some(Role::In), true)
                            .into_iter()
                            .map(flow_of),
                    );
                }
                for flow in &mut eval.values {
                    flow.role = Some(Role::In);
                }
                eval
            }
            Expr::RelationExistsExpr(id) => {
                let node = ast.get(id);
                let origin = self.input_origin(cx, &node.relation_name, id.raw(), registry)?;
                let mut eval = Eval::default();
                if let Origin::Relation {
                    hop,
                    name,
                    place,
                    relation,
                } = &*origin
                {
                    let entry = Hop {
                        kind: *hop,
                        name: name.clone(),
                        place: place.clone(),
                        location: location_of(ast, id.raw(), &cx.place),
                        read: None,
                        output: None,
                    };
                    eval.rows.extend(
                        carried(&relation.rows, &entry, Some(Role::Exists), true)
                            .into_iter()
                            .map(flow_of),
                    );
                }
                eval
            }
            Expr::CollectRelationExpr(id) => {
                let node = ast.get(id);
                let origin = self.input_origin(cx, &node.relation_name, id.raw(), registry)?;
                let collect = compose(context, &(Transform::Aggregate, Some("collect".to_owned())));
                // No authored read: the values start at the collect, which introduces the rows.
                let clause = location_of(ast, id.raw(), &cx.place);
                let mut eval = Eval::default();
                if let Origin::Relation {
                    hop,
                    name,
                    place,
                    relation,
                } = &*origin
                {
                    let entry = Hop {
                        kind: *hop,
                        name: name.clone(),
                        place: place.clone(),
                        location: Arc::clone(&clause),
                        read: None,
                        output: None,
                    };
                    for output in &relation.outputs {
                        eval.fields.extend(&output.fields);
                        eval.values.extend(output.values.iter().map(|value| Flow {
                            location: Arc::clone(&clause),
                            ..flow_from_value(value, &entry, &collect)
                        }));
                        eval.rows.extend(
                            carried(&output.rows, &entry, None, false)
                                .into_iter()
                                .map(flow_of),
                        );
                    }
                    // The collected value keeps the relation's order (PIE-S2804): its ORDER BY
                    // reaches this reader.
                    eval.rows.extend(
                        carried(&relation.rows, &entry, None, false)
                            .into_iter()
                            .map(flow_of),
                    );
                } else {
                    eval.unknown = true;
                }
                if eval.values.is_empty() {
                    eval.values.push(leafless(
                        Transform::Aggregate,
                        "collect",
                        ast,
                        id.raw(),
                        &cx.place,
                    ));
                }
                eval.merged()
            }
        })
    }

    /// A read of one column of a named relation (`scalar`, `in`); `None` for an `in` test of a
    /// relation without exactly one known column.
    fn relation_read(
        &mut self,
        cx: &mut Cx,
        expression: Expr,
        origin: &Arc<Origin>,
        column: Option<&str>,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let res = match column {
            Some(column) => Res::Field {
                input: Arc::new(Input {
                    binding: String::new(),
                    origin: Arc::clone(origin),
                    from: (0, 0),
                }),
                field: column.to_owned(),
            },
            None => Res::Unknown(MEMBERSHIP_COLUMN_UNREPRESENTABLE),
        };
        if !registry.resolved.contains_key(&expression.raw()) {
            self.place_read(cx, expression.raw(), &res, registry);
        }
        registry.resolved.insert(expression.raw(), res.clone());
        Ok(self.flows(cx, expression, &res, context))
    }

    fn call(
        &mut self,
        cx: &mut Cx,
        id: Id<CallExpr>,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let ast = self.ast;
        let node = ast.get(id);
        self.skip_callee(id, registry);
        let callee = match node.callee {
            NameOrDotted::NameExpr(name) => ast.get(name).name.clone(),
            NameOrDotted::DottedNameExpr(name) => ast.get(name).parts.join("."),
        };
        let place = cx.place.clone();
        let relationship = self.facts.lookup(&place, Namespace::Relationship, &callee);
        let def = self.facts.lookup(&place, Namespace::Function, &callee);
        // A def of the same name takes the call unless an argument names a row the check gives
        // the call (`relationship_predicates.rs` `deferred_row_calls`): an `any` test's binder in
        // every clause, an input in a clause that binds relationship calls ([`Self::clause`]);
        // in a project module's block form, none ([`Enclosing::defs_first`]; a captured row is
        // only there).
        let names_row = !cx.enclosing.defs_first
            && node.arguments.iter().any(|argument| match argument {
                Expr::NameExpr(name) => {
                    let name = &ast.get(*name).name;
                    cx.binders.iter().any(|binder| binder.binding == *name)
                        || (cx.relationships
                            && cx.inputs.iter().any(|input| input.binding == *name))
                }
                _ => false,
            });
        match (relationship, def) {
            (Some(found), None) => {
                return self.relationship_call(cx, id, &callee, &found, context, registry);
            }
            (Some(found), Some(_)) if names_row => {
                return self.relationship_call(cx, id, &callee, &found, context, registry);
            }
            (_, Some(found)) => return self.def_call(cx, id, &found, context, registry),
            (None, None) => {}
        }
        let aggregate = (SEMANTIC_AGGREGATE_NAMES.contains(&callee.as_str())
            || GROUP_TEST_AGGREGATE_NAMES.contains(&callee.as_str()))
            && !(matches!(callee.as_str(), "min" | "max") && node.arguments.len() > 1);
        let inner = if aggregate {
            compose(context, &(Transform::Aggregate, Some(callee.clone())))
        } else {
            compose(context, &(Transform::Computed, None))
        };
        let mut eval = Eval::default();
        for argument in node.arguments.clone() {
            if let Expr::GeneratorExpr(generator) = argument {
                eval.extend(self.generator(cx, generator, &inner, registry)?);
            } else {
                eval.extend(self.eval(cx, argument, &inner, registry)?);
            }
        }
        for item in node.aggregate_order_by.clone() {
            let ordered = self.eval(cx, ast.get(item).expression, &CONTEXT, registry)?;
            eval.rows.extend(
                ordered
                    .values
                    .into_iter()
                    .map(|flow| with_role(flow, Role::Order)),
            );
            eval.rows.extend(ordered.rows);
        }
        if aggregate && eval.values.is_empty() {
            eval.values.push(leafless(
                Transform::Aggregate,
                &callee,
                ast,
                id.raw(),
                &cx.place,
            ));
        }
        Ok(eval)
    }

    /// `body for o in source [if condition]`: a binder over the group's rows or a relation.
    fn generator(
        &mut self,
        cx: &mut Cx,
        id: Id<pietto_ast::ast_nodes::GeneratorExpr>,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let ast = self.ast;
        let node = ast.get(id).clone();
        let mut eval = Eval::default();
        let origin = match node.source.as_slice() {
            [group] if group == "group" => match cx.inputs.first() {
                Some(input) => Arc::clone(&input.origin),
                None => return incomplete(ast, id.raw(), "a group generator without an input"),
            },
            [relation] => self.input_origin(cx, relation, id.raw(), registry)?,
            _ => {
                // A row's collected list, which the operation reads whole, as `len` does; its
                // elements are no source rows.
                if let Some(read) = node.source_read {
                    eval = self.eval(cx, Expr::DottedNameExpr(read), context, registry)?;
                }
                Arc::new(Origin::Unknown {
                    reason: COLLECTION_FIELD_UNREPRESENTABLE,
                    fields: None,
                })
            }
        };
        cx.binders.push(Arc::new(Input {
            binding: node.binding_name.clone(),
            origin,
            from: (0, 0),
        }));
        let body = self.eval(cx, node.body, context, registry);
        let condition = node.condition.map(|condition| {
            let decides = compose(context, &(Transform::Conditional, None));
            self.eval(cx, condition, &decides, registry)
        });
        cx.binders.pop();
        eval.extend(body?);
        if let Some(condition) = condition {
            eval.extend(condition?);
        }
        Ok(eval)
    }

    /// A relationship call: the body's reads, through the rows its arguments bind.
    fn relationship_call(
        &mut self,
        cx: &mut Cx,
        id: Id<CallExpr>,
        callee: &str,
        found: &Found,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let ast = self.ast;
        let Node::RelationshipTemplate(template) = ast.node(found.node) else {
            return incomplete(ast, id.raw(), "a relationship of another kind");
        };
        let template = template.clone();
        let arguments = ast.get(id).arguments.clone();
        if arguments.len() != template.parameters.len() {
            return incomplete(ast, id.raw(), "a relationship call's arity");
        }
        let mut bound: Vec<(String, Arc<Input>)> = Vec::new();
        for (parameter, argument) in template.parameters.iter().zip(&arguments) {
            let Expr::NameExpr(row) = argument else {
                return incomplete(
                    ast,
                    argument.raw(),
                    "a relationship argument that names no row",
                );
            };
            registry.skipped.insert(row.raw());
            let binding = &ast.get(*row).name;
            let Some(input) = cx.row(binding) else {
                return incomplete(ast, row.raw(), "a relationship argument that names no row");
            };
            bound.push((ast.get(*parameter).name.clone(), input));
        }
        let relationship = Arc::new(Relationship {
            place: found.place.clone(),
            name: ast
                .node(found.node)
                .text_field("name")
                .unwrap_or(callee)
                .to_owned(),
        });
        let location = location_of(ast, id.raw(), &cx.place);
        let mut eval = Eval::default();
        let mut leaves = Vec::new();
        self.relationship_reads(found, &bound, false, 0, &mut leaves)?;
        for (read, (input, field, conditional)) in (1..).zip(leaves) {
            let res = Res::Field { input, field };
            let inner = if conditional {
                compose(context, &(Transform::Conditional, None))
            } else {
                compose(context, &(Transform::Computed, None))
            };
            let mut flows = self.flows_at(cx, &res, &inner, &location, None);
            for flow in flows.values.iter_mut().chain(flows.rows.iter_mut()) {
                flow.relationship = Some(Arc::clone(&relationship));
                flow.occurrence = read;
            }
            eval.extend(flows);
        }
        Ok(eval)
    }

    /// The field reads of a relationship's body through the rows its parameters bind, a call
    /// of another relationship expanded in place, each with whether it only decides a branch.
    fn relationship_reads(
        &self,
        found: &Found,
        bound: &[(String, Arc<Input>)],
        conditional: bool,
        depth: usize,
        out: &mut Vec<(Arc<Input>, String, bool)>,
    ) -> Built<()> {
        let ast = self.ast;
        let Node::RelationshipTemplate(template) = ast.node(found.node) else {
            return incomplete(ast, found.node, "a relationship of another kind");
        };
        // The check refuses cycles and bounds the chain; this bounds a defect.
        if depth > 64 {
            return incomplete(ast, found.node, "a relationship chain too deep");
        }
        let mut stack = vec![(template.body.raw(), conditional)];
        while let Some((raw, conditional)) = stack.pop() {
            match ast.node(raw) {
                Node::DottedNameExpr(node) => {
                    // A parameter's field; an enum member reads no row.
                    if let [parameter, field] = node.parts.as_slice()
                        && let Some((_, input)) = bound.iter().find(|(name, _)| name == parameter)
                    {
                        out.push((Arc::clone(input), field.clone(), conditional));
                    }
                    continue;
                }
                Node::CallExpr(call) => {
                    let callee = match call.callee {
                        NameOrDotted::NameExpr(name) => ast.get(name).name.clone(),
                        NameOrDotted::DottedNameExpr(name) => ast.get(name).parts.join("."),
                    };
                    // A call whose arguments are all rows the body binds is a relationship; a def
                    // of the same name takes the others, and its arguments are read below.
                    let rows_only = call.arguments.iter().all(|argument| {
                        matches!(argument, Expr::NameExpr(row)
                            if bound.iter().any(|(name, _)| *name == ast.get(*row).name))
                    });
                    if rows_only
                        && let Some(inner) =
                            self.facts
                                .lookup(&found.place, Namespace::Relationship, &callee)
                        && let Node::RelationshipTemplate(called) = ast.node(inner.node)
                    {
                        let mut rows = Vec::new();
                        for (parameter, argument) in called.parameters.iter().zip(&call.arguments) {
                            let Expr::NameExpr(row) = argument else {
                                return incomplete(ast, argument.raw(), "a relationship argument");
                            };
                            let Some((_, input)) =
                                bound.iter().find(|(name, _)| *name == ast.get(*row).name)
                            else {
                                return incomplete(ast, row.raw(), "a relationship argument");
                            };
                            rows.push((ast.get(*parameter).name.clone(), Arc::clone(input)));
                        }
                        let mut inner_reads = Vec::new();
                        self.relationship_reads(
                            &inner,
                            &rows,
                            conditional,
                            depth + 1,
                            &mut inner_reads,
                        )?;
                        out.extend(inner_reads);
                        continue;
                    }
                }
                _ => {}
            }
            let conditional_child = ast.kind(raw) == NodeKind::ConditionalExpr;
            let mut children = Vec::new();
            for (name, field) in ast.fields(raw) {
                let mut found_nodes = Vec::new();
                child_nodes(&field, &mut found_nodes);
                let decides = conditional || (conditional_child && name == "condition");
                children.extend(found_nodes.into_iter().map(|node| (node, decides)));
            }
            stack.extend(children.into_iter().rev());
        }
        Ok(())
    }

    /// A `def` call: the body with each parameter read as its argument.
    fn def_call(
        &mut self,
        cx: &mut Cx,
        id: Id<CallExpr>,
        found: &Found,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let ast = self.ast;
        let Node::FunctionDef(function) = ast.node(found.node) else {
            return incomplete(ast, id.raw(), "a def of another kind");
        };
        let function = function.clone();
        let arguments = ast.get(id).arguments.clone();
        if arguments.len() != function.parameters.len() {
            return incomplete(ast, id.raw(), "a def call's arity");
        }
        // Each argument is evaluated once; the body decides how each parameter's flows are used.
        let mut evaluated: Vec<(String, Eval)> = Vec::new();
        for (parameter, argument) in function.parameters.iter().zip(&arguments) {
            let eval = self.eval(cx, *argument, &CONTEXT, registry)?;
            evaluated.push((ast.get(*parameter).name.clone(), eval));
        }
        let mut eval = Eval::default();
        let mut uses = Vec::new();
        def_uses(ast, function.body, &CONTEXT, &mut uses);
        for (parameter, inner) in uses {
            let Some((_, argument)) = evaluated.iter().find(|(name, _)| *name == parameter) else {
                continue;
            };
            let mut flows = argument.clone();
            let applied = compose(context, &inner);
            for flow in &mut flows.values {
                (flow.transform, flow.function) = composed(&applied, flow);
            }
            eval.extend(flows);
        }
        // One value per argument read, leaf and transform, in read order, however often and in
        // whatever order the body uses its parameters.
        let mut eval = eval.merged();
        eval.values
            .sort_by_key(|flow| (flow.location.line, flow.location.column));
        Ok(eval)
    }

    fn window(
        &mut self,
        cx: &mut Cx,
        id: Id<pietto_ast::ast_nodes::WindowExpr>,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let ast = self.ast;
        let node = ast.get(id).clone();
        self.skip_callee(node.call, registry);
        let call = ast.get(node.call).clone();
        let function = match call.callee {
            NameOrDotted::NameExpr(name) => ast.get(name).name.clone(),
            NameOrDotted::DottedNameExpr(name) => ast.get(name).parts.join("."),
        };
        let inner = compose(context, &(Transform::Window, Some(function.clone())));
        let mut eval = Eval::default();
        for argument in call.arguments {
            eval.extend(self.eval(cx, argument, &inner, registry)?);
        }
        if eval.values.is_empty() {
            eval.values.push(leafless(
                Transform::Window,
                &function,
                ast,
                id.raw(),
                &cx.place,
            ));
        }
        // The partition and order of the window, its named base chain included.
        let mut specs = vec![node.spec];
        let mut base = node.base.map(|base| ast.get(base).name.clone());
        if let Some(reference) = node.base {
            registry.skipped.insert(reference.raw());
        }
        let mut seen = HashSet::new();
        while let Some(name) = base.take() {
            if !seen.insert(name.clone()) {
                break;
            }
            let found = cx
                .windows
                .iter()
                .find(|(window, _)| *window == name)
                .map(|(_, id)| *id);
            match found {
                Some(declaration) => {
                    let declaration = ast.get(declaration);
                    specs.extend(declaration.spec);
                    base = declaration.base.map(|base| ast.get(base).name.clone());
                }
                None => return incomplete(ast, id.raw(), "an unresolved named window"),
            }
        }
        // A named spec's reads are placed at its first use and answered again after.
        for spec in specs {
            eval.rows.extend(self.spec_flows(cx, spec, registry)?);
        }
        Ok(eval)
    }

    fn spec_flows(
        &mut self,
        cx: &mut Cx,
        spec: Id<WindowSpec>,
        registry: &mut Registry,
    ) -> Built<Vec<Flow>> {
        let ast = self.ast;
        let node = ast.get(spec).clone();
        let mut rows = Vec::new();
        for expression in node.partition_by {
            let eval = self.eval(cx, expression, &CONTEXT, registry)?;
            rows.extend(
                eval.values
                    .into_iter()
                    .map(|flow| with_role(flow, Role::WindowPartition)),
            );
            rows.extend(eval.rows);
        }
        for item in node.order_by {
            let eval = self.eval(cx, ast.get(item).expression, &CONTEXT, registry)?;
            rows.extend(
                eval.values
                    .into_iter()
                    .map(|flow| with_role(flow, Role::WindowOrder)),
            );
            rows.extend(eval.rows);
        }
        frame_reads(self, cx, spec, registry)?;
        Ok(rows)
    }

    fn read(
        &mut self,
        cx: &mut Cx,
        expression: Expr,
        context: &Context,
        registry: &mut Registry,
    ) -> Built<Eval> {
        let res = self.resolve(cx, expression, context.0 == Transform::Aggregate, registry)?;
        Ok(self.flows(cx, expression, &res, context))
    }

    fn resolve(
        &mut self,
        cx: &mut Cx,
        expression: Expr,
        in_aggregate: bool,
        registry: &mut Registry,
    ) -> Built<Res> {
        let ast = self.ast;
        let raw = expression.raw();
        if let Some(res) = registry.resolved.get(&raw) {
            return Ok(res.clone());
        }
        let at = start(ast, raw);
        let res = match expression {
            Expr::NameExpr(id) => {
                self.resolve_name(cx, &ast.get(id).name, at, in_aggregate, raw)?
            }
            Expr::DottedNameExpr(id) => {
                let parts = ast.get(id).parts.clone();
                self.resolve_dotted(cx, &parts, at, raw)?
            }
            Expr::ParameterRefExpr(id) => Res::Parameter(ast.get(id).name.clone()),
            Expr::CapturedFieldExpr(id) => {
                let node = ast.get(id);
                let Some(input) = cx
                    .captures
                    .iter()
                    .rev()
                    .find(|input| input.binding == node.capture)
                else {
                    return incomplete(ast, raw, "a captured input outside the reading body");
                };
                Res::Field {
                    input: Arc::clone(input),
                    field: node.field.clone(),
                }
            }
            _ => return incomplete(ast, raw, "a read of an unknown class"),
        };
        if matches!(res, Res::NotRead) {
            registry.skipped.insert(raw);
        } else {
            self.place_read(cx, raw, &res, registry);
        }
        registry.resolved.insert(raw, res.clone());
        Ok(res)
    }

    /// The read at `node`, when the author wrote it, for the relation's `reads`.
    fn place_read(&self, cx: &Cx, node: NodeId, res: &Res, registry: &mut Registry) {
        if self.numbers.is_none() && authored(self.ast, node) {
            registry.reads.push(Read {
                node,
                location: location_of(self.ast, node, &cx.place),
                target: self.target(cx, res),
            });
        }
    }

    fn target(&self, cx: &Cx, res: &Res) -> Target {
        match res {
            Res::NotRead => Target::Unknown("not_read"),
            Res::Unknown(reason) => Target::Unknown(reason),
            Res::Field { input, field } => match &*input.origin {
                Origin::Source { leaf, source, .. } => Target::Source(Arc::new(Leaf {
                    place: leaf.clone(),
                    source: source.clone(),
                    field: field.clone(),
                })),
                Origin::Relation {
                    name,
                    place,
                    relation,
                    ..
                } if relation.names.contains_key(field) => Target::Relation {
                    place: place.clone(),
                    relation: name.clone(),
                    output: field.clone(),
                },
                Origin::Relation { .. } => Target::Unknown(RELATION_FIELD_UNREPRESENTABLE),
                Origin::Unknown { reason, .. } => Target::Unknown(reason),
            },
            Res::Let(index) => Target::Let(
                cx.lets
                    .get(*index)
                    .map(|item| item.name.clone())
                    .unwrap_or_default(),
            ),
            Res::Output(index) => Target::Relation {
                place: cx.place.clone(),
                relation: cx.name.clone(),
                output: cx
                    .outputs
                    .get(*index)
                    .and_then(|item| item.name.clone())
                    .unwrap_or_default(),
            },
            Res::Parameter(name) => Target::Parameter(name.clone()),
        }
    }

    /// An unqualified name: an input or binder field, a let or an output. A checked program
    /// names no two of them ambiguously; where several readings name the same value (`order by
    /// id` over `select: id`), the input field is read, as the compiler reads it, except after a
    /// grouped SELECT outside an aggregate, where the output is, and in an `any` test, where a
    /// let is.
    fn resolve_name(
        &self,
        cx: &Cx,
        name: &str,
        at: (u32, u32),
        in_aggregate: bool,
        raw: NodeId,
    ) -> Built<Res> {
        // A test's binder rows are read unqualified too; the check refuses a name that both a
        // binder's and an input's row have ("Ambiguous field in ANY predicate"). A group test's
        // binder ranges over the input itself, so the two are one candidate.
        let field = |known: bool| -> Vec<Res> {
            let mut found: Vec<&Arc<Input>> = Vec::new();
            let visible = cx
                .binders
                .iter()
                .rev()
                .chain(cx.inputs.iter().filter(|input| input.from <= at));
            for input in visible {
                let has = match input.origin.has_field(name) {
                    Some(has) => known && has,
                    None => !known,
                };
                if has
                    && !found
                        .iter()
                        .any(|seen| Arc::ptr_eq(&seen.origin, &input.origin))
                {
                    found.push(input);
                }
            }
            found
                .into_iter()
                .map(|input| Res::Field {
                    input: Arc::clone(input),
                    field: name.to_owned(),
                })
                .collect()
        };
        let lets: Vec<Res> = cx
            .lets
            .iter()
            .rposition(|item| item.name == name && item.from < at)
            .map(Res::Let)
            .into_iter()
            .collect();
        let outputs: Vec<Res> = if cx.outputs_visible {
            cx.outputs
                .iter()
                .position(|item| item.name.as_deref() == Some(name))
                .map(Res::Output)
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        // In an `any` test's predicate a let comes before the rows' fields, unless a binder has
        // the name (`any_values.rs`: a let shadows a binder row's field of its name).
        let order = if cx.in_any && !cx.binders.iter().any(|binder| binder.binding == name) {
            [lets, field(true), outputs, field(false)]
        } else if cx.grouped && cx.after_select && !in_aggregate {
            [outputs, field(true), lets, field(false)]
        } else {
            [field(true), lets, outputs, field(false)]
        };
        for mut candidates in order {
            match candidates.len() {
                0 => {}
                1 => return Ok(candidates.swap_remove(0)),
                _ => return incomplete(self.ast, raw, &format!("an ambiguous name {name}")),
            }
        }
        if self
            .facts
            .lookup(&cx.place, Namespace::Constant, name)
            .is_some()
        {
            return Ok(Res::NotRead);
        }
        incomplete(self.ast, raw, &format!("an unresolved name {name}"))
    }

    fn resolve_dotted(&self, cx: &Cx, parts: &[String], at: (u32, u32), raw: NodeId) -> Built<Res> {
        let [qualifier, field] = parts else {
            return incomplete(self.ast, raw, "a dotted name of more than two parts");
        };
        if let Some(binder) = cx
            .binders
            .iter()
            .rev()
            .find(|input| input.binding == *qualifier)
        {
            return Ok(Res::Field {
                input: Arc::clone(binder),
                field: field.clone(),
            });
        }
        if let Some(input) = cx
            .inputs
            .iter()
            .rev()
            .find(|input| input.binding == *qualifier && input.from <= at)
        {
            return Ok(Res::Field {
                input: Arc::clone(input),
                field: field.clone(),
            });
        }
        if let Some(input) = cx
            .captures
            .iter()
            .rev()
            .find(|input| input.binding == *qualifier)
        {
            return Ok(Res::Field {
                input: Arc::clone(input),
                field: field.clone(),
            });
        }
        if self
            .facts
            .lookup(&cx.place, Namespace::Enum, qualifier)
            .is_some()
        {
            return Ok(Res::NotRead);
        }
        incomplete(
            self.ast,
            raw,
            &format!("an unresolved qualifier {qualifier}"),
        )
    }

    /// The flows of a resolved read, as seen from the read at `expression`.
    fn flows(&mut self, cx: &Cx, expression: Expr, res: &Res, context: &Context) -> Eval {
        let location = location_of(self.ast, expression.raw(), &cx.place);
        self.flows_at(cx, res, context, &location, Some(expression.raw()))
    }

    fn flows_at(
        &mut self,
        cx: &Cx,
        res: &Res,
        context: &Context,
        location: &Arc<SourceLocation>,
        read: Option<NodeId>,
    ) -> Eval {
        if self.numbers.is_some() {
            return Eval {
                fields: self.read_fields(cx, res),
                ..Eval::default()
            };
        }
        let mut eval = Eval::default();
        match res {
            Res::NotRead | Res::Parameter(_) => {}
            Res::Unknown(_) => eval.unknown = true,
            Res::Field { input, field } => match &*input.origin {
                Origin::Source { leaf, source, .. } => eval.values.push(Flow {
                    leaf: Some(Arc::new(Leaf {
                        place: leaf.clone(),
                        source: source.clone(),
                        field: field.clone(),
                    })),
                    transform: context.0,
                    function: context.1.clone(),
                    hops: Vec::new(),
                    location: Arc::clone(location),
                    role: None,
                    relationship: None,
                    occurrence: 0,
                }),
                Origin::Relation {
                    hop,
                    name,
                    place,
                    relation,
                } => {
                    let entry = Hop {
                        kind: *hop,
                        name: name.clone(),
                        place: place.clone(),
                        location: Arc::clone(location),
                        read,
                        output: None,
                    };
                    if let Some(output) = relation.output(field) {
                        let reading = at_output(&entry, output.name.as_ref());
                        eval.values.extend(output.values.iter().map(|value| Flow {
                            location: Arc::clone(location),
                            ..flow_from_value(value, &reading, context)
                        }));
                        eval.rows.extend(
                            carried(&output.rows, &reading, None, false)
                                .into_iter()
                                .map(|row| Flow {
                                    location: Arc::clone(location),
                                    ..flow_of(row)
                                }),
                        );
                    } else {
                        // A name no output of an open relation names
                        // ([`RELATION_FIELD_UNREPRESENTABLE`]).
                        eval.unknown = true;
                    }
                }
                Origin::Unknown { .. } => eval.unknown = true,
            },
            Res::Let(index) => {
                if let Some(item) = cx.lets.get(*index) {
                    let entry = Hop {
                        kind: HopKind::Let,
                        name: item.name.clone(),
                        place: cx.place.clone(),
                        location: Arc::clone(location),
                        read,
                        output: None,
                    };
                    for flow in &item.eval.values {
                        let (transform, function) = composed(context, flow);
                        eval.values.push(Flow {
                            transform,
                            function,
                            hops: prepend(&entry, &flow.hops),
                            location: Arc::clone(location),
                            ..flow.clone()
                        });
                    }
                    eval.rows.extend(item.eval.rows.iter().map(|flow| Flow {
                        hops: prepend(&entry, &flow.hops),
                        location: Arc::clone(location),
                        ..flow.clone()
                    }));
                    eval.unknown |= item.eval.unknown;
                }
            }
            Res::Output(index) => {
                if let Some(output) = cx.outputs.get(*index) {
                    eval.values.extend(output.values.iter().map(|value| Flow {
                        location: Arc::clone(location),
                        ..flow_of_value(value, value.hops.clone(), context)
                    }));
                    eval.rows.extend(output.rows.iter().map(|row| Flow {
                        location: Arc::clone(location),
                        ..flow_of(row.clone())
                    }));
                }
            }
        }
        eval.merged()
    }

    /// The source fields that a read reaches: those of the let or output it names, whole.
    fn read_fields(&mut self, cx: &Cx, res: &Res) -> FieldSet {
        let mut fields = FieldSet::default();
        match res {
            Res::NotRead | Res::Parameter(_) | Res::Unknown(_) => {}
            Res::Field { input, field } => match &*input.origin {
                Origin::Source { leaf, source, .. } => {
                    fields.insert(self.number(leaf, source, field));
                }
                Origin::Relation { relation, .. } => {
                    if let Some(output) = relation.output(field) {
                        fields.extend(&output.fields);
                    }
                }
                Origin::Unknown { .. } => {}
            },
            Res::Let(index) => {
                if let Some(item) = cx.lets.get(*index) {
                    fields.extend(&item.eval.fields);
                }
            }
            Res::Output(index) => {
                if let Some(output) = cx.outputs.get(*index) {
                    fields.extend(&output.fields);
                }
            }
        }
        fields
    }

    /// Each column of an input, in order: its name and source fields.
    fn columns(&mut self, origin: &Origin) -> Vec<(Option<String>, FieldSet)> {
        match origin {
            Origin::Source {
                leaf,
                source,
                fields: Some(fields),
            } => (fields.iter())
                .map(|field| {
                    let mut own = FieldSet::default();
                    own.insert(self.number(leaf, source, field));
                    (Some(field.clone()), own)
                })
                .collect(),
            Origin::Relation { relation, .. } => (relation.outputs.iter())
                .map(|output| (output.name.clone(), output.fields.clone()))
                .collect(),
            Origin::Source { fields: None, .. } | Origin::Unknown { .. } => Vec::new(),
        }
    }

    /// The number of a source's field, the next one when it has none.
    fn number(&mut self, place: &Place, source: &str, field: &str) -> usize {
        let numbers = self.numbers.get_or_insert_default();
        let next = numbers.len();
        let field = (place.module.clone(), source.to_owned(), field.to_owned());
        *numbers.entry(field).or_insert(next)
    }
}

/// A body's scope while it is walked.
struct Cx {
    place: Place,
    name: String,
    inputs: Vec<Arc<Input>>,
    lets: Vec<Let>,
    outputs: Vec<Output>,
    outputs_visible: bool,
    /// GROUP BY: after SELECT a name outside an aggregate reads an output first.
    grouped: bool,
    after_select: bool,
    windows: Vec<(String, Id<NamedWindowDeclaration>)>,
    binders: Vec<Arc<Input>>,
    /// `let o = orders` and `let o = unnest(...)`: a name for a row input a JOIN introduces.
    naming: Vec<(String, Naming)>,
    captures: Vec<Arc<Input>>,
    enclosing: Enclosing,
    /// A SELECT item is walked, where `any(... for o in group)` tests the group.
    select_item: bool,
    /// An `any` test's predicate is walked, where a test of `group` tests rows.
    in_any: bool,
    /// The clause binds relationship calls ([`LineageBuilder::clause`]).
    relationships: bool,
}

impl Cx {
    fn new(place: &Place, name: &str, enclosing: &Enclosing) -> Self {
        Self {
            place: place.clone(),
            name: name.to_owned(),
            inputs: Vec::new(),
            lets: Vec::new(),
            outputs: Vec::new(),
            outputs_visible: false,
            grouped: false,
            after_select: false,
            windows: Vec::new(),
            binders: Vec::new(),
            naming: Vec::new(),
            captures: enclosing.captures.clone(),
            enclosing: enclosing.clone(),
            select_item: false,
            in_any: false,
            relationships: false,
        }
    }

    /// The row a relationship argument names: a binder, an input or a capture.
    fn row(&self, binding: &str) -> Option<Arc<Input>> {
        self.binders
            .iter()
            .rev()
            .chain(self.inputs.iter().rev())
            .chain(self.captures.iter().rev())
            .find(|input| input.binding == binding)
            .cloned()
    }
}

#[derive(Clone)]
enum Naming {
    Relation(String),
    Unnest,
}

enum Step {
    From(SelectFrom),
    Naming(Id<pietto_ast::ast_nodes::QueryLetDeclaration>),
    Join(Id<JoinClause>),
    Filter(Expr),
}

const CONTEXT: Context = (Transform::Identity, None);

/// What a relation body yields: its outputs, its row roles and whether its row is open
/// ([`Relation::open`]).
type Walked = (Vec<Output>, Vec<Row>, bool);

fn join_kind(kind: AuthoredJoinKind, asof: bool) -> String {
    if asof {
        format!("asof_{}", kind.value())
    } else {
        kind.value().to_owned()
    }
}

fn has_window(ast: &Ast, raw: NodeId) -> bool {
    fn visit(ast: &Ast, value: &FieldValue) -> bool {
        match value {
            FieldValue::Leaf => false,
            FieldValue::Node(raw) => {
                ast.kind(*raw) == NodeKind::WindowExpr
                    || ast.fields(*raw).iter().any(|(_, field)| visit(ast, field))
            }
            FieldValue::Tuple(items) => items.iter().any(|item| visit(ast, item)),
        }
    }
    visit(ast, &FieldValue::Node(raw))
}

fn frame_reads(
    builder: &mut LineageBuilder<'_>,
    cx: &mut Cx,
    spec: Id<WindowSpec>,
    registry: &mut Registry,
) -> Built<()> {
    let ast = builder.ast;
    let frame = ast.get(ast.get(spec).frame);
    for bound in frame.start.iter().chain(frame.end.iter()) {
        if let Some(offset) = ast.get(*bound).offset {
            builder.eval(cx, offset, &CONTEXT, registry)?;
        }
    }
    Ok(())
}

/// The hops of a path that passes `entry` and then `hops`. The path inside another table or
/// query is that relation's own, at the output the hop names ([`at_output`]), so the hop into
/// one is the path's last. A relation the check generated (a recursive let's layers; only
/// generated names hold `$`) is no hop: the path passes it to the let the author wrote.
fn prepend(entry: &Hop, hops: &[Hop]) -> Vec<Hop> {
    match entry.kind {
        HopKind::Upstream | HopKind::Import | HopKind::Package => vec![entry.clone()],
        HopKind::Let | HopKind::RelationLet if entry.name.contains('$') => hops.to_vec(),
        HopKind::Let | HopKind::RelationLet => std::iter::once(entry.clone())
            .chain(hops.iter().cloned())
            .collect(),
    }
}

/// `entry` as the hop of a path that reads `output` of the relation it enters: a hop into a
/// table or query names that output, whose own object continues the path; a let's path
/// continues in the same list.
fn at_output(entry: &Hop, output: Option<&String>) -> Hop {
    let enters = matches!(
        entry.kind,
        HopKind::Upstream | HopKind::Import | HopKind::Package
    );
    Hop {
        output: output.filter(|_| enters).cloned(),
        ..entry.clone()
    }
}

/// Rows of an input, entered through `entry`, in `role` when the test that reads the input
/// gives its rows that role. A relation's plain ORDER BY reaches no reader (`relation` rows)
/// but a `collect` of it; an output's own rows, its window and the order of an ordered
/// aggregate, always do. A row of another table or query sits at `entry` in this text; where it
/// is authored is that relation's own.
fn propagated<'r>(
    rows: &'r [Row],
    entry: &'r Hop,
    role: Option<Role>,
    relation: bool,
) -> impl Iterator<Item = Row> + 'r {
    let other = matches!(
        entry.kind,
        HopKind::Upstream | HopKind::Import | HopKind::Package
    );
    rows.iter()
        .filter(move |row| !(relation && row.role == Role::Order))
        .map(move |row| Row {
            role: role.unwrap_or(row.role),
            hops: prepend(entry, &row.hops),
            join: if role.is_some() {
                None
            } else {
                row.join.clone()
            },
            location: if other {
                Arc::clone(&entry.location)
            } else {
                Arc::clone(&row.location)
            },
            leaf: Arc::clone(&row.leaf),
            occurrence: if other { 0 } else { row.occurrence },
        })
}

fn flow_of(row: Row) -> Flow {
    let relationship = row
        .join
        .as_ref()
        .and_then(|(_, relationship)| relationship.clone());
    Flow {
        leaf: Some(row.leaf),
        transform: Transform::Identity,
        function: None,
        hops: row.hops,
        location: row.location,
        role: Some(row.role),
        relationship,
        occurrence: row.occurrence,
    }
}

/// A value read in `context` along `hops`; one that reads no field (a literal, `count()`)
/// keeps its transform and function ([`composed`]).
fn flow_of_value(value: &Value, hops: Vec<Hop>, context: &Context) -> Flow {
    let flow = Flow {
        leaf: value.leaf.clone(),
        transform: value.transform,
        function: value.function.clone(),
        hops,
        location: Arc::clone(&value.location),
        role: None,
        relationship: None,
        occurrence: 0,
    };
    let (transform, function) = composed(context, &flow);
    Flow {
        transform,
        function,
        ..flow
    }
}

fn flow_from_value(value: &Value, entry: &Hop, context: &Context) -> Flow {
    flow_of_value(value, prepend(entry, &value.hops), context)
}

/// The value of an aggregate or window call that reads no field (`count()`, `row_number()`).
fn leafless(transform: Transform, function: &str, ast: &Ast, call: NodeId, place: &Place) -> Flow {
    Flow {
        leaf: None,
        transform,
        function: Some(function.to_owned()),
        hops: Vec::new(),
        location: location_of(ast, call, place),
        role: None,
        relationship: None,
        occurrence: 0,
    }
}

fn with_role(mut flow: Flow, role: Role) -> Flow {
    flow.role = Some(role);
    flow
}

/// Every leaf of a clause, in its role; a read inside `any` or `in` keeps that role. A value
/// that reads no field decides no row role. A read that reaches one leaf as a value and in a row
/// of its own (the order of a collected value or of a window) is one row ([`rows_united`]).
fn row_entries(eval: Eval, role: Role, join_kind: Option<&str>) -> Vec<Row> {
    rows_united(eval.values.into_iter().chain(eval.rows).filter_map(|flow| {
        let role = match flow.role {
            Some(inner @ (Role::Exists | Role::In)) => inner,
            _ => role,
        };
        Some(Row {
            join: (role == Role::Join).then(|| {
                (
                    join_kind.unwrap_or("inner").to_owned(),
                    flow.relationship.clone(),
                )
            }),
            role,
            leaf: flow.leaf?,
            hops: flow.hops,
            location: flow.location,
            occurrence: flow.occurrence,
        })
    }))
}

/// An output's values: those that read a field; or else, unless a read is `unknown`, those that
/// read none (an aggregate or window call, an upstream output without a leaf, each with its
/// path), or one literal.
fn output_of(name: Option<String>, location: Arc<SourceLocation>, eval: Eval) -> Output {
    let value = |flow: &Flow| Value {
        leaf: flow.leaf.clone(),
        transform: match (flow.transform, &flow.leaf) {
            (Transform::Identity | Transform::Rename, Some(leaf))
                if name.as_deref() == Some(leaf.field.as_str()) =>
            {
                Transform::Identity
            }
            (Transform::Identity | Transform::Rename, Some(_)) => Transform::Rename,
            (other, _) => other,
        },
        function: flow.function.clone(),
        hops: flow.hops.clone(),
        location: Arc::clone(&flow.location),
    };
    let mut values: Vec<Value> = eval
        .values
        .iter()
        .filter(|flow| flow.leaf.is_some())
        .map(value)
        .collect();
    if values.is_empty() && !eval.unknown {
        values = eval.values.iter().map(value).collect();
        if values.is_empty() {
            values.push(Value {
                leaf: None,
                transform: Transform::Literal,
                function: None,
                hops: Vec::new(),
                location: Arc::clone(&location),
            });
        }
    }
    // A window key or an aggregate's order that reads one leaf as a value and through a row of
    // the same role is one row.
    let rows = rows_united(eval.rows.into_iter().filter_map(|flow| {
        Some(Row {
            role: flow.role.unwrap_or(Role::Order),
            leaf: flow.leaf?,
            hops: flow.hops,
            location: flow.location,
            join: None,
            occurrence: flow.occurrence,
        })
    }));
    Output {
        name,
        location,
        values,
        rows,
        fields: eval.fields,
    }
}

/// A set operation's column values, by the rule of [`output_of`]: those that read a field,
/// else all of them.
fn operation_values(values: Vec<Value>) -> Vec<Value> {
    if values.iter().any(|value| value.leaf.is_some()) {
        return values
            .into_iter()
            .filter(|value| value.leaf.is_some())
            .collect();
    }
    values
}

/// Each read of a `def` parameter in its body, with the transform its place applies.
fn def_uses(ast: &Ast, expression: Expr, context: &Context, out: &mut Vec<(String, Context)>) {
    let computed = compose(context, &(Transform::Computed, None));
    match expression {
        Expr::NameExpr(id) => out.push((ast.get(id).name.clone(), context.clone())),
        Expr::ParameterRefExpr(id) => out.push((ast.get(id).name.clone(), context.clone())),
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            def_uses(ast, node.when_true, &computed, out);
            def_uses(
                ast,
                node.condition,
                &compose(context, &(Transform::Conditional, None)),
                out,
            );
            def_uses(ast, node.when_false, &computed, out);
        }
        Expr::CallExpr(id) => {
            for argument in &ast.get(id).arguments {
                def_uses(ast, *argument, &computed, out);
            }
        }
        _ => {
            for (_, field) in ast.fields(expression.raw()) {
                let mut nested = Vec::new();
                collect_exprs(ast, &field, &mut nested);
                for inner in nested {
                    def_uses(ast, inner, &computed, out);
                }
            }
        }
    }
}

fn child_nodes(value: &FieldValue, out: &mut Vec<NodeId>) {
    match value {
        FieldValue::Leaf => {}
        FieldValue::Node(raw) => out.push(*raw),
        FieldValue::Tuple(items) => items.iter().for_each(|item| child_nodes(item, out)),
    }
}

fn collect_exprs(ast: &Ast, value: &FieldValue, out: &mut Vec<Expr>) {
    match value {
        FieldValue::Leaf => {}
        FieldValue::Node(raw) => {
            if let Some(expression) = Expr::of(ast, *raw) {
                out.push(expression);
            } else {
                for (_, field) in ast.fields(*raw) {
                    collect_exprs(ast, &field, out);
                }
            }
        }
        FieldValue::Tuple(items) => items.iter().for_each(|item| collect_exprs(ast, item, out)),
    }
}

/// Answers from one parsed single file: its flat namespace of top-level declarations.
pub struct FileFacts<'a> {
    pub ast: &'a Ast,
    pub script: Id<pietto_ast::ast_nodes::Script>,
}

/// The declaration `name` names in `namespace` among the authored declarations of `script`.
pub fn script_lookup(
    ast: &Ast,
    script: Id<pietto_ast::ast_nodes::Script>,
    namespace: Namespace,
    name: &str,
) -> Option<NodeId> {
    let script = ast.get(script);
    let named = |raw: NodeId| ast.node(raw).text_field("name") == Some(name);
    let declared = |admits: fn(&Definition) -> bool| {
        script
            .definitions
            .iter()
            .filter(|definition| admits(definition))
            .map(|definition| definition.raw())
            .find(|raw| named(*raw))
    };
    match namespace {
        Namespace::Relation => declared(|definition| {
            matches!(
                definition,
                Definition::SourceDef(_)
                    | Definition::TableDef(_)
                    | Definition::QueryDef(_)
                    | Definition::SetRelationDef(_)
                    | Definition::BlockRelationDef(_)
            )
        }),
        Namespace::Relationship => script
            .relationship_templates
            .iter()
            .map(|id| id.raw())
            .find(|raw| named(*raw)),
        Namespace::Function => {
            declared(|definition| matches!(definition, Definition::FunctionDef(_)))
        }
        Namespace::Enum => declared(|definition| matches!(definition, Definition::EnumDef(_))),
        Namespace::Constant => script
            .constants
            .iter()
            .map(|id| id.raw())
            .find(|raw| named(*raw)),
    }
}

impl LineageFacts for FileFacts<'_> {
    fn lookup(&self, _module: &Place, namespace: Namespace, name: &str) -> Option<Found> {
        Some(Found {
            node: script_lookup(self.ast, self.script, namespace, name)?,
            place: Place::default(),
        })
    }

    fn source_fields(&self, source: &Found) -> Option<Arc<IndexSet<String>>> {
        let ast = self.ast;
        let Node::SourceDef(node) = ast.node(source.node) else {
            return None;
        };
        let shape = node.shape_name.as_deref()?;
        let script = ast.get(self.script);
        script
            .definitions
            .iter()
            .find_map(|definition| match definition {
                Definition::ShapeDef(id) if ast.get(*id).name == shape => Some(Arc::new(
                    ast.get(*id)
                        .fields()
                        .iter()
                        .map(|field| ast.get(*field).name.clone())
                        .collect(),
                )),
                _ => None,
            })
    }
}

/// The tables and queries of a single file, in declaration order.
pub fn file_relations(ast: &Ast, script: Id<pietto_ast::ast_nodes::Script>) -> Vec<NodeId> {
    ast.get(script)
        .definitions
        .iter()
        .filter(|definition| match definition {
            Definition::TableDef(_) | Definition::QueryDef(_) => true,
            Definition::BlockRelationDef(id) => {
                matches!(ast.get(*id).kind.value(), "table" | "query")
            }
            Definition::SetRelationDef(id) => {
                matches!(ast.get(*id).kind.value(), "table" | "query")
            }
            _ => false,
        })
        .map(|definition| definition.raw())
        .collect()
}
