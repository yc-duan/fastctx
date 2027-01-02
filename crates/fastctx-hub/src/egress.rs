//! What the hub writes to each member, counted by kind: on its control
//! connection as each frame is encoded (`control::encoding`), on its asset
//! lines as each message goes (`assets::line`), and of what the hub relays
//! between two machines, to each as it goes and by what the transfer was
//! allowed for (`data`); and the queues it let go untaken (`dropped/…`).
//! Where the hub's line goes. An answer is named by what was asked where
//! the answer says it (`told/owned_records/replicas`,
//! `told/account_records/listed/goal-text`), and counted once whole besides
//! its frames, so that how often something is asked reads apart from how
//! large it is. The hub's health names the member and kind pairs, and the
//! members, that took the most since the hub started and since its health
//! was last written, and each kind's total, so it stays small however
//! large the network.

use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::sync::LazyLock;

use fastctx_net::wire::{Down, Told};
use fastctx_types::MachineName;
use fastctx_types::access::Purpose;
use fastctx_types::assets::{Push, Reply};
use fastctx_types::{account_records, owned_records, skill_files};
use serde_json::json;

/// How many member and kind pairs each list of the health names.
const NAMED: usize = 12;

/// How many kinds named with a record kind the hub keeps apart; past it,
/// the rest of each family share its `other`.
const LABELS: usize = 256;

/// The frames and bytes the hub wrote, by member and kind.
#[derive(Default)]
pub(crate) struct Egress {
    counts: Mutex<Counts>,
}

