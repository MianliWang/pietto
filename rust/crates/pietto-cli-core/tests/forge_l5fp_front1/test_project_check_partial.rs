//! `tests/test_project_check_partial.py` (base `c32efdd`). Python wraps
//! `check_project_parse_only` and `_project_editor_facts` with `monkeypatch` to see each pass's
//! `exclude` and each projection; here pietto-project's `forge-counters` records them (INDEX Q2
//! (b), lead 09:18Z: the counter's test in pietto-cli-core). The CLI side is the `pietto` bin.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_diag::errors::{Severity, SourceLocation};
use pietto_project::_project::check::{
    ProjectDiagnosticsReport, ProjectEditorDiagnostics, check_project_editor_diagnostics,
    check_project_parse_only, selected_project_paths,
};
use pietto_project::_project::json_v2::{_cli_error_to_json_dict, _diagnostic_to_json_dict};
use pietto_project::forge_counters::{PASSES, PROJECTED};
use pietto_project::py::StrOrPath;
use pyvalue::PyStr;
use serde_json::Value;

use super::dumps;

const MODELS: &str = "shape User:\n    id: UUID\n    email: Text | None\n\n\
                      source users: User = postgres.table(\"public.users\")\n\n\
                      def pos(x: Int) -> Bool:\n    return x > 0\n\n\
                      export (\n    shape User,\n    source users,\n    def pos,\n)\n";
const USES: &str = "from \"models.pietto\" import (\n    source users,\n)\n\n";
const SYNTAX: &str = "table broken:\n    from users\n    select\n        id\n";

const IMPORTS_ORDERS: &str = "from \"b.pietto\" import source orders\n\n\
                              table c_rows:\n    from orders\n    select:\n        id\n";

/// A source with the model `orders`, and what the module exports.
fn beside_model(source: &str, exports: &str) -> String {
    format!(
        "shape Order:\n    id: Int\n\nsource {source}: Order = postgres.table(\"orders\")\n\n\
         model orders:\n    n = count()\n\nexport {exports}\n"
    )
}

fn semantic() -> String {
    format!(
        "{USES}table active:\n    from users\n    where nope is None\n    select:\n        id\n"
    )
}

fn naming() -> String {
    format!(
        "{USES}query emails:\n    from users\n    let n = 1\n    let n = 2\n    select:\n        \
         email\n"
    )
}

fn after_naming() -> String {
    format!(
        "{USES}query lagged(who: Int):\n    let who = users\n    from users\n    select:\n        id\n"
    )
}

fn plain(name: &str) -> String {
    format!("table {name}:\n    from users\n    select:\n        id\n")
}

fn bad_import(item: &str, name: &str) -> String {
    format!(
        "from \"models.pietto\" import (\n    source users,\n    {item},\n)\n\n{}",
        plain(name)
    )
}

fn cycle_e() -> String {
    "from \"f.pietto\" import (\n    table f_rows,\n)\n\ntable e_rows:\n    from f_rows\n    \
     select:\n        id\n\nexport (\n    table e_rows,\n)\n"
        .to_owned()
}

fn cycle_f() -> String {
    format!(
        "from \"e.pietto\" import (\n    table e_rows,\n)\n{USES}{}\nexport (\n    table f_rows,\n)\n",
        plain("f_rows")
    )
}

fn imports(targets: &[&str]) -> String {
    targets
        .iter()
        .map(|target| {
            let stem = target.strip_suffix(".pietto").expect("a module");
            format!("from \"{target}\" import (\n    table {stem}_rows,\n)\n")
        })
        .collect()
}

fn exporting(name: &str, body: &str) -> String {
    format!("{body}\nexport (\n    table {name}_rows,\n)\n")
}

/// `_not_checked(path, line, target, *failed)`.
fn not_checked(path: &str, line: i64, target: &str, failed: &[&str]) -> (SourceLocation, String) {
    let (last, rest) = failed.split_last().expect("a failed module");
    let listed = if rest.is_empty() {
        (*last).to_owned()
    } else {
        format!("{} and {last}", rest.join(", "))
    };
    let verb = if failed.len() == 1 { "has" } else { "have" };
    let end = 6 + i64::try_from(target.len()).expect("a length") + 2;
    (
        SourceLocation {
            path: Some(PyStr::from(path)),
            line,
            column: 6,
            end_line: Some(line),
            end_column: Some(end),
        },
        format!("Not checked: this module imports {listed}, which {verb} errors."),
    )
}

