//! Mirror of `pietto._project.project_guard_preparation` (`src/pietto/_project/project_guard_preparation.py`, 343 lines; Pietto 191f0eed).
//!
//! Private pending SQL structure; it is never unconditional execution authority. Python's `is` of
//! two tuples built from one (a scope's `obligations` and `enforcement` against the request's) is
//! the same items in the same order here (`same_items`): a Rust `Vec` clone has no identity.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::Diagnostic;
use pietto_emit::_project::project_sql_emission::{
    CompiledEmissionArtifact, CompiledEmissionArtifactBase, EmissionArtifact, EmissionArtifactBase,
    EmissionArtifactMethods, realize_project_sql,
};
use pietto_emit::_project::project_sql_emission_ast::{
    build_row_requirements, emission_blockers, query_units, realize_rows, row_parameter_leaves,
};
use pietto_emit::_project::project_sql_emission_contract::{
    Blocker, BlockerSubject, CompiledPreparedEmission, Preparation, PreparedEmission,
    prepare_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_inspection::{InspectionColumn, last_columns};
use pietto_emit::_project::project_sql_emission_rendering::{render_join_sql, render_row_sql};
use pietto_emit::_project::project_sql_emission_verification::{
    _verify_base_structure, prepared_current,
};
use pietto_plan::_project::project_sql_plan::{CompiledSQLSingleMatch, ProjectSQLPlanRef, Raised};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLSingleMatch;
use pietto_plan::_project::project_sql_plan_requirements::ProjectSQLSingleMatchReport;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_project_base::_project::project_compiled_schema::{Address, SchemaError, Value};
use pietto_project_base::_project::project_verification_scope::{Subject, entry, once};
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchState, ProjectSingleMatchUnit,
};

use crate::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PendingGuardScopeOrCompiledPendingGuardScope as Scope,
    PreparedEmissionOrCompiledPreparedEmission as Request,
};

/// py: `_project/project_guard_preparation.py:39` (a `ValueError`). `class` is
/// `GuardPreparationError`, or the class of another raise that leaves a step here unchanged
/// (`prepared_current`'s, a renderer's `SQLSizeLimit`, a compiled plan's `CompiledError`).
#[derive(Debug, Clone)]
pub struct GuardPreparationError {
    pub class: &'static str,
    pub category: String,
    pub blockers: Vec<Arc<Blocker>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
impl GuardPreparationError {
    pub const CLASS: &'static str = "GuardPreparationError";

