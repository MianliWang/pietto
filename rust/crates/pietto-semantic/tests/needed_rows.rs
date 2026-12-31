//! Rules K and C over files: what the step adds, and for each premise a program without it.
use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, Script};
use pietto_semantic::py::SourceDefOrTableDefOrQueryDef as Relation;
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::SemanticResult;
use pietto_semantic::semantic::needed_rows::{
    Added, At, Change, Declarations, FileProgram, Form, Server, Shared, check_changed,
    check_needed_rows, needed_rows, only_adds, with_added,
};
use pietto_syntax::parser_api::parse_source;
use std::sync::Arc;

const SOURCES: &str = r#"shape User:
    user_id: Int
    country: Text
    score: Int | None
    since: Timestamp
    active: Bool
    user_key = unique(user_id)

shape Event:
    event_id: Int
    user_id: Int | None
    kind: Text
    at: Int
    amount: Int | None
    ratio: Float
    event_key = unique(event_id)
    by_user = index(user_id, at)

source users: User = postgres.table("users")
source events: Event = postgres.table("events")

query per_user:
    from events
    group by user_id
    select user_id, spent = max(amount)

query last:
    from events
    select user_id, kind, amount
    qualify row_number() window(partition by user_id order by at desc, event_id) == 1

"#;

struct File {
    ast: Ast,
    script: Id<Script>,
    result: Arc<SemanticResult>,
}

fn file(query: &str) -> File {
    file_of(&format!("{SOURCES}{query}"))
}

fn file_of(source: &str) -> File {
    let parsed = parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let result = analyze(&mut ast, script, None);
    let refused = |item: &Arc<pietto_diag::errors::Diagnostic>| {
        item.severity == pietto_diag::errors::Severity::Error
    };
    assert!(
        !result.diagnostics.iter().any(refused),
        "{:?}",
        result.diagnostics
    );
    File {
        ast,
        script,
        result,
    }
}

impl File {
    fn changes(&self, dialect: &str) -> Vec<Change<Relation>> {
        let changes = self.changes_of("q", dialect);
        for item in &changes {
            assert!(self.holds_on(item, dialect), "{item:?}");
        }
        changes
    }

    fn changes_of(&self, query: &str, dialect: &str) -> Vec<Change<Relation>> {
        let mut program = FileProgram::new(&self.ast, &self.result.model);
        let root = program.relation(query).expect("the query");
        let server = Server::of(dialect).expect("a server with rules");
        needed_rows(
            &self.ast,
            &mut program,
            &root,
            &mut Declarations::default(),
            server,
        )
    }

    fn added(&self, dialect: &str) -> Vec<Added<Relation>> {
        (self.changes(dialect).into_iter())
            .filter_map(|change| match change {
                Change::Keys(added) => Some(added),
                Change::Shared(_) => None,
            })
            .collect()
    }

    fn holds(&self, item: &Change<Relation>) -> bool {
        self.holds_on(item, "postgres")
    }

    fn holds_on(&self, item: &Change<Relation>, dialect: &str) -> bool {
        let mut program = FileProgram::new(&self.ast, &self.result.model);
        let root = program.relation("q").expect("q");
        let server = Server::of(dialect).expect("a server with rules");
        check_needed_rows(&self.ast, &mut program, &root, item, server)
    }

    /// Whether the statement of `script`, this one with a change, has `change` where it belongs.
    fn has(&self, ast: &mut Ast, script: Id<Script>, change: &Change<Relation>) -> bool {
        let result = analyze(ast, script, None);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let mut before = FileProgram::new(&self.ast, &self.result.model);
        let mut changed = FileProgram::new(ast, &result.model);
        let root = before.relation("q").expect("q");
        let found = changed.relation("q").expect("q");
        let before = (&self.ast, &mut before, &root);
        check_changed(before, (ast, &mut changed, &found), change, &[])
    }

    fn name(&self, relation: &Relation) -> String {
        match relation {
            Relation::TableDef(id) => self.ast.get(*id).name.clone(),
            Relation::QueryDef(id) => self.ast.get(*id).name.clone(),
            Relation::SourceDef(id) => self.ast.get(*id).name.clone(),
        }
    }
}

/// `RELATION.FIELD in TABLE.KEY` of each added condition, the form, the number of its tests, and of
/// those beside it if there are any.
fn found(query: &str, dialect: &str) -> Vec<String> {
    found_in(&file(query), dialect)
}

fn found_in(file: &File, dialect: &str) -> Vec<String> {
    (file.added(dialect).iter())
        .map(|item| {
            let form = match item.form {
                Form::Partner { .. } => "partner",
                Form::Transfer { .. } => "transfer",
                Form::Own { .. } => "own",
            };
            let relation = file.name(item.relation().expect("a relation"));
            let (field, table, key, tests) =
                (&item.field, &item.table, &item.key, item.tests.len());
            let beside = match item.beside.len() {
                0 => String::new(),
                beside => format!(" beside {beside}"),
            };
            format!("{relation}.{field} in {table}.{key}, {form}, {tests}{beside}")
        })
        .collect()
}

fn none(query: &str) {
    assert_eq!(found(query, "postgres"), [""; 0], "{query}");
    assert_eq!(found(query, "mysql"), [""; 0], "{query}");
}

#[test]
fn the_keys_of_a_partner_that_passes_the_tests() {
    let joined = r#"query q:
    from users
    inner join per_user on per_user.user_id == users.user_id
    where users.country == "NL" and per_user.spent > 10 and users.score is not None
    select users.user_id, per_user.spent
"#;
    for dialect in ["postgres", "mysql"] {
        assert_eq!(
            found(joined, dialect),
            ["per_user.user_id in users.user_id, partner, 2"]
        );
    }
    // By way of another input, and as an `any(...)`.
    let through = r#"query q:
    from events
    inner join per_user on per_user.user_id == events.user_id
    where:
        any(u.user_id == events.user_id and u.country in ("NL", "BE") for u in users)
        events.amount < per_user.spent
    select events.event_id, per_user.spent
"#;
    assert_eq!(
        found(through, "postgres"),
        ["per_user.user_id in users.user_id, partner, 1"]
    );
}

/// MySQL begins with the few keys by an index of the grouped table. Without one it looks each row of that
/// table up in the partner, so the program has to declare it.
#[test]
fn mysql_wants_an_index_that_begins_with_the_key() {
    let joined = |from: &str| {
        format!(
            r#"query buys:
    from events
    where kind == "buy"
    select who = user_id, amount

query pairs:
    from events
    inner join users on users.user_id == events.user_id
    select events.user_id, events.amount

query spent:
    from {from}
    select user_id, spent = max(amount)

query q:
    from users
    inner join spent on spent.user_id == users.user_id
    where users.country == "NL"
    select users.user_id, spent.spent
"#
        )
    };
    let own = "events\n    group by user_id";
    for (index, from, more) in [
        ("index(user_id, at)", own, 1),
        ("unique(user_id, at)", own, 1),
        ("unique(user_id)", own, 0),
        (
            "index(user_id)",
            "events\n    where user_id <= 1000\n    group by user_id",
            0,
        ),
        (
            "index(user_id)",
            "events\n    where at <= 1000\n    group by user_id",
            1,
        ),
        ("index(at, user_id)", own, 0),
        ("unique(at, user_id)", own, 0),
        ("index(user_id) when at > 3", own, 0),
        ("index(user_id)", "buys\n    group by user_id", 1),
        ("index(user_id)", "pairs\n    group by user_id", 0),
    ] {
        let mut query = joined(from);
        if from.starts_with("buys") {
            query = query.replace(
                "group by user_id\n    select user_id, spent",
                "group by who\n    select user_id = who, spent",
            );
        }
        let source = format!("{SOURCES}{query}").replace("index(user_id, at)", index);
        let file = file_of(&source);
        assert_eq!(found_in(&file, "mysql").len(), more, "{index} {from}");
        assert_eq!(found_in(&file, "postgres").len(), 1, "{index} {from}");
    }
    // The keys of the relation's own rows need none: MySQL reads the table twice at most.
    let own = SOURCES.replace("    by_user = index(user_id, at)\n", "")
        + "query q:\n    from last\n    where kind == \"buy\"\n    select user_id, amount\n";
    assert_eq!(found_in(&file_of(&own), "mysql").len(), 1);
}

/// A server computes no window that nothing reads, so without one nothing is to gain.
#[test]
fn a_window_that_nothing_reads() {
    let query = |read: &str, reader: &str| {
        format!(
            r#"query numbered:
    from events
    select:
        event_id
        user_id
        kind
        amount
        place = row_number() window(partition by user_id order by event_id)
        before = lag(amount) window(partition by user_id order by event_id)

query named:
    from numbered
    select event_id, user_id, kind, amount, last = place

query q:
    from {read}
{reader}"#
        )
    };
    let of = |read: &str, reader: &str| {
        let query = query(read, reader);
        ["postgres", "mysql"].map(|dialect| found(&query, dialect).len())
    };
    let buys = "    where kind == \"buy\"\n    select user_id, amount\n";
    assert_eq!(of("numbered", buys), [0, 0]);
    assert_eq!(of("named", buys), [0, 0]);
    let groups = "    where amount > 5\n    group by user_id\n    select user_id, n = count()\n";
    assert_eq!(of("numbered", groups), [0, 0]);
    let joined = |table: &str| {
        format!(
            "    inner join users on users.user_id == {table}.user_id\n    where users.country == \"NL\"\n    select users.user_id, {table}.amount\n"
        )
    };
    assert_eq!(of("numbered", &joined("numbered")), [0, 0]);
    // Read as an output, by a test, by an order, or by a relation above.
    for (read, name) in [
        ("numbered", "place"),
        ("numbered", "before"),
        ("named", "last"),
    ] {
        for reader in [
            format!("    where kind == \"buy\"\n    select user_id, {name}\n"),
            format!("    where kind == \"buy\" and {name} == 1\n    select user_id\n"),
            format!(
                "    where kind == \"buy\"\n    select user_id, amount\n    order by {name}, user_id\n"
            ),
        ] {
            assert_eq!(of(read, &reader), [1, 1], "{reader}");
        }
        let above = joined(read).replace(&format!("{read}.amount"), &format!("{read}.{name}"));
        assert_eq!(of(read, &above), [1, 1], "{name}");
    }
}

/// PostgreSQL reads the whole table where many keys stay. MySQL looks the rows of each key up.
#[test]
fn a_bound_on_one_side_picks_no_keys_on_mysql() {
    let given = |tests: &str, dialect: &str| {
        let query = format!(
            "query q:
    from users
    inner join per_user on per_user.user_id == users.user_id
    where {tests}
    select users.user_id, per_user.spent
"
        );
        !found(&query, dialect).is_empty()
    };
    for tests in [
        "users.score >= 1",
        "1 < users.score",
        "users.score >= 1 and users.score > 2",
        "users.score >= 1 and users.user_id < 9",
        "users.score == 1 or users.score > 5",
        "users.score >= 1 and users.country != \"NL\"",
    ] {
        assert!(given(tests, "postgres"), "{tests}");
        assert!(!given(tests, "mysql"), "{tests}");
    }
    for tests in [
        "1 <= users.score < 5",
        "users.score >= 1 and 5 > users.score",
        "users.score >= 1 and users.country == \"NL\"",
        "users.country like \"N%\" and users.score >= 1",
        "users.score == 1 or 5 < users.score < 9",
        "users.score in (1, 2)",
    ] {
        assert!(given(tests, "postgres"), "{tests}");
        assert!(given(tests, "mysql"), "{tests}");
    }
}

#[test]
fn the_keys_of_its_own_rows_that_pass_the_tests() {
    for query in [
        r#"query q:
    from last
    where kind == "buy" and amount is not None
    select user_id, amount
"#,
        r#"query q:
    from users
    where any(x.user_id == users.user_id and x.kind == "buy" and x.amount > 1 for x in last)
    select user_id
"#,
        r#"query q:
    from users
    left join last on last.user_id == users.user_id and last.kind == "buy" and last.amount > 1
    select users.user_id, last.amount
"#,
    ] {
        assert_eq!(
            found(query, "mysql"),
            ["last.user_id in events.user_id, own, 2"],
            "{query}"
        );
    }
}

