//! Build and check compiled aggregation dependencies, protections and multiplicity.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _RegionJoin, _compare_grains, _factor_set, _field_values, _grouped_nullable_key, _held,
    _held_key, _holds_key, _key_matches, _localized_input_factors, _merge_bounds, _only_null,
    _ordered_factors, _risks_and_requirements, _same_arcs, Address, Answer, Arc, ArgumentValue,
    BTreeMap, Bounds, Cell, Checked, CompiledError, CompiledGrainFactorIdentity, CompiledGrainUse,
    CompiledIRReference, CompiledIrBlock, CompiledIrOperator, CompiledMultiFactRegion,
    CompiledMultiplicityExposure, GrainPairs, GrainRead, HashMap, HashSet, IndexMap, IndexSet,
    IntConst, IntroductionUse, JoinUseRef, LATEST_ROW, LeafKey, Literal, MAX_RECORDS, OnceCell,
    ProjectCommonGrainCandidateEvidence, ProjectCommonGrainResult, ProjectFactContextualGrain,
    ProjectFactGrainComparison, ProjectGrainBasisState, ProjectGrainDependencyFact,
    ProjectGrainFactorIdentity, ProjectGrainFactorSet, ProjectIROutputCandidateKey,
    ProjectIROutputDeterminationResult, ProjectIROutputDeterminationStatus,
    ProjectIROutputFieldOccurrence, ProjectIROutputRelationalProperties, ProjectIROutputValueClass,
    ProjectIROutputValueClassSet, ProjectIRProvidedIntrinsicGrain,
    ProjectMultiFactMultiplicityRisk, ProjectMultiFactRequirement,
    ProjectMultiFactStructuralAlignment, ProjectRowFieldNullability, ProjectRowUniquenessStrength,
    PyValue, READ_ONCE, Record, Records, RefCell, RegionJoin, RegionOrphans, Relied, Shape, UseKey,
    UseSet, Value, Values, aggregate_closure, always_null, build_compiled_region,
    compiled_forward_at_most_one, compiled_grouped_input, compiled_grouped_key_match,
    compiled_grouping_sets, compiled_latest_one, computed_key_factors, conditional_factors,
    expression_values, is_join_law, join_rows, need, never_true, predicate_equalities,
    resolved_argument_factors, resolved_group_protection, resolved_multiplicity_exposures,
    resolved_orphan_free_dependencies, resolved_pair_shape, semantic_aggregates,
    strict_output_fd_closure, value_error, verify_compiled_grain_comparison,
    verify_compiled_region,
};

/// `ir.completed.root.records`.
fn _records(ir: &dyn CompiledIrBlock) -> &Records {
    &ir.completed().root.records
}

fn compiled_evidence_error(error: pyvalue::PyError) -> CompiledError {
    match error.message.as_str() {
        "COMPILED_AGGREGATE_DEPENDENCY"
        | "COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"
        | "COMPILED_GROUP_KEY_CLASS"
        | "COMPILED_MULTIPLICITY_EXPOSURE" => CompiledError::new(&error.message),
        _ => CompiledError::new("COMPILED_AGGREGATE_EVIDENCE"),
    }
}

fn invalid_dependency() -> pyvalue::PyError {
    value_error("COMPILED_AGGREGATE_DEPENDENCY")
}

/// `record.get(name)`: a schema field the record kind must have.
fn _field<'a>(record: &'a Record, name: &str) -> Checked<&'a Value> {
    record.get(name).map_err(|_| invalid_dependency())
}

/// `record.get(name)` read as an address.
fn _field_address<'a>(record: &'a Record, name: &str) -> Checked<&'a Address> {
    _field(record, name)?
        .address()
        .ok_or_else(invalid_dependency)
}

/// `record.get(name)` read as a tuple of addresses.
fn _field_addresses(record: &Record, name: &str) -> Checked<Vec<Address>> {
    _field(record, name)?
        .tuple()
        .ok_or_else(invalid_dependency)?
        .iter()
        .map(|item| item.address().cloned().ok_or_else(invalid_dependency))
        .collect()
}

/// `record.get(name)` read as an int.
fn _field_int(record: &Record, name: &str) -> Checked<i64> {
    match _field(record, name)? {
        Value::Int(value) => Ok(*value),
        Value::Bool(value) => Ok(i64::from(*value)),
        _ => Err(invalid_dependency()),
    }
}

fn _field_str<'a>(record: &'a Record, name: &str) -> Checked<&'a str> {
    match _field(record, name)? {
        Value::Str(value) => Ok(value),
        _ => Err(invalid_dependency()),
    }
}

/// `records[address]`.
fn _at<'a>(records: &'a Records, address: &Address) -> Checked<&'a Record> {
    records
        .get(address)
        .map(AsRef::as_ref)
        .ok_or_else(invalid_dependency)
}

/// `ir.references[address]`.
fn _compiled_ref(ir: &dyn CompiledIrBlock, address: &Address) -> Checked<Arc<CompiledIRReference>> {
    ir.references()
        .get(address)
        .cloned()
        .ok_or_else(invalid_dependency)
}

/// Whether the producer of use `address` is not one of `joins` (`records[use].get("producer") not in joins`).
fn _not_join_produced(
    records: &Records,
    address: &Address,
    joins: &HashSet<&Address>,
) -> Checked<bool> {
    Ok(_field(_at(records, address)?, "producer")?
        .address()
        .is_none_or(|producer| !joins.contains(producer)))
}

/// py: `_project/project_joined_aggregation.py:4961` (`eq=False`: identity)
pub struct CompiledAggregateFieldDependency {
    pub expression: Arc<CompiledIRReference>,
    pub path: Vec<Arc<CompiledIRReference>>,
    pub input_properties: Arc<ProjectIROutputRelationalProperties>,
    pub introduction_use: Arc<CompiledGrainUse>,
    pub input_field: Arc<ProjectIROutputFieldOccurrence>,
}
pyvalue::identity_eq!(CompiledAggregateFieldDependency);

/// py: `_project/project_joined_aggregation.py:4970` (`eq=False`: identity)
pub struct CompiledAggregateOccurrence {
    pub stage: Arc<dyn CompiledIrOperator>,
    pub r#ref: Arc<CompiledIRReference>,
    pub function: String,
    pub arguments: Vec<Arc<CompiledIRReference>>,
    pub field_dependencies: Vec<Arc<CompiledAggregateFieldDependency>>,
}
pyvalue::identity_eq!(CompiledAggregateOccurrence);

/// py: `_project/project_joined_aggregation.py:4979` (`eq=False`: identity)
pub struct CompiledGroupProtection {
    pub stage: Arc<dyn CompiledIrOperator>,
    pub input_properties: Arc<ProjectIROutputRelationalProperties>,
    pub introduction_use: Arc<CompiledGrainUse>,
    pub group_keys: Vec<Arc<CompiledIRReference>>,
    pub computed_keys: Vec<Arc<CompiledIRReference>>,
    pub seed: Arc<ProjectIROutputValueClassSet>,
    pub strict_keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    pub determinations: Vec<Arc<ProjectIROutputDeterminationResult>>,
    pub protected_factors: Vec<ProjectGrainFactorIdentity>,
}
pyvalue::identity_eq!(CompiledGroupProtection);

/// py: `_project/project_joined_aggregation.py:4992` (`eq=False`: identity)
pub struct CompiledAggregateGrainLinkage {
    pub aggregate: Arc<CompiledAggregateOccurrence>,
    pub multifact_region: Arc<CompiledMultiFactRegion>,
    pub argument_factors: Vec<ProjectGrainFactorIdentity>,
    pub group_protection_factors: Vec<ProjectGrainFactorIdentity>,
    pub computed_key_factors: Vec<ProjectGrainFactorIdentity>,
    pub combined_seed: Arc<ProjectGrainFactorSet>,
    pub closure: Arc<ProjectGrainFactorSet>,
    pub contextual_grain: Arc<ProjectFactContextualGrain>,
    pub final_grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub final_comparison: Arc<ProjectFactGrainComparison>,
    pub multiplicity_exposures: Vec<Arc<CompiledMultiplicityExposure>>,
    pub multiplicity_risks: Vec<ProjectMultiFactMultiplicityRisk>,
    pub requirements: Vec<ProjectMultiFactRequirement>,
}
pyvalue::identity_eq!(CompiledAggregateGrainLinkage);

/// py: `_project/project_joined_aggregation.py:5009` (`eq=False`: identity)
pub struct CompiledAggregatePairLinkage {
    pub left: Arc<CompiledAggregateGrainLinkage>,
    pub right: Arc<CompiledAggregateGrainLinkage>,
    pub grain_comparison: Arc<ProjectFactGrainComparison>,
    pub common_grain: Arc<ProjectCommonGrainResult>,
    pub chasm_candidates: Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
    pub structural: ProjectMultiFactStructuralAlignment,
    pub finer: Option<Arc<CompiledAggregateGrainLinkage>>,
    pub multiplicity_risks: Vec<ProjectMultiFactMultiplicityRisk>,
    pub requirements: Vec<ProjectMultiFactRequirement>,
}
pyvalue::identity_eq!(CompiledAggregatePairLinkage);

/// One item of `CompiledAggregateEvidence.risks`: a protection, a grain linkage or a pair.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum CompiledAggregateRisk {
    CompiledGroupProtection(Arc<CompiledGroupProtection>),
    CompiledAggregateGrainLinkage(Arc<CompiledAggregateGrainLinkage>),
    CompiledAggregatePairLinkage(Arc<CompiledAggregatePairLinkage>),
}

