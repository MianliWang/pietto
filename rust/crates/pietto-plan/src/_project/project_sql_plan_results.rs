//! Mirror of `pietto._project.project_sql_plan_results` (`src/pietto/_project/project_sql_plan_results.py`, 1107 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity): interior mutability never moves a key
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

/// py: `_project/project_sql_plan_results.py:81`
pub const _KNOWN_EXPRESSIONS: &[pietto_ast::ast_nodes::NodeKind] = {
    use pietto_ast::ast_nodes::NodeKind as K;
    &[
        K::LiteralExpr,
        K::ParameterRefExpr,
        K::NameExpr,
        K::DottedNameExpr,
        K::CallExpr,
        K::UnaryExpr,
        K::ConditionalExpr,
        K::MembershipExpr,
        K::RelationExistsExpr,
        K::RelationScalarExpr,
        K::RelationMembershipExpr,
        K::CapturedFieldExpr,
        K::CastExpr,
        K::BinaryExpr,
        K::ComparisonExpr,
        K::BetweenExpr,
        K::IsNullExpr,
        K::WindowExpr,
    ]
};

/// py: `_project/project_sql_plan_results.py:103`
pub const _KNOWN_DEFINITIONS: &[pietto_ast::ast_nodes::NodeKind] = {
    use pietto_ast::ast_nodes::NodeKind as K;
    &[
        K::TypeDef,
        K::EnumDef,
        K::ShapeDef,
        K::ConstraintDef,
        K::DeriveDef,
        K::SourceDef,
        K::TableDef,
        K::QueryDef,
        K::SetRelationDef,
        K::ValuesRelationDef,
        K::TableFunctionRelationDef,
        K::UnnestRelationDef,
    ]
};

/// py: `_project/project_sql_plan_results.py:121`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLResultKind {
    /// `DISTINCT`
    Distinct,
    /// `ORDER`
    Order,
    /// `LIMIT`
    Limit,
}
impl ProjectSQLResultKind {
    pub const ALL: &'static [Self] = &[Self::Distinct, Self::Order, Self::Limit];
    pub fn value(self) -> &'static str {
        match self {
            Self::Distinct => "distinct",
            Self::Order => "relation_ordering",
            Self::Limit => "limit",
        }
    }
}
impl PartialOrd for ProjectSQLResultKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLResultKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_results.py:127`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLResultPortRole {
    /// `PROJECTION`
    Projection,
    /// `INPUT`
    Input,
    /// `OUTPUT`
    Output,
}
impl ProjectSQLResultPortRole {
    pub const ALL: &'static [Self] = &[Self::Projection, Self::Input, Self::Output];
    pub fn value(self) -> &'static str {
        match self {
            Self::Projection => "projection",
            Self::Input => "input",
            Self::Output => "output",
        }
    }
}
impl PartialOrd for ProjectSQLResultPortRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLResultPortRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_results.py:134`
pub struct ProjectSQLResultBoundary {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub kind: crate::_project::project_sql_plan_results::ProjectSQLResultKind,
    pub predecessor: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub operator: crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c,
    pub inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub outputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub properties: crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage,
}
impl PartialEq for ProjectSQLResultBoundary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLResultBoundary {}
impl std::hash::Hash for ProjectSQLResultBoundary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `ProjectSQLResultPort.key` (Python `object`, matched by identity): a carried export, the
/// stage key an ORDER reads, the computed ORDER BY key the projection holds for it, or a
/// VALUES or SET output field.
#[derive(Clone)]
pub enum ProjectSQLResultPortKey {
    Port(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>),
    Stage(crate::py::ProjectRowFieldOrLetBindingEtc4210bf),
    OrderKey(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
    ValuesField(
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutputField,
        >,
    ),
    SetField(
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutputField,
        >,
    ),
}

/// The `ref` and `port` allocators `build` hands the VALUES and SET body builders.
pub trait ResultAllocator {
    /// `ref(kind)`: the next plan ref of `kind`.
    fn r#ref(
        &mut self,
        kind: crate::_project::project_sql_plan::ProjectSQLPlanRefKind,
    ) -> std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>;
    /// `port(definition, scope, role, position, source, canonical, key, evidence)`.
    fn port(
        &mut self,
        definition: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        scope: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        role: ProjectSQLResultPortRole,
        position: i64,
        source: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        canonical: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
        key: ProjectSQLResultPortKey,
        evidence: crate::py::ProjectRowFieldOrValueType,
    ) -> std::sync::Arc<ProjectSQLResultPort>;
}

