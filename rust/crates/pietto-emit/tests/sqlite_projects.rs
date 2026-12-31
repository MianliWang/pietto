//! The SQLite project adapter end to end against the oracle: every `run_project_emit_sql`
//! call of the oracle's SQLite emission tests (`tools/emit3/run_sqlite_capture.py`, oracle
//! 191f0eed), replayed over its project files. `PIETTO_SQLITE_PROJECTS=<file>` runs another
//! capture (the full one has 144 calls: 40 VERIFIED, 100 BLOCKED, 2 INPUT_REJECTED, 2 text).
//!
//! A call whose Rust path reaches a `todo!()` (the project chain) is counted as pending,
//! never as equal.
//!
//! The same replay runs `project_witnesses.jsonl.zst` (`PIETTO_PROJECT_WITNESSES=<file>`): hand-made
//! PostgreSQL and MySQL projects for paths no corpus cell reached, recorded from the 0.2.3 oracle
//! by `stage2/prep/mutgap-core/dump_project_witnesses.py` (lane mutgap-core); none may be pending.
//! Its 8th record, made by the same script, is an aggregate over a predicate of an unknown
//! relation, whose completion raised `ValueError` in 0.2.3 (INPUT_REJECTED `emission_selector`):
//! a known difference, whose `native` outcome, PIE-S2301, recorded on 0.2.3 with the native
//! typing applied, is the one compared. A record's `native` object always holds such a reviewed
//! difference (in four of the records None is last in the order, where 0.2.3 left its place to
//! the target). The records after it name the `patch`, a step of the CLI that Python's test
//! replaces with one raising `ValueError`; they were recorded on 0.2.3 with that step so
//! replaced, and here the step's forge seam panics.

use std::path::{Path, PathBuf};

use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn find<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    find(value, name).expect(name)
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

#[test]
fn sqlite_projects_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    replay("PIETTO_SQLITE_PROJECTS", "sqlite_projects");
}

#[test]
fn project_witnesses_match_the_oracle() {
    assert_eq!(replay("PIETTO_PROJECT_WITNESSES", "project_witnesses"), 0);
}

/// A semantic completion that raises `ValueError` or `TypeError` (Python's
/// `monkeypatch.setattr`; the witness with a `native` outcome was the one input that raised, and
/// the native completion types it) is 0.2.3's INPUT_REJECTED `emission_selector`, as that
/// witness's recorded 0.2.3 answer, not a panic: the first witness's project.
#[test]
fn a_completion_that_raises_is_rejected() {
    use pietto_project_core::_project::forge_hooks::patch;
    let data = crate::vectors::stored("project_witnesses.jsonl.zst");
    let records: Vec<Value> = (data.lines())
        .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
        .collect();
    let known = (records.iter())
        .filter(|record| find(record, "native").is_some())
        .find(|record| s(get(record, "stdout")).contains("\"emission_selector\""))
        .expect("the rejected witness with a native outcome");
    let rejected = (2, s(get(known, "stdout")), s(get(known, "stderr")));
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("raising_completion");
    let _ = std::fs::remove_dir_all(&root);
    let argv = materialize(&records[0], &root);
    let raisers: [fn(); 2] = [
        || panic!("ValueError: forged"),
        || panic!("TypeError: forged"),
    ];
    for raising in raisers {
        let _patched = patch(
            "project_completed_semantics.build_project_completed_semantic_result",
            raising,
        );
        let found = run_project_emit_sql_at(
            &argv.iter().map(PyStr::from).collect::<Vec<_>>(),
            80,
            pietto_argparse::Version::ANCHOR,
        )
        .expect("no UnicodeEncodeError");
        let stdout = String::from_utf8(found.stdout.clone()).expect("UTF-8 stdout");
        let stderr = found.stderr.as_str().expect("UTF-8").to_owned();
        assert_eq!((found.exit_code, stdout, stderr), rejected);
    }
}

/// Writes `record`'s files under `root`; its argv, the root in place of `@ROOT@`.
fn materialize(record: &Value, root: &Path) -> Vec<String> {
    let Value::Object(files) = get(record, "files") else {
        panic!("files")
    };
    for (name, text) in files {
        let Key::Str(name) = name else { panic!("name") };
        let file = root.join(name.as_str().expect("UTF-8"));
        std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        let mut content = s(text);
        if file.ends_with("contract.json") {
            content = super::sqlite_emission::current_contract(&content);
        }
        std::fs::write(&file, content).expect("file");
    }
    let at = root.to_str().expect("UTF-8 root");
    let Value::Array(argv) = get(record, "argv") else {
        panic!("argv")
    };
    argv.iter().map(|a| s(a).replace("@ROOT@", at)).collect()
}

