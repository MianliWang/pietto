//! Differential test of the Project Explain runtime, JSON v1 document and text against the oracle
//! dump (`tools/explain/dump_explain.py`): each case rebuilds its project tree at its recorded
//! root `{base}/<case>` under a fresh base of this run's own (no host path in the vectors), then,
//! from that base with the relative root "<case>" (as the CLI corpus runs it), compares
//! `_lists_relation_columns`, the runtime outcome, the JSON document bytes and the text.
#![cfg(unix)]

use std::path::PathBuf;

use pietto_explain::_project_explain::json_v1::serialize_project_explain_json_document;
use pietto_explain::_project_explain::runtime_builder::{
    _build_project_explain_runtime, _lists_relation_columns,
};
use pietto_explain::_project_explain::text::render_project_explain_text;
use pietto_package::py::StrOrPath;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

/// The dump's stack below `_build_project_explain_runtime`: `<module>`, `main`, `run`.
const FRAMES: u32 = 1000 - 3;

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn string(value: &Json) -> String {
    let Json::Str(s) = value else { panic!("str") };
    s.as_str().unwrap().to_owned()
}

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("array")
    };
    items
}

fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn project_explain_matches_the_oracle() {
    let path = std::env::var("PIETTO_EXPLAIN_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/explain.vectors"
        )
        .to_owned()
    });
    let data = std::fs::read_to_string(path).unwrap();
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("explain-oracle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    std::env::set_current_dir(&base).unwrap();
    let (mut cells, mut failures) = (0, 0);
    for line in data.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let case = string(get(&line, "case"));
        let root = base.join(
            string(get(&line, "root"))
                .strip_prefix("{base}/")
                .expect("a {base}/<case> root"),
        );
        if matches!(get(&line, "exists"), Json::Bool(true)) {
            std::fs::create_dir_all(&root).unwrap();
            for file in items(get(&line, "files")) {
                let file = items(file);
                let path = root.join(string(&file[0]));
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, unhex(&string(&file[1]))).unwrap();
            }
        }
        let relative = StrOrPath::Path(PathBuf::from(&case));
        let want = get(&line, "out");
        let lists = _lists_relation_columns(&relative, FRAMES);
        let result = _build_project_explain_runtime(&relative, FRAMES).unwrap();
        let json =
            String::from_utf8(serialize_project_explain_json_document(&result.envelope).unwrap())
                .unwrap();
        let text = render_project_explain_text(&result.envelope).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        let checks = [
            (
                "lists",
                matches!(get(want, "lists"), Json::Bool(b) if *b == lists),
            ),
            (
                "outcome",
                string(get(want, "outcome")) == result.outcome.value(),
            ),
            ("json", string(get(want, "json")) == json),
            ("text", string(get(want, "text")) == text),
        ];
        for (name, equal) in checks {
            cells += 1;
            if !equal {
                failures += 1;
                eprintln!("case {case}: {name} differs");
                if name == "json" {
                    eprintln!(" want {}\n got  {json}", string(get(want, "json")));
                }
                if name == "text" {
                    eprintln!(" want {}\n got  {text}", string(get(want, "text")));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    eprintln!("explain: {} / {cells} cells equal", cells - failures);
    assert_eq!(failures, 0);
}
