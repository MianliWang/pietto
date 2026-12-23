//! `tests/test_sql_sqlite_project_emission.py` (base `c32efdd`). The projects are the ones each
//! Python test wrote with `sqlite.write`, recorded in `tests/fixtures/forge_l5fp_emit1_sqlite.jsonl`
//! by `stage2/prep/l5fp-emit1/dump_sqlite_projects.py`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::LiteralValue;
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project, serialize_emission};
use pietto_emit::_project::project_sqlite_emission::{
    SQLiteArtifact, SQLiteEmission, verify_artifact,
};
use pietto_emit::_project::project_sqlite_sql::SQLiteExpression as E;
use pietto_emit::_project::project_sqlite_sql::*;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use crate::forge::{field, text};

/// The recorded project of one test, written to a fresh directory, and its emission.
fn emitted(function: &str) -> Arc<SQLiteEmission> {
    emitted_with(function, None)
}

fn emitted_with(function: &str, query: Option<&str>) -> Arc<SQLiteEmission> {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/forge_l5fp_emit1_sqlite.jsonl"
    );
    let test = format!("tests/test_sql_sqlite_project_emission.py::{function}");
    let data = std::fs::read_to_string(path).expect("fixture");
    let record = (data.lines())
        .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
        .find(|record| text(field(record, "test")) == test)
        .unwrap_or_else(|| panic!("no record {test}"));
    let root = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_l5fp_emit1_sqlite_{}_{}",
        std::process::id(),
        CALLS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    let Value::Object(files) = field(&record, "files") else {
        panic!("files")
    };
    for (name, body) in files {
        let Key::Str(name) = name else { panic!("name") };
        let name = name.as_str().expect("UTF-8");
        let mut content = text(body);
        if name == "main.pietto"
            && let Some(query) = query
        {
            content.truncate(content.find("query result").expect("source prefix"));
            content.push_str(query);
        }
        std::fs::write(root.join(name), content).expect("file");
    }
    let policy = (POLICIES.iter())
        .find(|(name, _)| *name == "preserve")
        .expect("preserve")
        .1;
    let (outcome, _) = emit_project(
        &PyStr::from(root.to_str().expect("UTF-8")),
        &PyStr::from("main.pietto"),
        "query",
        &PyStr::from("result"),
        "sqlite",
        &PyStr::from("contract.json"),
        policy,
        false,
    );
    let _ = std::fs::remove_dir_all(&root);
    let Outcome::SQLiteEmission(outcome) = outcome else {
        panic!("a SQLite emission")
    };
    assert!(outcome.artifact.is_some(), "{:?}", outcome.blockers);
    outcome
}

fn column(field: i64, input: i64) -> SQLiteExpression {
    SQLiteExpression::SQLiteColumn(Arc::new(SQLiteColumn {
        field,
        subject: 0,
        input,
    }))
}

fn literal(value: LiteralValue) -> SQLiteExpression {
    SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral { value, subject: 0 }))
}

fn int(digits: &str) -> SQLiteExpression {
    literal(LiteralValue::Int(
        PyInt::from_decimal(false, digits).expect("int"),
    ))
}

fn negative(operand: SQLiteExpression) -> SQLiteExpression {
    SQLiteExpression::SQLiteNegative(Arc::new(SQLiteNegative {
        operand,
        subject: 0,
    }))
}

fn aggregate(
    function: &str,
    argument: Option<SQLiteExpression>,
    collate: bool,
) -> SQLiteExpression {
    SQLiteExpression::SQLiteAggregate(Arc::new(SQLiteAggregate {
        function: function.into(),
        argument,
        second_argument: None,
        remaining_arguments: vec![],
        order_by: vec![],
        collate,
        subject: 0,
    }))
}

fn comparison(
    operator: &str,
    left: SQLiteExpression,
    right: SQLiteExpression,
    collate: bool,
) -> SQLiteExpression {
    SQLiteExpression::SQLiteComparison(Arc::new(SQLiteComparison {
        operator: operator.into(),
        left,
        right,
        collate,
        subject: 0,
    }))
}

