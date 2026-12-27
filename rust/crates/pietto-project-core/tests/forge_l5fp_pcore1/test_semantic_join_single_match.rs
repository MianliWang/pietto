//! `tests/test_semantic_join_single_match.py`: explicit private single-match requests
//! (`with_project_single_match_requests`) over real completed project roots. The port list's 9
//! rows and the 17 `port-crate` rows l5tsem2 left (`stage2/prep/l5tsem2/notes.tsv`); the query-block
//! IR row lives in pietto-qbir's `forge_l5fp_pcore1`, the CLI consumer row in pietto-cli-core's.
//! Grafts between projects parse both into one arena (an `Id` names a node of one arena only).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::Severity;
use pietto_project::_project::json_v2::project_check_result_to_json_dict;
use pietto_project_core::_project::model::ProjectRowFieldNullability;
use pietto_project_core::_project::project_current_joins::current_forward_at_most_one;
use pietto_project_core::_project::project_final_outputs::{
    ProjectConcreteEffectiveOutputEntry, ProjectEffectiveOutputCompletionEntry,
    ProjectFinalOutputRoot,
};
use pietto_project_core::_project::project_grain::ProjectGrainBasisState;
use pietto_project_core::_project::project_join_conditions::{
    ProjectJoinConditionKeyMatch, ProjectRelationshipMaximumBound, ProjectRelationshipMinimumBound,
};
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchProofKind as Proof, ProjectSingleMatchRoot as Root, ProjectSingleMatchScope,
    ProjectSingleMatchState as State,
};
use pyvalue::json::{Key, Value};

