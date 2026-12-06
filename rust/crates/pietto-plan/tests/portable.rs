//! Differential test of `build_project_sql_plan_portable` against the oracle (lane plan2r).
//!
//! `PIETTO_PORTABLE=<dump.jsonl>` (from `tools/plan/dump_portable.py`) and
//! `PIETTO_PORTABLE_CORPUS=<corpus dir>` (the dump's corpus) run every case: each project
//! (`<corpus>/inputs/<name>`, or the dump's `.synth` roots) is parsed with the Rust
//! `check_project_parse_only`, each literal policy's plan is built and verified, and a verified
//! plan's portable canonical bytes are compared (FNV-1a 64 and length) with the oracle's; every
//! policy cell must be equal. Without them the test fails, so it is ignored;
//! `portable_fixture_matches_oracle` runs the in-tree subset of the 0.2.3 dump.
//! `PIETTO_PORTABLE_OUT=<dir>` also writes there the bytes of each Rust document that differs.

use std::path::PathBuf;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_portable::{
    PortableRaise, build_project_sql_plan_portable,
};
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no field {name}"))
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str")
    };
    s.as_str().expect("utf-8").to_owned()
}

fn count(value: &Value) -> Option<usize> {
    match value {
        Value::Null => None,
        Value::Int(i) => Some(i.decimal_unlimited().parse().expect("a count")),
        _ => panic!("a count"),
    }
}

fn list(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items
}

fn fnv64(data: &[u8]) -> String {
    let mut value: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in data {
        value = (value ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
    }
    format!("{value:016x} {}", data.len())
}

/// The project root of a case: `<corpus>/inputs/<name>`, or the dump's `.synth/<name>`.
fn case_root(case: &Value, corpus: &str, dump: &str) -> PathBuf {
    let id = text(field(case, "id"));
    let name = id.rsplit_once('#').expect("an owner suffix").0;
    match name.strip_prefix("synth/") {
        Some(synth) => PathBuf::from(dump).with_extension("synth").join(synth),
        None => PathBuf::from(corpus).join("inputs").join(name),
    }
}

/// The case's `expected` entries from the Rust chain on its own parse of the project at `root`.
fn run(case: &Value, root: PathBuf) -> Vec<String> {
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root),
        None,
        &std::collections::BTreeSet::new(),
    );
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantics");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic)
    else {
        return vec!["non-concrete".to_owned()];
    };
    let ir = build_project_query_block_ir(&completed, &ast).expect("query-block IR");
    let verification = verify_project_query_block_ir(&ir, &ast).expect("IR verification");
    let bundle = build_project_query_block_ir_analysis_bundle(&verification).expect("bundle");
    let owner = &ir.owners[count(field(case, "owner_index")).expect("an owner index")];
    let mut out = Vec::new();
    for &policy in ProjectSQLLiteralPolicy::ALL {
        let checked = match build_project_sql_plan(&ast, &completed, &bundle, owner, policy)
            .and_then(|plan| {
                verify_project_sql_plan(&ast, &plan, &completed, &bundle, owner, policy, None)
            }) {
            Ok(checked) => checked,
            Err(raised) => {
                out.push(format!("plan {}: {}", raised.class, raised.message));
                continue;
            }
        };
        if !checked.verified() {
            out.push("unverified".to_owned());
            continue;
        }
        out.push(
            match build_project_sql_plan_portable(&ast, &checked, None, None, None) {
                Ok(product) => {
                    let got = format!("ok {}", fnv64(&product.canonical_bytes));
                    let want = list(field(case, "expected")).get(out.len()).map(text);
                    if let Some(dir) = std::env::var_os("PIETTO_PORTABLE_OUT")
                        && want.as_ref() != Some(&got)
                    {
                        let name = format!("{}-{}.bin", text(field(case, "id")), out.len());
                        std::fs::write(
                            PathBuf::from(dir).join(name.replace('/', "_")),
                            &product.canonical_bytes,
                        )
                        .expect("the bytes file");
                    }
                    got
                }
                Err(PortableRaise::Transport(error)) => format!("error {}", error.issue.value()),
                Err(PortableRaise::Other(raised)) => {
                    format!("raise {}: {}", raised.class, raised.message)
                }
            },
        );
    }
    out
}

/// Every case of `dump` (`tools/plan/dump_portable.py`'s lines): each policy cell must equal the
/// oracle's. `root` gives a case's project root.
fn compare(dump: &str, root: &dyn Fn(&Value) -> PathBuf) {
    static WHERE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    std::panic::set_hook(Box::new(|info| {
        if let Some(at) = info.location() {
            *WHERE.lock().unwrap() = format!("{}:{}", at.file(), at.line());
        }
    }));
    let verbose = std::env::var_os("PIETTO_PORTABLE_IDS").is_some();
    let (mut equal, mut total, mut cells, mut cells_equal) = (0, 0, 0, 0);
    let mut classes = std::collections::BTreeMap::<String, usize>::new();
    for line in dump.lines() {
        let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        total += 1;
        let expected: Vec<String> = list(field(&case, "expected")).iter().map(text).collect();
        let id = text(field(&case, "id"));
        let root = root(&case);
        let actual = match std::panic::catch_unwind(|| run(&case, root)) {
            Ok(actual) => actual,
            Err(_) => vec![format!("panic {}", WHERE.lock().unwrap())],
        };
        for (index, want) in expected.iter().enumerate() {
            cells += 1;
            let got = actual.get(index).cloned().unwrap_or_default();
            if verbose {
                eprintln!("CELL {id}[{index}] oracle {want} / rust {got}");
            }
            if *want == got {
                cells_equal += 1;
            } else {
                let key = format!("oracle {:.40} / rust {:.60}", want, got);
                *classes.entry(key).or_default() += 1;
                if verbose {
                    eprintln!("DIFF {id}[{index}] oracle {want} / rust {got}");
                }
            }
        }
        if actual == expected {
            equal += 1;
        }
    }
    let _ = std::panic::take_hook();
    eprintln!("portable: {equal}/{total} cases, {cells_equal}/{cells} policy cells equal");
    for (class, n) in &classes {
        eprintln!("  x{n}: {class}");
    }
    assert!(total > 0, "no cases");
    assert_eq!(cells_equal, cells, "portable policy cells differ");
}

#[test]
#[ignore = "needs PIETTO_PORTABLE and PIETTO_PORTABLE_CORPUS, the full dump and its corpus"]
fn portable_matches_oracle() {
    let path = std::env::var("PIETTO_PORTABLE").expect("PIETTO_PORTABLE: the full dump");
    let dump = std::fs::read_to_string(&path).expect("the dump");
    let corpus = std::env::var("PIETTO_PORTABLE_CORPUS").expect("PIETTO_PORTABLE_CORPUS");
    compare(&dump, &|case| case_root(case, &corpus, &path));
}

/// The in-tree subset of the 0.2.3 dump (`tools/l2tests/pick_subsets.py`), each case parsed
/// from its project tree under `fixtures/portable/`.
#[test]
fn portable_fixture_matches_oracle() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dump = std::fs::read_to_string(fixtures.join("portable.jsonl")).expect("the fixture");
    compare(&dump, &|case| {
        let id = text(field(case, "id"));
        let name = id.rsplit_once('#').expect("an owner suffix").0;
        fixtures.join("portable").join(name)
    });
}
