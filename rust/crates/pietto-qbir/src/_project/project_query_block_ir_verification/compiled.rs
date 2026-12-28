//! The compiled-IR family (py 5205-6006): checks return `CompiledError("COMPILED_" + ..)`
//! through `need`, or the Python exception class a malformed record graph raises.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Records, SchemaError, Value, compiled_grouping_sets,
};
use pietto_project_base::moved::_project::project_compiled_verification::need as need_;
use pietto_project_core::_project::model::{ProjectResolvedTypeKind, ProjectRowFieldNullability};
use pietto_project_core::_project::project_grain::{
    CompiledGrainFactorIdentity, ProjectGrainBasisState, ProjectGrainFactorIdentity,
    ProjectGrainFactorKind,
};
use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
use pietto_project_core::_project::project_row_keys::{
    ProjectRowUniquenessStrength as Strength, resolved_uniqueness_strength,
};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pyvalue::PyError;

use super::{
    _FDSignature, _KeySignature, _actual_fd_signatures, _actual_key_signatures, _class_signatures,
    _expected_imaged_key_fd_signatures, _fd_index_valid, _fds_match, _frontier_key_signatures,
    _grouped_choice_signatures, _grouped_class_signatures, _grouped_key_signatures, _linked_groups,
    _nested_positions, _property_shape_valid, _with_ended_key_fd_signatures,
    _with_key_fd_signatures, Props,
};
use crate::_project::project_query_block_ir::{
    CompiledBuiltOperators, CompiledIROperator, CompiledQueryBlockIR, compiled_operator_records,
};

type R<T> = Result<T, SchemaError>;
const KEY_ERROR: SchemaError = SchemaError::Python("KeyError");

