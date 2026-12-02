//! Machines renamed while they hold direct links (`net-wire-and-liveness`,
//! 改名后旧直连一直拒绝): on a real hub and real nodes, beta takes direct
//! connections and alpha and gamma link with it. Beta is renamed through the
//! hub, then alpha renames itself. After each, the link comes back under the
//! new names, calls each way between the two are answered, no direct call is
//! refused for the name on its envelope, and gamma's link with beta stays as
//! it was while alpha renames. A phone's upload to a conversation of beta,
//! by the name beta had, is taken. Given an earlier release
//! (`FASTCTX_DRILL_EARLIER`), all three nodes run it, and what is held is
//! that the refusal the fix is for comes about, as the receiving end logs it:
//! the drill catches it. Whether a call went over the direct link or through
//! the hub is not seen from outside; that the earlier release refuses calls
//! for their name over the same steps shows they go over the direct link.
//! With `FASTCTX_DRILL_MIXED` besides, beta alone runs the earlier release,
//! as a machine renamed after it took this one meets one that has not: what
//! alpha asks once renamed is answered, but for at most the first, refused
//! while beta holds alpha to its former name, after which alpha lets that
//! link go and asks through the hub. Whether beta held it so is told, not
//! held to: beta may learn the new name before alpha asks.
use super::*;
use fastctx_types::access::Written;
use fastctx_types::attachments::{UploadFile, UploadTarget};
use fastctx_types::{Call, Reply};
use sha2::{Digest, Sha256};

/// What the receiving end logs as it refuses a call for the name on its
/// envelope (`fastctx-net`, `link/answering.rs`).
const REFUSED: &str = "refused a direct call";

async fn call(root: &Path, call: Call) -> Result<Reply> {
    let mut client =
        fastctx_client::Client::connect(&WorldDir::under(root), Peer::Command { resident: None, session: None })
            .await?;
    Ok(client.call(call).await?)
}

/// `root`'s direct links as it holds them now: each peer's name, whether it
/// is up, and since when.
async fn links(root: &Path) -> Vec<(String, bool, String)> {
    let Ok(reply) = call(root, Call::Accounts).await else { return Vec::new() };
    let value = serde_json::to_value(reply).unwrap_or(Value::Null);
    let mut found = Vec::new();
    for hub in value["hubs"].as_array().into_iter().flatten() {
        for link in hub["links"].as_array().into_iter().flatten() {
            found.push((
                link["peer"].as_str().unwrap_or_default().to_string(),
                link["up"].as_bool().unwrap_or(false),
                link["since"].as_str().unwrap_or_default().to_string(),
            ));
        }
    }
    found
}

/// Until `root` holds a direct link with `peer` that is up: when it came up.
async fn linked(root: &Path, peer: &str) -> Option<String> {
    for _ in 0..360 {
        if let Some((_, _, since)) = links(root).await.into_iter().find(|(name, up, _)| name == peer && *up) {
            return Some(since);
        }
        pause().await;
    }
    None
}

/// Whether `root` asked `machine` for its logins and was answered.
async fn answered(root: &Path, machine: &str) -> (bool, String) {
    let asked = Call::AgentLogins { machine: Some(Written::parse(machine).expect("a machine name")), at_once: true };
    match call(root, asked).await {
        Ok(reply) => {
            let said = serde_json::to_string(&reply).unwrap_or_default();
            (said.contains("\"kind\":\"answered\"") && !said.contains("no_answer"), said.chars().take(400).collect())
        }
        Err(error) => (false, error.to_string()),
    }
}

