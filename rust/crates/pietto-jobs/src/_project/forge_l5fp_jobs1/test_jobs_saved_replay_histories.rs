//! `tests/test_jobs_saved_replay_histories.py` (base `c32efdd`): S13 process histories, real
//! SIGKILL cursor cuts and contention. Children open their own workspace, claim their own
//! publisher and take their own fresh acceptance; no live handle crosses a process boundary.
//! The commit cuts are the test-only `cut` hooks around `commit` (Python's child replaces
//! `w.commit` with `stop_before`/`stop_after`); the others are barriers at named steps.

use std::sync::Arc;

use super::children::{self, Config};
use super::forge::{self, verify_store};
use super::{Accept, drain, s13_accept, s13_capture, s13_store};
use crate::_project::project_job_replay as r;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

const STOP_BEFORE: &str = "K5_inserted_before_commit";
const STOP_AFTER: &str = "K6_committed_before_reply";

/// Arm the next commit of this process: `w.commit = stop_before` or `stop_after`.
fn arm(point: &str) {
    *w::cut::ARMED.lock().expect("cut") = Some(point.to_owned());
}

/// The child's `attach()`: its own workspace, publisher and fresh acceptance.
fn attach(
    config: &Config,
) -> (
    Arc<w::Workspace>,
    Arc<s::Publisher>,
    Arc<r::SavedReadAcceptance>,
) {
    let workspace = forge::open_workspace(&config["workspace"], &config["identity"]).expect("open");
    let publisher = s::claim_publisher(&workspace, &config["job"], &forge::op()).expect("claim");
    let acceptance = s13_accept(
        &workspace,
        &config["job"],
        &config["generation"],
        Accept {
            checkpoint: Some(config["checkpoint"].clone()),
            consumer: Some(config["consumer"].clone()),
            scope: Some(if config["scope"] == "complete_capture" {
                "complete_capture"
            } else {
                "committed_prefix"
            }),
            extent: Some(config["extent"].parse().expect("extent")),
        },
    )
    .expect("accept_saved_read");
    (workspace, publisher, acceptance)
}

/// The Python `CUT`, `RESUME` and `HOLDER` programs.
pub(super) fn program(name: &str, config: &Config) {
    let (workspace, publisher, acceptance) = attach(config);
    let new = forge::op;
    match name {
        "CUT" => {
            let cut = config["cut"].as_str();
            if cut.starts_with("C1") {
                arm(if cut == "C1a_register_before_commit" {
                    STOP_BEFORE
                } else {
                    STOP_AFTER
                });
                let _ = r::register_consumer(&publisher, &acceptance, &config["operation"], None);
                unreachable!("the armed commit holds");
            }
            r::register_consumer(&publisher, &acceptance, &new(), None).expect("register");
            let replay = r::open_replay(&publisher, &acceptance, &new()).expect("open_replay");
            if cut == "C2_session_without_offer" {
                children::barrier("cut");
                children::hold();
            }
            if cut == "C3_issued_before_seen" {
                arm(STOP_AFTER);
            }
            let issue = if [
                "C3_issued_before_seen",
                "C4_handed_off_before_ack",
                "C7_acknowledged_before_end",
            ]
            .contains(&cut)
            {
                config["operation"].clone()
            } else {
                new()
            };
            let item = match replay.next(2, &issue).expect("next") {
                crate::py::DeliveryOrSavedScopeEnd::Delivery(item) => item,
                crate::py::DeliveryOrSavedScopeEnd::SavedScopeEnd(_) => panic!("not a delivery"),
            };
            if cut == "C4_handed_off_before_ack" {
                children::barrier("cut");
                children::hold();
            }
            if cut == "C7_acknowledged_before_end" {
                replay.acknowledge(&item, &new()).expect("acknowledge");
                let second = super::issue(&replay, 2);
                replay.acknowledge(&second, &new()).expect("acknowledge");
                children::barrier("cut");
                children::hold();
            }
            arm(if cut == "C5_ack_before_commit" {
                STOP_BEFORE
            } else {
                STOP_AFTER
            });
            let _ = replay.acknowledge(&item, &config["operation"]);
            unreachable!("the armed commit holds");
        }
        "RESUME" => {
            let replay = r::open_replay(&publisher, &acceptance, &new()).expect("open_replay");
            let start = replay.position();
            let (extents, _end) = drain(&replay, config["rows"].parse().expect("rows"));
            replay.close();
            publisher.close().expect("close");
            workspace.close().expect("close");
            children::emit(&format!("{start} {extents:?}"));
        }
        "HOLDER" => {
            let replay = r::open_replay(&publisher, &acceptance, &new()).expect("open_replay");
            let _item = replay.next(2, &new()).expect("next");
            children::barrier("holding");
            children::hold();
        }
        other => panic!("unknown forge child {other}"),
    }
}

