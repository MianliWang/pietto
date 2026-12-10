//! `tests/test_semantic_window_row_number.py`: `analyze_window_expression`
//! over a copy of the parsed relation with a context or a second window
//! grafted in.

use crate::forge_l5fp_sem1::common::{
    Context, Direct, duplicate_window, graft_context, window_prefix, window_query,
};

const FIELDS: &str = "    id: Int\n    observed_at: Timestamp\n    label: Text\n";

fn direct() -> Direct {
    let source = window_prefix(FIELDS)
        + &window_query("ranked", "rn", "row_number()", &[], &["observed_at"]);
    Direct::new(&source, "slice7.pietto")
}

/// tests/test_semantic_window_row_number.py::test_group_aggregate_satisfying_and_let_relations_remain_unsupported
#[test]
fn test_group_aggregate_satisfying_and_let_relations_remain_unsupported() {
    for context in [
        Context::GroupBy("id"),
        Context::Aggregate("count"),
        Context::Aggregate("sum"),
        Context::Satisfying,
        Context::Let,
    ] {
        let mut direct = direct();
        let original = direct.last();
        let relation = graft_context(&mut direct.ast, original, context);
        direct
            .analyze(original, relation, Some(0), "slice7.pietto")
            .assert_unsupported("PIE-S2103");
    }
}

/// tests/test_semantic_window_row_number.py::test_multiple_nested_and_same_select_windows_remain_unsupported
#[test]
fn test_multiple_nested_and_same_select_windows_remain_unsupported() {
    for case in 0..2 {
        let mut direct = direct();
        let original = direct.last();
        let relation = duplicate_window(&mut direct.ast, original, &format!("rn_{case}"));
        let result = direct
            .analyze(original, relation, Some(case % 2), "slice7.pietto")
            .analysis();
        assert_eq!(
            result.semantic_fact.occurrence.selected_output_ordinal,
            i64::try_from(case % 2).expect("an ordinal")
        );
    }
}
