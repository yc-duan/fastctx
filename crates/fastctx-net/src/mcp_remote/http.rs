//! HTTP/1.1 to an MCP server and its authorization server: over TLS checked
//! against the web's public authorities for `https`, through the system's
//! proxy where it names one, connections kept between requests. Plain
//! `http` is spoken to whatever address the user gave, as hosts do.

use bytes::Bytes;
use fastctx_platform::sync::Mutex;
use http_body_util::{BodyExt as _, Full};
use hyper::Request;
use hyper::body::Incoming;
use hyper::client::conn::http1::SendRequest;
use hyper::http::{HeaderMap, Uri};
use hyper_util::rt::TokioIo;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite};

/// How long connecting, or waiting for a response's head, may take.
const PATIENCE: Duration = Duration::from_secs(30);
/// Connections kept idle to one origin.
const IDLE_KEPT: usize = 4;
/// How long a connection is kept idle where the server does not say: less
/// than the five seconds common servers keep one.
const IDLE_FOR: Duration = Duration::from_secs(4);
/// The longest a connection is kept idle, whatever the server says.
const IDLE_MOST: Duration = Duration::from_secs(60);

/// `url` as an error says it: without what may carry credentials, its user
/// and its query.
pub fn shown(url: &str) -> String {
    let (bare, cut) = match url.find(['?', '#']) {
        Some(at) => (&url[..at], true),
        None => (url, false),
    };
    let bare = match bare.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
            format!("{scheme}://{host}{path}")
        }
        None => bare.to_string(),
    };
    if cut { format!("{bare}?…") } else { bare }
}

/// A connection a request goes on, plain or in TLS.
pub trait Io: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}

/// Where a request goes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin {
    pub secure: bool,
    pub host: String,
    pub port: u16,
}

impl Origin {
    /// The origin of `uri`, for `https` and `http`, or `wss` and `ws`.
    pub fn of(uri: &Uri) -> Result<Self, String> {
        let secure = match uri.scheme_str() {
            Some("https" | "wss") => true,
            Some("http" | "ws") => false,
            _ => return Err(format!("{} is no http, https, ws or wss address", shown(&uri.to_string()))),
        };
        let host = uri
            .host()
            .ok_or_else(|| format!("{} has no host", shown(&uri.to_string())))?
            .trim_matches(['[', ']'])
            .to_string();
        let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
        Ok(Self { secure, host, port })
    }

    /// As a `Host` header says it.
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == if self.secure { 443 } else { 80 } { host } else { format!("{host}:{}", self.port) }
    }

    pub fn loopback(&self) -> bool {
        self.host == "localhost" || self.host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }
}

/// A connection to `origin`, through the system's proxy where it names one
/// for that host, in TLS for a secure origin.
pub async fn connect(origin: &Origin) -> Result<Box<dyn Io>, String> {
    let tcp = tokio::time::timeout(PATIENCE, crate::web::reach(&origin.host, origin.port, origin.loopback()))
        .await
        .map_err(|_| format!("{}:{} did not answer within {} s", origin.host, origin.port, PATIENCE.as_secs()))?
        .map_err(|failure| failure.why)?;
    let _ = tcp.set_nodelay(true);
    if !origin.secure {
        return Ok(Box::new(tcp));
    }
    let name =
        rustls::pki_types::ServerName::try_from(origin.host.clone()).map_err(|e| format!("{}: {e}", origin.host))?;
    let tls = tokio::time::timeout(PATIENCE, tokio_rustls::TlsConnector::from(crate::web::config()).connect(name, tcp))
        .await
        .map_err(|_| format!("TLS with {} took longer than {} s", origin.host, PATIENCE.as_secs()))?
        .map_err(|e| format!("TLS with {}: {e}", origin.host))?;
    Ok(Box::new(tls))
}

/// A connection kept idle: until when it is taken again.
struct Idle {
    sender: SendRequest<Full<Bytes>>,
    until: Instant,
}

/// Requests over connections kept between them.
#[derive(Default)]
pub struct Client {
    idle: Mutex<HashMap<Origin, Vec<Idle>>>,
}

/// A response being read.
pub struct Response {
    pub status: u16,
    pub headers: HeaderMap,
    body: Incoming,
    /// The connection, kept again once the body is read whole.
    kept: Option<Reuse>,
}

/// A response's connection, to be kept for `keep` once its body is read.
struct Reuse {
    origin: Origin,
    sender: SendRequest<Full<Bytes>>,
    client: Arc<Client>,
    keep: Duration,
}

