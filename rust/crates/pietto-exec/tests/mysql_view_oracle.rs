//! `_project.project_mysql_view_source` and its verification against the oracle: the cases of
//! `tools/exec2/dump_mysql_view.py` (oracle 191f0eed): `lex`, `recognize_view` + `verify_view`
//! over generated and mutated view texts, `verify_view` over damaged derivation trees, and
//! `verify_closure` + `security_paths` over generated closures. `PIETTO_MYSQL_VIEW=<file>` runs
//! another dump.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_mysql_view_source::{
    Node, ViewDefinition, ViewLimits, ViewSourceError, lex, recognize_view,
};
use pietto_exec::_project::project_mysql_view_source_verification::{
    Key, SourceObject, security_paths, verify_closure, verify_view, view_traits,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::json::{Key as JKey, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == JKey::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn at<'a>(value: &'a Value, name: &str) -> &'a Value {
    get(value, name).unwrap_or_else(|| panic!("no {name}"))
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn s(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().expect("UTF-8").to_owned(),
        _ => panic!("not a string: {value:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(found) => found.decimal_unlimited().parse().expect("an i64"),
        _ => panic!("not an int: {value:?}"),
    }
}

fn key(value: &Value) -> Key {
    let items = arr(value);
    (s(&items[0]), s(&items[1]))
}

fn limits(value: Option<&Value>) -> ViewLimits {
    match value {
        None | Some(Value::Null) => ViewLimits::default(),
        Some(items) => {
            let n: Vec<i64> = arr(items).iter().map(int).collect();
            ViewLimits {
                bytes: n[0],
                tokens: n[1],
                depth: n[2],
                objects: n[3],
                edges: n[4],
            }
        }
    }
}

fn vs(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn vi(n: i64) -> Value {
    Value::Int(PyInt::from(n))
}

fn err(error: &ViewSourceError) -> Value {
    Value::Object(vec![(JKey::Str(PyStr::from("err")), vs(&error.0))])
}

fn tree(node: &Node) -> Value {
    Value::Array(vec![
        vs(&node.rule),
        vi(node.start),
        vi(node.end),
        Value::Array(node.children.iter().map(|c| tree(c)).collect()),
    ])
}

fn refs(items: &[(i64, String, String)]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|(site, schema, name)| Value::Array(vec![vi(*site), vs(schema), vs(name)]))
            .collect(),
    )
}

fn key_value(key: &Key) -> Value {
    Value::Array(vec![vs(&key.0), vs(&key.1)])
}

/// A node table row list back to a tree (a shared id is one shared node).
fn build(rows: &[Value]) -> Arc<Node> {
    fn node(rows: &[Value], id: usize, made: &mut Vec<Option<Arc<Node>>>) -> Arc<Node> {
        if let Some(done) = &made[id] {
            return done.clone();
        }
        let row = arr(&rows[id]);
        let children = arr(&row[3])
            .iter()
            .map(|c| node(rows, int(c) as usize, made))
            .collect();
        let built = Node::new(&s(&row[0]), int(&row[1]), int(&row[2]), children);
        made[id] = Some(built.clone());
        built
    }
    node(rows, 0, &mut vec![None; rows.len()])
}

fn view_of(doc: &Value) -> ViewDefinition {
    let mut view = ViewDefinition::new(
        key(at(doc, "key")),
        s(at(doc, "sql")),
        s(at(doc, "charset")),
        s(at(doc, "collation")),
        build(arr(at(doc, "tree"))),
        arr(at(doc, "refs"))
            .iter()
            .map(|r| {
                let r = arr(r);
                (int(&r[0]), s(&r[1]), s(&r[2]))
            })
            .collect(),
    );
    view.sql_mode = s(at(doc, "sql_mode"));
    view.quote_show_create = int(at(doc, "qsc"));
    view
}

fn cell(value: &Value) -> PyValue {
    match value {
        Value::Null => PyValue::None,
        Value::Bool(b) => PyValue::Bool(*b),
        Value::Int(n) => PyValue::Int(n.clone()),
        Value::Float(f) => PyValue::Float(*f),
        Value::Str(text) => PyValue::Str(text.clone()),
        _ => panic!("not a cell: {value:?}"),
    }
}

