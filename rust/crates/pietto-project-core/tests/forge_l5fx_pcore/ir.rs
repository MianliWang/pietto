//! Shared IR builders of the `test_ir_project_*` ports: `_semantic_project`, `_build_plan`,
//! `_build`, `_fact` and `_build_stage` of the Python files.

use std::sync::Arc;

use pietto_project_core::_project::model::ProjectSemanticResult;
use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use pietto_project_core::_project::project_ir::ProjectIRSnapshotScope;
use pietto_project_core::_project::project_ir_composition::{
    ProjectIRProjectPlan, build_project_ir_project_plan,
};
use pietto_project_core::_project::project_ir_construction::{
    ProjectIRAllocationState, ProjectIRSingleRelationFragment,
    build_project_ir_single_relation_fragment,
};
use pietto_project_core::_project::project_ir_evaluation_context::{
    ProjectIREvaluationContextStage, build_project_ir_evaluation_context_stage,
};

use crate::forge::{Project, Stages};

/// `_semantic_project(root, files)`: parsed ok, with module semantic and attribution facts.
pub fn semantic_project(
    name: &str,
    files: &[(&str, &str)],
) -> (Stages, Arc<ProjectSemanticResult>) {
    let (stages, semantic) = Project::new(name, files).semantic();
    assert!(semantic.module_semantic_facts.is_some());
    assert!(semantic.module_attribution_facts.is_some());
    (stages, semantic)
}

/// `ProjectIRAllocationState(scope=ProjectIRSnapshotScope())`.
pub fn allocation() -> Arc<ProjectIRAllocationState> {
    ProjectIRAllocationState::new(ProjectIRSnapshotScope::new(), 0, 0, 0, 0)
}

/// `_build_plan(semantic)`.
pub fn build_plan(stages: &Stages, semantic: &ProjectSemanticResult) -> Arc<ProjectIRProjectPlan> {
    build_project_ir_project_plan(
        &stages.ast,
        semantic.module_semantic_facts.as_ref().expect("facts"),
        semantic
            .module_attribution_facts
            .as_ref()
            .expect("attribution"),
        &allocation(),
    )
}

/// `_fact(semantic, name)`: the one relation fact declared `name`.
pub fn fact(
    semantic: &ProjectSemanticResult,
    name: &str,
) -> Arc<ProjectModuleRelationSemanticFacts> {
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let matches: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|fact| fact.owner.identity.declared_name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `_build(semantic, name, allocation)`.
pub fn build(
    stages: &Stages,
    semantic: &ProjectSemanticResult,
    name: &str,
    allocation: &Arc<ProjectIRAllocationState>,
) -> ProjectIRSingleRelationFragment {
    build_project_ir_single_relation_fragment(
        &stages.ast,
        &fact(semantic, name),
        semantic
            .module_attribution_facts
            .as_ref()
            .expect("attribution"),
        allocation,
    )
}

/// `_build_stage(semantic)`.
pub fn build_stage(
    stages: &Stages,
    semantic: &ProjectSemanticResult,
) -> Arc<ProjectIREvaluationContextStage> {
    build_project_ir_evaluation_context_stage(&build_plan(stages, semantic))
}

/// `facts.owner.identity.declared_name`.
pub fn declared(facts: &ProjectModuleRelationSemanticFacts) -> String {
    facts.owner.identity.declared_name.clone()
}
