//! Plan identities, stage references, bindings and the projected result.
//! Scope, port and evidence identity are shared across the builder and verifier.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _blockers, _require_roots, ProjectSQLPlanBlocker, Raised, entry_owner, owner_definition,
};
use crate::_project::project_sql_plan_aggregation as aggregation;
use crate::_project::project_sql_plan_expressions as expressions;
use crate::_project::project_sql_plan_joins as joins;
use crate::_project::project_sql_plan_literals as literals;
use crate::_project::project_sql_plan_nested as nested;
use crate::_project::project_sql_plan_results as results;
use crate::_project::project_sql_plan_sets as sets;
use crate::_project::project_sql_plan_values as values;
use crate::_project::project_sql_plan_windows as windows;
use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence;
use pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureUse;
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle;
use std::sync::Arc;

/// py: `_project/project_sql_plan.py:1426`
pub struct ProjectSQLPlanUnavailable {
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub selected_owner: Arc<ProjectDeclarationOccurrence>,
    pub blockers: Vec<Arc<ProjectSQLPlanBlocker>>,
    pub plan: (),
}
pyvalue::identity_eq!(ProjectSQLPlanUnavailable);
impl ProjectSQLPlanUnavailable {
    /// py: line 1433 (dataclass init + `__post_init__`)
    pub fn new(
        ast: &Ast,
        completed: Arc<ProjectConcreteCompletedSemanticResult>,
        analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
        selected_owner: Arc<ProjectDeclarationOccurrence>,
    ) -> Result<Self, Raised> {
        _require_roots(&completed, &analysis_bundle, &selected_owner)?;
        let blockers = _blockers(ast, &completed, &analysis_bundle, &selected_owner)?;
        if blockers.is_empty() {
            return Err(Raised::value_error(
                "Unavailable planning requires actual blockers.",
            ));
        }
        Ok(Self {
            completed,
            analysis_bundle,
            selected_owner,
            blockers,
            plan: (),
        })
    }
    /// py: line 1441
    pub fn diagnostics(&self) -> Vec<Arc<pietto_diag::errors::Diagnostic>> {
        self.completed.diagnostics.clone()
    }
}

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan.py:1445`
    ProjectSQLPlanRefKind {
        /// `LITERAL_SITE`
        LiteralSite = "literal_site",
        /// `LITERAL_SLOT`
        LiteralSlot = "literal_slot",
        /// `FIXED_LITERAL_VALUE`
        FixedLiteralValue = "fixed_literal_value",
        /// `BIND_USE`
        BindUse = "bind_use",
        /// `SET_BODY`
        SetBody = "set_body",
        /// `SET_OPERAND`
        SetOperand = "set_operand",
        /// `SET_INPUT`
        SetInput = "set_input",
        /// `SET_COLUMN`
        SetColumn = "set_column",
        /// `VALUES_BODY`
        ValuesBody = "values_body",
        /// `VALUES_COLUMN`
        ValuesColumn = "values_column",
        /// `RESULT_BOUNDARY`
        ResultBoundary = "result_boundary",
        /// `RESULT_PORT`
        ResultPort = "result_port",
        /// `DISTINCT`
        Distinct = "distinct",
        /// `QUOTIENT_FIELD`
        QuotientField = "quotient_field",
        /// `ORDER`
        Order = "relation_order",
        /// `ORDER_ITEM`
        OrderItem = "order_item",
        /// `ORDER_EXPRESSION`
        OrderExpression = "order_expression",
        /// `ORDER_USE`
        OrderUse = "order_use",
        /// `HIDDEN_ORDER_REQUIREMENT`
        HiddenOrderRequirement = "hidden_order_requirement",
        /// `RESULT_LIMIT`
        ResultLimit = "result_limit",
        /// `RESULT_EXPORT`
        ResultExport = "result_export",
        /// `WINDOW`
        Window = "window",
        /// `WINDOW_USE`
        WindowUse = "window_use",
        /// `WINDOW_ARGUMENT`
        WindowArgument = "window_argument",
        /// `WINDOW_POLICY`
        WindowPolicy = "window_policy",
        /// `WINDOW_PROJECTION`
        WindowProjection = "window_projection",
        /// `AGGREGATION`
        Aggregation = "aggregation",
        /// `GROUP_KEY`
        GroupKey = "group_key",
        /// `AGGREGATE`
        Aggregate = "aggregate",
        /// `AGGREGATE_PROJECTION`
        AggregateProjection = "aggregate_projection",
        /// `AGGREGATE_RISK`
        AggregateRisk = "aggregate_risk",
        /// `JOIN`
        Join = "join",
        /// `JOIN_INPUT`
        JoinInput = "join_input",
        /// `JOIN_PORT`
        JoinPort = "join_port",
        /// `RELATIONSHIP_MATCH`
        RelationshipMatch = "relationship_match",
        /// `JOIN_TAIL`
        JoinTail = "join_tail",
        /// `SINGLE_MATCH`
        SingleMatch = "single_match",
        /// `SINGLE_MATCH_PROOF`
        SingleMatchProof = "single_match_proof",
        /// `SELECT_BLOCK`
        SelectBlock = "select_block",
        /// `EXPRESSION_SITE`
        ExpressionSite = "expression_site",
        /// `EXPRESSION`
        Expression = "expression",
        /// `OPERAND`
        Operand = "operand",
        /// `STAGE_PORT`
        StagePort = "stage_port",
        /// `LET_VALUE`
        LetValue = "let_value",
        /// `FILTER`
        Filter = "filter",
        /// `DEFINITION`
        Definition = "definition",
        /// `INPUT_USE`
        InputUse = "input_use",
        /// `SOURCE_PORT`
        SourcePort = "source_port",
        /// `INPUT_PORT`
        InputPort = "input_port",
        /// `EXPORT`
        Export = "export",
        /// `PROJECTION`
        Projection = "projection",
        /// `BOUNDARY`
        Boundary = "boundary",
        /// `EXPRESSION_BLOCK_USE`
        ExpressionBlockUse = "expression_block_use",
        /// `CAPTURE`
        Capture = "capture",
        /// `SYMBOL`
        Symbol = "symbol",
        /// `ORIGIN`
        Origin = "origin",
        /// `DEMAND`
        Demand = "demand",
        /// `COLLECT`
        Collect = "collect",
        /// `UNNEST`
        Unnest = "unnest",
    }
}

/// py: `_project/project_sql_plan.py:1508`
pub struct ProjectSQLPlanScope {
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub selected_owner: Arc<ProjectDeclarationOccurrence>,
}
pyvalue::identity_eq!(ProjectSQLPlanScope);

/// py: `_project/project_sql_plan.py:1515`
pub struct ProjectSQLPlanRef {
    pub scope: Arc<ProjectSQLPlanScope>,
    pub kind: ProjectSQLPlanRefKind,
    pub position: i64,
}
pyvalue::identity_eq!(ProjectSQLPlanRef);

/// py: `_project/project_sql_plan.py:1522`
pub struct ProjectSQLPort {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub owner: Arc<ProjectSQLPlanRef>,
    pub field: Arc<ProjectIROutputFieldOccurrence>,
    pub identity: Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
    pub producer_port: Option<Arc<ProjectSQLPlanRef>>,
}
pyvalue::identity_eq!(ProjectSQLPort);

/// py: `_project/project_sql_plan.py:1531`
pub struct ProjectSQLDefinition {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub entry: pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    pub exports: Vec<Arc<ProjectSQLPort>>,
}
pyvalue::identity_eq!(ProjectSQLDefinition);

/// py: `_project/project_sql_plan.py:1540`
pub struct ProjectSQLSourceBinding {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub source: Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput>,
    pub module: Arc<pietto_project_core::_project::module_carrier::ProjectLogicalModule>,
    pub declaration: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    pub connector: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
}
pyvalue::identity_eq!(ProjectSQLSourceBinding);

/// py: `_project/project_sql_plan.py:1548`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectSQLInputEdge {
    ProjectIRCrossRelationEdge(
        Arc<pietto_project_core::_project::project_ir_composition::ProjectIRCrossRelationEdge>,
    ),
    ProjectIRQueryBlockRelationInputEdge(
        Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationInputEdge>,
    ),
    ProjectIRSetOperandInput(
        Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRSetOperandInput>,
    ),
    ProjectIRJoinInputCorrespondence(
        Arc<
            pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence,
        >,
    ),
}
impl ProjectSQLInputEdge {
    /// `edge.use.output` of any input edge.
    pub fn use_output(
        &self,
    ) -> &Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRCrossRelationEdge(e) => &e.r#use.output,
            Self::ProjectIRQueryBlockRelationInputEdge(e) => &e.r#use.output,
            Self::ProjectIRSetOperandInput(e) => &e.r#use.output,
            Self::ProjectIRJoinInputCorrespondence(e) => &e.r#use.output,
        }
    }
}

/// py: `_project/project_sql_plan.py:1557`
pub struct ProjectSQLInputUse {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub producer: Arc<ProjectSQLPlanRef>,
    pub consumer: Arc<ProjectSQLPlanRef>,
    pub edge: ProjectSQLInputEdge,
    pub dependency: Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>,
    pub binding: Arc<pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol>,
    pub origin_path: Arc<pietto_project_core::_project::module_attribution::ProjectModuleOriginPath>,
    pub ports: Vec<Arc<ProjectSQLPort>>,
}
pyvalue::identity_eq!(ProjectSQLInputUse);

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan.py:1568`
    ProjectSQLBoundaryReason {
        /// `SOURCE_INPUT`
        SourceInput = "source_input",
        /// `NAMED_INPUT`
        NamedInput = "named_input",
    }
}

