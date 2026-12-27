//! Shared stand-ins of the differential tests.

use pietto_compiled::ports::ExecArtifactPort;

pub mod recorded_reliances;

/// `pietto-exec`'s port for the ported `identifier` law (its own test covers it there).
pub struct Exec;
impl ExecArtifactPort for Exec {
    type BindingError = ();
    type CompiledGuardedArtifact = ();
    type CompiledPendingGuardScope = ();
    type GuardedArtifact = ();
    type GuardedPreparation = ();
    type RefinedQuery = ();
    /// `inspect_project_sql_emission(artifact).columns`: `units[-1].columns` of the artifact
    /// (exec's and emit's own tests cover the inspection).
    fn inspect(
        &self,
        artifact: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        _: Option<&()>,
    ) -> Result<Vec<String>, ()> {
        Ok(pietto_compiled::_project::project_compiled_build::view_labels(artifact))
    }
    fn identifier(&self, value: &str, family: &str) -> Result<String, String> {
        let long = match family {
            "postgres" => value.len() > 63,
            "mysql" => value.chars().count() > 64,
            _ => true,
        };
        if long || value.is_empty() || value.contains('\0') {
            return Err("SOURCE_IDENTIFIER".into());
        }
        let quote = if family == "postgres" { "\"" } else { "`" };
        Ok(format!(
            "{quote}{}{quote}",
            value.replace(quote, &quote.repeat(2))
        ))
    }
    fn verify_scope(
        &self,
        _: &std::sync::Arc<
            pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission,
        >,
        _: &[std::sync::Arc<pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch>],
        _: &[std::sync::Arc<pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch>],
    ) -> Result<(), pietto_plan::_project::project_sql_plan::Raised> {
        unreachable!("not a description law")
    }
    fn verify_refinement(
        &self,
        _: &(),
        _: &pietto_emit::_project::project_sql_emission::EmissionArtifactBase,
        _: Option<&()>,
    ) -> Result<pietto_compiled::ports::Refinement, pietto_plan::_project::project_sql_plan::Raised>
    {
        unreachable!("not a description law")
    }
}
