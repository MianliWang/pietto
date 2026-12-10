//! `tests/test_jobs_capture_histories.py` (base `c32efdd`): S12 process histories. SIGKILL
//! cuts are real process deaths at named protocol steps (the test-only `cut` hooks stand in
//! for the Python child's replaced `_write_all`, `_sync`, `_link`, `write` and `commit`); they
//! are not power-loss certificates.

use super::children::{self, Config};
use super::forge::{self, int, verify_store};
use super::staged;
use crate::_project::project_job_capture as c;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// The Python `CUT` program: one published chunk, `prior`, arm the cut, then stage and
/// publish the second chunk under the parent's operation; K7 announces `cut` after the reply.
pub(super) fn cut_child(config: &Config) {
    let (_workspace, _publisher, session) = children::attach(config);
    let first = staged(&session, 2);
    session.publish(&first, &forge::op()).expect("publish");
    children::barrier("prior");
    let cut = &config["cut"];
    if cut != "K7_reply_delivered" {
        *w::cut::ARMED.lock().expect("cut") = Some(cut.clone());
    }
    let pending = staged(&session, 2);
    session
        .publish(&pending, &config["operation"])
        .expect("publish");
    children::barrier("cut");
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

/// tests/test_jobs_capture_histories.py::test_sigkill_cuts_preserve_every_acknowledged_checkpoint
#[test]
fn test_sigkill_cuts_preserve_every_acknowledged_checkpoint() {
    for cut in [
        "K1_partial_write",
        "K2_complete_before_file_fsync",
        "K3_file_fsync_before_link",
        "K4_durable_orphan_before_metadata",
        "K5_inserted_before_commit",
        "K6_committed_before_reply",
        "K7_reply_delivered",
    ] {
        let st = forge::small_store("histories-cut");
        st.publisher.close().unwrap();
        st.workspace.close().unwrap();
        let mut config = children::registered(&st);
        let operation = forge::op();
        config.extend([("cut", cut.to_owned()), ("operation", operation.clone())]);
        let pairs: Vec<(&str, &str)> = config.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let dir = forge::scratch("histories-child");
        let process = children::child("capture_cut", &pairs, &dir);
        children::until(&process, "prior");
        children::until(&process, "cut");
        assert_eq!(children::kill(process), Some(9), "{cut}");
        let workspace = forge::open_workspace(&st.workspace.root, &st.workspace.identity).unwrap();
        let snapshot = c::checkpoint_snapshot(&workspace, &st.job, &st.generation, None).unwrap();
        let committed = ["K6_committed_before_reply", "K7_reply_delivered"].contains(&cut);
        let expected: &[(i64, i64)] = if committed {
            &[(0, 2), (2, 4)]
        } else {
            &[(0, 2)]
        };
        assert_eq!(snapshot.committed, expected, "{cut}");
        assert_eq!(snapshot.frontier, if committed { 4 } else { 2 }, "{cut}");
        let files = c::classify_files(&workspace).unwrap();
        let staging = ["K1", "K2", "K3"].iter().any(|k| cut.starts_with(k));
        let orphan = ["K4", "K5"].iter().any(|k| cut.starts_with(k));
        let count = |name: &str| forge::files(&workspace, name).len();
        assert_eq!(count("referenced"), if committed { 2 } else { 1 }, "{cut}");
        assert_eq!(count("staging"), usize::from(staging), "{cut}");
        assert_eq!(count("orphans"), usize::from(orphan), "{cut}");
        assert_eq!((count("missing"), count("foreign")), (0, 0), "{cut}");
        let found = s::query_operation(&workspace, &operation, None, None).unwrap();
        assert_eq!(found.is_some(), committed, "{cut}");
        if let Some(found) = found {
            assert_eq!((int(&found, "frontier"), int(&found, "ordinal")), (4, 2));
        }
        verify_store(&workspace).unwrap();
        // The dead publisher's lock is gone; a later epoch closes its attempt.
        let publisher = s::claim_publisher(&workspace, &st.job, &forge::op()).unwrap();
        s::interrupt_attempt(&publisher, &snapshot.attempt, &forge::op()).unwrap();
        let layers = c::checkpoint_snapshot(&workspace, &st.job, &st.generation, None).unwrap();
        assert_eq!(
            forge::layer(&layers, "attempt_terminal"),
            forge::str_json("INTERRUPTED")
        );
        for name in ["source", "transaction", "delivery"] {
            assert_eq!(
                forge::layer(&layers, name),
                forge::str_json("UNKNOWN"),
                "{name}"
            );
        }
        publisher.close().unwrap();
        // Opening never adopted the stray file and never repaired anything.
        assert_eq!(c::classify_files(&workspace).unwrap(), files, "{cut}");
        verify_store(&workspace).unwrap();
        workspace.close().unwrap();
    }
}
