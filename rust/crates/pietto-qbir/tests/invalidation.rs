//! `assess_project_query_block_ir_invalidation` against the oracle (Pietto 191f0eed,
//! `oracle/venv-191f0eed`): the expected values are the oracle's for the same arguments.

use pietto_project_core::_project::project_ir_verification::ProjectIRChangeDomain as D;
use pietto_qbir::_project::project_query_block_ir_verification::assess_project_query_block_ir_invalidation;

const ALL: &str = "combined_reverse_use_index combined_topological_order combined_reachability";

fn assess(domains: &[D], root_changed: bool) -> String {
    match assess_project_query_block_ir_invalidation(domains, root_changed) {
        Ok(value) => {
            let names = |kinds: &[_]| {
                kinds
                    .iter()
                    .map(|kind: &pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisKind| kind.value())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            format!(
                "{}|{}|{}|{}",
                names(&value.invalidated),
                names(&value.preserved),
                value.overlay.value(),
                value.verification.value()
            )
        }
        Err(error) => error.message,
    }
}

#[test]
fn invalidation_matches_oracle() {
    let roots = "Query-block invalidation requires explicit changed roots.";
    assert_eq!(
        assess(&[], true),
        format!("{ALL}||rebuild_required|rerun_required")
    );
    assert_eq!(
        assess(&[D::Topology], false),
        format!("{ALL}||rebuild_required|rerun_required")
    );
    assert_eq!(
        assess(&[D::Estimates], false),
        format!("|{ALL}|preserved|rerun_required")
    );
    assert_eq!(
        assess(&[D::Properties, D::Estimates], false),
        format!("|{ALL}|rebuild_required|rerun_required")
    );
    // A semantic-evidence change always rebuilds and reverifies; only topology, or a changed
    // completed-semantic root, also invalidates the analyses (0.2.3's
    // `test_semantic_evidence_changes_require_rebuild_and_fresh_verification`).
    for domain in [D::Topology, D::Provenance, D::Properties] {
        let invalidated = if domain == D::Topology {
            format!("{ALL}|")
        } else {
            format!("|{ALL}")
        };
        assert_eq!(
            assess(&[domain], false),
            format!("{invalidated}|rebuild_required|rerun_required")
        );
        assert_eq!(
            assess(&[domain], true),
            format!("{ALL}||rebuild_required|rerun_required")
        );
    }
    assert_eq!(assess(&[D::Estimates, D::Topology], false), roots);
    assert_eq!(assess(&[], false), roots);
    assert_eq!(assess(&[D::Effects, D::Effects], true), roots);
}