/// py: `_project/project_sql_plan.py:1574`
pub struct ProjectSQLBoundary {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub r#use: Arc<ProjectSQLInputUse>,
    pub reason: ProjectSQLBoundaryReason,
}
pyvalue::identity_eq!(ProjectSQLBoundary);

/// py: `_project/project_sql_plan.py:1581`
pub struct ProjectSQLExpressionBlockUse {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub producer: Arc<ProjectSQLPlanRef>,
    pub consumer: Arc<ProjectSQLPlanRef>,
    pub edge: Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse>,
}
pyvalue::identity_eq!(ProjectSQLExpressionBlockUse);
impl ProjectSQLExpressionBlockUse {
    /// py: line 1591
    pub fn r#use(
        &self,
    ) -> Arc<pietto_project_core::_project::project_completion::ProjectExpressionBlockUse> {
        self.edge.r#use.clone()
    }
    /// py: line 1595
    pub fn expression(&self, ast: &Ast) -> pietto_ast::ast_nodes::Expr {
        let _ = ast;
        read_expression(self.edge.r#use.evidence.read.expression)
    }
}

/// py: `_project/project_sql_plan.py:1600`
pub struct ProjectSQLCapture {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub inner: Arc<ProjectSQLPlanRef>,
    pub outer: Arc<ProjectSQLPlanRef>,
    pub read: Arc<ProjectSQLPlanRef>,
    pub block: Arc<ProjectSQLPlanRef>,
    pub ports: Vec<Arc<ProjectSQLPlanRef>>,
    pub edge: Arc<ProjectIRCaptureUse>,
}
pyvalue::identity_eq!(ProjectSQLCapture);
impl ProjectSQLCapture {
    /// py: line 1619
    pub fn r#use(
        &self,
    ) -> Arc<pietto_project_core::_project::project_completion::ProjectCaptureUse> {
        self.edge.capture.clone()
    }
}

