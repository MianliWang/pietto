//! Forge fixtures of the qbir group (`stage2/lanes/L5-FORGE-INDEX.md` §3): build the valid
//! structure from source text through the crate's own pipeline, forge one field the way the
//! Python test did (`copy` + `object.__setattr__`, or `dataclasses.replace`), and assert the
//! same refusal.
//!
//! - [`project`] / [`fixture`]: a fresh project directory per call (process id + counter);
//!   `tests/fixtures/forge/<case>/` holds sources dumped once from the Python tests' own
//!   constants (`stage2/prep/l5fx-qbir/dump_sources.py`).
//! - [`Roots`]: parse -> semantic -> completed -> query-block IR, with verification and bundle.
//! - `kit.rs`: [`Forge`] + [`forge_copy!`] + [`replace!`] (Python's shallow `copy`: the struct
//!   is new, its fields are the same objects, i.e. `Arc` clones; `replace!` sets fields on that
//!   copy; a Python `dataclasses.replace` also re-runs `__post_init__`, which a test calls
//!   explicitly), list mutators over `Vec` fields, [`py_err`] (a `Result` or a
//!   `panic!("Kind: message")` as one `PyError`) and [`assert_py_err!`] (kind plus the
//!   `match=` regex, searched).
//! - `forge_copy!` list at the end: the qbir and project-core records the ports forge; add a
//!   type here when a port needs it (`stage2/prep/l5fx-qbir/fields.py` prints the entry).
#![allow(dead_code, unused_macros, unused_imports)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub use pietto_ast::ast_nodes::Ast;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectSemanticResult, build_empty_project_semantic_result,
};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};
pub use pietto_project_core::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as ValuesRoot;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRCompletedValuesOutput, ProjectIRQueryBlockEntry, ProjectIRQueryBlockSnapshot,
    build_project_query_block_ir,
};
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockAnalysisBundle, ProjectIRQueryBlockVerificationIssueKind as Kind,
    ProjectIRQueryBlockVerificationResult, build_project_query_block_ir_analysis_bundle,
    verify_project_query_block_ir,
};
mod kit;
pub use kit::*;

/// `pietto.toml` of every forge project (the Python helpers' `_project`).
pub const CONFIG: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";

/// A new project directory under `CARGO_TARGET_TMPDIR` holding `files` and `pietto.toml`.
pub fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    // One directory per call: tests run in parallel and share case names.
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge_{}_{name}_{call}", std::process::id()));
    std::fs::create_dir_all(&root).expect("project dir");
    std::fs::write(root.join("pietto.toml"), CONFIG).expect("pietto.toml");
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("source dir");
        std::fs::write(path, text).expect("source");
    }
    root
}

/// The sources of `tests/fixtures/forge/<case>/`, sorted by file name.
pub fn fixture(case: &str) -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge")
        .join(case);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| {
            let path = entry.expect("entry").path();
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            (name, std::fs::read_to_string(&path).expect("source"))
        })
        .collect();
    files.sort();
    files
}

/// Parse -> empty semantic result of `files` (asserting a clean parse).
pub fn semantic(name: &str, files: &[(&str, &str)]) -> (Ast, Arc<ProjectSemanticResult>) {
    let root = project(name, files);
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(&mut ast, &StrOrPath::Path(root), None, &BTreeSet::new());
    assert!(parsed.ok(), "{name}: {:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    (ast, semantic)
}

/// The concrete completed semantic result of `files`.
pub fn completed(
    name: &str,
    files: &[(&str, &str)],
) -> (Ast, Arc<ProjectConcreteCompletedSemanticResult>) {
    let (mut ast, semantic) = semantic(name, files);
    match build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project") {
        ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) => {
            (ast, completed)
        }
        _ => panic!("{name}: not concrete"),
    }
}

/// One built project: its AST, completed result and query-block IR snapshot.
pub struct Roots {
    pub ast: Ast,
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub snapshot: Arc<ProjectIRQueryBlockSnapshot>,
}

/// [`Roots`] of inline sources.
pub fn roots(name: &str, files: &[(&str, &str)]) -> Roots {
    let (ast, completed) = completed(name, files);
    let snapshot = build_project_query_block_ir(&completed, &ast).expect("query-block IR");
    Roots {
        ast,
        completed,
        snapshot,
    }
}

/// [`Roots`] of `tests/fixtures/forge/<case>/`.
pub fn roots_of(case: &str) -> Roots {
    let files = fixture(case);
    let files: Vec<_> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    roots(case, &files)
}

