//! Mirror of `pietto._project.project_sql_emission_unnest` (`src/pietto/_project/project_sql_emission_unnest.py`, 174 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use std::sync::Arc;

use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_plan::_project::project_sql_plan::CompiledSQLUnnest;
use pietto_plan::_project::project_sql_plan_nested::ProjectSQLUnnest;

use crate::_project::project_sql_emission_ast::{OrCompiled, SQLSymbol, plan_problem, unit_column};
use crate::_project::project_sql_emission_contract::Blocker;
use crate::_project::project_sql_emission_nested::{GroupColumn, original_group};
use crate::_project::project_sql_emission_results::PortObject;
use crate::_project::project_sql_emission_rows::{PlanRef, Realization, StageColumn};

/// An Unnest occurrence: the plan's, or the compiled plan's own record.
pub type UnnestRef = OrCompiled<ProjectSQLUnnest, CompiledSQLUnnest>;
impl UnnestRef {
    /// `unnest.source`.
    pub fn source_ref(&self) -> PlanRef {
        match self {
            Self::Project(u) => u.source.clone().into(),
            Self::Compiled(u) => u.source.clone().into(),
        }
    }
    /// `unnest.collect`.
    pub fn collect_ref(&self) -> PlanRef {
        match self {
            Self::Project(u) => u.collect.clone().into(),
            Self::Compiled(u) => u.collect.clone().into(),
        }
    }
    /// `len(unnest.outputs)`.
    pub fn outputs_len(&self) -> usize {
        match self {
            Self::Project(u) => u.outputs.len(),
            Self::Compiled(u) => u.outputs.len(),
        }
    }
}

/// py: `_project/project_sql_emission_unnest.py:35`
/// Schema-qualified, one argument per call: never the bare multi-argument form.
pub const FUNCTION: &str = "pg_catalog.unnest";

/// py: `_project/project_sql_emission_unnest.py:37`
pub const KINDS: &[AuthoredJoinKind] = &[
    AuthoredJoinKind::Cross,
    AuthoredJoinKind::Inner,
    AuthoredJoinKind::Left,
];

/// py: `_project/project_sql_emission_unnest.py:43`
/// One JOIN left input entry at a nested port: a Collect group, never a value. `group` is the
/// left producer's Collect or result group column there; `count` names its count column and
/// `arrays` its array columns in child order; `children` are the child terminal realizations
/// (None for a child without a scalar one). It has no scalar realization.
pub struct NestedRead {
    pub position: i64,
    pub port: PortObject,
    /// The left input's alias (None: the reading body's own alias).
    pub scope: Option<Arc<SQLSymbol>>,
    /// The left producer's Collect or result group column there.
    pub group: GroupColumn,
    pub count: String,
    pub arrays: Vec<String>,
    pub children: Vec<Option<Arc<Realization>>>,
}

/// py: `_project/project_sql_emission_unnest.py:62`
/// One element column of an Unnest, shaped like a named producer column.
pub struct UnnestColumn {
    pub position: i64,
    pub column: Arc<StageColumn>,
}

/// py: `_project/project_sql_emission_unnest.py:70`
/// The producer of one Unnest JOIN right input; never a CTE.
pub struct UnnestRows {
    pub unnest: UnnestRef,
    pub scope: Arc<SQLSymbol>,
    pub arrays: Vec<String>,
    pub columns: Vec<Arc<UnnestColumn>>,
}

/// py: `_project/project_sql_emission_unnest.py:85`
/// A nested JOIN output that cannot be read as a scalar column; `read` retains the exact
/// Collect group for a later Unnest or nested projection.
pub struct WithheldPort {
    pub position: i64,
    pub port: PortObject,
    pub read: Option<Arc<NestedRead>>,
}

