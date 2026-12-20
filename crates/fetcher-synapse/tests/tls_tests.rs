//! The Synapse driver reaches a gRPC server over TLS. The test server answers every call with
//! gRPC "unimplemented", so getting that answer proves the TLS handshake and HTTP/2 (ALPN h2)
//! worked; a refused certificate shows up as a transport error instead.

use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use fetcher_synapse::client::SynapseClient;
use fetcher_synapse::error::SynapseClientError;
use http_body_util::Empty;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::TlsAcceptor;

/// A TLS HTTP/2 server on 127.0.0.1 with a self-signed certificate for `localhost`.
async fn start_tls_server() -> u16 {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let chain = vec![CertificateDer::from(cert.cert.der().to_vec())];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()));
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    config.alpn_protocols = vec![b"h2".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(config));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(tcp).await else { return };
                let service = hyper::service::service_fn(|_req: Request<hyper::body::Incoming>| async {
                    Ok::<_, Infallible>(
                        Response::builder()
                            .header("content-type", "application/grpc")
                            .header("grpc-status", "12")
                            .header("grpc-message", "test server")
                            .body(Empty::<Bytes>::new())
                            .unwrap(),
                    )
                });
                let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(tls), service)
                    .await;
            });
        }
    });
    port
}

#[tokio::test]
async fn connects_over_tls_when_certificate_checks_are_off() {
    let port = start_tls_server().await;
    let client = SynapseClient::connect_lazy_tls(format!("https://localhost:{port}"), false).unwrap();
    match client.get_session_stats().await {
        Err(SynapseClientError::Rpc { code, .. }) => assert_eq!(code, tonic::Code::Unimplemented),
        other => panic!("expected the server's gRPC answer over TLS, got {other:?}"),
    }
}

#[tokio::test]
async fn refuses_an_untrusted_certificate_when_checks_are_on() {
    let port = start_tls_server().await;
    let client = SynapseClient::connect_lazy_tls(format!("https://localhost:{port}"), true).unwrap();
    match client.get_session_stats().await {
        Err(SynapseClientError::Rpc { code: tonic::Code::Unimplemented, .. }) => {
            panic!("a self-signed certificate was trusted")
        }
        Err(e) => {
            // The cause is in the error chain: rustls's "invalid peer certificate: UnknownIssuer".
            let mut text = format!("{e:?}");
            let mut source = std::error::Error::source(&e);
            while let Some(s) = source {
                text.push_str(&format!(" / {s}"));
                source = s.source();
            }
            assert!(text.contains("UnknownIssuer") || text.contains("certificate"), "{text}");
        }
        Ok(_) => panic!("a self-signed certificate was trusted"),
    }
}
