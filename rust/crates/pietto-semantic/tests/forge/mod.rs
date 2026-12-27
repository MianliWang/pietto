//! Forge fixtures of the semantic group (L5 forge index §3): builders from
//! source text (a parsed file, its windows through the crate's own window
//! pipeline, a unique temp project), hand-built AST nodes where the Python
//! test builds them by hand, `replace!`, the list mutators and
//! `assert_py_err!`. Each forge binary declares `mod forge;`.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::{
    Ast, AstError, AstErrorKind, AstNode, AuthoredWindowFrame, AuthoredWindowFrameExclusion,
    AuthoredWindowFrameKind, Definition, Expr, Id, LiteralExpr, LiteralValue, NameExpr, OrderItem,
    QueryDef, Script, Span, WindowExpr, WindowFrameBound, WindowFrameBoundKind, WindowFrameUnit,
};
use pietto_ast::window_identity::{WindowFunctionIdentity, WindowFunctionRole};
pub use pietto_semantic::py::{
    PeerGroupPartitionOrPeerGroupConstructionFailure as Peers,
    ValidatedFrameOrValidatedFrameNotApplicable as Frame,
    ValidatedWindowSpecificationOrWindowSpecificationValidationFailureEtcc2b734 as Validation,
};
use pietto_semantic::semantic::window_semantics as w;
use pyvalue::{PyError, PyErrorKind, PyStr};

/// `pytest.raises(Kind)` / `pytest.raises(Kind, match=pattern)`: the result
/// is an error of that Python class and `re.search(pattern, str(exc))`
/// holds; evaluates to the error. Takes any error that converts into
/// [`PyError`] (an [`AstError`] through [`py_err`]).
#[macro_export]
macro_rules! assert_py_err {
    ($result:expr, $kind:ident) => {{
        let error: ::pyvalue::PyError = match $result {
            Ok(_) => panic!("expected {}", stringify!($kind)),
            Err(error) => $crate::forge::py_err(error),
        };
        assert_eq!(
            error.kind,
            ::pyvalue::PyErrorKind::$kind,
            "{}",
            error.message
        );
        error
    }};
    ($result:expr, $kind:ident, $pattern:expr) => {{
        let error = $crate::assert_py_err!($result, $kind);
        assert!(
            $crate::forge::matches($pattern, &error.message),
            "{:?} does not match {:?}",
            error.message,
            $pattern
        );
        error
    }};
}

/// `dataclasses.replace(base, field=value, ...)`: a clone of `base` (a place
/// of the carrier's type: `*arc`, `**arc_ref`, `value`) with the fields set, then its `__post_init__` (given
/// `; ast` when the Rust check reads the arena), as Python re-runs it:
/// `Result<Arc<T>, PyError>`. Without a check (`replace!(@set ...)`) it is the
/// `object.__setattr__` forge: the plain value.
#[macro_export]
macro_rules! replace {
    (@set $base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ::std::clone::Clone::clone(&$base);
        $(forged.$field = $value;)+
        forged
    }};
    ($base:expr, $($field:ident = $value:expr),+ ; $ast:expr) => {{
        let forged = $crate::replace!(@set $base, $($field = $value),+);
        forged.__post_init__($ast).map(|()| ::std::sync::Arc::new(forged))
    }};
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let forged = $crate::replace!(@set $base, $($field = $value),+);
        forged.__post_init__().map(|()| ::std::sync::Arc::new(forged))
    }};
}

/// `re.search(pattern, message) is not None`.
pub fn matches(pattern: &str, message: &str) -> bool {
    regex::Regex::new(pattern)
        .expect("pattern")
        .is_match(message)
}

/// An error a constructor raises, as Python's exception.
pub fn py_err(error: impl Into<Raised>) -> PyError {
    error.into().0
}

/// [`PyError`] or [`AstError`], for [`assert_py_err!`].
pub struct Raised(pub PyError);

impl From<PyError> for Raised {
    fn from(error: PyError) -> Self {
        Self(error)
    }
}

impl From<AstError> for Raised {
    fn from(error: AstError) -> Self {
        let kind = match error.kind {
            AstErrorKind::TypeError => PyErrorKind::TypeError,
            AstErrorKind::ValueError => PyErrorKind::ValueError,
        };
        Self(PyError {
            kind,
            message: error.message.to_owned(),
        })
    }
}

