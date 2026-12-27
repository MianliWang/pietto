//! Whether the rows that tie on an order can change a file's result: each order-dependent site,
//! each kind of evidence, the sites that no tie changes, and the messages.

use pietto_diag::errors::Severity;
use pietto_semantic::semantic::analyzer::analyze;
use pietto_syntax::parser_api::parse_source;

const MODEL: &str = r#"shape Customer:
    c_id: Int
    name: Text
    region: Text | None
    customer_key = unique(c_id)

shape Order:
    o_id: Int
    c_id: Int
    placed: Date
    code: Text | None
    price: Float
    order_key = unique(o_id)
    code_key = unique(code)

shape Line:
    o_id: Int
    line: Int
    qty: Int
    line_key = unique(o_id, line)

shape Rate:
    c_id: Int
    since: Date
    percent: Decimal
    rate_key = unique(c_id, since)

enum State:
    open
    closed

shape Event:
    day: Date
    at: Timestamp
    state: State
    share: Decimal
    extra: Any
    event_key = unique(day, at, state, share)

source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
source lines: Line = postgres.table("lines")
source rates: Rate = postgres.table("rates")
source events: Event = postgres.table("events")

table newest:
    from orders
    select last = max(o_id)

table by_code:
    from orders
    group by code
    select code, n = count()

"#;

/// The errors of a file of `body`, and the declared keys that its orders rely on.
fn checked(body: &str) -> (Vec<String>, Vec<String>) {
    let parsed = parse_source(&format!("{MODEL}{body}"), None);
    assert!(
        parsed.diagnostics.is_empty(),
        "{body}\n{:?}",
        parsed.diagnostics
    );
    let mut ast = parsed.nodes;
    let result = analyze(&mut ast, parsed.ast.expect("a script"), None);
    let first = i64::try_from(MODEL.lines().count()).expect("a line");
    let errors = (result.diagnostics.iter())
        .filter(|item| item.severity == Severity::Error)
        .map(|item| {
            let (at, text) = (&item.location, item.message.as_str().expect("UTF-8"));
            format!("{}:{} {} {text}", at.line - first, at.column, item.code)
        })
        .collect();
    let keys = (result.model.reliances.values().flatten())
        .filter(|item| (item.roles.iter()).any(|role| role.value() == "total_order"))
        .map(|item| ast.get(item.subject.1).name.clone())
        .collect();
    (errors, keys)
}

/// The errors and keys of one query of `lines`.
fn query(lines: &[&str]) -> (Vec<String>, Vec<String>) {
    checked(&format!("query q:\n    {}\n", lines.join("\n    ")))
}

/// Each query is admitted by exactly these keys.
#[track_caller]
fn admitted(cases: &[(&[&str], &[&str])]) {
    for (lines, keys) in cases {
        let keys = keys.iter().map(|key| (*key).to_owned()).collect();
        assert_eq!(query(lines), (vec![], keys), "{lines:?}");
    }
}

/// `query q` with these lines, after the table `t` with those.
fn over(table: &[&str], lines: &[&str]) -> (Vec<String>, Vec<String>) {
    checked(&format!(
        "table t:\n    {}\n\nquery q:\n    {}\n",
        table.join("\n    "),
        lines.join("\n    ")
    ))
}

/// Each query has one error, with this code, that holds this text.
#[track_caller]
fn refused(cases: &[(&[&str], &str, &str)]) {
    for (lines, code, text) in cases {
        let (errors, keys) = query(lines);
        assert_eq!(keys, [""; 0], "{lines:?}");
        assert!(
            errors.len() == 1 && errors[0].contains(code) && errors[0].contains(text),
            "{lines:?}\n{errors:#?}"
        );
    }
}

#[test]
fn a_limit_takes_an_order_that_leads_to_one_row() {
    admitted(&[
        // A key, alone or after other fields, in any order of its own.
        (
            &["from orders", "select placed", "order by o_id", "limit 3"],
            &["order_key"],
        ),
        (
            &[
                "from orders",
                "select price",
                "order by placed desc, o_id",
                "limit 3",
            ],
            &["order_key"],
        ),
        (
            &["from lines", "select qty", "order by line, o_id", "limit 3"],
            &["line_key"],
        ),
        // By the name of an output and by that of a `let`.
        (
            &[
                "from orders",
                "let k = o_id",
                "select n = k, price",
                "order by placed, n",
                "limit 3",
            ],
            &["order_key"],
        ),
        // Every selected value, also one computed from the keys.
        (
            &[
                "from orders",
                "select placed, c_id",
                "order by c_id, placed",
                "limit 3",
            ],
            &[],
        ),
        (
            &[
                "from orders",
                "select c_id, n = c_id + 1",
                "order by c_id",
                "limit 3",
            ],
            &[],
        ),
        // A key that is computed as a SELECT item is, also through a `let`, is that item, and one that
        // adds a number to an `Int` names that; any other orders rows and names none.
        (
            &[
                "from orders",
                "select n = c_id + 1",
                "order by 2 - c_id",
                "limit 3",
            ],
            &[],
        ),
        (
            &[
                "from orders",
                "select n = c_id + 1",
                "order by c_id + 1",
                "limit 3",
            ],
            &[],
        ),
        (
            &[
                "from orders",
                "let k = c_id",
                "select n = -(k + 1)",
                "order by -(c_id + 1)",
                "limit 3",
            ],
            &[],
        ),
        (
            &[
                "from orders",
                "select price",
                "order by -c_id, o_id",
                "limit 3",
            ],
            &["order_key"],
        ),
        (
            &[
                "from orders",
                "select n = -o_id",
                "order by n, placed",
                "limit 3",
            ],
            &[],
        ),
        // The keys of a GROUP BY and the whole row of a DISTINCT are keys in every state.
        (
            &[
                "from orders",
                "group by c_id",
                "select c_id, n = count()",
                "order by n desc, c_id",
                "limit 3",
            ],
            &[],
        ),
        (
            &[
                "from orders",
                "select distinct c_id, placed",
                "order by placed, c_id",
                "limit 3",
            ],
            &[],
        ),
        // A field that WHERE fixes ends no order, and one that it compares stands for the other.
        (
            &[
                "from lines",
                "where o_id == 7",
                "select line, qty",
                "order by line",
                "limit 3",
            ],
            &["line_key"],
        ),
        (
            &[
                "from orders",
                "where o_id == c_id",
                "select o_id, placed",
                "order by c_id",
                "limit 3",
            ],
            &["order_key"],
        ),
    ]);
    refused(&[
        (
            &[
                "from orders",
                "select o_id, placed",
                "order by placed",
                "limit 3",
            ],
            "4:5 PIE-S2389",
            "Rows that tie on `order by placed` can change which 3 rows `limit 3` keeps: the order \
             ends in no unique key of its rows; end it with `o_id`, keep the rows that tie with \
             `rank() <= 3`, or order by every selected column",
        ),
        (
            &["from lines", "select qty", "order by o_id", "limit 1"],
            "PIE-S2389",
            "can change which row `limit 1` keeps: the order ends in no unique key of its rows; end \
             it with `line`,",
        ),
        (
            &[
                "from orders",
                "group by c_id, placed",
                "select c_id, placed, n = count()",
                "order by n",
                "limit 3",
            ],
            "PIE-S2389",
            "end it with `c_id, placed`,",
        ),
        // The order of a DISTINCT reads the selected columns alone.
        (
            &[
                "from orders",
                "select distinct c_id, placed",
                "order by placed",
                "limit 3",
            ],
            "PIE-S2389",
            "end it with `c_id`,",
        ),
        (
            &["from orders", "select distinct c_id, placed", "limit 3"],
            "PIE-S2389",
            "end it with `c_id, placed`,",
        ),
        (
            &["from orders", "select o_id", "order by -o_id", "limit 3"],
            "PIE-S2389",
            "Rows that tie on its `order by` can change which 3 rows `limit 3` keeps: the order ends \
             in no unique key of its rows; end it with `o_id`,",
        ),
        (
            &[
                "from orders",
                "select n = c_id + 1",
                "order by c_id * 2",
                "limit 3",
            ],
            "PIE-S2389",
            "end it with `o_id`,",
        ),
        // `price == 1` takes 1 and 1.0 alike, but a Float may equal more than one Int.
        (
            &[
                "from orders",
                "where o_id == price",
                "select o_id, placed",
                "order by price",
                "limit 3",
            ],
            "PIE-S2389",
            "end it with `o_id`,",
        ),
    ]);
}

