//! OAuth 2.1 for an MCP server, as the MCP authorization specification asks
//! of a client (2025-03-26 to 2026-07-28): the server's challenge and its
//! protected resource metadata (RFC 9728), its authorization server's
//! metadata (RFC 8414, OpenID Connect discovery), dynamic registration (RFC
//! 7591), PKCE with S256, the `resource` the token is for (RFC 8707), and
//! trading a code or a refresh token for a token. The machine that bridges
//! the server is the client; a browser carries the user's consent.

use super::http::{Client, Origin, shown};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hyper::http::Uri;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// The most a metadata document or a token answer may hold.
const ANSWER_MOST: usize = 1 << 20;

/// What the server said of authorizing it, refusing a request (RFC 6750 §3,
/// RFC 9728 §5.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Challenge {
    pub resource_metadata: Option<String>,
    pub scope: Option<String>,
    pub error: Option<String>,
}

/// The `Bearer` challenge of a `WWW-Authenticate` header; none where it
/// holds none.
pub fn challenge(header: &str) -> Option<Challenge> {
    let lower = header.to_ascii_lowercase();
    let mut at = None;
    let mut from = 0;
    while let Some(found) = lower[from..].find("bearer") {
        let start = from + found;
        let before = lower[..start].chars().next_back();
        let after = lower[start + 6..].chars().next();
        if before.is_none_or(|c| c == ' ' || c == ',') && after.is_none_or(|c| c == ' ' || c == ',') {
            at = Some(start + 6);
            break;
        }
        from = start + 6;
    }
    let mut rest = &header[at?..];
    let mut said = Challenge::default();
    loop {
        rest = rest.trim_start_matches([' ', ',', '\t']);
        let name_end = rest.find(['=', ' ', ',']).unwrap_or(rest.len());
        let name = &rest[..name_end];
        if name.is_empty() {
            break;
        }
        let after = rest[name_end..].trim_start();
        let Some(value_start) = after.strip_prefix('=') else { break };
        let value_start = value_start.trim_start();
        let (value, left) = if let Some(quoted) = value_start.strip_prefix('"') {
            let mut value = String::new();
            let mut chars = quoted.char_indices();
            let mut end = quoted.len();
            while let Some((index, c)) = chars.next() {
                match c {
                    '\\' => {
                        if let Some((_, escaped)) = chars.next() {
                            value.push(escaped);
                        }
                    }
                    '"' => {
                        end = index + 1;
                        break;
                    }
                    c => value.push(c),
                }
            }
            (value, &quoted[end.min(quoted.len())..])
        } else {
            let end = value_start.find(',').unwrap_or(value_start.len());
            (value_start[..end].trim().to_string(), &value_start[end..])
        };
        match name.to_ascii_lowercase().as_str() {
            "resource_metadata" => said.resource_metadata = Some(value),
            "scope" => said.scope = Some(value),
            "error" => said.error = Some(value),
            _ => {}
        }
        rest = left;
    }
    Some(said)
}

/// Where a server's authorization comes from, as found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_endpoint: Option<String>,
    /// The resource tokens are asked for.
    pub resource: String,
    /// The scopes to ask for, as the server said them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// The authorization server says who it is when it sends the browser
    /// back (RFC 9207).
    #[serde(default)]
    pub iss_parameter: bool,
    /// How the authorization server takes a client's secret.
    #[serde(default)]
    pub auth_methods: Vec<String>,
}

/// What a server answered unauthorized: where it is open, it asks for no
/// authorization.
pub const OPEN: &str = "the server answers without authorization";

