//! Mirror of `pietto._project.package_manifest` (`src/pietto/_project/package_manifest.py`, 2040 lines; Pietto 191f0eed).
//!
//! Private package manifest normalization and root package validation. Python's exact-type
//! guards (`type(self) is not X`, `_require_exact_tuple`, the `__new__` refusals of the result
//! classes) are the Rust types. `frames` counts Python frames as in [`crate::_project::config`].
#![allow(non_snake_case)] // Python's module constants that became functions keep their names

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectRootPackageActivation,
};
use pietto_project_core::_project::module_carrier::_is_normalized_project_relative_path;
use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogLookupIdentity, ExtensionCatalogEntryFamily, ExtensionCatalogLookupScope,
    ExtensionCatalogTypeReference, ExtensionCatalogTypeReferenceKind, PostgreSQLCallableIdentity,
    PostgreSQLCastIdentity, PostgreSQLOperatorArity, PostgreSQLOperatorIdentity,
};
use pietto_semantic::semantic::extension_signature_requirements::{
    ExtensionSignatureRequirementSelector, ExtensionSignatureRequirementSelectorOccurrence,
    ExtensionSignatureRequirementSelectors,
};
use pietto_toml::_project::toml_text::{Error as TomlTextError, load_toml_text};
use pietto_toml::value::{Table, Value};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::config::{
    _entry_probe_positions, _insert_header_probes, _mapping_probe_positions, _remove_entry_probes,
    _remove_mapping_probes, HeaderMatch, HeaderPattern, RecursionError,
};

type Checked<T> = Result<T, RecursionError>;

/// py: `_project/package_manifest.py:43`
pub const _PACKAGE_MANIFEST_FILENAME: &str = "pietto-package.toml";

/// py: `_project/package_manifest.py:44`
pub const _PACKAGE_MANIFEST_BYTE_LIMIT: usize = 1_048_576;

/// py: `_project/package_manifest.py:45`
pub const _SCHEMA_V1_TOP_LEVEL_KEYS: &[&str] = &[
    "schema_version",
    "namespace",
    "name",
    "version",
    "assets",
    "dependencies",
];

/// py: `_project/package_manifest.py:53`
pub const _SCHEMA_V2_TOP_LEVEL_KEYS: &[&str] = &[
    "schema_version",
    "namespace",
    "name",
    "version",
    "assets",
    "dependencies",
    "capability_requirements",
];

/// py: `_project/package_manifest.py:54`
pub const _TOP_LEVEL_KEYS: &[&str] = &[
    "schema_version",
    "namespace",
    "name",
    "version",
    "assets",
    "dependencies",
    "capability_requirements",
    "extension_signature_selectors",
];

/// py: `_project/package_manifest.py:55`
pub const _ASSET_KEYS: &[&str] = &["kind", "path"];

/// py: `_project/package_manifest.py:56`
pub const _DEPENDENCY_KEYS: &[&str] = &["namespace", "name", "version", "sha256", "path"];

/// The optional keys of a `[[dependencies]]` entry (Phase84): each is an https location.
pub const _DEPENDENCY_OPTIONAL_KEYS: &[&str] = &["source"];

/// py: `_project/package_manifest.py:57`
pub const _CAPABILITY_REQUIREMENT_KEYS: &[&str] = &[
    "domain",
    "subject",
    "operation",
    "operands",
    "context",
    "dialect",
    "extension",
];

/// py: `_project/package_manifest.py:66`
pub const _CAPABILITY_REQUIREMENT_OPTIONAL_TEXT_KEYS: &[&str] =
    &["subject", "operation", "context", "dialect", "extension"];

/// py: `_project/package_manifest.py:73`
pub const _CAPABILITY_DOMAIN_VALUES: &[&str] = &[
    "logical_type",
    "literal",
    "parameter",
    "scalar_function",
    "unary_operator",
    "binary_operator",
    "comparison",
    "null_test",
    "clause",
    "aggregate",
    "window_function",
    "expression_stage",
    "conversion",
    "dialect_lowering",
    "extension_signature",
];

/// py: `_project/package_manifest.py:92`
pub const _ASSET_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["assets"],
};

/// py: `_project/package_manifest.py:96`
pub const _DEPENDENCY_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["dependencies"],
};

/// py: `_project/package_manifest.py:100`
pub const _CAPABILITY_REQUIREMENTS_HEADER: HeaderPattern = HeaderPattern {
    brackets: 1,
    path: &["capability_requirements"],
};

/// py: `_project/package_manifest.py:104`
pub const _CAPABILITY_REQUIREMENT_ENTRY_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["capability_requirements", "entries"],
};

/// py: `_project/package_manifest.py:109`
pub const _EXTENSION_SIGNATURE_SELECTOR_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["extension_signature_selectors"],
};

/// py: `_project/package_manifest.py:113`
pub const _EXTENSION_SIGNATURE_INPUT_TYPE_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["extension_signature_selectors", "input_types"],
};

/// py: `_project/package_manifest.py:118`
pub const _EXTENSION_SIGNATURE_OPERAND_TYPE_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["extension_signature_selectors", "operand_types"],
};

/// py: `_project/package_manifest.py:123`
pub const _EXTENSION_SIGNATURE_SOURCE_TYPE_HEADER: HeaderPattern = HeaderPattern {
    brackets: 1,
    path: &["extension_signature_selectors", "source_type"],
};

/// py: `_project/package_manifest.py:128`
pub const _EXTENSION_SIGNATURE_TARGET_TYPE_HEADER: HeaderPattern = HeaderPattern {
    brackets: 1,
    path: &["extension_signature_selectors", "target_type"],
};

/// py: `_project/package_manifest.py:133`
pub const _SELECTOR_COMMON_KEYS: &[&str] = &["requirement_position", "family"];

/// py: `_project/package_manifest.py:134`
pub const _SELECTOR_FAMILY_KEYS: &[(&str, &[&str])] = &[
    ("native_type", &["physical_name"]),
    ("scalar_function", &["sql_name", "input_types"]),
    ("aggregate", &["sql_name", "input_types"]),
    ("operator", &["operator_name", "arity", "operand_types"]),
    ("cast", &["source_type", "target_type"]),
];

/// py: `_project/package_manifest.py:141`
pub const _SELECTOR_TYPE_KEYS: &[&str] = &["kind", "physical_name"];

/// py: `_project/package_manifest.py:142`
#[must_use]
pub fn _SELECTOR_TYPE_KINDS(value: &str) -> Option<ExtensionCatalogTypeReferenceKind> {
    match value {
        "postgres_builtin" => Some(ExtensionCatalogTypeReferenceKind::PostgresBuiltin),
        "extension_native" => Some(ExtensionCatalogTypeReferenceKind::ExtensionNative),
        _ => None,
    }
}

/// py: `_project/package_manifest.py:146`: `re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*:").match`.
#[must_use]
pub fn _URI_SCHEME(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes
            .find(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')))
            .is_some_and(|b| b == b':')
}

/// py: `_project/package_manifest.py:147`: `re.compile(r"[0-9a-f]{64}").fullmatch`.
#[must_use]
pub fn _CONTENT_SHA256_PIN(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Who names an https location. What a manifest may name is the owner's question N1 (Phase84);
/// [`_https_location_refusal`] is the one place its answer changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpsLocationAuthor {
    /// `pietto fetch --from`: the user's own location, which may also name an IPv4 literal and
    /// a port.
    CommandLine,
    /// A `[[dependencies]]` entry's `source`: a DNS name on the default port only.
    Manifest,
}

/// The most bytes an https location has.
pub const _HTTPS_LOCATION_BYTE_LIMIT: usize = 1024;

/// The reason `location` is not one https location base, or `None` when it is one:
/// `https://` HOST [`:` PORT] *(`/` SEGMENT), at most [`_HTTPS_LOCATION_BYTE_LIMIT`] bytes, with
/// one spelling per location. The first failing check names the reason, in this order:
/// `length`; `scheme`; `character` (a percent-escape, backslash, space, control or non-ASCII
/// byte anywhere); `query or fragment`; `user information` (an `@` before the path); `host`;
/// `port`; `path`. HOST is two or more lowercase letter-digit-hyphen labels of 1 to 63 bytes
/// with no hyphen at either end, at most 253 bytes, whose last label is not a number (all
/// digits, or `0x` and hex digits): a strict subset of the DNS names rustls' `ServerName`
/// accepts. Only [`HttpsLocationAuthor::CommandLine`] may name an IPv4 dotted quad as HOST and
/// a PORT (1 to 65535 with no leading zero, not 443). A SEGMENT is one or more of
/// `A-Z a-z 0-9 - . _ ~` and never `.` or `..`, so there is no empty segment or trailing `/`.
#[must_use]
pub fn _https_location_refusal(
    location: &str,
    author: HttpsLocationAuthor,
) -> Option<&'static str> {
    if location.len() > _HTTPS_LOCATION_BYTE_LIMIT {
        return Some("length");
    }
    let Some(rest) = location.strip_prefix("https://") else {
        return Some("scheme");
    };
    if rest
        .bytes()
        .any(|b| matches!(b, b'%' | b'\\' | b' ') || b.is_ascii_control() || !b.is_ascii())
    {
        return Some("character");
    }
    if rest.contains(['?', '#']) {
        return Some("query or fragment");
    }
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, Some(path)),
        None => (rest, None),
    };
    if authority.contains('@') {
        return Some("user information");
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    let command_line = author == HttpsLocationAuthor::CommandLine;
    if !(is_dns_name(host) || command_line && is_ipv4_literal(host)) {
        return Some("host");
    }
    if port.is_some_and(|port| !(command_line && is_port(port))) {
        return Some("port");
    }
    if path.is_some_and(|path| !path.split('/').all(is_path_segment)) {
        return Some("path");
    }
    None
}

