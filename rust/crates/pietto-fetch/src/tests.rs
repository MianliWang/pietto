//! The run end to end on temporary package-root projects (draft J2, addendum J2): placement,
//! rerun, refusals with their exact texts and nothing created or left, cleanup, the limits, the
//! interrupt and race witnesses through the crate's own write seam. Every fixture is written as
//! bytes; nothing contacts a host.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pietto_cli_core::cli::{self, Chunk, FetchRequest};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_compilation::load_package_compilation;
use pietto_package::py::StrOrPath;
use pyvalue::PyStr;
use sha2::{Digest as _, Sha256};

use crate::walk::{AT, LIMITS, Limits};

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
            Chunk::Bytes(..) => unreachable!("fetch writes text"),
        }
    }
    (stdout, stderr)
}

fn request(dir: &Path, locations: &[&str]) -> FetchRequest {
    FetchRequest {
        project: dir.to_path_buf(),
        locations: locations.iter().map(|text| PyStr::from(*text)).collect(),
    }
}

fn fetch_with(
    dir: &Path,
    locations: &[&str],
    interrupted: &dyn Fn() -> bool,
    limits: Limits,
) -> (i64, String, String) {
    let request = request(dir, locations);
    let (code, stdout, stderr) = cli::capture(|| crate::walk::run(&request, interrupted, limits));
    let (stdout, stderr) = text(vec![Chunk::Text(stdout), Chunk::Stderr(stderr)]);
    (code, stdout, stderr)
}

fn fetch(dir: &Path, locations: &[&Path]) -> (i64, String, String) {
    let locations: Vec<&str> = locations
        .iter()
        .map(|path| path.to_str().unwrap())
        .collect();
    let (code, chunks) = crate::run(&request(dir, &locations), &|| false);
    let (stdout, stderr) = text(chunks);
    (code, stdout, stderr)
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
    rustix::fs::mknodat(
        rustix::fs::CWD,
        path,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o600),
        0,
    )
    .unwrap();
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

/// Records each directory the run makes: the seam fires after every `mkdirat`.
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
    // Polls: a's turn, a's location, b's turn, b's location, then once after the run-end load.
    for stop in [3, 5] {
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

/// The last poll follows the run-end load: a fifth poll that removes a placed module and answers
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
        if polls.get() == 5 {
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
    assert_eq!(polls.get(), 5);
    fs::remove_dir_all(&dir).unwrap();
}

/// The descriptors a run holds do not grow with its packages: this test binary, run again with
/// only [`many_packages_under_a_low_descriptor_limit`] and a soft `RLIMIT_NOFILE` of 64 (the
/// child's own; this process's limits stay as they are), places 100 packages.
#[test]
fn a_run_holds_descriptors_independent_of_its_packages() {
    let child = std::process::Command::new("sh")
        .args(["-c", "ulimit -S -n 64 && exec \"$0\" \"$@\""])
        .arg(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::many_packages_under_a_low_descriptor_limit",
            "--ignored",
            "--quiet",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&child.stdout);
    assert!(child.status.success(), "{}", report);
    assert!(report.contains("1 passed"), "{report}");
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
            "pietto fetch: error: fetch_destination: Path vendor/a changed while fetch wrote it.\n\
             pietto fetch: error: fetch_destination: Fetch could not remove vendor/a, which it \
             created; remove it by hand.\n\
             pietto fetch: error: fetch_destination: Fetch could not remove vendor, which it \
             created; remove it by hand.\n"
                .to_owned()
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
                 pinned stream of acme/c@1.0.0.\n\
                 pietto fetch: error: fetch_destination: Fetch could not remove vendor/a/a.pietto, \
                 which it created; remove it by hand.\n\
                 pietto fetch: error: fetch_destination: Fetch could not remove vendor/a, which it \
                 created; remove it by hand.\n\
                 pietto fetch: error: fetch_destination: Fetch could not remove vendor, which it \
                 created; remove it by hand.\n"
                    .to_owned()
            ),
            "{replacement}"
        );
        let left = fs::symlink_metadata(dir.join("vendor/a/a.pietto")).unwrap();
        assert_eq!(left.is_symlink(), replacement == "link");
        fs::remove_dir_all(&dir).unwrap();
    }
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
             wrote it.\n\
             pietto fetch: error: fetch_destination: Fetch could not remove vendor/a, which it \
             created; remove it by hand.\n\
             pietto fetch: error: fetch_destination: Fetch could not remove vendor, which it \
             created; remove it by hand.\n"
                .to_owned()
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
        // Cleanup cannot reach x through a link, so TD6 names it; beneath the other writer's
        // directory nothing is at x's path, so nothing names it. Either way x stays aside.
        let x = if replacement != "directory" {
            "pietto fetch: error: fetch_destination: Fetch could not remove vendor/n/f/x.pietto, \
             which it created; remove it by hand.\n"
        } else {
            ""
        };
        assert_eq!(
            outcome,
            (
                2,
                String::new(),
                format!(
                    "pietto fetch: error: fetch_destination: Path vendor/n/f changed while fetch \
                     wrote it.\n\
                     {x}\
                     pietto fetch: error: fetch_destination: Fetch could not remove vendor/n/f, \
                     which it created; remove it by hand.\n\
                     pietto fetch: error: fetch_destination: Fetch could not remove vendor/n, \
                     which it created; remove it by hand.\n\
                     pietto fetch: error: fetch_destination: Fetch could not remove vendor, \
                     which it created; remove it by hand.\n"
                )
            ),
            "{replacement}"
        );
        let mut left = vec!["n", "n/aside", "n/aside/x.pietto", "n/f"];
        if replacement == "directory" {
            left.push("n/f/theirs.txt");
            let theirs = fs::read_to_string(dir.join("vendor/n/f/theirs.txt")).unwrap();
            assert_eq!(theirs, "theirs");
        }
        assert_eq!(listing(&dir.join("vendor")), left, "{replacement}");
        assert!(
            listing(&outside).is_empty(),
            "{replacement}: nothing outside the root"
        );
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }
}

/// The paths that TD6 names in `stderr`, in order.
fn not_removed(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter_map(|line| {
            line.strip_prefix("pietto fetch: error: fetch_destination: Fetch could not remove ")
        })
        .map(|rest| rest.split_once(", which it created").unwrap().0)
        .collect()
}

/// A directory the run made above b's mount (`vendor/a/deps`), moved away by another writer
/// before b's last module is written, with nothing, a link out of the root, a file or a
/// directory of the writer's own left at its name. The loader refuses the project and nothing
/// outside the root changes. What the run made beneath the moved directory stays where it went;
/// TD6 names it, by the paths the run created it at, only where a link or a file on the way keeps
/// cleanup from reaching those paths.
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
        assert_eq!(not_removed(&stderr), named, "{replacement}");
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
