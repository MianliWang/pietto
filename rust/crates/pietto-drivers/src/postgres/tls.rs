//! libpq 18.6's TLS client as Pietto configures it: `sslmode=require` with a
//! CA path that never exists (encrypt, verify nothing), or `verify-full` with
//! the caller's CA file (chain and host name). No client certificate, no CRL,
//! ALPN `postgresql`, SNI for a host name (libpq's `sslsni=1`), TLS 1.2+.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme};

use super::errors::PgError;

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// `sslmode=require` without a CA: any certificate, handshake signatures still checked.
#[derive(Debug)]
struct NoVerification(Arc<CryptoProvider>);

impl ServerCertVerifier for NoVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn connection_failed(message: impl Into<String>) -> PgError {
    PgError::client(
        "OperationalError",
        format!("connection failed: {}", message.into()),
    )
}

/// The client configuration for `sslmode=require` (`ca_file` `None`) or
/// `verify-full` (`ca_file` the caller's PEM bundle).
///
/// # Errors
/// `OperationalError` when the CA file cannot be read or holds no certificate.
pub fn client_config(ca_file: Option<&str>) -> Result<Arc<ClientConfig>, PgError> {
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| connection_failed(e.to_string()))?;
    let mut config = match ca_file {
        None => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerification(provider)))
            .with_no_client_auth(),
        Some(path) => {
            let mut roots = RootCertStore::empty();
            let certs = CertificateDer::pem_file_iter(path).map_err(|_| {
                connection_failed(format!("could not read root certificate file \"{path}\""))
            })?;
            for cert in certs {
                let cert =
                    cert.map_err(|_| connection_failed("could not read root certificate file"))?;
                roots
                    .add(cert)
                    .map_err(|_| connection_failed("could not load root certificate"))?;
            }
            if roots.is_empty() {
                return Err(connection_failed(format!(
                    "could not read root certificate file \"{path}\": no certificate"
                )));
            }
            builder.with_root_certificates(roots).with_no_client_auth()
        }
    };
    config.alpn_protocols = vec![b"postgresql".to_vec()];
    config.enable_sni = true;
    Ok(Arc::new(config))
}

/// The name rustls checks and sends: an IP literal (no SNI, as libpq) or a DNS name.
///
/// # Errors
/// `OperationalError` for a host that is neither.
pub fn server_name(host: &str) -> Result<ServerName<'static>, PgError> {
    ServerName::try_from(host.to_owned())
        .map_err(|_| connection_failed(format!("invalid host name \"{host}\"")))
}

/// RFC 5929 `tls-server-end-point` data: the leaf certificate hashed with its
/// signature algorithm's hash (SHA-256 for MD5 and SHA-1), as PostgreSQL's
/// `be_tls_get_certificate_hash` computes it.
///
/// # Errors
/// `OperationalError` for a certificate whose signature algorithm has no hash
/// PostgreSQL accepts.
pub fn server_end_point(cert: &[u8]) -> Result<Vec<u8>, PgError> {
    let unsupported =
        || connection_failed("could not determine server certificate signature algorithm");
    let oid = signature_algorithm(cert).ok_or_else(unsupported)?;
    let algorithm = match oid {
        // md5WithRSA, sha1WithRSA, sha256WithRSA, ecdsa-with-SHA1, ecdsa-with-SHA256
        [42, 134, 72, 134, 247, 13, 1, 1, 4 | 5 | 11]
        | [42, 134, 72, 206, 61, 4, 1]
        | [42, 134, 72, 206, 61, 4, 3, 2] => &aws_lc_rs::digest::SHA256,
        [42, 134, 72, 134, 247, 13, 1, 1, 12] | [42, 134, 72, 206, 61, 4, 3, 3] => {
            &aws_lc_rs::digest::SHA384
        }
        [42, 134, 72, 134, 247, 13, 1, 1, 13] | [42, 134, 72, 206, 61, 4, 3, 4] => {
            &aws_lc_rs::digest::SHA512
        }
        _ => return Err(unsupported()),
    };
    Ok(aws_lc_rs::digest::digest(algorithm, cert).as_ref().to_vec())
}

/// One DER TLV at `at`: (tag, content start, content end).
fn tlv(der: &[u8], at: usize) -> Option<(u8, usize, usize)> {
    let tag = *der.get(at)?;
    let first = *der.get(at + 1)?;
    let (len, start) = if first < 0x80 {
        (usize::from(first), at + 2)
    } else {
        let n = usize::from(first & 0x7f);
        if n == 0 || n > 4 {
            return None;
        }
        let mut len = 0usize;
        for i in 0..n {
            len = (len << 8) | usize::from(*der.get(at + 2 + i)?);
        }
        (len, at + 2 + n)
    };
    let end = start.checked_add(len)?;
    (end <= der.len()).then_some((tag, start, end))
}

/// `Certificate.signatureAlgorithm.algorithm`'s OID content bytes.
fn signature_algorithm(cert: &[u8]) -> Option<&[u8]> {
    let (0x30, body, _) = tlv(cert, 0)? else {
        return None;
    };
    let (0x30, _, tbs_end) = tlv(cert, body)? else {
        return None;
    };
    let (0x30, alg, _) = tlv(cert, tbs_end)? else {
        return None;
    };
    let (0x06, oid, oid_end) = tlv(cert, alg)? else {
        return None;
    };
    Some(&cert[oid..oid_end])
}

#[cfg(test)]
mod tests {
    use rustls::NamedGroup;
    use rustls::crypto::CryptoProvider;

    const CA: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pietto-exec/tests/fixtures/scripted/ca.crt"
    );

    #[test]
    fn both_modes_offer_aws_lc_rs_groups_post_quantum_first() {
        let names = |provider: &CryptoProvider| -> Vec<NamedGroup> {
            provider
                .kx_groups
                .iter()
                .map(|group| group.name())
                .collect()
        };
        let defaults = names(&rustls::crypto::aws_lc_rs::default_provider());
        assert_eq!(defaults.first(), Some(&NamedGroup::X25519MLKEM768));
        for ca_file in [None, Some(CA)] {
            let config = super::client_config(ca_file).unwrap();
            assert_eq!(names(config.crypto_provider()), defaults);
        }
    }
}