#[test]
fn a_field_that_equals_a_constant_has_one_value() {
    let of = |source: &str, test: &str, field: &str| {
        query(&[
            &format!("from {source}"),
            &format!("where {test}"),
            &format!("select {field}"),
            "limit 3",
        ])
    };
    for (source, test, field) in [
        ("orders", "c_id == 7", "c_id"),
        ("orders", "c_id == -7", "c_id"),
        ("orders", "code == \"a\"", "code"),
        // One Float at most equals a number.
        ("orders", "price == 1", "price"),
        ("orders", "price == 1.5", "price"),
        ("orders", "price == Float(1.5)", "price"),
        ("orders", "c_id == 7.0", "c_id"),
        // As the page writes each of them.
        ("events", "day == \"2024-01-31\"", "day"),
        ("events", "at == \"2024-01-31 12:00:00\"", "at"),
        ("events", "state == \"open\"", "state"),
        ("events", "share == 1.5", "share"),
        ("events", "share == 2", "share"),
        ("events", "share == Decimal(\"1.5\")", "share"),
    ] {
        assert_eq!(of(source, test, field), (vec![], vec![]), "{test}");
    }
    let day = "DAY: Date = \"2024-01-31\"\n\nquery q:\n    from events\n    where day == DAY\n    \
               select day\n    limit 3\n";
    assert_eq!(checked(day), (vec![], vec![]));
    for (test, field) in [
        // Two Ints may equal one Float.
        ("c_id == Float(7)", "c_id"),
        ("price == Float(c_id)", "price"),
        ("c_id == o_id", "c_id"),
        ("c_id > 7", "c_id"),
        ("c_id == 7 or c_id == 8", "c_id"),
    ] {
        let (errors, _) = of("orders", test, field);
        assert!(
            errors.len() == 1 && errors[0].contains("PIE-S2389"),
            "{test} {errors:?}"
        );
    }
    // Values of any type may equal one text.
    let (errors, _) = of("events", "extra == \"a\"", "extra");
    assert!(
        errors.len() == 1 && errors[0].contains("PIE-S2389"),
        "{errors:?}"
    );
}

#[test]
fn a_limit_with_no_order_keeps_every_row_or_is_refused() {
    admitted(&[
        (&["from orders", "select n = count()", "limit 1"], &[]),
        (&["from orders", "select o_id", "limit 0"], &[]),
        (
            &["from orders", "where o_id == 7", "select placed", "limit 1"],
            &["order_key"],
        ),
        // Rows that agree on every selected value.
        (&["from orders", "select one = 1", "limit 3"], &[]),
    ]);
    refused(&[
        (
            &["from orders", "select o_id", "limit 3"],
            "4:5 PIE-S2389",
            "No `order by` says which 3 rows `limit 3` keeps, so two runs may keep other rows; add \
             an `order by`: end it with `o_id`, or name every selected column in it",
        ),
        (
            &[
                "from orders",
                "group by c_id",
                "select n = count()",
                "limit 1",
            ],
            "PIE-S2389",
            "which row `limit 1` keeps",
        ),
    ]);
    // A relation of at most two rows has all of them in a `limit 2`, and one more in no `limit 1`.
    let two = "table two:\n    from orders\n    select o_id, placed\n    order by o_id\n    limit 2\n\n\
               query q:\n    from two\n    select placed\n    limit ";
    assert_eq!(
        checked(&format!("{two}2\n")),
        (vec![], vec!["order_key".to_owned()])
    );
    assert_eq!(checked(&format!("{two}1\n")).0.len(), 1);
}

