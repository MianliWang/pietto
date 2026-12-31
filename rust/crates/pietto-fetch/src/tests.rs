//! The run end to end on temporary package-root projects (draft J2, addendum J2 and J3):
//! placement, rerun, refusals with their exact texts and nothing created or left, cleanup, the
//! limits and deadlines, the interrupt and race witnesses through the crate's own write seam,
//! and https locations and sources against the in-process TLS server of `https_tests` through a
//! test resolver. Every fixture is written as bytes; only loopback is contacted.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pietto_cli_core::cli::{self, Chunk, FetchRequest};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_compilation::load_package_compilation;
use pietto_package::py::StrOrPath;
use pyvalue::PyStr;
use sha2::{Digest as _, Sha256};

use crate::Resolve;
use crate::https_tests::{Reply, ca_file, loopback, ok, serve};
use crate::walk::{AT, LIMITS, Limits};

mod update;

/// A fresh directory under the process's temporary directory (`TMPDIR`).
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pietto-fetch-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The package stream (the D1 preimage) of a manifest and its assets.
fn pack(manifest: &str, assets: &[(&str, &str)]) -> Vec<u8> {
    let mut stream = b"pietto-package-content-v1\0".to_vec();
    let records = [("pietto-package.toml", manifest)]
        .into_iter()
        .chain(assets.iter().copied());
    for (path, content) in records {
        stream.extend((path.len() as u64).to_be_bytes());
        stream.extend(path.as_bytes());
        stream.extend((content.len() as u64).to_be_bytes());
        stream.extend(content.as_bytes());
    }
    stream
}

fn pin(stream: &[u8]) -> String {
    Sha256::digest(stream)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn dependency(name: &str, pin: &str, path: &str) -> String {
    format!(
        "\n[[dependencies]]\nnamespace = \"acme\"\nname = \"{name}\"\nversion = \"1.0.0\"\n\
         sha256 = \"{pin}\"\npath = \"{path}\"\n"
    )
}

/// One package's manifest, assets and stream.
struct Package {
    manifest: String,
    assets: Vec<(String, String)>,
    stream: Vec<u8>,
}

fn package(name: &str, assets: &[(&str, &str)], dependencies: &str) -> Package {
    let mut manifest = format!(
        "schema_version = 1\nnamespace = \"acme\"\nname = \"{name}\"\nversion = \"1.0.0\"\n"
    );
    for (path, _) in assets {
        manifest.push_str(&format!(
            "\n[[assets]]\nkind = \"module_source\"\npath = \"{path}\"\n"
        ));
    }
    manifest.push_str(dependencies);
    let stream = pack(&manifest, assets);
    Package {
        manifest,
        assets: assets
            .iter()
            .map(|(path, content)| ((*path).to_owned(), (*content).to_owned()))
            .collect(),
        stream,
    }
}

/// Writes `package` at `dir` by hand, as a user vendors it.
fn vendor(dir: &Path, package: &Package) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("pietto-package.toml"), &package.manifest).unwrap();
    for (path, content) in &package.assets {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
}

/// A schema-4 project at `dir` whose root package `pkg` declares `dependencies`.
fn project(dir: &Path, dependencies: &str) {
    fs::write(
        dir.join("pietto.toml"),
        "schema_version = 4\n\n[package]\npath = \"pkg\"\nnamespace = \"example\"\n\
         name = \"shop\"\nversion = \"1.0.0\"\n\n[capability_environment]\n",
    )
    .unwrap();
    let mut root = package(
        "shop",
        &[("shop.pietto", "table t:\n    id: int\n")],
        dependencies,
    );
    root.manifest = root.manifest.replacen("\"acme\"", "\"example\"", 1);
    vendor(&dir.join("pkg"), &root);
}

fn streams(dir: &Path, packages: &[&Package]) -> PathBuf {
    let streams = dir.join("streams");
    fs::create_dir_all(&streams).unwrap();
    for package in packages {
        fs::write(streams.join(pin(&package.stream)), &package.stream).unwrap();
    }
    streams
}

fn text(chunks: Vec<Chunk>) -> (String, String) {
    let (mut stdout, mut stderr) = (String::new(), String::new());
    for chunk in chunks {
        match chunk {
            Chunk::Text(data) => stdout.push_str(&String::from_utf8(data).unwrap()),
            Chunk::Stderr(data) => stderr.push_str(&String::from_utf8(data).unwrap()),
            Chunk::Bytes(..) | Chunk::Lineage(_) => unreachable!("fetch writes text"),
        }
    }
    (stdout, stderr)
}

fn request(dir: &Path, locations: &[&str]) -> FetchRequest {
    FetchRequest {
        project: dir.to_path_buf(),
        locations: locations.iter().map(|text| PyStr::from(*text)).collect(),
        ca_file: None,
        sources: false,
    }
}

/// A resolver for runs that resolve no name.
fn unused() -> Resolve {
    Arc::new(|host: &str, _| panic!("{host} resolved"))
}

fn run_request(
    request: &FetchRequest,
    interrupted: &dyn Fn() -> bool,
    resolve: &Resolve,
    limits: Limits,
) -> (i64, String, String) {
    let (code, stdout, stderr) =
        cli::capture(|| crate::walk::run(request, interrupted, resolve, limits));
    let (stdout, stderr) = text(vec![Chunk::Text(stdout), Chunk::Stderr(stderr)]);
    (code, stdout, stderr)
}

fn fetch_with(
    dir: &Path,
    locations: &[&str],
    interrupted: &dyn Fn() -> bool,
    limits: Limits,
) -> (i64, String, String) {
    run_request(&request(dir, locations), interrupted, &unused(), limits)
}

fn fetch(dir: &Path, locations: &[&Path]) -> (i64, String, String) {
    let locations: Vec<&str> = locations
        .iter()
        .map(|path| path.to_str().unwrap())
        .collect();
    let (code, chunks) = crate::run(&request(dir, &locations), &|| false, &unused());
    let (stdout, stderr) = text(chunks);
    (code, stdout, stderr)
}

/// A run with `--ca-file` (the test CA), `--sources` when `sources`, and `resolve`.
fn fetch_https(
    dir: &Path,
    locations: &[&str],
    sources: bool,
    resolve: &Resolve,
    limits: Limits,
) -> (i64, String, String) {
    let request = FetchRequest {
        ca_file: Some(PyStr::from(ca_file("ca.crt"))),
        sources,
        ..request(dir, locations)
    };
    run_request(&request, &|| false, resolve, limits)
}

/// What `check --project`'s front half prints for the project at `dir`.
fn check_text(dir: &Path) -> String {
    let config = load_project_config(&StrOrPath::Path(dir.to_path_buf()), 1000 - 7);
    let ((), _, stderr) = cli::capture(|| {
        if let Err(errors) = load_package_compilation(&config, 1000 - 7) {
            errors.iter().for_each(|e| cli::_print_project_error(e));
        }
    });
    String::from_utf8(stderr).unwrap()
}

