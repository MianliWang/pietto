//! Mirror of `pietto.execution._query` (`src/pietto/execution/_query.py`, 346 lines; Pietto 191f0eed).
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

use crate::execution::_errors::{
    CompileRejected, Raised, RequestRejected, bundle_failure, failure, request_failure,
};
use crate::execution::_sqlite::{self, prepare_sqlite_live_template};
use crate::py::{Instance, Value};
use pietto_emit::_project::project_duckdb_emission::{
    execution_facts, prepare_duckdb_live_template,
};
use pietto_emit::_project::project_sql_emission_cli::{
    _render_failure, DEFAULT_RULES, ModuleParses, serialize_emission,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_public_execution as composition;
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
pub use pietto_project_base::_project::project_compiled_schema::QueryBundle;
use pietto_project_base::_project::project_compiled_schema::{
    CompileInputs, Value as CompiledValue,
};
use pietto_project_base::_project::project_verification_scope::entry;
use std::sync::{Arc, OnceLock};

/// py: `execution/_query.py:38`
pub const _CHOICES: &[(&str, &[&str])] = &[
    ("kind", &["table", "query"]),
    ("dialect", &["postgres", "mysql", "duckdb", "sqlite"]),
    ("literal_policy", &["preserve", "bind-safe"]),
    ("rewrite_rules", &["off", DEFAULT_RULES]),
];

/// What compile_query raises.
#[derive(Debug, Clone)]
pub enum CompileQueryError {
    CompileRejected(crate::execution::_errors::CompileRejected),
    RequestRejected(RequestRejected),
}
impl From<RequestRejected> for CompileQueryError {
    fn from(error: RequestRejected) -> Self {
        Self::RequestRejected(error)
    }
}

/// `CompiledQuery._template`: the execution template a query runs from.
#[derive(Clone)]
pub enum Template {
    /// `composition.live_template` / `composition.load_template` (pietto-exec).
    Live(Arc<ExecutionTemplate>),
    /// `DuckDBTemplate`, with the arena its artifact's nodes live in.
    DuckDB(
        std::sync::Arc<pietto_emit::_project::project_duckdb_emission::DuckDBTemplate>,
        std::sync::Arc<pietto_ast::ast_nodes::Ast>,
    ),
    /// `SQLiteTemplate`.
    SQLite(std::sync::Arc<crate::execution::_sqlite::SQLiteTemplate>),
}

impl std::fmt::Debug for Template {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Live(_) => "Template::Live",
            Self::DuckDB(..) => "Template::DuckDB",
            Self::SQLite(_) => "Template::SQLite",
        })
    }
}

