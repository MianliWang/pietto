//! Mirror of `pietto.execution._publication` (`src/pietto/execution/_publication.py`, 220 lines; Pietto 191f0eed).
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

use pietto_jobs::_project::project_job_capture as capture;
use pietto_jobs::_project::project_job_publication as private;
use pietto_jobs::_project::project_job_store as store;
use pietto_jobs::_project::project_job_workspace::{self as job_workspace, JobResult, Number};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;
use pyvalue::json::Value as Json;

use crate::execution::_errors::{RequestRejected, failure};
use crate::execution::_saved_read::{_int, _text};
use crate::execution::_workspace::_reply;
use crate::py::{Instance, Value};

// py: `execution/_publication.py:19`: `_RECORD` is `crate::execution::_query::_record`.

/// py: `execution/_publication.py:23`
#[derive(Debug, Clone, PartialEq)]
pub struct PublicationReply {
    pub workspace: String,
    pub operation: Option<std::sync::Arc<crate::execution::_workspace::OperationReply>>,
    pub job: Option<String>,
    pub generation: Option<String>,
    pub checkpoint: Option<String>,
    pub closing: Option<String>,
    pub extent: Option<i64>,
    pub retention: Option<String>,
    pub terminal: String,
}

/// py: `execution/_publication.py:37`
pub fn _required(value: &Value, detail: &str) -> Result<(), RequestRejected> {
    if *value == Value::None {
        return Err(RequestRejected::new(failure(
            "PIE-R1001",
            Some(detail),
            None,
            None,
            None,
        )));
    }
    Ok(())
}

/// py: `execution/_publication.py:42`
pub fn _checked(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    checkpoint: &Value,
    closing: &Value,
    purpose: &Value,
    route: &Value,
    isolation: &Value,
    values: &Value,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
    seconds: &Value,
    operation: &Value,
) -> Result<(), RequestRejected> {
    let refuse = |code, detail| RequestRejected::new(failure(code, Some(detail), None, None, None));
    if !matches!(workspace, Value::Object(Instance::WorkspaceRef(_))) {
        return Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_REFERENCE"));
    }
    for (value, detail) in [
        (job, "PUBLIC_JOB_REQUIRED"),
        (generation, "PUBLIC_GENERATION_REQUIRED"),
        (checkpoint, "PUBLIC_CHECKPOINT_REQUIRED"),
        (closing, "PUBLIC_CLOSING_REQUIRED"),
        (purpose, "PUBLIC_PURPOSE_REQUIRED"),
        (route, "PUBLIC_ROUTE_REQUIRED"),
        (isolation, "PUBLIC_ISOLATION_REQUIRED"),
        (values, "PUBLIC_VALUES_REQUIRED"),
        (expected_pin, "PUBLIC_TRUST_INPUT_REQUIRED"),
        (accepted_producer, "PUBLIC_TRUST_INPUT_REQUIRED"),
        (accepted_compatibility, "PUBLIC_TRUST_INPUT_REQUIRED"),
        (seconds, "PUBLIC_SECONDS_REQUIRED"),
        (operation, "PUBLIC_OPERATION_REQUIRED"),
    ] {
        _required(value, detail)?;
    }
    if ![
        job, generation, checkpoint, closing, purpose, route, isolation, operation,
    ]
    .iter()
    .all(|value| matches!(value, Value::Str(_)))
        || !matches!(values, Value::Tuple(_))
        || !matches!(seconds, Value::Int(_))
    {
        return Err(refuse("PIE-R1002", "PUBLIC_PUBLICATION_ARGUMENT"));
    }
    for value in [expected_pin, accepted_producer, accepted_compatibility] {
        if !matches!(value, Value::Str(text) if crate::execution::_query::_record(text)) {
            return Err(refuse("PIE-R1002", "PUBLIC_TRUST_INPUT_TYPE"));
        }
    }
    if !operation.valid_identity("op") {
        return Err(refuse("PIE-R1010", "PUBLIC_OPERATION_IDENTITY"));
    }
    Ok(())
}