#[test]
fn a_filled_row_is_no_row_of_the_relation() {
    // Without the row of another kind, the JOIN would fill the user's row, and the test keep it.
    none(
        r#"query q:
    from users
    left join last on last.user_id == users.user_id
    where last.kind is None or last.kind == "buy"
    select users.user_id, last.kind
"#,
    );
    // A filled partner passes this test, whatever the key.
    none(
        r#"query q:
    from events
    inner join per_user on per_user.user_id == events.user_id
    left join users on users.user_id == events.user_id
    where users.score == 1 or users.score is None
    select events.event_id, per_user.spent
"#,
    );
    // `not in` an empty list is true of None.
    none(
        r#"query q:
    from users
    left join last on last.user_id == users.user_id
    where last.kind not in () and coalesce(last.kind, "buy") == "buy"
    select users.user_id, last.kind
"#,
    );
    // PostgreSQL sees that this one drops the filled rows too, and takes it below the groups.
    let computed = r#"query q:
    from users
    left join per_user on per_user.user_id == users.user_id
    where users.country == "NL" and coalesce(per_user.user_id, 1) > 9
    select users.user_id, per_user.spent
"#;
    assert_eq!(found(computed, "postgres"), [""; 0]);
    assert_eq!(found(computed, "mysql").len(), 1);
    // Here the test drops the filled rows.
    let dropped = r#"query q:
    from users
    left join last on last.user_id == users.user_id
    where last.kind == "buy"
    select users.user_id, last.kind
"#;
    assert_eq!(
        found(dropped, "postgres"),
        ["last.user_id in events.user_id, own, 1"]
    );
}

#[test]
fn every_barrier_has_the_key() {
    let ranked = |partition: &str| {
        format!(
            r#"query ranked:
    from events
    group by user_id, kind
    select user_id, kind, place = rank() window(partition by {partition} order by max(amount) desc)

query q:
    from users
    inner join ranked on ranked.user_id == users.user_id
    where users.country == "NL" and ranked.place <= 3
    select users.user_id, ranked.kind, ranked.place
"#
        )
    };
    none(&ranked("kind"));
    assert_eq!(
        found(&ranked("user_id"), "postgres"),
        ["$groups$ranked.user_id in users.user_id, partner, 1"]
    );
    // The key passes two relations down to the groups; one of them has windows over all rows.
    let layered = |window: &str| {
        format!(
            r#"query large:
    from per_user
    where spent > 10
    select who = user_id, spent, place = rank() window({window}order by spent)

query q:
    from users
    inner join large on large.who == users.user_id
    where users.country == "NL"
    select users.user_id, large.place
"#
        )
    };
    none(&layered(""));
    assert_eq!(
        found(&layered("partition by user_id "), "postgres"),
        ["per_user.user_id in users.user_id, partner, 1"]
    );
}

/// The condition stands in the `where` of the whole query, whose fields its outputs can be named like.
#[test]
fn a_key_is_one_of_the_rows_that_the_query_reads() {
    let best = |partition: &str| {
        format!(
            r#"query best:
    from events
    group by user_id
    select user_id, amount = max(amount), n = count()
    qualify row_number() window(partition by {partition} order by user_id) == 1

query q:
    from best
    inner join users on users.user_id == best.{read}
    where users.country == "NL"
    select best.user_id, best.n
"#,
            read = if partition == "user_id" {
                "user_id"
            } else {
                "amount"
            }
        )
    };
    none(&best("max(amount)"));
    assert_eq!(
        found(&best("user_id"), "postgres"),
        ["best.user_id in users.user_id, partner, 1"]
    );
}

/// `score` is the `let` of the query, not the field of the user that `any(...)` reads.
#[test]
fn a_let_named_like_a_field_of_the_partner() {
    let query = |row: &str| {
        format!(
            r#"query q:
    from per_user
    let score = per_user.spent
    where any(u.user_id == per_user.user_id and {row}score == 2 for u in users)
    select user_id, spent
"#
        )
    };
    none(&query(""));
    assert_eq!(
        found(&query("u."), "postgres"),
        ["per_user.user_id in users.user_id, partner, 1"]
    );
}

/// Both servers take a test of a key below the groups. So one that keeps few of them leaves little to
/// gain, and any other stands beside the condition: PostgreSQL would not take it through stored groups.
#[test]
fn what_the_reader_asks_of_a_key() {
    let daily = |tests: &str, inputs: &str| {
        format!(
            r#"query daily:
    from events
    group by user_id, at
    select user_id, at, spent = max(amount), abs = max(event_id)

query one:
    from users
    where user_id == 7
    select user_id, country

query q:
    from daily
    inner join users on users.user_id == daily.user_id
{inputs}    where users.country == "NL" and {tests}
    select users.user_id, daily.at, daily.spent
"#
        )
    };
    none(&daily("5 == daily.user_id", ""));
    // MySQL would read the whole table in the order of the users.
    for (test, beside) in [
        ("daily.at == 5", 1),
        ("daily.at in (5, 6)", 1),
        ("(daily.at == 5 or daily.at == 6)", 1),
    ] {
        let query = daily(test, "");
        assert_eq!(found(&query, "postgres"), [""; 0], "{test}");
        let wanted = format!("daily.user_id in users.user_id, partner, 1 beside {beside}");
        assert_eq!(found(&query, "mysql"), [wanted], "{test}");
        // It sorts the rows of windows anyway.
        none(&query.replace(
            "    group by user_id, at\n    select user_id, at, spent = max(amount), abs = max(event_id)",
            "    select user_id, at, spent = max(amount) window(partition by user_id, at), abs = event_id",
        ));
    }
    // A test of a key goes to the equal key of the partner and back, but not to a YEAR of MySQL.
    for (test, postgres, mysql) in [
        ("daily.at >= 5", (1, 1), (1, 1)),
        ("5 < daily.at <= 9 and daily.user_id != 3", (2, 3), (1, 3)),
        ("(daily.at > 5 or daily.user_id is None)", (1, 1), (1, 1)),
        ("daily.spent == 5", (1, 0), (1, 0)),
        ("users.user_id in (1, 2)", (2, 1), (2, 0)),
    ] {
        for (dialect, (tests, beside)) in [("postgres", postgres), ("mysql", mysql)] {
            let end = match beside {
                0 => String::new(),
                beside => format!(" beside {beside}"),
            };
            assert_eq!(
                found(&daily(test, ""), dialect),
                [format!(
                    "daily.user_id in users.user_id, partner, {tests}{end}"
                )],
                "{test}"
            );
        }
    }
    // PostgreSQL knows the key by the equality, or by the filter of another input. MySQL does not.
    let one = "    inner join one on one.user_id == daily.user_id\n";
    for (test, inputs) in [("users.user_id == 5", ""), ("daily.spent > 1", one)] {
        assert_eq!(found(&daily(test, inputs), "postgres"), [""; 0], "{test}");
        assert_eq!(found(&daily(test, inputs), "mysql").len(), 1, "{test}");
    }
    // Two keys that equal one field of another input are equal, which PostgreSQL asks below the groups.
    let doubled = daily("daily.spent > 1", "").replace(
        "== daily.user_id\n",
        "== daily.user_id and users.user_id == daily.at\n",
    );
    assert_eq!(found(&doubled, "postgres"), [""; 0]);
    assert_eq!(found(&doubled, "mysql").len(), 1);
    // These can fail for a key that the reader drops.
    for test in [
        "daily.at * 2 > 9",
        "(daily.at + daily.user_id) == 9",
        "abs(daily.at) > 9",
    ] {
        none(&daily(test, ""));
    }
}

/// A file does not say which type a column has in the database. A PostgreSQL `char(n)` equals a `varchar`
/// that passes another `like`, and a MySQL `YEAR` an `INT` that passes another test with a constant. So
/// there a test stays with its column. PostgreSQL also groups two texts of a `citext` that it tells
/// apart beside a `text`, so the partner of a text or a time has to be the grouped column itself.
#[test]
fn an_equal_column_can_have_another_type() {
    let over = |groups: &str, kind: &str, reader: &str| {
        file_of(&format!(
            r#"shape Item:
    id: Int
    code: {kind}
    size: Int
    item_key = unique(id)
    by_code = index(code)

shape Product:
    code: {kind}
    name: Text
    product_key = unique(code)

source items: Item = postgres.table("items")
source more: Item = postgres.table("more")
source products: Product = postgres.table("products")

query per_code:
    from items
{groups}
query q:
{reader}    select per_code.code, per_code.n
"#
        ))
    };
    let groups = "    group by code\n    select code, n = count()\n";
    let windows = "    select id, code, n = count() window(partition by code)\n";
    let joined = |test: &str| {
        format!(
            "    from products\n    inner join per_code on per_code.code == products.code\n    where products.name == \"box\" and {test}\n"
        )
    };
    let through = |table: &str| {
        format!(
            "    from {table}\n    inner join products on products.code == {table}.code\n    inner join per_code on per_code.code == {table}.code\n    where products.name == \"box\"\n"
        )
    };
    let own = |value: &str| {
        format!(
            "    from items\n    inner join per_code on per_code.code == items.code\n    where items.size == 3 and items.code < {value}\n"
        )
    };
    // Whether a test says the same of all equal columns, and whether another table can be the partner.
    for (kind, value, dialect, alike, partner) in [
        ("Int", "5", "postgres", true, true),
        ("Int", "5", "mysql", false, true),
        ("Text", "\"b\"", "postgres", false, false),
        ("Text", "\"b\"", "mysql", true, true),
        ("Date", "\"2024-03-10\"", "postgres", true, true),
        ("Date", "\"2024-03-10\"", "mysql", true, true),
        (
            "Timestamp",
            "\"2024-03-10 03:30:00\"",
            "postgres",
            false,
            false,
        ),
        ("Timestamp", "\"2024-03-10 03:30:00\"", "mysql", true, true),
    ] {
        for shape in [groups, windows] {
            let found = |reader: &str| found_in(&over(shape, kind, reader), dialect);
            let wanted = |tests: usize, beside: &str| {
                let found = format!("per_code.code in products.code, partner, {tests}{beside}");
                if partner { vec![found] } else { Vec::new() }
            };
            let title = format!("{kind} {dialect} {shape}");
            let copies = if alike { " beside 1" } else { "" };
            let of_groups = joined(&format!("per_code.code < {value}"));
            let tests = 1 + usize::from(alike);
            assert_eq!(found(&of_groups), wanted(tests, " beside 1"), "{title}");
            let of_partner = joined(&format!("products.code < {value}"));
            assert_eq!(found(&of_partner), wanted(2, copies), "{title}");
            // `items` is the table of the groups, and `more` another one.
            for reader in [joined("per_code.n > 1"), through("items"), through("more")] {
                assert_eq!(found(&reader), wanted(1, ""), "{title} {reader}");
            }
            let table = format!("per_code.code in items.code, partner, 2{copies}");
            assert_eq!(found(&own(value)), [table], "{title}");
        }
    }
    // The check asks the same of what is right on the other server.
    for (kind, reader, right, wrong) in [
        ("Int", joined("per_code.code < 5"), "postgres", "mysql"),
        ("Text", joined("per_code.n > 1"), "mysql", "postgres"),
        ("Text", through("more"), "mysql", "postgres"),
        ("Timestamp", joined("per_code.n > 1"), "mysql", "postgres"),
    ] {
        let file = over(groups, kind, &reader);
        let [item] = &file.changes(right)[..] else {
            panic!("one condition");
        };
        assert!(file.holds_on(item, right) && !file.holds_on(item, wrong));
    }
}

/// A file can declare an enum column of PostgreSQL as a Text, and `coalesce(kind, "")` fails for it.
#[test]
fn a_text_key_that_takes_no_empty_text() {
    let file = |keys: &str| {
        file(&format!(
            r#"query seen:
    from events
    select kind, user_id, amount, place = row_number() window(partition by {keys} order by event_id)

query q:
    from seen
    where amount == 5
    select kind, user_id, place
"#
        ))
    };
    let own = |key: &str| [format!("seen.{key} in events.{key}, own, 1")];
    let both = file("kind, user_id");
    assert_eq!(found_in(&both, "postgres"), own("user_id"));
    assert_eq!(found_in(&both, "mysql"), own("kind"));
    let text = file("kind");
    assert_eq!(found_in(&text, "postgres"), [""; 0]);
    let [item] = &text.changes("mysql")[..] else {
        panic!("one condition");
    };
    assert!(text.holds_on(item, "mysql") && !text.holds_on(item, "postgres"));
}

