//! `hashlib.sha256`: the identity digests in Pietto's JSON documents and bundles.

use sha2::{Digest, Sha256};

/// `hashlib.sha256(data).digest()`.
#[must_use]
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// `hashlib.sha256(data).hexdigest()`: 64 lowercase hex digits.
///
/// ```
/// assert_eq!(
///     pyvalue::hashlib::sha256_hexdigest(b"abc"),
///     "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
/// );
/// ```
#[must_use]
pub fn sha256_hexdigest(data: &[u8]) -> String {
    sha256_digest(data).iter().map(|b| format!("{b:02x}")).collect()
}
