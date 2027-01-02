//! A job's output kept on another machine, read from the copy here (plan
//! 3-5, design §28.27): every device that holds the job's conversation holds
//! its output as pieces of the `output` stream, one object each, and its end
//! once it ended. Read from here when the copy has the part whole — its end
//! says nothing of it is missing and the pieces reach its length — or when
//! the machine it ran on is away, as far as the pieces run on unbroken,
//! said to be not whole then. Written out under the world's `passing/` for
//! as long as it is read, and opened there as this machine's file.

use crate::Node;
use crate::attachments::kept_here::Passing;
use fastctx_content::v2::{JobFacts, JobOutput, Kind as _};
use fastctx_types::access::Written;
use fastctx_types::{JobId, ResidentId, run_facts::OutputNoteMatch};
use std::sync::Arc;

/// The bytes of one part of a job's output most read out at a time.
const READ: u32 = 1 << 20;

pub(super) struct Copy {
    pub file: Passing,
    pub whole: bool,
    pub notes: Vec<OutputNoteMatch>,
}

// The path is only an index hint. Ownership, job and path are checked
// against the actual retained record below.
fn conversation(path: &str) -> Option<ResidentId> {
    let mut parts = path.rsplit(['/', '\\']);
    parts.next()?;
    if parts.next()? != "out" {
        return None;
    }
    let dir = parts.next()?;
    if parts.next()? != "conversations" {
        return None;
    }
    dir.split('_').next()?.parse().ok()
}

pub(super) async fn output(
    node: &Arc<Node>,
    written: &Written,
    job: &JobId,
    path: &str,
    serving: Option<ResidentId>,
) -> Option<Copy> {
    read(node, written, job, path, serving, None).await
}

/// A historical image must come from this exact call, not another output
/// with a similar name. It may only replay a bounded, complete local copy.
pub(crate) async fn capture(
    node: &Arc<Node>,
    machine: &fastctx_types::MachineName,
    job: &JobId,
    resident: ResidentId,
    call: String,
    turn: String,
    max: u64,
) -> Option<Passing> {
    let copy = read(node, &machine.into(), job, "", Some(resident), Some(Capture { call, turn, max })).await?;
    copy.whole.then_some(copy.file)
}

struct Capture {
    call: String,
    turn: String,
    max: u64,
}

