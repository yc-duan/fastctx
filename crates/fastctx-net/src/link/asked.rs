//! What this machine asks its hub, counted by what is asked: each asking of
//! the control connection is counted once in the readings as
//! `net.asked.<what>`, an account's records by what is done and the kind of
//! record (`net.asked.account_records.read.goal-text`), and what is asked
//! on an asset line as `net.asked.line.<what>`. Read
//! against the hub's own counts of what it wrote back (`fastctx-hub`'s
//! `egress`), they tell which of a machine's tasks asks what, how often.

use crate::wire::Question;
use fastctx_platform::readings::counter_of;
use fastctx_types::{account_records, assets, owned_records, skill_files};

/// Counts one asking of `question`.
pub(super) fn note(question: &Question) {
    match question {
        Question::AccountRecords { request, .. } => records("net.asked.account_records", request),
        Question::OwnedRecords { request: owned_records::Request::Record { request, .. }, .. } => {
            records("net.asked.owned_records.record", request);
        }
        question => counter_of("net.asked", question_kind(question)).add(1),
    }
}

/// An account's records asked for, by what is done and of which kind.
fn records(family: &'static str, request: &account_records::Request) {
    use account_records::Request;
    let family = match (family, request) {
        (_, Request::BriefPage { .. }) => "net.asked.account_records.brief_page",
        (_, Request::SummaryWork { .. }) => "net.asked.account_records.summary_work",
        (_, Request::MemoryIntake { .. }) => "net.asked.account_records.memory_intake",
        (_, Request::MemoryPage { .. }) => "net.asked.account_records.memory_page",
        (_, Request::FilePage { .. }) => "net.asked.account_records.file_page",
        (_, Request::ReleaseFile { .. }) => "net.asked.account_records.file_release",
        ("net.asked.account_records", Request::ReadOnce { .. } | Request::Read { .. }) => {
            "net.asked.account_records.read"
        }
        ("net.asked.account_records", Request::List { .. }) => "net.asked.account_records.list",
        ("net.asked.account_records", Request::Write { .. }) => "net.asked.account_records.write",
        ("net.asked.account_records", Request::Delete { .. }) => "net.asked.account_records.delete",
        (_, Request::ReadOnce { .. } | Request::Read { .. }) => "net.asked.owned_records.record.read",
        (_, Request::List { .. }) => "net.asked.owned_records.record.list",
        (_, Request::Write { .. }) => "net.asked.owned_records.record.write",
        (_, Request::Delete { .. }) => "net.asked.owned_records.record.delete",
    };
    counter_of(family, request.kind()).add(1);
}

