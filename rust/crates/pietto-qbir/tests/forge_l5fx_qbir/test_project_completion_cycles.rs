//! `tests/test_project_completion_cycles.py` (base `c32efdd`): `BASE + CYCLES[3] + _query("good")`.

use std::sync::Arc;

use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationStatus as Status;

use crate::forge::{py_check, py_err, roots_of};
use crate::{assert_py_err, replace};

/// tests/test_project_completion_cycles.py::test_foreign_edges_duplicate_owners_and_forged_topology_are_rejected
#[test]
fn test_foreign_edges_duplicate_owners_and_forged_topology_are_rejected() {
    let local = roots_of("cycles_two_join_good");
    let foreign = roots_of("cycles_two_join_good");
    let ast = &local.ast;
    let completion = &local.completed.completion;
    let topology = &completion.topology;
    assert_py_err!(
        py_check(|| replace!(
            completion,
            topology = foreign.completed.completion.topology.clone()
        )
        .__post_init__(ast)),
        ValueError,
        "topology authority"
    );
    let mut owners = completion.owners.clone();
    owners.push(owners[0].clone());
    assert_py_err!(
        py_check(|| replace!(completion, owners = owners).__post_init__(ast)),
        ValueError,
        "canonical fragment order"
    );
    let mut dependencies = topology.dependencies.clone();
    dependencies[0] = foreign.completed.completion.dependencies[0].clone();
    let mut schedule = topology.schedule.clone();
    schedule.push(topology.blocked_owners[0].clone());
    let cycle = &topology.cycles[0];
    let members = cycle.members[..cycle.members.len() - 1].to_vec();
    let corruptions = [
        replace!(topology, dependencies = dependencies),
        replace!(
            topology,
            dependencies = topology.dependencies[..topology.dependencies.len() - 1].to_vec()
        ),
        replace!(topology, schedule = schedule),
        replace!(topology, cycles = vec![]),
        replace!(
            topology,
            cycles = vec![Arc::new(replace!(cycle, members = members))]
        ),
    ];
    for corrupted in corruptions {
        assert_py_err!(py_check(|| corrupted.validate(ast)), ValueError);
        let bad_completion = replace!(completion, topology = Arc::new(corrupted.forge_copy()));
        let bad_result = replace!(local.completed, completion = Arc::new(bad_completion));
        let bad_snapshot = Arc::new(replace!(local.snapshot, completed = Arc::new(bad_result)));
        let result = py_err(|| Ok(local.verify(&bad_snapshot))).expect("an INVALID result");
        assert_eq!(result.status, Status::Invalid);
    }
    // `replace(topology, schedule=...)` raising for an `init=False` field is Python's dataclass
    // machinery: Rust has no `replace`, `ProjectCompletionTopology::new` derives `schedule`, and a
    // forged one is refused by `validate` above (the third corruption).
}
