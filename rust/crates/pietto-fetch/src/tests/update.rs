//! `pietto package update` (T12) end to end on temporary projects: the tree it leaves equals one
//! vendored by hand, and every refusal, failure and interrupt leaves every byte as it was.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use pietto_cli_core::cli::{self, Chunk, UpdateRequest};
use pyvalue::PyStr;
use rustix::io::Errno;

use super::{
    Package, dependency, get_line, listing, pack, package, pin, project, scratch, streams, text,
    unused, vendor,
};
use crate::https_tests::{Reply, ca_file, ok, serve};
use crate::walk::{LIMITS, Limits};

const POINT: &str = "shape Point:\n    x: Int\n";
const PAIR: &str = "shape Point:\n    x: Int\n    y: Int\n";

/// `package` as `version`.
fn versioned(mut package: Package, version: &str) -> Package {
    package.manifest = package.manifest.replacen(
        "version = \"1.0.0\"",
        &format!("version = \"{version}\""),
        1,
    );
    let assets: Vec<(&str, &str)> = package
        .assets
        .iter()
        .map(|(path, content)| (path.as_str(), content.as_str()))
        .collect();
    package.stream = pack(&package.manifest, &assets);
    package
}

fn b(module: &str) -> Package {
    package("b", &[("b.pietto", module), ("sub/c.pietto", "")], "")
}

/// `a` with `b` nested at `deps/b`, declared as `version`.
fn a(b: &Package, version: &str) -> Package {
    let declared = dependency("b", &pin(&b.stream), "deps/b");
    let declared = declared.replacen("1.0.0", version, 1);
    package("a", &[("a.pietto", POINT)], &declared)
}

/// The project at `dir`: root -> `a` at `vendor/a`, as `version` -> `b` at `vendor/a/deps/b`.
fn tree(dir: &Path, a: &Package, version: &str, b: &Package) {
    let declared = dependency("a", &pin(&a.stream), "../vendor/a").replacen("1.0.0", version, 1);
    project(dir, &declared);
    fs::write(dir.join("pkg/shop.pietto"), POINT).unwrap();
    vendor(&dir.join("vendor/a"), a);
    vendor(&dir.join("vendor/a/deps/b"), b);
}

/// Every path beneath `dir` with its bytes (`None`: a directory), the streams left out.
fn snapshot(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    listing(dir)
        .into_iter()
        .map(|path| {
            let bytes = fs::read(dir.join(&path)).ok();
            (path, bytes)
        })
        .collect()
}

fn request(dir: &Path, name: &str, version: &str, locations: &[&str]) -> UpdateRequest {
    UpdateRequest {
        project: PyStr::from(dir.to_str().unwrap()),
        project_path: dir.to_path_buf(),
        package: name.to_owned(),
        version: version.to_owned(),
        pin: None,
        locations: locations.iter().map(|text| PyStr::from(*text)).collect(),
        ca_file: None,
        json: false,
    }
}

fn run(request: &UpdateRequest, interrupted: &dyn Fn() -> bool) -> (i64, String, String) {
    run_within(request, interrupted, LIMITS)
}

fn run_within(
    request: &UpdateRequest,
    interrupted: &dyn Fn() -> bool,
    limits: Limits,
) -> (i64, String, String) {
    let (code, stdout, stderr) =
        cli::capture(|| crate::walk::update::run(request, interrupted, &unused(), limits));
    let (stdout, stderr) = text(vec![Chunk::Text(stdout), Chunk::Stderr(stderr)]);
    (code, stdout, stderr)
}

/// `b` 1.2.0 with two new packages, `c` in its directory and `d` of `c` beside that one.
fn chain() -> [Package; 3] {
    let d = package("d", &[("d.pietto", PAIR)], "");
    let c = package(
        "c",
        &[("sub/c.pietto", POINT)],
        &dependency("d", &pin(&d.stream), "../d"),
    );
    let b = package(
        "b",
        &[("b.pietto", PAIR), ("deps/own.pietto", "")],
        &dependency("c", &pin(&c.stream), "deps/c"),
    );
    [versioned(b, "1.2.0"), c, d]
}

/// A project with `a` and `b` 1.0.0, and the streams of `packages`.
fn start(name: &str, packages: &[&Package]) -> (PathBuf, String) {
    let dir = scratch(name);
    tree(&dir, &a(&b(POINT), "1.0.0"), "1.0.0", &b(POINT));
    let from = streams(&dir, packages);
    (dir, from.to_str().unwrap().to_owned())
}

#[test]
fn updates_a_leaf_as_vendored_by_hand() {
    let (old, new) = (b(POINT), versioned(b(PAIR), "1.1.0"));
    let (old_a, new_a) = (a(&old, "1.0.0"), a(&new, "1.1.0"));
    // Passed over: a stream of another version, one whose name is not its digest, a directory and
    // a file over the stream limit.
    let (dir, from) = start("update-leaf", &[&old, &new]);
    fs::write(Path::new(&from).join("0".repeat(64)), &new.stream).unwrap();
    fs::create_dir(Path::new(&from).join("1".repeat(64))).unwrap();
    let large = fs::File::create(Path::new(&from).join("2".repeat(64))).unwrap();
    large.set_len(65 << 20).unwrap();
    let expected = scratch("update-leaf-expected");
    tree(&expected, &new_a, "1.0.0", &new);
    let line = format!(
        "updated acme/b@1.0.0 -> 1.1.0 at vendor/a/deps/b {} -> {}\n\
         repinned acme/a@1.0.0 at vendor/a {} -> {}\n",
        pin(&old.stream),
        pin(&new.stream),
        pin(&old_a.stream),
        pin(&new_a.stream),
    );
    let update = request(&dir, "acme/b", "1.1.0", &[&from]);
    assert_eq!(run(&update, &|| false), (0, line, String::new()));
    assert_eq!(snapshot(&dir), snapshot(&expected));
    // Again: nothing to write.
    let line = format!(
        "unchanged acme/b@1.1.0 at vendor/a/deps/b {}\n",
        pin(&new.stream)
    );
    assert_eq!(run(&update, &|| false), (0, line, String::new()));
    assert_eq!(snapshot(&dir), snapshot(&expected));
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&expected).unwrap();
}