/// `main.pietto` only.
pub fn roots_main(name: &str, source: &str) -> Roots {
    roots(name, &[("main.pietto", source)])
}

impl Roots {
    /// `verify_project_query_block_ir(snapshot)`; the verifier itself must not raise.
    pub fn verify(
        &self,
        snapshot: &Arc<ProjectIRQueryBlockSnapshot>,
    ) -> Arc<ProjectIRQueryBlockVerificationResult> {
        verify_project_query_block_ir(snapshot, &self.ast).expect("the verifier returns a result")
    }
    /// The issue kinds of verifying `snapshot`, in order.
    pub fn kinds(&self, snapshot: &Arc<ProjectIRQueryBlockSnapshot>) -> Vec<Kind> {
        kinds(&self.verify(snapshot))
    }
    /// The verified bundle of the unforged snapshot.
    pub fn bundle(&self) -> Arc<ProjectIRQueryBlockAnalysisBundle> {
        let verified = self.verify(&self.snapshot);
        assert!(verified.verified(), "{:?}", kinds(&verified));
        build_project_query_block_ir_analysis_bundle(&verified).expect("bundle")
    }
    /// The one entry whose owner is declared `name` (`_owned` / `_entry`).
    pub fn entry(&self, name: &str) -> ProjectIRQueryBlockEntry {
        entry(&self.snapshot, name)
    }
    /// `copy(snapshot)` with `entries` mapped by `f`.
    pub fn with_entries(
        &self,
        f: impl FnMut(&ProjectIRQueryBlockEntry) -> ProjectIRQueryBlockEntry,
    ) -> Arc<ProjectIRQueryBlockSnapshot> {
        Arc::new(crate::replace!(
            self.snapshot,
            entries = self.snapshot.entries.iter().map(f).collect()
        ))
    }
}

impl Roots {
    /// `copy(snapshot)` with the VALUES-like entry `entry` rebuilt over a forged semantic `root`.
    /// Python sets the field on the relation the snapshot shares with its completed result; an
    /// `Arc` record cannot change in place, so this rebuilds the entry's path, and the verifier
    /// refuses that path by identity alone (`Ledger`, `ActiveRoot`, `SemanticEvidence` for an
    /// unchanged copy): a port over it records `type-enforced` (in-place change of a shared record).
    pub fn with_values_root(
        &self,
        entry: &Arc<ProjectIRCompletedValuesOutput>,
        root: ValuesRoot,
    ) -> Arc<ProjectIRQueryBlockSnapshot> {
        let semantic_entry = Arc::new(crate::replace!(entry.semantic_entry, root = root));
        let forged = Arc::new(crate::replace!(entry, semantic_entry = semantic_entry));
        self.with_entries(|item| match item {
            ProjectIRQueryBlockEntry::ProjectIRCompletedValuesOutput(other)
                if Arc::ptr_eq(other, entry) =>
            {
                ProjectIRQueryBlockEntry::ProjectIRCompletedValuesOutput(forged.clone())
            }
            other => other.clone(),
        })
    }
    /// The VALUES-like entries (VALUES, table function, Unnest), in order.
    pub fn values_entries(&self) -> Vec<Arc<ProjectIRCompletedValuesOutput>> {
        (self.snapshot.entries.iter())
            .filter_map(|entry| match entry {
                ProjectIRQueryBlockEntry::ProjectIRCompletedValuesOutput(item) => {
                    Some(item.clone())
                }
                _ => None,
            })
            .collect()
    }
}