#[derive(Default)]
struct Counts {
    sent: HashMap<(MachineName, &'static str), Tally>,
    /// `sent` as the health last read it.
    read: HashMap<(MachineName, &'static str), Tally>,
}

#[derive(Clone, Copy, Default)]
struct Tally {
    frames: u64,
    bytes: u64,
    /// Messages written whole: a frame of its own, or the last part of one
    /// sent in parts.
    answers: u64,
}

impl Egress {
    /// `member` was written these frames: each one's kind and bytes, and
    /// whether a message ended with it.
    pub(crate) fn wrote(&self, member: &MachineName, written: &[(&'static str, usize, bool)]) {
        if written.is_empty() {
            return;
        }
        let mut counts = self.counts.lock();
        for (kind, bytes, whole) in written {
            let tally = counts.sent.entry((member.clone(), *kind)).or_default();
            tally.frames += 1;
            tally.bytes += *bytes as u64;
            tally.answers += u64::from(*whole);
        }
    }

    /// `member` was written `frames` messages of `kind`, `bytes` in all.
    pub(crate) fn added(&self, member: &MachineName, kind: &'static str, frames: u64, bytes: u64) {
        if frames == 0 && bytes == 0 {
            return;
        }
        let mut counts = self.counts.lock();
        let tally = counts.sent.entry((member.clone(), kind)).or_default();
        tally.frames += frames;
        tally.bytes += bytes;
    }

    /// The member and kind pairs that took the most, since the hub started
    /// and since the last look, and each kind's total.
    pub(crate) fn snapshot(&self) -> serde_json::Value {
        let mut counts = self.counts.lock();
        let mut kinds: HashMap<&'static str, Tally> = HashMap::new();
        let mut members: HashMap<&str, (Tally, Tally)> = HashMap::new();
        let mut most = Vec::with_capacity(counts.sent.len());
        let mut lately = Vec::new();
        for ((member, kind), tally) in &counts.sent {
            let total = kinds.entry(kind).or_default();
            total.frames += tally.frames;
            total.bytes += tally.bytes;
            total.answers += tally.answers;
            most.push((tally.bytes, tally.frames, member.as_str(), *kind));
            let before = counts.read.get(&(member.clone(), *kind)).copied().unwrap_or_default();
            let (all, since) = members.entry(member.as_str()).or_default();
            all.frames += tally.frames;
            all.bytes += tally.bytes;
            if tally.bytes > before.bytes {
                lately.push((tally.bytes - before.bytes, tally.frames - before.frames, member.as_str(), *kind));
                since.frames += tally.frames - before.frames;
                since.bytes += tally.bytes - before.bytes;
            }
        }
        // Each member's own, all kinds together.
        let by_member = |pick: fn(&(Tally, Tally)) -> Tally| {
            let mut rows: Vec<(&str, Tally)> = members
                .iter()
                .map(|(member, tallies)| (*member, pick(tallies)))
                .filter(|(_, tally)| tally.bytes > 0)
                .collect();
            rows.sort_unstable_by(|a, b| b.1.bytes.cmp(&a.1.bytes));
            rows.truncate(NAMED);
            rows.into_iter()
                .map(|(member, tally)| json!({ "member": member, "bytes": tally.bytes, "frames": tally.frames }))
                .collect::<Vec<_>>()
        };
        let (members_most, members_lately) = (by_member(|tallies| tallies.0), by_member(|tallies| tallies.1));
        let named = |mut rows: Vec<(u64, u64, &str, &'static str)>| {
            rows.sort_unstable_by(|a, b| b.0.cmp(&a.0));
            rows.truncate(NAMED);
            rows.into_iter()
                .map(|(bytes, frames, member, kind)| json!({ "member": member, "kind": kind, "bytes": bytes, "frames": frames }))
                .collect::<Vec<_>>()
        };
        let (most, lately) = (named(most), named(lately));
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_unstable_by(|a, b| b.1.bytes.cmp(&a.1.bytes));
        let kinds: Vec<_> = kinds
            .into_iter()
            .map(|(kind, tally)| {
                json!({ "kind": kind, "bytes": tally.bytes, "frames": tally.frames, "answers": tally.answers })
            })
            .collect();
        counts.read = counts.sent.clone();
        json!({ "most": most, "lately": lately, "kinds": kinds, "members": members_most, "members_lately": members_lately })
    }
}

/// The health counter for a frame. Reply parts carry their original
/// counter from the time the reply was encoded.
pub(crate) fn kind(frame: &Down) -> &'static str {
    match frame {
        Down::Welcome { .. } => "welcome",
        Down::LoginResponse { .. } => "login",
        Down::TokenInfo { .. } => "token",
        Down::RegisterResponse { .. } => "register",
        Down::LoggedIn { .. } => "logged_in",
        Down::Registered => "registered",
        Down::Paired => "paired",
        Down::Refused { .. } => "refused",
        Down::Pong { .. } => "pong",
        Down::Ack { .. } => "ack",
        Down::Deliver { .. } => "letter",
        Down::Incoming { .. } => "relayed_call",
        Down::Status { .. } => "call_status",
        Down::Answered { .. } => "relayed_answer",
        Down::Told { answer, .. } => told(answer),
        Down::DirectoryChanged => "directory_changed",
        Down::Ready => "ready",
        Down::ReplicasChanged => "replicas_changed",
        Down::HistoryChanged { .. } => "history_changed",
        Down::LedgerChanged { .. } => "ledger_changed",
        Down::Assets { push } => match push {
            Push::Moved { .. } => "assets/moved",
            Push::Checkpointed { .. } => "assets/checkpointed",
            Push::Fact { .. } => "assets/fact",
            Push::Revoked { .. } => "assets/revoked",
        },
        Down::AccountRecordChanged { .. } => "account_record_changed",
        Down::Afoot { .. } => "afoot",
        Down::Forget { .. } => "forget",
        Down::ForgetAccount { .. } => "forget_account",
        Down::Purge { .. } => "purge",
        Down::Versions { .. } | Down::VersionPart { .. } => "versions",
        Down::Fetch { .. } | Down::FetchCancelled { .. } => "fetch",
        Down::PackageProgress { .. } => "package_progress",
        Down::Cancelled { .. } => "cancelled",
        Down::Presence { .. } => "presence",
        Down::Numbers { .. } => "numbers",
        Down::Part { .. } => "part",
        Down::View { .. } => "view",
    }
}

/// What an answer is, as the hub's health names it.
pub(crate) fn told(answer: &Result<Told, String>) -> &'static str {
    let Ok(told) = answer else { return "told/error" };
    match told {
        Told::Assets { reply } => assets(reply),
        Told::SkillFiles { reply } => skills(reply),
        Told::PlanCopies { .. } => "told/plan_copies",
        Told::OwnedRecords { response } => owned(response),
        Told::AccountRecords { response } => records("told/account_records", response),
        Told::HistorySubmitted { .. } => "told/history_submitted",
        Told::HistoryCatalog { .. } => "told/history_catalog",
        Told::HistoryDocument { .. } => "told/history_document",
        Told::ProjectIndex { .. } => "told/project_index",
        Told::MemoryDocument { .. } => "told/memory_document",
        Told::NetworkUpdates { .. } => "told/network_updates",
        Told::MachineLog { .. } => "told/machine_log",
        Told::CollabWritten { .. } => "told/collab_written",
        Told::ProfileWritten { .. } => "told/profile_written",
        Told::KernelRelease { .. } => "told/kernel_release",
        Told::Directory { .. } => "told/directory",
        Told::Done => "told/done",
        Told::Accepted => "told/accepted",
        Told::Package { .. } => "told/package",
        Told::Token { .. } => "told/token",
        Told::RegisterResponse { .. } => "told/register",
        Told::Written { .. } => "told/written",
        Told::Towns { .. } => "told/towns",
        Told::LedgerProjection { .. } => "told/ledger_projection",
        Told::Entries { .. } => "told/entries",
        Told::HubMove { .. } => "told/hub_move",
        Told::HubIdentity { .. } => "told/hub_identity",
        Told::InheritedAt { .. } => "told/inherited_at",
    }
}

/// What the hub relays for a transfer allowed for `purpose`, as its health
/// names it: background sync apart (`crate::data::pace`).
pub(crate) fn relayed(purpose: Option<Purpose>, background: bool) -> &'static str {
    if background {
        return "data/relay/background";
    }
    match purpose {
        Some(Purpose::Hands) => "data/relay/hands",
        Some(Purpose::Agents) => "data/relay/agents",
        Some(Purpose::Look) => "data/relay/look",
        Some(Purpose::Words) => "data/relay/words",
        Some(Purpose::Echo) => "data/relay/echo",
        None => "data/relay",
    }
}

/// What an answer about a skill's files is.
fn skills(reply: &skill_files::Reply) -> &'static str {
    match reply {
        skill_files::Reply::Limits { .. } => "told/skill_files/limits",
        skill_files::Reply::Listed { .. } => "told/skill_files/listed",
        skill_files::Reply::Read { .. } => "told/skill_files/read",
        skill_files::Reply::File { .. } => "told/skill_files/file",
        skill_files::Reply::Written { .. } => "told/skill_files/written",
        skill_files::Reply::Conflict { .. } => "told/skill_files/conflict",
        skill_files::Reply::Trees { .. } => "told/skill_files/trees",
        skill_files::Reply::Tree { .. } => "told/skill_files/tree",
        skill_files::Reply::Committed { .. } => "told/skill_files/committed",
        skill_files::Reply::Behind { .. } => "told/skill_files/behind",
        skill_files::Reply::Log { .. } => "told/skill_files/log",
        skill_files::Reply::Sources { .. } => "told/skill_files/sources",
    }
}

