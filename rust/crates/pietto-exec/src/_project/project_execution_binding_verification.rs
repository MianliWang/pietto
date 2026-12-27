//! Mirror of `pietto._project.project_execution_binding_verification` (`src/pietto/_project/project_execution_binding_verification.py`, 679 lines; Pietto 191f0eed).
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

use pietto_emit::_project::project_sql_emission_rows::{self as rows, Realization, RowValue};
use pietto_emit::_project::project_sql_emission_windows::WindowArgument;
use pietto_plan::_project::project_sql_emission_parameters::{
    NativeUse, Parameter, PyValue, Slot, parameter_physical,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_core::py::BoolOrStr;

use std::collections::{HashMap, HashSet};

use pietto_ast::ast_nodes::{Ast, FieldValue, LiteralExpr, NodeId};
use pietto_plan::_project::project_sql_emission_parameters::{
    DecimalValue, decimal_fits, parameter_valid, value_valid,
};
use pietto_project_base::_project::project_compiled_schema::{Records, SchemaError, Value, at};
use pietto_project_core::_project::model::ProjectParseCheckResult;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;

use crate::_project::project_execution_template::{
    ExecutionBinding, ExecutionParameter, ExecutionSlot, ExecutionTemplate,
};
use crate::_project::project_guard_preparation::GuardedPreparation;
use crate::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};

/// `raise BindingError(code)` (a `ValueError` subclass) as the raised exception.
pub fn binding_error(code: &str) -> Raised {
    Raised::new("BindingError", code)
}

/// `use.slot if use.parameter is None else use.parameter`: compared by identity.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum UseOwner {
    Slot(Slot),
    Parameter(Parameter),
}

/// `slot.tag.value`.
pub fn slot_tag(slot: &Slot) -> &'static str {
    match slot {
        Slot::Project(s) => s.tag.value(),
        Slot::Compiled(s) => s.tag.value(),
    }
}

/// `artifact.request.plan.literal_slots` and `.parameters`, as the use's owner kinds.
pub fn plan_owners(fields: ArtifactFields<'_>) -> Result<(Vec<Slot>, Vec<Parameter>), Raised> {
    Ok(match fields {
        ArtifactFields::Project(a) => {
            let plan = a.request.plan()?;
            (
                plan.literal_slots
                    .iter()
                    .cloned()
                    .map(Slot::Project)
                    .collect(),
                plan.parameters
                    .iter()
                    .cloned()
                    .map(Parameter::Project)
                    .collect(),
            )
        }
        ArtifactFields::Compiled(a) => {
            let plan = a.request.plan();
            (
                plan.literal_slots
                    .iter()
                    .cloned()
                    .map(Slot::Compiled)
                    .collect(),
                plan.parameters
                    .iter()
                    .cloned()
                    .map(Parameter::Compiled)
                    .collect(),
            )
        }
    })
}

/// `atom(a) == atom(b)`: the exact type, then `==` (a float by `float.hex()`, so `-0.0` and `0.0`
/// differ and every NaN is one value; a Decimal by its numeric value, a NaN equal to none).
pub fn atom_eq(a: &PyValue, b: &PyValue) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::DecimalValue as D;
    match (a, b) {
        (PyValue::None, PyValue::None) => true,
        (PyValue::Bool(x), PyValue::Bool(y)) => x == y,
        (PyValue::Int(x), PyValue::Int(y)) => x == y,
        (PyValue::Float(x), PyValue::Float(y)) => {
            x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan())
        }
        (PyValue::Str(x), PyValue::Str(y)) => x == y,
        (PyValue::Decimal(D::Finite(x)), PyValue::Decimal(D::Finite(y))) => {
            x.num_cmp(y) == std::cmp::Ordering::Equal
        }
        (
            PyValue::Decimal(D::Infinite { negative: x }),
            PyValue::Decimal(D::Infinite { negative: y }),
        ) => x == y,
        (PyValue::Date(x), PyValue::Date(y)) => x == y,
        (PyValue::Datetime(x), PyValue::Datetime(y)) => x == y,
        (PyValue::Uuid(x), PyValue::Uuid(y)) => x == y,
        _ => false,
    }
}

/// `tuple(atom(v) for v in a) == tuple(atom(v) for v in b)`.
pub fn atoms_eq(a: &[PyValue], b: &[PyValue]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| atom_eq(x, y))
}

/// A `_state` tuple: the identities (addresses), texts and value atoms it captures. Rust fields
/// cannot be replaced in place, so a state equals its recomputation unless a holder was rebuilt
/// around other parts; `syntax_state`'s walk of each script is the arena's identity (an
/// `Arc<Ast>` never changes).
#[derive(Clone, Debug, Default)]
pub struct State {
    pub identities: Vec<usize>,
    pub texts: Vec<String>,
    pub atoms: Vec<PyValue>,
}
impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        self.identities == other.identities
            && self.texts == other.texts
            && atoms_eq(&self.atoms, &other.atoms)
    }
}

/// An `Arc`'s identity.
fn addr<T: ?Sized>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value) as *const () as usize
}

/// The identity of an artifact root, whatever its class.
pub fn artifact_addr(artifact: &Artifact) -> usize {
    match artifact {
        Artifact::EmissionArtifact(a) => addr(a),
        Artifact::GuardedArtifact(a) => addr(a),
        Artifact::CompiledEmissionArtifact(a) => addr(a),
        Artifact::CompiledGuardedArtifact(a) => addr(a),
    }
}

fn slot_addr(slot: &Slot) -> usize {
    match slot {
        Slot::Project(s) => addr(s),
        Slot::Compiled(s) => addr(s),
    }
}

fn parameter_addr(parameter: &Parameter) -> usize {
    match parameter {
        Parameter::Project(p) => addr(p),
        Parameter::Compiled(p) => addr(p),
    }
}

/// What `inspect` gives: the emission's own inspection, or a guarded preparation's pending one.
pub enum Inspection {
    Emission(pietto_emit::_project::project_sql_emission_inspection::EmissionInspection),
    Pending(Arc<crate::_project::project_guard_preparation::PendingInspection>),
}

/// py: `_project/project_execution_binding_verification.py:35`
/// The exact artifact's complete inspection (`guarded`: the pending one); every refusal is
/// `BINDING_ARTIFACT`.
pub fn inspect(
    artifact: &Artifact,
    guarded: Option<&Arc<crate::_project::project_guard_preparation::GuardedPreparation>>,
) -> Result<Inspection, Raised> {
    use pietto_emit::_project::project_sql_emission_inspection::{
        InspectionArtifact, InspectionRequest, inspect_project_sql_emission,
    };
    let refused = || binding_error("BINDING_ARTIFACT");
    if let Some(guarded) = guarded {
        return crate::_project::project_guard_preparation::inspect_pending(guarded, artifact)
            .map(Inspection::Pending)
            .map_err(|_| refused());
    }
    let (artifact, request) = match artifact {
        Artifact::EmissionArtifact(a) => match a.base() {
            Some(base) => (
                InspectionArtifact::Project(a.clone()),
                InspectionRequest::Project(base.request.clone()),
            ),
            None => return Err(refused()),
        },
        Artifact::CompiledEmissionArtifact(a) => (
            InspectionArtifact::Compiled(a.clone()),
            InspectionRequest::Compiled(a.request.clone()),
        ),
        _ => return Err(refused()),
    };
    inspect_project_sql_emission(
        &artifact,
        &request,
        &pietto_compiled::ports::CompiledEmissionCheckImpl,
    )
    .map(Inspection::Emission)
    .map_err(|_| refused())
}

