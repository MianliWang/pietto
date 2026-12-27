//! Mirror of `pietto._project.project_sql_plan_portable` (`src/pietto/_project/project_sql_plan_portable.py`, 1308 lines; Pietto 191f0eed).
//!
//! Python projects any runtime object reflectively (`_ADAPTERS`, `RECORD_RULES`); here each
//! record class implements [`Portable`] and each field type [`Enc`]. Those impls were generated
//! and are kept by hand in `records.rs`; this module holds the encoder and the
//! hand-written reads `_fields` makes by content.
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Weak};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{self as ast, Ast, AstNode, Id, NodeId, NodeKind};
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_observe::_project::project_sql_plan_portable_schema::{
    self as schema, Data, Document, Field, Record, RecordRule, Ref, Tag, Value,
};
use pietto_observe::_project::project_sql_plan_pure_boundary as pure;
use pyvalue::PyStr;

use crate::_project::project_sql_plan::Raised;
use crate::_project::project_sql_plan_requirements as reports;
use crate::_project::project_sql_plan_rewrites::{ProjectSQLRewrite, check_project_sql_rewrite};
use crate::_project::project_sql_plan_source_maps as maps;
use crate::_project::project_sql_plan_target_assessment as targets;
use crate::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOrUnavailable;

mod records;

/// py: `_project/project_sql_plan_portable.py:121`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeIssue {
    /// `INVALID_REQUEST`
    InvalidRequest,
    /// `UNSUPPORTED_VALUE`
    UnsupportedValue,
    /// `RESOURCE_LIMIT`
    ResourceLimit,
    /// `CORRESPONDENCE`
    Correspondence,
}
impl RuntimeIssue {
    pub const ALL: &'static [Self] = &[
        Self::InvalidRequest,
        Self::UnsupportedValue,
        Self::ResourceLimit,
        Self::Correspondence,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_runtime_request",
            Self::UnsupportedValue => "unsupported_transport_value",
            Self::ResourceLimit => "transport_resource_limit",
            Self::Correspondence => "runtime_document_correspondence",
        }
    }
}
impl PartialOrd for RuntimeIssue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RuntimeIssue {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_portable.py:128` (a `ValueError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError {
    pub issue: RuntimeIssue,
}
impl TransportError {
    /// `str(error)`.
    pub const MESSAGE: &'static str =
        "Portable observation requires supported, current verified inputs.";

    /// py: line 129
    pub fn new(issue: RuntimeIssue) -> Self {
        Self { issue }
    }
}

/// What `build_project_sql_plan_portable` raises: its `TransportError`, or an exception its
/// handlers let through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortableRaise {
    Transport(TransportError),
    Other(Raised),
}
impl From<TransportError> for PortableRaise {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}
impl From<PortableRaise> for Raised {
    fn from(raise: PortableRaise) -> Self {
        match raise {
            PortableRaise::Transport(_) => Raised::new("TransportError", TransportError::MESSAGE),
            PortableRaise::Other(raised) => raised,
        }
    }
}

pub(crate) type R<T> = Result<T, TransportError>;

fn issue(issue: RuntimeIssue) -> TransportError {
    TransportError::new(issue)
}

pub(crate) fn unsupported() -> TransportError {
    issue(RuntimeIssue::UnsupportedValue)
}

fn limit() -> TransportError {
    issue(RuntimeIssue::ResourceLimit)
}

