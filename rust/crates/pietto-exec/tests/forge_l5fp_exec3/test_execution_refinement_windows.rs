//! `tests/test_execution_refinement_windows.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit};
use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_rendering::{Arg, Expr, Order, Select, r#ref};
use pietto_exec::_project::project_refinement_verification::{verify_native, verify_refinement};
use pietto_exec::py::SelectOrSetQuery;
use pietto_results::_project::project_result_output::OutputUnit;

use super::common::{copy_native, refined_of, render_of, rewrite_cte, select_of};

/// tests/test_execution_refinement_windows.py::test_joint_and_repeated_sources_have_complete_independent_rules
#[test]
fn test_joint_and_repeated_sources_have_complete_independent_rules() {
    for target in ["postgres", "mysql"] {
        for (case, variant) in [("R2_mixed", "joint"), ("R2_repeated", "tied_limit")] {
            let key = format!("assurance/{case}/{variant}/{target}");
            if target == "mysql" && case == "R2_repeated" {
                // MySQL refuses the UNION ALL that reads twice its limited relation, which picks
                // among tied rows.
                assert_eq!(super::common::built(&key).status, "BLOCKED");
                continue;
            }
            let (artifact, query) = refined_of(&key, 2);
            let native = render_of(&query.statement, &artifact);
            verify_native(&native, &query, None, None, None).expect("verify_native");
            let windows: Vec<bool> = (query.output.units.iter())
                .filter_map(|u| match u {
                    OutputUnit::Unit(Unit::Row(body)) => Some(body.columns.iter()),
                    _ => None,
                })
                .flatten()
                .filter_map(|c| match c {
                    RowColumn::Window(c) => Some(c.selected),
                    _ => None,
                })
                .collect();
            if case == "R2_mixed" {
                assert_eq!(windows.len(), 9, "{target}");
                assert_eq!(windows.iter().filter(|s| !**s).count(), 1, "{target}");
            } else {
                let last = query.units.last().expect("unit");
                assert_eq!(windows.len(), 2, "{target}");
                assert_eq!(last.dependencies[0], last.dependencies[1]);
                assert_eq!(last.rule, "set_union_all");
            }
        }
    }
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|w| *w == needle)
        .count()
}

fn find(haystack: &[u8], needle: &[u8], start: usize) -> usize {
    start
        + (haystack[start..].windows(needle.len()))
            .position(|w| w == needle)
            .expect("found")
}

/// tests/test_execution_refinement_windows.py::test_a_mysql_refined_rank_keeps_its_signed_cast
///
/// R2 renders and checks a MySQL rank or bucket with its original's SIGNED cast.
#[test]
fn test_a_mysql_refined_rank_keeps_its_signed_cast() {
    for shape in ["literal_set", "operation"] {
        for (call, spelling) in [
            ("row_number()", &b"ROW_NUMBER()"[..]),
            ("rank()", b"RANK()"),
            ("dense_rank()", b"DENSE_RANK()"),
            ("ntile(2)", b"NTILE(2)"),
        ] {
            let (artifact, query) = refined_of(&format!("rank/{call}/{shape}"), 1);
            let native = render_of(&query.statement, &artifact);
            verify_native(&native, &query, None, None, None).expect("verify_native");
            let sql = &native.sql;
            let over = [spelling, b" OVER ("].concat();
            let cast = [&b"CAST("[..], spelling].concat();
            assert_eq!(
                (count(sql, &over), count(sql, &cast)),
                (1, 1),
                "{call} {shape}"
            );
            let start = find(sql, &cast, 0);
            let end = find(sql, b" AS SIGNED)", start);
            let bare = [&sql[..start], &sql[start + 5..end], &sql[end + 11..]].concat();
            let mut damaged = copy_native(&native);
            damaged.sql = bare;
            assert_py_err!(
                verify_native(&damaged, &query, None, None, None),
                ["ValueError"],
                "REFINEMENT_NATIVE_SQL"
            );
        }
    }
}

/// tests/test_execution_refinement_windows.py::test_coordinated_window_syntax_damage_is_not_its_own_witness
#[test]
fn test_coordinated_window_syntax_damage_is_not_its_own_witness() {
    for damage in ["rank_peer", "frame_members", "row_choice"] {
        let (artifact, query) = refined_of("assurance/R2_mixed/joint/postgres", 1);
        let mut found = false;
        'ctes: for (index, cte) in query.statement.ctes.iter().enumerate() {
            let Some(select) = select_of(cte) else {
                continue;
            };
            for (position, (name, value)) in select.columns.iter().enumerate() {
                let replacement = match (damage, value.kind.as_str(), &value.args[..]) {
                    (
                        "frame_members",
                        "scalar_query",
                        [Arg::Query(SelectOrSetQuery::Select(inner))],
                    ) => {
                        let inner = Select {
                            r#where: Some(Expr::new("and", Vec::new())),
                            ..(**inner).clone()
                        };
                        Some(Expr::new(
                            "scalar_query",
                            vec![Arg::Query(SelectOrSetQuery::Select(Arc::new(inner)))],
                        ))
                    }
                    (
                        "rank_peer" | "row_choice",
                        "window",
                        [
                            Arg::Window(original),
                            Arg::Str(alias),
                            partitions,
                            Arg::Orders(orders),
                            full,
                        ],
                    ) => {
                        let orders = match damage {
                            "rank_peer" if original.function == "rank" => {
                                let mut orders = orders.clone();
                                let key = format!("{}k0", query.prefix);
                                orders.push(Arc::new(Order::new(r#ref(alias, &key))));
                                Some(orders)
                            }
                            "row_choice" if original.function == "row_number" => {
                                Some(orders[..1].to_vec())
                            }
                            _ => None,
                        };
                        orders.map(|orders| {
                            Expr::new(
                                "window",
                                vec![
                                    Arg::Window(original.clone()),
                                    Arg::Str(alias.clone()),
                                    partitions.clone(),
                                    Arg::Orders(orders),
                                    full.clone(),
                                ],
                            )
                        })
                    }
                    _ => None,
                };
                if let Some(replacement) = replacement {
                    let mut columns = select.columns.clone();
                    columns[position] = (name.clone(), replacement);
                    let changed = super::common::with_select(cte, |s| s.columns = columns);
                    let damaged = rewrite_cte(&query, index, changed);
                    render_of(&damaged.statement, &artifact);
                    assert_py_err!(
                        verify_refinement(&damaged),
                        ["ValueError"],
                        "NATIVE_RULE_CORRESPONDENCE"
                    );
                    found = true;
                    break 'ctes;
                }
            }
        }
        assert!(found, "{damage}");
    }
}

/// tests/test_execution_refinement_windows.py::test_reopened_graph_addresses_are_structural_but_live_roots_stay_distinct
#[test]
fn test_reopened_graph_addresses_are_structural_but_live_roots_stay_distinct() {
    let (first, a) = refined_of("assurance/R2_mixed/joint/postgres", 1);
    let (second, b) = refined_of("assurance/R2_mixed/joint/postgres", 1);
    assert!(!first.same(&second));
    let coordinates = |q: &pietto_exec::_project::project_refinement::RefinedQuery| {
        (q.units.iter())
            .map(|u| {
                u.coordinates
                    .iter()
                    .map(|c| (**c).clone())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(coordinates(&a), coordinates(&b));
    assert_eq!(
        render_of(&a.statement, &first).sql,
        render_of(&b.statement, &second).sql
    );
    assert_py_err!(
        prepare_refinement(
            &second,
            &a.sources,
            &Arc::new(TieRefinement::default()),
            None,
            None
        ),
        ["ValueError"]
    );
}
