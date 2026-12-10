//! `tests/test_cli_output_security.py` (base `c32efdd`).

use super::{SQL, diagnostic, fault_replace, run, s, scratch, stand_in_sql, tmp_files, write};

const SOURCE: &str = "shape User:\n    email: Text\nsource users: User = postgres.table(\"users\")\n\
                      table user_emails:\n    from users\n    select:\n        email\n";

/// `_emit(path, output)`.
fn emit(path: &str, output: &str) -> super::Run {
    run(&[
        "emit-sql",
        path,
        "--dialect",
        "postgres",
        "--output",
        output,
    ])
}

/// tests/test_cli_output_security.py::test_atomic_replace_failure_preserves_existing_output_and_cleans_temp
#[test]
fn test_atomic_replace_failure_preserves_existing_output_and_cleans_temp() {
    let dir = scratch();
    let path = write(&dir, "input.pietto", SOURCE);
    let output = write(&dir, "output.sql", "original SQL\n");
    fault_replace(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        "replacement denied",
    ));
    let result = emit(s(&path), s(&output));
    assert_eq!(result.code, 2, "{result:?}");
    assert_eq!(result.out, "");
    assert_eq!(
        result.err,
        format!("{}: error: Permission denied\n", s(&output))
    );
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "original SQL\n");
    assert!(tmp_files(&dir).is_empty());
}

/// tests/test_cli_output_security.py::test_replace_error_omits_os_text_and_temporary_path
#[cfg(unix)] // a raw code is a Windows error code there
#[test]
fn test_replace_error_omits_os_text_and_temporary_path() {
    let dir = scratch();
    let path = write(&dir, "input.pietto", SOURCE);
    let output = write(&dir, "output.sql", "original SQL\n");
    fault_replace(std::io::Error::from_raw_os_error(13));
    let result = emit(s(&path), s(&output));
    assert_eq!(result.code, 2, "{result:?}");
    assert_eq!(result.out, "");
    assert_eq!(
        result.err,
        format!("{}: error: Permission denied (errno 13)\n", s(&output))
    );
    assert!(!result.err.contains(".tmp"));
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "original SQL\n");
}

/// tests/test_cli_output_security.py::test_write_error_reason_is_fixed_english_text_for_errno
#[cfg(unix)] // a raw code is a Windows error code there
#[test]
fn test_write_error_reason_is_fixed_english_text_for_errno() {
    for (error_number, reason) in [
        (pyvalue::oserror::codes::ENOSPC, "No space left on device"),
        (pyvalue::oserror::codes::EROFS, "Read-only file system"),
        (pyvalue::oserror::codes::EIO, "Operating system error"),
    ] {
        let dir = scratch();
        let path = write(&dir, "input.pietto", SOURCE);
        let output = dir.join("output.sql");
        fault_replace(std::io::Error::from_raw_os_error(error_number));
        let result = emit(s(&path), s(&output));
        assert_eq!(result.code, 2, "{result:?}");
        assert_eq!(result.out, "");
        assert_eq!(
            result.err,
            format!("{}: error: {reason} (errno {error_number})\n", s(&output))
        );
    }
}

/// tests/test_cli_output_security.py::test_backend_error_does_not_truncate_existing_output
#[test]
fn test_backend_error_does_not_truncate_existing_output() {
    let dir = scratch();
    let path = write(&dir, "input.pietto", SOURCE);
    let output = write(&dir, "output.sql", "original SQL\n");
    stand_in_sql(
        vec![],
        vec![diagnostic(
            Some(s(&path)),
            "PIE-B1000",
            "unsupported backend case",
        )],
    );
    let result = emit(s(&path), s(&output));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(result.err.contains("PIE-B1000 error:"), "{result:?}");
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "original SQL\n");
    assert_eq!(result.stages, SQL);
}
