//! The `pietto` binary on Windows paths std's file type misreads (lane winparity: w84 paths-5
//! (a) and (b), paths-6). CPython's `os.lstat` reports a junction as a directory, so
//! `emit-sql --output J` and `fmt --write J` answer as they do for the directory itself; and
//! `os.stat("NUL")` is a character device, so `--output NUL` is not a regular file.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::process::Command;

/// `(exit code, stdout, stderr)` of `pietto ARGS` run in `dir`.
fn run(dir: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let done = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    (
        done.status.code(),
        String::from_utf8_lossy(&done.stdout).into_owned(),
        String::from_utf8_lossy(&done.stderr).into_owned(),
    )
}

#[test]
fn a_junction_answers_as_its_directory_and_nul_is_no_regular_file() {
    let base = std::env::temp_dir().join(format!("pietto-cli-paths-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("dd")).unwrap();
    fs::write(base.join("main.pietto"), "type UserId = UUID\n").unwrap();
    let made = Command::new("cmd")
        .args(["/C", "mklink", "/J", "jj", "dd"])
        .current_dir(&base)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let emit = |output: &str| {
        run(
            &base,
            &[
                "emit-sql",
                "--dialect",
                "postgres",
                "main.pietto",
                "--output",
                output,
            ],
        )
    };
    let fmt = |source: &str| run(&base, &["fmt", "--write", source]);
    for (directory, junction) in [(emit("dd"), emit("jj")), (fmt("dd"), fmt("jj"))] {
        assert!(!junction.2.contains("symbolic link"), "{junction:?}");
        let renamed = (
            junction.0,
            junction.1.replace("jj", "dd"),
            junction.2.replace("jj", "dd"),
        );
        assert_eq!(renamed, directory);
    }
    let (code, _, stderr) = emit("NUL");
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("output path must be a regular file"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(&base);
}
