//! Real grammar, lexer, indentation and AST construction. No SQL emitter.
use super::{Action, Kind, Predicate, Value};
use crate::parser_api::{ParseResult, parse_source};
use pietto_diag::errors::StrOrPath;
use pyvalue::PyStr;

fn accepted(source: &str) -> ParseResult {
    let path = PyStr::from("review.pietto");
    let result = parse_source(source, Some(StrOrPath::Str(&path)));
    assert!(
        result.ast.is_some() && result.diagnostics.is_empty(),
        "{:?}",
        result.diagnostics
    );
    result
}

fn refused(source: &str) -> ParseResult {
    let result = parse_source(source, None);
    assert!(
        result.ast.is_none() && result.changes.is_empty() && !result.diagnostics.is_empty(),
        "{source}"
    );
    result
}

#[test]
fn an_incomplete_change_tree_never_returns_a_partial_batch() {
    use crate::parser_api::{_parse_contained, ParseTree, Reading};
    use crate::tokens::{RULE_changeRelation, RULE_identifier};

    let source = "change setup:\n    drop table items\nchange cleanup:\n    drop table logs\n";
    let mut trees = Vec::new();
    let parsed = _parse_contained(source, None, Reading::MODERN, Some(&mut trees));
    assert_eq!(parsed.changes.len(), 2);
    let mut tree = trees.pop().unwrap();
    // Simulate an incomplete tree reaching the checked builder after parsing.
    let relation = tree
        .nodes
        .iter_mut()
        .filter(|n| n.rule == RULE_changeRelation)
        .max_by_key(|n| n.start)
        .unwrap();
    relation.rule = RULE_identifier;
    let errors = super::build(&tree.cst(), ParseTree::ROOT, None).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!((errors[0].code, errors[0].line), ("PIE-P1000", 4));
}

#[test]
fn mixed_script_keeps_query_definitions_separate_and_shape_and_use_locations() {
    let source = r#"shape Sale:
    id: Int
    active: Bool

change adjust:
    create table app.sales: Sale
    alter table app.sales add column note: Text | None
    alter table app.sales rename column note to memo
    insert into app.sales:
        id = -9223372036854775808
        active = True
        memo = None

    update app.sales:
        set memo = "O'Brien # 中文"
        set active = False
        where id == 9223372036854775807
    delete from app.sales:
        where memo is None
    drop table app.sales

source lines: Sale = postgres.table("app.lines")

query overview:
    from lines
    select id
"#;
    let result = accepted(&source.replace('\n', "\r\n"));
    let query = result.nodes.get(result.ast.unwrap());
    assert_eq!(query.definitions.len(), 3);
    assert_eq!(result.changes.len(), 1);
    let change = &result.changes[0];
    assert_eq!(change.name(), "adjust");
    assert!(change.external_tables().is_empty());
    assert_eq!(
        change.span().path.as_deref(),
        Some(&PyStr::from("review.pietto"))
    );
    assert_eq!((change.span().line, change.span().end_line), (5, 20));
    let statements = change.statements();
    assert_eq!(statements.len(), 7);
    assert!(statements.iter().all(|step| !step.external));
    assert_eq!(statements[0].table.namespace.as_ref().unwrap().text, "app");
    assert_eq!(statements[0].table.name.text, "sales");
    let reference = statements[0].shape.as_ref().unwrap();
    assert_eq!(reference.name.span.line, 6);
    assert_eq!(
        (reference.declaration.line, reference.declaration.end_line),
        (1, 3)
    );
    let Action::Create(fields) = &statements[0].action else {
        panic!("create")
    };
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].kind, Kind::Int);
    assert_eq!(fields[0].name.span.line, 2);
    assert_eq!(fields[1].kind, Kind::Bool);
    assert!(!fields[1].nullable);
    let Action::Insert(assignments) = &statements[3].action else {
        panic!("insert")
    };
    assert_eq!(assignments[0].1.value, Value::Int(i64::MIN));
    assert_eq!(assignments[1].1.value, Value::Bool(true));
    assert_eq!(assignments[2].1.value, Value::None);
    let Action::Update(values, (_, Predicate::Equal(right))) = &statements[4].action else {
        panic!("update")
    };
    assert_eq!(right.value, Value::Int(i64::MAX));
    assert_eq!(values[0].1.value, Value::Text("O'Brien # 中文".into()));
    assert_eq!(
        values[0].1.span.end_column,
        source.lines().nth(14).unwrap().chars().count() as u32 + 1
    );
    assert_eq!(
        statements[4].predicate_declaration.as_ref().unwrap().line,
        2
    );
    assert_eq!(
        statements[5].predicate_declaration.as_ref().unwrap().line,
        7
    );
}

