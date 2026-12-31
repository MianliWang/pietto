//! `_project.project_sqlite_sql` against the oracle: the random ASTs of
//! `tools/emit3/dump_sqlite_sql.py` (oracle 191f0eed) and their `render`, `size`,
//! `ast_rules_hold` and `literal_text`. `PIETTO_SQLITE_SQL=<file>` runs another dump.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::LiteralValue;
use pietto_emit::_project::project_sqlite_sql::*;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn int(value: &Value) -> i64 {
    let Value::Int(found) = value else {
        panic!("not an int: {value:?}")
    };
    found.decimal_unlimited().parse().expect("an i64")
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn b(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

fn sub(value: &Value) -> Subject {
    usize::try_from(int(value)).expect("a subject")
}

fn literal(value: &Value) -> LiteralValue {
    let parts = arr(value);
    match s(&parts[0]).as_str() {
        "none" => LiteralValue::None,
        "bool" => LiteralValue::Bool(b(&parts[1])),
        "int" => {
            let text = s(&parts[1]);
            let negative = text.starts_with('-');
            LiteralValue::Int(PyInt::from_decimal(negative, text.trim_start_matches('-')).unwrap())
        }
        "float" => LiteralValue::Float(
            pyvalue::float::fromhex(&PyStr::from(s(&parts[1]).as_str())).expect("hex"),
        ),
        _ => LiteralValue::Str(
            arr(&parts[1])
                .iter()
                .map(|c| char::from_u32(int(c) as u32).unwrap())
                .collect::<String>()
                .into(),
        ),
    }
}

fn opt(value: &Value) -> Option<SQLiteExpression> {
    (!matches!(value, Value::Null)).then(|| expr(value))
}

fn column(p: &[Value]) -> Arc<SQLiteColumn> {
    Arc::new(SQLiteColumn {
        units: None,
        average: None,
        epoch: false,
        time: false,
        field: int(&p[1]),
        subject: sub(&p[2]),
        input: int(&p[3]),
    })
}

fn key(value: &Value) -> Arc<SQLiteKey> {
    let p = arr(value);
    // 0.2.3 put None last under `asc` and first under `desc`.
    let descending = (!matches!(p[2], Value::Null)).then(|| b(&p[2]));
    Arc::new(SQLiteKey {
        value: expr(&p[0]),
        collate: b(&p[1]),
        descending,
        nulls_first: descending == Some(true),
        nullable: false,
        subject: sub(&p[3]),
    })
}

fn bound(value: &Value) -> Bound {
    let p = arr(value);
    (
        s(&p[0]),
        (!matches!(p[1], Value::Null)).then(|| Count::Static(int(&p[1]))),
    )
}

fn expr(value: &Value) -> SQLiteExpression {
    use SQLiteExpression as E;
    let p = arr(value);
    match s(&p[0]).as_str() {
        "col" => E::SQLiteColumn(column(p)),
        "lit" => E::SQLiteLiteral(Arc::new(SQLiteLiteral {
            value: literal(&p[1]),
            subject: sub(&p[2]),
        })),
        "param" => E::SQLiteParameter(Arc::new(SQLiteParameter {
            number: int(&p[1]),
            parameter: int(&p[1]) - 1,
            subject: sub(&p[2]),
        })),
        "cmp" => E::SQLiteComparison(Arc::new(SQLiteComparison {
            operator: s(&p[1]),
            left: expr(&p[2]),
            right: expr(&p[3]),
            collate: b(&p[4]),
            subject: sub(&p[5]),
        })),
        "log" => E::SQLiteLogical(Arc::new(SQLiteLogical {
            operator: s(&p[1]),
            left: expr(&p[2]),
            right: expr(&p[3]),
            subject: sub(&p[4]),
        })),
        "not" => E::SQLiteNot(Arc::new(SQLiteNot {
            operand: expr(&p[1]),
            subject: sub(&p[2]),
        })),
        "null" => E::SQLiteIsNull(Arc::new(SQLiteIsNull {
            operand: expr(&p[1]),
            negated: b(&p[2]),
            subject: sub(&p[3]),
        })),
        "arith" => E::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
            operator: s(&p[1]),
            left: expr(&p[2]),
            right: expr(&p[3]),
            subject: sub(&p[4]),
        })),
        "neg" => E::SQLiteNegative(Arc::new(SQLiteNegative {
            operand: expr(&p[1]),
            subject: sub(&p[2]),
        })),
        "abs" => E::SQLiteAbs(Arc::new(SQLiteAbs {
            operand: expr(&p[1]),
            subject: sub(&p[2]),
        })),
        "agg" => E::SQLiteAggregate(Arc::new(SQLiteAggregate {
            function: s(&p[1]),
            argument: opt(&p[2]),
            second_argument: None,
            remaining_arguments: vec![],
            order_by: vec![],
            collate: b(&p[3]),
            or_zero: false,
            subject: sub(&p[4]),
        })),
        "win" => E::SQLiteWindow(Arc::new(SQLiteWindow {
            function: s(&p[1]),
            argument: (!matches!(p[2], Value::Null)).then(|| column(arr(&p[2]))),
            count: None,
            default: None,
            partition_by: arr(&p[3]).iter().map(key).collect(),
            order_by: arr(&p[4]).iter().map(key).collect(),
            frame: (!matches!(p[5], Value::Null)).then(|| {
                let f = arr(&p[5]);
                Arc::new(SQLiteFrame {
                    unit: s(&f[0]),
                    start: bound(&f[1]),
                    end: bound(&f[2]),
                    subject: sub(&f[3]),
                })
            }),
            collate: false,
            or_zero: false,
            subject: sub(&p[6]),
        })),
        other => panic!("unknown node {other}"),
    }
}

