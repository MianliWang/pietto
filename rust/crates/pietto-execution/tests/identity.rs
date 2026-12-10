//! `execution::_identity`: the native build's identity holds only while the loaded extension, the
//! marker and every `.py` file are the files one pietto RECORD lists, and the ANTLR runtime's `.py`
//! files the ones its one RECORD lists (lead rulings R-W9-33, R-W9-52); otherwise the installed
//! code gives a new identity where the pure build does and refuses where it refuses (R-W9-53),
//! the ANTLR runtime's one owner on `sys.path` and its release being the shell's to find. The
//! ADBC driver library loads only while it is the file its one pinned distribution's RECORD lists
//! (R-W9-42).

use pietto_execution::execution::_identity::{
    MARKER, native_identity, native_identity_alone, record_hash, recorded_library,
};
use std::fs;
use std::path::{Path, PathBuf};

const BUILT: &str = "5f0c7d2be1a2f3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c";

/// A site dir with `pietto/_native.abi3.so`, the marker, two pietto `.py` files, the ANTLR
/// runtime (two `.py` files its RECORD lists) and `pietto-0.2.2.dist-info/RECORD` listing what
/// `rows` gives (`None`: the true hash).
fn site(name: &str, marker: &str, rows: &[(&str, Option<&str>)]) -> PathBuf {
    let site = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("identity")
        .join(name);
    let _ = fs::remove_dir_all(&site);
    for dir in [
        "pietto/_project",
        "pietto-0.2.2.dist-info",
        "antlr4",
        "antlr4_python3_runtime-4.13.2.dist-info",
    ] {
        fs::create_dir_all(site.join(dir)).unwrap();
    }
    fs::write(site.join(SO), b"\x7fELF native bytes").unwrap();
    fs::write(site.join("pietto").join(MARKER), marker).unwrap();
    fs::write(site.join(INIT), "").unwrap();
    fs::write(site.join(PY), "x = 1\n").unwrap();
    fs::write(site.join(ANTLR), "").unwrap();
    fs::write(site.join(LEXER), "class Lexer: pass\n").unwrap();
    record(
        &site,
        "antlr4_python3_runtime-4.13.2.dist-info",
        &[
            (ANTLR, None),
            (LEXER, None),
            ("../../../bin/pygrun", Some("sha256=x")),
        ],
    );
    record(&site, "pietto-0.2.2.dist-info", rows);
    site
}

fn record(site: &Path, dist: &str, rows: &[(&str, Option<&str>)]) {
    let text: String = rows
        .iter()
        .map(|(path, hash)| {
            let hash = hash.map_or_else(
                || record_hash(&fs::read(site.join(path)).unwrap()),
                str::to_owned,
            );
            format!("{path},{hash},0\n")
        })
        .collect();
    fs::write(
        site.join(dist).join("RECORD"),
        text + &format!("{dist}/RECORD,,\n"),
    )
    .unwrap();
    let version = dist.trim_end_matches(".dist-info").split_once('-');
    metadata(site, dist, version.map_or("", |(_, version)| version));
}

/// The METADATA an installer writes, naming `version`.
fn metadata(site: &Path, dist: &str, version: &str) {
    let text = format!("Metadata-Version: 2.1\nName: x\nVersion: {version}\n\nA description.\n");
    fs::write(site.join(dist).join("METADATA"), text).unwrap();
}

const SO: &str = "pietto/_native.abi3.so";
const MARK: &str = "pietto/_native.marker";
const INIT: &str = "pietto/__init__.py";
const PY: &str = "pietto/_project/loading.py";
const ANTLR: &str = "antlr4/__init__.py";
const LEXER: &str = "antlr4/Lexer.py";
/// What a wheel's RECORD lists: the extension, the marker, the `.py` files and data files.
const ALL: [(&str, Option<&str>); 5] = [
    (INIT, None),
    (PY, None),
    (SO, None),
    (MARK, None),
    ("pietto/generated/Pietto.tokens", Some("sha256=x")),
];

/// The pietto `.py` rows (true hashes), then `rows`.
fn with<'a>(rows: &[(&'a str, Option<&'a str>)]) -> Vec<(&'a str, Option<&'a str>)> {
    [(INIT, None), (PY, None)]
        .iter()
        .chain(rows)
        .copied()
        .collect()
}