#[test]
fn each_change_uses_its_own_facts_and_only_preceding_typed_predicate_columns() {
    let src = "change first:\n    create table t:\n        id: Int\n    drop table t\n    create table t:\n        code: Text\n    insert into t:\n        code = \"\"\n";
    let rest = "change second:\n    alter table t add column flag: Bool | None\n    alter table t rename column flag to enabled\n    update t:\n        set external = 1\n        where enabled is not None\n";
    let result = accepted(&format!("{src}{rest}"));
    let changes = &result.changes;
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[1].external_tables(), ["t"]);
    let last = &changes[1].statements()[2];
    assert!(last.external);
    assert_eq!(last.predicate_declaration.as_ref().unwrap().line, 10);
    refused(&format!(
        "{src}change second:\n    delete from t:\n        where code == \"x\""
    ));
    refused(&format!("{src}change first:\n    drop table t"));
    for name in [
        "current_date",
        "current_user",
        "t",
        "rowid",
        "oid",
        "unknown",
    ] {
        let result = refused(&format!(
            "change review:\n    insert into t:\n        {name} = 1\n    delete from t:\n        where {name} is not None"
        ));
        assert_eq!(result.diagnostics[0].location.line, 5);
        assert_eq!(result.diagnostics[0].location.column, 15);
    }
    refused(
        "change no_type:\n    alter table t rename column raw to id\n    update t:\n        set flag = False\n        where id == 1",
    );
}

#[test]
fn no_missing_duplicate_or_lossy_shape_projection() {
    let change = "change review:\n    create table t: Row\n";
    let valid = "shape Row:\n    id: Int\n    status: Text | None\n";
    let result = accepted(&format!("{change}{valid}"));
    let Action::Create(columns) = &result.changes[0].statements()[0].action else {
        panic!("create")
    };
    assert!(columns[1].nullable);
    refused(change);
    refused(&format!("{valid}{valid}{change}"));
    for item in [
        "cost: Decimal(12, 2)",
        "id: Int @tag",
        "id: Int ensure id > 0",
        "id: Int derive 1",
        "id: Int\n    id: Int",
        "id: Int\n    unique key on id",
        "id: Int\n    index key on id",
    ] {
        refused(&format!("shape Row:\n    {item}\n{change}"));
    }
}

#[test]
fn typed_assignments_names_and_table_lifetime_fail_closed() {
    let prefix =
        "change review:\n    create table t:\n        id: Int\n        flag: Bool | None\n";
    for tail in [
        "create table t:\n        x: Int",
        "alter table t add column id: Int | None",
        "alter table t add column value: Int",
        "alter table t rename column flag to id",
        "alter table t rename column id to value\n    insert into t:\n        id = 1",
        "alter table t rename column id to value\n    insert into t:\n        value = True",
        "insert into t:\n        id = 1\n        id = 2",
        "insert into t:\n        flag = True",
        "insert into t:\n        id = None",
        "update t:\n        set flag = 1\n        where id == 1",
        "update t:\n        set flag = True\n        set flag = False\n        where id == 1",
        "update t:\n        set flag = True\n        where id == True",
        "update t:\n        set flag = True\n        where id == 1\n        set flag = False",
        "delete from t:\n        where id == None",
        "delete from t:\n        where id is not None",
        "drop table t\n    drop table t",
        "drop table app.t",
        "drop table Upper",
        "drop table a.b.c",
    ] {
        refused(&format!("{prefix}    {tail}\n"));
    }
    for value in [
        "9223372036854775808",
        "-9223372036854775809",
        "1.0",
        "00",
        "1_0",
        "\"path\\t\"",
        "'text'",
        "\"a\tb\"",
    ] {
        refused(&format!(
            "change review:\n    insert into t:\n        v = {value}\n"
        ));
    }
    refused(&format!(
        "change review:\n    drop table {}",
        "a".repeat(64)
    ));
}

#[test]
fn block_validation_reports_in_source_order_without_partial_results() {
    let result = refused(
        "change a:\n    drop table T\nchange b:\n    drop table missing\n    drop table missing\n",
    );
    assert_eq!(result.diagnostics.len(), 2);
    assert_eq!(result.diagnostics[0].code, "PIE-P1000");
    assert_eq!(result.diagnostics[0].location.line, 2);
    assert_eq!(result.diagnostics[1].location.line, 5);
}

#[test]
fn change_limits_apply_before_unbounded_shape_expansion() {
    let mut source = String::from("shape Many:\n");
    for i in 0..250 {
        source.push_str(&format!("    field{i}: Int\n"));
    }
    source.push_str("change expand:\n");
    for i in 0..220 {
        source.push_str(&format!("    create table t{i}: Many\n"));
    }
    let result = refused(&source);
    assert!(
        result.diagnostics[0]
            .message
            .as_str()
            .unwrap()
            .contains("token budget")
    );
    let mut many = String::from("change many:\n");
    for i in 0..257 {
        many.push_str(&format!("    drop table t{i}\n"));
    }
    let result = refused(&many);
    assert!(
        result.diagnostics[0]
            .message
            .as_str()
            .unwrap()
            .contains("256")
    );
}

