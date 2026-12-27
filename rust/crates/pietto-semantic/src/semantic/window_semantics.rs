//! Mirror of `pietto.semantic.window_semantics` (`src/pietto/semantic/window_semantics.py`, 5102 lines; Pietto 191f0eed).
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

use crate::py::{
    LiteralExprOrParameterRefExpr as PositionExpr, NameExprOrDottedNameExpr as FieldExpr,
    NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr as BoundedExpr,
};
use crate::semantic::model::{EffectiveNullability, TypeKind, ValueType, ValueTypeKind};

/// `not text.strip()`: Python's whitespace is Rust's plus U+001C..U+001F.
fn py_blank(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

fn field_expr(expression: &FieldExpr) -> Expr {
    match expression {
        FieldExpr::NameExpr(id) => Expr::NameExpr(*id),
        FieldExpr::DottedNameExpr(id) => Expr::DottedNameExpr(*id),
    }
}

fn bounded_expr(expression: &BoundedExpr) -> Expr {
    match expression {
        BoundedExpr::NameExpr(id) => Expr::NameExpr(*id),
        BoundedExpr::DottedNameExpr(id) => Expr::DottedNameExpr(*id),
        BoundedExpr::LiteralExpr(id) => Expr::LiteralExpr(*id),
        BoundedExpr::ParameterRefExpr(id) => Expr::ParameterRefExpr(*id),
    }
}

fn position_expr(expression: &PositionExpr) -> Expr {
    match expression {
        PositionExpr::LiteralExpr(id) => Expr::LiteralExpr(*id),
        PositionExpr::ParameterRefExpr(id) => Expr::ParameterRefExpr(*id),
    }
}

/// `type(e) is DottedNameExpr and len(e.parts) != 2`.
fn dotted_not_pair(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::DottedNameExpr(id) if ast.get(id).parts.len() != 2)
}

/// `type(e) is LiteralExpr and e.value is None`.
fn is_null_literal(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id)
        if matches!(ast.get(id).value, pietto_ast::ast_nodes::LiteralValue::None))
}

/// `type(literal.value) is int and literal.value == value`.
fn literal_int_is(
    ast: &Ast,
    literal: Id<pietto_ast::ast_nodes::LiteralExpr>,
    value: &PyInt,
) -> bool {
    matches!(&ast.get(literal).value, pietto_ast::ast_nodes::LiteralValue::Int(int) if int == value)
}

/// `value_type.kind is KNOWN and value_type.resolved_type.kind is not UNKNOWN`.
fn concrete(value_type: &ValueType) -> bool {
    value_type.kind == ValueTypeKind::Known && value_type.resolved_type.kind != TypeKind::Unknown
}

/// `value_type.kind is KNOWN and resolved_type.kind in {BUILTIN, ENUM, SHAPE}`.
fn concrete_value(value_type: &ValueType) -> bool {
    value_type.kind == ValueTypeKind::Known
        && matches!(
            value_type.resolved_type.kind,
            TypeKind::Builtin | TypeKind::Enum | TypeKind::Shape
        )
}

/// The parsed call arguments of a window expression.
fn call_arguments(ast: &Ast, expression: Id<WindowExpr>) -> &[Expr] {
    &ast.get(ast.get(expression).call).arguments
}

fn order_expressions(ast: &Ast, expression: Id<WindowExpr>) -> Vec<Expr> {
    ast.get(ast.get(expression).spec)
        .order_by
        .iter()
        .map(|item| ast.get(*item).expression)
        .collect()
}

/// `range(start, stop)`: the only step these views use is 1.
pub type PyRange = std::ops::Range<i64>;

/// A nonnegative `int` literal offset (`type(offset) is LiteralExpr and
/// type(offset.value) is int and offset.value >= 0`).
// shortcut: saturates at i64::MAX; every caller clamps the result to the partition, so a Python bigint gives the same answer.
fn literal_offset(ast: &Ast, offset: Option<Expr>) -> Option<i64> {
    let Some(Expr::LiteralExpr(literal)) = offset else {
        return None;
    };
    let pietto_ast::ast_nodes::LiteralValue::Int(value) = &ast.get(literal).value else {
        return None;
    };
    let digits = value.decimal_unlimited();
    if digits.starts_with('-') {
        return None;
    }
    Some(digits.parse().unwrap_or(i64::MAX))
}

/// `specification.frame` when it is a `ValidatedFrame`.
fn validated_frame(specification: &ValidatedWindowSpecification) -> Option<&Arc<ValidatedFrame>> {
    match &specification.frame {
        ValidatedFrameEvidence::ValidatedFrame(frame) => Some(frame),
        ValidatedFrameEvidence::ValidatedFrameNotApplicable(_) => None,
    }
}

fn require_validated_frame(specification: &ValidatedWindowSpecification) -> Arc<ValidatedFrame> {
    validated_frame(specification)
        .expect("an applicable validated specification has a ValidatedFrame")
        .clone()
}

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AstError, AstErrorKind, AuthoredWindowFrame, AuthoredWindowFrameExclusion,
    AuthoredWindowFrameKind, Expr, Id, NamedWindowDeclaration, NamedWindowReference, OrderItem,
    SelectItem, Span, WindowExpr, WindowFrameBound, WindowFrameBoundKind, WindowFrameUnit,
    WindowNthDirectionKind, WindowNullTreatmentKind, WindowSpec, WindowUseKind,
};
use pietto_ast::window_identity::{WindowFunctionIdentity, WindowFunctionRole};
use pyvalue::{PyError, PyErrorKind, PyInt};

use crate::py::{
    ComposedNamedWindowUseOrNamedWindowUseResolutionFailure as ComposedOrFailure,
    NamedWindowOccurrenceOrWindowUseOccurrence as Owner,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as NamespaceOrFailure,
    TableDefOrQueryDef, TableDefOrQueryDefOrSetRelationDef,
    ValidatedFrameOrValidatedFrameNotApplicable as ValidatedFrameEvidence,
    ValidatedWindowSpecificationOrWindowSpecificationValidationFailureEtcc2b734 as ValidationOutcome,
};
use crate::semantic::aggregates::child_expressions;
use crate::semantic::generic_compatibility::value_error;

pub(crate) fn type_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::TypeError,
        message: message.into(),
    }
}

/// Construct a frozen dataclass: its `__post_init__` checks, then the value.
pub(crate) fn checked<T>(
    value: T,
    check: impl FnOnce(&T) -> Result<(), PyError>,
) -> Result<Arc<T>, PyError> {
    check(&value)?;
    Ok(Arc::new(value))
}

pub(crate) fn ast_error(error: AstError) -> PyError {
    let kind = match error.kind {
        AstErrorKind::TypeError => PyErrorKind::TypeError,
        AstErrorKind::ValueError => PyErrorKind::ValueError,
    };
    PyError {
        kind,
        message: error.message.to_owned(),
    }
}

/// `span.path or name`.
fn path_or(span: &Span, name: &str) -> pyvalue::PyStr {
    match span.path.as_deref() {
        Some(path) if !path.is_empty() => path.clone(),
        _ => pyvalue::PyStr::from(name),
    }
}

/// `bound == WindowFrameBound(kind=kind)`: a plain dataclass compares by value.
fn bound_is(ast: &Ast, bound: Id<WindowFrameBound>, kind: WindowFrameBoundKind) -> bool {
    let bound = ast.get(bound);
    bound.kind == kind && bound.offset.is_none()
}

/// `a is b` for optional shared values.
fn same<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// The fields of a `TableDef | QueryDef` the namespace reads.
struct RelationBlock<'a> {
    span: &'a Span,
    name: &'a str,
    named_windows: &'a [Id<NamedWindowDeclaration>],
    select_items: &'a [Id<SelectItem>],
    kind: QueryBlockKind,
}

fn relation_block<'a>(ast: &'a Ast, definition: &TableDefOrQueryDef) -> RelationBlock<'a> {
    match definition {
        TableDefOrQueryDef::TableDef(id) => {
            let d = ast.get(*id);
            RelationBlock {
                span: &d.span,
                name: &d.name,
                named_windows: &d.named_windows,
                select_items: &d.select_items,
                kind: QueryBlockKind::Table,
            }
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let d = ast.get(*id);
            RelationBlock {
                span: &d.span,
                name: &d.name,
                named_windows: &d.named_windows,
                select_items: &d.select_items,
                kind: QueryBlockKind::Query,
            }
        }
    }
}

fn owner_query_block(owner: &Owner) -> &Arc<QueryBlockOccurrence> {
    match owner {
        Owner::NamedWindowOccurrence(occurrence) => &occurrence.query_block,
        Owner::WindowUseOccurrence(occurrence) => &occurrence.query_block,
    }
}

/// `NamedWindowResolutionIssue(kind=kind, name=name)` before its checks.
fn issue(kind: NamedWindowResolutionIssueKind, name: &str) -> NamedWindowResolutionIssue {
    NamedWindowResolutionIssue {
        kind,
        name: name.to_owned(),
        owner: None,
        reference: None,
        occurrences: Vec::new(),
        cycle: Vec::new(),
        component: None,
    }
}

fn provenance(
    component: NamedWindowComponentKind,
    origin: WindowComponentOrigin,
    source: Option<Owner>,
) -> Result<Arc<NamedWindowComponentProvenance>, PyError> {
    checked(
        NamedWindowComponentProvenance {
            component,
            origin,
            source,
        },
        NamedWindowComponentProvenance::__post_init__,
    )
}

/// py: `semantic/window_semantics.py:1918`
pub const WINDOW_FUNCTION_NAMES: &[&str] = &[
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
];

/// py: `semantic/window_semantics.py:70`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowExpressionStage {
    /// `WINDOW`
    Window,
}
impl WindowExpressionStage {
    pub const ALL: &'static [Self] = &[Self::Window];
    pub fn value(self) -> &'static str {
        match self {
            Self::Window => "WINDOW",
        }
    }
}
impl PartialOrd for WindowExpressionStage {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowExpressionStage {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:76`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFrameExclusion {
    /// `NO_OTHERS`
    NoOthers,
    /// `CURRENT_ROW`
    CurrentRow,
    /// `GROUP`
    Group,
    /// `TIES`
    Ties,
}
impl WindowFrameExclusion {
    pub const ALL: &'static [Self] = &[Self::NoOthers, Self::CurrentRow, Self::Group, Self::Ties];
    pub fn value(self) -> &'static str {
        match self {
            Self::NoOthers => "no_others",
            Self::CurrentRow => "current_row",
            Self::Group => "group",
            Self::Ties => "ties",
        }
    }
}
impl PartialOrd for WindowFrameExclusion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFrameExclusion {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:85`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFrameApplicability {
    /// `APPLICABLE`
    Applicable,
    /// `NOT_APPLICABLE`
    NotApplicable,
}
impl WindowFrameApplicability {
    pub const ALL: &'static [Self] = &[Self::Applicable, Self::NotApplicable];
    pub fn value(self) -> &'static str {
        match self {
            Self::Applicable => "applicable",
            Self::NotApplicable => "not_applicable",
        }
    }
}
impl PartialOrd for WindowFrameApplicability {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFrameApplicability {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:92`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowComponentOrigin {
    /// `LOCALLY_AUTHORED`
    LocallyAuthored,
    /// `INHERITED`
    Inherited,
    /// `EFFECTIVE_DEFAULT`
    EffectiveDefault,
    /// `NOT_APPLICABLE`
    NotApplicable,
}
impl WindowComponentOrigin {
    pub const ALL: &'static [Self] = &[
        Self::LocallyAuthored,
        Self::Inherited,
        Self::EffectiveDefault,
        Self::NotApplicable,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LocallyAuthored => "locally_authored",
            Self::Inherited => "inherited",
            Self::EffectiveDefault => "effective_default",
            Self::NotApplicable => "not_applicable",
        }
    }
}
impl PartialOrd for WindowComponentOrigin {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowComponentOrigin {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:101`
pub fn _effective_window_frame_exclusion(
    authored: AuthoredWindowFrameExclusion,
) -> WindowFrameExclusion {
    match authored {
        AuthoredWindowFrameExclusion::Omitted | AuthoredWindowFrameExclusion::NoOthers => {
            WindowFrameExclusion::NoOthers
        }
        AuthoredWindowFrameExclusion::CurrentRow => WindowFrameExclusion::CurrentRow,
        AuthoredWindowFrameExclusion::Group => WindowFrameExclusion::Group,
        AuthoredWindowFrameExclusion::Ties => WindowFrameExclusion::Ties,
    }
}

/// py: `semantic/window_semantics.py:112`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedWindowFrame {
    pub applicability: crate::semantic::window_semantics::WindowFrameApplicability,
    pub origin: crate::semantic::window_semantics::WindowComponentOrigin,
    pub authored: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AuthoredWindowFrame>,
    pub unit: Option<pietto_ast::ast_nodes::WindowFrameUnit>,
    pub start: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowFrameBound>>,
    pub end: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowFrameBound>>,
    pub exclusion: Option<crate::semantic::window_semantics::WindowFrameExclusion>,
}
impl ResolvedWindowFrame {
    /// `frame_holds_its_row` of this frame.
    #[must_use]
    pub fn holds_its_row(&self, ast: &Ast) -> bool {
        self.start.zip(self.end).is_some_and(|(start, end)| {
            let [start, end] = [start, end].map(|bound| frame_distance(ast, bound));
            frame_holds_its_row(start, end, self.exclusion)
        })
    }