/// py: `_project/project_execution_binding_verification.py:51`
pub fn parse_root(artifact: &Artifact) -> Result<Arc<ProjectParseCheckResult>, Raised> {
    let ArtifactFields::Project(a) = artifact.fields() else {
        return Err(Raised::new("AttributeError", "semantic_result"));
    };
    Ok(a.request
        .verification
        .completed
        .semantic_result
        .module_attribution_facts
        .as_ref()
        .ok_or_else(|| Raised::new("AttributeError", "_authority"))?
        ._authority
        .parse_result
        .clone())
}

/// py: `_project/project_execution_binding_verification.py:67`
pub fn template_state(
    artifact: &Artifact,
    slots: &[Arc<ExecutionSlot>],
    guarded: Option<&Arc<GuardedPreparation>>,
    parameters: &[Arc<ExecutionParameter>],
) -> Result<State, Raised> {
    let mut state = State::default();
    state.identities.push(artifact_addr(artifact));
    match artifact.fields() {
        ArtifactFields::Project(a) => {
            let request = &a.request;
            state.identities.extend([
                addr(request),
                addr(&request.verification),
                addr(&a.arena),
                addr(&request.target_request),
                request.scalar_meaning.as_ref().map_or(0, addr),
                addr(&request.verification.selected_owner),
                addr(&parse_root(artifact)?),
            ]);
            state.texts.extend([
                String::from_utf8_lossy(&request.accepted_bytes).into_owned(),
                String::from_utf8_lossy(&request.normalized_bytes).into_owned(),
                request.family.clone(),
                request.release.clone(),
                request.verification.literal_policy.value().to_owned(),
            ]);
            state.identities.extend(
                request
                    .verification
                    .completed
                    .single_match_requests
                    .iter()
                    .map(addr),
            );
        }
        ArtifactFields::Compiled(a) => {
            let request = &a.request;
            state.texts.push("compiled".to_owned());
            state.identities.extend([
                addr(request),
                addr(&request.verification),
                addr(&request.verification.completed.root),
            ]);
            state.texts.extend([
                String::from_utf8_lossy(&request.accepted_bytes).into_owned(),
                String::from_utf8_lossy(&request.normalized_bytes).into_owned(),
                request.family.clone(),
                request.release.clone(),
                request.plan().literal_policy.value().to_owned(),
            ]);
        }
    }
    for s in slots {
        state.identities.extend([addr(s), slot_addr(&s.original)]);
        state.texts.extend([s.ordinal.to_string(), s.tag.clone()]);
    }
    state.identities.push(guarded.map_or(0, addr));
    for p in parameters {
        state
            .identities
            .extend([addr(p), parameter_addr(&p.original)]);
        state.texts.extend([
            p.ordinal.to_string(),
            p.name.clone(),
            p.tag.clone(),
            p.nullable.to_string(),
            format!("{:?}", p.decimal),
        ]);
    }
    Ok(state)
}

/// py: `_project/project_execution_binding_verification.py:120`
pub fn verify_template(template: &ExecutionTemplate) -> Result<(), Raised> {
    pietto_project_base::_project::project_verification_scope::entry(|| {
        inspect(&template.artifact, template.guarded.as_ref())?;
        let (slots, _) = plan_owners(template.artifact.fields())?;
        if slots.len() != template.slots.len()
            || template
                .slots
                .iter()
                .zip(&slots)
                .enumerate()
                .any(|(i, (s, original))| {
                    s.ordinal != i as i64 || s.original != *original || s.tag != slot_tag(original)
                })
        {
            return Err(binding_error("BINDING_INVENTORY"));
        }
        let header =
            crate::_project::project_execution_template::template_parameters(&template.artifact)?;
        if template.parameters.len() != header.len()
            || template.parameters.iter().zip(&header).any(|(a, e)| {
                a.original != e.original
                    || (a.ordinal, &a.name, &a.tag, a.nullable, a.decimal)
                        != (e.ordinal, &e.name, &e.tag, e.nullable, e.decimal)
            })
        {
            return Err(binding_error("BINDING_INVENTORY"));
        }
        if template_state(
            &template.artifact,
            &template.slots,
            template.guarded.as_ref(),
            &template.parameters,
        )? != template._state
        {
            return Err(binding_error("BINDING_TEMPLATE_STATE"));
        }
        Ok(())
    })
}

/// py: `_project/project_execution_binding_verification.py:173`
/// A native occurrence's owner: a bind-safe slot or a header parameter.
pub fn use_owner(r#use: &NativeUse) -> UseOwner {
    match (&r#use.parameter, &r#use.slot) {
        (Some(parameter), _) => UseOwner::Parameter(parameter.clone()),
        (None, Some(slot)) => UseOwner::Slot(slot.clone()),
        (None, None) => panic!("AttributeError: a native use has a slot or a parameter"),
    }
}

/// py: `_project/project_execution_binding_verification.py:178`
/// The Pietto tag of a native occurrence's owner.
pub fn use_tag(r#use: &NativeUse) -> &str {
    match use_owner(r#use) {
        UseOwner::Parameter(_) => r#use.parameter.as_ref().expect("a parameter").tag(),
        UseOwner::Slot(slot) => slot_tag(&slot),
    }
}

/// py: `_project/project_execution_binding_verification.py:183`
/// The value one native occurrence sends: MySQL widens a Bool to 0/1; a Decimal, Date,
/// Timestamp or UUID travels as its canonical text, which its anchor casts; NULL stays NULL.
pub fn native_value(tag: &str, value: &PyValue, family: &str) -> Result<PyValue, Raised> {
    use pietto_plan::_project::project_sql_emission_parameters::{
        PARAMETER_VALUE_TYPES, parameter_text,
    };
    Ok(match value {
        PyValue::None => PyValue::None,
        // `int(value)` of an already validated Bool slot value.
        PyValue::Bool(b) if family == "mysql" && tag == "Bool" => {
            PyValue::Int(pyvalue::PyInt::from(i64::from(*b)))
        }
        _ if PARAMETER_VALUE_TYPES.contains(&tag) => {
            PyValue::Str(pyvalue::PyStr::from(parameter_text(tag, value)?.as_str()))
        }
        _ => value.clone(),
    })
}

/// py: `_project/project_execution_binding_verification.py:196`
/// Read actual use occurrences, preserving PG reuse and MySQL multiplicity. `values` follow
/// the literal slots and `parameters` the header; a header parameter bound to None sends a
/// typed NULL through its anchor.
#[allow(clippy::mutable_key_type)] // slots and parameters hash by identity, not by interior state
pub fn native_arguments(
    artifact: &Artifact,
    values: &[PyValue],
    parameters: &[PyValue],
) -> Result<Vec<PyValue>, Raised> {
    let fields = artifact.fields();
    let (slots, header) = plan_owners(fields)?;
    if values.len() != slots.len() || parameters.len() != header.len() {
        return Err(binding_error("BINDING_VALUES"));
    }
    let family = fields.family();
    let sent = by_owner(slots, header, values.iter().chain(parameters));
    let (mut arguments, mut seen) = (Vec::new(), HashMap::<UseOwner, i64>::new());
    for (ordinal, r#use) in fields.parameter_uses().iter().enumerate() {
        if r#use.ordinal != ordinal as i64 {
            return Err(binding_error("BINDING_USES"));
        }
        if r#use.parameter.is_some() == r#use.slot.is_some() {
            return Err(binding_error("BINDING_USES"));
        }
        let (owner, tag) = (use_owner(r#use), use_tag(r#use));
        let Some(Some(value)) = sent.get(&owner) else {
            return Err(binding_error("BINDING_USES"));
        };
        if Some(r#use.physical_type.as_str()) != parameter_physical(family, tag) {
            return Err(binding_error("BINDING_ANCHOR"));
        }
        let server_index = match seen.get(&owner) {
            Some(&index) if family != "mysql" => index,
            _ => {
                arguments.push(native_value(tag, value, family)?);
                let index = arguments.len() as i64;
                seen.insert(owner, index);
                index
            }
        };
        if r#use.server_index != server_index {
            return Err(binding_error("BINDING_USES"));
        }
    }
    Ok(arguments)
}