async fn read(
    node: &Arc<Node>,
    written: &Written,
    job: &JobId,
    path: &str,
    serving: Option<ResidentId>,
    capture: Option<Capture>,
) -> Option<Copy> {
    let library = node.assets.as_ref()?.library.clone();
    let machine = written.name.clone();
    let away = crate::timeline::copy::away(node, &machine);
    let hub = match &written.hub {
        Some(hub) => Some(crate::timeline::copy::hub_id_of(node, hub)?),
        None => None,
    };
    let asking = node.clone();
    let (job, path) = (job.clone(), path.to_string());
    let folder = node.world.path().join("passing");
    fastctx_platform::task::blocking(move || -> Option<Copy> {
        // The one scope read here that holds the job: two that do say
        // nothing of which (as the record's own copy does, §28.34). Its
        // conversation's, or the records of the account it ran for (§28.58).
        let scope = match &serving {
            Some(resident) => Some(crate::timeline::scope_of(&asking, resident).ok()??.1),
            None => None,
        };
        let id = serving.or_else(|| conversation(&path));
        let held: Vec<_> = crate::timeline::copy::job_facts(&asking, &job, id.as_ref(), scope.as_deref())
            .into_iter()
            .filter(|(scope, _, _, _)| hub.as_ref().is_none_or(|hub| scope.hub.as_deref() == Some(hub.as_str())))
            .filter(|(scope, _, _, entry)| {
                let Ok(record) = serde_json::from_slice::<serde_json::Value>(&entry.body) else { return false };
                let Some(name) = record["machine"].as_str() else { return false };
                let same = name == machine.as_str()
                    || asking.links().iter().any(|link| {
                        scope.hub.as_deref() == Some(link.hub().as_str())
                            && name.parse().is_ok_and(|recorded| link.view().same(&recorded, &machine))
                    });
                if let Some(wanted) = &capture {
                    return same
                        && record["id"].as_str() == Some(job.as_str())
                        && record["call_id"].as_str() == Some(&wanted.call)
                        && record["turn"].as_str() == Some(&wanted.turn)
                        && record["owner"]["resident"].as_str() == id.as_ref().map(ResidentId::as_str)
                        && record["owner"]["machine"].as_str().and_then(|s| s.parse().ok()).is_some_and(|machine| {
                            id.as_ref().is_some_and(|resident| {
                                crate::relocation::here(
                                    &asking,
                                    &fastctx_types::Address { machine, resident: resident.clone() },
                                )
                            })
                        });
                }
                same && (record["output"].as_str() == Some(&path) || record["stderr"].as_str() == Some(&path))
            })
            .collect();
        let [(scope, facts, named, entry)] = held.try_into().ok()?;
        let output = format!("{}{}", JobOutput::STREAM, facts.strip_prefix(JobFacts::STREAM).unwrap_or_default());
        // Taken only once read: asked for now where it is not here.
        if capture.is_none() && !crate::assets::lazy::held(&asking, &scope, &output) {
            return None;
        }
        let holding = scope.holding;
        let scope = scope.key;
        let record: serde_json::Value = serde_json::from_slice(&entry.body).ok()?;
        let part =
            if capture.is_some() || record.get("output").and_then(serde_json::Value::as_str) == Some(path.as_str()) {
                "output"
            } else if record.get("stderr").and_then(serde_json::Value::as_str) == Some(path.as_str()) {
                "stderr"
            } else {
                return None;
            };
        let end: Option<serde_json::Value> = library
            .item(&scope, &output, format!("{named}/end").as_bytes())
            .ok()?
            .and_then(|end| serde_json::from_slice(&end.body).ok());
        let length = end.as_ref().and_then(|end| {
            let lost = end
                .get("missing")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|missing| missing.iter().any(|lost| lost.as_str() == Some(part)));
            let bytes = end.get(part)?.as_u64()?;
            // An executor that ran out of space may have closed a shorter
            // log. All of that retained prefix is immutable, just as when
            // reading it directly. A missing archive block is different.
            let loss = if part == "output" { "output_lost" } else { "stderr_lost" };
            let retained = record.get(loss).and_then(|loss| loss["kept_bytes"].as_u64());
            (!lost || capture.is_none() && retained == Some(bytes)).then_some(bytes)
        });
        if let Some(wanted) = &capture
            && length? > wanted.max
        {
            return None;
        }
        if length.is_none() && !away {
            return None;
        }
        fastctx_platform::disk::create_dir_all(&folder).ok()?;
        let path = folder.join(format!(
            "output-{}-{part}-{}",
            job,
            std::process::id() as u64 ^ jiff::Timestamp::now().as_nanosecond() as u64
        ));
        let passing = Passing::new(path.clone());
        let mut out = fastctx_platform::disk::create(&path).ok()?;
        let prefix = format!("{named}/{part}/");
        let mut after = Some((prefix.clone().into_bytes(), Vec::new()));
        let mut at = 0u64;
        'pieces: loop {
            let page = library.page(&scope, &output, after.clone(), 500).ok()?;
            let Some(last) = page.last() else { break };
            after = Some((last.order.clone(), last.item.clone()));
            let full = page.len() == 500;
            for piece in page {
                if !piece.item.starts_with(prefix.as_bytes()) {
                    break 'pieces;
                }
                let body: serde_json::Value = serde_json::from_slice(&piece.body).ok()?;
                let (offset, size) = (body.get("offset")?.as_u64()?, body.get("length")?.as_u64()?);
                let [object] = piece.objects.as_slice() else { return None };
                // A piece past a gap: what runs on unbroken is all there is.
                if capture.is_some() && (size == 0 || at.checked_add(size)? > length?) {
                    return None;
                }
                if offset != at || object.size != size || library.size(&object.hash).ok()? != Some(size) {
                    break 'pieces;
                }
                let mut read = 0u64;
                while read < size {
                    let bytes = library.read(&object.hash, read, READ).ok()?;
                    if bytes.is_empty() {
                        return None;
                    }
                    std::io::Write::write_all(&mut out, &bytes).ok()?;
                    read += bytes.len() as u64;
                }
                at += size;
            }
            if !full {
                break;
            }
        }
        // Said whole, it is read from here only when it is; nothing of it
        // here, and not ended, is no answer.
        let whole = length.is_some_and(|length| at == length);
        if (!whole && !away) || (at == 0 && length.is_none()) {
            return None;
        }
        if library.holding(&scope).ok()? != Some(holding) {
            return None;
        }
        let notes = if capture.is_none()
            && part == "output"
            && let Some(owner) = record
                .get("owner")
                .and_then(|value| serde_json::from_value::<fastctx_types::Address>(value.clone()).ok())
            && crate::relocation::here(&asking, &owner)
            && let Some(call) = record["call_id"].as_str()
            && let Some(executor) = record["machine"].as_str().and_then(|name| name.parse().ok())
            && crate::timeline::scope_of(&asking, &owner.resident).ok().flatten().is_some_and(|(_, name)| name == scope)
        {
            crate::run_facts::storage::archived_notes(
                &asking.world.conversation(&owner.resident),
                call,
                &executor,
                &job,
            )
            .ok()?
        } else {
            Vec::new()
        };
        Some(Copy { file: passing, whole, notes })
    })
    .await
}