/// py: `_project/project_joined_aggregation.py:5022` (`eq=False`: identity)
pub struct CompiledAggregateEvidence {
    pub stage: Arc<dyn CompiledIrOperator>,
    pub region: Arc<CompiledMultiFactRegion>,
    pub group_protections: Vec<Arc<CompiledGroupProtection>>,
    pub aggregates: Vec<Arc<CompiledAggregateOccurrence>>,
    pub grain_linkages: Vec<Arc<CompiledAggregateGrainLinkage>>,
    pub pair_linkages: Vec<Arc<CompiledAggregatePairLinkage>>,
}
pyvalue::identity_eq!(CompiledAggregateEvidence);
impl CompiledAggregateEvidence {
    /// py: line 5031
    pub fn risks(&self) -> Vec<CompiledAggregateRisk> {
        self.group_protections
            .iter()
            .cloned()
            .map(CompiledAggregateRisk::CompiledGroupProtection)
            .chain(
                self.grain_linkages
                    .iter()
                    .cloned()
                    .map(CompiledAggregateRisk::CompiledAggregateGrainLinkage),
            )
            .chain(
                self.pair_linkages
                    .iter()
                    .cloned()
                    .map(CompiledAggregateRisk::CompiledAggregatePairLinkage),
            )
            .collect()
    }
}

/// One `compiled_field_dependencies` entry: the read, its ancestry, and the introducing
/// input's properties, use and field.
pub type CompiledFieldDependencyParts = (
    Arc<CompiledIRReference>,
    Vec<Arc<CompiledIRReference>>,
    Arc<ProjectIROutputRelationalProperties>,
    Arc<CompiledGrainUse>,
    Arc<ProjectIROutputFieldOccurrence>,
);

/// py: `_project/project_joined_aggregation.py:5035`
///
/// Resolved field-use ancestry, stopping at each original JOIN introduction.
pub fn compiled_field_dependencies(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    arguments: &[Address],
) -> Checked<Vec<CompiledFieldDependencyParts>> {
    let records = _records(ir);
    let joins: HashSet<&Address> = region
        .joins
        .iter()
        .map(|join| &join.record().address)
        .collect();
    let mut retained = Vec::new();
    let mut visits = 0usize;
    for argument in arguments {
        // One ordered ancestry for each read, the first that the walk meets.
        let (mut path, mut seen) = (IndexSet::new(), HashSet::new());
        let mut pending = vec![(argument.clone(), 0)];
        while let Some((address, depth)) = pending.pop() {
            visits += 1;
            path.truncate(depth);
            if visits > MAX_RECORDS || !path.insert(address.clone()) {
                return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"));
            }
            if !seen.insert(address.clone()) {
                continue;
            }
            let record = _at(records, &address)?;
            match address.kind.as_str() {
                // A read of the rows of an `any(...)` is of no JOIN input; what the test
                // captures from the JOIN rows is an operand of its own.
                "read" if _field_str(record, "role")? == "any" => {}
                "read" => {
                    if let Some(use_address) = _field(record, "use")?.address()
                        && let Some(use_) = region.uses.get(use_address)
                        && _not_join_produced(records, use_address, &joins)?
                    {
                        let properties = use_.producer.relational().clone();
                        let port = _at(records, _field_address(record, "port")?)?;
                        let ordinal = usize::try_from(_field_int(port, "ordinal")?)
                            .map_err(|_| invalid_dependency())?;
                        retained.push((
                            _compiled_ref(ir, &address)?,
                            path.iter()
                                .map(|item| _compiled_ref(ir, item))
                                .collect::<Checked<_>>()?,
                            properties.clone(),
                            use_.clone(),
                            properties
                                .fields
                                .get(ordinal)
                                .cloned()
                                .ok_or_else(invalid_dependency)?,
                        ));
                        continue;
                    }
                    pending.push((_field_address(record, "port")?.clone(), depth + 1));
                }
                "port" => pending.push((_field_address(record, "source")?.clone(), depth + 1)),
                "join_value" => pending.push((_field_address(record, "input")?.clone(), depth + 1)),
                "operation" => pending.extend(
                    _field_addresses(record, "operands")?
                        .into_iter()
                        .rev()
                        .map(|operand| (operand, depth + 1)),
                ),
                "literal" | "null_literal" | "parameter_read" => {}
                _ => return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY")),
            }
        }
    }
    Ok(retained)
}

/// The counterpart of [`written_branches`] for the compiled argument of `function`: a read of a
/// stage's value is followed to the expression that gives it.
fn compiled_branches(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    function: &str,
    arguments: &[Address],
) -> Checked<Option<Vec<([Address; 1], Vec<GrainRead>)>>> {
    let ([argument, ..], true) = (arguments, semantic_aggregates::counts_each_row(function)) else {
        return Ok(None);
    };
    let records = _records(ir);
    let joins: HashSet<&Address> = region
        .joins
        .iter()
        .map(|join| &join.record().address)
        .collect();
    let mut conditional = false;
    let mut values = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = vec![argument.clone()];
    while let Some(address) = pending.pop() {
        // A value that is read again adds none.
        if !seen.insert(address.clone()) {
            continue;
        }
        let record = _at(records, &address)?;
        let introduces = |use_: &Address| -> Checked<bool> {
            Ok(region.uses.contains_key(use_) && _not_join_produced(records, use_, &joins)?)
        };
        match address.kind.as_str() {
            "read" => match _field(record, "use")?.address() {
                Some(use_) if introduces(use_)? => values.push(address),
                _ => pending.push(_field_address(record, "port")?.clone()),
            },
            "port" => pending.push(_field_address(record, "source")?.clone()),
            "join_value" => pending.push(_field_address(record, "input")?.clone()),
            "operation" if _field(record, "operator")?.is_pair("conditional", "if_else") => {
                conditional = true;
                let operands = _field_addresses(record, "operands")?;
                let [when_true, _, when_false] = operands.as_slice() else {
                    return Err(invalid_dependency());
                };
                pending.extend([when_false.clone(), when_true.clone()]);
            }
            _ => values.push(address),
        }
    }
    if !conditional {
        return Ok(None);
    }
    let mut found = Vec::new();
    for value in values {
        let value = [value];
        let reads: Vec<GrainRead> = compiled_field_dependencies(ir, region, &value)?
            .into_iter()
            .map(|(_, _, properties, use_, _)| {
                (
                    properties.grain.clone(),
                    IntroductionUse::CompiledGrainUse(use_),
                )
            })
            .collect();
        if !reads.is_empty() {
            found.push((value, reads));
        }
    }
    Ok(Some(found))
}

/// The counterpart of [`argument_values`].
fn compiled_argument_values(
    orphans: &CompiledOrphans<'_>,
    function: &str,
    arguments: &[Address],
) -> Checked<Option<Vec<ArgumentValue>>> {
    let region = orphans.answers.region;
    let Some(values) = compiled_branches(orphans.ir, region, function, arguments)? else {
        return Ok(None);
    };
    let whole = orphans.dependencies(arguments)?;
    values
        .into_iter()
        .map(|(value, reads)| {
            let mut dependencies = orphans.dependencies(&value)?;
            dependencies.extend(whole.iter().cloned());
            Ok(ArgumentValue {
                reads,
                dependencies,
            })
        })
        .collect::<Checked<_>>()
        .map(Some)
}

/// The counterpart of [`reads_every_row`].
fn compiled_reads_every_row(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    function: &str,
    arguments: &[Address],
) -> Checked<bool> {
    Ok(arguments.is_empty()
        || !semantic_aggregates::counts_each_row(function)
        || compiled_branches(ir, region, function, arguments)?
            .is_some_and(|values| values.is_empty()))
}

/// The introducing input and field ordinal one compiled read takes (`origin`).
type _CompiledOrigin = (Address, i64);

/// `_compiled_predicate_source_match`'s result: introducing use, the two source
/// declarations, the field pairs, and no extra ON.
pub type _CompiledSourceMatch = (Address, Address, Address, Vec<(i64, i64)>, bool);

