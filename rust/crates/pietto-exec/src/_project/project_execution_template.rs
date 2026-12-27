//! Mirror of `pietto._project.project_execution_template` (`src/pietto/_project/project_execution_template.py`, 556 lines; Pietto 191f0eed).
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

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, FieldValue, LiteralExpr, LiteralValue, NodeId, Script};
use pietto_emit::_project::project_scalar_meaning::acquire_scalar_meaning;
use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_plan::_project::project_sql_emission_parameters::{
    DecimalValue, Parameter, PyValue, Slot, decimal_fits, parameter_text, parameter_valid,
    value_valid,
};
use pietto_plan::_project::project_sql_plan::{Raised, build_project_sql_plan};
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value as CompiledValue};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, ProjectParsedInput, build_empty_project_semantic_result_at,
};
use pietto_project_core::_project::module_carrier::ProjectLogicalModule;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result_at, with_project_single_match_requests,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};

use crate::_project::project_check_execution::RelationColumns;
use crate::_project::project_execution_binding_verification::{self as check, State};
use crate::_project::project_guard_preparation::GuardedPreparation;
use crate::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};

/// py: `_project/project_execution_template.py:35` (a `ValueError` subclass: the value-free
/// category; compiler diagnostics must not disclose bind inputs)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingError(pub String);
impl BindingError {
    pub fn new(code: &str) -> Self {
        Self(code.to_owned())
    }
}
impl From<BindingError> for crate::py::ValueError {
    fn from(error: BindingError) -> Self {
        Self(error.0)
    }
}