fn identity(site: &Path) -> Option<String> {
    released(site, "4.13.2")
}

/// The identity with the ANTLR release the shell found (`owner_versions`' one owner).
fn released(site: &Path, release: &str) -> Option<String> {
    native_identity(&site.join(SO), &site.join(ANTLR), release, BUILT)
}

#[test]
fn record_hash_is_wheel_records() {
    // maturin's RECORD row for a one-byte "\n" file.
    assert_eq!(
        record_hash(b"\n"),
        "sha256=AbpHGcgLb-kRsJGnwFEktk7uzpZOCcBY74-YBdrKVGs"
    );
}

/// The identity a changed install gives (R-W9-53): not refused and not the build's, as a pure
/// install computes a new identity after any change.
fn moved(site: &Path) -> String {
    let moved = identity(site).expect("a changed install keeps an identity");
    assert_ne!(moved, BUILT);
    assert_eq!(moved.len(), 64);
    moved
}

#[test]
fn a_recorded_build_gives_its_identity_and_a_change_a_new_one() {
    let twin = site("ok-twin", BUILT, &ALL);
    let site = site("ok", BUILT, &ALL);
    assert_eq!(identity(&site).as_deref(), Some(BUILT));
    // Every call reads the files again: a changed extension, pietto `.py` file or ANTLR `.py`
    // file (a new mtime, or the same length) gives a new identity, each its own and the same for
    // the same bytes wherever installed; the restored one gives the build's again.
    let mut seen = std::collections::BTreeSet::new();
    for (file, changed) in [
        (SO, &b"\x7fELF native bytez"[..]),
        (PY, b"x = 2\n"),
        (INIT, b"# edited\n"),
        (LEXER, b"class Lexer: pas\n"),
        (ANTLR, b"\n"),
    ] {
        let good = fs::read(site.join(file)).unwrap();
        fs::write(site.join(file), changed).unwrap();
        fs::write(twin.join(file), changed).unwrap();
        let moved = moved(&site);
        assert_eq!(identity(&twin).as_ref(), Some(&moved), "{file}");
        assert!(seen.insert(moved.clone()), "{file}");
        fs::write(site.join(file), &good).unwrap();
        fs::write(twin.join(file), &good).unwrap();
        assert_eq!(identity(&site).as_deref(), Some(BUILT), "{file}");
        fs::write(site.join(file), changed).unwrap();
        assert_eq!(identity(&site), Some(moved), "{file}");
        fs::write(site.join(file), good).unwrap();
        assert_eq!(identity(&site).as_deref(), Some(BUILT), "{file}");
    }
}

#[test]
fn a_recorded_code_file_missing_or_added_gives_a_new_identity() {
    let missing = site("missing-py", BUILT, &ALL);
    fs::remove_file(missing.join(PY)).unwrap();
    let gone = moved(&missing);
    let lexer = site("missing-antlr", BUILT, &ALL);
    fs::remove_file(lexer.join(LEXER)).unwrap();
    assert_ne!(moved(&lexer), gone);
    // A row whose hash is not the file's leaves the build unproven: the installed code's identity.
    let stale = site(
        "stale-py",
        BUILT,
        &[
            (INIT, None),
            (PY, Some("sha256=x")),
            (SO, None),
            (MARK, None),
        ],
    );
    moved(&stale);
    // A `.py` file the RECORD does not list changes the identity, as it changes the pure one:
    // here a package that shadows a recorded module; a data file does not.
    let added = site("added-py", BUILT, &ALL);
    fs::create_dir_all(added.join("pietto/_project/loading")).unwrap();
    fs::write(added.join("pietto/_project/loading/__init__.py"), "").unwrap();
    let package = moved(&added);
    fs::remove_dir_all(added.join("pietto/_project/loading")).unwrap();
    fs::write(added.join("pietto/_project/notes.txt"), "").unwrap();
    assert_eq!(identity(&added).as_deref(), Some(BUILT));
    // `*.py` matches case-blind only on Windows, as pathlib's glob does: elsewhere a `.PY` file
    // is a data file.
    fs::write(added.join("pietto/_project/notes.PY"), "").unwrap();
    if cfg!(windows) {
        moved(&added);
    } else {
        assert_eq!(identity(&added).as_deref(), Some(BUILT));
    }
    fs::remove_file(added.join("pietto/_project/notes.PY")).unwrap();
    fs::write(added.join("antlr4/extra.py"), "").unwrap();
    assert_ne!(moved(&added), package);
}