/// Every path beneath `dir`, sorted, `streams` left out.
fn listing(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path
                .strip_prefix(base)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            if relative == "streams" {
                continue;
            }
            out.push(relative);
            if path.is_dir() && !path.is_symlink() {
                walk(base, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// `a` at `vendor/a`, which declares `b` nested inside it at `vendor/a/deps/b`.
fn chain() -> (Package, Package) {
    let b = package(
        "b",
        &[
            ("b.pietto", "table b:\n    id: int\n"),
            ("sub/c.pietto", ""),
        ],
        "",
    );
    let a = package(
        "a",
        &[("a.pietto", "table a:\n    id: int\n")],
        &dependency("b", &pin(&b.stream), "deps/b"),
    );
    (a, b)
}

/// A FIFO at `path`: reading it would block, so a run that reads it is caught (TL4).
fn fifo(path: &Path) {
    assert!(
        std::process::Command::new("mkfifo")
            .args(["-m", "600"])
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn places_a_nested_chain_as_vendored_by_hand_then_finds_it_present() {
    let dir = scratch("chain");
    let (a, b) = chain();
    let root_entry = dependency("a", &pin(&a.stream), "../vendor/a");
    project(&dir, &root_entry);
    // The location's name holds a tab, escaped as every authored string is.
    let streams = streams(&dir, &[&a, &b]);
    let tabbed = dir.join("s\tx");
    fs::rename(&streams, &tabbed).unwrap();
    let empty = dir.join("empty");
    fs::create_dir(&empty).unwrap();
    let (code, stdout, stderr) = fetch(&dir, &[&empty, &tabbed]);
    let from = format!("{}/s\\tx", dir.to_str().unwrap());
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert_eq!(
        stdout,
        format!(
            "placed acme/b@1.0.0 at vendor/a/deps/b from {from}\n\
             placed acme/a@1.0.0 at vendor/a from {from}\n"
        )
    );
    // Byte for byte what a user vendors by hand, and nothing else.
    let by_hand = scratch("chain-by-hand");
    project(&by_hand, &root_entry);
    fs::create_dir(by_hand.join("empty")).unwrap();
    vendor(&by_hand.join("vendor/a"), &a);
    vendor(&by_hand.join("vendor/a/deps/b"), &b);
    let mut placed = listing(&dir);
    placed.retain(|path| !path.starts_with("s\tx"));
    assert_eq!(placed, listing(&by_hand));
    for path in listing(&by_hand) {
        if by_hand.join(&path).is_file() {
            assert_eq!(
                fs::read(dir.join(&path)).unwrap(),
                fs::read(by_hand.join(&path)).unwrap()
            );
        }
    }
    assert_eq!(check_text(&dir), "");
    // A rerun reads no location: a FIFO at each pin would refuse the run (TL4).
    let fifos = dir.join("fifos");
    fs::create_dir(&fifos).unwrap();
    fifo(&fifos.join(pin(&a.stream)));
    fifo(&fifos.join(pin(&b.stream)));
    let (code, stdout, stderr) = fetch(&dir, &[&fifos]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert_eq!(
        stdout,
        "present acme/b@1.0.0 at vendor/a/deps/b\npresent acme/a@1.0.0 at vendor/a\n"
    );
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&by_hand).unwrap();
}

/// Runs fetch on a fresh project declaring `dependencies`, with `packages` at one location:
/// exit 2, nothing on stdout, `expected` on stderr, and nothing created or left.
fn refused(name: &str, dependencies: &str, packages: &[&Package], expected: &str) {
    let dir = scratch(name);
    project(&dir, dependencies);
    let before = listing(&dir);
    let streams = streams(&dir, packages);
    let (code, stdout, stderr) = fetch(&dir, &[&streams]);
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (2, "", expected),
        "{name}"
    );
    assert_eq!(
        listing(&dir),
        before,
        "{name}: nothing created, nothing left"
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// Records each directory and file the run makes: the seam fires after every one.
fn recorder() -> Rc<RefCell<Vec<String>>> {
    let made = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&made);
    AT.set(Some(Box::new(move |path: &str| {
        seen.borrow_mut().push(path.to_owned());
    })));
    made
}

/// [`refused`], and the run never made `forbidden` or a directory beneath it, not even for a
/// moment: the refusal came before the refused package's first write.
fn refused_before_writing(
    name: &str,
    dependencies: &str,
    packages: &[&Package],
    forbidden: &str,
    expected: &str,
) {
    let made = recorder();
    refused(name, dependencies, packages, expected);
    AT.set(None);
    let beneath = format!("{forbidden}/");
    let made = made.borrow();
    assert!(
        !made
            .iter()
            .any(|path| path == forbidden || path.starts_with(&beneath)),
        "{name}: made {made:?} first"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_root_can_declare_a_and_its_nested_dependency_in_either_order() {
    let (a, b) = chain();
    let parent = dependency("a", &pin(&a.stream), "../vendor/a");
    let nested = dependency("b", &pin(&b.stream), "../vendor/a/deps/b");
    for entries in [format!("{parent}{nested}"), format!("{nested}{parent}")] {
        let dir = scratch("root-nested-order");
        project(&dir, &entries);
        let local = streams(&dir, &[&a, &b]);
        let from = local.to_str().unwrap();
        assert_eq!(
            fetch(&dir, &[&local]),
            (
                0,
                format!(
                    "placed acme/b@1.0.0 at vendor/a/deps/b from {from}\n\
                 placed acme/a@1.0.0 at vendor/a from {from}\n"
                ),
                String::new()
            )
        );
        for (path, part) in [("vendor/a", &a), ("vendor/a/deps/b", &b)] {
            let mount = dir.join(path);
            assert_eq!(
                fs::read(mount.join("pietto-package.toml")).unwrap(),
                part.manifest.as_bytes()
            );
            for (name, text) in &part.assets {
                assert_eq!(fs::read(mount.join(name)).unwrap(), text.as_bytes());
            }
        }
        assert_eq!(check_text(&dir), "");
        fs::remove_dir_all(&dir).unwrap();
    }
    let missing = dependency("c", &"0".repeat(64), "../vendor/c");
    refused(
        "root-nested-rollback",
        &format!("{nested}{parent}{missing}"),
        &[&a, &b],
        "pietto fetch: error: fetch_location: No --from location and no source holds the pinned stream of acme/c@1.0.0.\n",
    );
}

/// A package that others declare is placed around one inside it that came first, whoever declares
/// the two, and its modules may lie in a folder on the way to that one: as vendored by hand.
#[cfg(target_os = "linux")]
#[test]
fn a_transitive_package_goes_around_one_that_came_first() {
    let (_, b) = chain();
    let inner = |path: &str| dependency("b", &pin(&b.stream), path);
    let modules = [
        ("deps/more/u.pietto", ""),
        ("deps/u.pietto", ""),
        ("u.pietto", ""),
    ];
    let u = package("u", &modules, &inner("deps/more/b"));
    let outer = |path: &str| dependency("u", &pin(&u.stream), path);
    let module = [("m.pietto", "")];
    let (first, last) = (inner("../u/deps/more/b"), outer("../u"));
    let one = |declared: String| (package("a", &module, &declared), package("c", &module, ""));
    let cases = [
        one(format!("{first}{last}")),
        one(format!("{last}{first}")),
        (package("a", &module, &first), package("c", &module, &last)),
    ];
    let tree = |dir: &Path| -> Vec<_> {
        let paths = listing(dir).into_iter();
        paths
            .map(|path| (fs::read(dir.join(&path)).ok(), path))
            .collect()
    };
    for (a, c) in &cases {
        let dir = scratch("nested-order");
        let expected = scratch("nested-order-expected");
        let entries = dependency("a", &pin(&a.stream), "../vendor/a")
            + &dependency("c", &pin(&c.stream), "../vendor/c");
        project(&dir, &entries);
        project(&expected, &entries);
        for (path, part) in [("a", a), ("c", c), ("u", &u), ("u/deps/more/b", &b)] {
            vendor(&expected.join("vendor").join(path), part);
        }
        let local = streams(&dir, &[a, c, &u, &b]);
        let (code, _, stderr) = fetch(&dir, &[&local]);
        assert_eq!((code, stderr.as_str()), (0, ""));
        assert_eq!(tree(&dir), tree(&expected));
        assert_eq!(check_text(&dir), "");
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&expected).unwrap();
    }

    // Not with a module in the inner one's own directory, nor in a directory that only the root
    // may name.
    let inside = package("u", &[("deps/b/u.pietto", "")], "");
    let plain = package("u", &[("u.pietto", "")], "");
    for (u, place, text) in [
        (
            &inside,
            "u",
            "Path vendor/u/deps/b changed while fetch wrote it.",
        ),
        (
            &plain,
            ".u",
            "Path vendor/.u of acme/u@1.0.0 has a name that fetch does not create: a leading dot.",
        ),
    ] {
        let a = package(
            "a",
            &module,
            &dependency("u", &pin(&u.stream), &format!("../{place}")),
        );
        let entries = inner(&format!("../vendor/{place}/deps/b"))
            + &dependency("a", &pin(&a.stream), "../vendor/a");
        refused(
            "nested-order-refused",
            &entries,
            &[&a, u, &b],
            &format!("pietto fetch: error: fetch_destination: {text}\n"),
        );
    }
}

#[test]
fn a_preexisting_parent_never_becomes_a_write_target() {
    let (a, b) = chain();
    let parent = dependency("a", &pin(&a.stream), "../vendor/a");
    let nested = dependency("b", &pin(&b.stream), "../vendor/a/deps/b");
    let dir = scratch("root-parent-present");
    project(&dir, &format!("{nested}{parent}"));
    let mount = dir.join("vendor/a");
    fs::create_dir_all(&mount).unwrap();
    let before = listing(&dir);
    let local = streams(&dir, &[&a, &b]);
    let (code, stdout, stderr) = fetch(&dir, &[&local]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(stderr.contains("config_read"));
    assert_eq!(listing(&dir), before);
    vendor(&mount, &a);
    fs::remove_file(local.join(pin(&a.stream))).unwrap();
    let (code, stdout, stderr) = fetch(&dir, &[&local]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(stdout.contains("present acme/a@1.0.0 at vendor/a"));
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_parent_changed_while_reading_its_stream_is_never_written_through() {
    let (a, b) = chain();
    let parent = dependency("a", &pin(&a.stream), "../vendor/a");
    let nested = dependency("b", &pin(&b.stream), "../vendor/a/deps/b");
    for change in ["directory", "link", "file", "manifest", "child"] {
        let dir = scratch("root-parent-race");
        project(&dir, &format!("{nested}{parent}"));
        let mount = dir.join("vendor/a");
        let moved = dir.join("moved");
        let local = streams(&dir, &[&a, &b]);
        let polls = Cell::new(0);
        let interrupted = || {
            if mount.join("deps/b/pietto-package.toml").exists() && polls.get() < 2 {
                polls.set(polls.get() + 1);
                // The second poll after placing b is in read_stream for a.
                if polls.get() == 2 {
                    match change {
                        "file" => fs::write(mount.join("a.pietto"), b"external").unwrap(),
                        "manifest" => {
                            fs::write(mount.join("pietto-package.toml"), b"external").unwrap()
                        }
                        "child" => {
                            fs::rename(mount.join("deps"), &moved).unwrap();
                            fs::create_dir(mount.join("deps")).unwrap();
                        }
                        _ => {
                            fs::rename(&mount, &moved).unwrap();
                            if change == "link" {
                                std::os::unix::fs::symlink(&moved, &mount).unwrap();
                            } else {
                                fs::create_dir(&mount).unwrap();
                            }
                        }
                    }
                }
            }
            false
        };
        let (code, stdout, stderr) =
            fetch_with(&dir, &[local.to_str().unwrap()], &interrupted, LIMITS);
        assert_eq!((polls.get(), code, stdout.as_str()), (2, 2, ""), "{change}");
        assert!(
            stderr.contains("Path vendor/a changed while fetch wrote it."),
            "{change}: {stderr}"
        );
        for (file, kind) in [("pietto-package.toml", "manifest"), ("a.pietto", "file")] {
            assert!(!moved.join(file).exists());
            if kind == change {
                assert_eq!(fs::read(mount.join(file)).unwrap(), b"external");
            } else {
                assert!(!mount.join(file).exists());
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_directory_substituted_before_the_first_open_is_still_preexisting() {
    use std::os::unix::fs::MetadataExt;
    let (a, b) = chain();
    let parent = dependency("a", &pin(&a.stream), "../vendor/a");
    let nested = dependency("b", &pin(&b.stream), "../vendor/a/deps/b");
    let dir = scratch("root-first-open");
    project(&dir, &format!("{nested}{parent}"));
    let at_root = dir.clone();
    fs::create_dir(dir.join("spare")).unwrap();
    let original = fs::metadata(dir.join("spare")).unwrap();
    AT.set(Some(Box::new(move |path| {
        if path == "vendor/a" {
            fs::rename(at_root.join(path), at_root.join("new-parent")).unwrap();
            fs::rename(at_root.join("spare"), at_root.join(path)).unwrap();
        }
    })));
    let local = streams(&dir, &[&a, &b]);
    let outcome = fetch(&dir, &[&local]);
    AT.set(None);
    let mount = dir.join("vendor/a");
    let after = fs::metadata(&mount).unwrap();
    assert_eq!((original.dev(), original.ino()), (after.dev(), after.ino()));
    assert!(outcome.1.is_empty());
    assert!(
        outcome
            .2
            .contains("Path vendor/a changed while fetch wrote it.")
    );
    assert!(!mount.join("deps").exists());
    let result = (
        outcome.0,
        mount.join("pietto-package.toml").exists(),
        mount.join("a.pietto").exists(),
    );
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        result,
        (2, false, false),
        "the parent was a pre-existing directory"
    );
}

#[test]
fn a_root_mount_uses_only_the_roots_source_under_either_order() {
    let b = package("b", &[("b.pietto", "")], "");
    let pin_b = pin(&b.stream);
    let through_a =
        dependency("b", &pin_b, "../../other/b") + "source = \"https://third.invalid/packages\"\n";
    let a = package("a", &[("a.pietto", "")], &through_a);
    let first = dependency("a", &pin(&a.stream), "../vendor/a");
    let direct =
        dependency("b", &pin_b, "../other/b") + "source = \"https://elsewhere.invalid/streams\"\n";
    for entries in [format!("{first}{direct}"), format!("{direct}{first}")] {
        let dir = scratch("root-source");
        project(&dir, &entries);
        let local = streams(&dir, &[&a]);
        let names = Arc::default();
        let (port, server) = serve("elsewhere", vec![Reply::Send(ok(&b.stream), true)]);
        let (code, stdout, stderr) = fetch_https(
            &dir,
            &[local.to_str().unwrap()],
            true,
            &loopback(port, &names),
            LIMITS,
        );
        assert_eq!((code, stderr.as_str()), (0, ""));
        assert_eq!(*names.lock().unwrap(), ["elsewhere.invalid"]);
        assert_eq!(
            server.join().unwrap().requests,
            [get_line("/streams", &pin_b, "elsewhere.invalid")]
        );
        assert_eq!(stdout.matches("placed acme/b@1.0.0 at other/b").count(), 1);
        assert_eq!(
            fs::read(dir.join("other/b/pietto-package.toml")).unwrap(),
            b.manifest.as_bytes()
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn a_conflict_with_the_root_precedes_placement_by_a_reaching_entry() {
    let b = package("b", &[("b.pietto", "")], "");
    let pin_b = pin(&b.stream);
    let direct = dependency("b", &pin_b, "../vendor/b");
    let other = "0".repeat(64);
    for (name, digest, reason) in [
        ("b", &other, "incompatible content digest pins"),
        (
            "c",
            &pin_b,
            "one local package authority has incompatible coordinates",
        ),
    ] {
        let a = package("a", &[("a.pietto", "")], &dependency(name, digest, "../b"));
        let first = dependency("a", &pin(&a.stream), "../vendor/a");
        for (index, entries) in [format!("{direct}{first}"), format!("{first}{direct}")]
            .iter()
            .enumerate()
        {
            let expected = format!(
                "project error: project_path: Dependency conflict ({reason}): \
                 namespace='example', name='shop', version='1.0.0' --dependency[{index}] \
                 path='../vendor/b' resolved='vendor/b'--> namespace='acme', name='b', version='1.0.0' | \
                 namespace='acme', name='a', version='1.0.0' --dependency[0] path='../b' resolved='vendor/b'--> \
                 namespace='acme', name='{name}', version='1.0.0'. No package winner was selected. \
                 (path: vendor/a/pietto-package.toml)\n"
            );
            if index == 1 {
                refused_before_writing("reaching-first", entries, &[&a, &b], "vendor/b", &expected);
            } else {
                // The root already placed b. A conflict still refuses and rolls it back.
                refused("root-first", entries, &[&a, &b], &expected);
            }
        }
    }
}

#[test]
fn only_the_first_reached_source_is_a_hint_for_a_shared_transitive_mount() {
    let c = package("c", &[("c.pietto", "")], "");
    let declares = |name: &str| {
        let entry = dependency("c", &pin(&c.stream), "../c")
            + &format!("source = \"https://{name}.invalid/streams\"\n");
        package(name, &[("main.pietto", "")], &entry)
    };
    let (a, b) = (declares("a"), declares("b"));
    let first = dependency("a", &pin(&a.stream), "../vendor/a");
    let second = dependency("b", &pin(&b.stream), "../vendor/b");
    for (name, entries) in [
        ("a", format!("{first}{second}")),
        ("b", format!("{second}{first}")),
    ] {
        refused(
            "shared-hint",
            &entries,
            &[&a, &b],
            &format!(
                "pietto fetch: error: fetch_location: acme/c@1.0.0 is in no --from location; pass \
                 --sources to fetch it from its source https://{name}.invalid/streams.\n"
            ),
        );
        let dir = scratch("shared-local");
        project(&dir, &entries);
        let local = streams(&dir, &[&a, &b, &c]);
        let (code, stdout, stderr) = fetch(&dir, &[&local]);
        assert_eq!((code, stderr.as_str()), (0, ""));
        assert_eq!(stdout.matches("placed acme/c@1.0.0 at vendor/c").count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn every_branch_must_allow_a_created_transitive_mount() {
    let d = package("d", &[("d.pietto", "")], "");
    let c = package(
        "c",
        &[("c.pietto", "")],
        &dependency("d", &pin(&d.stream), "../d"),
    );
    let a = package(
        "a",
        &[("a.pietto", "")],
        &dependency("c", &pin(&c.stream), "../c"),
    );
    let b = package(
        "b",
        &[("b.pietto", "")],
        &dependency("c", &pin(&c.stream), "../../vendor/c"),
    );
    let first = dependency("a", &pin(&a.stream), "../vendor/a");
    let second = dependency("b", &pin(&b.stream), "../other/b");
    for entries in [format!("{first}{second}"), format!("{second}{first}")] {
        refused(
            "shared-outside",
            &entries,
            &[&a, &b, &c, &d],
            "pietto fetch: error: fetch_destination: Mount vendor/c of acme/c@1.0.0 is outside other, \
             the directory of the dependency the project declares.\n",
        );
        // A shared package already present is exempt. Its freshly placed child is not.
        let dir = scratch("shared-descendant");
        project(&dir, &entries);
        vendor(&dir.join("vendor/c"), &c);
        let before = listing(&dir);
        let local = streams(&dir, &[&a, &b, &d]);
        assert_eq!(fetch(&dir, &[&local]), (2, String::new(),
            "pietto fetch: error: fetch_destination: Mount vendor/d of acme/d@1.0.0 is outside other, \
             the directory of the dependency the project declares.\n".to_owned()));
        assert_eq!(listing(&dir), before);
        vendor(&dir.join("vendor/d"), &d);
        assert_eq!(fetch(&dir, &[&local]).0, 0);
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn fetchs_own_refusals_create_nothing() {
    let (a, _) = chain();
    let entry = dependency("a", &pin(&a.stream), "../vendor/a");
    refused(
        "tl1",
        &entry,
        &[],
        "pietto fetch: error: fetch_location: No --from location and no source holds the pinned \
         stream of acme/a@1.0.0.\n",
    );
    let sourced = format!("{entry}source = \"https://pkgs.example/streams\"\n");
    refused(
        "tl6",
        &sourced,
        &[],
        "pietto fetch: error: fetch_location: acme/a@1.0.0 is in no --from location; pass \
         --sources to fetch it from its source https://pkgs.example/streams.\n",
    );
    // A's stream is there but b's is not: a, created first, is removed again.
    refused(
        "cleanup",
        &entry,
        &[&a],
        "pietto fetch: error: fetch_location: No --from location and no source holds the pinned \
         stream of acme/b@1.0.0.\n",
    );
    // A transitive mount outside vendor, the directory of the dependency the project declares.
    let stray = package("s", &[("s.pietto", "")], "");
    let outer = |path: &str| {
        package(
            "o",
            &[("o.pietto", "")],
            &dependency("s", &pin(&stray.stream), path),
        )
    };
    let o = outer("../../src/s");
    refused_before_writing(
        "td1",
        &dependency("o", &pin(&o.stream), "../vendor/o"),
        &[&o, &stray],
        "src",
        "pietto fetch: error: fetch_destination: Mount src/s of acme/s@1.0.0 is outside vendor, \
         the directory of the dependency the project declares.\n",
    );
    // Names fetch does not create, on a third party's authority.
    for (path, created, made, reason) in [
        ("../.git/s", "vendor/.git", "vendor/.git", "a leading dot"),
        ("../s:t", "vendor/s:t", "vendor/s:t", "a colon"),
        (
            "../s\\u0001",
            "vendor/s\\x01",
            "vendor/s\u{1}",
            "a control or bidirectional character",
        ),
        (
            "../aux.d/s",
            "vendor/aux.d",
            "vendor/aux.d",
            "a Windows device name",
        ),
        ("../s.", "vendor/s.", "vendor/s.", "a trailing dot or space"),
        (
            "../PROGRA~1",
            "vendor/PROGRA~1",
            "vendor/PROGRA~1",
            "a short-name form",
        ),
        (
            "../s?",
            "vendor/s?",
            "vendor/s?",
            "a Windows reserved character",
        ),
    ] {
        let o = outer(path);
        refused_before_writing(
            reason,
            &dependency("o", &pin(&o.stream), "../vendor/o"),
            &[&o, &stray],
            made,
            &format!(
                "pietto fetch: error: fetch_destination: Path {created} of acme/s@1.0.0 has a \
                 name that fetch does not create: {reason}.\n"
            ),
        );
    }
    let dotted = package("d", &[(".d.pietto", "")], "");
    refused_before_writing(
        "td2-asset",
        &dependency("d", &pin(&dotted.stream), "../vendor/d"),
        &[&dotted],
        "vendor",
        "pietto fetch: error: fetch_destination: Path vendor/d/.d.pietto of acme/d@1.0.0 has a \
         name that fetch does not create: a leading dot.\n",
    );
    // A file of the package that another needs as its directory, or two of its paths that
    // differ only by case: refused before any write, naming the first path, in catalog order,
    // that cannot be created beside the others (the module beneath a file's name, wherever the
    // file is listed; the later of two spellings).
    for (name, assets, path) in [
        (
            "td4-prefix",
            vec![("m.pietto", ""), ("m.pietto/x.pietto", "")],
            "m.pietto/x.pietto",
        ),
        (
            "td4-reversed",
            vec![("m.pietto/x.pietto", ""), ("m.pietto", "")],
            "m.pietto/x.pietto",
        ),
        (
            "td4-manifest",
            vec![("pietto-package.toml/x.pietto", "")],
            "pietto-package.toml/x.pietto",
        ),
        (
            "td4-manifest-case",
            vec![("Pietto-Package.toml/x.pietto", "")],
            "Pietto-Package.toml/x.pietto",
        ),
        (
            "td4-file-case",
            vec![("A.pietto", ""), ("a.pietto", "")],
            "a.pietto",
        ),
        (
            "td4-folder-case",
            vec![("A/x.pietto", ""), ("a/y.pietto", "")],
            "a/y.pietto",
        ),
        (
            "td4-file-folder-case",
            vec![("M.pietto", ""), ("m.pietto/x.pietto", "")],
            "m.pietto/x.pietto",
        ),
        (
            "td4-sigma",
            vec![("\u{3a3}.pietto", ""), ("\u{3c2}.pietto", "")],
            "\u{3c2}.pietto",
        ),
    ] {
        let clash = package("n", &assets, "");
        refused_before_writing(
            name,
            &dependency("n", &pin(&clash.stream), "../vendor/n"),
            &[&clash],
            "vendor",
            &format!(
                "pietto fetch: error: fetch_destination: Path vendor/n/{path} could not be \
                 created.\n"
            ),
        );
    }
    // Different spellings that fold apart, and one folder shared by two modules, are placed.
    let dir = scratch("td4-distinct");
    let distinct = package(
        "n",
        &[("a/x.pietto", ""), ("a/y.pietto", ""), ("ab.pietto", "")],
        "",
    );
    project(
        &dir,
        &dependency("n", &pin(&distinct.stream), "../vendor/n"),
    );
    let streams_dir = streams(&dir, &[&distinct]);
    assert_eq!(fetch(&dir, &[&streams_dir]).0, 0);
    fs::remove_dir_all(&dir).unwrap();
    // A coordinated tamper: b's bytes and a's pin for them change together; a fails its own pin.
    let tampered_b = package("b", &[("b.pietto", "table b:\n    id: text\n")], "");
    let tampered_a = package(
        "a",
        &[("a.pietto", "table a:\n    id: int\n")],
        &dependency("b", &pin(&tampered_b.stream), "deps/b"),
    );
    let dir = scratch("tamper");
    project(&dir, &entry);
    let before = listing(&dir);
    let streams = streams(&dir, &[&tampered_b]);
    fs::write(streams.join(pin(&a.stream)), &tampered_a.stream).unwrap();
    let made = recorder();
    let (code, stdout, stderr) = fetch(&dir, &[&streams]);
    AT.set(None);
    assert!(made.borrow().is_empty(), "{:?}", made.borrow());
    assert_eq!(
        (code, stdout.as_str(), stderr),
        (
            2,
            "",
            format!(
                "pietto fetch: error: fetch_content: The stream of acme/a@1.0.0 at {} does not \
                 match its pin.\n",
                streams.to_str().unwrap()
            )
        )
    );
    assert_eq!(listing(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_bad_stream_or_location_file_creates_nothing() {
    let (a, _) = chain();
    let wanted = pin(&a.stream);
    let truncated = b"pietto-package-content-v1\0".to_vec();
    for (name, kind, problem) in [
        ("tc1", "fetch_content", " exceeds the stream size limit.\n"),
        ("tc2", "fetch_content", " does not match its pin.\n"),
        (
            "tc3",
            "fetch_content",
            " is malformed: manifest not first.\n",
        ),
        ("tl4", "fetch_location", " is not a regular file.\n"),
    ] {
        let dir = scratch(name);
        let declared = if name == "tc3" {
            pin(&truncated)
        } else {
            wanted.clone()
        };
        project(&dir, &dependency("a", &declared, "../vendor/a"));
        let before = listing(&dir);
        let streams = dir.join("streams");
        fs::create_dir(&streams).unwrap();
        let at = streams.join(&declared);
        match name {
            // Sparse: one byte over the cap, read without filling a disk.
            "tc1" => fs::File::create(&at)
                .unwrap()
                .set_len(
                    pietto_package::_project::package_stream::_PACKAGE_STREAM_BYTE_LIMIT as u64 + 1,
                )
                .unwrap(),
            "tl4" => fifo(&at),
            _ => fs::write(&at, &truncated).unwrap(),
        }
        let made = recorder();
        let (code, stdout, stderr) = fetch(&dir, &[&streams]);
        AT.set(None);
        assert!(made.borrow().is_empty(), "{name}: {:?}", made.borrow());
        let location = streams.to_str().unwrap();
        assert_eq!(
            (code, stdout.as_str(), stderr),
            (
                2,
                "",
                format!(
                    "pietto fetch: error: {kind}: The stream of acme/a@1.0.0 at {location}{problem}"
                )
            ),
            "{name}"
        );
        assert_eq!(listing(&dir), before, "{name}");
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn a_pinned_package_the_loader_refuses_prints_what_check_prints_for_it_vendored() {
    for (name, assets) in [
        ("suffix", vec![("conftest.py", "")]),
        ("own-entry", vec![("x.pietto", "")]),
    ] {
        let dependencies = if name == "own-entry" {
            dependency("y", &"0".repeat(64), "../../../outside")
        } else {
            String::new()
        };
        let mut manifest = String::from(
            "schema_version = 1\nnamespace = \"acme\"\nname = \"x\"\nversion = \"1.0.0\"\n",
        );
        for (path, _) in &assets {
            manifest.push_str(&format!(
                "\n[[assets]]\nkind = \"module_source\"\npath = \"{path}\"\n"
            ));
        }
        manifest.push_str(&dependencies);
        let bad = Package {
            stream: pack(&manifest, &assets),
            manifest,
            assets: assets
                .iter()
                .map(|(p, c)| ((*p).to_owned(), (*c).to_owned()))
                .collect(),
        };
        let entry = dependency("x", &pin(&bad.stream), "../vendor/x");
        let by_hand = scratch(&format!("{name}-by-hand"));
        project(&by_hand, &entry);
        vendor(&by_hand.join("vendor/x"), &bad);
        let expected = check_text(&by_hand);
        assert!(
            expected.starts_with("project error: "),
            "{name}: {expected}"
        );
        refused(name, &entry, &[&bad], &expected);
        fs::remove_dir_all(&by_hand).unwrap();
    }
}

#[test]
fn locations_are_checked_in_order_at_run_start() {
    let dir = scratch("locations");
    project(&dir, "");
    let missing = dir.join("missing");
    let present = dir.to_str().unwrap();
    for (locations, expected) in [
        (
            vec!["file:///streams"],
            "Location file:///streams is not a local directory or a valid https location: \
             scheme.",
        ),
        (
            vec!["https://user:pw@pkgs/s"],
            "Location https://user:pw@pkgs/s is not a local directory or a valid https \
             location: user information.",
        ),
        (
            vec![present, "https://127.0.0.1:8443/s", "file:x"],
            "Location https://127.0.0.1:8443/s is an https location; pass --ca-file.",
        ),
        (
            vec![missing.to_str().unwrap(), "file:x"],
            &format!("Location {} could not be read.", missing.to_str().unwrap()),
        ),
        (
            vec![dir.join("pietto.toml").to_str().unwrap()],
            &format!("Location {}/pietto.toml could not be read.", present),
        ),
    ] {
        // No dependency needs a location, and each is still checked.
        assert_eq!(
            fetch_with(&dir, &locations, &|| false, LIMITS),
            (
                2,
                String::new(),
                format!("pietto fetch: error: fetch_location: {expected}\n")
            ),
            "{locations:?}"
        );
    }
    // No dependency: nothing to do, nothing printed.
    assert_eq!(
        fetch_with(&dir, &[present], &|| false, LIMITS),
        (0, String::new(), String::new())
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_limits_refuse_one_past_each() {
    let (a, b) = chain();
    for (name, limits, expected) in [
        (
            "packages",
            Limits {
                packages: 1,
                ..LIMITS
            },
            "packages",
        ),
        (
            "bytes",
            Limits {
                bytes: a.stream.len() + b.stream.len() - 1,
                ..LIMITS
            },
            "bytes",
        ),
    ] {
        let dir = scratch(&format!("limit-{name}"));
        project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
        let before = listing(&dir);
        let streams = streams(&dir, &[&a, &b]);
        assert_eq!(
            fetch_with(&dir, &[streams.to_str().unwrap()], &|| false, limits),
            (
                2,
                String::new(),
                format!(
                    "pietto fetch: error: fetch_content: The project's dependencies exceed \
                     fetch's limit on {expected}.\n"
                )
            )
        );
        assert_eq!(listing(&dir), before);
        // At the limit itself the run places both.
        let at = Limits {
            packages: 2,
            bytes: a.stream.len() + b.stream.len(),
            ..LIMITS
        };
        assert_eq!(
            fetch_with(&dir, &[streams.to_str().unwrap()], &|| false, at).0,
            0
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn an_interrupt_between_packages_or_before_the_lines_removes_what_the_run_created() {
    let dir = scratch("interrupt");
    let (a, b) = chain();
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let before = listing(&dir);
    let streams = streams(&dir, &[&a, &b]);
    // Polls: a's turn, a's location, b's turn, b's location, then before and after the run-end load.
    for stop in [3, 5, 6] {
        let polls = Cell::new(0);
        let interrupted = || {
            polls.set(polls.get() + 1);
            polls.get() == stop
        };
        assert_eq!(
            fetch_with(&dir, &[streams.to_str().unwrap()], &interrupted, LIMITS),
            (2, String::new(), String::new()),
            "{stop}"
        );
        assert_eq!(polls.get(), stop);
        assert_eq!(listing(&dir), before, "{stop}");
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// A package of many modules is left between two of them, not only after the last one.
#[test]
fn an_interrupt_within_a_large_package_removes_what_the_run_created() {
    let dir = scratch("interrupt-within");
    let modules: Vec<String> = (0..200).map(|n| format!("f{n:03}/m.pietto")).collect();
    let assets: Vec<(&str, &str)> = modules.iter().map(|path| (path.as_str(), "")).collect();
    let a = package("a", &assets, "");
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let before = listing(&dir);
    let streams = streams(&dir, &[&a]);
    let written = |module: &str| dir.join("vendor/a").join(module).exists();
    let interrupted = || {
        assert!(!written(&modules[199]), "every module is written");
        written(&modules[0])
    };
    assert_eq!(
        fetch_with(&dir, &[streams.to_str().unwrap()], &interrupted, LIMITS),
        (2, String::new(), String::new())
    );
    assert_eq!(listing(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

/// The last poll follows the run-end load: a sixth poll that removes a placed module and answers
/// false leaves the load's verdict, and the lines, as they were.
#[test]
fn the_last_poll_follows_the_run_end_load() {
    let dir = scratch("last-poll");
    let (a, b) = chain();
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let streams = streams(&dir, &[&a, &b]);
    let module = dir.join("vendor/a/deps/b/b.pietto");
    let polls = Cell::new(0);
    let interrupted = || {
        polls.set(polls.get() + 1);
        if polls.get() == 6 {
            fs::remove_file(&module).unwrap();
        }
        false
    };
    let from = streams.to_str().unwrap();
    assert_eq!(
        fetch_with(&dir, &[from], &interrupted, LIMITS),
        (
            0,
            format!(
                "placed acme/b@1.0.0 at vendor/a/deps/b from {from}\n\
                 placed acme/a@1.0.0 at vendor/a from {from}\n"
            ),
            String::new()
        )
    );
    assert_eq!(polls.get(), 6);
    fs::remove_dir_all(&dir).unwrap();
}

/// This test binary, run again with only the ignored `test` and a soft `limit` of `ulimit` (the
/// child's own; this process's limits stay as they are), passes.
fn passes_under(limit: &str, test: &str) {
    let child = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("ulimit -S {limit} && exec \"$0\" \"$@\""))
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--quiet", "--test-threads=1"])
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&child.stdout);
    assert!(child.status.success(), "{}", report);
    assert!(report.contains("1 passed"), "{report}");
}

/// The descriptors a run holds do not grow with its packages: it places 100 of them with 64.
#[test]
fn a_run_holds_descriptors_independent_of_its_packages() {
    passes_under("-n 64", "tests::many_packages_under_a_low_descriptor_limit");
}

/// What a run records of each directory does not grow with the path above the package: 23,000 of
/// them below 3,500 bytes of names fit into 60 MB, where a copy of that path for each takes 80 MB.
#[cfg(target_os = "linux")] // Linux enforces RLIMIT_DATA
#[test]
fn a_run_keeps_a_long_path_above_a_package_once() {
    passes_under(
        "-d 60000",
        "tests::a_wide_package_below_long_names_under_a_low_memory_limit",
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "a child process with a low memory limit, spawned by a parent test"]
fn a_wide_package_below_long_names_under_a_low_memory_limit() {
    let dir = scratch("memory");
    let folders = "/d".repeat(44);
    let modules: Vec<String> = (0..512).map(|n| format!("{n}{folders}/m.pietto")).collect();
    let assets: Vec<(&str, &str)> = modules.iter().map(|path| (path.as_str(), "")).collect();
    let a = package("a", &assets, "");
    let above = vec!["n".repeat(250); 14].join("/");
    project(
        &dir,
        &dependency("a", &pin(&a.stream), &format!("../{above}/a")),
    );
    let before = listing(&dir);
    let streams = streams(&dir, &[&a]);
    let made = Rc::new(Cell::new(0));
    let seen = Rc::clone(&made);
    AT.set(Some(Box::new(move |_: &str| seen.set(seen.get() + 1))));
    // Polls: the package's turn, its location, then one for each 64 modules. The last of them comes
    // before the 512th module, so no load is needed.
    let polls = Cell::new(0);
    let interrupted = || {
        polls.set(polls.get() + 1);
        polls.get() == 10
    };
    let outcome = fetch_with(&dir, &[streams.to_str().unwrap()], &interrupted, LIMITS);
    AT.set(None);
    assert_eq!(outcome, (2, String::new(), String::new()));
    // The package's directory with those above it, its manifest, and 45 folders for each module.
    assert_eq!(made.get(), 15 + 1 + 511 * 46);
    assert_eq!(listing(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "a child process with a low descriptor limit, spawned by a parent test"]
fn many_packages_under_a_low_descriptor_limit() {
    let dir = scratch("descriptors");
    // The first package also holds 100 modules, each in a folder of its own.
    let folders: Vec<(String, &str)> = (0..100)
        .map(|n| (format!("f{n:03}/m{n:03}.pietto"), ""))
        .collect();
    let folders: Vec<(&str, &str)> = folders.iter().map(|(p, c)| (p.as_str(), *c)).collect();
    let packages: Vec<Package> = (0..100)
        .map(|n| {
            let module = format!("p{n:03}.pietto");
            let assets = if n == 0 {
                folders.clone()
            } else {
                vec![(module.as_str(), "")]
            };
            package(&format!("p{n:03}"), &assets, "")
        })
        .collect();
    let entries: String = packages
        .iter()
        .enumerate()
        .map(|(n, p)| {
            dependency(
                &format!("p{n:03}"),
                &pin(&p.stream),
                &format!("../vendor/p{n:03}"),
            )
        })
        .collect();
    project(&dir, &entries);
    let streams = streams(&dir, &packages.iter().collect::<Vec<_>>());
    let (code, stdout, stderr) = fetch(&dir, &[&streams]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert_eq!(stdout.lines().count(), 100);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_link_on_the_destination_path_is_the_loaders_refusal_and_nothing_is_created() {
    let dir = scratch("link");
    let outside = scratch("link-outside");
    let (a, b) = chain();
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    std::os::unix::fs::symlink(&outside, dir.join("vendor")).unwrap();
    let before = listing(&dir);
    let expected = check_text(&dir);
    assert!(expected.starts_with("project error: "), "{expected}");
    let streams = streams(&dir, &[&a, &b]);
    assert_eq!(fetch(&dir, &[&streams]), (2, String::new(), expected));
    assert_eq!(listing(&dir), before);
    assert!(listing(&outside).is_empty(), "nothing outside the root");
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&outside).unwrap();
}

/// Swaps `vendor/a` right after fetch makes it, by `swap(vendor, target)`.
fn race(name: &str, swap: fn(&Path, &Path)) -> (PathBuf, PathBuf, (i64, String, String)) {
    let dir = scratch(name);
    let outside = scratch(&format!("{name}-outside"));
    let (a, b) = chain();
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let streams = streams(&dir, &[&a, &b]);
    let (vendor, target) = (dir.join("vendor"), outside.clone());
    AT.set(Some(Box::new(move |path: &str| {
        if path == "vendor/a" {
            swap(&vendor, &target);
        }
    })));
    let outcome = fetch(&dir, &[&streams]);
    AT.set(None);
    (dir, outside, outcome)
}

#[test]
fn a_mount_swapped_for_a_link_mid_write_creates_nothing_outside_the_root() {
    let (dir, outside, outcome) = race("race-link", |vendor, target| {
        fs::rename(vendor.join("a"), vendor.join("moved")).unwrap();
        std::os::unix::fs::symlink(target, vendor.join("a")).unwrap();
    });
    assert_eq!(
        outcome,
        (
            2,
            String::new(),
            "pietto fetch: error: fetch_destination: Path vendor/a changed while fetch wrote it.\n"
                .to_owned()
                + &left(&["vendor/a", "vendor"])
        )
    );
    assert!(listing(&outside).is_empty(), "nothing outside the root");
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&outside).unwrap();
}

#[test]
fn a_mount_swapped_for_another_directory_mid_write_keeps_every_write_inside_the_root() {
    let (dir, outside, outcome) = race("race-directory", |vendor, _| {
        fs::rename(vendor.join("a"), vendor.join("moved")).unwrap();
        fs::create_dir(vendor.join("a")).unwrap();
    });
    // The package lands in the directory now at vendor/a, beneath the root, and verifies.
    assert_eq!(outcome.0, 0, "{outcome:?}");
    assert!(dir.join("vendor/a/deps/b/sub/c.pietto").is_file());
    assert!(listing(&outside).is_empty(), "nothing outside the root");
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&outside).unwrap();
}

/// Cleanup leaves, and names, an entry of the run's that another writer replaced: with a new
/// file, or with a link to the run's own file moved aside (which a following `statat` would take
/// for the run's own).
#[test]
fn cleanup_leaves_and_names_an_entry_that_is_no_longer_its_own() {
    for replacement in ["file", "link"] {
        let dir = scratch(&format!("cleanup-identity-{replacement}"));
        let (a, b) = chain();
        let c = package("c", &[("c.pietto", "")], "");
        let entries = format!(
            "{}{}",
            dependency("a", &pin(&a.stream), "../vendor/a"),
            dependency("c", &pin(&c.stream), "../vendor/c")
        );
        project(&dir, &entries);
        // c's stream is in no location: TL1 once a and b are placed.
        let streams = streams(&dir, &[&a, &b]);
        let file = dir.join("vendor/a/a.pietto");
        AT.set(Some(Box::new(move |path: &str| {
            if path == "vendor/a/deps" {
                let aside = file.with_file_name("aside");
                if replacement == "file" {
                    // A new inode, made before the old one is freed, so its number differs.
                    fs::write(&aside, "theirs").unwrap();
                    fs::rename(&aside, &file).unwrap();
                } else {
                    fs::rename(&file, &aside).unwrap();
                    std::os::unix::fs::symlink("aside", &file).unwrap();
                }
            }
        })));
        let outcome = fetch(&dir, &[&streams]);
        AT.set(None);
        assert_eq!(
            outcome,
            (
                2,
                String::new(),
                "pietto fetch: error: fetch_location: No --from location and no source holds the \
                 pinned stream of acme/c@1.0.0.\n"
                    .to_owned()
                    + &left(&["vendor/a/a.pietto", "vendor/a", "vendor"])
            ),
            "{replacement}"
        );
        let left = fs::symlink_metadata(dir.join("vendor/a/a.pietto")).unwrap();
        assert_eq!(left.is_symlink(), replacement == "link");
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// What another writer puts into a file of this run, or into a new file at its name, which some
/// file systems give the old one's inode number, is not this run's to remove: right after the
/// run wrote it as well as later. Later that shows even where the size and the time are the same.
#[test]
fn cleanup_leaves_and_names_a_file_that_was_written_later() {
    for (moment, again, same_size) in [
        ("vendor/a/a.pietto", false, false),
        ("vendor/a/a.pietto", true, false),
        ("vendor/a/deps", false, false),
        ("vendor/a/deps", true, false),
        ("vendor/a/deps", false, true),
        ("vendor/a/deps", true, true),
    ] {
        let case = format!("{moment} {again} {same_size}");
        let dir = scratch("cleanup-later");
        let (a, b) = chain();
        let c = package("c", &[("c.pietto", "")], "");
        let entries = format!(
            "{}{}",
            dependency("a", &pin(&a.stream), "../vendor/a"),
            dependency("c", &pin(&c.stream), "../vendor/c")
        );
        project(&dir, &entries);
        // c's stream is in no location: TL1 once a and b are placed.
        let streams = streams(&dir, &[&a, &b]);
        let file = dir.join("vendor/a/a.pietto");
        let size = if same_size { a.assets[0].1.len() } else { 7 };
        let (theirs, text) = (file.clone(), "#".repeat(size));
        let written = text.clone();
        AT.set(Some(Box::new(move |path: &str| {
            if path == moment {
                let time = fs::metadata(&theirs).unwrap().modified().unwrap();
                // Some kernels advance the times of files only every few milliseconds.
                std::thread::sleep(Duration::from_millis(50));
                if again {
                    fs::remove_file(&theirs).unwrap();
                }
                fs::write(&theirs, &written).unwrap();
                let file = fs::File::options().write(true).open(&theirs).unwrap();
                file.set_modified(time).unwrap();
            }
        })));
        let (code, _, stderr) = fetch(&dir, &[&streams]);
        AT.set(None);
        assert_eq!(code, 2, "{case}");
        assert_eq!(
            named_left(&stderr),
            ["vendor/a/a.pietto", "vendor/a", "vendor"],
            "{case}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), text, "{case}");
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// What is still as the run made it, and cannot be removed, holds nothing of anyone else: TD6.
#[test]
fn cleanup_names_an_entry_of_its_own_that_it_cannot_remove() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("cleanup-denied");
    let (a, _) = chain();
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    // b's stream is in no location: TL1 once a is placed.
    let streams = streams(&dir, &[&a]);
    let vendor = dir.join("vendor");
    let closed = vendor.clone();
    AT.set(Some(Box::new(move |path: &str| {
        if path == "vendor/a/a.pietto" {
            fs::set_permissions(&closed, fs::Permissions::from_mode(0o555)).unwrap();
        }
    })));
    let outcome = fetch(&dir, &[&streams]);
    AT.set(None);
    fs::set_permissions(&vendor, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        outcome,
        (
            2,
            String::new(),
            "pietto fetch: error: fetch_location: No --from location and no source holds the \
             pinned stream of acme/b@1.0.0.\n\
             pietto fetch: error: fetch_destination: Fetch could not remove vendor/a, which it \
             created; remove it by hand.\n"
                .to_owned()
                + &left(&["vendor"])
        )
    );
    assert_eq!(listing(&vendor), ["a"]);
    fs::remove_dir_all(&dir).unwrap();
}

/// A file that another writer puts at a module's name before fetch creates it (a hard link to
/// a file of the user's) is never written through: TD3, and the user's bytes are unchanged.
#[test]
fn a_file_planted_at_a_modules_name_is_never_written_through() {
    let dir = scratch("planted");
    let (a, b) = chain();
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let streams = streams(&dir, &[&a, &b]);
    let mine = dir.join("mine.txt");
    fs::write(&mine, "the user's own bytes\n").unwrap();
    let (root, target) = (dir.clone(), mine.clone());
    AT.set(Some(Box::new(move |path: &str| {
        if path == "vendor/a" {
            fs::hard_link(&target, root.join("vendor/a/a.pietto")).unwrap();
        }
    })));
    let outcome = fetch(&dir, &[&streams]);
    AT.set(None);
    assert_eq!(fs::read_to_string(&mine).unwrap(), "the user's own bytes\n");
    assert_eq!(
        outcome,
        (
            2,
            String::new(),
            "pietto fetch: error: fetch_destination: Path vendor/a/a.pietto changed while fetch \
             wrote it.\n"
                .to_owned()
                + &left(&["vendor/a", "vendor"])
        )
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// A folder the run made for one module, swapped by another writer before a later module of
/// that folder is written (for a link out of the root, a link to the folder itself, or a
/// directory of the writer's own): TD3, and the later module is written nowhere, neither
/// outside the root nor into a directory the run did not make.
#[test]
fn a_made_folder_swapped_before_its_next_module_is_never_written_through() {
    for replacement in ["link", "own-link", "directory"] {
        let dir = scratch(&format!("folder-{replacement}"));
        let outside = scratch(&format!("folder-{replacement}-outside"));
        let n = package(
            "n",
            &[("f/x.pietto", ""), ("g/z.pietto", ""), ("f/y.pietto", "")],
            "",
        );
        project(&dir, &dependency("n", &pin(&n.stream), "../vendor/n"));
        let streams = streams(&dir, &[&n]);
        let (root, target) = (dir.clone(), outside.clone());
        AT.set(Some(Box::new(move |path: &str| {
            if path == "vendor/n/g" {
                let f = root.join("vendor/n/f");
                fs::rename(&f, root.join("vendor/n/aside")).unwrap();
                match replacement {
                    "link" => std::os::unix::fs::symlink(&target, &f).unwrap(),
                    // A link to the run's own folder, moved aside: still never followed.
                    "own-link" => std::os::unix::fs::symlink("aside", &f).unwrap(),
                    _ => {
                        fs::create_dir(&f).unwrap();
                        fs::write(f.join("theirs.txt"), "theirs").unwrap();
                    }
                }
            }
        })));
        let outcome = fetch(&dir, &[&streams]);
        AT.set(None);
        // Cleanup cannot reach x through a link, so it is named; beneath the other writer's
        // directory nothing is at x's path, so nothing names it. Either way x stays aside.
        let x = if replacement != "directory" {
            left(&["vendor/n/f/x.pietto"])
        } else {
            String::new()
        };
        assert_eq!(
            outcome,
            (
                2,
                String::new(),
                format!(
                    "pietto fetch: error: fetch_destination: Path vendor/n/f changed while fetch \
                     wrote it.\n\
                     {x}{}",
                    left(&["vendor/n/f", "vendor/n", "vendor"])
                )
            ),
            "{replacement}"
        );
        let mut stays = vec!["n", "n/aside", "n/aside/x.pietto", "n/f"];
        if replacement == "directory" {
            stays.push("n/f/theirs.txt");
            let theirs = fs::read_to_string(dir.join("vendor/n/f/theirs.txt")).unwrap();
            assert_eq!(theirs, "theirs");
        }
        assert_eq!(listing(&dir.join("vendor")), stays, "{replacement}");
        assert!(
            listing(&outside).is_empty(),
            "{replacement}: nothing outside the root"
        );
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }
}

const LEFT: [&str; 2] = [
    "pietto fetch: error: fetch_destination: Fetch left ",
    ", which another program may have changed; look at it before you remove it.\n",
];

/// The lines of a cleanup that leaves `paths`, where another program's bytes can be.
fn left(paths: &[&str]) -> String {
    paths.iter().map(|&path| LEFT.join(path)).collect()
}

/// The paths that such lines in `stderr` name, in order.
fn named_left(stderr: &str) -> Vec<&str> {
    stderr
        .split_inclusive('\n')
        .filter_map(|line| line.strip_prefix(LEFT[0])?.strip_suffix(LEFT[1]))
        .collect()
}

/// A directory the run made above b's mount (`vendor/a/deps`), moved away by another writer
/// before b's last module is written, with nothing, a link out of the root or to where it went, a
/// file or a directory of the writer's own left at its name. The loader refuses the project and
/// nothing outside the root changes. What the run made beneath the moved directory stays where it
/// went; it is named, by the paths the run created it at, only where a link or a file on the way
/// keeps cleanup from reaching those paths.
#[test]
fn entries_another_writer_moves_stay_where_they_went() {
    let beneath = [
        "vendor/a/deps/b/sub/c.pietto",
        "vendor/a/deps/b/sub",
        "vendor/a/deps/b/b.pietto",
        "vendor/a/deps/b/pietto-package.toml",
        "vendor/a/deps/b",
    ];
    let above = ["vendor/a/deps", "vendor/a", "vendor"];
    let unreachable: Vec<&str> = beneath.iter().chain(&above).copied().collect();
    for (replacement, named) in [
        ("nothing", Vec::new()),
        ("link", unreachable.clone()),
        ("own-link", unreachable.clone()),
        ("file", unreachable.clone()),
        ("directory", above.to_vec()),
    ] {
        let dir = scratch(&format!("moved-{replacement}"));
        let outside = scratch(&format!("moved-{replacement}-outside"));
        fs::write(outside.join("c.pietto"), "outside").unwrap();
        let (a, b) = chain();
        project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
        let streams = streams(&dir, &[&a, &b]);
        let (root, target) = (dir.clone(), outside.clone());
        AT.set(Some(Box::new(move |path: &str| {
            if path == "vendor/a/deps/b/sub" {
                let deps = root.join("vendor/a/deps");
                fs::rename(&deps, root.join("aside")).unwrap();
                match replacement {
                    "link" => std::os::unix::fs::symlink(&target, &deps).unwrap(),
                    "own-link" => std::os::unix::fs::symlink("../../aside", &deps).unwrap(),
                    "file" => fs::write(&deps, "theirs").unwrap(),
                    "directory" => fs::create_dir(&deps).unwrap(),
                    _ => {}
                }
            }
        })));
        let (code, stdout, stderr) = fetch(&dir, &[&streams]);
        AT.set(None);
        assert_eq!((code, stdout.as_str()), (2, ""), "{replacement}");
        assert!(
            stderr.starts_with("project error: "),
            "{replacement}: {stderr}"
        );
        assert_eq!(named_left(&stderr), named, "{replacement}");
        assert_eq!(
            listing(&dir.join("aside")),
            [
                "b",
                "b/b.pietto",
                "b/pietto-package.toml",
                "b/sub",
                "b/sub/c.pietto"
            ],
            "{replacement}: left where it went"
        );
        assert_eq!(listing(&outside), ["c.pietto"], "{replacement}");
        let canary = fs::read_to_string(outside.join("c.pietto")).unwrap();
        assert_eq!(canary, "outside", "{replacement}");
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }
}

/// The package `n` with `assets`, its stream under `dir`, and the `--from` text.
fn one(dir: &Path, assets: &[(&str, &str)]) -> (PathBuf, String) {
    let n = package("n", assets, "");
    project(dir, &dependency("n", &pin(&n.stream), "../vendor/n"));
    let streams = streams(dir, &[&n]);
    let from = streams.to_str().unwrap().to_owned();
    (streams, from)
}

/// p84-v4's V4-1: a nested folder shared by two modules is placed: each reopen walks the folder
/// chain from the folder's own parent.
#[test]
fn a_nested_folder_shared_by_two_modules_is_placed() {
    let dir = scratch("nested-shared");
    let (streams, from) = one(&dir, &[("a/b/x.pietto", ""), ("a/b/y.pietto", "")]);
    assert_eq!(
        fetch(&dir, &[&streams]),
        (
            0,
            format!("placed acme/n@1.0.0 at vendor/n from {from}\n"),
            String::new()
        )
    );
    assert_eq!(
        listing(&dir.join("vendor/n")),
        [
            "a",
            "a/b",
            "a/b/x.pietto",
            "a/b/y.pietto",
            "pietto-package.toml"
        ]
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// p84-v4's V4-3: a top-level folder spelled as a nested one (`b` beside `a/b`) never stands in
/// for it.
#[test]
fn a_folder_named_as_a_nested_one_is_its_own() {
    let dir = scratch("same-name");
    let (streams, from) = one(
        &dir,
        &[
            ("a/b/x.pietto", ""),
            ("b/z.pietto", ""),
            ("a/b/y.pietto", ""),
        ],
    );
    assert_eq!(
        fetch(&dir, &[&streams]),
        (
            0,
            format!("placed acme/n@1.0.0 at vendor/n from {from}\n"),
            String::new()
        )
    );
    assert_eq!(
        listing(&dir.join("vendor/n")),
        [
            "a",
            "a/b",
            "a/b/x.pietto",
            "a/b/y.pietto",
            "b",
            "b/z.pietto",
            "pietto-package.toml"
        ]
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// The request head a GET of `pin` under `path` sends to 127.0.0.1 at `port`.
fn get_line(path: &str, pin: &str, host: &str) -> String {
    format!(
        "GET {path}/{pin} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: identity\r\n\
         Connection: close\r\nUser-Agent: pietto\r\n\r\n"
    )
}

#[test]
fn https_places_the_chain_as_vendored_by_hand() {
    let (a, b) = chain();
    let vendored = scratch("https-vendored");
    project(&vendored, &dependency("a", &pin(&a.stream), "../vendor/a"));
    vendor(&vendored.join("vendor/a"), &a);
    vendor(&vendored.join("vendor/a/deps/b"), &b);
    let dir = scratch("https");
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let replies = vec![
        Reply::Send(ok(&a.stream), true),
        Reply::Send(ok(&b.stream), false),
    ];
    let (port, server) = serve("server", replies);
    let location = format!("https://127.0.0.1:{port}/streams");
    assert_eq!(
        fetch_https(&dir, &[&location], false, &unused(), LIMITS),
        (
            0,
            format!(
                "placed acme/b@1.0.0 at vendor/a/deps/b from {location}\n\
                 placed acme/a@1.0.0 at vendor/a from {location}\n"
            ),
            String::new()
        )
    );
    let host = format!("127.0.0.1:{port}");
    assert_eq!(
        server.join().unwrap().requests,
        [
            get_line("/streams", &pin(&a.stream), &host),
            get_line("/streams", &pin(&b.stream), &host)
        ]
    );
    for path in listing(&vendored) {
        let (here, there) = (dir.join(&path), vendored.join(&path));
        assert_eq!(here.is_dir(), there.is_dir(), "{path}");
        if there.is_file() {
            assert_eq!(fs::read(here).unwrap(), fs::read(there).unwrap(), "{path}");
        }
    }
    assert_eq!(listing(&dir), listing(&vendored));
    assert_eq!(check_text(&dir), "");
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&vendored).unwrap();
}

#[test]
fn a_404_or_410_moves_on_and_any_other_status_stops_the_run() {
    let (a, b) = chain();
    for (status, gets, stop) in [
        ("404 Not Found", 2, None),
        ("410 Gone", 2, None),
        ("302 Found", 1, Some("answered HTTP status 302")),
        (
            "500 Internal Server Error",
            1,
            Some("answered HTTP status 500"),
        ),
    ] {
        let dir = scratch("https-status");
        project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
        let before = listing(&dir);
        let streams = streams(&dir, &[&a, &b]);
        let answer = format!("HTTP/1.1 {status}\r\nLocation: /elsewhere\r\n\r\n").into_bytes();
        let replies = (0..gets)
            .map(|_| Reply::Send(answer.clone(), true))
            .collect();
        let (port, server) = serve("server", replies);
        let location = format!("https://127.0.0.1:{port}");
        let local = streams.to_str().unwrap();
        let got = fetch_https(&dir, &[&location, local], false, &unused(), LIMITS);
        let expected = match stop {
            None => (
                0,
                format!(
                    "placed acme/b@1.0.0 at vendor/a/deps/b from {local}\n\
                     placed acme/a@1.0.0 at vendor/a from {local}\n"
                ),
                String::new(),
            ),
            Some(text) => (
                2,
                String::new(),
                format!(
                    "pietto fetch: error: fetch_transport: {location} {text} for acme/a@1.0.0.\n"
                ),
            ),
        };
        assert_eq!(got, expected, "{status}");
        if stop.is_some() {
            assert_eq!(listing(&dir), before);
        }
        assert_eq!(server.join().unwrap().requests.len(), gets);
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// A project whose root declares `a` with `source` (and `b` beneath it), streams in `streams`.
fn sourced(dir: &Path, source: &str) -> (Package, Package) {
    let (a, b) = chain();
    let entry = dependency("a", &pin(&a.stream), "../vendor/a");
    project(dir, &format!("{entry}source = \"{source}\"\n"));
    (a, b)
}

#[test]
fn sources_are_followed_only_with_sources_and_after_every_cli_location() {
    let names = Arc::new(Mutex::new(Vec::new()));
    // Without --sources: TL6, nothing resolved or contacted.
    let dir = scratch("sources-off");
    let (a, b) = sourced(&dir, "https://elsewhere.invalid/streams");
    let empty = dir.join("empty");
    fs::create_dir(&empty).unwrap();
    let before = listing(&dir);
    assert_eq!(
        fetch_https(
            &dir,
            &[empty.to_str().unwrap()],
            false,
            &loopback(1, &names),
            LIMITS
        ),
        (
            2,
            String::new(),
            "pietto fetch: error: fetch_location: acme/a@1.0.0 is in no --from location; pass \
             --sources to fetch it from its source https://elsewhere.invalid/streams.\n"
                .to_owned()
        )
    );
    assert_eq!(listing(&dir), before);
    // A CLI location that holds the stream wins: the source is never resolved.
    let all = streams(&dir, &[&a, &b]);
    assert_eq!(
        fetch_https(
            &dir,
            &[all.to_str().unwrap()],
            true,
            &loopback(1, &names),
            LIMITS
        )
        .0,
        0
    );
    assert!(names.lock().unwrap().is_empty());
    fs::remove_dir_all(&dir).unwrap();

    // With --sources, after the empty CLI location: the source, by name on port 443, which the
    // test resolver sends to the loopback server; b, which declares no source, from the CLI
    // location after it.
    let dir = scratch("sources-on");
    let (a, b) = sourced(&dir, "https://elsewhere.invalid/streams");
    let streams = streams(&dir, &[&b]);
    let local = streams.to_str().unwrap();
    let (port, server) = serve("elsewhere", vec![Reply::Send(ok(&a.stream), true)]);
    assert_eq!(
        fetch_https(&dir, &[local], true, &loopback(port, &names), LIMITS),
        (
            0,
            format!(
                "placed acme/b@1.0.0 at vendor/a/deps/b from {local}\n\
                 placed acme/a@1.0.0 at vendor/a from https://elsewhere.invalid/streams\n"
            ),
            String::new()
        )
    );
    assert_eq!(*names.lock().unwrap(), ["elsewhere.invalid"]);
    assert_eq!(
        server.join().unwrap().requests,
        [get_line("/streams", &pin(&a.stream), "elsewhere.invalid")]
    );
    // A source that answers 404 is the last location: TL1.
    fs::remove_dir_all(dir.join("vendor")).unwrap();
    let answer = b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec();
    let (port, server) = serve("elsewhere", vec![Reply::Send(answer, true)]);
    assert_eq!(
        fetch_https(&dir, &[local], true, &loopback(port, &names), LIMITS),
        (
            2,
            String::new(),
            "pietto fetch: error: fetch_location: No --from location and no source holds the \
             pinned stream of acme/a@1.0.0.\n"
                .to_owned()
        )
    );
    server.join().unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_source_names_only_a_dns_name_on_the_default_port() {
    for source in [
        "https://127.0.0.1/streams",
        "https://elsewhere.invalid:8443/streams",
        "https://localhost/streams",
    ] {
        let names = Arc::new(Mutex::new(Vec::new()));
        let dir = scratch("source-host");
        sourced(&dir, source);
        let empty = dir.join("empty");
        fs::create_dir(&empty).unwrap();
        let before = listing(&dir);
        let check = check_text(&dir);
        assert!(
            check.contains("source is not a valid https location"),
            "{check}"
        );
        assert_eq!(
            fetch_https(
                &dir,
                &[empty.to_str().unwrap()],
                true,
                &loopback(1, &names),
                LIMITS
            ),
            (2, String::new(), check)
        );
        assert_eq!(listing(&dir), before);
        assert!(names.lock().unwrap().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn transport_failures_name_the_location_or_host_and_create_nothing() {
    let (a, b) = chain();
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let early = b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc".to_vec();
    let short = Limits {
        stream: Duration::from_millis(300),
        ..LIMITS
    };
    for (certificate, reply, by_name, limits, expected) in [
        (
            "server",
            None,
            true,
            LIMITS,
            "Fetch could not resolve elsewhere.invalid for acme/a@1.0.0.",
        ),
        (
            "server",
            None,
            false,
            LIMITS,
            "Fetch could not connect to 127.0.0.1 for acme/a@1.0.0.",
        ),
        (
            "other_ip",
            Some(Reply::Send(ok(&a.stream), true)),
            false,
            LIMITS,
            "TLS with 127.0.0.1 failed for acme/a@1.0.0: certificate.",
        ),
        (
            "server",
            Some(Reply::Send(early, true)),
            false,
            LIMITS,
            "{URL} sent a malformed response for acme/a@1.0.0: incomplete body.",
        ),
        (
            "server",
            Some(Reply::Silent),
            false,
            short,
            "{URL} did not finish within fetch's time limit for acme/a@1.0.0.",
        ),
    ] {
        let dir = scratch("https-failure");
        project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
        let before = listing(&dir);
        let streams = streams(&dir, &[&a, &b]);
        let server = reply.map(|reply| serve(certificate, vec![reply]));
        let port = server.as_ref().map_or(closed, |(port, _)| *port);
        let host = if by_name {
            "elsewhere.invalid"
        } else {
            "127.0.0.1"
        };
        let location = format!("https://{host}:{port}/streams");
        let names = Arc::new(Mutex::new(Vec::new()));
        let resolve: Resolve = Arc::new(|_, _| Err(std::io::ErrorKind::NotFound.into()));
        let resolve = if by_name {
            resolve
        } else {
            loopback(port, &names)
        };
        let local = streams.to_str().unwrap();
        assert_eq!(
            fetch_https(&dir, &[&location, local], false, &resolve, limits),
            (
                2,
                String::new(),
                format!(
                    "pietto fetch: error: fetch_transport: {}\n",
                    expected.replace("{URL}", &location)
                )
            )
        );
        assert_eq!(listing(&dir), before);
        if let Some((_, server)) = server {
            server.join().unwrap();
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn the_deadlines_bind_network_waits_only() {
    let (a, b) = chain();
    let dir = scratch("deadline");
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let streams = streams(&dir, &[&a, &b]);
    let local = streams.to_str().unwrap();
    // A run past its deadline still places from local directories.
    let over = Limits {
        run: Duration::ZERO,
        ..LIMITS
    };
    assert_eq!(fetch_https(&dir, &[local], false, &unused(), over).0, 0);
    fs::remove_dir_all(dir.join("vendor")).unwrap();
    // The first network wait after it is TT6, before any connection.
    let location = "https://127.0.0.1:9/streams";
    assert_eq!(
        fetch_https(&dir, &[location, local], false, &unused(), over),
        (
            2,
            String::new(),
            format!(
                "pietto fetch: error: fetch_transport: {location} did not finish within fetch's \
                 time limit for acme/a@1.0.0.\n"
            )
        )
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_interrupt_during_a_get_removes_what_the_run_created() {
    let (a, _) = chain();
    let dir = scratch("https-interrupt");
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let before = listing(&dir);
    let streams = streams(&dir, &[&a]);
    let local = streams.to_str().unwrap();
    // a comes from the local directory; b's GET finds the server silent after the handshake,
    // and the interrupt answers true once that GET has resolved its host.
    let (port, server) = serve("elsewhere", vec![Reply::Silent]);
    let location = format!("https://elsewhere.invalid:{port}");
    let names = Arc::new(Mutex::new(Vec::new()));
    let resolve = loopback(port, &names);
    let interrupted = || !names.lock().unwrap().is_empty();
    let request = FetchRequest {
        ca_file: Some(PyStr::from(ca_file("ca.crt"))),
        ..request(&dir, &[local, &location])
    };
    assert_eq!(
        run_request(&request, &interrupted, &resolve, LIMITS),
        (2, String::new(), String::new())
    );
    assert_eq!(listing(&dir), before);
    server.join().unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_ca_file_is_read_at_run_start_before_the_project() {
    let dir = scratch("ca-file");
    let missing = dir.join("missing.crt");
    let empty = dir.join("empty.crt");
    fs::write(&empty, b"").unwrap();
    for (file, reason) in [
        (&missing, "read"),
        (&empty, "no certificate"),
        (&dir, "read"),
    ] {
        let request = FetchRequest {
            ca_file: Some(PyStr::from(file.to_str().unwrap())),
            ..request(&dir.join("no-project"), &[])
        };
        assert_eq!(
            run_request(&request, &|| false, &unused(), LIMITS),
            (
                2,
                String::new(),
                format!(
                    "pietto fetch: error: fetch_transport: CA file {} is unusable: {reason}.\n",
                    file.to_str().unwrap()
                )
            )
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// Nothing that fetch creates lies deeper than 64 names. A manifest of 1 MB can name one module, or
/// one dependency's directory, below 500,000 others: they are refused before their number costs.
#[test]
fn a_path_of_more_than_64_names_is_refused() {
    let b = package("b", &[("b.pietto", "")], "");
    for module in [true, false] {
        // `vendor/a`, the folders and the file make 64, 65 and many more names.
        for folders in [61, 62, 500_000] {
            let deep = vec!["d"; folders].join("/");
            let (name, a) = if module {
                let path = format!("{deep}/a.pietto");
                ("a", package("a", &[(&path, "")], ""))
            } else {
                let declared = dependency("b", &pin(&b.stream), &deep);
                ("b", package("a", &[("a.pietto", "")], &declared))
            };
            let dir = scratch(&format!("deep-{module}-{folders}"));
            project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
            let before = listing(&dir);
            let (code, _, stderr) = fetch(&dir, &[&streams(&dir, &[&a, &b])]);
            let path = format!("vendor/a/{deep}/{name}.pietto");
            if folders == 61 {
                assert_eq!((code, stderr.as_str()), (0, ""));
                assert!(dir.join(path).is_file());
            } else {
                let names: Vec<&str> = path.split('/').take(65).collect();
                let expected = format!(
                    "pietto fetch: error: fetch_destination: Path {} of acme/{name}@1.0.0 has a \
                     name that fetch does not create: a place deeper than 64 names.\n",
                    names.join("/")
                );
                assert_eq!((code, stderr), (2, expected));
                assert_eq!(listing(&dir), before);
            }
            fs::remove_dir_all(&dir).unwrap();
        }
    }
}

/// No load could open a path of 4096 bytes: it is refused before anything is created, although
/// each of its names is short enough.
#[test]
fn a_path_that_no_load_can_open_is_refused() {
    for (folders, placed) in [(3, true), (17, false)] {
        let dir = scratch(&format!("long-path-{folders}"));
        let long = vec!["d".repeat(250); folders].join("/");
        let path = format!("{long}/a.pietto");
        let a = package("a", &[(&path, "")], "");
        project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
        let before = listing(&dir);
        let streams = streams(&dir, &[&a]);
        let made = recorder();
        let (code, _, stderr) = fetch(&dir, &[&streams]);
        AT.set(None);
        if placed {
            assert_eq!((code, stderr.as_str()), (0, ""));
            assert!(dir.join("vendor/a").join(path).is_file());
        } else {
            let expected = format!(
                "pietto fetch: error: fetch_destination: Path vendor/a/{long} could not be \
                 created.\n"
            );
            assert_eq!((code, stderr), (2, expected));
            assert!(made.borrow().is_empty());
            assert_eq!(listing(&dir), before);
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// A project of `schema_version = 3` can declare packages, so a run that places none is no success:
/// it ends as `check --project` does.
#[test]
fn a_schema_3_project_is_refused_as_check_refuses_it() {
    let dir = scratch("schema-3");
    let (a, _) = chain();
    project(&dir, &dependency("a", &pin(&a.stream), "../vendor/a"));
    let config = dir.join("pietto.toml");
    let text = fs::read_to_string(&config).unwrap();
    let text = text.replace("schema_version = 4", "schema_version = 3");
    fs::write(&config, text.replace("\n[capability_environment]\n", "")).unwrap();
    let before = listing(&dir);
    let project = PyStr::from(dir.to_str().unwrap());
    let (_, _, checked) =
        cli::capture(|| cli::_run_project_check(&project, cli::_FORMAT_TEXT, &[]));
    let checked = String::from_utf8(checked).unwrap();
    assert!(checked.starts_with("project error: config_schema: "));
    assert!(checked.ends_with(" once converted to schema_version 4. (path: pietto.toml)\n"));
    assert_eq!(
        fetch(&dir, &[&streams(&dir, &[&a])]),
        (2, String::new(), checked)
    );
    assert_eq!(listing(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}