/// What the server at `url` answers a first request without credentials
/// (`get` for the older SSE transport): its status and its challenge.
async fn probe(
    client: &Arc<Client>,
    url: &str,
    get: bool,
    headers: &[(String, String)],
) -> Result<(u16, Option<Challenge>), String> {
    let mut asked: Vec<(String, String)> = headers.to_vec();
    let probe = if get {
        asked.push(("Accept".into(), "text/event-stream".into()));
        client.send("GET", url, &asked, None).await?
    } else {
        asked.push(("Content-Type".into(), "application/json".into()));
        asked.push(("Accept".into(), "application/json, text/event-stream".into()));
        let initialize = json!({"jsonrpc":"2.0","id":"fastctx-discovery","method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fastctx","version":env!("CARGO_PKG_VERSION")}}});
        client.send("POST", url, &asked, Some(serde_json::to_vec(&initialize).expect("JSON"))).await?
    };
    // A server may send several challenges, the Bearer one among others.
    let said =
        probe.headers.get_all("www-authenticate").iter().filter_map(|value| value.to_str().ok()).find_map(challenge);
    Ok((probe.status, said))
}

/// Refuses `url` unless it is HTTPS, or HTTP to this machine: credentials
/// and the user's consent go over nothing less (OAuth 2.1 §1.5).
fn secure(url: &str) -> Result<(), String> {
    let uri: Uri = url.parse().map_err(|e| format!("{}: {e}", shown(url)))?;
    let origin = Origin::of(&uri)?;
    if origin.secure || origin.loopback() {
        Ok(())
    } else {
        Err(format!("{} is not HTTPS: authorization goes over HTTPS only, or to this machine", shown(url)))
    }
}

/// `found`, where each of its endpoints is HTTPS or on this machine.
fn checked(found: Found) -> Result<Found, String> {
    secure(&found.authorization_endpoint)?;
    secure(&found.token_endpoint)?;
    if let Some(endpoint) = &found.registration_endpoint {
        secure(endpoint)?;
    }
    Ok(found)
}

/// Whether the server at `url`, sent `headers`, asks to be authorized with
/// OAuth: it refuses a first request with a `Bearer` challenge.
pub async fn asks(client: &Arc<Client>, url: &str, get: bool, headers: &[(String, String)]) -> bool {
    matches!(probe(client, url, get, headers).await, Ok((401, Some(_))))
}