/// py: `execution/_query.py:44`. Only `_query` builds one; the fields are read-only.
#[derive(Debug)]
pub struct CompiledQuery {
    pub _template: Template,
    pub _origin: String,
    pub _emission: Option<Vec<u8>>,
    pub _main_emits: Option<bool>,
    pub _module: pyvalue::PyStr,
    pub _kind: String,
    pub _name: String,
    pub _dialect: String,
    pub _release: String,
    pub _literal_policy: String,
    pub _slots: Vec<String>,
    pub _parameters: Vec<(String, String, bool)>,
    /// Native only (PC2.02): compiled from a schema-4 package root. The direct routes run it;
    /// every route that persists or exports a record refuses it (no Python attribute).
    pub _package_root: bool,
    /// Native only (Q17): what [`Self::bundled`] compiles a live query's bundle from.
    pub _inputs: Option<CompileInputs>,
    pub _bundled: OnceLock<Arc<ExecutionTemplate>>,
    /// Native only: the bundle of a DuckDB or SQLite query, whose template has no compiled root
    /// to hold it.
    pub _bundle: OnceLock<Arc<QueryBundle>>,
}
impl PartialEq for CompiledQuery {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledQuery {}
impl std::hash::Hash for CompiledQuery {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledQuery {
    /// py: line 80: `CompiledQuery(...)` always raises this `TypeError`.
    pub const NEW_REFUSAL: &str =
        "CompiledQuery objects are created by compile_query() or load_bundle()";
    /// py: lines 85 and 88: `__setattr__`/`__delattr__` always raise this `AttributeError`.
    pub const IMMUTABLE: &str = "CompiledQuery is immutable";
    /// py: line 91: the `TypeError` text.
    pub fn __reduce_ex__(
        &self,
        _protocol: &crate::py::Value,
    ) -> Result<std::convert::Infallible, String> {
        Err(
            "CompiledQuery cannot be pickled or copied; compile again or export a bundle"
                .to_owned(),
        )
    }
    /// Q17: the template that a saved job of this query holds, that of the statement as authored,
    /// with the query's bundle: compiled once, unless the query is a loaded one of that statement.
    ///
    /// # Errors
    /// `bundled_template`'s or `load_template`'s.
    pub fn bundled(&self) -> Result<&Arc<ExecutionTemplate>, PlanRaised> {
        let internal = || PlanRaised::new("CompiledError", "internal_bundle_mismatch");
        let Template::Live(template) = &self._template else {
            return Err(internal());
        };
        let own = composition::bundle_of(template);
        if own.is_some() && !composition::is_changed(template) {
            return Ok(template);
        }
        if let Some(template) = self._bundled.get() {
            return Ok(template);
        }
        let bundled = if let Some(bundle) = own {
            let supported = composition::supported_of(template)?;
            composition::load_template(Arc::clone(bundle), supported)??
        } else {
            let inputs = self._inputs.as_ref().ok_or_else(internal)?;
            composition::bundled_template(template, inputs)?
        };
        Ok(self._bundled.get_or_init(|| bundled))
    }
    /// Q17: this query's bundle: a loaded query's own one; a live query compiles it once and
    /// compares what a route reads of the two.
    ///
    /// # Errors
    /// [`Self::bundled`]'s, `composition::canonical_bundle`'s, and what the query's own facts raise.
    pub fn bundle(&self) -> Result<&Arc<QueryBundle>, PlanRaised> {
        let internal = || PlanRaised::new("CompiledError", "internal_bundle_mismatch");
        let supported = match &self._template {
            Template::Live(_) => {
                return composition::bundle_of(self.bundled()?).ok_or_else(internal);
            }
            Template::DuckDB(template, _) => &template.compatibility,
            Template::SQLite(template) => &template.compatibility,
        };
        if let Some(bundle) = self._bundle.get() {
            return Ok(bundle);
        }
        let inputs = self._inputs.as_ref().ok_or_else(internal)?;
        let (bundle, again) = entry(|| {
            let (bundle, outcome) = composition::canonical_bundle(inputs, supported)?;
            let again = live_template(&outcome, supported).ok().flatten();
            Ok::<_, PlanRaised>((bundle, again.ok_or_else(internal)?))
        })?;
        let same = match (&self._template, &again) {
            (Template::DuckDB(live, ast), Template::DuckDB(again, arena)) => {
                (live.facts(ast)?, execution_facts(ast, live)?)
                    == (again.facts(arena)?, execution_facts(arena, again)?)
            }
            (Template::SQLite(live), Template::SQLite(loaded)) => {
                (live.facts()?, _sqlite::execution_facts(&self._template)?)
                    == (loaded.facts()?, _sqlite::execution_facts(&again)?)
            }
            _ => false,
        };
        if same {
            Ok(self._bundle.get_or_init(|| bundle))
        } else {
            Err(internal())
        }
    }
    /// py: line 98
    pub fn origin(&self) -> String {
        self._origin.clone()
    }
    /// py: line 102
    pub fn module(&self) -> pyvalue::PyStr {
        self._module.clone()
    }
    /// py: line 106
    pub fn kind(&self) -> String {
        self._kind.clone()
    }
    /// py: line 110
    pub fn name(&self) -> String {
        self._name.clone()
    }
    /// py: line 114
    pub fn dialect(&self) -> String {
        self._dialect.clone()
    }
    /// py: line 118
    pub fn release(&self) -> String {
        self._release.clone()
    }
    /// py: line 122
    pub fn literal_policy(&self) -> String {
        self._literal_policy.clone()
    }
    /// py: line 126
    pub fn slots(&self) -> Vec<String> {
        self._slots.clone()
    }
    /// py: line 130
    pub fn parameters(&self) -> Vec<(String, String, bool)> {
        self._parameters.clone()
    }
    /// py: line 134
    pub fn emission(&self) -> Option<Vec<u8>> {
        self._emission.clone()
    }
    /// py: line 137
    ///
    /// # Errors
    /// None in practice (every field is a `str`); typed for `Value::repr`.
    pub fn __repr__(&self) -> Result<String, pyvalue::PyError> {
        let r = |s: &str| pyvalue::repr::repr_str(&pyvalue::PyStr::from(s));
        Ok(format!(
            "CompiledQuery(module={}, kind={}, name={}, dialect={}, release={}, literal_policy={}, origin={})",
            pyvalue::repr::repr_str(&self._module),
            r(&self._kind),
            r(&self._name),
            r(&self._dialect),
            r(&self._release),
            r(&self._literal_policy),
            r(&self._origin),
        ))
    }
}

/// `_RECORD.fullmatch(text)` (py 42): `[0-9a-f]{64}`.
pub(crate) fn _record(text: &pyvalue::PyStr) -> bool {
    text.len() == 64
        && text
            .code_points()
            .all(|c| matches!(c, 0x30..=0x39 | 0x61..=0x66))
}

fn refuse(code: &str, detail: &str) -> RequestRejected {
    RequestRejected::new(failure(code, Some(detail), None, None, None))
}

/// The refusal of a compile argument of another type.
pub fn argument_type() -> RequestRejected {
    refuse("PIE-R1002", "PUBLIC_COMPILE_ARGUMENT")
}

/// py: `execution/_query.py:174`: `values` are compile_query's named arguments, in its order.
pub fn _checked_arguments(
    project: &Value,
    values: &[(&str, &Value)],
) -> Result<(), RequestRejected> {
    if *project == Value::None {
        return Err(refuse("PIE-R1001", "PUBLIC_COMPILE_ARGUMENT"));
    }
    if !project.is_path() {
        return Err(refuse("PIE-R1002", "PUBLIC_COMPILE_ARGUMENT"));
    }
    for (name, value) in values {
        let text = match value {
            Value::None => return Err(refuse("PIE-R1001", "PUBLIC_COMPILE_ARGUMENT")),
            Value::Str(text) => text,
            _ => return Err(refuse("PIE-R1002", "PUBLIC_COMPILE_ARGUMENT")),
        };
        let allowed = _CHOICES
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, choices)| choices.iter().any(|choice| text.as_str() == Some(choice)));
        if allowed == Some(false) {
            return Err(refuse("PIE-R1002", "PUBLIC_COMPILE_ARGUMENT"));
        }
    }
    Ok(())
}

