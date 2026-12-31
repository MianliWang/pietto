//! The statements of data rules (`check_shapes`): each fixed shape for each target, byte for byte,
//! the query form, and what a target refuses.

use std::sync::Arc;

use pietto_diag::errors::SourceLocation;
use pietto_ir::ir::builder::build_ir;
use pietto_ir::ir::model::{DefinitionIR, FileRelationsIR, RelationIR, ScriptIR, SourceIR};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::{DecimalPrecisionScale, DeclaredDigits};
use pietto_sql::sql::check_shapes::{CheckBody, CheckRule, CheckTarget, emit_checks};
use pietto_sql::sql::model::{SqlArtifactKind, SqlResult};
use pietto_sql::sql::mysql_render::{MYSQL_HINT, MysqlNeeds, mysql_hint};
use pietto_syntax::parser_api::parse_source;

const TARGETS: [&str; 3] = ["postgres", "mysql", "sqlite"];

/// The IR of a file whose sources `items` and `shop` read `TARGET.table(...)`.
fn file(target: &str, queries: &str) -> Arc<ScriptIR> {
    let items = if target == "sqlite" {
        "items"
    } else {
        "s.items"
    };
    let source = format!(
        "\
enum Status: open, shut

shape Item:
    id: Int
    code: Text | None
    price: Float | None
    status: Status
    made: Date | None
    uid: UUID | None
    note: Json | None

source items: Item = {target}.table(\"{items}\")

source shop: Item = {target}.table(\"shop\")
{queries}"
    );
    let parsed = parse_source(&source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let checked = analyze(&mut ast, script, None);
    let script = checked.script.expect("an analysed script");
    let built = build_ir(&ast, script, &checked.model).expect("the IR");
    assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
    built.ir.clone().expect("the IR")
}

fn source(ir: &ScriptIR, name: &str) -> Arc<SourceIR> {
    let mut sources = ir.definitions.iter().filter_map(|item| match item {
        DefinitionIR::SourceIR(source) if source.name == name => Some(source.clone()),
        _ => None,
    });
    sources.next().expect("the source")
}

fn relation(ir: &ScriptIR, name: &str) -> Arc<RelationIR> {
    let mut relations = ir.definitions.iter().filter_map(|item| match item {
        DefinitionIR::RelationIR(relation) if relation.name == name => Some(relation.clone()),
        _ => None,
    });
    relations.next().expect("the relation")
}

fn rule(kind: &'static str, name: &str, body: CheckBody) -> CheckRule {
    CheckRule {
        kind,
        name: name.to_owned(),
        location: Arc::new(SourceLocation::new(None, 7, 5, None, None)),
        body,
    }
}

fn emit(target: &str, ir: &ScriptIR, rules: &[CheckRule]) -> SqlResult {
    let (blocks, digits) = (FileRelationsIR::default(), DeclaredDigits::new());
    let target = match target {
        "postgres" => CheckTarget::Postgres(&blocks),
        "mysql" => CheckTarget::MySql(&digits, &blocks),
        _ => CheckTarget::Sqlite(None, &blocks),
    };
    within(usize::MAX, ir, target, rules)
}

/// The statements of `rules` where all of them have `limit` bytes.
fn within(limit: usize, ir: &ScriptIR, target: CheckTarget<'_>, rules: &[CheckRule]) -> SqlResult {
    let mut result = SqlResult {
        artifacts: Vec::new(),
        diagnostics: Vec::new(),
    };
    let more = emit_checks(ir, target, rules, limit, &mut result);
    assert!(more || result.artifacts.is_empty());
    result
}

/// The count and the rows of the one rule `body` states, in each target's order of [`TARGETS`].
fn statements(body: impl Fn(&ScriptIR) -> CheckBody) -> Vec<(String, String)> {
    TARGETS
        .iter()
        .map(|target| {
            let ir = file(target, "");
            let result = emit(target, &ir, &[rule("check", "r", body(&ir))]);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            let [count, rows] = result.artifacts.as_slice() else {
                panic!("two artifacts, not {:?}", result.artifacts);
            };
            assert_eq!(
                (count.kind, count.name.as_str()),
                (SqlArtifactKind::Check, "r")
            );
            assert_eq!(
                (rows.kind, rows.name.as_str()),
                (SqlArtifactKind::CheckRows, "r")
            );
            (count.sql.clone(), rows.sql.clone())
        })
        .collect()
}

/// The refusal of the one rule `body` states for `target`.
fn refusal(target: &str, queries: &str, body: impl Fn(&ScriptIR) -> CheckBody) -> String {
    let ir = file(target, queries);
    let result = emit(target, &ir, &[rule("check", "r", body(&ir))]);
    assert!(result.artifacts.is_empty(), "{:?}", result.artifacts);
    let [diagnostic] = result.diagnostics.as_slice() else {
        panic!("one diagnostic, not {:?}", result.diagnostics);
    };
    assert_eq!(
        (diagnostic.code.as_str(), diagnostic.location.line),
        ("PIE-B1000", 7)
    );
    diagnostic.message.as_str().expect("UTF-8").to_owned()
}

/// `SELECT` of every column of `s`, as each target quotes it.
fn columns(quote: &str) -> String {
    ["id", "code", "price", "status", "made", "uid", "note"]
        .map(|name| format!("    {quote}s{quote}.{quote}{name}{quote} AS {quote}{name}{quote}"))
        .join(",\n")
}

/// The statements of a shape that filters the rows of `items`, whose WHERE is `tests`.
fn filtered(tests: [&str; 3]) -> Vec<(String, String)> {
    let hint = format!(" {MYSQL_HINT}");
    [
        ("\"", "\"s\".\"items\"", ""),
        ("`", "`s`.`items`", hint.as_str()),
        ("`", "`items`", ""),
    ]
    .iter()
    .zip(tests)
    .map(|((quote, table, hint), test)| {
        let tail = format!("FROM {table} AS {quote}s{quote}\nWHERE {test}");
        (
            format!("SELECT{hint} COUNT(*) AS {quote}violations{quote}\n{tail}"),
            format!("SELECT{hint}\n{}\n{tail}", columns(quote)),
        )
    })
    .collect()
}

#[test]
fn a_none_scan_selects_the_rows_whose_field_is_null() {
    // Of any type, also one that no target compares.
    let found = statements(|ir| CheckBody::NotNull {
        source: source(ir, "items"),
        field: "note".to_owned(),
    });
    assert_eq!(
        found,
        filtered([
            "\"s\".\"note\" IS NULL",
            "`s`.`note` IS NULL",
            "`s`.`note` IS NULL"
        ])
    );
    // For the zero date of a NOT NULL column `IS NULL` is true on MySQL.
    let found = statements(|ir| CheckBody::NotNull {
        source: source(ir, "items"),
        field: "made".to_owned(),
    });
    assert_eq!(
        found,
        filtered([
            "\"s\".\"made\" IS NULL",
            "`s`.`made` <=> NULL",
            "`s`.`made` IS NULL"
        ])
    );
}

#[test]
fn an_enum_scan_compares_labels_by_code_point() {
    let found = statements(|ir| CheckBody::Enum {
        source: source(ir, "items"),
        field: "status".to_owned(),
        labels: vec!["open".to_owned(), "shut".to_owned()],
    });
    assert_eq!(
        found,
        filtered([
            "\"s\".\"status\" IS NOT NULL AND CAST(\"s\".\"status\" AS text) COLLATE \"C\" NOT IN ('open', 'shut')",
            "`s`.`status` IS NOT NULL AND `s`.`status` COLLATE utf8mb4_0900_bin NOT IN ('open', 'shut')",
            "`s`.`status` IS NOT NULL AND `s`.`status` COLLATE BINARY NOT IN ('open', 'shut')",
        ])
    );
}

#[test]
fn a_coverage_is_an_anti_join_by_code_point_and_value() {
    let of = |fields: &[&str], keyed| {
        let same = |field: &&str| ((*field).to_owned(), (*field).to_owned());
        let fields: Vec<_> = fields.iter().map(same).collect();
        statements(move |ir| CheckBody::References {
            source: source(ir, "items"),
            parent: source(ir, "shop"),
            fields: fields.clone(),
            guarded: vec!["code".to_owned()],
            keyed,
        })
    };
    let found = of(&["code", "price"], false);
    let mut wanted = filtered([
        "\"s\".\"code\" IS NOT NULL AND NOT EXISTS (SELECT 1 FROM \"shop\" AS \"q\" WHERE CAST(\"q\".\"code\" AS text) COLLATE \"C\" = CAST(\"s\".\"code\" AS text) COLLATE \"C\" AND \"q\".\"price\" = \"s\".\"price\")",
        "`s`.`code` IS NOT NULL AND NOT EXISTS (SELECT 1 FROM `shop` AS `q` WHERE `q`.`code` COLLATE utf8mb4_0900_bin = `s`.`code` COLLATE utf8mb4_0900_bin AND CASE WHEN `q`.`price` = 0 THEN 0 ELSE `q`.`price` END = CASE WHEN `s`.`price` = 0 THEN 0 ELSE `s`.`price` END AND COALESCE(CASE WHEN `q`.`price` = 0 THEN 0 ELSE `q`.`price` END = CASE WHEN `s`.`price` = 0 THEN 0 ELSE `s`.`price` END))",
        "`s`.`code` IS NOT NULL AND CASE WHEN (`s`.`code` COLLATE BINARY, `s`.`price`) IN (SELECT `q`.`code`, `q`.`price` FROM `shop` AS `q`) THEN 0 ELSE 1 END",
    ]);
    // Two keys of the parent, a second table and an IS NOT NULL: by its text MySQL may plan it again
    // for each row.
    let hint = mysql_hint(MysqlNeeds {
        again: true,
        ..MysqlNeeds::default()
    });
    let (count, rows) = &mut wanted[1];
    for sql in [count, rows] {
        *sql = sql.replace(MYSQL_HINT, &hint);
    }
    assert_eq!(found, wanted);
    // Where the parent has a key among several fields, SQLite reads its one match by a JOIN.
    let (mut keyed, joined) = (of(&["code", "price"], true), "FROM `items` AS `s`
LEFT JOIN `shop` AS `q` ON `q`.`code` COLLATE BINARY = +`s`.`code` COLLATE BINARY AND `q`.`price` = +`s`.`price`
WHERE `s`.`code` IS NOT NULL AND `q`.`code` IS NULL");
    let (count, rows) = keyed.pop().expect("SQLite's");
    assert_eq!(count, format!("SELECT COUNT(*) AS `violations`\n{joined}"));
    assert_eq!(rows, format!("SELECT\n{}\n{joined}", columns("`")));
    assert_eq!(keyed, wanted[..2]);
    assert_eq!(of(&["code"], true), of(&["code"], false));
}

/// MySQL compares two DECIMALs of other digits, and two DATETIMEs of unknown ones, in a hash key
/// that may hold neither.
#[test]
fn a_mysql_coverage_compares_what_one_key_may_not_hold_a_second_time() {
    let queries = "
shape Cost:
    exact: Decimal(20, 2)
    wide: Decimal(20, 10)
    loose: Decimal
    at: Timestamp

source costs: Cost = mysql.table(\"costs\")
";
    let ir = file("mysql", queries);
    let digits: DeclaredDigits = [("exact", 2), ("wide", 10)]
        .map(|(field, scale)| {
            let held = DecimalPrecisionScale {
                precision: 20,
                scale,
            };
            (("costs".to_owned(), field.to_owned()), held)
        })
        .into_iter()
        .collect();
    let equality = |child: &str, parent: &str| {
        let body = CheckBody::References {
            source: source(&ir, "costs"),
            parent: source(&ir, "costs"),
            fields: vec![(child.to_owned(), parent.to_owned())],
            guarded: Vec::new(),
            keyed: false,
        };
        let rules = [rule("check", "r", body)];
        let found = within(
            usize::MAX,
            &ir,
            CheckTarget::MySql(&digits, &Default::default()),
            &rules,
        );
        let sql = found.artifacts[0].sql.clone();
        let (_, test) = sql.split_once("AS `q` WHERE ").expect("the anti-join");
        test.strip_suffix(')').expect("its end").to_owned()
    };
    let bounds = |left: &str, right: &str| {
        format!("{left} = {right} AND {left} <= {right} AND {left} >= {right}")
    };
    assert_eq!(equality("exact", "exact"), "`q`.`exact` = `s`.`exact`");
    assert_eq!(
        equality("exact", "wide"),
        bounds("`q`.`wide`", "`s`.`exact`")
    );
    assert_eq!(
        equality("loose", "loose"),
        bounds("`q`.`loose`", "`s`.`loose`")
    );
    assert_eq!(
        equality("at", "at"),
        "`q`.`at` = `s`.`at` AND CAST(`q`.`at` AS DATETIME(6)) = CAST(`s`.`at` AS DATETIME(6))"
    );
}

#[test]
fn a_key_scan_groups_by_the_value_that_it_selects() {
    let key = |fields: &[&str]| {
        let fields: Vec<String> = fields.iter().map(|&field| field.to_owned()).collect();
        statements(move |ir| CheckBody::Unique {
            source: source(ir, "items"),
            fields: fields.clone(),
        })
    };
    let mysql = "
    `s`.`code` COLLATE utf8mb4_0900_bin AS `code`,
    CASE WHEN `s`.`price` = 0 THEN 0 ELSE `s`.`price` END AS `price`,
    COUNT(*) AS `rows`
FROM `s`.`items` AS `s`
WHERE `s`.`code` IS NOT NULL AND `s`.`price` IS NOT NULL
GROUP BY
    `s`.`code` COLLATE utf8mb4_0900_bin,
    CASE WHEN `s`.`price` = 0 THEN 0 ELSE `s`.`price` END
HAVING COUNT(*) > 1";
    let found = key(&["code", "price"]);
    assert_eq!(
        found[1].1,
        format!("SELECT {MYSQL_HINT} SQL_BIG_RESULT{mysql}")
    );
    assert_eq!(
        found[1].0,
        format!(
            "SELECT {MYSQL_HINT} COUNT(*) AS `violations`\nFROM (\nSELECT SQL_BIG_RESULT{mysql}\n) AS `d`"
        )
    );
    // A text in the column stays a text beside the one zero.
    let price =
        "    CASE WHEN `s`.`price` = 0 THEN `s`.`price` + 0 ELSE `s`.`price` END AS `price`,\n";
    assert!(found[2].1.contains(price), "{}", found[2].1);
    let found = key(&["code"]);
    assert_eq!(
        found[0].1,
        "SELECT
    CAST(\"s\".\"code\" AS text) COLLATE \"C\" AS \"code\",
    COUNT(*) AS \"rows\"
FROM \"s\".\"items\" AS \"s\"
WHERE \"s\".\"code\" IS NOT NULL
GROUP BY
    CAST(\"s\".\"code\" AS text) COLLATE \"C\"
HAVING COUNT(*) > 1"
    );
    assert_eq!(
        found[2].1,
        "SELECT
    `s`.`code` COLLATE BINARY AS `code`,
    COUNT(*) AS `rows`
FROM `items` AS `s`
WHERE `s`.`code` IS NOT NULL
GROUP BY
    `s`.`code` COLLATE BINARY
HAVING COUNT(*) > 1"
    );
}

#[test]
fn a_key_of_a_type_the_target_does_not_compare_is_refused() {
    let key = |field: &'static str| {
        move |ir: &ScriptIR| CheckBody::Unique {
            source: source(ir, "items"),
            fields: vec![field.to_owned()],
        }
    };
    for (target, name) in [
        ("postgres", "PostgreSQL"),
        ("mysql", "MySQL"),
        ("sqlite", "SQLite"),
    ] {
        assert_eq!(
            refusal(target, "", key("note")),
            format!(
                "{name} SQL emission refuses check rule r. {name} single-file SQL has no key of field note of type Json yet"
            )
        );
    }
    assert_eq!(
        refusal("sqlite", "", key("uid")),
        "SQLite SQL emission refuses check rule r. SQLite single-file SQL has no key of field uid of type UUID yet"
    );
    for (target, field, sql) in [
        ("mysql", "uid", "`s`.`uid`"),
        ("sqlite", "made", "`s`.`made` COLLATE BINARY"),
    ] {
        let ir = file(target, "");
        let result = emit(target, &ir, &[rule("unique", "k", key(field)(&ir))]);
        assert_eq!(result.artifacts.len(), 2);
        assert!(
            result.artifacts[0]
                .sql
                .contains(&format!("GROUP BY\n    {sql}\n"))
        );
    }
}

const LONG: &str = "a_query_whose_name_is_longer_than_the_sixty_four_characters_of_mysql";

/// The rows of a query with a long name, which read another query with a long name.
fn long_names() -> String {
    format!(
        "
query {LONG}:
    from items
    group by code
    select code, n = count()

query {LONG}_rows:
    from {LONG}
    where not coalesce(n == 1, False)
    select code, n
"
    )
}

fn grouped(ir: &ScriptIR) -> CheckBody {
    CheckBody::Query {
        rows: relation(ir, &format!("{LONG}_rows")),
        body: Some(relation(ir, LONG)),
    }
}

#[test]
fn a_query_and_the_body_it_reads_have_short_names() {
    let rows = |target: &str| {
        let ir = file(target, &long_names());
        let result = emit(target, &ir, &[rule("check", "r", grouped(&ir))]);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        // Each MySQL statement pins its switches, and the rows that one counts are no statement.
        let plain = |sql: &str| sql.replacen(&format!(" {MYSQL_HINT}"), "", 1);
        let [count, rows] = [0, 1].map(|index| {
            let sql = &result.artifacts[index].sql;
            assert_eq!(sql.contains(MYSQL_HINT), target == "mysql");
            plain(sql)
        });
        let quote = if target == "postgres" { '"' } else { '`' };
        assert_eq!(
            count,
            format!(
                "SELECT COUNT(*) AS {quote}violations{quote}\nFROM (\n{rows}\n) AS {quote}d{quote}"
            )
        );
        rows
    };
    assert_eq!(
        rows("postgres"),
        "WITH \"check body\" AS (
SELECT
    \"code\" AS \"code\",
    COUNT(*) AS \"n\"
FROM \"s\".\"items\"
GROUP BY
    \"code\"
)
SELECT
    \"code\" AS \"code\",
    \"n\" AS \"n\"
FROM \"check body\"
WHERE NOT COALESCE((\"n\" = 1), FALSE)"
    );
    assert_eq!(
        rows("mysql"),
        "WITH `check body` AS (
SELECT
    ANY_VALUE(`code`) AS `code`,
    COUNT(*) AS `n`
FROM `s`.`items`
GROUP BY
    `code` COLLATE utf8mb4_0900_bin
)
SELECT
    `code` AS `code`,
    `n` AS `n`
FROM `check body`
WHERE NOT COALESCE((`n` = 1), FALSE)"
    );
    assert_eq!(
        rows("sqlite"),
        "WITH `check body` AS (
SELECT
    `items`.`code` AS `code`,
    COUNT(*) AS `n`
FROM `items`
GROUP BY
    `items`.`code`
)
SELECT
    `check body`.`code` AS `code`,
    `check body`.`n` AS `n`
FROM `check body`
WHERE NOT (COALESCE((`check body`.`n` = 1), 0))"
    );
}

#[test]
fn sqlite_rows_pass_a_field_as_stored_and_compare_none_of_an_unread_type() {
    let query = "
query v:
    from items
    where not coalesce(id > 1, False)
    select id, uid, note

query w:
    from items
    where not coalesce(uid is None, False)
    select id
";
    let body = |name: &'static str| {
        move |ir: &ScriptIR| CheckBody::Query {
            rows: relation(ir, name),
            body: None,
        }
    };
    let ir = file("sqlite", query);
    let result = emit("sqlite", &ir, &[rule("check", "r", body("v")(&ir))]);
    assert_eq!(
        result.artifacts[1].sql,
        "SELECT
    `items`.`id` AS `id`,
    `items`.`uid` AS `uid`,
    `items`.`note` AS `note`
FROM `items`
WHERE NOT (COALESCE((`items`.`id` > 1), 0))"
    );
    assert_eq!(
        refusal("sqlite", query, body("w")),
        "SQLite SQL emission refuses check rule r. SQLite single-file SQL cannot use field uid of type UUID here. Use Int, Text, Bool, Float, Date or Timestamp for general expressions"
    );
}

#[test]
fn a_query_that_the_target_cannot_count_or_whose_file_has_a_constant_is_refused() {
    let query = "
query v:
    from items
    where not coalesce(id > 1, False)
    select id, ID = code
";
    let body = |ir: &ScriptIR| CheckBody::Query {
        rows: relation(ir, "v"),
        body: None,
    };
    assert_eq!(
        refusal("mysql", query, body),
        "MySQL SQL emission refuses check rule r. MySQL reads the outputs id and ID of a derived table as one name; rename one of them"
    );
    let ir = file("sqlite", query);
    let rules = [
        rule("check", "r", body(&ir)),
        rule(
            "not_null",
            "items.id.not_null",
            CheckBody::NotNull {
                source: source(&ir, "items"),
                field: "id".to_owned(),
            },
        ),
    ];
    let target = CheckTarget::Sqlite(Some("LIMIT"), &FileRelationsIR::default());
    let result = within(usize::MAX, &ir, target, &rules);
    // A fixed shape reads no constant.
    assert_eq!(
        (result.artifacts.len(), result.artifacts[0].name.as_str()),
        (2, "items.id.not_null")
    );
    assert_eq!(
        result.diagnostics[0].message.as_str(),
        Some(
            "SQLite SQL emission refuses check rule r. SQLite single-file SQL reads no top-level constant yet, and this file declares constant LIMIT"
        )
    );
}

#[test]
fn the_output_limit_counts_both_statements_and_keeps_no_partial_sql() {
    let ir = file("mysql", "");
    let digits = DeclaredDigits::new();
    let blocks = Default::default();
    let rules: Vec<CheckRule> = ["id", "status"]
        .map(|field| {
            let body = CheckBody::NotNull {
                source: source(&ir, "items"),
                field: field.to_owned(),
            };
            rule("not_null", field, body)
        })
        .to_vec();
    let target = CheckTarget::MySql(&digits, &blocks);
    let whole = within(usize::MAX, &ir, target, &rules);
    let total: usize = whole.artifacts.iter().map(|item| item.sql.len()).sum();
    assert_eq!(within(total, &ir, target, &rules), whole);
    // A second call counts the statements of the first.
    let mut parts = within(total, &ir, target, &rules[..1]);
    assert!(emit_checks(&ir, target, &rules[1..], total, &mut parts));
    assert_eq!(parts, whole);
    let mut parts = within(total, &ir, target, &rules[..1]);
    assert!(!emit_checks(
        &ir,
        target,
        &rules[1..],
        total - 1,
        &mut parts
    ));
    let refused = within(total - 1, &ir, target, &rules);
    assert_eq!(parts, refused);
    assert!(refused.artifacts.is_empty());
    assert_eq!(
        refused.diagnostics[0].message.as_str(),
        Some(
            "MySQL SQL emission refuses not_null rule status. Emitted SQL exceeds the 64 MiB output limit; select one rule with --name"
        )
    );
}
