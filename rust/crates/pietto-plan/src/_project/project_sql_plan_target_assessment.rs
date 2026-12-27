//! Mirror of `pietto._project.project_sql_plan_target_assessment` (`src/pietto/_project/project_sql_plan_target_assessment.py`, 1168 lines; Pietto 191f0eed).
//!
//! Explicit, non-executable assessment of a complete verified requirement report.
#![allow(clippy::mutable_key_type)] // plan refs and lookups hash by address (Python identity)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, NameOrDotted};
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionResult as Composition, EffectiveCapabilityProfileFactOccurrence,
    compose_capability_profiles,
};
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain as D, CapabilityFact, CapabilityKey, CapabilityReasonCode, CapabilitySupport,
};
use pietto_semantic::semantic::capability_lookup::{
    CapabilityLookupResult as L, lookup_capability,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileKind, CapabilityProfileTarget, CapabilityProfileTargetKind,
    StaticCapabilityProfile,
};
use pietto_semantic::semantic::capability_providers::{
    CanonicalCapabilityProviderInputs, canonical_capability_provider_inputs,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelectorOccurrence, extension_signature_dialect_family_bridge,
};
use pietto_semantic::semantic::{
    capability_aggregates as aggregates, capability_inventory as inventory,
    capability_signatures as signatures, capability_windows as windows,
};

use crate::_project::project_sql_plan::{ProjectSQLDemand, ProjectSQLPlanRef, Raised};
use crate::_project::project_sql_plan_requirements::{self as reports, _same, caught};
use crate::_project::project_sql_plan_target_mapping::{self as mapping, K};
use crate::_project::project_sql_plan_verification::ProjectSQLPlanVerification;

type Ref = Arc<ProjectSQLPlanRef>;
type Profile = Arc<StaticCapabilityProfile>;

