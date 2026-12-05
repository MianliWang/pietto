//! Mirror of `pietto.execution._r2` (`src/pietto/execution/_r2.py`, 375 lines; Pietto 191f0eed).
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

/// py: `execution/_r2.py:22`
pub use pietto_exec::_project::project_public_r2_proposal::R2SourceInput;

use std::ops::ControlFlow;
use std::sync::Arc;

use crate::execution::_errors::{
    Raised, RequestRejected, failure, request_failure, workspace_failure,
};
use crate::execution::_query::{CompiledQuery, Template};
use crate::execution::_saved::{
    _checked_request, _limits, _named, _ran, _refuse, _registered, _request_parts, _schemas,
    SaveReply,
};
use crate::execution::_saved_read::{_int, _text};
use crate::execution::_workspace::_reply;
use crate::py::{Instance, Value};
use pietto_exec::_project::project_execution_template::{ExecutionBinding, ExecutionTemplate};
use pietto_exec::_project::project_public_r2_proposal::{
    check_live_refinement, prepare_live_refinement,
};
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_jobs::_project::project_job_extraction as extraction;
use pietto_jobs::_project::project_job_runtime::Trust;
use pietto_jobs::_project::project_job_store::{self as store, OperationResult};
use pietto_jobs::_project::project_job_workspace::{
    self as private_workspace, JobResult, Number, Workspace,
};
use pietto_jobs::_project::project_public_jobs as jobs;
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

/// py: `execution/_r2.py:26`: project a pre-workspace refusal without retaining private
/// context.
///
/// # Errors
/// The call's refusal, as `request_failure(preparing=True)`.
pub fn _request<T>(call: impl FnOnce() -> Result<T, PlanRaised>) -> Result<T, RequestRejected> {
    call().map_err(|error| RequestRejected::new(request_failure(&Raised::from(&error), true)))
}

/// `source_requirements` as pietto-exec's `retained_requirements` reads it, in forms it refuses
/// at the same step: a value that is not a `tuple` of the sources' length is one input too many
/// (PUBLIC_R2_SOURCE_CLOSURE), and an item that is not an `R2SourceInput` names no source at its
/// position (PUBLIC_R2_SOURCE_ORDER, after the earlier items' checks).
pub fn _inputs(source_requirements: &Value, artifact: &Artifact) -> Vec<R2SourceInput> {
    let blank = |namespace: &str, name: String| R2SourceInput {
        namespace: namespace.to_owned(),
        name,
        provider: String::new(),
        version: String::new(),
        revision: String::new(),
        registry_namespace: String::new(),
        registry_name: String::new(),
        definition: String::new(),
        token_columns: Vec::new(),
        role: String::new(),
        provider_guarantee: String::new(),
    };
    let sources = artifact.fields().sources();
    match source_requirements {
        Value::Tuple(items) if items.len() == sources.len() => (items.iter().zip(sources))
            .map(|(item, source)| match item {
                Value::Object(Instance::R2SourceInput(input)) => (**input).clone(),
                _ => blank(&source.namespace, format!("{}\0", source.name)),
            })
            .collect(),
        _ => (0..=sources.len())
            .map(|_| blank("", String::new()))
            .collect(),
    }
}

/// The checked query: `_checked_request` accepted a `CompiledQuery` with a live template.
fn _live(query: &Value) -> (&CompiledQuery, &Arc<ExecutionTemplate>) {
    let Value::Object(Instance::CompiledQuery(query)) = query else {
        unreachable!("_checked_request accepted a CompiledQuery")
    };
    let Template::Live(template) = &query._template else {
        unreachable!("_checked_request accepted a live template")
    };
    (query, template)
}

/// py: `execution/_r2.py:39`: rejoin caller-held public records to the live query before store
/// reads. The query is one `_checked_request` accepted (a live template with a compiled root).
///
/// # Errors
/// PIE-R1008 PUBLIC_R2_TRUST unless the three are the root's `str`s.
pub fn _recovery_trust(
    query: &CompiledQuery,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
) -> Result<(String, String, Vec<CompiledValue>), RequestRejected> {
    let Template::Live(template) = &query._template else {
        unreachable!("_checked_request accepted a live template")
    };
    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
        unreachable!("_checked_request accepted a compiled root")
    };
    let root = &artifact.request.verification.completed.root;
    let (Value::Str(pin), Value::Str(producer), Value::Str(compatibility)) =
        (expected_pin, accepted_producer, accepted_compatibility)
    else {
        return Err(_refuse("PIE-R1008", "PUBLIC_R2_TRUST"));
    };
    let Some(last) = root.accepted_compatibility.last() else {
        let error = Raised::new(("builtins", "IndexError"), "tuple index out of range");
        return Err(RequestRejected::new(request_failure(&error, true)));
    };
    if pin.as_str() != Some(&root.expected_pin)
        || producer.as_str() != Some(&root.accepted_producer)
        || !matches!(last, CompiledValue::Str(text) if compatibility.as_str() == Some(text))
    {
        return Err(_refuse("PIE-R1008", "PUBLIC_R2_TRUST"));
    }
    Ok((
        root.expected_pin.clone(),
        root.accepted_producer.clone(),
        root.accepted_compatibility.clone(),
    ))
}