/// py: `_project/project_execution_binding_verification.py:237`
/// The slot and header values an artifact was derived with. An unbound template (a compiled
/// root emitted without parameter values, or a live parameterized emission) has no values to send.
pub fn artifact_values(artifact: &Artifact) -> Result<(Vec<PyValue>, Vec<PyValue>), Raised> {
    let (values, parameters, bound) = match artifact.fields() {
        ArtifactFields::Project(a) => {
            let plan = a.request.plan()?;
            let values = plan
                .literal_slots
                .iter()
                .map(|s| (&a.arena.get(s.site.position.literal).value).into())
                .collect();
            (values, plan.parameters.len(), None)
        }
        ArtifactFields::Compiled(a) => {
            let plan = a.request.plan();
            let values = plan
                .literal_slots
                .iter()
                .map(|s| s.site.position.literal.value.clone())
                .collect();
            let bound = a.request.verification.completed.parameters.clone();
            (values, plan.parameters.len(), bound)
        }
    };
    if parameters == 0 {
        return Ok((values, Vec::new()));
    }
    match bound {
        Some(bound) => Ok((values, bound)),
        None => Err(binding_error("BINDING_UNBOUND")),
    }
}

/// py: `_project/project_execution_binding_verification.py:258`
/// Native arguments for an artifact's own values, in server order.
pub fn artifact_arguments(artifact: &Artifact) -> Result<Vec<PyValue>, Raised> {
    let (values, parameters) = artifact_values(artifact)?;
    native_arguments(artifact, &values, &parameters)
}

#[allow(clippy::mutable_key_type)] // slots and parameters hash by identity, not by interior state
/// The value of each owner, `None` for one that stands twice.
fn by_owner<V>(
    slots: Vec<Slot>,
    header: Vec<Parameter>,
    values: impl Iterator<Item = V>,
) -> HashMap<UseOwner, Option<V>> {
    let owners =
        (slots.into_iter().map(UseOwner::Slot)).chain(header.into_iter().map(UseOwner::Parameter));
    let mut found = HashMap::new();
    for (owner, value) in owners.zip(values) {
        (found.entry(owner))
            .and_modify(|value| *value = None)
            .or_insert(Some(value));
    }
    found
}

/// py: `_project/project_execution_binding_verification.py:263`
/// The value that each native occurrence of `artifact` sends, by its owner (before any MySQL Bool
/// widening).
pub fn occurrence_values(
    artifact: &Artifact,
) -> Result<HashMap<UseOwner, Option<PyValue>>, Raised> {
    let (values, parameters) = artifact_values(artifact)?;
    let (slots, header) = plan_owners(artifact.fields())?;
    Ok(by_owner(
        slots,
        header,
        values.into_iter().chain(parameters),
    ))
}

/// py: `_project/project_execution_binding_verification.py:279`
pub fn binding_state(binding: &ExecutionBinding) -> State {
    let mut state = State::default();
    state.texts.push(binding.instance_reference.clone());
    let request = match binding.artifact.fields() {
        ArtifactFields::Project(a) => addr(&a.request),
        ArtifactFields::Compiled(a) => addr(&a.request),
    };
    state.identities.extend([
        binding.guarded.as_ref().map_or(0, addr),
        addr(&binding.template),
        artifact_addr(&binding.artifact),
        request,
    ]);
    for values in [&binding.values, &binding.parameters, &binding.arguments] {
        state.texts.push(values.len().to_string());
        state.atoms.extend(values.iter().cloned());
    }
    for u in binding.artifact.fields().parameter_uses() {
        state.identities.extend([
            addr(u),
            u.slot.as_ref().map_or(0, slot_addr),
            u.parameter.as_ref().map_or(0, parameter_addr),
        ]);
        state
            .texts
            .extend([u.physical_type.clone(), u.server_index.to_string()]);
    }
    state
}

/// The value of a literal node, when `raw` names one.
fn literal_of(ast: &Ast, raw: NodeId) -> Option<PyValue> {
    ast.cast::<LiteralExpr>(raw)
        .map(|literal| (&ast.get(literal).value).into())
}