/// py: `_project/project_sql_plan_results.py:147`
pub struct ProjectSQLResultPort {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub boundary: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub role: crate::_project::project_sql_plan_results::ProjectSQLResultPortRole,
    pub position: i64,
    pub source: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub canonical: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub key: ProjectSQLResultPortKey,
    pub type_evidence: crate::py::ProjectRowFieldOrValueType,
}
impl PartialEq for ProjectSQLResultPort {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLResultPort {}
impl std::hash::Hash for ProjectSQLResultPort {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:160`
pub struct ProjectSQLDistinct {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub boundary: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source:
        std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectDistinct>,
    pub comparison:
        std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRDistinctComparison>,
    pub fields: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub uniqueness: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectDistinctFullRowUniqueness,
    >,
    pub input_domain: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedRowDomain,
    >,
    pub origin:
        std::sync::Arc<pietto_project_core::_project::project_grain::ProjectDistinctGrainOrigin>,
    pub global_input: bool,
}
impl PartialEq for ProjectSQLDistinct {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLDistinct {}
impl std::hash::Hash for ProjectSQLDistinct {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:173`
pub struct ProjectSQLQuotientField {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub distinct: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub canonical: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>,
    pub input: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub output: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub equivalence: std::sync::Arc<
        pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField,
    >,
}
impl PartialEq for ProjectSQLQuotientField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLQuotientField {}
impl std::hash::Hash for ProjectSQLQuotientField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:184`
pub struct ProjectSQLOrder {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub boundary: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectRelationOrdering,
    >,
    pub items: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLOrder {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLOrder {}
impl std::hash::Hash for ProjectSQLOrder {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:192`
pub struct ProjectSQLOrderItem {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub ordering: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem,
    >,
    pub uses: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub expression: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub value: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub determination:
        Option<pietto_project_core::_project::project_final_outputs::ProjectDistinctOrderProof>,
}
impl ProjectSQLOrderItem {
    /// Whether the item reads a computed key that its relation's projection holds.
    #[must_use]
    pub fn projected(&self) -> bool {
        self.value.kind == crate::_project::project_sql_plan::ProjectSQLPlanRefKind::ResultPort
    }
}
impl PartialEq for ProjectSQLOrderItem {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLOrderItem {}
impl std::hash::Hash for ProjectSQLOrderItem {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:205`
pub struct ProjectSQLOrderExpression {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub item: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub expression: pietto_ast::ast_nodes::Expr,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub operands: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub r#use: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLOrderExpression {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLOrderExpression {}
impl std::hash::Hash for ProjectSQLOrderExpression {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:216`
pub struct ProjectSQLOrderUse {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub item: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput,
    >,
    pub scope: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub requirement: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLOrderUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLOrderUse {}
impl std::hash::Hash for ProjectSQLOrderUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:227`
pub struct ProjectSQLHiddenOrderRequirement {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub item: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub scope: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem>,
    pub proof: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult>,
    pub properties: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    pub determinants: Vec<(std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass>, Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>)>,
    pub requested: Vec<std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass>>,
    pub input_images: Vec<(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput>, std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>)>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
}
impl PartialEq for ProjectSQLHiddenOrderRequirement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLHiddenOrderRequirement {}
impl std::hash::Hash for ProjectSQLHiddenOrderRequirement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:246`
pub struct ProjectSQLResultLimit {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub boundary: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: crate::py::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>,
    pub operand: pietto_semantic::py::LiteralExprOrParameterRefExpr,
    /// None for a header parameter (`parameter`).
    pub value: Option<i64>,
    pub row_count_upper_bound: i64,
    pub maximum: i64,
    pub parameter:
        Option<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLCountRead>>,
}
impl PartialEq for ProjectSQLResultLimit {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLResultLimit {}
impl ProjectSQLResultLimit {
    /// The LIMIT's literal, None for a header parameter.
    pub fn literal(&self) -> Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LiteralExpr>> {
        use pietto_semantic::py::LiteralExprOrParameterRefExpr as Operand;
        match self.operand {
            Operand::LiteralExpr(literal) => Some(literal),
            Operand::ParameterRefExpr(_) => None,
        }
    }
}
impl std::hash::Hash for ProjectSQLResultLimit {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:258`
pub struct ProjectSQLResultExport {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub canonical: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>,
    pub port: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLResultExport {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLResultExport {}
impl std::hash::Hash for ProjectSQLResultExport {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_results.py:265`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Witness {
    ProjectSQLResultBoundary(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultBoundary>,
    ),
    ProjectSQLResultPort(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultPort>,
    ),
    ProjectSQLDistinct(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLDistinct>,
    ),
    ProjectSQLQuotientField(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLQuotientField>,
    ),
    ProjectSQLOrder(std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrder>),
    ProjectSQLOrderItem(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrderItem>,
    ),
    ProjectSQLOrderExpression(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrderExpression>,
    ),
    ProjectSQLOrderUse(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrderUse>,
    ),
    ProjectSQLHiddenOrderRequirement(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLHiddenOrderRequirement>,
    ),
    ProjectSQLResultLimit(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultLimit>,
    ),
    ProjectSQLResultExport(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultExport>,
    ),
}

/// py: `_project/project_sql_plan_results.py:280`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLResultDemandKind {
    /// `BOUNDARY`
    Boundary,
    /// `PORT`
    Port,
    /// `DISTINCT`
    Distinct,
    /// `COMPARISON`
    Comparison,
    /// `ORDER`
    Order,
    /// `ORDER_ITEM`
    OrderItem,
    /// `EXPRESSION`
    Expression,
    /// `USE`
    Use,
    /// `HIDDEN`
    Hidden,
    /// `LIMIT`
    Limit,
    /// `EXPORT`
    Export,
}
impl ProjectSQLResultDemandKind {
    pub const ALL: &'static [Self] = &[
        Self::Boundary,
        Self::Port,
        Self::Distinct,
        Self::Comparison,
        Self::Order,
        Self::OrderItem,
        Self::Expression,
        Self::Use,
        Self::Hidden,
        Self::Limit,
        Self::Export,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Boundary => "result_scope_and_membership",
            Self::Port => "result_value_representation",
            Self::Distinct => "visible_row_quotient",
            Self::Comparison => "field_equivalence_nulls_and_type_sources",
            Self::Order => "relation_order_scope",
            Self::OrderItem => "order_direction_nulls_and_ties",
            Self::Expression => "order_expression_type_and_operands",
            Self::Use => "order_value_use",
            Self::Hidden => "pending_strict_fd_order_realization",
            Self::Limit => "static_row_count_upper_bound",
            Self::Export => "canonical_result_image",
        }
    }
}
impl PartialOrd for ProjectSQLResultDemandKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLResultDemandKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_results.py:295`
pub struct ProjectSQLResultDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_results::ProjectSQLResultDemandKind,
    pub witness: crate::_project::project_sql_plan_results::Witness,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLResultDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLResultDemand {}
impl std::hash::Hash for ProjectSQLResultDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `order_index(completed)`: each ORDER fact by `id(fact.entry)`.
pub type OrderIndex = std::collections::HashMap<
    usize,
    std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::ProjectCompletedOrderFacts,
    >,
>;

/// py: `_project/project_sql_plan_results.py:303`
pub fn order_index(
    completed: &pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
) -> Result<OrderIndex, crate::_project::project_sql_plan::Raised> {
    use pietto_project_core::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutput as U;
    use pietto_qbir::py::PyId;
    let mut indexed = OrderIndex::new();
    for fact in &completed.roots.order_facts {
        let id = match &fact.entry {
            U::ProjectExistingEffectiveOutput(e) => e.py_id(),
            U::ProjectCompletedEffectiveOutput(e) => e.py_id(),
        };
        if indexed.insert(id, fact.clone()).is_some() {
            return Err(crate::_project::project_sql_plan::Raised::value_error(
                "ORDER preparation must have one exact result owner",
            ));
        }
    }
    Ok(indexed)
}

/// py: `_project/project_sql_plan_results.py:312`
/// (`fact.entry is entry.semantic_entry` holds by the identity key.)
pub fn ordering(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    indexed: &OrderIndex,
) -> Option<pietto_project_core::_project::project_final_outputs::ProjectRelationOrderingResult> {
    indexed
        .get(&entry.semantic_entry_id())
        .map(|fact| fact.ordering.clone())
}

/// py: `_project/project_sql_plan_results.py:321`
pub fn distinct(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> Option<std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectDistinct>> {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    match entry {
        E::ProjectIRCompletedQueryBlockOutput(e) => e.semantic_entry.row_domain.distinct.clone(),
        _ => None,
    }
}

/// py: `_project/project_sql_plan_results.py:330`
pub fn order_types(
    item: &pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem,
) -> indexmap::IndexMap<
    pietto_ast::ast_nodes::Expr,
    std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
> {
    use pietto_project_core::_project::project_final_outputs::ProjectRelationOrderSource as O;
    match &item.source {
        O::ProjectNoJoinScalarExpression(source) => source.value_types.clone(),
        O::ProjectConcreteJoinedNamespaceExpression(source) => source.value_types.clone(),
        _ => indexmap::IndexMap::from([(item.expression, item.value_type.clone())]),
    }
}

/// Match one authored computed ORDER key to one visible projection value. `Err` is the raised
/// `ValueError` for an expression outside `_KNOWN_EXPRESSIONS`: a projection may hold one,
/// such as `any(...)`, so every caller refuses instead of unwinding.
pub fn _same_order_expression(
    ast: &pietto_ast::ast_nodes::Ast,
    left: pietto_ast::ast_nodes::Expr,
    right: pietto_ast::ast_nodes::Expr,
) -> Result<bool, &'static str> {
    use pietto_ast::ast_nodes::Expr as X;
    let known = |e: &X| {
        matches!(
            e,
            X::LiteralExpr(_)
                | X::ParameterRefExpr(_)
                | X::NameExpr(_)
                | X::DottedNameExpr(_)
                | X::CallExpr(_)
                | X::UnaryExpr(_)
                | X::ConditionalExpr(_)
                | X::MembershipExpr(_)
                | X::RelationExistsExpr(_)
                | X::RelationScalarExpr(_)
                | X::RelationMembershipExpr(_)
                | X::CastExpr(_)
                | X::BinaryExpr(_)
                | X::ComparisonExpr(_)
                | X::BetweenExpr(_)
                | X::IsNullExpr(_)
                | X::WindowExpr(_)
        )
    };
    if !known(&left) || !known(&right) {
        return Err("Unknown ORDER expression");
    }
    let same = |a: X, b: X| _same_order_expression(ast, a, b);
    let all = |a: &[X], b: &[X]| -> Result<bool, &'static str> {
        if a.len() != b.len() {
            return Ok(false);
        }
        for (a, b) in a.iter().zip(b) {
            if !same(*a, *b)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    Ok(match (left, right) {
        (X::NameExpr(l), X::NameExpr(r)) => ast.get(l).name == ast.get(r).name,
        (X::DottedNameExpr(l), X::DottedNameExpr(r)) => ast.get(l).parts == ast.get(r).parts,
        (X::LiteralExpr(l), X::LiteralExpr(r)) => {
            use pietto_ast::ast_nodes::LiteralValue as V;
            // `type(l.value) is type(r.value) and l.value == r.value`.
            match (&ast.get(l).value, &ast.get(r).value) {
                (V::None, V::None) => true,
                (V::Bool(a), V::Bool(b)) => a == b,
                (V::Int(a), V::Int(b)) => a == b,
                (V::Str(a), V::Str(b)) => a == b,
                (V::Date(a), V::Date(b)) => a == b,
                (V::DateTime(a), V::DateTime(b)) => a == b,
                (V::Decimal(a), V::Decimal(b)) => a.as_tuple() == b.as_tuple(),
                (V::Float(a), V::Float(b)) => a == b,
                _ => false,
            }
        }
        (X::ParameterRefExpr(l), X::ParameterRefExpr(r)) => {
            // Matching only: one header parameter is one value, never a new use.
            let (l, r) = (ast.get(l), ast.get(r));
            l.name == r.name && l.ordinal == r.ordinal
        }
        (X::UnaryExpr(l), X::UnaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.operand, r.operand)?
        }
        (X::BinaryExpr(l), X::BinaryExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (X::ComparisonExpr(l), X::ComparisonExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.operator == r.operator && same(l.left, r.left)? && same(l.right, r.right)?
        }
        (X::IsNullExpr(l), X::IsNullExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)?
        }
        (X::BetweenExpr(l), X::BetweenExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.value, r.value)? && same(l.lower, r.lower)? && same(l.upper, r.upper)?
        }
        (X::CallExpr(l), X::CallExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            let callee = |c: pietto_ast::ast_nodes::NameOrDotted| match c {
                pietto_ast::ast_nodes::NameOrDotted::NameExpr(i) => X::NameExpr(i),
                pietto_ast::ast_nodes::NameOrDotted::DottedNameExpr(i) => X::DottedNameExpr(i),
            };
            same(callee(l.callee), callee(r.callee))? && all(&l.arguments, &r.arguments)?
        }
        (X::ConditionalExpr(l), X::ConditionalExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            same(l.when_true, r.when_true)?
                && same(l.condition, r.condition)?
                && same(l.when_false, r.when_false)?
        }
        (X::MembershipExpr(l), X::MembershipExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.negated == r.negated && same(l.value, r.value)? && all(&l.options, &r.options)?
        }
        (X::CastExpr(l), X::CastExpr(r)) => {
            let (l, r) = (ast.get(l), ast.get(r));
            l.target == r.target && same(l.value, r.value)?
        }
        _ => false,
    })
}

/// Where ORDER BY reads a computed key or the SELECT output that a key names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPlace {
    /// The SELECT item at this position, which the key names or repeats.
    Selected(usize),
    /// The relation's projection computes the key as a hidden value, like a SELECT item.
    Projected,
}

/// The place of an ORDER BY key that its projection holds; None for the name of an input, which
/// reads the port it names, and for a computed key that SELECT DISTINCT does not select, which
/// has no value once the rows are merged.
pub fn key_place(
    ast: &pietto_ast::ast_nodes::Ast,
    item: &pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem,
    distinct: bool,
) -> Option<KeyPlace> {
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::project_final_outputs::ProjectRelationOrderSource as O;
    use pietto_project_core::py::TableDefOrQueryDef as R;
    if let O::ProjectModuleSelectFact(output) = &item.source {
        return usize::try_from(output.selected_output_ordinal)
            .ok()
            .map(KeyPlace::Selected);
    }
    if !matches!(
        item.source,
        O::ProjectNoJoinScalarExpression(_) | O::ProjectConcreteJoinedNamespaceExpression(_)
    ) || matches!(item.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
    {
        return None;
    }
    let selected = match crate::_project::project_sql_plan_windows::relation_definition(
        &item.owner.definition,
    )? {
        R::TableDef(id) => &ast.get(id).select_items,
        R::QueryDef(id) => &ast.get(id).select_items,
    };
    // A SELECT item outside the kinds a key holds, such as `any(...)`, is no key.
    selected
        .iter()
        .position(|selected| {
            _same_order_expression(ast, ast.get(*selected).expression, item.expression) == Ok(true)
        })
        .map(KeyPlace::Selected)
        .or((!distinct).then_some(KeyPlace::Projected))
}

/// What a projected key's site reads: its row evidence and references, or its joined evidence.
pub enum KeyEvidence {
    Row(
        crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
        Vec<std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
    ),
    Joined(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>),
}

/// The relation's projected keys, each with its position in ORDER BY.
pub fn projected_keys(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    orderings: &OrderIndex,
) -> Result<
    Vec<(
        usize,
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem,
        >,
        KeyEvidence,
    )>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan::Raised;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLOrdinaryEvidence, ProjectSQLScalarEvidence,
    };
    use pietto_project_core::_project::project_final_outputs::{
        ProjectRelationOrderSource as O, ProjectRelationOrderingResult as Ordering,
    };
    use pietto_project_core::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b as Resolution;
    let Some(Ordering::ProjectRelationOrdering(order)) = ordering(entry, orderings) else {
        return Ok(Vec::new());
    };
    let lost = || Raised::value_error("A computed ORDER BY key lost its exact evidence");
    let distinct = distinct(entry).is_some();
    let mut keys = Vec::new();
    for (index, item) in order.items.iter().enumerate() {
        if key_place(ast, item, distinct) != Some(KeyPlace::Projected) {
            continue;
        }
        let evidence = match &item.source {
            O::ProjectNoJoinScalarExpression(source) => KeyEvidence::Row(
                ProjectSQLScalarEvidence::ProjectSQLOrdinaryEvidence(
                    ProjectSQLOrdinaryEvidence::ProjectNoJoinScalarExpression(source.clone()),
                ),
                order
                    .inputs
                    .as_ref()
                    .and_then(|inputs| inputs.get(index))
                    .ok_or_else(lost)?
                    .iter()
                    .map(|input| match &input.resolution {
                        Resolution::ProjectModuleExpressionReferenceFact(fact) => Ok(fact.clone()),
                        _ => Err(lost()),
                    })
                    .collect::<Result<_, _>>()?,
            ),
            O::ProjectConcreteJoinedNamespaceExpression(source) => {
                KeyEvidence::Joined(source.clone())
            }
            _ => return Err(lost()),
        };
        keys.push((index, item.clone(), evidence));
    }
    Ok(keys)
}

/// The value of each projected key: the root of its site's expression.
pub fn projected_key_values(
    plan: &crate::_project::project_sql_plan::ProjectSQLPlan,
) -> std::collections::HashMap<
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>,
    std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
> {
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLExpressionRole as Role, ProjectSQLSite as S,
    };
    use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as Occurrence;
    let mut values = std::collections::HashMap::new();
    for expression in &plan.expressions {
        let site = expression.site();
        let (role, occurrence) = match &site {
            S::ProjectSQLExpressionSite(s) => (s.role, &s.occurrence),
            S::ProjectSQLJoinedSite(s) => (s.role, &s.occurrence),
            _ => continue,
        };
        if let (Role::Order, Occurrence::OrderItem(item)) = (role, occurrence) {
            values
                .entry(*item)
                .or_insert_with(|| expression.r#ref().clone());
        }
    }
    values
}

/// py: `_project/project_sql_plan_results.py:340`
/// `None` is a retained target no stage key is (Python's identity lookups of it miss).
pub fn order_key(
    r#use: &pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput,
    aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
) -> Result<
    Option<crate::_project::project_sql_plan_windows::StageKey>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan_aggregation::{Output, ResultKey, composition_fact};
    use crate::_project::project_sql_plan_windows::{
        Selected, StageKey as K, group_target, joined_target, selected_source,
    };
    use pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget as T;
    let key = match &r#use.target {
        T::JoinedWindowInput(target) => {
            if let Some(output) = &target.stage_output
                && composition_fact(&Output::ProjectJoinedStageOutputOccurrence(output.clone()))
                    .is_some()
            {
                return Ok(Some(K::ResultKey(ResultKey::SelectItem(output.item))));
            }
            return joined_target(target).map(Some);
        }
        T::WindowOutput(fact) => {
            return Ok(Some(K::Source(selected_source(
                &Selected::ProjectModuleWindowOutputFact(fact.clone()),
            ))));
        }
        T::SelectedWindow(binding) => {
            return Ok(Some(K::Source(selected_source(
                &Selected::ProjectSelectedWindowResultBinding(binding.clone()),
            ))));
        }
        T::RowField(field) => K::ProjectRowField(field.clone()),
        T::LetBinding(binding) => K::LetBinding(*binding),
        T::SelectItem(item) => K::ResultKey(ResultKey::SelectItem(*item)),
        T::EnvironmentField(field) => K::ProjectScalarEnvironmentField(field.clone()),
        T::LetOccurrence(occurrence) => K::ProjectJoinedLetOccurrence(occurrence.clone()),
        _ => return Ok(None),
    };
    Ok(Some(group_target(key, aggregate)))
}

/// `left is right` over stage keys.
pub fn same_stage_key(
    left: &crate::_project::project_sql_plan_windows::StageKey,
    right: &crate::_project::project_sql_plan_windows::StageKey,
) -> bool {
    use crate::_project::project_sql_plan_aggregation::{GroupKey as G, ResultKey as R};
    use crate::_project::project_sql_plan_windows::{Source as W, StageKey as K};
    use std::sync::Arc;
    match (left, right) {
        (K::ProjectRowField(a), K::ProjectRowField(b)) => Arc::ptr_eq(a, b),
        (K::LetBinding(a), K::LetBinding(b)) => a == b,
        (K::ProjectScalarEnvironmentField(a), K::ProjectScalarEnvironmentField(b)) => {
            Arc::ptr_eq(a, b)
        }
        (K::ProjectJoinedLetOccurrence(a), K::ProjectJoinedLetOccurrence(b)) => Arc::ptr_eq(a, b),
        (K::ResultKey(R::SelectItem(a)), K::ResultKey(R::SelectItem(b))) => a == b,
        (K::ResultKey(R::CallExpr(a)), K::ResultKey(R::CallExpr(b))) => a == b,
        (K::ResultKey(R::GroupKey(a)), K::ResultKey(R::GroupKey(b))) => match (a, b) {
            (G::ProjectGroupKeyFact(a), G::ProjectGroupKeyFact(b)) => Arc::ptr_eq(a, b),
            (G::ProjectComputedGroupKeyFact(a), G::ProjectComputedGroupKeyFact(b)) => {
                Arc::ptr_eq(a, b)
            }
            (G::ProjectJoinedGroupKeyOccurrence(a), G::ProjectJoinedGroupKeyOccurrence(b)) => {
                Arc::ptr_eq(a, b)
            }
            (
                G::ProjectJoinedComputedGroupKeyOccurrence(a),
                G::ProjectJoinedComputedGroupKeyOccurrence(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        },
        (K::Source(a), K::Source(b)) => match (a, b) {
            (W::ProjectModuleWindowOutputFact(a), W::ProjectModuleWindowOutputFact(b)) => {
                Arc::ptr_eq(a, b)
            }
            (W::ProjectConcreteWindowComputation(a), W::ProjectConcreteWindowComputation(b)) => {
                Arc::ptr_eq(a, b)
            }
            (
                W::ProjectNoJoinHiddenWindowComputation(a),
                W::ProjectNoJoinHiddenWindowComputation(b),
            ) => Arc::ptr_eq(a, b),
            _ => false,
        },
        _ => false,
    }
}

/// py: `_project/project_sql_plan_results.py:360`
pub fn composition_order(
    r#use: &pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput,
    aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
) -> Result<bool, crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan_aggregation::composition_fact;
    use crate::_project::project_sql_plan_windows::StageKey as K;
    let Some(aggregate) = aggregate else {
        return Ok(false);
    };
    let key = order_key(r#use, Some(aggregate))?;
    crate::_project::project_sql_plan::strict_zip(&[
        aggregate.outputs.len(),
        aggregate.output_keys.len(),
    ])?;
    Ok(aggregate
        .outputs
        .iter()
        .zip(&aggregate.output_keys)
        .any(|(output, output_key)| {
            key.as_ref()
                .is_some_and(|key| same_stage_key(key, &K::ResultKey(output_key.clone())))
                && composition_fact(output).is_some()
        }))
}

/// py: `_project/project_sql_plan_results.py:372`
/// Read retained SELECT references; a computed result exposes no free inputs.
pub fn selected_targets(
    ast: &pietto_ast::ast_nodes::Ast,
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> Result<
    Vec<Vec<pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget>>,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan::Raised;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Rows;
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as AnyFact;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectCompletedOutputSource as O, ProjectRetainedTarget as T,
    };
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    let rows = crate::_project::project_sql_plan_expressions::row_authority(ast, completed, entry)?;
    let E::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        let Some(Rows::ProjectSQLRowAuthority(rows)) = rows else {
            return Ok(Vec::new());
        };
        return Ok(rows
            .selections
            .iter()
            .map(|selection| match selection.aggregate_result_fact {
                Some(AnyFact::ProjectAggregateCompositionResultFact(_)) => {
                    vec![T::SelectItem(selection.item)]
                }
                _ => Vec::new(),
            })
            .collect());
    };
    let name = |expression: Expr| matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_));
    let index_error = || Raised::new("IndexError", "tuple index out of range");
    let mut result = Vec::new();
    for (position, field) in entry.semantic_entry.fields.iter().enumerate() {
        result.push(match &field.source {
            O::ProjectConcreteJoinedNamespaceExpression(source) => {
                if name(source.expression) {
                    source
                        .resolutions
                        .iter()
                        .map(|r| match r {
                            J::ProjectJoinedLetReferenceResolution(r) => {
                                T::LetValue(r.target.clone())
                            }
                            J::ProjectScalarReferenceResolution(r) => {
                                r.target.clone().map_or(T::None, T::EnvironmentField)
                            }
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            }
            O::ProjectNoJoinScalarExpression(source) => match &rows {
                Some(Rows::ProjectSQLRowAuthority(rows)) if name(source.expression) => {
                    let mut targets = Vec::new();
                    for r in rows
                        .selected_references
                        .get(position)
                        .ok_or_else(index_error)?
                    {
                        targets.push(match &r.input_field {
                            Some(field) => T::RowField(field.clone()),
                            None => T::Expression(
                                ast.get(*r.let_candidates.first().ok_or_else(index_error)?)
                                    .expression,
                            ),
                        });
                    }
                    targets
                }
                _ => Vec::new(),
            },
            O::ProjectNoJoinGroupedOutput(source) => vec![T::SelectItem(source.select_fact.item)],
            O::ProjectJoinedStageOutputOccurrence(source) => vec![T::StageOutput(source.clone())],
            O::ProjectSelectedWindowResultBinding(source) => {
                vec![T::SelectedWindow(source.clone())]
            }
            O::ProjectModuleWindowOutputFact(source) => vec![T::WindowOutput(source.clone())],
            O::ProjectModuleCollectReadFact(source) => vec![T::CollectRead(source.clone())],
            O::ProjectModuleNestedCarryFact(source) => vec![T::NestedCarry(source.clone())],
        });
    }
    Ok(result)
}

/// py: `_project/project_sql_plan_results.py:417`
pub fn proof_properties(
    value: &std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectDistinct>,
) -> Option<
    std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
>{
    use pietto_project_core::_project::project_final_outputs::{
        ProjectConcreteEffectiveOutputEntry as U, ProjectFinalOutputRoot as Root,
    };
    match &value.root {
        Root::ProjectConcreteJoinedQualify(root) => Some(
            root.window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .property_bridge
                .relational(),
        ),
        Root::ProjectConcreteNoJoinReplay(root) => match &root.upstream_entry {
            U::ProjectExistingEffectiveOutput(upstream) => Some(upstream.properties.clone()),
            _ => None,
        },
    }
}

/// One value class of a result's original properties.
pub type ValueClassRef = std::sync::Arc<
    pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass,
>;

/// `class_target_index(properties)`: `(by_field, by_position)`, each value's classes in first-seen order.
pub type ClassTargetIndex = (
    std::collections::HashMap<usize, indexmap::IndexMap<usize, ValueClassRef>>,
    std::collections::HashMap<i64, indexmap::IndexMap<usize, ValueClassRef>>,
);

/// py: `_project/project_sql_plan_results.py:428`
/// Index exact original value-class images, without compiling or solving FDs.
pub fn class_target_index(
    properties: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
) -> ClassTargetIndex {
    use pietto_qbir::py::PyId;
    let (mut by_field, mut by_position) = ClassTargetIndex::default();
    for group in &properties.value_classes {
        for member in &group.members {
            by_field
                .entry(member.evidence.py_id())
                .or_insert_with(indexmap::IndexMap::new)
                .insert(group.py_id(), group.clone());
            by_position
                .entry(member.field_position)
                .or_insert_with(indexmap::IndexMap::new)
                .insert(group.py_id(), group.clone());
        }
    }
    (by_field, by_position)
}

/// py: `_project/project_sql_plan_results.py:438`
pub fn class_targets(
    indexes: &ClassTargetIndex,
    targets: &[pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget],
) -> Vec<Option<ValueClassRef>> {
    use pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget as T;
    use pietto_qbir::py::PyId;
    let (by_field, by_position) = indexes;
    targets
        .iter()
        .map(|target| {
            // Only a row field's id can key `by_field`; any other target matches nothing.
            let groups = match target {
                T::EnvironmentField(field) => by_position.get(&field.position),
                T::RowField(field) => by_field.get(&field.py_id()),
                _ => None,
            };
            match groups {
                Some(groups) if groups.len() == 1 => groups.values().next().cloned(),
                _ => None,
            }
        })
        .collect()
}

/// py: `_project/project_sql_plan_results.py:456`
pub fn result_properties(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    operator: &crate::_project::project_sql_plan_windows::IrOperator,
) -> Result<
    crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan_windows::IrOperator as Op;
    use crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage as R;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    use std::sync::Arc;
    let values = match entry {
        E::ProjectIRCompletedQueryBlockOutput(e) => &e.row_properties,
        E::ProjectIRReboundExistingOutput(e) => &e.row_properties,
        E::ProjectIRReusedEffectiveOutput(e) => {
            return Ok(R::ProjectIRPropertyStage(
                e.semantic_entry.fragment.property_stage.clone(),
            ));
        }
        // shortcut: Python's AttributeError names the class; nothing reads the message.
        E::ProjectIRCompletedSetOperationOutput(_) | E::ProjectIRCompletedValuesOutput(_) => {
            return Err(crate::_project::project_sql_plan::Raised::new(
                "AttributeError",
                "fragment",
            ));
        }
    };
    let node = match operator {
        Op::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
        Op::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
    };
    let matches: Vec<_> = values
        .iter()
        .filter(|p| Arc::ptr_eq(&p.relational.output.occurrence().producer, node))
        .collect();
    let [only] = matches[..] else {
        return Err(crate::_project::project_sql_plan::Raised::value_error(
            "Result boundary lost its original operator properties",
        ));
    };
    Ok(R::ProjectIRQueryBlockResultProperties(only.clone()))
}

/// The ORDER BY clause or item `unready_site` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnreadySite {
    OrderByClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>),
    OrderItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
}

/// py: `_project/project_sql_plan_results.py:469`
/// The ORDER BY item whose key SQL cannot yet order by, the whole clause
/// when the ordering itself is unavailable, or None when it is ready.
pub fn unready_site(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    indexed: &OrderIndex,
) -> Result<Option<UnreadySite>, crate::_project::project_sql_plan::Raised> {
    use crate::_project::project_sql_plan::Raised;
    use pietto_ast::ast_nodes::{Expr, NodeKind as N};
    use pietto_project_core::_project::project_final_outputs::{
        ProjectRelationOrderSource as S, ProjectRelationOrderingResult as R,
    };
    use pietto_semantic::semantic::model::ValueTypeKind;
    let owner = crate::_project::project_sql_plan::entry_owner(entry);
    let raw = pietto_project_core::_project::module_catalog::occ_def_raw(&owner.definition);
    if !_KNOWN_DEFINITIONS.contains(&ast.kind(raw)) {
        return Err(Raised::value_error("Unknown result definition"));
    }
    let order = ordering(entry, indexed);
    let clause =
        match crate::_project::project_sql_plan_windows::relation_definition(&owner.definition) {
            Some(pietto_project_core::py::TableDefOrQueryDef::TableDef(id)) => {
                ast.get(id).order_by_clause
            }
            Some(pietto_project_core::py::TableDefOrQueryDef::QueryDef(id)) => {
                ast.get(id).order_by_clause
            }
            // shortcut: Python's AttributeError names the class; nothing reads the message.
            None => return Err(Raised::new("AttributeError", "order_by_clause")),
        };
    let Some(clause) = clause else {
        return Ok(None);
    };
    let order = match &order {
        Some(R::ProjectRelationOrdering(order)) => order,
        _ => return Ok(Some(UnreadySite::OrderByClause(clause))),
    };
    let Some(inputs) = order
        .inputs
        .as_ref()
        .filter(|inputs| inputs.len() == order.items.len())
    else {
        return Ok(Some(UnreadySite::OrderByClause(clause)));
    };
    const SUPPORTED: &[N] = &[
        N::NameExpr,
        N::DottedNameExpr,
        N::LiteralExpr,
        N::ParameterRefExpr,
        N::UnaryExpr,
        N::BinaryExpr,
        N::ComparisonExpr,
        N::BetweenExpr,
        N::IsNullExpr,
        N::CallExpr,
        N::ConditionalExpr,
        N::MembershipExpr,
        N::CastExpr,
    ];
    for (item, uses) in order.items.iter().zip(inputs) {
        if !_KNOWN_EXPRESSIONS.contains(&item.expression.kind()) {
            return Err(Raised::value_error("Unknown result order expression"));
        }
        let expected: Vec<Expr> = match &item.source {
            S::ProjectNoJoinScalarExpression(_)
            | S::ProjectConcreteJoinedNamespaceExpression(_) => {
                crate::_project::project_sql_plan_expressions::scalar_nodes(
                    ast,
                    item.expression,
                    &[],
                    &|_| false,
                )?
                .into_iter()
                .filter(|node| matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
                .collect()
            }
            _ => vec![item.expression],
        };
        if uses.len() != expected.len()
            || uses.iter().zip(&expected).any(|(u, e)| u.expression != *e)
        {
            return Ok(Some(UnreadySite::OrderItem(item.item)));
        }
        let leaves: Vec<Expr> = uses.iter().map(|u| u.expression).collect();
        let nodes = crate::_project::project_sql_plan_expressions::scalar_nodes(
            ast,
            item.expression,
            &leaves,
            &|_| false,
        )?;
        let types = order_types(item);
        // A part of unknown type, such as the null literal in
        // `null is null`, has no target comparison to write (PIE-B1003).
        if nodes.iter().any(|node| {
            !SUPPORTED.contains(&node.kind())
                || types
                    .get(node)
                    .is_none_or(|t| t.kind != ValueTypeKind::Known)
        }) {
            return Ok(Some(UnreadySite::OrderItem(item.item)));
        }
        if uses.iter().any(|u| {
            matches!(
                u.target,
                pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget::None
            )
        }) {
            return Ok(Some(UnreadySite::OrderItem(item.item)));
        }
    }
    if let Some(quotient) = distinct(entry) {
        // A typed proof is always a 2- or 3-tuple; only its item can differ.
        if quotient.order_proofs.len() != order.items.len()
            || quotient
                .order_proofs
                .iter()
                .zip(&order.items)
                .any(|(proof, item)| !std::sync::Arc::ptr_eq(proof.item(), item))
        {
            return Ok(Some(UnreadySite::OrderByClause(clause)));
        }
    }
    Ok(None)
}

/// `origin_context(plan)`: the five lookup tables of `origin_parts`.
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
pub struct ResultOriginContext {
    pub definitions: std::collections::HashMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    >,
    pub boundaries: std::collections::HashMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<ProjectSQLResultBoundary>,
    >,
    pub distincts: std::collections::HashMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<ProjectSQLDistinct>,
    >,
    pub orders: std::collections::HashMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<ProjectSQLOrder>,
    >,
    pub items: std::collections::HashMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<ProjectSQLOrderItem>,
    >,
}

/// py: `_project/project_sql_plan_results.py:550`
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
pub fn origin_context(
    plan: &crate::_project::project_sql_plan::ProjectSQLPlan,
) -> ResultOriginContext {
    ResultOriginContext {
        definitions: plan
            .bindings
            .definitions
            .iter()
            .map(|d| {
                (
                    d.r#ref.clone(),
                    crate::_project::project_sql_plan::entry_owner(&d.entry),
                )
            })
            .collect(),
        boundaries: plan
            .result_boundaries
            .iter()
            .map(|b| (b.r#ref.clone(), b.clone()))
            .collect(),
        distincts: plan
            .distincts
            .iter()
            .map(|d| (d.r#ref.clone(), d.clone()))
            .collect(),
        orders: plan
            .orders
            .iter()
            .map(|o| (o.r#ref.clone(), o.clone()))
            .collect(),
        items: plan
            .order_items
            .iter()
            .map(|i| (i.r#ref.clone(), i.clone()))
            .collect(),
    }
}

/// py: `_project/project_sql_plan_results.py:560`
/// Canonical source/result identities map to their actual available ports;
/// an Unnest's element ports are their own (U1).
#[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
pub fn terminal_index(
    plan: &crate::_project::project_sql_plan::ProjectSQLPlan,
) -> Result<
    indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        crate::py::ProjectSQLPortOrProjectSQLResultPort,
    >,
    crate::_project::project_sql_plan::Raised,
> {
    use crate::py::ProjectSQLPortOrProjectSQLResultPort as T;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    let ports: std::collections::HashMap<_, _> = plan
        .result_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p.clone()))
        .collect();
    let mut terminals: indexmap::IndexMap<_, _> = plan
        .source_ports
        .iter()
        .map(|p| (p.r#ref.clone(), T::ProjectSQLPort(p.clone())))
        .collect();
    for definition in &plan.bindings.definitions {
        let owner = crate::_project::project_sql_plan::entry_owner(&definition.entry);
        if matches!(owner.definition, D::UnnestRelationDef(_)) {
            for port in &definition.exports {
                terminals.insert(port.r#ref.clone(), T::ProjectSQLPort(port.clone()));
            }
        }
    }
    for image in &plan.result_exports {
        let port = match ports.get(&image.port) {
            Some(port) if !terminals.contains_key(&image.canonical.r#ref) => port,
            _ => {
                return Err(crate::_project::project_sql_plan::Raised::value_error(
                    "Terminal exports must have one exact value image",
                ));
            }
        };
        terminals.insert(
            image.canonical.r#ref.clone(),
            T::ProjectSQLResultPort(port.clone()),
        );
    }
    Ok(terminals)
}

/// py: `_project/project_sql_plan_results.py:578`
/// Pure role/link interpretation, shared with the independent inventory check.
pub fn origin_parts(
    witness: &Witness,
    context: &ResultOriginContext,
) -> Result<
    (
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        pietto_ast::ast_nodes::NodeId,
        Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
        ProjectSQLResultDemandKind,
        crate::_project::project_sql_plan::ProjectSQLOriginProvenance,
    ),
    crate::_project::project_sql_plan::Raised,
> {
    use crate::_project::project_sql_plan::{
        ProjectSQLOriginProvenance as P, Raised, owner_definition,
    };
    use ProjectSQLResultDemandKind as D;
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as S;
    #[allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity)
    fn get<'a, V>(
        map: &'a std::collections::HashMap<
            std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
            V,
        >,
        key: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    ) -> Result<&'a V, Raised> {
        map.get(key).ok_or_else(|| Raised::new("KeyError", ""))
    }
    let cause_of = |definition| -> Result<_, Raised> {
        Ok(owner_definition(get(&context.definitions, definition)?))
    };
    Ok(match witness {
        Witness::ProjectSQLResultBoundary(w) => {
            let mut links = vec![w.predecessor.clone()];
            links.extend(w.inputs.iter().cloned());
            links.extend(w.outputs.iter().cloned());
            (
                w.definition.clone(),
                cause_of(&w.definition)?,
                links,
                D::Boundary,
                P::GeneratedStructure,
            )
        }
        Witness::ProjectSQLResultPort(w) => (
            w.definition.clone(),
            cause_of(&w.definition)?,
            vec![w.boundary.clone(), w.source.clone()],
            D::Port,
            P::Value,
        ),
        Witness::ProjectSQLResultExport(w) => (
            w.definition.clone(),
            cause_of(&w.definition)?,
            vec![w.canonical.r#ref.clone(), w.port.clone()],
            D::Export,
            P::Value,
        ),
        Witness::ProjectSQLQuotientField(w) => {
            let parent = get(&context.distincts, &w.distinct)?;
            let boundary = get(&context.boundaries, &parent.boundary)?;
            let S::ProjectCompletedOutputField(selected) = &w.equivalence.selected else {
                return Err(Raised::value_error(
                    "Quotient origin requires an original visible selection",
                ));
            };
            (
                boundary.definition.clone(),
                selected.item.raw(),
                vec![w.distinct.clone(), w.input.clone(), w.output.clone()],
                D::Comparison,
                P::TypeProof,
            )
        }
        Witness::ProjectSQLDistinct(w) => {
            let boundary = get(&context.boundaries, &w.boundary)?;
            let mut links = vec![w.boundary.clone()];
            links.extend(w.fields.iter().cloned());
            (
                boundary.definition.clone(),
                w.source.clause.raw(),
                links,
                D::Distinct,
                P::Membership,
            )
        }
        Witness::ProjectSQLResultLimit(w) => {
            let boundary = get(&context.boundaries, &w.boundary)?;
            (
                boundary.definition.clone(),
                w.clause.raw(),
                vec![w.boundary.clone()],
                D::Limit,
                P::Membership,
            )
        }
        Witness::ProjectSQLOrder(w) => {
            let boundary = get(&context.boundaries, &w.boundary)?;
            let mut links = vec![w.boundary.clone()];
            links.extend(w.items.iter().cloned());
            (
                boundary.definition.clone(),
                w.source.clause.raw(),
                links,
                D::Order,
                P::GeneratedStructure,
            )
        }
        Witness::ProjectSQLOrderItem(_)
        | Witness::ProjectSQLOrderExpression(_)
        | Witness::ProjectSQLOrderUse(_)
        | Witness::ProjectSQLHiddenOrderRequirement(_) => {
            let item = match witness {
                Witness::ProjectSQLOrderItem(w) => w,
                Witness::ProjectSQLOrderExpression(w) => get(&context.items, &w.item)?,
                Witness::ProjectSQLOrderUse(w) => get(&context.items, &w.item)?,
                Witness::ProjectSQLHiddenOrderRequirement(w) => get(&context.items, &w.item)?,
                _ => unreachable!(),
            };
            let order = get(&context.orders, &item.ordering)?;
            let definition = get(&context.boundaries, &order.boundary)?
                .definition
                .clone();
            match witness {
                Witness::ProjectSQLOrderItem(w) => {
                    let mut links = vec![w.ordering.clone(), w.expression.clone(), w.value.clone()];
                    links.extend(w.uses.iter().cloned());
                    (
                        definition,
                        w.source.expression.raw(),
                        links,
                        D::OrderItem,
                        P::TypeProof,
                    )
                }
                Witness::ProjectSQLOrderExpression(w) => {
                    let mut links = vec![w.item.clone()];
                    links.extend(w.operands.iter().cloned());
                    links.extend(w.r#use.iter().cloned());
                    (
                        definition,
                        w.expression.raw(),
                        links,
                        D::Expression,
                        P::Value,
                    )
                }
                Witness::ProjectSQLOrderUse(w) => {
                    let mut links = vec![w.item.clone()];
                    links.extend(w.ports.iter().cloned());
                    links.extend(w.requirement.iter().cloned());
                    (
                        definition,
                        w.source.expression.raw(),
                        links,
                        D::Use,
                        P::Value,
                    )
                }
                Witness::ProjectSQLHiddenOrderRequirement(w) => {
                    let mut links = vec![w.item.clone(), w.scope.clone()];
                    links.extend(
                        w.determinants
                            .iter()
                            .flat_map(|(_, ports)| ports.iter().cloned()),
                    );
                    links.extend(w.input_images.iter().map(|(_, port)| port.clone()));
                    (
                        definition,
                        w.source.expression.raw(),
                        links,
                        D::Hidden,
                        P::TypeProof,
                    )
                }
                _ => unreachable!(),
            }
        }
    })
}

/// The collections `build` returns, in Python's dict order.
#[derive(Default)]
pub struct ResultCollections {
    pub result_boundaries: Vec<std::sync::Arc<ProjectSQLResultBoundary>>,
    pub result_ports: Vec<std::sync::Arc<ProjectSQLResultPort>>,
    pub distincts: Vec<std::sync::Arc<ProjectSQLDistinct>>,
    pub quotient_fields: Vec<std::sync::Arc<ProjectSQLQuotientField>>,
    pub orders: Vec<std::sync::Arc<ProjectSQLOrder>>,
    pub order_items: Vec<std::sync::Arc<ProjectSQLOrderItem>>,
    pub order_expressions: Vec<std::sync::Arc<ProjectSQLOrderExpression>>,
    pub order_uses: Vec<std::sync::Arc<ProjectSQLOrderUse>>,
    pub hidden_order_requirements: Vec<std::sync::Arc<ProjectSQLHiddenOrderRequirement>>,
    pub result_limits: Vec<std::sync::Arc<ProjectSQLResultLimit>>,
    pub result_exports: Vec<std::sync::Arc<ProjectSQLResultExport>>,
    pub set_bodies: Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetBody>>,
    pub set_operands:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetOperand>>,
    pub set_inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetInput>>,
    pub set_columns:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetColumn>>,
    pub values_bodies:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_values::ProjectSQLValuesBody>>,
    pub values_columns:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_values::ProjectSQLValuesColumn>>,
}

/// `build`'s `ref` and `port` closures over the plan's ref counters.
struct Allocations<'a> {
    refs: &'a mut crate::_project::project_sql_plan::RefAllocator,
    ports: Vec<std::sync::Arc<ProjectSQLResultPort>>,
}

impl ResultAllocator for Allocations<'_> {
    fn r#ref(
        &mut self,
        kind: crate::_project::project_sql_plan::ProjectSQLPlanRefKind,
    ) -> std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef> {
        self.refs.next(kind)
    }
    fn port(
        &mut self,
        definition: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        scope: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        role: ProjectSQLResultPortRole,
        position: i64,
        source: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        canonical: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
        key: ProjectSQLResultPortKey,
        evidence: crate::py::ProjectRowFieldOrValueType,
    ) -> std::sync::Arc<ProjectSQLResultPort> {
        let value = std::sync::Arc::new(ProjectSQLResultPort {
            r#ref: self
                .refs
                .next(crate::_project::project_sql_plan::ProjectSQLPlanRefKind::ResultPort),
            definition: definition.clone(),
            boundary: scope.clone(),
            role,
            position,
            source: source.clone(),
            canonical,
            key,
            type_evidence: evidence,
        });
        self.ports.push(value.clone());
        value
    }
}

/// py: `_project/project_sql_plan_results.py:704`
/// Allocate the result graph once, after the existing row-stage construction.
pub fn build(
    ast: &pietto_ast::ast_nodes::Ast,
    plan: &crate::_project::project_sql_plan::ProjectSQLPlan,
    refs: &mut crate::_project::project_sql_plan::RefAllocator,
) -> Result<ResultCollections, crate::_project::project_sql_plan::Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan::constructions::hit();
    use crate::_project::project_sql_plan::{
        _operators, ProjectSQLPlanRef, ProjectSQLPlanRefKind as K, Raised, as_entry, entry_owner,
        operator_kind, py_index, strict_zip,
    };
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLCountRead, ProjectSQLStageKind, scalar_children, scalar_nodes,
    };
    use crate::_project::project_sql_plan_windows::StageKey;
    use crate::py::{
        ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound as LimitSource,
        ProjectRowFieldOrValueType as Evidence, ProjectSQLPortOrProjectSQLResultPort as Terminal,
    };
    use pietto_ast::ast_nodes::{Definition as D, Expr};
    use pietto_project_core::_project::project_final_outputs::{
        ProjectDistinctOrderProof as Proof, ProjectRelationOrderingResult as Ordering,
        ProjectRetainedTarget,
    };
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRConcreteQueryBlockEntry as E, ProjectIRQueryBlockCardinality as Cardinality,
        ProjectIRQueryBlockOperatorEvidence as OperatorEvidence, ProjectIRSetOperandInput,
    };
    use pietto_semantic::semantic::relation_limits::{MAX_RELATION_LIMIT, resolved_limit};
    use std::collections::HashMap;
    use std::sync::Arc;
    type Ref = Arc<ProjectSQLPlanRef>;
    let key_error = || Raised::new("KeyError", "");
    let assertion = || Raised::new("AssertionError", "");
    let no_nested = |_: Expr| false;
    let mut out = ResultCollections::default();
    let mut alloc = Allocations {
        refs,
        ports: Vec::new(),
    };
    let orderings = order_index(&plan.scope.completed)?;
    let key_values = projected_key_values(plan);
    let mut class_indexes: HashMap<usize, ClassTargetIndex> = HashMap::new();
    let mut terminals: HashMap<Ref, Terminal> = HashMap::new();
    let binding_uses: HashMap<*const ProjectIRSetOperandInput, _> = plan
        .input_uses
        .iter()
        .filter_map(|u| match &u.edge {
            crate::_project::project_sql_plan::ProjectSQLInputEdge::ProjectIRSetOperandInput(e) => {
                Some((Arc::as_ptr(e), u.clone()))
            }
            _ => None,
        })
        .collect();
    let local_stage: HashMap<Ref, _> = plan
        .stage_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p.clone()))
        .collect();
    // A Collect read is the projection of its nested export.
    let projections: HashMap<Ref, Ref> = plan
        .projections
        .iter()
        .map(|p| (p.export.clone(), p.r#ref.clone()))
        .chain(
            plan.aggregate_projections
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .chain(
            plan.window_projections
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .chain(
            plan.collects
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .collect();
    let blocks: HashMap<Ref, _> = plan
        .blocks
        .iter()
        .filter(|b| b.kind == ProjectSQLStageKind::Projection)
        .map(|b| (b.definition.clone(), b.clone()))
        .collect();
    for definition in &plan.bindings.definitions {
        let entry = &definition.entry;
        let owner = entry_owner(entry);
        let authored = &owner.definition;
        let raw = pietto_project_core::_project::module_catalog::occ_def_raw(authored);
        if !_KNOWN_DEFINITIONS.contains(&ast.kind(raw)) {
            return Err(Raised::value_error("Unknown result definition"));
        }
        // An Unnest's element rows are its JOIN's, never a VALUES body (U1).
        if matches!(
            authored,
            O::Definition(D::SourceDef(_)) | O::UnnestRelationDef(_)
        ) {
            terminals.extend(
                definition
                    .exports
                    .iter()
                    .map(|value| (value.r#ref.clone(), Terminal::ProjectSQLPort(value.clone()))),
            );
            continue;
        }
        let outputs = match entry {
            E::ProjectIRCompletedValuesOutput(_) => {
                let (body, columns, outputs) =
                    crate::_project::project_sql_plan_values::build_body(definition, &mut alloc)?;
                out.values_bodies.push(body);
                out.values_columns.extend(columns);
                Some(outputs)
            }
            E::ProjectIRCompletedSetOperationOutput(_) => {
                let (body, operands, inputs, columns, outputs) =
                    crate::_project::project_sql_plan_sets::build_body(
                        ast,
                        definition,
                        &binding_uses,
                        &terminals,
                        &mut alloc,
                    )?;
                out.set_bodies.push(body);
                out.set_operands.extend(operands);
                out.set_inputs.extend(inputs);
                out.set_columns.extend(columns);
                Some(outputs)
            }
            _ => None,
        };
        if let Some(outputs) = outputs {
            for (canonical, output) in definition.exports.iter().zip(&outputs) {
                out.result_exports.push(Arc::new(ProjectSQLResultExport {
                    r#ref: alloc.r#ref(K::ResultExport),
                    definition: definition.r#ref.clone(),
                    canonical: canonical.clone(),
                    port: output.r#ref.clone(),
                }));
                terminals.insert(
                    canonical.r#ref.clone(),
                    Terminal::ProjectSQLResultPort(output.clone()),
                );
            }
            strict_zip(&[definition.exports.len(), outputs.len()])?;
            continue;
        }
        let Some(projection) = blocks.get(&definition.r#ref) else {
            continue;
        };
        let operators: Vec<_> = _operators(&as_entry(entry))
            .into_iter()
            .filter(|op| {
                ProjectSQLResultKind::ALL
                    .iter()
                    .any(|k| k.value() == operator_kind(op))
            })
            .collect();
        // `Ordering::None` is Python's `None` result.
        let order = ordering(entry, &orderings).filter(|o| !matches!(o, Ordering::None));
        let concrete_order = || match &order {
            Some(Ordering::ProjectRelationOrdering(o)) => Ok(o.clone()),
            Some(Ordering::ProjectNonConcreteRelationOrdering(_)) => Err(Raised::new(
                "AttributeError",
                "'ProjectNonConcreteRelationOrdering' object has no attribute 'inputs'",
            )),
            Some(Ordering::None) | None => Err(assertion()),
        };
        let quotient = distinct(entry);
        let aggregate = aggregation::authority(ast, &plan.scope.completed, entry)?;
        let aggregate = aggregate.as_deref();
        let mut pre_projection: Vec<(StageKey, Arc<_>)> = Vec::new();
        for p in &projection.inputs {
            let port = local_stage.get(p).ok_or_else(key_error)?;
            pre_projection.push((port.key.clone(), port.clone()));
        }
        let pre_projection_of = |key: &Option<StageKey>| {
            key.as_ref()
                .and_then(|key| {
                    pre_projection
                        .iter()
                        .rev()
                        .find(|(k, _)| same_stage_key(k, key))
                        .map(|(_, port)| port.clone())
                })
                .ok_or_else(key_error)
        };
        let mut carried: Vec<Arc<ProjectSQLResultPort>> = Vec::new();
        for (i, p) in definition.exports.iter().enumerate() {
            let source = projections.get(&p.r#ref).ok_or_else(key_error)?;
            carried.push(alloc.port(
                &definition.r#ref,
                &projection.r#ref,
                ProjectSQLResultPortRole::Projection,
                i as i64,
                source,
                Some(p.clone()),
                ProjectSQLResultPortKey::Port(p.clone()),
                Evidence::ProjectRowField(p.field.evidence.clone()),
            ));
        }
        if order.is_some() && quotient.is_none() {
            let order = concrete_order()?;
            let inputs = order.inputs.clone().ok_or_else(assertion)?;
            // The computed keys follow the exports, and the carried inputs follow them.
            for item in &order.items {
                if key_place(ast, item, false) != Some(KeyPlace::Projected) {
                    continue;
                }
                carried.push(alloc.port(
                    &definition.r#ref,
                    &projection.r#ref,
                    ProjectSQLResultPortRole::Projection,
                    carried.len() as i64,
                    key_values.get(&item.item).ok_or_else(key_error)?,
                    None,
                    ProjectSQLResultPortKey::OrderKey(item.item),
                    Evidence::ValueType(item.value_type.clone()),
                ));
            }
            let mut seen: Vec<StageKey> = Vec::new();
            for (item, uses) in order.items.iter().zip(&inputs) {
                if key_place(ast, item, false).is_some() {
                    continue;
                }
                for r#use in uses {
                    let key = order_key(r#use, aggregate)?;
                    if composition_order(r#use, aggregate)? {
                        continue;
                    }
                    if !seen
                        .iter()
                        .any(|s| key.as_ref().is_some_and(|k| same_stage_key(s, k)))
                    {
                        let previous = pre_projection_of(&key)?;
                        let key = key.ok_or_else(key_error)?;
                        seen.push(key.clone());
                        carried.push(alloc.port(
                            &definition.r#ref,
                            &projection.r#ref,
                            ProjectSQLResultPortRole::Projection,
                            carried.len() as i64,
                            &previous.r#ref,
                            None,
                            ProjectSQLResultPortKey::Stage(key),
                            previous.type_evidence.clone(),
                        ));
                    }
                }
            }
        }
        let mut predecessor = projection.r#ref.clone();
        let targets = selected_targets(ast, &plan.scope.completed, entry)?;
        for (position, operator) in operators.iter().enumerate() {
            let boundary_ref = alloc.r#ref(K::ResultBoundary);
            let kind = *ProjectSQLResultKind::ALL
                .iter()
                .find(|k| k.value() == operator_kind(operator))
                .ok_or_else(|| Raised::value_error("unknown result kind"))?;
            let inputs: Vec<_> = carried
                .iter()
                .enumerate()
                .map(|(i, previous)| {
                    alloc.port(
                        &definition.r#ref,
                        &boundary_ref,
                        ProjectSQLResultPortRole::Input,
                        i as i64,
                        &previous.r#ref,
                        previous.canonical.clone(),
                        previous.key.clone(),
                        previous.type_evidence.clone(),
                    )
                })
                .collect();
            let outputs: Vec<_> = inputs
                .iter()
                .enumerate()
                .filter(|(_, previous)| previous.canonical.is_some())
                .map(|(i, previous)| {
                    alloc.port(
                        &definition.r#ref,
                        &boundary_ref,
                        ProjectSQLResultPortRole::Output,
                        i as i64,
                        &previous.r#ref,
                        previous.canonical.clone(),
                        previous.key.clone(),
                        previous.type_evidence.clone(),
                    )
                })
                .collect();
            out.result_boundaries
                .push(Arc::new(ProjectSQLResultBoundary {
                    r#ref: boundary_ref.clone(),
                    definition: definition.r#ref.clone(),
                    position: position as i64,
                    kind,
                    predecessor: predecessor.clone(),
                    operator: operator.clone(),
                    inputs: inputs.iter().map(|p| p.r#ref.clone()).collect(),
                    outputs: outputs.iter().map(|p| p.r#ref.clone()).collect(),
                    properties: result_properties(entry, operator)?,
                }));
            match kind {
                ProjectSQLResultKind::Distinct => {
                    let quotient = quotient.clone().ok_or_else(assertion)?;
                    let crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c::ProjectIRQueryBlockOperatorOccurrence(occurrence) = operator else {
                        return Err(assertion());
                    };
                    let OperatorEvidence::ProjectIRDistinctComparison(comparison) =
                        &occurrence.evidence
                    else {
                        return Err(assertion());
                    };
                    let distinct_ref = alloc.r#ref(K::Distinct);
                    let mut fields = Vec::new();
                    let evidence = &quotient.equivalence.evidence;
                    for (i, ((incoming, outgoing), evidence)) in
                        inputs.iter().zip(&outputs).zip(evidence).enumerate()
                    {
                        let canonical = incoming.canonical.clone().ok_or_else(assertion)?;
                        let field = Arc::new(ProjectSQLQuotientField {
                            r#ref: alloc.r#ref(K::QuotientField),
                            distinct: distinct_ref.clone(),
                            position: i as i64,
                            canonical,
                            input: incoming.r#ref.clone(),
                            output: outgoing.r#ref.clone(),
                            equivalence: evidence.clone(),
                        });
                        fields.push(field.r#ref.clone());
                        out.quotient_fields.push(field);
                    }
                    strict_zip(&[inputs.len(), outputs.len(), evidence.len()])?;
                    out.distincts.push(Arc::new(ProjectSQLDistinct {
                        r#ref: distinct_ref,
                        boundary: boundary_ref.clone(),
                        source: quotient.clone(),
                        comparison: comparison.clone(),
                        fields,
                        uniqueness: quotient.uniqueness.clone(),
                        input_domain: quotient.input_domain.clone(),
                        origin: quotient.origin.clone(),
                        global_input: quotient.global_input,
                    }));
                }
                ProjectSQLResultKind::Order => {
                    let order = concrete_order()?;
                    let order_inputs = order.inputs.clone().ok_or_else(assertion)?;
                    let order_ref = alloc.r#ref(K::Order);
                    let mut item_refs = Vec::new();
                    let mut visible: Vec<(ProjectRetainedTarget, Vec<Ref>)> = Vec::new();
                    for (original_targets, incoming) in targets.iter().zip(&inputs) {
                        for target in original_targets {
                            match visible.iter_mut().find(|(t, _)| t.is(target)) {
                                Some((_, refs)) => refs.push(incoming.r#ref.clone()),
                                None => {
                                    visible.push((target.clone(), vec![incoming.r#ref.clone()]))
                                }
                            }
                        }
                    }
                    let helpers: Vec<(StageKey, Ref)> = inputs
                        .iter()
                        .filter(|p| p.canonical.is_none())
                        .filter_map(|p| match &p.key {
                            ProjectSQLResultPortKey::Stage(key) => {
                                Some((key.clone(), p.r#ref.clone()))
                            }
                            _ => None,
                        })
                        .collect();
                    let helper_of = |key: &Option<StageKey>| {
                        key.as_ref()
                            .and_then(|key| {
                                helpers
                                    .iter()
                                    .rev()
                                    .find(|(k, _)| same_stage_key(k, key))
                                    .map(|(_, r)| r.clone())
                            })
                            .ok_or_else(key_error)
                    };
                    for (i, (item, original_uses)) in
                        order.items.iter().zip(&order_inputs).enumerate()
                    {
                        let item_ref = alloc.r#ref(K::OrderItem);
                        let proof = match &quotient {
                            None => None,
                            Some(quotient) => Some(py_index(&quotient.order_proofs, i as i64)?),
                        };
                        let mut pending_ref = None;
                        if let (Some(Proof::Determined(_, determination)), Some(quotient)) =
                            (&proof, &quotient)
                        {
                            let requirement_ref = alloc.r#ref(K::HiddenOrderRequirement);
                            pending_ref = Some(requirement_ref.clone());
                            let properties = proof_properties(quotient).ok_or_else(assertion)?;
                            let target_index = class_indexes
                                .entry(Arc::as_ptr(&properties) as usize)
                                .or_insert_with(|| class_target_index(&properties));
                            let mut class_ports: HashMap<usize, Vec<Ref>> = HashMap::new();
                            for (original_targets, incoming) in targets.iter().zip(&inputs) {
                                for group in class_targets(target_index, original_targets)
                                    .into_iter()
                                    .flatten()
                                {
                                    class_ports
                                        .entry(Arc::as_ptr(&group) as usize)
                                        .or_default()
                                        .push(incoming.r#ref.clone());
                                }
                            }
                            let mut input_images = Vec::new();
                            for r#use in original_uses {
                                let key = order_key(r#use, aggregate)?;
                                input_images
                                    .push((r#use.clone(), pre_projection_of(&key)?.r#ref.clone()));
                            }
                            out.hidden_order_requirements.push(Arc::new(
                                ProjectSQLHiddenOrderRequirement {
                                    r#ref: requirement_ref,
                                    item: item_ref.clone(),
                                    scope: boundary_ref.clone(),
                                    source: item.clone(),
                                    proof: determination.clone(),
                                    properties: properties.clone(),
                                    determinants: determination
                                        .seed
                                        .classes
                                        .iter()
                                        .map(|group| {
                                            let ports = class_ports
                                                .get(&(Arc::as_ptr(group) as usize))
                                                .cloned()
                                                .unwrap_or_default();
                                            (group.clone(), ports)
                                        })
                                        .collect(),
                                    requested: determination.requested.classes.clone(),
                                    input_images,
                                    value_type: item.value_type.clone(),
                                },
                            ));
                        }
                        let place = match pending_ref {
                            Some(_) => None,
                            None => key_place(ast, item, quotient.is_some()),
                        };
                        let key_port = match place {
                            Some(KeyPlace::Selected(position)) => {
                                Some(inputs.get(position).ok_or_else(key_error)?.r#ref.clone())
                            }
                            Some(KeyPlace::Projected) => Some(
                                inputs
                                    .iter()
                                    .find(|p| {
                                        matches!(p.key, ProjectSQLResultPortKey::OrderKey(key) if key == item.item)
                                    })
                                    .ok_or_else(key_error)?
                                    .r#ref
                                    .clone(),
                            ),
                            None => None,
                        };
                        // The projection has read the inputs of a key that it holds.
                        let original_uses: &[_] = match key_port {
                            Some(_) => &[],
                            None => original_uses,
                        };
                        let mut uses = Vec::new();
                        for (j, original) in original_uses.iter().enumerate() {
                            let source_ports = if pending_ref.is_some() {
                                Vec::new()
                            } else if quotient.is_some() || composition_order(original, aggregate)?
                            {
                                visible
                                    .iter()
                                    .find(|(t, _)| t.is(&original.determination_target))
                                    .map(|(_, refs)| refs.clone())
                                    .unwrap_or_default()
                            } else {
                                vec![helper_of(&order_key(original, aggregate)?)?]
                            };
                            let value = Arc::new(ProjectSQLOrderUse {
                                r#ref: alloc.r#ref(K::OrderUse),
                                item: item_ref.clone(),
                                position: j as i64,
                                source: original.clone(),
                                scope: boundary_ref.clone(),
                                ports: source_ports,
                                requirement: pending_ref.clone(),
                            });
                            uses.push(value.clone());
                            out.order_uses.push(value);
                        }
                        let use_by_expression: HashMap<Expr, Arc<ProjectSQLOrderUse>> = uses
                            .iter()
                            .map(|u| (u.source.expression, u.clone()))
                            .collect();
                        let leaves: Vec<Expr> = match key_port {
                            Some(_) => vec![item.expression],
                            None => original_uses
                                .iter()
                                .map(|original| original.expression)
                                .collect(),
                        };
                        let nodes = scalar_nodes(ast, item.expression, &leaves, &no_nested)?;
                        let node_refs: HashMap<Expr, Ref> = nodes
                            .iter()
                            .map(|node| (*node, alloc.r#ref(K::OrderExpression)))
                            .collect();
                        let types = order_types(item);
                        for (j, node) in nodes.iter().enumerate() {
                            let r#use = use_by_expression.get(node);
                            let operands = match r#use {
                                Some(_) => Vec::new(),
                                None if key_port.is_some() => Vec::new(),
                                None => scalar_children(ast, *node, &no_nested)?
                                    .iter()
                                    .map(|child| {
                                        node_refs.get(child).cloned().ok_or_else(key_error)
                                    })
                                    .collect::<Result<_, _>>()?,
                            };
                            out.order_expressions
                                .push(Arc::new(ProjectSQLOrderExpression {
                                    r#ref: node_refs.get(node).cloned().ok_or_else(key_error)?,
                                    item: item_ref.clone(),
                                    position: j as i64,
                                    expression: *node,
                                    value_type: types.get(node).cloned().ok_or_else(key_error)?,
                                    operands,
                                    r#use: r#use.map(|u| u.r#ref.clone()),
                                }));
                        }
                        let expression = node_refs
                            .get(&item.expression)
                            .cloned()
                            .ok_or_else(key_error)?;
                        out.order_items.push(Arc::new(ProjectSQLOrderItem {
                            r#ref: item_ref.clone(),
                            ordering: order_ref.clone(),
                            position: i as i64,
                            source: item.clone(),
                            uses: uses.iter().map(|u| u.r#ref.clone()).collect(),
                            value: pending_ref
                                .clone()
                                .or(key_port)
                                .unwrap_or_else(|| expression.clone()),
                            expression,
                            determination: proof,
                        }));
                        item_refs.push(item_ref);
                    }
                    strict_zip(&[order.items.len(), order_inputs.len()])?;
                    out.orders.push(Arc::new(ProjectSQLOrder {
                        r#ref: order_ref,
                        boundary: boundary_ref.clone(),
                        source: order.clone(),
                        items: item_refs,
                    }));
                }
                ProjectSQLResultKind::Limit => {
                    let properties = entry.active_properties();
                    let clause = match authored {
                        O::Definition(D::TableDef(id)) => ast.get(*id).limit_clause,
                        O::Definition(D::QueryDef(id)) => ast.get(*id).limit_clause,
                        _ => None,
                    }
                    .ok_or_else(|| {
                        Raised::new(
                            "AttributeError",
                            "'NoneType' object has no attribute 'expression'",
                        )
                    })?;
                    let expression = ast.get(clause).expression;
                    if !_KNOWN_EXPRESSIONS.contains(&expression.kind()) {
                        return Err(Raised::value_error("Unknown result limit expression"));
                    }
                    let (source, row_count_upper_bound) = match &properties.cardinality {
                        Some(Cardinality::ProjectRelationLimit(s)) => (
                            LimitSource::ProjectRelationLimit(s.clone()),
                            s.row_count_upper_bound,
                        ),
                        Some(Cardinality::ProjectIRProvidedCardinalityUpperBound(s)) => (
                            LimitSource::ProjectIRProvidedCardinalityUpperBound(s.clone()),
                            s.upper_bound,
                        ),
                        None => return Err(assertion()),
                    };
                    let (operand, value) = resolved_limit(ast, expression).ok_or_else(assertion)?;
                    let limit_ref = alloc.r#ref(K::ResultLimit);
                    out.result_limits.push(Arc::new(ProjectSQLResultLimit {
                        parameter: ProjectSQLCountRead::of(
                            ast,
                            &plan.parameters,
                            &limit_ref,
                            &entry_owner(entry),
                            expression,
                        )?,
                        r#ref: limit_ref,
                        boundary: boundary_ref.clone(),
                        source,
                        clause,
                        operand,
                        value,
                        row_count_upper_bound,
                        maximum: MAX_RELATION_LIMIT,
                    }));
                }
            }
            carried = outputs;
            predecessor = boundary_ref;
        }
        for (canonical, value) in definition.exports.iter().zip(&carried) {
            out.result_exports.push(Arc::new(ProjectSQLResultExport {
                r#ref: alloc.r#ref(K::ResultExport),
                definition: definition.r#ref.clone(),
                canonical: canonical.clone(),
                port: value.r#ref.clone(),
            }));
            terminals.insert(
                canonical.r#ref.clone(),
                Terminal::ProjectSQLResultPort(value.clone()),
            );
        }
        strict_zip(&[definition.exports.len(), carried.len()])?;
    }
    out.result_ports = alloc.ports;
    Ok(out)
}
