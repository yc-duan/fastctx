//! Who is logged in to a Codex home, as its files say
//! (`world-agent-logins.md`, 认出是谁): `auth.json` tells how it signs in,
//! and a ChatGPT login's identity token names its account and plan. Only
//! that token's claims are read; no token is kept, logged or sent. Nothing
//! is started and nothing goes over the network.

use std::path::Path;

use base64::Engine as _;
use fastctx_types::agents::Fact;
use fastctx_types::logins::Identity;
use serde_json::Value;

/// A custom catalog or provider can advertise OpenAI model names without
/// using the default subscription, even if it accepts a ChatGPT identity.
pub fn subscription_provider(home: &Path) -> bool {
    super::launch::read_config(home).is_ok_and(|config| {
        let provider = super::provider::Provider::of(home, &config);
        !provider.custom
            && !provider.own_catalog
            && config.get("model_providers").and_then(|v| v.get("openai")).is_none()
            && config.get("openai_base_url").is_none()
            && config
                .get("profile")
                .and_then(|p| p.as_str())
                .and_then(|p| config.get("profiles")?.get(p))
                .and_then(|p| p.get("openai_base_url"))
                .is_none()
    })
}

/// Who is logged in to the Codex home `home`, named as its app-server's
/// `account/read` names it: how (`chatgpt`, `apiKey`, or as `auth.json`
/// writes another way), and for a ChatGPT login the account's email and
/// plan. With no `auth.json` no one is, unless the provider configured
/// needs no OpenAI login, or the sign-in is kept where no file shows it.
pub fn identity(home: &Path) -> Fact<Identity> {
    let config = match super::launch::read_config(home) {
        Ok(config) => config,
        Err(error) => return Fact::failed(error),
    };
    if super::provider::Provider::of(home, &config).external_auth {
        return Fact::known(super::provider::api_identity());
    }
    let path = home.join("auth.json");
    let bytes = match fastctx_platform::disk::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return match config.get("cli_auth_credentials_store").and_then(toml::Value::as_str) {
                Some("keyring" | "auto" | "ephemeral") => {
                    Fact::unavailable("its sign-in is kept in the system's keyring")
                }
                _ => Fact::known(Identity::default()),
            };
        }
        Err(error) => return Fact::failed(format!("reading {}: {error}", path.display())),
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(auth) => Fact::known(of(&auth)),
        Err(error) => Fact::failed(format!("reading {}: {error}", path.display())),
    }
}

/// The identity `auth.json` holds, its way of signing in decided as Codex
/// decides it (`AuthDotJson::resolved_mode`).
fn of(auth: &Value) -> Identity {
    let mode = auth["auth_mode"].as_str().map(str::to_owned).unwrap_or_else(|| {
        // Written before Codex kept how it signs in: a key is an API key
        // login even beside tokens.
        if auth["OPENAI_API_KEY"].is_null() { "chatgpt".into() } else { "apikey".into() }
    });
    if mode.eq_ignore_ascii_case("apikey") {
        let key = auth["OPENAI_API_KEY"].as_str().is_some_and(|key| !key.is_empty());
        return Identity { logged_in: key, method: key.then(|| "apiKey".to_owned()), ..Identity::default() };
    }
    if !mode.starts_with("chatgpt") {
        // A personal access token or a cloud provider's keys: signed in, by
        // no account the file names.
        return Identity { logged_in: true, method: Some(mode), ..Identity::default() };
    }
    if !auth["tokens"].is_object() {
        return Identity::default();
    }
    let claims = auth["tokens"]["id_token"].as_str().and_then(claims);
    let text = |value: &Value| value.as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    let email = claims
        .as_ref()
        .and_then(|claims| text(&claims["email"]).or_else(|| text(&claims["https://api.openai.com/profile"]["email"])));
    let plan = claims.as_ref().and_then(|claims| text(&claims["https://api.openai.com/auth"]["chatgpt_plan_type"]));
    Identity { logged_in: true, method: Some("chatgpt".to_owned()), email, organization: None, plan }
}

/// The claims of a JSON Web Token, its signature unchecked: they only name
/// whom the login was given to.
fn claims(token: &str) -> Option<Value> {
    let mut parts = token.split('.');
    let (Some(_), Some(payload), Some(_), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// A provider with its own authentication is independent of any old
/// OpenAI credentials in this home. Only its digest leaves the reader.
pub fn provider_credential(home: &Path) -> Option<[u8; 32]> {
    super::provider::Provider::read(home).credential()
}

/// An explicitly configured model catalog also invalidates model discovery.
pub fn model_catalog(home: &Path) -> Option<std::path::PathBuf> {
    super::provider::Provider::read(home).catalog
}
