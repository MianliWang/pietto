//! `hashlib.sha256`: the identity digests in Pietto's JSON documents and bundles.
#![cfg_attr(not(test), deny(clippy::panic, clippy::unwrap_used, clippy::expect_used))]

use sha2::{Digest, Sha256};
use std::io::{self, Read};

/// `hashlib.sha256(data).digest()`.
#[must_use]
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// Hash the bytes up to EOF with a fixed heap buffer, even on small thread stacks.
pub fn sha256_reader(mut reader: impl Read) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(hash.finalize().into()),
            Ok(n) => hash.update(&buffer[..n]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    struct FailOnce(Option<io::ErrorKind>);

    impl Read for FailOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.take().map_or(Ok(0), |kind| Err(kind.into()))
        }
    }

    #[test]
    fn reader_hashes_every_byte_across_short_reads_and_interruptions() {
        assert_eq!(sha256_reader(io::empty()).unwrap(), sha256_digest(b""));
        let mut data = vec![b'a'; 64 * 1024];
        data.resize(128 * 1024, b'b');
        data.extend_from_slice(b"last bytes");
        let (head, tail) = data.split_at(3);
        let interrupted = FailOnce(Some(io::ErrorKind::Interrupted));
        let reader = head.chain(interrupted).chain(tail);
        assert_eq!(sha256_reader(reader).unwrap(), sha256_digest(&data));
    }

    #[test]
    fn a_read_error_after_some_bytes_returns_no_digest() {
        let kind = io::ErrorKind::PermissionDenied;
        let reader = b"partial".as_slice().chain(FailOnce(Some(kind)));
        assert_eq!(sha256_reader(reader).unwrap_err().kind(), kind);
    }
}
