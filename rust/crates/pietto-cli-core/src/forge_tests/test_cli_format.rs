//! `tests/test_cli_format.py` (base `c32efdd`), lane l5fp-front2.
//!
//! The Python tests wrap `_read_selected_source`, `format_source`, `open_replacement` and
//! `os.replace`; here [`run_at`] runs the same action at the CLI's named points (`cli::at`).
//! The patched `source_format._render` (a result that drops the source) is ported where the
//! renderer is a parameter, `pietto-syntax`'s `source_format::tests`; through the CLI, the size
//! bound is the refusal a real input reaches.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{fault_replace, run, s, scratch};
use crate::cli::{_supports_project_fmt_directory_writes, seam};

const MESSY: &[u8] = b"shape A:\r\n  id: Int   \r\n";
const FORMATTED: &[u8] = b"shape A:\r\n    id: Int\r\n";
const CONFIG: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\", \"sub/*.pietto\"]\n";
const LIMIT: usize = 1_048_576;

/// `_source(tmp_path, data)`.
fn source(dir: &Path, data: &[u8]) -> PathBuf {
    let path = dir.join("a.pietto");
    std::fs::write(&path, data).expect("a source");
    path
}

/// `_project(tmp_path, modules)`.
fn project(dir: &Path, modules: &[(&str, &[u8])]) -> PathBuf {
    let root = dir.join("project");
    std::fs::create_dir_all(root.join("sub")).expect("dirs");
    std::fs::write(
        root.join("pietto.toml"),
        format!("{CONFIG}exclude = [\"skip.pietto\"]\n"),
    )
    .expect("a config");
    for (name, data) in modules {
        std::fs::write(root.join(name), data).expect("a module");
    }
    root
}