impl Client {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Sends `method` to `url` with `headers` and `body`. A connection kept
    /// from before that the server closed meanwhile is given up for a new
    /// one, and the request sent again only where nothing of it went, or
    /// where sending it twice changes nothing: a POST that may have reached
    /// the server is not sent again.
    pub async fn send(
        self: &Arc<Self>,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
    ) -> Result<Response, String> {
        let uri: Uri = url.parse().map_err(|e| format!("{}: {e}", shown(url)))?;
        let origin = Origin::of(&uri)?;
        let path = uri.path_and_query().map_or("/", |path| path.as_str()).to_string();
        let body = Bytes::from(body.unwrap_or_default());
        let repeatable = matches!(method, "GET" | "HEAD" | "DELETE");
        loop {
            let (mut sender, reused) = self.sender(&origin).await?;
            let mut builder = Request::builder()
                .method(method)
                .uri(path.as_str())
                .header(hyper::header::HOST, origin.authority())
                .header(hyper::header::USER_AGENT, concat!("fastctx/", env!("CARGO_PKG_VERSION")));
            for (name, value) in headers {
                builder = builder.header(name.as_str(), value.as_str());
            }
            let request = builder.body(Full::new(body.clone())).map_err(|e| format!("{}: {e}", shown(url)))?;
            match tokio::time::timeout(PATIENCE, sender.send_request(request)).await {
                Err(_) => return Err(format!("{} did not answer within {} s", shown(url), PATIENCE.as_secs())),
                Ok(Err(error)) if reused && (error.is_canceled() || (repeatable && error.is_incomplete_message())) => {
                    continue;
                }
                Ok(Err(error)) if reused && error.is_incomplete_message() => {
                    return Err(format!(
                        "{} closed the connection as the request went; whether it took the request is unknown",
                        shown(url)
                    ));
                }
                Ok(Err(error)) => return Err(format!("{}: {error}", shown(url))),
                Ok(Ok(response)) => {
                    let status = response.status().as_u16();
                    let headers = response.headers().clone();
                    let keep = kept_for(&headers);
                    return Ok(Response {
                        status,
                        headers,
                        body: response.into_body(),
                        kept: Some(Reuse { origin, sender, client: self.clone(), keep }),
                    });
                }
            }
        }
    }

    /// A connection to `origin` ready for a request: one kept, or a new one;
    /// whether it was kept.
    async fn sender(&self, origin: &Origin) -> Result<(SendRequest<Full<Bytes>>, bool), String> {
        loop {
            let kept = self.idle.lock().get_mut(origin).and_then(Vec::pop);
            let Some(Idle { mut sender, until }) = kept else { break };
            if Instant::now() < until && sender.ready().await.is_ok() {
                return Ok((sender, true));
            }
        }
        let io = connect(origin).await?;
        let (sender, connection) =
            tokio::time::timeout(PATIENCE, hyper::client::conn::http1::handshake(TokioIo::new(io)))
                .await
                .map_err(|_| format!("HTTP with {} took longer than {} s", origin.host, PATIENCE.as_secs()))?
                .map_err(|e| format!("HTTP with {}: {e}", origin.host))?;
        fastctx_platform::task::spawn(async move {
            let _ = connection.await;
        });
        Ok((sender, false))
    }

    fn keep(&self, origin: Origin, sender: SendRequest<Full<Bytes>>, keep: Duration) {
        if keep.is_zero() {
            return;
        }
        let mut idle = self.idle.lock();
        let kept = idle.entry(origin).or_default();
        if kept.len() < IDLE_KEPT {
            kept.push(Idle { sender, until: Instant::now() + keep });
        }
    }
}

/// How long a connection may be kept idle after a response with `headers`:
/// a second less than the server's `Keep-Alive: timeout`, or `IDLE_FOR`
/// where it says none; never where it closes it.
fn kept_for(headers: &HeaderMap) -> Duration {
    let says = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_ascii_lowercase);
    if says("connection").is_some_and(|connection| connection.split(',').any(|token| token.trim() == "close")) {
        return Duration::ZERO;
    }
    let timeout = says("keep-alive").and_then(|keep| {
        keep.split(',').find_map(|part| {
            part.trim().strip_prefix("timeout=").and_then(|seconds| seconds.trim().parse::<u64>().ok())
        })
    });
    match timeout {
        Some(seconds) => Duration::from_secs(seconds.saturating_sub(1)).min(IDLE_MOST),
        None => IDLE_FOR,
    }
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    /// Whether the body is a stream of server-sent events.
    pub fn is_events(&self) -> bool {
        self.header("content-type").is_some_and(|kind| kind.trim_start().starts_with("text/event-stream"))
    }

    /// The body's next bytes; none at its end. Read whole, its connection is
    /// kept for the next request.
    pub async fn chunk(&mut self) -> Result<Option<Bytes>, String> {
        loop {
            match self.body.frame().await {
                None => {
                    if let Some(Reuse { origin, sender, client, keep }) = self.kept.take() {
                        client.keep(origin, sender, keep);
                    }
                    return Ok(None);
                }
                Some(Err(error)) => {
                    self.kept = None;
                    return Err(error.to_string());
                }
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data()
                        && !data.is_empty()
                    {
                        return Ok(Some(data));
                    }
                }
            }
        }
    }

    /// The whole body, refused past `limit` bytes, within `PATIENCE` for
    /// each part.
    pub async fn bytes(mut self, limit: usize) -> Result<Vec<u8>, String> {
        let mut all = Vec::new();
        while let Some(chunk) = tokio::time::timeout(PATIENCE, self.chunk())
            .await
            .map_err(|_| format!("the body sent nothing for {} s", PATIENCE.as_secs()))??
        {
            if all.len() + chunk.len() > limit {
                return Err(format!("the body is longer than {limit} bytes"));
            }
            all.extend_from_slice(&chunk);
        }
        Ok(all)
    }

    /// The body's start, as text to say in an error.
    pub async fn said(self) -> String {
        match self.bytes(64 * 1024).await {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                let text = text.trim();
                text.chars().take(300).collect()
            }
            Err(_) => String::new(),
        }
    }
}
