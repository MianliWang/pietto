//! `tests/test_execution_refinement_conformance.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_rendering::spaced;
use pietto_emit::_project::project_sql_emission_verification::value_spaces;
use pietto_exec::_project::project_refinement::{
    TieRefinement, UnitRefinement, prepare_refinement,
};
use pietto_exec::_project::project_refinement_rendering::{
    Arg, Expr, NativeStatement, ParameterUse, Relation, Select, Source, render,
};
use pietto_exec::_project::project_refinement_verification::{
    page_syntax, verify_native, verify_refinement,
};
use pietto_exec::py::{ArtifactFields, SelectOrSetQuery};
use pietto_results::_project::project_result_output::{Column, source_read_columns};
use pyvalue::hashlib::sha256_hexdigest;

use super::common::{
    copy_native, copy_query, copy_unit, dumped, keys, refined, refined_from, refined_of, render_of,
    rewrite_cte, select_of, with_select,
};
use crate::forge::{artifact, capabilities, fixture};

fn same_column(a: &Column, b: &Column) -> bool {
    match (a, b) {
        (Column::Output(a), Column::Output(b)) => Arc::ptr_eq(a, b),
        (Column::Nested(a), Column::Nested(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// tests/test_execution_refinement_conformance.py::test_complete_admitted_family_correspondence
#[test]
fn test_complete_admitted_family_correspondence() {
    let cases = keys("rows/");
    assert_eq!(cases.len(), 92);
    for key in cases {
        if key == "rows/V_join_full/null_keys/mysql" {
            use pietto_emit::_project::project_sql_emission_paired::closed;
            use pietto_exec::_project::project_public_execution::{emit_live, live_template};
            use pietto_exec::_project::project_public_r2_proposal::_refuse_unqualified;
            use pyvalue::PyStr;

            // The recorded refusal still applies to recovery. Ordinary execution
            // uses two outer joins and preserves both sets of unmatched NULLs.
            let (root, legacy) = closed(|| super::common::built_at(&key));
            assert_eq!(legacy.status, "BLOCKED");
            let (outcome, main_emits, ..) = emit_live(
                &PyStr::from(root.to_str().expect("UTF-8")),
                &PyStr::from("main.pietto"),
                "query",
                &PyStr::from("result"),
                "mysql",
                &PyStr::from("contract.json"),
                &[],
                "preserve",
                "v2",
                None,
            )
            .expect("live emission");
            let template = live_template(&outcome, &crate::forge::supported())
                .expect("live template")
                .expect("verified");
            let sql =
                std::str::from_utf8(&template.artifact.fields().rendered().sql).expect("UTF-8");
            assert!(sql.contains(" LEFT JOIN ") && sql.contains(" RIGHT JOIN "));
            assert!(sql.contains(" UNION ALL ") && sql.contains(" IS NULL"));
            assert_eq!(main_emits, Some(false));
            assert_py_err!(
                _refuse_unqualified(&template.artifact, main_emits),
                ["ValueError"],
                "^PUBLIC_R2_UNQUALIFIED_FORM$"
            );
            continue;
        }
        let outcome = super::common::built(&key);
        if outcome.status == "BLOCKED" {
            assert_eq!(key, "rows/A_window_groups/exclude/mysql");
            continue;
        }
        let artifact = artifact(&outcome);
        let original_sql = outcome
            .artifact
            .as_ref()
            .expect("artifact")
            .rendered()
            .sql
            .clone();
        let query = prepare_refinement(
            &artifact,
            &capabilities(&artifact, 1),
            &Arc::new(TieRefinement::default()),
            None,
            None,
        )
        .unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let last = verify_refinement(&query).expect("verify_refinement");
        assert!(
            Arc::ptr_eq(&last, query.units.last().expect("unit")),
            "{key}"
        );
        let native = render_of(&query.statement, &artifact);
        let unused = verify_native(&native, &query, None, None, None).expect("verify_native");
        assert!(unused.is_empty(), "{key}");
        let rendered = &outcome.artifact.as_ref().expect("artifact").rendered().sql;
        assert_eq!(*rendered, original_sql, "{key}");
        assert_eq!(query.erasure.len(), query.output.columns.len(), "{key}");
        for ((_, c), o) in query.erasure.iter().zip(&query.output.columns) {
            assert!(same_column(c, o), "{key}");
        }
        assert_eq!(query.units.len(), query.output.units.len(), "{key}");
        for (u, o) in query.units.iter().zip(&query.output.units) {
            assert!(u.original.same(o), "{key}");
        }
        let sources = artifact.fields().sources();
        assert_eq!(query.sources.len(), sources.len(), "{key}");
        for (r, s) in query.sources.iter().zip(sources.iter()) {
            assert!(Arc::ptr_eq(&r.source, s), "{key}");
        }
    }
}

/// tests/test_execution_refinement_conformance.py::test_coordinated_native_key_and_witness_damage
///
/// Python's forbid half (`lower` and `render` replaced by functions that fail): the verifier
/// calls no constructor. `project_refinement_verification.rs` imports neither `lower` nor `render`
/// (static witness); the positive verdict on the undamaged query is kept.
#[test]
fn test_coordinated_native_key_and_witness_damage() {
    let (_, query) = refined_of("rows/G_emission_table_bag/bag/postgres", 1);
    let first = &query.statement.ctes[0];
    assert!(select_of(first).is_some());
    let damaged = rewrite_cte(
        &query,
        0,
        with_select(first, |select| {
            let (name, _) = select.columns.last().expect("column").clone();
            *select.columns.last_mut().expect("column") = (
                name,
                Expr::new(
                    "cast_integer",
                    vec![Arg::Expr(Expr::new("integer", vec![Arg::Int(9)]))],
                ),
            );
        }),
    );
    // A matching rendered statement and matching witness list do not certify it.
    render_of(&damaged.statement, &damaged.original);
    assert_py_err!(
        verify_refinement(&damaged),
        ["ValueError"],
        "REFINEMENT_NATIVE_RULE_CORRESPONDENCE"
    );
    let changes: [&dyn Fn(&mut pietto_exec::_project::project_refinement::RefinedQuery); 5] = [
        &|q| {
            q.erasure.pop();
        },
        &|q| q.erasure.reverse(),
        &|q| q.sources.clear(),
        &|q| {
            let first = q.units[0].clone();
            q.units.reverse();
            q.units.push(first);
        },
        &|q| {
            q.policy = Arc::new(TieRefinement {
                choice: "caller-chosen-late-policy".to_owned(),
            });
        },
    ];
    for change in changes {
        let mut changed = copy_query(&query);
        change(&mut changed);
        assert_py_err!(verify_refinement(&changed), ["ValueError"]);
    }
    let last = verify_refinement(&query).expect("undamaged");
    assert!(Arc::ptr_eq(&last, query.units.last().expect("unit")));
}

fn copy_use(u: &ParameterUse) -> ParameterUse {
    ParameterUse {
        domain: u.domain.clone(),
        owner: u.owner.clone(),
        index: u.index,
        value: u.value.clone(),
        original: u.original.clone(),
    }
}

/// tests/test_execution_refinement_conformance.py::test_actual_native_bytes_and_parameter_occurrences_are_checked
///
/// The fifth damage (`replace(native.uses[0], index=True)`) is type-enforced:
/// `ParameterUse::index` is an `i64`.
#[test]
fn test_actual_native_bytes_and_parameter_occurrences_are_checked() {
    let (_, query) = refined_of("rows/T_row_direct/query_bind/mysql", 1);
    let native = render_of(&query.statement, &query.original);
    verify_native(&native, &query, None, None, None).expect("verify_native");
    assert!(!native.uses.is_empty() && native.uses.len() == native.arguments.len());
    let indexes: Vec<i64> = native.uses.iter().map(|u| u.index).collect();
    assert_eq!(indexes, (1..=native.uses.len() as i64).collect::<Vec<_>>());
    assert!(native.uses.iter().all(|u| u.original.is_some()));
    let mut damages = Vec::new();
    let mut d = copy_native(&native);
    d.sql.extend_from_slice(b"; SELECT 1");
    damages.push(d);
    let mut d = copy_native(&native);
    d.uses.pop();
    damages.push(d);
    let mut d = copy_native(&native);
    d.arguments.pop();
    damages.push(d);
    let mut d = copy_native(&native);
    d.uses[0] = Arc::new(ParameterUse {
        original: None,
        ..copy_use(&native.uses[0])
    });
    damages.push(d);
    for damaged in damages {
        assert_py_err!(
            verify_native(&damaged, &query, None, None, None),
            ["ValueError"]
        );
    }
}

/// MySQL parses a CTE again for each read but the first and, in a condition that it pushes into a
/// derived table such as `q`'s DISTINCT, binds a `?` of that copy by its offset in the body. `p`
/// and `r` are each read twice with their values at one offset, so the refined statement and its
/// page put one space before `r`'s value; `verify_native` reads it from the bytes and refuses the
/// statement without it or with one more.
#[test]
fn test_mysql_refinement_moves_a_copied_value_off_an_earlier_ones_offset() {
    let key = "rows/T_row_direct/query_bind/mysql";
    let mut item = dumped(key);
    for (name, text) in &mut item.files {
        if name == "main.pietto" {
            let (header, _) = text.split_once("query result:").expect("a query");
            *text = header.to_owned()
                + "query result:
    let p:
        from rows
        select:
            id
            hit = id > 1
    let r:
        from rows
        select:
            id
            hit = id > 2
    let q:
        from p
        let o = p
        inner join o on o.id == p.id
        let s = r
        inner join s on s.id == p.id
        let t = r
        inner join t on t.id == p.id
        select distinct:
            id = p.id
            hit = o.hit and t.hit
    from q
    where hit
    select:
        id
";
        }
    }
    let artifact = artifact(&super::common::built_from(key, item).1);
    let tie = Arc::new(TieRefinement::default());
    let query = prepare_refinement(&artifact, &capabilities(&artifact, 1), &tie, None, None)
        .expect("prepare_refinement");
    let (page, controls) = page_syntax(&query, None, 7).expect("page_syntax");
    let page = render(&Arc::new(page), &query.original, &controls, None, None).expect("render");
    let whole = render_of(&query.statement, &query.original);
    for (native, size) in [(whole, None), (page, Some(7))] {
        let sql = std::str::from_utf8(&native.sql).expect("UTF-8");
        let spaces = value_spaces(sql);
        let Some([space]) = spaces.as_deref() else {
            panic!("one space: {sql}")
        };
        let plain = [&native.sql[..space.start], &native.sql[space.end..]].concat();
        assert_eq!(space.len(), 1);
        assert_eq!(spaced(plain.clone()), native.sql);
        verify_native(&native, &query, None, size, None).expect("verify_native");
        let more = [&native.sql[..space.end], b" ", &native.sql[space.end..]].concat();
        for sql in [plain, more] {
            let damaged = NativeStatement {
                sql,
                ..copy_native(&native)
            };
            assert_py_err!(
                verify_native(&damaged, &query, None, size, None),
                ["ValueError"],
                "^REFINEMENT_NATIVE_SQL$"
            );
        }
    }
}

/// R2 reads an IN list and a range as the emitter writes them, and nothing else in their place.
#[test]
fn a_list_and_a_range_are_read_as_they_are_written() {
    for family in ["mysql", "postgres"] {
        let key = format!("rows/T_row_direct/query_bind/{family}");
        for (condition, written, other) in [
            ("id in (1, 2)", " IN (", " NOT IN ("),
            ("id not in (1, 2)", " NOT IN (", " IN ("),
            ("1 <= id <= 2", " BETWEEN ", " NOT BETWEEN "),
        ] {
            let mut item = dumped(&key);
            for (name, text) in &mut item.files {
                if name == "main.pietto" {
                    let (header, _) = text.split_once("query result:").expect("a query");
                    *text = format!(
                        "{header}query result:\n    from rows\n    where {condition}\n    select:\n        id\n"
                    );
                }
            }
            let artifact = artifact(&super::common::built_from(&key, item).1);
            let tie = Arc::new(TieRefinement::default());
            let query =
                prepare_refinement(&artifact, &capabilities(&artifact, 1), &tie, None, None)
                    .expect("prepare_refinement");
            let whole = render_of(&query.statement, &query.original);
            let read = verify_native(&whole, &query, None, None, None);
            assert!(read.is_ok(), "{family} {condition}: {read:?}");
            let mut forged = render_of(&query.statement, &query.original);
            let sql = String::from_utf8(forged.sql).expect("UTF-8");
            assert_eq!(sql.matches(written).count(), 1, "{sql}");
            forged.sql = sql.replace(written, other).into_bytes();
            assert_py_err!(
                verify_native(&forged, &query, None, None, None),
                ["ValueError"],
                "^REFINEMENT_NATIVE_SQL$"
            );
        }
    }
}

/// R2 reads the sign of an `Int` as the renderer writes it: MySQL subtracts all but a literal
/// from zero.
#[test]
fn test_mysql_refinement_reads_a_negation_from_zero() {
    let key = "rows/O_result_limit/zero/mysql";
    for (query, sign) in [
        (
            "from rows\n    where id > -3\n    select id",
            "(-CAST(3 AS SIGNED))",
        ),
        (
            "from rows\n    where id > -(-3)\n    select id",
            "(CAST(0 AS SIGNED) - (-CAST(3 AS SIGNED)))",
        ),
        (
            "from rows\n    where id > -(id - 3)\n    select id",
            " - CAST(3 AS SIGNED)))",
        ),
        (
            "from rows\n    select id, v = -(id - 3)",
            " - CAST(3 AS SIGNED)))",
        ),
        (
            "let c:\n        from rows\n        select id, z = 1 - 3\n    from c\n    select id, v = -z",
            "(CAST(0 AS SIGNED) - `",
        ),
    ] {
        let mut item = dumped(key);
        for (name, text) in &mut item.files {
            if name == "main.pietto" {
                let (header, _) = text.split_once("query result:").expect("a query");
                *text = format!("{header}query result:\n    {query}\n");
            }
        }
        let artifact = artifact(&super::common::built_from(key, item).1);
        let tie = Arc::new(TieRefinement::default());
        let refined = prepare_refinement(&artifact, &capabilities(&artifact, 1), &tie, None, None)
            .expect("prepare_refinement");
        let native = render_of(&refined.statement, &refined.original);
        let sql = std::str::from_utf8(&native.sql).expect("UTF-8");
        assert!(sql.contains(sign), "{query}: {sql}");
        verify_native(&native, &refined, None, None, None)
            .unwrap_or_else(|error| panic!("{query}: {error:?}"));
    }
}

/// tests/test_execution_refinement_conformance.py::test_internal_columns_charge_the_existing_resource_limit
#[test]
fn test_internal_columns_charge_the_existing_resource_limit() {
    let outcome = super::common::built("internal_columns");
    let artifact = artifact(&outcome);
    let original = outcome
        .artifact
        .as_ref()
        .expect("artifact")
        .rendered()
        .sql
        .clone();
    assert_py_err!(
        prepare_refinement(
            &artifact,
            &capabilities(&artifact, 1),
            &Arc::new(TieRefinement::default()),
            None,
            None,
        ),
        ["ValueError"],
        "REFINEMENT_RESOURCE_LIMIT"
    );
    assert_eq!(
        outcome.artifact.as_ref().expect("artifact").rendered().sql,
        original
    );
}

/// tests/test_execution_refinement_conformance.py::test_the_largest_page_charges_the_parameter_limit
///
/// D70.07: a continuation page binds one value per coordinate wherever its predicate reads it and
/// its row count, beside the statement's own; R2 preparation refuses a statement whose largest
/// page exceeds `parameters`, before any page is requested.
#[test]
fn test_the_largest_page_charges_the_parameter_limit() {
    for target in ["postgres", "mysql"] {
        let (_, query) = refined_of(&format!("largest/{target}/None"), 1);
        let unit = query.units.last().expect("unit");
        let frontier =
            vec![super::common::int(0); unit.order_coordinates.len() + unit.coordinates.len()];
        let uses = |frontier: Option<&[_]>| {
            let (statement, controls) = page_syntax(&query, frontier, 2).expect("page_syntax");
            (render(&Arc::new(statement), &query.original, &controls, None, None))
                .expect("render")
                .uses
                .len()
        };
        let largest = uses(Some(&frontier));
        assert_eq!((uses(None), largest), (3, 12), "{target}");
        refined_of(&format!("largest/{target}/12"), 1);
        let artifact = artifact(&super::common::built(&format!("largest/{target}/11")));
        assert_py_err!(
            prepare_refinement(
                &artifact,
                &capabilities(&artifact, 1),
                &Arc::new(TieRefinement::default()),
                None,
                None,
            ),
            ["ValueError"],
            "^REFINEMENT_RESOURCE_LIMIT$"
        );
    }
}

/// tests/test_execution_refinement_conformance.py::test_mysql_nullable_join_input_retains_bijective_materialization
#[test]
fn test_mysql_nullable_join_input_retains_bijective_materialization() {
    let (_, query) = refined_of("rows/W_join_values/left_marker/mysql", 1);
    let positions: Vec<usize> = (query.statement.ctes.iter().enumerate())
        .filter(|(_, c)| c.name.contains("nullable"))
        .map(|(i, _)| i)
        .collect();
    assert!(!positions.is_empty());
    for position in positions {
        let cte = &query.statement.ctes[position];
        assert!(select_of(cte).expect("a Select").distinct);
        let damaged = rewrite_cte(&query, position, with_select(cte, |s| s.distinct = false));
        assert_py_err!(verify_refinement(&damaged), ["ValueError"]);
    }
}

/// MySQL drops the test of an outer JOIN beside an equality of two columns that it pushes into a
/// relation over that JOIN. A page coalesces one of the two where its own relations need that: it
/// stores the NULL-extended input of a JOIN, and computes some windows beside the rows. So it does
/// in the ON of an outer JOIN that stands in an antijoin.
#[test]
fn a_mysql_page_coalesces_a_column_of_an_equality_that_mysql_pushes() {
    let (base, contract, policy) = fixture("bag/mysql");
    let named = r#""environment":[{"key":"identifier_case","scope":"statement","value":"lower_case_table_names=0"},"#;
    let contract = contract.replace(r#""environment":["#, named);
    let head = base.split("table result:").next().expect("prefix");
    let relation = |select: &str, more: &str| {
        format!(
            "{head}table s:\n    from rows\n    let j = rows\n    \
             inner join j on rows.money == j.money\n    let r = rows\n    \
             left join r on rows.id == r.id\n    {select}:\n        a = rows.id\n        \
             x = j.id\n        y = r.id\n{more}"
        )
    };
    let read = "table result:\n    from s\n    where x == y\n    select:\n        a\n";
    let extended = "table result:\n    from rows\n    let z = s\n    left join z on z.a == rows.id\n    \
                    where z.x == z.y\n    select:\n        a = rows.id\n        b = z.a\n";
    let window = "        n = first_value(rows.id) window(partition by rows.id order by rows.id)\n";
    // An outer JOIN on two columns of the row before it, inside an antijoin or another one.
    let counted = format!(
        "{head}table c:\n    from rows\n    group by id\n    select:\n        i = id\n        \
         n = count()\ntable s:\n    from c\n    let r = rows\n    \
         left join r on r.id == c.i and r.id == c.n\n    select:\n        i = c.i\n        \
         n = c.n\n        y = r.id\n"
    );
    // A value of two tables, one column of which another ON compares too, that only the reader of
    // the stored relation compares.
    let summed = format!(
        "{}table s:\n    from c\n    let r = c\n    inner join r on r.i == c.i\n    let d = c\n    \
         left join d on d.i == c.i and d.i == r.n\n    select distinct:\n        a = c.i\n        \
         v = r.i + c.n\n        y = d.i\ntable result:\n    from s\n    where v == a\n    \
         select:\n        a\n",
        counted.split("table s:").next().expect("prefix")
    );
    let lost = "        o = rank() window(order by c.i)\n";
    let tested = "table result:\n    from rows\n    where not any(z.n == rows.id for z in s)\n    \
                  select:\n        a = rows.id\n";
    let joined = "table result:\n    from rows\n    let z = s\n    left join z on z.n == rows.id\n    \
                  select:\n        a = rows.id\n        b = z.y\n";
    for (source, emitted, page) in [
        (relation("select distinct", "") + read, 1, 1),
        (relation("select", "") + extended, 0, 1),
        (relation("select", window) + read + "        n\n", 0, 1),
        // Nothing reads `n`, so that the statement leaves its window out.
        (relation("select", window) + read, 0, 0),
        (relation("select", "") + read, 0, 0),
        (counted.clone() + tested, 1, 1),
        // The statement and the page store the relation that lost its window (`RowBody::apart`).
        (counted.clone() + lost + tested, 0, 0),
        (counted + joined, 1, 0),
        (summed, 1, 1),
    ] {
        let query = refined(&source, &contract, policy);
        let rendered = match query.original.fields() {
            ArtifactFields::Project(artifact) => &artifact.rendered.sql,
            ArtifactFields::Compiled(artifact) => &artifact.rendered.sql,
        };
        let count = |sql: &[u8]| String::from_utf8_lossy(sql).matches(" = COALESCE(").count();
        assert_eq!(count(rendered), emitted, "{source}");
        let native = render_of(&query.statement, &query.original);
        verify_native(&native, &query, None, None, None).expect("the page");
        assert_eq!(count(&native.sql), page, "{source}");
        if page == 1 {
            let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
            let (before, after) = sql.split_once("COALESCE(").expect("the form");
            let mut plain = copy_native(&native);
            plain.sql = (before.to_owned() + &after.replacen(')', "", 1)).into_bytes();
            assert_py_err!(
                verify_native(&plain, &query, None, None, None),
                ["ValueError"],
                "^REFINEMENT_NATIVE_SQL$"
            );
        }
    }
}

/// The refined statement of a MySQL DISTINCT set whose column may be NULL, against 0.2.3's by its
/// SHA-256 (RG-P49-2): a UNION is a UNION ALL, an INTERSECT or EXCEPT reads the column through
/// `CASE WHEN (TRUE)`, the set's one reader takes DISTINCT, a hint pins the switches (RG-P95-1) and
/// turns the hashed set operations off for an INTERSECT or EXCEPT, and NULL sorts last.
#[test]
fn test_mysql_distinct_sets_with_a_nullable_column_beside_0_2_3() {
    let nulls_last = "`__pietto_r2_result`.`__pietto_r2_k1` IS NULL, ";
    let (bare, through) = (
        "SELECT `s`.`k` AS `k` ",
        "SELECT CASE WHEN (TRUE) THEN `s`.`k` ELSE NULL END AS `k` ",
    );
    for (case, older, now, digest) in [
        (
            "union_distinct",
            " UNION DISTINCT ",
            " UNION ALL ",
            "2cab5abd6ca506f5dee6f69e40dff05cd1140f8f08b90fae861c7c48470231fb",
        ),
        (
            "intersect_distinct",
            bare,
            through,
            "762f5710e42978aebb3ac0acca94b4eecd1c9c1ee608a125a76096dbfaaaa40f",
        ),
        (
            "except_distinct",
            bare,
            through,
            "c85333f794425362fd482312783fb77e17db536d8e400b5e95c966b1d9f65266",
        ),
    ] {
        let (artifact, query) = refined_of(&format!("rows/S_set_forms/{case}/mysql"), 1);
        let sql = String::from_utf8(render_of(&query.statement, &artifact).sql).expect("UTF-8");
        let hint = match case {
            "union_distinct" => {
                "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ "
            }
            _ => {
                "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,hash_set_operations=off') */ "
            }
        };
        assert_eq!(sql.matches(hint).count(), 1, "{sql}");
        assert_eq!(sql.matches(nulls_last).count(), 1, "{sql}");
        let sql = sql.replace(hint, "").replace(nulls_last, "");
        assert!(sql.contains(now), "{sql}");
        assert_eq!(sql.matches("SELECT DISTINCT ").count(), 1, "{sql}");
        let undone = (sql.replace(now, older)).replace("SELECT DISTINCT ", "SELECT ");
        assert_eq!(sha256_hexdigest(undone.as_bytes()), digest, "{sql}");
    }
}

/// So is that of a MySQL UNION whose column is never NULL: once its table is on disk, a semijoin
/// takes different rows of a UNION DISTINCT for one.
#[test]
fn test_a_mysql_union_that_is_never_null_is_a_union_all_too() {
    let mut item = dumped("rows/S_set_forms/union_distinct/mysql");
    let text = &mut item.files[0].1;
    *text = text.replace("k = key", "k = rid");
    let (artifact, query) = refined_from("union of rid", item, 1);
    let sql = String::from_utf8(render_of(&query.statement, &artifact).sql).expect("UTF-8");
    assert!(!sql.contains(" IS NULL"), "{sql}");
    assert!(sql.contains(" UNION ALL "), "{sql}");
    assert_eq!(sql.matches("SELECT DISTINCT ").count(), 1, "{sql}");
}

/// tests/test_execution_refinement_conformance.py::test_mysql_internal_case_collision_preserves_exact_public_columns
#[test]
fn test_mysql_internal_case_collision_preserves_exact_public_columns() {
    let (_, query) = refined_of("rows/O_named_later/two_facades/mysql", 1);
    let labels: Vec<String> = (query.output.columns.iter())
        .map(|c| match c {
            Column::Output(c) => c.label.clone(),
            Column::Nested(_) => panic!("nested"),
        })
        .collect();
    assert_eq!(labels[1..3], ["Key", "key"]);
    let names: Vec<&str> = query
        .statement
        .query
        .columns
        .iter()
        .map(|(n, _)| n.as_str())
        .collect();
    assert_eq!(names[1..3], ["Key", "key"]);
    for cte in &query.statement.ctes {
        let folded: std::collections::HashSet<String> =
            cte.columns.iter().map(|n| n.to_lowercase()).collect();
        assert_eq!(folded.len(), cte.columns.len());
    }
    let old = query.units.last().expect("unit");
    assert_eq!(
        old.public_names[1..3],
        [format!("{}v1", query.prefix), format!("{}v2", query.prefix)]
    );
    let mut forged = copy_query(&query);
    *forged.units.last_mut().expect("unit") = Arc::new(UnitRefinement {
        public_names: labels,
        ..copy_unit(old)
    });
    assert_py_err!(verify_refinement(&forged), ["ValueError"]);
}

fn exists(select: &Select) -> Arc<Expr> {
    Expr::new(
        "exists",
        vec![Arg::Query(SelectOrSetQuery::Select(Arc::new(
            select.clone(),
        )))],
    )
}

/// tests/test_execution_refinement_conformance.py::test_a_tail_any_reads_its_refined_input_as_its_join_did
///
/// A `[not] any(...)` WHERE (what a last semi or anti JOIN migrates to) is the EXISTS of that
/// JOIN's refinement: over the read relation's refined input under the read's own alias, with the
/// unit depending on that input.
#[test]
fn test_a_tail_any_reads_its_refined_input_as_its_join_did() {
    for target in ["postgres", "mysql"] {
        for variant in ["semi", "anti"] {
            let (_, query) = refined_of(&format!("rows/W_join_shapes/{variant}/{target}"), 1);
            let positions: Vec<usize> = (query.statement.ctes.iter().enumerate())
                .filter(|(_, c)| c.name == format!("{}unit0", query.prefix))
                .map(|(i, _)| i)
                .collect();
            let [position] = positions[..] else {
                panic!("one unit0")
            };
            let cte = &query.statement.ctes[position];
            let select = select_of(cte).expect("a Select");
            let r#where = select.r#where.clone().expect("a WHERE");
            let negated = variant == "anti";
            let test = if negated {
                match &r#where.args[0] {
                    Arg::Expr(e) => e.clone(),
                    other => panic!("{other:?}"),
                }
            } else {
                r#where.clone()
            };
            assert_eq!(r#where.kind == "not", negated);
            assert_eq!(test.kind, "exists");
            let [Arg::Query(SelectOrSetQuery::Select(inner))] = &test.args[..] else {
                panic!("one Select")
            };
            let Some(Source::Relation(relation)) = &inner.source else {
                panic!("a Relation")
            };
            assert_eq!(relation.name, [format!("{}source0", query.prefix)]);
            assert_eq!(query.units[0].dependencies, [-1, -1]);
            let sources = query.original.fields().sources();
            let [source] = sources else {
                panic!("one source")
            };
            let physical = Select {
                source: Some(Source::Relation(Arc::new(Relation {
                    name: vec![source.namespace.clone(), source.name.clone()],
                    alias: relation.alias.clone(),
                }))),
                ..(**inner).clone()
            };
            let renamed = Select {
                source: Some(Source::Relation(Arc::new(Relation {
                    name: relation.name.clone(),
                    alias: "other".to_owned(),
                }))),
                ..(**inner).clone()
            };
            let wrapped = |value: Arc<Expr>| {
                if negated {
                    Expr::new("not", vec![Arg::Expr(value)])
                } else {
                    value
                }
            };
            for damage in [
                wrapped(exists(&physical)), // the table, not its refined input
                wrapped(exists(&renamed)),  // not the read's own alias
                if negated {
                    test.clone()
                } else {
                    Expr::new("not", vec![Arg::Expr(test.clone())])
                }, // the negation dropped or added
            ] {
                let damaged = rewrite_cte(
                    &query,
                    position,
                    with_select(cte, |s| s.r#where = Some(damage)),
                );
                assert_py_err!(
                    verify_refinement(&damaged),
                    ["ValueError"],
                    "^REFINEMENT_NATIVE_RULE_CORRESPONDENCE$"
                );
            }
            let mut forged = copy_query(&query);
            forged.units[0] = Arc::new(UnitRefinement {
                dependencies: vec![-1],
                ..copy_unit(&query.units[0])
            });
            assert_py_err!(
                verify_refinement(&forged),
                ["ValueError"],
                "^REFINEMENT_FACT_CORRESPONDENCE$"
            );
        }
    }
}

/// tests/test_execution_refinement_conformance.py::test_a_tail_any_observes_the_source_columns_its_test_reads
///
/// `source_read_columns(prepare_output(artifact))` is read from the refinement's own
/// `prepare_output` (`query.output`).
#[test]
fn test_a_tail_any_observes_the_source_columns_its_test_reads() {
    for target in ["postgres", "mysql"] {
        let (artifact, query) = refined_of(&format!("tail_any/{target}/read"), 1);
        // `rhs` is read only inside `any`: its key column, as an ON would read it.
        let reads = source_read_columns(&query.output).expect("reads");
        assert_eq!(reads[1], ["key value"]);
        let rhs: Vec<_> = (query.statement.ctes.iter())
            .filter(|c| c.name == format!("{}source1", query.prefix))
            .collect();
        let [rhs] = rhs[..] else {
            panic!("one source1")
        };
        assert_eq!(
            rhs.columns,
            [
                "key value".to_owned(),
                format!("{}k0", query.prefix),
                format!("{}k1", query.prefix)
            ]
        );
        let native = render_of(&query.statement, &artifact);
        assert!(
            verify_native(&native, &query, None, None, None)
                .expect("verify")
                .is_empty()
        );
        for name in ["or", "item"] {
            let other = artifact_of(&format!("tail_any/{target}/{name}"));
            assert_py_err!(
                prepare_refinement(
                    &other,
                    &capabilities(&other, 1),
                    &Arc::new(TieRefinement::default()),
                    None,
                    None,
                ),
                ["ValueError"],
                "^REFINEMENT_EXPRESSION_BLOCK_READ$"
            );
        }
    }
}

fn artifact_of(key: &str) -> pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact {
    artifact(&super::common::built(key))
}
