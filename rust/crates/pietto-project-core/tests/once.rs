//! Whether an aggregate reads each stored row once through the tables that it reads, by which
//! declared keys, and where a JOIN repeats one: each form beside the nearest that must not hold,
//! as a file and as a project.

use std::hash::Hash;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, NodeId, Script};
use pietto_diag::errors::Severity;
use pietto_project_core::_project::file_relations::lower_file_relations;
use pietto_project_core::_project::module_catalog::occ_def_raw;
use pietto_project_core::_project::project_once::Reader;
use pietto_semantic::py::{SourceDefOrTableDefOrQueryDef as Relation, TableDefOrQueryDef};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::catalog::{BUILTIN_FUNCTIONS, SPECIAL_BUILTIN_FUNCTION_NAMES};
use pietto_semantic::semantic::model::SemanticModel;
use pietto_semantic::semantic::total_order::once::{
    Answer, Cause, FileOnce, Relations, Repeats, Side,
};
use pietto_semantic::semantic::total_order::{FileFacts, FileRows, path_proofs};
use pietto_syntax::parser_api::parse_source;

use crate::forge::Project;

const MODEL: &str = r#"shape Customer:
    id: Int
    region: Text | None
    customer_key = unique(id)

shape Order:
    id: Int
    customer_id: Int
    amount: Int | None
    fee: Int
    order_key = unique(id)

shape Line:
    order_id: Int
    line_no: Int
    qty: Int | None
    line_key = unique(order_id, line_no)

shape Note:
    order_id: Int | None
    weight: Int
    note_key = unique(order_id)

shape Event:
    kind: Text
    ref: Int | None
    points: Int

source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
source lines: Line = postgres.table("lines")
source notes: Note = postgres.table("notes")
source events: Event = postgres.table("events")

relationship line_order(l: Line, o: Order):
    l.order_id == o.id

table facts:
    from lines
    inner join orders on lines.order_id == orders.id
    inner join customers on orders.customer_id == customers.id
    select order_id = orders.id, line_no = lines.line_no, qty = lines.qty, amount = orders.amount, fee = orders.fee, customer_id = customers.id, region = customers.region

"#;

const FACTS: &str = "orders.order_key customers.customer_key";

fn name(ast: &Ast, relation: NodeId) -> String {
    ast.node(relation)
        .text_field("name")
        .unwrap_or("-")
        .to_owned()
}

fn side(side: &Side) -> String {
    let fields = side.key.iter().flatten().map(|(field, output)| {
        let output = output.as_deref().unwrap_or("-");
        format!("{field}:{output}")
    });
    format!("{}({})", side.place, fields.collect::<Vec<_>>().join(","))
}

/// The keys of a yes, or `! ` with the relations through which rows are repeated, and by what.
fn shown<R: Clone + Eq + Hash>(
    ast: &Ast,
    answer: &Answer<R>,
    raw: &dyn Fn(&R) -> NodeId,
    chain: &dyn Fn(&Repeats<R>) -> Vec<Repeats<R>>,
) -> String {
    let repeats = match answer {
        Ok(proof) => {
            let keys = proof
                .keys
                .iter()
                .map(|(source, key)| format!("{}.{}", ast.get(*source).name, ast.get(*key).name));
            return keys.collect::<Vec<_>>().join(" ");
        }
        Err(repeats) => chain(repeats),
    };
    let path = repeats.iter().map(|item| name(ast, raw(&item.relation)));
    let cause = match &repeats[repeats.len() - 1].cause {
        Cause::Joins {
            repeated,
            repeating,
        } => {
            let sides = |sides: &[Side]| sides.iter().map(side).collect::<Vec<_>>().join(" ");
            format!("{} for each {}", sides(repeated), sides(repeating))
        }
        Cause::Window(_) => "a total".to_owned(),
        Cause::Sets(places) => format!("sets {places:?}"),
        Cause::Input { .. } | Cause::Unknown => "unknown".to_owned(),
    };
    format!("! {}: {cause}", path.collect::<Vec<_>>().join(" > "))
}

/// `text` read as a file, without an error but that of the aggregates.
fn analyzed(text: &str) -> (Ast, Id<Script>, Arc<SemanticModel>) {
    let parsed = parse_source(&format!("{MODEL}{text}"), None);
    assert!(
        parsed.diagnostics.is_empty(),
        "{:?}\n{text}",
        parsed.diagnostics
    );
    let mut ast = parsed.nodes;
    let lowered = lower_file_relations(&mut ast, parsed.ast.expect("a script"));
    let script = lowered.unwrap_or_else(|_| panic!("{text}")).script;
    let result = analyze(&mut ast, script, None);
    let script = result.script.unwrap_or(script);
    let other: Vec<_> = (result.diagnostics.iter())
        .filter(|item| item.severity == Severity::Error && item.code != "PIE-S2381")
        .collect();
    assert!(other.is_empty(), "{other:?}\n{text}");
    (ast, script, Arc::clone(&result.model))
}