#[test]
fn a_key_field_that_may_be_none_names_no_one_row() {
    let by_code = |test: &'static str| {
        [
            "from orders",
            test,
            "select code, placed",
            "order by code",
            "limit 3",
        ]
    };
    admitted(&[
        (&by_code("where code is not None"), &["code_key"]),
        (
            &by_code("where code is not None and c_id > 1"),
            &["code_key"],
        ),
        (&by_code("where code == \"a\" and c_id > 1"), &["code_key"]),
        (&by_code("where code > \"a\" and c_id > 1"), &["code_key"]),
        // No `==` holds for None, whatever it compares.
        (&by_code("where code == lower(code)"), &["code_key"]),
        // Nor a test of a value that is None where the field is.
        (&by_code("where lower(code) > \"a\""), &["code_key"]),
        (&by_code("where lower(code) is not None"), &["code_key"]),
        // A comparison says it of a computed key too.
        (
            &[
                "from orders",
                "let k = o_id if price > 1 else None",
                "where k > 0",
                "select placed",
                "order by k",
                "limit 3",
            ],
            &["order_key"],
        ),
        (
            &[
                "from orders",
                "let k = code if price > 1 else None",
                "where k > \"a\"",
                "select placed",
                "order by k",
                "limit 3",
            ],
            &["code_key"],
        ),
    ]);
    refused(&[
        (
            &by_code("where c_id > 1"),
            "PIE-S2389",
            "rows with None in a unique key tie: add `code is not None` to the query's `where`,",
        ),
        (
            &by_code("where code is not None or c_id > 1"),
            "PIE-S2389",
            "add `code is not None`",
        ),
        // A `coalesce` has a value where the field has none.
        (
            &by_code("where coalesce(code, \"b\") > \"a\""),
            "PIE-S2389",
            "add `code is not None`",
        ),
        // A computed one by its `let`; another has no name that a `where` can read.
        (
            &[
                "from orders",
                "let k = o_id if price > 1 else None",
                "select placed",
                "order by k",
                "limit 3",
            ],
            "PIE-S2389",
            "add `k is not None` to the query's `where`,",
        ),
        (
            &[
                "from orders",
                "select placed, k = o_id if price > 1 else None",
                "order by k",
                "limit 3",
            ],
            "PIE-S2389",
            "its rows; end it with `o_id`,",
        ),
    ]);
    // A table that selects the key passes it on, with the test that it needs.
    let read = |table: &str, test: &str, lines: &[&str]| {
        let tail = [&["from t", test][..], lines].concat();
        let lines: Vec<&str> = tail.into_iter().filter(|line| !line.is_empty()).collect();
        over(&["from orders", table], &lines)
    };
    let limited = ["select placed", "order by code", "limit 3"];
    let key = (vec![], vec!["code_key".to_owned()]);
    let shown = "select code, placed";
    assert_eq!(read(shown, "where code is not None", &limited), key);
    let number = ["select:\n        placed\n        n = lag(placed) window(order by code)"];
    assert_eq!(read(shown, "where code is not None", &number), key);
    let (errors, _) = read(shown, "", &limited);
    assert!(
        errors.len() == 1 && errors[0].contains("add `code is not None` to the query's `where`"),
        "{errors:?}"
    );
    // Beside a key that holds of every row it is one more.
    let distinct = "select distinct code, placed";
    let whole = ["select code, placed", "order by placed, code", "limit 3"];
    assert_eq!(read(distinct, "", &whole), (vec![], vec![]));
    let hidden = ["select n = 1, placed", "order by placed, code", "limit 3"];
    assert_eq!(read(distinct, "", &hidden).0, [""; 0]);
    // Each side of a JOIN may have such a key.
    let pair = over(
        &[
            "from orders",
            "inner join by_code on orders.c_id == by_code.n",
            "select a = orders.code, b = by_code.code, placed = orders.placed",
        ],
        &[
            "from t",
            "where a is not None",
            "select placed",
            "order by a, b",
            "limit 3",
        ],
    );
    assert_eq!(pair, key);
}

#[test]
fn a_window_that_numbers_or_walks_rows_takes_an_order_of_single_rows() {
    let window = |call: &str, order: &str| {
        vec![
            "from orders".to_owned(),
            format!(
                "select:\n        o_id\n        v = {call} window(partition by c_id order by {order})"
            ),
        ]
    };
    let ordered = [
        "row_number()",
        "ntile(4)",
        "lag(code)",
        "lead(code, 2)",
        "first_value(code)",
        "last_value(code)",
        "nth_value(code, 2)",
    ];
    for call in ordered {
        let by = |order| {
            let lines = window(call, order);
            query(&lines.iter().map(String::as_str).collect::<Vec<_>>())
        };
        assert_eq!(
            by("placed, o_id"),
            (vec![], vec!["order_key".to_owned()]),
            "{call}"
        );
        let (errors, _) = by("placed");
        assert!(
            errors.len() == 1 && errors[0].contains("5:13 PIE-S2389"),
            "{call} {errors:?}"
        );
    }
    for call in [
        "rank()",
        "dense_rank()",
        "percent_rank()",
        "cume_dist()",
        "sum(c_id)",
    ] {
        let lines = window(call, "placed");
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(query(&lines), (vec![], vec![]), "{call}");
    }
    let frame = |frame: &str, order: &str| {
        query(&[
            "from orders",
            &format!(
                "select:\n        o_id\n        v = sum(c_id) window(order by {order} {frame})"
            ),
        ])
    };
    // The rows that tie have one frame, so they get one value where they agree on what it picks.
    for picked in [
        "first_value(placed) window(order by placed)",
        "last_value(placed) window(order by placed desc)",
        "nth_value(placed, 2) window(partition by c_id order by placed groups between 1 preceding and current row)",
        "first_value(c_id) window(partition by c_id order by placed)",
        "last_value(placed) window(order by placed rows between unbounded preceding and unbounded following)",
    ] {
        let select = format!("select:\n        o_id\n        v = {picked}");
        assert_eq!(
            query(&["from orders", &select]),
            (vec![], vec![]),
            "{picked}"
        );
    }
    let ends = [
        (
            "first_value(placed) window(order by placed rows 1 preceding)",
            "end it with `o_id`, or",
        ),
        (
            "first_value(code) window(order by placed range between 1 preceding and current row)",
            "a `range` frame with an offset takes one key: use a `rows` frame, and end it with `o_id`",
        ),
    ];
    for (picked, text) in ends {
        let select = format!("select:\n        o_id\n        v = {picked}");
        refused(&[(&["from orders", &select], "PIE-S2389", text)]);
    }
    refused(&[(
        &[
            "from orders",
            "select:\n        o_id\n        n = count() window(rows 1 preceding)",
        ],
        "PIE-S2389",
        "No `order by` says in which order `count` takes its rows, so two runs may give other \
         values; add an `order by`: end it with `o_id`, or name every column",
    )]);
    let running = "rows between unbounded preceding and current row";
    assert_eq!(
        frame(running, "o_id"),
        (vec![], vec!["order_key".to_owned()])
    );
    let (errors, _) = frame(running, "placed");
    assert!(
        errors[0].contains(
            "Rows that tie on `order by placed` can change the values of `sum`: the order ends in \
             no unique key of its rows; end it with `o_id`, use a `range` frame, which takes the \
             rows that tie together, or order by every column that the query reads"
        ),
        "{errors:?}"
    );
    for whole in [
        "range between unbounded preceding and current row",
        "groups between 1 preceding and current row",
        "rows between unbounded preceding and unbounded following",
    ] {
        assert_eq!(frame(whole, "placed"), (vec![], vec![]), "{whole}");
    }
}

