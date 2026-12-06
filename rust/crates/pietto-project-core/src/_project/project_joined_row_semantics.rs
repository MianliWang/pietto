//! Mirror of `pietto._project.project_joined_row_semantics` (`src/pietto/_project/project_joined_row_semantics.py`, 659 lines; Pietto 191f0eed).
//!
//! Private Phase-63 bridge to exact joined-row lineage and properties.
//! `raise ValueError(msg)` on an invariant is `panic!("ValueError: msg")`;
//! `init=False` fields are computed by the `new` constructors.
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

use pietto_semantic::semantic::model::ValueType;

use crate::_project::model::{
    ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind, ProjectRelationRowSchemaStatus,
    ProjectRowField, ProjectRowFieldNullability,
};
use crate::_project::module_attribution::{
    ProjectModuleAttributionFactSet, ProjectModuleRelationLineage,
    ProjectModuleRelationOutputFieldAttribution, ProjectModuleRowFieldLineage,
    ProjectModuleSourceFieldOrigin,
};
use crate::_project::project_current_join_inputs::{ProjectCurrentInputField, materialized_input};
use crate::_project::project_current_joins::ProjectCurrentJoinProperties;
use crate::_project::project_ir::{
    ProjectIRJoinInputUseOccurrence, ProjectIROutputValueOccurrence, ProjectIRPlanNodeRef,
    ProjectIRRelationAnchor,
};
use crate::_project::project_ir_joins::ProjectIRJoinUnavailableProperty;
use crate::_project::project_ir_properties::{
    ProjectIRCurrentRowShape, ProjectIRJoinRowOutput, ProjectIRJoinedRowField,
};
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputCandidateKey, ProjectIROutputFDIndex, ProjectIROutputFieldOccurrence,
    ProjectIROutputRelationalProperties, ProjectIROutputValueFD, ProjectIRProvidedIntrinsicGrain,
    ProjectIRRelationalRowOutput,
};
use crate::_project::project_multifact::ProjectCurrentMultiFactRegion;
use crate::_project::project_query_block::ProjectCurrentJoinedRowSource;
use crate::_project::project_scalar_namespaces::{
    ProjectConcreteJoinedLetNamespaces, ProjectJoinedLetNamespaceResult, ProjectJoinedLetValue,
    ProjectJoinedScalarNamespace, ProjectNonConcreteJoinedLetNamespaces,
};
use crate::_project::project_scalar_references::{
    ProjectScalarEnvironmentField, ProjectScalarSourceField,
};
use crate::_project::row_expression_type_facts::project_row_field_to_semantic_value_type;
use crate::py::ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty as NullExtension;

/// Python identity (`eq=False`) for the classes below.
macro_rules! identity_eq {
    ($($name:ident),*) => {$(
        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $name {}
        impl std::hash::Hash for $name {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    )*};
}
identity_eq!(
    ProjectJoinedRowPropertyBridge,
    ProjectJoinedRowFieldSemantics,
    ProjectJoinedRowLineageIssue,
    ProjectConcreteJoinedRowSemantics,
    ProjectNonConcreteJoinedRowSemantics
);

/// `output.occurrence` of a relational row output.
fn _occurrence(output: &ProjectIRRelationalRowOutput) -> Arc<ProjectIROutputValueOccurrence> {
    match output {
        ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(row) => row.occurrence.clone(),
        ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(row) => row.occurrence.clone(),
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(_) => {
            match materialized_input(output) {
                Some(input) => input.occurrence.clone(),
                // shortcut: only a materialized input reaches a JOIN input here; add qbir's outputs when one does
                None => panic!("TypeError: JOIN input output has no supported row shape."),
            }
        }
    }
}

/// `(output.row_shape.relation, output.row_shape.fields[position])` as the
/// relation anchor, the field's evidence and, for a `ProjectIRRowField`, its
/// anchor identity.
fn _shape_field(
    output: &ProjectIRRelationalRowOutput,
    position: i64,
) -> (
    Arc<ProjectIRRelationAnchor>,
    Arc<ProjectRowField>,
    Option<Arc<ProjectModuleRowFieldIdentity>>,
) {
    let index = position as usize;
    match output {
        ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(row) => match &row.row_shape {
            ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => {
                let field = &shape.fields[index];
                (
                    shape.relation.clone(),
                    field.evidence.clone(),
                    Some(field.anchor.identity.clone()),
                )
            }
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) => {
                (shape.relation(), shape.fields[index].evidence.clone(), None)
            }
        },
        ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(row) => (
            row.row_shape.relation.clone(),
            row.row_shape.fields[index].evidence.clone(),
            None,
        ),
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(_) => {
            match materialized_input(output) {
                Some(input) => (
                    input.row_shape.relation.clone(),
                    input.row_shape.fields[index].evidence.clone(),
                    None,
                ),
                None => panic!("TypeError: JOIN input output has no supported row shape."),
            }
        }
    }
}