/// The one entry of `snapshot` whose owner is declared `name`.
pub fn entry(snapshot: &ProjectIRQueryBlockSnapshot, name: &str) -> ProjectIRQueryBlockEntry {
    let matches: Vec<_> = (snapshot.entries.iter())
        .filter(|entry| entry.owner().identity.declared_name == name)
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// The issue kinds of a verification result, in order.
pub fn kinds(result: &ProjectIRQueryBlockVerificationResult) -> Vec<Kind> {
    result.issues.iter().map(|issue| issue.kind).collect()
}

use pietto_project_core::_project::project_completion::{
    ProjectCompletion, ProjectCompletionCycle, ProjectCompletionTopology,
};
use pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse;

crate::forge_copy!(
    ProjectIRQueryBlockSnapshot {
        completed, base_plan, join_stage, owners, dependencies, schedule, entries,
        grain_origins, structural, requirements, expression_uses, capture_uses,
        captured_fields,
    },
    ProjectIRExpressionBlockUse { r#use, consumer, producer, output, column },
    ProjectConcreteCompletedSemanticResult {
        roots, single_match_requests, single_matches, semantic_result, verification,
        completion, effective_outputs, diagnostics, listed, ok,
    },
    ProjectCompletion { verification, plan, owners, dependencies, schedule, entries, topology, reads },
    ProjectCompletionTopology {
        verification, owners, set_operands, dependencies, expression_uses, capture_uses,
        schedule, cycles, blocked_owners,
    },
    ProjectCompletionCycle { members, dependencies, witness, diagnostics },
    pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleUnnestOccurrenceFact { owner, occurrence, query_let, binding_name_span, source_binding_name, binding_candidates, source_binding_position, source_target, source_field, collect_read, nested_type, element_fields, join_candidates, status, reason, diagnostic, awaits_producer_row },
    pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput { base_entry, root, fields, schema, row_domain, origin, uniqueness, ordering, limit },
    pietto_project_core::_project::project_unnest::ProjectUnnestRelation { definition, fact, columns, diagnostics, schema },
    pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedValuesOutput { semantic_entry, starting_allocation, ending_allocation, operator, active_output, active_properties },
    pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput { semantic_entry, source_properties, starting_allocation, ending_allocation, operators, row_outputs, scalar_outputs, input_slots, uses, aggregate_contexts, window_policies, effects, row_properties, active_output, active_properties, relation_input, join_prefix, join_properties },
    pietto_qbir::_project::project_query_block_ir::ProjectIRReboundExistingOutput { semantic_entry, rebuilt_fragment, starting_allocation, ending_allocation, relation_input, aggregate_contexts, row_properties, active_output, active_properties },
    pietto_qbir::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput { semantic_entry, starting_allocation, ending_allocation, active_output, active_properties },
    pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence { node, kind, evidence },
    pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput { occurrence, row_shape },
    pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRowShape { relation, producer, operator, fields },
    pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRowField { field_position, evidence, semantic_source, effective_nullability, introduction_use, nulling_joins, final_identity },
    pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties { relational, multiplicity, ordering, cardinality, effect },
    pietto_project_core::_project::project_grain::ProjectRelationGrainFactorIdentity { owner, kind },
    pietto_project_core::_project::project_grain::ProjectJoinGrainFactorIdentity { base, introduction_use, nulling_joins, source_factor, kind, hashed },
    pietto_project_core::_project::project_table_function::ProjectTableFunctionRelation { definition, signature, arguments, row_count, columns, diagnostics, schema },
    pietto_project_core::_project::project_table_function::ProjectTableFunctionSignature { name, family, identity, argument_type, arity, determinism, side_effects, error_behavior, evaluation_count },
    pietto_project_core::_project::project_ir::ProjectIROperatorFlowUseOccurrence { r#ref, output, slot },
    pietto_project_core::_project::project_ir::ProjectIRUseOccurrence { r#ref, output, slot, role, source_order, anchor },
    pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockStructuralExtension { base_plan, join_stage, starting_allocation, ending_allocation, nodes, outputs, input_slots, uses },
    pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationResult { root, status, issues },
    pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle { verification, combined_reverse_uses, combined_topological_order, combined_reachability },
    pietto_qbir::_project::project_query_block_ir_inspection::ProjectIRQueryBlockInspection { analysis_bundle, summary, verification, root, completed, project_completion, effective_output_completion, phase62_verification, phase62_root, base_plan, join_stage, sections, combined_reverse_uses, combined_topological_order, combined_reachability },
    pietto_project_core::_project::project_multifact::ProjectAggregateFactOccurrence { identity, context, aggregate_result, aggregate, select_fact, selected_output_ordinal, stage_scalar_output, final_scalar_output, input_row_properties, result_row_properties, home_relation_properties, home_field, home_value_class, source_intrinsic_grain, result_intrinsic_grain },
    pietto_project_core::_project::project_multifact::ProjectMultiFactAnalysis { evaluation, base_relational, join_regions, facts, home_localities, non_concrete_regions, home_alignments, facts_by_context, facts_by_home_output },
);

impl Forge for pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain {
    fn forge_copy(&self) -> Self {
        self.clone()
    }
}

impl Forge for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties {
    fn forge_copy(&self) -> Self {
        self.clone()
    }
}