#[test]
fn rows_that_tie_in_a_window_may_agree_on_all_that_the_query_reads() {
    admitted(&[
        // The first row of each group of equal rows.
        (
            &[
                "from orders",
                "select:\n        c_id\n        rn = row_number() window(partition by c_id order by c_id)",
                "qualify rn == 1",
            ],
            &[],
        ),
        // One frame of the rows that tie has one total, whatever each of them adds.
        (
            &[
                "from orders",
                "select:\n        placed\n        n = sum(c_id) window(order by placed)",
                "order by placed",
                "limit 3",
            ],
            &[],
        ),
        (
            &[
                "from orders",
                "select:\n        placed\n        r = rank() window(order by placed)",
                "order by placed",
                "limit 3",
            ],
            &[],
        ),
        // The rows that tie have one rank.
        (
            &[
                "from orders",
                "select:\n        n = rank() window(order by placed)",
            ],
            &[],
        ),
    ]);
    refused(&[
        // Each row leaves itself out.
        (
            &[
                "from orders",
                "select:\n        placed\n        n = sum(c_id) window(order by placed groups between unbounded preceding and current row exclude current row)",
                "order by placed",
                "limit 3",
            ],
            "PIE-S2389",
            "Rows that tie on `order by placed` can change which 3 rows",
        ),
        (
            &[
                "from orders",
                "select:\n        placed\n        n = sum(c_id) window(order by c_id)",
                "order by placed",
                "limit 3",
            ],
            "PIE-S2389",
            "Rows that tie on `order by placed` can change which 3 rows",
        ),
        (
            &[
                "from orders",
                "select:\n        placed\n        rn = row_number() window(order by c_id + 1)",
            ],
            "PIE-S2389",
            "Rows that tie on its `order by` can change the values of `row_number`: the order ends in \
             no unique key of its rows; end it with `o_id`,",
        ),
        // The column that holds this key below the window is named `value`, as wide as the key.
        (
            &[
                "from lines",
                "inner join orders on lines.o_id == orders.o_id",
                "select qty, rn = 1 + row_number() window(order by -line)",
            ],
            "PIE-S2389",
            "Rows that tie on its `order by` can change the values of `row_number`",
        ),
        (
            &[
                "from orders",
                "select:\n        placed\n        rn = row_number() window(partition by c_id order by c_id)",
            ],
            "PIE-S2389",
            "within a partition; end it with `o_id`, use `rank()` to give the rows that tie one \
             number, or order by every column that the query reads",
        ),
    ]);
    // Each of two windows may take the rows that tie in another order, whatever they agree on, but
    // a database sorts once where all write one order.
    let equal = ["from lines", "where qty == line", "select qty, line"];
    let two = |lines: &[&str]| {
        let (errors, _) = over(&equal, lines);
        assert_eq!(errors.len(), 2, "{errors:?}");
        for error in errors {
            assert!(
                error.ends_with(
                    "; every column that the query reads is not enough, as each of its tied \
                     windows may take those rows in its own order"
                ),
                "{error}"
            );
        }
    };
    two(&[
        "from orders",
        "select:",
        "    c_id",
        "    a = row_number() window(order by c_id)",
        "    b = row_number() window(order by c_id desc)",
    ]);
    for (first, second) in [
        ("order by qty", "order by qty desc"),
        ("order by qty", "order by qty nulls first"),
        ("partition by qty order by qty", "order by qty"),
        ("order by qty", "order by qty, qty + 1"),
        // A project's SQL writes each of these keys in a column of its own.
        ("order by qty", "order by same"),
        (
            "partition by same order by qty",
            "partition by qty order by qty",
        ),
        ("order by qty + 1, qty", "order by qty + 1, qty"),
    ] {
        let first = format!("    a = row_number() window({first})");
        let second = format!("    b = lag(line) window({second})");
        two(&[
            "from t",
            "let same = qty",
            "select:",
            "    qty",
            &first,
            &second,
        ]);
    }
    // One with no ties sorts the rows between two that tie.
    let between = "    c = rank() window(order by qty desc)";
    let (first, second) = (
        "    a = row_number() window(order by qty)",
        "    b = lag(line) window(order by qty)",
    );
    two(&["from t", "select:", "    qty", first, between, second]);
    assert_eq!(
        over(&equal, &["from t", "select:", "    qty", first, between]).0,
        [""; 0]
    );
    for lines in [
        &[
            "from t",
            "select:",
            "    qty",
            "    a = row_number() window(order by qty)",
            "    b = lag(line) window(order by t.qty asc)",
            "    c = sum(line) window(order by qty rows between 1 preceding and current row)",
        ][..],
        &[
            "from t",
            "let w = window(partition by line order by qty)",
            "select:",
            "    qty",
            "    a = row_number() window w",
            "    b = lag(line) window w",
            "    c = ntile(2) window(partition by t.line order by qty)",
        ],
        &[
            "from t",
            "let same = qty + 1",
            "select:",
            "    qty",
            "    a = row_number() window(order by qty, same)",
            "    b = lag(line) window(order by qty, same)",
        ],
    ] {
        assert_eq!(over(&equal, lines).0, [""; 0], "{lines:?}");
    }
    // The third window has another order, so no order of the first two is enough.
    let (errors, _) = over(
        &equal,
        &[
            "from t",
            "select:",
            "    a = row_number() window(order by qty)",
            "    b = lag(line) window(order by qty)",
            "    c = lead(line) window(order by line)",
        ],
    );
    assert_eq!(errors.len(), 3, "{errors:?}");
    // A `limit` that ties keeps other numbers of the rows that a window numbered.
    refused(&[(
        &[
            "from orders",
            "select:\n        c_id\n        n = row_number() window(order by c_id)",
            "order by c_id",
            "limit 3",
        ],
        "PIE-S2389",
        "Rows that tie on `order by c_id` can change which 3 rows",
    )]);
}

