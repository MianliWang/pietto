//! Mirror of `pietto._project.project_ir_operators` (`src/pietto/_project/project_ir_operators.py`, 701 lines; Pietto 191f0eed).
//!
//! As in `project_ir`: exact-type checks hold by construction (`_validate_operator`,
//! `_validate_provided_property` and `_TRANSFER_TYPES` are gone); value invariants panic with
//! the Python message.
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

use pietto_ast::ast_nodes::{Ast, Definition, Expr, LiteralValue};

use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus;
use crate::_project::model::ProjectRelationRowSchemaStatus;
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole,
    ProjectModuleRelationSemanticFacts,
};
use crate::_project::project_ir::{
    _declaration_identity, ProjectIROperatorFlowUseOccurrence, ProjectIRPlanNodeOccurrence,
    ProjectIRRelationSubject, ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence, py_eq,
};
use crate::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIREffectEvidence,
    ProjectIREstimateBoundary, ProjectIRPropertyStage, ProjectIRProvidedOutputShape,
    ProjectIRProvidedProperty, ProjectIRProvidedPropertySlot, ProjectIRRelationRowOutput,
    ProjectIRRequiredRowShape, ProjectIRStageRowCheckpointKind,
    ProjectIRUnavailableProvidedProperty,
};
use crate::py::DefinitionOrValuesRelationDefEtcab6652;
use pietto_semantic::semantic::relation_limits::MAX_RELATION_LIMIT;

