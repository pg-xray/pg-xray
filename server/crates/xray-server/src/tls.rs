//! HTTPS for the web UI: `XRAY_TLS_CERT` (PEM chain) and `XRAY_TLS_KEY` (PEM private key).

use axum::extract::ConnectInfo;
use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_rustls::rustls::{self, ServerConfig};
use tokio_rustls::TlsAcceptor;
use tower_service::Service;
use tracing::{debug, warn};

pub struct TlsFiles {
    cert: String,
    key: String,
}

impl TlsFiles {
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let get = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty());
        match (get("XRAY_TLS_CERT"), get("XRAY_TLS_KEY")) {
            (Some(cert), Some(key)) => {
                let files = Self { cert, key };
                files.config()?; // fail at startup, not at the first connection
                Ok(Some(files))
            }
            (None, None) => Ok(None),
            _ => anyhow::bail!("set both XRAY_TLS_CERT and XRAY_TLS_KEY"),
        }
    }

    #[allow(deprecated)] // ring provider: see collector::pgconn
    fn config(&self) -> anyhow::Result<ServerConfig> {
        let certs = rustls_pemfile::certs(&mut std::fs::read(&self.cert)?.as_slice()).collect::<Result<Vec<_>, _>>()?;
        anyhow::ensure!(!certs.is_empty(), "{}: no certificate", self.cert);
        let key = rustls_pemfile::private_key(&mut std::fs::read(&self.key)?.as_slice())?
            .ok_or_else(|| anyhow::anyhow!("{}: no private key", self.key))?;
        let mut cfg = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(certs, key)?;
        cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Ok(cfg)
    }
}

pub async fn serve(listener: TcpListener, app: Router, files: TlsFiles) -> anyhow::Result<()> {
    let acceptor = TlsAcceptor::from(Arc::new(files.config()?));
    loop {
        let (tcp, addr) = match listener.accept().await {
            Ok(x) => x,
            Err(e) => {
                warn!("accept failed: {e}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            }
        };
        let acceptor = acceptor.clone();
        let app = app.clone();
        tokio::spawn(async move {
            let stream = match tokio::time::timeout(std::time::Duration::from_secs(10), acceptor.accept(tcp)).await {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    debug!("TLS handshake with {addr} failed: {e}");
                    return;
                }
                Err(_) => return,
            };
            let svc = hyper::service::service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
                req.extensions_mut().insert(ConnectInfo::<SocketAddr>(addr));
                let mut app = app.clone();
                async move { app.call(req.map(axum::body::Body::new)).await }
            });
            if let Err(e) = Builder::new(TokioExecutor::new()).serve_connection_with_upgrades(TokioIo::new(stream), svc).await {
                debug!("connection {addr}: {e}");
            }
        });
    }
}