fn object(doc: &Value) -> Arc<SourceObject> {
    Arc::new(SourceObject {
        key: key(at(doc, "key")),
        kind: s(at(doc, "kind")),
        engine: match at(doc, "engine") {
            Value::Null => None,
            other => Some(s(other)),
        },
        columns: arr(at(doc, "columns"))
            .iter()
            .map(|c| arr(c).iter().map(cell).collect())
            .collect(),
        view: match at(doc, "view") {
            Value::Null => None,
            other => Some(Arc::new(view_of(other))),
        },
        context: arr(at(doc, "context")).iter().map(cell).collect(),
        native_definition: s(at(doc, "native")),
    })
}

fn result<T>(found: Result<T, ViewSourceError>, ok: impl FnOnce(T) -> Value) -> Value {
    found.map_or_else(|e| err(&e), ok)
}

fn parsed(root: &Node, reads: &[(i64, String, String)]) -> Value {
    Value::Object(vec![
        (JKey::Str(PyStr::from("tree")), tree(root)),
        (JKey::Str(PyStr::from("refs")), refs(reads)),
    ])
}

/// The lexer now reads MySQL's 0x10 as one literal instead of a number
/// followed by an identifier. This projection reads no relation.
fn hexadecimal() -> Value {
    let name = |a, b| Node::new("name", a, b, vec![]);
    let literal = Node::new("literal", 16, 17, vec![]);
    let projection = Node::new("projection", 16, 19, vec![literal, name(18, 19)]);
    let select = Node::new("select", 15, 19, vec![projection]);
    let view = Node::new("view", 0, 19, vec![name(13, 14), select]);
    parsed(&view, &[])
}

/// The dump predates LIMIT. Its new case has this one fixed tree, including
/// the span of the result and the exact site of its read.
fn limited(schema: &str) -> Value {
    let name = |a, b| Node::new("name", a, b, vec![]);
    let projection = Node::new("projection", 16, 21, vec![name(16, 19), name(20, 21)]);
    let from = Node::new("relation", 22, 23, vec![name(22, 23)]);
    let select = Node::new("select", 15, 23, vec![projection, from]);
    let result = Node::new("result", 15, 25, vec![select]);
    let view = Node::new("view", 0, 25, vec![name(13, 14), result]);
    parsed(&view, &[(22, schema.to_owned(), "t".to_owned())])
}

/// Three old refusals now expose the next check. A view may have been made
/// under utf8mb4_general_ci, NOW() is a statement clock, and grouping
/// parentheses have their own lexer bound. Use the fixture's tree and exact
/// references to predict the verdict, including damage hidden by a refusal.
fn verification(record: &Value, view: &ViewDefinition, lim: &ViewLimits) -> Value {
    let failure = |code| err(&ViewSourceError::new(code));
    if let Some(old) = get(record, "verify") {
        let changed = old == &failure("MYSQL_VIEW_LEXICAL_CONTEXT")
            && view.charset == "utf8mb4"
            && view.collation == "utf8mb4_general_ci"
            || old == &failure("MYSQL_VIEW_UNQUALIFIED_CALL")
                && view.sql.to_ascii_lowercase().contains("now(")
            || old == &failure("MYSQL_VIEW_RESOURCE_LIMIT");
        if !changed {
            return old.clone();
        }
    }
    if view.charset != "utf8mb4" {
        return failure("MYSQL_VIEW_LEXICAL_CONTEXT");
    }
    let tokens = lex(&view.sql, lim).expect("recognized text");
    let mut pending = vec![(&view.tree, 0)];
    let mut nodes = Vec::new();
    while let Some((node, d)) = pending.pop() {
        if d > lim.depth {
            return failure("MYSQL_VIEW_RESOURCE_LIMIT");
        }
        nodes.push(node);
        for child in node.children.iter().rev() {
            let counted = !matches!(child.rule.as_str(), "group" | "query_group");
            pending.push((child, d + i64::from(counted)));
        }
    }
    for node in nodes {
        let head = &tokens[node.start as usize];
        match node.rule.as_str() {
            // These are the only admitted calls in the old generator.
            "call"
                if node.children.len() != 1
                    || head.kind != "word"
                    || !matches!(
                        head.value.to_ascii_lowercase().as_str(),
                        "now" | "current_user"
                    ) =>
            {
                return failure("MYSQL_VIEW_UNQUALIFIED_CALL");
            }
            // The mutations duplicate a CAST operand, drop a grouped operand
            // or leave a bare word in the position of an identifier.
            "cast" if node.children.len() > 1 => return failure("MYSQL_VIEW_COVERAGE"),
            "group" if node.children.is_empty() => return failure("MYSQL_VIEW_DERIVATION"),
            "name"
                if head.kind == "word"
                    && !matches!(
                        head.value.to_ascii_lowercase().as_str(),
                        "now" | "current_user"
                    ) =>
            {
                return failure("MYSQL_VIEW_DERIVATION");
            }
            _ => {}
        }
    }
    if tokens[13].value != view.key.1 {
        return failure("MYSQL_VIEW_OBJECT_IDENTITY");
    }
    if get(record, "tree").is_some() {
        // Some damaged trees keep dependencies for another schema or add a
        // read absent from the text. The unmodified text gives the inventory.
        let parsed = recognize_view(&view.key, &view.sql, &view.charset, &view.collation, lim)
            .expect("undamaged text");
        if parsed.references != view.references {
            return failure("MYSQL_VIEW_DEPENDENCY_COVERAGE");
        }
    }
    refs(&view.references)
}