/// py: `execution/_publication.py:99`
pub fn publish_saved_generation(
    workspace: &Value,
    job: &Value,
    generation: &Value,
    checkpoint: &Value,
    closing: &Value,
    purpose: &Value,
    route: &Value,
    isolation: &Value,
    values: &Value,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
    seconds: &Value,
    operation: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<std::sync::Arc<crate::execution::_publication::PublicationReply>, RequestRejected> {
    _checked(
        workspace,
        job,
        generation,
        checkpoint,
        closing,
        purpose,
        route,
        isolation,
        values,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        seconds,
        operation,
    )?;
    let named = crate::execution::_saved::_parameters(parameters)?;
    let named = crate::execution::_saved::_named(named.as_deref());
    let (
        Value::Object(Instance::WorkspaceRef(workspace)),
        Value::Str(purpose),
        Value::Tuple(values),
    ) = (workspace, purpose, values)
    else {
        unreachable!("_checked accepted a WorkspaceRef, a str purpose and tuple values")
    };
    let values: Vec<_> = values.iter().map(Value::py_value).collect();
    // Every `str` here passed `_checked` (a lone surrogate reads as "", which no check accepts).
    let text = _text;
    let (job, generation, checkpoint, closing) =
        (text(job), text(generation), text(checkpoint), text(closing));
    let operation = text(operation);
    let compatibility = VERSIONS
        .iter()
        .map(|n| CompiledValue::Int(*n))
        .chain([CompiledValue::Str(text(accepted_compatibility).to_owned())])
        .collect::<Vec<_>>();
    let published = || -> JobResult<PublicationReply> {
        let opened = Arc::new(job_workspace::open_workspace(
            &workspace.root,
            &workspace.identity,
            Number::Float(5.0),
        )?);
        let mut publisher: Option<Arc<store::Publisher>> = None;
        let mut body = || -> JobResult<PublicationReply> {
            let acceptance = private::accept_publication(
                &opened,
                job,
                generation,
                checkpoint,
                closing,
                purpose,
                text(route),
                text(isolation),
                &values,
                text(expected_pin),
                text(accepted_producer),
                &compatibility,
                _int(seconds, 0),
                named.as_ref(),
                supported,
            )?;
            let scope = store::object(vec![
                (
                    "closing",
                    Json::Str(PyStr::from(acceptance.closing.as_str())),
                ),
                ("purpose", Json::Str(PyStr::from("publication-preparation"))),
                (
                    "subject",
                    Json::Str(PyStr::from(acceptance.purpose.as_str())),
                ),
            ]);
            let request =
                capture::retain_checkpoint_request(job, generation, Some(checkpoint), &scope)?;
            let previous = store::query_operation(
                &opened,
                operation,
                Some("retain_checkpoint"),
                Some(&request),
            )?;
            let reply = |operation, job: &str, terminal: &str| PublicationReply {
                workspace: workspace.identity.clone(),
                operation,
                job: Some(job.to_owned()),
                generation: Some(generation.to_owned()),
                checkpoint: Some(checkpoint.to_owned()),
                closing: Some(closing.to_owned()),
                extent: None,
                retention: None,
                terminal: terminal.to_owned(),
            };
            if let Some(previous) = previous {
                let lost = Some(Arc::new(_reply(&previous)));
                return Ok(reply(lost, &previous.job, "REPLY_LOST_OR_PARTIAL"));
            }
            let claimed = &*publisher.insert(store::claim_publisher(
                &opened,
                job,
                &store::new_operation(),
            )?);
            let prepared = private::prepare_publication(claimed, &acceptance, operation)?;
            let recorded =
                private::publish_generation(claimed, &prepared, &store::new_operation())?;
            // The preparation step was recorded under `operation` just now.
            let replied = store::query_operation(&opened, operation, None, None)?
                .map(|recorded| Arc::new(_reply(&recorded)));
            let string = |name| -> JobResult<Option<String>> {
                Ok(match recorded.get(name)? {
                    Json::Str(value) => value.as_str().map(str::to_owned),
                    _ => None,
                })
            };
            let extent = match recorded.get("extent")? {
                Json::Int(value) => value.decimal_unlimited().parse().ok(),
                _ => None,
            };
            Ok(PublicationReply {
                checkpoint: string("checkpoint")?,
                closing: string("closing")?,
                extent,
                retention: string("retention")?,
                ..reply(replied, job, "PUBLISHED")
            })
        };
        let result = body();
        // `finally` inside the `try`: a failing close replaces the outcome.
        if let Some(publisher) = &publisher {
            publisher.close()?;
        }
        opened.close()?;
        result
    };
    published()
        .map(Arc::new)
        .map_err(|error| crate::execution::_saved_read::_refused(&error))
}