/// py: `_project/project_sql_plan_portable.py:137`
pub struct _Context {
    pub verification: Arc<ProjectSQLPlanVerification>,
    pub report: Arc<reports::ProjectSQLRequirementVerification>,
    pub source_map: Arc<maps::ProjectSQLSourceMapVerification>,
    pub assessment: Option<Arc<targets::ProjectSQLTargetAssessmentVerification>>,
    /// A rewritten statement's certificates (Phase88), checked against the plan: the root is
    /// then `rewritten_observation`, which also records them. A conformance aid, no contract.
    pub rewrite: Option<Arc<ProjectSQLRewrite>>,
}
impl PartialEq for _Context {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _Context {}
impl std::hash::Hash for _Context {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_portable.py:145`. Python's `__init__` raises `TypeError`
/// (rooted construction only): build one with [`build_project_sql_plan_portable`].
pub struct ProjectSQLPlanPortable {
    pub context: Arc<_Context>,
    pub document: Arc<Document>,
    pub canonical_bytes: Vec<u8>,
    /// Each record's ref and the identity of the object it encodes.
    pub bindings: Vec<(Ref, Key)>,
}
impl PartialEq for ProjectSQLPlanPortable {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanPortable {}
impl std::hash::Hash for ProjectSQLPlanPortable {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_portable.py:156`
pub struct ProjectSQLPlanPortableVerification {
    pub product: Arc<ProjectSQLPlanPortable>,
    pub verification: Arc<ProjectSQLPlanVerification>,
    pub assessment: Option<Arc<targets::ProjectSQLTargetAssessmentVerification>>,
    pub issues: Vec<RuntimeIssue>,
}
impl PartialEq for ProjectSQLPlanPortableVerification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanPortableVerification {}
impl std::hash::Hash for ProjectSQLPlanPortableVerification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLPlanPortableVerification {
    /// py: line 163
    pub fn verified(&self) -> bool {
        self.issues.is_empty()
    }
}

/// The exception classes `build_project_sql_plan_portable` turns into INVALID_REQUEST (the
/// resource classes become RESOURCE_LIMIT); any other class escapes.
fn transport(raised: Raised) -> PortableRaise {
    match raised.class {
        "AttributeError" | "KeyError" | "IndexError" | "TypeError" | "ValueError" => {
            issue(RuntimeIssue::InvalidRequest).into()
        }
        "MemoryError" | "RecursionError" | "OverflowError" => limit().into(),
        _ => PortableRaise::Other(raised),
    }
}

/// py: `_project/project_sql_plan_portable.py:167`
pub fn _context(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
    report: Option<&Arc<reports::ProjectSQLRequirementVerification>>,
    source_map: Option<&Arc<maps::ProjectSQLSourceMapVerification>>,
    assessment: Option<&Arc<targets::ProjectSQLTargetAssessmentVerification>>,
    rewrite: Option<&Arc<ProjectSQLRewrite>>,
) -> Result<Arc<_Context>, PortableRaise> {
    let report = match (report, assessment) {
        (Some(report), _) => report.clone(),
        (None, Some(assessment)) => assessment.assessment.report_verification.clone(),
        (None, None) => {
            let value = reports::build_project_sql_requirement_report(ast, verification)
                .map_err(transport)?;
            reports::verify_project_sql_requirement_report(ast, &value, verification)
                .map_err(transport)?
        }
    };
    let source_map = match source_map {
        Some(source_map) => source_map.clone(),
        None => {
            let value = maps::build_project_sql_source_map(ast, verification).map_err(transport)?;
            maps::verify_project_sql_source_map(ast, &value, verification).map_err(transport)?
        }
    };
    let context = Arc::new(_Context {
        verification: verification.clone(),
        report,
        source_map,
        assessment: assessment.cloned(),
        rewrite: rewrite.cloned(),
    });
    _check_context(ast, &context, verification, assessment)?;
    Ok(context)
}

/// py: `_project/project_sql_plan_portable.py:186`
pub fn _check_context(
    ast: &Ast,
    context: &_Context,
    verification: &Arc<ProjectSQLPlanVerification>,
    assessment: Option<&Arc<targets::ProjectSQLTargetAssessmentVerification>>,
) -> Result<(), PortableRaise> {
    let invalid = || PortableRaise::from(issue(RuntimeIssue::InvalidRequest));
    let same_assessment = match (&context.assessment, assessment) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    if !Arc::ptr_eq(&context.verification, verification) || !same_assessment {
        return Err(invalid());
    }
    let report = &context.report;
    if !Arc::ptr_eq(&report.source_verification, verification)
        || !report.verified()
        || !reports::verify_project_sql_requirement_report(ast, &report.report, verification)
            .map_err(transport)?
            .verified()
    {
        return Err(invalid());
    }
    let source_map = &context.source_map;
    if !Arc::ptr_eq(&source_map.source_verification, verification)
        || !source_map.verified()
        || !maps::verify_project_sql_source_map(ast, &source_map.source_map, verification)
            .map_err(transport)?
            .verified()
    {
        return Err(invalid());
    }
    if let Some(assessment) = assessment
        && (!Arc::ptr_eq(&assessment.source_verification, verification)
            || !assessment.verified()
            || !targets::verify_project_sql_target_assessment(
                ast,
                &assessment.assessment,
                verification,
                &assessment.request,
            )
            .map_err(transport)?
            .verified())
    {
        return Err(invalid());
    }
    // The closed schema has no header parameter, nor a nested relation value: a plan with a
    // parameter, a Collect read or an Unnest stays outside it.
    let PlanOrUnavailable::ProjectSQLPlan(plan) = &verification.plan else {
        // `plan.parameters` of an unavailable plan: AttributeError.
        return Err(invalid());
    };
    if !plan.parameters.is_empty() || !plan.collects.is_empty() || !plan.unnests.is_empty() {
        return Err(unsupported().into());
    }
    // Only certificates that the independent check accepts are observed.
    if let Some(rewrite) = &context.rewrite
        && check_project_sql_rewrite(ast, plan, rewrite).is_err()
    {
        return Err(invalid());
    }
    Ok(())
}

/// py: `_project/project_sql_plan_portable.py:231`
pub fn build_project_sql_plan_portable(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
    report: Option<&Arc<reports::ProjectSQLRequirementVerification>>,
    source_map: Option<&Arc<maps::ProjectSQLSourceMapVerification>>,
    assessment: Option<&Arc<targets::ProjectSQLTargetAssessmentVerification>>,
) -> Result<Arc<ProjectSQLPlanPortable>, PortableRaise> {
    _product(
        ast,
        _context(ast, verification, report, source_map, assessment, None)?,
    )
}

/// The observation of a statement that `rewrite` rewrites: the default observation's records
/// under a `rewritten_observation` root, which also holds `rewrite` (checked against the plan).
pub fn build_project_sql_plan_rewrite_portable(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
    rewrite: &Arc<ProjectSQLRewrite>,
) -> Result<Arc<ProjectSQLPlanPortable>, PortableRaise> {
    _product(
        ast,
        _context(ast, verification, None, None, None, Some(rewrite))?,
    )
}

/// Encode a checked context, evaluate its document and check that it corresponds.
fn _product(
    ast: &Ast,
    context: Arc<_Context>,
) -> Result<Arc<ProjectSQLPlanPortable>, PortableRaise> {
    let (document, bindings) = _encode_context(ast, &context)?;
    let outcome = pure::evaluate_project_sql_plan_document(&document);
    if outcome.status == pure::Status::ResourceLimit {
        return Err(limit().into());
    }
    let (pure::Status::Ok, Some(canonical_bytes)) = (outcome.status, outcome.canonical_bytes)
    else {
        return Err(unsupported().into());
    };
    let product = ProjectSQLPlanPortable {
        context,
        document: Arc::new(document),
        canonical_bytes,
        bindings,
    };
    if !_corresponds(ast, &product)? {
        return Err(issue(RuntimeIssue::Correspondence).into());
    }
    Ok(Arc::new(product))
}

/// py: `_project/project_sql_plan_portable.py:265`
pub fn verify_project_sql_plan_portable(
    ast: &Ast,
    product: &Arc<ProjectSQLPlanPortable>,
    verification: &Arc<ProjectSQLPlanVerification>,
    assessment: Option<&Arc<targets::ProjectSQLTargetAssessmentVerification>>,
) -> Result<Arc<ProjectSQLPlanPortableVerification>, Raised> {
    let checked = (|| -> Result<Vec<RuntimeIssue>, PortableRaise> {
        _check_context(ast, &product.context, verification, assessment)?;
        let outcome = pure::evaluate_project_sql_plan_document(&product.document);
        Ok(
            if outcome.status != pure::Status::Ok
                || outcome.canonical_bytes.as_deref() != Some(product.canonical_bytes.as_slice())
                || !_corresponds(ast, product)?
            {
                vec![RuntimeIssue::Correspondence]
            } else {
                Vec::new()
            },
        )
    })();
    let issues = match checked {
        Ok(issues) => issues,
        Err(PortableRaise::Transport(error)) => vec![error.issue],
        Err(PortableRaise::Other(raised)) => return Err(raised),
    };
    Ok(Arc::new(ProjectSQLPlanPortableVerification {
        product: product.clone(),
        verification: verification.clone(),
        assessment: assessment.cloned(),
        issues,
    }))
}

/// A record the encoder reaches: a runtime object, an AST node, or a node's `span`.
#[derive(Clone)]
pub enum Obj {
    Rec(Arc<dyn Portable>),
    Node(NodeId),
    Span(NodeId),
    /// A record held by value (a copy here), with the identity its value stands for.
    Value(Key, Arc<dyn Portable>),
}

/// An encoded object's identity (Python's `id(value)`): its address and Rust type, or its node.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Rec(usize, &'static str),
    Node(NodeId),
    Span(NodeId),
    /// A value object a node field holds (an extra `*_span`, a `WindowExpr`'s `identity`).
    NodeField(NodeId, &'static str),
    /// A value-held record, by its value.
    Value(String),
}

impl Obj {
    fn key(&self) -> Key {
        match self {
            Obj::Rec(record) => {
                Key::Rec(Arc::as_ptr(record).cast::<()>() as usize, record.type_key())
            }
            Obj::Node(raw) => Key::Node(*raw),
            Obj::Span(raw) => Key::Span(*raw),
            Obj::Value(key, _) => key.clone(),
        }
    }
}

/// One value `_encode_context`'s `encode` writes.
pub trait Enc {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value>;
}

/// A record class: `_fields(value)`.
pub trait Portable: 'static {
    /// The Rust type, part of the identity key.
    fn type_key(&self) -> &'static str;
    /// `_fields(value)[0]`.
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str>;
    /// `_fields(value)[1]`, encoded in order.
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>>;
}

static RULES: LazyLock<HashMap<&'static str, &'static RecordRule>> = LazyLock::new(|| {
    schema::RECORD_RULES
        .iter()
        .map(|(kind, rule)| (*kind, rule))
        .collect()
});

/// `_encode_context`'s state.
pub struct Encoder<'a> {
    pub ast: &'a Ast,
    pending: VecDeque<(Ref, Obj, &'static str)>,
    identities: HashMap<Key, Ref>,
    counts: HashMap<&'static str, usize>,
    bindings: Vec<(Ref, Key)>,
    value_count: usize,
    text_bytes: usize,
    edge_count: usize,
    spans: Option<HashMap<ast::Span, (NodeId, Option<&'static str>)>>,
    windows: Option<HashMap<WindowFunctionIdentity, NodeId>>,
    origins: Option<HashMap<(ast::Span, WindowFunctionIdentity), NodeId>>,
    /// A plan window policy's specification, modifiers, named use and frame policy's identity
    /// (by address): the window's `effective` node, whose identity object Python's analysis
    /// copied into them.
    held: HashMap<usize, NodeId>,
    shared_spans: Option<HashMap<(NodeKind, ast::Span), NodeId>>,
    extra_spans: Option<HashMap<(NodeKind, &'static str, ast::Span), NodeId>>,
}

impl<'a> Encoder<'a> {
    fn new(ast: &'a Ast) -> Self {
        Self {
            ast,
            pending: VecDeque::new(),
            identities: HashMap::new(),
            counts: HashMap::new(),
            bindings: Vec::new(),
            value_count: 0,
            text_bytes: 0,
            edge_count: 0,
            spans: None,
            windows: None,
            origins: None,
            held: HashMap::new(),
            shared_spans: None,
            extra_spans: None,
        }
    }

    fn kind_of(&self, obj: &Obj) -> R<&'static str> {
        match obj {
            Obj::Rec(record) => record.kind(self),
            Obj::Node(raw) => records::node_kind(self.ast, *raw),
            Obj::Span(_) => Ok("span"),
            Obj::Value(_, record) => record.kind(self),
        }
    }

    /// `reference(value)`.
    fn reference(&mut self, obj: Obj) -> R<Ref> {
        let key = obj.key();
        if let Some(previous) = self.identities.get(&key) {
            return Ok(previous.clone());
        }
        let kind = self.kind_of(&obj)?;
        let domain = RULES.get(kind).ok_or_else(unsupported)?.domain;
        let count = self.counts.entry(domain).or_insert(0);
        let r#ref = Ref {
            domain: PyStr::from(domain),
            position: *count,
        };
        *count += 1;
        self.identities.insert(key.clone(), r#ref.clone());
        self.bindings.push((r#ref.clone(), key));
        if self.bindings.len() > schema::MAX_RECORDS {
            return Err(limit());
        }
        self.pending.push_back((r#ref.clone(), obj, kind));
        Ok(r#ref)
    }

    /// `encode(value, depth)`.
    pub fn encode<T: Enc + ?Sized>(&mut self, value: &T, depth: usize) -> R<Value> {
        self.count(depth)?;
        value.enc(self, depth)
    }

    /// `encode`'s counters, for a value about to be written.
    fn count(&mut self, depth: usize) -> R<()> {
        self.value_count += 1;
        if self.value_count > schema::MAX_EDGES * 8 || depth > schema::MAX_DEPTH {
            return Err(limit());
        }
        Ok(())
    }

    /// `schema.Field(name, encode(item))`.
    pub fn field<T: Enc + ?Sized>(&mut self, name: &'static str, value: &T) -> R<Field> {
        Ok(Field {
            name: PyStr::from(name),
            value: self.encode(value, 0)?,
        })
    }

    /// `schema.Field(name, encode(item))` for an optional borrowed value.
    pub fn optional<T: Enc + ?Sized>(&mut self, name: &'static str, value: Option<&T>) -> R<Field> {
        let value = match value {
            Some(value) => self.encode(value, 0)?,
            None => {
                self.count(0)?;
                value_of(Tag::Absent, Data::None)
            }
        };
        Ok(Field {
            name: PyStr::from(name),
            value,
        })
    }

    /// `schema.Field(name, encode(tuple(items)))` for a tuple a read builds.
    pub fn sequence<T: Enc + ?Sized>(&mut self, name: &'static str, items: &[&T]) -> R<Field> {
        self.count(0)?;
        if items.len() > schema::MAX_EDGES {
            return Err(limit());
        }
        let items = items
            .iter()
            .map(|item| self.encode(*item, 1))
            .collect::<R<Vec<_>>>()?;
        Ok(Field {
            name: PyStr::from(name),
            value: value_of(Tag::Sequence, Data::Items(items)),
        })
    }

    /// A record value: `schema.Value(Tag.REF, reference(value))`.
    pub fn record(&mut self, record: Arc<dyn Portable>) -> R<Value> {
        self.reach(Obj::Rec(record))
    }

    /// An AST node value.
    pub fn node(&mut self, raw: NodeId) -> R<Value> {
        self.reach(Obj::Node(raw))
    }

    /// The `span` field of node `raw` (a `Span` record of its own).
    pub fn span(&mut self, raw: NodeId) -> R<Field> {
        self.count(0)?;
        Ok(Field {
            name: PyStr::from("span"),
            value: {
                let raw = self.span_node(raw);
                self.reach(Obj::Span(raw))?
            },
        })
    }

    /// `encode(None)`'s value.
    pub fn absent(&mut self) -> R<Value> {
        Ok(value_of(Tag::Absent, Data::None))
    }

    /// The first node (arena order) whose `span` equals `span`.
    fn span_owner(&mut self, span: &ast::Span) -> Option<(NodeId, Option<&'static str>)> {
        if self.spans.is_none() {
            let mut index = HashMap::new();
            for raw in self.ast.ids() {
                if let Some(span) = self.ast.node(raw).span() {
                    index.entry(span.clone()).or_insert((raw, None));
                }
                for (name, span) in records::node_extra_spans(self.ast, raw) {
                    if let Some(span) = span {
                        index.entry(span.clone()).or_insert((raw, Some(name)));
                    }
                }
            }
            self.spans = Some(index);
        }
        self.spans
            .as_ref()
            .and_then(|index| index.get(span).copied())
    }

    /// The node whose `span` object node `raw` holds (Python shares span objects). A
    /// `dataclasses.replace` copy (a normalized definition) keeps its original's, and the nodes
    /// of one fold chain share one (`BinaryExpr(span=span, ...)`): the first node, in arena
    /// order, of the same kind with an equal span. A normalized `LetClause` is built with its
    /// first scalar binding's span (`LetClause(span=scalar_bindings[0].span, ...)`); a parsed
    /// one also spans its `let`, so never equals it. A relation block's definition view keeps
    /// the block's span. A node with a `CallExpr`'s span shares the call's (below). shortcut: the parser gives each fold of a chain of three or more
    /// comparisons its own equal span, which this shares.
    fn span_node(&mut self, raw: NodeId) -> NodeId {
        let ast = self.ast;
        let mut raw = raw;
        if let Some(clause) = ast.cast::<ast::LetClause>(raw)
            && let Some(first) = ast.get(clause).bindings.first()
            && ast.node(first.raw()).span() == ast.node(raw).span()
        {
            raw = first.raw();
        }
        // An existence generator's ON clause takes its predicate's span
        // (`JoinOnClause(span=expression.predicate.span)`); a parsed one also spans its `on`.
        if let Some(on) = ast.cast::<ast::JoinOnClause>(raw) {
            let expression = ast.get(on).expression.raw();
            if ast.node(expression).span() == ast.node(raw).span() {
                raw = expression;
            }
        }
        let Some(span) = ast.node(raw).span() else {
            return raw;
        };
        // Nodes built with another kind's span object: a relation block's definition view, an
        // existence generator's join (`JoinClause(span=condition.span)`: an `AnyExpr` or its
        // `not`; a parsed one also spans its `join`) and a query `let` declaration's binding
        // (`LetBinding(span=node.span, ...)`).
        let shares: &[NodeKind] = match ast.kind(raw) {
            NodeKind::QueryDef | NodeKind::TableDef | NodeKind::SetRelationDef => {
                &[NodeKind::BlockRelationDef, NodeKind::LetRelationDef]
            }
            NodeKind::JoinClause => &[NodeKind::AnyExpr, NodeKind::UnaryExpr],
            NodeKind::LetBinding => &[NodeKind::QueryLetDeclaration],
            _ => &[],
        };
        let kind = shares
            .iter()
            .copied()
            .find(|&other| self.shared_span(other, span).is_some())
            .unwrap_or(ast.kind(raw));
        // A relationship call's expansion and a constructor call's rewrite take the call's span
        // (`replace(expanded, span=rebuilt.span)`, `replace(chosen, span=call.span)`); a parsed
        // clause around a call (an `order by` item) has its own.
        if kind != NodeKind::CallExpr
            && ast::Expr::admits(kind)
            && let Some(call) = self.shared_span(NodeKind::CallExpr, span)
        {
            return call;
        }
        self.shared_span(kind, span).unwrap_or(raw)
    }

    /// The first node, in arena order, of `kind` with span `span`.
    fn shared_span(&mut self, kind: NodeKind, span: &ast::Span) -> Option<NodeId> {
        let ast = self.ast;
        let index = self.shared_spans.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for item in ast.ids() {
                if let Some(span) = ast.node(item).span() {
                    index.entry((ast.kind(item), span.clone())).or_insert(item);
                }
            }
            index
        });
        index.get(&(kind, span.clone())).copied()
    }

    /// The first `WindowExpr` node, in arena order, whose `identity` is `identity`.
    fn window_node(&mut self, identity: &WindowFunctionIdentity) -> Option<NodeId> {
        let ast = self.ast;
        self.windows
            .get_or_insert_with(|| {
                let mut index = HashMap::new();
                for raw in ast.ids() {
                    if let Some(window) = ast.cast::<ast::WindowExpr>(raw) {
                        index.entry(ast.get(window).identity.clone()).or_insert(raw);
                    }
                }
                index
            })
            .get(identity)
            .copied()
    }

    /// The parser's `WindowExpr` whose identity object `WindowExpr` `raw` holds. An inlined
    /// argument's copy keeps it and gives each node its own occurrence: the first, in arena
    /// order, with an equal identity and a span equal but for its occurrence. The parser's
    /// copy of a comparison chain's operand (`_copy`: one occurrence for the whole copy) and a
    /// `replace` copy are `raw`'s own (`span_node` shares the latter).
    /// shortcut: an inlined copy of a chain's operand copy, or of a function body's window
    /// (it takes the call's span), maps to the wrong origin; upgrade if a document differs.
    fn window_origin(&mut self, raw: NodeId) -> NodeId {
        let ast = self.ast;
        let key = |window: ast::Id<ast::WindowExpr>| {
            let node = ast.get(window);
            let span = ast::Span {
                occurrence: 0,
                ..node.span.clone()
            };
            (span, node.identity.clone())
        };
        let Some(window) = ast.cast::<ast::WindowExpr>(raw) else {
            return raw;
        };
        let occurrence = ast.get(window).span.occurrence;
        let call = ast.node(ast.get(window).call.raw()).span();
        if occurrence == 0 || call.map(|span| span.occurrence) == Some(occurrence) {
            return raw;
        }
        let origins = self.origins.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for item in ast.ids() {
                if let Some(window) = ast.cast::<ast::WindowExpr>(item) {
                    index.entry(key(window)).or_insert(item);
                }
            }
            index
        });
        origins.get(&key(window)).copied().unwrap_or(raw)
    }

    /// The node whose extra `name` span object (equal to `span`) node `raw` holds: a copy
    /// (`dataclasses.replace`, an inlined argument's `occurrence` copy) keeps its original's,
    /// so the first node, in arena order, of the same kind with an equal `name` span. The
    /// parser's copy of a comparison chain's operand builds its own (another occurrence).
    fn extra_owner(&mut self, raw: NodeId, name: &'static str, span: &ast::Span) -> NodeId {
        let ast = self.ast;
        let index = self.extra_spans.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for item in ast.ids() {
                for (field, value) in records::node_extra_spans(ast, item) {
                    if let Some(value) = value {
                        index
                            .entry((ast.kind(item), field, value.clone()))
                            .or_insert(item);
                    }
                }
            }
            index
        });
        index
            .get(&(ast.kind(raw), name, span.clone()))
            .copied()
            .unwrap_or(raw)
    }

    /// The `AnyExpr` an existence generator's join `raw` was built from, by its span.
    fn existence_any(&mut self, raw: NodeId) -> Option<NodeId> {
        let ast = self.ast;
        ast.cast::<ast::JoinClause>(raw)?;
        let condition = self.span_node(raw);
        let any = match ast.cast::<ast::UnaryExpr>(condition) {
            Some(not) => ast.get(not).operand.raw(),
            None => condition,
        };
        ast.cast::<ast::AnyExpr>(any).map(|_| any)
    }

    /// An extra `*_span` field `name` of node `raw`.
    pub fn extra_span(
        &mut self,
        raw: NodeId,
        name: &'static str,
        span: Option<&ast::Span>,
    ) -> R<Field> {
        self.count(0)?;
        let value = match span {
            Some(span) => {
                // An existence generator's join holds its `AnyExpr`'s `binding_span` object.
                let (owner, key) = match self.existence_any(raw) {
                    Some(any) if name == "target_binding_span" => {
                        (self.extra_owner(any, "binding_span", span), "binding_span")
                    }
                    _ => (self.extra_owner(raw, name, span), name),
                };
                self.reach(Obj::Value(
                    Key::NodeField(owner, key),
                    Arc::new(span.clone()),
                ))?
            }
            None => value_of(Tag::Absent, Data::None),
        };
        Ok(Field {
            name: PyStr::from(name),
            value,
        })
    }

    pub(crate) fn reach(&mut self, obj: Obj) -> R<Value> {
        self.edge()?;
        let r#ref = self.reference(obj)?;
        Ok(value_of(Tag::Ref, Data::Ref(r#ref)))
    }

    /// An object outside `_ADAPTERS` in a REF position: `_fields` raises UNSUPPORTED_VALUE.
    pub fn unsupported_ref(&mut self) -> R<Value> {
        self.edge()?;
        Err(unsupported())
    }

    fn edge(&mut self) -> R<()> {
        self.edge_count += 1;
        if self.edge_count > schema::MAX_EDGES {
            return Err(limit());
        }
        Ok(())
    }

    /// `schema.Value(Tag.ENUM, value.value)`.
    pub fn enum_value(&mut self, value: &str) -> R<Value> {
        Ok(value_of(Tag::Enum, Data::Text(PyStr::from(value))))
    }

    /// `schema.Value(Tag.TEXT, value)` with its limits.
    pub fn text(&mut self, value: &str) -> R<Value> {
        if value.chars().count() > schema::MAX_TEXT {
            return Err(limit());
        }
        self.text_bytes += value.len();
        if self.text_bytes > schema::MAX_BYTES {
            return Err(limit());
        }
        Ok(value_of(Tag::Text, Data::Text(PyStr::from(value))))
    }

    /// `schema.Value(Tag.INTEGER, str(value))` (`abs(value) < 10**MAX_DIGITS` always holds).
    pub fn integer(&mut self, value: impl std::fmt::Display) -> R<Value> {
        Ok(value_of(
            Tag::Integer,
            Data::Text(PyStr::from(value.to_string())),
        ))
    }

    /// The `span` record of node `raw`.
    fn span_fields(&mut self, raw: NodeId) -> R<Vec<Field>> {
        let span = self.ast.node(raw).span().ok_or_else(unsupported)?.clone();
        Ok(vec![
            self.optional("path", span.path.as_deref())?,
            self.field("line", &span.line)?,
            self.field("column", &span.column)?,
            self.field("end_line", &span.end_line)?,
            self.field("end_column", &span.end_column)?,
        ])
    }
}

fn value_of(tag: Tag, data: Data) -> Value {
    Value { tag, data }
}

/// py: `_project/project_sql_plan_portable.py:426`
pub fn _encode_context(ast: &Ast, context: &Arc<_Context>) -> R<(Document, Vec<(Ref, Key)>)> {
    #[cfg(test)]
    pietto_semantic::forge_counters::hit("project_sql_plan_portable._encode_context");
    let mut e = Encoder::new(ast);
    if let PlanOrUnavailable::ProjectSQLPlan(plan) = &context.verification.plan {
        for policy in &plan.window_policies {
            let Some(window) = plan
                .windows
                .iter()
                .find(|w| Arc::ptr_eq(&w.r#ref, &policy.window))
            else {
                continue;
            };
            let node = window.effective.raw();
            e.held.insert(addr(&*policy.specification), node);
            e.held
                .insert(addr(&*policy.specification.function_policy.identity), node);
            if let Some(modifiers) = &policy.modifiers {
                e.held.insert(addr(&**modifiers), node);
            }
            if let Some(named_use) = &policy.named_use {
                e.held.insert(addr(&**named_use), node);
            }
        }
    }
    e.reference(Obj::Rec(context.clone()))?;
    let mut out = Vec::new();
    while let Some((r#ref, obj, kind)) = e.pending.pop_front() {
        let fields = match obj {
            Obj::Rec(record) => record.fields(&mut e, kind)?,
            Obj::Node(raw) => records::node_fields(&mut e, raw, kind)?,
            Obj::Span(raw) => e.span_fields(raw)?,
            Obj::Value(_, record) => record.fields(&mut e, kind)?,
        };
        out.push(Record {
            kind: PyStr::from(kind),
            r#ref,
            fields,
        });
    }
    Ok((
        Document {
            format: PyStr::from(schema::FORMAT),
            records: out,
        },
        e.bindings,
    ))
}

/// py: `_project/project_sql_plan_portable.py:517`. Python re-reads each bound original's
/// fields and matches them against its record; the Rust objects are immutable, so encoding the
/// same context again and comparing documents and bound identities is the same check.
pub fn _corresponds(ast: &Ast, product: &ProjectSQLPlanPortable) -> Result<bool, PortableRaise> {
    #[cfg(test)]
    pietto_semantic::forge_counters::hit("project_sql_plan_portable._corresponds");
    let records = &product.document.records;
    if records.len() != product.bindings.len() || records.is_empty() {
        return Ok(false);
    }
    let (document, bindings) = _encode_context(ast, &product.context)?;
    Ok(document == *product.document && bindings == product.bindings)
}

impl Portable for _Context {
    fn type_key(&self) -> &'static str {
        "_Context"
    }
    fn kind(&self, _: &Encoder<'_>) -> R<&'static str> {
        Ok(if self.rewrite.is_some() {
            "rewritten_observation"
        } else {
            "observation"
        })
    }
    fn fields(&self, e: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> {
        let mut fields = vec![
            e.field("plan", &self.verification.plan)?,
            e.field("report", &self.report.report)?,
            e.field("source_map", &self.source_map.source_map)?,
            e.optional(
                "assessment",
                self.assessment.as_ref().map(|a| &a.assessment),
            )?,
        ];
        if let Some(rewrite) = &self.rewrite {
            fields.push(e.field("rewrite", rewrite)?);
        }
        Ok(fields)
    }
}

// Field types.

impl Enc for bool {
    fn enc(&self, _: &mut Encoder<'_>, _: usize) -> R<Value> {
        Ok(value_of(Tag::Boolean, Data::Bool(*self)))
    }
}

macro_rules! integers {
    ($($t:ty),*) => {$(
        impl Enc for $t {
            fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
                e.integer(self)
            }
        }
    )*};
}
integers!(i32, i64, u32, u64, usize);

impl Enc for pyvalue::PyInt {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        // `abs(value) >= 10**MAX_DIGITS`: RESOURCE_LIMIT.
        if self.digit_count() > schema::MAX_DIGITS {
            return Err(limit());
        }
        e.integer(self.decimal_unlimited())
    }
}

impl Enc for f64 {
    fn enc(&self, _: &mut Encoder<'_>, _: usize) -> R<Value> {
        if !self.is_finite() {
            return Err(unsupported());
        }
        Ok(value_of(
            Tag::Float,
            Data::Text(PyStr::from(pyvalue::float::hex(*self))),
        ))
    }
}

impl Enc for str {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        e.text(self)
    }
}

impl Enc for String {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        e.text(self)
    }
}

/// A str that may hold a lone surrogate: Python's `value.encode("utf-8")` raises for it, a
/// `ValueError` that `build_project_sql_plan_portable` turns into INVALID_REQUEST.
impl Enc for PyStr {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        match self.as_str() {
            Some(text) => e.text(text),
            None if self.len() > schema::MAX_TEXT => Err(limit()),
            None => Err(issue(RuntimeIssue::InvalidRequest)),
        }
    }
}

impl<T: Enc> Enc for Option<T> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        match self {
            Some(value) => value.enc(e, depth),
            None => Ok(value_of(Tag::Absent, Data::None)),
        }
    }
}

/// A record held by reference: Python's object identity is the `Arc`'s pointee.
impl<T: Portable> Enc for Arc<T> {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        e.record(self.clone())
    }
}