fn need(condition: bool, category: &str) -> R<()> {
    need_(condition, category).map_err(SchemaError::from)
}
fn py(error: PyError) -> SchemaError {
    SchemaError::Python(error.kind.name())
}
fn at<'a, K: std::borrow::Borrow<Address> + std::hash::Hash + Eq, V>(
    mapping: &'a indexmap::IndexMap<K, V>,
    value: &Value,
) -> R<&'a V> {
    value
        .address()
        .and_then(|address| mapping.get(address))
        .ok_or(KEY_ERROR)
}
fn built_at<'a>(
    built: &'a CompiledBuiltOperators,
    value: &Value,
) -> R<&'a Arc<CompiledIROperator>> {
    value
        .address()
        .and_then(|address| built.get(address))
        .ok_or(KEY_ERROR)
}
fn items(value: &Value) -> R<&[Value]> {
    match value {
        Value::Tuple(items) => Ok(items),
        _ => Err(SchemaError::Python("TypeError")),
    }
}
fn is_str(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(item) if item == text)
}
fn truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}
fn same_ref(a: &Arc<CompiledIRReference>, b: &Arc<CompiledIRReference>) -> bool {
    Arc::ptr_eq(a, b)
}
fn same_refs(a: &[Arc<CompiledIRReference>], b: &[Arc<CompiledIRReference>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
}
fn same_option<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}
fn compiled_identity(
    identity: &ProjectGrainFactorIdentity,
) -> R<&Arc<CompiledGrainFactorIdentity>> {
    match identity {
        ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) => Ok(item),
        // An authored identity has no compiled `base`/`ref` fields.
        _ => Err(SchemaError::Python("AttributeError")),
    }
}
fn subset(items: &[i64], of: &[i64]) -> bool {
    items.iter().all(|item| of.contains(item))
}
fn same_set(a: &[i64], b: &[i64]) -> bool {
    subset(a, b) && subset(b, a)
}
fn non_null(properties: &Props, positions: &[i64]) -> R<bool> {
    for position in positions {
        let value = usize::try_from(*position)
            .ok()
            .and_then(|position| properties.value_classes.get(position))
            .ok_or(SchemaError::Python("IndexError"))?;
        if !value
            .members
            .iter()
            .all(|m| m.effective_nullability == ProjectRowFieldNullability::NonNull)
        {
            return Ok(false);
        }
    }
    Ok(true)
}
/// py: `_project/project_query_block_ir_verification.py:5205`. Check every resolved operator,
/// ordered input and retained field against its owner. Python's exact-type checks
/// (`IR_ROOT`, `IR_SEMANTICS`, `IR_PROPERTIES`) are the Rust types. shortcut: the compiled
/// scope is still `py::Object` (no identity), so the `scope is root.scope` checks wait for
/// core's scope type, as in `CompiledGrainFactorIdentity::__post_init__`.
pub fn _verify_compiled_query_block_ir(
    port: &dyn pietto_project_core::ports::CompletionPort,
    root: &Arc<CompiledQueryBlockIR>,
) -> R<Arc<CompiledQueryBlockIR>> {
    let completed = &root.completed;
    pietto_project_core::_project::project_completed_semantics::verify_compiled_semantics(
        port, completed,
    )?;
    let records = &completed.root.records;
    need(
        root.references.len() == records.len()
            && root.references.keys().all(|a| records.contains_key(&**a)),
        "IR_REFERENCE_INVENTORY",
    )?;
    for (address, reference) in &root.references {
        need(
            reference.kind == address.kind && reference.position == address.position,
            "IR_REFERENCE",
        )?;
    }
    let expected = compiled_operator_records(records)?;
    need(
        root.operators.len() == expected.len(),
        "IR_OPERATOR_INVENTORY",
    )?;
    let owners: std::collections::HashMap<&Address, _> = completed
        .declarations
        .iter()
        .map(|d| (&*d.address, d))
        .collect();
    let facts: std::collections::HashMap<&Address, _> =
        completed.facts.iter().map(|f| (&*f.address, f)).collect();
    need(facts.len() == completed.facts.len(), "IR_FACT_INVENTORY")?;
    for (actual, record) in root.operators.iter().zip(&expected) {
        let address = &record.address;
        let here = Value::Address(address.clone());
        let declaration = record.get(if address.kind == "source" {
            "declaration"
        } else {
            "owner"
        })?;
        need(
            same_ref(
                &actual.r#ref,
                root.references.get(address).ok_or(KEY_ERROR)?,
            ) && Arc::ptr_eq(&actual.record, record)
                && Arc::ptr_eq(
                    &actual.owner,
                    declaration
                        .address()
                        .and_then(|a| owners.get(a))
                        .ok_or(KEY_ERROR)?,
                )
                && actual.kind == address.kind,
            "IR_OPERATOR",
        )?;
        let inputs: Vec<Arc<CompiledIRReference>> = if address.kind == "unnest" {
            vec![
                at(
                    &root.references,
                    at(records, record.get("source")?)?.get("owner")?,
                )?
                .clone(),
            ]
        } else {
            records
                .with("use", "consumer", &here)?
                .into_iter()
                .map(|r| Ok(at(&root.references, r.get("producer")?)?.clone()))
                .collect::<R<_>>()?
        };
        need(same_refs(&actual.inputs, &inputs), "IR_INPUTS")?;
        let ports = records.with("port", "owner", &here)?;
        need(actual.fields.len() == ports.len(), "IR_FIELDS")?;
        for (position, (retained, port)) in actual.fields.iter().zip(&ports).enumerate() {
            let fact = *facts.get(&port.address).ok_or(KEY_ERROR)?;
            need(
                same_ref(
                    &retained.r#ref,
                    root.references.get(&port.address).ok_or(KEY_ERROR)?,
                ) && same_ref(&retained.owner, &actual.r#ref)
                    && retained.field_position == position as i64
                    && Arc::ptr_eq(&retained.fact, fact)
                    && Arc::ptr_eq(&fact.root, &completed.root),
                "IR_FIELD_OWNER",
            )?;
            let evidence = &retained.evidence;
            need(
                evidence.field_def.is_none()
                    && match &fact.nested {
                        None => {
                            let kind = match fact.value_type.resolved_type.kind {
                                pietto_semantic::semantic::model::TypeKind::Enum => {
                                    ProjectResolvedTypeKind::Enum
                                }
                                _ => ProjectResolvedTypeKind::Builtin,
                            };
                            evidence.resolved_type.kind == kind
                        }
                        Some(nested) => Arc::ptr_eq(&evidence.resolved_type, nested),
                    }
                    && Value::Str(evidence.name.clone()) == *port.get("label")?
                    && evidence.resolved_type.name == fact.value_type.resolved_type.name
                    && evidence.nullability.value() == fact.value_type.nullability.value(),
                "IR_FIELD_FACT",
            )?;
        }
    }
    need(
        Arc::ptr_eq(&root.grain_origin.root, &completed.root),
        "IR_GRAIN_ORIGIN",
    )?;
    for (position, operator) in root.operators.iter().enumerate() {
        let output = &operator.output;
        // Python holds one fields tuple; Rust holds copies of its items.
        need(
            same_ref(&output.node, &operator.r#ref)
                && output.r#ref.kind == "relation_output"
                && output.r#ref.position == position as i64
                && output.fields.len() == operator.fields.len()
                && output
                    .fields
                    .iter()
                    .zip(&operator.fields)
                    .all(|(a, b)| Arc::ptr_eq(a, b)),
            "IR_OUTPUT",
        )?;
        let props = &operator.properties;
        need(
            same_ref(&props.multiplicity.owner, &operator.r#ref)
                && props.multiplicity.kind == "bag_multiplicity"
                && props.multiplicity.value == Value::Tuple(vec![Value::Str("bag".to_owned())]),
            "IR_MULTIPLICITY",
        )?;
        let expected_order = if operator.kind == "result" {
            operator.record.get("ordering")?.clone()
        } else {
            Value::Tuple(Vec::new())
        };
        need(
            same_ref(&props.ordering.owner, &operator.r#ref)
                && props.ordering.kind == "ordering"
                && props.ordering.value == expected_order,
            "IR_ORDERING",
        )?;
        let relational = &props.relational;
        let row_output = Rel::ProjectIRRelationalRowOutputExtension(output.clone());
        need(
            relational.output.is(&row_output)
                && _property_shape_valid(relational).map_err(py)?
                && _fd_index_valid(relational).map_err(py)?,
            "IR_RELATIONAL",
        )?;
        need(
            relational.grain.output.is(&row_output)
                && std::ptr::addr_eq(
                    Arc::as_ptr(&relational.grain.origin_set),
                    Arc::as_ptr(&root.grain_origin),
                ),
            "IR_GRAIN_ROOT",
        )?;
        for factor in &relational.grain.factors {
            let ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(identity) =
                &factor.identity
            else {
                need(false, "IR_GRAIN_FACTOR")?;
                continue;
            };
            need(
                Arc::ptr_eq(&identity.origin, &root.grain_origin),
                "IR_GRAIN_FACTOR",
            )?;
            identity.__post_init__();
        }
        let expected_limit = if operator.kind == "result" {
            operator.record.get("limit")?.clone()
        } else {
            Value::None
        };
        need(
            props.cardinality.is_none() == (expected_limit == Value::None),
            "IR_CARDINALITY",
        )?;
        if let Some(cardinality) = &props.cardinality {
            need(
                same_ref(&cardinality.owner, &operator.r#ref)
                    && cardinality.kind == "cardinality"
                    && cardinality.value == Value::Tuple(vec![expected_limit]),
                "IR_CARDINALITY",
            )?;
        }
    }
    verify_compiled_property_laws(root)?;
    let terminal = at(
        records,
        &Value::Address(completed.root.description.query.clone()),
    )?
    .get("terminal")?;
    let mut selected = false;
    for item in &root.operators {
        if Arc::ptr_eq(&root.selected, item)
            && same_ref(&item.r#ref, at(&root.references, terminal)?)
        {
            selected = true;
            break;
        }
    }
    need(selected, "IR_SELECTED")?;
    Ok(root.clone())
}

/// py: `_project/project_query_block_ir_verification.py:5404`. The complete IR check;
/// repeated checks of these exact objects inside one top-level call rely on the completed one.
pub fn verify_compiled_query_block_ir(
    port: &dyn pietto_project_core::ports::CompletionPort,
    root: &Arc<CompiledQueryBlockIR>,
) -> R<Arc<CompiledQueryBlockIR>> {
    let subject: pietto_project_base::_project::project_verification_scope::Subject = root.clone();
    pietto_project_base::_project::project_verification_scope::once(
        "project_query_block_ir_verification._verify_compiled_query_block_ir",
        &[subject],
        || _verify_compiled_query_block_ir(port, root).map(|_| ()),
    )?;
    Ok(root.clone())
}

/// A factor that a JOIN introduced.
fn joined_factor(identity: &ProjectGrainFactorIdentity) -> bool {
    matches!(identity,
        ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) if item.base.is_some())
}

/// `base_grain` of `verify_compiled_property_laws`.
fn base_grain(
    operator: &CompiledIROperator,
    kind: Option<ProjectGrainFactorKind>,
    state: ProjectGrainBasisState,
    incoming: Option<&Props>,
) -> R<()> {
    if let Some(kind) = kind {
        base_factor(operator, kind, state, incoming)?;
        return Ok(());
    }
    let actual = &operator.properties.relational.grain;
    need(
        actual.state == state && actual.active.is_empty(),
        "PROPERTY_GLOBAL",
    )
}

/// A concrete base has one checked factor. Only global rows omit a factor.
fn base_factor<'a>(
    operator: &'a CompiledIROperator,
    kind: ProjectGrainFactorKind,
    state: ProjectGrainBasisState,
    incoming: Option<&Props>,
) -> R<&'a ProjectGrainFactorIdentity> {
    let actual = &operator.properties.relational.grain;
    need(
        actual.state == state && actual.active.len() == 1,
        "PROPERTY_BASE_GRAIN",
    )?;
    let identity = &actual.active[0];
    let factor = compiled_identity(identity)?;
    need(
        factor.base.is_none()
            && same_ref(&factor.r#ref, &operator.r#ref)
            && factor.kind == kind
            && factor.introduction_use.is_none(),
        "PROPERTY_BASE_FACTOR",
    )?;
    let expected = incoming
        .into_iter()
        .flat_map(|input| &input.grain.factors)
        .map(|factor| &factor.identity)
        .chain(std::iter::once(identity));
    need(
        actual.factors.iter().map(|f| &f.identity).eq(expected),
        "PROPERTY_BASE_FACTORS",
    )?;
    Ok(identity)
}

/// py: `_project/project_query_block_ir_verification.py:5410`. Independent signatures from
/// resolved inputs; never call property builders.
pub fn verify_compiled_property_laws(root: &CompiledQueryBlockIR) -> R<()> {
    let records = &root.completed.root.records;
    let mut built = CompiledBuiltOperators::new();
    // The literals of the whole query: read once, at the first WHERE or GROUP BY.
    let literals = std::cell::LazyCell::new(|| {
        pietto_project_core::_project::project_completed_semantics::compiled_literals(
            &root.completed.facts,
        )
    });
    for operator in &root.operators {
        let record = &operator.record;
        let kind = operator.kind.as_str();
        let actual = &operator.properties.relational;
        let width = actual.fields.len() as i64;
        let singletons = |skip: &std::collections::BTreeSet<i64>| -> Vec<Vec<i64>> {
            (0..width)
                .filter(|i| !skip.contains(i))
                .map(|i| vec![i])
                .collect()
        };
        let (keys, fds): (Vec<_KeySignature>, Vec<_FDSignature>) = match kind {
            "source" => {
                need(
                    _class_signatures(actual) == singletons(&Default::default()),
                    "PROPERTY_SOURCE_CLASSES",
                )?;
                let mut candidates = Vec::new();
                let here = Value::Address(record.address.clone());
                for unique in records.with("source_unique", "source", &here)? {
                    let mut indices = Vec::new();
                    for i in 0..width {
                        for a in items(unique.get("fields")?)? {
                            if *at(records, a)?.get("ordinal")? == Value::Int(i) {
                                indices.push(i);
                                break;
                            }
                        }
                    }
                    let nullabilities: Vec<_> = indices
                        .iter()
                        .map(|i| actual.fields[*i as usize].effective_nullability)
                        .collect();
                    candidates.push((
                        indices,
                        resolved_uniqueness_strength(&nullabilities)
                            .map_err(|_| SchemaError::Python("ValueError"))?,
                    ));
                }
                let keys = _frontier_key_signatures(&candidates);
                let fds = _with_key_fd_signatures(Vec::new(), &keys, actual.value_classes.len());
                base_grain(
                    operator,
                    Some(ProjectGrainFactorKind::SourceDomain),
                    ProjectGrainBasisState::Factorized,
                    None,
                )?;
                need(
                    actual.grain.dependencies.is_empty(),
                    "PROPERTY_SOURCE_DEPENDENCIES",
                )?;
                (keys, fds)
            }
            "row" | "window" | "result" => {
                let incoming = &built_at(&built, record.get("input")?)?
                    .properties
                    .relational;
                // The outputs that read each field of the input.
                let mut readers: HashMap<&Value, Vec<i64>> = HashMap::new();
                for (i, output) in items(record.get("outputs")?)?.iter().enumerate() {
                    let source = at(records, at(records, output)?.get("source")?)?;
                    if source.address.kind == "read" && !is_str(source.get("role")?, "capture") {
                        let ordinal = at(records, source.get("port")?)?.get("ordinal")?;
                        readers.entry(ordinal).or_default().push(i as i64);
                    }
                }
                let mut images: Vec<Option<Vec<i64>>> = Vec::new();
                for value in &incoming.value_classes {
                    let mut image: Vec<i64> = (value.members.iter())
                        .filter_map(|m| readers.get(&Value::Int(m.field_position)))
                        .flatten()
                        .copied()
                        .collect();
                    image.sort_unstable();
                    images.push((!image.is_empty()).then_some(image));
                }
                let groups: Vec<Vec<i64>> = images.iter().flatten().cloned().collect();
                // A Collect's nested field is in no value class (D-S04-3).
                let mut used = _nested_positions(actual);
                used.extend(groups.iter().flatten().copied());
                let mut expected_classes = groups;
                expected_classes.extend(singletons(&used));
                expected_classes.sort_by_key(|group| group.iter().min().copied());
                need(
                    _class_signatures(actual) == expected_classes,
                    "PROPERTY_IMAGE_CLASSES",
                )?;
                let (keys, fds) =
                    _expected_imaged_key_fd_signatures(incoming, actual, &images, false)
                        .map_err(py)?;
                let classes = _class_signatures(actual);
                let mut fixed: indexmap::IndexMap<i64, bool> = indexmap::IndexMap::new();
                if kind == "row" && is_str(record.get("stage")?, "where") {
                    for (port, value) in
                        pietto_project_base::_project::project_compiled_schema::compiled_where_fixed_ports(
                            records, record, &literals,
                        )?
                    {
                        let ordinal = at(records, &port)?.get("ordinal")?;
                        let image = images
                            .iter()
                            .zip(&incoming.value_classes)
                            .find(|(_, group)| {
                                group
                                    .members
                                    .iter()
                                    .any(|m| Value::Int(m.field_position) == *ordinal)
                            })
                            .and_then(|(image, _)| image.as_ref());
                        if let Some(image) = image {
                            let position = classes
                                .iter()
                                .position(|class| class == image)
                                .ok_or(SchemaError::Python("ValueError"))?;
                            let mark = fixed.entry(position as i64).or_insert(false);
                            *mark = *mark || value;
                        }
                    }
                }
                let (mut keys, fds) =
                    super::_fixed_class_signatures(&keys, &fds, &fixed, actual.value_classes.len());
                if kind == "result"
                    && truthy(record.get("distinct")?)
                    && !actual.value_classes.is_empty()
                    && _nested_positions(actual).is_empty()
                {
                    // Independently: a SELECT DISTINCT row is a key.
                    keys.push((
                        (0..actual.value_classes.len() as i64).collect(),
                        Strength::Strict,
                    ));
                    keys = _frontier_key_signatures(&keys);
                }
                if kind == "result" && truthy(record.get("distinct")?) {
                    let factor_kind = (incoming.grain.state != ProjectGrainBasisState::Global)
                        .then_some(ProjectGrainFactorKind::DistinctDomain);
                    let state = if factor_kind.is_none() {
                        ProjectGrainBasisState::Global
                    } else {
                        ProjectGrainBasisState::Factorized
                    };
                    base_grain(operator, factor_kind, state, None)?;
                    need(
                        actual.grain.dependencies.is_empty(),
                        "PROPERTY_DISTINCT_DEPENDENCIES",
                    )?;
                } else if kind == "row"
                    && is_str(record.get("stage")?, "projection")
                    && (incoming.grain.factors.iter()).any(|f| joined_factor(&f.identity))
                {
                    // Independently: no factor of the unit's own JOINs leaves its projection.
                    if incoming.grain.active.iter().any(joined_factor) {
                        base_grain(
                            operator,
                            Some(ProjectGrainFactorKind::RelationDomain),
                            incoming.grain.state,
                            None,
                        )?;
                    }
                    need(
                        actual.grain.state == incoming.grain.state
                            && (actual.grain.active == incoming.grain.active
                                || incoming.grain.active.iter().any(joined_factor))
                            && (actual.grain.factors.iter().map(|f| &f.identity))
                                .eq(&actual.grain.active)
                            && actual.grain.dependencies.is_empty(),
                        "PROPERTY_IMAGE_GRAIN",
                    )?;
                } else {
                    need(
                        actual.grain.state == incoming.grain.state
                            && actual.grain.factors == incoming.grain.factors
                            && actual.grain.active == incoming.grain.active
                            && actual.grain.dependencies == incoming.grain.dependencies,
                        "PROPERTY_IMAGE_GRAIN",
                    )?;
                }
                (keys, fds)
            }
            "aggregate" => {
                let incoming = &built_at(&built, record.get("input")?)?
                    .properties
                    .relational;
                let group_keys = items(record.get("keys")?)?;
                let count = group_keys.len() as i64;
                let nested = _nested_positions(actual);
                // Only a no-JOIN body's GROUP BY keys have links and input images.
                let mut ports: Vec<Option<Value>> = vec![None; group_keys.len()];
                let mut links = None;
                // The groups of several sets have no key, no equal keys and no dependency.
                let several_sets = !compiled_grouping_sets(records, &record.address)?.is_empty();
                if count > 0 && record.get("risk_law")?.is_none() && !several_sets {
                    let (found, equal, constant) =
                        pietto_project_base::_project::project_compiled_schema::compiled_group_key_links(
                            records,
                            record,
                            &literals,
                        )?;
                    ports = found;
                    links = Some((equal, constant));
                }
                let linked = _linked_groups(
                    &(0..count).map(|i| vec![i]).collect::<Vec<_>>(),
                    links.as_ref(),
                );
                let signatures = _grouped_class_signatures(&linked, width, &nested);
                need(
                    _class_signatures(actual) == signatures,
                    "PROPERTY_GROUP_CLASSES",
                )?;
                let mut keys = Vec::new();
                if count > 0 && !several_sets {
                    // A nested GROUP BY key (D73.05) is in no value class: only a key of the
                    // input that the other keys hold names the groups.
                    let images: Vec<Option<i64>> = linked
                        .iter()
                        .map(|group| {
                            if nested.contains(&group[0]) {
                                return Ok(None);
                            }
                            signatures
                                .iter()
                                .position(|signature| signature == group)
                                .map(|i| i as i64)
                                .ok_or(SchemaError::Python("ValueError"))
                                .map(Some)
                        })
                        .collect::<R<_>>()?;
                    let ordinal = |port: &Value| -> R<i64> {
                        match at(records, port)?.get("ordinal")? {
                            Value::Int(position) => Ok(*position),
                            _ => Err(SchemaError::Python("TypeError")),
                        }
                    };
                    let sources: Vec<Option<i64>> = ports
                        .iter()
                        .map(|port| port.as_ref().map(ordinal).transpose())
                        .collect::<R<_>>()?;
                    let source_classes: Vec<Option<usize>> = sources
                        .iter()
                        .zip(&images)
                        .map(|(source, image)| match source {
                            Some(source) if image.is_some() => incoming
                                .value_classes
                                .iter()
                                .position(|c| c.members.iter().any(|m| m.field_position == *source))
                                .map(Some)
                                .ok_or(SchemaError::Python("RuntimeError")),
                            _ => Ok(None),
                        })
                        .collect::<R<_>>()?;
                    // The input position each key of a no-JOIN body compares itself.
                    let compared: Vec<Option<i64>> = group_keys
                        .iter()
                        .map(|a| {
                            (links.is_some())
                                .then(|| ordinal(at(records, a)?.get("port")?))
                                .transpose()
                        })
                        .collect::<R<_>>()?;
                    let (equal, constant) = links.clone().unwrap_or_else(|| {
                        (
                            (0..group_keys.len()).collect(),
                            vec![false; group_keys.len()],
                        )
                    });
                    keys = _grouped_choice_signatures(
                        _grouped_key_signatures(&images, &source_classes, &constant, &equal),
                        &images,
                        &sources,
                        &compared,
                        &incoming.keys,
                    );
                }
                let fds = _with_key_fd_signatures(Vec::new(), &keys, actual.value_classes.len());
                if count > 0 {
                    let factor = base_factor(
                        operator,
                        ProjectGrainFactorKind::GroupDomain,
                        ProjectGrainBasisState::Factorized,
                        Some(incoming),
                    )?;
                    let grouped_positions = group_keys
                        .iter()
                        .map(|a| {
                            Ok(at(records, at(records, a)?.get("port")?)?
                                .get("ordinal")?
                                .clone())
                        })
                        .collect::<R<Vec<_>>>()?;
                    let grouped_classes: Vec<_> = incoming
                        .value_classes
                        .iter()
                        .filter(|c| {
                            c.members
                                .iter()
                                .any(|m| grouped_positions.contains(&Value::Int(m.field_position)))
                        })
                        .collect();
                    let determines = incoming.keys.iter().any(|k| {
                        k.strength == Strength::Strict
                            && k.determinants.iter().all(|d| grouped_classes.contains(&d))
                    });
                    let active = incoming.grain.active.as_slice();
                    let grouped = std::slice::from_ref(factor);
                    let group_dependency = !active.is_empty() && !several_sets;
                    let edges = [
                        group_dependency.then_some((active, grouped)),
                        (group_dependency && determines).then_some((grouped, active)),
                    ];
                    let prefix = &incoming.grain.dependencies;
                    let dependencies = &actual.grain.dependencies;
                    need(
                        dependencies.len() >= prefix.len()
                            && dependencies[..prefix.len()] == prefix[..]
                            && dependencies[prefix.len()..]
                                .iter()
                                .map(|d| (d.determinants.as_slice(), d.dependents.as_slice()))
                                .eq(edges.into_iter().flatten()),
                        "PROPERTY_GROUP_DEPENDENCIES",
                    )?;
                } else {
                    base_grain(operator, None, ProjectGrainBasisState::Global, None)?;
                    need(
                        actual.grain.factors == incoming.grain.factors
                            && actual.grain.dependencies == incoming.grain.dependencies,
                        "PROPERTY_GLOBAL_GRAIN",
                    )?;
                }
                (keys, fds)
            }
            "set" => {
                let inputs = items(record.get("operands")?)?
                    .iter()
                    .map(|a| {
                        Ok(built_at(&built, at(records, a)?.get("producer")?)?
                            .properties
                            .relational
                            .clone())
                    })
                    .collect::<R<Vec<_>>>()?;
                let set_kind = record.get("kind")?;
                let subset: &[Props] =
                    if is_str(set_kind, "union") || is_str(set_kind, "recursive_union") {
                        &[]
                    } else if is_str(set_kind, "intersect") {
                        &inputs
                    } else {
                        &inputs[..inputs.len().min(1)]
                    };
                let mut groups: Vec<Vec<i64>> = (0..width).map(|i| vec![i]).collect();
                for incoming in subset {
                    for c in &incoming.value_classes {
                        let positions: Vec<i64> =
                            c.members.iter().map(|m| m.field_position).collect();
                        let (hit, rest): (Vec<_>, Vec<_>) = groups
                            .into_iter()
                            .partition(|g| g.iter().any(|i| positions.contains(i)));
                        let mut merged: Vec<i64> = hit.into_iter().flatten().collect();
                        merged.sort_unstable();
                        groups = rest;
                        groups.push(merged);
                    }
                }
                // `min()` of an empty group is CPython's ValueError.
                if groups.iter().any(Vec::is_empty) {
                    return Err(SchemaError::Python("ValueError"));
                }
                groups.sort_by_key(|g| g[0]);
                let classes = groups;
                need(_class_signatures(actual) == classes, "PROPERTY_SET_CLASSES")?;
                let (mut candidates, mut inherited) = (Vec::new(), Vec::new());
                for incoming in subset {
                    let images = incoming
                        .value_classes
                        .iter()
                        .map(|c| {
                            classes
                                .iter()
                                .find(|g| g.contains(&c.members[0].field_position))
                                .cloned()
                                // `next()` exhausted inside a generator is a RuntimeError.
                                .ok_or(SchemaError::Python("RuntimeError"))
                                .map(Some)
                        })
                        .collect::<R<Vec<_>>>()?;
                    let (mapped_keys, mapped_fds) =
                        _expected_imaged_key_fd_signatures(incoming, actual, &images, true)
                            .map_err(py)?;
                    candidates.extend(mapped_keys);
                    inherited.extend(mapped_fds);
                }
                let keys = _frontier_key_signatures(&candidates);
                let fds = _with_key_fd_signatures(inherited, &keys, classes.len());
                if is_str(record.get("quantifier")?, "distinct") || is_str(set_kind, "union") {
                    base_grain(
                        operator,
                        Some(ProjectGrainFactorKind::SetDomain),
                        ProjectGrainBasisState::Factorized,
                        None,
                    )?;
                    need(
                        actual.grain.dependencies.is_empty(),
                        "PROPERTY_SET_DEPENDENCIES",
                    )?;
                } else {
                    let first = inputs.first().ok_or(SchemaError::Python("IndexError"))?;
                    let left = &first.grain;
                    let expected_state = if left.state == ProjectGrainBasisState::Global
                        || (is_str(set_kind, "intersect")
                            && inputs
                                .iter()
                                .any(|i| i.grain.state == ProjectGrainBasisState::Global))
                    {
                        ProjectGrainBasisState::Global
                    } else if left.state == ProjectGrainBasisState::Factorized
                        && first.keys.iter().any(|k| k.strength == Strength::Strict)
                    {
                        left.state
                    } else {
                        ProjectGrainBasisState::Unknown
                    };
                    // A keyless subset of a factorized input is its own row domain.
                    let fresh = expected_state == ProjectGrainBasisState::Unknown
                        && left.state == ProjectGrainBasisState::Factorized;
                    if fresh {
                        base_grain(
                            operator,
                            Some(ProjectGrainFactorKind::SetDomain),
                            ProjectGrainBasisState::Factorized,
                            None,
                        )?;
                        need(
                            actual.grain.dependencies.is_empty(),
                            "PROPERTY_SET_DEPENDENCIES",
                        )?;
                    } else if expected_state == ProjectGrainBasisState::Global {
                        need(actual.grain.state == expected_state, "PROPERTY_SET_GRAIN")?;
                        need(
                            actual.grain.active.is_empty()
                                && actual.grain.factors.is_empty()
                                && actual.grain.dependencies.is_empty(),
                            "PROPERTY_SET_GLOBAL",
                        )?;
                    } else {
                        need(actual.grain.state == expected_state, "PROPERTY_SET_GRAIN")?;
                        let active: &[ProjectGrainFactorIdentity] =
                            if expected_state == ProjectGrainBasisState::Factorized {
                                &left.active
                            } else {
                                &[]
                            };
                        need(
                            actual.grain.factors == left.factors
                                && actual.grain.dependencies == left.dependencies
                                && actual.grain.active == active,
                            "PROPERTY_SET_SUBSET",
                        )?;
                    }
                }
                (keys, fds)
            }
            "join" => {
                let signatures =
                    compiled_join_property_signatures(root, records, operator, &built)?;
                verify_compiled_join_grain(root, records, operator, &built)?;
                signatures
            }
            "values" | "table_function" | "unnest" => {
                let expected_inputs = if kind == "unnest" {
                    vec![
                        at(
                            &root.references,
                            at(records, record.get("source")?)?.get("owner")?,
                        )?
                        .clone(),
                    ]
                } else {
                    Vec::new()
                };
                need(
                    same_refs(&operator.inputs, &expected_inputs)
                        && _class_signatures(actual) == singletons(&Default::default())
                        && actual.grain.state == ProjectGrainBasisState::Unknown
                        && actual.grain.factors.is_empty()
                        && actual.grain.active.is_empty()
                        && actual.grain.dependencies.is_empty(),
                    "PROPERTY_VALUES",
                )?;
                (Vec::new(), Vec::new())
            }
            _ => return Err(SchemaError::Python("ValueError")),
        };
        let at_most_one = if kind == "result" {
            matches!(record.get("limit")?, Value::Int(limit) if *limit <= 1)
                && !pietto_project_base::_project::project_compiled_schema::unit_position(record)?
                    .is_none()
        } else if kind == "set" && *record.get("kind")? == Value::Str("except".to_owned()) {
            let operands = record
                .get("operands")?
                .tuple()
                .ok_or(SchemaError::Python("TypeError"))?;
            let first = at(
                records,
                operands.first().ok_or(SchemaError::Python("IndexError"))?,
            )?
            .get("producer")?;
            let mut repeated = false;
            for a in &operands[1..] {
                if at(records, a)?.get("producer")? == first {
                    repeated = true;
                    break;
                }
            }
            repeated
                && !pietto_project_base::_project::project_compiled_schema::reads_inline_limit(
                    records, first,
                )?
        } else {
            false
        };
        let (keys, fds) = if at_most_one {
            // Independently: a LIMIT of 0 or 1 outside a capturing let, or an
            // EXCEPT of its own left relation whose reads give the same rows,
            // keeps at most one row.
            super::_at_most_one_row_signatures(&keys, &fds, actual.value_classes.len())
        } else {
            (keys, fds)
        };
        need(
            _actual_key_signatures(actual).map_err(py)? == keys
                && _fds_match(actual, &fds).map_err(py)?,
            "PROPERTY_KEY_FD_DERIVATION",
        )?;
        built.insert(record.address.clone(), operator.clone());
    }
    Ok(())
}

/// The tuple `_compiled_join_inputs` returns (its `parents` are read through `left`/`right`).
pub struct CompiledJoinInputs<'a> {
    pub uses: Vec<&'a Arc<Record>>,
    pub left: Props,
    pub right: Props,
    pub matched: (Vec<i64>, Vec<i64>),
    pub forward: bool,
    pub reverse: bool,
}

/// The value-class indices of `incoming` with a member at one of `positions`.
fn matched_classes(incoming: &Props, positions: &[Value]) -> Vec<i64> {
    incoming
        .value_classes
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            c.members
                .iter()
                .any(|m| positions.contains(&Value::Int(m.field_position)))
        })
        .map(|(i, _)| i as i64)
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:5727`
pub fn _compiled_join_inputs<'a>(
    root: &'a CompiledQueryBlockIR,
    plain: &Records,
    operator: &'a CompiledIROperator,
    built: &CompiledBuiltOperators,
) -> R<CompiledJoinInputs<'a>> {
    let records = &root.completed.root.records;
    let record = &operator.record;
    let uses = items(record.get("inputs")?)?
        .iter()
        .map(|a| at(records, a))
        .collect::<R<Vec<_>>>()?;
    use pietto_project_core::_project::project_current_joins::compiled_join_input_properties;
    for u in &uses {
        built_at(built, u.get("producer")?)?;
    }
    let producer = |address: &Address| {
        built
            .get(address)
            .map(|operator| operator.properties.relational.clone())
            .ok_or(KEY_ERROR)
    };
    let parents = uses
        .iter()
        .map(|u| compiled_join_input_properties(plain, &u.address, &producer))
        .collect::<R<Vec<_>>>()?;
    let [left, right] =
        <[Props; 2]>::try_from(parents).map_err(|_| SchemaError::Python("ValueError"))?;
    let matched = |name: &str, incoming: &Props| -> R<_> {
        let mut positions = Vec::new();
        for a in items(record.get("equalities")?)? {
            let read = at(records, at(records, a)?.get(name)?)?;
            positions.push(at(records, read.get("port")?)?.get("ordinal")?.clone());
        }
        Ok(matched_classes(incoming, &positions))
    };
    let left_matched = matched("left", &left)?;
    let right_matched = matched("right", &right)?;
    let left_keys = _actual_key_signatures(&left).map_err(py)?;
    // The right input's keys bound the right side, as `key_matches` reaches
    // them (PL.61 (1)).
    let right_keys = _actual_key_signatures(&right).map_err(py)?;
    let mut forward =
        !right_matched.is_empty() && right_keys.iter().any(|k| subset(&k.0, &right_matched));
    let mut reverse =
        !left_matched.is_empty() && left_keys.iter().any(|k| subset(&k.0, &left_matched));
    use pietto_project_base::_project::project_compiled_schema::is_join_law;
    if is_join_law(record.get("law")?) {
        use pietto_project_base::_project::project_compiled_schema::predicate_equalities;
        reverse = !left_matched.is_empty()
            && left_keys.iter().any(|k| same_set(&k.0, &left_matched))
            && reverse;
        // Modern key bounds come only from the ON's positive equalities, written
        // by hand or in a mandatory predicate call's body. Keep these separate
        // from the retained legacy equalities.
        let mut predicate_positions: [Vec<Value>; 2] = [Vec::new(), Vec::new()];
        for equality in predicate_equalities(plain, record)? {
            let operands = items(equality.get("operands")?)?;
            let [first, second] = operands else {
                return Err(SchemaError::Python("ValueError"));
            };
            for (lhs, rhs) in [(first, second), (second, first)] {
                let (Some(l), Some(r)) = (lhs.address(), rhs.address()) else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                if l.kind == "read"
                    && r.kind == "read"
                    && *at(records, lhs)?.get("use")? == Value::Address(uses[0].address.clone())
                    && *at(records, rhs)?.get("use")? == Value::Address(uses[1].address.clone())
                {
                    for (side, read) in [lhs, rhs].into_iter().enumerate() {
                        let ordinal = at(records, at(records, read)?.get("port")?)?
                            .get("ordinal")?
                            .clone();
                        if !predicate_positions[side].contains(&ordinal) {
                            predicate_positions[side].push(ordinal);
                        }
                    }
                }
            }
        }
        let predicate_left = matched_classes(&left, &predicate_positions[0]);
        let predicate_right = matched_classes(&right, &predicate_positions[1]);
        forward |= !predicate_right.is_empty()
            && right_keys.iter().any(|k| subset(&k.0, &predicate_right));
        reverse |=
            !predicate_left.is_empty() && left_keys.iter().any(|k| subset(&k.0, &predicate_left));
        forward |= right.grain.state == ProjectGrainBasisState::Global;
        reverse |= left.grain.state == ProjectGrainBasisState::Global;
    }
    Ok(CompiledJoinInputs {
        uses,
        left,
        right,
        matched: (left_matched, right_matched),
        forward,
        reverse,
    })
}

/// py: `_project/project_query_block_ir_verification.py:5792`
pub fn compiled_join_property_signatures(
    root: &CompiledQueryBlockIR,
    plain: &Records,
    operator: &CompiledIROperator,
    built: &CompiledBuiltOperators,
) -> R<(Vec<_KeySignature>, Vec<_FDSignature>)> {
    let CompiledJoinInputs {
        left,
        right,
        forward,
        reverse,
        ..
    } = _compiled_join_inputs(root, plain, operator, built)?;
    let actual = &operator.properties.relational;
    let kind = operator.record.get("kind")?;
    let is = |names: &[&str]| names.iter().any(|name| is_str(kind, name));
    let left_only = is(&["semi", "anti"]);
    let offset = left.value_classes.len() as i64;
    let mut classes = _class_signatures(&left);
    if !left_only {
        let shift = left.fields.len() as i64;
        classes.extend(
            _class_signatures(&right)
                .into_iter()
                .map(|c| c.into_iter().map(|i| i + shift).collect::<Vec<_>>()),
        );
    }
    need(
        _class_signatures(actual) == classes,
        "PROPERTY_JOIN_CLASSES",
    )?;
    let (left_null, right_null) = (is(&["right", "full"]), is(&["left", "full"]));
    let mapped_keys =
        |parent: &Props, shift: i64, weaken: bool| -> R<Vec<(Vec<i64>, Strength, bool)>> {
            let mut result = Vec::new();
            let signatures = _actual_key_signatures(parent).map_err(py)?;
            if signatures.len() != parent.keys.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            for (key, (positions, strength)) in parent.keys.iter().zip(signatures) {
                // Independently: a NULL-extended side's key over no column holds
                // for its matched rows only and does not transfer.
                if weaken && positions.is_empty() {
                    continue;
                }
                // In output order, as a JOIN images an input's key.
                let mut image: Vec<i64> = positions.iter().map(|i| i + shift).collect();
                image.sort_unstable();
                let strength = if weaken {
                    Strength::Lax
                } else if non_null(actual, &image)? {
                    Strength::Strict
                } else {
                    strength
                };
                result.push((image, strength, key.alternative));
            }
            Ok(result)
        };
    let left_keys = mapped_keys(&left, 0, left_null)?;
    let right_keys = if left_only {
        Vec::new()
    } else {
        mapped_keys(&right, offset, right_null)?
    };
    let mut candidates: Vec<_KeySignature> = if left_only || forward {
        left_keys.iter().map(|k| (k.0.clone(), k.1)).collect()
    } else {
        Vec::new()
    };
    if !left_only && reverse {
        candidates.extend(right_keys.iter().map(|k| (k.0.clone(), k.1)));
    }
    if !left_only {
        // Which keys are alternatives, a choice among true keys that no proof
        // rests on, the inputs' keys say; past the budgets only the others pair,
        // and then only the first of them, a strict one before any other.
        use pietto_project_core::_project::project_ir_relational_properties as limits;
        let mut sides = [&left_keys, &right_keys].map(|keys| keys.iter().collect::<Vec<_>>());
        if sides[0].len() * sides[1].len() > limits::JOIN_ALTERNATIVE_PAIRS {
            sides.iter_mut().for_each(|keys| keys.retain(|key| !key.2));
        }
        if sides[0].len() * sides[1].len() > limits::JOIN_KEY_PAIRS {
            for keys in &mut sides {
                let strict = keys.iter().position(|key| key.1 == Strength::Strict);
                *keys = vec![keys[strict.unwrap_or(0)]];
            }
        }
        for lhs in &sides[0] {
            for rhs in &sides[1] {
                let determinants: Vec<i64> = (0..classes.len() as i64)
                    .filter(|i| lhs.0.contains(i) || rhs.0.contains(i))
                    .collect();
                let strict = (lhs.1 == Strength::Strict && rhs.1 == Strength::Strict)
                    || non_null(actual, &determinants)?;
                candidates.push((
                    determinants,
                    if strict {
                        Strength::Strict
                    } else {
                        Strength::Lax
                    },
                ));
            }
        }
    }
    let keys = _frontier_key_signatures(&candidates);
    let mut fds: Vec<_FDSignature> = Vec::new();
    if actual.fd_index_deferred() {
        return Ok((keys, fds));
    }
    // A side's keys end where the JOIN may repeat its rows or NULL-extends them.
    let left_ends = left_null || !(left_only || forward);
    let mut sides = vec![(&left, 0, left_null, left_ends)];
    if !left_only {
        sides.push((&right, offset, right_null, right_null || !reverse));
    }
    for (parent, shift, weaken, ends) in sides {
        let mut stated = _actual_fd_signatures(parent).map_err(py)?;
        if ends {
            let keys = _actual_key_signatures(parent).map_err(py)?;
            let width = parent.value_classes.len();
            stated = _with_ended_key_fd_signatures(stated, &keys, width, true);
        }
        for (determinants, dependent, strength) in stated {
            if weaken && determinants.is_empty() {
                continue;
            }
            let strength =
                if weaken && (is(&["right", "full"]) || !non_null(parent, &determinants)?) {
                    Strength::Lax
                } else {
                    strength
                };
            // In output order, as a JOIN images an input's FD.
            let sorted = |items: &[i64]| {
                let mut items: Vec<i64> = items.iter().map(|i| i + shift).collect();
                items.sort_unstable();
                items
            };
            fds.push((sorted(&determinants), sorted(&dependent), strength));
        }
    }
    let fds = _with_key_fd_signatures(fds, &keys, classes.len());
    Ok((keys, fds))
}

/// py: `_project/project_query_block_ir_verification.py:5891`
pub fn verify_compiled_join_grain(
    root: &CompiledQueryBlockIR,
    plain: &Records,
    operator: &CompiledIROperator,
    built: &CompiledBuiltOperators,
) -> R<()> {
    let refs = &root.references;
    let record = &operator.record;
    let CompiledJoinInputs {
        uses,
        left,
        right,
        forward,
        reverse,
        ..
    } = _compiled_join_inputs(root, plain, operator, built)?;
    let actual = &operator.properties.relational.grain;
    let kind = record.get("kind")?;
    let is = |names: &[&str]| names.iter().any(|name| is_str(kind, name));
    let left_only = is(&["semi", "anti"]);
    let named_left = uses[0]
        .get("producer")?
        .address()
        .ok_or(SchemaError::Python("AttributeError"))?
        .kind
        != "join";
    let left_nulling: Vec<Arc<CompiledIRReference>> = if is(&["right", "full"]) {
        vec![operator.r#ref.clone()]
    } else {
        Vec::new()
    };
    let right_nulling: Vec<Arc<CompiledIRReference>> = if is(&["left", "full"]) {
        vec![operator.r#ref.clone()]
    } else {
        Vec::new()
    };
    let expected_count = left.grain.factors.len()
        + if left_only {
            0
        } else {
            right.grain.factors.len()
        };
    need(
        actual.factors.len() == expected_count,
        "PROPERTY_JOIN_FACTORS",
    )?;
    // `images[side][old] = new`, keyed by identity equality.
    let mut images: [Vec<(ProjectGrainFactorIdentity, ProjectGrainFactorIdentity)>; 2] =
        [Vec::new(), Vec::new()];
    let mut position = 0;
    for (side, parent) in [&left, &right].into_iter().enumerate() {
        if side == 1 && left_only {
            continue;
        }
        for old_factor in &parent.grain.factors {
            let old_identity = &old_factor.identity;
            let new_identity = &actual.factors[position].identity;
            position += 1;
            let ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(new) = new_identity else {
                return need(false, "PROPERTY_JOIN_FACTOR_TYPE");
            };
            let old = compiled_identity(old_identity)?;
            let old_join = old.base.is_some();
            let reuse = side == 0 && old_join && !named_left && left_nulling.is_empty();
            if reuse {
                need(Arc::ptr_eq(new, old), "PROPERTY_JOIN_FACTOR_REUSE")?;
            } else {
                let keep_intro = side == 0 && old_join && !left_nulling.is_empty() && !named_left;
                let introduction = if keep_intro {
                    old.introduction_use.clone()
                } else {
                    Some(refs.get(&uses[side].address).ok_or(KEY_ERROR)?.clone())
                };
                let nulling: Vec<Arc<CompiledIRReference>> = if side == 0 {
                    if keep_intro {
                        old.nulling_joins
                            .iter()
                            .chain(&left_nulling)
                            .cloned()
                            .collect()
                    } else {
                        left_nulling.clone()
                    }
                } else {
                    right_nulling.clone()
                };
                let source = old_join.then(|| old.clone());
                let base = if old_join {
                    old.base.clone()
                } else {
                    Some(old.clone())
                };
                need(
                    same_option(&new.base, &base)
                        && same_option(&new.introduction_use, &introduction)
                        && same_refs(&new.nulling_joins, &nulling)
                        && same_option(&new.source_factor, &source),
                    "PROPERTY_JOIN_FACTOR_IMAGE",
                )?;
            }
            match images[side].iter_mut().find(|(key, _)| key == old_identity) {
                Some(entry) => entry.1 = new_identity.clone(),
                None => images[side].push((old_identity.clone(), new_identity.clone())),
            }
        }
    }
    let image =
        |side: usize, factor: &ProjectGrainFactorIdentity| -> R<ProjectGrainFactorIdentity> {
            images[side]
                .iter()
                .find(|(key, _)| key == factor)
                .map(|(_, value)| value.clone())
                .ok_or(KEY_ERROR)
        };
    let images_of = |side: usize,
                     factors: &[ProjectGrainFactorIdentity]|
     -> R<Vec<ProjectGrainFactorIdentity>> {
        factors.iter().map(|f| image(side, f)).collect()
    };
    let left_active = images_of(0, &left.grain.active)?;
    let right_active = if left_only {
        Vec::new()
    } else {
        images_of(1, &right.grain.active)?
    };
    need(
        actual
            .active
            .iter()
            .eq(left_active.iter().chain(&right_active)),
        "PROPERTY_JOIN_ACTIVE",
    )?;
    let mut edges = Vec::new();
    for (side, parent) in [&left, &right].into_iter().enumerate() {
        if side == 1 && left_only {
            continue;
        }
        for d in &parent.grain.dependencies {
            edges.push((
                images_of(side, &d.determinants)?,
                images_of(side, &d.dependents)?,
            ));
        }
    }
    let source_active = &left_active;
    // No left-to-right edge when the JOIN NULL-extends its left side.
    if !left_only
        && forward
        && left_nulling.is_empty()
        && !source_active.is_empty()
        && !right_active.is_empty()
    {
        edges.push((source_active.clone(), right_active.clone()));
    }
    if !left_only
        && reverse
        && right_nulling.is_empty()
        && !right_active.is_empty()
        && !source_active.is_empty()
    {
        edges.push((right_active.clone(), source_active.clone()));
    }
    if !reverse && right_nulling.is_empty() && !right_active.is_empty() {
        use pietto_project_core::_project::project_current_joins::compiled_local_reverse_sources;
        let producer = |address: &Address| {
            built
                .get(address)
                .map(|operator| operator.properties.relational.clone())
                .ok_or(KEY_ERROR)
        };
        for (source, _) in compiled_local_reverse_sources(plain, record, &left, &producer, refs)? {
            if !source.is_empty() {
                edges.push((right_active.clone(), images_of(0, &source)?));
            }
        }
    }
    need(
        actual
            .dependencies
            .iter()
            .map(|d| (d.determinants.clone(), d.dependents.clone()))
            .eq(edges),
        "PROPERTY_JOIN_DEPENDENCIES",
    )?;
    use ProjectGrainBasisState as G;
    let expected_state = if left_only {
        left.grain.state
    } else if left.grain.state == G::Unknown || right.grain.state == G::Unknown {
        G::Unknown
    } else if !actual.active.is_empty() {
        G::Factorized
    } else if is(&["full"]) {
        G::Unknown
    } else {
        G::Global
    };
    need(actual.state == expected_state, "PROPERTY_JOIN_GRAIN")
}