/// Finds where the server at `url` is authorized: its challenge, asked by a
/// first request without credentials, then its protected resource metadata
/// and its authorization server's. A server without protected resource
/// metadata is taken as MCP 2025-03-26 has it: its authorization server is
/// at its origin.
pub async fn discover(
    client: &Arc<Client>,
    url: &str,
    get: bool,
    headers: &[(String, String)],
) -> Result<Found, String> {
    let (status, said) = probe(client, url, get, headers).await?;
    if (200..300).contains(&status) {
        return Err(OPEN.into());
    }
    if status != 401 && said.is_none() {
        return Err(format!("the server answered HTTP {status}, not asking for authorization"));
    }
    let said = said.unwrap_or_default();
    let uri: Uri = url.parse().map_err(|e| format!("{url}: {e}"))?;
    let origin = origin_of(&uri)?;
    let path = uri.path().trim_end_matches('/');
    let mut places = Vec::new();
    if let Some(place) = &said.resource_metadata {
        places.push(place.clone());
    }
    if !path.is_empty() {
        places.push(format!("{origin}/.well-known/oauth-protected-resource{path}"));
    }
    places.push(format!("{origin}/.well-known/oauth-protected-resource"));
    let mut resource = None;
    for place in places {
        if let Some(found) = document(client, &place).await?
            && let Some(servers) = found["authorization_servers"].as_array()
        {
            resource =
                Some((found.clone(), servers.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>()));
            break;
        }
    }
    let (resource_id, issuers, scopes) = match &resource {
        Some((metadata, servers)) => {
            let named = metadata["resource"]
                .as_str()
                .ok_or("the server's protected resource metadata names no resource")?
                .to_string();
            let named_origin = named.parse::<Uri>().ok().and_then(|uri| origin_of(&uri).ok());
            if named_origin.as_deref() != Some(origin.as_str()) {
                return Err(format!("the server's metadata names {named}, another origin than {url}"));
            }
            let scopes = metadata["scopes_supported"]
                .as_array()
                .map(|scopes| scopes.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                .filter(|scopes| !scopes.is_empty());
            (named, servers.clone(), scopes)
        }
        None => (url.to_string(), vec![origin.clone()], None),
    };
    let scope = said.scope.clone().or(scopes);
    let mut last = "the server names no authorization server it is authorized by".to_string();
    for issuer in issuers {
        match authorization_server(client, &issuer).await {
            Ok(Some(metadata)) => {
                // An authorization server that does not say it takes PKCE
                // with S256 is not used (MCP 2025-11-25).
                let methods = strings(&metadata["code_challenge_methods_supported"]);
                if !methods.iter().any(|method| method == "S256") {
                    last = format!("{issuer} does not say it takes PKCE with S256");
                    continue;
                }
                let endpoint = |key: &str| metadata[key].as_str().map(str::to_string);
                return checked(Found {
                    issuer: metadata["issuer"].as_str().unwrap_or(&issuer).to_string(),
                    authorization_endpoint: endpoint("authorization_endpoint")
                        .ok_or_else(|| format!("{issuer} names no authorization endpoint"))?,
                    token_endpoint: endpoint("token_endpoint")
                        .ok_or_else(|| format!("{issuer} names no token endpoint"))?,
                    registration_endpoint: endpoint("registration_endpoint"),
                    resource: resource_id,
                    scope,
                    iss_parameter: metadata["authorization_response_iss_parameter_supported"].as_bool() == Some(true),
                    auth_methods: strings(&metadata["token_endpoint_auth_methods_supported"]),
                });
            }
            // Without metadata of its authorization server, a server of MCP
            // 2025-03-26 is authorized at its origin's default endpoints.
            Ok(None) if resource.is_none() => {
                return checked(Found {
                    issuer: issuer.clone(),
                    authorization_endpoint: format!("{issuer}/authorize"),
                    token_endpoint: format!("{issuer}/token"),
                    registration_endpoint: Some(format!("{issuer}/register")),
                    resource: resource_id,
                    scope,
                    iss_parameter: false,
                    auth_methods: Vec::new(),
                });
            }
            Ok(None) => last = format!("{issuer} has no authorization server metadata"),
            Err(why) => last = why,
        }
    }
    Err(last)
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn origin_of(uri: &Uri) -> Result<String, String> {
    let scheme = uri.scheme_str().ok_or_else(|| format!("{uri} has no scheme"))?;
    let authority = uri.authority().ok_or_else(|| format!("{uri} has no host"))?;
    Ok(format!("{scheme}://{authority}"))
}

/// The JSON object at `url`; none where it is not there.
async fn document(client: &Arc<Client>, url: &str) -> Result<Option<Value>, String> {
    secure(url)?;
    let response = match client.send("GET", url, &[("Accept".into(), "application/json".into())], None).await {
        Ok(response) => response,
        Err(why) => return Err(format!("reading {}: {why}", shown(url))),
    };
    if response.status != 200 {
        return Ok(None);
    }
    let bytes = response.bytes(ANSWER_MOST).await.map_err(|why| format!("reading {}: {why}", shown(url)))?;
    Ok(serde_json::from_slice::<Value>(&bytes).ok().filter(Value::is_object))
}

/// The metadata of the authorization server `issuer`, where it keeps it at
/// one of the places RFC 8414 and OpenID Connect discovery say, naming
/// itself as `issuer`.
async fn authorization_server(client: &Arc<Client>, issuer: &str) -> Result<Option<Value>, String> {
    let uri: Uri = issuer.parse().map_err(|e| format!("{issuer}: {e}"))?;
    let origin = origin_of(&uri)?;
    let path = uri.path().trim_end_matches('/');
    let places = if path.is_empty() {
        vec![
            format!("{origin}/.well-known/oauth-authorization-server"),
            format!("{origin}/.well-known/openid-configuration"),
        ]
    } else {
        vec![
            format!("{origin}/.well-known/oauth-authorization-server{path}"),
            format!("{origin}/.well-known/openid-configuration{path}"),
            format!("{origin}{path}/.well-known/openid-configuration"),
        ]
    };
    for place in places {
        if let Some(metadata) = document(client, &place).await? {
            let named = metadata["issuer"].as_str().unwrap_or_default();
            if named.trim_end_matches('/') == issuer.trim_end_matches('/') {
                return Ok(Some(metadata));
            }
        }
    }
    Ok(None)
}

/// A client of the authorization server, and how it says its secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registered {
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// `none`, `client_secret_basic` or `client_secret_post`.
    pub auth_method: String,
}

impl Registered {
    /// A client registered beforehand, saying its secret as the
    /// authorization server takes it.
    pub fn given(client_id: String, client_secret: Option<String>, found: &Found) -> Self {
        let auth_method = match &client_secret {
            None => "none",
            Some(_) if found.auth_methods.iter().any(|method| method == "client_secret_basic") => "client_secret_basic",
            Some(_) if found.auth_methods.iter().any(|method| method == "client_secret_post") => "client_secret_post",
            Some(_) => "client_secret_basic",
        };
        Self { client_id, client_secret, auth_method: auth_method.into() }
    }
}

/// Registers this machine as a client of the authorization server, a native
/// application coming back to `redirect` (RFC 7591).
pub async fn register(client: &Arc<Client>, found: &Found, redirect: &str) -> Result<Registered, String> {
    let endpoint = found.registration_endpoint.as_ref().ok_or_else(|| {
        format!("{} registers no clients itself: give the client registered with it beforehand", found.issuer)
    })?;
    let mut asked = json!({
        "client_name": "Fastctx",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": "native",
    });
    if let Some(scope) = &found.scope {
        asked["scope"] = scope.clone().into();
    }
    let headers = [("Content-Type".into(), "application/json".into()), ("Accept".into(), "application/json".into())];
    let response = client.send("POST", endpoint, &headers, Some(serde_json::to_vec(&asked).expect("JSON"))).await?;
    let status = response.status;
    if !(200..300).contains(&status) {
        let said = response.said().await;
        return Err(format!("{} did not register this machine (HTTP {status}): {said}", found.issuer));
    }
    let answer: Value = serde_json::from_slice(&response.bytes(ANSWER_MOST).await?)
        .map_err(|e| format!("{} answered its registration with no JSON: {e}", found.issuer))?;
    let client_id = answer["client_id"].as_str().ok_or_else(|| format!("{} gave no client id", found.issuer))?;
    let client_secret = answer["client_secret"].as_str().map(str::to_string);
    let auth_method = answer["token_endpoint_auth_method"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| if client_secret.is_some() { "client_secret_basic" } else { "none" }.into());
    Ok(Registered { client_id: client_id.to_string(), client_secret, auth_method })
}

/// A PKCE verifier and the challenge sent for it.
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

pub fn pkce() -> Pkce {
    let verifier = random(32);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    Pkce { verifier, challenge }
}

/// `bytes` random bytes, as URL-safe text.
pub fn random(bytes: usize) -> String {
    let mut drawn = vec![0; bytes];
    getrandom::fill(&mut drawn).expect("the system's random numbers");
    URL_SAFE_NO_PAD.encode(drawn)
}

/// The address the user opens to authorize `client_id`, coming back to
/// `redirect` with `state`.
pub fn authorization_url(
    found: &Found,
    client_id: &str,
    redirect: &str,
    scope: Option<&str>,
    state: &str,
    challenge: &str,
) -> String {
    let mut pairs = vec![
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("resource", found.resource.as_str()),
    ];
    if let Some(scope) = scope {
        pairs.push(("scope", scope));
    }
    let query = pairs.iter().map(|(name, value)| format!("{name}={}", encode(value))).collect::<Vec<_>>().join("&");
    let joint = if found.authorization_endpoint.contains('?') { '&' } else { '?' };
    format!("{}{joint}{query}", found.authorization_endpoint)
}

/// What the authorization server sent the browser back with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Returned {
    pub code: String,
    pub state: String,
    pub iss: Option<String>,
}