fn is_dns_name(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let last = labels[labels.len() - 1];
    let is_number = last.bytes().all(|b| b.is_ascii_digit())
        || last
            .strip_prefix("0x")
            .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()));
    host.len() <= 253
        && labels.len() >= 2
        && !is_number
        && labels.iter().all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        })
}

/// A dotted quad of decimal octets 0 to 255 with no leading zero.
fn is_ipv4_literal(host: &str) -> bool {
    let octets: Vec<&str> = host.split('.').collect();
    octets.len() == 4 && octets.iter().all(|octet| is_decimal(octet, 255))
}

fn is_port(port: &str) -> bool {
    is_decimal(port, 65535) && port != "0" && port != "443"
}

/// `0`, or digits with no leading zero, at most `max`.
fn is_decimal(text: &str, max: u32) -> bool {
    (1..=5).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'))
        && text.parse::<u32>().is_ok_and(|value| value <= max)
}

fn is_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// py: `_project/package_manifest.py:148`
pub const _MODULE_SOURCE_ASSET_KIND: &str = "module_source";

/// py: `_project/package_manifest.py:149`
pub const _PIETTO_MODULE_SUFFIX: &str = ".pietto";

/// py: `_project/package_manifest.py:150`
pub const _ASCII_DIGITS: &str = "0123456789";

/// py: `_project/package_manifest.py:151`
pub const _ASCII_NONZERO_DIGITS: &str = "123456789";

/// py: `_project/package_manifest.py:152`
pub const _SEMVER_IDENTIFIER_CHARACTERS: &str =
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-";

/// py: `_project/package_manifest.py:156`
pub type _ErrorSpec = (ProjectDiscoveryErrorKind, String, Option<String>);

fn type_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::TypeError,
        message: message.into(),
    }
}

fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

/// py: `_project/package_manifest.py:159`: one exact logical package identity, independent of
/// release content.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageIdentity {
    pub namespace: String,
    pub name: String,
}
impl PackageIdentity {
    /// py: line 166
    ///
    /// # Errors
    /// `TypeError` for an empty field.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(Some(&self.namespace), "Package identity namespace")?;
        _require_non_empty_text(Some(&self.name), "Package identity name")
    }
}