#[test]
fn mysql_view_source_matches_the_oracle() {
    let path = std::env::var("PIETTO_MYSQL_VIEW").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mysql_view.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut unnamed = 0;
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let kind = s(at(&record, "t"));
        for side in ["out", "verify"] {
            if let Some(expected @ Value::Object(_)) = get(&record, side) {
                assert!(get(expected, "exc").is_none(), "the oracle raised: {line}");
            }
        }
        match kind.as_str() {
            "lex" => {
                let found = result(
                    lex(&s(at(&record, "sql")), &limits(get(&record, "limits"))),
                    |tokens| {
                        Value::Array(
                            tokens
                                .iter()
                                .map(|t| {
                                    Value::Array(vec![
                                        vs(&t.kind),
                                        vs(&t.value),
                                        vi(t.start),
                                        vi(t.end),
                                    ])
                                })
                                .collect(),
                        )
                    },
                );
                assert_eq!(&found, at(&record, "out"), "{line}");
            }
            "view" => {
                let lim = limits(get(&record, "limits"));
                let view = recognize_view(
                    &key(at(&record, "key")),
                    &s(at(&record, "sql")),
                    &s(at(&record, "charset")),
                    &s(at(&record, "collation")),
                    &lim,
                );
                let found = match &view {
                    Err(e) => err(e),
                    Ok(view) => parsed(&view.tree, &view.references),
                };
                let old = at(&record, "out");
                let trailing = err(&ViewSourceError::new("MYSQL_VIEW_TRAILING_SYNTAX"));
                if old == &err(&ViewSourceError::new("MYSQL_VIEW_NUMERIC_TOKEN"))
                    && s(at(&record, "sql")).ends_with(" AS select 0x10 AS `id`")
                {
                    assert_eq!(found, hexadecimal(), "{line}");
                } else if old == &trailing
                    && s(at(&record, "sql"))
                        .to_ascii_lowercase()
                        .ends_with(" as select `t`.`id` as `id` from `t` limit 0")
                {
                    let expected = if lim.edges == 0 {
                        err(&ViewSourceError::new("MYSQL_VIEW_EDGE_LIMIT"))
                    } else {
                        limited(&key(at(&record, "key")).0)
                    };
                    assert_eq!(found, expected, "{line}");
                } else if old == &err(&ViewSourceError::new("MYSQL_VIEW_SYNTAX"))
                    && s(at(&record, "sql")).to_ascii_lowercase().contains("xor")
                {
                    // XOR and OR have the same precedence and token span here.
                    // Compare the entire tree and inventory to the old form.
                    let plain = s(at(&record, "sql"))
                        .replace("XOR", "OR")
                        .replace("xor", "or");
                    match recognize_view(
                        &key(at(&record, "key")),
                        &plain,
                        &s(at(&record, "charset")),
                        &s(at(&record, "collation")),
                        &lim,
                    ) {
                        Ok(control) => {
                            let actual = view.as_ref().expect(line);
                            assert_eq!(tree(&actual.tree), tree(&control.tree), "{line}");
                            assert_eq!(actual.references, control.references, "{line}");
                        }
                        Err(e) if e.0 == "MYSQL_VIEW_EDGE_LIMIT" => {
                            assert_eq!(found, err(&e), "{line}")
                        }
                        Err(e) => {
                            assert_eq!(&err(&e), old, "{line}");
                            assert_eq!(&found, old, "{line}");
                        }
                    }
                } else {
                    assert_eq!(&found, old, "{line}");
                }
                if let Ok(view) = view {
                    let verified = result(verify_view(&view, &lim), |r| refs(&r));
                    assert_eq!(verified, verification(&record, &view, &lim), "{line}");
                }
            }
            "vtree" => {
                let view = view_of(&record);
                let verified = result(verify_view(&view, &ViewLimits::default()), |r| refs(&r));
                assert_eq!(
                    verified,
                    verification(&record, &view, &ViewLimits::default()),
                    "{line}"
                );
            }
            "closure" => {
                let roots: Vec<Key> = arr(at(&record, "roots")).iter().map(key).collect();
                let objects: Vec<Arc<SourceObject>> =
                    arr(at(&record, "objects")).iter().map(object).collect();
                let context: Vec<PyValue> = arr(at(&record, "context")).iter().map(cell).collect();
                let lim = limits(get(&record, "limits"));
                let closure = |objects: &[Arc<SourceObject>]| {
                    let edges =
                        verify_closure(&roots, &|_, _| true, objects, &context, &lim, &mut None);
                    result(edges, |edges| {
                        let edge = |(a, site, b): &(Key, i64, Key)| {
                            Value::Array(vec![key_value(a), vi(*site), key_value(b)])
                        };
                        Value::Array(edges.iter().map(edge).collect())
                    })
                };
                let (found, expected) = (closure(&objects), at(&record, "out"));
                // NOW() in the last branch no longer hides the missing
                // dependency of v0. Other refused calls stay refused.
                let call = ViewSourceError::new("MYSQL_VIEW_UNQUALIFIED_CALL");
                if expected == &err(&call)
                    && objects[0]
                        .view
                        .as_ref()
                        .is_some_and(|v| v.sql.ends_with("where cast(now() as signed integer)"))
                {
                    let missing = ViewSourceError::new("MYSQL_VIEW_MISSING_DEPENDENCY");
                    assert_eq!(found, err(&missing), "{line}");
                } else if &found != expected {
                    // The oracle refuses a table for a VIRTUAL column that nobody names.
                    let generated = ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED");
                    assert_eq!(expected, &err(&generated), "{line}");
                    let stored = |object: &Arc<SourceObject>| {
                        let mut object = SourceObject::clone(object);
                        for column in &mut object.columns {
                            column[1] = PyValue::Str(PyStr::from(""));
                        }
                        Arc::new(object)
                    };
                    let stored: Vec<_> = objects.iter().map(stored).collect();
                    assert_eq!(found, closure(&stored), "{line}");
                    unnamed += 1;
                }
                if let Some(security) = get(&record, "security") {
                    let paths = security_paths(
                        &roots,
                        &objects,
                        &s(at(security, "account")),
                        &s(at(security, "roles")),
                        &lim,
                    );
                    let found = result(paths, |paths| {
                        Value::Array(
                            paths
                                .iter()
                                .map(|(path, key, sec, eff, roles)| {
                                    Value::Array(vec![
                                        Value::Array(path.iter().map(|p| vi(*p)).collect()),
                                        key_value(key),
                                        vs(sec),
                                        vs(eff),
                                        vs(roles),
                                    ])
                                })
                                .collect(),
                        )
                    });
                    assert_eq!(&found, at(security, "out"), "{line}");
                }
            }
            other => panic!("unknown record {other}"),
        }
        *counts.entry(kind).or_default() += 1;
    }
    assert!(
        unnamed > 0,
        "a table with a VIRTUAL column that nobody names"
    );
    eprintln!("mysql_view: {counts:?} equal, {unnamed} with an unnamed VIRTUAL column");
    assert!(counts.len() == 4, "{counts:?}");
}