/// A block read's expression node (`ProjectExpressionBlockUse.expression`).
pub fn read_expression(
    read: pietto_project_core::_project::module_catalog::RelationReadExpression,
) -> pietto_ast::ast_nodes::Expr {
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::module_catalog::RelationReadExpression as R;
    match read {
        R::AnyExpr(id) => Expr::AnyExpr(id),
        R::CollectRelationExpr(id) => Expr::CollectRelationExpr(id),
        R::RelationExistsExpr(id) => Expr::RelationExistsExpr(id),
        R::RelationMembershipExpr(id) => Expr::RelationMembershipExpr(id),
        R::RelationScalarExpr(id) => Expr::RelationScalarExpr(id),
    }
}

/// py: `_project/project_sql_plan.py:1623`
pub fn capture_stage_ports(
    edge: &Arc<ProjectIRCaptureUse>,
    ports: &[Arc<expressions::ProjectSQLStagePort>],
) -> Option<Vec<Arc<expressions::ProjectSQLStagePort>>> {
    // An unjoined outer body carries its input row first, in input order; a joined body carries
    // each visible field keyed by its joined position.
    use crate::_project::project_sql_plan_expressions::ProjectSQLStagePortKind;
    use crate::_project::project_sql_plan_windows::StageKey as K;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureStage;
    let fields = edge.checkpoint.output.field_evidence();
    let mut found = Vec::new();
    for &position in &edge.fields {
        let index = usize::try_from(position).ok();
        let port = if edge.checkpoint.stage == ProjectIRCaptureStage::Input {
            let port = index.and_then(|i| ports.get(i))?;
            match &port.key {
                K::ProjectRowField(key) if key.name == fields.get(index?)?.name => port,
                _ => return None,
            }
        } else {
            let matches: Vec<_> = ports
                .iter()
                .filter(|item| matches!(&item.key, K::ProjectScalarEnvironmentField(key) if key.position == position))
                .collect();
            let [port] = matches.as_slice() else {
                return None;
            };
            match &port.key {
                K::ProjectScalarEnvironmentField(key)
                    if Arc::ptr_eq(&key.evidence, fields.get(index?)?) =>
                {
                    *port
                }
                _ => return None,
            }
        };
        if port.kind != ProjectSQLStagePortKind::Input {
            return None;
        }
        found.push(port.clone());
    }
    Some(found)
}

