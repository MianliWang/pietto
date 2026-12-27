//! `tests/test_project_parse_only_check.py`: the parse-only project check.
//!
//! `test_parse_only_project_check_does_not_enter_compiler_pipeline` forbids the single-file
//! `analyze`, `build_ir`, `emit_postgres_sql` and `emit_mysql_sql`: `build_ir` and the emitters are
//! crate-graph-enforced (pietto-project links neither pietto-ir nor pietto-sql) and no source of
//! pietto-project or pietto-project-core calls `pietto_semantic::semantic::analyzer::analyze`
//! (`parse_only_sources_never_call_the_single_file_analyzer` below); the public result is ported.

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_ast::codec::encode_document;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation, StrOrPath};
use pietto_project::_project::check::_parse_only;
use pietto_project_core::_project::model::ProjectInput;
use pietto_syntax::parser_api::parse_source;
use pyvalue::PyStr;

use super::sources::{DEF_HEAD, RECURSION_LIMIT};
use crate::forge::Project;

/// The node's encoding without the `$inlined` provenance marks, which Python's dataclass
/// equality does not compare.
fn encoded(ast: &Ast, expr: Expr) -> String {
    let document = encode_document(ast, Some(expr.raw())).expect("encode");
    let marks = regex::Regex::new(r#","\$inlined":\[(\{[^{}]*\},?)*\]"#).expect("a regex");
    marks.replace_all(&document, "").into_owned()
}

fn input(path: &str, status: &str) -> Arc<ProjectInput> {
    Arc::new(ProjectInput {
        path: PyStr::from(path),
        status: status.to_owned(),
    })
}

/// tests/test_project_parse_only_check.py::test_a_def_call_in_a_relationship_predicate_is_inlined
///
/// The expected template is Python's `replace(written, body=replace(written.body, left=argument))`:
/// the parsed template with the call on the left replaced by its argument, compared node by node.
#[test]
fn test_a_def_call_in_a_relationship_predicate_is_inlined() {
    let source = format!(
        "{DEF_HEAD}relationship link(row: Row, other: Other):\n    idi(other.row_id) == row.id\n"
    );
    let path = PyStr::from("a.pietto");
    let parsed = parse_source(&source, Some(StrOrPath::Str(&path)));
    assert!(parsed.diagnostics.is_empty());
    let nodes = &parsed.nodes;
    let [written] = nodes
        .get(parsed.ast.expect("a script"))
        .relationship_templates[..]
    else {
        panic!("one template")
    };
    let written = nodes.get(written);
    let Expr::ComparisonExpr(body) = written.body else {
        panic!("a comparison")
    };
    let body = nodes.get(body);
    let Expr::CallExpr(call) = body.left else {
        panic!("a call")
    };
    let [argument] = nodes.get(call).arguments[..] else {
        panic!("one argument")
    };

    let stages = Project::new("parse_only_def_inline", &[("a.pietto", &source)]).parse();
    assert!(stages.parsed.ok() && stages.parsed.errors.is_empty());
    assert!(stages.parsed.diagnostics.is_empty());
    let [module] = &stages.parsed.parsed_inputs[..] else {
        panic!("one module")
    };
    let ast = &stages.ast;
    let [template] = ast.get(module.script).relationship_templates[..] else {
        panic!("one template")
    };
    let template = ast.get(template);
    assert_eq!(template.name, written.name);
    assert_eq!(template.parameters.len(), written.parameters.len());
    for (actual, expected) in template.parameters.iter().zip(&written.parameters) {
        assert_eq!(
            encode_document(ast, Some(actual.raw())).expect("encode"),
            encode_document(nodes, Some(expected.raw())).expect("encode")
        );
    }
    let Expr::ComparisonExpr(inlined) = template.body else {
        panic!("a comparison")
    };
    let inlined = ast.get(inlined);
    assert_eq!(inlined.operator, body.operator);
    assert_eq!(encoded(ast, inlined.left), encoded(nodes, argument));
    assert_eq!(encoded(ast, inlined.right), encoded(nodes, body.right));
}

/// tests/test_project_parse_only_check.py::test_a_retired_cast_type_argument_is_refused_before_any_def_check
#[test]
fn test_a_retired_cast_type_argument_is_refused_before_any_def_check() {
    let source = format!(
        "{DEF_HEAD}def f(x: Int) -> Float: return cast(x as Float(f(1)))\n\
         def g(x: Int) -> Int: return x\n\
         query q:\n    from rows\n    select:\n        v = f(g(id))\n"
    );
    let stages = Project::new("parse_only_retired_cast", &[("a.pietto", &source)]).parse();
    assert!(stages.parsed.errors.is_empty());
    assert_eq!(stages.parsed.inputs, [input("a.pietto", "error")]);
    let suggestion = "Use 'Float(value)' or 'Decimal(value, precision, scale)'; \
                      other conversions remain unsupported.";
    let expected = Diagnostic {
        code: "PIE-P1000".to_owned(),
        severity: Severity::Error,
        message: PyStr::from(
            format!("This spelling is not accepted by the modern syntax. {suggestion}").as_str(),
        ),
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from("a.pietto")),
            line: 13,
            column: 32,
            end_line: None,
            end_column: None,
        }),
        suggestion: Some(PyStr::from(suggestion)),
        fixes: Vec::new(),
        related: Vec::new(),
    };
    assert_eq!(stages.parsed.diagnostics, [Arc::new(expected)]);
}

