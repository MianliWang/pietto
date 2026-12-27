//! Rule W over files: the reads that become one, and for each premise a program without it.
use pietto_ast::ast_nodes::{Ast, Definition, Id, Script};
use pietto_diag::errors::Severity;
use pietto_semantic::py::SourceDefOrTableDefOrQueryDef as Relation;
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::SemanticResult;
use pietto_semantic::semantic::needed_rows::{
    At, Column, Declarations, FileProgram, Once, Read, Server, check_read_once, only_reads_once,
    read_once, with_one_read,
};
use pietto_syntax::parser_api::parse_source;
use std::sync::Arc;

const SOURCES: &str = r#"shape Sale:
    sale_id: Int
    shop: Text | None
    year: Int | None
    amount: Decimal(12, 2)
    ratio: Float
    sale_key = unique(sale_id)

shape Shop:
    shop: Text
    city: Text

source sales: Sale = mysql.table("app.sales")
source shops: Shop = mysql.table("app.shops")

query yearly:
    from sales
    group by shop, year
    select shop, year, revenue = sum(amount), best = max(ratio)

query total:
    from yearly
    select total = sum(revenue), top = max(revenue)

query later:
    from yearly
    select shop, next_year = year + 1, revenue

"#;

struct File {
    ast: Ast,
    script: Id<Script>,
    result: Arc<SemanticResult>,
}