/// A back reference to a record the graph keeps alive.
impl<T: Portable> Enc for Weak<T> {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        match self.upgrade() {
            Some(record) => e.record(record),
            None => e.unsupported_ref(),
        }
    }
}

impl<T: Enc + ?Sized> Enc for &T {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        (**self).enc(e, depth)
    }
}

impl<T: Enc> Enc for [T] {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        if self.len() > schema::MAX_EDGES {
            return Err(limit());
        }
        let items = self
            .iter()
            .map(|item| e.encode(item, depth + 1))
            .collect::<R<Vec<_>>>()?;
        Ok(value_of(Tag::Sequence, Data::Items(items)))
    }
}

impl<T: Enc> Enc for Vec<T> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        self.as_slice().enc(e, depth)
    }
}

impl<T: Enc, const N: usize> Enc for [T; N] {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        self.as_slice().enc(e, depth)
    }
}

impl<A: Enc> Enc for (A,) {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        let items = vec![e.encode(&self.0, depth + 1)?];
        Ok(value_of(Tag::Sequence, Data::Items(items)))
    }
}

impl<A: Enc, B: Enc> Enc for (A, B) {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        let items = vec![e.encode(&self.0, depth + 1)?, e.encode(&self.1, depth + 1)?];
        Ok(value_of(Tag::Sequence, Data::Items(items)))
    }
}