#[test]
fn a_row_number_names_one_row_of_its_partition() {
    let ranked = "table ranked:\n    from orders\n    select:\n        o_id\n        c_id\n        placed\n        \
                  rn = row_number() window(partition by c_id order by placed, o_id)\n\n";
    for (body, keys) in [
        // One row for each customer, and one for each number of a customer.
        (
            "where rn == 1\n    select c_id, placed\n    order by c_id",
            1,
        ),
        ("select c_id, placed\n    order by rn, c_id", 1),
    ] {
        let (errors, found) = checked(&format!(
            "{ranked}query q:\n    from ranked\n    {body}\n    limit 3\n"
        ));
        assert_eq!((errors.len(), found.len()), (0, keys), "{body} {errors:?}");
    }
    let numbered = |tail: &[&str]| {
        let select = "select:\n        c_id\n        code\n        rn = row_number() window(partition by c_id order by o_id)";
        query(&[&["from orders", select], tail].concat())
    };
    let by = |test| numbered(&[test, "order by c_id", "limit 3"]);
    assert_eq!(by("qualify rn == 1").0, [""; 0]);
    for (errors, _) in [
        by("qualify rn == orders.c_id"),
        by("qualify rn <= 2"),
        // The number alone is one of each partition.
        numbered(&["order by rn", "limit 3"]),
    ] {
        assert!(
            errors.len() == 1 && errors[0].contains("which 3 rows"),
            "{errors:?}"
        );
    }
    let (errors, _) = checked(&format!(
        "{ranked}query q:\n    from ranked\n    where rn <= 2\n    select c_id, placed\n    order by c_id\n    limit 3\n"
    ));
    assert!(errors[0].contains("end it with"), "{errors:?}");
}

#[test]
fn a_join_row_is_named_by_the_keys_of_the_inputs_that_it_multiplies() {
    let joined = "from lines\n    inner join orders on lines.o_id == orders.o_id\n    \
                  left join customers on orders.c_id == customers.c_id";
    let select = "select id = lines.o_id, name = customers.name, qty = lines.qty";
    let by = |order: &str| query(&[joined, select, &format!("order by {order}"), "limit 3"]);
    // `==` of an inner join makes either side name the row of the other.
    for order in ["lines.o_id, lines.line", "orders.o_id, lines.line"] {
        let (errors, keys) = by(order);
        assert_eq!(errors, [""; 0], "{order}");
        assert!(keys.contains(&"line_key".to_owned()), "{order} {keys:?}");
    }
    // A key of the one side does not name the rows of the many side.
    for order in ["lines.o_id", "customers.c_id, lines.line"] {
        assert_eq!(by(order).0.len(), 1, "{order}");
    }

    // A `left join` whose condition reads another field matches some rows of a customer only.
    let left = |on: &str, order: &str| {
        query(&[
            &format!("from orders\n    left join customers on {on}"),
            "select c_id = orders.c_id, name = customers.name",
            &format!("order by {order}"),
            "limit 3",
        ])
    };
    let equal = "orders.c_id == customers.c_id";
    assert_eq!(left(equal, "orders.c_id").1, ["customer_key"]);
    let some = format!("{equal} and orders.o_id > 5");
    assert_eq!(left(&some, "orders.c_id").0.len(), 1);
    assert_eq!(left(&some, "orders.c_id, orders.o_id").0, [""; 0]);
    // The rows with no match have no customer: they tie on it.
    assert_eq!(left(equal, "customers.c_id").0.len(), 1);

    // An input that only selects rows multiplies none.
    let semi = [
        "from orders",
        "where any(lines.o_id == orders.o_id for lines in lines)",
        "select placed",
        "order by o_id",
        "limit 3",
    ];
    assert_eq!(query(&semi).0, [""; 0]);
}

/// A query of JOIN rows: what it joins, what it selects, and its order.
fn joined(joins: &[&str], select: &str, order: &str) -> (Vec<String>, Vec<String>) {
    let select = format!("select v = {select}");
    let order = format!("order by {order}");
    let mut lines = joins.to_vec();
    lines.push(&select);
    if order != "order by " {
        lines.push(&order);
    }
    lines.push("limit 3");
    query(&lines)
}

#[test]
fn a_name_in_a_join_or_a_let_is_the_field_that_it_reads() {
    // One row of `newest`, so `line` ends the key of its lines: each JOIN reads `o_id` as the
    // field of the inputs up to it.
    let newest = ["from newest", "inner join lines on last == o_id"];
    assert_eq!(
        joined(&newest, "qty", "line"),
        (vec![], vec!["line_key".to_owned()])
    );
    let three = [
        "from lines",
        "inner join newest on last == o_id",
        "inner join orders on qty == orders.o_id",
        "left join customers on orders.c_id == customers.c_id",
    ];
    let (errors, keys) = joined(&three, "customers.name", "line");
    assert_eq!((errors, keys.len()), (vec![], 3));
    // Where the inputs so far have two of them the name itself is the error.
    let (errors, _) = joined(
        &["from lines", "inner join orders on o_id == orders.o_id"],
        "qty",
        "line",
    );
    assert!(
        errors.len() == 1 && errors[0].contains("PIE-S2335 JOIN ON reference is ambiguous: o_id"),
        "{errors:?}"
    );
    // A message names a field as that order can: `c_id` alone is one of both inputs.
    let both = "inner join customers on orders.c_id == customers.c_id";
    let (errors, _) = query(&[
        "from lines",
        "inner join orders on lines.o_id == orders.o_id",
        "select lines.o_id, qty",
        "order by qty",
        "limit 3",
    ]);
    assert!(errors[0].contains("end it with `lines.o_id"), "{errors:?}");
    let (errors, _) = query(&[
        "from orders",
        both,
        "select key = orders.o_id, placed",
        "order by placed",
        "limit 3",
    ]);
    assert!(errors[0].contains("end it with `key`,"), "{errors:?}");
    // A bare name that the condition reads beside the key counts as one with its prefix.
    let on = "left join customers on orders.c_id == customers.c_id and placed > \"2024-01-01\"";
    let placed = |order: &str| joined(&["from orders", on], "customers.name", order).0;
    assert_eq!(placed("orders.c_id").len(), 1);
    assert_eq!(placed("orders.c_id, placed"), [""; 0]);

    // A `let` that names a field orders as the field does, of one input and of a JOIN.
    let named = |source: &[&str], key: &str| {
        let key = format!("let v = {key}");
        let tail = |order: &[&str]| {
            query(
                &[
                    source,
                    &[key.as_str(), "select n = 1, placed"],
                    order,
                    &["limit 3"],
                ]
                .concat(),
            )
            .0
        };
        assert_eq!(tail(&["order by v"]), [""; 0], "{key}");
        let number = "select:\n        placed\n        n = lag(placed) window(order by v)";
        assert_eq!(
            query(&[source, &[&key, number]].concat()).0,
            [""; 0],
            "{key}"
        );
    };
    named(&["from orders"], "o_id");
    named(&["from orders"], "orders.o_id");
    let join = "inner join customers on orders.c_id == customers.c_id";
    named(&["from orders", join], "o_id");
    named(&["from orders", join], "orders.o_id");
    // Not the value that an expression makes of it: `o_id % 2` has ties.
    let (errors, _) = query(&[
        "from orders",
        "let v = o_id % 2",
        "select placed",
        "order by v",
        "limit 3",
    ]);
    assert!(errors[0].contains("end it with `o_id`,"), "{errors:?}");
}

