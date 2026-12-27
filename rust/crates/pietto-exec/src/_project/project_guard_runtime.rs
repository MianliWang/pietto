//! Mirror of `pietto._project.project_guard_runtime` (`src/pietto/_project/project_guard_runtime.py`, 479 lines; Pietto 191f0eed).
//!
//! Owned pending/fulfilled guards and checked status-before-data consumption. A run's request,
//! context, program, statement and receipt are immutable `Arc`s and its own state is private, so
//! Python's snapshot checks against attribute mutation (`GUARD_CONTEXT_CHANGED`,
//! `GUARD_STATE_CHANGED`, `GUARD_STATEMENT_CHANGED`, `GUARD_RECEIPT_CHANGED`, the `_roots` part of
//! `GUARD_ATTEMPT_CHANGED`) have nothing left to catch; a closed run's `failed` remains.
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

use std::sync::{Arc, Mutex, MutexGuard};

use pietto_emit::_project::project_sql_emission_rows::{Realization, dict};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::Proven;
use pietto_project_core::py::BoolOrStr;
use pietto_results::_project::project_arrow_result::Value;
use pyvalue::PyInt;

use crate::_project::project_execution::{
    _verify_execution_structure, ExecutionLimits, ExecutionRequest, MySQLDeploymentPremise,
    PostgresADBCDeploymentPremise, results_raised, verify_execution_limits,
};
use crate::_project::project_execution_reader::{NativeMeta, check_native_column};
use crate::_project::project_execution_template::ExecutionBinding;
use crate::_project::project_guard_context::{GuardContextFace, GuardOwner, charge_guard};
use crate::_project::project_guard_lowering::terminal_order;
use crate::_project::project_guard_preparation::GuardedPreparation;
use crate::_project::project_guard_program::{
    GuardProgram, NativeGuardStatement, prepare_program, pure_static_proofs, statement_for,
    value_error,
};
use crate::_project::project_guard_rendering::render_guard;
use crate::_project::project_guard_verification::{verify_native_guard, verify_program};
use crate::_project::project_refinement::RefinedQuery;
use crate::_project::project_refinement_enumeration::{_size, value_size};
use crate::py::PostgresAccessOrMySQLAccess as Access;

/// py: `_project/project_guard_runtime.py:29`
pub struct GuardedExecutionRequest {
    pub execution: Arc<ExecutionRequest>,
    pub program: Arc<GuardProgram>,
    pub allow_guard_sql: bool,
    /// The live R2 witness (`prepare_live_r2_refinement`'s) the owner's refined request carries
    /// (jobs' runtime `_owner` passes its source's); None otherwise.
    pub live_r2: Option<Arc<crate::_project::project_refinement::LiveR2Witness>>,
    /// It passed the complete check.
    pub proven: Proven,
}
impl PartialEq for GuardedExecutionRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardedExecutionRequest {}
impl std::hash::Hash for GuardedExecutionRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_runtime.py:37`
/// No native access or PG product authority; only explicit test transport. Python's defaults:
/// `ExecutionLimits()`, `"repeatable read"`, `allow_guard_sql=True`.
pub struct ObservedGuardRequest {
    pub program: Arc<GuardProgram>,
    pub limits: Arc<ExecutionLimits>,
    pub isolation: String,
    pub allow_guard_sql: bool,
}
impl PartialEq for ObservedGuardRequest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ObservedGuardRequest {}
impl std::hash::Hash for ObservedGuardRequest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ObservedGuardRequest {
    /// py: line 46
    pub fn execution(&self) -> &Self {
        self
    }
}

/// The request a guard run holds (Python's two request classes).
#[derive(Clone)]
pub enum GuardRequest {
    Guarded(Arc<GuardedExecutionRequest>),
    Observed(Arc<ObservedGuardRequest>),
}
impl GuardRequest {
    /// `request.program`.
    pub fn program(&self) -> &Arc<GuardProgram> {
        match self {
            Self::Guarded(r) => &r.program,
            Self::Observed(r) => &r.program,
        }
    }
    /// `request.allow_guard_sql`.
    pub fn allow_guard_sql(&self) -> bool {
        match self {
            Self::Guarded(r) => r.allow_guard_sql,
            Self::Observed(r) => r.allow_guard_sql,
        }
    }
    /// `request.execution.limits`.
    pub fn limits(&self) -> &Arc<ExecutionLimits> {
        match self {
            Self::Guarded(r) => &r.execution.limits,
            Self::Observed(r) => &r.limits,
        }
    }
}

/// py: `_project/project_guard_runtime.py:51`
/// Python's `owner` field is the run that made the receipt; only that run holds it here.
pub struct GuardReceipt {
    pub context: Arc<dyn GuardContextFace>,
    pub statement: Arc<NativeGuardStatement>,
    pub states: Vec<&'static str>,
    pub terminal: String,
}
impl PartialEq for GuardReceipt {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardReceipt {}
impl std::hash::Hash for GuardReceipt {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_runtime.py:59`
///
/// # Errors
/// `prepare_program`'s, then `verify_guarded_execution`'s.
pub fn prepare_guarded_execution(
    preparation: &Arc<GuardedPreparation>,
    access: Access,
    limits: Arc<ExecutionLimits>,
    isolation: &str,
    binding: Option<Arc<ExecutionBinding>>,
    refinement: Option<Arc<RefinedQuery>>,
    allow_guard_sql: bool,
    mysql_deployment: Option<Arc<MySQLDeploymentPremise>>,
    route: &str,
    postgres_adbc_deployment: Option<Arc<PostgresADBCDeploymentPremise>>,
) -> Result<Arc<GuardedExecutionRequest>, Raised> {
    let program = prepare_program(preparation, binding.clone(), refinement)?;
    let output = program.output.clone();
    let base = Arc::new(ExecutionRequest {
        artifact: preparation.artifact.clone(),
        contract: Some(output.contract.clone()),
        access,
        limits,
        isolation: isolation.to_owned(),
        source_requirement: None,
        binding,
        projection: None,
        output: Some(output),
        mysql_deployment,
        route: route.to_owned(),
        postgres_adbc_deployment,
        postgres_deployment: None,
        proven: Default::default(),
    });
    let request = Arc::new(GuardedExecutionRequest {
        execution: base,
        program,
        allow_guard_sql,
        live_r2: None,
        proven: Default::default(),
    });
    verify_guarded_execution(&GuardRequest::Guarded(request.clone()))?;
    Ok(request)
}