/// py: `_project/package_manifest.py:174`: one logical package identity at one exact SemVer
/// release.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageCoordinate {
    pub identity: Arc<PackageIdentity>,
    pub exact_version: String,
}
impl PackageCoordinate {
    /// py: line 181
    ///
    /// # Errors
    /// `ValueError` for a version that is not strict SemVer.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !_is_strict_semver(&self.exact_version) {
            return Err(value_error(
                "Package coordinate exact version must be strict SemVer 2.0.0.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:194`: one source-ordered structural package asset
/// declaration.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageManifestAsset {
    pub kind: String,
    pub path: String,
}
impl PackageManifestAsset {
    /// py: line 201
    ///
    /// # Errors
    /// `TypeError` for an empty field, `ValueError` for a path outside the package.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(Some(&self.kind), "Package manifest asset kind")?;
        _require_non_empty_text(Some(&self.path), "Package manifest asset path")?;
        if !_is_valid_asset_path(&self.path) {
            return Err(value_error(
                "Package manifest asset path must be a normalized package-relative path.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:211`: one source-ordered structural package dependency
/// declaration.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageManifestDependency {
    pub namespace: String,
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub path: String,
    /// Where the dependency's package stream can be fetched (Phase84); no compile reads it.
    pub source: Option<String>,
}
impl PackageManifestDependency {
    /// py: line 220
    ///
    /// # Errors
    /// `TypeError` for an empty field, `ValueError` for an invalid path or source.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        for (field_name, value) in [
            ("namespace", &self.namespace),
            ("name", &self.name),
            ("version", &self.version),
            ("sha256", &self.sha256),
            ("path", &self.path),
        ] {
            _require_non_empty_text(
                Some(value),
                &format!("Package manifest dependency {field_name}"),
            )?;
        }
        if !_is_valid_dependency_path(&self.path) {
            return Err(value_error(
                "Package manifest dependency path must be a relative path declaration.",
            ));
        }
        if self.source.as_deref().is_some_and(|source| {
            _https_location_refusal(source, HttpsLocationAuthor::Manifest).is_some()
        }) {
            return Err(value_error(
                "Package manifest dependency source must be a valid https location.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:235`: one package-owned physical selector bound to a
/// requirement position.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageManifestExtensionSignatureSelectorOccurrence {
    pub requirement_position: i64,
    pub selector: Arc<ExtensionSignatureRequirementSelector>,
}
impl PackageManifestExtensionSignatureSelectorOccurrence {
    /// py: line 241
    ///
    /// # Errors
    /// `ValueError` for a negative position.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.requirement_position < 0 {
            return Err(value_error(
                "Package manifest extension selector requires an exact position.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:257`: one normalized package-owned capability requirement
/// declaration.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageManifestCapabilityRequirements {
    pub identity: Arc<CapabilityRequirementCollectionIdentity>,
    pub keys: Vec<Arc<CapabilityKey>>,
    pub extension_signature_selectors:
        Vec<Arc<PackageManifestExtensionSignatureSelectorOccurrence>>,
}
impl PackageManifestCapabilityRequirements {
    /// py: line 266
    ///
    /// # Errors
    /// `ValueError` for a duplicated key.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let mut first_position_by_key: HashMap<&CapabilityKey, usize> = HashMap::new();
        for (position, key) in self.keys.iter().enumerate() {
            let first_position = *first_position_by_key.entry(key).or_insert(position);
            if first_position != position {
                return Err(value_error(format!(
                    "Package manifest capability requirement key {position} duplicates key \
                     {first_position}."
                )));
            }
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:296`: one canonical immutable representation of accepted
/// manifest bytes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageManifest {
    pub schema_version: i64,
    pub namespace: String,
    pub name: String,
    pub version: String,
    pub assets: Vec<Arc<PackageManifestAsset>>,
    pub dependencies: Vec<Arc<PackageManifestDependency>>,
    pub capability_requirements: Option<Arc<PackageManifestCapabilityRequirements>>,
}
impl PackageManifest {
    /// py: line 307
    ///
    /// # Errors
    /// The `TypeError`s and `ValueError`s Python raises.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !(1..=3).contains(&self.schema_version) {
            return Err(value_error(
                "Package manifest schema version must be exact integer 1, 2, or 3.",
            ));
        }
        for (field_name, value) in [
            ("namespace", &self.namespace),
            ("name", &self.name),
            ("version", &self.version),
        ] {
            _require_non_empty_text(Some(value), &format!("Package manifest {field_name}"))?;
        }
        if self.assets.is_empty() {
            return Err(value_error("Package manifest assets must be non-empty."));
        }
        if let Some(requirements) = &self.capability_requirements {
            if self.schema_version == 1 {
                return Err(value_error(
                    "Package manifest schema version 1 forbids capability requirements.",
                ));
            }
            if self.schema_version == 2 && !requirements.extension_signature_selectors.is_empty() {
                return Err(value_error(
                    "Package manifest schemas 1 and 2 forbid extension selectors.",
                ));
            }
            if self.schema_version == 3 {
                _validate_manifest_extension_signature_selectors(requirements)?;
            }
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:357`
///
/// # Errors
/// The `ValueError` of the semantic selector collection.
pub fn _validate_manifest_extension_signature_selectors(
    declaration: &PackageManifestCapabilityRequirements,
) -> Result<(), PyError> {
    let occurrences = declaration
        .keys
        .iter()
        .enumerate()
        .map(|(position, key)| {
            CapabilityRequirementOccurrence::new(
                Arc::clone(&declaration.identity),
                position as i64,
                Arc::clone(key),
            )
            .map(Arc::new)
        })
        .collect::<Result<_, _>>()?;
    let requirements =
        CapabilityRequirementCollection::new(Arc::clone(&declaration.identity), occurrences)?;
    let selectors = declaration
        .extension_signature_selectors
        .iter()
        .map(|occurrence| {
            ExtensionSignatureRequirementSelectorOccurrence::new(
                occurrence.requirement_position,
                Arc::clone(&occurrence.selector),
            )
            .map(Arc::new)
        })
        .collect::<Result<_, _>>()?;
    ExtensionSignatureRequirementSelectors::new(Arc::new(requirements), selectors)?;
    Ok(())
}

/// py: `_project/package_manifest.py:380`: one root package with validated coordinate and
/// declared digest pin.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ValidatedRootPackage {
    pub manifest_path: String,
    pub coordinate: Arc<PackageCoordinate>,
    /// `None` only for an unpinned project root (PC2.08); a dependency always has its pin.
    pub content_digest_pin: Option<String>,
    pub manifest: Arc<PackageManifest>,
}
impl ValidatedRootPackage {
    /// py: line 388
    ///
    /// # Errors
    /// The `TypeError`s and `ValueError`s Python raises.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(Some(&self.manifest_path), "Validated manifest path")?;
        if self
            .content_digest_pin
            .as_deref()
            .is_some_and(|pin| !_is_valid_content_digest_pin(pin))
        {
            return Err(value_error(
                "Package content digest pin must be exactly 64 lowercase hexadecimal characters.",
            ));
        }
        if self.coordinate.identity.namespace != self.manifest.namespace
            || self.coordinate.identity.name != self.manifest.name
            || self.coordinate.exact_version != self.manifest.version
        {
            return Err(value_error(
                "Validated root package coordinate must match its manifest.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:413`: one typed package-local Pietto module-source
/// declaration.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageModuleSourceAsset {
    pub path: String,
}
impl PackageModuleSourceAsset {
    /// py: line 418
    ///
    /// # Errors
    /// `TypeError` for an empty path, `ValueError` for an invalid one.
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(Some(&self.path), "Package module-source asset path")?;
        if !_is_valid_asset_path(&self.path) {
            return Err(value_error(
                "Package module-source asset path must be normalized and package-relative.",
            ));
        }
        if !self.path.ends_with(_PIETTO_MODULE_SUFFIX) {
            return Err(value_error(
                "Package module-source asset path must end with .pietto.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/package_manifest.py:431`: one exact root-bound, source-ordered typed package
/// asset catalog (created only by canonical validation).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive] // py `__new__` raises TypeError: built only by this module's validation
pub struct TypedRootPackageAssetCatalog {
    pub root_package: Arc<ValidatedRootPackage>,
    pub assets: Vec<Arc<PackageModuleSourceAsset>>,
}

/// py: `_project/package_manifest.py:444`: one complete private manifest normalization result or
/// error tuple.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive] // py `__new__` raises TypeError: built only by this module's validation
pub struct PackageManifestNormalizationResult {
    pub manifest_path: String,
    pub manifest: Option<Arc<PackageManifest>>,
    pub errors: Vec<Arc<ProjectDiscoveryError>>,
}
impl PackageManifestNormalizationResult {
    /// py: line 457: whether normalization produced one accepted manifest value.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.manifest.is_some()
    }
}

/// py: `_project/package_manifest.py:464`: one complete private validated-root-package result or
/// error tuple.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive] // py `__new__` raises TypeError: built only by this module's validation
pub struct PackageRootValidationResult {
    pub package: Option<Arc<ValidatedRootPackage>>,
    pub errors: Vec<Arc<ProjectDiscoveryError>>,
}
impl PackageRootValidationResult {
    /// py: line 476: whether root package validation produced one complete value.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.package.is_some()
    }
}

/// py: `_project/package_manifest.py:483`: one complete private typed-asset catalog result or
/// error tuple.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive] // py `__new__` raises TypeError: built only by this module's validation
pub struct PackageTypedAssetValidationResult {
    pub catalog: Option<Arc<TypedRootPackageAssetCatalog>>,
    pub errors: Vec<Arc<ProjectDiscoveryError>>,
}
impl PackageTypedAssetValidationResult {
    /// py: line 495: whether typed-asset validation produced one complete catalog.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.catalog.is_some()
    }
}

fn discovery_error((kind, message, path): _ErrorSpec) -> Arc<ProjectDiscoveryError> {
    Arc::new(ProjectDiscoveryError {
        kind,
        message,
        path: path.map(pyvalue::PyStr::from),
    })
}

/// py: `_project/package_manifest.py:501`: normalize caller-supplied manifest bytes without
/// filesystem authority.
#[must_use]
pub fn _normalize_package_manifest(
    root_package: &ProjectRootPackageActivation,
    manifest_bytes: &[u8],
    frames: u32,
) -> PackageManifestNormalizationResult {
    let manifest_path = if root_package.path == "." {
        _PACKAGE_MANIFEST_FILENAME.to_owned()
    } else {
        format!("{}/{_PACKAGE_MANIFEST_FILENAME}", root_package.path)
    };
    _normalize_package_manifest_at_path(&manifest_path, manifest_bytes, frames.saturating_sub(1))
}

/// py: `_project/package_manifest.py:520`: normalize exact bytes for one already-authorized
/// logical manifest path.
#[must_use]
pub fn _normalize_package_manifest_at_path(
    manifest_path: &str,
    manifest_bytes: &[u8],
    frames: u32,
) -> PackageManifestNormalizationResult {
    let failed = |kind, message: &str| PackageManifestNormalizationResult {
        manifest_path: manifest_path.to_owned(),
        manifest: None,
        errors: vec![discovery_error((
            kind,
            message.to_owned(),
            Some(manifest_path.to_owned()),
        ))],
    };
    if manifest_bytes.len() > _PACKAGE_MANIFEST_BYTE_LIMIT {
        return failed(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Package manifest exceeds the maximum supported size of 1048576 bytes.",
        );
    }
    let Ok(manifest_text) = std::str::from_utf8(manifest_bytes) else {
        return failed(
            ProjectDiscoveryErrorKind::ConfigParse,
            "Package manifest must be valid UTF-8 TOML.",
        );
    };
    let frames = frames.saturating_sub(1);
    let validated = match load_toml_text(manifest_text, frames) {
        Ok(document) => _validate_document(manifest_path, manifest_text, &document, frames)
            .map(|errors| (document, errors)),
        Err(TomlTextError::TomlText(_)) => {
            return failed(
                ProjectDiscoveryErrorKind::ConfigParse,
                "Package manifest TOML is invalid.",
            );
        }
        Err(TomlTextError::Recursion) => Err(RecursionError),
    };
    // Parsing, and validation's parses of the text with header probes, recurse once per
    // nesting level.
    let Ok((document, errors)) = validated else {
        return failed(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Package manifest TOML is nested too deeply.",
        );
    };
    if !errors.is_empty() {
        return PackageManifestNormalizationResult {
            manifest_path: manifest_path.to_owned(),
            manifest: None,
            errors: errors.into_iter().map(discovery_error).collect(),
        };
    }

    let Some(Value::Int(schema_version)) = document.get("schema_version") else {
        unreachable!("validated schema_version");
    };
    let strings = |entry: &Table, keys: &[&str]| -> Vec<String> {
        keys.iter().map(|key| text(entry, key).to_owned()).collect()
    };
    let assets = tables(document.get("assets"))
        .into_iter()
        .map(|value| {
            let [kind, path] = <[String; 2]>::try_from(strings(value, _ASSET_KEYS)).expect("two");
            let asset = PackageManifestAsset { kind, path };
            asset.__post_init__().expect("validated asset");
            Arc::new(asset)
        })
        .collect();
    let dependencies = tables(document.get("dependencies"))
        .into_iter()
        .map(|value| {
            let [namespace, name, version, sha256, path] =
                <[String; 5]>::try_from(strings(value, _DEPENDENCY_KEYS)).expect("five");
            let dependency = PackageManifestDependency {
                namespace,
                name,
                version,
                sha256,
                path,
                source: optional_text(value, "source").map(str::to_owned),
            };
            dependency.__post_init__().expect("validated dependency");
            Arc::new(dependency)
        })
        .collect();
    let manifest = PackageManifest {
        schema_version: schema_version.to_i64().expect("validated schema_version"),
        namespace: text(&document, "namespace").to_owned(),
        name: text(&document, "name").to_owned(),
        version: text(&document, "version").to_owned(),
        assets,
        dependencies,
        capability_requirements: _normalized_capability_requirements(&document),
    };
    manifest.__post_init__().expect("validated manifest");
    PackageManifestNormalizationResult {
        manifest_path: manifest_path.to_owned(),
        manifest: Some(Arc::new(manifest)),
        errors: Vec::new(),
    }
}

/// py: `_project/package_manifest.py:655`: validate root package declarations after structural
/// normalization.
#[must_use]
pub fn _validate_root_package_manifest(
    root_package: &ProjectRootPackageActivation,
    manifest_bytes: &[u8],
    frames: u32,
) -> PackageRootValidationResult {
    let normalized =
        _normalize_package_manifest(root_package, manifest_bytes, frames.saturating_sub(1));
    let Some(manifest) = normalized.manifest else {
        return PackageRootValidationResult {
            package: None,
            errors: normalized.errors,
        };
    };

    let mut errors = Vec::new();
    let mut add_error = |message: &str| {
        errors.push(discovery_error((
            ProjectDiscoveryErrorKind::ConfigSchema,
            message.to_owned(),
            Some(normalized.manifest_path.clone()),
        )));
    };
    if root_package.namespace != manifest.namespace {
        add_error(
            "Project package activation namespace must exactly match package manifest namespace.",
        );
    }
    if root_package.name != manifest.name {
        add_error("Project package activation name must exactly match package manifest name.");
    }
    let activation_version_is_valid = _is_strict_semver(&root_package.version);
    let manifest_version_is_valid = _is_strict_semver(&manifest.version);
    if !activation_version_is_valid {
        add_error("Project package activation version must be strict SemVer 2.0.0.");
    }
    if !manifest_version_is_valid {
        add_error("Package manifest version must be strict SemVer 2.0.0.");
    }
    if activation_version_is_valid
        && manifest_version_is_valid
        && root_package.version != manifest.version
    {
        add_error(
            "Project package activation version must exactly match package manifest version.",
        );
    }
    if root_package
        .sha256
        .as_deref()
        .is_some_and(|pin| !_is_valid_content_digest_pin(pin))
    {
        add_error(
            "Project package activation sha256 must be exactly 64 lowercase hexadecimal characters.",
        );
    }
    if !errors.is_empty() {
        return PackageRootValidationResult {
            package: None,
            errors,
        };
    }

    let identity = PackageIdentity {
        namespace: root_package.namespace.clone(),
        name: root_package.name.clone(),
    };
    identity
        .__post_init__()
        .expect("non-empty activation fields");
    let coordinate = PackageCoordinate {
        identity: Arc::new(identity),
        exact_version: root_package.version.clone(),
    };
    coordinate.__post_init__().expect("checked SemVer");
    let package = ValidatedRootPackage {
        manifest_path: normalized.manifest_path,
        coordinate: Arc::new(coordinate),
        content_digest_pin: root_package.sha256.clone(),
        manifest,
    };
    package.__post_init__().expect("checked root package");
    PackageRootValidationResult {
        package: Some(Arc::new(package)),
        errors: Vec::new(),
    }
}

/// py: `_project/package_manifest.py:740`: build one complete pure typed-asset catalog for an
/// exact root package.
#[must_use]
pub fn _validate_typed_root_package_assets(
    root_package: &Arc<ValidatedRootPackage>,
) -> PackageTypedAssetValidationResult {
    let mut errors = Vec::new();
    let mut first_position_by_path: HashMap<&str, usize> = HashMap::new();
    let mut add_error = |message: String| {
        errors.push(discovery_error((
            ProjectDiscoveryErrorKind::ConfigSchema,
            message,
            Some(root_package.manifest_path.clone()),
        )));
    };
    for (ordinal, manifest_asset) in root_package.manifest.assets.iter().enumerate() {
        if manifest_asset.kind != _MODULE_SOURCE_ASSET_KIND {
            add_error(format!(
                "Package manifest assets[{ordinal}].kind must be module_source."
            ));
        } else if !manifest_asset.path.ends_with(_PIETTO_MODULE_SUFFIX) {
            add_error(format!(
                "Package manifest assets[{ordinal}].path must end with .pietto."
            ));
        }
        let first_position = *first_position_by_path
            .entry(&manifest_asset.path)
            .or_insert(ordinal);
        if first_position != ordinal {
            add_error(format!(
                "Package manifest assets[{ordinal}].path duplicates assets[{first_position}].path."
            ));
        }
    }
    if !errors.is_empty() {
        return PackageTypedAssetValidationResult {
            catalog: None,
            errors,
        };
    }
    let assets = root_package
        .manifest
        .assets
        .iter()
        .map(|manifest_asset| {
            let asset = PackageModuleSourceAsset {
                path: manifest_asset.path.clone(),
            };
            asset.__post_init__().expect("checked module-source asset");
            Arc::new(asset)
        })
        .collect();
    PackageTypedAssetValidationResult {
        catalog: Some(Arc::new(TypedRootPackageAssetCatalog {
            root_package: Arc::clone(root_package),
            assets,
        })),
        errors: Vec::new(),
    }
}

/// `sorted(set(mapping) - allowed)`.
fn unknown_keys<'a>(mapping: &'a Table, allowed: &[&str]) -> Vec<&'a str> {
    let mut keys: Vec<&str> = mapping
        .keys()
        .map(String::as_str)
        .filter(|key| !allowed.contains(key))
        .collect();
    keys.sort_unstable();
    keys
}

/// The `dict` items of a `list` already checked to hold only `dict`s (none when absent).
fn tables(value: Option<&Value>) -> Vec<&Table> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::Table(table) => Some(table),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `cast(str, mapping[key])` after a text check.
fn text<'a>(mapping: &'a Table, key: &str) -> &'a str {
    match mapping.get(key) {
        Some(Value::Str(text)) => text,
        _ => "",
    }
}

/// `cast(str | None, mapping.get(key))` after a text check.
fn optional_text<'a>(mapping: &'a Table, key: &str) -> Option<&'a str> {
    mapping.get(key).map(|_| text(mapping, key))
}

/// An exact `int` as `i64`; a huge one is `Err(negative)`.
fn exact_int(value: Option<&Value>) -> Option<Result<i64, bool>> {
    match value {
        Some(Value::Int(int)) => Some(int.to_i64().ok_or_else(|| int.hex().starts_with('-'))),
        _ => None,
    }
}

/// py: `_project/package_manifest.py:809`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _validate_document(
    manifest_path: &str,
    manifest_text: &str,
    document: &Table,
    frames: u32,
) -> Checked<Vec<_ErrorSpec>> {
    let mut errors = Vec::new();
    let frames = frames.saturating_sub(1);
    let schema_version = match exact_int(document.get("schema_version")) {
        Some(Ok(version)) if (1..=3).contains(&version) => Some(version),
        _ => None,
    };
    if schema_version.is_none() {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest schema_version must be exact integer 1, 2, or 3.",
        ));
    }

    for field_name in ["namespace", "name", "version"] {
        if !_is_non_empty_text(document.get(field_name)) {
            errors.push(_schema_error(
                manifest_path,
                &format!("Package manifest {field_name} must be a non-empty string."),
            ));
        }
    }

    let assets_value = document.get("assets");
    if !_is_non_empty_mapping_list(assets_value) {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest assets must be one or more root [[assets]] entries.",
        ));
    } else if !_has_exact_array_of_tables(
        manifest_text,
        document,
        None,
        "assets",
        &_ASSET_HEADER,
        frames,
    )? {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest assets must use exact root [[assets]] syntax.",
        ));
    }

    let dependencies_value = document.get("dependencies");
    let dependencies_present = dependencies_value.is_some();
    let dependencies_are_entries =
        dependencies_present && _is_non_empty_mapping_list(dependencies_value);
    if dependencies_present && !dependencies_are_entries {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest dependencies must be one or more root [[dependencies]] entries.",
        ));
    } else if dependencies_are_entries
        && !_has_exact_array_of_tables(
            manifest_text,
            document,
            None,
            "dependencies",
            &_DEPENDENCY_HEADER,
            frames,
        )?
    {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest dependencies must use exact root [[dependencies]] syntax.",
        ));
    }

    let schema_is_v2 = schema_version == Some(2);
    let schema_is_v3 = schema_version == Some(3);
    let allowed_top_level_keys = if schema_is_v3 {
        _TOP_LEVEL_KEYS
    } else if schema_is_v2 {
        _SCHEMA_V2_TOP_LEVEL_KEYS
    } else {
        _SCHEMA_V1_TOP_LEVEL_KEYS
    };
    for unknown_key in unknown_keys(document, allowed_top_level_keys) {
        errors.push(_schema_error(
            manifest_path,
            &format!("Package manifest contains unsupported top-level key: {unknown_key}."),
        ));
    }

    let mut capability_errors = Vec::new();
    if (schema_is_v2 || schema_is_v3) && document.contains_key("capability_requirements") {
        capability_errors =
            _validate_capability_requirements(manifest_path, manifest_text, document, frames)?;
        errors.extend(capability_errors.iter().cloned());
    }
    if schema_is_v3 && capability_errors.is_empty() {
        errors.extend(_validate_extension_signature_selectors(
            manifest_path,
            manifest_text,
            document,
            frames,
        )?);
    }

    if let Some(Value::Array(asset_values)) = assets_value {
        for (ordinal, asset_value) in asset_values.iter().enumerate() {
            errors.extend(_validate_entry(
                manifest_path,
                asset_value,
                "assets",
                ordinal,
                _ASSET_KEYS,
                &[],
                _is_valid_asset_path,
            ));
        }
    }
    if let Some(Value::Array(dependency_values)) = dependencies_value {
        for (ordinal, dependency_value) in dependency_values.iter().enumerate() {
            errors.extend(_validate_entry(
                manifest_path,
                dependency_value,
                "dependencies",
                ordinal,
                _DEPENDENCY_KEYS,
                _DEPENDENCY_OPTIONAL_KEYS,
                _is_valid_dependency_path,
            ));
        }
    }
    Ok(errors)
}

