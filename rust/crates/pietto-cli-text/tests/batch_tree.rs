//! The batch writer's named trees ([`Tree`]), by the Linux descriptor writer (`publish`) and by
//! the path writer (`_publish_by_path`, with `path_writer_oracle.rs`'s POSIX stand-ins): the
//! layout written in order with the completion file last; a failure at each step before the
//! completion file is installed leaves nothing (but a directory not yet proven ours, which stays
//! with its parent, as for the emission batch); a path the tree does not admit is refused before
//! anything is made.
#![cfg(target_os = "linux")]

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pietto_cli_text::_batch_output::{_publish_by_path, Tree, publish};
use pietto_cli_text::forge_hooks::POINT;

const DIRECTORIES: [&str; 2] = ["models", "macros"];
const COMPLETION: (&str, &[u8]) = ("dbt_project.yml", b"name: \"shop\"\n");
/// What a reader sees once the completion file is there, and what is there before it.
const LAYOUT: [&str; 6] = [
    "dbt_project.yml",
    "macros",
    "macros/m.sql",
    "models",
    "models/_pietto_models.yml",
    "models/a.sql",
];

fn files() -> Vec<(String, &'static [u8])> {
    vec![
        ("models/a.sql".to_owned(), b"SELECT 1\n"),
        ("macros/m.sql".to_owned(), b""),
        ("models/_pietto_models.yml".to_owned(), b"models: []\n"),
    ]
}