/// `saved(tmp_path, built, sizes, register=register)`: the parent's capture (and
/// registration) and the children's config; the parent's handles are closed.
fn saved(sizes: &[i64], register: bool) -> (forge::Store, Config) {
    let st = s13_store("s13-process");
    s13_capture(&st, sizes, None, true);
    let acceptance = s13_accept(&st.workspace, &st.job, &st.generation, Accept::default())
        .expect("accept_saved_read");
    if register {
        r::register_consumer(&st.publisher, &acceptance, &forge::op(), None).expect("register");
    }
    let config = Config::from([
        ("workspace".to_owned(), st.workspace.root.clone()),
        ("identity".to_owned(), st.workspace.identity.clone()),
        ("job".to_owned(), st.job.clone()),
        ("generation".to_owned(), st.generation.clone()),
        ("consumer".to_owned(), acceptance.consumer.clone()),
        ("checkpoint".to_owned(), acceptance.checkpoint.clone()),
        ("extent".to_owned(), acceptance.extent.to_string()),
        ("scope".to_owned(), acceptance.scope.clone()),
    ]);
    st.publisher.close().expect("close");
    st.workspace.close().expect("close");
    (st, config)
}

fn reopen(config: &Config) -> Arc<w::Workspace> {
    forge::open_workspace(&config["workspace"], &config["identity"]).expect("open_workspace")
}

/// `resumed(workspace, config, compiled, register=register)`: a fresh acceptance and
/// publisher in this process, drained to the end.
fn resumed(
    workspace: &Arc<w::Workspace>,
    config: &Config,
    register: bool,
) -> (i64, Vec<(i64, i64)>, Arc<r::SavedScopeEnd>) {
    let publisher = s::claim_publisher(workspace, &config["job"], &forge::op()).expect("claim");
    let acceptance = s13_accept(
        workspace,
        &config["job"],
        &config["generation"],
        Accept {
            consumer: Some(config["consumer"].clone()),
            ..Accept::default()
        },
    )
    .expect("accept_saved_read");
    if register {
        r::register_consumer(&publisher, &acceptance, &forge::op(), None).expect("register");
    }
    let replay = r::open_replay(&publisher, &acceptance, &forge::op()).expect("open_replay");
    let start = replay.position();
    let (extents, end) = drain(&replay, 2);
    replay.close();
    publisher.close().expect("close");
    (start, extents, end)
}

/// `[i[2:] for i in state.issued]`.
fn issued(state: &r::ConsumerState) -> Vec<(i64, i64, bool)> {
    (state.issued.iter())
        .map(|(_, _, start, stop, acknowledged)| (*start, *stop, *acknowledged))
        .collect()
}