    /// py: line 40
    pub fn new(
        category: &str,
        blockers: Vec<Arc<Blocker>>,
        diagnostics: Vec<Arc<Diagnostic>>,
    ) -> Self {
        Self {
            class: Self::CLASS,
            category: category.to_owned(),
            blockers,
            diagnostics,
        }
    }
}
impl From<Raised> for GuardPreparationError {
    fn from(raised: Raised) -> Self {
        Self {
            class: raised.class,
            category: raised.message,
            blockers: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}
impl From<SchemaError> for GuardPreparationError {
    fn from(error: SchemaError) -> Self {
        match error {
            SchemaError::Compiled(error) => Raised::new("CompiledError", &error.0),
            SchemaError::Python(class) => Raised::new(class, ""),
            SchemaError::Raised(class, message) => Raised::new(class, message),
        }
        .into()
    }
}
impl From<GuardPreparationError> for Raised {
    fn from(error: GuardPreparationError) -> Self {
        Raised::new(error.class, &error.category)
    }
}

/// `raise GuardPreparationError(category)`.
pub(crate) fn refused(category: &str) -> GuardPreparationError {
    GuardPreparationError::new(category, Vec::new(), Vec::new())
}

type Guarded<T> = Result<T, GuardPreparationError>;

/// py: `_project/project_guard_preparation.py:47`. Python's `_accepted` copy (a guard against
/// `object.__setattr__` on the request) has no Rust counterpart: the request's fields are immutable.
pub struct PendingGuardScope {
    pub request: Arc<PreparedEmission>,
    pub obligations: Vec<Arc<ProjectSQLSingleMatch>>,
    pub enforcement: Vec<Arc<ProjectSQLSingleMatchReport>>,
}
impl PartialEq for PendingGuardScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PendingGuardScope {}
impl std::hash::Hash for PendingGuardScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// The scope as emission verification's `guarded` (emit's `GuardPort`), over its own `Arc`.
struct Port<'a>(&'a Arc<PendingGuardScope>);
impl pietto_emit::ports::GuardPort for Port<'_> {
    fn structural_blockers(
        &self,
        ast: &Ast,
        request: &Arc<PreparedEmission>,
    ) -> Result<Vec<Arc<Blocker>>, String> {
        structural_blockers(ast, self.0, request).map_err(|error| error.category)
    }
}

/// py: `_project/project_guard_preparation.py:55`
/// Distinct private carrier; old exact-type artifact consumers reject it. `base` holds the
/// `EmissionArtifact` fields it inherits.
pub struct GuardedArtifact {
    pub base: EmissionArtifactBase,
    pub guard_scope: Arc<PendingGuardScope>,
}
impl PartialEq for GuardedArtifact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardedArtifact {}
impl std::hash::Hash for GuardedArtifact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl EmissionArtifact for GuardedArtifact {}
impl EmissionArtifactMethods for GuardedArtifact {
    /// py: line 60
    fn __repr__(&self) -> String {
        "GuardedArtifact(pending_runtime_applicability=True)".to_owned()
    }
    fn rendered(&self) -> &Arc<pietto_emit::_project::project_sql_emission_rendering::RenderedSQL> {
        &self.base.rendered
    }
    fn fields(&self) -> Option<&EmissionArtifactBase> {
        Some(&self.base)
    }
}

/// py: `_project/project_guard_preparation.py:65`
pub struct CompiledPendingGuardScope {
    pub request: Arc<CompiledPreparedEmission>,
    pub obligations: Vec<Arc<CompiledSQLSingleMatch>>,
    pub enforcement: Vec<Arc<CompiledSQLSingleMatch>>,
}
impl std::fmt::Debug for CompiledPendingGuardScope {
    /// The dataclass repr: every field is `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CompiledPendingGuardScope()")
    }
}
impl PartialEq for CompiledPendingGuardScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledPendingGuardScope {}
impl std::hash::Hash for CompiledPendingGuardScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_preparation.py:72`
/// `base` holds the `CompiledEmissionArtifact` fields it inherits.
pub struct CompiledGuardedArtifact {
    pub base: Arc<CompiledEmissionArtifactBase>,
    pub guard_scope: Arc<CompiledPendingGuardScope>,
}
impl PartialEq for CompiledGuardedArtifact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledGuardedArtifact {}
impl std::hash::Hash for CompiledGuardedArtifact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledEmissionArtifact for CompiledGuardedArtifact {
    /// py: line 75
    fn __repr__(&self) -> String {
        "CompiledGuardedArtifact(pending_runtime_applicability=True)".to_owned()
    }
}

/// py: `_project/project_guard_preparation.py:80`
pub struct GuardedPreparation {
    pub scope: Scope,
    pub artifact: Artifact,
}
impl PartialEq for GuardedPreparation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardedPreparation {}
impl std::hash::Hash for GuardedPreparation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `a is b` of two tuples built from one: the same items, in order.
fn same_items<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y))
}

/// `b.subject is subject` of an emission blocker: a blocker keeps its plan ref's kind and position
/// (`problem`), which name one ref of the plan.
fn same_subject(subject: &BlockerSubject, entry: &ProjectSQLPlanRef) -> bool {
    matches!(subject, BlockerSubject::Positioned { kind, position }
        if kind == entry.kind.value() && *position == entry.position)
}

fn scope_subject(scope: &Scope) -> Subject {
    match scope {
        Scope::PendingGuardScope(scope) => scope.clone(),
        Scope::CompiledPendingGuardScope(scope) => scope.clone(),
    }
}

fn request_subject(request: &Request) -> Subject {
    match request {
        Request::PreparedEmission(request) => request.clone(),
        Request::CompiledPreparedEmission(request) => request.clone(),
    }
}

/// py: `_project/project_guard_preparation.py:85`; `ast` is a live request's arena (a compiled
/// request reads none).
pub fn _verify_scope(ast: &Ast, scope: &Scope, request: &Request) -> Guarded<()> {
    let root = || refused("GUARD_PREPARATION_ROOT");
    let denominator = || refused("GUARD_ENFORCEMENT_DENOMINATOR");
    if let Scope::CompiledPendingGuardScope(scope) = scope {
        use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
        let Request::CompiledPreparedEmission(request) = request else {
            return Err(root());
        };
        if !Arc::ptr_eq(&scope.request, request) {
            return Err(root());
        }
        let plan = &request.verification.plan;
        verify_compiled_sql_plan(&pietto_emit::ports::CompletionPortImpl, plan)?;
        let policy = (request.verification.completed.root.records)
            .get(&Address::new("policy", 0))
            .ok_or(SchemaError::Python("KeyError"))?;
        if !same_items(&scope.obligations, &plan.single_matches)
            || !matches!(policy.get("guarded")?, Value::Bool(true))
        {
            return Err(root());
        }
        let expected: Vec<_> = (scope.obligations.iter())
            .filter(|o| o.downstream_enforcement_required)
            .cloned()
            .collect();
        if !same_items(&scope.enforcement, &expected) {
            return Err(denominator());
        }
        return Ok(());
    }
    let (Scope::PendingGuardScope(scope), Request::PreparedEmission(request)) = (scope, request)
    else {
        return Err(root());
    };
    if !Arc::ptr_eq(&scope.request, request)
        || !prepared_current(ast, request)?
        || !same_items(&scope.obligations, &request.plan()?.single_matches)
        || !same_items(
            &scope.enforcement,
            &request.report.report.summary.enforcement_required,
        )
    {
        return Err(root());
    }
    for obligation in &scope.obligations {
        if obligation.assessment.state == ProjectSingleMatchState::Invalid
            || obligation.request.unit != ProjectSingleMatchUnit::ActualMatchedBagOccurrence
            || obligation.joins.is_empty()
            || obligation.joins.len() != obligation.input_pairs.len()
        {
            return Err(refused("GUARD_OBLIGATION_KIND"));
        }
    }
    let expected: Vec<_> = (scope.obligations.iter())
        .filter(|item| item.downstream_enforcement_required)
        .collect();
    if expected.len() != scope.enforcement.len()
        || scope
            .enforcement
            .iter()
            .zip(expected)
            .any(|(record, original)| {
                !Arc::ptr_eq(&record.original, original)
                    || !record.enforcement_required
                    || record.state != ProjectSingleMatchState::LegalUnproved
            })
    {
        return Err(denominator());
    }
    Ok(())
}

/// py: `_project/project_guard_preparation.py:150`
/// The complete scope check; repeated checks of these exact objects inside one top-level call rely
/// on the completed one.
pub fn verify_scope(ast: &Ast, scope: &Scope, request: &Request) -> Guarded<()> {
    once(
        "project_guard_preparation._verify_scope",
        &[scope_subject(scope), request_subject(request)],
        || _verify_scope(ast, scope, request),
    )
}

/// py: `_project/project_guard_preparation.py:155`
/// Only this exact pending inventory is deferred, in its original order.
pub fn structural_blockers(
    ast: &Ast,
    scope: &Arc<PendingGuardScope>,
    request: &Arc<PreparedEmission>,
) -> Guarded<Vec<Arc<Blocker>>> {
    let (held, asked) = (
        Scope::PendingGuardScope(scope.clone()),
        Request::PreparedEmission(request.clone()),
    );
    verify_scope(ast, &held, &asked)?;
    // emission_blockers' own `verify_scope(_guarded, request)`: its refusal ends this call.
    let failed = std::cell::RefCell::new(None);
    let check = |_: &PreparedEmission| {
        if let Err(error) = verify_scope(ast, &held, &asked) {
            failed.borrow_mut().get_or_insert(error);
        }
    };
    let blockers = emission_blockers(ast, request, Some(&check));
    if let Some(error) = failed.into_inner() {
        return Err(error);
    }
    let pending: Vec<Arc<Blocker>> = (blockers.iter())
        .filter(|b| b.code == "PIE-B1006" && b.detail == "requirement_enforcement_missing")
        .cloned()
        .collect();
    if pending.len() != scope.enforcement.len()
        || (pending.iter().zip(&scope.enforcement))
            .any(|(b, obligation)| !same_subject(&b.subject, &obligation.entry.subject))
    {
        return Err(refused("GUARD_BLOCKER_DENOMINATOR"));
    }
    Ok(blockers
        .into_iter()
        .filter(|b| !pending.iter().any(|p| Arc::ptr_eq(b, p)))
        .collect())
}

/// py: `_project/project_guard_preparation.py:172`
pub fn prepare_guarded(
    ast: &Arc<Ast>,
    verification: &Arc<ProjectSQLPlanVerification>,
    contract_bytes: &[u8],
    target_request: Option<
        Arc<pietto_plan::_project::project_sql_plan_target_assessment::ProjectSQLTargetRequest>,
    >,
    scalar_meaning: Option<Arc<pietto_emit::_project::project_scalar_meaning::ScalarMeaningBundle>>,
) -> Guarded<Arc<GuardedPreparation>> {
    let request = prepare_project_sql_emission(
        ast,
        verification,
        contract_bytes,
        target_request,
        scalar_meaning,
        false,
    );
    match request {
        Preparation::Failure(request) => Err(GuardPreparationError::new(
            "GUARD_PREPARATION_INPUT",
            request.blockers.clone(),
            request.diagnostics.clone(),
        )),
        Preparation::Prepared(request) => prepare_guarded_request(ast, &request),
    }
}

/// py: `_project/project_guard_preparation.py:190`
pub fn prepare_guarded_request(
    ast: &Arc<Ast>,
    request: &Arc<PreparedEmission>,
) -> Guarded<Arc<GuardedPreparation>> {
    use pietto_emit::py::SQLRowQueryOrCompiledSQLQuery as R;
    use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let blocked = |blockers: Vec<Arc<Blocker>>, diagnostics: Vec<Arc<Diagnostic>>| {
        GuardPreparationError::new("GUARD_PREPARATION_BLOCKED", blockers, diagnostics)
    };
    if !prepared_current(ast, request)? {
        return Err(refused("GUARD_PREPARATION_ROOT"));
    }
    let plan = request.plan()?;
    let scope = Arc::new(PendingGuardScope {
        request: request.clone(),
        obligations: plan.single_matches.clone(),
        enforcement: request.report.report.summary.enforcement_required.clone(),
    });
    let blockers = structural_blockers(ast, &scope, request)?;
    if !blockers.is_empty() {
        let diagnostics = request.verification.completed.diagnostics.clone();
        return Err(blocked(blockers, diagnostics));
    }
    let artifact = if scope.enforcement.is_empty() {
        let result = realize_project_sql(ast, request);
        match (&result.artifact, result.status.as_str()) {
            (Some(artifact), "VERIFIED") => Artifact::EmissionArtifact(artifact.clone()),
            _ => return Err(blocked(result.blockers.clone(), Vec::new())),
        }
    } else {
        // Reuse the original typed realization and renderers. No request is removed, semantic
        // root cloned, or VERIFIED outcome manufactured.
        // Test seam (feature `forge-hooks`): `monkeypatch.setattr(module, "realize_rows", ...)`.
        #[cfg(feature = "forge-hooks")]
        let realize_rows = pietto_emit::_project::forge_hooks::hook::<
            fn(
                &Ast,
                &Arc<PreparedEmission>,
            ) -> pietto_emit::_project::project_sql_emission_ast::Realized,
        >("project_guard_preparation.realize_rows")
        .unwrap_or(realize_rows);
        let realized = realize_rows(ast, request);
        let query = match realized.query() {
            Some(query) if realized.fieldless().is_empty() => query,
            _ => {
                let problems = realized.problems();
                let blockers = if problems.is_empty() {
                    realized.fieldless()
                } else {
                    problems
                };
                return Err(blocked(blockers.to_vec(), Vec::new()));
            }
        };
        let rendered = match &query {
            Q::SQLJoinQuery(join) => render_join_sql(ast, join),
            Q::SQLRowQuery(row) => render_row_sql(ast, &R::SQLRowQuery(row.clone())),
            Q::SQLSelect(_) | Q::CompiledSQLQuery(_) => {
                unreachable!("realize_rows gives a row or JOIN query")
            }
        }?;
        let (original, generated) = build_row_requirements(ast, request, &query);
        let uses = (row_parameter_leaves(query_units(&query)).iter())
            .map(|leaf| leaf.r#use().clone())
            .collect();
        Artifact::GuardedArtifact(Arc::new(GuardedArtifact {
            base: EmissionArtifactBase {
                arena: ast.clone(),
                request: request.clone(),
                ast: query,
                rendered,
                original_requirements: original,
                generated_requirements: generated,
                fixed_values: plan.fixed_envelope.values.clone(),
                parameter_uses: uses,
                proven: Default::default(),
            },
            guard_scope: scope.clone(),
        }))
    };
    let preparation = Arc::new(GuardedPreparation {
        scope: Scope::PendingGuardScope(scope),
        artifact,
    });
    verify_preparation(&preparation)?;
    Ok(preparation)
}

/// py: `_project/project_guard_preparation.py:246`
pub fn _verify_preparation(preparation: &GuardedPreparation) -> Guarded<()> {
    let root = || refused("GUARD_PREPARATION_ROOT");
    let scope = match &preparation.scope {
        Scope::CompiledPendingGuardScope(scope) => {
            let Artifact::CompiledGuardedArtifact(artifact) = &preparation.artifact else {
                return Err(root());
            };
            if !Arc::ptr_eq(&artifact.guard_scope, scope) {
                return Err(root());
            }
            let request = Request::CompiledPreparedEmission(artifact.base.request.clone());
            verify_scope(&Ast::default(), &preparation.scope, &request)?;
            let guard = (
                &scope.obligations[..],
                &scope.enforcement[..],
                &crate::ports::ExecArtifactPortImpl,
            );
            pietto_compiled::_project::project_compiled_verification::verify_compiled_emission(
                &artifact.base,
                &artifact.base.request,
                Some(guard),
            )?;
            return Ok(());
        }
        Scope::PendingGuardScope(scope) => scope,
    };
    let base = match &preparation.artifact {
        Artifact::EmissionArtifact(artifact) => artifact.base().ok_or_else(root)?,
        Artifact::GuardedArtifact(artifact) if Arc::ptr_eq(&artifact.guard_scope, scope) => {
            &artifact.base
        }
        _ => return Err(root()),
    };
    if !Arc::ptr_eq(&base.request, &scope.request) {
        return Err(root());
    }
    if !structural_blockers(&base.arena, scope, &base.request)?.is_empty() {
        return Err(refused("GUARD_PREPARATION_BLOCKED"));
    }
    if !_verify_base_structure(Some(base), &base.request, Some(&Port(scope))).is_empty() {
        return Err(refused("GUARD_PREPARATION_STRUCTURE"));
    }
    Ok(())
}

/// py: `_project/project_guard_preparation.py:280`
/// The complete preparation check; repeated checks of these exact objects inside one top-level
/// call rely on the completed one. (Python returns `preparation.scope.obligations`; a caller reads
/// them from the scope.)
pub fn verify_preparation(preparation: &Arc<GuardedPreparation>) -> Guarded<()> {
    let subject: Subject = preparation.clone();
    once(
        "project_guard_preparation._verify_preparation",
        &[subject],
        || _verify_preparation(preparation),
    )
}

/// py: `_project/project_guard_preparation.py:287`
pub struct PendingInspection {
    pub preparation: Arc<GuardedPreparation>,
    pub request: Request,
    pub columns: Vec<InspectionColumn>,
}
impl PartialEq for PendingInspection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PendingInspection {}
impl std::hash::Hash for PendingInspection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_preparation.py:293`
pub fn inspect_pending(
    preparation: &Arc<GuardedPreparation>,
    artifact: &Artifact,
) -> Guarded<Arc<PendingInspection>> {
    use crate::py::ArtifactFields;
    use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    verify_preparation(preparation)?;
    if !preparation.artifact.same(artifact) {
        return Err(refused("GUARD_PREPARATION_ARTIFACT"));
    }
    let columns = match artifact.fields() {
        ArtifactFields::Project(a) => last_columns(&a.ast),
        ArtifactFields::Compiled(a) => last_columns(&Q::CompiledSQLQuery(a.ast.clone())),
    };
    Ok(Arc::new(PendingInspection {
        preparation: preparation.clone(),
        request: artifact.request(),
        columns,
    }))
}

