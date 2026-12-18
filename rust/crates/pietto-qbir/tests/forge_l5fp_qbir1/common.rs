//! Lane l5fp-qbir1's helpers beyond the group kit (`tests/forge/`): its own source fixtures
//! (`tests/fixtures/forge_l5fp_qbir1/<case>/`, dumped by `stage2/prep/l5fp-qbir1/cases.tsv`),
//! single-match requests, two projects in one arena, and rebuilt paths for Python's in-place
//! `object.__setattr__` on a record the snapshot shares (class I, `type-enforced`).
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result, with_project_single_match_requests,
};
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchRequest, ProjectSingleMatchScope, ProjectSingleMatchUnit,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRCompletedQueryBlockOutput, ProjectIRQueryBlockEntry as Entry,
    ProjectIRQueryBlockSnapshot, build_project_query_block_ir,
};
use pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin;

use crate::forge::{Roots, project, roots, substituted};
use crate::replace;

crate::forge_copy!(
    pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedSetOperationOutput {
        semantic_entry,
        starting_allocation,
        ending_allocation,
        operator,
        operands,
        active_output,
        active_properties
    },
    pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchRetention {
        position,
        assessment,
        owner_entry,
        boundaries,
        proofs
    },
    pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchProofImage {
        source,
        boundaries,
        producers,
        premise_nodes,
        children
    },
    pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin {
        source,
        condition,
        source_properties,
        node,
        inputs,
        output
    },
    pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix {
        semantic_entry,
        region,
        starting_allocation,
        ending_allocation,
        joins,
        final_join,
        ref_images
    },
    pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence {
        source,
        r#use,
        source_properties,
        producer
    },
    pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureUse {
        capture,
        inner,
        checkpoint,
        fields
    },
    pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureCheckpoint {
        outer,
        read,
        stage,
        output,
        bindings
    },
    pietto_qbir::_project::project_query_block_ir::ProjectIRCapturedField {
        expression,
        capture,
        position
    },
    pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence {
        r#ref,
        output,
        slot
    },
    pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence {
        r#ref,
        producer,
        anchor
    },
    pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput {
        occurrence,
        row_shape
    },
    pietto_project_core::_project::project_ir_properties::ProjectIRJoinRowOutput {
        occurrence,
        row_shape
    },
    pietto_project_core::_project::project_single_match::ProjectSingleMatchProof { kind, roots },
    pietto_project_core::_project::project_single_match::ProjectSingleMatchRequest {
        owner,
        r#use,
        scope,
        unit,
        condition,
        input_pairs
    },
    pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletion {
        base,
        joined_qualifies,
        replay_roots,
        joined_route_stops,
        owners,
        dependencies,
        schedule,
        entries,
        current_regions,
        current_readiness,
        current_tails,
        condition_authority,
        operative_conditions,
        input_scopes,
        allocation_events,
        join_admissions
    },
    pietto_project_core::_project::project_join_conditions::ProjectJoinCondition {
        root,
        ledger,
        r#use,
        inputs,
        environment,
        mode,
        scope,
        expression,
        conjuncts,
        references,
        mandatory_equalities,
        match_inputs,
        key_matches,
        value_type,
        value_types,
        state,
        ready,
        diagnostics,
        unavailable_diagnostics,
        null_rejections
    },
    pietto_project_core::_project::project_join_conditions::ProjectJoinConditionSet {
        uses,
        entries,
        diagnostics,
        predicates,
        predicate_expressions
    },
    pietto_project_core::_project::project_join_conditions::ProjectJoinConditionCompletion {
        historical,
        entries,
        diagnostics
    },
);

/// The sources of `tests/fixtures/forge_l5fp_qbir1/<case>/`, sorted by file name.
pub fn case(name: &str) -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_qbir1")
        .join(name);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| {
            let path = entry.expect("entry").path();
            let file = path.file_name().expect("name").to_string_lossy();
            (
                file.into_owned(),
                std::fs::read_to_string(&path).expect("source"),
            )
        })
        .collect();
    files.sort();
    files
}

/// `main.pietto` of `case` (every case of this lane is one file).
pub fn source(name: &str) -> String {
    let files = case(name);
    assert_eq!(files.len(), 1, "{name}");
    files[0].1.clone()
}

/// [`Roots`] of a case.
pub fn roots_case(name: &str) -> Roots {
    roots(name, &[("main.pietto", &source(name))])
}

/// The join conditions' entries of a completed result.
pub fn conditions(
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Vec<Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>> {
    match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries.clone(),
    }
}

/// `_pietto_project_single_match._request(completed, position)` (negative from the end).
pub fn request(
    completed: &ProjectConcreteCompletedSemanticResult,
    position: isize,
) -> Arc<ProjectSingleMatchRequest> {
    let entries = conditions(completed);
    let index = match position {
        p if p < 0 => entries.len() - p.unsigned_abs(),
        p => p as usize,
    };
    let condition = &entries[index];
    Arc::new(ProjectSingleMatchRequest {
        owner: condition.r#use.owner.clone(),
        r#use: condition.r#use.clone(),
        scope: ProjectSingleMatchScope::DirectBinary,
        unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
        condition: None,
        input_pairs: None,
    })
}

