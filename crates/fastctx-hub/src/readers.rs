//! Read admission rotates accounts, then connections, before any result is built.

mod work;
pub(crate) use work::{blocking, finish, run};

use crate::outq::Outq;
use fastctx_platform::sync::Mutex;
use fastctx_types::AccountName;
use std::{
    collections::BTreeMap,
    ops::Bound::{Excluded, Unbounded},
    sync::{Arc, LazyLock},
};
use tokio::{sync::oneshot, time::Instant};

// A slow account must not occupy every place. Catalog reads also need a
// listing permit, so a reconnect burst leaves room for individual records.
static DOCUMENTS: LazyLock<Arc<Readers>> = LazyLock::new(|| Readers::new(8, 6));
static CATALOGS: LazyLock<Arc<Readers>> = LazyLock::new(|| Readers::new(4, 2));
pub(crate) static PAGES: LazyLock<Arc<Readers>> = LazyLock::new(|| Readers::new(32, 24));
pub(crate) const WITHIN: std::time::Duration = std::time::Duration::from_secs(55);

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Document,
    Catalog,
}

pub(crate) struct Reading {
    _document: Permit,
    _catalog: Option<Permit>,
}

pub(crate) async fn account(
    hub: &crate::Hub,
    from: &crate::origin::Origin,
    account: &AccountName,
    out: &Outq,
    deadline: Instant,
    kind: Kind,
) -> Result<Arc<Reading>, String> {
    {
        let store = hub.store();
        from.check_indexed(&store.indexed())?;
        store
            .indexed()
            .authorize(account, fastctx_net::authorization::Action::ActFor(from))
            .map_err(|error| error.to_string())?;
    }
    let started = Instant::now();
    let result = admit(account, out, deadline, kind).await;
    fastctx_platform::readings::timing(match kind {
        Kind::Document => "hub.read.document.wait",
        Kind::Catalog => "hub.read.catalog.wait",
    })
    .record(started.elapsed());
    if result.is_err() {
        fastctx_platform::readings::counter("hub.read.not_admitted").add(1);
    }
    result.map(Arc::new)
}

async fn admit(account: &AccountName, out: &Outq, deadline: Instant, kind: Kind) -> Result<Reading, String> {
    let catalog = match kind {
        Kind::Catalog => Some(CATALOGS.enter(Some(account), out, deadline).await?),
        Kind::Document => None,
    };
    let document = DOCUMENTS.enter(Some(account), out, deadline).await?;
    Ok(Reading { _document: document, _catalog: catalog })
}

pub(crate) fn records(request: &fastctx_types::account_records::Request) -> Option<Kind> {
    use fastctx_types::account_records::Request;
    match request {
        Request::SummaryWork { .. }
        | Request::MemoryIntake { .. }
        | Request::List { .. }
        | Request::FilePage { .. } => Some(Kind::Catalog),
        Request::BriefPage { .. } | Request::MemoryPage { .. } | Request::ReadOnce { .. } | Request::Read { .. } => {
            Some(Kind::Document)
        }
        Request::Write { .. } | Request::Delete { .. } | Request::ReleaseFile { .. } => None,
    }
}

