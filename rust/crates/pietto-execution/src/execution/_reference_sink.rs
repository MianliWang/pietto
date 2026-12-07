//! Mirror of `pietto.execution._reference_sink` (`src/pietto/execution/_reference_sink.py`, 69 lines; Pietto 191f0eed).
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

use crate::execution::_errors::{Raised, RequestRejected, failure, sink_failure};
#[cfg(unix)]
use crate::execution::_workspace::_store_root;
use crate::py::Value;
#[cfg(unix)]
use pietto_jobs::_project::project_job_sink as private_sink;
#[cfg(unix)]
use pietto_jobs::_project::project_job_workspace::Number;

/// py: `execution/_reference_sink.py:13`
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub struct ReferenceSinkDescriptor {
    pub root: String,
    pub identity: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub budget_bytes: i64,
    pub busy_seconds: f64,
}

/// py: `execution/_reference_sink.py:25`. The shell passes the Python defaults
/// (`budget_bytes=project_job_sink.DEFAULT_BUDGET`, `busy_seconds=5.0`).
pub fn create_reference_sink(
    root: &Value,
    namespace: &Value,
    epoch: &Value,
    retention_seconds: &Value,
    budget_bytes: &Value,
    busy_seconds: &Value,
) -> Result<
    std::sync::Arc<crate::execution::_reference_sink::ReferenceSinkDescriptor>,
    RequestRejected,
> {
    let refuse = |code, detail| RequestRejected::new(failure(code, Some(detail), None, None, None));
    match root {
        Value::None => return Err(refuse("PIE-R1001", "REFERENCE_SINK_ROOT")),
        root if !root.is_path() => return Err(refuse("PIE-R1002", "REFERENCE_SINK_ROOT")),
        _ => {}
    }
    if !matches!(busy_seconds, Value::Int(_) | Value::Float(_)) {
        return Err(refuse("PIE-R1002", "REFERENCE_SINK_BUSY"));
    }
    let path = match root {
        Value::PathLike { fspath, .. } => fspath,
        root => root,
    };
    let created = || -> Result<ReferenceSinkDescriptor, Box<Raised>> {
        let busy = busy_seconds
            .float()
            .expect("an int or a float")
            .map_err(|text| Raised::new(("builtins", "OverflowError"), text))?;
        // `create_sink` refuses a value of another type by the same check, after the same earlier
        // ones, as a value out of its range: such a value is passed as an out-of-range one. An int
        // beyond i128 keeps its sign (its INSERT fails as any int above i64 does).
        let epoch = match epoch {
            Value::Int(n) => {
                let digits = n.decimal_unlimited();
                let beyond = if digits.starts_with('-') {
                    0
                } else {
                    i128::MAX
                };
                digits.parse().unwrap_or(beyond)
            }
            _ => 0,
        };
        // Windows: `ntpath.normpath` turns a root's leading `/` into `\\`, so
        // `_canonical_root` refuses every root before anything else runs.
        #[cfg(not(unix))]
        {
            let _ = (
                path,
                namespace,
                epoch,
                retention_seconds,
                budget_bytes,
                busy,
            );
            Err(
                pietto_jobs::_project::project_job_workspace::JobError::store("WORKSPACE_PATH")
                    .into(),
            )
        }
        #[cfg(unix)]
        {
            let sink = private_sink::create_sink(
                _store_root(path)?,
                namespace.text().unwrap_or_default(),
                epoch,
                retention_seconds.small_int().unwrap_or(0),
                budget_bytes.small_int().unwrap_or(0),
                Number::Float(busy),
            )?;
            let described = sink.describe();
            sink.close()?;
            let description = described?;
            Ok(ReferenceSinkDescriptor {
                root: sink.root.clone(),
                identity: description.identity,
                namespace: description.namespace,
                epoch: description.epoch,
                retention: sink.retention.clone(),
                budget_bytes: sink.budget,
                busy_seconds: busy,
            })
        }
    };
    created()
        .map(std::sync::Arc::new)
        .map_err(|error| RequestRejected::new(sink_failure(&error)))
}