/// How many of `count` asks of `machine` from `root` were answered, a
/// second apart; what the last that was not said.
async fn answers(root: &Path, machine: &str, count: usize) -> (usize, String) {
    let (mut yes, mut last) = (0, String::new());
    for _ in 0..count {
        let (ok, said) = answered(root, machine).await;
        if ok {
            yes += 1;
        } else {
            last = said;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    (yes, last)
}

/// How long until `root` is first answered by `machine`, at most `within`:
/// a machine renamed is ended by the hub and comes back under its new name,
/// offline to the others for as long as that takes (`Refusal::Renamed`).
async fn settled(root: &Path, machine: &str, within: Duration) -> Option<Duration> {
    let start = std::time::Instant::now();
    while start.elapsed() < within {
        if answered(root, machine).await.0 {
            return Some(start.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    None
}

/// How many direct calls `root`'s node refused for their envelope's name in
/// its log past `from` bytes; in all of it where it is shorter now.
fn refused_since(root: &Path, from: usize) -> usize {
    let log = std::fs::read(root.join("world/node.log")).unwrap_or_default();
    let tail = log.get(from..).unwrap_or(&log[..]);
    tail.windows(REFUSED.len()).filter(|window| *window == REFUSED.as_bytes()).count()
}

fn log_length(root: &Path) -> usize {
    std::fs::metadata(root.join("world/node.log")).map(|metadata| metadata.len() as usize).unwrap_or(0)
}

#[allow(clippy::too_many_lines)]
pub(super) async fn run(base: &Path) -> Result<()> {
    let earlier = std::env::var_os("FASTCTX_DRILL_EARLIER").map(PathBuf::from);
    let mixed = earlier.is_some() && std::env::var_os("FASTCTX_DRILL_MIXED").is_some();
    let free = || -> Result<SocketAddr> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        Ok(listener.local_addr()?)
    };
    let listen = free()?;
    fastctx_hub::init(
        &base.join("hub"),
        fastctx_hub::New {
            name: "lab".parse()?,
            public: vec![listen],
            listen,
            admin: name("owner"),
            password: PASS.into(),
        },
    )?;
    let mut hub = serve(base)?;
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(listen).await.is_ok() {
            break;
        }
        pause().await;
    }
    let (owner_device, wo) = device(base, "owner-phone", "owner", listen).await?;
    let mut nodes = Vec::new();
    let mut roots = Vec::new();
    for label in ["alpha", "beta", "gamma"] {
        let given = if mixed && label != "beta" { None } else { earlier.as_deref() };
        let (root, child) = node_with(base, label, "owner", listen, given, true).await?;
        roots.push(root);
        nodes.push(child);
    }
    let (alpha, beta, gamma) = (roots[0].clone(), roots[1].clone(), roots[2].clone());
    let direct = free()?;
    let allowed =
        wo.account(None, name("owner"), AccountChange::Direct { machine: machine("beta"), at: vec![direct] }).await;
    record("beta takes direct connections", allowed.is_ok(), json!({ "at": direct, "said": format!("{allowed:?}") }));
    let alpha_since = linked(&alpha, "beta").await;
    record("alpha links with beta directly", alpha_since.is_some(), json!(links(&alpha).await));
    let gamma_since = linked(&gamma, "beta").await;
    record("gamma links with beta directly", gamma_since.is_some(), json!(links(&gamma).await));
    let (yes, last) = answers(&alpha, "beta", 3).await;
    record("alpha's asks of beta are answered before any rename", yes == 3, json!({ "answered": yes, "last": last }));
    // A conversation of beta, opened while beta has its first name.
    let agent: AgentName = "codex".parse()?;
    let home = super::risk_seal::login_on(&wo, base, "beta").await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let opened = wo
        .open_with(agent, None, Some("beta".parse()?), "RENAME_OPEN".into(), Default::default(), choices)
        .await
        .context("opening a conversation on beta")?;
    let resident = opened.to.resident.clone();
    anyhow::ensure!(idle_after(&beta, resident.as_str(), None).await, "the conversation on beta did not settle");

    // Beta is renamed through the hub: the listening end.
    let marks = [log_length(&alpha), log_length(&beta)];
    let renamed =
        wo.account(None, name("owner"), AccountChange::Rename { machine: machine("beta"), to: machine("beta2") }).await;
    record("beta is renamed beta2 through the hub", renamed.is_ok(), json!(format!("{renamed:?}")));
    let relinked = linked(&alpha, "beta2").await;
    // Back under its new name first: the asks after that are each answered.
    let back_in = settled(&alpha, "beta2", Duration::from_secs(20)).await;
    let (out, last_out) = answers(&alpha, "beta2", 5).await;
    let (back, last_back) = answers(&beta, "alpha", 3).await;
    let refused_first = refused_since(&alpha, marks[0]) + refused_since(&beta, marks[1]);
    let gamma_before = linked(&gamma, "beta2").await;
    if earlier.is_none() {
        record("alpha links with beta2 directly", relinked.is_some(), json!(links(&alpha).await));
        record(
            "beta2 answers alpha within seconds of its rename",
            back_in.is_some(),
            json!({ "seconds": back_in.map(|took| took.as_secs_f64()) }),
        );
        record("alpha's asks of beta2 are answered", out == 5, json!({ "answered": out, "last": last_out }));
        record("beta2's asks of alpha are answered", back == 3, json!({ "answered": back, "last": last_back }));
        record(
            "no direct call is refused for its name once beta is renamed",
            refused_first == 0,
            json!({ "refused": refused_first }),
        );
        record("gamma links with beta2 directly", gamma_before.is_some(), json!(links(&gamma).await));
    } else {
        println!(
            "OBSERVED beta renamed, the release before: {}",
            json!({ "relinked": relinked, "answered": [out, back], "refused": refused_first, "last": [last_out, last_back] })
        );
    }
    // From here on what is refused counts with alpha's rename, the upload's
    // window among it.
    let marks = [log_length(&alpha), log_length(&beta)];
    // A phone still naming beta as it was, as a page opened before does.
    let data = b"RENAME_ATTACHMENT\n";
    let uploaded = wo
        .upload(
            UploadTarget::Resident { resident: resident.clone() },
            Some("beta".parse()?),
            UploadFile {
                name: "renamed.txt".into(),
                media_type: "text/plain".into(),
                size: data.len() as u64,
                sha256: format!("{:x}", Sha256::digest(data)),
            },
            data.as_slice(),
        )
        .await;
    let taken = uploaded.as_ref().is_ok_and(|receipt| std::fs::read(&receipt.path).is_ok_and(|read| read == data));
    if earlier.is_none() {
        record("a phone's upload by beta's former name is taken on beta2", taken, json!(format!("{uploaded:?}")));
    } else {
        println!("OBSERVED a phone's upload by beta's former name, the release before: {}", json!({ "taken": taken }));
    }

    // Alpha renames itself: the dialing end, whose calls carry its name.
    let renamed = call(&alpha, Call::RenameHere { to: machine("alpha2") }).await;
    record("alpha renames itself alpha2", renamed.is_ok(), json!(format!("{renamed:?}")));
    tokio::time::sleep(Duration::from_secs(5)).await;
    let relinked = linked(&alpha, "beta2").await;
    let (yes_out, last_out) = answers(&alpha, "beta2", 5).await;
    let (yes_in, last_in) = answers(&beta, "alpha2", 3).await;
    let refused = refused_since(&alpha, marks[0]) + refused_since(&beta, marks[1]);
    if mixed {
        // Beta, of the release before, may hold alpha to its former name for
        // a while: the ask it refuses fails, alpha lets that link go and asks
        // through the hub.
        record(
            "alpha2's asks of beta2 of the release before are answered, at most the first refused",
            refused <= 1 && yes_out + refused >= 5,
            json!({ "answered": yes_out, "last": last_out, "refused": refused }),
        );
        record("beta2's asks of alpha2 are answered", yes_in == 3, json!({ "answered": yes_in, "last": last_in }));
    } else if earlier.is_some() {
        // The release before keeps a link to the name it was made under:
        // what is asked on it under the new name is refused, as on 216 in
        // production, which the receiving end logs.
        record(
            "the release before refuses calls on the link of a former name",
            refused + refused_first > 0,
            json!({ "refused": [refused_first, refused], "answered": yes_out, "last": last_out }),
        );
    } else {
        record("alpha2 links with beta2 directly", relinked.is_some(), json!(links(&alpha).await));
        let taken = linked(&beta, "alpha2").await;
        record("beta2 holds its link with alpha under alpha2", taken.is_some(), json!(links(&beta).await));
        record("alpha2's asks of beta2 are answered", yes_out == 5, json!({ "answered": yes_out, "last": last_out }));
        record("beta2's asks of alpha2 are answered", yes_in == 3, json!({ "answered": yes_in, "last": last_in }));
        record(
            "no direct call is refused for its name once alpha is renamed",
            refused == 0,
            json!({ "refused": refused }),
        );
        let gamma_after =
            links(&gamma).await.into_iter().find(|(peer, up, _)| peer == "beta2" && *up).map(|(_, _, since)| since);
        record(
            "gamma's link with beta2 stays as it was while alpha renames",
            gamma_after.is_some() && gamma_after == gamma_before,
            json!({ "before": gamma_before, "after": gamma_after }),
        );
    }

    owner_device.disconnect();
    for node in &mut nodes {
        let _ = node.kill();
        let _ = node.wait();
    }
    let _ = hub.kill();
    let _ = hub.wait();
    let failed = FAILED.load(std::sync::atomic::Ordering::Relaxed);
    anyhow::ensure!(failed == 0, "{failed} checks of the renames failed");
    println!("PASS every check of the renames, {}", PASSED.load(std::sync::atomic::Ordering::Relaxed));
    Ok(())
}
