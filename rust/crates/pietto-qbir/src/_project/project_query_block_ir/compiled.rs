//! Build operators and relational properties from compiled records.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _Properties, _ValueClass, _imaged_relational_properties, _with_origin_set, Arc,
    ProjectRowFieldNullability, PyError, resolved_grouped_relational_properties,
};

pub use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

/// py: `_project/project_query_block_ir.py:5208`
#[derive(Debug)]
pub struct CompiledIRField {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub owner: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub field_position: i64,
    pub evidence: std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>,
    pub fact: std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledScalarFact,
    >,
}
pyvalue::identity_eq!(CompiledIRField);
impl CompiledIRField {
    /// py: line 5216
    pub fn effective_nullability(
        &self,
    ) -> pietto_project_core::_project::model::ProjectRowFieldNullability {
        self.evidence.nullability
    }
}

/// py: `_project/project_query_block_ir.py:5221`
#[derive(Debug)]
pub struct CompiledIRRowOutput {
    pub node: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub fields: Vec<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRField>>,
}
pyvalue::identity_eq!(CompiledIRRowOutput);
impl CompiledIRRowOutput {
    /// py: line 5227 (the output is its own occurrence)
    pub fn occurrence(&self) -> &Self {
        self
    }
    /// py: line 5231 (the output is its own row shape)
    pub fn row_shape(&self) -> &Self {
        self
    }
}
impl pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtension for CompiledIRRowOutput {}
/// The trait's `occurrence` and `relation` keep their panicking defaults: a compiled output is
/// its own occurrence and has no relation anchor, which the trait's types cannot carry.
impl pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtensionMethods for CompiledIRRowOutput {
    fn row_fields(
        &self,
    ) -> Vec<(
        Arc<pietto_project_core::_project::model::ProjectRowField>,
        pietto_project_core::_project::model::ProjectRowFieldNullability,
    )> {
        self.fields
            .iter()
            .map(|field| (field.evidence.clone(), field.effective_nullability()))
            .collect()
    }
    fn compiled_node_kind(&self) -> Option<String> {
        Some(self.node.kind.clone())
    }
}

/// py: `_project/project_query_block_ir.py:5236`
#[derive(Debug)]
pub struct CompiledIRProperty {
    pub owner: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub kind: String,
    /// The property tuple (`("bag",)`, a result's `ordering`, `(limit,)`) as a record value.
    pub value: pietto_project_base::_project::project_compiled_schema::Value,
}
pyvalue::identity_eq!(CompiledIRProperty);

/// py: `_project/project_query_block_ir.py:5243`
pub struct CompiledIRProperties {
    pub multiplicity: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperty>,
    pub ordering: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperty>,
    pub relational: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    pub cardinality: Option<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperty>>,
}
pyvalue::identity_eq!(CompiledIRProperties);

/// py: `_project/project_query_block_ir.py:5251`
pub struct CompiledIROperator {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub owner: std::sync::Arc<
        pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence,
    >,
    pub kind: String,
    pub inputs: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub fields: Vec<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRField>>,
    pub record: std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Record>,
    pub properties: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperties>,
    pub output: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRRowOutput>,
}
pyvalue::identity_eq!(CompiledIROperator);
impl CompiledIROperator {
    /// py: line 5263
    pub fn active_output(&self) -> &Arc<CompiledIRRowOutput> {
        &self.output
    }
    /// py: line 5267
    pub fn active_properties(&self) -> &Arc<CompiledIRProperties> {
        &self.properties
    }
}

/// py: `_project/project_query_block_ir.py:5272`
pub struct CompiledQueryBlockIR {
    pub completed: std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    >,
    pub scope: crate::py::Object,
    pub references: indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub operators: Vec<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIROperator>>,
    pub selected: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIROperator>,
    pub grain_origin: Arc<pietto_project_core::_project::project_grain::CompiledGrainOrigin>,
}
pyvalue::identity_eq!(CompiledQueryBlockIR);

