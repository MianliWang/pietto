//! Implementations of lower crates' port traits (crate-dag section 4).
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

/// Port `EmissionPort`: implemented in `pietto-emit`.
pub trait EmissionPort: Send + Sync {
    /// `pietto._project.project_sql_emission_windows.ParameterStatic` (`project_sql_plan_windows:1002`)
    type ParameterStatic;
    /// `pietto._project.project_sql_emission_joins.resolved_null_rejected_ports` (called from `project_sql_plan_joins:309`)
    fn resolved_null_rejected_ports(
        &self,
        kind: pietto_ast::ast_nodes::AuthoredJoinKind,
        equalities: &[(
            crate::_project::project_sql_plan_joins::ReadPort,
            crate::_project::project_sql_plan_joins::ReadPort,
        )],
        predicate: Option<usize>,
        nodes: &std::collections::HashMap<
            usize,
            crate::_project::project_sql_plan_joins::ConditionNode,
        >,
    ) -> std::collections::HashSet<crate::_project::project_sql_plan_joins::ReadPort>;
    /// `pietto._project.project_sql_emission_aggregation.DEMAND_RULES` (`project_sql_plan_requirements:1575`)
    fn aggregation_demand_rules(&self) -> &'static [(&'static str, &'static str)];
    /// `pietto._project.project_sql_emission_windows.DEMAND_RULES` (`project_sql_plan_requirements:1576`)
    fn window_demand_rules(&self) -> &'static [(&'static str, &'static str)];
    /// `pietto._project.project_sql_emission_results.DEMAND_RULES` (`project_sql_plan_requirements:1577`)
    fn result_demand_rules(&self) -> &'static [(&'static str, &'static str)];
    /// `pietto._project.project_sql_emission_rows.LOGICAL` (`project_sql_plan_requirements:1578`)
    fn row_logical(&self) -> &'static [&'static str];
    /// `pietto._project.project_sql_emission_rows.R05_OPERATIONS.values()` (`project_sql_plan_requirements:1578`)
    fn row_r05_operation_roles(&self) -> &'static [&'static str];
    /// `pietto._project.project_sql_emission_rows.REQUIREMENT_RULES` (`project_sql_plan_requirements:1578`)
    fn row_requirement_rules(&self) -> &'static [(&'static str, &'static str)];
}
