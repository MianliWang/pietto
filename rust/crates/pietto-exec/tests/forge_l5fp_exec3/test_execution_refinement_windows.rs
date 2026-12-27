//! `tests/test_execution_refinement_windows.py` (base `c32efdd`).

use std::collections::HashMap;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit};
use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_order::KeyOrder;
use pietto_exec::_project::project_refinement_rendering::{Arg, Expr, Order, Select, r#ref};
use pietto_exec::_project::project_refinement_verification::{verify_native, verify_refinement};
use pietto_exec::py::SelectOrSetQuery;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_result_output::OutputUnit;

use super::common::{
    Dumped, Truth, copy_native, refined_from, refined_of, render_of, rewrite_cte, select_of,
    sql_truth, with_select,
};

/// `result` in `target` over the keyed rows `id: Int`, `key: Int | None`.
fn keyed(target: &str, body: &str) -> Dumped {
    let (storage, environment, release, namespace) = if target == "mysql" {
        (
            "my_bigint",
            ["utf8mb4", "lower_case_table_names=0"],
            "8.4.12",
            "app",
        )
    } else {
        ("pg_int8", ["UTF8", "quoted_exact"], "18.6", "public")
    };
    let field = |ordinal: usize, name: &str, nullable: bool| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"int_range","max":"100","min":"-100"}},"nullable":{nullable},"storage":{{"kind":"{storage}"}}}}}}"#
        )
    };
    let [encoding, identifiers] = environment;
    Dumped {
        files: vec![(
            "main.pietto".to_owned(),
            format!(
                "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource rows: Row = {target}.table(\"rows\")\nquery result:\n    from rows\n{body}"
            ),
        )],
        contract: format!(
            r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"{encoding}"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"{identifiers}"}}],"format":"pietto.emission-contract.v1","sources":[{{"fields":[{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"rows","namespace":"{namespace}"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"rows"}}}}],"target":{{"family":"{target}","release":"{release}"}}}}"#,
            field(0, "id", false),
            field(1, "key", true),
        ),
        policy: ProjectSQLLiteralPolicy::PreserveLiterals,
        status: "VERIFIED".to_owned(),
    }
}