/// Python identity (`eq=False`) equality and hash.
macro_rules! identity {
    ($($t:ty),* $(,)?) => {
        $(impl PartialEq for $t {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $t {}
        impl std::hash::Hash for $t {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        })*
    };
}
identity!(NestedRead, UnnestColumn, UnnestRows, WithheldPort);
name_debug!(NestedRead, UnnestColumn, UnnestRows, WithheldPort);

/// py: `_project/project_sql_emission_unnest.py:97`
/// The left input entry of the nested port `port` at `position`. `column` is the left
/// producer's column there (None for a column that is no group); `scope` the left alias.
pub fn nested_read(
    column: Option<&GroupColumn>,
    position: i64,
    port: &PortObject,
    scope: Option<&Arc<SQLSymbol>>,
) -> Result<Arc<NestedRead>, Arc<Blocker>> {
    let Some((column, group)) = column.and_then(|c| Some((c, original_group(c)?))) else {
        return Err(plan_problem(
            "PIE-B1001",
            "internal_nested_read_without_group",
            &port.plan_ref(),
            None,
        ));
    };
    let unit = match &group.lateral.target.producer {
        crate::_project::project_sql_emission_ast::Producer::Unit(unit) => unit,
        _ => panic!("AttributeError: a Collect reads a generated unit"),
    };
    let children = (0..group.lateral.target.producer_width())
        .map(|i| unit_column(unit, i).realization.clone())
        .collect();
    let carriers = column.carriers();
    Ok(Arc::new(NestedRead {
        position,
        port: port.clone(),
        scope: scope.cloned(),
        group: column.clone(),
        count: carriers[0].1.clone(),
        arrays: carriers[1..]
            .iter()
            .map(|(_, label, _)| label.clone())
            .collect(),
        children,
    }))
}

/// py: `_project/project_sql_emission_unnest.py:123`
/// Realize one Unnest JOIN right input over its realized left input. `terminals` are the
/// Unnest definition's export ports (their refs), one per child, in child order.
pub fn realize_unnest(
    unnest: &UnnestRef,
    left: &crate::_project::project_sql_emission_joins::JoinInput,
    kind: AuthoredJoinKind,
    terminals: &[PlanRef],
) -> Result<Arc<UnnestRows>, Arc<Blocker>> {
    use crate::py::StageColumnOrNestedRead as Read;
    let unnest_ref = unnest.r#ref();
    let refused = |detail: &str| plan_problem("PIE-B1001", detail, &unnest_ref, None);
    if !KINDS.contains(&kind) {
        return Err(refused("internal_unnest_join_kind_drift"));
    }
    let at: Vec<usize> = left
        .ports
        .iter()
        .enumerate()
        .filter(|(_, port)| **port == unnest.source_ref())
        .map(|(i, _)| i)
        .collect();
    let [at] = at[..] else {
        return Err(refused("internal_unnest_source_not_in_left_input"));
    };
    let Read::NestedRead(read) = &left.columns[at] else {
        return Err(refused("internal_unnest_source_not_nested"));
    };
    let Some(group) =
        original_group(&read.group).filter(|g| g.collect.r#ref() == unnest.collect_ref())
    else {
        return Err(refused("internal_unnest_collect_drift"));
    };
    let width = read.arrays.len();
    if width == 0
        || width != unnest.outputs_len()
        || width != terminals.len()
        || width != read.children.len()
    {
        return Err(refused("internal_unnest_children_drift"));
    }
    let unit = match &group.lateral.target.producer {
        crate::_project::project_sql_emission_ast::Producer::Unit(unit) => unit,
        _ => panic!("AttributeError: a Collect reads a generated unit"),
    };
    let width_of_producer = group.lateral.target.producer_width();
    assert_eq!(
        terminals.len(),
        width_of_producer,
        "ValueError: zip() arguments differ in length"
    );
    let columns = terminals
        .iter()
        .enumerate()
        .map(|(j, terminal)| {
            let mut child = (*unit_column(unit, j)).clone();
            child.position = j as i64;
            child.name = format!("c{j}");
            child.terminal = terminal.clone();
            child.scope = None;
            Arc::new(UnnestColumn {
                position: j as i64,
                column: Arc::new(child),
            })
        })
        .collect();
    Ok(Arc::new(UnnestRows {
        unnest: unnest.clone(),
        scope: left.symbol.clone(),
        arrays: read.arrays.clone(),
        columns,
    }))
}

/// py: `_project/project_sql_emission_unnest.py:171`
/// `ROWS FROM`'s open and close, its alias and its column list (4), then per child the call,
/// its scope, its array and its column alias (4 each).
pub fn node_count(item: &UnnestRows) -> i64 {
    4 + 4 * item.arrays.len() as i64
}
