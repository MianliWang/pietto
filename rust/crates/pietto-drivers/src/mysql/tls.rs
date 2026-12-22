//! `MySQLSocket.build_ssl_context` as Pietto configures it: TLS 1.2 and 1.3
//! (`tls_versions=["TLSv1.2", "TLSv1.3"]`), `CERT_REQUIRED` against the
//! caller's CA file (`ssl_verify_cert=True`), the host name checked only with
//! `ssl_verify_identity=True` (`check_hostname`), no client certificate, no
//! ALPN, SNI for a host name (`wrap_socket(server_hostname=host)`).

use std::sync::Arc;

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
};

use super::errors::MyError;

/// The chain is verified; a name mismatch is accepted (`check_hostname=False`).
#[derive(Debug)]
struct ChainOnly(Arc<WebPkiServerVerifier>);

impl ServerCertVerifier for ChainOnly {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        // webpki checks the chain before the name: a name error means the chain held.
        match self
            .0
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
        {
            Err(Error::InvalidCertificate(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            other => other,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.0.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.0.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_verify_schemes()
    }
}

fn invalid_ca(detail: &str) -> MyError {
    MyError::client(
        "InterfaceError",
        Some(-1),
        format!("Invalid CA Certificate: {detail}"),
    )
}

/// The client configuration for `ssl_ca=ca_file`, `ssl_verify_cert=True`.
///
/// shortcut: Python's context also calls `load_default_certs()` (the system
/// store); only the caller's CA file is trusted here. Pietto always passes an
/// explicit CA (`MySQLAccess.ca_file`); upgrade if a route ever omits it.
///
/// # Errors
/// `InterfaceError` ("Invalid CA Certificate: ...") when the file cannot be read
/// or holds no certificate.
pub fn client_config(ca_file: &str, verify_identity: bool) -> Result<Arc<ClientConfig>, MyError> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut roots = RootCertStore::empty();
    let certs = CertificateDer::pem_file_iter(ca_file)
        .map_err(|_| invalid_ca("[Errno 2] No such file or directory"))?;
    for cert in certs {
        let cert = cert.map_err(|_| {
            invalid_ca("[X509: NO_CERTIFICATE_OR_CRL_FOUND] no certificate or crl found")
        })?;
        roots
            .add(cert)
            .map_err(|_| invalid_ca("[X509] invalid certificate"))?;
    }
    if roots.is_empty() {
        return Err(invalid_ca(
            "[X509: NO_CERTIFICATE_OR_CRL_FOUND] no certificate or crl found",
        ));
    }
    let tls_error = |e: Error| MyError::client("InterfaceError", Some(-1), e.to_string());
    let webpki = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .map_err(|e| MyError::client("InterfaceError", Some(-1), e.to_string()))?;
    let builder = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(tls_error)?;
    let config = if verify_identity {
        builder.with_webpki_verifier(webpki).with_no_client_auth()
    } else {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(ChainOnly(webpki)))
            .with_no_client_auth()
    };
    Ok(Arc::new(config))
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
    fn both_profiles_offer_aws_lc_rs_groups_post_quantum_first() {
        let names = |provider: &CryptoProvider| -> Vec<NamedGroup> {
            provider
                .kx_groups
                .iter()
                .map(|group| group.name())
                .collect()
        };
        let defaults = names(&rustls::crypto::aws_lc_rs::default_provider());
        assert_eq!(defaults.first(), Some(&NamedGroup::X25519MLKEM768));
        for verify_identity in [true, false] {
            let config = super::client_config(CA, verify_identity).unwrap();
            assert_eq!(names(config.crypto_provider()), defaults);
        }
    }
}