type Files = Vec<(&'static str, Vec<u8>)>;

/// One `_CASES` entry: its modules, the modules each pass leaves out, every module left out in
/// the end, the not-checked messages, and the codes each checked module reports.
struct Case {
    files: Files,
    passes: Vec<Vec<&'static str>>,
    left_out: Vec<&'static str>,
    not_checked: Vec<(SourceLocation, String)>,
    codes: Vec<(&'static str, &'static str)>,
}

fn files(items: Vec<(&'static str, String)>) -> Files {
    let mut out = vec![("models.pietto", MODELS.as_bytes().to_vec())];
    out.extend(
        items
            .into_iter()
            .map(|(path, text)| (path, text.into_bytes())),
    );
    out
}

fn with_a(items: Vec<(&'static str, String)>) -> Files {
    let mut all = vec![("a.pietto", semantic())];
    all.extend(items);
    files(all)
}

/// `_CASES`, in its order.
#[allow(clippy::too_many_lines)]
fn cases() -> Vec<(&'static str, Case)> {
    let semantic_cycle = || with_a(vec![("e.pietto", cycle_e()), ("f.pietto", cycle_f())]);
    let longer: Vec<(&'static str, String)> = [("e", "f"), ("f", "g"), ("g", "e"), ("k", "e")]
        .into_iter()
        .map(|(name, target)| {
            let path: &'static str = match name {
                "e" => "e.pietto",
                "f" => "f.pietto",
                "g" => "g.pietto",
                _ => "k.pietto",
            };
            let body = format!(
                "{}{USES}{}",
                imports(&[&format!("{target}.pietto")]),
                plain(&format!("{name}_rows"))
            );
            (path, exporting(name, &body))
        })
        .collect();
    vec![
        (
            "stages",
            Case {
                files: with_a(vec![
                    ("b.pietto", naming()),
                    ("c.pietto", SYNTAX.to_owned()),
                    ("d.pietto", after_naming()),
                    ("e.pietto", cycle_e()),
                    ("f.pietto", cycle_f()),
                ]),
                passes: vec![
                    vec![],
                    vec!["c"],
                    vec!["b", "c", "e", "f"],
                    vec!["b", "c", "d", "e", "f"],
                ],
                left_out: vec!["b", "c", "d", "e", "f"],
                not_checked: vec![not_checked("e.pietto", 1, "f.pietto", &["f.pietto"])],
                codes: vec![
                    ("a.pietto", "PIE-S2102"),
                    ("b.pietto", "PIE-S2604"),
                    ("c.pietto", "PIE-P1000"),
                    ("d.pietto", "PIE-S2354"),
                    ("f.pietto", "PIE-S2703"),
                ],
            },
        ),
        (
            "def import",
            Case {
                files: with_a(vec![
                    ("b.pietto", bad_import("def nope", "b_rows")),
                    ("c.pietto", SYNTAX.to_owned()),
                    ("d.pietto", naming()),
                    ("e.pietto", after_naming()),
                    ("g.pietto", bad_import("shape Nope", "g_rows")),
                ]),
                passes: vec![
                    vec![],
                    vec!["c"],
                    vec!["b", "c"],
                    vec!["b", "c", "d"],
                    vec!["b", "c", "d", "e"],
                ],
                left_out: vec!["b", "c", "d", "e"],
                not_checked: vec![],
                codes: vec![
                    ("a.pietto", "PIE-S2102"),
                    ("b.pietto", "PIE-S2705"),
                    ("c.pietto", "PIE-P1000"),
                    ("d.pietto", "PIE-S2604"),
                    ("e.pietto", "PIE-S2354"),
                    ("g.pietto", "PIE-S2705"),
                ],
            },
        ),
        (
            "chain",
            Case {
                files: with_a(vec![
                    ("x.pietto", exporting("x", SYNTAX)),
                    (
                        "y.pietto",
                        exporting("y", &(imports(&["x.pietto"]) + &plain("y_rows"))),
                    ),
                    ("z.pietto", imports(&["y.pietto"]) + &plain("z_rows")),
                ]),
                passes: vec![vec![], vec!["x", "y", "z"]],
                left_out: vec!["x", "y", "z"],
                not_checked: vec![
                    not_checked("y.pietto", 1, "x.pietto", &["x.pietto"]),
                    not_checked("z.pietto", 1, "y.pietto", &["x.pietto"]),
                ],
                codes: vec![("a.pietto", "PIE-S2102"), ("x.pietto", "PIE-P1000")],
            },
        ),
        (
            "diamond",
            Case {
                files: with_a(vec![
                    ("l.pietto", exporting("l", SYNTAX)),
                    ("r.pietto", exporting("r", SYNTAX)),
                    ("s.pietto", exporting("s", SYNTAX)),
                    (
                        "top.pietto",
                        format!(
                            "{USES}{}{}",
                            imports(&["s.pietto", "r.pietto", "l.pietto"]),
                            plain("top_rows")
                        ),
                    ),
                ]),
                passes: vec![vec![], vec!["l", "r", "s", "top"]],
                left_out: vec!["l", "r", "s", "top"],
                not_checked: vec![not_checked(
                    "top.pietto",
                    5,
                    "s.pietto",
                    &["l.pietto", "r.pietto", "s.pietto"],
                )],
                codes: vec![
                    ("a.pietto", "PIE-S2102"),
                    ("l.pietto", "PIE-P1000"),
                    ("r.pietto", "PIE-P1000"),
                    ("s.pietto", "PIE-P1000"),
                ],
            },
        ),
        (
            "unreadable",
            Case {
                files: {
                    let mut all = with_a(vec![]);
                    all.push(("c.pietto", b"\xff\xfe".to_vec()));
                    all
                },
                passes: vec![vec![], vec!["c"]],
                left_out: vec!["c"],
                not_checked: vec![],
                codes: vec![("a.pietto", "PIE-S2102")],
            },
        ),
        (
            "admission",
            Case {
                files: with_a(vec![(
                    "c.pietto",
                    format!(
                        "{USES}table c_rows:\n    from users\n    where email == null\n    \
                         select:\n        id\n"
                    ),
                )]),
                passes: vec![vec![], vec!["c"]],
                left_out: vec!["c"],
                not_checked: vec![],
                codes: vec![("a.pietto", "PIE-S2102"), ("c.pietto", "PIE-P1000")],
            },
        ),
        (
            "def header",
            Case {
                files: with_a(vec![(
                    "h.pietto",
                    "def lpad(x: Int) -> Int:\n    return x\n".to_owned(),
                )]),
                passes: vec![vec![], vec!["h"]],
                left_out: vec!["h"],
                not_checked: vec![],
                codes: vec![("a.pietto", "PIE-S2102"), ("h.pietto", "PIE-S2398")],
            },
        ),
        (
            "semantic cycle",
            Case {
                files: semantic_cycle(),
                passes: vec![vec![], vec!["e", "f"]],
                left_out: vec!["e", "f"],
                not_checked: vec![not_checked("e.pietto", 1, "f.pietto", &["f.pietto"])],
                codes: vec![("a.pietto", "PIE-S2102"), ("f.pietto", "PIE-S2703")],
            },
        ),
        (
            "def cycle",
            Case {
                files: with_a(vec![
                    (
                        "f.pietto",
                        "from \"g.pietto\" import (\n    def gp,\n)\n\ndef fp(x: Int) -> Bool:\n    \
                         return x > 0\n\nexport (\n    def fp,\n)\n"
                            .to_owned(),
                    ),
                    (
                        "g.pietto",
                        "from \"f.pietto\" import (\n    def fp,\n)\n\ndef gp(x: Int) -> Bool:\n    \
                         return x > 0\n\nexport (\n    def gp,\n)\n"
                            .to_owned(),
                    ),
                ]),
                passes: vec![vec![], vec!["f", "g"]],
                left_out: vec!["f", "g"],
                not_checked: vec![not_checked("f.pietto", 1, "g.pietto", &["g.pietto"])],
                codes: vec![("a.pietto", "PIE-S2102"), ("g.pietto", "PIE-S2703")],
            },
        ),
        (
            "longer cycle",
            Case {
                files: with_a(longer),
                passes: vec![vec![], vec!["e", "f", "g", "k"]],
                left_out: vec!["e", "f", "g", "k"],
                not_checked: vec![
                    not_checked("e.pietto", 1, "f.pietto", &["g.pietto"]),
                    not_checked("f.pietto", 1, "g.pietto", &["g.pietto"]),
                    not_checked("k.pietto", 1, "e.pietto", &["g.pietto"]),
                ],
                codes: vec![("a.pietto", "PIE-S2102"), ("g.pietto", "PIE-S2703")],
            },
        ),
        (
            "unresolved def import",
            Case {
                files: with_a(vec![(
                    "b.pietto",
                    format!(
                        "from \"nowhere.pietto\" import (\n    def pos,\n)\n{USES}{}",
                        plain("b_rows")
                    ),
                )]),
                passes: vec![vec![], vec!["b"]],
                left_out: vec!["b"],
                not_checked: vec![],
                codes: vec![("a.pietto", "PIE-S2102"), ("b.pietto", "PIE-S2701")],
            },
        ),
        // The module exports the model of a relation without the relation, or by its old name.
        (
            "relation beside its model",
            Case {
                files: with_a(vec![
                    ("b.pietto", beside_model("orders", "model orders")),
                    ("c.pietto", IMPORTS_ORDERS.to_owned()),
                    ("g.pietto", bad_import("shape Nope", "g_rows")),
                ]),
                passes: vec![vec![], vec!["c"]],
                left_out: vec!["c"],
                not_checked: vec![],
                codes: vec![
                    ("a.pietto", "PIE-S2102"),
                    ("c.pietto", "PIE-S2705"),
                    ("g.pietto", "PIE-S2705"),
                ],
            },
        ),
        (
            "renamed relation beside its model",
            Case {
                files: with_a(vec![
                    ("b.pietto", beside_model("sales", "source orders, model orders")),
                    ("c.pietto", IMPORTS_ORDERS.to_owned()),
                ]),
                passes: vec![vec![], vec!["b", "c"]],
                left_out: vec!["b", "c"],
                not_checked: vec![not_checked("c.pietto", 1, "b.pietto", &["b.pietto"])],
                codes: vec![("a.pietto", "PIE-S2102"), ("b.pietto", "PIE-S2704")],
            },
        ),
        (
            "nothing left",
            Case {
                files: vec![
                    (
                        "models.pietto",
                        MODELS.replace("shape User:", "shape User").into_bytes(),
                    ),
                    ("a.pietto", semantic().into_bytes()),
                    ("b.pietto", naming().into_bytes()),
                ],
                passes: vec![vec![]],
                left_out: vec!["models", "a", "b"],
                not_checked: vec![
                    not_checked("a.pietto", 1, "models.pietto", &["models.pietto"]),
                    not_checked("b.pietto", 1, "models.pietto", &["models.pietto"]),
                ],
                codes: vec![("models.pietto", "PIE-P1000")],
            },
        ),
    ]
}

fn modules(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| format!("{name}.pietto")).collect()
}

/// `_project(tmp_path, files)`: a fresh `project` dir, configured unless `files` has a
/// `pietto.toml`.
fn project(files: &[(&str, Vec<u8>)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("forge_l5fp_front1_partial")
        .join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
        .join("project");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a project dir");
    if !files.iter().any(|(path, _)| *path == "pietto.toml") {
        configure(&root, &BTreeSet::new());
    }
    for (path, bytes) in files {
        std::fs::write(root.join(path), bytes).expect("a source");
    }
    root
}

/// `_configure(root, exclude)`.
fn configure(root: &Path, exclude: &BTreeSet<String>) {
    let listed: Vec<String> = exclude.iter().map(|path| format!("\"{path}\"")).collect();
    std::fs::write(
        root.join("pietto.toml"),
        format!(
            "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = [{}]\n",
            listed.join(", ")
        ),
    )
    .expect("pietto.toml");
}

fn editor(root: &Path) -> Arc<ProjectEditorDiagnostics> {
    check_project_editor_diagnostics(&StrOrPath::Path(root.to_path_buf()), &Default::default())
}

/// `_partial(root, monkeypatch)`: the report and the modules each pass left out.
fn partial(root: &Path) -> (Arc<ProjectDiagnosticsReport>, Vec<BTreeSet<String>>) {
    PASSES.take();
    let report = Arc::clone(&editor(root).report);
    let excluded = PASSES
        .take()
        .into_iter()
        .map(|pass| {
            pass.iter()
                .map(|path| path.as_str().expect("UTF-8").to_owned())
                .collect()
        })
        .collect();
    (report, excluded)
}

/// `_cli_json(root)`: `check --project ROOT --format json`'s document.
fn cli_json(root: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(["check", "--project"])
        .arg(root)
        .args(["--format", "json"])
        .output()
        .expect("pietto runs");
    serde_json::from_slice(&out.stdout).expect("a JSON document")
}

fn json(value: &pyvalue::json::Value) -> Value {
    serde_json::from_str(&dumps(value)).expect("JSON")
}

fn text(path: &PyStr) -> &str {
    path.as_str().expect("UTF-8")
}

/// `_report_json(report, paths)`.
fn report_json(report: &ProjectDiagnosticsReport, paths: &[&PyStr]) -> Vec<Value> {
    paths
        .iter()
        .flat_map(|path| {
            report
                .diagnostics
                .iter()
                .filter(move |item| item.location.path.as_ref() == Some(*path))
        })
        .map(|item| {
            let related = report.related_locations.get(item);
            json(&_diagnostic_to_json_dict(
                item,
                related.map_or(&[], Vec::as_slice),
            ))
        })
        .collect()
}

/// The document's entries of `key` whose `path` (or location's) is one of `paths`, by path.
fn doc_items(doc: &Value, key: &str, paths: &[&PyStr]) -> Vec<Value> {
    let items = doc[key].as_array().expect("a list");
    let path_of = |item: &Value| -> Option<String> {
        let path = if key == "diagnostics" {
            &item["location"]["path"]
        } else {
            &item["path"]
        };
        path.as_str().map(str::to_owned)
    };
    if key == "cli_errors" {
        // `_assert_laws` keeps the document's order of errors.
        return items
            .iter()
            .filter(|item| path_of(item).is_some_and(|p| paths.iter().any(|q| text(q) == p)))
            .cloned()
            .collect();
    }
    paths
        .iter()
        .flat_map(|path| {
            items
                .iter()
                .filter(move |item| path_of(item).as_deref() == Some(text(path)))
        })
        .cloned()
        .collect()
}

fn errors_json(report: &ProjectDiagnosticsReport, paths: Option<&[&PyStr]>) -> Vec<Value> {
    report
        .errors
        .iter()
        .filter(|error| {
            paths.is_none_or(|paths| error.path.as_ref().is_some_and(|p| paths.contains(&p)))
        })
        .map(|error| json(&_cli_error_to_json_dict(error)))
        .collect()
}

/// `_assert_laws(root, report, left_out)`: restriction, completeness and accounting.
fn assert_laws(root: &Path, report: &ProjectDiagnosticsReport, left_out: &BTreeSet<String>) {
    configure(root, left_out);
    let doc = cli_json(root);
    let checked: Vec<&PyStr> = (report.paths.iter())
        .filter(|path| !left_out.contains(text(path)))
        .collect();
    // Restriction.
    assert_eq!(
        report_json(report, &checked),
        doc_items(&doc, "diagnostics", &checked)
    );
    assert_eq!(
        errors_json(report, Some(&checked)),
        doc_items(&doc, "cli_errors", &checked)
    );
    // Completeness.
    if !checked.is_empty() {
        let mut ast = pietto_ast::ast_nodes::Ast::new();
        let root = StrOrPath::Path(root.to_path_buf());
        assert!(check_project_parse_only(&mut ast, &root, None, &BTreeSet::new()).ok());
        let codes = doc["diagnostics"].as_array().expect("a list");
        assert!(codes.iter().all(|item| item["code"] != "PIE-S2703"));
    }
    // Accounting.
    let hinted: Vec<&str> = (report.not_checked.iter())
        .map(|(location, _)| text(location.path.as_ref().expect("a path")))
        .collect();
    assert_eq!(
        hinted.len(),
        hinted.iter().collect::<BTreeSet<_>>().len(),
        "{hinted:?}"
    );
    for path in left_out {
        assert!(
            hinted.contains(&path.as_str())
                || report
                    .errors
                    .iter()
                    .any(|error| error.path.as_ref().map(text) == Some(path))
                || report.diagnostics.iter().any(|item| {
                    item.location.path.as_ref().map(text) == Some(path)
                        && item.severity == Severity::Error
                }),
            "{path} is not accounted for"
        );
    }
}

/// tests/test_project_check_partial.py::test_partial_analysis_checks_past_each_stop_by_the_three_laws
#[test]
fn test_partial_analysis_checks_past_each_stop_by_the_three_laws() {
    for (name, case) in cases() {
        let root = project(&case.files);

        let (report, excluded) = partial(&root);

        let passes: Vec<BTreeSet<String>> = case.passes.iter().map(|item| modules(item)).collect();
        assert_eq!(excluded, passes, "{name}");
        let not_checked: Vec<(SourceLocation, String)> = (report.not_checked.iter())
            .map(|(location, message)| ((**location).clone(), text(message).to_owned()))
            .collect();
        assert_eq!(not_checked, case.not_checked, "{name}");
        let mut codes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for path in &report.paths {
            for item in &report.diagnostics {
                if item.location.path.as_ref() == Some(path) {
                    codes
                        .entry(text(path).to_owned())
                        .or_default()
                        .push(item.code.clone());
                }
            }
        }
        let expected: BTreeMap<String, Vec<String>> = (case.codes.iter())
            .map(|(path, code)| ((*path).to_owned(), vec![(*code).to_owned()]))
            .collect();
        assert_eq!(codes, expected, "{name}");
        let mut paths: Vec<&str> = case.files.iter().map(|(path, _)| *path).collect();
        paths.sort_unstable();
        assert_eq!(
            report.paths.iter().map(text).collect::<Vec<_>>(),
            paths,
            "{name}"
        );
        assert_laws(&root, &report, &modules(&case.left_out));
    }
}

/// A name that the selection cannot use is left out like a module with an error: a pass without it
/// checks the others, and one that imports it says why it is not checked.
#[test]
fn a_name_that_the_selection_refuses_is_left_out() {
    type Make = fn(&Path);
    let second: Make = |root| {
        std::fs::hard_link(root.join("models.pietto"), root.join("x.pietto")).expect("a link");
    };
    let directory: Make = |root| std::fs::create_dir(root.join("x.pietto")).expect("a directory");
    let importer = || ("y.pietto", imports(&["x.pietto"]) + &plain("y_rows"));
    let broken = || ("c.pietto", SYNTAX.to_owned());
    // A def that calls one of `x.pietto`, and a reader of that def.
    let caller = "from \"x.pietto\" import (\n    def half,\n)\n\n\
                  def quarter(n: Int) -> Int: return half(half(n))\n\nexport (\n    def quarter,\n)\n";
    let reader = format!(
        "from \"y.pietto\" import (\n    def quarter,\n)\n{USES}table z_rows:\n    from users\n    \
         where quarter(4) > 0\n    select:\n        id\n"
    );
    // Errors that a check finds together, in a module that imports nothing of `x.pietto`.
    let wrong = bad_import("def pos,\n    table nothing", "w_rows")
        .replace("from users\n", "from users\n    where pos(1, 2)\n");
    let blocked = |path, target| not_checked(path, 1, target, &["x.pietto"]);
    let cases = [
        (vec![], vec![vec![], vec!["x"]], vec![]),
        (
            vec![importer()],
            vec![vec![], vec!["x", "y"]],
            vec![blocked("y.pietto", "x.pietto")],
        ),
        (
            vec![broken(), importer()],
            vec![vec![], vec!["c", "x", "y"]],
            vec![blocked("y.pietto", "x.pietto")],
        ),
        (
            vec![("y.pietto", caller.to_owned()), ("z.pietto", reader)],
            vec![vec![], vec!["x", "y", "z"]],
            vec![
                blocked("y.pietto", "x.pietto"),
                blocked("z.pietto", "y.pietto"),
            ],
        ),
        (
            vec![("w.pietto", wrong)],
            vec![vec![], vec!["x"], vec!["x", "w"]],
            vec![],
        ),
    ];
    for make in [second, directory] {
        for (added, passes, wanted) in &cases {
            let root = project(&with_a(added.clone()));
            make(&root);
            let refused = cli_json(&root)["cli_errors"].clone();

            let (report, excluded) = partial(&root);

            let passes: Vec<BTreeSet<String>> = passes.iter().map(|item| modules(item)).collect();
            assert_eq!(excluded, passes);
            assert_eq!(Value::Array(errors_json(&report, None)), refused);
            assert_eq!(report.errors.len(), 1);
            let hinted: Vec<(SourceLocation, String)> = (report.not_checked.iter())
                .map(|(location, message)| ((**location).clone(), text(message).to_owned()))
                .collect();
            assert_eq!(hinted, *wanted);
            let left_out = passes.last().expect("a pass");
            let codes = |path: &str| -> Vec<&str> {
                (report.diagnostics.iter())
                    .filter(|item| item.location.path.as_ref().map(text) == Some(path))
                    .map(|item| item.code.as_str())
                    .collect()
            };
            assert_eq!(codes("a.pietto"), ["PIE-S2102"]);
            if left_out.contains("w.pietto") {
                assert_eq!(codes("w.pietto"), ["PIE-S2705", "PIE-S2395"]);
            }
            assert!(!report.paths.contains(&PyStr::from("x.pietto")));
            assert_laws(&root, &report, left_out);
        }
    }
}

/// A flat project has one namespace, so nothing is left out: as for `check --project`, it has no
/// input while its selection refuses a name.
#[test]
fn a_flat_project_with_a_refused_name_selects_no_module() {
    let root = project(&[
        (
            "pietto.toml",
            b"schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\n".to_vec(),
        ),
        ("a.pietto", b"shape Row:\n    id: Int\n".to_vec()),
    ]);
    let select = || {
        let root = pietto_package::py::StrOrPath::Path(root.clone());
        selected_project_paths(&root, 900)
    };
    assert_eq!((select().len(), partial(&root).0.paths.len()), (1, 1));
    std::fs::create_dir(root.join("x.pietto")).expect("a directory");

    let (report, excluded) = partial(&root);

    assert_eq!(excluded, [BTreeSet::new()]);
    assert!(report.paths.is_empty() && select().is_empty());
    let doc = cli_json(&root);
    assert_eq!(doc["inputs"], Value::Array(Vec::new()));
    assert_eq!(Value::Array(errors_json(&report, None)), doc["cli_errors"]);
}

/// A module that another program writes and removes while the project is checked is one more
/// module of it: no analysis fails, and each reports the errors of the others.
#[test]
fn a_module_that_comes_and_goes_hides_no_error_of_another() {
    let root = project(&with_a(vec![("c.pietto", SYNTAX.to_owned())]));
    let new = root.join("new.pietto");
    let last = Arc::new(std::sync::Mutex::new(std::time::Duration::from_millis(1)));
    let took = Arc::clone(&last);
    let reader = std::thread::spawn(move || {
        let check = |_| {
            let began = std::time::Instant::now();
            let report = Arc::clone(&editor(&root).report);
            *took.lock().expect("the time") = began.elapsed();
            report
        };
        (0..400).map(check).collect::<Vec<_>>()
    });
    let mut pause = 0;
    while !reader.is_finished() {
        // On Windows the reader can hold the file for a moment: the next turn writes it.
        let _ = std::fs::write(&new, "from \"gone.pietto\" import (\n    def f,\n)\n");
        pause = (pause + 137) % 1000;
        // It stands, and is away, for up to as long as the last check took.
        let part = *last.lock().expect("the time") * pause / 1000;
        std::thread::sleep(part);
        let _ = std::fs::remove_file(&new);
        std::thread::sleep(part);
    }
    let reports = reader.join().expect("no analysis fails");
    let mut added = 0;
    for report in &reports {
        // A directory that changes at each of its listings is refused whole. Windows opens a file by
        // its path, and refuses one whose directory changes meanwhile.
        let other = |path: &PyStr| cfg!(windows) && text(path) != "new.pietto";
        if (report.errors.iter()).any(|error| error.path.as_ref().is_none_or(other)) {
            continue;
        }
        let codes: Vec<&str> = report
            .diagnostics
            .iter()
            .map(|item| item.code.as_str())
            .collect();
        assert!(
            codes.contains(&"PIE-S2102") && codes.contains(&"PIE-P1000"),
            "{codes:?}"
        );
        added += usize::from(codes.contains(&"PIE-S2701"));
    }
    // On Windows each of them can have been refused.
    let seen = added > 0 || cfg!(windows);
    assert!(seen && added < reports.len(), "{added}");
}

/// tests/test_project_check_partial.py::test_a_check_that_completes_reports_what_the_cli_reports
#[test]
fn test_a_check_that_completes_reports_what_the_cli_reports() {
    let files = files(vec![
        ("a.pietto", semantic()),
        ("b.pietto", semantic().replace("nope", "nope_b")),
        ("g.pietto", bad_import("shape Nope", "g_rows")),
    ]);
    let root = project(&files);

    let (report, excluded) = partial(&root);

    assert_eq!(excluded, vec![BTreeSet::new()]);
    assert!(report.not_checked.is_empty());
    let texts: BTreeMap<&str, &[u8]> = (report.texts.iter())
        .map(|(path, source)| (text(path), source.as_bytes()))
        .collect();
    let files_map: BTreeMap<&str, &[u8]> = (files.iter())
        .map(|(path, bytes)| (*path, bytes.as_slice()))
        .collect();
    assert_eq!(texts, files_map);
    let doc = cli_json(&root);
    let paths: Vec<&PyStr> = report.paths.iter().collect();
    assert_eq!(
        report_json(&report, &paths),
        doc_items(&doc, "diagnostics", &paths)
    );
    assert_laws(&root, &report, &BTreeSet::new());
}

/// tests/test_project_check_partial.py::test_a_check_without_modules_to_leave_out_is_the_cli_check
#[test]
fn test_a_check_without_modules_to_leave_out_is_the_cli_check() {
    let bad_config: Files = vec![
        ("pietto.toml", b"schema_version = 2\n[sources\n".to_vec()),
        ("a.pietto", semantic().into_bytes()),
    ];
    let legacy_flat: Files = vec![
        (
            "pietto.toml",
            b"schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\n".to_vec(),
        ),
        ("a.pietto", b"shape Row:\n    id: Int\n".to_vec()),
        ("c.pietto", SYNTAX.as_bytes().to_vec()),
    ];
    for (name, files) in [("bad config", bad_config), ("legacy flat", legacy_flat)] {
        let root = project(&files);

        let (report, excluded) = partial(&root);

        assert_eq!(excluded, vec![BTreeSet::new()], "{name}");
        let doc = cli_json(&root);
        let paths: Vec<&PyStr> = report.paths.iter().collect();
        assert_eq!(
            report_json(&report, &paths),
            doc["diagnostics"].as_array().expect("a list").clone(),
            "{name}"
        );
        assert_eq!(
            errors_json(&report, None),
            doc["cli_errors"].as_array().expect("a list").clone(),
            "{name}"
        );
        assert!(report.not_checked.is_empty(), "{name}");
    }
}

/// tests/test_project_check_partial.py::test_only_a_pass_that_does_not_stop_projects_editor_facts
#[test]
fn test_only_a_pass_that_does_not_stop_projects_editor_facts() {
    let case = cases()
        .into_iter()
        .find(|(name, _)| *name == "semantic cycle")
        .expect("the case")
        .1;
    let root = project(&case.files);
    PROJECTED.take();
    let facts = editor(&root).facts.clone();
    // The first pass stops at the e/f import cycle and projects nothing; the second, without e
    // and f, projects once, without a, which has an error of its own.
    let projected = PROJECTED.take();
    assert_eq!(projected, [vec![PyStr::from("models.pietto")]]);
    assert_eq!(
        facts.keys().map(text).collect::<Vec<_>>(),
        ["models.pietto"]
    );
    let declarations: Vec<&str> = facts[&PyStr::from("models.pietto")]
        .declarations
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(declarations, ["User", "users", "pos"]);
}

/// tests/test_project_check_partial.py::test_a_pass_past_the_recursion_limit_projects_no_editor_facts
///
/// Python raises RecursionError from `project_semantic_boundary` or `_project_editor_facts` by
/// `monkeypatch`; both are infallible in Rust (`-> (Vec<Arc<Diagnostic>>, bool)` and
/// `-> IndexMap<PyStr, Arc<EditorFacts>>`: type-enforced), which measures the depth up front in
/// `build_empty_project_semantic_result`. A module 601 expression levels deep reaches the same
/// `RecursionError` arm for both parameters; 0.2.3 answers it the same way
/// (`stage2/prep/l5fp-front1/deep_editor.py`: PIE-S2006 at `deep.pietto`, no facts).
#[test]
fn test_a_pass_past_the_recursion_limit_projects_no_editor_facts() {
    let base: Files = vec![
        ("models.pietto", MODELS.as_bytes().to_vec()),
        ("b.pietto", b"shape Standalone:\n    id: Int\n".to_vec()),
    ];
    let root = project(&base);
    let facts = editor(&root).facts.clone();
    let mut names: Vec<&str> = facts.keys().map(text).collect();
    names.sort_unstable();
    assert_eq!(names, ["b.pietto", "models.pietto"]);

    let deep = format!(
        "{}table result:\n    from rows\n    where {}\n    select:\n        id\n",
        include_str!("../fixtures/depth/head.pietto"),
        ["id == 1"; 600].join(" and ")
    );
    for overflowing in ["project_semantic_boundary", "_project_editor_facts"] {
        let mut files = base.clone();
        files.push(("deep.pietto", deep.clone().into_bytes()));
        let root = project(&files);
        let result = editor(&root);
        // The limit is reported at one module, but the pass that reaches it, in analysis or in
        // the projection, leaves every module without facts.
        let codes: Vec<&str> = (result.report.diagnostics.iter())
            .map(|item| item.code.as_str())
            .collect();
        assert_eq!(codes, ["PIE-S2006"], "{overflowing}");
        assert!(result.facts.is_empty(), "{overflowing}");
    }
}