/// py: `_project/project_sql_plan.py:1664`
pub fn lateral_capture_ports(
    edge: &Arc<ProjectIRCaptureUse>,
    left: &[Arc<joins::ProjectSQLJoinPort>],
) -> Option<Vec<Arc<ProjectSQLPlanRef>>> {
    // The checkpoint row is the JOIN's own output, whose left fields keep the left input's positions.
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinPortKind;
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureStage;
    let fields = edge.checkpoint.output.field_evidence();
    if edge.checkpoint.stage != ProjectIRCaptureStage::Lateral {
        return None;
    }
    let mut found = Vec::new();
    for &position in &edge.fields {
        let index = usize::try_from(position).ok()?;
        let port = left.get(index)?;
        let evidence = match &port.field {
            F::ProjectIROutputFieldOccurrence(field) => &field.evidence,
            F::ProjectIRJoinedRowField(field) => &field.evidence,
        };
        // Python indexes `fields[position]` only after the kind and position checks pass.
        if port.kind != ProjectSQLJoinPortKind::Match
            || port.position != position
            || !Arc::ptr_eq(evidence, fields.get(index)?)
        {
            return None;
        }
        found.push(port.r#ref.clone());
    }
    Some(found)
}

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan.py:1690`
    ProjectSQLSymbolNamespace {
        /// `RELATION_USE`
        RelationUse = "relation_use",
        /// `FIELD_PORT`
        FieldPort = "field_port",
    }
}

/// py: `_project/project_sql_plan.py:1696`
pub struct ProjectSQLSymbol {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub scope: Arc<ProjectSQLPlanRef>,
    pub namespace: ProjectSQLSymbolNamespace,
    pub position: i64,
    pub subject: Arc<ProjectSQLPlanRef>,
    pub label: String,
}
pyvalue::identity_eq!(ProjectSQLSymbol);

/// py: `_project/project_sql_plan.py:1706`
pub struct ProjectSQLSelectBlock {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub definition: Arc<ProjectSQLPlanRef>,
    pub position: i64,
    pub kind: expressions::ProjectSQLStageKind,
    pub predecessor: Arc<ProjectSQLPlanRef>,
    pub inputs: Vec<Arc<ProjectSQLPlanRef>>,
    pub exports: Vec<Arc<ProjectSQLPlanRef>>,
    pub selected: pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    pub operators: Vec<crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c>,
    pub boundary: crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail,
}
pyvalue::identity_eq!(ProjectSQLSelectBlock);

/// py: `_project/project_sql_plan.py:1722`
pub struct ProjectSQLProjection {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub block: Arc<ProjectSQLPlanRef>,
    pub input_use: Option<Arc<ProjectSQLPlanRef>>,
    pub source_port: Option<Arc<ProjectSQLPlanRef>>,
    pub input_port: Option<Arc<ProjectSQLPlanRef>>,
    pub export: Arc<ProjectSQLPlanRef>,
    pub semantic: Arc<
        pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >,
    pub symbol: Option<Arc<ProjectSQLSymbol>>,
    pub expression: Arc<ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421,
}
pyvalue::identity_eq!(ProjectSQLProjection);

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan.py:1739`
    ProjectSQLOriginRole {
        /// `LITERAL_SITE`
        LiteralSite = "literal_site",
        /// `LITERAL_SLOT`
        LiteralSlot = "literal_slot",
        /// `FIXED_LITERAL_VALUE`
        FixedLiteralValue = "fixed_literal_value",
        /// `BIND_USE`
        BindUse = "bind_use",
        /// `SET_BODY`
        SetBody = "set_body",
        /// `SET_OPERAND`
        SetOperand = "set_operand",
        /// `SET_INPUT`
        SetInput = "set_input",
        /// `SET_COLUMN`
        SetColumn = "set_column",
        /// `VALUES_BODY`
        ValuesBody = "values_body",
        /// `VALUES_COLUMN`
        ValuesColumn = "values_column",
        /// `RESULT_BOUNDARY`
        ResultBoundary = "result_boundary",
        /// `RESULT_PORT`
        ResultPort = "result_port",
        /// `DISTINCT`
        Distinct = "distinct",
        /// `QUOTIENT_FIELD`
        QuotientField = "quotient_field",
        /// `ORDER`
        Order = "relation_order",
        /// `ORDER_ITEM`
        OrderItem = "order_item",
        /// `ORDER_EXPRESSION`
        OrderExpression = "order_expression",
        /// `ORDER_USE`
        OrderUse = "order_use",
        /// `HIDDEN_ORDER_REQUIREMENT`
        HiddenOrderRequirement = "hidden_order_requirement",
        /// `RESULT_LIMIT`
        ResultLimit = "result_limit",
        /// `RESULT_EXPORT`
        ResultExport = "result_export",
        /// `WINDOW`
        Window = "window",
        /// `WINDOW_USE`
        WindowUse = "window_use",
        /// `WINDOW_ARGUMENT`
        WindowArgument = "window_argument",
        /// `WINDOW_POLICY`
        WindowPolicy = "window_policy",
        /// `WINDOW_PROJECTION`
        WindowProjection = "window_projection",
        /// `AGGREGATION`
        Aggregation = "aggregation",
        /// `GROUP_KEY`
        GroupKey = "group_key",
        /// `AGGREGATE`
        Aggregate = "aggregate",
        /// `AGGREGATE_PROJECTION`
        AggregateProjection = "aggregate_projection",
        /// `AGGREGATE_RISK`
        AggregateRisk = "aggregate_risk",
        /// `JOIN`
        Join = "join",
        /// `JOIN_INPUT`
        JoinInput = "join_input",
        /// `JOIN_PORT`
        JoinPort = "join_port",
        /// `RELATIONSHIP_MATCH`
        RelationshipMatch = "relationship_match",
        /// `JOIN_TAIL`
        JoinTail = "join_tail",
        /// `SINGLE_MATCH`
        SingleMatch = "single_match",
        /// `SINGLE_MATCH_PROOF`
        SingleMatchProof = "single_match_proof",
        /// `EXPRESSION_SITE`
        ExpressionSite = "expression_site",
        /// `EXPRESSION`
        Expression = "expression",
        /// `OPERAND`
        Operand = "operand",
        /// `STAGE_PORT`
        StagePort = "stage_port",
        /// `LET_VALUE`
        LetValue = "let_value",
        /// `FILTER`
        Filter = "filter",
        /// `SELECTED_OWNER`
        SelectedOwner = "selected_owner",
        /// `DEFINITION`
        Definition = "definition",
        /// `SOURCE_DESCRIPTOR`
        SourceDescriptor = "source_descriptor",
        /// `INPUT_USE`
        InputUse = "input_use",
        /// `SELECT_BLOCK`
        SelectBlock = "select_block",
        /// `SOURCE_PORT`
        SourcePort = "source_port",
        /// `INPUT_PORT`
        InputPort = "input_port",
        /// `STAGE_EXPORT`
        StageExport = "stage_export",
        /// `PROJECTION`
        Projection = "projection",
        /// `EXPORT`
        Export = "export",
        /// `BOUNDARY`
        Boundary = "boundary",
        /// `EXPRESSION_BLOCK_USE`
        ExpressionBlockUse = "expression_block_use",
        /// `CAPTURE`
        Capture = "capture",
        /// `SYMBOL`
        Symbol = "symbol",
        /// `DEMAND`
        Demand = "demand",
        /// `COLLECT`
        Collect = "collect",
        /// `UNNEST`
        Unnest = "unnest",
    }
}

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan.py:1803`
    ProjectSQLOriginProvenance {
        /// `VALUE`
        Value = "value",
        /// `MEMBERSHIP`
        Membership = "membership",
        /// `TYPE_PROOF`
        TypeProof = "type_proof",
        /// `GENERATED_STRUCTURE`
        GeneratedStructure = "generated_structure",
    }
}

/// py: `_project/project_sql_plan.py:1810`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLCause {
    SetOperationBody(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetOperationBody>),
    ValuesBody(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesBody>),
    ValuesColumn(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesColumn>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionFromClause(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionFromClause>,
    ),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
    DistinctClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DistinctClause>),
    OrderByClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>),
    LimitClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>),
    JoinOnClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinOnClause>),
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
    SetOperand(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetOperand>),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    LetBinding(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    WhereClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>),
    Expression(pietto_ast::ast_nodes::Expr),
    SatisfyingClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SatisfyingClause>),
    GroupByItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>),
    CaptureClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CaptureClause>),
    /// Not in Python's annotated union, but a QUALIFY site's origin stores its clause.
    QualifyClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>),
    /// A computed ORDER BY key that the projection holds.
    OrderItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
}
impl From<crate::py::FromClauseOrJoinClauseOrSetOperand> for ProjectSQLCause {
    fn from(site: crate::py::FromClauseOrJoinClauseOrSetOperand) -> Self {
        use crate::py::FromClauseOrJoinClauseOrSetOperand as S;
        match site {
            S::FromClause(id) => Self::FromClause(id),
            S::JoinClause(id) => Self::JoinClause(id),
            S::SetOperand(id) => Self::SetOperand(id),
        }
    }
}
impl From<crate::py::SourceDefOrTableDefEtc2e8a6a> for ProjectSQLCause {
    fn from(site: crate::py::SourceDefOrTableDefEtc2e8a6a) -> Self {
        use crate::py::SourceDefOrTableDefEtc2e8a6a as S;
        match site {
            S::SourceDef(id) => Self::SourceDef(id),
            S::TableDef(id) => Self::TableDef(id),
            S::QueryDef(id) => Self::QueryDef(id),
            S::SetRelationDef(id) => Self::SetRelationDef(id),
            S::SelectItem(id) => Self::SelectItem(id),
            S::ValuesColumn(id) => Self::ValuesColumn(id),
            S::TableFunctionRelationDef(id) => Self::TableFunctionRelationDef(id),
            S::UnnestRelationDef(id) => Self::UnnestRelationDef(id),
        }
    }
}
impl ProjectSQLCause {
    /// The cause a node is (a result, set or VALUES origin names its cause by node).
    pub fn of(ast: &Ast, raw: pietto_ast::ast_nodes::NodeId) -> Result<Self, Raised> {
        if let Some(expression) = pietto_ast::ast_nodes::Expr::of(ast, raw) {
            return Ok(Self::Expression(expression));
        }
        macro_rules! cast {
            ($($variant:ident),* $(,)?) => {
                $(if let Some(id) = ast.cast::<pietto_ast::ast_nodes::$variant>(raw) {
                    return Ok(Self::$variant(id));
                })*
            };
        }
        cast!(
            SetOperationBody,
            ValuesBody,
            ValuesColumn,
            ValuesRelationDef,
            TableFunctionFromClause,
            TableFunctionRelationDef,
            UnnestRelationDef,
            DistinctClause,
            OrderByClause,
            LimitClause,
            JoinOnClause,
            SourceDef,
            TableDef,
            QueryDef,
            SetRelationDef,
            FromClause,
            JoinClause,
            SetOperand,
            SelectItem,
            LetBinding,
            WhereClause,
            SatisfyingClause,
            GroupByItem,
            CaptureClause,
            QualifyClause,
            OrderItem,
        );
        Err(Raised::new(
            "TypeError",
            "A plan origin cause must be a known node.",
        ))
    }
    /// An owner's relation definition as a cause (Python's `cast(...)` of `owner.definition`).
    /// shortcut: a non-relation definition raises here; Python's cast stores it unchecked, but
    /// every planned owner passed `_KNOWN_DEFINITIONS` and `_root_inventory` first.
    pub fn definition(
        definition: &pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
    ) -> Result<Self, Raised> {
        use pietto_ast::ast_nodes::Definition as D;
        use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
        Ok(match *definition {
            O::Definition(D::SourceDef(id)) => Self::SourceDef(id),
            O::Definition(D::TableDef(id)) => Self::TableDef(id),
            O::Definition(D::QueryDef(id)) => Self::QueryDef(id),
            O::Definition(D::SetRelationDef(id)) => Self::SetRelationDef(id),
            O::ValuesRelationDef(id) => Self::ValuesRelationDef(id),
            O::TableFunctionRelationDef(id) => Self::TableFunctionRelationDef(id),
            O::UnnestRelationDef(id) => Self::UnnestRelationDef(id),
            _ => {
                return Err(Raised::new(
                    "TypeError",
                    "Only relation definitions are plan causes.",
                ));
            }
        })
    }
}

/// py: `_project/project_sql_plan.py:1838`
#[derive(Clone)]
pub enum ProjectSQLOriginEvidence {
    Witness(literals::Witness),
    Witness2(sets::Witness),
    Witness3(values::Witness),
    Witness4(results::Witness),
    Witness5(windows::Witness),
    Qualify(windows::Qualify),
    Witness6(aggregation::Witness),
    Evidence(aggregation::Evidence),
    GroupKey(aggregation::GroupKey),
    Output(aggregation::Output),
    Risk(aggregation::Risk),
    ProjectSQLScalarEvidence(expressions::ProjectSQLScalarEvidence),
    ProjectSQLJoinWitness(joins::ProjectSQLJoinWitness),
    ProjectDeclarationOccurrence(Arc<ProjectDeclarationOccurrence>),
    ProjectIRQueryBlockEntry(pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry),
    ProjectCompletionDependency(Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>),
    ProjectExpressionBlockUse(Arc<pietto_project_core::_project::project_completion::ProjectExpressionBlockUse>),
    ProjectCaptureUse(Arc<pietto_project_core::_project::project_completion::ProjectCaptureUse>),
    ProjectModuleSelectFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>),
    ProjectIROutputFieldOccurrence(Arc<ProjectIROutputFieldOccurrence>),
    ProjectModuleLetBindingFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>),
    ProjectModuleWhereFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact>),
    ProjectModuleSelectExpressionFact(Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact>),
    ProjectNoJoinScalarExpression(Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression>),
    ValueType(Arc<pietto_semantic::semantic::model::ValueType>),
    ProjectRowField(Arc<pietto_project_core::_project::model::ProjectRowField>),
    ProjectSQLCollect(Arc<nested::ProjectSQLCollect>),
    ProjectSQLUnnest(Arc<nested::ProjectSQLUnnest>),
}

/// py: `_project/project_sql_plan.py:1871`
pub struct ProjectSQLOrigin {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub subject: crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
    pub role: ProjectSQLOriginRole,
    pub provenance: ProjectSQLOriginProvenance,
    pub owner: Arc<ProjectDeclarationOccurrence>,
    pub cause: ProjectSQLCause,
    pub evidence: ProjectSQLOriginEvidence,
    pub antecedents: Vec<Arc<ProjectSQLPlanRef>>,
}
pyvalue::identity_eq!(ProjectSQLOrigin);

/// py: `_project/project_sql_plan.py:1883`
pub struct ProjectSQLSourceRealizationDemand {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub subject: Arc<ProjectSQLPlanRef>,
    pub source: Arc<ProjectSQLSourceBinding>,
    pub origin: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLSourceRealizationDemand);

/// py: `_project/project_sql_plan.py:1891`
pub struct ProjectSQLExportRepresentationDemand {
    pub r#ref: Arc<ProjectSQLPlanRef>,
    pub subject: Arc<ProjectSQLPlanRef>,
    pub field: Arc<ProjectIROutputFieldOccurrence>,
    pub logical_type: Arc<pietto_project_core::_project::model::ProjectResolvedType>,
    pub nullability: pietto_project_core::_project::model::ProjectRowFieldNullability,
    pub origin: Arc<ProjectSQLPlanRef>,
}
pyvalue::identity_eq!(ProjectSQLExportRepresentationDemand);

/// py: `_project/project_sql_plan.py:1900`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLDemand {
    ProjectSQLLiteralDemand(Arc<literals::ProjectSQLLiteralDemand>),
    ProjectSQLSetDemand(Arc<sets::ProjectSQLSetDemand>),
    ProjectSQLValuesDemand(Arc<values::ProjectSQLValuesDemand>),
    ProjectSQLResultDemand(Arc<results::ProjectSQLResultDemand>),
    ProjectSQLSourceRealizationDemand(Arc<ProjectSQLSourceRealizationDemand>),
    ProjectSQLExportRepresentationDemand(Arc<ProjectSQLExportRepresentationDemand>),
    ProjectSQLExpressionDemand(Arc<expressions::ProjectSQLExpressionDemand>),
    ProjectSQLStageValueDemand(Arc<expressions::ProjectSQLStageValueDemand>),
    ProjectSQLFilterDemand(Arc<expressions::ProjectSQLFilterDemand>),
    ProjectSQLScopeDemand(Arc<expressions::ProjectSQLScopeDemand>),
    ProjectSQLJoinDemand(Arc<joins::ProjectSQLJoinDemand>),
    ProjectSQLAggregateDemand(Arc<aggregation::ProjectSQLAggregateDemand>),
    ProjectSQLWindowDemand(Arc<windows::ProjectSQLWindowDemand>),
    ProjectSQLCollectionDemand(Arc<nested::ProjectSQLCollectionDemand>),
}

/// py: `_project/project_sql_plan.py:1919`
pub struct ProjectSQLBindings {
    pub scope: Arc<ProjectSQLPlanScope>,
    pub definitions: Vec<Arc<ProjectSQLDefinition>>,
    pub sources: Vec<Arc<ProjectSQLSourceBinding>>,
    pub input_uses: Vec<Arc<ProjectSQLInputUse>>,
    pub source_ports: Vec<Arc<ProjectSQLPort>>,
    pub input_ports: Vec<Arc<ProjectSQLPort>>,
    pub all_exports: Vec<Arc<ProjectSQLPort>>,
    pub boundaries: Vec<Arc<ProjectSQLBoundary>>,
    pub expression_block_uses: Vec<Arc<ProjectSQLExpressionBlockUse>>,
    pub symbols: Vec<Arc<ProjectSQLSymbol>>,
    pub origins: Vec<Arc<ProjectSQLOrigin>>,
    pub demands: Vec<ProjectSQLDemand>,
}
pyvalue::identity_eq!(ProjectSQLBindings);
/// py: `_project/project_sql_plan.py:1939`
#[derive(Clone)]
pub struct ProjectSQLPlan {
    pub literal_policy: literals::ProjectSQLLiteralPolicy,
    pub parameters: Vec<Arc<expressions::ProjectSQLQueryParameter>>,
    pub literal_sites: Vec<Arc<literals::ProjectSQLLiteralSite>>,
    pub literal_slots: Vec<Arc<literals::ProjectSQLLiteralSlot>>,
    pub bind_uses: Vec<Arc<literals::ProjectSQLBindUse>>,
    pub fixed_envelope: Arc<literals::ProjectSQLFixedEnvelope>,
    pub scope: Arc<ProjectSQLPlanScope>,
    pub bindings: Arc<ProjectSQLBindings>,
    pub sources: Vec<Arc<ProjectSQLSourceBinding>>,
    pub blocks: Vec<Arc<ProjectSQLSelectBlock>>,
    pub input_uses: Vec<Arc<ProjectSQLInputUse>>,
    pub source_ports: Vec<Arc<ProjectSQLPort>>,
    pub input_ports: Vec<Arc<ProjectSQLPort>>,
    pub all_exports: Vec<Arc<ProjectSQLPort>>,
    pub exports: Vec<Arc<ProjectSQLPort>>,
    pub projections: Vec<Arc<ProjectSQLProjection>>,
    pub boundaries: Vec<Arc<ProjectSQLBoundary>>,
    pub expression_block_uses: Vec<Arc<ProjectSQLExpressionBlockUse>>,
    pub captures: Vec<Arc<ProjectSQLCapture>>,
    pub symbols: Vec<Arc<ProjectSQLSymbol>>,
    pub origins: Vec<Arc<ProjectSQLOrigin>>,
    pub demands: Vec<ProjectSQLDemand>,
    pub expression_sites: Vec<expressions::ProjectSQLSite>,
    pub expressions: Vec<expressions::ProjectSQLExpression>,
    pub operands: Vec<Arc<expressions::ProjectSQLExpressionOperand>>,
    pub stage_ports: Vec<Arc<expressions::ProjectSQLStagePort>>,
    pub let_values: Vec<Arc<expressions::ProjectSQLLetValue>>,
    pub filters: Vec<Arc<expressions::ProjectSQLFilter>>,
    pub joins: Vec<Arc<joins::ProjectSQLJoin>>,
    pub join_inputs: Vec<Arc<joins::ProjectSQLJoinInput>>,
    pub join_ports: Vec<Arc<joins::ProjectSQLJoinPort>>,
    pub relationship_matches: Vec<Arc<joins::ProjectSQLRelationshipMatch>>,
    pub join_tails: Vec<Arc<joins::ProjectSQLJoinTail>>,
    pub single_matches: Vec<Arc<joins::ProjectSQLSingleMatch>>,
    pub single_match_proofs: Vec<Arc<joins::ProjectSQLSingleMatchProof>>,
    pub aggregations: Vec<Arc<aggregation::ProjectSQLAggregation>>,
    pub group_keys: Vec<Arc<aggregation::ProjectSQLGroupKey>>,
    pub aggregates: Vec<Arc<aggregation::ProjectSQLAggregate>>,
    pub aggregate_projections: Vec<Arc<aggregation::ProjectSQLAggregateProjection>>,
    pub aggregate_risks: Vec<Arc<aggregation::ProjectSQLAggregateRisk>>,
    pub windows: Vec<Arc<windows::ProjectSQLWindow>>,
    pub window_uses: Vec<Arc<windows::ProjectSQLWindowUse>>,
    pub window_arguments: Vec<Arc<windows::ProjectSQLWindowArgument>>,
    pub window_policies: Vec<Arc<windows::ProjectSQLWindowPolicy>>,
    pub window_projections: Vec<Arc<windows::ProjectSQLWindowProjection>>,
    pub result_boundaries: Vec<Arc<results::ProjectSQLResultBoundary>>,
    pub result_ports: Vec<Arc<results::ProjectSQLResultPort>>,
    pub distincts: Vec<Arc<results::ProjectSQLDistinct>>,
    pub quotient_fields: Vec<Arc<results::ProjectSQLQuotientField>>,
    pub orders: Vec<Arc<results::ProjectSQLOrder>>,
    pub order_items: Vec<Arc<results::ProjectSQLOrderItem>>,
    pub order_expressions: Vec<Arc<results::ProjectSQLOrderExpression>>,
    pub order_uses: Vec<Arc<results::ProjectSQLOrderUse>>,
    pub hidden_order_requirements: Vec<Arc<results::ProjectSQLHiddenOrderRequirement>>,
    pub result_limits: Vec<Arc<results::ProjectSQLResultLimit>>,
    pub result_exports: Vec<Arc<results::ProjectSQLResultExport>>,
    pub set_bodies: Vec<Arc<sets::ProjectSQLSetBody>>,
    pub set_operands: Vec<Arc<sets::ProjectSQLSetOperand>>,
    pub set_inputs: Vec<Arc<sets::ProjectSQLSetInput>>,
    pub set_columns: Vec<Arc<sets::ProjectSQLSetColumn>>,
    pub values_bodies: Vec<Arc<values::ProjectSQLValuesBody>>,
    pub values_columns: Vec<Arc<values::ProjectSQLValuesColumn>>,
    pub collects: Vec<Arc<nested::ProjectSQLCollect>>,
    pub unnests: Vec<Arc<nested::ProjectSQLUnnest>>,
}
pyvalue::identity_eq!(ProjectSQLPlan);
/// `owner.definition is generator_owner` for an ANY use's `TableDef | QueryDef` owner.
fn owns_generator(
    owner: &ProjectDeclarationOccurrence,
    generator_owner: &pietto_semantic::py::TableDefOrQueryDef,
) -> bool {
    use pietto_semantic::py::TableDefOrQueryDef as G;
    owner_definition(owner)
        == match generator_owner {
            G::TableDef(id) => id.raw(),
            G::QueryDef(id) => id.raw(),
        }
}

// Python's closed `__init__` (TypeError) has no Rust twin: only the builders construct these.
impl ProjectSQLPlan {
    /// py: line 2009
    pub fn diagnostics(&self) -> Vec<Arc<pietto_diag::errors::Diagnostic>> {
        self.scope.completed.diagnostics.clone()
    }
    /// py: line 2013
    /// The exact authored ANY uses of this plan's retained owner definitions.
    pub fn existence_generators(
        &self,
    ) -> Vec<Arc<pietto_semantic::semantic::existence_generators::AnyUseInfo>> {
        let owners: Vec<_> = self
            .bindings
            .definitions
            .iter()
            .map(|d| entry_owner(&d.entry))
            .collect();
        pietto_qbir::_project::project_query_block_ir_inspection::_existence_uses(
            &self.scope.analysis_bundle.root(),
        )
        .into_iter()
        .filter(|r#use| owners.iter().any(|o| owns_generator(o, &r#use.owner)))
        .collect()
    }
    /// py: line 2025
    /// Every retained scalar ANY clone with its explicit original occurrence.
    pub fn scalar_existence_generators(
        &self,
    ) -> Vec<Arc<pietto_semantic::semantic::existence_generators::AnyValueInfo>> {
        let owners: Vec<_> = self
            .bindings
            .definitions
            .iter()
            .map(|d| entry_owner(&d.entry))
            .collect();
        let root = self.scope.analysis_bundle.root();
        let mut result = Vec::new();
        for module in &root.completed.semantic_result.modules {
            let Some(parsed) = &module.parsed_input else {
                continue;
            };
            result.extend(
                parsed
                    .existence_values
                    .iter()
                    .filter(|r#use| {
                        owners.iter().any(|o| {
                            o.identity.module_path == module.path && owns_generator(o, &r#use.owner)
                        })
                    })
                    .cloned(),
            );
        }
        result
    }
}