/// py: `_project/project_query_block_ir.py:5281`
///
/// Unnest is a semantic input immediately before its consuming JOIN. The error is a
/// `CompiledError` category, or `TypeError`/`IndexError` for a layout that is no tuple of three.
pub fn compiled_operator_records(
    records: &indexmap::IndexMap<
        Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        Arc<pietto_project_base::_project::project_compiled_schema::Record>,
    >,
) -> Result<
    Vec<Arc<pietto_project_base::_project::project_compiled_schema::Record>>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::{
        CompiledError, SchemaError, Value,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::RELATIONS;
    let unnests: Vec<_> = records
        .values()
        .filter(|record| record.address.kind == "unnest")
        .collect();
    // `by_join`: an insertion-ordered dict keyed by `layout[2]`.
    let mut by_join: Vec<(Value, Arc<_>)> = Vec::new();
    for record in &unnests {
        let key = match record.get("layout")? {
            Value::Tuple(items) => items.get(2).ok_or(SchemaError::Python("IndexError"))?,
            _ => return Err(SchemaError::Python("TypeError")),
        };
        match by_join.iter_mut().find(|(item, _)| item == key) {
            Some(entry) => entry.1 = (*record).clone(),
            None => by_join.push((key.clone(), (*record).clone())),
        }
    }
    if by_join.len() != unnests.len() {
        return Err(SchemaError::Compiled(CompiledError::new(
            "COMPILED_IR_UNNEST",
        )));
    }
    let mut result = Vec::new();
    for record in records.values() {
        if RELATIONS.contains(&record.address.kind.as_str()) {
            let address = Value::Address(record.address.clone());
            if let Some(position) = by_join.iter().position(|(key, _)| *key == address) {
                result.push(by_join.remove(position).1);
            }
            result.push(record.clone());
        }
    }
    if !by_join.is_empty() {
        return Err(SchemaError::Compiled(CompiledError::new(
            "COMPILED_IR_UNNEST",
        )));
    }
    Ok(result)
}

type _CompiledRecordMap = pietto_project_base::_project::project_compiled_schema::Records;
type _CompiledReferences = indexmap::IndexMap<
    Arc<pietto_project_base::_project::project_compiled_schema::Address>,
    Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
>;
/// `by_address` / `built`: each built operator by its record address.
pub type CompiledBuiltOperators = std::collections::HashMap<
    pietto_project_base::_project::project_compiled_schema::Address,
    Arc<CompiledIROperator>,
>;

const _KEY_ERROR: pietto_project_base::_project::project_compiled_schema::SchemaError =
    pietto_project_base::_project::project_compiled_schema::SchemaError::Python("KeyError");

/// `mapping[value]` for a map keyed by address: a `KeyError` unless `value` is a present address.
fn _compiled_at<
    'a,
    K: std::borrow::Borrow<pietto_project_base::_project::project_compiled_schema::Address>
        + std::hash::Hash
        + Eq,
    V,
>(
    mapping: &'a indexmap::IndexMap<K, V>,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<&'a V, pietto_project_base::_project::project_compiled_schema::SchemaError> {
    value
        .address()
        .and_then(|address| mapping.get(address))
        .ok_or(_KEY_ERROR)
}

/// `built[value]`.
fn _built_at<'a>(
    built: &'a CompiledBuiltOperators,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<
    &'a Arc<CompiledIROperator>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    value
        .address()
        .and_then(|address| built.get(address))
        .ok_or(_KEY_ERROR)
}

/// A record tuple's items (Python iterates it); `TypeError` for any other value.
fn _compiled_items(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<
    &[pietto_project_base::_project::project_compiled_schema::Value],
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    match value {
        pietto_project_base::_project::project_compiled_schema::Value::Tuple(items) => Ok(items),
        _ => Err(
            pietto_project_base::_project::project_compiled_schema::SchemaError::Python(
                "TypeError",
            ),
        ),
    }
}

fn _schema_error(
    error: PyError,
) -> pietto_project_base::_project::project_compiled_schema::SchemaError {
    pietto_project_base::_project::project_compiled_schema::SchemaError::Python(error.kind.name())
}