/// py: `_project/package_manifest.py:943`; each of `optional_keys` (Phase84) is an https location
/// that a manifest names.
#[must_use]
pub fn _validate_entry(
    manifest_path: &str,
    value: &Value,
    collection: &str,
    ordinal: usize,
    keys: &[&str],
    optional_keys: &[&str],
    path_validator: fn(&str) -> bool,
) -> Vec<_ErrorSpec> {
    let Value::Table(value) = value else {
        return vec![_schema_error(
            manifest_path,
            &format!("Package manifest {collection}[{ordinal}] must be a table."),
        )];
    };
    let mut errors = Vec::new();
    for key in keys {
        if !_is_non_empty_text(value.get(*key)) {
            errors.push(_schema_error(
                manifest_path,
                &format!(
                    "Package manifest {collection}[{ordinal}].{key} must be a non-empty string."
                ),
            ));
        }
    }
    for key in optional_keys {
        let message = match value.get(*key) {
            None => continue,
            Some(Value::Str(location)) => {
                match _https_location_refusal(location, HttpsLocationAuthor::Manifest) {
                    None => continue,
                    Some(reason) => format!("is not a valid https location: {reason}"),
                }
            }
            Some(_) => "must be a string when present".to_owned(),
        };
        errors.push(_schema_error(
            manifest_path,
            &format!("Package manifest {collection}[{ordinal}].{key} {message}."),
        ));
    }
    let allowed: Vec<&str> = keys.iter().chain(optional_keys).copied().collect();
    for unknown_key in unknown_keys(value, &allowed) {
        errors.push(_schema_error(
            manifest_path,
            &format!(
                "Package manifest {collection}[{ordinal}] contains unsupported key: {unknown_key}."
            ),
        ));
    }
    if let Some(Value::Str(path)) = value.get("path")
        && !path.is_empty()
        && !path_validator(path)
    {
        errors.push((
            ProjectDiscoveryErrorKind::ProjectPath,
            format!("Package manifest {collection}[{ordinal}].path is structurally invalid."),
            Some(path.clone()),
        ));
    }
    errors
}

