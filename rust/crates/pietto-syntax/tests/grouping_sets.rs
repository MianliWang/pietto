//! `rollup(...)`, `cube(...)` and `grouping sets(...)` in GROUP BY: the parsed clause, where the
//! four words stay names, and the one spelling `pietto fmt` writes.

use pietto_ast::ast_nodes::{Ast, Definition, GroupByClause, GroupingSetsKind, Id, NameOrDotted};
use pietto_ast::codec::{decode_document, encode_document};
use pietto_syntax::parser_api::parse_source;
use pietto_syntax::source_format::{canonical_source, format_source};

fn query(group_by: &str) -> String {
    format!("query q:\n    from sales\n    group by {group_by}\n    select n = count()\n")
}

fn diagnostics(source: &str) -> Vec<(String, String, i64, i64)> {
    let found = parse_source(source, None).diagnostics;
    (found.iter())
        .map(|d| {
            let message = d.message.as_str().expect("no surrogate").to_owned();
            let (line, column) = (d.location.line, d.location.column);
            (d.code.to_string(), message, line, column)
        })
        .collect()
}

fn clause<R>(source: &str, read: impl FnOnce(&Ast, Id<GroupByClause>) -> R) -> R {
    let result = parse_source(source, None);
    assert!(result.diagnostics.is_empty(), "{:?}", diagnostics(source));
    let ast = &result.nodes;
    let Definition::QueryDef(query) = ast.get(result.ast.expect("a script")).definitions[0] else {
        panic!("a query")
    };
    read(ast, ast.get(query).group_by_clause.expect("a GROUP BY"))
}

fn name(ast: &Ast, key: NameOrDotted) -> String {
    match key {
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
    }
}

type Form = (GroupingSetsKind, Vec<Vec<i64>>);

/// The key names as written, and each form's kind with the key positions of its sets.
fn parsed(source: &str) -> (Vec<String>, Vec<Form>) {
    clause(source, |ast, id| {
        let clause = ast.get(id);
        let names = (clause.items.iter()).map(|&item| name(ast, ast.get(item).key));
        let forms = clause.grouping_sets.iter().map(|&form| {
            let form = ast.get(form);
            let sets = form.sets.iter().map(|&set| ast.get(set).keys.clone());
            (form.kind, sets.collect())
        });
        (names.collect(), forms.collect())
    })
}

#[test]
fn each_form_reads_its_names_by_position() {
    use GroupingSetsKind::{Cube, Rollup, Sets};
    let names = |items: &[&str]| {
        items
            .iter()
            .map(|&item| item.to_owned())
            .collect::<Vec<_>>()
    };
    for (written, items, forms) in [
        (
            "rollup(region, nation)",
            &["region", "nation"][..],
            vec![(Rollup, vec![vec![0, 1]])],
        ),
        (
            "cube(region, s.nation,)",
            &["region", "s.nation"],
            vec![(Cube, vec![vec![0, 1]])],
        ),
        (
            "grouping sets((region, nation), (region), ())",
            &["region", "nation", "region"],
            vec![(Sets, vec![vec![0, 1], vec![2], vec![]])],
        ),
        (
            "grouping sets(region, (nation,),)",
            &["region", "nation"],
            vec![(Sets, vec![vec![0], vec![1]])],
        ),
        (
            "year, rollup(region), month",
            &["year", "region", "month"],
            vec![(Rollup, vec![vec![1]])],
        ),
        (
            "rollup(a), cube(b, c)",
            &["a", "b", "c"],
            vec![(Rollup, vec![vec![0]]), (Cube, vec![vec![1, 2]])],
        ),
        ("grouping sets(())", &[], vec![(Sets, vec![vec![]])]),
    ] {
        assert_eq!(parsed(&query(written)), (names(items), forms), "{written}");
    }
}

#[test]
fn a_block_takes_the_forms_as_a_line_does() {
    let block = "query q:\n    from sales\n    group by:\n        year\n        rollup(\n            region,\n            nation\n        )\n    select n = count()\n";
    assert_eq!(
        parsed(block),
        parsed(&query("year, rollup(region, nation)"))
    );
}