/// py: `_project/project_query_block_ir.py:5301`
///
/// Construct the explicit resolved-input branch, with fresh scoped references. The error is a
/// `CompiledError` category or the Python exception class (`KeyError`, `ValueError`, ...).
/// Python's exact-type `COMPILED_IR_ROOT` refusal has no Rust image (`completed` is typed).
pub fn build_compiled_query_block_ir(
    completed: &Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    >,
) -> Result<
    Arc<CompiledQueryBlockIR>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::{
        Address, CompiledError, SchemaError, Value,
    };
    use pietto_project_core::_project::model::{
        ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowResultRole,
    };
    use pietto_project_core::_project::project_grain::CompiledGrainOrigin;
    use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference as Ref;
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind};
    completed.root.verify()?;
    let records = &completed.root.records;
    let new_ref = |kind: &str, position: i64| {
        Arc::new(Ref {
            scope: Default::default(),
            kind: kind.to_owned(),
            position,
        })
    };
    let references: _CompiledReferences = records
        .keys()
        .map(|a| (a.clone(), new_ref(&a.kind, a.position)))
        .collect();
    let declarations: std::collections::HashMap<&Address, _> = completed
        .declarations
        .iter()
        .map(|d| (&*d.address, d))
        .collect();
    let facts: std::collections::HashMap<&Address, _> =
        completed.facts.iter().map(|f| (&*f.address, f)).collect();
    // The literals of the whole query: read once, not by each WHERE and GROUP BY.
    let literals = pietto_project_core::_project::project_completed_semantics::compiled_literals(
        &completed.facts,
    );
    let grain_origin = CompiledGrainOrigin {
        root: completed.root.clone(),
        scope: Default::default(),
        references: references.clone(),
    };
    grain_origin.__post_init__();
    let grain_origin = Arc::new(grain_origin);
    let mut operators: Vec<Arc<CompiledIROperator>> = Vec::new();
    let mut by_address = CompiledBuiltOperators::new();
    for record in compiled_operator_records(records)? {
        let address = &record.address;
        let here = Value::Address(address.clone());
        let owner_address = if address.kind == "source" {
            record.get("declaration")?
        } else {
            record.get("owner")?
        };
        let input_addresses: Vec<Value> = if address.kind == "unnest" {
            vec![
                _compiled_at(records, record.get("source")?)?
                    .get("owner")?
                    .clone(),
            ]
        } else {
            records
                .with("use", "consumer", &here)?
                .into_iter()
                .map(|r| r.get("producer").cloned())
                .collect::<Result<_, _>>()?
        };
        let inputs = input_addresses
            .iter()
            .map(|item| _compiled_at(&references, item).cloned())
            .collect::<Result<Vec<_>, _>>()?;
        let ports = records.with("port", "owner", &here)?;
        for (position, port) in ports.iter().enumerate() {
            if *port.get("ordinal")? != Value::Int(position as i64) {
                return Err(CompiledError::new("COMPILED_IR_PORT_ORDER").into());
            }
        }
        let mut fields = Vec::new();
        for (position, port) in ports.iter().enumerate() {
            let fact = *facts.get(&port.address).ok_or(_KEY_ERROR)?;
            let typed = &fact.value_type;
            // shortcut: a non-text label (Python keeps any object) fails as TypeError; the
            // verified description only carries text labels.
            let Value::Str(label) = port.get("label")? else {
                return Err(SchemaError::Python("TypeError"));
            };
            let resolved_type = match &fact.nested {
                // A Collect's port carries its S04 descriptor (I-S04-C1).
                Some(nested) => nested.clone(),
                None => Arc::new(ProjectResolvedType {
                    name: typed.resolved_type.name.clone(),
                    kind: match typed.resolved_type.kind {
                        TypeKind::Enum => ProjectResolvedTypeKind::Enum,
                        _ => ProjectResolvedTypeKind::Builtin,
                    },
                    symbol: None,
                    nested: None,
                    digits: typed.column_digits(),
                }),
            };
            fields.push(Arc::new(CompiledIRField {
                r#ref: references[&port.address].clone(),
                owner: references[address].clone(),
                field_position: position as i64,
                evidence: Arc::new(ProjectRowField {
                    name: label.clone(),
                    resolved_type,
                    nullability: match typed.nullability {
                        EffectiveNullability::NonNull => ProjectRowFieldNullability::NonNull,
                        EffectiveNullability::Nullable => ProjectRowFieldNullability::Nullable,
                        EffectiveNullability::Unknown => ProjectRowFieldNullability::Unknown,
                    },
                    field_def: None,
                    provenance: None,
                    result_role: ProjectRowResultRole::OrdinaryRowValue,
                }),
                fact: fact.clone(),
            }));
        }
        let output = Arc::new(CompiledIRRowOutput {
            node: references[address].clone(),
            r#ref: new_ref("relation_output", operators.len() as i64),
            fields: fields.clone(),
        });
        let relational = compiled_relational_properties(
            completed,
            records,
            &literals,
            &record,
            &output,
            &by_address,
            &grain_origin,
            &references,
        )?;
        let r#ref = references[address].clone();
        let owner = (*owner_address
            .address()
            .and_then(|a| declarations.get(a))
            .ok_or(_KEY_ERROR)?)
        .clone();
        let property = |kind: &str, value: Value| {
            Arc::new(CompiledIRProperty {
                owner: r#ref.clone(),
                kind: kind.to_owned(),
                value,
            })
        };
        let is_result = address.kind == "result";
        let properties = CompiledIRProperties {
            multiplicity: property(
                "bag_multiplicity",
                Value::Tuple(vec![Value::Str("bag".to_owned())]),
            ),
            ordering: property(
                "ordering",
                if is_result {
                    record.get("ordering")?.clone()
                } else {
                    Value::Tuple(Vec::new())
                },
            ),
            relational,
            cardinality: if is_result {
                match record.get("limit")? {
                    Value::None => None,
                    limit => Some(property("cardinality", Value::Tuple(vec![limit.clone()]))),
                }
            } else {
                None
            },
        };
        let operator = Arc::new(CompiledIROperator {
            r#ref: r#ref.clone(),
            owner,
            kind: address.kind.clone(),
            inputs,
            fields,
            record: record.clone(),
            properties: Arc::new(properties),
            output,
        });
        operators.push(operator.clone());
        by_address.insert(address.clone(), operator);
    }
    let entry = records
        .get(&completed.root.description.query)
        .ok_or(_KEY_ERROR)?;
    let selected = _built_at(&by_address, entry.get("terminal")?)?.clone();
    Ok(Arc::new(CompiledQueryBlockIR {
        completed: completed.clone(),
        scope: Default::default(),
        references,
        operators,
        selected,
        grain_origin,
    }))
}

