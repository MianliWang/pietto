//! Data rules (Q16a): the rule catalog of a file, the coverage form of a check, and what the
//! analysis of a check block refuses.

use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::data_rules::{
    CheckForm, RuleKind, check_diagnostics, data_rules, hidden_queries, relation_names,
};
use pietto_syntax::parser_api::parse_source;

/// A source, its shape, its fields, its key and the key's fields.
type Source = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static [&'static str],
);

/// A rule of the catalog: its kind, name, form and fields.
type Rule = (RuleKind, String, Option<CheckForm>, Vec<String>);

/// The TPC-H model as one file: each source's fields and its key.
const TPCH: &[Source] = &[
    (
        "region",
        "Region",
        &["r_regionkey", "r_name", "r_comment"],
        "region_key",
        &["r_regionkey"],
    ),
    (
        "nation",
        "Nation",
        &["n_nationkey", "n_name", "n_regionkey", "n_comment"],
        "nation_key",
        &["n_nationkey"],
    ),
    (
        "part",
        "Part",
        &[
            "p_partkey",
            "p_name",
            "p_mfgr",
            "p_brand",
            "p_type",
            "p_size",
            "p_container",
            "p_retailprice",
            "p_comment",
        ],
        "part_key",
        &["p_partkey"],
    ),
    (
        "supplier",
        "Supplier",
        &[
            "s_suppkey",
            "s_name",
            "s_address",
            "s_nationkey",
            "s_phone",
            "s_acctbal",
            "s_comment",
        ],
        "supplier_key",
        &["s_suppkey"],
    ),
    (
        "partsupp",
        "Partsupp",
        &[
            "ps_partkey",
            "ps_suppkey",
            "ps_availqty",
            "ps_supplycost",
            "ps_comment",
        ],
        "partsupp_key",
        &["ps_partkey", "ps_suppkey"],
    ),
    (
        "customer",
        "Customer",
        &[
            "c_custkey",
            "c_name",
            "c_address",
            "c_nationkey",
            "c_phone",
            "c_acctbal",
            "c_mktsegment",
            "c_comment",
        ],
        "customer_key",
        &["c_custkey"],
    ),
    (
        "orders",
        "Order",
        &[
            "o_orderkey",
            "o_custkey",
            "o_orderstatus",
            "o_totalprice",
            "o_orderdate",
            "o_orderpriority",
            "o_clerk",
            "o_shippriority",
            "o_comment",
        ],
        "orders_key",
        &["o_orderkey"],
    ),
    (
        "lineitem",
        "Lineitem",
        &[
            "l_orderkey",
            "l_partkey",
            "l_suppkey",
            "l_linenumber",
            "l_quantity",
            "l_extendedprice",
            "l_discount",
            "l_tax",
            "l_returnflag",
            "l_linestatus",
            "l_shipdate",
            "l_commitdate",
            "l_receiptdate",
            "l_shipinstruct",
            "l_shipmode",
            "l_comment",
        ],
        "lineitem_key",
        &["l_orderkey", "l_linenumber"],
    ),
];

/// A field's type in the model, by its name's suffix.
fn field_type(field: &str) -> &'static str {
    let suffix = field.split_once('_').map_or(field, |(_, suffix)| suffix);
    if suffix.ends_with("key")
        || ["size", "availqty", "linenumber", "shippriority"].contains(&suffix)
    {
        "Int"
    } else if [
        "retailprice",
        "acctbal",
        "supplycost",
        "totalprice",
        "quantity",
        "extendedprice",
        "discount",
        "tax",
    ]
    .contains(&suffix)
    {
        "Float"
    } else if suffix.ends_with("date") {
        "Date"
    } else {
        "Text"
    }
}

fn tpch_model() -> String {
    let mut text = String::new();
    for (source, shape, fields, key, key_fields) in TPCH {
        text.push_str(&format!("shape {shape}:\n"));
        for field in *fields {
            text.push_str(&format!("    {field}: {}\n", field_type(field)));
        }
        text.push_str(&format!(
            "    {key} = unique({})\n\n",
            key_fields.join(", ")
        ));
        text.push_str(&format!(
            "source {source}: {shape} = postgres.table(\"{source}\")\n\n"
        ));
    }
    text.push_str(
        "\
relationship LineOrder(l: Lineitem, o: Order):
    l.l_orderkey == o.o_orderkey

check lines_have_orders:
    from lineitem
    ensure any(LineOrder(lineitem, o) for o in orders)

check one_row_per_order:
    from orders
    group by o_orderkey
    ensure count() == 1

check positive_net:
    from lineitem
    let net = l_extendedprice * (1 - l_discount)
    where l_returnflag != \"R\"
    ensure net > 0
",
    );
    text
}