/// py: `_project/project_ir_operators.py:56`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRLogicalOperatorKind {
    RelationInput,
    RowFilter,
    GroupAggregate,
    ResultFilter,
    WindowEvaluation,
    FinalProjection,
    RelationOrdering,
    Limit,
}
impl ProjectIRLogicalOperatorKind {
    pub const ALL: &'static [Self] = &[
        Self::RelationInput,
        Self::RowFilter,
        Self::GroupAggregate,
        Self::ResultFilter,
        Self::WindowEvaluation,
        Self::FinalProjection,
        Self::RelationOrdering,
        Self::Limit,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::RelationInput => "relation_input",
            Self::RowFilter => "row_filter",
            Self::GroupAggregate => "group_aggregate",
            Self::ResultFilter => "result_filter",
            Self::WindowEvaluation => "window_evaluation",
            Self::FinalProjection => "final_projection",
            Self::RelationOrdering => "relation_ordering",
            Self::Limit => "limit",
        }
    }
}
impl PartialOrd for ProjectIRLogicalOperatorKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRLogicalOperatorKind {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_operators.py:70`; `evidence` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRLogicalOperatorOccurrence {
    pub node: Arc<ProjectIRPlanNodeOccurrence>,
    pub kind: ProjectIRLogicalOperatorKind,
    pub evidence: Arc<ProjectModuleRelationSemanticFacts>,
}
py_eq!(ProjectIRLogicalOperatorOccurrence; node, kind);
impl ProjectIRLogicalOperatorOccurrence {
    pub fn new(
        ast: &Ast,
        node: Arc<ProjectIRPlanNodeOccurrence>,
        kind: ProjectIRLogicalOperatorKind,
        evidence: Arc<ProjectModuleRelationSemanticFacts>,
    ) -> Arc<Self> {
        let value = Self {
            node,
            kind,
            evidence,
        };
        value.__post_init__(ast);
        Arc::new(value)
    }
    /// py: line 81
    pub fn __post_init__(&self, ast: &Ast) {
        if self.evidence.state.status != ProjectRelationRowSchemaStatus::Concrete
            || _declaration_identity(&self.evidence.owner) != self.node.anchor.identity
        {
            panic!("ValueError: Logical operator evidence must match its concrete node.");
        }
        if !_expected_operator_kinds(ast, &self.evidence).contains(&self.kind) {
            panic!("ValueError: Logical operator kind lacks exact current evidence.");
        }
    }
}

/// The derived-relation fields `_expected_operator_kinds` reads.
struct DerivedFields {
    where_clause: bool,
    satisfying_clause: bool,
    select_items: usize,
    order_by_clause: bool,
    limit_expression: Option<Expr>,
}

/// py: `_project/project_ir_operators.py:97`
pub fn _expected_operator_kinds(
    ast: &Ast,
    evidence: &ProjectModuleRelationSemanticFacts,
) -> Vec<ProjectIRLogicalOperatorKind> {
    use ProjectIRLogicalOperatorKind as K;
    let definition = match &evidence.owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(_)) => {
            if evidence.resolution.is_some() {
                panic!("ValueError: Source relation input cannot carry a resolution.");
            }
            return vec![K::RelationInput];
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            let node = ast.get(*id);
            DerivedFields {
                where_clause: node.where_clause.is_some(),
                satisfying_clause: node.satisfying_clause.is_some(),
                select_items: node.select_items.len(),
                order_by_clause: node.order_by_clause.is_some(),
                limit_expression: node.limit_clause.map(|clause| ast.get(clause).expression),
            }
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            let node = ast.get(*id);
            DerivedFields {
                where_clause: node.where_clause.is_some(),
                satisfying_clause: node.satisfying_clause.is_some(),
                select_items: node.select_items.len(),
                order_by_clause: node.order_by_clause.is_some(),
                limit_expression: node.limit_clause.map(|clause| ast.get(clause).expression),
            }
        }
        _ => panic!("TypeError: Logical operators require a current relation definition."),
    };
    if evidence.resolution.is_none() {
        panic!("ValueError: Derived relation input requires exact resolution evidence.");
    }
    let mut kinds = vec![K::RelationInput];
    if definition.where_clause {
        kinds.push(K::RowFilter);
    }
    if let Some(readiness) = &evidence.aggregate_grouped_clause_readiness {
        if readiness.status != ProjectAggregateGroupedClauseReadinessStatus::Concrete {
            panic!("ValueError: Concrete group operator requires concrete readiness.");
        }
        kinds.push(K::GroupAggregate);
    }
    if definition.satisfying_clause {
        if evidence.clause_dependencies.iter().any(|item| {
            item.role == ProjectModuleFactOccurrenceRole::Satisfying
                && item.status != ProjectModuleCandidateBucketStatus::Concrete
        }) {
            panic!("ValueError: Result filter requires complete concrete evidence.");
        }
        kinds.push(K::ResultFilter);
    }
    if !evidence.window_outputs.is_empty() {
        if evidence.window_outputs.iter().any(|item| {
            item.status != ProjectModuleCandidateBucketStatus::Concrete
                || item.project_fact.is_none()
        }) {
            panic!("ValueError: Window operator requires complete concrete evidence.");
        }
        kinds.push(K::WindowEvaluation);
    }
    if evidence.select_facts.len() != definition.select_items {
        panic!("ValueError: Projection operator requires complete selected outputs.");
    }
    kinds.push(K::FinalProjection);
    if definition.order_by_clause {
        kinds.push(K::RelationOrdering);
    }
    // Only a validated static limit is an operator; completed semantics owns
    // an invalid one and its PIE-S2307.
    if let Some(Expr::LiteralExpr(id)) = definition.limit_expression
        && let LiteralValue::Int(value) = &ast.get(id).value
        && value
            .decimal_unlimited()
            .parse::<i64>()
            .is_ok_and(|value| (0..=MAX_RELATION_LIMIT).contains(&value))
    {
        kinds.push(K::Limit);
    }
    kinds
}

/// py: `_project/project_ir_operators.py:163`
pub fn project_ir_preserved_property_slots(
    kind: ProjectIRLogicalOperatorKind,
) -> Vec<ProjectIRProvidedPropertySlot> {
    use ProjectIRLogicalOperatorKind as K;
    use ProjectIRProvidedPropertySlot as S;
    let (shape, cardinality, multiplicity, ordering, grain, bindings) = (
        S::OutputShape,
        S::CardinalityBounds,
        S::Multiplicity,
        S::RelationResultOrdering,
        S::LocalGrainEvidence,
        S::FreeBindings,
    );
    match kind {
        K::RowFilter => vec![shape, cardinality, multiplicity, ordering, bindings],
        K::GroupAggregate => vec![bindings],
        K::ResultFilter => vec![shape, cardinality, multiplicity, ordering, grain, bindings],
        K::WindowEvaluation => vec![cardinality, multiplicity, grain, bindings],
        K::FinalProjection => vec![cardinality, multiplicity, bindings],
        K::RelationOrdering => vec![shape, cardinality, multiplicity, bindings],
        K::Limit => vec![shape, cardinality, multiplicity, ordering, grain, bindings],
        K::RelationInput => vec![],
    }
}

/// py: `_project/project_ir_operators.py:192`
pub fn project_ir_established_property_slots(
    kind: ProjectIRLogicalOperatorKind,
) -> Vec<ProjectIRProvidedPropertySlot> {
    use ProjectIRLogicalOperatorKind as K;
    use ProjectIRProvidedPropertySlot as S;
    match kind {
        K::RelationInput => vec![S::OutputShape, S::Multiplicity, S::FreeBindings],
        K::GroupAggregate => vec![S::OutputShape, S::Multiplicity, S::LocalGrainEvidence],
        K::WindowEvaluation => vec![S::OutputShape, S::PolicyEvaluation],
        K::FinalProjection => vec![S::OutputShape],
        K::RelationOrdering => vec![S::RelationResultOrdering],
        K::Limit => vec![S::CardinalityBounds],
        K::RowFilter | K::ResultFilter => vec![],
    }
}

/// py: `_project/project_ir_operators.py:222`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRPreservedPropertyTransfer {
    pub operator: Arc<ProjectIRLogicalOperatorOccurrence>,
    pub input_property: ProjectIRProvidedProperty,
    pub output_property: ProjectIRProvidedProperty,
}
impl ProjectIRPreservedPropertyTransfer {
    pub fn new(
        operator: Arc<ProjectIRLogicalOperatorOccurrence>,
        input_property: ProjectIRProvidedProperty,
        output_property: ProjectIRProvidedProperty,
    ) -> Arc<Self> {
        let value = Self {
            operator,
            input_property,
            output_property,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 229
    pub fn __post_init__(&self) {
        let slot = self.output_property.property_slot();
        if self.input_property.property_slot() != slot
            || !project_ir_preserved_property_slots(self.operator.kind).contains(&slot)
            || !_same_property_semantics(&self.input_property, &self.output_property)
        {
            panic!("ValueError: Operator cannot preserve the supplied exact property.");
        }
        if !Arc::ptr_eq(
            &self.output_property.occurrence().producer,
            &self.operator.node,
        ) {
            panic!("ValueError: Preserved output property must be owned by its operator.");
        }
    }
}

/// py: `_project/project_ir_operators.py:255`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIREstablishedPropertyTransfer {
    pub operator: Arc<ProjectIRLogicalOperatorOccurrence>,
    pub output_property: ProjectIRProvidedProperty,
}
impl ProjectIREstablishedPropertyTransfer {
    pub fn new(
        operator: Arc<ProjectIRLogicalOperatorOccurrence>,
        output_property: ProjectIRProvidedProperty,
    ) -> Arc<Self> {
        let value = Self {
            operator,
            output_property,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 261
    pub fn __post_init__(&self) {
        if let ProjectIRProvidedProperty::ProjectIRUnavailableProvidedProperty(_) =
            self.output_property
        {
            panic!("TypeError: Positive establishment forbids unavailable evidence.");
        }
        if !project_ir_established_property_slots(self.operator.kind)
            .contains(&self.output_property.property_slot())
        {
            panic!("ValueError: Operator cannot establish the supplied exact property.");
        }
        if !Arc::ptr_eq(
            &self.output_property.occurrence().producer,
            &self.operator.node,
        ) {
            panic!("ValueError: Established property must be owned by its operator.");
        }
    }
}

/// py: `_project/project_ir_operators.py:280`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRUnavailablePropertyTransfer {
    pub operator: Arc<ProjectIRLogicalOperatorOccurrence>,
    pub output_property: Arc<ProjectIRUnavailableProvidedProperty>,
}
impl ProjectIRUnavailablePropertyTransfer {
    pub fn new(
        operator: Arc<ProjectIRLogicalOperatorOccurrence>,
        output_property: Arc<ProjectIRUnavailableProvidedProperty>,
    ) -> Arc<Self> {
        let value = Self {
            operator,
            output_property,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 286
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(
            &self.output_property.output.occurrence().producer,
            &self.operator.node,
        ) {
            panic!("ValueError: Unavailable property must be owned by its operator.");
        }
    }
}

/// py: `_project/project_ir_operators.py:293`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRPropertyTransfer {
    ProjectIRPreservedPropertyTransfer(Arc<ProjectIRPreservedPropertyTransfer>),
    ProjectIREstablishedPropertyTransfer(Arc<ProjectIREstablishedPropertyTransfer>),
    ProjectIRUnavailablePropertyTransfer(Arc<ProjectIRUnavailablePropertyTransfer>),
}
impl ProjectIRPropertyTransfer {
    pub fn operator(&self) -> &Arc<ProjectIRLogicalOperatorOccurrence> {
        match self {
            Self::ProjectIRPreservedPropertyTransfer(item) => &item.operator,
            Self::ProjectIREstablishedPropertyTransfer(item) => &item.operator,
            Self::ProjectIRUnavailablePropertyTransfer(item) => &item.operator,
        }
    }
    /// `transfer.output_property`
    pub fn output_property(&self) -> ProjectIRProvidedProperty {
        match self {
            Self::ProjectIRPreservedPropertyTransfer(item) => item.output_property.clone(),
            Self::ProjectIREstablishedPropertyTransfer(item) => item.output_property.clone(),
            Self::ProjectIRUnavailablePropertyTransfer(item) => {
                ProjectIRProvidedProperty::ProjectIRUnavailableProvidedProperty(
                    item.output_property.clone(),
                )
            }
        }
    }
}

/// `row_shape` equality of two outputs of the same class.
fn same_row_shape(left: &ProjectIRCurrentOutput, right: &ProjectIRCurrentOutput) -> bool {
    match (left, right) {
        (
            ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(left),
            ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(right),
        ) => left.row_shape == right.row_shape,
        (
            ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(left),
            ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(right),
        ) => left.row_shape == right.row_shape,
        (
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(left),
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(right),
        ) => left.row_shape == right.row_shape,
        _ => false,
    }
}

/// py: `_project/project_ir_operators.py:309`
pub fn _same_property_semantics(
    input_property: &ProjectIRProvidedProperty,
    output_property: &ProjectIRProvidedProperty,
) -> bool {
    use ProjectIRProvidedProperty as P;
    let input_output = input_property.output();
    let output_output = output_property.output();
    if std::mem::discriminant(&input_output) != std::mem::discriminant(&output_output)
        || !Arc::ptr_eq(&input_output.evidence(), &output_output.evidence())
    {
        return false;
    }
    match (&input_output, &output_output) {
        (
            ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(left),
            ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(right),
        ) if left.field != right.field => return false,
        (
            ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(left),
            ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(right),
        ) if left.field != right.field => return false,
        _ => {}
    }
    match (input_property, output_property) {
        (P::ProjectIRProvidedOutputShape(_), P::ProjectIRProvidedOutputShape(_)) => {
            same_row_shape(&input_output, &output_output)
        }
        (P::ProjectIRProvidedBagMultiplicity(_), P::ProjectIRProvidedBagMultiplicity(_))
        | (P::ProjectIRProvidedClosedBindings(_), P::ProjectIRProvidedClosedBindings(_)) => true,
        (
            P::ProjectIRProvidedRelationOrdering(left),
            P::ProjectIRProvidedRelationOrdering(right),
        ) => left.items == right.items,
        (
            P::ProjectIRProvidedLocalGrainEvidence(left),
            P::ProjectIRProvidedLocalGrainEvidence(right),
        ) => left.occurrences == right.occurrences,
        (
            P::ProjectIRProvidedCardinalityUpperBound(left),
            P::ProjectIRProvidedCardinalityUpperBound(right),
        ) => right.upper_bound <= left.upper_bound,
        (
            P::ProjectIRProvidedEvaluationPolicy(left),
            P::ProjectIRProvidedEvaluationPolicy(right),
        ) => left.policy == right.policy,
        (
            P::ProjectIRUnavailableProvidedProperty(left),
            P::ProjectIRUnavailableProvidedProperty(right),
        ) => left.availability == right.availability,
        _ => false,
    }
}

/// py: `_project/project_ir_operators.py:363`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRRowShapeCompatibilityStatus {
    Satisfied,
    NotSatisfied,
}
impl ProjectIRRowShapeCompatibilityStatus {
    pub const ALL: &'static [Self] = &[Self::Satisfied, Self::NotSatisfied];
    pub fn value(self) -> &'static str {
        match self {
            Self::Satisfied => "satisfied",
            Self::NotSatisfied => "not_satisfied",
        }
    }
}
impl PartialOrd for ProjectIRRowShapeCompatibilityStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRRowShapeCompatibilityStatus {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_operators.py:371`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRRowShapeCompatibility {
    pub provided: Arc<ProjectIRProvidedOutputShape>,
    pub required: Arc<ProjectIRRequiredRowShape>,
    pub status: ProjectIRRowShapeCompatibilityStatus,
}
impl ProjectIRRowShapeCompatibility {
    /// py: line 378 (`__post_init__` derives `status`)
    pub fn new(
        provided: Arc<ProjectIRProvidedOutputShape>,
        required: Arc<ProjectIRRequiredRowShape>,
    ) -> Arc<Self> {
        let satisfied = match &provided.output {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output) => {
                let shape = &output.row_shape;
                shape.relation().identity == required.authority.target
                    && Arc::ptr_eq(&shape.evidence(), &required.row_shape.evidence)
                    && matches!(
                        shape,
                        ProjectIRCurrentRowShape::ProjectIRRowShape(shape)
                            if **shape == *required.row_shape
                    )
            }
            _ => false,
        };
        let status = if satisfied {
            ProjectIRRowShapeCompatibilityStatus::Satisfied
        } else {
            ProjectIRRowShapeCompatibilityStatus::NotSatisfied
        };
        Arc::new(Self {
            provided,
            required,
            status,
        })
    }
    pub fn satisfied(&self) -> bool {
        self.status == ProjectIRRowShapeCompatibilityStatus::Satisfied
    }
}