/// tests/test_project_parse_only_check.py::test_parse_only_project_check_bounds_recursion_per_module
///
/// Divergence D-l5fx-pcore-1 (lane capbound): the capture check of `b.pietto` exceeds Python's
/// frames, so 0.2.3 refuses that module alone with PIE-S2006 (checked with `oracle/venv-0.2.3`).
#[test]
fn test_parse_only_project_check_bounds_recursion_per_module() {
    let b = capture_let(3000);
    let stages = Project::new(
        "parse_only_recursion",
        &[
            (
                "a.pietto",
                "query valid:\n    from rows\n    select:\n        id\n",
            ),
            ("b.pietto", &b),
        ],
    )
    .parse();
    assert!(
        !stages.parsed.ok() && stages.parsed.errors.is_empty(),
        "{:?} {:?}",
        stages.parsed.inputs,
        stages.parsed.diagnostics
    );
    assert_eq!(
        stages.parsed.inputs,
        [input("a.pietto", "parsed"), input("b.pietto", "parsed")]
    );
    let expected = Diagnostic {
        code: "PIE-S2006".to_owned(),
        severity: Severity::Error,
        message: PyStr::from(RECURSION_LIMIT),
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from("b.pietto")),
            line: 1,
            column: 1,
            end_line: Some(17),
            end_column: Some(20),
        }),
        suggestion: None,
        fixes: Vec::new(),
        related: Vec::new(),
    };
    assert_eq!(stages.parsed.diagnostics, [Arc::new(expected)]);
}

/// A LATERAL let with capture lines whose WHERE is an `and` chain of `conjuncts` terms.
fn capture_let(conjuncts: usize) -> String {
    let condition = vec!["ys.id == xs.id"; conjuncts].join(" and ");
    format!(
        "shape A:\n    id: Int\n\
         source xs: A = postgres.table(\"xs\")\n\
         source ys: A = postgres.table(\"ys\")\n\
         query q:\n    let w:\n        capture xs\n        from ys\n\
         \x20       where {condition}\n\
         \x20       select:\n            yid = id\n\
         \x20   from xs\n    let o = w\n    cross join o\n\
         \x20   select:\n        id\n        yid = o.yid\n"
    )
}

/// The capture check's bound follows each caller's Python frames at `_check_project_parse_only`'s
/// callees (lane capbound): on CPython 3.13.13 (`oracle/venv-0.2.3`,
/// `tools/capbound/stage_probe.py` names the stage) the oracle's capture check accepts at most 493
/// conjuncts on `check --project` (993 frames), 492 on `explain --project` and `emit-sql --project
/// --all` (991), 491 on `pietto lsp`'s root pass (989) and 490 on `emit-sql --project` (988); one
/// more refuses the module with PIE-S2006.
#[test]
fn parse_only_capture_bound_follows_the_callers_frames() {
    for (frames, accepted) in [(993, 493), (991, 492), (989, 491), (988, 490)] {
        for (conjuncts, refused) in [(accepted, false), (accepted + 1, true)] {
            let project = Project::new("capture_bound", &[("b.pietto", &capture_let(conjuncts))]);
            let mut ast = Ast::new();
            let parsed = _parse_only(
                &mut ast,
                &pietto_project::py::StrOrPath::Path(project.root.clone()),
                &IndexMap::new(),
                &BTreeSet::new(),
                frames,
            );
            let codes: Vec<&str> = parsed
                .diagnostics
                .iter()
                .map(|item| item.code.as_str())
                .collect();
            let want: &[&str] = if refused { &["PIE-S2006"] } else { &[] };
            assert_eq!(codes, want, "{frames} frames, {conjuncts} conjuncts");
        }
    }
}

