//! Mirror of `pietto._project.project_sql_emission_contract` (`src/pietto/_project/project_sql_emission_contract.py`, 1064 lines; Pietto 191f0eed).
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

use indexmap::IndexMap;
use pyvalue::json::{DumpsOptions, Key, Value};
use pyvalue::json_read::{HookCost, Hooks, loads};
use pyvalue::{PyError, PyErrorKind, PyInt, PyStr, pycat};

use pietto_ast::ast_nodes::{Ast, Definition, EnumDef, Id, NameOrDotted, Span, TypeExpr};
use pietto_diag::details;
use pietto_diag::errors::Diagnostic;
use pietto_plan::_project::project_sql_plan::{
    _require_roots, ProjectSQLPlan, ProjectSQLPlanBlockerKind, ProjectSQLPlanRef as Ref,
    ProjectSQLSourceBinding, Raised,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite;
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_requirements::ProjectSQLRequirementVerification;
use pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLSourceMapVerification;
use pietto_plan::_project::project_sql_plan_target_assessment::{
    ProjectSQLTargetAssessmentVerification, ProjectSQLTargetRequest,
    prepare_project_sql_target_request,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable;
use pietto_project_core::_project::model::ProjectResolvedTypeKind;
use pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence;
use pietto_project_core::_project::module_carrier::ProjectLogicalModule;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::module_resolution::{
    ProjectResolvedModuleTypeReference, ProjectTypeSourceResolutionSet,
};
use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence;
use pietto_project_core::_project::trusted_source::require_trusted_sources;
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRQueryBlockEntry, ProjectIRQueryBlockSnapshot,
};
use pietto_semantic::semantic::analyzer::_decimal_precision_scale_fact;
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileTarget, CapabilityProfileTargetKind,
};
use pietto_semantic::semantic::model::DecimalPrecisionScale;

use crate::_project::project_scalar_meaning::ScalarMeaningBundle;
use crate::_project::project_sql_emission_scopes::{
    EmissionLayout, build_emission_layout, reference_source_ports,
};

/// py: `_project/project_sql_emission_contract.py:33`
pub const MAX_INPUT_BYTES: i64 = 1024 * 1024;

/// py: `_project/project_sql_emission_contract.py:34`
pub const MAX_SOURCES: i64 = 4096;

/// py: `_project/project_sql_emission_contract.py:35`
pub const MAX_FIELDS: i64 = 32768;

/// py: `_project/project_sql_emission_contract.py:36`
pub const MAX_DEPTH: i64 = 128;

/// py: `_project/project_sql_emission_contract.py:37`
pub const MAX_SQL_BYTES: i64 = 8 * 1024 * 1024;

/// py: `_project/project_sql_emission_contract.py:38`
pub const MAX_ARTIFACT_BYTES: i64 = 16 * 1024 * 1024;

/// py: `_project/project_sql_emission_contract.py:39`
pub const MAX_NODES: i64 = 32768;

/// py: `_project/project_sql_emission_contract.py:40`
pub const MAX_PARAMETERS: i64 = 65535;

/// py: `_project/project_sql_emission_contract.py:41`
pub const RELEASES: &[(&str, &str)] = &[
    ("postgres", pietto_observe::postgres_release!()),
    ("mysql", pietto_observe::mysql_release!()),
];

/// py: `_project/project_sql_emission_contract.py:42`
pub const CODES: &[(&str, &str)] = &[
    ("PIE-B1001", "SOURCE_REALIZATION"),
    ("PIE-B1002", "REPRESENTATION"),
    ("PIE-B1003", "UNSUPPORTED_RULE"),
    ("PIE-B1004", "MISSING_EVIDENCE"),
    ("PIE-B1005", "PREMISE_CONFLICT"),
    ("PIE-B1006", "UNFULFILLED_REQUIREMENT"),
    ("PIE-B1007", "TARGET_RESOURCE"),
    ("PIE-B1008", "ARTIFACT_INTEGRITY"),
];

/// py: `_project/project_sql_emission_contract.py:54`: sorted compact UTF-8 JSON.
///
/// # Errors
/// `ValueError` for a non-finite float; a lone surrogate is Python's `UnicodeEncodeError`
/// (kind `KitUnsupported` here, message [`SURROGATES`]).
pub fn canonical(value: &Value) -> Result<Vec<u8>, PyError> {
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: true,
        allow_nan: false,
        compact: true,
    };
    let text = pyvalue::json::dumps(value, &options)?;
    match text.as_str() {
        Some(text) => Ok(text.as_bytes().to_vec()),
        None => Err(PyError {
            kind: PyErrorKind::KitUnsupported,
            message: SURROGATES.to_owned(),
        }),
    }
}

/// Decode retained JSON without assuming that a verifier received intact bytes.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn retained_json(data: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(data).ok()?;
    loads(&PyStr::from(text), &mut Hooks::default()).ok()
}

/// `canonical` of a value known to hold no non-finite float and no lone surrogate.
pub fn canonical_bytes(value: &Value) -> Vec<u8> {
    canonical(value).expect("a validated JSON value")
}

/// `canonical`'s `UnicodeEncodeError` (`str.encode("utf-8")` of a lone surrogate).
pub const SURROGATES: &str = "surrogates not allowed";

pub(super) fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// py: `_project/project_sql_emission_contract.py:64`
pub fn _nonfinite(_: &str) -> Result<Value, PyError> {
    Err(value_error("nonfinite"))
}

/// py: `_project/project_sql_emission_contract.py:68`: a JSON number with a fraction or an
/// exponent, which must be finite (`1e400` overflows to infinity, as `Infinity` reads).
pub fn _finite(text: &str) -> Result<Value, PyError> {
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(Value::Float(value)),
        _ => Err(value_error("nonfinite")),
    }
}

/// py: `_project/project_sql_emission_contract.py:78`
pub fn unique_pairs(items: Vec<(PyStr, Value)>) -> Result<Value, PyError> {
    let mut seen = std::collections::HashSet::new();
    if items.iter().any(|(key, _)| !seen.insert(key.clone())) {
        return Err(value_error("duplicate key"));
    }
    let pairs = items.into_iter().map(|(key, value)| (Key::Str(key), value));
    Ok(Value::Object(pairs.collect()))
}

/// py: `_project/project_sql_emission_contract.py:88`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InputError {
    pub kind: String,
    pub message: PyStr,
    pub path: Option<PyStr>,
}

/// What a blocker's `subject` serializes as (`project_sql_emission._ref`): a premise, an object
/// with a `kind` and a `position` (a plan ref, a plan blocker, ..), or anything else (the
/// selected plan).
#[derive(Debug, Clone)]
pub enum BlockerSubject {
    Premise(Arc<Premise>),
    Positioned { kind: String, position: i64 },
    Other,
}