impl<A: Enc, B: Enc, C: Enc> Enc for (A, B, C) {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        let items = vec![
            e.encode(&self.0, depth + 1)?,
            e.encode(&self.1, depth + 1)?,
            e.encode(&self.2, depth + 1)?,
        ];
        Ok(value_of(Tag::Sequence, Data::Items(items)))
    }
}

impl<K: Enc, V: Enc, S> Enc for IndexMap<K, V, S> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        if self.len() > schema::MAX_EDGES {
            return Err(limit());
        }
        let mut pairs = Vec::with_capacity(self.len());
        for (key, item) in self {
            let pair = vec![e.encode(key, depth + 1)?, e.encode(item, depth + 1)?];
            pairs.push(value_of(Tag::Sequence, Data::Items(pair)));
        }
        Ok(value_of(Tag::Mapping, Data::Items(pairs)))
    }
}

impl<T: AstNode> Enc for Id<T> {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        e.node(self.raw())
    }
}

impl Enc for NodeId {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        e.node(*self)
    }
}

impl Enc for ast::LiteralValue {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        match self {
            Self::None => Ok(value_of(Tag::Absent, Data::None)),
            Self::Bool(flag) => flag.enc(e, depth),
            Self::Int(number) => e.integer(number.decimal_unlimited()),
            Self::Float(number) => number.enc(e, depth),
            Self::Decimal(number) => Ok(value_of(
                Tag::Decimal,
                Data::Text(PyStr::from(number.format_f())),
            )),
            Self::Str(text) => e.text(text),
            // `datetime.date` is no `_ADAPTERS` class.
            Self::Date(_) | Self::DateTime(_) => e.unsupported_ref(),
        }
    }
}

