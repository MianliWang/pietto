//! The package stream (Phase84 J1): a packed stream hashes to the package's D1 digest and
//! decodes to its files; a stream under another pin fails at the pin before any parse; each
//! malformed shape, re-pinned, fails at its exact stage; the loader's rules run on the hashed
//! bytes with the texts that loading the same bytes from the dependency's directory reports.

use std::path::Path;
use std::sync::Arc;

use pietto_package::_project::package_load_plan::{
    _build_package_load_plan_with, _validate_dependency_occurrences, LoadedPackage,
    PackageDependencyOccurrence,
};
use pietto_package::_project::package_loader::{
    _compute_package_content_sha256, LoadedRootPackage, PACKAGE_CONTENT_DOMAIN,
};
use pietto_package::_project::package_stream::{
    _PACKAGE_STREAM_BYTE_LIMIT, _decode_package_stream, _encode_package_stream, PackageStreamError,
    PackageStreamStage,
};
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;
use sha2::{Digest, Sha256};

use crate::forge::{self, FRAMES, MANIFEST_PATH, Manifest};

use PackageStreamStage::{ManifestNotFirst, RecordLength, RecordsDiffer, Tag, TrailingBytes};

/// The frames `_build_package_load_plan_with(.., FRAMES)` gives `_load_dependency_package`.
const LOAD_FRAMES: u32 = FRAMES - 1;

/// The stream, framed without the encoder: the tag, then each `(path, content)` record.
fn pack(records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut stream = PACKAGE_CONTENT_DOMAIN.to_vec();
    for (path, content) in records {
        stream.extend((path.len() as u64).to_be_bytes());
        stream.extend(path.as_bytes());
        stream.extend((content.len() as u64).to_be_bytes());
        stream.extend(*content);
    }
    stream
}