/// tests/test_jobs_saved_replay_histories.py::test_sigkill_cursor_cuts_recover_the_durable_position
#[test]
fn test_sigkill_cursor_cuts_recover_the_durable_position() {
    for cut in [
        "C1a_register_before_commit",
        "C1b_register_before_reply",
        "C2_session_without_offer",
        "C3_issued_before_seen",
        "C4_handed_off_before_ack",
        "C5_ack_before_commit",
        "C6_ack_before_reply",
        "C7_acknowledged_before_end",
    ] {
        let (_st, mut config) = saved(&[2, 2], false);
        let operation = forge::op();
        config.insert("cut".to_owned(), cut.to_owned());
        config.insert("operation".to_owned(), operation.clone());
        let process = children::child("CUT", &config, &forge::scratch("s13-cut"));
        children::until(&process, "cut");
        assert_eq!(children::kill(process), Some(9), "{cut}");
        let workspace = reopen(&config);
        let found = s::query_operation(&workspace, &operation, None, None).expect("query");
        if cut == "C1a_register_before_commit" {
            assert!(found.is_none());
            forge::raises_store(
                r::consumer_state(&workspace, &config["consumer"]),
                "CONSUMER_UNKNOWN",
            );
            assert_eq!(verify_store(&workspace).expect("verify")["retentions"], 0);
            let (start, extents, end) = resumed(&workspace, &config, true);
            assert_eq!(
                (start, extents, end.acknowledged),
                (0, vec![(0, 2), (2, 4)], 4)
            );
            workspace.close().expect("close");
            continue;
        }
        let state = r::consumer_state(&workspace, &config["consumer"]).expect("state");
        let (kind, position, sessions, expected_issued): (Option<&str>, i64, usize, &[_]) =
            match cut {
                "C1b_register_before_reply" => (Some("register_consumer"), 0, 0, &[]),
                "C2_session_without_offer" => (None, 0, 1, &[]),
                "C3_issued_before_seen" => (Some("issue_delivery"), 0, 1, &[(0, 2, false)]),
                "C4_handed_off_before_ack" => (Some("issue_delivery"), 0, 1, &[(0, 2, false)]),
                "C5_ack_before_commit" => (None, 0, 1, &[(0, 2, false)]),
                "C6_ack_before_reply" => (Some("acknowledge_delivery"), 2, 1, &[(0, 2, true)]),
                _ => (Some("issue_delivery"), 4, 1, &[(0, 2, true), (2, 4, true)]),
            };
        assert_eq!(found.as_ref().map(|f| f.kind.as_str()), kind, "{cut}");
        assert_eq!(
            (state.position, state.sessions.len()),
            (position, sessions),
            "{cut}"
        );
        assert_eq!(issued(&state), expected_issued, "{cut}");
        verify_store(&workspace).expect("verify");
        // The dead publisher's lock is gone; a fresh process-local acceptance resumes.
        let (start, extents, end) = resumed(&workspace, &config, false);
        assert_eq!(start, state.position, "{cut}");
        assert_eq!((end.acknowledged, end.verified), (4, (start, 4)), "{cut}");
        let expected: Vec<_> = (start..4).step_by(2).map(|p| (p, p + 2)).collect();
        assert_eq!(extents, expected, "{cut}");
        let after = r::consumer_state(&workspace, &config["consumer"]).expect("state");
        assert_eq!(after.acknowledged, [(0, 2), (2, 4)], "{cut}");
        assert_eq!(after.sessions.len(), state.sessions.len() + 1, "{cut}");
        verify_store(&workspace).expect("verify");
        workspace.close().expect("close");
    }
}

/// tests/test_jobs_saved_replay_histories.py::test_a_live_holder_excludes_other_processes_until_it_dies
#[test]
fn test_a_live_holder_excludes_other_processes_until_it_dies() {
    let (_st, config) = saved(&[2, 2], true);
    let dir = forge::scratch("s13-holder");
    let holder = children::child("HOLDER", &config, &dir);
    children::until(&holder, "holding");
    let workspace = reopen(&config);
    forge::raises_store(
        s::claim_publisher(&workspace, &config["job"], &forge::op()),
        "PUBLISHER_BUSY",
    );
    // Observations stay available to other processes meanwhile.
    let state = r::consumer_state(&workspace, &config["consumer"]).expect("state");
    assert_eq!(issued(&state), [(0, 2, false)]);
    workspace.close().expect("close");
    assert_eq!(children::kill(holder), Some(9));
    let mut resume = config.clone();
    resume.insert("rows".to_owned(), "2".to_owned());
    let after = children::finish(children::child("RESUME", &resume, &dir));
    assert_eq!(after, "0 [(0, 2), (2, 4)]");
    let workspace = reopen(&config);
    let state = r::consumer_state(&workspace, &config["consumer"]).expect("state");
    let ordinals: Vec<_> = state.sessions.iter().map(|session| session.1).collect();
    assert_eq!(ordinals, [1, 2]);
    assert_eq!(issued(&state), [(0, 2, false), (0, 2, true), (2, 4, true)]);
    verify_store(&workspace).expect("verify");
    workspace.close().expect("close");
}
