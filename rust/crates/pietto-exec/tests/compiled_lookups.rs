//! The keys that a query of MySQL hides from every index (`mysql_lookups`), as the rows route runs it.

use pietto_exec::_project::project_execution_reader::{
    MySQLColumnMeta, NativeMeta, bind_native_output,
};
use pietto_results::_project::project_result_output::prepare_output;

use std::sync::Arc;

use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_rendering::render;

use crate::compiled_asof::{compiled, emitted};
use crate::postgres_scripted::tokens;

/// The contract of `sources` with an INT `id`, `owner` and `size`, of which only `id` is never NULL.
fn contract(sources: &[&str]) -> String {
    let field = |at: usize, name: &str| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{at},"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":{},"storage":{{"kind":"my_int"}}}}}}"#,
            at > 0
        )
    };
    let source = |name: &str| {
        format!(
            r#"{{"fields":[{},{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"{name}","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"{name}"}}}}"#,
            field(0, "id"),
            field(1, "owner"),
            field(2, "size"),
        )
    };
    let sources: Vec<_> = sources.iter().map(|name| source(name)).collect();
    format!(
        r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"utf8mb4"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"lower_case_table_names=0"}}],"format":"pietto.emission-contract.v1","sources":[{}],"target":{{"family":"mysql","release":"8.4.12"}}}}"#,
        sources.join(",")
    )
}

/// Its description holds the indexes and the references of the tables, so the compiled query hides
/// the keys that the emitted SQL hides. MySQL gives the `ANY_VALUE` of an INT column as BIGINT where it
/// groups in a temporary table, and only such a key may come so.
#[test]
fn a_compiled_query_hides_the_keys_that_the_emitted_one_hides() {
    let column = |name: &str, type_code| {
        NativeMeta::MySQL(MySQLColumnMeta {
            name: name.to_owned(),
            type_code,
            null_ok: Some(1),
            flags: 128,
            charset: 63,
            column_length: 11,
            decimals: 0,
        })
    };
    let index = "    by_owner = index(owner, size)\n";
    let check = "relationship Owner(i: Row, o: Row):\n    i.owner == o.id\ncheck owned:\n    from items\n    ensure items.owner is None or any(Owner(items, o) for o in owners)\n";
    let group = "from items\n    group by owner\n    select owner, n = max(size), m = count()";
    let join = "from owners\n    left join items on items.owner == owners.id\n    select owners.owner, n = items.size, m = items.id";
    for (declared, checked, body, hidden) in [
        ("", "", group, 1),
        (index, "", group, 0),
        ("", check, join, 2),
        ("", "", join, 0),
    ] {
        let sources: &[_] = if body == join {
            &["owners", "items"]
        } else {
            &["items"]
        };
        let contract = contract(sources);
        let main = format!(
            "shape Row:\n    id: Int\n    owner: Int | None\n    size: Int | None\n    id_key = unique(id)\n{declared}source owners: Row = mysql.table(\"owners\")\nsource items: Row = mysql.table(\"items\")\n{checked}query result:\n    {body}\n"
        );
        let (sql, template) = compiled(&main, &contract, "mysql");
        assert_eq!(sql.matches("COALESCE(").count(), hidden, "{main}{sql}");
        let output = prepare_output(&template.artifact.held(), None).expect("verified output");
        let count = if body == join { 3 } else { 8 };
        for (type_code, taken) in [(3, true), (8, hidden == 1), (246, false)] {
            let metadata = [
                column("owner", type_code),
                column("n", 3),
                column("m", count),
            ];
            let bound = bind_native_output(&output, "mysql_rows", Some(&metadata));
            assert_eq!(bound.is_ok(), taken, "{sql} {type_code}");
        }
    }
}

/// `compiled` holds the text of the description to the emitted one.
#[test]
fn a_compiled_query_has_the_windows_that_the_emitted_one_has() {
    let window = |call: &str, window: &str| {
        format!("from items\n    select id, n = {call} window({window})")
    };
    for (body, text) in [
        (
            window("max(size)", "order by owner"),
            "`size` DESC ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW",
        ),
        (
            window(
                "max(size)",
                "partition by owner order by size, id rows 40 preceding",
            ),
            ") IS NOT NULL THEN MAX(",
        ),
        (
            "from items\n    let w = window(order by owner)\n    select id, low = min(size) window w, high = max(size) window w".to_owned(),
            "`tie_row0` DESC ROWS BETWEEN",
        ),
    ] {
        let main = format!(
            "shape Row:\n    id: Int\n    owner: Int | None\n    size: Int | None\n    id_key = unique(id)\nsource items: Row = mysql.table(\"items\")\nquery result:\n    {body}\n"
        );
        let (sql, _) = compiled(&main, &contract(&["items"]), "mysql");
        assert!(sql.contains(text), "{sql}");
    }
}

/// A page of `recover` stores no relation on MySQL, and has the copy of the `where` that stands below
/// a relation that the statement stores.
#[test]
fn a_page_has_the_copy_of_a_where_that_the_statement_has() {
    let steps: String = ("abcdefg".chars().zip("bcdefg".chars()))
        .map(|(a, b)| format!("    let {b} = {a} * {a} + {a}\n"))
        .collect();
    let main = format!(
        "shape Row:\n    id: Int\n    owner: Int | None\n    size: Int | None\n    once = unique(id)\n\nsource rows: Row = mysql.table(\"app.rows\")\n\nquery result:\n    from rows\n    let a = 100 % id\n{steps}    where id != 0\n    select id, g\n"
    );
    let artifact = emitted(&main, &contract(&["rows"]), "mysql");
    let (sql, _) = compiled(&main, &contract(&["rows"]), "mysql");
    let query = prepare_refinement(
        &artifact,
        &tokens(&artifact, "id"),
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .expect("a refinement");
    let page = render(&query.statement, &artifact, &[], None, None).expect("a page");
    let page = String::from_utf8(page.sql).expect("UTF-8");
    assert!(sql.contains(" LIMIT 18446744073709551615"), "{sql}");
    for sql in [&sql, &page] {
        let first = sql.split(" WHERE ").nth(1).expect("a WHERE");
        assert!(
            first.starts_with("(`s0`.`id` <> CAST(0 AS SIGNED))"),
            "{sql}"
        );
        assert_eq!(sql.matches("`id` <> ").count(), 1, "{sql}");
        assert_eq!(sql.matches(" <> CAST(0 AS SIGNED)").count(), 2, "{sql}");
    }
}
