//! Work counts of project emission (X1): the analysis bundle's complete check re-derives the whole
//! project's combined topology and reachability, so running it for every plan, inspection and
//! emission step of every owner made a batch grow with the square of the project. It runs once per
//! verification scope (PL.50 Q6 A): once for one owner's emission and once for a whole batch.
//! Each owner's source tables build only their plan's entries; the attribution's lookups are built
//! once per call, and membership reads every module once per call for all its owners (owner
//! 2026-12-12, X1 A; PL.161).

use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at;
use pietto_emit::_project::project_sql_emission_contract::CONTRACT_JSON;
use pietto_plan::_project::project_sql_plan::ANALYSIS_BUNDLE_CHECK;
use pietto_plan::_project::project_sql_plan_source_maps::{MEMBERSHIP, source_entries_indexed};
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
/// module with two queries; one directory per test (tests run in parallel).
fn project(test: &str, modules: usize) -> PathBuf {
    let root =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("work-growth-{test}-{modules}"));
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
        let root = project("bundle", modules);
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
/// most about twice the entries (built per owner, the lookups gave four times). The members of
/// every module are membership's, counted below.
#[test]
fn source_tables_build_only_their_plans_entries() {
    let indexed = |modules: usize| {
        let root = project("tables", modules);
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

/// How often membership read every module (`false`) and how often a source map reused the call's
/// reading (`true`).
fn membership_reads(audit: &Audit, reused: bool) -> usize {
    (audit.shared.iter())
        .filter(|&&call| call == (MEMBERSHIP, reused))
        .count()
}

/// One public call reads every module's members once for all its owners: a batch of 2 or 6
/// owners and one owner's emission read them once, each source map after the first reuses that
/// reading, and the next call reads them again (two calls never share it).
#[test]
fn membership_is_read_once_per_call() {
    // Count the underlying walk as well. An owner could bypass the shared
    // result entirely and leave no trace in the cache's audit.
    let walks = || {
        pietto_plan::forge_counters::calls()
            .get(MEMBERSHIP)
            .copied()
            .unwrap_or(0)
    };
    for modules in [1, 3] {
        let root = project("membership", modules);
        for _ in 0..2 {
            let before = walks();
            let (code, audit) = emit(&root, &["--all"]);
            assert_eq!(code, 0, "{modules} modules");
            assert_eq!(walks() - before, 1);
            assert_eq!(membership_reads(&audit, false), 1, "{audit:?}");
            assert!(membership_reads(&audit, true) >= 2 * modules, "{audit:?}");
        }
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
        assert_eq!(membership_reads(&audit, false), 1, "{audit:?}");
        assert!(membership_reads(&audit, true) >= 1, "{audit:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A total beside a flag of an earlier table reads the rows of the JOIN three times for its own
/// question; which flags show a constant is found once for all totals. The names and the windows of
/// a SELECT are read once for all questions, also of a table that has a JOIN.
#[test]
fn the_flags_of_many_totals_are_read_together() {
    use pietto_project_core::_project::file_relations::lower_file_relations;
    use pietto_semantic::semantic::analyzer::analyze;
    use pietto_syntax::parser_api::parse_source;

    let readings = |totals: usize, joins: &str| {
        let each =
            |item: &dyn Fn(usize) -> String| (0..totals).map(item).collect::<Vec<_>>().join(", ");
        let text = format!(
            "shape Order:\n    id: Int\n    fee: Int\n    order_key = unique(id)\n\nshape Line:\n    order_id: Int\n    qty: Int\n\nsource orders: Order = postgres.table(\"orders\")\nsource lines: Line = postgres.table(\"lines\")\n\ntable flags:\n    from lines\n{joins}    select order_id, {}\n\nquery q:\n    from flags\n    inner join orders on orders.id == flags.order_id\n    select {}\n",
            each(&|at| format!("x{at} = 1 if qty > {at} else 0, y{at} = qty + {at}")),
            each(&|at| format!("s{at} = sum(flags.x{at} * flags.y{at} * orders.fee)")),
        );
        let parsed = parse_source(&text, None);
        let mut ast = parsed.nodes;
        let script = lower_file_relations(&mut ast, parsed.ast.expect("a script"))
            .unwrap_or_else(|_| panic!("{text}"))
            .script;
        let count = || {
            let calls = pietto_semantic::forge_counters::calls();
            [
                "semantic.total_order.OrderedRelation",
                "semantic.total_order.Named",
                "semantic.total_order.used_windows",
            ]
            .map(|name| calls.get(name).copied().unwrap_or(0))
        };
        let before = count();
        let result = analyze(&mut ast, script, None);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let after = count();
        [0, 1, 2].map(|at| after[at] - before[at])
    };
    for (joins, most) in [
        ("", 3),
        ("    inner join orders on orders.id == lines.order_id\n", 7),
    ] {
        let ([small, few @ ..], [big, many @ ..]) = (readings(20, joins), readings(60, joins));
        assert!(small > 0 && big - small <= most * 40, "{small} -> {big}");
        assert!(few == many && few[0] > 0, "{few:?} -> {many:?}");
    }
}

#[test]
fn only_a_successful_parse_of_the_same_opened_contract_is_shared() {
    use pietto_project_base::_project::project_verification_scope::entry;

    let root = project("contract", 1);
    let check = |code: i64, reused: [bool; 2]| {
        let (actual, audit) = emit(&root, &["--all"]);
        assert_eq!(actual, code);
        let reads: Vec<_> = audit
            .shared
            .iter()
            .filter_map(|&(key, hit)| (key == CONTRACT_JSON).then_some(hit))
            .collect();
        assert_eq!(reads, reused);
    };
    // Keep the enclosing scope live so even reopening the same bytes under
    // the same name has to supply a new identity. Each batch has two owners.
    entry(|| {
        check(0, [false, true]);
        check(0, [false, true]);
        let path = root.join("contract.json");
        std::fs::write(&path, r#"{"x":0,"x":1}"#).expect("duplicate key");
        check(2, [false, false]);
        // A successful JSON parse does not imply a valid emission contract.
        std::fs::write(&path, "{}").expect("missing fields");
        check(2, [false, true]);
        std::fs::write(&path, CONTRACT).expect("restored");
        check(0, [false, true]);
    });
    let _ = std::fs::remove_dir_all(&root);
}

/// The program that a rule changed for one statement ends with that statement. A batch that kept
/// each of them until its end took gigabytes beside many modules.
#[test]
fn a_changed_program_ends_with_its_statement() {
    use pietto_emit::_project::project_sql_emission_cli::{
        _emit_owner_at, _prepare_emission_context, DEFAULT_RULES, EMIT_OWNER_FRAMES,
    };
    use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use pietto_project_base::_project::project_verification_scope::{entry, item};
    use std::sync::Arc;

    let root = project("changed", 1);
    let counted = "table counted:\n    from rhs\n    group by key\n    select key, n = count()\n";
    let query = "query picked:\n    from lhs\n    inner join counted on \
                 counted.key == lhs.key\n    where lhs.id == 1\n    \
                 select id = lhs.id, n = counted.n\n";
    let main = root.join("main.pietto");
    let text = std::fs::read_to_string(&main).expect("main.pietto");
    std::fs::write(&main, text + counted + query).expect("main.pietto");
    let context = _prepare_emission_context(&root, &"contract.json".into())
        .unwrap_or_else(|_| panic!("no emission context"));
    let picked = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == "picked")
        .expect("picked");
    let program = || {
        let Outcome::EmissionOutcome(outcome) = _emit_owner_at(
            EMIT_OWNER_FRAMES,
            &context,
            picked,
            "postgres",
            ProjectSQLLiteralPolicy::PreserveLiterals,
            DEFAULT_RULES,
            false,
        ) else {
            panic!("no outcome")
        };
        assert!(outcome.changed.get().is_some(), "no rule changed it");
        let artifact = outcome.artifact.as_ref().and_then(|a| a.base());
        let plan = artifact.expect("verified").request.plan().expect("plan");
        let changed = plan.scope.analysis_bundle.root();
        Arc::downgrade(&changed.base_plan.attribution._authority)
    };
    entry(|| assert!(item(program).upgrade().is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn equal_module_paths_do_not_share_membership_between_authorities() {
    use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
    use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use pietto_plan::_project::project_sql_plan_source_maps::membership;
    use pietto_project_base::_project::project_verification_scope::entry;
    use std::sync::Arc;

    let root = project("identity", 1);
    let load = || {
        let context = _prepare_emission_context(&root, &"contract.json".into())
            .unwrap_or_else(|_| panic!("no emission context"));
        let Outcome::EmissionOutcome(outcome) = _emit_owner(
            &context,
            &context.owners[0],
            "postgres",
            ProjectSQLLiteralPolicy::PreserveLiterals,
            false,
        ) else {
            panic!("no outcome")
        };
        let plan = outcome
            .artifact
            .as_ref()
            .and_then(|a| a.base())
            .expect("verified")
            .request
            .plan()
            .expect("plan");
        (context, plan)
    };
    let (first, a) = load();
    let (second, b) = load();
    entry(|| {
        let a = membership(&first.ast, &a).expect("first");
        let b = membership(&second.ast, &b).expect("second");
        assert_eq!(a.modules[0].path, b.modules[0].path);
        assert!(Arc::ptr_eq(&a.modules[0], &first.modules[0]));
        assert!(Arc::ptr_eq(&b.modules[0], &second.modules[0]));
    });
}
