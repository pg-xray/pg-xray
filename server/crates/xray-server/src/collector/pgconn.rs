//! PostgreSQL connection with libpq-style `sslmode`.
//!
//! tokio-postgres itself only understands sslmode disable / prefer / require and rejects
//! `sslrootcert`, so the DSN is pre-processed here:
//!
//! | sslmode      | encrypted          | certificate checked              |
//! |--------------|--------------------|----------------------------------|
//! | disable      | no                 | -                                |
//! | prefer (def) | if server supports | no (same as libpq)               |
//! | require      | yes                | no (same as libpq)               |
//! | verify-ca    | yes                | chain against root certificates  |
//! | verify-full  | yes                | chain and host name              |
//!
//! Root certificates: `sslrootcert=<file>` (PEM), `sslrootcert=system` or unset → the OS store.

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::sync::Arc;
use tokio_postgres::{Client, Config, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;
use tracing::warn;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SslMode {
    Disable,
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

#[derive(Clone, Debug)]
pub struct PgTarget {
    pub config: Config,
    pub mode: SslMode,
    pub root_cert: Option<String>,
}

/// application_name of the monitoring connections (unless the DSN sets one).
pub const MONITOR_APP: &str = "pg_xray";

/// Splits sslmode / sslrootcert out of a key=value or URL DSN and parses the rest.
pub fn parse_dsn(dsn: &str) -> anyhow::Result<PgTarget> {
    let mut mode = SslMode::Prefer;
    let mut root_cert = None;
    let mut take = |k: &str, v: &str| -> anyhow::Result<bool> {
        match k {
            "sslmode" => {
                mode = match v {
                    "disable" => SslMode::Disable,
                    "allow" | "prefer" => SslMode::Prefer,
                    "require" => SslMode::Require,
                    "verify-ca" => SslMode::VerifyCa,
                    "verify-full" => SslMode::VerifyFull,
                    _ => anyhow::bail!("unknown sslmode '{v}'"),
                };
                Ok(true)
            }
            "sslrootcert" => {
                root_cert = Some(v.to_string());
                Ok(true)
            }
            // libpq client-certificate options are not supported yet; fail loudly instead of ignoring.
            "sslcert" | "sslkey" | "sslpassword" => anyhow::bail!("{k} (client certificates) is not supported yet"),
            _ => Ok(false),
        }
    };

    let cleaned = if dsn.starts_with("postgres://") || dsn.starts_with("postgresql://") {
        match dsn.split_once('?') {
            None => dsn.to_string(),
            Some((base, query)) => {
                let mut kept = Vec::new();
                for kv in query.split('&').filter(|s| !s.is_empty()) {
                    let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                    if !take(k, v)? {
                        kept.push(kv);
                    }
                }
                if kept.is_empty() {
                    base.to_string()
                } else {
                    format!("{base}?{}", kept.join("&"))
                }
            }
        }
    } else {
        let mut kept = Vec::new();
        for tok in split_kv(dsn) {
            let (k, v) = tok.split_once('=').unwrap_or((tok.as_str(), ""));
            let v_unq = v.trim_matches('\'');
            if !take(k.trim(), v_unq)? {
                kept.push(tok.clone());
            }
        }
        kept.join(" ")
    };
    let mut config: Config = cleaned.parse()?;
    // The extension leaves this server's own statements out of plan capture (and they are easy
    // to tell apart in pg_stat_activity).
    if config.get_application_name().is_none() {
        config.application_name(MONITOR_APP);
    }
    config.ssl_mode(match mode {
        SslMode::Disable => tokio_postgres::config::SslMode::Disable,
        SslMode::Prefer => tokio_postgres::config::SslMode::Prefer,
        _ => tokio_postgres::config::SslMode::Require,
    });
    Ok(PgTarget { config, mode, root_cert })
}

/// Splits `a=1 b='x y' c=3` keeping quoted values whole.
fn split_kv(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if quoted => {
                cur.push(c);
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '\'' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    // "key = value" written with spaces
    let mut merged: Vec<String> = Vec::new();
    for t in out {
        if t == "=" || t.starts_with('=') || merged.last().is_some_and(|l| l.ends_with('=')) {
            if let Some(l) = merged.last_mut() {
                l.push_str(&t);
                continue;
            }
        }
        merged.push(t);
    }
    merged
}

pub async fn connect(target: &PgTarget) -> anyhow::Result<Client> {
    if target.mode == SslMode::Disable {
        let (client, conn) = target.config.connect(NoTls).await?;
        spawn_conn(conn);
        return Ok(client);
    }
    let tls = MakeRustlsConnect::new(client_config(target)?);
    let (client, conn) = target.config.connect(tls).await?;
    spawn_conn(conn);
    Ok(client)
}

fn spawn_conn<F>(conn: F)
where
    F: std::future::Future<Output = Result<(), tokio_postgres::Error>> + Send + 'static,
{
    tokio::spawn(async move {
        if let Err(e) = conn.await {
            warn!("PostgreSQL connection lost: {e}");
        }
    });
}

// ring without post-quantum key exchange: PostgreSQL servers do not offer it either.
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn client_config(target: &PgTarget) -> anyhow::Result<ClientConfig> {
    let builder = ClientConfig::builder_with_provider(provider()).with_safe_default_protocol_versions()?;
    let cfg = match target.mode {
        SslMode::Prefer | SslMode::Require | SslMode::Disable => {
            builder.dangerous().with_custom_certificate_verifier(Arc::new(AcceptAny)).with_no_client_auth()
        }
        SslMode::VerifyFull => builder.with_root_certificates(roots(target)?).with_no_client_auth(),
        SslMode::VerifyCa => {
            let inner = rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(roots(target)?), provider()).build()?;
            builder.dangerous().with_custom_certificate_verifier(Arc::new(ChainOnly(inner))).with_no_client_auth()
        }
    };
    Ok(cfg)
}

fn roots(target: &PgTarget) -> anyhow::Result<RootCertStore> {
    let mut store = RootCertStore::empty();
    match target.root_cert.as_deref() {
        Some(path) if path != "system" => {
            let pem = std::fs::read(path).map_err(|e| anyhow::anyhow!("sslrootcert {path}: {e}"))?;
            for cert in rustls_pemfile::certs(&mut pem.as_slice()) {
                store.add(cert?)?;
            }
        }
        _ => {
            let found = rustls_native_certs::load_native_certs();
            for cert in found.certs {
                let _ = store.add(cert);
            }
        }
    }
    if store.is_empty() {
        anyhow::bail!("no root certificates for sslmode verify-ca/verify-full");
    }
    Ok(store)
}

fn all_schemes() -> Vec<SignatureScheme> {
    provider().signature_verification_algorithms.supported_schemes()
}

/// sslmode prefer/require: encrypted, certificate not checked (libpq behaves the same).
#[derive(Debug)]
struct AcceptAny;

impl ServerCertVerifier for AcceptAny {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &provider().signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &provider().signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        all_schemes()
    }
}

/// sslmode verify-ca: the chain must lead to a trusted root; the host name is not compared.
#[derive(Debug)]
struct ChainOnly(Arc<rustls::client::WebPkiServerVerifier>);

impl ServerCertVerifier for ChainOnly {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        inter: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match self.0.verify_server_cert(end, inter, name, ocsp, now) {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::NotValidForName))
            | Err(rustls::Error::InvalidCertificate(rustls::CertificateError::NotValidForNameContext { .. })) => {
                Ok(ServerCertVerified::assertion())
            }
            other => other,
        }
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls12_signature(m, c, d)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls13_signature(m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_verify_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ssl_options_from_both_forms() {
        let t = parse_dsn("host=db user=mon sslmode=verify-full sslrootcert='/etc/ca root.pem' dbname=postgres").unwrap();
        assert_eq!(t.mode, SslMode::VerifyFull);
        assert_eq!(t.root_cert.as_deref(), Some("/etc/ca root.pem"));
        assert_eq!(t.config.get_dbname(), Some("postgres"));

        let t = parse_dsn("postgres://mon@db:5433/postgres?sslmode=verify-ca&application_name=x").unwrap();
        assert_eq!(t.mode, SslMode::VerifyCa);
        assert_eq!(t.config.get_ports(), &[5433]);
        assert_eq!(t.config.get_application_name(), Some("x"));

        assert_eq!(parse_dsn("host=db").unwrap().mode, SslMode::Prefer);
        assert!(parse_dsn("host=db sslmode=bogus").is_err());
        assert!(parse_dsn("host=db sslcert=a.pem").is_err());
    }
}