#[test]
fn a_row_that_a_join_leaves_out_ties_with_the_others_that_lack_it() {
    let right = "right join customers on orders.c_id == customers.c_id";
    let full = "full join orders on customers.region == orders.code";
    let codes = "left join by_code on by_code.n > orders.c_id";
    for (joins, select, order) in [
        // The customers with no order have None in each field of `orders`.
        (&["from orders", right][..], "customers.name", "orders.o_id"),
        (&["from orders", right], "customers.name", "orders.c_id"),
        (&["from customers", full], "orders.placed", "orders.code"),
        // The customers with no order are no match of an order that is missing.
        (
            &[
                "from orders",
                "full join customers on orders.c_id == customers.c_id",
            ],
            "customers.name",
            "orders.o_id",
        ),
        // None is one group of `by_code`, and also a row that meets none.
        (&["from orders", codes], "by_code.n", "by_code.code"),
        // A customer meets many orders, and one that the test leaves out meets none.
        (
            &[
                "from customers",
                "right join orders on customers.c_id == orders.c_id and orders.o_id > 3",
            ],
            "customers.name",
            "orders.c_id",
        ),
        // A Float beside an Int is no key of it.
        (
            &[
                "from orders",
                "inner join customers on orders.price == customers.c_id",
            ],
            "customers.name",
            "orders.o_id",
        ),
    ] {
        let (errors, _) = joined(joins, select, order);
        assert!(
            errors.len() == 1 && errors[0].contains("PIE-S2389"),
            "{joins:?} {order} {errors:?}"
        );
    }
    for (joins, select, order) in [
        (
            &["from orders", right][..],
            "customers.name",
            "customers.c_id, orders.o_id",
        ),
        (
            &["from customers", full],
            "orders.placed",
            "orders.o_id, customers.c_id",
        ),
        (
            &["from orders", codes],
            "by_code.n",
            "orders.o_id, by_code.n, by_code.code",
        ),
    ] {
        assert_eq!(joined(joins, select, order).0, [""; 0], "{joins:?} {order}");
    }
}

#[test]
fn an_input_of_one_row_is_in_some_join_rows_only() {
    let refused = |joins: &[&str], order: &str| {
        let (errors, _) = joined(joins, "newest.last", order);
        assert!(
            errors.len() == 1 && errors[0].contains("PIE-S2389"),
            "{joins:?} {order} {errors:?}"
        );
    };
    let admitted = |joins: &[&str], order: &str| {
        assert_eq!(
            joined(joins, "newest.last", order).0,
            [""; 0],
            "{joins:?} {order}"
        );
    };
    let equal = "left join newest on orders.o_id == newest.last";
    let any = "left join newest on newest.last > 0";
    let none = "left join newest on orders.code is None";
    let right = "right join customers on orders.c_id == customers.c_id";
    // Alone in its JOIN the row is there or not by what the condition reads.
    refused(&["from orders", equal], "");
    admitted(&["from orders", equal], "orders.o_id");
    admitted(&["from orders", any], "");
    admitted(&["from orders", none], "orders.code");
    // A later JOIN adds customers without an order, and so without the row.
    refused(&["from orders", equal, right], "customers.c_id");
    refused(&["from orders", any, right], "customers.c_id");
    refused(&["from orders", none, right], "customers.c_id, orders.code");
    admitted(
        &["from orders", equal, right],
        "customers.c_id, orders.o_id",
    );
    let numbered = query(&[
        "from orders",
        equal,
        right,
        "select:",
        "    last = newest.last",
        "    n = row_number() window(partition by customers.c_id order by customers.name)",
    ]);
    assert_eq!(numbered.0.len(), 1, "{numbered:?}");
    // A `full join` gives the row to those that it meets, or a JOIN row of its own.
    let lines = "full join lines on newest.last == lines.qty";
    refused(&["from newest", lines], "");
    refused(&["from newest", lines], "lines.qty");
    admitted(&["from newest", lines], "lines.qty, lines.o_id, lines.line");
    let after = "full join newest on newest.last == orders.c_id";
    refused(&["from orders", after], "orders.c_id");
    admitted(&["from orders", after], "orders.o_id");
    refused(&["from orders", after, right], "customers.c_id");
    refused(&["from orders", after, right], "orders.o_id");
    let least = "full join by_code on newest.last == by_code.n";
    let met = "right join customers on customers.region == \"a\"";
    refused(&["from newest", least, met], "customers.c_id");
}

#[test]
fn an_asof_join_adds_one_row_at_most_to_each_earlier_one() {
    let rated = |kind: &str, order: &str| {
        joined(
            &[
                "from orders",
                &format!(
                    "asof {kind} join rates on orders.c_id == rates.c_id and orders.placed >= \
                     rates.since"
                ),
            ],
            "rates.percent",
            order,
        )
    };
    for kind in ["left", "inner"] {
        // Those of one customer and day meet one rate.
        for order in ["orders.o_id", "orders.placed, orders.c_id"] {
            assert_eq!(rated(kind, order).0, [""; 0], "{kind} {order}");
        }
        for order in ["", "orders.placed"] {
            assert_eq!(rated(kind, order).0.len(), 1, "{kind} {order}");
        }
    }
}