fn result(value: SQLiteExpression, label: &str) -> Arc<SQLiteResult> {
    Arc::new(SQLiteResult {
        collate: false,
        value,
        label: label.into(),
        subject: 0,
        export: 0,
    })
}

fn labels(ast: &SQLiteSelect) -> Vec<String> {
    ast.results.iter().map(|r| r.label.clone()).collect()
}

fn texts(pairs: &[(i64, i64)]) -> BTreeSet<(i64, i64)> {
    pairs.iter().copied().collect()
}

/// `dataclasses.replace(artifact, ...)`.
fn artifact_with(
    artifact: &SQLiteArtifact,
    change: impl FnOnce(&mut SQLiteArtifact),
) -> SQLiteArtifact {
    let mut copy = SQLiteArtifact {
        checked: artifact.checked.clone(),
        arena: artifact.arena.clone(),
        contract: artifact.contract.clone(),
        policy: artifact.policy,
        source_map: artifact.source_map.clone(),
        assessment: artifact.assessment.clone(),
        ast: artifact.ast.clone(),
        subjects: artifact.subjects.clone(),
        sql: artifact.sql.clone(),
        tokens: artifact.tokens.clone(),
        document: artifact.document.clone(),
    };
    change(&mut copy);
    copy
}

/// `bytes.replace(old, new)` (every occurrence).
fn replaced(data: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        if data[at..].starts_with(old) {
            out.extend_from_slice(new);
            at += old.len();
        } else {
            out.push(data[at]);
            at += 1;
        }
    }
    out
}

/// `details(document)`: each blocker's code and subject detail.
fn details(document: &[u8]) -> Vec<(String, String)> {
    let document = loads(
        &PyStr::from(std::str::from_utf8(document).expect("UTF-8")),
        &mut Hooks::default(),
    )
    .expect("document");
    let Value::Array(blockers) = field(&document, "blockers") else {
        panic!("blockers")
    };
    (blockers.iter())
        .map(|b| {
            (
                text(field(b, "code")),
                text(field(field(b, "subject"), "detail")),
            )
        })
        .collect()
}

/// tests/test_sql_sqlite_project_emission.py::test_the_sql_ast_writes_no_comment_and_the_minimum_once
#[test]
fn test_the_sql_ast_writes_no_comment_and_the_minimum_once() {
    let (column, five) = (column(0, 0), int("5"));
    let minimum = int("9223372036854775808");
    let values = [
        negative(minimum.clone()),
        negative(negative(five.clone())),
        SQLiteExpression::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
            operator: "-".into(),
            left: column.clone(),
            right: negative(five.clone()),
            subject: 0,
        })),
        negative(SQLiteExpression::SQLiteAbs(Arc::new(SQLiteAbs {
            operand: column.clone(),
            subject: 0,
        }))),
    ];
    let results: Vec<_> = (values.into_iter().zip(["a", "b", "c", "d"]))
        .map(|(value, label)| result(value, label))
        .collect();
    let select = SQLiteSelect {
        qualify: None,
        values: Default::default(),
        distinct: None,
        table: "t".into(),
        columns: vec!["x".into()],
        results: results.clone(),
        r#where: None,
        group_by: vec![],
        having: None,
        order_by: vec![],
        limit: None,
        subject: 0,
        source: 0,
        joins: vec![],
        nested: vec![],
    };
    let (rendered, _tokens) = render(&select);
    assert_eq!(
        rendered,
        b"SELECT -9223372036854775808 AS `a`, -(-5) AS `b`, `s0`.`x` - (-5) AS `c`, \
          -ABS(`s0`.`x`) AS `d` FROM `main`.`t` AS `s0`"
    );
    let none = BTreeSet::new();
    let abcd: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
    assert!(ast_rules_hold(&select, &abcd, &none, &BTreeSet::new()));
    let a = vec!["a".to_owned()];
    let minus = negative(column.clone());
    for function in ["avg", "sum", "min", "max", "count"] {
        let mut total = select.clone();
        total.results = vec![result(aggregate(function, Some(minus.clone()), false), "a")];
        assert!(
            ast_rules_hold(&total, &a, &none, &BTreeSet::new()),
            "{function}"
        );
    }
    let quotient = |right| {
        SQLiteExpression::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
            operator: "/".into(),
            left: column.clone(),
            right,
            subject: 0,
        }))
    };
    let mut division = select.clone();
    division.results = vec![result(quotient(five), "a")];
    assert!(ast_rules_hold(&division, &a, &none, &BTreeSet::new()));
    assert!(!ast_rules_hold(
        &division,
        &a,
        &texts(&[(0, 0)]),
        &BTreeSet::new()
    ));
    let refused = [
        minimum,
        quotient(int("0")),
        negative(int("9223372036854775809")),
        aggregate("count_distinct", Some(minus), false),
    ];
    for value in refused {
        let mut changed = select.clone();
        changed.results = vec![Arc::new(SQLiteResult {
            value: value.clone(),
            ..(*results[0]).clone()
        })];
        assert!(
            !ast_rules_hold(&changed, &a, &none, &BTreeSet::new()),
            "{value:?}"
        );
    }
}

