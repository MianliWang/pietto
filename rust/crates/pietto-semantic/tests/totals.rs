//! A query with totals, written out as the queries that an author would write:
//! `window_stages::totals::split_totals`. A name that begins with `m_` is a measure here. The
//! expected queries have the names that the pass writes, with `v_` for its `$`.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, NodeId, QueryDef, Script};
use pietto_ast::codec::encode_shape;
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::inline_functions::_last_occurrence;
use pietto_semantic::semantic::known_values::{Kind, Known, known};
use pietto_semantic::semantic::member_reads::ModelReads;
use pietto_semantic::semantic::modern_inputs::normalize_query_names;
use pietto_semantic::semantic::window_stages::totals::{TotalNames, TotalRules, split_totals};
use pietto_semantic::semantic::window_stages::{
    StageInput, StageRules, is_measure_part, stage_key,
};
use pietto_syntax::parser_api::parse_source;

const SCHEMA: &str = "
shape Order:
    o_id: Int
    region: Text | None
    status: Text
    placed: Date
    price: Decimal(10, 2)
    order_key = unique(o_id)

shape Line:
    o_id: Int
    qty: Int
    mode: Text

source orders: Order = postgres.table(\"orders\")
source lines: Line = postgres.table(\"lines\")

";

fn query(ast: &Ast, script: Id<Script>, name: &str) -> Id<QueryDef> {
    let found = (ast.get(script).definitions.iter()).find_map(|definition| match definition {
        Definition::QueryDef(id) if ast.get(*id).name == name => Some(*id),
        _ => None,
    });
    found.expect("the query")
}

/// Its relations below and itself, without a place.
type Written = Vec<(String, String)>;

/// `q` as the pass writes it, and the query and its relations as texts of shapes.
fn split(text: &str) -> Result<Option<Written>, Vec<Arc<Diagnostic>>> {
    let parsed = parse_source(&format!("{SCHEMA}query q:\n{text}"), None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let (script, refused) = normalize_query_names(&mut ast, script, &[], None);
    assert!(refused.is_empty(), "{refused:?}");
    let owner = query(&ast, script, "q").raw();
    let occurrences = Cell::new(1 + _last_occurrence(&ast, script.raw()));
    let fields = ["o_id", "region", "status", "placed", "price"].map(str::to_owned);
    let inputs = [StageInput {
        binding: "orders".to_owned(),
        fields: fields.into(),
    }];
    let (reads, copies) = (ModelReads::default(), RefCell::default());
    let stages = StageRules {
        project: false,
        key: "q",
        inputs: &inputs,
        occurrences: &occurrences,
        unsplittable: None,
        reads: &reads,
        copies: &copies,
    };
    let present = Known {
        never_none: true,
        ..Known::default()
    };
    let names = TotalNames {
        measures: ["m_sum", "m_count"].map(str::to_owned).into(),
        known: [("status".to_owned(), present)].into(),
        ..TotalNames::default()
    };
    let rules = TotalRules {
        stages: &stages,
        names: &names,
    };
    let Some(found) = split_totals(&mut ast, owner, &rules)? else {
        return Ok(None);
    };
    let below = found.below.iter();
    assert!(
        below
            .clone()
            .all(|(name, _)| stage_key(name) == Some("q") && is_measure_part(name))
    );
    let mut written: Written = below
        .map(|(name, body)| (name.replace('$', "v_"), body_shape(&ast, body.raw())))
        .collect();
    // The twins name each input by its relation.
    let above = body_shape(&ast, found.owner)
        .replace("\"binding_name\":\"v_g\"", "\"binding_name\":null")
        .replace("\"v_g\"", "\"v_groupedv_q\"")
        .replace("\"v_t0\"", "\"v_total0v_q\"")
        .replace("\"v_t1\"", "\"v_total1v_q\"");
    written.push(("q".to_owned(), above));
    Ok(Some(written))
}

/// The clauses of a query or a body, each apart, as shapes.
fn body_shape(ast: &Ast, node: NodeId) -> String {
    let mut text = String::new();
    for (name, value) in ast.fields(node) {
        if name != "name" {
            let mut nodes = Vec::new();
            flat(value, &mut nodes);
            for node in nodes {
                text += &format!("{name}: {}\n", encode_shape(ast, node).expect("a shape"));
            }
        }
    }
    text.replace('$', "v_")
}

fn flat(value: pietto_ast::ast_nodes::FieldValue, found: &mut Vec<NodeId>) {
    use pietto_ast::ast_nodes::FieldValue;
    match value {
        FieldValue::Leaf => {}
        FieldValue::Node(node) => found.push(node),
        FieldValue::Tuple(items) => items.into_iter().for_each(|item| flat(item, found)),
    }
}

/// `q` becomes the queries `twins`, the last of which is `q`.
#[track_caller]
fn same(q: &str, twins: &str) {
    let parsed = parse_source(&format!("{SCHEMA}{twins}"), None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let (mut ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
    let (script, _) = normalize_query_names(&mut ast, script, &[], None);
    let expected: Written = (ast.get(script).definitions.iter())
        .filter_map(|definition| match definition {
            Definition::QueryDef(id) => {
                Some((ast.get(*id).name.clone(), body_shape(&ast, id.raw())))
            }
            _ => None,
        })
        .collect();
    let found = split(q).expect("no refusal").expect("a total");
    assert_eq!(found, expected);
}

/// The one refusal of `q`: its code, and the text at its place.
#[track_caller]
fn refused(q: &str) -> (String, String) {
    let refusals = split(q).expect_err("a refusal");
    let [refusal] = &refusals[..] else {
        panic!("{refusals:?}");
    };
    let text = format!("{SCHEMA}query q:\n{q}");
    let at = &refusal.location;
    let line = text.lines().nth(at.line as usize - 1).expect("the line");
    let end = at.end_column.expect("an end") as usize - 1;
    (
        refusal.code.clone(),
        line[at.column as usize - 1..end].to_owned(),
    )
}

fn operand(text: &str, field: &dyn Fn(&[String]) -> Known) -> Known {
    let source = format!("query q:\n    from lines\n    select n = {text}\n");
    let parsed = parse_source(&source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let ast = &parsed.nodes;
    let q = ast.get(query(ast, parsed.ast.expect("a script"), "q"));
    known(ast, ast.get(q.select_items[0]).expression, field)
}

#[test]
fn a_nested_coalesce_reads_each_field_once_for_its_type() {
    let reads = RefCell::new(Vec::new());
    let integer = Known {
        kind: Kind::Integer,
        never_none: true,
    };
    let found = operand("coalesce(coalesce(max(qty), min(o_id)), 0)", &|parts| {
        reads.borrow_mut().push(parts[0].clone());
        integer
    });
    assert_eq!(found, integer);
    assert_eq!(reads.into_inner(), ["qty", "o_id"]);
}

#[test]
fn an_integer_factor_needs_a_known_integer_type() {
    let field = |parts: &[String]| Known {
        never_none: false,
        kind: match parts[0].as_str() {
            "n" => Kind::Integer,
            "price" => Kind::Decimal(None),
            "placed" => Kind::Time,
            _ => Kind::Other,
        },
    };
    for (text, kind) in [
        ("coalesce(None, n)", Kind::Integer),
        ("coalesce(n, price)", Kind::Decimal(None)),
        ("coalesce(None, missing, n)", Kind::Other),
        ("nullif(n, price)", Kind::Decimal(None)),
        ("n % price", Kind::Decimal(None)),
        ("missing % n", Kind::Other),
        ("year(placed)", Kind::Integer),
        ("months_between(placed, placed)", Kind::Integer),
        ("avg(n)", Kind::Float),
        ("round(price, 2)", Kind::Decimal(None)),
    ] {
        assert_eq!(operand(text, &field).kind, kind, "{text}");
    }
}

#[test]
fn a_query_without_a_total_stays() {
    let q = "    from orders\n    group by region\n    select:\n        region\n        m_sum\n";
    assert!(split(q).expect("no refusal").is_none());
}

#[test]
fn a_total_of_all_rows_is_a_cross_join() {
    same(
        "    from orders
    where price > 0
    group by region
    select:
        region
        m_sum
        share = m_sum / total(m_sum)
    order by region
",
        "query v_groupedv_q:
    from orders
    where price > 0
    group by region
    select:
        region
        m_sum

query v_total0v_q:
    from orders
    where price > 0
    select:
        m_sum_2 = m_sum

query q:
    from v_groupedv_q
    cross join v_total0v_q
    select:
        region
        m_sum
        share = m_sum / m_sum_2
    order by region
",
    );
}

#[test]
fn each_set_of_keys_is_one_relation() {
    // `status` is never None here, `region` may be; the order of the keys and a second read of
    // one set add nothing. The `let` that no key of a total reads stays with the groups.
    same(
        "    from orders
    let month = date_trunc(\"month\", placed)
    group by region, status, month
    select:
        month
        a = m_sum / total(m_sum, by region, status)
        b = total(m_count, by status, region)
        c = round(total(m_sum, by month) / total(m_count, by month), 2)
    having m_count > 1 and m_sum * 2 > total(m_sum, by region, status)
",
        "query v_groupedv_q:
    from orders
    let month = date_trunc(\"month\", placed)
    group by region, status, month
    select:
        month
        m_sum
        m_count_2 = m_count
        region
        status

query v_total0v_q:
    from orders
    group by region, status
    select:
        m_sum_2 = m_sum
        m_count
        region_2 = region
        status_2 = status

query v_total1v_q:
    from orders
    let month = date_trunc(\"month\", placed)
    group by month
    select:
        round = round(m_sum / m_count, 2)
        month_2 = month

query q:
    from v_groupedv_q
    inner join v_total0v_q on same_value(v_groupedv_q.region, v_total0v_q.region_2) and v_groupedv_q.status == v_total0v_q.status_2
    inner join v_total1v_q on same_value(v_groupedv_q.month, v_total1v_q.month_2)
    where m_count_2 > 1 and m_sum * 2 > m_sum_2
    select:
        month
        a = m_sum / m_sum_2
        b = m_count
        c = round
",
    );
}

#[test]
fn windows_read_the_joined_columns() {
    same(
        "    from orders
    group by region
    select:
        region
        part = m_sum / total(m_sum)
        place = rank() window(order by part desc)
    qualify rank() window(order by m_sum desc) <= 3
    order by region
    limit 2
",
        "query v_groupedv_q:
    from orders
    group by region
    select:
        region
        m_sum

query v_total0v_q:
    from orders
    select:
        m_sum_2 = m_sum

query q:
    from v_groupedv_q
    cross join v_total0v_q
    select:
        region
        part = m_sum / m_sum_2
        place = rank() window(order by m_sum / m_sum_2 desc)
    qualify rank() window(order by m_sum desc) <= 3
    order by region
    limit 2
",
    );
}

#[test]
fn groups_without_a_measure_count_their_rows() {
    same(
        "    from orders
    group by region
    select:
        region
        everything = total(m_sum)
",
        "query v_groupedv_q:
    from orders
    group by region
    select:
        region
        count = count()

query v_total0v_q:
    from orders
    select:
        m_sum

query q:
    from v_groupedv_q
    cross join v_total0v_q
    select:
        region
        everything = m_sum
",
    );
}

#[test]
fn a_total_takes_measures_and_keys_of_the_query() {
    let grouped = |item: &str| {
        format!(
            "    from orders\n    group by region\n    select:\n        region\n        x = {item}\n"
        )
    };
    let cases = [
        ("total(price)", "price"),
        ("total(2)", "2"),
        ("total(m_sum + price)", "price"),
        ("total(m_sum, by status)", "status"),
        ("total(m_sum, m_count)", "total(m_sum, m_count)"),
        ("total(m_sum / total(m_sum))", "total(m_sum)"),
    ];
    for (item, at) in cases {
        let found = refused(&grouped(item));
        assert_eq!(found, ("PIE-S2908".to_owned(), at.to_owned()), "{item}");
    }
    for q in [
        "    from orders\n    where price > total(m_sum)\n    group by region\n    select:\n        region\n        m_sum\n",
        "    from orders\n    let x = total(m_sum)\n    group by region\n    select:\n        region\n        m_sum\n",
    ] {
        let found = refused(q);
        assert_eq!(found, ("PIE-S2308".to_owned(), "total(m_sum)".to_owned()));
    }
    let unnamed = "    from orders\n    group by region\n    select:\n        region\n        m_sum / total(m_sum)\n";
    assert_eq!(refused(unnamed).0, "PIE-S2313");
}

/// The queries that the pass writes pass the check.
#[test]
fn the_written_queries_check() {
    let twins = "query groups:
    from orders
    group by region, status
    select:
        region
        status
        n = count()

query totals:
    from orders
    group by region
    select:
        region_2 = region
        n_2 = count()

query q:
    from groups
    inner join totals on same_value(groups.region, totals.region_2)
    select:
        region
        status
        share = n / n_2
        place = rank() window(order by n desc)
    order by region, status
";
    let parsed = parse_source(&format!("{SCHEMA}{twins}"), None);
    let mut ast = parsed.nodes;
    let result = analyze(&mut ast, parsed.ast.expect("a script"), None);
    let errors: Vec<_> = (result.diagnostics.iter())
        .filter(|item| item.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}