/// py: `_project/project_guard_runtime.py:91`
/// Python's `type(allow_guard_sql) is not bool` refusals are the field's type here.
///
/// # Errors
/// `verify_program`'s, the limits' `ExecutionError`, `GUARD_OBSERVED_REQUEST`,
/// `GUARD_EXECUTION_ROOT`, then `_verify_execution_structure`'s.
pub fn verify_guarded_execution(request: &GuardRequest) -> Result<(), Raised> {
    match request {
        GuardRequest::Observed(request) => {
            verify_program(&request.program)?;
            verify_execution_limits(&request.limits)?;
            if !["repeatable read", "serializable"].contains(&request.isolation.as_str()) {
                return Err(value_error("GUARD_OBSERVED_REQUEST"));
            }
            Ok(())
        }
        GuardRequest::Guarded(request) => {
            (request.proven).once("project_guard_runtime.verify_guarded_execution", || {
                verify_program(&request.program)?;
                let p = &request.program;
                if !request.execution.artifact.same(&p.preparation.artifact)
                    || !(request.execution.output.as_ref())
                        .is_some_and(|o| Arc::ptr_eq(o, &p.output))
                {
                    return Err(value_error("GUARD_EXECUTION_ROOT"));
                }
                _verify_execution_structure(&request.execution, Some(&p.preparation))
            })
        }
    }
}

/// The run's own state (Python's attributes `states`, `receipt`, `native`, `_width`, `failed`).
struct RunState {
    states: Vec<&'static str>,
    receipt: Option<Arc<GuardReceipt>>,
    native: Option<Arc<NativeGuardStatement>>,
    width: Option<usize>,
    failed: bool,
}

