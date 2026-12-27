//! Mirror of `pietto._project.project_sql_emission_ast` (`src/pietto/_project/project_sql_emission_ast.py`, 3927 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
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

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_plan::_project::project_sql_emission_parameters::{Original, Uses};
use pietto_plan::_project::project_sql_plan::ProjectSQLCapture;
use pietto_plan::_project::project_sql_plan_aggregation::{
    ProjectSQLAggregate, ProjectSQLAggregateProjection, ProjectSQLAggregation, ProjectSQLGroupKey,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLCountRead, ProjectSQLExpressionRole, ProjectSQLSite, ProjectSQLStagePort,
};
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPort, ProjectSQLRelationshipMatch,
};
use pietto_plan::_project::project_sql_plan_nested::{ProjectSQLCollect, ProjectSQLUnnest};
use pietto_plan::_project::project_sql_plan_results::{
    ProjectSQLResultBoundary, ProjectSQLResultPort, ProjectSQLResultPortKey as Key,
};
use pietto_plan::_project::project_sql_plan_windows::{
    ProjectSQLWindow, ProjectSQLWindowArgument, ProjectSQLWindowPolicy, ProjectSQLWindowProjection,
    ProjectSQLWindowUse,
};

use crate::_project::project_asof_joins::latest_tests;
use crate::_project::project_sql_emission_contract::site_block;
use crate::_project::project_sql_emission_enums as enums;
use crate::_project::project_sql_emission_nested::GroupColumn;
use crate::_project::project_sql_emission_rendering::WriterRequest;
use crate::_project::project_sql_emission_results::PortObject;
use crate::_project::project_sql_emission_scopes::ScopeUse;
pub use crate::moved::_project::project_compiled_lowering::{CompiledBlock, CompiledSubject};
use crate::py::StageColumnOrNestedRead;
use pietto_plan::_project::project_sql_plan::CompiledSQLSource;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStageKind;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef as Ref};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;

use pietto_plan::_project::project_sql_plan::{
    ProjectSQLInputUse, ProjectSQLProjection, ProjectSQLSelectBlock, ProjectSQLSourceBinding,
};
use pietto_plan::_project::project_sql_plan_expressions::{ProjectSQLFilter, ProjectSQLLetValue};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinTail;

use crate::_project::project_sql_emission_aggregation as grouping;
use crate::_project::project_sql_emission_contract::{
    Blocker, BlockerSubject, BoundField, BoundSource, Premise, PremiseScope, PreparedEmission,
    ROW_SECURITY, retained_json,
};
use crate::_project::project_sql_emission_durations as durations;
use crate::_project::project_sql_emission_joins as joining;
use crate::_project::project_sql_emission_nested as collecting;
use crate::_project::project_sql_emission_results as resulting;
use crate::_project::project_sql_emission_rows::{self as rows, PlanRef, RowValue, StageColumn};
use crate::_project::project_sql_emission_scopes::{ScopeDefinition, Terminal};
use crate::_project::project_sql_emission_sets as setting;
use crate::_project::project_sql_emission_unnest as unnesting;
use crate::_project::project_sql_emission_values as valuing;
use crate::_project::project_sql_emission_windows as windowing;
use indexmap::IndexMap;
use pietto_ast::ast_nodes::Span;
use pietto_plan::_project::project_sql_emission_parameters::{self as parameters, OriginalRef};
use pietto_plan::_project::project_sql_plan::ProjectSQLExpressionBlockUse;
use pietto_plan::_project::project_sql_plan::ProjectSQLPort;
use pietto_plan::_project::project_sql_plan_requirements::ProjectSQLDemandEntry;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;

/// py: `_project/project_sql_emission_ast.py:51`
/// `binding` is always some plan object's `.ref` (a compiled record's on the compiled path).
#[derive(Debug)]
pub struct SQLSymbol {
    pub position: i64,
    pub binding: PlanRef,
    pub name: String,
}
impl SQLSymbol {
    /// `SQLSymbol(position, binding, name)`, a new identity.
    pub fn new(position: i64, binding: impl Into<PlanRef>, name: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            position,
            binding: binding.into(),
            name: name.into(),
        })
    }
}

/// Python `Any` holding plan object `T` on the project path and, on the compiled path,
/// `_emit_compiled`'s wrapper `C` (a `CompiledSubject` over the record's reference, a
/// `CompiledBlock`, or the compiled plan's own record); compared by identity.
pub enum OrCompiled<T, C = CompiledSubject> {
    Project(Arc<T>),
    Compiled(Arc<C>),
}
impl<T, C> OrCompiled<T, C> {
    /// The project object. shortcut: panics on the compiled path; its readers (lane compiled)
    /// match the variant instead.
    pub fn project(&self) -> &Arc<T> {
        match self {
            Self::Project(item) => item,
            Self::Compiled(_) => {
                panic!("a compiled record where the project path reads a plan object")
            }
        }
    }
    /// The project object, None on the compiled path.
    pub fn as_project(&self) -> Option<&Arc<T>> {
        match self {
            Self::Project(item) => Some(item),
            Self::Compiled(_) => None,
        }
    }
    /// Python `self is other` against a project object (a compiled record is never one).
    pub fn is(&self, other: &Arc<T>) -> bool {
        self.as_project()
            .is_some_and(|item| Arc::ptr_eq(item, other))
    }
}
/// The project path's readers see the plan object's fields. shortcut: panics on the compiled
/// path like `project()`; the compiled path's readers match the variant.
impl<T, C> std::ops::Deref for OrCompiled<T, C> {
    type Target = Arc<T>;
    fn deref(&self) -> &Arc<T> {
        self.project()
    }
}
impl<T, C> OrCompiled<T, C> {
    /// The compiled object. shortcut: panics on the project path; the builders that call it
    /// built the value from a compiled record.
    pub fn compiled(&self) -> &Arc<C> {
        match self {
            Self::Compiled(item) => item,
            Self::Project(_) => panic!("a project object where the compiled path reads its own"),
        }
    }
}
impl<T: HasPlanRef, C: HasPlanRef> OrCompiled<T, C> {
    /// `item.ref`: both paths' objects carry one.
    pub fn r#ref(&self) -> PlanRef {
        match self {
            Self::Project(item) => item.plan_ref(),
            Self::Compiled(item) => item.plan_ref(),
        }
    }
}
impl OrCompiled<ProjectSQLSelectBlock, CompiledBlock> {
    /// `block.kind`.
    pub fn kind(&self) -> ProjectSQLStageKind {
        match self {
            Self::Project(block) => block.kind,
            Self::Compiled(block) => block.kind,
        }
    }
}
impl<T, C> Clone for OrCompiled<T, C> {
    fn clone(&self) -> Self {
        match self {
            Self::Project(item) => Self::Project(item.clone()),
            Self::Compiled(item) => Self::Compiled(item.clone()),
        }
    }
}
impl<T, C> PartialEq for OrCompiled<T, C> {
    /// Python `is`.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project(a), Self::Project(b)) => Arc::ptr_eq(a, b),
            (Self::Compiled(a), Self::Compiled(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl<T, C> Eq for OrCompiled<T, C> {}
impl<T, C> From<Arc<T>> for OrCompiled<T, C> {
    fn from(item: Arc<T>) -> Self {
        Self::Project(item)
    }
}
impl<T, C> std::fmt::Debug for OrCompiled<T, C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Project(_) => "OrCompiled::Project",
            Self::Compiled(_) => "OrCompiled::Compiled",
        })
    }
}
/// `RowBody.block` and `RowStageUse.block`.
pub type RowBlock = OrCompiled<ProjectSQLSelectBlock, CompiledBlock>;

/// An object's `.ref` as a `PlanRef`.
pub trait HasPlanRef {
    fn plan_ref(&self) -> PlanRef;
}
macro_rules! has_plan_ref {
    ($($t:ty),* $(,)?) => {
        $(impl HasPlanRef for $t {
            fn plan_ref(&self) -> PlanRef {
                self.r#ref.clone().into()
            }
        })*
    };
}
has_plan_ref!(
    ProjectSQLSelectBlock,
    ProjectSQLSourceBinding,
    ProjectSQLInputUse,
    ProjectSQLJoinTail,
    ProjectSQLFilter,
    ProjectSQLProjection,
    CompiledBlock,
    CompiledSubject,
    CompiledSQLSource,
    ProjectSQLPort,
    pietto_plan::_project::project_sql_plan::ProjectSQLDefinition,
    pietto_plan::_project::project_sql_plan::CompiledSQLPort,
    pietto_plan::_project::project_sql_plan::CompiledSQLDefinition,
    pietto_plan::_project::project_sql_plan_values::ProjectSQLValuesBody,
    pietto_plan::_project::project_sql_plan_values::ProjectSQLValuesColumn,
    valuing::CompiledValuesSubject,
    valuing::CompiledValuesColumnSource,
    pietto_plan::_project::project_sql_plan_sets::ProjectSQLSetBody,
    pietto_plan::_project::project_sql_plan_sets::ProjectSQLSetColumn,
    pietto_plan::_project::project_sql_plan_sets::ProjectSQLSetOperand,
    crate::_project::project_sql_emission_sets::CompiledSetSubject,
    crate::_project::project_sql_emission_sets::CompiledSetBodySubject,
    pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinPort,
    pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin,
    crate::_project::project_sql_emission_joins::CompiledJoinSubject,
    crate::_project::project_sql_emission_aggregation::CompiledAggregateSubject,
    crate::_project::project_sql_emission_windows::CompiledWindowSubject,
    pietto_plan::_project::project_sql_plan_windows::CompiledWindowPolicy,
    pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregate,
    pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregation,
    pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLGroupKey,
    pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow,
    pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePort,
    pietto_plan::_project::project_sql_plan::ProjectSQLExpressionBlockUse,
    pietto_plan::_project::project_sql_plan::ProjectSQLCapture,
    pietto_plan::_project::project_sql_plan_sets::ProjectSQLSetInput,
    pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinInput,
    pietto_plan::_project::project_sql_plan_joins::ProjectSQLRelationshipMatch,
    crate::_project::project_sql_emission_joins::CompiledJoinPart,
    pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect,
    pietto_plan::_project::project_sql_plan::CompiledSQLCollect,
    pietto_plan::_project::project_sql_plan_nested::ProjectSQLUnnest,
    pietto_plan::_project::project_sql_plan::CompiledSQLUnnest,
);

/// `terminal.ref` of a canonical export's terminal. shortcut: panics on a compiled port; the
/// compiled path's readers use `terminal_plan_ref`.
pub fn terminal_ref(terminal: &Terminal) -> &Arc<Ref> {
    match terminal {
        Terminal::ProjectSQLPort(port) => &port.r#ref,
        Terminal::ProjectSQLResultPort(port) => &port.r#ref,
        Terminal::Compiled(_) => panic!("a compiled port where the project path reads a plan ref"),
    }
}

/// `terminal.ref` on either path.
pub fn terminal_plan_ref(terminal: &Terminal) -> PlanRef {
    match terminal {
        Terminal::Compiled(port) => port.r#ref.clone().into(),
        terminal => terminal_ref(terminal).clone().into(),
    }
}

/// `getattr(terminal, "canonical", None) is export`: only a result port has a canonical port.
pub fn canonical_is(terminal: &Terminal, export: &Arc<ProjectSQLPort>) -> bool {
    matches!(terminal, Terminal::ProjectSQLResultPort(port)
        if port.canonical.as_ref().is_some_and(|c| Arc::ptr_eq(c, export)))
}

/// A unit builder's refusal, `(code, detail, subject, location)`, as the blocker the caller
/// records (`add(*problem)`).
pub fn problem(code: &str, detail: &str, subject: &Ref, location: Option<Span>) -> Arc<Blocker> {
    hinted_problem(code, detail, subject, location, None)
}

/// The refusal of a literal sign chain at `place`, or, of a number whose own decimal places are too
/// many for MySQL, at that number, the `leaf`.
fn chain_refusal(
    ast: &Ast,
    (code, detail): (&str, &str),
    subject: &Ref,
    leaf: Option<&pietto_plan::_project::project_sql_emission_parameters::Original>,
    place: Option<Span>,
) -> Arc<Blocker> {
    let Some(Original::Expression(number)) =
        leaf.filter(|_| detail == "decimal_scale_limit_exceeded")
    else {
        return problem(code, detail, subject, place);
    };
    let place = ast.node(number.expression().raw()).span().cloned();
    let way =
        "Write the number with fewer digits: MySQL holds at most 30 decimal places in a Decimal.";
    hinted_problem(code, detail, subject, place, Some(way.to_owned()))
}

/// `problem` with the suggestion that the refused node's place decides, if it does.
pub(super) fn hinted_problem(
    code: &str,
    detail: &str,
    subject: &Ref,
    location: Option<Span>,
    suggestion: Option<String>,
) -> Arc<Blocker> {
    let mut blocker = Blocker::new(
        code,
        detail,
        BlockerSubject::Positioned {
            kind: subject.kind.value().to_owned(),
            position: subject.position,
        },
        location,
    );
    blocker.suggestion = suggestion;
    Arc::new(blocker)
}

/// `problem` over either path's reference (a compiled record's kind is its own text).
pub fn plan_problem(
    code: &str,
    detail: &str,
    subject: &PlanRef,
    location: Option<Span>,
) -> Arc<Blocker> {
    match subject {
        PlanRef::Project(subject) => problem(code, detail, subject, location),
        PlanRef::Compiled(subject) => Arc::new(Blocker::new(
            code,
            detail,
            BlockerSubject::Positioned {
                kind: subject.kind.clone(),
                position: subject.position,
            },
            location,
        )),
    }
}

/// Identity (`is`) equality and hash for an enum of `Arc` variants.
macro_rules! identity_enum {
    ($t:ident { $($v:ident),* }) => {
        impl PartialEq for $t {
            /// Python `is`.
            fn eq(&self, other: &Self) -> bool {
                match (self, other) {
                    $((Self::$v(a), Self::$v(b)) => Arc::ptr_eq(a, b),)*
                    #[allow(unreachable_patterns)]
                    _ => false,
                }
            }
        }
        impl Eq for $t {}
        impl std::hash::Hash for $t {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                match self {
                    $(Self::$v(a) => std::ptr::hash(&**a, state),)*
                }
            }
        }
    };
}

/// One generated unit (`SQLJoinQuery.units`, `SQLRowQuery.bodies`, a named producer of
/// `by_definition`, a block target's producer). Python dispatches on `type(unit) is`.
#[derive(Debug, Clone)]
pub enum Unit {
    Row(Arc<RowBody>),
    Result(Arc<resulting::RowResultBody>),
    Join(Arc<joining::JoinBody>),
    Set(Arc<setting::SetBody>),
    Values(Arc<valuing::ValuesBody>),
}
identity_enum!(Unit {
    Row,
    Result,
    Join,
    Set,
    Values
});
impl Unit {
    /// `unit.symbol`: the CTE name, None for the final or an inline body.
    pub fn symbol(&self) -> Option<&Arc<SQLSymbol>> {
        match self {
            Self::Row(u) => u.symbol.as_ref(),
            Self::Result(u) => u.symbol.as_ref(),
            Self::Join(u) => Some(&u.symbol),
            Self::Set(u) => u.symbol.as_ref(),
            Self::Values(u) => u.symbol.as_ref(),
        }
    }
    /// `getattr(unit, "final", False)`: a JOIN unit is never final.
    pub fn r#final(&self) -> bool {
        match self {
            Self::Row(u) => u.r#final,
            Self::Result(u) => u.r#final,
            Self::Join(_) => false,
            Self::Set(u) => u.r#final,
            Self::Values(u) => u.r#final,
        }
    }
    /// `unit.cte_columns`.
    pub fn cte_columns(&self) -> &[Arc<SQLSymbol>] {
        match self {
            Self::Row(u) => &u.cte_columns,
            Self::Result(u) => &u.cte_columns,
            Self::Join(u) => &u.cte_columns,
            Self::Set(u) => &u.cte_columns,
            Self::Values(u) => &u.cte_columns,
        }
    }
    /// `unit.index`.
    pub fn index(&self) -> i64 {
        match self {
            Self::Row(u) => u.index,
            Self::Result(u) => u.index,
            Self::Join(u) => u.index,
            Self::Set(u) => u.index,
            Self::Values(u) => u.index,
        }
    }
    /// The ref naming this unit (`unit.join.ref` for a JOIN unit, else `unit.block.ref`).
    pub fn block_ref(&self) -> PlanRef {
        match self {
            // A stage of first tests stands beside the stage of their filter.
            Self::Row(u) => match (&u.scan, &u.predicate) {
                (Scan::Input(_), Some(predicate)) => predicate.expression.clone(),
                _ => u.block.r#ref(),
            },
            Self::Result(u) => u.boundaries[0].r#ref(),
            Self::Join(u) => u.join.r#ref(),
            Self::Set(u) => u.body.r#ref(),
            Self::Values(u) => u.body.r#ref(),
        }
    }

    /// Rendering and verification also accept unverified units. An empty
    /// result boundary list cannot name a producer.
    pub(crate) fn checked_block_ref(&self) -> Option<PlanRef> {
        match self {
            Self::Result(u) => Some(u.boundaries.first()?.r#ref()),
            _ => Some(self.block_ref()),
        }
    }
}

/// What a read relation scans (`SQLBlockTarget.producer`, `JoinInput.producer`,
/// `SetOperandBody.producer`): a generated unit, a bound source table, or Unnest rows.
#[derive(Debug, Clone)]
pub enum Producer {
    Unit(Unit),
    Source(Arc<BoundSource>),
    Unnest(Arc<unnesting::UnnestRows>),
}
impl PartialEq for Producer {
    /// Python `is`.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Unit(a), Self::Unit(b)) => a == b,
            (Self::Source(a), Self::Source(b)) => Arc::ptr_eq(a, b),
            (Self::Unnest(a), Self::Unnest(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Eq for Producer {}

/// `RowBody.scan` (and a result body's `RowResultUse`).
#[derive(Debug, Clone)]
pub enum Scan {
    Source(Arc<RowScan>),
    Named(Arc<RowNamedUse>),
    Stage(Arc<RowStageUse>),
    Join(Arc<RowJoinUse>),
    Result(Arc<resulting::RowResultUse>),
    /// The left input of an asof JOIN, as the JOIN reads it, in the stage of its first tests
    /// (`project_sql_emission_first`).
    Input(Arc<joining::JoinInput>),
}
identity_enum!(Scan {
    Source,
    Named,
    Stage,
    Join,
    Result,
    Input
});
impl Scan {
    /// `scan.symbol`: the body's own row alias.
    pub fn symbol(&self) -> &Arc<SQLSymbol> {
        match self {
            Self::Source(s) => &s.symbol,
            Self::Named(s) => &s.symbol,
            Self::Stage(s) => &s.symbol,
            Self::Join(s) => &s.symbol,
            Self::Result(s) => &s.symbol,
            Self::Input(s) => &s.symbol,
        }
    }
    /// `RowBody::tested_not_none` of the stage that this scan reads.
    pub(crate) fn tested_not_none(&self, ast: &Ast, read: &StageColumn) -> bool {
        matches!(self, Self::Stage(stage) if stage.body.tested_not_none(ast, read))
    }
}

impl RowBody {
    /// Whether the query's own WHERE proves that this body's output `read` is never None: one of
    /// its top-level `and` tests is `is not None` on the field that `read` copies. The test and
    /// either field may be a `let` name. It ends at the query's first input, so no other query's
    /// test counts.
    pub(crate) fn tested_not_none(&self, ast: &Ast, read: &StageColumn) -> bool {
        let (mut body, mut read) = (self, read);
        // Outputs of `body` that are True, or not None, in every row that the WHERE keeps.
        let (mut held, mut present) = (Vec::<&StageColumn>::new(), Vec::<&StageColumn>::new());
        loop {
            let output = |read: &StageColumn| {
                (body.columns.iter()).find(|column| column.column().name == read.name)
            };
            let Some(input) = output(read).and_then(RowColumn::copied) else {
                return false;
            };
            let mut tests: Vec<&RowValue> = (body.predicate.iter())
                .filter(|_| body.block.kind().value() == "where")
                .map(|predicate| &predicate.value)
                .collect();
            let mut below = Vec::new();
            present = (present.into_iter())
                .filter_map(|tested| output(tested).and_then(RowColumn::copied))
                .collect();
            for test in held {
                match output(test) {
                    Some(RowColumn::Value(column)) => tests.push(&column.value),
                    column => below.extend(column.and_then(RowColumn::copied)),
                }
            }
            while let Some(test) = tests.pop() {
                match test {
                    RowValue::SQLStageReference(test) => below.push(&*test.column),
                    RowValue::SQLOperation(test)
                        if test.kind == "logical" && test.original.operator(ast) == Some("and") =>
                    {
                        tests.extend(&test.operands);
                    }
                    RowValue::SQLOperation(test)
                        if test.kind == "null_test" && test.original.negated(ast) =>
                    {
                        if let [RowValue::SQLStageReference(tested)] = &test.operands[..] {
                            present.push(&tested.column);
                        }
                    }
                    _ => {}
                }
            }
            if (present.iter())
                .any(|tested| tested.name == input.name && tested.terminal == input.terminal)
            {
                return true;
            }
            // Each column once: a `let` that reads another twice must not double the walk.
            let mut seen = HashSet::new();
            below.retain(|test| seen.insert(&test.name));
            let first = match &body.scan {
                Scan::Stage(stage) => {
                    (body, read, held) = (&stage.body, input, below);
                    continue;
                }
                Scan::Join(scan) => scan.body.first_tests(),
                _ => None,
            };
            // The tests that an asof JOIN has before it, in the columns that it reads from them.
            let Some((first, join)) = first else {
                return false;
            };
            let through = |read: &StageColumn| {
                (join.columns.iter()).find_map(|column| match column {
                    joining::JoinOutput::Column(c) if c.label == read.name => Some(&*c.read),
                    _ => None,
                })
            };
            let Some(input) = through(input) else {
                return false;
            };
            present = present.into_iter().filter_map(through).collect();
            held = below.into_iter().filter_map(through).collect();
            (body, read) = (first, input);
        }
    }
}

/// One column of a stage body (`RowBody.columns`), dispatched by `type(column) is`.
#[derive(Debug, Clone)]
pub enum RowColumn {
    Carry(Arc<RowCarryColumn>),
    Value(Arc<RowValueColumn>),
    AggregateKey(Arc<grouping::AggregateKeyColumn>),
    AggregateProjection(Arc<grouping::AggregateProjectionColumn>),
    AggregateValue(Arc<grouping::AggregateValueColumn>),
    Window(Arc<windowing::WindowColumn>),
    WindowProjection(Arc<windowing::WindowProjectionColumn>),
    Collect(Arc<collecting::CollectColumn>),
    ResultGroup(Arc<resulting::ResultGroupColumn>),
}
identity_enum!(RowColumn {
    Carry,
    Value,
    AggregateKey,
    AggregateProjection,
    AggregateValue,
    Window,
    WindowProjection,
    Collect,
    ResultGroup
});

impl RowColumn {
    /// `column.column`: the stage column this output publishes.
    pub fn column(&self) -> &Arc<StageColumn> {
        match self {
            Self::Carry(c) => &c.column,
            Self::Value(c) => &c.column,
            Self::AggregateKey(c) => &c.column,
            Self::AggregateProjection(c) => &c.column,
            Self::AggregateValue(c) => &c.column,
            Self::Window(c) => &c.column,
            Self::WindowProjection(c) => &c.column,
            Self::Collect(c) => &c.column,
            Self::ResultGroup(c) => &c.column,
        }
    }
    /// The scanned column that this output copies, or None for a value of its own.
    pub(crate) fn copied(&self) -> Option<&StageColumn> {
        match self {
            Self::Carry(c) => Some(&c.read),
            Self::Value(c) => match &c.value {
                RowValue::SQLStageReference(read) => Some(&read.column),
                _ => None,
            },
            Self::AggregateKey(c) => Some(&c.read),
            Self::AggregateProjection(c) => Some(&c.read),
            Self::WindowProjection(c) => Some(&c.read),
            _ => None,
        }
    }
}

/// `producer.columns[position].column` of a named producer (IndexError past the end; a JOIN
/// unit is never a named producer).
pub fn unit_column(unit: &Unit, position: usize) -> Arc<StageColumn> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    match unit {
        Unit::Row(u) => u.columns[position].column().clone(),
        Unit::Result(u) => match &u.columns[position] {
            R::ResultColumn(c) => c.column.clone(),
            R::ResultGroupColumn(c) => c.column.clone(),
        },
        Unit::Set(u) => u.columns[position].column.clone(),
        Unit::Values(u) => u.columns[position].column.clone(),
        Unit::Join(_) => panic!("AttributeError: a JOIN unit is not a named producer"),
    }
}

/// The plan item a value column realizes: a projection, a let value or a computed ORDER BY key.
#[derive(Clone)]
pub enum ValueItem {
    Projection(Arc<ProjectSQLProjection>),
    Let(Arc<ProjectSQLLetValue>),
    /// The site of a computed ORDER BY key.
    OrderKey(ProjectSQLSite),
}
impl std::fmt::Debug for ValueItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Projection(_) => "ValueItem::Projection",
            Self::Let(_) => "ValueItem::Let",
            Self::OrderKey(_) => "ValueItem::OrderKey",
        })
    }
}