fn select(value: &Value) -> SQLiteSelect {
    let strings = |v: &Value| arr(v).iter().map(s).collect::<Vec<_>>();
    SQLiteSelect {
        float_keys: Default::default(),
        known: Default::default(),
        texts: Default::default(),
        unique: Default::default(),
        float_picks: Default::default(),
        qualify: None,
        values: Default::default(),
        set: None,
        distinct: None,
        table: s(get(value, "table")),
        columns: strings(get(value, "columns")),
        results: arr(get(value, "results"))
            .iter()
            .map(|r| {
                let p = arr(r);
                Arc::new(SQLiteResult {
                    decimal: None,
                    collate: false,
                    value: expr(&p[0]),
                    label: s(&p[1]),
                    subject: sub(&p[2]),
                    export: sub(&p[3]),
                })
            })
            .collect(),
        r#where: opt(get(value, "where")),
        group_by: arr(get(value, "group_by")).iter().map(key).collect(),
        grouping_sets: Vec::new(),
        having: opt(get(value, "having")),
        planned_having: None,
        alone: false,
        order_by: arr(get(value, "order_by")).iter().map(key).collect(),
        page_by_key: false,
        page_order: Vec::new(),
        limit: match get(value, "limit") {
            Value::Null => None,
            limit => Some(Arc::new(SQLiteLimit {
                value: Count::Static(int(&arr(limit)[0])),
                subject: sub(&arr(limit)[1]),
            })),
        },
        subject: sub(get(value, "subject")),
        source: sub(get(value, "source")),
        joins: arr(get(value, "joins"))
            .iter()
            .map(|j| {
                let p = arr(j);
                Arc::new(SQLiteJoin {
                    kind: s(&p[0]),
                    table: s(&p[1]),
                    columns: strings(&p[2]),
                    on: Some(expr(&p[3])),
                    latest: vec![],
                    subject: sub(&p[4]),
                    source: sub(&p[5]),
                })
            })
            .collect(),
        nested: vec![],
        relations: vec![],
        reads: Default::default(),
    }
}