/// py: `_project/project_execution_binding_verification.py:296`
/// Each original script node's image in the binding's parse root (`new` extends `old`'s arena,
/// so an identity names the same node in both).
pub fn _syntax_correspondence(
    template: &ExecutionTemplate,
    artifact: &Artifact,
    values: &[PyValue],
) -> Result<HashMap<NodeId, NodeId>, Raised> {
    let (ArtifactFields::Project(a), ArtifactFields::Project(b)) =
        (template.artifact.fields(), artifact.fields())
    else {
        return Err(Raised::new("AttributeError", "semantic_result"));
    };
    let (old_ast, new_ast) = (&*a.arena, &*b.arena);
    let (old, new) = (parse_root(&template.artifact)?, parse_root(artifact)?);
    let mut replacements = HashMap::new();
    for (s, v) in template.slots.iter().zip(values) {
        let Slot::Project(slot) = &s.original else {
            return Err(Raised::new("AttributeError", "site.position.literal"));
        };
        replacements.insert(slot.site.position.literal.raw(), v.clone());
    }
    if replacements.len() != template.slots.len() {
        return Err(binding_error("BINDING_SLOT_ALIAS"));
    }
    struct Walk<'a> {
        old: &'a Ast,
        new: &'a Ast,
        replacements: &'a HashMap<NodeId, PyValue>,
        mapped: HashMap<NodeId, NodeId>,
        reverse: HashMap<NodeId, NodeId>,
    }
    impl Walk<'_> {
        fn value(&mut self, left: &FieldValue, right: &FieldValue) -> Result<(), Raised> {
            match (left, right) {
                (FieldValue::Node(l), FieldValue::Node(r)) => self.node(*l, *r),
                (FieldValue::Tuple(l), FieldValue::Tuple(r)) => {
                    if l.len() != r.len() {
                        return Err(binding_error("BINDING_SYNTAX"));
                    }
                    l.iter().zip(r).try_for_each(|(x, y)| self.value(x, y))
                }
                (FieldValue::Leaf, FieldValue::Leaf) => Ok(()),
                _ => Err(binding_error("BINDING_SYNTAX")),
            }
        }
        fn node(&mut self, left: NodeId, right: NodeId) -> Result<(), Raised> {
            if self.old.kind(left) != self.new.kind(right) {
                return Err(binding_error("BINDING_SYNTAX"));
            }
            if let Some(found) = self.mapped.get(&left) {
                if *found != right {
                    return Err(binding_error("BINDING_SYNTAX_ALIAS"));
                }
                return Ok(());
            }
            if left == right || self.reverse.contains_key(&right) {
                return Err(binding_error("BINDING_SYNTAX_ALIAS"));
            }
            self.mapped.insert(left, right);
            self.reverse.insert(right, left);
            let (l, r) = (self.old.fields(left), self.new.fields(right));
            if l.len() != r.len() {
                return Err(binding_error("BINDING_SYNTAX"));
            }
            for ((_, x), (_, y)) in l.iter().zip(&r) {
                self.value(x, y)?;
            }
            // The leaf fields (`atom` of each non-node value): the node with its children mapped
            // reads as its image; a replaced literal's value is the bound one.
            if let Some(expected) = self.replacements.get(&left) {
                let Some(found) = literal_of(self.new, right) else {
                    return Err(binding_error("BINDING_LITERAL"));
                };
                if self.new.replaced_literal(right).map(|id| id.raw()) != Some(left)
                    || !atom_eq(&found, expected)
                {
                    return Err(binding_error("BINDING_LITERAL"));
                }
                let span = |ast: &Ast, raw| ast.node(raw).span().cloned();
                if span(self.old, left) != span(self.new, right) {
                    return Err(binding_error("BINDING_STRUCTURE"));
                }
                return Ok(());
            }
            if self.new.replaced_literal(right) != self.old.replaced_literal(left) {
                return Err(binding_error("BINDING_STRUCTURE"));
            }
            let mapped = &self.mapped;
            let image = self
                .old
                .node(left)
                .map_fields(self.new, &mut |_, child| mapped[&child]);
            if format!("{image:?}") != format!("{:?}", self.new.node(right)) {
                return Err(binding_error("BINDING_STRUCTURE"));
            }
            Ok(())
        }
    }
    if Arc::ptr_eq(&old, &new) || old.parsed_inputs.len() != new.parsed_inputs.len() {
        return Err(binding_error("BINDING_PARSE_ROOT"));
    }
    // shortcut: the other parse-result fields are compared by the identities Rust keeps (the
    // values a binding's image copies, `trusted_source_snapshots` and the mode, are plain data).
    fn same<T>(x: &[Arc<T>], y: &[Arc<T>]) -> bool {
        x.len() == y.len() && x.iter().zip(y).all(|(p, q)| Arc::ptr_eq(p, q))
    }
    if !same(&old.inputs, &new.inputs)
        || !same(&old.errors, &new.errors)
        || !same(&old.diagnostics, &new.diagnostics)
        || old.root.as_ref().map(addr) != new.root.as_ref().map(addr)
        || old.config_path.as_ref().map(addr) != new.config_path.as_ref().map(addr)
        || old.pinned_root.as_ref().map(addr) != new.pinned_root.as_ref().map(addr)
        || old.selected_input_index.as_ref().map(addr)
            != new.selected_input_index.as_ref().map(addr)
        || old.module_diagnostic_facts.as_ref().map(addr)
            != new.module_diagnostic_facts.as_ref().map(addr)
    {
        return Err(binding_error("BINDING_ORIGIN"));
    }
    let mut walk = Walk {
        old: old_ast,
        new: new_ast,
        replacements: &replacements,
        mapped: HashMap::new(),
        reverse: HashMap::new(),
    };
    for (x, y) in old.parsed_inputs.iter().zip(&new.parsed_inputs) {
        if x.path != y.path {
            return Err(binding_error("BINDING_ORIGIN"));
        }
        walk.node(x.script.raw(), y.script.raw())?;
    }
    if old.modules.len() != new.modules.len() {
        return Err(binding_error("BINDING_MODULES"));
    }
    for (x, y) in old.modules.iter().zip(&new.modules) {
        let pairs: Vec<usize> = (0..old.parsed_inputs.len())
            .filter(|&i| {
                x.parsed_input
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &old.parsed_inputs[i]))
            })
            .collect();
        let found = match (&pairs[..], &y.parsed_input) {
            ([i], Some(p)) => Arc::ptr_eq(p, &new.parsed_inputs[*i]),
            _ => false,
        };
        if !found || !Arc::ptr_eq(&x.project_input, &y.project_input) || x.path != y.path {
            return Err(binding_error("BINDING_MODULES"));
        }
    }
    Ok(walk.mapped)
}

/// py: `_project/project_execution_binding_verification.py:363`
/// The rebound explicit requests pair one to one with the template's, each the same request kind
/// at the image of its owner and JOIN clause; `before_ast` and `after_ast` are the two arenas.
pub fn _obligations(
    before_ast: &Ast,
    before: &ProjectConcreteCompletedSemanticResult,
    after_ast: &Ast,
    after: &ProjectConcreteCompletedSemanticResult,
    image: &HashMap<NodeId, NodeId>,
) -> Result<(), Raised> {
    use pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment as A;
    let (old, new) = (&before.single_match_requests, &after.single_match_requests);
    if old.len() != new.len() {
        return Err(binding_error("BINDING_OBLIGATIONS"));
    }
    let mut pairs = Vec::new();
    for (a, b) in old.iter().zip(new) {
        if pairs
            .iter()
            .any(|(x, y): &(&Arc<_>, &Arc<_>)| Arc::ptr_eq(x, a) != Arc::ptr_eq(y, b))
        {
            return Err(binding_error("BINDING_OBLIGATION_ALIAS"));
        }
        pairs.push((a, b));
        let x = A::new(before_ast, &before.effective_outputs, a);
        let y = A::new(after_ast, &after.effective_outputs, b);
        if Arc::ptr_eq(a, b)
            || !x.problems.is_empty()
            || !y.problems.is_empty()
            || b.owner.authored() != image_of(image, a.owner.authored())?
            || b.r#use.clause.raw() != image_of(image, a.r#use.clause.raw())?
            || b.scope != a.scope
            || b.unit != a.unit
            || a.condition.is_none() != b.condition.is_none()
            || a.input_pairs.is_none() != b.input_pairs.is_none()
        {
            return Err(binding_error("BINDING_OBLIGATIONS"));
        }
    }
    Ok(())
}

/// `image[id(x)]`: Python's KeyError when `x` has no image.
fn image_of(image: &HashMap<NodeId, NodeId>, raw: NodeId) -> Result<NodeId, Raised> {
    image
        .get(&raw)
        .copied()
        .ok_or_else(|| Raised::new("KeyError", "an original node without its image"))
}