/// What the address the browser came back to says, a whole address or its
/// query alone: the code and state, or why the user was refused.
pub fn returned(address: &str) -> Result<Returned, String> {
    let query = address.split_once('?').map_or(address, |(_, query)| query);
    let query = query.split('#').next().unwrap_or_default();
    let mut code = None;
    let mut state = None;
    let mut iss = None;
    let mut error = None;
    let mut description = None;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = decode(value);
        match name {
            "code" => code = Some(value),
            "state" => state = Some(value),
            "iss" => iss = Some(value),
            "error" => error = Some(value),
            "error_description" => description = Some(value),
            _ => {}
        }
    }
    if let Some(error) = error {
        return Err(match description {
            Some(description) => format!("the authorization was refused: {error}: {description}"),
            None => format!("the authorization was refused: {error}"),
        });
    }
    Ok(Returned {
        code: code.ok_or("the address the browser came back to holds no code")?,
        state: state.ok_or("the address the browser came back to holds no state")?,
        iss,
    })
}

/// What a token endpoint granted.
#[derive(Clone, Debug, Deserialize)]
pub struct Granted {
    pub access_token: String,
    #[serde(default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default)]
    pub scope: Option<String>,
}

/// Trades the code the browser came back with for a token.
pub async fn exchange(
    client: &Arc<Client>,
    token_endpoint: &str,
    who: &Registered,
    code: &str,
    redirect: &str,
    verifier: &str,
    resource: &str,
) -> Result<Granted, String> {
    let form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code.to_string()),
        ("redirect_uri", redirect.to_string()),
        ("code_verifier", verifier.to_string()),
        ("resource", resource.to_string()),
    ];
    token(client, token_endpoint, who, form).await
}

