//! Differential test of `_output_file` against `tools/clitext/output_file_dump.py`
//! (`CLITEXT_OUTPUT_FILE_DUMP` or `tests/fixtures/output_file.json`): the same scenarios,
//! built afresh, give the same answers and replacement modes. The fixture came from a Linux
//! host with umask 022 on ext4 and a full id map; a missing dump fails the test.
#![cfg(target_os = "linux")]

use std::os::fd::AsFd;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use pietto_cli_text::_output_file::{
    _overflow_id, is_owned_by_another_user, is_read_only, open_replacement,
};
use pietto_ir::oracle_codec::{get, list, parse, s, s_ref};
use pyvalue::json::Value;

const MODES: [u32; 15] = [
    0o600, 0o640, 0o644, 0o664, 0o666, 0o700, 0o750, 0o755, 0o777, 0o400, 0o444, 0o4755, 0o2750,
    0o1777, 0o000,
];

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn build(base: &Path, name: &str) -> PathBuf {
    std::fs::create_dir(base).unwrap();
    let output = base.join("out.sql");
    let (kind, mode) = name.split_once('-').unwrap_or((name, "0"));
    let mode = u32::from_str_radix(mode, 8).unwrap_or(0);
    match kind {
        "file" => {
            std::fs::write(&output, b"old").unwrap();
            chmod(&output, mode);
        }
        "fifo" => {
            rustix::fs::mknodat(
                rustix::fs::CWD,
                &output,
                rustix::fs::FileType::Fifo,
                rustix::fs::Mode::empty(),
                0,
            )
            .unwrap();
            chmod(&output, mode);
        }
        "link" => {
            std::fs::write(base.join("target.sql"), b"old").unwrap();
            chmod(&base.join("target.sql"), 0o640);
            symlink("target.sql", &output).unwrap();
        }
        "dangling" => symlink("missing.sql", &output).unwrap(),
        "directory" => {
            std::fs::create_dir(&output).unwrap();
            chmod(&output, 0o755);
        }
        "notdir" => {
            std::fs::write(base.join("file"), b"x").unwrap();
            return base.join("file").join("out.sql");
        }
        _ => assert_eq!(name, "absent"),
    }
    output
}

fn outcome(value: std::io::Result<String>) -> String {
    value.unwrap_or_else(|error| format!("errno {}", error.raw_os_error().unwrap_or(-1)))
}

fn expected(value: &Value) -> String {
    match value {
        Value::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
        _ => s(value),
    }
}

#[test]
fn output_file_matches_the_oracle() {
    let dump = std::env::var_os("CLITEXT_OUTPUT_FILE_DUMP").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/output_file.json"),
        PathBuf::from,
    );
    let document = parse(&std::fs::read_to_string(dump).unwrap());
    let overflow = |key: &str| match get(&document, key) {
        Value::Null => None,
        value => Some(pietto_ir::oracle_codec::int(value)),
    };
    assert_eq!(_overflow_id("uid"), overflow("uid"));
    assert_eq!(_overflow_id("gid"), overflow("gid"));
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("clitext-of-rs-{}", std::process::id()));
    std::fs::create_dir(&scratch).unwrap();
    let mut mismatches = Vec::new();
    let records = list(get(&document, "records"), Clone::clone);
    assert_eq!(records.len(), 2 * (1 + MODES.len() + 4 + 4));
    for record in &records {
        let (name, form) = (s_ref(get(record, "name")), s_ref(get(record, "form")));
        let output = build(&scratch.join(format!("{name}-{form}")), name);
        let directory =
            (form == "dir_fd").then(|| std::fs::File::open(output.parent().unwrap()).unwrap());
        let dir_fd = directory.as_ref().map(AsFd::as_fd);
        let flag = |answer: std::io::Result<bool>| {
            outcome(answer.map(|flag| if flag { "True" } else { "False" }.to_owned()))
        };
        let actual = [
            flag(is_read_only(&output, dir_fd)),
            flag(is_owned_by_another_user(&output, dir_fd)),
            outcome(
                open_replacement(&output, dir_fd).and_then(|(_file, temporary)| {
                    let base = output.parent().unwrap();
                    let path = if dir_fd.is_some() {
                        base.join(&temporary)
                    } else {
                        temporary
                    };
                    Ok(format!(
                        "{:o}",
                        std::fs::metadata(path)?.permissions().mode() & 0o7777
                    ))
                }),
            ),
        ];
        let wanted =
            ["read_only", "other_user", "replacement"].map(|key| expected(get(record, key)));
        if actual != wanted {
            mismatches.push(format!("{name} {form}: oracle {wanted:?}, rust {actual:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    eprintln!(
        "output_file: {} scenarios, {} mismatches",
        records.len(),
        mismatches.len()
    );
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}