macro_rules! categories {
    ($($name:ident),*) => {$(
        impl Enc for ast::$name {
            fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
                e.node(self.raw())
            }
        }
    )*};
}
categories!(Expr);

// Reads `_fields` makes by content.

/// `any(isinstance(item, kind) for item in _tree_nodes(root))`.
fn tree_has(ast: &Ast, root: NodeId, kind: NodeKind) -> bool {
    let mut pending = vec![root];
    while let Some(raw) = pending.pop() {
        if ast.kind(raw) == kind {
            return true;
        }
        for (_, value) in ast.fields(raw) {
            push_nodes(&value, &mut pending);
        }
    }
    false
}

fn push_nodes(value: &ast::FieldValue, out: &mut Vec<NodeId>) {
    match value {
        ast::FieldValue::Leaf => {}
        ast::FieldValue::Node(raw) => out.push(*raw),
        ast::FieldValue::Tuple(items) => items.iter().for_each(|item| push_nodes(item, out)),
    }
}

pub(crate) fn kind_table_def(ast: &Ast, raw: NodeId) -> R<&'static str> {
    let node = ast.get(ast.cast::<ast::TableDef>(raw).ok_or_else(unsupported)?);
    Ok(
        if !node.join_filters.is_empty() || tree_has(ast, raw, NodeKind::AnyExpr) {
            "authored_any_table"
        } else {
            "table_def"
        },
    )
}