/// py: `_project/project_joined_row_semantics.py:61`
///
/// Exact final Phase-62 properties without derivation or interpretation.
pub struct ProjectJoinedRowPropertyBridge {
    pub row_source: Arc<ProjectCurrentJoinedRowSource>,
    pub multifact_region: Arc<ProjectCurrentMultiFactRegion>,
    pub properties: Arc<ProjectCurrentJoinProperties>,
}
impl ProjectJoinedRowPropertyBridge {
    /// py: line 77 (`__post_init__`)
    pub fn new(
        row_source: Arc<ProjectCurrentJoinedRowSource>,
        multifact_region: Arc<ProjectCurrentMultiFactRegion>,
    ) -> Self {
        if !Arc::ptr_eq(&multifact_region.region, &row_source.region) {
            panic!("ValueError: Joined properties require exact shared Phase-62 roots.");
        }
        let properties = multifact_region.final_properties.clone();
        let last_join = row_source.region.joins.last();
        let same_output = match &properties.relational.output {
            ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output) => {
                Arc::ptr_eq(output, &row_source.final_output)
            }
            _ => false,
        };
        if !last_join.is_some_and(|join| Arc::ptr_eq(&properties.join(), join)) || !same_output {
            panic!("ValueError: Joined properties require the exact final JOIN output.");
        }
        Self {
            row_source,
            multifact_region,
            properties,
        }
    }
    /// py: line 93
    pub fn relational(&self) -> Arc<ProjectIROutputRelationalProperties> {
        self.properties.relational.clone()
    }
    /// py: line 97
    pub fn null_extension(&self) -> NullExtension {
        self.properties.null_extension.clone()
    }
    /// py: line 103
    pub fn ordering(&self) -> Arc<ProjectIRJoinUnavailableProperty> {
        self.properties.ordering.clone()
    }
    /// py: line 107
    pub fn keys(&self) -> Vec<Arc<ProjectIROutputCandidateKey>> {
        self.properties.relational.keys.clone()
    }
    /// py: line 111
    pub fn fds(&self) -> Vec<Arc<ProjectIROutputValueFD>> {
        self.properties.relational.fds.clone()
    }
    /// py: line 115
    pub fn fd_index(&self) -> Arc<ProjectIROutputFDIndex> {
        self.properties.relational.fd_index.clone()
    }
    /// py: line 119
    pub fn grain(&self) -> Arc<ProjectIRProvidedIntrinsicGrain> {
        self.properties.relational.grain.clone()
    }
}

/// py: `_project/project_joined_row_semantics.py:124`
///
/// The scalar type of a joined field is its adaptation at the post-JOIN
/// nullability; the adapter alone decides that a type it does not know is
/// wholly unknown, nullability included.
pub fn _joined_value_type(joined_field: &Arc<ProjectIRJoinedRowField>) -> Arc<ValueType> {
    project_row_field_to_semantic_value_type(
        &joined_field.evidence,
        joined_field.effective_nullability,
        false,
    )
}