/// MySQL computes no group where no row of the partner passes. It reads a key of the groups as the column
/// of the partner that equals it, merges what stands above the groups into the reader, and takes a test
/// apart. The groups can fail only where the condition has all that it can ask so.
#[test]
fn what_mysql_asks_of_the_partner_first() {
    let sources = SOURCES
        .replace(
            "    active: Bool\n",
            "    active: Bool\n    low: Decimal(9, 2)\n",
        )
        .replace(
            "    ratio: Float\n",
            "    ratio: Float\n    price: Decimal(9, 2)\n",
        );
    let asks = |totals: &str, above: &str, reader: &str, stays: bool| {
        let count = |value: &str| {
            let totals = totals.replace("VALUE", value);
            let file = file_of(&format!(
                r#"{sources}query totals:
    from events
{totals}
query spent:
    from totals
{above}
query q:
{reader}    select spent.user_id, spent.total
"#
            ));
            found_in(&file, "mysql").len()
        };
        assert_eq!(count("max(amount)"), 1, "{totals}{above}{reader}");
        // The sum of an Int can fail for a group.
        let few = count("sum(amount)");
        assert_eq!(few, usize::from(stays), "{totals}{above}{reader}");
    };
    let groups = |having: &str| {
        format!(
            "    group by user_id, kind, at\n    select user_id, kind, at, top = max(price), total = VALUE\n{having}"
        )
    };
    let windows = |qualify: &str| {
        let over = "window(partition by user_id)";
        format!(
            "    select user_id, kind, at, top = max(price) {over}, total = VALUE {over}\n    qualify {qualify}\n"
        )
    };
    let joined = |on: &str, test: &str| {
        format!(
            "    from users\n    inner join spent on spent.user_id == users.user_id{on}\n    where users.country == \"NL\"{test}\n"
        )
    };
    let left = |test: &str| joined("", test).replace("inner join", "left join");
    let any = |test: &str| {
        format!(
            "    from spent\n    where any(u.user_id == spent.user_id and u.country == \"NL\"{test} for u in users)\n"
        )
    };
    let all = "    select user_id, kind, at, top, total\n";
    for (reader, stays) in [
        (joined("", ""), true),
        (joined("", " and spent.user_id > 5"), true),
        (joined("", " and spent.at > 5"), true),
        (joined("", " and (spent.at > 5 or spent.top > 1)"), true),
        (joined("", " and spent.total == spent.at"), true),
        (joined("", " and users.score == users.user_id"), true),
        (joined(" and spent.at == users.score", ""), true),
        (
            joined(
                " and spent.kind == users.country",
                " and spent.kind != \"a\"",
            ),
            true,
        ),
        (left(" and spent.user_id is None"), true),
        (any(""), true),
        (any(" and u.score == spent.at"), true),
        // Two columns of the partner that equal one key.
        (joined(" and users.score == spent.user_id", ""), false),
        (joined("", " and users.score == spent.user_id"), false),
        (
            joined(
                " and spent.at == users.score",
                " and spent.at == spent.user_id",
            ),
            false,
        ),
        // A test that reads one of them, or a part of which does.
        (joined("", " and users.score != spent.user_id"), false),
        (joined("", " and users.score >= spent.at"), false),
        (
            joined(
                "",
                " and (users.score < spent.user_id or users.score is None)",
            ),
            false,
        ),
        (
            joined("", " and not (users.score < 5 or spent.at < 1)"),
            false,
        ),
        (
            joined(
                "",
                " and (users.score > 5 and spent.at > 0 or users.score > 9 and spent.at > 7)",
            ),
            false,
        ),
        (
            joined(
                " and spent.at == users.score",
                " and spent.at < spent.user_id",
            ),
            false,
        ),
        (
            left(" and (spent.user_id != users.score or spent.user_id > 900)"),
            false,
        ),
        (any(" and u.score != spent.user_id"), false),
        (any(" and not (u.score < 5 or spent.at < 1)"), false),
        // A value of the groups can be a constant.
        (joined(" and spent.top == users.low", ""), false),
        // A file does not take this one over to `score`, which can be a YEAR.
        (
            joined(" and spent.at == users.score", " and spent.at > 5"),
            false,
        ),
    ] {
        asks(&groups(""), all, &reader, stays);
    }
    // What tests the groups, or stands between them and the reader.
    let test = |test: &str| format!("    where {test}\n{all}");
    let more = |output: &str| all.replace("total\n", &format!("total, {output}\n"));
    let part = |field: &str| format!("{field} > 5 and top > 1 or {field} > 9 and top > 2");
    let having = |test: &str| groups(&format!("    having {test}\n"));
    let second = " and spent.at == users.score";
    for (totals, above, on, stays) in [
        (having("top > 5"), all.to_owned(), "", true),
        (having(&part("user_id")), all.to_owned(), "", false),
        (windows(&part("at")), all.to_owned(), "", true),
        (windows("top > 5"), all.to_owned(), second, true),
        (windows(&part("at")), all.to_owned(), second, false),
        (groups(""), test("top > 5"), "", true),
        (groups(""), test(&part("user_id")), "", false),
        (groups(""), more("big = top > 5"), " and spent.big", true),
        (
            groups(""),
            more("big = user_id > 5"),
            " and spent.big",
            false,
        ),
        (
            groups(""),
            more("least = 100"),
            " and spent.least == users.score",
            false,
        ),
    ] {
        asks(&totals, &above, &joined(on, ""), stays);
    }
}

/// PostgreSQL computes all of the groups that it stores, and of others only what its plan asks for: so
/// what can fail for one of them is not stored. MySQL stores them in any case.
#[test]
fn groups_that_can_fail_are_not_stored() {
    let query = |rows: &str, value: &str, read: &str, join: &str| {
        format!(
            r#"query spent:
    from events
    let twice = at * 2
{rows}    group by user_id
    select user_id, n = count(), last = max(at), more = {value}

query q:
    from users
    {join} join spent on spent.user_id == users.user_id
    where users.country == "NL"
    select users.user_id{read}
"#
        )
    };
    let count = |rows: &str, value: &str, read: &str, join: &str| {
        let query = query(rows, value, read, join);
        ["postgres", "mysql"].map(|dialect| found(&query, dialect).len())
    };
    for join in ["inner", "left"] {
        for read in [", spent.n", ", spent.more"] {
            for value in ["sum(amount)", "max(twice)", "count() + 1"] {
                assert_eq!(count("", value, read, join), [0, 1], "{value}{read}");
            }
            for value in ["max(amount)", "count_distinct(kind)", "avg(at)"] {
                let more = if value == "avg(at)" { [0, 0] } else { [1, 1] };
                assert_eq!(count("", value, read, join), more, "{value}{read}");
            }
        }
    }
    // Nor where a test of the rows or of the groups can, on both servers.
    for (rows, value) in [
        ("    where 10 / at > 1\n", "max(amount)"),
        ("", "max(amount)\n    having 10 / max(amount) > 5"),
        ("", "max(amount)\n    having 10 / count_distinct(kind) > 5"),
    ] {
        assert_eq!(
            count(rows, value, ", spent.n", "inner"),
            [0, 0],
            "{rows}{value}"
        );
    }
    let safe = "max(amount)\n    having max(amount) > 5";
    assert_eq!(
        count("    where at > 1\n", safe, ", spent.n", "inner"),
        [1, 1]
    );
    // Another plan may read other rows of an input whose own test can fail, on both servers.
    for (rows, more) in [
        ("where at > 1\n    select user_id", [1, 1]),
        ("where 10 / at > 1\n    select user_id", [0, 0]),
        (
            "group by user_id\n    select user_id, total = max(at)",
            [1, 1],
        ),
        (
            "group by user_id\n    select user_id, total = sum(at)",
            [0, 0],
        ),
        (
            "group by user_id\n    select user_id, total = max(at)\n    having total > 1",
            [1, 1],
        ),
        (
            "group by user_id\n    select user_id, total = max(at)\n    having 10 / total > 1",
            [0, 0],
        ),
    ] {
        let other = query("", "max(amount)", ", spent.n", "inner")
            .replace(
                "query q:",
                &format!("query some:\n    from events\n    {rows}\n\nquery q:"),
            )
            .replace(
                "    where users.country",
                "    inner join some on some.user_id == users.user_id\n    where users.country",
            );
        let spent = |dialect: &str| {
            let found = found(&other, dialect).into_iter();
            found.filter(|item| item.starts_with("spent.")).count()
        };
        assert_eq!(["postgres", "mysql"].map(spent), more, "{rows}");
    }
    // MySQL computes no groups beside another input that has no row, and another plan may.
    let some = "    inner join events on events.event_id == users.user_id\n    where users.country";
    for (value, more) in [("max(amount)", [1, 1]), ("sum(amount)", [0, 0])] {
        let query = query("", value, ", spent.more", "inner");
        let beside = query.replace("    where users.country", some);
        let above = query.replace("query q:", "query low:")
            + "\nquery q:\n    from events\n    inner join low on low.user_id == events.event_id\n    select low.more\n";
        let tested = query.replace("query q:", "query low:")
            + "\nquery q:\n    from low\n    where more > 2\n    select user_id\n";
        for query in [beside, above, tested] {
            let both = ["postgres", "mysql"].map(|dialect| found(&query, dialect).len());
            assert_eq!(both, more, "{query}");
        }
    }
    let low = query("", "sum(amount)", ", spent.more", "inner").replace("query q:", "query low:");
    let whole = |rest: &str| {
        let query = format!("{low}\nquery q:\n    from low\n    group by more\n{rest}");
        found(&query, "mysql").len()
    };
    let shown = "    select more, n = count()\n";
    assert_eq!(whole(shown), 1);
    // A test of the reader's groups can come first, and so can one of two reads of the reader.
    assert_eq!(whole(&format!("{shown}    having more > 2\n")), 0);
    let twice = "\nquery q:\n    from low\n    let other = low\n    inner join other on other.user_id == low.user_id\n    select low.more\n";
    assert_eq!(found(&format!("{low}{twice}"), "mysql").len(), 0);
    // The relations of X itself may fail one by the other.
    let kept = query("", "sum(amount)", ", kept.more", "inner")
        .replace("spent.", "kept.")
        .replace("join spent", "join kept");
    let kept = kept.replace(
        "query q:",
        "query kept:\n    from spent\n    where more > 2\n    select user_id, more\n\nquery q:",
    );
    assert_eq!(found(&kept, "mysql").len(), 1);
    // Nor where no row of the partner passes a test that does not stand in the condition.
    for (value, more) in [("max(amount)", [1, 1]), ("sum(amount)", [0, 0])] {
        let query = query("", value, ", spent.more", "inner")
            .replace("== \"NL\"", "== \"NL\" and len(users.country) > 2");
        let both = ["postgres", "mysql"].map(|dialect| found(&query, dialect).len());
        assert_eq!(both, more, "{value}");
    }
    // PostgreSQL computes no groups that only the `on` of a LEFT JOIN reads.
    assert_eq!(count("", "max(amount)", "", "left"), [0, 1]);
    let above = query("", "max(amount)", ", spent.n", "left").replace("query q:", "query low:");
    for (read, more) in [("user_id", 0), ("n", 1)] {
        let above = format!("{above}\nquery q:\n    from low\n    select {read}\n");
        assert_eq!(found(&above, "postgres").len(), more, "{read}");
        assert_eq!(found(&above, "mysql").len(), 1, "{read}");
    }
}