#[test]
fn a_value_that_the_others_of_a_table_compute_takes_no_place_in_an_order() {
    let table = [
        "from orders",
        "where price == 1.5",
        "select:",
        "    c_id",
        "    price",
        "    source = \"web\"",
        "    twice = c_id * 2",
        "    place = rank() window(order by c_id)",
        "    walked = row_number() window(order by o_id)",
    ];
    let by = |select: &str, order: &str| {
        let order = format!("order by {order}");
        over(&table, &["from t", select, &order, "limit 3"]).0
    };
    assert_eq!(
        by("select c_id, price, source, twice, place", "c_id"),
        [""; 0]
    );
    assert_eq!(by("select twice, c_id", "twice").len(), 1);
    assert_eq!(by("select c_id, walked", "c_id").len(), 1);
    // A row without a match has none of them.
    let left = |select: &str, order: &str| {
        let order = format!("order by {order}");
        over(
            &[
                "from customers",
                "select region, known = region is not None, one = 1",
            ],
            &[
                "from orders",
                "left join t on t.region == orders.code",
                select,
                &order,
                "limit 3",
            ],
        )
        .0
    };
    assert_eq!(left("select v = t.known", "t.region").len(), 1);
    assert_eq!(left("select v = t.one", "orders.price").len(), 1);
}

#[test]
fn an_order_over_groups_ends_in_their_keys() {
    let by_week = |keys: &str, select: &str, order: &str| {
        query(&[
            "from orders",
            "let week = date_trunc(\"week\", placed)",
            &format!("group by {keys}"),
            &format!("select {select}, n = count()"),
            &format!("order by {order}"),
            "limit 3",
        ])
        .0
    };
    assert_eq!(by_week("week", "week", "week"), [""; 0]);
    assert_eq!(by_week("week", "w = week", "w"), [""; 0]);
    assert_eq!(by_week("week, c_id", "week, c_id", "c_id, week"), [""; 0]);
    // The order reads what the query selects, so the text names the key that it must select too.
    for (keys, select, text) in [
        (
            "week, c_id",
            "week",
            "end it with the group keys `week, c_id`, which the query must select,",
        ),
        ("week, c_id", "week, c_id", "end it with `week, c_id`,"),
        // `o_id` names one group alone.
        (
            "week, o_id",
            "week",
            "end it with the group key `o_id`, which the query must select,",
        ),
    ] {
        let errors = by_week(keys, select, "n");
        assert!(errors.len() == 1 && errors[0].contains(text), "{errors:?}");
    }
    let (errors, _) = query(&[
        "from orders",
        "group by c_id",
        "select:\n        n = count()\n        most = max(price)\n        r = row_number() window(order by n)",
    ]);
    assert!(
        errors.len() == 1 && errors[0].contains("end it with the group key `c_id`, which"),
        "{errors:?}"
    );
}

#[test]
fn a_message_lists_a_few_of_many_names() {
    let names = |count: usize| (0..count).map(|at| format!("f{at}")).collect::<Vec<_>>();
    let wide = |count: usize| {
        let fields = names(count).join(": Int\n    ");
        let keys = names(count).join(", ");
        checked(&format!(
            "shape Wide:\n    {fields}: Int\n    wide_key = unique({keys})\n\nsource wide: Wide = \
             postgres.table(\"wide\")\n\nquery q:\n    from wide\n    select f1, f2\n    order by \
             f0\n    limit 3\n\nquery r:\n    from wide\n    select:\n        f1\n        n = \
             row_number() window(order by {keys}, f1 + 1)\n\nquery s:\n    from wide\n    select f1\n    order \
             by {keys}\n    limit 3\n"
        ))
        .0
    };
    let [eight] = &wide(9)[..] else {
        panic!("one error")
    };
    assert!(
        eight.contains("end it with `f1, f2, f3, f4, f5, f6, f7, f8`, keep"),
        "{eight}"
    );
    let [many] = &wide(300)[..] else {
        panic!("one error")
    };
    assert!(
        many.contains("end it with `f1, f2, f3, f4, f5, f6, f7, f8` and 291 more fields, keep"),
        "{many}"
    );
}

#[test]
fn a_string_agg_takes_an_order_of_its_values_or_of_single_rows() {
    let text = |value: &str, order: &str| {
        query(&[
            "from orders",
            "group by c_id",
            &format!("select c_id, codes = string_agg({value}, \",\", order by {order})"),
        ])
    };
    assert_eq!(text("code", "code"), (vec![], vec![]));
    assert_eq!(
        text("code", "placed, o_id"),
        (vec![], vec!["order_key".to_owned()])
    );
    let (errors, _) = text("code", "placed");
    assert!(
        errors.len() == 1
            && errors[0].contains(
                "PIE-S2104 Rows that tie on `order by placed` can change the text that \
                 `string_agg` returns: the order ends in no unique key of its rows; end it with \
                 `o_id`, or order by the value itself"
            ),
        "{errors:?}"
    );
}

#[test]
fn a_relation_with_another_error_has_no_tie_error() {
    let (errors, _) = checked(
        "table broken:\n    from orders\n    select o_id, missing\n    order by placed\n    limit 3\n\n\
         query q:\n    from broken\n    select o_id\n    limit 3\n",
    );
    assert!(
        errors.iter().all(|error| !error.contains("PIE-S2389")) && !errors.is_empty(),
        "{errors:?}"
    );
}

#[test]
fn a_check_block_has_the_same_rule() {
    let numbered = |order: &str| {
        checked(&format!(
            "check one_each:\n    from orders\n    where c_id > 0\n    select:\n        o_id\n        \
             rn = row_number() window(partition by c_id order by {order})\n    ensure rn == 1\n"
        ))
        .0
    };
    assert_eq!(numbered("placed, o_id"), [""; 0]);
    let errors = numbered("placed");
    assert!(
        errors.len() == 1 && errors[0].contains("6:14 PIE-S2389"),
        "{errors:?}"
    );
}

