//! Mirror of `pietto._project.project_sql_plan_requirements` (`src/pietto/_project/project_sql_plan_requirements.py`, 1845 lines; Pietto 191f0eed).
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

use std::collections::HashMap;
use std::slice::from_ref;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_project_base::_project::project_verification_scope::{Check, Proven};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;

use crate::_project::project_sql_plan::{
    ProjectSQLDemand, ProjectSQLOrigin, ProjectSQLPlan, ProjectSQLPlanRef, Raised, entry_owner,
};
use crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind;
use crate::_project::project_sql_plan_results::ProjectSQLResultDemandKind;
use crate::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable;

type Ref = Arc<ProjectSQLPlanRef>;

/// Test-only call counts of the report stages (L5-FORGE-INDEX §4, Q2 (b)): Python's forbid tests
/// replaced them with functions that fail if called.
#[cfg(test)]
pub(crate) mod calls {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static CALLS: RefCell<HashMap<&'static str, usize>> = RefCell::new(HashMap::new());
    }
    pub(crate) fn hit(name: &'static str) {
        CALLS.with(|calls| *calls.borrow_mut().entry(name).or_default() += 1);
    }
    pub(crate) fn count(name: &str) -> usize {
        CALLS.with(|calls| calls.borrow().get(name).copied().unwrap_or(0))
    }
}

