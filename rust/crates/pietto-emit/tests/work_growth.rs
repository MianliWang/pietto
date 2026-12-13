//! Work counts of project emission (X1): the analysis bundle's complete check re-derives the whole
//! project's combined topology and reachability, so running it for every plan, inspection and
//! emission step of every owner made a batch grow with the square of the project. It runs once per
//! verification scope (PL.50 Q6 A): once for one owner's emission and once for a whole batch.
//! Each owner's source tables build only their plan's entries; the attribution's lookups are built
//! once per call.

use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at;
use pietto_plan::_project::project_sql_plan::ANALYSIS_BUNDLE_CHECK;
use pietto_plan::_project::project_sql_plan_source_maps::source_entries_indexed;
use pietto_project_base::_project::project_verification_scope::audit::{Audit, audited};
use pyvalue::PyStr;
use std::path::PathBuf;

const CONTRACT: &str = include_str!(
    "../../pietto-compiled/tests/fixtures/joins/postgres-computed_grouped_counts/contract.json"
);
const QUERIES: &str = "query per_key:\n    from rhs\n    group by:\n        key\n    select:\n        \
                       key\n        n = count()\nquery per_id:\n    from lhs\n    group by:\n        \
                       id\n    select:\n        id\n        n = count()\n";

/// `main.pietto` with the contract's two sources, and `modules - 1` modules importing them, each
/// module with two queries.
fn project(modules: usize) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("work-growth-{modules}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    let main = format!(
        "shape Row:\n    id: Int\n    key: Int | None\n    row_key = unique(id)\n\
         source lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\n\
         {QUERIES}export (\n    shape Row,\n    source lhs,\n    source rhs,\n)\n"
    );
    let imported = format!(
        "from \"main.pietto\" import (\n    shape Row,\n    source lhs,\n    source rhs,\n)\n{QUERIES}"
    );
    let mut files = vec![
        (
            "pietto.toml".to_owned(),
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n".to_owned(),
        ),
        ("contract.json".to_owned(), CONTRACT.to_owned()),
        ("main.pietto".to_owned(), main),
    ];
    files.extend((1..modules).map(|i| (format!("m{i:02}.pietto"), imported.clone())));
    for (name, text) in files {
        std::fs::write(root.join(name), text).expect("file");
    }
    root
}

/// `emit-sql --project ROOT` with `selection`, audited: the outcome's exit code and the audit.
fn emit(root: &std::path::Path, selection: &[&str]) -> (i64, Audit) {
    let mut arguments = vec!["--project", root.to_str().expect("UTF-8 root")];
    arguments.extend(selection);
    arguments.extend([
        "--dialect",
        "postgres",
        "--emission-contract",
        "contract.json",
    ]);
    let arguments: Vec<PyStr> = arguments.into_iter().map(PyStr::from).collect();
    let (result, audit) = audited(|| {
        run_project_emit_sql_at(&arguments, 80, pietto_argparse::Version::ANCHOR)
            .expect("encodable")
    });
    assert!(audit.divergences.is_empty(), "{audit:?}");
    (result.exit_code, audit)
}

/// How often the bundle's check ran (`false`) and how often a step relied on its mark (`true`).
fn bundle_checks(audit: &Audit, hit: bool) -> usize {
    (audit.calls.iter())
        .filter(|&&call| call == (ANALYSIS_BUNDLE_CHECK, hit))
        .count()
}

#[test]
fn the_analysis_bundle_is_checked_once_per_emission() {
    for modules in [1, 3] {
        let root = project(modules);
        let (code, audit) = emit(&root, &["--all"]);
        assert_eq!(code, 0, "{modules} modules");
        // Every owner's steps rely on the batch's one check (2 owners per module).
        assert_eq!(bundle_checks(&audit, false), 1, "{modules} modules");
        assert!(bundle_checks(&audit, true) >= 2 * modules, "{audit:?}");
        let one = [
            "--module",
            "main.pietto",
            "--kind",
            "query",
            "--name",
            "per_key",
        ];
        let (code, audit) = emit(&root, &one);
        assert_eq!(code, 0, "{modules} modules, one owner");
        assert_eq!(
            bundle_checks(&audit, false),
            1,
            "{modules} modules, one owner"
        );
        assert!(bundle_checks(&audit, true) >= 1, "{audit:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Each owner's source tables build only their plan's entries and share the attribution's lookups,
/// built once per call with the fact set, so a batch over twice the modules (and owners) builds at
/// most about twice the entries (built per owner, the lookups gave four times). Not counted: the
/// members of every module, which membership still reads once per source map.
#[test]
fn source_tables_build_only_their_plans_entries() {
    let indexed = |modules: usize| {
        let root = project(modules);
        let before = source_entries_indexed();
        let (code, _) = emit(&root, &["--all"]);
        assert_eq!(code, 0, "{modules} modules");
        let _ = std::fs::remove_dir_all(&root);
        source_entries_indexed() - before
    };
    let (small, big) = (indexed(4), indexed(8));
    assert!(
        small > 0 && big * 10 <= small * 22,
        "{small} -> {big} entries indexed"
    );
}
