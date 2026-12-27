//! `project emit-sql`'s output checks on Windows paths std's file type misreads (lane winparity:
//! w84 paths-5 (c) and (d), paths-6): CPython's `os.lstat` reports a junction as a directory and
//! `NUL` as a character device, so neither is a symbolic link and neither is a regular file.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use pietto_argparse::Version;
use pietto_emit::_project::project_sql_emission_cli::{
    _validate_batch_output, _validate_output, BATCH_PLATFORM,
};
use pietto_emit::_project::project_sql_emission_contract::InputError;

fn message(error: Option<Arc<InputError>>) -> Option<(String, String)> {
    error.map(|error| {
        (
            error.kind.clone(),
            error.message.as_str().unwrap().to_owned(),
        )
    })
}

fn refused(message: &str) -> Option<(String, String)> {
    Some(("output_path".to_owned(), message.to_owned()))
}

#[test]
fn a_junction_is_a_directory_and_nul_a_device() {
    let base = std::env::temp_dir().join(format!("pietto-emit-out-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("d")).unwrap();
    let made = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(base.join("j"))
        .arg(base.join("d"))
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    std::os::windows::fs::symlink_dir(base.join("d"), base.join("ld")).unwrap();
    let python = Version(3, 13, 13);
    for directory in ["d", "j"] {
        let output = base.join(directory);
        assert_eq!(
            message(_validate_output(&output)),
            refused("Output path must be a regular file."),
            "{directory}"
        );
        assert_eq!(
            message(_validate_batch_output(&output, python, BATCH_PLATFORM)),
            refused("Output directory must not already exist."),
            "{directory}"
        );
    }
    let link = base.join("ld");
    assert_eq!(
        message(_validate_output(&link)),
        refused("Output path must not be a symbolic link.")
    );
    assert_eq!(
        message(_validate_batch_output(&link, python, BATCH_PLATFORM)),
        refused("Output directory must not be a symbolic link.")
    );
    assert_eq!(
        message(_validate_output(Path::new("NUL"))),
        refused("Output path must be a regular file.")
    );
    let _ = fs::remove_dir_all(&base);
}