/// The package inside the old directory moves into the new one, beside the new package's own
/// folder of the same name, and takes along the package inside itself.
#[test]
fn updates_a_package_that_holds_another_package() {
    let innermost = package("c", &[("c.pietto", POINT)], "");
    let inner = package(
        "b",
        &[("b.pietto", POINT)],
        &dependency("c", &pin(&innermost.stream), "deps/c"),
    );
    let new = package(
        "a",
        &[("a.pietto", PAIR), ("deps/own.pietto", POINT)],
        &dependency("b", &pin(&inner.stream), "deps/b"),
    );
    let new = versioned(new, "2.0.0");
    let (dir, expected) = (scratch("update-outer"), scratch("update-outer-expected"));
    tree(&dir, &a(&inner, "1.0.0"), "1.0.0", &inner);
    tree(&expected, &new, "2.0.0", &inner);
    for dir in [&dir, &expected] {
        vendor(&dir.join("vendor/a/deps/b/deps/c"), &innermost);
    }
    let from = streams(&dir, &[&new]);
    let from = from.to_str().unwrap();
    let update = request(&dir, "acme/a", "2.0.0", &[from]);
    let (code, _, stderr) = run(&update, &|| false);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert_eq!(snapshot(&dir), snapshot(&expected));
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&expected).unwrap();
}

#[test]
fn updates_from_an_https_location_with_a_pin() {
    let c = package("c", &[("c.pietto", POINT)], "");
    let new = package(
        "b",
        &[("b.pietto", PAIR)],
        &dependency("c", &pin(&c.stream), "../c"),
    );
    let new = versioned(new, "1.1.0");
    let (dir, _) = start("update-https", &[]);
    let replies = [&new, &c].map(|package| Reply::Send(ok(&package.stream), true));
    let (port, server) = serve("server", replies.into());
    let location = format!("https://127.0.0.1:{port}/streams");
    let mut update = request(&dir, "acme/b", "1.1.0", &[&location]);
    update.ca_file = Some(PyStr::from(ca_file("ca.crt")));
    let before = snapshot(&dir);
    let refused = format!(
        "pietto package update: error: package_input: Location {location} is an https location, \
         which has no list; pass --pin.\n"
    );
    assert_eq!(run(&update, &|| false), (2, String::new(), refused));
    assert_eq!(snapshot(&dir), before);
    update.pin = Some(pin(&new.stream));
    let (code, _, stderr) = run(&update, &|| false);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let host = format!("127.0.0.1:{port}");
    assert_eq!(
        server.join().unwrap().requests,
        [&new, &c].map(|package| get_line("/streams", &pin(&package.stream), &host))
    );
    let expected = scratch("update-https-expected");
    tree(&expected, &a(&new, "1.1.0"), "1.0.0", &new);
    vendor(&expected.join("vendor/a/deps/c"), &c);
    assert_eq!(snapshot(&dir), snapshot(&expected));
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&expected).unwrap();
}

