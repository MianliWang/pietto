//! The state and construction steps shared while planning one project owner.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::_project::project_sql_plan_aggregation as aggregation;
use crate::_project::project_sql_plan_aggregation::Reference;
use crate::_project::project_sql_plan_expressions as row;
use crate::_project::project_sql_plan_joins as joining;
use crate::_project::project_sql_plan_nested as nested;
use crate::_project::project_sql_plan_windows as windows;
use crate::_project::project_sql_plan_windows::StageKey;
use pietto_ast::ast_nodes::{Ast, Expr, NodeId};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_join_conditions::{
    ProjectJoinConditionField, ProjectJoinConditionReference,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(super) type Ref = Arc<ProjectSQLPlanRef>;
pub(super) type Symbols = indexmap::IndexMap<Ref, Arc<ProjectSQLSymbol>>;

/// `id(obj)` of a shared plan or IR object.
pub(super) fn address<T: ?Sized>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value) as *const () as usize
}

fn key_error() -> Raised {
    Raised::new("KeyError", "")
}

fn assertion() -> Raised {
    Raised::new("AssertionError", "")
}

/// A block's `local_ports` (`{id(port.key): port}`): a port whose key is the same object as an
/// earlier one's replaces it in place, as a dict assignment does.
#[derive(Default, Clone)]
pub(super) struct LocalPorts(pub(super) Vec<Arc<row::ProjectSQLStagePort>>);

impl LocalPorts {
    pub(super) fn insert(&mut self, port: Arc<row::ProjectSQLStagePort>) {
        use crate::_project::project_sql_plan_results::same_stage_key;
        match self
            .0
            .iter_mut()
            .find(|p| same_stage_key(&p.key, &port.key))
        {
            Some(slot) => *slot = port,
            None => self.0.push(port),
        }
    }

    /// `local_ports.get(id(key))`, whose `port.key is key` holds by construction.
    pub(super) fn get(&self, key: &StageKey) -> Option<&Arc<row::ProjectSQLStagePort>> {
        use crate::_project::project_sql_plan_results::same_stage_key;
        self.0.iter().find(|p| same_stage_key(&p.key, key))
    }
}

/// The key an expression reference resolves its port by: a stage key, or a JOIN ON field.
pub(super) enum PortKey {
    Stage(StageKey),
    Match(Arc<ProjectJoinConditionField>),
}

/// The `local_ports`, `local_symbols` and `stage_context` arguments of `expression`: a SELECT
/// block's stage ports or a JOIN's pre-match ports.
pub(super) enum Scope<'s> {
    Stage {
        ports: &'s LocalPorts,
        symbols: &'s Symbols,
        context: &'s row::ProjectSQLStageContext,
    },
    Match {
        ports: &'s [Arc<joining::ProjectSQLJoinPort>],
        symbols: &'s Symbols,
        context: &'s joining::ProjectSQLMatchContext,
    },
}

