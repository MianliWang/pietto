//! `tests/test_execution_api_retirement.py` (base `c32efdd`): public retirement's argument
//! refusals come before the workspace opens.

use pietto_execution::execution::_retirement::retire_generation;
use pietto_execution::py::Value;

use super::{
    forge, int, not_opened, op, reaches_workspace, reference, refusal, s, supported, unstarted,
};

/// tests/test_execution_api_retirement.py::test_retirement_refuses_invalid_input_before_workspace_open
#[test]
fn test_retirement_refuses_invalid_input_before_workspace_open() {
    let valid = [
        ("job", s(&format!("job-{}", "1".repeat(32)))),
        ("generation", s(&format!("gen-{}", "2".repeat(32)))),
        ("operation", s(&format!("op-{}", "3".repeat(32)))),
    ];
    let call = |changes: &[(&str, Value)]| {
        let argument = |name: &str| {
            (changes.iter().chain(&valid))
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.clone())
                .expect(name)
        };
        retire_generation(
            &not_opened('0'),
            &argument("job"),
            &argument("generation"),
            &argument("operation"),
            supported(),
        )
    };
    reaches_workspace(call(&[]));
    for (changes, code, detail) in [
        (
            vec![("job", Value::None)],
            "PIE-R1001",
            "PUBLIC_JOB_REQUIRED",
        ),
        (
            vec![("generation", Value::None)],
            "PIE-R1001",
            "PUBLIC_GENERATION_REQUIRED",
        ),
        (
            vec![("operation", Value::None)],
            "PIE-R1001",
            "PUBLIC_OPERATION_REQUIRED",
        ),
        (vec![("job", int(1))], "PIE-R1002", "PUBLIC_JOB_TYPE"),
        (
            vec![("generation", s("gen-invalid"))],
            "PIE-R1002",
            "PUBLIC_GENERATION_TYPE",
        ),
        (
            vec![("operation", s("op-invalid"))],
            "PIE-R1002",
            "PUBLIC_OPERATION_TYPE",
        ),
    ] {
        assert_eq!(
            refusal(call(&changes)),
            (code.to_owned(), detail.to_owned()),
            "{changes:?}"
        );
    }
}

/// tests/test_execution_api_retirement.py::test_incompatible_job_refuses_before_opening_a_runtime
///
/// Python forbids `runtime.open_runtime`; here (ruling Q2(a)) no runtime owner row exists after
/// the refusal, while the same retirement of the intact job does open the runtime.
#[test]
fn test_incompatible_job_refuses_before_opening_a_runtime() {
    for tampered in [false, true] {
        let Some(case) = unstarted("retire-incompatible") else {
            return;
        };
        let connection = case.workspace.r#use().expect("use");
        if tampered {
            connection
                .execute(
                    "UPDATE job SET compatibility = ? WHERE identity = ?",
                    ["[]", case.job.as_str()],
                )
                .expect("write");
        }
        let result = retire_generation(
            &reference(&case.workspace),
            &s(&case.job),
            &s(&case.generation),
            &op(),
            forge::supported(),
        );
        let owners: i64 = connection
            .query_row("SELECT count(*) FROM runtime_owner", [], |r| r.get(0))
            .expect("runtime_owner");
        drop(connection);
        if tampered {
            assert_eq!(
                refusal(result),
                ("PIE-R1009".to_owned(), "JOB_COMPATIBILITY".to_owned())
            );
            assert_eq!(owners, 0, "incompatible retirement opened runtime");
        } else {
            assert!(owners >= 1, "{result:?}");
        }
        case.workspace.close().expect("workspace.close");
    }
}
