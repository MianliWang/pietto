//! Mirror of `pietto.execution._retirement` (`src/pietto/execution/_retirement.py`, 86 lines; Pietto 191f0eed).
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

use std::sync::Arc;

use crate::execution::_errors::{Raised, RequestRejected, failure, workspace_failure};
use crate::execution::_workspace::{_reply, OperationReply};
use crate::py::{Instance, Value};
use pietto_jobs::_project::project_job_collection as collection;
use pietto_jobs::_project::project_job_runtime as runtime;
use pietto_jobs::_project::project_job_store as store;
use pietto_jobs::_project::project_job_workspace::{self as private, JobError, Number};
use pietto_jobs::_project::project_public_jobs as jobs;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

/// py: `execution/_retirement.py:17`: retire one caller-owned unpublished generation (its
/// implicit latest-checkpoint root only). A recorded incompatible job is refused before a
/// coordinator opens. `supported` is the composition root's `supported_compatibility()`.
pub fn retire_generation(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    operation: &Value,
    supported: &[CompiledValue],
) -> Result<Arc<OperationReply>, RequestRejected> {
    let refuse = |code, detail| RequestRejected::new(failure(code, Some(detail), None, None, None));
    let Value::Object(Instance::WorkspaceRef(workspace)) = workspace else {
        return Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_REFERENCE"));
    };
    for (value, prefix, missing, invalid) in [
        (job, "job", "PUBLIC_JOB_REQUIRED", "PUBLIC_JOB_TYPE"),
        (
            generation,
            "gen",
            "PUBLIC_GENERATION_REQUIRED",
            "PUBLIC_GENERATION_TYPE",
        ),
        (
            operation,
            "op",
            "PUBLIC_OPERATION_REQUIRED",
            "PUBLIC_OPERATION_TYPE",
        ),
    ] {
        if *value == Value::None {
            return Err(refuse("PIE-R1001", missing));
        }
        if !value.valid_identity(prefix) {
            return Err(refuse("PIE-R1002", invalid));
        }
    }
    // Each is a valid identity: a str without a lone surrogate.
    let (job, generation, operation) = (
        job.text().unwrap_or_default(),
        generation.text().unwrap_or_default(),
        operation.text().unwrap_or_default(),
    );
    let (root, identity) = (workspace.root.as_str(), workspace.identity.as_str());
    let open = || private::open_workspace(root, identity, Number::Float(5.0)).map(Arc::new);
    let retired = || -> Result<OperationReply, Box<Raised>> {
        let opened = open()?;
        let checked = (|| {
            let record = store::job_record(&opened, job)?;
            if record.compatibility != supported {
                return Err(JobError::store("JOB_COMPATIBILITY"));
            }
            if !record
                .generations
                .iter()
                .any(|item| item.identity == generation)
            {
                return Err(JobError::store("GENERATION_UNKNOWN"));
            }
            Ok(())
        })();
        opened.close()?; // `finally`: its failure replaces the check's
        checked?;
        let (budget, available_operations) = jobs::runtime_capacity(root, identity)?;
        let policy = jobs::policy_for(budget, available_operations);
        let coordinator = runtime::open_runtime(root, identity, &policy, Number::Float(5.0))?;
        let reply = (|| -> Result<OperationReply, Box<Raised>> {
            while !coordinator.reconcile()?.is_empty() {}
            let opened = open()?;
            let reply = (|| -> Result<OperationReply, Box<Raised>> {
                let publisher = store::claim_publisher(&opened, job, &store::new_operation())?;
                let retired = collection::retire_generation(&publisher, generation, operation);
                publisher.close()?;
                Ok(_reply(&retired?))
            })();
            opened.close()?;
            reply
        })();
        if !coordinator.close(60.0).unjoined.is_empty() {
            return Err(JobError::store("RUNTIME_CLOSE_UNJOINED").into());
        }
        reply
    };
    retired()
        .map(Arc::new)
        .map_err(|error| RequestRejected::new(workspace_failure(&error)))
}