/// py: `_project/project_guard_runtime.py:118`
/// A receipt belongs only to this object's actual still-live transaction.
pub struct GuardRun {
    pub request: GuardRequest,
    pub context: Arc<dyn GuardContextFace>,
    state: Mutex<RunState>,
}
impl PartialEq for GuardRun {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardRun {}
impl std::hash::Hash for GuardRun {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `type(v) is int and v == n`.
fn int_is(value: &Value, n: i64) -> bool {
    matches!(value, Value::Int(v) if *v == PyInt::from(n))
}

/// `type(v) is int and v in (0, 1)`.
fn status(value: &Value) -> bool {
    int_is(value, 0) || int_is(value, 1)
}

/// The status column's `Realization("Int", {"kind": ...}, False, int_range 0..1)`.
fn status_realization(route: &str) -> Realization {
    let kind = if route == "mysql_rows" {
        "my_signed_int"
    } else {
        "pg_int8"
    };
    Realization::new(
        "Int",
        dict(&[("kind", kind)]),
        BoolOrStr::Bool(false),
        dict(&[("kind", "int_range"), ("min", "0"), ("max", "1")]),
        None,
    )
}

impl GuardRun {
    /// py: line 121
    ///
    /// # Errors
    /// `verify_guarded_execution`'s, `GUARD_CONTEXT_OWNER` for another context class, then the
    /// context's `verify_owned(owner)` (Python's `context.owner`).
    pub fn new(
        request: GuardRequest,
        context: Arc<dyn GuardContextFace>,
        owner: &dyn GuardOwner,
    ) -> Result<Self, Raised> {
        verify_guarded_execution(&request)?;
        let expected = match &request {
            GuardRequest::Observed(_) => "ObservedGuardContext",
            GuardRequest::Guarded(r) if r.execution.route == "postgres_adbc" => "ADBCGuardContext",
            GuardRequest::Guarded(r) => match r.execution.access {
                Access::MySQLAccess(_) => "MySQLGuardContext",
                Access::PostgresAccess(_) => "GuardContext",
            },
        };
        if context.class() != expected {
            return Err(value_error("GUARD_CONTEXT_OWNER"));
        }
        context.verify_owned(owner)?;
        let program = request.program();
        let states = (program.subjects.iter())
            .map(|subject| {
                if pure_static_proofs(program, subject).is_empty() {
                    "PENDING"
                } else {
                    "STATIC"
                }
            })
            .collect();
        Ok(Self {
            request,
            context,
            state: Mutex::new(RunState {
                states,
                receipt: None,
                native: None,
                width: None,
                failed: false,
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, RunState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `run.states`.
    pub fn states(&self) -> Vec<&'static str> {
        self.state().states.clone()
    }
    /// `run.native`.
    pub fn native(&self) -> Option<Arc<NativeGuardStatement>> {
        self.state().native.clone()
    }
    /// `run.receipt`.
    pub fn receipt(&self) -> Option<Arc<GuardReceipt>> {
        self.state().receipt.clone()
    }
    /// `run.failed`.
    pub fn failed(&self) -> bool {
        self.state().failed
    }

    /// py: line 183
    ///
    /// # Errors
    /// `GUARD_ATTEMPT_CHANGED` once closed, `verify_guarded_execution`'s, the context's
    /// `verify_owned`, `GUARD_CONTEXT_ROOT`.
    pub fn verify(&self, owner: &dyn GuardOwner) -> Result<(), Raised> {
        if self.state().failed {
            return Err(value_error("GUARD_ATTEMPT_CHANGED"));
        }
        verify_guarded_execution(&self.request)?;
        self.context.verify_owned(owner)?;
        if !Arc::ptr_eq(self.context.program(), self.request.program()) {
            return Err(value_error("GUARD_CONTEXT_ROOT"));
        }
        Ok(())
    }

    /// `any(s == "PENDING" for s in self.states)`, refused without guard SQL; the statement kind
    /// that disposition needs.
    fn expected_kind(&self) -> Result<&'static str, Raised> {
        let pending = self.state().states.contains(&"PENDING");
        if pending && !self.request.allow_guard_sql() {
            return Err(value_error("GUARD_SQL_FORBIDDEN_UNFULFILLED"));
        }
        Ok(match (pending, self.context.separate_allowed()) {
            (false, _) => "data",
            (true, true) => "guard",
            (true, false) => "combined",
        })
    }

    /// py: line 231
    ///
    /// # Errors
    /// `verify`'s, `GUARD_SUBMISSION_REUSE`, `GUARD_SQL_FORBIDDEN_UNFULFILLED`, the statement's
    /// and renderer's, then `_capture_submission`'s.
    pub fn prepare_submission(
        &self,
        owner: &dyn GuardOwner,
    ) -> Result<Arc<NativeGuardStatement>, Raised> {
        self.verify(owner)?;
        if self.state().native.is_some() {
            return Err(value_error("GUARD_SUBMISSION_REUSE"));
        }
        let kind = self.expected_kind()?;
        let native = render_guard(&statement_for(self.request.program(), kind, None)?)?;
        self._capture_submission(owner, Arc::new(native))
    }

    /// py: line 247
    /// Data-only recorded transport input; it cannot belong to a PG owner.
    ///
    /// # Errors
    /// `GUARD_OBSERVED_ONLY`, `verify`'s, `GUARD_OBSERVED_SUBMISSION`,
    /// `GUARD_SQL_FORBIDDEN_UNFULFILLED`, `GUARD_OBSERVED_PURPOSE`, `verify_native_guard`'s, then
    /// `_capture_submission`'s.
    pub fn consume_observed_submission(
        &self,
        owner: &dyn GuardOwner,
        native: Arc<NativeGuardStatement>,
    ) -> Result<Arc<NativeGuardStatement>, Raised> {
        if !matches!(self.request, GuardRequest::Observed(_)) {
            return Err(value_error("GUARD_OBSERVED_ONLY"));
        }
        self.verify(owner)?;
        if self.state().native.is_some()
            || !Arc::ptr_eq(&native.statement.program, self.request.program())
        {
            return Err(value_error("GUARD_OBSERVED_SUBMISSION"));
        }
        if native.statement.kind != self.expected_kind()? {
            return Err(value_error("GUARD_OBSERVED_PURPOSE"));
        }
        verify_native_guard(&native)?;
        self._capture_submission(owner, native)
    }

    /// py: line 270
    /// The statement is the run's from here on, even when its size is refused.
    ///
    /// # Errors
    /// `_size`'s carrier errors, `GUARD_RESOURCE_LIMIT`, `charge_guard`'s.
    pub fn _capture_submission(
        &self,
        owner: &dyn GuardOwner,
        native: Arc<NativeGuardStatement>,
    ) -> Result<Arc<NativeGuardStatement>, Raised> {
        self.state().native = Some(native.clone());
        let limit = self.request.limits().max_bytes;
        let mut size = native.sql.len() as i64;
        for value in &native.arguments {
            // No per-value ceiling: an argument longer than the whole budget is this budget's
            // `GUARD_RESOURCE_LIMIT` (PIE-R3004) below, not R2's `REFINEMENT_RESOURCE_LIMIT`.
            size += _size(value, i64::MAX).map_err(|error| Raised::value_error(&error.0))?;
        }
        if size > limit {
            return Err(value_error("GUARD_RESOURCE_LIMIT"));
        }
        charge_guard(owner, size)?;
        let mut state = self.state();
        for s in &mut state.states {
            if *s == "PENDING" {
                *s = "RUNNING";
            }
        }
        Ok(native)
    }

    /// py: line 298
    ///
    /// # Errors
    /// `GUARD_SUBMISSION_MISSING`, the owner's `_remaining`, `EXECUTION_CANCELED`,
    /// `GUARD_STATUS_ROW`, `charge_guard`'s, `SINGLE_MATCH_VIOLATED` (after the receipt).
    pub fn _accept_status(
        &self,
        owner: &dyn GuardOwner,
        values: &[Value],
        terminal: &str,
    ) -> Result<(), Raised> {
        let Some(native) = self.state().native.clone() else {
            return Err(value_error("GUARD_SUBMISSION_MISSING"));
        };
        owner._remaining()?;
        if owner.cancelled() {
            return Err(value_error("EXECUTION_CANCELED"));
        }
        if values.len() != native.statement.subjects.len() || !values.iter().all(status) {
            return Err(value_error("GUARD_STATUS_ROW"));
        }
        charge_guard(owner, 8 * values.len() as i64)?;
        let mut state = self.state();
        let mut statuses = values.iter();
        let mut states = Vec::with_capacity(state.states.len());
        for s in &state.states {
            states.push(match (*s, statuses.next()) {
                ("STATIC", _) => "STATIC",
                (_, Some(value)) if int_is(value, 1) => "VIOLATED",
                (_, Some(_)) => "FULFILLED",
                // `next()` exhausted inside the generator.
                (_, None) => {
                    return Err(Raised::new(
                        "RuntimeError",
                        "generator raised StopIteration",
                    ));
                }
            });
        }
        state.states = states;
        state.receipt = Some(Arc::new(GuardReceipt {
            context: self.context.clone(),
            statement: native,
            states: state.states.clone(),
            terminal: terminal.to_owned(),
        }));
        if state.states.contains(&"VIOLATED") {
            return Err(value_error("SINGLE_MATCH_VIOLATED"));
        }
        Ok(())
    }

    /// py: line 325
    ///
    /// # Errors
    /// `verify`'s, `GUARD_REFINEMENT_IDENTITY`, `GUARD_FULFILLMENT_REQUIRED`, the owner's
    /// `_remaining`, `EXECUTION_CANCELED`.
    pub fn require_fulfilled(
        &self,
        owner: &dyn GuardOwner,
        refinement: Option<&Arc<RefinedQuery>>,
    ) -> Result<(), Raised> {
        self.verify(owner)?;
        if let Some(refinement) = refinement
            && !(self.request.program().refinement.as_ref())
                .is_some_and(|own| Arc::ptr_eq(own, refinement))
        {
            return Err(value_error("GUARD_REFINEMENT_IDENTITY"));
        }
        {
            let state = self.state();
            if !(state.states.iter()).all(|s| *s == "STATIC" || *s == "FULFILLED")
                || (state.states.contains(&"FULFILLED") && state.receipt.is_none())
            {
                return Err(value_error("GUARD_FULFILLMENT_REQUIRED"));
            }
        }
        owner._remaining()?;
        if owner.cancelled() {
            return Err(value_error("EXECUTION_CANCELED"));
        }
        Ok(())
    }

    /// py: line 337
    /// Python's `type(rows) is not tuple` refusal is the parameter's type here.
    ///
    /// # Errors
    /// `verify`'s, `GUARD_SUBMISSION_KIND`, `verify_native_guard`'s, `GUARD_NATIVE_TERMINAL`,
    /// `check_native_column`'s, then `_accept_status`'s.
    pub fn accept_guard_result(
        &self,
        owner: &dyn GuardOwner,
        metadata: &[NativeMeta],
        rows: &[Vec<Value>],
        terminal: &str,
    ) -> Result<(), Raised> {
        self.verify(owner)?;
        let native = match self.state().native.clone() {
            Some(native) if native.statement.kind == "guard" => native,
            _ => return Err(value_error("GUARD_SUBMISSION_KIND")),
        };
        verify_native_guard(&native)?;
        if terminal != "NORMAL"
            || rows.len() != 1
            || metadata.len() != native.statement.subjects.len()
        {
            return Err(value_error("GUARD_NATIVE_TERMINAL"));
        }
        let route = self.context.route();
        let real = status_realization(route);
        let prefix = &self.request.program().prefix;
        for (i, meta) in metadata.iter().enumerate() {
            let label = format!("{prefix}g{i}");
            check_native_column(&real, route, meta, &label, i as i64, None, None)
                .map_err(results_raised)?;
        }
        self._accept_status(owner, &rows[0], terminal)
    }

    /// py: line 369
    /// The public columns' metadata of a combined statement's status header (ADBC ordinals
    /// renumbered from 0), or the whole metadata of a data statement. Python's
    /// `type(metadata) is not tuple` refusal is the parameter's type here.
    ///
    /// # Errors
    /// `verify`'s, `GUARD_SUBMISSION_MISSING`, `verify_native_guard`'s,
    /// `GUARD_REFINED_ENUMERATION_REQUIRED`, `require_fulfilled`'s, `terminal_order`'s,
    /// `GUARD_STATUS_ARITY`, `check_native_column`'s, `GUARD_STATUS_ROW`, `charge_guard`'s,
    /// `_accept_status`'s, `GUARD_METADATA_ERASURE`.
    pub fn accept_header(
        &self,
        owner: &dyn GuardOwner,
        metadata: &[NativeMeta],
        row: Option<&[Value]>,
    ) -> Result<Vec<NativeMeta>, Raised> {
        self.verify(owner)?;
        let Some(native) = self.state().native.clone() else {
            return Err(value_error("GUARD_SUBMISSION_MISSING"));
        };
        verify_native_guard(&native)?;
        match native.statement.kind.as_str() {
            "guard" => return Err(value_error("GUARD_REFINED_ENUMERATION_REQUIRED")),
            "data" => {
                self.require_fulfilled(owner, None)?;
                return Ok(metadata.to_vec());
            }
            _ => {}
        }
        let program = self.request.program();
        let count = native.statement.subjects.len();
        let public = program.output.columns.len();
        let (extra, _ordering) = terminal_order(program)?;
        let width = 1 + count + public + extra.len();
        self.state().width = Some(width);
        let Some(row) = row.filter(|row| row.len() == metadata.len() && row.len() == width) else {
            return Err(value_error("GUARD_STATUS_ARITY"));
        };
        let route = self.context.route();
        let real = status_realization(route);
        let names = std::iter::once(format!("{}channel", program.prefix))
            .chain((0..count).map(|j| format!("{}g{j}", program.prefix)));
        for (i, name) in names.enumerate() {
            check_native_column(&real, route, &metadata[i], &name, i as i64, None, None)
                .map_err(results_raised)?;
        }
        if !int_is(&row[0], 0)
            || !row[1..=count].iter().all(status)
            || !(row[count + 1..].iter()).all(|v| matches!(v, Value::None))
        {
            return Err(value_error("GUARD_STATUS_ROW"));
        }
        charge_guard(owner, 8 * (1 + public + extra.len()) as i64)?;
        self._accept_status(owner, &row[1..=count], "STATUS_ROW")?;
        let mut selected = metadata[count + 1..count + 1 + public].to_vec();
        if route == "postgres_adbc" {
            for (i, meta) in selected.iter_mut().enumerate() {
                match meta {
                    NativeMeta::Adbc(meta) if meta.ordinal == (count + 1 + i) as i64 => {
                        meta.ordinal = i as i64;
                    }
                    _ => return Err(value_error("GUARD_METADATA_ERASURE")),
                }
            }
        }
        Ok(selected)
    }

    /// py: line 433
    /// The public part of each data row of a combined statement (each row charged first), or the
    /// rows unchanged after `require_fulfilled` for a data statement.
    ///
    /// # Errors
    /// `verify`'s, `GUARD_SUBMISSION_MISSING`, `GUARD_REFINED_ENUMERATION_REQUIRED`,
    /// `require_fulfilled`'s, `GUARD_FULFILLMENT_REQUIRED`, `_size`'s carrier errors,
    /// `charge_guard`'s, `GUARD_DATA_CHANNEL`.
    pub fn public_rows(
        &self,
        owner: &dyn GuardOwner,
        rows: Vec<Vec<Value>>,
    ) -> Result<Vec<Vec<Value>>, Raised> {
        self.verify(owner)?;
        let Some(native) = self.state().native.clone() else {
            return Err(value_error("GUARD_SUBMISSION_MISSING"));
        };
        match native.statement.kind.as_str() {
            "guard" => return Err(value_error("GUARD_REFINED_ENUMERATION_REQUIRED")),
            "data" => {
                self.require_fulfilled(owner, None)?;
                return Ok(rows);
            }
            _ => {}
        }
        let row_width = {
            let state = self.state();
            let fulfilled = state.receipt.as_ref().is_some_and(|receipt| {
                Arc::ptr_eq(&receipt.context, &self.context) && receipt.states == state.states
            }) && (state.states.iter())
                .all(|s| *s == "STATIC" || *s == "FULFILLED");
            if !fulfilled {
                return Err(value_error("GUARD_FULFILLMENT_REQUIRED"));
            }
            state.width
        };
        let width = native.statement.subjects.len();
        let public = self.request.program().output.columns.len();
        let mut result = Vec::with_capacity(rows.len());
        for row in &rows {
            let head = &row[..row.len().min(width + 1)];
            let tail = &row[row.len().min(width + 1 + public)..];
            let mut charge = 0;
            for value in head.iter().chain(tail) {
                // As in `_capture_submission`: `charge_guard` refuses a value longer than the
                // whole budget with `GUARD_RESOURCE_LIMIT`.
                charge += value_size(value)? + 8;
            }
            charge_guard(owner, charge)?;
            if Some(row.len()) != row_width
                || !int_is(&row[0], 1)
                || !row[1..=width].iter().all(|v| int_is(v, 0))
            {
                return Err(value_error("GUARD_DATA_CHANNEL"));
            }
            result.push(row[width + 1..width + 1 + public].to_vec());
        }
        Ok(result)
    }

    /// py: line 474
    pub fn close(&self) {
        let mut state = self.state();
        for s in &mut state.states {
            if *s == "PENDING" || *s == "RUNNING" {
                *s = "UNKNOWN";
            }
        }
        state.failed = true;
    }
}