#[test]
fn a_symlinked_code_file_refuses() {
    // A symlinked `.py` file refuses, as it refuses the pure identity, even with its bytes.
    #[cfg(unix)]
    {
        let linked = site("linked-py", BUILT, &ALL);
        fs::rename(linked.join(PY), linked.join("real.py")).unwrap();
        std::os::unix::fs::symlink(linked.join("real.py"), linked.join(PY)).unwrap();
        assert_eq!(identity(&linked), None);
        let added = site("linked-added", BUILT, &ALL);
        std::os::unix::fs::symlink(added.join(LEXER), added.join("antlr4/extra.py")).unwrap();
        assert_eq!(identity(&added), None);
    }
}

#[test]
fn an_unreadable_code_file_refuses() {
    // A directory named `*.py` cannot be read as a code file: it refuses, as the pure identity
    // now refuses it (`COMPILED_CODE_ORIGIN`, w80 L1-ID-4), and removing it restores the build.
    let unreadable = site("unreadable-py", BUILT, &ALL);
    fs::create_dir(unreadable.join("pietto/_project/unreadable.py")).unwrap();
    assert_eq!(identity(&unreadable), None);
    fs::remove_dir(unreadable.join("pietto/_project/unreadable.py")).unwrap();
    assert_eq!(identity(&unreadable).as_deref(), Some(BUILT));
}

#[test]
fn an_antlr_runtime_without_one_owner_beside_it_is_not_the_build() {
    // The shell refuses a runtime without one owner on `sys.path` before it asks; one without
    // its one recorded owner beside it is hashed as installed, and a missing runtime refuses.
    let unowned = site("antlr-unowned", BUILT, &ALL);
    record(
        &unowned,
        "antlr4_python3_runtime-4.13.2.dist-info",
        &[(LEXER, None)],
    );
    let installed = moved(&unowned);
    let two = site("antlr-two", BUILT, &ALL);
    let dist = "antlr4_python3_runtime-4.13.1.dist-info";
    fs::create_dir_all(two.join(dist)).unwrap();
    record(&two, dist, &[(ANTLR, None), (LEXER, None)]);
    assert_eq!(moved(&two), installed);
    assert_eq!(
        native_identity(
            &two.join(SO),
            &two.join("antlr4/missing.py"),
            "4.13.2",
            BUILT
        ),
        None
    );
}

#[test]
fn another_antlr_release_gives_its_own_identity() {
    // The pure identity names the one owner's release: an upgrade (or any other release) of the
    // runtime with the same files gives a new identity, each release its own.
    let mut seen = std::collections::BTreeSet::new();
    for release in ["4.13.3", "4.13.4"] {
        let other = site(&format!("antlr-{release}"), BUILT, &ALL);
        let dist = format!("antlr4_python3_runtime-{release}.dist-info");
        fs::rename(
            other.join("antlr4_python3_runtime-4.13.2.dist-info"),
            other.join(&dist),
        )
        .unwrap();
        record(&other, &dist, &[(ANTLR, None), (LEXER, None)]);
        let moved = released(&other, release).expect("an installed identity");
        assert_ne!(moved, BUILT);
        assert!(seen.insert(moved), "{release}");
    }
}

#[test]
fn a_dist_info_without_a_record_owns_nothing() {
    // A same-named dist-info without a RECORD beside the real one (left by a broken install, say)
    // has no files, as `owner_versions` finds (`files` None): the build keeps its identity (lead
    // L2 ruling 3b, w84 TRUST-8). So does one that is a file, or whose RECORD is a directory.
    let site = site("stray", BUILT, &ALL);
    for dist in [
        "pietto-0.0.1.dist-info",
        "antlr4_python3_runtime-4.13.1.dist-info",
    ] {
        fs::create_dir_all(site.join(dist)).unwrap();
        metadata(&site, dist, "0.0.1");
    }
    fs::write(site.join("pietto-0.0.2.dist-info"), "").unwrap();
    fs::create_dir_all(site.join("antlr4_python3_runtime-4.13.0.dist-info/RECORD")).unwrap();
    assert_eq!(identity(&site).as_deref(), Some(BUILT));
    // One whose RECORD lists the file is a second owner: not the build.
    record(
        &site,
        "antlr4_python3_runtime-4.13.1.dist-info",
        &[(ANTLR, None)],
    );
    moved(&site);
    let drivers = driver_site("stray", "1.13.0", None);
    fs::create_dir_all(drivers.join("adbc_driver_postgresql-1.12.0.dist-info")).unwrap();
    assert!(driver(&drivers));
}

