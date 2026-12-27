//! The package stream (Phase84): one file that carries one package, framed exactly as the
//! preimage of its D1 content digest, so the file's SHA-256 is the package's pin:
//!
//! ```text
//! b"pietto-package-content-v1\0" || RECORD("pietto-package.toml", manifest) || RECORD(asset.path, bytes) ...
//! RECORD(p, c) = U64_BE(len(p)) || p || U64_BE(len(c)) || c
//! ```
//!
//! Decoding is pure and in memory. The stream's digest is compared with the pin before any byte
//! is parsed; then the trusted loader's and the load plan's own rules run on the hashed bytes,
//! so a stream that decodes passes every rule that needs no filesystem before it is written.

use std::sync::Arc;

use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectDiscoveryErrorKind};
use pietto_syntax::parser_api::_MAX_SOURCE_UTF8_BYTES;
use sha2::{Digest, Sha256};

use crate::_project::package_load_plan::{
    _dependency_errors, _resolve_dependency_declaration, _validate_dependency_manifest,
    PackageDependencyOccurrence,
};
use crate::_project::package_loader::{_oversize_error, PACKAGE_CONTENT_DOMAIN};
use crate::_project::package_manifest::{
    _PACKAGE_MANIFEST_BYTE_LIMIT, _PACKAGE_MANIFEST_FILENAME, _normalize_package_manifest_at_path,
    _validate_typed_root_package_assets, PackageCoordinate, PackageIdentity,
    TypedRootPackageAssetCatalog,
};

/// The most bytes one package stream has: 63 modules at their 1 MiB limit beside a full manifest.
/// Frozen by Phase84 S3 (lesson 78-3): such a stream is decoded, validated and placed in about
/// 0.2 s with a peak RSS of about 210 MB, and arrives within `pietto fetch`'s 60 s per GET at
/// about 1.1 MiB/s.
pub const _PACKAGE_STREAM_BYTE_LIMIT: usize = 64 << 20;

/// Where a hashed stream stops being one framed package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageStreamStage {
    /// The stream does not start with the content tag.
    Tag,
    /// A record's path or content runs past the end of the stream.
    RecordLength,
    /// The first record is missing or is not `pietto-package.toml`.
    ManifestNotFirst,
    /// The records after the manifest are not its assets, in order.
    RecordsDiffer,
    /// Bytes follow the last asset's record.
    TrailingBytes,
}
impl PackageStreamStage {
    /// The stage's words in the malformed-stream text (frozen with the fetch texts).
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Tag => "tag",
            Self::RecordLength => "record length",
            Self::ManifestNotFirst => "manifest not first",
            Self::RecordsDiffer => "records differ from the manifest's assets",
            Self::TrailingBytes => "trailing bytes",
        }
    }
}

/// Why a package stream is refused, in the order the checks run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageStreamError {
    /// More than [`_PACKAGE_STREAM_BYTE_LIMIT`] bytes; nothing was hashed.
    TooLarge,
    /// The stream's SHA-256 is not the pin; nothing was parsed.
    PinMismatch,
    /// Hashed bytes that are not one framed package.
    Malformed(PackageStreamStage),
    /// The errors that loading these bytes from the dependency's directory reports, with the
    /// loader's kinds and texts (a content error names the dependency; an error in one of its
    /// `[[dependencies]]` entries does not, as `check --project` prints them).
    Rejected(Vec<Arc<ProjectDiscoveryError>>),
}

/// The stream of one package: `manifest`, then each asset's path and bytes in manifest order.
/// Its SHA-256 is the package's pin ([`crate::_project::package_loader::_compute_package_content_sha256`]).
#[must_use]
pub fn _encode_package_stream(manifest: &[u8], assets: &[(&str, &[u8])]) -> Vec<u8> {
    let records =
        std::iter::once((_PACKAGE_MANIFEST_FILENAME, manifest)).chain(assets.iter().copied());
    let mut stream = PACKAGE_CONTENT_DOMAIN.to_vec();
    for (path, content) in records {
        for field in [path.as_bytes(), content] {
            stream.extend_from_slice(&(field.len() as u64).to_be_bytes());
            stream.extend_from_slice(field);
        }
    }
    stream
}

/// One decoded package: its typed catalog and the stream's bytes of each file. The fields are
/// private and read through accessors, so only `_decode_package_stream` builds one and no holder
/// can change a file after decoding: only decoded bytes are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedPackageStream<'a> {
    catalog: Arc<TypedRootPackageAssetCatalog>,
    manifest: &'a [u8],
    assets: Vec<&'a [u8]>,
}

impl<'a> DecodedPackageStream<'a> {
    /// The typed catalog of the validated manifest.
    #[must_use]
    pub fn catalog(&self) -> &Arc<TypedRootPackageAssetCatalog> {
        &self.catalog
    }

    /// The stream's bytes of `pietto-package.toml`.
    #[must_use]
    pub fn manifest(&self) -> &'a [u8] {
        self.manifest
    }

    /// The content of each of `catalog().assets`, in order.
    #[must_use]
    pub fn assets(&self) -> &[&'a [u8]] {
        &self.assets
    }
}

