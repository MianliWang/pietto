//! Mirror of `pietto._project.project_public_r2_proposal` (`src/pietto/_project/project_public_r2_proposal.py`, 125 lines; Pietto 191f0eed).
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

use std::sync::{Arc, Mutex, Weak};

use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_execution_source::{RetainedSourceRequirement, verify_requirement};
use crate::_project::project_execution_template::{ExecutionBinding, ExecutionTemplate};
use crate::_project::project_refinement::{
    _readable_first_page, LiveR2Witness, RefinedQuery, prepare_live_r2_refinement,
};
use crate::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_emit::_project::project_sql_emission_ast::query_units;
use pietto_emit::_project::project_sql_emission_rendering::mysql_reads_once_computed;

/// py: `_project/project_public_r2_proposal.py:22`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct R2SourceInput {
    pub namespace: String,
    pub name: String,
    pub provider: String,
    pub version: String,
    pub revision: String,
    pub registry_namespace: String,
    pub registry_name: String,
    pub definition: String,
    pub token_columns: Vec<String>,
    pub role: String,
    pub provider_guarantee: String,
}

/// py: `_project/project_public_r2_proposal.py:39`
pub struct LiveR2Preparation {
    pub refinement: Arc<RefinedQuery>,
    pub witness: Option<Arc<LiveR2Witness>>,
    pub template: Arc<ExecutionTemplate>,
}
impl std::fmt::Debug for LiveR2Preparation {
    /// Python's repr: every field is `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LiveR2Preparation()")
    }
}
impl PartialEq for LiveR2Preparation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for LiveR2Preparation {}
impl std::hash::Hash for LiveR2Preparation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_public_r2_proposal.py:45`
/// The preparations `prepare_live_refinement` issued and some caller still holds (Python's
/// `WeakSet`, membership by identity): a constructed or copied preparation is never in it.
pub static _LIVE_R2_PREPARATIONS: Mutex<Vec<Weak<LiveR2Preparation>>> = Mutex::new(Vec::new());

fn issued(preparation: &Arc<LiveR2Preparation>) -> bool {
    let issued = _LIVE_R2_PREPARATIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    (issued.iter()).any(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(preparation)))
}

/// py: `_project/project_public_r2_proposal.py:48`
/// Bind complete ordered caller declarations to this artifact's own sources.
///
/// # Errors
/// `ValueError` `PUBLIC_R2_SOURCE_CLOSURE`/`PUBLIC_R2_SOURCE_ORDER`, or `verify_requirement`'s
/// `SourceAdmissionError`.
pub fn retained_requirements(
    artifact: &Artifact,
    inputs: &[R2SourceInput],
) -> Result<Vec<Arc<RetainedSourceRequirement>>, Raised> {
    let fields = artifact.fields();
    let sources = fields.sources();
    if inputs.len() != sources.len() {
        return Err(Raised::new("ValueError", "PUBLIC_R2_SOURCE_CLOSURE"));
    }
    let mut requirements = Vec::new();
    for (supplied, source) in inputs.iter().zip(sources) {
        if (&supplied.namespace, &supplied.name) != (&source.namespace, &source.name) {
            return Err(Raised::new("ValueError", "PUBLIC_R2_SOURCE_ORDER"));
        }
        let requirement = Arc::new(RetainedSourceRequirement {
            source: source.clone(),
            provider: supplied.provider.clone(),
            version: supplied.version.clone(),
            revision: supplied.revision.clone(),
            registry_namespace: supplied.registry_namespace.clone(),
            registry_name: supplied.registry_name.clone(),
            definition: supplied.definition.clone(),
            token_columns: supplied.token_columns.clone(),
            role: supplied.role.clone(),
            provider_guarantee: supplied.provider_guarantee.clone(),
        });
        verify_requirement(Some(&requirement), sources, fields.family())
            .map_err(|e| Raised::new("SourceAdmissionError", &e.0))?;
        requirements.push(requirement);
    }
    Ok(requirements)
}

/// py: `_project/project_public_r2_proposal.py:77`
/// Fix the R2 tie policy without exposing a generic refinement-plan object. The query is lane
/// execution's `CompiledQuery`, passed as the three fields Python reads (as
/// `check_live_refinement`).
///
/// # Errors
/// `PUBLIC_R2_LIVE_QUERY`, `_prepare_for_template`'s, `_refuse_unqualified`'s, then, on MySQL,
/// `_readable_first_page`'s.
pub fn prepare_live_refinement(
    origin: &str,
    template: &Arc<ExecutionTemplate>,
    main_emits: Option<bool>,
    binding: &Arc<ExecutionBinding>,
    inputs: &[R2SourceInput],
) -> Result<Arc<LiveR2Preparation>, Raised> {
    if origin != "live" || !Arc::ptr_eq(template, &binding.template) {
        return Err(Raised::value_error("PUBLIC_R2_LIVE_QUERY"));
    }
    let prepared = _prepare_for_template(binding, inputs, template, false)?;
    _refuse_unqualified(&binding.artifact, main_emits)?;
    if binding.artifact.fields().family() == "mysql" {
        _readable_first_page(&prepared.refinement)?;
    }
    let mut issued = _LIVE_R2_PREPARATIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    issued.retain(|w| w.strong_count() > 0);
    issued.push(Arc::downgrade(&prepared));
    Ok(prepared)
}

/// py: `_project/project_public_r2_proposal.py:90`
/// The checks of `prepare_live_refinement` that read no bound value, in its order, for a
/// restatement that has no binding yet (recover). The query is lane execution's
/// `CompiledQuery` (a crate above this one), passed as the three fields Python reads:
/// `origin`, `_template` and `_main_emits`.
///
/// # Errors
/// `PUBLIC_R2_LIVE_QUERY`, `retained_requirements`', `check_live_r2_refinement`'s, then
/// `_refuse_unqualified`'s.
pub fn check_live_refinement(
    origin: &str,
    template: &crate::_project::project_execution_template::ExecutionTemplate,
    main_emits: Option<bool>,
    inputs: &[R2SourceInput],
) -> Result<(), Raised> {
    if origin != "live" {
        return Err(Raised::value_error("PUBLIC_R2_LIVE_QUERY"));
    }
    let requirements = retained_requirements(&template.artifact, inputs)?;
    crate::_project::project_refinement::check_live_r2_refinement(template, &requirements)?;
    _refuse_unqualified(&template.artifact, main_emits)
}

/// py: `_project/project_public_r2_proposal.py:100`
/// R2's last check on MySQL: no native qualification has run the refined statement of a form
/// that `main` refuses, one that the unreleased Phase77 opened (D77.67); compile_query recorded
/// whether `main` emits it (D77.68, the query's `_main_emits`). Nor does a page stand for a
/// relation that the statement reads twice and that only one computation gives the same rows.
///
/// # Errors
/// `PUBLIC_R2_UNQUALIFIED_FORM`.
pub fn _refuse_unqualified(artifact: &Artifact, main_emits: Option<bool>) -> Result<(), Raised> {
    let fields = artifact.fields();
    let once = || mysql_reads_once_computed(query_units(&fields.ast()), fields.rendered());
    if fields.family() == "mysql" && (main_emits != Some(true) || once()) {
        return Err(Raised::value_error("PUBLIC_R2_UNQUALIFIED_FORM"));
    }
    Ok(())
}

/// py: `_project/project_public_r2_proposal.py:108`
/// Rebind declarations only through one current live-template authority.
///
/// # Errors
/// `retained_requirements`' or `prepare_live_r2_refinement`'s.
pub fn _prepare_for_template(
    binding: &Arc<ExecutionBinding>,
    inputs: &[R2SourceInput],
    template: &Arc<ExecutionTemplate>,
    reanchor: bool,
) -> Result<Arc<LiveR2Preparation>, Raised> {
    let requirements = retained_requirements(&binding.artifact, inputs)?;
    let (refinement, witness) =
        prepare_live_r2_refinement(template, binding, &requirements, reanchor)?;
    Ok(Arc::new(LiveR2Preparation {
        refinement,
        witness,
        template: template.clone(),
    }))
}

/// py: `_project/project_public_r2_proposal.py:118`
/// Rebind only an authority issued by the public live-query entry (`None` or any other value
/// is Python's `type(authority) is not LiveR2Preparation`).
///
/// # Errors
/// `PUBLIC_R2_AUTHORITY`, then `_prepare_for_template`'s.
pub fn prepare_refinement_for_binding(
    binding: &Arc<ExecutionBinding>,
    inputs: &[R2SourceInput],
    authority: Option<&Arc<LiveR2Preparation>>,
    reanchor: bool,
) -> Result<Arc<LiveR2Preparation>, Raised> {
    let Some(authority) = authority.filter(|a| issued(a)) else {
        return Err(Raised::value_error("PUBLIC_R2_AUTHORITY"));
    };
    _prepare_for_template(binding, inputs, &authority.template, reanchor)
}