#[test]
fn a_release_is_the_metadata_version() {
    // `importlib.metadata` reads a distribution's version from its METADATA, not from its
    // directory's name (lead L2 ruling 3b): a runtime whose directory names another release is
    // still the build's, and one whose METADATA names another is hashed as that release.
    let renamed = site("antlr-renamed", BUILT, &ALL);
    let dist = "antlr4_python3_runtime-9.9.9.dist-info";
    fs::rename(
        renamed.join("antlr4_python3_runtime-4.13.2.dist-info"),
        renamed.join(dist),
    )
    .unwrap();
    assert_eq!(identity(&renamed).as_deref(), Some(BUILT));
    // The first `Version` header, named in any case; the description is not a header.
    let headers = "Metadata-Version: 2.1\nversion:  4.13.2\nVersion: 9.9.9\n\nVersion: 9.9.8\n";
    fs::write(renamed.join(dist).join("METADATA"), headers).unwrap();
    assert_eq!(identity(&renamed).as_deref(), Some(BUILT));
    fs::write(
        renamed.join(dist).join("METADATA"),
        "Name: x\n\nVersion: 4.13.2\n",
    )
    .unwrap();
    moved(&renamed);
    let other = site("antlr-metadata", BUILT, &ALL);
    metadata(&other, "antlr4_python3_runtime-4.13.2.dist-info", "4.13.3");
    let moved = released(&other, "4.13.3").expect("an installed identity");
    assert_ne!(moved, BUILT);
    // The driver library's distribution too.
    let drivers = driver_site("renamed", "1.12.0", None);
    metadata(
        &drivers,
        "adbc_driver_postgresql-1.12.0.dist-info",
        "1.13.0",
    );
    assert!(driver(&drivers));
    let drivers = driver_site("metadata", "1.13.0", None);
    metadata(
        &drivers,
        "adbc_driver_postgresql-1.13.0.dist-info",
        "1.12.0",
    );
    assert!(!driver(&drivers));
}

#[test]
fn a_changed_marker_gives_a_new_identity() {
    let site = site("marker", BUILT, &with(&[(SO, None), (MARK, None)]));
    fs::write(site.join(MARK), BUILT.replace('5', "6")).unwrap();
    moved(&site);
}

#[test]
fn a_marker_of_another_build_gives_a_new_identity() {
    let other = BUILT.replace('5', "6");
    let site = site("other", &other, &with(&[(SO, None), (MARK, None)]));
    moved(&site);
}

#[test]
fn an_unrecorded_file_gives_a_new_identity_and_a_missing_marker_refuses() {
    let unlisted_marker = site("unlisted-marker", BUILT, &with(&[(SO, None)]));
    let unlisted = moved(&unlisted_marker);
    let unlisted_so = site("unlisted-so", BUILT, &with(&[(MARK, None)]));
    // The same installed files: the same identity, whichever row is missing.
    assert_eq!(moved(&unlisted_so), unlisted);
    let other_hash = site(
        "other-hash",
        BUILT,
        &with(&[(SO, Some("sha384=abc")), (MARK, None)]),
    );
    assert_eq!(moved(&other_hash), unlisted);
    let missing_marker = site("missing-marker", BUILT, &with(&[(SO, None), (MARK, None)]));
    fs::remove_file(missing_marker.join(MARK)).unwrap();
    assert_eq!(identity(&missing_marker), None);
}

#[test]
fn two_owners_give_a_new_identity() {
    let site = site("two", BUILT, &with(&[(SO, None), (MARK, None)]));
    fs::create_dir_all(site.join("pietto-0.2.3.dist-info")).unwrap();
    record(
        &site,
        "pietto-0.2.3.dist-info",
        &with(&[(SO, None), (MARK, None)]),
    );
    moved(&site);
}