/// tests/test_sql_sqlite_project_emission.py::test_the_ast_rules_keep_each_window_to_its_tier
///
/// `replace(total, argument=SQLiteNegative(total.argument, None))` is type-enforced:
/// `SQLiteWindow.argument: Option<Arc<SQLiteColumn>>` (a window reads a column, never arithmetic).
#[test]
fn test_the_ast_rules_keep_each_window_to_its_tier() {
    let outcome = emitted("test_the_ast_rules_keep_each_window_to_its_tier");
    let ast = &outcome.artifact.as_ref().expect("artifact").ast;
    let labels = labels(ast);
    let window = |label: &str| -> SQLiteWindow {
        let values: Vec<_> = (ast.results.iter())
            .filter(|r| r.label == label)
            .map(|r| &r.value)
            .collect();
        let [SQLiteExpression::SQLiteWindow(value)] = values[..] else {
            panic!("{label}: one window")
        };
        (**value).clone()
    };
    let holds = |label: &str, value: SQLiteExpression, change: &dyn Fn(&mut SQLiteSelect)| {
        let mut changed = (**ast).clone();
        changed.results = (ast.results.iter())
            .map(|r| {
                if r.label == label {
                    Arc::new(SQLiteResult {
                        value: value.clone(),
                        ..(**r).clone()
                    })
                } else {
                    r.clone()
                }
            })
            .collect();
        change(&mut changed);
        ast_rules_hold(&changed, &labels, &texts(&[(0, 2)]), &BTreeSet::new())
    };
    let win = |w: SQLiteWindow| SQLiteExpression::SQLiteWindow(Arc::new(w));
    let same = &|_: &mut SQLiteSelect| {};
    let (rank, count, total) = (window("r"), window("k"), window("s"));
    assert!(count.frame.is_some() && total.frame.is_some());
    let sliding = Arc::new(SQLiteFrame {
        unit: "rows".into(),
        start: ("offset_preceding".into(), Some(Count::Static(1))),
        ..(**total.frame.as_ref().unwrap()).clone()
    });
    assert!(holds("s", win(total.clone()), same));
    let mut changed = count.clone();
    changed.frame = Some(sliding.clone());
    assert!(holds("k", win(changed), same));
    let mut changed = total.clone();
    changed.frame = Some(sliding.clone());
    assert!(holds("s", win(changed.clone()), same));
    changed.frame = Some(Arc::new(SQLiteFrame {
        unit: "groups".into(),
        ..(*sliding).clone()
    }));
    assert!(!holds("s", win(changed), same));
    // `count()` with no key keeps the default frame (D78.16).
    let mut whole = window("c");
    whole.partition_by = vec![];
    assert!(holds("c", win(whole.clone()), same));
    let mut changed = whole;
    changed.frame = Some(sliding);
    assert!(!holds("c", win(changed), same));
    // Navigation offsets may be zero. Positions and bucket counts start at one.
    let mut navigation = total.clone();
    navigation.function = "lag".into();
    navigation.frame = None;
    navigation.count = Some((Count::Static(0), 0));
    assert!(holds("s", win(navigation.clone()), same));
    navigation.count = Some((Count::Static(-1), 0));
    assert!(!holds("s", win(navigation.clone()), same));
    navigation.function = "nth_value".into();
    navigation.frame = total.frame.clone();
    navigation.count = None;
    assert!(!holds("s", win(navigation.clone()), same));
    navigation.count = Some((Count::Static(0), 0));
    assert!(!holds("s", win(navigation), same));
    let mut buckets = rank.clone();
    buckets.function = "ntile".into();
    buckets.count = Some((Count::Static(2), 0));
    assert!(holds("r", win(buckets.clone()), same));
    buckets.count = Some((Count::Static(0), 0));
    assert!(!holds("r", win(buckets), same));
    // A window reads a column, never arithmetic.
    assert!(total.argument.is_some());
    let mut changed = rank.clone();
    changed.frame = count.frame.clone();
    assert!(!holds("r", win(changed), same));
    let [partition] = &rank.partition_by[..] else {
        panic!("one partition key")
    };
    let mut changed = rank.clone();
    changed.partition_by = vec![Arc::new(SQLiteKey {
        collate: false,
        ..(**partition).clone()
    })];
    assert!(!holds("r", win(changed), same));
    let key = Arc::new(SQLiteKey {
        value: column(0, 0),
        collate: false,
        descending: None,
        subject: 0,
    });
    assert!(!holds("r", win(rank.clone()), &|s| s.group_by = vec![key.clone()]));
    // A window reads ungrouped rows, including rows of an admitted JOIN.
    let on = comparison("=", column(0, 1), column(0, 0), false);
    let join = Arc::new(SQLiteJoin {
        kind: "INNER".into(),
        table: ast.table.clone(),
        columns: ast.columns.clone(),
        on: Some(on),
        subject: 0,
        source: 0,
    });
    assert!(holds("r", win(rank.clone()), &|s| s.joins = vec![]));
    assert!(holds("r", win(rank), &|s| s.joins = vec![join.clone()]));
    // An aggregate rendered after every window.
    assert!(!holds("t", aggregate("count", None, false), same));
}