/// py: `_project/project_execution_binding_verification.py:377`
pub fn verify_binding(binding: &ExecutionBinding) -> Result<(), Raised> {
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let reference = &binding.instance_reference;
        if !reference.starts_with("pietto-binding-v1:")
            || reference.chars().count() != 50
            || reference[18..]
                .chars()
                .any(|c| !"0123456789abcdef".contains(c))
        {
            return Err(binding_error("BINDING_INSTANCE_REFERENCE"));
        }
        verify_template(&binding.template)?;
        let (template, artifact, values) = (&binding.template, &binding.artifact, &binding.values);
        if template.guarded.is_none() != binding.guarded.is_none() {
            return Err(binding_error("BINDING_GUARDED_CONTEXT"));
        }
        inspect(artifact, binding.guarded.as_ref())?;
        let family = template.artifact.fields().family();
        if values.len() != template.slots.len() {
            return Err(binding_error("BINDING_VALUES"));
        }
        if template.slots.iter().zip(values).any(|(s, v)| {
            !value_valid(&s.tag, v, family)
                || (s.original.digits()).is_some_and(|(p, q)| !decimal_fits(v, p, q))
        }) {
            return Err(binding_error("BINDING_VALUE"));
        }
        let named = &binding.parameters;
        if named.len() != template.parameters.len()
            || template.parameters.iter().zip(named).any(|(p, v)| match v {
                PyValue::None => !p.nullable,
                _ => !parameter_valid(&p.tag, v, family, p.decimal),
            })
        {
            return Err(binding_error("BINDING_PARAMETERS"));
        }
        if artifact.fields().rendered().sql != template.artifact.fields().rendered().sql {
            // A binding never changes the statement: only its arguments differ.
            return Err(binding_error("BINDING_TEMPLATE_BYTES"));
        }
        if values.is_empty() && template.parameters.is_empty() {
            if !artifact.same(&template.artifact) {
                return Err(binding_error("BINDING_PARAMETERLESS"));
            }
        } else if let ArtifactFields::Compiled(_) = artifact.fields() {
            _compiled_correspondence(template, artifact, values, named)?;
        } else {
            _live_correspondence(template, artifact, values)?;
        }
        if !atoms_eq(
            &binding.arguments,
            &native_arguments(artifact, values, named)?,
        ) || binding_state(binding) != binding._state
        {
            return Err(binding_error("BINDING_STATE"));
        }
        Ok(())
    })
}

/// The live branch of `verify_binding`: the syntax image, the context, the obligations, the
/// slot sites and the native uses of a rederived binding against its template.
fn _live_correspondence(
    template: &ExecutionTemplate,
    artifact: &Artifact,
    values: &[PyValue],
) -> Result<(), Raised> {
    let image = _syntax_correspondence(template, artifact, values)?;
    let (ArtifactFields::Project(x), ArtifactFields::Project(y)) =
        (template.artifact.fields(), artifact.fields())
    else {
        return Err(binding_error("BINDING_CONTEXT"));
    };
    let (a, b) = (&x.request, &y.request);
    if b.accepted_bytes != a.accepted_bytes
        || !Arc::ptr_eq(&b.target_request, &a.target_request)
        || b.verification.literal_policy != a.verification.literal_policy
        || b.verification.selected_owner.authored()
            != image_of(&image, a.verification.selected_owner.authored())?
        || a.scalar_meaning.is_none() != b.scalar_meaning.is_none()
    {
        return Err(binding_error("BINDING_CONTEXT"));
    }
    _obligations(
        &x.arena,
        &a.verification.completed,
        &y.arena,
        &b.verification.completed,
        &image,
    )?;
    let (old, new) = (&a.plan()?.literal_slots, &b.plan()?.literal_slots);
    if old.len() != new.len() || y.fixed_values.len() != values.len() {
        return Err(binding_error("BINDING_INVENTORY"));
    }
    for (((s, t), fixed), value) in old.iter().zip(new).zip(&y.fixed_values).zip(values) {
        let (p, q) = (&s.site.position, &t.site.position);
        let mut same = s.tag == t.tag
            && p.role == q.role
            && q.literal.raw() == image_of(&image, p.literal.raw())?
            && q.owner.authored() == image_of(&image, p.owner.authored())?
            && p.ancestry.len() == q.ancestry.len();
        if same {
            for ((u, i), (v, j)) in p.ancestry.iter().zip(&q.ancestry) {
                same &= image_of(&image, u.raw())? == v.raw() && i == j;
            }
        }
        if !same || !Arc::ptr_eq(&fixed.slot, t) || !atom_eq(&(&fixed.value).into(), value) {
            return Err(binding_error("BINDING_SITE"));
        }
    }
    // Native uses are verified upstream in this call, then matched to original owned slots and
    // occurrence positions, not text or equal-looking values.
    let (au, bu) = (&x.parameter_uses, &y.parameter_uses);
    if au.len() != bu.len() {
        return Err(binding_error("BINDING_USES"));
    }
    let position = |slots: &[Arc<_>], slot: &Option<Slot>| -> Vec<usize> {
        (0..slots.len())
            .filter(|&i| matches!(slot, Some(Slot::Project(s)) if Arc::ptr_eq(s, &slots[i])))
            .collect()
    };
    for (u, v) in au.iter().zip(bu) {
        if position(old, &u.slot) != position(new, &v.slot)
            || u.ordinal != v.ordinal
            || u.server_index != v.server_index
            || u.physical_type != v.physical_type
        {
            return Err(binding_error("BINDING_USES"));
        }
    }
    Ok(())
}

