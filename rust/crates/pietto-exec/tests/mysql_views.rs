//! Views as MySQL prints them: which the route reads, which columns MySQL may compute for a row that an
//! outer JOIN adds, and which views may choose their rows.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_exec::_project::project_mysql_view_admission::{Reason, called, refused_call, switches};
use pietto_exec::_project::project_mysql_view_source::{
    ViewDefinition, ViewLimits, ViewSourceError, lex, recognize_view, stopped_at,
};
use pietto_exec::_project::project_mysql_view_source_verification::{
    Key, SourceObject, ViewTraits, verify_closure, verify_view, view_traits,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;

fn key(name: &str) -> Key {
    ("t".to_owned(), name.to_owned())
}

fn text(name: &str, algorithm: &str, query: &str) -> String {
    format!(
        "CREATE ALGORITHM={algorithm} DEFINER=`root`@`%` SQL SECURITY DEFINER VIEW `t`.`{name}` AS {query}"
    )
}

fn read(name: &str, algorithm: &str, query: &str) -> Result<ViewDefinition, ViewSourceError> {
    let limits = ViewLimits::default();
    let sql = text(name, algorithm, query);
    recognize_view(&key(name), &sql, "utf8mb4", "utf8mb4_0900_bin", &limits)
}

fn object(name: &str, columns: &[&str], view: Option<ViewDefinition>) -> Arc<SourceObject> {
    let cell = |text: &str| PyValue::Str(text.into());
    Arc::new(SourceObject {
        key: key(name),
        kind: if view.is_some() { "VIEW" } else { "BASE TABLE" }.to_owned(),
        engine: view.is_none().then(|| "InnoDB".to_owned()),
        columns: (columns.iter())
            .map(|name| vec![cell(name), cell(""), cell("")])
            .collect(),
        native_definition: String::new(),
        view: view.map(Arc::new),
        context: Vec::new(),
    })
}

/// The traits of the view `name` of `all`, as an attempt that names each of its columns finds them.
fn judged(name: &str, all: &[Arc<SourceObject>]) -> Result<ViewTraits, String> {
    judged_with_names(name, all, true)
}

fn judged_with_names(
    name: &str,
    all: &[Arc<SourceObject>],
    english_names: bool,
) -> Result<ViewTraits, String> {
    // The order in which the acquisition finds them.
    fn visit(name: &Key, all: &[Arc<SourceObject>], order: &mut Vec<Arc<SourceObject>>) {
        let found = all.iter().find(|o| o.key == *name).expect("a relation");
        if order.iter().any(|o| o.key == *name) {
            return;
        }
        order.push(found.clone());
        for (_, schema, name) in found.view.iter().flat_map(|view| &view.references) {
            visit(&(schema.clone(), name.clone()), all, order);
        }
    }
    let (root, limits, mut order) = (key(name), ViewLimits::default(), Vec::new());
    visit(&root, all, &mut order);
    let closed = verify_closure(
        std::slice::from_ref(&root),
        &|_, _| true,
        &order,
        &[],
        &limits,
        &mut None,
    );
    closed.map_err(|e| e.0)?;
    let uneven = |_: &Key, column: &str| column == "f";
    let mut found = view_traits(&order, &uneven, english_names).map_err(|(_, e)| e.0)?;
    Ok(found.remove(&root).expect("the view"))
}

fn tables() -> Vec<Arc<SourceObject>> {
    let tables: [(&str, &[&str]); 4] = [
        ("a", &["id", "n", "v", "d"]),
        ("b", &["id", "a_id", "amt"]),
        ("c", &["id", "f"]),
        ("p", &["id"]),
    ];
    (tables
        .iter()
        .map(|(name, columns)| object(name, columns, None)))
    .collect()
}

#[test]
fn a_view_compares_the_value_behind_a_label() {
    let check = |collation: &str, left: &str, right: &str, predicate: &str| {
        let query =
            format!("select {left} AS `wd`,{right} AS `cut` from `t`.`a` having ({predicate})");
        let sql = text("v", "UNDEFINED", &query);
        let view = recognize_view(
            &key("v"),
            &sql,
            "utf8mb4",
            collation,
            &ViewLimits::default(),
        );
        let mut all = tables();
        all.push(object("v", &["wd", "cut"], Some(view.expect(&query))));
        judged("v", &all).map(|_| ())
    };
    let day = "dayname(`t`.`a`.`d`)";
    let general = "utf8mb4_general_ci";
    let no_pad = "utf8mb4_0900_ai_ci";
    let refused = Err("MYSQL_VIEW_LEXICAL_CONTEXT".to_owned());
    for predicate in [
        "`wd` = `cut`",
        "`cut` = `wd`",
        "`wd` = ifnull(NULL,`cut`)",
        "`wd` in (`cut`,'Friday')",
    ] {
        let padded = "left('Monday X',7)";
        assert_eq!(
            check(general, day, padded, predicate),
            refused,
            "{predicate}"
        );
        assert_eq!(check(no_pad, day, padded, predicate), Ok(()), "{predicate}");
        assert_eq!(
            check(general, day, "left('Monday X',6)", predicate),
            Ok(()),
            "{predicate}"
        );
        assert_eq!(
            check(no_pad, day, "left('MonDay X',6)", predicate),
            refused,
            "{predicate}"
        );
        assert_eq!(
            check("utf8mb4_0900_bin", day, "left('MonDay X',6)", predicate),
            Ok(()),
            "{predicate}"
        );
    }
    // Literal values alone use the collation of the definition.
    assert_eq!(
        check(general, "'Monday'", "left('Monday X',7)", "`wd`=`cut`"),
        Ok(())
    );
}

#[test]
fn a_cut_depends_on_the_letters_and_padding_it_keeps() {
    let check = |predicate: &str, collation: &str| {
        let query = format!("select 1 AS `x` from `t`.`a` where ({predicate})");
        let ddl = text("v", "UNDEFINED", &query);
        let view = recognize_view(
            &key("v"),
            &ddl,
            "utf8mb4",
            collation,
            &ViewLimits::default(),
        );
        let mut all = tables();
        all.push(object("v", &["x"], Some(view.expect(predicate))));
        judged("v", &all).map(|_| ())
    };
    let refused = Err("MYSQL_VIEW_LEXICAL_CONTEXT".to_owned());
    for (padded, wrong_case, cases) in [
        (
            false,
            false,
            &[
                "dayname(`t`.`a`.`d`) = left('Monday ',6)",
                "dayname(`t`.`a`.`d`) = left('MondayX',6)",
                "dayname(`t`.`a`.`d`) = ifnull(NULL,left('MondayX',6))",
                "lower(dayname(`t`.`a`.`d`)) = substring('monday x',1,6)",
                "dayname(`t`.`a`.`d`) = substr('aMonday X',2,6)",
                "dayname(`t`.`a`.`d`) = substr('xMonday',-6)",
                "dayname(`t`.`a`.`d`) = substr('xMonday',-(6))",
                "left('MondayX',-(1)) = dayname(`t`.`a`.`d`)",
                "substr(date_format(`t`.`a`.`d`,'%r'),-(3),3) = ' AM'",
                "left(date_format(`t`.`a`.`d`,'%r'),8) = '12:00:00'",
                "left(date_format(`t`.`a`.`d`,'%r'),10) = '12:00:00 A'",
                "substr(date_format(`t`.`a`.`d`,'%r'),4,5) = '00:00'",
                "substr(date_format(`t`.`a`.`d`,'%r'),4,7) = '00:00 A'",
                "left(date_format(`t`.`a`.`d`,'%Y %m'),4) = '2024'",
                "substring(date_format(`t`.`a`.`d`,'%Y %m'),1,6) = '2024 0'",
                "dayname(`t`.`a`.`d`) = left('MondayX',0)",
                "dayname(`t`.`a`.`d`) = substr('MondayX',-99)",
                "dayname(`t`.`a`.`d`) = substr('MondayX',0)",
            ][..],
        ),
        (
            true,
            false,
            &[
                "lower(dayname(`t`.`a`.`d`)) = substring('monday x',1,7)",
                "dayname(`t`.`a`.`d`) = substr('aMonday X',2,7)",
                "dayname(`t`.`a`.`d`) = substr('xMonday ',-7)",
                "dayname(`t`.`a`.`d`) = substr('Monday x',-(8),7)",
                "substr(date_format(`t`.`a`.`d`,'%r'),-(11),9) = '12:00:00'",
                "dayname(`t`.`a`.`d`) = substr('xMonday ',2,99)",
                "dayname(`t`.`a`.`d`) = left('Monday X',`t`.`a`.`id`)",
                "left(date_format(`t`.`a`.`d`,'%r'),9) = '12:00:00'",
                "substr(date_format(`t`.`a`.`d`,'%r'),4,6) = '00:00'",
                "left(date_format(`t`.`a`.`d`,'%r'),`t`.`a`.`id`) = '12:00:00'",
                "left(left(date_format(`t`.`a`.`d`,'%r'),10),9) = '12:00:00'",
                "left(date_format(`t`.`a`.`d`,'%Y %m'),5) = '2024'",
                "left(date_format(`t`.`a`.`d`,'%W %Y'),7) = 'Monday'",
                "left(from_unixtime(0,'%r'),9) = '12:00:00'",
                "left(time_format('00:00:00','%r'),9) = '12:00:00'",
                "left(date_format(`t`.`a`.`d`,'%h:%i:%s %p'),9) = '12:00:00'",
                "dayname(`t`.`a`.`d`) = left('Monday X',6.9)",
                "dayname(`t`.`a`.`d`) = left('Monday X',6+1)",
            ][..],
        ),
        (
            false,
            true,
            &[
                "dayname(`t`.`a`.`d`) = left('MonDayX',6)",
                "dayname(`t`.`a`.`d`) = substr('xmonDay',-(6))",
                "dayname(`t`.`a`.`d`) = substr('xMonday',-((2 * 3)))",
                "left(date_format(`t`.`a`.`d`,'%r'),10) = '12:00:00 a'",
            ][..],
        ),
    ] {
        for predicate in cases {
            let expected = |bad| if bad { refused.clone() } else { Ok(()) };
            let pad = check(predicate, "utf8mb4_general_ci");
            let ai = check(predicate, "utf8mb4_0900_ai_ci");
            assert_eq!(pad, expected(padded || wrong_case), "{predicate}");
            assert_eq!(ai, expected(wrong_case), "{predicate}");
            assert_eq!(check(predicate, "utf8mb4_0900_bin"), Ok(()), "{predicate}");
        }
    }
}

/// The traits of `v`, over the views `below` and [`tables`].
fn traits(
    algorithm: &str,
    query: &str,
    columns: &[&str],
    below: &[(&str, &str, &[&str])],
) -> Result<ViewTraits, String> {
    let mut all = tables();
    let views = (below.iter()).map(|(name, query, columns)| (*name, "UNDEFINED", *query, *columns));
    for (name, algorithm, query, columns) in views.chain([("v", algorithm, query, columns)]) {
        let view = read(name, algorithm, query).map_err(|e| e.0)?;
        all.push(object(name, columns, Some(view)));
    }
    judged("v", &all)
}

/// Each view of `fixtures/mysql_views.txt`, as the pinned server printed it with its own schema as the
/// current one and with another, and what the route says of it: the call or the word at which it is
/// refused, or what a statement that reads it has to know.
#[test]
fn each_view_that_the_server_printed_is_judged() {
    let list = include_str!("fixtures/mysql_views.txt");
    let mut lines = list.lines();
    let release = lines.next().and_then(|line| line.strip_prefix("MySQL "));
    let pinned = include_str!("../../pietto-observe/src/release.rs");
    assert!(pinned.contains(&format!("\"{}\"", release.expect("a release"))));
    let limits = ViewLimits::default();
    let lines: Vec<Vec<&str>> = lines.map(|line| line.split('\t').collect()).collect();
    let mut wrong = Vec::new();
    for text in [3, 4] {
        let view = |line: &Vec<&str>| {
            let name = key(&format!("v_{}", line[0]));
            recognize_view(&name, line[text], "utf8mb4", "utf8mb4_0900_bin", &limits)
        };
        let mut all = tables();
        for line in &lines {
            let columns: Vec<&str> = line[2].split(',').collect();
            let found = view(line).ok();
            all.extend(found.map(|view| object(&format!("v_{}", line[0]), &columns, Some(view))));
        }
        for line in &lines {
            let verdict = match view(line) {
                Err(_) => format!("at {}", stopped_at(line[text], &limits).unwrap_or_default()),
                Ok(view) => {
                    let tokens = lex(&view.sql, &limits).expect("tokens");
                    match refused_call(&view, &tokens) {
                        Some((name, why)) => format!("{why:?} {name}"),
                        None => judged(&format!("v_{}", line[0]), &all).map_or_else(
                            |refused| refused,
                            |found| {
                                let columns = |names: &BTreeSet<String>| {
                                    names.iter().cloned().collect::<Vec<_>>().join(",")
                                };
                                let mut said = Vec::new();
                                let off =
                                    switches([&found].into_iter()).join(",").replace("=off", "");
                                let known = [
                                    ("computed", columns(&found.computed)),
                                    ("queried", columns(&found.queried)),
                                    ("choice", found.choice.clone().unwrap_or_default()),
                                    ("clock", found.clock.clone().unwrap_or_default()),
                                    ("off", off),
                                ];
                                let known = known.iter().filter(|(_, value)| !value.is_empty());
                                said.extend(known.map(|(name, value)| format!("{name}={value}")));
                                format!("read {}", said.join(" ")).trim_end().to_owned()
                            },
                        ),
                    }
                }
            };
            if verdict != line[1] {
                wrong.push(format!("{}\t{verdict}", line[0]));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// MySQL merges a view and what it reads into the statement, so a computed column stays one through
/// each query that hands it on, until a query whose rows MySQL stores.
#[test]
fn a_computed_column_ends_where_mysql_stores_the_rows() {
    let below: &[(&str, &str, &[&str])] = &[(
        "k",
        "select `t`.`a`.`id` AS `id`,ifnull(`t`.`a`.`v`,0) AS `z` from `t`.`a`",
        &["id", "z"],
    )];
    let reads = "select `t`.`k`.`z` AS `z` from `t`.`k`";
    let joined = "select `x`.`id` AS `id`,`y`.`z` AS `z` from (`t`.`a` `x` left join `t`.`k` `y` on((`y`.`id` = `x`.`id`)))";
    for (algorithm, query, columns, computed) in [
        (
            "UNDEFINED",
            "select any_value(1) AS `z` from `t`.`a`".to_owned(),
            &["z"][..],
            Ok(vec!["z"]),
        ),
        ("UNDEFINED", reads.to_owned(), &["z"][..], Ok(vec!["z"])),
        (
            "MERGE",
            format!("select `w`.`z` AS `z` from ({reads}) `w`"),
            &["z"],
            Ok(vec!["z"]),
        ),
        (
            "UNDEFINED",
            format!("with `w` as ({reads}) select -(`w`.`z`) AS `z` from `w`"),
            &["z"],
            Ok(vec!["z"]),
        ),
        ("TEMPTABLE", reads.to_owned(), &["z"], Ok(vec![])),
        ("UNDEFINED", format!("{reads} limit 9"), &["z"], Ok(vec![])),
        (
            "UNDEFINED",
            format!("{reads} union all {reads}"),
            &["z"],
            Ok(vec![]),
        ),
        (
            "UNDEFINED",
            "select max(`t`.`k`.`z`) AS `z` from `t`.`k`".to_owned(),
            &["z"],
            Ok(vec![]),
        ),
        (
            "UNDEFINED",
            joined.to_owned(),
            &["id", "z"],
            Err("MYSQL_VIEW_COMPUTED_COLUMN"),
        ),
        (
            "UNDEFINED",
            joined.replace(
                "`t`.`k` `y`",
                "(select distinct `t`.`k`.`id` AS `id`,`t`.`k`.`z` AS `z` from `t`.`k`) `y`",
            ),
            &["id", "z"],
            Ok(vec![]),
        ),
        // MySQL merges a query whose subquery needs no value of it, with the columns beside it.
        (
            "UNDEFINED",
            "select `t`.`k`.`z` AS `z`,(select max(`t`.`a`.`v`) from `t`.`a`) AS `m` from `t`.`k`"
                .to_owned(),
            &["z", "m"],
            Ok(vec!["m", "z"]),
        ),
        (
            "UNDEFINED",
            joined.replace(
                "`t`.`k` `y`",
                "(select `t`.`a`.`id` AS `id`,(select count(0) from `t`.`a`) AS `z` from `t`.`a`) `y`",
            ),
            &["id", "z"],
            Err("MYSQL_VIEW_COMPUTED_COLUMN"),
        ),
        // MySQL takes a literal for the row that is missing too, but not None.
        (
            "UNDEFINED",
            "select `d`.`x` AS `z` from (select 1 AS `x` from `t`.`a`) `d`".to_owned(),
            &["z"],
            Ok(vec!["z"]),
        ),
        (
            "UNDEFINED",
            "select NULL AS `z` from `t`.`a`".to_owned(),
            &["z"],
            Ok(vec![]),
        ),
        // The condition of the JOIN itself stands before a row is missing, that of the JOIN around it
        // does not.
        (
            "UNDEFINED",
            "select `x`.`id` AS `z` from (`t`.`a` `x` left join `t`.`k` `y` on(((`y`.`id` = `x`.`id`) and (`y`.`z` = 1))))".to_owned(),
            &["z"],
            Ok(vec![]),
        ),
        (
            "UNDEFINED",
            "select `x`.`id` AS `z` from (`t`.`a` `x` join (`t`.`b` `w` left join `t`.`k` `y` on((`y`.`id` = `w`.`id`))) on((`y`.`z` = `x`.`id`)))".to_owned(),
            &["z"],
            Err("MYSQL_VIEW_COMPUTED_COLUMN"),
        ),
        // The outer JOIN keeps each row of its left side.
        (
            "UNDEFINED",
            joined.replace("`y`.`z`", "`y`.`id`"),
            &["id", "z"],
            Ok(vec![]),
        ),
    ] {
        let found = traits(algorithm, &query, columns, below);
        let found = found.map(|t| t.computed.into_iter().collect::<Vec<_>>());
        let expected = computed.map(|c| c.into_iter().map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(found, expected.map_err(str::to_owned), "{query}");
    }
}

/// A grouping over a text joins `'a'` and `'A'` where the text has the collation of the session that made
/// the view, or a column's own; a text under a condition and a count of it are no key.
#[test]
fn a_grouping_over_equal_texts_that_differ_is_known() {
    let label = "(case when (`t`.`a`.`v` > 1) then 'a' else 'A' end)";
    let queries = [
        (format!("select {label} AS `x`,count(0) AS `y` from `t`.`a` group by {label}"), "GROUP BY"),
        (format!("select distinct {label} AS `x`,1 AS `y` from `t`.`a`"), "DISTINCT"),
        ("select 'a' AS `x`,1 AS `y` from `t`.`a` union select 'A' AS `x`,1 AS `y` from `t`.`a`".to_owned(), "UNION"),
        (format!("select max({label}) AS `x`,1 AS `y` from `t`.`a`"), "max()"),
        ("select `t`.`a`.`v` AS `x`,sum((case when (`t`.`a`.`n` = 'a') then 1 else 0 end)) AS `y` from `t`.`a` group by `t`.`a`.`v`".to_owned(), ""),
        ("select `t`.`a`.`v` AS `x`,count(distinct 'a') AS `y` from `t`.`a` group by `t`.`a`.`v`".to_owned(), ""),
    ];
    for (query, choice) in &queries {
        for collation in [
            "utf8mb4_0900_bin",
            "utf8mb4_0900_ai_ci",
            "utf8mb4_general_ci",
        ] {
            let sql = text("v", "UNDEFINED", query);
            let view = recognize_view(
                &key("v"),
                &sql,
                "utf8mb4",
                collation,
                &ViewLimits::default(),
            );
            let mut all = tables();
            all.push(object("v", &["x", "y"], Some(view.expect(query))));
            let found = judged("v", &all).expect(query);
            let expected =
                Some(*choice).filter(|c| !c.is_empty() && collation != "utf8mb4_0900_bin");
            assert_eq!(found.choice.as_deref(), expected, "{collation}: {query}");
            assert_eq!(
                found.groups,
                expected.is_some_and(|c| c != "max()"),
                "{collation}: {query}"
            );
        }
    }
}

/// The text of a function over another value has the collation of the session that reads the view: under
/// `utf8mb4_0900_ai_ci` MySQL finds `dayname(d)` equal to `'MONDAY'`, and the route's session does not.
#[test]
fn a_text_compared_with_another_spelling_of_it_depends_on_the_reader() {
    let day = "dayname(`t`.`a`.`d`)";
    let below = format!("select {day} AS `w`,date_format(`t`.`a`.`d`,'%Y-%m') AS `m` from `t`.`a`");
    let read = |collation: &str, query: &str, english_names: bool| {
        let mut all = tables();
        for (name, columns, text_of) in [
            ("k", &["w", "m"][..], below.as_str()),
            ("v", &["x"][..], query),
        ] {
            let sql = text(name, "UNDEFINED", text_of);
            let limits = ViewLimits::default();
            let view = recognize_view(&key(name), &sql, "utf8mb4", collation, &limits);
            all.push(object(name, columns, Some(view.expect(query))));
        }
        judged_with_names("v", &all, english_names).map(|_| ())
    };
    let of = |collation: &str, query: &str| read(collation, query, true);
    let where_ = |test: &str| format!("select 1 AS `x` from `t`.`a` where ({test})");
    let alike = [
        where_(&format!("{day} = 'Monday'")),
        where_("date_format(`t`.`a`.`d`,'%Y') = date_format(`t`.`a`.`d`,'%m')"),
        where_(&format!("concat({day},'-',{day}) = 'Monday-Monday'")),
        where_(&format!("concat_ws('-',{day},{day}) = 'Monday-Monday'")),
        where_("date_format(`t`.`a`.`d`,'%Y-%m-%d') < '2024-01-01'"),
        where_(&format!("{day} in ('Saturday','Sunday')")),
        where_(&format!("upper({day}) = 'MONDAY'")),
        where_(&format!("left({day},3) like 'Mon%'")),
        where_(&format!("{day} = `t`.`a`.`n`")),
        where_(&format!("{day} = substr(`t`.`a`.`n`,2)")),
        where_(&format!("{day} = coalesce(NULL,'Monday')")),
        where_(&format!("({day} collate utf8mb4_0900_ai_ci) = 'MONDAY'")),
        where_("date_format(`t`.`a`.`d`,'%Y-%m') = '2024-01'"),
        where_("hex(`t`.`a`.`v`) = md5(`t`.`a`.`n`)").replace("md5", "hex"),
        format!("select {day} AS `x` from `t`.`a` group by {day}"),
        format!("select {day} AS `x` from `t`.`a` union all select 'none' AS `x` from `t`.`b`"),
        "select 1 AS `x` from `t`.`k` where ((`t`.`k`.`w` = 'Monday') and (`t`.`k`.`m` > '2024-01'))".to_owned(),
    ];
    let other = [
        where_(&format!("(select {day} from `t`.`a` limit 1) = 'MONDAY'")),
        format!(
            "select count(distinct `y`.`w`) AS `x` from (select {day} AS `w` from `t`.`a` union all select 'MONDAY' AS `w` from `t`.`b`) `y`"
        ),
        where_(&format!("{day} like '%Day'")),
        where_(&format!("{day} like 'Mon%Day'")),
        where_(&format!("{day} > '_'")),
        where_(&format!("{day} = 'Monday '")),
        where_("'2024+01' >= date_format(`t`.`a`.`d`,'%Y-%m')"),
        "select 1 AS `x` from `t`.`k` where (`t`.`k`.`m` > '2024+01')".to_owned(),
        where_("date_format(`t`.`a`.`d`,'%W%W') = 'Mondaymonday'"),
        where_("date_format(`t`.`a`.`d`,'%Y') = '２０２４'"),
        where_("date_format(`t`.`a`.`d`,'%q') = 'Q'"),
        where_(&format!("instr({day},'Day') = 4")),
        where_(&format!("{day} = 'MONDAY'")),
        where_(&format!("{day} in ('Saturday','sunday')")),
        where_(&format!("{day} like 'mon%'")),
        where_(&format!("{day} between 'a' and 'Z'")),
        where_(&format!("field({day},'MONDAY') = 1")),
        where_(&format!("concat({day},'x') = 'Mondayx'")),
        where_(&format!("(case {day} when 'MONDAY' then 1 else 0 end) = 1")),
        where_(&format!("strcmp(lower('January'),{day}) = 1")),
        where_(&format!("{day} > substr('January',2)")),
        where_(&format!("{day} = trim('M' from 'Monday')")),
        where_("hex(`t`.`a`.`v`) = md5(`t`.`a`.`n`)"),
        where_("date_format(`t`.`a`.`d`,'Q%Y') = 'q2024'"),
        format!("select {day} AS `x` from `t`.`a` union select 'MONDAY' AS `x` from `t`.`b`"),
        format!(
            "select coalesce({day},'none') AS `x` from `t`.`a` group by coalesce({day},'none')"
        ),
        "select 1 AS `x` from `t`.`k` where (`t`.`k`.`w` = 'MONDAY')".to_owned(),
    ];
    let refused = Err("MYSQL_VIEW_LEXICAL_CONTEXT".to_owned());
    for query in [
        where_("date_format(`t`.`a`.`d`,'%M') = 'Marz'"),
        where_("lower(monthname(`t`.`a`.`d`)) = 'marz'"),
        "select 1 AS `x` from `t`.`k` where (`t`.`k`.`w` = 'Monday')".to_owned(),
    ] {
        assert_eq!(
            read("utf8mb4_0900_ai_ci", &query, false),
            refused,
            "{query}"
        );
        assert_eq!(read("utf8mb4_0900_ai_ci", &query, true), Ok(()), "{query}");
        assert_eq!(read("utf8mb4_0900_bin", &query, false), Ok(()), "{query}");
    }
    // On 2024-01-01 a second title starts with a capital even without a word boundary.
    // Both creator collations below match the row. The binary reader drops it.
    let month = "monthname(`t`.`a`.`d`)";
    let joined = [
        where_(&format!("concat({day},{day}) = 'Mondaymonday'")),
        where_(&format!("concat({day},{month}) = 'Mondayjanuary'")),
        where_(&format!("concat(left({day},1),{month}) = 'Mjanuary'")),
        where_(&format!(
            "concat(ifnull({day},'~'),left({month},3)) = 'Mondayjan'"
        )),
        where_(&format!("concat_ws('',{day},{day}) = 'Mondaymonday'")),
        format!("select 1 AS `x` from `t`.`a` having (group_concat({day},{day}) = 'Mondaymonday')"),
        format!(
            "select 1 AS `x` from `t`.`a` having (group_concat({day} separator '') = 'Mondaymonday')"
        ),
    ];
    let explicit = where_(&format!(
        "(concat({day},{day}) collate utf8mb4_0900_ai_ci) = 'Mondaymonday'"
    ));
    // The relative order of '-' and '+' and the significance of a trailing space
    // can change which dates match even when the letters agree.
    let punctuation = where_("date_format(`t`.`a`.`d`,'%Y-%m-%d') < '2024+01+01'");
    let padding = where_("lower(date_format(`t`.`a`.`d`,'%W ')) = 'monday'");
    let upper = where_("upper(date_format(`t`.`a`.`d`,'%M ')) = 'JANUARY'");
    let prefix = where_("lower(left(date_format(`t`.`a`.`d`,'%W %Y'),7)) = 'monday'");
    let clock = where_("left(date_format(`t`.`a`.`d`,'%r'),9) = '12:00:00'");
    let literal = where_(&format!("{day} = left('Monday X',7)"));
    let inner = where_(&format!("{day} = ifnull(NULL,left('Monday X',7))"));
    let flipped = where_(&format!("lower({day}) = reverse(' yadnom')"));
    let sliced = where_("substr(lower(date_format(`t`.`a`.`d`,'%W %Y')),1,7) = 'monday'");
    let year = where_("substr(date_format(`t`.`a`.`d`,'%Y %m'),1,5) = '2024'");
    let reversed = where_("reverse(date_format(`t`.`a`.`d`,' %Y')) = '4202'");
    let trimmed = where_("trim(trailing 'X' from date_format(`t`.`a`.`d`,'%Y X')) = '2024'");
    let cut = where_("substring_index(date_format(`t`.`a`.`d`,'%Y -%m'),'-',1) = '2024'");
    for query in [
        &upper, &padding, &prefix, &sliced, &year, &reversed, &trimmed, &cut, &clock, &literal,
        &inner, &flipped,
    ] {
        assert_eq!(of("utf8mb4_general_ci", query), refused, "{query}");
        assert_eq!(of("utf8mb4_0900_ai_ci", query), Ok(()), "{query}");
        assert_eq!(of("utf8mb4_0900_bin", query), Ok(()), "{query}");
    }
    for query in [
        where_(&format!("{day} like 'M!Onday' escape '!'")),
        where_(&format!("substr({day},2) = 'Onday'")),
        where_("date_format(`t`.`a`.`d`,'%Y-%m-%d') between '2024-01-01' and '2024+12+31'"),
        format!(
            "select 1 AS `x` from `t`.`a` having (group_concat(lower({day}) separator 'X') = 'mondayxmonday')"
        ),
        "select 1 AS `x` from `t`.`a` having (group_concat(hex(1) separator 'x') = '1X1')"
            .to_owned(),
    ] {
        assert_eq!(of("utf8mb4_general_ci", &query), refused, "{query}");
        assert_eq!(of("utf8mb4_0900_ai_ci", &query), refused, "{query}");
        assert_eq!(of("utf8mb4_0900_bin", &query), Ok(()), "{query}");
    }
    for query in [
        where_(&format!("{day} = left('Monday X',6)")),
        where_("date_format(`t`.`a`.`d`,'%r') = '12:00:00 AM'"),
        where_("date_format(`t`.`a`.`d`,'%%r') = '%r'"),
        "select 1 AS `x` from `t`.`k` where (left(`t`.`k`.`w`,3) = 'Mon')".to_owned(),
        format!(
            "select 1 AS `x` from `t`.`a` having (group_concat(lower({month}) separator ':') = 'january:january')"
        ),
        format!(
            "select 1 AS `x` from `t`.`a` having (group_concat({day} separator '-') = 'Monday-Monday')"
        ),
        where_("date_format(`t`.`a`.`d`,'%Y-%m-%d') between '2024-01-01' and '2024-12-31'"),
    ] {
        assert_eq!(of("utf8mb4_general_ci", &query), Ok(()), "{query}");
        assert_eq!(of("utf8mb4_0900_ai_ci", &query), Ok(()), "{query}");
    }
    for (collation, extra) in [
        ("utf8mb4_0900_ai_ci", &punctuation),
        ("utf8mb4_general_ci", &padding),
    ] {
        for query in joined.iter().chain([extra]) {
            assert_eq!(of(collation, query), refused, "{collation} {query}");
        }
        assert_eq!(of(collation, &explicit), Ok(()), "{collation} {explicit}");
    }
    for query in joined.iter().chain([&punctuation, &padding]) {
        assert_eq!(of("utf8mb4_0900_bin", query), Ok(()), "{query}");
    }
    for (queries, expected) in [(&alike[..], Ok(())), (&other[..], refused)] {
        for query in queries {
            assert_eq!(of("utf8mb4_0900_ai_ci", query), expected, "{query}");
            assert_eq!(of("utf8mb4_0900_bin", query), Ok(()), "{query}");
        }
    }
    // The text of a CAST has the default collation of its character set for each reader. The catalog
    // names the one of the session that made the view, which matters where that one compares bytes.
    let cast = where_(&format!("cast({day} as char charset utf8mb4) = 'MONDAY'"));
    let given = cast.replace("utf8mb4)", "utf8mb4) collate utf8mb4_0900_bin");
    for (collation, query, expected) in [
        ("utf8mb4_0900_ai_ci", &cast, Ok(())),
        ("utf8mb4_bin", &cast, Ok(())),
        (
            "utf8mb4_0900_bin",
            &cast,
            Err("MYSQL_VIEW_LEXICAL_CONTEXT".to_owned()),
        ),
        ("utf8mb4_0900_bin", &given, Ok(())),
    ] {
        assert_eq!(of(collation, query), expected, "{collation} {query}");
    }
}

/// The time of the statement is another one when `recover()` reads the view again.
#[test]
fn a_view_that_reads_the_clock_says_so() {
    let below: &[(&str, &str, &[&str])] = &[(
        "k",
        "select `t`.`a`.`id` AS `id` from `t`.`a` where (`t`.`a`.`d` > (now() - interval 30 day))",
        &["id"],
    )];
    for (query, clock) in [
        ("select `t`.`k`.`id` AS `id` from `t`.`k`", Some("now")),
        (
            "select unix_timestamp() AS `id` from `t`.`a`",
            Some("unix_timestamp"),
        ),
        (
            "select unix_timestamp(`t`.`a`.`d`) AS `id` from `t`.`a`",
            None,
        ),
    ] {
        let found = traits("UNDEFINED", query, &["id"], below).expect(query);
        assert_eq!(found.clock.as_deref(), clock, "{query}");
    }
}

/// The other test can be in a view, including a sibling of the view with a subquery
/// in its LEFT JOIN condition. A negative test alone is safe.
#[test]
fn a_negative_test_can_have_a_partner_hidden_in_a_view() {
    use pietto_exec::_project::project_mysql_view_admission::tests_both_ways;

    let positive = "EXISTS (SELECT 1 FROM `app`.`v`)";
    for negative in [
        "NOT EXISTS (SELECT 1 FROM `app`.`w`)",
        "3 NOT IN (SELECT 1 FROM `app`.`w`)",
        "3 IN (SELECT 1 FROM `app`.`w`) IS NOT TRUE",
    ] {
        let query = format!("SELECT 1 WHERE {negative}");
        assert!(!tests_both_ways(&query, false));
        assert!(tests_both_ways(&query, true));
        assert!(tests_both_ways(&format!("{query} AND {positive}"), false));
    }
    assert!(tests_both_ways("SELECT 1 FROM `app`.`v`", true));
    assert!(!tests_both_ways("SELECT 'NOT EXISTS', 'EXISTS'", false));
}

/// A disk-backed UNION can lose distinct rows in a semijoin. This is independent of
/// collation and occurs when reading through another view too. UNION ALL is unaffected.
#[test]
fn distinct_union_preserves_different_rows_of_a_semijoin() {
    for (operator, needed) in [("union", true), ("union all", false)] {
        let body = format!(
            "select `a`.`id` AS `k` from `t`.`a` {operator} select `b`.`id` AS `k` from `t`.`b`"
        );
        let found = traits(
            "UNDEFINED",
            "select `w`.`k` AS `id` from `t`.`w`",
            &["id"],
            &[("w", &body, &["k"])],
        )
        .expect("a view over a union");
        assert_eq!(
            switches([&found].into_iter()).contains(&"duplicateweedout=off"),
            needed
        );
    }
}

/// A NULL can be missed by a lookup in the distinct union even through another view.
#[test]
fn null_lookups_can_be_hidden_in_views() {
    let union = "select `a`.`id` AS `k` from `t`.`a` union select `b`.`id` AS `k` from `t`.`b`";
    for (predicate, lookup) in [
        ("(`w`.`k` = 1)", false),
        ("(`w`.`k` is null)", false),
        ("(`w`.`k` in (1,2))", false),
        ("((`w`.`k` = 1) or (`w`.`k` is null))", true),
        ("((`w`.`k` = 1) or isnull(`w`.`k`))", true),
        ("((`w`.`k` = 1) or (`w`.`k` <=> NULL))", true),
        ("(not((`w`.`k` <> 1) and (`w`.`k` is not null)))", true),
        ("(1 not in (select `w`.`k` from `t`.`w`))", true),
    ] {
        let query = format!("select `w`.`k` AS `k` from `t`.`w` where {predicate}");
        let found = traits(
            "UNDEFINED",
            "select `x`.`k` AS `id` from `t`.`x`",
            &["id"],
            &[("w", union, &["k"]), ("x", &query, &["k"])],
        )
        .expect(predicate);
        assert!(found.distinct_union);
        assert_eq!(found.null_lookup, lookup, "{predicate}");
    }
}

/// A LIMIT in a view below two readers makes the choice in that view twice, unless MySQL stores
/// the intermediate CTE. Referencing two different views with identical texts is allowed.
#[test]
fn reads_of_the_same_view_are_counted_through_a_merged_query() {
    let limited = "select `t`.`a`.`id` AS `id` from `t`.`a` limit 1";
    let below: &[(&str, &str, &[&str])] = &[
        ("k", limited, &["id"]),
        ("l", limited, &["id"]),
        ("w", "select `t`.`k`.`id` AS `id` from `t`.`k`", &["id"]),
    ];
    let query =
        "select `x`.`id` AS `id` from (`t`.`k` `x` join `t`.`w` `y` on((`x`.`id` = `y`.`id`)))";
    let two = query.replace("`t`.`w`", "`t`.`l`");
    let cte = query.replace("`t`.`w`", "`c`").replace("`t`.`k`", "`c`");
    for (text, twice) in [
        (query.to_owned(), true),
        (two, false),
        (
            format!("with `c` as (select `k`.`id` AS `id` from `t`.`k`) {cte}"),
            true,
        ),
        (
            format!("with `c` as (select distinct `k`.`id` AS `id` from `t`.`k`) {cte}"),
            false,
        ),
    ] {
        let found = traits("UNDEFINED", &text, &["id"], below);
        assert_eq!(
            found.err().as_deref(),
            twice.then_some("MYSQL_SOURCE_VIEW_READ_TWICE"),
            "{text}"
        );
    }
}

#[test]
fn long_flat_chains_are_recognized_but_fail_the_tree_depth_check() {
    for query in [
        format!("select {}1 AS `v`", "1 + ".repeat(200)),
        format!("select {}1 AS `v`", "1 + ".repeat(16_000)),
        format!(
            "select 1 AS `v` from {}`t`.`a`",
            "`t`.`b` join ".repeat(200)
        ),
        format!(
            "{}select 1 AS `v`",
            "select 1 AS `v` union all ".repeat(200)
        ),
    ] {
        let view =
            read("v", "UNDEFINED", &query).expect("flat syntax within the token and edge limits");
        assert_eq!(
            verify_view(&view, &ViewLimits::default()).unwrap_err().0,
            "MYSQL_VIEW_RESOURCE_LIMIT"
        );
    }
}

/// MySQL writes a pair of parentheses around each sum and each JOIN, so a long one nests deep.
#[test]
fn a_sum_of_many_terms_and_many_joins_are_read() {
    let (mut sum, mut from) = ("`x`.`v`".to_owned(), "`t`.`a` `x`".to_owned());
    for n in 0..36 {
        sum = format!("({sum} + `x`.`id`)");
        from = format!("({from} join `t`.`b` `b{n}` on((`b{n}`.`id` = `x`.`id`)))");
    }
    let query = format!("select {sum} AS `z` from {from}");
    let found = traits("UNDEFINED", &query, &["z"], &[]).expect("a view");
    assert!(found.computed.is_empty() && found.joins);
}

/// A call that no list admits, wherever it stands, is found by the reader and by the verifier apart
/// from it; a name or a text that looks like one misleads neither.
#[test]
fn a_planted_call_is_found_wherever_it_stands() {
    let limits = ViewLimits::default();
    let refused = |query: &str| {
        let view = read("v", "UNDEFINED", query).expect(query);
        let found = refused_call(&view, &lex(&view.sql, &limits).expect("tokens"));
        let verified = verify_view(&view, &limits).err().map(|e| e.0);
        assert_eq!(
            found.is_some(),
            verified.as_deref() == Some("MYSQL_VIEW_UNQUALIFIED_CALL"),
            "{query}: {verified:?}"
        );
        found
    };
    for (planted, name, why) in [
        ("rand()", "rand", Reason::Volatile),
        ("uuid()", "uuid", Reason::Volatile),
        ("sysdate()", "sysdate", Reason::Volatile),
        ("sleep(0)", "sleep", Reason::Server),
        ("get_lock('a',0)", "get_lock", Reason::Server),
        ("database()", "database", Reason::Server),
        ("aes_decrypt(1,2)", "aes_decrypt", Reason::Unknown),
        ("`t`.`twice`(1)", "t.twice", Reason::Foreign),
        ("`upper`(1)", "upper", Reason::Foreign),
    ] {
        for query in [
            "select X AS `x` from `t`.`a`",
            "select (case when (X > 1) then 1 end) AS `x` from `t`.`a`",
            "select 1 AS `x` from `t`.`a` order by coalesce(X,1) desc",
            "select sum(X) OVER (PARTITION BY X ORDER BY X) AS `x` from `t`.`a`",
            "select 1 AS `x` from (`t`.`a` join `t`.`b` on((X = 1)))",
            "select 1 AS `x` from `t`.`a` group by X having (X > 1)",
            "with `w` as (select X AS `x` from `t`.`a`) select 1 AS `x` from `t`.`b`",
            "select 1 AS `x` from `t`.`a` where (1 in (select X from `t`.`b`))",
            "select 1 AS `x` from `t`.`a` union select X AS `x` from `t`.`b`",
            "select (1 between 0 and X) AS `x` from `t`.`a`",
        ] {
            let found = refused(&query.replace('X', planted));
            assert_eq!(found, Some((name.to_owned(), why)), "{query}");
        }
    }
    assert_eq!(
        refused("select 'rand(' AS `r`,`t`.`a`.`n` AS `rand(` from `t`.`a`"),
        None
    );
    let view = read("v", "UNDEFINED", "select now() AS `x`").expect("a view");
    let tokens = lex(&view.sql, &limits).expect("tokens");
    assert_eq!(called(&tokens, &view.tree), None);
}

/// What the reader does not know ends it, at a word that the refusal can name.
#[test]
fn an_unknown_form_is_refused_at_its_word() {
    for (query, word) in [
        (
            "select `t`.`a`.`id` AS `id` from `t`.`a` group by `t`.`a`.`id` with rollup",
            "WITH ROLLUP",
        ),
        (
            "select `t`.`a`.`id` AS `id` from `t`.`a` intersect select 1 AS `id`",
            "INTERSECT",
        ),
        (
            "with recursive `w` as (select 1 AS `id`) select `w`.`id` AS `id` from `w`",
            "RECURSIVE",
        ),
        (
            "select `d`.`id` AS `id` from (`t`.`a` join lateral (select 1 AS `id`) `d`)",
            "LATERAL",
        ),
        (
            "select 1 AS `id` from json_table('[]','$[*]' columns (`id` int path '$')) `j`",
            "JSON_TABLE",
        ),
        ("select 1 AS `id` from `t`.`a` FOR UPDATE", "FOR"),
        ("select 1 AS `id` from `t`.`a` USE INDEX (`k`)", "USE"),
        (
            "select (match `t`.`a`.`n` against ('x')) AS `id` from `t`.`a`",
            "`",
        ),
    ] {
        assert!(read("v", "UNDEFINED", query).is_err(), "{query}");
        let at = stopped_at(&text("v", "UNDEFINED", query), &ViewLimits::default());
        println!("{query}: {at:?}");
        if word != "`" {
            assert_eq!(at.as_deref(), Some(word), "{query}");
        }
    }
}
