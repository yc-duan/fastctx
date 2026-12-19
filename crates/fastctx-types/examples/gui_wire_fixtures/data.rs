//! Storage replies consumed by the GUI, including older disk reports.

use fastctx_types::{
    data::{CopiesOf, CopyHeld, CopySelection, DataReply, Kinds, LocalSpace, ScratchKey, Space, Temporary},
    storage::{self, Answer, Conversation, Device, File, History, HistoryPage, Original, Policy, Received, Use, View},
};

pub fn fixtures() -> Vec<DataReply> {
    let listed = |policy: Option<&str>| {
        DataReply::Listed(Box::new(Space {
            machine: "local".parse().expect("machine"),
            at: "2026-01-01T00:00:00Z".parse().expect("timestamp"),
            root: "/world".into(),
            root_bytes: 0,
            local: policy.is_none().then(|| LocalSpace {
                guest_days: Some(14),
                rooms: vec![Temporary {
                    key: ScratchKey { room: "codex-abc".into(), stamp: "123".into() },
                    bytes: 0,
                    changed: None,
                    title: "A conversation".into(),
                    guest: false,
                    busy: false,
                }],
                ..Default::default()
            }),
            kinds: Kinds::default(),
            conversations: vec![],
            output_days: 30,
            output_retention: policy.map(str::to_owned),
            claude_logins: vec![],
            unread: policy.is_some().then(|| fastctx_types::data::Unread {
                entries: 3,
                first: Some("/world/world/node.sqlite3-wal: being used by another process".into()),
            }),
        }))
    };
    let scope = "c/w-0123456789abcdef/laptop/codex-ab12";
    let pinned = storage::history_key(scope);
    let history = History::Recent { days: 7 };
    let device = Device {
        id: "pc".into(),
        name: "desktop".parse().unwrap(),
        online: true,
        here: true,
        computer: true,
        direct: true,
    };
    let view = View {
        hub: "home".parse().unwrap(),
        network: "w-0123456789abcdef".parse().unwrap(),
        account: "sam".parse().unwrap(),
        version: Some(4),
        policy: Policy {
            devices: [(device.id.clone(), history)].into(),
            pinned: [(device.id.clone(), [pinned.clone()].into())].into(),
            ..Default::default()
        },
        default_computer: Some(device.id.clone()),
        devices: vec![device.clone()],
        supported: true,
    };
    let first = Use {
        conversation: fastctx_types::Address {
            machine: "laptop".parse().unwrap(),
            resident: "codex-ab12".parse().unwrap(),
        },
        attachment: "attachment-ab12".parse().unwrap(),
    };
    let file = File {
        original: Original {
            account: fastctx_types::access::HubAccount { hub: view.network.clone(), account: view.account.clone() },
            opened: 123,
            id: "file-ab12".parse().unwrap(),
        },
        computer: device.id.clone(),
        name: device.name.clone(),
        received: Received::Direct,
        file: fastctx_types::attachments::UploadFile {
            name: "song.wav".into(),
            media_type: "audio/wav".into(),
            size: 21,
            sha256: "2".repeat(64),
        },
        created: "2026-01-01T00:00:00Z".parse().unwrap(),
        kept: true,
        first: first.clone(),
        uses: vec![first.clone()],
    };
    let reply = |answer| DataReply::Storage { answer: Box::new(answer) };
    vec![
        DataReply::Copies {
            accounts: vec![CopiesOf {
                hub: view.network.to_string(),
                account: view.account.to_string(),
                opened: 123,
                on: false,
                source: Some("owner".into()),
                at: Some(file.created),
                selection: Some(CopySelection { device: device.id, history, pinned: 1, archive: false }),
                paused_scopes: 0,
                paused_bytes: 0,
            }],
        },
        reply(Answer::Settings { view: Box::new(view) }),
        reply(Answer::Attached { attachment: Box::new(file.download()), composer: None }),
        reply(Answer::Files {
            page: storage::Page { entries: vec![storage::Entry { version: 5, file }], after: None },
        }),
        DataReply::Histories {
            page: HistoryPage {
                entries: vec![Conversation {
                    key: pinned,
                    resident: first.conversation.resident,
                    machine: first.conversation.machine,
                    agent: "codex".parse().unwrap(),
                    title: "A conversation".into(),
                    project: None,
                    archived: false,
                    active_ms: 123,
                    local: false,
                    readable: true,
                    bytes: 41,
                    cached: Some(CopyHeld { scope: scope.into(), holding: 1 }),
                }],
                after: None,
            },
        },
        listed(None),
        listed(Some("unlimited")),
        DataReply::OutputDays { days: 30, output_retention: None },
        DataReply::OutputDays { days: 30, output_retention: Some("unlimited".into()) },
    ]
}