/// [`compile_query`] called from `frames` Python frames below a script's top level, as CPython
/// counts them against a recursion limit of 1000 (the native entry reads its caller's stack and
/// limit): every frame bound of the compile refuses that many frames sooner, as 0.2.3's
/// RecursionError does (D-capbound4-1).
///
/// # Errors
/// [`compile_query`]'s.
#[allow(clippy::too_many_arguments)] // compile_query's arguments, after the caller's frames
pub fn compile_query_at(
    frames: usize,
    project: &Value,
    module: &Value,
    kind: &Value,
    name: &Value,
    dialect: &Value,
    emission_contract: &Value,
    literal_policy: &Value,
    rewrite_rules: &Value,
    constants: &[(pyvalue::PyStr, pyvalue::PyStr)],
    supported: &[CompiledValue],
    parses: Option<&mut ModuleParses>,
) -> Result<std::sync::Arc<crate::execution::_query::CompiledQuery>, CompileQueryError> {
    pietto_semantic::semantic::type_aliases::with_caller_frames(frames, || {
        compile_query_with(
            project,
            module,
            kind,
            name,
            dialect,
            emission_contract,
            literal_policy,
            rewrite_rules,
            constants,
            supported,
            parses,
        )
    })
}

/// py: `execution/_query.py:186`. `supported` is the composition root's
/// `supported_compatibility()` (crate-dag 4.2, context value).
///
/// # Errors
/// `CompileRejected` with the command's failure document, or `RequestRejected`.
pub fn compile_query(
    project: &Value,
    module: &Value,
    kind: &Value,
    name: &Value,
    dialect: &Value,
    emission_contract: &Value,
    literal_policy: &Value,
    supported: &[CompiledValue],
) -> Result<std::sync::Arc<crate::execution::_query::CompiledQuery>, CompileQueryError> {
    compile_query_with(
        project,
        module,
        kind,
        name,
        dialect,
        emission_contract,
        literal_policy,
        &Value::Str(DEFAULT_RULES.into()),
        &[],
        supported,
        None,
    )
}