/// The run polls before each step that changes the tree and after the check: whichever poll
/// answers true, every byte and name is as it was.
#[test]
fn an_interrupt_at_any_step_restores_the_tree() {
    let leaf = versioned(b(PAIR), "1.1.0");
    let outer = versioned(a(&b(POINT), "1.0.0"), "2.0.0");
    let [first, second, third] = chain();
    let modules: Vec<String> = (0..100).map(|n| format!("f{n}/m.pietto")).collect();
    let modules: Vec<(&str, &str)> = modules.iter().map(|path| (path.as_str(), "")).collect();
    let large = versioned(package("b", &modules, ""), "1.3.0");
    let streams = [&leaf, &outer, &first, &second, &third, &large];
    // Six streams, the creation, two or three renames, one or two manifests, the check; for
    // 1.2.0 also two streams and two creations, and for 1.3.0 a poll among its many modules.
    let cases = [
        ("acme/b", "1.1.0", 12),
        ("acme/a", "2.0.0", 12),
        ("acme/b", "1.2.0", 16),
        ("acme/b", "1.3.0", 13),
    ];
    for (name, version, steps) in cases {
        let (dir, from) = start("update-interrupt", &streams);
        let before = snapshot(&dir);
        let update = request(&dir, name, version, &[&from]);
        let mut stops = 0;
        loop {
            let polls = Cell::new(0);
            let interrupted = || {
                polls.set(polls.get() + 1);
                polls.get() == stops + 1
            };
            let (code, stdout, stderr) = run(&update, &interrupted);
            if polls.get() <= stops {
                assert_eq!((code, stderr.as_str()), (0, ""));
                break;
            }
            stops += 1;
            assert_eq!(
                (code, stdout, stderr),
                (2, String::new(), String::new()),
                "{name} {version} {stops}"
            );
            assert_eq!(snapshot(&dir), before, "{name} {version} {stops}");
        }
        assert_eq!(stops, steps, "{name} {version}");
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// The packages that a new version needs are placed below it, as vendored by hand.
#[test]
fn updates_with_the_packages_that_come_along() {
    let [new, c, d] = chain();
    let (dir, from) = start("update-placed", &[&new, &c, &d]);
    let expected = scratch("update-placed-expected");
    let new_a = a(&new, "1.2.0");
    tree(&expected, &new_a, "1.0.0", &new);
    vendor(&expected.join("vendor/a/deps/b/deps/c"), &c);
    vendor(&expected.join("vendor/a/deps/b/deps/d"), &d);
    let line = format!(
        "updated acme/b@1.0.0 -> 1.2.0 at vendor/a/deps/b {} -> {}\n\
         placed acme/c@1.0.0 at vendor/a/deps/b/deps/c {}\n\
         placed acme/d@1.0.0 at vendor/a/deps/b/deps/d {}\n\
         repinned acme/a@1.0.0 at vendor/a {} -> {}\n",
        pin(&b(POINT).stream),
        pin(&new.stream),
        pin(&c.stream),
        pin(&d.stream),
        pin(&a(&b(POINT), "1.0.0").stream),
        pin(&new_a.stream),
    );
    let update = request(&dir, "acme/b", "1.2.0", &[&from]);
    let before = snapshot(&dir);
    let limit = |limit: &str| {
        format!(
            "pietto package update: error: fetch_content: The project's dependencies exceed \
             fetch's limit on {limit}.\n"
        )
    };
    // The project's own two packages and two new ones; the three streams.
    let bytes = [&new, &c, &d].map(|package| package.stream.len());
    let bytes = bytes.iter().sum::<usize>();
    for (packages, bytes, text) in [(3, bytes, "packages"), (4, bytes - 1, "bytes")] {
        let limits = Limits {
            packages,
            bytes,
            ..LIMITS
        };
        let outcome = run_within(&update, &|| false, limits);
        assert_eq!(outcome, (2, String::new(), limit(text)));
        assert_eq!(snapshot(&dir), before);
    }
    let limits = Limits {
        packages: 4,
        bytes,
        ..LIMITS
    };
    assert_eq!(
        run_within(&update, &|| false, limits),
        (0, line, String::new())
    );
    assert_eq!(snapshot(&dir), snapshot(&expected));
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&expected).unwrap();
}

/// Another process takes the place of a package that comes along: the run stops, and what is not
/// its own stays.
#[test]
fn a_place_that_is_taken_during_the_run_is_left() {
    let [new, c, d] = chain();
    let mount = "vendor/a/deps/b";
    let (dir, from) = start("update-place-raced", &[&new, &c, &d]);
    let before = snapshot(&dir);
    let placed = dir.join(mount).join("deps/c/sub/c.pietto");
    let taken = dir.join(mount).join("deps/d");
    // `d` is placed after `c`.
    let interrupted = || {
        if placed.exists() && !taken.exists() {
            fs::create_dir(&taken).unwrap();
            fs::write(taken.join("NOTES"), "mine").unwrap();
        }
        false
    };
    let outcome = run(&request(&dir, "acme/b", "1.2.0", &[&from]), &interrupted);
    let left = |path: &str| {
        format!(
            "Fetch left {mount}.pietto-new{path}, which another program may have changed; look at \
             it before you remove it."
        )
    };
    let expected: String = [
        left("/deps"),
        left(""),
        format!("Path {mount}/deps/d changed while fetch wrote it."),
    ]
    .iter()
    .map(|text| format!("pietto package update: error: fetch_destination: {text}\n"))
    .collect();
    assert_eq!(outcome, (2, String::new(), expected));
    let left = dir.join(format!("{mount}.pietto-new"));
    let note = left.join("deps/d/NOTES");
    assert_eq!(fs::read_to_string(note).unwrap(), "mine");
    fs::remove_dir_all(&left).unwrap();
    assert_eq!(snapshot(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

/// A package that cannot come along by fetch's rules stops the run before it writes.
#[test]
fn a_package_that_cannot_come_along_is_refused_by_name() {
    let error = |kind: &str, text: &str| format!("pietto package update: error: {kind}: {text}\n");
    let keep = |_: &Path| {};
    let c = package("c", &[("c.pietto", POINT)], "");
    // `b` 1.1.0 with a second file, and what it declares.
    let new = |file: &str, declared: &str| {
        versioned(
            package("b", &[("b.pietto", PAIR), (file, "")], declared),
            "1.1.0",
        )
    };
    let outside = format!(
        "acme/b@1.1.0 declares acme/c@1.0.0 at c, outside vendor, the directory of the dependency \
         the project declares. Declare acme/c@1.0.0 at c with sha256 {} in \
         pkg/pietto-package.toml too, and write the new pin of that manifest into pietto.toml if \
         it holds one. Then run pietto fetch --from with the streams, and update again.",
        pin(&c.stream)
    );
    // The root may name a directory that a package may not.
    let dotted = outside.replace("at c", "at .c");
    // Of 84 names the refusal gives the first 65.
    let deep = ["x"; 80].join("/");
    let too_deep = format!(
        "Path vendor/a/deps/b/{} of acme/c@1.0.0 has a name that fetch does not create: a place \
         deeper than 64 names.",
        ["x"; 61].join("/")
    );
    let cases = [
        (
            "e.pietto",
            "../../../../.c",
            "fetch_destination",
            dotted.as_str(),
        ),
        (
            "e.pietto",
            "../../../../c",
            "fetch_destination",
            outside.as_str(),
        ),
        (
            "e.pietto",
            "deps/aux",
            "fetch_destination",
            "Path vendor/a/deps/b/deps/aux of acme/c@1.0.0 has a name that fetch does not create: \
             a Windows device name.",
        ),
        (
            "e.pietto",
            deep.as_str(),
            "fetch_destination",
            too_deep.as_str(),
        ),
        (
            "e.pietto",
            "../b.pietto-old/c",
            "fetch_destination",
            "Path vendor/a/deps/b.pietto-old/c could not be created.",
        ),
        (
            "deps/C/e.pietto",
            "deps/c",
            "package_manifest",
            "acme/b@1.1.0 has a file in the place of the package at vendor/a/deps/b/deps/c.",
        ),
    ];
    for (file, path, kind, text) in cases {
        let new = new(file, &dependency("c", &pin(&c.stream), path));
        let update = ("acme/b", "1.1.0");
        refused(
            "update-place-rule",
            keep,
            update,
            &[&new, &c],
            &error(kind, text),
        );
    }

    // The outer one first, as fetch needs them.
    let plain = package("d", &[("d.pietto", POINT)], "");
    let both = dependency("c", &pin(&c.stream), "../../../../o/in")
        + &dependency("d", &pin(&plain.stream), "../../../../o");
    let text = format!(
        "acme/b@1.1.0 declares acme/c@1.0.0 at o/in, outside vendor and acme/b@1.1.0 declares \
         acme/d@1.0.0 at o, outside vendor, the directory of the dependency the project declares. \
         Declare acme/d@1.0.0 at o with sha256 {} and acme/c@1.0.0 at o/in with sha256 {} in \
         pkg/pietto-package.toml too, and write the new pin of that manifest into pietto.toml if \
         it holds one. Then run pietto fetch --from with the streams, and update again.",
        pin(&plain.stream),
        pin(&c.stream)
    );
    refused(
        "update-place-order",
        keep,
        ("acme/b", "1.1.0"),
        &[&new("e.pietto", &both), &plain, &c],
        &error("fetch_destination", &text),
    );

    // A package that comes along with one that comes along.
    let inner = |path: &str| {
        let declared = dependency("c", &pin(&c.stream), path);
        package("d", &[("in/d.pietto", POINT)], &declared)
    };
    let (shared, apart) = (inner("in"), inner("deps/c"));
    let new_at = |path: &str| new("e.pietto", &dependency("c", &pin(&c.stream), path));
    let next = |inner: &Package| new("e.pietto", &dependency("d", &pin(&inner.stream), "deps/d"));
    refused(
        "update-place-shared",
        keep,
        ("acme/b", "1.1.0"),
        &[&next(&shared), &shared, &c],
        &error(
            "package_manifest",
            "acme/d@1.0.0 has a file in the place of the package at vendor/a/deps/b/deps/d/in.",
        ),
    );
    // Fetch would place it while the old version is there: the long way, by hand.
    let long = |of: &Package, name: &str, moved: &str, why: &str, entries: &str| {
        let text = format!(
            "{why}. To take {name}, {entries}write its version and sha256 {} into each manifest that \
             declares {} and the new pins into those above it, move {moved} out of the project, \
             then run pietto fetch --from with the streams.",
            pin(&of.stream),
            name.split('@').next().unwrap()
        );
        error("package_selection", &text)
    };
    let outside = package(
        "d",
        &[("d.pietto", POINT)],
        &dependency("c", &pin(&c.stream), "../vendor/a/deps/b/sub"),
    );
    let far = versioned(
        package(
            "b",
            &[("b.pietto", PAIR)],
            &dependency("d", &pin(&outside.stream), "../../../../d"),
        ),
        "1.1.0",
    );
    refused(
        "update-place-own",
        keep,
        ("acme/b", "1.1.0"),
        &[&far, &outside, &c],
        &long(
            &far,
            "acme/b@1.1.0",
            "vendor/a/deps/b",
            "acme/d@1.0.0 declares acme/c@1.0.0 at vendor/a/deps/b/sub, where the old version has \
             a directory",
            &format!(
                "declare acme/d@1.0.0 at d with sha256 {} and acme/c@1.0.0 at \
                 vendor/a/deps/b/sub with sha256 {} in pkg/pietto-package.toml too, and ",
                pin(&outside.stream),
                pin(&c.stream)
            ),
        ),
    );
    let moved = dependency("b", &pin(&b(POINT).stream), "../../b");
    let update = versioned(package("a", &[("a.pietto", PAIR)], &moved), "2.0.0");
    refused(
        "update-place-moved",
        keep,
        ("acme/a", "2.0.0"),
        &[&update, &b(POINT)],
        &long(
            &update,
            "acme/a@2.0.0",
            "vendor/a",
            "acme/a@2.0.0 declares acme/b@1.0.0 at b, which the old version has at vendor/a/deps/b",
            &format!(
                "declare acme/b@1.0.0 at b with sha256 {} in pkg/pietto-package.toml too, and ",
                pin(&b(POINT).stream)
            ),
        ),
    );
    // A package that nothing declares, in a folder of the old version.
    let stray = |dir: &Path| vendor(&dir.join("vendor/a/deps/b/sub/x"), &c);
    refused(
        "update-place-stray",
        stray,
        ("acme/b", "1.1.0"),
        &[&new_at("sub"), &c],
        &error(
            "package_selection",
            "acme/b@1.1.0 declares acme/c@1.0.0 at vendor/a/deps/b/sub, where \
             vendor/a/deps/b/sub/x is, which nothing declares; move that out of the project first.",
        ),
    );
    // What stands above the place, and not at it.
    let blocked = [
        |path: &Path| fs::write(path, "mine").unwrap(),
        |path: &Path| std::os::unix::fs::symlink("nowhere", path).unwrap(),
    ];
    for block in blocked {
        refused(
            "update-place-blocked",
            |dir: &Path| block(&dir.join("vendor/a/deps/x")),
            ("acme/b", "1.1.0"),
            &[&new_at("../x/c"), &c],
            &error(
                "package_selection",
                "acme/b@1.1.0 declares acme/c@1.0.0 at vendor/a/deps/x/c, where vendor/a/deps/x is \
                 no directory that can be opened; move that out of the project first.",
            ),
        );
    }
    let missing = |name: &str, by: &str, path: &str, pin: String| {
        let text = format!(
            "No --from location holds the pinned stream of acme/{name}@1.0.0, which {by} declares \
             at vendor/a/deps/b/{path} with sha256 {pin}."
        );
        error("fetch_location", &text)
    };
    // Before the way for a place: what a missing package declares is not known.
    let missing_outside = format!(
        "No --from location holds the pinned stream of acme/d@1.0.0, which acme/b@1.1.0 declares \
         at d with sha256 {}.",
        pin(&outside.stream)
    );
    refused(
        "update-missing",
        keep,
        ("acme/b", "1.1.0"),
        &[&far],
        &error("fetch_location", &missing_outside),
    );
    refused(
        "update-missing",
        keep,
        ("acme/b", "1.1.0"),
        &[&next(&apart)],
        &missing("d", "acme/b@1.1.0", "deps/d", pin(&apart.stream)),
    );
    refused(
        "update-missing",
        keep,
        ("acme/b", "1.1.0"),
        &[&next(&apart), &apart],
        &missing("c", "acme/d@1.0.0", "deps/d/deps/c", pin(&c.stream)),
    );
}

fn refused(
    name: &str,
    change: impl Fn(&Path),
    update: (&str, &str),
    packages: &[&Package],
    expected: &str,
) {
    let (dir, from) = start(name, packages);
    change(&dir);
    let before = snapshot(&dir);
    let (code, stdout, stderr) = run(&request(&dir, update.0, update.1, &[&from]), &|| false);
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (2, "", expected),
        "{name}"
    );
    assert_eq!(snapshot(&dir), before, "{name}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_update_changes_nothing() {
    let error = |kind: &str, text: &str| format!("pietto package update: error: {kind}: {text}\n");
    let new = versioned(b(PAIR), "1.1.0");
    let other = versioned(b("shape Point:\n    z: Int\n"), "1.1.0");
    let keep = |_: &Path| {};
    let select = |text: &str| error("package_selection", text);

    refused(
        "update-none",
        keep,
        ("acme/b", "1.2.0"),
        &[&new],
        &select("No --from location holds a stream of acme/b@1.2.0."),
    );
    let mut pins = [pin(&new.stream), pin(&other.stream)];
    pins.sort();
    refused(
        "update-two",
        keep,
        ("acme/b", "1.1.0"),
        &[&new, &other],
        &select(&format!(
            "The --from locations hold two streams of acme/b@1.1.0: {} and {}. Name one with --pin.",
            pins[0], pins[1]
        )),
    );
    refused(
        "update-unknown",
        keep,
        ("acme/x", "1.1.0"),
        &[&new],
        &select("acme/x is no package of this project."),
    );
    refused(
        "update-root",
        keep,
        ("example/shop", "1.1.0"),
        &[&new],
        &select("example/shop is the root package; update replaces a dependency."),
    );

    // A dependency that is the project's own directory, with `pietto.toml` beside its files.
    let top = |dir: &Path| {
        let top = package("top", &[("top.pietto", POINT)], "");
        let path = dir.join("pkg/pietto-package.toml");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text + &dependency("top", &pin(&top.stream), "..")).unwrap();
        vendor(dir, &top);
    };
    refused(
        "update-top",
        top,
        ("acme/top", "1.1.0"),
        &[&new],
        &select("acme/top is in the project's own directory, which update does not replace."),
    );

    let edit = |dir: &Path| fs::write(dir.join("vendor/a/deps/b/b.pietto"), PAIR).unwrap();
    refused(
        "update-stale",
        edit,
        // Refused before any location is searched for the version, which none holds.
        ("acme/b", "9.0.0"),
        &[&new],
        &error(
            "package_manifest",
            "acme/b@1.0.0 has changes that its pin does not cover; restore it, or re-pin it with pietto package repin.",
        ),
    );
    let note = |dir: &Path| fs::write(dir.join("vendor/a/deps/b/sub/NOTES"), "mine").unwrap();
    refused(
        "update-foreign",
        note,
        ("acme/b", "1.1.0"),
        &[&new],
        &error(
            "package_manifest",
            "vendor/a/deps/b/sub/NOTES is no file of acme/b@1.0.0, whose directory update removes; move it out first.",
        ),
    );
    for kind in ["new", "old"] {
        let path = format!("vendor/a/deps/b.pietto-{kind}");
        refused(
            "update-taken",
            |dir| fs::create_dir(dir.join(&path)).unwrap(),
            ("acme/b", "1.1.0"),
            &[&new],
            &error(
                "fetch_destination",
                &format!(
                    "Path {path} exists, perhaps from an update that was cut off; move or remove it by hand."
                ),
            ),
        );
    }

    // The new version's file is where the package inside the old one is.
    let taken = package("a", &[("deps/b/x.pietto", POINT)], "");
    let taken = versioned(taken, "2.0.0");
    refused(
        "update-taken-place",
        keep,
        ("acme/a", "2.0.0"),
        &[&taken],
        &error(
            "package_manifest",
            "acme/a@2.0.0 has a file in the place of the package at vendor/a/deps/b.",
        ),
    );

    // A package that nothing declares is in the way of the new version's file.
    let left = |dir: &Path| vendor(&dir.join("vendor/a/lib/x"), &b(POINT));
    let over = versioned(package("a", &[("lib/x/y.pietto", POINT)], ""), "2.0.0");
    refused(
        "update-left",
        left,
        ("acme/a", "2.0.0"),
        &[&over],
        &error(
            "package_manifest",
            "acme/a@2.0.0 has a file in the place of the package at vendor/a/lib/x, which nothing declares; move it out first.",
        ),
    );

    let literal = |dir: &Path| {
        let path = dir.join("pkg/pietto-package.toml");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(
            &path,
            text.replace("sha256 = \"", "sha256 = '")
                .replace("\"\npath = \"../v", "'\npath = \"../v"),
        )
        .unwrap();
    };
    refused(
        "update-literal",
        literal,
        ("acme/b", "1.1.0"),
        &[&new],
        &error(
            "package_manifest",
            "dependencies[0] of pkg/pietto-package.toml cannot be rewritten in place; write version and sha256 as key = \"value\" lines.",
        ),
    );
}

/// A stream is judged as fetch judges one, and a listed one that cannot be read is no silent
/// miss: it could be the second stream of the version.
#[test]
fn a_stream_that_fetch_would_refuse_is_refused() {
    use std::os::unix::fs::PermissionsExt as _;
    let error = |kind: &str, text: &str| format!("pietto package update: error: {kind}: {text}\n");
    let bad = versioned(
        package("b", &[("b.pietto", POINT), ("CON.pietto", "")], ""),
        "1.1.0",
    );
    refused(
        "update-bad-name",
        |_| {},
        ("acme/b", "1.1.0"),
        &[&bad],
        &error(
            "fetch_destination",
            "Path vendor/a/deps/b/CON.pietto of acme/b@1.1.0 has a name that fetch does not \
             create: a Windows device name.",
        ),
    );
    let mut cut = versioned(b(PAIR), "1.1.0");
    cut.stream.truncate(cut.stream.len() - 1);
    let (dir, from) = start("update-malformed", &[&cut]);
    let before = snapshot(&dir);
    let update = request(&dir, "acme/b", "1.1.0", &[&from]);
    let (code, stdout, stderr) = run(&update, &|| false);
    assert_eq!((code, stdout.as_str()), (2, ""));
    let start_of = format!(
        "pietto package update: error: fetch_content: The stream of acme/b@1.1.0 at {from} is \
         malformed: "
    );
    assert!(stderr.starts_with(&start_of), "{stderr}");
    assert_eq!(snapshot(&dir), before);

    let new = versioned(b(PAIR), "1.1.0");
    fs::write(Path::new(&from).join(pin(&new.stream)), &new.stream).unwrap();
    let unreadable = Path::new(&from).join(pin(&cut.stream));
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    let expected = error(
        "fetch_location",
        &format!("Location {from} could not be read."),
    );
    assert_eq!(run(&update, &|| false), (2, String::new(), expected));
    fs::remove_dir_all(&dir).unwrap();
}

/// A project that does not check with the new version: check's own errors follow.
#[test]
fn a_version_that_does_not_check_is_taken_back() {
    let broken = versioned(b("shape :\n"), "1.1.0");
    let (dir, from) = start("update-check", &[&broken]);
    let before = snapshot(&dir);
    let (code, stdout, stderr) = run(&request(&dir, "acme/b", "1.1.0", &[&from]), &|| false);
    assert_eq!((code, stdout.as_str()), (2, ""));
    let first = "pietto package update: error: package_check: The project does not check with \
                 acme/b@1.1.0; the old version goes back.\n";
    let rest = stderr
        .strip_prefix(first)
        .unwrap_or_else(|| panic!("{stderr}"));
    assert!(rest.contains("vendor/a/deps/b/b.pietto"), "{stderr}");
    assert_eq!(snapshot(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

/// A manifest that cannot be written: the renames and the manifests before it are taken back.
#[test]
fn a_manifest_that_cannot_be_written_restores_the_tree() {
    use std::os::unix::fs::PermissionsExt as _;
    let new = versioned(b(PAIR), "1.1.0");
    let (dir, from) = start("update-read-only", &[&new]);
    let root = dir.join("pkg/pietto-package.toml");
    fs::set_permissions(&root, fs::Permissions::from_mode(0o444)).unwrap();
    let before = snapshot(&dir);
    let expected = "pietto package update: error: package_manifest: pkg/pietto-package.toml: \
                    file is read-only; the file was not changed\n";
    let update = request(&dir, "acme/b", "1.1.0", &[&from]);
    assert_eq!(
        run(&update, &|| false),
        (2, String::new(), expected.to_owned())
    );
    assert_eq!(snapshot(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

/// A name that another process takes during the run stops the restore, and each path that is not
/// back is named with where it is.
#[test]
fn a_restore_that_fails_names_where_each_path_is() {
    let new = versioned(a(&b(POINT), "1.0.0"), "2.0.0");
    let (dir, from) = start("update-restore", &[&new]);
    let before = snapshot(&dir);
    let old = dir.join("vendor/a.pietto-old");
    // The first poll after the inner package has moved.
    let interrupted = || {
        let moved = old.exists() && !old.join("deps/b").exists();
        if moved {
            fs::write(old.join("deps/b"), "mine").unwrap();
        }
        moved
    };
    let (code, stdout, stderr) = run(&request(&dir, "acme/a", "2.0.0", &[&from]), &interrupted);
    assert_eq!((code, stdout.as_str()), (2, ""));
    let expected: String = [
        ("vendor/a.pietto-old/deps/b", "vendor/a/deps/b"),
        ("vendor/a.pietto-new", "vendor/a"),
        ("vendor/a", "vendor/a.pietto-old"),
    ]
    .iter()
    .map(|(path, now)| {
        format!(
            "pietto package update: error: fetch_destination: Path {path} could not be restored; \
             it is at {now}.\n"
        )
    })
    .collect();
    assert_eq!(stderr, expected);
    let after = snapshot(&dir);
    assert_eq!(
        after["vendor/a/deps/b/b.pietto"],
        before["vendor/a/deps/b/b.pietto"]
    );
    assert_eq!(
        after["vendor/a.pietto-old/a.pietto"],
        before["vendor/a/a.pietto"]
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// A manifest that another program changes after it got its pins keeps what it has: the check then
/// fails, and the last line names the file that does not go back.
#[test]
fn a_manifest_that_changes_during_the_run_is_left() {
    let new = versioned(b(PAIR), "1.1.0");
    let (dir, from) = start("update-manifest", &[&new]);
    let before = snapshot(&dir);
    let path = "vendor/a/pietto-package.toml";
    let interrupted = || {
        let now = fs::read(dir.join(path)).unwrap();
        if before[path].as_ref() != Some(&now) && !now.ends_with(b"# mine\n") {
            fs::write(dir.join(path), [&now, &b"# mine\n"[..]].concat()).unwrap();
        }
        false
    };
    let (code, stdout, stderr) = run(&request(&dir, "acme/b", "1.1.0", &[&from]), &interrupted);
    assert_eq!((code, stdout.as_str()), (2, ""));
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        (lines[0], lines[lines.len() - 1]),
        (
            "pietto package update: error: package_check: The project does not check with \
             acme/b@1.1.0; the old version goes back.",
            "pietto package update: error: package_manifest: vendor/a/pietto-package.toml keeps \
             its new pins and could not be restored: file changed while it was re-pinned; the \
             file was not changed"
        ),
        "{stderr}"
    );
    let mut after = snapshot(&dir);
    let left = after.insert(path.to_owned(), before[path].clone());
    assert!(left.flatten().unwrap().ends_with(b"# mine\n"));
    assert_eq!(after, before);
    fs::remove_dir_all(&dir).unwrap();
}

/// A file of the old package that changes during the run is kept, and named with its directory.
#[test]
fn a_change_made_during_the_run_is_never_deleted() {
    let new = versioned(b(PAIR), "1.1.0");
    let (dir, from) = start("update-late", &[&new]);
    let old = dir.join("vendor/a/deps/b.pietto-old");
    let interrupted = || {
        if old.exists() {
            fs::write(old.join("b.pietto"), "mine").unwrap();
        }
        false
    };
    let (code, stdout, stderr) = run(&request(&dir, "acme/b", "1.1.0", &[&from]), &interrupted);
    assert_eq!(code, 0);
    assert!(
        stdout.starts_with("updated acme/b@1.0.0 -> 1.1.0 "),
        "{stdout}"
    );
    assert_eq!(
        stderr,
        "pietto package update: error: fetch_destination: The project is updated, but \
         vendor/a/deps/b.pietto-old with the old package could not be removed; look at it before \
         you remove it.\n"
    );
    assert_eq!(fs::read_to_string(old.join("b.pietto")).unwrap(), "mine");
    fs::remove_dir_all(&dir).unwrap();
}

/// A project whose root declares each of `packages` at its place, and the streams of `new`.
fn flat(name: &str, packages: &[(&str, &str, &Package)], new: &Package) -> (PathBuf, String) {
    let dir = scratch(name);
    let declared: String = packages
        .iter()
        .map(|(name, path, package)| dependency(name, &pin(&package.stream), &format!("../{path}")))
        .collect();
    project(&dir, &declared);
    fs::write(dir.join("pkg/shop.pietto"), POINT).unwrap();
    for (_, path, package) in packages {
        vendor(&dir.join(path), package);
    }
    let from = streams(&dir, &[new]);
    (dir, from.to_str().unwrap().to_owned())
}

/// Two packages with a file of one in the directory of the other: neither is replaced.
#[test]
fn a_directory_that_two_packages_share_is_not_replaced() {
    let outer = package("a", &[("a.pietto", POINT), ("in/x.pietto", POINT)], "");
    let inner = b(POINT);
    let packages = [("a", "deps/a", &outer), ("b", "deps/a/in", &inner)];
    let text = "pietto package update: error: package_manifest: deps/a/in/x.pietto is a file of \
                acme/a@1.0.0 in the directory of acme/b@1.0.0; update replaces neither while they \
                share it.\n";
    let without = package("a", &[("a.pietto", PAIR)], "");
    for (name, new) in [("acme/a", without), ("acme/b", b(PAIR))] {
        let new = versioned(new, "2.0.0");
        let (dir, from) = flat("update-shared", &packages, &new);
        let before = snapshot(&dir);
        let update = request(&dir, name, "2.0.0", &[&from]);
        assert_eq!(run(&update, &|| false), (2, String::new(), text.to_owned()));
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// What the new version declares has one place in the project, and that place holds one package.
#[test]
fn a_dependency_whose_place_is_taken_is_refused_by_name() {
    let (x, unit) = (package("x", &[("x.pietto", POINT)], ""), b(POINT));
    let next = versioned(b(PAIR), "2.0.0");
    let a = package("a", &[("a.pietto", POINT)], "");
    let nothing = |_: &Path| {};
    let stray = |dir: &Path| vendor(&dir.join("lib/b"), &versioned(b(PAIR), "3.0.0"));
    type Change<'a> = &'a dyn Fn(&Path);
    // The package and place that the new version declares, the change, and the text's end.
    let cases: [(&Package, &str, &str, Change<'_>, String); 7] = [
        (
            &unit,
            "1.0.0",
            "lib/b",
            &nothing,
            ", but the project has acme/b@1.0.0 at deps/b; a package can have only one place."
                .into(),
        ),
        (
            &x,
            "1.0.0",
            "deps/b",
            &nothing,
            ", but the project has acme/b@1.0.0 at deps/b; a place can have only one package."
                .into(),
        ),
        (
            &x,
            "1.0.0",
            "deps",
            &nothing,
            ", but the project has acme/a@1.0.0 at deps/a; place acme/x@1.0.0 in deps by hand, \
             then update again."
                .into(),
        ),
        (
            &x,
            "1.0.0",
            "deps/b/sub",
            &nothing,
            ", but the project has acme/b@1.0.0 at deps/b; place acme/x@1.0.0 in deps/b/sub by \
             hand, then update again."
                .into(),
        ),
        (
            &next,
            "2.0.0",
            "deps/b",
            &nothing,
            ", where the project holds acme/b@1.0.0; update acme/b first.".into(),
        ),
        (
            &b(PAIR),
            "1.0.0",
            "deps/b",
            &nothing,
            format!(
                " with sha256 {}, which the project holds with sha256 {}; update acme/b first.",
                pin(&b(PAIR).stream),
                pin(&unit.stream)
            ),
        ),
        (
            &x,
            "1.0.0",
            "lib/b",
            &stray,
            ", where something else is; move that out of the project first.".into(),
        ),
    ];
    for (wanted, version, path, change, rest) in cases {
        let name = if std::ptr::eq(wanted, &x) { "x" } else { "b" };
        let declared = dependency(name, &pin(&wanted.stream), &format!("../../{path}"));
        let declared = declared.replacen("1.0.0", version, 1);
        let new = versioned(package("a", &[("a.pietto", POINT)], &declared), "2.0.0");
        let packages = [("a", "deps/a", &a), ("b", "deps/b", &unit)];
        let (dir, from) = flat("update-place", &packages, &new);
        change(&dir);
        let before = snapshot(&dir);
        let expected = format!(
            "pietto package update: error: package_selection: acme/a@2.0.0 declares \
             acme/{name}@{version} at {path}{rest}\n"
        );
        let update = request(&dir, "acme/a", "2.0.0", &[&from]);
        assert_eq!(
            run(&update, &|| false),
            (2, String::new(), expected.clone())
        );
        assert_eq!(snapshot(&dir), before);
        if expected.contains("by hand") {
            // The way that the text gives.
            vendor(&dir.join(path), &x);
            if path == "deps" {
                // Fetch does not place it there for `a`.
                let (code, _, stderr) = run(&update, &|| false);
                assert_eq!(code, 2);
                assert!(
                    stderr.contains(" at deps, outside deps, the directory"),
                    "{stderr}"
                );
                let entry = |(name, path, package): (&str, &str, &Package)| {
                    dependency(name, &pin(&package.stream), &format!("../{path}"))
                };
                let all = [packages[0], packages[1], ("x", path, &x)];
                project(&dir, &all.map(entry).concat());
                fs::write(dir.join("pkg/shop.pietto"), POINT).unwrap();
            }
            let (code, _, stderr) = run(&update, &|| false);
            assert_eq!((code, stderr.as_str()), (0, ""));
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// A package that stands in a folder of the old version keeps that folder in its place, and no
/// file beside the old version's own can be put there by hand.
#[test]
fn a_dependency_around_a_package_in_the_old_versions_folder_needs_the_long_way() {
    let c = package("c", &[("c.pietto", POINT)], "");
    let old = package("a", &[("lib/a.pietto", POINT)], "");
    // `x` stands elsewhere already, where fetch in a fresh copy does not place it for `a`.
    let x = package("x", &[("x.pietto", POINT)], "");
    let entry = format!(
        "declare acme/x@1.0.0 at far/x with sha256 {} in pkg/pietto-package.toml too, and ",
        pin(&x.stream)
    );
    let elsewhere = dependency("x", &pin(&x.stream), "../../far/x");
    for (elsewhere, entry) in [("", ""), (elsewhere.as_str(), entry.as_str())] {
        let declared = dependency("c", &pin(&c.stream), "lib") + elsewhere;
        let new = versioned(package("a", &[("a.pietto", POINT)], &declared), "2.0.0");
        let packages = [("a", "deps/a", &old), ("b", "deps/a/lib/b", &b(POINT))];
        let (dir, from) = flat("update-around", &packages, &new);
        vendor(&dir.join("far/x"), &x);
        fs::write(Path::new(&from).join(pin(&c.stream)), &c.stream).unwrap();
        let before = snapshot(&dir);
        let expected = format!(
            "pietto package update: error: package_selection: acme/a@2.0.0 declares acme/c@1.0.0 \
             at deps/a/lib, where the old version has a directory. To take acme/a@2.0.0, {entry}\
             write its version and sha256 {} into each manifest that declares acme/a and the new \
             pins into those above it, move deps/a out of the project, then run pietto fetch \
             --from with the streams.\n",
            pin(&new.stream)
        );
        let update = request(&dir, "acme/a", "2.0.0", &[&from]);
        assert_eq!(run(&update, &|| false), (2, String::new(), expected));
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// Another process takes the name that the old directory moves to, or puts another directory in
/// the package's place: the run stops, and neither is lost.
#[test]
fn a_directory_that_changes_during_the_run_is_left() {
    let new = versioned(b(PAIR), "1.1.0");
    let error = |text: &str| format!("pietto package update: error: fetch_destination: {text}\n");
    let mount = "vendor/a/deps/b";
    let cases = [
        (
            ".pietto-old",
            format!("Path {mount} could not be renamed to {mount}.pietto-old."),
        ),
        (
            "",
            crate::texts::changed(mount)
                .text
                .as_str()
                .unwrap()
                .to_owned(),
        ),
    ];
    for (suffix, text) in cases {
        let (dir, from) = start("update-raced", &[&new]);
        let before = snapshot(&dir);
        let path = dir.join(format!("{mount}{suffix}"));
        let done = Cell::new(false);
        // The first poll, before the directory is read.
        let interrupted = || {
            if !done.replace(true) {
                if suffix.is_empty() {
                    fs::rename(&path, dir.join("streams/aside")).unwrap();
                    vendor(&path, &b(POINT));
                } else {
                    fs::create_dir(&path).unwrap();
                }
            }
            false
        };
        let outcome = run(&request(&dir, "acme/b", "1.1.0", &[&from]), &interrupted);
        assert_eq!(outcome, (2, String::new(), error(&text)));
        assert!(path.exists());
        if !suffix.is_empty() {
            fs::remove_dir(&path).unwrap();
        }
        assert_eq!(snapshot(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// A file that appears after the directory was read stops the run before anything moves.
#[test]
fn a_file_added_during_the_run_stops_it() {
    let new = versioned(b(PAIR), "1.1.0");
    let (dir, from) = start("update-added", &[&new]);
    let note = dir.join("vendor/a/deps/b/deps/NOTES");
    let polls = Cell::new(0);
    let interrupted = || {
        polls.set(polls.get() + 1);
        // The poll after the one stream is read.
        if polls.get() == 2 {
            fs::create_dir(note.parent().unwrap()).unwrap();
            fs::write(&note, "mine").unwrap();
        }
        false
    };
    let before = snapshot(&dir);
    let outcome = run(&request(&dir, "acme/b", "1.1.0", &[&from]), &interrupted);
    let expected = "pietto package update: error: package_manifest: vendor/a/deps/b/deps/NOTES is \
                    no file of acme/b@1.0.0, whose directory update removes; move it out first.\n";
    assert_eq!(outcome, (2, String::new(), expected.to_owned()));
    assert_eq!(fs::read_to_string(&note).unwrap(), "mine");
    fs::remove_dir_all(note.parent().unwrap()).unwrap();
    assert_eq!(snapshot(&dir), before);
    fs::remove_dir_all(&dir).unwrap();
}

/// The reason for a rename that overlayfs refuses.
#[test]
fn a_directory_of_a_lower_layer_is_named_as_one() {
    let refusal = crate::walk::update::not_moved("deps/b", "deps/b.pietto-old", Errno::XDEV);
    assert_eq!(
        refusal.text.as_str().unwrap(),
        "Path deps/b could not be renamed to deps/b.pietto-old: it is in a lower layer of an \
         overlay file system, such as a container image; update a copy of the project."
    );
}