/// py: `_project/project_joined_row_semantics.py:134`
///
/// One final joined occurrence bridged to existing upstream lineage.
pub struct ProjectJoinedRowFieldSemantics {
    pub scalar_field: Arc<ProjectScalarEnvironmentField>,
    pub joined_field: Arc<ProjectIRJoinedRowField>,
    pub property_field: Arc<ProjectIROutputFieldOccurrence>,
    pub input_properties: Arc<ProjectIROutputRelationalProperties>,
    pub input_field: Arc<ProjectIROutputFieldOccurrence>,
    pub canonical_field: Arc<ProjectModuleRowFieldIdentity>,
    pub lineage: Option<Arc<ProjectModuleRowFieldLineage>>,
    pub current_input: Option<Arc<ProjectCurrentInputField>>,
    pub source_origin: Option<Arc<ProjectModuleSourceFieldOrigin>>,
    pub output_attribution: Option<Arc<ProjectModuleRelationOutputFieldAttribution>>,
    pub source_roots: Option<Vec<Arc<ProjectModuleRowFieldIdentity>>>,
}
impl ProjectJoinedRowFieldSemantics {
    /// py: line 186 (`__post_init__`)
    pub fn new(
        scalar_field: Arc<ProjectScalarEnvironmentField>,
        joined_field: Arc<ProjectIRJoinedRowField>,
        property_field: Arc<ProjectIROutputFieldOccurrence>,
        input_properties: Arc<ProjectIROutputRelationalProperties>,
        input_field: Arc<ProjectIROutputFieldOccurrence>,
        canonical_field: Arc<ProjectModuleRowFieldIdentity>,
        lineage: Option<Arc<ProjectModuleRowFieldLineage>>,
        current_input: Option<Arc<ProjectCurrentInputField>>,
        source_origin: Option<Arc<ProjectModuleSourceFieldOrigin>>,
        output_attribution: Option<Arc<ProjectModuleRelationOutputFieldAttribution>>,
    ) -> Self {
        let same_scalar = match &scalar_field.source_field {
            ProjectScalarSourceField::ProjectIRJoinedRowField(source) => {
                Arc::ptr_eq(source, &joined_field)
            }
            _ => false,
        };
        if !same_scalar || scalar_field.position != joined_field.field_position {
            panic!("ValueError: Joined field semantics require the exact scalar field.");
        }
        if property_field.field_position != joined_field.field_position
            || !Arc::ptr_eq(&property_field.evidence, &joined_field.evidence)
            || property_field.effective_nullability != joined_field.effective_nullability
        {
            panic!("ValueError: Joined field semantics require exact final properties.");
        }
        if !_same_output(&input_field.output, &input_properties.output)
            || !Arc::ptr_eq(
                &_occurrence(&input_properties.output),
                &joined_field.introduction_use.output,
            )
            || !Arc::ptr_eq(&input_field.evidence, &joined_field.evidence)
        {
            panic!("ValueError: Joined field semantics require its exact input output.");
        }
        let source_roots = if let Some(current) = &current_input {
            let exact = match materialized_input(&input_properties.output) {
                Some(output) => {
                    let authority_fields = output.authority.fields();
                    current.authority.as_ptr() == Arc::as_ptr(&_authority_inner(&output))
                        && authority_fields
                            .get(input_field.field_position as usize)
                            .is_some_and(|member| match member {
                                crate::_project::project_current_join_inputs::ProjectCurrentSourceField::ProjectCurrentInputField(field) => Arc::ptr_eq(field, current),
                                _ => false,
                            })
                        && input_properties
                            .fields
                            .iter()
                            .any(|member| Arc::ptr_eq(member, &input_field))
                        && Arc::ptr_eq(&canonical_field, &current.identity)
                        && lineage.is_none()
                        && source_origin.is_none()
                        && output_attribution.is_none()
                }
                None => false,
            };
            if !exact {
                panic!(
                    "ValueError: Current lineage must retain its exact completed producer field."
                );
            }
            if scalar_field.value_type != _joined_value_type(&joined_field) {
                panic!("ValueError: Current field nullability must remain coherent.");
            }
            // The complete original field/stage graph stays at current.original;
            // no historical source-root projection is synthesized for this boundary.
            None
        } else {
            let Some(field_lineage) = &lineage else {
                panic!("ValueError: Joined field semantics require exact canonical lineage.");
            };
            if !Arc::ptr_eq(&field_lineage.field, &canonical_field) {
                panic!("ValueError: Joined field semantics require exact canonical lineage.");
            }
            if scalar_field.value_type != _joined_value_type(&joined_field) {
                panic!("ValueError: Joined field scalar nullability must remain coherent.");
            }
            match canonical_field.kind {
                ProjectModuleRowFieldKind::SourceField => {
                    let exact = source_origin
                        .as_ref()
                        .is_some_and(|origin| Arc::ptr_eq(&origin.source_field, &canonical_field))
                        && output_attribution.is_none();
                    if !exact {
                        panic!("ValueError: Source fields require exact source-origin evidence.");
                    }
                }
                ProjectModuleRowFieldKind::RelationOutput => {
                    let exact = source_origin.is_none()
                        && output_attribution.as_ref().is_some_and(|attribution| {
                            Arc::ptr_eq(&attribution.identity, &canonical_field)
                                && Arc::ptr_eq(&attribution.semantic_field, &joined_field.evidence)
                        });
                    if !exact {
                        panic!(
                            "ValueError: Relation fields require exact output-attribution evidence."
                        );
                    }
                }
                ProjectModuleRowFieldKind::ShapeField => {
                    panic!("ValueError: Joined inputs cannot use shape-field identity.")
                }
            }
            Some(
                field_lineage
                    .paths
                    .iter()
                    .map(|path| path.root_field.clone())
                    .collect(),
            )
        };
        Self {
            scalar_field,
            joined_field,
            property_field,
            input_properties,
            input_field,
            canonical_field,
            lineage,
            current_input,
            source_origin,
            output_attribution,
            source_roots,
        }
    }
    /// py: line 262
    pub fn effective_nullability(&self) -> ProjectRowFieldNullability {
        self.joined_field.effective_nullability
    }
    /// py: line 266
    pub fn nulling_joins(&self) -> Vec<Arc<ProjectIRPlanNodeRef>> {
        self.joined_field.nulling_joins.clone()
    }
    /// py: line 270
    pub fn introduction_use(&self) -> Arc<ProjectIRJoinInputUseOccurrence> {
        self.joined_field.introduction_use.clone()
    }
}