/// What an answer about a conversation's records is.
fn owned(response: &owned_records::Response) -> &'static str {
    use owned_records::Response;
    match response {
        Response::PlanHead { .. } => "told/owned_records/plan_head",
        Response::Authorization { .. } => "told/owned_records/authorization",
        Response::Sentinels { .. } => "told/owned_records/sentinels",
        Response::Deleted => "told/owned_records/deleted",
        Response::DeletionPrepared => "told/owned_records/deletion_prepared",
        Response::Conversations { .. } => "told/owned_records/conversations",
        Response::Replicas { .. } => "told/owned_records/replicas",
        Response::Submitted { .. } => "told/owned_records/submitted",
        Response::Conversation { .. } => "told/owned_records/conversation",
        Response::Record { response } => records("told/owned_records/record", response),
        Response::Revision { .. } => "told/owned_records/revision",
        Response::Versions { .. } => "told/owned_records/versions",
        Response::Catalog { .. } => "told/owned_records/catalog",
        Response::Unregistered => "told/owned_records/unregistered",
    }
}

/// What an answer about an account's records is, under `base`: what was
/// done, and the kind of record where the answer names it.
fn records(base: &'static str, response: &account_records::Response) -> &'static str {
    use account_records::Response;
    let (done, kind) = match response {
        Response::Read { record } => ("read", record.as_ref().map(|record| record.metadata.kind.as_str())),
        Response::BriefPage { .. } => ("plan_cards", Some(fastctx_types::background::BRIEF)),
        Response::MemoryIntake { .. } => ("intake", Some(fastctx_types::memories::KIND)),
        Response::FilePage { .. } => ("page", Some(fastctx_types::storage::FILE_KIND)),
        Response::Released => ("released", Some(fastctx_types::storage::FILE_KIND)),
        Response::Listed { entries } => ("listed", entries.first().map(|entry| entry.kind.as_str())),
        Response::Written { metadata } => ("written", Some(metadata.kind.as_str())),
        Response::Conflict { current } => ("conflict", current.as_ref().map(|current| current.kind.as_str())),
    };
    labeled(base, done, kind.unwrap_or("none"))
}

/// `base/done/kind`, made once and kept: record kinds are few, and past
/// `LABELS` of them the rest share `base/done/other`.
fn labeled(base: &'static str, done: &'static str, kind: &str) -> &'static str {
    type Labels = HashMap<(&'static str, &'static str), HashMap<String, &'static str>>;
    static MADE: LazyLock<Mutex<(Labels, usize)>> = LazyLock::new(Default::default);
    let mut made = MADE.lock();
    let (labels, count) = &mut *made;
    let family = labels.entry((base, done)).or_default();
    if let Some(label) = family.get(kind) {
        return label;
    }
    let kind = if *count < LABELS { kind } else { "other" };
    if let Some(label) = family.get(kind) {
        return label;
    }
    let label: &'static str = Box::leak(format!("{base}/{done}/{kind}").into_boxed_str());
    family.insert(kind.to_string(), label);
    *count += 1;
    label
}