#[test]
fn structural_words_are_contextual_and_formatting_preserves_their_roles() {
    let source = r#"shape Row:
    change: Int
    set: Bool
    update: Text
source records: Row = postgres.table("app.records")
query change:
    from records
    select change, set, update

change update:
    create table change:
        set: Bool
        change: Int
    insert into change:
        set = True
        change = 1
    update change:
        set set = False
        where change == 1
"#;
    let before = accepted(source);
    assert_eq!(before.nodes.get(before.ast.unwrap()).definitions.len(), 3);
    let formatted = crate::source_format::format_source(source, None)
        .unwrap()
        .source
        .unwrap();
    let after = accepted(&formatted);
    let block = &after.changes[0];
    assert_eq!(block.name(), "update");
    let Action::Update(pairs, (name, _)) = &block.statements()[2].action else {
        panic!("update")
    };
    assert_eq!(pairs[0].0.text, "set");
    assert_eq!(pairs[0].1.value, Value::Bool(false));
    assert_eq!(name.text, "change");
}

#[test]
fn a_change_is_not_a_query_step_and_a_condition_cannot_be_omitted() {
    for source in [
        "query q:\n    from records\n    change demo:\n        drop table records\n",
        "change demo:\n    delete from t\n",
        "change demo:\n    update t:\n        set id = 1\n",
        "change demo:\n    update t:\n        where id == 1\n",
        "change demo:\n    delete from t:\n        where id == 1\n        where id == 2\n",
        "change demo:\n    drop table t;\n",
        "change demo:\n    insert into t:\n        id = 1 + 2\n",
    ] {
        refused(source);
    }
}

/// A change value has the modern spelling of a query literal; the retired one is named at
/// its own place, and the same word as text or as a name is none.
#[test]
fn change_values_refuse_lowercase_booleans() {
    let source = |yes: &str, no: &str| {
        format!(
            "change c:\n    create table t:\n        update: Bool\n        note: Text\n    insert into t:\n        update = {yes}\n        note = \"true\"\n    update t:\n        set update = {no}\n        where update == {yes}\n"
        )
    };
    accepted(&source("True", "False"));
    let result = refused(&source("true", "false"));
    let found: Vec<_> = (result.diagnostics.iter())
        .map(|d| {
            let message = d.message.as_str().unwrap();
            (d.code.as_str(), d.location.line, d.location.column, message)
        })
        .collect();
    let retired = "This spelling is not accepted by the modern syntax.";
    let (yes, no) = (
        format!("{retired} Use True."),
        format!("{retired} Use False."),
    );
    assert_eq!(
        found,
        [
            ("PIE-P1000", 6, 18, yes.as_str()),
            ("PIE-P1000", 9, 22, no.as_str()),
            ("PIE-P1000", 10, 25, yes.as_str()),
        ]
    );
}

#[test]
fn recover_bad_literals_and_filters_with_change_specific_guidance() {
    let result = refused(
        "change a:\n    insert into t:\n        col =\nchange b:\n    delete from t:\n        where id = 3\n",
    );
    let diagnostics = &result.diagnostics;
    assert_eq!(diagnostics.len(), 2);
    assert!(
        diagnostics[0]
            .message
            .as_str()
            .unwrap()
            .contains("True, False or None")
    );
    assert!(
        diagnostics[1]
            .message
            .as_str()
            .unwrap()
            .contains("Use `==` to compare")
    );
}

/// Each range of hidden characters is refused at both ends, with the code point in the
/// message, and the code points just outside it are text.
#[test]
fn change_text_refuses_each_hidden_range_at_both_ends() {
    const RANGES: [(u32, u32); 17] = [
        (0x00AD, 0x00AD),
        (0x034F, 0x034F),
        (0x061C, 0x061C),
        (0x115F, 0x1160),
        (0x17B4, 0x17B5),
        (0x180B, 0x180F),
        (0x200B, 0x200F),
        (0x2028, 0x202E),
        (0x2060, 0x206F),
        (0x3164, 0x3164),
        (0xFE00, 0xFE0F),
        (0xFEFF, 0xFEFF),
        (0xFFA0, 0xFFA0),
        (0xFFF0, 0xFFFB),
        (0x1BCA0, 0x1BCA3),
        (0x1D173, 0x1D17A),
        (0xE0000, 0xE0FFF),
    ];
    let source = |code: u32| {
        let text = char::from_u32(code).expect("a scalar value");
        format!(
            "change c:\n    create table t:\n        note: Text\n    insert into t:\n        note = \"a{text}b\"\n"
        )
    };
    for (first, last) in RANGES {
        for code in [first, last] {
            let result = refused(&source(code));
            let messages: Vec<_> = result
                .diagnostics
                .iter()
                .map(|d| d.message.as_str().unwrap().to_owned())
                .collect();
            assert_eq!(
                messages,
                [format!(
                    "Use change text without invisible or direction-changing characters (found U+{code:04X})."
                )]
            );
        }
        for code in [first - 1, last + 1] {
            if !RANGES.iter().any(|&(a, b)| (a..=b).contains(&code)) {
                accepted(&source(code));
            }
        }
    }
}
