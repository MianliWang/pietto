//! Mirror of `pietto._project.project_sql_emission_scopes` (`src/pietto/_project/project_sql_emission_scopes.py`, 238 lines; Pietto 191f0eed).
//!
//! Exact definition/use/terminal images, including graphs with later operators.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::{CompiledSQLDefinition, CompiledSQLPort};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDefinition, ProjectSQLInputUse, ProjectSQLPlan, ProjectSQLPlanRef as Ref,
    ProjectSQLPort, Raised,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPort;
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use pietto_plan::py::{
    ProjectSQLPlanOrProjectSQLPlanUnavailable, ProjectSQLPortOrProjectSQLResultPort,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;

use crate::_project::project_sql_emission_ast::{CompiledSubject, OrCompiled};

/// A canonical export's terminal: a source or input port, or a result port; on the compiled
/// path (`_emit_compiled`) the compiled plan's port.
#[derive(Clone)]
pub enum Terminal {
    ProjectSQLPort(Arc<ProjectSQLPort>),
    ProjectSQLResultPort(Arc<ProjectSQLResultPort>),
    Compiled(Arc<CompiledSQLPort>),
}
impl From<ProjectSQLPortOrProjectSQLResultPort> for Terminal {
    fn from(terminal: ProjectSQLPortOrProjectSQLResultPort) -> Self {
        match terminal {
            ProjectSQLPortOrProjectSQLResultPort::ProjectSQLPort(p) => Self::ProjectSQLPort(p),
            ProjectSQLPortOrProjectSQLResultPort::ProjectSQLResultPort(p) => {
                Self::ProjectSQLResultPort(p)
            }
        }
    }
}

/// `ScopeDefinition.original`: the plan definition, or the compiled plan's.
pub type DefinitionObject = OrCompiled<ProjectSQLDefinition, CompiledSQLDefinition>;
/// A project port, or the compiled plan's port.
pub type PortOrCompiled = OrCompiled<ProjectSQLPort, CompiledSQLPort>;

/// py: `_project/project_sql_emission_scopes.py:22`
pub struct ScopeDefinition {
    pub original: DefinitionObject,
    pub terminals: Vec<Terminal>,
}
impl PartialEq for ScopeDefinition {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ScopeDefinition {}
impl std::hash::Hash for ScopeDefinition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_scopes.py:28`
pub struct TerminalBinding {
    pub canonical: PortOrCompiled,
    pub terminal: Terminal,
    pub input_port: PortOrCompiled,
}
impl PartialEq for TerminalBinding {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for TerminalBinding {}
impl std::hash::Hash for TerminalBinding {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_scopes.py:35`
pub struct ScopeUse {
    pub original: OrCompiled<ProjectSQLInputUse, CompiledSubject>,
    pub producer: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    pub consumer: std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>,
    pub bindings:
        Vec<std::sync::Arc<crate::_project::project_sql_emission_scopes::TerminalBinding>>,
}
impl PartialEq for ScopeUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ScopeUse {}
impl std::hash::Hash for ScopeUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_scopes.py:43`
pub struct EmissionLayout {
    pub verification: Arc<ProjectSQLPlanVerification>,
    pub definitions:
        Vec<std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeDefinition>>,
    pub uses: Vec<std::sync::Arc<crate::_project::project_sql_emission_scopes::ScopeUse>>,
}
impl PartialEq for EmissionLayout {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for EmissionLayout {}
impl std::hash::Hash for EmissionLayout {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `a is b` of two terminals.
pub fn same_terminal(a: &Terminal, b: &Terminal) -> bool {
    match (a, b) {
        (Terminal::ProjectSQLPort(a), Terminal::ProjectSQLPort(b)) => Arc::ptr_eq(a, b),
        (Terminal::ProjectSQLResultPort(a), Terminal::ProjectSQLResultPort(b)) => Arc::ptr_eq(a, b),
        (Terminal::Compiled(a), Terminal::Compiled(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_emission_scopes.py:49`
pub fn build_emission_layout(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<EmissionLayout>, Raised> {
    #[cfg(feature = "forge-hooks")]
    crate::_project::forge_hooks::called("scopes.build_emission_layout");
    let view = inspect_project_sql_plan(ast, verification)?;
    let definitions = view
        .definitions()
        .iter()
        .map(|d| {
            Ok(Arc::new(ScopeDefinition {
                original: d.clone().into(),
                terminals: (view.terminal_exports(&d.r#ref)?.into_iter())
                    .map(Terminal::from)
                    .collect(),
            }))
        })
        .collect::<Result<Vec<_>, Raised>>()?;
    let by_ref: IndexMap<&Arc<Ref>, &Arc<ScopeDefinition>> = definitions
        .iter()
        .map(|d| (&d.original.project().r#ref, d))
        .collect();
    let key_error = || Raised::new("KeyError", "");
    let mut uses = Vec::new();
    for r#use in view.input_uses() {
        let producer = *by_ref.get(&r#use.producer).ok_or_else(key_error)?;
        let consumer = *by_ref.get(&r#use.consumer).ok_or_else(key_error)?;
        let terminals = view.input_terminals(&r#use.r#ref)?;
        let exports = &producer.original.project().exports;
        if exports.len() != terminals.len() || exports.len() != r#use.ports.len() {
            return Err(Raised::value_error("zip() arguments differ in length"));
        }
        let bindings = exports
            .iter()
            .zip(terminals)
            .zip(&r#use.ports)
            .map(|((canonical, terminal), port)| {
                Arc::new(TerminalBinding {
                    canonical: canonical.clone().into(),
                    terminal: terminal.into(),
                    input_port: port.clone().into(),
                })
            })
            .collect();
        uses.push(Arc::new(ScopeUse {
            original: r#use.clone().into(),
            producer: producer.clone(),
            consumer: consumer.clone(),
            bindings,
        }));
    }
    Ok(Arc::new(EmissionLayout {
        verification: verification.clone(),
        definitions,
        uses,
    }))
}

#[allow(clippy::mutable_key_type)]
/// py: `_project/project_sql_emission_scopes.py:75`: reconstruct terminal images and graph
/// order from the original plan. Python's type checks hold by construction; a raised
/// `AttributeError`/`TypeError`/`ValueError`/`IndexError`/`KeyError` is `false`.
pub fn verify_emission_layout(
    ast: &Ast,
    layout: &EmissionLayout,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> bool {
    let ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) = &verification.plan else {
        return false;
    };
    if !Arc::ptr_eq(&layout.verification, verification)
        || !verify_project_sql_plan(
            ast,
            &verification.plan,
            &verification.completed,
            &verification.analysis_bundle,
            &verification.selected_owner,
            verification.literal_policy,
            verification.envelope.as_ref(),
        )
        .is_ok_and(|checked| checked.verified())
        || layout.definitions.len() != plan.bindings.definitions.len()
        || layout.uses.len() != plan.input_uses.len()
    {
        return false;
    }
    layout_holds(layout, plan).unwrap_or(false)
}

#[allow(clippy::mutable_key_type)]
fn layout_holds(layout: &EmissionLayout, plan: &ProjectSQLPlan) -> Option<bool> {
    // Independent of the inspection helper used by construction. Canonical exports and their
    // actual terminal result ports are distinct objects.
    let results: IndexMap<&Arc<Ref>, _> = plan.result_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let mut terminals: IndexMap<&Arc<Ref>, Terminal> = plan
        .source_ports
        .iter()
        .map(|p| (&p.r#ref, Terminal::ProjectSQLPort(p.clone())))
        .collect();
    // An Unnest's element ports are their own terminals (U1).
    for definition in &plan.bindings.definitions {
        if matches!(
            definition.entry.owner().definition,
            OwnerDefinition::UnnestRelationDef(_)
        ) {
            for port in &definition.exports {
                terminals.insert(&port.r#ref, Terminal::ProjectSQLPort(port.clone()));
            }
        }
    }
    for image in &plan.result_exports {
        let Some(result) = results.get(&image.port) else {
            return Some(false);
        };
        if terminals.contains_key(&image.canonical.r#ref) {
            return Some(false);
        }
        let result = Terminal::ProjectSQLResultPort((*result).clone());
        terminals.insert(&image.canonical.r#ref, result);
    }
    let mut definitions: IndexMap<&Arc<Ref>, &Arc<ScopeDefinition>> = IndexMap::new();
    let mut positions: IndexMap<&Arc<Ref>, usize> = IndexMap::new();
    for (i, (image, original)) in layout
        .definitions
        .iter()
        .zip(&plan.bindings.definitions)
        .enumerate()
    {
        if !Arc::ptr_eq(image.original.project(), original)
            || image.terminals.len() != original.exports.len()
            || definitions.contains_key(&original.r#ref)
        {
            return Some(false);
        }
        for (terminal, canonical) in image.terminals.iter().zip(&original.exports) {
            if !same_terminal(terminal, terminals.get(&canonical.r#ref)?) {
                return Some(false);
            }
        }
        definitions.insert(&original.r#ref, image);
        positions.insert(&original.r#ref, i);
    }
    let mut observed: HashSet<&Arc<Ref>> = HashSet::new();
    for (image, original) in layout.uses.iter().zip(&plan.input_uses) {
        if !Arc::ptr_eq(image.original.project(), original)
            || observed.contains(&original.r#ref)
            || !Arc::ptr_eq(&image.producer, definitions.get(&original.producer)?)
            || !Arc::ptr_eq(&image.consumer, definitions.get(&original.consumer)?)
            || positions.get(&original.producer)? >= positions.get(&original.consumer)?
            || image.bindings.len() != original.ports.len()
            || image.bindings.len() != image.producer.original.project().exports.len()
        {
            return Some(false);
        }
        observed.insert(&original.r#ref);
        for ((binding, port), canonical) in image
            .bindings
            .iter()
            .zip(&original.ports)
            .zip(&image.producer.original.project().exports)
        {
            if !Arc::ptr_eq(binding.canonical.project(), canonical)
                || !same_terminal(&binding.terminal, terminals.get(&canonical.r#ref)?)
                || !Arc::ptr_eq(binding.input_port.project(), port)
                || !Arc::ptr_eq(&port.owner, &original.r#ref)
                || !port
                    .producer_port
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &canonical.r#ref))
            {
                return Some(false);
            }
        }
    }
    Some(true)
}

// Plan refs hash and compare by address (`eq=False`); clippy sees interior mutability deep
// in the scope they hold.
#[allow(clippy::mutable_key_type)]
/// py: `_project/project_sql_emission_scopes.py:169`: trace retained field-only port edges for
/// physical-premise applicability.
pub fn projection_sources(plan: &ProjectSQLPlan) -> IndexMap<Arc<Ref>, Arc<ProjectSQLPort>> {
    let mut sources: IndexMap<Arc<Ref>, Arc<ProjectSQLPort>> = plan
        .source_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p.clone()))
        .collect();
    for projection in &plan.projections {
        if let Some(source) = projection.source_port.as_ref().and_then(|s| sources.get(s)) {
            let source = source.clone();
            sources.insert(projection.export.clone(), source);
        }
    }
    sources
}

#[allow(clippy::mutable_key_type)]
/// py: `_project/project_sql_emission_scopes.py:178`: map each stage port to the input port it
/// carries unmodified, when it does.
pub fn stage_origins(plan: &ProjectSQLPlan) -> IndexMap<Arc<Ref>, Arc<ProjectSQLPort>> {
    let inputs: IndexMap<&Arc<Ref>, &Arc<ProjectSQLPort>> =
        plan.input_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let mut origins: IndexMap<Arc<Ref>, Arc<ProjectSQLPort>> = IndexMap::new();
    for port in &plan.stage_ports {
        let origin = match inputs.get(&port.source) {
            Some(input) => Some((*input).clone()),
            None => origins.get(&port.source).cloned(),
        };
        if let Some(origin) = origin {
            origins.insert(port.r#ref.clone(), origin);
        }
    }
    origins
}

/// `getattr(expression, "port", None)` of a plan expression.
pub fn expression_port(expression: &ProjectSQLExpression) -> Option<&Arc<Ref>> {
    match expression {
        ProjectSQLExpression::ProjectSQLReference(e) => Some(&e.port),
        ProjectSQLExpression::ProjectSQLJoinedReference(e) => Some(&e.port),
        ProjectSQLExpression::ProjectSQLMatchReference(e) => Some(&e.port),
        ProjectSQLExpression::ProjectSQLAnyReference(e) => e.port.as_ref(),
        ProjectSQLExpression::ProjectSQLListOperation(e) => Some(&e.port),
        ProjectSQLExpression::ProjectSQLResultReference(e) => Some(&e.port),
        ProjectSQLExpression::ProjectSQLWindowReference(e) => Some(&e.port),
        _ => None,
    }
}

#[allow(clippy::mutable_key_type)]
/// py: `_project/project_sql_emission_scopes.py:191`: the source port each reference expression
/// reads, following retained stage links.
pub fn reference_source_ports(
    plan: &ProjectSQLPlan,
) -> IndexMap<Arc<Ref>, (ProjectSQLExpression, Arc<ProjectSQLPort>)> {
    let sources = projection_sources(plan);
    let origins = stage_origins(plan);
    let block_uses: IndexMap<&Arc<Ref>, _> = plan
        .expression_block_uses
        .iter()
        .map(|u| (&u.r#ref, u))
        .collect();
    let definitions: IndexMap<&Arc<Ref>, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (&d.r#ref, d))
        .collect();
    let mut carried: IndexMap<&Arc<Ref>, &Arc<Ref>> = plan
        .input_ports
        .iter()
        .filter_map(|p| {
            p.producer_port
                .as_ref()
                .map(|producer| (&p.r#ref, producer))
        })
        .collect();
    carried.extend(plan.stage_ports.iter().map(|p| (&p.r#ref, &p.source)));
    carried.extend(plan.join_ports.iter().map(|p| (&p.r#ref, &p.source)));
    carried.extend(plan.result_ports.iter().map(|p| (&p.r#ref, &p.source)));
    let mut result = IndexMap::new();
    for expression in &plan.expressions {
        if let ProjectSQLExpression::ProjectSQLAnyReference(any) = expression {
            let mut reference = any.port.clone();
            if let Some(r#use) = &any.r#use {
                let position = any.position.expect("a block-use reference has a position");
                let r#use = block_uses[r#use];
                reference = Some(
                    definitions[&r#use.producer].exports[position as usize]
                        .r#ref
                        .clone(),
                );
            }
            // Python's dict lookups by `None` miss every key.
            let mut seen: HashSet<Arc<Ref>> = HashSet::new();
            while let Some(current) = reference.clone() {
                if sources.contains_key(&current) || seen.contains(&current) {
                    break;
                }
                let Some(next) = carried.get(&current) else {
                    break;
                };
                seen.insert(current);
                reference = Some((*next).clone());
            }
            if let Some(source_port) = reference.as_ref().and_then(|r| sources.get(r)) {
                result.insert(any.r#ref.clone(), (expression.clone(), source_port.clone()));
            }
            continue;
        }
        let Some(port) = expression_port(expression).and_then(|p| origins.get(p)) else {
            continue;
        };
        let Some(producer) = &port.producer_port else {
            continue;
        };
        if let Some(source_port) = sources.get(producer) {
            result.insert(
                expression.r#ref().clone(),
                (expression.clone(), source_port.clone()),
            );
        }
    }
    result
}

/// Opaque `Debug` (the plan objects these hold have none), so holders can derive it.
macro_rules! opaque_debug {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
opaque_debug!(ScopeDefinition, TerminalBinding, ScopeUse, EmissionLayout);
