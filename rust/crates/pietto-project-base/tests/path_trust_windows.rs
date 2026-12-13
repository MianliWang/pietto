//! `path_trust` on Windows paths std's file type misreads (lane winparity: w84 TRUST-4, R-7,
//! TRUST-7, paths-5, paths-6): a junction is a link to the trusted walk (Python's
//! `_lstat_state` name-surrogate rule) but a directory to `os.lstat`, and a device has no
//! identity.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::process::Command;

use pietto_project_base::_project::path_trust::{
    _lstat_state, _stat_state, PathTrustError, S_IFDIR, S_IFLNK, stat_file_type,
};

#[test]
fn a_junction_is_a_link_to_the_trusted_walk_and_a_directory_to_os_lstat() {
    let base = std::env::temp_dir().join(format!("pietto-trust-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("d")).unwrap();
    let made = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(base.join("j"))
        .arg(base.join("d"))
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let junction = base.join("j");
    assert_eq!(_lstat_state(&junction).unwrap().file_type, S_IFLNK);
    assert_eq!(stat_file_type(&junction, false).unwrap(), S_IFDIR);
    assert_eq!(
        _stat_state(&junction).unwrap().physical_identity,
        _stat_state(&base.join("d")).unwrap().physical_identity
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_device_has_no_identity() {
    let nul = Path::new("NUL");
    assert!(matches!(
        _stat_state(nul),
        Err(PathTrustError::IdentityUnavailable)
    ));
    assert!(matches!(
        _lstat_state(nul),
        Err(PathTrustError::IdentityUnavailable)
    ));
    assert_eq!(stat_file_type(nul, true).unwrap(), 0o020_000);
}