/// The completion's row typing of a used `let` relation's WHERE raises Python's RecursionError
/// past the frames each caller holds at `build_project_completed_semantic_result` (lane
/// capbound2, CPython 3.13.13, `tools/capbound2/frames_probe.py`): 9 on `check --project`, 8 on
/// `explain --project` and `emit-sql --project --all`, 11 on `emit-sql --project`, 12 on `pietto
/// lsp`'s root pass. A no-join `let` is typed 10 frames below it, a joined one 9, then 2 frames a
/// conjunct and 4 under the last comparison, so the oracle accepts 489 conjuncts at 8 and 9 frames
/// and 488 at 11 and 12 (capture), and 490 at 8 and 9, 489 at 11 and 488 at 12 (join).
#[test]
fn completion_bound_follows_the_callers_frames() {
    let joined = |conjuncts| {
        capture_let(conjuncts)
            .replace(
                "        capture xs\n        from ys\n",
                "        from ys\n        cross join xs\n",
            )
            .replace("yid = id", "yid = ys.id")
    };
    let cases = [
        ("capture", 489, 8, false),
        ("capture", 489, 9, false),
        ("capture", 489, 10, false),
        ("capture", 489, 11, true),
        ("capture", 489, 12, true),
        ("capture", 488, 12, false),
        ("capture", 488, 13, true),
        ("join", 489, 11, false),
        ("join", 489, 12, true),
        ("join", 488, 12, false),
        ("join", 488, 13, false),
        ("join", 488, 14, true),
    ];
    // The bin's command stack: a debug build types these chains deeper than a test thread's.
    let run = move || {
        for (shape, conjuncts, depth, refused) in cases {
            let text = if shape == "join" {
                joined(conjuncts)
            } else {
                capture_let(conjuncts)
            };
            check_completion(shape, &text, conjuncts, depth, refused);
        }
    };
    let thread = std::thread::Builder::new().stack_size(512 << 20).spawn(run);
    thread.expect("a thread").join().expect("the cases");
}

fn check_completion(shape: &str, text: &str, conjuncts: usize, depth: usize, refused: bool) {
    use pietto_project_core::_project::model::build_empty_project_semantic_result;
    use pietto_project_core::_project::project_completed_semantics::build_project_completed_semantic_result_at;
    let project = Project::new("completion_bound", &[("b.pietto", text)]);
    let mut ast = Ast::new();
    let parsed = _parse_only(
        &mut ast,
        &pietto_project::py::StrOrPath::Path(project.root.clone()),
        &IndexMap::new(),
        &BTreeSet::new(),
        993,
    );
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let completed = build_project_completed_semantic_result_at(&mut ast, &semantic, depth);
    assert_eq!(
        completed.is_err(),
        refused,
        "{shape}: {conjuncts} conjuncts at {depth} frames"
    );
}

/// tests/test_project_parse_only_check.py::test_parse_only_project_check_does_not_enter_compiler_pipeline
#[test]
fn test_parse_only_project_check_does_not_enter_compiler_pipeline() {
    let stages = Project::new(
        "parse_only_no_compiler",
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n",
            ),
            (
                "semantically_invalid.pietto",
                "table report:\n    from missing\n    select:\n        id\n",
            ),
        ],
    )
    .parse();
    assert!(stages.parsed.ok());
    assert_eq!(
        stages.parsed.inputs,
        [input("semantically_invalid.pietto", "parsed")]
    );
}

/// The static half of the compiler-pipeline forbids (this file's and
/// `test_project_semantic_model.py`'s): the project crates' sources never name the single-file
/// analyzer entry.
#[test]
fn parse_only_sources_never_call_the_single_file_analyzer() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut stack = vec![
        crates.join("pietto-project-core/src"),
        crates.join("pietto-project/src"),
    ];
    let mut files = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("a source dir") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files += 1;
                let text = std::fs::read_to_string(&path).expect("a source");
                assert!(
                    !text.contains("analyzer::analyze(") && !text.contains("semantic::analyze("),
                    "{} calls the single-file analyzer",
                    path.display()
                );
            }
        }
    }
    assert!(files > 50);
}
