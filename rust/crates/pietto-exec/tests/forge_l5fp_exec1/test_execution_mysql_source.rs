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
    verify_closure(&[key("v")], records, context, &ViewLimits::default())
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
        verify_closure(&roots, &closure_of(1023), &context, &limits)
            .unwrap()
            .len(),
        1024
    );
    let caught = verify_closure(&roots, &closure_of(1024), &context, &limits).unwrap_err();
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
