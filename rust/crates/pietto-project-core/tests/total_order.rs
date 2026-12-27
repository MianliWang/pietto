//! Whether the rows that tie on an order can change a project's result, over its JOINs, sets,
//! lets and collected relations.

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::file_relations::lower_file_relations;
use pietto_project_core::_project::project_total_order::ProjectOrderSite;

use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::premises::SourceKey;
use pietto_syntax::parser_api::parse_source;

use crate::forge::Project;

const MODEL: &str = "shape Customer:
    c_id: Int
    c_name: Text
    region: Text | None
    customer_key = unique(c_id)

shape Order:
    o_id: Int
    c_id: Int
    placed: Date
    note: Text | None
    order_key = unique(o_id)

shape Line:
    o_id: Int
    line: Int
    qty: Int
    line_key = unique(o_id, line)

shape Ticket:
    code: Text | None
    opened: Date
    code_key = unique(code)

shape Rate:
    c_id: Int
    since: Date
    percent: Int
    rate_key = unique(c_id, since)

source customers: Customer = postgres.table(\"customers\")
source orders: Order = postgres.table(\"orders\")
source lines: Line = postgres.table(\"lines\")
source tickets: Ticket = postgres.table(\"tickets\")
source rates: Rate = postgres.table(\"rates\")

relationship Placed(o: Order, c: Customer): o.c_id == c.c_id

";

/// The errors of a project of `body` as `code message`, and the keys of its order proofs.
fn checked(body: &str) -> (Vec<String>, Vec<String>) {
    checked_over(MODEL, body)
}

fn checked_over(model: &str, body: &str) -> (Vec<String>, Vec<String>) {
    let (stages, completed) =
        Project::new("total_order", &[("main.pietto", &format!("{model}{body}"))]).completed();
    let errors = (completed.diagnostics.iter())
        .map(|item| format!("{} {}", item.code, item.message.as_str().expect("UTF-8")))
        .collect();
    let name = |ast: &Ast, (source, key): SourceKey| {
        format!("{}.{}", ast.get(source).name, ast.get(key).name)
    };
    let proofs = (completed.roots.order_proofs.iter())
        .map(|proof| {
            let site = match proof.site {
                ProjectOrderSite::Relation(_) => "order",
                ProjectOrderSite::Collect(_) => "collect",
            };
            let keys: Vec<String> = match &proof.keys {
                Ok(keys) => keys.iter().map(|key| name(&stages.ast, *key)).collect(),
                Err(_) => vec!["refused".to_owned()],
            };
            format!("{site} {}", keys.join(" "))
        })
        .collect();
    (errors, proofs)
}

/// The project of `body` has no error, and its orders are proved by exactly these keys.
#[track_caller]
fn admitted(body: &str, proofs: &[&str]) {
    let proofs = proofs.iter().map(|proof| (*proof).to_owned()).collect();
    assert_eq!(checked(body), (vec![], proofs), "{body}");
}

/// The project of `body` has one error, with this code, that holds this text.
#[track_caller]
fn refused(body: &str, code: &str, text: &str) {
    let (errors, _) = checked(body);
    assert!(
        errors.len() == 1 && errors[0].starts_with(code) && errors[0].contains(text),
        "{body}\n{errors:#?}"
    );
}

#[test]
fn the_rows_of_a_join_are_named_by_the_keys_of_the_inputs_that_multiply_them() {
    let joined = |joins: &str, order: &str| {
        format!(
            "query q:\n    from lines\n{joins}    select qty = lines.qty\n    order by {order}\n    \
             limit 3\n"
        )
    };
    let both = "    let o = orders\n    inner join o on lines.o_id == o.o_id\n    let c = customers\n    \
                inner join c on Placed(o, c)\n";
    // Each JOIN by the target's key adds no row, by an equality as by a relationship.
    for order in ["c.region, lines.o_id, lines.line", "o.o_id, lines.line"] {
        admitted(&joined(both, order), &["order lines.line_key"]);
    }
    refused(
        &joined(both, "o.placed, o.o_id"),
        "PIE-S2389",
        "end it with `lines.line`,",
    );

    // A `left join` keeps each line; where its condition reads more than the key it matches by
    // that value too.
    let left = |on: &str| format!("    let o = orders\n    left join o on {on}\n");
    let equal = "lines.o_id == o.o_id";
    admitted(
        &joined(&left(equal), "lines.o_id, lines.line"),
        &["order lines.line_key"],
    );
    refused(
        &joined(&left(equal), "o.o_id, lines.line"),
        "PIE-S2389",
        "end it with `lines.o_id`,",
    );
    // Without an equality on a key each line meets several orders, which agree on the line only.
    let several = joined(&left("lines.o_id < o.o_id"), "lines.o_id, lines.line");
    admitted(&several, &["order lines.line_key"]);
    refused(
        &several.replace("qty = lines.qty", "placed = o.placed"),
        "PIE-S2389",
        "Rows that tie on `order by lines.o_id, lines.line`",
    );
}

#[test]
fn the_keys_of_a_relation_hold_in_the_relations_that_read_it() {
    let read = |table: &str, tail: &str| {
        format!(
            "table t:\n    {}\n\nquery q:\n    from t\n    {}\n",
            table.replace('\n', "\n    "),
            tail.replace('\n', "\n    ")
        )
    };
    // A declared key through a table, under another name.
    let renamed = "from orders\nselect n = o_id, placed, c_id";
    admitted(
        &read(renamed, "select c_id\norder by placed, n\nlimit 3"),
        &["order orders.order_key"],
    );
    // GROUP BY makes one row for each value of its keys; `None` is one of them.
    let grouped = "from orders\ngroup by c_id, note\nselect c_id, note, n = count()";
    admitted(
        &read(grouped, "select n\norder by note, c_id\nlimit 3"),
        &["order "],
    );
    refused(
        &read(grouped, "select c_id\norder by n\nlimit 3"),
        "PIE-S2389",
        "end it with `c_id, note`,",
    );
    // A computed key is one under its own name too, beside others.
    let computed = |keys: &str, order: &str| {
        format!(
            "query q:\n    from orders\n    let week = date_trunc(\"week\", placed)\n    \
             let same = c_id\n    group by {keys}\n    select {keys}, n = count()\n    \
             order by {order}\n    limit 3\n"
        )
    };
    admitted(&computed("week", "week"), &["order "]);
    admitted(&computed("same", "same"), &["order "]);
    admitted(&computed("week, same", "same, week"), &["order "]);
    refused(
        &computed("week, same", "week"),
        "PIE-S2389",
        "end it with `same`,",
    );
    // So does DISTINCT for its whole row.
    let distinct = "from orders\nselect distinct c_id, note";
    admitted(
        &read(distinct, "select c_id\norder by note, c_id\nlimit 3"),
        &["order "],
    );
    refused(
        &read(distinct, "select c_id\norder by note\nlimit 3"),
        "PIE-S2389",
        "end it with `c_id`,",
    );
    // `row_number` names one row of its partition, and a test of it one row for each partition.
    let numbered = "from orders\nselect:\n    c_id\n    placed\n    rn = row_number() window(partition by c_id order by o_id)";
    admitted(
        &read(
            numbered,
            "where rn == 1\nselect placed\norder by c_id\nlimit 3",
        ),
        &["order orders.order_key", "order "],
    );
    refused(
        &read(numbered, "select placed\norder by c_id\nlimit 3"),
        "PIE-S2389",
        "end it with `rn`,",
    );
    // An input of a JOIN may show nothing but its key.
    let joined = "from customers\ninner join orders on customers.region == orders.note\nselect a = customers.c_id, b = orders.o_id, placed = orders.placed";
    let windows = "select:\n    placed\n    up = row_number() window(order by a, b)\n    down = row_number() window(order by a desc, b)";
    admitted(
        &read(joined, windows),
        &["order customers.customer_key orders.order_key"; 2],
    );
    // A set of distinct rows has its whole row, one of all rows none.
    let set = |quantifier: &str| {
        format!(
            "table t:\n    union {quantifier} a, b\n\ntable a:\n    from orders\n    select o_id, c_id\n\n\
             table b:\n    from lines\n    select o_id, line\n\n\
             query q:\n    from t\n    select c_id\n    order by o_id, c_id\n    limit 3\n"
        )
    };
    admitted(&set("distinct"), &["order "]);
    admitted(&set("all"), &["order "]);
    let hidden = |quantifier: &str| {
        set(quantifier).replace(
            "select c_id\n    order by o_id, c_id",
            "select n = 1, c_id\n    order by o_id",
        )
    };
    refused(&hidden("distinct"), "PIE-S2389", "end it with `c_id`,");
    refused(
        &hidden("all"),
        "PIE-S2389",
        "end it with the fields of a `unique(...)` key",
    );
}

#[test]
fn a_parameter_limit_needs_the_order_proof_but_gives_no_row_bound() {
    let read = |select: &str| {
        format!(
            "query q(n: Int):\n    from orders\n    select {select}\n    order by o_id\n    limit n\n"
        )
    };
    admitted(&read("o_id, placed"), &["order orders.order_key"]);
    admitted(&read("o_id"), &["order "]);

    let nested = |first: &str, last: &str| {
        format!(
            "query q(n: Int):\n    let a:\n        from orders\n        select o_id\n        \
             order by o_id\n        limit {first}\n    from a\n    select o_id\n    limit {last}\n"
        )
    };
    admitted(&nested("0", "n"), &[]);
    admitted(&nested("1", "n"), &["order "]);
    refused(&nested("2", "n"), "PIE-S2389", "which rows `limit n` keeps");
    refused(&nested("n", "1"), "PIE-S2389", "which row `limit 1` keeps");

    let three = |last: &str| {
        format!(
            "query q(n: Int):\n    let a:\n        from orders\n        select o_id\n        \
             order by o_id\n        limit 2\n    let b:\n        from a\n        select o_id\n        \
             order by o_id\n        limit n\n    from b\n    select o_id\n    limit {last}\n"
        )
    };
    admitted(&three("2"), &["order ", "order "]);
    refused(&three("1"), "PIE-S2389", "which row `limit 1` keeps");
}

#[test]
fn a_distinct_limit_counts_rows_after_duplicates_are_removed() {
    let body = "query q(n: Int):\n    from orders\n    select distinct c_id, placed\n    \
                order by c_id\n    limit n\n";
    refused(
        body,
        "PIE-S2389",
        "apply `rank() <= n` to the distinct rows in an outer query",
    );
    admitted(
        "query q(n: Int):\n    let days:\n        from orders\n        select distinct c_id, placed\n    \
         from days\n    select c_id, placed\n    qualify rank() window(order by c_id) <= n\n    order by c_id\n",
        &[],
    );
}

#[test]
fn a_limit_suggests_the_input_key_when_an_output_hides_it() {
    let query = |tail: &str| {
        format!(
            "query q(n: Int):\n    from orders\n    select o_id = c_id, placed\n    \
             order by placed{tail}\n    limit n\n"
        )
    };
    refused(&query(""), "PIE-S2389", "end it with `orders.o_id`");
    admitted(&query(", orders.o_id"), &["order orders.order_key"]);
}

#[test]
fn a_limit_never_suggests_ordering_by_bytes_or_json() {
    for kind in ["Bytes", "Json"] {
        let model = format!(
            "shape Blob:\n    payload: {kind}\n    n: Int\n\nsource blobs: Blob = postgres.table(\"blobs\")\n\n"
        );
        for order in ["", "order by n\n    "] {
            let body = format!(
                "query q(k: Int):\n    from blobs\n    select data = payload, n\n    {order}limit k\n"
            );
            let (errors, _) = checked_over(&model, &body);
            assert_eq!(errors.len(), 1);
            assert!(errors[0].starts_with("PIE-S2389"), "{errors:?}");
            assert!(errors[0].contains("orderable"), "{errors:?}");
            assert!(!errors[0].contains("every selected column"), "{errors:?}");
        }
    }
}

#[test]
fn a_limit_that_keeps_every_row_needs_no_order() {
    let values = |limit: i64| {
        format!(
            "table t:\n    values (a: Int, b: Text):\n        1, \"x\"\n        2, \"y\"\n\n\
             query q:\n    from t\n    select b\n    limit {limit}\n"
        )
    };
    admitted(&values(2), &[]);
    refused(
        &values(1),
        "PIE-S2389",
        "No `order by` says which row `limit 1` keeps",
    );
}

#[test]
fn a_file_counts_the_rows_of_its_values() {
    let errors = |body: &str| {
        let parsed = parse_source(body, None);
        let mut ast = parsed.nodes;
        let lowered = lower_file_relations(&mut ast, parsed.ast.expect("a script"));
        let script = lowered.unwrap_or_else(|_| panic!("{body}")).script;
        let result = analyze(&mut ast, script, None);
        let messages = result.diagnostics.iter();
        messages
            .map(|item| format!("{} {}", item.code, item.message.as_str().expect("UTF-8")))
            .collect::<Vec<_>>()
    };
    let rows = |rows: &str, tail: &str| {
        let body = format!("values (a: Int, b: Text):\n        {rows}\n\n");
        [
            format!("table t:\n    {body}query q:\n    from t\n    {tail}\n"),
            format!(
                "query q:\n    let t:\n        {}    from t\n    {tail}\n",
                body.replace("\n        ", "\n            ")
            ),
        ]
    };
    let two = "1, \"x\"\n        2, \"y\"";
    // One row needs no order at all.
    let numbered = "select:\n        b\n        n = row_number() window(order by abs(a))";
    for body in [
        rows(two, "select b\n    limit 2"),
        rows("1, \"x\"", "select b\n    limit 1"),
        rows("1, \"x\"", numbered),
    ]
    .concat()
    {
        assert_eq!(errors(&body), [""; 0], "{body}");
    }
    for body in [rows(two, "select b\n    limit 1"), rows(two, numbered)].concat() {
        let found = errors(&body);
        assert!(
            found.len() == 1 && found[0].starts_with("PIE-S2389"),
            "{body}\n{found:?}"
        );
    }
}

#[test]
fn a_let_limit_takes_the_captured_row_as_fixed() {
    let recent = |on: &str, order: &str| {
        format!(
            "query q:\n    let recent:\n        capture customers\n        from orders\n        \
             where {on}\n        select placed\n        order by {order}\n        limit 1\n    \
             from customers\n    select:\n        c_id\n        placed = scalar recent.placed\n"
        )
    };
    let own = "orders.c_id == customers.c_id";
    admitted(&recent(own, "note, o_id"), &["order orders.order_key"]);
    // The only selected value.
    admitted(&recent(own, "placed"), &["order "]);
    admitted(
        &recent("orders.o_id == customers.c_id", "note"),
        &["order orders.order_key"],
    );
    refused(&recent(own, "note"), "PIE-S2389", "end it with `o_id`,");
}

#[test]
fn the_rows_of_a_lateral_let_are_those_of_one_outer_row() {
    // What is so of the rows of a let is so for each customer that it captures.
    let lateral = |ends: &str, joins: &str, select: &str, tail: &str| {
        let ends = ends.replace('\n', "\n        ");
        format!(
            "query q:\n    let recent:\n        capture customers\n        from orders\n        \
             {ends}\n    from customers\n    {joins}\n    select:\n        {select}\n    {tail}\n"
        )
    };
    let own = "where orders.c_id == customers.c_id\nselect placed, o_id";
    let last = format!("{own}\norder by placed desc, o_id\nlimit 1");
    let each = "cross join recent";
    let some = "left join recent on recent.o_id > 7";
    let placed = "placed = recent.placed";
    let limited = |order: &str| format!("order by {order}\n    limit 3");
    for joins in [each, some] {
        refused(
            &lateral(&last, joins, placed, "limit 3"),
            "PIE-S2389",
            "No `order by` says which 3 rows `limit 3` keeps",
        );
        refused(
            &lateral(&last, joins, placed, &limited("customers.region")),
            "PIE-S2389",
            "end it with `customers.c_id`,",
        );
        admitted(
            &lateral(
                &last,
                joins,
                placed,
                &limited("customers.region, customers.c_id"),
            ),
            &["order "; 2],
        );
    }
    // A key of the let names one row of each customer, and a value may read the captured row.
    let above =
        "where orders.o_id > customers.c_id\nselect o_id, past = orders.o_id - customers.c_id";
    let past = "past = recent.past";
    refused(
        &lateral(above, each, past, &limited("recent.o_id")),
        "PIE-S2389",
        "end it with `customers.c_id`,",
    );
    admitted(
        &lateral(above, each, past, &limited("recent.o_id, customers.c_id")),
        &["order orders.order_key"],
    );
    let numbered =
        |order: &str| format!("{past}\n        n = row_number() window(order by {order})");
    refused(
        &lateral(above, each, &numbered("recent.o_id"), ""),
        "PIE-S2389",
        "Rows that tie on `order by recent.o_id` can change the values of `row_number`",
    );
    admitted(
        &lateral(above, each, &numbered("recent.o_id, customers.c_id"), ""),
        &["order customers.customer_key orders.order_key"],
    );
}

#[test]
fn an_input_of_one_row_is_in_some_join_rows_only() {
    let newest = |joins: &str, order: &str| {
        format!(
            "table newest:\n    from orders\n    select last = max(o_id)\n\nquery q:\n    {joins}\n    \
             select last = newest.last\n    order by {order}\n    limit 3\n"
        )
    };
    let right = "from orders\n    left join newest on orders.o_id == newest.last\n    \
                 right join customers on orders.c_id == customers.c_id";
    refused(&newest(right, "customers.c_id"), "PIE-S2389", "end it with");
    admitted(&newest(right, "customers.c_id, orders.o_id"), &["order "]);
    let full = "from newest\n    full join orders on newest.last == orders.o_id";
    refused(
        &newest(full, "orders.placed"),
        "PIE-S2389",
        "end it with `orders.o_id`,",
    );
    admitted(&newest(full, "orders.o_id"), &["order orders.order_key"]);
}

#[test]
fn an_asof_join_adds_one_row_at_most_to_each_earlier_one() {
    let rated = |kind: &str, tail: &str| {
        format!(
            "query q:\n    from orders\n    asof {kind} join rates on orders.c_id == rates.c_id and \
             orders.placed >= rates.since\n    select percent = rates.percent\n    {tail}limit 3\n"
        )
    };
    for kind in ["left", "inner"] {
        let key = "order by orders.placed, orders.o_id\n    ";
        admitted(&rated(kind, key), &["order orders.order_key"]);
        // Those of one customer and day meet one rate.
        admitted(
            &rated(kind, "order by orders.placed, orders.c_id\n    "),
            &["order "],
        );
        refused(
            &rated(kind, "order by orders.placed\n    "),
            "PIE-S2389",
            "Rows that tie on `order by orders.placed`",
        );
        refused(
            &rated(kind, ""),
            "PIE-S2389",
            "No `order by` says which 3 rows",
        );
    }
}

#[test]
fn a_name_in_a_join_or_a_let_is_the_field_that_it_reads() {
    let one = "from orders";
    let join = "from orders\n    inner join customers on orders.c_id == customers.c_id";
    for (source, key) in [
        (one, "o_id"),
        (one, "orders.o_id"),
        (join, "o_id"),
        (join, "orders.o_id"),
    ] {
        let source = format!("{source}\n    let v = {key}");
        let query = |tail: &str| format!("query q:\n    {source}\n    {tail}\n");
        let limit = query("select placed\n    order by v\n    limit 3");
        admitted(&limit, &["order orders.order_key"]);
        let (errors, _) = checked(&query(
            "select:\n        n = lag(placed) window(order by v)",
        ));
        assert_eq!(errors, [""; 0], "{key}");
    }
    // A message names a field as that order can: `o_id` alone is one of both inputs.
    let distinct = |order: &str| {
        format!(
            "query q:\n    from lines\n    inner join orders on lines.o_id == orders.o_id\n    \
             select distinct lines.o_id, qty\n    order by {order}\n    limit 3\n"
        )
    };
    let end = "end it with `lines.o_id`,";
    refused(&distinct("qty"), "PIE-S2389", end);
    admitted(&distinct("qty, lines.o_id"), &["order "]);
    // `placed` is a field of `orders` alone, `c_id` one of both inputs.
    let on = |test: &str, order: &str| {
        format!(
            "query q:\n    from orders\n    left join customers on {test}\n    select c_name\n    \
             order by {order}\n    limit 3\n"
        )
    };
    let test = "orders.c_id == customers.c_id and placed > \"2024-01-01\"";
    let proof = &["order customers.customer_key"][..];
    admitted(&on(test, "orders.c_id, placed"), proof);
    refused(&on(test, "orders.c_id"), "PIE-S2389", "end it with");
    // What an `any(...)` test reads of the order counts too.
    let test = "orders.c_id == customers.c_id and any(l.qty == orders.o_id for l in lines)";
    refused(&on(test, "orders.c_id"), "PIE-S2389", "end it with");
}

#[test]
fn a_key_field_that_may_be_none_names_no_one_row() {
    let tested = "where code is not None\n    ";
    let by_code = |from: &str, test: &str| {
        format!(
            "table t:\n    from tickets\n    select code, opened\n\nquery q:\n    from {from}\n    \
             {test}select opened\n    order by code\n    limit 3\n"
        )
    };
    // Of the source, or of a table that selects it.
    for from in ["tickets", "t"] {
        refused(
            &by_code(from, ""),
            "PIE-S2389",
            "add `code is not None` to the query's `where`",
        );
        admitted(&by_code(from, tested), &["order tickets.code_key"]);
    }
}

/// Groups joined by a key that can be None: a grouped None is one row, that of a `unique` is not.
#[test]
fn a_null_safe_join_takes_one_row_of_a_grouped_key() {
    let groups = |keep: &str, test: &str| {
        format!(
            "table a:\n    from customers\n    group by region\n    select:\n        region\n        \
             n = count()\n\ntable b:\n    from customers\n    where c_id > 0\n    group by region\n    \
             select:\n        region\n        n = max(c_id)\n\nquery q:\n    from a\n    {keep} join b on \
             {test}\n    select:\n        a.region\n        a.n\n        other = b.region\n        most = b.n\n    order by most, \
             a.region\n    limit 2\n"
        )
    };
    let same = "same_value(a.region, b.region)";
    for keep in ["left", "inner"] {
        admitted(&groups(keep, same), &["order "]);
        admitted(&groups(keep, "a.region == b.region"), &["order "]);
    }
    refused(&groups("left", "a.n == b.n"), "PIE-S2389", "limit 2");
    let source = |test: &str| {
        format!(
            "query q:\n    from orders\n    left join tickets on {test}\n    select orders.o_id, \
             orders.note, tickets.opened\n    order by orders.o_id\n    limit 2\n"
        )
    };
    let equal = "orders.note == tickets.code";
    admitted(&source(equal), &["order orders.order_key tickets.code_key"]);
    let same = "same_value(orders.note, tickets.code)";
    refused(&source(same), "PIE-S2389", "limit 2");
}

/// Which relations have one row for None: `tickets.code` may have many.
#[test]
fn a_null_safe_join_takes_one_row_where_one_row_may_have_none() {
    let read = |table: &str, test: &str| {
        format!(
            "{table}query q:\n    from customers\n    left join t on {test}\n    \
             select customers.c_name, t.v\n    order by customers.c_id\n    limit 2\n"
        )
    };
    let same = "same_value(customers.region, t.k)";
    let customer = "order customers.customer_key";
    for table in [
        "table t:\n    from tickets\n    select distinct k = code, v = 1\n\n",
        "table t:\n    values(k: Text | None, v: Int):\n        \"a\", 1\n        None, 2\n\n",
        "table t:\n    from tickets\n    group by code\n    select k = code, v = max(opened)\n\n",
        "table t:\n    from orders\n    select k = note, v = placed, n = row_number() \
         window(partition by note order by o_id)\n    qualify n == 1\n\n",
    ] {
        let (errors, proofs) = checked(&read(table, same));
        assert_eq!(errors, [""; 0], "{table}");
        assert_eq!(proofs.last().map(String::as_str), Some(customer), "{table}");
    }
    for table in [
        "table t:\n    from tickets\n    select k = code, v = opened\n\n",
        "table t:\n    values(k: Text | None, v: Int):\n        None, 1\n        None, 2\n\n",
        "table t:\n    from orders\n    select k = note, v = placed, n = row_number() \
         window(partition by note order by o_id)\n    qualify n <= 2\n\n",
    ] {
        refused(&read(table, same), "PIE-S2389", "limit 2");
    }
    // A key that no row lacks, alone, in part or behind a test, is one for each value.
    let read = |on: &str, shown: &str| {
        format!(
            "query q:\n    from lines\n    left join {on}\n    select lines.qty, {shown}\n    \
             order by lines.o_id, lines.line\n    limit 2\n"
        )
    };
    for (on, shown, key) in [
        (
            "orders on same_value(lines.o_id, orders.o_id)",
            "orders.placed",
            "orders.order_key",
        ),
        // An equality of two fields of the input itself says nothing of the line.
        (
            "orders on orders.o_id == orders.c_id and same_value(lines.o_id, orders.o_id)",
            "orders.placed",
            "orders.order_key",
        ),
        (
            "rates on same_value(rates.c_id, lines.qty) and rates.since == \"2024-01-01\"",
            "rates.percent",
            "rates.rate_key",
        ),
    ] {
        admitted(&read(on, shown), &[&format!("order lines.line_key {key}")]);
    }
    let tested = "query q:\n    from orders\n    left join t on same_value(orders.note, t.code)\n    \
                  select orders.placed, t.opened\n    order by orders.o_id\n    limit 2\n";
    let table =
        "table t:\n    from tickets\n    where code is not None\n    select code, opened\n\n";
    admitted(
        &format!("{table}{tested}"),
        &["order orders.order_key tickets.code_key"],
    );
}

/// A constant that `let`s compute from one another is looked at once, not once for each path to it.
#[test]
fn lets_that_read_one_twice_are_one_constant() {
    let lets: String = (1..=60)
        .map(|n| format!("    let a{n} = a{0} + a{0}\n", n - 1))
        .collect();
    for test in ["c_id == a60", "c_id == -a60", "same_value(c_id, a60)"] {
        admitted(
            &format!(
                "query q(p: Int):\n    from customers\n    let a0 = p + 1\n{lets}    where {test}\n    \
                 select c_name, region\n    order by region\n    limit 5\n"
            ),
            &["order customers.customer_key"],
        );
    }
}

/// `same_value` beside what is never None matches no None: it proves what `==` proves.
#[test]
fn a_null_safe_test_of_a_value_that_is_never_none_is_an_equality() {
    let groups =
        "table g:\n    from customers\n    group by region\n    select region, n = max(c_id)\n\n";
    let twins = |body: &str| {
        let equal = body.replace("SAME(", "(").replace(" ~ ", " == ");
        let same = body.replace("SAME(", "same_value(").replace(" ~ ", ", ");
        [equal, same]
    };
    let read = |rest: &str, shown: &str| {
        format!(
            "{groups}query q{rest}\n    select orders.placed, x = {shown}\n    \
             order by orders.o_id\n    limit 2\n"
        )
    };
    let order = "order orders.order_key";
    let ticket = "order orders.order_key tickets.code_key";
    let named = "order orders.order_key customers.customer_key tickets.code_key";
    let customer = "from orders\n    inner join customers on orders.c_id == customers.c_id";
    for (rest, shown, proof) in [
        // A literal, alone and for a part of a key.
        (
            ":\n    from orders\n    left join g on SAME(g.region ~ \"x\")",
            "g.n",
            order,
        ),
        (
            ":\n    from orders\n    left join tickets on SAME(\"x\" ~ tickets.code)",
            "tickets.opened",
            ticket,
        ),
        (
            ":\n    from orders\n    left join rates on SAME(rates.c_id ~ orders.c_id) and SAME(rates.since ~ \"2024-01-01\")",
            "rates.percent",
            "order orders.order_key rates.rate_key",
        ),
        (
            ":\n    from orders\n    cross join tickets\n    where SAME(tickets.code ~ \"x\")",
            "tickets.opened",
            ticket,
        ),
        // Numbers computed from literals and parameters.
        (
            "(p: Int):\n    from orders\n    left join rates on SAME(rates.c_id ~ 7 + 1 - p) and SAME(rates.since ~ \"2024-01-01\")",
            "rates.percent",
            "order orders.order_key rates.rate_key",
        ),
        // A parameter.
        (
            "(p: Text):\n    from orders\n    left join tickets on SAME(tickets.code ~ p)",
            "tickets.opened",
            ticket,
        ),
        (
            "(p: Text):\n    from orders\n    cross join tickets\n    where SAME(tickets.code ~ p)",
            "tickets.opened",
            ticket,
        ),
        // A field.
        (
            &format!(
                ":\n    {customer}\n    left join tickets on SAME(customers.c_name ~ tickets.code)"
            ),
            "tickets.opened",
            named,
        ),
        (
            &format!(
                ":\n    {customer}\n    cross join tickets\n    where SAME(tickets.code ~ customers.c_name)"
            ),
            "tickets.opened",
            named,
        ),
        // What another test says is not None.
        (
            ":\n    from orders\n    cross join tickets\n    where SAME(tickets.code ~ orders.note) and orders.note is not None",
            "tickets.opened",
            ticket,
        ),
        // A captured field.
        (
            ":\n    let own:\n        capture customers\n        from tickets\n        where SAME(tickets.code ~ customers.c_name)\n        select opened\n    from orders\n    inner join customers on orders.c_id == customers.c_id\n    left join own on True",
            "own.opened",
            named,
        ),
    ] {
        for body in twins(&read(rest, shown)) {
            admitted(&body, &[proof]);
        }
    }
    let first = "query q:\n    from orders\n    select c_id, o_id, n = row_number() window(partition by c_id \
                 order by o_id)\n    qualify SAME(n ~ 1)\n    order by c_id\n    limit 2\n";
    for body in twins(first) {
        admitted(&body, &[order, "order "]);
    }
    // Many tickets may have no code: `same_value` finds them where the other side is None.
    let missing = "    from orders\n    left join customers on orders.c_id == customers.c_id";
    for (rest, shown, proof) in [
        (
            "(p: Text | None):\n    from orders\n    left join tickets on SAME(tickets.code ~ p)",
            "tickets.opened",
            ticket,
        ),
        (
            "(p: Text | None):\n    from orders\n    cross join tickets\n    where SAME(tickets.code ~ p)",
            "tickets.opened",
            ticket,
        ),
        (
            &format!(
                ":\n{missing}\n    left join tickets on SAME(customers.c_name ~ tickets.code)"
            ),
            "tickets.opened",
            named,
        ),
        (
            ":\n    let own:\n        capture orders\n        from tickets\n        where SAME(tickets.code ~ orders.note)\n        select opened\n    from orders\n    left join own on True",
            "own.opened",
            ticket,
        ),
    ] {
        let [equal, same] = twins(&read(rest, shown));
        admitted(&equal, &[proof]);
        refused(&same, "PIE-S2389", "limit 2");
    }
    let after = format!(
        ":\n{missing}\n    cross join tickets\n    where same_value(customers.c_name, tickets.code)"
    );
    refused(&read(&after, "tickets.opened"), "PIE-S2389", "limit 2");
    // One group has None: a parameter that is None finds that one.
    for rest in [
        "left join g on SAME(g.region ~ p)",
        "inner join g on SAME(g.region ~ p)",
        "cross join g\n    where SAME(g.region ~ p)",
    ] {
        let rest = format!("(p: Text | None):\n    from orders\n    {rest}");
        for body in twins(&read(&rest, "g.n")) {
            admitted(&body, &[order]);
        }
    }
}

/// A row that another JOIN gives without an input has None in its key, as one row of the input may.
#[test]
fn a_null_safe_join_tells_a_group_of_none_from_no_group() {
    let groups =
        "table g:\n    from customers\n    group by region\n    select region, n = max(c_id)\n\n";
    let read = |joins: &str, order: &str| {
        format!(
            "{groups}query q:\n    from {joins}\n    select a = b.n\n    order by {order}\n    limit 2\n"
        )
    };
    // `b` stands beside no order, or is the group of None: both match the group of None of `z`.
    let right = "orders\n    let b = g\n    left join b on orders.o_id == b.n\n    let z = g\n    \
                 right join z on TEST";
    let same = right.replace("TEST", "same_value(b.region, z.region)");
    refused(&read(&same, "z.region"), "PIE-S2389", "limit 2");
    let equal = right.replace("TEST", "b.region == z.region");
    admitted(&read(&equal, "z.region"), &["order "]);
    // The rows of `z` alone have no `b`, and the group of None of `g` may have one.
    let later = "g\n    let b = g\n    left join b on TEST\n    let z = g\n    \
                 right join z on z.n == g.n";
    let same = later.replace("TEST", "same_value(g.region, b.region)");
    refused(&read(&same, "g.region"), "PIE-S2389", "limit 2");
    let equal = later.replace("TEST", "g.region == b.region");
    admitted(&read(&equal, "g.region"), &["order "]);
    // Without such a JOIN the group of None is one.
    let alone = "g\n    let b = g\n    right join b on same_value(g.region, b.region)";
    let of_left = read(alone, "b.region").replace("a = b.n", "a = g.n");
    admitted(&of_left, &["order "]);
}

#[test]
fn a_value_that_the_others_of_a_table_compute_takes_no_place_in_an_order() {
    let read = |select: &str| {
        format!(
            "table t:\n    from orders\n    where note == \"new\"\n    select c_id, note, source = \
             \"web\", next = c_id + 1\n\nquery q:\n    from t\n    select {select}\n    order by \
             c_id\n    limit 3\n"
        )
    };
    admitted(&read("c_id, note, source, next"), &["order "]);
    let first = "query q:\n    from t\n    select:\n        c_id\n        first = \
                 first_value(source) window(order by c_id)\n";
    let table = read("c_id");
    let (table, _) = table.split_once("query").expect("two relations");
    admitted(&format!("{table}{first}"), &["order "]);
}

#[test]
fn a_relation_with_another_order_error_has_no_tie_error() {
    refused(
        "query q:\n    from orders\n    group by c_id\n    select c_id, first = first(note, order by \
         placed), notes = string_agg(note, \",\", order by placed)\n",
        "PIE-S2104",
        "first",
    );
    // A `collect` adds nothing to the error of the let that it reads.
    refused(
        "query q:\n    let recent:\n        capture customers\n        from orders\n        where \
         orders.c_id == customers.c_id\n        select placed, note\n        order by placed\n        \
         limit 2\n    from customers\n    select:\n        c_id\n        recent = collect recent\n",
        "PIE-S2389",
        "end it with `o_id`,",
    );
}

#[test]
fn a_value_that_a_let_computes_depends_on_the_captured_fields() {
    let parents = |capture: &str, order: &str| {
        format!(
            "query q:\n    let recent:\n        capture orders\n        from lines\n        \
             where {capture}\n        select qty\n        order by line\n        limit 1\n    \
             from orders\n    select:\n        c_id\n        qty = scalar recent.qty\n    \
             order by {order}\n    limit 3\n"
        )
    };
    let proofs = ["order lines.line_key", "order "];
    admitted(&parents("lines.o_id == orders.c_id", "c_id"), &proofs);
    refused(
        &parents("lines.o_id == orders.o_id", "c_id"),
        "PIE-S2389",
        "end it with `o_id`,",
    );
    let proofs = ["order lines.line_key", "order orders.order_key"];
    admitted(&parents("lines.o_id == orders.o_id", "o_id"), &proofs);
}

#[test]
fn a_collected_let_ends_in_one_order() {
    let recent = |order: &str| {
        format!(
            "query q:\n    let recent:\n        capture customers\n        from orders\n        \
             where orders.c_id == customers.c_id\n        select placed, note\n        order by \
             {order}\n    from customers\n    select:\n        c_id\n        recent = collect recent\n"
        )
    };
    admitted(&recent("placed desc, o_id"), &["collect orders.order_key"]);
    admitted(&recent("placed desc, note"), &["collect "]);
    refused(
        &recent("placed desc"),
        "PIE-S2804",
        "The `order by` of relation let recent, which `collect` reads, ends in no unique key of its \
         rows, so rows that tie have no promised order; in let recent, end it with `o_id`, or \
         order by every column that it selects",
    );
}

#[test]
fn windows_of_one_order_take_the_rows_that_tie_alike() {
    let windows = |second: &str| {
        format!(
            "table t:\n    from lines\n    where qty == line\n    select qty, line\n\nquery q:\n    \
             from t\n    let same = qty\n    select:\n        qty\n        a = row_number() window(order by qty)\n        \
             b = lag(line) window({second})\n"
        )
    };
    admitted(&windows("order by qty"), &["order ", "order "]);
    // The SQL writes `same` in a column beside that of `qty`, and DuckDB sorts once for each.
    for second in [
        "order by qty desc",
        "partition by line order by qty",
        "order by same",
    ] {
        let (errors, _) = checked(&windows(second));
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].contains("in its own order"), "{errors:?}");
    }
}

#[test]
fn sqlite_sorts_for_each_frame_of_a_window_with_a_text_key() {
    let sqlite = MODEL.replace("postgres.table", "sqlite.table");
    let relations = "table noted:\n    from orders\n    select note\n\ntable twice:\n    union all noted, \
                     noted\n\n";
    for (from, column, keys, refused) in [
        ("orders", "c_id", "order by c_id", 0),
        ("orders", "c_id", "partition by same order by c_id", 0),
        ("orders", "note", "order by note", 2),
        ("orders", "note", "order by c_id, note", 2),
        ("orders", "placed", "partition by placed order by placed", 2),
        ("orders", "note", "order by same", 2),
        ("noted", "note", "order by note", 2),
        ("twice", "note", "order by note", 2),
    ] {
        let body = format!(
            "{relations}query q:\n    from {from}\n    let same = {column}\n    select:\n        x = \
             {column}\n        a = row_number() window({keys})\n        b = ntile(4) window({keys})\n"
        );
        assert_eq!(checked(&body).0, [""; 0], "{body}");
        let (errors, _) = checked_over(&sqlite, &body);
        assert_eq!(errors.len(), refused, "{body}\n{errors:#?}");
        for error in errors {
            assert!(error.contains("in its own order"), "{body}\n{error}");
        }
        // One window with ties has no other to agree with.
        let (errors, _) = checked_over(&sqlite, &body.replace("ntile(4)", "rank()"));
        assert_eq!(errors, [""; 0], "{body}");
        // SQLite computes the windows of one frame in one pass, whatever the key is.
        let other = |call: &str, frame: &str| {
            let window = format!("{call} window({keys}{frame})");
            let body = body.replace(&format!("ntile(4) window({keys})"), &window);
            checked_over(&sqlite, &body).0.len()
        };
        let running = " rows unbounded preceding";
        for (call, frame, refused) in [
            ("lag", "", 0),
            ("count", running, 0),
            ("count", " rows 3 preceding", refused),
            ("lead", "", refused),
        ] {
            let found = other(&format!("{call}({column})"), frame);
            assert_eq!(found, refused, "{call}{frame}\n{body}");
        }
    }
}

#[test]
fn a_relation_over_one_with_an_error_has_no_tie_error() {
    let (errors, proofs) = checked(
        "table t:\n    from orders\n    select missing\n\nquery q:\n    from t\n    select missing\n    \
         limit 3\n",
    );
    assert!(
        !errors.is_empty() && errors.iter().all(|error| !error.contains("PIE-S2389")),
        "{errors:?}"
    );
    assert_eq!(proofs, [""; 0]);
}
