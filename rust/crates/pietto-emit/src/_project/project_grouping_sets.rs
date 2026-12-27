//! The grouping sets of a stage of a plan as DuckDB and SQLite projects write them.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use crate::_project::project_sql_emission_aggregation::{FLAG_FUNCTIONS, group_key_item};
use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_aggregation::{ProjectSQLAggregate, aggregate_call};
use pietto_semantic::semantic::grouping_sets;

/// The sets of the one stage of `plan` that groups, if it does.
#[must_use]
pub fn sets_of(plan: &ProjectSQLPlan) -> &[Vec<usize>] {
    plan.aggregations.first().map_or(&[], |stage| &stage.sets)
}

/// Whether `function` gives the flags of the keys that a set totals.
#[must_use]
pub fn is_flag(function: &str) -> bool {
    FLAG_FUNCTIONS.contains(&function)
}

/// The places of the keys that the flag `found` reads among those of its stage.
#[must_use]
pub fn flag_places(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    found: &ProjectSQLAggregate,
) -> Option<Vec<usize>> {
    let stage = (plan.aggregations.iter()).find(|stage| stage.r#ref == found.aggregation)?;
    let item = |key: &_| {
        let key = plan.group_keys.iter().find(|k| k.r#ref == *key)?;
        Some(group_key_item(&key.source))
    };
    let items: Vec<_> = stage.keys.iter().map(item).collect::<Option<_>>()?;
    grouping_sets::flag_places(ast, &items, aggregate_call(ast, &found.source))
}

/// The most that the flags of `keys` keys are as one number; None past 64 bits.
#[must_use]
pub fn most(keys: usize) -> Option<i64> {
    let bits = u32::try_from(keys).ok()?;
    1_i64
        .checked_shl(bits)
        .filter(|all| *all > 0)
        .map(|all| all - 1)
}

/// The most groups of `sets` over `rows` rows. The set of no key has its row without any, too.
#[must_use]
pub fn most_groups(sets: &[Vec<usize>], rows: i128) -> i128 {
    let each = i128::try_from(sets.len()).unwrap_or(i128::MAX);
    if each == 0 {
        rows
    } else {
        rows.max(1).saturating_mul(each)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_row_has_a_group_only_in_the_set_of_no_key() {
        assert_eq!(most_groups(&[], 7), 7);
        assert_eq!(most_groups(&[vec![0], vec![]], 7), 14);
        assert_eq!(most_groups(&[vec![0], vec![]], 0), 2);
        assert_eq!(
            (most(1), most(2), most(62), most(63), most(64)),
            (Some(1), Some(3), Some((1 << 62) - 1), None, None)
        );
    }
}