/// Nodes in the oracle's order (a stack walk from the last root).
fn nodes(ast: &SQLiteSelect) -> Vec<SQLiteExpression> {
    let mut pending: Vec<SQLiteExpression> = ast
        .results
        .iter()
        .map(|r| r.value.clone())
        .chain(ast.joins.iter().filter_map(|j| j.on.clone()))
        .chain(ast.r#where.clone())
        .chain(ast.having.clone())
        .chain(
            ast.group_by
                .iter()
                .chain(&ast.order_by)
                .map(|k| k.value.clone()),
        )
        .collect();
    let mut found = Vec::new();
    while let Some(node) = pending.pop() {
        pending.extend(_children(&node));
        found.push(node);
    }
    found
}

/// The old oracle had no median. For a direct column it has the structural
/// rules of avg, including its argument's visibility and collate flag.
fn median_control(value: &mut Value) {
    match value {
        Value::Array(parts) => {
            if matches!(&parts[..], [Value::Str(tag), Value::Str(name), ..]
                if tag.as_str() == Some("agg") && name.as_str() == Some("median"))
            {
                parts[1] = Value::Str("avg".into());
            }
            parts.iter_mut().for_each(median_control);
        }
        Value::Object(fields) => fields.iter_mut().for_each(|(_, v)| median_control(v)),
        _ => {}
    }
}

/// `ast` with a running frame in place of each frame that the old oracle refused for an `Int` sum,
/// since a partial sum over it can fail. The rules take any frame there that a `count` takes.
fn running_sums(ast: &SQLiteSelect, fields: &BTreeSet<(i64, i64)>) -> Option<SQLiteSelect> {
    use SQLiteExpression as E;
    let text = |e: &E| matches!(e, E::SQLiteColumn(c) if fields.contains(&(c.input, c.field)));
    let mut control = ast.clone();
    let mut moved = false;
    for result in &mut control.results {
        let E::SQLiteWindow(window) = &result.value else {
            continue;
        };
        let Some(frame) = window.frame.as_ref().filter(|_| window.function == "sum") else {
            continue;
        };
        let (start, end) = (frame.start.0.as_str(), frame.end.0.as_str());
        let running =
            start == "unbounded_preceding" && matches!(end, "current_row" | "unbounded_following");
        let finite = frame.unit == "rows"
            && !start.starts_with("unbounded")
            && !end.starts_with("unbounded");
        if running || finite {
            continue;
        }
        let mut count = (**window).clone();
        count.function = "count".into();
        if !_window_holds(&count, &text) {
            return None;
        }
        count.function = "sum".into();
        count.frame = Some(Arc::new(SQLiteFrame {
            start: ("unbounded_preceding".into(), None),
            end: ("current_row".into(), None),
            ..(**frame).clone()
        }));
        Arc::make_mut(result).value = E::SQLiteWindow(Arc::new(count));
        moved = true;
    }
    moved.then_some(control)
}

/// A joined window obeys the window rules independently of the underlying
/// join. Check each window, then test the join with the windows projected out.
fn joined_windows(
    ast: &SQLiteSelect,
    nodes: &[SQLiteExpression],
    fields: &BTreeSet<(i64, i64)>,
    holds: impl Fn(&SQLiteSelect) -> bool,
) -> bool {
    use SQLiteExpression as E;
    if !ast.group_by.is_empty()
        || ast.having.is_some()
        || nodes.iter().any(|n| matches!(n, E::SQLiteAggregate(_)))
    {
        return false;
    }
    let inputs = ast.inputs();
    let text = |e: &E| matches!(e, E::SQLiteColumn(c) if fields.contains(&(c.input, c.field)));
    let mut join = ast.clone();
    for result in &mut join.results {
        if let E::SQLiteWindow(w) = &result.value {
            if !_window_holds(w, &text) {
                return false;
            }
            Arc::make_mut(result).value = E::SQLiteLiteral(Arc::new(SQLiteLiteral {
                value: LiteralValue::Bool(true),
                subject: result.subject,
            }));
        }
    }
    // An out-of-range argument or key must not disappear with its window.
    nodes.iter().all(|n| match n {
        E::SQLiteColumn(c) => inputs
            .get(c.input as usize)
            .is_some_and(|columns| (c.field as usize) < columns.len()),
        E::SQLiteWindow(w) => ast
            .results
            .iter()
            .any(|r| matches!(&r.value, E::SQLiteWindow(top) if Arc::ptr_eq(top, w))),
        _ => true,
    }) && holds(&join)
}

#[test]
fn sqlite_sql_matches_oracle() {
    let text = crate::vectors::oracle_text("PIETTO_SQLITE_SQL", "sqlite_sql.jsonl.zst");
    let (mut cases, mut rendered, mut held) = (0, 0, 0);
    for (number, line) in text.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let ast = select(get(&record, "ast"));
        let labels: Vec<String> = arr(get(&record, "labels")).iter().map(s).collect();
        let fields: BTreeSet<(i64, i64)> = arr(get(&record, "text_fields"))
            .iter()
            .map(|p| (int(&arr(p)[0]), int(&arr(p)[1])))
            .collect();
        let parameters: BTreeSet<i64> = arr(get(&record, "text_parameters"))
            .iter()
            .map(int)
            .collect();
        let size_found = size(&ast);
        let size_expected = arr(get(&record, "size"));
        assert_eq!(
            size_found,
            (int(&size_expected[0]), int(&size_expected[1])),
            "size, case {number}"
        );
        use SQLiteExpression as E;
        let nodes = nodes(&ast);
        let holds = |a: &SQLiteSelect| {
            ast_rules_hold(a, &labels, std::slice::from_ref(&fields), &parameters)
        };
        let recorded = b(get(&record, "rules"));
        let medians: Vec<_> = nodes
            .iter()
            .filter_map(|n| match n {
                E::SQLiteAggregate(a) if a.function == "median" => Some(a),
                _ => None,
            })
            .collect();
        // The old oracle wrote no COLLATE in MIN and MAX. Of a text column it is needed now.
        let uncollated = nodes.iter().any(|n| {
            matches!(n, E::SQLiteAggregate(a) if matches!(a.function.as_str(), "min" | "max")
                && !a.collate
                && matches!(&a.argument, Some(E::SQLiteColumn(c)) if fields.contains(&(c.input, c.field))))
        });
        let expected = if uncollated {
            false
        } else if !medians.is_empty() {
            assert!(!recorded);
            let mut control = get(&record, "ast").clone();
            median_control(&mut control);
            medians
                .iter()
                .all(|a| !a.collate && matches!(a.argument, Some(E::SQLiteColumn(_))))
                && holds(&select(&control))
        } else if !ast.joins.is_empty()
            && ast
                .results
                .iter()
                .any(|r| matches!(r.value, E::SQLiteWindow(_)))
        {
            assert!(!recorded);
            joined_windows(&ast, &nodes, &fields, holds)
        } else if let Some(control) = running_sums(&ast, &fields) {
            assert!(!recorded);
            holds(&control)
        } else {
            // A positional key is one-based. The old dump allowed ORDER BY 0.
            recorded && !ast.order_by.iter().any(|k| matches!(&k.value,
                E::SQLiteLiteral(l) if matches!(&l.value, LiteralValue::Int(i) if i.decimal_unlimited() == "0")))
        };
        let rules = holds(&ast);
        assert_eq!(rules, expected, "rules, case {number}: {line}");
        if rules && !medians.is_empty() {
            let sql = String::from_utf8(render(&ast, true).0).unwrap();
            assert_eq!(sql.matches("PERCENTILE_CONT(CAST(").count(), medians.len());
            assert_eq!(sql.matches(" AS REAL), 0.5)").count(), medians.len());
        }
        held += usize::from(rules);
        let expected: Vec<(Option<String>, Option<String>)> = arr(get(&record, "literals"))
            .iter()
            .map(|p| {
                let o = |v: &Value| (!matches!(v, Value::Null)).then(|| s(v));
                (o(&arr(p)[0]), o(&arr(p)[1]))
            })
            .collect();
        let literals: Vec<_> = nodes
            .iter()
            .filter_map(|node| match node {
                E::SQLiteLiteral(n) => {
                    Some((literal_text(&n.value, false), literal_text(&n.value, true)))
                }
                _ => None,
            })
            .collect();
        assert_eq!(literals, expected, "literals, case {number}");
        if let Value::Array(render_expected) = get(&record, "render") {
            let (sql, tokens) = render(&ast, true);
            let sql_expected: Vec<u8> = arr(&render_expected[0])
                .iter()
                .map(|b| int(b) as u8)
                .collect();
            assert_eq!(sql, sql_expected, "sql, case {number}");
            let tokens_expected: Vec<Token> = arr(&render_expected[1])
                .iter()
                .map(|t| {
                    let p = arr(t);
                    let leak = |v: &Value| -> &'static str { Box::leak(s(v).into_boxed_str()) };
                    Token {
                        start: int(&p[0]),
                        end: int(&p[1]),
                        kind: leak(&p[2]),
                        role: leak(&p[3]),
                        subject: sub(&p[4]),
                    }
                })
                .collect();
            assert_eq!(tokens, tokens_expected, "tokens, case {number}");
            rendered += 1;
        }
        cases += 1;
    }
    eprintln!("{cases} cases equal: {rendered} rendered, {held} hold the rules");
    assert!(cases > 0 && rendered > 0 && held > 0);
}