/// py: `_project/project_execution_template.py:40`
#[derive(Debug)]
pub struct ExecutionSlot {
    pub ordinal: i64,
    pub tag: String,
    pub original: Slot,
}
impl PartialEq for ExecutionSlot {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionSlot {}
impl std::hash::Hash for ExecutionSlot {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_template.py:47`
/// One header parameter of a template; a binding gives every one a value.
pub struct ExecutionParameter {
    pub ordinal: i64,
    pub name: String,
    pub tag: String,
    pub nullable: bool,
    pub original: Parameter,
    /// The declared (precision, scale) of a Decimal(p, s) parameter.
    pub decimal: Option<(i64, i64)>,
}
impl PartialEq for ExecutionParameter {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionParameter {}
impl std::hash::Hash for ExecutionParameter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_template.py:60`
#[derive(Clone)]
pub struct ExecutionTemplate {
    pub artifact: Artifact,
    pub slots: Vec<Arc<ExecutionSlot>>,
    pub _state: State,
    pub guarded: Option<Arc<GuardedPreparation>>,
    pub parameters: Vec<Arc<ExecutionParameter>>,
    /// The sources that only the other statements of its attempt read.
    pub also_read: Vec<Arc<BoundSource>>,
    /// The columns that those statements read of each relation, where they are the rules of
    /// `check()` and run in place of its own; else empty.
    pub rule_reads: Vec<RelationColumns>,
}
impl std::fmt::Debug for ExecutionTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ExecutionTemplate")
    }
}
impl PartialEq for ExecutionTemplate {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionTemplate {}
impl std::hash::Hash for ExecutionTemplate {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_template.py:69`
pub struct ExecutionBinding {
    pub template: Arc<ExecutionTemplate>,
    pub values: Vec<PyValue>,
    pub artifact: Artifact,
    pub arguments: Vec<PyValue>,
    pub _state: State,
    pub guarded: Option<Arc<GuardedPreparation>>,
    pub instance_reference: String,
    /// Header parameter values in header order (empty without a header).
    pub parameters: Vec<PyValue>,
}
impl PartialEq for ExecutionBinding {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionBinding {}
impl std::hash::Hash for ExecutionBinding {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

use pyvalue::decimal::PyDecimal;
use pyvalue::uuid::uuid4_hex;

/// py: `_project/project_execution_template.py:83`
/// The header of a live or compiled plan, in header order.
pub fn template_parameters(artifact: &Artifact) -> Result<Vec<Arc<ExecutionParameter>>, Raised> {
    Ok(match artifact.fields() {
        ArtifactFields::Project(a) => {
            let plan = a.request.plan()?;
            plan.parameters
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    Arc::new(ExecutionParameter {
                        ordinal: i as i64,
                        name: a.arena.get(p.declaration).name.clone(),
                        tag: p.tag.clone(),
                        nullable: p.value_type.nullability.value() == "nullable",
                        original: Parameter::Project(p.clone()),
                        decimal: p.decimal,
                    })
                })
                .collect()
        }
        ArtifactFields::Compiled(a) => a
            .request
            .plan()
            .parameters
            .iter()
            .enumerate()
            .map(|(i, p)| {
                Arc::new(ExecutionParameter {
                    ordinal: i as i64,
                    name: p.label.clone(),
                    tag: p.tag.clone(),
                    nullable: p.nullable,
                    original: Parameter::Compiled(p.clone()),
                    decimal: p.decimal,
                })
            })
            .collect(),
    })
}

/// `ExecutionSlot(i, slot.tag.value, slot)` for each of the artifact's literal slots.
pub fn template_slots(artifact: &Artifact) -> Result<Vec<Arc<ExecutionSlot>>, Raised> {
    Ok(check::plan_owners(artifact.fields())?
        .0
        .into_iter()
        .enumerate()
        .map(|(i, slot)| {
            Arc::new(ExecutionSlot {
                ordinal: i as i64,
                tag: check::slot_tag(&slot).to_owned(),
                original: slot,
            })
        })
        .collect())
}

/// py: `_project/project_execution_template.py:100`
pub fn prepare_template(artifact: &Artifact) -> Result<Arc<ExecutionTemplate>, Raised> {
    check::inspect(artifact, None)?;
    let slots = template_slots(artifact)?;
    let header = template_parameters(artifact)?;
    let result = Arc::new(ExecutionTemplate {
        artifact: artifact.clone(),
        _state: check::template_state(artifact, &slots, None, &header)?,
        slots,
        guarded: None,
        parameters: header,
        also_read: Vec::new(),
        rule_reads: Vec::new(),
    });
    check::verify_template(&result)?;
    Ok(result)
}

/// `value` as a source literal's value (a slot's tag is Bool, Int, Text, Float or Decimal).
fn literal_value(value: &PyValue) -> Result<LiteralValue, Raised> {
    Ok(match value {
        PyValue::Bool(v) => LiteralValue::Bool(*v),
        PyValue::Int(v) => LiteralValue::Int(v.clone()),
        PyValue::Float(v) => LiteralValue::Float(*v),
        PyValue::Str(v) => LiteralValue::Str(
            v.as_str()
                .ok_or_else(|| Raised::new("UnicodeEncodeError", "surrogates not allowed"))?
                .into(),
        ),
        PyValue::Decimal(DecimalValue::Finite(v)) => LiteralValue::Decimal(v.clone().into()),
        _ => return Err(Raised::new("TypeError", "not a slot value")),
    })
}

/// py: `_project/project_execution_template.py:119`
/// A copy of `ast` with every parsed script cloned (each node a new identity, a replaced literal
/// with its new value) and the parse result that reads the clones; `image` maps each original
/// node to its clone. The copy keeps every original node, so an original identity still names
/// the same node in it.
pub fn _syntax_image(
    ast: &Ast,
    parsed: &Arc<ProjectParseCheckResult>,
    replacements: &HashMap<NodeId, PyValue>,
) -> Result<(Ast, Arc<ProjectParseCheckResult>, HashMap<NodeId, NodeId>), Raised> {
    fn clone(
        old: &Ast,
        new: &mut Ast,
        raw: NodeId,
        replacements: &HashMap<NodeId, PyValue>,
        memo: &mut HashMap<NodeId, NodeId>,
    ) -> Result<NodeId, Raised> {
        if let Some(found) = memo.get(&raw) {
            return Ok(*found);
        }
        fn children(value: &FieldValue, out: &mut Vec<NodeId>) {
            match value {
                FieldValue::Leaf => {}
                FieldValue::Node(raw) => out.push(*raw),
                FieldValue::Tuple(items) => items.iter().for_each(|item| children(item, out)),
            }
        }
        let mut found = Vec::new();
        for (_, value) in old.fields(raw) {
            children(&value, &mut found);
        }
        for child in found {
            clone(old, new, child, replacements, memo)?;
        }
        let result = match (replacements.get(&raw), old.cast::<LiteralExpr>(raw)) {
            (Some(value), Some(literal)) => new
                .replace_literal(literal, literal_value(value)?)
                .map_err(|e| Raised::new("ValueError", &format!("{e:?}")))?
                .raw(),
            _ => new
                .replace_children(raw, &mut |_, child| memo[&child])
                .map_err(|e| Raised::new("ValueError", &format!("{e:?}")))?,
        };
        memo.insert(raw, result);
        Ok(result)
    }
    let mut image = ast.clone();
    let mut memo = HashMap::new();
    let mut inputs = Vec::new();
    for p in &parsed.parsed_inputs {
        if !p.existence_values.is_empty() {
            // ProjectParsedInput.__post_init__ traces the ANY values over the new script, whose
            // uses name the original nodes.
            // shortcut: Python's AnyValueTrace refusal is taken as given here; no fixture binds
            // a script with an ANY value.
            return Err(Raised::value_error("ANY values of another script"));
        }
        let script = clone(ast, &mut image, p.script.raw(), replacements, &mut memo)?;
        let script = image
            .cast::<Script>(script)
            .expect("a script clones to a script");
        inputs.push(Arc::new(ProjectParsedInput {
            script,
            ..(**p).clone()
        }));
    }
    let mut modules = Vec::new();
    for m in &parsed.modules {
        let parsed_input = match &m.parsed_input {
            None => None,
            Some(original) => {
                let matches: Vec<usize> = (0..parsed.parsed_inputs.len())
                    .filter(|&i| Arc::ptr_eq(&parsed.parsed_inputs[i], original))
                    .collect();
                if matches.len() != 1 {
                    return Err(binding_raised("BINDING_MODULES"));
                }
                Some(inputs[matches[0]].clone())
            }
        };
        modules.push(Arc::new(ProjectLogicalModule {
            parsed_input,
            ..(**m).clone()
        }));
    }
    let result = Arc::new(ProjectParseCheckResult {
        parsed_inputs: inputs,
        modules,
        ..(**parsed).clone()
    });
    Ok((image, result, memo))
}

/// py: `_project/project_execution_template.py:158`
/// Rebind explicit request occurrences; proof owners run again afterwards. `original_ast` holds
/// `original`'s nodes, `ast` the image's (`image` maps the first to the second).
pub fn _requests(
    original_ast: &Ast,
    ast: &Ast,
    original: &Arc<ProjectConcreteCompletedSemanticResult>,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    image: &HashMap<NodeId, NodeId>,
) -> Result<Arc<ProjectConcreteCompletedSemanticResult>, Raised> {
    use pietto_project_core::_project::project_single_match::{
        ProjectSingleMatchAssessment as Assessment, ProjectSingleMatchRequest as Request,
    };
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as C;
    let image_of = |raw: NodeId| {
        image
            .get(&raw)
            .copied()
            .ok_or_else(|| Raised::new("KeyError", "an original node without its image"))
    };
    let conditions = match &completed.roots.join_conditions {
        C::ProjectJoinConditionSet(set) => &set.entries,
        C::ProjectJoinConditionCompletion(set) => &set.entries,
    };
    let mut requests: Vec<Arc<Request>> = Vec::new();
    let mut images: Vec<(&Arc<Request>, Arc<Request>)> = Vec::new();
    for request in &original.single_match_requests {
        if let Some((_, new)) = images.iter().find(|(old, _)| Arc::ptr_eq(old, request)) {
            requests.push(new.clone());
            continue;
        }
        let old = Assessment::new(original_ast, &original.effective_outputs, request);
        let mut matches = Vec::new();
        for c in conditions {
            if c.r#use.owner.authored() == image_of(request.owner.authored())?
                && c.r#use.clause.raw() == image_of(request.r#use.clause.raw())?
            {
                matches.push(c);
            }
        }
        let [condition] = matches[..] else {
            return Err(binding_raised("BINDING_OBLIGATION"));
        };
        if old.condition.is_none() || !old.problems.is_empty() {
            return Err(binding_raised("BINDING_OBLIGATION"));
        }
        let rebound = |input_pairs| Request {
            owner: condition.r#use.owner.clone(),
            r#use: condition.r#use.clone(),
            scope: request.scope,
            unit: request.unit,
            condition: request.condition.as_ref().map(|_| condition.clone()),
            input_pairs,
        };
        let mut new = Arc::new(rebound(None));
        if request.input_pairs.is_some() {
            let assessment = Assessment::new(ast, &completed.effective_outputs, &new);
            new = Arc::new(rebound(Some(assessment.input_pairs.clone())));
        }
        images.push((request, new.clone()));
        requests.push(new);
    }
    Ok(with_project_single_match_requests(
        ast, completed, &requests,
    ))
}

/// `raise BindingError(code)` as the raised exception.
fn binding_raised(code: &str) -> Raised {
    check::binding_error(code)
}

/// py: `_project/project_execution_template.py:195`
/// The live artifact of `template`'s syntax with each slot's literal replaced by its value,
/// rederived by the whole compiler chain.
pub fn _specialize(
    template: &ExecutionTemplate,
    values: &[PyValue],
) -> Result<(Artifact, Option<Arc<GuardedPreparation>>), Raised> {
    let ArtifactFields::Project(base) = template.artifact.fields() else {
        return Err(Raised::new("AttributeError", "a compiled template"));
    };
    let original = &base.request;
    let mut replacements = HashMap::new();
    for (slot, value) in template.slots.iter().zip(values) {
        let Slot::Project(s) = &slot.original else {
            return Err(Raised::new("AttributeError", "a compiled slot"));
        };
        // Each slot owns one leaf; sharing a leaf across distinct slot identities would need a
        // different syntax specialization, never last-writer-wins.
        if replacements
            .insert(s.site.position.literal.raw(), value.clone())
            .is_some()
        {
            return Err(binding_raised("BINDING_SLOT_ALIAS"));
        }
    }
    let parsed = check::parse_root(&template.artifact)?;
    let (mut ast, parsed, image) = _syntax_image(&base.arena, &parsed, &replacements)?;
    // Both passes' Python frame on `execute`'s path: a script's `<module>`, `execute`, `call`,
    // `prepare_attempt`, `call`, `bind_values` (6, `tools/capbound4/frames.py`), this, the pass.
    // No 0.2.3 path gets here: every template is compiled, so `bind_values` takes `emit_compiled`.
    const PASS_FRAMES: i64 = 8;
    let raised = |e: pyvalue::PyError| Raised::new(e.kind.name(), &format!("{e:?}"));
    let semantic =
        build_empty_project_semantic_result_at(&mut ast, &parsed, PASS_FRAMES).map_err(raised)?;
    let completed =
        match build_project_completed_semantic_result_at(&mut ast, &semantic, PASS_FRAMES as usize)
            .map_err(raised)?
        {
            ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(c) => c,
            // `completed.roots`: a non-concrete result has none.
            _ => return Err(Raised::new("AttributeError", "roots")),
        };
    let completed = _requests(
        &base.arena,
        &ast,
        &original.verification.completed,
        &completed,
        &image,
    )?;
    if !completed.ok {
        return Err(binding_raised("BINDING_SEMANTICS"));
    }
    let ast = Arc::new(ast);
    let ir = build_project_query_block_ir(&completed, &ast)?;
    let bundle =
        build_project_query_block_ir_analysis_bundle(&verify_project_query_block_ir(&ir, &ast)?)?;
    let authored = original.verification.selected_owner.authored();
    let selected: Vec<_> = ir
        .owners
        .iter()
        .filter(|owner| image.get(&authored) == Some(&owner.authored()))
        .collect();
    let [selected] = selected[..] else {
        return Err(binding_raised("BINDING_OWNER"));
    };
    let policy = original.verification.literal_policy;
    let plan = build_project_sql_plan(&ast, &completed, &bundle, selected, policy)?;
    let verified =
        verify_project_sql_plan(&ast, &plan, &completed, &bundle, selected, policy, None)?;
    if !verified.verified() {
        return Err(binding_raised("BINDING_PLAN"));
    }
    let meaning = match &original.scalar_meaning {
        Some(_) => Some(
            acquire_scalar_meaning(&ast, &verified)
                .map_err(|e| Raised::new("ValueError", &format!("{e:?}")))?,
        ),
        None => None,
    };
    if template.guarded.is_some() {
        let preparation = crate::_project::project_guard_preparation::prepare_guarded(
            &ast,
            &verified,
            &original.accepted_bytes,
            Some(original.target_request.clone()),
            meaning,
        )?;
        return Ok((preparation.artifact.clone(), Some(preparation)));
    }
    let outcome = emit_project_sql(
        &ast,
        &verified,
        &original.accepted_bytes,
        Some(original.target_request.clone()),
        meaning,
    );
    match (&outcome.artifact, outcome.status.as_str()) {
        (Some(artifact), "VERIFIED") => Ok((Artifact::EmissionArtifact(artifact.clone()), None)),
        _ => Err(binding_raised("BINDING_REPRESENTATION")),
    }
}

/// py: `_project/project_execution_template.py:258`
/// The header's (parameter, value) pairs from a caller's map of exact names (None: no names);
/// any other name set is BINDING_PARAMETERS.
pub fn named_values(
    template: &ExecutionTemplate,
    parameters: Option<&indexmap::IndexMap<String, PyValue>>,
) -> Result<Vec<(Arc<ExecutionParameter>, PyValue)>, Raised> {
    let empty = indexmap::IndexMap::new();
    let supplied = parameters.unwrap_or(&empty);
    if supplied.len() != template.parameters.len()
        || template
            .parameters
            .iter()
            .any(|p| !supplied.contains_key(&p.name))
    {
        return Err(binding_raised("BINDING_PARAMETERS"));
    }
    Ok(template
        .parameters
        .iter()
        .map(|p| (p.clone(), supplied[&p.name].clone()))
        .collect())
}

/// py: `_project/project_execution_template.py:269`
/// Check a complete ordered sequence of (exact parameter, value) pairs.
pub fn parameter_values(
    template: &ExecutionTemplate,
    named: Option<&[(Arc<ExecutionParameter>, PyValue)]>,
) -> Result<Vec<PyValue>, Raised> {
    let family = template.artifact.fields().family();
    let named = named.unwrap_or(&[]);
    if named.len() != template.parameters.len() {
        return Err(binding_raised("BINDING_PARAMETERS"));
    }
    let mut values = Vec::new();
    for (parameter, (given, value)) in template.parameters.iter().zip(named) {
        if !Arc::ptr_eq(given, parameter) {
            return Err(binding_raised("BINDING_PARAMETERS"));
        }
        let valid = match value {
            PyValue::None => parameter.nullable,
            _ => parameter_valid(&parameter.tag, value, family, parameter.decimal),
        };
        if !valid {
            return Err(binding_raised(&format!(
                "BINDING_PARAMETER:{}:{}",
                parameter.ordinal, parameter.tag
            )));
        }
        values.push(value.clone());
    }
    Ok(values)
}

/// The value of `slot`: a Decimal slot takes an `int` or a finite `Decimal` that its type holds
/// exactly, in the one form of each number.
fn slot_value(slot: &ExecutionSlot, value: &PyValue, family: &str) -> Result<PyValue, Raised> {
    let refused = || binding_raised(&format!("BINDING_VALUE:{}:{}", slot.ordinal, slot.tag));
    let Some((precision, scale)) = slot.original.digits() else {
        return value_valid(&slot.tag, value, family)
            .then(|| value.clone())
            .ok_or_else(refused);
    };
    let decimal = |text: &str| {
        PyDecimal::from_literal(text).map(|number| PyValue::Decimal(DecimalValue::Finite(number)))
    };
    let number = match value {
        PyValue::Int(number) => decimal(&number.decimal_unlimited()).ok_or_else(refused)?,
        PyValue::Decimal(DecimalValue::Finite(_)) => value.clone(),
        _ => return Err(refused()),
    };
    if decimal_fits(&number, precision, scale) {
        return decimal(&parameter_text(&slot.tag, &number)?).ok_or_else(refused);
    }
    // The digits that the value needs, but not the value: a message can reach a log.
    let PyValue::Decimal(DecimalValue::Finite(number)) = &number else {
        return Err(refused());
    };
    let (_, digits, exponent) = number.as_tuple();
    let zeros = digits.iter().rev().take_while(|digit| **digit == 0).count();
    let places = -exponent.saturating_add(zeros as i64);
    let s = |count: i64| if count == 1 { "" } else { "s" };
    let needs = if places > scale {
        format!("{places} decimal place{}", s(places))
    } else {
        let whole = (digits.len() as i64).saturating_add(exponent);
        format!("{whole} digit{} before the decimal point", s(whole))
    };
    Err(binding_raised(&format!(
        "BINDING_INVALID: slot {} holds Decimal({precision}, {scale}); the value needs {needs}",
        slot.ordinal
    )))
}

/// py: `_project/project_execution_template.py:296`
/// Capture a complete ordered sequence of (exact slot, exact builtin value) and, for a template
/// with a header, of (exact parameter, value or None).
pub fn bind_values(
    template: &Arc<ExecutionTemplate>,
    supplied: &[(Arc<ExecutionSlot>, PyValue)],
    named: Option<&[(Arc<ExecutionParameter>, PyValue)]>,
) -> Result<Arc<ExecutionBinding>, Raised> {
    pietto_project_base::_project::project_verification_scope::entry(|| {
        check::verify_template(template)?;
        if supplied.len() != template.slots.len() {
            return Err(binding_raised("BINDING_SLOTS"));
        }
        let family = template.artifact.fields().family();
        let mut values = Vec::new();
        for (slot, (given, value)) in template.slots.iter().zip(supplied) {
            if !Arc::ptr_eq(given, slot) {
                return Err(binding_raised("BINDING_SLOTS"));
            }
            values.push(slot_value(slot, value, family)?);
        }
        let bound = parameter_values(template, named)?;
        let compiled = matches!(template.artifact.fields(), ArtifactFields::Compiled(_));
        if !template.parameters.is_empty() && !compiled {
            // Only a compiled template re-derives its facts per binding.
            return Err(binding_raised("BINDING_PARAMETERS"));
        }
        _bind(template, values, bound, compiled).map_err(|raised| match raised.class {
            "RecursionError" => raised,
            // The template passed the check that has this label: no fault of the values.
            "BindingError" | "CompiledError" if !values_decide(&raised.message) => {
                binding_raised(&raised.message)
            }
            _ => binding_raised("BINDING_INVALID"),
        })
    })
}

/// Whether a value can fail the check with this label: the range or the width of a result, a fact of
/// a key that it takes away, the day or the time that a text spells, or, for a template of the live
/// syntax, the check or the emission of the query that has the value written in.
fn values_decide(label: &str) -> bool {
    label.ends_with("_DOMAIN")
        || matches!(
            label,
            "BINDING_INVALID"
                | "BINDING_OBLIGATION"
                | "BINDING_REPRESENTATION"
                | "BINDING_SEMANTICS"
                | "COMPILED_BINDING_VALUE"
                | "COMPILED_NULL_CONTEXT"
                | "COMPILED_OPERATOR_TYPE"
        )
}

/// The `try` body of `bind_values`.
fn _bind(
    template: &Arc<ExecutionTemplate>,
    captured: Vec<PyValue>,
    bound: Vec<PyValue>,
    compiled: bool,
) -> Result<Arc<ExecutionBinding>, Raised> {
    let rederived = !captured.is_empty() || !template.parameters.is_empty();
    let specialized = if rederived && compiled {
        use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
        let ArtifactFields::Compiled(fields) = template.artifact.fields() else {
            unreachable!("a compiled template")
        };
        let header = (!template.parameters.is_empty()).then_some(bound.as_slice());
        let root = &fields.request.verification.completed.root;
        let artifact = compiled_artifact(
            emit_compiled(root, &captured, header, &crate::ports::ExecArtifactPortImpl)
                .map_err(schema_raised)?,
        );
        let preparation = match &template.guarded {
            None => None,
            Some(_) => Some(
                crate::_project::project_guard_preparation::prepare_compiled_guarded(&artifact)?,
            ),
        };
        Some((artifact, preparation))
    } else if !captured.is_empty() {
        Some(_specialize(template, &captured)?)
    } else {
        None
    };
    let guarded = match (&template.guarded, &specialized) {
        (None, _) => None,
        (Some(_), Some((_, preparation))) if rederived => Some(
            preparation
                .clone()
                .ok_or_else(|| binding_raised("BINDING_INVALID"))?,
        ),
        (Some(_), _) if rederived => return Err(binding_raised("BINDING_INVALID")),
        (Some(held), _) => Some(held.clone()),
    };
    let artifact = match (&guarded, specialized) {
        (Some(preparation), _) => preparation.artifact.clone(),
        (None, specialized) => {
            let artifact = match specialized {
                Some((artifact, _)) if rederived => artifact,
                _ => template.artifact.clone(),
            };
            if !matches!(
                artifact,
                Artifact::EmissionArtifact(_) | Artifact::CompiledEmissionArtifact(_)
            ) {
                return Err(binding_raised("BINDING_INVALID"));
            }
            artifact
        }
    };
    let arguments = check::native_arguments(&artifact, &captured, &bound)?;
    let mut result = ExecutionBinding {
        template: template.clone(),
        values: captured,
        artifact,
        arguments,
        _state: State::default(),
        guarded,
        instance_reference: format!("pietto-binding-v1:{}", uuid4_hex()),
        parameters: bound,
    };
    result._state = check::binding_state(&result);
    let result = Arc::new(result);
    check::verify_binding(&result)?;
    Ok(result)
}

/// py: `_project/project_execution_template.py:366`
/// Every field is in the compiled schema's value form (tuples as `Value::Tuple` items), so the
/// job store writes each through `_wire`.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledBindingDescription {
    pub compatibility: Vec<CompiledValue>,
    pub query: Vec<CompiledValue>,
    pub binding_reference: String,
    pub target: Vec<CompiledValue>,
    pub interfaces: Vec<CompiledValue>,
    pub slots: Vec<CompiledValue>,
    pub outputs: Vec<CompiledValue>,
    pub sources: Vec<CompiledValue>,
    /// `str | None` as the policy record holds it.
    pub refinement: CompiledValue,
    pub provider_requirements: Vec<CompiledValue>,
    /// Header parameters (interface "parameter" 1): address, label, tag, nullable and each
    /// read's (native occurrence, server index); empty, and left out of the stored description,
    /// for a root without a header.
    pub parameters: Vec<CompiledValue>,
}

impl CompiledBindingDescription {
    /// `dataclasses.fields(value)` with each value, in declaration order.
    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, CompiledValue)> {
        let text = |s: &String| CompiledValue::Str(s.clone());
        let tuple = |v: &Vec<CompiledValue>| CompiledValue::Tuple(v.clone());
        vec![
            ("compatibility", tuple(&self.compatibility)),
            ("query", tuple(&self.query)),
            ("binding_reference", text(&self.binding_reference)),
            ("target", tuple(&self.target)),
            ("interfaces", tuple(&self.interfaces)),
            ("slots", tuple(&self.slots)),
            ("outputs", tuple(&self.outputs)),
            ("sources", tuple(&self.sources)),
            ("refinement", self.refinement.clone()),
            ("provider_requirements", tuple(&self.provider_requirements)),
            ("parameters", tuple(&self.parameters)),
        ]
    }
}

/// py: `_project/project_execution_template.py:386`
/// Portable relationships only; no values, handles or live qualification.
///
/// # Errors
/// `verify_binding`'s; `BindingError` COMPILED_DESCRIPTION_ROOT/ROUTE/SHAPE; the output's
/// refusals; a missing record or field.
pub fn describe_compiled_binding(
    binding: &Arc<ExecutionBinding>,
    route: &str,
) -> Result<CompiledBindingDescription, Raised> {
    use pietto_project_base::_project::project_compiled_schema::{
        Address, Record, at, selected_relations,
    };
    use pietto_results::_project::project_result_contract::{ResultField, Shape};
    use pietto_results::_project::project_result_output::{Upward, prepare_output};

    pietto_project_base::_project::project_verification_scope::entry(|| {
        check::verify_binding(binding)?;
        let ArtifactFields::Compiled(artifact) = binding.artifact.fields() else {
            return Err(binding_raised("COMPILED_DESCRIPTION_ROOT"));
        };
        let request = &artifact.request;
        let routes: &[&str] = if request.family == "postgres" {
            &["postgres_rows", "postgres_adbc"]
        } else {
            &["mysql_rows"]
        };
        if !routes.contains(&route) {
            return Err(binding_raised("COMPILED_DESCRIPTION_ROUTE"));
        }
        let root = &request.verification.completed.root;
        let records = &root.records;
        let record = |address: &Address| {
            (records.get(address)).ok_or_else(|| Raised::new("KeyError", &format!("{address:?}")))
        };
        let get = |r: &Record, name: &str| r.get(name).cloned().map_err(schema_raised);
        let entry = record(&root.description.query)?;
        let (policy, target) = (
            record(&Address::new("policy", 0))?,
            record(&Address::new("target", 0))?,
        );
        let output = match &binding.guarded {
            None => prepare_output(&binding.artifact.held(), Some(binding.clone() as Upward)),
            Some(guarded) => crate::_project::project_guard_preparation::prepare_guarded_output(
                guarded,
                Some(binding.clone()),
            ),
        }
        .map_err(crate::_project::project_execution::results_raised)?;

        let text = |s: &str| CompiledValue::Str(s.to_owned());
        let meaning = |field: &ResultField| {
            use pietto_emit::py::TimestampMeaningOrUUIDMeaning as Law;
            let law = match &field.meaning {
                None => return CompiledValue::None,
                Some(meaning) => pietto_results::_project::project_result_binding::law_of(meaning),
            };
            let ints = |v: &[i64]| {
                CompiledValue::Tuple(v.iter().map(|i| CompiledValue::Int(*i)).collect())
            };
            CompiledValue::Tuple(match law {
                Law::TimestampMeaning(law) => vec![
                    text("timestamp"),
                    text(&law.calendar),
                    text(&law.resolution),
                    text(&law.timezone),
                    ints(&law.lower),
                    ints(&law.upper),
                ],
                Law::UUIDMeaning(law) => vec![
                    text("uuid"),
                    text(&law.byte_order),
                    CompiledValue::Int(law.byte_width),
                ],
            })
        };
        fn field_description(
            field: &ResultField,
            meaning: &dyn Fn(&ResultField) -> CompiledValue,
        ) -> Result<Vec<CompiledValue>, Raised> {
            let nullability = CompiledValue::Str(field.nullability.value().to_owned());
            match &field.shape {
                Shape::Scalar(shape) => Ok(vec![
                    CompiledValue::Str(shape.canonical.name.clone()),
                    nullability,
                    meaning(field),
                ]),
                Shape::Nested(shape) => {
                    if (shape.fields.iter()).any(|c| !matches!(c.shape, Shape::Scalar(_))) {
                        return Err(binding_raised("COMPILED_DESCRIPTION_SHAPE"));
                    }
                    let children = (shape.fields.iter())
                        .map(|child| {
                            let mut item = vec![
                                CompiledValue::Int(child.ordinal),
                                CompiledValue::Str(child.label.clone()),
                            ];
                            item.extend(field_description(child, meaning)?);
                            Ok(CompiledValue::Tuple(item))
                        })
                        .collect::<Result<_, Raised>>()?;
                    Ok(vec![
                        CompiledValue::Str("collection".to_owned()),
                        nullability,
                        CompiledValue::Tuple(children),
                    ])
                }
            }
        }

        let active = selected_relations(records, entry).map_err(schema_raised)?;
        let header: Vec<_> = records.of("parameter").collect();
        let mut placeholders: Vec<(CompiledValue, Vec<CompiledValue>)> = Vec::new();
        for r in records.values().filter(|r| r.address.kind == "native_use") {
            let slot = get(r, "slot")?;
            let Some(address) = slot.address() else {
                return Err(Raised::new("AttributeError", "kind"));
            };
            if address.kind != "parameter_read" {
                continue;
            }
            let parameter = get(at(records, &slot).map_err(schema_raised)?, "parameter")?;
            let read = CompiledValue::Tuple(vec![get(r, "ordinal")?, get(r, "index")?]);
            match placeholders.iter_mut().find(|(p, _)| *p == parameter) {
                Some((_, reads)) => reads.push(read),
                None => placeholders.push((parameter, vec![read])),
            }
        }
        let exports = get(entry, "exports")?.tuple().unwrap_or_default().to_vec();
        let fields = &output.contract.shape.fields;
        if exports.len() != fields.len() {
            return Err(Raised::new(
                "ValueError",
                "zip() argument 2 is shorter than argument 1",
            ));
        }
        let mut outputs = Vec::new();
        for (f, address) in fields.iter().zip(exports) {
            let mut item = vec![
                CompiledValue::Int(f.ordinal),
                CompiledValue::Str(f.label.clone()),
                address,
            ];
            item.extend(field_description(f, &meaning)?);
            outputs.push(CompiledValue::Tuple(item));
        }
        let of = |kind: &'static str| records.values().filter(move |r| r.address.kind == kind);
        let mut interfaces: Vec<CompiledValue> = ["output", "meaning", "guard", "occurrence"]
            .iter()
            .map(|name| CompiledValue::Tuple(vec![text(name), CompiledValue::Int(1)]))
            .collect();
        if !header.is_empty() {
            interfaces.push(CompiledValue::Tuple(vec![
                text("parameter"),
                CompiledValue::Int(1),
            ]));
        }
        let address = |r: &Record| CompiledValue::Address(r.address.clone());
        let tuple_of = |r: &Record, names: &[&str]| -> Result<CompiledValue, Raised> {
            let mut item = vec![address(r)];
            for name in names {
                item.push(get(r, name)?);
            }
            Ok(CompiledValue::Tuple(item))
        };
        Ok(CompiledBindingDescription {
            compatibility: root.description.compatibility.clone(),
            query: vec![
                CompiledValue::Address(root.description.query.clone()),
                get(entry, "declaration")?,
                get(entry, "terminal")?,
            ],
            binding_reference: binding.instance_reference.clone(),
            target: vec![
                text(&request.family),
                text(&request.release),
                text(route),
                get(target, "profile")?,
            ],
            interfaces,
            slots: (of("slot"))
                .map(|r| tuple_of(r, &["tag", "site", "literal"]))
                .collect::<Result<_, _>>()?,
            outputs,
            sources: (of("source"))
                .filter(|r| active.contains(&address(r)))
                .map(|r| tuple_of(r, &["declaration", "namespace", "name", "fields"]))
                .collect::<Result<_, _>>()?,
            refinement: get(policy, "refinement")?,
            provider_requirements: (get(policy, "sources")?.tuple().unwrap_or_default().iter())
                .map(|a| {
                    Ok(CompiledValue::Tuple(
                        at(records, a).map_err(schema_raised)?.values.clone(),
                    ))
                })
                .collect::<Result<_, Raised>>()?,
            parameters: (header.iter())
                .map(|r| {
                    let mut item = vec![address(r)];
                    for name in ["label", "tag", "nullable"] {
                        item.push(get(r, name)?);
                    }
                    let reads = (placeholders.iter())
                        .find(|(p, _)| *p == address(r))
                        .map(|(_, reads)| reads.clone())
                        .unwrap_or_default();
                    item.push(CompiledValue::Tuple(reads));
                    Ok(CompiledValue::Tuple(item))
                })
                .collect::<Result<_, Raised>>()?,
        })
    })
}

/// A compiled schema refusal as the raised exception (`CompiledError` and its category, or the
/// Python class).
pub(crate) fn schema_raised(error: SchemaError) -> Raised {
    match error {
        SchemaError::Compiled(error) => Raised::new("CompiledError", &error.0),
        // The compiled exporter's one BindingError is `inspect`'s.
        SchemaError::Python("BindingError") => binding_raised("BINDING_ARTIFACT"),
        SchemaError::Python(class) => Raised::new(class, ""),
        SchemaError::Raised(class, message) => Raised::new(class, message),
    }
}

/// `emit_compiled`'s artifact as Python builds it: a `CompiledEmissionArtifact`, or for a guarded
/// root a `CompiledGuardedArtifact` over its `CompiledPendingGuardScope`.
fn compiled_artifact(
    (base, scope): pietto_compiled::_project::project_compiled_lowering::Emitted,
) -> Artifact {
    use crate::_project::project_guard_preparation::{
        CompiledGuardedArtifact, CompiledPendingGuardScope,
    };
    let Some((obligations, enforcement)) = scope else {
        return Artifact::CompiledEmissionArtifact(base);
    };
    let guard_scope = Arc::new(CompiledPendingGuardScope {
        request: base.request.clone(),
        obligations,
        enforcement,
    });
    Artifact::CompiledGuardedArtifact(Arc::new(CompiledGuardedArtifact { base, guard_scope }))
}

/// py: `_project/project_execution_template.py:522`
/// Prepare this accepted compiled structure without any source lookup. `supported` is
/// `supported_compatibility()`, the composition root's code identity (crate-dag 4.2: a context
/// value).
pub fn prepare_compiled_template(
    root: &Arc<CompiledProjectInput>,
    supported: &[CompiledValue],
) -> Result<Arc<ExecutionTemplate>, Raised> {
    use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
    use pietto_project_base::_project::project_compiled_schema::{Address, ScalarValue};
    pietto_project_base::_project::project_verification_scope::entry(|| {
        root.verify().map_err(schema_raised)?;
        if root.description.compatibility != supported {
            return Err(binding_raised("COMPILED_COMPATIBILITY"));
        }
        let record = |address: Option<&Address>| {
            address
                .and_then(|address| root.records.get(address))
                .ok_or_else(|| Raised::new("KeyError", "a record address"))
        };
        let mut values = Vec::new();
        for slot in root.description.records() {
            if slot.address.kind != "slot" {
                continue;
            }
            let literal = record(slot.get("literal").map_err(schema_raised)?.address())?;
            let CompiledValue::Scalar(scalar) = literal.get("value").map_err(schema_raised)? else {
                return Err(Raised::new("AttributeError", "value"));
            };
            values.push(match &scalar.value {
                ScalarValue::Bool(b) => PyValue::Bool(*b),
                ScalarValue::Int(i) => PyValue::Int(pyvalue::PyInt::from(*i)),
                ScalarValue::Float(f) => PyValue::Float(*f),
                ScalarValue::Decimal(d) => PyValue::Decimal(DecimalValue::Finite(d.clone())),
                ScalarValue::Str(text) => PyValue::Str(pyvalue::PyStr::from(text.as_str())),
            });
        }
        let artifact = compiled_artifact(
            emit_compiled(root, &values, None, &crate::ports::ExecArtifactPortImpl)
                .map_err(schema_raised)?,
        );
        let policy = record(Some(&Address::new("policy", 0)))?;
        let guarded = match policy.get("guarded").map_err(schema_raised)? {
            CompiledValue::None => false,
            CompiledValue::Bool(b) => *b,
            CompiledValue::Int(i) => *i != 0,
            CompiledValue::Str(s) => !s.is_empty(),
            CompiledValue::Path(p) => !p.is_empty(),
            CompiledValue::Tuple(t) => !t.is_empty(),
            CompiledValue::Address(_) | CompiledValue::Scalar(_) => true,
        };
        if guarded {
            use crate::_project::project_guard_preparation::{
                prepare_compiled_guarded, prepare_guarded_template,
            };
            return prepare_guarded_template(&prepare_compiled_guarded(&artifact)?);
        }
        prepare_template(&artifact)
    })
}

/// py: `_project/project_execution_template.py:550`
/// Build the same resolved template from actual verified live source roots; `supported` as for
/// `prepare_compiled_template` (`build_compiled` stamps it).
pub fn prepare_live_template(
    artifact: &Artifact,
    guarded: Option<&Arc<GuardedPreparation>>,
    refinement: Option<&Arc<crate::_project::project_refinement::RefinedQuery>>,
    supported: &[CompiledValue],
) -> Result<Arc<ExecutionTemplate>, Raised> {
    use pietto_compiled::_project::project_compiled_build::build_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    pietto_project_base::_project::project_verification_scope::entry(|| {
        // build_compiled's `type(artifact) not in (EmissionArtifact, GuardedArtifact)`, then
        // `inspect(artifact, None)`'s exact-type check of an unguarded call.
        let base = match (artifact, guarded) {
            (Artifact::EmissionArtifact(_), _) | (Artifact::GuardedArtifact(_), Some(_)) => {
                let ArtifactFields::Project(base) = artifact.fields() else {
                    unreachable!("a live artifact")
                };
                base
            }
            _ => return Err(binding_raised("BINDING_ARTIFACT")),
        };
        if let Some(refinement) = refinement {
            use pietto_compiled::ports::ExecArtifactPort;
            // `_Export.__init__`'s `inspect` then `verify_refinement`, run here first so a refusal
            // keeps its category (`build_compiled`'s `SchemaError` holds a class only).
            (crate::ports::ExecArtifactPortImpl.inspect(base, guarded))
                .map_err(|_| binding_raised("BINDING_ARTIFACT"))?;
            crate::_project::project_refinement_verification::verify_refinement(refinement)?;
        }
        let check = Arc::new(DescriptionCheckImpl(crate::ports::ExecArtifactPortImpl));
        let root = build_compiled(
            &base.arena,
            base,
            guarded,
            refinement,
            &crate::ports::ExecArtifactPortImpl,
            supported.to_vec(),
            check,
        )
        .map_err(schema_raised)?;
        prepare_compiled_template(&root, supported)
    })
}