/// Beside fewer groups a server may plan the statement in another way, and compute a test or a value
/// for a row that the authored plan leaves out.
#[test]
fn a_statement_in_which_something_else_can_fail() {
    let of = |query: &str| ["postgres", "mysql"].map(|dialect| found(query, dialect).len());
    let query = |joins: &str, test: &str, rest: &str| {
        format!(
            r#"query some:
    from events
    where at > 1
    select event_id, at

query far:
    from events
    where 10 / at > 1
    select event_id, at

query near:
    from events
    select event_id, at, share = 10 / at

query first:
    from events
    select event_id, at
    order by 10 / at, event_id
    limit 9

query q:
    from per_user
    inner join users on users.user_id == per_user.user_id
{joins}    where users.country == "NL"{test}
    select users.user_id, per_user.spent{rest}
"#
        )
    };
    let events = "    inner join events on events.event_id == per_user.user_id\n";
    let left = |table: &str, on: &str| {
        format!("    left join {table} on {table}.event_id == per_user.user_id{on}\n")
    };
    let any =
        |test: &str| format!(" and any(e.event_id == per_user.user_id and {test} for e in events)");
    let paged = |rest: &str| format!("{rest}\n    limit 5");
    for (joins, test, rest) in [
        (events, " and events.at > 1", ""),
        (&left("events", " and events.at > 1"), "", ", events.at"),
        (&left("some", ""), "", ", some.at"),
        ("", &any("e.at > 1"), ""),
        // What the result shows is computed for its own rows.
        (events, "", ", more = 10 / events.at"),
        (events, "", "\n    order by 10 / events.at"),
        (events, "", &paged("\n    order by at, per_user.user_id")),
    ] {
        assert_eq!(of(&query(joins, test, rest)), [1, 1], "{joins}{test}{rest}");
    }
    for (joins, test, rest) in [
        ("", " and 10 / users.user_id > 1", ""),
        (events, " and 10 / events.at > 1", ""),
        (
            &left("events", " and 10 / events.at > 1"),
            "",
            ", events.at",
        ),
        (&left("far", ""), "", ", far.at"),
        (&left("near", ""), "", ", near.share"),
        (&left("first", ""), "", ", first.at"),
        ("", &any("10 / e.at > 1"), ""),
        ("", &format!(" and not{}", &any("10 / e.at > 1")[4..]), ""),
        (
            "",
            &format!(" and (spent > 1 or{})", &any("10 / e.at > 1")[4..]),
            "",
        ),
        // An order can end before the last row where a LIMIT takes the first ones.
        (
            events,
            "",
            &paged(", more = 10 / events.at\n    order by at, per_user.user_id"),
        ),
        (
            events,
            "",
            &paged("\n    order by at, 10 / events.at, per_user.user_id"),
        ),
    ] {
        none(&query(joins, test, rest));
    }
    // A relation further up joins the input, tests it, or reads what can fail.
    let above = |shown: &str, rest: &str| {
        let low = query("", "", shown).replace("query q:", "query low:");
        of(&format!("{low}\nquery q:\n{rest}"))
    };
    let joined = |test: &str| {
        format!(
            "    from low\n    inner join events on events.event_id == low.user_id\n    where {test}\n    select low.user_id, events.at\n"
        )
    };
    let any = |test: &str| {
        let any = &any(test)[5..].replace("per_user", "low");
        format!("    from low\n    where {any}\n    select user_id\n")
    };
    assert_eq!(above("", &joined("events.at > 1")), [1, 1]);
    assert_eq!(above("", &joined("10 / events.at > 1")), [0, 0]);
    assert_eq!(above("", &any("e.at > 1")), [1, 1]);
    assert_eq!(above("", &any("10 / e.at > 1")), [0, 0]);
    let having = |total: &str| {
        format!(
            "    from low\n    group by spent\n    select spent, n = {total}\n    having n > 5\n"
        )
    };
    assert_eq!(above("", &having("count()")), [1, 1]);
    assert_eq!(above("", &having("sum(user_id)")), [0, 0]);
    let more = ", more = 10 / users.user_id";
    assert_eq!(
        above(more, "    from low\n    select user_id, more\n"),
        [1, 1]
    );
    assert_eq!(above(more, &joined("events.at > 1")), [0, 0]);
}

/// The product of a Decimal cannot pass a type that has room for it, and that of an Int can.
#[test]
fn a_test_of_a_product() {
    let query = |digits: &str, test: &str| {
        format!(
            r#"shape Price:
    price_id: Int
    user_id: Int
    price: Decimal{digits}
    price_key = unique(price_id)

source prices: Price = postgres.table("prices")

query q:
    from prices
    inner join users on users.user_id == prices.user_id
    inner join per_user on per_user.user_id == prices.user_id
    let five = price * 5
    where users.country == "NL" and {test}
    select price_id, per_user.spent
"#
        )
    };
    for (digits, test, more) in [
        ("(15, 2)", "price * 5 < per_user.spent", 1),
        ("(15, 2)", "five < per_user.spent", 1),
        ("(15, 2)", "price - Decimal(\"0.5\") < per_user.spent", 1),
        ("(15, 2)", "price * price_id < per_user.spent", 1),
        ("(20, 2)", "price * price_id < per_user.spent", 0),
        ("(38, 2)", "price * 5 < per_user.spent", 0),
        ("(15, 2)", "price / 5 < per_user.spent", 0),
        ("(15, 2)", "price_id * 5 < per_user.spent", 0),
        ("(15, 2)", "price * (price_id * 5) < per_user.spent", 0),
        // The digits of the column are not known.
        ("", "price * 5 < per_user.spent", 0),
    ] {
        let query = query(digits, test);
        for dialect in ["postgres", "mysql"] {
            assert_eq!(found(&query, dialect).len(), more, "{digits} {test}");
        }
    }
}

/// The number that a conditional chooses has the most places of all that it chooses among, and beside
/// them a large one has no room: the cast in the SQL of each server fails.
#[test]
fn a_choice_among_numbers_of_other_places() {
    let of = |digits: &str, some: &str, rest: &str| {
        let query = format!(
            r#"shape Price:
    price_id: Int
    user_id: Int
    tag: Text
    on_sale: Bool
    ratio: Float
    sold: Timestamp
    price: Decimal{digits}
    price_key = unique(price_id)

source prices: Price = postgres.table("prices")

query some:
    from prices
{some}
query q:
    from per_user
{rest}"#
        );
        let totals = |dialect: &str| {
            let found = found(&query, dialect).into_iter();
            (found.filter(|item| item.starts_with("per_user."))).count()
        };
        let [postgres, mysql] = ["postgres", "mysql"].map(totals);
        assert_eq!(postgres, mysql, "{digits} {some}{rest}");
        postgres
    };
    let all = "    select price_id\n";
    let choice = "coalesce(price, 1.5)";
    for (digits, value, more) in [
        ("(37, 0)", choice, 1),
        ("(38, 0)", choice, 0),
        ("(38, 0)", "nullif(price, 1.5)", 0),
        ("(38, 0)", "(1.5 if on_sale else price)", 0),
        ("(38, 0)", "(price if on_sale else -1.5)", 0),
        (
            "(38, 0)",
            "(price if on_sale else 2 if ratio > 1.0 else 1.5)",
            0,
        ),
        ("(38, 0)", "(price if on_sale else None)", 1),
        ("(38, 0)", "coalesce(ratio, 1.5)", 1),
        ("(38, 0)", "coalesce(price, len(tag))", 1),
        ("(38, 0)", "coalesce(price, year(sold))", 1),
        ("(38, 19)", "coalesce(price, price_id)", 1),
        ("(38, 20)", "coalesce(price, price_id)", 0),
        ("(38, 30)", "coalesce(price, 12345678)", 1),
        ("(38, 30)", "coalesce(price, 123456789)", 0),
        ("(12, 2)", "coalesce(price * 5, 1.5)", 1),
        // The digits of the column are not known.
        ("", "(price if on_sale else None)", 1),
        ("", choice, 0),
    ] {
        // On the partner, whose keys the condition reads, on another input, and as an `any(...)`.
        let partner = format!(
            "    inner join prices on prices.price_id == per_user.user_id\n    where tag == \"a\" and {value} > 1\n    select per_user.user_id, spent\n"
        );
        assert_eq!(of(digits, all, &partner), more, "{digits} {value}");
        let users = "    inner join users on users.user_id == per_user.user_id\n";
        let third = format!(
            "{users}    left join prices on prices.price_id == per_user.user_id and {value} > 1\n    where users.country == \"NL\"\n    select users.user_id, spent, price\n"
        );
        assert_eq!(of(digits, all, &third), more, "{digits} {value}");
        let any = format!(
            "{users}    where users.country == \"NL\" and any(p.price_id == per_user.user_id and {} > 1 for p in prices)\n    select users.user_id, spent\n",
            [
                "price_id", "price ", "price,", "price)", "on_sale", "ratio", "tag", "sold"
            ]
            .iter()
            .fold(value.to_owned(), |value, name| value
                .replace(name, &format!("p.{name}")))
        );
        // No product counts as safe there.
        let more = if value.contains('*') { 0 } else { more };
        assert_eq!(of(digits, all, &any), more, "{digits} {value}");
    }
    let hidden = "    inner join users on users.user_id == per_user.user_id\n    left join some on some.price_id == per_user.user_id\n    where users.country == \"NL\"\n    select users.user_id, spent, some.v\n";
    let window =
        |call: &str, keys: &str| format!("    select price_id, v = {call} window({keys})\n");
    let each = |frame: &str| window("max(price)", &format!("order by price_id {frame}"));
    let total = |value: &str| format!("    group by price_id\n    select price_id, v = {value}\n");
    let sale = "price if on_sale else 1.5";
    for (digits, some, more) in [
        (
            "(37, 0)",
            window("lag(price, 1, 1.5)", "order by price_id"),
            1,
        ),
        (
            "(38, 0)",
            window("lag(price, 1, 1.5)", "order by price_id"),
            0,
        ),
        (
            "(38, 0)",
            window("lead(price, 1, 1.5)", "order by price_id"),
            0,
        ),
        ("(38, 0)", window("lag(price)", "order by price_id"), 1),
        ("(38, 0)", window("rank()", &format!("order by {sale}")), 0),
        (
            "(38, 0)",
            window(&format!("max({sale})"), "partition by tag"),
            0,
        ),
        ("(38, 0)", total(&format!("max({sale})")), 0),
        ("(38, 0)", total(&format!("count({sale})")), 0),
        ("(38, 0)", total("coalesce(max(price), 1.5)"), 0),
        ("(38, 0)", total("coalesce(max(price), 0)"), 1),
        ("(19, 2)", total("coalesce(sum(price), 0)"), 1),
        ("(19, 2)", total("coalesce(sum(price), 0.125)"), 0),
        ("(12, 2)", total("coalesce(avg(price_id), 1.5)"), 1),
        // MySQL adds the offset of a RANGE to the key, which can pass an Int.
        (
            "(12, 2)",
            each("rows between 2 preceding and current row"),
            1,
        ),
        (
            "(12, 2)",
            each("range between unbounded preceding and current row"),
            1,
        ),
        (
            "(12, 2)",
            each("range between 2 preceding and current row"),
            0,
        ),
        (
            "(12, 2)",
            each("range between current row and 2 following"),
            0,
        ),
    ] {
        assert_eq!(of(digits, &some, hidden), more, "{digits} {some}");
    }
}

/// The sum and the average of a wide Decimal can pass the digits of their type.
#[test]
fn a_decimal_whose_total_can_pass_its_type() {
    let query = |digits: &str, total: &str| {
        format!(
            r#"shape Price:
    price_id: Int
    user_id: Int
    price: Decimal{digits}
    price_key = unique(price_id)
    by_user = index(user_id)

source prices: Price = postgres.table("prices")

query paid:
    from prices
    select user_id, amount = price

query dear:
    from paid
    group by user_id
    select user_id, n = count(), total = {total}(amount)

query q:
    from users
    inner join dear on dear.user_id == users.user_id
    where users.country == "NL"
    select users.user_id, dear.total
"#
        )
    };
    for (digits, total, more) in [
        ("(19, 2)", "sum", 1),
        ("(20, 2)", "sum", 0),
        ("(38, 12)", "avg", 1),
        ("(38, 11)", "avg", 0),
        ("(27, 0)", "avg", 0),
        ("(38, 0)", "max", 1),
        // A file computes it without a type.
        ("", "sum", 1),
        ("", "avg", 1),
    ] {
        let query = query(digits, total);
        assert_eq!(
            found(&query, "postgres").len(),
            more,
            "{total} of {digits:?}"
        );
        assert_eq!(found(&query, "mysql").len(), 1, "{total} of {digits:?}");
    }
}

/// Each of the layers doubles the ways up from the groups, and half of them lose one key.
#[test]
fn a_relation_that_many_ways_lead_to() {
    const KEYS: usize = 18;
    let list = |field: &dyn Fn(usize) -> String| (0..KEYS).map(field).collect::<Vec<_>>();
    let layers = move |test: &str| {
        let keys = list(&|key| format!("k{key}")).join(", ");
        let shape = list(&|key| format!("    k{key}: Int\n")).concat();
        let first = list(&|key| format!("totals.k{key}")).join(", ");
        let mut query = format!(
            r#"shape Wide:
    amount: Int
{shape}    first = index(k0)

source wide: Wide = postgres.table("wide")

query totals:
    from wide
    group by {keys}
    select {keys}, most = max(amount), least = min(amount)

query l0:
    from totals
    inner join users on users.user_id == totals.k0
    where users.country == "NL"
    select {first}, totals.most, totals.least

"#
        );
        for at in 0..KEYS {
            let cut = list(&|key| match key {
                _ if key == at => format!("k{key} = coalesce(k{key}, 0)"),
                _ => format!("k{key}"),
            });
            let on = (0..KEYS).filter(|key| *key != at);
            let on: Vec<String> = on
                .map(|key| format!("a{at}.k{key} == l{at}.k{key}"))
                .collect();
            let both = list(&|key| {
                let row = if key == at { "l" } else { "a" };
                format!("{row}{at}.k{key}")
            });
            query += &format!(
                "query a{at}:
    from l{at}
    select {}, most, least

query l{}:
    from l{at}
    inner join a{at} on {}
    select {}, l{at}.most, l{at}.least

",
                cut.join(", "),
                at + 1,
                on.join(" and "),
                both.join(", "),
            );
        }
        format!("{query}query q:\n    from l{KEYS}\n{test}    select {keys}, most, least\n")
    };
    let search = move || {
        for test in ["", "    where most > 5\n"] {
            for dialect in ["postgres", "mysql"] {
                assert_eq!(found(&layers(test), dialect).len(), 1, "{test}");
            }
        }
        none(&layers("    where k7 > 5\n"));
    };
    // With a set of columns for each way this took hours, and for twenty layers all memory.
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        search();
        done.send(())
    });
    let in_time = finished.recv_timeout(std::time::Duration::from_secs(60));
    assert_eq!(in_time, Ok(()));
}

