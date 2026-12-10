//! Authorizing a server this machine bridges with OAuth, as its user asks
//! (`fastctx mcp auth`, the MCP page): the server's authorization server is
//! found, this machine registered as its client where none was given, and
//! the address the user opens made. The browser comes back to a loopback
//! port of this machine; a browser on another device gives back the address
//! it came back to instead. Either way the code is traded here for the
//! credentials, kept in the account's private file on this machine.

use super::store;
use crate::Node;
use fastctx_net::mcp_remote::{http::Client, oauth, tokens};
use fastctx_platform::sync::Mutex;
use fastctx_types::AccountName;
use fastctx_types::access::HubId;
use fastctx_types::mcp_bridge::{AuthState, BridgeMcp, Transport, expand};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

/// How long an authorization begun waits for the browser to come back.
const WAITS: Duration = Duration::from_secs(600);
/// The most a browser's request head may hold.
const HEAD_MOST: usize = 16 * 1024;

type Key = (HubId, AccountName, String);

/// The authorizations begun on this machine and not finished.
#[derive(Default)]
pub(crate) struct Pending {
    begun: Mutex<HashMap<Key, Arc<Begun>>>,
}

struct Begun {
    /// The server as it was when begun, and the address asked.
    bridge: BridgeMcp,
    url: String,
    state: String,
    verifier: String,
    redirect: String,
    found: oauth::Found,
    client: oauth::Registered,
    scope: Option<String>,
    tokens: PathBuf,
    listening: Mutex<Option<tokio::task::AbortHandle>>,
    finished: AtomicBool,
}