/// `_contents(root)`: every file under `root` by its relative path.
fn contents(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, into: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(root, &path, into);
            } else if path.is_file() {
                let relative = path.strip_prefix(root).expect("under the root");
                into.insert(
                    relative.to_str().expect("UTF-8").to_owned(),
                    std::fs::read(&path).expect("a file"),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(root, root, &mut files);
    files
}

/// `list(dir.rglob(".pietto-*.tmp"))` is empty.
fn no_temporaries(dir: &Path) -> bool {
    contents(dir).keys().all(|name| {
        let leaf = name.rsplit('/').next().expect("a leaf");
        !(leaf.starts_with(".pietto-") && leaf.ends_with(".tmp"))
    })
}

/// A source of exactly the size bound whose formatted text is two bytes longer (its one field
/// line is indented again from two spaces to four).
fn at_the_bound() -> Vec<u8> {
    let prefix = b"shape A:\n  id: Int  # ";
    let mut data = prefix.to_vec();
    data.resize(LIMIT - 1, b'x');
    data.push(b'\n');
    assert_eq!(data.len(), LIMIT);
    data
}

/// `cli.main(args)` with `action` at each named point (`cli::at`) and, given `no_directory_writes`,
/// `_supports_directory_relative_open` patched to `False`.
fn run_at(
    args: &[&str],
    no_directory_writes: bool,
    action: impl FnMut(&'static str, &str) -> std::io::Result<()> + 'static,
) -> super::Run {
    seam::AT.set(Some(Box::new(action)));
    seam::NO_DIRECTORY_WRITES.set(no_directory_writes);
    let result = run(args);
    seam::AT.set(None);
    seam::NO_DIRECTORY_WRITES.set(false);
    result
}

/// tests/test_cli_format.py::test_fmt_write_leaves_the_file_whole_when_the_replace_fails
#[test]
fn test_fmt_write_leaves_the_file_whole_when_the_replace_fails() {
    let dir = scratch();
    let path = source(&dir, MESSY);
    // EACCES: a raw code is a Windows error code there (ERROR_ACCESS_DENIED).
    let eacces = if cfg!(windows) { 5 } else { 13 };
    fault_replace(std::io::Error::from_raw_os_error(eacces));
    let result = run(&["fmt", "--write", s(&path)]);
    assert_eq!(result.code, 2, "{result:?}");
    assert_eq!(
        (result.out.as_str(), result.err.as_str()),
        (
            "",
            format!("{}: error: Permission denied (errno 13)\n", s(&path)).as_str()
        )
    );
    assert_eq!(std::fs::read(&path).expect("the source"), MESSY);
    assert_eq!(contents(&dir).into_keys().collect::<Vec<_>>(), ["a.pietto"]);
}

/// tests/test_cli_format.py::test_fmt_fails_closed_when_the_result_would_exceed_the_size_limit
///
/// Python patches the budget to the input's own size; here the input is at the real bound.
#[test]
fn test_fmt_fails_closed_when_the_result_would_exceed_the_size_limit() {
    let data = at_the_bound();
    for mode in [&[][..], &["--check"], &["--write"]] {
        let path = source(&scratch(), &data);
        let mut args = vec!["fmt"];
        args.extend(mode);
        args.push(s(&path));
        let result = run(&args);
        assert_eq!(result.code, 1, "{mode:?} {} {}", result.code, result.err);
        assert_eq!(result.out, "");
        assert_eq!(
            result.err,
            format!(
                "{}: error: the formatted source would exceed the maximum supported size of \
                 1048576 UTF-8 bytes; nothing was printed or written\n",
                s(&path)
            )
        );
        assert!(std::fs::read(&path).expect("the source") == data);
    }
}

/// tests/test_cli_format.py::test_fmt_project_refuses_the_whole_project_when_one_module_cannot_be_formatted
///
/// Python's patched renderer refuses `a` and `c`; here both are at the size bound, the refusal a
/// real input reaches, and `b` is over it.
#[test]
fn test_fmt_project_refuses_the_whole_project_when_one_module_cannot_be_formatted() {
    let bound = at_the_bound();
    let oversize = vec![b'#'; LIMIT + 1];
    for mode in ["--check", "--write"] {
        let root = project(
            &scratch(),
            &[
                ("a.pietto", &bound),
                ("b.pietto", &oversize),
                ("c.pietto", &bound),
            ],
        );
        let before = contents(&root);
        let result = run(&["fmt", mode, "--project", s(&root)]);
        assert_eq!(result.code, 1, "{mode} {}", result.err);
        let refused = ": error: the formatted source would exceed the maximum supported size of \
                       1048576 UTF-8 bytes; nothing was printed or written\n";
        assert_eq!(result.out, "");
        assert_eq!(
            result.err,
            format!(
                "a.pietto{refused}b.pietto:1:1 PIE-P1006 error: Source exceeds the maximum \
                 supported size of 1048576 UTF-8 bytes.\nc.pietto{refused}"
            )
        );
        assert!(contents(&root) == before);
    }
}

/// tests/test_cli_format.py::test_fmt_project_write_refuses_a_module_changed_after_it_was_read
#[test]
fn test_fmt_project_write_refuses_a_module_changed_after_it_was_read() {
    let root = project(&scratch(), &[("a.pietto", MESSY), ("b.pietto", MESSY)]);
    let changed = root.join("b.pietto");
    let result = run_at(
        &["fmt", "--write", "--project", s(&root)],
        false,
        move |point, name| {
            if point == "format" && name == "b.pietto" {
                std::fs::write(&changed, [MESSY, b"# new\n"].concat())?;
            }
            Ok(())
        },
    );
    assert_eq!(result.code, 2, "{result:?}");
    // Each module is replaced whole, in module order, up to the first refusal.
    assert_eq!(
        (result.out.as_str(), result.err.as_str()),
        (
            "",
            "b.pietto: error: source file changed while it was formatted; \
             the source file was not changed\n"
        )
    );
    let files = contents(&root);
    assert_eq!(files["a.pietto"], FORMATTED);
    assert_eq!(files["b.pietto"], [MESSY, b"# new\n"].concat());
}

/// tests/test_cli_format.py::test_fmt_project_directory_replacement_preserves_both_sources
#[cfg(unix)]
#[test]
fn test_fmt_project_directory_replacement_preserves_both_sources() {
    for replacement in ["directory", "symlink", "hardlink"] {
        for when in ["read", "format", "temporary"] {
            for parent in ["sub", "."] {
                let tmp_path = scratch();
                let root = project(&tmp_path, &[("sub/a.pietto", MESSY)]);
                // `root / "."` is `root` (pathlib drops the dot; `rename("root/.")` is EBUSY).
                let target = if parent == "." {
                    root.clone()
                } else {
                    root.join(parent)
                };
                let moved = tmp_path.join("moved");
                let other = tmp_path.join("other");
                let relative = if parent == "sub" {
                    "a.pietto"
                } else {
                    "sub/a.pietto"
                };
                std::fs::create_dir_all(other.join(relative).parent().expect("a parent"))
                    .expect("dirs");
                if replacement == "hardlink" {
                    std::fs::hard_link(target.join(relative), other.join(relative))
                        .expect("a link");
                } else {
                    std::fs::write(other.join(relative), MESSY).expect("a copy");
                }
                let (from, to, aside) = (target.clone(), moved.clone(), other.clone());
                let mut done = false;
                let result = run_at(
                    &["fmt", "--write", "--project", s(&root)],
                    false,
                    move |point, _| {
                        if point != when || done {
                            return Ok(());
                        }
                        done = true;
                        std::fs::rename(&from, &to)?;
                        if replacement == "symlink" {
                            std::os::unix::fs::symlink(&aside, &from)
                        } else {
                            std::fs::rename(&aside, &from)
                        }
                    },
                );
                let case = format!("{replacement} {when} {parent}");
                assert_eq!(result.code, 2, "{case}: {result:?}");
                assert!(
                    result.out.is_empty() && result.err.contains("error:"),
                    "{case}: {result:?}"
                );
                assert_eq!(
                    std::fs::read(moved.join(relative)).expect("moved"),
                    MESSY,
                    "{case}"
                );
                assert_eq!(
                    std::fs::read(target.join(relative)).expect("target"),
                    MESSY,
                    "{case}"
                );
                assert!(no_temporaries(&moved) && no_temporaries(&target), "{case}");
            }
        }
    }
}

/// The file is looked at last, so a save in place, or of a new file at its name, while the
/// directory is checked or right after the content was compared is not overwritten.
#[cfg(unix)]
#[test]
fn a_save_before_the_final_replace_is_kept() {
    let root = project(&scratch(), &[]);
    let path = root.join("sub/a.pietto");
    let edited = root.join("sub/a.edited");
    for (command, named, before) in [
        (
            ["--project", s(&root)].as_slice(),
            "sub/a.pietto",
            "directory",
        ),
        ([s(&path)].as_slice(), s(&path), "compared"),
    ] {
        for renamed in [false, true] {
            std::fs::write(&path, MESSY).expect("the source");
            let (saved, edited) = (path.clone(), edited.clone());
            let args = [&["fmt", "--write"][..], command].concat();
            let result = run_at(&args, false, move |point, _| {
                if point == before {
                    let to = if renamed { &edited } else { &saved };
                    std::fs::write(to, b"# saved\n")?;
                    std::fs::rename(to, &saved)?;
                }
                Ok(())
            });
            let err = format!(
                "{named}: error: source file changed while it was formatted; \
                 the source file was not changed\n"
            );
            assert_eq!(result.code, 2, "{result:?}");
            assert_eq!(
                (result.out.as_str(), result.err.as_str()),
                ("", err.as_str())
            );
            assert_eq!(std::fs::read(&path).expect("the source"), b"# saved\n");
            assert!(no_temporaries(&root));
        }
    }
}

/// tests/test_cli_format.py::test_fmt_project_final_replace_stays_in_the_opened_directory
#[cfg(unix)]
#[test]
fn test_fmt_project_final_replace_stays_in_the_opened_directory() {
    let tmp_path = scratch();
    let root = project(&tmp_path, &[("sub/a.pietto", MESSY)]);
    let moved = tmp_path.join("moved");
    let other = tmp_path.join("other");
    std::fs::create_dir(&other).expect("a directory");
    std::fs::write(other.join("a.pietto"), MESSY).expect("a copy");
    let (sub, to, aside) = (root.join("sub"), moved.clone(), other.clone());
    let result = run_at(
        &["fmt", "--write", "--project", s(&root)],
        false,
        move |point, _| {
            if point == "replace-at" {
                std::fs::rename(&sub, &to)?;
                std::os::unix::fs::symlink(&aside, &sub)?;
            }
            Ok(())
        },
    );
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!((result.out.as_str(), result.err.as_str()), ("", ""));
    assert_eq!(
        std::fs::read(moved.join("a.pietto")).expect("moved"),
        FORMATTED
    );
    assert_eq!(std::fs::read(other.join("a.pietto")).expect("other"), MESSY);
    assert_eq!(
        contents(&moved).into_keys().collect::<Vec<_>>(),
        ["a.pietto"]
    );
    assert_eq!(
        contents(&other).into_keys().collect::<Vec<_>>(),
        ["a.pietto"]
    );
}

/// tests/test_cli_format.py::test_fmt_project_checks_source_identity_and_keeps_the_path_fallback
#[test]
fn test_fmt_project_checks_source_identity_and_keeps_the_path_fallback() {
    for relative_open in [true, false] {
        if relative_open && !_supports_project_fmt_directory_writes() {
            continue; // requires directory-relative writes
        }
        for changed in [false, true] {
            let root = project(&scratch(), &[("sub/a.pietto", MESSY)]);
            let path = root.join("sub/a.pietto");
            let old = root.join("sub/a.old");
            let (from, to) = (path.clone(), old.clone());
            let result = run_at(
                &["fmt", "--write", "--project", s(&root)],
                !relative_open,
                move |point, _| {
                    if point == "format" && changed {
                        std::fs::rename(&from, &to)?;
                        std::fs::write(&from, MESSY)?;
                    }
                    Ok(())
                },
            );
            let case = format!("relative_open={relative_open} changed={changed}");
            assert_eq!(
                result.code,
                if changed { 2 } else { 0 },
                "{case}: {result:?}"
            );
            let err = if changed {
                "sub/a.pietto: error: source file changed while it was formatted; \
                 the source file was not changed\n"
            } else {
                ""
            };
            assert_eq!(
                (result.out.as_str(), result.err.as_str()),
                ("", err),
                "{case}"
            );
            let expected = if changed { MESSY } else { FORMATTED };
            assert_eq!(
                std::fs::read(&path).expect("the source"),
                expected,
                "{case}"
            );
            if changed {
                assert_eq!(
                    std::fs::read(&old).expect("the old source"),
                    MESSY,
                    "{case}"
                );
            }
            assert!(no_temporaries(&root), "{case}");
        }
    }
}

/// tests/test_cli_format.py::test_fmt_project_reuses_and_closes_opened_parents
///
/// Each parent is opened once while reading and its descriptor dropped at once (`OwnedFd`; the
/// write opens it again by the identity recorded), so the recorded identities hold one parent for
/// the two modules of `sub`.
#[cfg(unix)]
#[test]
fn test_fmt_project_reuses_and_closes_opened_parents() {
    use pietto_project::_project::check::{DirectoryIdentities, read_explicit_module_sources};
    for (failure, code) in [("none", 0), ("parse", 1), ("read", 2), ("write", 2)] {
        let root = project(
            &scratch(),
            &[("sub/a.pietto", MESSY), ("sub/b.pietto", MESSY)],
        );
        if failure == "parse" {
            std::fs::write(root.join("sub/b.pietto"), b"shape:\n").expect("a module");
        } else if failure == "read" {
            std::fs::write(root.join("sub/b.pietto"), b"\xff").expect("a module");
        }
        let mut directories = DirectoryIdentities::new();
        let root_path = pietto_package::py::StrOrPath::Path(root.clone());
        read_explicit_module_sources(&root_path, "fmt --project", Some(&mut directories), 995);
        assert_eq!(directories.len(), 1, "{failure}");
        let result = run_at(
            &["fmt", "--write", "--project", s(&root)],
            false,
            move |point, _| {
                if failure == "write" && point == "temporary" {
                    return Err(std::io::Error::from_raw_os_error(13));
                }
                Ok(())
            },
        );
        assert_eq!(result.code, code, "{failure}: {result:?}");
        let expected = if failure == "none" { FORMATTED } else { MESSY };
        assert_eq!(
            std::fs::read(root.join("sub/a.pietto")).expect("a"),
            expected,
            "{failure}"
        );
        assert!(no_temporaries(&root), "{failure}");
    }
}

/// tests/test_cli_format.py::test_fmt_project_selects_only_supported_directory_write_operations
///
/// Python decides each directory-relative operation from `os.supports_dir_fd` at run time; Rust
/// decides them together at compile time (`_supports_directory_relative_open`), so a platform
/// missing any of them is one without directory-relative writes, which takes the path fallback.
#[test]
fn test_fmt_project_selects_only_supported_directory_write_operations() {
    let native = _supports_project_fmt_directory_writes();
    if cfg!(target_os = "linux") {
        assert!(native); // Exercise the actual strong path on the Linux test runner.
    }
    for missing in [
        None,
        Some("open_only"),
        Some("open"),
        Some("access"),
        Some("stat"),
        Some("unlink"),
        Some("rename"),
        Some("follow_symlinks"),
    ] {
        let root = project(&scratch(), &[("sub/a.pietto", MESSY)]);
        let replacements = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let record = std::rc::Rc::clone(&replacements);
        let result = run_at(
            &["fmt", "--write", "--project", s(&root)],
            missing.is_some(),
            move |point, _| {
                if point.starts_with("replace-") {
                    record.borrow_mut().push(point);
                }
                Ok(())
            },
        );
        assert_eq!(result.code, 0, "{missing:?}: {result:?}");
        assert_eq!((result.out.as_str(), result.err.as_str()), ("", ""));
        assert_eq!(
            std::fs::read(root.join("sub/a.pietto")).expect("a"),
            FORMATTED
        );
        let expected = if native && missing.is_none() {
            "replace-at"
        } else {
            "replace-path"
        };
        assert_eq!(*replacements.borrow(), [expected], "{missing:?}");
        assert!(no_temporaries(&root), "{missing:?}");
    }
}