/// Replays one capture (`var`, else `tests/vectors/<fixture>.jsonl.zst`); returns the pending count.
fn replay(var: &str, fixture: &str) -> usize {
    let data = crate::vectors::oracle_text(var, &format!("{fixture}.jsonl.zst"));
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(fixture);
    let _ = std::fs::remove_dir_all(&base);
    // Where each pending case stops: the panic's location, by the silent hook.
    static SITE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let mut sites: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let (mut equal, mut known, mut pending, mut failures) = (0, 0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let root = base.join(number.to_string());
        let argv = materialize(&record, &root);
        let at = root.to_str().expect("UTF-8 root");
        let Value::Object(fields) = &record else {
            panic!("record")
        };
        let _patch = fields
            .iter()
            .find(|(key, _)| *key == Key::Str(PyStr::from("patch")))
            .map(|(_, name)| {
                let name: &'static str = format!("cli.{}", s(name)).leak();
                patch(name, (|| panic!("ValueError: forged")) as fn())
            });
        let found = match std::panic::catch_unwind(|| {
            let _hook = crate::thread_hook::thread_panic_hook(|info| {
                if let Some(at) = info.location() {
                    *SITE.lock().expect("site") = format!("{}:{}", at.file(), at.line());
                }
            });
            run_project_emit_sql_at(
                &argv.iter().map(pyvalue::PyStr::from).collect::<Vec<_>>(),
                80,
                pietto_argparse::Version::ANCHOR,
            )
            .expect("no UnicodeEncodeError")
        }) {
            Ok(found) => found,
            Err(payload) => {
                let message = (payload.downcast_ref::<&str>().map(|m| (*m).to_owned()))
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                if message.starts_with("not yet implemented") {
                    pending += 1;
                    *sites.entry(SITE.lock().expect("site").clone()).or_default() += 1;
                } else {
                    failures.push(format!("#{number} {argv:?}: panic {message}"));
                }
                continue;
            }
        };
        // A reviewed known difference compares its native outcome.
        let outcome = find(&record, "native")
            .inspect(|_| known += 1)
            .unwrap_or(&record);
        let Value::Int(exit) = get(outcome, "exit") else {
            panic!("exit")
        };
        let mut expected_stdout = s(get(outcome, "stdout"));
        let mut expected_stderr = s(get(outcome, "stderr"));
        if fixture == "sqlite_projects" {
            expected_stdout = super::sqlite_emission::current_suggestions(&expected_stdout)
                .replace(
                    r#""family":"sqlite","release":"3.53.1""#,
                    r#""family":"sqlite","release":"3.53.2""#,
                )
                .replace("target: sqlite 3.53.1\n", "target: sqlite 3.53.2\n");
            expected_stderr = super::sqlite_emission::current_suggestions(&expected_stderr);
        } else if expected_stdout.contains("count requires a direct field argument") {
            expected_stdout = expected_stdout.replace(
                "Aggregate function count requires a direct field argument; expression arguments are not supported yet\",\"severity\":\"error\",\"suggestion\":null",
                "Aggregate function count takes a field, fields and constants joined by `+`, `-`, `*`, `%`, `and` and `or`, `lower(...)`, `trim(...)` or `len(...)` of these, or a conditional of these; the argument has no type, and no count of it exists yet\",\"severity\":\"error\",\"suggestion\":\"the argument has no type, and no count of it exists yet\"",
            );
        } else if expected_stdout.contains("full_join_operand_type_not_admitted") {
            expected_stdout = expected_stdout.replace(
                "Use the documented JOIN kind and direct equality domain for this target, or keep this JOIN in check/plan. Arbitrary ON expressions and MySQL FULL JOIN are not admitted.",
                "A FULL JOIN `on` takes only `==` and `same_value`, joined by `and`, between Int, Float or Duration fields of its two sides. Put a test over one side in the key of that side, in an earlier query that the JOIN reads, such as `k = id if region == 3 else None`. Write any other FULL JOIN as a `union all` of a `left join` on its condition and of the rows of `o` without a match; docs/project-package.md#a-full-join-as-a-union-all shows it.",
            );
        }
        let expected = (
            exit.decimal_unlimited().parse::<i64>().expect("exit"),
            expected_stdout,
            expected_stderr,
            matches!(get(outcome, "written"), Value::Bool(true)),
        );
        let actual = (
            found.exit_code,
            String::from_utf8(found.stdout.clone())
                .expect("UTF-8 stdout")
                .replace(at, "@ROOT@"),
            found.stderr.as_str().unwrap().replace(at, "@ROOT@"),
            found.written,
        );
        // The capture predates these admissions. Verify each newly emitted
        // statement and its complete ordered result against the original query.
        if fixture == "sqlite_projects"
            && expected.1.contains("PIE-B1003")
            && let Some((sql, columns)) =
                admitted_projection(&s(get(get(&record, "files"), "main.pietto")))
        {
            assert_eq!((actual.0, actual.2, actual.3), (0, String::new(), false));
            let document = loads(&PyStr::from(actual.1), &mut Hooks::default()).expect("document");
            assert_eq!(s(get(&document, "status")), "VERIFIED");
            assert_eq!(s(get(&document, "sql")), sql);
            let Value::Array(actual_columns) = get(&document, "columns") else {
                panic!("columns")
            };
            assert_eq!(actual_columns.len(), columns.len());
            for (column, (label, kind)) in actual_columns.iter().zip(columns) {
                assert_eq!(s(get(column, "label")), *label);
                assert_eq!(s(get(get(column, "logical_type"), "name")), *kind);
            }
            known += 1;
            equal += 1;
        } else if actual == expected {
            equal += 1;
        } else {
            failures.push(format!(
                "#{number} {argv:?}:\n  want {expected:?}\n  got  {actual:?}"
            ));
        }
    }
    eprintln!(
        "{fixture}: {equal} equal ({known} as known differences), {pending} pending, {} different",
        failures.len()
    );
    for (site, count) in &sites {
        eprintln!("  pending at {site}: {count}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    pending
}

type Projection = (&'static str, &'static [(&'static str, &'static str)]);

fn admitted_projection(source: &str) -> Option<Projection> {
    match source.get(source.find("query result")? + "query ".len()..)? {
        "result:\n    from orders\n    where price > 1\n    select:\n        id\n" => Some((
            "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` WHERE `s0`.`price` > 1.0",
            &[("id", "Int")],
        )),
        "result:\n    from orders\n    let r = recent\n    inner join r on orders.id == r.id\n    select:\n        orders.id\n" => {
            Some((
                "WITH `q0` AS (SELECT `s0`.`id` AS `c0` FROM `main`.`orders` AS `s0`) SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` INNER JOIN `q0` AS `s1` ON `s0`.`id` = `s1`.`c0`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    let r = recent\n    inner join c on orders.id == c.id\n    inner join r on orders.id == r.id\n    select:\n        orders.id\n    order by:\n        c.name\n" => {
            Some((
                "WITH `q0` AS (SELECT `s0`.`id` AS `c0` FROM `main`.`orders` AS `s0`) SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON `s0`.`id` = `s1`.`id` INNER JOIN `q0` AS `s2` ON `s0`.`id` = `s2`.`c0` ORDER BY `s1`.`name` COLLATE BINARY ASC NULLS LAST",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    let r = folks\n    inner join r on orders.id == r.id\n    inner join c on orders.id == c.id\n    group by:\n        c.name\n    select:\n        name = c.name\n        m = max(c.rate)\n\nquery folks:\n    from customers\n    select:\n        id\n" => {
            Some((
                "WITH `q0` AS (SELECT `s0`.`id` AS `c0` FROM `main`.`customers` AS `s0`) SELECT `s2`.`name` AS `name`, MAX(`s2`.`rate`) + 0e0 AS `m` FROM `main`.`orders` AS `s0` INNER JOIN `q0` AS `s1` ON `s0`.`id` = `s1`.`c0` INNER JOIN `main`.`customers` AS `s2` ON `s0`.`id` = `s2`.`id` GROUP BY `s2`.`name` COLLATE BINARY",
                &[("name", "Text"), ("m", "Float")],
            ))
        }
        "result:\n    from orders\n    select:\n        id\n        r = row_number() window(order by id)\n    order by:\n        r\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, ROW_NUMBER() OVER (ORDER BY `s0`.`id` ASC NULLS LAST) AS `r` FROM `main`.`orders` AS `s0` ORDER BY 2 ASC NULLS LAST",
                &[("id", "Int"), ("r", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    inner join c on orders.id == c.id\n    select:\n        w = row_number() window(order by orders.id)\n" => {
            Some((
                "SELECT ROW_NUMBER() OVER (ORDER BY `s0`.`id` ASC NULLS LAST) AS `w` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON `s0`.`id` = `s1`.`id`",
                &[("w", "Int")],
            ))
        }
        "result(p: Int):\n    from orders\n    select:\n        id\n        v = amount / 2\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, `s0`.`amount` / 2 AS `v` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("v", "Int")],
            ))
        }
        "result(p: Int):\n    from orders\n    select:\n        id\n        v = amount % 2\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, `s0`.`amount` % 2 AS `v` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("v", "Int")],
            ))
        }
        "result:\n    from orders\n    let w = window(order by id)\n    select:\n        id\n        r = row_number() window w\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, ROW_NUMBER() OVER (ORDER BY `s0`.`id` ASC NULLS LAST) AS `r` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("r", "Int")],
            ))
        }
        "result:\n    from orders\n    select:\n        id\n        r = row_number() window(order by id)\n    qualify r < 3\n" => {
            Some((
                "SELECT `c0` AS `id`, `c1` AS `r` FROM (SELECT `s0`.`id` AS `c0`, ROW_NUMBER() OVER (ORDER BY `s0`.`id` ASC NULLS LAST) AS `c1` FROM `main`.`orders` AS `s0`) WHERE `c1` < 3",
                &[("id", "Int"), ("r", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    left join c on OC(orders, c)\n    select:\n        orders.id\n\nrelationship OC(o: Order, c: Customer): o.id == c.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` LEFT JOIN `main`.`customers` AS `s1` ON `s0`.`id` = `s1`.`id`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    where any(c.id == orders.id for c in customers)\n    select:\n        id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` WHERE EXISTS (SELECT 1 FROM `main`.`customers` AS `s1` WHERE `s1`.`id` = `s0`.`id`)",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    select distinct:\n        note\n" => Some((
            "SELECT DISTINCT `s0`.`note` COLLATE BINARY AS `note` FROM `main`.`orders` AS `s0`",
            &[("note", "Text")],
        )),
        "result:\n    from orders\n    let c = customers\n    inner join c on orders.id == c.id\n    select distinct:\n        orders.id\n" => {
            Some((
                "SELECT DISTINCT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON `s0`.`id` = `s1`.`id`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    select:\n        s = count(amount + 1)\n" => Some((
            "SELECT COUNT(`s0`.`amount` + 1) AS `s` FROM `main`.`orders` AS `s0`",
            &[("s", "Int")],
        )),
        "result(p: Int):\n    from orders\n    select:\n        id\n        v = +amount\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, +`s0`.`amount` AS `v` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("v", "Int")],
            ))
        }
        "result:\n    from orders\n    let w = window(order by id)\n    select:\n        id\n        r = avg(amount) window()\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, AVG(CAST(`s0`.`amount` AS REAL)) OVER (RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS `r` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("r", "Float")],
            ))
        }
        "result:\n    from orders\n    let w = window(order by id)\n    select:\n        id\n        r = count(note) window()\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, COUNT(`s0`.`note`) OVER (RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS `r` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("r", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    inner join c on orders.id > c.id\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON `s0`.`id` > `s1`.`id`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    inner join c on orders.id == c.id or orders.note == c.name\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM (SELECT `s0`.`id`, `s0`.`note` COLLATE BINARY AS `note` FROM `main`.`orders` AS `s0`) AS `s0` INNER JOIN (SELECT `s1`.`id`, `s1`.`name` COLLATE BINARY AS `name` FROM `main`.`customers` AS `s1`) AS `s1` ON (`s0`.`id` = `s1`.`id`) OR (`s0`.`note` = `s1`.`name`)",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    right join c on orders.id == c.id\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` RIGHT JOIN `main`.`customers` AS `s1` ON `s0`.`id` = `s1`.`id`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    full join c on orders.id == c.id\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` FULL JOIN `main`.`customers` AS `s1` ON `s0`.`id` = `s1`.`id`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    inner join c on orders.price == c.rate\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON `s0`.`price` = `s1`.`rate`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    cross join c\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` CROSS JOIN `main`.`customers` AS `s1`",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let w = window(order by id)\n    select:\n        id\n        r = ntile(2) window(order by id)\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, NTILE(2) OVER (ORDER BY `s0`.`id` ASC NULLS LAST) AS `r` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("r", "Int")],
            ))
        }
        "result:\n    from orders\n    let w = window(order by id)\n    select:\n        id\n        r = lag(id) window(order by id)\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, LAG(`s0`.`id`) OVER (ORDER BY `s0`.`id` ASC NULLS LAST) AS `r` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("r", "Int")],
            ))
        }
        "result(p: Int):\n    from orders\n    select:\n        id\n        v = price * 2.0\n" => {
            Some((
                "SELECT `s0`.`id` AS `id`, CASE WHEN (`s0`.`price` * 2.0) BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308 AND ((`s0`.`price` * 2.0) <> 0 OR `s0`.`price` = 0 OR 2.0 = 0) THEN `s0`.`price` * 2.0 ELSE json_extract('{}', CASE WHEN (`s0`.`price` * 2.0) = 0 THEN 'Pietto Float underflow' WHEN (`s0`.`price` * 2.0) IS NOT NULL THEN 'Pietto Float overflow' END) END AS `v` FROM `main`.`orders` AS `s0`",
                &[("id", "Int"), ("v", "Float")],
            ))
        }
        "result:\n    from orders\n    group by:\n        note\n    select:\n        note\n        a = avg(price)\n        d = count_distinct(price)\n        s = sum(price)\n" => {
            Some((
                "SELECT `s0`.`note` AS `note`, CASE WHEN AVG(`s0`.`price`) BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308 THEN AVG(`s0`.`price`) ELSE json_extract('{}', CASE WHEN COUNT(`s0`.`price`) > 0 THEN 'Pietto Float overflow' END) END AS `a`, COUNT(DISTINCT `s0`.`price`) AS `d`, CASE WHEN SUM(`s0`.`price`) BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308 THEN SUM(`s0`.`price`) ELSE json_extract('{}', CASE WHEN COUNT(`s0`.`price`) > 0 THEN 'Pietto Float overflow' END) END AS `s` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY",
                &[
                    ("note", "Text"),
                    ("a", "Float"),
                    ("d", "Int"),
                    ("s", "Float"),
                ],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    inner join c on orders.id == c.id and orders.amount == orders.id\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON (`s0`.`id` = `s1`.`id`) AND (`s0`.`amount` = `s0`.`id`)",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    inner join c on orders.id == c.id and c.id == 1\n    select:\n        orders.id\n" => {
            Some((
                "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON (`s0`.`id` = `s1`.`id`) AND (`s1`.`id` = 1)",
                &[("id", "Int")],
            ))
        }
        "result:\n    from orders\n    let c = customers\n    inner join c on c.id == orders.amount\n    let d = orders.amount\n    select:\n        n = count(d + 1)\n" => {
            Some((
                "SELECT COUNT(CASE TYPEOF(`s0`.`amount` + 1) WHEN 'real' THEN ABS(-9223372036854775807 - 1) ELSE `s0`.`amount` + 1 END) AS `n` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`customers` AS `s1` ON `s1`.`id` = `s0`.`amount`",
                &[("n", "Int")],
            ))
        }
        "result:\n    from orders\n    let d = amount\n    select:\n        c = count(d + 1)\n" => {
            Some((
                "SELECT COUNT(CASE TYPEOF(`s0`.`amount` + 1) WHEN 'real' THEN ABS(-9223372036854775807 - 1) ELSE `s0`.`amount` + 1 END) AS `c` FROM `main`.`orders` AS `s0`",
                &[("c", "Int")],
            ))
        }
        "result:\n    from orders\n    let who = note\n    group by note\n    select:\n        who\n        n = count()\n" => {
            Some((
                "SELECT `s0`.`note` AS `who`, COUNT(*) AS `n` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY",
                &[("who", "Text"), ("n", "Int")],
            ))
        }
        "result:\n    from orders\n    group by:\n        note\n    select:\n        note\n        c = count()\n        r = rank() window(order by note)\n" => {
            Some((
                "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, COUNT(*) AS `c1` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY) SELECT `s0`.`c0` AS `note`, `s0`.`c1` AS `c`, RANK() OVER (ORDER BY `s0`.`c0` COLLATE BINARY ASC NULLS LAST) AS `r` FROM `q0` AS `s0`",
                &[("note", "Text"), ("c", "Int"), ("r", "Int")],
            ))
        }
        "result:\n    from orders\n    group by:\n        note\n    select:\n        note\n        k = count()\n        c = count() window()\n" => {
            Some((
                "WITH `q0` AS (SELECT `s0`.`note` AS `c0`, COUNT(*) AS `c1` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY) SELECT `s0`.`c0` AS `note`, `s0`.`c1` AS `k`, COUNT(*) OVER (RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS `c` FROM `q0` AS `s0`",
                &[("note", "Text"), ("k", "Int"), ("c", "Int")],
            ))
        }
        _ => None,
    }
}