/// tests/test_sql_sqlite_project_emission.py::test_the_verifier_refuses_a_changed_artifact
#[test]
fn test_the_verifier_refuses_a_changed_artifact() {
    let outcome = emitted("test_the_verifier_refuses_a_changed_artifact");
    let artifact = outcome.artifact.as_ref().expect("artifact");
    assert!(verify_artifact(artifact));
    let ast = &artifact.ast;
    let changed = [
        artifact_with(artifact, |a| a.sql = replaced(&a.sql, b"DESC", b"ASC ")),
        artifact_with(artifact, |a| {
            let mut ast = (*a.ast).clone();
            ast.order_by = vec![];
            a.ast = Arc::new(ast);
        }),
        artifact_with(artifact, |a| {
            let mut ast = (*a.ast).clone();
            ast.group_by.clear();
            a.ast = Arc::new(ast);
        }),
        artifact_with(artifact, |a| a.document = replaced(&a.document, b"2", b"3")),
    ];
    for item in changed {
        let item = Arc::new(item);
        assert!(!verify_artifact(&item));
        let swapped = Outcome::SQLiteEmission(Arc::new(SQLiteEmission {
            status: outcome.status.clone(),
            diagnostics: outcome.diagnostics.clone(),
            artifact: Some(item),
            blockers: outcome.blockers.clone(),
            cli_errors: outcome.cli_errors.clone(),
            family: outcome.family.clone(),
        }));
        assert_eq!(
            details(&serialize_emission(&swapped)),
            [(
                "PIE-B1008".to_owned(),
                "internal_artifact_correspondence".to_owned()
            )]
        );
    }
    // The AST's own rules keep a HAVING to GROUP BY keys and aggregates, with COLLATE BINARY at a
    // Text comparison and a count_distinct of a Text.
    let labels = labels(ast);
    let holds = |having: SQLiteExpression, keep_groups: bool| {
        let mut changed = (**ast).clone();
        changed.having = Some(having);
        if !keep_groups {
            changed.group_by = vec![];
        }
        ast_rules_hold(&changed, &labels, &texts(&[(0, 2)]), &BTreeSet::new())
    };
    let (key, one) = (ast.group_by[0].value.clone(), int("1"));
    assert!(matches!(key, SQLiteExpression::SQLiteColumn(_)));
    let count = aggregate("count", None, false);
    let distinct = aggregate("count_distinct", Some(key.clone()), true);
    assert!(holds(comparison(">", distinct, one.clone(), false), true));
    let text_literal = literal(LiteralValue::Str("a".into()));
    let text = comparison("=", key.clone(), text_literal.clone(), true);
    assert!(holds(text.clone(), true));
    assert!(!holds(
        comparison("=", key.clone(), text_literal, false),
        true
    ));
    assert!(!holds(
        SQLiteExpression::SQLiteNot(Arc::new(SQLiteNot {
            operand: text,
            subject: 0,
        })),
        true
    ));
    assert!(!holds(
        SQLiteExpression::SQLiteIsNull(Arc::new(SQLiteIsNull {
            operand: key.clone(),
            negated: false,
            subject: 0,
        })),
        true
    ));
    let loose = aggregate("count_distinct", Some(key), false);
    assert!(!holds(comparison(">", loose, one.clone(), false), true));
    assert!(!holds(
        comparison(">", column(0, 0), one.clone(), false),
        true
    ));
    assert!(!holds(comparison(">", count, one, false), false));
}