/// py: `_project/project_joined_aggregation.py:5082`
///
/// The source-free counterpart of `_predicate_source_match`.
pub fn _compiled_predicate_source_match(
    records: &Records,
    join: &Record,
    origin: &dyn Fn(&Address) -> Checked<Option<_CompiledOrigin>>,
    earlier: &HashSet<Address>,
) -> Checked<Option<_CompiledSourceMatch>> {
    let predicate = _field(join, "predicate")?;
    if !is_join_law(_field(join, "law")?)
        || _field(join, "equalities")?
            .tuple()
            .is_some_and(|items| !items.is_empty())
        || predicate.is_none()
    {
        return Ok(None);
    }
    let authorized: HashSet<Address> = predicate_equalities(records, join)
        .map_err(|_| invalid_dependency())?
        .into_iter()
        .map(|item| item.address.clone())
        .collect();
    if authorized.is_empty() {
        return Ok(None);
    }
    let right = _field_addresses(join, "inputs")?
        .get(1)
        .cloned()
        .ok_or_else(invalid_dependency)?;
    let mut pending = vec![predicate.address().ok_or_else(invalid_dependency)?.clone()];
    let mut seen: HashSet<Address> = HashSet::new();
    let mut pairs: Vec<(_CompiledOrigin, _CompiledOrigin)> = Vec::new();
    let mut matched: HashSet<Address> = HashSet::new();
    let mut unconditional = true;
    while let Some(address) = pending.pop() {
        // Shared expression addresses have no separate occurrence authority in
        // predicate_equalities; never silently collapse their multiplicity.
        if seen.contains(&address) || seen.len() >= MAX_RECORDS {
            return Ok(None);
        }
        seen.insert(address.clone());
        if address.kind != "operation" {
            unconditional = false;
            continue;
        }
        let record = _at(records, &address)?;
        let operands = _field_addresses(record, "operands")?;
        if _field(record, "operator")?.is_pair("binary", "and") {
            pending.extend(operands.into_iter().rev());
            continue;
        }
        if !authorized.contains(&address) {
            unconditional = false;
            continue;
        }
        let [first, second] = &operands[..] else {
            return Ok(None);
        };
        matched.insert(address.clone());
        let (Some(mut first), Some(mut second)) = (origin(first)?, origin(second)?) else {
            return Ok(None);
        };
        if first.0 == right {
            std::mem::swap(&mut first, &mut second);
        }
        if !earlier.contains(&first.0) || second.0 != right {
            return Ok(None);
        }
        pairs.push((first, second));
    }
    if matched != authorized
        || pairs.is_empty()
        || pairs.iter().any(|(first, _)| first.0 != pairs[0].0.0)
    {
        return Ok(None);
    }
    let source = pairs[0].0.0.clone();
    let mut declarations = Vec::with_capacity(2);
    for (position, use_) in [&source, &right].into_iter().enumerate() {
        let producer = _at(records, _field_address(_at(records, use_)?, "producer")?)?;
        if producer.address.kind != "source" {
            return Ok(None);
        }
        let count = _field(producer, "fields")?
            .tuple()
            .ok_or_else(invalid_dependency)?
            .len();
        if pairs.iter().any(|(first, second)| {
            let ordinal = if position == 0 { first.1 } else { second.1 };
            ordinal < 0 || ordinal as usize >= count
        }) {
            return Ok(None);
        }
        let declaration = _at(records, _field_address(producer, "declaration")?)?;
        if *_field(declaration, "namespace")? != Value::str("relation")
            || *_field(declaration, "kind")? != Value::str("source")
            || !_field(declaration, "let")?.is_none()
        {
            return Ok(None);
        }
        declarations.push(declaration);
    }
    Ok(Some((
        source,
        declarations[0].address.clone(),
        declarations[1].address.clone(),
        pairs
            .iter()
            .map(|(first, second)| (first.1, second.1))
            .collect(),
        unconditional,
    )))
}

/// `RegionJoin.kind` as a static string (the kinds the orphan law tests).
fn _static_kind(kind: &str) -> &'static str {
    match kind {
        "inner" => "inner",
        "left" => "left",
        "right" => "right",
        "full" => "full",
        "semi" => "semi",
        "anti" => "anti",
        "cross" => "cross",
        _ => "other",
    }
}

/// An operator role as `operation_values` reads it (the roles it tests, else `other`).
fn _static_role(role: &str) -> &'static str {
    match role {
        "binary" => "binary",
        "comparison" => "comparison",
        "membership" => "membership",
        "between" => "between",
        "conditional" => "conditional",
        "not" => "not",
        "null_test" => "null_test",
        "scalar_call" => "scalar_call",
        "cast" => "cast",
        "unary" => "unary",
        _ => "other",
    }
}

/// The memoized `answer`/`values` of `compiled_orphan_free_dependencies`.
struct _CompiledAnswers<'a> {
    records: &'a Records,
    /// The values that the statement runs with: a binding replaces those of the records.
    literals: HashMap<&'a Address, &'a PyValue>,
    region: &'a CompiledMultiFactRegion,
    joins: HashSet<&'a Address>,
    memos: RefCell<HashMap<(UseSet, UseSet), HashMap<Address, Answer>>>,
    givers: RefCell<HashMap<Address, Address>>,
    visits: Cell<usize>,
}

impl<'a> _CompiledAnswers<'a> {
    fn new(ir: &'a dyn CompiledIrBlock, region: &'a CompiledMultiFactRegion) -> Self {
        let facts = ir.completed().facts.iter();
        Self {
            records: _records(ir),
            literals: facts
                .filter(|fact| fact.address.kind == "literal")
                .map(|fact| (&*fact.address, &fact.value))
                .collect(),
            region,
            joins: region
                .joins
                .iter()
                .map(|join| &join.record().address)
                .collect(),
            memos: RefCell::new(HashMap::new()),
            givers: RefCell::new(HashMap::new()),
            visits: Cell::new(0),
        }
    }

    /// The identity key of a region use (its position in `region.uses`).
    fn key(&self, address: &Address) -> Checked<UseKey> {
        self.region
            .uses
            .get_index_of(address)
            .ok_or_else(invalid_dependency)
    }

    /// The input of the region that a read introduces, if it reads one.
    fn introduced<'r>(&self, read: &'r Record) -> Checked<Option<&'r Address>> {
        let Some(use_) = _field(read, "use")?.address() else {
            return Ok(None);
        };
        let introduces = self.region.uses.contains_key(use_)
            && _not_join_produced(self.records, use_, &self.joins)?;
        Ok(introduces.then_some(use_))
    }

    /// The record that gives the value of `address`: other reads, ports and JOIN values pass it
    /// on. Kept, because each JOIN asks again for every field that passes through it.
    fn giver(&self, address: &Address) -> Checked<Address> {
        if let Some(giver) = self.givers.borrow().get(address) {
            return Ok(giver.clone());
        }
        // Reject a repeated address before following an invalid producer indefinitely.
        let mut current = address;
        for _ in 0..=self.records.len() {
            let record = _at(self.records, current)?;
            let below = match current.kind.as_str() {
                "read" if self.introduced(record)?.is_none() => "port",
                "port" => "source",
                "join_value" => "input",
                _ => {
                    let mut givers = self.givers.borrow_mut();
                    givers.insert(address.clone(), current.clone());
                    return Ok(current.clone());
                }
            };
            current = _field_address(record, below)?;
        }
        Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"))
    }

    /// `origin(address)`: the introducing input and its field ordinal one read takes.
    fn origin(&self, address: &Address) -> Checked<Option<_CompiledOrigin>> {
        let giver = self.giver(address)?;
        if giver.kind != "read" {
            return Ok(None);
        }
        let read = _at(self.records, &giver)?;
        let use_ = self.introduced(read)?.ok_or_else(invalid_dependency)?;
        let port = _at(self.records, _field_address(read, "port")?)?;
        Ok(Some((use_.clone(), _field_int(port, "ordinal")?)))
    }

    fn describe(&self, node: &Address, nulls: &UseSet, maybe: &UseSet) -> Checked<Shape<Address>> {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("_CompiledAnswers.describe");
        // expression_values calls describe once per address per (nulls, maybe)
        // memo. The visit budget is shared by all such states of this analysis.
        if self.visits.get() >= MAX_RECORDS {
            return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"));
        }
        self.visits.set(self.visits.get() + 1);
        let giver = self.giver(node)?;
        if giver != *node {
            return Ok(Shape::Pass(giver));
        }
        let record = _at(self.records, node)?;
        Ok(match node.kind.as_str() {
            "read" => {
                let (use_, ordinal) = self.origin(node)?.ok_or_else(invalid_dependency)?;
                let key = self.key(&use_)?;
                if nulls.contains(&key) {
                    return Ok(Shape::Leaf(_only_null(), Some((key, ordinal))));
                }
                let input = self.region.uses.get(&use_).ok_or_else(invalid_dependency)?;
                let input_field = usize::try_from(ordinal)
                    .ok()
                    .and_then(|ordinal| input.producer.relational().fields.get(ordinal))
                    .ok_or_else(invalid_dependency)?;
                Shape::Leaf(_field_values(input_field, key, maybe), Some((key, ordinal)))
            }
            "operation" => {
                let Some([Value::Str(role), Value::Str(token)]) =
                    _field(record, "operator")?.tuple()
                else {
                    return Err(invalid_dependency());
                };
                Shape::Operation(
                    _static_role(role),
                    token.clone(),
                    _field_addresses(record, "operands")?,
                )
            }
            "literal" => Shape::Literal(match self.literals.get(node) {
                Some(PyValue::Bool(value)) => Literal::Bool(*value),
                Some(PyValue::Int(value)) => Literal::Int(IntConst::from_pyint(value)),
                Some(_) => Literal::Other,
                None => return Err(invalid_dependency()),
            }),
            "null_literal" => Shape::Literal(Literal::None),
            _ => Shape::Unknown,
        })
    }

    /// `answer(address, nulls, maybe)`.
    fn answer(&self, address: &Address, nulls: &UseSet, maybe: &UseSet) -> Checked<Answer> {
        let state = (nulls.clone(), maybe.clone());
        let mut memo = self.memos.borrow_mut().remove(&state).unwrap_or_default();
        expression_values(
            address,
            &mut |node: &Address| self.describe(node, nulls, maybe),
            &mut memo,
        )?;
        let answer = memo.get(address).cloned().ok_or_else(invalid_dependency)?;
        self.memos.borrow_mut().insert(state, memo);
        Ok(answer)
    }

    /// `values(address, nulls, maybe)`.
    fn values(&self, address: &Address, nulls: &UseSet, maybe: &UseSet) -> Checked<Values> {
        Ok(self.answer(address, nulls, maybe)?.0)
    }
}