/// py: `_project/project_guard_preparation.py:303`
/// The general output of a guarded preparation: structural correspondence, never SQL execution
/// permission.
pub fn prepare_guarded_output(
    preparation: &Arc<GuardedPreparation>,
    binding: Option<Arc<crate::_project::project_execution_template::ExecutionBinding>>,
) -> Result<
    Arc<pietto_results::_project::project_result_output::GeneralOutput>,
    pietto_results::_project::project_result_contract::Raise,
> {
    use pietto_results::_project::project_result_contract::Raise;
    use pietto_results::_project::project_result_output::{_prepare_output, Upward};
    entry(|| {
        verify_preparation(preparation).map_err(|error| Raise::Other(error.into()))?;
        _prepare_output(
            &preparation.artifact.held(),
            binding.map(|binding| binding as Upward),
            Some(preparation.clone() as Upward),
        )
    })
}

/// py: `_project/project_guard_preparation.py:311`
pub fn prepare_guarded_template(
    preparation: &Arc<GuardedPreparation>,
) -> Result<Arc<crate::_project::project_execution_template::ExecutionTemplate>, Raised> {
    use crate::_project::project_execution_binding_verification as check;
    use crate::_project::project_execution_template::{
        ExecutionTemplate, template_parameters, template_slots,
    };
    entry(|| {
        verify_preparation(preparation)?;
        let artifact = &preparation.artifact;
        let slots = template_slots(artifact)?;
        let header = template_parameters(artifact)?;
        let template = Arc::new(ExecutionTemplate {
            artifact: artifact.clone(),
            _state: check::template_state(artifact, &slots, Some(preparation), &header)?,
            slots,
            guarded: Some(preparation.clone()),
            parameters: header,
            also_read: Vec::new(),
            rule_reads: Vec::new(),
        });
        check::verify_template(&template)?;
        Ok(template)
    })
}

/// py: `_project/project_guard_preparation.py:338`
pub fn prepare_compiled_guarded(artifact: &Artifact) -> Guarded<Arc<GuardedPreparation>> {
    entry(|| {
        let Artifact::CompiledGuardedArtifact(guarded) = artifact else {
            return Err(refused("GUARD_PREPARATION_ROOT"));
        };
        let preparation = Arc::new(GuardedPreparation {
            scope: Scope::CompiledPendingGuardScope(guarded.guard_scope.clone()),
            artifact: artifact.clone(),
        });
        verify_preparation(&preparation)?;
        Ok(preparation)
    })
}