/// py: `_project/project_sql_emission_contract.py:93`
#[derive(Debug)]
pub struct Blocker {
    pub code: String,
    pub detail: String,
    pub subject: BlockerSubject,
    pub location: Option<Span>,
    pub related: Vec<Option<Span>>,
    /// The suggestion where the refused node's place decides it; `None` takes the code's and
    /// detail's (`blocker_suggestion`).
    pub suggestion: Option<String>,
}
impl PartialEq for Blocker {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Blocker {}
impl std::hash::Hash for Blocker {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Blocker {
    pub fn new(code: &str, detail: &str, subject: BlockerSubject, location: Option<Span>) -> Self {
        debug_assert!(
            matches!(details::split(detail), Ok((None, _)))
                || details::lookup(detail).is_some_and(|word| word.compile.contains(&code)),
            "{code} {detail} is not registered (docs/spec/diagnostics.md, Detail words)"
        );
        Self {
            code: code.to_owned(),
            detail: detail.to_owned(),
            subject,
            location,
            related: Vec::new(),
            suggestion: None,
        }
    }
}

/// py: `_project/project_sql_emission_contract.py:102`
pub struct BoundField {
    pub ordinal: i64,
    pub name: String,
    pub column: String,
    pub representation: Vec<u8>,
    /// The IR field; on the compiled path the compiled plan port's field.
    pub field: crate::_project::project_sql_emission_ast::OrCompiled<
        ProjectIROutputFieldOccurrence,
        pietto_qbir::_project::project_query_block_ir::CompiledIRField,
    >,
    pub resolution: Option<Arc<ProjectResolvedModuleTypeReference>>,
    pub decimal_expression: Option<Id<TypeExpr>>,
    pub decimal: Option<Arc<DecimalPrecisionScale>>,
    /// The `enum` that the field's type names; the compiled path has its labels in the
    /// representation alone.
    pub enumeration: Option<Id<EnumDef>>,
    pub scalar_meaning: Option<Arc<ScalarMeaningBundle>>,
}
impl PartialEq for BoundField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for BoundField {}
impl std::hash::Hash for BoundField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_contract.py:115`
pub struct BoundSource {
    /// The source declaration; on the compiled path its compiled declaration.
    pub owner: crate::_project::project_sql_emission_ast::OrCompiled<
        ProjectDeclarationOccurrence,
        CompiledDeclarationOccurrence,
    >,
    pub selector: Vec<u8>,
    pub namespace: String,
    pub name: String,
    pub fields: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::BoundField>>,
    pub position: i64,
    /// The role that reads the source, where the contract names one for its row security.
    pub row_security: Option<String>,
}
impl PartialEq for BoundSource {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for BoundSource {}
impl std::hash::Hash for BoundSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A premise's bound scope: `"statement"`, a source owner, or `(source owner, site)`.
#[derive(Clone)]
pub enum PremiseScope {
    Statement,
    Source(Arc<ProjectDeclarationOccurrence>),
    Expression(Arc<ProjectDeclarationOccurrence>, ProjectSQLSite),
    /// `_emit_compiled`'s `declarations[scope]`.
    CompiledSource(Arc<CompiledDeclarationOccurrence>),
    /// `_emit_compiled`'s `(declarations[scope[0]], refs[scope[1]])`.
    CompiledExpression(Arc<CompiledDeclarationOccurrence>, Arc<CompiledIRReference>),
}
impl PremiseScope {
    /// The identity key Python builds of a scope (`id` of each part).
    pub fn key(&self) -> (usize, usize) {
        match self {
            Self::Statement => (0, 0),
            Self::Source(owner) => (Arc::as_ptr(owner) as usize, 0),
            Self::Expression(owner, site) => (Arc::as_ptr(owner) as usize, site_id(site)),
            Self::CompiledSource(owner) => (Arc::as_ptr(owner) as usize, 0),
            Self::CompiledExpression(owner, at) => {
                (Arc::as_ptr(owner) as usize, Arc::as_ptr(at) as usize)
            }
        }
    }
    /// The project source owner it names, if any (`scope[0]` or `scope`); None on the
    /// compiled path, whose owners are compiled declarations.
    pub fn owner(&self) -> Option<&Arc<ProjectDeclarationOccurrence>> {
        match self {
            Self::Statement | Self::CompiledSource(_) | Self::CompiledExpression(..) => None,
            Self::Source(owner) | Self::Expression(owner, _) => Some(owner),
        }
    }
}

/// `id(site)` of a plan expression site.
fn site_id(site: &ProjectSQLSite) -> usize {
    Arc::as_ptr(site.r#ref()) as usize
}

/// py: `_project/project_sql_emission_contract.py:126`
pub struct Premise {
    pub position: i64,
    pub key: String,
    pub scope: PremiseScope,
    pub value: Vec<u8>,
}
impl std::fmt::Debug for Premise {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Premise")
            .field("position", &self.position)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Premise {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Premise {}
impl std::hash::Hash for Premise {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_contract.py:133`. `arena` is the project arena the
/// verification's plan nodes live in; with the retained derivations' `source_verification`, it
/// stands for Python's `_accepted` snapshot (see `prepared_current`).
#[derive(Clone)]
pub struct PreparedEmission {
    pub arena: Arc<Ast>,
    pub verification: Arc<ProjectSQLPlanVerification>,
    pub accepted_bytes: Vec<u8>,
    pub normalized_bytes: Vec<u8>,
    pub family: String,
    pub release: String,
    pub sources: Vec<Arc<BoundSource>>,
    pub premises: Vec<Arc<Premise>>,
    pub target_request: Arc<ProjectSQLTargetRequest>,
    pub report: Arc<ProjectSQLRequirementVerification>,
    pub source_map: Arc<ProjectSQLSourceMapVerification>,
    pub assessment: Arc<ProjectSQLTargetAssessmentVerification>,
    pub layout: Arc<EmissionLayout>,
    pub input_blockers: Vec<Arc<Blocker>>,
    pub scalar_meaning: Option<Arc<ScalarMeaningBundle>>,
    /// Phase88 88A: the checked rewrite records of a rewritten statement's emission
    /// (`realize_project_sql_rewritten`); `None` for every default emission.
    pub rewrite: Option<Arc<pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewrite>>,
    /// Whether the SQL may have tests earlier than the query (`project_sql_emission_first`).
    pub early: bool,
    /// Set once `prepared_current` answered yes.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}
impl PartialEq for PreparedEmission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PreparedEmission {}
impl std::hash::Hash for PreparedEmission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl PreparedEmission {
    /// py: line 155
    pub fn plan(&self) -> Result<Arc<ProjectSQLPlan>, Raised> {
        match &self.verification.plan {
            ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) => Ok(plan.clone()),
            _ => Err(Raised::value_error(
                "Prepared emission requires a concrete plan.",
            )),
        }
    }
}

/// py: `_project/project_sql_emission_contract.py:163`
#[derive(Default)]
pub struct PreparationFailure {
    pub errors: Vec<Arc<InputError>>,
    pub blockers: Vec<Arc<Blocker>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub family: Option<String>,
}
impl PartialEq for PreparationFailure {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PreparationFailure {}
impl std::hash::Hash for PreparationFailure {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `prepare_project_sql_emission`'s result.
#[derive(Clone)]
pub enum Preparation {
    Prepared(Arc<PreparedEmission>),
    Failure(Arc<PreparationFailure>),
}

/// py: `_project/project_sql_emission_contract.py:172`
pub fn _error(
    errors: &mut Vec<Arc<InputError>>,
    path: Option<&str>,
    message: impl Into<PyStr>,
    selector: bool,
) {
    errors.push(Arc::new(InputError {
        kind: (if selector {
            "emission_selector"
        } else {
            "emission_contract_schema"
        })
        .to_owned(),
        message: message.into(),
        path: path.map(PyStr::from),
    }));
}

/// `_error(errors, path)` with the default message.
fn _invalid(errors: &mut Vec<Arc<InputError>>, path: &str) {
    _error(errors, Some(path), INVALID, false);
}

const INVALID: &str = "Invalid emission contract structure.";

/// py: `_project/project_sql_emission_contract.py:184`: at most ten sorted names, then how
/// many more there are.
pub fn bounded_listing(names: impl IntoIterator<Item = PyStr>) -> PyStr {
    let ordered: Vec<PyStr> = names
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut shown = PyStr::join(", ", &ordered[..ordered.len().min(10)]);
    if shown.is_empty() {
        shown = PyStr::from("none");
    }
    if ordered.len() <= 10 {
        shown
    } else {
        pycat!(shown, ", and ", (ordered.len() - 10).to_string(), " more")
    }
}

/// py: `_project/project_sql_emission_contract.py:191`: the object with exactly `keys`; an
/// error names only expected keys, never a key the contract added.
pub fn _object<'v>(
    value: &'v Value,
    keys: &[&str],
    path: Option<&str>,
    errors: &mut Vec<Arc<InputError>>,
) -> Option<&'v [(Key, Value)]> {
    let expected = keys.join(", ");
    let Value::Object(items) = value else {
        let message = format!("Expected an object with the keys: {expected}.");
        _error(errors, path, &message, false);
        return None;
    };
    let has = |key: &str| items.iter().any(|(k, _)| key_is(k, key));
    let unexpected = items
        .iter()
        .filter(|(k, _)| !keys.iter().any(|key| key_is(k, key)))
        .count();
    let missing: Vec<&str> = keys.iter().copied().filter(|key| !has(key)).collect();
    if missing.is_empty() && unexpected == 0 {
        return Some(items);
    }
    let mut problems: Vec<String> = missing
        .iter()
        .map(|key| format!("missing key {key}"))
        .collect();
    if unexpected > 0 {
        let plural = if unexpected > 1 { "s" } else { "" };
        problems.push(format!("{unexpected} unexpected key{plural}"));
    }
    let at = match (missing.first(), path) {
        (None, path) => path.map(str::to_owned),
        (Some(first), None) => Some((*first).to_owned()),
        (Some(first), Some(path)) => Some(format!("{path}/{first}")),
    };
    let message = format!(
        "Invalid emission contract object: {}; expected exactly the keys: {expected}.",
        problems.join(", ")
    );
    _error(errors, at.as_deref(), &message, false);
    None
}

fn key_is(key: &Key, name: &str) -> bool {
    matches!(key, Key::Str(text) if text.as_str() == Some(name))
}

/// `value[key]` of an object `_object` checked.
pub fn member<'v>(items: &'v [(Key, Value)], key: &str) -> &'v Value {
    &items
        .iter()
        .find(|(k, _)| key_is(k, key))
        .unwrap_or_else(|| panic!("KeyError: {key:?}"))
        .1
}

/// `value.get(key)` of a dict, `None` (JSON `null` never equals a str here) otherwise.
pub(super) fn get_member<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Object(items) => items.iter().find(|(k, _)| key_is(k, key)).map(|(_, v)| v),
        _ => None,
    }
}

/// `value == text` of a JSON value and a str.
pub fn is_str(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(s) if s.as_str() == Some(text))
}

