use super::Error;
use bytes::Bytes;
use http_body_util::Full;
use hyper::{
    body::Incoming, client::conn::http1, header, Method, Request, Response, StatusCode, Uri,
};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::rt::TokioIo;
use reqwest::Url;
use rustls::pki_types::{pem::PemObject, CertificateDer};
use serde_json::Value;
use std::{
    future::Future,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{net::TcpStream, task::JoinHandle, time::timeout};
use tower_service::Service;

/// Sends requests only to the configured endpoint, without redirects or replay.
#[derive(Clone)]
pub(super) struct Http {
    endpoint: Uri,
    connector: HttpsConnector<Direct>,
    authorization: Option<header::HeaderValue>,
}

/// Keeps the dedicated connection alive only while its response is in use.
pub(super) struct Reply {
    /// The response remains live until this reply is dropped.
    pub(super) response: Response<Incoming>,
    _driver: Driver,
}

struct Driver(JoinHandle<()>);
impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Http {
    /// Converts a validated URL to the wire endpoint before loading credentials.
    pub(super) fn endpoint(url: &Url) -> Result<Uri, &'static str> {
        url.as_str().parse().map_err(|_| "invalid MCP endpoint")
    }

    /// Loads only this endpoint's certificate roots and bearer credential.
    pub(super) fn new(
        endpoint: Uri,
        ca_file: Option<&str>,
        bearer_env: Option<&str>,
    ) -> Result<Self, String> {
        let authorization = bearer_env.map(bearer_header).transpose()?;
        let mut roots = rustls::RootCertStore::empty();
        if let Some(path) = ca_file {
            let ca = super::read_file(std::path::Path::new(path), "configured MCP ca_file")?
                .ok_or("configured MCP ca_file does not exist")?;
            for cert in CertificateDer::pem_slice_iter(&ca) {
                let cert = cert.map_err(|_| "invalid PEM in configured MCP ca_file")?;
                roots
                    .add(cert)
                    .map_err(|_| "invalid certificate in configured MCP ca_file")?;
            }
            if roots.is_empty() {
                return Err("configured MCP ca_file contains no certificates".into());
            }
        } else if endpoint.scheme_str() == Some("https") {
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            if roots.is_empty() {
                return Err("no native TLS roots available for MCP; check system trust or configure ca_file".into());
            }
        }
        let config = rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(config)
            .https_or_http()
            .enable_http1()
            .wrap_connector(Direct);
        Ok(Self {
            endpoint,
            connector,
            authorization,
        })
    }

    /// Sends one request, marking possible transmission only after a connection is ready.
    pub(super) async fn send(
        &self,
        method: Method,
        version: Option<&str>,
        session: Option<&header::HeaderValue>,
        body: Option<Value>,
        dispatched_body_bytes: Option<&mut Option<usize>>,
    ) -> Result<Reply, Error> {
        let authority = self.endpoint.authority().ok_or("missing MCP authority")?;
        let mut request = Request::builder()
            .uri(self.endpoint.path())
            .header(header::HOST, authority.as_str())
            .header(header::CONNECTION, "close")
            .header(header::ACCEPT_ENCODING, "identity");
        if method == Method::POST {
            request = request.header(header::ACCEPT, "application/json, text/event-stream");
        }
        if let Some(auth) = &self.authorization {
            request = request.header(header::AUTHORIZATION, auth.clone());
        }
        if let Some(version) = version {
            request = request.header("mcp-protocol-version", version);
        }
        if let Some(id) = session {
            request = request.header("mcp-session-id", id.clone());
        }
        let bytes = match body {
            Some(value) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                serde_json::to_vec(&value).map_err(|_| "cannot encode MCP request")?
            }
            None => Vec::new(),
        };
        let body_len = bytes.len();
        let request = request
            .method(method)
            .body(Full::new(Bytes::from(bytes)))
            .map_err(|_| "cannot build MCP request")?;

        let io = timeout(Duration::from_secs(5), self.connector.clone().call(self.endpoint.clone()))
            .await
            .map_err(|_| Error::new("mcp_timeout", "MCP connection timed out"))?
            .map_err(|_| {
                let message = if self.endpoint.scheme_str() == Some("https") {
                    "cannot connect to MCP endpoint over HTTPS; check the address, CA trust, and certificate name"
                } else {
                    "cannot connect to MCP loopback endpoint"
                };
                Error::new("mcp_transport", message)
            })?;
        let (mut sender, connection) = http1::Builder::new()
            .max_headers(64)
            .max_buf_size(32 * 1024)
            .handshake(io)
            .await
            .map_err(|_| Error::new("mcp_transport", "cannot start MCP HTTP connection"))?;
        let driver = Driver(tokio::spawn(async move {
            let _ = connection.await;
        }));
        if let Some(dispatched) = dispatched_body_bytes {
            *dispatched = Some(body_len);
        }
        let response = sender.send_request(request).await.map_err(|e| {
            let code = if e.is_parse() {
                "mcp_protocol"
            } else {
                "mcp_transport"
            };
            Error::new(code, "invalid or incomplete MCP HTTP response")
        })?;
        if matches!(response.status(), StatusCode::OK | StatusCode::ACCEPTED)
            && response
                .headers()
                .get_all(header::CONTENT_ENCODING)
                .iter()
                .any(|encoding| !encoding.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err("unsupported MCP response encoding".into());
        }
        Ok(Reply {
            response,
            _driver: driver,
        })
    }

    /// Replaces the bearer token for later requests, reporting whether it changed.
    pub(super) fn set_token(&mut self, token: &str) -> Result<bool, Error> {
        let header = bearer(token)
            .ok_or_else(|| Error::new("mcp_auth", "the host supplied an invalid MCP token"))?;
        let changed = self.authorization.as_ref() != Some(&header);
        self.authorization = Some(header);
        Ok(changed)
    }

    /// The validated token, for exact-match redaction of echoed display text.
    pub(super) fn token(&self) -> Option<&str> {
        self.authorization
            .as_ref()?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")
    }
}

