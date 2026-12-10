//! Q2 (a) for the three `_header_admission_trace` rows: Python wraps `ProjectParseCheckResult`,
//! `_finish_selected_input` and `normalize_project_query_names` in pass-through spies. Rust has
//! no seam there, so each port reads the same facts from the returned result: the public rows,
//! the per-input path of each diagnostic, and whether the returned script is the normalized one
//! (`normalize_project_query_names` rewrites a query's `let` declarations into its
//! `let_clause`; a refused header returns before it, keeping the authored declarations).

use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_project_core::_project::model::ProjectParseCheckResult;
use pyvalue::PyStr;

use crate::forge::Project;

const HEADER: &str = "shape Row:\n    id: Int\n    plain: Int\n    label: Text\nsource rows: Row = postgres.table(\"rows\")\n";
/// `FIRST - 1`: the header's line count.
const SHIFT: i64 = 5;
const POSITION: &str = "PIE-S2355";
const POSITION_MESSAGE: &str = "Query parameters are not available in this position.";
const COLLISION: &str = "PIE-S2354";
const DECLARATION: &str = "PIE-S2353";
const KIND_MESSAGE: &str =
    "Query parameter type must be Bool, Int, Float, Text, Decimal(p, s), Date, Timestamp or UUID.";
const COUNT: &str = "PIE-S2358";

type Row = (String, String, i64, i64);

/// `check_project_parse_only(_project(tmp_path, body))`.
fn parsed(body: &str) -> (Ast, std::sync::Arc<ProjectParseCheckResult>) {
    let project = Project::new(
        "qp",
        &[
            (
                "pietto.toml",
                "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", &format!("{HEADER}{body}")),
        ],
    );
    let stages = project.parse();
    (stages.ast, stages.parsed)
}

/// `_header_error_rows(parsed.diagnostics)`, each also asserted at `main.pietto` (the rebased
/// project-relative path of `_finish_selected_input`'s diagnostics).
fn rows(parsed: &ProjectParseCheckResult) -> Vec<Row> {
    (parsed.diagnostics.iter())
        .map(|item| {
            assert_eq!(item.location.path, Some(PyStr::from("main.pietto")));
            (
                item.code.clone(),
                item.message.as_str().expect("a str").to_owned(),
                item.location.line - SHIFT,
                item.location.column,
            )
        })
        .collect()
}

fn row(code: &str, message: &str, line: i64, column: i64) -> Row {
    (code.to_owned(), message.to_owned(), line, column)
}

/// (authored `let` declarations kept, `let_clause` present) of the returned query `q`.
fn naming(ast: &Ast, parsed: &ProjectParseCheckResult) -> (bool, bool) {
    let script = ast.get(parsed.parsed_inputs[0].script);
    let Some(Definition::QueryDef(query)) = script.definitions.last() else {
        panic!("the last definition is query q")
    };
    let query = ast.get(*query);
    (
        !query.naming_declarations.is_empty(),
        query.let_clause.is_some(),
    )
}

/// tests/test_project_query_parameters.py::test_mixed_parameter_refusals_retain_rebased_direct_diagnostic_identity
#[test]
fn test_mixed_parameter_refusals_retain_rebased_direct_diagnostic_identity() {
    let body = "query q(p: Int):\n    from rows\n    let held = p + 1\n    select:\n        n = lag(id, p + 1) window(order by held)\n";
    let (ast, parsed) = parsed(body);
    assert!(!parsed.ok());
    assert_eq!(
        rows(&parsed),
        [
            row(POSITION, POSITION_MESSAGE, 5, 21),
            row(POSITION, POSITION_MESSAGE, 5, 44),
        ]
    );
    // The direct read (5, 21) is the raw diagnostic, deferred past normalization; (5, 44) is the
    // indirect read through `held`, found only on the normalized query, so normalization ran.
    assert_eq!(naming(&ast, &parsed), NORMALIZED);
}

const AUTHORED: (bool, bool) = (true, false);
const NORMALIZED: (bool, bool) = (false, true);

/// tests/test_project_query_parameters.py::test_other_header_errors_keep_the_raw_result_and_diagnostic_objects
#[test]
fn test_other_header_errors_keep_the_raw_result_and_diagnostic_objects() {
    let position = row(POSITION, POSITION_MESSAGE, 5, 21);
    let cases: [(&str, &str, &str, &str, Vec<Row>); 4] = [
        (
            "declaration",
            "p: Json",
            "held = p + 1",
            "n = lag(id, p + 1) window(order by held)",
            vec![row(DECLARATION, KIND_MESSAGE, 1, 9), position.clone()],
        ),
        (
            "duplicate",
            "p: Int, p: Int",
            "held = p + 1",
            "n = lag(id, p + 1) window(order by held)",
            vec![
                row("PIE-S2001", "Duplicate parameter name in query q: p", 1, 17),
                position.clone(),
            ],
        ),
        (
            "count",
            "p: Text",
            "held = p",
            "n = lag(id, p) window(order by held)",
            vec![row(
                COUNT,
                "A window count parameter must be declared Int, not Int | None.",
                5,
                21,
            )],
        ),
        (
            "collision",
            "p: Int",
            "held = p + 1",
            "p",
            vec![row(
                COLLISION,
                "Query parameter name is also a field, let, relation, output or window name.",
                5,
                9,
            )],
        ),
    ];
    for (case, header, binding, projection, expected) in cases {
        let body = format!(
            "query q({header}):\n    from rows\n    let {binding}\n    select:\n        {projection}\n"
        );
        let (ast, parsed) = parsed(&body);
        assert!(!parsed.ok(), "{case}");
        assert_eq!(rows(&parsed), expected, "{case}");
        // `normalizations == []`: the authored query comes back, declarations unmoved.
        assert_eq!(naming(&ast, &parsed), AUTHORED, "{case}");
    }
}

/// tests/test_project_query_parameters.py::test_naming_refusal_restores_raw_parameter_errors_without_inventing_indirect_reads
#[test]
fn test_naming_refusal_restores_raw_parameter_errors_without_inventing_indirect_reads() {
    let cases = [
        (
            "before_from",
            "    let held = p + 1\n    from rows\n",
            "A row-value let must follow FROM and every JOIN and precede WHERE",
            2,
            5,
        ),
        (
            "duplicate",
            "    from rows\n    let held = p + 1\n    let held = p + 2\n",
            "Duplicate query local name: held",
            4,
            6,
        ),
    ];
    for (case, bindings, message, naming_line, read_line) in cases {
        let body = format!(
            "query q(p: Int):\n{bindings}    select:\n        n = lag(id, p + 1) window(order by held)\n"
        );
        let (ast, parsed) = parsed(&body);
        assert!(!parsed.ok(), "{case}");
        // Only the raw direct read (column 21) follows the naming refusal: no indirect read
        // through the refused `held` is invented.
        assert_eq!(
            rows(&parsed),
            [
                row("PIE-S2604", message, naming_line, 5),
                row(POSITION, POSITION_MESSAGE, read_line, 21),
            ],
            "{case}"
        );
        // `len(normalizations) == 1`: the declarations left the authored list.
        assert!(!naming(&ast, &parsed).0, "{case}");
    }
}
