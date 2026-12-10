use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pietto_package::_project::config::{_has_exact_root_package_table, load_project_config};
use pietto_package::py::StrOrPath;
use pietto_project_core::_project::model::{ProjectConfigLoadResult, ProjectDiscoveryErrorKind};
use pietto_toml::_project::toml_text::load_toml_text;

use crate::forge::{self, FRAMES};

/// `_PACKAGE_TABLE` of `test_project_config_loader.py`.
fn package_table() -> String {
    format!(
        "[package]\npath = \".\"\nnamespace = \"a\"\nname = \"x\"\nversion = \"1.0.0\"\n\
         sha256 = \"{}\"\n",
        "0".repeat(64)
    )
}

/// `_project_root(tmp_path, config_text)`: `pietto.toml` under `<dir>/project`.
fn project_root(dir: &Path, config_text: &str) -> PathBuf {
    let root = dir.join("project");
    std::fs::create_dir_all(&root).expect("project dir");
    std::fs::write(root.join("pietto.toml"), config_text).expect("pietto.toml");
    root
}

fn load(root: &Path, frames: u32) -> std::sync::Arc<ProjectConfigLoadResult> {
    load_project_config(&StrOrPath::Path(root.to_path_buf()), frames)
}

/// tests/test_project_config_loader.py::test_toml_nested_too_deeply_reports_project_resource
///
/// `parse`: a 5,000-deep array. `header_probe` (fault, Q2 a): Python makes
/// `_has_exact_root_package_table` raise `RecursionError`; Rust's own fault seam is the frame
/// budget. At the largest budget that still reports the resource error, the loader's first
/// parse (one frame down) succeeds and the header probe (two frames down, in `_validate_config`)
/// runs out, so the failure comes from that probe.
#[test]
fn test_toml_nested_too_deeply_reports_project_resource() {
    let too_deep = |result: &ProjectConfigLoadResult| {
        !result.ok()
            && result.config.is_none()
            && result.errors.len() == 1
            && result.errors[0].kind == ProjectDiscoveryErrorKind::ProjectResource
            && result.errors[0].message == "Project configuration TOML is nested too deeply."
            && result.errors[0].path.as_ref().and_then(|p| p.as_str()) == Some("pietto.toml")
    };
    let parse = format!(
        "schema_version = 1\nx = {}{}\n",
        "[".repeat(5000),
        "]".repeat(5000)
    );
    let root = project_root(&forge::temp_dir("config-deep-parse"), &parse);
    let result = forge::on_big_stack(move || load(&root, FRAMES));
    assert!(too_deep(&result), "{result:?}");

    let probe = "schema_version = 3\n[package]\npath = \"package\"\n";
    let root = project_root(&forge::temp_dir("config-deep-probe"), probe);
    let enough = (0..FRAMES)
        .find(|&frames| !too_deep(&load(&root, frames)))
        .expect("a budget that is enough");
    let frames = enough - 1;
    assert!(too_deep(&load(&root, frames)));
    let document = load_toml_text(probe, frames - 1).expect("the first parse fits");
    assert!(_has_exact_root_package_table(probe, &document, frames - 2).is_err());
}

/// tests/test_project_config_loader.py::test_header_proofs_parse_as_often_however_many_headers_a_string_holds
///
/// stub (Q2 a): Python counts `load_toml_text` calls for 1 and 200 `[package]` lines inside a
/// string and asserts the same count. Rust has no call seam in `pietto-toml`; the same inputs
/// give the same refusal, and 20,000 such lines load within seconds, where one parse per header
/// line (quadratic) would take minutes.
#[test]
fn test_header_proofs_parse_as_often_however_many_headers_a_string_holds() {
    let base = forge::temp_dir("config-headers");
    let text = |lines: usize| {
        format!(
            "schema_version = 4\n[capability_environment]\njunk = \"\"\"\n{}\"\"\"\n{}",
            "[package]\n".repeat(lines),
            package_table()
        )
    };
    let errors: Vec<_> = [1, 200]
        .iter()
        .map(|lines| {
            let result = load(
                &project_root(&base.join(lines.to_string()), &text(*lines)),
                FRAMES,
            );
            assert!(!result.ok());
            result.errors.clone()
        })
        .collect();
    assert_eq!(errors[0], errors[1]);
    let root = project_root(&base.join("20000"), &text(20_000));
    let started = Instant::now();
    assert_eq!(load(&root, FRAMES).errors, errors[0]);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
}
