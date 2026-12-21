//! A phone made of code: what the Android app does to connect, for the tests and `--phone`.

use super::PROTOCOL;
use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{self, ClientConfig, DigitallySignedStruct, Error, SignatureScheme, crypto};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// Trusts the one certificate with this fingerprint.
#[derive(Debug)]
struct Pinned(Vec<u8>);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if Sha256::digest(certificate.as_ref()).as_slice() == self.0 {
            return Ok(ServerCertVerified::assertion());
        }
        Err(Error::General("another certificate than the one paired with".into()))
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 only".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let known = crypto::aws_lc_rs::default_provider().signature_verification_algorithms;
        crypto::verify_tls13_signature(message, certificate, signed, &known)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        crypto::aws_lc_rs::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

/// What a pairing link says.
pub struct Paired {
    pub at: Vec<String>,
    pub port: u16,
    pub key: String,
    pub code: String,
}

impl Paired {
    pub fn read(link: &str) -> Result<Paired> {
        let query = link.strip_prefix("roundtable://pair?").context("not a pairing link")?;
        let fields: HashMap<&str, &str> = query.split('&').filter_map(|part| part.split_once('=')).collect();
        let field = |name| fields.get(name).copied().with_context(|| format!("the link has no {name}"));
        Ok(Paired {
            at: field("at")?.split(',').map(str::to_string).collect(),
            port: field("port")?.parse()?,
            key: field("key")?.to_string(),
            code: field("code")?.to_string(),
        })
    }
}

pub struct Client {
    socket: WebSocketStream<TlsStream<TcpStream>>,
    asked: u32,
}

impl Client {
    /// Connect with the headers that say who it is: `roundtable-code`, or `authorization`.
    pub async fn connect(at: &str, port: u16, key: &str, headers: &[(&'static str, &str)]) -> Result<Client> {
        let config = ClientConfig::builder_with_provider(Arc::new(crypto::aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned(BASE64.decode(key)?)))
            .with_no_client_auth();
        let stream = TcpStream::connect((at, port)).await?;
        let name = ServerName::try_from("roundtable")?;
        let stream = TlsConnector::from(Arc::new(config)).connect(name, stream).await?;
        let mut request = "wss://roundtable/".into_client_request()?;
        request.headers_mut().insert("roundtable-protocol", PROTOCOL.to_string().parse()?);
        for (name, value) in headers {
            request.headers_mut().insert(*name, value.parse()?);
        }
        let (socket, _) = tokio_tungstenite::client_async(request, stream).await?;
        Ok(Client { socket, asked: 0 })
    }

    /// The next message, within a minute: the user has to let a new phone in.
    pub async fn next(&mut self) -> Result<Value> {
        loop {
            let next = tokio::time::timeout(Duration::from_secs(60), self.socket.next()).await?;
            match next.context("the connection ended")?? {
                Message::Text(text) => return Ok(serde_json::from_str(text.as_str())?),
                Message::Close(_) => bail!("the connection was closed"),
                _ => {}
            }
        }
    }

    /// Ask for something and do not wait: the number its answer will have.
    pub async fn send(&mut self, what: &str, args: Value) -> Result<u32> {
        self.asked += 1;
        let asked = json!({ "id": self.asked, "do": what, "args": args });
        self.socket.send(Message::text(asked.to_string())).await?;
        Ok(self.asked)
    }

    /// Ask for something, and what came of it. `seen` gets what is sent meanwhile.
    pub async fn ask(&mut self, what: &str, args: Value, mut seen: impl FnMut(Value)) -> Result<Value> {
        self.send(what, args).await?;
        loop {
            let mut next = self.next().await?;
            if next["id"] != self.asked {
                seen(next);
                continue;
            }
            match next["error"].as_str() {
                Some(why) => bail!("{what}: {why}"),
                None => return Ok(next["ok"].take()),
            }
        }
    }
}