/// py: `_project/package_manifest.py:989`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _validate_capability_requirements(
    manifest_path: &str,
    manifest_text: &str,
    document: &Table,
    frames: u32,
) -> Checked<Vec<_ErrorSpec>> {
    let Some(Value::Table(declaration)) = document.get("capability_requirements") else {
        return Ok(vec![_schema_error(
            manifest_path,
            "Package manifest capability_requirements must be an exact root table.",
        )]);
    };
    let frames = frames.saturating_sub(1);
    let mut errors = Vec::new();
    if !_has_exact_root_table(
        manifest_text,
        document,
        "capability_requirements",
        &_CAPABILITY_REQUIREMENTS_HEADER,
        frames,
    )? {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest capability_requirements must use exact root \
             [capability_requirements] syntax.",
        ));
    }
    for field_name in ["namespace", "name"] {
        if !_is_nonblank_text(declaration.get(field_name)) {
            errors.push(_schema_error(
                manifest_path,
                &format!(
                    "Package manifest capability_requirements.{field_name} must be a nonblank \
                     string."
                ),
            ));
        }
    }
    for unknown_key in unknown_keys(declaration, &["namespace", "name", "entries"]) {
        errors.push(_schema_error(
            manifest_path,
            &format!(
                "Package manifest capability_requirements contains unsupported key: \
                 {unknown_key}."
            ),
        ));
    }

    let Some(entries_value) = declaration.get("entries") else {
        return Ok(errors);
    };
    if !_is_non_empty_mapping_list(Some(entries_value)) {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest capability_requirements.entries must be omitted or use one or \
             more exact nested array-of-table entries.",
        ));
        return Ok(errors);
    }
    if !_has_exact_array_of_tables(
        manifest_text,
        document,
        Some("capability_requirements"),
        "entries",
        &_CAPABILITY_REQUIREMENT_ENTRY_HEADER,
        frames,
    )? {
        errors.push(_schema_error(
            manifest_path,
            "Package manifest capability_requirements.entries must use exact \
             [[capability_requirements.entries]] syntax.",
        ));
    }

    let mut first_position_by_key: HashMap<CapabilityKey, usize> = HashMap::new();
    for (ordinal, entry) in tables(Some(entries_value)).into_iter().enumerate() {
        let entry_errors = _validate_capability_requirement_entry(manifest_path, entry, ordinal);
        let invalid = !entry_errors.is_empty();
        errors.extend(entry_errors);
        if invalid {
            continue;
        }
        let first_position = *first_position_by_key
            .entry(_capability_requirement_key(entry))
            .or_insert(ordinal);
        if first_position != ordinal {
            errors.push(_schema_error(
                manifest_path,
                &format!(
                    "Package manifest capability_requirements.entries[{ordinal}] duplicates \
                     exact CapabilityKey at entries[{first_position}]."
                ),
            ));
        }
    }
    Ok(errors)
}

/// py: `_project/package_manifest.py:1089`
#[must_use]
pub fn _validate_capability_requirement_entry(
    manifest_path: &str,
    entry: &Table,
    ordinal: usize,
) -> Vec<_ErrorSpec> {
    let mut errors = Vec::new();
    let prefix = format!("Package manifest capability_requirements.entries[{ordinal}]");
    let mut add_error = |message: String| errors.push(_schema_error(manifest_path, &message));

    match entry.get("domain") {
        None => add_error(format!("{prefix}.domain is required.")),
        Some(Value::Str(domain)) if _CAPABILITY_DOMAIN_VALUES.contains(&domain.as_str()) => {}
        Some(_) => add_error(format!(
            "{prefix}.domain must be one exact current CapabilityDomain value."
        )),
    }
    match entry.get("operands") {
        None => add_error(format!("{prefix}.operands is required.")),
        Some(Value::Array(operands)) => {
            for (position, operand) in operands.iter().enumerate() {
                match operand {
                    Value::Str(operand) if is_blank(operand) => {
                        add_error(format!("{prefix}.operands[{position}] must be nonblank."));
                    }
                    Value::Str(_) => {}
                    _ => add_error(format!("{prefix}.operands[{position}] must be a string.")),
                }
            }
        }
        Some(_) => add_error(format!("{prefix}.operands must be an array of strings.")),
    }
    for field_name in _CAPABILITY_REQUIREMENT_OPTIONAL_TEXT_KEYS {
        match entry.get(*field_name) {
            None => {}
            Some(Value::Str(value)) if is_blank(value) => {
                add_error(format!(
                    "{prefix}.{field_name} must be nonblank when present."
                ));
            }
            Some(Value::Str(_)) => {}
            Some(_) => add_error(format!(
                "{prefix}.{field_name} must be a string when present."
            )),
        }
    }
    if !entry.contains_key("subject") && !entry.contains_key("operation") {
        add_error(format!("{prefix} requires subject or operation."));
    }
    if matches!(entry.get("extension"), Some(Value::Str(extension)) if !is_blank(extension))
        && !entry.contains_key("dialect")
    {
        add_error(format!("{prefix}.extension requires dialect."));
    }
    for unknown_key in unknown_keys(entry, _CAPABILITY_REQUIREMENT_KEYS) {
        add_error(format!("{prefix} contains unsupported key: {unknown_key}."));
    }
    errors
}