/// The answer to each aggregate of the last relation of `text`, read as a file.
fn file_answers(text: &str) -> Vec<String> {
    let (ast, script, model) = analyzed(text);
    let definition = match ast.get(script).definitions.last() {
        Some(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(*id),
        Some(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(*id),
        _ => panic!("{text}"),
    };
    let rows = FileRows::new(&ast, FileFacts::from(&*model), &[]);
    let reads = Default::default();
    let mut once = FileOnce::new(&ast, rows, &reads);
    let answers = once.answers(definition, &|_, _| None);
    let chain = |found: &Repeats<_>| once.chain(found).into_iter().cloned().collect();
    let raw = |relation: &Relation| match relation {
        Relation::SourceDef(id) => id.raw(),
        Relation::TableDef(id) => id.raw(),
        Relation::QueryDef(id) => id.raw(),
    };
    (answers.iter())
        .map(|(_, answer)| shown(&ast, answer, &raw, &chain))
        .collect()
}

/// The same of a project, or the code of the error that refuses the query.
fn project_answers(text: &str) -> Result<Vec<String>, String> {
    let (stages, completed) =
        Project::new("once", &[("main.pietto", &format!("{MODEL}{text}"))]).completed();
    let outputs = &completed.effective_outputs;
    let entry = outputs.entries.last().and_then(|entry| entry.concrete());
    let errors: Vec<_> = (completed.diagnostics.iter())
        .filter(|item| item.severity == Severity::Error)
        .collect();
    // The refusals of repeated rows alone leave the rows of the query known.
    let known = errors.iter().all(|item| item.code == "PIE-S2333");
    let Some(entry) = entry.filter(|_| known) else {
        let codes: Vec<_> = errors.iter().map(|item| &*item.code).collect();
        return Err(codes.join(" "));
    };
    assert_eq!(
        name(&stages.ast, occ_def_raw(&entry.owner().definition)),
        "q"
    );
    let mut reads = outputs.base.reads();
    let answers = reads.answers(
        &stages.ast,
        &outputs.base,
        Reader::Output(&entry),
        &|_| true,
        &|_, _| None,
    );
    let chain = |found: &Repeats<_>| reads.chain(found).into_iter().cloned().collect();
    Ok((answers.iter())
        .map(|(_, answer)| shown(&stages.ast, answer, &|relation| *relation, &chain))
        .collect())
}

fn check(cases: &[(&str, &[&str])]) {
    let mut wrong = Vec::new();
    for (text, expected) in cases {
        let found = file_answers(text);
        if found != *expected {
            wrong.push(format!(
                "{text}\n  found {found:#?}\n  expected {expected:#?}"
            ));
        }
        // A project refuses an aggregate over the JOIN rows of its own query.
        let project = project_answers(text).unwrap_or_else(|codes| {
            assert_eq!(codes, "PIE-S2333", "{text}");
            assert!(
                found.iter().any(|answer| answer.starts_with("! ")),
                "{text}"
            );
            found.clone()
        });
        if project != found {
            wrong.push(format!(
                "{text}\n  as a project {project:#?}\n  as a file {found:#?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// Of a project alone.
fn check_project(cases: &[(&str, Result<&[&str], &str>)]) {
    let mut wrong = Vec::new();
    for (text, expected) in cases {
        let found = project_answers(text);
        let expected = (expected.map_err(str::to_owned))
            .map(|answers| answers.iter().map(|item| (*item).to_owned()).collect());
        if found != expected {
            wrong.push(format!(
                "{text}\n  found {found:#?}\n  expected {expected:#?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// Of a file alone.
fn check_file(cases: &[(&str, &[&str])]) {
    let mut wrong = Vec::new();
    for (text, expected) in cases {
        let found = file_answers(text);
        if found != *expected {
            wrong.push(format!(
                "{text}\n  found {found:#?}\n  expected {expected:#?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// A total over the rows of several grouping sets counts each row once for each of them, and among
/// the rows of one set it asks what it asks of a plain GROUP BY over the keys of that set.
#[test]
fn a_total_reads_the_groups_of_one_grouping_set_at_a_time() {
    let cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "select s = sum(sold)",
            vec!["! q > t > $groups$t: sets [0, 1, 2]"],
        ),
        (
            "where not no_order\n    select s = sum(sold), p = sum(paid), k = sum(order_id)",
            vec!["", "customers.customer_key", "customers.customer_key"],
        ),
        (
            "where no_order == False\n    select s = sum(sold)",
            vec![""],
        ),
        (
            "where True == no_region\n    select s = sum(sold)",
            vec![""],
        ),
        (
            "where no_order\n    select s = sum(sold)",
            vec!["! q > t > $groups$t: sets [1, 2]"],
        ),
        (
            "where no_order and not no_region\n    select s = sum(sold), p = sum(paid)",
            vec!["", ""],
        ),
        (
            "where no_region\n    select s = sum(sold), p = sum(paid)",
            vec!["", ""],
        ),
        (
            "where order_id is None\n    select s = sum(sold)",
            vec!["! q > t > $groups$t: sets [1, 2]"],
        ),
        (
            "where order_id is not None\n    select s = sum(sold)",
            vec![""],
        ),
        (
            "where region == \"north\"\n    select s = sum(sold)",
            vec!["! q > t > $groups$t: sets [0, 1]"],
        ),
        (
            "where region is None and no_region\n    select s = sum(sold)",
            vec![""],
        ),
        (
            "where level == 1\n    select s = sum(sold), p = sum(paid)",
            vec!["", ""],
        ),
        (
            "where level == 0\n    select s = sum(sold), p = sum(paid)",
            vec!["", "customers.customer_key"],
        ),
        (
            "where level > 0\n    select s = sum(sold)",
            vec!["! q > t > $groups$t: sets [0, 1, 2]"],
        ),
        (
            "group by level\n    select level, s = sum(sold), p = sum(paid)",
            vec!["", "customers.customer_key"],
        ),
        (
            "group by no_order\n    select no_order, s = sum(sold)",
            vec!["! q > t > $groups$t: sets [1, 2]"],
        ),
        (
            "group by no_order, no_region\n    select no_order, no_region, s = sum(sold)",
            vec![""],
        ),
        (
            "group by order_id\n    select order_id, s = sum(sold)",
            vec!["! q > t > $groups$t: sets [1, 2]"],
        ),
        (
            "group by order_id, no_region\n    select order_id, s = sum(sold)",
            vec![""],
        ),
        (
            "group by region\n    select region, s = sum(sold)",
            vec!["! q > t > $groups$t: sets [0, 1, 2]"],
        ),
        (
            "select s = sum(sold if not no_order else 0), n = count(), m = max(sold), c = count(order_id), r = count(region)",
            vec![
                "",
                "customers.customer_key",
                "! q > t > $groups$t: sets [0, 1]",
            ],
        ),
        (
            "select region, s = sum(sold) window(partition by level), p = sum(sold) window(partition by region)",
            vec!["", "! q > t > $groups$t: sets [0, 1, 2]"],
        ),
    ];
    let table = "table t:\n    from facts\n    group by rollup(region, order_id)\n    select:\n        region\n        order_id\n        no_region = grouping(region)\n        no_order = grouping(order_id)\n        level = grouping_id(region, order_id)\n        sold = sum(qty)\n        paid = max(amount)\n\n";
    // Through another table, under other names.
    let renamed = "table u:\n    from t\n    where paid is not None\n    select region, order_id, no_region, no_order = no_order, level, sold, paid\n\n";
    for (tables, from) in [(table.to_owned(), "t"), (format!("{table}{renamed}"), "u")] {
        let texts: Vec<String> = (cases.iter())
            .map(|(reader, _)| format!("{tables}query q:\n    from {from}\n    {reader}\n"))
            .collect();
        let expected: Vec<Vec<String>> = (cases.iter())
            .map(|(_, found)| {
                let through = if from == "u" { "! q > u > " } else { "! q > " };
                found
                    .iter()
                    .map(|one| one.replace("! q > ", through))
                    .collect()
            })
            .collect();
        let expected: Vec<Vec<&str>> = (expected.iter())
            .map(|found| found.iter().map(String::as_str).collect())
            .collect();
        let of: Vec<(&str, &[&str])> = (texts.iter().zip(&expected))
            .map(|(text, found)| (text.as_str(), found.as_slice()))
            .collect();
        check_file(&of);
    }
}

/// Of an order whose line a test names.
const LINE_ONE: &str = "lines.line_key customers.customer_key";
const LINES_REPEAT: &str = "0(order_id:order_id,line_no:line_no)";

#[test]
fn a_total_through_a_table_asks_for_the_rows_behind_each_column() {
    let repeated = format!("! q > facts: 1(id:order_id) for each {LINES_REPEAT}");
    check(&[
        (
            "query q:\n    from facts\n    select n = sum(qty), m = avg(qty), k = count(qty)\n",
            &[FACTS, FACTS, FACTS],
        ),
        // The order that the line repeats, and its customer.
        (
            "query q:\n    from facts\n    select n = sum(amount)\n",
            &[&repeated],
        ),
        (
            "query q:\n    from facts\n    group by order_id\n    select order_id, n = sum(amount)\n",
            &[&repeated],
        ),
        // Both a line and its order: the line is there once.
        (
            "query q:\n    from facts\n    select n = sum(qty * fee)\n",
            &["customers.customer_key"],
        ),
        // Rows that the query names, and sets of values, are asked nothing.
        (
            "query q:\n    from facts\n    select n = count(), m = max(amount), k = count_distinct(amount), l = min(amount)\n",
            &[],
        ),
        // A name, a `let`, a filter and a second table hide nothing.
        (
            "table named:\n    from facts\n    let double = amount * 2\n    where qty > 1\n    select total = double, q = qty\n\nquery q:\n    from named\n    let t = total\n    select n = sum(t), m = sum(q)\n",
            &[&repeated.replace("q > ", "q > named > "), FACTS],
        ),
    ]);
}

#[test]
fn a_group_or_a_test_can_make_a_repeated_row_one_row_again() {
    let repeated = format!("! q > facts: 1(id:order_id) for each {LINES_REPEAT}");
    check(&[
        // Two levels: one row for each order.
        (
            "table each:\n    from facts\n    group by order_id\n    select order_id, amount = max(amount), qty = sum(qty), n = count()\n\nquery q:\n    from each\n    select a = sum(amount), b = sum(qty), c = sum(n)\n",
            &["", "", ""],
        ),
        // A group of the customer alone has one amount of several orders.
        (
            "table each:\n    from facts\n    group by customer_id\n    select customer_id, amount = max(amount)\n\nquery q:\n    from each\n    select a = sum(amount), b = sum(customer_id)\n",
            &["", ""],
        ),
        // The line whose number a test fixes is one of its order.
        (
            "query q:\n    from facts\n    where line_no == 1\n    select a = sum(amount)\n",
            &[LINE_ONE],
        ),
        (
            "table first:\n    from facts\n    select amount = amount if line_no == 1 else None, other = amount if line_no > 1 else None\n\nquery q:\n    from first\n    select a = sum(amount), b = sum(other)\n",
            &[LINE_ONE, &repeated.replace("q > ", "q > first > ")],
        ),
        (
            "query q:\n    from facts\n    select a = sum(f.amount for f in group if f.line_no == 1), b = sum(f.amount for f in group if f.line_no > 1)\n",
            &[LINE_ONE, &repeated],
        ),
        // The rows of the relation that a generator names, each counted as it is there.
        (
            "query q:\n    from facts\n    select a = sum(1 for f in group if f.amount > 5), b = sum(f.amount for f in group if f.qty > 1), c = sum(f.qty for f in group if f.line_no == 1)\n",
            &["", &repeated, FACTS],
        ),
        // The two-level route: each amount once for each order, whatever repeats it.
        (
            "table each:\n    from facts\n    group by order_id, customer_id, amount\n    select order_id, customer_id, amount, n = count()\n\ntable every:\n    from each\n    group by customer_id\n    select customer_id, amount = sum(amount)\n\nquery q:\n    from each\n    inner join every on every.customer_id == each.customer_id\n    select a = sum(each.amount), b = sum(every.amount)\n",
            &["", "! q: 1(customer_id:-) for each 0(order_id:-)"],
        ),
        // Each value of a conditional is added by itself, and what an expression reads as one.
        (
            "query q:\n    from facts\n    select a = sum(qty if fee > 5 else 0), b = sum(qty if fee > 5 else amount), c = sum(qty + amount)\n",
            &[FACTS, &repeated, "customers.customer_key"],
        ),
        (
            "table mixed:\n    from facts\n    select w = qty if fee > 5 else amount, v = qty if fee > 5 else 0, amount, high = 1 if qty > 5 else 2\n\nquery q:\n    from mixed\n    select a = sum(w), b = sum(v), c = sum(w * v), d = sum(w * amount), e = sum(amount * v), f = sum(amount * high)\n",
            &[
                &repeated.replace("q > ", "q > mixed > "),
                FACTS,
                // Where the constant stands, the other value is read alone.
                &repeated.replace("q > ", "q > mixed > "),
                &repeated.replace("q > ", "q > mixed > "),
                &repeated.replace("q > ", "q > mixed > "),
                &repeated.replace("q > ", "q > mixed > "),
            ],
        ),
        // A conditional within an expression, also as a `let`.
        (
            "table priced:\n    from facts\n    let part = qty if fee > 5 else fee\n    select w = amount * part, v = amount * (qty if qty > 5 else 1), u = amount * (1 + (2 if qty > 5 else 1))\n\nquery q:\n    from priced\n    select a = sum(w), b = sum(v), c = sum(u)\n",
            &[
                &repeated.replace("q > ", "q > priced > "),
                &repeated.replace("q > ", "q > priced > "),
                &repeated.replace("q > ", "q > priced > "),
            ],
        ),
        // A flag of an order is a value of the order.
        (
            "table flagged:\n    from facts\n    select high = 1 if amount > 5 else 0\n\nquery q:\n    from flagged\n    select a = sum(high)\n",
            &[&repeated.replace("q > ", "q > flagged > ")],
        ),
    ]);
}

#[test]
fn what_a_group_shows_of_a_field_that_its_keys_fix_is_that_field() {
    let repeated =
        |through: &str| format!("! q > {through} > facts: 1(id:order_id) for each {LINES_REPEAT}");
    let each = |keys: &str, value: &str| {
        format!(
            "table each:\n    from facts\n    group by {keys}\n    select {keys}, v = {value}, n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n"
        )
    };
    let beside = |key: &str, value: &str| {
        format!(
            "table each:\n    from lines\n    cross join notes\n    cross join orders\n    let part = {key}\n    group by part, lines.line_no\n    select v = {value}, n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n"
        )
    };
    // A key that a table before the JOIN computes.
    let cleaned = |tables: &str, value: &str| {
        format!(
            "table clean:\n    {tables}\n\ntable each:\n    from lines\n    inner join clean on clean.k == lines.order_id\n    group by clean.k, lines.qty\n    select v = {value}, n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n"
        )
    };
    let shown = "! q > each: 1() for each 0(order_id:-,line_no:-)";
    let matched = |kind: &str, group: &str| {
        format!(
            "table each:\n    from orders\n    {kind} join lines on lines.order_id == orders.id\n    group by {group}\n    select v = max(orders.fee), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n"
        )
    };
    let unmatched = "! q > each: 0(id:-) for each 1(order_id:-,line_no:-)";
    let defaulted = |value: &str| {
        format!(
            "table each:\n    from orders\n    inner join lines on lines.order_id == orders.id\n    let k = coalesce(orders.amount, lines.line_no)\n    group by k\n    select v = max(orders.amount), n = count()\n\ntable shown:\n    from each\n    select w = {value}\n\nquery q:\n    from shown\n    select a = sum(w)\n"
        )
    };
    let numbered = |key: &str| {
        format!(
            "table sold:\n    from facts\n    select k = {key} window(partition by order_id order by line_no), fee\n\ntable each:\n    from sold\n    group by k\n    select v = max(fee)\n\nquery q:\n    from each\n    select a = sum(v)\n"
        )
    };
    let staged = |key: &str, group: &str| {
        format!(
            "table staged:\n    from lines\n    select order_id, k = {key}\n\ntable sold:\n    from staged\n    inner join orders on orders.id == staged.order_id\n    select order_id = orders.id, k = staged.k, fee = orders.fee\n\ntable each:\n    from sold\n    group by {group}\n    select v = max(fee), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n"
        )
    };
    let weighed = "! q > each: 1() for each 0(order_id:-,line_no:-) 2(id:-)";
    let fee = "! q > each: 2(id:-) for each 0(order_id:-,line_no:-) 1()";
    check(&[
        // One group for each line, and `facts` has no other JOIN than its own.
        (
            &each("order_id, line_no", "max(amount)"),
            &[&repeated("each")],
        ),
        (
            &each("order_id, line_no, qty", "min(amount)"),
            &[&repeated("each")],
        ),
        // A line is in one group, whatever repeats it there.
        (&each("order_id, line_no", "max(qty)"), &[""]),
        // A total is a new value of its group, and so is the most of several amounts.
        (&each("order_id, line_no", "sum(amount)"), &[""]),
        (&each("customer_id", "max(amount)"), &[""]),
        // Each value of a conditional that the keys fix.
        (
            &each("order_id, line_no", "max(amount if qty > 1 else None)"),
            &[&repeated("each")],
        ),
        (
            &each("order_id, qty", "max(amount if line_no > 1 else line_no)"),
            &[&repeated("each")],
        ),
        (
            &each("order_id, qty", "min(line_no if amount > 1 else 0)"),
            &[""],
        ),
        (&each("order_id", "max(amount if qty > 1 else None)"), &[""]),
        // A key that can be None names one row where it is not, and one that is computed may.
        (&beside("notes.order_id", "max(notes.weight)"), &[weighed]),
        (
            &beside("coalesce(notes.order_id, 0)", "max(notes.weight)"),
            &[weighed],
        ),
        (&beside("orders.id * 2", "min(orders.fee)"), &[fee]),
        (
            &beside("orders.id if orders.fee > 5 else 0", "max(orders.fee)"),
            &[fee],
        ),
        (&beside("orders.id % 2", "max(orders.fee)"), &[""]),
        (&beside("orders.id * 2", "max(lines.qty)"), &[""]),
        (
            &beside("notes.order_id", "max(notes.weight)").replace(", lines.line_no", ""),
            &[""],
        ),
        // A conversion keeps the keys apart, and what gathers many of them does not.
        (&beside("Text(orders.id)", "max(orders.fee)"), &[fee]),
        (&beside("Float(orders.id)", "max(orders.fee)"), &[fee]),
        (&beside("Decimal(orders.id)", "max(orders.fee)"), &[fee]),
        (
            &beside(
                "concat(Text(orders.id), \"/\", Text(lines.qty))",
                "max(orders.fee)",
            ),
            &[fee],
        ),
        (&beside("abs(orders.id)", "max(orders.fee)"), &[fee]),
        // Only `/` of two Ints drops the fraction.
        (&beside("Float(orders.id) / 10", "max(orders.fee)"), &[fee]),
        (
            &beside("Decimal(orders.id) / 100", "max(orders.fee)"),
            &[fee],
        ),
        (&beside("(orders.id + 0.5) / 2", "max(orders.fee)"), &[fee]),
        (
            &beside("orders.id / abs(1.5 * lines.qty)", "max(orders.fee)"),
            &[fee],
        ),
        (
            &beside("round(Decimal(orders.id, 12, 2), 1)", "max(orders.fee)"),
            &[fee],
        ),
        (
            &beside(
                "upper(lower(trim(replace(lpad(Text(orders.id), 9, \"0\"), \"-\", \"\"))))",
                "max(orders.fee)",
            ),
            &[fee],
        ),
        (&beside("nullif(orders.id, 0)", "max(orders.fee)"), &[fee]),
        (&beside("days(orders.id)", "max(orders.fee)"), &[fee]),
        (
            &beside("total_seconds(-hours(orders.id))", "max(orders.fee)"),
            &[fee],
        ),
        (
            "shape Day:\n    day: Date\n    fee: Int\n    day_key = unique(day)\n\nsource days: Day = postgres.table(\"days\")\n\ntable each:\n    from lines\n    cross join days\n    let part = add_months(days.day, 1)\n    group by part, lines.line_no\n    select v = max(days.fee), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &["! q > each: 1(day:-) for each 0(order_id:-,line_no:-)"],
        ),
        (&beside("orders.id / 10", "max(orders.fee)"), &[""]),
        (&beside("Float(orders.id / 10)", "max(orders.fee)"), &[""]),
        (
            &beside("(orders.id if 1.5 > 1.2 else 0) / 10", "max(orders.fee)"),
            &[""],
        ),
        (&beside("orders.id > 10", "max(orders.fee)"), &[""]),
        (&beside("len(Text(orders.id))", "max(orders.fee)"), &[""]),
        (
            &beside("substr(Text(orders.id), 1, 2)", "max(orders.fee)"),
            &[""],
        ),
        // A table before the JOIN computes the key, though it repeats nothing itself.
        (
            &cleaned(
                "from notes\n    select k = coalesce(order_id, 0), weight",
                "max(clean.weight)",
            ),
            &[shown],
        ),
        (
            &cleaned(
                "from notes\n    let whole = order_id * 2\n    where order_id is not None\n    select k = -whole, weight",
                "max(clean.weight)",
            ),
            &[shown],
        ),
        (
            &cleaned(
                "from notes\n    select k = coalesce(order_id, 0) % 10, weight",
                "max(clean.weight)",
            ),
            &[""],
        ),
        (
            &cleaned(
                "from events\n    select k = coalesce(ref, 0), weight = points",
                "max(clean.weight)",
            ),
            &[""],
        ),
        // So does one that groups by the key, and one that numbers its rows.
        (
            &cleaned(
                "from lines\n    group by order_id\n    select k = order_id * 1, weight = sum(qty)",
                "max(clean.weight)",
            ),
            &[shown],
        ),
        (
            &cleaned(
                "from orders\n    select k = id * 1, weight = row_number() window(order by id)",
                "max(clean.weight)",
            ),
            &[&shown.replace("1()", "1(weight:-)")],
        ),
        // One on the other side of the JOIN than the field, as an earlier table names its rows.
        (
            &staged("Text(line_no)", "k, order_id"),
            &["! q > each > sold: 1(id:order_id) for each 0()"],
        ),
        (
            &staged("concat(Text(order_id), \"/\", Text(line_no))", "k"),
            &["! q > each > sold: 1(id:order_id) for each 0()"],
        ),
        (&staged("Text(order_id)", "k"), &[""]),
        (&staged("line_no % 10", "k"), &[""]),
        // A key fixes the fee in the rows where the JOIN matches.
        (&matched("right", "lines.order_id, lines.qty"), &[unmatched]),
        (&matched("full", "lines.order_id, lines.qty"), &[unmatched]),
        (&matched("left", "lines.order_id, lines.qty"), &[unmatched]),
        (&matched("right", "lines.line_no, lines.qty"), &[""]),
        (&matched("full", "orders.id"), &[""]),
        // What the aggregate shows is of a row that passes its test, by the fields before GROUP BY.
        (
            &each("order_id, qty", "max(amount if line_no == 1 else None)"),
            &["lines.line_key"],
        ),
        (
            "table numbered:\n    from facts\n    select order_id, qty, amount, n = line_no % 2\n\ntable each:\n    from numbered\n    group by order_id, qty\n    select order_id, qty, v = max(amount if n == 1 else None), n = row_number() window(partition by order_id order by qty)\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &[&repeated("each > numbered")],
        ),
        // `coalesce(amount, line_no)` is the amount where there is one, and no order without one is
        // in one group.
        (&defaulted("v"), &[""]),
        (
            &defaulted("1 if v is None else 0"),
            &[&unmatched.replace("q >", "q > shown >")],
        ),
        // A group has the most of its fields that are not None, not those of each of its rows.
        (
            "table each:\n    from lines\n    cross join notes\n    let part = coalesce(notes.order_id, lines.line_no)\n    group by part\n    select k = max(notes.order_id), w = max(notes.weight), n = count()\n\ntable again:\n    from each\n    group by k\n    select v = max(w)\n\nquery q:\n    from again\n    select a = sum(v)\n",
            &["! q > again > each: 1() for each 0(order_id:-,line_no:-)"],
        ),
        // An order without a line has no number to JOIN by, and stands alone too.
        (
            "table first:\n    from orders\n    left join lines on lines.order_id == orders.id and lines.line_no == 1\n    select order_id = lines.order_id, fee = orders.fee\n\ntable each:\n    from orders\n    right join first on first.order_id == orders.id\n    group by orders.id\n    select v = max(first.fee), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &[""],
        ),
        // A test of two fields of one side of the JOIN names neither.
        (
            "table each:\n    from lines\n    inner join notes on notes.weight == lines.qty\n    right join orders on orders.customer_id == notes.weight and lines.line_no == notes.order_id\n    group by orders.id, lines.line_no\n    select v = max(orders.fee), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &["! q > each: 2(id:-) for each 0(order_id:-,line_no:-) 1()"],
        ),
        // Where the JOIN matches nothing the key is the order, though it never is elsewhere.
        (
            "table each:\n    from lines\n    right join orders on orders.id == lines.order_id\n    let k = coalesce(lines.line_no, orders.id)\n    group by k\n    select v = max(orders.fee), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &["! q > each: 1(id:-) for each 0(order_id:-,line_no:-)"],
        ),
        (
            "table sold:\n    from lines\n    right join orders on orders.id == lines.order_id\n    select k = coalesce(lines.line_no, orders.id), fee = orders.fee\n\ntable each:\n    from sold\n    group by k\n    select v = max(fee), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &["! q > each > sold: 1(id:-) for each 0(order_id:-,line_no:-)"],
        ),
        // One JOIN on, by what an input fixes that another key leads to.
        (
            "table named:\n    from lines\n    select p = order_id * 1, l = line_no * 1, qty\n\ntable paid:\n    from orders\n    select k = id * 1, v = customer_id\n\ntable each:\n    from named\n    inner join paid on paid.v == named.l\n    group by named.p, paid.k\n    select v = max(named.qty)\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &["! q > each: 0() for each 1()"],
        ),
        // And a key that is the `max` of what the group before fixes.
        (
            "table sold:\n    from facts\n    group by order_id, line_no\n    select k = max(order_id), fee = max(fee), qty = max(qty)\n\ntable each:\n    from sold\n    group by k, qty\n    select v = max(fee)\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &[&repeated("each > sold")],
        ),
        (
            "table sold:\n    from facts\n    group by order_id, line_no\n    select k = max(order_id), fee = max(fee), qty = max(qty)\n\ntable each:\n    from sold\n    group by k\n    select v = max(fee)\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &[""],
        ),
        // A window shows the key of its row, and the second value of a frame may be none.
        (&numbered("first_value(order_id)"), &[""]),
        (
            &numbered("nth_value(order_id, 2)"),
            &[
                "! q > each > sold > facts: 1(id:order_id) for each 0(order_id:order_id,line_no:line_no)",
            ],
        ),
        // Whether any row passes a test.
        (
            "table each:\n    from facts\n    group by order_id, line_no\n    select paid = any(f.amount > 5 for f in group), many = any(f.qty > 5 for f in group), n = count()\n\ntable marked:\n    from each\n    select paid = 1 if paid else 0, many = 1 if many else 0\n\nquery q:\n    from marked\n    select a = sum(paid), b = sum(many)\n",
            &[&repeated("marked > each"), ""],
        ),
        // What an earlier table shows of it, and a second table of groups.
        (
            "table u:\n    from facts\n    select order_id, qty, x = amount if line_no > 1 else None, y = amount if line_no > 1 else line_no, z = fee\n\ntable every:\n    from u\n    group by order_id, qty\n    select x = max(x), y = min(y), z = max(z), n = count()\n\nquery q:\n    from every\n    select a = sum(x), b = sum(y), c = sum(z)\n",
            &[
                &repeated("every > u"),
                &repeated("every > u"),
                &repeated("every > u"),
            ],
        ),
        (
            "table u:\n    from facts\n    select order_id, x = qty if line_no > 1 else None\n\ntable every:\n    from u\n    group by order_id\n    select x = max(x)\n\nquery q:\n    from every\n    select a = sum(x)\n",
            &[""],
        ),
        (
            "table named:\n    from facts\n    let kept = amount if qty > 1 else 0\n    select order_id, line_no, kept\n\ntable each:\n    from named\n    group by order_id, line_no\n    select order_id, line_no, v = max(kept)\n\ntable again:\n    from each\n    group by order_id, line_no\n    select line_no, v = min(v)\n\nquery q:\n    from again\n    select a = sum(v)\n",
            &[&repeated("again > each > named")],
        ),
    ]);
}

/// A group behind one JOIN of any kind by the key of either side, or by both: each order stands in
/// one group with its lines, or in one without any.
#[test]
fn a_group_by_either_key_of_a_join_shows_each_row_once() {
    let of = |[from, kind, key, more]: [&str; 4], value: &str| {
        let other = if from == "orders" { "lines" } else { "orders" };
        let (key, lets) = if key.contains('(') {
            ("k", format!("    let k = {key}\n"))
        } else {
            (key, String::new())
        };
        format!(
            "table each:\n    from {from}\n    {kind} join {other} on lines.order_id == orders.id\n{lets}    group by {key}{more}\n    select v = {value}, n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n"
        )
    };
    // The same behind a table that has the rows of the JOIN.
    let staged = |form: [&str; 4]| {
        let text = of(form, "max(orders.fee)");
        let (join, group) = text.split_at(text.find("orders.id\n").unwrap() + 10);
        let group = group.replace("orders.", "").replace("lines.", "");
        format!(
            "{}    select id = orders.id, order_id = lines.order_id, qty = lines.qty, fee = orders.fee\n\ntable each:\n    from sold\n{group}",
            join.replace("table each", "table sold")
        )
    };
    let keys = [
        "orders.id",
        "lines.order_id",
        "coalesce(orders.id, lines.order_id)",
        "coalesce(lines.order_id, orders.id)",
        "coalesce(lines.order_id, 0)",
        "Text(lines.order_id)",
    ];
    for from in ["orders", "lines"] {
        for kind in ["inner", "left", "right", "full"] {
            for key in keys {
                let form = [from, kind, key, ""];
                check(&[
                    (&of(form, "max(orders.fee)"), &[""]),
                    (&staged(form), &[""]),
                    // Two aggregates may show two orders, each of which is there once.
                    (&of(form, "max(orders.fee) - min(orders.amount)"), &[""]),
                ]);
                // A group for each quantity shows the order once more.
                let form = [from, kind, key, ", lines.qty"];
                for (text, through) in [
                    (of(form, "max(orders.fee)"), "each: "),
                    (staged(form), "each > sold: "),
                ] {
                    let found = file_answers(&text);
                    let refused = format!("! q > {through}");
                    assert!(found[0].starts_with(&refused), "{found:?}\n{text}");
                    assert_eq!(project_answers(&text), Ok(found), "{text}");
                }
            }
        }
    }
}

/// The value of a function that gives None for None is that of its argument, which is None where a
/// LEFT JOIN finds no row: each function of the catalog, so that a new one is here or names why not.
#[test]
fn a_function_of_a_missing_value_shows_no_row() {
    let column = |kind: &str| match kind {
        "Text" => "items.t",
        "Decimal" => "items.d",
        "Timestamp" => "items.at",
        "Date" => "items.day",
        "Int" => "items.n",
        "Instant" => "items.moment",
        "Duration" => "items.at - items.at",
        _ => panic!("a column of {kind} here"),
    };
    let constant = |kind: &str| match kind {
        "Text" => "\"a\"",
        "Int" => "1",
        _ => panic!("a constant of {kind} here"),
    };
    let mut calls: Vec<String> = Vec::new();
    for function in BUILTIN_FUNCTIONS.values() {
        let kinds = &function.parameter_types;
        let rest = kinds
            .iter()
            .skip(1)
            .map(|kind| match function.name.as_str() {
                "local" => "\"UTC\"",
                _ => constant(kind),
            });
        let arguments: Vec<_> = std::iter::once(column(&kinds[0])).chain(rest).collect();
        calls.push(format!("{}({})", function.name, arguments.join(", ")));
    }
    for name in SPECIAL_BUILTIN_FUNCTION_NAMES {
        calls.push(match *name {
            "year" | "month" | "day" | "quarter" | "weekday" | "day_of_year" | "iso_year"
            | "iso_week" => format!("{name}(items.day)"),
            "sign" => "sign(items.n)".to_owned(),
            "months_between" => "months_between(items.day, items.day)".to_owned(),
            "round" => "round(items.d, 1)".to_owned(),
            "date_trunc" => "date_trunc(\"month\", items.at)".to_owned(),
            "concat" => "concat(items.t, \"a\")".to_owned(),
            "nullif" => "nullif(items.n, 1)".to_owned(),
            "instant" => "instant(items.at, \"UTC\")".to_owned(),
            "date_bin" => "date_bin(minutes(5), items.at)".to_owned(),
            // These have a value for None.
            "coalesce" | "same_value" | "now" | "grouping" | "grouping_id" => continue,
            _ => panic!("a call of {name} here"),
        });
    }
    let named = |of: &dyn Fn(usize, &String) -> String| {
        let named = calls.iter().enumerate().map(|(at, call)| of(at, call));
        named.collect::<Vec<_>>().join(", ")
    };
    let shape = "shape Item:\n    order_id: Int\n    line_no: Int\n    n: Int\n    t: Text\n    d: Decimal(10, 2)\n    at: Timestamp\n    moment: Instant\n    day: Date\n    item_key = unique(order_id, line_no)\n\nsource items: Item = postgres.table(\"items\")\n\n";
    let text = format!(
        "{shape}table t:\n    from orders\n    left join items on items.order_id == orders.id\n    select {}\n\nquery q:\n    from t\n    select {}\n",
        named(&|at, call| format!("v{at} = {call}")),
        named(&|at, _| format!("n{at} = count(v{at})")),
    );
    let expected = vec!["orders.order_key"; calls.len()];
    check(&[(&text, &expected)]);
}

/// A row with 0 leaves the `sum` of a column as it is, as one with None does: for the orders
/// without a line, or a line without its order, that is what a flag may show.
#[test]
fn a_sum_of_a_column_takes_a_zero_for_no_row() {
    let of = |join: &str, tables: usize, value: &str, reader: &str| {
        let again = "table again:\n    from sales\n    select customer_id, total\n\n";
        let (again, last) = [("", "sales"), (again, "again")][tables - 1];
        format!(
            "table sales:\n    from orders\n    {join} join lines on lines.order_id == orders.id\n    select customer_id = orders.customer_id, total = {value}\n\n{again}query q:\n    from {last}\n{reader}"
        )
    };
    let grouped = |total: &str| format!("    group by customer_id\n    select a = {total}\n");
    let sum = grouped("sum(total)");
    let answer = |text: &str| {
        let found = file_answers(text);
        assert_eq!(project_answers(text), Ok(found.clone()), "{text}");
        assert_eq!(found.len(), 1, "{text}");
        !found[0].starts_with("! ")
    };
    let zeros = [
        "1 if lines.qty > 0 else 0",
        "2 if lines.qty > 10 else 1 if lines.qty > 0 else 0",
        "1 if lines.qty > 10 else 1 if lines.qty > 0 else None",
        "(1 if lines.qty > 3 else 2) if lines.qty is not None else 0",
        "0 if lines.qty is None else 1 if lines.qty > 3 else 2",
        "coalesce(1 if lines.qty > 3 else 2 if lines.qty > 1 else None, 0)",
        "0 if lines.qty is None else 1",
        "1 if lines.order_id is not None else 0",
        "coalesce(1 if lines.qty > 0 else None, 0)",
        "coalesce(1.5 if lines.qty > 0 else None, 0.0)",
        "nullif(1 if lines.qty > 0 else 0, lines.qty)",
        "lines.qty if lines.qty > 5 else (1 if lines.qty > 0 else 0)",
    ];
    for join in ["left", "right", "full"] {
        for tables in [1, 2] {
            for value in zeros {
                let text = of(join, tables, value, &sum);
                assert!(answer(&text), "{text}");
            }
        }
    }
    let flag = "1 if lines.qty > 0 else 0";
    // Through the rows of a set, and beside another table.
    let sales = of("left", 1, flag, &sum);
    for between in [
        "table other:\n    from notes\n    select customer_id = order_id, total = weight\n\ntable both:\n    union all sales, other\n\nquery q:\n    from both\n",
        "table both:\n    from sales\n    inner join customers on customers.id == sales.customer_id\n    select customer_id, total\n\nquery q:\n    from both\n",
        "query q:\n    from sales\n    left join customers on customers.id == sales.customer_id\n",
    ] {
        let text = sales.replace("query q:\n    from sales\n", between);
        // A file has no sets.
        let found = project_answers(&text).unwrap_or_default();
        assert!(found.len() == 1 && !found[0].starts_with("! "), "{text}");
    }
    let refused = [
        // Another number is one of each order without a line.
        ("2 if lines.qty > 0 else 1", sum.clone()),
        (
            "2 if lines.qty > 10 else 1 if lines.qty > 0 else 3",
            sum.clone(),
        ),
        ("0 if lines.qty > 0 else 1", sum.clone()),
        ("coalesce(1 if lines.qty > 0 else None, 2)", sum),
        // To these a 0 is a value.
        (flag, grouped("avg(total)")),
        (flag, grouped("count(total)")),
        (flag, grouped("stddev(total)")),
        (flag, grouped("sum(total + 1)")),
        (
            flag,
            grouped("sum(total if customer_id > 1 else total + 1)"),
        ),
        (
            flag,
            "    select a = sum(total) window(partition by customer_id)\n".to_owned(),
        ),
    ];
    for (value, reader) in &refused {
        for (join, passes) in [("left", false), ("full", false), ("right", true)] {
            for tables in [1, 2] {
                let text = of(join, tables, value, reader);
                assert_eq!(answer(&text), passes, "{text}");
            }
        }
    }
}

#[test]
fn each_nonzero_branch_needs_the_same_line() {
    let mut wrong = Vec::new();
    for join in [
        "orders\n    left join lines",
        "lines\n    right join orders",
        "orders\n    full join lines",
    ] {
        let ladder = |depth: usize| -> String {
            (1..=depth)
                .rev()
                .map(|i| format!("{i} if lines.qty > {i} else "))
                .collect()
        };
        for prefix in [
            "2 if lines.qty > 10 else 1 if lines.line_no > 0 else ",
            "2 if lines.qty is not None else 1 if lines.line_no is not None else ",
            &ladder(8),
            &ladder(9),
        ] {
            for (last, once) in [
                ("0", true),
                ("None", true),
                ("3", false),
                ("1 if lines.line_no is None else 0", false),
            ] {
                let text = format!(
                    "table sales:\n    from {join} on orders.id == lines.order_id\n    select customer_id, total = {prefix}{last}\n\nquery q:\n    from sales\n    group by customer_id\n    select a = sum(total)\n"
                );
                let found = file_answers(&text);
                assert_eq!(project_answers(&text), Ok(found.clone()), "{text}");
                assert_eq!(found.len(), 1, "{text}");
                if found[0].starts_with("! ") == once {
                    wrong.push(format!("{text}  found {found:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

#[test]
fn a_value_beside_a_constant_is_read_alone() {
    let repeated = format!("! q > t > facts: 1(id:order_id) for each {LINES_REPEAT}");
    let of = |value: &str| {
        format!(
            "table t:\n    from facts\n    select v = {value}, high = 1 if qty > 5 else 0, amount, qty\n\nquery q:\n    from t\n    select a = sum(v)\n"
        )
    };
    // As many values as a table of rates, and more, by names that hold 60 each.
    let choices = |field: &str, count: usize| {
        let each = |name: usize| {
            let first = 60 * name;
            let tests = (first..count.min(first + 60))
                .map(|at| format!("{field} * {} if line_no == {at} else ", at + 2));
            let last = if name == 0 {
                field.to_owned()
            } else {
                format!("l{}", name - 1)
            };
            format!("    let l{name} = {}{last}\n", tests.collect::<String>())
        };
        let names = count.div_ceil(60);
        let lets: String = (0..names).map(each).collect();
        of(&format!("l{}", names - 1)).replace("    select v", &format!("{lets}    select v"))
    };
    let flagged = |value: &str| {
        format!(
            "table flags:\n    from lines\n    select order_id, line_no, qty, air = 1 if line_no > 1 else 0, part = qty if line_no > 1 else 1, kept = qty if line_no > 1 else None, some = coalesce(qty, 1)\n\ntable f:\n    from flags\n    inner join orders on orders.id == flags.order_id\n    select v = {value}\n\nquery q:\n    from f\n    select a = sum(v)\n"
        )
    };
    // Lines without a quantity, each once for each line of its order.
    let noted = |value: &str| {
        format!(
            "table flags:\n    from lines\n    let others = lines\n    inner join others on others.order_id == lines.order_id\n    where lines.qty is None\n    select lines.order_id, some = coalesce(lines.qty, 1)\n\ntable f:\n    from flags\n    inner join orders on orders.id == flags.order_id\n    select v = {value}\n\nquery q:\n    from f\n    select a = sum(v)\n"
        )
    };
    let of_order = "! q > f: 1(id:-) for each 0(order_id:-,line_no:-)".to_owned();
    // The line that follows each, whose fields are missing for the last one of an order.
    let next = |count: usize, more: &str| {
        let defaults: String = (0..count)
            .map(|at| format!("coalesce(next.qty + {at}, {at}) + "))
            .collect();
        format!(
            "table t:\n    from orders\n    let next = lines\n    inner join lines on lines.order_id == orders.id\n    left join next on next.order_id == lines.order_id and next.line_no == lines.line_no + 1\n    select v = {defaults}{more}\n\nquery q:\n    from t\n    select a = sum(v)\n"
        )
    };
    let of_next =
        "! q > t: 0(id:-) for each 1(order_id:-,line_no:-) 2(order_id:-,line_no:-)".to_owned();
    let pairs = |last: &str| {
        format!(
            "table t:\n    from lines\n    inner join orders on orders.id == lines.order_id\n    select v = lines.qty if lines.line_no > 3 else lines.line_no if lines.line_no > 2 else {last}, w = orders.fee if lines.qty > 3 else orders.amount if lines.qty > 2 else orders.customer_id\n\nquery q:\n    from t\n    select a = sum(v * w)\n"
        )
    };
    let named = |shown: &str| {
        format!(
            "table t:\n    from facts\n    let base = fee if line_no < 9 else 0\n    let net = base * 1 if line_no < 50 else 0\n    select v = {shown}\n\nquery q:\n    from t\n    select a = sum(v)\n"
        )
    };
    check(&[
        (&of("amount if qty > 5 else 0"), &[&repeated]),
        (&of("amount * (1 if qty > 5 else 0)"), &[&repeated]),
        (&of("amount * (qty if line_no > 5 else 1)"), &[&repeated]),
        (&of("fee + (qty if line_no > 3 else 0)"), &[&repeated]),
        (
            &of("(qty if line_no > 3 else 0) + (fee if line_no > 1 else 0)"),
            &[&repeated],
        ),
        // A line in every row, and in every row that counts.
        (
            &of("fee + (qty if line_no > 3 else line_no)"),
            &["customers.customer_key"],
        ),
        (&of("qty * (1 if amount > 5 else 0)"), &[FACTS]),
        (
            &of("(qty if fee > 5 else 0) - (qty if fee > 9 else line_no)"),
            &[FACTS],
        ),
        // A flag of the line in the table counts the amount for each line.
        (
            &of("0").replace(
                "sum(v)",
                "sum(amount * high), b = sum(qty * high), c = sum(high)",
            ),
            &[&repeated, FACTS, FACTS],
        ),
        // So does one that stands within an expression of constants.
        (&of("2 * (1 if amount > 5 else 0) - 1"), &[&repeated]),
        (&of("2 * (1 if qty > 5 else 0) - 1"), &[FACTS]),
        // More combinations than are asked about: one column alone must do, in every row.
        (&pairs("lines.order_id"), &["orders.order_key"]),
        (&pairs("1"), &[&of_order.replace("> f", "> t")]),
        // A flag that a table before the JOIN or behind it shows, or a choice with a constant.
        (&flagged("orders.fee * flags.air"), &[&of_order]),
        (&flagged("orders.fee + flags.air"), &[&of_order]),
        (&flagged("orders.fee * flags.part"), &[&of_order]),
        (
            &flagged("(orders.fee if flags.qty > 0 else 0) + flags.part"),
            &[&of_order],
        ),
        (&flagged("orders.fee * flags.qty"), &[""]),
        (&flagged("flags.qty * flags.air"), &["orders.order_key"]),
        (&flagged("flags.air"), &["orders.order_key"]),
        (
            &of("amount, part = qty if line_no > 1 else 1").replace(
                "query q:\n    from t\n",
                "table u:\n    from t\n    select v = (amount if qty > 0 else 0) + part\n\nquery q:\n    from u\n",
            ),
            &[&repeated.replace("> t", "> u > t")],
        ),
        // None is no constant: such a row adds nothing.
        (&flagged("orders.fee * flags.kept"), &[""]),
        (
            &flagged("orders.fee * (flags.qty if flags.qty > 1 else None)"),
            &[""],
        ),
        (
            &flagged("orders.fee * abs(flags.qty if flags.qty > 1 else None)"),
            &[""],
        ),
        (
            &flagged("orders.fee * Float(round(Decimal(flags.qty if flags.qty > 1 else None), 1))"),
            &[""],
        ),
        (
            &flagged("orders.fee * len(concat(\"a\", Text(flags.qty if flags.qty > 1 else None)))"),
            &[""],
        ),
        (
            &flagged("orders.fee * nullif(flags.qty if flags.qty > 1 else None, 5)"),
            &[""],
        ),
        (
            &flagged("orders.fee * nullif(orders.id, flags.qty if flags.qty > 1 else None)"),
            &[&of_order],
        ),
        (
            &flagged("orders.fee * nullif(flags.qty if flags.qty > 1 else 1, 5)"),
            &[&of_order],
        ),
        (
            &flagged("orders.fee * abs(flags.qty if flags.qty > 1 else 1)"),
            &[&of_order],
        ),
        (
            &flagged("orders.fee * coalesce(flags.qty if flags.qty > 1 else None, 1)"),
            &[&of_order],
        ),
        // A default stands in the row whose value it replaces, but it is none of a row alone.
        (&flagged("orders.fee * coalesce(flags.qty, 1)"), &[""]),
        (&flagged("orders.fee * flags.some"), &[""]),
        // What stands behind a value that is never None is never there.
        (&flagged("coalesce(flags.line_no, orders.fee)"), &["orders.order_key"]),
        (&flagged("coalesce(flags.qty, orders.fee)"), &[&of_order]),
        (&flagged("orders.fee - flags.some * 2"), &[""]),
        (&noted("orders.fee * flags.some"), &["! q > f: 1(id:-) for each 0()"]),
        (&noted("flags.some"), &["orders.order_key"]),
        // So does each of many, more than are combined: the sum of all is one value of the line.
        (&next(40, "1"), &["lines.line_key orders.order_key"]),
        (&next(200, "1"), &["lines.line_key orders.order_key"]),
        (&next(1, "coalesce(orders.amount, 0)"), &[&of_next]),
        (&next(40, "coalesce(orders.amount, 0)"), &[&of_next]),
        (&next(40, "lines.qty"), &["lines.line_key orders.order_key"]),
        // The test of a constant reads the row that has it, also by a flag.
        (
            &flagged("1 if flags.air == 1 and orders.fee > 5 else 0"),
            &[""],
        ),
        (
            &flagged("orders.fee, air = flags.air").replace(
                "query q:\n    from f\n",
                "table u:\n    from f\n    select v = 1 if air == 1 and v > 5 else 0\n\nquery q:\n    from u\n",
            ),
            &[""],
        ),
        (
            &flagged("orders.fee, id = orders.id, air = flags.air").replace(
                "query q:\n    from f\n",
                "table u:\n    from f\n    inner join notes on notes.order_id == f.id\n    select v = 1 if f.air == 1 and f.v > 5 else 0\n\nquery q:\n    from u\n",
            ),
            &["notes.note_key"],
        ),
        (
            &flagged("1 if (1 if orders.fee > 5 else 0) == 1 else 0"),
            &[&of_order],
        ),
        (
            "table flags:\n    from lines\n    select order_id, qty, part = qty if line_no > 1 else 1\n\ntable f:\n    from flags\n    select v = part * sum(qty) window(partition by order_id), w = qty * sum(qty) window(partition by order_id)\n\nquery q:\n    from f\n    select a = sum(v), b = sum(w)\n",
            &["! q > f > $windows$f: a total", ""],
        ),
        // A choice within a sum within a choice, by the names of others.
        (&named("coalesce(net, 0)"), &[&repeated]),
        (&named("net"), &[&repeated]),
        (&choices("amount", 70), &[&repeated]),
        (&choices("qty", 70), &[FACTS]),
        (&choices("amount", 300), &[&repeated]),
        (&choices("qty", 300), &[FACTS]),
        // One of them, far from both ends, is another, which one line of the order adds.
        (
            &choices("qty", 300).replace("qty * 152", "amount * 152"),
            &["orders.order_key customers.customer_key lines.line_key"],
        ),
    ]);
}

#[test]
fn many_choices_through_many_tables_ask_for_each_column_once() {
    // Each question about one column of the last table would lead to as many as there are sets of
    // the columns of the first, and take minutes.
    let mut text = String::new();
    for table in 0..6 {
        let from = if table == 0 {
            "facts".to_owned()
        } else {
            format!("t{}", table - 1)
        };
        let column = |at: usize| {
            if table == 0 {
                ["qty", "line_no"][at % 2].to_owned()
            } else {
                format!("c{}", at % 12)
            }
        };
        text += &format!("table t{table}:\n    from {from}\n    select:\n        line_no\n");
        for at in 0..12 {
            let [a, b, c, d] = [at + 1, at + 5, 3 * at + 2, 7 * at + 3].map(column);
            text += &format!(
                "        c{at} = ({a} if line_no > {at} else {b}) + ({c} if line_no > 2 else {d})\n"
            );
        }
        text += "\n";
    }
    let sums: Vec<_> = (0..12).map(|at| format!("s{at} = sum(c{at})")).collect();
    text += &format!("query q:\n    from t5\n    select {}\n", sums.join(", "));
    assert_eq!(file_answers(&text), [FACTS; 12]);
    assert_eq!(project_answers(&text), Ok(vec![FACTS.to_owned(); 12]));
    // Each `max` behind a key that can be None, or is computed, has two readings: a value of
    // months would be asked about in as many ways as there are sets of them.
    let months = |key: &str, group: &str, value: &dyn Fn(usize) -> String| {
        let of = |item: &dyn Fn(usize) -> String, by: &str| {
            (0..24).map(item).collect::<Vec<_>>().join(by)
        };
        format!(
            "table wide:\n    from lines\n    inner join notes on notes.order_id == lines.order_id\n    select code = notes.order_id, line_no = lines.line_no, qty = lines.qty, {}\n\ntable each:\n    from wide\n    let part = {key}\n    {group}select {}, total = {}\n\nquery q:\n    from each\n    select a = sum({}), b = sum(total)\n",
            of(&|at| format!("m{at} = notes.weight + {at}"), ", "),
            of(&|at| format!("m{at} = {}", value(at)), ", "),
            of(value, " + "),
            of(&|at| format!("m{at}"), " + "),
        )
    };
    let repeated = "! q > each > wide: 1() for each 0(order_id:code,line_no:line_no)";
    let by_window = "! q > each > $windows$each";
    let most = |at| format!("max(m{at})");
    let shown = |at| format!("max(m{at}) window(partition by part)");
    let of_rows = format!("{by_window}{}", repeated.trim_start_matches("! q > each"));
    let of_window = format!("{by_window}: a total");
    for (key, shown_by) in [("code", &of_rows), ("code * 2", &of_window)] {
        check(&[
            (&months(key, "group by part\n    ", &most), &["", ""]),
            (
                &months(key, "group by part, qty\n    ", &most),
                &[repeated, repeated],
            ),
            // The quantity of the line that a group has is there once, beside the others too.
            (
                &months(key, "group by part, line_no\n    ", &most)
                    .replace("total = ", "own = max(qty), total = ")
                    .replace("), b = sum(total)", " + own), b = sum(total + own)"),
                &["", ""],
            ),
            (&months(key, "", &shown), &[shown_by, shown_by]),
        ]);
    }
}

#[test]
fn a_table_that_reads_another_twice_has_no_more_keys_than_it() {
    let keys = |tables: usize| {
        let mut text = String::new();
        for table in 0..tables {
            let from = if table == 0 {
                "facts".to_owned()
            } else {
                format!("t{}", table - 1)
            };
            text += &format!(
                "table t{table}:\n    from {from}\n    let o = {from}\n    left join o on o.order_id == {from}.order_id\n    select:\n        order_id = {from}.order_id\n        line_no = {from}.line_no\n        qty = o.qty\n        fee = o.fee\n        amount = {from}.amount\n        n{table} = row_number() window(partition by {from}.order_id order by {from}.line_no, o.line_no, o.qty)\n    qualify n{table} == 1\n\n"
            );
        }
        text += &format!(
            "query q:\n    from t{}\n    select a = sum(fee)\n",
            tables - 1
        );
        let (ast, script, model) = analyzed(&text);
        let table = ast.get(script).definitions.iter().rev().nth(1);
        let Some(Definition::TableDef(table)) = table else {
            panic!("{text}");
        };
        let mut rows = FileRows::new(&ast, FileFacts::from(&*model), &[]);
        let rows = Relations::rows(&mut rows, &ast, &Relation::TableDef(*table));
        rows.expect("known rows").rules.len()
    };
    // A rule for each set of the fields that a longer chain shows would double them.
    assert_eq!(keys(2), keys(9));
}

#[test]
fn a_proof_holds_for_every_value_that_a_literal_may_be_bound_to() {
    let noted = |test: &str| {
        format!(
            "table noted:\n    from orders\n    left join lines on lines.order_id == orders.id\n    where {test}\n    select fee = orders.fee\n\nquery q:\n    from noted\n    select a = sum(fee)\n"
        )
    };
    let repeated = "! q > noted: 0(id:-) for each 1(order_id:-,line_no:-)";
    check(&[
        (
            &noted("(lines.qty > 5 and lines.qty < 3) or lines.order_id is None"),
            &[repeated],
        ),
        (&noted("1 == 2 or lines.order_id is None"), &[repeated]),
        (&noted("lines.order_id is None"), &[""]),
        (&noted("lines.order_id is None and orders.fee > 5"), &[""]),
    ]);
}

#[test]
fn a_window_reads_the_rows_that_fail_the_test_beside_it() {
    let slots = "shape Slot:\n    line_no: Int\n    kind: Int\n    order_id: Int\n    slot_key = unique(line_no, kind)\n    slot_order = unique(order_id, kind)\n\nsource slots: Slot = postgres.table(\"slots\")\n\n";
    let shown = |value: &str| {
        format!(
            "{slots}table shown:\n    from slots\n    inner join orders on orders.id == slots.order_id\n    select f = {value}\n\nquery q:\n    from shown\n    select a = sum(f)\n"
        )
    };
    check(&[
        // What the window shows is of another order than the one that the test names.
        (
            "table shown:\n    from orders\n    select f = first_value(amount) window(partition by customer_id order by id) if amount == 5 else None, g = max(amount) window(partition by customer_id, id) if amount == 5 else None\n\nquery q:\n    from shown\n    select a = sum(f), b = sum(g)\n",
            &["! q > shown > $windows$shown: a total", "orders.order_key"],
        ),
        (
            "table shown:\n    from orders\n    select f = first_value(amount) window(partition by customer_id order by id), g = 1 if amount == 5 else None\n\nquery q:\n    from shown\n    select a = sum(f * g)\n",
            &["! q > shown: a total"],
        ),
        // The first row of the slot may be another than the one of kind 1, which has a key.
        (
            &shown(
                "first_value(orders.amount) window(partition by slots.line_no order by slots.kind desc) if slots.kind == 1 else None",
            ),
            &["slots.slot_key orders.order_key"],
        ),
        (
            &shown("orders.amount if slots.kind == 1 else None"),
            &["slots.slot_order"],
        ),
    ]);
}

#[test]
fn a_call_of_a_relationship_is_its_body() {
    let calls = "relationship first_line(l: Line, o: Order):\n    l.order_id == o.id and l.line_no == 1\n\n";
    let joined = |join: &str, sum: &str| {
        format!(
            "{calls}table paired:\n    from lines\n    {join}\n    select qty = lines.qty, fee = orders.fee\n\nquery q:\n    from paired\n    select a = sum({sum})\n"
        )
    };
    let order = "! q > paired: 1(id:-) for each 0(order_id:-,line_no:-)";
    check(&[
        (
            &joined(
                "cross join orders\n    where line_order(lines, orders)",
                "qty",
            ),
            &["orders.order_key"],
        ),
        (
            &joined(
                "cross join orders\n    where line_order(lines, orders)",
                "fee",
            ),
            &[order],
        ),
        (
            &joined(
                "cross join orders\n    where first_line(lines, orders)",
                "fee",
            ),
            &["lines.line_key"],
        ),
        (
            &joined("inner join orders on line_order(lines, orders)", "qty"),
            &["orders.order_key"],
        ),
        (
            &joined("inner join orders on first_line(lines, orders)", "fee"),
            &["lines.line_key"],
        ),
        (
            &joined("left join orders on first_line(lines, orders)", "fee"),
            &["lines.line_key"],
        ),
        // The test of a value and a `let` name.
        (
            &joined(
                "cross join orders\n    let own = line_order(lines, orders)\n    where own",
                "qty",
            ),
            &["orders.order_key"],
        ),
        (
            &joined("cross join orders", "qty").replace(
                "lines.qty,",
                "lines.qty if line_order(lines, orders) else None,",
            ),
            &["orders.order_key"],
        ),
    ]);
}

#[test]
fn a_key_that_the_rows_have_without_a_declaration_is_no_premise() {
    let per = |table: &str, on: &str| {
        format!(
            "table per:\n    {table}\n\ntable f:\n    from lines\n    inner join per on per.{on} == lines.order_id\n    select qty = lines.qty\n\nquery q:\n    from f\n    select a = sum(qty)\n"
        )
    };
    check(&[
        (
            &per(
                "from orders\n    group by id\n    select id, n = count()",
                "id",
            ),
            &[""],
        ),
        (
            &per(
                "from orders\n    select id, n = row_number() window(partition by id order by fee, customer_id, amount)\n    qualify n == 1",
                "id",
            ),
            &[""],
        ),
        (
            &per("from orders\n    select id, fee", "id"),
            &["orders.order_key"],
        ),
        (
            &per(
                "from lines\n    where line_no == 1\n    group by order_id, line_no\n    select order_id, n = count()",
                "order_id",
            ),
            &[""],
        ),
        // Under the second of its two names.
        (
            &per("from orders\n    select id, again = id, fee", "again"),
            &["orders.order_key"],
        ),
        (
            &per(
                "from orders\n    group by id\n    select id, again = id, n = count()",
                "again",
            ),
            &[""],
        ),
    ]);
    check_project(&[(&per("from orders\n    select distinct id", "id"), Ok(&[""]))]);
    // An outer JOIN finds one row by each name of a key too.
    let named = "table named:\n    from lines\n    select order_id, line_no, o = order_id, l = line_no, qty\n\ntable coded:\n    from notes\n    select order_id, code = order_id, weight\n\n";
    for kind in ["inner", "left", "right", "full"] {
        let q = |on: &str| {
            let (table, _) = on.split_once('.').expect("a field");
            format!(
                "{named}query q:\n    from orders\n    {kind} join {table} on {on}\n    select a = sum(orders.fee)\n"
            )
        };
        let part = "! q: 0(id:-) for each 1(order_id:-,line_no:-)";
        check(&[
            (&q("coded.code == orders.id"), &["notes.note_key"]),
            (
                &q("named.o == orders.id and named.l == orders.fee"),
                &["lines.line_key"],
            ),
            (
                &q("named.order_id == orders.id and named.l == orders.fee"),
                &["lines.line_key"],
            ),
            (
                &q("named.o == orders.id and named.order_id == orders.fee"),
                &[part],
            ),
        ]);
    }
}

#[test]
fn each_value_of_a_conditional_is_read_where_its_test_is_true() {
    let repeated = format!("! q > facts: 1(id:order_id) for each {LINES_REPEAT}");
    let sides = "table sides:\n    from customers\n    left join orders on orders.customer_id == customers.id\n    select customer = customers.id, region = customers.region, amount = orders.amount, fee = orders.fee\n\n";
    check(&[
        (
            "query q:\n    from facts\n    select a = sum(fee if line_no == 1 else qty), b = avg(fee if line_no == 1 else (qty if qty > 3 else None)), c = sum(fee if line_no <= 1 else qty), d = sum(qty if line_no == 1 else fee)\n",
            &[
                "lines.line_key customers.customer_key orders.order_key",
                "lines.line_key customers.customer_key orders.order_key",
                &repeated,
                &repeated,
            ],
        ),
        // A customer without an order has no value of either branch.
        (
            &format!(
                "{sides}query q:\n    from sides\n    select a = sum(amount if region == \"x\" else fee), b = sum(amount if fee > 1 else customer)\n"
            ),
            &[
                "customers.customer_key",
                "! q > sides: 0(id:customer) for each 1(id:-)",
            ],
        ),
        // No row has a customer or an order here, and each customer without an order is one row.
        (
            "table odd:\n    from customers\n    full join orders on orders.customer_id == customers.id\n    let other = customers\n    right join other on orders.fee == other.id\n    where orders.id is None\n    select region = other.region, total = sum(other.id) window(partition by customers.region), own = other.id\n\nquery q:\n    from odd\n    select a = sum(total), b = sum(own)\n",
            &["! q > odd: a total", ""],
        ),
        // The same behind a LEFT JOIN, with a test that no row of the RIGHT JOIN's match passes.
        (
            "query q:\n    from customers\n    left join notes on notes.weight == customers.id\n    right join orders on orders.customer_id == customers.id and orders.amount is None\n    cross join events\n    where orders.amount is not None\n    select a = sum(orders.amount)\n",
            &["! q: 2(id:-) for each 3()"],
        ),
        // One value is None in each row that has the other: neither hides it.
        (
            &format!(
                "{sides}query q:\n    from lines\n    full join sides on sides.fee == lines.qty\n    select a = sum(lines.qty if sides.customer is None else sides.amount), b = sum(sides.amount if sides.customer is not None else lines.qty)\n"
            ),
            &[
                "! q: 1() for each 0(order_id:-,line_no:-)",
                "! q: 1() for each 0(order_id:-,line_no:-)",
            ],
        ),
    ]);
}

#[test]
fn a_window_that_shows_one_total_on_each_row_repeats_it() {
    let repeated = format!("! q > facts: 1(id:order_id) for each {LINES_REPEAT}");
    let most = |partition: &str, total: &str| {
        format!(
            "table totals:\n    from facts\n    select order_id, total = {total} window(partition by {partition})\n\ntable each:\n    from totals\n    group by order_id\n    select total = max(total)\n\nquery q:\n    from each\n    select a = sum(total)\n"
        )
    };
    const BY: &str = "customer_id order by line_no, order_id";
    let named = |total: &str| most(BY, total);
    let a_total = "! q > each > totals: a total";
    let ranked = "table ranked:\n    from facts\n    select:\n        order_id\n        amount\n        qty\n        rn = row_number() window(partition by order_id order by line_no)\n        total = sum(qty) window(partition by order_id)\n        running = sum(qty) window(partition by order_id order by line_no)\n\n";
    check(&[
        // One of them for each partition and value of the key that the reader holds, which is computed.
        (
            "table t:\n    from lines\n    select order_id, line_no, whole = sum(qty) window(partition by order_id)\n\ntable u:\n    from t\n    select order_id, whole, kind = abs(line_no)\n\ntable each:\n    from u\n    group by kind, order_id, whole\n    select kind, order_id, whole, n = count()\n\nquery q:\n    from each\n    group by kind\n    select kind, a = sum(whole)\n",
            &[""],
        ),
        (
            "query q:\n    from facts\n    select:\n        order_id\n        a = sum(amount) window(partition by customer_id)\n        b = sum(qty) window(partition by customer_id)\n        c = count() window(partition by customer_id)\n",
            &[&repeated, FACTS],
        ),
        (
            &format!(
                "{ranked}query q:\n    from ranked\n    select a = sum(total), b = sum(running), c = sum(rn), d = sum(amount)\n"
            ),
            &[
                "! q > ranked: a total",
                "",
                "",
                &repeated.replace("q > ", "q > ranked > "),
            ],
        ),
        // The first row of each partition (P4), in the reader's test or in `qualify`.
        (
            &format!(
                "{ranked}query q:\n    from ranked\n    where rn == 1\n    select a = sum(total), d = sum(amount)\n"
            ),
            &["", ""],
        ),
        (
            &format!(
                "{ranked}query q:\n    from ranked\n    where rn <= 2\n    select a = sum(total), d = sum(amount)\n"
            ),
            &[
                "! q > ranked: a total",
                &repeated.replace("q > ", "q > ranked > "),
            ],
        ),
        // The most of a group whose key fixes the partition, in some rows or in each.
        (&most("order_id", "sum(qty)"), &[""]),
        (
            &most("order_id if qty > 1 else 0", "sum(qty)"),
            &["! q > each > totals: a total"],
        ),
        (
            &most("order_id if qty > 1 else 0", "sum(qty - line_no)"),
            &["! q > each > totals: a total"],
        ),
        (&most("line_no if qty > 1 else qty", "sum(qty)"), &[""]),
        // The value of a row that a frame names is one of the partition, whatever orders its rows.
        (
            &most("order_id order by line_no", "first_value(qty)"),
            &[""],
        ),
        (
            &most(
                "coalesce(order_id, 0) order by order_id, line_no",
                "first_value(qty)",
            ),
            &[""],
        ),
        (
            "table lined:\n    from lines\n    inner join orders on orders.id == lines.order_id and orders.customer_id == lines.line_no\n    select line_no = lines.line_no, w = max(orders.amount) window(partition by coalesce(orders.customer_id, orders.amount), lines.order_id)\n\ntable each:\n    from lined\n    group by line_no\n    select v = min(w), n = count()\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &[""],
        ),
        (&named("first_value(qty)"), &[a_total]),
        (&named("last_value(qty)"), &[a_total]),
        (&named("nth_value(qty, 2)"), &[a_total]),
        (
            &most(
                &format!("{BY} rows between unbounded preceding and unbounded following"),
                "sum(qty)",
            ),
            &[a_total],
        ),
        (
            &most(
                &BY.replace("customer_id", "customer_id if qty > 1 else 0"),
                "first_value(qty)",
            ),
            &[a_total],
        ),
        // A field that all rows of a partition have is there in each where the window shows it.
        (
            "table sold:\n    from orders\n    right join lines on lines.order_id == orders.id\n    group by lines.order_id\n    select code = lines.order_id, fee = max(orders.fee)\n\ntable each:\n    from sold\n    select v = max(fee) window(partition by code)\n\nquery q:\n    from each\n    select a = sum(v)\n",
            &[""],
        ),
        // A running total is a value of its own row.
        (&named("sum(qty)"), &[""]),
    ]);
}

#[test]
fn a_window_that_shows_the_value_of_another_row_reads_that_row() {
    let picked = "table picked:\n    from facts\n    select:\n        order_id\n        line_no\n        rn = row_number() window(partition by order_id order by line_no)\n        opening = first_value(qty) window(partition by order_id order by line_no)\n        closing = last_value(qty) window(partition by order_id order by line_no rows between unbounded preceding and unbounded following)\n        second = nth_value(qty, 2) window(partition by order_id order by line_no)\n        before = lag(qty) window(partition by order_id order by line_no)\n        paid = lead(amount) window(partition by order_id order by line_no)\n        either = lag(qty, 1, amount) window(partition by order_id order by line_no)\n\n";
    let paid = format!("! q > picked > facts: 1(id:order_id) for each {LINES_REPEAT}");
    // The conditional of a window's argument stands in a private stage.
    let of_rows = paid.replace("picked > ", "picked > $rows$picked > ");
    let through_sold = paid.replace("picked > ", "picked > sold > ");
    check(&[
        (
            &format!(
                "{picked}query q:\n    from picked\n    select a = sum(opening), b = sum(closing), c = sum(second), d = sum(before), f = sum(paid), g = sum(either), h = max(opening)\n"
            ),
            &[
                "! q > picked: a total",
                "! q > picked: a total",
                "! q > picked: a total",
                FACTS,
                &paid,
                &paid,
            ],
        ),
        // One row of each partition shows its first value once; the row that `lead` takes is
        // another than the one that the reader keeps.
        (
            &format!(
                "{picked}query q:\n    from picked\n    where rn == 1\n    select a = sum(opening), d = sum(before), f = sum(paid)\n"
            ),
            &["", FACTS, &paid],
        ),
        // A partition that fixes the field shows that field, which another partition may show too.
        (
            "table picked:\n    from facts\n    select:\n        most = max(amount) window(partition by order_id, line_no)\n        opening = first_value(amount) window(partition by order_id, line_no order by qty)\n        own = max(qty) window(partition by order_id, line_no)\n\nquery q:\n    from picked\n    select a = sum(most), b = sum(opening), c = sum(own)\n",
            &[
                &paid,
                &paid,
                "orders.order_key customers.customer_key lines.line_key",
            ],
        ),
        // Also where the window runs, and through a table that has no JOIN of its own.
        (
            "table sold:\n    from facts\n    group by order_id, line_no\n    select order_id, line_no, amount = max(amount), qty = max(qty), n = count()\n\ntable picked:\n    from sold\n    select:\n        most = max(amount) window(partition by order_id, line_no)\n        opening = first_value(amount) window(partition by order_id, line_no order by n)\n        running = max(amount) window(partition by order_id order by line_no)\n        own = min(qty) window(partition by order_id, line_no)\n\nquery q:\n    from picked\n    select a = sum(most), b = sum(opening), c = sum(running), d = sum(own)\n",
            &[&through_sold, &through_sold, &through_sold, ""],
        ),
        // Of a conditional each value that the partition fixes is that value.
        (
            "table picked:\n    from facts\n    select:\n        most = max(amount if qty > 1 else None) window(partition by order_id, line_no)\n        either = max(amount if qty > 1 else fee) window(partition by order_id, line_no)\n        least = min(qty if amount > 1 else 0) window(partition by order_id)\n\nquery q:\n    from picked\n    select a = sum(most), b = sum(either), c = sum(least)\n",
            &[&of_rows, &of_rows, "! q > picked: a total"],
        ),
        // A partition key that can be None.
        (
            "table picked:\n    from lines\n    cross join notes\n    select:\n        most = max(notes.weight) window(partition by notes.order_id, lines.line_no)\n        n = row_number() window(partition by notes.order_id, lines.line_no order by lines.order_id, notes.weight)\n\nquery q:\n    from picked\n    where n == 1\n    select a = sum(most)\n",
            &["! q > picked: 1() for each 0(order_id:-,line_no:-)"],
        ),
        // One value of a conditional is fixed by its own test and the other is not.
        (
            "table picked:\n    from facts\n    select least = min(amount if amount is None else qty) window(partition by order_id)\n\nquery q:\n    from picked\n    select a = sum(least)\n",
            &["! q > picked: a total"],
        ),
        // The key by which a partition fixes the field is one that the answer rests on.
        (
            "table first_lines:\n    from lines\n    where line_no == 1\n    select order_id, qty\n\ntable pairs:\n    from first_lines\n    cross join customers\n    select region = customers.region, both = customers.id + first_value(first_lines.qty) window(partition by first_lines.order_id order by customers.id)\n\nquery q:\n    from pairs\n    select a = sum(both)\n",
            &["lines.line_key"],
        ),
        (
            "table changes:\n    from facts\n    select order_id, change = qty - lag(qty, 1, 0) window(partition by order_id order by line_no)\n\nquery q:\n    from changes\n    select e = sum(change)\n",
            &[FACTS],
        ),
    ]);
}

#[test]
fn a_join_of_one_row_or_of_a_part_of_a_key_repeats_nothing() {
    check(&[
        // One row from an ungrouped aggregate (P2).
        (
            "table whole:\n    from orders\n    select total = sum(amount)\n\nquery q:\n    from orders\n    cross join whole\n    select a = sum(orders.amount)\n",
            &[""],
        ),
        // Part of the key is one value (P5), or fixed by the group (P6).
        (
            "query q:\n    from orders\n    inner join lines on lines.order_id == orders.id\n    where lines.line_no == 1\n    select a = sum(orders.amount)\n",
            &["lines.line_key"],
        ),
        (
            "query q:\n    from orders\n    inner join lines on lines.order_id == orders.id\n    where lines.line_no < 2\n    select a = sum(orders.amount)\n",
            &["! q: 0(id:-) for each 1(order_id:-,line_no:-)"],
        ),
        (
            "query q:\n    from orders\n    inner join lines on lines.order_id == orders.id\n    group by lines.line_no\n    select n = lines.line_no, a = sum(orders.amount)\n",
            &["lines.line_key"],
        ),
        // A key of the rows where a test holds (P8): the others have None.
        (
            "table kept:\n    from orders\n    select id = id if amount > 5 else None, fee\n\nquery q:\n    from lines\n    left join kept on kept.id == lines.order_id\n    select a = sum(lines.qty)\n",
            &["orders.order_key"],
        ),
        (
            "table kept:\n    from orders\n    select id = id if amount > 5 else 0, fee\n\nquery q:\n    from lines\n    left join kept on kept.id == lines.order_id\n    select a = sum(lines.qty)\n",
            &["! q: 0(order_id:-,line_no:-) for each 1()"],
        ),
        // A key that may be None compares equal to nothing, but two rows may have it so.
        (
            "query q:\n    from orders\n    left join notes on notes.order_id == orders.id\n    select a = sum(orders.amount)\n",
            &["notes.note_key"],
        ),
        (
            "table grouped:\n    from notes\n    left join orders on orders.id == notes.order_id\n    group by notes.order_id\n    select order_id = notes.order_id, w = max(notes.weight)\n\nquery q:\n    from grouped\n    select a = sum(w)\n",
            &[""],
        ),
    ]);
}

#[test]
fn a_null_safe_join_repeats_no_row_of_a_grouped_key() {
    let groups = "table a:\n    from customers\n    group by region\n    select region = customers.region, n = count()\n\ntable b:\n    from customers\n    where customers.id > 0\n    group by region\n    select region = customers.region, most = max(customers.id)\n\n";
    let read = |from: &str, select: &str, sums: &str| {
        format!(
            "{groups}table both:\n    from {from}\n    select {select}\n\nquery q:\n    from both\n    select {sums}\n"
        )
    };
    let sums = "s = sum(n), t = sum(most)";
    let both = "n = a.n, most = b.most";
    // The groups of None are one group on each side.
    let left = read(
        "a\n    left join b on same_value(a.region, b.region)",
        both,
        sums,
    );
    let inner = read(
        "a\n    inner join b on same_value(b.region, a.region)",
        both,
        sums,
    );
    let tested = read(
        "a\n    cross join b\n    where same_value(b.region, a.region)",
        both,
        sums,
    );
    let other = read("a\n    left join b on a.n == b.most", both, "s = sum(n)");
    let rows = "customers\n    left join b on same_value(customers.region, b.region)";
    let many = read(rows, "id = customers.id, most = b.most", "s = sum(id)");
    let repeated = read(rows, "most = b.most", "s = sum(most)");
    // Rows without a value of a declared key may be many: they equal None here, and nothing in `==`.
    let noted = |test: &str| {
        let from = format!("events\n    left join notes on {test}");
        read(&from, "points = events.points", "s = sum(points)")
    };
    let (equal, same) = (
        noted("events.ref == notes.order_id"),
        noted("same_value(events.ref, notes.order_id)"),
    );
    let filled = noted("same_value(events.ref, orders.id)").replace("join notes", "join orders");
    check(&[
        (&left, &["", ""]),
        (&inner, &["", ""]),
        (&tested, &["", ""]),
        (&other, &["! q > both: 0(region:-) for each 1(region:-)"]),
        (&many, &[""]),
        (&repeated, &["! q > both: 1(region:-) for each 0(id:-)"]),
        (&equal, &["notes.note_key"]),
        (&filled, &["orders.order_key"]),
        (&same, &["! q > both: 0() for each 1()"]),
    ]);
}

/// `same_value` beside what is never None proves what `==` proves, and no more than that.
#[test]
fn a_null_safe_test_of_a_value_that_is_never_none_repeats_no_row() {
    let read = |from: &str, sum: &str| {
        let query = format!("query q:\n    from {from}\n    select a = sum({sum})\n");
        let same = query.replace("SAME(", "same_value(").replace(" ~ ", ", ");
        [query.replace("SAME(", "(").replace(" ~ ", " == "), same]
    };
    let mut cases: Vec<(String, &[&str])> = Vec::new();
    for (from, sum, keys) in [
        (
            "orders\n    left join notes on SAME(notes.order_id ~ 7)",
            "orders.fee",
            &["notes.note_key"][..],
        ),
        (
            "orders\n    left join notes on SAME(notes.order_id ~ 7 * 2 - (3 + 1))",
            "orders.fee",
            &["notes.note_key"],
        ),
        (
            "orders\n    left join notes on SAME(orders.id ~ notes.order_id)",
            "orders.fee",
            &["notes.note_key"],
        ),
        (
            "orders\n    left join lines on SAME(lines.order_id ~ orders.id) and SAME(lines.line_no ~ 1)",
            "orders.fee",
            &["lines.line_key"],
        ),
        // Only rows with a note have an order with a note's number.
        (
            "notes\n    right join orders on SAME(orders.id ~ notes.order_id)",
            "orders.fee",
            &["notes.note_key"],
        ),
        // The test drops the rows without a line, and the later JOIN those without an order.
        (
            "orders\n    left join lines on lines.order_id == orders.id and lines.line_no == 1\n    where SAME(lines.line_no ~ 1)",
            "lines.qty",
            &["orders.order_key"],
        ),
        (
            "lines\n    left join orders on lines.order_id == orders.id\n    inner join customers on SAME(customers.id ~ orders.customer_id)",
            "lines.qty",
            &["orders.order_key customers.customer_key"],
        ),
    ] {
        cases.extend(read(from, sum).map(|query| (query, keys)));
    }
    // Also as the body of a relationship.
    let called = "lines\n    left join orders on lines.order_id == orders.id\n    inner join customers on placed(orders, customers)";
    let body = "relationship placed(o: Order, c: Customer):\n    SAME(o.customer_id ~ c.id)\n\n";
    let body = [
        body.replace("SAME(", "(").replace(" ~ ", " == "),
        body.replace("SAME(", "same_value(").replace(" ~ ", ", "),
    ];
    for (body, query) in body.iter().zip(read(called, "lines.qty")) {
        cases.push((
            format!("{body}{query}"),
            &["orders.order_key customers.customer_key"],
        ));
    }
    // A row without an order has a value here, and only `not` keeps it.
    let spent = |test: &str| {
        format!(
            "table t:\n    from customers\n    left join orders on orders.customer_id == customers.id\n    where {test}\n    select v = 1 if orders.amount is None else 0\n\nquery q:\n    from t\n    select a = sum(v)\n"
        )
    };
    cases.push((spent("orders.fee == 7"), &["customers.customer_key"]));
    cases.push((
        spent("same_value(orders.fee, 7)"),
        &["customers.customer_key"],
    ));
    cases.push((spent("not (orders.fee == 7)"), &["customers.customer_key"]));
    cases.push((
        spent("not same_value(orders.fee, 7)"),
        &["! q > t: 1(id:-) for each 0(id:-)"],
    ));
    let noted = "events\n    left join orders on events.ref == orders.id\n    left join notes on SAME(orders.id ~ notes.order_id)";
    let [equal, same] = read(noted, "events.points");
    cases.push((equal, &["orders.order_key notes.note_key"]));
    cases.push((same, &["! q: 0() for each 2()"]));
    let cases: Vec<_> = cases
        .iter()
        .map(|(query, keys)| (query.as_str(), *keys))
        .collect();
    check(&cases);
}

#[test]
fn a_constant_in_on_holds_a_part_of_a_key() {
    let orders = |join: &str, rest: &str| {
        format!("query q:\n    from orders\n    {join}\n{rest}    select a = sum(orders.amount)\n")
    };
    let repeated = "! q: 0(id:-) for each 1(order_id:-,line_no:-)";
    let first = "lines on lines.order_id == orders.id and lines.line_no == 1";
    let notes = |join: &str| {
        format!(
            "query q:\n    from lines\n    {join}\n    inner join notes on notes.order_id == lines.order_id\n    select a = sum(notes.weight)\n"
        )
    };
    check(&[
        // Of an INNER JOIN the test holds in every row, and of a LEFT JOIN in every row that shows
        // the joined input (P5).
        (
            &orders(&format!("inner join {first}"), ""),
            &["lines.line_key"],
        ),
        (
            &orders(&format!("left join {first}"), ""),
            &["lines.line_key"],
        ),
        (
            &orders(
                "left join lines on lines.order_id == orders.id and lines.line_no >= 1",
                "",
            ),
            &[repeated],
        ),
        (
            &orders(
                "left join lines on lines.order_id == orders.id and (lines.line_no == 1 or lines.qty == 1)",
                "",
            ),
            &[repeated],
        ),
        (
            &orders(
                "left join lines on lines.order_id == orders.id and orders.fee == 1",
                "",
            ),
            &[repeated],
        ),
        // The whole key: one order beside every line.
        (
            "query q:\n    from lines\n    left join orders on orders.id == 2\n    select a = sum(lines.qty)\n",
            &["orders.order_key"],
        ),
        // The test of a LEFT JOIN holds back no row of the earlier input: its other lines stay.
        (
            &notes("inner join orders on orders.id == lines.order_id and lines.line_no == 1"),
            &["lines.line_key orders.order_key"],
        ),
        (
            &notes("left join orders on orders.id == lines.order_id and lines.line_no == 1"),
            &["! q: 2() for each 0(order_id:-,line_no:-) 1(id:-)"],
        ),
        // The first row of a partition (P4), named in `on`.
        (
            &format!(
                "{NUMBERED}{}",
                orders(
                    "left join numbered on numbered.order_id == orders.id and numbered.rn == 1",
                    ""
                )
            ),
            &[""],
        ),
        (
            &format!(
                "{NUMBERED}{}",
                orders(
                    "left join numbered on numbered.order_id == orders.id and numbered.rn == 2",
                    ""
                )
            ),
            &[""],
        ),
        (
            &format!(
                "{NUMBERED}{}",
                orders(
                    "left join numbered on numbered.order_id == orders.id and numbered.rn <= 2",
                    ""
                )
            ),
            &["! q: 0(id:-) for each 1(order_id:-,rn:-)"],
        ),
    ]);
}

const NUMBERED: &str = "table numbered:
    from events
    select:
        order_id = ref
        rn = row_number() window(partition by ref order by points)

";

#[test]
fn a_row_number_without_a_partition_names_each_row() {
    let numbered = |window: &str| {
        format!(
            "table numbered:\n    from events\n    select:\n        points\n        rn = {window} window(order by points)\n\nquery q:\n    from orders\n    inner join numbered on numbered.rn == orders.id\n    select a = sum(orders.amount), b = sum(numbered.points)\n"
        )
    };
    check(&[
        (&numbered("row_number()"), &["", "orders.order_key"]),
        // Rows with equal points share a rank.
        (
            &numbered("rank()"),
            &["! q: 0(id:-) for each 1()", "orders.order_key"],
        ),
    ]);
}

#[test]
fn fixed_rows_are_themselves() {
    let rates = |rows: &str| {
        format!("table rates:\n    values(region: Text | None, rate: Int):\n{rows}\n\n")
    };
    let joined = "query q:\n    from customers\n    inner join rates on rates.region == customers.region\n    select a = sum(customers.id), b = sum(rates.rate)\n";
    let grouped = "query q:\n    from rates\n    inner join customers on customers.region == rates.region\n    inner join orders on orders.customer_id == customers.id\n    select a = sum(orders.amount)\n";
    let repeated = "! q: 1(region:-) for each 0(id:-)";
    let priced = |kind: &str, cells: [&str; 3]| {
        format!(
            "table prices:\n    values(price: {kind}, rate: Int):\n        {}, 1\n        {}, 1\n        {}, 1\n\nquery q:\n    from orders\n    cross join prices\n    group by prices.price\n    select price = prices.price, a = sum(orders.amount)\n",
            cells[0], cells[1], cells[2]
        )
    };
    let by_price = "! q: 0(id:-) for each 1()";
    check(&[
        // Distinct literals are a key (P1), one None among them included.
        (
            &format!(
                "{}{joined}",
                rates("        \"eu\", 1\n        \"us\", 2\n        None, 3")
            ),
            &["", repeated],
        ),
        // Two that a collation may hold equal, and two equal ones, are not.
        (
            &format!("{}{joined}", rates("        \"eu\", 1\n        \"EU\", 2")),
            &[
                "! q: 0(id:-) for each 1(rate:-)",
                "! q: 1(rate:-) for each 0(id:-)",
            ],
        ),
        (
            &format!("{}{joined}", rates("        None, 1\n        None, 2")),
            &[
                "! q: 0(id:-) for each 1(rate:-)",
                "! q: 1(rate:-) for each 0(id:-)",
            ],
        ),
        (
            &format!("{}{grouped}", rates("        \"eu\", 1\n        \"us\", 2")),
            &["customers.customer_key"],
        ),
        // One row needs no key.
        (
            &format!(
                "{}query q:\n    from orders\n    cross join rates\n    select a = sum(orders.amount)\n",
                rates("        \"eu\", 1")
            ),
            &[""],
        ),
        // Numbers by their value, up to the 15 digits that a Float always tells apart.
        (&priced("Decimal(4, 2)", ["1.50", "2.25", "-1.50"]), &[""]),
        (&priced("Decimal(4, 2)", ["1.50", "2", "1.5"]), &[by_price]),
        (
            &priced("Decimal(4, 2)", ["0.00", "2.25", "-0.00"]),
            &[by_price],
        ),
        (&priced("Float", ["1.5", "2", "0.25"]), &[""]),
        (&priced("Float", ["1.5", "2", "1.50"]), &[by_price]),
        (
            &priced("Int", ["900719925474099", "-900719925474099", "0"]),
            &[""],
        ),
        (
            &priced("Int", ["9007199254740992", "9007199254740993", "0"]),
            &[by_price],
        ),
        // Rows without a key are themselves (P3), and a JOIN by a key repeats none.
        (
            &format!(
                "{}query q:\n    from rates\n    inner join orders on orders.id == rates.rate\n    select a = sum(rates.rate), b = count(rates.rate)\n",
                rates("        \"eu\", 1\n        \"eu\", 1")
            ),
            &["orders.order_key", "orders.order_key"],
        ),
    ]);
}

const FULL: &str = "table noted:
    from orders
    left join notes on notes.order_id == orders.id
    select id = orders.id, amount = orders.amount, weight = notes.weight

table alone:
    from notes
    left join orders on orders.id == notes.order_id
    where orders.id is None
    select id = orders.id, amount = orders.amount, weight = notes.weight

";

#[test]
fn the_rows_of_a_set_are_those_of_its_operands() {
    let set = |set: &str, query: &str| {
        format!("{FULL}table whole:\n    {set}\n\nquery q:\n    {query}\n")
    };
    let joined = "from lines\n    left join whole on whole.id == lines.order_id\n    select a = sum(lines.qty)";
    let paid = |other: &str| {
        format!(
            "table one:\n    from lines\n    select order_id, part = qty\n\ntable two:\n    from lines\n    select order_id, part = {other}\n\ntable both:\n    union all one, two\n\ntable f:\n    from both\n    inner join orders on orders.id == both.order_id\n    select v = orders.fee * both.part\n\nquery q:\n    from f\n    select a = sum(v)\n"
        )
    };
    let of_order = "! q > f: 1(id:-) for each 0()";
    check_project(&[
        // Each branch reads its rows once.
        (
            &set(
                "union all noted, alone",
                "from whole\n    select a = sum(amount), b = sum(weight)",
            ),
            Ok(&["notes.note_key", "orders.order_key"]),
        ),
        // A key that is None in the other branch (P7), and one that both may have.
        (
            &set("union all noted, alone", joined),
            Ok(&["orders.order_key notes.note_key"]),
        ),
        (&set("union all noted, noted", joined), Err("PIE-S2333")),
        (
            &set("except distinct noted, alone", joined),
            Ok(&["orders.order_key notes.note_key"]),
        ),
        (
            &set("union distinct noted, alone", joined),
            Ok(&["orders.order_key notes.note_key"]),
        ),
        // A constant of one branch stands beside the fee of an order.
        (&paid("1 if line_no > 1 else 0"), Ok(&[of_order])),
        (&paid("line_no"), Ok(&[""])),
    ]);
}

/// Only a set without `all` has one row for None.
#[test]
fn a_null_safe_join_reads_one_row_of_a_set_of_different_rows() {
    let read = |set: &str, test: &str| {
        format!(
            "table noted:\n    from notes\n    select id = order_id\n\ntable kinds:\n    from events\n    select id = ref\n\ntable whole:\n    {set} noted, kinds\n\nquery q:\n    from events\n    left join whole on {test}\n    select a = sum(events.points)\n"
        )
    };
    let (equal, same) = ("events.ref == whole.id", "same_value(events.ref, whole.id)");
    for set in ["union distinct", "except distinct", "intersect distinct"] {
        check_project(&[(&read(set, same), Ok(&[""]))]);
    }
    for set in ["union all", "except all", "intersect all"] {
        check_project(&[(&read(set, same), Err("PIE-S2333"))]);
    }
    check_project(&[(&read("except all", equal), Ok(&["notes.note_key"]))]);
}

#[test]
fn the_rows_of_a_list_are_read_as_often_as_the_row_that_has_it() {
    let lists = "table carts:\n    let own:\n        capture orders\n        from lines\n        where lines.order_id == orders.id\n        select line_no, qty\n        order by line_no\n    from orders\n    select id, amount, items = collect own\n\ntable items:\n    from carts\n    let item = unnest(carts.items)\n    cross join item\n    select id = carts.id, amount = carts.amount, qty = item.qty\n\n";
    check_project(&[
        (
            &format!("{lists}query q:\n    from items\n    select a = sum(qty), b = sum(amount)\n"),
            Ok(&["", "! q > items: 0(id:id) for each 1()"]),
        ),
        (
            &format!(
                "{lists}query q:\n    from items\n    inner join notes on notes.weight == items.qty\n    select a = sum(items.qty)\n"
            ),
            Err("PIE-S2333"),
        ),
        // The elements of a list, summed in the row and as rows: a window's total stands in each.
        (
            &format!(
                "{TOTALS}query q:\n    from bills\n    select a = sum(i.qty for i in bills.items), b = sum(i.total for i in bills.items)\n"
            ),
            Ok(&["", "! q > own > totals: a total"]),
        ),
        (
            &format!(
                "{TOTALS}table flat:\n    from bills\n    let item = unnest(bills.items)\n    cross join item\n    select qty = item.qty, total = item.total\n\nquery q:\n    from flat\n    select a = sum(qty), b = sum(total)\n"
            ),
            Ok(&["", "! q > flat > own > totals: a total"]),
        ),
        // One row for each different pair, however often the JOIN shows the order.
        (
            "table each:\n    from facts\n    select distinct order_id, amount\n\nquery q:\n    from each\n    select a = sum(amount)\n",
            Ok(&[""]),
        ),
    ]);
}

/// Lists of lines, each beside the total of its order.
const TOTALS: &str = "table totals:\n    from lines\n    select order_id, line_no, qty, total = sum(qty) window(partition by order_id)\n\ntable bills:\n    let own:\n        capture orders\n        from totals\n        where totals.order_id == orders.id\n        select line_no, qty, total\n        order by line_no\n    from orders\n    select id, items = collect own\n\n";

/// Tables over the model, each with the fields that a query reads of it.
const TABLES: [(&str, &str, [&str; 3]); 15] = [
    ("orders", "", ["id", "customer_id", "amount"]),
    ("lines", "", ["order_id", "line_no", "qty"]),
    ("notes", "", ["order_id", "weight", "weight"]),
    ("facts", "", ["order_id", "line_no", "amount"]),
    (
        "each",
        "table each:\n    from facts\n    group by order_id\n    select order_id, amount = max(amount), qty = sum(qty)\n\n",
        ["order_id", "amount", "qty"],
    ),
    (
        "numbered",
        "table numbered:\n    from facts\n    select:\n        order_id\n        amount\n        rn = row_number() window(partition by order_id order by line_no)\n\n",
        ["order_id", "rn", "amount"],
    ),
    (
        "whole",
        "table whole:\n    from orders\n    select total = sum(amount), rows = count(), top = max(id)\n\n",
        ["top", "rows", "total"],
    ),
    (
        "kept",
        "table kept:\n    from orders\n    select id = id if fee > 5 else None, fee, amount\n\n",
        ["id", "fee", "amount"],
    ),
    // Groups and a window over rows that no JOIN of their own repeats.
    (
        "sold",
        "table sold:\n    from facts\n    group by order_id, line_no\n    select order_id, line_no, amount = max(amount if qty > 1 else None), qty = min(qty)\n\n",
        ["order_id", "line_no", "amount"],
    ),
    (
        "picked",
        "table picked:\n    from facts\n    select:\n        order_id\n        line_no\n        most = max(amount) window(partition by order_id, line_no)\n\n",
        ["order_id", "line_no", "most"],
    ),
    // Conditionals within an expression, also by the name of another.
    (
        "signed",
        "table signed:\n    from facts\n    let kept = fee if line_no > 1 else 0\n    let part = qty if fee > 1 else line_no\n    select order_id, net = coalesce(kept * 2 if qty > 1 else 0, 0), gross = part + kept\n\n",
        ["order_id", "net", "gross"],
    ),
    (
        "paired",
        "table paired:\n    from lines\n    cross join orders\n    where line_order(lines, orders)\n    select id = orders.id, again = orders.id, qty = lines.qty\n\n",
        ["again", "id", "qty"],
    ),
    // A flag, a choice with a constant and a computed key, before a JOIN or behind one.
    (
        "flags",
        "table flags:\n    from lines\n    select order_id, air = 1 if line_no > 1 else 0, part = qty if line_no > 1 else 1\n\n",
        ["order_id", "air", "part"],
    ),
    (
        "clean",
        "table clean:\n    from facts\n    select id = coalesce(order_id, 0), again = customer_id * 1, net = fee * (1 if qty > 1 else 0)\n\n",
        ["id", "again", "net"],
    ),
    (
        "rates",
        "table rates:\n    values(id: Int, rate: Int | None):\n        1, 5\n        2, None\n        3, 5\n\n",
        ["id", "rate", "rate"],
    ),
];

#[test]
fn the_rows_of_a_let_are_those_of_each_row_that_it_captures() {
    let latest = |test: &str, limit: &str, rest: &str| {
        format!(
            "    let latest:\n        capture customers\n        from orders\n        where {test}\n        select order_id = id, fee\n        order by id desc\n        limit {limit}\n    from customers\n    let o = latest\n    left join o on True\n{rest}"
        )
    };
    let equal = "orders.customer_id == customers.id";
    let own = |test: &str, limit: &str, sum: &str| {
        format!(
            "query q:\n{}",
            latest(test, limit, &format!("    select n = sum({sum})\n"))
        )
    };
    let through = |test: &str, sum: &str| {
        let shown = latest(test, "3", "    select id = customers.id, fee = o.fee\n");
        format!("table shown:\n{shown}\nquery q:\n    from shown\n    select n = sum({sum})\n")
    };
    let ones = |sum: &str| {
        format!(
            "table shown:\n    let ones:\n        capture customers\n        from orders\n        where orders.customer_id == customers.id\n        select one = 1\n    from customers\n    let o = ones\n    left join o on True\n    inner join notes on notes.order_id == customers.id\n    select one = o.one, weight = notes.weight\n\nquery q:\n    from shown\n    select n = sum({sum})\n"
        )
    };
    // What the `let` shows of the row that it captures is read as often as that row.
    let captured = |test: &str, limit: &str, value: &str, rest: &str| {
        latest(test, limit, rest).replace(
            "order_id = id, fee",
            &format!("order_id = id, fee = {value}"),
        )
    };
    let shown = |limit: &str, value: &str| {
        let rest = "    select fee = o.fee, id = o.order_id\n";
        let shown = captured(equal, limit, value, rest);
        format!("table shown:\n{shown}\nquery q:\n    from shown\n    select n = sum(fee)\n")
    };
    let own_lines = |test: &str, value: &str| {
        format!(
            "table shown:\n    let own:\n        capture orders\n        from lines\n        where lines.order_id == orders.id and {test}\n        select line_no, v = {value}\n    from orders\n    let o = own\n    left join o on True\n    select id = orders.id, v = o.v\n\nquery q:\n    from shown\n    select n = sum(v)\n"
        )
    };
    let flagged = |value: &str| {
        format!(
            "table lined:\n    from lines\n    select order_id, line_no, flag = 1 if qty > 1 else 0\n\ntable shown:\n    let own:\n        capture lined\n        from notes\n        where notes.order_id == lined.line_no\n        select v = {value}\n    from lined\n    inner join orders on orders.id == lined.order_id\n    let o = own\n    left join o on True\n    select v = orders.fee * o.v\n\nquery q:\n    from shown\n    select n = sum(v)\n"
        )
    };
    let twice = "! q > shown: 0(id:-) for each 1()";
    check_project(&[
        (
            &format!(
                "query q:\n{}",
                captured(equal, "3", "customers.id", "    select n = sum(o.fee)\n")
            ),
            Err("PIE-S2333"),
        ),
        (&shown("3", "customers.id"), Ok(&[twice])),
        (&shown("3", "customers.id * 2"), Ok(&[twice])),
        (&shown("1", "customers.id"), Ok(&[""])),
        (
            &shown("3", "customers.id + fee"),
            Ok(&["customers.customer_key"]),
        ),
        (&shown("3", "customers.id if fee > 5 else 0"), Ok(&[twice])),
        (
            &shown("3", "customers.id if fee > 5 else fee"),
            Ok(&["! q > shown > latest: unknown"]),
        ),
        // One order for each customer.
        (&own(equal, "1", "customers.id"), Ok(&[""])),
        (&own(equal, "2", "customers.id"), Err("PIE-S2333")),
        // An order is one of a single customer, by the test of the `let` alone.
        (&own(equal, "3", "o.fee"), Ok(&["customers.customer_key"])),
        (&through(equal, "fee"), Ok(&["customers.customer_key"])),
        (
            &through("orders.customer_id >= customers.id", "fee"),
            Ok(&["! q > shown: 1() for each 0(id:id)"]),
        ),
        // Its order is that of the test, whatever else the `let` captures of it.
        (
            &own_lines("lines.qty > orders.fee", "qty"),
            Ok(&["orders.order_key"]),
        ),
        (
            &own_lines("lines.qty > orders.fee", "qty + orders.fee"),
            Ok(&["orders.order_key"]),
        ),
        (
            &own_lines("lines.qty > orders.fee", "qty")
                .replace("lines.order_id == orders.id and ", ""),
            Ok(&["! q > shown: 1() for each 0(id:id)"]),
        ),
        (
            &own_lines("lines.qty > orders.fee", "qty")
                .replace("== orders.id", "== orders.customer_id"),
            Ok(&["! q > shown: 1() for each 0(id:id)"]),
        ),
        // A line is one of each order of the customer whose number is its quantity.
        (
            "table shown:\n    let own:\n        capture orders\n        from lines\n        where lines.qty == orders.customer_id\n        select line_no, qty\n        order by order_id, line_no\n        limit 3\n    from orders\n    let o = own\n    left join o on True\n    select id = orders.id, qty = o.qty\n\nquery q:\n    from shown\n    select n = sum(qty)\n",
            Ok(&["! q > shown: 1() for each 0(id:id)"]),
        ),
        (
            &through(equal, "id"),
            Ok(&["! q > shown: 0(id:id) for each 1()"]),
        ),
        // A captured flag is a constant beside the fee of an order.
        (
            &flagged("lined.flag"),
            Ok(&["! q > shown: 1(id:-) for each 0(order_id:-,line_no:-) 2()"]),
        ),
        (&flagged("weight"), Ok(&["lines.line_key"])),
        // A constant counts the rows of the `let` for its customer.
        (&ones("one"), Ok(&["customers.customer_key notes.note_key"])),
        (&ones("weight"), Ok(&["! q > shown: 2() for each 1()"])),
    ]);
}

#[test]
fn a_file_and_a_project_answer_alike() {
    // A linear congruential step: the programs are the same in every run.
    let mut state: u64 = 20_261_223;
    let mut pick = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) as usize % bound
    };
    let tests = ["== 1", "is None", "is not None", "> 1"];
    let (mut proved, mut repeated) = (0, 0);
    for _ in 0..800 {
        let mut sides = vec![TABLES[pick(TABLES.len())]];
        let mut text = String::new();
        for join in 0..=pick(3) {
            let side = TABLES[pick(TABLES.len())];
            if sides.iter().any(|(name, ..)| *name == side.0) {
                continue;
            }
            let (left, _, theirs) = sides[pick(sides.len())];
            let kind = ["inner", "left", "right", "full"][pick(4)];
            let (mine, other) = (side.2[pick(2)], theirs[pick(2)]);
            let (mine, other) = (format!("{}.{mine}", side.0), format!("{left}.{other}"));
            let on = match pick(8) {
                _ if [&*mine, &*other] == ["orders.id", "lines.order_id"] => {
                    "line_order(lines, orders)".to_owned()
                }
                0 => "True".to_owned(),
                1 => format!("{mine} == {join}"),
                2 => format!("{other} is None"),
                _ => format!("{mine} == {other}"),
            };
            let also = match pick(8) {
                0..=2 => format!(" and {}.{} == {join}", side.0, side.2[1]),
                3 => format!(" and {mine} is None"),
                4 => format!(" and {other} is not None"),
                _ => String::new(),
            };
            text += &format!("    {kind} join {} on {on}{also}\n", side.0);
            sides.push(side);
        }
        let field = |(name, _, fields): (&str, &str, [&str; 3]), at: usize| {
            format!("{name}.{}", fields[at])
        };
        for clause in ["    where", " and"].iter().take(pick(3)) {
            let name = field(sides[pick(sides.len())], pick(3));
            text += &format!("{clause} {name} {}", tests[pick(4)]);
        }
        let called = ["lines", "orders"].iter();
        let called = called.filter(|name| sides.iter().any(|(side, ..)| side == *name));
        if called.count() == 2 && pick(2) == 0 {
            let clause = if text.contains("    where") {
                " and"
            } else {
                "    where"
            };
            text += &format!("{clause} line_order(lines, orders)");
        }
        if text
            .lines()
            .last()
            .is_some_and(|line| line.starts_with("    where"))
        {
            text += "\n";
        }
        if pick(3) == 0 {
            text += &format!(
                "    group by {}\n",
                field(sides[pick(sides.len())], pick(3))
            );
        }
        let asked = (0..2).map(|at| {
            let beside = match pick(3) {
                0 => format!(" * {}", field(sides[pick(sides.len())], pick(3))),
                _ => String::new(),
            };
            let name = field(sides[pick(sides.len())], pick(3));
            format!("v{at} = sum({name}{beside})")
        });
        let asked: Vec<_> = asked.collect();
        let tables: String = sides.iter().map(|(_, table, _)| *table).collect();
        let program = format!(
            "{tables}query q:\n    from {}\n{text}    select {}\n",
            sides[0].0,
            asked.join(", ")
        );
        let found = file_answers(&program);
        let count = found
            .iter()
            .filter(|answer| answer.starts_with("! "))
            .count();
        (proved, repeated) = (proved + found.len() - count, repeated + count);
        match project_answers(&program) {
            Ok(answers) => assert_eq!(answers, found, "{program}"),
            Err(codes) => assert!(codes == "PIE-S2333" && count > 0, "{codes}\n{program}"),
        }
    }
    assert!(proved > 100 && repeated > 100, "{proved} {repeated}");
}

/// The rows of a relation and the path of a JOIN, as the facts of a project's models read them.
#[test]
fn a_join_of_a_project_gives_its_target_and_what_its_condition_requires() {
    for (on, equal, fixed, one) in [
        (
            "lines.order_id == orders.id",
            vec![("lines.order_id", "orders.id")],
            vec![],
            true,
        ),
        (
            "Placed(lines, orders) and orders.fee == 3",
            vec![("lines.order_id", "orders.id")],
            vec!["orders.fee"],
            true,
        ),
        ("orders.id == lines.order_id + 12", vec![], vec![], true),
        (
            "orders.id == lines.order_id * lines.qty",
            vec![],
            vec![],
            true,
        ),
        (
            "lines.order_id == orders.id or orders.fee == 3",
            vec![],
            vec![],
            false,
        ),
    ] {
        let text = format!(
            "{MODEL}relationship Placed(l: Line, o: Order):\n    l.order_id == o.id\n\n\
             query q:\n    from lines\n    left join orders on {on}\n    select n = lines.qty\n"
        );
        let (stages, completed) = Project::new("path", &[("main.pietto", &text)]).completed();
        let outputs = &completed.effective_outputs;
        let entry = |wanted: &str| {
            (outputs.entries.iter())
                .filter_map(|entry| entry.concrete())
                .find(|entry| name(&stages.ast, occ_def_raw(&entry.owner().definition)) == wanted)
                .unwrap_or_else(|| panic!("{wanted} {:?}", completed.diagnostics))
        };
        let mut reads = outputs.base.reads();
        let from = reads.rows(&stages.ast, &outputs.base, &entry("lines"));
        let from = from.expect("the rows of lines");
        let path = reads.path(&stages.ast, &outputs.base, &entry("q"));
        let path = path.expect("a path");
        assert_eq!(name(&stages.ast, path.target), "orders", "{on}");
        let (rows, found, held) = (path.rows, path.equal, path.fixed);
        let pairs: Vec<_> = (found.iter())
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        assert_eq!(
            (pairs, &held),
            (
                equal,
                &(fixed.iter())
                    .map(|name: &&str| ((*name).to_owned(), false))
                    .collect()
            ),
            "{on}"
        );
        let proofs = path_proofs(
            ("lines", &from),
            ("orders", &rows),
            &found,
            &path.computed,
            &held,
        );
        assert_eq!(
            (proofs.one.is_some(), proofs.reverse_one.is_some()),
            (one, false),
            "{on}"
        );
    }
}

/// A file's VALUES table is lowered before its analysis: a model of one, and a path to one, have
/// the same facts as of any relation.
#[test]
fn a_model_of_a_lowered_relation_has_facts() {
    let text = format!(
        "{MODEL}table ids:\n    values (id: Int):\n        1\n        2\n\n\
         model ids:\n    line = lines on line.order_id == ids.id\n\n\
         model orders:\n    known = ids on known.id == orders.id\n"
    );
    let parsed = parse_source(&text, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let lowered = lower_file_relations(&mut ast, parsed.ast.expect("a script"));
    let script = lowered.unwrap_or_else(|_| panic!("{text}")).script;
    let result = analyze(&mut ast, script, None);
    let found: Vec<_> = (result.models.iter())
        .map(|model| {
            let proofs = model.proofs(&ast, &model.paths[0]);
            (ast.get(model.node).name.as_str(), proofs.one.is_some())
        })
        .collect();
    let codes: Vec<_> = (result.diagnostics.iter()).map(|item| &item.code).collect();
    assert_eq!(
        (found, codes.len()),
        (vec![("ids", false), ("orders", true)], 0),
        "{codes:?}"
    );
}