/// py: `_project/project_sql_plan_target_assessment.py:58`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetInputIssue {
    /// `PROFILE_MISSING`
    ProfileMissing,
    /// `TARGET_MISMATCH`
    TargetMismatch,
    /// `COMPOSITION_BLOCKED`
    CompositionBlocked,
    /// `CATALOG_UNMAPPED`
    CatalogUnmapped,
    /// `CATALOG_TARGET_MISMATCH`
    CatalogTargetMismatch,
}
impl TargetInputIssue {
    pub const ALL: &'static [Self] = &[
        Self::ProfileMissing,
        Self::TargetMismatch,
        Self::CompositionBlocked,
        Self::CatalogUnmapped,
        Self::CatalogTargetMismatch,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ProfileMissing => "explicit_target_profile_missing",
            Self::TargetMismatch => "profile_target_family_or_release_mismatch",
            Self::CompositionBlocked => "profile_composition_blocked",
            Self::CatalogUnmapped => "no_plan_extension_selector_mapping",
            Self::CatalogTargetMismatch => "catalog_database_family_or_release_mismatch",
        }
    }
}
impl PartialOrd for TargetInputIssue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TargetInputIssue {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:349`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AspectOutcome {
    /// `SATISFIED`
    Satisfied,
    /// `NEGATIVE`
    Negative,
    /// `ABSENT`
    Absent,
    /// `UNKNOWN`
    Unknown,
    /// `CONFLICT`
    Conflict,
    /// `UNMAPPED`
    Unmapped,
    /// `INAPPLICABLE`
    Inapplicable,
    /// `INPUT_UNRESOLVED`
    InputUnresolved,
    /// `NOT_ASSESSED`
    NotAssessed,
}
impl AspectOutcome {
    pub const ALL: &'static [Self] = &[
        Self::Satisfied,
        Self::Negative,
        Self::Absent,
        Self::Unknown,
        Self::Conflict,
        Self::Unmapped,
        Self::Inapplicable,
        Self::InputUnresolved,
        Self::NotAssessed,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Satisfied => "satisfied_exact_subproposition",
            Self::Negative => "exact_negative",
            Self::Absent => "complete_provider_domain_absent",
            Self::Unknown => "incomplete_lookup_unknown",
            Self::Conflict => "conflicting_facts",
            Self::Unmapped => "unmapped_proposition",
            Self::Inapplicable => "inapplicable_declared_evidence",
            Self::InputUnresolved => "explicit_input_unresolved",
            Self::NotAssessed => "not_assessed",
        }
    }
}
impl PartialOrd for AspectOutcome {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for AspectOutcome {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:361`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssessmentPosture {
    /// `NOT_ASSESSED`
    NotAssessed,
    /// `INCOMPLETE`
    Incomplete,
    /// `SATISFIED`
    Satisfied,
}
impl AssessmentPosture {
    pub const ALL: &'static [Self] = &[Self::NotAssessed, Self::Incomplete, Self::Satisfied];
    pub fn value(self) -> &'static str {
        match self {
            Self::NotAssessed => "not_assessed",
            Self::Incomplete => "incomplete_requirement_assessment",
            Self::Satisfied => "complete_requirements_satisfied",
        }
    }
}
impl PartialOrd for AssessmentPosture {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for AssessmentPosture {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:677`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetAssessmentIssue {
    /// `ROOTS`
    Roots,
    /// `STRUCTURE`
    Structure,
    /// `MAPPING`
    Mapping,
    /// `EVIDENCE`
    Evidence,
    /// `OUTCOMES`
    Outcomes,
    /// `INDEXES`
    Indexes,
    /// `SUMMARY`
    Summary,
}
impl TargetAssessmentIssue {
    pub const ALL: &'static [Self] = &[
        Self::Roots,
        Self::Structure,
        Self::Mapping,
        Self::Evidence,
        Self::Outcomes,
        Self::Indexes,
        Self::Summary,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Roots => "target_assessment_roots",
            Self::Structure => "target_assessment_structure",
            Self::Mapping => "target_assessment_mapping",
            Self::Evidence => "target_assessment_evidence",
            Self::Outcomes => "target_assessment_outcomes",
            Self::Indexes => "target_assessment_indexes",
            Self::Summary => "target_assessment_summary",
        }
    }
}
impl PartialOrd for TargetAssessmentIssue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TargetAssessmentIssue {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:66`
#[derive(Debug)]
pub struct TargetCatalogResidual {
    pub position: i64,
    pub context: Arc<ExtensionSignatureProviderContext>,
    pub selector: Arc<ExtensionSignatureRequirementSelectorOccurrence>,
    pub selection: Arc<ExtensionSignatureProviderSelectionOccurrence>,
    pub issues: Vec<TargetInputIssue>,
}
impl PartialEq for TargetCatalogResidual {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for TargetCatalogResidual {}
impl std::hash::Hash for TargetCatalogResidual {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:75`
/// `__init__` raises TypeError: `prepare_project_sql_target_request` is the one
/// constructor. Python's `_roots` (the supplied roots, re-compared by identity)
/// is not kept: these fields cannot be re-pointed after preparation.
#[derive(Debug)]
pub struct ProjectSQLTargetRequest {
    pub target: Option<Arc<CapabilityProfileTarget>>,
    pub base: Option<Profile>,
    pub overlays: Vec<Profile>,
    pub composition: Option<Composition>,
    pub catalog_context: Option<Arc<ExtensionSignatureProviderContext>>,
    pub catalog_residuals: Vec<Arc<TargetCatalogResidual>>,
    pub issues: Vec<TargetInputIssue>,
}
impl PartialEq for ProjectSQLTargetRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetRequest {}
impl std::hash::Hash for ProjectSQLTargetRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `zip(a, b, strict=True)`'s ValueError when the lengths differ.
fn _zip_strict(left: usize, right: usize) -> Result<(), Raised> {
    match left.cmp(&right) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Less => Err(Raised::value_error(
            "zip() argument 2 is longer than argument 1",
        )),
        std::cmp::Ordering::Greater => Err(Raised::value_error(
            "zip() argument 2 is shorter than argument 1",
        )),
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:97`
/// The class checks of Python are the Rust parameter types.
pub fn prepare_project_sql_target_request(
    target: Option<&Arc<CapabilityProfileTarget>>,
    base: Option<&Profile>,
    overlays: &[Profile],
    catalog_context: Option<&Arc<ExtensionSignatureProviderContext>>,
) -> Result<Arc<ProjectSQLTargetRequest>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit(
        "target.prepare_project_sql_target_request",
    );
    use TargetInputIssue as I;
    if target.is_some_and(|t| t.kind != CapabilityProfileTargetKind::Database) {
        return Err(Raised::value_error(
            "Target assessment requires an exact DATABASE target.",
        ));
    }
    if target.is_none() && (base.is_some() || !overlays.is_empty() || catalog_context.is_some()) {
        return Err(Raised::value_error(
            "Omitted target forbids selected target evidence.",
        ));
    }
    if base.is_none() && !overlays.is_empty() {
        return Err(Raised::value_error(
            "Target overlays require an explicit base profile.",
        ));
    }
    let composition = base.map(|base| compose_capability_profiles(base, overlays));
    let mut issues = Vec::new();
    if let Some(target) = target {
        if base.is_none() {
            issues.push(I::ProfileMissing);
        }
        if base
            .into_iter()
            .chain(overlays)
            .any(|p| p.target.family != target.family || p.target.release != target.release)
        {
            issues.push(I::TargetMismatch);
        }
        if matches!(
            composition,
            Some(Composition::CapabilityProfileCompositionBlocked(_))
        ) {
            issues.push(I::CompositionBlocked);
        }
    }
    let mut catalog_residuals = Vec::new();
    if let (Some(context), Some(target)) = (catalog_context, target) {
        let selectors = &context.selectors.occurrences;
        _zip_strict(selectors.len(), context.selections.len())?;
        for (position, (selector, selection)) in
            selectors.iter().zip(&context.selections).enumerate()
        {
            let mut reasons = vec![I::CatalogUnmapped];
            if _catalog_mismatch(target, selection) {
                reasons.push(I::CatalogTargetMismatch);
            }
            catalog_residuals.push(Arc::new(TargetCatalogResidual {
                position: position as i64,
                context: context.clone(),
                selector: selector.clone(),
                selection: selection.clone(),
                issues: reasons,
            }));
        }
        if !catalog_residuals.is_empty() {
            issues.push(I::CatalogUnmapped);
        }
        if catalog_residuals
            .iter()
            .any(|r| r.issues.contains(&I::CatalogTargetMismatch))
        {
            issues.push(I::CatalogTargetMismatch);
        }
    }
    let request = Arc::new(ProjectSQLTargetRequest {
        target: target.cloned(),
        base: base.cloned(),
        overlays: overlays.to_vec(),
        composition,
        catalog_context: catalog_context.cloned(),
        catalog_residuals,
        issues,
    });
    if !_check_request(&request)? {
        return Err(Raised::value_error(
            "Target request evidence is inconsistent.",
        ));
    }
    Ok(request)
}

/// Whether a catalog selection names another database family or release.
fn _catalog_mismatch(
    target: &CapabilityProfileTarget,
    selection: &ExtensionSignatureProviderSelectionOccurrence,
) -> bool {
    let requested = &selection.selection.requested_target;
    extension_signature_dialect_family_bridge(Some(&target.family)).is_none_or(|bridge| {
        requested.database_family != bridge.database_family()
            || requested.database_release != target.release
    })
}

/// `IndexError` of an empty tuple index.
fn _index_error() -> Raised {
    Raised::new("IndexError", "tuple index out of range")
}

/// py: `_project/project_sql_plan_target_assessment.py:185`
/// The `_roots`, class and `__post_init__` re-checks of Python are the Rust
/// types and constructors.
pub fn _check_request(request: &ProjectSQLTargetRequest) -> Result<bool, Raised> {
    use TargetInputIssue as I;
    let Some(target) = &request.target else {
        return Ok(request.base.is_none()
            && request.overlays.is_empty()
            && request.composition.is_none()
            && request.catalog_context.is_none()
            && request.catalog_residuals.is_empty()
            && request.issues.is_empty());
    };
    if target.kind != CapabilityProfileTargetKind::Database {
        return Ok(false);
    }
    let profiles: Vec<&Profile> = request.base.iter().chain(&request.overlays).collect();
    for profile in &profiles {
        // shortcut: Python checks `occurrence.owner is profile.profile`; a Rust profile may hold
        // equal copies of its reference, so values are compared. Upgrade if references get shared.
        let capability = profile.capability_occurrences.iter().enumerate();
        if capability
            .clone()
            .any(|(i, o)| o.position != i as i64 || o.owner != profile.profile)
            || profile
                .base_occurrences
                .iter()
                .enumerate()
                .any(|(i, o)| o.position != i as i64)
        {
            return Ok(false);
        }
    }
    match (&request.base, &request.composition) {
        (None, composition) => {
            if composition.is_some() || !request.overlays.is_empty() {
                return Ok(false);
            }
        }
        (Some(_), None) => return Ok(false),
        (Some(base), Some(composition)) => {
            let (composed, overlays) = match composition {
                Composition::CapabilityProfileCompositionSuccess(c) => (&c.base, &c.overlays),
                Composition::CapabilityProfileCompositionBlocked(c) => (&c.base, &c.overlays),
            };
            if !Arc::ptr_eq(composed, base) || !_same(overlays, &request.overlays) {
                return Ok(false);
            }
            match composition {
                Composition::CapabilityProfileCompositionSuccess(success) => {
                    let references: HashSet<_> = profiles.iter().map(|p| &p.profile).collect();
                    if base.kind != CapabilityProfileKind::Base
                        || references.len() != profiles.len()
                    {
                        return Ok(false);
                    }
                    let mut remaining: Vec<&Profile> = request.overlays.iter().collect();
                    let mut seen = HashSet::from([&base.profile]);
                    for profile in success.dependency_order.iter().skip(1) {
                        let mut eligible = Vec::new();
                        for p in &remaining {
                            let first = p.base_occurrences.first().ok_or_else(_index_error)?;
                            if seen.contains(&first.base) {
                                eligible.push(*p);
                            }
                        }
                        if !eligible.first().is_some_and(|p| Arc::ptr_eq(p, profile)) {
                            return Ok(false);
                        }
                        remaining.retain(|p| !Arc::ptr_eq(p, profile));
                        seen.insert(&profile.profile);
                    }
                    if !remaining.is_empty() {
                        return Ok(false);
                    }
                    let facts: Vec<&Arc<CapabilityFact>> = success
                        .dependency_order
                        .iter()
                        .flat_map(|p| p.capability_occurrences.iter().map(|o| &o.fact))
                        .collect();
                    if facts.iter().collect::<HashSet<_>>().len() != facts.len() {
                        return Ok(false);
                    }
                }
                Composition::CapabilityProfileCompositionBlocked(blocked) => {
                    if blocked.blockers.iter().any(|blocker| {
                        blocker
                            .profiles
                            .iter()
                            .any(|p| !profiles.iter().any(|selected| Arc::ptr_eq(selected, p)))
                    }) {
                        return Ok(false);
                    }
                }
            }
        }
    }
    let mismatch = profiles
        .iter()
        .any(|p| p.target.family != target.family || p.target.release != target.release);
    match &request.catalog_context {
        None => {
            if !request.catalog_residuals.is_empty() {
                return Ok(false);
            }
        }
        Some(context) => {
            if request.catalog_residuals.len() != context.selections.len() {
                return Ok(false);
            }
            for (i, residual) in request.catalog_residuals.iter().enumerate() {
                let selection = &context.selections[i];
                let selector = context
                    .selectors
                    .occurrences
                    .get(i)
                    .ok_or_else(_index_error)?;
                let expected: &[TargetInputIssue] = if _catalog_mismatch(target, selection) {
                    &[I::CatalogUnmapped, I::CatalogTargetMismatch]
                } else {
                    &[I::CatalogUnmapped]
                };
                if residual.position != i as i64
                    || !Arc::ptr_eq(&residual.context, context)
                    || !Arc::ptr_eq(&residual.selector, selector)
                    || !Arc::ptr_eq(&residual.selection, selection)
                    || residual.issues != expected
                {
                    return Ok(false);
                }
            }
        }
    }
    let mut expected_issues = Vec::new();
    if request.base.is_none() {
        expected_issues.push(I::ProfileMissing);
    }
    if mismatch {
        expected_issues.push(I::TargetMismatch);
    }
    if matches!(
        request.composition,
        Some(Composition::CapabilityProfileCompositionBlocked(_))
    ) {
        expected_issues.push(I::CompositionBlocked);
    }
    if !request.catalog_residuals.is_empty() {
        expected_issues.push(I::CatalogUnmapped);
    }
    if request
        .catalog_residuals
        .iter()
        .any(|r| r.issues.contains(&I::CatalogTargetMismatch))
    {
        expected_issues.push(I::CatalogTargetMismatch);
    }
    Ok(request.issues == expected_issues)
}

/// py: `_project/project_sql_plan_target_assessment.py:368`
pub use crate::_project::project_sql_plan_target_assessment::AspectOutcome as S;

/// py: `_project/project_sql_plan_target_assessment.py:371`
#[derive(Debug)]
pub struct ProjectSQLTargetLookup {
    pub position: i64,
    pub request: Arc<ProjectSQLTargetRequest>,
    pub kind: mapping::PropositionKind,
    pub key: Arc<CapabilityKey>,
    pub inputs: Arc<CanonicalCapabilityProviderInputs>,
    pub profile_occurrences: Vec<Arc<EffectiveCapabilityProfileFactOccurrence>>,
    pub provider_result: L,
    pub profile_result: L,
    /// Declared compiler-proposition scope only; not database conformance.
    pub profile_applicable: bool,
}
impl PartialEq for ProjectSQLTargetLookup {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetLookup {}
impl std::hash::Hash for ProjectSQLTargetLookup {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:385`
pub struct ProjectSQLTargetAspect {
    pub position: i64,
    pub ordinal: i64,
    pub entry: Arc<reports::ProjectSQLDemandEntry>,
    pub proposition: Arc<mapping::ProjectSQLTargetProposition>,
    pub lookup: Option<Arc<ProjectSQLTargetLookup>>,
    pub outcomes: Vec<AspectOutcome>,
}
impl PartialEq for ProjectSQLTargetAspect {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetAspect {}
impl std::hash::Hash for ProjectSQLTargetAspect {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:395`
pub struct ProjectSQLTargetDemand {
    pub position: i64,
    pub entry: Arc<reports::ProjectSQLDemandEntry>,
    pub aspects: Vec<Arc<ProjectSQLTargetAspect>>,
    pub posture: AssessmentPosture,
}
impl PartialEq for ProjectSQLTargetDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetDemand {}
impl std::hash::Hash for ProjectSQLTargetDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:403`
pub struct ProjectSQLTargetSummary {
    pub demand_count: i64,
    pub aspect_count: i64,
    pub query_count: i64,
    pub posture: AssessmentPosture,
    pub categories: IndexMap<AspectOutcome, Vec<Arc<ProjectSQLTargetAspect>>>,
    pub pending_realizations: Vec<Arc<ProjectSQLTargetAspect>>,
    pub original_obligations: Arc<reports::ProjectSQLRequirementSummary>,
    pub input_issues: Vec<TargetInputIssue>,
    pub catalog_residuals: Vec<Arc<TargetCatalogResidual>>,
}
impl PartialEq for ProjectSQLTargetSummary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetSummary {}
impl std::hash::Hash for ProjectSQLTargetSummary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:416`
/// `__init__` raises TypeError: `build_project_sql_target_assessment` is the
/// one constructor. `request_roots` is not kept (see `ProjectSQLTargetRequest`).
pub struct ProjectSQLTargetAssessment {
    pub source_verification: Arc<ProjectSQLPlanVerification>,
    pub request: Arc<ProjectSQLTargetRequest>,
    pub report_verification: Arc<reports::ProjectSQLRequirementVerification>,
    pub report: Arc<reports::ProjectSQLRequirementReport>,
    pub demands: Vec<Arc<ProjectSQLTargetDemand>>,
    pub aspects: Vec<Arc<ProjectSQLTargetAspect>>,
    pub lookups: Vec<Arc<ProjectSQLTargetLookup>>,
    pub by_demand: IndexMap<Ref, Arc<ProjectSQLTargetDemand>>,
    pub uses: IndexMap<Arc<ProjectSQLTargetLookup>, Vec<Arc<ProjectSQLTargetAspect>>>,
    pub summary: Arc<ProjectSQLTargetSummary>,
    /// Set once its complete check passed against its own `source_verification` and `request`.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}
impl PartialEq for ProjectSQLTargetAssessment {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetAssessment {}
impl std::hash::Hash for ProjectSQLTargetAssessment {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:435`
/// The profile-free request of one exact database target, as the project
/// emission commands assess it (the DuckDB adapter, AD78.03).
pub fn prepare_database_target_request(
    family: &str,
    release: &str,
) -> Result<Arc<ProjectSQLTargetRequest>, Raised> {
    let target = CapabilityProfileTarget::new(
        CapabilityProfileTargetKind::Database,
        family,
        release,
        None,
        None,
    )?;
    prepare_project_sql_target_request(Some(&Arc::new(target)), None, &[], None)
}

/// py: `_project/project_sql_plan_target_assessment.py:446`
pub fn _profile_occurrences(
    request: &ProjectSQLTargetRequest,
) -> &[Arc<EffectiveCapabilityProfileFactOccurrence>] {
    match &request.composition {
        Some(Composition::CapabilityProfileCompositionSuccess(c)) => &c.effective_occurrences,
        _ => &[],
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:453`
/// The database family a SOURCE demand's connector names, if any.
pub fn _family(ast: &Ast, demand: &ProjectSQLDemand) -> Option<&'static str> {
    let ProjectSQLDemand::ProjectSQLSourceRealizationDemand(demand) = demand else {
        return None;
    };
    let parts: Vec<&str> = match ast.get(demand.source.connector).callee {
        NameOrDotted::NameExpr(id) => {
            return match ast.get(id).name.as_str() {
                "postgres.table" => Some("postgresql"),
                "mysql.table" => Some("mysql"),
                "duckdb.arrow" => Some("duckdb"),
                "sqlite.table" => Some("sqlite"),
                _ => None,
            };
        }
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.iter().map(String::as_str).collect(),
    };
    match parts.as_slice() {
        ["postgres", "table"] => Some("postgresql"),
        ["mysql", "table"] => Some("mysql"),
        ["duckdb", "arrow"] => Some("duckdb"),
        ["sqlite", "table"] => Some("sqlite"),
        _ => None,
    }
}

/// PROFILE_MISSING, TARGET_MISMATCH or COMPOSITION_BLOCKED is in the request.
fn _unresolved(request: &ProjectSQLTargetRequest) -> bool {
    request.issues.iter().any(|i| {
        matches!(
            i,
            TargetInputIssue::ProfileMissing
                | TargetInputIssue::TargetMismatch
                | TargetInputIssue::CompositionBlocked
        )
    })
}

/// The facts a Found or Conflict result cites (`None` for the others).
fn _cited(result: &L) -> Option<Vec<&Arc<CapabilityFact>>> {
    match result {
        L::Found(found) => Some(vec![&found.fact]),
        L::Conflict(conflict) => Some(conflict.evidence.iter().collect()),
        _ => None,
    }
}

/// Every fact's evidence is unscoped or wholly scoped to `family`.
fn _scoped_to(facts: &[&Arc<CapabilityFact>], family: &str) -> bool {
    facts.iter().all(|fact| {
        fact.evidence.iter().any(|e| e.dialect.is_none())
            || fact
                .evidence
                .iter()
                .all(|e| e.dialect.as_deref() == Some(family))
    })
}

/// py: `_project/project_sql_plan_target_assessment.py:473`
/// Only explicit declaration scope, never measured database conformance.
pub fn _applicable(request: &ProjectSQLTargetRequest, result: &L) -> bool {
    if _unresolved(request) {
        return false;
    }
    let Some(facts) = _cited(result) else {
        return true;
    };
    // Compiler facts can cite several backends. These atoms are provenance;
    // the language proposition remains unscoped. Wholly scoped declarations
    // still require the selected target, and extension evidence cannot leak in.
    request.target.as_ref().is_some_and(|target| {
        facts.iter().all(|fact| {
            fact.evidence
                .iter()
                .all(|e| e.extension.is_none() || e.extension == fact.key.extension)
        }) && _scoped_to(&facts, &target.family)
    })
}

/// `type(r) is Found and r.fact.support is support`.
fn _found(result: &L, support: CapabilitySupport) -> bool {
    matches!(result, L::Found(found) if found.fact.support == support)
}

/// py: `_project/project_sql_plan_target_assessment.py:501`
pub fn _outcomes(
    ast: &Ast,
    proposition: &mapping::ProjectSQLTargetProposition,
    lookup: Option<&ProjectSQLTargetLookup>,
    request: &ProjectSQLTargetRequest,
) -> Result<Vec<AspectOutcome>, Raised> {
    let Some(target) = &request.target else {
        return Ok(vec![S::NotAssessed]);
    };
    if proposition.kind == K::SourceFamily {
        return Ok(
            if _family(ast, &proposition.witness) == Some(target.family.as_str()) {
                vec![S::Satisfied]
            } else {
                vec![S::Negative]
            },
        );
    }
    if proposition.key.is_none() {
        return Ok(vec![S::Unmapped]);
    }
    let lookup = lookup.ok_or_else(|| Raised::new("AttributeError", "provider_result"))?;
    let results = [&lookup.provider_result, &lookup.profile_result];
    let mut states = HashSet::new();
    if results.iter().any(|r| matches!(r, L::Conflict(_))) {
        states.insert(S::Conflict);
    }
    if results
        .iter()
        .any(|r| _found(r, CapabilitySupport::ExplicitlyUnsupported))
    {
        states.insert(S::Negative);
    }
    if results.iter().any(|r| matches!(r, L::Absent(_))) {
        states.insert(S::Absent);
    }
    if results.iter().any(|r| matches!(r, L::Unknown(_))) {
        states.insert(S::Unknown);
    }
    if _unresolved(request) {
        states.insert(S::InputUnresolved);
    }
    if !lookup.profile_applicable {
        states.insert(S::Inapplicable);
    }
    if states.is_empty()
        && results
            .iter()
            .all(|r| _found(r, CapabilitySupport::Supported))
    {
        states.insert(S::Satisfied);
    }
    Ok(S::ALL
        .iter()
        .copied()
        .filter(|o| states.contains(o))
        .collect())
}

/// py: `_project/project_sql_plan_target_assessment.py:541`
pub fn _posture(
    target: Option<&Arc<CapabilityProfileTarget>>,
    aspects: &[Arc<ProjectSQLTargetAspect>],
) -> AssessmentPosture {
    if target.is_none() {
        return AssessmentPosture::NotAssessed;
    }
    if !aspects.is_empty() && aspects.iter().all(|a| a.outcomes == [S::Satisfied]) {
        AssessmentPosture::Satisfied
    } else {
        AssessmentPosture::Incomplete
    }
}

/// `{e.ref: e for e in plan.expressions}`.
fn _expressions(report: &reports::ProjectSQLRequirementReport) -> mapping::Expressions {
    report
        .plan
        .expressions
        .iter()
        .map(|e| (e.r#ref().clone(), e.clone()))
        .collect()
}

/// py: `_project/project_sql_plan_target_assessment.py:551`
pub fn _build_assessment(
    ast: &Ast,
    source_verification: &Arc<ProjectSQLPlanVerification>,
    request: &Arc<ProjectSQLTargetRequest>,
    report_verification: Option<&Arc<reports::ProjectSQLRequirementVerification>>,
) -> Result<ProjectSQLTargetAssessment, Raised> {
    if !_check_request(request)? {
        return Err(Raised::value_error(
            "Target request evidence is inconsistent.",
        ));
    }
    let report_verification = match report_verification {
        Some(checked) => checked.clone(),
        None => {
            let report = reports::build_project_sql_requirement_report(ast, source_verification)?;
            reports::verify_project_sql_requirement_report(ast, &report, source_verification)?
        }
    };
    let report = report_verification.report.clone();
    if !Arc::ptr_eq(
        &report_verification.source_verification,
        source_verification,
    ) || !report_verification.verified()
        || !reports::verify_project_sql_requirement_report(ast, &report, source_verification)?
            .verified()
    {
        return Err(Raised::value_error(
            "Target assessment requires an exact current VERIFIED report.",
        ));
    }
    let expressions = _expressions(&report);
    let occurrences = _profile_occurrences(request);
    let profile_facts: Vec<Arc<CapabilityFact>> = occurrences.iter().map(|o| o.fact()).collect();
    let (mut demands, mut aspects, mut lookups) = (Vec::new(), Vec::new(), Vec::new());
    let mut shared: HashMap<(K, Arc<CapabilityKey>), Arc<ProjectSQLTargetLookup>> = HashMap::new();
    for entry in &report.entries {
        let mut local = Vec::new();
        let propositions = mapping::build_propositions(ast, entry, &expressions)?;
        for (ordinal, proposition) in propositions.into_iter().enumerate() {
            let mut lookup = None;
            if let (Some(key), Some(_)) = (&proposition.key, &request.target) {
                let share_key = (proposition.kind, key.clone());
                if !shared.contains_key(&share_key) {
                    let inputs = canonical_capability_provider_inputs(key);
                    let profile_result = lookup_capability(key, &profile_facts, false, None)?;
                    let provider_result = lookup_capability(
                        key,
                        &inputs.facts,
                        inputs.domain_complete,
                        inputs.unknown_reason,
                    )?;
                    let value = Arc::new(ProjectSQLTargetLookup {
                        position: lookups.len() as i64,
                        request: request.clone(),
                        kind: proposition.kind,
                        key: key.clone(),
                        inputs: Arc::new(inputs),
                        profile_occurrences: occurrences.to_vec(),
                        provider_result,
                        profile_applicable: _applicable(request, &profile_result),
                        profile_result,
                    });
                    shared.insert(share_key.clone(), value.clone());
                    lookups.push(value);
                }
                lookup = Some(shared[&share_key].clone());
            }
            let outcomes = _outcomes(ast, &proposition, lookup.as_deref(), request)?;
            let aspect = Arc::new(ProjectSQLTargetAspect {
                position: aspects.len() as i64,
                ordinal: ordinal as i64,
                entry: entry.clone(),
                proposition,
                lookup,
                outcomes,
            });
            aspects.push(aspect.clone());
            local.push(aspect);
        }
        let posture = _posture(request.target.as_ref(), &local);
        demands.push(Arc::new(ProjectSQLTargetDemand {
            position: demands.len() as i64,
            entry: entry.clone(),
            aspects: local,
            posture,
        }));
    }
    let summary = ProjectSQLTargetSummary {
        demand_count: demands.len() as i64,
        aspect_count: aspects.len() as i64,
        query_count: lookups.len() as i64,
        posture: _posture(request.target.as_ref(), &aspects),
        categories: S::ALL
            .iter()
            .map(|o| (*o, _with_outcome(&aspects, *o)))
            .collect(),
        pending_realizations: _residuals(&aspects),
        original_obligations: report.summary.clone(),
        input_issues: request.issues.clone(),
        catalog_residuals: request.catalog_residuals.clone(),
    };
    let by_demand = demands
        .iter()
        .map(|d| (d.entry.r#ref.clone(), d.clone()))
        .collect();
    let uses = lookups
        .iter()
        .map(|q| (q.clone(), _using(&aspects, q)))
        .collect();
    Ok(ProjectSQLTargetAssessment {
        source_verification: source_verification.clone(),
        request: request.clone(),
        report_verification,
        report,
        demands,
        aspects,
        lookups,
        by_demand,
        uses,
        summary: Arc::new(summary),
        proven: Default::default(),
    })
}

/// The aspects whose outcomes include `outcome`.
fn _with_outcome(
    aspects: &[Arc<ProjectSQLTargetAspect>],
    outcome: AspectOutcome,
) -> Vec<Arc<ProjectSQLTargetAspect>> {
    aspects
        .iter()
        .filter(|a| a.outcomes.contains(&outcome))
        .cloned()
        .collect()
}

/// The RESIDUAL aspects (the pending realizations).
fn _residuals(aspects: &[Arc<ProjectSQLTargetAspect>]) -> Vec<Arc<ProjectSQLTargetAspect>> {
    aspects
        .iter()
        .filter(|a| a.proposition.kind == K::Residual)
        .cloned()
        .collect()
}

/// The aspects whose lookup is `query`.
fn _using(
    aspects: &[Arc<ProjectSQLTargetAspect>],
    query: &Arc<ProjectSQLTargetLookup>,
) -> Vec<Arc<ProjectSQLTargetAspect>> {
    aspects
        .iter()
        .filter(|a| a.lookup.as_ref().is_some_and(|l| Arc::ptr_eq(l, query)))
        .cloned()
        .collect()
}

/// py: `_project/project_sql_plan_target_assessment.py:661`
pub fn build_project_sql_target_assessment(
    ast: &Ast,
    source_verification: &Arc<ProjectSQLPlanVerification>,
    request: &Arc<ProjectSQLTargetRequest>,
    report_verification: Option<&Arc<reports::ProjectSQLRequirementVerification>>,
) -> Result<Arc<ProjectSQLTargetAssessment>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan_requirements::calls::hit(
        "target.build_project_sql_target_assessment",
    );
    match _build_assessment(ast, source_verification, request, report_verification) {
        Ok(product) => Ok(Arc::new(product)),
        Err(raised) if caught(&raised) => Err(Raised::value_error(
            "Target assessment requires consistent verified inputs and retained evidence.",
        )),
        Err(raised) => Err(raised),
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:687`
pub fn _lookup_matches(actual: &L, expected: &L) -> bool {
    match (actual, expected) {
        (L::Found(a), L::Found(e)) => Arc::ptr_eq(&a.fact, &e.fact),
        (L::Conflict(a), L::Conflict(e)) => a.reason == e.reason && _same(&a.evidence, &e.evidence),
        (L::Absent(a), L::Absent(e)) => Arc::ptr_eq(&a.key, &e.key) && a.reason == e.reason,
        (L::Unknown(a), L::Unknown(e)) => a.reason == e.reason,
        _ => false,
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:700`
/// Validate canonical membership against original inventories, without dispatch.
pub fn _check_provider(query: &ProjectSQLTargetLookup) -> bool {
    let (key, inputs) = (&query.key, &query.inputs);
    if !Arc::ptr_eq(&inputs.key, key) {
        return false;
    }
    let not_evidenced = |complete: bool| (!complete).then_some(CapabilityReasonCode::NotEvidenced);
    let (tables, complete, reason): (Vec<&[Arc<CapabilityFact>]>, bool, _) = match key.domain {
        D::LogicalType => (
            vec![
                &inventory::_LOGICAL_TYPE_FACTS,
                &inventory::_NULLABILITY_FACTS,
            ],
            inventory::_schema_is_complete(key),
            None,
        ),
        D::Literal => (
            vec![&inventory::_LITERAL_FACTS],
            inventory::_schema_is_complete(key),
            None,
        ),
        D::ScalarFunction
        | D::UnaryOperator
        | D::BinaryOperator
        | D::Comparison
        | D::NullTest
        | D::Conversion => {
            let facts: &[Arc<CapabilityFact>] = match key.domain {
                D::ScalarFunction => &signatures::_SCALAR_FUNCTION_FACTS,
                D::UnaryOperator => &signatures::_UNARY_OPERATOR_FACTS,
                D::BinaryOperator => &signatures::_BINARY_OPERATOR_FACTS,
                D::Comparison => &signatures::_COMPARISON_FACTS,
                D::NullTest => &signatures::_NULL_TEST_FACTS,
                _ => &signatures::_CONVERSION_FACTS,
            };
            let complete = signatures::_schema_is_complete(key);
            let reason = if complete {
                None
            } else {
                signatures::_unknown_reason(key)
            };
            (vec![facts], complete, reason)
        }
        D::Aggregate if key.context.as_deref() == Some("aggregate_signature") => {
            let complete = aggregates::_signature_schema_is_complete(key);
            (
                vec![&aggregates::_AGGREGATE_SIGNATURE_FACTS],
                complete,
                not_evidenced(complete),
            )
        }
        D::WindowFunction if key.context.as_deref() == Some("window_signature") => {
            let complete = windows::_signature_schema_is_complete(key);
            (
                vec![&windows::_WINDOW_SIGNATURE_FACTS],
                complete,
                not_evidenced(complete),
            )
        }
        _ => return false,
    };
    let expected: Vec<&Arc<CapabilityFact>> = tables.into_iter().flatten().collect();
    inputs.facts.len() == expected.len()
        && inputs
            .facts
            .iter()
            .zip(expected)
            .all(|(a, b)| Arc::ptr_eq(a, b))
        && inputs.domain_complete == complete
        && inputs.unknown_reason == reason
}

/// py: `_project/project_sql_plan_target_assessment.py:746`
pub fn _check_outcomes(
    ast: &Ast,
    aspect: &ProjectSQLTargetAspect,
    request: &ProjectSQLTargetRequest,
) -> bool {
    let (states, proposition) = (&aspect.outcomes, &aspect.proposition);
    // Distinct members in AspectOutcome order.
    if S::ALL
        .iter()
        .copied()
        .filter(|o| states.contains(o))
        .ne(states.iter().copied())
    {
        return false;
    }
    let Some(target) = &request.target else {
        return *states == [S::NotAssessed];
    };
    if proposition.kind == K::SourceFamily {
        let matches = _family(ast, &proposition.witness) == Some(target.family.as_str());
        return *states == [if matches { S::Satisfied } else { S::Negative }];
    }
    if proposition.key.is_none() {
        return *states == [S::Unmapped];
    }
    let Some(query) = &aspect.lookup else {
        return false;
    };
    let raw = [&query.provider_result, &query.profile_result];
    let negative = raw
        .iter()
        .any(|r| _found(r, CapabilitySupport::ExplicitlyUnsupported));
    let absent = raw.iter().any(|r| matches!(r, L::Absent(_)));
    let unknown = raw.iter().any(|r| matches!(r, L::Unknown(_)));
    let conflict = raw.iter().any(|r| matches!(r, L::Conflict(_)));
    let facts = _cited(&query.profile_result).unwrap_or_default();
    let unresolved = _unresolved(request);
    let applicable = facts
        .iter()
        .all(|fact| fact.evidence.iter().all(|e| e.extension.is_none()))
        && _scoped_to(&facts, &target.family)
        && !unresolved;
    if query.profile_applicable != applicable {
        return false;
    }
    let satisfied =
        !unresolved && applicable && raw.iter().all(|r| _found(r, CapabilitySupport::Supported));
    let tests = [
        (S::Satisfied, satisfied),
        (S::Negative, negative),
        (S::Absent, absent),
        (S::Unknown, unknown),
        (S::Conflict, conflict),
        (S::Inapplicable, !applicable),
        (S::InputUnresolved, unresolved),
        (S::Unmapped, false),
        (S::NotAssessed, false),
    ];
    !states.is_empty()
        && tests
            .iter()
            .all(|(outcome, condition)| states.contains(outcome) == *condition)
}

/// py: `_project/project_sql_plan_target_assessment.py:852`
pub fn _verify(
    ast: &Ast,
    product: &ProjectSQLTargetAssessment,
    source_verification: &Arc<ProjectSQLPlanVerification>,
    request: &Arc<ProjectSQLTargetRequest>,
) -> Result<Vec<TargetAssessmentIssue>, Raised> {
    use TargetAssessmentIssue as Issue;
    if !Arc::ptr_eq(&product.source_verification, source_verification)
        || !Arc::ptr_eq(&product.request, request)
        || !_check_request(request)?
    {
        return Ok(vec![Issue::Roots]);
    }
    let (checked, report) = (&product.report_verification, &product.report);
    if !Arc::ptr_eq(&checked.report, report)
        || !Arc::ptr_eq(&checked.source_verification, source_verification)
        || !checked.verified()
        || !reports::verify_project_sql_requirement_report(ast, report, source_verification)?
            .verified()
    {
        return Ok(vec![Issue::Roots]);
    }
    if product.demands.len() != report.entries.len() {
        return Ok(vec![Issue::Structure]);
    }
    let expressions = _expressions(report);
    let mut seen_aspects = Vec::new();
    for (i, (demand, original)) in product.demands.iter().zip(&report.entries).enumerate() {
        if demand.position != i as i64 || !Arc::ptr_eq(&demand.entry, original) {
            return Ok(vec![Issue::Structure]);
        }
        let propositions: Vec<_> = demand
            .aspects
            .iter()
            .map(|a| a.proposition.clone())
            .collect();
        if !mapping::check_propositions(ast, original, &propositions, &expressions)? {
            return Ok(vec![Issue::Mapping]);
        }
        for (ordinal, aspect) in demand.aspects.iter().enumerate() {
            if aspect.position != seen_aspects.len() as i64
                || aspect.ordinal != ordinal as i64
                || !Arc::ptr_eq(&aspect.entry, original)
            {
                return Ok(vec![Issue::Structure]);
            }
            seen_aspects.push(aspect.clone());
        }
        if demand.posture != _posture(request.target.as_ref(), &demand.aspects) {
            return Ok(vec![Issue::Outcomes]);
        }
    }
    if !_same(&product.aspects, &seen_aspects) {
        return Ok(vec![Issue::Structure]);
    }
    let original_occurrences = _profile_occurrences(request);
    let profile_facts: Vec<Arc<CapabilityFact>> =
        original_occurrences.iter().map(|o| o.fact()).collect();
    let mut sharing: HashMap<(K, Arc<CapabilityKey>), &Arc<ProjectSQLTargetLookup>> =
        HashMap::new();
    let mut expected_queries: Vec<Arc<ProjectSQLTargetLookup>> = Vec::new();
    for aspect in &product.aspects {
        let (proposition, query) = (&aspect.proposition, &aspect.lookup);
        match (&proposition.key, &request.target, query) {
            (Some(key), Some(_), Some(query)) => {
                if !Arc::ptr_eq(&query.request, request)
                    || query.kind != proposition.kind
                    || query.key != *key
                {
                    return Ok(vec![Issue::Mapping]);
                }
                let share_key = (query.kind, query.key.clone());
                if let Some(shared) = sharing.get(&share_key) {
                    if !Arc::ptr_eq(shared, query) {
                        return Ok(vec![Issue::Mapping]);
                    }
                } else {
                    sharing.insert(share_key, query);
                    if query.position != expected_queries.len() as i64
                        || !Arc::ptr_eq(&query.key, key)
                    {
                        return Ok(vec![Issue::Mapping]);
                    }
                    expected_queries.push(query.clone());
                    if !_check_provider(query)
                        || !_same(&query.profile_occurrences, original_occurrences)
                    {
                        return Ok(vec![Issue::Evidence]);
                    }
                    let inputs = &query.inputs;
                    let provider = lookup_capability(
                        &query.key,
                        &inputs.facts,
                        inputs.domain_complete,
                        inputs.unknown_reason,
                    )?;
                    if !_lookup_matches(&query.provider_result, &provider)
                        || !_lookup_matches(
                            &query.profile_result,
                            &lookup_capability(&query.key, &profile_facts, false, None)?,
                        )
                    {
                        return Ok(vec![Issue::Evidence]);
                    }
                }
            }
            (Some(_), Some(_), None) => return Ok(vec![Issue::Mapping]),
            (_, _, Some(_)) => return Ok(vec![Issue::Mapping]),
            _ => {}
        }
        if !_check_outcomes(ast, aspect, request) {
            return Ok(vec![Issue::Outcomes]);
        }
    }
    if !_same(&product.lookups, &expected_queries) {
        return Ok(vec![Issue::Mapping]);
    }
    if !product
        .by_demand
        .keys()
        .map(Arc::as_ptr)
        .eq(report.entries.iter().map(|e| Arc::as_ptr(&e.r#ref)))
        || product.demands.iter().any(|d| {
            !product
                .by_demand
                .get(&d.entry.r#ref)
                .is_some_and(|value| Arc::ptr_eq(value, d))
        })
    {
        return Ok(vec![Issue::Indexes]);
    }
    let keys: Vec<_> = product.uses.keys().cloned().collect();
    if !_same(&keys, &product.lookups) {
        return Ok(vec![Issue::Indexes]);
    }
    for q in &product.lookups {
        let uses = product
            .uses
            .get(q)
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        if !_same(uses, &_using(&product.aspects, q)) {
            return Ok(vec![Issue::Indexes]);
        }
    }
    let summary = &product.summary;
    if (
        summary.demand_count,
        summary.aspect_count,
        summary.query_count,
    ) != (
        report.entries.len() as i64,
        product.aspects.len() as i64,
        product.lookups.len() as i64,
    ) {
        return Ok(vec![Issue::Summary]);
    }
    let complete = !product.demands.is_empty()
        && !product.aspects.is_empty()
        && request.issues.is_empty()
        && product.aspects.iter().all(|a| a.outcomes == [S::Satisfied]);
    let posture = match request.target {
        None => AssessmentPosture::NotAssessed,
        Some(_) if complete => AssessmentPosture::Satisfied,
        Some(_) => AssessmentPosture::Incomplete,
    };
    if summary.posture != posture
        || !Arc::ptr_eq(&summary.original_obligations, &report.summary)
        || summary.input_issues != request.issues
        || !_same(&summary.catalog_residuals, &request.catalog_residuals)
        || !_same(&summary.pending_realizations, &_residuals(&product.aspects))
    {
        return Ok(vec![Issue::Summary]);
    }
    if !summary.categories.keys().eq(S::ALL.iter())
        || S::ALL
            .iter()
            .any(|o| !_same(&summary.categories[o], &_with_outcome(&product.aspects, *o)))
    {
        return Ok(vec![Issue::Summary]);
    }
    Ok(vec![])
}

/// py: `_project/project_sql_plan_target_assessment.py:1043`
pub struct ProjectSQLTargetAssessmentVerification {
    pub assessment: Arc<ProjectSQLTargetAssessment>,
    pub source_verification: Arc<ProjectSQLPlanVerification>,
    pub request: Arc<ProjectSQLTargetRequest>,
    pub issues: Vec<TargetAssessmentIssue>,
}
impl PartialEq for ProjectSQLTargetAssessmentVerification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetAssessmentVerification {}
impl std::hash::Hash for ProjectSQLTargetAssessmentVerification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLTargetAssessmentVerification {
    /// py: line 1056
    pub fn verified(&self) -> bool {
        self.issues.is_empty()
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:1061`
/// With `__post_init__` (py line 1049): a caught exception is STRUCTURE.
pub fn verify_project_sql_target_assessment(
    ast: &Ast,
    assessment: &Arc<ProjectSQLTargetAssessment>,
    source_verification: &Arc<ProjectSQLPlanVerification>,
    request: &Arc<ProjectSQLTargetRequest>,
) -> Result<Arc<ProjectSQLTargetAssessmentVerification>, Raised> {
    let own = Arc::ptr_eq(&assessment.source_verification, source_verification)
        && Arc::ptr_eq(&assessment.request, request);
    let issues = reports::issues_once(
        own.then_some(&assessment.proven),
        "project_sql_plan_target_assessment._verify",
        || match _verify(ast, assessment, source_verification, request) {
            Err(raised) if caught(&raised) => Ok(vec![TargetAssessmentIssue::Structure]),
            checked => checked,
        },
    )?;
    Ok(Arc::new(ProjectSQLTargetAssessmentVerification {
        assessment: assessment.clone(),
        source_verification: source_verification.clone(),
        request: request.clone(),
        issues,
    }))
}

/// py: `_project/project_sql_plan_target_assessment.py:1069`
pub struct ProjectSQLTargetAssessmentInspection {
    pub verification: Arc<ProjectSQLTargetAssessmentVerification>,
    pub assessment: Arc<ProjectSQLTargetAssessment>,
}
impl PartialEq for ProjectSQLTargetAssessmentInspection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLTargetAssessmentInspection {}
impl std::hash::Hash for ProjectSQLTargetAssessmentInspection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLTargetAssessmentInspection {
    /// py: line 1082 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        verification: &Arc<ProjectSQLTargetAssessmentVerification>,
    ) -> Result<Self, Raised> {
        let valid = verification.verified()
            && match verify_project_sql_target_assessment(
                ast,
                &verification.assessment,
                &verification.source_verification,
                &verification.request,
            ) {
                Ok(current) => current.verified(),
                Err(raised) if caught(&raised) => false,
                Err(raised) => return Err(raised),
            };
        if !valid {
            return Err(Raised::value_error(
                "Target inspection requires an exact current VERIFIED assessment.",
            ));
        }
        Ok(Self {
            verification: verification.clone(),
            assessment: verification.assessment.clone(),
        })
    }
    /// py: line 1073
    pub fn portable(
        &self,
        ast: &Ast,
    ) -> Result<Arc<crate::_project::project_sql_plan_portable::ProjectSQLPlanPortable>, Raised>
    {
        crate::_project::project_sql_plan_portable::build_project_sql_plan_portable(
            ast,
            &self.verification.source_verification,
            None,
            None,
            Some(&self.verification),
        )
        .map_err(Raised::from)
    }
    /// py: line 1102
    pub fn summary(&self) -> &Arc<ProjectSQLTargetSummary> {
        &self.assessment.summary
    }
    /// py: line 1106
    pub fn target(&self) -> Option<&Arc<CapabilityProfileTarget>> {
        self.assessment.request.target.as_ref()
    }
    /// py: line 1110
    pub fn demands(&self) -> &[Arc<ProjectSQLTargetDemand>] {
        &self.assessment.demands
    }
    /// py: line 1114
    pub fn lookups(&self) -> &[Arc<ProjectSQLTargetLookup>] {
        &self.assessment.lookups
    }
    /// py: line 1117
    pub fn demand(&self, r#ref: &Ref) -> Result<&Arc<ProjectSQLTargetDemand>, Raised> {
        self.assessment
            .by_demand
            .get(r#ref)
            .ok_or_else(|| Raised::value_error("Target query requires an owned demand reference."))
    }
    /// py: line 1125
    pub fn aspect(
        &self,
        r#ref: &Ref,
        ordinal: i64,
    ) -> Result<&Arc<ProjectSQLTargetAspect>, Raised> {
        let demand = self.demand(r#ref)?;
        usize::try_from(ordinal)
            .ok()
            .and_then(|i| demand.aspects.get(i))
            .ok_or_else(|| Raised::value_error("Target query requires an owned aspect ordinal."))
    }
    /// py: line 1133
    pub fn lookup(
        &self,
        aspect: &Arc<ProjectSQLTargetAspect>,
    ) -> Result<Option<Arc<ProjectSQLTargetLookup>>, Raised> {
        let owned = usize::try_from(aspect.position)
            .ok()
            .and_then(|i| self.assessment.aspects.get(i))
            .is_some_and(|value| Arc::ptr_eq(value, aspect));
        if !owned {
            return Err(Raised::value_error(
                "Target query requires an owned aspect.",
            ));
        }
        Ok(aspect.lookup.clone())
    }
    /// py: line 1144
    pub fn uses(
        &self,
        lookup: &Arc<ProjectSQLTargetLookup>,
    ) -> Result<&[Arc<ProjectSQLTargetAspect>], Raised> {
        match self.assessment.uses.get(lookup) {
            Some(aspects) => Ok(aspects),
            None => Err(Raised::value_error(
                "Target query requires an owned lookup.",
            )),
        }
    }
    /// py: line 1154 (the outcome class check is the Rust type)
    pub fn for_outcome(&self, outcome: AspectOutcome) -> &[Arc<ProjectSQLTargetAspect>] {
        &self.summary().categories[&outcome]
    }
}

/// py: `_project/project_sql_plan_target_assessment.py:1161`
pub fn inspect_project_sql_target_assessment(
    ast: &Ast,
    checked: &Arc<ProjectSQLTargetAssessmentVerification>,
) -> Result<Arc<ProjectSQLTargetAssessmentInspection>, Raised> {
    Ok(Arc::new(ProjectSQLTargetAssessmentInspection::new(
        ast, checked,
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_requests_check() {
        let request = prepare_database_target_request("postgresql", "16").unwrap();
        assert_eq!(request.issues, [TargetInputIssue::ProfileMissing]);
        assert!(request.composition.is_none() && request.catalog_residuals.is_empty());
        assert!(_check_request(&request).unwrap());
        let empty = prepare_project_sql_target_request(None, None, &[], None).unwrap();
        assert!(empty.issues.is_empty() && _check_request(&empty).unwrap());
        let extension = CapabilityProfileTarget::new(
            CapabilityProfileTargetKind::Extension,
            "postgresql",
            "16",
            Some("ext"),
            Some("1"),
        )
        .unwrap();
        let refused =
            prepare_project_sql_target_request(Some(&Arc::new(extension)), None, &[], None);
        assert_eq!(
            refused.unwrap_err().message,
            "Target assessment requires an exact DATABASE target."
        );
        assert!(prepare_database_target_request("", "16").is_err());
    }
}