/// py: `_project/package_manifest.py:1181` (on an entry `_validate_capability_requirement_entry`
/// accepted).
#[must_use]
pub fn _capability_requirement_key(entry: &Table) -> CapabilityKey {
    let domain = CapabilityDomain::ALL
        .iter()
        .copied()
        .find(|domain| domain.value() == text(entry, "domain"))
        .expect("validated domain");
    let operands: Vec<&str> = match entry.get("operands") {
        Some(Value::Array(operands)) => operands
            .iter()
            .filter_map(|operand| match operand {
                Value::Str(operand) => Some(operand.as_str()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    CapabilityKey::new(
        domain,
        optional_text(entry, "subject"),
        optional_text(entry, "operation"),
        &operands,
        optional_text(entry, "context"),
        optional_text(entry, "dialect"),
        optional_text(entry, "extension"),
    )
    .expect("validated capability key")
}

/// py: `_project/package_manifest.py:1194` (on a validated document).
#[must_use]
pub fn _normalized_capability_requirements(
    document: &Table,
) -> Option<Arc<PackageManifestCapabilityRequirements>> {
    let Some(Value::Table(declaration)) = document.get("capability_requirements") else {
        return None;
    };
    let identity = CapabilityRequirementCollectionIdentity::new(
        text(declaration, "namespace"),
        text(declaration, "name"),
    )
    .expect("validated identity");
    let keys: Vec<Arc<CapabilityKey>> = tables(declaration.get("entries"))
        .into_iter()
        .map(|entry| Arc::new(_capability_requirement_key(entry)))
        .collect();
    let extension_signature_selectors = tables(document.get("extension_signature_selectors"))
        .into_iter()
        .map(|value| _normalized_selector_occurrence(value, &keys).expect("validated selector"))
        .collect();
    let requirements = PackageManifestCapabilityRequirements {
        identity: Arc::new(identity),
        keys,
        extension_signature_selectors,
    };
    requirements
        .__post_init__()
        .expect("validated distinct keys");
    Some(Arc::new(requirements))
}

/// py: `_project/package_manifest.py:1220`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _validate_extension_signature_selectors(
    manifest_path: &str,
    manifest_text: &str,
    document: &Table,
    frames: u32,
) -> Checked<Vec<_ErrorSpec>> {
    let frames = frames.saturating_sub(1);
    let mut errors = Vec::new();
    let selectors_value = document.get("extension_signature_selectors");
    let selectors_present = selectors_value.is_some();
    let selectors_are_entries = selectors_present && _is_non_empty_mapping_list(selectors_value);
    let selectors = if selectors_present && !selectors_are_entries {
        errors.push(_schema_error(
            manifest_path,
            "Package extension signature selectors must be one or more exact root \
             [[extension_signature_selectors]] entries.",
        ));
        Vec::new()
    } else {
        tables(selectors_value)
    };
    if selectors_are_entries
        && !_has_exact_array_of_tables(
            manifest_text,
            document,
            None,
            "extension_signature_selectors",
            &_EXTENSION_SIGNATURE_SELECTOR_HEADER,
            frames,
        )?
    {
        errors.push(_schema_error(
            manifest_path,
            "Package extension signature selectors must use exact root \
             [[extension_signature_selectors]] syntax.",
        ));
    }

    for (ordinal, selector) in selectors.iter().enumerate() {
        for nested_key in ["input_types", "operand_types"] {
            let nested_value = selector.get(nested_key);
            if nested_value.is_some() && !_is_non_empty_mapping_list(nested_value) {
                errors.push(_schema_error(
                    manifest_path,
                    &format!(
                        "Package extension signature selectors[{ordinal}].{nested_key} must use \
                         exact nested array-of-table entries."
                    ),
                ));
            }
        }
        for nested_key in ["source_type", "target_type"] {
            if selector
                .get(nested_key)
                .is_some_and(|value| !matches!(value, Value::Table(_)))
            {
                errors.push(_schema_error(
                    manifest_path,
                    &format!(
                        "Package extension signature selectors[{ordinal}].{nested_key} must be \
                         an exact nested table."
                    ),
                ));
            }
        }
    }

    for (nested_key, header_pattern, arrays) in [
        ("input_types", &_EXTENSION_SIGNATURE_INPUT_TYPE_HEADER, true),
        (
            "operand_types",
            &_EXTENSION_SIGNATURE_OPERAND_TYPE_HEADER,
            true,
        ),
        (
            "source_type",
            &_EXTENSION_SIGNATURE_SOURCE_TYPE_HEADER,
            false,
        ),
        (
            "target_type",
            &_EXTENSION_SIGNATURE_TARGET_TYPE_HEADER,
            false,
        ),
    ] {
        if !selectors
            .iter()
            .any(|selector| selector.contains_key(nested_key))
        {
            continue;
        }
        let path = ["extension_signature_selectors", nested_key];
        let exact = if arrays {
            _has_exact_nested_aot_path(manifest_text, document, &path, header_pattern, frames)?
        } else {
            _has_exact_nested_table_path(manifest_text, document, &path, header_pattern, frames)?
        };
        if !exact {
            let syntax = if arrays { "AOT" } else { "table" };
            errors.push(_schema_error(
                manifest_path,
                &format!(
                    "Package extension signature selector {nested_key} must use exact nested \
                     {syntax} syntax."
                ),
            ));
        }
    }

    let keys: Vec<Arc<CapabilityKey>> = match document.get("capability_requirements") {
        Some(Value::Table(capability_value)) => tables(capability_value.get("entries"))
            .into_iter()
            .map(|entry| Arc::new(_capability_requirement_key(entry)))
            .collect(),
        _ => Vec::new(),
    };
    let mut actual_positions: Vec<Option<i64>> = Vec::new();
    for (ordinal, selector) in selectors.iter().enumerate() {
        errors.extend(_validate_selector_entry(
            manifest_path,
            selector,
            ordinal,
            &keys,
        ));
        if let Some(position) = exact_int(selector.get("requirement_position")) {
            actual_positions.push(position.ok());
        }
    }
    let expected_positions = keys
        .iter()
        .enumerate()
        .filter(|(_, key)| key.domain == CapabilityDomain::ExtensionSignature)
        .map(|(position, _)| Some(position as i64));
    if !expected_positions.eq(actual_positions) {
        errors.push(_schema_error(
            manifest_path,
            "Package extension signature selectors must exactly cover extension requirements \
             in source order.",
        ));
    }
    Ok(errors)
}

/// py: `_project/package_manifest.py:1356`
#[must_use]
pub fn _validate_selector_entry(
    manifest_path: &str,
    value: &Table,
    ordinal: usize,
    keys: &[Arc<CapabilityKey>],
) -> Vec<_ErrorSpec> {
    let prefix = format!("Package extension signature selectors[{ordinal}]");
    let failed = |message: String| vec![_schema_error(manifest_path, &message)];
    let position = match exact_int(value.get("requirement_position")) {
        Some(Ok(position)) if position >= 0 => position,
        Some(Err(false)) => return failed(format!("{prefix} position is out of range.")),
        _ => return failed(format!("{prefix}.requirement_position is invalid.")),
    };
    let Some(key) = usize::try_from(position).ok().and_then(|p| keys.get(p)) else {
        return failed(format!("{prefix} position is out of range."));
    };
    if key.domain != CapabilityDomain::ExtensionSignature
        || key.dialect.as_deref() != Some("postgresql")
        || key.extension.as_deref().is_none_or(is_blank)
    {
        return failed(format!(
            "{prefix} requires a PostgreSQL EXTENSION_SIGNATURE requirement."
        ));
    }
    let family_keys = match value.get("family") {
        Some(Value::Str(family)) => _SELECTOR_FAMILY_KEYS
            .iter()
            .find(|(name, _)| name == family)
            .map(|(name, keys)| (*name, *keys)),
        _ => None,
    };
    let Some((family, family_keys)) = family_keys else {
        return failed(format!("{prefix}.family is invalid."));
    };
    let unknown = value
        .keys()
        .map(String::as_str)
        .filter(|key| !_SELECTOR_COMMON_KEYS.contains(key) && !family_keys.contains(key))
        .min();
    if let Some(unknown) = unknown {
        return failed(format!("{prefix} contains unsupported key: {unknown}."));
    }
    if let Some(error) = _selector_family_error(value, family, &prefix) {
        return failed(error);
    }
    if _normalized_selector_occurrence(value, keys).is_err() {
        return failed(format!("{prefix} has invalid physical identity."));
    }
    Vec::new()
}

/// py: `_project/package_manifest.py:1408`
#[must_use]
pub fn _selector_family_error(value: &Table, family: &str, prefix: &str) -> Option<String> {
    match family {
        "native_type" => (!_is_nonblank_text(value.get("physical_name")))
            .then(|| format!("{prefix}.physical_name must be nonblank.")),
        "scalar_function" | "aggregate" => (!_is_nonblank_text(value.get("sql_name")))
            .then(|| format!("{prefix}.sql_name must be nonblank.")),
        "operator" => {
            if !_is_nonblank_text(value.get("operator_name")) {
                return Some(format!("{prefix}.operator_name must be nonblank."));
            }
            // An unhashable arity (array or table) raises `TypeError` in Python (oracle crash).
            if !matches!(value.get("arity"), Some(Value::Str(arity)) if arity == "unary" || arity == "binary")
            {
                return Some(format!("{prefix}.arity must be exactly unary or binary."));
            }
            None
        }
        _ => {
            if !matches!(value.get("source_type"), Some(Value::Table(_))) {
                return Some(format!("{prefix}.source_type is required."));
            }
            if !matches!(value.get("target_type"), Some(Value::Table(_))) {
                return Some(format!("{prefix}.target_type is required."));
            }
            None
        }
    }
}

/// The `dict`s `for type_value in value.get(key, [])` passes to `_selector_type_reference`.
/// Python iterates whatever the value is: an empty array, table or string gives none; any other
/// non-array value, or an array item that is not a table, fails with `TypeError`,
/// `ValueError` or (an empty string, or an array of only `"kind"`/`"physical_name"` texts)
/// an uncaught `AttributeError` (oracle crash); all of them are `Err` here.
fn type_tables(value: Option<&Value>) -> Result<Vec<&Table>, ()> {
    match value {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Table(table) => Ok(table),
                _ => Err(()),
            })
            .collect(),
        Some(Value::Table(table)) if table.is_empty() => Ok(Vec::new()),
        Some(Value::Str(text)) if text.is_empty() => Ok(Vec::new()),
        Some(_) => Err(()),
    }
}

/// py: `_project/package_manifest.py:1438`
///
/// # Errors
/// Python's `TypeError` or `ValueError` for an invalid physical identity.
pub fn _normalized_selector_occurrence(
    value: &Table,
    keys: &[Arc<CapabilityKey>],
) -> Result<Arc<PackageManifestExtensionSignatureSelectorOccurrence>, PyError> {
    let invalid = |()| value_error("selector type reference is invalid");
    let position = match exact_int(value.get("requirement_position")) {
        Some(Ok(position)) => position,
        _ => return Err(type_error("requirement_position")),
    };
    let key = usize::try_from(position)
        .ok()
        .and_then(|p| keys.get(p))
        .ok_or_else(|| type_error("requirement_position"))?;
    let extension = key.extension.as_deref().unwrap_or_default();
    let family = ExtensionCatalogEntryFamily::ALL
        .iter()
        .copied()
        .find(|family| family.value() == text(value, "family"))
        .ok_or_else(|| value_error("family"))?;
    let references =
        |nested_key: &str| -> Result<Vec<Arc<ExtensionCatalogTypeReference>>, PyError> {
            type_tables(value.get(nested_key))
                .map_err(invalid)?
                .into_iter()
                .map(|type_value| _selector_type_reference(type_value, extension).map(Arc::new))
                .collect()
        };
    let single = |nested_key: &str| -> Result<Arc<ExtensionCatalogTypeReference>, PyError> {
        match value.get(nested_key) {
            Some(Value::Table(type_value)) => {
                _selector_type_reference(type_value, extension).map(Arc::new)
            }
            _ => Err(type_error(nested_key.to_owned())),
        }
    };
    let identity = match family {
        ExtensionCatalogEntryFamily::NativeType => {
            _ExtensionCatalogLookupIdentity::ExtensionCatalogTypeReference(Arc::new(
                ExtensionCatalogTypeReference::new(
                    ExtensionCatalogTypeReferenceKind::ExtensionNative,
                    None,
                    Some(text(value, "physical_name")),
                    Some(extension),
                )?,
            ))
        }
        ExtensionCatalogEntryFamily::ScalarFunction | ExtensionCatalogEntryFamily::Aggregate => {
            _ExtensionCatalogLookupIdentity::PostgreSQLCallableIdentity(Arc::new(
                PostgreSQLCallableIdentity::new(
                    text(value, "sql_name"),
                    references("input_types")?,
                )?,
            ))
        }
        ExtensionCatalogEntryFamily::Operator => {
            let arity = PostgreSQLOperatorArity::ALL
                .iter()
                .copied()
                .find(|arity| arity.value() == text(value, "arity"))
                .ok_or_else(|| value_error("arity"))?;
            _ExtensionCatalogLookupIdentity::PostgreSQLOperatorIdentity(Arc::new(
                PostgreSQLOperatorIdentity::new(
                    text(value, "operator_name"),
                    arity,
                    references("operand_types")?,
                )?,
            ))
        }
        ExtensionCatalogEntryFamily::Cast => {
            _ExtensionCatalogLookupIdentity::PostgreSQLCastIdentity(Arc::new(
                PostgreSQLCastIdentity::new(single("source_type")?, single("target_type")?)?,
            ))
        }
    };
    let selector = ExtensionSignatureRequirementSelector {
        scope: Arc::new(ExtensionCatalogLookupScope::new(family, identity)?),
    };
    let occurrence = PackageManifestExtensionSignatureSelectorOccurrence {
        requirement_position: position,
        selector: Arc::new(selector),
    };
    occurrence.__post_init__()?;
    Ok(Arc::new(occurrence))
}

/// py: `_project/package_manifest.py:1498`
///
/// # Errors
/// `ValueError` for an unsupported key, kind or physical name, or the reference's own.
pub fn _selector_type_reference(
    value: &Table,
    extension: &str,
) -> Result<ExtensionCatalogTypeReference, PyError> {
    if !unknown_keys(value, _SELECTOR_TYPE_KEYS).is_empty() {
        return Err(value_error(
            "selector type reference contains an unsupported key",
        ));
    }
    let Some(kind) = (match value.get("kind") {
        Some(Value::Str(kind)) => _SELECTOR_TYPE_KINDS(kind),
        _ => None,
    }) else {
        return Err(value_error("selector type reference kind is invalid"));
    };
    if !_is_nonblank_text(value.get("physical_name")) {
        return Err(value_error(
            "selector type reference physical name is invalid",
        ));
    }
    ExtensionCatalogTypeReference::new(
        kind,
        None,
        Some(text(value, "physical_name")),
        (kind == ExtensionCatalogTypeReferenceKind::ExtensionNative).then_some(extension),
    )
}

/// `load_toml_text` for a probe parse: `TomlTextError` is `None`, `RecursionError` propagates.
fn probe_parse(text: &str, frames: u32) -> Checked<Option<Table>> {
    match load_toml_text(text, frames) {
        Ok(parsed) => Ok(Some(parsed)),
        Err(TomlTextError::TomlText(_)) => Ok(None),
        Err(TomlTextError::Recursion) => Err(RecursionError),
    }
}

fn every(matches: &[HeaderMatch]) -> BTreeSet<usize> {
    (0..matches.len()).collect()
}

/// py: `_project/package_manifest.py:1523`: prove one decoded mapping came from an exact bare
/// root table header.
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_root_table(
    manifest_text: &str,
    document: &Table,
    key: &str,
    header_pattern: &HeaderPattern,
    frames: u32,
) -> Checked<bool> {
    let matches = header_pattern.finditer(manifest_text);
    if matches.is_empty() {
        return Ok(false);
    }
    let frames = frames.saturating_sub(1);
    let probe_keys = _allocate_aot_probe_keys(document, key, matches.len());
    let Some(first_probe) = probe_parse(
        &_insert_aot_probes(manifest_text, &matches, &probe_keys, &every(&matches)),
        frames,
    )?
    else {
        return Ok(false);
    };
    let Some(real_positions) = _table_probe_positions(first_probe.get(key), &probe_keys)
        .filter(|positions| !positions.is_empty())
    else {
        return Ok(false);
    };
    let Some(mut probed) = probe_parse(
        &_insert_aot_probes(manifest_text, &matches, &probe_keys, &real_positions),
        frames,
    )?
    else {
        return Ok(false);
    };
    if !_remove_table_probes(probed.get_mut(key), &probe_keys, &real_positions) {
        return Ok(false);
    }
    _toml_tables_equivalent(&probed, document, frames)
}

/// py: `_project/package_manifest.py:1567`: prove every decoded entry came from one exact bare
/// AOT path.
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_array_of_tables(
    manifest_text: &str,
    document: &Table,
    parent_key: Option<&str>,
    key: &str,
    header_pattern: &HeaderPattern,
    frames: u32,
) -> Checked<bool> {
    let matches = header_pattern.finditer(manifest_text);
    if matches.is_empty() {
        return Ok(false);
    }
    let frames = frames.saturating_sub(1);
    let probe_keys = _allocate_aot_probe_keys(document, key, matches.len());
    let Some(mut first_probe) = probe_parse(
        &_insert_aot_probes(manifest_text, &matches, &probe_keys, &every(&matches)),
        frames,
    )?
    else {
        return Ok(false);
    };
    let Some(real_positions) = _aot_probe_positions(
        _toml_child(&mut first_probe, parent_key, key).as_deref(),
        &probe_keys,
    )
    .filter(|positions| !positions.is_empty()) else {
        return Ok(false);
    };
    let Some(mut probed) = probe_parse(
        &_insert_aot_probes(manifest_text, &matches, &probe_keys, &real_positions),
        frames,
    )?
    else {
        return Ok(false);
    };
    if !_remove_aot_probes(
        _toml_child(&mut probed, parent_key, key),
        &probe_keys,
        &real_positions,
    ) {
        return Ok(false);
    }
    _toml_tables_equivalent(&probed, document, frames)
}

/// py: `_project/package_manifest.py:1620`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_nested_aot_path(
    manifest_text: &str,
    document: &Table,
    path: &[&str],
    header_pattern: &HeaderPattern,
    frames: u32,
) -> Checked<bool> {
    _has_exact_nested_mapping_path(
        manifest_text,
        document,
        path,
        header_pattern,
        true,
        frames.saturating_sub(1),
    )
}