/// py: `_project/project_execution_binding_verification.py:494`
/// The compiled branch of `verify_binding`: the same accepted root re-emitted with these values
/// and header parameters, slot sites by reference and position, native uses by slot, header
/// parameter and occurrence, then the template's deferred checks.
pub fn _compiled_correspondence(
    template: &ExecutionTemplate,
    artifact: &Artifact,
    values: &[PyValue],
    named: &[PyValue],
) -> Result<(), Raised> {
    let (ArtifactFields::Compiled(x), ArtifactFields::Compiled(y)) =
        (template.artifact.fields(), artifact.fields())
    else {
        return Err(binding_error("BINDING_COMPILED_CONTEXT"));
    };
    let (old, new) = (&x.request, &y.request);
    let (before, after) = (&old.verification.completed, &new.verification.completed);
    let header = match &after.parameters {
        derived if template.parameters.is_empty() => derived.is_none(),
        Some(derived) => atoms_eq(derived, named),
        None => false,
    };
    // `new.plan.scope is old.plan.scope`: a compiled plan's scope is its own fresh object.
    if !Arc::ptr_eq(&after.root, &before.root)
        || before.parameters.is_some()
        || !header
        || !atoms_eq(&after.values, values)
        || new.accepted_bytes != old.accepted_bytes
        || new.normalized_bytes != old.normalized_bytes
        || (&new.family, &new.release) != (&old.family, &old.release)
        || new.plan().literal_policy != old.plan().literal_policy
        || Arc::ptr_eq(new.plan(), old.plan())
    {
        return Err(binding_error("BINDING_COMPILED_CONTEXT"));
    }
    let (previous, current) = (&old.plan().literal_slots, &new.plan().literal_slots);
    if previous.len() != current.len() || y.fixed_values.len() != values.len() {
        return Err(binding_error("BINDING_INVENTORY"));
    }
    for (((a, b), fixed), value) in previous
        .iter()
        .zip(current)
        .zip(&y.fixed_values)
        .zip(values)
    {
        let (p, q) = (&a.site.position, &b.site.position);
        if Arc::ptr_eq(a, b)
            || a.tag != b.tag
            || (&a.r#ref.kind, a.r#ref.position) != (&b.r#ref.kind, b.r#ref.position)
            || (&a.site.r#ref.kind, a.site.r#ref.position)
                != (&b.site.r#ref.kind, b.site.r#ref.position)
            || p.role != q.role
            || p.ancestry != q.ancestry
            || !Arc::ptr_eq(&fixed.slot, b)
            || !atom_eq(&fixed.value, value)
            || Arc::ptr_eq(&p.literal, &q.literal)
        {
            return Err(binding_error("BINDING_COMPILED_SITE"));
        }
    }
    // A binding derives key facts from its values: a GROUP BY key `x * c`
    // is one to one only where c is not 0, and WHERE's `Float(x) == c` fixes
    // `x` only below 2**53. A binding under which an aggregate may read rows
    // a JOIN repeats, PIE-S2333 at `check`, binds nothing.
    let (was, is) = (_repeating(old.plan())?, _repeating(new.plan())?);
    if was.len() != is.len() {
        return Err(Raised::value_error("zip() arguments differ in length"));
    }
    if was.iter().zip(&is).any(|(a, b)| *b && !*a) {
        return Err(binding_error("BINDING_INVALID"));
    }
    let written: Vec<&PyValue> = x.fixed_values.iter().map(|fixed| &fixed.value).collect();
    if _other_zero(&after.root.records, &written, values)
        .map_err(crate::_project::project_execution_template::schema_raised)?
    {
        return Err(binding_error("BINDING_INVALID"));
    }
    let (uses_before, uses_after) = (&x.parameter_uses, &y.parameter_uses);
    if uses_before.len() != uses_after.len() {
        return Err(binding_error("BINDING_USES"));
    }
    let (header_before, header_after) = (&old.plan().parameters, &new.plan().parameters);
    if header_before.len() != header_after.len() {
        return Err(binding_error("BINDING_USES"));
    }
    let slot_at = |slots: &[Arc<_>], slot: &Option<Slot>| -> Vec<usize> {
        (0..slots.len())
            .filter(|&i| matches!(slot, Some(Slot::Compiled(s)) if Arc::ptr_eq(s, &slots[i])))
            .collect()
    };
    let parameter_at = |header: &[Arc<_>], parameter: &Option<Parameter>| -> Vec<usize> {
        (0..header.len())
            .filter(|&i| {
                matches!(parameter, Some(Parameter::Compiled(p)) if Arc::ptr_eq(p, &header[i]))
            })
            .collect()
    };
    for (a, b) in uses_before.iter().zip(uses_after) {
        if slot_at(previous, &a.slot) != slot_at(current, &b.slot)
            || parameter_at(header_before, &a.parameter) != parameter_at(header_after, &b.parameter)
            || (a.ordinal, a.server_index, &a.physical_type)
                != (b.ordinal, b.server_index, &b.physical_type)
        {
            return Err(binding_error("BINDING_USES"));
        }
    }
    if !template.parameters.is_empty() {
        _discharged(template, artifact, named)?;
    }
    Ok(())
}

/// py: `_project/project_execution_binding_verification.py:572`: for each aggregate linkage of
/// a compiled plan, whether it requires aggregate algebra, which refuses the aggregate.
fn _repeating(
    plan: &pietto_plan::_project::project_sql_plan::CompiledSQLPlan,
) -> Result<Vec<bool>, Raised> {
    let block: Arc<dyn pietto_project_core::ports::CompiledIrBlock> = plan.ir.clone();
    let own =
        pietto_project_core::_project::project_joined_aggregation::compiled_own_evidence(&block)
            .map_err(|error| {
                crate::_project::project_execution_template::schema_raised(error.into())
            })?;
    Ok(plan
        .aggregate_evidence
        .iter()
        .chain(&own)
        .flat_map(|evidence| {
            evidence
                .grain_linkages
                .iter()
                .map(|linkage| !linkage.requirements.is_empty())
                .chain(
                    evidence
                        .pair_linkages
                        .iter()
                        .map(|linkage| !linkage.requirements.is_empty()),
                )
        })
        .collect())
}

/// Whether a binding gives another number to a written 0 that a `sum` adds as the column of an
/// earlier relation, one that shows constants alone, as `1 if lines.qty > 0 else 0`: the proof
/// that the sum adds no row twice (`total_order::once`) takes a row with that 0 for none.
fn _other_zero(
    records: &Records,
    written: &[&PyValue],
    values: &[PyValue],
) -> Result<bool, SchemaError> {
    let is_other = |(written, value): &(&&PyValue, &PyValue)| _is_zero(written) && !_is_zero(value);
    if !written.iter().zip(values).any(|pair| is_other(&pair)) {
        return Ok(false);
    }
    let slots = records.values().filter(|r| r.address.kind == "slot");
    let changed: HashSet<&Value> = (slots.zip(written.iter().zip(values)))
        .filter(|(_, pair)| is_other(pair))
        .map(|(slot, _)| slot.get("literal"))
        .collect::<Result<_, _>>()?;
    let mut pending = Vec::new();
    for sum in (records.values()).filter(|r| r.address.kind == "aggregate_value") {
        if matches!(sum.get("function")?, Value::Str(name) if matches!(name.as_str(), "sum" | "filtered_sum"))
        {
            // The second argument of a filtered sum is its test.
            let value = sum
                .get("arguments")?
                .tuple()
                .and_then(|args| args.first())
                .ok_or(SchemaError::Python("IndexError"))?;
            pending.push((value, false));
        }
    }
    let nulls = _where_nulls(records)?;
    let mut seen = HashSet::new();
    while let Some((value, is_column)) = pending.pop() {
        if !seen.insert((value, is_column)) {
            continue;
        }
        if let Some(inputs) = _column_inputs(records, value)? {
            pending.extend(inputs.iter().map(|input| (input, true)));
        } else if value.kind()? == "operation" {
            let (mut shown, mut choices) = (Vec::new(), vec![value]);
            while let Some(value) = choices.pop() {
                match _choices(records, value)? {
                    Some(values) => choices.extend(values),
                    None => shown.push(value),
                }
            }
            if is_column && shown.iter().any(|value| changed.contains(value)) {
                let mut reads = false;
                for value in &shown {
                    reads |= _reads(records, value, &nulls)?;
                }
                if !reads {
                    return Ok(true);
                }
            }
            let shown = shown.into_iter().filter(|other| *other != value);
            pending.extend(shown.map(|value| (value, is_column)));
        }
    }
    Ok(false)
}

/// The values forwarded by a column, also through JOINs and set operations.
fn _column_inputs<'a>(
    records: &'a Records,
    value: &Value,
) -> Result<Option<&'a [Value]>, SchemaError> {
    let record = at(records, value)?;
    let field = match value.kind()? {
        "read" => "port",
        "port" => "source",
        "join_value" => "input",
        "set_value" => return Ok(record.get("inputs")?.tuple()),
        _ => return Ok(None),
    };
    Ok(Some(std::slice::from_ref(record.get(field)?)))
}

fn _is_zero(value: &PyValue) -> bool {
    match value {
        PyValue::Int(number) => number.decimal_unlimited() == "0",
        PyValue::Float(number) => *number == 0.0,
        PyValue::Decimal(DecimalValue::Finite(number)) => number.is_zero(),
        _ => false,
    }
}

/// The values of which `value`, a conditional, a `coalesce` or a `nullif`, shows one in a row.
fn _choices<'a>(
    records: &'a Records,
    value: &Value,
) -> Result<Option<Vec<&'a Value>>, SchemaError> {
    if value.kind()? != "operation" {
        return Ok(None);
    }
    let record = at(records, value)?;
    let operands = record.get("operands")?.tuple().unwrap_or_default();
    let token = |at: usize| match record
        .get("operator")?
        .tuple()
        .and_then(|names| names.get(at))
    {
        Some(Value::Str(name)) => Ok(name.as_str()),
        _ => Err(SchemaError::Python("TypeError")),
    };
    Ok(match (token(0)?, token(1)?, operands) {
        ("conditional", _, [yes, _, no]) => Some(vec![yes, no]),
        ("scalar_call", "coalesce", _) => Some(operands.iter().collect()),
        ("scalar_call", "nullif", [value, _]) => Some(vec![value]),
        _ => None,
    })
}

