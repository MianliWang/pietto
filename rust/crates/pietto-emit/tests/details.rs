//! The compile-time words against the registry of `pietto_diag::details`.

use std::collections::BTreeSet;
use std::panic::catch_unwind;

use pietto_diag::details::{WORDS, lookup, split};
use pietto_emit::_project::project_duckdb_emission as duckdb;
use pietto_emit::_project::project_sql_emission_aggregation::{
    _domain_detail, EXTREMA_FUNCTIONS, FILTERED_FUNCTIONS, QUANTILE_FUNCTIONS, SPREAD_FUNCTIONS,
};
use pietto_emit::_project::project_sql_emission_ast::PREMISE_VALUES;
use pietto_emit::_project::project_sql_emission_contract::{CODES, unavailable_detail};
use pietto_emit::_project::project_sql_emission_suggestions::{
    _ACTIONS, _GROUPS, INTERNAL_CHECK, blocker_suggestion,
};
use pietto_emit::_project::project_sql_emission_windows::FRAME_UNIT_TARGETS;
use pietto_emit::_project::project_sqlite_emission as sqlite;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanBlockerKind;

/// A registered word has a blocker code of the emitter and, on some target, a suggestion.
#[test]
fn every_registered_compile_word_has_a_suggestion() {
    let _quiet = crate::thread_hook::thread_panic_hook(|_| {});
    for entry in WORDS {
        for &code in entry.compile {
            assert!(CODES.iter().any(|(known, _)| *known == code), "{entry:?}");
            let suggested = [None, Some("postgres"), Some("mysql")]
                .into_iter()
                .any(|family| {
                    catch_unwind(|| blocker_suggestion(code, entry.word, family)).is_ok()
                })
                || catch_unwind(|| duckdb::suggestion(code, entry.word)).is_ok()
                || catch_unwind(|| sqlite::suggestion(code, entry.word)).is_ok();
            assert!(suggested, "{code} {} has no suggestion", entry.word);
        }
    }
}

/// Every word of the suggestion tables, of the plan's refusals and of the generated families is
/// registered for a blocker, or is `internal_*`.
#[test]
fn every_compile_word_is_registered() {
    let families: Vec<String> = (PREMISE_VALUES.iter())
        .flat_map(|(key, _)| ["missing", "mismatch"].map(|end| format!("{key}_premise_{end}")))
        .chain(
            (FRAME_UNIT_TARGETS.iter())
                .map(|(unit, _)| format!("window_frame_{unit}_not_admitted")),
        )
        .chain(
            SPREAD_FUNCTIONS
                .iter()
                .map(|f| format!("{f}_int_not_admitted")),
        )
        .chain(
            [
                &["count", "count_distinct", "sum", "avg"],
                EXTREMA_FUNCTIONS,
            ]
            .into_iter()
            .chain([SPREAD_FUNCTIONS, QUANTILE_FUNCTIONS, FILTERED_FUNCTIONS])
            .flatten()
            .map(|function| _domain_detail(function)),
        )
        .chain(
            ["first_value", "last_value", "nth_value"]
                .map(|f| format!("window_{f}_exclude_ties_not_admitted")),
        )
        .collect();
    let words: BTreeSet<&str> = (_GROUPS.iter())
        .flat_map(|(details, _)| details.iter().copied())
        .chain(_ACTIONS.iter().map(|(detail, _)| *detail))
        .chain(duckdb::_SUGGESTIONS.iter().map(|(detail, _)| *detail))
        .chain(sqlite::_SUGGESTIONS.iter().map(|(detail, _)| *detail))
        .chain((ProjectSQLPlanBlockerKind::ALL.iter()).map(|kind| unavailable_detail(*kind)))
        .chain(families.iter().map(String::as_str))
        .collect();
    let unregistered: Vec<&str> = (words.into_iter())
        .filter(|word| {
            !matches!(split(word), Ok((None, _)))
                && lookup(word).is_none_or(|entry| entry.compile.is_empty())
        })
        .collect();
    assert!(
        unregistered.is_empty(),
        "{} words are not registered: {unregistered:#?}",
        unregistered.len()
    );
}

/// Every `internal_*` word has one action, for each code and target: it stands alone, and is to be
/// reported.
#[test]
fn an_internal_word_has_one_action() {
    for (code, _) in CODES {
        for detail in [
            "internal_stage_input_not_bound",
            "internal_sql_bytes_or_ranges",
        ] {
            let actions = [None, Some("postgres"), Some("mysql")]
                .map(|family| blocker_suggestion(code, detail, family))
                .into_iter()
                .chain([
                    duckdb::suggestion(code, detail),
                    sqlite::suggestion(code, detail),
                ]);
            for action in actions {
                assert_eq!(action, INTERNAL_CHECK, "{code} {detail}");
            }
        }
    }
    assert!(INTERNAL_CHECK.starts_with("Report this code"));
}

/// The table of refusals on each page gives the texts that the target has of its own.
#[test]
fn each_suggestion_stands_in_the_table_of_the_page() {
    let pages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/spec");
    // A checkout of the Rust workspace alone has no `docs`.
    if !pages.is_dir() {
        return;
    }
    let duckdb = duckdb::_SUGGESTIONS.iter().map(|(k, v)| (*k, v.as_str()));
    for (page, texts) in [
        ("duckdb-arrow-route-v1.md", duckdb.collect()),
        ("sqlite-project-v1.md", sqlite::_SUGGESTIONS.to_vec()),
    ] {
        let page = std::fs::read_to_string(pages.join(page)).unwrap();
        for (detail, text) in texts {
            let row = |line: &&str| line.starts_with("| ") && line.contains(&format!("`{detail}`"));
            let written = text.replace('|', "\\|");
            // The page names the accepted release, a Rust test build has 0.2.3's (`forge-release`).
            let parts = || written.split(pietto_observe::postgres_release!());
            assert!(
                (page.lines().filter(row)).any(|line| parts().all(|part| line.contains(part))),
                "{detail}: {text}"
            );
        }
    }
}

/// A debug build refuses a blocker whose word is not registered for its code.
#[test]
#[cfg(debug_assertions)]
fn a_blocker_takes_only_a_registered_word() {
    use pietto_emit::_project::project_sql_emission_contract::{Blocker, BlockerSubject};

    let _quiet = crate::thread_hook::thread_panic_hook(|_| {});
    for (code, detail, admitted) in [
        ("PIE-B1003", "full_join_not_admitted", true),
        ("PIE-B1008", "internal_plan_ast_correspondence", true),
        ("PIE-B1007", "full_join_not_admitted", false),
        ("PIE-B1003", "private_join_not_admitted", false),
        ("PIE-B1003", "mysql_full_join_approved_non_support", false),
    ] {
        let made = catch_unwind(|| Blocker::new(code, detail, BlockerSubject::Other, None));
        assert_eq!(made.is_ok(), admitted, "{code} {detail}");
    }
}