/// A JSON str's text (`None` for another value or a lone surrogate).
pub fn str_of(value: &Value) -> Option<&str> {
    match value {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_contract.py:216`
pub fn _text(value: &Value) -> bool {
    matches!(value, Value::Str(text) if !text.is_empty() && !text.has_surrogates())
}

/// py: `_project/project_sql_emission_contract.py:224`
pub fn _integer(value: &Value, minimum: i64) -> bool {
    matches!(value, Value::Int(int) if int_cmp(int, &PyInt::from(minimum)).is_ge())
}

/// Python's `<`/`==`/`>` of two ints.
pub fn int_cmp(left: &PyInt, right: &PyInt) -> std::cmp::Ordering {
    left.cmp(right)
}

/// py: `_project/project_sql_emission_contract.py:228`
pub fn _selector<O: Clone>(
    value: &Value,
    path: &str,
    errors: &mut Vec<Arc<InputError>>,
    owners: &IndexMap<(PyStr, String), Vec<O>>,
) -> Option<O> {
    let value = _object(value, &["module", "kind", "name"], Some(path), errors)?;
    let modules: Vec<&PyStr> = owners.keys().map(|(module, _)| module).collect();
    let module_message = pycat!(
        "Source selector module must be a non-empty string; modules with sources: ",
        bounded_listing(modules.iter().copied().cloned()),
        "."
    );
    for (key, valid, message) in [
        (
            "module",
            _text(member(value, "module")),
            module_message.clone(),
        ),
        (
            "kind",
            is_str(member(value, "kind"), "source"),
            PyStr::from("Source selector kind must be \"source\"."),
        ),
        (
            "name",
            _text(member(value, "name")),
            PyStr::from("Source selector name must be a non-empty string."),
        ),
    ] {
        if !valid {
            _error(errors, Some(&format!("{path}/{key}")), message, true);
            return None;
        }
    }
    let module = str_of(member(value, "module")).expect("checked");
    let name = str_of(member(value, "name")).expect("checked");
    let matches = owners
        .get(&(PyStr::from(module), name.to_owned()))
        .map_or(&[][..], Vec::as_slice);
    if matches.is_empty() {
        let message = if !modules.iter().any(|m| **m == module) {
            let mut message = pycat!(
                "Source selector module declares no source; modules with sources: ",
                bounded_listing(modules.iter().copied().cloned()),
                "."
            );
            if module.contains('\\') {
                message.push_str(" Module paths use / as the separator.");
            }
            message
        } else {
            let names = owners
                .keys()
                .filter(|(m, _)| *m == module)
                .map(|(_, n)| PyStr::from(n));
            pycat!(
                module,
                " declares no source of the selector's name; its sources: ",
                bounded_listing(names),
                "."
            )
        };
        _error(errors, Some(path), message, true);
        return None;
    }
    if matches.len() != 1 {
        _error(
            errors,
            Some(path),
            "Source selector is absent or ambiguous.",
            true,
        );
        return None;
    }
    Some(matches[0].clone())
}

/// py: `_project/project_sql_emission_contract.py:273`
pub const STORAGE_KEYS: &[(&str, &[&str])] = &[
    ("pg_int2", &["kind"]),
    ("pg_int4", &["kind"]),
    ("pg_int8", &["kind"]),
    ("pg_bool", &["kind"]),
    ("pg_text", &["kind"]),
    ("pg_uuid", &["kind"]),
    ("pg_float8", &["kind"]),
    ("my_smallint", &["kind"]),
    ("my_int", &["kind"]),
    ("my_bigint", &["kind"]),
    ("my_bool01", &["kind"]),
    ("my_uuid_bytes", &["kind"]),
    ("my_double", &["kind"]),
    ("pg_numeric", &["kind", "precision", "scale"]),
    ("my_decimal", &["kind", "precision", "scale"]),
    ("my_varchar", &["kind", "length"]),
    ("pg_timestamp", &["kind", "fractional_seconds"]),
    ("my_datetime", &["kind", "fractional_seconds"]),
    ("pg_date", &["kind"]),
    ("my_date", &["kind"]),
    ("pg_bytea", &["kind"]),
    ("pg_json", &["kind"]),
    ("pg_jsonb", &["kind"]),
    ("my_blob", &["kind"]),
    ("my_varbinary", &["kind", "length"]),
    ("my_json", &["kind"]),
    ("pg_varchar", &["kind", "length"]),
    ("pg_char", &["kind", "length"]),
    ("my_char", &["kind", "length"]),
    ("my_text", &["kind", "length"]),
    ("pg_timestamptz", &["kind", "fractional_seconds"]),
    ("my_timestamp", &["kind", "fractional_seconds"]),
    ("pg_enum", &["kind", "schema", "name"]),
    ("my_enum", &["kind"]),
    ("my_tinyint", &["kind"]),
    ("my_mediumint", &["kind"]),
    ("my_utinyint", &["kind"]),
    ("my_usmallint", &["kind"]),
    ("my_umediumint", &["kind"]),
    ("my_uint", &["kind"]),
    ("my_ubigint", &["kind"]),
    ("my_year", &["kind"]),
];

fn keys_of(
    table: &'static [(&'static str, &'static [&'static str])],
    kind: &str,
) -> Option<&'static [&'static str]> {
    table
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, keys)| *keys)
}

fn kinds(table: &[(&str, &[&str])]) -> String {
    table.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")
}

/// py: `_project/project_sql_emission_contract.py:299`
pub const DOMAIN_KEYS: &[(&str, &[&str])] = &[
    ("int_range", &["kind", "min", "max"]),
    ("bool01", &["kind"]),
    (
        "text",
        &["kind", "max_characters", "encoding", "collation", "padding"],
    ),
    ("decimal", &["kind", "precision", "scale"]),
    ("timestamp", &["kind"]),
    ("uuid", &["kind", "encoding"]),
    ("finite_float", &["kind", "format"]),
    ("date", &["kind"]),
    ("bytes", &["kind"]),
    ("json", &["kind"]),
    ("instant", &["kind"]),
    ("enum", &["kind", "labels"]),
];

/// py: `_project/project_sql_emission_contract.py:311`
pub fn _domain(value: &Value, path: &str, errors: &mut Vec<Arc<InputError>>) -> bool {
    let kind = get_member(value, "kind").and_then(str_of);
    let Some((kind, keys)) = kind.and_then(|k| keys_of(DOMAIN_KEYS, k).map(|keys| (k, keys)))
    else {
        let message = format!("Domain kind must be one of: {}.", kinds(DOMAIN_KEYS));
        _error(errors, Some(path), &message, false);
        return false;
    };
    let Some(value) = _object(value, keys, Some(path), errors) else {
        return false;
    };
    let at = |key: &str| member(value, key);
    let valid = match kind {
        "int_range" => {
            let bound =
                |key: &str| str_of(at(key)).filter(|text| text.len() <= 128 && int_literal(text));
            match (bound("min"), bound("max")) {
                (Some(min), Some(max)) => {
                    let parse = |t: &str| {
                        let (negative, digits) =
                            t.strip_prefix('-').map_or((false, t), |d| (true, d));
                        PyInt::from_decimal(negative, digits).expect("digits")
                    };
                    int_cmp(&parse(min), &parse(max)).is_le()
                }
                _ => false,
            }
        }
        "text" => {
            _integer(at("max_characters"), 0)
                && (["encoding", "collation", "padding"].iter()).all(|k| {
                    _text(at(k))
                        && str_of(at(k)).is_some_and(|text| !text.contains(char::is_control))
                })
        }
        "decimal" => match (at("precision"), at("scale")) {
            (Value::Int(precision), Value::Int(scale)) => {
                _integer(at("precision"), 1)
                    && _integer(at("scale"), 0)
                    && int_cmp(scale, precision).is_le()
            }
            _ => false,
        },
        "uuid" => is_str(at("encoding"), "standard_bytes"),
        "finite_float" => is_str(at("format"), "binary64"),
        "enum" => match at("labels") {
            Value::Array(labels) => {
                !labels.is_empty()
                    && labels.iter().all(_text)
                    && labels
                        .iter()
                        .map(str_of)
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == labels.len()
            }
            _ => false,
        },
        _ => true,
    };
    if !valid {
        _invalid(errors, path);
    }
    valid
}

/// `_domain` where a route checks each value against the declared bounds of a `Decimal`: its domain
/// may have a `min`, a `max` or both, as canonical decimal text that its type holds.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn bounded_domain(value: &Value, path: &str, errors: &mut Vec<Arc<InputError>>) -> bool {
    let bounds = ["min", "max"].map(|key| get_member(value, key));
    if get_member(value, "kind").and_then(str_of) != Some("decimal")
        || bounds.iter().all(Option::is_none)
    {
        return _domain(value, path, errors);
    }
    if !_domain(&without_decimal_bounds(value), path, errors) {
        return false;
    }
    let digits = |key: &str| match get_member(value, key) {
        Some(Value::Int(digits)) => digits.decimal_unlimited().parse::<usize>().ok(),
        _ => None,
    };
    let shape = digits("precision").zip(digits("scale"));
    let units = bounds.map(|bound| match bound {
        None => Some(None),
        Some(bound) => shape
            .zip(str_of(bound))
            .and_then(|((precision, scale), text)| decimal_units(text, precision, scale))
            .map(Some),
    });
    let valid = match &units {
        [Some(Some(min)), Some(Some(max))] => int_cmp(min, max).is_le(),
        [Some(_), Some(_)] => true,
        _ => false,
    };
    if !valid {
        _invalid(errors, path);
    }
    valid
}

/// The value of a canonical decimal text in units of its last place, `scale` places after the
/// point; None for another text or for a value that `Decimal(precision, scale)` does not hold.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn decimal_units(text: &str, precision: usize, scale: usize) -> Option<PyInt> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    let (whole, places) = digits.split_once('.').unwrap_or((digits, "0"));
    let written = digits.len() - whole.len();
    let zero = digits.bytes().all(|b| matches!(b, b'0' | b'.'));
    if !int_literal(whole)
        || whole.starts_with('-')
        || places.is_empty()
        || !places.bytes().all(|b| b.is_ascii_digit())
        || written > scale + 1
        || whole != "0" && whole.len() > precision.checked_sub(scale)?
        || negative && zero
    {
        return None;
    }
    let places = if written == 0 { "" } else { places };
    PyInt::from_decimal(negative, &format!("{whole}{places:0<scale$}"))
}

/// A domain, or the domain in a representation, without the bounds that `bounded_domain` admits:
/// a value's type never depends on them.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn without_decimal_bounds(value: &Value) -> Value {
    let Value::Object(items) = value else {
        return value.clone();
    };
    let decimal = get_member(value, "kind").and_then(str_of) == Some("decimal");
    Value::Object(
        (items.iter())
            .filter(|(key, _)| !(decimal && (key_is(key, "min") || key_is(key, "max"))))
            .map(|(key, item)| {
                let item = if key_is(key, "domain") {
                    without_decimal_bounds(item)
                } else {
                    item.clone()
                };
                (key.clone(), item)
            })
            .collect(),
    )
}

/// `re.fullmatch(r"-?(0|[1-9][0-9]*)", text)`.
fn int_literal(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    digits == "0"
        || (digits.starts_with(|c: char| ('1'..='9').contains(&c))
            && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// py: `_project/project_sql_emission_contract.py:347`
pub fn _representation(value: &Value, path: &str, errors: &mut Vec<Arc<InputError>>) -> bool {
    let Some(value) = _object(
        value,
        &["storage", "nullable", "domain"],
        Some(path),
        errors,
    ) else {
        return false;
    };
    let count = errors.len();
    let storage = member(value, "storage");
    let storage_path = format!("{path}/storage");
    let kind = get_member(storage, "kind").and_then(str_of);
    match kind.and_then(|k| keys_of(STORAGE_KEYS, k)) {
        None => {
            let message = format!("Storage kind must be one of: {}.", kinds(STORAGE_KEYS));
            _error(errors, Some(&storage_path), &message, false);
        }
        Some(keys) => {
            if let Some(items) = _object(storage, keys, Some(&storage_path), errors) {
                let has = |key: &str| keys.contains(&key);
                // So may a `numeric` have no declared digits.
                let open = kind == Some("pg_numeric")
                    && ["precision", "scale"].map(|key| matches!(member(items, key), Value::Null))
                        == [true; 2];
                if has("precision") && !open {
                    let valid = match (member(items, "precision"), member(items, "scale")) {
                        (Value::Int(precision), Value::Int(scale)) => {
                            _integer(member(items, "precision"), 1)
                                && _integer(member(items, "scale"), 0)
                                && int_cmp(scale, precision).is_le()
                        }
                        _ => false,
                    };
                    if !valid {
                        _invalid(errors, &storage_path);
                    }
                }
                // A PostgreSQL `varchar` may have no declared length.
                let unbounded =
                    kind == Some("pg_varchar") && matches!(member(items, "length"), Value::Null);
                if has("length") && !unbounded && !_integer(member(items, "length"), 1) {
                    _invalid(errors, &storage_path);
                }
                if has("schema") {
                    let named = |key| {
                        str_of(member(items, key)).is_some_and(|name| {
                            pietto_semantic::semantic::source_connectors::identifier_valid(
                                name, "postgres", false, true,
                            )
                        })
                    };
                    if !named("schema") || !named("name") {
                        _invalid(errors, &storage_path);
                    }
                }
                if has("fractional_seconds") {
                    let places = member(items, "fractional_seconds");
                    if !_integer(places, 0) || _integer(places, 7) {
                        _invalid(errors, &storage_path);
                    }
                }
            }
        }
    }
    let nullable = member(value, "nullable");
    if !matches!(nullable, Value::Bool(_)) && !is_str(nullable, "unknown") {
        _invalid(errors, &format!("{path}/nullable"));
    }
    _domain(member(value, "domain"), &format!("{path}/domain"), errors);
    errors.len() == count
}

/// py: `_project/project_sql_emission_contract.py:380`: read retained resolution; reuse the
/// existing Decimal rule at preparation only.
pub fn _logical_evidence(
    ast: &Ast,
    field: &ProjectIROutputFieldOccurrence,
    types: Option<&Arc<ProjectTypeSourceResolutionSet>>,
) -> (
    Option<Arc<ProjectResolvedModuleTypeReference>>,
    Option<Id<TypeExpr>>,
    Option<Arc<DecimalPrecisionScale>>,
    Option<Id<EnumDef>>,
) {
    _evidence_logical(ast, &field.evidence, types)
}

/// `_logical_evidence` over a field's `evidence` (it reads nothing else of the field): a JOIN
/// port's field is either occurrence class, and the DuckDB route reads both.
pub fn _evidence_logical(
    ast: &Ast,
    evidence: &pietto_project_core::_project::model::ProjectRowField,
    types: Option<&Arc<ProjectTypeSourceResolutionSet>>,
) -> (
    Option<Arc<ProjectResolvedModuleTypeReference>>,
    Option<Id<TypeExpr>>,
    Option<Arc<DecimalPrecisionScale>>,
    Option<Id<EnumDef>>,
) {
    let (Some(definition), Some(types)) = (evidence.field_def, types) else {
        return (None, None, None, None);
    };
    let mut expression = ast.get(definition).type_expr;
    let mut resolution = None;
    let mut seen = std::collections::HashSet::new();
    loop {
        if !seen.insert(expression) {
            return (resolution, None, None, None);
        }
        let matches: Vec<_> = types
            .environments
            .iter()
            .flat_map(|env| env.find_type_expr(ast, expression))
            .filter(|r| r.reference.type_expr == expression)
            .collect();
        let [current] = &matches[..] else {
            return (resolution, None, None, None);
        };
        if resolution.is_none() {
            resolution = Some(current.clone());
        }
        if current.direct_kind == ProjectResolvedTypeKind::Builtin {
            if current.canonical_name != "Decimal" {
                return (resolution, None, None, None);
            }
            #[cfg(feature = "forge-hooks")]
            crate::_project::forge_hooks::called("contract._decimal_precision_scale_fact");
            let (fact, diagnostic) = _decimal_precision_scale_fact(ast, expression);
            return (
                resolution,
                Some(expression),
                fact.filter(|_| diagnostic.is_none()),
                None,
            );
        }
        let symbol = current.direct_symbol.as_ref();
        expression = match symbol.map(|symbol| &symbol.target_occurrence.definition) {
            Some(OwnerDefinition::Definition(Definition::TypeDef(type_def))) => {
                ast.get(*type_def).base
            }
            Some(OwnerDefinition::Definition(Definition::EnumDef(labels))) => {
                return (resolution, None, None, Some(*labels));
            }
            _ => return (resolution, None, None, None),
        };
    }
}

/// The premise that names the role which reads a PostgreSQL table with row security.
pub const ROW_SECURITY: &str = "row_security";

/// The role of the [`ROW_SECURITY`] premise among `premises` whose scope is the whole source that
/// `is_source` accepts.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn row_security_role(
    premises: &[Arc<Premise>],
    is_source: impl Fn(&PremiseScope) -> bool,
) -> Option<String> {
    let premise = (premises.iter()).find(|p| p.key == ROW_SECURITY && is_source(&p.scope))?;
    str_of(&retained_json(&premise.value)?).map(str::to_owned)
}

/// py: `_project/project_sql_emission_contract.py:417`
pub const LOCAL_KEYS: &[&str] = &[
    "row_domain_matches",
    "read_only_object",
    ROW_SECURITY,
    "value_domain",
    "encoding",
    "collation",
    "padding",
    "comparison_prefix_bytes",
];

/// py: `_project/project_sql_emission_contract.py:426`
pub const STATEMENT_KEYS: &[&str] = &[
    "session_sql_mode",
    "session_time_zone",
    "client_encoding",
    "identifier_case",
    "parameter_protocol",
    "operator_environment",
    "resource_limits",
];

/// Each target starts with its own ceilings. A statement can only lower them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLimits {
    pub sql_bytes: i64,
    pub artifact_bytes: i64,
    pub nodes: i64,
    pub parameters: i64,
    pub columns: i64,
}

impl ResourceLimits {
    pub(super) fn route(columns: i64, parameters: i64) -> Self {
        Self {
            sql_bytes: MAX_SQL_BYTES,
            artifact_bytes: MAX_ARTIFACT_BYTES,
            nodes: MAX_NODES,
            parameters,
            columns,
        }
    }

    pub(super) fn for_server(family: &str) -> Self {
        Self::route(
            if family == "postgres" { 1664 } else { 4096 },
            MAX_PARAMETERS,
        )
    }

    /// Contract binding validates each object before storing its canonical bytes.
    /// Readers of potentially stale records use `checked` instead.
    pub(super) fn bound(self, premises: &[Arc<Premise>]) -> Self {
        self.checked(premises)
            .expect("bound resource limits have validated canonical bytes")
    }

    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub(super) fn checked(mut self, premises: &[Arc<Premise>]) -> Option<Self> {
        for premise in premises {
            if premise.key == "resource_limits" {
                if !matches!(premise.scope, PremiseScope::Statement) {
                    return None;
                }
                self.lower(&retained_json(&premise.value)?)?;
            }
        }
        Some(self)
    }

    /// The contract admits integers wider than i64. Compare first in the input
    /// domain. Only a smaller, nonnegative value needs conversion.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub(super) fn lower(&mut self, value: &Value) -> Option<()> {
        let Value::Object(items) = value else {
            return None;
        };
        if items.is_empty() {
            return None;
        }
        for (key, bound) in items {
            let (Key::Str(key), Value::Int(n)) = (key, bound) else {
                return None;
            };
            let slot = match key.as_str()? {
                "sql_bytes" => &mut self.sql_bytes,
                "artifact_bytes" => &mut self.artifact_bytes,
                "nodes" => &mut self.nodes,
                "parameters" => &mut self.parameters,
                "columns" => &mut self.columns,
                _ => return None,
            };
            if *n < PyInt::from(0) {
                return None;
            }
            if *n < PyInt::from(*slot) {
                *slot = n.decimal_unlimited().parse().ok()?;
            }
        }
        Some(())
    }
}

/// py: `_project/project_sql_emission_contract.py:438`
pub fn validate_resolved_premise(
    key: &Value,
    scope_kind: &str,
    value: &Value,
    path: &str,
    errors: &mut Vec<Arc<InputError>>,
) {
    let name = str_of(key).filter(|k| LOCAL_KEYS.contains(k) || STATEMENT_KEYS.contains(k));
    let Some(key) = name else {
        _invalid(errors, &format!("{path}/key"));
        return;
    };
    let flag = ["row_domain_matches", "read_only_object"].contains(&key);
    if STATEMENT_KEYS.contains(&key) != (scope_kind == "statement")
        || ((flag || key == ROW_SECURITY) && scope_kind == "expression")
    {
        _invalid(errors, &format!("{path}/scope"));
        return;
    }
    let value_path = format!("{path}/value");
    let valid = match key {
        _ if flag => matches!(value, Value::Bool(_)),
        "value_domain" => {
            _domain(value, &value_path, errors);
            true
        }
        "comparison_prefix_bytes" => _integer(value, 1),
        "resource_limits" => ResourceLimits::route(i64::MAX, i64::MAX)
            .lower(value)
            .is_some(),
        _ => _text(value),
    };
    if !valid {
        _invalid(errors, &value_path);
    }
}

/// The JSON step of `prepare_project_sql_emission` (py lines 567-620): the document and its
/// canonical bytes, or the message the contract is rejected with.
///
/// # Errors
/// The rejection message.
pub fn read_contract(data: &[u8]) -> Result<(Value, Vec<u8>), String> {
    let what = "Emission contract";
    let mut hooks = Hooks {
        parse_float: Box::new(_finite),
        parse_int: Hooks::default().parse_int,
        parse_constant: Box::new(_nonfinite),
        object_pairs_hook: Some(Box::new(unique_pairs)),
        costs: [
            HookCost::PythonFunction,
            HookCost::Free,
            HookCost::PythonFunction,
            HookCost::PythonFunction,
        ],
    };
    let document = read_json(data, what, "JSON emission input", &mut hooks)?;
    match canonical(&document) {
        Ok(normalized) => Ok((document, normalized)),
        // canonical()'s: valid UTF-8 JSON with an unpaired `\uD800` escape.
        Err(_) => Err(format!(
            "{what} strings must not hold a lone surrogate escape (\\uD800-\\uDFFF)."
        )),
    }
}

/// The document that messages call `what`, and `input` where it is no JSON; `hooks` say what of JSON
/// it takes.
///
/// # Errors
/// The rejection message.
pub(super) fn read_json(
    data: &[u8],
    what: &str,
    input: &str,
    hooks: &mut Hooks<'_>,
) -> Result<Value, String> {
    let nesting = format!("{what} nests deeper than {MAX_DEPTH} levels.");
    if data.starts_with(b"\xef\xbb\xbf") {
        return Err(format!(
            "{what} starts with a UTF-8 byte-order mark; save it as UTF-8 without BOM."
        ));
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return Err(format!("{what} must be valid UTF-8."));
    };
    // The bound, not json's interpreter-dependent recursion limit, refuses deeper bytes.
    if !pietto_project_base::_project::project_compiled_schema::nests_within(data, MAX_DEPTH) {
        return Err(nesting);
    }
    let parsed = loads(&PyStr::from(text), hooks);
    let document = match parsed {
        Ok(document) => document,
        Err(error) => {
            return Err(match error.kind {
                PyErrorKind::JSONDecodeError => {
                    // `msg: line L column C (char P)`
                    let (msg, position) = error.message.rsplit_once(": line ").expect("position");
                    let (line, rest) = position.split_once(" column ").expect("column");
                    let column = rest.split_once(" (char ").expect("char").0;
                    format!("Invalid {input}: {msg} (line {line}, column {column}).")
                }
                PyErrorKind::RecursionError => nesting,
                _ => match error.message.as_str() {
                    "duplicate key" => format!("{what} repeats a key in one object."),
                    "nonfinite" => format!("{what} numbers must be finite."),
                    "nesting limit" => nesting,
                    message => format!(
                        "Invalid {input}: {}.",
                        message.split_once(';').map_or(message, |(head, _)| head)
                    ),
                },
            });
        }
    };
    let mut pending = vec![(&document, 1)];
    while let Some((value, depth)) = pending.pop() {
        if depth > MAX_DEPTH {
            return Err(nesting);
        }
        match value {
            Value::Object(items) => pending.extend(items.iter().map(|(_, v)| (v, depth + 1))),
            Value::Array(items) => pending.extend(items.iter().map(|v| (v, depth + 1))),
            _ => {}
        }
    }
    Ok(document)
}

/// py: `_project/project_sql_emission_contract.py:465`: PIE-B1007 for a plan whose stages
/// carry more columns than realizing it may generate (each stage column is at least two
/// generated nodes), refused before the quadratic assessment and realization.
pub fn _structure_limit_blocker(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    premises: &[Arc<Premise>],
    family: &str,
) -> Option<Arc<Blocker>> {
    use crate::_project::project_sql_emission_ast::{admitted_row_shape, projection_chain_shape};
    use crate::_project::project_sql_emission_joins::admitted_join_shape;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePortKind;

    let limit = ResourceLimits::for_server(family).bound(premises).nodes;
    let columns = plan
        .stage_ports
        .iter()
        .filter(|port| port.kind == ProjectSQLStagePortKind::Export)
        .count();
    if columns as i64 <= limit / 2
        || projection_chain_shape(ast, plan)
        || !(admitted_row_shape(ast, plan) || admitted_join_shape(ast, plan, family))
    {
        return None;
    }
    Some(Arc::new(Blocker::new(
        "PIE-B1007",
        "generated_structure_limit_exceeded",
        BlockerSubject::Other,
        None,
    )))
}

fn failure(errors: Vec<Arc<InputError>>, diagnostics: &[Arc<Diagnostic>]) -> Preparation {
    Preparation::Failure(Arc::new(PreparationFailure {
        errors,
        diagnostics: diagnostics.to_vec(),
        ..PreparationFailure::default()
    }))
}

fn input_error(kind: &str, message: &str) -> Arc<InputError> {
    Arc::new(InputError {
        kind: kind.to_owned(),
        message: message.into(),
        path: None,
    })
}

/// A family whose contract this module reads.
pub(super) fn server_family(family: &str) -> bool {
    RELEASES.iter().any(|(server, _)| *server == family)
}

/// Validate a contract's header, whose target family is one of `families`, without interrupting
/// collection of the remaining contract errors. Target support is a separate decision.
pub(super) fn contract_header<'d>(
    doc: &'d [(Key, Value)],
    families: impl Fn(&str) -> bool,
    errors: &mut Vec<Arc<InputError>>,
) -> Option<&'d [(Key, Value)]> {
    if !is_str(member(doc, "format"), "pietto.emission-contract.v1") {
        _invalid(errors, "format");
    }
    let target = _object(
        member(doc, "target"),
        &["family", "release"],
        Some("target"),
        errors,
    );
    if let Some(target) = target {
        let family = str_of(member(target, "family"));
        if !family.is_some_and(families) {
            _invalid(errors, "target/family");
        }
        let release = member(target, "release");
        if !_text(release) || str_of(release).is_some_and(|r| py_strip(r) != r) {
            _invalid(errors, "target/release");
        }
    }
    target
}

/// The detail of a refusal that the plan gives.
pub fn unavailable_detail(kind: ProjectSQLPlanBlockerKind) -> &'static str {
    use ProjectSQLPlanBlockerKind as Kind;
    match kind {
        Kind::ExpressionEvidence => "expression_evidence_missing",
        Kind::CallAuthority => "call_evidence_missing",
        Kind::SemanticResultUnsuccessful => "semantic_check_failed",
        Kind::ActiveOutputUnavailable => "output_evidence_missing",
        Kind::StaticSourceUnavailable => "source_evidence_missing",
        Kind::Join => "join_evidence_missing",
        Kind::Group => "group_by_evidence_missing",
        Kind::Satisfying => "group_test_evidence_missing",
        Kind::Window => "window_evidence_missing",
        Kind::Qualify => "qualify_evidence_missing",
        Kind::Distinct => "distinct_evidence_missing",
        Kind::Order => "order_by_evidence_missing",
        Kind::Limit => "limit_evidence_missing",
        Kind::SetOperation => "set_operation_evidence_missing",
        Kind::IrStage => "stage_evidence_missing",
    }
}

/// The detail of rule 5 of DuckDB and SQLite for a declaration without a plan, whose first
/// refusal has this kind. An ORDER BY key is named, since `check` does not type it.
pub(super) fn unplanned_detail(first: Option<ProjectSQLPlanBlockerKind>) -> &'static str {
    match first {
        Some(kind @ ProjectSQLPlanBlockerKind::Order) => unavailable_detail(kind),
        _ => "query_shape_not_admitted",
    }
}

/// py: `_project/project_sql_emission_contract.py:495`. `read_sources_only` (compile_query):
/// once the whole contract is valid and its premises agree, prepare instead its canonical
/// bytes that keep, in contract order, only the sources the plan reads and, wherever declared,
/// the premises scoped to them, their expressions or the statement.
pub fn prepare_project_sql_emission(
    ast: &Arc<Ast>,
    verification: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    target_request: Option<Arc<ProjectSQLTargetRequest>>,
    scalar_meaning: Option<Arc<ScalarMeaningBundle>>,
    read_sources_only: bool,
) -> Preparation {
    prepare_contract(
        ast,
        verification,
        ContractInput::Bytes(data),
        target_request,
        scalar_meaning,
        read_sources_only,
    )
}

/// Only the JSON document and its canonical bytes depend on the opened bytes alone.
pub const CONTRACT_JSON: &str = "project_sql_emission_contract.read_contract";

pub(super) enum ContractInput<'a> {
    Bytes(&'a [u8]),
    /// The opened bytes, and the sources that a trimmed contract keeps beside those read.
    Opened(&'a Arc<Vec<u8>>, &'a [(PyStr, String)]),
}

pub(super) fn prepare_contract(
    ast: &Arc<Ast>,
    verification: &Arc<ProjectSQLPlanVerification>,
    input: ContractInput<'_>,
    target_request: Option<Arc<ProjectSQLTargetRequest>>,
    scalar_meaning: Option<Arc<ScalarMeaningBundle>>,
    read_sources_only: bool,
) -> Preparation {
    #[cfg(feature = "forge-hooks")]
    crate::_project::forge_hooks::called("contract.prepare_project_sql_emission");
    let also_read = match input {
        ContractInput::Bytes(_) => &[],
        ContractInput::Opened(_, also_read) => also_read,
    };
    let roots = "Invalid current planning roots.";
    let mut diagnostics = verification.completed.diagnostics.clone();
    let semantic = &verification.completed.semantic_result;
    // shortcut: every error of the trusted-source check counts as Python's caught
    // AttributeError/TypeError/ValueError; upgrade if a cell shows another class escaping.
    let mut view = None;
    let mut unavailable = None;
    let checked = require_trusted_sources(&semantic.trusted_source_snapshots).is_ok()
        && _require_roots(
            &verification.completed,
            &verification.analysis_bundle,
            &verification.selected_owner,
        )
        .is_ok()
        && match &verification.plan {
            ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlanUnavailable(plan) => {
                unavailable = Some(plan.clone());
                Arc::ptr_eq(&plan.completed, &verification.completed)
                    && Arc::ptr_eq(&plan.analysis_bundle, &verification.analysis_bundle)
                    && Arc::ptr_eq(&plan.selected_owner, &verification.selected_owner)
            }
            ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(_) => {
                view = inspect_project_sql_plan(ast, verification).ok();
                view.is_some()
            }
        };
    if !checked {
        return failure(vec![input_error("emission_selector", roots)], &diagnostics);
    }
    let scalar_meaning = match scalar_meaning {
        None => view.as_ref().and_then(|_| {
            crate::_project::project_scalar_meaning::intrinsic_scalar_meaning(ast, verification)
        }),
        Some(bundle) => {
            let verified = crate::_project::project_scalar_meaning::verify_scalar_meaning(
                ast,
                &bundle,
                verification,
            );
            if let Err(message) = verified {
                let message = format!("Invalid upstream scalar meaning: {message}");
                return failure(
                    vec![input_error("emission_selector", &message)],
                    &diagnostics,
                );
            }
            Some(bundle)
        }
    };
    let data = match input {
        ContractInput::Bytes(bytes) => bytes,
        ContractInput::Opened(bytes, _) => bytes.as_slice(),
    };
    if data.len() as i64 > MAX_INPUT_BYTES {
        let message = "Emission input byte limit or type is invalid.";
        return failure(
            vec![input_error("emission_contract_schema", message)],
            &diagnostics,
        );
    }
    // Only this allocation shares a successful parse within the call. A plan's
    // trimmed input has its own bytes. Bind and verify every owner independently.
    let parsed = match input {
        ContractInput::Bytes(_) => read_contract(data).map(Arc::new),
        ContractInput::Opened(bytes, _) => {
            use pietto_project_base::_project::project_verification_scope::{Subject, shared};
            let subject: Subject = bytes.clone();
            shared(CONTRACT_JSON, &[subject], || read_contract(data))
        }
    };
    let parsed = match parsed {
        Ok(read) => read,
        Err(message) => {
            return failure(
                vec![input_error("emission_contract_schema", &message)],
                &diagnostics,
            );
        }
    };
    let mut errors: Vec<Arc<InputError>> = Vec::new();
    let top = ["format", "target", "sources", "environment"];
    let (document, normalized) = parsed.as_ref();
    let Some(doc) = _object(document, &top, None, &mut errors) else {
        return failure(errors, &diagnostics);
    };
    let target = contract_header(doc, server_family, &mut errors);
    let plan = view.as_ref().map(|v| v.plan.clone());
    let binding = bind_contract(
        ast,
        verification,
        plan.as_deref(),
        doc,
        "relation_rows",
        _representation,
        |index, raw_field, field| {
            let (resolution, expression, decimal, enumeration) =
                _logical_evidence(ast, field, semantic.module_type_source_resolutions.as_ref());
            Arc::new(BoundField {
                ordinal: index as i64,
                name: str_of(member(raw_field, "name"))
                    .expect("checked")
                    .to_owned(),
                column: str_of(member(raw_field, "column"))
                    .expect("checked")
                    .to_owned(),
                representation: canonical_bytes(member(raw_field, "representation")),
                field: field.clone().into(),
                resolution,
                decimal_expression: expression,
                decimal,
                enumeration,
                scalar_meaning: scalar_meaning.clone(),
            })
        },
        &mut errors,
    );
    let sources: Vec<Arc<BoundSource>> = binding
        .sources
        .iter()
        .map(|s| {
            Arc::new(BoundSource {
                owner: s.owner.clone().into(),
                selector: canonical_bytes(s.selector),
                namespace: s.namespace.clone(),
                name: s.name.clone(),
                fields: s.fields.clone(),
                position: s.position as i64,
                row_security: row_security_role(
                    &binding.premises,
                    |scope| matches!(scope, PremiseScope::Source(owner) if Arc::ptr_eq(owner, &s.owner)),
                ),
            })
        })
        .collect();
    let premises = binding.premises.clone();
    if !errors.is_empty() {
        return failure(errors, &diagnostics);
    }
    let target = target.expect("checked");
    let family = str_of(member(target, "family"))
        .expect("checked")
        .to_owned();
    let release = str_of(member(target, "release"))
        .expect("checked")
        .to_owned();
    let mut conflicts: Vec<Arc<Blocker>> = Vec::new();
    let mut prior: IndexMap<((usize, usize), String), Vec<Arc<Premise>>> = IndexMap::new();
    for premise in &premises {
        let bucket = prior
            .entry((premise.scope.key(), premise.key.clone()))
            .or_default();
        if bucket.iter().any(|p| p.value != premise.value) {
            conflicts.push(Arc::new(Blocker::new(
                "PIE-B1005",
                "declared_scope_conflict",
                BlockerSubject::Premise(premise.clone()),
                None,
            )));
        }
        bucket.push(premise.clone());
    }
    if let Some(unavailable) = unavailable {
        let blockers = conflicts
            .into_iter()
            .chain(unavailable.blockers.iter().map(|b| {
                // The refused clause or item where there is one.
                let site = b
                    .site
                    .as_ref()
                    .and_then(|site| blocked_stage_span(ast, site));
                let location = site.or_else(|| {
                    ast.node(pietto_plan::_project::project_sql_plan::owner_definition(
                        &b.owner,
                    ))
                    .span()
                    .cloned()
                });
                // Python's subject is `b.owner`, an occurrence with no kind or position.
                Arc::new(Blocker::new(
                    "PIE-B1003",
                    unavailable_detail(b.kind),
                    BlockerSubject::Other,
                    location,
                ))
            }));
        return Preparation::Failure(Arc::new(PreparationFailure {
            blockers: blockers.collect(),
            diagnostics,
            family: Some(family),
            ..PreparationFailure::default()
        }));
    }
    let view = view.expect("a concrete plan");
    let kept = |selector: &Value| {
        let text = |key: &str| str_of(get_member(selector, key)?);
        (also_read.iter()).any(|(module, name)| {
            text("module").is_some_and(|text| *module == text) && text("name") == Some(name)
        })
    };
    if read_sources_only && conflicts.is_empty() {
        let read: std::collections::HashSet<*const ProjectDeclarationOccurrence> = view
            .plan
            .sources
            .iter()
            .map(|b| Arc::as_ptr(&b.source.owner()))
            .chain(
                (binding.sources.iter())
                    .filter(|s| kept(s.selector))
                    .map(|s| Arc::as_ptr(&s.owner)),
            )
            .collect();
        let trimmed = trimmed_contract(document, &binding, &read);
        return prepare_project_sql_emission(
            ast,
            verification,
            &canonical_bytes(&trimmed),
            target_request,
            scalar_meaning,
            false,
        );
    }
    let plan = view.plan.clone();
    if let Some(structure) = _structure_limit_blocker(ast, &plan, &premises, &family) {
        conflicts.push(structure);
        return Preparation::Failure(Arc::new(PreparationFailure {
            blockers: conflicts,
            diagnostics,
            family: Some(family),
            ..PreparationFailure::default()
        }));
    }
    if let Some(proofs) = crate::_project::project_premises::bound_order_proofs(ast, &plan) {
        let before = diagnostics.len();
        diagnostics.extend(proofs.into_iter().filter_map(|proof| proof.keys.err()));
        if diagnostics.len() > before {
            return Preparation::Failure(Arc::new(PreparationFailure {
                blockers: conflicts,
                diagnostics,
                family: Some(family),
                ..PreparationFailure::default()
            }));
        }
    }
    let foreign = || {
        let message = "Target evidence is foreign or inconsistent.";
        failure(
            vec![input_error("emission_selector", message)],
            &diagnostics,
        )
    };
    let target_family = if family == "postgres" {
        "postgresql"
    } else {
        family.as_str()
    };
    let target_request = match target_request {
        Some(request) => request,
        None => {
            let target = CapabilityProfileTarget::new(
                CapabilityProfileTargetKind::Database,
                target_family,
                &release,
                None,
                None,
            );
            let Ok(target) = target.map(Arc::new) else {
                return foreign();
            };
            match prepare_project_sql_target_request(Some(&target), None, &[], None) {
                Ok(request) => request,
                Err(_) => return foreign(),
            }
        }
    };
    let matches_target = target_request
        .target
        .as_ref()
        .is_some_and(|t| t.family == target_family && t.release == release);
    if !matches_target {
        return foreign();
    }
    let prepared = (|| -> Result<_, Raised> {
        let report = view.requirements(ast)?.verification.clone();
        let source_map = view.source_map(ast)?.verification.clone();
        let assessment = view
            .target_assessment(ast, &target_request, Some(&report))?
            .verification
            .clone();
        let layout = build_emission_layout(ast, verification)?;
        Ok((report, source_map, assessment, layout))
    })();
    let Ok((report, source_map, assessment, layout)) = prepared else {
        return foreign();
    };
    Preparation::Prepared(Arc::new(PreparedEmission {
        arena: ast.clone(),
        verification: verification.clone(),
        accepted_bytes: data.to_vec(),
        normalized_bytes: normalized.clone(),
        family,
        release,
        sources,
        premises,
        target_request,
        report,
        source_map,
        assessment,
        layout,
        input_blockers: conflicts,
        scalar_meaning,
        rewrite: None,
        early: true,
        proven: Default::default(),
    }))
}

/// `getattr(site, "span", None)` of a blocked plan stage: an AST clause's span.
pub fn blocked_stage_span(
    ast: &Ast,
    stage: &pietto_plan::_project::project_sql_plan::ProjectSQLBlockedStage,
) -> Option<Span> {
    use pietto_plan::_project::project_sql_plan::ProjectSQLBlockedStage as S;
    let node = match stage {
        S::JoinClause(id) => id.raw(),
        S::JoinOnClause(id) => id.raw(),
        S::LetBinding(id) => id.raw(),
        S::WhereClause(id) => id.raw(),
        S::GroupByClause(id) => id.raw(),
        S::SatisfyingClause(id) => id.raw(),
        S::NamedWindowDeclaration(id) => id.raw(),
        S::QualifyClause(id) => id.raw(),
        S::SelectItem(id) => id.raw(),
        S::DistinctClause(id) => id.raw(),
        S::OrderByClause(id) => id.raw(),
        S::OrderItem(id) => id.raw(),
        S::LimitClause(id) => id.raw(),
        S::ProjectIRLogicalOperatorOccurrence(_) | S::ProjectIRQueryBlockOperatorOccurrence(_) => {
            return None;
        }
    };
    ast.node(node).span().cloned()
}

/// A source entry a contract binds: its owner, raw selector, relation and fields.
pub struct RawBinding<'d, F> {
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub selector: &'d Value,
    pub namespace: String,
    pub name: String,
    /// Field ordinals must cover this range in shape order for a complete mapping.
    pub(super) shape_width: usize,
    pub fields: Vec<F>,
    pub position: usize,
}

/// The sources and premises of a contract document (`prepare_project_sql_emission` and
/// `read_duckdb_contract` share the reading; each passes its scan value, its representation
/// check and its field builder).
pub struct ContractBinding<'d, F> {
    pub raw_sources: &'d [Value],
    pub environment: &'d [Value],
    pub sources: Vec<RawBinding<'d, F>>,
    pub premises: Vec<Arc<Premise>>,
}

/// The `sources`/`environment` reading of both contract readers, after the target check.
#[allow(clippy::too_many_arguments)]
pub fn bind_contract<'d, F>(
    ast: &Ast,
    verification: &ProjectSQLPlanVerification,
    plan: Option<&ProjectSQLPlan>,
    doc: &'d [(Key, Value)],
    scan: &str,
    representation: fn(&Value, &str, &mut Vec<Arc<InputError>>) -> bool,
    field_of: impl FnMut(usize, &'d [(Key, Value)], &Arc<ProjectIROutputFieldOccurrence>) -> F,
    errors: &mut Vec<Arc<InputError>>,
) -> ContractBinding<'d, F> {
    bind_sources(
        ast,
        &verification.completed.semantic_result.modules,
        &verification.analysis_bundle.root(),
        plan,
        doc,
        scan,
        representation,
        field_of,
        errors,
    )
}

/// A source-only export can bind a contract to the verified root without selecting a plan.
pub fn bind_sources<'d, F>(
    ast: &Ast,
    modules: &[Arc<ProjectLogicalModule>],
    root: &ProjectIRQueryBlockSnapshot,
    plan: Option<&ProjectSQLPlan>,
    doc: &'d [(Key, Value)],
    scan: &str,
    representation: fn(&Value, &str, &mut Vec<Arc<InputError>>) -> bool,
    mut field_of: impl FnMut(usize, &'d [(Key, Value)], &Arc<ProjectIROutputFieldOccurrence>) -> F,
    errors: &mut Vec<Arc<InputError>>,
) -> ContractBinding<'d, F> {
    let raw_sources: &[Value] = match member(doc, "sources") {
        Value::Array(items) if items.len() as i64 <= MAX_SOURCES => items,
        _ => {
            _invalid(errors, "sources");
            &[]
        }
    };
    let environment: &[Value] = match member(doc, "environment") {
        Value::Array(items) => items,
        _ => {
            _invalid(errors, "environment");
            &[]
        }
    };
    let mut owners: IndexMap<(PyStr, String), Vec<Arc<ProjectDeclarationOccurrence>>> =
        IndexMap::new();
    for owner in &root.owners {
        if let OwnerDefinition::Definition(Definition::SourceDef(source)) = &owner.definition {
            let module = modules[owner.module_position as usize].path.clone();
            let name = ast.get(*source).name.to_string();
            owners
                .entry((module, name))
                .or_default()
                .push(owner.clone());
        }
    }
    let mut sources = Vec::new();
    // (raw premise, its path, the source entry it is declared in)
    let mut premise_inputs: Vec<(&Value, String, Option<Arc<ProjectDeclarationOccurrence>>)> =
        environment
            .iter()
            .enumerate()
            .map(|(i, p)| (p, format!("environment/{i}"), None))
            .collect();
    let mut seen_sources = std::collections::HashSet::new();
    let zero = PyInt::from(0);
    let mut field_total = 0usize;
    for (position, raw) in raw_sources.iter().enumerate() {
        let path = format!("sources/{position}");
        let keys = ["selector", "relation", "scan", "fields", "premises"];
        let Some(raw) = _object(raw, &keys, Some(&path), errors) else {
            continue;
        };
        let selector_path = format!("{path}/selector");
        let owner = _selector(member(raw, "selector"), &selector_path, errors, &owners);
        if let Some(owner) = &owner
            && !seen_sources.insert(Arc::as_ptr(owner))
        {
            _error(
                errors,
                Some(&selector_path),
                "Duplicate source description.",
                true,
            );
        }
        let relation_path = format!("{path}/relation");
        let relation = _object(
            member(raw, "relation"),
            &["namespace", "name"],
            Some(&relation_path),
            errors,
        );
        if let Some(relation) = relation
            && !relation.iter().all(|(_, v)| _text(v))
        {
            _invalid(errors, &relation_path);
        }
        if !is_str(member(raw, "scan"), scan) {
            _invalid(errors, &format!("{path}/scan"));
        }
        let Value::Array(raw_fields) = member(raw, "fields") else {
            _invalid(errors, &format!("{path}/fields"));
            continue;
        };
        field_total += raw_fields.len();
        let entries = owner
            .as_ref()
            .map(|o| root.find_owner(o))
            .unwrap_or_default();
        let original: Vec<Arc<ProjectIROutputFieldOccurrence>> = match &entries[..] {
            [ProjectIRQueryBlockEntry::ProjectIRReusedEffectiveOutput(entry)] => {
                entry.active_properties.relational.fields.clone()
            }
            _ => Vec::new(),
        };
        let mut bound_fields = Vec::new();
        let mut ordinals: std::collections::HashSet<&PyInt> = std::collections::HashSet::new();
        let mut columns: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for (j, raw_field) in raw_fields.iter().enumerate() {
            let fp = format!("{path}/fields/{j}");
            let keys = ["ordinal", "name", "column", "representation"];
            let Some(raw_field) = _object(raw_field, &keys, Some(&fp), errors) else {
                continue;
            };
            let start = errors.len();
            let mut index = None;
            let valid = match member(raw_field, "ordinal") {
                Value::Int(o) if o >= &zero => {
                    // Unresolved selectors still require unique, unbounded ordinals.
                    if owner.is_some() {
                        index = o
                            .decimal_unlimited()
                            .parse::<usize>()
                            .ok()
                            .filter(|&i| i < original.len());
                    }
                    (owner.is_none() || index.is_some()) && ordinals.insert(o)
                }
                _ => false,
            };
            if !valid {
                let range = if owner.is_some() && !original.is_empty() {
                    format!(" from 0 to {}.", original.len() - 1)
                } else {
                    " of at least 0.".to_owned()
                };
                let message = format!("Field ordinal must be a unique integer{range}");
                _error(errors, Some(&format!("{fp}/ordinal")), &message, true);
            } else if let Some(index) = index {
                let expected = &original[index].evidence.name;
                if !is_str(member(raw_field, "name"), expected) {
                    let message = format!("Field ordinal {index} must be named {expected}.");
                    _error(errors, Some(&format!("{fp}/name")), &message, true);
                }
            }
            if !_text(member(raw_field, "name")) {
                _invalid(errors, &format!("{fp}/name"));
            }
            let column = member(raw_field, "column");
            match str_of(column) {
                Some(text) if _text(column) && !columns.contains(text) => {
                    columns.insert(text);
                }
                _ => _invalid(errors, &format!("{fp}/column")),
            }
            let representation_path = format!("{fp}/representation");
            representation(
                member(raw_field, "representation"),
                &representation_path,
                errors,
            );
            if errors.len() == start
                && let Some(index) = index
            {
                bound_fields.push(field_of(index, raw_field, &original[index]));
            }
        }
        match member(raw, "premises") {
            Value::Array(items) => premise_inputs.extend(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (p, format!("{path}/premises/{i}"), owner.clone())),
            ),
            _ => _invalid(errors, &format!("{path}/premises")),
        }
        if let (Some(owner), Some(relation)) = (owner, relation) {
            sources.push(RawBinding {
                owner,
                selector: member(raw, "selector"),
                namespace: str_of(member(relation, "namespace"))
                    .unwrap_or_default()
                    .to_owned(),
                name: str_of(member(relation, "name"))
                    .unwrap_or_default()
                    .to_owned(),
                shape_width: original.len(),
                fields: bound_fields,
                position,
            });
        }
    }
    if field_total as i64 > MAX_FIELDS {
        _error(
            errors,
            Some("sources"),
            "Emission field mapping limit exceeded.",
            false,
        );
    }
    // id(site) -> the source owners its reference expressions read
    let mut site_sources: IndexMap<usize, Vec<Arc<ProjectDeclarationOccurrence>>> = IndexMap::new();
    if let Some(plan) = plan {
        let source_owners: IndexMap<&Arc<Ref>, _> = plan
            .sources
            .iter()
            .map(|s| (&s.r#ref, s.source.owner()))
            .collect();
        for (expression, source_port) in reference_source_ports(plan).values() {
            site_sources
                .entry(site_id(&expression.site()))
                .or_default()
                .push(source_owners[&source_port.owner].clone());
        }
    }
    let mut premises: Vec<Arc<Premise>> = Vec::new();
    for (raw, path, enclosing) in &premise_inputs {
        let Some(raw) = _object(raw, &["key", "scope", "value"], Some(path), errors) else {
            continue;
        };
        let start = errors.len();
        let (key, scope, value) = (
            member(raw, "key"),
            member(raw, "scope"),
            member(raw, "value"),
        );
        let unbound_enclosing =
            is_str(scope, "source") && enclosing.is_none() && path.starts_with("sources/");
        let scope_path = format!("{path}/scope");
        let kind = get_member(scope, "kind");
        let mut bound_scope: Option<PremiseScope> = None;
        if is_str(scope, "statement") {
            bound_scope = Some(PremiseScope::Statement);
        } else if is_str(scope, "source") && enclosing.is_some() {
            bound_scope = enclosing.clone().map(PremiseScope::Source);
        } else if kind.is_some_and(|k| is_str(k, "source")) {
            if let Some(items) = _object(scope, &["kind", "selector"], Some(&scope_path), errors) {
                let selector_path = format!("{scope_path}/selector");
                bound_scope = _selector(member(items, "selector"), &selector_path, errors, &owners)
                    .map(PremiseScope::Source);
            }
        } else if kind.is_some_and(|k| is_str(k, "expression")) {
            let keys = ["kind", "source", "site", "context"];
            if let Some(items) = _object(scope, &keys, Some(&scope_path), errors) {
                let source_path = format!("{scope_path}/source");
                let source_owner =
                    _selector(member(items, "source"), &source_path, errors, &owners);
                let mut refs = Vec::new();
                for key_ref in ["site", "context"] {
                    let ref_path = format!("{scope_path}/{key_ref}");
                    let r = _object(
                        member(items, key_ref),
                        &["kind", "position"],
                        Some(&ref_path),
                        errors,
                    );
                    if let Some(r) = r
                        && (!_text(member(r, "kind")) || !_integer(member(r, "position"), 0))
                    {
                        _error(errors, Some(&ref_path), INVALID, true);
                    }
                    refs.push(r);
                }
                if errors.len() == start {
                    let (site_ref, context) =
                        (refs[0].expect("checked"), refs[1].expect("checked"));
                    let same = |r: &Arc<Ref>, items: &[(Key, Value)]| {
                        is_str(member(items, "kind"), r.kind.value())
                            && matches!(member(items, "position"), Value::Int(p) if int_cmp(p, &PyInt::from(r.position)).is_eq())
                    };
                    let matches: Vec<&ProjectSQLSite> = plan
                        .iter()
                        .flat_map(|plan| plan.expression_sites.iter())
                        .filter(|site| {
                            same(site.r#ref(), site_ref) && same(&site_block(site), context)
                        })
                        .collect();
                    if let ([site], Some(source_owner)) = (&matches[..], &source_owner) {
                        let read = site_sources.get(&site_id(site)).is_some_and(|owners| {
                            owners.iter().any(|o| Arc::ptr_eq(o, source_owner))
                        });
                        if read {
                            bound_scope = Some(PremiseScope::Expression(
                                source_owner.clone(),
                                (*site).clone(),
                            ));
                        }
                    }
                }
            }
        }
        if bound_scope.is_none() && errors.len() == start && !unbound_enclosing {
            _error(errors, Some(&scope_path), INVALID, true);
        }
        // An expression's scope is one also where no site binds it.
        let scope_kind = match &bound_scope {
            Some(PremiseScope::Statement) => "statement",
            _ if kind.is_some_and(|k| is_str(k, "expression")) => "expression",
            _ => "source",
        };
        validate_resolved_premise(key, scope_kind, value, path, errors);
        if errors.len() == start && !unbound_enclosing {
            premises.push(Arc::new(Premise {
                position: premises.len() as i64,
                key: str_of(key).expect("checked").to_owned(),
                scope: bound_scope.expect("bound"),
                value: canonical_bytes(value),
            }));
        }
    }
    ContractBinding {
        raw_sources,
        environment,
        sources,
        premises,
    }
}

/// The `read_sources_only` document: in contract order, only the sources the plan reads
/// (`read`) and, wherever declared, the premises scoped to them, their expressions or the
/// statement. Needs a binding without errors (one premise per raw premise, in input order).
pub fn trimmed_contract<F>(
    document: &Value,
    binding: &ContractBinding<'_, F>,
    read: &std::collections::HashSet<*const ProjectDeclarationOccurrence>,
) -> Value {
    let mut bound = binding.premises.iter();
    let mut kept = |raws: &[Value]| -> Vec<Value> {
        raws.iter()
            .filter(|_| {
                let scope = &bound.next().expect("one per raw premise").scope;
                match scope.owner() {
                    None => true,
                    Some(owner) => read.contains(&Arc::as_ptr(owner)),
                }
            })
            .cloned()
            .collect()
    };
    // A kept premise declared in an unread entry is statement or dict-scoped, so it moves to
    // `environment` unchanged.
    let mut environment_kept = kept(binding.environment);
    let mut sources_kept = Vec::new();
    for (raw, source) in binding.raw_sources.iter().zip(&binding.sources) {
        let Value::Object(items) = raw else {
            unreachable!("checked")
        };
        let Value::Array(raw_premises) = member(items, "premises") else {
            unreachable!("checked")
        };
        let premises_kept = kept(raw_premises);
        if read.contains(&Arc::as_ptr(&source.owner)) {
            sources_kept.push(with_member(raw, "premises", Value::Array(premises_kept)));
        } else {
            environment_kept.extend(premises_kept);
        }
    }
    assert!(bound.next().is_none(), "one premise per raw premise");
    with_member(
        &with_member(document, "sources", Value::Array(sources_kept)),
        "environment",
        Value::Array(environment_kept),
    )
}

/// `site.block` of a plan expression site.
pub(crate) fn site_block(site: &ProjectSQLSite) -> Arc<Ref> {
    match site {
        ProjectSQLSite::ProjectSQLExpressionSite(v) => v.block.clone(),
        ProjectSQLSite::ProjectSQLJoinedSite(v) => v.block.clone(),
        ProjectSQLSite::ProjectSQLMatchSite(v) => v.block.clone(),
        ProjectSQLSite::ProjectSQLAggregateSite(v) => v.block.clone(),
        ProjectSQLSite::ProjectSQLQualifySite(v) => v.block.clone(),
    }
}

/// `str.strip()` of whitespace as Python's `str.isspace` defines it.
fn py_strip(text: &str) -> &str {
    text.trim_matches(|c: char| pyvalue::unicode::is_space(u32::from(c)))
}

/// `value | {key: new}` of a dict (the key keeps its place when present).
pub(super) fn with_member(value: &Value, key: &str, new: Value) -> Value {
    let Value::Object(items) = value else {
        unreachable!("a dict")
    };
    let mut items = items.clone();
    match items.iter_mut().find(|(k, _)| key_is(k, key)) {
        Some(slot) => slot.1 = new,
        None => items.push((Key::Str(PyStr::from(key)), new)),
    }
    Value::Object(items)
}

/// py: `_project/project_sql_emission_contract.py:1025`
pub fn source_family(ast: &Ast, source: &ProjectSQLSourceBinding) -> Option<&'static str> {
    connector_family(ast, source.connector)
}

pub(super) fn connector_family(
    ast: &Ast,
    connector: Id<pietto_ast::ast_nodes::CallExpr>,
) -> Option<&'static str> {
    let family = |name: &str| match name {
        "postgres.table" => Some("postgres"),
        "mysql.table" => Some("mysql"),
        _ => None,
    };
    match ast.get(connector).callee {
        NameOrDotted::NameExpr(id) => family(&ast.get(id).name),
        NameOrDotted::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            match parts.iter().map(|p| p.as_ref()).collect::<Vec<&str>>()[..] {
                ["postgres", "table"] => Some("postgres"),
                ["mysql", "table"] => Some("mysql"),
                _ => None,
            }
        }
    }
}

/// py: `_project/project_sql_emission_contract.py:1039`
pub struct CompiledPreparedEmission {
    pub verification:
        Arc<pietto_plan::_project::project_sql_plan_verification::CompiledSQLPlanVerification>,
    pub accepted_bytes: Vec<u8>,
    pub normalized_bytes: Vec<u8>,
    pub family: String,
    pub release: String,
    pub sources: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::BoundSource>>,
    pub premises: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Premise>>,
    /// The lowering's `ScopeUse` of each executed use record, in record order.
    pub bindings: Vec<Arc<crate::_project::project_sql_emission_scopes::ScopeUse>>,
    /// Python's `MappingProxyType` of every plan ref, input-port ref and the plan scope, each
    /// mapped to `None` (no compiled subject has source origins): the keys alone, by identity.
    pub origin_subjects: indexmap::IndexSet<
        Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
    >,
    /// What the program declared of the sources' indexes and parents (`declared_access`).
    pub access: Vec<crate::_project::project_sql_emission_rendering::Access>,
    pub scalar_meaning: Option<Arc<ScalarMeaningBundle>>,
    pub report: Option<
        Arc<pietto_plan::_project::project_sql_plan_requirements::CompiledRequirementReport>,
    >,
}
impl std::fmt::Debug for CompiledPreparedEmission {
    /// The dataclass repr: every other field is `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledPreparedEmission")
            .field("family", &self.family)
            .field("release", &self.release)
            .finish()
    }
}
impl PartialEq for CompiledPreparedEmission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledPreparedEmission {}
impl std::hash::Hash for CompiledPreparedEmission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledPreparedEmission {
    /// py: line 1055
    pub fn plan(&self) -> &Arc<pietto_plan::_project::project_sql_plan::CompiledSQLPlan> {
        &self.verification.plan
    }
}

