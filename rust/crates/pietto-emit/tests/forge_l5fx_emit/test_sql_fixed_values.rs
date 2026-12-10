use std::sync::Arc;

use pietto_emit::py::{
    SQLColumnOrSQLLiteralColumn as Column, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query,
};
use pietto_plan::_project::project_sql_emission_parameters::{Fixed, OriginPort};
use pietto_plan::py::{SQLLiteralOrSQLParameter, SQLNullOrSQLAnchorOrSQLUnary as LiteralValue};

use crate::forge::{artifact_with, build_case, cases, emission_issues};
use crate::{forge_l5fx_emit::FIXTURE, graft};

/// tests/test_sql_fixed_values.py::test_runtime_origin_and_equal_slot_identity
#[test]
fn test_runtime_origin_and_equal_slot_identity() {
    let function = "test_runtime_origin_and_equal_slot_identity";
    let groups = cases(FIXTURE, "test_sql_fixed_values", function);
    // The module's `products` fixture builds, per target (postgres, mysql), R_fixed_direct's
    // six variants, then S_fixed_named's and FIELD_ONLY's: postgres query_bind is call 3.
    let case = build_case(&groups[0].1[3]);
    let artifact = case.artifact();
    let Query::SQLSelect(select) = case.query() else {
        panic!("not a SELECT")
    };
    let columns = &select.columns;
    let Column::SQLLiteralColumn(first) = &columns[2] else {
        panic!("not a literal column")
    };
    assert!(first.value.is_some());
    let export = match &columns[3] {
        Column::SQLColumn(c) => c.export.clone(),
        Column::SQLLiteralColumn(c) => c.export.clone(),
    };
    let with_column = |changed: Column| {
        let mut all = columns.clone();
        all[2] = changed;
        artifact_with(
            artifact,
            None,
            Some(Query::SQLSelect(Arc::new(graft!(select, columns = all)))),
        )
    };
    let origin = Arc::new(graft!(
        first.origin,
        export = OriginPort::ProjectSQLPort(export)
    ));
    let changed = Column::SQLLiteralColumn(Arc::new(graft!(first, origin = origin)));
    assert!(!emission_issues(&with_column(changed)).is_empty());
    let Some(LiteralValue::SQLAnchor(anchor)) = &first.value else {
        panic!("not an anchored literal")
    };
    let SQLLiteralOrSQLParameter::SQLParameter(value) = &anchor.operand else {
        panic!("not a parameter")
    };
    let Fixed::Project(fixed) = &value.fixed else {
        panic!("a compiled fixed value")
    };
    // `copy(value.fixed)`: an equal value of another identity.
    let foreign = Fixed::Project(Arc::new(graft!(fixed)));
    let operand = SQLLiteralOrSQLParameter::SQLParameter(Arc::new(graft!(value, fixed = foreign)));
    let bad = LiteralValue::SQLAnchor(Arc::new(graft!(anchor, operand = operand)));
    let origin = Arc::new(graft!(first.origin, value = bad.clone()));
    let changed =
        Column::SQLLiteralColumn(Arc::new(graft!(first, value = Some(bad), origin = origin)));
    assert!(!emission_issues(&with_column(changed)).is_empty());
}

/// tests/test_sql_fixed_values.py::test_verifiers_and_serializer_do_not_build_values_or_sql
///
/// Python makes the four builders of `project_sql_emission_parameters` raise when called; the
/// port counts their calls (pietto-plan's `forge-counters`, ruling Q2 (b)) around the verifier
/// and the serializer.
#[test]
fn test_verifiers_and_serializer_do_not_build_values_or_sql() {
    use pietto_emit::_project::project_sql_emission::serialize_project_sql_emission;
    use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
    use pietto_plan::forge_counters::calls;

    let builders = [
        "project_sql_emission_parameters.build_value",
        "project_sql_emission_parameters.allocate_uses",
        "project_sql_emission_parameters.literal_token",
        "project_sql_emission_parameters.anchor_suffix",
    ];
    let counts = || builders.map(|name| calls().get(name).copied().unwrap_or(0));
    let groups = cases(
        FIXTURE,
        "test_sql_fixed_values",
        "test_runtime_origin_and_equal_slot_identity",
    );
    // `products`: per target, R_fixed_direct's six variants, S_fixed_named's six, then
    // FIELD_ONLY's five; mysql S_fixed_named imported_bind is call 17 + 6 + 3.
    let record = &groups[0].1[26];
    assert!(record.contract.contains("\"mysql\""));
    let case = build_case(record);
    assert!(
        counts().iter().sum::<usize>() > 0,
        "the counters see the build"
    );
    let before = counts();
    let artifact = case.outcome.artifact.clone().expect("an artifact");
    let request = &case.artifact().request;
    assert!(verify_project_sql_emission(&artifact, request).verified());
    serialize_project_sql_emission(&case.outcome).expect("serialized");
    assert_eq!(counts(), before, "builder called by verifier");
}