/// py: `_project/project_sql_plan_requirements.py:40`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLDemandFamily {
    /// `SOURCE`
    Source,
    /// `EXPORT`
    Export,
    /// `EXPRESSION`
    Expression,
    /// `STAGE_VALUE`
    StageValue,
    /// `FILTER`
    Filter,
    /// `SCOPE`
    Scope,
    /// `JOIN`
    Join,
    /// `AGGREGATE`
    Aggregate,
    /// `WINDOW`
    Window,
    /// `RESULT`
    Result,
    /// `SET`
    Set,
    /// `VALUES`
    Values,
    /// `LITERAL`
    Literal,
    /// `COLLECTION`
    Collection,
}
impl ProjectSQLDemandFamily {
    pub const ALL: &'static [Self] = &[
        Self::Source,
        Self::Export,
        Self::Expression,
        Self::StageValue,
        Self::Filter,
        Self::Scope,
        Self::Join,
        Self::Aggregate,
        Self::Window,
        Self::Result,
        Self::Set,
        Self::Values,
        Self::Literal,
        Self::Collection,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Source => "source_realization",
            Self::Export => "export_representation",
            Self::Expression => "expression",
            Self::StageValue => "stage_value",
            Self::Filter => "filter",
            Self::Scope => "scope",
            Self::Join => "join",
            Self::Aggregate => "aggregation",
            Self::Window => "window",
            Self::Result => "result",
            Self::Set => "set",
            Self::Values => "values",
            Self::Literal => "fixed_literal_transport",
            Self::Collection => "collection",
        }
    }
}
impl PartialOrd for ProjectSQLDemandFamily {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLDemandFamily {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_requirements.py:57`
pub use crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily as F;

/// py: `_project/project_sql_plan_requirements.py:58`
/// `DEMAND_FAMILIES[type(demand)]`: the family of each demand class (closed here).
pub fn demand_family(
    demand: &crate::_project::project_sql_plan::ProjectSQLDemand,
) -> ProjectSQLDemandFamily {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    match demand {
        D::ProjectSQLSourceRealizationDemand(_) => F::Source,
        D::ProjectSQLExportRepresentationDemand(_) => F::Export,
        D::ProjectSQLExpressionDemand(_) => F::Expression,
        D::ProjectSQLStageValueDemand(_) => F::StageValue,
        D::ProjectSQLFilterDemand(_) => F::Filter,
        D::ProjectSQLScopeDemand(_) => F::Scope,
        D::ProjectSQLJoinDemand(_) => F::Join,
        D::ProjectSQLAggregateDemand(_) => F::Aggregate,
        D::ProjectSQLWindowDemand(_) => F::Window,
        D::ProjectSQLResultDemand(_) => F::Result,
        D::ProjectSQLSetDemand(_) => F::Set,
        D::ProjectSQLValuesDemand(_) => F::Values,
        D::ProjectSQLLiteralDemand(_) => F::Literal,
        D::ProjectSQLCollectionDemand(_) => F::Collection,
    }
}

/// py: `_project/project_sql_plan_requirements.py:77`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectSQLDemandSubkind {
    ProjectSQLExpressionRole(
        crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole,
    ),
    ProjectSQLStageKind(crate::_project::project_sql_plan_expressions::ProjectSQLStageKind),
    ProjectSQLStagePortKind(crate::_project::project_sql_plan_expressions::ProjectSQLStagePortKind),
    ProjectSQLJoinDemandKind(crate::_project::project_sql_plan_joins::ProjectSQLJoinDemandKind),
    ProjectSQLAggregateDemandKind(
        crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind,
    ),
    ProjectSQLWindowDemandKind(
        crate::_project::project_sql_plan_windows::ProjectSQLWindowDemandKind,
    ),
    ProjectSQLResultDemandKind(
        crate::_project::project_sql_plan_results::ProjectSQLResultDemandKind,
    ),
    ProjectSQLSetDemandKind(crate::_project::project_sql_plan_sets::ProjectSQLSetDemandKind),
    ProjectSQLValuesDemandKind(
        crate::_project::project_sql_plan_values::ProjectSQLValuesDemandKind,
    ),
    ProjectSQLLiteralTag(crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag),
    ProjectSQLCollectionDemandKind(
        crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemandKind,
    ),
    None,
}
impl ProjectSQLDemandSubkind {
    /// `None if subkind is None else subkind.value`.
    pub fn value(&self) -> Option<&'static str> {
        match *self {
            Self::ProjectSQLExpressionRole(v) => Some(v.value()),
            Self::ProjectSQLStageKind(v) => Some(v.value()),
            Self::ProjectSQLStagePortKind(v) => Some(v.value()),
            Self::ProjectSQLJoinDemandKind(v) => Some(v.value()),
            Self::ProjectSQLAggregateDemandKind(v) => Some(v.value()),
            Self::ProjectSQLWindowDemandKind(v) => Some(v.value()),
            Self::ProjectSQLResultDemandKind(v) => Some(v.value()),
            Self::ProjectSQLSetDemandKind(v) => Some(v.value()),
            Self::ProjectSQLValuesDemandKind(v) => Some(v.value()),
            Self::ProjectSQLLiteralTag(v) => Some(v.value()),
            Self::ProjectSQLCollectionDemandKind(v) => Some(v.value()),
            Self::None => None,
        }
    }
}

/// py: `_project/project_sql_plan_requirements.py:93`
/// An added producer variant/member requires a report rule, not a catch-all bucket.
pub static SUBKINDS: std::sync::LazyLock<
    indexmap::IndexMap<
        crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily,
        Vec<crate::_project::project_sql_plan_requirements::ProjectSQLDemandSubkind>,
    >,
> = std::sync::LazyLock::new(|| {
    use crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind as A;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLExpressionRole as R, ProjectSQLStageKind as K, ProjectSQLStagePortKind as P,
    };
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinDemandKind as J;
    use crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag as L;
    use crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemandKind as C;
    use crate::_project::project_sql_plan_results::ProjectSQLResultDemandKind as Q;
    use crate::_project::project_sql_plan_sets::ProjectSQLSetDemandKind as S;
    use crate::_project::project_sql_plan_values::ProjectSQLValuesDemandKind as V;
    use crate::_project::project_sql_plan_windows::ProjectSQLWindowDemandKind as W;
    use ProjectSQLDemandSubkind as X;
    indexmap::IndexMap::from([
        (F::Source, vec![X::None]),
        (F::Export, vec![X::None]),
        (
            F::Expression,
            [
                R::Match,
                R::Let,
                R::Where,
                R::Select,
                R::AggregateArgument,
                R::Satisfying,
                R::Qualify,
                R::Order,
            ]
            .map(X::ProjectSQLExpressionRole)
            .to_vec(),
        ),
        (
            F::StageValue,
            [P::Input, P::Export]
                .map(X::ProjectSQLStagePortKind)
                .to_vec(),
        ),
        (
            F::Filter,
            [R::Where, R::Satisfying, R::Qualify]
                .map(X::ProjectSQLExpressionRole)
                .to_vec(),
        ),
        (
            F::Scope,
            [
                K::Let,
                K::Where,
                K::Projection,
                K::Aggregate,
                K::Satisfying,
                K::Window,
                K::Qualify,
            ]
            .map(X::ProjectSQLStageKind)
            .to_vec(),
        ),
        (
            F::Join,
            [
                J::JoinRows,
                J::MatchInput,
                J::MatchField,
                J::OutputField,
                J::RelationshipEquality,
                J::PostMatchScope,
                J::SingleMatch,
                J::ProofContext,
            ]
            .map(X::ProjectSQLJoinDemandKind)
            .to_vec(),
        ),
        (
            F::Aggregate,
            [
                A::GroupingAndEmptyInput,
                A::GroupComparison,
                A::AggregateOperation,
                A::ResultProjection,
                A::RetainedRisk,
            ]
            .map(X::ProjectSQLAggregateDemandKind)
            .to_vec(),
        ),
        (
            F::Window,
            [
                W::InputBagAndResult,
                W::InputUse,
                W::Argument,
                W::Policy,
                W::Projection,
            ]
            .map(X::ProjectSQLWindowDemandKind)
            .to_vec(),
        ),
        (
            F::Result,
            [
                Q::Boundary,
                Q::Port,
                Q::Distinct,
                Q::Comparison,
                Q::Order,
                Q::OrderItem,
                Q::Expression,
                Q::Use,
                Q::Hidden,
                Q::Limit,
                Q::Export,
            ]
            .map(X::ProjectSQLResultDemandKind)
            .to_vec(),
        ),
        (
            F::Set,
            [
                S::Operation,
                S::Properties,
                S::Comparison,
                S::Operand,
                S::Input,
                S::Column,
            ]
            .map(X::ProjectSQLSetDemandKind)
            .to_vec(),
        ),
        (
            F::Values,
            [V::Rows, V::Column]
                .map(X::ProjectSQLValuesDemandKind)
                .to_vec(),
        ),
        (
            F::Literal,
            [L::Bool, L::Int, L::Text, L::Float, L::Decimal]
                .map(X::ProjectSQLLiteralTag)
                .to_vec(),
        ),
        (
            F::Collection,
            [
                C::Collect,
                C::CollectOrder,
                C::CollectExport,
                C::UnnestRows,
                C::UnnestSource,
            ]
            .map(X::ProjectSQLCollectionDemandKind)
            .to_vec(),
        ),
    ])
});

/// py: `_project/project_sql_plan_requirements.py:193`
pub struct ProjectSQLDemandScope {
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub stages: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub input_uses: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLDemandScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLDemandScope {}
impl std::hash::Hash for ProjectSQLDemandScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:201`
pub struct ProjectSQLDemandEntry {
    pub position: i64,
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub demand: crate::_project::project_sql_plan::ProjectSQLDemand,
    pub family: crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily,
    pub subkind: crate::_project::project_sql_plan_requirements::ProjectSQLDemandSubkind,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub scope:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandScope>,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLOrigin>,
}
impl PartialEq for ProjectSQLDemandEntry {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLDemandEntry {}
impl std::hash::Hash for ProjectSQLDemandEntry {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLDemandEntry {
    /// py: line 212
    pub fn origin_owner(&self) -> &Arc<ProjectDeclarationOccurrence> {
        &self.origin.owner
    }
    /// py: line 216
    pub fn literal_requirements(
        &self,
    ) -> &[crate::_project::project_sql_plan_literals::ProjectSQLLiteralRequirement] {
        match &self.demand {
            ProjectSQLDemand::ProjectSQLLiteralDemand(demand) => &demand.requirements,
            _ => &[],
        }
    }
}

/// py: `_project/project_sql_plan_requirements.py:224`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLDemandLinkKind {
    /// `LITERAL_CONTEXT`
    LiteralContext,
    /// `PROOF_ROOT`
    ProofRoot,
    /// `PROOF_CHILD`
    ProofChild,
}
impl ProjectSQLDemandLinkKind {
    pub const ALL: &'static [Self] = &[Self::LiteralContext, Self::ProofRoot, Self::ProofChild];
    pub fn value(self) -> &'static str {
        match self {
            Self::LiteralContext => "literal_ancestor_context",
            Self::ProofRoot => "single_match_root_proof",
            Self::ProofChild => "single_match_child_proof",
        }
    }
}
impl PartialOrd for ProjectSQLDemandLinkKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLDemandLinkKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_requirements.py:231`
pub struct ProjectSQLDemandLink {
    pub position: i64,
    pub kind: crate::_project::project_sql_plan_requirements::ProjectSQLDemandLinkKind,
    pub source:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>,
    pub target:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>,
}
impl PartialEq for ProjectSQLDemandLink {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLDemandLink {}
impl std::hash::Hash for ProjectSQLDemandLink {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:239`
pub struct ProjectSQLSingleMatchReport {
    pub original: std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLSingleMatch>,
    pub entry:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>,
    pub proof_entries:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
    pub state: pietto_project_core::_project::project_single_match::ProjectSingleMatchState,
    pub enforcement_required: bool,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for ProjectSQLSingleMatchReport {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSingleMatchReport {}
impl std::hash::Hash for ProjectSQLSingleMatchReport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:248`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLRealizationPosture {
    /// `PENDING`
    Pending,
}
impl ProjectSQLRealizationPosture {
    pub const ALL: &'static [Self] = &[Self::Pending];
    pub fn value(self) -> &'static str {
        match self {
            Self::Pending => "pending_lowering_realization",
        }
    }
}
impl PartialOrd for ProjectSQLRealizationPosture {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLRealizationPosture {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_requirements.py:253`
pub struct ProjectSQLHiddenOrderReport {
    pub original:
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLHiddenOrderRequirement>,
    pub entry:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>,
    pub posture: crate::_project::project_sql_plan_requirements::ProjectSQLRealizationPosture,
}
impl PartialEq for ProjectSQLHiddenOrderReport {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLHiddenOrderReport {}
impl std::hash::Hash for ProjectSQLHiddenOrderReport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:259`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLAggregateEvidenceKind {
    /// `GROUP_PROTECTION`
    GroupProtection,
    /// `GRAIN_LINKAGE`
    GrainLinkage,
    /// `PAIR_LINKAGE`
    PairLinkage,
}
impl ProjectSQLAggregateEvidenceKind {
    pub const ALL: &'static [Self] =
        &[Self::GroupProtection, Self::GrainLinkage, Self::PairLinkage];
    pub fn value(self) -> &'static str {
        match self {
            Self::GroupProtection => "group_protection",
            Self::GrainLinkage => "grain_linkage",
            Self::PairLinkage => "pair_linkage",
        }
    }
}
impl PartialOrd for ProjectSQLAggregateEvidenceKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLAggregateEvidenceKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_requirements.py:265`
/// `RISK_KINDS[type(source)]`: the risk source union is closed here.
pub fn risk_kind(
    source: &crate::_project::project_sql_plan_aggregation::Risk,
) -> ProjectSQLAggregateEvidenceKind {
    use crate::_project::project_sql_plan_aggregation::Risk;
    match source {
        Risk::ProjectJoinedGroupProtection(_) => ProjectSQLAggregateEvidenceKind::GroupProtection,
        Risk::ProjectJoinedAggregateGrainLinkage(_) => {
            ProjectSQLAggregateEvidenceKind::GrainLinkage
        }
        Risk::ProjectJoinedAggregatePairLinkage(_) => ProjectSQLAggregateEvidenceKind::PairLinkage,
    }
}

/// py: `_project/project_sql_plan_requirements.py:275`
pub struct ProjectSQLAggregateEvidenceReport {
    pub original:
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateRisk>,
    pub entry:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>,
    pub kind: crate::_project::project_sql_plan_requirements::ProjectSQLAggregateEvidenceKind,
}
impl PartialEq for ProjectSQLAggregateEvidenceReport {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLAggregateEvidenceReport {}
impl std::hash::Hash for ProjectSQLAggregateEvidenceReport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:283`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLReportTargetPosture {
    /// `NOT_ASSESSED`
    NotAssessed,
}
impl ProjectSQLReportTargetPosture {
    pub const ALL: &'static [Self] = &[Self::NotAssessed];
    pub fn value(self) -> &'static str {
        match self {
            Self::NotAssessed => "not_assessed",
        }
    }
}
impl PartialOrd for ProjectSQLReportTargetPosture {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLReportTargetPosture {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_requirements.py:288`
pub struct ProjectSQLDemandFamilyReport {
    pub family: crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily,
    pub entries:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
}
impl PartialEq for ProjectSQLDemandFamilyReport {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLDemandFamilyReport {}
impl std::hash::Hash for ProjectSQLDemandFamilyReport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:294`
pub struct ProjectSQLRequirementSummary {
    pub demand_count: i64,
    pub families: Vec<
        std::sync::Arc<
            crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamilyReport,
        >,
    >,
    pub original_proved: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLSingleMatchReport>,
    >,
    pub enforcement_required: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLSingleMatchReport>,
    >,
    pub pending_realizations: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLHiddenOrderReport>,
    >,
    pub aggregate_evidence: Vec<
        std::sync::Arc<
            crate::_project::project_sql_plan_requirements::ProjectSQLAggregateEvidenceReport,
        >,
    >,
    pub target: crate::_project::project_sql_plan_requirements::ProjectSQLReportTargetPosture,
}
impl PartialEq for ProjectSQLRequirementSummary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRequirementSummary {}
impl std::hash::Hash for ProjectSQLRequirementSummary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:305`
pub struct ProjectSQLRequirementIndexes {
    pub by_ref: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>,
    >,
    pub by_subject: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
    >,
    pub by_definition: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
    >,
    pub by_stage: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
    >,
    pub by_input_use: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
    >,
    pub by_family: indexmap::IndexMap<
        crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily,
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
    >,
    pub originals: indexmap::IndexMap<
        usize,
        (
            ProjectSQLRequirementOriginal,
            Vec<
                std::sync::Arc<
                    crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry,
                >,
            >,
        ),
    >,
    pub outgoing: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandLink>>,
    >,
    pub incoming: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandLink>>,
    >,
}
impl PartialEq for ProjectSQLRequirementIndexes {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRequirementIndexes {}
impl std::hash::Hash for ProjectSQLRequirementIndexes {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:318`
pub struct ProjectSQLRequirementReport {
    pub source_verification: std::sync::Arc<crate::_project::project_sql_plan_verification::ProjectSQLPlanVerification>,
    pub plan: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlan>,
    pub completed: std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    pub analysis_bundle: std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    pub selected_owner: std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub literal_policy: crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
    pub envelope: std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLFixedEnvelope>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub input_uses: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLInputUse>>,
    pub entries: Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>>,
    pub links: Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLDemandLink>>,
    pub single_matches: Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLSingleMatchReport>>,
    pub hidden_realizations: Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLHiddenOrderReport>>,
    pub aggregate_evidence: Vec<std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLAggregateEvidenceReport>>,
    pub indexes: std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLRequirementIndexes>,
    pub summary: std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLRequirementSummary>,
    /// Set once its complete check passed against its own `source_verification`.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}
impl PartialEq for ProjectSQLRequirementReport {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRequirementReport {}
impl std::hash::Hash for ProjectSQLRequirementReport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
// py line 336: `__init__` raises TypeError (closed); `_build_report` is the one constructor.

/// py: `_project/project_sql_plan_requirements.py:342`
pub fn _require_plan(
    ast: &Ast,
    verification: &ProjectSQLPlanVerification,
) -> Result<Arc<ProjectSQLPlan>, Raised> {
    let refused = || {
        Raised::value_error("Requirement reports require an exact current VERIFIED plan request.")
    };
    if !verification.verified() {
        return Err(refused());
    }
    let ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) = &verification.plan else {
        return Err(refused());
    };
    let current = match verify_project_sql_plan(
        ast,
        &verification.plan,
        &verification.completed,
        &verification.analysis_bundle,
        &verification.selected_owner,
        verification.literal_policy,
        verification.envelope.as_ref(),
    ) {
        Ok(current) => current,
        // `except (AttributeError, KeyError, IndexError, TypeError)` re-raises as the refusal.
        Err(raised)
            if matches!(
                raised.class,
                "AttributeError" | "KeyError" | "IndexError" | "TypeError"
            ) =>
        {
            return Err(refused());
        }
        Err(raised) => return Err(raised),
    };
    if !current.verified()
        || !verification
            .envelope
            .as_ref()
            .is_some_and(|e| Arc::ptr_eq(e, &plan.fixed_envelope))
        || verification.literal_policy != plan.literal_policy
    {
        return Err(refused());
    }
    Ok(plan.clone())
}

/// The `.kind` that `classify` reads from `nodes[demand.subject]`: stage ports and
/// SELECT blocks, the subjects of STAGE_VALUE and SCOPE demands.
/// shortcut: Python reads `.kind` from any node; a subject of another class
/// fails here with KeyError, which the builder reports with the same refusal
/// unless that class's `.kind` were an admitted subkind. Widen if a producer
/// ever gives these demands another subject class.
#[derive(Default)]
pub struct SubjectKinds {
    pub stage_ports: HashMap<Ref, ProjectSQLDemandSubkind>,
    pub blocks: HashMap<Ref, ProjectSQLDemandSubkind>,
}

/// py: `_project/project_sql_plan_requirements.py:369`
/// Pure indexes of existing node membership, not demand classification. Stages
/// include actual block/JOIN/result/SET scopes and their retained aggregate/window
/// operators. Their query facets deliberately overlap.
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
pub fn context_index(
    plan: &ProjectSQLPlan,
) -> Result<
    (
        SubjectKinds,
        IndexMap<Ref, Arc<ProjectSQLDemandScope>>,
        Vec<Ref>,
    ),
    Raised,
> {
    #[cfg(test)]
    calls::hit("context_index");
    use crate::_project::project_sql_plan_expressions::ProjectSQLSite as Site;
    use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as LetSite;
    use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as ProjectionSite;
    use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as FilterSite;
    let key_error = || Raised::new("KeyError", "");
    let mut inputs: IndexMap<Ref, Vec<Ref>> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (d.r#ref.clone(), Vec::new()))
        .collect();
    for r#use in &plan.input_uses {
        inputs
            .get_mut(&r#use.consumer)
            .ok_or_else(key_error)?
            .push(r#use.r#ref.clone());
    }
    let owners: HashMap<*const ProjectDeclarationOccurrence, Ref> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (Arc::as_ptr(&entry_owner(&d.entry)), d.r#ref.clone()))
        .collect();
    let mut kinds = SubjectKinds::default();
    let mut contexts: IndexMap<Ref, Arc<ProjectSQLDemandScope>> = IndexMap::new();
    let mut stages = Vec::new();
    let put = |contexts: &mut IndexMap<Ref, Arc<ProjectSQLDemandScope>>,
               r#ref: &Ref,
               definition: &Ref,
               stage_refs: Vec<Ref>,
               input_refs: Option<Vec<Ref>>|
     -> Result<(), Raised> {
        let input_uses = match input_refs {
            Some(refs) => refs,
            None => inputs.get(definition).ok_or_else(key_error)?.clone(),
        };
        let scope = ProjectSQLDemandScope {
            definition: definition.clone(),
            stages: stage_refs,
            input_uses,
        };
        contexts.insert(r#ref.clone(), Arc::new(scope));
        Ok(())
    };
    // `contexts[value.ref] = contexts[parent]`
    let inherit = |contexts: &mut IndexMap<Ref, Arc<ProjectSQLDemandScope>>,
                   r#ref: &Ref,
                   parent: &Ref|
     -> Result<(), Raised> {
        let context = contexts.get(parent).ok_or_else(key_error)?.clone();
        contexts.insert(r#ref.clone(), context);
        Ok(())
    };
    let context_of = |contexts: &IndexMap<Ref, Arc<ProjectSQLDemandScope>>, r#ref: &Ref| {
        contexts.get(r#ref).cloned().ok_or_else(key_error)
    };
    for definition in &plan.bindings.definitions {
        put(
            &mut contexts,
            &definition.r#ref,
            &definition.r#ref,
            Vec::new(),
            None,
        )?;
    }
    for value in plan.source_ports.iter().chain(&plan.all_exports) {
        put(&mut contexts, &value.r#ref, &value.owner, Vec::new(), None)?;
    }
    for r#use in &plan.input_uses {
        put(
            &mut contexts,
            &r#use.r#ref,
            &r#use.consumer,
            Vec::new(),
            Some(vec![r#use.r#ref.clone()]),
        )?;
        for port in &r#use.ports {
            put(
                &mut contexts,
                &port.r#ref,
                &r#use.consumer,
                Vec::new(),
                Some(vec![r#use.r#ref.clone()]),
            )?;
        }
    }
    let mut simple_stages: Vec<(&Ref, &Ref)> = Vec::new();
    simple_stages.extend(plan.blocks.iter().map(|s| (&s.r#ref, &s.definition)));
    simple_stages.extend(plan.joins.iter().map(|s| (&s.r#ref, &s.definition)));
    simple_stages.extend(plan.join_tails.iter().map(|s| (&s.r#ref, &s.definition)));
    simple_stages.extend(
        plan.result_boundaries
            .iter()
            .map(|s| (&s.r#ref, &s.definition)),
    );
    simple_stages.extend(plan.set_bodies.iter().map(|s| (&s.r#ref, &s.definition)));
    simple_stages.extend(plan.values_bodies.iter().map(|s| (&s.r#ref, &s.definition)));
    for (r#ref, definition) in simple_stages {
        put(&mut contexts, r#ref, definition, vec![r#ref.clone()], None)?;
        stages.push(r#ref.clone());
    }
    for block in &plan.blocks {
        kinds.blocks.insert(
            block.r#ref.clone(),
            ProjectSQLDemandSubkind::ProjectSQLStageKind(block.kind),
        );
    }
    let operators = plan
        .aggregations
        .iter()
        .map(|s| (&s.r#ref, &s.definition, &s.block))
        .chain(
            plan.windows
                .iter()
                .map(|s| (&s.r#ref, &s.definition, &s.block)),
        );
    for (r#ref, definition, block) in operators {
        put(
            &mut contexts,
            r#ref,
            definition,
            vec![block.clone(), r#ref.clone()],
            None,
        )?;
        stages.push(r#ref.clone());
    }
    for site in &plan.expression_sites {
        let (block, extra) = match site {
            Site::ProjectSQLExpressionSite(s) => (&s.block, None),
            Site::ProjectSQLJoinedSite(s) => (&s.block, None),
            Site::ProjectSQLMatchSite(s) => (&s.block, None),
            Site::ProjectSQLAggregateSite(s) => (&s.block, Some(s.aggregation.clone())),
            Site::ProjectSQLQualifySite(s) => (&s.block, None),
        };
        let context = context_of(&contexts, block)?;
        let mut stage_refs = context.stages.clone();
        stage_refs.extend(extra);
        put(
            &mut contexts,
            site.r#ref(),
            &context.definition,
            stage_refs,
            None,
        )?;
    }
    for expression in &plan.expressions {
        inherit(&mut contexts, expression.r#ref(), expression.site().r#ref())?;
    }
    for port in &plan.stage_ports {
        kinds.stage_ports.insert(
            port.r#ref.clone(),
            ProjectSQLDemandSubkind::ProjectSQLStagePortKind(port.kind),
        );
        inherit(&mut contexts, &port.r#ref, &port.block)?;
    }
    for value in &plan.operands {
        inherit(&mut contexts, &value.r#ref, value.site.r#ref())?;
    }
    for value in &plan.let_values {
        let site = match &value.site {
            LetSite::ProjectSQLExpressionSite(s) => &s.r#ref,
            LetSite::ProjectSQLJoinedSite(s) => &s.r#ref,
        };
        inherit(&mut contexts, &value.r#ref, site)?;
    }
    for value in &plan.filters {
        let site = match &value.site {
            FilterSite::ProjectSQLExpressionSite(s) => &s.r#ref,
            FilterSite::ProjectSQLJoinedSite(s) => &s.r#ref,
            FilterSite::ProjectSQLAggregateSite(s) => &s.r#ref,
            FilterSite::ProjectSQLQualifySite(s) => &s.r#ref,
        };
        inherit(&mut contexts, &value.r#ref, site)?;
    }
    for value in &plan.projections {
        let site = match &value.site {
            ProjectionSite::ProjectSQLExpressionSite(s) => &s.r#ref,
            ProjectionSite::ProjectSQLJoinedSite(s) => &s.r#ref,
            ProjectionSite::ProjectSQLAggregateSite(s) => &s.r#ref,
        };
        inherit(&mut contexts, &value.r#ref, site)?;
    }
    for value in &plan.join_inputs {
        let context = context_of(&contexts, &value.join)?;
        let input_refs = value.binding_use.iter().cloned().collect();
        put(
            &mut contexts,
            &value.r#ref,
            &context.definition,
            context.stages.clone(),
            Some(input_refs),
        )?;
    }
    for value in &plan.join_ports {
        inherit(&mut contexts, &value.r#ref, &value.block)?;
    }
    for value in &plan.relationship_matches {
        inherit(&mut contexts, &value.r#ref, &value.join)?;
    }
    for value in &plan.single_matches {
        let owner = owners
            .get(&Arc::as_ptr(&value.request.owner))
            .ok_or_else(key_error)?;
        put(
            &mut contexts,
            &value.r#ref,
            owner,
            value.joins.clone(),
            None,
        )?;
    }
    for value in &plan.single_match_proofs {
        let context = context_of(&contexts, &value.obligation)?;
        put(
            &mut contexts,
            &value.r#ref,
            &context.definition,
            value.joins.clone(),
            None,
        )?;
    }
    for value in &plan.group_keys {
        inherit(&mut contexts, &value.r#ref, &value.aggregation)?;
    }
    for value in &plan.aggregates {
        inherit(&mut contexts, &value.r#ref, &value.aggregation)?;
    }
    for value in &plan.aggregate_risks {
        inherit(&mut contexts, &value.r#ref, &value.aggregation)?;
    }
    for value in &plan.aggregate_projections {
        let context = context_of(&contexts, &value.aggregation)?;
        put(
            &mut contexts,
            &value.r#ref,
            &context.definition,
            vec![value.block.clone(), value.aggregation.clone()],
            None,
        )?;
    }
    for value in &plan.window_uses {
        inherit(&mut contexts, &value.r#ref, &value.window)?;
    }
    for value in &plan.window_arguments {
        inherit(&mut contexts, &value.r#ref, &value.window)?;
    }
    for value in &plan.window_policies {
        inherit(&mut contexts, &value.r#ref, &value.window)?;
    }
    for value in &plan.window_projections {
        let context = context_of(&contexts, &value.window)?;
        put(
            &mut contexts,
            &value.r#ref,
            &context.definition,
            vec![value.block.clone(), value.window.clone()],
            None,
        )?;
    }
    for value in &plan.result_ports {
        let stage_refs = context_of(&contexts, &value.boundary)?.stages.clone();
        put(
            &mut contexts,
            &value.r#ref,
            &value.definition,
            stage_refs,
            None,
        )?;
    }
    for value in &plan.distincts {
        inherit(&mut contexts, &value.r#ref, &value.boundary)?;
    }
    for value in &plan.orders {
        inherit(&mut contexts, &value.r#ref, &value.boundary)?;
    }
    for value in &plan.result_limits {
        inherit(&mut contexts, &value.r#ref, &value.boundary)?;
    }
    for value in &plan.quotient_fields {
        inherit(&mut contexts, &value.r#ref, &value.distinct)?;
    }
    for value in &plan.order_items {
        inherit(&mut contexts, &value.r#ref, &value.ordering)?;
    }
    for value in &plan.order_expressions {
        inherit(&mut contexts, &value.r#ref, &value.item)?;
    }
    for value in &plan.order_uses {
        inherit(&mut contexts, &value.r#ref, &value.item)?;
    }
    for value in &plan.hidden_order_requirements {
        inherit(&mut contexts, &value.r#ref, &value.item)?;
    }
    for value in &plan.result_exports {
        let stage_refs = context_of(&contexts, &value.port)?.stages.clone();
        put(
            &mut contexts,
            &value.r#ref,
            &value.definition,
            stage_refs,
            None,
        )?;
    }
    for value in &plan.set_operands {
        let context = context_of(&contexts, &value.body)?;
        let input_refs = vec![value.r#use.r#ref.clone()];
        put(
            &mut contexts,
            &value.r#ref,
            &context.definition,
            context.stages.clone(),
            Some(input_refs),
        )?;
    }
    for value in &plan.set_inputs {
        inherit(&mut contexts, &value.r#ref, &value.operand)?;
    }
    for value in &plan.set_columns {
        inherit(&mut contexts, &value.r#ref, &value.body)?;
    }
    for value in &plan.values_columns {
        inherit(&mut contexts, &value.r#ref, &value.body)?;
    }
    for value in &plan.collects {
        let context = context_of(&contexts, &value.block)?;
        put(
            &mut contexts,
            &value.r#ref,
            &context.definition,
            context.stages.clone(),
            None,
        )?;
    }
    for value in &plan.unnests {
        inherit(&mut contexts, &value.r#ref, &value.join)?;
    }
    for site in &plan.literal_sites {
        let context = context_of(&contexts, &site.position.context_ref)?;
        let input_refs = context.input_uses.clone();
        put(
            &mut contexts,
            &site.r#ref,
            &context.definition,
            context.stages.clone(),
            Some(input_refs),
        )?;
    }
    for value in &plan.literal_slots {
        inherit(&mut contexts, &value.r#ref, &value.site.r#ref)?;
    }
    for value in &plan.fixed_envelope.values {
        inherit(&mut contexts, &value.r#ref, &value.slot.r#ref)?;
    }
    for value in &plan.bind_uses {
        inherit(&mut contexts, &value.r#ref, &value.slot.r#ref)?;
    }
    Ok((kinds, contexts, stages))
}

/// py: `_project/project_sql_plan_requirements.py:494`
/// Builder classifier; layer2 checks the closed taxonomy independently.
pub fn classify(
    demand: &ProjectSQLDemand,
    kinds: &SubjectKinds,
) -> Result<(ProjectSQLDemandFamily, ProjectSQLDemandSubkind), Raised> {
    #[cfg(test)]
    calls::hit("classify");
    use ProjectSQLDemand as D;
    use ProjectSQLDemandSubkind as X;
    let key_error = || Raised::new("KeyError", "");
    let family = demand_family(demand);
    let kind = match demand {
        D::ProjectSQLExpressionDemand(d) => X::ProjectSQLExpressionRole(d.site.role()),
        D::ProjectSQLFilterDemand(d) => X::ProjectSQLExpressionRole(filter_site_role(&d.site)),
        D::ProjectSQLStageValueDemand(d) => kinds
            .stage_ports
            .get(&d.subject)
            .ok_or_else(key_error)?
            .clone(),
        D::ProjectSQLScopeDemand(d) => kinds.blocks.get(&d.subject).ok_or_else(key_error)?.clone(),
        D::ProjectSQLLiteralDemand(d) => X::ProjectSQLLiteralTag(d.r#use.slot.tag),
        D::ProjectSQLSourceRealizationDemand(_) | D::ProjectSQLExportRepresentationDemand(_) => {
            X::None
        }
        D::ProjectSQLJoinDemand(d) => X::ProjectSQLJoinDemandKind(d.kind),
        D::ProjectSQLAggregateDemand(d) => X::ProjectSQLAggregateDemandKind(d.kind),
        D::ProjectSQLWindowDemand(d) => X::ProjectSQLWindowDemandKind(d.kind),
        D::ProjectSQLResultDemand(d) => X::ProjectSQLResultDemandKind(d.kind),
        D::ProjectSQLSetDemand(d) => X::ProjectSQLSetDemandKind(d.kind),
        D::ProjectSQLValuesDemand(d) => X::ProjectSQLValuesDemandKind(d.kind),
        D::ProjectSQLCollectionDemand(d) => X::ProjectSQLCollectionDemandKind(d.kind),
    };
    if !SUBKINDS[&family].contains(&kind) {
        return Err(Raised::value_error("Unhandled SQL demand subkind."));
    }
    Ok((family, kind))
}

/// `demand.site.role` of a FILTER demand.
fn filter_site_role(
    site: &crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
) -> crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole {
    use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
    match site {
        S::ProjectSQLExpressionSite(s) => s.role,
        S::ProjectSQLJoinedSite(s) => s.role,
        S::ProjectSQLAggregateSite(s) => s.role,
        S::ProjectSQLQualifySite(s) => s.role,
    }
}

/// py: `_project/project_sql_plan_requirements.py:514`
/// Ordered exact membership; a facet contains each flat entry at most once.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn _group<K: std::hash::Hash + Eq, V: Clone>(
    domain: impl IntoIterator<Item = K>,
    values: &[V],
    keys: impl Fn(&V) -> &[K],
) -> Result<IndexMap<K, Vec<V>>, Raised> {
    let mut groups: IndexMap<K, Vec<V>> = domain.into_iter().map(|key| (key, Vec::new())).collect();
    let mut seen: Vec<&K> = Vec::new();
    for value in values {
        let keys = keys(value);
        seen.clear();
        for key in keys {
            if seen.contains(&key) {
                continue;
            }
            groups
                .get_mut(key)
                .ok_or_else(|| Raised::new("KeyError", ""))?
                .push(value.clone());
            if keys.len() > 1 {
                seen.push(key);
            }
        }
    }
    Ok(groups)
}

/// One original record of `ProjectSQLRequirementIndexes.originals`: Python keys
/// them by `id()`; here by address, holding the record type-erased.
pub type ProjectSQLRequirementOriginal = Arc<dyn std::any::Any + Send + Sync>;

/// `id(value)`: the address of the shared record.
fn address<T: ?Sized>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value) as *const () as usize
}

/// py: `_project/project_sql_plan_requirements.py:523`
/// Pure index utility, shared after layer2 validates all supplied records.
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
pub fn index_members(
    plan: &ProjectSQLPlan,
    entries: &[Arc<ProjectSQLDemandEntry>],
    links: &[Arc<ProjectSQLDemandLink>],
    matches: &[Arc<ProjectSQLSingleMatchReport>],
    hidden: &[Arc<ProjectSQLHiddenOrderReport>],
    risks: &[Arc<ProjectSQLAggregateEvidenceReport>],
    contexts: &IndexMap<Ref, Arc<ProjectSQLDemandScope>>,
    stages: &[Ref],
) -> Result<ProjectSQLRequirementIndexes, Raised> {
    #[cfg(test)]
    calls::hit("index_members");
    use crate::_project::project_sql_plan_aggregation::Risk;
    type Bucket = (
        ProjectSQLRequirementOriginal,
        IndexMap<Ref, Arc<ProjectSQLDemandEntry>>,
    );
    let mut buckets: IndexMap<usize, Bucket> = IndexMap::new();
    let mut add = |key: usize,
                   original: ProjectSQLRequirementOriginal,
                   members: &[&Arc<ProjectSQLDemandEntry>]| {
        let bucket = buckets
            .entry(key)
            .or_insert_with(|| (original, IndexMap::new()));
        for member in members {
            bucket
                .1
                .entry(member.r#ref.clone())
                .or_insert_with(|| (*member).clone());
        }
    };
    macro_rules! add {
        ($value:expr, $members:expr) => {{
            let value = $value.clone();
            add(address(&value), value, $members)
        }};
    }
    for value in matches {
        let original = &value.original;
        let mut members = vec![&value.entry];
        members.extend(value.proof_entries.iter());
        add!(original, &members);
        add!(original.source, &members);
        add!(original.request, &members);
        add!(original.assessment, &members);
        for entry in &value.proof_entries {
            let ProjectSQLDemand::ProjectSQLJoinDemand(demand) = &entry.demand else {
                return Err(Raised::new("AttributeError", "witness"));
            };
            let crate::_project::project_sql_plan_joins::ProjectSQLJoinWitness::ProjectSQLSingleMatchProof(proof) =
                &demand.witness
            else {
                return Err(Raised::new("AttributeError", "source"));
            };
            add!(proof, &[entry]);
            add!(proof.source, &[entry]);
            add!(proof.source.source, &[entry]);
        }
    }
    for value in hidden {
        add!(value.original, &[&value.entry]);
        add!(value.original.source, &[&value.entry]);
        add!(value.original.proof, &[&value.entry]);
    }
    for value in risks {
        add!(value.original, &[&value.entry]);
        match &value.original.source {
            Risk::ProjectJoinedGroupProtection(source) => add!(source, &[&value.entry]),
            Risk::ProjectJoinedAggregateGrainLinkage(source) => add!(source, &[&value.entry]),
            Risk::ProjectJoinedAggregatePairLinkage(source) => add!(source, &[&value.entry]),
        }
    }
    for entry in entries {
        if let ProjectSQLDemand::ProjectSQLLiteralDemand(demand) = &entry.demand {
            add!(demand.r#use, &[entry]);
            add!(demand.r#use.slot, &[entry]);
            add!(demand.r#use.slot.site, &[entry]);
            add!(demand.value, &[entry]);
        }
    }
    // Membership order is the authoritative flat order, including overlaps.
    let originals = buckets
        .into_iter()
        .map(|(key, (source, values))| {
            let mut members: Vec<_> = values.into_values().collect();
            members.sort_by_key(|e| e.position);
            (key, (source, members))
        })
        .collect();
    let entry_refs: Vec<Ref> = entries.iter().map(|e| e.r#ref.clone()).collect();
    Ok(ProjectSQLRequirementIndexes {
        by_ref: entries
            .iter()
            .map(|e| (e.r#ref.clone(), e.clone()))
            .collect(),
        by_subject: _group(contexts.keys().cloned(), entries, |e| from_ref(&e.subject))?,
        by_definition: _group(
            plan.bindings.definitions.iter().map(|d| d.r#ref.clone()),
            entries,
            |e| from_ref(&e.scope.definition),
        )?,
        by_stage: _group(stages.iter().cloned(), entries, |e| &e.scope.stages)?,
        by_input_use: _group(
            plan.input_uses.iter().map(|u| u.r#ref.clone()),
            entries,
            |e| &e.scope.input_uses,
        )?,
        by_family: _group(ProjectSQLDemandFamily::ALL.iter().copied(), entries, |e| {
            from_ref(&e.family)
        })?,
        originals,
        outgoing: _group(entry_refs.iter().cloned(), links, |edge| {
            from_ref(&edge.source.r#ref)
        })?,
        incoming: _group(entry_refs.iter().cloned(), links, |edge| {
            from_ref(&edge.target.r#ref)
        })?,
    })
}

/// py: `_project/project_sql_plan_requirements.py:590`
pub fn build_summary(
    entries: &[Arc<ProjectSQLDemandEntry>],
    matches: &[Arc<ProjectSQLSingleMatchReport>],
    hidden: &[Arc<ProjectSQLHiddenOrderReport>],
    risks: &[Arc<ProjectSQLAggregateEvidenceReport>],
    indexes: &ProjectSQLRequirementIndexes,
) -> ProjectSQLRequirementSummary {
    #[cfg(test)]
    calls::hit("build_summary");
    ProjectSQLRequirementSummary {
        demand_count: entries.len() as i64,
        families: ProjectSQLDemandFamily::ALL
            .iter()
            .map(|family| {
                Arc::new(ProjectSQLDemandFamilyReport {
                    family: *family,
                    entries: indexes.by_family[family].clone(),
                })
            })
            .collect(),
        original_proved: matches
            .iter()
            .filter(|value| value.state == ProjectSingleMatchState::Proved)
            .cloned()
            .collect(),
        enforcement_required: matches
            .iter()
            .filter(|value| value.enforcement_required)
            .cloned()
            .collect(),
        pending_realizations: hidden.to_vec(),
        aggregate_evidence: risks.to_vec(),
        target: ProjectSQLReportTargetPosture::NotAssessed,
    }
}

/// py: `_project/project_sql_plan_requirements.py:611`
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
pub fn _build_report(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<ProjectSQLRequirementReport, Raised> {
    let key_error = || Raised::new("KeyError", "");
    let plan = _require_plan(ast, verification)?;
    let (kinds, contexts, stages) = context_index(&plan)?;
    let origins: HashMap<&Ref, &Arc<ProjectSQLOrigin>> =
        plan.origins.iter().map(|o| (&o.r#ref, o)).collect();
    let mut entries = Vec::new();
    for (position, demand) in plan.demands.iter().enumerate() {
        let (family, subkind) = classify(demand, &kinds)?;
        let subject = demand_subject(demand).clone();
        entries.push(Arc::new(ProjectSQLDemandEntry {
            position: position as i64,
            r#ref: demand_ref(demand).clone(),
            demand: demand.clone(),
            family,
            subkind,
            scope: contexts.get(&subject).ok_or_else(key_error)?.clone(),
            subject,
            origin: (*origins.get(demand_origin(demand)).ok_or_else(key_error)?).clone(),
        }));
    }
    let (expected, proofs, by_witness) = _expected_links(&plan, &entries)?;
    let links: Vec<Arc<ProjectSQLDemandLink>> = expected
        .into_iter()
        .enumerate()
        .map(|(position, (kind, source, target))| {
            Arc::new(ProjectSQLDemandLink {
                position: position as i64,
                kind,
                source,
                target,
            })
        })
        .collect();
    let mut matches = Vec::new();
    for original in &plan.single_matches {
        let state = original.assessment.state;
        if !matches!(
            state,
            ProjectSingleMatchState::Proved | ProjectSingleMatchState::LegalUnproved
        ) {
            return Err(Raised::value_error(
                "Requirement reports reject INVALID single-match evidence.",
            ));
        }
        matches.push(Arc::new(ProjectSQLSingleMatchReport {
            original: original.clone(),
            entry: (*by_witness.get(&original.r#ref).ok_or_else(key_error)?).clone(),
            proof_entries: proofs[&original.r#ref].clone(),
            state,
            enforcement_required: original.downstream_enforcement_required,
            diagnostic: original.diagnostic.clone(),
        }));
    }
    let (hidden_entries, risk_entries) = _hidden_and_risk_entries(&entries);
    let hidden = plan
        .hidden_order_requirements
        .iter()
        .map(|value| {
            Ok(Arc::new(ProjectSQLHiddenOrderReport {
                original: value.clone(),
                entry: (*hidden_entries.get(&value.r#ref).ok_or_else(key_error)?).clone(),
                posture: ProjectSQLRealizationPosture::Pending,
            }))
        })
        .collect::<Result<Vec<_>, Raised>>()?;
    let risks = plan
        .aggregate_risks
        .iter()
        .map(|value| {
            Ok(Arc::new(ProjectSQLAggregateEvidenceReport {
                original: value.clone(),
                entry: (*risk_entries.get(&value.r#ref).ok_or_else(key_error)?).clone(),
                kind: risk_kind(&value.source),
            }))
        })
        .collect::<Result<Vec<_>, Raised>>()?;
    let indexes = index_members(
        &plan, &entries, &links, &matches, &hidden, &risks, &contexts, &stages,
    )?;
    let summary = build_summary(&entries, &matches, &hidden, &risks, &indexes);
    Ok(ProjectSQLRequirementReport {
        source_verification: verification.clone(),
        completed: verification.completed.clone(),
        analysis_bundle: verification.analysis_bundle.clone(),
        selected_owner: verification.selected_owner.clone(),
        literal_policy: verification.literal_policy,
        envelope: plan.fixed_envelope.clone(),
        diagnostics: plan.diagnostics(),
        input_uses: plan.input_uses.clone(),
        entries,
        links,
        single_matches: matches,
        hidden_realizations: hidden,
        aggregate_evidence: risks,
        indexes: Arc::new(indexes),
        summary: Arc::new(summary),
        plan,
        proven: Default::default(),
    })
}

/// `(kind, source, target)` of one expected demand link.
type LinkRow = (
    ProjectSQLDemandLinkKind,
    Arc<ProjectSQLDemandEntry>,
    Arc<ProjectSQLDemandEntry>,
);

/// The expected links in flat entry order, each single match's proof entries,
/// and the JOIN entries by subject (the builder and layer2 derive them alike).
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
#[allow(clippy::type_complexity)]
fn _expected_links<'a>(
    plan: &'a ProjectSQLPlan,
    entries: &'a [Arc<ProjectSQLDemandEntry>],
) -> Result<
    (
        Vec<LinkRow>,
        IndexMap<&'a Ref, Vec<Arc<ProjectSQLDemandEntry>>>,
        HashMap<&'a Ref, &'a Arc<ProjectSQLDemandEntry>>,
    ),
    Raised,
> {
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinWitness as JW;
    let key_error = || Raised::new("KeyError", "");
    let by_ref: HashMap<&Ref, &Arc<ProjectSQLDemandEntry>> =
        entries.iter().map(|e| (&e.r#ref, e)).collect();
    let by_witness: HashMap<&Ref, &Arc<ProjectSQLDemandEntry>> = entries
        .iter()
        .filter(|e| matches!(e.demand, ProjectSQLDemand::ProjectSQLJoinDemand(_)))
        .map(|e| (&e.subject, e))
        .collect();
    let mut links: Vec<LinkRow> = Vec::new();
    let mut proofs: IndexMap<&Ref, Vec<Arc<ProjectSQLDemandEntry>>> = plan
        .single_matches
        .iter()
        .map(|value| (&value.r#ref, Vec::new()))
        .collect();
    for entry in entries {
        let mut link =
            |kind, targets: &[Ref], index: &HashMap<&Ref, &Arc<ProjectSQLDemandEntry>>| {
                for target in targets {
                    let target = (*index.get(target).ok_or_else(key_error)?).clone();
                    links.push((kind, entry.clone(), target));
                }
                Ok::<(), Raised>(())
            };
        match &entry.demand {
            ProjectSQLDemand::ProjectSQLLiteralDemand(demand) => {
                let contexts: Vec<Ref> = demand.contexts.iter().map(|d| d.r#ref.clone()).collect();
                link(ProjectSQLDemandLinkKind::LiteralContext, &contexts, &by_ref)?;
            }
            ProjectSQLDemand::ProjectSQLJoinDemand(demand) => match &demand.witness {
                JW::ProjectSQLSingleMatch(witness) => {
                    link(
                        ProjectSQLDemandLinkKind::ProofRoot,
                        &witness.proofs,
                        &by_witness,
                    )?;
                }
                JW::ProjectSQLSingleMatchProof(witness) => {
                    proofs
                        .get_mut(&witness.obligation)
                        .ok_or_else(key_error)?
                        .push(entry.clone());
                    link(
                        ProjectSQLDemandLinkKind::ProofChild,
                        &witness.children,
                        &by_witness,
                    )?;
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok((links, proofs, by_witness))
}

/// The RESULT HIDDEN and AGGREGATE RETAINED_RISK entries by subject.
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
#[allow(clippy::type_complexity)]
fn _hidden_and_risk_entries(
    entries: &[Arc<ProjectSQLDemandEntry>],
) -> (
    HashMap<&Ref, &Arc<ProjectSQLDemandEntry>>,
    HashMap<&Ref, &Arc<ProjectSQLDemandEntry>>,
) {
    let by = |family: F, subkind: ProjectSQLDemandSubkind| {
        entries
            .iter()
            .filter(|e| e.family == family && e.subkind == subkind)
            .map(|e| (&e.subject, e))
            .collect()
    };
    (
        by(
            F::Result,
            ProjectSQLDemandSubkind::ProjectSQLResultDemandKind(ProjectSQLResultDemandKind::Hidden),
        ),
        by(
            F::Aggregate,
            ProjectSQLDemandSubkind::ProjectSQLAggregateDemandKind(
                ProjectSQLAggregateDemandKind::RetainedRisk,
            ),
        ),
    )
}

/// py: `_project/project_sql_plan_requirements.py:736`
pub fn build_project_sql_requirement_report(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<ProjectSQLRequirementReport>, Raised> {
    #[cfg(test)]
    calls::hit("build_project_sql_requirement_report");
    match _build_report(ast, verification) {
        Ok(report) => Ok(Arc::new(report)),
        Err(raised) if caught(&raised) => Err(Raised::value_error(
            "Requirement report construction requires complete current plan evidence.",
        )),
        Err(raised) => Err(raised),
    }
}

/// Python's `except (AttributeError, IndexError, KeyError, TypeError, ValueError)`.
pub(crate) fn caught(raised: &Raised) -> bool {
    matches!(
        raised.class,
        "AttributeError" | "IndexError" | "KeyError" | "TypeError" | "ValueError"
    )
}

/// `demand.ref`.
pub fn demand_ref(demand: &ProjectSQLDemand) -> &Ref {
    demand_fields(demand).0
}

/// `demand.subject`.
pub fn demand_subject(demand: &ProjectSQLDemand) -> &Ref {
    demand_fields(demand).1
}

/// `demand.origin`.
pub fn demand_origin(demand: &ProjectSQLDemand) -> &Ref {
    demand_fields(demand).2
}

fn demand_fields(demand: &ProjectSQLDemand) -> (&Ref, &Ref, &Ref) {
    use ProjectSQLDemand as D;
    match demand {
        D::ProjectSQLLiteralDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLSetDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLValuesDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLResultDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLSourceRealizationDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLExportRepresentationDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLExpressionDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLStageValueDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLFilterDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLScopeDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLJoinDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLAggregateDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLWindowDemand(d) => (&d.r#ref, &d.subject, &d.origin),
        D::ProjectSQLCollectionDemand(d) => (&d.r#ref, &d.subject, &d.origin),
    }
}

/// py: `_project/project_sql_plan_requirements.py:747`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLRequirementIssue {
    /// `PLAN`
    Plan,
    /// `ROOTS`
    Roots,
    /// `ENTRIES`
    Entries,
    /// `LINKS`
    Links,
    /// `OBLIGATIONS`
    Obligations,
    /// `REALIZATIONS`
    Realizations,
    /// `RISKS`
    Risks,
    /// `INDEXES`
    Indexes,
    /// `SUMMARY`
    Summary,
    /// `STRUCTURE`
    Structure,
}
impl ProjectSQLRequirementIssue {
    pub const ALL: &'static [Self] = &[
        Self::Plan,
        Self::Roots,
        Self::Entries,
        Self::Links,
        Self::Obligations,
        Self::Realizations,
        Self::Risks,
        Self::Indexes,
        Self::Summary,
        Self::Structure,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Plan => "plan_request",
            Self::Roots => "report_roots",
            Self::Entries => "demand_entries",
            Self::Links => "related_demand_links",
            Self::Obligations => "single_match_evidence",
            Self::Realizations => "hidden_realizations",
            Self::Risks => "aggregate_evidence",
            Self::Indexes => "report_indexes",
            Self::Summary => "report_summary",
            Self::Structure => "report_structure",
        }
    }
}
impl PartialOrd for ProjectSQLRequirementIssue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLRequirementIssue {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_requirements.py:760`
/// The same members in the same order (`is`, element by element).
pub fn _same<T: ?Sized>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// `a is b` for optional shared records.
fn _same_optional<T: ?Sized>(actual: &Option<Arc<T>>, expected: &Option<Arc<T>>) -> bool {
    match (actual, expected) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_plan_requirements.py:768`
/// The same keys in the same order, each value compared by `same` (the
/// `single`/`originals` flags of Python are the caller's value comparison).
pub fn _same_index<K: PartialEq, V>(
    actual: &IndexMap<K, V>,
    expected: &IndexMap<K, V>,
    same: impl Fn(&V, &V) -> bool,
) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|((key, value), (wanted, items))| key == wanted && same(value, items))
}

/// py: `_project/project_sql_plan_requirements.py:791`
/// Layer2: the report against an independent reading of the current plan.
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
pub fn _verify_report(
    ast: &Ast,
    report: &ProjectSQLRequirementReport,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Vec<ProjectSQLRequirementIssue>, Raised> {
    use ProjectSQLRequirementIssue as Issue;
    let key_error = || Raised::new("KeyError", "");
    let plan = match _require_plan(ast, verification) {
        Ok(plan) => plan,
        Err(raised) if caught(&raised) => return Ok(vec![Issue::Plan]),
        Err(raised) => return Err(raised),
    };
    if !Arc::ptr_eq(&report.source_verification, verification)
        || !Arc::ptr_eq(&report.plan, &plan)
        || !Arc::ptr_eq(&report.completed, &verification.completed)
        || !Arc::ptr_eq(&report.analysis_bundle, &verification.analysis_bundle)
        || !Arc::ptr_eq(&report.selected_owner, &verification.selected_owner)
        || report.literal_policy != verification.literal_policy
        || !verification
            .envelope
            .as_ref()
            .is_some_and(|e| Arc::ptr_eq(e, &report.envelope))
        || !_same(&report.diagnostics, &plan.diagnostics())
        || !_same(&report.input_uses, &plan.input_uses)
    {
        return Ok(vec![Issue::Roots]);
    }
    let (kinds, contexts, stages) = context_index(&plan)?;
    let origins: HashMap<&Ref, &Arc<ProjectSQLOrigin>> =
        plan.origins.iter().map(|o| (&o.r#ref, o)).collect();
    if report.entries.len() != plan.demands.len() {
        return Ok(vec![Issue::Entries]);
    }
    for (i, (entry, demand)) in report.entries.iter().zip(&plan.demands).enumerate() {
        let subject = demand_subject(demand);
        let scope = contexts.get(subject).ok_or_else(key_error)?;
        // Independently read the actual carrier, never the builder classifier (py line 816);
        // an unadmitted kind is ENTRIES.
        let family = demand_family(demand);
        let kind = {
            use ProjectSQLDemand as D;
            use ProjectSQLDemandSubkind as X;
            match demand {
                D::ProjectSQLExpressionDemand(d) => X::ProjectSQLExpressionRole(d.site.role()),
                D::ProjectSQLFilterDemand(d) => {
                    X::ProjectSQLExpressionRole(filter_site_role(&d.site))
                }
                D::ProjectSQLStageValueDemand(d) => kinds
                    .stage_ports
                    .get(&d.subject)
                    .ok_or_else(key_error)?
                    .clone(),
                D::ProjectSQLScopeDemand(d) => {
                    kinds.blocks.get(&d.subject).ok_or_else(key_error)?.clone()
                }
                D::ProjectSQLLiteralDemand(d) => X::ProjectSQLLiteralTag(d.r#use.slot.tag),
                D::ProjectSQLSourceRealizationDemand(_)
                | D::ProjectSQLExportRepresentationDemand(_) => X::None,
                D::ProjectSQLJoinDemand(d) => X::ProjectSQLJoinDemandKind(d.kind),
                D::ProjectSQLAggregateDemand(d) => X::ProjectSQLAggregateDemandKind(d.kind),
                D::ProjectSQLWindowDemand(d) => X::ProjectSQLWindowDemandKind(d.kind),
                D::ProjectSQLResultDemand(d) => X::ProjectSQLResultDemandKind(d.kind),
                D::ProjectSQLSetDemand(d) => X::ProjectSQLSetDemandKind(d.kind),
                D::ProjectSQLValuesDemand(d) => X::ProjectSQLValuesDemandKind(d.kind),
                D::ProjectSQLCollectionDemand(d) => X::ProjectSQLCollectionDemandKind(d.kind),
            }
        };
        if !SUBKINDS[&family].contains(&kind) {
            return Ok(vec![Issue::Entries]);
        }
        if entry.position != i as i64
            || !Arc::ptr_eq(&entry.r#ref, demand_ref(demand))
            || entry.demand != *demand
            || !Arc::ptr_eq(&entry.subject, subject)
            || entry.family != family
            || entry.subkind != kind
        {
            return Ok(vec![Issue::Entries]);
        }
        let origin = origins.get(demand_origin(demand)).ok_or_else(key_error)?;
        if !Arc::ptr_eq(&entry.origin, origin)
            || !Arc::ptr_eq(&entry.scope.definition, &scope.definition)
            || !_same(&entry.scope.stages, &scope.stages)
            || !_same(&entry.scope.input_uses, &scope.input_uses)
        {
            return Ok(vec![Issue::Entries]);
        }
    }
    let (expected_links, proofs, join_entries) = _expected_links(&plan, &report.entries)?;
    if report.links.len() != expected_links.len() {
        return Ok(vec![Issue::Links]);
    }
    for (i, (link, (kind, source, target))) in report.links.iter().zip(&expected_links).enumerate()
    {
        if link.position != i as i64
            || link.kind != *kind
            || !Arc::ptr_eq(&link.source, source)
            || !Arc::ptr_eq(&link.target, target)
        {
            return Ok(vec![Issue::Links]);
        }
    }
    if report.single_matches.len() != plan.single_matches.len() {
        return Ok(vec![Issue::Obligations]);
    }
    for (record, original) in report.single_matches.iter().zip(&plan.single_matches) {
        if !Arc::ptr_eq(&record.original, original)
            || !Arc::ptr_eq(
                &record.entry,
                join_entries.get(&original.r#ref).ok_or_else(key_error)?,
            )
            || !_same(
                &record.proof_entries,
                proofs.get(&original.r#ref).ok_or_else(key_error)?,
            )
            || record.state != original.assessment.state
            || !matches!(
                record.state,
                ProjectSingleMatchState::Proved | ProjectSingleMatchState::LegalUnproved
            )
            || record.enforcement_required != original.downstream_enforcement_required
            || !_same_optional(&record.diagnostic, &original.diagnostic)
        {
            return Ok(vec![Issue::Obligations]);
        }
    }
    let (hidden, risks) = _hidden_and_risk_entries(&report.entries);
    if report.hidden_realizations.len() != plan.hidden_order_requirements.len() {
        return Ok(vec![Issue::Realizations]);
    }
    for (record, original) in report
        .hidden_realizations
        .iter()
        .zip(&plan.hidden_order_requirements)
    {
        if !Arc::ptr_eq(&record.original, original)
            || !Arc::ptr_eq(
                &record.entry,
                hidden.get(&original.r#ref).ok_or_else(key_error)?,
            )
            || record.posture != ProjectSQLRealizationPosture::Pending
        {
            return Ok(vec![Issue::Realizations]);
        }
    }
    if report.aggregate_evidence.len() != plan.aggregate_risks.len() {
        return Ok(vec![Issue::Risks]);
    }
    for (record, original) in report.aggregate_evidence.iter().zip(&plan.aggregate_risks) {
        // `RISK_KINDS` covers the closed risk union.
        if !Arc::ptr_eq(&record.original, original)
            || !Arc::ptr_eq(
                &record.entry,
                risks.get(&original.r#ref).ok_or_else(key_error)?,
            )
            || record.kind != risk_kind(&original.source)
        {
            return Ok(vec![Issue::Risks]);
        }
    }
    let expected = index_members(
        &plan,
        &report.entries,
        &report.links,
        &report.single_matches,
        &report.hidden_realizations,
        &report.aggregate_evidence,
        &contexts,
        &stages,
    )?;
    let indexes = &report.indexes;
    let entries =
        |a: &Vec<Arc<ProjectSQLDemandEntry>>, b: &Vec<Arc<ProjectSQLDemandEntry>>| _same(a, b);
    let links =
        |a: &Vec<Arc<ProjectSQLDemandLink>>, b: &Vec<Arc<ProjectSQLDemandLink>>| _same(a, b);
    if !_same_index(&indexes.by_ref, &expected.by_ref, Arc::ptr_eq)
        || !_same_index(&indexes.by_subject, &expected.by_subject, entries)
        || !_same_index(&indexes.by_definition, &expected.by_definition, entries)
        || !_same_index(&indexes.by_stage, &expected.by_stage, entries)
        || !_same_index(&indexes.by_input_use, &expected.by_input_use, entries)
        || !_same_index(&indexes.by_family, &expected.by_family, entries)
        || !_same_index(&indexes.originals, &expected.originals, |a, b| {
            address(&a.0) == address(&b.0) && _same(&a.1, &b.1)
        })
        || !_same_index(&indexes.outgoing, &expected.outgoing, links)
        || !_same_index(&indexes.incoming, &expected.incoming, links)
    {
        return Ok(vec![Issue::Indexes]);
    }
    let summary = &report.summary;
    let proved: Vec<_> = report
        .single_matches
        .iter()
        .filter(|value| value.state == ProjectSingleMatchState::Proved)
        .cloned()
        .collect();
    let enforced: Vec<_> = report
        .single_matches
        .iter()
        .filter(|value| value.enforcement_required)
        .cloned()
        .collect();
    if summary.demand_count != plan.demands.len() as i64
        || summary.families.len() != ProjectSQLDemandFamily::ALL.len()
        || !_same(&summary.original_proved, &proved)
        || !_same(&summary.enforcement_required, &enforced)
        || !_same(&summary.pending_realizations, &report.hidden_realizations)
        || !_same(&summary.aggregate_evidence, &report.aggregate_evidence)
        || summary.target != ProjectSQLReportTargetPosture::NotAssessed
    {
        return Ok(vec![Issue::Summary]);
    }
    for (group, family) in summary.families.iter().zip(ProjectSQLDemandFamily::ALL) {
        if group.family != *family || !_same(&group.entries, &expected.by_family[family]) {
            return Ok(vec![Issue::Summary]);
        }
    }
    Ok(vec![])
}

/// py: `_project/project_sql_plan_requirements.py:1040`
pub struct ProjectSQLRequirementVerification {
    pub report:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLRequirementReport>,
    pub source_verification:
        std::sync::Arc<crate::_project::project_sql_plan_verification::ProjectSQLPlanVerification>,
    pub issues: Vec<crate::_project::project_sql_plan_requirements::ProjectSQLRequirementIssue>,
}
impl PartialEq for ProjectSQLRequirementVerification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRequirementVerification {}
impl std::hash::Hash for ProjectSQLRequirementVerification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLRequirementVerification {
    /// py: line 1053
    pub fn verified(&self) -> bool {
        self.issues.is_empty()
    }
}

/// The issues that `check` finds; none, and no second check, where the `mark` of the checked
/// value says that it passed.
pub(crate) fn issues_once<I>(
    mark: Option<&Proven>,
    name: Check,
    check: impl FnOnce() -> Result<Vec<I>, Raised>,
) -> Result<Vec<I>, Raised> {
    let Some(mark) = mark else {
        return check();
    };
    let run = || match check() {
        Ok(issues) if issues.is_empty() => Ok(()),
        found => Err(found),
    };
    mark.once(name, run)
        .map_or_else(|found| found, |()| Ok(Vec::new()))
}

/// py: `_project/project_sql_plan_requirements.py:1057`
/// With `__post_init__` (py line 1045): a caught exception is STRUCTURE.
pub fn verify_project_sql_requirement_report(
    ast: &Ast,
    report: &Arc<ProjectSQLRequirementReport>,
    source_verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<ProjectSQLRequirementVerification>, Raised> {
    #[cfg(test)]
    calls::hit("verify_project_sql_requirement_report");
    let own = Arc::ptr_eq(&report.source_verification, source_verification);
    let issues = issues_once(
        own.then_some(&report.proven),
        "project_sql_plan_requirements._verify_report",
        || match _verify_report(ast, report, source_verification) {
            Err(raised) if caught(&raised) => Ok(vec![ProjectSQLRequirementIssue::Structure]),
            checked => checked,
        },
    )?;
    Ok(Arc::new(ProjectSQLRequirementVerification {
        report: report.clone(),
        source_verification: source_verification.clone(),
        issues,
    }))
}

/// py: `_project/project_sql_plan_requirements.py:1066`
pub struct ProjectSQLRequirementInspection {
    pub verification: std::sync::Arc<
        crate::_project::project_sql_plan_requirements::ProjectSQLRequirementVerification,
    >,
    pub report:
        std::sync::Arc<crate::_project::project_sql_plan_requirements::ProjectSQLRequirementReport>,
}
impl PartialEq for ProjectSQLRequirementInspection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRequirementInspection {}
impl std::hash::Hash for ProjectSQLRequirementInspection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLRequirementInspection {
    /// py: line 1079 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        verification: &Arc<ProjectSQLRequirementVerification>,
    ) -> Result<Self, Raised> {
        let valid = verification.verified()
            && match verify_project_sql_requirement_report(
                ast,
                &verification.report,
                &verification.source_verification,
            ) {
                Ok(current) => current.verified(),
                Err(raised) if caught(&raised) => false,
                Err(raised) => return Err(raised),
            };
        if !valid {
            return Err(Raised::value_error(
                "Requirement inspection requires an exact current VERIFIED report.",
            ));
        }
        Ok(Self {
            verification: verification.clone(),
            report: verification.report.clone(),
        })
    }
    /// py: line 1070
    pub fn portable(
        &self,
        ast: &Ast,
    ) -> Result<Arc<crate::_project::project_sql_plan_portable::ProjectSQLPlanPortable>, Raised>
    {
        crate::_project::project_sql_plan_portable::build_project_sql_plan_portable(
            ast,
            &self.verification.source_verification,
            Some(&self.verification),
            None,
            None,
        )
        .map_err(Raised::from)
    }
    /// py: line 1098
    pub fn entries(&self) -> &[Arc<ProjectSQLDemandEntry>] {
        &self.report.entries
    }
    /// py: line 1102
    pub fn summary(&self) -> &Arc<ProjectSQLRequirementSummary> {
        &self.report.summary
    }
    /// py: line 1106
    pub fn diagnostics(&self) -> &[Arc<pietto_diag::errors::Diagnostic>] {
        &self.report.diagnostics
    }
    /// py: line 1109
    pub fn entry(&self, r#ref: &Ref) -> Result<&Arc<ProjectSQLDemandEntry>, Raised> {
        self.report
            .indexes
            .by_ref
            .get(r#ref)
            .ok_or_else(|| Raised::value_error("Demand reference does not belong to this report."))
    }
    /// py: line 1117
    pub fn _query<'a, K: std::hash::Hash + Eq, V>(
        index: &'a IndexMap<K, V>,
        key: &K,
    ) -> Result<&'a V, Raised> {
        index
            .get(key)
            .ok_or_else(|| Raised::value_error("Reference has no owned role in this report query."))
    }
    /// py: line 1125
    #[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
    pub fn for_subject(&self, r#ref: &Ref) -> Result<&[Arc<ProjectSQLDemandEntry>], Raised> {
        Ok(Self::_query(&self.report.indexes.by_subject, r#ref)?)
    }
    /// py: line 1130
    #[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
    pub fn for_definition(&self, r#ref: &Ref) -> Result<&[Arc<ProjectSQLDemandEntry>], Raised> {
        Ok(Self::_query(&self.report.indexes.by_definition, r#ref)?)
    }
    /// py: line 1135
    #[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
    pub fn for_stage(&self, r#ref: &Ref) -> Result<&[Arc<ProjectSQLDemandEntry>], Raised> {
        Ok(Self::_query(&self.report.indexes.by_stage, r#ref)?)
    }
    /// py: line 1140
    #[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
    pub fn for_input_use(&self, r#ref: &Ref) -> Result<&[Arc<ProjectSQLDemandEntry>], Raised> {
        Ok(Self::_query(&self.report.indexes.by_input_use, r#ref)?)
    }
    /// py: line 1145 (the family class check is the Rust type)
    pub fn for_family(
        &self,
        family: ProjectSQLDemandFamily,
    ) -> Result<&[Arc<ProjectSQLDemandEntry>], Raised> {
        Ok(Self::_query(&self.report.indexes.by_family, &family)?)
    }
    /// py: line 1152
    pub fn for_requirement<T: ?Sized>(
        &self,
        original: &Arc<T>,
    ) -> Result<&[Arc<ProjectSQLDemandEntry>], Raised> {
        match self.report.indexes.originals.get(&address(original)) {
            Some((value, entries)) if address(value) == address(original) => Ok(entries),
            _ => Err(Raised::value_error(
                "Original requirement does not belong to this report.",
            )),
        }
    }
    /// py: line 1158
    pub fn related(&self, r#ref: &Ref) -> Result<&[Arc<ProjectSQLDemandLink>], Raised> {
        self.entry(r#ref)?;
        let links = self.report.indexes.outgoing.get(r#ref);
        Ok(links.ok_or_else(|| Raised::new("KeyError", ""))?)
    }
    /// py: line 1162
    pub fn referring(&self, r#ref: &Ref) -> Result<&[Arc<ProjectSQLDemandLink>], Raised> {
        self.entry(r#ref)?;
        let links = self.report.indexes.incoming.get(r#ref);
        Ok(links.ok_or_else(|| Raised::new("KeyError", ""))?)
    }
}

/// py: `_project/project_sql_plan_requirements.py:1167`
pub fn inspect_project_sql_requirement_report(
    ast: &Ast,
    verification: &Arc<ProjectSQLRequirementVerification>,
) -> Result<Arc<ProjectSQLRequirementInspection>, Raised> {
    Ok(Arc::new(ProjectSQLRequirementInspection::new(
        ast,
        verification,
    )?))
}

/// py: `_project/project_sql_plan_requirements.py:1174`
pub struct CompiledDemandScope {
    pub definition: Arc<CompiledSemanticReference>,
    pub stages: Vec<Arc<CompiledSemanticReference>>,
    pub input_uses: Vec<Arc<CompiledSemanticReference>>,
}
impl PartialEq for CompiledDemandScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledDemandScope {}
impl std::hash::Hash for CompiledDemandScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// One anchor of a compiled demand's evidence: the current fact, operator or record it names.
#[derive(Clone)]
pub enum CompiledDemandAnchor {
    Fact(Arc<pietto_project_core::_project::project_completed_semantics::CompiledScalarFact>),
    Operator(Arc<pietto_qbir::_project::project_query_block_ir::CompiledIROperator>),
    Record(Arc<pietto_project_base::_project::project_compiled_schema::Record>),
}

/// `CompiledDemandOrigin.evidence`: current, freshly derived evidence (never a supplied value).
#[derive(Clone)]
pub enum CompiledDemandEvidence {
    /// A single-match obligation's assessment.
    Assessment(
        Arc<pietto_project_core::_project::project_single_match::CompiledSingleMatchAssessment>,
    ),
    /// A single-match proof image's source proof.
    Proof(Arc<pietto_project_core::_project::project_single_match::CompiledSingleMatchProof>),
    /// An aggregate risk's source.
    AggregateRisk(pietto_project_core::_project::project_joined_aggregation::CompiledAggregateRisk),
    /// The tuple of anchors of any other demand.
    Anchors(Vec<CompiledDemandAnchor>),
}

impl CompiledDemandEvidence {
    /// `actual is self or type(self) is tuple and _same(actual, self)`.
    fn same(&self, actual: &Self) -> bool {
        match (actual, self) {
            (Self::Assessment(a), Self::Assessment(b)) => Arc::ptr_eq(a, b),
            (Self::Proof(a), Self::Proof(b)) => Arc::ptr_eq(a, b),
            (Self::AggregateRisk(a), Self::AggregateRisk(b)) => a == b,
            (Self::Anchors(a), Self::Anchors(b)) => {
                a.len() == b.len()
                    && a.iter().zip(b).all(|pair| match pair {
                        (CompiledDemandAnchor::Fact(a), CompiledDemandAnchor::Fact(b)) => {
                            Arc::ptr_eq(a, b)
                        }
                        (CompiledDemandAnchor::Operator(a), CompiledDemandAnchor::Operator(b)) => {
                            Arc::ptr_eq(a, b)
                        }
                        (CompiledDemandAnchor::Record(a), CompiledDemandAnchor::Record(b)) => {
                            Arc::ptr_eq(a, b)
                        }
                        _ => false,
                    })
            }
            _ => false,
        }
    }
}

/// py: `_project/project_sql_plan_requirements.py:1181`
pub struct CompiledDemandOrigin {
    pub owner:
        Arc<pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence>,
    pub subject: Arc<CompiledSemanticReference>,
    pub antecedents: Vec<Arc<CompiledSemanticReference>>,
    pub evidence: CompiledDemandEvidence,
    pub r#ref: Arc<CompiledSemanticReference>,
    pub role: crate::_project::project_sql_plan::ProjectSQLOriginRole,
    pub provenance: crate::_project::project_sql_plan::ProjectSQLOriginProvenance,
    pub location: pietto_project_base::_project::project_compiled_schema::Value,
}
impl PartialEq for CompiledDemandOrigin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledDemandOrigin {}
impl std::hash::Hash for CompiledDemandOrigin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:1193`
pub struct CompiledDemandEntry {
    pub position: i64,
    pub r#ref: Arc<CompiledSemanticReference>,
    pub family: crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily,
    pub subkind: ProjectSQLDemandSubkind,
    pub subject: Arc<CompiledSemanticReference>,
    pub scope: Arc<CompiledDemandScope>,
    pub origin: Arc<CompiledDemandOrigin>,
    pub role: String,
}
impl PartialEq for CompiledDemandEntry {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledDemandEntry {}
impl std::hash::Hash for CompiledDemandEntry {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_requirements.py:1205`
pub struct CompiledDemandLink {
    pub position: i64,
    pub kind: crate::_project::project_sql_plan_requirements::ProjectSQLDemandLinkKind,
    pub source: Arc<CompiledDemandEntry>,
    pub target: Arc<CompiledDemandEntry>,
}
impl PartialEq for CompiledDemandLink {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledDemandLink {}
impl std::hash::Hash for CompiledDemandLink {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// One `compiled_requirement_facts` row (Python's 10-tuple).
pub struct CompiledRequirementFact {
    pub family: ProjectSQLDemandFamily,
    pub subkind: ProjectSQLDemandSubkind,
    pub subject: Arc<CompiledSemanticReference>,
    pub owner:
        Arc<pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence>,
    pub definition: Arc<CompiledSemanticReference>,
    pub stages: Vec<Arc<CompiledSemanticReference>>,
    pub uses: Vec<Arc<CompiledSemanticReference>>,
    pub antecedents: Vec<Arc<CompiledSemanticReference>>,
    pub evidence: CompiledDemandEvidence,
    pub role: String,
}

/// An index of compiled entries by one facet.
pub type CompiledEntryIndex<K> = IndexMap<K, Vec<Arc<CompiledDemandEntry>>>;

/// py: `_project/project_sql_plan_requirements.py:1213`
pub struct CompiledRequirementReport {
    pub verification:
        Arc<crate::_project::project_sql_plan_verification::CompiledSQLPlanVerification>,
    pub plan: Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
    pub entries: Vec<Arc<CompiledDemandEntry>>,
    pub links: Vec<Arc<CompiledDemandLink>>,
    pub by_family: CompiledEntryIndex<ProjectSQLDemandFamily>,
    pub by_subject: CompiledEntryIndex<Arc<CompiledSemanticReference>>,
    pub by_definition: CompiledEntryIndex<Arc<CompiledSemanticReference>>,
    pub by_stage: CompiledEntryIndex<Arc<CompiledSemanticReference>>,
    pub by_input_use: CompiledEntryIndex<Arc<CompiledSemanticReference>>,
    pub proved: Vec<Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatch>>,
    pub enforcement_required: Vec<Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatch>>,
}
impl PartialEq for CompiledRequirementReport {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledRequirementReport {}
impl std::hash::Hash for CompiledRequirementReport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

type CompiledResult<T> =
    Result<T, pietto_project_base::_project::project_compiled_schema::SchemaError>;

/// `raise ValueError("COMPILED_REQUIREMENT_…")`: compiled callers record the class.
fn compiled_value_error<T>() -> CompiledResult<T> {
    Err(pietto_project_base::_project::project_compiled_schema::SchemaError::Python("ValueError"))
}

/// py: `_project/project_sql_plan_requirements.py:1227`
///
/// # Errors
/// `ValueError` when the verification is not the current check of its plan; the plan check's own.
pub fn _require_compiled_plan<'a>(
    port: &dyn pietto_project_core::ports::CompletionPort,
    verification: &'a crate::_project::project_sql_plan_verification::CompiledSQLPlanVerification,
) -> CompiledResult<&'a Arc<crate::_project::project_sql_plan::CompiledSQLPlan>> {
    let checked = crate::_project::project_sql_plan_verification::verify_compiled_sql_plan(
        port,
        &verification.plan,
    )?;
    if !Arc::ptr_eq(&checked.completed, &verification.completed)
        || !Arc::ptr_eq(&checked.selected_owner, &verification.selected_owner)
    {
        return compiled_value_error();
    }
    Ok(&verification.plan)
}

/// py: `_project/project_sql_plan_requirements.py:1248`
#[derive(Debug)]
pub struct CompiledSemanticReference {
    pub scope: crate::py::Object,
    pub kind: String,
    pub position: i64,
}
impl PartialEq for CompiledSemanticReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSemanticReference {}
impl std::hash::Hash for CompiledSemanticReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `plan.semantic_references`: one reference per resolved `(kind, position)` pair, first-seen order.
pub type CompiledSemanticReferences = IndexMap<(String, i64), Arc<CompiledSemanticReference>>;

/// A checked record's `(kind, position)` reference pair.
fn semantic_pair(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<(String, i64), pietto_project_base::_project::project_compiled_schema::SchemaError> {
    use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
    // shortcut: a well-sized non-(str, int) pair (Python builds it) is a TypeError here; only
    // records `verify_compiled_requirement_inputs` rejects carry one.
    match value.tuple() {
        Some([Value::Str(kind), Value::Int(position)]) => Ok((kind.clone(), *position)),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// A record field's reference pairs (`for pair in record.get(name)`).
fn semantic_pairs(
    record: &pietto_project_base::_project::project_compiled_schema::Record,
    name: &str,
) -> Result<Vec<(String, i64)>, pietto_project_base::_project::project_compiled_schema::SchemaError>
{
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    record
        .get(name)?
        .tuple()
        .ok_or(SchemaError::Python("TypeError"))?
        .iter()
        .map(semantic_pair)
        .collect()
}

/// The `(kind, position)` pairs a requirement origin or demand record names, in Python's order;
/// `None` for any other record.
fn record_semantic_pairs(
    record: &pietto_project_base::_project::project_compiled_schema::Record,
) -> Result<
    Option<Vec<(String, i64)>>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    let position = record.address.position;
    Ok(Some(match record.address.kind.as_str() {
        "requirement_origin" => {
            let mut pairs = vec![
                ("origin".to_owned(), position),
                semantic_pair(record.get("subject")?)?,
            ];
            pairs.extend(semantic_pairs(record, "antecedents")?);
            pairs
        }
        "requirement" => {
            let mut pairs = vec![
                ("demand".to_owned(), position),
                semantic_pair(record.get("subject")?)?,
                semantic_pair(record.get("definition")?)?,
            ];
            pairs.extend(semantic_pairs(record, "stages")?);
            pairs.extend(semantic_pairs(record, "uses")?);
            pairs
        }
        _ => return Ok(None),
    }))
}

/// py: `_project/project_sql_plan_requirements.py:1254`
/// Resolved reference identities, not source names or source constructors.
///
/// # Errors
/// `SchemaError::Python` where Python's record reads raise.
pub fn compiled_semantic_references(
    scope: &crate::py::Object,
    records: &crate::_project::project_sql_plan::CompiledRecords,
) -> Result<
    CompiledSemanticReferences,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    let mut found = CompiledSemanticReferences::new();
    for record in records.values() {
        for (kind, position) in record_semantic_pairs(record)?.unwrap_or_default() {
            found.entry((kind.clone(), position)).or_insert_with(|| {
                Arc::new(CompiledSemanticReference {
                    scope: *scope,
                    kind,
                    position,
                })
            });
        }
    }
    Ok(found)
}

/// `semantic[pair]` of a record's reference pair.
fn semantic_reference<'a>(
    semantic: &'a CompiledSemanticReferences,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<&'a Arc<CompiledSemanticReference>> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    semantic
        .get(&semantic_pair(value)?)
        .ok_or(SchemaError::Python("KeyError"))
}

/// `tuple(semantic[p] for p in record.get(name))`.
fn semantic_references_of(
    semantic: &CompiledSemanticReferences,
    record: &pietto_project_base::_project::project_compiled_schema::Record,
    name: &str,
) -> CompiledResult<Vec<Arc<CompiledSemanticReference>>> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    semantic_pairs(record, name)?
        .iter()
        .map(|pair| {
            semantic
                .get(pair)
                .cloned()
                .ok_or(SchemaError::Python("KeyError"))
        })
        .collect()
}

/// `records[value]` of the compiled root.
fn compiled_at<'a>(
    records: &'a crate::_project::project_sql_plan::CompiledRecords,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<&'a Arc<pietto_project_base::_project::project_compiled_schema::Record>> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value
        .address()
        .and_then(|address| records.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `sequence[index]` with Python's negative indexing.
fn compiled_nth<T>(items: &[T], index: i64) -> CompiledResult<&T> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    let at = if index < 0 {
        index + items.len() as i64
    } else {
        index
    };
    usize::try_from(at)
        .ok()
        .and_then(|at| items.get(at))
        .ok_or(SchemaError::Python("IndexError"))
}

/// `Enum(value)` over a value table: ValueError for a value it does not hold.
fn compiled_enum<T: Copy>(
    all: &[T],
    value: &pietto_project_base::_project::project_compiled_schema::Value,
    text: impl Fn(T) -> &'static str,
) -> CompiledResult<T> {
    use pietto_project_base::_project::project_compiled_schema::Value;
    match value {
        Value::Str(s) => all.iter().copied().find(|v| text(*v) == s.as_str()),
        _ => None,
    }
    .map_or_else(compiled_value_error, Ok)
}

/// py: `_project/project_sql_plan_requirements.py:1277`
/// Read the resolved demand inputs and attach current, freshly derived facts.
///
/// # Errors
/// Where Python's record reads raise (`KeyError`, `IndexError`, `ValueError`, `StopIteration`).
pub fn compiled_requirement_facts(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
) -> CompiledResult<Vec<CompiledRequirementFact>> {
    use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
    use std::collections::HashMap;
    let completed = &plan.ir.completed;
    let (records, semantic) = (&completed.root.records, &plan.semantic_references);
    let mut owners = HashMap::new();
    for declaration in &completed.declarations {
        owners.insert(&*declaration.address, declaration);
    }
    let mut facts = HashMap::new();
    for fact in &completed.facts {
        facts.insert(&*fact.address, fact);
    }
    let mut operators = HashMap::new();
    for operator in &plan.ir.operators {
        operators.insert(&operator.record.address, operator);
    }
    let mut result = Vec::new();
    for record in records.values() {
        if record.address.kind != "requirement" {
            continue;
        }
        let family = compiled_enum(ProjectSQLDemandFamily::ALL, record.get("family")?, |f| {
            f.value()
        })?;
        let declared = record.get("subkind")?;
        let subkind = SUBKINDS[&family]
            .iter()
            .find(|v| match v.value() {
                None => declared.is_none(),
                Some(text) => matches!(declared, Value::Str(s) if s == text),
            })
            .cloned()
            .ok_or(SchemaError::Python("StopIteration"))?;
        let origin = compiled_at(records, record.get("origin")?)?;
        let pair = record.get("subject")?;
        let (role, position) = semantic_pair(pair)?;
        let evidence = match role.as_str() {
            "single_match" => CompiledDemandEvidence::Assessment(
                compiled_nth(&plan.single_matches, position)?
                    .assessment
                    .clone(),
            ),
            "single_match_proof" => CompiledDemandEvidence::Proof(
                compiled_nth(&plan.single_match_proofs, position)?
                    .source
                    .clone(),
            ),
            "aggregate_risk" => CompiledDemandEvidence::AggregateRisk(
                compiled_nth(&plan.aggregate_risks, position)?
                    .source
                    .clone(),
            ),
            // The immutable input contains only references. No range, proof state or old value
            // is accepted as current derived evidence.
            _ => {
                let mut anchors = Vec::new();
                for value in record
                    .get("anchors")?
                    .tuple()
                    .ok_or(SchemaError::Python("TypeError"))?
                {
                    let anchor = compiled_at(records, value)?;
                    let address = value
                        .address()
                        .ok_or(SchemaError::Python("AttributeError"))?;
                    anchors.push(if address.kind == "slot" {
                        let literal = anchor.get("literal")?;
                        CompiledDemandAnchor::Fact(
                            literal
                                .address()
                                .and_then(|a| facts.get(a))
                                .map(|f| (*f).clone())
                                .ok_or(SchemaError::Python("KeyError"))?,
                        )
                    } else if let Some(fact) = facts.get(address) {
                        CompiledDemandAnchor::Fact((*fact).clone())
                    } else if let Some(operator) = operators.get(address) {
                        CompiledDemandAnchor::Operator((*operator).clone())
                    } else {
                        CompiledDemandAnchor::Record(anchor.clone())
                    });
                }
                CompiledDemandEvidence::Anchors(anchors)
            }
        };
        let owner = origin
            .get("owner")?
            .address()
            .and_then(|a| owners.get(a))
            .map(|o| (*o).clone())
            .ok_or(SchemaError::Python("KeyError"))?;
        result.push(CompiledRequirementFact {
            family,
            subkind,
            subject: semantic_reference(semantic, pair)?.clone(),
            owner,
            definition: semantic_reference(semantic, record.get("definition")?)?.clone(),
            stages: semantic_references_of(semantic, record, "stages")?,
            uses: semantic_references_of(semantic, record, "uses")?,
            antecedents: semantic_references_of(semantic, origin, "antecedents")?,
            evidence,
            role,
        });
    }
    Ok(result)
}

/// py: `_project/project_sql_plan_requirements.py:1335`
///
/// # Errors
/// As `_require_compiled_plan` and `compiled_requirement_facts`.
pub fn build_compiled_requirement_report(
    port: &dyn pietto_project_core::ports::CompletionPort,
    verification: &Arc<crate::_project::project_sql_plan_verification::CompiledSQLPlanVerification>,
) -> CompiledResult<Arc<CompiledRequirementReport>> {
    use crate::_project::project_sql_plan::{ProjectSQLOriginProvenance, ProjectSQLOriginRole};
    use pietto_project_base::_project::project_compiled_schema::{Address, SchemaError, Value};
    use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;
    let plan = _require_compiled_plan(port, verification)?;
    let (records, references) = (&plan.ir.completed.root.records, &plan.semantic_references);
    let mut entries = Vec::new();
    for (i, fact) in compiled_requirement_facts(plan)?.into_iter().enumerate() {
        let position = i as i64;
        let record = compiled_at(
            records,
            &Value::Address(Address::new("requirement", position)),
        )?;
        let described = compiled_at(records, record.get("origin")?)?;
        let lookup = |pair: (&str, i64)| {
            references
                .get(&(pair.0.to_owned(), pair.1))
                .cloned()
                .ok_or(SchemaError::Python("KeyError"))
        };
        let origin = CompiledDemandOrigin {
            owner: fact.owner,
            subject: semantic_reference(references, described.get("subject")?)?.clone(),
            antecedents: fact.antecedents,
            evidence: fact.evidence,
            r#ref: lookup(("origin", described.address.position))?,
            role: compiled_enum(ProjectSQLOriginRole::ALL, described.get("role")?, |v| {
                v.value()
            })?,
            provenance: compiled_enum(
                ProjectSQLOriginProvenance::ALL,
                described.get("provenance")?,
                |v| v.value(),
            )?,
            location: described.get("location")?.clone(),
        };
        entries.push(Arc::new(CompiledDemandEntry {
            position,
            r#ref: lookup(("demand", position))?,
            family: fact.family,
            subkind: fact.subkind,
            subject: fact.subject,
            scope: Arc::new(CompiledDemandScope {
                definition: fact.definition,
                stages: fact.stages,
                input_uses: fact.uses,
            }),
            origin: Arc::new(origin),
            role: fact.role,
        }));
    }
    let links = _compiled_requirement_links(plan, &entries)?;
    let raised = |e: Raised| SchemaError::Python(e.class);
    let distinct =
        |keys: &mut dyn Iterator<Item = Arc<CompiledSemanticReference>>| -> indexmap::IndexSet<_> {
            keys.collect()
        };
    let by_subject = distinct(&mut entries.iter().map(|e| e.subject.clone()));
    let by_definition = distinct(&mut entries.iter().map(|e| e.scope.definition.clone()));
    let by_stage = distinct(&mut entries.iter().flat_map(|e| e.scope.stages.iter().cloned()));
    let by_input_use = distinct(
        &mut entries
            .iter()
            .flat_map(|e| e.scope.input_uses.iter().cloned()),
    );
    Ok(Arc::new(CompiledRequirementReport {
        verification: verification.clone(),
        plan: plan.clone(),
        by_family: _group(ProjectSQLDemandFamily::ALL.iter().copied(), &entries, |e| {
            from_ref(&e.family)
        })
        .map_err(raised)?,
        by_subject: _group(by_subject, &entries, |e| from_ref(&e.subject)).map_err(raised)?,
        by_definition: _group(by_definition, &entries, |e| from_ref(&e.scope.definition))
            .map_err(raised)?,
        by_stage: _group(by_stage, &entries, |e| &e.scope.stages).map_err(raised)?,
        by_input_use: _group(by_input_use, &entries, |e| &e.scope.input_uses).map_err(raised)?,
        proved: plan
            .single_matches
            .iter()
            .filter(|o| o.assessment.state == ProjectSingleMatchState::Proved)
            .cloned()
            .collect(),
        enforcement_required: plan
            .single_matches
            .iter()
            .filter(|o| o.downstream_enforcement_required)
            .cloned()
            .collect(),
        entries,
        links,
    }))
}

/// py: `_project/project_sql_plan_requirements.py:1412`
///
/// # Errors
/// `ValueError` for an unknown link kind; `IndexError`/`AttributeError` for a bad endpoint.
pub fn _compiled_requirement_links(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
    entries: &[Arc<CompiledDemandEntry>],
) -> CompiledResult<Vec<Arc<CompiledDemandLink>>> {
    let mut links = Vec::new();
    for record in plan.ir.completed.root.records.values() {
        if record.address.kind != "requirement_link" {
            continue;
        }
        let (kind, source, target) = link_parts(record, entries)?;
        links.push(Arc::new(CompiledDemandLink {
            position: links.len() as i64,
            kind,
            source: source.clone(),
            target: target.clone(),
        }));
    }
    Ok(links)
}

/// A link record's kind and its source and target entries.
fn link_parts<'a>(
    record: &pietto_project_base::_project::project_compiled_schema::Record,
    entries: &'a [Arc<CompiledDemandEntry>],
) -> CompiledResult<(
    ProjectSQLDemandLinkKind,
    &'a Arc<CompiledDemandEntry>,
    &'a Arc<CompiledDemandEntry>,
)> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    let kind = compiled_enum(ProjectSQLDemandLinkKind::ALL, record.get("kind")?, |v| {
        v.value()
    })?;
    let end = |name: &str| -> CompiledResult<&'a Arc<CompiledDemandEntry>> {
        let address = record
            .get(name)?
            .address()
            .ok_or(SchemaError::Python("AttributeError"))?;
        compiled_nth(entries, address.position)
    };
    Ok((kind, end("source")?, end("target")?))
}

/// `type(index) is MappingProxyType and _same(tuple(index), keys)`, then each key's bucket of
/// the entries whose member keys name it (each entry once per distinct key, in entry order).
fn compiled_index_matches<K: std::hash::Hash + Eq + Clone>(
    index: &CompiledEntryIndex<K>,
    keys: &[K],
    entries: &[Arc<CompiledDemandEntry>],
    member_keys: impl Fn(&CompiledDemandEntry) -> Vec<K>,
) -> bool {
    if index.len() != keys.len() || !index.keys().zip(keys).all(|(a, b)| a == b) {
        return false;
    }
    let mut buckets: std::collections::HashMap<K, Vec<Arc<CompiledDemandEntry>>> =
        std::collections::HashMap::new();
    for entry in entries {
        let distinct: indexmap::IndexSet<K> = member_keys(entry).into_iter().collect();
        for key in distinct {
            buckets.entry(key).or_default().push(entry.clone());
        }
    }
    keys.iter()
        .all(|key| _same(&index[key], buckets.get(key).map_or(&[][..], Vec::as_slice)))
}

/// A refusal of `_verify_compiled_requirement_report`: a record read's or the plan check's own
/// error, or its `ValueError("COMPILED_REQUIREMENT_…")` (the message kept for direct callers;
/// `verify_compiled_requirement_report` records the class only, as every compiled caller does).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequirementRefusal {
    Schema(pietto_project_base::_project::project_compiled_schema::SchemaError),
    Value(&'static str),
}

impl From<pietto_project_base::_project::project_compiled_schema::SchemaError>
    for RequirementRefusal
{
    fn from(error: pietto_project_base::_project::project_compiled_schema::SchemaError) -> Self {
        Self::Schema(error)
    }
}

impl From<RequirementRefusal>
    for pietto_project_base::_project::project_compiled_schema::SchemaError
{
    fn from(refusal: RequirementRefusal) -> Self {
        match refusal {
            RequirementRefusal::Schema(error) => error,
            RequirementRefusal::Value(_) => Self::Python("ValueError"),
        }
    }
}

/// py: `_project/project_sql_plan_requirements.py:1428`
///
/// # Errors
/// `RequirementRefusal::Value("COMPILED_REQUIREMENT_…")` for a report that is not the plan's
/// current one; the plan check's and the record reads' own.
pub fn _verify_compiled_requirement_report(
    port: &dyn pietto_project_core::ports::CompletionPort,
    report: &Arc<CompiledRequirementReport>,
    verification: &Arc<crate::_project::project_sql_plan_verification::CompiledSQLPlanVerification>,
) -> Result<(), RequirementRefusal> {
    use crate::_project::project_sql_plan::{ProjectSQLOriginProvenance, ProjectSQLOriginRole};
    use pietto_project_base::_project::project_compiled_schema::{Address, SchemaError, Value};
    use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;
    let plan = _require_compiled_plan(port, verification)?;
    if !Arc::ptr_eq(&report.verification, verification) || !Arc::ptr_eq(&report.plan, plan) {
        return Err(RequirementRefusal::Value("COMPILED_REQUIREMENT_ROOT"));
    }
    let expected = compiled_requirement_facts(plan)?;
    if report.entries.len() != expected.len() {
        return Err(RequirementRefusal::Value("COMPILED_REQUIREMENT_INVENTORY"));
    }
    let records = &plan.ir.completed.root.records;
    let semantic = &plan.semantic_references;
    let lookup = |kind: &str, position: i64| {
        semantic
            .get(&(kind.to_owned(), position))
            .ok_or(SchemaError::Python("KeyError"))
    };
    for (position, (entry, inputs)) in report.entries.iter().zip(&expected).enumerate() {
        let position = position as i64;
        let requirement = compiled_at(
            records,
            &Value::Address(Address::new("requirement", position)),
        )?;
        let described = compiled_at(records, requirement.get("origin")?)?;
        // Python's `or` chain: each lookup runs only once the checks before it held.
        let ok = entry.position == position
            && Arc::ptr_eq(&entry.r#ref, lookup("demand", position)?)
            && entry.family == inputs.family
            && entry.subkind == inputs.subkind
            && SUBKINDS[&inputs.family].contains(&inputs.subkind)
            && Arc::ptr_eq(&entry.subject, &inputs.subject)
            && entry.role == inputs.role
            && Arc::ptr_eq(&entry.scope.definition, &inputs.definition)
            && _same(&entry.scope.stages, &inputs.stages)
            && _same(&entry.scope.input_uses, &inputs.uses)
            && Arc::ptr_eq(&entry.origin.owner, &inputs.owner)
            && Arc::ptr_eq(
                &entry.origin.subject,
                semantic_reference(semantic, described.get("subject")?)?,
            )
            && Arc::ptr_eq(
                &entry.origin.r#ref,
                lookup("origin", described.address.position)?,
            )
            && entry.origin.role
                == compiled_enum(ProjectSQLOriginRole::ALL, described.get("role")?, |v| {
                    v.value()
                })?
            && entry.origin.provenance
                == compiled_enum(
                    ProjectSQLOriginProvenance::ALL,
                    described.get("provenance")?,
                    |v| v.value(),
                )?
            && entry.origin.location == *described.get("location")?
            && _same(&entry.origin.antecedents, &inputs.antecedents)
            && inputs.evidence.same(&entry.origin.evidence);
        if !ok {
            return Err(RequirementRefusal::Value("COMPILED_REQUIREMENT_ENTRY"));
        }
    }
    let mut expected_links = Vec::new();
    for record in records.values() {
        if record.address.kind == "requirement_link" {
            expected_links.push(link_parts(record, &report.entries)?);
        }
    }
    if report.links.len() != expected_links.len() {
        return Err(RequirementRefusal::Value("COMPILED_REQUIREMENT_LINKS"));
    }
    for (i, (link, (kind, source, target))) in report.links.iter().zip(&expected_links).enumerate()
    {
        if link.position != i as i64
            || link.kind != *kind
            || !Arc::ptr_eq(&link.source, source)
            || !Arc::ptr_eq(&link.target, target)
        {
            return Err(RequirementRefusal::Value("COMPILED_REQUIREMENT_LINKS"));
        }
    }
    let entries = &report.entries;
    let distinct = |keys: &mut dyn Iterator<Item = Arc<CompiledSemanticReference>>| -> Vec<_> {
        keys.collect::<indexmap::IndexSet<_>>()
            .into_iter()
            .collect()
    };
    let indices_hold = compiled_index_matches(
        &report.by_family,
        ProjectSQLDemandFamily::ALL,
        entries,
        |e| vec![e.family],
    ) && compiled_index_matches(
        &report.by_subject,
        &distinct(&mut entries.iter().map(|e| e.subject.clone())),
        entries,
        |e| vec![e.subject.clone()],
    ) && compiled_index_matches(
        &report.by_definition,
        &distinct(&mut entries.iter().map(|e| e.scope.definition.clone())),
        entries,
        |e| vec![e.scope.definition.clone()],
    ) && compiled_index_matches(
        &report.by_stage,
        &distinct(&mut entries.iter().flat_map(|e| e.scope.stages.iter().cloned())),
        entries,
        |e| e.scope.stages.clone(),
    ) && compiled_index_matches(
        &report.by_input_use,
        &distinct(
            &mut entries
                .iter()
                .flat_map(|e| e.scope.input_uses.iter().cloned()),
        ),
        entries,
        |e| e.scope.input_uses.clone(),
    );
    if !indices_hold {
        return Err(RequirementRefusal::Value("COMPILED_REQUIREMENT_INDEX"));
    }
    let proved: Vec<_> = plan
        .single_matches
        .iter()
        .filter(|o| o.assessment.state == ProjectSingleMatchState::Proved)
        .cloned()
        .collect();
    let required: Vec<_> = plan
        .single_matches
        .iter()
        .filter(|o| o.downstream_enforcement_required)
        .cloned()
        .collect();
    if !_same(&report.proved, &proved) || !_same(&report.enforcement_required, &required) {
        return Err(RequirementRefusal::Value("COMPILED_REQUIREMENT_SUMMARY"));
    }
    Ok(())
}

/// py: `_project/project_sql_plan_requirements.py:1567`
/// The complete requirement-report check; repeated checks of these exact objects inside one
/// top-level call rely on the completed one.
///
/// # Errors
/// As [`_verify_compiled_requirement_report`].
pub fn verify_compiled_requirement_report(
    port: &dyn pietto_project_core::ports::CompletionPort,
    report: &Arc<CompiledRequirementReport>,
    verification: &Arc<crate::_project::project_sql_plan_verification::CompiledSQLPlanVerification>,
) -> CompiledResult<Arc<CompiledRequirementReport>> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    use pietto_project_base::_project::project_verification_scope::{Subject, once};
    let subjects: [Subject; 2] = [report.clone(), verification.clone()];
    once(
        "project_sql_plan_requirements._verify_compiled_requirement_report",
        &subjects,
        || {
            _verify_compiled_requirement_report(port, report, verification)
                .map_err(SchemaError::from)
        },
    )?;
    Ok(report.clone())
}

/// py: `_project/project_sql_plan_requirements.py:1573`
/// Attribute compiled inputs using the original emission owners' rule tables.
///
/// # Errors
/// `ValueError` (`COMPILED_REQUIREMENT_EXPRESSION_ANCHOR`) when an expression demand's anchors
/// name more than one rule; where Python's record reads raise.
pub fn compiled_requirement_rule<E: crate::ports::EmissionPort + ?Sized>(
    emission: &E,
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
    entry: &CompiledDemandEntry,
    generated_scopes: bool,
) -> CompiledResult<&'static str> {
    use ProjectSQLDemandFamily as F;
    use pietto_project_base::_project::project_compiled_schema::{Address, SchemaError, Value};
    let rule = |table: &'static [(&'static str, &'static str)], default: &'static str| {
        table
            .iter()
            .find(|(role, _)| *role == entry.role)
            .map_or(default, |(_, rule)| *rule)
    };
    Ok(match entry.family {
        F::Collection => "R27",
        F::Filter => "R06",
        F::Aggregate => rule(emission.aggregation_demand_rules(), "R12"),
        F::Window => rule(emission.window_demand_rules(), "R14"),
        F::Result => rule(emission.result_demand_rules(), "R02"),
        F::Set => "R22",
        F::Literal => "R04",
        F::Expression => {
            let records = &plan.ir.completed.root.records;
            let described = compiled_at(
                records,
                &Value::Address(Address::new("requirement", entry.position)),
            )?;
            let mut rules = Vec::new();
            for value in described
                .get("anchors")?
                .tuple()
                .ok_or(SchemaError::Python("TypeError"))?
            {
                let address = value
                    .address()
                    .ok_or(SchemaError::Python("AttributeError"))?;
                if !matches!(
                    address.kind.as_str(),
                    "literal" | "null_literal" | "parameter_read" | "read" | "operation"
                ) {
                    continue;
                }
                let record = compiled_at(records, value)?;
                if record.address.kind == "operation" {
                    let operator = record.get("operator")?;
                    let [Value::Str(role), token] =
                        operator.tuple().ok_or(SchemaError::Python("TypeError"))?
                    else {
                        return Err(SchemaError::Python("ValueError"));
                    };
                    if role == "binary" {
                        let logical = matches!(token, Value::Str(t) if emission.row_logical().contains(&t.as_str()));
                        rules.push(if logical { "R06" } else { "R05" });
                        continue;
                    }
                    if emission.row_r05_operation_roles().contains(&role.as_str()) {
                        rules.push("R05");
                        continue;
                    }
                    if matches!(role.as_str(), "exists" | "scalar" | "relation_membership") {
                        // A block read (also `any`) wraps one complete producer.
                        let found = emission
                            .row_requirement_rules()
                            .iter()
                            .find(|(name, _)| name == role)
                            .ok_or(SchemaError::Python("KeyError"))?;
                        rules.push(found.1);
                        continue;
                    }
                }
                rules.push(if record.address.kind == "read" {
                    "R01"
                } else {
                    "R04"
                });
            }
            let distinct: std::collections::HashSet<&str> = rules.iter().copied().collect();
            if distinct.len() != 1 {
                return compiled_value_error(); // COMPILED_REQUIREMENT_EXPRESSION_ANCHOR
            }
            rules[0]
        }
        F::Scope => {
            if generated_scopes {
                "R03"
            } else {
                "R01"
            }
        }
        F::Source => "R01",
        _ => "R02",
    })
}

/// py: `_project/project_sql_plan_requirements.py:1630`
/// Validate the closed resolved graph before any derived report exists.
///
/// # Errors
/// `CompiledError("COMPILED_REQUIREMENT_…")` for a failed check; a plain `ValueError`, `KeyError`,
/// `TypeError` or `IndexError` (by class, as the compiled verifier records them) where Python
/// raises one.
pub fn verify_compiled_requirement_inputs(
    records: &pietto_project_base::_project::project_compiled_schema::Records,
) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
    use crate::_project::project_sql_plan::{
        ProjectSQLOriginProvenance, ProjectSQLOriginRole, ProjectSQLPlanRefKind,
    };
    use crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemandKind as Collected;
    use ProjectSQLDemandFamily as F;
    use pietto_project_base::_project::project_compiled_schema::{
        MAX_RECORDS, SchemaError, Value, at,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    use std::borrow::Cow;
    use std::collections::HashSet;

    let kinds: HashSet<&str> = ProjectSQLPlanRefKind::ALL
        .iter()
        .map(|k| k.value())
        .chain(["scope"])
        .collect();
    let is_text = |value: &Value, options: &[&str]| matches!(value, Value::Str(s) if options.contains(&s.as_str()));
    let roles: Vec<&str> = ProjectSQLOriginRole::ALL
        .iter()
        .map(|v| v.value())
        .collect();
    let provenances: Vec<&str> = ProjectSQLOriginProvenance::ALL
        .iter()
        .map(|v| v.value())
        .collect();
    let origins: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "requirement_origin")
        .collect();
    let demands: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "requirement")
        .collect();
    need(
        !origins.is_empty() && !demands.is_empty(),
        "REQUIREMENT_INPUT_INVENTORY",
    )?;

    let reference = |value: &Value| -> Result<(), SchemaError> {
        let Some([Value::Str(kind), Value::Int(position)]) = value.tuple() else {
            return Ok(need(false, "REQUIREMENT_REFERENCE")?);
        };
        need(
            kinds.contains(kind.as_str())
                && usize::try_from(*position).is_ok_and(|p| p < MAX_RECORDS),
            "REQUIREMENT_REFERENCE",
        )?;
        let position = *position as usize;
        match kind.as_str() {
            "scope" => need(position == 0, "REQUIREMENT_SCOPE")?,
            "origin" => need(position < origins.len(), "REQUIREMENT_ORIGIN_REFERENCE")?,
            "demand" => need(position < demands.len(), "REQUIREMENT_DEMAND_REFERENCE")?,
            _ => {}
        }
        Ok(())
    };
    // `for item in value`: a tuple's items or a text's characters; anything else is no iterable.
    fn items(value: &Value) -> Result<Cow<'_, [Value]>, SchemaError> {
        match value {
            Value::Tuple(items) => Ok(Cow::Borrowed(items)),
            Value::Str(text) => Ok(text.chars().map(|c| Value::Str(c.to_string())).collect()),
            _ => Err(SchemaError::Python("TypeError")),
        }
    }
    // `pair[0]` of a checked reference pair.
    fn head(value: &Value) -> Result<Cow<'_, Value>, SchemaError> {
        match value {
            Value::Tuple(items) => items
                .first()
                .map(Cow::Borrowed)
                .ok_or(SchemaError::Python("IndexError")),
            Value::Str(text) => text
                .chars()
                .next()
                .map(|c| Cow::Owned(Value::Str(c.to_string())))
                .ok_or(SchemaError::Python("IndexError")),
            _ => Err(SchemaError::Python("TypeError")),
        }
    }

    let mut subjects: HashSet<&Value> = HashSet::new();
    for origin in &origins {
        reference(origin.get("subject")?)?;
        need(
            is_text(origin.get("role")?, &roles)
                && is_text(origin.get("provenance")?, &provenances),
            "REQUIREMENT_ORIGIN_KIND",
        )?;
        let owner = at(records, origin.get("owner")?)?;
        need(
            owner.address.kind == "declaration",
            "REQUIREMENT_ORIGIN_OWNER",
        )?;
        let location = match origin.get("location")?.tuple() {
            Some(
                [
                    first,
                    Value::Int(a),
                    Value::Int(b),
                    Value::Int(c),
                    Value::Int(d),
                ],
            ) => {
                matches!(first, Value::None | Value::Str(_) | Value::Path(_))
                    && [a, b, c, d].iter().all(|i| **i >= 1)
                    && (a, b) <= (c, d)
            }
            _ => false,
        };
        need(location, "REQUIREMENT_LOCATION")?;
        let antecedents = origin.get("antecedents")?;
        need(
            matches!(antecedents, Value::Tuple(_)),
            "REQUIREMENT_ANTECEDENTS",
        )?;
        for pair in items(antecedents)?.iter() {
            reference(pair)?;
        }
        subjects.insert(origin.get("subject")?);
    }
    for (i, demand) in demands.iter().enumerate() {
        let family = match demand.get("family")? {
            Value::Str(text) => F::ALL.iter().copied().find(|f| text.as_str() == f.value()),
            _ => None,
        }
        .ok_or(SchemaError::Python("ValueError"))?;
        let subkind = demand.get("subkind")?;
        need(
            SUBKINDS[&family].iter().any(|value| match value.value() {
                None => subkind.is_none(),
                Some(text) => is_text(subkind, &[text]),
            }),
            "REQUIREMENT_SUBKIND",
        )?;
        let stages = items(demand.get("stages")?)?;
        let uses = items(demand.get("uses")?)?;
        let ends = [demand.get("subject")?, demand.get("definition")?];
        for pair in ends.into_iter().chain(&*stages).chain(&*uses) {
            reference(pair)?;
            need(subjects.contains(pair), "REQUIREMENT_SUBJECT_CLOSURE")?;
        }
        let mut context = is_text(&*head(demand.get("definition")?)?, &["definition"]);
        for pair in uses.iter() {
            if !context {
                break;
            }
            context = is_text(&*head(pair)?, &["input_use"]);
        }
        need(context, "REQUIREMENT_CONTEXT")?;
        let origin = at(records, demand.get("origin")?)?;
        need(
            origin.address.kind == "requirement_origin"
                && *origin.get("subject")?
                    == Value::Tuple(vec![Value::str("demand"), Value::Int(i as i64)])
                && *origin.get("role")? == Value::str("demand"),
            "REQUIREMENT_DEMAND_ORIGIN",
        )?;
        let anchors = demand.get("anchors")?;
        need(
            matches!(anchors, Value::Tuple(items) if items.iter().all(|a| a.address().is_some_and(|a| records.contains_key(a)))),
            "REQUIREMENT_ANCHORS",
        )?;
        let role = head(demand.get("subject")?)?;
        let Value::Str(role) = &*role else {
            return Err(SchemaError::Python("TypeError"));
        };
        let expected = match role.as_str() {
            "expression" => Some(F::Expression),
            "stage_port" => Some(F::StageValue),
            "filter" => Some(F::Filter),
            "select_block" => Some(F::Scope),
            "bind_use" => Some(F::Literal),
            "aggregation"
            | "group_key"
            | "aggregate"
            | "aggregate_projection"
            | "aggregate_risk" => Some(F::Aggregate),
            "window" | "window_use" | "window_argument" | "window_policy" | "window_projection" => {
                Some(F::Window)
            }
            "join" | "join_input" | "join_port" | "relationship_match" | "join_tail"
            | "single_match" | "single_match_proof" => Some(F::Join),
            "result_boundary"
            | "result_port"
            | "distinct"
            | "quotient_field"
            | "relation_order"
            | "order_item"
            | "order_expression"
            | "order_use"
            | "hidden_order_requirement"
            | "result_limit"
            | "result_export" => Some(F::Result),
            "set_body" | "set_operand" | "set_input" | "set_column" => Some(F::Set),
            "values_body" | "values_column" => Some(F::Values),
            "definition" => Some(F::Source),
            "export" => Some(F::Export),
            "collect" | "unnest" => Some(F::Collection),
            _ => None,
        };
        // A Collect read's bag and order demands name the read; its container
        // and child fields demand names its export. S13's two Unnest demands
        // retain their exact Unnest occurrence.
        let collection_kinds: &[Collected] = match role.as_str() {
            "export" => &[Collected::CollectExport],
            "unnest" => &[Collected::UnnestRows, Collected::UnnestSource],
            _ => &[Collected::Collect, Collected::CollectOrder],
        };
        let values: Vec<&str> = collection_kinds.iter().map(|k| k.value()).collect();
        need(
            (expected == Some(family) || (role == "export" && family == F::Collection))
                && (family != F::Collection || is_text(subkind, &values)),
            "REQUIREMENT_SUBJECT_FAMILY",
        )?;
    }
    for link in records
        .values()
        .filter(|r| r.address.kind == "requirement_link")
    {
        let (source, target) = (
            at(records, link.get("source")?)?,
            at(records, link.get("target")?)?,
        );
        need(
            source.address.kind == "requirement" && target.address.kind == "requirement",
            "REQUIREMENT_LINK_REFERENCE",
        )?;
        let kind = link.get("kind")?;
        if is_text(kind, &[ProjectSQLDemandLinkKind::LiteralContext.value()]) {
            need(
                is_text(source.get("family")?, &[F::Literal.value()]),
                "REQUIREMENT_LITERAL_LINK",
            )?;
        } else if is_text(kind, &[ProjectSQLDemandLinkKind::ProofRoot.value()]) {
            need(
                is_text(&*head(source.get("subject")?)?, &["single_match"])
                    && is_text(&*head(target.get("subject")?)?, &["single_match_proof"]),
                "REQUIREMENT_PROOF_ROOT",
            )?;
        } else if is_text(kind, &[ProjectSQLDemandLinkKind::ProofChild.value()]) {
            let source_role = head(source.get("subject")?)?;
            need(
                source_role == head(target.get("subject")?)?
                    && is_text(&source_role, &["single_match_proof"]),
                "REQUIREMENT_PROOF_CHILD",
            )?;
        } else {
            return Err(SchemaError::Python("ValueError"));
        }
    }
    Ok(())
}

/// py: `_project/project_sql_plan_requirements.py:1811`
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_SEMANTIC_REFERENCE…")`, or where Python's record reads raise.
pub fn verify_compiled_semantic_references(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    let mut expected: indexmap::IndexSet<(String, i64)> = indexmap::IndexSet::new();
    for record in plan.ir.completed.root.records.values() {
        expected.extend(record_semantic_pairs(record)?.unwrap_or_default());
    }
    need(
        plan.semantic_references.keys().eq(expected.iter()),
        "PLAN_SEMANTIC_REFERENCE_INVENTORY",
    )?;
    // `reference.scope is plan.scope`: one compiled scope token per plan (`py::Object`).
    for ((kind, position), reference) in &plan.semantic_references {
        need(
            (&reference.kind, reference.position) == (kind, *position),
            "PLAN_SEMANTIC_REFERENCE",
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod compiled_reference_tests {
    use super::*;
    use pietto_project_base::_project::project_compiled_schema::{Address, Record, Value};

    #[test]
    fn groups_deduplicate_keys_within_each_entry_only() {
        let entries: &[&[i32]] = &[&[2, 1, 2], &[], &[1], &[1]];
        let groups = _group([3, 1, 2], entries, |keys| keys).unwrap();
        assert!(groups.keys().copied().eq([3, 1, 2]));
        assert!(groups[&3].is_empty());
        assert_eq!(groups[&1], [entries[0], entries[2], entries[3]]);
        assert_eq!(groups[&2], [entries[0]]);

        let error = _group([2], entries, |keys| {
            assert!(!keys.is_empty(), "visited the entry after a missing key");
            keys
        })
        .unwrap_err();
        assert_eq!(error, Raised::new("KeyError", ""));
    }

    fn pair(kind: &str, position: i64) -> Value {
        Value::Tuple(vec![Value::str(kind), Value::Int(position)])
    }

    #[test]
    fn semantic_references_keep_first_seen_pairs_in_record_order() {
        let origin = Record {
            address: Address::new("requirement_origin", 0),
            values: vec![
                pair("expression", 3),
                Value::None,
                Value::None,
                Value::None,
                Value::None,
                Value::Tuple(vec![pair("expression", 3), pair("operator", 1)]),
            ],
        };
        let demand = Record {
            address: Address::new("requirement", 0),
            values: vec![
                Value::None,
                Value::None,
                pair("operator", 1),
                pair("definition", 0),
                Value::Tuple(vec![pair("stage", 2)]),
                Value::Tuple(vec![]),
                Value::None,
                Value::None,
            ],
        };
        let other = Record {
            address: Address::new("read", 0),
            values: vec![],
        };
        let records: crate::_project::project_sql_plan::CompiledRecords = [other, origin, demand]
            .into_iter()
            .map(|r| (Arc::new(r.address.clone()), Arc::new(r)))
            .collect();
        let found = compiled_semantic_references(&crate::py::Object, &records).unwrap();
        let keys: Vec<(&str, i64)> = found.keys().map(|(k, p)| (k.as_str(), *p)).collect();
        assert_eq!(
            keys,
            [
                ("origin", 0),
                ("expression", 3),
                ("operator", 1),
                ("demand", 0),
                ("definition", 0),
                ("stage", 2),
            ]
        );
        assert!(
            found
                .iter()
                .all(|((k, p), r)| (&r.kind, r.position) == (k, *p))
        );
    }
}