/// py: `_project/project_sql_emission_contract.py:1059`
/// The source map's subjects (project path; lane compiled adds its request's
/// `origin_subjects`).
pub fn emission_origin_subjects(
    request: &PreparedEmission,
) -> &IndexMap<
    pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
    Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
> {
    &request.source_map.source_map.indexes.subjects
}

/// Opaque `Debug` (the evidence these hold has none), so holders can derive it.
macro_rules! opaque_debug {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
opaque_debug!(
    BoundField,
    BoundSource,
    PreparedEmission,
    PreparationFailure
);

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str, precision: usize, scale: usize) -> Option<String> {
        decimal_units(text, precision, scale).map(|units| units.decimal_unlimited())
    }

    #[test]
    fn a_decimal_bound_is_canonical_text_that_its_type_holds() {
        for (text, precision, scale, expected) in [
            ("0", 12, 2, "0"),
            ("0.00", 12, 2, "0"),
            ("-0.01", 12, 2, "-1"),
            ("1.5", 12, 2, "150"),
            ("9999999999.99", 12, 2, "999999999999"),
            ("0.5", 2, 2, "50"),
            ("-0.99", 2, 2, "-99"),
            ("7", 1, 0, "7"),
        ] {
            assert_eq!(
                units(text, precision, scale).as_deref(),
                Some(expected),
                "{text}"
            );
        }
        for (text, precision, scale) in [
            ("", 12, 2),
            ("-", 12, 2),
            ("-0", 12, 2),
            ("-0.00", 12, 2),
            ("+1", 12, 2),
            ("01", 12, 2),
            (".5", 12, 2),
            ("1.", 12, 2),
            ("1e2", 12, 2),
            (" 1", 12, 2),
            ("1.2.3", 12, 2),
            ("1.234", 12, 2),
            ("10000000000", 12, 2),
            ("1", 2, 2),
            ("1.0", 1, 0),
            ("\u{0661}", 12, 2),
        ] {
            assert_eq!(units(text, precision, scale), None, "{text}");
        }
    }
}