fn file(query: &str) -> File {
    let parsed = parse_source(&format!("{SOURCES}{query}"), None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let result = analyze(&mut ast, script, None);
    let mut found = result.diagnostics.iter();
    let refused = found.find(|item| item.severity == Severity::Error);
    assert!(refused.is_none(), "{refused:?}\n{query}");
    File {
        ast,
        script,
        result,
    }
}

impl File {
    fn once(&self, dialect: &str) -> Vec<Once<Relation>> {
        let mut program = FileProgram::new(&self.ast, &self.result.model);
        let root = program.relation("q").expect("q");
        let server = Server::of(dialect).expect("a server with rules");
        let known = &mut Declarations::default();
        let once = read_once(&self.ast, &mut program, &root, known, server);
        for item in &once {
            assert!(self.holds(item), "{item:?}");
        }
        once
    }

    fn holds(&self, item: &Once<Relation>) -> bool {
        let mut program = FileProgram::new(&self.ast, &self.result.model);
        let root = program.relation("q").expect("q");
        check_read_once(&self.ast, &mut program, &root, item)
    }

    /// The places of the reader and of the relation.
    fn places(&self, item: &Once<Relation>) -> [At; 2] {
        [&item.reader, &item.relation].map(|relation| {
            let name = match relation {
                Relation::TableDef(id) => &self.ast.get(*id).name,
                Relation::QueryDef(id) => &self.ast.get(*id).name,
                Relation::SourceDef(id) => &self.ast.get(*id).name,
            };
            At::new(name, None)
        })
    }

    /// The nodes and the script with each relation of `once` read once, which has to be a program.
    fn changed(&self, once: &[Once<Relation>]) -> Option<(Ast, Id<Script>)> {
        let mut ast = self.ast.clone();
        let mut script = self.script;
        for item in once {
            let places = self.places(item);
            let places = [&places[0], &places[1]];
            let mut edit = |file: bool| {
                let after = with_one_read(&mut ast, [script; 2], places, item, file)?;
                let edits = [[script; 2], after];
                assert!(only_reads_once(&mut ast, edits, places, item), "{file}");
                Some(after)
            };
            // The one of a project keeps an INNER JOIN, with a relation of one row.
            edit(false)?;
            let after = edit(true)?;
            assert!(!only_reads_once(&mut ast, [[script; 2]; 2], places, item));
            script = after[1];
        }
        let result = analyze(&mut ast, script, None);
        let mut found = result.diagnostics.iter();
        let refused = found.find(|item| item.severity == Severity::Error);
        assert!(refused.is_none(), "{refused:?}");
        Some((ast, script))
    }
}

/// `RELATION in READER: PARTNER.FIELD, ...` of each read that becomes one.
fn found(query: &str) -> Vec<String> {
    let file = file(query);
    assert!(file.once("postgres").is_empty());
    let once = file.once("mysql");
    if file.changed(&once).is_none() {
        assert_eq!(once.len(), 1);
        return vec!["no edit".to_owned()];
    }
    (once.iter())
        .map(|item| {
            let [reader, relation] = file.places(item);
            let partners = item.partners.iter().map(|partner| {
                let read = match partner.read {
                    Read::Joined => "joined",
                    Read::Kept => "kept",
                    Read::Scalar => "scalar",
                };
                let kind = match &partner.columns[0].1 {
                    Column::Total(_) => "total".to_owned(),
                    Column::Before(step, ..) => {
                        format!("before by {:?} {}", step.parts, step.order)
                    }
                };
                format!("{} {read} {kind}", partner.name)
            });
            let partners: Vec<String> = partners.collect();
            let (relation, reader) = (relation.declaration, reader.declaration);
            format!("{relation} in {reader}: {}", partners.join(", "))
        })
        .collect()
}

fn none(query: &str) {
    assert_eq!(found(query), [""; 0], "{query}");
}

#[test]
fn its_own_total() {
    for query in [
        "query q:\n    from yearly\n    let t = total\n    cross join t\n    where yearly.revenue * 10 > t.total\n    select shop, year, share = yearly.revenue / t.total\n    order by t.top desc, shop, year\n",
        "query q:\n    from yearly\n    let t = total\n    inner join t on t.top == yearly.revenue\n    select shop, year, top\n    order by top, shop, year\n",
        "query q:\n    from shops\n    let t = total\n    cross join t\n    inner join yearly on yearly.shop == shops.shop and yearly.revenue == t.top\n    where any(s.shop == shops.shop for s in sales)\n    left join sales on sales.shop == shops.shop\n    where shops.city == \"Oslo\"\n    select shops.shop, t.top, sales.sale_id\n",
        "query q:\n    from shops\n    inner join yearly on yearly.shop == shops.shop\n    let t = total\n    inner join t on t.top == revenue\n    left join sales on sales.shop == shops.shop\n    let part = t.total\n    where part > 5\n    select shops.shop, part, sales.sale_id\n",
        "query q:\n    from yearly\n    let t = total\n    inner join t on t.top == revenue\n    let part = t.total\n    let w = window(partition by year order by shop)\n    select shop, part, n = row_number() window w\n",
    ] {
        assert_eq!(found(query), ["yearly in q: t joined total"], "{query}");
    }
}

#[test]
fn the_row_one_key_before() {
    let joined = |kind: &str, on: &str| {
        format!(
            "query q:\n    from yearly\n    let p = later\n    {kind} join p on {on}\n    select yearly.shop, yearly.year, last = p.revenue\n"
        )
    };
    let key = "p.shop == yearly.shop and p.next_year == yearly.year";
    let by = "before by {\"shop\"} year";
    assert_eq!(
        found(&joined("left", key)),
        [format!("yearly in q: p kept {by}")]
    );
    assert_eq!(
        found(&joined("inner", key)),
        [format!("yearly in q: p joined {by}")]
    );
    let itself = |on: &str| joined("left", on).replace("later", "yearly");
    for on in [
        "p.shop == yearly.shop and p.year == yearly.year - 1",
        "yearly.year == 1 + p.year and yearly.shop == p.shop",
    ] {
        assert_eq!(
            found(&itself(on)),
            [format!("yearly in q: p kept {by}")],
            "{on}"
        );
    }
    for on in [
        // Two years before, the next year, and the same year.
        "p.shop == yearly.shop and p.year == yearly.year - 2",
        "p.shop == yearly.shop and p.year == yearly.year + 1",
        "p.shop == yearly.shop and p.year == yearly.year",
        // A row of each shop.
        "p.year == yearly.year - 1",
        // Another condition, and another comparison.
        "p.shop == yearly.shop and p.year == yearly.year - 1 and p.revenue > 5",
        "p.shop == yearly.shop and p.year <= yearly.year - 1",
        "p.shop == yearly.shop or p.year == yearly.year - 1",
    ] {
        none(&itself(on));
    }
}

#[test]
fn both_at_once() {
    let query = "query q:\n    from yearly\n    let p = later\n    left join p on p.shop == yearly.shop and p.next_year == yearly.year\n    cross join total\n    select yearly.shop, yearly.year, change = yearly.revenue - p.revenue, total.top\n";
    let [item] = &found(query)[..] else {
        panic!("one relation");
    };
    assert!(
        item.contains("p kept before by") && item.contains("total joined total"),
        "{item}"
    );
}

#[test]
fn what_keeps_the_rule_out() {
    let with = |total: &str, join: &str| {
        format!(
            "query t:\n{total}\nquery q:\n    from yearly\n    {join}\n    select yearly.shop, yearly.year, t.x\n"
        )
    };
    let all = "    from yearly\n    select x = max(revenue)\n";
    assert_eq!(
        found(&with(all, "cross join t")),
        ["yearly in q: t joined total"]
    );
    // Totals of some rows, of the rows of one shop, and of the first rows.
    none(&with(
        "    from yearly\n    where year > 5\n    select x = max(revenue)\n",
        "cross join t",
    ));
    none(&with(
        "    from yearly\n    group by shop\n    select shop, x = max(revenue)\n",
        "inner join t on t.shop == yearly.shop",
    ));
    // The last digits of a sum of Floats depend on the order of the rows; the largest is one of them.
    none(&with(
        "    from yearly\n    select x = sum(best)\n",
        "cross join t",
    ));
    assert_eq!(
        found(&with(
            "    from yearly\n    select x = max(best)\n",
            "cross join t"
        ))
        .len(),
        1
    );
    // So do those of the mean of an Int, which adds up Floats. The mean of a Decimal is exact.
    let mean = |value: &str| {
        let total = format!("    from yearly\n    select x = avg({value})\n");
        found(&with(&total, "cross join t")).len()
    };
    assert_eq!(mean("revenue"), 1);
    assert_eq!(mean("revenue if year > 5 else 0"), 1);
    assert_eq!(mean("year"), 0);
    assert_eq!(mean("year if revenue > 5 else 0"), 0);
    assert_eq!(mean("revenue if best > 5.0 else 0"), 1);
    // No window counts distinct values.
    none(&with(
        "    from yearly\n    select x = count_distinct(revenue)\n",
        "cross join t",
    ));
    // The total stands beside no row that a JOIN fills.
    none(&with(all, "left join t on t.x > 5"));
    none(&with(all, "right join t on t.x == yearly.revenue"));
    none(&with(
        all,
        "cross join t\n    full join shops on shops.shop == yearly.shop",
    ));
    none(
        "query q:\n    from shops\n    left join yearly on yearly.shop == shops.shop\n    cross join total\n    select shops.shop, total.top\n",
    );
    // The later JOIN computes, and could fail for a row that the total's condition drops.
    let computed = |on: &str| {
        format!(
            "query q:\n    from yearly\n    inner join total on total.top == yearly.revenue\n    left join sales on sales.year == {on}\n    select yearly.shop, total.top, sales.sale_id\n"
        )
    };
    assert_eq!(
        found(&computed("yearly.year")),
        ["yearly in q: total joined total"]
    );
    none(&computed("yearly.year + 1"));
    // Another reader needs the rows as they are.
    none(
        "query q:\n    from yearly\n    cross join total\n    where any(o.shop == yearly.shop and o.year == 5 for o in yearly)\n    select yearly.shop, total.top\n",
    );
    // The one row beside itself.
    none(
        "query one:\n    from yearly\n    select x = max(revenue)\n\nquery q:\n    from one\n    let p = one\n    cross join p\n    select one.x, other = p.x\n",
    );
    // A table is read, and its groups by its own key are as many as its rows.
    let of = |keys: &str| {
        format!(
            "query g:\n    from sales\n    group by {keys}\n    select {keys}, v = sum(amount)\n\nquery t:\n    from g\n    select x = max(v)\n\nquery q:\n    from g\n    cross join t\n    select g.v, t.x\n"
        )
    };
    assert_eq!(found(&of("year")), ["g in q: t joined total"]);
    none(&of("sale_id"));
    let step = |keys: &str| {
        format!(
            "query g:\n    from sales\n    group by {keys}, year\n    select {keys}, year, v = sum(amount)\n\nquery q:\n    from g\n    let p = g\n    left join p on p.{keys} == g.{keys} and p.year == g.year - 1\n    select g.v, last = p.v\n"
        )
    };
    assert_eq!(found(&step("shop")).len(), 1);
    none(&step("sale_id"));
    none(
        "query t:\n    from sales\n    select x = max(amount)\n\nquery q:\n    from sales\n    cross join t\n    select sales.sale_id, t.x\n",
    );
}

/// `rates`, which computes `value` from the groups beside its total, with the reader's test of `year`.
fn computed(value: &str) -> String {
    format!(
        "query rates:\n    from yearly\n    select shop, year, revenue, rate = {value}\n\nquery t:\n    from rates\n    select x = max(year)\n\nquery q:\n    from rates\n    cross join t\n    where rates.year > 0\n    select rates.shop, rates.rate, t.x\n"
    )
}

#[test]
fn a_value_that_fails_for_a_row_that_the_reader_drops() {
    // MySQL merges `rates` into its reader, whose `where` drops the row of the year 0 first.
    for value in [
        "revenue / year",
        "year * 2",
        "Float(revenue)",
        "abs(year)",
        "coalesce(revenue, 0.0000000001)",
    ] {
        none(&computed(value));
    }
    for value in [
        "revenue",
        "coalesce(year, 0)",
        "coalesce(revenue, 0.000000001)",
        "year if revenue > 5 else None",
        "year is None",
    ] {
        assert_eq!(
            found(&computed(value)),
            ["rates in q: t joined total"],
            "{value}"
        );
    }
    let beside = |window: &str| {
        found(&computed(window).replace(
            "    where rates.year",
            "    inner join shops on shops.shop == rates.shop\n    where rates.year",
        ))
    };
    let framed = |start: &str| {
        beside(&format!(
            "max(revenue) window(order by year range between {start} preceding and current row)"
        ))
    };
    assert_eq!(framed("unbounded").len(), 1);
    assert_eq!(framed("2"), [""; 0]);
    let before = |default: &str| {
        beside(&format!(
            "lag(revenue, 1, {default}) window(order by shop, year)"
        ))
    };
    assert_eq!(before("0.000000001").len(), 1);
    assert_eq!(before("0.0000000001"), [""; 0]);
    let row_before = |test: &str| {
        format!(
            "query rates:\n    from yearly\n{test}    select shop, year, revenue\n\nquery q:\n    from rates\n    let p = rates\n    left join p on p.shop == rates.shop and p.year == rates.year - 1\n    where rates.year > 0\n    select rates.shop, last = p.revenue\n"
        )
    };
    assert_eq!(found(&row_before("    where revenue > 5\n")).len(), 1);
    none(&row_before("    where revenue / year > 5\n"));
    // What a relation below computes.
    let below = "query rates:\n    from yearly\n    select shop, year, rate = revenue / year\n\nquery fine:\n    from rates\n    select shop, year, rate\n\nquery t:\n    from fine\n    select x = max(year)\n\nquery q:\n    from fine\n    cross join t\n    select fine.shop, t.x\n";
    none(below);
    // The total of a value that can fail, which a reader without a row does not ask for, and a sum
    // around one where a condition drops rows first.
    let of = |total: &str, reader: &str| {
        format!(
            "query t:\n    from yearly\n    select x = {total}\n\nquery q:\n    from yearly\n    {reader}\n    select yearly.shop, t.x\n"
        )
    };
    let least = "cross join t\n    where yearly.year > 0 and yearly.revenue > t.x";
    assert_eq!(found(&of("max(revenue) * 2", least)).len(), 1);
    none(&of("max(revenue * 2)", least));
    none(&of(
        "max(revenue) * 2",
        "inner join t on yearly.revenue > t.x",
    ));
    none(&of(
        "max(revenue) * 2",
        "cross join t\n    inner join shops on shops.shop == yearly.shop",
    ));
    assert_eq!(
        found(&of("max(revenue)", "inner join t on yearly.revenue > t.x")).len(),
        1
    );
    none(&of(
        "max(revenue)",
        "inner join t on 100 / yearly.year > t.x",
    ));
    // Its last digits would come from the rows in another order.
    let floats = "query g:\n    from sales\n    group by shop, year\n    select shop, year, rate = sum(ratio)\n\nquery t:\n    from g\n    select x = max(year)\n\nquery q:\n    from g\n    cross join t\n    select g.shop, g.rate, t.x\n";
    assert_eq!(found(&floats.replace("sum(ratio)", "max(ratio)")).len(), 1);
    none(floats);
    none(&floats.replace("sum(ratio)", "avg(sale_id)"));
    let tests = floats.replace("sum(ratio)", "sum(1 if ratio > 5.0 else 0)");
    assert_eq!(found(&tests).len(), 1);
    // It stores groups with all that they show, before any reader tests them.
    let groups = "query g:\n    from sales\n    group by shop, year\n    select shop, year, rate = sum(amount) / count()\n\nquery t:\n    from g\n    select x = max(year)\n\nquery q:\n    from g\n    cross join t\n    where g.year > 0\n    select g.shop, g.rate, t.x\n";
    assert_eq!(found(groups), ["g in q: t joined total"]);
    // But it need not read them where another input has no row.
    none(&groups.replace(
        "    where g.year",
        "    inner join shops on shops.shop == g.shop\n    where g.year",
    ));
    // MySQL takes a test of the keys of the windows below them, to rows that `g` does not have.
    let keys = |test: &str| {
        format!(
            "query g:\n    from sales\n    where ratio > 5.0\n    group by sale_id, shop, year\n    select part = sale_id, shop, year, v = sum(amount)\n    order by part, shop, year\n    limit 9\n\nquery r:\n    from g\n    let p = g\n    left join p on p.part == g.part and p.shop == g.shop and p.year == g.year - 1\n    where {test}\n    select g.part, g.year, less = g.part - 9, last = p.v\n\nquery q:\n    from r\n    where r.less > 0\n    select r.part, r.last\n"
        )
    };
    let above = |test: &str| keys("g.part > 1").replace("r.less > 0", test);
    for test in ["g.part > 1", "100 / g.year > 1", "p.v * 2 > g.v"] {
        assert_eq!(
            found(&above("r.part > 0").replace("g.part > 1", test)).len(),
            1,
            "{test}"
        );
    }
    none(&above("r.part > 0").replace("g.part > 1", "100 / g.part > 1"));
    none(&above("100 / r.part > 1"));
    none(&above("r.less > 0"));
    // The check asks the same: a comparison has as many nodes as a quotient.
    let item = file(&computed("revenue == year")).once("mysql").remove(0);
    assert!(!file(&computed("revenue / year")).holds(&item));
    let total = |call: &str| computed("revenue").replace("max(year)", call);
    let item = file(&total("max(year)")).once("mysql").remove(0);
    assert!(!file(&total("avg(year)")).holds(&item));
}

#[test]
fn a_sum_of_floats_above_keeps_the_order_of_its_rows() {
    // The windows hand the rows on in their own order.
    let before = "    let p = yearly\n    left join p on p.shop == yearly.shop and p.year == yearly.year - 1\n";
    let earlier = format!("{before}    let earlier = Float(p.revenue)\n");
    let reader = |joins: &str, value: &str| {
        format!(
            "query q:\n    from yearly\n{joins}    group by yearly.shop\n    select yearly.shop, x = {value}, n = count(p.revenue)\n"
        )
    };
    let above = |value: &str| {
        format!(
            "query r:\n    from yearly\n{before}    select shop = yearly.shop, year = yearly.year, growth = Float(yearly.revenue) / Float(p.revenue)\n\nquery s:\n    from r\n    where year > 5\n    select shop, growth\n\nquery q:\n    from s\n    group by shop\n    select shop, x = {value}\n"
        )
    };
    let total = |value: &str| {
        format!(
            "query q:\n    from yearly\n    cross join total\n    select yearly.shop, total.top, x = {value} window(partition by yearly.shop)\n"
        )
    };
    let exact = [
        reader(before, "max(yearly.best)"),
        reader(before, "sum(yearly.revenue)"),
        reader(before, "avg(p.revenue)"),
        reader(before, "sum(1 if yearly.best > 1.0 else 0)"),
        above("sum(1 if growth > 0.0 else 0)"),
        total("sum(yearly.revenue)"),
    ];
    let floats = [
        reader(before, "sum(yearly.best)"),
        reader(before, "avg(yearly.year)"),
        reader(&earlier, "sum(earlier)"),
        above("avg(growth)"),
        above("sum(growth)"),
        total("sum(yearly.best)"),
    ];
    for query in &exact {
        assert!(!found(query).is_empty(), "{query}");
    }
    for query in &floats {
        none(query);
    }
    // The check asks the same.
    let item = file(&exact[0]).once("mysql").remove(0);
    assert!(!file(&floats[0]).holds(&item));
}

#[test]
fn a_name_with_another_meaning() {
    // The output `top` is not the field `top` of the total.
    let query = |order: &str| {
        format!(
            "query q:\n    from yearly\n    cross join total\n    select yearly.shop, yearly.year, total.top\n    order by {order}, shop, year\n"
        )
    };
    for order in ["top", "total.top"] {
        assert_eq!(found(&query(order)), ["yearly in q: total joined total"]);
    }
    // The row of an `any(...)` has the name of the total.
    let shadowed = "query q:\n    from yearly\n    cross join total\n    where any(total.shop == yearly.shop for total in shops)\n    select yearly.shop, yearly.revenue\n";
    assert_eq!(found(shadowed), ["no edit"]);
}

#[test]
fn the_check_refuses_what_the_law_does_not_give() {
    type Change<'a> = &'a dyn Fn(&mut Once<Relation>);
    let file = file(
        "query q:\n    from yearly\n    let p = later\n    left join p on p.shop == yearly.shop and p.next_year == yearly.year\n    cross join total\n    select yearly.shop, p.revenue, total.top\n",
    );
    let item = file.once("mysql").remove(0);
    let changed = |change: Change<'_>| {
        let mut other = item.clone();
        change(&mut other);
        other
    };
    let at = |kind: Read| {
        item.partners
            .iter()
            .position(|p| p.read == kind)
            .expect("a partner")
    };
    let (kept, joined) = (at(Read::Kept), at(Read::Joined));
    let wrong: [Change<'_>; 5] = [
        // A read that stays, and one of another kind.
        &|once| drop(once.partners.remove(joined)),
        &|once| once.partners[kept].read = Read::Joined,
        &|once| once.partners[joined].read = Read::Scalar,
        // The field of another output.
        &|once| {
            let first = once.partners[joined].columns[0].1.clone();
            once.partners[joined].columns[1].1 = first;
        },
        // The rows of all shops are one part.
        &|once| {
            for (_, column) in &mut once.partners[kept].columns {
                let Column::Before(step, ..) = column else {
                    panic!("a row before");
                };
                step.parts.clear();
            }
        },
    ];
    for change in wrong {
        assert!(!file.holds(&changed(change)));
    }
    // An edit with more than the rule says.
    let places = file.places(&item);
    let places = [&places[0], &places[1]];
    let mut ast = file.ast.clone();
    let before = [file.script; 2];
    let after = with_one_read(&mut ast, before, places, &item, true).expect("the edit");
    let mut other = ast.get(after[1]).clone();
    let Some(Definition::QueryDef(id)) = other.definitions.pop() else {
        panic!("a query");
    };
    let mut query = ast.get(id).clone();
    query.select_items.pop();
    other
        .definitions
        .push(Definition::QueryDef(ast.push(query)));
    let other = [ast.push(other); 2];
    assert!(!only_reads_once(&mut ast, [before, other], places, &item));
    let of_total = changed(&|once| {
        let first = once.partners[joined].columns[0].1.clone();
        once.partners[joined].columns[1].1 = first;
    });
    assert!(!only_reads_once(
        &mut ast,
        [before, after],
        places,
        &of_total
    ));
}
