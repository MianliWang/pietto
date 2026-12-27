//! Mirror of `pietto._project.project_sql_plan_joins` (`src/pietto/_project/project_sql_plan_joins.py`, 327 lines; Pietto 191f0eed).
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
#![allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity): interior mutability never moves a key

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentSourceField;
use pietto_project_core::_project::project_current_joins::ProjectCurrentFieldInput;
use pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot as Root;
use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput;
use pietto_project_core::_project::project_join_conditions::ProjectJoinConditionField;
use pietto_project_core::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry;
use pietto_qbir::_project::project_query_block_ir_algebra::{
    ProjectIRComposedJoin, ProjectIRJoinInputCorrespondence,
};

use crate::_project::project_sql_plan::{ProjectSQLPlanRef, ProjectSQLSymbol, Raised, strict_zip};

type Ref = Arc<ProjectSQLPlanRef>;

/// py: `_project/project_sql_plan_joins.py:45`
pub fn joined_tail(
    entry: &ProjectIRQueryBlockEntry,
) -> Option<Arc<ProjectConcreteJoinedRowFilter>> {
    let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return None;
    };
    match &entry.semantic_entry.root {
        Root::ProjectConcreteJoinedQualify(root) => {
            Some(root.window_stage.input_aggregation.input_filter.clone())
        }
        _ => None,
    }
}

/// py: `_project/project_sql_plan_joins.py:55`
/// Read complete current images from the already VERIFIED snapshot.
pub fn join_images(
    entry: &ProjectIRQueryBlockEntry,
) -> Result<Vec<Arc<ProjectIRComposedJoin>>, Raised> {
    let Some(tail) = joined_tail(entry) else {
        return Ok(Vec::new());
    };
    let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return Err(Raised::new("AssertionError", ""));
    };
    let row_source = tail.joined_semantics.row_source();
    let region = &row_source.region;
    // A joined tail always reads its composed JOIN prefix.
    let cover = || Raised::value_error("JOIN images must cover the exact ordered semantic region.");
    let prefix = entry.join_prefix.as_ref().ok_or_else(cover)?;
    if !Arc::ptr_eq(&prefix.region, region) {
        return Err(Raised::value_error(
            "JOIN image root does not match its semantic region.",
        ));
    }
    let images = &prefix.joins;
    if images.len() != region.joins.len()
        || images
            .iter()
            .zip(&region.joins)
            .any(|(image, source)| !Arc::ptr_eq(&image.source, source))
    {
        return Err(cover());
    }
    Ok(images.clone())
}

/// py: `_project/project_sql_plan_joins.py:76`
pub fn input_predecessor(
    image: &ProjectIRJoinInputCorrespondence,
    earlier: &[Arc<ProjectIRComposedJoin>],
) -> Result<Option<Arc<ProjectIRComposedJoin>>, Raised> {
    let matches: Vec<_> = earlier
        .iter()
        .filter(|join| {
            Arc::ptr_eq(&image.r#use.output, &join.output.occurrence)
                && matches!(&image.source_properties.output, ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output) if Arc::ptr_eq(output, &join.source.output))
        })
        .collect();
    if image.producer.is_some() {
        if !matches.is_empty() {
            return Err(Raised::value_error(
                "An external JOIN input cannot also be an internal predecessor.",
            ));
        }
        return Ok(None);
    }
    match matches[..] {
        [join] => Ok(Some(join.clone())),
        _ => Err(Raised::value_error(
            "Internal JOIN input requires one exact earlier output.",
        )),
    }
}