    /// py: line 123
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.applicability == WindowFrameApplicability::NotApplicable {
            if self.origin != WindowComponentOrigin::NotApplicable {
                return Err(value_error(
                    "not-applicable frames require NOT_APPLICABLE origin",
                ));
            }
            if self.unit.is_some()
                || self.start.is_some()
                || self.end.is_some()
                || self.exclusion.is_some()
            {
                return Err(value_error(
                    "not-applicable frames forbid effective components",
                ));
            }
            return Ok(());
        }
        if self.origin == WindowComponentOrigin::NotApplicable {
            return Err(value_error(
                "applicable frames forbid NOT_APPLICABLE origin",
            ));
        }
        let (Some(unit), Some(start), Some(end), Some(exclusion)) =
            (self.unit, self.start, self.end, self.exclusion)
        else {
            return Err(value_error(
                "applicable frames require complete effective components",
            ));
        };
        let authored = ast.get(self.authored);
        if self.origin == WindowComponentOrigin::EffectiveDefault {
            if authored.kind != AuthoredWindowFrameKind::Omitted {
                return Err(value_error("defaulted frames require authored omission"));
            }
            if unit != WindowFrameUnit::Range
                || !bound_is(ast, start, WindowFrameBoundKind::UnboundedPreceding)
                || !bound_is(ast, end, WindowFrameBoundKind::CurrentRow)
                || exclusion != WindowFrameExclusion::NoOthers
            {
                return Err(value_error(
                    "defaulted frames require Pietto effective defaults",
                ));
            }
            return Ok(());
        }
        if authored.kind == AuthoredWindowFrameKind::Omitted {
            return Err(value_error(
                "authored or inherited frames require an explicit frame",
            ));
        }
        let authored_unit = authored.unit.expect("an explicit frame has a unit");
        let authored_start = authored.start.expect("an explicit frame has a start");
        let shorthand = authored.kind == AuthoredWindowFrameKind::Shorthand;
        if !shorthand {
            authored.end.expect("a BETWEEN frame has an end");
        }
        if unit != authored_unit
            || start != authored_start
            || (authored.kind == AuthoredWindowFrameKind::Between && Some(end) != authored.end)
            || (shorthand && !bound_is(ast, end, WindowFrameBoundKind::CurrentRow))
            || exclusion != _effective_window_frame_exclusion(authored.exclusion)
        {
            return Err(value_error(
                "resolved frame components must match authored evidence",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:206`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QueryBlockKind {
    /// `TABLE`
    Table,
    /// `QUERY`
    Query,
}
impl QueryBlockKind {
    pub const ALL: &'static [Self] = &[Self::Table, Self::Query];
    pub fn value(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Query => "query",
        }
    }
}
impl PartialOrd for QueryBlockKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for QueryBlockKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:214`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct QueryBlockOccurrence {
    pub source_id: pyvalue::PyStr,
    pub relation_name: String,
    pub kind: crate::semantic::window_semantics::QueryBlockKind,
    pub span: pietto_ast::ast_nodes::Span,
}
impl QueryBlockOccurrence {
    /// py: line 222
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.source_id.is_empty() {
            return Err(value_error(
                "query-block source identity must be nonempty text",
            ));
        }
        if self.relation_name.is_empty() {
            return Err(value_error(
                "query-block relation name must be nonempty text",
            ));
        }
        if self.source_id != path_or(&self.span, &self.relation_name) {
            return Err(value_error(
                "query-block source identity must match its span path or relation name",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:238`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedWindowOccurrence {
    pub query_block: std::sync::Arc<crate::semantic::window_semantics::QueryBlockOccurrence>,
    pub declaration_position: i64,
    pub span: pietto_ast::ast_nodes::Span,
}
impl NamedWindowOccurrence {
    /// py: line 245
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.declaration_position < 0 {
            return Err(value_error(
                "named-window declaration position must be nonnegative",
            ));
        }
        if self.span.path != self.query_block.span.path {
            return Err(value_error(
                "named-window span path must match its query block",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:259`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowUseOccurrence {
    pub query_block: std::sync::Arc<crate::semantic::window_semantics::QueryBlockOccurrence>,
    pub selected_output_ordinal: i64,
    pub kind: pietto_ast::ast_nodes::WindowUseKind,
    pub span: pietto_ast::ast_nodes::Span,
}
impl WindowUseOccurrence {
    /// py: line 267
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.selected_output_ordinal < 0 {
            return Err(value_error("window-use output ordinal must be nonnegative"));
        }
        if !matches!(
            self.kind,
            WindowUseKind::NamedDirect | WindowUseKind::NamedExtended
        ) {
            return Err(value_error(
                "named-window use occurrence requires a named use kind",
            ));
        }
        if self.span.path != self.query_block.span.path {
            return Err(value_error(
                "window-use span path must match its query block",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:287`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedWindowComponentKind {
    /// `PARTITION`
    Partition,
    /// `ORDER`
    Order,
    /// `FRAME`
    Frame,
}
impl NamedWindowComponentKind {
    pub const ALL: &'static [Self] = &[Self::Partition, Self::Order, Self::Frame];
    pub fn value(self) -> &'static str {
        match self {
            Self::Partition => "partition",
            Self::Order => "order",
            Self::Frame => "frame",
        }
    }
}
impl PartialOrd for NamedWindowComponentKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NamedWindowComponentKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:295`
pub type NamedWindowComponentSource = Owner;

/// py: `semantic/window_semantics.py:299`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedWindowComponentProvenance {
    pub component: crate::semantic::window_semantics::NamedWindowComponentKind,
    pub origin: crate::semantic::window_semantics::WindowComponentOrigin,
    pub source: Option<crate::semantic::window_semantics::NamedWindowComponentSource>,
}
impl NamedWindowComponentProvenance {
    /// py: line 306
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.origin == WindowComponentOrigin::NotApplicable
            && self.component != NamedWindowComponentKind::Frame
        {
            return Err(value_error(
                "not-applicable provenance requires a frame component",
            ));
        }
        if matches!(
            self.origin,
            WindowComponentOrigin::LocallyAuthored | WindowComponentOrigin::Inherited
        ) {
            if self.source.is_none() {
                return Err(value_error(
                    "local and inherited components require a source",
                ));
            }
        } else if self.source.is_some() {
            return Err(value_error(
                "default and not-applicable components forbid a source",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:332`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedWindowBaseResolution {
    pub owner: crate::py::NamedWindowOccurrenceOrWindowUseOccurrence,
    pub reference: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NamedWindowReference>,
    pub target_declaration:
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NamedWindowDeclaration>,
    pub target: std::sync::Arc<crate::semantic::window_semantics::NamedWindowOccurrence>,
}
impl NamedWindowBaseResolution {
    /// py: line 340
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let owner_block = owner_query_block(&self.owner);
        if **owner_block != *self.target.query_block {
            return Err(value_error(
                "named-window reference and target owners must match",
            ));
        }
        let declaration = ast.get(self.target_declaration);
        if ast.get(self.reference).name != declaration.name {
            return Err(value_error(
                "named-window reference spelling must match its target",
            ));
        }
        if self.target.span != declaration.span {
            return Err(value_error(
                "named-window target must retain its exact declaration",
            ));
        }
        _require_named_window_reference_owner(ast, self.reference, owner_block)
    }
}

/// py: `semantic/window_semantics.py:362`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedNamedWindowTemplate {
    pub declaration: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NamedWindowDeclaration>,
    pub occurrence: std::sync::Arc<crate::semantic::window_semantics::NamedWindowOccurrence>,
    pub base: Option<std::sync::Arc<crate::semantic::window_semantics::NamedWindowBaseResolution>>,
    pub base_template:
        Option<std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowTemplate>>,
    pub partition_by: Vec<pietto_ast::ast_nodes::Expr>,
    pub order_by: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>>,
    pub frame: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AuthoredWindowFrame>>,
    pub partition_provenance:
        Option<std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>>,
    pub ordering_provenance:
        Option<std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>>,
    pub frame_provenance:
        Option<std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>>,
}
impl ResolvedNamedWindowTemplate {
    /// py: line 376
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let declaration = ast.get(self.declaration);
        if self.occurrence.span != declaration.span {
            return Err(value_error(
                "named-window occurrence must retain declaration span",
            ));
        }
        match declaration.base {
            None => {
                if self.base.is_some() || self.base_template.is_some() {
                    return Err(value_error(
                        "root named-window templates forbid a resolved base",
                    ));
                }
            }
            Some(reference) => {
                let exact = match (&self.base, &self.base_template) {
                    (Some(base), Some(base_template)) => {
                        base.owner == Owner::NamedWindowOccurrence(self.occurrence.clone())
                            && base.reference == reference
                            && base.target_declaration == base_template.declaration
                            && base.target == base_template.occurrence
                            && base.target.query_block == self.occurrence.query_block
                    }
                    _ => false,
                };
                if !exact {
                    return Err(value_error(
                        "based named-window templates require the exact local base",
                    ));
                }
            }
        }
        if let Some(frame) = self.frame
            && ast.get(frame).kind == AuthoredWindowFrameKind::Omitted
        {
            return Err(value_error(
                "resolved named-window templates retain explicit frames",
            ));
        }
        let (local_partition, local_ordering, local_frame) =
            _local_components(ast, declaration.spec);
        let base_template = self.base_template.as_ref();
        let expected_partition = if !local_partition.is_empty() {
            local_partition.clone()
        } else {
            base_template.map_or_else(Vec::new, |base| base.partition_by.clone())
        };
        let expected_ordering = if !local_ordering.is_empty() {
            local_ordering.clone()
        } else {
            base_template.map_or_else(Vec::new, |base| base.order_by.clone())
        };
        let expected_frame = local_frame.or_else(|| base_template.and_then(|base| base.frame));
        if self.partition_by != expected_partition
            || self.order_by != expected_ordering
            || self.frame != expected_frame
        {
            return Err(value_error(
                "named-window template components must be exact",
            ));
        }
        _require_template_component_provenance(
            !local_partition.is_empty(),
            base_template.is_some_and(|base| !base.partition_by.is_empty()),
            NamedWindowComponentKind::Partition,
            self.partition_provenance.as_ref(),
            &self.occurrence,
            self.base.as_ref(),
            "partition",
        )?;
        _require_template_component_provenance(
            !local_ordering.is_empty(),
            base_template.is_some_and(|base| !base.order_by.is_empty()),
            NamedWindowComponentKind::Order,
            self.ordering_provenance.as_ref(),
            &self.occurrence,
            self.base.as_ref(),
            "ordering",
        )?;
        _require_template_component_provenance(
            local_frame.is_some(),
            base_template.is_some_and(|base| base.frame.is_some()),
            NamedWindowComponentKind::Frame,
            self.frame_provenance.as_ref(),
            &self.occurrence,
            self.base.as_ref(),
            "frame",
        )
    }
    /// py: line 481
    pub fn component_kinds(&self) -> BTreeSet<NamedWindowComponentKind> {
        _component_kinds(&self.partition_by, &self.order_by, self.frame)
    }
}

/// py: `semantic/window_semantics.py:488`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedNamedWindowNamespace {
    pub query_block: std::sync::Arc<crate::semantic::window_semantics::QueryBlockOccurrence>,
    pub definition: crate::py::TableDefOrQueryDef,
    pub declarations: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>,
    pub templates:
        Vec<std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowTemplate>>,
    pub resolution_order:
        Vec<std::sync::Arc<crate::semantic::window_semantics::NamedWindowOccurrence>>,
}
impl ResolvedNamedWindowNamespace {
    /// py: line 497
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let block = relation_block(ast, &self.definition);
        if *block.span != self.query_block.span
            || block.name != self.query_block.relation_name
            || block.named_windows != self.declarations.as_slice()
            || block.kind != self.query_block.kind
        {
            return Err(value_error(
                "named-window namespace must retain its exact relation block",
            ));
        }
        if self.templates.len() != self.declarations.len()
            || self
                .templates
                .iter()
                .zip(&self.declarations)
                .any(|(template, declaration)| template.declaration != *declaration)
        {
            return Err(value_error(
                "named-window templates must retain declaration order",
            ));
        }
        let names: HashSet<&str> = self
            .declarations
            .iter()
            .map(|declaration| ast.get(*declaration).name.as_str())
            .collect();
        if names.len() != self.declarations.len() {
            return Err(value_error(
                "resolved named-window namespaces require unique names",
            ));
        }
        for (position, (declaration, template)) in
            self.declarations.iter().zip(&self.templates).enumerate()
        {
            if template.occurrence.query_block != self.query_block
                || usize::try_from(template.occurrence.declaration_position) != Ok(position)
                || template.occurrence.span != ast.get(*declaration).span
            {
                return Err(value_error(
                    "named-window template occurrence identity must be exact",
                ));
            }
        }
        let template_occurrences: HashSet<&NamedWindowOccurrence> = self
            .templates
            .iter()
            .map(|template| &*template.occurrence)
            .collect();
        let ordered: HashSet<&NamedWindowOccurrence> =
            self.resolution_order.iter().map(|item| &**item).collect();
        if self.resolution_order.len() != self.templates.len() || template_occurrences != ordered {
            return Err(value_error(
                "named-window resolution order must cover every template",
            ));
        }
        let resolution_positions: HashMap<&NamedWindowOccurrence, usize> = self
            .resolution_order
            .iter()
            .enumerate()
            .map(|(position, occurrence)| (&**occurrence, position))
            .collect();
        let templates_by_occurrence: HashMap<
            &NamedWindowOccurrence,
            &Arc<ResolvedNamedWindowTemplate>,
        > = self
            .templates
            .iter()
            .map(|template| (&*template.occurrence, template))
            .collect();
        let templates_by_name: HashMap<&str, &Arc<ResolvedNamedWindowTemplate>> = self
            .templates
            .iter()
            .map(|template| (ast.get(template.declaration).name.as_str(), template))
            .collect();
        for template in &self.templates {
            let expected_base_template = ast.get(template.declaration).base.map(|reference| {
                *templates_by_name
                    .get(ast.get(reference).name.as_str())
                    .expect("KeyError: a base names a template")
            });
            if !same(template.base_template.as_ref(), expected_base_template) {
                return Err(value_error(
                    "named-window reference spelling must select the exact template",
                ));
            }
            let base_template = match &template.base {
                None => None,
                Some(base) => {
                    let base_template = templates_by_occurrence.get(&*base.target).copied();
                    let ordered = base_template.is_some_and(|base_template| {
                        same(Some(base_template), expected_base_template)
                            && resolution_positions[&*base_template.occurrence]
                                < resolution_positions[&*template.occurrence]
                    });
                    if !ordered {
                        return Err(value_error(
                            "named-window resolution order must place every base first",
                        ));
                    }
                    base_template
                }
            };
            _require_exact_template_components(ast, template, base_template)?;
        }
        Ok(())
    }
    /// py: line 591
    pub fn template_for_name(
        &self,
        ast: &Ast,
        name: &str,
    ) -> Option<Arc<ResolvedNamedWindowTemplate>> {
        self.declarations
            .iter()
            .zip(&self.templates)
            .find(|(declaration, _)| ast.get(**declaration).name == name)
            .map(|(_, template)| template.clone())
    }
}

/// py: `semantic/window_semantics.py:610`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedWindowResolutionIssueKind {
    /// `DUPLICATE_NAME`
    DuplicateName,
    /// `DANGLING_REFERENCE`
    DanglingReference,
    /// `CYCLE`
    Cycle,
    /// `COMPONENT_CONFLICT`
    ComponentConflict,
}
impl NamedWindowResolutionIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::DuplicateName,
        Self::DanglingReference,
        Self::Cycle,
        Self::ComponentConflict,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::DuplicateName => "duplicate_name",
            Self::DanglingReference => "dangling_reference",
            Self::Cycle => "cycle",
            Self::ComponentConflict => "component_conflict",
        }
    }
}
impl PartialOrd for NamedWindowResolutionIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NamedWindowResolutionIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:619`
pub type NamedWindowIssueOwner = Owner;

/// py: `semantic/window_semantics.py:623`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedWindowResolutionIssue {
    pub kind: crate::semantic::window_semantics::NamedWindowResolutionIssueKind,
    pub name: String,
    pub owner: Option<crate::semantic::window_semantics::NamedWindowIssueOwner>,
    pub reference: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NamedWindowReference>>,
    pub occurrences: Vec<std::sync::Arc<crate::semantic::window_semantics::NamedWindowOccurrence>>,
    pub cycle: Vec<std::sync::Arc<crate::semantic::window_semantics::NamedWindowOccurrence>>,
    pub component: Option<crate::semantic::window_semantics::NamedWindowComponentKind>,
}
impl NamedWindowResolutionIssue {
    /// py: line 634
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.name.is_empty() {
            return Err(value_error("named-window issue name must be nonempty text"));
        }
        let (message, valid) = match self.kind {
            NamedWindowResolutionIssueKind::DuplicateName => (
                "duplicate issues require only all duplicate occurrences",
                self.occurrences.len() >= 2
                    && self.owner.is_none()
                    && self.reference.is_none()
                    && self.component.is_none()
                    && self.cycle.is_empty(),
            ),
            NamedWindowResolutionIssueKind::DanglingReference => (
                "dangling issues require only owner and reference",
                self.owner.is_some()
                    && self.reference.is_some()
                    && self.occurrences.is_empty()
                    && self.cycle.is_empty()
                    && self.component.is_none(),
            ),
            NamedWindowResolutionIssueKind::Cycle => (
                "cycle issues require only a closed witness",
                self.cycle.len() >= 2
                    && self.cycle.first() == self.cycle.last()
                    && self.owner.is_none()
                    && self.reference.is_none()
                    && self.component.is_none()
                    && self.occurrences.is_empty(),
            ),
            NamedWindowResolutionIssueKind::ComponentConflict => (
                "component conflicts require owner, base, and component",
                self.owner.is_some()
                    && self.component.is_some()
                    && self.occurrences.len() == 1
                    && self.reference.is_none()
                    && self.cycle.is_empty(),
            ),
        };
        if valid {
            Ok(())
        } else {
            Err(value_error(message))
        }
    }
}

/// py: `semantic/window_semantics.py:703`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedWindowResolutionFailure {
    pub query_block: std::sync::Arc<crate::semantic::window_semantics::QueryBlockOccurrence>,
    pub declarations: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>,
    pub issues: Vec<std::sync::Arc<crate::semantic::window_semantics::NamedWindowResolutionIssue>>,
}
impl NamedWindowResolutionFailure {
    /// py: line 710
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.issues.is_empty() {
            return Err(value_error(
                "named-window failure requires ordered typed issues",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:726`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ComposedNamedWindowUse {
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub occurrence: std::sync::Arc<crate::semantic::window_semantics::WindowUseOccurrence>,
    pub namespace: std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    pub base: std::sync::Arc<crate::semantic::window_semantics::NamedWindowBaseResolution>,
    pub target_template:
        std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowTemplate>,
    pub partition_by: Vec<pietto_ast::ast_nodes::Expr>,
    pub order_by: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>>,
    pub frame: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AuthoredWindowFrame>>,
    pub partition_provenance:
        Option<std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>>,
    pub ordering_provenance:
        Option<std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>>,
    pub frame_provenance:
        Option<std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>>,
}
impl ComposedNamedWindowUse {
    /// py: line 741
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.expression);
        if window.use_kind == WindowUseKind::Inline {
            return Err(value_error(
                "composed named-window uses require named authorship",
            ));
        }
        let reference = window.base.expect("a named use has a base");
        let select_items = relation_block(ast, &self.namespace.definition).select_items;
        let selected = usize::try_from(self.occurrence.selected_output_ordinal)
            .ok()
            .and_then(|ordinal| select_items.get(ordinal));
        if self.occurrence.query_block != self.namespace.query_block
            || self.occurrence.span != window.span
            || self.occurrence.kind != window.use_kind
            || self.base.owner != Owner::WindowUseOccurrence(self.occurrence.clone())
            || reference != self.base.reference
            || self.base.target_declaration != self.target_template.declaration
            || self.base.target != self.target_template.occurrence
            || !selected
                .is_some_and(|item| ast.get(*item).expression.raw() == self.expression.raw())
        {
            return Err(value_error(
                "named-window use occurrence and base evidence must be exact",
            ));
        }
        let reference_name = &ast.get(reference).name;
        let exact_target = self
            .namespace
            .templates
            .iter()
            .find(|template| ast.get(template.declaration).name == *reference_name);
        if !exact_target.is_some_and(|target| Arc::ptr_eq(target, &self.target_template)) {
            return Err(value_error(
                "named-window use base must target its exact namespace",
            ));
        }
        if let Some(frame) = self.frame
            && ast.get(frame).kind == AuthoredWindowFrameKind::Omitted
        {
            return Err(value_error(
                "composed named-window frame must be explicit or absent",
            ));
        }
        let (local_partition, local_ordering, local_frame) =
            _local_components(ast, Some(window.spec));
        let target = &self.target_template;
        if self.partition_by
            != if local_partition.is_empty() {
                target.partition_by.clone()
            } else {
                local_partition.clone()
            }
            || self.order_by
                != if local_ordering.is_empty() {
                    target.order_by.clone()
                } else {
                    local_ordering.clone()
                }
            || self.frame != local_frame.or(target.frame)
        {
            return Err(value_error(
                "named-window use components must match exact composition",
            ));
        }
        _require_use_component_provenance(
            !local_partition.is_empty(),
            !target.partition_by.is_empty(),
            NamedWindowComponentKind::Partition,
            self.partition_provenance.as_ref(),
            &self.occurrence,
            &self.base,
            "partition",
        )?;
        _require_use_component_provenance(
            !local_ordering.is_empty(),
            !target.order_by.is_empty(),
            NamedWindowComponentKind::Order,
            self.ordering_provenance.as_ref(),
            &self.occurrence,
            &self.base,
            "ordering",
        )?;
        _require_use_component_provenance(
            local_frame.is_some(),
            target.frame.is_some(),
            NamedWindowComponentKind::Frame,
            self.frame_provenance.as_ref(),
            &self.occurrence,
            &self.base,
            "frame",
        )
    }
}

/// py: `semantic/window_semantics.py:845`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedWindowUseResolutionFailure {
    pub namespace: std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    pub occurrence: std::sync::Arc<crate::semantic::window_semantics::WindowUseOccurrence>,
    pub issues: Vec<std::sync::Arc<crate::semantic::window_semantics::NamedWindowResolutionIssue>>,
}
impl NamedWindowUseResolutionFailure {
    /// py: line 852
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.occurrence.query_block != self.namespace.query_block {
            return Err(value_error(
                "named-window use failure must retain its exact query block",
            ));
        }
        if self.issues.is_empty() {
            return Err(value_error(
                "named-window use failure requires ordered issues",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:870`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AuthoredWindowSpecification {
    pub span: pietto_ast::ast_nodes::Span,
    pub partition_by: Vec<pietto_ast::ast_nodes::Expr>,
    pub order_by: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>>,
    pub frame: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AuthoredWindowFrame>,
}
impl AuthoredWindowSpecification {
    /// py: line 878
    /// The checks are all type checks, which Rust's types make.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:893`
pub fn authored_window_specification_from_ast(
    ast: &Ast,
    specification: Id<WindowSpec>,
) -> Arc<AuthoredWindowSpecification> {
    let specification = ast.get(specification);
    Arc::new(AuthoredWindowSpecification {
        span: specification.span.clone(),
        partition_by: specification.partition_by.clone(),
        order_by: specification.order_by.clone(),
        frame: specification.frame,
    })
}

/// py: `semantic/window_semantics.py:909`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedWindowSpecification {
    pub authored: std::sync::Arc<crate::semantic::window_semantics::AuthoredWindowSpecification>,
    pub partition_by: Vec<pietto_ast::ast_nodes::Expr>,
    pub order_by: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>>,
    pub partition_origin: crate::semantic::window_semantics::WindowComponentOrigin,
    pub ordering_origin: crate::semantic::window_semantics::WindowComponentOrigin,
    pub frame: std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFrame>,
}
impl ResolvedWindowSpecification {
    /// py: line 919
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_resolved_component_origin(
            &self.partition_by,
            &self.authored.partition_by,
            self.partition_origin,
            "partition",
        )?;
        _require_resolved_component_origin(
            &self.order_by,
            &self.authored.order_by,
            self.ordering_origin,
            "ordering",
        )
    }
}

/// py: `semantic/window_semantics.py:946`
pub fn _require_resolved_component_origin<T: PartialEq>(
    values: &[T],
    authored_values: &[T],
    origin: WindowComponentOrigin,
    label: &str,
) -> Result<(), PyError> {
    match origin {
        WindowComponentOrigin::NotApplicable => Err(value_error(format!(
            "resolved {label} forbids NOT_APPLICABLE origin"
        ))),
        WindowComponentOrigin::EffectiveDefault => {
            if !values.is_empty() || !authored_values.is_empty() {
                return Err(value_error(format!(
                    "defaulted {label} requires authored omission"
                )));
            }
            Ok(())
        }
        WindowComponentOrigin::LocallyAuthored => {
            if values.is_empty() || values != authored_values {
                return Err(value_error(format!(
                    "local {label} must equal authored values"
                )));
            }
            Ok(())
        }
        WindowComponentOrigin::Inherited => {
            if values.is_empty() || !authored_values.is_empty() {
                return Err(value_error(format!(
                    "inherited {label} requires local omission and values"
                )));
            }
            Ok(())
        }
    }
}

/// py: `semantic/window_semantics.py:967`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedNamedWindowUse {
    pub composed: std::sync::Arc<crate::semantic::window_semantics::ComposedNamedWindowUse>,
    pub function_identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub function_policy:
        std::sync::Arc<crate::semantic::window_semantics::WindowFunctionFramePolicy>,
    pub resolved: std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowSpecification>,
    pub partition_provenance:
        std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>,
    pub ordering_provenance:
        std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>,
    pub frame_provenance:
        std::sync::Arc<crate::semantic::window_semantics::NamedWindowComponentProvenance>,
}
impl ResolvedNamedWindowUse {
    /// py: line 978
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.composed.expression);
        if *self.function_identity != window.identity
            || self.function_policy.identity != self.function_identity
        {
            return Err(value_error(
                "named-window use and function policy identity must match",
            ));
        }
        let local_specification = ast.get(window.spec);
        let authored = &self.resolved.authored;
        if authored.span != window.span
            || authored.partition_by != local_specification.partition_by
            || authored.order_by != local_specification.order_by
            || authored.frame != local_specification.frame
        {
            return Err(value_error(
                "resolved named-window use must retain exact local authored components",
            ));
        }
        if self.resolved.partition_by != self.composed.partition_by {
            return Err(value_error(
                "resolved named-window partition must match composition",
            ));
        }
        if self.resolved.order_by != self.composed.order_by {
            return Err(value_error(
                "resolved named-window ordering must match composition",
            ));
        }
        if self.resolved.frame.applicability != self.function_policy.required_frame_applicability()
        {
            return Err(value_error(
                "resolved named-window frame must match actual policy",
            ));
        }
        if self.resolved.partition_origin != self.partition_provenance.origin {
            return Err(value_error(
                "resolved named-window partition origin must match",
            ));
        }
        if self.resolved.ordering_origin != self.ordering_provenance.origin {
            return Err(value_error(
                "resolved named-window ordering origin must match",
            ));
        }
        match &self.composed.partition_provenance {
            None => {
                if self.partition_provenance.origin != WindowComponentOrigin::EffectiveDefault {
                    return Err(value_error(
                        "absent named-window partition must default at use",
                    ));
                }
            }
            Some(explicit) => {
                if self.partition_provenance != *explicit {
                    return Err(value_error(
                        "explicit named-window partition provenance must survive",
                    ));
                }
            }
        }
        match &self.composed.ordering_provenance {
            None => {
                if self.ordering_provenance.origin != WindowComponentOrigin::EffectiveDefault {
                    return Err(value_error(
                        "absent named-window ordering must default at use",
                    ));
                }
            }
            Some(explicit) => {
                if self.ordering_provenance != *explicit {
                    return Err(value_error(
                        "explicit named-window ordering provenance must survive",
                    ));
                }
            }
        }
        match &self.composed.frame_provenance {
            None => {
                if self.frame_provenance.source.is_some()
                    || self.resolved.frame.origin != self.frame_provenance.origin
                {
                    return Err(value_error("resolved named-window frame origin must match"));
                }
            }
            Some(explicit) => {
                if self.frame_provenance != *explicit {
                    return Err(value_error(
                        "explicit named-window frame provenance must survive",
                    ));
                }
                let expected_origin = if self.resolved.frame.applicability
                    == WindowFrameApplicability::NotApplicable
                {
                    WindowComponentOrigin::NotApplicable
                } else {
                    explicit.origin
                };
                if self.resolved.frame.origin != expected_origin {
                    return Err(value_error(
                        "explicit named-window frame origin must match provenance and policy",
                    ));
                }
            }
        }
        _require_provenance_component(
            &self.partition_provenance,
            NamedWindowComponentKind::Partition,
            "resolved named-window partition",
        )?;
        _require_provenance_component(
            &self.ordering_provenance,
            NamedWindowComponentKind::Order,
            "resolved named-window ordering",
        )?;
        _require_provenance_component(
            &self.frame_provenance,
            NamedWindowComponentKind::Frame,
            "resolved named-window frame",
        )?;
        if self.resolved.frame.authored != self.composed.frame.unwrap_or(local_specification.frame)
        {
            return Err(value_error(
                "resolved named-window frame authorship must be exact",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:1078`
pub fn resolve_authored_window_specification(
    ast: &mut Ast,
    authored: &Arc<AuthoredWindowSpecification>,
    frame_applicability: WindowFrameApplicability,
) -> Result<Arc<ResolvedWindowSpecification>, PyError> {
    let origin = |present: bool| {
        if present {
            WindowComponentOrigin::LocallyAuthored
        } else {
            WindowComponentOrigin::EffectiveDefault
        }
    };
    let frame = _resolve_authored_window_frame(ast, authored.frame, frame_applicability)?;
    checked(
        ResolvedWindowSpecification {
            authored: authored.clone(),
            partition_by: authored.partition_by.clone(),
            order_by: authored.order_by.clone(),
            partition_origin: origin(!authored.partition_by.is_empty()),
            ordering_origin: origin(!authored.order_by.is_empty()),
            frame,
        },
        ResolvedWindowSpecification::__post_init__,
    )
}

/// py: `semantic/window_semantics.py:1110`
pub fn _resolve_authored_window_frame(
    ast: &mut Ast,
    authored: Id<AuthoredWindowFrame>,
    frame_applicability: WindowFrameApplicability,
) -> Result<Arc<ResolvedWindowFrame>, PyError> {
    let frame = if frame_applicability == WindowFrameApplicability::NotApplicable {
        ResolvedWindowFrame {
            applicability: frame_applicability,
            origin: WindowComponentOrigin::NotApplicable,
            authored,
            unit: None,
            start: None,
            end: None,
            exclusion: None,
        }
    } else {
        let written = ast.get(authored).clone();
        let mut bound = |kind| ast.push(WindowFrameBound { kind, offset: None });
        if written.kind == AuthoredWindowFrameKind::Omitted {
            ResolvedWindowFrame {
                applicability: frame_applicability,
                origin: WindowComponentOrigin::EffectiveDefault,
                authored,
                unit: Some(WindowFrameUnit::Range),
                start: Some(bound(WindowFrameBoundKind::UnboundedPreceding)),
                end: Some(bound(WindowFrameBoundKind::CurrentRow)),
                exclusion: Some(WindowFrameExclusion::NoOthers),
            }
        } else {
            let unit = written.unit.expect("an explicit frame has a unit");
            let start = written.start.expect("an explicit frame has a start");
            let end = if written.kind == AuthoredWindowFrameKind::Shorthand {
                bound(WindowFrameBoundKind::CurrentRow)
            } else {
                written.end.expect("a BETWEEN frame has an end")
            };
            ResolvedWindowFrame {
                applicability: frame_applicability,
                origin: WindowComponentOrigin::LocallyAuthored,
                authored,
                unit: Some(unit),
                start: Some(start),
                end: Some(end),
                exclusion: Some(_effective_window_frame_exclusion(written.exclusion)),
            }
        }
    };
    checked(frame, |frame| frame.__post_init__(ast))
}

/// py: `semantic/window_semantics.py:1153`
pub fn resolve_named_window_namespace(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
) -> Result<NamespaceOrFailure, PyError> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.window_semantics.resolve_named_window_namespace");
    let relation = match definition {
        TableDefOrQueryDef::TableDef(id) => TableDefOrQueryDefOrSetRelationDef::TableDef(*id),
        TableDefOrQueryDef::QueryDef(id) => TableDefOrQueryDefOrSetRelationDef::QueryDef(*id),
    };
    let query_block = _query_block_occurrence(ast, &relation)?;
    resolve_named_window_namespace_for_query_block(ast, definition, &query_block)
}

/// py: `semantic/window_semantics.py:1166`
pub fn resolve_named_window_namespace_for_query_block(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    query_block: &Arc<QueryBlockOccurrence>,
) -> Result<NamespaceOrFailure, PyError> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.window_semantics.resolve_named_window_namespace");
    let block = relation_block(ast, definition);
    if query_block.source_id != path_or(block.span, block.name)
        || query_block.relation_name != block.name
        || query_block.kind != block.kind
        || query_block.span != *block.span
    {
        return Err(value_error(
            "named-window query block must retain its exact relation",
        ));
    }
    let declarations = block.named_windows.to_vec();
    for declaration in &declarations {
        if let Some(base) = ast.get(*declaration).base {
            _require_named_window_reference_owner(ast, base, query_block)?;
        }
    }
    let name = |declaration: Id<NamedWindowDeclaration>| ast.get(declaration).name.as_str();
    let occurrences = declarations
        .iter()
        .enumerate()
        .map(|(position, declaration)| {
            checked(
                NamedWindowOccurrence {
                    query_block: query_block.clone(),
                    declaration_position: i64::try_from(position).expect("a position fits i64"),
                    span: ast.get(*declaration).span.clone(),
                },
                NamedWindowOccurrence::__post_init__,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let failure = |issues: Vec<Arc<NamedWindowResolutionIssue>>| {
        Ok(NamespaceOrFailure::NamedWindowResolutionFailure(checked(
            NamedWindowResolutionFailure {
                query_block: query_block.clone(),
                declarations: declarations.clone(),
                issues,
            },
            NamedWindowResolutionFailure::__post_init__,
        )?))
    };
    let mut occurrences_by_name: IndexMap<&str, Vec<Arc<NamedWindowOccurrence>>> = IndexMap::new();
    for (declaration, occurrence) in declarations.iter().zip(&occurrences) {
        occurrences_by_name
            .entry(name(*declaration))
            .or_default()
            .push(occurrence.clone());
    }
    let duplicate_issues = occurrences_by_name
        .iter()
        .filter(|(_, matches)| matches.len() > 1)
        .map(|(duplicate, matches)| {
            checked(
                NamedWindowResolutionIssue {
                    occurrences: matches.clone(),
                    ..issue(NamedWindowResolutionIssueKind::DuplicateName, duplicate)
                },
                NamedWindowResolutionIssue::__post_init__,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    if !duplicate_issues.is_empty() {
        return failure(duplicate_issues);
    }

    let declaration_by_name: IndexMap<String, Id<NamedWindowDeclaration>> = declarations
        .iter()
        .map(|declaration| (name(*declaration).to_owned(), *declaration))
        .collect();
    let occurrence_by_name: IndexMap<String, Arc<NamedWindowOccurrence>> = declarations
        .iter()
        .zip(&occurrences)
        .map(|(declaration, occurrence)| (name(*declaration).to_owned(), occurrence.clone()))
        .collect();
    let mut dangling_issues = Vec::new();
    for (declaration, occurrence) in declarations.iter().zip(&occurrences) {
        if let Some(base) = ast.get(*declaration).base {
            let base_name = &ast.get(base).name;
            if !declaration_by_name.contains_key(base_name) {
                dangling_issues.push(checked(
                    NamedWindowResolutionIssue {
                        owner: Some(Owner::NamedWindowOccurrence(occurrence.clone())),
                        reference: Some(base),
                        ..issue(NamedWindowResolutionIssueKind::DanglingReference, base_name)
                    },
                    NamedWindowResolutionIssue::__post_init__,
                )?);
            }
        }
    }
    if !dangling_issues.is_empty() {
        return failure(dangling_issues);
    }

    let resolution_names = _named_window_resolution_order(ast, &declaration_by_name);
    if resolution_names.len() != declarations.len() {
        let resolved_names: BTreeSet<String> = resolution_names.iter().cloned().collect();
        return failure(_named_window_cycle_issues(
            ast,
            &declaration_by_name,
            &occurrence_by_name,
            &resolved_names,
        )?);
    }

    let mut explicit_components: HashMap<&str, BTreeSet<NamedWindowComponentKind>> = HashMap::new();
    let mut conflict_issues = Vec::new();
    for resolved in &resolution_names {
        let declaration = ast.get(declaration_by_name[resolved.as_str()]);
        let local = _local_component_kinds(ast, declaration.spec);
        let (base_components, base_occurrence) = match declaration.base {
            None => (BTreeSet::new(), None),
            Some(base) => {
                let base_name = ast.get(base).name.as_str();
                (
                    explicit_components[base_name].clone(),
                    Some(occurrence_by_name[base_name].clone()),
                )
            }
        };
        for component in NamedWindowComponentKind::ALL {
            if local.contains(component) && base_components.contains(component) {
                conflict_issues.push(checked(
                    NamedWindowResolutionIssue {
                        owner: Some(Owner::NamedWindowOccurrence(
                            occurrence_by_name[resolved.as_str()].clone(),
                        )),
                        occurrences: vec![base_occurrence.clone().expect("a conflict has a base")],
                        component: Some(*component),
                        ..issue(NamedWindowResolutionIssueKind::ComponentConflict, resolved)
                    },
                    NamedWindowResolutionIssue::__post_init__,
                )?);
            }
        }
        explicit_components.insert(
            resolved.as_str(),
            local.union(&base_components).copied().collect(),
        );
    }
    if !conflict_issues.is_empty() {
        return failure(conflict_issues);
    }

    let mut template_by_name: HashMap<&str, Arc<ResolvedNamedWindowTemplate>> = HashMap::new();
    for resolved in &resolution_names {
        let declaration = declaration_by_name[resolved.as_str()];
        let base_template = ast
            .get(declaration)
            .base
            .map(|base| template_by_name[ast.get(base).name.as_str()].clone());
        let template = _compose_named_window_template(
            ast,
            declaration,
            &occurrence_by_name[resolved.as_str()],
            base_template.as_ref(),
        )?;
        template_by_name.insert(resolved.as_str(), template);
    }
    let templates = declarations
        .iter()
        .map(|declaration| template_by_name[name(*declaration)].clone())
        .collect();
    let resolution_order = resolution_names
        .iter()
        .map(|resolved| occurrence_by_name[resolved.as_str()].clone())
        .collect();
    Ok(NamespaceOrFailure::ResolvedNamedWindowNamespace(checked(
        ResolvedNamedWindowNamespace {
            query_block: query_block.clone(),
            definition: *definition,
            declarations: declarations.clone(),
            templates,
            resolution_order,
        },
        |namespace| namespace.__post_init__(ast),
    )?))
}

/// py: `semantic/window_semantics.py:1311`
pub fn compose_named_window_use(
    ast: &Ast,
    namespace: &Arc<ResolvedNamedWindowNamespace>,
    expression: Id<WindowExpr>,
    selected_output_ordinal: i64,
) -> Result<ComposedOrFailure, PyError> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.window_semantics.compose_named_window_use");
    let window = ast.get(expression);
    let reference = match window.base {
        Some(base) if window.use_kind != WindowUseKind::Inline => base,
        _ => {
            return Err(value_error(
                "named-window composition requires named authorship",
            ));
        }
    };
    _require_named_window_reference_owner(ast, reference, &namespace.query_block)?;
    let select_items = relation_block(ast, &namespace.definition).select_items;
    let selected = usize::try_from(selected_output_ordinal)
        .ok()
        .and_then(|ordinal| select_items.get(ordinal));
    if !selected.is_some_and(|item| ast.get(*item).expression.raw() == expression.raw()) {
        return Err(value_error(
            "named-window use ordinal must select its exact expression",
        ));
    }
    let occurrence = checked(
        WindowUseOccurrence {
            query_block: namespace.query_block.clone(),
            selected_output_ordinal,
            kind: window.use_kind,
            span: window.span.clone(),
        },
        WindowUseOccurrence::__post_init__,
    )?;
    let owner = Owner::WindowUseOccurrence(occurrence.clone());
    let base_name = &ast.get(reference).name;
    let failure = |issues: Vec<Arc<NamedWindowResolutionIssue>>| {
        Ok(ComposedOrFailure::NamedWindowUseResolutionFailure(checked(
            NamedWindowUseResolutionFailure {
                namespace: namespace.clone(),
                occurrence: occurrence.clone(),
                issues,
            },
            NamedWindowUseResolutionFailure::__post_init__,
        )?))
    };
    let Some(target) = namespace.template_for_name(ast, base_name) else {
        return failure(vec![checked(
            NamedWindowResolutionIssue {
                owner: Some(owner),
                reference: Some(reference),
                ..issue(NamedWindowResolutionIssueKind::DanglingReference, base_name)
            },
            NamedWindowResolutionIssue::__post_init__,
        )?]);
    };

    let local_components = _local_component_kinds(ast, Some(window.spec));
    let target_components = target.component_kinds();
    let conflicts = NamedWindowComponentKind::ALL
        .iter()
        .filter(|component| {
            local_components.contains(component) && target_components.contains(component)
        })
        .map(|component| {
            checked(
                NamedWindowResolutionIssue {
                    owner: Some(owner.clone()),
                    occurrences: vec![target.occurrence.clone()],
                    component: Some(*component),
                    ..issue(NamedWindowResolutionIssueKind::ComponentConflict, base_name)
                },
                NamedWindowResolutionIssue::__post_init__,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    if !conflicts.is_empty() {
        return failure(conflicts);
    }

    let (local_partition, local_ordering, local_frame) = _local_components(ast, Some(window.spec));
    let base = checked(
        NamedWindowBaseResolution {
            owner,
            reference,
            target_declaration: target.declaration,
            target: target.occurrence.clone(),
        },
        |base| base.__post_init__(ast),
    )?;
    let partition_provenance = _use_component_provenance(
        !local_partition.is_empty(),
        local_partition.is_empty() && !target.partition_by.is_empty(),
        &occurrence,
        &target.occurrence,
        NamedWindowComponentKind::Partition,
    )?;
    let ordering_provenance = _use_component_provenance(
        !local_ordering.is_empty(),
        local_ordering.is_empty() && !target.order_by.is_empty(),
        &occurrence,
        &target.occurrence,
        NamedWindowComponentKind::Order,
    )?;
    let frame_provenance = _use_component_provenance(
        local_frame.is_some(),
        local_frame.is_none() && target.frame.is_some(),
        &occurrence,
        &target.occurrence,
        NamedWindowComponentKind::Frame,
    )?;
    let composed = checked(
        ComposedNamedWindowUse {
            expression,
            occurrence: occurrence.clone(),
            namespace: namespace.clone(),
            base,
            target_template: target.clone(),
            partition_by: if local_partition.is_empty() {
                target.partition_by.clone()
            } else {
                local_partition
            },
            order_by: if local_ordering.is_empty() {
                target.order_by.clone()
            } else {
                local_ordering
            },
            frame: local_frame.or(target.frame),
            partition_provenance,
            ordering_provenance,
            frame_provenance,
        },
        |composed| composed.__post_init__(ast),
    )?;
    Ok(ComposedOrFailure::ComposedNamedWindowUse(composed))
}

/// py: `semantic/window_semantics.py:1412`
pub fn resolve_composed_named_window_use(
    ast: &mut Ast,
    composed: &Arc<ComposedNamedWindowUse>,
    function_identity: &Arc<WindowFunctionIdentity>,
    function_policy: &Arc<WindowFunctionFramePolicy>,
) -> Result<Arc<ResolvedNamedWindowUse>, PyError> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.window_semantics.resolve_composed_named_window_use");
    let window = ast.get(composed.expression).clone();
    if **function_identity != window.identity || function_policy.identity != *function_identity {
        return Err(value_error(
            "named-window use requires its actual function policy",
        ));
    }
    let frame_applicability = function_policy.required_frame_applicability();
    let local_specification = ast.get(window.spec).clone();
    let authored = checked(
        AuthoredWindowSpecification {
            span: window.span.clone(),
            partition_by: local_specification.partition_by.clone(),
            order_by: local_specification.order_by.clone(),
            frame: local_specification.frame,
        },
        AuthoredWindowSpecification::__post_init__,
    )?;
    let partition_provenance = match &composed.partition_provenance {
        Some(explicit) => explicit.clone(),
        None => provenance(
            NamedWindowComponentKind::Partition,
            WindowComponentOrigin::EffectiveDefault,
            None,
        )?,
    };
    let ordering_provenance = match &composed.ordering_provenance {
        Some(explicit) => explicit.clone(),
        None => provenance(
            NamedWindowComponentKind::Order,
            WindowComponentOrigin::EffectiveDefault,
            None,
        )?,
    };
    let (resolved_frame, frame_provenance) = if frame_applicability
        == WindowFrameApplicability::NotApplicable
    {
        let resolved_frame = checked(
            ResolvedWindowFrame {
                applicability: frame_applicability,
                origin: WindowComponentOrigin::NotApplicable,
                authored: composed.frame.unwrap_or(authored.frame),
                unit: None,
                start: None,
                end: None,
                exclusion: None,
            },
            |frame| frame.__post_init__(ast),
        )?;
        let frame_provenance = match &composed.frame_provenance {
            Some(explicit) => explicit.clone(),
            None => provenance(
                NamedWindowComponentKind::Frame,
                WindowComponentOrigin::NotApplicable,
                None,
            )?,
        };
        (resolved_frame, frame_provenance)
    } else if let Some(frame) = composed.frame {
        let mut resolved_frame = _resolve_authored_window_frame(ast, frame, frame_applicability)?;
        let explicit = composed
            .frame_provenance
            .clone()
            .expect("an explicit composed frame has provenance");
        if explicit.origin == WindowComponentOrigin::Inherited {
            resolved_frame = checked(
                ResolvedWindowFrame {
                    origin: WindowComponentOrigin::Inherited,
                    ..(*resolved_frame).clone()
                },
                |frame| frame.__post_init__(ast),
            )?;
        }
        (resolved_frame, explicit)
    } else {
        (
            _resolve_authored_window_frame(ast, authored.frame, frame_applicability)?,
            provenance(
                NamedWindowComponentKind::Frame,
                WindowComponentOrigin::EffectiveDefault,
                None,
            )?,
        )
    };
    let resolved = checked(
        ResolvedWindowSpecification {
            authored,
            partition_by: composed.partition_by.clone(),
            order_by: composed.order_by.clone(),
            partition_origin: partition_provenance.origin,
            ordering_origin: ordering_provenance.origin,
            frame: resolved_frame,
        },
        ResolvedWindowSpecification::__post_init__,
    )?;
    checked(
        ResolvedNamedWindowUse {
            composed: composed.clone(),
            function_identity: function_identity.clone(),
            function_policy: function_policy.clone(),
            resolved,
            partition_provenance,
            ordering_provenance,
            frame_provenance,
        },
        |resolved_use| resolved_use.__post_init__(ast),
    )
}

/// py: `semantic/window_semantics.py:1509`
pub fn _effective_named_window_expression(
    ast: &mut Ast,
    resolved_use: &Arc<ResolvedNamedWindowUse>,
) -> Result<Id<WindowExpr>, PyError> {
    let composed = &resolved_use.composed;
    let window = ast.get(composed.expression).clone();
    let spec_span = ast.get(window.spec).span.clone();
    let frame = match composed.frame {
        Some(frame) => frame,
        None => ast
            .push_checked(AuthoredWindowFrame {
                kind: AuthoredWindowFrameKind::Omitted,
                unit: None,
                start: None,
                end: None,
                exclusion: AuthoredWindowFrameExclusion::Omitted,
            })
            .map_err(ast_error)?,
    };
    let spec = ast
        .push_checked(WindowSpec {
            span: spec_span,
            partition_by: composed.partition_by.clone(),
            order_by: composed.order_by.clone(),
            frame,
        })
        .map_err(ast_error)?;
    ast.push_checked(WindowExpr {
        span: window.span,
        call: window.call,
        spec,
        identity: window.identity,
        use_kind: WindowUseKind::Inline,
        base: None,
        nth_direction: window.nth_direction,
        null_treatment: window.null_treatment,
    })
    .map_err(ast_error)
}

/// py: `semantic/window_semantics.py:1536`
pub fn _query_block_occurrence(
    ast: &Ast,
    definition: &TableDefOrQueryDefOrSetRelationDef,
) -> Result<Arc<QueryBlockOccurrence>, PyError> {
    let (span, name, kind) = match definition {
        TableDefOrQueryDefOrSetRelationDef::TableDef(id) => {
            let d = ast.get(*id);
            (&d.span, &d.name, QueryBlockKind::Table)
        }
        TableDefOrQueryDefOrSetRelationDef::QueryDef(id) => {
            let d = ast.get(*id);
            (&d.span, &d.name, QueryBlockKind::Query)
        }
        TableDefOrQueryDefOrSetRelationDef::SetRelationDef(id) => {
            let d = ast.get(*id);
            let value = d.kind.value();
            let kind = QueryBlockKind::ALL
                .iter()
                .copied()
                .find(|kind| kind.value() == value)
                .ok_or_else(|| value_error(format!("'{value}' is not a valid QueryBlockKind")))?;
            (&d.span, &d.name, kind)
        }
    };
    checked(
        QueryBlockOccurrence {
            source_id: path_or(span, name),
            relation_name: name.clone(),
            kind,
            span: span.clone(),
        },
        QueryBlockOccurrence::__post_init__,
    )
}

/// py: `semantic/window_semantics.py:1555`
pub fn _require_named_window_reference_owner(
    ast: &Ast,
    reference: Id<NamedWindowReference>,
    query_block: &Arc<QueryBlockOccurrence>,
) -> Result<(), PyError> {
    if ast.get(reference).span.path != query_block.span.path {
        return Err(value_error(
            "named-window reference must belong to its owner block",
        ));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:1563`
pub fn _named_window_resolution_order(
    ast: &Ast,
    declarations: &IndexMap<String, Id<NamedWindowDeclaration>>,
) -> Vec<String> {
    let mut children: HashMap<&str, Vec<&str>> = declarations
        .keys()
        .map(|name| (name.as_str(), Vec::new()))
        .collect();
    let mut dependency_counts: HashMap<&str, usize> = HashMap::new();
    let mut ready = BinaryHeap::new();
    for (name, declaration) in declarations {
        match ast.get(*declaration).base {
            None => {
                dependency_counts.insert(name, 0);
                ready.push(Reverse(name.as_str()));
            }
            Some(base) => {
                dependency_counts.insert(name, 1);
                children
                    .get_mut(ast.get(base).name.as_str())
                    .expect("KeyError: a base names a declaration")
                    .push(name);
            }
        }
    }
    let mut order = Vec::new();
    while let Some(Reverse(name)) = ready.pop() {
        order.push(name.to_owned());
        let mut waiting = children[name].clone();
        waiting.sort_unstable();
        for child in waiting {
            let count = dependency_counts
                .get_mut(child)
                .expect("every child has a count");
            *count -= 1;
            if *count == 0 {
                ready.push(Reverse(child));
            }
        }
    }
    order
}

/// py: `semantic/window_semantics.py:1585`
pub fn _named_window_cycle_issues(
    ast: &Ast,
    declarations: &IndexMap<String, Id<NamedWindowDeclaration>>,
    occurrences: &IndexMap<String, Arc<NamedWindowOccurrence>>,
    resolved_names: &BTreeSet<String>,
) -> Result<Vec<Arc<NamedWindowResolutionIssue>>, PyError> {
    let unresolved: BTreeSet<&str> = declarations
        .keys()
        .map(String::as_str)
        .filter(|name| !resolved_names.contains(*name))
        .collect();
    let mut completed: HashSet<&str> = HashSet::new();
    let mut witnesses: Vec<Vec<&str>> = Vec::new();
    for start in &unresolved {
        if completed.contains(start) {
            continue;
        }
        let mut path: Vec<&str> = Vec::new();
        let mut positions: HashMap<&str, usize> = HashMap::new();
        let mut current: &str = start;
        while unresolved.contains(current) && !positions.contains_key(current) {
            if completed.contains(current) {
                break;
            }
            positions.insert(current, path.len());
            path.push(current);
            let base = ast
                .get(declarations[current])
                .base
                .expect("an unresolved declaration has a base");
            current = ast.get(base).name.as_str();
        }
        if let Some(&first_position) = positions.get(current) {
            let cycle = &path[first_position..];
            let first = (0..cycle.len())
                .min_by_key(|index| cycle[*index])
                .expect("a cycle is nonempty");
            let mut canonical: Vec<&str> = cycle[first..]
                .iter()
                .chain(&cycle[..first])
                .copied()
                .collect();
            canonical.push(canonical[0]);
            witnesses.push(canonical);
        }
        completed.extend(path);
    }
    witnesses
        .iter()
        .map(|witness| {
            checked(
                NamedWindowResolutionIssue {
                    cycle: witness
                        .iter()
                        .map(|name| occurrences[*name].clone())
                        .collect(),
                    ..issue(NamedWindowResolutionIssueKind::Cycle, &witness.join(" -> "))
                },
                NamedWindowResolutionIssue::__post_init__,
            )
        })
        .collect()
}

/// py: `semantic/window_semantics.py:1624`
pub fn _compose_named_window_template(
    ast: &Ast,
    declaration: Id<NamedWindowDeclaration>,
    occurrence: &Arc<NamedWindowOccurrence>,
    base_template: Option<&Arc<ResolvedNamedWindowTemplate>>,
) -> Result<Arc<ResolvedNamedWindowTemplate>, PyError> {
    let written = ast.get(declaration);
    let (local_partition, local_ordering, local_frame) = _local_components(ast, written.spec);
    let base = match base_template {
        None => None,
        Some(base_template) => Some(checked(
            NamedWindowBaseResolution {
                owner: Owner::NamedWindowOccurrence(occurrence.clone()),
                reference: written.base.expect("a based template has a reference"),
                target_declaration: base_template.declaration,
                target: base_template.occurrence.clone(),
            },
            |base| base.__post_init__(ast),
        )?),
    };
    let base_occurrence = base_template.map(|base| &base.occurrence);
    let partition_provenance = _template_component_provenance(
        !local_partition.is_empty(),
        local_partition.is_empty()
            && base_template.is_some_and(|base| !base.partition_by.is_empty()),
        occurrence,
        base_occurrence,
        NamedWindowComponentKind::Partition,
    )?;
    let ordering_provenance = _template_component_provenance(
        !local_ordering.is_empty(),
        local_ordering.is_empty() && base_template.is_some_and(|base| !base.order_by.is_empty()),
        occurrence,
        base_occurrence,
        NamedWindowComponentKind::Order,
    )?;
    let frame_provenance = _template_component_provenance(
        local_frame.is_some(),
        local_frame.is_none() && base_template.is_some_and(|base| base.frame.is_some()),
        occurrence,
        base_occurrence,
        NamedWindowComponentKind::Frame,
    )?;
    checked(
        ResolvedNamedWindowTemplate {
            declaration,
            occurrence: occurrence.clone(),
            base,
            base_template: base_template.cloned(),
            partition_by: if local_partition.is_empty() {
                base_template.map_or_else(Vec::new, |base| base.partition_by.clone())
            } else {
                local_partition
            },
            order_by: if local_ordering.is_empty() {
                base_template.map_or_else(Vec::new, |base| base.order_by.clone())
            } else {
                local_ordering
            },
            frame: local_frame.or_else(|| base_template.and_then(|base| base.frame)),
            partition_provenance,
            ordering_provenance,
            frame_provenance,
        },
        |template| template.__post_init__(ast),
    )
}

/// py: `semantic/window_semantics.py:1698`
pub fn _local_components(
    ast: &Ast,
    specification: Option<Id<WindowSpec>>,
) -> (
    Vec<Expr>,
    Vec<Id<OrderItem>>,
    Option<Id<AuthoredWindowFrame>>,
) {
    let Some(specification) = specification else {
        return (Vec::new(), Vec::new(), None);
    };
    let specification = ast.get(specification);
    (
        specification.partition_by.clone(),
        specification.order_by.clone(),
        (ast.get(specification.frame).kind != AuthoredWindowFrameKind::Omitted)
            .then_some(specification.frame),
    )
}

/// py: `semantic/window_semantics.py:1718`
pub fn _local_component_kinds(
    ast: &Ast,
    specification: Option<Id<WindowSpec>>,
) -> BTreeSet<NamedWindowComponentKind> {
    let (partition_by, order_by, frame) = _local_components(ast, specification);
    _component_kinds(&partition_by, &order_by, frame)
}

/// py: `semantic/window_semantics.py:1724`
pub fn _component_kinds(
    partition_by: &[Expr],
    order_by: &[Id<OrderItem>],
    frame: Option<Id<AuthoredWindowFrame>>,
) -> BTreeSet<NamedWindowComponentKind> {
    [
        (
            NamedWindowComponentKind::Partition,
            !partition_by.is_empty(),
        ),
        (NamedWindowComponentKind::Order, !order_by.is_empty()),
        (NamedWindowComponentKind::Frame, frame.is_some()),
    ]
    .into_iter()
    .filter_map(|(component, present)| present.then_some(component))
    .collect()
}

/// py: `semantic/window_semantics.py:1740`
pub fn _template_component_provenance(
    local: bool,
    inherited: bool,
    occurrence: &Arc<NamedWindowOccurrence>,
    base_occurrence: Option<&Arc<NamedWindowOccurrence>>,
    component: NamedWindowComponentKind,
) -> Result<Option<Arc<NamedWindowComponentProvenance>>, PyError> {
    if local {
        return provenance(
            component,
            WindowComponentOrigin::LocallyAuthored,
            Some(Owner::NamedWindowOccurrence(occurrence.clone())),
        )
        .map(Some);
    }
    if inherited {
        let base_occurrence = base_occurrence.expect("an inherited component has a base");
        return provenance(
            component,
            WindowComponentOrigin::Inherited,
            Some(Owner::NamedWindowOccurrence(base_occurrence.clone())),
        )
        .map(Some);
    }
    Ok(None)
}

/// py: `semantic/window_semantics.py:1763`
pub fn _use_component_provenance(
    local: bool,
    inherited: bool,
    occurrence: &Arc<WindowUseOccurrence>,
    base_occurrence: &Arc<NamedWindowOccurrence>,
    component: NamedWindowComponentKind,
) -> Result<Option<Arc<NamedWindowComponentProvenance>>, PyError> {
    if local {
        return provenance(
            component,
            WindowComponentOrigin::LocallyAuthored,
            Some(Owner::WindowUseOccurrence(occurrence.clone())),
        )
        .map(Some);
    }
    if inherited {
        return provenance(
            component,
            WindowComponentOrigin::Inherited,
            Some(Owner::NamedWindowOccurrence(base_occurrence.clone())),
        )
        .map(Some);
    }
    Ok(None)
}

/// py: `semantic/window_semantics.py:1785`
pub fn _require_exact_template_components(
    ast: &Ast,
    template: &Arc<ResolvedNamedWindowTemplate>,
    base_template: Option<&Arc<ResolvedNamedWindowTemplate>>,
) -> Result<(), PyError> {
    let (local_partition, local_ordering, local_frame) =
        _local_components(ast, ast.get(template.declaration).spec);
    let expected_partition = if local_partition.is_empty() {
        base_template.map_or_else(Vec::new, |base| base.partition_by.clone())
    } else {
        local_partition
    };
    let expected_ordering = if local_ordering.is_empty() {
        base_template.map_or_else(Vec::new, |base| base.order_by.clone())
    } else {
        local_ordering
    };
    let expected_frame = local_frame.or_else(|| base_template.and_then(|base| base.frame));
    if template.partition_by != expected_partition
        || template.order_by != expected_ordering
        || template.frame != expected_frame
    {
        return Err(value_error(
            "named-window template components must be exact",
        ));
    }
    if let Some(base_template) = base_template
        && !template
            .base
            .as_ref()
            .is_some_and(|base| base.target == base_template.occurrence)
    {
        return Err(value_error(
            "named-window template must retain its exact direct base",
        ));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:1826`
pub fn _require_template_component_provenance(
    local: bool,
    inherited: bool,
    component: NamedWindowComponentKind,
    provenance: Option<&Arc<NamedWindowComponentProvenance>>,
    occurrence: &Arc<NamedWindowOccurrence>,
    base: Option<&Arc<NamedWindowBaseResolution>>,
    label: &str,
) -> Result<(), PyError> {
    if local && inherited {
        return Err(value_error(format!(
            "template {label} cannot be local and inherited"
        )));
    }
    if !local && !inherited {
        if provenance.is_some() {
            return Err(value_error(format!(
                "absent template {label} forbids provenance"
            )));
        }
        return Ok(());
    }
    let Some(provenance) = provenance else {
        return Err(type_error(format!(
            "present template {label} requires exact provenance"
        )));
    };
    _require_provenance_component(provenance, component, &format!("template {label}"))?;
    if local {
        if provenance.origin != WindowComponentOrigin::LocallyAuthored
            || provenance.source != Some(Owner::NamedWindowOccurrence(occurrence.clone()))
        {
            return Err(value_error(format!(
                "local template {label} must name its occurrence"
            )));
        }
    } else if !inherited
        || provenance.origin != WindowComponentOrigin::Inherited
        || !base.is_some_and(|base| {
            provenance.source == Some(Owner::NamedWindowOccurrence(base.target.clone()))
        })
    {
        return Err(value_error(format!(
            "inherited template {label} must name its direct base"
        )));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:1859`
pub fn _require_use_component_provenance(
    local: bool,
    inherited: bool,
    component: NamedWindowComponentKind,
    provenance: Option<&Arc<NamedWindowComponentProvenance>>,
    occurrence: &Arc<WindowUseOccurrence>,
    base: &Arc<NamedWindowBaseResolution>,
    label: &str,
) -> Result<(), PyError> {
    if local && inherited {
        return Err(value_error(format!(
            "use {label} cannot be local and inherited"
        )));
    }
    if !local && !inherited {
        if provenance.is_some() {
            return Err(value_error(format!(
                "absent use {label} forbids provenance"
            )));
        }
        return Ok(());
    }
    let Some(provenance) = provenance else {
        return Err(type_error(format!(
            "present use {label} requires exact provenance"
        )));
    };
    _require_provenance_component(provenance, component, &format!("use {label}"))?;
    if local {
        if provenance.origin != WindowComponentOrigin::LocallyAuthored
            || provenance.source != Some(Owner::WindowUseOccurrence(occurrence.clone()))
        {
            return Err(value_error(format!(
                "local use {label} must name its occurrence"
            )));
        }
    } else if !inherited
        || provenance.origin != WindowComponentOrigin::Inherited
        || provenance.source != Some(Owner::NamedWindowOccurrence(base.target.clone()))
    {
        return Err(value_error(format!(
            "inherited use {label} must name its direct base"
        )));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:1891`
pub fn _require_provenance_component(
    provenance: &NamedWindowComponentProvenance,
    component: NamedWindowComponentKind,
    label: &str,
) -> Result<(), PyError> {
    if provenance.component != component {
        return Err(value_error(format!(
            "{label} provenance must name its component; component kind must match its slot"
        )));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:1903`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowNullTreatment {
    /// `RESPECT_NULLS`
    RespectNulls,
    /// `IGNORE_NULLS`
    IgnoreNulls,
}
impl WindowNullTreatment {
    pub const ALL: &'static [Self] = &[Self::RespectNulls, Self::IgnoreNulls];
    pub fn value(self) -> &'static str {
        match self {
            Self::RespectNulls => "respect_nulls",
            Self::IgnoreNulls => "ignore_nulls",
        }
    }
}
impl PartialOrd for WindowNullTreatment {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowNullTreatment {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:1910`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowNthDirection {
    /// `FROM_FIRST`
    FromFirst,
    /// `FROM_LAST`
    FromLast,
}
impl WindowNthDirection {
    pub const ALL: &'static [Self] = &[Self::FromFirst, Self::FromLast];
    pub fn value(self) -> &'static str {
        match self {
            Self::FromFirst => "from_first",
            Self::FromLast => "from_last",
        }
    }
}
impl PartialOrd for WindowNthDirection {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowNthDirection {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:1936`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedWindowFunctionModifiers {
    pub identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub authored_null_treatment:
        Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AuthoredWindowNullTreatment>>,
    pub null_treatment: Option<crate::semantic::window_semantics::WindowNullTreatment>,
    pub authored_nth_direction:
        Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AuthoredWindowNthDirection>>,
    pub nth_direction: Option<crate::semantic::window_semantics::WindowNthDirection>,
}
impl ResolvedWindowFunctionModifiers {
    /// py: line 1945
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if !self.identity.namespace.is_empty()
            || self.identity.role != WindowFunctionRole::WindowFunction
            || !WINDOW_FUNCTION_NAMES.contains(&self.identity.name.as_str())
        {
            return Err(value_error(
                "window modifier identity must be one exact builtin",
            ));
        }
        let name = self.identity.name.as_str();
        if matches!(
            name,
            "lag" | "lead" | "first_value" | "last_value" | "nth_value"
        ) {
            let expected = if self
                .authored_null_treatment
                .is_none_or(|authored| ast.get(authored).kind == WindowNullTreatmentKind::Respect)
            {
                WindowNullTreatment::RespectNulls
            } else {
                WindowNullTreatment::IgnoreNulls
            };
            if self.null_treatment != Some(expected) {
                return Err(value_error(
                    "effective NULL treatment must match authorship",
                ));
            }
        } else if self.authored_null_treatment.is_some() || self.null_treatment.is_some() {
            return Err(value_error("function identity forbids NULL treatment"));
        }
        if name == "nth_value" {
            let expected = if self
                .authored_nth_direction
                .is_none_or(|authored| ast.get(authored).kind == WindowNthDirectionKind::First)
            {
                WindowNthDirection::FromFirst
            } else {
                WindowNthDirection::FromLast
            };
            if self.nth_direction != Some(expected) {
                return Err(value_error("effective nth direction must match authorship"));
            }
        } else if self.authored_nth_direction.is_some() || self.nth_direction.is_some() {
            return Err(value_error("function identity forbids nth direction"));
        }
        Ok(())
    }
    /// py: line 2010
    pub fn null_treatment_is_explicit(&self) -> bool {
        self.authored_null_treatment.is_some()
    }
    /// py: line 2014
    pub fn nth_direction_is_explicit(&self) -> bool {
        self.authored_nth_direction.is_some()
    }
}

/// py: `semantic/window_semantics.py:2018`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFrameEmptinessClassification {
    /// `STRUCTURALLY_INVALID`
    StructurallyInvalid,
    /// `GUARANTEED_NONEMPTY`
    GuaranteedNonempty,
    /// `POSSIBLY_EMPTY`
    PossiblyEmpty,
    /// `ALWAYS_EMPTY`
    AlwaysEmpty,
}
impl WindowFrameEmptinessClassification {
    pub const ALL: &'static [Self] = &[
        Self::StructurallyInvalid,
        Self::GuaranteedNonempty,
        Self::PossiblyEmpty,
        Self::AlwaysEmpty,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::StructurallyInvalid => "structurally_invalid",
            Self::GuaranteedNonempty => "guaranteed_nonempty",
            Self::PossiblyEmpty => "possibly_empty",
            Self::AlwaysEmpty => "always_empty",
        }
    }
}
impl PartialOrd for WindowFrameEmptinessClassification {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFrameEmptinessClassification {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2027`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFrameStructuralFailureKind {
    /// `START_UNBOUNDED_FOLLOWING`
    StartUnboundedFollowing,
    /// `END_UNBOUNDED_PRECEDING`
    EndUnboundedPreceding,
    /// `REVERSED_BOUND_CATEGORIES`
    ReversedBoundCategories,
}
impl WindowFrameStructuralFailureKind {
    pub const ALL: &'static [Self] = &[
        Self::StartUnboundedFollowing,
        Self::EndUnboundedPreceding,
        Self::ReversedBoundCategories,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::StartUnboundedFollowing => "start_unbounded_following",
            Self::EndUnboundedPreceding => "end_unbounded_preceding",
            Self::ReversedBoundCategories => "reversed_bound_categories",
        }
    }
}
impl PartialOrd for WindowFrameStructuralFailureKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFrameStructuralFailureKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2035`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFunctionFramePolicyKind {
    /// `FRAME_SENSITIVE`
    FrameSensitive,
    /// `FRAME_INSENSITIVE_EXPLICIT_FORBIDDEN`
    FrameInsensitiveExplicitForbidden,
}
impl WindowFunctionFramePolicyKind {
    pub const ALL: &'static [Self] = &[
        Self::FrameSensitive,
        Self::FrameInsensitiveExplicitForbidden,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::FrameSensitive => "frame_sensitive",
            Self::FrameInsensitiveExplicitForbidden => "frame_insensitive_explicit_forbidden",
        }
    }
}
impl PartialOrd for WindowFunctionFramePolicyKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFunctionFramePolicyKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2043`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowFunctionFramePolicy {
    pub identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub kind: crate::semantic::window_semantics::WindowFunctionFramePolicyKind,
}
impl WindowFunctionFramePolicy {
    /// py: line 2049
    /// The checks are all type checks, which Rust's types make.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        Ok(())
    }
    /// py: line 2056
    pub fn required_frame_applicability(&self) -> WindowFrameApplicability {
        match self.kind {
            WindowFunctionFramePolicyKind::FrameSensitive => WindowFrameApplicability::Applicable,
            WindowFunctionFramePolicyKind::FrameInsensitiveExplicitForbidden => {
                WindowFrameApplicability::NotApplicable
            }
        }
    }
}

/// py: `semantic/window_semantics.py:2065`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ValidatedFrame {
    pub resolved: std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFrame>,
    pub classification: crate::semantic::window_semantics::WindowFrameEmptinessClassification,
}
impl ValidatedFrame {
    /// py: line 2071
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.resolved.applicability != WindowFrameApplicability::Applicable {
            return Err(value_error(
                "validated frames require applicable frame semantics",
            ));
        }
        if self.classification == WindowFrameEmptinessClassification::StructurallyInvalid {
            return Err(value_error("validated frames forbid structural invalidity"));
        }
        if !_structural_frame_failures(ast, &self.resolved).is_empty() {
            return Err(value_error(
                "structurally invalid frames cannot be validated",
            ));
        }
        if self.classification != _classify_valid_frame(ast, &self.resolved) {
            return Err(value_error(
                "validated frame classification must be strongest known",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2089`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ValidatedFrameNotApplicable {
    pub resolved: std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFrame>,
}
impl ValidatedFrameNotApplicable {
    /// py: line 2094
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.resolved.applicability != WindowFrameApplicability::NotApplicable {
            return Err(value_error(
                "validated frame absence requires NOT_APPLICABLE",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2102`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StructurallyInvalidFrame {
    pub resolved: std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFrame>,
    pub failures: Vec<crate::semantic::window_semantics::WindowFrameStructuralFailureKind>,
    pub classification: crate::semantic::window_semantics::WindowFrameEmptinessClassification,
}
impl StructurallyInvalidFrame {
    /// py: line 2112
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let expected = _structural_frame_failures(ast, &self.resolved);
        if expected.is_empty() || self.failures != expected {
            return Err(value_error(
                "structural frame failures must be complete and ordered",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2124`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowValidationIssueKind {
    /// `STRUCTURALLY_INVALID_FRAME`
    StructurallyInvalidFrame,
    /// `MISSING_FUNCTION_FRAME_POLICY`
    MissingFunctionFramePolicy,
    /// `FUNCTION_FRAME_POLICY_IDENTITY_MISMATCH`
    FunctionFramePolicyIdentityMismatch,
    /// `FRAME_APPLICABILITY_MISMATCH`
    FrameApplicabilityMismatch,
    /// `EXPLICIT_FRAME_FORBIDDEN`
    ExplicitFrameForbidden,
    /// `GROUPS_FRAME_REQUIRES_ORDER`
    GroupsFrameRequiresOrder,
    /// `NESTED_WINDOW_EXPRESSION`
    NestedWindowExpression,
}
impl WindowValidationIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::StructurallyInvalidFrame,
        Self::MissingFunctionFramePolicy,
        Self::FunctionFramePolicyIdentityMismatch,
        Self::FrameApplicabilityMismatch,
        Self::ExplicitFrameForbidden,
        Self::GroupsFrameRequiresOrder,
        Self::NestedWindowExpression,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::StructurallyInvalidFrame => "structurally_invalid_frame",
            Self::MissingFunctionFramePolicy => "missing_function_frame_policy",
            Self::FunctionFramePolicyIdentityMismatch => "function_frame_policy_identity_mismatch",
            Self::FrameApplicabilityMismatch => "frame_applicability_mismatch",
            Self::ExplicitFrameForbidden => "explicit_frame_forbidden",
            Self::GroupsFrameRequiresOrder => "groups_frame_requires_order",
            Self::NestedWindowExpression => "nested_window_expression",
        }
    }
}
impl PartialOrd for WindowValidationIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowValidationIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2137`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowValidationIssue {
    pub kind: crate::semantic::window_semantics::WindowValidationIssueKind,
    pub structural_failure:
        Option<std::sync::Arc<crate::semantic::window_semantics::StructurallyInvalidFrame>>,
    pub nested_expressions: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>>,
}
impl WindowValidationIssue {
    /// py: line 2144
    pub fn __post_init__(&self) -> Result<(), PyError> {
        match self.kind {
            WindowValidationIssueKind::StructurallyInvalidFrame => {
                if self.structural_failure.is_none() || !self.nested_expressions.is_empty() {
                    return Err(value_error(
                        "structural issues require only structural evidence",
                    ));
                }
            }
            WindowValidationIssueKind::NestedWindowExpression => {
                if self.structural_failure.is_some() || self.nested_expressions.is_empty() {
                    return Err(value_error(
                        "nested issues require only nonempty nested evidence",
                    ));
                }
            }
            _ => {
                if self.structural_failure.is_some() || !self.nested_expressions.is_empty() {
                    return Err(value_error(
                        "policy issues forbid structural or nested evidence",
                    ));
                }
            }
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2170`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ValidatedWindowSpecification {
    pub resolved: std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowSpecification>,
    pub function_identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub function_policy:
        std::sync::Arc<crate::semantic::window_semantics::WindowFunctionFramePolicy>,
    pub argument_expressions: Vec<pietto_ast::ast_nodes::Expr>,
    pub frame: crate::py::ValidatedFrameOrValidatedFrameNotApplicable,
}
impl ValidatedWindowSpecification {
    /// py: line 2179
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let frame = match &self.frame {
            ValidatedFrameEvidence::ValidatedFrame(frame) => &frame.resolved,
            ValidatedFrameEvidence::ValidatedFrameNotApplicable(frame) => &frame.resolved,
        };
        if !Arc::ptr_eq(frame, &self.resolved.frame) {
            return Err(value_error(
                "validated frame must retain the exact resolved frame",
            ));
        }
        if !_window_validation_issues(
            ast,
            &self.resolved,
            &self.function_identity,
            Some(&self.function_policy),
            &self.argument_expressions,
        )?
        .is_empty()
        {
            return Err(value_error("invalid resolved windows cannot be validated"));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2200`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowSpecificationValidationFailure {
    pub resolved: std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowSpecification>,
    pub function_identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub function_policy:
        Option<std::sync::Arc<crate::semantic::window_semantics::WindowFunctionFramePolicy>>,
    pub argument_expressions: Vec<pietto_ast::ast_nodes::Expr>,
    pub issues: Vec<std::sync::Arc<crate::semantic::window_semantics::WindowValidationIssue>>,
}
impl WindowSpecificationValidationFailure {
    /// py: line 2209
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let expected = _window_validation_issues(
            ast,
            &self.resolved,
            &self.function_identity,
            self.function_policy.as_ref(),
            &self.argument_expressions,
        )?;
        if expected.is_empty() || self.issues != expected {
            return Err(value_error(
                "window validation issues must be complete and ordered",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2230`
pub const _WINDOW_FRAME_BOUND_CATEGORY_ORDER: &[WindowFrameBoundKind] = &[
    WindowFrameBoundKind::UnboundedPreceding,
    WindowFrameBoundKind::OffsetPreceding,
    WindowFrameBoundKind::CurrentRow,
    WindowFrameBoundKind::OffsetFollowing,
    WindowFrameBoundKind::UnboundedFollowing,
];

/// `_WINDOW_FRAME_BOUND_CATEGORY_ORDER.index(kind)`.
fn bound_rank(kind: WindowFrameBoundKind) -> usize {
    _WINDOW_FRAME_BOUND_CATEGORY_ORDER
        .iter()
        .position(|item| *item == kind)
        .expect("every bound kind has a category")
}

/// py: `semantic/window_semantics.py:2239`
pub fn _structural_frame_failures(
    ast: &Ast,
    frame: &ResolvedWindowFrame,
) -> Vec<WindowFrameStructuralFailureKind> {
    if frame.applicability == WindowFrameApplicability::NotApplicable {
        return Vec::new();
    }
    let start = ast
        .get(frame.start.expect("an applicable frame has a start"))
        .kind;
    let end = ast
        .get(frame.end.expect("an applicable frame has an end"))
        .kind;
    let mut failures = Vec::new();
    if start == WindowFrameBoundKind::UnboundedFollowing {
        failures.push(WindowFrameStructuralFailureKind::StartUnboundedFollowing);
    }
    if end == WindowFrameBoundKind::UnboundedPreceding {
        failures.push(WindowFrameStructuralFailureKind::EndUnboundedPreceding);
    }
    if bound_rank(start) > bound_rank(end) {
        failures.push(WindowFrameStructuralFailureKind::ReversedBoundCategories);
    }
    failures
}

/// py: `semantic/window_semantics.py:2258`
pub fn _classify_valid_frame(
    ast: &Ast,
    frame: &ResolvedWindowFrame,
) -> WindowFrameEmptinessClassification {
    let unit = frame.unit.expect("a valid frame has a unit");
    let start = ast
        .get(frame.start.expect("a valid frame has a start"))
        .kind;
    let end = ast.get(frame.end.expect("a valid frame has an end")).kind;
    let exclusion = frame.exclusion.expect("a valid frame has an exclusion");
    if start == WindowFrameBoundKind::CurrentRow
        && end == WindowFrameBoundKind::CurrentRow
        && (exclusion == WindowFrameExclusion::Group
            || (unit == WindowFrameUnit::Rows && exclusion == WindowFrameExclusion::CurrentRow))
    {
        return WindowFrameEmptinessClassification::AlwaysEmpty;
    }
    let current_rank = bound_rank(WindowFrameBoundKind::CurrentRow);
    let retains_current = bound_rank(start) <= current_rank
        && current_rank <= bound_rank(end)
        && matches!(
            exclusion,
            WindowFrameExclusion::NoOthers | WindowFrameExclusion::Ties
        );
    if retains_current {
        WindowFrameEmptinessClassification::GuaranteedNonempty
    } else {
        WindowFrameEmptinessClassification::PossiblyEmpty
    }
}

/// py: `semantic/window_semantics.py:2294`
/// The checks are all type checks, which Rust's types make.
pub fn _require_window_validation_inputs() {}

/// py: `semantic/window_semantics.py:2315`
pub fn _nested_window_expressions(
    ast: &Ast,
    resolved: &ResolvedWindowSpecification,
    argument_expressions: &[Expr],
) -> Vec<Id<WindowExpr>> {
    let mut roots: Vec<Expr> = argument_expressions.to_vec();
    roots.extend(resolved.partition_by.iter().copied());
    roots.extend(
        resolved
            .order_by
            .iter()
            .map(|item| ast.get(*item).expression),
    );
    for bound in [resolved.frame.start, resolved.frame.end]
        .into_iter()
        .flatten()
    {
        if let Some(offset) = ast.get(bound).offset {
            roots.push(offset);
        }
    }
    roots
        .into_iter()
        .flat_map(|root| _window_expressions_in_source_order(ast, root))
        .collect()
}

/// py: `semantic/window_semantics.py:2332`
pub fn _window_expressions_in_source_order(ast: &Ast, expression: Expr) -> Vec<Id<WindowExpr>> {
    if let Expr::WindowExpr(window) = expression {
        return vec![window];
    }
    child_expressions(ast, expression)
        .into_iter()
        .flat_map(|child| _window_expressions_in_source_order(ast, child))
        .collect()
}

/// py: `semantic/window_semantics.py:2344`
pub fn _window_validation_issues(
    ast: &Ast,
    resolved: &ResolvedWindowSpecification,
    function_identity: &Arc<WindowFunctionIdentity>,
    function_policy: Option<&Arc<WindowFunctionFramePolicy>>,
    argument_expressions: &[Expr],
) -> Result<Vec<Arc<WindowValidationIssue>>, PyError> {
    let plain = |kind| {
        checked(
            WindowValidationIssue {
                kind,
                structural_failure: None,
                nested_expressions: Vec::new(),
            },
            WindowValidationIssue::__post_init__,
        )
    };
    let mut issues = Vec::new();
    let structural_failures = _structural_frame_failures(ast, &resolved.frame);
    if !structural_failures.is_empty() {
        let structural_failure = checked(
            StructurallyInvalidFrame {
                resolved: resolved.frame.clone(),
                failures: structural_failures,
                classification: WindowFrameEmptinessClassification::StructurallyInvalid,
            },
            |frame| frame.__post_init__(ast),
        )?;
        issues.push(checked(
            WindowValidationIssue {
                kind: WindowValidationIssueKind::StructurallyInvalidFrame,
                structural_failure: Some(structural_failure),
                nested_expressions: Vec::new(),
            },
            WindowValidationIssue::__post_init__,
        )?);
    }
    match function_policy {
        None => issues.push(plain(
            WindowValidationIssueKind::MissingFunctionFramePolicy,
        )?),
        Some(policy) if policy.identity != *function_identity => {
            issues.push(plain(
                WindowValidationIssueKind::FunctionFramePolicyIdentityMismatch,
            )?);
        }
        Some(policy) => {
            if resolved.frame.applicability != policy.required_frame_applicability() {
                issues.push(plain(
                    WindowValidationIssueKind::FrameApplicabilityMismatch,
                )?);
            }
            if policy.kind == WindowFunctionFramePolicyKind::FrameInsensitiveExplicitForbidden
                && ast.get(resolved.frame.authored).kind != AuthoredWindowFrameKind::Omitted
            {
                issues.push(plain(WindowValidationIssueKind::ExplicitFrameForbidden)?);
            }
        }
    }
    if matches!(
        function_identity.name.as_str(),
        "sum" | "count" | "avg" | "min" | "max"
    ) && resolved.frame.unit == Some(WindowFrameUnit::Groups)
        && resolved.order_by.is_empty()
    {
        issues.push(plain(WindowValidationIssueKind::GroupsFrameRequiresOrder)?);
    }
    let nested_expressions = _nested_window_expressions(ast, resolved, argument_expressions);
    if !nested_expressions.is_empty() {
        issues.push(checked(
            WindowValidationIssue {
                kind: WindowValidationIssueKind::NestedWindowExpression,
                structural_failure: None,
                nested_expressions,
            },
            WindowValidationIssue::__post_init__,
        )?);
    }
    Ok(issues)
}

/// py: `semantic/window_semantics.py:2425`
pub fn validate_resolved_window_specification(
    ast: &Ast,
    resolved: &Arc<ResolvedWindowSpecification>,
    function_identity: &Arc<WindowFunctionIdentity>,
    function_policy: Option<&Arc<WindowFunctionFramePolicy>>,
    argument_expressions: &[Expr],
) -> Result<ValidationOutcome, PyError> {
    let issues = _window_validation_issues(
        ast,
        resolved,
        function_identity,
        function_policy,
        argument_expressions,
    )?;
    if !issues.is_empty() {
        return Ok(ValidationOutcome::WindowSpecificationValidationFailure(
            checked(
                WindowSpecificationValidationFailure {
                    resolved: resolved.clone(),
                    function_identity: function_identity.clone(),
                    function_policy: function_policy.cloned(),
                    argument_expressions: argument_expressions.to_vec(),
                    issues,
                },
                |failure| failure.__post_init__(ast),
            )?,
        ));
    }
    let function_policy = function_policy.expect("a valid window has a policy");
    let frame = if resolved.frame.applicability == WindowFrameApplicability::NotApplicable {
        ValidatedFrameEvidence::ValidatedFrameNotApplicable(checked(
            ValidatedFrameNotApplicable {
                resolved: resolved.frame.clone(),
            },
            ValidatedFrameNotApplicable::__post_init__,
        )?)
    } else {
        ValidatedFrameEvidence::ValidatedFrame(checked(
            ValidatedFrame {
                resolved: resolved.frame.clone(),
                classification: _classify_valid_frame(ast, &resolved.frame),
            },
            |frame| frame.__post_init__(ast),
        )?)
    };
    Ok(ValidationOutcome::ValidatedWindowSpecification(checked(
        ValidatedWindowSpecification {
            resolved: resolved.clone(),
            function_identity: function_identity.clone(),
            function_policy: function_policy.clone(),
            argument_expressions: argument_expressions.to_vec(),
            frame,
        },
        |validated| validated.__post_init__(ast),
    )?))
}

/// py: `semantic/window_semantics.py:2474`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowsFramePositionInterval {
    pub partition_size: i64,
    pub start: i64,
    pub stop: i64,
}
impl RowsFramePositionInterval {
    /// py: line 2481
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.partition_size <= 0 {
            return Err(value_error("ROWS partition size must be positive"));
        }
        if !(0..=self.partition_size).contains(&self.start) {
            return Err(value_error(
                "ROWS interval start must be a partition boundary",
            ));
        }
        if !(0..=self.partition_size).contains(&self.stop) {
            return Err(value_error(
                "ROWS interval stop must be a partition boundary",
            ));
        }
        Ok(())
    }
    /// py: line 2494
    pub fn positions(&self) -> PyRange {
        self.start..self.stop
    }
    /// py: line 2500
    pub fn empty(&self) -> bool {
        self.start >= self.stop
    }
}

/// py: `semantic/window_semantics.py:2506`
pub fn rows_frame_position_interval(
    ast: &Ast,
    frame: &Arc<ValidatedFrame>,
    partition_size: i64,
    current_position: i64,
) -> Result<Arc<RowsFramePositionInterval>, PyError> {
    if partition_size <= 0 {
        return Err(value_error("ROWS partition size must be positive"));
    }
    if !(0..partition_size).contains(&current_position) {
        return Err(value_error(
            "ROWS current position must belong to the partition",
        ));
    }
    let resolved = &frame.resolved;
    if resolved.unit != Some(WindowFrameUnit::Rows) {
        return Err(value_error(
            "ROWS interval evaluation requires ROWS frame semantics",
        ));
    }
    let start = resolved.start.expect("a validated frame has a start");
    let end = resolved.end.expect("a validated frame has an end");
    let raw_start = _rows_frame_bound_position(ast, start, partition_size, current_position)?;
    let raw_end = _rows_frame_bound_position(ast, end, partition_size, current_position)?;
    checked(
        RowsFramePositionInterval {
            partition_size,
            start: raw_start.max(0).min(partition_size),
            stop: raw_end.saturating_add(1).max(0).min(partition_size),
        },
        RowsFramePositionInterval::__post_init__,
    )
}

/// py: `semantic/window_semantics.py:2547`
pub fn _rows_frame_bound_position(
    ast: &Ast,
    bound: Id<WindowFrameBound>,
    partition_size: i64,
    current_position: i64,
) -> Result<i64, PyError> {
    let bound = ast.get(bound);
    match bound.kind {
        WindowFrameBoundKind::UnboundedPreceding => return Ok(0),
        WindowFrameBoundKind::CurrentRow => return Ok(current_position),
        WindowFrameBoundKind::UnboundedFollowing => return Ok(partition_size - 1),
        WindowFrameBoundKind::OffsetPreceding | WindowFrameBoundKind::OffsetFollowing => {}
    }
    let Some(offset) = literal_offset(ast, bound.offset) else {
        return Err(value_error(
            "ROWS offsets require nonnegative integer literal evidence",
        ));
    };
    Ok(if bound.kind == WindowFrameBoundKind::OffsetPreceding {
        current_position.saturating_sub(offset)
    } else {
        current_position.saturating_add(offset)
    })
}

/// py: `semantic/window_semantics.py:2574`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RangeOrderDirection {
    /// `ASC`
    Asc,
    /// `DESC`
    Desc,
}
impl RangeOrderDirection {
    pub const ALL: &'static [Self] = &[Self::Asc, Self::Desc];
    pub fn value(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}
impl PartialOrd for RangeOrderDirection {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RangeOrderDirection {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2581`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RangeOffsetOrientation {
    /// `LOWER_ORDERING_VALUES`
    LowerOrderingValues,
    /// `HIGHER_ORDERING_VALUES`
    HigherOrderingValues,
}
impl RangeOffsetOrientation {
    pub const ALL: &'static [Self] = &[Self::LowerOrderingValues, Self::HigherOrderingValues];
    pub fn value(self) -> &'static str {
        match self {
            Self::LowerOrderingValues => "lower_ordering_values",
            Self::HigherOrderingValues => "higher_ordering_values",
        }
    }
}
impl PartialOrd for RangeOffsetOrientation {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RangeOffsetOrientation {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2588`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RangeFrameBoundRole {
    /// `START`
    Start,
    /// `END`
    End,
}
impl RangeFrameBoundRole {
    pub const ALL: &'static [Self] = &[Self::Start, Self::End];
    pub fn value(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
        }
    }
}
impl PartialOrd for RangeFrameBoundRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RangeFrameBoundRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2595`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RangePeerBoundaryKind {
    /// `FIRST_PEER`
    FirstPeer,
    /// `LAST_PEER`
    LastPeer,
}
impl RangePeerBoundaryKind {
    pub const ALL: &'static [Self] = &[Self::FirstPeer, Self::LastPeer];
    pub fn value(self) -> &'static str {
        match self {
            Self::FirstPeer => "first_peer",
            Self::LastPeer => "last_peer",
        }
    }
}
impl PartialOrd for RangePeerBoundaryKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RangePeerBoundaryKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2603`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RangeOffsetArithmeticRequirement {
    pub role: crate::semantic::window_semantics::RangeFrameBoundRole,
    pub bound: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowFrameBound>,
    pub ordering: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>,
    pub direction: crate::semantic::window_semantics::RangeOrderDirection,
    pub orientation: crate::semantic::window_semantics::RangeOffsetOrientation,
}
impl RangeOffsetArithmeticRequirement {
    /// py: line 2612
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let kind = ast.get(self.bound).kind;
        if !matches!(
            kind,
            WindowFrameBoundKind::OffsetPreceding | WindowFrameBoundKind::OffsetFollowing
        ) {
            return Err(value_error(
                "RANGE arithmetic requirements need an offset bound",
            ));
        }
        if self.direction != _range_order_direction(ast, self.ordering)? {
            return Err(value_error(
                "RANGE offset direction must match resolved ordering",
            ));
        }
        if self.orientation != _range_offset_orientation(kind, self.direction)? {
            return Err(value_error(
                "RANGE offset orientation must match bound and direction",
            ));
        }
        Ok(())
    }
    /// py: line 2637
    pub fn offset_expression(&self, ast: &Ast) -> Expr {
        ast.get(self.bound)
            .offset
            .expect("an offset bound has an offset")
    }
    /// py: line 2644
    pub fn ordering_expression(&self, ast: &Ast) -> Expr {
        ast.get(self.ordering).expression
    }
}

/// py: `semantic/window_semantics.py:2651`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RangeFrameLogicalView {
    pub specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub offset_requirements:
        Vec<std::sync::Arc<crate::semantic::window_semantics::RangeOffsetArithmeticRequirement>>,
}
impl RangeFrameLogicalView {
    /// py: line 2657
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        _require_range_specification(&self.specification)?;
        if self.offset_requirements != _range_offset_requirements(ast, &self.specification)? {
            return Err(value_error(
                "RANGE offset requirements must be complete and ordered",
            ));
        }
        Ok(())
    }
    /// py: line 2669
    pub fn frame(&self) -> Arc<ValidatedFrame> {
        require_validated_frame(&self.specification)
    }
    /// py: line 2677
    pub fn order_by(&self) -> Vec<Id<OrderItem>> {
        self.specification.resolved.order_by.clone()
    }
    /// py: line 2683
    pub fn start_peer_boundary(&self, ast: &Ast) -> Option<RangePeerBoundaryKind> {
        let start = self
            .frame()
            .resolved
            .start
            .expect("a validated frame has a start");
        (ast.get(start).kind == WindowFrameBoundKind::CurrentRow)
            .then_some(RangePeerBoundaryKind::FirstPeer)
    }
    /// py: line 2692
    pub fn end_peer_boundary(&self, ast: &Ast) -> Option<RangePeerBoundaryKind> {
        let end = self
            .frame()
            .resolved
            .end
            .expect("a validated frame has an end");
        (ast.get(end).kind == WindowFrameBoundKind::CurrentRow)
            .then_some(RangePeerBoundaryKind::LastPeer)
    }
    /// py: line 2701
    pub fn requires_phase64_arithmetic(&self) -> bool {
        !self.offset_requirements.is_empty()
    }
    /// py: line 2707
    pub fn requires_whole_partition_peer_evidence(&self) -> bool {
        self.specification.resolved.order_by.is_empty()
    }
}

/// py: `semantic/window_semantics.py:2714`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RangeOffsetOrderingFailure {
    pub specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub order_key_count: i64,
}
impl RangeOffsetOrderingFailure {
    /// py: line 2720
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        _require_range_specification(&self.specification)?;
        let actual = self.specification.resolved.order_by.len();
        if usize::try_from(self.order_key_count) != Ok(actual) {
            return Err(value_error(
                "RANGE order-key failure must retain the exact count",
            ));
        }
        if actual == 1 || _range_offset_bounds(ast, &self.specification).is_empty() {
            return Err(value_error(
                "RANGE order-key failure requires offset bounds and 0 or 2+ keys",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2733`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PeerComparisonOutcome {
    /// `EQUAL`
    Equal,
    /// `NOT_EQUAL`
    NotEqual,
    /// `UNRESOLVED`
    Unresolved,
}
impl PeerComparisonOutcome {
    pub const ALL: &'static [Self] = &[Self::Equal, Self::NotEqual, Self::Unresolved];
    pub fn value(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::NotEqual => "not_equal",
            Self::Unresolved => "unresolved",
        }
    }
}
impl PartialOrd for PeerComparisonOutcome {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PeerComparisonOutcome {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:2742`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerComparisonEvidence {
    pub left_row_position: i64,
    pub right_row_position: i64,
    pub order_key_position: i64,
    pub ordering: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>,
    pub outcome: crate::semantic::window_semantics::PeerComparisonOutcome,
}
impl PeerComparisonEvidence {
    /// py: line 2751
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.left_row_position < 0 || self.order_key_position < 0 {
            return Err(value_error("peer comparison positions must be nonnegative"));
        }
        if Some(self.right_row_position) != self.left_row_position.checked_add(1) {
            return Err(value_error("peer comparison rows must be adjacent"));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2772`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerGroupInterval {
    pub group_index: i64,
    pub start: i64,
    pub stop: i64,
}
impl PeerGroupInterval {
    /// py: line 2779
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.group_index < 0 || self.start < 0 || self.stop <= self.start {
            return Err(value_error(
                "peer groups require nonnegative index and nonempty span",
            ));
        }
        Ok(())
    }
    /// py: line 2789
    pub fn positions(&self) -> PyRange {
        self.start..self.stop
    }
}

/// py: `semantic/window_semantics.py:2796`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerGroupPartition {
    pub partition_size: i64,
    pub order_by: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>>,
    pub comparisons: Vec<std::sync::Arc<crate::semantic::window_semantics::PeerComparisonEvidence>>,
    pub groups: Vec<std::sync::Arc<crate::semantic::window_semantics::PeerGroupInterval>>,
}
impl PeerGroupPartition {
    /// py: line 2804
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _validate_peer_inputs(self.partition_size, &self.order_by, &self.comparisons)?;
        if !_blocking_unresolved_peer_comparisons(&self.order_by, &self.comparisons).is_empty() {
            return Err(value_error(
                "resolved peer groups forbid blocking unresolved comparisons",
            ));
        }
        let expected =
            _peer_groups_from_comparisons(self.partition_size, &self.order_by, &self.comparisons)?;
        if self.groups != expected {
            return Err(value_error(
                "peer groups must be complete, maximal, and ordered",
            ));
        }
        Ok(())
    }
    /// py: line 2822
    pub fn group_for_position(&self, position: i64) -> Result<Arc<PeerGroupInterval>, PyError> {
        if !(0..self.partition_size).contains(&position) {
            return Err(value_error(
                "peer lookup position must belong to the partition",
            ));
        }
        Ok(self
            .groups
            .iter()
            .find(|group| group.positions().contains(&position))
            .expect("StopIteration: canonical groups cover the partition")
            .clone())
    }
}

/// py: `semantic/window_semantics.py:2833`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerGroupConstructionFailure {
    pub partition_size: i64,
    pub order_by: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>>,
    pub comparisons: Vec<std::sync::Arc<crate::semantic::window_semantics::PeerComparisonEvidence>>,
    pub unresolved: Vec<std::sync::Arc<crate::semantic::window_semantics::PeerComparisonEvidence>>,
}
impl PeerGroupConstructionFailure {
    /// py: line 2841
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _validate_peer_inputs(self.partition_size, &self.order_by, &self.comparisons)?;
        let expected = _blocking_unresolved_peer_comparisons(&self.order_by, &self.comparisons);
        if expected.is_empty() || self.unresolved != expected {
            return Err(value_error(
                "unresolved peer evidence must be complete and ordered",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:2855`
pub fn build_peer_group_partition(
    partition_size: i64,
    order_by: &[Id<OrderItem>],
    comparisons: &[Arc<PeerComparisonEvidence>],
) -> Result<crate::py::PeerGroupPartitionOrPeerGroupConstructionFailure, PyError> {
    use crate::py::PeerGroupPartitionOrPeerGroupConstructionFailure as Outcome;
    _validate_peer_inputs(partition_size, order_by, comparisons)?;
    let unresolved = _blocking_unresolved_peer_comparisons(order_by, comparisons);
    if !unresolved.is_empty() {
        return Ok(Outcome::PeerGroupConstructionFailure(checked(
            PeerGroupConstructionFailure {
                partition_size,
                order_by: order_by.to_vec(),
                comparisons: comparisons.to_vec(),
                unresolved,
            },
            PeerGroupConstructionFailure::__post_init__,
        )?));
    }
    Ok(Outcome::PeerGroupPartition(checked(
        PeerGroupPartition {
            partition_size,
            order_by: order_by.to_vec(),
            comparisons: comparisons.to_vec(),
            groups: _peer_groups_from_comparisons(partition_size, order_by, comparisons)?,
        },
        PeerGroupPartition::__post_init__,
    )?))
}

/// py: `semantic/window_semantics.py:2880`
pub fn _validate_peer_inputs(
    partition_size: i64,
    order_by: &[Id<OrderItem>],
    comparisons: &[Arc<PeerComparisonEvidence>],
) -> Result<(), PyError> {
    if partition_size <= 0 {
        return Err(value_error("peer partition size must be positive"));
    }
    let rows = usize::try_from(partition_size - 1).expect("a positive size fits usize");
    if comparisons.len() != rows * order_by.len() {
        return Err(value_error(
            "peer comparisons must cover every adjacent row and key",
        ));
    }
    for left_position in 0..rows {
        for (key_position, ordering) in order_by.iter().enumerate() {
            let comparison = &comparisons[left_position * order_by.len() + key_position];
            if usize::try_from(comparison.left_row_position) != Ok(left_position)
                || usize::try_from(comparison.right_row_position) != Ok(left_position + 1)
                || usize::try_from(comparison.order_key_position) != Ok(key_position)
                || comparison.ordering != *ordering
            {
                return Err(value_error(
                    "peer comparisons must preserve adjacent-row and complete-key order",
                ));
            }
        }
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:2914`
pub fn _blocking_unresolved_peer_comparisons(
    order_by: &[Id<OrderItem>],
    comparisons: &[Arc<PeerComparisonEvidence>],
) -> Vec<Arc<PeerComparisonEvidence>> {
    if order_by.is_empty() {
        return Vec::new();
    }
    let mut blocking = Vec::new();
    for pair in comparisons.chunks_exact(order_by.len()) {
        if pair
            .iter()
            .any(|comparison| comparison.outcome == PeerComparisonOutcome::NotEqual)
        {
            continue;
        }
        blocking.extend(
            pair.iter()
                .filter(|comparison| comparison.outcome == PeerComparisonOutcome::Unresolved)
                .cloned(),
        );
    }
    blocking
}

/// py: `semantic/window_semantics.py:2937`
pub fn _peer_groups_from_comparisons(
    partition_size: i64,
    order_by: &[Id<OrderItem>],
    comparisons: &[Arc<PeerComparisonEvidence>],
) -> Result<Vec<Arc<PeerGroupInterval>>, PyError> {
    let mut boundaries = vec![0];
    if !order_by.is_empty() {
        for (left_position, pair) in (0..partition_size - 1).zip(comparisons.chunks(order_by.len()))
        {
            if pair
                .iter()
                .any(|comparison| comparison.outcome == PeerComparisonOutcome::NotEqual)
            {
                boundaries.push(left_position + 1);
            } else if pair
                .iter()
                .any(|comparison| comparison.outcome == PeerComparisonOutcome::Unresolved)
            {
                return Err(value_error(
                    "resolved peer groups require complete comparisons",
                ));
            }
        }
    }
    boundaries.push(partition_size);
    boundaries
        .windows(2)
        .zip(0..)
        .map(|(pair, group_index)| {
            checked(
                PeerGroupInterval {
                    group_index,
                    start: pair[0],
                    stop: pair[1],
                },
                PeerGroupInterval::__post_init__,
            )
        })
        .collect()
}

/// py: `semantic/window_semantics.py:2966`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExcludedFrameMembershipView {
    pub specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub partition_size: i64,
    pub base_positions: std::ops::Range<i64>,
    pub current_position: i64,
    pub peers: Option<std::sync::Arc<crate::semantic::window_semantics::PeerGroupPartition>>,
    pub spans: Vec<std::ops::Range<i64>>,
}
impl ExcludedFrameMembershipView {
    /// py: line 2976
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _validate_frame_exclusion_base(
            &self.specification,
            self.partition_size,
            &self.base_positions,
            self.current_position,
        )?;
        let exclusion = _validated_frame_exclusion(&self.specification);
        if matches!(
            exclusion,
            WindowFrameExclusion::Group | WindowFrameExclusion::Ties
        ) {
            let Some(peers) = &self.peers else {
                return Err(type_error(
                    "GROUP and TIES require canonical peer authority",
                ));
            };
            _require_matching_peer_authority(
                &self.specification,
                self.partition_size,
                &crate::py::PeerGroupPartitionOrPeerGroupConstructionFailure::PeerGroupPartition(
                    peers.clone(),
                ),
            )?;
        } else if self.peers.is_some() {
            return Err(value_error(
                "NO OTHERS and CURRENT ROW forbid unused peer authority",
            ));
        }
        let expected = _excluded_frame_spans(
            &self.base_positions,
            self.current_position,
            exclusion,
            self.peers.as_ref(),
        )?;
        if self.spans != expected {
            return Err(value_error(
                "excluded frame spans must be complete, ordered, and exact",
            ));
        }
        Ok(())
    }
    /// py: line 3010
    pub fn frame(&self) -> Arc<ValidatedFrame> {
        require_validated_frame(&self.specification)
    }
    /// py: line 3018
    pub fn current_peer_group(&self) -> Result<Option<Arc<PeerGroupInterval>>, PyError> {
        self.peers
            .as_ref()
            .map(|peers| peers.group_for_position(self.current_position))
            .transpose()
    }
    /// py: line 3026
    pub fn positions(&self) -> Vec<i64> {
        self.spans.iter().flat_map(Clone::clone).collect()
    }
    /// py: line 3032
    pub fn empty(&self) -> bool {
        self.spans.is_empty()
    }
}

/// py: `semantic/window_semantics.py:3038`
pub fn exclude_frame_membership(
    specification: &Arc<ValidatedWindowSpecification>,
    partition_size: i64,
    base_positions: &PyRange,
    current_position: i64,
    peer_authority: Option<&crate::py::PeerGroupPartitionOrPeerGroupConstructionFailure>,
) -> Result<crate::py::ExcludedFrameMembershipViewOrPeerGroupConstructionFailure, PyError> {
    use crate::py::ExcludedFrameMembershipViewOrPeerGroupConstructionFailure as Outcome;
    use crate::py::PeerGroupPartitionOrPeerGroupConstructionFailure as Authority;
    _validate_frame_exclusion_base(
        specification,
        partition_size,
        base_positions,
        current_position,
    )?;
    let exclusion = _validated_frame_exclusion(specification);
    let mut peers = None;
    if matches!(
        exclusion,
        WindowFrameExclusion::Group | WindowFrameExclusion::Ties
    ) {
        let Some(authority) = peer_authority else {
            return Err(type_error(
                "GROUP and TIES require canonical peer authority",
            ));
        };
        _require_matching_peer_authority(specification, partition_size, authority)?;
        match authority {
            Authority::PeerGroupConstructionFailure(failure) => {
                return Ok(Outcome::PeerGroupConstructionFailure(failure.clone()));
            }
            Authority::PeerGroupPartition(partition) => peers = Some(partition.clone()),
        }
    }
    let spans = _excluded_frame_spans(base_positions, current_position, exclusion, peers.as_ref())?;
    Ok(Outcome::ExcludedFrameMembershipView(checked(
        ExcludedFrameMembershipView {
            specification: specification.clone(),
            partition_size,
            base_positions: base_positions.clone(),
            current_position,
            peers,
            spans,
        },
        ExcludedFrameMembershipView::__post_init__,
    )?))
}

/// py: `semantic/window_semantics.py:3090`
pub fn _validate_frame_exclusion_base(
    specification: &ValidatedWindowSpecification,
    partition_size: i64,
    base_positions: &PyRange,
    current_position: i64,
) -> Result<(), PyError> {
    if validated_frame(specification).is_none() {
        return Err(value_error(
            "frame exclusion requires applicable frame semantics",
        ));
    }
    if partition_size <= 0 {
        return Err(value_error(
            "frame exclusion partition size must be positive",
        ));
    }
    if !(0..=partition_size).contains(&base_positions.start)
        || !(0..=partition_size).contains(&base_positions.end)
    {
        return Err(value_error(
            "frame exclusion base span must use partition boundaries",
        ));
    }
    if !(0..partition_size).contains(&current_position) {
        return Err(value_error(
            "frame exclusion current position must belong to the partition",
        ));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:3119`
pub fn _validated_frame_exclusion(
    specification: &ValidatedWindowSpecification,
) -> WindowFrameExclusion {
    require_validated_frame(specification)
        .resolved
        .exclusion
        .expect("a validated frame has an exclusion")
}

/// py: `semantic/window_semantics.py:3129`
pub fn _require_matching_peer_authority(
    specification: &ValidatedWindowSpecification,
    partition_size: i64,
    authority: &crate::py::PeerGroupPartitionOrPeerGroupConstructionFailure,
) -> Result<(), PyError> {
    use crate::py::PeerGroupPartitionOrPeerGroupConstructionFailure as Authority;
    let (authority_size, authority_order) = match authority {
        Authority::PeerGroupPartition(peers) => (peers.partition_size, &peers.order_by),
        Authority::PeerGroupConstructionFailure(failure) => {
            (failure.partition_size, &failure.order_by)
        }
    };
    if authority_size != partition_size {
        return Err(value_error(
            "frame exclusion and peers must use the same partition size",
        ));
    }
    if *authority_order != specification.resolved.order_by {
        return Err(value_error(
            "frame exclusion and peers must share exact ordering evidence",
        ));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:3141`
pub fn _excluded_frame_spans(
    base_positions: &PyRange,
    current_position: i64,
    exclusion: WindowFrameExclusion,
    peers: Option<&Arc<PeerGroupPartition>>,
) -> Result<Vec<PyRange>, PyError> {
    match exclusion {
        WindowFrameExclusion::NoOthers => {
            return Ok(if base_positions.is_empty() {
                Vec::new()
            } else {
                vec![base_positions.clone()]
            });
        }
        WindowFrameExclusion::CurrentRow => {
            return Ok(_subtract_position_span(
                base_positions,
                current_position,
                current_position + 1,
            ));
        }
        WindowFrameExclusion::Group | WindowFrameExclusion::Ties => {}
    }
    let group = peers
        .expect("GROUP and TIES have peers")
        .group_for_position(current_position)?;
    if exclusion == WindowFrameExclusion::Group {
        return Ok(_subtract_position_span(
            base_positions,
            group.start,
            group.stop,
        ));
    }
    Ok(
        _subtract_position_span(base_positions, group.start, current_position)
            .iter()
            .flat_map(|span| _subtract_position_span(span, current_position + 1, group.stop))
            .collect(),
    )
}

/// py: `semantic/window_semantics.py:3170`
pub fn _subtract_position_span(
    base_positions: &PyRange,
    removed_start: i64,
    removed_stop: i64,
) -> Vec<PyRange> {
    if base_positions.is_empty() {
        return Vec::new();
    }
    let cut_start = base_positions.start.max(removed_start);
    let cut_stop = base_positions.end.min(removed_stop);
    if cut_start >= cut_stop {
        return vec![base_positions.clone()];
    }
    [
        base_positions.start..cut_start,
        cut_stop..base_positions.end,
    ]
    .into_iter()
    .filter(|span| !span.is_empty())
    .collect()
}

/// native: whether PostgreSQL 18.6 and 18.7 misread `function` over a ROWS frame with EXCLUDE
/// TIES. The bounds are distances from the current row, None where unbounded; `position` is
/// `nth_value`'s, and 1 also stands for one that only the execution knows. PostgreSQL's value
/// functions count the current row in every such frame. Over one that leaves it out they give NULL
/// or a wrong row, or fail (XX000), unless the frame holds too few rows for that to show.
// server fault: exclude-ties-counts-the-current-row
pub fn postgres_misreads_ties(
    function: &str,
    position: i128,
    start: Option<i128>,
    end: Option<i128>,
) -> bool {
    let (start, end) = (start.unwrap_or(i128::MIN), end.unwrap_or(i128::MAX));
    match function {
        "last_value" => end < 0 && start < end,
        "first_value" | "nth_value" => {
            start > 0 && position <= end - start + 1 && (position, end) != (1, 1)
        }
        _ => false,
    }
}

/// native: the side of the current row on which a whole frame lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameSide {
    Before,
    After,
}

/// native: where a frame that leaves out the current row lies. The bounds are distances from it,
/// None where unbounded; 1 stands for one that only the execution knows. MySQL 8.4 ignores such a
/// ROWS or RANGE frame over a relation that it reads as one constant row (a unique key equal to a
/// constant, one stored row), and its aggregates and value functions take that row; its
/// ROW_NUMBER and LEAD are right there, so MySQL SQL asks them first whether a row lies there.
// server fault: frame-of-one-constant-row
pub fn frame_side(start: Option<i128>, end: Option<i128>) -> Option<FrameSide> {
    if end.is_some_and(|end| end < 0) {
        return Some(FrameSide::Before);
    }
    (start.is_some_and(|start| start > 0)).then_some(FrameSide::After)
}

/// Signed distance for [`frame_side`]. Only a known zero offset includes
/// this row on both sides. A parameter can still put the bound past it.
#[must_use]
pub fn frame_distance(ast: &Ast, bound: Id<WindowFrameBound>) -> Option<i128> {
    use WindowFrameBoundKind::*;
    let bound = ast.get(bound);
    let offset = || i128::from(literal_offset(ast, bound.offset).unwrap_or(1));
    match bound.kind {
        UnboundedPreceding | UnboundedFollowing => None,
        CurrentRow => Some(0),
        OffsetPreceding => Some(-offset()),
        OffsetFollowing => Some(offset()),
    }
}

/// Whether this row belongs to the frame after exclusions, given the
/// signed distances of its bounds as for [`frame_side`].
#[must_use]
pub fn frame_holds_its_row(
    start: Option<i128>,
    end: Option<i128>,
    exclusion: Option<WindowFrameExclusion>,
) -> bool {
    use WindowFrameExclusion::{CurrentRow, Group};
    frame_side(start, end).is_none() && !matches!(exclusion, Some(CurrentRow | Group))
}

/// py: `semantic/window_semantics.py:3191`
pub fn range_frame_logical_view(
    ast: &Ast,
    specification: &Arc<ValidatedWindowSpecification>,
) -> Result<crate::py::RangeFrameLogicalViewOrRangeOffsetOrderingFailure, PyError> {
    use crate::py::RangeFrameLogicalViewOrRangeOffsetOrderingFailure as Outcome;
    _require_range_specification(specification)?;
    let order_key_count = specification.resolved.order_by.len();
    if !_range_offset_bounds(ast, specification).is_empty() && order_key_count != 1 {
        return Ok(Outcome::RangeOffsetOrderingFailure(checked(
            RangeOffsetOrderingFailure {
                specification: specification.clone(),
                order_key_count: i64::try_from(order_key_count).expect("a count fits i64"),
            },
            |failure| failure.__post_init__(ast),
        )?));
    }
    Ok(Outcome::RangeFrameLogicalView(checked(
        RangeFrameLogicalView {
            specification: specification.clone(),
            offset_requirements: _range_offset_requirements(ast, specification)?,
        },
        |view| view.__post_init__(ast),
    )?))
}

/// py: `semantic/window_semantics.py:3209`
pub fn resolve_range_current_row_boundary(
    ast: &Ast,
    view: &Arc<RangeFrameLogicalView>,
    role: RangeFrameBoundRole,
    peers: &Arc<PeerGroupPartition>,
    current_position: i64,
) -> Result<i64, PyError> {
    if peers.order_by != view.specification.resolved.order_by {
        return Err(value_error(
            "RANGE and peer groups must share exact ordering evidence",
        ));
    }
    let resolved = &view.frame().resolved;
    let bound = match role {
        RangeFrameBoundRole::Start => resolved.start,
        RangeFrameBoundRole::End => resolved.end,
    }
    .expect("a validated frame has both bounds");
    if ast.get(bound).kind != WindowFrameBoundKind::CurrentRow {
        return Err(value_error(
            "RANGE peer resolution requires a CURRENT ROW bound",
        ));
    }
    let group = peers.group_for_position(current_position)?;
    if view.requires_whole_partition_peer_evidence()
        && (peers.groups.len() != 1 || group.start != 0 || group.stop != peers.partition_size)
    {
        return Err(value_error(
            "unordered RANGE requires one whole-partition peer group",
        ));
    }
    Ok(match role {
        RangeFrameBoundRole::Start => group.start,
        RangeFrameBoundRole::End => group.stop - 1,
    })
}

/// py: `semantic/window_semantics.py:3242`
pub fn _require_range_specification(
    specification: &ValidatedWindowSpecification,
) -> Result<(), PyError> {
    let Some(frame) = validated_frame(specification) else {
        return Err(value_error(
            "RANGE semantics require an applicable validated frame",
        ));
    };
    if frame.resolved.unit != Some(WindowFrameUnit::Range) {
        return Err(value_error("RANGE semantics require a RANGE frame"));
    }
    Ok(())
}

/// py: `semantic/window_semantics.py:3254`
pub fn _range_offset_bounds(
    ast: &Ast,
    specification: &ValidatedWindowSpecification,
) -> Vec<(RangeFrameBoundRole, Id<WindowFrameBound>)> {
    let frame = require_validated_frame(specification);
    [
        (
            RangeFrameBoundRole::Start,
            frame.resolved.start.expect("a validated frame has a start"),
        ),
        (
            RangeFrameBoundRole::End,
            frame.resolved.end.expect("a validated frame has an end"),
        ),
    ]
    .into_iter()
    .filter(|(_, bound)| {
        matches!(
            ast.get(*bound).kind,
            WindowFrameBoundKind::OffsetPreceding | WindowFrameBoundKind::OffsetFollowing
        )
    })
    .collect()
}

/// py: `semantic/window_semantics.py:3275`
pub fn _range_offset_requirements(
    ast: &Ast,
    specification: &ValidatedWindowSpecification,
) -> Result<Vec<Arc<RangeOffsetArithmeticRequirement>>, PyError> {
    let offset_bounds = _range_offset_bounds(ast, specification);
    if offset_bounds.is_empty() {
        return Ok(Vec::new());
    }
    let [ordering] = specification.resolved.order_by[..] else {
        return Err(value_error(
            "offset RANGE requirements need exactly one ordering key",
        ));
    };
    let direction = _range_order_direction(ast, ordering)?;
    offset_bounds
        .into_iter()
        .map(|(role, bound)| {
            checked(
                RangeOffsetArithmeticRequirement {
                    role,
                    bound,
                    ordering,
                    direction,
                    orientation: _range_offset_orientation(ast.get(bound).kind, direction)?,
                },
                |requirement| requirement.__post_init__(ast),
            )
        })
        .collect()
}

/// py: `semantic/window_semantics.py:3298`
pub fn _range_order_direction(
    ast: &Ast,
    ordering: Id<OrderItem>,
) -> Result<RangeOrderDirection, PyError> {
    match ast.get(ordering).direction.as_deref() {
        None | Some("asc") => Ok(RangeOrderDirection::Asc),
        Some("desc") => Ok(RangeOrderDirection::Desc),
        Some(_) => Err(value_error(
            "RANGE ordering direction must be omitted, asc, or desc",
        )),
    }
}

/// py: `semantic/window_semantics.py:3306`
pub fn _range_offset_orientation(
    kind: WindowFrameBoundKind,
    direction: RangeOrderDirection,
) -> Result<RangeOffsetOrientation, PyError> {
    match (kind, direction) {
        (WindowFrameBoundKind::OffsetPreceding, RangeOrderDirection::Asc)
        | (WindowFrameBoundKind::OffsetFollowing, RangeOrderDirection::Desc) => {
            Ok(RangeOffsetOrientation::LowerOrderingValues)
        }
        (WindowFrameBoundKind::OffsetPreceding | WindowFrameBoundKind::OffsetFollowing, _) => {
            Ok(RangeOffsetOrientation::HigherOrderingValues)
        }
        _ => Err(value_error("RANGE orientation requires an offset bound")),
    }
}

/// py: `semantic/window_semantics.py:3327`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GroupsFrameLogicalView {
    pub specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub peers: std::sync::Arc<crate::semantic::window_semantics::PeerGroupPartition>,
}
impl GroupsFrameLogicalView {
    /// py: line 3333
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let Some(frame) = validated_frame(&self.specification) else {
            return Err(value_error(
                "GROUPS semantics require an applicable validated frame",
            ));
        };
        if frame.resolved.unit != Some(WindowFrameUnit::Groups) {
            return Err(value_error("GROUPS semantics require a GROUPS frame"));
        }
        if self.peers.order_by != self.specification.resolved.order_by {
            return Err(value_error(
                "GROUPS and peer groups must share exact ordering evidence",
            ));
        }
        Ok(())
    }
    /// py: line 3349
    pub fn frame(&self) -> Arc<ValidatedFrame> {
        require_validated_frame(&self.specification)
    }
}

/// py: `semantic/window_semantics.py:3358`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupsFrameInterval {
    pub peers: std::sync::Arc<crate::semantic::window_semantics::PeerGroupPartition>,
    pub start_group: i64,
    pub stop_group: i64,
}
impl GroupsFrameInterval {
    /// py: line 3365
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !(0..=self.group_count()).contains(&self.start_group) {
            return Err(value_error(
                "GROUPS interval start must be a group boundary",
            ));
        }
        if !(0..=self.group_count()).contains(&self.stop_group) {
            return Err(value_error("GROUPS interval stop must be a group boundary"));
        }
        Ok(())
    }
    /// py: line 3376
    pub fn partition_size(&self) -> i64 {
        self.peers.partition_size
    }
    /// py: line 3382
    pub fn group_count(&self) -> i64 {
        i64::try_from(self.peers.groups.len()).expect("a group count fits i64")
    }
    /// py: line 3388
    pub fn row_start(&self) -> i64 {
        _peer_group_boundary_position(&self.peers, self.start_group)
    }
    /// py: line 3394
    pub fn row_stop(&self) -> i64 {
        _peer_group_boundary_position(&self.peers, self.stop_group)
    }
    /// py: line 3400
    pub fn group_indices(&self) -> PyRange {
        self.start_group..self.stop_group
    }
    /// py: line 3406
    pub fn row_positions(&self) -> PyRange {
        self.row_start()..self.row_stop()
    }
    /// py: line 3412
    pub fn empty(&self) -> bool {
        self.start_group >= self.stop_group
    }
}

/// py: `semantic/window_semantics.py:3418`
pub fn groups_frame_interval(
    ast: &Ast,
    view: &Arc<GroupsFrameLogicalView>,
    current_position: i64,
) -> Result<Arc<GroupsFrameInterval>, PyError> {
    let current_group = view.peers.group_for_position(current_position)?;
    let resolved = &view.frame().resolved;
    let group_count = i64::try_from(view.peers.groups.len()).expect("a group count fits i64");
    let raw_start = _groups_frame_bound_index(
        ast,
        resolved.start.expect("a validated frame has a start"),
        group_count,
        current_group.group_index,
    )?;
    let raw_end = _groups_frame_bound_index(
        ast,
        resolved.end.expect("a validated frame has an end"),
        group_count,
        current_group.group_index,
    )?;
    checked(
        GroupsFrameInterval {
            peers: view.peers.clone(),
            start_group: raw_start.max(0).min(group_count),
            stop_group: raw_end.saturating_add(1).max(0).min(group_count),
        },
        GroupsFrameInterval::__post_init__,
    )
}

/// py: `semantic/window_semantics.py:3450`
pub fn _groups_frame_bound_index(
    ast: &Ast,
    bound: Id<WindowFrameBound>,
    group_count: i64,
    current_group_index: i64,
) -> Result<i64, PyError> {
    let bound = ast.get(bound);
    match bound.kind {
        WindowFrameBoundKind::UnboundedPreceding => return Ok(0),
        WindowFrameBoundKind::CurrentRow => return Ok(current_group_index),
        WindowFrameBoundKind::UnboundedFollowing => return Ok(group_count - 1),
        WindowFrameBoundKind::OffsetPreceding | WindowFrameBoundKind::OffsetFollowing => {}
    }
    let Some(offset) = literal_offset(ast, bound.offset) else {
        return Err(value_error(
            "GROUPS offsets require nonnegative integer literal evidence",
        ));
    };
    Ok(if bound.kind == WindowFrameBoundKind::OffsetPreceding {
        current_group_index.saturating_sub(offset)
    } else {
        current_group_index.saturating_add(offset)
    })
}

/// py: `semantic/window_semantics.py:3476`
pub fn _peer_group_boundary_position(peers: &PeerGroupPartition, boundary: i64) -> i64 {
    // GroupsFrameInterval admits only 0..=len(groups) boundaries.
    let index = usize::try_from(boundary).expect("a group boundary is nonnegative");
    if index == peers.groups.len() {
        peers.partition_size
    } else {
        peers.groups[index].start
    }
}

/// py: `semantic/window_semantics.py:3486`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowOccurrenceIdentity {
    pub source_id: pyvalue::PyStr,
    pub relation_name: String,
    pub selected_output_ordinal: i64,
    pub span: pietto_ast::ast_nodes::Span,
}
impl WindowOccurrenceIdentity {
    /// py: line 3494
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.source_id.as_str().is_some_and(py_blank) {
            return Err(value_error("source_id must be nonblank"));
        }
        if py_blank(&self.relation_name) {
            return Err(value_error("relation_name must be nonblank"));
        }
        if self.selected_output_ordinal < 0 {
            return Err(value_error("selected_output_ordinal must be nonnegative"));
        }
        if self
            .span
            .path
            .as_deref()
            .is_some_and(|path| *path != self.source_id)
        {
            return Err(value_error("span path must equal source_id when present"));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:3513`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowResultAvailabilityKind {
    /// `CONCRETE`
    Concrete,
    /// `UNKNOWN`
    Unknown,
    /// `DEFERRED`
    Deferred,
    /// `BLOCKED`
    Blocked,
}
impl WindowResultAvailabilityKind {
    pub const ALL: &'static [Self] =
        &[Self::Concrete, Self::Unknown, Self::Deferred, Self::Blocked];
    pub fn value(self) -> &'static str {
        match self {
            Self::Concrete => "concrete",
            Self::Unknown => "unknown",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
        }
    }
}
impl PartialOrd for WindowResultAvailabilityKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowResultAvailabilityKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:3523`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowResultAvailability {
    pub kind: crate::semantic::window_semantics::WindowResultAvailabilityKind,
    pub value_type: Option<std::sync::Arc<crate::semantic::model::ValueType>>,
    pub reason: Option<String>,
}
impl WindowResultAvailability {
    /// py: line 3530
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.kind == WindowResultAvailabilityKind::Concrete {
            let Some(value_type) = &self.value_type else {
                return Err(value_error("CONCRETE availability requires a value_type"));
            };
            if value_type.kind != ValueTypeKind::Known {
                return Err(value_error(
                    "CONCRETE availability requires a known value type",
                ));
            }
            if self.reason.is_some() {
                return Err(value_error("CONCRETE availability forbids a reason"));
            }
            return Ok(());
        }
        if self.value_type.is_some() {
            return Err(value_error(
                "non-concrete availability forbids a value_type",
            ));
        }
        if self.reason.as_deref().is_none_or(py_blank) {
            return Err(value_error(
                "non-concrete availability requires a nonblank reason",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:3561`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowComputationUnsupported {
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub reason: String,
}
impl WindowComputationUnsupported {
    /// py: line 3568
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if py_blank(&self.reason) {
            return Err(value_error(
                "window computation rejection requires a reason",
            ));
        }
        if ast.get(self.expression).identity != *self.identity {
            return Err(value_error(
                "window computation identity must retain authorship",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:3580`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowExpressionSemanticFact {
    pub occurrence: std::sync::Arc<crate::semantic::window_semantics::WindowOccurrenceIdentity>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub result: std::sync::Arc<crate::semantic::window_semantics::WindowResultAvailability>,
    pub stage: crate::semantic::window_semantics::WindowExpressionStage,
}
impl WindowExpressionSemanticFact {
    /// py: line 3589
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.expression);
        if window.identity != *self.identity {
            return Err(value_error(
                "expression identity must equal supplied identity",
            ));
        }
        if window.span != self.occurrence.span {
            return Err(value_error("expression and occurrence spans must match"));
        }
        if self.stage != WindowExpressionStage::Window {
            return Err(value_error("window semantic fact stage must be WINDOW"));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:3609`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowExpressionUnsupported {
    pub occurrence: std::sync::Arc<crate::semantic::window_semantics::WindowOccurrenceIdentity>,
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub identity: std::sync::Arc<pietto_ast::window_identity::WindowFunctionIdentity>,
    pub reason: String,
}
impl WindowExpressionUnsupported {
    /// py: line 3617
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if py_blank(&self.reason) {
            return Err(value_error("reason must be nonblank"));
        }
        let window = ast.get(self.expression);
        if window.identity != *self.identity {
            return Err(value_error(
                "expression identity must equal supplied identity",
            ));
        }
        if window.span != self.occurrence.span {
            return Err(value_error("expression and occurrence spans must match"));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:3635`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowPartitionFieldBinding {
    pub expression: crate::py::NameExprOrDottedNameExpr,
    pub value_type: std::sync::Arc<crate::semantic::model::ValueType>,
}
impl WindowPartitionFieldBinding {
    /// py: line 3641
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if dotted_not_pair(ast, field_expr(&self.expression)) {
            return Err(value_error(
                "qualified partition expression must have two parts",
            ));
        }
        if !concrete(&self.value_type) {
            return Err(value_error("partition field value_type must be concrete"));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:3656`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowPartitionBindingFact {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub bindings:
        Vec<std::sync::Arc<crate::semantic::window_semantics::WindowPartitionFieldBinding>>,
}
impl WindowPartitionBindingFact {
    /// py: line 3662
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.semantic_fact.expression);
        if self.partition_key() != ast.get(window.spec).partition_by {
            return Err(value_error(
                "partition bindings must equal the source partition tuple",
            ));
        }
        Ok(())
    }
    /// py: line 3677
    pub fn partition_key(&self) -> Vec<Expr> {
        self.bindings
            .iter()
            .map(|item| field_expr(&item.expression))
            .collect()
    }
}

/// py: `semantic/window_semantics.py:3684`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowOrderFieldBinding {
    pub order_item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>,
    pub value_type: std::sync::Arc<crate::semantic::model::ValueType>,
    pub effective_direction: String,
}
impl WindowOrderFieldBinding {
    /// py: line 3691
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let order_item = ast.get(self.order_item);
        if !matches!(
            order_item.expression,
            Expr::NameExpr(_) | Expr::DottedNameExpr(_)
        ) {
            return Err(type_error(
                "order_item expression must be an exact NameExpr or DottedNameExpr",
            ));
        }
        if dotted_not_pair(ast, order_item.expression) {
            return Err(value_error(
                "qualified order expression must have two parts",
            ));
        }
        if !concrete(&self.value_type) {
            return Err(value_error("order field value_type must be concrete"));
        }
        let source_direction = order_item.direction.as_deref();
        if !matches!(source_direction, None | Some("asc" | "desc")) {
            return Err(value_error(
                "source direction must be omitted, asc, or desc",
            ));
        }
        if !matches!(self.effective_direction.as_str(), "asc" | "desc") {
            return Err(value_error("effective_direction must be asc or desc"));
        }
        if self.effective_direction != source_direction.unwrap_or("asc") {
            return Err(value_error(
                "effective_direction must equal the normalized source direction",
            ));
        }
        Ok(())
    }
    /// py: line 3727
    pub fn expression(&self, ast: &Ast) -> FieldExpr {
        match ast.get(self.order_item).expression {
            Expr::NameExpr(id) => FieldExpr::NameExpr(id),
            Expr::DottedNameExpr(id) => FieldExpr::DottedNameExpr(id),
            _ => panic!("AssertionError: validated order expression must be a direct field"),
        }
    }
    /// py: line 3738
    pub fn source_direction(&self, ast: &Ast) -> Option<String> {
        ast.get(self.order_item).direction.clone()
    }
    /// py: line 3744
    pub fn direction_is_explicit(&self, ast: &Ast) -> bool {
        self.source_direction(ast).is_some()
    }
}

/// py: `semantic/window_semantics.py:3751`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowOrderBindingFact {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub bindings: Vec<std::sync::Arc<crate::semantic::window_semantics::WindowOrderFieldBinding>>,
}
impl WindowOrderBindingFact {
    /// py: line 3757
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.bindings.is_empty() {
            return Err(value_error("order bindings must be nonempty"));
        }
        let window = ast.get(self.semantic_fact.expression);
        if self.order_items() != ast.get(window.spec).order_by {
            return Err(value_error(
                "order bindings must equal the source order tuple",
            ));
        }
        Ok(())
    }
    /// py: line 3774
    pub fn order_items(&self) -> Vec<Id<OrderItem>> {
        self.bindings.iter().map(|item| item.order_item).collect()
    }
    /// py: line 3780
    pub fn order_key(&self, ast: &Ast) -> Vec<Expr> {
        self.bindings
            .iter()
            .map(|item| field_expr(&item.expression(ast)))
            .collect()
    }
    /// py: line 3786
    pub fn effective_directions(&self) -> Vec<String> {
        self.bindings
            .iter()
            .map(|item| item.effective_direction.clone())
            .collect()
    }
}

/// py: `semantic/window_semantics.py:3792`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RankingAdvancePolicy {
    /// `PER_ROW`
    PerRow,
    /// `GAPPED_PEER_RANK`
    GappedPeerRank,
    /// `DENSE_PEER_RANK`
    DensePeerRank,
}
impl RankingAdvancePolicy {
    pub const ALL: &'static [Self] = &[Self::PerRow, Self::GappedPeerRank, Self::DensePeerRank];
    pub fn value(self) -> &'static str {
        match self {
            Self::PerRow => "per_row",
            Self::GappedPeerRank => "preceding_row_count_plus_one",
            Self::DensePeerRank => "preceding_distinct_peer_group_count_plus_one",
        }
    }
}
impl PartialOrd for RankingAdvancePolicy {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RankingAdvancePolicy {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:3801`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RankingWindowSemanticFact {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub advance_policy: crate::semantic::window_semantics::RankingAdvancePolicy,
}
impl RankingWindowSemanticFact {
    /// py: line 3807
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.peer_sensitive() && self.peer_key(ast).is_empty() {
            return Err(value_error(
                "peer-sensitive ranking policy requires a nonempty structural order tuple",
            ));
        }
        Ok(())
    }
    /// py: line 3821
    pub fn identity(&self) -> Arc<WindowFunctionIdentity> {
        self.semantic_fact.identity.clone()
    }
    /// py: line 3827
    pub fn peer_sensitive(&self) -> bool {
        self.advance_policy != RankingAdvancePolicy::PerRow
    }
    /// py: line 3833
    pub fn peer_key(&self, ast: &Ast) -> Vec<Expr> {
        if !self.peer_sensitive() {
            return Vec::new();
        }
        order_expressions(ast, self.semantic_fact.expression)
    }
    /// py: line 3843
    pub fn gaps_after_multirow_peer_group(&self) -> bool {
        self.advance_policy == RankingAdvancePolicy::GappedPeerRank
    }
}

/// py: `semantic/window_semantics.py:3849`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DistributionWindowPolicy {
    /// `PERCENT_RANK`
    PercentRank,
    /// `CUMULATIVE_DISTRIBUTION`
    CumulativeDistribution,
    /// `BALANCED_BUCKETS`
    BalancedBuckets,
}
impl DistributionWindowPolicy {
    pub const ALL: &'static [Self] = &[
        Self::PercentRank,
        Self::CumulativeDistribution,
        Self::BalancedBuckets,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::PercentRank => "percent_rank",
            Self::CumulativeDistribution => "cumulative_distribution",
            Self::BalancedBuckets => "balanced_buckets",
        }
    }
}
impl PartialOrd for DistributionWindowPolicy {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for DistributionWindowPolicy {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:3858`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DistributionWindowSemanticFact {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub distribution_policy: crate::semantic::window_semantics::DistributionWindowPolicy,
    pub ranking_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::RankingWindowSemanticFact>>,
    pub bucket_count: Option<PyInt>,
}
impl DistributionWindowSemanticFact {
    /// py: line 3866
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.structural_order_key(ast).is_empty() {
            return Err(value_error(
                "distribution policy requires a nonempty structural order tuple",
            ));
        }
        let identity_name = self.semantic_fact.identity.name.as_str();
        match self.distribution_policy {
            DistributionWindowPolicy::PercentRank => {
                if identity_name != "percent_rank" {
                    return Err(value_error("PERCENT_RANK requires percent_rank identity"));
                }
                let Some(ranking_fact) = &self.ranking_fact else {
                    return Err(value_error("PERCENT_RANK requires a ranking_fact"));
                };
                if ranking_fact.semantic_fact != self.semantic_fact {
                    return Err(value_error("PERCENT_RANK requires the same semantic core"));
                }
                if ranking_fact.advance_policy != RankingAdvancePolicy::GappedPeerRank {
                    return Err(value_error("PERCENT_RANK requires GAPPED_PEER_RANK"));
                }
                if self.bucket_count.is_some() {
                    return Err(value_error("PERCENT_RANK forbids bucket_count"));
                }
            }
            DistributionWindowPolicy::CumulativeDistribution => {
                if identity_name != "cume_dist" {
                    return Err(value_error(
                        "CUMULATIVE_DISTRIBUTION requires cume_dist identity",
                    ));
                }
                if self.ranking_fact.is_some() {
                    return Err(value_error("CUMULATIVE_DISTRIBUTION forbids ranking_fact"));
                }
                if self.bucket_count.is_some() {
                    return Err(value_error("CUMULATIVE_DISTRIBUTION forbids bucket_count"));
                }
            }
            DistributionWindowPolicy::BalancedBuckets => {
                if identity_name != "ntile" {
                    return Err(value_error("BALANCED_BUCKETS requires ntile identity"));
                }
                if self.ranking_fact.is_some() {
                    return Err(value_error("BALANCED_BUCKETS forbids ranking_fact"));
                }
                let positive = match &self.bucket_count {
                    // A query parameter count is fixed only by its binding.
                    None => matches!(
                        call_arguments(ast, self.semantic_fact.expression)[0],
                        Expr::ParameterRefExpr(_)
                    ),
                    Some(count) => *count > PyInt::from(0),
                };
                if !positive {
                    return Err(value_error(
                        "BALANCED_BUCKETS requires positive bucket_count",
                    ));
                }
            }
        }
        Ok(())
    }
    /// py: line 3932
    pub fn identity(&self) -> Arc<WindowFunctionIdentity> {
        self.semantic_fact.identity.clone()
    }
    /// py: line 3938
    pub fn structural_order_key(&self, ast: &Ast) -> Vec<Expr> {
        order_expressions(ast, self.semantic_fact.expression)
    }
    /// py: line 3946
    pub fn peer_sensitive(&self) -> bool {
        self.distribution_policy != DistributionWindowPolicy::BalancedBuckets
    }
    /// py: line 3952
    pub fn peer_key(&self, ast: &Ast) -> Vec<Expr> {
        if !self.peer_sensitive() {
            return Vec::new();
        }
        self.structural_order_key(ast)
    }
}

/// py: `semantic/window_semantics.py:3960`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameValueFunctionKind {
    /// `FIRST_VALUE`
    FirstValue,
    /// `LAST_VALUE`
    LastValue,
    /// `NTH_VALUE`
    NthValue,
}
impl FrameValueFunctionKind {
    pub const ALL: &'static [Self] = &[Self::FirstValue, Self::LastValue, Self::NthValue];
    pub fn value(self) -> &'static str {
        match self {
            Self::FirstValue => "first_value",
            Self::LastValue => "last_value",
            Self::NthValue => "nth_value",
        }
    }
}
impl PartialOrd for FrameValueFunctionKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for FrameValueFunctionKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:3969`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NthValuePositionFact {
    pub expression: crate::py::LiteralExprOrParameterRefExpr,
    pub effective_value: Option<PyInt>,
}
impl NthValuePositionFact {
    /// py: line 3979
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let literal = match self.expression {
            PositionExpr::ParameterRefExpr(_) => {
                if self.effective_value.is_some() {
                    return Err(value_error("a parameter position has no effective value"));
                }
                return Ok(());
            }
            PositionExpr::LiteralExpr(literal) => literal,
        };
        if !self
            .effective_value
            .as_ref()
            .is_some_and(|value| *value >= PyInt::from(1) && literal_int_is(ast, literal, value))
        {
            return Err(value_error(
                "nth_value position must be its positive integer literal",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:3996`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrameValueWindowComputation {
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub function: crate::semantic::window_semantics::FrameValueFunctionKind,
    pub value_expression: crate::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr,
    pub value_type: std::sync::Arc<crate::semantic::model::ValueType>,
    pub position_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::NthValuePositionFact>>,
    pub modifiers:
        std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFunctionModifiers>,
    pub signature_match: std::sync::Arc<crate::semantic::generic_compatibility::SignatureMatch>,
    pub result: std::sync::Arc<crate::semantic::window_semantics::WindowResultAvailability>,
}
impl FrameValueWindowComputation {
    /// py: line 4008
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.expression);
        let arguments = call_arguments(ast, self.expression);
        if window.identity.name != self.function.value()
            || *self.modifiers.identity != window.identity
            || self.modifiers.authored_null_treatment != window.null_treatment
            || self.modifiers.authored_nth_direction != window.nth_direction
            || bounded_expr(&self.value_expression) != arguments[0]
            || ast.get(window.spec).order_by.is_empty()
        {
            return Err(value_error(
                "frame-value computation must retain exact semantics",
            ));
        }
        if self.function == FrameValueFunctionKind::NthValue {
            if arguments.len() != 2
                || !self
                    .position_fact
                    .as_ref()
                    .is_some_and(|fact| position_expr(&fact.expression) == arguments[1])
            {
                return Err(value_error(
                    "nth_value computation requires its exact position",
                ));
            }
        } else if arguments.len() != 1 || self.position_fact.is_some() {
            return Err(value_error(
                "first/last computation forbids an nth position",
            ));
        }
        if !nullable_signature_result(&self.result, &self.value_type, &self.signature_match) {
            return Err(value_error(
                "frame-value computation result must be nullable T",
            ));
        }
        Ok(())
    }
}

/// The frame-value result check: CONCRETE, the input's resolved type, named
/// and kinded as the signature result, and NULLABLE.
fn nullable_signature_result(
    result: &WindowResultAvailability,
    value_type: &ValueType,
    signature_match: &crate::semantic::generic_compatibility::SignatureMatch,
) -> bool {
    result.kind == WindowResultAvailabilityKind::Concrete
        && result.value_type.as_ref().is_some_and(|result_type| {
            result_type.resolved_type == value_type.resolved_type
                && result_type.resolved_type.name == signature_match.result_type.name
                && result_type.resolved_type.kind == signature_match.result_type.kind
                && result_type.nullability == EffectiveNullability::Nullable
        })
}

impl FrameValueWindowComputation {}

/// py: `semantic/window_semantics.py:4067`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrameValueWindowSemanticFact {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub function: crate::semantic::window_semantics::FrameValueFunctionKind,
    pub value_expression: crate::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr,
    pub value_type: std::sync::Arc<crate::semantic::model::ValueType>,
    pub position_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::NthValuePositionFact>>,
    pub modifiers:
        std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFunctionModifiers>,
    pub signature_match: std::sync::Arc<crate::semantic::generic_compatibility::SignatureMatch>,
}
impl FrameValueWindowSemanticFact {
    /// py: line 4078
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.semantic_fact.expression);
        let arguments = call_arguments(ast, self.semantic_fact.expression);
        if self.semantic_fact.identity.name != self.function.value() {
            return Err(value_error("frame-value function must match its identity"));
        }
        if self.modifiers.identity != self.semantic_fact.identity {
            return Err(value_error("frame-value modifiers must match its identity"));
        }
        if self.modifiers.authored_null_treatment != window.null_treatment
            || self.modifiers.authored_nth_direction != window.nth_direction
        {
            return Err(value_error(
                "frame-value modifiers must retain exact authorship",
            ));
        }
        if bounded_expr(&self.value_expression) != arguments[0] {
            return Err(value_error("frame-value input must retain argument zero"));
        }
        if ast.get(window.spec).order_by.is_empty() {
            return Err(value_error(
                "frame-value functions require resolved ordering",
            ));
        }
        if self.function == FrameValueFunctionKind::NthValue {
            if arguments.len() != 2
                || !self
                    .position_fact
                    .as_ref()
                    .is_some_and(|fact| position_expr(&fact.expression) == arguments[1])
            {
                return Err(value_error("nth_value requires its exact position fact"));
            }
        } else if arguments.len() != 1 || self.position_fact.is_some() {
            return Err(value_error(
                "first_value and last_value forbid a position fact",
            ));
        }
        if !nullable_signature_result(
            &self.semantic_fact.result,
            &self.value_type,
            &self.signature_match,
        ) {
            return Err(value_error(
                "frame-value result must be the nullable signature type",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/window_semantics.py:4141`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrameValueCandidateView {
    pub membership: std::sync::Arc<crate::semantic::window_semantics::ExcludedFrameMembershipView>,
    pub values: Vec<Option<crate::py::Object>>,
    pub null_treatment: crate::semantic::window_semantics::WindowNullTreatment,
    pub positions: Vec<i64>,
}
impl FrameValueCandidateView {
    /// py: line 4149
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if usize::try_from(self.membership.partition_size) != Ok(self.values.len()) {
            return Err(value_error(
                "frame-value values must cover the exact partition",
            ));
        }
        if self.positions
            != _frame_value_positions(&self.membership, &self.values, self.null_treatment)
        {
            return Err(value_error(
                "frame-value positions must be the exact filtered view",
            ));
        }
        Ok(())
    }
}

/// The post-EXCLUDE positions whose value the NULL treatment keeps.
fn _frame_value_positions(
    membership: &ExcludedFrameMembershipView,
    values: &[Option<crate::py::Object>],
    null_treatment: WindowNullTreatment,
) -> Vec<i64> {
    membership
        .positions()
        .into_iter()
        .filter(|position| {
            null_treatment == WindowNullTreatment::RespectNulls
                || values[usize::try_from(*position).expect("a position is nonnegative")].is_some()
        })
        .collect()
}

impl FrameValueCandidateView {}

/// py: `semantic/window_semantics.py:4172`
/// `values` holds `None` where the Python value is `None`: only that is read.
pub fn frame_value_candidate_view(
    membership: &Arc<ExcludedFrameMembershipView>,
    values: &[Option<crate::py::Object>],
    null_treatment: WindowNullTreatment,
) -> Result<Arc<FrameValueCandidateView>, PyError> {
    if usize::try_from(membership.partition_size) != Ok(values.len()) {
        return Err(value_error(
            "frame-value values must cover the exact partition",
        ));
    }
    checked(
        FrameValueCandidateView {
            membership: membership.clone(),
            values: values.to_vec(),
            null_treatment,
            positions: _frame_value_positions(membership, values, null_treatment),
        },
        FrameValueCandidateView::__post_init__,
    )
}

/// py: `semantic/window_semantics.py:4198`
pub fn select_frame_value_candidate(
    view: &Arc<FrameValueCandidateView>,
    function: FrameValueFunctionKind,
    nth_position: Option<i64>,
    nth_direction: Option<WindowNthDirection>,
) -> Result<Option<i64>, PyError> {
    match function {
        FrameValueFunctionKind::FirstValue => {
            if nth_position.is_some() || nth_direction.is_some() {
                return Err(value_error("first_value forbids nth selection evidence"));
            }
            Ok(view.positions.first().copied())
        }
        FrameValueFunctionKind::LastValue => {
            if nth_position.is_some() || nth_direction.is_some() {
                return Err(value_error("last_value forbids nth selection evidence"));
            }
            Ok(view.positions.last().copied())
        }
        FrameValueFunctionKind::NthValue => {
            let Some(nth_position) = nth_position.filter(|position| *position >= 1) else {
                return Err(value_error(
                    "nth_value selection requires a positive position",
                ));
            };
            let Some(nth_direction) = nth_direction else {
                return Err(type_error(
                    "nth_value selection requires an exact direction",
                ));
            };
            let count = view.positions.len();
            let Some(nth) = usize::try_from(nth_position)
                .ok()
                .filter(|nth| *nth <= count)
            else {
                return Ok(None);
            };
            Ok(Some(match nth_direction {
                WindowNthDirection::FromFirst => view.positions[nth - 1],
                WindowNthDirection::FromLast => view.positions[count - nth],
            }))
        }
    }
}

/// py: `semantic/window_semantics.py:4232`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavigationDirection {
    /// `LAG`
    Lag,
    /// `LEAD`
    Lead,
}
impl NavigationDirection {
    pub const ALL: &'static [Self] = &[Self::Lag, Self::Lead];
    pub fn value(self) -> &'static str {
        match self {
            Self::Lag => "lag",
            Self::Lead => "lead",
        }
    }
}
impl PartialOrd for NavigationDirection {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NavigationDirection {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_semantics.py:4239`
/// `values` holds `None` where the Python value is `None`: only that is read.
pub fn navigation_candidate_position(
    values: &[Option<crate::py::Object>],
    current_position: i64,
    direction: NavigationDirection,
    offset: i64,
    null_treatment: WindowNullTreatment,
) -> Result<Option<i64>, PyError> {
    let size = i64::try_from(values.len()).expect("a partition size fits i64");
    if !(0..size).contains(&current_position) {
        return Err(value_error(
            "navigation current position must be inside the partition",
        ));
    }
    if offset < 0 {
        return Err(value_error("navigation offset must be nonnegative"));
    }
    if offset == 0 {
        return Ok(Some(current_position));
    }
    let step = match direction {
        NavigationDirection::Lag => -1,
        NavigationDirection::Lead => 1,
    };
    let mut seen = 0;
    let mut position = current_position + step;
    while (0..size).contains(&position) {
        if null_treatment == WindowNullTreatment::RespectNulls
            || values[usize::try_from(position).expect("inside the partition")].is_some()
        {
            seen += 1;
            if seen == offset {
                return Ok(Some(position));
            }
        }
        position += step;
    }
    Ok(None)
}

/// py: `semantic/window_semantics.py:4278`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NavigationOffsetFact {
    pub expression: Option<crate::py::LiteralExprOrParameterRefExpr>,
    pub effective_value: Option<PyInt>,
    pub span: pietto_ast::ast_nodes::Span,
}
impl NavigationOffsetFact {
    /// py: line 4289
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let literal = match &self.expression {
            Some(PositionExpr::ParameterRefExpr(parameter)) => {
                if self.effective_value.is_some() {
                    return Err(value_error("a parameter offset has no effective value"));
                }
                if self.span != ast.get(*parameter).span {
                    return Err(value_error(
                        "explicit navigation offset span must match its expression",
                    ));
                }
                return Ok(());
            }
            Some(PositionExpr::LiteralExpr(literal)) => Some(*literal),
            None => None,
        };
        let Some(effective_value) = &self.effective_value else {
            return Err(type_error("effective_value must be an exact integer"));
        };
        if *effective_value < PyInt::from(0) {
            return Err(value_error("effective_value must be nonnegative"));
        }
        let Some(literal) = literal else {
            if *effective_value != PyInt::from(1) {
                return Err(value_error(
                    "omitted navigation offset must have effective value 1",
                ));
            }
            return Ok(());
        };
        if !literal_int_is(ast, literal, effective_value) {
            return Err(value_error(
                "explicit navigation offset must be its nonnegative integer literal",
            ));
        }
        if self.span != ast.get(literal).span {
            return Err(value_error(
                "explicit navigation offset span must match its expression",
            ));
        }
        Ok(())
    }
    /// py: line 4326
    pub fn omitted(&self) -> bool {
        self.expression.is_none()
    }
}

/// py: `semantic/window_semantics.py:4333`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NavigationDefaultFact {
    pub expression: Option<crate::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr>,
    pub value_type: Option<std::sync::Arc<crate::semantic::model::ValueType>>,
    pub always_null: bool,
    pub span: pietto_ast::ast_nodes::Span,
}
impl NavigationDefaultFact {
    /// py: line 4341
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let Some(expression) = &self.expression else {
            if self.value_type.is_some() || self.always_null {
                return Err(value_error(
                    "omitted default forbids value type and NULL evidence",
                ));
            }
            return Ok(());
        };
        let expression = bounded_expr(expression);
        if dotted_not_pair(ast, expression) {
            return Err(value_error(
                "qualified default expression must have two parts",
            ));
        }
        let Some(value_type) = &self.value_type else {
            return Err(value_error("supplied default requires a value type"));
        };
        if self.span != *crate::py::span(ast, expression.raw()) {
            return Err(value_error(
                "supplied default span must match its expression",
            ));
        }
        if self.always_null != is_null_literal(ast, expression) {
            return Err(value_error("always_null must match an exact NULL literal"));
        }
        if self.always_null {
            if value_type.kind != ValueTypeKind::Unknown {
                return Err(value_error(
                    "NULL default must retain an unknown value type",
                ));
            }
            return Ok(());
        }
        // Its nullability may be unknown, as a computed column's is.
        if !concrete_value(value_type) {
            return Err(value_error("non-NULL default value type must be concrete"));
        }
        Ok(())
    }
    /// py: line 4387
    pub fn omitted(&self) -> bool {
        self.expression.is_none()
    }
}

/// py: `semantic/window_semantics.py:4394`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NavigationWindowComputation {
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub direction: crate::semantic::window_semantics::NavigationDirection,
    pub value_expression: crate::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr,
    pub value_type: std::sync::Arc<crate::semantic::model::ValueType>,
    pub value_always_null: bool,
    pub modifiers:
        std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFunctionModifiers>,
    pub offset_fact: std::sync::Arc<crate::semantic::window_semantics::NavigationOffsetFact>,
    pub default_fact: std::sync::Arc<crate::semantic::window_semantics::NavigationDefaultFact>,
    pub signature_match: std::sync::Arc<crate::semantic::generic_compatibility::SignatureMatch>,
    pub nullability_match:
        std::sync::Arc<crate::semantic::nullability_formulas::NullabilityEvaluationMatch>,
    pub result: std::sync::Arc<crate::semantic::window_semantics::WindowResultAvailability>,
}
impl NavigationWindowComputation {
    /// py: line 4409
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.expression);
        let arguments = call_arguments(ast, self.expression);
        let value_expression = bounded_expr(&self.value_expression);
        if window.identity.name != self.direction.value()
            || *self.modifiers.identity != window.identity
            || self.modifiers.authored_null_treatment != window.null_treatment
            || self.modifiers.authored_nth_direction != window.nth_direction
            || ast.get(window.spec).order_by.is_empty()
            || !(1..=3).contains(&arguments.len())
            || value_expression != arguments[0]
            || self.value_always_null != is_null_literal(ast, value_expression)
        {
            return Err(value_error(
                "navigation computation must retain exact semantics",
            ));
        }
        navigation_arguments(
            arguments,
            &self.offset_fact,
            &self.default_fact,
            [
                "navigation offset must retain argument one",
                "two-argument navigation must omit default",
                "navigation default must retain argument two",
            ],
        )?;
        if self.signature_match.omitted_positions != omitted_positions(arguments.len()) {
            return Err(value_error(
                "navigation signature omission must match source arity",
            ));
        }
        let matches_formulas = self.result.kind == WindowResultAvailabilityKind::Concrete
            && self.result.value_type.as_ref().is_some_and(|result_type| {
                result_type.resolved_type.name == self.signature_match.result_type.name
                    && result_type.resolved_type.kind == self.signature_match.result_type.kind
                    && result_type.nullability == self.nullability_match.value
            });
        if !matches_formulas {
            return Err(value_error(
                "navigation computation result must match its formulas",
            ));
        }
        Ok(())
    }
}

/// `tuple(range(len(arguments), 3))`.
fn omitted_positions(arguments: usize) -> Vec<i64> {
    (i64::try_from(arguments).expect("an arity fits i64")..3).collect()
}

/// The offset and default argument checks lag/lead facts share (messages:
/// offset, two-argument default, three-argument default).
fn navigation_arguments(
    arguments: &[Expr],
    offset_fact: &NavigationOffsetFact,
    default_fact: &NavigationDefaultFact,
    messages: [&str; 3],
) -> Result<(), PyError> {
    if arguments.len() == 1 {
        if !offset_fact.omitted() || !default_fact.omitted() {
            return Err(value_error(
                "one-argument navigation must omit offset and default",
            ));
        }
        return Ok(());
    }
    if offset_fact.expression.as_ref().map(position_expr) != Some(arguments[1]) {
        return Err(value_error(messages[0]));
    }
    if arguments.len() == 2 && !default_fact.omitted() {
        return Err(value_error(messages[1]));
    }
    if arguments.len() == 3
        && default_fact.expression.as_ref().map(bounded_expr) != Some(arguments[2])
    {
        return Err(value_error(messages[2]));
    }
    Ok(())
}

impl NavigationWindowComputation {}

/// py: `semantic/window_semantics.py:4480`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NavigationWindowSemanticFact {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub direction: crate::semantic::window_semantics::NavigationDirection,
    pub value_expression: crate::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr,
    pub value_type: std::sync::Arc<crate::semantic::model::ValueType>,
    pub value_always_null: bool,
    pub modifiers:
        std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFunctionModifiers>,
    pub offset_fact: std::sync::Arc<crate::semantic::window_semantics::NavigationOffsetFact>,
    pub default_fact: std::sync::Arc<crate::semantic::window_semantics::NavigationDefaultFact>,
    pub signature_match: std::sync::Arc<crate::semantic::generic_compatibility::SignatureMatch>,
    pub nullability_match:
        std::sync::Arc<crate::semantic::nullability_formulas::NullabilityEvaluationMatch>,
}
impl NavigationWindowSemanticFact {
    /// py: line 4494
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let value_expression = bounded_expr(&self.value_expression);
        if dotted_not_pair(ast, value_expression) {
            return Err(value_error(
                "qualified value expression must have two parts",
            ));
        }
        let window = ast.get(self.semantic_fact.expression);
        if self.semantic_fact.identity.name != self.direction.value() {
            return Err(value_error(
                "navigation direction must equal the window identity",
            ));
        }
        if self.modifiers.identity != self.semantic_fact.identity
            || self.modifiers.null_treatment.is_none()
            || self.modifiers.nth_direction.is_some()
        {
            return Err(value_error(
                "navigation modifiers must match lag/lead policy",
            ));
        }
        if self.modifiers.authored_null_treatment != window.null_treatment
            || self.modifiers.authored_nth_direction != window.nth_direction
        {
            return Err(value_error(
                "navigation modifiers must retain exact authorship",
            ));
        }
        if ast.get(window.spec).order_by.is_empty() {
            return Err(value_error("navigation fact requires nonempty local order"));
        }
        let arguments = call_arguments(ast, self.semantic_fact.expression);
        if !(1..=3).contains(&arguments.len()) {
            return Err(value_error(
                "navigation fact requires one through three arguments",
            ));
        }
        if value_expression != arguments[0] {
            return Err(value_error("value_expression must equal argument zero"));
        }
        if self.value_always_null != is_null_literal(ast, value_expression) {
            return Err(value_error(
                "value_always_null must match an exact NULL literal",
            ));
        }
        if self.value_always_null {
            if self.value_type.kind != ValueTypeKind::Unknown {
                return Err(value_error("NULL value must retain an unknown value type"));
            }
        } else if !concrete_value(&self.value_type) {
            return Err(value_error(
                "non-NULL navigation value type must be concrete",
            ));
        }
        navigation_arguments(
            arguments,
            &self.offset_fact,
            &self.default_fact,
            [
                "offset fact must retain argument one",
                "two-argument navigation must omit default",
                "default fact must retain argument two",
            ],
        )?;
        if self.signature_match.omitted_positions != omitted_positions(arguments.len()) {
            return Err(value_error(
                "signature omission evidence must match source arity",
            ));
        }
        let result = &self.semantic_fact.result;
        let Some(result_type) = result
            .value_type
            .as_ref()
            .filter(|_| result.kind == WindowResultAvailabilityKind::Concrete)
        else {
            return Err(value_error("navigation semantic result must be concrete"));
        };
        if result_type.resolved_type.name != self.signature_match.result_type.name
            || result_type.resolved_type.kind != self.signature_match.result_type.kind
        {
            return Err(value_error(
                "navigation result type must equal signature result",
            ));
        }
        if result_type.nullability != self.nullability_match.value {
            return Err(value_error(
                "navigation result nullability must equal formula result",
            ));
        }
        Ok(())
    }
    /// py: line 4598
    pub fn identity(&self) -> Arc<WindowFunctionIdentity> {
        self.semantic_fact.identity.clone()
    }
    /// py: line 4604
    pub fn structural_order_key(&self, ast: &Ast) -> Vec<Expr> {
        order_expressions(ast, self.semantic_fact.expression)
    }
    /// py: line 4612
    pub fn peer_sensitive(&self) -> bool {
        false
    }
    /// py: line 4618
    pub fn peer_key(&self) -> Vec<Expr> {
        Vec::new()
    }
}

/// py: `semantic/window_semantics.py:4625`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowComputationAnalysis {
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub result: std::sync::Arc<crate::semantic::window_semantics::WindowResultAvailability>,
    pub modifiers:
        std::sync::Arc<crate::semantic::window_semantics::ResolvedWindowFunctionModifiers>,
    pub ranking_advance_policy: Option<crate::semantic::window_semantics::RankingAdvancePolicy>,
    pub distribution_policy: Option<crate::semantic::window_semantics::DistributionWindowPolicy>,
    pub bucket_count: Option<PyInt>,
    pub partition_bindings:
        Vec<std::sync::Arc<crate::semantic::window_semantics::WindowPartitionFieldBinding>>,
    pub order_bindings:
        Vec<std::sync::Arc<crate::semantic::window_semantics::WindowOrderFieldBinding>>,
    pub validated_specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub navigation:
        Option<std::sync::Arc<crate::semantic::window_semantics::NavigationWindowComputation>>,
    pub frame_value:
        Option<std::sync::Arc<crate::semantic::window_semantics::FrameValueWindowComputation>>,
    pub resolved_named_use:
        Option<std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowUse>>,
}
impl WindowComputationAnalysis {
    /// py: line 4641
    // Python's `is` between shared values is `==` here: identity implies
    // equality, so this never rejects what Python accepts.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.expression);
        if self.result.kind != WindowResultAvailabilityKind::Concrete {
            return Err(value_error("window computation result must be concrete"));
        }
        if *self.modifiers.identity != window.identity {
            return Err(value_error(
                "window computation modifiers must match its identity",
            ));
        }
        if self.order_bindings.is_empty() {
            return Err(value_error(
                "window order bindings must be a nonempty exact tuple",
            ));
        }
        let spec = ast.get(window.spec);
        if self
            .partition_bindings
            .iter()
            .map(|item| field_expr(&item.expression))
            .ne(spec.partition_by.iter().copied())
            || self
                .order_bindings
                .iter()
                .map(|item| item.order_item)
                .ne(spec.order_by.iter().copied())
        {
            return Err(value_error(
                "window bindings must retain the effective specification",
            ));
        }
        if *self.validated_specification.function_identity != window.identity
            || self.validated_specification.argument_expressions
                != call_arguments(ast, self.expression)
        {
            return Err(value_error(
                "window validation must retain the exact computation",
            ));
        }
        let families = [
            self.navigation
                .as_ref()
                .map(|family| (family.expression, &family.result)),
            self.frame_value
                .as_ref()
                .map(|family| (family.expression, &family.result)),
        ];
        for (expression, result) in families.into_iter().flatten() {
            if expression != self.expression || *result != self.result {
                return Err(value_error(
                    "window family computation must share the common core",
                ));
            }
        }
        match &self.resolved_named_use {
            None => {
                if window.use_kind != WindowUseKind::Inline {
                    return Err(value_error(
                        "standalone computation requires inline authorship",
                    ));
                }
            }
            Some(named) => {
                let authored = ast.get(named.composed.expression);
                if authored.use_kind == WindowUseKind::Inline
                    || *named.function_identity != window.identity
                    || named.resolved != self.validated_specification.resolved
                    || window.call != authored.call
                    || window.span != authored.span
                {
                    return Err(value_error(
                        "named computation must retain exact authorship",
                    ));
                }
            }
        }
        Ok(())
    }
    /// py: line 4720
    pub fn authored_expression(&self) -> Id<WindowExpr> {
        self.resolved_named_use
            .as_ref()
            .map_or(self.expression, |named| named.composed.expression)
    }
}

/// py: `semantic/window_semantics.py:4729`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowExpressionAnalysis {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub ranking_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::RankingWindowSemanticFact>>,
    pub distribution_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::DistributionWindowSemanticFact>>,
    pub partition_binding_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowPartitionBindingFact>,
    pub order_binding_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowOrderBindingFact>,
    pub validated_specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub navigation_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::NavigationWindowSemanticFact>>,
    pub frame_value_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::FrameValueWindowSemanticFact>>,
    pub resolved_named_use:
        Option<std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowUse>>,
}
impl WindowExpressionAnalysis {
    /// py: line 4742
    // Python's `is` between shared values is `==` here: identity implies
    // equality, so this never rejects what Python accepts.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.partition_binding_fact.semantic_fact != self.semantic_fact {
            return Err(value_error("partition fact must share the semantic core"));
        }
        if self.order_binding_fact.semantic_fact != self.semantic_fact {
            return Err(value_error("order fact must share the semantic core"));
        }
        let validated = &self.validated_specification;
        if validated.function_identity != self.semantic_fact.identity {
            return Err(value_error(
                "validated window specification must match the identity",
            ));
        }
        let window = ast.get(self.semantic_fact.expression);
        if validated.argument_expressions != call_arguments(ast, self.semantic_fact.expression) {
            return Err(value_error(
                "validated arguments must retain the exact window use",
            ));
        }
        let authored = &validated.resolved.authored;
        let spec = ast.get(window.spec);
        if authored.span == spec.span
            && (authored.partition_by != spec.partition_by
                || authored.order_by != spec.order_by
                || authored.frame != spec.frame)
        {
            return Err(value_error(
                "validated inline specification must retain exact authorship",
            ));
        }
        if self
            .ranking_fact
            .as_ref()
            .is_some_and(|fact| fact.semantic_fact != self.semantic_fact)
        {
            return Err(value_error("ranking fact must share the semantic core"));
        }
        if self
            .distribution_fact
            .as_ref()
            .is_some_and(|fact| fact.semantic_fact != self.semantic_fact)
        {
            return Err(value_error(
                "distribution fact must share the semantic core",
            ));
        }
        if self
            .navigation_fact
            .as_ref()
            .is_some_and(|fact| fact.semantic_fact != self.semantic_fact)
        {
            return Err(value_error("navigation fact must share the semantic core"));
        }
        if self
            .frame_value_fact
            .as_ref()
            .is_some_and(|fact| fact.semantic_fact != self.semantic_fact)
        {
            return Err(value_error("frame-value fact must share the semantic core"));
        }
        match &self.resolved_named_use {
            None => {
                if window.use_kind != WindowUseKind::Inline {
                    return Err(value_error(
                        "inline analysis requires inline effective authorship",
                    ));
                }
            }
            Some(named) => {
                let authored_expression = ast.get(named.composed.expression);
                if authored_expression.use_kind == WindowUseKind::Inline
                    || named.function_identity != self.semantic_fact.identity
                    || named.resolved != validated.resolved
                    || window.call != authored_expression.call
                    || window.nth_direction != authored_expression.nth_direction
                    || window.null_treatment != authored_expression.null_treatment
                    || self.semantic_fact.occurrence.span != authored_expression.span
                {
                    return Err(value_error(
                        "named analysis must retain exact authored and resolved authority",
                    ));
                }
            }
        }
        if self.ranking_fact.is_none()
            && self.distribution_fact.is_none()
            && self.navigation_fact.is_none()
            && self.frame_value_fact.is_none()
        {
            return Err(value_error("window analysis requires a family fact"));
        }
        let identity_name = self.semantic_fact.identity.name.as_str();
        let policy = validated.function_policy.kind;
        if matches!(identity_name, "first_value" | "last_value" | "nth_value") {
            if validated_frame(validated).is_none()
                || policy != WindowFunctionFramePolicyKind::FrameSensitive
            {
                return Err(value_error(
                    "frame-value identity requires applicable frame policy",
                ));
            }
        } else if validated_frame(validated).is_some()
            || policy != WindowFunctionFramePolicyKind::FrameInsensitiveExplicitForbidden
        {
            return Err(value_error(
                "frame-insensitive identity requires absent frame semantics",
            ));
        }
        let present = (
            self.ranking_fact.is_some(),
            self.distribution_fact.is_some(),
            self.navigation_fact.is_some(),
            self.frame_value_fact.is_some(),
        );
        match identity_name {
            "row_number" | "rank" | "dense_rank" => {
                if present != (true, false, false, false) {
                    return Err(value_error("ranking identity requires only a ranking fact"));
                }
            }
            "percent_rank" => {
                if present != (true, true, false, false) {
                    return Err(value_error("percent_rank requires both family facts"));
                }
                let distribution = self.distribution_fact.as_ref().expect("present");
                if distribution.ranking_fact != self.ranking_fact {
                    return Err(value_error(
                        "percent_rank distribution must reference the ranking fact",
                    ));
                }
            }
            "cume_dist" | "ntile" => {
                if present != (false, true, false, false) {
                    return Err(value_error(
                        "non-ranking distribution identity requires only a distribution fact",
                    ));
                }
            }
            "lag" | "lead" => {
                if present != (false, false, true, false) {
                    return Err(value_error(
                        "navigation identity requires only a navigation fact",
                    ));
                }
            }
            "first_value" | "last_value" | "nth_value" => {
                if present != (false, false, false, true) {
                    return Err(value_error(
                        "frame-value identity requires only its family fact",
                    ));
                }
            }
            _ => {
                return Err(value_error(
                    "window analysis identity must be one completed identity",
                ));
            }
        }
        Ok(())
    }
    /// py: line 4939
    pub fn authored_expression(&self) -> Id<WindowExpr> {
        self.resolved_named_use
            .as_ref()
            .map_or(self.semantic_fact.expression, |named| {
                named.composed.expression
            })
    }
}

/// py: `semantic/window_semantics.py:4948`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AggregateWindowComputation {
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
    pub result: std::sync::Arc<crate::semantic::window_semantics::WindowResultAvailability>,
    pub partition_bindings:
        Vec<std::sync::Arc<crate::semantic::window_semantics::WindowPartitionFieldBinding>>,
    pub order_bindings:
        Vec<std::sync::Arc<crate::semantic::window_semantics::WindowOrderFieldBinding>>,
    pub validated_specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub argument_types: Vec<std::sync::Arc<crate::semantic::model::ValueType>>,
    pub resolved_named_use:
        Option<std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowUse>>,
}
impl AggregateWindowComputation {
    /// py: line 4961
    // Python's `is` between shared values is `==` here: identity implies
    // equality, so this never rejects what Python accepts.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let window = ast.get(self.expression);
        if self.result.kind != WindowResultAvailabilityKind::Concrete
            || self.result.value_type.is_none()
        {
            return Err(value_error(
                "aggregate window computation result must be concrete",
            ));
        }
        let spec = ast.get(window.spec);
        if self
            .partition_bindings
            .iter()
            .map(|item| field_expr(&item.expression))
            .ne(spec.partition_by.iter().copied())
            || self
                .order_bindings
                .iter()
                .map(|item| item.order_item)
                .ne(spec.order_by.iter().copied())
        {
            return Err(value_error(
                "aggregate window bindings must retain the specification",
            ));
        }
        let arguments = call_arguments(ast, self.expression);
        if self.argument_types.len() != arguments.len() {
            return Err(value_error(
                "aggregate window argument types must be complete",
            ));
        }
        let validated = &self.validated_specification;
        if *validated.function_identity != window.identity
            || validated.argument_expressions != arguments
            || validated_frame(validated).is_none()
        {
            return Err(value_error(
                "aggregate window validation must retain its call",
            ));
        }
        match &self.resolved_named_use {
            None => {
                if window.use_kind != WindowUseKind::Inline {
                    return Err(value_error(
                        "standalone computation requires inline authorship",
                    ));
                }
            }
            Some(named) => {
                if named.resolved != validated.resolved
                    || window.call != ast.get(named.composed.expression).call
                {
                    return Err(value_error(
                        "aggregate named computation must retain authorship",
                    ));
                }
            }
        }
        Ok(())
    }
    /// py: line 5002
    pub fn authored_expression(&self) -> Id<WindowExpr> {
        self.resolved_named_use
            .as_ref()
            .map_or(self.expression, |named| named.composed.expression)
    }
}

/// py: `semantic/window_semantics.py:5011`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AggregateWindowAnalysis {
    pub semantic_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionSemanticFact>,
    pub partition_binding_fact:
        std::sync::Arc<crate::semantic::window_semantics::WindowPartitionBindingFact>,
    pub order_binding_fact:
        Option<std::sync::Arc<crate::semantic::window_semantics::WindowOrderBindingFact>>,
    pub validated_specification:
        std::sync::Arc<crate::semantic::window_semantics::ValidatedWindowSpecification>,
    pub argument_types: Vec<std::sync::Arc<crate::semantic::model::ValueType>>,
    pub resolved_named_use:
        Option<std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowUse>>,
}
impl AggregateWindowAnalysis {
    /// py: line 5022
    // Python's `is` between shared values is `==` here: identity implies
    // equality, so this never rejects what Python accepts.
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        let expression = self.semantic_fact.expression;
        let window = ast.get(expression);
        let arguments = call_arguments(ast, expression);
        if self.argument_types.len() != arguments.len() {
            return Err(value_error(
                "aggregate window argument types must be complete",
            ));
        }
        if self.semantic_fact.result.kind != WindowResultAvailabilityKind::Concrete
            || self.semantic_fact.result.value_type.is_none()
        {
            return Err(value_error("aggregate window result must be concrete"));
        }
        if self.partition_binding_fact.semantic_fact != self.semantic_fact {
            return Err(value_error(
                "aggregate partition facts must share the semantic core",
            ));
        }
        if self
            .order_binding_fact
            .as_ref()
            .is_some_and(|fact| fact.semantic_fact != self.semantic_fact)
        {
            return Err(value_error(
                "aggregate order facts must share the semantic core",
            ));
        }
        let validated = &self.validated_specification;
        if validated.function_identity != self.semantic_fact.identity
            || validated.argument_expressions != arguments
        {
            return Err(value_error(
                "aggregate window specification must retain its call",
            ));
        }
        if validated.resolved.order_by.is_empty() == self.order_binding_fact.is_some() {
            return Err(value_error(
                "aggregate window order facts must retain the resolved order",
            ));
        }
        let identity = &window.identity;
        if !matches!(
            identity.name.as_str(),
            "sum" | "count" | "avg" | "min" | "max"
        ) {
            return Err(value_error("aggregate window identity is unsupported"));
        }
        if !identity.namespace.is_empty()
            || identity.role != WindowFunctionRole::WindowFunction
            || crate::semantic::aggregates::semantic_aggregate_call_name(
                ast,
                Expr::CallExpr(window.call),
            )
            .as_deref()
                != Some(identity.name.as_str())
        {
            return Err(value_error(
                "aggregate window call must retain its exact identity",
            ));
        }
        if validated_frame(validated).is_none() {
            return Err(value_error(
                "aggregate windows require applicable frame semantics",
            ));
        }
        match &self.resolved_named_use {
            None => {
                let authored = &validated.resolved.authored;
                let spec = ast.get(window.spec);
                if window.use_kind != WindowUseKind::Inline
                    || authored.span != spec.span
                    || authored.partition_by != spec.partition_by
                    || authored.order_by != spec.order_by
                    || authored.frame != spec.frame
                {
                    return Err(value_error("aggregate window requires named-use evidence"));
                }
            }
            Some(named) => {
                if *named.function_identity != *identity || named.resolved != validated.resolved {
                    return Err(value_error(
                        "aggregate named window evidence is inconsistent",
                    ));
                }
                let authored_expression = ast.get(named.composed.expression);
                if authored_expression.use_kind == WindowUseKind::Inline
                    || window.call != authored_expression.call
                    || window.nth_direction != authored_expression.nth_direction
                    || window.null_treatment != authored_expression.null_treatment
                    || self.semantic_fact.occurrence.span != authored_expression.span
                {
                    return Err(value_error(
                        "aggregate named window evidence must retain authorship",
                    ));
                }
            }
        }
        Ok(())
    }
    /// py: line 5099
    pub fn authored_expression(&self) -> Id<WindowExpr> {
        self.resolved_named_use
            .as_ref()
            .map_or(self.semantic_fact.expression, |named| {
                named.composed.expression
            })
    }
}
