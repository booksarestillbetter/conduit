//! "Use HTTPS" on a Transmission node: Conduit reaches it over TLS, honours "Check the
//! certificate", and refuses an untrusted certificate when checks are on.

use std::sync::Arc;

use fetcher_core::config::FetcherNodeConfig;
use fetcher_transmission::TransmissionClient;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::TlsAcceptor;

/// A TLS server on 127.0.0.1 (self-signed for `localhost`) that answers every request with a
/// successful Transmission `session-get`.
async fn start_tls_transmission() -> u16 {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let chain = vec![CertificateDer::from(cert.cert.der().to_vec())];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()));
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(tcp).await else { return };
                let mut buf = vec![0u8; 16 * 1024];
                let _ = tls.read(&mut buf).await;
                let body = r#"{"result":"success","arguments":{"version":"4.1.5","rpc-version":18}}"#;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = tls.write_all(reply.as_bytes()).await;
                let _ = tls.shutdown().await;
            });
        }
    });
    port
}

fn node(port: u16, verify_tls: bool) -> FetcherNodeConfig {
    serde_json::from_value(serde_json::json!({
        "name": "tls-test",
        "host": "localhost",
        "client_type": "transmission",
        "port": port,
        "use_ssl": true,
        "verify_tls": verify_tls,
    }))
    .unwrap()
}

#[tokio::test]
async fn reaches_transmission_over_https_with_checks_off() {
    let port = start_tls_transmission().await;
    let client = TransmissionClient::new(node(port, false));
    let session = client.get_session().await.expect("HTTPS request should succeed");
    assert_eq!(session["version"], "4.1.5");
}

#[tokio::test]
async fn refuses_an_untrusted_certificate_with_checks_on() {
    let port = start_tls_transmission().await;
    let client = TransmissionClient::new(node(port, true));
    let err = client.get_session().await.expect_err("a self-signed certificate must not be trusted");
    let text = format!("{err:#}");
    assert!(text.to_lowercase().contains("certificate") || text.contains("UnknownIssuer"), "{text}");
}