/// tests/test_sql_sqlite_project_emission.py::test_the_verifier_refuses_a_changed_join
#[test]
fn test_the_verifier_refuses_a_changed_join() {
    let outcome = emitted("test_the_verifier_refuses_a_changed_join");
    let ast = &outcome.artifact.as_ref().expect("artifact").ast;
    let labels = labels(ast);
    let [join] = &ast.joins[..] else {
        panic!("one JOIN")
    };
    let Some(SQLiteExpression::SQLiteLogical(on)) = &join.on else {
        panic!("a logical ON")
    };
    let SQLiteExpression::SQLiteComparison(equality) = &on.left else {
        panic!("an equality")
    };
    let fields = texts(&[(0, 2), (1, 1)]);
    let holds = |change: &dyn Fn(&mut SQLiteJoin)| {
        let mut changed_join = (**join).clone();
        change(&mut changed_join);
        let mut changed = (**ast).clone();
        changed.joins = vec![Arc::new(changed_join)];
        ast_rules_hold(&changed, &labels, &fields, &BTreeSet::new())
    };
    assert!(holds(&|_| {}));
    assert!(!holds(&|j| j.kind = "CROSS".into()));
    assert!(!holds(&|j| j.on = None));
    let less = SQLiteComparison {
        operator: "<".into(),
        ..(**equality).clone()
    };
    assert!(holds(&|j| j.on = Some(SQLiteExpression::SQLiteComparison(
        Arc::new(less.clone())
    ))));
    let invalid = SQLiteComparison {
        operator: "LIKE".into(),
        ..less
    };
    assert!(!holds(&|j| j.on = Some(
        SQLiteExpression::SQLiteComparison(Arc::new(invalid.clone()))
    )));
    let reflexive = SQLiteComparison {
        right: equality.left.clone(),
        ..(**equality).clone()
    };
    assert!(!holds(&|j| j.on = Some(
        SQLiteExpression::SQLiteComparison(Arc::new(reflexive.clone()))
    )));
    for column in [column(0, 2), column(4, 1)] {
        let mut changed = (**ast).clone();
        changed.results[0] = Arc::new(SQLiteResult {
            value: column,
            ..(*ast.results[0]).clone()
        });
        assert!(!ast_rules_hold(
            &changed,
            &labels,
            &fields,
            &BTreeSet::new()
        ));
    }
}