/// A test further up, or between the groups and their reader, goes below them just the same.
#[test]
fn what_another_reader_asks_of_a_key() {
    let layered = |between: &str, above: &str| {
        format!(
            r#"query large:
    from per_user
    where {between}
    select user_id, spent

query lower:
    from users
    inner join large on large.user_id == users.user_id
    where users.country == "NL"
    select users.user_id, users.country, large.spent

query q:
{above}"#
        )
    };
    let read = |from: &str, test: &str| {
        format!("    from {from}\n    where {test}\n    select user_id, spent\n")
    };
    let above = read("lower", "spent > 1");
    for dialect in ["postgres", "mysql"] {
        assert_eq!(found(&layered("spent > 1", &above), dialect).len(), 1);
    }
    none(&layered("user_id > 1", &above));
    let joined = |from: &str, test: &str| {
        format!(
            "    from {from}
    inner join lower on lower.user_id == {from}.user_id
    where {test}
    select lower.user_id, lower.spent
"
        )
    };
    let one = "\nquery one:\n    from users\n    where user_id == 5\n    select user_id\n";
    for above in [
        read("lower", "user_id == 5"),
        read("lower", "user_id * 2 >= 5"),
        joined("users", "users.user_id == 5"),
        joined("one", "lower.spent > 1") + one,
    ] {
        none(&layered("spent > 1", &above));
    }
}

/// The keys of the own rows are read by `coalesce`, which no index answers.
#[test]
fn an_input_that_has_one_key() {
    let joined = |filter: &str| {
        format!(
            r#"query one:
    from users
    where {filter}
    select user_id, country

query again:
    from one
    select who = user_id

query q:
    from again
    inner join last on last.user_id == again.who
    where last.kind == "buy"
    select again.who, last.amount
"#
        )
    };
    none(&joined("user_id == 7"));
    none(&joined("user_id in (7,)"));
    for filter in ["country == \"NL\"", "user_id in (7, 8)"] {
        assert_eq!(
            found(&joined(filter), "postgres"),
            ["last.user_id in events.user_id, own, 1"]
        );
    }
}

/// A Bool has two values, so that a test by one says nothing of how many rows pass.
#[test]
fn a_bool_picks_no_keys() {
    let query = |test: &str| {
        format!(
            r#"query q:
    from users
    inner join per_user on per_user.user_id == users.user_id
    where {test}
    select users.user_id, per_user.spent
"#
        )
    };
    for test in [
        "users.active",
        "users.active == True",
        "users.active in (True,)",
        "(users.active == True or users.country == \"NL\")",
    ] {
        none(&query(test));
    }
    let both = query("users.active == True and users.country == \"NL\"");
    assert_eq!(
        found(&both, "postgres"),
        ["per_user.user_id in users.user_id, partner, 2"]
    );
    // Nor does a test of a key that is one leave few groups.
    let key = r#"query states:
    from users
    group by user_id, active
    select user_id, active, best = max(score)

query q:
    from states
    inner join users on users.user_id == states.user_id
    where users.country == "NL" and states.active == True
    select users.user_id, states.best
"#;
    assert_eq!(
        found(key, "postgres"),
        ["states.user_id in users.user_id, partner, 1 beside 1"]
    );
}

/// The reader of the filter and the filter both ask for few users: the first gives the condition.
#[test]
fn a_relation_gets_one_condition() {
    let query = r#"query large:
    from last
    where amount > 10
    select user_id, amount

query q:
    from users
    inner join large on large.user_id == users.user_id
    where users.country == "NL"
    select users.user_id, large.amount
"#;
    for dialect in ["postgres", "mysql"] {
        assert_eq!(
            found(query, dialect),
            ["last.user_id in users.user_id, partner, 1"]
        );
    }
}

#[test]
fn what_keeps_the_rule_out() {
    let last = |body: &str, end: &str| {
        format!(
            r#"query first:
    from events
{body}
query q:
    from first
    where kind == "buy"
    select user_id, kind, n
{end}"#
        )
    };
    let own = "    select user_id, kind, n = row_number() window(partition by user_id order by event_id)\n";
    assert_eq!(found(&last(own, ""), "postgres").len(), 1);
    // A LIMIT keeps rows by those of other keys.
    none(&last(
        &format!("{own}    order by event_id\n    limit 5\n"),
        "",
    ));
    // A second read needs other rows.
    none(&format!(
        "{}    order by user_id, seen\n",
        last(own, "").replace(
            "    select user_id, kind, n\n",
            "    select user_id, kind, n, seen = any(o.kind == \"view\" for o in first)\n"
        )
    ));
    // Fewer rows can come in another order, which the last digits of a sum of Floats above them tell.
    let above = |total: &str| {
        let own = own.replace("kind,", "kind, ratio,");
        let reader = last(&own, "").replace("query q", "query r");
        let reader = reader.replace("select user_id, kind, n\n", "select ratio, n\n");
        format!("{reader}\nquery q:\n    from r\n    select t = {total}, n = max(n)\n")
    };
    assert_eq!(found(&above("max(ratio)"), "postgres").len(), 1);
    assert_eq!(found(&above("sum(n)"), "postgres").len(), 1);
    none(&above("sum(ratio)"));
    none(&above("avg(n)"));
    // The test of a conditional is no part of the number.
    assert_eq!(
        found(&above("sum(n if ratio > 1.0 else 0)"), "postgres").len(),
        1
    );
    none(&above("sum(ratio if n > 1 else 0.0)"));
    let item = file(&above("max(ratio)")).changes("postgres").remove(0);
    assert!(!file(&above("sum(ratio)")).holds(&item));
    // The last digits of a total of Floats depend on the order of its rows, and the mean of an Int is one.
    let total = |call: &str| {
        let shown = format!("    select user_id, kind, n = {call} window(partition by user_id)\n");
        last(&shown, "")
    };
    assert_eq!(found(&total("sum(amount)"), "postgres").len(), 1);
    none(&total("sum(ratio)"));
    none(&total("avg(amount)"));
    assert_eq!(
        found(&total("sum(1 if ratio > 1.0 else 0)"), "postgres").len(),
        1
    );
    none(&total("sum(1.5 if amount > 1 else ratio)"));
    // A window over all rows.
    none(&last(
        "    select user_id, kind, n = count() window()\n",
        "",
    ));
    // Little is left out, or the test can fail.
    for test in [
        "kind != \"buy\"",
        "kind not in (\"a\", \"b\")",
        "amount + 1 > 2",
    ] {
        none(&format!(
            "query q:\n    from last\n    where {test}\n    select user_id\n"
        ));
    }
    // The filled side of the JOIN.
    none(
        r#"query q:
    from users
    right join per_user on per_user.user_id == users.user_id
    where users.country == "NL"
    select users.user_id, per_user.spent
"#,
    );
}

#[test]
fn a_partner_shows_each_key_once() {
    // An event is no key of the users' groups, and the table has more rows than the groups.
    none(
        r#"query per_country:
    from users
    group by user_id
    select user_id, best = max(score)

query q:
    from events
    inner join per_country on per_country.user_id == events.user_id
    where events.kind == "buy"
    select events.event_id, per_country.best
"#,
    );
    // The relation's own table is read anyway.
    let own = r#"query q:
    from events
    inner join per_user on per_user.user_id == events.user_id
    where events.kind == "buy"
    select events.event_id, per_user.spent
"#;
    assert_eq!(
        found(own, "postgres"),
        ["per_user.user_id in events.user_id, partner, 1"]
    );
}

#[test]
fn the_first_rows_by_the_key() {
    let page = |order: &str| {
        format!(
            r#"query q:
    from users
    inner join per_user on per_user.user_id == users.user_id
    where users.country == "NL"
    select users.user_id, users.country, per_user.spent
    order by {order}
    limit 10
"#
        )
    };
    // PostgreSQL groups along an index and stops; MySQL stores the groups.
    for order in [
        "users.user_id",
        "users.country, users.user_id",
        "per_user.user_id",
    ] {
        assert_eq!(found(&page(order), "postgres"), [""; 0], "{order}");
        assert_eq!(found(&page(order), "mysql").len(), 1, "{order}");
    }
    assert_eq!(
        found(&page("per_user.spent desc, users.user_id"), "postgres").len(),
        1
    );
    // An output that asks for each row of another relation.
    let asked = r#"query q:
    from users
    where users.user_id in (1, 2)
    select user_id, bought = any(x.user_id == users.user_id and x.kind == "buy" for x in last)
"#;
    none(asked);
}

/// A `let` that reads another one twice doubles the condition, and thirty of them would fill the memory.
#[test]
fn a_test_of_many_lets_is_not_read() {
    let nested = |depth: usize| {
        let lets: String = (1..depth)
            .map(|at| format!("    let a{at} = a{} or a{}\n", at - 1, at - 1))
            .collect();
        format!(
            "query q:
    from users
    inner join per_user on per_user.user_id == users.user_id
    let a0 = users.country == \"NL\"
{lets}    where a{}
    select users.user_id, per_user.spent
",
            depth - 1
        )
    };
    assert_eq!(found(&nested(4), "postgres").len(), 1);
    none(&nested(12));
}

#[test]
fn a_transferred_condition_needs_the_same_key_and_test() {
    let file = file(
        "query q:\n    from users\n    inner join per_user on users.user_id == per_user.user_id\n    where users.user_id in (2, 5)\n    select users.user_id, per_user.spent\n",
    );
    let [item @ Change::Keys(keys)] = &file.changes("postgres")[..] else {
        panic!("one key filter");
    };
    assert!(matches!(keys.form, Form::Transfer { .. }));
    let mut wrong = keys.clone();
    wrong.beside[0].by.reverse();
    assert!(!file.holds(&Change::Keys(wrong)));
    let mut missing = keys.clone();
    missing.beside.clear();
    assert!(!file.holds(&Change::Keys(missing)));
    let mut extra = keys.clone();
    let Form::Transfer { path } = extra.form else {
        panic!("a transferred key");
    };
    extra.form = Form::Partner { path };
    let at = At::new("per_user", None);
    let mut ast = file.ast.clone();
    let changed = with_added(&mut ast, file.script, &at, item, true).expect("the filter");
    assert!(only_adds(&ast, file.script, changed, &at, item));
    assert!(file.has(&mut ast, changed, item));
    let extra = Change::Keys(extra);
    let reread = with_added(&mut ast, file.script, &at, &extra, true).expect("a semijoin");
    assert!(!file.has(&mut ast, reread, item));
    let project = with_added(&mut ast, file.script, &at, &extra, false).expect("a key relation");
    assert!(only_adds(&ast, file.script, project, &at, &extra));
    assert!(!only_adds(&ast, file.script, project, &at, item));
}