pub(crate) fn kind_query_def(ast: &Ast, raw: NodeId) -> R<&'static str> {
    let node = ast.get(ast.cast::<ast::QueryDef>(raw).ok_or_else(unsupported)?);
    Ok(
        if !node.join_filters.is_empty() || tree_has(ast, raw, NodeKind::AnyExpr) {
            "authored_any_query"
        } else {
            "query_def"
        },
    )
}

pub(crate) fn kind_join_clause(ast: &Ast, raw: NodeId) -> R<&'static str> {
    let node = ast.get(ast.cast::<ast::JoinClause>(raw).ok_or_else(unsupported)?);
    Ok(if node.uses_named_input {
        "named_join_clause"
    } else {
        "join_clause"
    })
}

pub(crate) fn kind_order_item(ast: &Ast, raw: NodeId) -> R<&'static str> {
    let node = ast.get(ast.cast::<ast::OrderItem>(raw).ok_or_else(unsupported)?);
    Ok(if node.nulls.is_some() {
        "placed_order_item"
    } else {
        "order_item"
    })
}

pub(crate) fn kind_from_clause(ast: &Ast, raw: NodeId) -> R<&'static str> {
    let node = ast.get(ast.cast::<ast::FromClause>(raw).ok_or_else(unsupported)?);
    Ok(if node.binding_name.is_some() {
        "bound_from_clause"
    } else {
        "from_clause"
    })
}

