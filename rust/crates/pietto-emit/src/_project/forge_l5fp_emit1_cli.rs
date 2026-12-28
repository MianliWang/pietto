//! L5 forged-input ports of lane l5fp-emit1 (L5-FORGE-INDEX §4, Q2 (a)) whose consumer is private
//! to `project_sql_emission_cli`: `_finish` takes the forged outcome a Python stub returned, and
//! the two test-only overrides below stand for Python's monkeypatched `MAX_BATCH_BYTES` and
//! `_protected_current` (release builds hold neither). The project is
//! `tests/test_cli_project_emit_sql.py`'s `project(tmp_path, "postgres")`, the same probe fixture
//! as `tests/fixtures/forge_l5fp_emit1.jsonl`'s `built[postgres-G_emission_table_bag]`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

use super::{_finish, POLICIES, emit_project, run_project_emit_sql};
use crate::_project::project_sql_emission::EmissionOutcome;
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

thread_local! {
    /// `monkeypatch.setattr(emission_cli, "MAX_BATCH_BYTES", ...)` on this test's thread.
    pub(super) static BATCH_LIMIT: Cell<Option<usize>> = const { Cell::new(None) };
    /// The answers a stubbed `_protected_current` gives, in call order, on this test's thread.
    pub(super) static PROTECTED: RefCell<VecDeque<bool>> = const { RefCell::new(VecDeque::new()) };
}

const CONFIG: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
const FIXTURE: &str = include_str!("../../tests/fixtures/forge_l5fp_emit1.jsonl");

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &(pairs.iter())
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().expect("UTF-8").to_owned(),
        Value::Null => "None".to_owned(),
        other => panic!("not a string: {other:?}"),
    }
}

fn list(value: &Value) -> &Vec<Value> {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items
}

fn decoded(data: &[u8]) -> Value {
    loads(
        &PyStr::from(std::str::from_utf8(data).expect("UTF-8")),
        &mut Hooks::default(),
    )
    .expect("document")
}

/// A new scratch directory under `TMPDIR`.
pub(super) fn scratch(name: &str) -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "forge_l5fp_emit1_cli_{}_{name}_{}",
        std::process::id(),
        CALLS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

/// `project(tmp_path, "postgres", name=name)`, with `extra` appended to `main.pietto`.
pub(super) fn project(dir: &Path, name: &str, extra: &str) -> PathBuf {
    project_for(dir, "postgres", name, extra)
}

/// `project(tmp_path, target, name=name)`, with `extra` appended to `main.pietto`.
fn project_for(dir: &Path, target: &str, name: &str, extra: &str) -> PathBuf {
    let test =
        format!("tests/test_sql_artifact_requirements.py::built[{target}-G_emission_table_bag]");
    let record = (FIXTURE.lines())
        .map(decoded_line)
        .find(|record| text(get(record, "test")) == test)
        .expect("the probe fixture");
    let root = dir.join(name);
    std::fs::create_dir(&root).expect("root");
    std::fs::write(root.join("pietto.toml"), CONFIG).expect("config");
    let Value::Object(files) = get(&record, "files") else {
        panic!("files")
    };
    for (file, body) in files {
        let Key::Str(file) = file else { panic!("name") };
        let file = file.as_str().expect("UTF-8");
        let mut body = text(body);
        if file == "main.pietto" {
            body.push_str(extra);
        }
        std::fs::write(root.join(file), body).expect("module");
    }
    std::fs::write(root.join("contract.json"), text(get(&record, "contract"))).expect("contract");
    root
}

fn decoded_line(line: &str) -> Value {
    loads(&PyStr::from(line), &mut Hooks::default()).expect("record")
}

/// `batch_project(tmp_path, "postgres")`.
fn batch_project(dir: &Path) -> PathBuf {
    project(
        dir,
        "batch-project",
        "\nquery selected:\n    from rows\n    select:\n        selected_id = id\n",
    )
}

fn arguments(items: &[&str]) -> Vec<PyStr> {
    items.iter().map(|item| PyStr::from(*item)).collect()
}

/// `batch_argv(root, "postgres", **extra)` (without the leading `emit-sql`).
fn batch_argv(root: &Path, extra: &[&str]) -> Vec<PyStr> {
    let root = root.to_str().expect("UTF-8");
    let mut items = vec![
        "--project",
        root,
        "--dialect",
        "postgres",
        "--emission-contract",
        "contract.json",
        "--all",
    ];
    items.extend(extra);
    arguments(&items)
}

/// `argv(root, "postgres")` (without the leading `emit-sql`).
fn argv(root: &Path) -> Vec<PyStr> {
    let root = root.to_str().expect("UTF-8");
    arguments(&[
        "--project",
        root,
        "--module",
        "main.pietto",
        "--kind",
        "table",
        "--name",
        "result",
        "--dialect",
        "postgres",
        "--emission-contract",
        "contract.json",
    ])
}

fn run(arguments: &[PyStr]) -> (i64, Vec<u8>, String) {
    let result = run_project_emit_sql(arguments).expect("no raised error");
    let stderr = result.stderr.as_str().expect("UTF-8").to_owned();
    (result.exit_code, result.stdout.clone(), stderr)
}

/// `emit_project(root, "main.pietto", "table", "result", "postgres", "contract.json", preserve)`.
fn emitted(root: &Path) -> (Outcome, super::_Protected) {
    let policy = (POLICIES.iter())
        .find(|(name, _)| *name == "preserve")
        .expect("preserve")
        .1;
    emit_project(
        &PyStr::from(root.to_str().expect("UTF-8")),
        &PyStr::from("main.pietto"),
        "table",
        &PyStr::from("result"),
        "postgres",
        &PyStr::from("contract.json"),
        policy,
        false,
    )
}

