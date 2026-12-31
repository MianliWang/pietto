//! `tests/test_execution_mysql_source.py` (base `c32efdd`): closed native-view structure and the
//! independent data-only closure.

use std::sync::Arc;

use pietto_exec::_project::project_mysql_view_source::{
    Node, ViewDefinition, ViewLimits, ViewSourceError, lex, recognize_view,
};
use pietto_exec::_project::project_mysql_view_source_verification::{
    Key, SourceObject, security_paths, verify_closure, verify_view,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;

fn key(name: &str) -> Key {
    ("phase66".to_owned(), name.to_owned())
}

fn text(value: &str) -> PyValue {
    PyValue::Str(pyvalue::PyStr::from(value))
}

/// `view(body, name="v", security="INVOKER")`.
fn try_view(body: &str, name: &str, security: &str) -> Result<ViewDefinition, ViewSourceError> {
    recognize_view(
        &key(name),
        &format!(
            "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY {security} VIEW `{name}` AS {body}"
        ),
        "utf8mb4",
        "utf8mb4_0900_bin",
        &ViewLimits::default(),
    )
}

fn view(body: &str, name: &str, security: &str) -> ViewDefinition {
    try_view(body, name, security).expect("recognize_view")
}

fn columns(rows: &[[&str; 3]]) -> Vec<Vec<PyValue>> {
    rows.iter()
        .map(|row| row.iter().map(|c| text(c)).collect())
        .collect()
}

fn object(
    key: Key,
    kind: &str,
    engine: Option<&str>,
    cols: &[[&str; 3]],
    view: Option<ViewDefinition>,
    context: &[PyValue],
) -> Arc<SourceObject> {
    Arc::new(SourceObject {
        key,
        kind: kind.to_owned(),
        engine: engine.map(str::to_owned),
        columns: columns(cols),
        view: view.map(Arc::new),
        context: context.to_vec(),
        native_definition: String::new(),
    })
}

fn context() -> Vec<PyValue> {
    ["server", "account", "role", "database", "transaction"]
        .iter()
        .map(|c| text(c))
        .collect()
}

/// `objects()`.
fn objects() -> (Vec<PyValue>, Vec<Arc<SourceObject>>) {
    let context = context();
    let root = view(
        "select `a`.`id` AS `id` from `a` union all select `a`.`id` AS `id` from `a`",
        "v",
        "INVOKER",
    );
    let nested = view("select `b`.`id` AS `id` from `b`", "a", "DEFINER");
    let records = vec![
        object(
            root.key.clone(),
            "VIEW",
            None,
            &[["id", "", ""]],
            Some(root),
            &context,
        ),
        object(
            nested.key.clone(),
            "VIEW",
            None,
            &[["id", "", ""]],
            Some(nested),
            &context,
        ),
        object(
            key("b"),
            "BASE TABLE",
            Some("InnoDB"),
            &[["id", "auto_increment", ""]],
            None,
            &context,
        ),
    ];
    (context, records)
}

fn closure(
    records: &[Arc<SourceObject>],
    context: &[PyValue],
) -> Result<Vec<(Key, i64, Key)>, ViewSourceError> {
    verify_closure(
        &[key("v")],
        &|_, _| true,
        records,
        context,
        &ViewLimits::default(),
        &mut None,
    )
}

/// `replace(record, **changes)` on a source object.
fn with(record: &Arc<SourceObject>, change: impl FnOnce(&mut SourceObject)) -> Arc<SourceObject> {
    let mut forged = (**record).clone();
    change(&mut forged);
    Arc::new(forged)
}

/// tests/test_execution_mysql_source.py::test_same_literal_is_not_a_call_and_lexer_spans_are_exact
#[test]
fn test_same_literal_is_not_a_call_and_lexer_spans_are_exact() {
    let prepared = view("select 'routine() FROM `other`' AS `x`", "v", "INVOKER");
    assert_eq!(
        verify_view(&prepared, &ViewLimits::default()).unwrap(),
        vec![]
    );
    let tokens = lex(&prepared.sql, &ViewLimits::default()).unwrap();
    assert!(tokens.iter().all(|t| {
        t.start < t.end && !prepared.sql[t.start as usize..t.end as usize].is_empty()
    }));
    assert!(
        lex(
            &format!("{} /* ignored? */", prepared.sql),
            &ViewLimits::default()
        )
        .is_err()
    );
    assert!(lex("select 'unterminated", &ViewLimits::default()).is_err());
    let three = ViewLimits {
        tokens: 3,
        ..ViewLimits::default()
    };
    assert!(lex(&prepared.sql, &three).is_err());
    assert!(
        try_view(
            &format!("select {}1 AS `x`", "NOT ".repeat(70)),
            "v",
            "INVOKER"
        )
        .is_err()
    );
}

/// tests/test_execution_mysql_source.py::test_token_and_reference_bounds_hold_at_the_documented_numbers
#[test]
fn test_token_and_reference_bounds_hold_at_the_documented_numbers() {
    let limits = ViewLimits::default();
    let text_ = format!("select {}", vec!["1"; 16384].join(","));
    assert_eq!(lex(&text_, &limits).unwrap().len(), 32768);
    let caught = lex(&format!("{text_} 1"), &limits).unwrap_err();
    assert_eq!(caught.0, "MYSQL_VIEW_TOKEN_LIMIT");
    let part = "select `x`.`id` AS `id` from `t` `x`";
    assert_eq!(
        view(&vec![part; 1024].join(" union all "), "v", "INVOKER")
            .references
            .len(),
        1024
    );
    let caught = try_view(&vec![part; 1025].join(" union all "), "v", "INVOKER").unwrap_err();
    assert_eq!(caught.0, "MYSQL_VIEW_EDGE_LIMIT");

    // Shallow enough for the syntax tree's bounds.
    fn balanced(count: usize, part: &str) -> String {
        if count == 1 {
            return part.to_owned();
        }
        let half = count / 2;
        format!(
            "({}) union all ({})",
            balanced(half, part),
            balanced(count - half, part)
        )
    }
    let context = context();
    let root = view("select `x`.`id` AS `id` from `a` `x`", "v", "INVOKER");
    let table = object(
        key("t"),
        "BASE TABLE",
        Some("InnoDB"),
        &[["id", "", ""]],
        None,
        &context,
    );
    // The source reads `a` once, and `a` reads `t` count times.
    let closure_of = |count: usize| {
        let nested = view(&balanced(count, part), "a", "INVOKER");
        vec![
            object(
                root.key.clone(),
                "VIEW",
                None,
                &[["id", "", ""]],
                Some(root.clone()),
                &context,
            ),
            object(
                nested.key.clone(),
                "VIEW",
                None,
                &[["id", "", ""]],
                Some(nested),
                &context,
            ),
            table.clone(),
        ]
    };
    let roots = [root.key.clone()];
    assert_eq!(
        verify_closure(
            &roots,
            &|_, _| true,
            &closure_of(1023),
            &context,
            &limits,
            &mut None
        )
        .unwrap()
        .len(),
        1024
    );
    let caught = verify_closure(
        &roots,
        &|_, _| true,
        &closure_of(1024),
        &context,
        &limits,
        &mut None,
    )
    .unwrap_err();
    assert_eq!(caught.0, "MYSQL_VIEW_EDGE_LIMIT");
}

/// tests/test_execution_mysql_source.py::test_complete_closure_keeps_repeated_edges_and_independent_verification
///
/// The Python test forbids `recognize_view` during `verify_closure`; the Rust verification module
/// names no view parser at all (it re-lexes only), checked over its source text.
#[test]
fn test_complete_closure_keeps_repeated_edges_and_independent_verification() {
    let module = include_str!("../../src/_project/project_mysql_view_source_verification.rs");
    assert!(!module.contains("recognize_view") && !module.contains("_Parser"));
    let (context, records) = objects();
    let edges = closure(&records, &context).unwrap();
    let ends: Vec<_> = edges.iter().map(|e| e.2.clone()).collect();
    assert_eq!(ends, vec![key("a"), key("b"), key("a")]);
}

/// tests/test_execution_mysql_source.py::test_complete_closure_discriminating_damages
#[test]
fn test_complete_closure_discriminating_damages() {
    for damage in [
        "missing",
        "extra",
        "reordered",
        "foreign",
        "engine",
        "virtual",
        "column",
        "edge",
        "coverage",
        "cycle",
    ] {
        let (context, original) = objects();
        let mut records = original.clone();
        let root_view = records[0].view.clone().expect("a root view");
        let last = records.len() - 1;
        match damage {
            "missing" => {
                records.pop();
            }
            "extra" => records.push(with(&records[last], |r| r.key = key("unused"))),
            "reordered" => records.reverse(),
            "foreign" => records[1] = with(&records[1], |r| r.context = vec![text("foreign")]),
            "engine" => records[last] = with(&records[last], |r| r.engine = Some("MyISAM".into())),
            "virtual" => {
                records[last] = with(&records[last], |r| {
                    r.columns = columns(&[["id", "VIRTUAL GENERATED", "hidden()"]]);
                });
            }
            "column" => {
                records[last] = with(&records[last], |r| {
                    r.columns = columns(&[["other", "", ""]])
                })
            }
            "edge" => {
                let mut forged = (*root_view).clone();
                forged.references = vec![];
                records[0] = with(&records[0], |r| r.view = Some(Arc::new(forged)));
            }
            "coverage" => {
                let tree = &root_view.tree;
                let mut forged = (*root_view).clone();
                forged.tree =
                    Node::new(&tree.rule, tree.start, tree.end - 1, tree.children.clone());
                records[0] = with(&records[0], |r| r.view = Some(Arc::new(forged)));
            }
            _ => {
                let cycle = view("select `v`.`id` AS `id` from `v`", "a", "INVOKER");
                records[1] = with(&records[1], |r| r.view = Some(Arc::new(cycle)));
            }
        }
        assert!(closure(&records, &context).is_err(), "{damage}");
    }
}

/// A `VIRTUAL` generated column stops what names it, a read of its table or the text of a view, and
/// nothing else.
#[test]
fn a_virtual_column_that_nobody_names_stops_nothing() {
    let context = context();
    let table = || {
        let cols = [["id", "", ""], ["Twice", "VIRTUAL GENERATED", "(`id` * 2)"]];
        object(
            key("b"),
            "BASE TABLE",
            Some("InnoDB"),
            &cols,
            None,
            &context,
        )
    };
    let refused = Err(ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED"));
    let of_table = |read: &'static str| {
        let read = move |place: usize, column: &str| place == 0 && column == read;
        verify_closure(
            &[key("b")],
            &read,
            &[table()],
            &context,
            &ViewLimits::default(),
            &mut None,
        )
        .map(|edges| edges.len())
    };
    assert_eq!(of_table("id"), Ok(0));
    assert_eq!(of_table("Twice"), refused);
    let of_view = |body: &str| {
        let label = if body.contains(" AS `n`") { "n" } else { "id" };
        let view = view(body, "v", "INVOKER");
        let cols = [[label, "", ""]];
        let view = object(key("v"), "VIEW", None, &cols, Some(view), &context);
        let limits = ViewLimits::default();
        // Nobody reads an output of the view; its table is a root too, of which `id` is read.
        let read = |place: usize, column: &str| place == 1 && column == "id";
        verify_closure(
            &[key("v"), key("b")],
            &read,
            &[view, table()],
            &context,
            &limits,
            &mut None,
        )
        .map(|edges| edges.len())
    };
    assert_eq!(of_view("select `b`.`id` AS `id` from `b`"), Ok(1));
    assert_eq!(of_view("select `b`.`twice` AS `n` from `b`"), refused);
    assert_eq!(
        of_view("select `b`.`id` AS `id` from `b` where (`b`.`Twice` = 4)"),
        refused
    );
    assert_eq!(
        of_view(
            "select `d`.`id` AS `id` from (select `b`.`id` AS `id`,`b`.`Twice` AS `x` from `b`) `d`"
        ),
        refused
    );
}

/// A table of columns `(name, definition)` as `SHOW CREATE TABLE` writes it, with an index over `g`
/// where it is `indexed`.
fn defined(cols: &[(&str, &str)], indexed: bool) -> Arc<SourceObject> {
    let rows: Vec<_> = (cols.iter())
        .map(|(name, definition)| {
            let generated = definition.contains(" GENERATED ");
            [*name, if generated { "STORED GENERATED" } else { "" }, ""]
        })
        .collect();
    let mut lines: Vec<_> = (cols.iter())
        .map(|(name, definition)| format!("  `{name}` {definition}"))
        .collect();
    if indexed {
        lines.push("  UNIQUE KEY `k` (`id`,`g`)".to_owned());
    }
    lines.push("  CONSTRAINT `b_chk_1` CHECK ((`g` is not null))".to_owned());
    let lines = lines.join(",\n");
    let options = "ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_bin";
    let object = object(
        key("b"),
        "BASE TABLE",
        Some("InnoDB"),
        &rows,
        None,
        &context(),
    );
    with(&object, |table| {
        table.native_definition = format!("CREATE TABLE `b` (\n{lines}\n) {options}");
    })
}

const OPERANDS: [(&str, &str); 16] = [
    ("id", "bigint NOT NULL"),
    ("a", "bigint DEFAULT NULL"),
    ("b", "int DEFAULT NULL"),
    ("d", "decimal(10,4) DEFAULT NULL"),
    ("e", "decimal(10,2) DEFAULT NULL"),
    ("f", "double DEFAULT NULL"),
    ("h", "double DEFAULT NULL"),
    ("t", "varchar(20) DEFAULT NULL"),
    (
        "u",
        "varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci DEFAULT NULL",
    ),
    ("ts", "datetime(6) DEFAULT NULL"),
    ("us", "datetime(3) DEFAULT NULL"),
    ("dt", "date DEFAULT NULL"),
    ("at", "timestamp(6) NULL DEFAULT NULL"),
    ("note", "tinytext"),
    ("uid", "binary(16) DEFAULT NULL"),
    ("doc", "json DEFAULT NULL"),
];

fn generated(own: &str, expression: &str, indexed: bool) -> Arc<SourceObject> {
    let own = format!("{own} GENERATED ALWAYS AS ({expression}) STORED");
    defined(&[&OPERANDS[..], &[("g", &own)]].concat(), indexed)
}

/// `table` for an account without a right on its last column: only the definition shows that one.
fn hidden(table: &Arc<SourceObject>) -> Arc<SourceObject> {
    with(table, |table| {
        table.columns.pop();
    })
}

/// MySQL reads an indexed generated column in place of its expression, whatever type the column has.
/// Measured on 8.4.13 (each form that Pietto writes beside a column of each type): the rows stay the
/// same exactly where the column holds the value. A CAST with fewer digits is the same to MySQL as
/// Pietto's own, the column of a CAST or a COLLATE stands for its operand too, and a TIMESTAMP read or
/// stored passes through the time zone of whoever wrote the row.
#[test]
fn an_indexed_generated_column_that_does_not_hold_its_expression_counts_as_read() {
    let refused = Err(ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED"));
    let read = |table: &Arc<SourceObject>, named: &[&str]| {
        let mut found = None;
        let read = |_: usize, column: &str| named.contains(&column);
        let limits = ViewLimits::default();
        let roots = [key("b")];
        let tables = std::slice::from_ref(table);
        let closure = verify_closure(&roots, &read, tables, &context(), &limits, &mut found);
        assert_eq!(found.is_some(), closure.is_err());
        assert!(found.is_none_or(|g| g.column == "g" && g.replaces));
        closure.map(|edges| edges.len())
    };
    let all = OPERANDS.map(|(name, _)| name);
    for (own, expression) in [
        ("float", "(`f` - `h`)"),
        ("float", "(cast(`a` as double) + `f`)"),
        ("double(10,2)", "(-(`f`))"),
        ("float", "(case when (`a` > `b`) then `f` else NULL end)"),
        ("decimal(12,2)", "(`f` + `h`)"),
        ("decimal(12,2)", "coalesce(`d`,`e`)"),
        (
            "decimal(12,2)",
            "(case when (`a` > `b`) then -(`d`) else `e` end)",
        ),
        ("decimal(10,0)", "abs(`e`)"),
        ("decimal(12,2)", "cast((`d` * `a`) as decimal(29,4))"),
        // A CAST that drops digits, whatever the column holds and wherever the CAST stands.
        ("decimal(12,2)", "cast((`d` * `a`) as decimal(12,2))"),
        ("decimal(20,6)", "cast((`d` * `e`) as decimal(12,2))"),
        ("decimal(20,6)", "cast((`d` * -(`e`)) as decimal(20,5))"),
        ("decimal(10,2)", "cast((`d` + `e`) as decimal(10,2))"),
        (
            "decimal(20,6)",
            "cast((`d` * cast(1.5 as decimal(2,0))) as decimal(20,6))",
        ),
        ("double", "cast(`d` as float)"),
        ("double", "(cast(`a` as float) + `f`)"),
        ("date", "cast(cast(`ts` as datetime) as date)"),
        ("bigint", "sign(cast((`d` * `e`) as decimal(12,2)))"),
        ("tinyint(1)", "(cast((`d` * `e`) as decimal(12,2)) > 1)"),
        (
            "bigint",
            "(case when (cast((`d` * `e`) as decimal(12,2)) > 1) then `a` else `id` end)",
        ),
        // A TIMESTAMP is what the time zone of the writer made of it.
        ("datetime(6)", "cast(`at` as datetime(6))"),
        ("date", "cast(cast(`at` as datetime(6)) as date)"),
        ("timestamp(6)", "coalesce(`ts`,`us`)"),
        ("timestamp", "coalesce(`dt`,`dt`)"),
        // Texts as Pietto writes them, each literal in a `CAST`.
        ("float", "(case when (`a` > 1) then `f` else `h` end)"),
        (
            "float",
            "(case when (((`f` / `h`) = 0) and (`f` <> 0)) then (cast(9223372036854775807 as signed) \
             + cast(1 as signed)) else (`f` / `h`) end)",
        ),
        (
            "decimal(9,1)",
            "cast(coalesce(`d`,cast(0 as signed)) as decimal(10,4))",
        ),
        (
            "varchar(50) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
            "(cast(concat(`t`,`u`) as char(40) charset utf8mb4) collate utf8mb4_0900_bin)",
        ),
        ("int", "nullif(`d`,`e`)"),
        ("year", "(`a` + `b`)"),
        ("varchar(20)", "(`a` + `b`)"),
        ("datetime", "coalesce(`ts`,`us`)"),
        ("datetime(3)", "coalesce(`us`,`ts`)"),
        ("date", "coalesce(`ts`,`dt`)"),
        ("time", "cast(`ts` as date)"),
        ("char(20)", "coalesce(`t`,`t`)"),
        (
            "varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
            "trim(`t`)",
        ),
        ("varchar(20)", "coalesce(`t`,`u`)"),
        ("varchar(20)", "trim(`u`)"),
        // MySQL cuts spaces at the end without an error.
        ("varchar(19)", "coalesce(`t`,`t`)"),
        ("varchar(254)", "coalesce(`note`,`t`)"),
        ("binary(20)", "coalesce(`uid`,`uid`)"),
        (
            "tinytext",
            "coalesce(`t`,(cast(`a` as char(64) charset utf8mb4) collate utf8mb4_0900_bin))",
        ),
        (
            "text",
            "(cast(lower(`t`) as char charset utf8mb4) collate utf8mb4_0900_bin)",
        ),
        // MySQL reads the column of a CAST, of a COLLATE and of both for the operand too, which the
        // column does not hold, though it holds the CAST.
        ("date", "cast(coalesce(`ts`,`us`) as date)"),
        ("time(6)", "cast(coalesce(`ts`,`us`) as time(6))"),
        ("year", "cast(coalesce(`dt`,`dt`) as year)"),
        ("bigint", "cast(coalesce(`ts`,`us`) as signed)"),
        ("bigint", "cast((`f` - `h`) as signed)"),
        ("decimal(20,6)", "cast((`f` - `h`) as decimal(20,6))"),
        ("bigint unsigned", "cast((`a` - `b`) as unsigned)"),
        (
            "varchar(20)",
            "cast((`a` - `b`) as char(20) charset utf8mb4)",
        ),
        (
            "varchar(20)",
            "(cast(abs(`d`) as char(20) charset utf8mb4) collate utf8mb4_0900_bin)",
        ),
        (
            "varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
            "(trim(`t`) collate utf8mb4_0900_ai_ci)",
        ),
        (
            "varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
            "(cast(trim(`t`) as char(20) charset utf8mb4) collate utf8mb4_0900_ai_ci)",
        ),
        // The collation of such a CAST is the one of the session that made the table.
        ("varchar(20)", "cast(trim(`t`) as char(20) charset utf8mb4)"),
        (
            "varbinary(20)",
            "cast(trim(`t`) as char(20) charset binary)",
        ),
        (
            "varbinary(20)",
            "cast(trim(`u`) as char(20) charset binary)",
        ),
    ] {
        let case = format!("{own}: {expression}");
        assert_eq!(
            read(&generated(own, expression, true), &all),
            refused,
            "{case}"
        );
        assert_eq!(
            read(&hidden(&generated(own, expression, true)), &all),
            refused,
            "{case}"
        );
        // Without an index, and where the statement does not name each operand, it stays unread.
        assert_eq!(
            read(&generated(own, expression, false), &all),
            Ok(0),
            "{case}"
        );
        for left_out in all
            .iter()
            .filter(|name| expression.contains(&format!("`{name}`")))
        {
            let named: Vec<_> = all
                .iter()
                .copied()
                .filter(|name| name != left_out)
                .collect();
            assert_eq!(
                read(&generated(own, expression, true), &named),
                Ok(0),
                "{case}"
            );
        }
    }
    for (own, expression) in [
        ("double", "(`f` - `h`)"),
        ("bigint", "(`a` * `b`)"),
        ("int", "(`a` + `b`)"),
        ("tinyint(1)", "(`f` > `h`)"),
        ("tinyint(1)", "(`dt` is null)"),
        ("tinyint(1)", "((`d` * `e`) > 100)"),
        ("tinyint(1)", "(case when (`dt` is null) then 1 else 0 end)"),
        ("bit(1)", "(`a` > `b`)"),
        ("bigint", "coalesce(`a`,cast(0 as signed))"),
        ("decimal(20,0)", "(`a` + `b`)"),
        ("decimal(12,4)", "coalesce(`d`,`e`)"),
        ("decimal(10,2)", "abs(`e`)"),
        ("decimal(12,4)", "cast((`d` * `a`) as decimal(12,4))"),
        (
            "decimal(20,4)",
            "cast(((`e` * `e`) + coalesce(`d`,`e`)) as decimal(20,4))",
        ),
        ("double", "cast(`d` as double)"),
        ("datetime(3)", "cast(`us` as datetime(3))"),
        // No SQL of Pietto has these: a bare number, a `Float` or a text as a DECIMAL or a DATETIME.
        ("decimal(12,2)", "cast((`d` * 1.13) as decimal(12,2))"),
        (
            "decimal(12,2)",
            "cast(round((`d` * `e`),2) as decimal(12,2))",
        ),
        ("decimal(12,2)", "cast(`f` as decimal(12,2))"),
        ("datetime", "cast(`t` as datetime)"),
        // Nor a TIMESTAMP that it reads without a CAST to `DATETIME(6)`.
        ("timestamp", "coalesce(`at`,`at`)"),
        ("date", "cast(`at` as date)"),
        ("tinyint(1)", "(`at` > `ts`)"),
        ("tinyint(1)", "(`at` is null)"),
        ("datetime(6)", "coalesce(`ts`,`us`)"),
        ("date", "cast(`ts` as date)"),
        ("datetime", "cast(`ts` as date)"),
        ("varchar(20)", "trim(`t`)"),
        ("varchar(9)", "coalesce(trim(`t`),trim(`t`))"),
        ("binary(16)", "coalesce(`uid`,`uid`)"),
        ("varchar(255)", "coalesce(`note`,`t`)"),
        ("tinytext", "coalesce(`note`,`t`)"),
        (
            "varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
            "trim(`u`)",
        ),
        // MySQL puts no column in the place of another, whatever its collation.
        (
            "varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
            "`t`",
        ),
        // No SQL of Pietto has these bare: it casts each `Decimal` that it computes.
        ("decimal(12,2)", "(`d` * `e`)"),
        ("decimal(12,2)", "(`d` - `e`)"),
        ("decimal(12,2)", "(`e` * (1 - `d`))"),
        ("decimal(10,2)", "coalesce(`d`,0)"),
        ("float", "(`f` * `h`)"),
        ("float", "json_extract(`doc`,_utf8mb4'$.it\\'s')"),
        (
            "varchar(20)",
            "json_unquote(json_extract(`doc`,_utf8mb4'$.) STORED'))",
        ),
        (
            "varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci",
            "lower(`t`)",
        ),
        ("char(64)", "sha2(`t`,256)"),
        ("smallint", "year(`ts`)"),
        ("date", "(`ts` + interval 30 day)"),
        ("tinyint", "(`a` & 1)"),
        // A CAST or a COLLATE that holds its operand, and a CAST around a second one, into which MySQL
        // does not look.
        ("bigint", "cast((`a` - `b`) as signed)"),
        ("decimal(20,6)", "cast((`a` - `b`) as decimal(20,6))"),
        ("double", "cast((`f` - `h`) as double)"),
        ("datetime(6)", "cast(coalesce(`ts`,`us`) as datetime(6))"),
        ("datetime", "cast(coalesce(`dt`,`dt`) as datetime)"),
        ("date", "cast(cast(coalesce(`ts`,`us`) as date) as date)"),
        (
            "bigint",
            "cast(cast((`d` * `e`) as decimal(20,6)) as signed)",
        ),
        ("varchar(20)", "(trim(`t`) collate utf8mb4_0900_bin)"),
        (
            "varchar(20)",
            "(cast(trim(`t`) as char(20) charset utf8mb4) collate utf8mb4_0900_bin)",
        ),
        // Pietto orders and groups a text of another collation only under a COLLATE of its own, and
        // writes one around the text that folds beside another.
        (
            "varchar(20)",
            "(coalesce(`t`,`u`) collate utf8mb4_0900_bin)",
        ),
        ("varchar(20)", "(trim(`u`) collate utf8mb4_0900_bin)"),
        ("varchar(20)", "cast(trim(`u`) as char(20) charset utf8mb4)"),
        (
            "varchar(20)",
            "(cast(trim(`u`) as char charset utf8mb4) collate utf8mb4_0900_bin)",
        ),
    ] {
        let table = generated(own, expression, true);
        assert_eq!(read(&table, &all), Ok(0), "{own}: {expression}");
        assert_eq!(read(&hidden(&table), &all), Ok(0), "{own}: {expression}");
    }
    // A hidden column that is not generated, though an index has it.
    let plain = defined(&[&OPERANDS[..], &[("g", "float NOT NULL")]].concat(), true);
    assert_eq!(read(&hidden(&plain), &all), Ok(0));
}

/// MySQL keeps an expression of an index as a hidden column of the expression's own type, so only what
/// the expression itself loses counts.
#[test]
fn an_index_whose_expression_loses_digits_or_a_time_zone_counts_as_read() {
    let refused = Err(ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED"));
    let read = |parts: &str, named: &[&str]| {
        let table = with(&defined(&OPERANDS, false), |table| {
            let line = format!("  KEY `by ``(day` ({parts}) /*!80000 INVISIBLE */,\n  CONSTRAINT ");
            table.native_definition = table.native_definition.replace("  CONSTRAINT ", &line);
        });
        let mut found = None;
        let read = |_: usize, column: &str| named.contains(&column);
        let limits = ViewLimits::default();
        let closure = verify_closure(
            &[key("b")],
            &read,
            &[table],
            &context(),
            &limits,
            &mut found,
        );
        assert_eq!(found.is_some(), closure.is_err());
        assert!(found.is_none_or(|g| g.column == "by `(day" && g.replaces && g.index));
        closure.map(|edges| edges.len())
    };
    let all = OPERANDS.map(|(name, _)| name);
    for (parts, expected) in [
        ("(cast((`d` * `e`) as decimal(12,2)))", refused.clone()),
        ("(cast((`d` * `e`) as decimal(20,6)))", Ok(0)),
        ("(cast(`d` as float))", refused.clone()),
        // Behind the prefix of a column, and beside an expression that no view can have.
        (
            "`t`(4),(cast(`at` as datetime(6))) DESC,((`a` & 1))",
            refused.clone(),
        ),
        (
            "((`a` & 1)),(json_unquote(json_extract(`doc`,_utf8mb4'$.a)(')))",
            Ok(0),
        ),
        ("(cast(`at` as date))", Ok(0)),
        ("(cast(`ts` as date))", Ok(0)),
        ("(cast(coalesce(`ts`,`us`) as date))", refused.clone()),
        ("(cast(cast(coalesce(`ts`,`us`) as date) as date))", Ok(0)),
        (
            "((coalesce(`t`,`t`) collate utf8mb4_0900_ai_ci))",
            refused.clone(),
        ),
        ("((coalesce(`t`,`t`) collate utf8mb4_0900_bin))", Ok(0)),
        ("((coalesce(`u`,`u`) collate utf8mb4_0900_bin))", Ok(0)),
        ("((`t` collate utf8mb4_0900_ai_ci))", Ok(0)),
        ("(coalesce(`t`,`t`)),(abs(`d`)),((`f` + `h`))", Ok(0)),
        ("`at`,`d`", Ok(0)),
    ] {
        assert_eq!(read(parts, &all), expected, "{parts}");
        assert_eq!(read(parts, &["id", "a", "e"]), Ok(0), "{parts}");
    }
}

/// A quoted name can hold a line break, and a quoted name or text the words that stand around the
/// expression of a generated column.
#[test]
fn no_name_and_no_text_hides_a_generated_column_or_an_index() {
    let found = |table: &Arc<SourceObject>| {
        let mut found = None;
        let limits = ViewLimits::default();
        let tables = std::slice::from_ref(table);
        let read = |_: usize, _: &str| true;
        let closure = verify_closure(&[key("b")], &read, tables, &context(), &limits, &mut found);
        assert_eq!(found.is_some(), closure.is_err());
        found.map(|g| g.column)
    };
    let written = |table: &Arc<SourceObject>, from: &str, to: &str| {
        assert!(table.native_definition.contains(from));
        with(table, |table| {
            table.native_definition = table.native_definition.replace(from, to);
        })
    };
    let difference = "(`f` - `h`)";
    for name in ["a\n  b", "a GENERATED ALWAYS AS b", "a`\n  KEY b"] {
        let quoted = format!("`{}`", name.replace('`', "``"));
        for (own, expected) in [("float", Some(name.to_owned())), ("double", None)] {
            let table = written(&generated(own, difference, true), "`g`", &quoted);
            let table = with(&table, |table| {
                table.columns.last_mut().expect("the generated column")[0] = text(name);
            });
            assert_eq!(found(&table), expected, "{own}: {name}");
            assert_eq!(found(&hidden(&table)), expected, "{own}: {name}");
            // An operand and an index of that name.
            let expected = expected.map(|_| "g".to_owned());
            for other in ["`f`", "`k`"] {
                let table = written(&generated(own, difference, true), other, &quoted);
                assert_eq!(found(&table), expected, "{own}: {name} for {other}");
            }
        }
        let index = format!("  KEY {quoted} ((cast(`d` as float))),\n  CONSTRAINT ");
        let table = written(&defined(&OPERANDS, false), "  CONSTRAINT ", &index);
        assert_eq!(found(&table), Some(name.to_owned()));
    }
    for (own, expression) in [
        (
            "enum('x GENERATED ALWAYS AS (y) STORED')",
            "coalesce(`t`,`t`)",
        ),
        (
            "float",
            "(case when (`t` = _utf8mb4'it\\'s) STORED') then `f` else `h` end)",
        ),
    ] {
        let table = generated(own, expression, true);
        assert_eq!(found(&table), Some("g".to_owned()), "{own}: {expression}");
        assert_eq!(
            found(&hidden(&table)),
            Some("g".to_owned()),
            "{own}: {expression}"
        );
    }
}

/// The text of a view computes as its author wrote it, so there a rounded product counts too; a view
/// that only hands the operands on multiplies nothing.
#[test]
fn a_view_that_computes_what_an_indexed_generated_column_rounds_is_refused() {
    let refused = Err(ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED"));
    let read = |body: &str, table: Arc<SourceObject>| {
        let view = view(body, "v", "INVOKER");
        let view = object(
            key("v"),
            "VIEW",
            None,
            &[["n", "", ""]],
            Some(view),
            &context(),
        );
        verify_closure(
            &[key("v")],
            &|_, _| true,
            &[view, table],
            &context(),
            &ViewLimits::default(),
            &mut None,
        )
        .map(|edges| edges.len())
    };
    let product = "select (`b`.`d` * `b`.`e`) AS `n` from `b`";
    let filter = "select `b`.`id` AS `n` from `b` where ((`b`.`e` * 1.125) > `b`.`d`)";
    let late = "select (`b`.`at` > `b`.`ts`) AS `n` from `b`";
    let local_day = "cast(convert_tz(`ts`,_utf8mb4'+00:00',_utf8mb4'-05:00') as date)";
    for (body, own, expression, expected) in [
        (product, "decimal(20,4)", "(`d` * `e`)", refused.clone()),
        (product, "decimal(20,6)", "(`d` * `e`)", Ok(1)),
        (product, "decimal(20,2)", "(`d` / `e`)", Ok(1)),
        (
            product,
            "decimal(20,6)",
            "cast((`d` * `e`) as decimal(12,2))",
            refused.clone(),
        ),
        // A view reads a TIMESTAMP in the time zone of its reader.
        (late, "tinyint(1)", "(`at` > `ts`)", refused.clone()),
        (late, "timestamp", "coalesce(`at`,`ts`)", Ok(1)),
        (filter, "decimal(20,4)", "(`e` * 1.125)", refused.clone()),
        (filter, "decimal(20,5)", "(`e` * 1.125)", Ok(1)),
        (filter, "decimal(20,2)", "(`d` * `e`)", refused.clone()),
        (filter, "decimal(12,2)", "abs(`d`)", refused.clone()),
        (
            "select `b`.`d` AS `n` from `b` where (`b`.`e` > 1)",
            "decimal(20,2)",
            "(`d` * `e`)",
            Ok(1),
        ),
        (
            "select `b`.`id` AS `n` from `b` where ((`b`.`f` / `b`.`h`) > 1)",
            "float",
            "(`f` / `h`)",
            refused.clone(),
        ),
        (
            "select concat(`b`.`t`,'-x') AS `n` from `b`",
            "varchar(3)",
            "concat(`t`,_utf8mb4'-x')",
            refused.clone(),
        ),
        (
            "select concat(`b`.`t`,'-y') AS `n` from `b`",
            "varchar(3)",
            "concat(`t`,_utf8mb4'-x')",
            Ok(1),
        ),
        (
            "select cast(`b`.`t` as char(3) charset utf8mb4) AS `n` from `b`",
            "varchar(3)",
            "cast(`t` as char(3) charset utf8mb4)",
            refused.clone(),
        ),
        (
            "select (cast(`b`.`d` as signed) + `b`.`e`) AS `n` from `b`",
            "decimal(12,1)",
            "(cast(`d` as signed) + `e`)",
            refused.clone(),
        ),
        // Only a view groups by a text that folds as it stands.
        (
            "select trim(`b`.`u`) AS `n` from `b` group by trim(`b`.`u`)",
            "varchar(20)",
            "(trim(`u`) collate utf8mb4_0900_bin)",
            refused.clone(),
        ),
        (
            "select `b`.`u` AS `n` from `b`",
            "varchar(20)",
            "(trim(`u`) collate utf8mb4_0900_bin)",
            Ok(1),
        ),
        // A view writes `'x'` for the `_utf8mb4'x'` of a table.
        (
            "select convert_tz(`b`.`ts`,'+00:00','-05:00') AS `n` from `b`",
            "date",
            local_day,
            refused.clone(),
        ),
        // Only the CAST is there, for which the column stands as it should.
        (
            "select cast(convert_tz(`b`.`ts`,'+00:00','-05:00') as date) AS `n` from `b` \
             where (`b`.`ts` > `b`.`us`)",
            "date",
            local_day,
            Ok(1),
        ),
        (
            "select cast((`b`.`d` * `b`.`e`) as signed) AS `n` from `b`",
            "bigint",
            "cast((`d` * `e`) as signed)",
            Ok(1),
        ),
        // The CHAR of the view and the one of the table can have two collations.
        (
            "select cast(trim(`b`.`t`) as char(9) charset utf8mb4) AS `n` from `b`",
            "varchar(9)",
            "cast(trim(`t`) as char(9) charset utf8mb4)",
            refused.clone(),
        ),
        (
            "select (cast(trim(`b`.`t`) as char(9) charset utf8mb4) collate utf8mb4_0900_as_ci) \
             AS `n` from `b`",
            "varchar(9) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_as_ci",
            "(cast(trim(`t`) as char(9) charset utf8mb4) collate utf8mb4_0900_as_ci)",
            Ok(1),
        ),
        // The view hands both columns on, or computes the value elsewhere.
        (
            "select cast((`b`.`d` * `b`.`e`) as signed) AS `n` from `b` where (`b`.`d` > `b`.`e`)",
            "bigint",
            "cast((`d` * `e`) as signed)",
            refused.clone(),
        ),
        (
            "select cast((`b`.`d` * `b`.`e`) as decimal(9,0)) AS `n` from `b`",
            "bigint",
            "cast((`d` * `e`) as signed)",
            refused.clone(),
        ),
        // The index over a JSON path that MySQL's manual shows.
        (
            "select (cast(json_unquote(json_extract(`b`.`doc`,'$.a')) as char(9) charset utf8mb4) \
             collate utf8mb4_0900_bin) AS `n` from `b`",
            "varchar(9) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin",
            "(cast(json_unquote(json_extract(`doc`,_utf8mb4'$.a')) as char(9) charset utf8mb4) \
             collate utf8mb4_bin)",
            Ok(1),
        ),
        // What a row holds of a TIMESTAMP or of FROM_UNIXTIME goes by the time zone of its writer. There
        // too the column of a CAST stands for a value in it, but for no column alone.
        (
            "select cast(from_unixtime(`b`.`a`) as date) AS `n` from `b`",
            "date",
            "cast(from_unixtime(`a`) as date)",
            refused.clone(),
        ),
        (
            "select coalesce(`b`.`at`,`b`.`ts`) AS `n` from `b`",
            "date",
            "cast(coalesce(`at`,`ts`) as date)",
            refused.clone(),
        ),
        (
            "select `b`.`at` AS `n` from `b` where (`b`.`ts` > `b`.`us`)",
            "date",
            "cast(coalesce(`at`,`ts`) as date)",
            Ok(1),
        ),
        (
            "select `b`.`at` AS `n` from `b`",
            "date",
            "cast(`at` as date)",
            Ok(1),
        ),
    ] {
        let table = generated(own, expression, true);
        assert_eq!(read(body, table), expected, "{body}; {own}: {expression}");
    }
    // One view hands the operands on, and the one above computes with them, under other names too.
    for (below, above, own, expression) in [
        (
            "select `b`.`d` AS `d`,`b`.`e` AS `e` from `b`",
            "select (`w`.`d` * `w`.`e`) AS `n` from `w`",
            "decimal(20,4)",
            "(`d` * `e`)",
        ),
        (
            "select `b`.`ts` AS `d`,cast(convert_tz(`b`.`ts`,'+00:00','-05:00') as date) AS `e` \
             from `b`",
            "select convert_tz(`w`.`d`,'+00:00','-05:00') AS `n` from `w`",
            "date",
            local_day,
        ),
    ] {
        let (below, above) = (view(below, "w", "INVOKER"), view(above, "v", "INVOKER"));
        let pair = [["d", "", ""], ["e", "", ""]];
        let mut found = None;
        let closure = verify_closure(
            &[key("v")],
            &|_, _| true,
            &[
                object(
                    key("v"),
                    "VIEW",
                    None,
                    &[["n", "", ""]],
                    Some(above),
                    &context(),
                ),
                object(key("w"), "VIEW", None, &pair, Some(below), &context()),
                generated(own, expression, true),
            ],
            &context(),
            &ViewLimits::default(),
            &mut found,
        );
        assert!(closure.is_err(), "{expression}");
        assert_eq!(
            found.map(|g| (g.relation, g.column)),
            Some((key("b"), "g".to_owned())),
            "{expression}"
        );
    }
}

/// tests/test_execution_mysql_source.py::test_native_lexical_context_cannot_be_relabelled
#[test]
fn test_native_lexical_context_cannot_be_relabelled() {
    let changes: [fn(&mut ViewDefinition); 4] = [
        |v| v.sql_mode = "NO_BACKSLASH_ESCAPES".into(),
        |v| v.sql_mode = "ANSI_QUOTES".into(),
        |v| v.quote_show_create = 0,
        |v| v.charset = "latin1".into(),
    ];
    for change in changes {
        let mut forged = view("select 'safe' AS `x`", "v", "INVOKER");
        change(&mut forged);
        let error = verify_view(&forged, &ViewLimits::default()).unwrap_err();
        assert!(error.0.contains("MYSQL_VIEW_LEXICAL_CONTEXT"), "{error:?}");
    }
}

/// tests/test_execution_mysql_source.py::test_nested_security_preserves_each_inherited_path
#[test]
fn test_nested_security_preserves_each_inherited_path() {
    let limits = ViewLimits::default();
    let (context, records) = objects();
    closure(&records, &context).unwrap();
    let paths = security_paths(&[key("v")], &records, "reader@%", "NONE", &limits).unwrap();
    let accounts: Vec<_> = paths.iter().map(|p| p.3.as_str()).collect();
    assert_eq!(
        accounts,
        ["reader@%", "root@%", "root@%", "root@%", "root@%"]
    );
    assert_ne!(paths[1].0, paths[3].0);
    // An invoker view nested below a definer retains that definer, not reader.
    let records = vec![
        with(&records[0], |r| {
            r.view = Some(Arc::new(view(
                "select `a`.`id` AS `id` from `a`",
                "v",
                "DEFINER",
            )));
        }),
        with(&records[1], |r| {
            r.view = Some(Arc::new(view(
                "select `b`.`id` AS `id` from `b`",
                "a",
                "INVOKER",
            )));
        }),
        records[2].clone(),
    ];
    closure(&records, &context).unwrap();
    let paths = security_paths(&[key("v")], &records, "reader@%", "NONE", &limits).unwrap();
    assert!(paths.iter().all(|p| p.3 == "root@%"));
}