/// Begins authorizing `name`: the address the user opens, and where the
/// browser comes back to.
pub(super) async fn begin(
    node: &Arc<Node>,
    hub: &HubId,
    account: &AccountName,
    name: &str,
) -> Result<(String, String), String> {
    let store::Run::Bridge(bridge) = store::get(node, hub, account, name)? else {
        return Err(format!("{name} is not a server this machine bridges"));
    };
    let asked = bridge.oauth.clone().ok_or_else(|| format!("{name} is not authorized with OAuth"))?;
    let url = expand(&bridge.url, |name| std::env::var(name).ok())?;
    let client = Client::new();
    let found = oauth::discover(&client, &url, bridge.transport == Transport::Sse, &[]).await?;
    let path = store::tokens(node, hub, account, name);
    let kept = tokens::read(&path)?;
    // A client this machine registered before keeps its port, so it is not
    // registered again; one given keeps the port it was registered with.
    let earlier = kept.as_ref().filter(|kept| kept.issuer == found.issuer && asked.client_id.is_none());
    let listener = match (asked.callback_port, earlier.and_then(|kept| port_of(&kept.redirect))) {
        (Some(port), _) => bind(port).await?,
        (None, Some(port)) => match bind(port).await {
            Ok(listener) => listener,
            Err(_) => bind(0).await?,
        },
        (None, None) => bind(0).await?,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let registered = match &asked.client_id {
        Some(id) => oauth::Registered::given(id.clone(), asked.client_secret.clone(), &found),
        None => match earlier.filter(|kept| kept.redirect == redirect) {
            Some(kept) => kept.client.clone(),
            None => oauth::register(&client, &found, &redirect).await?,
        },
    };
    let pkce = oauth::pkce();
    let state = oauth::random(16);
    let scope = asked.scope.clone().or_else(|| found.scope.clone());
    let address =
        oauth::authorization_url(&found, &registered.client_id, &redirect, scope.as_deref(), &state, &pkce.challenge);
    let begun = Arc::new(Begun {
        bridge: bridge.clone(),
        url: url.clone(),
        state,
        verifier: pkce.verifier,
        redirect: redirect.clone(),
        found,
        client: registered,
        scope,
        tokens: path,
        listening: Mutex::new(None),
        finished: AtomicBool::new(false),
    });
    let key: Key = (hub.clone(), account.clone(), name.to_string());
    let task = {
        let (node, key, begun) = (node.clone(), key.clone(), begun.clone());
        fastctx_platform::task::spawn(async move { listen(listener, &node, &key, &begun).await })
    };
    *begun.listening.lock() = Some(task.abort_handle());
    let earlier = node.mcp_authorizing.begun.lock().insert(key, begun);
    if let Some(earlier) = earlier
        && let Some(listening) = earlier.listening.lock().take()
    {
        listening.abort();
    }
    Ok((address, redirect))
}

/// Finishes authorizing `name` with the address the browser came back to.
pub(super) async fn finish(
    node: &Arc<Node>,
    hub: &HubId,
    account: &AccountName,
    name: &str,
    address: &str,
) -> Result<(), String> {
    let key: Key = (hub.clone(), account.clone(), name.to_string());
    let begun = node.mcp_authorizing.begun.lock().get(&key).cloned().ok_or_else(|| {
        format!("no authorization of {name} is waiting on this machine: begin one with `fastctx mcp auth {name}`")
    })?;
    let done = complete(node, &key, &begun, address).await;
    // An address of another authorization leaves this one waiting, and its
    // browser may still come back.
    let waiting = node.mcp_authorizing.begun.lock().get(&key).is_some_and(|kept| Arc::ptr_eq(kept, &begun));
    if !waiting && let Some(listening) = begun.listening.lock().take() {
        listening.abort();
    }
    done
}

/// How the server `name`, bridged as `bridge`, stands authorized here.
pub(super) fn state(node: &Node, hub: &HubId, account: &AccountName, name: &str, bridge: &BridgeMcp) -> AuthState {
    if bridge.oauth.is_none() {
        return AuthState::None;
    }
    if node.mcp_authorizing.begun.lock().contains_key(&(hub.clone(), account.clone(), name.to_string())) {
        return AuthState::Authorizing;
    }
    match tokens::read(&store::tokens(node, hub, account, name)) {
        Ok(Some(kept)) if kept.access_token.is_some() || kept.refresh_token.is_some() => AuthState::Authorized,
        _ => AuthState::Needed,
    }
}

/// Trades the code `address` came back with for credentials, and keeps them.
/// An address of another authorization leaves this one waiting; once its own
/// came back, it ends whichever way it goes, shown waiting until then.
async fn complete(node: &Node, key: &Key, begun: &Arc<Begun>, address: &str) -> Result<(), String> {
    let ended = |node: &Node| {
        let mut held = node.mcp_authorizing.begun.lock();
        if held.get(key).is_some_and(|kept| Arc::ptr_eq(kept, begun)) {
            held.remove(key);
        }
    };
    let returned = match oauth::returned(address) {
        Ok(returned) => returned,
        Err(why) => {
            // Its own address saying it was refused ends it.
            if address.contains(&format!("state={}", begun.state)) {
                ended(node);
            }
            return Err(why);
        }
    };
    if returned.state != begun.state {
        return Err("the address came back from another authorization than the one waiting".into());
    }
    // A server that says it names itself coming back names itself as found.
    if begun.found.iss_parameter && returned.iss.as_deref() != Some(begun.found.issuer.as_str()) {
        ended(node);
        return Err("the address came back from another authorization server".into());
    }
    if begun.finished.swap(true, Ordering::SeqCst) {
        return Err("this authorization was finished already".into());
    }
    let done = async {
        let client = Client::new();
        let granted = oauth::exchange(
            &client,
            &begun.found.token_endpoint,
            &begun.client,
            &returned.code,
            &begun.redirect,
            &begun.verifier,
            &begun.found.resource,
        )
        .await?;
        let mut kept = tokens::Kept {
            server: begun.url.clone(),
            issuer: begun.found.issuer.clone(),
            token_endpoint: begun.found.token_endpoint.clone(),
            resource: begun.found.resource.clone(),
            client: begun.client.clone(),
            redirect: begun.redirect.clone(),
            scope: begun.scope.clone(),
            access_token: None,
            refresh_token: None,
            expires_at: None,
            granted_at: None,
        };
        kept.granted(granted);
        let _held = tokens::lock(&begun.tokens).await?;
        // Kept only for the server as it still is here: one changed or taken
        // away meanwhile takes nothing.
        let (hub, account, name) = key;
        match store::get(node, hub, account, name) {
            Ok(store::Run::Bridge(now)) if now.url == begun.bridge.url && now.oauth == begun.bridge.oauth => {}
            _ => return Err("the server changed or was taken away as it was authorized; authorize it again".into()),
        }
        tokens::write(&begun.tokens, &kept)
    }
    .await;
    ended(node);
    done
}

/// Takes the browser coming back on the loopback listener, for as long as
/// the authorization waits.
async fn listen(listener: TcpListener, node: &Node, key: &Key, begun: &Arc<Begun>) {
    let deadline = tokio::time::sleep(WAITS);
    tokio::pin!(deadline);
    loop {
        let accepted = tokio::select! {
            () = &mut deadline => break,
            accepted = listener.accept() => accepted,
        };
        let Ok((mut stream, _)) = accepted else { continue };
        let Some(target) = head(&mut stream).await else { continue };
        let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
        if path != "/callback" {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        }
        let done = complete(node, key, begun, query).await;
        let page = match &done {
            Ok(()) => "<p>授权完成，可以关闭这个页面。</p><p>Authorized. This page may be closed.</p>".to_string(),
            Err(why) => format!("<p>授权没有完成。</p><p>The authorization did not finish: {}</p>", escape(why)),
        };
        let body = format!(
            "<!doctype html><meta charset=\"utf-8\"><title>Fastctx</title><body style=\"font-family:system-ui,sans-serif;padding:3em;line-height:1.6\">{page}</body>"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
        if !node.mcp_authorizing.begun.lock().get(key).is_some_and(|kept| Arc::ptr_eq(kept, begun)) {
            return;
        }
    }
    let mut held = node.mcp_authorizing.begun.lock();
    if held.get(key).is_some_and(|kept| Arc::ptr_eq(kept, begun)) {
        held.remove(key);
    }
}

/// The target of a browser's request: what follows `GET` on its first line.
async fn head(stream: &mut tokio::net::TcpStream) -> Option<String> {
    let mut read = Vec::new();
    let mut buffer = [0; 4096];
    let ended = async {
        loop {
            let n = stream.read(&mut buffer).await.ok()?;
            if n == 0 {
                return None;
            }
            read.extend_from_slice(&buffer[..n]);
            if read.windows(4).any(|window| window == b"\r\n\r\n") || read.len() > HEAD_MOST {
                return Some(());
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), ended).await.ok()??;
    let text = String::from_utf8_lossy(&read);
    let line = text.lines().next()?;
    let mut parts = line.split(' ');
    (parts.next()? == "GET").then_some(())?;
    parts.next().map(str::to_string)
}

async fn bind(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| format!("the loopback port {port} for the browser to come back to: {e}"))
}

fn port_of(redirect: &str) -> Option<u16> {
    let rest = redirect.strip_prefix("http://127.0.0.1:")?;
    rest.split('/').next()?.parse().ok()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
