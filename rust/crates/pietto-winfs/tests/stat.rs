//! `stat` and `fstat` as CPython 3.13.13's `os.stat`, `os.lstat` and `os.fstat` on Windows
//! (lane winparity: w84 TRUST-4, R-7, TRUST-7, paths-5, paths-6). The fixed cases need no
//! Python; `every_field_equals_cpython` compares each field with the interpreter that
//! `PIETTO_WINFS_PYTHON` names (ignored without it; the Windows rehearsal sets it).

#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use pietto_winfs::{
    IO_REPARSE_TAG_SYMLINK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFREG, Stat, fstat, stat,
};

/// `stat.IO_REPARSE_TAG_MOUNT_POINT`: a junction's tag.
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;

/// A fresh directory: the file `f` and its hard link `hard`, the directory `d` holding the file
/// `g`, the junction `j` to `d`, and the symbolic links `ls` (to `f`) and `ld` (to `d`).
fn tree(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("pietto-winfs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("d")).unwrap();
    fs::write(base.join("f"), b"bytes").unwrap();
    fs::write(base.join("d").join("g"), b"").unwrap();
    fs::hard_link(base.join("f"), base.join("hard")).unwrap();
    let made = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(base.join("j"))
        .arg(base.join("d"))
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    std::os::windows::fs::symlink_file(base.join("f"), base.join("ls")).unwrap();
    std::os::windows::fs::symlink_dir(base.join("d"), base.join("ld")).unwrap();
    base
}

#[test]
fn a_junction_is_a_directory_and_only_a_symbolic_link_is_a_link() {
    let base = tree("kinds");
    let lstat = |name: &str| stat(&base.join(name), false).unwrap();
    let followed = |name: &str| stat(&base.join(name), true).unwrap();
    assert_eq!(lstat("f").file_type, S_IFREG);
    assert_eq!(lstat("d").file_type, S_IFDIR);
    let junction = lstat("j");
    assert_eq!(
        (junction.file_type, junction.st_reparse_tag),
        (S_IFDIR, IO_REPARSE_TAG_MOUNT_POINT)
    );
    let link = lstat("ls");
    assert_eq!(
        (link.file_type, link.st_reparse_tag),
        (S_IFLNK, IO_REPARSE_TAG_SYMLINK)
    );
    assert_eq!(lstat("ld").file_type, S_IFLNK);
    assert_eq!(followed("j"), followed("d"));
    assert_eq!(followed("ls"), followed("f"));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn the_identity_is_the_file_id_that_hard_links_share() {
    let base = tree("identity");
    let file = stat(&base.join("f"), true).unwrap();
    assert_ne!((file.st_dev, file.st_ino), (0, 0));
    assert_eq!(file.st_nlink, 2);
    assert_eq!(stat(&base.join("hard"), true).unwrap(), file);
    assert_eq!(
        fstat(&fs::File::open(base.join("f")).unwrap()).unwrap(),
        file
    );
    let other = stat(&base.join("d").join("g"), true).unwrap();
    assert_ne!(other.st_ino, file.st_ino);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_device_and_a_pipe_have_only_their_type() {
    let device = Stat {
        file_type: S_IFCHR,
        ..Stat::default()
    };
    assert_eq!(stat(Path::new("NUL"), true).unwrap(), device);
    assert_eq!(stat(Path::new("NUL"), false).unwrap(), device);
    let null = fs::OpenOptions::new().write(true).open("NUL").unwrap();
    assert_eq!(fstat(&null).unwrap(), device);
    let mut child = Command::new("cmd")
        .args(["/C", "echo", "x"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pipe = fs::File::from(std::os::windows::io::OwnedHandle::from(
        child.stdout.take().unwrap(),
    ));
    let piped = fstat(&pipe).unwrap();
    assert_eq!((piped.file_type, piped.st_ino), (S_IFIFO, 0));
    drop(pipe);
    child.wait().unwrap();
}

/// One line per case, as the Python side prints it.
fn line(result: std::io::Result<Stat>) -> String {
    match result {
        Ok(s) => format!(
            "ok {} {} {} {} {} {} {} {}",
            s.file_type,
            s.st_dev,
            s.st_ino,
            s.st_nlink,
            s.st_size,
            s.st_mtime_ns,
            s.st_file_attributes,
            s.st_reparse_tag
        ),
        Err(error) => format!("err {:?}", error.raw_os_error()),
    }
}

const ORACLE: &str = r#"
import os, stat, sys
for arg in sys.argv[1:]:
    kind, path = arg[0], arg[1:]
    try:
        if kind == "d":
            fd = os.open(path, os.O_RDONLY)
            try:
                s = os.fstat(fd)
            finally:
                os.close(fd)
        else:
            s = os.stat(path, follow_symlinks=kind == "1")
    except OSError as e:
        print("err", "None" if e.winerror is None else "Some(%d)" % e.winerror)
    else:
        print("ok", stat.S_IFMT(s.st_mode), s.st_dev, s.st_ino, s.st_nlink, s.st_size,
              s.st_mtime_ns, s.st_file_attributes, s.st_reparse_tag)
"#;

#[test]
#[ignore = "needs PIETTO_WINFS_PYTHON, a CPython 3.13 (the Windows rehearsal sets it)"]
fn every_field_equals_cpython() {
    let python = std::env::var_os("PIETTO_WINFS_PYTHON").expect("PIETTO_WINFS_PYTHON");
    let base = tree("oracle");
    let mut paths: Vec<PathBuf> = [
        "f",
        "hard",
        "d",
        "d\\g",
        "j",
        "j\\g",
        "ls",
        "ld",
        "ld\\g",
        "missing",
        "d\\missing\\x",
        "d\\",
    ]
    .iter()
    .map(|name| base.join(name))
    .collect();
    paths.push(PathBuf::from("NUL"));
    let mut arguments = Vec::new();
    let mut ours = Vec::new();
    for path in &paths {
        for follow in [true, false] {
            arguments.push(format!("{}{}", u8::from(follow), path.display()));
            ours.push(line(stat(path, follow)));
        }
    }
    for name in ["f", "hard", "d\\g"] {
        let path = base.join(name);
        arguments.push(format!("d{}", path.display()));
        ours.push(line(fs::File::open(&path).and_then(|file| fstat(&file))));
    }
    let done = Command::new(python)
        .args(["-I", "-c", ORACLE])
        .args(&arguments)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
    let theirs = String::from_utf8(done.stdout).unwrap();
    let theirs: Vec<&str> = theirs.lines().collect();
    for ((argument, ours), theirs) in arguments.iter().zip(&ours).zip(&theirs) {
        assert_eq!(ours, theirs, "{argument}");
    }
    assert_eq!(ours.len(), theirs.len());
    let _ = fs::remove_dir_all(&base);
}