#[test]
fn distinct_and_membership_are_bound_to_the_verified_plan() {
    let query = "query result:\n    from orders\n    where note in (\"a\", \"b\", None)\n    select distinct note\n    order by note\n";
    let outcome = emitted_with("test_the_verifier_refuses_a_changed_artifact", Some(query));
    let artifact = outcome.artifact.as_ref().expect("artifact");
    assert!(verify_artifact(artifact));
    let mut changes = Vec::new();
    let mut ast = (*artifact.ast).clone();
    assert!(ast.distinct.take().is_some());
    changes.push(ast);
    let mut ast = (*artifact.ast).clone();
    assert!(ast.results[0].collate);
    Arc::make_mut(&mut ast.results[0]).collate = false;
    changes.push(ast);
    let mut ast = (*artifact.ast).clone();
    let Some(SQLiteExpression::SQLiteMembership(test)) = &mut ast.r#where else {
        panic!("IN predicate")
    };
    Arc::make_mut(test).options.swap(0, 1);
    changes.push(ast);
    for ast in changes {
        let changed = artifact_with(artifact, |a| {
            a.ast = Arc::new(ast);
            (a.sql, a.tokens) = render(&a.ast);
        });
        assert!(!verify_artifact(&changed));
    }
}

/// A checked `Float` value has its own name in the tree. The verifier refuses the plain name, which
/// writes no check, and another operator, and the rules keep the operands and the frame.
#[test]
fn test_the_verifier_keeps_the_checks_of_a_float_value() {
    let query = "query result:\n    from orders\n    select:\n        p = price * 2.0\n        s = sum(price) window(order by id)\n";
    let outcome = emitted_with("test_the_verifier_refuses_a_changed_artifact", Some(query));
    let artifact = outcome.artifact.as_ref().expect("artifact");
    assert!(verify_artifact(artifact));
    let results = &artifact.ast.results;
    let (E::SQLiteScalar(product), E::SQLiteWindow(total)) = (&results[0].value, &results[1].value)
    else {
        panic!("a product and a window")
    };
    let scalar = |change: &dyn Fn(&mut SQLiteScalar)| {
        let mut value = (**product).clone();
        change(&mut value);
        (0, E::SQLiteScalar(Arc::new(value)))
    };
    let window = |change: &dyn Fn(&mut SQLiteWindow)| {
        let mut value = (**total).clone();
        change(&mut value);
        (1, E::SQLiteWindow(Arc::new(value)))
    };
    let labels = labels(&artifact.ast);
    for (holds, (at, value)) in [
        (true, scalar(&|n| n.function = "/".into())),
        (true, scalar(&|n| n.arguments.swap(0, 1))),
        (false, scalar(&|n| n.arguments.truncate(1))),
        (false, scalar(&|n| n.function = "%".into())),
        (true, window(&|n| n.function = "sum".into())),
        (true, window(&|n| n.function = "float_avg".into())),
        (
            false,
            window(&|n| {
                let frame = n.frame.as_mut().expect("a frame");
                Arc::make_mut(frame).start = ("offset_preceding".into(), Some(Count::Static(1)));
            }),
        ),
    ] {
        let mut ast = (*artifact.ast).clone();
        Arc::make_mut(&mut ast.results[at]).value = value.clone();
        let found = ast_rules_hold(&ast, &labels, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!(found, holds, "{value:?}");
        if holds {
            let changed = artifact_with(artifact, |a| {
                a.ast = Arc::new(ast);
                (a.sql, a.tokens) = render(&a.ast);
            });
            assert!(!verify_artifact(&changed), "{value:?}");
        }
    }
}

/// An EXISTS reads its own nested input, which nothing outside its predicate reads, and stands
/// only in a result of an ungrouped statement or in the WHERE.
#[test]
fn test_the_ast_rules_keep_each_exists_to_its_nested_input() {
    let exists = |input: i64, predicate: SQLiteExpression| {
        SQLiteExpression::SQLiteExists(Arc::new(SQLiteExists {
            input,
            predicate,
            subject: 0,
        }))
    };
    let correlated = comparison("=", column(0, 1), column(0, 0), false);
    let select = SQLiteSelect {
        qualify: None,
        values: Default::default(),
        distinct: None,
        table: "t".into(),
        columns: vec!["x".into()],
        results: vec![result(column(0, 0), "a")],
        r#where: Some(exists(1, correlated.clone())),
        group_by: vec![],
        having: None,
        order_by: vec![],
        limit: None,
        subject: 0,
        source: 0,
        joins: vec![],
        nested: vec![Arc::new(SQLiteNested {
            table: "u".into(),
            columns: vec!["y".into()],
            source: 0,
        })],
    };
    let none = BTreeSet::new();
    let holds = |ast: &SQLiteSelect| ast_rules_hold(ast, &labels(ast), &none, &BTreeSet::new());
    assert!(holds(&select));
    assert_eq!(
        render(&select).0,
        b"SELECT `s0`.`x` AS `a` FROM `main`.`t` AS `s0` WHERE EXISTS \
          (SELECT 1 FROM `main`.`u` AS `s1` WHERE `s1`.`y` = `s0`.`x`)"
    );
    let mut selected = select.clone();
    selected.results = vec![result(exists(1, correlated.clone()), "a")];
    selected.r#where = None;
    assert!(holds(&selected));
    let mut leaked = select.clone();
    leaked.results = vec![result(column(0, 1), "a")];
    let mut unused = select.clone();
    unused.r#where = None;
    let mut twice = select.clone();
    twice.results = vec![result(exists(1, correlated.clone()), "a")];
    let mut outer = select.clone();
    outer.r#where = Some(exists(0, correlated.clone()));
    let mut grouped = select.clone();
    grouped.group_by = vec![Arc::new(SQLiteKey {
        value: column(0, 0),
        collate: false,
        descending: None,
        subject: 0,
    })];
    grouped.r#where = None;
    grouped.having = Some(exists(1, correlated.clone()));
    let mut aggregated = select.clone();
    aggregated.results = vec![result(exists(1, correlated), "a")];
    aggregated.r#where = None;
    aggregated.group_by = grouped.group_by.clone();
    for (name, ast) in [
        ("leaked", leaked),
        ("unused", unused),
        ("twice", twice),
        ("outer", outer),
        ("having", grouped),
        ("grouped result", aggregated),
    ] {
        assert!(!holds(&ast), "{name}");
    }
}

/// A source that only an `any(...)` reads is no step of the path of queries that the selected one
/// reads, and the EXISTS reads it with the next alias.
#[test]
fn test_any_beside_a_staged_path_reads_its_own_source() {
    let query = "query result:\n    from recent\n    where any(c.id == recent.id for c in customers)\n    select:\n        id = recent.id\n";
    let outcome = emitted_with("test_the_verifier_refuses_a_changed_join", Some(query));
    let artifact = outcome.artifact.as_ref().expect("artifact");
    assert!(verify_artifact(artifact));
    assert_eq!(
        artifact.sql,
        b"SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0` WHERE EXISTS \
          (SELECT 1 FROM `main`.`customers` AS `s1` WHERE `s1`.`id` = `s0`.`id`)"
    );
}