/// py: `_project/project_ir_operators.py:413`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRLogicalOperatorStage {
    pub property_stage: Arc<ProjectIRPropertyStage>,
    pub operators: Vec<Arc<ProjectIRLogicalOperatorOccurrence>>,
    pub transfers: Vec<ProjectIRPropertyTransfer>,
    pub compatibilities: Vec<Arc<ProjectIRRowShapeCompatibility>>,
}
impl ProjectIRLogicalOperatorStage {
    pub fn new(
        ast: &Ast,
        property_stage: Arc<ProjectIRPropertyStage>,
        operators: Vec<Arc<ProjectIRLogicalOperatorOccurrence>>,
        transfers: Vec<ProjectIRPropertyTransfer>,
        compatibilities: Vec<Arc<ProjectIRRowShapeCompatibility>>,
    ) -> Arc<Self> {
        let value = Self {
            property_stage,
            operators,
            transfers,
            compatibilities,
        };
        value.__post_init__(ast);
        Arc::new(value)
    }
    /// py: line 422
    pub fn __post_init__(&self, ast: &Ast) {
        let structural = self.structural();
        let refs: std::collections::HashSet<_> = self
            .operators
            .iter()
            .map(|operator| &operator.node.r#ref)
            .collect();
        if refs.len() != self.operators.len() {
            panic!("ValueError: One plan node cannot select an operator winner.");
        }
        if self.operators.len() != structural.nodes.len()
            || self
                .operators
                .iter()
                .zip(&structural.nodes)
                .any(|(operator, node)| operator.node != *node)
        {
            panic!(
                "ValueError: Logical operators must retain every structural node in exact order."
            );
        }
        let subjects: Vec<_> = structural
            .subjects
            .iter()
            .filter_map(|item| match item {
                ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(subject) => {
                    Some(subject)
                }
                ProjectIRRelationSubject::ProjectIRNonConcreteRelationSubject(_) => None,
            })
            .collect();
        let mut evidences: Vec<Arc<ProjectModuleRelationSemanticFacts>> = Vec::new();
        for operator in &self.operators {
            let matches: Vec<_> = subjects
                .iter()
                .filter(|subject| subject.anchor == operator.node.anchor)
                .collect();
            if matches.len() != 1 || !Arc::ptr_eq(&matches[0].evidence, &operator.evidence) {
                panic!("ValueError: Logical operator must reuse exact concrete subject authority.");
            }
            if !evidences
                .iter()
                .any(|item| Arc::ptr_eq(item, &operator.evidence))
            {
                evidences.push(operator.evidence.clone());
            }
        }
        for evidence in &evidences {
            let pipeline = self.pipeline(evidence);
            let kinds: Vec<_> = pipeline.iter().map(|item| item.kind).collect();
            if kinds != _expected_operator_kinds(ast, evidence) {
                panic!("ValueError: Logical operators must retain exact stage order.");
            }
            let subject = subjects
                .iter()
                .find(|item| Arc::ptr_eq(&item.evidence, evidence))
                .expect("an operator's evidence names a concrete subject");
            if pipeline
                .last()
                .is_none_or(|last| !Arc::ptr_eq(&subject.root, &last.node))
            {
                panic!("ValueError: Concrete subject root must be the final logical stage.");
            }
        }
        self._validate_dataflow(&evidences);
        self._validate_transfers();
        self._validate_compatibilities();
    }
    /// `tuple(item for item in self.operators if item.evidence is evidence)`
    fn pipeline(
        &self,
        evidence: &Arc<ProjectModuleRelationSemanticFacts>,
    ) -> Vec<&Arc<ProjectIRLogicalOperatorOccurrence>> {
        self.operators
            .iter()
            .filter(|item| Arc::ptr_eq(&item.evidence, evidence))
            .collect()
    }
    /// py: line 474
    pub fn _row_output(
        &self,
        operator: &ProjectIRLogicalOperatorOccurrence,
    ) -> Arc<ProjectIRRelationRowOutput> {
        let matches: Vec<_> = self
            .property_stage
            .outputs
            .iter()
            .filter_map(|output| match output {
                ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output)
                    if Arc::ptr_eq(&output.occurrence.producer, &operator.node) =>
                {
                    Some(output)
                }
                _ => None,
            })
            .collect();
        if matches.len() != 1 {
            panic!("ValueError: Every logical operator requires one exact relation-row output.");
        }
        matches[0].clone()
    }
    /// py: line 491
    pub fn _validate_operator_row_shape(
        &self,
        operator: &ProjectIRLogicalOperatorOccurrence,
        output: &ProjectIRRelationRowOutput,
    ) {
        use ProjectIRLogicalOperatorKind as K;
        use ProjectIRStageRowCheckpointKind as C;
        let shape = &output.row_shape;
        let final_shape = matches!(shape, ProjectIRCurrentRowShape::ProjectIRRowShape(_));
        match &operator.evidence.owner.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(_)) => {
                if !final_shape {
                    panic!("ValueError: Source input requires its final semantic row shape.");
                }
                return;
            }
            DefinitionOrValuesRelationDefEtcab6652::Definition(
                Definition::TableDef(_) | Definition::QueryDef(_),
            ) => {}
            _ => panic!("TypeError: Operator row shape requires a current relation."),
        }
        let expected = match operator.kind {
            K::RelationInput | K::RowFilter => Some(C::Input),
            K::GroupAggregate | K::ResultFilter => Some(C::BaseResult),
            K::WindowEvaluation => Some(C::Final),
            K::FinalProjection | K::RelationOrdering | K::Limit => None,
        };
        let Some(expected) = expected else {
            if !final_shape {
                panic!("ValueError: Final relation stages require the final semantic row shape.");
            }
            return;
        };
        match shape {
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
                if shape.checkpoint.kind == expected => {}
            _ => panic!(
                "ValueError: Intermediate operator row shape must match its semantic checkpoint."
            ),
        }
    }
    /// py: line 541
    pub fn _validate_dataflow(&self, evidences: &[Arc<ProjectModuleRelationSemanticFacts>]) {
        let structural = self.structural();
        let flow_uses: Vec<&Arc<ProjectIROperatorFlowUseOccurrence>> = structural
            .uses
            .iter()
            .filter_map(|use_| match use_ {
                ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(use_) => {
                    Some(use_)
                }
                ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(_) => None,
            })
            .collect();
        let incoming = |node: &Arc<ProjectIRPlanNodeOccurrence>| -> Vec<&Arc<ProjectIROperatorFlowUseOccurrence>> {
            flow_uses
                .iter()
                .copied()
                .filter(|use_| Arc::ptr_eq(&use_.slot.consumer, node))
                .collect()
        };
        let mut retained: Vec<&Arc<ProjectIROperatorFlowUseOccurrence>> = Vec::new();
        for evidence in evidences {
            let pipeline = self.pipeline(evidence);
            let row_outputs: Vec<_> = pipeline.iter().map(|item| self._row_output(item)).collect();
            for (operator, output) in pipeline.iter().zip(&row_outputs) {
                self._validate_operator_row_shape(operator, output);
            }
            if !incoming(&pipeline[0].node).is_empty() {
                panic!("ValueError: First logical operator cannot have a flow predecessor.");
            }
            for ((previous, current), previous_output) in pipeline
                .iter()
                .zip(pipeline.iter().skip(1))
                .zip(&row_outputs)
            {
                let incoming = incoming(&current.node);
                if incoming.len() != 1
                    || !Arc::ptr_eq(&incoming[0].output, &previous_output.occurrence)
                    || !Arc::ptr_eq(&incoming[0].output.producer, &previous.node)
                {
                    panic!(
                        "ValueError: Logical tuple order and operator-flow topology must agree."
                    );
                }
                retained.push(incoming[0]);
            }
        }
        if retained.len() != flow_uses.len()
            || flow_uses
                .iter()
                .any(|use_| !retained.iter().any(|expected| Arc::ptr_eq(use_, expected)))
        {
            panic!("ValueError: Operator-flow uses must connect exact adjacent stages.");
        }
    }
    /// py: line 588
    pub fn _validate_transfers(&self) {
        let provided = &self.property_stage.provided;
        let mut keys: Vec<(i64, i64, usize)> = Vec::new();
        for transfer in &self.transfers {
            if !self
                .operators
                .iter()
                .any(|item| Arc::ptr_eq(transfer.operator(), item))
            {
                panic!("ValueError: Transfer requires a retained logical operator.");
            }
            let output_property = transfer.output_property();
            if !provided.iter().any(|item| output_property.is(item)) {
                panic!("ValueError: Transfer output must be retained by the property stage.");
            }
            if let ProjectIRPropertyTransfer::ProjectIRPreservedPropertyTransfer(transfer) =
                transfer
            {
                if !provided.iter().any(|item| transfer.input_property.is(item)) {
                    panic!("ValueError: Preserved input must be retained by the property stage.");
                }
                let input_output = self._flow_predecessor_output(&transfer.operator);
                let exact = input_output.is_some_and(|input_output| {
                    transfer.input_property.output().addr() == Arc::as_ptr(&input_output).cast()
                });
                if !exact {
                    panic!(
                        "ValueError: Preserved input must come from the exact flow predecessor."
                    );
                }
            }
            keys.push((
                transfer.operator().node.r#ref.position,
                output_property.occurrence().r#ref.position,
                output_property.property_slot().index(),
            ));
        }
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        if unique.len() != keys.len() {
            panic!("ValueError: One exact output property slot cannot select a transfer.");
        }
        if keys.windows(2).any(|pair| pair[0] > pair[1]) {
            panic!("ValueError: Property transfers must retain structural order.");
        }
        if provided.iter().any(|property_| {
            self.transfers
                .iter()
                .filter(|transfer| transfer.output_property().is(property_))
                .count()
                != 1
        }) {
            panic!("ValueError: Every provided property requires one exact transfer proof.");
        }
    }
    /// py: line 634
    pub fn _flow_predecessor_output(
        &self,
        operator: &ProjectIRLogicalOperatorOccurrence,
    ) -> Option<Arc<ProjectIRRelationRowOutput>> {
        let structural = self.structural();
        let incoming: Vec<_> = structural
            .uses
            .iter()
            .filter_map(|use_| match use_ {
                ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(use_)
                    if Arc::ptr_eq(&use_.slot.consumer, &operator.node) =>
                {
                    Some(use_)
                }
                _ => None,
            })
            .collect();
        if incoming.is_empty() {
            return None;
        }
        if incoming.len() != 1 {
            panic!("ValueError: Operator requires one exact flow predecessor.");
        }
        let matches: Vec<_> = self
            .property_stage
            .outputs
            .iter()
            .filter_map(|output| match output {
                ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output)
                    if Arc::ptr_eq(&output.occurrence, &incoming[0].output) =>
                {
                    Some(output)
                }
                _ => None,
            })
            .collect();
        if matches.len() != 1 {
            panic!("ValueError: Flow predecessor requires one exact row output model.");
        }
        Some(matches[0].clone())
    }
    /// py: line 659
    pub fn _validate_compatibilities(&self) {
        let provided = &self.property_stage.provided;
        let required = &self.property_stage.required;
        let mut keys: Vec<(i64, i64)> = Vec::new();
        for compatibility in &self.compatibilities {
            if !provided.iter().any(|item| {
                matches!(item, ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(item)
                    if Arc::ptr_eq(item, &compatibility.provided))
            }) {
                panic!("ValueError: Compatibility requires retained provided authority.");
            }
            if !required
                .iter()
                .any(|item| Arc::ptr_eq(item, &compatibility.required))
            {
                panic!("ValueError: Compatibility requires retained required authority.");
            }
            keys.push((
                compatibility.provided.output.occurrence().r#ref.position,
                compatibility.required.input_slot.r#ref.position,
            ));
        }
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        if unique.len() != keys.len() {
            panic!("ValueError: Row-shape compatibility pairs must be unique.");
        }
        if keys.windows(2).any(|pair| pair[0] > pair[1]) {
            panic!("ValueError: Row-shape compatibilities must retain structural order.");
        }
        if required.iter().any(|requirement| {
            self.compatibilities
                .iter()
                .filter(|item| Arc::ptr_eq(&item.required, requirement))
                .count()
                != 1
        }) {
            panic!("ValueError: Every required row shape requires one exact compatibility result.");
        }
    }
    pub fn structural(&self) -> Arc<ProjectIRStructuralStage> {
        self.property_stage.structural.clone()
    }
    pub fn outputs(&self) -> Vec<ProjectIRCurrentOutput> {
        self.property_stage.outputs.clone()
    }
    pub fn effects(&self) -> Vec<Arc<ProjectIREffectEvidence>> {
        self.property_stage.effects.clone()
    }
    pub fn estimates(&self) -> Arc<ProjectIREstimateBoundary> {
        self.property_stage.estimates.clone()
    }
    pub fn free_outer_bindings(&self) -> Vec<crate::py::Object> {
        self.property_stage.free_outer_bindings()
    }
}
