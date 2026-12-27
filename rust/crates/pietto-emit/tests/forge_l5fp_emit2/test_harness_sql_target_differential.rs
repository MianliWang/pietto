//! `tests/test_harness_sql_target_differential.py` (l5harness's split): the JOIN emission of
//! `M_metamorphic_composition`/`join_chain_accumulated` drifted coherently, and a constructor
//! fault, meet the independent plan walk.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::EmissionArtifact;
use pietto_emit::_project::project_sql_emission_ast::{
    RowBody, SQLJoinQuery, Unit, build_row_requirements, emission_blockers,
};
use pietto_emit::_project::project_sql_emission_rendering::render_join_sql;
use pietto_emit::_project::project_sql_emission_verification::{
    verify_project_sql_emission, verify_row_query,
};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;

use crate::forge::{artifact_with, build_case, cases, copy_join};
use crate::{forge_l5fp_emit2::FIXTURE, graft};

const FILE: &str = "test_harness_sql_target_differential";

/// `_swapped_outputs(body)`: the body's columns and terminals reversed together.
fn swapped_outputs(body: &RowBody) -> Arc<RowBody> {
    let mut columns = body.columns.clone();
    columns.reverse();
    let mut terminals = body.terminals.clone();
    terminals.reverse();
    Arc::new(graft!(body, columns = columns, terminals = terminals))
}

fn join_query(query: &SQLJoinQuery, units: Vec<Unit>) -> Query {
    Query::SQLJoinQuery(Arc::new(SQLJoinQuery {
        request: query.request.clone(),
        units,
        nodes: query.nodes,
        written: Default::default(),
    }))
}

/// tests/test_harness_sql_target_differential.py::test_coordinated_drift_and_constructor_faults_meet_the_independent_walk
///
/// The constructor fault (`monkeypatch.setattr(emitter, "realize_rows", faulty)`, an inject stub)
/// is ported as INDEX §4 routes a stub: the faulty realization's query is built and given to its
/// consumer, `_realize_row_query`'s `verify_row_query` gate, whose refusal is the outcome's only
/// blocker `("PIE-B1008", "internal_plan_ast_correspondence")`.
#[test]
fn test_coordinated_drift_and_constructor_faults_meet_the_independent_walk() {
    let function = "test_coordinated_drift_and_constructor_faults_meet_the_independent_walk";
    let recorded = cases(FIXTURE, FILE, function);
    assert_eq!(recorded.len(), 2, "one case per target");
    for (id, calls) in recorded {
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let Query::SQLJoinQuery(query) = &artifact.ast else {
            panic!("{id}: a JOIN query");
        };
        let request = &artifact.request;
        let original: Arc<dyn EmissionArtifact> = case.outcome.artifact.clone().unwrap();
        assert!(
            verify_project_sql_emission(&original, request)
                .issues
                .is_empty()
        );
        for position in [2, 1] {
            let mut units = query.units.clone();
            units[position] = match (&units[position], &units[2]) {
                (_, Unit::Row(body)) if position == 2 => Unit::Row(swapped_outputs(body)),
                (Unit::Join(join), _) => {
                    let (left, right) = join.inputs.clone();
                    let mut changed = copy_join(join);
                    changed.inputs = (right, left);
                    Unit::Join(Arc::new(changed))
                }
                _ => panic!("{id}: units are JOIN, JOIN, ROW"),
            };
            let drifted = join_query(query, units);
            let Query::SQLJoinQuery(drifted_join) = &drifted else {
                unreachable!()
            };
            let rendered = render_join_sql(&case.ast, drifted_join).expect("rendered");
            let (original, generated) = build_row_requirements(&case.ast, request, &drifted);
            assert_ne!(rendered.sql, artifact.rendered.sql, "{id} {position}");
            let mut changed = artifact_with(artifact, Some(rendered), Some(drifted));
            changed.original_requirements = original;
            changed.generated_requirements = generated;
            let changed: Arc<dyn EmissionArtifact> = Arc::new(changed);
            // The result reads the columns of the old JOIN, which the new one leaves out as unread.
            let expected: &[&str] = match position {
                1 => &["plan_ast_correspondence", "sql_bytes_or_ranges"],
                _ => &["plan_ast_correspondence"],
            };
            assert_eq!(
                verify_project_sql_emission(&changed, request).issues,
                expected,
                "{id} {position}"
            );
        }
        assert!(
            emission_blockers(&case.ast, request, None).is_empty(),
            "{id}"
        );
        let faulty: Vec<Unit> = (query.units.iter())
            .map(|unit| match unit {
                Unit::Row(body) => Unit::Row(swapped_outputs(body)),
                other => other.clone(),
            })
            .collect();
        let faulty = join_query(query, faulty);
        assert!(verify_row_query(&case.ast, request, &artifact.ast, None));
        assert!(!verify_row_query(&case.ast, request, &faulty, None), "{id}");
    }
}

/// tests/test_harness_sql_target_differential.py::test_metamorphic_premises_carry_their_observation_and_join_inputs
///
/// port-crate (l5harness): each `M_metamorphic_composition` variant emits a VERIFIED artifact,
/// and `join_chain_accumulated`'s RIGHT JOIN unit reads the LEFT JOIN unit as its left input (a
/// predecessor JOIN input). The observation export and the pure-boundary parse are test helpers
/// (`_pietto_sql_emission_portable`, `_pietto_sql_emission_pure_boundary`) and retire with them
/// (09:18Z harness-helper class).
#[test]
fn test_metamorphic_premises_carry_their_observation_and_join_inputs() {
    use pietto_emit::_project::project_sql_emission_ast::Producer;
    let function = "test_metamorphic_premises_carry_their_observation_and_join_inputs";
    let recorded = cases(FIXTURE, FILE, function);
    assert_eq!(recorded.len(), 2, "one case per target");
    for (id, calls) in recorded {
        assert_eq!(calls.len(), 3, "{id}: three variants");
        let mut chains = 0;
        for record in &calls {
            let case = build_case(record);
            let artifact = case.artifact();
            if !(record.files.values()).any(|body| body.contains("right join")) {
                continue;
            }
            chains += 1;
            let Query::SQLJoinQuery(query) = &artifact.ast else {
                panic!("{id}: a JOIN query");
            };
            let [Unit::Join(left), Unit::Join(right), Unit::Row(_)] = query.units.as_slice() else {
                panic!("{id}: units are JOIN, JOIN, ROW");
            };
            let kind =
                |body: &pietto_emit::_project::project_sql_emission_joins::JoinBody| match &body
                    .join
                {
                    pietto_emit::_project::project_sql_emission_ast::OrCompiled::Project(join) => {
                        join.kind.value()
                    }
                    _ => panic!("{id}: a project join"),
                };
            assert_eq!([kind(left), kind(right)], ["left", "right"], "{id}");
            let Producer::Unit(Unit::Join(read)) = &right.inputs.0.producer else {
                panic!("{id}: a JOIN unit producer");
            };
            assert!(Arc::ptr_eq(read, left), "{id}");
        }
        assert_eq!(chains, 1, "{id}");
    }
}