/// py: `_project/project_query_block_ir.py:5438`
///
/// Feed validated resolved inputs into the existing property kernels. Errors as
/// `build_compiled_query_block_ir`; the core kernels keep their own panics.
pub fn compiled_relational_properties(
    completed: &pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    plain: &pietto_project_base::_project::project_compiled_schema::Records,
    literals: &pietto_project_base::_project::project_compiled_schema::CompiledLiterals<'_>,
    record: &Arc<pietto_project_base::_project::project_compiled_schema::Record>,
    output: &Arc<CompiledIRRowOutput>,
    built: &CompiledBuiltOperators,
    origin: &Arc<pietto_project_core::_project::project_grain::CompiledGrainOrigin>,
    references: &_CompiledReferences,
) -> Result<_Properties, pietto_project_base::_project::project_compiled_schema::SchemaError> {
    use pietto_ast::ast_nodes::SetOperationKind;
    use pietto_project_base::_project::project_compiled_schema::{
        CompiledError, SchemaError, Value, compiled_grouping_sets,
    };
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    use pietto_project_core::_project::project_grain::{
        CompiledGrainChange, CompiledGrainFactorIdentity, ProjectGrainBasisState,
        ProjectGrainDomainFactor, ProjectGrainFactorIdentity, ProjectGrainFactorKind,
        ProjectGrainOriginAuthority,
    };
    use pietto_project_core::_project::project_ir_relational_properties::{
        _field_occurrences, _frontier, _key_fds, _projection_classes_from_sources,
        _singleton_classes, ProjectIRFactProvenance, ProjectIROutputCandidateKey,
        ProjectIROutputRelationalProperties, ProjectIROutputValueFD,
        ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalRowOutput as Rel, ProjectIRSupport,
        distinct_output_grain, transfer_resolved_set_properties,
    };
    use pietto_project_core::_project::project_row_keys::resolved_uniqueness_strength;
    use pietto_project_core::py::ProjectDistinctGrainOriginOrCompiledGrainChange as DistinctOrigin;
    let records = &completed.root.records;
    // A compiled record is no `_ADAPTERS` class, so the portable encoder fails closed on any
    // witness or support holding one; those stay `Witness::Unset`.
    let row_output = Rel::ProjectIRRelationalRowOutputExtension(output.clone());
    let fields = _field_occurrences(&row_output);
    let kind = record.address.kind.as_str();
    let origins: Arc<dyn ProjectGrainOriginAuthority> = origin.clone();
    let base_factor = |factor_kind| {
        let factor = CompiledGrainFactorIdentity {
            origin: origin.clone(),
            r#ref: references[&record.address].clone(),
            kind: factor_kind,
            base: None,
            introduction_use: None,
            nulling_joins: Vec::new(),
            source_factor: None,
        };
        factor.__post_init__();
        Arc::new(factor)
    };
    let provided = |state, factors: Vec<Arc<ProjectGrainDomainFactor>>, active| {
        ProjectIRProvidedIntrinsicGrain::make(
            &row_output,
            state,
            factors,
            active,
            Vec::new(),
            origins.clone(),
            Default::default(),
        )
    };
    let properties = |classes: Vec<_ValueClass>,
                      keys: Vec<Arc<ProjectIROutputCandidateKey>>,
                      fds: Vec<Arc<ProjectIROutputValueFD>>,
                      grain: Arc<ProjectIRProvidedIntrinsicGrain>| {
        ProjectIROutputRelationalProperties::make(
            &row_output,
            fields.clone(),
            classes,
            keys,
            fds,
            grain,
        )
    };
    let here = Value::Address(record.address.clone());
    if kind == "source" {
        let classes = _singleton_classes(&row_output, &fields);
        let mut keys = Vec::new();
        for unique in records.with("source_unique", "source", &here)? {
            let mut selected = Vec::new();
            for class in &classes {
                let position = Value::Int(class.members[0].field_position);
                for a in _compiled_items(unique.get("fields")?)? {
                    if *_compiled_at(records, a)?.get("ordinal")? == position {
                        selected.push(class.clone());
                        break;
                    }
                }
            }
            let strength = resolved_uniqueness_strength(
                &selected
                    .iter()
                    .map(|c| c.members[0].effective_nullability)
                    .collect::<Vec<_>>(),
            )
            .map_err(|_| SchemaError::Python("ValueError"))?;
            let key = ProjectIROutputCandidateKey {
                output: row_output.clone(),
                determinants: selected,
                strength,
                supports: vec![ProjectIRSupport::Opaque(Default::default())],
                alternative: false,
                // A compiled `unique(...)` record with an untraced support.
                provenance: ProjectIRFactProvenance::Unknown,
                relied: Default::default(),
            };
            key.__post_init__();
            keys.push(Arc::new(key));
        }
        let retained = _frontier(&keys);
        let factor = ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base_factor(
            ProjectGrainFactorKind::SourceDomain,
        ));
        let grain = provided(
            ProjectGrainBasisState::Factorized,
            vec![Arc::new(ProjectGrainDomainFactor {
                identity: factor.clone(),
            })],
            vec![factor],
        );
        let fds = _key_fds(&row_output, &classes, &retained, Vec::new());
        return Ok(properties(classes, retained, fds, grain));
    }
    if matches!(kind, "values" | "table_function" | "unnest") {
        // Fixed literal or generated rows carry no row identity: no key, FD or
        // grain claim.
        let classes = _singleton_classes(&row_output, &fields);
        let grain = provided(ProjectGrainBasisState::Unknown, Vec::new(), Vec::new());
        return Ok(properties(classes, Vec::new(), Vec::new(), grain));
    }
    if kind == "join" {
        use pietto_project_core::_project::project_current_joins::compiled_join_properties;
        let producer =
            |address: &pietto_project_base::_project::project_compiled_schema::Address| {
                built
                    .get(address)
                    .map(|operator| operator.properties.relational.clone())
                    .ok_or(_KEY_ERROR)
            };
        return compiled_join_properties(
            plain,
            record,
            &row_output,
            &producer,
            &origins,
            references,
        );
    }
    if kind == "set" {
        let operands = _compiled_items(record.get("operands")?)?;
        let inputs = operands
            .iter()
            .map(|a| {
                let producer = _compiled_at(records, a)?.get("producer")?;
                Ok(_built_at(built, producer)?.properties.relational.clone())
            })
            .collect::<Result<Vec<_>, SchemaError>>()?;
        let factor = if *record.get("quantifier")? == Value::Str("distinct".to_owned())
            || *record.get("kind")? == Value::Str("union".to_owned())
        {
            Some(base_factor(ProjectGrainFactorKind::SetDomain))
        } else {
            None
        };
        let change = CompiledGrainChange {
            origin: origin.clone(),
            witness: record.clone(),
            factor,
        };
        change.__post_init__();
        let set_kind = match record.get("kind")? {
            Value::Str(text) => SetOperationKind::from_value(text),
            _ => None,
        }
        .ok_or(SchemaError::Python("ValueError"))?;
        let subset_factor = change.factor.is_none().then(|| {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base_factor(
                ProjectGrainFactorKind::SetDomain,
            ))
        });
        // The change is the kernel's origin only for its factor: Python replaces the result's
        // `origin_set` with `origin` afterwards, so the kernel takes `origin` directly.
        return Ok(transfer_resolved_set_properties(
            &row_output,
            &inputs,
            origins,
            change
                .factor
                .clone()
                .map(ProjectGrainFactorIdentity::CompiledGrainFactorIdentity),
            set_kind,
            pietto_project_core::py::Witness::Unset,
            vec![pietto_project_core::py::Witness::Unset; operands.len()],
            Some(fields),
            subset_factor,
            *record.get("kind")? != Value::Str("except".to_owned())
                || !pietto_project_base::_project::project_compiled_schema::reads_inline_limit(
                    plain,
                    _compiled_at(records, &operands[0])?.get("producer")?,
                )?,
        ));
    }
    let input = record.get("input")?;
    let incoming = _built_at(built, input)?.properties.relational.clone();
    let mut class_by_port: std::collections::HashMap<
        &pietto_project_base::_project::project_compiled_schema::Address,
        Option<_ValueClass>,
    > = std::collections::HashMap::new();
    for port in records.with("port", "owner", input)? {
        let ordinal = port.get("ordinal")?;
        let matches: Vec<&_ValueClass> = incoming
            .value_classes
            .iter()
            .filter(|c| {
                c.members
                    .iter()
                    .any(|m| Value::Int(m.field_position) == *ordinal)
            })
            .collect();
        let Value::Int(position) = ordinal else {
            return Err(SchemaError::Python("TypeError"));
        };
        let field = usize::try_from(*position)
            .ok()
            .and_then(|position| incoming.fields.get(position))
            .ok_or(SchemaError::Python("IndexError"))?;
        // A nested field is in no value class (D-S04-3): a reader images none.
        let nested = field.evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation;
        if matches.len() != usize::from(!nested) {
            return Err(CompiledError::new("COMPILED_VALUE_CLASS").into());
        }
        class_by_port.insert(&port.address, matches.first().map(|c| (*c).clone()));
    }
    let class_of = |port: &Value| {
        port.address()
            .and_then(|address| class_by_port.get(address))
            .cloned()
            .ok_or(_KEY_ERROR)
    };
    if kind == "aggregate" {
        use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
        let mode = match record.get("mode")? {
            Value::Str(text) => Mode::ALL.iter().copied().find(|m| m.value() == text),
            _ => None,
        }
        .ok_or(SchemaError::Python("ValueError"))?;
        let keys = _compiled_items(record.get("keys")?)?;
        let mut sources: Vec<Option<Value>> = vec![None; keys.len()];
        let mut links = None;
        let several_sets = !compiled_grouping_sets(plain, &record.address)?.is_empty();
        if record.get("risk_law")?.is_none() && !keys.is_empty() && !several_sets {
            let (found, equal, constant) =
                pietto_project_base::_project::project_compiled_schema::compiled_group_key_links(
                    plain, record, literals,
                )?;
            sources = found;
            links = Some((equal, constant));
        }
        let factor = (mode == Mode::Grouped).then(|| {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base_factor(
                ProjectGrainFactorKind::GroupDomain,
            ))
        });
        let mut input_group_classes = Vec::new();
        for a in keys {
            // A nested key's `None` class is no key determinant, so dropping it keeps the
            // kernel's subset test.
            input_group_classes.extend(class_of(_compiled_at(records, a)?.get("port")?)?);
        }
        let key_positions: Vec<Vec<i64>> = (0..keys.len() as i64).map(|i| vec![i]).collect();
        // Only a no-JOIN body's GROUP BY key reads an input key's class.
        let mut key_inputs = Vec::new();
        for port in &sources {
            key_inputs.push(match port {
                None => None,
                Some(port) => class_of(port)?,
            });
        }
        // The class each key compares itself, not through a closed form.
        let key_compared = match links {
            None => None,
            Some(_) => {
                let mut compared = Vec::new();
                for a in keys {
                    compared.push(class_of(_compiled_at(records, a)?.get("port")?)?);
                }
                Some(compared)
            }
        };
        return resolved_grouped_relational_properties(
            &incoming,
            &row_output,
            mode,
            factor,
            &input_group_classes,
            &key_positions,
            &key_inputs,
            ProjectIRSupport::Opaque(Default::default()),
            pietto_project_core::py::Witness::Unset,
            origins,
            links,
            key_compared,
            several_sets,
        )
        .map_err(_schema_error);
    }
    let mut source_classes = Vec::new();
    for address in _compiled_items(record.get("outputs")?)? {
        let source = _compiled_at(records, _compiled_at(records, address)?.get("source")?)?;
        // A captured field reads the outer row, never this unit's own input.
        source_classes.push(
            if source.address.kind == "read"
                && *source.get("role")? != Value::Str("capture".to_owned())
            {
                class_of(source.get("port")?)?
            } else {
                None
            },
        );
    }
    // The kernel panics on a source outside its input's classes, which a forged port owner gives.
    if source_classes.len() != fields.len()
        || (source_classes.iter().flatten()).any(|class| !incoming.value_classes.contains(class))
    {
        return Err(CompiledError::new("COMPILED_VALUE_CLASS").into());
    }
    let (classes, images) =
        _projection_classes_from_sources(&incoming, &row_output, &fields, &source_classes);
    let mut result = _imaged_relational_properties(
        &incoming,
        &row_output,
        fields.clone(),
        classes,
        images.clone(),
        pietto_project_core::py::Witness::Unset,
        origins.clone(),
    );
    let mut fixed: indexmap::IndexMap<_ValueClass, bool> = indexmap::IndexMap::new();
    let ports = if record.address.kind == "row" && *record.get("stage")? == Value::str("where") {
        pietto_project_base::_project::project_compiled_schema::compiled_where_fixed_ports(
            plain, record, literals,
        )?
    } else {
        indexmap::IndexMap::new()
    };
    for (port, value) in ports {
        let image = class_of(&port)?.and_then(|source| images.get(&source).cloned().flatten());
        if let Some(image) = image {
            let mark = fixed.entry(image).or_insert(false);
            *mark = *mark || value;
        }
    }
    result = pietto_project_core::_project::project_ir_relational_properties::with_fixed_classes(
        &result,
        &fixed,
        ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(record)),
    );
    if kind == "row" && *record.get("stage")? == Value::str("projection") {
        let grain = result.grain.finished(|| {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base_factor(
                ProjectGrainFactorKind::RelationDomain,
            ))
        });
        result = _with_origin_set(&result, &grain, origins.clone());
    }
    let distinct = match record.get("distinct") {
        Ok(value) if kind == "result" => _compiled_truthy(value),
        Err(error) if kind == "result" => return Err(error),
        _ => false,
    };
    if distinct {
        let factor = (incoming.grain.state != ProjectGrainBasisState::Global)
            .then(|| base_factor(ProjectGrainFactorKind::DistinctDomain));
        let change = CompiledGrainChange {
            origin: origin.clone(),
            witness: record.clone(),
            factor,
        };
        change.__post_init__();
        let grain = distinct_output_grain(
            &row_output,
            &DistinctOrigin::CompiledGrainChange(Arc::new(change)),
            pietto_project_core::py::Witness::Unset,
        );
        result =
            pietto_project_core::_project::project_ir_relational_properties::with_distinct_row_key(
                &_with_origin_set(&result, &grain, origins),
                ProjectIRSupport::Opaque(pietto_project_core::py::Witness::Unset),
            );
    }
    // A capturing let's units render inline, without a layout position: its
    // `limit` bounds the rows of one outer row only.
    if kind == "result"
        && matches!(record.get("limit")?, Value::Int(limit) if *limit <= 1)
        && !pietto_project_base::_project::project_compiled_schema::unit_position(record)?.is_none()
    {
        result =
            pietto_project_core::_project::project_ir_relational_properties::with_at_most_one_row(
                &result,
                ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(record)),
            );
    }
    Ok(result)
}

/// Python truthiness of a record value.
fn _compiled_truthy(value: &pietto_project_base::_project::project_compiled_schema::Value) -> bool {
    use pietto_project_base::_project::project_compiled_schema::Value;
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