use super::sm::{self, BASE, Completed, One, completed, first_entry, forged, request, with};

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(items) = value else {
        panic!("an object")
    };
    (items.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn keys(value: &Value) -> Vec<String> {
    let Value::Object(items) = value else {
        panic!("an object")
    };
    (items.iter())
        .map(|(k, _)| match k {
            Key::Str(s) => s.as_str().expect("UTF-8").to_owned(),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn array(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("an array")
    };
    items
}

fn text(value: &Value) -> &str {
    let Value::Str(s) = value else {
        panic!("a string")
    };
    s.as_str().expect("UTF-8")
}

/// `project_check_result_to_json_dict(check_project_parse_only(root), semantic_diagnostics=...)`.
fn document(one: &One, diagnostics: &[Arc<pietto_diag::errors::Diagnostic>]) -> Value {
    let parsed = one.project.parse();
    project_check_result_to_json_dict(&parsed.parsed, diagnostics, &IndexMap::new())
}

fn prefix_is_identical(original: &Completed, checked: &Completed) {
    assert!(checked.diagnostics.len() >= original.diagnostics.len());
    for (a, b) in original.diagnostics.iter().zip(&checked.diagnostics) {
        assert!(Arc::ptr_eq(a, b));
    }
}

fn target_matches(
    condition: &pietto_project_core::_project::project_join_conditions::ProjectJoinCondition,
) -> Vec<Arc<ProjectJoinConditionKeyMatch>> {
    (condition.key_matches.iter())
        .filter(|m| Arc::ptr_eq(&m.binding, &condition.r#use.target_binding))
        .cloned()
        .collect()
}

fn kinds(
    entry: &pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment,
) -> Vec<Proof> {
    entry.proofs.iter().map(|proof| proof.kind).collect()
}

/// tests/test_semantic_join_single_match.py::test_unproved_actual_matches_warn_on_success
#[test]
fn test_unproved_actual_matches_warn_on_success() {
    for kind in ["inner", "left", "right", "full"] {
        let one = completed(
            &format!("sm_unproved_{kind}"),
            &sm::source(Some("True"), kind),
        );
        let original = &one.completed;
        let checked = with(&one.ast, original, &[request(original, 0)]);
        assert!(Arc::ptr_eq(&checked.roots, &original.roots));
        assert!(Arc::ptr_eq(
            &checked.effective_outputs,
            &original.effective_outputs
        ));
        assert!(checked.ok && original.ok);
        let entry = &checked.single_matches.entries[0];
        assert_eq!(entry.state, State::LegalUnproved);
        assert!(entry.downstream_enforcement_required && entry.proofs.is_empty());
        assert_eq!(entry.input_pairs.len(), 1);
        let join = &entry.joins[0];
        assert!(Arc::ptr_eq(&entry.input_pairs[0].0, &join.input_uses[0]));
        assert!(Arc::ptr_eq(&entry.input_pairs[0].1, &join.input_uses[1]));
        let diagnostic = entry.diagnostic.as_ref().expect("a warning");
        assert_eq!(diagnostic.code, "PIE-S2337");
        assert_eq!(diagnostic.severity, Severity::Warning);
        assert_eq!(checked.diagnostics.len(), 1);
        assert!(Arc::ptr_eq(&checked.diagnostics[0], diagnostic));
        assert!(original.diagnostics.is_empty());
        let json = document(&one, &checked.diagnostics);
        assert_eq!(get(&json, "ok"), &Value::Bool(true));
        let mut names = keys(&json);
        names.sort();
        let mut expected = [
            "schema_version",
            "command",
            "mode",
            "ok",
            "project",
            "inputs",
            "diagnostics",
            "cli_errors",
            "result",
        ];
        expected.sort();
        assert_eq!(names, expected);
        assert_eq!(
            text(get(&array(get(&json, "diagnostics"))[0], "severity")),
            "warning"
        );
    }
}

/// tests/test_semantic_join_single_match.py::test_cross_request_is_invalid_not_implicit_on_true
#[test]
fn test_cross_request_is_invalid_not_implicit_on_true() {
    let one = completed("sm_cross", &sm::source(None, "cross"));
    let original = &one.completed;
    let checked = with(&one.ast, original, &[request(original, 0)]);
    let entry = &checked.single_matches.entries[0];
    assert!(!checked.ok && original.ok);
    assert_eq!(entry.state, State::Invalid);
    assert!(checked.single_matches.obligations.is_empty());
    assert!(entry.proofs.is_empty() && !entry.downstream_enforcement_required);
    let diagnostic = entry.diagnostic.as_ref().expect("an error");
    assert_eq!(diagnostic.code, "PIE-S2338");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(Arc::ptr_eq(&checked.diagnostics[0], diagnostic));
}

/// tests/test_semantic_join_single_match.py::test_predicate_and_extra_filter_prove_same_target_key
#[test]
fn test_predicate_and_extra_filter_prove_same_target_key() {
    for kind in ["inner", "left", "right", "full"] {
        for refinement in [false, true] {
            let predicate = format!(
                "Link(lhs, r){}",
                if refinement { " and r.id > 0" } else { "" }
            );
            let one = completed(
                &format!("sm_predicate_{kind}_{refinement}"),
                &sm::unique_source(kind, Some(&predicate)),
            );
            let original = &one.completed;
            assert!(original.ok, "{:?}", original.diagnostics);
            let checked = with(&one.ast, original, &[request(original, 0)]);
            let assessment = &checked.single_matches.entries[0];
            assert_eq!(assessment.state, State::Proved);
            assert!(checked.ok && checked.diagnostics.is_empty());
            let condition = assessment.condition.as_ref().expect("a condition");
            let matches = target_matches(condition);
            assert_eq!(
                (matches.len(), condition.mandatory_equalities.len()),
                (1, 1)
            );
            assert_eq!(
                matches[0].maximum,
                ProjectRelationshipMaximumBound::AtMostOne
            );
            assert_eq!(matches[0].minimum.value(), "zero_allowed");
            assert_eq!(kinds(assessment), [Proof::MatchedKey]);
            assert!(
                matches!(&assessment.proofs[0].roots[1], Root::KeyMatch(m) if Arc::ptr_eq(m, &matches[0]))
            );
            assert!(!assessment.downstream_enforcement_required);
        }
    }
}

/// tests/test_semantic_join_single_match.py::test_c06_pre_join_limit_is_cardinality_and_post_join_filters_are_not
#[test]
fn test_c06_pre_join_limit_is_cardinality_and_post_join_filters_are_not() {
    let cases = [
        (Some(1), false, false, true),
        (Some(0), false, false, true),
        (Some(2), false, false, false),
        (None, true, false, false),
        (None, false, true, false),
    ];
    for (index, (limit, post, where_, proved)) in cases.into_iter().enumerate() {
        let one = completed(
            &format!("sm_c06_{index}"),
            &sm::limited_source(limit, post, where_),
        );
        let original = &one.completed;
        assert!(original.ok, "{:?}", original.diagnostics);
        let checked = with(&one.ast, original, &[request(original, 0)]);
        let assessment = &checked.single_matches.entries[0];
        assert_eq!(
            assessment.state,
            if proved {
                State::Proved
            } else {
                State::LegalUnproved
            }
        );
        if proved {
            let proofs: Vec<_> = (assessment.proofs.iter())
                .filter(|p| p.kind == Proof::RightLimit)
                .collect();
            assert_eq!(proofs.len(), 1);
            let Some(Root::RelationLimit(bound)) = proofs[0].roots.last() else {
                panic!("a relation limit")
            };
            assert_eq!(sm::owner_name(&one.ast, &bound.owner), "right_named");
            assert_eq!(Some(bound.row_count_upper_bound), limit);
            let pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                pietto_ast::ast_nodes::Definition::TableDef(table),
            ) = &bound.owner.definition
            else {
                panic!("a table owner")
            };
            assert_eq!(Some(bound.clause), one.ast.get(*table).limit_clause);
        }
        assert!(checked.ok);
    }
}

/// tests/test_semantic_join_single_match.py::test_identical_payloads_count_two_actual_matches_without_data_repair
#[test]
fn test_identical_payloads_count_two_actual_matches_without_data_repair() {
    let left = [("l0", 1)];
    let right = [("r0", 1), ("r1", 1)];
    let matches: Vec<_> = right.iter().filter(|row| left[0].1 == row.1).collect();
    assert_eq!(matches.len(), 2);
    assert!(matches[0].0 != matches[1].0 && matches[0].1 == matches[1].1);
    let one = completed("sm_payloads", &sm::source(Some("lhs.id == r.id"), "inner"));
    let original = &one.completed;
    let checked = with(&one.ast, original, &[request(original, 0)]);
    assert_eq!(
        checked.single_matches.entries[0].state,
        State::LegalUnproved
    );
    assert!(Arc::ptr_eq(
        &checked.effective_outputs,
        &original.effective_outputs
    ));
}

/// tests/test_semantic_join_single_match.py::test_warning_source_order_distinct_diagnostics_and_same_object_repetition
#[test]
fn test_warning_source_order_distinct_diagnostics_and_same_object_repetition() {
    let base = sm::source(Some("True"), "inner");
    let tail = base.split("query result:").nth(1).expect("a tail");
    let one = completed("sm_order", &format!("{base}query other:{tail}"));
    let original = &one.completed;
    let (first, other) = (request(original, 0), request(original, 1));
    let distinct = forged(&first, |_| {});
    let checked = with(
        &one.ast,
        original,
        &[
            other.clone(),
            first.clone(),
            first.clone(),
            distinct.clone(),
        ],
    );
    let entries = &checked.single_matches.entries;
    let requests: Vec<_> = entries.iter().map(|e| e.request.clone()).collect();
    for (actual, expected) in requests.iter().zip([&first, &first, &distinct, &other]) {
        assert!(Arc::ptr_eq(actual, expected));
    }
    assert!(Arc::ptr_eq(&entries[0], &entries[1]) && !Arc::ptr_eq(&entries[0], &entries[2]));
    assert_eq!(checked.diagnostics.len(), 3);
    for (actual, entry) in checked
        .diagnostics
        .iter()
        .zip([&entries[0], &entries[2], &entries[3]])
    {
        assert!(Arc::ptr_eq(
            actual,
            entry.diagnostic.as_ref().expect("a warning")
        ));
    }
    assert_eq!(checked.diagnostics[0], checked.diagnostics[1]);
    assert!(!Arc::ptr_eq(
        &checked.diagnostics[0],
        &checked.diagnostics[1]
    ));
}

/// tests/test_semantic_join_single_match.py::test_warning_plus_unrelated_error_preserves_objects_order_and_failure
#[test]
fn test_warning_plus_unrelated_error_preserves_objects_order_and_failure() {
    let one = completed(
        "sm_unrelated_error",
        &format!(
            "{}query broken:\n    from lhs\n    select:\n        bad = missing\n",
            sm::source(Some("True"), "inner")
        ),
    );
    let original = &one.completed;
    assert!(!original.ok && !original.diagnostics.is_empty());
    let checked = with(&one.ast, original, &[request(original, 0)]);
    assert!(!checked.ok);
    prefix_is_identical(original, &checked);
    let last = checked.diagnostics.last().expect("a diagnostic");
    assert!(Arc::ptr_eq(
        last,
        checked.single_matches.entries[0]
            .diagnostic
            .as_ref()
            .expect("a warning")
    ));
    assert_eq!(last.severity, Severity::Warning);
    assert!(
        checked
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    );
}

/// tests/test_semantic_join_single_match.py::test_malformed_and_foreign_requests_are_errors_without_obligations
///
/// Type-enforced: `unit="distinct_final_target"`/`"distinct_payload"` (`ProjectSingleMatchUnit`
/// has one variant), `scope="reverse"` (`ProjectSingleMatchScope`), `input_pairs=(object(),)` and
/// `use=object()` (`_InputPair`, `ProjectNonConcreteJoinUse`), and the `init=False` replaces of
/// `proofs`/`state` (`ProjectSingleMatchAssessment::new(ast, root, request)` derives both).
#[test]
fn test_malformed_and_foreign_requests_are_errors_without_obligations() {
    let mut ast = Ast::new();
    let (_local_project, local) = sm::completed_in(
        &mut ast,
        "sm_local",
        &sm::limited_source(Some(1), false, false),
        &[],
    );
    let (_foreign_project, foreign) = sm::completed_in(
        &mut ast,
        "sm_foreign",
        &sm::limited_source(Some(1), false, false),
        &[],
    );
    let request = request(&local, 0);
    let base = first_entry(&ast, &local, &request);
    let foreign_entry = first_entry(&ast, &foreign, &sm::request(&foreign, 0));
    assert_eq!(
        (base.state, foreign_entry.state),
        (State::Proved, State::Proved)
    );
    assert!(base.condition.is_some() && foreign_entry.condition.is_some());
    let swapped = vec![(base.input_pairs[0].1.clone(), base.input_pairs[0].0.clone())];
    let invalids = [
        forged(&request, |r| r.owner = foreign_entry.request.owner.clone()),
        forged(&request, |r| r.r#use = foreign_entry.request.r#use.clone()),
        forged(&request, |r| r.condition = foreign_entry.condition.clone()),
        forged(&request, |r| {
            r.input_pairs = Some(foreign_entry.input_pairs.clone())
        }),
        forged(&request, |r| r.input_pairs = Some(swapped)),
    ];
    for invalid in invalids {
        let checked = with(&ast, &local, &[invalid]);
        let assessment = &checked.single_matches.entries[0];
        assert_eq!(assessment.state, State::Invalid);
        assert!(!checked.ok && checked.single_matches.obligations.is_empty());
        assert!(assessment.proofs.is_empty());
        assert_eq!(
            assessment.diagnostic.as_ref().expect("an error").code,
            "PIE-S2338"
        );
    }
}

/// tests/test_semantic_join_single_match.py::test_stale_limit_and_condition_do_not_survive_changed_right_producer
#[test]
fn test_stale_limit_and_condition_do_not_survive_changed_right_producer() {
    let mut ast = Ast::new();
    let (_before_project, before) = sm::completed_in(
        &mut ast,
        "sm_before",
        &sm::limited_source(Some(1), false, false),
        &[],
    );
    let request = request(&before, 0);
    let proved = first_entry(&ast, &before, &request);
    let (_after_project, after) = sm::completed_in(
        &mut ast,
        "sm_after",
        &sm::limited_source(Some(2), false, false),
        &[],
    );
    let fresh_request = sm::request(&after, 0);
    assert_eq!(
        first_entry(&ast, &after, &fresh_request).state,
        State::LegalUnproved
    );
    assert_eq!(first_entry(&ast, &after, &request).state, State::Invalid);
    let condition = proved.condition.clone().expect("a condition");
    let stolen = first_entry(
        &ast,
        &after,
        &forged(&fresh_request, |r| r.condition = Some(condition)),
    );
    assert_eq!(stolen.state, State::Invalid);
    assert!(stolen.proofs.is_empty());
}

/// tests/test_semantic_join_single_match.py::test_only_target_direction_proves_matching_count
#[test]
fn test_only_target_direction_proves_matching_count() {
    for kind in ["inner", "left", "right", "full"] {
        for (target_unique, source_unique, proved) in [(true, false, true), (false, true, false)] {
            let one = completed(
                &format!("sm_direction_{kind}_{target_unique}"),
                &sm::asymmetric_source(target_unique, source_unique)
                    .replace("inner join", &format!("{kind} join")),
            );
            let original = &one.completed;
            let checked = with(&one.ast, original, &[request(original, 0)]);
            let entry = &checked.single_matches.entries[0];
            assert_eq!(
                entry.state,
                if proved {
                    State::Proved
                } else {
                    State::LegalUnproved
                }
            );
            let condition = entry.condition.as_ref().expect("a condition");
            let target = &condition.r#use.target_binding;
            let forward: Vec<_> = condition
                .key_matches
                .iter()
                .filter(|m| Arc::ptr_eq(&m.binding, target))
                .collect();
            let reverse: Vec<_> = condition
                .key_matches
                .iter()
                .filter(|m| !Arc::ptr_eq(&m.binding, target))
                .collect();
            assert_eq!(
                (!forward.is_empty(), !reverse.is_empty()),
                (target_unique, source_unique)
            );
            for proof in &entry.proofs {
                for root in &proof.roots {
                    assert!(
                        !reverse
                            .iter()
                            .any(|m| matches!(root, Root::KeyMatch(k) if Arc::ptr_eq(k, m)))
                    );
                }
                assert_eq!(proof.kind, Proof::MatchedKey);
            }
        }
    }
}

/// tests/test_semantic_join_single_match.py::test_two_direct_boundaries_keep_exact_pairs_and_independent_authority
///
/// The scope replacements are `ProjectSingleMatchScope` values (`PATH_HOP`, `WHOLE_PATH`).
#[test]
fn test_two_direct_boundaries_keep_exact_pairs_and_independent_authority() {
    for all_unique in [false, true] {
        let mut ast = Ast::new();
        let source = sm::path_source(all_unique);
        let (_project, original) =
            sm::completed_in(&mut ast, &format!("sm_path_{all_unique}"), &source, &[]);
        assert!(original.ok, "{:?}", original.diagnostics);
        let conditions = sm::conditions(&original);
        let requests: Vec<_> = (0..conditions.len())
            .map(|i| request(&original, i as isize))
            .collect();
        let checked = with(&ast, &original, &requests);
        let [first, second] = &checked.single_matches.entries[..] else {
            panic!("two entries")
        };
        assert_eq!(first.state, State::Proved);
        assert_eq!(
            second.state,
            if all_unique {
                State::Proved
            } else {
                State::LegalUnproved
            }
        );
        for (position, entry) in [first, second].into_iter().enumerate() {
            assert_eq!(entry.request.scope, ProjectSingleMatchScope::DirectBinary);
            assert!(Arc::ptr_eq(
                entry.condition.as_ref().expect("a condition"),
                &conditions[position]
            ));
            assert_eq!((entry.joins.len(), entry.input_pairs.len()), (1, 1));
            let uses = &entry.joins[0].input_uses;
            assert!(
                Arc::ptr_eq(&entry.input_pairs[0].0, &uses[0])
                    && Arc::ptr_eq(&entry.input_pairs[0].1, &uses[1])
            );
            assert!(
                entry
                    .proofs
                    .iter()
                    .all(|proof| proof.kind == Proof::MatchedKey)
            );
        }
        assert!(!Arc::ptr_eq(
            &first.input_pairs[0].1,
            &second.input_pairs[0].1
        ));
        let (_foreign_project, foreign) = sm::completed_in(
            &mut ast,
            &format!("sm_path_foreign_{all_unique}"),
            &source,
            &[],
        );
        let foreign_use = request(&foreign, 0).r#use.clone();
        let foreign_condition = sm::conditions(&foreign)[0].clone();
        let second_pairs = second.input_pairs.clone();
        let invalids = [
            forged(&requests[0], |r| r.r#use = foreign_use),
            forged(&requests[0], |r| r.condition = Some(foreign_condition)),
            forged(&requests[0], |r| r.input_pairs = Some(second_pairs)),
            forged(&requests[0], |r| r.scope = ProjectSingleMatchScope::PathHop),
            forged(&requests[0], |r| {
                r.scope = ProjectSingleMatchScope::WholePath
            }),
        ];
        for invalid in invalids {
            let rejected = with(&ast, &original, &[invalid]);
            assert_eq!(rejected.single_matches.entries[0].state, State::Invalid);
            assert!(rejected.single_matches.obligations.is_empty());
        }
    }
}

/// tests/test_semantic_join_single_match.py::test_attaching_requests_preserves_existing_fallback_diagnostic_identity
#[test]
fn test_attaching_requests_preserves_existing_fallback_diagnostic_identity() {
    let one = completed(
        "sm_fallback",
        &sm::source(Some("True"), "inner").replace("id = lhs.id", "total = sum(lhs.id)"),
    );
    let original = &one.completed;
    assert!(!original.ok);
    assert!(original.diagnostics.iter().any(|d| d.code == "PIE-S2333"));
    let checked = with(&one.ast, original, &[request(original, 0)]);
    prefix_is_identical(original, &checked);
    assert_eq!(
        checked.diagnostics.last().expect("a diagnostic").severity,
        Severity::Warning
    );
}

fn completed_output(
    entries: &[ProjectEffectiveOutputCompletionEntry],
    ast: &Ast,
    name: &str,
) -> Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput> {
    (entries.iter())
        .find_map(|entry| match entry {
            ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(output)
                if sm::owner_name(ast, &output.owner) == name =>
            {
                Some(output.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no completed output {name}"))
}

fn is_entry(
    root: &Root,
    output: &Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
) -> bool {
    matches!(root, Root::Entry(ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(o)) if Arc::ptr_eq(o, output))
}

const TAILS: [&str; 5] = [
    "row",
    "grouped",
    "global",
    "selected_window",
    "hidden_window",
];

/// A `limit 1` for the rows of `tail`, with the order that it takes over more than one row.
fn limit_one(tail: &str) -> &'static str {
    match tail {
        "global" => "    limit 1\n",
        "grouped" => "    order by id\n    limit 1\n",
        "selected_window" => "    order by rn\n    limit 1\n",
        _ => "    order by lhs.id\n    limit 1\n",
    }
}

/// tests/test_semantic_join_single_match.py::test_effective_right_proofs_use_real_tail_producers
#[test]
fn test_effective_right_proofs_use_real_tail_producers() {
    for tail in TAILS {
        for limited in [false, true] {
            let (mut source, _) = sm::tail_source(tail);
            if limited {
                source = if tail == "row" {
                    source.replace("    limit 2\n", "    limit 1\n")
                } else {
                    source + limit_one(tail)
                };
            }
            source += "query result:\n    from lhs\n    let r = upstream\n    left join r on True\n    select:\n        id = lhs.id\n";
            let one = completed(&format!("sm_tail_{tail}_{limited}"), &source);
            let original = &one.completed;
            assert!(original.ok, "{:?}", original.diagnostics);
            let checked = with(&one.ast, original, &[request(original, -1)]);
            let entry = &checked.single_matches.entries[0];
            let proved = limited || tail == "global";
            assert_eq!(
                entry.state,
                if proved {
                    State::Proved
                } else {
                    State::LegalUnproved
                },
                "{tail} {limited}"
            );
            let upstream =
                completed_output(&original.effective_outputs.entries, &one.ast, "upstream");
            for proof in &entry.proofs {
                assert!(is_entry(&proof.roots[0], &upstream));
                assert!(
                    matches!(&proof.roots[1], Root::JoinInputUse(u) if Arc::ptr_eq(u, &entry.input_pairs[0].1))
                );
            }
            assert!(checked.ok);
        }
    }
}

/// tests/test_semantic_join_single_match.py::test_a_reader_of_a_global_query_bounds_a_join_onto_it
#[test]
fn test_a_reader_of_a_global_query_bounds_a_join_onto_it() {
    for hops in [1, 2] {
        for beside in [false, true] {
            let mut source = format!(
                "{BASE}query totals:\n    from rhs\n    select:\n        n = count()\nquery reader1:\n    from totals\n    select:\n        n\nquery reader2:\n    from reader1\n    select:\n        n\nquery result:\n    from lhs\n    let r = reader{hops}\n    inner join r on True\n    select:\n        id = lhs.id\n"
            );
            if beside {
                source += "query other:\n    from lhs\n    let t = totals\n    left join t on True\n    select:\n        id = lhs.id\n";
            }
            let one = completed(&format!("sm_reader_{hops}_{beside}"), &source);
            let original = &one.completed;
            assert!(original.ok, "{:?}", original.diagnostics);
            let checked = with(&one.ast, original, &[request(original, 0)]);
            let [entry] = &checked.single_matches.entries[..] else {
                panic!("one entry")
            };
            assert_eq!(entry.state, State::Proved);
            let [proof] = &entry.proofs[..] else {
                panic!("one proof")
            };
            assert_eq!(proof.kind, Proof::RightGlobal);
            let names: Vec<String> = (proof.roots.iter())
                .flat_map(|root| {
                    (original.effective_outputs.entries.iter()).filter(move |item| {
                        matches!(root, Root::Entry(entry) if entry.is_completion_entry(item))
                    })
                })
                .map(|item| item.owner().identity.declared_name.clone())
                .collect();
            let mut expected: Vec<String> =
                (1..=hops).rev().map(|i| format!("reader{i}")).collect();
            expected.push("totals".to_owned());
            assert_eq!(names, expected);
        }
    }
}

/// tests/test_semantic_join_single_match.py::test_real_unknown_right_grain_is_not_a_row_count_proof
#[test]
fn test_real_unknown_right_grain_is_not_a_row_count_proof() {
    for limited in [false, true] {
        let mut source = sm::two_current_globals_full("        total = left_global.total\n")
            .replace("query result:", "table unknown_rows:");
        if limited {
            source += "    order by left_global.total\n    limit 1\n";
        }
        source += "query result:\n    from lhs\n    let r = unknown_rows\n    left join r on True\n    select:\n        id = lhs.id\n";
        let one = completed(&format!("sm_unknown_grain_{limited}"), &source);
        let original = &one.completed;
        assert!(original.ok, "{:?}", original.diagnostics);
        let checked = with(&one.ast, original, &[request(original, -1)]);
        let entry = &checked.single_matches.entries[0];
        assert_eq!(
            entry.joins[0].right_input.grain.state,
            ProjectGrainBasisState::Unknown
        );
        assert_eq!(
            entry.state,
            if limited {
                State::Proved
            } else {
                State::LegalUnproved
            }
        );
        assert_eq!(!entry.proofs.is_empty(), limited);
        if limited {
            assert_eq!(entry.proofs[0].kind, Proof::RightLimit);
        }
    }
}

/// tests/test_semantic_join_single_match.py::test_import_reexport_replay_keep_exact_limited_right_entry
#[test]
fn test_import_reexport_replay_keep_exact_limited_right_entry() {
    let (source, _) = sm::tail_source("row");
    let a = source.replace("    limit 2\n", "    limit 1\n")
        + "table replay:\n    from upstream\n    select:\n        id\nexport table replay\n";
    let b = "from \"a.pietto\" import table replay as Public\nexport table Public\n";
    let main = "from \"b.pietto\" import table Public as Imported\nshape Local:\n    id: Int\nsource rows: Local = postgres.table(\"rows\")\nquery result:\n    from rows\n    let r = Imported\n    left join r on True\n    select:\n        id = rows.id\n";
    let mut ast = Ast::new();
    let (_project, original) = sm::completed_in(
        &mut ast,
        "sm_reexport",
        main,
        &[("a.pietto", &a), ("b.pietto", b)],
    );
    assert!(original.ok, "{:?}", original.diagnostics);
    let checked = with(&ast, &original, &[request(&original, -1)]);
    let entry = &checked.single_matches.entries[0];
    assert_eq!(entry.state, State::Proved);
    let proof = &entry.proofs[0];
    let Root::Entry(ProjectConcreteEffectiveOutputEntry::ProjectCompletedEffectiveOutput(replay)) =
        &proof.roots[0]
    else {
        panic!("a completed effective output")
    };
    assert_eq!(sm::owner_name(&ast, &replay.owner), "replay");
    let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(replay_root) = &replay.root else {
        panic!("a no-join replay root")
    };
    assert!(
        proof
            .roots
            .iter()
            .any(|root| matches!(root, Root::NoJoinReplay(r) if Arc::ptr_eq(r, replay_root)))
    );
    let Some(Root::RelationLimit(bound)) = proof.roots.last() else {
        panic!("a relation limit")
    };
    assert_eq!(sm::owner_name(&ast, &bound.owner), "upstream");
    assert_eq!(bound.row_count_upper_bound, 1);
}

/// tests/test_semantic_join_single_match.py::test_predicate_filter_keeps_exact_condition_and_rejects_replaced_match
///
/// `replace(condition, key_matches=...)` is type-enforced: `ProjectJoinCondition`'s constructor
/// derives `key_matches` (an `init=False` field) and takes none.
#[test]
fn test_predicate_filter_keeps_exact_condition_and_rejects_replaced_match() {
    let source = sm::unique_source("inner", Some("Link(lhs, r) and r.id > 0"));
    let mut ast = Ast::new();
    let (_original_project, original) =
        sm::completed_in(&mut ast, "sm_filter_original", &source, &[]);
    let condition = sm::conditions(&original)[0].clone();
    let request = request(&original, 0);
    let entry = first_entry(&ast, &original, &request);
    assert_eq!(entry.state, State::Proved);
    let matched = target_matches(&condition)
        .into_iter()
        .next()
        .expect("a target match");
    assert!(matches!(&entry.proofs[0].roots[1], Root::KeyMatch(m) if Arc::ptr_eq(m, &matched)));
    let (_changed_project, changed) = sm::completed_in(
        &mut ast,
        "sm_filter_changed",
        &source.replace("r.id > 0", "r.id < 0"),
        &[],
    );
    let replacement = sm::conditions(&changed)[0].clone();
    let invalid = first_entry(
        &ast,
        &original,
        &forged(&request, |r| r.condition = Some(replacement)),
    );
    assert_eq!(invalid.state, State::Invalid);
}

/// tests/test_semantic_join_single_match.py::test_unique_last_target_does_not_bound_an_earlier_fanout
#[test]
fn test_unique_last_target_does_not_bound_an_earlier_fanout() {
    let source = sm::asymmetric_source(false, true).replace(
        "    let r = rhs\n    inner join r on Link(lhs, r)\n",
        "    let mid = rhs\n    inner join mid on Link(lhs, mid)\n    let r = lhs\n    inner join r on Link(r, mid)\n",
    );
    let one = completed("sm_fanout", &source);
    let original = &one.completed;
    assert!(original.ok, "{:?}", original.diagnostics);
    let checked = with(
        &one.ast,
        original,
        &[request(original, 0), request(original, 1)],
    );
    let [first, last] = &checked.single_matches.entries[..] else {
        panic!("two entries")
    };
    assert_eq!(
        (first.state, last.state),
        (State::LegalUnproved, State::Proved)
    );
    assert!(first.proofs.is_empty() && last.proofs[0].kind == Proof::MatchedKey);
    let actual_paths = [("l0", "r0", "l0"), ("l0", "r1", "l0")];
    assert_eq!(actual_paths[0].2, actual_paths[1].2);
    assert!(!Arc::ptr_eq(
        &first.input_pairs[0].0,
        &last.input_pairs[0].0
    ));
}

/// tests/test_semantic_join_single_match.py::test_existing_warning_and_request_warning_share_json_consumer_in_order
#[test]
fn test_existing_warning_and_request_warning_share_json_consumer_in_order() {
    let path = pyvalue::PyStr::from("warning.pietto");
    let parsed = pietto_syntax::parser_api::parse_source(
        "source raw = postgres.table(\"raw\")\n",
        Some(pietto_diag::errors::StrOrPath::Str(&path)),
    );
    let (mut warning_ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
    let warnings = pietto_semantic::semantic::analyze(&mut warning_ast, script, None)
        .diagnostics
        .clone();
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        (warnings[0].code.as_str(), warnings[0].severity),
        ("PIE-S2303", Severity::Warning)
    );
    let one = completed("sm_json_order", &sm::source(Some("True"), "inner"));
    let original = &one.completed;
    let checked = with(&one.ast, original, &[request(original, 0)]);
    let mut diagnostics = warnings.clone();
    diagnostics.extend(checked.diagnostics.iter().cloned());
    let json = document(&one, &diagnostics);
    assert_eq!(get(&json, "ok"), &Value::Bool(true));
    let items = array(get(&json, "diagnostics"));
    let codes: Vec<&str> = items.iter().map(|item| text(get(item, "code"))).collect();
    assert_eq!(codes, ["PIE-S2303", "PIE-S2337"]);
    assert!(
        items
            .iter()
            .all(|item| text(get(item, "severity")) == "warning")
    );
    assert!(Arc::ptr_eq(&diagnostics[0], &warnings[0]));
    assert!(Arc::ptr_eq(
        &diagnostics[1],
        checked.single_matches.entries[0]
            .diagnostic
            .as_ref()
            .expect("a warning")
    ));
}

/// tests/test_semantic_join_single_match.py::test_cycle_branch_does_not_block_independent_requirement_and_allocates_nothing
#[test]
fn test_cycle_branch_does_not_block_independent_requirement_and_allocates_nothing() {
    let source = sm::source(Some("True"), "inner")
        + "table a:\n    from b\n    let extra = lhs\n    inner join extra on True\n    select:\n        id = b.id\ntable b:\n    from a\n    select:\n        id\n";
    let one = completed("sm_cycle", &source);
    let original = &one.completed;
    assert!(!original.ok && !original.completion.topology.blocked_owners.is_empty());
    let checked = with(
        &one.ast,
        original,
        &[request(original, 0), request(original, 1)],
    );
    let states: Vec<State> = checked
        .single_matches
        .entries
        .iter()
        .map(|e| e.state)
        .collect();
    assert_eq!(states, [State::LegalUnproved, State::Invalid]);
    assert!(checked.single_matches.obligations.len() == 1 && !checked.ok);
    assert!(Arc::ptr_eq(
        &checked.effective_outputs,
        &original.effective_outputs
    ));
    assert!(Arc::ptr_eq(&checked.verification, &original.verification));
    prefix_is_identical(original, &checked);
}

/// tests/test_semantic_join_single_match.py::test_completed_left_limit_or_global_does_not_bound_right_matches
#[test]
fn test_completed_left_limit_or_global_does_not_bound_right_matches() {
    for tail in TAILS {
        let (source, field) = sm::tail_source(tail);
        let source = if tail == "row" {
            source.replace("    limit 2\n", "    limit 1\n")
        } else {
            source + limit_one(tail)
        } + &format!(
            "query result:\n    from upstream\n    let r = rhs\n    full join r on True\n    select:\n        value = upstream.{field}\n"
        );
        let one = completed(&format!("sm_left_limit_{tail}"), &source);
        let original = &one.completed;
        assert!(original.ok, "{:?}", original.diagnostics);
        let checked = with(&one.ast, original, &[request(original, -1)]);
        let entry = &checked.single_matches.entries[0];
        assert_eq!(entry.state, State::LegalUnproved);
        assert_eq!(entry.joins[0].r#use.target_binding.relation_name, "rhs");
        assert!(entry.proofs.is_empty() && checked.ok);
    }
}

fn modern_predicate_match_source(on: &str, tail: &str, templates: bool) -> String {
    let declarations = if templates {
        "relationship ById(a: Row, b: Row):\n    a.id == b.id\nrelationship ActiveTenant(a: Row, b: Row):\n    a.tenant == b.tenant and b.status == \"active\"\n"
    } else {
        ""
    };
    format!(
        "shape Row:\n    id: Int\n    tenant: Int\n    status: Text | None\n    row_key = unique(id, tenant)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\n{declarations}query result:\n    from lhs\n    let r = rhs\n    left join r on {on}\n{tail}    select:\n        id = lhs.id\n        matched = r.id\n"
    )
}

/// tests/test_semantic_join_single_match.py::test_modern_predicate_calls_jointly_prove_composite_target_key
#[test]
fn test_modern_predicate_calls_jointly_prove_composite_target_key() {
    let one = completed(
        "sm_modern_calls",
        &modern_predicate_match_source(
            "ById(lhs, r) and ActiveTenant(lhs, r) and ById(lhs, r)",
            "",
            true,
        ),
    );
    let original = &one.completed;
    assert!(original.ok, "{:?}", original.diagnostics);
    let checked = with(&one.ast, original, &[request(original, 0)]);
    let assessment = &checked.single_matches.entries[0];
    assert_eq!(assessment.state, State::Proved);
    let condition = assessment.condition.as_ref().expect("a condition");
    assert!(current_forward_at_most_one(condition));
    assert_eq!(condition.mandatory_equalities.len(), 3);
    let predicate = condition
        .environment
        .predicate_expression
        .as_ref()
        .expect("a predicate");
    assert_eq!(predicate.calls.len(), 3);
    for (equality, call) in condition.mandatory_equalities.iter().zip(&predicate.calls) {
        assert!(Arc::ptr_eq(&equality.calls[0], call));
    }
    let matches = target_matches(condition);
    assert!(matches.len() == 1 && matches[0].equalities.len() == 3);
    let matched = &matches[0];
    assert!(
        matched
            .properties
            .keys
            .iter()
            .any(|key| Arc::ptr_eq(key, &matched.key))
    );
    let clone = Arc::new((*matched.key).clone());
    assert_py_err!(
        crate::forge::py_panic(|| ProjectJoinConditionKeyMatch::new(
            Arc::downgrade(condition),
            condition,
            matched.binding.clone(),
            clone,
        )),
        ValueError,
        "complete exact input key"
    );
    assert_eq!(
        matched.minimum,
        ProjectRelationshipMinimumBound::ZeroAllowed
    );
    assert_eq!(matched.maximum, ProjectRelationshipMaximumBound::AtMostOne);
    use pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding as Binding;
    assert!(predicate.argument_bindings.iter().all(|bindings| matches!(
        &bindings[1],
        Binding::ProjectRelationBindingOccurrence(b) if Arc::ptr_eq(b, &condition.r#use.target_binding)
    )));
    assert_eq!(kinds(assessment), [Proof::MatchedKey]);
    let join = &assessment.joins[0];
    let left_width = join.left_input.fields.len();
    assert!(
        join.output.row_shape.fields[left_width..]
            .iter()
            .all(|field| field.effective_nullability == ProjectRowFieldNullability::Nullable)
    );
}

/// tests/test_semantic_join_single_match.py::test_modern_predicate_value_context_never_proves_on_cardinality
#[test]
fn test_modern_predicate_value_context_never_proves_on_cardinality() {
    let predicate = "ById(lhs, r) and ActiveTenant(lhs, r)";
    for context in ["or", "not", "where", "select"] {
        let on = match context {
            "or" => "ById(lhs, r) or ActiveTenant(lhs, r)".to_owned(),
            "not" => format!("not ({predicate})"),
            _ => "True".to_owned(),
        };
        let tail = if context == "where" {
            format!("    where {predicate}\n")
        } else {
            String::new()
        };
        let mut source = modern_predicate_match_source(&on, &tail, true);
        if context == "select" {
            source = source.replace(
                "        matched = r.id",
                &format!("        matched = {predicate}"),
            );
        }
        let one = completed(&format!("sm_modern_context_{context}"), &source);
        let original = &one.completed;
        assert!(original.ok, "{:?}", original.diagnostics);
        let checked = with(&one.ast, original, &[request(original, 0)]);
        let assessment = &checked.single_matches.entries[0];
        assert_eq!(assessment.state, State::LegalUnproved);
        let condition = assessment.condition.as_ref().expect("a condition");
        assert!(condition.mandatory_equalities.is_empty() && condition.key_matches.is_empty());
        assert!(assessment.proofs.is_empty());
    }
}

/// tests/test_semantic_join_single_match.py::test_handwritten_on_equality_proves_the_key_a_call_proves
#[test]
fn test_handwritten_on_equality_proves_the_key_a_call_proves() {
    let one = completed(
        "sm_handwritten",
        &modern_predicate_match_source("lhs.id == r.id and lhs.tenant == r.tenant", "", false),
    );
    let original = &one.completed;
    assert!(original.ok, "{:?}", original.diagnostics);
    let checked = with(&one.ast, original, &[request(original, 0)]);
    let assessment = &checked.single_matches.entries[0];
    assert_eq!(assessment.state, State::Proved);
    let condition = assessment.condition.as_ref().expect("a condition");
    let positions: Vec<i64> = condition
        .mandatory_equalities
        .iter()
        .map(|e| e.conjunct_position)
        .collect();
    assert_eq!(positions, [0, 1]);
    assert!(
        condition
            .mandatory_equalities
            .iter()
            .all(|e| e.calls.is_empty())
    );
    let [matched] = &target_matches(condition)[..] else {
        panic!("one target match")
    };
    assert!(
        matched.equalities.len() == condition.mandatory_equalities.len()
            && matched
                .equalities
                .iter()
                .zip(&condition.mandatory_equalities)
                .all(|(a, b)| Arc::ptr_eq(a, b))
    );
    assert_eq!(kinds(assessment), [Proof::MatchedKey]);
    let partial = completed(
        "sm_handwritten_partial",
        &modern_predicate_match_source("lhs.id == r.id", "", false),
    );
    let checked = with(
        &partial.ast,
        &partial.completed,
        &[request(&partial.completed, 0)],
    );
    let assessment = &checked.single_matches.entries[0];
    assert_eq!(assessment.state, State::LegalUnproved);
    let condition = assessment.condition.as_ref().expect("a condition");
    assert_eq!(condition.mandatory_equalities.len(), 1);
    assert!(condition.key_matches.is_empty());
}