/// [`compile_query`] with each constant that `constants` names given its value, as `--set` does.
#[allow(clippy::too_many_arguments)] // compile_query's arguments and the constants
fn compile_query_with(
    project: &Value,
    module: &Value,
    kind: &Value,
    name: &Value,
    dialect: &Value,
    emission_contract: &Value,
    literal_policy: &Value,
    rewrite_rules: &Value,
    constants: &[(pyvalue::PyStr, pyvalue::PyStr)],
    supported: &[CompiledValue],
    parses: Option<&mut ModuleParses>,
) -> Result<std::sync::Arc<crate::execution::_query::CompiledQuery>, CompileQueryError> {
    _checked_arguments(
        project,
        &[
            ("module", module),
            ("kind", kind),
            ("name", name),
            ("dialect", dialect),
            ("emission_contract", emission_contract),
            ("literal_policy", literal_policy),
            ("rewrite_rules", rewrite_rules),
        ],
    )?;
    let text = |v: &Value| match v {
        Value::Str(text) => text.clone(),
        _ => pyvalue::PyStr::default(),
    };
    let root = match project {
        Value::PathLike { fspath, .. } => text(fspath),
        project => text(project),
    };
    let choice = |v: &Value| text(v).as_str().expect("a checked choice").to_owned();
    let dialect = choice(dialect);
    // Emission, live preparation and serialization check the same immutable plan.
    entry(|| {
        let emitted = composition::emit_live(
            &root,
            &text(module),
            &choice(kind),
            &text(name),
            &dialect,
            &text(emission_contract),
            constants,
            &choice(literal_policy),
            &choice(rewrite_rules),
            parses,
        );
        let refused = |error: &PlanRaised, preparing| {
            CompileQueryError::RequestRejected(RequestRejected::new(request_failure(
                &Raised::from(error),
                preparing,
            )))
        };
        let (outcome, main_emits, package_root, inputs) =
            emitted.map_err(|e| refused(&e, false))?;
        let template = live_template(&outcome, supported).map_err(|e| refused(&e, true))?;
        _compiled(
            &outcome,
            template,
            &dialect,
            main_emits,
            package_root,
            inputs,
        )
    })
}

/// AD78.03: the live template of a VERIFIED outcome (a DuckDB or SQLite query's is its adapter's),
/// else None.
fn live_template(
    outcome: &Outcome,
    supported: &[CompiledValue],
) -> Result<Option<Template>, PlanRaised> {
    match outcome {
        Outcome::DuckDBEmission(emission, ast) => {
            prepare_duckdb_live_template(ast, emission, supported)
                .map(|t| t.map(|t| Template::DuckDB(t, ast.clone())))
        }
        Outcome::SQLiteEmission(_) => {
            prepare_sqlite_live_template(outcome, supported).map(|t| t.map(Template::SQLite))
        }
        Outcome::EmissionOutcome(_) => {
            composition::live_template(outcome, supported).map(|t| t.map(Template::Live))
        }
    }
}

/// The refusal that carries the failure document of `outcome`; its text starts with `heading`.
pub(crate) fn rejected(heading: &str, outcome: &Outcome, dialect: &str) -> CompileQueryError {
    let emission = serialize_emission(outcome);
    let document = pyvalue::json_read::loads_bytes(&emission, &mut Default::default())
        .expect("the serialized emission is JSON");
    let text = heading.to_owned() + &_render_failure(&document, Some(dialect));
    let status = match outcome {
        Outcome::EmissionOutcome(o) => &o.status,
        Outcome::DuckDBEmission(o, _) => &o.status,
        Outcome::SQLiteEmission(o) => &o.status,
    };
    CompileQueryError::CompileRejected(CompileRejected::new(
        status,
        &emission,
        text.trim_end_matches('\n'),
    ))
}

/// py: `execution/_query.py:246`
fn _compiled(
    outcome: &Outcome,
    template: Option<Template>,
    dialect: &str,
    main_emits: Option<bool>,
    package_root: bool,
    inputs: Option<CompileInputs>,
) -> Result<std::sync::Arc<CompiledQuery>, CompileQueryError> {
    let emission = serialize_emission(outcome);
    let Some(template) = template else {
        return Err(rejected("", outcome, dialect));
    };
    // shortcut: Python lets an exception of the template's facts escape raw; it is a refusal here
    // (a verified template's facts do not raise; add a raw variant when one does).
    _query(
        template,
        "live",
        Some(emission),
        main_emits,
        package_root,
        inputs,
    )
    .map_err(|e| {
        CompileQueryError::RequestRejected(RequestRejected::new(request_failure(
            &Raised::from(&e),
            false,
        )))
    })
}