/// py: `_project/project_joined_aggregation.py:5157`
///
/// `orphan_free_dependencies` over compiled records: a read is followed through the
/// region's JOIN outputs to the input that introduced it, and WHERE is the predicate of
/// each row stage between the JOINs and `stage`.
pub fn compiled_orphan_free_dependencies(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    stage: &Arc<dyn CompiledIrOperator>,
    arguments: &[Address],
) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
    let answers = _CompiledAnswers::new(ir, region);
    CompiledOrphans::new(ir, stage, &answers).dependencies(arguments)
}

/// [`compiled_orphan_free_dependencies`] for the aggregates of one stage: what the JOINs prove by
/// themselves, and the way from a read to its input, is worked out once for all of them.
struct CompiledOrphans<'a> {
    ir: &'a dyn CompiledIrBlock,
    stage: &'a Arc<dyn CompiledIrOperator>,
    answers: &'a _CompiledAnswers<'a>,
    orphans: RegionOrphans,
    /// The JOINs, or None where none gives an aggregate a dependency back.
    joins: OnceCell<Option<Vec<_RegionJoin<'a>>>>,
    groups: OnceCell<Vec<CompiledProtectionGroup>>,
}

/// The JOINs of a region for the shared rule; None where none of them gives an aggregate a
/// dependency back.
fn compiled_region_joins<'a>(
    answers: &'a _CompiledAnswers<'a>,
) -> Checked<Option<Vec<_RegionJoin<'a>>>> {
    let (records, region) = (answers.records, answers.region);
    let join_by_address: HashMap<&Address, &Arc<dyn CompiledIrOperator>> = region
        .joins
        .iter()
        .map(|join| (&join.record().address, join))
        .collect();
    fn introductions(
        records: &Records,
        joins: &HashMap<&Address, &Arc<dyn CompiledIrOperator>>,
        use_: &Address,
    ) -> Checked<HashSet<Address>> {
        let mut result = HashSet::new();
        let mut pending = vec![use_.clone()];
        let mut visited = HashSet::new();
        while let Some(input) = pending.pop() {
            if !visited.insert(input.clone()) {
                return Err(value_error("COMPILED_AGGREGATE_DEPENDENCY_EXPANSION"));
            }
            let producer = _field(_at(records, &input)?, "producer")?.address();
            let Some(join) = producer.and_then(|producer| joins.get(producer)) else {
                result.insert(input);
                continue;
            };
            let mut inputs = _field_addresses(join.record(), "inputs")?;
            if matches!(_field_str(join.record(), "kind")?, "semi" | "anti") {
                inputs.truncate(1);
            }
            pending.extend(inputs);
        }
        Ok(result)
    }
    // Only an outer JOIN, an INNER or LEFT JOIN onto a grouped input, an asof JOIN, or one
    // whose `on` may close a triangle gives an aggregate a dependency back.
    let mut relevant = false;
    for join in &region.joins {
        let record = join.record();
        relevant = match _field_str(record, "kind")? {
            "left" | "right" | "full" => true,
            "inner" => {
                let right = _field_addresses(record, "inputs")?
                    .get(1)
                    .cloned()
                    .ok_or_else(invalid_dependency)?;
                let mut related = HashSet::new();
                for equality in
                    predicate_equalities(records, record).map_err(|_| invalid_dependency())?
                {
                    for operand in _field_addresses(equality, "operands")? {
                        if let Some((input, _)) = answers.origin(&operand)?
                            && input != right
                        {
                            related.insert(input);
                        }
                    }
                }
                related.len() > 1
                    || matches!(_field(record, "law")?, Value::Str(law) if law == LATEST_ROW)
                    || compiled_grouped_input(records, &right)
                        .map_err(|_| invalid_dependency())?
                        .is_some()
            }
            _ => false,
        };
        if relevant {
            break;
        }
    }
    if !relevant {
        return Ok(None);
    }
    let mut declarations: IndexSet<Address> = IndexSet::new();
    let mut entries: Vec<_RegionJoin<'_>> = Vec::new();
    for join in &region.joins {
        let record = join.record();
        let kind = _field_str(record, "kind")?;
        let inputs = _field_addresses(record, "inputs")?;
        let [left_address, right_address]: [Address; 2] =
            inputs.try_into().map_err(|_| invalid_dependency())?;
        let (left, right) = (
            region
                .uses
                .get(&left_address)
                .ok_or_else(invalid_dependency)?,
            region
                .uses
                .get(&right_address)
                .ok_or_else(invalid_dependency)?,
        );
        let right_properties = right.producer.relational().clone();
        let equality_addresses = _field_addresses(record, "equalities")?;
        let equalities: Vec<Address> = equality_addresses
            .iter()
            .map(|address| Ok(_field_address(_at(records, address)?, "left")?.clone()))
            .collect::<Checked<_>>()?;
        let predicate = _field(record, "predicate")?.address().cloned();
        // The fields each other input's equalities with the right input match.
        let mut equated: IndexMap<Address, HashSet<i64>> = IndexMap::new();
        let reads: Vec<_CompiledOrigin> = equalities
            .iter()
            .filter_map(|address| answers.origin(address).transpose())
            .collect::<Checked<_>>()?;
        if reads.len() == equalities.len()
            && reads
                .iter()
                .map(|(use_, _)| use_)
                .collect::<HashSet<_>>()
                .len()
                == 1
        {
            equated.insert(
                reads[0].0.clone(),
                reads.iter().map(|(_, ordinal)| *ordinal).collect(),
            );
        }
        let mut matched: Vec<[_CompiledOrigin; 2]> = Vec::new();
        // Only an equality that keeps a key's distinctions pins (PL.134).
        for equality in predicate_equalities(records, record).map_err(|_| invalid_dependency())? {
            let sides: Vec<Option<_CompiledOrigin>> = _field_addresses(equality, "operands")?
                .iter()
                .map(|operand| answers.origin(operand))
                .collect::<Checked<_>>()?;
            if sides.len() != 2 {
                return Err(invalid_dependency());
            }
            if let [Some(left), Some(right)] = &sides[..] {
                matched.push([left.clone(), right.clone()]);
            }
            for (own, other) in [(&sides[0], &sides[1]), (&sides[1], &sides[0])] {
                if let (Some(own), Some(other)) = (own, other)
                    && own.0 == right_address
                    && other.0 != right_address
                {
                    equated.entry(other.0.clone()).or_default().insert(other.1);
                }
            }
        }
        let mut pins = BTreeMap::new();
        for (use_, ordinals) in &equated {
            let properties = region
                .uses
                .get(use_)
                .ok_or_else(invalid_dependency)?
                .producer
                .relational();
            let matched: Vec<_> = properties
                .value_classes
                .iter()
                .filter(|group| {
                    group
                        .members
                        .iter()
                        .any(|member| ordinals.contains(&member.field_position))
                })
                .cloned()
                .collect();
            if let Some(relied) = _holds_key(properties, &matched) {
                pins.insert(answers.key(use_)?, relied);
            }
        }
        let mut source_match: Option<_CompiledSourceMatch> = None;
        let correspondence: Vec<(Option<_CompiledOrigin>, Option<_CompiledOrigin>)> =
            equality_addresses
                .iter()
                .map(|address| {
                    let equality = _at(records, address)?;
                    Ok((
                        answers.origin(_field_address(equality, "left")?)?,
                        answers.origin(_field_address(equality, "right")?)?,
                    ))
                })
                .collect::<Checked<_>>()?;
        let pairs: Vec<(&_CompiledOrigin, &_CompiledOrigin)> = correspondence
            .iter()
            .filter_map(|(a, b)| a.as_ref().zip(b.as_ref()))
            .collect();
        matched.extend(pairs.iter().map(|(a, b)| [(*a).clone(), (*b).clone()]));
        if !pairs.is_empty()
            && pairs.len() == correspondence.len()
            && pairs
                .iter()
                .map(|(a, _)| &a.0)
                .collect::<HashSet<_>>()
                .len()
                == 1
            && pairs.iter().all(|(_, b)| b.0 == right_address)
        {
            let source_use = pairs[0].0.0.clone();
            let producers: Vec<&Record> = [&source_use, &right_address]
                .iter()
                .map(|use_| _at(records, _field_address(_at(records, use_)?, "producer")?))
                .collect::<Checked<_>>()?;
            if producers
                .iter()
                .all(|producer| producer.address.kind == "source")
            {
                source_match = Some((
                    source_use,
                    _field_address(producers[0], "declaration")?.clone(),
                    _field_address(producers[1], "declaration")?.clone(),
                    pairs.iter().map(|(a, b)| (a.1, b.1)).collect(),
                    predicate.is_none(),
                ));
            }
        }
        let earlier = introductions(records, &join_by_address, &left_address)?;
        if source_match.is_none() {
            source_match = _compiled_predicate_source_match(
                records,
                record,
                &|address: &Address| answers.origin(address),
                &earlier,
            )?;
        }
        let source_match = source_match
            .map(|(use_, first, second, fields, unconditional)| {
                Ok((
                    answers.key(&use_)?,
                    declarations.insert_full(first).0,
                    declarations.insert_full(second).0,
                    fields,
                    unconditional,
                ))
            })
            .transpose()?;
        let target = answers.key(&right_address)?;
        let matched = matched
            .iter()
            .map(|[a, b]| Ok([(answers.key(&a.0)?, a.1), (answers.key(&b.0)?, b.1)]))
            .collect::<Checked<Vec<_>>>()?;
        let left_inputs: UseSet = earlier
            .iter()
            .map(|use_| answers.key(use_))
            .collect::<Checked<_>>()?;
        let inputs: Vec<_> = left_inputs
            .iter()
            .chain([&target])
            .filter_map(|key| {
                let (_, use_) = region.uses.get_index(*key)?;
                Some((*key, use_.producer.relational()))
            })
            .collect();
        let key_matches = _key_matches(&matched, &inputs);
        let held_properties = right_properties.clone();
        let rejects = move |nulls: &UseSet, maybe: &UseSet| {
            for address in &equalities {
                if always_null(&answers.values(address, nulls, maybe)?) {
                    return Ok(true);
                }
            }
            Ok(match &predicate {
                Some(predicate) => never_true(&answers.values(predicate, nulls, maybe)?),
                None => false,
            })
        };
        // An INNER or LEFT JOIN's own rows say it, but for a grouped right input and an asof JOIN.
        let forward_one = match kind {
            "right" | "full" => compiled_forward_at_most_one(records, record, &right_properties),
            "inner" | "left" => compiled_grouped_key_match(records, record, &right_properties)
                .and_then(|grouped| {
                    Ok(grouped || compiled_latest_one(records, record, &right_properties)?)
                }),
            _ => Ok(false),
        }
        .map_err(|_| invalid_dependency())?;
        entries.push(_RegionJoin {
            left: (
                left.producer.relational().grain.clone(),
                IntroductionUse::CompiledGrainUse(left.clone()),
            ),
            right: (
                right_properties.grain.clone(),
                IntroductionUse::CompiledGrainUse(right.clone()),
            ),
            join: RegionJoin {
                kind: _static_kind(kind),
                forward_one: forward_one.then(Relied::default),
                left_inputs,
                target,
                rejects: Box::new(rejects),
                pins,
                source_match,
                holds_one: Box::new(move |held: &HashSet<LeafKey>| {
                    _held_key(Some(&held_properties), target, held)
                }),
                key_matches,
            },
        });
    }
    Ok(Some(entries))
}