/// py: `_project/project_sql_plan_joins.py:96`
/// Match existing pre-match fields to original input occurrences, never names.
pub fn condition_field_keys(
    join: &ProjectIRComposedJoin,
) -> Result<Vec<Vec<Option<Arc<ProjectJoinConditionField>>>>, Raised> {
    let source = &join.source;
    let right: Vec<ProjectCurrentSourceField> = match &source.input_scope {
        None => source
            .right_input
            .fields
            .iter()
            .map(|field| ProjectCurrentSourceField::ProjectIROutputFieldOccurrence(field.clone()))
            .collect(),
        Some(scope) => {
            let position = usize::try_from(source.r#use.identity.join_position + 1)
                .map_err(|_| Raised::new("IndexError", "tuple index out of range"))?;
            scope
                .bindings
                .get(position)
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?
                .fields()
        }
    };
    let target = Some(source.r#use.target_binding.clone());
    let right: Vec<ProjectCurrentFieldInput> = right
        .into_iter()
        .map(|member| (target.clone(), member))
        .collect();
    let origins = [source.left_fields.clone(), right];
    strict_zip(&[join.inputs.len(), origins.len()])?;
    let mut result = Vec::new();
    for (image, fields) in join.inputs.iter().zip(&origins) {
        if fields.len() != image.source_properties.fields.len() {
            return Err(Raised::value_error(
                "Pre-match origins must cover the complete input.",
            ));
        }
        let mut local = Vec::new();
        for (binding, original) in fields {
            let matches: Vec<_> = join
                .condition
                .environment
                .fields
                .iter()
                .filter(|f| {
                    binding.as_ref().is_some_and(|b| Arc::ptr_eq(&f.binding, b))
                        && f.input_field.id() == original.id()
                })
                .collect();
            if matches.len() > 1 {
                return Err(Raised::value_error(
                    "Pre-match field occurrence has multiple images.",
                ));
            }
            local.push(matches.first().map(|f| (*f).clone()));
        }
        result.push(local);
    }
    Ok(result)
}

/// py: `_project/project_sql_plan_joins.py:128`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLJoinPortKind {
    /// `MATCH`
    Match,
    /// `OUTPUT`
    Output,
}
impl ProjectSQLJoinPortKind {
    pub const ALL: &'static [Self] = &[Self::Match, Self::Output];
    pub fn value(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Output => "output",
        }
    }
}
impl PartialOrd for ProjectSQLJoinPortKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLJoinPortKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_joins.py:133`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLJoinRows {
    /// `MATCHED_PAIRS`
    MatchedPairs,
    /// `LEFT_PRESERVED`
    LeftPreserved,
    /// `CARTESIAN_PAIRS`
    CartesianPairs,
    /// `RIGHT_PRESERVED`
    RightPreserved,
    /// `BOTH_PRESERVED`
    BothPreserved,
    /// `LEFT_EXISTS`
    LeftExists,
    /// `LEFT_NOT_EXISTS`
    LeftNotExists,
}
impl ProjectSQLJoinRows {
    pub const ALL: &'static [Self] = &[
        Self::MatchedPairs,
        Self::LeftPreserved,
        Self::CartesianPairs,
        Self::RightPreserved,
        Self::BothPreserved,
        Self::LeftExists,
        Self::LeftNotExists,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::MatchedPairs => "matched_pairs",
            Self::LeftPreserved => "left_preserved",
            Self::CartesianPairs => "cartesian_pairs",
            Self::RightPreserved => "right_preserved",
            Self::BothPreserved => "both_preserved",
            Self::LeftExists => "left_exists",
            Self::LeftNotExists => "left_not_exists",
        }
    }
}
impl PartialOrd for ProjectSQLJoinRows {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLJoinRows {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_joins.py:144`
pub struct ProjectSQLJoinInput {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub join: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub ordinal: i64,
    pub source: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence,
    >,
    pub producer: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub predecessor: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub binding_use: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLJoinInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoinInput {}
impl std::hash::Hash for ProjectSQLJoinInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_joins.py:156`
pub struct ProjectSQLJoinPort {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_joins::ProjectSQLJoinPortKind,
    pub position: i64,
    pub input: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub source: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub original: crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField,
    pub field: crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField,
    pub key: crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf,
    pub nulling:
        Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeRef>>,
}
impl PartialEq for ProjectSQLJoinPort {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoinPort {}
impl std::hash::Hash for ProjectSQLJoinPort {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_joins.py:174`
pub struct ProjectSQLRelationshipMatch {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub join: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub left: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub right: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub authored_operands: (
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    ),
}
impl PartialEq for ProjectSQLRelationshipMatch {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLRelationshipMatch {}
impl std::hash::Hash for ProjectSQLRelationshipMatch {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_joins.py:183`
pub struct ProjectSQLJoin {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: std::sync::Arc<pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin>,
    pub kind: pietto_ast::ast_nodes::AuthoredJoinKind,
    pub rows: crate::_project::project_sql_plan_joins::ProjectSQLJoinRows,
    pub inputs: (std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>, std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>),
    pub outputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub equalities: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub on: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub site: Option<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLMatchSite>>,
    pub properties: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
}
impl PartialEq for ProjectSQLJoin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoin {}
impl std::hash::Hash for ProjectSQLJoin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_joins.py:199`
pub struct ProjectSQLJoinTail {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub join: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<
        pietto_project_core::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter,
    >,
    pub fields: Vec<
        std::sync::Arc<
            pietto_project_core::_project::project_scalar_references::ProjectScalarEnvironmentField,
        >,
    >,
    pub ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLJoinTail {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoinTail {}
impl std::hash::Hash for ProjectSQLJoinTail {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_joins.py:209`
pub struct ProjectSQLMatchContext {
    pub join: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub ports: Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>>,
    pub symbols: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    pub _ports: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>,
    >,
    pub _symbols: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    >,
}
impl PartialEq for ProjectSQLMatchContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLMatchContext {}
impl std::hash::Hash for ProjectSQLMatchContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLMatchContext {
    /// py: lines 209-238 (the dataclass `__init__` and its `__post_init__` check).
    pub fn new(
        join: Ref,
        ports: Vec<Arc<ProjectSQLJoinPort>>,
        symbols: Vec<Arc<ProjectSQLSymbol>>,
    ) -> Result<Self, Raised> {
        let by_port: IndexMap<Ref, Arc<ProjectSQLJoinPort>> =
            ports.iter().map(|p| (p.r#ref.clone(), p.clone())).collect();
        let by_symbol: IndexMap<Ref, Arc<ProjectSQLSymbol>> = symbols
            .iter()
            .map(|s| (s.r#ref.clone(), s.clone()))
            .collect();
        let subjects: HashSet<&Ref> = symbols.iter().map(|s| &s.subject).collect();
        if by_port.len() != ports.len()
            || by_symbol.len() != symbols.len()
            || by_symbol.len() != by_port.len()
            || subjects.len() != by_port.len()
            || ports
                .iter()
                .any(|p| !Arc::ptr_eq(&p.block, &join) || p.kind != ProjectSQLJoinPortKind::Match)
            || symbols
                .iter()
                .any(|s| !Arc::ptr_eq(&s.scope, &join) || !by_port.contains_key(&s.subject))
        {
            return Err(Raised::value_error(
                "Matching context requires exact pre-match members.",
            ));
        }
        Ok(Self {
            join,
            ports,
            symbols,
            _ports: by_port,
            _symbols: by_symbol,
        })
    }
    /// py: line 240
    pub fn lookup(&self, r#ref: &Ref) -> Result<Arc<ProjectSQLJoinPort>, Raised> {
        let key = self
            ._symbols
            .get(r#ref)
            .map_or(r#ref, |symbol| &symbol.subject);
        match self._ports.get(key) {
            Some(port)
                if Arc::ptr_eq(&port.block, &self.join)
                    && port.kind == ProjectSQLJoinPortKind::Match =>
            {
                Ok(port.clone())
            }
            _ => Err(Raised::value_error(
                "Reference is outside this pre-match scope.",
            )),
        }
    }
}

/// py: `_project/project_sql_plan_joins.py:253`
pub struct ProjectSQLSingleMatch {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchRetention,
    >,
    pub request: std::sync::Arc<
        pietto_project_core::_project::project_single_match::ProjectSingleMatchRequest,
    >,
    pub assessment: std::sync::Arc<
        pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment,
    >,
    pub joins: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub input_pairs: Vec<(
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    )>,
    pub proofs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub diagnostic: Option<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub downstream_enforcement_required: bool,
}
impl PartialEq for ProjectSQLSingleMatch {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSingleMatch {}
impl std::hash::Hash for ProjectSQLSingleMatch {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_joins.py:266`
pub struct ProjectSQLSingleMatchProof {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub obligation: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub parent: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub source: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchProofImage,
    >,
    pub joins: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub producers: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub children: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLSingleMatchProof {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSingleMatchProof {}
impl std::hash::Hash for ProjectSQLSingleMatchProof {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_joins.py:276`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLJoinDemandKind {
    /// `JOIN_ROWS`
    JoinRows,
    /// `MATCH_INPUT`
    MatchInput,
    /// `MATCH_FIELD`
    MatchField,
    /// `OUTPUT_FIELD`
    OutputField,
    /// `RELATIONSHIP_EQUALITY`
    RelationshipEquality,
    /// `POST_MATCH_SCOPE`
    PostMatchScope,
    /// `SINGLE_MATCH`
    SingleMatch,
    /// `PROOF_CONTEXT`
    ProofContext,
}
impl ProjectSQLJoinDemandKind {
    pub const ALL: &'static [Self] = &[
        Self::JoinRows,
        Self::MatchInput,
        Self::MatchField,
        Self::OutputField,
        Self::RelationshipEquality,
        Self::PostMatchScope,
        Self::SingleMatch,
        Self::ProofContext,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::JoinRows => "join_rows",
            Self::MatchInput => "match_input",
            Self::MatchField => "match_field",
            Self::OutputField => "output_field",
            Self::RelationshipEquality => "relationship_equality",
            Self::PostMatchScope => "post_match_scope",
            Self::SingleMatch => "single_match",
            Self::ProofContext => "proof_context",
        }
    }
}
impl PartialOrd for ProjectSQLJoinDemandKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLJoinDemandKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_joins.py:287`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLJoinWitness {
    ProjectSQLJoin(std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoin>),
    ProjectSQLJoinInput(
        std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinInput>,
    ),
    ProjectSQLJoinPort(std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>),
    ProjectSQLRelationshipMatch(
        std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLRelationshipMatch>,
    ),
    ProjectSQLJoinTail(std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinTail>),
    ProjectSQLSingleMatch(
        std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLSingleMatch>,
    ),
    ProjectSQLSingleMatchProof(
        std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLSingleMatchProof>,
    ),
}

/// py: `_project/project_sql_plan_joins.py:299`
pub struct ProjectSQLJoinDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_joins::ProjectSQLJoinDemandKind,
    pub witness: crate::_project::project_sql_plan_joins::ProjectSQLJoinWitness,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLJoinDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLJoinDemand {}
impl std::hash::Hash for ProjectSQLJoinDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A read node's `(use, port)` values: the key the ON proof publishes.
pub type ReadPort = (
    pietto_project_base::_project::project_compiled_schema::Value,
    pietto_project_base::_project::project_compiled_schema::Value,
);

/// One resolved condition node: `(operation, operator token, operand node ids, read port)`.
pub type ConditionNode = (String, Option<String>, Vec<usize>, Option<ReadPort>);

/// py: `_project/project_sql_plan_joins.py:307`
/// Project the resolved graph into the original per-use ON proof. Node ids intern the record
/// values the graph names (Python keys the nodes by address).
pub fn compiled_join_rejections<E: crate::ports::EmissionPort + ?Sized>(
    emission: &E,
    records: &crate::_project::project_sql_plan::CompiledRecords,
    join: &pietto_project_base::_project::project_compiled_schema::Record,
) -> Result<
    std::collections::HashSet<ReadPort>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
    let mut ids: indexmap::IndexSet<Value> = indexmap::IndexSet::new();
    let mut id = |value: &Value| ids.insert_full(value.clone()).0;
    let text = |value: &Value| match value {
        Value::Str(text) => Ok(text.clone()),
        _ => Err(SchemaError::Python("TypeError")),
    };
    // Only what the JOIN's own condition names: the program holds the conditions of every JOIN.
    let mut pending = Vec::new();
    for a in join
        .get("equalities")?
        .tuple()
        .ok_or(SchemaError::Python("TypeError"))?
    {
        let record = a
            .address()
            .and_then(|address| records.get(address))
            .ok_or(SchemaError::Python("KeyError"))?;
        pending.extend([record.get("left")?, record.get("right")?]);
    }
    pending.push(join.get("predicate")?);
    let mut nodes: std::collections::HashMap<usize, ConditionNode> =
        std::collections::HashMap::new();
    while let Some(value) = pending.pop() {
        let key = id(value);
        let Some((address, record)) = value
            .address()
            .filter(|_| !nodes.contains_key(&key))
            .and_then(|address| Some((address, records.get(address)?)))
        else {
            continue;
        };
        let node = match address.kind.as_str() {
            "read" => (
                "read".to_owned(),
                None,
                Vec::new(),
                Some((record.get("use")?.clone(), record.get("port")?.clone())),
            ),
            "operation" => {
                let [role, token] = record
                    .get("operator")?
                    .tuple()
                    .ok_or(SchemaError::Python("TypeError"))?
                else {
                    return Err(SchemaError::Python("ValueError"));
                };
                let (role, token) = (text(role)?, text(token)?);
                let kind = if role == "binary" && (token == "and" || token == "or") {
                    "logical".to_owned()
                } else {
                    role
                };
                let operands = record
                    .get("operands")?
                    .tuple()
                    .ok_or(SchemaError::Python("TypeError"))?;
                pending.extend(operands);
                (
                    kind,
                    Some(token),
                    operands.iter().map(&mut id).collect(),
                    None,
                )
            }
            "literal" | "parameter_read" => ("opaque".to_owned(), None, Vec::new(), None),
            _ => continue,
        };
        nodes.insert(key, node);
    }
    let port = |value: &Value| -> Result<Option<ReadPort>, SchemaError> {
        let key = ids
            .get_index_of(value)
            .ok_or(SchemaError::Python("KeyError"))?;
        Ok(nodes
            .get(&key)
            .ok_or(SchemaError::Python("KeyError"))?
            .3
            .clone())
    };
    let mut equalities = Vec::new();
    for a in join
        .get("equalities")?
        .tuple()
        .ok_or(SchemaError::Python("TypeError"))?
    {
        let record = a
            .address()
            .and_then(|address| records.get(address))
            .ok_or(SchemaError::Python("KeyError"))?;
        // Python keeps a non-read side as None in the proved set; no caller's (use, port) key
        // equals None, so a pair with one None side proves its other side alone.
        match (port(record.get("left")?)?, port(record.get("right")?)?) {
            (Some(left), Some(right)) => equalities.push((left, right)),
            (Some(side), None) | (None, Some(side)) => equalities.push((side.clone(), side)),
            (None, None) => {}
        }
    }
    let kind = match join.get("kind")? {
        Value::Str(text) => pietto_ast::ast_nodes::AuthoredJoinKind::from_value(text),
        _ => None,
    }
    .ok_or(SchemaError::Python("ValueError"))?;
    let predicate = join.get("predicate")?;
    let predicate = if predicate.is_none() {
        None
    } else {
        let key = ids
            .get_index_of(predicate)
            .filter(|key| nodes.contains_key(key));
        Some(key.ok_or(SchemaError::Python("KeyError"))?)
    };
    Ok(emission.resolved_null_rejected_ports(kind, &equalities, predicate, &nodes))
}

#[cfg(test)]
mod compiled_rejection_tests {
    use super::*;
    use pietto_project_base::_project::project_compiled_schema::{
        Address, Record, SchemaError, Value,
    };
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;

    /// Python's `resolved_null_rejected_ports`, over the projected graph.
    struct Proof;
    impl crate::ports::EmissionPort for Proof {
        type ParameterStatic = ();
        fn resolved_null_rejected_ports(
            &self,
            kind: pietto_ast::ast_nodes::AuthoredJoinKind,
            equalities: &[(ReadPort, ReadPort)],
            predicate: Option<usize>,
            nodes: &HashMap<usize, ConditionNode>,
        ) -> HashSet<ReadPort> {
            if kind != pietto_ast::ast_nodes::AuthoredJoinKind::Inner {
                return HashSet::new();
            }
            let mut proved: HashSet<ReadPort> = equalities
                .iter()
                .flat_map(|(l, r)| [l.clone(), r.clone()])
                .collect();
            let mut pending: Vec<usize> = predicate.into_iter().collect();
            while let Some(address) = pending.pop() {
                let (operation, token, operands, _) = &nodes[&address];
                if operation == "logical" && token.as_deref() == Some("and") {
                    pending.extend(operands);
                } else if operation == "comparison" {
                    proved.extend(operands.iter().filter_map(|a| nodes[a].3.clone()));
                }
            }
            proved
        } // The rule tables: not read by these tests.
        fn aggregation_demand_rules(&self) -> &'static [(&'static str, &'static str)] {
            &[]
        }
        fn window_demand_rules(&self) -> &'static [(&'static str, &'static str)] {
            &[]
        }
        fn result_demand_rules(&self) -> &'static [(&'static str, &'static str)] {
            &[]
        }
        fn row_logical(&self) -> &'static [&'static str] {
            &[]
        }
        fn row_r05_operation_roles(&self) -> &'static [&'static str] {
            &[]
        }
        fn row_requirement_rules(&self) -> &'static [(&'static str, &'static str)] {
            &[]
        }
    }