/// The source's rule catalog, as `(kind, name, form)`, after a check without errors.
fn catalog(source: &str) -> Vec<Rule> {
    let parsed = parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let result = analyze(&mut ast, script, None);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let analysed = result.script.expect("an analysed script");
    data_rules(&ast, analysed, &result.model, script)
        .into_iter()
        .map(|rule| (rule.kind, rule.name, rule.form, rule.fields))
        .collect()
}

/// The `(code, line, column)` of each diagnostic `pietto check` reports for `source`.
fn refusals(source: &str) -> Vec<(String, i64, i64)> {
    let parsed = parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let result = analyze(&mut ast, parsed.ast.expect("a script"), None);
    result
        .diagnostics
        .iter()
        .map(|d| (d.code.clone(), d.location.line, d.location.column))
        .collect()
}

#[test]
fn tpch_rule_catalog_lists_each_sources_rules_then_the_checks() {
    let rules = catalog(&tpch_model());
    let mut expected: Vec<(RuleKind, String)> = Vec::new();
    for (source, _, fields, key, _) in TPCH {
        for field in *fields {
            expected.push((RuleKind::NotNull, format!("{source}.{field}.not_null")));
        }
        expected.push((RuleKind::Unique, format!("{source}.{key}")));
    }
    for check in ["lines_have_orders", "one_row_per_order", "positive_net"] {
        expected.push((RuleKind::Check, check.to_owned()));
    }
    let names: Vec<(RuleKind, String)> = rules
        .iter()
        .map(|(kind, name, ..)| (*kind, name.clone()))
        .collect();
    assert_eq!(names, expected);
    let forms: Vec<_> = rules
        .iter()
        .filter(|(kind, ..)| *kind == RuleKind::Check)
        .map(|(_, _, form, fields)| (*form, fields.clone()))
        .collect();
    assert_eq!(
        forms,
        [
            (Some(CheckForm::References), vec!["l_orderkey".to_owned()]),
            (Some(CheckForm::Query), Vec::new()),
            (Some(CheckForm::Query), Vec::new()),
        ]
    );
    let key = rules
        .iter()
        .find(|(_, name, ..)| name == "lineitem.lineitem_key")
        .expect("the lineitem key");
    assert_eq!(key.3, ["l_orderkey", "l_linenumber"]);
}