/// py: `execution/_query.py:254`; `package_root` and `inputs` are native only (PC2.02, Q17).
///
/// # Errors
/// What the template's facts raise.
pub fn _query(
    template: Template,
    origin: &str,
    emission: Option<Vec<u8>>,
    main_emits: Option<bool>,
    package_root: bool,
    inputs: Option<CompileInputs>,
) -> Result<std::sync::Arc<CompiledQuery>, PlanRaised> {
    let (module, kind, name, dialect, release, literal_policy, slots, parameters) = match &template
    {
        Template::DuckDB(template, ast) => template.facts(ast)?,
        Template::SQLite(template) => template.facts()?,
        Template::Live(template) => composition::query_facts(template)?,
    };
    Ok(std::sync::Arc::new(CompiledQuery {
        _template: template,
        _origin: origin.to_owned(),
        _emission: emission,
        _main_emits: main_emits,
        _module: module,
        _kind: kind,
        _name: name,
        _dialect: dialect,
        _release: release,
        _literal_policy: literal_policy,
        _slots: slots,
        _parameters: parameters,
        _package_root: package_root,
        _inputs: inputs,
        _bundled: OnceLock::new(),
        _bundle: OnceLock::new(),
    }))
}

/// py: `execution/_query.py:270`
pub fn export_bundle(
    query: &Value,
) -> Result<std::sync::Arc<crate::execution::_query::QueryBundle>, RequestRejected> {
    let query = match query {
        Value::None => return Err(refuse("PIE-R1001", "PUBLIC_QUERY_REQUIRED")),
        Value::Object(Instance::CompiledQuery(query)) => query,
        _ => return Err(refuse("PIE-R1002", "PUBLIC_QUERY_TYPE")),
    };
    // PC2.02: a bundle has no package identity to carry.
    if query._package_root {
        return Err(refuse("PIE-R1004", "PACKAGE_ROOT_ENTRY"));
    }
    (query.bundle().cloned())
        .map_err(|e| RequestRejected::new(request_failure(&Raised::from(&e), false)))
}

/// py: `execution/_query.py:300`. `supported` is the composition root's
/// `supported_compatibility()` (as compile_query's).
pub fn load_bundle(
    payload: &Value,
    expected_pin: &Value,
    accepted_producer: &Value,
    accepted_compatibility: &Value,
    supported: &[CompiledValue],
) -> Result<std::sync::Arc<crate::execution::_query::CompiledQuery>, RequestRejected> {
    let payload = match payload {
        Value::None => return Err(refuse("PIE-R1001", "PUBLIC_PAYLOAD_REQUIRED")),
        Value::Bytes(payload) => payload,
        _ => return Err(refuse("PIE-R1002", "PUBLIC_PAYLOAD_TYPE")),
    };
    for record in [expected_pin, accepted_producer, accepted_compatibility] {
        match record {
            Value::None => return Err(refuse("PIE-R1001", "PUBLIC_TRUST_INPUT_REQUIRED")),
            Value::Str(text) if _record(text) => {}
            _ => return Err(refuse("PIE-R1002", "PUBLIC_TRUST_INPUT_TYPE")),
        }
    }
    let text = |v: &Value| v.text().unwrap_or_default().to_owned();
    let bundle = Arc::new(QueryBundle {
        payload: payload.clone(),
        pin: text(expected_pin),
        producer: text(accepted_producer),
        compatibility: text(accepted_compatibility),
    });
    // The outer error refuses the bundle, the inner one its template; one verification scope, as
    // compile_query's.
    let template = entry(|| {
        let outcome = composition::accept_bundle(&bundle, supported, false)?;
        let template = match &outcome {
            Outcome::EmissionOutcome(_) => {
                composition::bundle_template(bundle.clone(), &outcome, supported)
                    .map(|template| template.map(Template::Live))
            }
            _ => live_template(&outcome, supported),
        };
        (template.transpose())
            .ok_or_else(|| PlanRaised::new("CompiledError", "bundle_inputs_failed"))
    })
    .map_err(|e| RequestRejected::new(bundle_failure(&Raised::from(&e))))?;
    let query = template
        .and_then(|template| _query(template, "bundle", None, None, false, None))
        .map_err(|e| RequestRejected::new(request_failure(&Raised::from(&e), true)))?;
    query._bundle.get_or_init(|| bundle);
    Ok(query)
}