#[test]
fn the_encoder_writes_the_framing_that_the_pin_hashes() {
    let manifest = dep_manifest();
    let assets: [(&str, &[u8]); 2] = [("a.pietto", A), ("sub/b.pietto", B)];
    let stream = _encode_package_stream(&manifest, &assets);
    assert_eq!(stream, dep_stream());
    assert_eq!(
        sha256_hex(&stream),
        _compute_package_content_sha256(&manifest, &assets)
    );
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `ns/dep@1.0.0` with the modules `a.pietto` and `sub/b.pietto`.
fn dep_manifest() -> Vec<u8> {
    Manifest::package(1)
        .with_coordinate("ns", "dep", "1.0.0")
        .with_assets(&[
            ("module_source", "a.pietto"),
            ("module_source", "sub/b.pietto"),
        ])
        .bytes()
}

const A: &[u8] = b"shape A:\n    id: Int\n";
const B: &[u8] = b"shape B:\n    id: Int\n";

fn dep_stream() -> Vec<u8> {
    pack(&[
        (MANIFEST_PATH, &dep_manifest()),
        ("a.pietto", A),
        ("sub/b.pietto", B),
    ])
}

/// A root at `root` that declares `ns/dep@1.0.0` at `../dep` under `pin`.
fn root_declaring(project: &Path, pin: &str, extra: &[[&str; 5]]) -> Arc<LoadedRootPackage> {
    let mut dependencies = vec![["ns", "dep", "1.0.0", pin, "../dep"]];
    dependencies.extend_from_slice(extra);
    let digest = forge::write_package(
        project,
        "root",
        &Manifest::package(1)
            .with_dependencies(&dependencies)
            .bytes(),
    );
    forge::load_root(project, "root", &digest)
}

fn first_occurrence(root: &Arc<LoadedRootPackage>) -> Arc<PackageDependencyOccurrence> {
    let declaring = LoadedPackage::LoadedRootPackage(Arc::clone(root));
    let validated = _validate_dependency_occurrences(&declaring);
    assert!(validated.ok(), "{:?}", validated.errors);
    Arc::clone(&validated.occurrences[0])
}

/// The occurrence of the valid stream, re-pinned to each forged stream as the test needs.
fn occurrence(tag: &str) -> Arc<PackageDependencyOccurrence> {
    first_occurrence(&root_declaring(
        &forge::temp_dir(tag),
        &sha256_hex(&dep_stream()),
        &[],
    ))
}

fn repinned(
    occurrence: &PackageDependencyOccurrence,
    stream: &[u8],
) -> PackageDependencyOccurrence {
    PackageDependencyOccurrence {
        content_digest_pin: sha256_hex(stream),
        ..occurrence.clone()
    }
}

/// The decoder's outcome for `stream` under its own pin.
fn decode_repinned(
    occurrence: &PackageDependencyOccurrence,
    stream: &[u8],
) -> Result<(), PackageStreamError> {
    _decode_package_stream(&repinned(occurrence, stream), stream, LOAD_FRAMES).map(|_| ())
}

fn malformed(stage: PackageStreamStage) -> Result<(), PackageStreamError> {
    Err(PackageStreamError::Malformed(stage))
}

fn record(path: &str, content: &[u8]) -> Vec<u8> {
    pack(&[(path, content)])[PACKAGE_CONTENT_DOMAIN.len()..].to_vec()
}

#[test]
fn test_a_packed_stream_hashes_to_the_digest_and_decodes_to_its_files() {
    let stream = dep_stream();
    let manifest = dep_manifest();
    assert_eq!(
        sha256_hex(&stream),
        _compute_package_content_sha256(&manifest, &[("a.pietto", A), ("sub/b.pietto", B)])
    );
    let occurrence = occurrence("stream-valid");
    let decoded = _decode_package_stream(&occurrence, &stream, LOAD_FRAMES).expect("decodes");
    assert_eq!(decoded.manifest(), manifest.as_slice());
    assert_eq!(decoded.assets(), [A, B]);
    let paths: Vec<_> = decoded
        .catalog()
        .assets
        .iter()
        .map(|a| a.path.as_str())
        .collect();
    assert_eq!(paths, ["a.pietto", "sub/b.pietto"]);
    assert_eq!(
        *decoded.catalog().root_package.coordinate,
        *occurrence.coordinate
    );
}

#[test]
fn test_the_records_follow_the_manifests_asset_order_not_the_path_order() {
    let manifest = dep(&[("module_source", "z.pietto"), ("module_source", "a.pietto")]).bytes();
    let unsorted = pack(&[(MANIFEST_PATH, &manifest), ("z.pietto", B), ("a.pietto", A)]);
    assert_eq!(
        sha256_hex(&unsorted),
        _compute_package_content_sha256(&manifest, &[("z.pietto", B), ("a.pietto", A)])
    );
    let occurrence = occurrence("stream-unsorted");
    let pinned = repinned(&occurrence, &unsorted);
    let decoded = _decode_package_stream(&pinned, &unsorted, LOAD_FRAMES).expect("decodes");
    assert_eq!(decoded.assets(), [B, A]);
    let sorted = pack(&[(MANIFEST_PATH, &manifest), ("a.pietto", A), ("z.pietto", B)]);
    assert_eq!(
        decode_repinned(&occurrence, &sorted),
        malformed(RecordsDiffer)
    );
}

#[test]
fn test_a_stream_under_another_pin_fails_at_the_pin() {
    let occurrence = occurrence("stream-pin");
    let stream = dep_stream();
    let mut forged = vec![
        stream[..stream.len() - 1].to_vec(),
        [&stream[..], b"x"].concat(),
        Vec::new(),
        b"not a stream".to_vec(),
    ];
    let mut flipped = stream.clone();
    flipped[0] ^= 1;
    forged.push(flipped);
    for bytes in forged {
        assert_eq!(
            _decode_package_stream(&occurrence, &bytes, LOAD_FRAMES),
            Err(PackageStreamError::PinMismatch)
        );
    }
}

#[test]
fn test_a_stream_over_the_cap_is_refused_before_it_is_hashed() {
    let occurrence = occurrence("stream-cap");
    let mut bytes = vec![0; _PACKAGE_STREAM_BYTE_LIMIT];
    assert_eq!(
        _decode_package_stream(&occurrence, &bytes, LOAD_FRAMES),
        Err(PackageStreamError::PinMismatch)
    );
    bytes.push(0);
    assert_eq!(
        _decode_package_stream(&occurrence, &bytes, LOAD_FRAMES),
        Err(PackageStreamError::TooLarge)
    );
}

#[test]
fn test_each_truncation_fails_at_its_stage() {
    let occurrence = occurrence("stream-truncation");
    let stream = dep_stream();
    let tag = PACKAGE_CONTENT_DOMAIN.len();
    let manifest_end = tag + record(MANIFEST_PATH, &dep_manifest()).len();
    let a_end = manifest_end + record("a.pietto", A).len();
    for offset in 0..stream.len() {
        let expected = match offset {
            _ if offset < tag => Tag,
            _ if offset == tag => ManifestNotFirst,
            _ if offset == manifest_end || offset == a_end => RecordsDiffer,
            _ => RecordLength,
        };
        assert_eq!(
            decode_repinned(&occurrence, &stream[..offset]),
            malformed(expected),
            "offset {offset}"
        );
    }
    assert_eq!(decode_repinned(&occurrence, &stream), Ok(()));
}

#[test]
fn test_a_length_past_the_end_is_a_record_length_error() {
    let occurrence = occurrence("stream-length");
    let manifest = dep_manifest();
    let tag = PACKAGE_CONTENT_DOMAIN.to_vec();
    let length = |n: u64| n.to_be_bytes().to_vec();
    let path = MANIFEST_PATH.as_bytes();
    let rest = [record("a.pietto", A), record("sub/b.pietto", B)].concat();
    for forged in [
        [tag.clone(), length(u64::MAX), path.to_vec()].concat(),
        [tag.clone(), length(1 << 63), path.to_vec()].concat(),
        [
            tag.clone(),
            length(path.len() as u64),
            path.to_vec(),
            length(u64::MAX),
            manifest.clone(),
        ]
        .concat(),
        [
            tag.clone(),
            length(path.len() as u64),
            path.to_vec(),
            length(manifest.len() as u64 + rest.len() as u64 + 1),
            manifest.clone(),
            rest.clone(),
        ]
        .concat(),
        [tag.clone(), length(1)].concat(),
        [
            tag.clone(),
            record(MANIFEST_PATH, &manifest),
            length(8),
            b"a.pietto".to_vec(),
            length(u64::MAX),
        ]
        .concat(),
    ] {
        assert_eq!(
            decode_repinned(&occurrence, &forged),
            malformed(RecordLength)
        );
    }
}

#[test]
fn test_the_manifest_must_open_the_records_after_the_tag() {
    let occurrence = occurrence("stream-tag");
    let manifest = dep_manifest();
    let mut wrong_tag = dep_stream();
    wrong_tag[PACKAGE_CONTENT_DOMAIN.len() - 2] = b'2';
    for (forged, stage) in [
        (wrong_tag, Tag),
        (dep_stream()[1..].to_vec(), Tag),
        (PACKAGE_CONTENT_DOMAIN.to_vec(), ManifestNotFirst),
        (
            pack(&[
                ("a.pietto", A),
                (MANIFEST_PATH, &manifest),
                ("sub/b.pietto", B),
            ]),
            ManifestNotFirst,
        ),
        (
            pack(&[
                ("pietto-package.toml ", &manifest),
                ("a.pietto", A),
                ("sub/b.pietto", B),
            ]),
            ManifestNotFirst,
        ),
        (
            pack(&[
                ("./pietto-package.toml", &manifest),
                ("a.pietto", A),
                ("sub/b.pietto", B),
            ]),
            ManifestNotFirst,
        ),
    ] {
        assert_eq!(decode_repinned(&occurrence, &forged), malformed(stage));
    }
}

#[test]
fn test_the_records_are_the_manifests_assets_in_order_and_nothing_follows() {
    let occurrence = occurrence("stream-records");
    let manifest = dep_manifest();
    let m = (MANIFEST_PATH, manifest.as_slice());
    let stream = dep_stream();
    for (forged, stage) in [
        (pack(&[m, ("a.pietto", A)]), RecordsDiffer),
        (
            pack(&[m, ("sub/b.pietto", B), ("a.pietto", A)]),
            RecordsDiffer,
        ),
        (
            pack(&[m, ("a.pietto", A), ("x.pietto", A), ("sub/b.pietto", B)]),
            RecordsDiffer,
        ),
        (
            pack(&[m, ("conftest.py", A), ("sub/b.pietto", B)]),
            RecordsDiffer,
        ),
        (
            pack(&[m, ("./a.pietto", A), ("sub/b.pietto", B)]),
            RecordsDiffer,
        ),
        (
            pack(&[m, ("a.pietto", A), ("sub/b.pietto", B), m]),
            TrailingBytes,
        ),
        (
            [stream.clone(), record("conftest.py", b"import os\n")].concat(),
            TrailingBytes,
        ),
        ([stream.clone(), b"x".to_vec()].concat(), TrailingBytes),
        ([stream.clone(), vec![0; 16]].concat(), TrailingBytes),
    ] {
        assert_eq!(decode_repinned(&occurrence, &forged), malformed(stage));
    }
}

/// The files of a dependency package: its manifest and `(path, content)` assets.
struct Package {
    manifest: Vec<u8>,
    assets: Vec<(&'static str, Vec<u8>)>,
}

impl Package {
    fn stream(&self) -> Vec<u8> {
        let mut records = vec![(MANIFEST_PATH, self.manifest.as_slice())];
        records.extend(
            self.assets
                .iter()
                .map(|(path, content)| (*path, content.as_slice())),
        );
        pack(&records)
    }
}

fn package(manifest: Manifest, assets: &[(&'static str, &[u8])]) -> Package {
    Package {
        manifest: manifest.bytes(),
        assets: assets.iter().map(|(path, c)| (*path, c.to_vec())).collect(),
    }
}

fn dep(assets: &[(&str, &str)]) -> Manifest {
    Manifest::package(1)
        .with_coordinate("ns", "dep", "1.0.0")
        .with_assets(assets)
}

/// Loads `package` from `project/dep` through the load plan of a root that pins its stream, and
/// decodes its stream for that root's occurrence: the two report the same errors.
fn assert_decodes_as_it_loads(tag: &str, package: &Package) -> Vec<String> {
    let project = forge::temp_dir(tag);
    for (path, content) in std::iter::once((MANIFEST_PATH, &package.manifest))
        .chain(package.assets.iter().map(|(p, c)| (*p, c)))
    {
        let file = project.join("dep").join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("dir");
        std::fs::write(file, content).expect("file");
    }
    let stream = package.stream();
    let root = root_declaring(&project, &sha256_hex(&stream), &[]);
    let occurrence = first_occurrence(&root);
    let planned = _build_package_load_plan_with(&root, FRAMES);
    let decoded = _decode_package_stream(&occurrence, &stream, LOAD_FRAMES);
    match decoded {
        Ok(_) => assert!(planned.plan.is_some(), "{:?}", planned.errors),
        Err(PackageStreamError::Rejected(errors)) => {
            assert!(planned.plan.is_none() && planned.blockers.is_empty());
            assert_eq!(errors, planned.errors);
        }
        Err(other) => panic!("{tag}: {other:?}"),
    }
    planned.errors.iter().map(|e| e.message.clone()).collect()
}

#[test]
fn test_the_decoder_reports_what_loading_the_same_bytes_reports() {
    let ok: &[(&str, &[u8])] = &[("a.pietto", A)];
    let big = vec![b' '; 1_048_577];
    let prefix = "In dependency package ns/dep@1.0.0: ";
    let source_entry = "[[dependencies]]\nnamespace = \"ns\"\nname = \"x\"\nversion = \"1.0.0\"\n\
                        sha256 = \"{pin}\"\npath = \"../x\"\nsource = \"https://pkgs.example/{tail}\"";
    let entry = |version: &str, path: &str| {
        format!(
            "[[dependencies]]\nnamespace = \"ns\"\nname = \"x\"\nversion = \"{version}\"\n\
             sha256 = \"{}\"\npath = \"{path}\"",
            "c".repeat(64)
        )
    };
    let mut padded = dep(&[("module_source", "a.pietto")]).bytes();
    padded.extend(b"# ");
    padded.resize(1_048_577, b'x');
    let cases: Vec<(&str, Package, Vec<String>)> = vec![
        (
            "valid",
            package(dep(&[("module_source", "a.pietto")]), ok),
            vec![],
        ),
        (
            "kind",
            package(dep(&[("python", "a.pietto")]), ok),
            vec![format!(
                "{prefix}Package manifest assets[0].kind must be module_source."
            )],
        ),
        (
            "suffix",
            package(
                dep(&[("module_source", "conftest.py")]),
                &[("conftest.py", A)],
            ),
            vec![format!(
                "{prefix}Package manifest assets[0].path must end with .pietto."
            )],
        ),
        (
            "duplicate",
            Package {
                manifest: dep(&[("module_source", "a.pietto"), ("module_source", "a.pietto")])
                    .bytes(),
                assets: vec![("a.pietto", A.to_vec()), ("a.pietto", A.to_vec())],
            },
            vec![format!(
                "{prefix}Package manifest assets[1].path duplicates assets[0].path."
            )],
        ),
        (
            "coordinate",
            package(
                dep(&[("module_source", "a.pietto")]).with_coordinate("other", "dep", "1.0.0"),
                ok,
            ),
            vec![format!(
                "{prefix}Package dependency namespace must exactly match the loaded manifest \
                 namespace."
            )],
        ),
        (
            "toml",
            Package {
                manifest: b"schema_version = = 1\n".to_vec(),
                assets: vec![("a.pietto", A.to_vec())],
            },
            vec![format!("{prefix}Package manifest TOML is invalid.")],
        ),
        (
            "utf8",
            Package {
                manifest: b"schema_version = 1\nname = \"\xff\"\n".to_vec(),
                assets: vec![("a.pietto", A.to_vec())],
            },
            vec![format!(
                "{prefix}Package manifest must be valid UTF-8 TOML."
            )],
        ),
        (
            "manifest-size",
            Package {
                manifest: padded,
                assets: vec![("a.pietto", A.to_vec())],
            },
            vec![format!(
                "{prefix}Package manifest exceeds the maximum supported size of 1048576 bytes."
            )],
        ),
        (
            "asset-size",
            package(
                dep(&[
                    ("module_source", "a.pietto"),
                    ("module_source", "b.pietto"),
                    ("module_source", "c.pietto"),
                ]),
                &[("a.pietto", &big), ("b.pietto", A), ("c.pietto", &big)],
            ),
            vec![
                format!(
                    "{prefix}Package asset exceeds the maximum supported size of 1048576 bytes."
                ),
                format!(
                    "{prefix}Package asset exceeds the maximum supported size of 1048576 bytes."
                ),
            ],
        ),
        (
            "entry-version",
            package(
                dep(&[("module_source", "a.pietto")]).with_tail(entry("1.0", "../x")),
                ok,
            ),
            vec!["Package dependency version must be strict SemVer 2.0.0.".to_owned()],
        ),
        (
            "entry-escape",
            package(
                dep(&[("module_source", "a.pietto")]).with_tail(entry("1.0.0", "../../../x")),
                ok,
            ),
            vec!["Package dependency path escapes the pinned project root.".to_owned()],
        ),
        (
            "source",
            package(
                dep(&[("module_source", "a.pietto")]).with_tail(
                    source_entry
                        .replace("{pin}", &"c".repeat(64))
                        .replace("{tail}", "streams/"),
                ),
                ok,
            ),
            vec![format!(
                "{prefix}Package manifest dependencies[0].source is not a valid https location: \
                 path."
            )],
        ),
        (
            "unsorted",
            package(
                dep(&[("module_source", "z.pietto"), ("module_source", "a.pietto")]),
                &[("z.pietto", B), ("a.pietto", A)],
            ),
            vec![],
        ),
        (
            "utf8-path",
            package(
                dep(&[("module_source", "m\u{f6}d/\u{6a21}.pietto")]),
                &[("m\u{f6}d/\u{6a21}.pietto", A)],
            ),
            vec![],
        ),
        (
            "no-assets",
            package(dep(&[]), &[]),
            vec![format!(
                "{prefix}Package manifest assets must be one or more root [[assets]] entries."
            )],
        ),
        (
            "asset-escape",
            package(dep(&[("module_source", "../x.pietto")]), &[]),
            vec![format!(
                "{prefix}Package manifest assets[0].path is structurally invalid."
            )],
        ),
        (
            "asset-size-and-entry",
            package(
                dep(&[("module_source", "a.pietto")]).with_tail(entry("1.0", "../x")),
                &[("a.pietto", &big)],
            ),
            vec![format!(
                "{prefix}Package asset exceeds the maximum supported size of 1048576 bytes."
            )],
        ),
        (
            "entry-version-beside-source",
            package(
                dep(&[("module_source", "a.pietto")]).with_tail(format!(
                    "{}\nsource = \"https://pkgs.example/s\"",
                    entry("1.0", "../x")
                )),
                ok,
            ),
            vec!["Package dependency version must be strict SemVer 2.0.0.".to_owned()],
        ),
    ];
    for (tag, package, messages) in cases {
        assert_eq!(assert_decodes_as_it_loads(tag, &package), messages, "{tag}");
    }
}

#[test]
fn test_the_loader_kinds_and_paths_survive_decoding() {
    let occurrence = occurrence("stream-kinds");
    let big = vec![b' '; 1_048_577];
    let manifest = dep(&[("module_source", "a.pietto")]).bytes();
    let stream = pack(&[(MANIFEST_PATH, &manifest), ("a.pietto", &big)]);
    let Err(PackageStreamError::Rejected(errors)) =
        _decode_package_stream(&repinned(&occurrence, &stream), &stream, LOAD_FRAMES)
    else {
        panic!("an oversized module is refused");
    };
    assert_eq!(errors[0].kind, ProjectDiscoveryErrorKind::SourceRead);
    assert_eq!(
        errors[0].path.as_ref().and_then(|path| path.as_str()),
        Some("a.pietto")
    );
}

#[test]
fn test_each_stage_has_its_frozen_words() {
    let words: Vec<_> = [
        Tag,
        RecordLength,
        ManifestNotFirst,
        RecordsDiffer,
        TrailingBytes,
    ]
    .map(PackageStreamStage::text)
    .to_vec();
    assert_eq!(
        words,
        [
            "tag",
            "record length",
            "manifest not first",
            "records differ from the manifest's assets",
            "trailing bytes",
        ]
    );
}