fn bearer_header(variable: &str) -> Result<header::HeaderValue, String> {
    let token = std::env::var(variable)
        .map_err(|_| format!("set MCP bearer environment variable {variable} to a valid token"))?;
    bearer(&token).ok_or_else(|| format!("invalid MCP bearer token in {variable}"))
}

fn bearer(token: &str) -> Option<header::HeaderValue> {
    let base = token.trim_end_matches('=');
    if base.is_empty()
        || !base.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/')
        })
    {
        return None;
    }
    let mut header = header::HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
    header.set_sensitive(true);
    Some(header)
}

#[derive(Clone)]
struct Direct;

impl Service<Uri> for Direct {
    type Response = TokioIo<TcpStream>;
    type Error = std::io::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, endpoint: Uri) -> Self::Future {
        Box::pin(async move {
            let host = endpoint
                .host()
                .ok_or_else(|| std::io::Error::other("missing host"))?;
            let http = endpoint.scheme_str() == Some("http");
            let port = endpoint.port_u16().unwrap_or(if http { 80 } else { 443 });
            let addresses = if host.eq_ignore_ascii_case("localhost") {
                vec![
                    (Ipv6Addr::LOCALHOST, port).into(),
                    (Ipv4Addr::LOCALHOST, port).into(),
                ]
            } else if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
                vec![SocketAddr::new(ip, port)]
            } else if http {
                // DNS cannot qualify any other name for the plaintext exception.
                return Err(std::io::Error::other("HTTP requires loopback"));
            } else {
                tokio::net::lookup_host((host, port)).await?.collect()
            };
            dial(addresses, http).await.map(TokioIo::new)
        })
    }
}

async fn dial(addresses: Vec<SocketAddr>, http: bool) -> std::io::Result<TcpStream> {
    let allowed = |ip: IpAddr| super::address_allowed(ip) && (!http || ip.is_loopback());
    for address in addresses.into_iter().filter(|a| allowed(a.ip())) {
        if let Ok(socket) = TcpStream::connect(address).await {
            if socket
                .peer_addr()
                .is_ok_and(|peer| peer == address && allowed(peer.ip()))
            {
                return Ok(socket);
            }
        }
    }
    Err(std::io::Error::other("no eligible MCP address connected"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_address_answers_dial_only_eligible_peers() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let good = listener.local_addr().unwrap();
        let port = good.port();
        // On Linux the unspecified address may connect to this very listener.
        // An IPv4-mapped literal may do the same on both platforms.
        let bad = vec![
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
            SocketAddr::from((Ipv4Addr::LOCALHOST.to_ipv6_mapped(), port)),
        ];
        assert!(runtime.block_on(dial(bad.clone(), false)).is_err());
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let mut mixed = bad;
        mixed.push(good);
        let socket = runtime.block_on(dial(mixed, false)).unwrap();
        // A successful dial can become visible before BSD makes the peer acceptable.
        let listener = runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            let (_, source) = timeout(Duration::from_secs(1), listener.accept())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(socket.local_addr().unwrap(), source);
            listener.into_std().unwrap()
        });
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