fn tree<'a>(files: &'a [(String, &'static [u8])]) -> Tree<'a> {
    Tree {
        directories: &DIRECTORIES,
        files,
        completion: COMPLETION,
    }
}

fn scratch(name: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("clitext-tree-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

/// Every path below `directory`, relative, sorted.
fn listing(directory: &Path) -> Vec<String> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap();
            out.push(relative.to_str().unwrap().to_owned());
            if path.is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(directory, directory, &mut out);
    out.sort();
    out
}

/// `path_writer_calls()` off Windows: an `O_PATH` pin, a no-replace rename and a checked removal.
fn pin(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(File::from(rustix::fs::open(path, flags, Mode::empty())?))
}

fn rename(source: &Path, target: &Path) -> io::Result<()> {
    std::fs::hard_link(source, target)?;
    std::fs::remove_file(source)
}

fn remove(path: &Path, identity: (u64, u128)) -> io::Result<()> {
    let state = std::fs::symlink_metadata(path)?;
    if !state.is_dir() || (state.dev(), u128::from(state.ino())) != identity {
        return Err(io::Error::other("batch directory changed"));
    }
    std::fs::remove_dir(path)
}

/// The tree's bytes are in place, its directories owner-only, and with `owner_only_files` its
/// files too (the path writer's Linux stand-in creates them with the umask's mode).
fn assert_written(output: &Path, files: &[(String, &[u8])], owner_only_files: bool) {
    assert_eq!(listing(output), LAYOUT);
    for (path, data) in files
        .iter()
        .map(|(p, d)| (p.as_str(), *d))
        .chain([COMPLETION])
    {
        assert_eq!(std::fs::read(output.join(path)).unwrap(), data, "{path}");
    }
    for path in LAYOUT
        .map(|path| output.join(path))
        .into_iter()
        .chain([output.into()])
    {
        let state = std::fs::metadata(&path).unwrap();
        if state.is_dir() || owner_only_files {
            assert_eq!(state.permissions().mode() & 0o077, 0, "{}", path.display());
        }
    }
}

#[test]
fn named_tree_is_written_in_order_with_its_completion_file_last() {
    let files = files();
    let tree = tree(&files);
    let before_completion: Vec<&str> = LAYOUT[1..].to_vec();

    let base = scratch("order");
    let output = base.join("out");
    let linked = Rc::new(RefCell::new(Vec::new()));
    let hook = Rc::clone(&linked);
    POINT.set(Some(Box::new(move |point: &str, name: &Path| {
        if point == "link" {
            hook.borrow_mut().push(name.to_str().unwrap().to_owned());
        }
        Ok(())
    })));
    let checked = Cell::new(false);
    let published = publish(&output, &tree, &|| {
        assert_eq!(listing(&output), before_completion);
        checked.set(true);
        true
    });
    POINT.set(None);
    published.unwrap();
    assert!(checked.get());
    assert_eq!(
        *linked.borrow(),
        ["a.sql", "m.sql", "_pietto_models.yml", "dbt_project.yml"]
    );
    assert_written(&output, &files, true);

    let output = base.join("paths");
    let renamed = RefCell::new(Vec::new());
    let checked = Cell::new(false);
    let published = _publish_by_path(
        &output,
        &tree,
        &|| {
            // The completion file is staged under a temporary name before this check.
            let names = listing(&output).into_iter();
            let names: Vec<_> = names.filter(|name| !name.starts_with(".pietto-")).collect();
            assert_eq!(names, before_completion);
            checked.set(true);
            true
        },
        &pin,
        &|source, target| {
            let relative = target.strip_prefix(&output).unwrap().to_str().unwrap();
            renamed.borrow_mut().push(relative.to_owned());
            rename(source, target)
        },
        &remove,
    );
    published.unwrap();
    assert!(checked.get());
    assert_eq!(
        *renamed.borrow(),
        [
            "models/a.sql",
            "macros/m.sql",
            "models/_pietto_models.yml",
            "dbt_project.yml"
        ]
    );
    assert_written(&output, &files, false);
    std::fs::remove_dir_all(&base).unwrap();
}

/// What a failure at `step` leaves below the batch's parent: a directory made but not yet
/// proven ours stays, and so does its parent; nothing else does.
fn left_by(step: &str) -> Vec<String> {
    match step {
        "out" => vec!["out".to_owned()],
        "out/models" | "out/macros" => vec!["out".to_owned(), step.to_owned()],
        _ => Vec::new(),
    }
}

#[test]
fn a_failure_at_each_step_before_the_completion_file_leaves_nothing() {
    let files = files();
    let tree = tree(&files);

    // The descriptor writer: after each directory is made, and before each file is written and
    // before it is linked in (the completion file's too).
    let mut step = 0;
    loop {
        let base = scratch("faults");
        let output = base.join("out");
        let failed = Rc::new(RefCell::new(None));
        let (seen, hook) = (Rc::new(Cell::new(0)), Rc::clone(&failed));
        POINT.set(Some(Box::new(move |point: &str, name: &Path| {
            if point == "wrote_new" {
                return Ok(()); // the seam's own point, after a file is installed and proven
            }
            seen.set(seen.get() + 1);
            if seen.get() - 1 != step {
                return Ok(());
            }
            let name = name.to_str().unwrap();
            *hook.borrow_mut() = Some(match point {
                "mkdir" if name == "out" => name.to_owned(),
                "mkdir" => format!("out/{name}"),
                _ => format!("{point} {name}"),
            });
            Err(io::Error::other("injected"))
        })));
        let published = publish(&output, &tree, &|| true);
        POINT.set(None);
        let Some(failed) = failed.take() else {
            published.unwrap();
            assert_written(&output, &files, true);
            std::fs::remove_dir_all(&base).unwrap();
            break;
        };
        assert_eq!(published.unwrap_err().to_string(), "injected", "{failed}");
        assert_eq!(listing(&base), left_by(&failed), "{failed}");
        std::fs::remove_dir_all(&base).unwrap();
        step += 1;
    }
    assert_eq!(step, 3 + 2 * 4);

    // The path writer: each directory's pin, and each file's rename into place.
    let mut step = 0;
    loop {
        let base = scratch("path-faults");
        let output = base.join("out");
        let (seen, failed) = (Cell::new(0), RefCell::new(None));
        let fail = |path: &Path| -> io::Result<()> {
            seen.set(seen.get() + 1);
            if seen.get() - 1 == step {
                let relative = path.strip_prefix(&base).unwrap().to_str().unwrap();
                *failed.borrow_mut() = Some(relative.to_owned());
                return Err(io::Error::other("injected"));
            }
            Ok(())
        };
        let published = _publish_by_path(
            &output,
            &tree,
            &|| true,
            &|path| fail(path).and_then(|()| pin(path)),
            &|source, target| fail(target).and_then(|()| rename(source, target)),
            &remove,
        );
        let Some(failed) = failed.take() else {
            published.unwrap();
            assert_written(&output, &files, false);
            std::fs::remove_dir_all(&base).unwrap();
            break;
        };
        assert_eq!(published.unwrap_err().to_string(), "injected", "{failed}");
        assert_eq!(listing(&base), left_by(&failed), "{failed}");
        std::fs::remove_dir_all(&base).unwrap();
        step += 1;
    }
    assert_eq!(step, 3 + 4);

    // Inputs that changed before the completion file remove everything, in both writers.
    let base = scratch("stale");
    let error = publish(&base.join("out"), &tree, &|| false).unwrap_err();
    assert_eq!(error.to_string(), "project inputs changed");
    let error =
        _publish_by_path(&base.join("out"), &tree, &|| false, &pin, &rename, &remove).unwrap_err();
    assert_eq!(error.to_string(), "project inputs changed");
    assert_eq!(listing(&base), Vec::<String>::new());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn a_file_at_the_top_or_two_levels_down_is_written_and_left_by_no_failure() {
    let base = scratch("top");
    let files: [(String, &[u8]); 3] = [
        ("main.pietto".to_owned(), b"query q:\n"),
        ("models/a.sql".to_owned(), b"SELECT 1\n"),
        ("models/marts/a.sql".to_owned(), b"SELECT 2\n"),
    ];
    let tree = Tree {
        directories: &["models", "models/marts"],
        files: &files,
        completion: ("pietto.toml", b"schema_version = 2\n"),
    };
    let by_path = |output: &Path, current: &dyn Fn() -> bool| {
        _publish_by_path(output, &tree, current, &pin, &rename, &remove)
    };
    type Writer<'a> = &'a dyn Fn(&Path, &dyn Fn() -> bool) -> io::Result<()>;
    let writers: [Writer<'_>; 2] = [&|output, current| publish(output, &tree, current), &by_path];
    for (index, write) in writers.iter().enumerate() {
        let output = base.join(format!("out{index}"));
        write(&output, &|| false).unwrap_err();
        assert_eq!(listing(&base).len(), index * 7, "a failure leaves nothing");
        write(&output, &|| true).unwrap();
        assert_eq!(
            listing(&output),
            [
                "main.pietto",
                "models",
                "models/a.sql",
                "models/marts",
                "models/marts/a.sql",
                "pietto.toml"
            ]
        );
        assert_eq!(
            std::fs::read(output.join("main.pietto")).unwrap(),
            files[0].1
        );
    }
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn a_path_the_tree_does_not_admit_is_refused_before_anything_is_made() {
    let base = scratch("refused");
    let output = base.join("out");
    let data: &[u8] = b"x";
    let unreached = |_: &Path| -> io::Result<File> { panic!("a refused tree reached the writer") };
    let refused = |tree: Tree<'_>| {
        let results = [
            publish(&output, &tree, &|| true),
            _publish_by_path(
                &output,
                &tree,
                &|| true,
                &unreached,
                &|_, _| unreachable!(),
                &|_, _| unreachable!(),
            ),
        ];
        for error in results.map(Result::unwrap_err) {
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{tree:?}");
        }
        assert_eq!(listing(&base), Vec::<String>::new(), "{tree:?}");
    };
    for name in ["", ".", "..", "a/b", "/a", "a/", "./a"] {
        refused(Tree {
            directories: &[name],
            files: &[],
            completion: ("c", data),
        });
        refused(Tree {
            directories: &["models"],
            files: &[],
            completion: (name, data),
        });
    }
    // A directory stands after the one above it.
    refused(Tree {
        directories: &["models/marts", "models"],
        files: &[],
        completion: ("c", data),
    });
    for path in [
        // The name of the completion file.
        "c",
        "unlisted/a.sql",
        "models/",
        "models//a.sql",
        "models/./a.sql",
        "models/../a.sql",
        "models/a/b.sql",
        "/models/a.sql",
        "../models/a.sql",
        "models/..",
    ] {
        refused(Tree {
            directories: &["models"],
            files: &[(path.to_owned(), data)],
            completion: ("c", data),
        });
    }
    std::fs::remove_dir_all(&base).unwrap();
}