/// The authority object a materialized input was built from.
fn _authority_inner(
    output: &Arc<crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>,
) -> Arc<crate::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority> {
    match &output.authority {
        crate::_project::project_current_join_inputs::ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(inner) => inner.clone(),
    }
}

/// `a is b` over two relational row outputs.
fn _same_output(a: &ProjectIRRelationalRowOutput, b: &ProjectIRRelationalRowOutput) -> bool {
    use ProjectIRRelationalRowOutput as O;
    match (a, b) {
        (O::ProjectIRRelationRowOutput(a), O::ProjectIRRelationRowOutput(b)) => Arc::ptr_eq(a, b),
        (O::ProjectIRJoinRowOutput(a), O::ProjectIRJoinRowOutput(b)) => Arc::ptr_eq(a, b),
        (
            O::ProjectIRRelationalRowOutputExtension(a),
            O::ProjectIRRelationalRowOutputExtension(b),
        ) => std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)),
        _ => false,
    }
}

/// py: `_project/project_joined_row_semantics.py:275`
///
/// One final occurrence whose exact upstream lineage is non-concrete.
pub struct ProjectJoinedRowLineageIssue {
    pub scalar_field: Arc<ProjectScalarEnvironmentField>,
    pub joined_field: Arc<ProjectIRJoinedRowField>,
    pub input_field: Arc<ProjectIROutputFieldOccurrence>,
    pub canonical_field: Arc<ProjectModuleRowFieldIdentity>,
    pub lineage: Arc<ProjectModuleRelationLineage>,
}
impl ProjectJoinedRowLineageIssue {
    /// py: line 305
    pub fn __post_init__(&self) {
        let same_scalar = match &self.scalar_field.source_field {
            ProjectScalarSourceField::ProjectIRJoinedRowField(source) => {
                Arc::ptr_eq(source, &self.joined_field)
            }
            _ => false,
        };
        if !same_scalar
            || !Arc::ptr_eq(&self.input_field.evidence, &self.joined_field.evidence)
            || self.lineage.owner != self.canonical_field.owner
            || self.lineage.status == ProjectRelationRowSchemaStatus::Concrete
        {
            panic!("ValueError: Lineage issue requires exact non-concrete authority.");
        }
    }
}