/// `_pietto_plan_joins._requests`: one direct-binary request per join condition.
pub fn requests(
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Vec<Arc<ProjectSingleMatchRequest>> {
    (0..conditions(completed).len() as isize)
        .map(|position| request(completed, position))
        .collect()
}

/// `with_project_single_match_requests(roots.completed, requests)` and its query-block IR.
pub fn with_requests(roots: Roots, requests: &[Arc<ProjectSingleMatchRequest>]) -> Roots {
    let completed = with_project_single_match_requests(&roots.ast, &roots.completed, requests);
    let snapshot = build_project_query_block_ir(&completed, &roots.ast).expect("query-block IR");
    Roots {
        ast: roots.ast,
        completed,
        snapshot,
    }
}

/// [`Roots`] of `source` and the snapshot of `other`, both parsed into one arena (a graft from
/// `other` is a foreign node, as Python's second `tmp_path` build).
pub fn roots_with_other(
    name: &str,
    source: &str,
    other: &str,
) -> (Roots, Arc<ProjectIRQueryBlockSnapshot>) {
    let mut ast = Ast::new();
    let mut built: Vec<_> = ([source, other].iter().enumerate())
        .map(|(index, text)| {
            let root = project(&format!("{name}_{index}"), &[("main.pietto", text)]);
            let parsed =
                check_project_parse_only(&mut ast, &StrOrPath::Path(root), None, &BTreeSet::new());
            assert!(parsed.ok(), "{name}: {:?}", parsed.diagnostics);
            let semantic =
                build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
            let completed = match build_project_completed_semantic_result(&mut ast, &semantic)
                .expect("complete project")
            {
                ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(c) => c,
                _ => panic!("{name}: not concrete"),
            };
            let snapshot = build_project_query_block_ir(&completed, &ast).expect("query-block IR");
            (completed, snapshot)
        })
        .collect();
    let (_, other) = built.pop().expect("other");
    let (completed, snapshot) = built.pop().expect("source");
    let roots = Roots {
        ast,
        completed,
        snapshot,
    };
    (roots, other)
}

/// `next(entry for entry in snapshot.entries if entry.owner.definition.name == name)`, a
/// completed query block.
pub fn query_block(roots: &Roots, name: &str) -> Arc<ProjectIRCompletedQueryBlockOutput> {
    match roots.entry(name) {
        Entry::ProjectIRCompletedQueryBlockOutput(entry) => entry,
        _ => panic!("{name}: not a completed query block"),
    }
}

/// `copy(snapshot)` with query block `name` replaced by `f(entry)` (Python changed records of
/// the entry in place; here the path from the snapshot to them is new).
pub fn with_query_block(
    roots: &Roots,
    name: &str,
    f: impl FnOnce(&ProjectIRCompletedQueryBlockOutput) -> ProjectIRCompletedQueryBlockOutput,
) -> Arc<ProjectIRQueryBlockSnapshot> {
    let old = query_block(roots, name);
    let new = Arc::new(f(&old));
    roots.with_entries(|item| match item {
        Entry::ProjectIRCompletedQueryBlockOutput(entry) if Arc::ptr_eq(entry, &old) => {
            Entry::ProjectIRCompletedQueryBlockOutput(new.clone())
        }
        other => other.clone(),
    })
}

/// [`with_query_block`] with the join prefix's final join replaced by `f(join)` (in `joins` too).
pub fn with_final_join(
    roots: &Roots,
    name: &str,
    f: impl FnOnce(&ProjectIRComposedJoin) -> ProjectIRComposedJoin,
) -> Arc<ProjectIRQueryBlockSnapshot> {
    with_query_block(roots, name, |entry| {
        let prefix = entry.join_prefix.as_ref().expect("join prefix");
        let join = Arc::new(f(&prefix.final_join));
        let prefix = replace!(
            prefix,
            joins = substituted(&prefix.joins, &prefix.final_join, &join),
            final_join = join
        );
        replace!(entry, join_prefix = Some(Arc::new(prefix)))
    })
}

/// A rebuilt path that the verifier accepts unchanged (`unchanged`), so the refusal of
/// `forged` is the forgery's own: an exact port of Python's in-place `object.__setattr__` on a
/// record only that path names. The original stays verified.
pub fn assert_rebuilt(
    roots: &Roots,
    unchanged: &Arc<ProjectIRQueryBlockSnapshot>,
    forged: &Arc<ProjectIRQueryBlockSnapshot>,
) {
    assert!(roots.verify(&roots.snapshot).verified());
    assert!(
        roots.verify(unchanged).verified(),
        "the unchanged rebuild is refused: class I"
    );
    assert!(!roots.verify(forged).verified());
}

/// Class I (L3-RULINGS 2026-12-07T09:18Z): Python's in-place edit of a shared record has no Rust
/// form (`Arc<T>`, no `Cell`/`RefCell`/`Mutex`/atomic field in pietto-qbir or project-core
/// records); the rebuilt path is refused by identity already, unchanged (`unchanged`), and
/// with the forgery (`forged`). The original stays verified.
pub fn assert_class_i(
    roots: &Roots,
    unchanged: &Arc<ProjectIRQueryBlockSnapshot>,
    forged: &Arc<ProjectIRQueryBlockSnapshot>,
) {
    assert!(roots.verify(&roots.snapshot).verified());
    assert!(
        !roots.verify(unchanged).verified(),
        "an unchanged rebuild verifies: an exact port"
    );
    assert!(!roots.verify(forged).verified());
}