/// py: `_project/package_manifest.py:1636`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_nested_table_path(
    manifest_text: &str,
    document: &Table,
    path: &[&str],
    header_pattern: &HeaderPattern,
    frames: u32,
) -> Checked<bool> {
    _has_exact_nested_mapping_path(
        manifest_text,
        document,
        path,
        header_pattern,
        false,
        frames.saturating_sub(1),
    )
}

/// py: `_project/package_manifest.py:1652`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_nested_mapping_path(
    manifest_text: &str,
    document: &Table,
    path: &[&str],
    header_pattern: &HeaderPattern,
    arrays: bool,
    frames: u32,
) -> Checked<bool> {
    let matches = header_pattern.finditer(manifest_text);
    if matches.is_empty() {
        return Ok(false);
    }
    let frames = frames.saturating_sub(1);
    let probe_keys = _allocate_aot_probe_keys(document, &path.join("_"), matches.len());
    let Some(mut first_probe) = probe_parse(
        &_insert_aot_probes(manifest_text, &matches, &probe_keys, &every(&matches)),
        frames,
    )?
    else {
        return Ok(false);
    };
    let mappings = _toml_path_mappings(&mut first_probe, path, arrays);
    let Some(real_positions) = _mapping_entries_probe_positions(&mappings, &probe_keys)
        .filter(|positions| positions.len() == mappings.len())
    else {
        return Ok(false);
    };
    let Some(mut probed) = probe_parse(
        &_insert_aot_probes(manifest_text, &matches, &probe_keys, &real_positions),
        frames,
    )?
    else {
        return Ok(false);
    };
    if !_remove_mapping_entry_probes(
        &mut _toml_path_mappings(&mut probed, path, arrays),
        &probe_keys,
        &real_positions,
    ) {
        return Ok(false);
    }
    _toml_tables_equivalent(&probed, document, frames)
}

/// py: `_project/package_manifest.py:1703`: the mappings at `path` (the `dict` entries of the
/// arrays there when `arrays`), or none when one value there has another shape.
pub fn _toml_path_mappings<'a>(
    document: &'a mut Table,
    path: &[&str],
    arrays: bool,
) -> Vec<&'a mut Table> {
    let mut values: Vec<&'a mut Value> = Vec::new();
    let mut keys = path.iter();
    if let Some(first) = keys.next()
        && let Some(value) = document.get_mut(*first)
    {
        values.push(value);
    }
    for key in keys {
        let mut children = Vec::new();
        for value in values {
            match value {
                Value::Array(items) => {
                    for item in items {
                        if let Value::Table(container) = item
                            && let Some(child) = container.get_mut(*key)
                        {
                            children.push(child);
                        }
                    }
                }
                Value::Table(container) => {
                    if let Some(child) = container.get_mut(*key) {
                        children.push(child);
                    }
                }
                _ => {}
            }
        }
        values = children;
    }
    let mut mappings = Vec::new();
    for value in values {
        match value {
            Value::Array(items)
                if arrays && items.iter().all(|item| matches!(item, Value::Table(_))) =>
            {
                mappings.extend(items.iter_mut().filter_map(|item| match item {
                    Value::Table(mapping) => Some(mapping),
                    _ => None,
                }));
            }
            Value::Table(mapping) if !arrays => mappings.push(mapping),
            _ => return Vec::new(),
        }
    }
    mappings
}