/// What an answer about assets is.
fn assets(reply: &Reply) -> &'static str {
    match reply {
        Reply::Ready { .. } => "told/assets/ready",
        Reply::Sealed { .. } => "told/assets/sealed",
        Reply::HandedBack { .. } => "told/assets/handed_back",
        Reply::Revoked { .. } => "told/assets/revoked",
        Reply::Cleared { .. } => "told/assets/cleared",
        Reply::Refused { .. } => "told/assets/refused",
        Reply::Received { .. } | Reply::ReceivedMany { .. } => "told/assets/received",
        Reply::Word { .. } => "told/assets/word",
        Reply::Standing { .. } => "told/assets/standing",
        Reply::Frames { .. } => "told/assets/frames",
        Reply::Staged { .. } => "told/assets/staged",
        Reply::Holdings { .. } => "told/assets/holdings",
        Reply::Succession { unchanged: Some(_), .. } => "told/assets/succession_same",
        Reply::Succession { .. } => "told/assets/succession",
        Reply::Described { .. } => "told/assets/described",
        Reply::Streams { .. } => "told/assets/streams",
        Reply::Changes { .. } => "told/assets/changes",
        Reply::Window { .. } => "told/assets/window",
        Reply::Older { .. } => "told/assets/older",
        Reply::Reported => "told/assets/reported",
        Reply::SyncStatus { .. } => "told/assets/sync_status",
        Reply::Epoch { .. } => "told/assets/epoch",
        Reply::HandedOn { .. } => "told/assets/handed_on",
        Reply::Put { .. } => "told/assets/put",
        Reply::Get { .. } => "told/assets/get",
        Reply::Challenge { .. } => "told/assets/challenge",
        Reply::Proof { .. } => "told/assets/proof",
        Reply::Noted => "told/assets/noted",
        Reply::Permits { .. } => "told/assets/permits",
        Reply::Vouched { .. } => "told/assets/vouched",
        Reply::Tops { .. } => "told/assets/tops",
    }
}
