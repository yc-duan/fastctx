//! Only the OpenAI standard text rates are relevant to local Codex
//! subscription budgets. The bundled offline subset was derived from
//! BerriAI/litellm model_prices_and_context_window.json (4b473c820e9b).
use crate::Node;
use fastctx_platform::sync::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

const SOURCE: &str = "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
const FILE: &str = "codex-standard-rates.json";
const DAY: Duration = Duration::from_secs(86400);
type Table = BTreeMap<String, [u32; 3]>;
static BUILTIN: LazyLock<Table> =
    LazyLock::new(|| serde_json::from_str(include_str!("standard.json")).expect("bundled Codex rates"));

#[derive(Default)]
pub(in crate::usage) struct Prices {
    next: Mutex<Option<Instant>>,
    latest: Mutex<Option<Arc<Table>>>,
}
#[derive(Serialize, Deserialize)]
struct Saved {
    checked: i64,
    etag: Option<String>,
    rates: Table,
}

fn valid(name: &str, rates: &[u32; 3]) -> bool {
    (name.starts_with("gpt-") || name.starts_with("o1") || name.starts_with("o3") || name.starts_with("o4"))
        && name.len() <= 96
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b))
        && rates.iter().all(|n| (1..=1_000_000).contains(n))
        && rates[1] <= rates[0]
}

fn parse(bytes: &[u8], prior: &Table) -> Result<Table, String> {
    use serde_json::{Value, value::RawValue};
    let rows: BTreeMap<&str, &RawValue> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut rates = prior.clone();
    let mut seen = 0;
    for (name, row) in rows {
        if !valid(name, &[1; 3]) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(row.get()) else { continue };
        if v["litellm_provider"] != "openai" || !matches!(v["mode"].as_str(), Some("chat" | "responses")) {
            continue;
        }
        let rate = |key: &str| (v[key].as_f64().unwrap_or_default() * 1e9).round() as u32;
        let next = [rate("input_cost_per_token"), rate("cache_read_input_token_cost"), rate("output_cost_per_token")];
        if !valid(name, &next) {
            continue;
        }
        if let Some(old) = prior.get(name) {
            if old.iter().zip(next).any(|(&a, b)| a > 4 * b || b > 4 * a) {
                return Err(format!("unexpected price change for {name}"));
            }
            seen += 1;
        }
        rates.insert(name.to_owned(), next);
    }
    if seen < BUILTIN.len() / 2 || rates.len() > 2048 {
        return Err("incomplete or oversized OpenAI rate table".into());
    }
    Ok(rates)
}

fn load(path: &Path) -> Option<Saved> {
    let data = fastctx_platform::durable_file::read_bounded(path, 512 * 1024).ok()?;
    let mut cached: Saved = serde_json::from_slice(&data).ok()?;
    if cached.rates.len() > 2048 || cached.rates.iter().any(|(name, r)| !valid(name, r)) {
        return None;
    }
    for (name, rates) in BUILTIN.iter() {
        cached.rates.entry(name.clone()).or_insert(*rates);
    }
    Some(cached)
}

impl Prices {
    /// Load a previously accepted table before any resumed session can report.
    pub(in crate::usage) fn restore(world: &Path) -> Self {
        let active = load(&world.join(FILE)).map(|saved| Arc::new(saved.rates));
        Self { latest: Mutex::new(active), ..Self::default() }
    }

    pub(super) fn rates(&self, model: &str, base: &str) -> Option<[u32; 3]> {
        let current = self.latest.lock();
        let table = current.as_deref().unwrap_or(&BUILTIN);
        table.get(model).or_else(|| table.get(base)).copied()
    }

    /// A subscription in use checks at most once a day. No network IO on
    /// the billing path, no account, directory, or selected model in the URL.
    pub(in crate::usage) fn refresh(&self, node: &Arc<Node>) {
        let now = Instant::now();
        let mut next = self.next.lock();
        if next.is_some_and(|when| when > now) {
            return;
        }
        *next = Some(now + DAY);
        drop(next);
        let weak = Arc::downgrade(node);
        let path = node.world.path().join(FILE);
        fastctx_platform::task::spawn(async move {
            let cached = fastctx_platform::task::blocking({
                let path = path.clone();
                move || load(&path)
            })
            .await;
            if let Some(ref cached) = cached {
                let Some(node) = weak.upgrade() else { return };
                *node.usage.prices.latest.lock() = Some(Arc::new(cached.rates.clone()));
                let age = jiff::Timestamp::now().as_second().saturating_sub(cached.checked);
                if (0..86400).contains(&age) {
                    *node.usage.prices.next.lock() = Some(Instant::now() + Duration::from_secs((86400 - age) as u64));
                    return;
                }
            }
            let url = if fastctx_platform::RELEASED {
                SOURCE.to_string()
            } else {
                let Ok(url) = std::env::var("FASTCTX_TEST_CODEX_RATES") else { return };
                if !url.starts_with("http://127.0.0.1:") {
                    return;
                }
                url
            };
            let result = tokio::time::timeout(Duration::from_secs(50), update(&url, cached, &path)).await;
            if let Some(node) = weak.upgrade() {
                let rates = &node.usage.prices;
                match result {
                    Ok(Ok(table)) => *rates.latest.lock() = Some(Arc::new(table)),
                    _ => {
                        *rates.next.lock() = Some(Instant::now() + Duration::from_secs(6 * 3600));
                        node.log.line(format_args!("Codex prices unavailable; keeping the last validated table"));
                    }
                }
            }
        });
    }
}

async fn update(url: &str, prior: Option<Saved>, path: &Path) -> Result<Table, String> {
    let tag = prior.as_ref().and_then(|v| v.etag.as_deref());
    let reply = fastctx_net::web::get_conditional(url, "application/json", 0, tag).await.map_err(|e| e.why)?;
    if reply.url != url {
        return Err("unexpected price source".into());
    }
    let checked = jiff::Timestamp::now().as_second();
    let next = match reply.status {
        304 => Saved { checked, ..prior.ok_or("missing cached prices")? },
        200 => {
            let etag =
                reply.headers.get("etag").and_then(|h| h.to_str().ok()).filter(|s| s.len() < 256).map(str::to_owned);
            let bytes = reply.bytes(16 * 1024 * 1024).await?;
            let rates =
                fastctx_platform::task::blocking(move || parse(&bytes, prior.as_ref().map_or(&*BUILTIN, |c| &c.rates)))
                    .await?;
            Saved { checked, etag, rates }
        }
        _ => return Err("no price update".into()),
    };
    let path = path.to_path_buf();
    fastctx_platform::task::blocking(move || {
        let bytes = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
        fastctx_platform::publish(&path, &bytes, fastctx_platform::Permissions::Private).map_err(|e| e.to_string())?;
        Ok(next.rates)
    })
    .await
}