/// The route tests the named columns of a view where an outer JOIN can leave it
/// without a row. A literal other than NULL now counts as computed too. UNION
/// stores its rows, a plain derived table can merge, and a subquery in a WHERE
/// publishes no column.
#[test]
fn view_columns_are_null_in_a_missing_row() {
    let object = |name: &str, columns: &[&str], view: Option<ViewDefinition>| {
        Arc::new(SourceObject {
            key: ("db".to_owned(), name.to_owned()),
            kind: if view.is_some() { "VIEW" } else { "BASE TABLE" }.to_owned(),
            engine: view.is_none().then(|| "InnoDB".to_owned()),
            columns: columns
                .iter()
                .map(|name| vec![cell(&vs(name)), cell(&vs("")), cell(&vs(""))])
                .collect(),
            view: view.map(Arc::new),
            context: Vec::new(),
            native_definition: String::new(),
        })
    };
    let check = |query: &str, columns: &[&str], computed: &[&str]| {
        let sql = format!(
            "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY INVOKER VIEW `v` AS {query}"
        );
        let key = ("db".to_owned(), "v".to_owned());
        let lim = ViewLimits::default();
        let view = recognize_view(&key, &sql, "utf8mb4", "utf8mb4_0900_bin", &lim).expect(&sql);
        let mut objects = vec![object("v", columns, Some(view.clone()))];
        for (_, _, name) in &view.references {
            objects.push(object(name, &["id", "m"], None));
        }
        verify_closure(
            std::slice::from_ref(&key),
            &|_, _| true,
            &objects,
            &[],
            &lim,
            &mut None,
        )
        .expect(query);
        let found = view_traits(&objects, &|_, _| false, true).expect(query);
        let names: Vec<_> = found[&key].computed.iter().map(String::as_str).collect();
        assert_eq!(names, computed, "{query}");
    };
    for columns in ["`t`.`id` AS `id`,`t`.`m` AS `m`", "`t`.*"] {
        check(&format!("select {columns} from `t`"), &["id", "m"], &[]);
    }
    for (column, computed) in [
        ("1 AS `x`", true),
        ("_utf8mb4'a' AS `x`", true),
        ("NULL AS `x`", false),
        ("-(`t`.`m`) AS `x`", false),
        ("(not(`t`.`m`)) AS `x`", false),
        ("cast(`t`.`m` as signed) AS `x`", false),
        ("((`t`.`m` + 1) * 2) AS `x`", false),
        ("(`t`.`m` = 1) AS `x`", false),
        ("((`t`.`m` > 0) and (`t`.`id` > 0)) AS `x`", false),
        ("cast(1 as signed) AS `x`", true),
        ("(1 + 0) AS `x`", true),
        ("-(1) AS `x`", true),
        ("(`t`.`m` is null) AS `x`", true),
        ("(`t`.`m` is not null) AS `x`", true),
        ("(`t`.`m` <=> 1) AS `x`", true),
        ("((`t`.`m` > 0) or true) AS `x`", true),
        ("((`t`.`m` > 0) and false) AS `x`", true),
        ("current_user() AS `x`", true),
        ("(select `u`.`id` from `u`) AS `x`", true),
    ] {
        check(
            &format!("select {column} from `t`"),
            &["x"],
            if computed { &["x"] } else { &[] },
        );
    }
    for query in [
        "select `t`.`id` AS `id` from `t` union all select 1 AS `id` from `u`",
        "select `t`.`id` AS `id` from `t` union all select -(1) AS `id` from `u`",
        "select `t`.`id` AS `id` from `t` where (`t`.`id` = (select (1 + 0) from `u`))",
    ] {
        check(query, &["id"], &[]);
    }
    check(
        "select `d`.`x` AS `x` from (select (1 + 0) AS `x` from `t`) `d`",
        &["x"],
        &["x"],
    );
}