/// tests/test_execution_refinement_windows.py::test_joint_and_repeated_sources_have_complete_independent_rules
#[test]
fn test_joint_and_repeated_sources_have_complete_independent_rules() {
    for target in ["postgres", "mysql"] {
        for (case, variant) in [("R2_mixed", "joint"), ("R2_repeated", "tied_limit")] {
            let key = format!("assurance/{case}/{variant}/{target}");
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
                                orders.push(Arc::new(Order {
                                    value: r#ref(alias, &key),
                                    order: KeyOrder::ADDED,
                                }));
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

/// The rows of an offset RANGE frame in PostgreSQL's words: a row whose key is None is in the
/// frame of another one only where a bound is unbounded on the side on which None sorts, its own
/// frame holds its peers and what lies past an unbounded bound, and a key that is there is held
/// to the offsets.
#[test]
fn test_an_offset_range_frame_holds_the_rows_whose_key_is_none() {
    let bound = |offset: Option<i64>, side: &str| match offset {
        None => format!("unbounded {side}"),
        Some(0) => "current row".to_owned(),
        Some(n) if (n < 0) == (side == "preceding") => format!("{} {side}", n.abs()),
        Some(n) => format!(
            "{} {}",
            n.abs(),
            if n < 0 { "preceding" } else { "following" }
        ),
    };
    let keys = [None, Some(1), Some(2), Some(4), Some(5)];
    // The offsets from the row's key, in the direction of the order.
    for (start, end) in [
        (Some(-1), Some(1)),
        (Some(-2), Some(0)),
        (Some(0), Some(2)),
        (Some(-2), Some(-1)),
        (Some(1), Some(3)),
        (None, Some(1)),
        (None, Some(-1)),
        (Some(-1), None),
        (Some(1), None),
    ] {
        for (descending, nulls_first) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let order = format!(
                "key{}{}",
                if descending { " desc" } else { "" },
                if nulls_first { " nulls first" } else { "" }
            );
            let frame = format!(
                "range between {} and {}",
                bound(start, "preceding"),
                bound(end, "following")
            );
            let body = format!(
                "    select:\n        id\n        w = first_value(key) window(order by {order} {frame})\n"
            );
            let name = format!("none in {order} {frame}");
            // A 64-bit key has no room for the offsets past its ends.
            let mut item = keyed("postgres", &body);
            item.contract = item.contract.replace("pg_int8", "pg_int4");
            let (artifact, query) = refined_from(&name, item, 1);
            let native = render_of(&query.statement, &artifact);
            verify_native(&native, &query, None, None, None).expect("verify_native");
            let members: Vec<_> = (query.statement.ctes.iter())
                .filter_map(|cte| select_of(cte))
                .flat_map(|select| select.columns.iter())
                .filter_map(|(_, value)| match &value.args[..] {
                    [Arg::Query(SelectOrSetQuery::Select(inner))]
                        if value.kind == "scalar_query" =>
                    {
                        inner.r#where.clone()
                    }
                    _ => None,
                })
                .collect();
            let [members] = &members[..] else {
                panic!("{name}: one frame")
            };
            let mut names = Vec::new();
            references(members, &mut names);
            for anchor in keys {
                for candidate in keys {
                    let row: HashMap<_, _> = (names.iter())
                        .map(|(alias, column)| {
                            let own = !alias.ends_with("member");
                            let value = if own { anchor } else { candidate };
                            ((alias.as_str(), column.as_str()), value)
                        })
                        .collect();
                    let expected = match (anchor, candidate) {
                        (None, None) => true,
                        (Some(a), Some(c)) => {
                            let distance = if descending { a - c } else { c - a };
                            start.is_none_or(|n| distance >= n) && end.is_none_or(|n| distance <= n)
                        }
                        (Some(_), None) => (if nulls_first { start } else { end }).is_none(),
                        (None, Some(_)) => (if nulls_first { end } else { start }).is_none(),
                    };
                    assert_eq!(
                        sql_truth(members, &row) == Truth::Bool(true),
                        expected,
                        "{name}: {candidate:?} in the frame of {anchor:?}"
                    );
                }
            }
        }
    }
}

/// Every `ref` in `expression`: its alias and its column.
fn references(expression: &Expr, found: &mut Vec<(String, String)>) {
    if let ("ref", [Arg::Str(alias), Arg::Str(name)]) =
        (expression.kind.as_str(), &expression.args[..])
    {
        found.push((alias.clone(), name.clone()));
    }
    for arg in &expression.args {
        if let Arg::Expr(inner) = arg {
            references(inner, found);
        }
    }
}

/// The refined statement puts None where the order says. One that puts it elsewhere is refused,
/// in its orders and in its bytes, and a key that is never None takes no words for it.
#[test]
fn test_a_refined_order_that_places_none_elsewhere_is_refused() {
    for (target, order, written, other) in [
        ("postgres", "key desc, id desc", " DESC NULLS LAST", " DESC"),
        (
            "postgres",
            "key nulls first, id",
            " ASC NULLS FIRST",
            " ASC",
        ),
        ("mysql", "key, id", " IS NULL, ", " IS NULL DESC, "),
        (
            "mysql",
            "key desc nulls first, id",
            " IS NULL DESC, ",
            " IS NULL, ",
        ),
    ] {
        let name = format!("place {target} {order}");
        let body = format!("    select id, key\n    order by {order}\n    limit 3\n");
        let (artifact, query) = refined_from(&name, keyed(target, &body), 1);
        let native = render_of(&query.statement, &artifact);
        verify_native(&native, &query, None, None, None).expect("verify_native");
        let sql = std::str::from_utf8(&native.sql).expect("UTF-8").to_owned();
        assert!(sql.contains(written), "{name}: {sql}");
        for bytes in [
            sql.replacen(written, other, 1),
            sql.replacen(" ASC", " ASC NULLS LAST", 1),
        ] {
            assert_ne!(bytes, sql, "{name}");
            let mut damaged = copy_native(&native);
            damaged.sql = bytes.into_bytes();
            assert_py_err!(
                verify_native(&damaged, &query, None, None, None),
                ["ValueError"],
                "REFINEMENT_NATIVE_SQL"
            );
        }
        let (index, cte) = (query.statement.ctes.iter().enumerate())
            .find(|(_, cte)| {
                select_of(cte).is_some_and(|s| s.orders.iter().any(|o| o.order.nullable))
            })
            .expect("an order by a nullable key");
        let changed = with_select(cte, |select| {
            let at = (select.orders.iter().position(|o| o.order.nullable)).expect("found");
            let flipped = KeyOrder {
                nulls_first: !select.orders[at].order.nulls_first,
                ..select.orders[at].order
            };
            select.orders[at] = Arc::new(Order {
                value: select.orders[at].value.clone(),
                order: flipped,
            });
        });
        assert_py_err!(
            verify_refinement(&rewrite_cte(&query, index, changed)),
            ["ValueError"],
            "NATIVE_RULE_CORRESPONDENCE"
        );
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