/// Trades a refresh token for a new token.
pub async fn refresh(
    client: &Arc<Client>,
    token_endpoint: &str,
    who: &Registered,
    refresh_token: &str,
    resource: &str,
) -> Result<Granted, String> {
    let form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token.to_string()),
        ("resource", resource.to_string()),
    ];
    token(client, token_endpoint, who, form).await
}

async fn token(
    client: &Arc<Client>,
    endpoint: &str,
    who: &Registered,
    mut form: Vec<(&str, String)>,
) -> Result<Granted, String> {
    let mut headers = vec![
        ("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string()),
        ("Accept".to_string(), "application/json".to_string()),
    ];
    match (&who.client_secret, who.auth_method.as_str()) {
        (Some(secret), "client_secret_post") => {
            form.push(("client_id", who.client_id.clone()));
            form.push(("client_secret", secret.clone()));
        }
        (Some(secret), _) => {
            let pair = format!("{}:{}", encode(&who.client_id), encode(secret));
            headers.push(("Authorization".into(), format!("Basic {}", STANDARD.encode(pair))));
        }
        (None, _) => form.push(("client_id", who.client_id.clone())),
    }
    let body = form.iter().map(|(name, value)| format!("{name}={}", encode(value))).collect::<Vec<_>>().join("&");
    let response = client.send("POST", endpoint, &headers, Some(body.into_bytes())).await?;
    let status = response.status;
    let bytes = response.bytes(ANSWER_MOST).await?;
    if status != 200 {
        let said: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let error = said["error"].as_str().unwrap_or("an error");
        return Err(match said["error_description"].as_str() {
            Some(description) => format!("the authorization server refused (HTTP {status}): {error}: {description}"),
            None => format!("the authorization server refused (HTTP {status}): {error}"),
        });
    }
    let granted: Granted =
        serde_json::from_slice(&bytes).map_err(|e| format!("the authorization server answered no token: {e}"))?;
    // Only a bearer token is sent as one.
    if let Some(kind) = &granted.token_type
        && !kind.eq_ignore_ascii_case("bearer")
    {
        return Err(format!("the authorization server granted a {kind} token, and only Bearer tokens are sent"));
    }
    Ok(granted)
}

/// `value` percent-encoded but for RFC 3986's unreserved characters.
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A query component with its `%XX` and `+` taken back.
pub fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%'
            && let Some(hex) = bytes.get(index + 1..index + 3)
            && let Some(decoded) = std::str::from_utf8(hex).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(decoded);
            index += 3;
            continue;
        }
        out.push(if byte == b'+' { b' ' } else { byte });
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