#[test]
fn field_rules_follow_alias_chains_enums_and_none() {
    let rules = catalog(
        "\
type Positive = Int ensure self > 0
type Small = Positive ensure self < 100
type Plain = Int
enum Status: open, closed

shape Item:
    id: Small
    count: Plain | None
    status: Status
    note: Text | None
    sane = check(id < 50)
    item_key = unique(id)

source items: Item = postgres.table(\"items\")
",
    );
    let names: Vec<(RuleKind, String)> = rules
        .into_iter()
        .map(|(kind, name, ..)| (kind, name))
        .collect();
    assert_eq!(
        names,
        [
            (RuleKind::NotNull, "items.id.not_null".to_owned()),
            (RuleKind::TypeEnsure, "items.id.type.Small".to_owned()),
            (RuleKind::TypeEnsure, "items.id.type.Positive".to_owned()),
            (RuleKind::NotNull, "items.status.not_null".to_owned()),
            (RuleKind::Enum, "items.status.enum.Status".to_owned()),
            (RuleKind::ShapeCheck, "items.sane".to_owned()),
            (RuleKind::Unique, "items.item_key".to_owned()),
        ]
    );
}

const COVERAGE_MODEL: &str = "\
shape Order:
    o_orderkey: Int
    o_note: Text

shape Line:
    l_orderkey: Int | None
    l_note: Text | None

source orders: Order = postgres.table(\"orders\")

source lineitem: Line = postgres.table(\"lineitem\")

relationship LineOrder(l: Line, o: Order):
    l.l_orderkey == o.o_orderkey

";

/// The form of the one check `body` declares over the coverage model.
fn form(body: &str) -> (Option<CheckForm>, Vec<String>) {
    let rules = catalog(&format!("{COVERAGE_MODEL}check c:\n{body}"));
    let (_, _, form, fields) = rules.into_iter().last().expect("the check");
    (form, fields)
}

#[test]
fn the_coverage_form_is_recognized_with_or_without_its_guard() {
    let references = (Some(CheckForm::References), vec!["l_orderkey".to_owned()]);
    assert_eq!(
        form("    from lineitem\n    ensure any(LineOrder(lineitem, o) for o in orders)\n"),
        references
    );
    assert_eq!(
        form(
            "    from lineitem\n    ensure lineitem.l_orderkey is None or any(LineOrder(lineitem, o) for o in orders)\n"
        ),
        references
    );
}

#[test]
fn near_coverage_forms_are_query_checks() {
    let query = (Some(CheckForm::Query), Vec::new());
    for body in [
        // An extra filter.
        "    from lineitem\n    where l_note is None\n    ensure any(LineOrder(lineitem, o) for o in orders)\n",
        // A predicate that is not a relationship call.
        "    from lineitem\n    ensure any(o.o_orderkey == lineitem.l_orderkey for o in orders)\n",
        // A guard on a field outside the relationship's correspondence.
        "    from lineitem\n    ensure lineitem.l_note is None or any(LineOrder(lineitem, o) for o in orders)\n",
        // The guard after the `any`.
        "    from lineitem\n    ensure any(LineOrder(lineitem, o) for o in orders) or lineitem.l_orderkey is None\n",
    ] {
        assert_eq!(form(body), query, "{body}");
    }
}

#[test]
fn a_check_whose_condition_is_not_bool_is_refused_at_the_condition() {
    assert_eq!(
        refusals(&format!(
            "{COVERAGE_MODEL}check c:\n    from orders\n    ensure o_orderkey + 1\n"
        )),
        [("PIE-S2808".to_owned(), 18, 12)]
    );
    // A grouped condition is checked over the groups.
    assert_eq!(
        refusals(&format!(
            "{COVERAGE_MODEL}check c:\n    from orders\n    group by o_orderkey\n    ensure count()\n"
        )),
        [("PIE-S2808".to_owned(), 19, 12)]
    );
}

#[test]
fn a_check_reads_its_scope_and_its_select_outputs() {
    for body in [
        "    from lineitem\n    let n = l_note\n    ensure n is None or n != \"x\"\n",
        "    from orders\n    select note = o_note\n    ensure note != \"x\"\n",
        "    from orders\n    group by o_orderkey\n    select copies = count()\n    ensure copies == 1 and o_orderkey > 0\n",
        "    from orders\n    ensure count() > 0\n",
    ] {
        assert_eq!(
            refusals(&format!("{COVERAGE_MODEL}check c:\n{body}")),
            [],
            "{body}"
        );
    }
    // Over its groups a check reads keys and aggregates, not the input's other fields.
    assert_eq!(
        refusals(&format!(
            "{COVERAGE_MODEL}check c:\n    from orders\n    group by o_orderkey\n    select copies = count()\n    ensure o_note != \"x\"\n"
        )),
        [("PIE-S2808".to_owned(), 20, 12)]
    );
}

/// The diagnostics `pietto check` reports for one check over the coverage model, with messages.
fn check_refusals(body: &str) -> Vec<(String, i64, i64, String)> {
    let parsed = parse_source(&format!("{COVERAGE_MODEL}check c:\n{body}"), None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let result = analyze(&mut ast, parsed.ast.expect("a script"), None);
    result
        .diagnostics
        .iter()
        .map(|d| {
            let message = d.message.as_str().unwrap_or_default().to_owned();
            (d.code.clone(), d.location.line, d.location.column, message)
        })
        .collect()
}

#[test]
fn an_output_that_an_input_field_also_names_is_ambiguous_in_the_condition() {
    let ambiguous = |field: &str| {
        format!(
            "Ambiguous field: o_note is both the input field {field} and a SELECT output; \
             write {field}, or give the output another name"
        )
    };
    assert_eq!(
        check_refusals("    from orders\n    select o_note = o_orderkey > 0\n    ensure o_note\n"),
        [("PIE-S2102".to_owned(), 19, 12, ambiguous("orders.o_note"))]
    );
    // A JOIN input's field is named as that input's.
    assert_eq!(
        check_refusals(
            "    from lineitem\n    inner join orders on lineitem.l_orderkey == orders.o_orderkey\n    \
             select o_note = l_note\n    ensure o_note != \"x\"\n"
        ),
        [("PIE-S2102".to_owned(), 20, 12, ambiguous("orders.o_note"))]
    );
    for body in [
        "    from orders\n    select n = o_orderkey * 2\n    ensure n > 0\n",
        "    from orders\n    select o_orderkey\n    ensure o_orderkey > 0\n",
        "    from orders\n    select orders.o_orderkey\n    ensure o_orderkey > 0\n",
    ] {
        assert_eq!(check_refusals(body), [], "{body}");
    }
}

#[test]
fn a_window_aggregate_does_not_group_a_check() {
    // The condition still reads the rows' fields.
    assert_eq!(
        check_refusals(
            "    from orders\n    select:\n        total = sum(o_orderkey) window(partition by o_note)\n    \
             ensure o_orderkey > 0\n"
        ),
        []
    );
}

#[test]
fn a_group_test_or_an_aggregate_in_the_condition_reads_the_groups() {
    // A group test, as `all(...)`, is an aggregate of the group.
    for body in [
        "    from orders\n    group by o_note\n    ensure not any(o.o_orderkey > 5 for o in group)\n",
        "    from orders\n    group by o_note\n    ensure all(o.o_orderkey > 5 for o in group)\n",
    ] {
        assert_eq!(check_refusals(body), [], "{body}");
    }
    // An aggregate in the condition makes the whole body one group.
    let found = check_refusals("    from orders\n    ensure o_orderkey > 0 and count() > 1\n");
    assert_eq!(
        found
            .iter()
            .map(|(code, line, column, _)| (code.as_str(), *line, *column))
            .collect::<Vec<_>>(),
        [("PIE-S2808", 18, 12)]
    );
}

#[test]
fn a_condition_reads_a_window_output_after_the_window() {
    let window = "    from orders\n    select:\n        rn = row_number() window(partition by o_note order by o_orderkey)\n";
    assert_eq!(check_refusals(&format!("{window}    ensure rn == 1\n")), []);
    // Beside it, an output that selects a field under its own name reads that field.
    for passed in ["o_orderkey", "o_orderkey = o_orderkey"] {
        assert_eq!(
            check_refusals(&format!(
                "{window}        {passed}\n    ensure rn == 1 and o_orderkey > 0\n"
            )),
            [],
            "{passed}"
        );
    }
    let found = check_refusals(&format!("{window}    ensure rn\n"));
    assert_eq!(
        found
            .iter()
            .map(|(code, line, column, _)| (code.as_str(), *line, *column))
            .collect::<Vec<_>>(),
        [("PIE-S2808", 20, 12)]
    );
}

#[test]
fn a_grouped_condition_reads_its_keys_outputs_and_aggregates_only() {
    assert_eq!(
        check_refusals("    from orders\n    group by o_note\n    ensure o_orderkey > 0\n"),
        [(
            "PIE-S2808".to_owned(),
            19,
            12,
            "The ensure condition of check c reads o_orderkey outside its groups: with group by \
             or an aggregate it reads only the group keys (o_note), the select's outputs (none) \
             and aggregates"
                .to_owned()
        )]
    );
    for body in [
        "    from orders\n    group by orders.o_note\n    ensure orders.o_note != \"x\" and count() < 100\n",
        "    from orders\n    group by o_note\n    ensure o_note != \"x\"\n",
        "    from orders\n    group by o_note\n    select o_note, n = count()\n    having n > 1\n    ensure o_note != \"x\" and n < 10\n",
    ] {
        assert_eq!(check_refusals(body), [], "{body}");
    }
}

#[test]
fn a_condition_is_tested_as_a_where_without_the_queries_that_hold_it() {
    for body in [
        "    from orders\n    ensure None\n",
        "    from orders\n    ensure o_orderkey > 0 or None\n",
        "    from orders\n    where o_note != \"x\"\n    ensure True and None\n",
    ] {
        assert_eq!(check_refusals(body), [], "{body}");
    }
    // Beside the body's own WHERE the condition is refused where it is not Bool.
    let found =
        check_refusals("    from orders\n    where o_note != \"x\"\n    ensure o_orderkey\n");
    assert_eq!(
        found
            .iter()
            .map(|(code, line, column, _)| (code.as_str(), *line, *column))
            .collect::<Vec<_>>(),
        [("PIE-S2808", 19, 12)]
    );
    // The body's own WHERE is refused as a query's is.
    assert_eq!(
        check_refusals("    from orders\n    where o_orderkey + 1\n    ensure o_orderkey > 0\n"),
        [(
            "PIE-S2202".to_owned(),
            18,
            11,
            "Expected Bool expression in where clause".to_owned()
        )]
    );
}

#[test]
fn check_names_selects_and_inputs_are_refused_where_written() {
    // A second check, or one named like a query, takes no name.
    assert_eq!(
        refusals(&format!(
            "{COVERAGE_MODEL}query q:\n    from orders\n    select o_orderkey\n\ncheck q:\n    from orders\n    ensure o_orderkey > 0\n\ncheck c:\n    from orders\n    ensure o_orderkey > 0\n\ncheck c:\n    from orders\n    ensure o_orderkey > 1\n"
        )),
        [
            ("PIE-S2001".to_owned(), 20, 1),
            ("PIE-S2001".to_owned(), 28, 1)
        ]
    );
    // A check's rows are relation rows (and a file has no `collect`, PIE-S2801).
    assert_eq!(
        refusals(&format!(
            "{COVERAGE_MODEL}check c:\n    from orders\n    select lines = collect lineitem\n    ensure o_orderkey > 0\n"
        )),
        [
            ("PIE-S2808".to_owned(), 18, 12),
            ("PIE-S2801".to_owned(), 18, 20)
        ]
    );
    // No declaration reads a check.
    assert_eq!(
        refusals(&format!(
            "{COVERAGE_MODEL}check c:\n    from orders\n    ensure o_orderkey > 0\n\ncheck d:\n    from c\n    ensure o_orderkey > 0\n\nquery q:\n    from c\n    select o_orderkey\n"
        )),
        [
            ("PIE-S2301".to_owned(), 21, 5),
            ("PIE-S2301".to_owned(), 25, 5)
        ]
    );
}

/// A check that refuses its condition, after which the next test's check stands.
const NOT_BOOL: &str = "\ncheck not_bool:\n    from orders\n    ensure o_orderkey + 1\n";

#[test]
fn an_output_named_like_a_name_of_its_body_leaves_every_check_checked() {
    for (checks, expected) in [
        // A row let: the let that the output's name takes is refused, as in a query.
        (
            "check c:\n    from orders\n    let n = 1\n    select n = o_orderkey\n    ensure n > 0\n",
            vec![("PIE-S2329", 18, 5), ("PIE-S2808", 24, 12)],
        ),
        // An alias let, which a query's output may also name.
        (
            "check c:\n    let o = orders\n    from lineitem\n    inner join o on lineitem.l_orderkey \
             == o.o_orderkey\n    select o = l_note\n    ensure o != \"x\"\n",
            vec![("PIE-S2808", 25, 12)],
        ),
        // Two outputs of one name, as in a query.
        (
            "check c:\n    from orders\n    select:\n        a = o_orderkey\n        a = o_orderkey + 1\n    \
             ensure a > 0\n",
            vec![("PIE-S2305", 20, 9), ("PIE-S2808", 25, 12)],
        ),
        // The FROM input's name and a JOIN input's name, which no field has.
        (
            "check c:\n    from orders\n    select orders = o_orderkey\n    ensure orders > 0\n",
            vec![("PIE-S2808", 23, 12)],
        ),
        (
            "check c:\n    from lineitem\n    inner join orders on lineitem.l_orderkey == \
             orders.o_orderkey\n    select orders = o_note\n    ensure orders != \"x\"\n",
            vec![("PIE-S2808", 24, 12)],
        ),
    ] {
        let found = refusals(&format!("{COVERAGE_MODEL}{checks}{NOT_BOOL}"));
        let found: Vec<(&str, i64, i64)> = found
            .iter()
            .map(|(code, line, column)| (code.as_str(), *line, *column))
            .collect();
        assert_eq!(found, expected, "{checks}");
    }
}

#[test]
fn an_error_the_analysis_cannot_place_refuses_its_check() {
    let parsed = parse_source(
        &format!("{COVERAGE_MODEL}check c:\n    from orders\n    ensure o_orderkey > 0\n"),
        None,
    );
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let mut taken = relation_names(&ast, script);
    let hidden = hidden_queries(&mut ast, script, &mut taken, &Default::default())
        .expect("the check's queries");
    let ensure = hidden.sites[0].ensure.clone();
    let coded = |code: &str, message: &str, line: u32, column: u32, end: u32| {
        Arc::new(Diagnostic::new(
            code,
            Severity::Error,
            message,
            Arc::new(SourceLocation::new(
                None,
                line.into(),
                column.into(),
                Some(line.into()),
                Some(end.into()),
            )),
            None,
        ))
    };
    let error = |message: &str, line: u32, column: u32, end: u32| {
        coded("PIE-S2604", message, line, column, end)
    };
    let refused_beside = |found: &[Arc<Diagnostic>], own: &[Arc<Diagnostic>]| {
        check_diagnostics(&hidden.sites, found, own)
            .iter()
            .map(|d| {
                let message = d.message.as_str().unwrap_or_default().to_owned();
                (d.code.clone(), d.location.line, d.location.column, message)
            })
            .collect::<Vec<_>>()
    };
    let refused = |found: &[Arc<Diagnostic>]| refused_beside(found, &[]);
    // A node the analysis added after the condition has no width.
    let (line, column) = (ensure.end_line, ensure.end_column + 4);
    let added = error("Duplicate query local name: n", line, column, column);
    assert_eq!(
        refused(&[Arc::clone(&added)]),
        [(
            "PIE-S2808".to_owned(),
            18,
            12,
            "Check c could not be analysed as a check: PIE-S2604 Duplicate query local name: n"
                .to_owned()
        )]
    );
    // So does what the probe query says of itself, naming the check.
    let probe = error("Unavailable: check c probe", 18, 12, 30);
    assert_eq!(
        refused(&[probe]),
        [(
            "PIE-S2808".to_owned(),
            18,
            12,
            "Check c could not be analysed as a check: PIE-S2604 Unavailable: check c".to_owned()
        )]
    );
    // A check refused where it stands needs no other refusal.
    let authored = error("Duplicate query local name: m", 18, 12, 22);
    assert_eq!(
        refused(&[added, Arc::clone(&authored)]),
        [(
            "PIE-S2604".to_owned(),
            18,
            12,
            "Duplicate query local name: m".to_owned()
        )]
    );
    // An error outside every check that the module's own analysis does not report refuses each
    // check; one that it reports does not.
    let outside = error("Unavailable at the script", 1, 1, 6);
    assert_eq!(
        refused(&[Arc::clone(&outside)]),
        [(
            "PIE-S2808".to_owned(),
            18,
            12,
            "Check c could not be analysed as a check: PIE-S2604 Unavailable at the script"
                .to_owned()
        )]
    );
    assert_eq!(refused_beside(&[Arc::clone(&outside)], &[outside]), []);
    // The recursion limit's is over a whole file, so it is outside every check also where a check
    // starts that file; and the module's own stands for the checks', over whichever file.
    let site = &hidden.sites[0].span;
    let limit = coded("PIE-S2006", "Limit", site.line, site.column, 6);
    assert_eq!(
        refused(&[Arc::clone(&limit)]),
        [(
            "PIE-S2808".to_owned(),
            18,
            12,
            "Check c could not be analysed as a check: PIE-S2006 Limit".to_owned()
        )]
    );
    let elsewhere = coded("PIE-S2006", "Limit", 1, 1, 6);
    for own in [&limit, &elsewhere] {
        assert_eq!(
            refused_beside(&[Arc::clone(&limit)], &[Arc::clone(own)]),
            []
        );
    }
}

#[test]
fn a_grouped_condition_names_what_the_check_wrote() {
    let not_in = |name: &str| {
        format!(
            "`not in` is never True when `{name}` is None: SQL compares None as unknown, unlike \
             Python, where `None not in (...)` is True; write `... or {name} is None` to accept \
             None, or `{name} is not None and ...` to reject it"
        )
    };
    // A group key as `group by` writes it.
    for (key, condition) in [
        ("l_note", "l_note not in (\"a\", \"b\")"),
        ("lineitem.l_note", "l_note not in (\"a\",)"),
        ("l_note", "count() > 0 and l_note not in (\"a\",)"),
    ] {
        let found = check_refusals(&format!(
            "    from lineitem\n    group by {key}\n    ensure {condition}\n"
        ));
        let column = if condition.starts_with("count") {
            28
        } else {
            12
        };
        assert_eq!(
            found,
            [("PIE-S2384".to_owned(), 19, column, not_in(key))],
            "{condition}"
        );
    }
    // An aggregate is a call, which `not in` lists as no read.
    for body in [
        "    from lineitem\n    group by l_note\n    ensure max(l_orderkey) not in (1, 2)\n",
        "    from lineitem\n    ensure max(l_orderkey) * 2 not in (4,)\n",
    ] {
        assert_eq!(check_refusals(body), [], "{body}");
    }
    assert_eq!(
        check_refusals(
            "    from lineitem\n    group by l_orderkey\n    ensure l_orderkey + count() not in (1,)\n"
        ),
        [("PIE-S2384".to_owned(), 19, 12, not_in("l_orderkey"))]
    );
}

#[test]
fn a_condition_over_a_left_join_drops_no_row() {
    let join =
        "    from lineitem\n    left join orders on lineitem.l_orderkey == orders.o_orderkey\n";
    assert_eq!(
        check_refusals(&format!("{join}    ensure orders.o_note != \"x\"\n")),
        []
    );
    // Nor at an output that the condition reads, where its copy stands.
    assert_eq!(
        check_refusals(&format!(
            "{join}    select ok = orders.o_note != \"x\"\n    ensure ok\n"
        )),
        []
    );
    // The body's own WHERE drops them, as a query's does, also beside a condition that is not
    // Bool.
    for (condition, expected) in [
        (
            "l_note is None or l_note != \"y\"",
            vec![("PIE-S2383", 19, 11)],
        ),
        (
            "l_orderkey",
            vec![("PIE-S2383", 19, 11), ("PIE-S2808", 20, 12)],
        ),
    ] {
        let found = check_refusals(&format!(
            "{join}    where orders.o_note != \"x\"\n    ensure {condition}\n"
        ));
        assert_eq!(
            found
                .iter()
                .map(|(code, line, column, _)| (code.as_str(), *line, *column))
                .collect::<Vec<_>>(),
            expected,
            "{condition}"
        );
    }
}

#[test]
fn a_condition_after_a_window_refuses_what_a_qualify_refuses() {
    let window = "    from lineitem\n    select:\n        rn = row_number() window(partition by l_note order by l_orderkey)\n";
    let after = |value: &str| {
        format!(
            "The ensure condition of check c reads window output rn, so it is tested after the \
             window, where `{value}` is not available; select the window in a query and check \
             that query's rows"
        )
    };
    let any = "any(o.o_orderkey == l_orderkey for o in orders)";
    assert_eq!(
        check_refusals(&format!("{window}    ensure rn == 1 and {any}\n")),
        [("PIE-S2808".to_owned(), 20, 24, after("any(...)"))]
    );
    assert_eq!(
        check_refusals(&format!("{window}    ensure rn == 1 and now() >= now()\n")),
        [
            ("PIE-S2808".to_owned(), 20, 24, after("now()")),
            ("PIE-S2808".to_owned(), 20, 33, after("now()"))
        ]
    );
    // So is an output that the condition reads after the window, where it stands.
    assert_eq!(
        check_refusals(&format!(
            "{window}        has = {any}\n    ensure rn == 1 and has\n"
        )),
        [("PIE-S2808".to_owned(), 20, 15, after("any(...)"))]
    );
    // An output without them is read after the window, and so is a row let that it selects.
    assert_eq!(
        check_refusals(&format!(
            "{window}        twice = l_orderkey * 2\n    ensure rn == 1 and twice > 0\n"
        )),
        []
    );
    assert_eq!(
        check_refusals(
            "    from lineitem\n    let twice = l_orderkey * 2\n    select:\n        \
             rn = row_number() window(partition by l_note order by l_orderkey)\n        twice\n    \
             ensure rn == 1 and twice > 0\n"
        ),
        []
    );
}

#[test]
fn only_what_a_qualify_refuses_is_refused_after_a_window() {
    let parsed = parse_source(
        &format!(
            "{COVERAGE_MODEL}check c:\n    from lineitem\n    select:\n        \
             rn = row_number() window(partition by l_note order by l_orderkey)\n    \
             ensure rn == 1 and l_orderkey > 0\n"
        ),
        None,
    );
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let mut taken = relation_names(&ast, script);
    let hidden = hidden_queries(&mut ast, script, &mut taken, &Default::default())
        .expect("the check's queries");
    // Each refusal at the condition's `l_orderkey > 0`, and what it is after the window.
    let mapped = |code: &str, message: &str| {
        let refusal = Arc::new(Diagnostic::new(
            code,
            Severity::Error,
            message,
            Arc::new(SourceLocation::new(None, 20, 24, Some(20), Some(38))),
            None,
        ));
        let found = check_diagnostics(&hidden.sites, &[refusal], &[]);
        let [diagnostic] = found.as_slice() else {
            panic!("one diagnostic: {found:?}");
        };
        let message = diagnostic.message.as_str().unwrap_or_default().to_owned();
        (diagnostic.code.clone(), message)
    };
    let after = |what: &str| {
        (
            "PIE-S2808".to_owned(),
            format!(
                "The ensure condition of check c reads window output rn, so it is tested after \
                 the window, where {what} is not available; select the window in a query and \
                 check that query's rows"
            ),
        )
    };
    let qualify = |label: &str| {
        format!(
            "{label} is available only in WHERE and in the SELECT of an ungrouped query, not in \
             QUALIFY."
        )
    };
    for (code, message, what) in [
        (
            "PIE-S2334",
            "ANY is not supported in this context".to_owned(),
            "`any(...)`",
        ),
        (
            "PIE-S2387",
            "`now()` is available only in a SELECT item or a WHERE comparison".to_owned(),
            "`now()`",
        ),
        (
            "PIE-S2348",
            qualify("Scalar relation read"),
            "a `scalar` relation read",
        ),
        (
            "PIE-S2349",
            qualify("EXISTS relation reference"),
            "an `exists` relation read",
        ),
        (
            "PIE-S2350",
            qualify("IN relation reference"),
            "an `in` relation read",
        ),
        (
            "PIE-S2805",
            "Nested relation field c.xs cannot be read in QUALIFY: a collected relation has no \
             comparison, ordering, grouping or scalar value."
                .to_owned(),
            "nested relation field c.xs",
        ),
    ] {
        assert_eq!(mapped(code, &message), after(what), "{message}");
    }
    // Another refusal of the same code is not the window's.
    for (code, message) in [
        (
            "PIE-S2334",
            "any(...): a schema_version = 1 project has no any(...) in the current syntax; set \
             schema_version = 2 to check it.",
        ),
        (
            "PIE-S2350",
            "IN relation reads are available only inside a FROM-based relation body in \
             EXPLICIT_MODULES projects (schema version 2).",
        ),
    ] {
        assert_eq!(mapped(code, message), (code.to_owned(), message.to_owned()));
    }
}

/// The 1-based number of `line` in `source`.
fn line_of(source: &str, line: &str) -> i64 {
    let index = source
        .lines()
        .position(|found| found == line)
        .expect("the line");
    i64::try_from(index).expect("a line number") + 1
}

/// `terms` joined by `and`, nested as a balanced tree.
fn balanced(terms: &[String]) -> String {
    match terms {
        [term] => term.clone(),
        _ => {
            let (left, right) = terms.split_at(terms.len() / 2);
            format!("({} and {})", balanced(left), balanced(right))
        }
    }
}

#[test]
fn a_large_check_is_refused_only_where_the_same_query_is() {
    // The analysis of 450 levels needs the stack that `pietto` gives a command.
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(large_checks)
        .expect("a thread")
        .join()
        .expect("the large checks");
}

fn large_checks() {
    let not_bool = "    ensure o_orderkey + 1";
    let beside_not_bool = |checks: &str| {
        let source = format!("{COVERAGE_MODEL}{checks}{NOT_BOOL}");
        let found: Vec<(String, i64, i64)> = refusals(&source);
        (found, line_of(&source, not_bool))
    };
    // A condition of 450 levels, as many as a query's WHERE may have, also beside a selected
    // field; and of 449 beside the body's own WHERE, as `where W and CONDITION` may have.
    let chain = vec!["o_orderkey"; 449].join(" + ");
    let deep = format!("check c:\n    from orders\n    ensure {chain} > 0\n");
    let deep_selected =
        format!("check c:\n    from orders\n    select o_note\n    ensure {chain} > 0\n");
    let shorter = vec!["o_orderkey"; 448].join(" + ");
    let deep_filtered =
        format!("check c:\n    from orders\n    where o_note != \"x\"\n    ensure {shorter} > 0\n");
    // 452 outputs read by a condition of 10 levels.
    let outputs: String = (0..452)
        .map(|i| format!("        x{i} = o_orderkey + {i}\n"))
        .collect();
    let reads: Vec<String> = (0..452).map(|i| format!("x{i} > 0")).collect();
    let probed = format!(
        "check c:\n    from orders\n    select:\n{outputs}    ensure {}\n",
        balanced(&reads)
    );
    // As deep over the groups, and after a window, as the same query's HAVING or QUALIFY may be.
    let grouped =
        format!("check c:\n    from orders\n    group by o_orderkey\n    ensure {chain} > 0\n");
    let windowed = format!(
        "check c:\n    from orders\n    select rn = row_number() window(order by o_orderkey)\n    \
         ensure {} > 0\n",
        vec!["rn"; 449].join(" + ")
    );
    for checks in [
        &deep,
        &deep_selected,
        &deep_filtered,
        &probed,
        &grouped,
        &windowed,
    ] {
        let (found, line) = beside_not_bool(checks);
        assert_eq!(found, [("PIE-S2808".to_owned(), line, 12)], "{checks:.70}");
    }
    // 449 selected fields: the same query is checked.
    let fields: String = (0..449).map(|i| format!("    f{i}: Int\n")).collect();
    let selected: String = (0..449).map(|i| format!("        f{i}\n")).collect();
    let wide = format!(
        "shape Wide:\n{fields}\nsource wide: Wide = postgres.table(\"wide\")\n\ncheck c:\n    \
         from wide\n    select:\n{selected}    ensure f0 > 0\n\ncheck not_bool:\n    from wide\n    \
         ensure f1 + 1\n"
    );
    assert_eq!(
        refusals(&wide),
        [(
            "PIE-S2808".to_owned(),
            line_of(&wide, "    ensure f1 + 1"),
            12
        )]
    );
    // A condition of 451 levels, which a query's WHERE may not have, refuses every check.
    let chain = vec!["o_orderkey"; 450].join(" + ");
    let source =
        format!("{COVERAGE_MODEL}check c:\n    from orders\n    ensure {chain} > 0\n{NOT_BOOL}");
    let parsed = parse_source(&source, None);
    let mut ast = parsed.nodes;
    let result = analyze(&mut ast, parsed.ast.expect("a script"), None);
    let found: Vec<(String, i64, String)> = result
        .diagnostics
        .iter()
        .map(|d| {
            let message = d.message.as_str().unwrap_or_default().to_owned();
            (d.code.clone(), d.location.line, message)
        })
        .collect();
    let unanalysed = |name: &str| {
        format!(
            "Check {name} could not be analysed as a check: PIE-S2006 Semantic analysis recursion \
             limit exceeded while processing source."
        )
    };
    assert_eq!(
        found,
        [
            ("PIE-S2808".to_owned(), 18, unanalysed("c")),
            (
                "PIE-S2808".to_owned(),
                line_of(&source, not_bool),
                unanalysed("not_bool")
            ),
        ]
    );
}