/// Decode the stream that `occurrence` pins: size, then digest, then framing and the loader's
/// rules. `frames` counts Python frames as `_load_dependency_package`'s does, so the nesting
/// limit of the manifest's TOML is the loader's.
///
/// # Errors
/// The first [`PackageStreamError`] that applies.
pub fn _decode_package_stream<'a>(
    occurrence: &PackageDependencyOccurrence,
    stream: &'a [u8],
    frames: u32,
) -> Result<DecodedPackageStream<'a>, PackageStreamError> {
    use PackageStreamStage::{ManifestNotFirst, RecordsDiffer, Tag, TrailingBytes};
    if stream.len() > _PACKAGE_STREAM_BYTE_LIMIT {
        return Err(PackageStreamError::TooLarge);
    }
    if digest(stream) != occurrence.content_digest_pin {
        return Err(PackageStreamError::PinMismatch);
    }
    let malformed = |stage| Err(PackageStreamError::Malformed(stage));
    let rejected = |errors| Err(PackageStreamError::Rejected(errors));

    let Some(mut rest) = stream.strip_prefix(PACKAGE_CONTENT_DOMAIN) else {
        return malformed(Tag);
    };
    let manifest = match next_record(&mut rest) {
        Ok(Some((path, manifest))) if path == _PACKAGE_MANIFEST_FILENAME.as_bytes() => manifest,
        Ok(_) => return malformed(ManifestNotFirst),
        Err(stage) => return malformed(stage),
    };
    let named =
        |errors: &[Arc<ProjectDiscoveryError>]| _dependency_errors(&occurrence.coordinate, errors);
    if manifest.len() > _PACKAGE_MANIFEST_BYTE_LIMIT {
        return rejected(named(&[_oversize_error(
            ProjectDiscoveryErrorKind::ConfigRead,
            "Package manifest",
            _PACKAGE_MANIFEST_BYTE_LIMIT,
            _PACKAGE_MANIFEST_FILENAME,
        )]));
    }
    // `_load_dependency_package` calls `_load_package_content`, which calls the lambda, which
    // calls `_validate_dependency_manifest`.
    let (package, errors) =
        _validate_dependency_manifest(occurrence, manifest, frames.saturating_sub(3));
    let Some(package) = package else {
        return rejected(named(&errors));
    };
    let typed = _validate_typed_root_package_assets(&package);
    let Some(catalog) = typed.catalog else {
        return rejected(named(&typed.errors));
    };

    let mut assets = Vec::with_capacity(catalog.assets.len());
    for asset in &catalog.assets {
        match next_record(&mut rest) {
            Ok(Some((path, content))) if path == asset.path.as_bytes() => assets.push(content),
            Ok(_) => return malformed(RecordsDiffer),
            Err(stage) => return malformed(stage),
        }
    }
    if !rest.is_empty() {
        return malformed(TrailingBytes);
    }

    let oversized: Vec<_> = catalog
        .assets
        .iter()
        .zip(&assets)
        .filter(|(_, content)| content.len() > _MAX_SOURCE_UTF8_BYTES)
        .map(|(asset, _)| {
            _oversize_error(
                ProjectDiscoveryErrorKind::SourceRead,
                "Package asset",
                _MAX_SOURCE_UTF8_BYTES,
                &asset.path,
            )
        })
        .collect();
    if !oversized.is_empty() {
        return rejected(named(&oversized));
    }
    // The load plan validates a loaded dependency's own entries next, from its directory.
    let entry_errors: Vec<_> = catalog
        .root_package
        .manifest
        .dependencies
        .iter()
        .filter_map(|declaration| {
            _resolve_dependency_declaration(declaration, &occurrence.resolved_project_path).err()
        })
        .flatten()
        .collect();
    if !entry_errors.is_empty() {
        return rejected(entry_errors);
    }
    Ok(DecodedPackageStream {
        catalog,
        manifest,
        assets,
    })
}

/// The coordinate that a stream's manifest states, when the stream is within the size limit, its
/// SHA-256 is `pin` and it starts with a valid manifest; else `None`. Not a decoder: a stream that
/// has the coordinate may still be refused by [`_decode_package_stream`].
#[must_use]
pub fn _package_stream_coordinate(
    stream: &[u8],
    pin: &str,
    frames: u32,
) -> Option<PackageCoordinate> {
    if stream.len() > _PACKAGE_STREAM_BYTE_LIMIT || digest(stream) != pin {
        return None;
    }
    let mut rest = stream.strip_prefix(PACKAGE_CONTENT_DOMAIN)?;
    let (path, bytes) = next_record(&mut rest).ok()??;
    if path != _PACKAGE_MANIFEST_FILENAME.as_bytes() {
        return None;
    }
    let manifest =
        _normalize_package_manifest_at_path(_PACKAGE_MANIFEST_FILENAME, bytes, frames).manifest?;
    Some(PackageCoordinate {
        identity: Arc::new(PackageIdentity {
            namespace: manifest.namespace.clone(),
            name: manifest.name.clone(),
        }),
        exact_version: manifest.version.clone(),
    })
}

/// The SHA-256 of `stream` in lowercase hex.
fn digest(stream: &[u8]) -> String {
    Sha256::digest(stream)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// One `(path, content)` record of a stream.
type Record<'a> = (&'a [u8], &'a [u8]);

/// The next `(path, content)` record, `None` at the end; a length that runs past the end is
/// [`PackageStreamStage::RecordLength`], and nothing is allocated from a length.
fn next_record<'a>(rest: &mut &'a [u8]) -> Result<Option<Record<'a>>, PackageStreamStage> {
    if rest.is_empty() {
        return Ok(None);
    }
    let path = next_field(rest).ok_or(PackageStreamStage::RecordLength)?;
    let content = next_field(rest).ok_or(PackageStreamStage::RecordLength)?;
    Ok(Some((path, content)))
}

/// `U64_BE(len(field)) || field`, or `None` when it runs past the end.
fn next_field<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let current = *rest;
    let (length, tail) = current.split_first_chunk::<8>()?;
    let length = usize::try_from(u64::from_be_bytes(*length))
        .ok()
        .filter(|length| *length <= tail.len())?;
    let (field, tail) = tail.split_at(length);
    *rest = tail;
    Some(field)
}