impl Scope<'_> {
    /// `local_ports.get(id(key))` (with its `port.key is key` check): the port's ref.
    fn port(&self, key: &PortKey) -> Option<Ref> {
        use crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf as J;
        match (self, key) {
            (Scope::Stage { ports, .. }, PortKey::Stage(key)) => {
                ports.get(key).map(|p| p.r#ref.clone())
            }
            (Scope::Match { ports, .. }, PortKey::Match(field)) => ports
                .iter()
                .rev()
                .find(
                    |p| matches!(&p.key, J::ProjectJoinConditionField(f) if Arc::ptr_eq(f, field)),
                )
                .map(|p| p.r#ref.clone()),
            // A stage key is never a JOIN port's key object, nor a JOIN ON field a stage key.
            _ => None,
        }
    }

    /// `local_symbols[port.ref]`, then `stage_context.lookup(symbol.ref) is port`.
    fn symbol(&self, port: &Ref, outside: &str) -> Result<Arc<ProjectSQLSymbol>, Raised> {
        let (symbol, found) = match self {
            Scope::Stage {
                symbols, context, ..
            } => {
                let symbol = symbols.get(port).ok_or_else(key_error)?;
                (symbol, context.lookup(&symbol.r#ref)?.r#ref.clone())
            }
            Scope::Match {
                symbols, context, ..
            } => {
                let symbol = symbols.get(port).ok_or_else(key_error)?;
                (symbol, context.lookup(&symbol.r#ref)?.r#ref.clone())
            }
        };
        if !Arc::ptr_eq(&found, port) {
            return Err(Raised::value_error(outside));
        }
        Ok(symbol.clone())
    }

    /// `stage_context.ports` as `capture_stage_ports` reads them; a JOIN port is never a
    /// stage input port, so a pre-match scope offers none.
    fn stage_ports(&self) -> &[Arc<row::ProjectSQLStagePort>] {
        match self {
            Scope::Stage { context, .. } => &context.ports,
            Scope::Match { .. } => &[],
        }
    }
}

/// One `site.references` entry in the type its site kind carries.
#[derive(Clone)]
enum SiteReference {
    Row(Reference),
    Match(Arc<ProjectJoinConditionReference>),
    Window(windows::Reference),
}

impl SiteReference {
    /// `row.reference_expression(reference)`.
    fn expression(&self, ast: &Ast) -> Result<Expr, Raised> {
        Ok(match self {
            SiteReference::Row(reference) => row::reference_expression(ast, reference)?,
            SiteReference::Match(reference) => {
                pietto_project_core::_project::project_scalar_references::_name_expr(
                    &reference.expression,
                )
            }
            SiteReference::Window(reference) => windows::reference_expression(reference),
        })
    }

    /// `row.reference_key(reference)` as a port key (`None`: no port has it).
    fn key(&self) -> Result<Option<PortKey>, Raised> {
        Ok(match self {
            SiteReference::Row(reference) => row::reference_key(reference)?.map(PortKey::Stage),
            SiteReference::Match(reference) => reference.target.clone().map(PortKey::Match),
            SiteReference::Window(_) => return Err(assertion()),
        })
    }
}

fn name_or_dotted(node: Expr) -> Result<crate::py::NameExprOrDottedNameExpr, Raised> {
    use crate::py::NameExprOrDottedNameExpr as N;
    match node {
        Expr::NameExpr(id) => Ok(N::NameExpr(id)),
        Expr::DottedNameExpr(id) => Ok(N::DottedNameExpr(id)),
        _ => Err(assertion()),
    }
}

/// `owner.entry.active_output.occurrence`.
fn active_occurrence(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRActiveRowOutput as O;
    match entry_active_output(entry) {
        O::ProjectIRRelationRowOutput(o) => o.occurrence.clone(),
        O::ProjectIRQueryBlockRowOutput(o) => o.occurrence.clone(),
    }
}

pub(super) struct PlanBuild<'a> {
        pub(super) ast: &'a Ast,
        pub(super) completed: &'a Arc<
            pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
        >,
        pub(super) selected_owner: &'a Arc<ProjectDeclarationOccurrence>,
        pub(super) bindings: Arc<ProjectSQLBindings>,
        pub(super) query_parameters: Vec<Arc<row::ProjectSQLQueryParameter>>,
        pub(super) refs: RefAllocator,
        pub(super) blocks: Vec<Arc<ProjectSQLSelectBlock>>,
        pub(super) projections: Vec<Arc<ProjectSQLProjection>>,
        pub(super) sites: Vec<row::ProjectSQLSite>,
        pub(super) expressions: Vec<row::ProjectSQLExpression>,
        pub(super) operands: Vec<Arc<row::ProjectSQLExpressionOperand>>,
        pub(super) ports: Vec<Arc<row::ProjectSQLStagePort>>,
        pub(super) lets: Vec<Arc<row::ProjectSQLLetValue>>,
        pub(super) filters: Vec<Arc<row::ProjectSQLFilter>>,
        pub(super) symbols: Vec<Arc<ProjectSQLSymbol>>,
        pub(super) demands: Vec<ProjectSQLDemand>,
        pub(super) boundaries: HashMap<Ref, Arc<ProjectSQLBoundary>>,
        pub(super) uses_by_owner: HashMap<Ref, Arc<ProjectSQLInputUse>>,
        pub(super) joins: Vec<Arc<joining::ProjectSQLJoin>>,
        pub(super) join_inputs: Vec<Arc<joining::ProjectSQLJoinInput>>,
        pub(super) join_ports: Vec<Arc<joining::ProjectSQLJoinPort>>,
        pub(super) join_tails: Vec<Arc<joining::ProjectSQLJoinTail>>,
        pub(super) obligations: Vec<Arc<joining::ProjectSQLSingleMatch>>,
        pub(super) proof_images: Vec<Arc<joining::ProjectSQLSingleMatchProof>>,
        pub(super) aggregate_stages: Vec<Arc<aggregation::ProjectSQLAggregation>>,
        pub(super) group_keys: Vec<Arc<aggregation::ProjectSQLGroupKey>>,
        pub(super) aggregate_values: Vec<Arc<aggregation::ProjectSQLAggregate>>,
        pub(super) aggregate_projections: Vec<Arc<aggregation::ProjectSQLAggregateProjection>>,
        pub(super) aggregate_risks: Vec<Arc<aggregation::ProjectSQLAggregateRisk>>,
        pub(super) window_values: Vec<Arc<windows::ProjectSQLWindow>>,
        pub(super) window_uses: Vec<Arc<windows::ProjectSQLWindowUse>>,
        pub(super) window_arguments: Vec<Arc<windows::ProjectSQLWindowArgument>>,
        pub(super) window_policies: Vec<Arc<windows::ProjectSQLWindowPolicy>>,
        pub(super) window_projections: Vec<Arc<windows::ProjectSQLWindowProjection>>,
        /// `{id(d.entry.owner): d}`.
        pub(super) definitions_by_owner: HashMap<usize, Arc<ProjectSQLDefinition>>,
        /// `{id(u.expression): u}`.
        pub(super) block_uses_by_expression: HashMap<NodeId, Arc<ProjectSQLExpressionBlockUse>>,
        /// `{id(u.edge): u}`.
        pub(super) uses_by_image: HashMap<usize, Arc<ProjectSQLInputUse>>,
        pub(super) capture_edges:
            Vec<Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureUse>>,
        pub(super) captured_by_expression:
            HashMap<NodeId, Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRCapturedField>>,
        pub(super) captures: Vec<Arc<ProjectSQLCapture>>,
        /// `{id(image): join}`.
        pub(super) joins_by_image: HashMap<usize, Arc<joining::ProjectSQLJoin>>,
        pub(super) join_ports_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoinPort>>,
        /// `{id(edge): ref}`.
        pub(super) capture_refs: HashMap<usize, Ref>,
        pub(super) collect_refs: HashMap<NodeId, Ref>,
        pub(super) collects: Vec<Arc<nested::ProjectSQLCollect>>,
        pub(super) definitions_by_ref: HashMap<Ref, Arc<ProjectSQLDefinition>>,
        /// `{s.subject: s for s in bindings.symbols}`.
        pub(super) binding_symbols: HashMap<Ref, Arc<ProjectSQLSymbol>>,
        /// `origin_by_subject`: each subject's latest origin.
        pub(super) origin_by_subject: HashMap<Ref, Ref>,
    }

impl<'a> PlanBuild<'a> {
    /// py: lines 2858-2922 (the builder's locals, before its first closure).
    pub(super) fn new(
        ast: &'a Ast,
        completed: &'a Arc<
                pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
            >,
        analysis_bundle: &Arc<
                pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle,
            >,
        selected_owner: &'a Arc<ProjectDeclarationOccurrence>,
        bindings: Arc<ProjectSQLBindings>,
        query_parameters: Vec<Arc<row::ProjectSQLQueryParameter>>,
    ) -> Self {
        use ProjectSQLPlanRefKind as K;
        let mut refs = RefAllocator {
            scope: bindings.scope.clone(),
            counters: HashMap::from([
                (K::Symbol, bindings.symbols.len() as i64),
                (K::Origin, bindings.origins.len() as i64),
                (K::Demand, bindings.demands.len() as i64),
            ]),
            origins: bindings.origins.clone(),
        };
        let definitions_by_owner: HashMap<_, _> = bindings
            .definitions
            .iter()
            .map(|d| (address(&entry_owner(&d.entry)), d.clone()))
            .collect();
        let block_uses_by_expression = bindings
            .expression_block_uses
            .iter()
            .map(|u| (u.expression(ast).raw(), u.clone()))
            .collect();
        let uses_by_image = bindings
            .input_uses
            .iter()
            .filter_map(|u| match &u.edge {
                ProjectSQLInputEdge::ProjectIRJoinInputCorrespondence(edge) => {
                    Some((address(edge), u.clone()))
                }
                _ => None,
            })
            .collect();
        // Every imaged capture of the statement keeps its plan ref in IR order; the record
        // itself is completed at the outer body's read of the let.
        let root = analysis_bundle.root();
        let capture_edges: Vec<_> = root
            .capture_uses
            .iter()
            .filter(|edge| {
                definitions_by_owner.contains_key(&address(&edge.capture.inner))
                    && definitions_by_owner.contains_key(&address(&edge.capture.outer))
            })
            .cloned()
            .collect();
        let captured_by_expression = root
            .captured_fields
            .iter()
            .filter(|item| {
                capture_edges
                    .iter()
                    .any(|edge| Arc::ptr_eq(&item.capture, edge))
            })
            .map(|item| (item.expression.raw(), item.clone()))
            .collect();
        let capture_refs = capture_edges
            .iter()
            .map(|edge| (address(edge), refs.next(K::Capture)))
            .collect();
        // Every Collect read of the statement keeps its plan ref in block-use order; the
        // record itself is completed at its parent's PROJECTION block.
        let collect_refs = bindings
            .expression_block_uses
            .iter()
            .filter(|u| matches!(u.expression(ast), Expr::CollectRelationExpr(_)))
            .map(|u| (u.expression(ast).raw(), refs.next(K::Collect)))
            .collect();
        Self {
            ast,
            completed,
            selected_owner,
            query_parameters,
            refs,
            blocks: Vec::new(),
            projections: Vec::new(),
            sites: Vec::new(),
            expressions: Vec::new(),
            operands: Vec::new(),
            ports: Vec::new(),
            lets: Vec::new(),
            filters: Vec::new(),
            symbols: bindings.symbols.clone(),
            demands: bindings.demands.clone(),
            boundaries: bindings
                .boundaries
                .iter()
                .map(|b| (b.r#use.consumer.clone(), b.clone()))
                .collect(),
            uses_by_owner: bindings
                .input_uses
                .iter()
                .map(|u| (u.consumer.clone(), u.clone()))
                .collect(),
            joins: Vec::new(),
            join_inputs: Vec::new(),
            join_ports: Vec::new(),
            join_tails: Vec::new(),
            obligations: Vec::new(),
            proof_images: Vec::new(),
            aggregate_stages: Vec::new(),
            group_keys: Vec::new(),
            aggregate_values: Vec::new(),
            aggregate_projections: Vec::new(),
            aggregate_risks: Vec::new(),
            window_values: Vec::new(),
            window_uses: Vec::new(),
            window_arguments: Vec::new(),
            window_policies: Vec::new(),
            window_projections: Vec::new(),
            definitions_by_owner,
            block_uses_by_expression,
            uses_by_image,
            capture_edges,
            captured_by_expression,
            captures: Vec::new(),
            joins_by_image: HashMap::new(),
            join_ports_by_ref: HashMap::new(),
            capture_refs,
            collect_refs,
            collects: Vec::new(),
            definitions_by_ref: bindings
                .definitions
                .iter()
                .map(|d| (d.r#ref.clone(), d.clone()))
                .collect(),
            origin_by_subject: HashMap::new(),
            binding_symbols: bindings
                .symbols
                .iter()
                .map(|s| (s.subject.clone(), s.clone()))
                .collect(),
            bindings,
        }
    }

    fn definition_of(
        &self,
        owner: &Arc<ProjectDeclarationOccurrence>,
    ) -> Result<&Arc<ProjectSQLDefinition>, Raised> {
        self.definitions_by_owner
            .get(&address(owner))
            .ok_or_else(key_error)
    }

    /// One `ProjectSQLCapture` per capture edge `edge.checkpoint.read is read` (Python's
    /// three capture loops share this body).
    fn capture_reads(
        &mut self,
        read: usize,
        ports: &[Arc<row::ProjectSQLStagePort>],
        value: &Ref,
        block: &Ref,
    ) -> Result<Vec<Ref>, Raised> {
        use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as C;
        let mut local = Vec::new();
        for edge in self.capture_edges.clone() {
            let checkpoint_read = match &edge.checkpoint.read {
                C::ProjectIRExpressionBlockUse(u) => address(u),
                C::ProjectIRJoinInputCorrespondence(u) => address(u),
            };
            if checkpoint_read != read {
                continue;
            }
            let found = capture_stage_ports(&edge, ports)
                .ok_or_else(|| Raised::value_error("Capture read lacks its outer row ports."))?;
            let r#ref = self.capture_refs[&address(&edge)].clone();
            self.captures.push(Arc::new(ProjectSQLCapture {
                r#ref: r#ref.clone(),
                inner: self.definition_of(&edge.capture.inner)?.r#ref.clone(),
                outer: self.definition_of(&edge.capture.outer)?.r#ref.clone(),
                read: value.clone(),
                block: block.clone(),
                ports: found.iter().map(|p| p.r#ref.clone()).collect(),
                edge: edge.clone(),
            }));
            local.push(r#ref);
        }
        Ok(local)
    }

    /// py: line 2924 (`collect`).
    pub(super) fn collect(
        &mut self,
        definition: &Arc<ProjectSQLDefinition>,
        block: &Ref,
        semantic: &Arc<
                pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
            >,
        export: &Arc<ProjectSQLPort>,
        stage_context: &row::ProjectSQLStageContext,
    ) -> Result<Arc<nested::ProjectSQLCollect>, Raised> {
        let ast = self.ast;
        let expression = ast.get(semantic.item).expression;
        let r#use = match self.block_uses_by_expression.get(&expression.raw()) {
            Some(u) if Arc::ptr_eq(&u.consumer, &definition.r#ref) => u.clone(),
            _ => {
                return Err(Raised::value_error(
                    "Collect read lacks its exact expression block use.",
                ));
            }
        };
        let Expr::CollectRelationExpr(collect) = expression else {
            return Err(Raised::value_error(
                "A Collect read requires its one read fact.",
            ));
        };
        let fact = nested::collect_read(
            ast,
            self.completed,
            &entry_owner(&definition.entry),
            collect,
        )?;
        let nested_type = export.field.evidence.resolved_type.nested.as_ref();
        if !Arc::ptr_eq(&fact.read, &r#use.edge.r#use.evidence)
            || fact.diagnostic.is_some()
            || !matches!((nested_type, &fact.nested_type), (Some(a), Some(b)) if Arc::ptr_eq(a, b))
        {
            return Err(Raised::value_error(
                "Collect read lacks its typed read fact.",
            ));
        }
        let value_ref = self.collect_refs[&expression.raw()].clone();
        let local_captures = self.capture_reads(
            address(&r#use.edge),
            &stage_context.ports,
            &value_ref,
            block,
        )?;
        let children = self
            .definitions_by_ref
            .get(&r#use.producer)
            .ok_or_else(key_error)?
            .exports
            .iter()
            .map(|port| port.r#ref.clone())
            .collect();
        Ok(Arc::new(nested::ProjectSQLCollect {
            r#ref: value_ref,
            block: block.clone(),
            export: export.r#ref.clone(),
            r#use: r#use.r#ref.clone(),
            producer: r#use.producer.clone(),
            children,
            captures: local_captures,
            semantic: semantic.clone(),
            fact,
        }))
    }

    /// py: line 2972 (`stage_port`).
    pub(super) fn stage_port(
        &mut self,
        block: &Ref,
        kind: row::ProjectSQLStagePortKind,
        key: StageKey,
        source: Ref,
        evidence: crate::py::ProjectRowFieldOrValueType,
        local_symbols: &mut Symbols,
    ) -> Result<Arc<row::ProjectSQLStagePort>, Raised> {
        use ProjectSQLPlanRefKind as K;
        let port = Arc::new(row::ProjectSQLStagePort {
            r#ref: self.refs.next(K::StagePort),
            block: block.clone(),
            kind,
            key,
            source,
            type_evidence: evidence,
        });
        self.ports.push(port.clone());
        let symbol = Arc::new(ProjectSQLSymbol {
            r#ref: self.refs.next(K::Symbol),
            scope: block.clone(),
            namespace: ProjectSQLSymbolNamespace::FieldPort,
            position: local_symbols.len() as i64,
            subject: port.r#ref.clone(),
            label: row::stage_key_label(self.ast, &port.key)?,
        });
        self.symbols.push(symbol.clone());
        local_symbols.insert(port.r#ref.clone(), symbol);
        Ok(port)
    }

    /// py: line 2994 (`expression`): one plan value per retained tree occurrence of the
    /// site's checked expression, children before none (pre-order), then its operands.
    pub(super) fn expression(
        &mut self,
        site: &row::ProjectSQLSite,
        scope: &Scope<'_>,
    ) -> Result<Ref, Raised> {
        use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as V;
        use ProjectSQLPlanRefKind as K;
        use row::ProjectSQLSite as S;
        let ast = self.ast;
        let source_expression = match site {
            S::ProjectSQLAggregateSite(site) => Some(site.expression),
            S::ProjectSQLMatchSite(site) => site.evidence.expression,
            S::ProjectSQLExpressionSite(_)
            | S::ProjectSQLJoinedSite(_)
            | S::ProjectSQLQualifySite(_) => Some(_normalized_scalar_expression(
                ast,
                site_occurrence_expression(ast, site)?,
                &site.evidence(),
            )?),
        };
        let Some(source_expression) = source_expression else {
            return Err(Raised::value_error(
                "SQL expression site requires its checked expression.",
            ));
        };
        let aggregate_site = match site {
            S::ProjectSQLAggregateSite(site) => Some(site),
            _ => None,
        };
        let result_site = aggregate_site.is_some_and(|s| {
            matches!(
                s.role,
                row::ProjectSQLExpressionRole::Satisfying | row::ProjectSQLExpressionRole::Select
            )
        });
        let qualify_site = match site {
            S::ProjectSQLQualifySite(site) => Some(site),
            _ => None,
        };
        let site_references: Vec<SiteReference> = match site {
            S::ProjectSQLExpressionSite(s) => s
                .references
                .iter()
                .map(|r| {
                    SiteReference::Row(Reference::ProjectModuleExpressionReferenceFact(r.clone()))
                })
                .collect(),
            S::ProjectSQLJoinedSite(s) => s
                .references
                .iter()
                .map(|r| SiteReference::Row(row::joined_reference(r)))
                .collect(),
            S::ProjectSQLMatchSite(s) => s
                .references
                .iter()
                .map(|r| SiteReference::Match(r.clone()))
                .collect(),
            S::ProjectSQLAggregateSite(s) => aggregation::site_references(ast, s)?
                .into_iter()
                .map(SiteReference::Row)
                .collect(),
            S::ProjectSQLQualifySite(s) => s
                .references
                .iter()
                .map(|r| SiteReference::Window(r.clone()))
                .collect(),
        };
        let expansions = match aggregate_site {
            Some(s) => aggregation::site_expansions(ast, s)?,
            None => indexmap::IndexMap::new(),
        };
        let terminals: Vec<Expr> = if result_site || qualify_site.is_some() {
            site_references
                .iter()
                .map(|r| r.expression(ast))
                .collect::<Result<_, _>>()?
        } else {
            Vec::new()
        };
        let terminal_ids: HashSet<NodeId> = terminals.iter().map(|n| n.raw()).collect();
        // `listed_reads(site.references)`: only module reference facts carry `input_field`.
        let module_facts: Vec<_> = match site {
            S::ProjectSQLExpressionSite(s) => s.references.clone(),
            S::ProjectSQLAggregateSite(s) => s
                .references
                .iter()
                .filter_map(|r| match r {
                    Reference::ProjectModuleExpressionReferenceFact(f) => Some(f.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let listed = listed_reads(&module_facts);
        let nested = |node: Expr| listed.contains(&node.raw());
        let nodes = if expansions.is_empty() {
            row::scalar_nodes(ast, source_expression, &terminals, &nested)?
        } else {
            let mut pending = vec![source_expression];
            let mut nodes = Vec::new();
            let mut seen = HashSet::new();
            while let Some(node) = pending.pop() {
                let node = *expansions.get(&node).unwrap_or(&node);
                if !seen.insert(node.raw()) {
                    continue;
                }
                nodes.push(node);
                if !terminal_ids.contains(&node.raw()) {
                    pending.extend(row::scalar_children(ast, node, &nested)?.into_iter().rev());
                }
            }
            nodes
        };
        let elements = row::element_reads(ast, source_expression, &terminals, &nested)?;
        let mut node_refs: HashMap<NodeId, Ref> = HashMap::new();
        for node in &nodes {
            let r#ref = self.refs.next(K::Expression);
            node_refs.insert(node.raw(), r#ref);
        }
        if node_refs.len() != nodes.len() {
            return Err(Raised::value_error(
                "One authored expression site must retain distinct tree occurrences.",
            ));
        }
        for (alias, expanded) in &expansions {
            let r#ref = node_refs
                .get(&expanded.raw())
                .ok_or_else(key_error)?
                .clone();
            node_refs.insert(alias.raw(), r#ref);
        }
        let typed = match aggregate_site {
            Some(s) => aggregation::site_types(ast, s),
            None => expression_types(ast, &site.evidence())?,
        };
        let mut references: indexmap::IndexMap<NodeId, SiteReference> = indexmap::IndexMap::new();
        for reference in &site_references {
            references.insert(reference.expression(ast)?.raw(), reference.clone());
        }
        let mut any_values: indexmap::IndexMap<
            NodeId,
            Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>,
        > = indexmap::IndexMap::new();
        for value in existence_values(&site.evidence()) {
            any_values.insert(value.expression.raw(), value);
        }
        let mut any_references = HashMap::new();
        let mut any_bindings = HashMap::new();
        for value in any_values.values() {
            for reference in &value.references {
                any_references.insert(
                    pietto_project_core::_project::project_scalar_references::_name_expr(
                        &reference.expression,
                    )
                    .raw(),
                    reference.clone(),
                );
            }
        }
        for value in any_values.values() {
            any_bindings.insert(address(&value.input.binding), value.clone());
        }
        let site_block = site_block(site).clone();

        for node in nodes {
            let child_nodes = if terminal_ids.contains(&node.raw()) {
                Vec::new()
            } else {
                row::scalar_children(ast, node, &nested)?
            };
            let children: Vec<Ref> = child_nodes
                .iter()
                .map(|child| node_refs.get(&child.raw()).cloned().ok_or_else(key_error))
                .collect::<Result<_, _>>()?;
            let node_ref = node_refs.get(&node.raw()).ok_or_else(key_error)?.clone();
            let value_type = typed.get(&node).ok_or_else(key_error)?.clone();
            let first = |position: usize| py_index(&children, position as i64);
            let value = if let Some((operation, read, body, condition)) =
                row::list_parts(ast, node, &nested)
            {
                let reference = match references.get(&read.raw()) {
                    Some(SiteReference::Row(Reference::ProjectModuleExpressionReferenceFact(
                        f,
                    ))) if pietto_project_core::_project::project_scalar_references::_name_expr(
                        &f.expression,
                    )
                    .raw() == read.raw() =>
                    {
                        f.clone()
                    }
                    _ => {
                        return Err(Raised::value_error(
                            "A list operation requires its one list read.",
                        ));
                    }
                };
                let key = row::reference_key(&Reference::ProjectModuleExpressionReferenceFact(
                    reference.clone(),
                ))?;
                let port = key
                    .and_then(|key| scope.port(&PortKey::Stage(key)))
                    .ok_or_else(|| {
                        Raised::value_error("A list read is outside its exact stage context.")
                    })?;
                let symbol =
                    scope.symbol(&port, "A list read is outside its exact SELECT scope.")?;
                let Expr::CallExpr(call) = node else {
                    return Err(assertion());
                };
                let refer = |n: Option<Expr>| -> Result<Option<Ref>, Raised> {
                    n.map(|n| node_refs.get(&n.raw()).cloned().ok_or_else(key_error))
                        .transpose()
                };
                V::ProjectSQLListOperation(Arc::new(row::ProjectSQLListOperation {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: call,
                    reference,
                    port,
                    symbol,
                    operation,
                    body: refer(body)?,
                    condition: refer(condition)?,
                }))
            } else if let Some((owner, name)) = elements.get(&node.raw()) {
                let listed = row::list_parts(ast, *owner, &nested);
                let reference = listed.and_then(|l| references.get(&l.1.raw()));
                let names: Vec<&String> = match reference {
                    Some(SiteReference::Row(Reference::ProjectModuleExpressionReferenceFact(
                        f,
                    ))) => f
                        .input_field
                        .as_ref()
                        .and_then(|field| field.resolved_type.nested.as_ref())
                        .map(|n| n.element_fields.iter().map(|c| &c.field.name).collect())
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                if names.iter().filter(|n| **n == name).count() != 1 {
                    return Err(Raised::value_error(
                        "An element read requires its one child field.",
                    ));
                }
                let Expr::DottedNameExpr(dotted) = node else {
                    return Err(assertion());
                };
                V::ProjectSQLElementReference(Arc::new(row::ProjectSQLElementReference {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: dotted,
                    operation: node_refs.get(&owner.raw()).ok_or_else(key_error)?.clone(),
                    position: names.iter().position(|n| *n == name).unwrap_or(0) as i64,
                }))
            } else if let Expr::LiteralExpr(literal) = node {
                V::ProjectSQLLiteral(Arc::new(row::ProjectSQLLiteral {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: literal,
                }))
            } else if let Expr::ParameterRefExpr(read) = node {
                let parameter_ref = ast.get(read);
                let ordinal = usize::try_from(parameter_ref.ordinal).ok();
                let parameter = match ordinal.and_then(|o| self.query_parameters.get(o)) {
                    Some(p)
                        if pietto_project_core::_project::query_parameters::reads_header(
                            site.owner(),
                            self.selected_owner,
                        ) =>
                    {
                        p.clone()
                    }
                    _ => {
                        return Err(Raised::value_error(
                            "Parameter read is outside its entry query.",
                        ));
                    }
                };
                if ast.get(parameter.declaration).name != parameter_ref.name
                    || *value_type != *parameter.value_type
                {
                    return Err(Raised::value_error(
                        "Parameter read lost its declared type.",
                    ));
                }
                V::ProjectSQLParameterRead(Arc::new(row::ProjectSQLParameterRead {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: read,
                    parameter,
                }))
            } else if let Expr::AnyExpr(any) = node {
                let checked = match any_values.get(&node.raw()) {
                    Some(c) if c.expression == any && c.diagnostics.is_empty() => c.clone(),
                    _ => {
                        return Err(Raised::value_error("ANY requires its exact checked value."));
                    }
                };
                let binding = &checked.input.binding;
                let use_ = self
                    .block_uses_by_expression
                    .get(&Expr::AnyExpr(binding.expression(ast)).raw())
                    .cloned();
                let exact = match &use_ {
                    Some(u) => {
                        binding
                            .target()
                            .is_some_and(|t| Arc::ptr_eq(&t, &u.r#use().target))
                            && Arc::ptr_eq(&u.consumer, &self.definition_of(site.owner())?.r#ref)
                    }
                    None => false,
                };
                let (Some(use_), true) = (use_, exact) else {
                    return Err(Raised::value_error(
                        "ANY requires its exact scheduled producer edge.",
                    ));
                };
                V::ProjectSQLAny(Arc::new(row::ProjectSQLAny {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: any,
                    r#use: use_.r#ref.clone(),
                    predicate: first(0)?,
                    evidence: checked,
                }))
            } else if matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                && any_references.contains_key(&node.raw())
            {
                self.any_reference(
                    site,
                    scope,
                    node,
                    node_ref.clone(),
                    value_type,
                    &any_references[&node.raw()],
                    &any_bindings,
                )?
            } else if matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                || terminal_ids.contains(&node.raw())
            {
                let reference = references.get(&node.raw()).ok_or_else(key_error)?;
                let key = if let Some(qualify) = qualify_site {
                    let SiteReference::Window(window) = reference else {
                        return Err(assertion());
                    };
                    Some(PortKey::Stage(windows::qualify_target(
                        ast,
                        &qualify.evidence,
                        window,
                        qualify.aggregate.as_deref(),
                    )?))
                } else if let (true, Some(aggregate)) = (result_site, aggregate_site) {
                    let SiteReference::Row(
                        result @ (Reference::ProjectJoinedSatisfyingAggregateReference(_)
                        | Reference::ProjectJoinedSatisfyingOutputReference(_)
                        | Reference::ProjectRelationClauseDependencyFact(_)
                        | Reference::Expression(_)),
                    ) = reference
                    else {
                        return Err(Raised::value_error(
                            "Satisfying site requires a retained result reference.",
                        ));
                    };
                    Some(PortKey::Stage(StageKey::ResultKey(
                        aggregation::result_key(ast, aggregate, result)?,
                    )))
                } else {
                    reference.key()?
                };
                let port = key.and_then(|key| scope.port(&key)).ok_or_else(|| {
                    Raised::value_error("Expression reference is outside its exact stage context.")
                })?;
                let symbol = scope.symbol(
                    &port,
                    "Expression symbol is outside its exact SELECT scope.",
                )?;
                match (
                    qualify_site,
                    aggregate_site.filter(|_| result_site),
                    reference,
                ) {
                    (Some(qualify), _, SiteReference::Window(window)) => {
                        V::ProjectSQLWindowReference(Arc::new(windows::ProjectSQLWindowReference {
                            r#ref: node_ref.clone(),
                            site: qualify.clone(),
                            expression: node,
                            value_type,
                            reference: window.clone(),
                            port,
                            symbol,
                        }))
                    }
                    (None, Some(aggregate), SiteReference::Row(result)) => {
                        V::ProjectSQLResultReference(Arc::new(
                            aggregation::ProjectSQLResultReference {
                                r#ref: node_ref.clone(),
                                site: aggregate.clone(),
                                expression: node,
                                value_type,
                                reference: result.clone(),
                                port,
                                symbol,
                            },
                        ))
                    }
                    (
                        None,
                        None,
                        SiteReference::Row(Reference::ProjectModuleExpressionReferenceFact(fact)),
                    ) => V::ProjectSQLReference(Arc::new(row::ProjectSQLReference {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: name_or_dotted(node)?,
                        reference: fact.clone(),
                        port,
                        symbol,
                    })),
                    (None, None, SiteReference::Match(reference)) => {
                        V::ProjectSQLMatchReference(Arc::new(row::ProjectSQLMatchReference {
                            r#ref: node_ref.clone(),
                            site: site.clone(),
                            value_type,
                            expression: name_or_dotted(node)?,
                            reference: reference.clone(),
                            port,
                            symbol,
                        }))
                    }
                    (
                        None,
                        None,
                        SiteReference::Row(Reference::ProjectJoinedNamespaceReferenceResolution(
                            reference,
                        )),
                    ) => V::ProjectSQLJoinedReference(Arc::new(row::ProjectSQLJoinedReference {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: name_or_dotted(node)?,
                        reference: reference.clone(),
                        port,
                        symbol,
                    })),
                    _ => return Err(assertion()),
                }
            } else if let Expr::CallExpr(call) = node {
                match aggregate_site {
                    Some(aggregate)
                        if aggregate.role == row::ProjectSQLExpressionRole::AggregateArgument =>
                    {
                        let symbol = _callable_symbol(ast, call).ok_or_else(|| {
                            Raised::value_error("Aggregate scalar call lacks canonical authority")
                        })?;
                        V::ProjectSQLAggregateArgumentCall(Arc::new(
                            aggregation::ProjectSQLAggregateArgumentCall {
                                r#ref: node_ref.clone(),
                                site: aggregate.clone(),
                                expression: call,
                                value_type,
                                callee_symbol: symbol,
                                arguments: children.clone(),
                            },
                        ))
                    }
                    _ => {
                        let symbol = _callable_symbol(ast, call).ok_or_else(|| {
                            Raised::value_error("Scalar call lacks canonical callable authority")
                        })?;
                        V::ProjectSQLScalarCall(Arc::new(row::ProjectSQLScalarCall {
                            r#ref: node_ref.clone(),
                            site: site.clone(),
                            value_type,
                            expression: call,
                            callee_symbol: symbol,
                            arguments: children.clone(),
                        }))
                    }
                }
            } else if let Expr::UnaryExpr(id) = node {
                V::ProjectSQLUnary(Arc::new(row::ProjectSQLUnary {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    operand: first(0)?,
                }))
            } else if let Expr::BinaryExpr(id) = node {
                V::ProjectSQLBinary(Arc::new(row::ProjectSQLBinary {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    left: first(0)?,
                    right: first(1)?,
                }))
            } else if let Expr::ComparisonExpr(id) = node {
                V::ProjectSQLComparison(Arc::new(row::ProjectSQLComparison {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    left: first(0)?,
                    right: first(1)?,
                }))
            } else if let Expr::IsNullExpr(id) = node {
                V::ProjectSQLIsNull(Arc::new(row::ProjectSQLIsNull {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    value: first(0)?,
                }))
            } else if let Expr::BetweenExpr(id) = node {
                V::ProjectSQLBetween(Arc::new(row::ProjectSQLBetween {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    value: first(0)?,
                    lower: first(1)?,
                    upper: first(2)?,
                }))
            } else if let Expr::ConditionalExpr(id) = node {
                V::ProjectSQLConditional(Arc::new(row::ProjectSQLConditional {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    when_true: first(0)?,
                    condition: first(1)?,
                    when_false: first(2)?,
                }))
            } else if let Expr::MembershipExpr(id) = node {
                V::ProjectSQLMembership(Arc::new(row::ProjectSQLMembership {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    value: first(0)?,
                    options: children.iter().skip(1).cloned().collect(),
                }))
            } else if matches!(
                node,
                Expr::RelationExistsExpr(_)
                    | Expr::RelationScalarExpr(_)
                    | Expr::RelationMembershipExpr(_)
            ) {
                let block_use = match self.block_uses_by_expression.get(&node.raw()) {
                    Some(u)
                        if Arc::ptr_eq(&u.consumer, &self.definition_of(site.owner())?.r#ref) =>
                    {
                        u.clone()
                    }
                    _ => {
                        return Err(Raised::value_error(
                            "Block read lacks its exact expression block use.",
                        ));
                    }
                };
                let value = match node {
                    Expr::RelationExistsExpr(id) => {
                        V::ProjectSQLRelationExists(Arc::new(row::ProjectSQLRelationExists {
                            r#ref: node_ref.clone(),
                            site: site.clone(),
                            value_type,
                            expression: id,
                            r#use: block_use.r#ref.clone(),
                        }))
                    }
                    Expr::RelationScalarExpr(id) => {
                        V::ProjectSQLRelationScalar(Arc::new(row::ProjectSQLRelationScalar {
                            r#ref: node_ref.clone(),
                            site: site.clone(),
                            value_type,
                            expression: id,
                            r#use: block_use.r#ref.clone(),
                        }))
                    }
                    Expr::RelationMembershipExpr(id) => V::ProjectSQLRelationMembership(Arc::new(
                        row::ProjectSQLRelationMembership {
                            r#ref: node_ref.clone(),
                            site: site.clone(),
                            value_type,
                            expression: id,
                            value: first(0)?,
                            r#use: block_use.r#ref.clone(),
                        },
                    )),
                    _ => return Err(assertion()),
                };
                self.capture_reads(
                    address(&block_use.edge),
                    scope.stage_ports(),
                    &node_ref,
                    &site_block,
                )?;
                value
            } else if let Expr::CapturedFieldExpr(id) = node {
                let captured = match self.captured_by_expression.get(&node.raw()) {
                    Some(c)
                        if Arc::ptr_eq(&c.capture.capture.inner, site.owner())
                            && c.capture.capture.ordinal == i64::from(ast.get(id).ordinal) =>
                    {
                        c.clone()
                    }
                    _ => {
                        return Err(Raised::value_error(
                            "Captured field read lacks its capture edge.",
                        ));
                    }
                };
                V::ProjectSQLCapturedField(Arc::new(row::ProjectSQLCapturedField {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    capture: self
                        .capture_refs
                        .get(&address(&captured.capture))
                        .ok_or_else(key_error)?
                        .clone(),
                    position: captured.position,
                }))
            } else if let Expr::CastExpr(id) = node {
                V::ProjectSQLCast(Arc::new(row::ProjectSQLCast {
                    r#ref: node_ref.clone(),
                    site: site.clone(),
                    value_type,
                    expression: id,
                    value: first(0)?,
                }))
            } else {
                return Err(Raised::value_error(
                    "Unsupported contextual expression variant.",
                ));
            };
            if self.expressions.len() == max_expressions() {
                return Err(Raised::new(TOO_LARGE, "The plan has too many expressions."));
            }
            self.expressions.push(value);
            for (position, child) in children.into_iter().enumerate() {
                self.operands
                    .push(Arc::new(row::ProjectSQLExpressionOperand {
                        r#ref: self.refs.next(K::Operand),
                        site: site.clone(),
                        parent: node_ref.clone(),
                        position: position as i64,
                        child,
                    }));
            }
        }
        node_refs
            .get(&source_expression.raw())
            .cloned()
            .ok_or_else(key_error)
    }

    /// The ANY-reference branch of `expression` (py: lines 3176-3225).
    #[allow(clippy::too_many_arguments)]
    fn any_reference(
        &self,
        site: &row::ProjectSQLSite,
        scope: &Scope<'_>,
        node: Expr,
        node_ref: Ref,
        value_type: Arc<pietto_semantic::semantic::model::ValueType>,
        checked: &Arc<pietto_project_core::_project::existence_values::ProjectAnyReference>,
        any_bindings: &HashMap<
            usize,
            Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>,
        >,
    ) -> Result<row::ProjectSQLExpression, Raised> {
        use pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue as T;
        use pietto_project_core::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as B;
        use pietto_project_core::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts as A;
        use pietto_project_core::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 as F;
        let ast = self.ast;
        let target = checked.target();
        let mut local_use = None;
        let mut position = None;
        let mut outer_port = None;
        if let Some(T::ProjectAnyField(field)) = &target
            && let B::ProjectAnyRowBinding(binding) = &field.binding
        {
            let scope_value = any_bindings.get(&address(binding));
            let use_ = self
                .block_uses_by_expression
                .get(&Expr::AnyExpr(binding.expression(ast)).raw());
            let (Some(scope_value), Some(use_)) = (scope_value, use_) else {
                return Err(Raised::value_error(
                    "ANY field lost its lexical input occurrence.",
                ));
            };
            let Some(schema) = &scope_value.input.schema else {
                return Err(Raised::value_error(
                    "ANY field lost its lexical input occurrence.",
                ));
            };
            let evidence = field.evidence();
            let candidates: Vec<usize> = schema
                .fields
                .values()
                .enumerate()
                .filter(|(_, f)| Arc::ptr_eq(f, &evidence))
                .map(|(i, _)| i)
                .collect();
            let [candidate] = candidates.as_slice() else {
                return Err(Raised::value_error(
                    "ANY field requires one exact producer field.",
                ));
            };
            local_use = Some(use_.r#ref.clone());
            position = Some(*candidate as i64);
        } else {
            let key = match &target {
                Some(T::ProjectAnyField(field)) => Some(match &field.source_field {
                    F::ProjectRowField(f) => PortKey::Stage(StageKey::ProjectRowField(f.clone())),
                    F::ProjectJoinConditionField(f) => PortKey::Match(f.clone()),
                    F::ProjectScalarEnvironmentField(f) => {
                        PortKey::Stage(StageKey::ProjectScalarEnvironmentField(f.clone()))
                    }
                }),
                Some(T::ProjectAnyLetValue(value)) => {
                    Some(PortKey::Stage(match &value.authority {
                        A::ProjectJoinedLetValue(joined) => {
                            StageKey::ProjectJoinedLetOccurrence(joined.occurrence.clone())
                        }
                        A::ProjectRelationLetScopeFacts(_) => StageKey::LetBinding(value.binding),
                    }))
                }
                None => None,
            };
            let port = key.and_then(|key| scope.port(&key)).ok_or_else(|| {
                Raised::value_error("ANY capture requires its exact current row port.")
            })?;
            outer_port = Some(port);
        }
        let value = row::ProjectSQLAnyReference {
            r#ref: node_ref,
            site: site.clone(),
            value_type,
            expression: name_or_dotted(node)?,
            reference: checked.clone(),
            r#use: local_use,
            position,
            port: outer_port,
        };
        value.__post_init__()?;
        Ok(row::ProjectSQLExpression::ProjectSQLAnyReference(Arc::new(
            value,
        )))
    }

    /// py: line 3520 (`join_body`): the definition's JOIN chain, then its post-JOIN tail.
    pub(super) fn join_body(
        &mut self,
        definition: &Arc<ProjectSQLDefinition>,
        authority: &row::ProjectSQLJoinedRowAuthority,
    ) -> Result<
        (
            Arc<joining::ProjectSQLJoinTail>,
            Vec<(StageKey, Ref, crate::py::ProjectRowFieldOrValueType)>,
        ),
        Raised,
    > {
        use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
        use crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf as J;
        use ProjectSQLPlanRefKind as K;
        use joining::ProjectSQLJoinRows as Rows;
        use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
        use pietto_project_core::_project::project_scalar_references::ProjectScalarSourceField as Source;
        use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
        let ast = self.ast;
        let entry = &definition.entry;
        let owner = entry_owner(entry);
        let images = joining::join_images(&as_entry(entry))?;
        let mut local_joins: Vec<Arc<joining::ProjectSQLJoin>> = Vec::new();
        let field_name = |field: &F| match field {
            F::ProjectIROutputFieldOccurrence(f) => f.evidence.name.clone(),
            F::ProjectIRJoinedRowField(f) => f.evidence.name.clone(),
        };
        for (position, image) in images.iter().enumerate() {
            let join_ref = self.refs.next(K::Join);
            let mut local_symbols = Symbols::new();
            let mut input_values: Vec<Arc<joining::ProjectSQLJoinInput>> = Vec::new();
            let mut matching_ports: Vec<Arc<joining::ProjectSQLJoinPort>> = Vec::new();
            let keys = joining::condition_field_keys(image)?;
            for (ordinal, source) in image.inputs.iter().enumerate() {
                let previous = joining::input_predecessor(source, &images[..position])?;
                let producer = source
                    .producer
                    .as_ref()
                    .map(|p| self.definition_of(p).cloned())
                    .transpose()?;
                let previous_join = previous
                    .as_ref()
                    .map(|p| {
                        self.joins_by_image
                            .get(&address(p))
                            .cloned()
                            .ok_or_else(key_error)
                    })
                    .transpose()?;
                let upstream_ports: Vec<(Ref, F)> = if let Some(producer) = &producer {
                    if !Arc::ptr_eq(&source.r#use.output, &active_occurrence(&producer.entry)) {
                        return Err(Raised::value_error(
                            "External JOIN input must use its exact active producer.",
                        ));
                    }
                    producer
                        .exports
                        .iter()
                        .map(|p| {
                            (
                                p.r#ref.clone(),
                                F::ProjectIROutputFieldOccurrence(p.field.clone()),
                            )
                        })
                        .collect()
                } else {
                    let previous_join = previous_join.as_ref().ok_or_else(assertion)?;
                    previous_join
                        .outputs
                        .iter()
                        .map(|p| {
                            let port = self.join_ports_by_ref.get(p).ok_or_else(key_error)?;
                            Ok((port.r#ref.clone(), port.field.clone()))
                        })
                        .collect::<Result<_, Raised>>()?
                };
                if upstream_ports.len() != source.source_properties.fields.len() {
                    return Err(Raised::value_error(
                        "JOIN input must preserve every current field image.",
                    ));
                }
                let input_ref = self.refs.next(K::JoinInput);
                let mut local = Vec::new();
                let input_keys = keys
                    .get(ordinal)
                    .ok_or_else(|| Raised::new("IndexError", "list index out of range"))?;
                strict_zip(&[
                    upstream_ports.len(),
                    source.source_properties.fields.len(),
                    input_keys.len(),
                ])?;
                for (index, ((port, field), (original, key))) in upstream_ports
                    .iter()
                    .zip(source.source_properties.fields.iter().zip(input_keys))
                    .enumerate()
                {
                    let key = match key {
                        Some(key) => J::ProjectJoinConditionField(key.clone()),
                        None => match field {
                            F::ProjectIROutputFieldOccurrence(f) => {
                                J::ProjectIROutputFieldOccurrence(f.clone())
                            }
                            F::ProjectIRJoinedRowField(f) => J::ProjectIRJoinedRowField(f.clone()),
                        },
                    };
                    let value = Arc::new(joining::ProjectSQLJoinPort {
                        r#ref: self.refs.next(K::JoinPort),
                        block: join_ref.clone(),
                        kind: joining::ProjectSQLJoinPortKind::Match,
                        position: index as i64,
                        input: Some(input_ref.clone()),
                        source: port.clone(),
                        original: F::ProjectIROutputFieldOccurrence(original.clone()),
                        field: field.clone(),
                        key,
                        nulling: match field {
                            F::ProjectIRJoinedRowField(f) => f.nulling_joins.clone(),
                            F::ProjectIROutputFieldOccurrence(_) => Vec::new(),
                        },
                    });
                    self.join_ports.push(value.clone());
                    local.push(value.clone());
                    matching_ports.push(value.clone());
                    self.join_ports_by_ref
                        .insert(value.r#ref.clone(), value.clone());
                    let symbol = Arc::new(ProjectSQLSymbol {
                        r#ref: self.refs.next(K::Symbol),
                        scope: join_ref.clone(),
                        namespace: ProjectSQLSymbolNamespace::FieldPort,
                        position: local_symbols.len() as i64,
                        subject: value.r#ref.clone(),
                        label: field_name(field),
                    });
                    local_symbols.insert(value.r#ref.clone(), symbol.clone());
                    self.symbols.push(symbol);
                }
                let bound_use = self.uses_by_image.get(&address(source));
                let value = Arc::new(joining::ProjectSQLJoinInput {
                    r#ref: input_ref,
                    join: join_ref.clone(),
                    ordinal: ordinal as i64,
                    source: source.clone(),
                    producer: producer.as_ref().map(|p| p.r#ref.clone()),
                    predecessor: previous_join.as_ref().map(|p| p.r#ref.clone()),
                    binding_use: bound_use.map(|u| u.r#ref.clone()),
                    ports: local.iter().map(|p| p.r#ref.clone()).collect(),
                });
                self.join_inputs.push(value.clone());
                input_values.push(value);
            }
            // A right input that executes a capturing let completes its capture records
            // with this JOIN's left input ports (LATERAL).
            let right = image
                .inputs
                .get(1)
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
            for edge in self.capture_edges.clone() {
                use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
                if !matches!(&edge.checkpoint.read, R::ProjectIRJoinInputCorrespondence(read) if Arc::ptr_eq(read, right))
                {
                    continue;
                }
                let left: Vec<_> = input_values[0]
                    .ports
                    .iter()
                    .map(|p| self.join_ports_by_ref.get(p).cloned().ok_or_else(key_error))
                    .collect::<Result<_, _>>()?;
                let found = lateral_capture_ports(&edge, &left).ok_or_else(|| {
                    Raised::value_error("LATERAL capture lacks its left input ports.")
                })?;
                self.captures.push(Arc::new(ProjectSQLCapture {
                    r#ref: self.capture_refs[&address(&edge)].clone(),
                    inner: self.definition_of(&edge.capture.inner)?.r#ref.clone(),
                    outer: self.definition_of(&edge.capture.outer)?.r#ref.clone(),
                    read: py_index(&input_values, 1)?.r#ref.clone(),
                    block: join_ref.clone(),
                    ports: found,
                    edge: edge.clone(),
                }));
            }
            let context = joining::ProjectSQLMatchContext::new(
                join_ref.clone(),
                matching_ports.clone(),
                local_symbols.values().cloned().collect(),
            )?;
            let mut current_site = None;
            let mut on = None;
            let condition = &image.condition;
            if condition.expression.is_some() {
                let clause = ast
                    .get(condition.r#use.clause)
                    .on_clause
                    .ok_or_else(assertion)?;
                let match_site = Arc::new(row::ProjectSQLMatchSite {
                    r#ref: self.refs.next(K::ExpressionSite),
                    owner: owner.clone(),
                    block: join_ref.clone(),
                    role: row::ProjectSQLExpressionRole::Match,
                    ordinal: condition.r#use.identity.join_position,
                    occurrence: clause,
                    evidence: condition.clone(),
                    references: condition.references.clone(),
                });
                let site = row::ProjectSQLSite::ProjectSQLMatchSite(match_site.clone());
                self.sites.push(site.clone());
                on = Some(self.expression(
                    &site,
                    &Scope::Match {
                        ports: &matching_ports,
                        symbols: &local_symbols,
                        context: &context,
                    },
                )?);
                current_site = Some(match_site);
            }
            let mut output_ports = Vec::new();
            let fields = &image.output.row_shape.fields;
            let original_fields = &image.source.output.row_shape.fields;
            strict_zip(&[fields.len(), original_fields.len()])?;
            for (index, (field, original)) in fields.iter().zip(original_fields).enumerate() {
                let value = Arc::new(joining::ProjectSQLJoinPort {
                    r#ref: self.refs.next(K::JoinPort),
                    block: join_ref.clone(),
                    kind: joining::ProjectSQLJoinPortKind::Output,
                    position: index as i64,
                    input: None,
                    source: py_index(&matching_ports, index as i64)?.r#ref.clone(),
                    original: F::ProjectIRJoinedRowField(original.clone()),
                    field: F::ProjectIRJoinedRowField(field.clone()),
                    key: J::ProjectIRJoinedRowField(field.clone()),
                    nulling: field.nulling_joins.clone(),
                });
                self.join_ports.push(value.clone());
                output_ports.push(value.clone());
                self.join_ports_by_ref
                    .insert(value.r#ref.clone(), value.clone());
                let symbol = Arc::new(ProjectSQLSymbol {
                    r#ref: self.refs.next(K::Symbol),
                    scope: join_ref.clone(),
                    namespace: ProjectSQLSymbolNamespace::FieldPort,
                    position: local_symbols.len() as i64,
                    subject: value.r#ref.clone(),
                    label: field.evidence.name.clone(),
                });
                local_symbols.insert(value.r#ref.clone(), symbol.clone());
                self.symbols.push(symbol);
            }
            let kind = image.source.r#use.kind(ast);
            let rows = match kind {
                Kind::Inner => Rows::MatchedPairs,
                Kind::Left => Rows::LeftPreserved,
                Kind::Cross => Rows::CartesianPairs,
                Kind::Right => Rows::RightPreserved,
                Kind::Full => Rows::BothPreserved,
                Kind::Semi => Rows::LeftExists,
                Kind::Anti => Rows::LeftNotExists,
            };
            let C::ProjectIRCompletedQueryBlockOutput(completed_entry) = entry else {
                return Err(Raised::new("AttributeError", "join_prefix"));
            };
            let properties = if completed_entry.join_prefix.is_none() {
                image.source_properties.clone()
            } else {
                use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as O;
                _one(
                        &completed_entry
                            .join_properties
                            .iter()
                            .filter(|p| matches!(&p.relational.output, O::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, &image.output)))
                            .map(|p| p.relational.clone())
                            .collect::<Vec<_>>(),
                        "JOIN properties",
                    )?
            };
            let value = Arc::new(joining::ProjectSQLJoin {
                r#ref: join_ref,
                definition: definition.r#ref.clone(),
                position: position as i64,
                source: image.clone(),
                kind,
                rows,
                inputs: (
                    py_index(&input_values, 0)?.r#ref.clone(),
                    py_index(&input_values, 1)?.r#ref.clone(),
                ),
                outputs: output_ports.iter().map(|p| p.r#ref.clone()).collect(),
                // No authored JOIN matches by relationship equalities.
                equalities: Vec::new(),
                on,
                site: current_site,
                properties,
            });
            self.joins.push(value.clone());
            local_joins.push(value.clone());
            self.joins_by_image.insert(address(image), value);
        }
        let environment = &authority.binding_environment;
        let final_ = _one(
            &local_joins
                .iter()
                .filter(|join| {
                    Arc::ptr_eq(
                        &join.source.source.output,
                        &environment.row_source.final_output,
                    )
                })
                .cloned()
                .collect::<Vec<_>>(),
            "post-JOIN output",
        )?;
        let fields = &environment.visible_fields;
        let sources = &final_.source.source.output.row_shape.fields;
        strict_zip(&[sources.len(), final_.outputs.len()])?;
        let mut images_by_source = HashMap::new();
        for (source, port) in sources.iter().zip(&final_.outputs) {
            images_by_source.insert(
                address(source),
                self.join_ports_by_ref
                    .get(port)
                    .ok_or_else(key_error)?
                    .clone(),
            );
        }
        let outputs: Vec<Arc<joining::ProjectSQLJoinPort>> = fields
            .iter()
            .map(|field| match &field.source_field {
                Source::ProjectIRJoinedRowField(source) => images_by_source
                    .get(&address(source))
                    .cloned()
                    .ok_or_else(key_error),
                _ => Err(key_error()),
            })
            .collect::<Result<_, _>>()?;
        let tail_source = joining::joined_tail(&as_entry(entry)).ok_or_else(assertion)?;
        let boundary = Arc::new(joining::ProjectSQLJoinTail {
            r#ref: self.refs.next(K::JoinTail),
            definition: definition.r#ref.clone(),
            join: final_.r#ref.clone(),
            source: tail_source,
            fields: fields.clone(),
            ports: outputs.iter().map(|p| p.r#ref.clone()).collect(),
        });
        self.join_tails.push(boundary.clone());
        strict_zip(&[fields.len(), outputs.len()])?;
        let carried = fields
            .iter()
            .zip(&outputs)
            .map(|(field, port)| {
                (
                    StageKey::ProjectScalarEnvironmentField(field.clone()),
                    port.r#ref.clone(),
                    crate::py::ProjectRowFieldOrValueType::ValueType(field.value_type.clone()),
                )
            })
            .collect();
        Ok((boundary, carried))
    }
}

/// `site.block`.
fn site_block(site: &row::ProjectSQLSite) -> &Ref {
    use row::ProjectSQLSite as S;
    match site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
        S::ProjectSQLMatchSite(s) => &s.block,
        S::ProjectSQLAggregateSite(s) => &s.block,
        S::ProjectSQLQualifySite(s) => &s.block,
    }
}

/// `site.occurrence.expression` of a row or QUALIFY site (a let's value, a WHERE predicate,
/// a selected item's expression or the QUALIFY predicate).
fn site_occurrence_expression(ast: &Ast, site: &row::ProjectSQLSite) -> Result<Expr, Raised> {
    use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
    use row::ProjectSQLSite as S;
    let occurrence = match site {
        S::ProjectSQLExpressionSite(s) => &s.occurrence,
        S::ProjectSQLJoinedSite(s) => &s.occurrence,
        S::ProjectSQLQualifySite(s) => return Ok(ast.get(s.occurrence).expression),
        _ => return Err(assertion()),
    };
    Ok(match occurrence {
        O::LetBinding(id) => ast.get(*id).expression,
        O::WhereClause(id) => ast.get(*id).expression,
        O::SelectItem(id) => ast.get(*id).expression,
        O::OrderItem(id) => ast.get(*id).expression,
    })
}

/// The operator's kind when it is a logical operator kind (`operator.kind is K.X` tests).
fn logical_kind(
    operator: &crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c,
) -> Option<pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind> {
    use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as O;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind as Q;
    match operator {
        O::ProjectIRLogicalOperatorOccurrence(o) => Some(o.kind),
        O::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.kind {
            Q::ProjectIRLogicalOperatorKind(kind) => Some(*kind),
            Q::ProjectIRQueryBlockOperatorExtensionKind(_) => None,
        },
    }
}

/// `id(source)` of a window source.
fn source_id(source: &windows::Source) -> usize {
    use windows::Source as W;
    match source {
        W::ProjectModuleWindowOutputFact(s) => address(s),
        W::ProjectConcreteWindowComputation(s) => address(s),
        W::ProjectNoJoinHiddenWindowComputation(s) => address(s),
    }
}

/// `selected.item` of a selected window.
fn selected_item(selected: &windows::Selected) -> NodeId {
    use windows::Selected as W;
    match selected {
        W::ProjectModuleWindowOutputFact(s) => s.item.raw(),
        W::ProjectSelectedWindowResultBinding(s) => s.item.raw(),
    }
}

/// `windows.analysis(source)`'s validated specification and resolved named use.
fn analysis_specification(
    analysis: &windows::Analysis,
) -> (
    Arc<pietto_semantic::semantic::window_semantics::ValidatedWindowSpecification>,
    Option<Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowUse>>,
) {
    use windows::Analysis as A;
    match analysis {
        A::WindowExpressionAnalysis(a) => (
            a.validated_specification.clone(),
            a.resolved_named_use.clone(),
        ),
        A::AggregateWindowAnalysis(a) => (
            a.validated_specification.clone(),
            a.resolved_named_use.clone(),
        ),
        A::WindowComputationAnalysis(a) => (
            a.validated_specification.clone(),
            a.resolved_named_use.clone(),
        ),
        A::AggregateWindowComputation(a) => (
            a.validated_specification.clone(),
            a.resolved_named_use.clone(),
        ),
    }
}

/// The SELECT item an aggregate occurrence belongs to (`source.item`).
fn aggregate_item(source: &aggregation::Aggregate) -> crate::py::SelectItemOrSatisfyingClause {
    use aggregation::Aggregate as A;
    crate::py::SelectItemOrSatisfyingClause::SelectItem(match source {
        A::ProjectAggregateExpressionAnalysis(a) => a.item,
        A::ProjectJoinedAggregateOccurrence(a) => a.item,
    })
}

/// One row-site's evidence and references, by authority kind (the `site` closure's
/// `evidence` and `references` arguments).
enum RowEvidence {
    Row(
            row::ProjectSQLScalarEvidence,
            Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
        ),
        Joined(
            crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155,
            Vec<crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29>,
        ),
    }

fn joined_resolutions(
    resolutions: &[pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution],
) -> Vec<
    crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29,
> {
    use crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 as J;
    resolutions
        .iter()
        .map(|r| J::ProjectJoinedNamespaceReferenceResolution(r.clone()))
        .collect()
}

impl<'a> PlanBuild<'a> {
    /// py: line 3835 (`site`): an ordinary or joined row expression site of one block.
    fn row_site(
        &mut self,
        authority: &crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority,
        owner: &Arc<ProjectDeclarationOccurrence>,
        block: &Ref,
        role: row::ProjectSQLExpressionRole,
        index: i64,
        occurrence: crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
        evidence: RowEvidence,
    ) -> Result<row::ProjectSQLSite, Raised> {
        use crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155 as J;
        use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as A;
        let r#ref = self.refs.next(ProjectSQLPlanRefKind::ExpressionSite);
        let site = match (authority, evidence) {
            (A::ProjectSQLJoinedRowAuthority(_), RowEvidence::Joined(evidence, references)) => {
                let namespace = match &evidence {
                    J::ProjectJoinedLetValue(v) => v.namespace.clone(),
                    J::ProjectConcreteJoinedNamespaceExpression(v) => v.namespace.clone(),
                    // shortcut: a joined carry fact always keeps its namespace; None would be a broken fact.
                    J::ProjectModuleNestedCarryFact(v) => {
                        v.namespace.clone().ok_or_else(assertion)?
                    }
                };
                row::ProjectSQLSite::ProjectSQLJoinedSite(Arc::new(row::ProjectSQLJoinedSite {
                    r#ref,
                    owner: owner.clone(),
                    block: block.clone(),
                    role,
                    ordinal: index,
                    occurrence,
                    namespace,
                    evidence,
                    references,
                }))
            }
            (A::ProjectSQLRowAuthority(context), RowEvidence::Row(evidence, references)) => {
                let bindings = &context.let_scope.bindings;
                let let_prefix = if role == row::ProjectSQLExpressionRole::Let {
                    bindings[..(index.max(0) as usize).min(bindings.len())].to_vec()
                } else {
                    bindings.clone()
                };
                row::ProjectSQLSite::ProjectSQLExpressionSite(Arc::new(
                    row::ProjectSQLExpressionSite {
                        r#ref,
                        owner: owner.clone(),
                        block: block.clone(),
                        role,
                        ordinal: index,
                        occurrence,
                        input_schema: context.input_schema.clone(),
                        let_scope: context.let_scope.clone(),
                        let_prefix,
                        evidence,
                        references,
                    },
                ))
            }
            _ => return Err(assertion()),
        };
        self.sites.push(site.clone());
        Ok(site)
    }

    /// py: lines 3758-4508: one TABLE/QUERY definition's ordered SELECT blocks.
    pub(super) fn definition_body(
        &mut self,
        definition: &Arc<ProjectSQLDefinition>,
        orderings: &crate::_project::project_sql_plan_results::OrderIndex,
    ) -> Result<(), Raised> {
        use crate::_project::project_sql_plan_results as results;
        use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
        use crate::py::ProjectRowFieldOrValueType as Evidence;
        use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as A;
        use ProjectSQLPlanRefKind as K;
        use row::{
            ProjectSQLExpressionRole as Role, ProjectSQLStageKind as Stage,
            ProjectSQLStagePortKind as PortKind,
        };
        let ast = self.ast;
        let entry = &definition.entry;
        let owner = entry_owner(entry);
        // Source, set, VALUES, table-function and UNNEST bodies have no SELECT blocks; the
        // bindings admit only known definitions.
        let Some(authored) = select_def(ast, &owner.definition) else {
            return Ok(());
        };
        let authority = row::row_authority(ast, self.completed, entry)?.ok_or_else(assertion)?;
        let aggregate = aggregation::authority(ast, self.completed, entry)?;
        let window_view = windows::authority(entry)?;
        let window_by_item: HashMap<NodeId, windows::Selected> = window_view
            .iter()
            .flat_map(|view| view.selected.iter())
            .map(|selected| (selected_item(selected), selected.clone()))
            .collect();
        let mut windows_by_source: HashMap<usize, Arc<windows::ProjectSQLWindow>> = HashMap::new();
        let mut aggregate_ref: Option<Ref> = None;
        let mut aggregate_outgoing: Vec<Arc<row::ProjectSQLStagePort>> = Vec::new();
        let mut window_outgoing: Vec<Arc<row::ProjectSQLStagePort>> = Vec::new();
        let (boundary, mut carried, input_use, original_ports, mut predecessor) = match &authority {
            A::ProjectSQLJoinedRowAuthority(joined) => {
                let (boundary, carried) = self.join_body(definition, joined)?;
                let predecessor = boundary.join.clone();
                (
                    crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLJoinTail(boundary),
                    carried,
                    None,
                    HashMap::new(),
                    predecessor,
                )
            }
            A::ProjectSQLRowAuthority(context) => {
                let input_use = self
                    .uses_by_owner
                    .get(&definition.r#ref)
                    .ok_or_else(key_error)?
                    .clone();
                let boundary = self
                    .boundaries
                    .get(&definition.r#ref)
                    .ok_or_else(key_error)?
                    .clone();
                let input_keys = row::input_keys(entry, context, &input_use.ports)?;
                strict_zip(&[input_keys.len(), input_use.ports.len()])?;
                let original_ports: HashMap<usize, Arc<ProjectSQLPort>> = input_keys
                    .iter()
                    .zip(&input_use.ports)
                    .map(|(key, port)| (address(key), port.clone()))
                    .collect();
                let carried = input_keys
                    .iter()
                    .zip(&input_use.ports)
                    .map(|(key, port)| {
                        (
                            StageKey::ProjectRowField(key.clone()),
                            port.r#ref.clone(),
                            Evidence::ProjectRowField(port.field.evidence.clone()),
                        )
                    })
                    .collect();
                let predecessor = input_use.r#ref.clone();
                (
                    crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLBoundary(boundary),
                    carried,
                    Some(input_use),
                    original_ports,
                    predecessor,
                )
            }
        };
        let let_count = match &authority {
            A::ProjectSQLRowAuthority(a) => a.lets.len(),
            A::ProjectSQLJoinedRowAuthority(a) => a.lets.len(),
        };
        let mut stages: Vec<(Stage, usize)> = (0..let_count).map(|i| (Stage::Let, i)).collect();
        if authored.where_clause.is_some() {
            stages.push((Stage::Where, 0));
        }
        if let Some(aggregate) = &aggregate {
            stages.push((Stage::Aggregate, 0));
            if aggregate.satisfying.is_some() {
                stages.push((Stage::Satisfying, 0));
            }
        }
        if let Some(view) = &window_view {
            stages.push((Stage::Window, 0));
            if view.qualify.is_some() {
                stages.push((Stage::Qualify, 0));
            }
        }
        stages.push((Stage::Projection, 0));
        for (position, (kind, ordinal)) in stages.into_iter().enumerate() {
            let block_ref = self.refs.next(K::SelectBlock);
            let mut local_symbols = Symbols::new();
            let mut local_inputs = Vec::new();
            for (key, source, evidence) in &carried {
                local_inputs.push(self.stage_port(
                    &block_ref,
                    PortKind::Input,
                    key.clone(),
                    source.clone(),
                    evidence.clone(),
                    &mut local_symbols,
                )?);
            }
            let mut local_ports = LocalPorts::default();
            for port in &local_inputs {
                local_ports.insert(port.clone());
            }
            let stage_context = row::ProjectSQLStageContext::new(
                block_ref.clone(),
                local_inputs.clone(),
                local_symbols.values().cloned().collect(),
            )?;
            let mut produced = None;
            let mut current_site = None;
            match kind {
                Stage::Let => {
                    let (occurrence, evidence) = match &authority {
                        A::ProjectSQLJoinedRowAuthority(a) => {
                            let fact = &a.lets[ordinal];
                            (
                                    O::LetBinding(fact.occurrence.binding),
                                    RowEvidence::Joined(
                                        crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectJoinedLetValue(fact.clone()),
                                        joined_resolutions(&fact.resolutions),
                                    ),
                                )
                        }
                        A::ProjectSQLRowAuthority(a) => {
                            let fact = &a.lets[ordinal];
                            (
                                    O::LetBinding(fact.binding),
                                    RowEvidence::Row(
                                        row::ProjectSQLScalarEvidence::ProjectSQLOrdinaryEvidence(
                                            row::ProjectSQLOrdinaryEvidence::ProjectModuleLetBindingFact(fact.clone()),
                                        ),
                                        fact.references.clone(),
                                    ),
                                )
                        }
                    };
                    let site = self.row_site(
                        &authority,
                        &owner,
                        &block_ref,
                        Role::Let,
                        ordinal as i64,
                        occurrence,
                        evidence,
                    )?;
                    produced = Some(self.expression(
                        &site,
                        &Scope::Stage {
                            ports: &local_ports,
                            symbols: &local_symbols,
                            context: &stage_context,
                        },
                    )?);
                    current_site = Some(site);
                }
                Stage::Where => {
                    let clause = authored.where_clause.ok_or_else(assertion)?;
                    let evidence = match &authority {
                            A::ProjectSQLJoinedRowAuthority(a) => RowEvidence::Joined(
                                crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectConcreteJoinedNamespaceExpression(
                                    a.r#where.clone().ok_or_else(assertion)?,
                                ),
                                joined_resolutions(&a.where_references),
                            ),
                            A::ProjectSQLRowAuthority(a) => {
                                use crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression as W;
                                use row::ProjectSQLOrdinaryEvidence as E;
                                RowEvidence::Row(
                                    row::ProjectSQLScalarEvidence::ProjectSQLOrdinaryEvidence(
                                        match a.r#where.clone().ok_or_else(assertion)? {
                                            W::ProjectModuleWhereFact(f) => E::ProjectModuleWhereFact(f),
                                            W::ProjectNoJoinScalarExpression(f) => E::ProjectNoJoinScalarExpression(f),
                                        },
                                    ),
                                    a.where_references.clone(),
                                )
                            }
                        };
                    let site = self.row_site(
                        &authority,
                        &owner,
                        &block_ref,
                        Role::Where,
                        0,
                        O::WhereClause(clause),
                        evidence,
                    )?;
                    let predicate = self.expression(
                        &site,
                        &Scope::Stage {
                            ports: &local_ports,
                            symbols: &local_symbols,
                            context: &stage_context,
                        },
                    )?;
                    self.push_filter(
                            &site,
                            predicate,
                            pietto_project_core::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS.clone(),
                        )?;
                    current_site = Some(site);
                }
                Stage::Aggregate => {
                    let aggregate = aggregate.as_ref().ok_or_else(assertion)?;
                    let this_ref = self.refs.next(K::Aggregation);
                    aggregate_ref = Some(this_ref.clone());
                    aggregate_outgoing = Vec::new();
                    let mut local_keys = Vec::new();
                    let mut local_aggregates = Vec::new();
                    strict_zip(&[aggregate.keys.len(), aggregate.key_references.len()])?;
                    for (index, (key, references)) in aggregate
                        .keys
                        .iter()
                        .zip(&aggregate.key_references)
                        .enumerate()
                    {
                        let reference = py_index(references, 0)?;
                        let target = row::reference_key(&reference)?;
                        let input_port = target
                            .as_ref()
                            .and_then(|target| local_ports.get(target))
                            .cloned()
                            .ok_or_else(|| {
                                Raised::value_error(
                                    "Group key is outside the exact pre-aggregate input",
                                )
                            })?;
                        let key_ref = self.refs.next(K::GroupKey);
                        let value_type = match key {
                            aggregation::GroupKey::ProjectGroupKeyFact(k) => {
                                Evidence::ProjectRowField(k.input_field.clone())
                            }
                            aggregation::GroupKey::ProjectComputedGroupKeyFact(k) => {
                                Evidence::ValueType(k.value_type.clone())
                            }
                            aggregation::GroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                                Evidence::ValueType(k.value_type.clone())
                            }
                            aggregation::GroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                                Evidence::ValueType(k.value_type.clone())
                            }
                        };
                        let output_port = self.stage_port(
                            &block_ref,
                            PortKind::Export,
                            StageKey::ResultKey(aggregation::ResultKey::GroupKey(key.clone())),
                            key_ref.clone(),
                            value_type,
                            &mut local_symbols,
                        )?;
                        #[cfg(test)]
                        crate::_project::project_sql_plan_requirements::calls::hit(
                            "plan.aggregate_records",
                        );
                        self.group_keys
                            .push(Arc::new(aggregation::ProjectSQLGroupKey {
                                r#ref: key_ref.clone(),
                                aggregation: this_ref.clone(),
                                position: index as i64,
                                source: key.clone(),
                                reference,
                                input: input_port.r#ref.clone(),
                                result: output_port.r#ref.clone(),
                            }));
                        local_keys.push(key_ref);
                        aggregate_outgoing.push(output_port);
                    }
                    let mut aggregate_site_ordinal = 0;
                    strict_zip(&[
                        aggregate.aggregates.len(),
                        aggregate.argument_references.len(),
                    ])?;
                    for (index, (source, references)) in aggregate
                        .aggregates
                        .iter()
                        .zip(&aggregate.argument_references)
                        .enumerate()
                    {
                        let call = aggregation::aggregate_call(ast, source);
                        let mut arguments = Vec::new();
                        let mut order_by = Vec::new();
                        let argument_count = aggregation::arguments(ast, source)?.len();
                        let mut reference_position = 0;
                        for (child_position, child) in
                            authored_children(ast, source)?.into_iter().enumerate()
                        {
                            let evidence =
                                aggregation::argument_evidence(source).ok_or_else(assertion)?;
                            let normalized_child = _aggregate_child(
                                ast,
                                call,
                                child,
                                &argument_scalar_evidence(&evidence),
                            )?;
                            let leaves: Vec<Expr> =
                                row::scalar_nodes(ast, normalized_child, &[], &|_| false)?
                                    .into_iter()
                                    .filter(|node| {
                                        matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                                    })
                                    .collect();
                            let end = (reference_position + leaves.len()).min(references.len());
                            let child_references = &references[reference_position.min(end)..end];
                            let mut drift = child_references.len() != leaves.len();
                            if !drift {
                                for (reference, leaf) in child_references.iter().zip(&leaves) {
                                    if row::reference_expression(ast, reference)?.raw()
                                        != leaf.raw()
                                    {
                                        drift = true;
                                        break;
                                    }
                                }
                            }
                            if drift {
                                return Err(Raised::value_error(
                                    "Aggregate child references drift.",
                                ));
                            }
                            reference_position += leaves.len();
                            let site = Arc::new(aggregation::ProjectSQLAggregateSite {
                                    r#ref: self.refs.next(K::ExpressionSite),
                                    owner: owner.clone(),
                                    block: block_ref.clone(),
                                    role: Role::AggregateArgument,
                                    ordinal: aggregate_site_ordinal,
                                    occurrence: aggregate_item(source),
                                    expression: normalized_child,
                                    aggregation: this_ref.clone(),
                                    authority: aggregate.clone(),
                                    evidence: match evidence {
                                        crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53::ProjectAggregateExpressionAnalysis(v) => aggregation::Evidence::ProjectAggregateExpressionAnalysis(v),
                                        crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53::ProjectConcreteJoinedNamespaceExpression(v) => aggregation::Evidence::ProjectConcreteJoinedNamespaceExpression(v),
                                    },
                                    references: child_references.to_vec(),
                                });
                            let site = row::ProjectSQLSite::ProjectSQLAggregateSite(site);
                            self.sites.push(site.clone());
                            aggregate_site_ordinal += 1;
                            let child_ref = self.expression(
                                &site,
                                &Scope::Stage {
                                    ports: &local_ports,
                                    symbols: &local_symbols,
                                    context: &stage_context,
                                },
                            )?;
                            if child_position < argument_count {
                                arguments.push(child_ref);
                            } else {
                                order_by.push(child_ref);
                            }
                            current_site = Some(site);
                        }
                        if reference_position != references.len() {
                            return Err(Raised::value_error(
                                "Aggregate references have no authored child.",
                            ));
                        }
                        let value_ref = self.refs.next(K::Aggregate);
                        let value_type = aggregation::result_type(source);
                        let result_key = match aggregation::aggregate_key(ast, source) {
                            crate::py::SelectItemOrCallExpr::SelectItem(item) => {
                                aggregation::ResultKey::SelectItem(item)
                            }
                            crate::py::SelectItemOrCallExpr::CallExpr(call) => {
                                aggregation::ResultKey::CallExpr(call)
                            }
                        };
                        let output_port = self.stage_port(
                            &block_ref,
                            PortKind::Export,
                            StageKey::ResultKey(result_key),
                            value_ref.clone(),
                            Evidence::ValueType(value_type.clone()),
                            &mut local_symbols,
                        )?;
                        #[cfg(test)]
                        crate::_project::project_sql_plan_requirements::calls::hit(
                            "plan.aggregate_records",
                        );
                        self.aggregate_values
                            .push(Arc::new(aggregation::ProjectSQLAggregate {
                                r#ref: value_ref.clone(),
                                aggregation: this_ref.clone(),
                                position: index as i64,
                                source: source.clone(),
                                arguments,
                                order_by,
                                result: output_port.r#ref.clone(),
                                value_type,
                            }));
                        local_aggregates.push(value_ref);
                        aggregate_outgoing.push(output_port);
                    }
                    #[cfg(test)]
                    crate::_project::project_sql_plan_requirements::calls::hit(
                        "plan.aggregate_records",
                    );
                    let (sets, empty_input) =
                        aggregation::sets_and_empty_input(ast, authored.group_by_clause);
                    self.aggregate_stages
                        .push(Arc::new(aggregation::ProjectSQLAggregation {
                            r#ref: this_ref.clone(),
                            block: block_ref.clone(),
                            definition: definition.r#ref.clone(),
                            authority: aggregate.clone(),
                            mode: aggregate.mode,
                            keys: local_keys,
                            aggregates: local_aggregates,
                            inputs: local_inputs.iter().map(|p| p.r#ref.clone()).collect(),
                            results: aggregate_outgoing.iter().map(|p| p.r#ref.clone()).collect(),
                            empty_input,
                            sets,
                        }));
                    for source in &aggregate.risks {
                        #[cfg(test)]
                        crate::_project::project_sql_plan_requirements::calls::hit(
                            "plan.aggregate_records",
                        );
                        self.aggregate_risks
                            .push(Arc::new(aggregation::ProjectSQLAggregateRisk {
                                r#ref: self.refs.next(K::AggregateRisk),
                                aggregation: this_ref.clone(),
                                source: source.clone(),
                            }));
                    }
                }
                Stage::Satisfying => {
                    let aggregate = aggregate.as_ref().ok_or_else(assertion)?;
                    let (Some(satisfying), Some(this_ref), Some(clause)) = (
                        &aggregate.satisfying,
                        &aggregate_ref,
                        authored.satisfying_clause,
                    ) else {
                        return Err(assertion());
                    };
                    use crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo as Sat;
                    let site = row::ProjectSQLSite::ProjectSQLAggregateSite(Arc::new(
                        aggregation::ProjectSQLAggregateSite {
                            r#ref: self.refs.next(K::ExpressionSite),
                            owner: owner.clone(),
                            block: block_ref.clone(),
                            role: Role::Satisfying,
                            ordinal: 0,
                            occurrence: crate::py::SelectItemOrSatisfyingClause::SatisfyingClause(
                                clause,
                            ),
                            expression: ast.get(clause).expression,
                            aggregation: this_ref.clone(),
                            authority: aggregate.clone(),
                            evidence: match satisfying {
                                Sat::ProjectJoinedSatisfyingAnalysis(v) => {
                                    aggregation::Evidence::ProjectJoinedSatisfyingAnalysis(
                                        v.clone(),
                                    )
                                }
                                Sat::SatisfyingResultPredicateInfo(v) => {
                                    aggregation::Evidence::SatisfyingResultPredicateInfo(v.clone())
                                }
                            },
                            references: aggregate.satisfying_references.clone(),
                        },
                    ));
                    self.sites.push(site.clone());
                    let predicate = self.expression(
                        &site,
                        &Scope::Stage {
                            ports: &local_ports,
                            symbols: &local_symbols,
                            context: &stage_context,
                        },
                    )?;
                    self.push_filter(&site, predicate, aggregation::satisfying_effects(aggregate))?;
                    current_site = Some(site);
                }
                Stage::Window => {
                    let view = window_view.as_ref().ok_or_else(assertion)?;
                    window_outgoing = Vec::new();
                    for port in &local_inputs {
                        window_outgoing.push(self.stage_port(
                            &block_ref,
                            PortKind::Export,
                            port.key.clone(),
                            port.r#ref.clone(),
                            port.type_evidence.clone(),
                            &mut local_symbols,
                        )?);
                    }
                    let selected_sources: HashMap<usize, windows::Selected> = view
                        .selected
                        .iter()
                        .map(|item| (source_id(&windows::selected_source(item)), item.clone()))
                        .collect();
                    for (index, source) in windows::sources(view).into_iter().enumerate() {
                        let value = self.window(
                            definition,
                            entry,
                            &block_ref,
                            index,
                            source,
                            view,
                            aggregate.as_deref(),
                            &local_ports,
                            &local_inputs,
                            &selected_sources,
                            &mut local_symbols,
                        )?;
                        window_outgoing.push(value.1);
                        windows_by_source.insert(source_id(&value.0.source), value.0);
                    }
                }
                Stage::Qualify => {
                    let view = window_view.as_ref().ok_or_else(assertion)?;
                    let (Some(qualify), Some(clause)) = (&view.qualify, authored.qualify_clause)
                    else {
                        return Err(assertion());
                    };
                    let r#ref = self.refs.next(K::ExpressionSite);
                    let site = row::ProjectSQLSite::ProjectSQLQualifySite(Arc::new(
                        windows::ProjectSQLQualifySite {
                            r#ref,
                            owner: owner.clone(),
                            block: block_ref.clone(),
                            role: Role::Qualify,
                            ordinal: 0,
                            occurrence: clause,
                            evidence: qualify.clone(),
                            aggregate: aggregate.clone(),
                            references: windows::qualifier_references(ast, qualify)?,
                        },
                    ));
                    self.sites.push(site.clone());
                    let predicate = self.expression(
                        &site,
                        &Scope::Stage {
                            ports: &local_ports,
                            symbols: &local_symbols,
                            context: &stage_context,
                        },
                    )?;
                    let filter_ref = self.refs.next(K::Filter);
                    self.filters.push(Arc::new(row::ProjectSQLFilter {
                        r#ref: filter_ref,
                        site: filter_site(&site)?,
                        predicate,
                        retention_effects: windows::qualify_effects(qualify)?,
                    }));
                    current_site = Some(site);
                }
                Stage::Projection => {
                    let mut aggregate_position = 0;
                    let selections = match &authority {
                        A::ProjectSQLRowAuthority(a) => &a.selections,
                        A::ProjectSQLJoinedRowAuthority(a) => &a.selections,
                    };
                    strict_zip(&[selections.len(), definition.exports.len()])?;
                    for (index, (semantic, export)) in
                        selections.iter().zip(&definition.exports).enumerate()
                    {
                        if let Some(selected_window) = window_by_item.get(&semantic.item.raw()) {
                            let source = windows::selected_source(selected_window);
                            let value = windows_by_source
                                .get(&source_id(&source))
                                .ok_or_else(key_error)?
                                .clone();
                            let input_port = local_ports
                                .get(&StageKey::Source(source))
                                .ok_or_else(key_error)?
                                .clone();
                            self.window_projections.push(Arc::new(
                                windows::ProjectSQLWindowProjection {
                                    r#ref: self.refs.next(K::WindowProjection),
                                    window: value.r#ref.clone(),
                                    block: block_ref.clone(),
                                    semantic: semantic.clone(),
                                    source: selected_window.clone(),
                                    input: input_port.r#ref.clone(),
                                    export: export.r#ref.clone(),
                                },
                            ));
                        } else if matches!(
                            ast.get(semantic.item).expression,
                            Expr::CollectRelationExpr(_)
                        ) {
                            // PIE-S2803 admits a Collect read in ungrouped SELECTs only.
                            if aggregate.is_some() {
                                return Err(Raised::value_error(
                                    "A Collect read is no grouped value.",
                                ));
                            }
                            let value = self.collect(
                                definition,
                                &block_ref,
                                semantic,
                                export,
                                &stage_context,
                            )?;
                            self.collects.push(value);
                        } else if let Some(aggregate) = &aggregate {
                            let this_ref = aggregate_ref.clone().ok_or_else(assertion)?;
                            let source = py_index(&aggregate.outputs, aggregate_position)?;
                            let key = py_index(&aggregate.output_keys, aggregate_position)?;
                            aggregate_position += 1;
                            if let Some(composition) = aggregation::composition_fact(&source) {
                                let site = row::ProjectSQLSite::ProjectSQLAggregateSite(Arc::new(aggregation::ProjectSQLAggregateSite {
                                        r#ref: self.refs.next(K::ExpressionSite),
                                        owner: owner.clone(),
                                        block: block_ref.clone(),
                                        role: Role::Select,
                                        ordinal: index as i64,
                                        occurrence: crate::py::SelectItemOrSatisfyingClause::SelectItem(semantic.item),
                                        expression: composition.expression,
                                        aggregation: this_ref.clone(),
                                        authority: aggregate.clone(),
                                        evidence: aggregation::Evidence::ProjectAggregateCompositionResultFact(composition.clone()),
                                        references: aggregation::composition_references(ast, &composition)
                                            .into_iter()
                                            .map(Reference::Expression)
                                            .collect(),
                                    }));
                                self.sites.push(site.clone());
                                let root_expression = self.expression(
                                    &site,
                                    &Scope::Stage {
                                        ports: &local_ports,
                                        symbols: &local_symbols,
                                        context: &stage_context,
                                    },
                                )?;
                                self.push_projection(
                                    &block_ref,
                                    input_use.as_ref(),
                                    None,
                                    export,
                                    semantic,
                                    root_expression,
                                    &site,
                                )?;
                                current_site = Some(site);
                                continue;
                            }
                            let key = StageKey::ResultKey(key);
                            let input_port = match local_ports.get(&key) {
                                Some(port)
                                    if Arc::ptr_eq(&stage_context.lookup(&port.r#ref)?, port) =>
                                {
                                    port.clone()
                                }
                                _ => {
                                    return Err(Raised::value_error(
                                        "Aggregate projection lost its exact result port",
                                    ));
                                }
                            };
                            #[cfg(test)]
                            crate::_project::project_sql_plan_requirements::calls::hit(
                                "plan.aggregate_records",
                            );
                            self.aggregate_projections.push(Arc::new(
                                aggregation::ProjectSQLAggregateProjection {
                                    r#ref: self.refs.next(K::AggregateProjection),
                                    block: block_ref.clone(),
                                    aggregation: this_ref,
                                    semantic: semantic.clone(),
                                    source,
                                    input: input_port.r#ref.clone(),
                                    export: export.r#ref.clone(),
                                },
                            ));
                        } else {
                            let (evidence, direct) = match &authority {
                                A::ProjectSQLRowAuthority(a) => {
                                    use crate::py::ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26 as V;
                                    use row::{
                                        ProjectSQLOrdinaryEvidence as Ord,
                                        ProjectSQLScalarEvidence as E,
                                    };
                                    let references = a
                                        .selected_references
                                        .get(index)
                                        .ok_or_else(|| {
                                            Raised::new("IndexError", "tuple index out of range")
                                        })?
                                        .clone();
                                    let evidence = match a.selected_evidence.get(index).ok_or_else(
                                        || Raised::new("IndexError", "tuple index out of range"),
                                    )? {
                                        Some(V::ProjectModuleSelectExpressionFact(f)) => {
                                            E::ProjectSQLOrdinaryEvidence(
                                                Ord::ProjectModuleSelectExpressionFact(f.clone()),
                                            )
                                        }
                                        Some(V::ProjectNoJoinScalarExpression(f)) => {
                                            E::ProjectSQLOrdinaryEvidence(
                                                Ord::ProjectNoJoinScalarExpression(f.clone()),
                                            )
                                        }
                                        Some(V::ProjectModuleNestedCarryFact(f)) => {
                                            E::ProjectModuleNestedCarryFact(f.clone())
                                        }
                                        // shortcut: a retained ordinary SELECT always has its checked evidence.
                                        None => {
                                            return Err(Raised::new(
                                                "AttributeError",
                                                "'NoneType' object has no attribute 'expression'",
                                            ));
                                        }
                                    };
                                    let direct = match (
                                        ast.get(semantic.item).expression,
                                        references.as_slice(),
                                    ) {
                                        (
                                            Expr::NameExpr(_) | Expr::DottedNameExpr(_),
                                            [reference],
                                        ) => reference
                                            .input_field
                                            .as_ref()
                                            .and_then(|field| original_ports.get(&address(field)))
                                            .cloned(),
                                        _ => None,
                                    };
                                    (RowEvidence::Row(evidence, references), direct)
                                }
                                A::ProjectSQLJoinedRowAuthority(a) => {
                                    use crate::py::ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f as V;
                                    use crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155 as J;
                                    let references = a
                                        .selected_references
                                        .get(index)
                                        .ok_or_else(|| {
                                            Raised::new("IndexError", "tuple index out of range")
                                        })?
                                        .clone();
                                    let evidence = match a.selected_evidence.get(index).ok_or_else(
                                        || Raised::new("IndexError", "tuple index out of range"),
                                    )? {
                                        Some(V::ProjectConcreteJoinedNamespaceExpression(v)) => {
                                            J::ProjectConcreteJoinedNamespaceExpression(v.clone())
                                        }
                                        Some(V::ProjectModuleNestedCarryFact(v)) => {
                                            J::ProjectModuleNestedCarryFact(v.clone())
                                        }
                                        // shortcut: a retained joined SELECT always has its checked evidence.
                                        None => {
                                            return Err(Raised::new(
                                                "AttributeError",
                                                "'NoneType' object has no attribute 'namespace'",
                                            ));
                                        }
                                    };
                                    (RowEvidence::Joined(evidence, references), None)
                                }
                            };
                            let site = self.row_site(
                                &authority,
                                &owner,
                                &block_ref,
                                Role::Select,
                                index as i64,
                                O::SelectItem(semantic.item),
                                evidence,
                            )?;
                            let root_expression = self.expression(
                                &site,
                                &Scope::Stage {
                                    ports: &local_ports,
                                    symbols: &local_symbols,
                                    context: &stage_context,
                                },
                            )?;
                            self.push_projection(
                                &block_ref,
                                input_use.as_ref(),
                                direct.as_ref(),
                                export,
                                semantic,
                                root_expression,
                                &site,
                            )?;
                            current_site = Some(site);
                        }
                    }
                    for (index, item, evidence) in results::projected_keys(ast, entry, orderings)? {
                        let site = self.row_site(
                                &authority,
                                &owner,
                                &block_ref,
                                Role::Order,
                                index as i64,
                                O::OrderItem(item.item),
                                match evidence {
                                    results::KeyEvidence::Row(evidence, references) => {
                                        RowEvidence::Row(evidence, references)
                                    }
                                    results::KeyEvidence::Joined(evidence) => RowEvidence::Joined(
                                        crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectConcreteJoinedNamespaceExpression(evidence.clone()),
                                        joined_resolutions(&evidence.resolutions),
                                    ),
                                },
                            )?;
                        self.expression(
                            &site,
                            &Scope::Stage {
                                ports: &local_ports,
                                symbols: &local_symbols,
                                context: &stage_context,
                            },
                        )?;
                    }
                }
            }
            let exports = if kind == Stage::Projection {
                definition.exports.iter().map(|p| p.r#ref.clone()).collect()
            } else {
                let mut outgoing = match kind {
                    Stage::Aggregate => aggregate_outgoing.clone(),
                    Stage::Window => window_outgoing.clone(),
                    _ => {
                        let mut outgoing = Vec::new();
                        for p in &local_inputs {
                            outgoing.push(self.stage_port(
                                &block_ref,
                                PortKind::Export,
                                p.key.clone(),
                                p.r#ref.clone(),
                                p.type_evidence.clone(),
                                &mut local_symbols,
                            )?);
                        }
                        outgoing
                    }
                };
                if kind == Stage::Let {
                    let (Some(produced), Some(current_site)) = (&produced, &current_site) else {
                        return Err(assertion());
                    };
                    let (key, value_type) = match &authority {
                        A::ProjectSQLJoinedRowAuthority(a) => {
                            let fact = &a.lets[ordinal];
                            (
                                StageKey::ProjectJoinedLetOccurrence(fact.occurrence.clone()),
                                fact.value_type.clone(),
                            )
                        }
                        A::ProjectSQLRowAuthority(a) => {
                            let fact = &a.lets[ordinal];
                            (
                                StageKey::LetBinding(fact.binding),
                                fact.value_type.clone().ok_or_else(assertion)?,
                            )
                        }
                    };
                    let port = self.stage_port(
                        &block_ref,
                        PortKind::Export,
                        key,
                        produced.clone(),
                        Evidence::ValueType(value_type),
                        &mut local_symbols,
                    )?;
                    outgoing.push(port.clone());
                    let site = match current_site {
                            row::ProjectSQLSite::ProjectSQLExpressionSite(s) => crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite::ProjectSQLExpressionSite(s.clone()),
                            row::ProjectSQLSite::ProjectSQLJoinedSite(s) => crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite::ProjectSQLJoinedSite(s.clone()),
                            _ => return Err(assertion()),
                        };
                    self.lets.push(Arc::new(row::ProjectSQLLetValue {
                        r#ref: self.refs.next(K::LetValue),
                        site,
                        expression: produced.clone(),
                        port: port.r#ref.clone(),
                    }));
                }
                carried = outgoing
                    .iter()
                    .map(|p| (p.key.clone(), p.r#ref.clone(), p.type_evidence.clone()))
                    .collect();
                outgoing.iter().map(|p| p.r#ref.clone()).collect()
            };
            use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as L;
            let operators = _operators(&as_entry(entry))
                .into_iter()
                .filter(|operator| {
                    let logical = logical_kind(operator);
                    (position == 0 && logical == Some(L::RelationInput))
                        || (kind == Stage::Where && logical == Some(L::RowFilter))
                        || (kind == Stage::Aggregate && logical == Some(L::GroupAggregate))
                        || (kind == Stage::Satisfying && logical == Some(L::ResultFilter))
                        || (kind == Stage::Window && operator_kind(operator) == "window_evaluation")
                        || (kind == Stage::Qualify && operator_kind(operator) == "qualify")
                        || (kind == Stage::Projection && logical == Some(L::FinalProjection))
                })
                .collect();
            self.blocks.push(Arc::new(ProjectSQLSelectBlock {
                r#ref: block_ref.clone(),
                definition: definition.r#ref.clone(),
                position: position as i64,
                kind,
                predecessor: predecessor.clone(),
                inputs: local_inputs.iter().map(|p| p.r#ref.clone()).collect(),
                exports,
                selected: entry.clone(),
                operators,
                boundary: boundary.clone(),
            }));
            predecessor = block_ref;
        }
        Ok(())
    }

    /// `filters.append(ProjectSQLFilter(ref=ref(K.FILTER), ...))` after its predicate.
    fn push_filter(
        &mut self,
        site: &row::ProjectSQLSite,
        predicate: Ref,
        retention_effects: Vec<Arc<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
    ) -> Result<(), Raised> {
        let r#ref = self.refs.next(ProjectSQLPlanRefKind::Filter);
        self.filters.push(Arc::new(row::ProjectSQLFilter {
            r#ref,
            site: filter_site(site)?,
            predicate,
            retention_effects,
        }));
        Ok(())
    }

    /// `projections.append(ProjectSQLProjection(ref=ref(K.PROJECTION), ...))`.
    #[allow(clippy::too_many_arguments)]
    fn push_projection(
        &mut self,
        block: &Ref,
        input_use: Option<&Arc<ProjectSQLInputUse>>,
        direct: Option<&Arc<ProjectSQLPort>>,
        export: &Arc<ProjectSQLPort>,
        semantic: &Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
        expression: Ref,
        site: &row::ProjectSQLSite,
    ) -> Result<(), Raised> {
        use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as P;
        let site = match site {
            row::ProjectSQLSite::ProjectSQLExpressionSite(s) => {
                P::ProjectSQLExpressionSite(s.clone())
            }
            row::ProjectSQLSite::ProjectSQLJoinedSite(s) => P::ProjectSQLJoinedSite(s.clone()),
            row::ProjectSQLSite::ProjectSQLAggregateSite(s) => {
                P::ProjectSQLAggregateSite(s.clone())
            }
            _ => return Err(assertion()),
        };
        let symbol = direct
            .map(|d| {
                self.binding_symbols
                    .get(&d.r#ref)
                    .cloned()
                    .ok_or_else(key_error)
            })
            .transpose()?;
        self.projections.push(Arc::new(ProjectSQLProjection {
            r#ref: self.refs.next(ProjectSQLPlanRefKind::Projection),
            block: block.clone(),
            input_use: input_use.map(|u| u.r#ref.clone()),
            source_port: direct.and_then(|d| d.producer_port.clone()),
            input_port: direct.map(|d| d.r#ref.clone()),
            export: export.r#ref.clone(),
            semantic: semantic.clone(),
            symbol,
            expression,
            site,
        }));
        Ok(())
    }

    /// py: lines 4105-4229: one window of a WINDOW block (its uses, arguments, policy and
    /// result port).
    #[allow(clippy::too_many_arguments)]
    fn window(
        &mut self,
        definition: &Arc<ProjectSQLDefinition>,
        entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
        block_ref: &Ref,
        index: usize,
        source: windows::Source,
        view: &windows::ProjectSQLWindowAuthority,
        aggregate: Option<&aggregation::ProjectSQLAggregationAuthority>,
        local_ports: &LocalPorts,
        local_inputs: &[Arc<row::ProjectSQLStagePort>],
        selected_sources: &HashMap<usize, windows::Selected>,
        local_symbols: &mut Symbols,
    ) -> Result<
        (
            Arc<windows::ProjectSQLWindow>,
            Arc<row::ProjectSQLStagePort>,
        ),
        Raised,
    > {
        use crate::py::WindowInputBindingOrProjectJoinedWindowInputBinding as Binding;
        use ProjectSQLPlanRefKind as K;
        use pietto_project_core::_project::window_semantics::WindowDependencyRole;
        use pietto_project_core::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a as Target;
        use windows::InputUse as U;
        let ast = self.ast;
        let window_ref = self.refs.next(K::Window);
        let window_context = windows::input_context(ast, &source)?;
        let mut uses: Vec<Arc<windows::ProjectSQLWindowUse>> = Vec::new();
        for original in windows::input_uses(ast, &source)? {
            let key = windows::input_target(ast, &source, &original, aggregate)?;
            let port = match &key {
                None => None,
                Some(key) => Some(local_ports.get(key).cloned().ok_or_else(|| {
                    Raised::value_error("Window input is outside its pre-window stage")
                })?),
            };
            let (binding, role, position, role_position, expression) = match &original {
                U::ProjectWindowDependencyOccurrence(o) => {
                    let binding = if o.role == WindowDependencyRole::RelationInput {
                        None
                    } else {
                        let Target::ProjectJoinedWindowInputBinding(target) = &o.target else {
                            return Err(assertion());
                        };
                        Some(Binding::ProjectJoinedWindowInputBinding(target.clone()))
                    };
                    (
                        binding,
                        o.role,
                        o.global_ordinal,
                        o.role_ordinal,
                        Some(o.expression),
                    )
                }
                U::WindowDependencyOccurrence(o) => (
                    o.binding.clone().map(Binding::WindowInputBinding),
                    o.role,
                    o.global_ordinal,
                    o.role_ordinal,
                    o.expression,
                ),
                U::ProjectNoJoinHiddenWindowInputUse(o) => (
                    o.binding.clone().map(Binding::WindowInputBinding),
                    o.role,
                    o.global_ordinal,
                    o.role_ordinal,
                    Some(o.expression),
                ),
            };
            let expression = expression.ok_or_else(assertion)?;
            let r#ref = self.refs.next(K::WindowUse);
            let value = Arc::new(windows::ProjectSQLWindowUse {
                r#ref,
                window: window_ref.clone(),
                value_type: windows::use_type(&source, &original)?,
                source: original,
                role,
                position,
                role_position,
                expression,
                input: port.map(|p| p.r#ref.clone()),
                binding,
            });
            self.window_uses.push(value.clone());
            uses.push(value);
        }
        let effective = windows::effective(&source)?;
        let mut arguments = Vec::new();
        for (argument_position, &argument) in ast
            .get(ast.get(effective).call)
            .arguments
            .iter()
            .enumerate()
        {
            let matching: Vec<_> = uses
                .iter()
                .filter(|u| u.expression.raw() == argument.raw())
                .cloned()
                .collect();
            let parameter = match argument {
                Expr::ParameterRefExpr(read) => {
                    Some(row::read_parameter(ast, &self.query_parameters, read)?)
                }
                _ => None,
            };
            let r#ref = self.refs.next(K::WindowArgument);
            let value = Arc::new(windows::ProjectSQLWindowArgument {
                r#ref,
                window: window_ref.clone(),
                position: argument_position as i64,
                role: windows::argument_role(ast, &source, argument_position as i64)?,
                expression: argument,
                value_type: windows::argument_type(&source, argument_position as i64)?,
                r#use: if matching.is_empty() {
                    None
                } else {
                    Some(_one(&matching, "window argument input")?.r#ref.clone())
                },
                parameter,
            });
            arguments.push(value.r#ref.clone());
            self.window_arguments.push(value);
        }
        let components = windows::components(&source)?;
        let (ir_operator, ir_policy, ir_effect) = windows::ir_evidence(&source, entry)?;
        let policy_ref = self.refs.next(K::WindowPolicy);
        let (specification, named_use) = analysis_specification(&windows::analysis(&source)?);
        let mut frame_parameters = Vec::new();
        for offset in windows::frame_offsets(ast, &specification) {
            frame_parameters.extend(row::ProjectSQLCountRead::of(
                ast,
                &self.query_parameters,
                &policy_ref,
                &entry_owner(entry),
                offset,
            )?);
        }
        let policy = Arc::new(windows::ProjectSQLWindowPolicy {
            r#ref: policy_ref,
            window: window_ref.clone(),
            specification,
            partitions: components.partitions.clone(),
            orders: components.orders.clone(),
            modifiers: components.modifiers.clone(),
            named_use,
            namespace: view.named.clone(),
            ranking: components.ranking,
            distribution: components.distribution,
            bucket_count: components.bucket_count.clone(),
            navigation: components.navigation.clone(),
            frame_value: components.frame_value.clone(),
            ir_operator,
            ir_policy,
            ir_effect,
            frame_parameters,
        });
        self.window_policies.push(policy.clone());
        let result_type = windows::result_type(&source)?;
        let result_port = self.stage_port(
            block_ref,
            row::ProjectSQLStagePortKind::Export,
            StageKey::Source(source.clone()),
            window_ref.clone(),
            crate::py::ProjectRowFieldOrValueType::ValueType(result_type.clone()),
            local_symbols,
        )?;
        let value = Arc::new(windows::ProjectSQLWindow {
            r#ref: window_ref,
            block: block_ref.clone(),
            definition: definition.r#ref.clone(),
            position: index as i64,
            selected: selected_sources.get(&source_id(&source)).cloned(),
            authored: windows::authored(&source)?,
            effective,
            function: Arc::new(ast.get(effective).identity.clone()),
            context: window_context,
            inputs: local_inputs.iter().map(|p| p.r#ref.clone()).collect(),
            uses: uses.iter().map(|u| u.r#ref.clone()).collect(),
            arguments,
            result: result_port.r#ref.clone(),
            value_type: result_type,
            policy: policy.r#ref.clone(),
            source,
        });
        self.window_values.push(value.clone());
        Ok((value, result_port))
    }
}

/// A filter's site (`ProjectSQLFilter.site`): every site kind but a JOIN ON site.
fn filter_site(
    site: &row::ProjectSQLSite,
) -> Result<crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2, Raised> {
    use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as F;
    use row::ProjectSQLSite as S;
    Ok(match site {
        S::ProjectSQLExpressionSite(s) => F::ProjectSQLExpressionSite(s.clone()),
        S::ProjectSQLJoinedSite(s) => F::ProjectSQLJoinedSite(s.clone()),
        S::ProjectSQLAggregateSite(s) => F::ProjectSQLAggregateSite(s.clone()),
        S::ProjectSQLQualifySite(s) => F::ProjectSQLQualifySite(s.clone()),
        S::ProjectSQLMatchSite(_) => return Err(assertion()),
    })
}

/// `id(entry)` of a concrete entry (the shared object its variant holds).
fn concrete_id(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> usize {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
    match entry {
        C::ProjectIRReusedEffectiveOutput(e) => address(e),
        C::ProjectIRReboundExistingOutput(e) => address(e),
        C::ProjectIRCompletedQueryBlockOutput(e) => address(e),
        C::ProjectIRCompletedSetOperationOutput(e) => address(e),
        C::ProjectIRCompletedValuesOutput(e) => address(e),
    }
}

impl PlanBuild<'_> {
    /// py: line 4509 (`retained_join`).
    fn retained_join(
        &self,
        boundary: &Arc<
            pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin,
        >,
    ) -> Result<Arc<joining::ProjectSQLJoin>, Raised> {
        // `j.source.source is boundary` never holds: a semantic JOIN is no composed image.
        _one(
            &self
                .joins
                .iter()
                .filter(|j| Arc::ptr_eq(&j.source, boundary))
                .cloned()
                .collect::<Vec<_>>(),
            "retained matching boundary",
        )
    }

    /// py: lines 4517-4584: every applicable single-match obligation with its proof tree
    /// (pre-order, children in authored order).
    pub(super) fn obligations(
        &mut self,
        analysis_bundle: &Arc<
                pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle,
            >,
    ) -> Result<(), Raised> {
        use ProjectSQLPlanRefKind as K;
        let root = analysis_bundle.root();
        for retained in &root.requirements {
            let Some(owner_entry) = &retained.owner_entry else {
                continue;
            };
            let Some(definition) = self
                .definitions_by_owner
                .get(&address(&owner_entry.owner()))
                .cloned()
            else {
                continue;
            };
            if owner_entry.concrete().map(|c| concrete_id(&c))
                != Some(concrete_id(&definition.entry))
            {
                return Err(Raised::value_error(
                    "Applicable obligation lost its exact owner entry.",
                ));
            }
            let obligation_ref = self.refs.next(K::SingleMatch);
            let boundaries_for_request = retained
                .boundaries
                .iter()
                .map(|boundary| self.retained_join(boundary))
                .collect::<Result<Vec<_>, _>>()?;
            type Node = (
                Vec<usize>,
                Option<Vec<usize>>,
                Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchProofImage>,
            );
            let mut proof_nodes: Vec<Node> = Vec::new();
            let mut pending: Vec<Node> = retained
                .proofs
                .iter()
                .enumerate()
                .rev()
                .map(|(i, source)| (vec![i], None, source.clone()))
                .collect();
            while let Some((path, parent_path, source)) = pending.pop() {
                for (i, child) in source.children.iter().enumerate().rev() {
                    let mut child_path = path.clone();
                    child_path.push(i);
                    pending.push((child_path, Some(path.clone()), child.clone()));
                }
                proof_nodes.push((path, parent_path, source));
            }
            let mut proof_refs: HashMap<Vec<usize>, Ref> = HashMap::new();
            for (path, _, _) in &proof_nodes {
                let r#ref = self.refs.next(K::SingleMatchProof);
                proof_refs.insert(path.clone(), r#ref);
            }
            for (path, parent_path, source) in &proof_nodes {
                let joins = source
                    .boundaries
                    .iter()
                    .map(|boundary| Ok(self.retained_join(boundary)?.r#ref.clone()))
                    .collect::<Result<_, Raised>>()?;
                let producers = source
                    .producers
                    .iter()
                    .map(|producer| {
                        Ok(self
                            .definitions_by_owner
                            .get(&address(&producer.owner()))
                            .ok_or_else(key_error)?
                            .r#ref
                            .clone())
                    })
                    .collect::<Result<_, Raised>>()?;
                let children = (0..source.children.len())
                    .map(|i| {
                        let mut child_path = path.clone();
                        child_path.push(i);
                        proof_refs[&child_path].clone()
                    })
                    .collect();
                self.proof_images
                    .push(Arc::new(joining::ProjectSQLSingleMatchProof {
                        r#ref: proof_refs[path].clone(),
                        obligation: obligation_ref.clone(),
                        parent: parent_path.as_ref().map(|p| proof_refs[p].clone()),
                        source: source.clone(),
                        joins,
                        producers,
                        children,
                    }));
            }
            let assessment = &retained.assessment;
            self.obligations
                .push(Arc::new(joining::ProjectSQLSingleMatch {
                    r#ref: obligation_ref,
                    source: retained.clone(),
                    request: assessment.request.clone(),
                    assessment: assessment.clone(),
                    joins: boundaries_for_request
                        .iter()
                        .map(|j| j.r#ref.clone())
                        .collect(),
                    input_pairs: boundaries_for_request
                        .iter()
                        .map(|j| j.inputs.clone())
                        .collect(),
                    proofs: (0..retained.proofs.len())
                        .map(|i| proof_refs[&vec![i]].clone())
                        .collect(),
                    diagnostic: assessment.diagnostic.clone(),
                    downstream_enforcement_required: assessment.downstream_enforcement_required,
                }));
        }
        Ok(())
    }
}

/// `owner.definition.from_clause` of a TABLE/QUERY owner (`cast(TableDef | QueryDef, ...)`).
fn from_clause(ast: &Ast, owner: &ProjectDeclarationOccurrence) -> Result<ProjectSQLCause, Raised> {
    use pietto_project_core::py::TableDefOrQueryDef as R;
    match windows::relation_definition(&owner.definition) {
        Some(R::TableDef(id)) => Ok(ProjectSQLCause::FromClause(ast.get(id).from_clause)),
        Some(R::QueryDef(id)) => Ok(ProjectSQLCause::FromClause(ast.get(id).from_clause)),
        None => Err(Raised::new("AttributeError", "from_clause")),
    }
}

/// `site.occurrence` as an origin cause.
fn site_cause(site: &row::ProjectSQLSite) -> ProjectSQLCause {
    use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
    use crate::py::SelectItemOrSatisfyingClause as A;
    use row::ProjectSQLSite as S;
    let row_occurrence = |occurrence: &O| match occurrence {
        O::LetBinding(id) => ProjectSQLCause::LetBinding(*id),
        O::WhereClause(id) => ProjectSQLCause::WhereClause(*id),
        O::SelectItem(id) => ProjectSQLCause::SelectItem(*id),
        O::OrderItem(id) => ProjectSQLCause::OrderItem(*id),
    };
    match site {
        S::ProjectSQLExpressionSite(s) => row_occurrence(&s.occurrence),
        S::ProjectSQLJoinedSite(s) => row_occurrence(&s.occurrence),
        S::ProjectSQLMatchSite(s) => ProjectSQLCause::JoinOnClause(s.occurrence),
        S::ProjectSQLAggregateSite(s) => match s.occurrence {
            A::SelectItem(id) => ProjectSQLCause::SelectItem(id),
            A::SatisfyingClause(id) => ProjectSQLCause::SatisfyingClause(id),
        },
        S::ProjectSQLQualifySite(s) => ProjectSQLCause::QualifyClause(s.occurrence),
    }
}

/// A filter's site as the site union.
fn filter_row_site(
    site: &crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
) -> row::ProjectSQLSite {
    use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as F;
    use row::ProjectSQLSite as S;
    match site {
        F::ProjectSQLExpressionSite(s) => S::ProjectSQLExpressionSite(s.clone()),
        F::ProjectSQLJoinedSite(s) => S::ProjectSQLJoinedSite(s.clone()),
        F::ProjectSQLAggregateSite(s) => S::ProjectSQLAggregateSite(s.clone()),
        F::ProjectSQLQualifySite(s) => S::ProjectSQLQualifySite(s.clone()),
    }
}

/// A stage port's type evidence as origin evidence.
fn type_evidence(evidence: &crate::py::ProjectRowFieldOrValueType) -> ProjectSQLOriginEvidence {
    use crate::py::ProjectRowFieldOrValueType as T;
    match evidence {
        T::ProjectRowField(field) => ProjectSQLOriginEvidence::ProjectRowField(field.clone()),
        T::ValueType(value) => ProjectSQLOriginEvidence::ValueType(value.clone()),
    }
}

impl PlanBuild<'_> {
    /// py: line 4592 (`origin`): one origin record, indexed by its subject.
    #[allow(clippy::too_many_arguments)]
    fn origin(
        &mut self,
        subject: &Ref,
        role: ProjectSQLOriginRole,
        provenance: ProjectSQLOriginProvenance,
        owner: &Arc<ProjectDeclarationOccurrence>,
        cause: ProjectSQLCause,
        evidence: ProjectSQLOriginEvidence,
        antecedents: Vec<Ref>,
    ) -> Ref {
        let r#ref = self.refs.origin(
            crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(subject.clone()),
            role,
            provenance,
            owner,
            cause,
            evidence,
            antecedents,
        );
        self.origin_by_subject
            .insert(subject.clone(), r#ref.clone());
        r#ref
    }

    /// `origin_by_subject[subject]`.
    fn origin_of(&self, subject: &Ref) -> Result<Ref, Raised> {
        self.origin_by_subject
            .get(subject)
            .cloned()
            .ok_or_else(key_error)
    }

    /// One witness origin and its demand origin (the witness loops' shared tail).
    #[allow(clippy::too_many_arguments)]
    fn witness_origins(
        &mut self,
        subject: &Ref,
        role: ProjectSQLOriginRole,
        provenance: ProjectSQLOriginProvenance,
        owner: &Arc<ProjectDeclarationOccurrence>,
        cause: ProjectSQLCause,
        evidence: ProjectSQLOriginEvidence,
        antecedents: Vec<Ref>,
    ) -> (Ref, Ref) {
        let original = self.origin(
            subject,
            role,
            provenance,
            owner,
            cause.clone(),
            evidence.clone(),
            antecedents,
        );
        let demand_ref = self.refs.next(ProjectSQLPlanRefKind::Demand);
        let demand_origin = self.origin(
            &demand_ref,
            ProjectSQLOriginRole::Demand,
            provenance,
            owner,
            cause,
            evidence,
            vec![original],
        );
        (demand_ref, demand_origin)
    }

    /// py: lines 4585-5149: origins and demands of every record the definition loop and
    /// the obligations built.
    pub(super) fn origins(&mut self) -> Result<(), Raised> {
        use ProjectSQLOriginEvidence as E;
        use ProjectSQLOriginProvenance as P;
        use ProjectSQLOriginRole as R;
        use ProjectSQLPlanRefKind as K;
        let ast = self.ast;
        let block_by_ref: HashMap<Ref, Arc<ProjectSQLSelectBlock>> = self
            .blocks
            .iter()
            .map(|b| (b.r#ref.clone(), b.clone()))
            .collect();
        let expression_by_ref: HashMap<Ref, row::ProjectSQLExpression> = self
            .expressions
            .iter()
            .map(|e| (e.r#ref().clone(), e.clone()))
            .collect();
        let port_by_ref: HashMap<Ref, Arc<row::ProjectSQLStagePort>> = self
            .ports
            .iter()
            .map(|p| (p.r#ref.clone(), p.clone()))
            .collect();
        let export_by_ref: HashMap<Ref, Arc<ProjectSQLPort>> = self
            .bindings
            .all_exports
            .iter()
            .map(|p| (p.r#ref.clone(), p.clone()))
            .collect();
        let join_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoin>> = self
            .joins
            .iter()
            .map(|j| (j.r#ref.clone(), j.clone()))
            .collect();
        let block_of = |r: &Ref| block_by_ref.get(r).cloned().ok_or_else(key_error);
        let selected_owner = |b: &Arc<ProjectSQLSelectBlock>| entry_owner(&b.selected);
        let export_of = |r: &Ref| export_by_ref.get(r).cloned().ok_or_else(key_error);
        let expression_of = |r: &Ref| expression_by_ref.get(r).cloned().ok_or_else(key_error);
        let join_of = |r: &Ref| join_by_ref.get(r).cloned().ok_or_else(key_error);

        for block in self.blocks.clone() {
            let owner = selected_owner(&block);
            let mut antecedents = vec![block.predecessor.clone()];
            if let crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLJoinTail(tail) =
                &block.boundary
            {
                antecedents.push(tail.r#ref.clone());
            }
            self.origin(
                &block.r#ref,
                R::SelectBlock,
                P::GeneratedStructure,
                &owner,
                ProjectSQLCause::definition(&owner.definition)?,
                E::ProjectIRQueryBlockEntry(as_entry(&block.selected)),
                antecedents,
            );
        }
        for port in self.ports.clone() {
            let owner = selected_owner(&block_of(&port.block)?);
            let cause = match &port.key {
                StageKey::ProjectJoinedLetOccurrence(occurrence) => {
                    ProjectSQLCause::LetBinding(occurrence.binding)
                }
                StageKey::LetBinding(binding) => ProjectSQLCause::LetBinding(*binding),
                _ => from_clause(ast, &owner)?,
            };
            self.origin(
                &port.r#ref,
                R::StagePort,
                P::Value,
                &owner,
                cause,
                type_evidence(&port.type_evidence),
                vec![port.source.clone()],
            );
        }
        for site in self.sites.clone() {
            let antecedents = match &site {
                row::ProjectSQLSite::ProjectSQLMatchSite(s) => {
                    let join = join_of(&s.block)?;
                    vec![join.inputs.0.clone(), join.inputs.1.clone()]
                }
                _ => vec![site_block(&site).clone()],
            };
            self.origin(
                site.r#ref(),
                R::ExpressionSite,
                P::TypeProof,
                site.owner(),
                site_cause(&site),
                E::ProjectSQLScalarEvidence(site.evidence()),
                antecedents,
            );
        }
        for value in self.expressions.clone() {
            use row::ProjectSQLExpression as V;
            let dependencies = match &value {
                V::ProjectSQLAnyReference(v) => match (&v.r#use, &v.port) {
                    (Some(u), _) => vec![u.clone()],
                    (None, Some(p)) => vec![p.clone()],
                    (None, None) => Vec::new(),
                },
                V::ProjectSQLReference(v) => vec![v.port.clone()],
                V::ProjectSQLJoinedReference(v) => vec![v.port.clone()],
                V::ProjectSQLMatchReference(v) => vec![v.port.clone()],
                V::ProjectSQLResultReference(v) => vec![v.port.clone()],
                V::ProjectSQLWindowReference(v) => vec![v.port.clone()],
                V::ProjectSQLAny(v) => vec![v.r#use.clone()],
                V::ProjectSQLRelationExists(v) => vec![v.r#use.clone()],
                V::ProjectSQLRelationScalar(v) => vec![v.r#use.clone()],
                V::ProjectSQLRelationMembership(v) => vec![v.r#use.clone()],
                V::ProjectSQLCapturedField(v) => vec![v.capture.clone()],
                _ => Vec::new(),
            };
            let site = value.site();
            let mut antecedents = vec![site.r#ref().clone()];
            antecedents.extend(dependencies);
            self.origin(
                value.r#ref(),
                R::Expression,
                P::Value,
                site.owner(),
                ProjectSQLCause::Expression(value.expression()),
                E::ValueType(value.value_type().clone()),
                antecedents,
            );
        }
        if self.captures.len() != self.capture_edges.len() {
            return Err(Raised::value_error(
                "Every imaged capture needs its single outer read.",
            ));
        }
        let mut captures = self.captures.clone();
        captures.sort_by_key(|item| item.r#ref.position);
        for capture in captures {
            let capture_use = capture.r#use();
            let mut antecedents = vec![capture.read.clone()];
            antecedents.extend(capture.ports.iter().cloned());
            self.origin(
                &capture.r#ref,
                R::Capture,
                P::GeneratedStructure,
                &capture_use.inner,
                ProjectSQLCause::CaptureClause(capture_use.clause(ast)),
                E::ProjectCaptureUse(capture_use.clone()),
                antecedents,
            );
        }
        for operand in self.operands.clone() {
            let parent = expression_of(&operand.parent)?;
            let child = expression_of(&operand.child)?;
            self.origin(
                &operand.r#ref,
                R::Operand,
                P::Value,
                operand.site.owner(),
                ProjectSQLCause::Expression(parent.expression()),
                E::ValueType(child.value_type().clone()),
                vec![operand.parent.clone(), operand.child.clone()],
            );
        }
        for value in self.lets.clone() {
            use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as L;
            let site = match &value.site {
                L::ProjectSQLExpressionSite(s) => {
                    row::ProjectSQLSite::ProjectSQLExpressionSite(s.clone())
                }
                L::ProjectSQLJoinedSite(s) => row::ProjectSQLSite::ProjectSQLJoinedSite(s.clone()),
            };
            self.origin(
                &value.r#ref,
                R::LetValue,
                P::Value,
                site.owner(),
                site_cause(&site),
                E::ProjectSQLScalarEvidence(site.evidence()),
                vec![value.expression.clone(), value.port.clone()],
            );
        }
        for item in self.filters.clone() {
            let site = filter_row_site(&item.site);
            self.origin(
                &item.r#ref,
                R::Filter,
                P::Membership,
                site.owner(),
                site_cause(&site),
                E::ProjectSQLScalarEvidence(site.evidence()),
                vec![site_block(&site).clone(), item.predicate.clone()],
            );
        }
        for projection in self.projections.clone() {
            use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as Q;
            let owner = match &projection.site {
                Q::ProjectSQLExpressionSite(s) => s.owner.clone(),
                Q::ProjectSQLJoinedSite(s) => s.owner.clone(),
                Q::ProjectSQLAggregateSite(s) => s.owner.clone(),
            };
            let item = ProjectSQLCause::SelectItem(projection.semantic.item);
            self.origin(
                &projection.r#ref,
                R::Projection,
                P::Value,
                &owner,
                item.clone(),
                E::ProjectModuleSelectFact(projection.semantic.clone()),
                vec![projection.expression.clone()],
            );
            let export = export_of(&projection.export)?;
            self.origin(
                &export.r#ref,
                R::Export,
                P::Value,
                &owner,
                item,
                E::ProjectIROutputFieldOccurrence(export.field.clone()),
                vec![projection.r#ref.clone()],
            );
        }
        let first_symbol = self.bindings.symbols.len();
        let new_symbols = self.symbols[first_symbol.min(self.symbols.len())..].to_vec();
        for symbol in new_symbols {
            let Some(port) = port_by_ref.get(&symbol.subject) else {
                continue;
            };
            let owner = selected_owner(&block_of(&port.block)?);
            self.origin(
                &symbol.r#ref,
                R::Symbol,
                P::GeneratedStructure,
                &owner,
                ProjectSQLCause::definition(&owner.definition)?,
                type_evidence(&port.type_evidence),
                vec![port.r#ref.clone()],
            );
        }

        let mut children_by_parent: HashMap<
            Ref,
            Vec<Arc<pietto_semantic::semantic::model::ValueType>>,
        > = self
            .expressions
            .iter()
            .map(|e| (e.r#ref().clone(), Vec::new()))
            .collect();
        for operand in &self.operands {
            let child = expression_of(&operand.child)?.value_type().clone();
            children_by_parent
                .get_mut(&operand.parent)
                .ok_or_else(key_error)?
                .push(child);
        }
        for value in self.expressions.clone() {
            let demand_ref = self.refs.next(K::Demand);
            let site = value.site();
            let antecedent = self.origin_of(value.r#ref())?;
            let demand_origin = self.origin(
                &demand_ref,
                R::Demand,
                P::TypeProof,
                site.owner(),
                ProjectSQLCause::Expression(value.expression()),
                E::ValueType(value.value_type().clone()),
                vec![antecedent],
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLExpressionDemand(Arc::new(
                    row::ProjectSQLExpressionDemand {
                        r#ref: demand_ref,
                        subject: value.r#ref().clone(),
                        site,
                        expression: value.expression(),
                        value_type: value.value_type().clone(),
                        operand_types: children_by_parent[value.r#ref()].clone(),
                        origin: demand_origin,
                    },
                )));
        }
        for port in self.ports.clone() {
            let owner = selected_owner(&block_of(&port.block)?);
            let demand_ref = self.refs.next(K::Demand);
            let antecedent = self.origin_of(&port.r#ref)?;
            let demand_origin = self.origin(
                &demand_ref,
                R::Demand,
                P::TypeProof,
                &owner,
                ProjectSQLCause::definition(&owner.definition)?,
                type_evidence(&port.type_evidence),
                vec![antecedent],
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLStageValueDemand(Arc::new(
                    row::ProjectSQLStageValueDemand {
                        r#ref: demand_ref,
                        subject: port.r#ref.clone(),
                        block: port.block.clone(),
                        type_evidence: port.type_evidence.clone(),
                        origin: demand_origin,
                    },
                )));
        }
        for item in self.filters.clone() {
            let value_type = expression_of(&item.predicate)?.value_type().clone();
            let site = filter_row_site(&item.site);
            let demand_ref = self.refs.next(K::Demand);
            let antecedent = self.origin_of(&item.r#ref)?;
            let demand_origin = self.origin(
                &demand_ref,
                R::Demand,
                P::Membership,
                site.owner(),
                site_cause(&site),
                E::ProjectSQLScalarEvidence(site.evidence()),
                vec![antecedent],
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLFilterDemand(Arc::new(
                    row::ProjectSQLFilterDemand {
                        r#ref: demand_ref,
                        subject: item.r#ref.clone(),
                        site: item.site.clone(),
                        value_type,
                        retention_effects: item.retention_effects.clone(),
                        origin: demand_origin,
                    },
                )));
        }
        for block in self.blocks.clone() {
            let owner = selected_owner(&block);
            let demand_ref = self.refs.next(K::Demand);
            let antecedent = self.origin_of(&block.r#ref)?;
            let demand_origin = self.origin(
                &demand_ref,
                R::Demand,
                P::GeneratedStructure,
                &owner,
                ProjectSQLCause::definition(&owner.definition)?,
                E::ProjectIRQueryBlockEntry(as_entry(&block.selected)),
                vec![antecedent],
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLScopeDemand(Arc::new(
                    row::ProjectSQLScopeDemand {
                        r#ref: demand_ref,
                        subject: block.r#ref.clone(),
                        predecessor: block.predecessor.clone(),
                        inputs: block.inputs.clone(),
                        exports: block.exports.clone(),
                        origin: demand_origin,
                    },
                )));
        }
        self.join_origins(&join_by_ref)?;
        self.aggregate_origins(&block_by_ref, &export_by_ref)?;
        self.window_origins(&block_by_ref, &export_by_ref)?;
        Ok(())
    }

    /// py: lines 4855-4970: JOIN witnesses (joins, inputs, ports, tails, obligations,
    /// proofs), their demands, then the JOIN port symbols.
    fn join_origins(
        &mut self,
        join_by_ref: &HashMap<Ref, Arc<joining::ProjectSQLJoin>>,
    ) -> Result<(), Raised> {
        use ProjectSQLOriginProvenance as P;
        use ProjectSQLOriginRole as R;
        use joining::{ProjectSQLJoinDemandKind as D, ProjectSQLJoinWitness as W};
        let ast = self.ast;
        let join_of = |r: &Ref| join_by_ref.get(r).cloned().ok_or_else(key_error);
        let obligation_by_ref: HashMap<Ref, Arc<joining::ProjectSQLSingleMatch>> = self
            .obligations
            .iter()
            .map(|o| (o.r#ref.clone(), o.clone()))
            .collect();
        let join_owner = |join: &joining::ProjectSQLJoin| {
            let r#use = &join.source.condition.r#use;
            (
                r#use.owner.clone(),
                ProjectSQLCause::JoinClause(r#use.clause),
            )
        };
        let mut witnesses: Vec<W> = Vec::new();
        witnesses.extend(self.joins.iter().cloned().map(W::ProjectSQLJoin));
        witnesses.extend(self.join_inputs.iter().cloned().map(W::ProjectSQLJoinInput));
        witnesses.extend(self.join_ports.iter().cloned().map(W::ProjectSQLJoinPort));
        witnesses.extend(self.join_tails.iter().cloned().map(W::ProjectSQLJoinTail));
        witnesses.extend(
            self.obligations
                .iter()
                .cloned()
                .map(W::ProjectSQLSingleMatch),
        );
        witnesses.extend(
            self.proof_images
                .iter()
                .cloned()
                .map(W::ProjectSQLSingleMatchProof),
        );
        for witness in witnesses {
            let (subject, kind, role, provenance, (owner, cause), antecedents) = match &witness {
                W::ProjectSQLJoin(w) => {
                    let mut antecedents = vec![w.inputs.0.clone(), w.inputs.1.clone()];
                    antecedents.extend(w.equalities.iter().cloned());
                    antecedents.extend(w.on.iter().cloned());
                    (
                        w.r#ref.clone(),
                        D::JoinRows,
                        R::Join,
                        P::Membership,
                        join_owner(w),
                        antecedents,
                    )
                }
                W::ProjectSQLJoinInput(w) => {
                    let join = join_of(&w.join)?;
                    let antecedent = w
                        .producer
                        .clone()
                        .or_else(|| w.predecessor.clone())
                        .ok_or_else(assertion)?;
                    (
                        w.r#ref.clone(),
                        D::MatchInput,
                        R::JoinInput,
                        P::Membership,
                        join_owner(&join),
                        vec![antecedent],
                    )
                }
                W::ProjectSQLJoinPort(w) => {
                    let matching = w.kind == joining::ProjectSQLJoinPortKind::Match;
                    let join = join_of(&w.block)?;
                    let antecedents = if matching {
                        vec![w.source.clone(), w.input.clone().ok_or_else(assertion)?]
                    } else {
                        vec![w.source.clone(), w.block.clone()]
                    };
                    (
                        w.r#ref.clone(),
                        if matching {
                            D::MatchField
                        } else {
                            D::OutputField
                        },
                        R::JoinPort,
                        if matching { P::Membership } else { P::Value },
                        join_owner(&join),
                        antecedents,
                    )
                }
                W::ProjectSQLJoinTail(w) => {
                    let owner = join_of(&w.join)?.source.condition.r#use.owner.clone();
                    let cause = ProjectSQLCause::definition(&owner.definition)?;
                    let mut antecedents = vec![w.join.clone()];
                    antecedents.extend(w.ports.iter().cloned());
                    (
                        w.r#ref.clone(),
                        D::PostMatchScope,
                        R::JoinTail,
                        P::GeneratedStructure,
                        (owner, cause),
                        antecedents,
                    )
                }
                W::ProjectSQLSingleMatch(w) => {
                    let mut antecedents = w.joins.clone();
                    antecedents.extend(w.proofs.iter().cloned());
                    (
                        w.r#ref.clone(),
                        D::SingleMatch,
                        R::SingleMatch,
                        P::TypeProof,
                        (
                            w.request.owner.clone(),
                            ProjectSQLCause::JoinClause(w.request.r#use.clause),
                        ),
                        antecedents,
                    )
                }
                W::ProjectSQLSingleMatchProof(w) => {
                    let obligation = obligation_by_ref
                        .get(&w.obligation)
                        .cloned()
                        .ok_or_else(key_error)?;
                    let mut antecedents = w.joins.clone();
                    antecedents.extend(w.producers.iter().cloned());
                    antecedents.extend(w.children.iter().cloned());
                    (
                        w.r#ref.clone(),
                        D::ProofContext,
                        R::SingleMatchProof,
                        P::TypeProof,
                        (
                            obligation.request.owner.clone(),
                            ProjectSQLCause::JoinClause(obligation.request.r#use.clause),
                        ),
                        antecedents,
                    )
                }
                W::ProjectSQLRelationshipMatch(_) => return Err(assertion()),
            };
            let evidence = ProjectSQLOriginEvidence::ProjectSQLJoinWitness(witness.clone());
            let (demand_ref, demand_origin) = self.witness_origins(
                &subject,
                role,
                provenance,
                &owner,
                cause,
                evidence,
                antecedents,
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLJoinDemand(Arc::new(
                    joining::ProjectSQLJoinDemand {
                        r#ref: demand_ref,
                        subject,
                        kind,
                        witness,
                        origin: demand_origin,
                    },
                )));
        }
        let first_symbol = self.bindings.symbols.len();
        let new_symbols = self.symbols[first_symbol.min(self.symbols.len())..].to_vec();
        for symbol in new_symbols {
            let Some(port) = self.join_ports_by_ref.get(&symbol.subject).cloned() else {
                continue;
            };
            let join = join_of(&port.block)?;
            let (owner, cause) = join_owner(&join);
            self.origin(
                &symbol.r#ref,
                R::Symbol,
                P::GeneratedStructure,
                &owner,
                cause,
                ProjectSQLOriginEvidence::ProjectSQLJoinWitness(W::ProjectSQLJoinPort(
                    port.clone(),
                )),
                vec![port.r#ref.clone()],
            );
        }
        let _ = ast;
        Ok(())
    }

    /// py: lines 4972-5062: aggregation witnesses and their demands (and the exports their
    /// result projections feed).
    fn aggregate_origins(
        &mut self,
        block_by_ref: &HashMap<Ref, Arc<ProjectSQLSelectBlock>>,
        export_by_ref: &HashMap<Ref, Arc<ProjectSQLPort>>,
    ) -> Result<(), Raised> {
        use ProjectSQLOriginProvenance as P;
        use ProjectSQLOriginRole as R;
        use aggregation::{ProjectSQLAggregateDemandKind as D, Witness as W};
        let aggregate_by_ref: HashMap<Ref, Arc<aggregation::ProjectSQLAggregation>> = self
            .aggregate_stages
            .iter()
            .map(|a| (a.r#ref.clone(), a.clone()))
            .collect();
        let mut witnesses: Vec<W> = Vec::new();
        witnesses.extend(
            self.aggregate_stages
                .iter()
                .cloned()
                .map(W::ProjectSQLAggregation),
        );
        witnesses.extend(self.group_keys.iter().cloned().map(W::ProjectSQLGroupKey));
        witnesses.extend(
            self.aggregate_values
                .iter()
                .cloned()
                .map(W::ProjectSQLAggregate),
        );
        witnesses.extend(
            self.aggregate_projections
                .iter()
                .cloned()
                .map(W::ProjectSQLAggregateProjection),
        );
        witnesses.extend(
            self.aggregate_risks
                .iter()
                .cloned()
                .map(W::ProjectSQLAggregateRisk),
        );
        for witness in witnesses {
            let stage = match &witness {
                W::ProjectSQLAggregation(w) => w.clone(),
                W::ProjectSQLGroupKey(w) => aggregate_by_ref
                    .get(&w.aggregation)
                    .cloned()
                    .ok_or_else(key_error)?,
                W::ProjectSQLAggregate(w) => aggregate_by_ref
                    .get(&w.aggregation)
                    .cloned()
                    .ok_or_else(key_error)?,
                W::ProjectSQLAggregateProjection(w) => aggregate_by_ref
                    .get(&w.aggregation)
                    .cloned()
                    .ok_or_else(key_error)?,
                W::ProjectSQLAggregateRisk(w) => aggregate_by_ref
                    .get(&w.aggregation)
                    .cloned()
                    .ok_or_else(key_error)?,
            };
            let block = block_by_ref
                .get(&stage.block)
                .cloned()
                .ok_or_else(key_error)?;
            let owner = entry_owner(&block.selected);
            let (subject, kind, role, provenance, cause, antecedents) = match &witness {
                W::ProjectSQLAggregation(w) => (
                    w.r#ref.clone(),
                    D::GroupingAndEmptyInput,
                    R::Aggregation,
                    P::Membership,
                    ProjectSQLCause::definition(&owner.definition)?,
                    vec![w.block.clone()],
                ),
                W::ProjectSQLGroupKey(w) => (
                    w.r#ref.clone(),
                    D::GroupComparison,
                    R::GroupKey,
                    P::Value,
                    ProjectSQLCause::GroupByItem(group_key_item(&w.source)),
                    vec![w.aggregation.clone(), w.input.clone()],
                ),
                W::ProjectSQLAggregate(w) => {
                    let mut antecedents = vec![w.aggregation.clone()];
                    antecedents.extend(w.arguments.iter().cloned());
                    antecedents.extend(w.order_by.iter().cloned());
                    let crate::py::SelectItemOrSatisfyingClause::SelectItem(item) =
                        aggregate_item(&w.source)
                    else {
                        return Err(assertion());
                    };
                    (
                        w.r#ref.clone(),
                        D::AggregateOperation,
                        R::Aggregate,
                        P::Value,
                        ProjectSQLCause::SelectItem(item),
                        antecedents,
                    )
                }
                W::ProjectSQLAggregateProjection(w) => (
                    w.r#ref.clone(),
                    D::ResultProjection,
                    R::AggregateProjection,
                    P::Value,
                    ProjectSQLCause::SelectItem(w.semantic.item),
                    vec![w.aggregation.clone(), w.input.clone()],
                ),
                W::ProjectSQLAggregateRisk(w) => (
                    w.r#ref.clone(),
                    D::RetainedRisk,
                    R::AggregateRisk,
                    P::TypeProof,
                    ProjectSQLCause::definition(&owner.definition)?,
                    vec![w.aggregation.clone()],
                ),
            };
            let evidence = ProjectSQLOriginEvidence::Witness6(witness.clone());
            let (demand_ref, demand_origin) = self.witness_origins(
                &subject,
                role,
                provenance,
                &owner,
                cause,
                evidence,
                antecedents,
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLAggregateDemand(Arc::new(
                    aggregation::ProjectSQLAggregateDemand {
                        r#ref: demand_ref,
                        kind,
                        witness: witness.clone(),
                        subject: subject.clone(),
                        origin: demand_origin,
                    },
                )));
            if let W::ProjectSQLAggregateProjection(w) = &witness {
                let export = export_by_ref
                    .get(&w.export)
                    .cloned()
                    .ok_or_else(key_error)?;
                self.origin(
                    &export.r#ref,
                    R::Export,
                    P::Value,
                    &owner,
                    ProjectSQLCause::SelectItem(w.semantic.item),
                    ProjectSQLOriginEvidence::ProjectIROutputFieldOccurrence(export.field.clone()),
                    vec![w.r#ref.clone()],
                );
            }
        }
        Ok(())
    }

    /// py: lines 5064-5149: window witnesses and their demands (and the exports their
    /// projections feed).
    fn window_origins(
        &mut self,
        block_by_ref: &HashMap<Ref, Arc<ProjectSQLSelectBlock>>,
        export_by_ref: &HashMap<Ref, Arc<ProjectSQLPort>>,
    ) -> Result<(), Raised> {
        use ProjectSQLOriginProvenance as P;
        use ProjectSQLOriginRole as R;
        use pietto_ast::ast_nodes::Expr;
        use windows::{ProjectSQLWindowDemandKind as D, Witness as W};
        let window_by_ref: HashMap<Ref, Arc<windows::ProjectSQLWindow>> = self
            .window_values
            .iter()
            .map(|w| (w.r#ref.clone(), w.clone()))
            .collect();
        let mut witnesses: Vec<W> = Vec::new();
        witnesses.extend(self.window_values.iter().cloned().map(W::ProjectSQLWindow));
        witnesses.extend(self.window_uses.iter().cloned().map(W::ProjectSQLWindowUse));
        witnesses.extend(
            self.window_arguments
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowArgument),
        );
        witnesses.extend(
            self.window_policies
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowPolicy),
        );
        witnesses.extend(
            self.window_projections
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowProjection),
        );
        for witness in witnesses {
            let window = |r: &Ref| window_by_ref.get(r).cloned().ok_or_else(key_error);
            let value = match &witness {
                W::ProjectSQLWindow(w) => w.clone(),
                W::ProjectSQLWindowUse(w) => window(&w.window)?,
                W::ProjectSQLWindowArgument(w) => window(&w.window)?,
                W::ProjectSQLWindowPolicy(w) => window(&w.window)?,
                W::ProjectSQLWindowProjection(w) => window(&w.window)?,
            };
            let owner = entry_owner(
                &block_by_ref
                    .get(&value.block)
                    .ok_or_else(key_error)?
                    .selected,
            );
            let (subject, kind, role, provenance, cause, antecedents) = match &witness {
                W::ProjectSQLWindow(w) => {
                    let mut antecedents = vec![w.block.clone()];
                    antecedents.extend(w.inputs.iter().cloned());
                    (
                        w.r#ref.clone(),
                        D::InputBagAndResult,
                        R::Window,
                        P::Membership,
                        ProjectSQLCause::Expression(Expr::WindowExpr(w.authored)),
                        antecedents,
                    )
                }
                W::ProjectSQLWindowUse(w) => {
                    let mut antecedents = vec![w.window.clone()];
                    antecedents.extend(w.input.iter().cloned());
                    (
                        w.r#ref.clone(),
                        D::InputUse,
                        R::WindowUse,
                        P::Value,
                        ProjectSQLCause::Expression(w.expression),
                        antecedents,
                    )
                }
                W::ProjectSQLWindowArgument(w) => {
                    let mut antecedents = vec![w.window.clone()];
                    antecedents.extend(w.r#use.iter().cloned());
                    (
                        w.r#ref.clone(),
                        D::Argument,
                        R::WindowArgument,
                        P::Value,
                        ProjectSQLCause::Expression(w.expression),
                        antecedents,
                    )
                }
                W::ProjectSQLWindowPolicy(w) => (
                    w.r#ref.clone(),
                    D::Policy,
                    R::WindowPolicy,
                    P::TypeProof,
                    ProjectSQLCause::Expression(Expr::WindowExpr(value.authored)),
                    vec![w.window.clone()],
                ),
                W::ProjectSQLWindowProjection(w) => (
                    w.r#ref.clone(),
                    D::Projection,
                    R::WindowProjection,
                    P::Value,
                    ProjectSQLCause::SelectItem(w.semantic.item),
                    vec![w.window.clone(), w.input.clone()],
                ),
            };
            let evidence = ProjectSQLOriginEvidence::Witness5(witness.clone());
            let (demand_ref, demand_origin) = self.witness_origins(
                &subject,
                role,
                provenance,
                &owner,
                cause,
                evidence,
                antecedents,
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLWindowDemand(Arc::new(
                    windows::ProjectSQLWindowDemand {
                        r#ref: demand_ref,
                        subject: subject.clone(),
                        kind,
                        witness: witness.clone(),
                        origin: demand_origin,
                    },
                )));
            if let W::ProjectSQLWindowProjection(w) = &witness {
                let export = export_by_ref
                    .get(&w.export)
                    .cloned()
                    .ok_or_else(key_error)?;
                self.origin(
                    &w.export,
                    R::Export,
                    P::Value,
                    &owner,
                    ProjectSQLCause::SelectItem(w.semantic.item),
                    ProjectSQLOriginEvidence::ProjectIROutputFieldOccurrence(export.field.clone()),
                    vec![w.r#ref.clone()],
                );
            }
        }
        Ok(())
    }
}

/// `key.item` of a group key.
fn group_key_item(
    key: &aggregation::GroupKey,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem> {
    use aggregation::GroupKey as G;
    match key {
        G::ProjectGroupKeyFact(k) => k.item,
        G::ProjectComputedGroupKeyFact(k) => k.item,
        G::ProjectJoinedGroupKeyOccurrence(k) => k.item,
        G::ProjectJoinedComputedGroupKeyOccurrence(k) => k.item,
    }
}

/// `ProjectSQLOriginRole(ref.kind.value)`.
fn role_of(kind: ProjectSQLPlanRefKind) -> Result<ProjectSQLOriginRole, Raised> {
    ProjectSQLOriginRole::ALL
        .iter()
        .copied()
        .find(|role| role.value() == kind.value())
        .ok_or_else(|| {
            Raised::value_error(&format!(
                "'{}' is not a valid ProjectSQLOriginRole",
                kind.value()
            ))
        })
}

/// A join port's field `evidence`.
fn port_evidence(
    port: &joining::ProjectSQLJoinPort,
) -> &pietto_project_core::_project::model::ProjectRowField {
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    match &port.field {
        F::ProjectIROutputFieldOccurrence(f) => &f.evidence,
        F::ProjectIRJoinedRowField(f) => &f.evidence,
    }
}

impl PlanBuild<'_> {
    /// One witness origin and one demand origin per demand kind (sets, VALUES).
    #[allow(clippy::too_many_arguments)]
    fn kind_origins<T>(
        &mut self,
        subject: &Ref,
        provenance: ProjectSQLOriginProvenance,
        owner: &Arc<ProjectDeclarationOccurrence>,
        cause: ProjectSQLCause,
        evidence: ProjectSQLOriginEvidence,
        antecedents: Vec<Ref>,
        kinds: Vec<T>,
    ) -> Result<Vec<(T, Ref, Ref)>, Raised> {
        let original = self.origin(
            subject,
            role_of(subject.kind)?,
            provenance,
            owner,
            cause.clone(),
            evidence.clone(),
            antecedents,
        );
        let mut demands = Vec::new();
        for kind in kinds {
            let demand_ref = self.refs.next(ProjectSQLPlanRefKind::Demand);
            let demand_origin = self.origin(
                &demand_ref,
                ProjectSQLOriginRole::Demand,
                ProjectSQLOriginProvenance::TypeProof,
                owner,
                cause.clone(),
                evidence.clone(),
                vec![original.clone()],
            );
            demands.push((kind, demand_ref, demand_origin));
        }
        Ok(demands)
    }

    /// py: lines 5150-5475: the plan record, its Unnests, result/set/VALUES/nested/literal
    /// collections and their origins and demands.
    pub(super) fn assemble(
        mut self,
        literal_policy: crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
    ) -> Result<ProjectSQLPlan, Raised> {
        use crate::_project::project_sql_plan_literals as literals;
        use crate::_project::project_sql_plan_results as results;
        use crate::_project::project_sql_plan_sets as sets;
        use crate::_project::project_sql_plan_values as valuesplan;
        use crate::py::ProjectSQLCollectOrProjectSQLUnnest as CU;
        use ProjectSQLOriginEvidence as E;
        use ProjectSQLOriginProvenance as P;
        use ProjectSQLOriginRole as R;
        use ProjectSQLPlanRefKind as K;
        use nested::ProjectSQLCollectionDemandKind as CK;
        let ast = self.ast;
        let bindings = self.bindings.clone();
        let selected = _one(
            &bindings
                .definitions
                .iter()
                .filter(|d| Arc::ptr_eq(&entry_owner(&d.entry), self.selected_owner))
                .cloned()
                .collect::<Vec<_>>(),
            "selected SQL definition",
        )?;
        let mut captures = self.captures.clone();
        captures.sort_by_key(|item| item.r#ref.position);
        let mut collects = self.collects.clone();
        collects.sort_by_key(|item| item.r#ref.position);
        let mut plan = ProjectSQLPlan {
            literal_policy,
            parameters: self.query_parameters.clone(),
            literal_sites: Vec::new(),
            literal_slots: Vec::new(),
            bind_uses: Vec::new(),
            fixed_envelope: Arc::new(literals::ProjectSQLFixedEnvelope {
                scope: bindings.scope.clone(),
                policy: literal_policy,
                slots: Vec::new(),
                values: Vec::new(),
            }),
            scope: bindings.scope.clone(),
            bindings: bindings.clone(),
            sources: bindings.sources.clone(),
            blocks: self.blocks.clone(),
            input_uses: bindings.input_uses.clone(),
            source_ports: bindings.source_ports.clone(),
            input_ports: bindings.input_ports.clone(),
            all_exports: bindings.all_exports.clone(),
            exports: selected.exports.clone(),
            projections: self.projections.clone(),
            boundaries: bindings.boundaries.clone(),
            expression_block_uses: bindings.expression_block_uses.clone(),
            captures,
            symbols: self.symbols.clone(),
            origins: self.refs.origins.clone(),
            demands: self.demands.clone(),
            expression_sites: self.sites.clone(),
            expressions: self.expressions.clone(),
            operands: self.operands.clone(),
            stage_ports: self.ports.clone(),
            let_values: self.lets.clone(),
            filters: self.filters.clone(),
            joins: self.joins.clone(),
            join_inputs: self.join_inputs.clone(),
            join_ports: self.join_ports.clone(),
            relationship_matches: Vec::new(),
            join_tails: self.join_tails.clone(),
            single_matches: self.obligations.clone(),
            single_match_proofs: self.proof_images.clone(),
            aggregations: self.aggregate_stages.clone(),
            group_keys: self.group_keys.clone(),
            aggregates: self.aggregate_values.clone(),
            aggregate_projections: self.aggregate_projections.clone(),
            aggregate_risks: self.aggregate_risks.clone(),
            windows: self.window_values.clone(),
            window_uses: self.window_uses.clone(),
            window_arguments: self.window_arguments.clone(),
            window_policies: self.window_policies.clone(),
            window_projections: self.window_projections.clone(),
            result_boundaries: Vec::new(),
            result_ports: Vec::new(),
            distincts: Vec::new(),
            quotient_fields: Vec::new(),
            orders: Vec::new(),
            order_items: Vec::new(),
            order_expressions: Vec::new(),
            order_uses: Vec::new(),
            hidden_order_requirements: Vec::new(),
            result_limits: Vec::new(),
            result_exports: Vec::new(),
            set_bodies: Vec::new(),
            set_operands: Vec::new(),
            set_inputs: Vec::new(),
            set_columns: Vec::new(),
            values_bodies: Vec::new(),
            values_columns: Vec::new(),
            collects,
            unnests: Vec::new(),
        };
        if self.collects.len() != self.collect_refs.len() {
            return Err(Raised::value_error(
                "Every Collect read needs its one SELECT item.",
            ));
        }
        // The right input of an Unnest JOIN reads the element rows of a nested field of its
        // left row; that field's Collect read is found by lineage.
        let join_inputs_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoinInput>> = self
            .join_inputs
            .iter()
            .map(|v| (v.r#ref.clone(), v.clone()))
            .collect();
        let mut unnests = Vec::new();
        for join in plan.joins.clone() {
            let left = join_inputs_by_ref
                .get(&join.inputs.0)
                .cloned()
                .ok_or_else(key_error)?;
            let right = join_inputs_by_ref
                .get(&join.inputs.1)
                .cloned()
                .ok_or_else(key_error)?;
            let producer = right
                .producer
                .as_ref()
                .map(|p| {
                    self.definitions_by_ref
                        .get(p)
                        .cloned()
                        .ok_or_else(key_error)
                })
                .transpose()?;
            let Some(producer) = producer else {
                continue;
            };
            let producer_owner = entry_owner(&producer.entry);
            if producer_owner.unnest.is_none() {
                continue;
            }
            let semantic = nested::unnest_occurrence(self.completed, &producer_owner)?;
            let left_fields = &join.source.source.left_fields;
            strict_zip(&[left.ports.len(), left_fields.len()])?;
            let mut candidates = Vec::new();
            for (port, (binding, _)) in left.ports.iter().zip(left_fields) {
                let Some(binding) = binding else {
                    continue;
                };
                if Some(binding.identity.binding_position) != semantic.source_binding_position {
                    continue;
                }
                let image = self.join_ports_by_ref.get(port).ok_or_else(key_error)?;
                let field = port_evidence(image);
                let same = match (&field.resolved_type.nested, &semantic.nested_type) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                };
                // One relation may hand the same collection on under two names.
                if same
                    && semantic
                        .source_field
                        .as_ref()
                        .is_some_and(|f| f.name == field.name)
                {
                    candidates.push(port.clone());
                }
            }
            let source = _one(&candidates, "Unnest source port")?;
            let r#ref = self.refs.next(K::Unnest);
            let collect = nested::collect_of(&plan, &source)?.r#ref.clone();
            unnests.push(Arc::new(nested::ProjectSQLUnnest {
                r#ref,
                join: join.r#ref.clone(),
                input: right.r#ref.clone(),
                definition: producer.r#ref.clone(),
                source,
                collect,
                outputs: join
                    .outputs
                    .iter()
                    .skip(left.ports.len())
                    .cloned()
                    .collect(),
                semantic,
            }));
        }
        plan.unnests = unnests;
        let collections = results::build(ast, &plan, &mut self.refs)?;
        plan.result_boundaries = collections.result_boundaries.clone();
        plan.result_ports = collections.result_ports.clone();
        plan.distincts = collections.distincts.clone();
        plan.quotient_fields = collections.quotient_fields.clone();
        plan.orders = collections.orders.clone();
        plan.order_items = collections.order_items.clone();
        plan.order_expressions = collections.order_expressions.clone();
        plan.order_uses = collections.order_uses.clone();
        plan.hidden_order_requirements = collections.hidden_order_requirements.clone();
        plan.result_limits = collections.result_limits.clone();
        plan.result_exports = collections.result_exports.clone();
        plan.set_bodies = collections.set_bodies.clone();
        plan.set_operands = collections.set_operands.clone();
        plan.set_inputs = collections.set_inputs.clone();
        plan.set_columns = collections.set_columns.clone();
        plan.values_bodies = collections.values_bodies.clone();
        plan.values_columns = collections.values_columns.clone();
        let result_context = results::origin_context(&plan);
        let owners_by_definition: HashMap<Ref, Arc<ProjectDeclarationOccurrence>> = bindings
            .definitions
            .iter()
            .map(|d| (d.r#ref.clone(), entry_owner(&d.entry)))
            .collect();
        let owner_of = |r: &Ref| owners_by_definition.get(r).cloned().ok_or_else(key_error);
        let mut result_witnesses: Vec<(Ref, results::Witness)> = Vec::new();
        macro_rules! witnesses {
                ($($field:ident => $variant:ident),* $(,)?) => {
                    $(result_witnesses.extend(
                        plan.$field.iter().map(|w| (w.r#ref.clone(), results::Witness::$variant(w.clone()))),
                    );)*
                };
            }
        witnesses!(
            result_boundaries => ProjectSQLResultBoundary,
            result_ports => ProjectSQLResultPort,
            distincts => ProjectSQLDistinct,
            quotient_fields => ProjectSQLQuotientField,
            orders => ProjectSQLOrder,
            order_items => ProjectSQLOrderItem,
            order_expressions => ProjectSQLOrderExpression,
            order_uses => ProjectSQLOrderUse,
            hidden_order_requirements => ProjectSQLHiddenOrderRequirement,
            result_limits => ProjectSQLResultLimit,
            result_exports => ProjectSQLResultExport,
        );
        for (subject, witness) in result_witnesses {
            let (definition_ref, cause, antecedents, kind, provenance) =
                results::origin_parts(&witness, &result_context)?;
            let owner = owner_of(&definition_ref)?;
            let (demand_ref, demand_origin) = self.witness_origins(
                &subject,
                role_of(subject.kind)?,
                provenance,
                &owner,
                ProjectSQLCause::of(ast, cause)?,
                E::Witness4(witness.clone()),
                antecedents,
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLResultDemand(Arc::new(
                    results::ProjectSQLResultDemand {
                        r#ref: demand_ref,
                        subject,
                        kind,
                        witness,
                        origin: demand_origin,
                    },
                )));
        }
        let set_context = sets::origin_context(&plan);
        let mut set_witnesses: Vec<(Ref, sets::Witness)> = Vec::new();
        set_witnesses.extend(
            plan.set_bodies
                .iter()
                .map(|w| (w.r#ref.clone(), sets::Witness::ProjectSQLSetBody(w.clone()))),
        );
        set_witnesses.extend(plan.set_operands.iter().map(|w| {
            (
                w.r#ref.clone(),
                sets::Witness::ProjectSQLSetOperand(w.clone()),
            )
        }));
        set_witnesses.extend(plan.set_inputs.iter().map(|w| {
            (
                w.r#ref.clone(),
                sets::Witness::ProjectSQLSetInput(w.clone()),
            )
        }));
        set_witnesses.extend(plan.set_columns.iter().map(|w| {
            (
                w.r#ref.clone(),
                sets::Witness::ProjectSQLSetColumn(w.clone()),
            )
        }));
        for (subject, witness) in set_witnesses {
            let (definition_ref, cause, antecedents, provenance, kinds) =
                sets::origin_parts(ast, &witness, &set_context)?;
            let owner = owner_of(&definition_ref)?;
            for (kind, demand_ref, demand_origin) in self.kind_origins(
                &subject,
                provenance,
                &owner,
                ProjectSQLCause::of(ast, cause)?,
                E::Witness2(witness.clone()),
                antecedents,
                kinds,
            )? {
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLSetDemand(Arc::new(
                        sets::ProjectSQLSetDemand {
                            r#ref: demand_ref,
                            subject: subject.clone(),
                            kind,
                            witness: witness.clone(),
                            origin: demand_origin,
                        },
                    )));
            }
        }
        let values_context: HashMap<Ref, Arc<valuesplan::ProjectSQLValuesBody>> = plan
            .values_bodies
            .iter()
            .map(|b| (b.r#ref.clone(), b.clone()))
            .collect();
        let mut values_witnesses: Vec<(Ref, valuesplan::Witness)> = Vec::new();
        values_witnesses.extend(plan.values_bodies.iter().map(|w| {
            (
                w.r#ref.clone(),
                valuesplan::Witness::ProjectSQLValuesBody(w.clone()),
            )
        }));
        values_witnesses.extend(plan.values_columns.iter().map(|w| {
            (
                w.r#ref.clone(),
                valuesplan::Witness::ProjectSQLValuesColumn(w.clone()),
            )
        }));
        for (subject, witness) in values_witnesses {
            let (definition_ref, cause, antecedents, provenance, kinds) =
                valuesplan::origin_parts(ast, &witness, &values_context)?;
            let owner = owner_of(&definition_ref)?;
            for (kind, demand_ref, demand_origin) in self.kind_origins(
                &subject,
                provenance,
                &owner,
                ProjectSQLCause::of(ast, cause)?,
                E::Witness3(witness.clone()),
                antecedents,
                kinds,
            )? {
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLValuesDemand(Arc::new(
                        valuesplan::ProjectSQLValuesDemand {
                            r#ref: demand_ref,
                            subject: subject.clone(),
                            kind,
                            witness: witness.clone(),
                            origin: demand_origin,
                        },
                    )));
            }
        }
        let block_by_ref: HashMap<Ref, Arc<ProjectSQLSelectBlock>> = plan
            .blocks
            .iter()
            .map(|b| (b.r#ref.clone(), b.clone()))
            .collect();
        let export_by_ref: HashMap<Ref, Arc<ProjectSQLPort>> = bindings
            .all_exports
            .iter()
            .map(|p| (p.r#ref.clone(), p.clone()))
            .collect();
        for value in plan.collects.clone() {
            let block = block_by_ref.get(&value.block).ok_or_else(key_error)?;
            let owner = owner_of(&block.definition)?;
            let cause = ProjectSQLCause::SelectItem(value.semantic.item);
            let witness = CU::ProjectSQLCollect(value.clone());
            let (antecedents, kinds) = nested::origin_parts(&witness);
            let original = self.origin(
                &value.r#ref,
                R::Collect,
                P::Membership,
                &owner,
                cause.clone(),
                E::ProjectSQLCollect(value.clone()),
                antecedents,
            );
            let export = export_by_ref.get(&value.export).ok_or_else(key_error)?;
            let export_origin = self.origin(
                &value.export,
                R::Export,
                P::Value,
                &owner,
                cause.clone(),
                E::ProjectIROutputFieldOccurrence(export.field.clone()),
                vec![value.r#ref.clone()],
            );
            let limit = nested::collect_limit(&plan, &value)?;
            let mut ordered = vec![
                original.clone(),
                self.origin_of(&nested::collect_order(&plan, &value)?.r#ref)?,
            ];
            if let Some(limit) = &limit {
                ordered.push(self.origin_of(&limit.r#ref)?);
            }
            for (kind, subject, provenance) in kinds {
                let antecedents = match kind {
                    CK::Collect => vec![original.clone()],
                    CK::CollectOrder => ordered.clone(),
                    CK::CollectExport => vec![export_origin.clone()],
                    _ => return Err(key_error()),
                };
                let demand_ref = self.refs.next(K::Demand);
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    provenance,
                    &owner,
                    cause.clone(),
                    E::ProjectSQLCollect(value.clone()),
                    antecedents,
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLCollectionDemand(Arc::new(
                        nested::ProjectSQLCollectionDemand {
                            r#ref: demand_ref,
                            subject,
                            kind,
                            witness: witness.clone(),
                            origin: demand_origin,
                        },
                    )));
            }
        }
        for projection in nested::carried_projections(&plan) {
            use crate::py::ProjectSQLProjectionOrProjectSQLAggregateProjection as C;
            let (export, item) = match &projection {
                C::ProjectSQLProjection(p) => (p.export.clone(), p.semantic.item),
                C::ProjectSQLAggregateProjection(p) => (p.export.clone(), p.semantic.item),
            };
            let value = nested::collect_of(&plan, &export)?;
            let demand_ref = self.refs.next(K::Demand);
            let antecedent = self.origin_of(&export)?;
            let demand_origin = self.origin(
                &demand_ref,
                R::Demand,
                P::TypeProof,
                &nested::carried_owner(&projection),
                ProjectSQLCause::SelectItem(item),
                E::ProjectSQLCollect(value.clone()),
                vec![antecedent],
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLCollectionDemand(Arc::new(
                    nested::ProjectSQLCollectionDemand {
                        r#ref: demand_ref,
                        subject: export,
                        kind: CK::CollectExport,
                        witness: CU::ProjectSQLCollect(value),
                        origin: demand_origin,
                    },
                )));
        }
        let join_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoin>> = plan
            .joins
            .iter()
            .map(|j| (j.r#ref.clone(), j.clone()))
            .collect();
        for value in plan.unnests.clone() {
            let join = join_by_ref.get(&value.join).ok_or_else(key_error)?;
            let r#use = &join.source.condition.r#use;
            let (owner, cause) = (
                r#use.owner.clone(),
                ProjectSQLCause::JoinClause(r#use.clause),
            );
            let witness = CU::ProjectSQLUnnest(value.clone());
            let (antecedents, kinds) = nested::origin_parts(&witness);
            let original = self.origin(
                &value.r#ref,
                R::Unnest,
                P::Membership,
                &owner,
                cause.clone(),
                E::ProjectSQLUnnest(value.clone()),
                antecedents,
            );
            let source = vec![original.clone(), self.origin_of(&value.collect)?];
            for (kind, subject, provenance) in kinds {
                let antecedents = match kind {
                    CK::UnnestRows => vec![original.clone()],
                    CK::UnnestSource => source.clone(),
                    _ => return Err(key_error()),
                };
                let demand_ref = self.refs.next(K::Demand);
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    provenance,
                    &owner,
                    cause.clone(),
                    E::ProjectSQLUnnest(value.clone()),
                    antecedents,
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLCollectionDemand(Arc::new(
                        nested::ProjectSQLCollectionDemand {
                            r#ref: demand_ref,
                            subject,
                            kind,
                            witness: witness.clone(),
                            origin: demand_origin,
                        },
                    )));
            }
        }
        plan.origins = self.refs.origins.clone();
        plan.demands = self.demands.clone();
        let built = {
            let refs = &mut self.refs;
            literals::build(ast, &plan, literal_policy, &mut |kind| refs.next(kind))?
        };
        plan.literal_policy = built.literal_policy;
        plan.literal_sites = built.literal_sites;
        plan.literal_slots = built.literal_slots;
        plan.bind_uses = built.bind_uses;
        plan.fixed_envelope = built.fixed_envelope;
        plan.expressions = built.expressions;
        let mut literal_witnesses: Vec<(Ref, literals::Witness)> = Vec::new();
        literal_witnesses.extend(plan.literal_sites.iter().map(|w| {
            (
                w.r#ref.clone(),
                literals::Witness::ProjectSQLLiteralSite(w.clone()),
            )
        }));
        literal_witnesses.extend(plan.literal_slots.iter().map(|w| {
            (
                w.r#ref.clone(),
                literals::Witness::ProjectSQLLiteralSlot(w.clone()),
            )
        }));
        literal_witnesses.extend(plan.fixed_envelope.values.iter().map(|w| {
            (
                w.r#ref.clone(),
                literals::Witness::ProjectSQLFixedLiteralValue(w.clone()),
            )
        }));
        literal_witnesses.extend(plan.bind_uses.iter().map(|w| {
            (
                w.r#ref.clone(),
                literals::Witness::ProjectSQLBindUse(w.clone()),
            )
        }));
        for (subject, witness) in literal_witnesses {
            let (literal_site, antecedents, provenance) = literals::origin_parts(&witness);
            self.origin(
                &subject,
                role_of(subject.kind)?,
                provenance,
                &literal_site.position.owner,
                ProjectSQLCause::Expression(Expr::LiteralExpr(literal_site.position.literal)),
                E::Witness(witness),
                antecedents,
            );
        }
        let contexts = literals::context_index(&plan);
        strict_zip(&[plan.bind_uses.len(), plan.fixed_envelope.values.len()])?;
        for (r#use, value) in plan.bind_uses.iter().zip(&plan.fixed_envelope.values) {
            let demand_ref = self.refs.next(K::Demand);
            let literal_site = &r#use.slot.site;
            let antecedents = vec![
                self.origin_of(&r#use.r#ref)?,
                self.origin_of(&r#use.slot.r#ref)?,
                self.origin_of(&value.r#ref)?,
            ];
            let demand_origin = self.origin(
                &demand_ref,
                R::Demand,
                P::TypeProof,
                &literal_site.position.owner,
                ProjectSQLCause::Expression(Expr::LiteralExpr(literal_site.position.literal)),
                E::Witness(literals::Witness::ProjectSQLBindUse(r#use.clone())),
                antecedents,
            );
            self.demands
                .push(ProjectSQLDemand::ProjectSQLLiteralDemand(Arc::new(
                    literals::ProjectSQLLiteralDemand {
                        r#ref: demand_ref,
                        subject: r#use.r#ref.clone(),
                        r#use: r#use.clone(),
                        value: value.clone(),
                        contexts: literals::demand_contexts(literal_site, &contexts)?,
                        requirements: literals::ProjectSQLLiteralRequirement::ALL.to_vec(),
                        origin: demand_origin,
                    },
                )));
        }
        plan.origins = self.refs.origins.clone();
        plan.demands = self.demands.clone();
        Ok(plan)
    }
}