#[test]
fn the_edit_adds_one_condition() {
    let file = file(
        "query q:\n    from last\n    where kind == \"buy\" and amount > 1\n    select user_id, amount\n",
    );
    let [item] = &file.changes("postgres")[..] else {
        panic!("one condition");
    };
    let at = At::new("last", None);
    assert_eq!(at, At::new("$rows$last", None));
    assert_eq!(at, At::new("$groups$last", Some("last")));
    let mut ast = file.ast.clone();
    for member in [false, true] {
        let after = with_added(&mut ast, file.script, &at, item, !member).expect("the edit");
        assert!(only_adds(&ast, file.script, after, &at, item));
        assert!(!only_adds(&ast, file.script, file.script, &at, item));
        let more = ast.get(after).definitions.len() - ast.get(file.script).definitions.len();
        assert_eq!(more, usize::from(member));
        // Another change beside it.
        let mut other = ast.get(after).clone();
        let last = other.definitions.pop().expect("a query");
        let Definition::QueryDef(id) = last else {
            panic!("a query");
        };
        let mut query = ast.get(id).clone();
        query.where_clause = None;
        other
            .definitions
            .push(Definition::QueryDef(ast.push(query)));
        let other = ast.push(other);
        assert!(!only_adds(&ast, file.script, other, &at, item));
    }
    // The check of the changed program finds the condition, and no other one.
    let Change::Keys(keys) = item else {
        panic!("rule K");
    };
    let mut fewer = keys.clone();
    fewer.tests.pop();
    let fewer = Change::Keys(fewer);
    for (added, stands) in [(Some(item), true), (Some(&fewer), false), (None, false)] {
        let after = added.map_or(file.script, |added| {
            with_added(&mut ast, file.script, &at, added, true).expect("the edit")
        });
        assert_eq!(file.has(&mut ast, after, item), stands);
    }
}

#[test]
fn the_check_refuses_what_the_law_does_not_give() {
    let own =
        file("query q:\n    from last\n    where kind == \"buy\"\n    select user_id, amount\n");
    let item = own.added("postgres").remove(0);
    let wrong_field = Added {
        field: "kind".to_owned(),
        key: "kind".to_owned(),
        ..item.clone()
    };
    assert!(!own.holds(&Change::Keys(wrong_field)));
    let wrong_table = Added {
        table: "users".to_owned(),
        ..item.clone()
    };
    assert!(!own.holds(&Change::Keys(wrong_table)));
    let partner = file(
        r#"query q:
    from users
    inner join per_user on per_user.user_id == users.user_id
    where users.country == "NL" and users.score > 1
    select users.user_id, per_user.spent
"#,
    );
    let good = partner.added("postgres").remove(0);
    let Form::Partner { path, .. } = &good.form else {
        panic!("a partner");
    };
    let wrong_key = Added {
        key: "score".to_owned(),
        form: Form::Partner {
            path: vec![path[0].clone(), (path[1].0, "score".to_owned())],
        },
        ..good.clone()
    };
    assert!(!partner.holds(&Change::Keys(wrong_key)));
    // The part of the windows reads the output `amount`, and the `where` of the query the field.
    let parts = file(
        r#"query best:
    from events
    group by user_id
    select user_id, amount = max(amount), place = rank() window(partition by max(amount) order by user_id)

query q:
    from per_user
    inner join users on users.user_id == per_user.user_id
    inner join best on best.amount == users.user_id
    where users.country == "NL"
    select users.user_id, per_user.spent, best.amount
"#,
    );
    let [item] = &parts.added("postgres")[..] else {
        panic!("one condition");
    };
    let program = FileProgram::new(&parts.ast, &parts.result.model);
    let best = program.relation("best").expect("best");
    let forged = Added {
        chain: vec![best],
        place: 2,
        field: "amount".to_owned(),
        form: Form::Partner {
            path: vec![(2, "amount".to_owned()), (1, "user_id".to_owned())],
        },
        ..item.clone()
    };
    assert!(!parts.holds(&Change::Keys(forged)));
    // A test that stands nowhere among the reader's conditions.
    let mut foreign = good.clone();
    let strangers = partner
        .ast
        .ids()
        .filter_map(|id| Expr::of(&partner.ast, id));
    let select = strangers.last().expect("an expression");
    foreign.tests[0].written = select;
    assert!(!partner.holds(&Change::Keys(foreign)));
}

/// What is right for one program, in another one of the same nodes, where one name is another field.
#[test]
fn the_check_reads_the_program_that_it_is_given() {
    let twins = |text: &str, one: &str, other: &str| {
        let [one, other] = [one, other].map(|name| file(&text.replace("NAME", name)));
        let [item] = &one.added("postgres")[..] else {
            panic!("one condition: {text}");
        };
        (one, other, item.clone())
    };
    // A filter that is true of the row which a LEFT JOIN fills says nothing of the relation's rows.
    let filled = r#"query q:
    from users
    left join last on last.user_id == users.user_id
    where (last.amount is None or last.amount >= 1) and NAME == "NL"
    select users.user_id, last.amount
"#;
    let (one, other, mut item) = twins(filled, "last.kind", "users.country");
    item.tests.truncate(1);
    assert!(one.holds(&Change::Keys(item.clone())));
    assert!(!other.holds(&Change::Keys(item)));
    // A test beside the condition drops rows of a partition, if it reads another field than its keys.
    let beside = r#"query seen:
    from events
    select user_id, at, place = rank() window(partition by user_id, NAME order by event_id)

query q:
    from seen
    inner join users on users.user_id == seen.user_id
    where users.country == "NL" and seen.at >= 5
    select users.user_id, seen.place
"#;
    let (one, other, item) = twins(beside, "at", "kind");
    assert_eq!(item.beside.len(), 1);
    assert!(one.holds(&Change::Keys(item.clone())));
    assert!(!other.holds(&Change::Keys(item)));
    // The key of a window is a field of the rows, though an output of its name shows the key.
    let named = r#"query seen:
    from events
    select user_id, kind = user_id, place = rank() window(partition by NAME order by event_id)

query q:
    from seen
    inner join users on users.user_id == seen.user_id
    where users.country == "NL"
    select users.user_id, seen.place
"#;
    let (one, other, item) = twins(named, "user_id", "kind");
    assert!(one.holds(&Change::Keys(item.clone())));
    assert!(!other.holds(&Change::Keys(item)));
}

// ---- rule C ----

const LINES: &str = r#"shape Line:
    line_id: Int
    user_id: Int
    kind: Text
    day: Int
    price: Decimal(12, 2)
    share: Decimal(38, 30)
    line_key = unique(line_id)

shape Stamp:
    stamp_id: Int
    user_id: Int
    kind: Text
    time: Timestamp
    sent: Date
    rate: Float
    stamp_key = unique(stamp_id)

source lines: Line = postgres.table("lines")
source stamps: Stamp = postgres.table("stamps")

"#;

/// The tests that stand in the `on` too, as written: those of the joined row alone, then those that
/// read the left side too.
fn moved(query: &str) -> Vec<[Vec<String>; 2]> {
    let file = file(&format!("{LINES}{query}"));
    let source: Vec<String> = (format!("{SOURCES}{LINES}{query}").lines())
        .map(str::to_owned)
        .collect();
    let text = |test: &pietto_semantic::semantic::needed_rows::Test| {
        let span = pietto_semantic::py::span(&file.ast, test.written.raw());
        let line = &source[span.line as usize - 1];
        let end = span.end_column as usize;
        line[span.column as usize - 1..end - 1].to_owned()
    };
    let [postgres, mysql] = ["postgres", "mysql"].map(|dialect| {
        let changes = file.changes(dialect).into_iter();
        let tests = changes.filter_map(|change| match change {
            Change::Shared(shared) => {
                Some([&shared.own, &shared.others].map(|tests| tests.iter().map(text).collect()))
            }
            Change::Keys(_) => None,
        });
        tests.collect::<Vec<[Vec<String>; 2]>>()
    });
    assert_eq!(postgres, mysql);
    postgres
}

/// `q` over `users left join lines`, with one aggregate of each condition.
fn totals(conditions: &[&str]) -> String {
    let outputs = conditions.iter().enumerate().map(|(place, condition)| {
        let name = ["sum", "max", "count"][place % 3];
        format!(", t{place} = {name}(price if {condition} else None)")
    });
    format!(
        "query q:
    from users
    left join lines on lines.user_id == users.user_id
    group by users.user_id
    select users.user_id{}
",
        outputs.collect::<String>()
    )
}

fn stays(query: &str) {
    assert!(moved(query).is_empty(), "{query}");
}