/// The list forges every Python op (`remove`, `add`, `empty`, `reorder`,
/// `graft`) reduces to, on any `Vec`/`Arc<[T]>`/slice field.
pub trait Forge<T: Clone> {
    fn items(&self) -> &[T];
    fn drop_first(&self) -> Vec<T> {
        self.items().iter().skip(1).cloned().collect()
    }
    fn drop_last(&self) -> Vec<T> {
        let items = self.items();
        items[..items.len().saturating_sub(1)].to_vec()
    }
    fn dup_first(&self) -> Vec<T> {
        let items = self.items();
        items[..1].iter().chain(items).cloned().collect()
    }
    fn reversed(&self) -> Vec<T> {
        self.items().iter().rev().cloned().collect()
    }
    fn emptied(&self) -> Vec<T> {
        Vec::new()
    }
    fn swapped(&self, i: usize, j: usize) -> Vec<T> {
        let mut items = self.items().to_vec();
        items.swap(i, j);
        items
    }
    fn with_entry(&self, i: usize, f: impl FnOnce(&T) -> T) -> Vec<T> {
        let mut items = self.items().to_vec();
        items[i] = f(&items[i]);
        items
    }
    /// The entries of another valid structure (a graft across structures).
    fn graft_from(&self, other: &[T]) -> Vec<T> {
        other.to_vec()
    }
}

impl<T: Clone> Forge<T> for [T] {
    fn items(&self) -> &[T] {
        self
    }
}

impl<T: Clone> Forge<T> for Vec<T> {
    fn items(&self) -> &[T] {
        self
    }
}