/// py: `execution/_r2.py:53`: `project_public_jobs.register_generation`, line for line.
///
/// # Errors
/// The store's refusals.
pub fn _generation(
    workspace: &Arc<Workspace>,
    template: &ExecutionTemplate,
    binding: &Arc<ExecutionBinding>,
    route: &str,
    isolation: &str,
    operation: &str,
    job: Option<&str>,
) -> JobResult<(OperationResult, String, String)> {
    pietto_jobs::_project::project_public_jobs::register_generation(
        workspace, template, binding, route, isolation, operation, job,
    )
}

/// py: `execution/_r2.py:79`. The shell passes the Python defaults (`isolation="stable"`,
/// `values`, `job` and `parameters` `None`) and `supported_compatibility()`; `source_requirements` reaches pietto-exec's
/// refinement checks unchanged.
pub fn save_recoverable(
    workspace: &Value,
    query: &Value,
    source_requirements: &Value,
    operation: &Value,
    route: &Value,
    access: &Value,
    premise: &Value,
    limits: &Value,
    isolation: &Value,
    values: &Value,
    job: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<std::sync::Arc<crate::execution::_saved::SaveReply>, RequestRejected> {
    let (binding, supplied, private_access, private_limits, schemas, named) = _checked_request(
        workspace, query, operation, route, access, premise, limits, isolation, values, job, true,
        parameters, false, supported,
    )?;
    let binding = binding.expect("a request that is not restated binds");
    let (live, _) = _live(query);
    let (ws, template, job) = _request_parts(workspace, query, job);
    let inputs = _inputs(source_requirements, &template.artifact);
    // Held to the end of the call, as Python's `prepared` (the issued registry is weak).
    let prepared = _request(|| {
        prepare_live_refinement(&live._origin, template, live._main_emits, &binding, &inputs)
    })?;
    let named = _named(named.as_deref());
    let (template, actual_job, generation) = match _registered(
        ws,
        template,
        operation.text().unwrap_or_default(),
        route.text().unwrap_or_default(),
        isolation.text().unwrap_or_default(),
        job,
        &binding,
        &supplied,
        named.as_ref(),
        supported,
    )? {
        ControlFlow::Break(reply) => return Ok(Arc::new(reply)),
        ControlFlow::Continue(capture) => capture,
    };
    let ran = jobs::capture_recoverable(
        &ws.root,
        &ws.identity,
        &actual_job,
        &generation,
        Some(template),
        route.text().unwrap_or_default(),
        private_access,
        _schemas(&schemas),
        _limits(&private_limits),
        isolation.text().unwrap_or_default(),
        supplied,
        named,
        Some(inputs),
        Some(prepared),
        supported.to_vec(),
    );
    _ran(workspace, operation, actual_job, generation, ran)
}

/// py: `execution/_r2.py:214`. The shell passes the Python defaults (`isolation="stable"`,
/// `values` and `parameters` `None`) and `supported_compatibility()`.
pub fn recover(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    checkpoint: &Value,
    query: &Value,
    source_requirements: &Value,
    operation: &Value,
    route: &Value,
    access: &Value,
    premise: &Value,
    limits: &Value,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
    purpose: &Value,
    seconds: &Value,
    isolation: &Value,
    values: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<std::sync::Arc<crate::execution::_saved::SaveReply>, RequestRejected> {
    let refuse =
        |detail| RequestRejected::new(failure("PIE-R1002", Some(detail), None, None, None));
    // An empty or unprintable purpose never reaches the UTF-8 length (a lone surrogate is
    // unprintable, so `encode` cannot fail).
    if !matches!(purpose, Value::Str(text) if !text.is_empty()
        && text.code_points().all(pyvalue::unicode::is_printable)
        && text.as_surrogatepass_bytes().len() as i64 <= extraction::MAX_PURPOSE_BYTES)
    {
        return Err(refuse("ACCEPTANCE_PURPOSE"));
    }
    if !matches!(seconds, Value::Int(n) if n.decimal_unlimited().parse::<i64>()
        .is_ok_and(|n| (1..=extraction::MAX_ACCEPTANCE_SECONDS).contains(&n)))
    {
        return Err(refuse("ACCEPTANCE_BOUND"));
    }
    let (binding, supplied, private_access, private_limits, schemas, named) = _checked_request(
        workspace, query, operation, route, access, premise, limits, isolation, values, job, true,
        parameters, true, supported,
    )?;
    // A restatement with parameters that cannot bind has no live binding: its R2 checks run on
    // the template alone, and the saved binding refuses it (BINDING_VECTOR) in the workspace.
    let (live, template) = _live(query);
    let inputs = _inputs(source_requirements, &template.artifact);
    let prepared = _request(|| match &binding {
        None => {
            check_live_refinement(&live._origin, template, live._main_emits, &inputs).map(|()| None)
        }
        Some(binding) => {
            prepare_live_refinement(&live._origin, template, live._main_emits, binding, &inputs)
                .map(Some)
        }
    })?;
    let (pin, producer, compatibility) = _recovery_trust(
        live,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
    )?;
    let Value::Object(Instance::WorkspaceRef(ws)) = workspace else {
        unreachable!("_checked_request accepted a WorkspaceRef")
    };
    let (job, generation) = (_text(job), _text(generation));
    let checkpoint = (*checkpoint != Value::None).then(|| _text(checkpoint));
    let Value::Str(purpose) = purpose else {
        unreachable!("ACCEPTANCE_PURPOSE refused it")
    };
    let seconds = _int(seconds, 0);
    let named = _named(named.as_deref());
    let accepted = || -> Result<ControlFlow<SaveReply>, Box<Raised>> {
        let opened = private_workspace::open_workspace(&ws.root, &ws.identity, Number::Float(5.0))?;
        let body = || -> Result<ControlFlow<SaveReply>, Box<Raised>> {
            let request = extraction::continuation_replay_request(
                &opened,
                job,
                generation,
                checkpoint,
                &supplied,
                &pin,
                &producer,
                &compatibility,
                Some(&inputs),
                prepared.clone(),
                named.as_ref(),
                supported,
            )?;
            let previous = store::query_operation(
                &opened,
                operation.text().unwrap_or_default(),
                Some("begin_continuation"),
                Some(&request),
            )?;
            if let Some(previous) = previous {
                return Ok(ControlFlow::Break(SaveReply {
                    workspace: ws.identity.clone(),
                    operation: Some(Arc::new(_reply(&previous))),
                    job: Some(previous.job.clone()),
                    generation: Some(generation.to_owned()),
                    admission: None,
                    terminal: "REPLY_LOST_OR_PARTIAL".to_owned(),
                    settlement: None,
                    cleanup: None,
                }));
            }
            extraction::accept_recovery(
                &opened,
                job,
                generation,
                checkpoint,
                purpose,
                &supplied,
                &pin,
                &producer,
                &compatibility,
                seconds,
                Some(&inputs),
                prepared.clone(),
                named.as_ref(),
                supported,
            )?;
            Ok(ControlFlow::Continue(()))
        };
        let result = body();
        // `finally: opened.close()`: its failure replaces the body's outcome.
        opened.close()?;
        result
    };
    match accepted().map_err(|error| RequestRejected::new(workspace_failure(&error)))? {
        ControlFlow::Break(reply) => return Ok(Arc::new(reply)),
        ControlFlow::Continue(()) => {}
    }
    let trust = Trust {
        pin,
        producer,
        compatibility,
        supported: supported.to_vec(),
    };
    let ran = jobs::recover_recoverable(
        &ws.root,
        &ws.identity,
        job,
        generation,
        checkpoint.map(str::to_owned),
        Some(template.clone()),
        route.text().unwrap_or_default(),
        private_access,
        _schemas(&schemas),
        _limits(&private_limits),
        isolation.text().unwrap_or_default(),
        supplied,
        named,
        Some(trust),
        purpose.as_str().unwrap_or_default(),
        seconds,
        Some(inputs.clone()),
        prepared.clone(),
        operation.text().map(str::to_owned),
        supported.to_vec(),
    );
    _ran(
        workspace,
        operation,
        job.to_owned(),
        generation.to_owned(),
        ran,
    )
}