/// The default of a window can be a -0.0, which is a product, and no other product.
#[test]
fn a_window_takes_only_a_negative_zero_as_a_product() {
    use SQLiteExpression as E;
    let holds = |function: &str, factor: LiteralValue, of_text: bool| {
        let factor = E::SQLiteLiteral(Arc::new(SQLiteLiteral {
            value: factor,
            subject: 0,
        }));
        let window = SQLiteWindow {
            function: "lag".to_owned(),
            argument: Some(Arc::new(SQLiteColumn {
                units: None,
                average: None,
                epoch: false,
                time: false,
                input: 0,
                field: 0,
                subject: 0,
            })),
            count: Some((Count::Static(1), 0)),
            default: Some(E::SQLiteScalar(Arc::new(SQLiteScalar {
                function: function.to_owned(),
                arguments: vec![factor],
                text: false,
                subject: 0,
            }))),
            partition_by: vec![],
            order_by: vec![],
            frame: None,
            collate: false,
            or_zero: false,
            subject: 0,
        };
        _window_holds(&window, &|_| of_text)
    };
    assert!(holds("negative_float", LiteralValue::Float(0.0), false));
    assert!(!holds("negative_float", LiteralValue::Float(1.5), false));
    assert!(!holds("abs_float", LiteralValue::Float(0.0), false));
    assert!(!holds("negative_float", LiteralValue::Float(0.0), true));
}