macro_rules! more_categories {
    ($($name:ident),*) => {$(
        impl Enc for ast::$name {
            fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
                e.node(self.raw())
            }
        }
    )*};
}
more_categories!(NameOrDotted, Definition);

/// `(item, visible, targets)` or `(item, proof)`: a Python tuple.
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectDistinctOrderProof {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        use pietto_project_core::_project::project_final_outputs::ProjectDistinctOrderProof as P;
        match self {
            P::Visible(item, visible, targets) => (item, visible, targets).enc(e, depth),
            P::Determined(item, proof) => (item, proof).enc(e, depth),
        }
    }
}

/// A record behind a trait object: the record class it is.
impl Enc for Arc<dyn pietto_project_core::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContext> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        let value: Arc<dyn std::any::Any + Send + Sync> = self.clone();
        value.enc(e, depth)
    }
}
impl Enc for Arc<dyn pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtension> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        let value: Arc<dyn std::any::Any + Send + Sync> = self.clone();
        value.enc(e, depth)
    }
}

impl Enc for Arc<str> {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        e.text(self)
    }
}

impl Enc for Arc<PyStr> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        (**self).enc(e, depth)
    }
}

/// A type-erased record (the requirement index's originals).
impl Enc for Arc<dyn std::any::Any + Send + Sync> {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        match records::any_record(self) {
            Some(record) => e.record(record),
            None => e.unsupported_ref(),
        }
    }
}

/// shortcut: pcore keeps these fields untyped (`py::Object`), so the encoder cannot read
/// them and fails closed with UNSUPPORTED_VALUE; type them in pcore to encode them.
impl Enc for pietto_project_core::py::Object {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        e.unsupported_ref()
    }
}

/// A Python `object` provenance field: its records by identity, a tuple as a sequence.
impl Enc for pietto_project_core::py::Witness {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        use pietto_project_core::py::Witness;
        match self {
            Witness::Unset => e.unsupported_ref(),
            Witness::Record(record) => record.enc(e, depth),
            Witness::Tuple(items) => items.enc(e, depth),
        }
    }
}

/// A `Span` a record copied from a node: Python holds that node's own `span` (or extra
/// `*_span`) object, so it is that span's record (the first node, in arena order, with this
/// exact span, its `span` before its extra fields); a span no node has is a record of its own,
/// keyed by value.
impl Enc for ast::Span {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        let obj = match e.span_owner(self) {
            Some((raw, None)) => Obj::Span(e.span_node(raw)),
            Some((raw, Some(name))) => Obj::Value(
                Key::NodeField(e.extra_owner(raw, name, self), name),
                Arc::new(self.clone()),
            ),
            None => Obj::Value(Key::Value(format!("{self:?}")), Arc::new(self.clone())),
        };
        e.reach(obj)
    }
}

/// A span a record copied from a node of this kind (`NamedWindowOccurrence.span` is its
/// declaration's), when another node's equal span comes first in arena order.
pub(crate) struct KindSpan<'a>(pub NodeKind, pub &'a ast::Span);

impl Enc for KindSpan<'_> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        match e.shared_span(self.0, self.1) {
            Some(raw) => {
                let raw = e.span_node(raw);
                e.reach(Obj::Span(raw))
            }
            None => self.1.enc(e, depth),
        }
    }
}

/// Where a `WindowFunctionIdentity` comes from. Python's object is the parser's, one per
/// `WindowExpr` node (a `dataclasses.replace` copy keeps it, so it is the span-sharing node's),
/// and a record copies its node's; a frame policy of a ranking, distribution or navigation
/// function holds its registry entry (`builtin_window_function_frame_policy`).
#[derive(Clone, Copy)]
pub(crate) enum WindowOwner {
    /// The `identity` field of this `WindowExpr` (or a record's copy of it).
    Node(NodeId),
    /// A copy held by the record at this address: its plan window's node when a window policy
    /// holds the record, else (shortcut: one plan with two windows of one function outside a
    /// policy; upgrade if a document differs) the first `WindowExpr` with an equal identity.
    Copied(usize),
    /// A `WindowFunctionFramePolicy`'s `identity`: an aggregate's is the identity it was looked
    /// up with, its plan window's node when a window policy holds it, else as `Copied`.
    Policy,
}

/// A `WindowFunctionIdentity` and where it comes from.
pub(crate) struct WindowIdentity<'a>(pub &'a WindowFunctionIdentity, pub WindowOwner);

impl Enc for WindowIdentity<'_> {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> {
        let identity = self.0;
        // Only the aggregate windows' policy keeps the identity it was looked up with.
        let aggregate = identity.namespace.is_empty()
            && ["sum", "count", "avg", "min", "max"].contains(&identity.name.as_str());
        let node = match self.1 {
            WindowOwner::Node(raw) => Some(raw),
            WindowOwner::Policy if !aggregate => None,
            WindowOwner::Copied(owner) if e.held.contains_key(&owner) => {
                e.held.get(&owner).copied()
            }
            WindowOwner::Policy if e.held.contains_key(&addr(identity)) => {
                e.held.get(&addr(identity)).copied()
            }
            WindowOwner::Copied(_) | WindowOwner::Policy => e.window_node(identity),
        };
        let key = match (node, self.1) {
            (Some(raw), _) => {
                let origin = e.window_origin(raw);
                Key::NodeField(e.span_node(origin), "identity")
            }
            (None, WindowOwner::Policy) => Key::Value(format!("registry {identity:?}")),
            (None, _) => Key::Value(format!("{identity:?}")),
        };
        e.reach(Obj::Value(key, Arc::new(identity.clone())))
    }
}

/// The address of a record (an `Arc` pointee): its Python identity.
pub(crate) fn addr<T>(record: &T) -> usize {
    std::ptr::from_ref(record).addr()
}

/// A record's copy of a `WindowFunctionIdentity`.
impl Enc for WindowFunctionIdentity {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        WindowIdentity(self, WindowOwner::Copied(0)).enc(e, depth)
    }
}