/// py: `_project/package_manifest.py:1731`
#[must_use]
pub fn _mapping_entries_probe_positions(
    mappings: &[&mut Table],
    probe_keys: &[String],
) -> Option<BTreeSet<usize>> {
    _entry_probe_positions(mappings, probe_keys)
}

/// py: `_project/package_manifest.py:1753`
pub fn _remove_mapping_entry_probes(
    mappings: &mut [&mut Table],
    probe_keys: &[String],
    expected_positions: &BTreeSet<usize>,
) -> bool {
    _remove_entry_probes(mappings, probe_keys, expected_positions)
}

/// py: `_project/package_manifest.py:1767`
pub fn _toml_child<'a>(
    document: &'a mut Table,
    parent_key: Option<&str>,
    key: &str,
) -> Option<&'a mut Value> {
    match parent_key {
        None => document.get_mut(key),
        Some(parent_key) => match document.get_mut(parent_key) {
            Some(Value::Table(parent)) => parent.get_mut(key),
            _ => None,
        },
    }
}

/// py: `_project/package_manifest.py:1780`
#[must_use]
pub fn _allocate_aot_probe_keys(document: &Table, key: &str, count: usize) -> Vec<String> {
    let mut occupied = _toml_mapping_keys(document);
    let mut probes = Vec::new();
    let mut candidate_index = 0;
    while probes.len() < count {
        let candidate = format!("__pietto_manifest_{key}_probe_{candidate_index}__");
        candidate_index += 1;
        if occupied.contains(&candidate) {
            continue;
        }
        occupied.insert(candidate.clone());
        probes.push(candidate);
    }
    probes
}

/// py: `_project/package_manifest.py:1798`
#[must_use]
pub fn _toml_mapping_keys(value: &Table) -> BTreeSet<String> {
    crate::_project::config::_toml_mapping_keys(value)
}

/// py: `_project/package_manifest.py:1812`
#[must_use]
pub fn _table_probe_positions(
    value: Option<&Value>,
    probe_keys: &[String],
) -> Option<BTreeSet<usize>> {
    _mapping_probe_positions(value, probe_keys)
}

/// py: `_project/package_manifest.py:1832`
pub fn _remove_table_probes(
    value: Option<&mut Value>,
    probe_keys: &[String],
    expected_positions: &BTreeSet<usize>,
) -> bool {
    _remove_mapping_probes(value, probe_keys, expected_positions)
}

/// py: `_project/package_manifest.py:1845`
#[must_use]
pub fn _aot_probe_positions(
    value: Option<&Value>,
    probe_keys: &[String],
) -> Option<BTreeSet<usize>> {
    let Some(Value::Array(items)) = value else {
        return None;
    };
    let positions_by_probe: HashMap<&str, usize> = probe_keys
        .iter()
        .enumerate()
        .map(|(position, key)| (key.as_str(), position))
        .collect();
    let mut found = BTreeSet::new();
    for item in items {
        let Value::Table(item) = item else {
            return None;
        };
        for (item_key, item_value) in item {
            let Some(&position) = positions_by_probe.get(item_key.as_str()) else {
                continue;
            };
            if !matches!(item_value, Value::Bool(true)) || !found.insert(position) {
                return None;
            }
        }
    }
    Some(found)
}

/// py: `_project/package_manifest.py:1868`
pub fn _remove_aot_probes(
    value: Option<&mut Value>,
    probe_keys: &[String],
    expected_positions: &BTreeSet<usize>,
) -> bool {
    let Some(value) = value else {
        return false;
    };
    if _aot_probe_positions(Some(value), probe_keys).as_ref() != Some(expected_positions) {
        return false;
    }
    // One pass over each item's own keys, as Python does: a loop over every expected key per
    // item is quadratic in the entry count.
    let expected_keys: HashSet<&str> = expected_positions
        .iter()
        .map(|position| probe_keys[*position].as_str())
        .collect();
    if let Value::Array(items) = value {
        for item in items {
            if let Value::Table(mapping) = item {
                mapping.retain(|item_key, _| !expected_keys.contains(item_key.as_str()));
            }
        }
    }
    true
}

/// `_toml_values_equivalent` on two documents.
fn _toml_tables_equivalent(left: &Table, right: &Table, frames: u32) -> Checked<bool> {
    crate::_project::config::_toml_tables_equivalent(left, right, frames)
}

/// py: `_project/package_manifest.py:1884`: compare independently parsed TOML values without NaN
/// non-reflexivity.
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _toml_values_equivalent(left: &Value, right: &Value, frames: u32) -> Checked<bool> {
    crate::_project::config::_toml_values_equivalent(left, right, frames)
}

/// py: `_project/package_manifest.py:1912`
#[must_use]
pub fn _insert_aot_probes(
    manifest_text: &str,
    matches: &[HeaderMatch],
    probe_keys: &[String],
    positions: &BTreeSet<usize>,
) -> String {
    _insert_header_probes(manifest_text, matches, probe_keys, positions)
}

/// py: `_project/package_manifest.py:1933`
#[must_use]
pub fn _is_non_empty_mapping_list(value: Option<&Value>) -> bool {
    crate::_project::config::_is_nonempty_mapping_list(value)
}

/// py: `_project/package_manifest.py:1941`
#[must_use]
pub fn _is_non_empty_text(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Str(text)) if !text.is_empty())
}

/// `not text.strip()`, with Python's whitespace.
fn is_blank(text: &str) -> bool {
    text.chars()
        .all(|ch| pyvalue::unicode::is_space(u32::from(ch)))
}

/// py: `_project/package_manifest.py:1945`
#[must_use]
pub fn _is_nonblank_text(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Str(text)) if !is_blank(text))
}

/// py: `_project/package_manifest.py:1949`
///
/// # Errors
/// `TypeError` for a missing or empty text.
pub fn _require_non_empty_text(value: Option<&str>, label: &str) -> Result<(), PyError> {
    if value.is_none_or(str::is_empty) {
        return Err(type_error(format!(
            "{label} must be an exact non-empty string."
        )));
    }
    Ok(())
}

/// py: `_project/package_manifest.py:1961`
#[must_use]
pub fn _is_strict_semver(value: &str) -> bool {
    let (core_and_prerelease, build) = match value.split_once('+') {
        Some((head, build)) => (head, Some(build)),
        None => (value, None),
    };
    if let Some(build) = build
        && !_are_valid_semver_identifiers(build, false)
    {
        return false;
    }
    let (core, prerelease) = match core_and_prerelease.split_once('-') {
        Some((core, prerelease)) => (core, Some(prerelease)),
        None => (core_and_prerelease, None),
    };
    let core_numbers: Vec<&str> = core.split('.').collect();
    if core_numbers.len() != 3 || !core_numbers.iter().all(|n| _is_valid_semver_core_number(n)) {
        return false;
    }
    prerelease.is_none_or(|prerelease| _are_valid_semver_identifiers(prerelease, true))
}

/// py: `_project/package_manifest.py:1983`
#[must_use]
pub fn _is_valid_semver_core_number(value: &str) -> bool {
    value == "0"
        || (value
            .chars()
            .next()
            .is_some_and(|first| _ASCII_NONZERO_DIGITS.contains(first))
            && value.chars().all(|ch| _ASCII_DIGITS.contains(ch)))
}

/// py: `_project/package_manifest.py:1991`
#[must_use]
pub fn _are_valid_semver_identifiers(value: &str, reject_numeric_leading_zero: bool) -> bool {
    for identifier in value.split('.') {
        if identifier.is_empty()
            || identifier
                .chars()
                .any(|ch| !_SEMVER_IDENTIFIER_CHARACTERS.contains(ch))
        {
            return false;
        }
        let is_numeric = identifier.chars().all(|ch| _ASCII_DIGITS.contains(ch));
        if reject_numeric_leading_zero
            && is_numeric
            && identifier.len() > 1
            && identifier.starts_with('0')
        {
            return false;
        }
    }
    true
}

/// py: `_project/package_manifest.py:2012`
#[must_use]
pub fn _is_valid_content_digest_pin(value: &str) -> bool {
    _CONTENT_SHA256_PIN(value)
}

/// py: `_project/package_manifest.py:2016`: asset paths of every kind take the
/// `ProjectModuleIdentity` path rule.
#[must_use]
pub fn _is_valid_asset_path(value: &str) -> bool {
    _is_valid_relative_path(value)
        && _is_normalized_project_relative_path(&pyvalue::PyStr::from(value))
}

/// py: `_project/package_manifest.py:2023`
#[must_use]
pub fn _is_valid_dependency_path(value: &str) -> bool {
    _is_valid_relative_path(value)
}

/// py: `_project/package_manifest.py:2027`
#[must_use]
pub fn _is_valid_relative_path(value: &str) -> bool {
    if value.is_empty() || value.contains('\0') || value.contains('\\') {
        return false;
    }
    if value.starts_with('/') || value.ends_with('/') || _URI_SCHEME(value) {
        return false;
    }
    value.split('/').all(|part| !part.is_empty())
}

/// py: `_project/package_manifest.py:2035`
#[must_use]
pub fn _schema_error(manifest_path: &str, message: &str) -> _ErrorSpec {
    (
        ProjectDiscoveryErrorKind::ConfigSchema,
        message.to_owned(),
        Some(manifest_path.to_owned()),
    )
}