/// The rule set takes a calendar call in its own shape alone: a unit that the type has, both
/// operands, and a result that is text for a civil value and not for a part.
#[test]
fn a_calendar_call_of_another_shape_breaks_the_rules() {
    use SQLiteExpression as E;
    let ast = |function: &str, arguments: Vec<E>, text| SQLiteSelect {
        float_keys: Default::default(),
        known: Default::default(),
        texts: Default::default(),
        unique: Default::default(),
        float_picks: Default::default(),
        qualify: None,
        values: Default::default(),
        set: None,
        distinct: None,
        table: "t".to_owned(),
        columns: vec!["d".to_owned()],
        results: vec![Arc::new(SQLiteResult {
            decimal: None,
            collate: false,
            value: E::SQLiteScalar(Arc::new(SQLiteScalar {
                function: function.to_owned(),
                arguments,
                text,
                subject: 0,
            })),
            label: "v".to_owned(),
            subject: 0,
            export: 0,
        })],
        r#where: None,
        group_by: vec![],
        grouping_sets: Vec::new(),
        having: None,
        planned_having: None,
        alone: false,
        order_by: vec![],
        page_by_key: false,
        page_order: Vec::new(),
        limit: None,
        subject: 0,
        source: 0,
        joins: vec![],
        nested: vec![],
        relations: vec![],
        reads: Default::default(),
    };
    let field = || {
        E::SQLiteColumn(Arc::new(SQLiteColumn {
            units: None,
            average: None,
            epoch: false,
            time: false,
            input: 0,
            field: 0,
            subject: 0,
        }))
    };
    let literal = |value| E::SQLiteLiteral(Arc::new(SQLiteLiteral { value, subject: 0 }));
    let unit = |text: &str| literal(LiteralValue::Str(text.into()));
    let holds = |ast: SQLiteSelect| {
        ast_rules_hold(
            &ast,
            &["v".to_owned()],
            &[BTreeSet::from([(0, 0)])],
            &BTreeSet::new(),
        )
    };
    for (function, arguments, text) in [
        ("quarter", vec![field()], false),
        ("months_between", vec![field(), field()], false),
        (
            "add_months",
            vec![field(), literal(LiteralValue::None)],
            true,
        ),
        ("date_trunc", vec![unit("quarter"), field()], true),
        ("date_trunc_timestamp", vec![unit("second"), field()], true),
        ("week", vec![unit("week"), field()], true),
    ] {
        assert!(holds(ast(function, arguments, text)), "{function}");
    }
    for (function, arguments, text) in [
        ("quarter", vec![field()], true),
        ("add_months", vec![field()], true),
        ("add_months", vec![field(), field()], false),
        ("date_trunc", vec![unit("second"), field()], true),
        ("date_trunc", vec![unit("week"), field()], true),
        ("date_trunc", vec![field(), field()], true),
        ("date_trunc_timestamp", vec![unit("century"), field()], true),
        ("century", vec![field()], false),
    ] {
        assert!(!holds(ast(function, arguments, text)), "{function}");
    }
}