/// A WHERE can leave only None in a choice that reads a field. Keep the zero beside it
/// even when the test names a computed value or is itself named by a let.
fn _where_nulls(records: &Records) -> Result<HashSet<&Value>, SchemaError> {
    let (mut nulls, mut seen) = (HashSet::new(), HashSet::new());
    let mut pending = Vec::new();
    for row in records.values().filter(|r| r.address.kind == "row") {
        if *row.get("stage")? == Value::str("where") {
            pending.push((row.get("predicate")?, false));
        }
    }
    while let Some((value, tested)) = pending.pop() {
        if !seen.insert((value, tested)) {
            continue;
        }
        let record = at(records, value)?;
        match value.kind()? {
            "read" => {
                let port = record.get("port")?;
                if tested {
                    nulls.insert(port);
                }
                let input = at(records, port)?;
                if input.get("owner")?.kind()? == "row" {
                    pending.push((input.get("source")?, tested));
                }
            }
            "operation" => {
                let op = record.get("operator")?;
                let tested = tested || op.is_pair("null_test", "is_null");
                if tested || op.is_pair("binary", "and") {
                    let args = record.get("operands")?.tuple().unwrap_or_default();
                    pending.extend(args.iter().map(|arg| (arg, tested)));
                }
            }
            _ => {}
        }
    }
    Ok(nulls)
}

/// A field beside the zero can supply a value, unless a WHERE or a written None
/// can leave it empty. Follow projections too, as in `n = qty + None`.
fn _reads(records: &Records, value: &Value, nulls: &HashSet<&Value>) -> Result<bool, SchemaError> {
    let mut pending = vec![value];
    let mut seen = HashSet::new();
    let mut reads = false;
    while let Some(value) = pending.pop() {
        if !seen.insert(value) {
            continue;
        }
        if nulls.contains(value) || value.kind()? == "null_literal" {
            return Ok(false);
        }
        if let Some(inputs) = _column_inputs(records, value)? {
            // A let can name a choice of constants. Only its definition can
            // tell whether it reads a field, even through later row stages.
            reads |= match value.kind()? {
                "read" => false,
                "port" => {
                    let owner = at(records, value)?.get("owner")?;
                    owner.kind()? != "row"
                        || *at(records, owner)?.get("stage")? == Value::str("projection")
                }
                _ => true,
            };
            pending.extend(inputs);
            continue;
        }
        match value.kind()? {
            "literal" | "parameter_read" => {}
            "operation" => match _choices(records, value)? {
                Some(values) => pending.extend(values),
                None => {
                    let operands = at(records, value)?.get("operands")?.tuple();
                    pending.extend(operands.unwrap_or_default());
                }
            },
            _ => reads = true,
        }
    }
    Ok(reads)
}

/// The re-derived node a deferred check reads: a row value node, or a window argument standing
/// for its own placeholder leaf.
pub enum Image {
    Value(RowValue),
    Window(Arc<WindowArgument>),
}

impl Image {
    /// `image.realization` (a window argument has none: Python's AttributeError).
    fn realization(&self) -> Result<&Realization, Raised> {
        let realization = match self {
            Image::Value(RowValue::SQLOperation(node)) => &node.realization,
            Image::Value(RowValue::SQLParameterRead(node)) => &node.realization,
            Image::Value(RowValue::SQLStageReference(node)) => &node.realization,
            Image::Value(RowValue::SQLBlockRead(node)) => &node.realization,
            Image::Value(RowValue::SQLCapturedReference(node)) => &node.realization,
            Image::Value(RowValue::SQLListOperation(node)) => &node.realization,
            _ => {
                return Err(Raised::new(
                    "AttributeError",
                    "object has no attribute 'realization'",
                ));
            }
        };
        Ok(realization)
    }
}

/// py: `_project/project_execution_binding_verification.py:563`
/// A bound Int result has one exact range inside its carrier; its proof is that range or, for the
/// length of a Text, the carrier.
pub fn _int_range_discharged(
    image: &Image,
    _family: &str, // Python signature kept (RS-6); the check reads neither
    _named: &[PyValue],
) -> Result<bool, Raised> {
    let realization = image.realization()?;
    let bounds = rows::int_bounds(realization);
    let limits = rows::signed_range(&realization.storage);
    Ok(match (bounds, limits) {
        (Some(bounds), Some(limits)) => {
            !realization.binding
                && [Some(bounds), Some(limits)].contains(&realization.proven_int_range)
                && limits.0 <= bounds.0
                && bounds.0 <= bounds.1
                && bounds.1 <= limits.1
        }
        _ => false,
    })
}

/// py: `_project/project_execution_binding_verification.py:577`
/// A bound Text result has an exact width, which fits the cast around MySQL's CONCAT or REPLACE.
pub fn _text_width_discharged(
    image: &Image,
    family: &str,
    _named: &[PyValue], // Python signature kept (RS-6); the check does not read it
) -> Result<bool, Raised> {
    use pietto_emit::_project::project_sql_emission_rows as rows;
    let realization = image.realization()?;
    let cast = match image {
        Image::Value(RowValue::SQLOperation(operation))
            if family == "mysql"
                && matches!(operation.original.callee_name(), Some("concat" | "replace")) =>
        {
            rows::mysql_cast_width(operation, false)
        }
        _ => None,
    };
    let width = match realization.domain.get("max_characters") {
        Some(pyvalue::json::Value::Int(width)) => {
            let width = width.decimal_unlimited().parse::<i128>();
            width.is_ok_and(|width| width >= 0 && cast.is_none_or(|cast| width <= cast))
        }
        _ => false,
    };
    Ok(realization.tag == "Text" && !realization.binding && width)
}

/// py: `_project/project_execution_binding_verification.py:589`
/// A bound window count is one exact value inside its target interval: the image is the
/// re-derived window argument, whose role and target select the interval, and the caller's
/// value must be the leaf's exact domain.
pub fn _count_interval_discharged(
    image: &Image,
    family: &str,
    named: &[PyValue],
) -> Result<bool, Raised> {
    use pietto_emit::_project::project_sql_emission_windows::{
        SIGNED64, STRUCTURAL_COUNT_INTERVAL, count_storage,
    };
    let (role, leaf) = match image {
        Image::Window(argument) => (argument.role.as_str(), argument.parameter.as_ref()),
        // A LIMIT or a frame offset.
        Image::Value(RowValue::SQLParameterRead(leaf)) => (SIGNED64, Some(leaf)),
        Image::Value(_) => return Ok(false),
    };
    let Some(leaf) = leaf else {
        return Ok(false);
    };
    // Test seam (feature `forge-hooks`): Python's `monkeypatch.setattr(windowing,
    // "STRUCTURAL_COUNT_INTERVAL", narrowed)` before a binding is verified again.
    let table = STRUCTURAL_COUNT_INTERVAL;
    #[cfg(feature = "forge-hooks")]
    let table = pietto_emit::_project::forge_hooks::hook::<
        &'static [((&'static str, &'static str), (i64, i64))],
    >("windowing.STRUCTURAL_COUNT_INTERVAL")
    .unwrap_or(table);
    let interval = table
        .iter()
        .find(|(key, _)| *key == (family, role))
        .map(|(_, interval)| *interval);
    let ordinal = match &leaf.r#use.parameter {
        Some(Parameter::Compiled(p)) => Some(p.ordinal),
        Some(Parameter::Project(p)) => Some(p.ordinal),
        None => None,
    };
    let (Some((low, high)), Some(ordinal)) = (interval, ordinal) else {
        return Ok(false);
    };
    let Some(value) = usize::try_from(ordinal).ok().and_then(|i| named.get(i)) else {
        return Ok(false);
    };
    let PyValue::Int(value) = value else {
        return Ok(false);
    };
    let Ok(value) = value.decimal_unlimited().parse::<i64>() else {
        return Ok(false);
    };
    let realization = &leaf.realization;
    let kind = count_storage(family, role).ok_or_else(|| Raised::new("KeyError", family))?;
    Ok(low <= value
        && value <= high
        && realization.tag == "Int"
        && !realization.binding
        && realization.nullable == BoolOrStr::Bool(false)
        && realization.storage.len() == 1
        && realization
            .storage
            .get("kind")
            .is_some_and(|k| rows::str_is(k, kind))
        && rows::int_bounds(realization) == Some((value, value))
        && realization.proven_int_range == Some((value, value)))
}