    fn a(kind: &str, position: i64) -> Value {
        Value::Address(Address {
            kind: kind.to_owned(),
            position,
        })
    }

    #[test]
    fn the_on_proof_reads_the_resolved_graph() {
        let s = |text: &str| Value::Str(text.to_owned());
        let op = |role: &str, token: &str| Value::Tuple(vec![s(role), s(token)]);
        let rows = [
            (a("read", 0), vec![a("port", 0), a("use", 0), s("row")]),
            (a("read", 1), vec![a("port", 1), a("use", 0), s("row")]),
            (a("read", 2), vec![a("port", 2), a("use", 1), s("row")]),
            (a("literal", 0), vec![s("Int"), Value::Int(1), Value::None]),
            (
                a("operation", 0),
                vec![
                    op("comparison", "eq"),
                    Value::Tuple(vec![a("read", 0), a("literal", 0)]),
                    Value::None,
                    Value::None,
                ],
            ),
            (
                a("operation", 1),
                vec![
                    op("binary", "or"),
                    Value::Tuple(vec![a("operation", 0), a("read", 1)]),
                    Value::None,
                    Value::None,
                ],
            ),
            (
                a("operation", 2),
                vec![
                    op("binary", "and"),
                    Value::Tuple(vec![a("operation", 0), a("operation", 1)]),
                    Value::None,
                    Value::None,
                ],
            ),
            (
                a("join_equality", 0),
                vec![Value::None, a("read", 2), a("literal", 0)],
            ),
            // Only the JOIN's own condition is read: each of a hundred JOINs would otherwise
            // read the conditions of all of them. This one, of another JOIN, says nothing.
            (a("operation", 7), Vec::new()),
        ];
        let records: crate::_project::project_sql_plan::CompiledRecords = rows
            .into_iter()
            .map(|(address, values)| {
                let address = address.address().expect("an address").clone();
                (
                    Arc::new(address.clone()),
                    Arc::new(Record { address, values }),
                )
            })
            .collect();
        let join = |kind: &str, predicate: Value| {
            let mut values = vec![Value::None; 10];
            values[2] = s(kind);
            values[6] = Value::Tuple(vec![a("join_equality", 0)]);
            values[7] = predicate;
            Record {
                address: Address {
                    kind: "join".to_owned(),
                    position: 0,
                },
                values,
            }
        };
        let port = |p: i64, u: i64| (a("use", u), a("port", p));
        let proved = compiled_join_rejections(&Proof, &records, &join("inner", a("operation", 2)))
            .expect("a proof");
        // The AND conjunct's comparison proves its read; the OR branch proves nothing; the
        // retained equality proves its read side (its literal side is None in Python).
        assert_eq!(proved, HashSet::from([port(0, 0), port(2, 1)]));
        let left = compiled_join_rejections(&Proof, &records, &join("left", a("operation", 2)));
        assert_eq!(left.expect("a proof"), HashSet::new());
        let unknown = compiled_join_rejections(&Proof, &records, &join("inner", a("operation", 9)));
        assert!(matches!(unknown, Err(SchemaError::Python("KeyError"))));
        let bad = compiled_join_rejections(&Proof, &records, &join("sideways", Value::None));
        assert!(matches!(bad, Err(SchemaError::Python("ValueError"))));
    }
}