/// `hash(value)`: a fixed-key hash, equal for equal values.
pub fn hash_of(value: &impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

// ---- hand-built nodes (the Python tests' `Span(...)`, `_literal`, `_name`, ...)

/// `Span(path=path, line=line, column=column, end_line=end_line, end_column=end_column)`.
pub fn span(path: Option<&str>, line: u32, column: u32, end_line: u32, end_column: u32) -> Span {
    Span {
        path: path.map(|path| Arc::new(PyStr::from(path))),
        line,
        column,
        end_line,
        end_column,
        occurrence: 0,
    }
}

/// `replace(base, column=column, end_column=end_column)`.
pub fn columns(base: &Span, column: u32, end_column: u32) -> Span {
    Span {
        column,
        end_column,
        ..base.clone()
    }
}

/// Construct a node as Python's dataclass does: its `__post_init__` first.
pub fn push<T: AstNode>(ast: &mut Ast, node: T) -> Result<Id<T>, PyError> {
    ast.push_checked(node).map_err(py_err)
}

/// `LiteralExpr(span=span, value=value)` of an int.
pub fn literal(ast: &mut Ast, span: Span, value: i64) -> Id<LiteralExpr> {
    ast.push(LiteralExpr {
        span,
        value: LiteralValue::Int(value.into()),
    })
}

/// `NameExpr(span=span, name=name)`.
pub fn name(ast: &mut Ast, span: Span, name: &str) -> Id<NameExpr> {
    ast.push(NameExpr {
        span,
        name: name.to_owned(),
    })
}

/// `OrderItem(span=expression.span, expression=expression, direction=None)`.
pub fn order(ast: &mut Ast, expression: Expr) -> Id<OrderItem> {
    let span = ast.node(expression.raw()).span().expect("a Node").clone();
    ast.push(OrderItem {
        span,
        expression,
        direction: None,
        nulls: None,
    })
}

/// `WindowFrameBound(kind=kind, offset=offset)`.
pub fn bound(
    ast: &mut Ast,
    kind: WindowFrameBoundKind,
    offset: Option<Expr>,
) -> Result<Id<WindowFrameBound>, PyError> {
    push(ast, WindowFrameBound { kind, offset })
}

/// `AuthoredWindowFrame(kind=..., unit=..., start=..., end=..., exclusion=...)`.
pub fn frame(
    ast: &mut Ast,
    kind: AuthoredWindowFrameKind,
    unit: Option<WindowFrameUnit>,
    start: Option<Id<WindowFrameBound>>,
    end: Option<Id<WindowFrameBound>>,
    exclusion: AuthoredWindowFrameExclusion,
) -> Result<Id<AuthoredWindowFrame>, PyError> {
    push(
        ast,
        AuthoredWindowFrame {
            kind,
            unit,
            start,
            end,
            exclusion,
        },
    )
}

/// `AuthoredWindowFrame(kind=AuthoredWindowFrameKind.OMITTED)`.
pub fn omitted_frame(ast: &mut Ast) -> Id<AuthoredWindowFrame> {
    frame(
        ast,
        AuthoredWindowFrameKind::Omitted,
        None,
        None,
        None,
        AuthoredWindowFrameExclusion::Omitted,
    )
    .expect("an omitted frame")
}

/// `AuthoredWindowSpecification(span=..., partition_by=..., order_by=..., frame=...)`.
pub fn authored(
    span: Span,
    partition_by: Vec<Expr>,
    order_by: Vec<Id<OrderItem>>,
    frame: Id<AuthoredWindowFrame>,
) -> Arc<w::AuthoredWindowSpecification> {
    Arc::new(w::AuthoredWindowSpecification {
        span,
        partition_by,
        order_by,
        frame,
    })
}

/// `WindowFunctionIdentity(namespace=namespace, name=name, role=WINDOW_FUNCTION)`.
pub fn identity(namespace: &[&str], name: &str) -> Arc<WindowFunctionIdentity> {
    Arc::new(WindowFunctionIdentity {
        namespace: namespace.iter().map(|part| (*part).to_owned()).collect(),
        name: name.to_owned(),
        role: WindowFunctionRole::WindowFunction,
    })
}

/// `WindowFunctionFramePolicy(identity=identity, kind=kind)`.
pub fn policy(
    identity: &Arc<WindowFunctionIdentity>,
    kind: w::WindowFunctionFramePolicyKind,
) -> Arc<w::WindowFunctionFramePolicy> {
    Arc::new(w::WindowFunctionFramePolicy {
        identity: identity.clone(),
        kind,
    })
}

/// The bound's kind and offset (Python's dataclass equality of a bound).
pub fn bound_value(ast: &Ast, bound: Id<WindowFrameBound>) -> (WindowFrameBoundKind, Option<Expr>) {
    let bound = ast.get(bound);
    (bound.kind, bound.offset)
}

// ---- builders from source text

/// `parse_source(source, path=path)` with no diagnostics: the arena and its script.
pub fn parse(source: &str, path: &str) -> (Ast, Id<Script>) {
    let path = PyStr::from(path);
    let parsed = pietto_syntax::parser_api::parse_source(
        source,
        Some(pietto_diag::errors::StrOrPath::Str(&path)),
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    (parsed.nodes, parsed.ast.expect("a script"))
}

/// `cast(QueryDef, parsed.ast.definitions[-1])`.
pub fn last_query(ast: &Ast, script: Id<Script>) -> Id<QueryDef> {
    match ast.get(script).definitions.last() {
        Some(Definition::QueryDef(query)) => *query,
        other => panic!("the last definition is not a query: {other:?}"),
    }
}

/// `relation.select_items[index].expression`, a `WindowExpr`.
pub fn select_window(ast: &Ast, query: Id<QueryDef>, index: usize) -> Id<WindowExpr> {
    match ast.get(ast.get(query).select_items[index]).expression {
        Expr::WindowExpr(window) => window,
        other => panic!("select item {index} is not a window: {other:?}"),
    }
}

/// The first select item's window of the last query of `source`.
pub fn parse_window(source: &str, path: &str) -> (Ast, Id<WindowExpr>) {
    let (ast, script) = parse(source, path);
    let window = select_window(&ast, last_query(&ast, script), 0);
    (ast, window)
}

/// `analyze(parsed.ast)` of a parsed `source`.
pub fn analyze(
    source: &str,
    path: &str,
) -> (
    Ast,
    Id<Script>,
    Arc<pietto_semantic::semantic::model::SemanticResult>,
) {
    let (mut ast, script) = parse(source, path);
    let result = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
    (ast, script, result)
}

/// `resolve_authored_window_specification(authored, frame_applicability=...)`.
pub fn resolve(
    ast: &mut Ast,
    authored: &Arc<w::AuthoredWindowSpecification>,
    applicability: w::WindowFrameApplicability,
) -> Arc<w::ResolvedWindowSpecification> {
    w::resolve_authored_window_specification(ast, authored, applicability).expect("resolved")
}

/// `validate_resolved_window_specification(...)`.
pub fn validate(
    ast: &Ast,
    resolved: &Arc<w::ResolvedWindowSpecification>,
    identity: &Arc<WindowFunctionIdentity>,
    policy: Option<&Arc<w::WindowFunctionFramePolicy>>,
    arguments: &[Expr],
) -> Validation {
    w::validate_resolved_window_specification(ast, resolved, identity, policy, arguments)
        .expect("validation")
}

/// A validated specification.
pub fn validated(outcome: Validation) -> Arc<w::ValidatedWindowSpecification> {
    match outcome {
        Validation::ValidatedWindowSpecification(validated) => validated,
        Validation::WindowSpecificationValidationFailure(failure) => {
            panic!("not validated: {:?}", failure.issues)
        }
    }
}

/// A validation failure.
pub fn failure(outcome: Validation) -> Arc<w::WindowSpecificationValidationFailure> {
    match outcome {
        Validation::WindowSpecificationValidationFailure(failure) => failure,
        Validation::ValidatedWindowSpecification(_) => panic!("validated"),
    }
}

/// The `ValidatedFrame` of a validated specification.
pub fn validated_frame(specification: &w::ValidatedWindowSpecification) -> Arc<w::ValidatedFrame> {
    match &specification.frame {
        Frame::ValidatedFrame(frame) => frame.clone(),
        Frame::ValidatedFrameNotApplicable(_) => panic!("not applicable"),
    }
}

/// `_validated_authored`: resolve as APPLICABLE and validate under a
/// frame-sensitive policy of `identity`, no arguments; its frame is a `ValidatedFrame`.
pub fn validated_authored(
    ast: &mut Ast,
    authored: &Arc<w::AuthoredWindowSpecification>,
    identity: &Arc<WindowFunctionIdentity>,
) -> Arc<w::ValidatedWindowSpecification> {
    let resolved = resolve(ast, authored, w::WindowFrameApplicability::Applicable);
    let policy = policy(identity, w::WindowFunctionFramePolicyKind::FrameSensitive);
    let validated = validated(validate(ast, &resolved, identity, Some(&policy), &[]));
    validated_frame(&validated);
    validated
}

/// `build_peer_group_partition` over adjacent-row comparisons:
/// `outcomes[left][key]` compares rows `left` and `left + 1` on key `key`.
pub fn peer_partition(
    order_by: &[Id<OrderItem>],
    outcomes: &[&[w::PeerComparisonOutcome]],
    partition_size: Option<i64>,
) -> Peers {
    let size = partition_size.unwrap_or(outcomes.len() as i64 + 1);
    let comparisons: Vec<_> = (outcomes.iter().enumerate())
        .flat_map(|(left, row)| {
            assert_eq!(row.len(), order_by.len(), "zip(strict=True)");
            (order_by.iter().zip(row.iter()).enumerate()).map(move |(key, (ordering, outcome))| {
                Arc::new(w::PeerComparisonEvidence {
                    left_row_position: left as i64,
                    right_row_position: left as i64 + 1,
                    order_key_position: key as i64,
                    ordering: *ordering,
                    outcome: *outcome,
                })
            })
        })
        .collect();
    w::build_peer_group_partition(size, order_by, &comparisons).expect("peers")
}

/// A `PeerGroupPartition`.
pub fn partition(peers: Peers) -> Arc<w::PeerGroupPartition> {
    match peers {
        Peers::PeerGroupPartition(partition) => partition,
        Peers::PeerGroupConstructionFailure(failure) => panic!("unresolved: {failure:?}"),
    }
}

/// A project written under the target's temp dir, unique per call (process
/// id and a counter: no two tests share a directory).
pub struct Project {
    pub root: PathBuf,
}

impl Project {
    /// `pietto.toml` (schema 2, every `*.pietto`) and `files` (path, text).
    pub fn new(name: &str, files: &[(&str, &str)]) -> Self {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("forge_sem_{}_{name}_{call}", std::process::id()));
        std::fs::create_dir_all(&root).expect("dir");
        std::fs::write(
            root.join("pietto.toml"),
            "schema_version = 2\n[sources]\ninclude = [\"**/*.pietto\"]\n",
        )
        .expect("config");
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("dir");
            std::fs::write(path, text).expect("source");
        }
        Self { root }
    }

    /// `check_project_parse_only(root)`.
    pub fn parse_only(
        &self,
        ast: &mut Ast,
    ) -> Arc<pietto_project_core::_project::model::ProjectParseCheckResult> {
        pietto_project::_project::check::check_project_parse_only(
            ast,
            &pietto_project::py::StrOrPath::Path(self.root.clone()),
            None,
            &BTreeSet::new(),
        )
    }

    /// `build_empty_project_semantic_result(check_project_parse_only(root))`.
    pub fn semantic(
        &self,
    ) -> (
        Ast,
        Arc<pietto_project_core::_project::model::ProjectSemanticResult>,
    ) {
        let mut ast = Ast::new();
        let parsed = self.parse_only(&mut ast);
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let semantic = pietto_project_core::_project::model::build_empty_project_semantic_result(
            &mut ast, &parsed,
        )
        .expect("semantic");
        (ast, semantic)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