/// py: `_project/project_joined_row_semantics.py:315`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectJoinedRowSemanticsNonConcreteReason {
    /// `LET_NAMESPACE_NON_CONCRETE`
    LetNamespaceNonConcrete,
    /// `UPSTREAM_LINEAGE_NON_CONCRETE`
    UpstreamLineageNonConcrete,
}
impl ProjectJoinedRowSemanticsNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::LetNamespaceNonConcrete,
        Self::UpstreamLineageNonConcrete,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LetNamespaceNonConcrete => "let_namespace_non_concrete",
            Self::UpstreamLineageNonConcrete => "upstream_lineage_non_concrete",
        }
    }
}
impl PartialOrd for ProjectJoinedRowSemanticsNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectJoinedRowSemanticsNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_joined_row_semantics.py:320`
///
/// One closed post-JOIN row-semantic and property authority.
pub struct ProjectConcreteJoinedRowSemantics {
    pub namespaces: Arc<ProjectConcreteJoinedLetNamespaces>,
    pub attribution: Arc<ProjectModuleAttributionFactSet>,
    pub property_bridge: Arc<ProjectJoinedRowPropertyBridge>,
    pub fields: Vec<Arc<ProjectJoinedRowFieldSemantics>>,
    pub post_let: Arc<ProjectJoinedScalarNamespace>,
}
impl ProjectConcreteJoinedRowSemantics {
    /// py: line 338 (`__post_init__`)
    pub fn new(
        namespaces: Arc<ProjectConcreteJoinedLetNamespaces>,
        attribution: Arc<ProjectModuleAttributionFactSet>,
        property_bridge: Arc<ProjectJoinedRowPropertyBridge>,
        fields: Vec<Arc<ProjectJoinedRowFieldSemantics>>,
    ) -> Self {
        if !Arc::ptr_eq(
            &property_bridge.row_source,
            &namespaces.binding_environment.row_source,
        ) {
            panic!("ValueError: Concrete joined semantics require exact shared roots.");
        }
        let scalar_fields = &namespaces.binding_environment.scalar_environment.fields;
        let relational = property_bridge.relational();
        if fields.len() != scalar_fields.len()
            || fields
                .iter()
                .zip(scalar_fields)
                .enumerate()
                .any(|(position, (item, scalar))| {
                    !Arc::ptr_eq(&item.scalar_field, scalar)
                        || !relational
                            .fields
                            .get(position)
                            .is_some_and(|field| Arc::ptr_eq(&item.property_field, field))
                })
        {
            panic!("ValueError: Concrete joined semantics must cover final row order.");
        }
        Self {
            post_let: namespaces.post_let.clone(),
            namespaces,
            attribution,
            property_bridge,
            fields,
        }
    }
    /// py: line 362
    pub fn row_source(&self) -> Arc<ProjectCurrentJoinedRowSource> {
        self.property_bridge.row_source.clone()
    }
    /// py: line 368
    pub fn final_output(&self) -> Arc<ProjectIRJoinRowOutput> {
        self.property_bridge.row_source.final_output.clone()
    }
    /// py: line 372
    pub fn multifact_region(&self) -> Arc<ProjectCurrentMultiFactRegion> {
        self.property_bridge.multifact_region.clone()
    }
    /// py: line 378
    pub fn let_values(&self) -> Vec<Arc<ProjectJoinedLetValue>> {
        self.namespaces.values.clone()
    }
}

/// py: `_project/project_joined_row_semantics.py:383`
///
/// One closed upstream blocker with no concrete row-semantic stage.
pub struct ProjectNonConcreteJoinedRowSemantics {
    pub namespaces: ProjectJoinedLetNamespaceResult,
    pub attribution: Arc<ProjectModuleAttributionFactSet>,
    pub reason: ProjectJoinedRowSemanticsNonConcreteReason,
    pub upstream_blocker: Option<Arc<ProjectNonConcreteJoinedLetNamespaces>>,
    pub lineage_issues: Vec<Arc<ProjectJoinedRowLineageIssue>>,
    pub post_let: (),
    pub property_bridge: (),
    pub fields: Vec<Arc<ProjectJoinedRowFieldSemantics>>,
}
impl ProjectNonConcreteJoinedRowSemantics {
    /// py: line 412
    pub fn __post_init__(&self) {
        if self.reason == ProjectJoinedRowSemanticsNonConcreteReason::LetNamespaceNonConcrete {
            let exact = match (&self.namespaces, &self.upstream_blocker) {
                (
                    ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(
                        namespaces,
                    ),
                    Some(blocker),
                ) => Arc::ptr_eq(namespaces, blocker) && self.lineage_issues.is_empty(),
                _ => false,
            };
            if !exact {
                panic!("ValueError: LET terminal must retain only its exact blocker.");
            }
        } else if !matches!(
            self.namespaces,
            ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(_)
        ) || self.upstream_blocker.is_some()
            || self.lineage_issues.is_empty()
        {
            panic!("ValueError: Lineage terminal requires complete exact issues.");
        }
    }
}

/// py: `_project/project_joined_row_semantics.py:446`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedRowSemanticsResult {
    ProjectConcreteJoinedRowSemantics(Arc<ProjectConcreteJoinedRowSemantics>),
    ProjectNonConcreteJoinedRowSemantics(Arc<ProjectNonConcreteJoinedRowSemantics>),
}

/// `namespaces.binding_environment` of either namespace result.
fn _binding_environment(
    namespaces: &ProjectJoinedLetNamespaceResult,
) -> Arc<crate::_project::project_scalar_bindings::ProjectJoinedScalarBindingEnvironment> {
    match namespaces {
        ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(item) => {
            item.binding_environment.clone()
        }
        ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(item) => {
            item.binding_environment.clone()
        }
    }
}

/// py: `_project/project_joined_row_semantics.py:451`
pub fn _require_attribution_root(
    namespaces: &ProjectJoinedLetNamespaceResult,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
) {
    let analysis = _binding_environment(namespaces)
        .row_source
        .base_verification
        .root
        .clone();
    if !Arc::ptr_eq(
        &attribution._authority.semantic_facts,
        &analysis.evaluation.project_plan.semantic_facts,
    ) {
        panic!("ValueError: Joined semantics require the same project semantic root.");
    }
}

/// py: `_project/project_joined_row_semantics.py:470`
pub fn _property_bridge(
    namespaces: &Arc<ProjectConcreteJoinedLetNamespaces>,
) -> Arc<ProjectJoinedRowPropertyBridge> {
    let row_source = namespaces.binding_environment.row_source.clone();
    let region = Arc::new(ProjectCurrentMultiFactRegion::new(
        row_source.region.clone(),
    ));
    Arc::new(ProjectJoinedRowPropertyBridge::new(row_source, region))
}

/// py: `_project/project_joined_row_semantics.py:480`
pub fn _input_field(
    bridge: &Arc<ProjectJoinedRowPropertyBridge>,
    joined_field: &Arc<ProjectIRJoinedRowField>,
) -> (
    Arc<ProjectIROutputRelationalProperties>,
    Arc<ProjectIROutputFieldOccurrence>,
) {
    let joins = &bridge.row_source.region.joins;
    let mut outputs: Vec<Arc<ProjectIROutputRelationalProperties>> = Vec::new();
    let candidates = joins
        .first()
        .map(|join| join.left_input.clone())
        .into_iter()
        .chain(joins.iter().map(|join| join.right_input.clone()));
    for item in candidates {
        // `{id(item): item}.values()`: first-insertion order, one per object.
        if !outputs.iter().any(|kept| Arc::ptr_eq(kept, &item)) {
            outputs.push(item);
        }
    }
    let matches: Vec<_> = outputs
        .iter()
        .filter(|item| {
            Arc::ptr_eq(
                &_occurrence(&item.output),
                &joined_field.introduction_use.output,
            )
        })
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Joined field requires one exact standalone input output.");
    }
    let input_properties = matches[0].clone();
    let fields: Vec<_> = input_properties
        .fields
        .iter()
        .filter(|item| Arc::ptr_eq(&item.evidence, &joined_field.evidence))
        .cloned()
        .collect();
    if fields.len() != 1 {
        panic!("ValueError: Joined field requires one exact input semantic occurrence.");
    }
    let field = fields[0].clone();
    (input_properties, field)
}

/// py: `_project/project_joined_row_semantics.py:509`
pub fn _canonical_field(
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    input_properties: &Arc<ProjectIROutputRelationalProperties>,
    input_field: &Arc<ProjectIROutputFieldOccurrence>,
) -> Arc<ProjectModuleRowFieldIdentity> {
    let (relation, evidence, row_field) =
        _shape_field(&input_properties.output, input_field.field_position);
    if !Arc::ptr_eq(&evidence, &input_field.evidence) {
        panic!("ValueError: Input shape and relational field evidence must agree.");
    }
    if let Some(identity) = row_field {
        return identity;
    }
    let owner = &relation.identity;
    let mut matches: Vec<Arc<ProjectModuleRowFieldIdentity>> = attribution
        .find_relation_output_fields(owner)
        .into_iter()
        .filter(|item| {
            Arc::ptr_eq(&item.semantic_field, &input_field.evidence)
                && item.identity.field_position == input_field.field_position
        })
        .map(|item| item.identity.clone())
        .collect();
    matches.extend(
        attribution
            .source_field_origins
            .iter()
            .filter(|item| {
                item.source_field.owner == *owner
                    && item.source_field.field_position == input_field.field_position
            })
            .map(|item| item.source_field.clone()),
    );
    if matches.len() != 1 {
        panic!("ValueError: Input field requires one existing canonical identity.");
    }
    matches.remove(0)
}

/// What `_field_semantics` builds for one final field.
pub enum ProjectJoinedRowFieldSemanticsOrLineageIssue {
    ProjectJoinedRowFieldSemantics(Arc<ProjectJoinedRowFieldSemantics>),
    ProjectJoinedRowLineageIssue(Arc<ProjectJoinedRowLineageIssue>),
}

/// py: `_project/project_joined_row_semantics.py:537`
pub fn _field_semantics(
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    bridge: &Arc<ProjectJoinedRowPropertyBridge>,
    scalar_field: &Arc<ProjectScalarEnvironmentField>,
) -> ProjectJoinedRowFieldSemanticsOrLineageIssue {
    use ProjectJoinedRowFieldSemanticsOrLineageIssue as Built;
    let ProjectScalarSourceField::ProjectIRJoinedRowField(joined_field) =
        &scalar_field.source_field
    else {
        panic!("TypeError: Joined semantics require exact joined field occurrences.");
    };
    let property_field = bridge.relational().fields[joined_field.field_position as usize].clone();
    let (input_properties, input_field) = _input_field(bridge, joined_field);
    if let Some(input) = materialized_input(&input_properties.output) {
        let origin = &input.row_shape.fields[input_field.field_position as usize].source_field;
        let crate::_project::project_current_join_inputs::ProjectCurrentSourceField::ProjectCurrentInputField(origin) = origin else {
            panic!("ValueError: Current materialized input lost its completed field authority.");
        };
        return Built::ProjectJoinedRowFieldSemantics(Arc::new(
            ProjectJoinedRowFieldSemantics::new(
                scalar_field.clone(),
                joined_field.clone(),
                property_field,
                input_properties.clone(),
                input_field,
                origin.identity.clone(),
                None,
                Some(origin.clone()),
                None,
                None,
            ),
        ));
    }
    let canonical = _canonical_field(attribution, &input_properties, &input_field);
    let lineages = attribution.find_row_lineage(&canonical.owner);
    if lineages.len() != 1 {
        panic!("ValueError: Canonical field requires one retained relation lineage.");
    }
    let relation_lineage = lineages[0].clone();
    if relation_lineage.status != ProjectRelationRowSchemaStatus::Concrete {
        let issue = ProjectJoinedRowLineageIssue {
            scalar_field: scalar_field.clone(),
            joined_field: joined_field.clone(),
            input_field,
            canonical_field: canonical,
            lineage: relation_lineage,
        };
        issue.__post_init__();
        return Built::ProjectJoinedRowLineageIssue(Arc::new(issue));
    }
    let field_lineages: Vec<_> = relation_lineage
        .fields
        .iter()
        .filter(|item| Arc::ptr_eq(&item.field, &canonical))
        .cloned()
        .collect();
    if field_lineages.len() != 1 {
        panic!("ValueError: Canonical field requires one exact existing field lineage.");
    }
    let lineage = field_lineages[0].clone();
    let (source_origin, output_attribution) = match canonical.kind {
        ProjectModuleRowFieldKind::SourceField => {
            let origins = attribution.find_source_field_origin(&canonical);
            if origins.len() != 1 {
                panic!("ValueError: Source field requires one exact origin.");
            }
            (Some(origins[0].clone()), None)
        }
        ProjectModuleRowFieldKind::RelationOutput => {
            let outputs = attribution.find_relation_output_field(&canonical);
            if outputs.len() != 1
                || !Arc::ptr_eq(&outputs[0].semantic_field, &joined_field.evidence)
            {
                panic!("ValueError: Relation field requires exact output attribution.");
            }
            (None, Some(outputs[0].clone()))
        }
        ProjectModuleRowFieldKind::ShapeField => {
            panic!("ValueError: Joined inputs cannot originate from shape-field identity.")
        }
    };
    Built::ProjectJoinedRowFieldSemantics(Arc::new(ProjectJoinedRowFieldSemantics::new(
        scalar_field.clone(),
        joined_field.clone(),
        property_field,
        input_properties,
        input_field,
        canonical,
        Some(lineage),
        None,
        source_origin,
        output_attribution,
    )))
}

/// py: `_project/project_joined_row_semantics.py:612`
///
/// Attach exact Phase-62 row authority only to a successful POST_LET root.
pub fn build_project_joined_row_semantics(
    namespaces: &ProjectJoinedLetNamespaceResult,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
) -> ProjectJoinedRowSemanticsResult {
    _require_attribution_root(namespaces, attribution);
    let concrete = match namespaces {
        ProjectJoinedLetNamespaceResult::ProjectNonConcreteJoinedLetNamespaces(blocker) => {
            let result = ProjectNonConcreteJoinedRowSemantics {
                namespaces: namespaces.clone(),
                attribution: attribution.clone(),
                reason: ProjectJoinedRowSemanticsNonConcreteReason::LetNamespaceNonConcrete,
                upstream_blocker: Some(blocker.clone()),
                lineage_issues: Vec::new(),
                post_let: (),
                property_bridge: (),
                fields: Vec::new(),
            };
            result.__post_init__();
            return ProjectJoinedRowSemanticsResult::ProjectNonConcreteJoinedRowSemantics(
                Arc::new(result),
            );
        }
        ProjectJoinedLetNamespaceResult::ProjectConcreteJoinedLetNamespaces(concrete) => concrete,
    };
    let bridge = _property_bridge(concrete);
    let built: Vec<ProjectJoinedRowFieldSemanticsOrLineageIssue> = concrete
        .binding_environment
        .scalar_environment
        .fields
        .iter()
        .map(|scalar_field| _field_semantics(attribution, &bridge, scalar_field))
        .collect();
    let issues: Vec<Arc<ProjectJoinedRowLineageIssue>> = built
        .iter()
        .filter_map(|item| match item {
            ProjectJoinedRowFieldSemanticsOrLineageIssue::ProjectJoinedRowLineageIssue(issue) => {
                Some(issue.clone())
            }
            _ => None,
        })
        .collect();
    if !issues.is_empty() {
        let result = ProjectNonConcreteJoinedRowSemantics {
            namespaces: namespaces.clone(),
            attribution: attribution.clone(),
            reason: ProjectJoinedRowSemanticsNonConcreteReason::UpstreamLineageNonConcrete,
            upstream_blocker: None,
            lineage_issues: issues,
            post_let: (),
            property_bridge: (),
            fields: Vec::new(),
        };
        result.__post_init__();
        return ProjectJoinedRowSemanticsResult::ProjectNonConcreteJoinedRowSemantics(Arc::new(
            result,
        ));
    }
    let fields: Vec<Arc<ProjectJoinedRowFieldSemantics>> = built
        .into_iter()
        .filter_map(|item| match item {
            ProjectJoinedRowFieldSemanticsOrLineageIssue::ProjectJoinedRowFieldSemantics(field) => {
                Some(field)
            }
            _ => None,
        })
        .collect();
    ProjectJoinedRowSemanticsResult::ProjectConcreteJoinedRowSemantics(Arc::new(
        ProjectConcreteJoinedRowSemantics::new(
            concrete.clone(),
            attribution.clone(),
            bridge,
            fields,
        ),
    ))
}