#[test]
fn the_tests_that_all_aggregates_share() {
    let moves = |conditions: &[&str], own: &[&str], others: &[&str]| {
        assert_eq!(
            moved(&totals(conditions)),
            [[own, others]],
            "{conditions:?}"
        );
    };
    moves(&[r#"kind == "buy""#], &[r#"kind == "buy""#], &[]);
    let both = r#"day >= 3 and day < score and kind == "buy""#;
    moves(
        &[both, both],
        &["day >= 3", r#"kind == "buy""#],
        &["day < score"],
    );
    // Only what each of them asks.
    let wide = r#"kind == "buy" and day < 30"#;
    moves(
        &[r#"day < 7 and kind == "buy""#, wide],
        &[r#"kind == "buy""#],
        &[],
    );
    moves(&["day < score"], &[], &["day < score"]);
    moves(&["day != 3"], &["day != 3"], &[]);
    // What can fail stays out: an operation, and one test of which hides the next.
    moves(
        &[r#"kind == "buy" and day * 2 > 7"#],
        &[r#"kind == "buy""#],
        &[],
    );
    stays(&totals(&["day * 2 > 7"]));
    moves(
        &["coalesce(share, 1) > 1"],
        &["coalesce(share, 1) > 1"],
        &[],
    );
    stays(&totals(&["coalesce(share, 123456789) > 1"]));
    // One of the left side is computed for each of its rows as authored, but not in the `on`.
    let wide = r#"coalesce(score, 0.00000000000000000001) > 1 and kind == "buy""#;
    let changes = file(&format!("{LINES}{}", totals(&[wide]))).changes("mysql");
    let [Change::Shared(shared)] = &changes[..] else {
        panic!("{changes:?}");
    };
    assert_eq!([shared.own.len(), shared.others.len()], [1, 0]);
    stays(&totals(&[r#"kind == "buy""#, r#"kind == "view""#]));
}

#[test]
fn a_test_in_the_join_already() {
    let query = totals(&[r#"kind == "buy" and day > 3"#]);
    let on = "lines.user_id == users.user_id";

    let written = query.replace(on, &format!(r#"{on} and lines.kind == "buy""#));
    assert_eq!(moved(&written), [[vec!["day > 3".to_owned()], vec![]]]);
    let both = query.replace(
        on,
        &format!(r#"{on} and lines.kind == "buy" and lines.day > 3"#),
    );
    stays(&both);
}

/// A server computes the condition of a JOIN for the rows that it compares, and with another test
/// it can compare others.
#[test]
fn a_join_whose_condition_can_fail() {
    let query = totals(&[r#"kind == "buy""#]);
    let on = "lines.user_id == users.user_id";
    let and = |test: &str| query.replace(on, &format!("{on} and {test}"));
    assert_eq!(moved(&and("lines.day > -1")).len(), 1);
    assert_eq!(moved(&and("coalesce(lines.day, 0) != 4")).len(), 1);
    stays(&and("10 / lines.day > 1"));
    stays(&and("10 / coalesce(lines.day, 0) > 1"));
    let stamps = |on: &str| {
        let query = totals(&[r#"kind == "buy""#]).replace("lines", "stamps");
        let query = query.replace("price", "stamp_id");
        query.replace(
            "on stamps.user_id == users.user_id",
            &format!("on stamps.user_id == users.user_id and {on}"),
        )
    };
    assert_eq!(
        moved(&stamps("year(stamps.time) == year(users.since)")).len(),
        1
    );
    stays(&stamps(r#"date_trunc("week", stamps.time) == users.since"#));
}

#[test]
fn an_aggregate_of_the_left_side_counts_no_row_twice() {
    let query = totals(&[r#"kind == "buy""#]);
    for fine in ["min(score)", "max(users.user_id)", "count_distinct(score)"] {
        let query = query.replace(
            "select users.user_id",
            &format!("select users.user_id, l = {fine}"),
        );
        assert_eq!(moved(&query).len(), 1, "{fine}");
    }
    for counts in [
        "count()",
        "count(line_id)",
        "max(price)",
        "sum(price if day > 1 else None)",
    ] {
        stays(&query.replace(
            "select users.user_id",
            &format!("select users.user_id, l = {counts}"),
        ));
    }
    // So does a test of the groups.
    let having = |test: &str| format!("{query}    having {test}\n");
    assert_eq!(moved(&having("max(score) > 1")).len(), 1);
    stays(&having("count() > 1"));
}

#[test]
fn what_reads_a_joined_row_elsewhere() {
    let query = totals(&[r#"kind == "buy""#]);
    let group = "group by users.user_id";
    stays(&query.replace(
        group,
        "where day is None or day > 1\n    group by users.user_id",
    ));
    let filtered = query.replace(group, "where score > 1\n    group by users.user_id");
    assert_eq!(moved(&filtered).len(), 1);
    stays(
        &query
            .replace(group, &format!("{group}, day"))
            .replace("users.user_id, t0", "users.user_id, day, t0"),
    );
    // An INNER JOIN drops the row that the LEFT JOIN fills.
    stays(&query.replace("left join", "inner join"));
    // True for the row that the JOIN fills, and another result than None.
    stays(&totals(&["day is None or day > 1"]));
    stays(&totals(&[r#"not (coalesce(kind, "") == "buy")"#]));
    stays(&query.replace("else None", "else 0"));
}

#[test]
fn totals_of_floats_keep_their_rows() {
    let query = |total: &str| {
        format!(
            "query q:
    from users
    left join events on events.user_id == users.user_id
    group by users.user_id
    select users.user_id, t = {total}
"
        )
    };
    assert_eq!(moved(&query("max(ratio if at > 1 else None)")).len(), 1);
    assert_eq!(moved(&query("sum(amount if at > 1 else None)")).len(), 1);
    assert_eq!(
        moved(&query("avg(amount * 1.5 if at > 1 else None)")).len(),
        1
    );
    stays(&query("avg(amount if at > 1 else None)"));
    stays(&query("sum(ratio if at > 1 else None)"));
    stays(&query("avg(Float(amount) if at > 1 else None)"));
    // So does a sum of them above the groups, whose rows the server hands on in another order.
    let above = |shown: &str, total: &str| {
        let groups =
            query(&format!("max({shown} if at > 1 else None)")).replace("query q", "query g");
        format!(
            "{groups}\nquery r:\n    from g\n    select user_id, t\n\nquery q:\n    from r\n    select t = {total}\n"
        )
    };
    assert_eq!(moved(&above("ratio", "max(t)")).len(), 1);
    assert_eq!(moved(&above("amount", "sum(t)")).len(), 1);
    assert_eq!(moved(&above("ratio", "sum(1 if t > 1.0 else 0)")).len(), 1);
    stays(&above("ratio", "sum(t)"));
    stays(&above("at", "avg(t)"));
    let item = file(&above("ratio", "max(t)")).changes("mysql").remove(0);
    assert!(!file(&above("ratio", "sum(t)")).holds(&item));
}

#[test]
fn a_filled_row_fails_nothing() {
    // The one row that the JOIN fills for a left row computes what `kind == "buy"` hid before.
    stays(&totals(&[r#"kind == "buy" and 10 / score > day"#]));
    stays(&totals(&[r#"kind == "buy" and 10 / coalesce(day, 0) > 1"#]));
    // Each row computes this one.
    assert_eq!(
        moved(&totals(&[r#"10 / score > day and kind == "buy""#])).len(),
        1
    );
    // None where the joined row is.
    assert_eq!(
        moved(&totals(&[r#"kind == "buy" and 10 / day > score"#])).len(),
        1
    );
    assert_eq!(
        moved(&totals(&[r#"kind == "buy" and lower(country) == kind"#])).len(),
        1
    );
    assert_eq!(
        moved(&totals(&[r#"kind == "buy" and round(price, 1) > score"#])).len(),
        1
    );
    let months = |unit: &str| {
        let month =
            format!(r#"months_between(date_trunc("{unit}", since), date_trunc("month", time))"#);
        let q = totals(&[&format!(r#"kind == "buy" and {month} == 1"#)]);
        moved(&q.replace("lines", "stamps").replace("price", "stamp_id"))
    };
    assert_eq!(months("month").len(), 1);
    assert_eq!(
        moved(&totals(&[r#"kind == "buy" and day > -5 and score > -5"#])).len(),
        1
    );
    // The week of the first day begins before the first day.
    assert!(months("week").is_empty());
    // The one of the left side has no room beside the places of the other.
    let beside = |value: &str| totals(&[&format!(r#"kind == "buy" and {value} > 1"#)]);
    assert_eq!(moved(&beside("coalesce(price, score)")).len(), 1);
    stays(&beside("coalesce(share, score)"));
    stays(&beside("(share if day > 3 else score)"));
}

#[test]
fn the_first_groups_by_the_key_of_a_join() {
    let page = |order: &str| {
        format!(
            "{}    order by {order}\n    limit 10\n",
            totals(&[r#"kind == "buy""#])
        )
    };
    let changes = |query: &str, dialect: &str| {
        let changes = file(&format!("{LINES}{query}")).changes(dialect);
        (changes.iter())
            .filter(|change| matches!(change, Change::Shared(_)))
            .count()
    };
    // PostgreSQL groups along the index of the key and stops.
    assert_eq!(changes(&page("user_id"), "postgres"), 0);
    assert_eq!(changes(&page("user_id"), "mysql"), 1);
    assert_eq!(changes(&page("t0 desc, user_id"), "postgres"), 1);
    // So it does below a reader that takes the first rows.
    let below = |order: &str| {
        let groups = totals(&[r#"kind == "buy""#]).replace("query q", "query g");
        format!(
            "{groups}\nquery q:\n    from g\n    select id = user_id, t0\n    order by {order}\n    limit 10\n"
        )
    };
    assert_eq!(changes(&below("id"), "postgres"), 0);
    assert_eq!(changes(&below("id"), "mysql"), 1);
    assert_eq!(changes(&below("t0, id"), "postgres"), 1);
}

const STEPS: &str = r#"query steps:
    from users
    left join lines on lines.user_id == users.user_id
    select users.user_id, users.country, spent = price if lines.kind == "buy" and lines.day >= score else None, day, lines.kind

"#;

#[test]
fn the_one_reader_of_the_join_groups() {
    let q = |body: &str| format!("{STEPS}query q:\n    from steps\n{body}");
    let buys = [[vec![r#"lines.kind == "buy""#], vec!["lines.day >= score"]]];
    let grouped =
        "    group by country\n    select country, n = count_distinct(user_id), t = sum(spent)\n";
    assert_eq!(moved(&q(grouped)), buys);
    // The reader's own condition, over what the relation hands on.
    let own = r#"    group by country
    select country, t = max(day if kind == "buy" else None)
"#;
    assert_eq!(moved(&q(own)), [[vec![r#"kind == "buy""#], vec![]]]);
    stays(&q(&format!("    where day > 1\n{grouped}")));
    stays(&q(&grouped.replace("count_distinct(user_id)", "count()")));
    // Two readers.
    let twice = q(grouped).replace("query q", "query g")
        + "\nquery q:\n    from g\n    inner join steps on steps.country == g.country\n    select g.country, g.t, steps.day\n";
    stays(&twice);
}

#[test]
fn the_edit_of_a_join() {
    let file = file(&format!(
        "{LINES}{}",
        totals(&[r#"kind == "buy" and day < score and day > 2"#])
    ));
    let [item] = &file.changes("mysql")[..] else {
        panic!("one change");
    };
    let at = At::new("q", None);
    let mut ast = file.ast.clone();
    let after = with_added(&mut ast, file.script, &at, item, true).expect("the edit");
    assert!(only_adds(&ast, file.script, after, &at, item));
    assert!(!only_adds(&ast, file.script, file.script, &at, item));
    assert!(!only_adds(&ast, after, file.script, &at, item));
    assert!(file.has(&mut ast, after, item));
    assert!(!file.has(&mut ast, file.script, item));
    // Without the tests of the joined row, without the others, and with both in one conditional.
    let Change::Shared(shared) = item else {
        panic!("rule C");
    };
    let (mut one, mut other, mut all) = (shared.clone(), shared.clone(), shared.clone());
    one.own.clear();
    other.others.clear();
    all.own.append(&mut all.others);
    for fewer in [one, other, all].map(Change::Shared) {
        let after = with_added(&mut ast, file.script, &at, &fewer, true).expect("the edit");
        assert!(file.has(&mut ast, after, &fewer) && !file.has(&mut ast, after, item));
    }
}

#[test]
fn the_check_of_a_join_refuses_what_the_law_does_not_give() {
    let good = r#"kind == "buy" and day > 2"#;
    let file = file(&format!(
        "{LINES}{}",
        totals(&[good, r#"day > 2 and kind == "buy""#])
    ));
    let Some(Change::Shared(item)) = file.changes("postgres").pop() else {
        panic!("a test of the JOIN");
    };
    let holds = |item: Shared<Relation>| file.holds(&Change::Shared(item));
    assert!(holds(item.clone()));
    let none = Shared {
        own: Vec::new(),
        others: Vec::new(),
        ..item.clone()
    };
    assert!(!holds(none));
    let elsewhere = Shared {
        joined: "users".to_owned(),
        ..item.clone()
    };
    assert!(!holds(elsewhere));
    // A test that one of the two aggregates alone asks for, from a query where both do.
    let one = totals(&[good, r#"kind == "buy""#]);
    let both = totals(&[good, good]).replace("query q", "query other");
    let file = self::file(&format!("{LINES}{both}\n{one}"));
    let from = |name: &str| match file.changes_of(name, "postgres").pop() {
        Some(Change::Shared(item)) => item,
        _ => panic!("a test of the JOIN"),
    };
    let (one, both) = (from("q"), from("other"));
    let item = Shared {
        relation: one.relation.clone(),
        ..both
    };
    assert!(file.holds(&Change::Shared(one)) && !file.holds(&Change::Shared(item)));
}

/// A server that joins other rows also computes other rows of the relations below, so nothing that
/// they compute can fail, whether a test reads it or not.
#[test]
fn a_test_of_what_a_relation_computes() {
    let over = |some: &str, condition: &str| {
        let q = totals(&[condition]).replace("join lines on lines", "join some on some");
        moved(&format!("{some}\n{q}"))
    };
    let some = |day: &str| {
        format!("query some:\n    from lines\n    select user_id, kind, day = {day}, price\n")
    };
    let both = r#"kind == "buy" and day > 3"#;
    let kind = r#"kind == "buy""#;
    let all = vec![kind.to_owned(), "day > 3".to_owned()];
    for fine in [
        "day",
        "coalesce(day, 0)",
        "len(kind)",
        "3 if day is None else day",
    ] {
        assert_eq!(over(&some(fine), both), [[all.clone(), vec![]]], "{fine}");
        // Where the authored `on` has it, a test moves beside it.
        let q = totals(&[kind]).replace("lines", "some");
        let q = q.replace("some.user_id == ", "some.day > 3 and some.user_id == ");
        assert_eq!(moved(&format!("{}\n{q}", some(fine))).len(), 1, "{fine}");
    }
    let below = |day: &str, shown: &str| {
        let base = some(day).replace("query some", "query base");
        format!("{base}\n{}", some(shown).replace("from lines", "from base"))
    };
    for fails in ["10 / day", "day * 2", "coalesce(10 / day, 0)"] {
        for some in [some(fails), below(fails, "day"), below("day", fails)] {
            assert!(over(&some, both).is_empty(), "{some}");
            assert!(over(&some, kind).is_empty(), "{some}");
        }
    }
    // It tests more rows as well.
    let picked = |test: &str| some("day").replace("lines\n", &format!("lines\n    where {test}\n"));
    assert_eq!(over(&picked("day != 3"), both).len(), 1);
    assert!(over(&picked("10 / day > 1"), both).is_empty());
    // So is the `on`.
    let keys = |on: &str| {
        let q = totals(&[kind]);
        moved(&q.replace("lines.user_id == users.user_id", on)).len()
    };
    assert_eq!(keys("lines.day == users.score"), 1);
    assert_eq!(keys("lines.day * 2 == users.score"), 0);
    assert_eq!(keys("lines.day == users.score and lines.day * 2 > 1"), 0);
    // Groups are rows as well.
    let groups = |day: &str| {
        format!(
            "query some:\n    from lines\n    group by user_id, kind\n    select user_id, kind, day = {day}, price = max(price)\n"
        )
    };
    for fine in ["count()", "min(day)", "count_distinct(day)"] {
        assert_eq!(over(&groups(fine), both), [[all.clone(), vec![]]], "{fine}");
    }
    for fails in ["sum(day)", "max(day * 2)"] {
        assert!(over(&groups(fails), kind).is_empty(), "{fails}");
    }
    let having = |test: &str| format!("{}    having {test}\n", groups("count()"));
    assert_eq!(over(&having("count() > 1"), both).len(), 1);
    assert!(over(&having("sum(day) > 1"), both).is_empty());
    let latest = |test: &str| format!("{}    qualify {test}\n", some("day"));
    let first = "row_number() window(partition by user_id order by line_id)";
    assert_eq!(over(&latest(&format!("{first} == 1")), both).len(), 1);
    assert!(over(&latest(&format!("{first} * day == 1")), both).is_empty());
}

/// A server that expects fewer rows of the last JOIN can also join the inputs before it otherwise.
#[test]
fn a_left_side_of_several_inputs() {
    let query = |who: &str, between: &str, output: &str| {
        let q = totals(&[r#"kind == "buy""#]);
        let q = q.replace("    left join", &format!("{between}    left join"));
        let q = q.replace(
            "select users.user_id",
            &format!("select users.user_id{output}"),
        );
        moved(&format!("query who:\n    from users\n{who}\n{q}")).len()
    };
    let join = "    inner join who on who.user_id == users.user_id\n";
    let near = ", near = max(who.near)";
    let who = |value: &str| format!("    select user_id, near = {value}\n");
    assert_eq!(query(&who("score"), join, near), 1);
    assert_eq!(query(&who("score * 2"), join, near), 0);
    assert_eq!(query(&who("score * 2"), join, ""), 0);
    let picked = format!("    where score * 2 > 1\n{}", who("score"));
    assert_eq!(query(&picked, join, near), 0);
    let filtered = |join: &str, test: &str| {
        let q =
            totals(&[r#"kind == "buy""#]).replace("    left join", &format!("{join}    left join"));
        let q = q.replace("    group by", &format!("    where {test}\n    group by"));
        moved(&format!(
            "query who:\n    from users\n{}\n{q}",
            who("score")
        ))
        .len()
    };
    assert_eq!(filtered(join, "users.score > 1"), 1);
    assert_eq!(filtered(join, "users.score * 2 > 1"), 0);
    // It fails for each row or for none.
    assert_eq!(filtered(join, "users.since >= add_months(now(), -3)"), 1);
}

/// A server takes a test of the keys of the groups below them, from wherever it stands, and asks it
/// of the left side in the order of its plan.
#[test]
fn a_test_of_the_left_side_that_can_fail() {
    let lookup = "score * 2 > 1 and user_id == 3";
    let fine = "score > 1 and user_id == 3";
    let total = |rest: &str| {
        let q = totals(&[r#"kind == "buy""#]);
        let q = q.replace("group by users.user_id", "group by users.user_id, score");
        q.replace("select users.user_id", "select users.user_id, score") + rest
    };
    let keeps = |query: &dyn Fn(&str) -> String| {
        assert_eq!(moved(&query(fine)).len(), 1, "{}", query(fine));
        stays(&query(lookup));
    };
    let of = |test: &str| test.replace("user_id", "users.user_id");
    keeps(&|test| {
        let who =
            format!("query who:\n    from users\n    where {test}\n    select user_id, score\n");
        format!(
            "{who}\n{}",
            totals(&[r#"kind == "buy""#]).replace("users", "who")
        )
    });
    keeps(&|test| {
        let steps = STEPS.replace("select users.user_id", "select users.user_id, score");
        let test = format!("    where {test}\n");
        format!(
            "{steps}query q:\n    from steps\n{test}    group by country\n    select country, n = count(spent)\n"
        )
    });
    keeps(&|test| total(&format!("    having {}\n", of(test))));
    let more = |rest: &str| total("").replace("query q", "query g") + rest;
    let above = |rest: &str| more(&format!("\nquery q:\n    from g\n{rest}"));
    keeps(&|test| above(&format!("    where {test}\n    select user_id, t0\n")));
    keeps(&|test| {
        above(&format!(
            "    group by user_id, score\n    select user_id, n = max(t0)\n    having {test}\n"
        ))
    });
    keeps(&|test| {
        let on = test
            .replace("score", "g.score")
            .replace("user_id", "g.user_id");
        above(&format!(
            "    inner join lines on lines.user_id == g.user_id and {on}\n    select g.user_id, t0\n"
        ))
    });
    // What the relation above computes of the keys stands below the groups too.
    let shown = |test: &str| {
        let shown = "query h:\n    from g\n    select user_id, twice = score * 2, t0\n";
        more(&format!(
            "\n{shown}\nquery q:\n    from h\n    where {test}\n    select user_id, t0\n"
        ))
    };
    assert_eq!(moved(&shown("user_id == 3")).len(), 1);
    stays(&shown("twice > 1 and user_id == 3"));
    // One test alone of a table too, and one of the totals.
    let test = "score * 2 > 1";
    assert_eq!(moved(&above("    select user_id, t0\n")).len(), 1);
    stays(&above(&format!(
        "    where {test}\n    select user_id, t0\n"
    )));
    stays(&above("    where 10 / t0 > 1\n    select user_id, t0\n"));
    stays(&total("    having 10 / t0 > 1\n"));
}

/// Groups that a server computes in another way can also bring another plan of the JOIN that reads
/// them, which reads its other inputs, and compares its keys, for other rows.
#[test]
fn a_reader_that_joins_the_groups() {
    let groups = totals(&[r#"kind == "buy""#])
        .replace("query q", "query g")
        .replace("group by users.user_id", "group by users.user_id, score")
        .replace("select users.user_id", "select users.user_id, score");
    let above = |rest: &str| moved(&format!("{groups}\n{rest}")).len();
    let join = |on: &str, test: &str| {
        above(&format!(
            "query q:\n    from g\n    left join lines on lines.user_id == g.user_id{on}\n    where {test}\n    select g.user_id, t0\n"
        ))
    };
    assert_eq!(join("", "lines.day > 1 and lines.user_id == 3"), 1);
    assert_eq!(join("", "lines.day * 2 > 1 and lines.user_id == 3"), 0);
    assert_eq!(join("", "lines.day * 2 > 1"), 0);
    assert_eq!(join(" and lines.day == g.score", "lines.day > 1"), 1);
    assert_eq!(join(" and lines.day == g.score * 2", "lines.day > 1"), 0);
    // It computes the groups only as far as the JOIN asks for them.
    assert_eq!(join("", "t0 > 1 and lines.day > 1"), 1);
    assert_eq!(join("", "10 / t0 > 1"), 0);
    let of = |shown: &str, on: &str| {
        above(&format!(
            "query h:\n    from g\n    select user_id, more = {shown}\n\nquery q:\n    from users\n    left join h on h.user_id == users.user_id{on}\n    select users.user_id, h.more\n"
        ))
    };
    assert_eq!(of("t0 * 2", ""), 1);
    let total = |total: &str| {
        let groups = groups.replace("sum(price if kind == \"buy\" else None)", total);
        assert!(groups.contains(total));
        moved(&format!(
            "{groups}\nquery q:\n    from users\n    inner join g on g.user_id == users.user_id\n    select users.user_id, g.t0\n"
        ))
        .len()
    };
    let buys = |value: &str| format!("({value} if kind == \"buy\" else None)");
    assert_eq!(total(&format!("sum{}", buys("price"))), 1);
    assert_eq!(total(&format!("count{}", buys("day * 2"))), 0);
    assert_eq!(total(&format!("max{}", buys("day"))), 1);
    assert_eq!(total(&format!("max{}", buys("day * 2"))), 0);
    assert_eq!(total(&format!("sum{}", buys("day"))), 0);
    let either = "(price if day > 1 else day)";
    assert_eq!(total(&format!("sum{}", buys(either))), 0);
    assert_eq!(of("10 / t0", " and h.more == users.score"), 0);
    assert_eq!(of("t0", " and h.more == users.score"), 1);
    assert_eq!(of("coalesce(10 / t0, 0)", ""), 0);
    // A test further up is one of the JOIN.
    let further = |test: &str| {
        above(&format!(
            "query j:\n    from g\n    inner join lines on lines.user_id == g.user_id\n    select g.user_id, t0, day\n\nquery q:\n    from j\n    where {test}\n    select user_id, day\n"
        ))
    };
    assert_eq!(further("t0 > 1"), 1);
    assert_eq!(further("10 / t0 > 1"), 0);
    // Another input picks its rows itself.
    let other = |test: &str| {
        above(&format!(
            "query o:\n    from users\n    where {test}\n    select user_id\n\nquery q:\n    from g\n    inner join o on o.user_id == g.user_id\n    select g.user_id, t0\n"
        ))
    };
    assert_eq!(other("score > 1"), 1);
    assert_eq!(other("score * 2 > 1"), 0);
    // An `any(...)` that has to hold is one more input, and a server makes a JOIN of others too.
    let asks = |test: &str| {
        let any = |test: &str| format!("any(line.user_id == g.user_id{test} for line in lines)");
        let test = test.replace("DAY", &any(" and line.day * 2 > 1"));
        let test = test.replace("ANY", &any(""));
        above(&format!(
            "query q:\n    from g\n{test}    select user_id, t0\n"
        ))
    };
    assert_eq!(asks("    where ANY\n"), 1);
    for fails in [
        "    where DAY\n",
        "    where not DAY\n",
        "    where t0 > 1 or DAY\n",
        "    let found = DAY\n    where found\n",
        "    let found = DAY\n    where not found\n",
    ] {
        assert_eq!(asks(fails), 0, "{fails}");
    }
}

/// MySQL computes all groups that something reads alone, and PostgreSQL those that a page asks for.
#[test]
fn a_page_of_totals_that_can_fail() {
    let changes = |groups: &str, rest: &str| {
        let file = file(&format!("{LINES}{groups}\n{rest}"));
        ["postgres", "mysql"].map(|dialect| file.changes(dialect).len())
    };
    let page = "    order by t0, g.user_id\n    limit 3\n";
    let of = |total: &str, rest: &str| {
        let groups = totals(&[r#"kind == "buy""#]).replace("sum(price", total);
        let groups = groups.replace("query q", "query g");
        changes(&groups, &format!("query q:\n    from g\n{rest}{page}"))
    };
    let alone = "    select g.user_id, t0\n";
    assert_eq!(of("sum(price", alone), [1, 1]);
    assert_eq!(of("sum(day", alone), [0, 1]);
    let joined = "    inner join users on users.user_id == g.user_id\n    select g.user_id, t0\n";
    assert_eq!(of("sum(price", joined), [1, 1]);
    assert_eq!(of("sum(day", joined), [0, 0]);
    // It can stop as well where the page is that of the groups.
    let own = totals(&[r#"kind == "buy""#]) + "    order by user_id\n    limit 3\n";
    assert_eq!(changes(&own, ""), [0, 1]);
    assert_eq!(changes(&own.replace("sum(price", "sum(day"), ""), [0, 0]);
}

#[test]
fn relations_that_each_read_one_twice() {
    let query = |steps: usize, lets: usize| {
        let mut text = STEPS.replace("query steps", "query r0");
        text = text.replace(", day, lines.kind", r#", c = lines.kind == "buy""#);
        for step in 1..=steps {
            text += &format!("query r{step}:\n    from r{}\n", step - 1);
            let mut last = "c".to_owned();
            for place in 0..lets {
                text += &format!("    let a{place} = {last} or {last}\n");
                last = format!("a{place}");
            }
            text += &format!("    select country, day = 1, spent, c = {last}\n\n");
        }
        let q = "    group by country\n    select country, n = count(1 if c else None)\n";
        format!("{text}query q:\n    from r{steps}\n{q}")
    };
    assert_eq!(moved(&query(2, 2)).len(), 1);
    // More than 2 to the 20th comparisons.
    stays(&query(4, 5));
    // One without a `let`: each relation shows a test that reads that of the one below twice.
    let wide = query(6, 0).replace(", c = c\n", ", c = (c or c) or (c or c)\n");
    stays(&wide);
}

/// A constant with a type stands in the program as another node wherever it is read.
#[test]
fn a_test_with_a_typed_constant() {
    for (constant, test) in [
        (r#"Date = "2026-01-01""#, "sent >= edge"),
        (r#"Timestamp = "2026-01-01 00:00:00""#, "time < edge"),
        ("Float = 0.1", "rate > edge"),
        ("Decimal(12, 2) = 1.5", "stamp_id > edge"),
        ("Int = 3", "stamp_id != edge"),
        (r#"Text = "buy""#, "kind == edge"),
        ("Bool = True", "(stamp_id > 1) == edge"),
    ] {
        let query = totals(&[test, &format!("kind == \"buy\" and {test}")]);
        let query = query
            .replace("lines", "stamps")
            .replace("price", "stamp_id");
        let changes = file(&format!("{LINES}edge: {constant}\n\n{query}")).changes("postgres");
        assert!(matches!(&changes[..], [Change::Shared(_)]), "{constant}");
    }
    let total = |edge: &str, value: &str| {
        let q = totals(&[r#"kind == "buy""#]).replace("price if", &format!("{value} * edge if"));
        let file = file(&format!("{LINES}edge: {edge}\n\n{q}"));
        file.changes("postgres").len()
    };
    assert_eq!(total("Decimal(4, 2) = 1.19", "price"), 1);
    assert_eq!(total("Float = 1.19", "day"), 0);
}