/// An extra `*_span` field of node `raw`: a `Span` object of its own.
pub(crate) trait SpanField {
    fn span_ref(&self) -> Option<&ast::Span>;
}
impl SpanField for ast::Span {
    fn span_ref(&self) -> Option<&ast::Span> {
        Some(self)
    }
}
impl SpanField for Option<ast::Span> {
    fn span_ref(&self) -> Option<&ast::Span> {
        self.as_ref()
    }
}

// Kinds `_fields` chooses by content.

pub(crate) fn kind_project_sql_plan(
    plan: &crate::_project::project_sql_plan::ProjectSQLPlan,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if !plan.scalar_existence_generators().is_empty() {
        "project_sql_plan_with_scalar_any"
    } else if !plan.existence_generators().is_empty() {
        "project_sql_plan_with_any"
    } else {
        "project_sql_plan"
    })
}

fn has_calls(
    predicate: Option<
        &Arc<
            pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression,
        >,
    >,
) -> bool {
    predicate.is_some_and(|p| !p.calls.is_empty())
}

pub(crate) fn kind_project_join_condition(
    value: &pietto_project_core::_project::project_join_conditions::ProjectJoinCondition,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if !value.environment.existence_values.is_empty() {
        "project_any_join_condition"
    } else if has_calls(value.environment.predicate_expression.as_ref())
        || !value.mandatory_equalities.is_empty()
    {
        "project_predicate_join_condition"
    } else {
        "project_join_condition"
    })
}

pub(crate) fn kind_project_concrete_joined_namespace_expression(
    value: &pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if !value.existence_values.is_empty() {
        "project_any_joined_namespace_expression"
    } else if has_calls(value.predicate_expression.as_ref()) {
        "project_predicate_joined_namespace_expression"
    } else {
        "project_concrete_joined_namespace_expression"
    })
}

pub(crate) fn kind_project_no_join_scalar_expression(
    value: &pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if !value.existence_values.is_empty() {
        "project_any_no_join_scalar_expression"
    } else if has_calls(value.predicate_expression.as_ref()) {
        "project_predicate_no_join_scalar_expression"
    } else {
        "project_no_join_scalar_expression"
    })
}

pub(crate) fn kind_project_concrete_no_join_replay(
    value: &pietto_project_core::_project::project_final_outputs::ProjectConcreteNoJoinReplay,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(
        if value
            .predicate_expressions
            .iter()
            .any(|item| !item.calls.is_empty())
        {
            "project_predicate_no_join_replay"
        } else {
            "project_concrete_no_join_replay"
        },
    )
}

pub(crate) fn kind_project_aggregate_expression_analysis(
    value: &pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if has_calls(value.predicate_expression.as_ref()) {
        "project_predicate_aggregate_expression_analysis"
    } else {
        "project_aggregate_expression_analysis"
    })
}

pub(crate) fn kind_project_joined_stage_output_occurrence(
    value: &pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if value.composition.is_some() {
        "project_joined_composition_output_occurrence"
    } else {
        "project_joined_stage_output_occurrence"
    })
}

pub(crate) fn kind_project_joined_let_value(
    value: &pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if value.existence_values.is_empty() {
        "project_joined_let_value"
    } else {
        "project_any_joined_let_value"
    })
}

pub(crate) fn kind_project_relation_let_scope_facts(
    value: &pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if value.existence_values.is_empty() {
        "project_relation_let_scope_facts"
    } else {
        "project_any_let_scope_facts"
    })
}

pub(crate) fn kind_project_relationship_predicate_expression(
    value: &pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression,
    _: &Encoder<'_>,
) -> R<&'static str> {
    Ok(if value.any_expressions.is_empty() {
        "project_relationship_predicate_expression"
    } else {
        "project_predicate_expression_with_any"
    })
}

// Field reads `_fields` makes (`retained`) or Python properties.

/// `ProjectSQLRequirementSummary.families` without the COLLECTION family (a Collect plan stays
/// outside the schema, so that report is always empty here).
pub(crate) fn summary_families(
    value: &reports::ProjectSQLRequirementSummary,
    e: &mut Encoder<'_>,
) -> R<Field> {
    let kept: Vec<_> = value
        .families
        .iter()
        .filter(|item| item.family != reports::ProjectSQLDemandFamily::Collection)
        .collect();
    e.sequence("families", &kept)
}

/// `ProjectAnyReference.target`: the one candidate, or `None`.
pub(crate) fn any_reference_target(
    value: &pietto_project_core::_project::existence_values::ProjectAnyReference,
) -> Option<&pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue> {
    match value.candidates.as_slice() {
        [one] => Some(one),
        _ => None,
    }
}

/// `AnyUseInfo.normalized_joins` reads `value.owner.join_clauses`.
pub(crate) fn any_use_normalized_joins(
    value: &pietto_semantic::semantic::existence_generators::AnyUseInfo,
    e: &Encoder<'_>,
) -> Vec<Id<ast::JoinClause>> {
    use pietto_semantic::py::TableDefOrQueryDef as D;
    match value.owner {
        D::TableDef(owner) => e.ast.get(owner).join_clauses.clone(),
        D::QueryDef(owner) => e.ast.get(owner).join_clauses.clone(),
    }
}

/// `ProjectSQLSourcePosition.original`: a node's own `span` object when it came from one.
pub(crate) struct PositionOriginal<'p>(pub &'p maps::ProjectSQLSourcePosition);
impl Enc for PositionOriginal<'_> {
    fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> {
        match (self.0.original_node, &self.0.original) {
            (Some(raw), Some(crate::py::SpanOrSourceLocation::Span(_))) => {
                let raw = e.span_node(raw);
                e.reach(Obj::Span(raw))
            }
            (_, original) => original.enc(e, depth),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// py: line 462 `if abs(value) >= _INTEGER_BOUND` (`10**MAX_DIGITS`): MAX_DIGITS digits
    /// encode, one more is RESOURCE_LIMIT, either sign.
    #[test]
    fn a_py_int_past_max_digits_is_a_resource_limit() {
        let ast = Ast::new();
        let mut e = Encoder::new(&ast);
        for negative in [false, true] {
            let at = pyvalue::PyInt::from_decimal(negative, &"9".repeat(schema::MAX_DIGITS));
            let value = at.unwrap().enc(&mut e, 0).unwrap();
            let sign = if negative { "-" } else { "" };
            let expected = format!("{sign}{}", "9".repeat(schema::MAX_DIGITS));
            assert_eq!(
                value,
                value_of(Tag::Integer, Data::Text(PyStr::from(expected)))
            );
            let past = pyvalue::PyInt::from_decimal(
                negative,
                &format!("1{}", "0".repeat(schema::MAX_DIGITS)),
            );
            assert_eq!(past.unwrap().enc(&mut e, 0), Err(limit()));
        }
    }
}