impl PartialEq for SQLSymbol {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLSymbol {}
impl std::hash::Hash for SQLSymbol {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:58`
pub struct SQLScan {
    pub source: Arc<ProjectSQLSourceBinding>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_contract::BoundSource>,
    pub r#use: Arc<ProjectSQLInputUse>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub binding: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeUse>,
}
impl std::fmt::Debug for SQLScan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SQLScan")
            .field("symbol", &self.symbol)
            .finish_non_exhaustive()
    }
}
impl PartialEq for SQLScan {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLScan {}
impl std::hash::Hash for SQLScan {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:67`
pub struct SQLNamedUse {
    pub cte: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLCTE>,
    pub r#use: Arc<ProjectSQLInputUse>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub binding: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeUse>,
}
impl PartialEq for SQLNamedUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLNamedUse {}
impl std::hash::Hash for SQLNamedUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:75`
pub struct SQLColumn {
    pub ordinal: i64,
    pub scan: crate::py::SQLScanOrSQLNamedUse,
    pub source_field: std::sync::Arc<crate::_project::project_sql_emission_contract::BoundField>,
    pub source_port: Arc<ProjectSQLPort>,
    pub input_port: Arc<ProjectSQLPort>,
    pub export: Arc<ProjectSQLPort>,
    pub projection: Arc<ProjectSQLProjection>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub label: String,
    pub producer: std::sync::Arc<crate::_project::project_sql_emission_scopes::TerminalBinding>,
    pub origin: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLScan>,
}
impl PartialEq for SQLColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLColumn {}
impl std::hash::Hash for SQLColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:90`
pub struct SQLLiteralColumn {
    pub ordinal: i64,
    pub scan: crate::py::SQLScanOrSQLNamedUse,
    pub export: Arc<ProjectSQLPort>,
    pub projection: Arc<ProjectSQLProjection>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub label: String,
    pub origin:
        std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::LiteralOrigin>,
    pub value: Option<pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary>,
    pub producer:
        Option<std::sync::Arc<crate::_project::project_sql_emission_scopes::TerminalBinding>>,
}
impl PartialEq for SQLLiteralColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLLiteralColumn {}
impl std::hash::Hash for SQLLiteralColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:103`
pub struct SQLSelect {
    pub request: std::sync::Arc<crate::_project::project_sql_emission_contract::PreparedEmission>,
    pub scan: crate::py::SQLScanOrSQLNamedUse,
    pub columns: Vec<crate::py::SQLColumnOrSQLLiteralColumn>,
    pub definition: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    pub ctes: Vec<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLCTE>>,
    /// `written_select` of this one, which the statement writes.
    pub written: std::sync::OnceLock<Arc<SQLSelect>>,
}
impl SQLSelect {
    /// The SELECT that the statement of `select` writes.
    pub fn written(select: &Arc<Self>) -> &Arc<Self> {
        (select.written).get_or_init(|| super::project_sql_emission_unread::written_select(select))
    }
}
impl PartialEq for SQLSelect {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLSelect {}
impl std::hash::Hash for SQLSelect {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:112`
pub struct SQLCTE {
    pub definition: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub columns: Vec<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>>,
    pub body: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSelect>,
}
impl PartialEq for SQLCTE {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLCTE {}
impl std::hash::Hash for SQLCTE {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:120`
pub struct OriginalRequirement {
    /// The report entry; on the compiled path the compiled report's.
    pub entry: OrCompiled<
        ProjectSQLDemandEntry,
        pietto_plan::_project::project_sql_plan_requirements::CompiledDemandEntry,
    >,
    pub rule: String,
}
impl std::fmt::Debug for OriginalRequirement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OriginalRequirement")
            .field(
                "entry",
                &match &self.entry {
                    OrCompiled::Project(entry) => entry.position,
                    OrCompiled::Compiled(entry) => entry.position,
                },
            )
            .field("rule", &self.rule)
            .finish()
    }
}
impl PartialEq for OriginalRequirement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for OriginalRequirement {}
impl std::hash::Hash for OriginalRequirement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:126`
#[derive(Debug)]
pub struct GeneratedRequirement {
    pub kind: String,
    pub subject: Subject,
    pub rule: String,
    pub premises: Vec<Arc<Premise>>,
    pub evidence: Vec<String>,
}
impl GeneratedRequirement {
    /// `GeneratedRequirement(kind, subject, rule, premises)` (no evidence).
    pub fn new(
        kind: &str,
        subject: impl Into<Subject>,
        rule: &str,
        premises: Vec<Arc<Premise>>,
    ) -> Self {
        Self {
            kind: kind.to_owned(),
            subject: subject.into(),
            rule: rule.to_owned(),
            premises,
            evidence: Vec::new(),
        }
    }
    /// The same requirement with its evidence tokens.
    fn with_evidence(mut self, evidence: Vec<String>) -> Self {
        self.evidence = evidence;
        self
    }
}

/// A generated requirement's subject (Python `object`), compared by `is`: mostly a plan
/// object's ref; a scanned relation, field, body or query for the structural kinds.
#[derive(Clone)]
pub enum Subject {
    /// Python None (`join.on` or `unit.sentinel` when unset).
    None,
    Ref(PlanRef),
    /// A source read inline by a block read (`target`).
    Target(Arc<rows::SQLBlockTarget>),
    /// A scanned source relation (`scan_requirements`' producer).
    Source(Arc<BoundSource>),
    Field(Arc<BoundField>),
    Unit(Unit),
    Lateral(Arc<collecting::CollectLateral>),
    /// A Collect's DISTINCT ordinal wrapper.
    Symbol(Arc<SQLSymbol>),
    Input(Arc<joining::JoinInput>),
    Scan(Arc<RowScan>),
    Query(crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery),
    SQLScan(Arc<SQLScan>),
    Column(Arc<SQLColumn>),
}
impl PartialEq for Subject {
    /// Python `is`.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Ref(a), Self::Ref(b)) => a == b,
            (Self::Target(a), Self::Target(b)) => Arc::ptr_eq(a, b),
            (Self::Source(a), Self::Source(b)) => Arc::ptr_eq(a, b),
            (Self::Field(a), Self::Field(b)) => Arc::ptr_eq(a, b),
            (Self::Unit(a), Self::Unit(b)) => a == b,
            (Self::Lateral(a), Self::Lateral(b)) => Arc::ptr_eq(a, b),
            (Self::Symbol(a), Self::Symbol(b)) => Arc::ptr_eq(a, b),
            (Self::Input(a), Self::Input(b)) => Arc::ptr_eq(a, b),
            (Self::Scan(a), Self::Scan(b)) => Arc::ptr_eq(a, b),
            (Self::Query(a), Self::Query(b)) => a == b,
            (Self::SQLScan(a), Self::SQLScan(b)) => Arc::ptr_eq(a, b),
            (Self::Column(a), Self::Column(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Eq for Subject {}
impl std::fmt::Debug for Subject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ref(r) => write!(f, "Subject::Ref({r:?})"),
            Self::None => f.write_str("Subject::None"),
            Self::Target(_) => f.write_str("Subject::Target"),
            Self::Source(_) => f.write_str("Subject::Source"),
            Self::Field(_) => f.write_str("Subject::Field"),
            Self::Unit(_) => f.write_str("Subject::Unit"),
            Self::Lateral(_) => f.write_str("Subject::Lateral"),
            Self::Symbol(_) => f.write_str("Subject::Symbol"),
            Self::Input(_) => f.write_str("Subject::Input"),
            Self::Scan(_) => f.write_str("Subject::Scan"),
            Self::Query(_) => f.write_str("Subject::Query"),
            Self::SQLScan(_) => f.write_str("Subject::SQLScan"),
            Self::Column(_) => f.write_str("Subject::Column"),
        }
    }
}
impl Subject {
    /// The project plan ref this subject is, if any (`_ref(item.subject)` of a named kind).
    pub fn project_ref(&self) -> Option<&Arc<Ref>> {
        match self {
            Self::Ref(PlanRef::Project(r)) => Some(r),
            _ => None,
        }
    }
}
impl From<&Arc<Ref>> for Subject {
    fn from(r: &Arc<Ref>) -> Self {
        Self::Ref(PlanRef::Project(r.clone()))
    }
}
impl From<&PlanRef> for Subject {
    fn from(r: &PlanRef) -> Self {
        Self::Ref(r.clone())
    }
}
impl From<OriginalRef> for Subject {
    fn from(r: OriginalRef) -> Self {
        Self::Ref(match r {
            OriginalRef::Project(r) => PlanRef::Project(r),
            OriginalRef::Compiled(r) => PlanRef::Compiled(r),
        })
    }
}
impl From<Option<&Arc<Ref>>> for Subject {
    fn from(r: Option<&Arc<Ref>>) -> Self {
        r.map_or(Self::None, Self::from)
    }
}
impl PartialEq for GeneratedRequirement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GeneratedRequirement {}
impl std::hash::Hash for GeneratedRequirement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:137`
pub fn projection_chain_shape(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    let named: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| !grouping::is_source_definition(d))
        .collect();
    !named.is_empty()
        && plan.sources.len() == 1
        && plan.blocks.len() == named.len()
        && named.len() == plan.input_uses.len()
        && plan.blocks.iter().all(|block| {
            block
                .operators
                .iter()
                .map(grouping::operator_kind)
                .eq(["relation_input", "final_projection"])
        })
        && named.iter().all(|d| {
            plan.blocks
                .iter()
                .filter(|b| Arc::ptr_eq(&b.definition, &d.r#ref))
                .count()
                == 1
                && plan
                    .input_uses
                    .iter()
                    .filter(|u| Arc::ptr_eq(&u.consumer, &d.r#ref))
                    .count()
                    == 1
                && !d.exports.is_empty()
        })
        && plan.projections.len() == plan.all_exports.len()
        && plan.all_exports.len() == plan.expression_sites.len()
        && plan.expressions.iter().all(|e| {
            matches!(
                e,
                E::ProjectSQLReference(_)
                    | E::ProjectSQLLiteral(_)
                    | E::ProjectSQLBoundLiteral(_)
                    | E::ProjectSQLUnary(_)
            )
        })
        && plan.projections.iter().all(|p| {
            matches!(
                plan.expressions.get(p.expression.position as usize),
                Some(E::ProjectSQLReference(_))
            ) || original_chain_found(ast, plan, &p.expression)
        })
        && plan.let_values.is_empty()
        && plan.filters.is_empty()
        && plan.joins.is_empty()
        && plan.aggregations.is_empty()
        && plan.windows.is_empty()
        && plan.distincts.is_empty()
        && plan.orders.is_empty()
        && plan.result_limits.is_empty()
        && plan.set_bodies.is_empty()
        && plan.collects.is_empty()
}

/// `parameters.original_chain(plan, reference) is not None`: a chain of `+`/`-` unaries
/// ending at a literal.
/// shortcut: a copy of plan's `original_chain` reduced to its None test; call plan's once
/// lane plan1 ports it with typed arguments.
fn original_chain_found(ast: &Ast, plan: &ProjectSQLPlan, reference: &Arc<Ref>) -> bool {
    let mut reference = reference.clone();
    let mut seen: HashSet<Arc<Ref>> = HashSet::new();
    while !seen.contains(&reference) {
        let position = reference.position;
        let Some(expression) = usize::try_from(position)
            .ok()
            .and_then(|p| plan.expressions.get(p))
        else {
            return false;
        };
        if !Arc::ptr_eq(expression.r#ref(), &reference) {
            return false;
        }
        seen.insert(reference.clone());
        match expression {
            E::ProjectSQLUnary(unary) => {
                if !matches!(ast.get(unary.expression).operator.as_str(), "+" | "-") {
                    return false;
                }
                reference = unary.operand.clone();
            }
            E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_) => return true,
            _ => return false,
        }
    }
    false
}

/// A source declaration: a scan's `realization.owner` (`BoundSource.owner`) on either path.
pub type Owner = OrCompiled<
    ProjectDeclarationOccurrence,
    pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence,
>;

/// What the requirement walk reads of its request: a project request, or `_emit_compiled`'s
/// (`row_generated_requirements(request, query)` takes either).
pub trait EmissionRequest {
    fn family(&self) -> &str;
    fn premises(&self) -> &[Arc<Premise>];
    /// `applicable_premises(request, owner, field)`: Python's `type(request)` dispatch.
    fn applicable_premises(&self, owner: &Owner, field: Option<&BoundField>) -> Vec<Arc<Premise>>;
}
impl<R: EmissionRequest + ?Sized> EmissionRequest for Arc<R> {
    fn family(&self) -> &str {
        (**self).family()
    }
    fn premises(&self) -> &[Arc<Premise>] {
        (**self).premises()
    }
    fn applicable_premises(&self, owner: &Owner, field: Option<&BoundField>) -> Vec<Arc<Premise>> {
        (**self).applicable_premises(owner, field)
    }
}
impl EmissionRequest for PreparedEmission {
    fn family(&self) -> &str {
        &self.family
    }
    fn premises(&self) -> &[Arc<Premise>] {
        &self.premises
    }
    /// The project path: the field's expression-site premises come from the plan's
    /// reference source ports.
    fn applicable_premises(&self, owner: &Owner, field: Option<&BoundField>) -> Vec<Arc<Premise>> {
        let request = self;
        let Some(owner) = owner.as_project() else {
            // A project request's sources name project declarations only.
            panic!("a compiled owner in a project request");
        };
        // Most requests have no premise about an expression: none then asks where the field is read.
        let asked = (request.premises.iter()).any(
            |p| matches!(&p.scope, PremiseScope::Expression(scope, _) if Arc::ptr_eq(scope, owner)),
        );
        let sites: Vec<ProjectSQLSite> = match field.filter(|_| asked) {
            None => Vec::new(),
            Some(field) => {
                let plan = request
                    .plan()
                    .expect("a prepared emission has a concrete plan");
                crate::_project::project_sql_emission_scopes::reference_source_ports(&plan)
                    .values()
                    .filter(|(_, source_port)| Arc::ptr_eq(&source_port.field, &field.field))
                    .map(|(expression, _)| expression.site())
                    .collect()
            }
        };
        request
            .premises
            .iter()
            .filter(|p| match &p.scope {
                PremiseScope::Statement => true,
                PremiseScope::Source(scope) => Arc::ptr_eq(scope, owner),
                PremiseScope::Expression(scope, site) => {
                    Arc::ptr_eq(scope, owner)
                        && sites.iter().any(|s| Arc::ptr_eq(s.r#ref(), site.r#ref()))
                }
                // The project path's premises name project owners only.
                PremiseScope::CompiledSource(_) | PremiseScope::CompiledExpression(..) => false,
            })
            .cloned()
            .collect()
    }
}
impl EmissionRequest for crate::_project::project_sql_emission_contract::CompiledPreparedEmission {
    fn family(&self) -> &str {
        &self.family
    }
    fn premises(&self) -> &[Arc<Premise>] {
        &self.premises
    }
    /// py line 194: the compiled path. A field's premises are the expression contexts over the
    /// field records of the same ordinal in the request's source that owns `field`.
    fn applicable_premises(&self, owner: &Owner, field: Option<&BoundField>) -> Vec<Arc<Premise>> {
        use pietto_project_base::_project::project_compiled_schema::Value as V;
        let OrCompiled::Compiled(owner) = owner else {
            panic!("a project owner in a compiled request");
        };
        let plan = &self.verification.plan;
        let records = &plan.ir.completed.root.records;
        let asked = (self.premises.iter()).any(|p| {
            matches!(&p.scope, PremiseScope::CompiledExpression(scope, _) if Arc::ptr_eq(scope, owner))
        });
        let contexts: Vec<
            &Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
        > = match field.filter(|_| asked) {
            None => Vec::new(),
            Some(field) => {
                let owns = |position: i64| {
                    self.sources.iter().any(|source| {
                        matches!(&source.owner, OrCompiled::Compiled(o) if Arc::ptr_eq(o, owner))
                            && source.fields.iter().any(|f| std::ptr::eq(&**f, field))
                            && source.position == position
                    })
                };
                let fields: Vec<&pietto_project_base::_project::project_compiled_schema::Address> =
                        (records.iter())
                            .filter(|(address, record)| {
                                address.kind == "field"
                                    && matches!(record.get("ordinal"), Ok(V::Int(o)) if *o == field.ordinal)
                                    && matches!(record.get("source"), Ok(V::Address(s)) if owns(s.position))
                            })
                            .map(|(address, _)| &**address)
                            .collect();
                (records.iter())
                        .filter(|(address, record)| {
                            address.kind == "expression_context"
                                && matches!(record.get("fields"), Ok(V::Tuple(items))
                                    if items.iter().any(|a| matches!(a, V::Address(a) if fields.contains(&a))))
                        })
                        .map(|(address, _)| &plan.references[&**address])
                        .collect()
            }
        };
        (self.premises.iter())
            .filter(|p| match &p.scope {
                PremiseScope::Statement => true,
                PremiseScope::CompiledSource(scope) => Arc::ptr_eq(scope, owner),
                PremiseScope::CompiledExpression(scope, context) => {
                    field.is_some()
                        && Arc::ptr_eq(scope, owner)
                        && contexts.iter().any(|c| Arc::ptr_eq(c, context))
                }
                PremiseScope::Source(_) | PremiseScope::Expression(..) => false,
            })
            .cloned()
            .collect()
    }
}

/// py: `_project/project_sql_emission_ast.py:191`
/// The premises a scan of `owner` (and its `field`) reads: every statement premise, the
/// source's own, and the field's expression-site premises, in request order.
pub fn applicable_premises<R: EmissionRequest + ?Sized>(
    request: &R,
    owner: &Owner,
    field: Option<&BoundField>,
) -> Vec<Arc<Premise>> {
    request.applicable_premises(owner, field)
}

/// Statement premises whose key is in `keys`, in request order.
fn statement_premises<R: EmissionRequest + ?Sized>(
    request: &R,
    keys: &[&str],
) -> Vec<Arc<Premise>> {
    request
        .premises()
        .iter()
        .filter(|p| matches!(p.scope, PremiseScope::Statement) && keys.contains(&p.key.as_str()))
        .cloned()
        .collect()
}

/// py: `_project/project_sql_emission_ast.py:254`
/// The statement's resource limits: the defaults, each lowered by a statement
/// `resource_limits` premise (`json.loads(premise.value)`, a dict of ints).
pub fn resource_limits(
    request: &crate::_project::project_sql_emission_contract::PreparedEmission,
) -> ResourceLimits {
    resource_limits_of(&request.family, &request.premises)
}

pub use crate::_project::project_sql_emission_contract::ResourceLimits;

/// The PostgreSQL and MySQL routes share their parameter cap.
pub fn resource_limits_of(family: &str, premises: &[Arc<Premise>]) -> ResourceLimits {
    ResourceLimits::for_server(family).bound(premises)
}

/// py: `_project/project_sql_emission_ast.py:269`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn representation_problem(
    ast: &Ast,
    field: &BoundField,
    family: &str,
) -> Option<(String, String)> {
    let value = retained_json(&field.representation);
    check_representation(ast, field, family, value.as_ref())
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn check_representation(
    ast: &Ast,
    field: &BoundField,
    family: &str,
    value: Option<&pyvalue::json::Value>,
) -> Option<(String, String)> {
    use pietto_project_core::_project::model::ProjectRowFieldNullability;
    let problem = |code: &str, detail: &str| Some((code.to_owned(), detail.to_owned()));
    let Some(value) = value else {
        return problem("PIE-B1002", "contract_storage_mismatch");
    };
    let Some(project_field) = field.field.as_project() else {
        return problem("PIE-B1004", "logical_type_missing");
    };
    let evidence = &project_field.evidence;
    let logical = &evidence.resolved_type;
    let Some(definition) = evidence.field_def else {
        return problem("PIE-B1004", "logical_type_missing");
    };
    let declared = ast.get(definition).type_expr;
    match &field.resolution {
        Some(resolution)
            if resolution.reference.type_expr == declared
                && resolution.canonical_kind == logical.kind
                && resolution.canonical_name == logical.name => {}
        _ => return problem("PIE-B1004", "logical_type_missing"),
    }
    let Some(tag) = enums::field_tag(logical) else {
        return problem("PIE-B1003", "field_storage_not_admitted");
    };
    if matches!(tag, "Timestamp" | "UUID")
        && !matches!(
            crate::_project::project_scalar_meaning::_source_entry(
                field.scalar_meaning.as_deref(),
                project_field,
            ),
            Ok(Some(_))
        )
    {
        return problem("PIE-B1004", "field_meaning_missing");
    }
    let nullability = match project_field.effective_nullability {
        ProjectRowFieldNullability::NonNull => crate::py::BoolOrStr::Bool(false),
        ProjectRowFieldNullability::Nullable => crate::py::BoolOrStr::Bool(true),
        ProjectRowFieldNullability::Unknown => crate::py::BoolOrStr::Str("unknown".to_owned()),
    };
    let digits = field.decimal.as_ref().map(|d| (d.precision, d.scale));
    let found = resolved_representation_problem(tag, &nullability, value, family, digits);
    if found.is_none() && !enums::states(ast, field.enumeration, value) {
        return problem("PIE-B1001", "enum_labels_mismatch");
    }
    found
}

/// py: `_project/project_sql_emission_ast.py:305`
/// Existing target representation law after resolved logical admission (`value` a
/// contract-validated representation object).
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn resolved_representation_problem(
    tag: &str,
    nullability: &crate::py::BoolOrStr,
    value: &pyvalue::json::Value,
    family: &str,
    decimal: Option<(i64, i64)>,
) -> Option<(String, String)> {
    use pyvalue::json::Value as V;
    let problem = |code: &str, detail: &str| Some((code.to_owned(), detail.to_owned()));
    let mismatch = || problem("PIE-B1002", "contract_storage_mismatch");
    let Some((storage, nullable, domain)) = rows::representation_parts(value) else {
        return mismatch();
    };
    if nullable != *nullability {
        return problem("PIE-B1002", "contract_nullability_mismatch");
    }
    let Some(kind) = storage
        .get("kind")
        .and_then(crate::_project::project_sql_emission_contract::str_of)
    else {
        return mismatch();
    };
    let is = |key: &str, expected: &str| domain.get(key).is_some_and(|v| rows::str_is(v, expected));
    let prefix = if family == "postgres" { "pg_" } else { "my_" };
    let mut valid = kind.starts_with(prefix);
    // shortcut: `int(x)` of an int or a canonical decimal string within i128; an unparsable
    // bound counts as out of range (the contract writes only canonical decimal strings).
    let int = |value: &V| -> Option<i128> {
        match value {
            V::Int(n) => n.decimal_unlimited().parse().ok(),
            V::Str(s) => s.as_str()?.trim().parse().ok(),
            V::Bool(b) => Some(i128::from(*b)),
            _ => None,
        }
    };
    let exact = |dict: &rows::Dict, pairs: &[(&str, V)]| {
        rows::dict_eq(
            dict,
            &pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
        )
    };
    let s = |text: &str| rows::str_value(text);
    // A column may keep fewer decimal places of the seconds than a value has.
    let timed = |kind: &str| {
        let places = (storage.get("fractional_seconds").and_then(rows::int_of))
            .filter(|places| (0..=6).contains(places));
        let places = rows::int_value(places.unwrap_or(6));
        [("kind", s(kind)), ("fractional_seconds", places)]
    };
    match tag {
        "Int" => {
            let range = rows::stored_range(&storage).filter(|_| kind != "my_signed_int");
            valid = valid
                && is("kind", "int_range")
                && match (
                    range,
                    domain.get("min").and_then(int),
                    domain.get("max").and_then(int),
                ) {
                    (Some((least, most)), Some(min), Some(max)) => {
                        i128::from(least) <= min && min <= max && max <= i128::from(most)
                    }
                    _ => false,
                };
        }
        "Bool" => {
            valid = valid && matches!(kind, "pg_bool" | "my_bool01") && is("kind", "bool01");
        }
        "Text" => {
            valid = valid
                && matches!(
                    kind,
                    "pg_text" | "pg_varchar" | "pg_char" | "my_varchar" | "my_char" | "my_text"
                )
                && is("kind", "text");
            if valid {
                valid = rows::declared_text(family, &domain);
                valid = valid
                    && match (kind, domain.get("max_characters"), storage.get("length")) {
                        ("pg_text", ..) | ("pg_varchar", _, Some(V::Null)) => true,
                        (_, Some(V::Int(maximum)), Some(V::Int(length))) => {
                            let within = |limit: i64| *length <= pyvalue::PyInt::from(limit);
                            maximum <= length
                                && match kind {
                                    "my_varchar" => within(16383),
                                    "my_char" => within(255),
                                    // The bytes that TINYTEXT, TEXT, MEDIUMTEXT and LONGTEXT hold.
                                    "my_text" => [8, 16, 24, 32].iter().any(|bits| {
                                        *length == pyvalue::PyInt::from((1i64 << bits) - 1)
                                    }),
                                    _ => within(10_485_760),
                                }
                        }
                        _ => false,
                    };
            }
        }
        "Decimal" => {
            let Some(pair) = decimal else {
                return problem("PIE-B1004", "decimal_parameters_missing");
            };
            valid = valid && matches!(kind, "pg_numeric" | "my_decimal") && is("kind", "decimal");
            if valid {
                let open = rows::open_digits(&storage);
                valid = [("precision", pair.0), ("scale", pair.1)].into_iter().all(
                    |(key, expected)| {
                        let is = |part: &rows::Dict| {
                            (part.get(key))
                                .is_some_and(|v| rows::py_eq(&rows::int_value(expected), v))
                        };
                        is(&domain) && (open || is(&storage))
                    },
                ) && rows::decimal_fits_target(family, pair.0, pair.1);
            }
        }
        "Timestamp" => {
            let storage_kind = if family == "postgres" {
                "pg_timestamp"
            } else {
                "my_datetime"
            };
            valid = valid
                && exact(&storage, &timed(storage_kind))
                && exact(&domain, &[("kind", s("timestamp"))]);
        }
        "Instant" => {
            // UTC: `row_domain_matches` promises it of a DATETIME, the session's time zone of a
            // TIMESTAMP.
            let kinds: &[&str] = if family == "postgres" {
                &["pg_timestamptz"]
            } else {
                &["my_datetime", "my_timestamp"]
            };
            valid = valid
                && kinds.contains(&kind)
                && exact(&storage, &timed(kind))
                && exact(&domain, &[("kind", s("instant"))]);
        }
        "Bytes" | "Json" => {
            valid = valid
                && rows::extended_expressions(family)
                && rows::document_or_bytes_carrier(family, tag, &storage, &domain);
        }
        "UUID" => {
            let storage_kind = if family == "postgres" {
                "pg_uuid"
            } else {
                "my_uuid_bytes"
            };
            valid = valid
                && exact(&storage, &[("kind", s(storage_kind))])
                && exact(
                    &domain,
                    &[("kind", s("uuid")), ("encoding", s("standard_bytes"))],
                );
        }
        "Date" => {
            // The proleptic Gregorian civil range 1000-01-01..9999-12-31 without a time zone;
            // `row_domain_matches` excludes every other target value.
            let storage_kind = if family == "postgres" {
                "pg_date"
            } else {
                "my_date"
            };
            valid = valid
                && exact(&storage, &[("kind", s(storage_kind))])
                && exact(&domain, &[("kind", s("date"))]);
        }
        "Float" => {
            valid =
                valid && matches!(kind, "pg_float8" | "my_double") && is("kind", "finite_float");
        }
        enums::TAG => valid = valid && matches!(kind, "pg_enum" | "my_enum") && is("kind", "enum"),
        _ => return problem("PIE-B1003", "field_storage_not_admitted"),
    }
    if valid { None } else { mismatch() }
}

/// py: `_project/project_sql_emission_ast.py:406`
pub const PREMISE_VALUES: &[(&str, &[(&str, &str)])] = &[
    (
        "client_encoding",
        &[("postgres", "UTF8"), ("mysql", "utf8mb4")],
    ),
    (
        "identifier_case",
        &[
            ("postgres", "quoted_exact"),
            ("mysql", "lower_case_table_names=0"),
        ],
    ),
    (
        "operator_environment",
        &[("postgres", "builtin_only"), ("mysql", "builtin_only")],
    ),
    (
        "parameter_protocol",
        &[
            ("postgres", "postgres_extended"),
            ("mysql", "mysql_prepared"),
        ],
    ),
    // MySQL reads a TIMESTAMP in the session's time zone.
    ("session_time_zone", &[("mysql", "+00:00")]),
];

/// The premises that each source declares `true`, with the detail of a missing one.
pub const SOURCE_PREMISES: &[(&str, &str)] = &[
    ("row_domain_matches", "row_domain_premise_missing"),
    ("read_only_object", "read_only_premise_missing"),
];

/// py: `_project/project_sql_emission_ast.py:417`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn operator_premise_problems(
    premises: &[Arc<Premise>],
    family: &str,
    parameterized: bool,
) -> Vec<(String, String)> {
    let keys: &[&str] = if parameterized {
        &["operator_environment", "parameter_protocol"]
    } else {
        &["operator_environment"]
    };
    let mut result = Vec::new();
    for key in keys {
        let found: Vec<&Arc<Premise>> = premises
            .iter()
            .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == *key)
            .collect();
        if found.is_empty() {
            result.push(("PIE-B1004".to_owned(), format!("{key}_premise_missing")));
        } else if found
            .iter()
            .any(|p| !premise_value_is(p, premise_value(key, family)))
        {
            result.push(("PIE-B1005".to_owned(), format!("{key}_premise_mismatch")));
        }
    }
    result
}

/// `PREMISE_VALUES[key].get(family)`.
fn premise_value(key: &str, family: &str) -> Option<&'static str> {
    PREMISE_VALUES
        .iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, values)| values.iter().find(|(f, _)| *f == family))
        .map(|(_, value)| *value)
}

/// Malformed retained bytes cannot prove a premise, even for a JSON null expectation.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn premise_value_is(premise: &Premise, expected: Option<&str>) -> bool {
    retained_json(&premise.value).is_some_and(|value| match expected {
        Some(text) => rows::str_is(&value, text),
        None => matches!(value, pyvalue::json::Value::Null),
    })
}

/// py: `_project/project_sql_emission_ast.py:430`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn naming_premise_problems(premises: &[Arc<Premise>], family: &str) -> Vec<(String, String)> {
    let names: Vec<&Arc<Premise>> = premises
        .iter()
        .filter(|p| p.key == "identifier_case")
        .collect();
    let expected = premise_value("identifier_case", family);
    if names.is_empty() {
        vec![(
            "PIE-B1004".to_owned(),
            "identifier_case_premise_missing".to_owned(),
        )]
    } else if names.iter().any(|p| !premise_value_is(p, expected)) {
        vec![(
            "PIE-B1005".to_owned(),
            "identifier_case_premise_mismatch".to_owned(),
        )]
    } else {
        Vec::new()
    }
}

/// py: `_project/project_sql_emission_ast.py:441`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn source_premise_problems(premises: &[Arc<Premise>], family: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    for (key, detail) in SOURCE_PREMISES {
        let mut values = premises.iter().filter(|p| p.key == *key).peekable();
        if values.peek().is_none() || values.any(|p| p.value != b"true") {
            result.push(("PIE-B1001".to_owned(), (*detail).to_owned()));
        }
    }
    if family != "postgres" && premises.iter().any(|p| p.key == ROW_SECURITY) {
        result.push(("PIE-B1003".to_owned(), "premise_not_admitted".to_owned()));
    }
    let clients: Vec<&Arc<Premise>> = premises
        .iter()
        .filter(|p| p.key == "client_encoding")
        .collect();
    if clients.is_empty() {
        result.push((
            "PIE-B1004".to_owned(),
            "client_encoding_premise_missing".to_owned(),
        ));
    } else if clients
        .iter()
        .any(|p| !premise_value_is(p, premise_value("client_encoding", family)))
    {
        result.push((
            "PIE-B1005".to_owned(),
            "client_encoding_premise_mismatch".to_owned(),
        ));
    }
    result
}

/// py: `_project/project_sql_emission_ast.py:458`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn field_premise_problems(
    premises: &[Arc<Premise>],
    representation: &[u8],
) -> Vec<(String, String)> {
    check_field_premises(premises, retained_json(representation).as_ref())
}

#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn check_field_premises(
    premises: &[Arc<Premise>],
    value: Option<&pyvalue::json::Value>,
) -> Vec<(String, String)> {
    use crate::_project::project_sql_emission_contract::get_member;
    let mismatch = || {
        (
            "PIE-B1005".to_owned(),
            "field_domain_premise_mismatch".to_owned(),
        )
    };
    let Some(domain @ pyvalue::json::Value::Object(_)) =
        value.and_then(|v| get_member(v, "domain"))
    else {
        return vec![mismatch()];
    };
    let mut result = Vec::new();
    for premise in premises {
        let expected = if premise.key == "value_domain" {
            Some(domain)
        } else {
            get_member(domain, &premise.key)
        };
        if let Some(expected) = expected.filter(|v| !matches!(v, pyvalue::json::Value::Null))
            && !retained_json(&premise.value).is_some_and(|v| rows::py_eq(&v, expected))
        {
            result.push(mismatch());
        }
    }
    let storage = (value.and_then(|v| get_member(v, "storage")))
        .and_then(|storage| get_member(storage, "kind"));
    if storage.is_some_and(|kind| rows::str_is(kind, "my_timestamp")) {
        let mut zones = (premises.iter())
            .filter(|p| p.key == "session_time_zone")
            .peekable();
        let expected = premise_value("session_time_zone", "mysql");
        if zones.peek().is_none() {
            let detail = "session_time_zone_premise_missing";
            result.push(("PIE-B1004".to_owned(), detail.to_owned()));
        } else if zones.any(|p| !premise_value_is(p, expected)) {
            let detail = "session_time_zone_premise_mismatch";
            result.push(("PIE-B1005".to_owned(), detail.to_owned()));
        }
    }
    result
}

/// py: `_project/project_sql_emission_ast.py:468`
/// Every refusal of the statement; a refused MySQL statement or null-safe JOIN cell statement
/// reports main's (rows.as_main_if_refused). Guard preparation (`guarded`, its `verify_scope`
/// over this request: the GuardPort inversion) defers the pending enforcement, so only another
/// blocker refuses a guarded statement.
pub fn emission_blockers(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    guarded: Option<&dyn Fn(&PreparedEmission)>,
) -> Vec<Arc<Blocker>> {
    let _frame = crate::frames::enter("emission_blockers");
    rows::as_main_if_refused(
        request,
        || {
            let mut blockers = _emission_blockers(ast, request, guarded);
            blockers.extend(_variance_key_blockers(ast, request));
            blockers
        },
        |blockers| {
            blockers
                .iter()
                .any(|b| guarded.is_none() || b.detail != "requirement_enforcement_missing")
        },
        |blockers| structure_limited(blockers),
    )
}

/// Whether a refusal is only the contract's limits on a statement not yet written.
pub fn structure_limited(blockers: &[Arc<Blocker>]) -> bool {
    blockers.iter().all(|blocker| {
        matches!(
            blocker.detail.as_str(),
            "generated_structure_limit_exceeded" | "parameter_occurrence_limit_exceeded"
        )
    })
}

/// `(span.path or "", span.line, span.column)`: a source-order key.
fn source_order(span: &Span) -> (pyvalue::PyStr, u32, u32) {
    (
        span.path.as_deref().cloned().unwrap_or_default(),
        span.line,
        span.column,
    )
}

/// The span of an AST node a plan object names.
fn node_span(ast: &Ast, raw: pietto_ast::ast_nodes::NodeId) -> Span {
    ast.node(raw)
        .span()
        .cloned()
        .expect("a plan node names a node with a span")
}

/// Each MySQL key that `grouping::mysql_variance_keys` finds, at its own place in source order.
fn _variance_key_blockers(ast: &Ast, request: &PreparedEmission) -> Vec<Arc<Blocker>> {
    if request.family != "mysql" {
        return Vec::new();
    }
    let plan = request_plan(request);
    let mut items = grouping::mysql_variance_keys(ast, &plan);
    items.sort_by_key(|(_, span)| source_order(span));
    items
        .into_iter()
        .map(|(subject, span)| {
            problem(
                "PIE-B1003",
                "variance_key_not_admitted",
                subject,
                Some(span),
            )
        })
        .collect()
}

/// A blocker of the selected plan or another subject without a kind and position
/// (`plan.scope`, `request.target_request`).
fn plan_blocker(code: &str, detail: &str) -> Arc<Blocker> {
    Arc::new(Blocker::new(code, detail, BlockerSubject::Other, None))
}

/// py: `_project/project_sql_emission_ast.py:509`
pub fn _emission_blockers(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    guarded: Option<&dyn Fn(&PreparedEmission)>,
) -> Vec<Arc<Blocker>> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_ast._emission_blockers",
    );
    let _frame = crate::frames::enter("_emission_blockers");
    use pietto_plan::_project::project_sql_plan_aggregation::Evidence as A;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as S;
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as Site;
    use pietto_plan::py::ProjectValuesRelationOrProjectTableFunctionRelation as Relation;
    if let Some(verify_scope) = guarded {
        verify_scope(request);
    }
    let plan = request_plan(request);
    let family = request.family.as_str();
    let mut result: Vec<Arc<Blocker>> = request.input_blockers.clone();
    let meaning = request.scalar_meaning.as_ref();
    let same_meaning = |held: &Option<Arc<_>>| match (held, meaning) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if meaning.is_some_and(|m| {
        crate::_project::project_scalar_meaning::verify_scalar_meaning(
            ast,
            m,
            &request.verification,
        )
        .is_err()
    }) || request
        .sources
        .iter()
        .flat_map(|source| &source.fields)
        .any(|f| !same_meaning(&f.scalar_meaning))
    {
        return vec![plan_blocker(
            "PIE-B1008",
            "internal_scalar_meaning_correspondence",
        )];
    }
    // D-S06-1: a Collect read or an Unnest the target does not admit is refused at its own
    // read or let, once, in source order, whatever else the statement reads (D-S08-4:
    // PostgreSQL admits a Collect read of the selected table or query; no target admits an
    // Unnest yet). Every later check, the scalar meaning admission included, then sees
    // admitted reads.
    let mut nested: Vec<(Span, Arc<Blocker>)> = Vec::new();
    // Recovery keeps every composition over aggregates refused on MySQL (D77.67, D77.68).
    if !rows::extended_expressions(family) {
        for projection in &plan.projections {
            let fact = match &projection.site {
                Site::ProjectSQLExpressionSite(site) => match &site.evidence {
                    S::Evidence(A::ProjectAggregateCompositionResultFact(fact)) => Some(fact),
                    _ => None,
                },
                Site::ProjectSQLAggregateSite(site) => match &site.evidence {
                    A::ProjectAggregateCompositionResultFact(fact) => Some(fact),
                    _ => None,
                },
                _ => None,
            };
            if let Some(fact) = fact {
                let span = node_span(ast, fact.expression.raw());
                let detail = "internal_recovery_aggregate_composition";
                nested.push((
                    span.clone(),
                    problem("PIE-B1003", detail, &projection.r#ref, Some(span)),
                ));
            }
        }
    }
    for value in &plan.collects {
        if !collecting::collect_admitted(&plan, value, family) {
            let span = node_span(ast, ast.get(value.semantic.item).expression.raw());
            let detail = "collect_not_admitted";
            nested.push((
                span.clone(),
                problem("PIE-B1003", detail, &value.r#ref, Some(span)),
            ));
        }
    }
    for value in &plan.unnests {
        if !collecting::unnest_admitted(&plan, value, family) {
            let span = ast.get(value.semantic.query_let).span.clone();
            let detail = "unnest_not_admitted";
            nested.push((
                span.clone(),
                problem("PIE-B1003", detail, &value.r#ref, Some(span)),
            ));
        }
    }
    nested.sort_by_key(|(span, _)| source_order(span));
    let nested: Vec<Arc<Blocker>> = nested.into_iter().map(|(_, blocker)| blocker).collect();
    let projection_only = projection_chain_shape(ast, &plan);
    if let Some(meaning) = meaning
        && !meaning.entries.is_empty()
        && !projection_only
        && nested.is_empty()
        && !crate::_project::project_scalar_meaning::operations_admitted(meaning, family)
    {
        // At the JOIN that the rule refuses, with the way past it.
        let join = crate::_project::project_scalar_meaning::refused_join_of(meaning, family);
        let mut blocker = Blocker::new(
            "PIE-B1003",
            "field_meaning_not_admitted",
            BlockerSubject::Other,
            join.map(|join| ast.get(join.source.source.r#use.clause).span.clone()),
        );
        blocker.suggestion = join.map(|join| {
            crate::_project::project_scalar_meaning::refused_join_way(ast, &plan, join)
        });
        result.push(Arc::new(blocker));
        return result;
    }
    let add = |result: &mut Vec<Arc<Blocker>>,
               code: &str,
               detail: &str,
               subject: &Ref,
               location: Option<Span>| {
        result.push(problem(code, detail, subject, location));
    };
    let release = crate::_project::project_sql_emission_contract::RELEASES
        .iter()
        .find(|(f, _)| *f == family)
        .map(|(_, release)| *release);
    if release != Some(request.release.as_str()) {
        result.push(plan_blocker("PIE-B1003", "target_release_mismatch"));
    }
    // D70.05: generate_series is PostgreSQL only, whatever else is read beside it. Every
    // refused call is reported at its own input, in source order.
    let mut functions: Vec<_> = plan
        .values_bodies
        .iter()
        .filter(|b| b.function.is_some())
        .collect();
    functions.sort_by_key(|b| b.source.owner().source_order());
    let refused_start = result.len();
    for body in &functions {
        let Relation::ProjectTableFunctionRelation(relation) = &body.relation else {
            panic!("AttributeError: a table function body has a table function relation");
        };
        let definition = ast.get(relation.definition);
        if family != "postgres" {
            let detail = "table_function_not_admitted";
            add(
                &mut result,
                "PIE-B1003",
                detail,
                &body.r#ref,
                Some(definition.span.clone()),
            );
        } else if !pietto_semantic::semantic::source_connectors::identifier_valid(
            &definition.name,
            "postgres",
            false,
            false,
        ) {
            // The binding is the call's alias and column: PostgreSQL cannot spell an
            // identifier over 63 bytes.
            let detail = "table_function_binding_unrepresentable";
            add(
                &mut result,
                "PIE-B1002",
                detail,
                &body.r#ref,
                Some(definition.span.clone()),
            );
        }
    }
    // The nested refusals follow the table function ones (D-S06-11).
    if !nested.is_empty() {
        result.extend(nested);
        return result;
    }
    let admitted = projection_only;
    let mut realization = None;
    let refused = result.len() > refused_start;
    if admitted && !refused {
        // A projection chain realizes no rows: its header declarations are refused here,
        // where realize_rows refuses them on the rows route.
        result.extend(_header_parameter_blockers(ast, &plan, family));
    } else if !admitted
        && !refused
        && (admitted_row_shape(ast, &plan) || joining::admitted_join_shape(ast, &plan, family))
    {
        let realized = realize_rows(ast, request);
        result.extend(realized.problems().iter().cloned());
        realization = Some(realized);
    } else if !admitted && !refused {
        let shape_start = result.len();
        let declared = |owner: &ProjectDeclarationOccurrence| {
            let definition = pietto_plan::_project::project_sql_plan::owner_definition(owner);
            ast.node(definition).span().cloned()
        };
        let defined = |definition: &Arc<Ref>| {
            (plan.bindings.definitions.iter())
                .find(|d| Arc::ptr_eq(&d.r#ref, definition))
                .and_then(|d| {
                    declared(&pietto_plan::_project::project_sql_plan::entry_owner(
                        &d.entry,
                    ))
                })
        };
        // A call or another form that a statement with a JOIN refuses where it stands is the
        // cause: its own blocker names its clause and its place, and no clause or JOIN is named
        // beside it.
        let mut refused: Vec<(Span, &ProjectSQLExpression)> = if plan.joins.is_empty() {
            Vec::new()
        } else {
            plan.expressions
                .iter()
                .filter(|e| joining::joined_expression_refused(e, family))
                .filter_map(|e| Some((ast.node(e.node()).span().cloned()?, e)))
                .collect()
        };
        refused.sort_by_cached_key(|(span, _)| {
            let (path, line, column) = source_order(span);
            (
                path,
                line,
                column,
                std::cmp::Reverse((span.end_line, span.end_column)),
            )
        });
        let cause = refused.first();
        for block in plan.blocks.iter().filter(|_| cause.is_none()) {
            for operator in &block.operators {
                if !matches!(
                    grouping::operator_kind(operator),
                    "relation_input" | "row_filter" | "final_projection"
                ) {
                    let clause = (plan.expression_sites.iter())
                        .find(|site| Arc::ptr_eq(&site_block(site), &block.r#ref))
                        .map(|site| site_span(ast, site));
                    let location = clause.or_else(|| defined(&block.definition));
                    let detail = "query_clause_not_admitted";
                    add(&mut result, "PIE-B1003", detail, &block.r#ref, location);
                }
            }
        }
        if !setting::bodies_admitted(&plan) {
            for body in &plan.set_bodies {
                let location = defined(&body.definition);
                let detail = "set_operand_not_admitted";
                add(&mut result, "PIE-B1003", detail, &body.r#ref, location);
            }
        }
        for (code, detail, subject, location) in rows::match_applicability(ast, request) {
            add(&mut result, code, detail, &subject, Some(location));
        }
        match cause {
            Some((span, expression)) => {
                let site = expression.site();
                let place = match site.role() {
                    ProjectSQLExpressionRole::Select => site_span(ast, &site),
                    _ => span.clone(),
                };
                let detail = joining::site_word(expression);
                let subject = expression.r#ref();
                result.push(problem("PIE-B1003", detail, subject, Some(place)));
            }
            None => {
                for join in &plan.joins {
                    let clause = ast.get(join.source.source.r#use.clause).span.clone();
                    let detail = "join_shape_not_admitted";
                    add(&mut result, "PIE-B1003", detail, &join.r#ref, Some(clause));
                }
            }
        }
        if result.len() == shape_start {
            result.push(Arc::new(Blocker::new(
                "PIE-B1003",
                "query_shape_not_admitted",
                BlockerSubject::Other,
                declared(&plan.scope.selected_owner),
            )));
        }
    }
    for issue in &request.target_request.issues {
        match issue.value() {
            "profile_target_family_or_release_mismatch" => {
                result.push(plan_blocker("PIE-B1005", "target_profile_conflict"));
            }
            "profile_composition_blocked" => {
                result.push(plan_blocker("PIE-B1006", "requirement_profile_conflict"));
            }
            _ => {}
        }
    }
    let limits = resource_limits(request);
    let mut scalar_nodes: i64 = 0;
    if admitted {
        for projection in &plan.projections {
            let expression = &plan.expressions
                [usize::try_from(projection.expression.position).expect("a position")];
            if matches!(expression, E::ProjectSQLReference(_)) {
                continue;
            }
            match parameters::chain_problem(ast, &plan, &projection.expression, family) {
                Some((code, detail)) => {
                    let span = projection_occurrence_span(ast, projection);
                    let chain = parameters::original_chain(ast, &plan, &projection.expression);
                    let leaf = chain.as_ref().map(|(_, leaf)| leaf);
                    result.push(chain_refusal(
                        ast,
                        (code, detail),
                        &projection.r#ref,
                        leaf,
                        span,
                    ));
                }
                None => {
                    let chain = parameters::original_chain(ast, &plan, &projection.expression)
                        .expect("AssertionError: an admitted chain");
                    // origin, anchor, leaf, every sign
                    scalar_nodes += 3 + chain.0.len() as i64;
                }
            }
        }
    }
    // The parameter protocol is needed exactly when a placeholder is rendered: a bind-safe
    // literal slot or a header-parameter read (a window argument included), never an unread
    // header.
    let reads = plan
        .expressions
        .iter()
        .filter(|e| matches!(e, E::ProjectSQLParameterRead(_)))
        .count()
        + plan
            .window_arguments
            .iter()
            .filter(|a| a.parameter.is_some())
            .count();
    if scalar_nodes > 0 || realization.is_some() {
        let parameterized = !plan.literal_slots.is_empty() || reads > 0;
        for (code, detail) in operator_premise_problems(&request.premises, family, parameterized) {
            result.push(plan_blocker(&code, &detail));
        }
    }
    if (plan.bind_uses.len() + reads) as i64 > limits.parameters {
        result.push(plan_blocker(
            "PIE-B1007",
            "parameter_occurrence_limit_exceeded",
        ));
    }
    let bodies: Vec<&Arc<ScopeDefinition>> = request
        .layout
        .definitions
        .iter()
        .filter(|d| !grouping::is_source_definition(&d.original))
        .collect();
    let intermediate: Vec<&&Arc<ScopeDefinition>> = bodies
        .iter()
        .filter(|d| {
            !Arc::ptr_eq(
                &pietto_plan::_project::project_sql_plan::entry_owner(&d.original.entry),
                &plan.scope.selected_owner,
            )
        })
        .collect();
    let mut nodes = 3 * bodies.len() as i64
        + 2 * plan.projections.len() as i64
        + intermediate
            .iter()
            .map(|d| 2 + d.terminals.len() as i64)
            .sum::<i64>()
        + scalar_nodes;
    let mut generated_scopes = !intermediate.is_empty();
    if let Some(query) = realization.as_ref().and_then(Realized::query) {
        let units = query_units(&query);
        nodes = match &query {
            crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(q) => q.nodes,
            crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLJoinQuery(q) => q.nodes,
            crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::CompiledSQLQuery(q) => q.nodes,
            crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLSelect(_) => {
                panic!("AttributeError: realize_rows builds no SQLSelect")
            }
        };
        generated_scopes = units.len() > 1;
        // A nested group is 1+F physical columns and a collected terminal's ordinal one more
        // (D-S08-6): PostgreSQL counts physical columns.
        if units
            .iter()
            .any(|unit| collecting::physical_width(unit) > limits.columns)
        {
            result.push(plan_blocker(
                "PIE-B1007",
                "generated_structure_limit_exceeded",
            ));
        }
    }
    // A refused realization builds no query: the plan says whether the statement needs named
    // stages, so its naming premise is still checked. An inlined capturing `let` is no stage.
    if realization.as_ref().is_some_and(|r| r.query().is_none()) {
        generated_scopes = planned_unit_count(request) > 1;
    }
    if admitted
        && (bodies
            .iter()
            .any(|d| d.terminals.len() as i64 > limits.columns)
            || nodes > limits.nodes)
    {
        result.push(plan_blocker(
            "PIE-B1007",
            "generated_structure_limit_exceeded",
        ));
    }
    if realization.is_some() && nodes > limits.nodes {
        result.push(plan_blocker(
            "PIE-B1007",
            "generated_structure_limit_exceeded",
        ));
    }
    if (admitted || realization.is_some()) && generated_scopes {
        for (code, detail) in naming_premise_problems(&request.premises, family) {
            result.push(plan_blocker(&code, &detail));
        }
    }
    for aspect in &request.assessment.assessment.aspects {
        if aspect
            .outcomes
            .iter()
            .any(|state| matches!(state.value(), "exact_negative" | "conflicting_facts"))
        {
            let detail = "requirement_conflict";
            add(
                &mut result,
                "PIE-B1006",
                detail,
                &aspect.entry.subject,
                None,
            );
        }
    }
    for obligation in &request.report.report.summary.enforcement_required {
        let detail = "requirement_enforcement_missing";
        add(
            &mut result,
            "PIE-B1006",
            detail,
            &obligation.entry.subject,
            None,
        );
    }
    // A closed, typed VALUES definition supplies its own data. Table
    // functions always take the refusal at their own input above.
    if family == "mysql"
        && plan.sources.is_empty()
        && functions.is_empty()
        && (plan.values_bodies.is_empty() || !rows::extended_expressions(family))
    {
        let location = plan.values_bodies.first().map(|body| match &body.relation {
            Relation::ProjectValuesRelation(relation) => {
                ast.get(ast.get(relation.definition).body).span.clone()
            }
            Relation::ProjectTableFunctionRelation(_) => {
                panic!("AttributeError: a VALUES body has a VALUES relation")
            }
        });
        result.push(Arc::new(Blocker::new(
            "PIE-B1003",
            "physical_source_missing",
            BlockerSubject::Other,
            location,
        )));
    }
    // Outside a JOIN, a MySQL recovery groups the rows of a source, table or query alone: no
    // native qualification has run a grouping over VALUES, a set, a table function or a walk
    // (D77.67).
    if family == "mysql" && !rows::extended_expressions(family) {
        use pietto_ast::ast_nodes::Definition;
        use pietto_plan::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Grouping;
        use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as Occurrence;
        for aggregation in &plan.aggregations {
            if matches!(
                aggregation.authority.source,
                Grouping::ProjectAggregateGroupedClauseReadiness(_)
            ) && plan.input_uses.iter().any(|input| {
                Arc::ptr_eq(&input.consumer, &aggregation.definition)
                    && !matches!(
                        input.binding.target_occurrence.definition,
                        Occurrence::Definition(
                            Definition::SourceDef(_)
                                | Definition::TableDef(_)
                                | Definition::QueryDef(_)
                        )
                    )
            }) {
                add(
                    &mut result,
                    "PIE-B1003",
                    "query_shape_not_admitted",
                    &aggregation.r#ref,
                    None,
                );
            }
        }
    }
    for source in &plan.sources {
        let declared = Some(ast.get(source.declaration).span.clone());
        if crate::_project::project_sql_emission_contract::source_family(ast, source)
            != Some(family)
        {
            add(
                &mut result,
                "PIE-B1001",
                "source_family_mismatch",
                &source.r#ref,
                declared.clone(),
            );
        }
        let owner = source.source.owner();
        let matches: Vec<&Arc<BoundSource>> = request
            .sources
            .iter()
            .filter(|s| Arc::ptr_eq(&s.owner, &owner))
            .collect();
        let [bound] = matches[..] else {
            add(
                &mut result,
                "PIE-B1001",
                "source_mapping_missing",
                &source.r#ref,
                declared,
            );
            continue;
        };
        let original: Vec<&Arc<ProjectSQLPort>> = plan
            .source_ports
            .iter()
            .filter(|p| Arc::ptr_eq(&p.owner, &source.r#ref))
            .collect();
        let in_order = bound
            .fields
            .iter()
            .map(|f| f.ordinal)
            .eq(0..original.len() as i64)
            && bound
                .fields
                .iter()
                .zip(&original)
                .all(|(f, p)| Arc::ptr_eq(&f.field, &p.field));
        if !in_order {
            // Related: each shape field the contract leaves out or maps out of its shape order.
            let related = original
                .iter()
                .enumerate()
                .filter(|(position, port)| {
                    bound
                        .fields
                        .get(*position)
                        .is_none_or(|f| !Arc::ptr_eq(&f.field, &port.field))
                })
                .filter_map(|(_, port)| port.field.evidence.field_def)
                .map(|definition| Some(ast.get(definition).span.clone()))
                .collect();
            let mut blocker = Blocker::new(
                "PIE-B1001",
                "contract_fields_mismatch",
                BlockerSubject::Positioned {
                    kind: source.r#ref.kind.value().to_owned(),
                    position: source.r#ref.position,
                },
                declared,
            );
            blocker.related = related;
            result.push(Arc::new(blocker));
        }
        let valid = |name: &str| {
            pietto_semantic::semantic::source_connectors::identifier_valid(
                name, family, false, true,
            )
        };
        if !(valid(&bound.namespace) && valid(&bound.name)) {
            add(
                &mut result,
                "PIE-B1001",
                "source_identifier_unrepresentable",
                &source.r#ref,
                None,
            );
        }
        let used = applicable_premises(request, &bound.owner, None);
        for (code, detail) in source_premise_problems(&used, family) {
            add(&mut result, &code, &detail, &source.r#ref, None);
        }
        let mut columns = HashSet::new();
        for field in &bound.fields {
            // `original[field.ordinal]`: a negative ordinal reads from the end.
            let index = if field.ordinal < 0 {
                field.ordinal + original.len() as i64
            } else {
                field.ordinal
            };
            let subject = &usize::try_from(index)
                .ok()
                .and_then(|i| original.get(i))
                .expect("IndexError: tuple index out of range")
                .r#ref;
            let column_key = if family == "postgres" {
                field.column.clone()
            } else {
                pyvalue::unicode::casefold(&pyvalue::PyStr::from(field.column.as_str()))
                    .as_str()
                    .expect("the casefold of a str has no surrogates")
                    .to_owned()
            };
            if !pietto_semantic::semantic::source_connectors::identifier_valid(
                &field.column,
                family,
                false,
                false,
            ) || columns.contains(&column_key)
            {
                let detail = "column_identifier_unrepresentable";
                add(&mut result, "PIE-B1001", detail, subject, None);
            }
            columns.insert(column_key);
            let value = retained_json(&field.representation);
            if let Some((code, detail)) = check_representation(ast, field, family, value.as_ref()) {
                let span = field
                    .field
                    .evidence
                    .field_def
                    .map(|d| ast.get(d).span.clone());
                let way = (detail == "enum_labels_mismatch").then(|| enums::labels_way(ast, field));
                result.push(hinted_problem(&code, &detail, subject, span, way.flatten()));
            }
            let premises = applicable_premises(request, &bound.owner, Some(field));
            for (code, detail) in check_field_premises(&premises, value.as_ref()) {
                add(&mut result, &code, &detail, subject, None);
            }
        }
    }
    for port in &plan.exports {
        if !pietto_semantic::semantic::source_connectors::identifier_valid(
            &port.identity.name,
            family,
            true,
            false,
        ) {
            add(
                &mut result,
                "PIE-B1002",
                "output_label_unrepresentable",
                &port.r#ref,
                None,
            );
        }
    }
    result
}

/// `projection.site.occurrence.span`.
fn projection_occurrence_span(ast: &Ast, projection: &ProjectSQLProjection) -> Option<Span> {
    Some(site_span(ast, &projection_site(projection)))
}

/// py: `_project/project_sql_emission_ast.py:873`
/// The single-SELECT route: one SELECT per named definition, every intermediate one a CTE.
pub fn build_sql_ast(ast: &Ast, request: &Arc<PreparedEmission>) -> Arc<SQLSelect> {
    #[cfg(feature = "forge-hooks")]
    crate::_project::forge_hooks::called("ast.build_sql_ast");
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned};
    use pietto_plan::_project::project_sql_emission_parameters::{LiteralOrigin, OriginPort};
    let plan = request_plan(request);
    let family = request.family.as_str();
    let sources: HashMap<&Arc<Ref>, &Arc<ProjectSQLSourceBinding>> = plan
        .sources
        .iter()
        .map(|source| (&source.r#ref, source))
        .collect();
    let bindings: HashMap<&Arc<Ref>, &Arc<ScopeUse>> = request
        .layout
        .uses
        .iter()
        .map(|r#use| (&r#use.consumer.original.r#ref, r#use))
        .collect();
    let blocks: HashMap<&Arc<Ref>, &Arc<ProjectSQLSelectBlock>> = plan
        .blocks
        .iter()
        .map(|block| (&block.definition, block))
        .collect();
    let block_of =
        |definition: &Arc<Ref>| &blocks.get(definition).expect("KeyError: a block").r#ref;
    let named: Vec<&Arc<ScopeDefinition>> = request
        .layout
        .definitions
        .iter()
        .filter(|d| !sources.contains_key(&d.original.r#ref))
        .collect();
    let mut occurrences = Vec::new();
    for definition in &named {
        let block = block_of(&definition.original.r#ref);
        for projection in plan
            .projections
            .iter()
            .filter(|p| Arc::ptr_eq(&p.block, block))
        {
            let Some((_, leaf)) = parameters::original_chain(ast, &plan, &projection.expression)
            else {
                continue;
            };
            if let Original::Expression(E::ProjectSQLBoundLiteral(_)) = &leaf {
                let tag = parameters::tag_of(ast, &leaf).expect("AssertionError: a tagged leaf");
                let physical =
                    parameters::physical(family, tag).expect("KeyError: a physical type");
                occurrences.push((leaf.clone(), Some(physical)));
            }
        }
    }
    let allocated = parameters::allocate_uses(
        ast,
        family,
        &occurrences,
        resource_limits(request).parameters,
    )
    .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    let mut uses = parameters::occurrence_uses(&allocated);
    let mut ctes: IndexMap<Arc<Ref>, Arc<SQLCTE>> = IndexMap::new();
    let mut selected = None;
    for definition in named {
        let original = &definition.original;
        let binding = *bindings
            .get(&original.r#ref)
            .expect("KeyError: a scope use");
        let r#use = binding.original.project();
        let alias = SQLSymbol::new(0, r#use.r#ref.clone(), format!("s{}", r#use.r#ref.position));
        let scan = match sources.get(&r#use.producer) {
            Some(source) => {
                let owner = source.source.owner();
                let matches: Vec<_> = request
                    .sources
                    .iter()
                    .filter(|s| Arc::ptr_eq(&s.owner, &owner))
                    .collect();
                let [bound] = matches[..] else {
                    panic!("ValueError: one bound source per plan source");
                };
                Scanned::SQLScan(Arc::new(SQLScan {
                    source: (*source).clone(),
                    realization: bound.clone(),
                    r#use: r#use.clone(),
                    symbol: alias,
                    binding: binding.clone(),
                }))
            }
            None => Scanned::SQLNamedUse(Arc::new(SQLNamedUse {
                cte: ctes.get(&r#use.producer).expect("KeyError: a CTE").clone(),
                r#use: r#use.clone(),
                symbol: alias,
                binding: binding.clone(),
            })),
        };
        let block = block_of(&original.r#ref);
        let projections: Vec<&Arc<ProjectSQLProjection>> = plan
            .projections
            .iter()
            .filter(|p| Arc::ptr_eq(&p.block, block))
            .collect();
        let by_input: HashMap<
            &Arc<Ref>,
            (
                usize,
                &Arc<crate::_project::project_sql_emission_scopes::TerminalBinding>,
            ),
        > = binding
            .bindings
            .iter()
            .enumerate()
            .map(|(i, b)| (&b.input_port.r#ref, (i, b)))
            .collect();
        let r#final = Arc::ptr_eq(
            &pietto_plan::_project::project_sql_plan::entry_owner(&original.entry),
            &plan.scope.selected_owner,
        );
        assert_eq!(
            projections.len(),
            original.exports.len(),
            "ValueError: zip() arguments differ in length"
        );
        let mut columns = Vec::new();
        for (position, (projection, export)) in
            projections.iter().zip(&original.exports).enumerate()
        {
            let label = if r#final {
                export.identity.name.clone()
            } else {
                format!("c{position}")
            };
            let ordinal = position as i64;
            let Some(input_port) = &projection.input_port else {
                let value =
                    parameters::build_value(ast, &plan, &projection.expression, family, &mut uses)
                        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
                let terminal = match &definition.terminals[position] {
                    Terminal::ProjectSQLPort(port) => OriginPort::ProjectSQLPort(port.clone()),
                    Terminal::ProjectSQLResultPort(port) => {
                        OriginPort::ProjectSQLResultPort(port.clone())
                    }
                    Terminal::Compiled(_) => panic!("the single SELECT route is the project's"),
                };
                let origin = Arc::new(LiteralOrigin {
                    value: value.clone(),
                    export: OriginPort::ProjectSQLPort(export.clone()),
                    terminal,
                });
                columns.push(C::SQLLiteralColumn(Arc::new(SQLLiteralColumn {
                    ordinal,
                    scan: scan.clone(),
                    export: export.clone(),
                    projection: (*projection).clone(),
                    symbol: SQLSymbol::new(ordinal + 1, export.r#ref.clone(), label.clone()),
                    label,
                    origin,
                    value: Some(value),
                    producer: None,
                })));
                continue;
            };
            let (port_position, producer) =
                *by_input.get(input_port).expect("KeyError: an input port");
            let (origin, source_port, field, name) = match &scan {
                Scanned::SQLScan(scan) => {
                    let source_port = producer.canonical.project().clone();
                    let fields: Vec<_> = scan
                        .realization
                        .fields
                        .iter()
                        .filter(|f| Arc::ptr_eq(&f.field, &source_port.field))
                        .collect();
                    let [field] = fields[..] else {
                        panic!("ValueError: one bound field per source port");
                    };
                    (
                        scan.clone(),
                        source_port,
                        field.clone(),
                        field.column.clone(),
                    )
                }
                Scanned::SQLNamedUse(named) => {
                    let name = named.cte.columns[port_position].name.clone();
                    match &named.cte.body.columns[port_position] {
                        C::SQLLiteralColumn(previous) => {
                            columns.push(C::SQLLiteralColumn(Arc::new(SQLLiteralColumn {
                                ordinal,
                                scan: scan.clone(),
                                export: export.clone(),
                                projection: (*projection).clone(),
                                symbol: SQLSymbol::new(
                                    ordinal + 1,
                                    producer.input_port.r#ref.clone(),
                                    name,
                                ),
                                label,
                                origin: previous.origin.clone(),
                                value: None,
                                producer: Some(producer.clone()),
                            })));
                            continue;
                        }
                        C::SQLColumn(previous) => (
                            previous.origin.clone(),
                            previous.source_port.clone(),
                            previous.source_field.clone(),
                            name,
                        ),
                    }
                }
            };
            columns.push(C::SQLColumn(Arc::new(SQLColumn {
                ordinal,
                scan: scan.clone(),
                source_field: field,
                source_port,
                input_port: producer.input_port.project().clone(),
                export: export.clone(),
                projection: (*projection).clone(),
                symbol: SQLSymbol::new(ordinal + 1, producer.input_port.r#ref.clone(), name),
                label,
                producer: producer.clone(),
                origin,
            })));
        }
        let body = Arc::new(SQLSelect {
            request: request.clone(),
            scan,
            columns,
            definition: definition.clone(),
            ctes: Vec::new(),
            written: Default::default(),
        });
        if r#final {
            selected = Some(body);
        } else {
            let index = ctes.len() as i64;
            let cte = Arc::new(SQLCTE {
                definition: definition.clone(),
                symbol: SQLSymbol::new(index, original.r#ref.clone(), format!("p{index}")),
                columns: definition
                    .terminals
                    .iter()
                    .enumerate()
                    .map(|(i, terminal)| {
                        SQLSymbol::new(i as i64, terminal_ref(terminal).clone(), format!("c{i}"))
                    })
                    .collect(),
                body,
            });
            ctes.insert(original.r#ref.clone(), cte);
        }
    }
    let selected = selected.expect("AssertionError: a selected body");
    Arc::new(SQLSelect {
        request: selected.request.clone(),
        scan: selected.scan.clone(),
        columns: selected.columns.clone(),
        definition: selected.definition.clone(),
        ctes: ctes.into_values().collect(),
        written: Default::default(),
    })
}

/// py: `_project/project_sql_emission_ast.py:1015`
/// One retained demand's rule: Slice6 operators first, then the prior mapping.
/// shortcut: the project plan only; lane compiled adds `compiled_requirement_rule`'s branch.
pub fn original_rule(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    entry: &ProjectSQLDemandEntry,
    generated_scopes: bool,
) -> &'static str {
    let family = entry.family.value();
    let kind = entry.subject.kind.value();
    if let Some(rule) = rows::demand_rule(ast, plan, family, &entry.subject)
        .or_else(|| joining::demand_rule(family))
        .or_else(|| grouping::demand_rule(family, kind))
        .or_else(|| windowing::demand_rule(family, kind))
        .or_else(|| resulting::demand_rule(family, kind))
        .or_else(|| setting::demand_rule(family))
    {
        return rule;
    }
    if family == "collection" {
        return "R27";
    }
    let computed = || {
        !matches!(
            plan.expressions[usize::try_from(entry.subject.position).expect("a position")],
            E::ProjectSQLReference(_)
                | E::ProjectSQLJoinedReference(_)
                | E::ProjectSQLMatchReference(_)
                | E::ProjectSQLAnyReference(_)
                | E::ProjectSQLCapturedField(_)
                | E::ProjectSQLElementReference(_)
                | E::ProjectSQLResultReference(_)
                | E::ProjectSQLWindowReference(_)
        )
    };
    if family == "fixed_literal_transport" || (family == "expression" && computed()) {
        return "R04";
    }
    if generated_scopes && family == "scope" {
        return "R03";
    }
    if matches!(family, "source_realization" | "expression" | "scope") {
        "R01"
    } else {
        "R02"
    }
}

/// py: `_project/project_sql_emission_ast.py:1015` over a compiled plan (Python's
/// `type(plan) is CompiledSQLPlan` branch): the plan's `compiled_requirement_rule`.
pub fn compiled_original_rule(
    plan: &pietto_plan::_project::project_sql_plan::CompiledSQLPlan,
    entry: &pietto_plan::_project::project_sql_plan_requirements::CompiledDemandEntry,
    generated_scopes: bool,
) -> Result<&'static str, pietto_project_base::_project::project_compiled_schema::SchemaError> {
    pietto_plan::_project::project_sql_plan_requirements::compiled_requirement_rule(
        &crate::ports::EmissionPortImpl,
        plan,
        entry,
        generated_scopes,
    )
}

/// py: `_project/project_sql_emission_ast.py:1064`
/// The single-SELECT route's original and generated requirements.
pub fn build_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    select: &Arc<SQLSelect>,
) -> (Vec<OriginalRequirement>, Vec<GeneratedRequirement>) {
    #[cfg(feature = "forge-hooks")]
    crate::_project::forge_hooks::called("ast.build_requirements");
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned};
    let plan = request_plan(request);
    let original = request
        .report
        .report
        .entries
        .iter()
        .map(|entry| OriginalRequirement {
            entry: entry.clone().into(),
            rule: original_rule(ast, &plan, entry, !select.ctes.is_empty()).to_owned(),
        })
        .collect();
    let naming = _naming(request);
    let named = |kind: &str, subject: Subject| {
        GeneratedRequirement::new(kind, subject, "R03", naming.clone())
    };
    let mut generated = Vec::new();
    let written = SQLSelect::written(select);
    let columns = |cte: &SQLCTE| {
        (cte.columns.iter())
            .map(|symbol| symbol.binding.clone())
            .collect::<HashSet<_>>()
    };
    for cte in &written.ctes {
        generated.push(named(
            "cte_definition",
            (&cte.definition.original.r#ref).into(),
        ));
        let columns = columns(cte);
        generated.extend(
            (cte.definition.terminals.iter())
                .filter(|terminal| columns.contains(&terminal_plan_ref(terminal)))
                .map(|terminal| named("terminal_column", terminal_ref(terminal).into())),
        );
    }
    for body in (written.ctes.iter().map(|cte| &cte.body)).chain([written]) {
        match &body.scan {
            Scanned::SQLScan(scan) => {
                generated.push(GeneratedRequirement::new(
                    "qualified_scan",
                    Subject::SQLScan(scan.clone()),
                    "R01",
                    applicable_premises(request, &scan.realization.owner, None),
                ));
                generated.extend(source_representations(request, &scan.realization));
            }
            Scanned::SQLNamedUse(scan) => {
                generated.push(named("named_use", (&scan.r#use.r#ref).into()));
                let columns = columns(&scan.cte);
                generated.extend(
                    (scan.binding.bindings.iter())
                        .filter(|link| columns.contains(&terminal_plan_ref(&link.terminal)))
                        .map(|link| {
                            named("immediate_terminal", terminal_ref(&link.terminal).into())
                        }),
                );
            }
        }
        for column in &body.columns {
            match column {
                C::SQLLiteralColumn(column) => {
                    generated.push(GeneratedRequirement::new(
                        "value_projection",
                        &column.projection.r#ref,
                        "R04",
                        Vec::new(),
                    ));
                    for node in column.value.iter().flat_map(parameters::value_nodes) {
                        let kind = match node {
                            parameters::ValueNode::SQLUnary(_) => "unary",
                            parameters::ValueNode::SQLAnchor(_) => "type_anchor",
                            parameters::ValueNode::SQLParameter(_) => "parameter",
                            _ => "literal",
                        };
                        let tag = parameters::tag_of(ast, node.original()).unwrap_or_default();
                        let premises =
                            parameters::anchor_premises(&request.premises, kind, tag, |p| {
                                matches!(p.scope, PremiseScope::Statement).then_some(p.key.as_str())
                            });
                        generated.push(GeneratedRequirement::new(
                            kind,
                            node.original().r#ref(),
                            "R04",
                            premises.into_iter().cloned().collect(),
                        ));
                    }
                }
                C::SQLColumn(column) => generated.push(GeneratedRequirement::new(
                    "field_projection",
                    Subject::Column(column.clone()),
                    "R02",
                    applicable_premises(
                        request,
                        &column.origin.realization.owner,
                        Some(&column.source_field),
                    ),
                )),
            }
        }
        generated.push(GeneratedRequirement::new(
            "read_only_select_bytes",
            Subject::Query(Q::SQLSelect(body.clone())),
            "R23",
            Vec::new(),
        ));
    }
    if !select.ctes.is_empty() {
        generated.push(GeneratedRequirement::new(
            "nonrecursive_with_bytes",
            Subject::Query(Q::SQLSelect(select.clone())),
            "R23",
            Vec::new(),
        ));
    }
    (original, generated)
}

/// py: `_project/project_sql_emission_ast.py:1166`
#[allow(non_snake_case)] // the Python tuple, as its isinstance test
pub fn ADMITTED_EXPRESSIONS(expression: &ProjectSQLExpression) -> bool {
    matches!(
        expression,
        E::ProjectSQLLiteral(_)
            | E::ProjectSQLBoundLiteral(_)
            | E::ProjectSQLParameterRead(_)
            | E::ProjectSQLReference(_)
            | E::ProjectSQLUnary(_)
            | E::ProjectSQLBinary(_)
            | E::ProjectSQLComparison(_)
            | E::ProjectSQLIsNull(_)
            | E::ProjectSQLBetween(_)
            | E::ProjectSQLConditional(_)
            | E::ProjectSQLMembership(_)
            | E::ProjectSQLCast(_)
            | E::ProjectSQLScalarCall(_)
            | E::ProjectSQLRelationExists(_)
            | E::ProjectSQLAny(_)
            | E::ProjectSQLAnyReference(_)
            | E::ProjectSQLRelationScalar(_)
            | E::ProjectSQLRelationMembership(_)
            | E::ProjectSQLCapturedField(_)
            | E::ProjectSQLListOperation(_)
            | E::ProjectSQLElementReference(_)
    )
}

/// py: `_project/project_sql_emission_ast.py:1190`
/// Expression reads that may render a capturing let inline at their own site.
#[allow(non_snake_case)] // the Python tuple, as its isinstance test
pub fn INLINE_READS(expression: &ProjectSQLExpression) -> bool {
    matches!(
        expression,
        E::ProjectSQLRelationExists(_)
            | E::ProjectSQLRelationScalar(_)
            | E::ProjectSQLRelationMembership(_)
    )
}

/// py: `_project/project_sql_emission_ast.py:1233`
#[allow(non_snake_case)] // the Python tuple, as its isinstance test
pub fn ADMITTED_STAGE_EXPRESSIONS(expression: &ProjectSQLExpression) -> bool {
    ADMITTED_EXPRESSIONS(expression)
        || matches!(
            expression,
            E::ProjectSQLAggregateArgumentCall(_)
                | E::ProjectSQLResultReference(_)
                | E::ProjectSQLWindowReference(_)
        )
}

/// py: `_project/project_sql_emission_ast.py:1239`
pub use crate::_project::project_sql_emission_aggregation::STAGE_KINDS;

/// py: `_project/project_sql_emission_ast.py:1240`
pub const RETENTION: &[(&str, bool)] = &[("true", true), ("false", false), ("unknown", false)];

/// py: `_project/project_sql_emission_ast.py:1244`
#[derive(Clone)]
pub struct RowScan {
    pub source: OrCompiled<ProjectSQLSourceBinding, CompiledSQLSource>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_contract::BoundSource>,
    pub r#use: OrCompiled<ProjectSQLInputUse>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub binding: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeUse>,
}
impl PartialEq for RowScan {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowScan {}
impl std::hash::Hash for RowScan {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1253`
#[derive(Clone)]
pub struct RowNamedUse {
    /// The named producer: a projection body, a result body, a VALUES or a SET unit.
    pub body: Unit,
    pub r#use: OrCompiled<ProjectSQLInputUse>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub binding: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeUse>,
}
impl PartialEq for RowNamedUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowNamedUse {}
impl std::hash::Hash for RowNamedUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1261`
#[derive(Clone)]
pub struct RowStageUse {
    pub body: Arc<RowBody>,
    pub block: RowBlock,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
}
impl PartialEq for RowStageUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowStageUse {}
impl std::hash::Hash for RowStageUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1268`
pub struct RowCarryColumn {
    pub ordinal: i64,
    /// A stage port, or a result helper port.
    pub export: PortObject,
    pub input_port: PlanRef,
    pub read: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub label: String,
    pub column: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
}
impl PartialEq for RowCarryColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowCarryColumn {}
impl std::hash::Hash for RowCarryColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1279`
#[derive(Clone)]
pub struct RowValueColumn {
    pub ordinal: i64,
    /// A canonical port (projection) or a stage port (let).
    pub export: PortObject,
    /// None for a let's value or an ORDER BY key; the compiled path's `CompiledSubject` of the expression.
    pub projection: Option<OrCompiled<ProjectSQLProjection>>,
    /// The item whose `.site` Python keeps here (no reader reads it); None on the compiled path.
    pub site: Option<ValueItem>,
    pub expression: PlanRef,
    pub value: RowValue,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
    pub label: String,
    pub column: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
    pub link: Option<std::sync::Arc<crate::_project::project_sql_emission_scopes::TerminalBinding>>,
}
impl PartialEq for RowValueColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowValueColumn {}
impl std::hash::Hash for RowValueColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1293`
#[derive(Clone)]
pub struct RowPredicate {
    pub original: OrCompiled<ProjectSQLFilter>,
    pub expression: PlanRef,
    pub value: RowValue,
    /// A copy that keeps exceptional inputs for the original conditions to decide.
    pub guard_copy: bool,
}
impl PartialEq for RowPredicate {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowPredicate {}
impl std::hash::Hash for RowPredicate {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1300`
#[derive(Clone)]
pub struct RowBody {
    pub definition: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    pub block: RowBlock,
    pub index: i64,
    pub scan: Scan,
    pub columns: Vec<RowColumn>,
    /// The projection terminals, or a stage's export ports (the compiled path keeps the
    /// terminal columns, `PortObject::Column`).
    pub terminals: Vec<PortObject>,
    pub predicate: Option<std::sync::Arc<crate::_project::project_sql_emission_ast::RowPredicate>>,
    pub r#final: bool,
    pub symbol: Option<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>>,
    pub cte_columns: Vec<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>>,
    pub aggregation: Option<Arc<grouping::AggregateStage>>,
    pub window: Option<Arc<windowing::WindowStage>>,
    pub laterals: Vec<Arc<collecting::CollectLateral>>,
    /// What kept MySQL from merging the stage before the statement left it out, where MySQL has to
    /// store the stage still: its SELECT ends in `HAVING TRUE`, or in a LIMIT for a `Lost::Value`.
    pub apart: Option<Lost>,
}
/// The columns of a stage that MySQL merges into no reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// A window, or one that MySQL could not read beside a LATERAL table.
    Window,
    /// Reads of other relations: the JOINs of a reader count those of such a stage.
    Subquery,
    /// A value that a JOIN reads from a missing row, where nothing tells such a row.
    Value,
}
impl PartialEq for RowBody {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowBody {}
impl std::hash::Hash for RowBody {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

name_debug!(
    RowScan,
    RowNamedUse,
    RowStageUse,
    RowCarryColumn,
    RowValueColumn,
    RowPredicate,
    RowBody,
    RowJoinUse
);

/// py: `_project/project_sql_emission_ast.py:1321`
pub fn inline_body(unit: &Unit) -> bool {
    match unit {
        Unit::Row(u) => u.symbol.is_none() && !u.r#final,
        Unit::Result(u) => u.symbol.is_none() && !u.r#final,
        _ => false,
    }
}

/// py: `_project/project_sql_emission_ast.py:1331`
pub fn inline_input(unit: &Unit) -> Option<Unit> {
    let body = match unit {
        Unit::Row(u) => match &u.scan {
            Scan::Stage(s) => Unit::Row(s.body.clone()),
            Scan::Result(s) => Unit::Row(s.body.clone()),
            _ => return None,
        },
        Unit::Result(u) => Unit::Row(u.scan.body.clone()),
        // `unit.scan` of a JOIN, SET or VALUES unit raises AttributeError in Python; no caller
        // passes one (only inline bodies and their reads reach here).
        _ => panic!("AttributeError: unit has no scan"),
    };
    inline_body(&body).then_some(body)
}

/// py: `_project/project_sql_emission_ast.py:1339`
pub fn inline_chain(unit: &Unit) -> Vec<Unit> {
    let mut chain = vec![unit.clone()];
    while let Some(inner) = inline_input(chain.last().expect("non-empty")) {
        chain.push(inner);
    }
    chain.reverse();
    chain
}

/// py: `_project/project_sql_emission_ast.py:1348`
#[derive(Clone)]
pub struct RowJoinUse {
    pub body: Arc<joining::JoinBody>,
    pub tail: OrCompiled<ProjectSQLJoinTail>,
    pub symbol: std::sync::Arc<crate::_project::project_sql_emission_ast::SQLSymbol>,
}
impl PartialEq for RowJoinUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowJoinUse {}
impl std::hash::Hash for RowJoinUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1357`
pub struct SQLRowQuery {
    pub request: std::sync::Arc<crate::_project::project_sql_emission_contract::PreparedEmission>,
    /// Stage and result bodies (`RowBody`, `RowResultBody`), in order.
    pub bodies: Vec<Unit>,
    pub nodes: i64,
    /// `written_units` of the bodies, which the statement writes.
    pub written: std::sync::OnceLock<Vec<Unit>>,
}
impl PartialEq for SQLRowQuery {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLRowQuery {}
impl std::hash::Hash for SQLRowQuery {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1364`
pub struct SQLJoinQuery {
    pub request: std::sync::Arc<crate::_project::project_sql_emission_contract::PreparedEmission>,
    pub units: Vec<Unit>,
    pub nodes: i64,
    /// `written_units` of the units, which the statement writes.
    pub written: std::sync::OnceLock<Vec<Unit>>,
}
impl PartialEq for SQLJoinQuery {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLJoinQuery {}
impl std::hash::Hash for SQLJoinQuery {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SQLJoinQuery {
    /// py: line 1372
    pub fn bodies(&self) -> Vec<Unit> {
        self.units
            .iter()
            .filter(|unit| matches!(unit, Unit::Row(_) | Unit::Result(_)))
            .cloned()
            .collect()
    }
}

/// py: `_project/project_sql_emission_ast.py:1381`
pub struct JoinRealization {
    pub problems: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Blocker>>,
    pub query: Option<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLJoinQuery>>,
    pub fieldless: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Blocker>>,
}
impl PartialEq for JoinRealization {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for JoinRealization {}
impl std::hash::Hash for JoinRealization {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_ast.py:1388`
pub struct RowRealization {
    pub problems: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Blocker>>,
    pub query: Option<std::sync::Arc<crate::_project::project_sql_emission_ast::SQLRowQuery>>,
    pub fieldless: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Blocker>>,
}
impl PartialEq for RowRealization {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RowRealization {}
impl std::hash::Hash for RowRealization {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `request.plan` (Python's ValueError for an unavailable plan is a panic: every caller holds
/// a verified plan).
fn request_plan(request: &PreparedEmission) -> Arc<ProjectSQLPlan> {
    request
        .plan()
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message))
}

/// py: `_project/project_sql_emission_ast.py:1394`: actual blocks grouped by definition, in
/// retained definition and stage order (source and UNNEST pseudo definitions excluded).
pub fn definition_blocks(
    request: &PreparedEmission,
) -> Vec<(Arc<ScopeDefinition>, Vec<Arc<ProjectSQLSelectBlock>>)> {
    let plan = request_plan(request);
    let excluded: HashSet<&Arc<Ref>> = plan
        .sources
        .iter()
        .map(|source| &source.r#ref)
        .chain(plan.unnests.iter().map(|value| &value.definition))
        .collect();
    let mut grouped: IndexMap<&Arc<Ref>, Vec<Arc<ProjectSQLSelectBlock>>> = IndexMap::new();
    for block in &plan.blocks {
        grouped
            .entry(&block.definition)
            .or_default()
            .push(block.clone());
    }
    request
        .layout
        .definitions
        .iter()
        .filter(|definition| !excluded.contains(&definition.original.r#ref))
        .map(|definition| {
            let mut blocks = grouped
                .get(&definition.original.r#ref)
                .cloned()
                .unwrap_or_default();
            blocks.sort_by_key(|block| block.position);
            (definition.clone(), blocks)
        })
        .collect()
}

/// py: `_project/project_sql_emission_ast.py:1417`: how many generated units `realize_rows`
/// builds, read from the plan alone.
pub fn planned_unit_count(request: &PreparedEmission) -> usize {
    let plan = request_plan(request);
    let inline: HashSet<&Arc<Ref>> = plan.captures.iter().map(|c| &c.inner).collect();
    let values = valuing::bodies_by_definition(&plan);
    let sets = setting::bodies_by_definition(&plan);
    let joins = joining::joined_definitions(&plan);
    let results = resulting::boundaries_by_definition(&plan);
    let mut count = 0;
    for (definition, blocks) in definition_blocks(request) {
        let r#ref = &definition.original.r#ref;
        if inline.contains(r#ref) {
            continue;
        }
        if values.contains_key(r#ref) || sets.contains_key(r#ref) {
            count += 1;
            continue;
        }
        // A projection with ORDER BY or LIMIT adds one result unit over it.
        let ends = blocks
            .iter()
            .filter(|b| b.kind.value() == "projection")
            .count();
        count += joins.get(r#ref).map_or(0, Vec::len) + blocks.len();
        if results.get(r#ref).is_some_and(|b| !b.is_empty()) {
            count += ends;
        }
    }
    count
}

/// py: `_project/project_sql_emission_ast.py:1442`
/// One input relation and ordered LET/WHERE/aggregate/satisfying/projection.
pub fn admitted_row_shape(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    let named = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| !grouping::is_source_definition(d))
        .count();
    // A VALUES definition is a zero-input leaf like a source, but it is also a named
    // producer: it owns its outputs and reads no input use. One leaf per input chain; a set
    // body or an expression block use is the only way a statement closure reaches more than
    // one leaf here.
    let leaves = plan.sources.len() + plan.values_bodies.len();
    let set_inputs: usize = plan.set_bodies.iter().map(|b| b.operands.len() - 1).sum();
    let set_columns: usize = plan.set_bodies.iter().map(|b| b.columns.len()).sum();
    let values_columns: usize = plan.values_bodies.iter().map(|b| b.columns.len()).sum();
    leaves != 0
        && (leaves == 1 || !plan.set_bodies.is_empty() || !plan.expression_block_uses.is_empty())
        && named != 0
        && (plan.input_uses.len() as i64)
            == named as i64 - plan.values_bodies.len() as i64 + set_inputs as i64
        && plan.projections.len()
            + plan.aggregate_projections.len()
            + plan.window_projections.len()
            + plan.collects.len()
            + set_columns
            + values_columns
            == plan.all_exports.len()
        && plan.joins.is_empty()
        && plan.expressions.iter().all(ADMITTED_STAGE_EXPRESSIONS)
        && grouping::blocks_admitted(plan, true)
        && windowing::blocks_admitted(ast, plan, false)
        && resulting::boundaries_admitted(plan)
        && setting::bodies_admitted(plan)
        && valuing::bodies_admitted(plan)
}

/// A stage's pre-stage reads by input port (Python's `available`): a scan column or a nested
/// group read.
pub type Available = IndexMap<Arc<Ref>, StageColumnOrNestedRead>;

/// The scalar columns of `available` (a nested read has no scalar realization).
pub fn scalar_columns(available: &Available) -> rows::StageColumns {
    available
        .iter()
        .filter_map(|(port, read)| match read {
            StageColumnOrNestedRead::StageColumn(column) => {
                Some((PlanRef::Project(port.clone()), column.clone()))
            }
            StageColumnOrNestedRead::NestedRead(_) => None,
        })
        .collect()
}

/// `replace(column, position=position, name=name)` (and `scope` when given).
fn moved(column: &StageColumn, position: usize, name: String) -> StageColumn {
    let mut copy = column.clone();
    copy.position = position as i64;
    copy.name = name;
    copy
}

/// `replace(read, position=position, port=port, scope=scope)` of a nested read.
fn moved_nested(
    read: &unnesting::NestedRead,
    position: usize,
    port: PortObject,
    scope: Option<Arc<SQLSymbol>>,
) -> Arc<unnesting::NestedRead> {
    Arc::new(unnesting::NestedRead {
        position: position as i64,
        port,
        scope,
        group: read.group.clone(),
        count: read.count.clone(),
        arrays: read.arrays.clone(),
        children: read.children.clone(),
    })
}

/// The nested group column of a named producer at `position` (`type(column) in
/// (CollectColumn, ResultGroupColumn)`), or None.
fn unit_group(unit: &Unit, position: usize) -> Option<GroupColumn> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    match unit {
        Unit::Row(u) => match &u.columns[position] {
            RowColumn::Collect(c) => Some(GroupColumn::Collect(c.clone())),
            RowColumn::ResultGroup(c) => Some(GroupColumn::Result(c.clone())),
            _ => None,
        },
        Unit::Result(u) => match &u.columns[position] {
            R::ResultGroupColumn(c) => Some(GroupColumn::Result(c.clone())),
            R::ResultColumn(_) => None,
        },
        Unit::Join(u) => match &u.columns[position] {
            joining::JoinOutput::Group(c) => Some(GroupColumn::Result(c.clone())),
            _ => None,
        },
        Unit::Set(_) | Unit::Values(_) => None,
    }
}

/// py: `_project/project_sql_emission_ast.py:1479`
/// The exact scan column one stage input port carries, with its origin.
pub fn _stage_read(
    plan: &ProjectSQLPlan,
    scan: &Scan,
    position: usize,
    port: &Arc<Ref>,
) -> Option<StageColumnOrNestedRead> {
    use StageColumnOrNestedRead as Read;
    if let Scan::Source(scan) = scan {
        let link = &scan.binding.bindings[position];
        let matches: Vec<_> = scan
            .realization
            .fields
            .iter()
            .filter(|f| Arc::ptr_eq(&f.field, &link.canonical.field))
            .collect();
        if matches.len() != 1
            || !matches!(&link.terminal, Terminal::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
        {
            return None;
        }
        let field = matches[0];
        let realization = rows::field_realization(field)?;
        let mut column = StageColumn::new(
            position as i64,
            &field.column,
            link.canonical.r#ref.clone().into(),
            realization,
        );
        column.field = Some(field.clone());
        column.source_port = Some(link.canonical.r#ref.clone().into());
        return Some(Read::StageColumn(Arc::new(column)));
    }
    let group = match scan {
        Scan::Named(s) => unit_group(&s.body, position),
        Scan::Stage(s) => unit_group(&Unit::Row(s.body.clone()), position),
        Scan::Join(s) => unit_group(&Unit::Join(s.body.clone()), position),
        _ => None,
    };
    if let Some(group) = group {
        let ports: Vec<_> = plan
            .stage_ports
            .iter()
            .filter(|item| Arc::ptr_eq(&item.r#ref, port))
            .collect();
        if ports.len() != 1 {
            return None;
        }
        let read = unnesting::nested_read(
            Some(&group),
            position as i64,
            &PortObject::Stage(ports[0].clone()),
            Some(scan.symbol()),
        )
        .ok()?;
        return Some(Read::NestedRead(read));
    }
    match scan {
        Scan::Named(scan) => {
            let link = &scan.binding.bindings[position];
            let column = unit_column(&scan.body, position);
            if !column.terminal.is(terminal_ref(&link.terminal)) {
                return None;
            }
            Some(Read::StageColumn(Arc::new(moved(
                &column,
                position,
                format!("c{position}"),
            ))))
        }
        Scan::Input(_) => None,
        Scan::Join(scan) => {
            let reference = &scan.tail.project().ports[position];
            let matches: Vec<_> = scan
                .body
                .columns
                .iter()
                .filter(|item| Arc::ptr_eq(item.port_ref(), reference))
                .collect();
            let [item] = matches.as_slice() else {
                return None;
            };
            let (column, label) = match item {
                joining::JoinOutput::Withheld(_) => return None,
                joining::JoinOutput::Column(c) => (&c.column, &c.label),
                joining::JoinOutput::Group(c) => (&c.column, &c.label),
            };
            Some(Read::StageColumn(Arc::new(moved(
                column,
                position,
                label.clone(),
            ))))
        }
        Scan::Stage(scan) => {
            let column = scan.body.columns[position].column();
            Some(Read::StageColumn(Arc::new(moved(
                column,
                position,
                format!("c{position}"),
            ))))
        }
        Scan::Source(_) | Scan::Result(_) => {
            panic!("AssertionError: a stage scans a source, a named use, a stage or a JOIN")
        }
    }
}

/// The realized maps a JOIN input reads (`_join_input`'s and `_join_body`'s positional maps).
pub struct JoinMaps<'a> {
    pub uses_by_ref: &'a HashMap<Arc<Ref>, Arc<ScopeUse>>,
    pub source_refs: &'a HashMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    pub by_definition: &'a HashMap<Arc<Ref>, Unit>,
    pub by_join: &'a HashMap<Arc<Ref>, Arc<joining::JoinBody>>,
    pub join_inputs: &'a HashMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    pub join_ports: &'a HashMap<Arc<Ref>, Arc<ProjectSQLJoinPort>>,
}

/// `join_ports[reference]` (KeyError: a retained JOIN port is always mapped).
fn join_port(maps: &JoinMaps<'_>, reference: &Arc<Ref>) -> Arc<ProjectSQLJoinPort> {
    maps.join_ports
        .get(reference)
        .cloned()
        .unwrap_or_else(|| panic!("KeyError: join port"))
}

/// py: `_project/project_sql_emission_ast.py:1531`
/// One JOIN input relation and the exact pre-match column it publishes. `inline` is the
/// realized body of a capturing let this input executes LATERAL; it is never a CTE, so it
/// replaces the named producer.
pub fn _join_input(
    ast: &Ast,
    request: &PreparedEmission,
    join: &ProjectSQLJoin,
    reference: &Arc<Ref>,
    maps: &JoinMaps<'_>,
    inline: Option<Unit>,
    unnest: Option<&Arc<ProjectSQLUnnest>>,
) -> Result<Arc<joining::JoinInput>, Arc<Blocker>> {
    use StageColumnOrNestedRead as Read;
    let original = maps
        .join_inputs
        .get(reference)
        .cloned()
        .unwrap_or_else(|| panic!("KeyError: join input"));
    let alias = SQLSymbol::new(
        0,
        original.r#ref.clone(),
        format!("m{}", original.r#ref.position),
    );
    let mut r#use = None;
    let producer: Producer;
    let mut source_ref = None;
    let mut reads: Vec<Read> = Vec::new();
    if let Some(binding_use) = &original.binding_use {
        let bound = match maps.uses_by_ref.get(binding_use) {
            Some(u) if Arc::ptr_eq(&u.original.consumer, &join.definition) => u.clone(),
            _ => {
                return Err(problem(
                    "PIE-B1001",
                    "internal_join_input_use_not_bound",
                    &original.r#ref,
                    None,
                ));
            }
        };
        r#use = Some(bound.clone());
        if let Some(source) = maps.source_refs.get(&bound.original.producer) {
            let owner = source.source.owner();
            let matches: Vec<&Arc<BoundSource>> = request
                .sources
                .iter()
                .filter(|item| Arc::ptr_eq(&item.owner, &owner))
                .collect();
            let [table] = matches.as_slice() else {
                return Err(problem(
                    "PIE-B1001",
                    "source_mapping_missing",
                    &source.r#ref,
                    None,
                ));
            };
            producer = Producer::Source((*table).clone());
            source_ref = Some(source.r#ref.clone());
            for (position, port_ref) in original.ports.iter().enumerate() {
                let link = &bound.bindings[position];
                let fields: Vec<_> = table
                    .fields
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.field, &link.canonical.field))
                    .collect();
                if fields.len() != 1
                    || !matches!(&link.terminal, Terminal::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                {
                    // A field the contract leaves out is at its source, where the incomplete
                    // mapping is reported.
                    let location = fields
                        .is_empty()
                        .then(|| ast.get(source.declaration).span.clone());
                    return Err(problem(
                        "PIE-B1001",
                        "contract_field_missing",
                        port_ref,
                        location,
                    ));
                }
                let Some(realization) = rows::field_realization(fields[0]) else {
                    return Err(problem(
                        "PIE-B1004",
                        "join_input_storage_missing",
                        port_ref,
                        None,
                    ));
                };
                let mut column = StageColumn::new(
                    position as i64,
                    &fields[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(fields[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                column.scope = Some(alias.clone());
                reads.push(Read::StageColumn(Arc::new(column)));
            }
        } else {
            let Some(named) =
                inline.or_else(|| maps.by_definition.get(&bound.original.producer).cloned())
            else {
                return Err(problem(
                    "PIE-B1001",
                    "internal_named_producer_missing",
                    &original.r#ref,
                    None,
                ));
            };
            for (position, port_ref) in original.ports.iter().enumerate() {
                if let Some(group) = unit_group(&named, position) {
                    let read = unnesting::nested_read(
                        Some(&group),
                        position as i64,
                        &PortObject::Join(join_port(maps, port_ref)),
                        Some(&alias),
                    )?;
                    reads.push(Read::NestedRead(read));
                    continue;
                }
                let column = unit_column(&named, position);
                if !column
                    .terminal
                    .is(terminal_ref(&bound.bindings[position].terminal))
                {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_join_input_terminal_drift",
                        port_ref,
                        None,
                    ));
                }
                let mut read = moved(&column, position, format!("c{position}"));
                read.scope = Some(alias.clone());
                reads.push(Read::StageColumn(Arc::new(read)));
            }
            producer = Producer::Unit(named);
        }
    } else {
        let Some(body) = original
            .predecessor
            .as_ref()
            .and_then(|p| maps.by_join.get(p))
        else {
            return Err(problem(
                "PIE-B1001",
                "internal_join_predecessor_missing",
                &original.r#ref,
                None,
            ));
        };
        for (position, port_ref) in original.ports.iter().enumerate() {
            let column = &body.columns[position];
            let port = join_port(maps, port_ref);
            if !Arc::ptr_eq(column.port_ref(), &port.source) {
                return Err(problem(
                    "PIE-B1001",
                    "internal_join_predecessor_port_drift",
                    port_ref,
                    None,
                ));
            }
            match column {
                joining::JoinOutput::Group(group) => {
                    let read = unnesting::nested_read(
                        Some(&GroupColumn::Result(group.clone())),
                        position as i64,
                        &PortObject::Join(port),
                        Some(&alias),
                    )?;
                    reads.push(Read::NestedRead(read));
                }
                joining::JoinOutput::Withheld(withheld) => {
                    let Some(read) = &withheld.read else {
                        return Err(problem(
                            "PIE-B1001",
                            "internal_unnest_source_not_nested",
                            port_ref,
                            None,
                        ));
                    };
                    reads.push(Read::NestedRead(moved_nested(
                        read,
                        position,
                        PortObject::Join(port),
                        Some(alias.clone()),
                    )));
                }
                joining::JoinOutput::Column(item) => {
                    let mut read = moved(&item.column, position, item.label.clone());
                    read.scope = Some(alias.clone());
                    reads.push(Read::StageColumn(Arc::new(read)));
                }
            }
        }
        producer = Producer::Unit(Unit::Join(body.clone()));
    }
    let mut columns = Vec::new();
    for (position, port_ref) in original.ports.iter().enumerate() {
        let port = join_port(maps, port_ref);
        if let Some(unnest) = unnest
            && original.ordinal == 0
            && Arc::ptr_eq(port_ref, &unnest.source)
        {
            let read = match &reads[position] {
                Read::NestedRead(read) => {
                    moved_nested(read, position, PortObject::Join(port), Some(alias.clone()))
                }
                Read::StageColumn(_) => {
                    let group = match &producer {
                        Producer::Unit(unit) => unit_group(unit, position),
                        _ => panic!("AttributeError: a source has no columns"),
                    };
                    unnesting::nested_read(
                        group.as_ref(),
                        position as i64,
                        &PortObject::Join(port),
                        Some(&alias),
                    )?
                }
            };
            columns.push(Read::NestedRead(read));
            continue;
        }
        match &reads[position] {
            Read::NestedRead(read) => columns.push(Read::NestedRead(read.clone())),
            Read::StageColumn(read) => {
                let realization = joining::port_realization(&port, read, false, false)
                    .map_err(|(code, detail)| problem(code, detail, port_ref, None))?;
                let mut column = (**read).clone();
                column.realization = Some(realization);
                columns.push(Read::StageColumn(Arc::new(column)));
            }
        }
    }
    Ok(Arc::new(joining::JoinInput {
        original: original.clone().into(),
        ordinal: original.ordinal,
        r#use,
        producer,
        symbol: alias,
        columns,
        ports: original.ports.iter().map(|p| p.clone().into()).collect(),
        source: source_ref.map(Into::into),
        lost_field: false,
    }))
}

/// A JOIN right input that executes a capturing let LATERAL over the realized left input:
/// `Ok(None)` when the input executes none (`_join_body`'s `lateral`).
pub type Lateral<'a> = dyn FnMut(&Arc<Ref>, &Arc<joining::JoinInput>, &mut Uses) -> Result<Option<Unit>, Arc<Blocker>>
    + 'a;

/// The Unnest child leaf tags a JOIN reads (`_join_body`).
pub const UNNEST_LEAVES: &[&str] = &[
    "Int",
    "Bool",
    "Text",
    "Float",
    "Decimal",
    "Date",
    "Timestamp",
    "UUID",
];

/// py: `_project/project_sql_emission_ast.py:1737`
/// Realize one JOIN occurrence as its own closed generated SELECT. `lateral` realizes a right
/// input that executes a capturing let over the realized left input (LATERAL).
pub fn _join_body(
    ast: &Ast,
    request: &PreparedEmission,
    join: &Arc<ProjectSQLJoin>,
    index: i64,
    maps: &JoinMaps<'_>,
    equalities: &HashMap<Arc<Ref>, Arc<ProjectSQLRelationshipMatch>>,
    uses: &mut Uses,
    mut lateral: Option<&mut Lateral<'_>>,
) -> Result<Arc<joining::JoinBody>, Arc<Blocker>> {
    let _frame = crate::frames::enter("_join_body");
    use StageColumnOrNestedRead as Read;
    let plan = request_plan(request);
    let family = request.family.as_str();
    let unnests: Vec<&Arc<ProjectSQLUnnest>> = plan
        .unnests
        .iter()
        .filter(|value| Arc::ptr_eq(&value.join, &join.r#ref))
        .collect();
    if unnests.len() > 1 {
        return Err(problem(
            "PIE-B1001",
            "internal_unnest_join_ambiguity",
            &join.r#ref,
            None,
        ));
    }
    let unnest = unnests.first().copied();
    let mut inputs: Vec<Arc<joining::JoinInput>> = Vec::new();
    for reference in [&join.inputs.0, &join.inputs.1] {
        if let Some(unnest) = unnest
            && Arc::ptr_eq(reference, &unnest.input)
        {
            if inputs.is_empty() {
                return Err(problem(
                    "PIE-B1001",
                    "internal_unnest_without_left_input",
                    reference,
                    None,
                ));
            }
            let original = maps
                .join_inputs
                .get(reference)
                .cloned()
                .unwrap_or_else(|| panic!("KeyError: join input"));
            let bound = match original
                .binding_use
                .as_ref()
                .and_then(|u| maps.uses_by_ref.get(u))
            {
                Some(u) if Arc::ptr_eq(&u.original.consumer, &join.definition) => u.clone(),
                _ => {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_unnest_input_use_not_bound",
                        reference,
                        None,
                    ));
                }
            };
            let left = inputs[0].clone();
            let positions: Vec<usize> = left
                .ports
                .iter()
                .enumerate()
                .filter(|(_, port)| port.is(&unnest.source))
                .map(|(i, _)| i)
                .collect();
            let [position] = positions.as_slice() else {
                return Err(problem(
                    "PIE-B1001",
                    "internal_unnest_source_not_in_left_input",
                    &unnest.r#ref,
                    None,
                ));
            };
            if !matches!(left.columns[*position], Read::NestedRead(_)) {
                return Err(problem(
                    "PIE-B1001",
                    "internal_unnest_source_not_nested",
                    &unnest.r#ref,
                    None,
                ));
            }
            let terminals: Vec<PlanRef> = bound
                .bindings
                .iter()
                .map(|binding| terminal_plan_ref(&binding.terminal))
                .collect();
            let producer =
                unnesting::realize_unnest(&unnest.clone().into(), &left, join.kind, &terminals)?;
            let refused = producer.columns.iter().any(|column| {
                let realization = column.column.realization();
                !UNNEST_LEAVES.contains(&realization.tag.as_str())
                    || realization.tag == "Text" && !positive_text_width(&realization.domain)
            });
            if refused {
                return Err(problem(
                    "PIE-B1003",
                    "unnest_child_type_not_admitted",
                    &unnest.r#ref,
                    None,
                ));
            }
            let alias = SQLSymbol::new(
                0,
                original.r#ref.clone(),
                format!("m{}", original.r#ref.position),
            );
            if original.ports.len() != producer.columns.len() {
                panic!("ValueError: zip() arguments differ in length");
            }
            let mut columns = Vec::new();
            for (reference, element) in original.ports.iter().zip(&producer.columns) {
                let realization = joining::port_realization(
                    &join_port(maps, reference),
                    &element.column,
                    false,
                    false,
                )
                .map_err(|(code, detail)| problem(code, detail, reference, None))?;
                let mut column = (*element.column).clone();
                column.realization = Some(realization);
                column.scope = Some(alias.clone());
                columns.push(Read::StageColumn(Arc::new(column)));
            }
            inputs.push(Arc::new(joining::JoinInput {
                original: original.clone().into(),
                ordinal: original.ordinal,
                r#use: Some(bound),
                producer: Producer::Unnest(producer),
                symbol: alias,
                columns,
                ports: original.ports.iter().map(|p| p.clone().into()).collect(),
                source: None,
                lost_field: false,
            }));
            continue;
        }
        let mut inline = None;
        if let Some(lateral) = lateral.as_deref_mut()
            && !inputs.is_empty()
        {
            inline = lateral(reference, &inputs[0], uses)?;
        }
        inputs.push(_join_input(
            ast, request, join, reference, maps, inline, unnest,
        )?);
    }
    let [left, right] = inputs.as_slice() else {
        panic!("ValueError: a JOIN has two inputs");
    };
    let mut available: IndexMap<Arc<Ref>, Read> = IndexMap::new();
    for item in [left, right] {
        for (port_ref, column) in item.ports.iter().zip(&item.columns) {
            available.insert(port_ref.project_ref().clone(), column.clone());
        }
    }
    let mut matches: Vec<Arc<joining::JoinEquality>> = Vec::new();
    for reference in &join.equalities {
        let original = match equalities.get(reference) {
            Some(o) if Arc::ptr_eq(&o.join, &join.r#ref) => o.clone(),
            _ => {
                return Err(problem(
                    "PIE-B1001",
                    "internal_relationship_equality_not_retained",
                    &join.r#ref,
                    None,
                ));
            }
        };
        let (Some(first), Some(second)) = (
            available.get(&original.left),
            available.get(&original.right),
        ) else {
            return Err(problem(
                "PIE-B1001",
                "internal_relationship_equality_outside_pre_match_scope",
                reference,
                None,
            ));
        };
        let (Read::StageColumn(first), Read::StageColumn(second)) = (first, second) else {
            panic!("AttributeError: a nested read has no realization");
        };
        if first.realization().tag != second.realization().tag {
            return Err(problem(
                "PIE-B1002",
                "internal_relationship_equality_type_pair_drift",
                reference,
                None,
            ));
        }
        rows::equality_types(
            request.family.as_str(),
            &[first.realization(), second.realization()],
        )
        .map_err(|(code, detail)| problem(code, detail, reference, None))?;
        matches.push(Arc::new(joining::JoinEquality {
            original: original.clone().into(),
            left: first.clone(),
            right: second.clone(),
            left_port: original.left.clone().into(),
            right_port: original.right.clone().into(),
            left_scope: first.scope.clone(),
            right_scope: second.scope.clone(),
        }));
    }
    let site_span = || {
        join.site
            .as_ref()
            .map(|site| ast.get(site.occurrence).span.clone())
    };
    let mut predicate = None;
    if let Some(on) = &join.on {
        let local_reads: HashSet<&Arc<Ref>> = plan
            .expressions
            .iter()
            .filter_map(|expression| match expression {
                E::ProjectSQLAny(any)
                    if Arc::ptr_eq(
                        &crate::_project::project_sql_emission_contract::site_block(&any.site),
                        &join.r#ref,
                    ) =>
                {
                    Some(&any.r#use)
                }
                _ => None,
            })
            .collect();
        let mut readable: rows::RowScope = available
            .iter()
            .map(|(port, read)| (scope_key(port), scoped_read(read)))
            .collect();
        for block_use in &plan.expression_block_uses {
            if !local_reads.contains(&block_use.r#ref) {
                continue;
            }
            let Some(target) =
                _block_target(request, block_use, maps.by_definition, maps.source_refs)
            else {
                return Err(problem(
                    "PIE-B1001",
                    "internal_any_producer_missing",
                    &block_use.r#ref,
                    None,
                ));
            };
            readable.insert(scope_key(&block_use.r#ref), rows::Scoped::Target(target));
        }
        let value = rows::build_row_value(
            ast,
            request,
            &readable,
            on,
            uses,
            rows::ReferenceNode::Match,
            &rows::PlanCells::new(),
        )
        .map_err(|(code, detail)| {
            // No query of a project compares them, and a single file keeps the FULL JOIN rule.
            let typed = join.kind == AuthoredJoinKind::Full
                && matches!(
                    detail,
                    "comparison_types_not_admitted"
                        | "between_types_not_admitted"
                        | "membership_types_not_admitted"
                );
            let way = typed.then(|| joining::refused_full_way(ast, &plan, join, family, true));
            hinted_problem(code, detail, on, site_span(), way)
        })?;
        let realization = rows::realization_of(ast, &value, family);
        if realization.tag != "Bool"
            || !realization
                .domain
                .get("kind")
                .is_some_and(|kind| rows::str_is(kind, "bool01"))
        {
            return Err(problem(
                "PIE-B1002",
                "internal_match_condition_root_not_bool",
                on,
                None,
            ));
        }
        predicate = Some(value);
    }
    if matches.is_empty() && predicate.is_none() && join.kind != AuthoredJoinKind::Cross {
        return Err(problem(
            "PIE-B1004",
            "join_on_evidence_missing",
            &join.r#ref,
            None,
        ));
    }
    if join.kind == AuthoredJoinKind::Full
        && let Some((code, detail)) =
            joining::full_admissible(ast, &matches, predicate.as_ref(), family)
    {
        // Every FULL JOIN rule refusal is about its ON clause.
        let way = joining::refused_full_way(ast, &plan, join, family, false);
        return Err(hinted_problem(
            code,
            detail,
            &join.r#ref,
            site_span(),
            Some(way),
        ));
    }
    let membership = joining::MEMBERSHIP(join.kind);
    if membership.is_some() && predicate.is_none() && matches.is_empty() {
        return Err(problem(
            "PIE-B1004",
            "membership_condition_missing",
            &join.r#ref,
            None,
        ));
    }
    let mut columns = Vec::new();
    let ordered: Vec<&Read> = left.columns.iter().chain(&right.columns).collect();
    let carriers: Vec<&Arc<Ref>> = (left.ports.iter().chain(&right.ports))
        .map(PlanRef::project_ref)
        .collect();
    let rejected = joining::null_rejected_ports(ast, join.kind, &matches, predicate.as_ref());
    for (position, reference) in join.outputs.iter().enumerate() {
        let port = join_port(maps, reference);
        match ordered[position] {
            Read::NestedRead(read) => {
                if let Some(unnest) = unnest
                    && !Arc::ptr_eq(&port.source, read.port.r#ref())
                    && (!carriers.iter().any(|c| Arc::ptr_eq(c, &unnest.source))
                        || Arc::ptr_eq(read.port.r#ref(), &unnest.source))
                {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_unnest_withheld_port_drift",
                        reference,
                        None,
                    ));
                }
                let Some(group) = collecting::original_group(&read.group) else {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_collect_read_drift",
                        reference,
                        None,
                    ));
                };
                let Some(retained) = _retained_group(&plan, join, &group, maps.by_join) else {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_collect_read_drift",
                        reference,
                        None,
                    ));
                };
                let export = PortObject::Join(port.clone());
                if retained {
                    columns.push(joining::JoinOutput::Group(collecting::carry_group(
                        read,
                        &export,
                        position as i64,
                        false,
                        &export,
                        None,
                    )));
                } else {
                    columns.push(joining::JoinOutput::Withheld(Arc::new(
                        unnesting::WithheldPort {
                            position: position as i64,
                            port: export,
                            read: Some(read.clone()),
                        },
                    )));
                }
            }
            Read::StageColumn(read) => {
                let proved = rejected.contains(&PlanRef::Project(carriers[position].clone()));
                let realization = joining::port_realization(&port, read, true, proved)
                    .map_err(|(code, detail)| problem(code, detail, reference, None))?;
                let label = format!("c{position}");
                let mut column = moved(read, position, label.clone());
                column.terminal = port.r#ref.clone().into();
                column.realization = Some(realization);
                column.scope = None;
                columns.push(joining::JoinOutput::Column(Arc::new(joining::JoinColumn {
                    position: position as i64,
                    port: port.clone().into(),
                    r#match: join_port(maps, carriers[position]).into(),
                    label: label.clone(),
                    symbol: SQLSymbol::new(position as i64 + 1, port.r#ref.clone(), label),
                    column: Arc::new(column),
                    scope: read.scope.clone(),
                    read: read.clone(),
                })));
            }
        }
    }
    let cte_columns = columns
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            joining::JoinOutput::Withheld(_) => None,
            joining::JoinOutput::Column(c) => Some(SQLSymbol::new(
                i as i64,
                c.port.r#ref.clone(),
                c.label.clone(),
            )),
            joining::JoinOutput::Group(c) => Some(SQLSymbol::new(
                i as i64,
                c.port().r#ref().clone(),
                c.label.clone(),
            )),
        })
        .collect();
    let latest = (predicate.as_ref())
        .filter(|_| ast.get(join.source.source.r#use.clause).asof)
        .and_then(|on| latest_tests(ast, left, right, on));
    Ok(Arc::new(joining::JoinBody {
        narrowed: None,
        join: join.clone().into(),
        index,
        inputs: (left.clone(), right.clone()),
        equalities: matches,
        predicate,
        latest,
        columns,
        symbol: SQLSymbol::new(index, join.r#ref.clone(), format!("p{index}")),
        cte_columns,
        membership,
        sentinel: membership.map(|_| join.r#ref.clone().into()),
    }))
}

/// `domain.get("kind") == "text"` with an int `max_characters` above zero.
pub fn positive_text_width(domain: &rows::Dict) -> bool {
    use pyvalue::json::Value;
    domain
        .get("kind")
        .is_some_and(|kind| rows::str_is(kind, "text"))
        && matches!(domain.get("max_characters"),
            Some(Value::Int(n)) if { let t = n.decimal_unlimited(); t != "0" && !t.starts_with('-') })
}

/// Whether a JOIN keeps a nested read as a whole group (an earlier reader needs it), or None
/// where Python's `collect_of` raises (`internal_collect_read_drift`).
fn _retained_group(
    plan: &ProjectSQLPlan,
    join: &ProjectSQLJoin,
    group: &collecting::CollectColumn,
    by_join: &HashMap<Arc<Ref>, Arc<joining::JoinBody>>,
) -> Option<bool> {
    use pietto_plan::_project::project_sql_plan_nested::collect_of;
    let nested_of = |value: &Arc<ProjectSQLPort>| -> Option<bool> {
        if value.field.evidence.resolved_type.nested.is_none() {
            return Some(false);
        }
        let collect = collect_of(plan, &value.r#ref).ok()?;
        Some(Arc::ptr_eq(&collect.r#ref, &group.collect.r#ref))
    };
    if plan.blocks.iter().any(|block| {
        Arc::ptr_eq(&block.definition, &join.definition) && block.kind.value() != "projection"
    }) {
        return Some(true);
    }
    for value in &plan.exports {
        if nested_of(value)? {
            return Some(true);
        }
    }
    // An earlier JOIN query that selects the list, for a later reader's list operation (S06).
    for value in &plan.all_exports {
        if Arc::ptr_eq(&value.owner, &join.definition) && nested_of(value)? {
            return Some(true);
        }
    }
    Some(plan.unnests.iter().any(|value| {
        Arc::ptr_eq(&value.collect, &group.collect.r#ref)
            && !Arc::ptr_eq(&value.join, &join.r#ref)
            && !by_join.contains_key(&value.join)
    }))
}

/// The scope key of a plan ref (`columns[ref]`).
fn scope_key(reference: &Arc<Ref>) -> rows::ScopeKey {
    rows::ScopeKey::Ref(PlanRef::Project(reference.clone()))
}

/// A stage read as the scope entry `build_row_value` reads.
fn scoped_read(read: &StageColumnOrNestedRead) -> rows::Scoped {
    match read {
        StageColumnOrNestedRead::StageColumn(c) => rows::Scoped::Column(c.clone()),
        StageColumnOrNestedRead::NestedRead(n) => rows::Scoped::Nested(n.clone()),
    }
}

/// py: `_project/project_sql_emission_ast.py:2081`
pub fn _join_node_count(unit: &joining::JoinBody) -> i64 {
    let count = |n: usize| i64::try_from(n).expect("fits i64");
    let mut total = 4 + 3 * count(unit.columns.len()) + 2 * count(unit.equalities.len());
    total += 3 * unit
        .columns
        .iter()
        .filter_map(|column| match column {
            joining::JoinOutput::Group(group) => Some(count(group.carriers.len()) - 1),
            _ => None,
        })
        .sum::<i64>();
    total += [&unit.inputs.0, &unit.inputs.1]
        .iter()
        .filter_map(|item| match &item.producer {
            Producer::Unnest(rows) => Some(unnesting::node_count(rows)),
            _ => None,
        })
        .sum::<i64>();
    if unit.membership.is_some() {
        total += 3;
    }
    if let Some(predicate) = &unit.predicate {
        total += _value_node_count(predicate);
    }
    total
}

/// py: `_project/project_sql_emission_ast.py:2100`
/// Each header parameter declaration the target refuses, in header order, read or not (see
/// the Python docstring).
pub fn _header_parameter_blockers(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    family: &str,
) -> Vec<Arc<Blocker>> {
    use pietto_plan::_project::project_sql_emission_parameters::{parameter_physical, physical};
    use pietto_project_core::_project::query_parameters::recovery_reads;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
    // R2 recovers on MySQL no parameter form that 0.1.11 refused (D77.67).
    let recovery = family == "mysql" && rows::RECOVERY_PROFILE.get();
    let unqualified = recovery
        && !plan.parameters.is_empty()
        && !matches!(
            plan.scope.selected_owner.definition,
            OccDef::Definition(definition) if recovery_reads(ast, definition)
        );
    plan.parameters
        .iter()
        .filter(|p| {
            parameter_physical(family, &p.tag).is_none()
                || unqualified
                || recovery && physical(family, &p.tag).is_none()
                || p.decimal.is_some_and(|(precision, scale)| {
                    !rows::decimal_fits_target(family, precision, scale)
                })
        })
        .map(|p| {
            Arc::new(Blocker::new(
                "PIE-B1003",
                "parameter_type_not_admitted",
                BlockerSubject::Other,
                Some(ast.get(p.declaration).span.clone()),
            ))
        })
        .collect()
}

/// `realize_rows`' result: Python returns a `RowRealization` or, for a plan with JOINs, SET or
/// VALUES bodies, a `JoinRealization`.
#[derive(Clone)]
pub enum Realized {
    Row(Arc<RowRealization>),
    Join(Arc<JoinRealization>),
}
impl Realized {
    /// `realization.problems`.
    pub fn problems(&self) -> &[Arc<Blocker>] {
        match self {
            Self::Row(r) => &r.problems,
            Self::Join(r) => &r.problems,
        }
    }
    /// `realization.fieldless`.
    pub fn fieldless(&self) -> &[Arc<Blocker>] {
        match self {
            Self::Row(r) => &r.fieldless,
            Self::Join(r) => &r.fieldless,
        }
    }
    /// `realization.query`.
    pub fn query(&self) -> Option<crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery> {
        use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
        match self {
            Self::Row(r) => r.query.clone().map(Q::SQLRowQuery),
            Self::Join(r) => r.query.clone().map(Q::SQLJoinQuery),
        }
    }
}

/// `RowRealization(tuple(problems), None)`.
fn refused(problems: Vec<Arc<Blocker>>) -> Realized {
    Realized::Row(Arc::new(RowRealization {
        problems,
        query: None,
        fieldless: Vec::new(),
    }))
}

/// A row value root of one stage, in rendering order: a plan expression, or a header parameter
/// as a window argument, a frame offset or a LIMIT.
#[derive(Clone)]
enum Root {
    Expression(Arc<Ref>),
    Window(Arc<ProjectSQLWindowArgument>),
    Count(Arc<ProjectSQLCountRead>),
}

/// One retained item a stage export takes (`claims`): its type is Python's dispatch.
#[derive(Clone)]
enum Item {
    Projection(Arc<ProjectSQLProjection>),
    Let(Arc<ProjectSQLLetValue>),
    Aggregate(Arc<ProjectSQLAggregateProjection>),
    Window(Arc<ProjectSQLWindowProjection>),
    Collect(Arc<ProjectSQLCollect>),
    /// The hidden port of a computed ORDER BY key.
    OrderKey(Arc<ProjectSQLResultPort>),
}
impl Item {
    /// `getattr(item, "expression", None)`.
    fn expression(&self) -> Option<&Arc<Ref>> {
        match self {
            Self::Projection(p) => Some(&p.expression),
            Self::Let(l) => Some(&l.expression),
            Self::OrderKey(p) => Some(&p.source),
            _ => None,
        }
    }
}

/// `_inline_target`'s answer: the read's target, None in another block of the reader, or
/// False when the let cannot be realized there.
enum InlineTarget {
    Target(rows::Scoped),
    Elsewhere,
    Failed,
}

/// `realize_rows`' growing results: what `add`, `fieldless.append` and `nodes +=` write.
#[derive(Default)]
struct Acc {
    problems: Vec<Arc<Blocker>>,
    fieldless: Vec<Arc<Blocker>>,
    nodes: i64,
    /// The nodes that calls write again for a placeholder in their argument, which `nodes` does
    /// not count.
    repeated: i64,
}

/// `realize_rows`' realized units (written only by a non-inline stage walk).
#[derive(Default)]
struct Out {
    units: Vec<Unit>,
    bodies: Vec<Unit>,
    by_definition: HashMap<Arc<Ref>, Unit>,
    by_join: HashMap<Arc<Ref>, Arc<joining::JoinBody>>,
}

/// The span of a plan expression site's occurrence (`site.occurrence.span`).
pub fn site_span(ast: &Ast, site: &ProjectSQLSite) -> Span {
    use pietto_plan::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
    use pietto_plan::py::SelectItemOrSatisfyingClause as A;
    let occurrence = |o: &O| match o {
        O::LetBinding(id) => ast.get(*id).span.clone(),
        O::WhereClause(id) => ast.get(*id).span.clone(),
        O::SelectItem(id) => ast.get(*id).span.clone(),
        O::OrderItem(id) => ast.get(*id).span.clone(),
    };
    match site {
        ProjectSQLSite::ProjectSQLExpressionSite(s) => occurrence(&s.occurrence),
        ProjectSQLSite::ProjectSQLJoinedSite(s) => occurrence(&s.occurrence),
        ProjectSQLSite::ProjectSQLMatchSite(s) => ast.get(s.occurrence).span.clone(),
        ProjectSQLSite::ProjectSQLAggregateSite(s) => match &s.occurrence {
            A::SelectItem(id) => ast.get(*id).span.clone(),
            A::SatisfyingClause(id) => ast.get(*id).span.clone(),
        },
        ProjectSQLSite::ProjectSQLQualifySite(s) => ast.get(s.occurrence).span.clone(),
    }
}

/// A site union of the plan records as the plan's `ProjectSQLSite`.
macro_rules! as_site {
    ($value:expr, $t:path, [$($v:ident),*]) => {{
        use $t as T;
        match $value {
            $(T::$v(x) => ProjectSQLSite::$v(x.clone()),)*
        }
    }};
}

/// `item.site` of a projection.
fn projection_site(item: &ProjectSQLProjection) -> ProjectSQLSite {
    as_site!(
        &item.site,
        pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421,
        [
            ProjectSQLExpressionSite,
            ProjectSQLJoinedSite,
            ProjectSQLAggregateSite
        ]
    )
}

/// `item.site` of a let value.
fn let_site(item: &ProjectSQLLetValue) -> ProjectSQLSite {
    as_site!(
        &item.site,
        pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite,
        [ProjectSQLExpressionSite, ProjectSQLJoinedSite]
    )
}

/// `item.site` of a filter.
fn filter_site(item: &ProjectSQLFilter) -> ProjectSQLSite {
    as_site!(
        &item.site,
        pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
        [
            ProjectSQLExpressionSite,
            ProjectSQLJoinedSite,
            ProjectSQLAggregateSite,
            ProjectSQLQualifySite
        ]
    )
}

/// `IndexMap` grouping of plan records by one ref, in plan order.
fn grouped<T>(items: &[Arc<T>], key: impl Fn(&T) -> &Arc<Ref>) -> HashMap<Arc<Ref>, Vec<Arc<T>>> {
    let mut result: HashMap<Arc<Ref>, Vec<Arc<T>>> = HashMap::new();
    for item in items {
        result
            .entry(key(item).clone())
            .or_default()
            .push(item.clone());
    }
    result
}

/// `{key(item): item for item in items}` (a later item wins).
fn indexed<T>(items: &[Arc<T>], key: impl Fn(&T) -> &Arc<Ref>) -> HashMap<Arc<Ref>, Arc<T>> {
    items
        .iter()
        .map(|item| (key(item).clone(), item.clone()))
        .collect()
}

/// One `realize_rows` walk: its plan indexes and its growing state.
struct Realizer<'a> {
    ast: &'a Ast,
    request: &'a Arc<PreparedEmission>,
    plan: Arc<ProjectSQLPlan>,
    family: &'a str,
    uses_by_consumer: HashMap<Arc<Ref>, Arc<ScopeUse>>,
    uses_by_ref: HashMap<Arc<Ref>, Arc<ScopeUse>>,
    source_refs: HashMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    lets: HashMap<Arc<Ref>, Arc<ProjectSQLLetValue>>,
    filters: HashMap<Arc<Ref>, Arc<ProjectSQLFilter>>,
    join_groups: IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLJoin>>>,
    tails: HashMap<Arc<Ref>, Arc<ProjectSQLJoinTail>>,
    join_inputs: HashMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    join_ports: HashMap<Arc<Ref>, Arc<ProjectSQLJoinPort>>,
    equalities: HashMap<Arc<Ref>, Arc<ProjectSQLRelationshipMatch>>,
    expression_by_ref: HashMap<Arc<Ref>, ProjectSQLExpression>,
    projections: HashMap<Arc<Ref>, Vec<Arc<ProjectSQLProjection>>>,
    stages: IndexMap<Arc<Ref>, Arc<ProjectSQLAggregation>>,
    aggregate_keys: HashMap<Arc<Ref>, Vec<Arc<ProjectSQLGroupKey>>>,
    aggregate_values: HashMap<Arc<Ref>, Vec<Arc<ProjectSQLAggregate>>>,
    aggregate_projections: HashMap<Arc<Ref>, Vec<Arc<ProjectSQLAggregateProjection>>>,
    window_blocks: IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLWindow>>>,
    window_policy: IndexMap<Arc<Ref>, Arc<ProjectSQLWindowPolicy>>,
    window_argument: IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLWindowArgument>>>,
    window_use: IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLWindowUse>>>,
    window_projection: HashMap<Arc<Ref>, Vec<Arc<ProjectSQLWindowProjection>>>,
    result_groups: IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLResultBoundary>>>,
    inline: HashSet<Arc<Ref>>,
    collect_reads: HashMap<Arc<Ref>, Vec<Arc<ProjectSQLCollect>>>,
    collected: HashSet<Arc<Ref>>,
    blocks_by_definition:
        HashMap<Arc<Ref>, (Arc<ScopeDefinition>, Vec<Arc<ProjectSQLSelectBlock>>)>,
    ranked: bool,
    producers: HashMap<Arc<Ref>, Arc<Ref>>,
    stage_ports: HashMap<Arc<Ref>, Arc<ProjectSQLStagePort>>,
    acc: RefCell<Acc>,
    out: RefCell<Out>,
}

impl Realizer<'_> {
    /// `add(code, detail, subject, location)`.
    fn add(&self, code: &str, detail: &str, subject: &Ref, location: Option<Span>) {
        self.acc
            .borrow_mut()
            .problems
            .push(problem(code, detail, subject, location));
    }

    /// `add(...)` of a subject that is no plan ref (`_ref` reads it as the selected plan).
    fn add_other(&self, code: &str, detail: &str) {
        self.acc.borrow_mut().problems.push(Arc::new(Blocker::new(
            code,
            detail,
            BlockerSubject::Other,
            None,
        )));
    }

    fn push(&self, blocker: Arc<Blocker>) {
        self.acc.borrow_mut().problems.push(blocker);
    }

    fn nodes(&self, count: i64) {
        self.acc.borrow_mut().nodes += count;
    }

    fn selected(&self, definition: &ScopeDefinition) -> bool {
        Arc::ptr_eq(
            &definition.original.entry.owner(),
            &self.plan.scope.selected_owner,
        )
    }

    /// Each stage body's (column roots, predicate roots) in stage order.
    fn stage_roots(
        &self,
        definition: &ScopeDefinition,
        blocks: &[Arc<ProjectSQLSelectBlock>],
    ) -> Vec<(Vec<Root>, Vec<Root>)> {
        let stage = self.stages.get(&definition.original.r#ref);
        let mut result = Vec::new();
        for block in blocks {
            match block.kind.value() {
                "let" => result.push((
                    vec![Root::Expression(self.lets[&block.r#ref].expression.clone())],
                    vec![],
                )),
                "where" | "satisfying" | "qualify" => result.push((
                    vec![],
                    vec![Root::Expression(
                        self.filters[&block.r#ref].predicate.clone(),
                    )],
                )),
                "aggregate" => {
                    let stage = stage.expect("AssertionError: an aggregate block has its stage");
                    let values = self.aggregate_values.get(&stage.r#ref);
                    let values = values.map_or(&[][..], Vec::as_slice);
                    // Each SELECT of MySQL's grouping sets writes every operand.
                    let selects =
                        crate::_project::project_sql_emission_grouping_sets::planned_selects(
                            self.ast,
                            self.family,
                            stage,
                            values,
                        );
                    let arguments = std::iter::repeat_n(values, selects)
                        .flatten()
                        .flat_map(|value| {
                            // MySQL's guarded sum and a Float total write their operands again.
                            let function = grouping::function_name(self.ast, &value.source);
                            let tag = (value.arguments.first())
                                .and_then(|argument| rows::_planned(&self.plan, argument))
                                .and_then(rows::value_tag);
                            let function = function.as_deref().unwrap_or_default();
                            let writings =
                                1 + grouping::sum_repeats(self.family, function, tag.as_deref());
                            std::iter::repeat_n(value.arguments.iter().cloned(), writings)
                                .flatten()
                                .chain(value.order_by.iter().cloned())
                        })
                        .map(Root::Expression)
                        .collect();
                    result.push((arguments, vec![]));
                }
                "window" => {
                    // Header-parameter window arguments and frame offsets, in column and call
                    // order, then the offsets that the WINDOW clause writes.
                    let (mut roots, mut last) = (Vec::new(), Vec::new());
                    for window in self.window_blocks.get(&block.r#ref).into_iter().flatten() {
                        let arguments = self.window_argument.get(&window.r#ref);
                        let policy = self.window_policy.get(&window.r#ref);
                        let function = windowing::function_identity(self.ast, window);
                        let function = function.as_deref().unwrap_or_default();
                        // A guard's placeholder stands first.
                        let guard = policy.and_then(|policy| {
                            windowing::planned_guard(self.ast, self.family, function, policy)
                        });
                        let read = guard.and_then(|(_, read)| read);
                        roots.extend(read.cloned().map(Root::Count));
                        roots.extend(
                            (arguments.into_iter().flatten())
                                .filter(|argument| argument.parameter.is_some())
                                .cloned()
                                .map(Root::Window),
                        );
                        let arguments = arguments.map_or(&[][..], |found| found.as_slice());
                        let after =
                            windowing::planned_frame_last(function, guard.is_some(), arguments);
                        (if after { &mut last } else { &mut roots }).extend(
                            (policy.into_iter())
                                .flat_map(|policy| &policy.frame_parameters)
                                .cloned()
                                .map(Root::Count),
                        );
                    }
                    result.push((roots, last));
                }
                _ => {
                    // A captured let collected here renders inside its lateral, after the
                    // SELECT list, in column order (D-S08-5).
                    let mut roots: Vec<Root> = self
                        .projections
                        .get(&block.r#ref)
                        .into_iter()
                        .flatten()
                        .map(|p| Root::Expression(p.expression.clone()))
                        .collect();
                    // The computed ORDER BY keys follow the exports in the SELECT list.
                    roots.extend(
                        (resulting::projection_terminals(&self.plan, &block.r#ref).into_iter())
                            .filter(|port| matches!(port.key, Key::OrderKey(_)))
                            .map(|port| Root::Expression(port.source.clone())),
                    );
                    for value in self.collect_reads.get(&block.r#ref).into_iter().flatten() {
                        if self.inline.contains(&value.producer) {
                            roots.extend(self.let_roots(&value.producer));
                        }
                    }
                    // The LIMIT of the result over this projection renders last.
                    let boundaries = self.result_groups.get(&definition.original.r#ref);
                    let limits = (self.plan.result_limits.iter())
                        .filter(|limit| {
                            (boundaries.into_iter().flatten())
                                .any(|boundary| Arc::ptr_eq(&boundary.r#ref, &limit.boundary))
                        })
                        .filter_map(|limit| limit.parameter.clone().map(Root::Count))
                        .collect();
                    result.push((roots, limits));
                }
            }
        }
        result
    }

    /// The value roots of a capturing let, in rendering order.
    fn let_roots(&self, producer: &Arc<Ref>) -> Vec<Root> {
        let (definition, blocks) = &self.blocks_by_definition[producer];
        let parts = self.stage_roots(definition, blocks);
        nested_roots(&parts, parts.len())
    }

    /// The capturing let whose body stands in place of `node`.
    fn inline_let(&self, node: &ProjectSQLExpression) -> Option<&Arc<Ref>> {
        let producer = self.producers.get(inline_read_use(node)?)?;
        self.inline.contains(producer).then_some(producer)
    }

    /// What the SQL writes of the capturing let that `node` reads.
    fn let_size(
        &self,
        node: &ProjectSQLExpression,
    ) -> Result<rows::WrittenSize, pietto_plan::_project::project_sql_plan::Raised> {
        let mut size = rows::WrittenSize::default();
        for root in self
            .inline_let(node)
            .map_or_else(Vec::new, |p| self.let_roots(p))
        {
            size.add(match root {
                Root::Expression(root) => {
                    rows::written_size(self.ast, &self.plan, self.family, &root, &|node| {
                        self.let_size(node)
                    })?
                }
                Root::Window(_) | Root::Count(_) => rows::WrittenSize {
                    placeholders: 1,
                    repeated: 0,
                    nodes: 1,
                },
            });
        }
        Ok(size)
    }

    /// How often the SQL of a block writes one of its reads.
    fn writings(
        &self,
        definition: &ScopeDefinition,
        block: &Arc<ProjectSQLSelectBlock>,
        r#use: &Arc<Ref>,
    ) -> usize {
        let parts = self.stage_roots(definition, std::slice::from_ref(block));
        (nested_roots(&parts, parts.len()).iter())
            .filter_map(|root| match root {
                Root::Expression(root) => {
                    rows::rendered_tree_nodes(self.ast, &self.plan, self.family, root, &|node| {
                        self.let_size(node)
                    })
                    .ok()
                }
                Root::Window(_) | Root::Count(_) => None,
            })
            .flatten()
            .filter(|node| inline_read_use(node).is_some_and(|read| Arc::ptr_eq(read, r#use)))
            .count()
    }

    /// The native occurrences of one root, in rendering order (Python's `collect`).
    fn collect(&self, reference: &Root, occurrences: &mut Vec<(Original, Option<&'static str>)>) {
        use pietto_plan::_project::project_sql_emission_parameters as parameters;
        let reference = match reference {
            Root::Window(argument) => {
                let parameter = argument.parameter.as_ref().expect("a parameter argument");
                let physical = parameters::parameter_physical(self.family, &parameter.tag);
                occurrences.push((Original::WindowArgument(argument.clone()), physical));
                return;
            }
            Root::Count(read) => {
                let physical = parameters::parameter_physical(self.family, &read.parameter.tag);
                occurrences.push((Original::Count(read.clone()), physical));
                return;
            }
            Root::Expression(reference) => reference,
        };
        // The size comes first: calls that repeat an argument multiply it at each level, so the
        // walks below stay within the limits.
        let let_size = |node: &ProjectSQLExpression| self.let_size(node);
        let walked = rows::written_size(self.ast, &self.plan, self.family, reference, &let_size)
            .and_then(|size| {
                let limits = resource_limits(self.request);
                let mut acc = self.acc.borrow_mut();
                acc.repeated = acc.repeated.saturating_add(size.repeated);
                let placeholders = size.placeholders.saturating_add(occurrences.len() as i64);
                let exceeded = if placeholders > limits.parameters {
                    Some("parameter_occurrence_limit_exceeded")
                } else {
                    (acc.repeated > limits.nodes).then_some("generated_structure_limit_exceeded")
                };
                if let Some(detail) = exceeded {
                    if !acc.problems.iter().any(|problem| problem.detail == detail) {
                        acc.problems.push(plan_blocker("PIE-B1007", detail));
                    }
                    return Ok(None);
                }
                Ok(Some((
                    rows::rendered_constant_chains(
                        self.ast,
                        &self.plan,
                        self.family,
                        reference,
                        &let_size,
                    )?,
                    rows::rendered_tree_nodes(
                        self.ast,
                        &self.plan,
                        self.family,
                        reference,
                        &let_size,
                    )?,
                )))
            });
        let (chains, rendered) = match walked {
            Ok(Some(walked)) => walked,
            Ok(None) => return,
            Err(raised) => {
                assert!(
                    raised.class == "ValueError",
                    "{}: {}",
                    raised.class,
                    raised.message
                );
                self.add(
                    "PIE-B1008",
                    "internal_expression_tree_structure",
                    reference,
                    None,
                );
                return;
            }
        };
        // Parameter reads join the literal chains in the one rendering order; an inline let's
        // own native occurrences render at its read, after a membership read's left value (an
        // inner read's let closes first).
        let inline_key = |start: usize, node: &ProjectSQLExpression| {
            let value = match node {
                E::ProjectSQLRelationMembership(m) => Some(&m.value),
                _ => None,
            };
            let end = start
                + value.map_or(0, |value| {
                    rows::rendered_tree_nodes(self.ast, &self.plan, self.family, value, &let_size)
                        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message))
                        .len()
                });
            (end as i64, 1, -(start as i64))
        };
        enum Leaf {
            Chain(Arc<Ref>, Original),
            Node(ProjectSQLExpression),
        }
        let mut native: Vec<((i64, i64, i64), Leaf)> = Vec::new();
        for (position, chain, leaf) in chains {
            native.push(((position as i64, 0, 0), Leaf::Chain(chain, leaf)));
        }
        for (position, node) in rendered.iter().enumerate() {
            if matches!(node, E::ProjectSQLParameterRead(_)) {
                native.push(((position as i64, 0, 0), Leaf::Node(node.clone())));
            }
        }
        for (position, node) in rendered.iter().enumerate() {
            if self.inline_let(node).is_some() {
                native.push((inline_key(position, node), Leaf::Node(node.clone())));
            }
        }
        native.sort_by_key(|item| item.0);
        for (_, leaf) in native {
            match leaf {
                Leaf::Node(node) if INLINE_READS(&node) => {
                    let producer = self.inline_let(&node).expect("a read of an inline let");
                    for inner in self.let_roots(producer) {
                        self.collect(&inner, occurrences);
                    }
                }
                Leaf::Node(E::ProjectSQLParameterRead(read)) => {
                    let physical = parameters::parameter_physical(self.family, &read.parameter.tag);
                    occurrences.push((
                        Original::Expression(E::ProjectSQLParameterRead(read)),
                        physical,
                    ));
                }
                Leaf::Node(_) => unreachable!("only reads are collected as nodes"),
                Leaf::Chain(chain, leaf) => {
                    if let Some((code, detail)) =
                        parameters::chain_problem(self.ast, &self.plan, &chain, self.family)
                    {
                        let Original::Expression(expression) = &leaf else {
                            unreachable!("a project chain leaf is a plan expression")
                        };
                        let site = Some(site_span(self.ast, &expression.site()));
                        self.push(chain_refusal(
                            self.ast,
                            (code, detail),
                            &chain,
                            Some(&leaf),
                            site,
                        ));
                    } else if let Original::Expression(E::ProjectSQLBoundLiteral(_)) = &leaf {
                        let tag = parameters::tag_of(self.ast, &leaf)
                            .expect("AssertionError: a bound literal has its tag")
                            .to_owned();
                        let physical = parameters::physical(self.family, &tag)
                            .unwrap_or_else(|| panic!("KeyError: {tag:?}"));
                        occurrences.push((leaf, Some(physical)));
                    }
                }
            }
        }
    }

    /// Realize one definition's stage bodies; a capturing let is inline (see the Python
    /// docstring). None where a problem refused it.
    fn realize_stages(
        &self,
        definition: &Arc<ScopeDefinition>,
        blocks: &[Arc<ProjectSQLSelectBlock>],
        joined: &[Arc<ProjectSQLJoin>],
        captures: Option<&IndexMap<Arc<Ref>, Arc<rows::SQLCaptureScope>>>,
        uses: &mut Uses,
    ) -> Option<Vec<Unit>> {
        let _frame = crate::frames::enter("realize_stages");
        use StageColumnOrNestedRead as Read;
        let ast = self.ast;
        let plan = &*self.plan;
        let family = self.family;
        let definition_ref = &definition.original.r#ref;
        let mut inline_bodies: Vec<Unit> = Vec::new();
        let binding = self.uses_by_consumer.get(definition_ref);
        let mut previous: Option<Arc<RowBody>> = None;
        for (index, block) in blocks.iter().enumerate() {
            let scan = if index == 0 && !joined.is_empty() {
                let tail = self.tails[definition_ref].clone();
                let body = self.out.borrow().by_join[&joined[joined.len() - 1].r#ref].clone();
                Scan::Join(Arc::new(RowJoinUse {
                    body,
                    symbol: SQLSymbol::new(
                        0,
                        tail.r#ref.clone(),
                        format!("t{}", tail.r#ref.position),
                    ),
                    tail: tail.into(),
                }))
            } else if index == 0 {
                let binding = binding.expect("AssertionError: a first stage reads its use");
                let r#use = binding.original.clone();
                let alias =
                    SQLSymbol::new(0, r#use.r#ref.clone(), format!("s{}", r#use.r#ref.position));
                if let Some(source) = self.source_refs.get(&r#use.producer) {
                    let owner = source.source.owner();
                    let matches: Vec<&Arc<BoundSource>> = self
                        .request
                        .sources
                        .iter()
                        .filter(|s| Arc::ptr_eq(&s.owner, &owner))
                        .collect();
                    let [table] = matches.as_slice() else {
                        self.add("PIE-B1001", "source_mapping_missing", &source.r#ref, None);
                        return None;
                    };
                    Scan::Source(Arc::new(RowScan {
                        source: source.clone().into(),
                        realization: (*table).clone(),
                        r#use,
                        symbol: alias,
                        binding: binding.clone(),
                    }))
                } else {
                    let producer = self
                        .out
                        .borrow()
                        .by_definition
                        .get(&r#use.producer)
                        .cloned();
                    let Some(producer) = producer else {
                        self.add(
                            "PIE-B1001",
                            "internal_named_producer_missing",
                            &r#use.r#ref,
                            None,
                        );
                        return None;
                    };
                    Scan::Named(Arc::new(RowNamedUse {
                        body: producer,
                        r#use,
                        symbol: alias,
                        binding: binding.clone(),
                    }))
                }
            } else {
                // `t<n>` counts blocks here and JOIN tails above: a stage of a let whose captured
                // fields read a row of that name is `b<n>`, or it would hide the row from them.
                let mut name = format!("t{}", block.r#ref.position);
                if captures.is_some_and(|c| c.values().any(|scope| scope.alias.name == name)) {
                    name = format!("b{}", block.r#ref.position);
                }
                Scan::Stage(Arc::new(RowStageUse {
                    body: previous
                        .clone()
                        .expect("AssertionError: a later stage has a previous"),
                    block: block.clone().into(),
                    symbol: SQLSymbol::new(0, block.r#ref.clone(), name),
                }))
            };
            let reference_type = if joined.is_empty() {
                rows::ReferenceNode::Reference
            } else {
                rows::ReferenceNode::Joined
            };
            let kind = block.kind.value();
            let mut incoming: Vec<Option<Read>> = Vec::new();
            for (position, port) in block.inputs.iter().enumerate() {
                let read = _stage_read(plan, &scan, position, port);
                let withheld = || {
                    match &scan {
                    Scan::Join(scan) => {
                        kind == "projection"
                            && scan.body.columns.iter().any(|column| {
                                matches!(column, joining::JoinOutput::Withheld(w)
                                    if Arc::ptr_eq(w.port.r#ref(), &scan.tail.project().ports[position]))
                            })
                    }
                    _ => false,
                }
                };
                if read.is_none() && !withheld() {
                    self.add("PIE-B1001", "internal_stage_input_not_bound", port, None);
                    return None;
                }
                incoming.push(read);
            }
            let mut columns: Vec<RowColumn> = Vec::new();
            let available: Available = block
                .inputs
                .iter()
                .zip(&incoming)
                .filter_map(|(port, read)| Some((port.clone(), read.clone()?)))
                .collect();
            let scalar = scalar_columns(&available);
            // Row values may also read whole blocks through this definition's own expression
            // block uses; stage columns never include them. An inline let's own captured
            // fields read its outer row scopes.
            let mut readable: rows::RowScope = available
                .iter()
                .map(|(port, read)| (scope_key(port), scoped_read(read)))
                .collect();
            if let Some(captures) = captures {
                for (capture, scope) in captures {
                    readable.insert(scope_key(capture), rows::Scoped::Capture(scope.clone()));
                }
            }
            for block_use in &plan.expression_block_uses {
                if !Arc::ptr_eq(&block_use.consumer, definition_ref) {
                    continue;
                }
                if self.inline.contains(&block_use.producer) {
                    let count = self.writings(definition, block, &block_use.r#ref);
                    match self._inline_target(block_use, block, &scan, &available, count, uses) {
                        InlineTarget::Failed => return None,
                        InlineTarget::Target(target) => {
                            readable.insert(scope_key(&block_use.r#ref), target);
                        }
                        InlineTarget::Elsewhere => {}
                    }
                    continue;
                }
                let target = {
                    let out = self.out.borrow();
                    _block_target(
                        self.request,
                        block_use,
                        &out.by_definition,
                        &self.source_refs,
                    )
                };
                let Some(target) = target else {
                    self.add(
                        "PIE-B1001",
                        "internal_expression_block_producer_missing",
                        &block_use.r#ref,
                        None,
                    );
                    return None;
                };
                readable.insert(scope_key(&block_use.r#ref), rows::Scoped::Target(target));
            }
            // A definition with result boundaries ends in its result body, so its visible
            // projection is a closed stage whose terminals are the PROJECTION-role result ports
            // rather than the canonical terminals.
            let result_boundaries: &[Arc<ProjectSQLResultBoundary>] = self
                .result_groups
                .get(definition_ref)
                .map_or(&[], Vec::as_slice);
            let selected = self.selected(definition);
            let r#final = kind == "projection" && selected && result_boundaries.is_empty();
            let projection_terminals: Vec<Terminal> =
                if kind == "projection" && !result_boundaries.is_empty() {
                    resulting::projection_terminals(plan, &block.r#ref)
                        .into_iter()
                        .map(Terminal::ProjectSQLResultPort)
                        .collect()
                } else {
                    definition.terminals.clone()
                };
            let stage = self.stages.get(definition_ref);
            let mut aggregate_stage = None;
            let mut window_stage = None;
            let mut block_exports: Vec<Arc<ProjectSQLStagePort>> = Vec::new();
            if kind != "projection" {
                for reference in &block.exports {
                    let Some(port) = self.stage_ports.get(reference) else {
                        self.add(
                            "PIE-B1001",
                            "internal_stage_export_not_bound",
                            &block.r#ref,
                            None,
                        );
                        return None;
                    };
                    block_exports.push(port.clone());
                }
            }
            let mut exports: Vec<PortObject> = Vec::new();
            let mut items: Vec<Item> = Vec::new();
            let empty = Vec::new();
            if kind == "aggregate" {
                let stage = stage.expect("AssertionError: an aggregate block has its stage");
                let built = grouping::build_stage(
                    ast,
                    self.request,
                    stage,
                    &block_exports,
                    &available,
                    self.aggregate_keys
                        .get(&stage.r#ref)
                        .map_or(&[][..], Vec::as_slice),
                    self.aggregate_values
                        .get(&stage.r#ref)
                        .map_or(&[][..], Vec::as_slice),
                    uses,
                    reference_type,
                    self.ranked,
                );
                let (built, built_stage) = match built {
                    Ok(built) => built,
                    Err(refused) => {
                        assert!(
                            !refused.is_empty(),
                            "AssertionError: a refusal has its problems"
                        );
                        for blocker in refused {
                            self.push(blocker);
                        }
                        return None;
                    }
                };
                columns.extend(built);
                self.nodes(grouping::node_count(&built_stage, _value_node_count));
                aggregate_stage = Some(built_stage);
            } else if kind == "projection"
                && stage.is_some()
                && self
                    .window_projection
                    .get(&block.r#ref)
                    .is_none_or(Vec::is_empty)
                && self.projections.get(&block.r#ref).is_none_or(Vec::is_empty)
            {
                let stage = stage.expect("checked above");
                let exports = &definition.original.exports;
                let built = grouping::build_projections(
                    stage,
                    block,
                    exports,
                    &projection_terminals[..exports.len().min(projection_terminals.len())],
                    &available,
                    self.aggregate_projections
                        .get(&block.r#ref)
                        .unwrap_or(&empty),
                    r#final,
                );
                let built = match built {
                    Ok(built) => built,
                    Err(blocker) => {
                        self.push(blocker);
                        return None;
                    }
                };
                // A carried nested key adds its array carriers (D73.05).
                let carried: i64 = built
                    .iter()
                    .filter_map(|column| match column {
                        RowColumn::ResultGroup(group) => {
                            Some(2 * (group.carriers.len() as i64 - 1))
                        }
                        _ => None,
                    })
                    .sum();
                self.nodes(carried);
                columns.extend(built);
            } else {
                if kind != "projection" {
                    for (position, read) in incoming.iter().enumerate() {
                        let label = format!("c{position}");
                        let export = &block_exports[position];
                        if !Arc::ptr_eq(&export.source, &block.inputs[position]) {
                            self.add_other("PIE-B1001", "internal_stage_carry_port_drift");
                            return None;
                        }
                        match read.as_ref().expect("a stage input is bound") {
                            Read::NestedRead(read) => {
                                let port = PortObject::Stage(export.clone());
                                let built = collecting::carry_group(
                                    read,
                                    &port,
                                    position as i64,
                                    false,
                                    &port,
                                    None,
                                );
                                self.nodes(2 * (built.carriers.len() as i64 - 1));
                                columns.push(RowColumn::ResultGroup(built));
                            }
                            Read::StageColumn(read) => {
                                let mut column = moved(read, position, label.clone());
                                column.terminal = export.r#ref.clone().into();
                                columns.push(RowColumn::Carry(Arc::new(RowCarryColumn {
                                    ordinal: position as i64,
                                    export: PortObject::Stage(export.clone()),
                                    input_port: block.inputs[position].clone().into(),
                                    read: read.clone(),
                                    symbol: SQLSymbol::new(
                                        position as i64 + 1,
                                        export.r#ref.clone(),
                                        label.clone(),
                                    ),
                                    label,
                                    column: Arc::new(column),
                                })));
                            }
                        }
                    }
                }
                if kind == "window" {
                    // shortcut: a nested read is left out of the window's scalar scope (Python
                    // would raise reading its realization); upgrade if a window ever reads one.
                    let built = windowing::build_stage(
                        ast,
                        self.request,
                        block,
                        &block_exports[incoming.len()..],
                        &scalar,
                        self.window_blocks
                            .get(&block.r#ref)
                            .map_or(&[][..], Vec::as_slice),
                        &self.window_policy,
                        &self.window_argument,
                        &self.window_use,
                        columns.len() as i64,
                        Some(uses),
                    );
                    let (built, built_stage) = match built {
                        Ok(built) => built,
                        Err(blocker) => {
                            self.push(blocker);
                            return None;
                        }
                    };
                    columns.extend(built.into_iter().map(RowColumn::Window));
                    self.nodes(windowing::node_count(&built_stage));
                    window_stage = Some(built_stage);
                }
                if kind == "projection" {
                    exports = definition
                        .original
                        .exports
                        .iter()
                        .cloned()
                        .map(PortObject::Port)
                        .collect();
                } else if kind != "window" {
                    exports = block_exports[incoming.len()..]
                        .iter()
                        .cloned()
                        .map(PortObject::Stage)
                        .collect();
                }
                if kind == "projection" {
                    // A visible projection may mix ordinary values with this body's own window
                    // results, so each export takes exactly the one item that claims it, in
                    // export order.
                    let mut claims: HashMap<Arc<Ref>, Item> = HashMap::new();
                    for entry in self.projections.get(&block.r#ref).into_iter().flatten() {
                        claims.insert(entry.export.clone(), Item::Projection(entry.clone()));
                    }
                    let mut claim = |export: &Arc<Ref>, entry: &Arc<Ref>, item: Item| {
                        if claims.contains_key(export) {
                            self.add(
                                "PIE-B1001",
                                "internal_projection_export_conflict",
                                entry,
                                None,
                            );
                            return false;
                        }
                        claims.insert(export.clone(), item);
                        true
                    };
                    for entry in self
                        .aggregate_projections
                        .get(&block.r#ref)
                        .into_iter()
                        .flatten()
                    {
                        if !claim(&entry.export, &entry.r#ref, Item::Aggregate(entry.clone())) {
                            return None;
                        }
                    }
                    for entry in self
                        .window_projection
                        .get(&block.r#ref)
                        .into_iter()
                        .flatten()
                    {
                        if !claim(&entry.export, &entry.r#ref, Item::Window(entry.clone())) {
                            return None;
                        }
                    }
                    for entry in self.collect_reads.get(&block.r#ref).into_iter().flatten() {
                        if !claim(&entry.export, &entry.r#ref, Item::Collect(entry.clone())) {
                            return None;
                        }
                    }
                    for export in &exports {
                        let Some(item) = claims.get(export.r#ref()) else {
                            self.add(
                                "PIE-B1001",
                                "internal_stage_export_denominator",
                                &block.r#ref,
                                None,
                            );
                            return None;
                        };
                        items.push(item.clone());
                    }
                    for port in &projection_terminals {
                        if let Terminal::ProjectSQLResultPort(port) = port
                            && matches!(port.key, Key::OrderKey(_))
                        {
                            items.push(Item::OrderKey(port.clone()));
                            exports.push(PortObject::Result(port.clone()));
                        }
                    }
                } else {
                    if kind == "let" {
                        items.push(Item::Let(self.lets[&block.r#ref].clone()));
                    }
                    if items.len() != exports.len() {
                        self.add(
                            "PIE-B1001",
                            "internal_stage_export_denominator",
                            &block.r#ref,
                            None,
                        );
                        return None;
                    }
                }
            }
            // S15: the stage's MySQL `%` cells, derived once for all its items.
            let mysql_cells = if family == "mysql" && kind == "projection" {
                let expressions: Vec<Option<&Arc<Ref>>> =
                    items.iter().map(Item::expression).collect();
                rows::mysql_remainder_cells(ast, plan, &expressions, &scalar)
            } else {
                rows::PlanCells::new()
            };
            for (item, export) in items.iter().zip(&exports) {
                let position = columns.len();
                let label = if r#final {
                    match export {
                        PortObject::Port(port) => port.identity.name.clone(),
                        _ => panic!("AttributeError: a final export is a canonical port"),
                    }
                } else {
                    format!("c{position}")
                };
                let terminal_at = |position: usize| -> &Terminal {
                    projection_terminals
                        .get(position)
                        .unwrap_or_else(|| panic!("IndexError: tuple index out of range"))
                };
                match item {
                    Item::Aggregate(item) => {
                        let read = match (available.get(&item.input), stage) {
                            (Some(Read::StageColumn(read)), Some(stage))
                                if Arc::ptr_eq(&item.aggregation, &stage.r#ref) =>
                            {
                                read.clone()
                            }
                            (Some(Read::NestedRead(_)), Some(stage))
                                if Arc::ptr_eq(&item.aggregation, &stage.r#ref) =>
                            {
                                panic!("TypeError: replace() of a nested read")
                            }
                            _ => {
                                self.add(
                                    "PIE-B1001",
                                    "internal_aggregate_projection_drift",
                                    &item.r#ref,
                                    None,
                                );
                                return None;
                            }
                        };
                        let PortObject::Port(export) = export else {
                            unreachable!("a projection export is a canonical port")
                        };
                        let mut column = moved(&read, position, label.clone());
                        column.terminal = terminal_ref(terminal_at(position)).clone().into();
                        columns.push(RowColumn::AggregateProjection(Arc::new(
                            grouping::AggregateProjectionColumn {
                                ordinal: position as i64,
                                export: export.clone(),
                                projection: item.clone(),
                                input_port: item.input.clone(),
                                read,
                                symbol: SQLSymbol::new(
                                    position as i64 + 1,
                                    export.r#ref.clone(),
                                    label.clone(),
                                ),
                                label,
                                column: Arc::new(column),
                            },
                        )));
                        continue;
                    }
                    Item::Collect(item) => {
                        // One LEFT JOIN LATERAL aggregate over the collected let's realized
                        // terminal (D-S08-1).
                        let Some(rows::Scoped::Target(target)) =
                            readable.get(&scope_key(&item.r#use))
                        else {
                            self.add(
                                "PIE-B1001",
                                "internal_collect_read_drift",
                                &item.r#ref,
                                None,
                            );
                            return None;
                        };
                        let built = collecting::realize_collect(
                            &item.clone().into(),
                            target,
                            export,
                            position as i64,
                            r#final,
                            terminal_plan_ref(terminal_at(position)),
                        );
                        match built {
                            Ok(built) => {
                                self.nodes(collecting::node_count(&built.lateral));
                                columns.push(RowColumn::Collect(built));
                            }
                            Err(blocker) => {
                                self.push(blocker);
                                return None;
                            }
                        }
                        continue;
                    }
                    Item::Window(item) => {
                        // This visible output IS an established window result port.
                        let PortObject::Port(port) = export else {
                            unreachable!("a projection export is a canonical port")
                        };
                        let built = match windowing::build_projection(
                            block,
                            item,
                            port,
                            terminal_ref(terminal_at(position)),
                            &scalar,
                            position as i64,
                            &label,
                        ) {
                            Ok(built) => built,
                            Err(blocker) => {
                                self.push(blocker);
                                return None;
                            }
                        };
                        if selected && rows::typed_null_decimal(built.column.realization()) {
                            // `lag(x)` of a Decimal typed NULL has no precision either.
                            self.add(
                                "PIE-B1003",
                                "call_signature_not_admitted",
                                &item.r#ref,
                                Some(ast.get(item.semantic.item).span.clone()),
                            );
                            continue;
                        }
                        columns.push(RowColumn::WindowProjection(built));
                        continue;
                    }
                    Item::Projection(_) | Item::Let(_) | Item::OrderKey(_) => {}
                }
                let (expression_ref, site, value_item) = match item {
                    Item::Projection(p) => (
                        &p.expression,
                        projection_site(p),
                        ValueItem::Projection(p.clone()),
                    ),
                    Item::Let(l) => (&l.expression, let_site(l), ValueItem::Let(l.clone())),
                    Item::OrderKey(p) => {
                        let site = self.expression_by_ref[&p.source].site();
                        (&p.source, site.clone(), ValueItem::OrderKey(site))
                    }
                    _ => unreachable!("dispatched above"),
                };
                let item_ref = match item {
                    Item::Projection(p) => &p.r#ref,
                    Item::Let(l) => &l.r#ref,
                    Item::OrderKey(p) => &p.r#ref,
                    _ => unreachable!("dispatched above"),
                };
                if kind == "projection"
                    && let Some(E::ProjectSQLReference(_) | E::ProjectSQLJoinedReference(_)) =
                        self.expression_by_ref.get(expression_ref)
                {
                    let expression = &self.expression_by_ref[expression_ref];
                    let port = match expression {
                        E::ProjectSQLReference(r) => &r.port,
                        E::ProjectSQLJoinedReference(r) => &r.port,
                        _ => unreachable!("matched above"),
                    };
                    if let Some(rows::Scoped::Nested(group_read)) = readable.get(&scope_key(port)) {
                        use pietto_plan::_project::project_sql_plan_nested::collect_of;
                        let group = collecting::original_group(&group_read.group);
                        let same = group.as_ref().is_some_and(|group| {
                            let collect =
                                collect_of(plan, export.r#ref()).unwrap_or_else(|raised| {
                                    panic!("{}: {}", raised.class, raised.message)
                                });
                            Arc::ptr_eq(&collect.r#ref, &group.collect.r#ref)
                        });
                        if !same {
                            self.add(
                                "PIE-B1001",
                                "internal_collect_read_drift",
                                export.r#ref(),
                                None,
                            );
                            return None;
                        }
                        let built = collecting::carry_group(
                            group_read,
                            export,
                            position as i64,
                            r#final,
                            &terminal_object(terminal_at(position)),
                            Some(expression.r#ref().clone().into()),
                        );
                        self.nodes(2 * built.carriers.len() as i64);
                        columns.push(RowColumn::ResultGroup(built));
                        continue;
                    }
                }
                let value = rows::build_row_value(
                    ast,
                    self.request,
                    &readable,
                    expression_ref,
                    uses,
                    if kind == "projection" && stage.is_some() {
                        rows::ReferenceNode::Result
                    } else {
                        reference_type
                    },
                    &mysql_cells,
                );
                let value = match value {
                    Ok(value) => value,
                    Err((code, detail)) => {
                        // Every unsupported value in this body keeps its own cause.
                        self.add(code, detail, item_ref, Some(site_span(ast, &site)));
                        continue;
                    }
                };
                if kind == "projection"
                    && selected
                    && rows::typed_null_decimal(&rows::realization_of(ast, &value, family))
                {
                    // A visible output has no Decimal precision to report.
                    self.add(
                        "PIE-B1003",
                        "call_signature_not_admitted",
                        item_ref,
                        Some(site_span(ast, &site)),
                    );
                    continue;
                }
                if kind == "let"
                    && let PortObject::Stage(port) = export
                    && !Arc::ptr_eq(&port.source, expression_ref)
                {
                    self.add_other("PIE-B1001", "internal_let_export_expression_drift");
                    return None;
                }
                let terminal = if kind == "projection" {
                    terminal_object(terminal_at(position))
                } else {
                    export.clone()
                };
                // Test seam: Python's tests patch the module attribute this call reads.
                #[cfg(feature = "forge-hooks")]
                let _value_column_image = crate::_project::forge_hooks::hook::<
                    fn(
                        &Ast,
                        &RowValue,
                        i64,
                        &str,
                        &PortObject,
                        &PortObject,
                        &str,
                    ) -> Arc<StageColumn>,
                >("sql_ast._value_column_image")
                .unwrap_or(_value_column_image);
                let column = _value_column_image(
                    ast,
                    &value,
                    position as i64,
                    &label,
                    export,
                    &terminal,
                    family,
                );
                let mut link = None;
                if index == 0
                    && joined.is_empty()
                    && let Some(binding) = binding
                    && let RowValue::SQLStageReference(reference) = &value
                {
                    let slot = block
                        .inputs
                        .iter()
                        .position(|input| reference.port.is(input))
                        .unwrap_or_else(|| panic!("ValueError: tuple.index(x): x not in tuple"));
                    link = Some(binding.bindings[slot].clone());
                }
                self.nodes(1 + _value_node_count(&value));
                columns.push(RowColumn::Value(Arc::new(RowValueColumn {
                    ordinal: position as i64,
                    export: export.clone(),
                    projection: match item {
                        Item::Projection(p) => Some(p.clone().into()),
                        _ => None,
                    },
                    site: Some(value_item),
                    expression: expression_ref.clone().into(),
                    value,
                    symbol: SQLSymbol::new(
                        position as i64 + 1,
                        export.r#ref().clone(),
                        label.clone(),
                    ),
                    label,
                    column,
                    link,
                })));
            }
            if !self.acc.borrow().problems.is_empty() {
                return None;
            }
            let mut predicate = None;
            if matches!(kind, "where" | "satisfying" | "qualify") {
                let item = self.filters[&block.r#ref].clone();
                let site = filter_site(&item);
                let value = rows::build_row_value(
                    ast,
                    self.request,
                    &readable,
                    &item.predicate,
                    uses,
                    if kind == "satisfying" {
                        rows::ReferenceNode::Result
                    } else {
                        reference_type
                    },
                    &rows::PlanCells::new(),
                );
                let value = match value {
                    Ok(value) => value,
                    Err((code, detail)) => {
                        self.add(code, detail, &item.r#ref, Some(site_span(ast, &site)));
                        return None;
                    }
                };
                let realization = rows::realization_of(ast, &value, family);
                if realization.tag != "Bool"
                    || !realization
                        .domain
                        .get("kind")
                        .is_some_and(|kind| rows::str_is(kind, "bool01"))
                {
                    self.add(
                        "PIE-B1002",
                        "internal_predicate_root_not_bool",
                        &item.r#ref,
                        None,
                    );
                    return None;
                }
                let effects: Vec<(&str, bool)> = item
                    .retention_effects
                    .iter()
                    .map(|effect| (effect.truth.value(), effect.retain_row))
                    .collect();
                if effects != RETENTION {
                    self.add(
                        "PIE-B1005",
                        "predicate_retention_conflict",
                        &item.r#ref,
                        None,
                    );
                    return None;
                }
                self.nodes(value_node_count(&value, Some(self.request)));
                predicate = Some(Arc::new(RowPredicate {
                    expression: item.predicate.clone().into(),
                    original: item.into(),
                    value,
                    guard_copy: false,
                }));
            }
            if kind == "projection" && !result_boundaries.is_empty() {
                // ORDER without DISTINCT reads the pre-projection values that its names name
                // through hidden helper ports; each one is carried as its own column of this closed stage and never
                // reaches the visible tuple.
                for helper in projection_terminals.iter().skip(columns.len()) {
                    let Terminal::ProjectSQLResultPort(helper) = helper else {
                        unreachable!("a result projection's terminals are result ports")
                    };
                    let read = match available.get(&helper.source) {
                        Some(Read::StageColumn(read)) if helper.canonical.is_none() => read.clone(),
                        Some(Read::NestedRead(_)) if helper.canonical.is_none() => {
                            panic!("TypeError: replace() of a nested read")
                        }
                        _ => {
                            self.add(
                                "PIE-B1001",
                                "internal_result_helper_port_not_bound",
                                &helper.r#ref,
                                None,
                            );
                            return None;
                        }
                    };
                    let position = columns.len();
                    let label = format!("c{position}");
                    let mut column = moved(&read, position, label.clone());
                    column.terminal = helper.r#ref.clone().into();
                    columns.push(RowColumn::Carry(Arc::new(RowCarryColumn {
                        ordinal: position as i64,
                        export: PortObject::Result(helper.clone()),
                        input_port: helper.source.clone().into(),
                        read,
                        symbol: SQLSymbol::new(
                            position as i64 + 1,
                            helper.r#ref.clone(),
                            label.clone(),
                        ),
                        label,
                        column: Arc::new(column),
                    })));
                }
            }
            let terminals: Vec<PortObject> = if kind == "projection" {
                projection_terminals.iter().map(terminal_object).collect()
            } else {
                block_exports
                    .iter()
                    .cloned()
                    .map(PortObject::Stage)
                    .collect()
            };
            if terminals.len() != columns.len() {
                self.add(
                    "PIE-B1001",
                    "internal_stage_terminal_denominator",
                    &block.r#ref,
                    None,
                );
                return None;
            }
            // An inline body is neither final nor a CTE: it has no unit name.
            let named = !r#final && captures.is_none();
            if columns.is_empty() && (named || family == "mysql") {
                // A stage over rows without fields: a CTE header cannot be empty, and MySQL has
                // no SELECT without a column; PostgreSQL inlines one.
                let location = predicate
                    .as_ref()
                    .map(|p| site_span(ast, &filter_site(p.original.project())));
                self.acc.borrow_mut().fieldless.push(problem(
                    "PIE-B1003",
                    "stage_columns_missing",
                    &block.r#ref,
                    location,
                ));
            }
            let unit_count = self.out.borrow().units.len();
            let laterals = columns
                .iter()
                .filter_map(|column| match column {
                    RowColumn::Collect(c) => Some(c.lateral.clone()),
                    _ => None,
                })
                .collect();
            let body = Arc::new(RowBody {
                definition: definition.clone(),
                block: block.clone().into(),
                index: index as i64,
                scan,
                cte_columns: if named {
                    terminals
                        .iter()
                        .enumerate()
                        .map(|(i, terminal)| {
                            SQLSymbol::new(i as i64, terminal.r#ref().clone(), format!("c{i}"))
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                columns,
                terminals,
                predicate,
                r#final,
                symbol: named.then(|| {
                    SQLSymbol::new(
                        unit_count as i64,
                        block.r#ref.clone(),
                        format!("p{unit_count}"),
                    )
                }),
                aggregation: aggregate_stage,
                window: window_stage,
                laterals,
                apart: None,
            });
            previous = Some(body.clone());
            let ordinal = self.collected.contains(definition_ref);
            if captures.is_some() {
                // An inline body's own structure counts like any other body.
                self.nodes(3 + 2 * body.columns.len() as i64);
                inline_bodies.push(Unit::Row(body.clone()));
                if kind == "projection" && !result_boundaries.is_empty() {
                    // The let's ORDER BY and LIMIT: one more inline body over its projection,
                    // inside the same derived relation. Which reads may take them is decided
                    // before semantics (relation_captures.admitted_capture_body).
                    let result = resulting::build_result_body(
                        ast,
                        self.request,
                        definition,
                        result_boundaries,
                        &body,
                        blocks.len() as i64,
                        false,
                        true,
                        ordinal,
                        Some(uses),
                    );
                    let result = match result {
                        Ok(result) => result,
                        Err(blocker) => {
                            self.push(blocker);
                            return None;
                        }
                    };
                    self.nodes(
                        3 + 2 * result.columns.len() as i64 + resulting::node_count(&result),
                    );
                    inline_bodies.push(Unit::Result(result));
                }
                continue;
            }
            {
                let mut out = self.out.borrow_mut();
                out.bodies.push(Unit::Row(body.clone()));
                out.units.push(Unit::Row(body.clone()));
            }
            if kind == "projection" && !result_boundaries.is_empty() {
                let index = self.out.borrow().units.len() as i64;
                let result = resulting::build_result_body(
                    ast,
                    self.request,
                    definition,
                    result_boundaries,
                    &body,
                    index,
                    selected,
                    false,
                    ordinal,
                    Some(uses),
                );
                let result = match result {
                    Ok(result) => result,
                    Err(blocker) => {
                        self.push(blocker);
                        return None;
                    }
                };
                self.nodes(resulting::node_count(&result));
                let mut out = self.out.borrow_mut();
                out.bodies.push(Unit::Result(result.clone()));
                out.units.push(Unit::Result(result.clone()));
                out.by_definition
                    .insert(definition_ref.clone(), Unit::Result(result));
            } else if kind == "projection" {
                self.out
                    .borrow_mut()
                    .by_definition
                    .insert(definition_ref.clone(), Unit::Row(body));
            }
        }
        Some(inline_bodies)
    }

    /// Realize a capturing let inside the block of its single read.
    fn _inline_target(
        &self,
        block_use: &Arc<ProjectSQLExpressionBlockUse>,
        block: &ProjectSQLSelectBlock,
        scan: &Scan,
        available: &Available,
        writings: usize,
        uses: &mut Uses,
    ) -> InlineTarget {
        use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
        let local: Vec<&Arc<ProjectSQLCapture>> = self
            .plan
            .captures
            .iter()
            .filter(|capture| {
                matches!(&capture.edge.checkpoint.read, R::ProjectIRExpressionBlockUse(read)
                    if Arc::ptr_eq(read, &block_use.edge))
            })
            .collect();
        if local.is_empty() {
            self.add(
                "PIE-B1001",
                "internal_inline_read_without_capture",
                &block_use.r#ref,
                None,
            );
            return InlineTarget::Failed;
        }
        if !Arc::ptr_eq(&local[0].block, &block.r#ref) {
            return InlineTarget::Elsewhere;
        }
        let mut scopes = IndexMap::new();
        for capture in &local {
            let reads: Option<Vec<_>> = capture
                .ports
                .iter()
                .map(|port| available.get(port))
                .collect();
            let reads = match reads {
                Some(reads) if Arc::ptr_eq(&capture.block, &block.r#ref) => reads,
                _ => {
                    self.add(
                        "PIE-B1001",
                        "internal_capture_outside_read_scope",
                        &capture.r#ref,
                        None,
                    );
                    return InlineTarget::Failed;
                }
            };
            scopes.insert(
                capture.r#ref.clone(),
                Arc::new(rows::SQLCaptureScope {
                    capture: (*capture).clone(),
                    alias: scan.symbol().clone(),
                    reads: reads.into_iter().cloned().collect(),
                }),
            );
        }
        let (definition, blocks) = &self.blocks_by_definition[&block_use.producer];
        let mut target = || {
            let inner = self.realize_stages(definition, blocks, &[], Some(&scopes), uses);
            let Some(last) = inner.as_ref().and_then(|inner| inner.last()) else {
                if inner.is_some() {
                    self.add(
                        "PIE-B1001",
                        "internal_inline_let_without_body",
                        &block_use.r#ref,
                        None,
                    );
                }
                return None;
            };
            Some(Arc::new(rows::SQLBlockTarget {
                r#use: block_use.clone().into(),
                producer: Producer::Unit(last.clone()),
                source: None,
                symbol: SQLSymbol::new(
                    0,
                    block_use.r#ref.clone(),
                    format!("e{}", block_use.r#ref.position),
                ),
            }))
        };
        let Some(first) = target() else {
            return InlineTarget::Failed;
        };
        if writings < 2 {
            return InlineTarget::Target(rows::Scoped::Target(first));
        }
        // Each further writing binds its own placeholders in a body of its own, whose nodes
        // `repeated` counts.
        let nodes = self.acc.borrow().nodes;
        let mut targets = VecDeque::from([first]);
        for _ in 1..writings {
            let Some(again) = target() else {
                return InlineTarget::Failed;
            };
            targets.push_back(again);
        }
        self.acc.borrow_mut().nodes = nodes;
        InlineTarget::Target(rows::Scoped::Writings(Rc::new(RefCell::new(targets))))
    }

    /// Realize a capturing let as the LATERAL right input of its JOIN; `Ok(None)` when the
    /// input executes no capturing let.
    fn _lateral_input(
        &self,
        reference: &Arc<Ref>,
        left: &joining::JoinInput,
        uses: &mut Uses,
    ) -> Result<Option<Unit>, Arc<Blocker>> {
        let local: Vec<&Arc<ProjectSQLCapture>> = self
            .plan
            .captures
            .iter()
            .filter(|c| Arc::ptr_eq(&c.read, reference))
            .collect();
        if local.is_empty() {
            return Ok(None);
        }
        let mut scopes = IndexMap::new();
        for capture in &local {
            let mut reads = Vec::new();
            for port in &capture.ports {
                let positions: Vec<usize> = left
                    .ports
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.is(port))
                    .map(|(i, _)| i)
                    .collect();
                if !Arc::ptr_eq(&capture.block, &left.original.join) || positions.len() != 1 {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_capture_outside_read_scope",
                        &capture.r#ref,
                        None,
                    ));
                }
                reads.push(left.columns[positions[0]].clone());
            }
            scopes.insert(
                capture.r#ref.clone(),
                Arc::new(rows::SQLCaptureScope {
                    capture: (*capture).clone(),
                    alias: left.symbol.clone(),
                    reads,
                }),
            );
        }
        let (definition, blocks) = &self.blocks_by_definition[&local[0].inner];
        match self.realize_stages(definition, blocks, &[], Some(&scopes), uses) {
            // The JOIN's caller records the one problem this returns.
            None => Err(self
                .acc
                .borrow_mut()
                .problems
                .pop()
                .expect("a refusal recorded its problem")),
            Some(inner) => match inner.last() {
                Some(last) => Ok(Some(last.clone())),
                None => Err(problem(
                    "PIE-B1001",
                    "internal_inline_let_without_body",
                    reference,
                    None,
                )),
            },
        }
    }
}

/// A canonical or result terminal as a port object.
fn terminal_object(terminal: &Terminal) -> PortObject {
    match terminal {
        Terminal::ProjectSQLPort(port) => PortObject::Port(port.clone()),
        Terminal::ProjectSQLResultPort(port) => PortObject::Result(port.clone()),
        Terminal::Compiled(port) => PortObject::Compiled(port.clone()),
    }
}

/// `node.use` of an inline read node.
fn inline_read_use(node: &ProjectSQLExpression) -> Option<&Arc<Ref>> {
    match node {
        E::ProjectSQLRelationExists(n) => Some(&n.r#use),
        E::ProjectSQLRelationScalar(n) => Some(&n.r#use),
        E::ProjectSQLRelationMembership(n) => Some(&n.r#use),
        _ => None,
    }
}

/// An inline body renders its columns, its nested predecessor, then its own predicate
/// (`parts[:last]`, Python's `nested_roots(parts, last - 1)`).
fn nested_roots(parts: &[(Vec<Root>, Vec<Root>)], count: usize) -> Vec<Root> {
    let Some(last) = count.checked_sub(1) else {
        return Vec::new();
    };
    let (columns, predicates) = &parts[last];
    let mut roots = columns.clone();
    roots.extend(nested_roots(parts, last));
    roots.extend(predicates.iter().cloned());
    roots
}

/// py: `_project/project_sql_emission_ast.py:2120`
/// Realize every stage body once; construction and checking share this walk.
pub fn realize_rows(ast: &Ast, request: &Arc<PreparedEmission>) -> Realized {
    let _frame = crate::frames::enter("realize_rows");
    use pietto_plan::_project::project_sql_emission_parameters as parameters;
    let plan = request_plan(request);
    let family = request.family.as_str();
    let groups = definition_blocks(request);
    let problems = _header_parameter_blockers(ast, &plan, family);
    if !problems.is_empty() {
        return refused(problems);
    }
    let mut projections = HashMap::new();
    for projection in &plan.projections {
        projections
            .entry(projection.block.clone())
            .or_insert_with(Vec::new)
            .push(projection.clone());
    }
    let mut collect_values: Vec<&Arc<ProjectSQLCollect>> = plan.collects.iter().collect();
    collect_values.sort_by_key(|c| c.export.position);
    let mut collect_reads: HashMap<Arc<Ref>, Vec<Arc<ProjectSQLCollect>>> = HashMap::new();
    for value in collect_values {
        collect_reads
            .entry(value.block.clone())
            .or_default()
            .push(value.clone());
    }
    let r = Realizer {
        ast,
        request,
        family,
        uses_by_consumer: request
            .layout
            .uses
            .iter()
            .map(|u| (u.consumer.original.r#ref.clone(), u.clone()))
            .collect(),
        uses_by_ref: request
            .layout
            .uses
            .iter()
            .map(|u| (u.original.r#ref.clone(), u.clone()))
            .collect(),
        source_refs: indexed(&plan.sources, |s| &s.r#ref),
        lets: plan
            .let_values
            .iter()
            .map(|value| (site_block(&let_site(value)), value.clone()))
            .collect(),
        filters: plan
            .filters
            .iter()
            .map(|item| (site_block(&filter_site(item)), item.clone()))
            .collect(),
        join_groups: joining::joined_definitions(&plan),
        tails: indexed(&plan.join_tails, |t| &t.definition),
        join_inputs: indexed(&plan.join_inputs, |i| &i.r#ref),
        join_ports: indexed(&plan.join_ports, |p| &p.r#ref),
        equalities: indexed(&plan.relationship_matches, |m| &m.r#ref),
        expression_by_ref: plan
            .expressions
            .iter()
            .map(|e| (e.r#ref().clone(), e.clone()))
            .collect(),
        projections,
        stages: grouping::aggregated_definitions(&plan),
        aggregate_keys: grouped(&plan.group_keys, |k| &k.aggregation),
        aggregate_values: grouped(&plan.aggregates, |v| &v.aggregation),
        aggregate_projections: grouped(&plan.aggregate_projections, |p| &p.block),
        window_blocks: windowing::windowed_blocks(&plan),
        window_policy: windowing::window_policies(&plan),
        window_argument: windowing::window_arguments(&plan),
        window_use: windowing::window_uses(&plan),
        window_projection: grouped(&plan.window_projections, |p| &p.block),
        result_groups: resulting::boundaries_by_definition(&plan),
        // A capturing let is realized inline at its outer body's single read (a correlated
        // reference cannot live in a CTE: native probe S10-E).
        inline: plan.captures.iter().map(|c| c.inner.clone()).collect(),
        // Each admitted Collect read claims its nested export in its parent's projection
        // block, in column order; its let's terminal carries the ordinal its arrays order by.
        collect_reads,
        collected: plan.collects.iter().map(|c| c.producer.clone()).collect(),
        blocks_by_definition: groups
            .iter()
            .map(|(definition, blocks)| {
                (
                    definition.original.r#ref.clone(),
                    (definition.clone(), blocks.clone()),
                )
            })
            .collect(),
        // Phase77 S13: a MySQL `first` or `last` only in its qualified statement.
        ranked: family == "mysql" && grouping::ranked_statement(ast, &plan),
        producers: plan
            .expression_block_uses
            .iter()
            .map(|u| (u.r#ref.clone(), u.producer.clone()))
            .collect(),
        stage_ports: indexed(&plan.stage_ports, |p| &p.r#ref),
        plan: plan.clone(),
        acc: RefCell::new(Acc::default()),
        out: RefCell::new(Out::default()),
    };
    let mut ordered: Vec<Root> = Vec::new();
    for (definition, blocks) in &groups {
        if r.inline.contains(&definition.original.r#ref) {
            continue;
        }
        for join in r
            .join_groups
            .get(&definition.original.r#ref)
            .into_iter()
            .flatten()
        {
            // A LATERAL right input's inline let renders before the ON.
            if let Some(lateral) = plan
                .captures
                .iter()
                .find(|c| Arc::ptr_eq(&c.read, &join.inputs.1))
            {
                ordered.extend(r.let_roots(&lateral.inner));
            }
            if let Some(on) = &join.on {
                ordered.push(Root::Expression(on.clone()));
            }
        }
        for (columns, predicates) in r.stage_roots(definition, blocks) {
            ordered.extend(columns);
            ordered.extend(predicates);
        }
    }
    let mut occurrences = Vec::new();
    for reference in &ordered {
        r.collect(reference, &mut occurrences);
    }
    if !r.acc.borrow().problems.is_empty() {
        return refused(r.acc.into_inner().problems);
    }
    let limit = resource_limits(request).parameters;
    if occurrences.len() as i64 > limit {
        return refused(vec![plan_blocker(
            "PIE-B1007",
            "parameter_occurrence_limit_exceeded",
        )]);
    }
    let allocated = match parameters::allocate_uses(ast, family, &occurrences, limit) {
        Ok(allocated) => allocated,
        Err(raised) => {
            assert!(
                raised.class == "ValueError",
                "{}: {}",
                raised.class,
                raised.message
            );
            return refused(vec![Arc::new(Blocker::new(
                "PIE-B1008",
                "internal_native_occurrence_allocation",
                BlockerSubject::Other,
                None,
            ))]);
        }
    };
    let mut uses = parameters::occurrence_uses(&allocated);
    let values_groups = valuing::bodies_by_definition(&plan);
    let set_groups = setting::bodies_by_definition(&plan);
    for (definition, blocks) in &groups {
        let definition_ref = &definition.original.r#ref;
        if r.inline.contains(definition_ref) {
            continue;
        }
        let r#final = r.selected(definition);
        let values_body = values_groups.get(definition_ref).cloned();
        if let Some(values_body) = values_body {
            // A VALUES definition is one closed zero-input unit; it reads no use.
            let index = r.out.borrow().units.len() as i64;
            match valuing::build_values_unit(
                ast,
                &plan,
                family,
                definition,
                &values_body,
                index,
                r#final,
            ) {
                Ok(unit) => {
                    r.nodes(valuing::node_count(&unit));
                    let mut out = r.out.borrow_mut();
                    out.units.push(Unit::Values(unit.clone()));
                    out.by_definition
                        .insert(definition_ref.clone(), Unit::Values(unit));
                }
                Err(blocker) => {
                    r.push(blocker);
                    return refused(r.acc.into_inner().problems);
                }
            }
            continue;
        }
        let set_body = set_groups.get(definition_ref).cloned();
        if let Some(set_body) = set_body {
            // A SET definition is one closed unit over its operands' terminals.
            let built = {
                let out = r.out.borrow();
                setting::build_set_unit(
                    ast,
                    &plan,
                    &request.sources,
                    definition,
                    &set_body,
                    &r.uses_by_ref,
                    &r.source_refs,
                    &out.by_definition,
                    out.units.len() as i64,
                    r#final,
                )
            };
            match built {
                Ok(unit) => {
                    r.nodes(setting::node_count(&unit));
                    let mut out = r.out.borrow_mut();
                    out.units.push(Unit::Set(unit.clone()));
                    out.by_definition
                        .insert(definition_ref.clone(), Unit::Set(unit));
                }
                Err(blocker) => {
                    r.push(blocker);
                    return refused(r.acc.into_inner().problems);
                }
            }
            continue;
        }
        let joined: Vec<Arc<ProjectSQLJoin>> = r
            .join_groups
            .get(definition_ref)
            .cloned()
            .unwrap_or_default();
        for join in &joined {
            let built = {
                let out = r.out.borrow();
                let maps = JoinMaps {
                    uses_by_ref: &r.uses_by_ref,
                    source_refs: &r.source_refs,
                    by_definition: &out.by_definition,
                    by_join: &out.by_join,
                    join_inputs: &r.join_inputs,
                    join_ports: &r.join_ports,
                };
                let mut lateral =
                    |reference: &Arc<Ref>, left: &Arc<joining::JoinInput>, uses: &mut Uses| {
                        r._lateral_input(reference, left, uses)
                    };
                _join_body(
                    ast,
                    request,
                    join,
                    out.units.len() as i64,
                    &maps,
                    &r.equalities,
                    &mut uses,
                    Some(&mut lateral),
                )
            };
            let unit = match built {
                Ok(unit) => unit,
                Err(blocker) => {
                    r.push(blocker);
                    return refused(r.acc.into_inner().problems);
                }
            };
            if unit.cte_columns.is_empty() {
                // A JOIN of inputs without fields: its CTE header would be empty.
                r.acc.borrow_mut().fieldless.push(problem(
                    "PIE-B1003",
                    "stage_columns_missing",
                    &join.r#ref,
                    join.site
                        .as_ref()
                        .map(|site| ast.get(site.occurrence).span.clone()),
                ));
            }
            r.nodes(_join_node_count(&unit));
            let mut out = r.out.borrow_mut();
            out.units.push(Unit::Join(unit.clone()));
            out.by_join.insert(join.r#ref.clone(), unit);
        }
        if r.realize_stages(definition, blocks, &joined, None, &mut uses)
            .is_none()
        {
            return refused(r.acc.into_inner().problems);
        }
    }
    let Realizer { acc, out, .. } = r;
    let mut acc = acc.into_inner();
    let out = out.into_inner();
    if !out.units.last().is_some_and(Unit::r#final) {
        acc.problems.push(Arc::new(Blocker::new(
            "PIE-B1001",
            "internal_selected_body_not_last",
            BlockerSubject::Other,
            None,
        )));
        return refused(acc.problems);
    }
    let widths: Vec<(i64, bool)> = out
        .bodies
        .iter()
        .map(|body| match body {
            Unit::Row(b) => (b.columns.len() as i64, b.r#final),
            Unit::Result(b) => (b.columns.len() as i64, b.r#final),
            _ => unreachable!("bodies are stage and result bodies"),
        })
        .collect();
    acc.nodes += 3 * widths.len() as i64 + 2 * widths.iter().map(|(w, _)| w).sum::<i64>();
    acc.nodes += widths
        .iter()
        .filter(|(_, f)| !f)
        .map(|(w, _)| 2 + w)
        .sum::<i64>();
    if !plan.joins.is_empty() || !plan.set_bodies.is_empty() || !plan.values_bodies.is_empty() {
        return Realized::Join(Arc::new(JoinRealization {
            problems: Vec::new(),
            query: Some(Arc::new(SQLJoinQuery {
                request: request.clone(),
                units: out.units,
                nodes: acc.nodes,
                written: Default::default(),
            })),
            fieldless: acc.fieldless,
        }));
    }
    Realized::Row(Arc::new(RowRealization {
        problems: Vec::new(),
        query: Some(Arc::new(SQLRowQuery {
            request: request.clone(),
            bodies: out.bodies,
            nodes: acc.nodes,
            written: Default::default(),
        })),
        fieldless: acc.fieldless,
    }))
}

/// py: `_project/project_sql_emission_ast.py:3105`
/// The realized producer one expression block use reads, with its alias.
pub fn _block_target(
    request: &PreparedEmission,
    block_use: &Arc<ProjectSQLExpressionBlockUse>,
    by_definition: &std::collections::HashMap<Arc<Ref>, Unit>,
    source_refs: &std::collections::HashMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
) -> Option<Arc<rows::SQLBlockTarget>> {
    let symbol = SQLSymbol::new(
        0,
        block_use.r#ref.clone(),
        format!("e{}", block_use.r#ref.position),
    );
    if let Some(source) = source_refs.get(&block_use.producer) {
        let owner = source.source.owner();
        let matches: Vec<&Arc<BoundSource>> = request
            .sources
            .iter()
            .filter(|s| Arc::ptr_eq(&s.owner, &owner))
            .collect();
        let [bound] = matches.as_slice() else {
            return None;
        };
        return Some(Arc::new(rows::SQLBlockTarget {
            r#use: block_use.clone().into(),
            producer: Producer::Source((*bound).clone()),
            source: Some(source.clone().into()),
            symbol,
        }));
    }
    let producer = by_definition.get(&block_use.producer)?;
    Some(Arc::new(rows::SQLBlockTarget {
        r#use: block_use.clone().into(),
        producer: Producer::Unit(producer.clone()),
        source: None,
        symbol,
    }))
}

/// py: `_project/project_sql_emission_ast.py:3120`
pub fn _value_node_count(value: &RowValue) -> i64 {
    value_node_count(value, None)
}

fn value_node_count(value: &RowValue, predicate: Option<&PreparedEmission>) -> i64 {
    rows::value_nodes(value)
        .iter()
        .map(|node| match node {
            RowValue::SQLBlockRead(read) if predicate.is_some_and(|req| read.guarded(req)) => {
                // R1 replaces a single read by three NOT EXISTS reads, two field
                // references, equality, two null tests, two ANDs and one OR.
                // The walk already counts the first copy of the operand.
                3 + 2 + 1 + 2 + 2 + 1 + _value_node_count(&read.operands[0])
            }
            RowValue::SQLStageReference(_)
            | RowValue::SQLOperation(_)
            | RowValue::SQLBlockRead(_)
            | RowValue::SQLCapturedReference(_) => 1,
            // A list operation renders its count read, each element array and each column.
            RowValue::SQLListOperation(list) => rows::list_node_count(list),
            // A read renders one anchor around one native placeholder.
            RowValue::SQLParameterRead(_) => 2,
            constant => {
                let constant = rows::constant_of(constant).expect("a constant");
                i64::try_from(
                    pietto_plan::_project::project_sql_emission_parameters::value_nodes(&constant)
                        .len(),
                )
                .expect("fits i64")
            }
        })
        .sum()
}

/// py: `_project/project_sql_emission_ast.py:3144`
/// One output column's retained facts: unmodified field, fixed value or computed (Python's
/// unread `request` dropped).
pub fn _value_column_image(
    ast: &Ast,
    value: &RowValue,
    position: i64,
    label: &str,
    export: &PortObject,
    terminal: &PortObject,
    family: &str,
) -> Arc<StageColumn> {
    use pietto_plan::_project::project_sql_emission_parameters::{LiteralOrigin, OriginPort};
    let realization = rows::realization_of(ast, value, family);
    let terminal_ref: PlanRef = terminal.r#ref().clone().into();
    if let RowValue::SQLStageReference(reference) = value {
        return Arc::new(StageColumn {
            position,
            name: label.to_owned(),
            terminal: terminal_ref,
            ..(*reference.column).clone()
        });
    }
    // A captured outer field is computed per outer row, never a fixed value.
    let Some(constant) = rows::constant_of(value) else {
        return Arc::new(StageColumn::new(position, label, terminal_ref, realization));
    };
    let origin_port = |port: &PortObject| match port {
        PortObject::Port(port) => OriginPort::ProjectSQLPort(port.clone()),
        PortObject::Result(port) => OriginPort::ProjectSQLResultPort(port.clone()),
        PortObject::Stage(port) => OriginPort::ProjectSQLStagePort(port.clone()),
        PortObject::Join(_) => unreachable!("a value column's export is no JOIN port"),
        _ => unreachable!("the project path's value column exports a project port"),
    };
    let mut column = StageColumn::new(position, label, terminal_ref, realization);
    column.literal = Some(Arc::new(LiteralOrigin {
        value: constant,
        export: origin_port(export),
        terminal: origin_port(terminal),
    }));
    Arc::new(column)
}

/// py: `_project/project_sql_emission_ast.py:3169`
/// The statement premises one rendered node reads.
pub fn node_premises<R: EmissionRequest + ?Sized>(
    request: &R,
    realization: &rows::Realization,
    operands: &[Arc<rows::Realization>],
    kind: &str,
) -> Vec<Arc<Premise>> {
    let mut keys = vec!["operator_environment"];
    if realization.tag == "Text" || operands.iter().any(|item| item.tag == "Text") {
        keys.push("client_encoding");
    }
    if kind == "parameter" {
        keys.push("parameter_protocol");
    }
    statement_premises(request, &keys)
}

/// `rows.REQUIREMENT_RULES[kind]`.
fn requirement_rule(kind: &str) -> &'static str {
    rows::REQUIREMENT_RULES
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, rule)| *rule)
        .unwrap_or_else(|| panic!("KeyError: {kind:?}"))
}

/// py: `_project/project_sql_emission_ast.py:3180`
/// One requirement per actual node, in the exact order it is rendered.
pub fn value_requirements<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    value: &RowValue,
) -> Vec<GeneratedRequirement> {
    let family = request.family();
    let mut result = Vec::new();
    for node in rows::required_value_nodes(value) {
        let (original, realization, operands, evidence) = match &node {
            RowValue::SQLParameterRead(read) => {
                result.push(GeneratedRequirement::new(
                    "query_parameter",
                    read.original.r#ref(),
                    requirement_rule("query_parameter"),
                    node_premises(request, &read.realization, &[], "parameter"),
                ));
                continue;
            }
            RowValue::SQLBlockRead(read) => {
                result.extend(block_read_requirements(ast, request, read));
                continue;
            }
            RowValue::SQLListOperation(list) => {
                result.push(list_requirement(ast, request, list));
                continue;
            }
            RowValue::SQLOperation(operation) => (
                &operation.original,
                &operation.realization,
                operation
                    .operands
                    .iter()
                    .map(|item| rows::realization_of(ast, item, family))
                    .collect(),
                rows::checked_evidence(ast, family, operation)
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
            ),
            RowValue::SQLStageReference(reference) => (
                &reference.original,
                &reference.realization,
                Vec::new(),
                Vec::new(),
            ),
            RowValue::SQLCapturedReference(reference) => (
                &reference.original,
                &reference.realization,
                Vec::new(),
                Vec::new(),
            ),
            RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
                let constant = rows::constant_of(&node).expect("a constant chain");
                for leaf in parameters::value_nodes(&constant) {
                    let kind = match leaf {
                        parameters::ValueNode::SQLUnary(_) => "unary",
                        parameters::ValueNode::SQLAnchor(_) => "type_anchor",
                        parameters::ValueNode::SQLParameter(_) => "parameter",
                        _ => "literal",
                    };
                    let tag = parameters::tag_of(ast, leaf.original()).unwrap_or_default();
                    let premises =
                        parameters::anchor_premises(request.premises(), kind, tag, |p| {
                            matches!(p.scope, PremiseScope::Statement).then_some(p.key.as_str())
                        });
                    result.push(GeneratedRequirement::new(
                        kind,
                        leaf.original().r#ref(),
                        "R04",
                        premises.into_iter().cloned().collect(),
                    ));
                }
                continue;
            }
        };
        let kind = rows::requirement_kind(&node);
        result.push(
            GeneratedRequirement::new(
                kind,
                original.original_ref(),
                requirement_rule(kind),
                node_premises(request, realization, &operands, kind),
            )
            .with_evidence(evidence),
        );
    }
    result
}

/// py: `_project/project_sql_emission_ast.py:3247`
/// A list operation (S06): R05 over its operands; a list sum is the target's checked bigint
/// SUM, as a grouped one is.
pub fn list_requirement<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    node: &rows::SQLListOperation,
) -> GeneratedRequirement {
    let operands: Vec<_> = node
        .operands
        .iter()
        .map(|item| rows::realization_of(ast, item, request.family()))
        .collect();
    GeneratedRequirement::new(
        "list_operation",
        node.original.original_ref(),
        requirement_rule("list_operation"),
        node_premises(request, &node.realization, &operands, "list_operation"),
    )
    .with_evidence(if node.operation == "sum" {
        vec![rows::TARGET_CHECKED_SIGNED64.to_owned()]
    } else {
        Vec::new()
    })
}

/// py: `_project/project_sql_emission_ast.py:3264`
/// A block read, and the qualified scan when it reads a source; a membership operand keeps
/// its own requirements after these.
pub fn block_read_requirements<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    node: &Arc<rows::SQLBlockRead>,
) -> Vec<GeneratedRequirement> {
    let target = &node.target;
    let kind = rows::requirement_kind(&RowValue::SQLBlockRead(node.clone()));
    let operands = rows::block_read_operands(ast, node, request.family());
    let mut result = vec![GeneratedRequirement::new(
        kind,
        node.original.original_ref(),
        requirement_rule(kind),
        node_premises(request, &node.realization, &operands, kind),
    )];
    if target.source.is_some() {
        // Like a JOIN input, the read keeps the scan obligations of the physical relation it
        // reads.
        let Producer::Source(producer) = &target.producer else {
            panic!("AttributeError: a source read's producer is a bound source");
        };
        result.push(GeneratedRequirement::new(
            "qualified_scan",
            Subject::Target(target.clone()),
            "R01",
            applicable_premises(request, &producer.owner, None),
        ));
        result.extend(source_representations(request, producer));
    } else if let Producer::Unit(unit) = &target.producer
        && inline_body(unit)
    {
        // A capturing let read inline keeps every obligation of its own bodies.
        result.extend(_inline_requirements(ast, request, unit));
    }
    result
}

/// One `source_representation` (R02) per field of a scanned source, in field order.
fn source_representations<R: EmissionRequest + ?Sized>(
    request: &R,
    source: &BoundSource,
) -> Vec<GeneratedRequirement> {
    source
        .fields
        .iter()
        .map(|field| {
            GeneratedRequirement::new(
                "source_representation",
                Subject::Field(field.clone()),
                "R02",
                applicable_premises(request, &source.owner, Some(field)),
            )
        })
        .collect()
}

/// py: `_project/project_sql_emission_ast.py:3309`
pub fn _naming<R: EmissionRequest + ?Sized>(request: &R) -> Vec<Arc<Premise>> {
    statement_premises(request, &["identifier_case"])
}

/// py: `_project/project_sql_emission_ast.py:3317`
/// An inline let's bodies, innermost first, each as its own derived table.
pub fn _inline_requirements<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    body: &Unit,
) -> Vec<GeneratedRequirement> {
    let mut result = Vec::new();
    if let Some(inner) = inline_input(body) {
        result.extend(_inline_requirements(ast, request, &inner));
    }
    let naming = _naming(request);
    match body {
        Unit::Result(unit) => {
            // The let's ORDER BY and LIMIT over its inline projection.
            result.push(GeneratedRequirement::new(
                "inline_stage_use",
                &unit.scan.body.block.r#ref(),
                "R11",
                naming.clone(),
            ));
            result.extend(resulting::requirements(
                request.premises(),
                unit,
                &naming,
                |k, s, r, p| GeneratedRequirement::new(k, s, r, p),
            ));
            result.extend(_ordinal_requirements(unit));
            result.push(GeneratedRequirement::new(
                "read_only_select_bytes",
                Subject::Unit(body.clone()),
                "R23",
                Vec::new(),
            ));
        }
        Unit::Row(unit) => result.extend(_row_body_requirements(ast, request, unit, &naming)),
        _ => panic!("AttributeError: an inline body is a stage or result body"),
    }
    result
}

/// py: `_project/project_sql_emission_ast.py:3341`
/// A collected terminal's private ordinal: its ORDER items as a sequence.
pub fn _ordinal_requirements(body: &resulting::RowResultBody) -> Option<GeneratedRequirement> {
    body.ordinal.as_ref().map(|ordinal| {
        GeneratedRequirement::new(
            "collect_ordinal",
            &ordinal.order.order.r#ref(),
            "R27",
            Vec::new(),
        )
    })
}

/// py: `_project/project_sql_emission_ast.py:3352`
/// One Collect read: its lateral aggregate SELECT, its count and each array, a DISTINCT
/// terminal's ordinal wrapper, and a captured let's own bodies.
pub fn _collect_requirements<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    column: &collecting::CollectColumn,
    naming: &[Arc<Premise>],
) -> Vec<GeneratedRequirement> {
    let lateral = &column.lateral;
    let mut result = vec![
        GeneratedRequirement::new(
            "collect_lateral",
            &column.collect.r#ref(),
            "R27",
            naming.to_vec(),
        ),
        GeneratedRequirement::new(
            "collect_count",
            &column.export.plan_ref(),
            "R27",
            Vec::new(),
        ),
    ];
    result.extend(
        lateral.arrays.iter().map(|(child, ..)| {
            GeneratedRequirement::new("collect_array", child, "R27", Vec::new())
        }),
    );
    if let Some(wrapper) = &lateral.wrapper {
        result.push(GeneratedRequirement::new(
            "collect_ordinal",
            &lateral.ordinal.order.order.r#ref(),
            "R27",
            Vec::new(),
        ));
        result.push(GeneratedRequirement::new(
            "read_only_select_bytes",
            Subject::Symbol(wrapper.clone()),
            "R23",
            Vec::new(),
        ));
    }
    if let Producer::Unit(unit) = &lateral.target.producer
        && inline_body(unit)
    {
        result.extend(_inline_requirements(ast, request, unit));
    }
    result.push(GeneratedRequirement::new(
        "read_only_select_bytes",
        Subject::Lateral(lateral.clone()),
        "R23",
        Vec::new(),
    ));
    result
}

/// py: `_project/project_sql_emission_ast.py:3379`
/// A physical relation read keeps its source realization and field representation
/// obligations wherever it is scanned.
pub fn scan_requirements<R: EmissionRequest + ?Sized>(
    request: &R,
    producer: &Arc<BoundSource>,
) -> Vec<GeneratedRequirement> {
    let mut result = vec![GeneratedRequirement::new(
        "qualified_scan",
        Subject::Source(producer.clone()),
        "R01",
        applicable_premises(request, &producer.owner, None),
    )];
    result.extend(source_representations(request, producer));
    result
}

/// `column.port.nulling` of a JOIN unit's output (AttributeError for a non-JOIN port).
fn join_output_nulling(column: &joining::JoinOutput) -> bool {
    let port = match column {
        joining::JoinOutput::Column(column) => {
            return match &column.port {
                OrCompiled::Project(port) => !port.nulling.is_empty(),
                OrCompiled::Compiled(port) => !port.nulling().is_empty(),
            };
        }
        joining::JoinOutput::Withheld(column) => &column.port,
        joining::JoinOutput::Group(column) => column.port(),
    };
    match port {
        PortObject::Join(port) => !port.nulling.is_empty(),
        PortObject::Compiled(port) => !port.nulling().is_empty(),
        _ => panic!("AttributeError: a JOIN output port has nulling"),
    }
}

/// py: `_project/project_sql_emission_ast.py:3401`
/// Every requirement this JOIN occurrence's own structure introduces.
pub fn join_requirements<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    unit: &joining::JoinBody,
    naming: &[Arc<Premise>],
) -> Vec<GeneratedRequirement> {
    let join = unit.join.r#ref();
    let named = |kind: &str, subject: Subject, rule: &str| {
        GeneratedRequirement::new(kind, subject, rule, naming.to_vec())
    };
    let mut result = vec![named(
        "join",
        (&join).into(),
        joining::join_rule(unit.authored_kind()),
    )];
    for item in [&unit.inputs.0, &unit.inputs.1] {
        result.push(named("join_input", (&item.original.r#ref()).into(), "R07"));
        match &item.producer {
            // A JOIN input that reaches a physical relation keeps the same source realization
            // and field representation obligations as any other scan.
            Producer::Source(producer) => {
                result.push(GeneratedRequirement::new(
                    "qualified_scan",
                    Subject::Input(item.clone()),
                    "R01",
                    applicable_premises(request, &producer.owner, None),
                ));
                result.extend(source_representations(request, producer));
            }
            // A capturing let executed LATERAL keeps its own bodies' obligations.
            Producer::Unit(producer) if inline_body(producer) => {
                result.push(named(
                    "lateral_input",
                    (&item.original.r#ref()).into(),
                    "R11",
                ));
                result.extend(_inline_requirements(ast, request, producer));
            }
            _ => {}
        }
    }
    for item in &unit.equalities {
        result.push(named(
            "relationship_equality",
            (&item.original.r#ref()).into(),
            "R07",
        ));
    }
    if let Some(predicate) = &unit.predicate {
        let realization = rows::realization_of(ast, predicate, request.family());
        result.push(GeneratedRequirement::new(
            "match_condition",
            unit.on().map_or(Subject::None, Subject::Ref),
            "R07",
            node_premises(request, &realization, &[], "match_condition"),
        ));
        result.extend(value_requirements(ast, request, predicate));
    }
    if unit.authored_kind() == AuthoredJoinKind::Full {
        result.push(named("full_condition", (&join).into(), "R09"));
    }
    if unit.membership.is_some() {
        result.push(named("membership", (&join).into(), "R11"));
        result.push(named("correlation", (&join).into(), "R11"));
        result.push(named(
            "sentinel",
            unit.sentinel.as_ref().map_or(Subject::None, Subject::from),
            "R11",
        ));
        if let Producer::Unit(Unit::Result(_) | Unit::Set(_) | Unit::Values(_)) =
            &unit.inputs.1.producer
        {
            // The right side is a complete post-DISTINCT/ORDER/LIMIT or SET terminal;
            // membership wraps that terminal, never its projection, an operand or a source.
            result.push(named(
                "complete_right_terminal",
                (&unit.inputs.1.original.r#ref()).into(),
                "R11",
            ));
        }
    }
    for column in &unit.columns {
        result.push(named(
            "join_output",
            (&column.port_plan_ref()).into(),
            "R07",
        ));
        if join_output_nulling(column) {
            result.push(named(
                "null_extension",
                (&column.port_plan_ref()).into(),
                "R08",
            ));
        }
    }
    result
}

/// `getattr(query, "units", query.bodies)` of a row or JOIN query.
pub fn query_units(query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery) -> &[Unit] {
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    match query {
        Q::SQLRowQuery(query) => &query.bodies,
        Q::SQLJoinQuery(query) => &query.units,
        Q::SQLSelect(_) => panic!("AttributeError: 'SQLSelect' object has no attribute 'bodies'"),
        Q::CompiledSQLQuery(query) => query.bodies(),
    }
}

/// The units that the statement of a row or JOIN query writes: `query_units` without the columns
/// that nothing reads (`project_sql_emission_unread`).
pub fn statement_units<'q>(
    ast: &Ast,
    query: &'q crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
) -> &'q [Unit] {
    prepare_statement(ast, query, &mut false)
}

/// Only the call that fills the cache can certify that neither test pass changed its input.
pub(super) fn prepare_statement<'q>(
    ast: &Ast,
    query: &'q crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    same_tests: &mut bool,
) -> &'q [Unit] {
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    *same_tests = false;
    let units = query_units(query);
    let (written, request) = match query {
        Q::SQLRowQuery(query) => (&query.written, &query.request),
        Q::SQLJoinQuery(query) => (&query.written, &query.request),
        Q::CompiledSQLQuery(query) => return compiled_statement_units(query),
        Q::SQLSelect(_) => return units,
    };
    written.get_or_init(|| written_units(ast, WriterRequest::Project(request), units, same_tests))
}

/// `statement_units` of a compiled query, whose originals read no project arena.
pub fn compiled_statement_units(query: &CompiledSQLQuery) -> &[Unit] {
    let request = WriterRequest::Compiled(&query.request);
    (query.written)
        .get_or_init(|| written_units(&Ast::default(), request, query.bodies(), &mut false))
}

/// The most columns that the stages of a statement with earlier tests (`tests_first`) have together.
const STAGED_COLUMNS: usize = 1_000;

fn written_units(
    ast: &Ast,
    request: WriterRequest<'_>,
    units: &[Unit],
    same_tests: &mut bool,
) -> Vec<Unit> {
    let family = match request {
        WriterRequest::Project(request) => &request.family,
        WriterRequest::Compiled(request) => &request.family,
    };
    let narrowed;
    let units = if family == "postgres" {
        narrowed = super::project_sql_emission_unread::without_orphans(ast, units);
        &narrowed[..]
    } else {
        units
    };
    let read = |units: &[Unit]| {
        super::project_sql_emission_unread::written_units(
            ast,
            family,
            units,
            &super::project_sql_emission_rendering::missing_row_marks(ast, family, units),
            |units| super::project_sql_emission_rendering::cut_relations(ast, request, units),
        )
    };
    let apart = |written: Vec<Unit>| match family.as_str() {
        "mysql" => super::project_sql_emission_unread::inputs_apart(ast, &written),
        _ => written,
    };
    if matches!(request, WriterRequest::Project(request) if !request.early) {
        return apart(read(units));
    }
    let first = super::project_sql_emission_first::tests_first(ast, family, units);
    let mut written = read(&first);
    // The document of an emission has some 9 KB for each column of a stage, and at most 16 MiB.
    let columns = |units: &[Unit]| {
        units
            .iter()
            .map(|unit| unit.cte_columns().len())
            .sum::<usize>()
    };
    // shortcut: bound values have the numbers of the complete query, so no test moves where another
    // order of them would follow; when that costs time, number them over the written units.
    let bound = |units: &[Unit]| -> Vec<_> {
        let leaves = row_parameter_leaves(units);
        leaves.iter().map(|leaf| leaf.r#use().ordinal).collect()
    };
    let moved = first != units;
    if moved && (columns(&written) > STAGED_COLUMNS || bound(&first) != bound(units)) {
        written = read(units);
    }
    use super::project_sql_emission_first::tests_copied;
    let mut copies = false;
    if family == "mysql"
        && written
            .iter()
            .any(|u| matches!(u, Unit::Row(r) if r.window.is_some() || r.aggregation.is_some()))
    {
        let protected = tests_copied(ast, family, &written, true);
        copies = protected != written;
        written = protected;
    }
    let copied = tests_copied(ast, family, &written, false);
    let stored = copied != written;
    copies |= stored;
    if stored && super::project_sql_emission_rendering::stores_for_size(ast, request, &written) {
        written = copied;
    }
    let written = apart(written);
    // A retry can also omit tests around a value read only inside a conditional.
    *same_tests = !moved
        && !copies
        && super::project_sql_emission_branches::branch_outputs(ast, family, &written).is_empty();
    written
}

/// py: `_project/project_sql_emission_ast.py:3490`
pub fn build_row_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
) -> (Vec<OriginalRequirement>, Vec<GeneratedRequirement>) {
    let plan = request
        .plan()
        .expect("a prepared emission has a concrete plan");
    let generated_scopes = query_units(query).len() > 1;
    let original = request
        .report
        .report
        .entries
        .iter()
        .map(|entry| OriginalRequirement {
            entry: entry.clone().into(),
            rule: original_rule(ast, &plan, entry, generated_scopes).to_owned(),
        })
        .collect();
    (original, row_generated_requirements(ast, request, query))
}

/// py: `_project/project_sql_emission_ast.py:3503`
/// Original generated obligations over the actual closed dialect units.
/// shortcut: the project query types only; lane compiled adds `CompiledSQLQuery` (its lowering
/// calls this with a compiled request).
pub fn row_generated_requirements<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
) -> Vec<GeneratedRequirement> {
    let units = statement_units(ast, query);
    let generated_scopes = units.len() > 1;
    let naming = _naming(request);
    let named = |kind: &str, subject: Subject, rule: &str| {
        GeneratedRequirement::new(kind, subject, rule, naming.clone())
    };
    let bytes = |subject: Subject| {
        GeneratedRequirement::new("read_only_select_bytes", subject, "R23", Vec::new())
    };
    let mut generated = Vec::new();
    for unit in &units[..units.len().saturating_sub(1)] {
        generated.push(named("cte_definition", (&unit.block_ref()).into(), "R03"));
        generated.extend(
            unit.cte_columns()
                .iter()
                .map(|symbol| named("terminal_column", (&symbol.binding).into(), "R03")),
        );
    }
    for unit in units {
        match unit {
            Unit::Join(body) => generated.extend(join_requirements(ast, request, body, &naming)),
            Unit::Set(body) => {
                generated.extend(setting::requirements(request, body, &naming));
                generated.push(bytes(Subject::Unit(unit.clone())));
            }
            Unit::Values(body) => {
                generated.extend(valuing::requirements(
                    request.premises(),
                    body,
                    &naming,
                    |k, s, r, p| GeneratedRequirement::new(k, s, r, p),
                ));
                generated.push(bytes(Subject::Unit(unit.clone())));
            }
            Unit::Result(body) => {
                generated.push(named(
                    "stage_use",
                    (&body.scan.body.block.r#ref()).into(),
                    "R03",
                ));
                generated.extend(
                    body.scan
                        .body
                        .cte_columns
                        .iter()
                        .map(|symbol| named("stage_terminal", (&symbol.binding).into(), "R03")),
                );
                generated.extend(resulting::requirements(
                    request.premises(),
                    body,
                    &naming,
                    |k, s, r, p| GeneratedRequirement::new(k, s, r, p),
                ));
                generated.extend(_ordinal_requirements(body));
                generated.push(bytes(Subject::Unit(unit.clone())));
            }
            Unit::Row(body) => {
                generated.extend(_row_body_requirements(ast, request, body, &naming))
            }
        }
    }
    if generated_scopes {
        generated.push(GeneratedRequirement::new(
            "nonrecursive_with_bytes",
            Subject::Query(query.clone()),
            "R23",
            Vec::new(),
        ));
    }
    generated
}

/// The terminals of the relation that a use names, without those that the relation leaves out.
fn written_terminals(scan: &RowNamedUse) -> impl Iterator<Item = PlanRef> {
    let columns: HashSet<&PlanRef> = (scan.body.cte_columns().iter())
        .map(|symbol| &symbol.binding)
        .collect();
    (scan.binding.bindings.iter())
        .map(|link| terminal_plan_ref(&link.terminal))
        .filter(move |terminal| columns.contains(terminal))
}

/// py: `_project/project_sql_emission_ast.py:3568`
/// Every requirement one stage body's own structure and values introduce.
pub fn _row_body_requirements<R: EmissionRequest + ?Sized>(
    ast: &Ast,
    request: &R,
    body: &Arc<RowBody>,
    naming: &[Arc<Premise>],
) -> Vec<GeneratedRequirement> {
    let family = request.family();
    let named = |kind: &str, subject: Subject, rule: &str| {
        GeneratedRequirement::new(kind, subject, rule, naming.to_vec())
    };
    let mut result = Vec::new();
    match &body.scan {
        Scan::Source(scan) => {
            result.push(GeneratedRequirement::new(
                "qualified_scan",
                Subject::Scan(scan.clone()),
                "R01",
                applicable_premises(request, &scan.realization.owner, None),
            ));
            result.extend(source_representations(request, &scan.realization));
        }
        Scan::Named(scan) => {
            result.push(named("named_use", (&scan.r#use.r#ref()).into(), "R03"));
            result.extend(
                written_terminals(scan)
                    .map(|terminal| named("immediate_terminal", (&terminal).into(), "R03")),
            );
        }
        Scan::Join(scan) => {
            result.push(named("join_use", (&scan.tail.r#ref()).into(), "R07"));
            result.extend(
                scan.body
                    .cte_columns
                    .iter()
                    .map(|symbol| named("join_terminal", (&symbol.binding).into(), "R07")),
            );
        }
        Scan::Stage(scan) if inline_body(&Unit::Row(scan.body.clone())) => {
            result.push(named(
                "inline_stage_use",
                (&scan.block.r#ref()).into(),
                "R11",
            ));
        }
        Scan::Stage(scan) => {
            result.push(named("stage_use", (&scan.block.r#ref()).into(), "R03"));
            result.extend(
                scan.body
                    .cte_columns
                    .iter()
                    .map(|symbol| named("stage_terminal", (&symbol.binding).into(), "R03")),
            );
        }
        Scan::Input(input) => {
            result.push(named("stage_use", (&body.block.r#ref()).into(), "R03"));
            if let Producer::Source(producer) = &input.producer {
                result.push(GeneratedRequirement::new(
                    "qualified_scan",
                    Subject::Input(input.clone()),
                    "R01",
                    applicable_premises(request, &producer.owner, None),
                ));
                result.extend(source_representations(request, producer));
            }
        }
        Scan::Result(_) => panic!("AttributeError: a stage body never scans a result use"),
    }
    let operators = statement_premises(request, &["operator_environment"]);
    let operated = |kind: &str, subject: Subject, rule: &str| {
        GeneratedRequirement::new(kind, subject, rule, operators.clone())
    };
    let plain = |kind: &str, subject: Subject, rule: &str| {
        GeneratedRequirement::new(kind, subject, rule, Vec::new())
    };
    if let Some(aggregation) = &body.aggregation {
        result.push(operated(
            "aggregation",
            (&aggregation.aggregation.r#ref()).into(),
            "R12",
        ));
    }
    for column in &body.columns {
        match column {
            RowColumn::Carry(column) => {
                result.push(plain(
                    "carry_projection",
                    (&column.export.plan_ref()).into(),
                    "R05",
                ));
            }
            RowColumn::ResultGroup(column) => {
                result.push(plain(
                    "carry_projection",
                    (&column.export.plan_ref()).into(),
                    "R05",
                ));
            }
            RowColumn::Collect(column) => {
                result.extend(_collect_requirements(ast, request, column, naming));
            }
            RowColumn::AggregateKey(column) => {
                result.push(operated("group_key", (&column.key.r#ref()).into(), "R12"));
            }
            RowColumn::AggregateValue(column) => {
                let argument = (column.argument.as_ref())
                    .map(|argument| rows::realization_of(ast, argument, family));
                let fraction = (column.delimiter.as_ref())
                    .filter(|_| column.function == "quantile")
                    .map(|fraction| rows::realization_of(ast, fraction, family));
                let evidence = grouping::aggregate_evidence(
                    family,
                    &column.function,
                    argument.as_deref(),
                    fraction.as_deref(),
                );
                result.push(
                    operated("aggregate", (&column.aggregate.r#ref()).into(), "R13")
                        .with_evidence(evidence),
                );
                for value in column
                    .argument
                    .iter()
                    .chain(&column.delimiter)
                    .chain(&column.extra_arguments)
                    .chain(column.order_by.iter().map(|order| &order.value))
                {
                    result.extend(value_requirements(ast, request, value));
                }
            }
            RowColumn::AggregateProjection(column) => {
                result.push(plain(
                    "result_projection",
                    (&column.projection.r#ref).into(),
                    "R12",
                ));
            }
            RowColumn::Window(column) => {
                // R14 owns the computation, its input BAG and its result representation; R15
                // owns the realized frame and named components. Each generated structure keeps
                // its own cause.
                let policy = || match &column.window {
                    OrCompiled::Project(window) => Subject::from(&window.policy),
                    OrCompiled::Compiled(window) => (window.policy.clone())
                        .map_or(Subject::None, |p| Subject::Ref(PlanRef::Compiled(p))),
                };
                result.push(
                    operated("window_computation", (&column.window.r#ref()).into(), "R14")
                        .with_evidence(windowing::aggregate_evidence(
                            family,
                            &column.function,
                            &column.arguments,
                        )),
                );
                result.push(plain("window_specification", policy(), "R15"));
                // The frame's offsets that parameters give are one requirement of its policy.
                let offsets = (column.specification.frame.iter()).flat_map(|f| &f.parameters);
                for parameter in (column.arguments.iter())
                    .filter_map(|a| a.parameter.as_ref())
                    .chain(offsets.flatten().next())
                {
                    result.push(GeneratedRequirement::new(
                        "query_parameter",
                        parameter.original.r#ref(),
                        requirement_rule("query_parameter"),
                        node_premises(request, &parameter.realization, &[], "parameter"),
                    ));
                }
                // R15-INT-OFFSET-V1: a finite offset keeps its signed64 domain obligation, and
                // a RANGE offset its threshold arithmetic, per use.
                if let Some(frame) = &column.specification.frame
                    && [&frame.start, &frame.end]
                        .iter()
                        .any(|(kind, _)| windowing::OFFSET_BOUNDS.iter().any(|(k, _)| k == kind))
                {
                    result.push(plain("window_frame_offset_domain", policy(), "R15"));
                    if frame.unit == "range" {
                        result.push(operated("window_range_arithmetic", policy(), "R15"));
                    }
                }
                for (_, read) in &column.specification.partitions {
                    result.push(plain(
                        "window_partition_comparison",
                        (&read.terminal).into(),
                        "R14",
                    ));
                }
                for item in &column.specification.orders {
                    result.push(plain(
                        "window_order_comparison",
                        (&item.read.terminal).into(),
                        "R14",
                    ));
                }
            }
            RowColumn::WindowProjection(column) => {
                result.push(plain(
                    "window_result_projection",
                    (&column.projection.r#ref).into(),
                    "R17",
                ));
            }
            RowColumn::Value(column) => {
                result.push(plain(
                    "computed_projection",
                    (&column.export.plan_ref()).into(),
                    "R05",
                ));
                result.extend(value_requirements(ast, request, &column.value));
            }
        }
    }
    if let Some(predicate) = &body.predicate {
        let satisfying = body.block.kind().value() == "satisfying";
        result.push(operated(
            if satisfying {
                "satisfying_root"
            } else {
                "predicate_root"
            },
            (&predicate.original.r#ref()).into(),
            if satisfying { "R12" } else { "R06" },
        ));
        result.extend(value_requirements(ast, request, &predicate.value));
    }
    result.push(plain(
        "read_only_select_bytes",
        Subject::Unit(Unit::Row(body.clone())),
        "R23",
    ));
    result
}

/// py: `_project/project_sql_emission_ast.py:3760`
/// An inline let body's value roots in rendering order: its own columns, its inline
/// predecessor, then its own predicate or LIMIT.
pub fn inline_values(body: &Unit) -> Vec<RowValue> {
    let mut values: Vec<RowValue> = match body {
        Unit::Row(b) => b
            .columns
            .iter()
            .filter_map(|column| match column {
                RowColumn::Value(c) => Some(c.value.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    if let Some(inner) = inline_input(body) {
        values.extend(inline_values(&inner));
    }
    values.extend(limit_value(body));
    if let Unit::Row(b) = body
        && let Some(predicate) = &b.predicate
    {
        values.push(predicate.value.clone());
    }
    values
}

/// The placeholder of a result body's LIMIT, which renders last.
fn limit_value(body: &Unit) -> Option<RowValue> {
    let Unit::Result(body) = body else {
        return None;
    };
    (body.limit.as_ref()?.parameter()).map(|read| RowValue::SQLParameterRead(read.clone()))
}

/// py: `_project/project_sql_emission_ast.py:3772`
/// A JOIN unit's value roots in rendering order: a LATERAL right input's inline let, then the
/// JOIN predicate.
pub fn join_values(unit: &joining::JoinBody) -> Vec<RowValue> {
    let mut values = Vec::new();
    if let Producer::Unit(right) = &unit.inputs.1.producer
        && inline_body(right)
    {
        values.extend(inline_values(right));
    }
    if let Some(predicate) = &unit.predicate {
        values.push(predicate.clone());
    }
    values
}

/// py: `_project/project_sql_emission_ast.py:3784`
/// Every value node in exact SQL order; an inline let's own nodes follow the read that renders
/// it, after a membership read's left operand.
pub fn spliced_value_nodes(values: &[RowValue]) -> Vec<RowValue> {
    let mut result = Vec::new();
    for value in values {
        let nodes = rows::rendered_value_nodes(value);
        let mut pending: HashMap<usize, Vec<Vec<RowValue>>> = HashMap::new();
        for (position, node) in nodes.iter().enumerate() {
            result.push(node.clone());
            if let RowValue::SQLBlockRead(read) = node
                && let Producer::Unit(unit) = &read.target.producer
                && inline_body(unit)
            {
                let end = position + rows::rendered_value_nodes(node).len() - 1;
                pending
                    .entry(end)
                    .or_default()
                    .push(spliced_value_nodes(&inline_values(unit)));
            }
            // An inner read closes before the read whose operand holds it.
            for spliced in pending.remove(&position).into_iter().flatten().rev() {
                result.extend(spliced);
            }
        }
    }
    result
}

/// py: `_project/project_sql_emission_ast.py:3804`
/// Native parameter leaves in exact rendering order across every unit (`query.units`, or a
/// row query's bodies).
pub fn row_parameter_leaves(units: &[Unit]) -> Vec<ParameterLeaf> {
    let mut result = Vec::new();
    for value in row_value_roots(units) {
        let value = match value {
            ValueRoot::Window(argument) => {
                result.extend(argument.parameter.iter().cloned().map(ParameterLeaf::Read));
                continue;
            }
            ValueRoot::Value(value) | ValueRoot::Again(value) => value,
        };
        result.extend(value_parameters(&value));
    }
    result
}

/// The parameter leaves of one value, in rendering order.
pub(super) fn value_parameters(value: &RowValue) -> Vec<ParameterLeaf> {
    let mut result = Vec::new();
    for node in spliced_value_nodes(std::slice::from_ref(value)) {
        match &node {
            RowValue::SQLParameterRead(read) => result.push(ParameterLeaf::Read(read.clone())),
            RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
                let constant = rows::constant_of(&node).expect("a constant chain");
                result.extend(
                    parameters::value_nodes(&constant)
                        .into_iter()
                        .filter_map(|leaf| match leaf {
                            parameters::ValueNode::SQLParameter(leaf) => {
                                Some(ParameterLeaf::Leaf(leaf))
                            }
                            _ => None,
                        }),
                );
            }
            _ => {}
        }
    }
    result
}

/// A native parameter leaf (`row_parameter_leaves`): a header-parameter read or a fixed
/// parameter slot.
#[derive(Clone)]
pub enum ParameterLeaf {
    Read(Arc<rows::SQLParameterRead>),
    Leaf(Arc<parameters::SQLParameter>),
}
impl ParameterLeaf {
    /// `leaf.use`.
    pub fn r#use(&self) -> &Arc<parameters::NativeUse> {
        match self {
            Self::Read(read) => &read.r#use,
            Self::Leaf(leaf) => &leaf.r#use,
        }
    }
}

/// py: `_project/project_sql_emission_ast.py:3854`
/// Nodes whose check waits for a binding, in exact rendering order: row operations and
/// header-parameter counts (`query.units`, or a row query's bodies).
pub fn row_binding_obligations(units: &[Unit]) -> Vec<Obligation> {
    let mut result = Vec::new();
    for value in row_value_roots(units) {
        match value {
            ValueRoot::Window(argument) => {
                if let Some(parameter) = &argument.parameter
                    && parameter.realization.obligation.is_some()
                {
                    result.push(Obligation::Read(parameter.clone()));
                }
            }
            // The second writing of an operand is the same check.
            ValueRoot::Again(_) => {}
            ValueRoot::Value(value) => {
                let first = result.len();
                for node in spliced_value_nodes(std::slice::from_ref(&value)) {
                    match node {
                        // The second writing of an operand is the same check.
                        RowValue::SQLOperation(operation)
                            if operation.realization.obligation.is_some()
                                && !result[first..].iter().any(|seen| {
                                    matches!(seen, Obligation::Operation(seen)
                                        if seen.original == operation.original)
                                }) =>
                        {
                            result.push(Obligation::Operation(operation));
                        }
                        RowValue::SQLParameterRead(read)
                            if read.realization.obligation.is_some() =>
                        {
                            result.push(Obligation::Read(read));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    result
}

/// A rendered value root: a row value, one that the SQL writes again, or a window argument.
#[derive(Clone)]
pub enum ValueRoot {
    Value(RowValue),
    Again(RowValue),
    Window(Arc<windowing::WindowArgument>),
}

/// A node whose check waits for a binding (`row_binding_obligations`).
#[derive(Clone)]
pub enum Obligation {
    Read(Arc<rows::SQLParameterRead>),
    Operation(Arc<rows::SQLOperation>),
}

/// py: `_project/project_sql_emission_ast.py:3871`
/// Rendered value roots in unit and SELECT-list order (see the Python docstring): a private
/// view of the already verified AST.
pub fn row_value_roots(units: &[Unit]) -> Vec<ValueRoot> {
    let mut result = Vec::new();
    for unit in units {
        let body = match unit {
            Unit::Join(body) => {
                result.extend(join_values(body).into_iter().map(ValueRoot::Value));
                continue;
            }
            Unit::Row(body) => body,
            _ => {
                result.extend(limit_value(unit).map(ValueRoot::Value));
                continue;
            }
        };
        let mut last = Vec::new();
        // The further SELECTs of grouping sets, each with all values.
        let mut again: Vec<Vec<ValueRoot>> = Vec::new();
        for column in &body.columns {
            match column {
                RowColumn::Value(c) => result.push(ValueRoot::Value(c.value.clone())),
                RowColumn::AggregateValue(c) => {
                    aggregate_roots(c, ValueRoot::Value, &mut result);
                    again.resize_with(again.len().max(c.again.len()), Vec::new);
                    for (written, roots) in c.again.iter().zip(&mut again) {
                        aggregate_roots(written, ValueRoot::Again, roots);
                    }
                }
                RowColumn::Window(c) => {
                    // The frame's own writing is the check of a guard's placeholder too.
                    let guard = (c.guard.iter()).filter_map(|guard| guard.parameter.clone());
                    result.extend(guard.map(RowValue::SQLParameterRead).map(ValueRoot::Again));
                    result.extend(c.arguments.iter().cloned().map(ValueRoot::Window));
                    let after = windowing::frame_last(c);
                    (if after { &mut last } else { &mut result }).extend(
                        (c.specification
                            .frame
                            .iter()
                            .flat_map(|frame| &frame.parameters))
                        .flatten()
                        .map(|read| ValueRoot::Value(RowValue::SQLParameterRead(read.clone()))),
                    );
                }
                _ => {}
            }
        }
        result.extend(again.into_iter().flatten());
        result.extend(lateral_values(unit).into_iter().map(ValueRoot::Value));
        if let Some(predicate) = &body.predicate {
            result.push(ValueRoot::Value(predicate.value.clone()));
        }
        result.append(&mut last);
    }
    result
}

/// What one writing of an aggregate reads, in the order of its SQL.
fn aggregate_roots(
    column: &grouping::AggregateValueColumn,
    root: fn(RowValue) -> ValueRoot,
    result: &mut Vec<ValueRoot>,
) {
    let Some(argument) = &column.argument else {
        return;
    };
    result.push(root(argument.clone()));
    result.extend(column.delimiter.iter().cloned().map(root));
    result.extend(column.extra_arguments.iter().cloned().map(root));
    for (argument, test) in &column.repeats {
        result.push(ValueRoot::Again(argument.clone()));
        result.extend(test.iter().cloned().map(ValueRoot::Again));
    }
    result.extend(
        column
            .order_by
            .iter()
            .map(|order| root(order.value.clone())),
    );
}

/// The realization of a read of one column, below any unary plus and any `local` or `instant` in
/// `"UTC"`, which leave no trace in the SQL of MySQL.
fn column_read<'a>(ast: &Ast, value: &'a RowValue) -> Option<&'a rows::Realization> {
    match value {
        RowValue::SQLStageReference(read) => Some(&read.realization),
        RowValue::SQLCapturedReference(read) => Some(&read.realization),
        RowValue::SQLOperation(sign)
            if sign.kind == "sign" && sign.original.operator(ast) == Some("+") =>
        {
            column_read(ast, sign.operands.first()?)
        }
        RowValue::SQLOperation(call) if durations::in_utc(ast, call) => {
            column_read(ast, call.operands.first()?)
        }
        _ => None,
    }
}

/// Whether a `same_value` of `operands` compares two columns, one of the `types` of
/// `equated_types`. That it reads them as never NULL can rest on the equality that MySQL drops.
pub(super) fn beside_equality(ast: &Ast, types: &HashSet<String>, operands: &[RowValue]) -> bool {
    let reads: Option<Vec<_>> = operands.iter().map(|v| column_read(ast, v)).collect();
    reads.is_some_and(|reads| reads.iter().any(|read| types.contains(held_type(read))))
}

/// The type of a column as MySQL holds it: one column can be read as an `Instant` and as a `Timestamp`.
fn held_type(read: &rows::Realization) -> &str {
    match read.tag.as_str() {
        "Instant" => "Timestamp",
        tag => tag,
    }
}

/// The types of each two columns, one of which can be NULL, that a statement compares by `=`, or
/// by `<>`, which NOT makes `=`. Where an index lookup by `a <=> b` serves a table, MySQL drops
/// `a = b` there and keeps two NULLs, or with batched key access pairs a NULL with a 0, so that a
/// `same_value` of two columns of such a type gives it no column to look up by.
// server fault: equality-beside-a-null-safe-one
pub(super) fn equated_types(ast: &Ast, units: &[Unit]) -> HashSet<String> {
    let mut types = HashSet::new();
    let mut equated = |left: &rows::Realization, right: &rows::Realization| {
        if rows::truthy(&left.nullable) || rows::truthy(&right.nullable) {
            types.extend([left, right].map(|side| held_type(side).to_owned()));
        }
    };
    for unit in units {
        if let Unit::Join(join) = unit {
            for pair in &join.equalities {
                if let (Some(left), Some(right)) = (&pair.left.realization, &pair.right.realization)
                {
                    equated(left, right);
                }
            }
        }
    }
    for root in row_value_roots(units) {
        let ValueRoot::Value(value) = root else {
            continue;
        };
        for node in spliced_value_nodes(std::slice::from_ref(&value)) {
            match &node {
                RowValue::SQLOperation(operation) => {
                    let equal = match operation.kind.as_str() {
                        "comparison" => {
                            matches!(operation.original.operator(ast), Some("==" | "!="))
                        }
                        kind => kind == "membership",
                    };
                    let mut reads = operation.operands.iter().map(|v| column_read(ast, v));
                    if equal && let Some(Some(first)) = reads.next() {
                        for read in reads.flatten() {
                            equated(first, read);
                        }
                    }
                }
                RowValue::SQLBlockRead(read) => {
                    if let Some(first) = read.operands.first().and_then(|v| column_read(ast, v)) {
                        equated(first, first);
                    }
                }
                _ => {}
            }
        }
    }
    types
}

/// py: `_project/project_sql_emission_ast.py:3905`
/// The value roots of the captured lets this body collects (see the Python docstring); only a
/// stage body has laterals.
pub fn lateral_values(body: &Unit) -> Vec<RowValue> {
    let Unit::Row(body) = body else {
        return Vec::new();
    };
    body.laterals
        .iter()
        .filter_map(|lateral| match &lateral.target.producer {
            Producer::Unit(unit) if inline_body(unit) => Some(inline_values(unit)),
            _ => None,
        })
        .flatten()
        .collect()
}

/// py: `_project/project_sql_emission_ast.py:3918`
#[derive(Debug)]
pub struct CompiledSQLQuery {
    pub request:
        std::sync::Arc<crate::_project::project_sql_emission_contract::CompiledPreparedEmission>,
    pub units: Vec<Unit>,
    pub nodes: i64,
    /// `written_units` of the units, which the statement writes.
    pub written: std::sync::OnceLock<Vec<Unit>>,
}
impl PartialEq for CompiledSQLQuery {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLQuery {}
impl std::hash::Hash for CompiledSQLQuery {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledSQLQuery {
    /// py: line 3926
    pub fn bodies(&self) -> &[Unit] {
        &self.units
    }
}