#[test]
fn the_four_words_stay_names_everywhere_else() {
    // As a key, a field, an output, a binding, a query and a call outside GROUP BY.
    let source = "\
def rollup(x: Text) -> Text: return x

query cube:
    from sets
    let grouping = rollup(sets.cube)
    where rollup(sets.rollup) == \"x\"
    group by rollup, cube, grouping, sets.sets
    select:
        rollup
        cube
        sets = rollup(sets.sets)
        n = count()
    order by rollup, cube
";
    let result = parse_source(source, None);
    assert!(result.diagnostics.is_empty(), "{:?}", diagnostics(source));
    let ast = &result.nodes;
    let Definition::QueryDef(query) = ast.get(result.ast.expect("a script")).definitions[1] else {
        panic!("a query")
    };
    let clause = ast.get(ast.get(query).group_by_clause.expect("a GROUP BY"));
    assert_eq!(clause.items.len(), 4);
    assert!(clause.grouping_sets.is_empty());
}

#[test]
fn a_plain_group_by_writes_the_document_it_wrote_before() {
    for (written, held) in [("region", false), ("rollup(region)", true)] {
        let result = parse_source(&query(written), None);
        let root = result.ast.map(Id::raw);
        let document = encode_document(&result.nodes, root).expect("a document");
        assert_eq!(document.contains("\"grouping_sets\""), held, "{written}");
        let (ast, root) = decode_document(&document).expect("it reads back");
        assert_eq!(encode_document(&ast, root).expect("a document"), document);
    }
}

#[test]
fn a_form_refuses_what_a_group_by_refuses() {
    let hint = " `group by` lists names: select the value under a name in one query, then group \
                by that name in another that reads it with `from`.";
    let form = " Subtotals are items of `group by` in lower case that hold names: `rollup(a, b)`, \
                `cube(a, b)` or `grouping sets((a, b), (a), ())`.";
    for (written, column, message) in [
        // Other calls keep the text for a computed key.
        (
            "lower(region)",
            19,
            format!("Unexpected '('; expected ',' or end of line.{hint}"),
        ),
        (
            "ROLLUP(region)",
            20,
            format!("Unexpected '('; expected ',' or end of line.{form}"),
        ),
        (
            "rollup(lower(region))",
            26,
            format!("Unexpected '('; expected ')' or ','.{hint}"),
        ),
        (
            "rollup()",
            21,
            "Unexpected ')'; expected a name.".to_owned(),
        ),
        ("cube(1)", 19, "Unexpected '1'; expected a name.".to_owned()),
        (
            "grouping sets()",
            28,
            "Unexpected ')'; expected a name or '('.".to_owned(),
        ),
        (
            "grouping sets",
            23,
            "Unexpected 'sets'; expected ',' or end of line.".to_owned(),
        ),
        (
            "rollup region",
            21,
            "Unexpected 'region'; expected ',' or end of line.".to_owned(),
        ),
        ("region, =", 22, format!("Unexpected '='.{hint}")),
    ] {
        let found = diagnostics(&query(written));
        let expected = ("PIE-P1000".to_owned(), message, 3, column);
        assert_eq!(found, [expected], "{written}");
    }
}

#[test]
fn fmt_writes_one_spelling() {
    for (written, formatted) in [
        ("rollup (region,nation)", "rollup(region, nation)"),
        ("cube( region )", "cube(region)"),
        (
            "grouping  sets ((region,nation),region,( ))",
            "grouping sets((region, nation), (region), ())",
        ),
        (
            "grouping sets(s.region, (nation))",
            "grouping sets((s.region), (nation))",
        ),
        ("grouping sets((region), ())", "grouping sets((region), ())"),
    ] {
        let result = format_source(&query(written), None).expect("formatted");
        let text = result.source.expect("no error");
        assert_eq!(text, query(formatted), "{written}");
        // The second pass changes nothing, and the program is the same but for its places.
        let again = format_source(&text, None).expect("formatted").source;
        assert_eq!(again.as_deref(), Some(text.as_str()));
        assert_eq!(parsed(&text), parsed(&query(written)), "{written}");
        assert_eq!(canonical_source(&query(written)).expect("canonical"), text);
    }
}