impl<'a> CompiledOrphans<'a> {
    fn new(
        ir: &'a dyn CompiledIrBlock,
        stage: &'a Arc<dyn CompiledIrOperator>,
        answers: &'a _CompiledAnswers<'a>,
    ) -> Self {
        Self {
            ir,
            stage,
            answers,
            orphans: RegionOrphans::default(),
            joins: OnceCell::new(),
            groups: OnceCell::new(),
        }
    }

    fn dependencies(&self, arguments: &[Address]) -> Checked<Vec<Arc<ProjectGrainDependencyFact>>> {
        let Some(argument) = arguments.first() else {
            return Ok(Vec::new());
        };
        // The budget of one aggregate.
        self.answers.visits.set(0);
        let joins = match self.joins.get() {
            Some(joins) => joins,
            None => {
                let joins = compiled_region_joins(self.answers)?;
                self.joins.get_or_init(|| joins)
            }
        };
        let Some(joins) = joins else {
            return Ok(Vec::new());
        };
        let (answers, stage) = (self.answers, self.stage);
        let (records, region) = (answers.records, answers.region);
        let mut predicates: Vec<Address> = Vec::new();
        let owner = _field(stage.record(), "owner")?;
        let mut producer = _field_address(stage.record(), "input")?.clone();
        let mut remaining = records.len();
        while producer.kind == "row" && _field(_at(records, &producer)?, "owner")? == owner {
            remaining = remaining.checked_sub(1).ok_or_else(invalid_dependency)?;
            let row = _at(records, &producer)?;
            if let Some(predicate) = _field(row, "predicate")?.address() {
                predicates.push(predicate.clone());
            }
            producer = _field_address(row, "input")?.clone();
        }
        let mut grouped_holder = |target: UseKey| {
            let groups = match self.groups.get() {
                Some(groups) => groups,
                None => {
                    let groups = _compiled_protection_inputs(self.ir, stage, region)?.0;
                    self.groups.get_or_init(|| groups)
                }
            };
            let (_, target_use) = region
                .uses
                .get_index(target)
                .ok_or_else(invalid_dependency)?;
            for (properties, use_, keys, classes, _) in groups {
                if Arc::ptr_eq(use_, target_use)
                    && !keys.is_empty()
                    && _grouped_nullable_key(
                        properties,
                        classes,
                        &_compiled_non_null_classes(self.ir, region, properties, use_)?,
                    )
                {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        let predicate_answers = |nulls: &UseSet, maybe: &UseSet| -> Checked<Vec<Answer>> {
            predicates
                .iter()
                .map(|predicate| answers.answer(predicate, nulls, maybe))
                .collect()
        };
        let mut unread = |nulls: &UseSet, maybe: &UseSet| {
            Ok(always_null(&answers.values(argument, nulls, maybe)?)
                || _never_all(&predicate_answers(nulls, maybe)?))
        };
        let mut held =
            |nulls: &UseSet, maybe: &UseSet| Ok(_held(&predicate_answers(nulls, maybe)?));
        resolved_orphan_free_dependencies(
            &region.final_properties.grain,
            joins,
            &self.orphans,
            &mut unread,
            &mut grouped_holder,
            &mut held,
        )
    }
}

/// py: `_project/project_joined_aggregation.py:5377`
///
/// Whether conditions with these `expression_values` answers are never all TRUE: one of
/// them is never TRUE, or the field bounds they keep together are empty, as for the
/// conjuncts of one `and`.
pub fn _never_all(answers: &[Answer]) -> bool {
    let mut bounds = Bounds::new();
    for (values, _, kept) in answers {
        if never_true(values) {
            return true;
        }
        _merge_bounds(&mut bounds, kept.as_ref());
    }
    bounds.values().any(join_rows::_empty)
}

/// py: `_project/project_joined_aggregation.py:5391`
pub fn _compiled_non_null_classes(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
    properties: &Arc<ProjectIROutputRelationalProperties>,
    use_: &Arc<CompiledGrainUse>,
) -> Checked<Vec<Arc<ProjectIROutputValueClass>>> {
    let mut fields: Vec<Arc<ProjectIROutputFieldOccurrence>> = Vec::new();
    let last = region.joins.last().ok_or_else(invalid_dependency)?;
    for (reference, nullability) in last.fields() {
        if nullability != ProjectRowFieldNullability::NonNull {
            continue;
        }
        let address = Address::new(&reference.kind, reference.position);
        for (_, _, incoming, introduction, original) in
            compiled_field_dependencies(ir, region, &[address])?
        {
            if Arc::ptr_eq(&incoming, properties) && Arc::ptr_eq(&introduction, use_) {
                fields.push(original);
            }
        }
    }
    Ok(properties
        .value_classes
        .iter()
        .filter(|value_class| {
            value_class
                .members
                .iter()
                .any(|member| fields.contains(member))
        })
        .cloned()
        .collect())
}

/// One JOIN-side root of `_compiled_protection_inputs`: its properties and use, its direct
/// keys with their classes, and the computed keys reading it.
pub type CompiledProtectionGroup = (
    Arc<ProjectIROutputRelationalProperties>,
    Arc<CompiledGrainUse>,
    Vec<Arc<CompiledIRReference>>,
    Vec<Arc<ProjectIROutputValueClass>>,
    Vec<Arc<CompiledIRReference>>,
);

/// py: `_project/project_joined_aggregation.py:5413`
///
/// Per JOIN-side root: direct keys with their classes, then computed keys. A determinant
/// is direct iff it reaches exactly one field without any operation; any other
/// determinant is a computed LET value, recorded on every side it reads and never seeding
/// a class. Also returns those computed reads.
pub fn _compiled_protection_inputs(
    ir: &dyn CompiledIrBlock,
    stage: &Arc<dyn CompiledIrOperator>,
    region: &CompiledMultiFactRegion,
) -> Checked<(
    Vec<CompiledProtectionGroup>,
    Vec<(Arc<ProjectIRProvidedIntrinsicGrain>, IntroductionUse)>,
)> {
    let mut groups: Vec<CompiledProtectionGroup> = Vec::new();
    let mut computed_reads = Vec::new();
    fn root<'a>(
        groups: &'a mut Vec<CompiledProtectionGroup>,
        properties: &Arc<ProjectIROutputRelationalProperties>,
        use_: &Arc<CompiledGrainUse>,
    ) -> &'a mut CompiledProtectionGroup {
        let position = groups
            .iter()
            .position(|group| Arc::ptr_eq(&group.0, properties) && Arc::ptr_eq(&group.1, use_))
            .unwrap_or_else(|| {
                groups.push((
                    properties.clone(),
                    use_.clone(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                ));
                groups.len() - 1
            });
        &mut groups[position]
    }
    // A set without a key has rows of all its values in one group.
    let sets = compiled_grouping_sets(_records(ir), &stage.record().address)
        .map_err(|_| value_error("COMPILED_GROUPING_SET"))?;
    let keys = _field_addresses(stage.record(), "keys")?
        .into_iter()
        .enumerate();
    for (_, key) in keys.filter(|(place, _)| sets.iter().all(|set| set.contains(place))) {
        let reference = _compiled_ref(ir, &key)?;
        let dependencies = compiled_field_dependencies(ir, region, std::slice::from_ref(&key))?;
        if let [(_, path, properties, use_, field)] = &dependencies[..]
            && !path.iter().any(|step| step.kind == "operation")
        {
            let matches: Vec<_> = properties
                .value_classes
                .iter()
                .filter(|value_class| {
                    value_class
                        .members
                        .iter()
                        .any(|member| Arc::ptr_eq(member, field))
                })
                .cloned()
                .collect();
            let [matched] = &matches[..] else {
                return Err(value_error("COMPILED_GROUP_KEY_CLASS"));
            };
            let existing = root(&mut groups, properties, use_);
            existing.2.push(reference);
            existing.3.push(matched.clone());
            continue;
        }
        for (_, _, properties, use_, _) in &dependencies {
            let existing = root(&mut groups, properties, use_);
            if !existing.4.iter().any(|item| Arc::ptr_eq(item, &reference)) {
                existing.4.push(reference.clone());
            }
            computed_reads.push((
                properties.grain.clone(),
                IntroductionUse::CompiledGrainUse(use_.clone()),
            ));
        }
    }
    Ok((groups, computed_reads))
}

/// `_compiled_pair_values`' result: comparison, common grain, chasm candidates, structural
/// alignment, the finer side, risks and requirements.
pub type CompiledPairValues = (
    Arc<ProjectFactGrainComparison>,
    Arc<ProjectCommonGrainResult>,
    Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
    ProjectMultiFactStructuralAlignment,
    Option<Arc<CompiledAggregateGrainLinkage>>,
    Vec<ProjectMultiFactMultiplicityRisk>,
    Vec<ProjectMultiFactRequirement>,
);

/// py: `_project/project_joined_aggregation.py:5457`
fn _compiled_pair_values(
    linkages: &[Arc<CompiledAggregateGrainLinkage>],
    pairs: &mut GrainPairs,
    left_position: usize,
    right_position: usize,
) -> Checked<CompiledPairValues> {
    let (left, right) = (&linkages[left_position], &linkages[right_position]);
    let comparison = pairs.comparison(
        (left_position, &left.contextual_grain),
        (right_position, &right.contextual_grain),
    )?;
    let common = pairs.common(left_position, right_position)?;
    let (structural, finer, chasms) = resolved_pair_shape(
        &left.contextual_grain,
        &right.contextual_grain,
        &comparison,
        &common,
    );
    let (risks, requirements) = _risks_and_requirements(
        !left.multiplicity_exposures.is_empty() || !right.multiplicity_exposures.is_empty(),
        !chasms.is_empty(),
        structural == ProjectMultiFactStructuralAlignment::ReaggregationRequired,
    );
    let finer = finer.map(|side| {
        if side == 0 {
            left.clone()
        } else {
            right.clone()
        }
    });
    Ok((
        comparison,
        common,
        chasms,
        structural,
        finer,
        risks,
        requirements,
    ))
}

/// The compiled factor identities of `resolved_multiplicity_exposures` additions.
fn _compiled_factors(
    factors: Vec<ProjectGrainFactorIdentity>,
) -> Checked<Vec<Arc<CompiledGrainFactorIdentity>>> {
    factors
        .into_iter()
        .map(|factor| match factor {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(factor) => Ok(factor),
            _ => Err(value_error("COMPILED_MULTIPLICITY_EXPOSURE")),
        })
        .collect()
}

/// The aggregate stages whose risk has the replay law `law`: the records prove `current`.
fn _risk_stages(
    ir: &Arc<dyn CompiledIrBlock>,
    law: &str,
) -> Checked<Vec<Arc<dyn CompiledIrOperator>>> {
    let mut stages = Vec::new();
    for operator in ir.operators() {
        if operator.kind() == "aggregate"
            && *_field(operator.record(), "risk_law")? == Value::Str(law.to_owned())
        {
            stages.push(operator);
        }
    }
    Ok(stages)
}

/// `(join, refs of its inputs)` for `resolved_multiplicity_exposures`.
fn _join_inputs(
    ir: &dyn CompiledIrBlock,
    region: &CompiledMultiFactRegion,
) -> Checked<Vec<(Arc<dyn CompiledIrOperator>, Vec<JoinUseRef>)>> {
    let mut inputs = Vec::new();
    for join in &region.joins {
        let mut references = Vec::new();
        for address in _field_addresses(join.record(), "inputs")? {
            references.push(JoinUseRef::Compiled(_compiled_ref(ir, &address)?));
        }
        inputs.push((join.clone(), references));
    }
    Ok(inputs)
}

/// py: `_project/project_joined_aggregation.py:5498`
pub fn build_compiled_aggregate_evidence(
    ir: &Arc<dyn CompiledIrBlock>,
) -> Result<Vec<Arc<CompiledAggregateEvidence>>, CompiledError> {
    let stages = _risk_stages(ir, "current").map_err(compiled_evidence_error)?;
    _evidence_of(ir, stages)
}

/// What the records alone prove of the stages that `total_order::once` proved: an aggregate that
/// it does not prove rests on them, and so on the values of the literals. A stage whose rows
/// have no known grain has no such proof.
pub fn compiled_own_evidence(
    ir: &Arc<dyn CompiledIrBlock>,
) -> Result<Vec<Arc<CompiledAggregateEvidence>>, CompiledError> {
    let stages = _risk_stages(ir, READ_ONCE).map_err(compiled_evidence_error)?;
    Ok((stages.into_iter())
        .filter_map(|stage| _evidence_of(ir, vec![stage]).ok())
        .flatten()
        .collect())
}

fn _evidence_of(
    ir: &Arc<dyn CompiledIrBlock>,
    stages: Vec<Arc<dyn CompiledIrOperator>>,
) -> Result<Vec<Arc<CompiledAggregateEvidence>>, CompiledError> {
    let records = _records(&**ir);
    let mut result = Vec::new();
    for stage in stages {
        let region = build_compiled_region(ir, &stage)?;
        let (grain, index) = (&region.final_properties.grain, &region.grain_index);
        let (groups, computed_reads) =
            _compiled_protection_inputs(&**ir, &stage, &region).map_err(compiled_evidence_error)?;
        let computed_factors =
            computed_key_factors(grain, &computed_reads).map_err(compiled_evidence_error)?;
        let protections: Vec<Arc<CompiledGroupProtection>> = groups
            .into_iter()
            .map(|(properties, use_, keys, classes, computed)| {
                let (seed, strict_keys, determinations, factors) = resolved_group_protection(
                    &properties,
                    &IntroductionUse::CompiledGrainUse(use_.clone()),
                    grain,
                    &classes,
                )
                .map_err(compiled_evidence_error)?;
                Ok(Arc::new(CompiledGroupProtection {
                    stage: stage.clone(),
                    input_properties: properties,
                    introduction_use: use_,
                    group_keys: keys,
                    computed_keys: computed,
                    seed,
                    strict_keys,
                    determinations,
                    protected_factors: factors,
                }))
            })
            .collect::<Result<_, CompiledError>>()?;
        let protected = _ordered_factors(
            &grain.active,
            &protections
                .iter()
                .flat_map(|protection| protection.protected_factors.iter().cloned())
                .collect::<Vec<_>>(),
        )
        .map_err(compiled_evidence_error)?;
        let mut aggregates = Vec::new();
        let mut linkages: Vec<Arc<CompiledAggregateGrainLinkage>> = Vec::new();
        let full = (grain.state != ProjectGrainBasisState::Unknown)
            .then(|| {
                ProjectFactContextualGrain::new(
                    grain.clone(),
                    grain.state,
                    grain.active.clone(),
                    region.final_properties.clone(),
                )
            })
            .transpose()
            .map_err(compiled_evidence_error)?;
        let answers = _CompiledAnswers::new(&**ir, &region);
        let orphans = CompiledOrphans::new(&**ir, &stage, &answers);
        for address in
            _field_addresses(stage.record(), "values").map_err(compiled_evidence_error)?
        {
            let record = _at(records, &address).map_err(compiled_evidence_error)?;
            let arguments =
                _field_addresses(record, "arguments").map_err(compiled_evidence_error)?;
            let function = _field_str(record, "function")
                .map_err(compiled_evidence_error)?
                .to_owned();
            let dependencies: Vec<Arc<CompiledAggregateFieldDependency>> =
                compiled_field_dependencies(&**ir, &region, &arguments)
                    .map_err(compiled_evidence_error)?
                    .into_iter()
                    .map(
                        |(expression, path, input_properties, introduction_use, input_field)| {
                            Arc::new(CompiledAggregateFieldDependency {
                                expression,
                                path,
                                input_properties,
                                introduction_use,
                                input_field,
                            })
                        },
                    )
                    .collect();
            let aggregate = Arc::new(CompiledAggregateOccurrence {
                stage: stage.clone(),
                r#ref: _compiled_ref(&**ir, &address).map_err(compiled_evidence_error)?,
                function: function.clone(),
                arguments: arguments
                    .iter()
                    .map(|argument| _compiled_ref(&**ir, argument))
                    .collect::<Checked<_>>()
                    .map_err(compiled_evidence_error)?,
                field_dependencies: dependencies.clone(),
            });
            aggregates.push(aggregate.clone());
            let Some(full) = &full else {
                if !compiled_reads_every_row(&**ir, &region, &function, &arguments)
                    .map_err(compiled_evidence_error)?
                {
                    return Err(CompiledError::new("COMPILED_AGGREGATE_GRAIN"));
                }
                continue;
            };
            let argument_factors = match compiled_argument_values(&orphans, &function, &arguments)
                .map_err(compiled_evidence_error)?
            {
                Some(values) => conditional_factors(index, grain, &values, &protected),
                None => resolved_argument_factors(
                    grain,
                    &function,
                    !arguments.is_empty(),
                    &dependencies
                        .iter()
                        .map(|dependency| {
                            (
                                dependency.input_properties.grain.clone(),
                                IntroductionUse::CompiledGrainUse(
                                    dependency.introduction_use.clone(),
                                ),
                            )
                        })
                        .collect::<Vec<_>>(),
                ),
            }
            .map_err(compiled_evidence_error)?;
            let mut combined = argument_factors.clone();
            combined.extend(protected.iter().cloned());
            let combined =
                _ordered_factors(&grain.active, &combined).map_err(compiled_evidence_error)?;
            let seed = _factor_set(index, &combined).map_err(compiled_evidence_error)?;
            let closure = aggregate_closure(
                index,
                &(orphans.dependencies(&arguments)).map_err(compiled_evidence_error)?,
                &seed,
                &grain.active,
            )
            .map_err(compiled_evidence_error)?;
            let contextual = ProjectFactContextualGrain::new(
                grain.clone(),
                if closure.factors.is_empty() {
                    ProjectGrainBasisState::Global
                } else {
                    ProjectGrainBasisState::Factorized
                },
                closure.factors.clone(),
                aggregate.clone(),
            )
            .map_err(compiled_evidence_error)?;
            let comparison =
                _compare_grains(index, &contextual, full).map_err(compiled_evidence_error)?;
            let exposures: Vec<Arc<CompiledMultiplicityExposure>> =
                resolved_multiplicity_exposures(
                    &comparison,
                    &_join_inputs(&**ir, &region).map_err(compiled_evidence_error)?,
                )
                .map_err(compiled_evidence_error)?
                .into_iter()
                .map(|(join, factors)| {
                    let exposure = CompiledMultiplicityExposure {
                        join,
                        factor_additions: _compiled_factors(factors)
                            .map_err(compiled_evidence_error)?,
                    };
                    exposure.__post_init__()?;
                    Ok(Arc::new(exposure))
                })
                .collect::<Result<_, CompiledError>>()?;
            let (risks, requirements) =
                _risks_and_requirements(!exposures.is_empty(), false, false);
            linkages.push(Arc::new(CompiledAggregateGrainLinkage {
                aggregate,
                multifact_region: region.clone(),
                argument_factors,
                group_protection_factors: protected.clone(),
                computed_key_factors: computed_factors.clone(),
                combined_seed: seed,
                closure,
                contextual_grain: contextual,
                final_grain: grain.clone(),
                final_comparison: comparison,
                multiplicity_exposures: exposures,
                multiplicity_risks: risks,
                requirements,
            }));
        }
        let mut grain_pairs = GrainPairs::new(
            index,
            &region.actual_candidates,
            linkages.iter().map(|linkage| &linkage.contextual_grain),
        )
        .map_err(compiled_evidence_error)?;
        let pairs = (0..linkages.len())
            .flat_map(|left| ((left + 1)..linkages.len()).map(move |right| (left, right)))
            .map(|(left, right)| {
                let (
                    grain_comparison,
                    common_grain,
                    chasm_candidates,
                    structural,
                    finer,
                    multiplicity_risks,
                    requirements,
                ) = _compiled_pair_values(&linkages, &mut grain_pairs, left, right)
                    .map_err(compiled_evidence_error)?;
                Ok(Arc::new(CompiledAggregatePairLinkage {
                    left: linkages[left].clone(),
                    right: linkages[right].clone(),
                    grain_comparison,
                    common_grain,
                    chasm_candidates,
                    structural,
                    finer,
                    multiplicity_risks,
                    requirements,
                }))
            })
            .collect::<Result<_, CompiledError>>()?;
        result.push(Arc::new(CompiledAggregateEvidence {
            stage: stage.clone(),
            region: region.clone(),
            group_protections: protections,
            aggregates,
            grain_linkages: linkages,
            pair_linkages: pairs,
        }));
    }
    Ok(result)
}

/// `ProjectCommonGrainResult.__eq__` (a value dataclass).
/// shortcut: candidate evidence compares by its candidate (`py_eq`), whose two directions
/// are derived from that candidate and the same contextual grains; compare the directions
/// too if either side may ever come from elsewhere.
fn _same_common_grain(left: &ProjectCommonGrainResult, right: &ProjectCommonGrainResult) -> bool {
    let same_evidence = |a: &[Arc<ProjectCommonGrainCandidateEvidence>],
                         b: &[Arc<ProjectCommonGrainCandidateEvidence>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.candidate == y.candidate)
    };
    left.status == right.status
        && left.actual_candidates == right.actual_candidates
        && same_evidence(&left.common_candidates, &right.common_candidates)
        && same_evidence(&left.candidates, &right.candidates)
}

/// Python `a is b` on two compiled operators.
fn _same_stage(a: &Arc<dyn CompiledIrOperator>, b: &Arc<dyn CompiledIrOperator>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

/// py: `_project/project_joined_aggregation.py:5638`
///
/// Inspect every current FD, dependency, localization and pair relationship.
/// shortcut: factor tuples compare by value (`==`), not Python's element identity; the
/// factors are the region's own interned identities, so the two agree on every built
/// evidence; upgrade if a caller ever supplies foreign factor objects.
pub fn verify_compiled_aggregate_evidence(
    ir: &Arc<dyn CompiledIrBlock>,
    supplied: &[Arc<CompiledAggregateEvidence>],
) -> Result<(), CompiledError> {
    let stages = _risk_stages(ir, "current").map_err(compiled_evidence_error)?;
    let records = _records(&**ir);
    need(
        supplied.len() == stages.len(),
        "AGGREGATE_EVIDENCE_INVENTORY",
    )?;
    for (evidence, stage) in supplied.iter().zip(&stages) {
        need(
            _same_stage(&evidence.stage, stage),
            "AGGREGATE_EVIDENCE_ROOT",
        )?;
        let region = &evidence.region;
        verify_compiled_region(region, ir, stage)?;
        let (grain, index) = (&region.final_properties.grain, &region.grain_index);
        let (groups, computed_reads) =
            _compiled_protection_inputs(&**ir, stage, region).map_err(compiled_evidence_error)?;
        let computed_factors =
            computed_key_factors(grain, &computed_reads).map_err(compiled_evidence_error)?;
        need(
            evidence.group_protections.len() == groups.len(),
            "GROUP_PROTECTION_INVENTORY",
        )?;
        for (protection, (properties, use_, keys, classes, computed)) in
            evidence.group_protections.iter().zip(&groups)
        {
            let seed_classes: Vec<_> = properties
                .fd_index
                .universe
                .iter()
                .filter(|item| classes.contains(item))
                .cloned()
                .collect();
            need(
                _same_stage(&protection.stage, stage)
                    && Arc::ptr_eq(&protection.input_properties, properties)
                    && Arc::ptr_eq(&protection.introduction_use, use_)
                    && _same_arcs(&protection.group_keys, keys)
                    && _same_arcs(&protection.computed_keys, computed)
                    && Arc::ptr_eq(&protection.seed.index, &properties.fd_index)
                    && _same_arcs(&protection.seed.classes, &seed_classes),
                "GROUP_PROTECTION_ROOT",
            )?;
            let strict_keys: Vec<_> = properties
                .keys
                .iter()
                .filter(|key| key.strength == ProjectRowUniquenessStrength::Strict)
                .cloned()
                .collect();
            need(
                _same_arcs(&protection.strict_keys, &strict_keys)
                    && protection.determinations.len() == strict_keys.len(),
                "GROUP_PROTECTION_KEYS",
            )?;
            let closure = strict_output_fd_closure(&properties.fd_index, &protection.seed);
            for (determination, key) in protection.determinations.iter().zip(&strict_keys) {
                let status = if key
                    .determinants
                    .iter()
                    .all(|item| closure.classes.classes.contains(item))
                {
                    ProjectIROutputDeterminationStatus::Proven
                } else {
                    ProjectIROutputDeterminationStatus::NotProven
                };
                need(
                    Arc::ptr_eq(&determination.seed, &protection.seed)
                        && Arc::ptr_eq(&determination.requested.index, &properties.fd_index)
                        && _same_arcs(
                            &determination.requested.classes,
                            &properties
                                .fd_index
                                .universe
                                .iter()
                                .filter(|c| key.determinants.iter().any(|d| Arc::ptr_eq(c, d)))
                                .cloned()
                                .collect::<Vec<_>>(),
                        )
                        && *determination.closure == *closure
                        && determination.status == status,
                    "GROUP_PROTECTION_DETERMINATION",
                )?;
            }
            let proven = protection.determinations.iter().any(|determination| {
                determination.status == ProjectIROutputDeterminationStatus::Proven
            });
            let factors = if proven {
                _localized_input_factors(
                    &properties.grain,
                    &IntroductionUse::CompiledGrainUse(use_.clone()),
                    grain,
                )
                .map_err(compiled_evidence_error)?
            } else {
                Vec::new()
            };
            need(
                protection.protected_factors == factors,
                "GROUP_PROTECTION_FACTORS",
            )?;
        }
        let values = _field_addresses(stage.record(), "values").map_err(compiled_evidence_error)?;
        need(
            evidence.aggregates.len() == values.len()
                && evidence.grain_linkages.len()
                    == if grain.state == ProjectGrainBasisState::Unknown {
                        0
                    } else {
                        values.len()
                    },
            "AGGREGATE_LINKAGE_INVENTORY",
        )?;
        let protected = _ordered_factors(
            &grain.active,
            &evidence
                .group_protections
                .iter()
                .flat_map(|protection| protection.protected_factors.iter().cloned())
                .collect::<Vec<_>>(),
        )
        .map_err(compiled_evidence_error)?;
        let answers = _CompiledAnswers::new(&**ir, region);
        let orphans = CompiledOrphans::new(&**ir, stage, &answers);
        for (position, (aggregate, address)) in evidence.aggregates.iter().zip(&values).enumerate()
        {
            let record = _at(records, address).map_err(compiled_evidence_error)?;
            let arguments =
                _field_addresses(record, "arguments").map_err(compiled_evidence_error)?;
            let function = _field_str(record, "function").map_err(compiled_evidence_error)?;
            let parts = compiled_field_dependencies(&**ir, region, &arguments)
                .map_err(compiled_evidence_error)?;
            let argument_refs: Vec<_> = arguments
                .iter()
                .map(|argument| _compiled_ref(&**ir, argument))
                .collect::<Checked<_>>()
                .map_err(compiled_evidence_error)?;
            need(
                _same_stage(&aggregate.stage, stage)
                    && Arc::ptr_eq(
                        &aggregate.r#ref,
                        &_compiled_ref(&**ir, address).map_err(compiled_evidence_error)?,
                    )
                    && aggregate.function == function
                    && _same_arcs(&aggregate.arguments, &argument_refs)
                    && aggregate.field_dependencies.len() == parts.len(),
                "AGGREGATE_OCCURRENCE",
            )?;
            for (dependency, (expression, path, properties, use_, input_field)) in
                aggregate.field_dependencies.iter().zip(&parts)
            {
                need(
                    Arc::ptr_eq(&dependency.expression, expression)
                        && _same_arcs(&dependency.path, path)
                        && Arc::ptr_eq(&dependency.input_properties, properties)
                        && Arc::ptr_eq(&dependency.introduction_use, use_)
                        && Arc::ptr_eq(&dependency.input_field, input_field),
                    "AGGREGATE_FIELD_DEPENDENCY",
                )?;
            }
            let Some(linkage) = evidence.grain_linkages.get(position) else {
                need(
                    compiled_reads_every_row(&**ir, region, function, &arguments)
                        .map_err(compiled_evidence_error)?,
                    "AGGREGATE_GRAIN",
                )?;
                continue;
            };
            let argument_factors = match compiled_argument_values(&orphans, function, &arguments)
                .map_err(compiled_evidence_error)?
            {
                Some(values) => conditional_factors(index, grain, &values, &protected),
                None => resolved_argument_factors(
                    grain,
                    function,
                    !arguments.is_empty(),
                    &parts
                        .iter()
                        .map(|part| {
                            (
                                part.2.grain.clone(),
                                IntroductionUse::CompiledGrainUse(part.3.clone()),
                            )
                        })
                        .collect::<Vec<_>>(),
                ),
            }
            .map_err(compiled_evidence_error)?;
            let mut combined = argument_factors.clone();
            combined.extend(protected.iter().cloned());
            let combined =
                _ordered_factors(&grain.active, &combined).map_err(compiled_evidence_error)?;
            need(
                Arc::ptr_eq(&linkage.aggregate, aggregate)
                    && Arc::ptr_eq(&linkage.multifact_region, region)
                    && linkage.argument_factors == argument_factors
                    && linkage.group_protection_factors == protected
                    && linkage.computed_key_factors == computed_factors
                    && Arc::ptr_eq(&linkage.combined_seed.universe, &index.universe)
                    && linkage.combined_seed.factors == combined
                    && Arc::ptr_eq(&linkage.final_grain, grain),
                "AGGREGATE_LINKAGE_ROOT",
            )?;
            let closure = aggregate_closure(
                index,
                &(orphans.dependencies(&arguments)).map_err(compiled_evidence_error)?,
                &linkage.combined_seed,
                &grain.active,
            )
            .map_err(compiled_evidence_error)?;
            let evidence_is_aggregate = std::ptr::addr_eq(
                Arc::as_ptr(&linkage.contextual_grain.evidence),
                Arc::as_ptr(aggregate),
            );
            need(
                Arc::ptr_eq(&linkage.closure.universe, &index.universe)
                    && linkage.closure.factors == closure.factors
                    && Arc::ptr_eq(&linkage.contextual_grain.authority, grain)
                    && evidence_is_aggregate
                    && linkage.contextual_grain.factors == closure.factors,
                "AGGREGATE_LINKAGE_CLOSURE",
            )?;
            let comparison = &linkage.final_comparison;
            need(
                Arc::ptr_eq(&comparison.left, &linkage.contextual_grain)
                    && Arc::ptr_eq(&comparison.right.authority, grain)
                    && comparison.right.factors == grain.active
                    && std::ptr::addr_eq(
                        Arc::as_ptr(&comparison.right.evidence),
                        Arc::as_ptr(&region.final_properties),
                    ),
                "AGGREGATE_FINAL_COMPARISON",
            )?;
            verify_compiled_grain_comparison(
                comparison,
                index,
                &linkage.contextual_grain,
                &comparison.right,
            )?;
            let additions = resolved_multiplicity_exposures(
                comparison,
                &_join_inputs(&**ir, region).map_err(compiled_evidence_error)?,
            )
            .map_err(compiled_evidence_error)?;
            need(
                linkage.multiplicity_exposures.len() == additions.len(),
                "AGGREGATE_EXPOSURE_INVENTORY",
            )?;
            for (exposure, (join, factors)) in linkage.multiplicity_exposures.iter().zip(&additions)
            {
                need(
                    _same_stage(&exposure.join, join)
                        && _same_arcs(
                            &exposure.factor_additions,
                            &_compiled_factors(factors.clone()).map_err(compiled_evidence_error)?,
                        ),
                    "AGGREGATE_EXPOSURE",
                )?;
            }
            let (risks, requirements) =
                _risks_and_requirements(!additions.is_empty(), false, false);
            need(
                linkage.multiplicity_risks == risks && linkage.requirements == requirements,
                "AGGREGATE_RISKS",
            )?;
        }
        let pairs: Vec<(usize, usize)> = (0..evidence.grain_linkages.len())
            .flat_map(|left| {
                ((left + 1)..evidence.grain_linkages.len()).map(move |right| (left, right))
            })
            .collect();
        need(
            evidence.pair_linkages.len() == pairs.len(),
            "AGGREGATE_PAIR_INVENTORY",
        )?;
        let grains = (evidence.grain_linkages.iter()).map(|linkage| &linkage.contextual_grain);
        let mut grain_pairs = GrainPairs::new(index, &region.actual_candidates, grains)
            .map_err(compiled_evidence_error)?;
        for (pair, &(left_position, right_position)) in evidence.pair_linkages.iter().zip(&pairs) {
            let (left, right) = (
                &evidence.grain_linkages[left_position],
                &evidence.grain_linkages[right_position],
            );
            need(
                Arc::ptr_eq(&pair.left, left) && Arc::ptr_eq(&pair.right, right),
                "AGGREGATE_PAIR_ROOT",
            )?;
            let comparison = &pair.grain_comparison;
            need(
                Arc::ptr_eq(&comparison.left, &left.contextual_grain)
                    && Arc::ptr_eq(&comparison.right, &right.contextual_grain),
                "AGGREGATE_PAIR_COMPARISON",
            )?;
            verify_compiled_grain_comparison(
                comparison,
                index,
                &left.contextual_grain,
                &right.contextual_grain,
            )?;
            let expected_common = (grain_pairs.common(left_position, right_position))
                .map_err(compiled_evidence_error)?;
            need(
                _same_common_grain(&pair.common_grain, &expected_common),
                "AGGREGATE_COMMON_GRAIN",
            )?;
            let (structural, finer, chasms) = resolved_pair_shape(
                &left.contextual_grain,
                &right.contextual_grain,
                comparison,
                &pair.common_grain,
            );
            let expected_finer = finer.map(|side| if side == 0 { left } else { right });
            need(
                pair.structural == structural
                    && match (&pair.finer, expected_finer) {
                        (None, None) => true,
                        (Some(found), Some(expected)) => Arc::ptr_eq(found, expected),
                        _ => false,
                    }
                    && _same_arcs(&pair.chasm_candidates, &chasms),
                "AGGREGATE_PAIR_SHAPE",
            )?;
            let (risks, requirements) = _risks_and_requirements(
                !left.multiplicity_exposures.is_empty() || !right.multiplicity_exposures.is_empty(),
                !chasms.is_empty(),
                structural == ProjectMultiFactStructuralAlignment::ReaggregationRequired,
            );
            need(
                pair.multiplicity_risks == risks && pair.requirements == requirements,
                "AGGREGATE_PAIR_RISKS",
            )?;
        }
    }
    Ok(())
}