pub(crate) fn owned(request: &fastctx_types::owned_records::Request) -> Option<Kind> {
    use fastctx_types::owned_records::Request;
    match request {
        Request::List | Request::Replicas | Request::Catalog { .. } | Request::Sentinels | Request::Versions { .. } => {
            Some(Kind::Catalog)
        }
        Request::Record { request, .. } => records(request),
        Request::Resolve { .. }
        | Request::PlanHead { .. }
        | Request::Authorize { .. }
        | Request::Revision { .. }
        | Request::Submitted { .. } => Some(Kind::Document),
        Request::Register { .. } | Request::Delete { .. } | Request::PrepareDeletion { .. } => None,
    }
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
enum Account {
    Named(AccountName),
    Connection(usize),
}

type Waiting = BTreeMap<u64, oneshot::Sender<Permit>>;

#[derive(Default)]
struct Connections {
    queues: BTreeMap<usize, Waiting>,
    last: Option<usize>,
    pending: usize,
}

#[derive(Default)]
struct State {
    accounts: BTreeMap<Account, Connections>,
    last: Option<Account>,
    next: u64,
    active: usize,
    using: BTreeMap<Account, usize>,
    pending: usize,
}

pub(crate) struct Readers {
    limit: usize,
    per_account: usize,
    state: Mutex<State>,
}

pub(crate) struct Permit {
    readers: Arc<Readers>,
    account: Option<Account>,
}

struct Queued {
    readers: Arc<Readers>,
    account: Account,
    connection: usize,
    id: u64,
}

impl Readers {
    fn new(limit: usize, per_account: usize) -> Arc<Self> {
        Arc::new(Self { limit, per_account, state: Mutex::default() })
    }

    pub async fn enter(
        self: &Arc<Self>,
        account: Option<&AccountName>,
        out: &Outq,
        deadline: Instant,
    ) -> Result<Permit, String> {
        let connection = out.identity();
        let account = account.map_or(Account::Connection(connection), |name| Account::Named(name.clone()));
        // Waiting requests are bounded by the host's memory, apart from disk
        // concurrency, so a stalled connection cannot exhaust the hub.
        static WAITING: LazyLock<usize> = LazyLock::new(|| {
            (fastctx_platform::memory::physical().unwrap_or(1 << 30) / (64 << 10)).clamp(4096, 262_144) as usize
        });
        let budget = *WAITING;
        let (send, receive) = oneshot::channel();
        let queued = {
            let mut state = self.state.lock();
            if state.pending >= budget
                || state.accounts.get(&account).is_some_and(|connections| {
                    connections.pending >= budget / 4
                        || connections.queues.get(&connection).is_some_and(|queue| queue.len() >= budget / 16)
                })
            {
                return Err(
                    "too many read requests are waiting for this account or connection; retry after they finish".into(),
                );
            }
            state.pending += 1;
            state.accounts.entry(account.clone()).or_default().pending += 1;
            let id = state.next;
            state.next = state.next.checked_add(1).expect("reader identity exhausted");
            state.accounts.entry(account.clone()).or_default().queues.entry(connection).or_default().insert(id, send);
            self.dispatch(&mut state);
            Queued { readers: self.clone(), account, connection, id }
        };
        let result = tokio::select! {
            biased;
            () = out.closed() => Err("the reader's connection closed".into()),
            result = tokio::time::timeout_at(deadline, receive) => match result {
                Ok(Ok(permit)) => Ok(permit),
                _ => Err("the hub was too busy reading to admit this request within 55 seconds".into()),
            },
        };
        drop(queued);
        result
    }

    fn dispatch(self: &Arc<Self>, state: &mut State) {
        while state.active < self.limit {
            let available = |account: &&Account| state.using.get(*account).copied().unwrap_or(0) < self.per_account;
            let next_account = state
                .last
                .as_ref()
                .and_then(|last| {
                    state.accounts.range((Excluded(last), Unbounded)).map(|(name, _)| name).find(available)
                })
                .or_else(|| state.accounts.keys().find(available));
            let Some(account) = next_account.cloned() else { break };
            let connections = state.accounts.get_mut(&account).expect("queued account");
            let connection = *next(&connections.queues, connections.last.as_ref()).expect("queued connection");
            let waiting = connections.queues.get_mut(&connection).expect("queued connection");
            let (_, send) = waiting.pop_first().expect("queued request");
            state.pending -= 1;
            connections.pending -= 1;
            if waiting.is_empty() {
                connections.queues.remove(&connection);
            }
            connections.last = Some(connection);
            if connections.queues.is_empty() {
                state.accounts.remove(&account);
            }
            state.last = Some(account.clone());
            match send.send(Permit { readers: self.clone(), account: Some(account.clone()) }) {
                Ok(()) => {
                    state.active += 1;
                    *state.using.entry(account).or_default() += 1;
                }
                // The receiver left before being admitted. No place was charged.
                Err(mut permit) => permit.account = None,
            }
        }
    }
}

fn next<'a, K: Ord, V>(entries: &'a BTreeMap<K, V>, last: Option<&K>) -> Option<&'a K> {
    last.and_then(|last| entries.range((Excluded(last), Unbounded)).next())
        .or_else(|| entries.first_key_value())
        .map(|(key, _)| key)
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(account) = self.account.take() {
            let mut state = self.readers.state.lock();
            state.active -= 1;
            let active = state.using.get_mut(&account).expect("admitted reader");
            *active -= 1;
            if *active == 0 {
                state.using.remove(&account);
            }
            self.readers.dispatch(&mut state);
        }
    }
}

impl Drop for Queued {
    fn drop(&mut self) {
        let mut state = self.readers.state.lock();
        let mut removed = false;
        if let Some(connections) = state.accounts.get_mut(&self.account) {
            if let Some(waiting) = connections.queues.get_mut(&self.connection) {
                if waiting.remove(&self.id).is_some() {
                    connections.pending -= 1;
                    removed = true;
                }
                if waiting.is_empty() {
                    connections.queues.remove(&self.connection);
                }
            }
            if connections.queues.is_empty() {
                state.accounts.remove(&self.account);
            }
        }
        state.pending -= usize::from(removed);
    }
}