const LIB: &str = "adbc_driver_postgresql/libadbc_driver_postgresql.so";

/// A site dir with the driver package and `adbc_driver_postgresql-{version}.dist-info/RECORD`
/// listing the library as `hash` gives (`None`: the true hash).
fn driver_site(name: &str, version: &str, hash: Option<&str>) -> PathBuf {
    let site = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("identity-adbc")
        .join(name);
    let _ = fs::remove_dir_all(&site);
    fs::create_dir_all(site.join("adbc_driver_postgresql")).unwrap();
    fs::write(site.join(LIB), b"\x7fELF driver bytes").unwrap();
    fs::write(site.join("adbc_driver_postgresql/__init__.py"), "").unwrap();
    driver_record(&site, version, hash);
    site
}

fn driver_record(site: &Path, version: &str, hash: Option<&str>) {
    let dist = format!("adbc_driver_postgresql-{version}.dist-info");
    fs::create_dir_all(site.join(&dist)).unwrap();
    let hash = hash.map_or_else(
        || record_hash(&fs::read(site.join(LIB)).unwrap()),
        str::to_owned,
    );
    let text = format!(
        "adbc_driver_postgresql/__init__.py,sha256=x,0\n{LIB},{hash},19\n{dist}/RECORD,,\n"
    );
    fs::write(site.join(&dist).join("RECORD"), text).unwrap();
    metadata(site, &dist, version);
}

fn driver(site: &Path) -> bool {
    recorded_library(&site.join(LIB), "adbc-driver-postgresql", "1.13.0")
}

#[test]
fn the_recorded_driver_library_loads() {
    let site = driver_site("ok", "1.13.0", None);
    assert!(driver(&site));
    // Every call reads the file again: changed bytes refuse, the restored ones pass.
    let good = fs::read(site.join(LIB)).unwrap();
    fs::write(site.join(LIB), b"\x7fELF driver bytez").unwrap();
    assert!(!driver(&site));
    fs::write(site.join(LIB), good).unwrap();
    assert!(driver(&site));
    fs::remove_file(site.join(LIB)).unwrap();
    assert!(!driver(&site));
}

#[test]
fn a_driver_library_not_recorded_by_the_pinned_distribution_refuses() {
    assert!(!driver(&driver_site("version", "1.12.0", None)));
    assert!(!driver(&driver_site(
        "algorithm",
        "1.13.0",
        Some("sha384=abc")
    )));
    let unlisted = driver_site("unlisted", "1.13.0", None);
    fs::write(
        unlisted.join("adbc_driver_postgresql-1.13.0.dist-info/RECORD"),
        "adbc_driver_postgresql/__init__.py,sha256=x,0\n",
    )
    .unwrap();
    assert!(!driver(&unlisted));
    let two = driver_site("two", "1.13.0", None);
    driver_record(&two, "1.12.0", None);
    assert!(!driver(&two));
}

#[test]
fn without_the_runtime_a_recorded_build_gives_its_identity_and_a_change_a_new_one() {
    // R-L5-8: the shell ships no ANTLR runtime; its files neither hold nor move the identity.
    let site = site("alone", BUILT, &ALL);
    let alone = |site: &Path| native_identity_alone(&site.join(SO), BUILT);
    assert_eq!(alone(&site).as_deref(), Some(BUILT));
    fs::write(site.join(LEXER), "changed\n").unwrap();
    assert_eq!(alone(&site).as_deref(), Some(BUILT));
    fs::write(site.join(PY), "x = 2\n").unwrap();
    let moved = alone(&site).expect("a changed install keeps an identity");
    assert_ne!(moved, BUILT);
    // The digest itself, recomputed from its rule (tag, sections, each part length-framed) by
    // `stage2/prep/mutgap-core4/identity_vector.py`: unframed parts would make it ambiguous.
    assert_eq!(
        moved,
        "4d6cd821f6debc34d5555fb569d7936c2bc5837df07987ee084773baf11255d5"
    );
    // Not the identity that also hashes the runtime.
    assert_ne!(Some(moved), identity(&site));
}