#[test]
fn a_running_extreme_of_a_value_that_the_ties_share_takes_any_order() {
    let window = |call: &str, over: &str| {
        query(&[
            "from orders",
            &format!("select:\n        o_id\n        v = {call} window({over})"),
        ])
    };
    for (call, over) in [
        (
            "min(placed)",
            "order by placed desc rows unbounded preceding",
        ),
        (
            "max(price)",
            "partition by c_id order by placed, price rows between current row and unbounded following",
        ),
        // The rows that tie share what is computed of their keys, and the keys of the partition.
        (
            "max(c_id)",
            "partition by c_id order by placed rows between unbounded preceding and current row",
        ),
        // In the order of its argument the extreme is one end of the frame, here the row itself
        // or an end of the partition: the other end may count rows.
        ("max(placed)", "order by placed rows 1 preceding"),
        (
            "max(placed)",
            "order by placed, price rows between 2 preceding and unbounded following",
        ),
        (
            "min(placed)",
            "order by placed desc rows between 2 preceding and current row exclude ties",
        ),
        // All rows before the tie, or after it, whatever is computed of them.
        (
            "sum(price)",
            "order by placed rows unbounded preceding exclude group",
        ),
        (
            "min(price)",
            "order by placed rows between current row and unbounded following exclude group",
        ),
    ] {
        assert_eq!(window(call, over), (vec![], vec![]), "{call} {over}");
    }
    for (call, over) in [
        // The first of two rows that tie reads none of the tie, or the last more than it.
        (
            "min(placed)",
            "order by placed rows between unbounded preceding and 1 preceding",
        ),
        (
            "max(placed)",
            "order by placed rows between unbounded preceding and 1 following",
        ),
        ("min(placed)", "order by placed rows 1 preceding"),
        ("max(price)", "order by placed, price rows 1 preceding"),
        (
            "max(placed)",
            "order by placed rows 1 preceding exclude group",
        ),
        (
            "min(placed)",
            "order by placed rows between unbounded preceding and current row exclude current row",
        ),
        // The rows that tie differ in the value, or each adds its own.
        ("min(price)", "order by placed rows unbounded preceding"),
        ("count(placed)", "order by placed rows unbounded preceding"),
    ] {
        let (errors, _) = window(call, over);
        assert!(
            errors.len() == 1 && errors[0].contains("PIE-S2389 Rows that tie on `order by placed"),
            "{call} {over}\n{errors:#?}"
        );
    }
    // None, at one end of the order, is no extreme: the frame then has another at that end.
    let or_none = |call: &str, order: &str| {
        query(&[
            "from orders",
            "let c = customers",
            "left join c on c.c_id == orders.c_id",
            &format!("select:\n        o_id\n        v = {call} window(order by {order})"),
        ])
    };
    for (call, order) in [
        (
            "min(c.c_id)",
            "c.c_id rows between unbounded preceding and 1 following",
        ),
        ("max(c.c_id)", "c.c_id nulls first rows 1 preceding"),
    ] {
        assert_eq!(or_none(call, order), (vec![], vec![]), "{call} {order}");
        let other = if order.contains("nulls first") {
            order.replace("nulls first ", "")
        } else {
            order.replace(" rows", " nulls first rows")
        };
        let (errors, _) = or_none(call, &other);
        assert!(
            errors.len() == 1 && errors[0].contains("PIE-S2389 Rows that tie"),
            "{call} {other}\n{errors:#?}"
        );
    }
}

#[test]
fn every_walk_ends_where_a_let_reads_itself() {
    let lets: [&[&str]; 11] = [
        &["o_id = o_id + 1"],
        &["o_id = o_id"],
        &["x = -x"],
        &["x = Float(+x)"],
        &["x = x if c_id > 1 else None"],
        &["x = None if x is None else (x if x > 1 else x)"],
        &["x = y + 1", "y = x + 1"],
        &[
            "x = y if c_id > 1 else z",
            "y = coalesce(x, z)",
            "z = x if y > z else y",
        ],
        &["x = y", "y = x"],
        &["x = c_id + x", "y = x * 2"],
        &["x = sum(x)"],
    ];
    let uses = [
        "group by {x}\n    select {x}, n = count(), m = sum({x})",
        "group by c_id\n    select c_id, n = max({x} if {x} > 1 else None), {x} = min({x})",
        "where {x} == 1 and {x} is not None\n    select o_id, {x}\n    order by {x}\n    limit 3",
        "select o_id, r = row_number() window(partition by {x} order by {x}), {x}\n    qualify r == {x}",
        "select o_id, s = sum({x}) window(order by {x} rows unbounded preceding), low = min({x}) window(order by {x} rows unbounded preceding)",
        "select a = sum({x} if {x} is not None else {x}), b = string_agg(code, \",\", order by {x})",
        "select distinct {x}\n    order by {x}\n    limit 3",
        "where c_id == {x}\n    group by c_id\n    select c_id, n = sum(o_id)\n    having n == {x}",
    ];
    let joins = [
        "",
        "    let c = customers\n    left join c on c.c_id == orders.c_id\n",
        "    let l = lines\n    left join l on l.o_id == orders.o_id\n",
    ];
    let (done, ended) = std::sync::mpsc::channel();
    let walks = std::thread::spawn(move || {
        for join in joins {
            for bindings in lets {
                for usage in uses {
                    let (name, _) = bindings[0].split_once(' ').expect("a name");
                    let usage = usage.replace("{x}", name);
                    let bound: String = (bindings.iter())
                        .map(|binding| format!("    let {binding}\n"))
                        .collect();
                    let body = format!("    from orders\n{join}{bound}    {usage}\n");
                    // Also where another relation reads the outputs, and joins them.
                    let text = format!(
                        "table t:\n{body}\nquery q:\n    from t\n    let u = t\n    \
                         inner join u on u.{name} == t.{name}\n    let {name} = {name}\n    \
                         group by {name}\n    select {name}, n = sum({name})\n"
                    );
                    done.send((text.clone(), None)).expect("a reader");
                    let (errors, _) = checked(&text);
                    done.send((text, Some(errors))).expect("a reader");
                }
            }
        }
    });
    let mut last = String::new();
    loop {
        match ended.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok((text, None)) => last = text,
            // The analysis reached the lets of both relations.
            Ok((text, Some(errors))) => {
                let found = |code| errors.iter().filter(|error| error.contains(code)).count();
                assert!(found("PIE-S2330") >= 2, "{text}\n{errors:#?}");
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("no end of\n{last}"),
        }
    }
    walks.join().expect("every program was checked");
}