/// What `question` asks, as its count is named.
/// A bounded diagnostic label, independent of account names and keys.
pub fn question_kind(question: &Question) -> &'static str {
    match question {
        Question::Assets { request } => asset(request),
        Question::AccountRecords { request, .. } => match request {
            account_records::Request::List { .. } => "records.list",
            account_records::Request::ReadOnce { .. } | account_records::Request::Read { .. } => "records.read",
            account_records::Request::Write { .. } => "records.write",
            account_records::Request::Delete { .. } => "records.delete",
            account_records::Request::BriefPage { .. } => "records.brief_page",
            account_records::Request::SummaryWork { .. } => "records.summary_work",
            account_records::Request::MemoryIntake { .. } => "records.memory_intake",
            account_records::Request::MemoryPage { .. } => "records.memory_page",
            account_records::Request::FilePage { .. } => "records.file_page",
            account_records::Request::ReleaseFile { .. } => "records.release_file",
        },
        Question::Manage { .. } => "manage",
        Question::LocateInherited { .. } => "locate_inherited",
        Question::CheckLogin { .. } => "check_login",
        Question::TransferLogin { .. } => "transfer_login",
        Question::ReceiveResident { .. } => "receive_resident",
        Question::ResumeResident { .. } => "resume_resident",
        Question::Worked { .. } => "worked",
        Question::Listening { .. } => "listening",
        Question::SkillFiles { request, .. } => match request {
            skill_files::Request::Limits => "skill_files.limits",
            skill_files::Request::List => "skill_files.list",
            skill_files::Request::Read { .. } => "skill_files.read",
            skill_files::Request::ReadFile { .. } => "skill_files.read_file",
            skill_files::Request::Write { .. } => "skill_files.write",
            skill_files::Request::Edit { .. } => "skill_files.edit",
            skill_files::Request::Delete { .. } => "skill_files.delete",
            skill_files::Request::Trees => "skill_files.trees",
            skill_files::Request::Tree { .. } => "skill_files.tree",
            skill_files::Request::Commit { .. } => "skill_files.commit",
            skill_files::Request::Retire { .. } => "skill_files.retire",
            skill_files::Request::Restore { .. } => "skill_files.restore",
            skill_files::Request::Forget { .. } => "skill_files.forget",
            skill_files::Request::Rename { .. } => "skill_files.rename",
            skill_files::Request::Log { .. } => "skill_files.log",
            skill_files::Request::Sources => "skill_files.sources",
            skill_files::Request::UseSource { .. } => "skill_files.use_source",
            skill_files::Request::SourceFolder { .. } => "skill_files.source_folder",
            skill_files::Request::SourceSkill { .. } => "skill_files.source_skill",
        },
        Question::OwnedRecords { request, .. } => owned(request),
        Question::RecordWatching { .. } => "record_watching",
        Question::RecordFollowing { .. } => "record_following",
        Question::PlanCopies { .. } => "plan_copies",
        Question::NetworkUpdates { .. } => "network_updates",
        Question::Directory => "directory",
        Question::HistoryCatalog { .. } => "history_catalog",
        Question::HistoryRead { .. } => "history_read",
        Question::HistoryWrite { .. } => "history_write",
        Question::HistorySubmitted { .. } => "history_submitted",
        Question::ProjectIndex { .. } => "project_index",
        Question::MemoryRead { .. } => "memory_read",
        Question::LedgerCatalog => "ledger_catalog",
        Question::LedgerProjection { .. } => "ledger_projection",
        Question::LedgerRead { .. } => "ledger_read",
        Question::LedgerTowns => "ledger_towns",
        Question::LedgerWrite { .. } => "ledger_write",
        _ => "other",
    }
}

/// What a question about a conversation's records asks.
fn owned(request: &owned_records::Request) -> &'static str {
    use owned_records::Request;
    match request {
        Request::PlanHead { .. } => "owned_records.plan_head",
        Request::Sentinels => "owned_records.sentinels",
        Request::List => "owned_records.list",
        Request::Replicas => "owned_records.replicas",
        Request::Submitted { .. } => "owned_records.submitted",
        Request::Catalog { .. } => "owned_records.catalog",
        Request::Resolve { .. } => "owned_records.resolve",
        Request::Record { .. } => "owned_records.record",
        Request::Revision { .. } => "owned_records.revision",
        Request::Versions { .. } => "owned_records.versions",
        _ => "owned_records.other",
    }
}

/// What a question of the asset sync asks.
pub(super) fn asset(request: &assets::Request) -> &'static str {
    use assets::Request;
    match request {
        Request::Open { .. } => "sync.open",
        Request::Take { .. } | Request::TakeMany { .. } => "sync.take",
        Request::Holdings { .. } => "sync.holdings",
        Request::Cursors { .. } => "sync.cursors",
        Request::Frames { .. } => "sync.frames",
        Request::Succession { .. } => "sync.succession",
        Request::Window { .. } => "sync.window",
        Request::Older { .. } => "sync.older",
        Request::Describe { .. } => "sync.describe",
        Request::Streams { .. } => "sync.streams",
        Request::Changes { .. } => "sync.changes",
        Request::Put { .. } => "sync.put",
        Request::Get { .. } => "sync.get",
        Request::Report { .. } => "sync.report",
        Request::SyncStatus { .. } => "sync.sync_status",
        Request::Stirred { .. } => "sync.stirred",
        Request::Permits { .. } => "sync.permits",
        Request::Vouch { .. } => "sync.vouch",
        Request::Tops { .. } => "sync.tops",
        _ => "sync.other",
    }
}