/// A deferred check of `BINDING_CHECKS`.
pub type BindingCheck = fn(&Image, &str, &[PyValue]) -> Result<bool, Raised>;

/// py: `_project/project_execution_binding_verification.py:623`
/// Closed: a template obligation whose kind has no check here never binds.
pub const BINDING_CHECKS: &[(&str, BindingCheck)] = &[
    (rows::INT_RANGE_OBLIGATION, _int_range_discharged),
    (rows::TEXT_WIDTH_OBLIGATION, _text_width_discharged),
    ("structural_count_interval", _count_interval_discharged),
];

/// py: `_project/project_execution_binding_verification.py:630`
/// Every deferred check of the template holds for the re-derived binding.
pub fn _discharged(
    template: &ExecutionTemplate,
    artifact: &Artifact,
    named: &[PyValue],
) -> Result<(), Raised> {
    use pietto_emit::_project::project_sql_emission_ast::{
        Obligation, ValueRoot, row_binding_obligations, row_value_roots, spliced_value_nodes,
    };
    // A window argument stands for its own placeholder leaf: the count check needs its role, so
    // a count obligation images the argument. A capturing let's own nodes follow the read that
    // renders it, as the obligations themselves are collected.
    let nodes = |artifact: &Artifact| -> Vec<Image> {
        let ArtifactFields::Compiled(fields) = artifact.fields() else {
            unreachable!("a compiled binding")
        };
        row_value_roots(&fields.ast.units)
            .into_iter()
            .flat_map(|value| match value {
                ValueRoot::Window(argument) => vec![Image::Window(argument)],
                ValueRoot::Value(value) | ValueRoot::Again(value) => {
                    spliced_value_nodes(std::slice::from_ref(&value))
                        .into_iter()
                        .map(Image::Value)
                        .collect()
                }
            })
            .collect()
    };
    let (before, after) = (nodes(&template.artifact), nodes(artifact));
    let differs = |a: &Image, b: &Image| match (a, b) {
        (Image::Value(a), Image::Value(b)) => {
            std::mem::discriminant(a) != std::mem::discriminant(b)
        }
        (Image::Window(a), Image::Window(b)) => {
            a.role != b.role || a.parameter.is_none() != b.parameter.is_none()
        }
        _ => true,
    };
    if before.len() != after.len() || before.iter().zip(&after).any(|(a, b)| differs(a, b)) {
        return Err(binding_error("BINDING_OBLIGATIONS"));
    }
    let ArtifactFields::Compiled(fields) = template.artifact.fields() else {
        unreachable!("a compiled template")
    };
    let family = artifact.fields().family();
    for node in row_binding_obligations(&fields.ast.units) {
        // `images[id(node)]`: an operation, a LIMIT or a frame offset images its own re-derived
        // node, a window argument's parameter read the re-derived argument.
        let (realization, index) = match &node {
            Obligation::Operation(operation) => (
                &operation.realization,
                before.iter().position(|a| {
                    matches!(a, Image::Value(RowValue::SQLOperation(o)) if Arc::ptr_eq(o, operation))
                }),
            ),
            Obligation::Read(read) => (
                &read.realization,
                before.iter().position(|a| match a {
                    Image::Window(w) => w.parameter.as_ref().is_some_and(|p| Arc::ptr_eq(p, read)),
                    Image::Value(RowValue::SQLParameterRead(p)) => Arc::ptr_eq(p, read),
                    Image::Value(_) => false,
                }),
            ),
        };
        // Test seam (feature `forge-hooks`): Python's `monkeypatch.setattr(checking,
        // "BINDING_CHECKS", checks)`.
        let checks = BINDING_CHECKS;
        #[cfg(feature = "forge-hooks")]
        let checks = pietto_emit::_project::forge_hooks::hook::<
            &'static [(&'static str, BindingCheck)],
        >("checking.BINDING_CHECKS")
        .unwrap_or(checks);
        let check = realization.obligation.as_deref().and_then(|kind| {
            checks
                .iter()
                .find(|(k, _)| *k == kind)
                .map(|(_, check)| *check)
        });
        let Some(check) = check else {
            return Err(binding_error("BINDING_OBLIGATION_KIND"));
        };
        match index {
            Some(index) if check(&after[index], family, named)? => {}
            _ => return Err(binding_error("BINDING_OBLIGATION")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime, DecimalValue};

    fn dec(text: &str) -> PyValue {
        PyValue::Decimal(DecimalValue::Finite(
            pyvalue::decimal::PyDecimal::from_literal(text).expect("literal"),
        ))
    }

    fn text(value: PyValue) -> String {
        match value {
            PyValue::Str(s) => s.as_str().expect("UTF-8").to_owned(),
            other => panic!("not text: {other:?}"),
        }
    }

    /// The oracle's `native_value` (191f0eed) on the same arguments.
    #[test]
    fn native_value_matches_the_oracle() {
        let date = Date {
            year: 2024,
            month: 2,
            day: 29,
        };
        let stamp = Datetime {
            date: Date {
                year: 2024,
                month: 1,
                day: 2,
            },
            hour: 3,
            minute: 4,
            second: 5,
            microsecond: 60,
            utcoffset: None,
        };
        let v = |tag, value, family| native_value(tag, &value, family).expect("value");
        assert!(
            matches!(v("Bool", PyValue::Bool(true), "mysql"), PyValue::Int(i) if i == 1.into())
        );
        assert!(matches!(
            v("Bool", PyValue::Bool(false), "postgres"),
            PyValue::Bool(false)
        ));
        assert!(
            matches!(v("Int", PyValue::Int(7.into()), "mysql"), PyValue::Int(i) if i == 7.into())
        );
        assert_eq!(text(v("Decimal", dec("1.500"), "postgres")), "1.5");
        assert_eq!(text(v("Decimal", dec("-0E+3"), "mysql")), "0");
        assert_eq!(text(v("Decimal", dec("12E+2"), "mysql")), "1200");
        assert_eq!(text(v("Date", PyValue::Date(date), "mysql")), "2024-02-29");
        assert_eq!(
            text(v("Timestamp", PyValue::Datetime(stamp), "postgres")),
            "2024-01-02 03:04:05.000060"
        );
        assert_eq!(
            text(v("UUID", PyValue::Uuid(0x1234), "postgres")),
            "00000000-0000-0000-0000-000000001234"
        );
        assert_eq!(text(v("Text", PyValue::Str("x".into()), "mysql")), "x");
        assert!(matches!(
            v("Decimal", PyValue::None, "mysql"),
            PyValue::None
        ));
    }
}