fn exact(outcome: &Outcome) -> &Arc<EmissionOutcome> {
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("a PostgreSQL outcome")
    };
    outcome
}

/// tests/test_cli_project_emit_sql.py::test_invalid_runtime_outcome_cannot_publish_a_success_file
///
/// Injected: `realize_project_sql` returns a VERIFIED-labelled outcome without its artifact; the
/// CLI's `_finish` (serializer and writer) gets that outcome. As in Python, both parametrized runs
/// use the PostgreSQL project (`target` is unused there).
#[test]
fn test_invalid_runtime_outcome_cannot_publish_a_success_file() {
    for _target in ["postgres", "mysql"] {
        let dir = scratch("invalid");
        let root = project(&dir, "project", "");
        let destination = dir.join("artifact.json");
        let (outcome, protected) = emitted(&root);
        let real = exact(&outcome);
        assert_eq!(real.status, "VERIFIED");
        let forged = Outcome::EmissionOutcome(Arc::new(EmissionOutcome {
            status: "VERIFIED".into(),
            diagnostics: real.diagnostics.clone(),
            artifact: None,
            blockers: vec![],
            cli_errors: vec![],
            family: None,
            written: Default::default(),
            changed: Default::default(),
        }));
        let result = _finish(
            &forged,
            &protected,
            Some(&destination),
            false,
            Some("postgres"),
            "off",
            None,
        );
        let document = decoded(&result.stdout);
        assert_eq!(
            (
                result.exit_code,
                result.stderr.as_str().expect("UTF-8"),
                text(get(&document, "status")).as_str()
            ),
            (1, "", "BLOCKED")
        );
        let blockers: Vec<_> = (list(get(&document, "blockers")).iter())
            .map(|b| (text(get(b, "code")), text(get(b, "reason"))))
            .collect();
        assert_eq!(
            blockers,
            [("PIE-B1008".to_owned(), "ARTIFACT_INTEGRITY".to_owned())]
        );
        assert!(!destination.exists());
        let stdout = _finish(
            &forged,
            &protected,
            None,
            false,
            Some("postgres"),
            "off",
            None,
        );
        assert_eq!(stdout, result);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// tests/test_cli_project_emit_sql.py::test_a_diagnostic_without_a_path_has_no_location_in_text
///
/// The stubbed parse adds a pathless diagnostic after the project's own; the outcome carrying
/// both reaches `_finish` in JSON and in text.
#[test]
fn test_a_diagnostic_without_a_path_has_no_location_in_text() {
    let dir = scratch("pathless");
    let root = project(&dir, "project", "table bad:\n");
    let (outcome, _) = emitted(&root);
    let real = exact(&outcome);
    let pathless = Arc::new(Diagnostic::new(
        "PIE-S2338",
        Severity::Error,
        "Invalid single-match request: x.",
        Arc::new(SourceLocation {
            path: None,
            line: 1,
            column: 1,
            end_line: None,
            end_column: None,
        }),
        None,
    ));
    let mut diagnostics = real.diagnostics.clone();
    diagnostics.push(pathless);
    let forged = Outcome::EmissionOutcome(Arc::new(EmissionOutcome {
        status: real.status.clone(),
        diagnostics,
        artifact: real.artifact.clone(),
        blockers: real.blockers.clone(),
        cli_errors: real.cli_errors.clone(),
        family: real.family.clone(),
        written: Default::default(),
        changed: Default::default(),
    }));
    let json = _finish(&forged, &[], None, false, Some("postgres"), "off", None);
    let document = decoded(&json.stdout);
    let located: Vec<_> = (list(get(&document, "diagnostics")).iter())
        .map(|d| get(d, "location").clone())
        .collect();
    let paths: Vec<_> = located
        .iter()
        .map(|place| text(get(place, "path")))
        .collect();
    assert_eq!(json.exit_code, 1);
    assert_eq!(paths, ["main.pietto", "None"]);
    let presented = _finish(&forged, &[], None, true, Some("postgres"), "off", None);
    let stderr = presented.stderr.as_str().expect("UTF-8");
    let lines: Vec<&str> = stderr.lines().collect();
    let [head, first, rest @ ..] = &lines[..] else {
        panic!("{stderr}")
    };
    assert_eq!(
        (presented.exit_code, presented.stdout.as_slice(), *head),
        (1, &b""[..], "pietto.sql-emission.v1 BLOCKED")
    );
    let number = |value: &Value| match value {
        Value::Int(value) => value.decimal_unlimited(),
        other => panic!("{other:?}"),
    };
    let (line, column) = (
        number(get(&located[0], "line")),
        number(get(&located[0], "column")),
    );
    assert!(
        first.starts_with(&format!("main.pietto:{line}:{column} PIE-")),
        "{first}"
    );
    assert_eq!(rest, ["PIE-S2338 error: Invalid single-match request: x."]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// tests/test_cli_project_emit_sql.py::test_batch_limit_is_exact_and_refuses_before_directory_creation
#[test]
fn test_batch_limit_is_exact_and_refuses_before_directory_creation() {
    if !pietto_cli_text::_batch_output::supported(pietto_argparse::Version::ANCHOR) {
        return; // Python skips: Linux or Windows publication required
    }
    for presentation in ["json", "text"] {
        let dir = scratch("limit");
        let root = batch_project(&dir);
        let (code, baseline, _) = run(&batch_argv(&root, &[]));
        assert_eq!(code, 0);
        BATCH_LIMIT.with(|limit| limit.set(Some(baseline.len())));
        assert_eq!(run(&batch_argv(&root, &[])).1, baseline);
        BATCH_LIMIT.with(|limit| limit.set(Some(baseline.len() - 1)));
        let output = dir.join("limited");
        let output_text = output.to_str().expect("UTF-8");
        let (code, out, err) = run(&batch_argv(
            &root,
            &["--format", presentation, "--output", output_text],
        ));
        assert!(code == 2 && !output.exists(), "{presentation}");
        if presentation == "json" {
            let value = decoded(&out);
            assert_eq!(text(get(&value, "status")), "INPUT_REJECTED");
            assert!(list(get(&value, "items")).is_empty());
            let error = &list(get(get(&value, "failure"), "cli_errors"))[0];
            assert_eq!(text(get(error, "kind")), "batch_output_limit");
        } else {
            assert!(
                out.is_empty() && err.contains("batch_output_limit"),
                "{err}"
            );
        }
        assert_eq!(run(&argv(&root)).0, 0);
        BATCH_LIMIT.with(|limit| limit.set(None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// tests/test_cli_project_emit_sql.py::test_project_batch_output_input_drift_removes_its_manifest
///
/// `_protected_current` answers True before publication and False at its completion check.
#[test]
fn test_project_batch_output_input_drift_removes_its_manifest() {
    if !pietto_cli_text::_batch_output::supported(pietto_argparse::Version::ANCHOR) {
        return; // Python skips: Linux or Windows publication required
    }
    let dir = scratch("drift");
    let root = batch_project(&dir);
    let output = dir.join("batch");
    PROTECTED.with(|q| *q.borrow_mut() = VecDeque::from([true, false]));
    let (code, out, err) = run(&batch_argv(
        &root,
        &["--output", output.to_str().expect("UTF-8")],
    ));
    PROTECTED.with(|q| q.borrow_mut().clear());
    assert_eq!((code, err.as_str()), (2, ""));
    let document = decoded(&out);
    assert_eq!(text(get(&document, "status")), "INPUT_REJECTED");
    assert!(!matches!(get(&document, "failure"), Value::Null));
    assert!(!output.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// tests/test_sql_compile_api.py::test_batch_output_limit_is_a_returned_document
///
/// `compile_all_sql(root, dialect="postgres", emission_contract="contract.json")` is
/// `run_project_emit_sql` over its `--option=value` arguments (pietto-cli-core `compiler::_emit`);
/// with the limit one byte below the baseline document the returned document is the
/// INPUT_REJECTED batch envelope.
#[test]
fn test_batch_output_limit_is_a_returned_document() {
    let dir = scratch("api-limit");
    let root = project(&dir, "project", "");
    let api = |root: &Path| {
        let project = format!("--project={}", root.to_str().expect("UTF-8"));
        run(&arguments(&[
            &project,
            "--all",
            "--dialect=postgres",
            "--emission-contract=contract.json",
            "--literal-policy=preserve",
        ]))
    };
    let (code, baseline, _) = api(&root);
    assert_eq!(code, 0);
    BATCH_LIMIT.with(|limit| limit.set(Some(baseline.len() - 1)));
    let (code, document, _) = api(&root);
    let spaced = run(&batch_argv(&root, &[]));
    BATCH_LIMIT.with(|limit| limit.set(None));
    assert_eq!(spaced.1, document);
    let value = decoded(&document);
    assert_eq!(code, 2);
    assert_eq!(text(get(&value, "status")), "INPUT_REJECTED");
    assert!(list(get(&value, "items")).is_empty());
    let error = &list(get(get(&value, "failure"), "cli_errors"))[0];
    assert_eq!(text(get(error, "kind")), "batch_output_limit");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `open_descriptors()`: the entries of `/proc/self/fd` (0 without it).
fn open_descriptors() -> usize {
    std::fs::read_dir("/proc/self/fd").map_or(0, Iterator::count)
}

/// Whether this run is the child [`alone`] started.
const CHILD: &str = "FORGE_L5FP_EMIT1_CHILD";

/// Runs the test `name` of this module alone in a child process of the test binary (a
/// descriptor count is process-wide, and the harness runs other tests on other threads); true in
/// that child, which then runs the test's body.
fn alone(name: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let module = module_path!().split_once("::").expect("crate::module").1;
    let path = format!("{module}::{name}");
    let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .env(CHILD, "1")
        .args(["--exact", "--test-threads=1", &path])
        .output()
        .expect("child process");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

/// tests/test_cli_project_emit_sql.py::test_batch_directory_platform_refuses_without_reading_or_creating
///
/// pietto-cli-text `forge_hooks::UNSUPPORTED`: Python empties `os.supports_dir_fd` and patches
/// `_batch_output.supported` to `_descriptors_supported`.
#[test]
fn test_batch_directory_platform_refuses_without_reading_or_creating() {
    use pietto_cli_text::forge_hooks::UNSUPPORTED;
    let dir = scratch("platform");
    let root = batch_project(&dir);
    let output = dir.join("unsupported");
    UNSUPPORTED.set(true);
    let (code, out, _) = run(&batch_argv(
        &root,
        &["--output", output.to_str().expect("UTF-8")],
    ));
    UNSUPPORTED.set(false);
    assert!(code == 2 && !output.exists());
    let document = decoded(&out);
    let error = &list(get(get(&document, "failure"), "cli_errors"))[0];
    assert_eq!(text(get(error, "kind")), "batch_output_platform");
    assert_eq!(run(&batch_argv(&root, &[])).0, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// tests/test_cli_project_emit_sql.py::test_batch_manifest_is_the_commit_point
///
/// pietto-cli-text `forge_hooks::POINT` wraps `_write_new`: once `manifest.json` is
/// installed, the contract is replaced by a copy; the published batch still completes. Run in a
/// child process for its descriptor count.
#[test]
fn test_batch_manifest_is_the_commit_point() {
    use pietto_cli_text::forge_hooks::POINT;
    if !pietto_cli_text::_batch_output::_descriptors_supported()
        || !alone("test_batch_manifest_is_the_commit_point")
    {
        return; // Python skips without Linux descriptor publication
    }
    let dir = scratch("commit");
    let root = batch_project(&dir);
    let output = dir.join("batch");
    let project = root.clone();
    POINT.set(Some(Box::new(move |point: &str, name: &Path| {
        if point == "wrote_new" && name == Path::new("manifest.json") {
            let replacement = project.join("new-contract.json");
            let contract = project.join("contract.json");
            std::fs::write(&replacement, std::fs::read(&contract).expect("contract"))
                .expect("replacement");
            std::fs::rename(&replacement, &contract).expect("os.replace");
        }
        Ok(())
    })));
    let before = open_descriptors();
    let (code, out, _) = run(&batch_argv(
        &root,
        &["--output", output.to_str().expect("UTF-8")],
    ));
    POINT.set(None);
    assert!(code == 0 && open_descriptors() == before);
    assert_eq!(
        std::fs::read(output.join("manifest.json")).expect("manifest"),
        out
    );
    for item in list(get(&decoded(&out), "items")) {
        let mut encoded = pyvalue::json::dumps_canonical(get(item, "document")).expect("JSON");
        encoded.push(b'\n');
        let path = output.join(text(get(item, "path")));
        assert_eq!(std::fs::read(path).expect("artifact"), encoded);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// tests/test_cli_project_emit_sql.py::test_another_users_destination_is_refused_as_an_output_write_error
///
/// pietto-cli-text `forge_hooks::GETEUID` (Python patches `os.geteuid`): the command runs as a
/// user who is neither the file's owner nor root.
#[cfg(unix)]
#[test]
fn test_another_users_destination_is_refused_as_an_output_write_error() {
    use pietto_cli_text::forge_hooks::GETEUID;
    use std::os::unix::fs::MetadataExt as _;
    for presentation in ["json", "text"] {
        let dir = scratch("owner");
        let root = project(&dir, "project", "");
        let output = dir.join("artifact.json");
        std::fs::write(&output, b"stale").expect("stale");
        let before = std::fs::metadata(&output).expect("stat");
        GETEUID.set(Some(before.uid() + 1));
        let mut items = argv(&root);
        items.extend(arguments(&["--output", output.to_str().expect("UTF-8")]));
        if presentation == "text" {
            items.extend(arguments(&["--format", "text"]));
        }
        let (code, out, err) = run(&items);
        GETEUID.set(None);
        if presentation == "json" {
            assert_eq!((code, err.as_str()), (2, ""));
            assert_eq!(
                String::from_utf8(out).expect("UTF-8"),
                concat!(
                    r#"{"artifact":null,"blockers":[],"cli_errors":[{"kind":"output_write","#,
                    r#""message":"Output file belongs to another user.","path":null}],"#,
                    r#""diagnostics":[],"format":"pietto.sql-emission.v1","#,
                    "\"status\":\"INPUT_REJECTED\"}\n"
                )
            );
        } else {
            assert_eq!(
                (code, out.as_slice(), err.as_str()),
                (
                    2,
                    &b""[..],
                    "pietto.sql-emission.v1 INPUT_REJECTED\n\
                     error output_write: Output file belongs to another user.\n"
                )
            );
        }
        assert_eq!(std::fs::read(&output).expect("output"), b"stale");
        let after = std::fs::metadata(&output).expect("stat");
        assert_eq!((after.mode(), after.ino()), (before.mode(), before.ino()));
        let stray = std::fs::read_dir(&dir).expect("listing").flatten();
        assert!(
            !stray
                .into_iter()
                .any(|e| e.path().extension().is_some_and(|x| x == "tmp"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// tests/test_cli_project_emit_sql.py::test_injected_file_faults_preserve_destinations_and_report_honestly
///
/// pietto-emit `forge_hooks` (`_publish_fault`): creation, write, replacement and cleanup
/// failures of `_publish`, as Python patches `open_replacement`, the handle's `write`,
/// `os.replace` and `Path.unlink`. `expected` is the CLI's own document without `--output`
/// (Python's `api_bytes`, the API's serialization of the same input, equals it).
#[test]
fn test_injected_file_faults_preserve_destinations_and_report_honestly() {
    use crate::_project::forge_hooks::patch;
    fn fails(errno: i32) -> std::io::Result<()> {
        Err(std::io::Error::from_raw_os_error(errno))
    }
    let dir = scratch("faults");
    let root = project(&dir, "project", "");
    let expected = run(&argv(&root)).1;
    let (existing, absent) = (dir.join("existing.json"), dir.join("absent.json"));
    let with_output = |destination: &Path| {
        let mut items = argv(&root);
        items.extend(arguments(&[
            "--output",
            destination.to_str().expect("UTF-8"),
        ]));
        items
    };
    let messages = |out: &[u8]| -> Vec<(String, String)> {
        let document = decoded(out);
        (list(get(&document, "cli_errors")).iter())
            .map(|e| (text(get(e, "kind")), text(get(e, "message"))))
            .collect()
    };
    let no_temporary = || {
        let names = std::fs::read_dir(&dir).expect("listing").flatten();
        !names
            .into_iter()
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
    };
    let written = "Output file could not be written.";
    let check = |destination: &Path, before: Option<&[u8]>| {
        let (code, out, err) = run(&with_output(destination));
        assert_eq!((code, err.as_str()), (2, ""));
        assert_eq!(
            messages(&out),
            [("output_write".to_owned(), written.to_owned())]
        );
        match before {
            Some(before) => assert_eq!(std::fs::read(destination).expect("kept"), before),
            None => assert!(!destination.exists()),
        }
        assert!(no_temporary());
    };
    std::fs::write(&existing, b"stale").expect("stale");
    {
        let _creation = patch::<fn() -> std::io::Result<()>>("open_replacement", || fails(28));
        check(&existing, Some(b"stale"));
        check(&absent, None);
    }
    {
        let _write = patch::<fn() -> std::io::Result<()>>("write", || fails(5));
        check(&existing, Some(b"stale"));
    }
    let _replace = patch::<fn() -> std::io::Result<()>>("os.replace", || fails(18));
    check(&existing, Some(b"stale"));
    check(&absent, None);
    {
        let _unlink = patch::<fn() -> std::io::Result<()>>("Path.unlink", || fails(1));
        let (code, out, _) = run(&with_output(&existing));
        let cleanup = "Temporary output file could not be removed.";
        assert_eq!(code, 2);
        assert_eq!(
            messages(&out),
            [
                ("output_write".to_owned(), written.to_owned()),
                ("output_write".to_owned(), cleanup.to_owned())
            ]
        );
        assert_eq!(std::fs::read(&existing).expect("kept"), b"stale");
    }
    let leftovers: Vec<_> = (std::fs::read_dir(&dir).expect("listing").flatten())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert_eq!(
        leftovers.len(),
        1,
        "the temporary file whose removal failed"
    );
    std::fs::remove_file(leftovers[0].path()).expect("leftover");
    drop(_replace);
    assert_eq!(
        run(&with_output(&existing)),
        (0, expected.clone(), String::new())
    );
    assert_eq!(std::fs::read(&existing).expect("written"), expected);
    let _ = std::fs::remove_dir_all(&dir);
}

/// tests/test_cli_project_emit_sql.py::test_batch_directory_faults_never_modify_foreign_names
///
/// pietto-cli-text `forge_hooks::POINT` wraps `os.mkdir`, `os.link` and `_write_new` of batch
/// publication and `COARSE_IDENTITY` patches `_file_identity`, as Python does; each fault is a
/// real filesystem action (or a raised `OSError`) at that point. Run in a child process for its
/// descriptor counts.
#[cfg(target_os = "linux")]
#[test]
fn test_batch_directory_faults_never_modify_foreign_names() {
    use pietto_cli_text::forge_hooks::{COARSE_IDENTITY, POINT};
    use std::io::Write as _;
    use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
    use std::rc::Rc;
    if !pietto_cli_text::_batch_output::_descriptors_supported()
        || !alone("test_batch_directory_faults_never_modify_foreign_names")
    {
        return; // Python skips without Linux descriptor publication
    }
    for fault in [
        "root_after_mkdir",
        "artifacts_swap",
        "artifact_exists",
        "manifest_exists",
        "foreign_cleanup",
        "restored_mtime",
        "foreign_hardlink",
        "before_manifest",
    ] {
        let dir = scratch("faults");
        let root = batch_project(&dir);
        let output = dir.join("batch");
        let foreign = dir.join("foreign");
        std::fs::create_dir(&foreign).expect("foreign");
        let sentinel = foreign.join("000000.json");
        std::fs::write(&sentinel, b"KEEP").expect("sentinel");
        let fired = Rc::new(Cell::new(false));
        let (seen, out, parked, away) = (
            Rc::clone(&fired),
            output.clone(),
            dir.join("parked"),
            foreign.clone(),
        );
        POINT.set(Some(Box::new(move |point: &str, name: &Path| {
            let name = name.to_str().expect("UTF-8");
            let artifact = out.join("artifacts/000000.json");
            match (fault, point, name) {
                ("root_after_mkdir", "mkdir", "batch") if !seen.get() => {
                    seen.set(true);
                    std::fs::rename(&out, &parked)?;
                    std::fs::DirBuilder::new().mode(0o700).create(&out)?;
                    std::fs::write(out.join("foreign.txt"), b"KEEP")?;
                }
                ("artifacts_swap", "link", "000000.json") if !seen.get() => {
                    seen.set(true);
                    std::fs::rename(out.join("artifacts"), &parked)?;
                    std::os::unix::fs::symlink(&away, out.join("artifacts"))?;
                }
                ("artifact_exists", "link", "000000.json")
                | ("manifest_exists", "link", "manifest.json")
                    if !seen.get() =>
                {
                    seen.set(true);
                    let path = if name == "manifest.json" {
                        out.join(name)
                    } else {
                        out.join("artifacts").join(name)
                    };
                    let mut options = std::fs::OpenOptions::new();
                    let created = options.write(true).create_new(true).mode(0o600);
                    created.open(path)?.write_all(b"KEEP")?;
                }
                ("foreign_cleanup", "write_new", "000001.json") => {
                    seen.set(true);
                    std::fs::remove_file(&artifact)?;
                    std::fs::write(&artifact, b"KEEP")?;
                    return Err(std::io::Error::other("later write failed"));
                }
                ("restored_mtime" | "foreign_hardlink", "write_new", "manifest.json") => {
                    seen.set(true);
                    if fault == "foreign_hardlink" {
                        std::fs::hard_link(&artifact, away.join("linked.json"))?;
                    } else {
                        let state = std::fs::metadata(&artifact)?;
                        std::fs::write(&artifact, vec![b'X'; state.len() as usize])?;
                        let times = std::fs::FileTimes::new()
                            .set_accessed(state.accessed()?)
                            .set_modified(state.modified()?);
                        std::fs::File::options()
                            .write(true)
                            .open(&artifact)?
                            .set_times(times)?;
                    }
                }
                ("before_manifest", "write_new", "manifest.json") => {
                    seen.set(true);
                    assert!(!out.join(name).exists());
                    for entry in std::fs::read_dir(out.join("artifacts"))? {
                        assert!(std::fs::read(entry?.path())?.ends_with(b"\n"));
                    }
                    return Err(std::io::Error::other("manifest write failed"));
                }
                _ => {}
            }
            Ok(())
        })));
        COARSE_IDENTITY.set(matches!(fault, "restored_mtime" | "foreign_hardlink"));
        let before = open_descriptors();
        let (code, out, _) = run(&batch_argv(
            &root,
            &["--output", output.to_str().expect("UTF-8")],
        ));
        POINT.set(None);
        COARSE_IDENTITY.set(false);
        assert_eq!(open_descriptors(), before, "{fault}");
        assert!(fired.get() && code == 2, "{fault}: {code}");
        let document = decoded(&out);
        assert_eq!(text(get(&document, "status")), "INPUT_REJECTED", "{fault}");
        assert_eq!(
            std::fs::read(&sentinel).expect("sentinel"),
            b"KEEP",
            "{fault}"
        );
        let read = |path: &str| std::fs::read(output.join(path)).expect(path);
        let manifest = output.join("manifest.json");
        match fault {
            "root_after_mkdir" => {
                let names: Vec<_> = (std::fs::read_dir(&output).expect("listing").flatten())
                    .map(|e| e.file_name())
                    .collect();
                assert_eq!(names, ["foreign.txt"]);
                assert_eq!(read("foreign.txt"), b"KEEP");
            }
            "artifact_exists" | "foreign_cleanup" => {
                assert_eq!(read("artifacts/000000.json"), b"KEEP", "{fault}");
            }
            "manifest_exists" => assert_eq!(read("manifest.json"), b"KEEP"),
            "restored_mtime" => {
                assert!(read("artifacts/000000.json").starts_with(b"XXX"));
                assert!(!manifest.exists());
            }
            "foreign_hardlink" => {
                assert!(foreign.join("linked.json").is_file());
                assert!(output.join("artifacts/000000.json").is_file());
                assert!(!manifest.exists());
            }
            _ => assert!(!manifest.exists(), "{fault}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// --- contract read boundary (pietto-project-base `path_trust::seam`, feature `forge-hooks`) ---

use pietto_project_base::_project::path_trust::{
    _NAME_SURROGATE_REPARSE_TAG, _lstat_state, PathTrustError, ProjectFilesystemState,
    ProjectPhysicalIdentity, S_IFLNK, realpath_strict, seam,
};

const READ: &str = "emission_contract_read";
const UNOPENED: &str = "Emission contract file could not be opened inside the project root.";
const CHANGED: &str = "Emission contract file changed while being read.";

/// `argv(root, target, emission_contract=contract)` (without the leading `emit-sql`).
fn argv_for(root: &Path, target: &str, contract: &str) -> Vec<PyStr> {
    let mut items = argv(root);
    items[9] = PyStr::from(target);
    items[11] = PyStr::from(contract);
    items
}

/// `failure(out)`: a refused single document.
fn failure(out: &[u8]) -> Value {
    let document = decoded(out);
    assert_ne!(text(get(&document, "status")), "VERIFIED");
    assert!(matches!(get(&document, "artifact"), Value::Null));
    let Value::Object(pairs) = &document else {
        panic!("an object")
    };
    for key in ["sql", "fixed_values", "parameter_uses", "columns", "ranges"] {
        assert!(
            !pairs
                .iter()
                .any(|(name, _)| *name == Key::Str(PyStr::from(key)))
        );
    }
    document
}

/// `kinds(out)`.
fn kinds(out: &[u8]) -> Vec<(String, Option<String>)> {
    (list(get(&failure(out), "cli_errors")).iter())
        .map(|error| {
            let path = get(error, "path");
            let path = (!matches!(path, Value::Null)).then(|| text(path));
            (text(get(error, "kind")), path)
        })
        .collect()
}

/// `failure(out)["cli_errors"][0]["message"]`.
fn first_message(out: &[u8]) -> String {
    text(get(&list(get(&failure(out), "cli_errors"))[0], "message"))
}

fn verified(out: &[u8]) -> bool {
    text(get(&decoded(out), "status")) == "VERIFIED"
}

fn identity(path: &Path) -> ProjectPhysicalIdentity {
    _lstat_state(path).expect("lstat").physical_identity
}

/// The one refusal a contract read gives: exit 2, no stderr, one `emission_contract_read` error
/// at `contract.json` with `message`.
fn refused_read(result: &(i64, Vec<u8>, String), message: &str) {
    let (code, out, err) = result;
    assert_eq!((*code, err.as_str()), (2, ""));
    assert_eq!(
        kinds(out),
        [(READ.to_owned(), Some("contract.json".to_owned()))]
    );
    assert_eq!(first_message(out), message);
}

/// tests/test_cli_project_emit_sql.py::test_contract_read_is_contained_bounded_and_closes_descriptors
///
/// `seam::FALLBACK` is `_supports_directory_relative_open` patched to `lambda: not fallback`. Both
/// targets and both routes run in one child process (descriptor count); `expected` is the
/// command's own output for `contract.json` (the API artifact, per
/// `test_project_default_json_preserve_is_the_installed_api_artifact`).
#[cfg(unix)]
#[test]
fn test_contract_read_is_contained_bounded_and_closes_descriptors() {
    use crate::_project::project_sql_emission_contract::MAX_INPUT_BYTES;
    use std::os::unix::fs::symlink;
    if !alone("test_contract_read_is_contained_bounded_and_closes_descriptors") {
        return;
    }
    for target in ["postgres", "mysql"] {
        for fallback in [false, true] {
            seam::FALLBACK.set(fallback);
            let dir = scratch("contained");
            let root = project_for(&dir, target, "project", "");
            let contract = std::fs::read(root.join("contract.json")).expect("contract");
            let expected = run(&argv_for(&root, target, "contract.json"));
            assert_eq!(expected.0, 0);
            let outside = dir.join("outside.json");
            std::fs::write(&outside, &contract).expect("outside");
            std::fs::create_dir(root.join("sub")).expect("sub");
            std::fs::write(root.join("sub/contract.json"), &contract).expect("sub contract");
            symlink(&outside, root.join("link.json")).expect("link");
            symlink(root.join("sub"), root.join("linkdir")).expect("linkdir");
            std::fs::create_dir(dir.join("escape")).expect("escape");
            std::fs::write(dir.join("escape/contract.json"), &contract).expect("escaped");
            symlink(dir.join("escape"), root.join("escape")).expect("escape link");
            std::fs::hard_link(&outside, root.join("hard.json")).expect("hard link");
            let fifo = std::process::Command::new("mkfifo")
                .arg(root.join("fifo.json"))
                .status()
                .expect("mkfifo");
            assert!(fifo.success());
            std::fs::create_dir(root.join("dir.json")).expect("dir.json");
            let (root_text, outside_text) = (root.to_str().unwrap(), outside.to_str().unwrap());
            let before = open_descriptors();
            for (contract, path) in [
                (outside_text, None),
                ("../outside.json", None),
                ("./contract.json", None),
                ("sub/../contract.json", None),
                ("sub//contract.json", None),
                ("contract.json/", None),
                ("", None),
                ("link.json", Some("link.json")),
                ("linkdir/contract.json", Some("linkdir/contract.json")),
                ("escape/contract.json", Some("escape/contract.json")),
                ("fifo.json", Some("fifo.json")),
                ("dir.json", Some("dir.json")),
                ("absent.json", Some("absent.json")),
                ("sub", Some("sub")),
            ] {
                let (code, out, err) = run(&argv_for(&root, target, contract));
                assert_eq!((code, err.as_str()), (2, ""), "{contract}");
                let path = path.map(str::to_owned);
                assert_eq!(kinds(&out), [(READ.to_owned(), path)], "{contract}");
                let shown = String::from_utf8(out.clone()).expect("UTF-8");
                assert!(!shown.contains(root_text) && !shown.contains(outside_text));
                if matches!(contract, "linkdir/contract.json" | "escape/contract.json") {
                    assert_eq!(first_message(&out), UNOPENED);
                }
            }
            assert_eq!(open_descriptors(), before);
            // A hard link to a regular file inside the root is a regular file.
            assert_eq!(run(&argv_for(&root, target, "hard.json")), expected);
            assert_eq!(run(&argv_for(&root, target, "sub/contract.json")), expected);
            // The 1 MiB ceiling is inclusive and enforced while reading.
            let mut exact = contract.clone();
            exact.resize(usize::try_from(MAX_INPUT_BYTES).unwrap(), b' ');
            std::fs::write(root.join("exact.json"), &exact).expect("exact");
            exact.push(b' ');
            std::fs::write(root.join("over.json"), &exact).expect("over");
            let (code, out, _) = run(&argv_for(&root, target, "exact.json"));
            assert!(code == 0 && verified(&out));
            let (_, out, _) = run(&argv_for(&root, target, "over.json"));
            assert_eq!(
                kinds(&out),
                [(READ.to_owned(), Some("over.json".to_owned()))]
            );
            assert!(first_message(&out).contains(&MAX_INPUT_BYTES.to_string()));
            assert_eq!(open_descriptors(), before);
            seam::reset();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// tests/test_cli_project_emit_sql.py::test_contract_parent_name_surrogate_is_not_traversed
///
/// Simulated Windows on the fallback route: Python patches `os.lstat` to report `sub` with a
/// reparse tag; `seam::LSTAT` reports `sub` as Windows' `_lstat_state` reads that tag (a
/// name-surrogate tag is a link, any other is not).
#[test]
fn test_contract_parent_name_surrogate_is_not_traversed() {
    // JUNCTION_TAG, CLOUD_FILE_TAG of `_pietto_project_path_trust`.
    for (reparse_tag, admitted) in [(0xA000_0003_u32, false), (0x9000_601A, true)] {
        let dir = scratch("surrogate");
        let root = project(&dir, "project", "");
        std::fs::create_dir(root.join("sub")).expect("sub");
        std::fs::copy(root.join("contract.json"), root.join("sub/contract.json")).expect("copy");
        seam::FALLBACK.set(true);
        // `(root / "sub").resolve()`: Windows' final name without the `\\?\` prefix.
        let reported = realpath_strict(&root.join("sub")).expect("resolve");
        seam::LSTAT.set(Some(Box::new(move |path: &Path, state| {
            Ok(
                if path == reported && reparse_tag & _NAME_SURROGATE_REPARSE_TAG != 0 {
                    ProjectFilesystemState {
                        file_type: S_IFLNK,
                        ..state
                    }
                } else {
                    state
                },
            )
        })));
        let (code, out, err) = run(&argv_for(&root, "postgres", "sub/contract.json"));
        seam::reset();
        if admitted {
            assert!(code == 0 && err.is_empty() && verified(&out));
        } else {
            assert_eq!((code, err.as_str()), (2, ""));
            let path = Some("sub/contract.json".to_owned());
            assert_eq!(kinds(&out), [(READ.to_owned(), path)]);
            assert_eq!(first_message(&out), UNOPENED);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// tests/test_cli_project_emit_sql.py::test_contract_identity_controls_are_mapped_without_traceback
///
/// Stubbed, as in Python: `seam::FSTAT` reports a larger size at the second descriptor state of
/// the contract (the read's closing `_fstat_state`); then each control is raised at the contract's
/// open (`seam::OPEN` sees the contract opened: its leaf on the directory-relative walk, its full
/// path on the fallback, Windows' only route; the next descriptor state raises it, inside the same
/// mapping as `_open_pinned_file`'s). Both routes run on every platform that has both.
#[test]
fn test_contract_identity_controls_are_mapped_without_traceback() {
    const SENTINEL: &str = "SECRET_SENTINEL_9f3a";
    let dir = scratch("controls");
    let root = project(&dir, "project", "");
    let contract = identity(&root.join("contract.json"));
    let mut states = 0;
    seam::FSTAT.set(Some(Box::new(move |mut state: ProjectFilesystemState| {
        if state.physical_identity == contract {
            states += 1;
            if states == 2 {
                state.size += 1;
            }
        }
        Ok(state)
    })));
    let (_, out, _) = run(&argv(&root));
    seam::reset();
    assert_eq!(first_message(&out), CHANGED);
    let controls: [(fn() -> PathTrustError, &str); 3] = [
        (
            || PathTrustError::RootChanged,
            "Project root identity changed while reading the emission contract.",
        ),
        (
            || PathTrustError::IdentityUnavailable,
            "Project filesystem identity is unavailable.",
        ),
        (
            || {
                let error = std::io::Error::new(std::io::ErrorKind::PermissionDenied, SENTINEL);
                PathTrustError::Os(error)
            },
            UNOPENED,
        ),
    ];
    let routes = (controls.into_iter()).flat_map(|control| [(control, false), (control, true)]);
    for ((error, message), fallback) in routes {
        let armed = std::rc::Rc::new(Cell::new(false));
        let arm = std::rc::Rc::clone(&armed);
        seam::FALLBACK.set(fallback);
        seam::OPEN.set(Some(Box::new(move |path: &Path, opened| {
            if opened && path.ends_with("contract.json") {
                arm.set(true);
            }
        })));
        seam::FSTAT.set(Some(Box::new(move |state| {
            if armed.take() {
                Err(error())
            } else {
                Ok(state)
            }
        })));
        let result = run(&argv(&root));
        seam::reset();
        refused_read(&result, message);
        assert!(!String::from_utf8_lossy(&result.1).contains(SENTINEL));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// tests/test_cli_project_emit_sql.py::test_fallback_contract_open_race_is_reported_as_changed
///
/// Real files: `seam::mutate_before_fallback_open` changes the contract between the fallback's
/// inspection and its open.
#[cfg(unix)]
#[test]
fn test_fallback_contract_open_race_is_reported_as_changed() {
    for mutation in ["none", "replace", "size", "mtime"] {
        let dir = scratch("race");
        let root = project(&dir, "project", "");
        let fired = seam::mutate_before_fallback_open(&root.join("contract.json"), mutation);
        let result = run(&argv(&root));
        seam::reset();
        assert_eq!(*fired.borrow(), [true], "{mutation}");
        if mutation == "none" {
            assert!(result.0 == 0 && result.2.is_empty() && verified(&result.1));
        } else {
            refused_read(&result, CHANGED);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// tests/test_cli_project_emit_sql.py::test_descriptor_ctime_split_is_tolerated_only_where_ctime_is_not_comparable
///
/// Simulated Windows CPython on the fallback route: `seam::CTIME_COMPARABLE` is
/// `_CTIME_IS_COMPARABLE`; descriptor states report a ctime 1 ms later than the path-based ones
/// (`later_descriptor_ctime`, with `only` the contract's identity in the comparable case, which
/// Python skips on Windows).
#[test]
fn test_descriptor_ctime_split_is_tolerated_only_where_ctime_is_not_comparable() {
    for ctime_is_comparable in [false, true] {
        if ctime_is_comparable && cfg!(windows) {
            continue; // Windows ctime is not an identity fact
        }
        let dir = scratch("ctime");
        let root = project(&dir, "project", "");
        let contract = identity(&root.join("contract.json"));
        seam::FALLBACK.set(true);
        seam::CTIME_COMPARABLE.set(Some(ctime_is_comparable));
        if ctime_is_comparable {
            seam::FSTAT.set(Some(Box::new(move |mut state: ProjectFilesystemState| {
                if state.physical_identity == contract {
                    state.ctime_ns += 1_000_000;
                }
                Ok(state)
            })));
        } else {
            seam::later_descriptor_ctime();
        }
        let result = run(&argv(&root));
        seam::reset();
        if ctime_is_comparable {
            refused_read(&result, CHANGED);
        } else {
            assert!(result.0 == 0 && result.2.is_empty() && verified(&result.1));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
