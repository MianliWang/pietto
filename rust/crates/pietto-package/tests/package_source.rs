//! A dependency's `source` (Phase84 J1): the https location grammar and its reasons, the key in
//! manifest schemas 1 to 3, its decoded-TOML escapes, and the conflict text that shows it.

use std::sync::Arc;

use pietto_package::_project::package_load_plan::_build_package_load_plan_with;
use pietto_package::_project::package_manifest::{
    _HTTPS_LOCATION_BYTE_LIMIT, _https_location_refusal, _normalize_package_manifest_at_path,
    HttpsLocationAuthor,
};
use pietto_package::_project::package_rejection::_diagnose_blocker;
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;

use crate::forge::{self, FRAMES, MANIFEST_PATH, Manifest};

use HttpsLocationAuthor::{CommandLine, Manifest as InManifest};

#[test]
fn test_each_refused_location_names_its_reason() {
    let long = format!(
        "https://pkgs.example/{}",
        "a".repeat(_HTTPS_LOCATION_BYTE_LIMIT)
    );
    let long_label = format!("https://{}.example", "a".repeat(64));
    let long_name = format!("https://{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(62));
    for (location, reason) in [
        (long.as_str(), "length"),
        ("", "scheme"),
        ("http://pkgs.example", "scheme"),
        ("HTTPS://pkgs.example", "scheme"),
        ("https:/pkgs.example", "scheme"),
        ("file:///streams", "scheme"),
        ("https://pkgs.example/a%20b", "character"),
        ("https://pkgs.example\\streams", "character"),
        ("https://pkgs.example/a b", "character"),
        ("https://pkgs.example/a\tb", "character"),
        ("https://pkgs.example/a\u{7f}", "character"),
        ("https://pkgs.example/caf\u{e9}", "character"),
        ("https://pkgs.example/?q", "query or fragment"),
        ("https://pkgs.example/a#b", "query or fragment"),
        ("https://@pkgs.example", "user information"),
        ("https://user:pw@pkgs/x", "user information"),
        ("https://", "host"),
        ("https:///streams", "host"),
        ("https://localhost", "host"),
        ("https://Pkgs.example", "host"),
        ("https://pkgs..example", "host"),
        ("https://.pkgs.example", "host"),
        ("https://pkgs.example.", "host"),
        ("https://-pkgs.example", "host"),
        ("https://pkgs-.example", "host"),
        ("https://pkgs_x.example", "host"),
        ("https://pkgs.123", "host"),
        ("https://pkgs.0x1f", "host"),
        ("https://pkgs.0x", "host"),
        (long_label.as_str(), "host"),
        (long_name.as_str(), "host"),
        ("https://[::1]/x", "host"),
        ("https://pkgs.example:", "port"),
        ("https://pkgs.example/", "path"),
        ("https://pkgs.example//x", "path"),
        ("https://pkgs.example/a/./b", "path"),
        ("https://pkgs.example/a/../b", "path"),
        ("https://pkgs.example/a@b", "path"),
        ("https://pkgs.example/a:b", "path"),
        ("https://pkgs.example/a+b", "path"),
    ] {
        for author in [CommandLine, InManifest] {
            assert_eq!(
                _https_location_refusal(location, author),
                Some(reason),
                "{location:?} {author:?}"
            );
        }
    }
}

#[test]
fn test_only_the_command_line_names_an_ipv4_literal_or_a_port() {
    for location in [
        "https://127.0.0.1",
        "https://10.0.0.255:8443/streams",
        "https://0.0.0.0:1/x",
        "https://pkgs.example:65535",
    ] {
        assert_eq!(
            _https_location_refusal(location, CommandLine),
            None,
            "{location}"
        );
    }
    for (location, reason) in [
        ("https://127.0.0.1", "host"),
        ("https://127.0.0.1:8443", "host"),
        ("https://pkgs.example:8443", "port"),
        ("https://pkgs.example:65535/x", "port"),
    ] {
        assert_eq!(
            _https_location_refusal(location, InManifest),
            Some(reason),
            "{location}"
        );
    }
    for (location, reason) in [
        ("https://127.0.0.01", "host"),
        ("https://256.0.0.1", "host"),
        ("https://1.2.3", "host"),
        ("https://1.2.3.4.5", "host"),
        ("https://pkgs.example:443", "port"),
        ("https://pkgs.example:0", "port"),
        ("https://pkgs.example:080", "port"),
        ("https://pkgs.example:65536", "port"),
        ("https://pkgs.example:8a", "port"),
        ("https://pkgs.example:1:2", "port"),
    ] {
        assert_eq!(
            _https_location_refusal(location, CommandLine),
            Some(reason),
            "{location}"
        );
    }
}

#[test]
fn test_a_location_is_one_spelling_of_a_base() {
    let longest = format!(
        "https://pkgs.example/{}",
        "a".repeat(_HTTPS_LOCATION_BYTE_LIMIT - "https://pkgs.example/".len())
    );
    let name_253 = format!("https://{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(61));
    for location in [
        "https://pkgs.example",
        "https://pkgs.example/streams",
        "https://a-b.c0.example/A-Z_a.z~0/x..y/...",
        "https://x.0xg",
        "https://1x.2a",
        longest.as_str(),
        name_253.as_str(),
    ] {
        for author in [CommandLine, InManifest] {
            assert_eq!(
                _https_location_refusal(location, author),
                None,
                "{location}"
            );
        }
    }
}

/// A manifest of schema `schema_version` whose one dependency entry ends with `line`.
fn manifest_with_entry_line(schema_version: i64, line: &str) -> Vec<u8> {
    Manifest::package(schema_version)
        .with_tail(format!(
            "[[dependencies]]\nnamespace = \"ns\"\nname = \"dep\"\nversion = \"1.0.0\"\n\
             sha256 = \"{}\"\npath = \"../dep\"\n{line}",
            "a".repeat(64)
        ))
        .bytes()
}

#[test]
fn test_a_source_is_kept_in_schemas_1_to_3() {
    for schema_version in 1..=3 {
        let bytes =
            manifest_with_entry_line(schema_version, "source = \"https://pkgs.example/streams\"");
        let result = _normalize_package_manifest_at_path(MANIFEST_PATH, &bytes, FRAMES);
        assert!(result.manifest.is_some(), "{:?}", result.errors);
        let manifest = result.manifest.expect("a manifest");
        assert_eq!(
            manifest.dependencies[0].source.as_deref(),
            Some("https://pkgs.example/streams")
        );
        let without = manifest_with_entry_line(schema_version, "");
        let result = _normalize_package_manifest_at_path(MANIFEST_PATH, &without, FRAMES);
        assert_eq!(
            result.manifest.expect("a manifest").dependencies[0].source,
            None
        );
    }
}

fn schema_errors(line: &str) -> Vec<(ProjectDiscoveryErrorKind, String)> {
    let bytes = manifest_with_entry_line(1, line);
    let result = _normalize_package_manifest_at_path(MANIFEST_PATH, &bytes, FRAMES);
    assert!(result.errors.iter().all(|error| {
        error.path.as_ref().and_then(|path| path.as_str()) == Some(MANIFEST_PATH)
    }));
    result
        .errors
        .iter()
        .map(|error| (error.kind, error.message.clone()))
        .collect()
}

#[test]
fn test_a_bad_source_is_a_schema_error_beside_the_entrys_other_errors() {
    let schema = ProjectDiscoveryErrorKind::ConfigSchema;
    let invalid = |reason: &str| {
        format!("Package manifest dependencies[0].source is not a valid https location: {reason}.")
    };
    assert_eq!(
        schema_errors("source = \"https://pkgs.example:8443\""),
        [(schema, invalid("port"))]
    );
    for value in [
        "1",
        "[\"https://pkgs.example\"]",
        "{ url = \"https://pkgs.example\" }",
    ] {
        assert_eq!(
            schema_errors(&format!("source = {value}")),
            [(
                schema,
                "Package manifest dependencies[0].source must be a string when present.".to_owned()
            )]
        );
    }
    assert_eq!(
        schema_errors("source = \"\"\nmirror = \"https://pkgs.example\""),
        [
            (schema, invalid("scheme")),
            (
                schema,
                "Package manifest dependencies[0] contains unsupported key: mirror.".to_owned()
            ),
        ]
    );
}

#[test]
fn test_each_decoded_toml_escape_class_in_a_source_is_a_character() {
    for escape in [
        "\\r",
        "\\n",
        "\\t",
        "\\u0000",
        "\\u001b",
        "\\u007f",
        "\\u00e9",
        "\\U0001F600",
    ] {
        assert_eq!(
            schema_errors(&format!("source = \"https://pkgs.example/a{escape}\"")),
            [(
                ProjectDiscoveryErrorKind::ConfigSchema,
                "Package manifest dependencies[0].source is not a valid https location: \
                 character."
                    .to_owned()
            )],
            "{escape}"
        );
    }
    assert_eq!(
        schema_errors("source = 'https://pkgs.example/a\\n'"),
        [(
            ProjectDiscoveryErrorKind::ConfigSchema,
            "Package manifest dependencies[0].source is not a valid https location: character."
                .to_owned()
        )]
    );
}

/// The conflict message of a root whose two entries for one package differ only in `sources`.
fn conflict_message(tag: &str, sources: [Option<&str>; 2]) -> Option<String> {
    let project = forge::temp_dir(tag);
    let digest = forge::write_package(
        &project,
        "dep",
        &Manifest::package(1)
            .with_coordinate("ns", "dep", "1.0.0")
            .bytes(),
    );
    let entries: Vec<String> = sources
        .iter()
        .map(|source| {
            let line = source.map_or(String::new(), |s| format!("source = \"{s}\"\n"));
            format!(
                "[[dependencies]]\nnamespace = \"ns\"\nname = \"dep\"\nversion = \"1.0.0\"\n\
                 sha256 = \"{digest}\"\npath = \"../dep\"\n{line}"
            )
        })
        .collect();
    let root_digest = forge::write_package(
        &project,
        "root",
        &Manifest::package(1).with_tail(entries.join("\n")).bytes(),
    );
    let root = forge::load_root(&project, "root", &root_digest);
    let result = _build_package_load_plan_with(
        &LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(&root)),
        FRAMES,
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    result
        .blockers
        .first()
        .map(|blocker| _diagnose_blocker(blocker).message.clone())
}

#[test]
fn test_two_entries_that_differ_only_in_source_conflict_and_say_so() {
    let source = "https://pkgs.example/streams";
    let entry = |n: usize, source: &str| {
        format!(
            "namespace='example', name='root', version='1.0.0' --dependency[{n}] path='../dep' \
             resolved='dep'{source}--> namespace='ns', name='dep', version='1.0.0'"
        )
    };
    let quoted = format!(" source='{source}'");
    assert_eq!(
        conflict_message("source-conflict", [None, Some(source)]),
        Some(format!(
            "Dependency conflict (non-identical dependency occurrences converge on one \
             authority): {} | {}. No package winner was selected.",
            entry(0, ""),
            entry(1, &quoted)
        ))
    );
    assert_eq!(
        conflict_message("source-same", [Some(source), Some(source)]),
        None
    );
    assert_eq!(conflict_message("source-none", [None, None]), None);
}
