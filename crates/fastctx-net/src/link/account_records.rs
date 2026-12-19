//! Authoritative account records: no bodies or versions are cached by the link.

use fastctx_types::{
    AccountName,
    account_records::{Changed, Request, Response, words},
};

use super::Link;
use crate::wire::{Question, Told};

impl Link {
    /// Opt in or out of one metadata stream. Reads also opt in; a withdrawn
    /// working copy releases its plan stream while keeping its placement stream.
    pub async fn follow_record(
        &self,
        account: &AccountName,
        kind: &str,
        key: &str,
        following: bool,
    ) -> Result<(), String> {
        if !self.view().record_keys {
            return Ok(());
        }
        Request::Read { kind: kind.into(), key: key.into() }.validate()?;
        let connection = self.inner.connected().await.ok_or_else(|| words::disconnected(self.inner.not_connected()))?;
        match self
            .inner
            .ask_on(
                connection,
                Question::RecordFollowing {
                    account: account.clone(),
                    record_kind: kind.into(),
                    key: key.into(),
                    following,
                },
            )
            .await?
            .ok_or(words::HUB_CLOSED)?
        {
            Told::Done => Ok(()),
            _ => Err(words::HUB_REPLY.into()),
        }
    }

    /// Queries the hub at the time of this call. A disconnected or older hub
    /// returns an error; a compare-and-swap conflict is a structured response.
    pub async fn account_records(&self, account: &AccountName, request: Request) -> Result<Response, String> {
        let question = Question::AccountRecords { account: account.clone(), request: request.clone() };
        if self.inner.names(&question) {
            // Each asking has a deadline; acceptance can be followed for an
            // hour without an older outer minute cutting the follow-up short.
            return self.account_records_now(account, request).await;
        }
        fastctx_platform::doing::outside(
            "the hub's account records",
            std::time::Duration::from_secs(60),
            Box::pin(self.account_records_now(account, request)),
        )
        .await
        .map_err(|late| late.to_string())?
    }

    async fn account_records_now(&self, account: &AccountName, request: Request) -> Result<Response, String> {
        request.validate()?;
        let connection = fastctx_platform::doing::outside(
            "the hub's first account-record connection",
            std::time::Duration::from_secs(60),
            self.inner.connected(),
        )
        .await
        .map_err(|late| late.to_string())?
        .ok_or_else(|| words::disconnected(self.inner.not_connected()))?;
        if fastctx_types::background::private_kind(request.kind()) && !self.view().background_codex {
            return Err(fastctx_types::background::UPGRADE.into());
        }
        if request.kind() == fastctx_types::memories::KIND && !self.view().automatic_memory {
            return Err(fastctx_types::memories::UPGRADE.into());
        }
        if !self.view().account_records {
            return Err(words::old_hub(self.hub_name()));
        }
        let response = self
            .inner
            .ask_on(connection, Question::AccountRecords { account: account.clone(), request })
            .await?
            .ok_or(words::HUB_CLOSED)?;
        match response {
            Told::AccountRecords { response } => Ok(response),
            _ => Err(words::HUB_REPLY.into()),
        }
    }

    /// Invalidations contain metadata only. Subscribe before listing; list again
    /// after lag or reconnection. Authorization is checked by the hub on every hint.
    pub fn record_changes(&self) -> tokio::sync::broadcast::Receiver<Option<Changed>> {
        self.inner.record_changes.subscribe()
    }
}

/// A metadata-only watch. A connection failure ends the watch explicitly; opening
/// another watch obtains a fresh listing and recovers any missed invalidations.
pub struct RecordWatch {
    link: Link,
    account: AccountName,
    kind: String,
    opened: Option<jiff::Timestamp>,
    changes: tokio::sync::broadcast::Receiver<Option<Changed>>,
    status: tokio::sync::watch::Receiver<super::Status>,
    first: bool,
    summary_settings: Option<u64>,
    owner: Option<fastctx_types::ResidentId>,
    conversation: Option<fastctx_types::Address>,
    watch: Option<fastctx_types::NoticeId>,
}

impl Link {
    pub fn watch_account_records(&self, account: AccountName, kind: String) -> Result<RecordWatch, String> {
        fastctx_types::account_records::validate_kind(&kind)?;
        Ok(RecordWatch {
            link: self.clone(),
            opened: if kind == fastctx_types::memories::KIND || fastctx_types::background::private_kind(&kind) {
                self.view().account(&account).map(|a| a.opened)
            } else {
                None
            },
            account,
            kind,
            changes: self.record_changes(),
            status: self.subscribe(),
            first: true,
            summary_settings: None,
            owner: None,
            conversation: None,
            watch: None,
        })
    }
}

impl RecordWatch {
    /// The single selected worker subscribes before asking for missing
    /// plan revisions. No page of settled conversations crosses this link.
    pub fn for_summaries(mut self, settings: u64) -> Self {
        self.summary_settings = Some(settings);
        self
    }

    pub fn for_plan(mut self, owner: Option<fastctx_types::ResidentId>) -> Self {
        self.owner = owner
            .filter(|_| matches!(self.kind.as_str(), fastctx_types::plan::KIND | fastctx_types::background::BRIEF));
        self
    }

    async fn plan_next(&mut self) -> Result<fastctx_types::account_records::Watched, String> {
        let owner = self.owner.as_ref().expect("plan watch");
        if !std::mem::take(&mut self.first) {
            loop {
                tokio::select! {
                    changed = self.changes.recv() => match changed {
                        Ok(Some(change)) if change.metadata.kind == fastctx_types::plan::KIND && change.metadata.key == owner.as_str() => break,
                        Ok(Some(_)) => continue,
                        Ok(None) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return Err(words::WATCH_CLOSED.into()),
                    },
                    changed = self.status.changed() => { changed.map_err(|_| words::HUB_CLOSED)?; self.status.borrow_and_update(); break; },
                }
            }
        }
        let response = self
            .link
            .owned_records(
                &self.account,
                fastctx_types::owned_records::Request::PlanHead {
                    resident: owner.clone(),
                    conversation: self.conversation.clone(),
                },
            )
            .await?;
        let fastctx_types::owned_records::Response::PlanHead { conversation, metadata } = response else {
            return Err("the hub did not return the plan metadata".into());
        };
        if let Some(conversation) = conversation {
            self.conversation = Some(conversation.address);
        }
        Ok(fastctx_types::account_records::Watched::Current { entries: metadata.into_iter().collect() })
    }

    /// A lost grant ends the reader. An unreachable hub only interrupts
    /// the stream. Recheck after the await, even if the hub itself could
    /// not deliver its reply.
    pub async fn next_for_client(
        &mut self,
    ) -> Result<fastctx_types::account_records::Watched, fastctx_types::ipc::Failure> {
        self.check_reader()?;
        let event = self.next().await;
        self.check_reader()?;
        event.map_err(fastctx_types::ipc::Failure::new)
    }

    fn check_reader(&self) -> Result<(), fastctx_types::ipc::Failure> {
        use fastctx_types::ipc::Failure;
        if (self.kind == fastctx_types::memories::KIND || fastctx_types::background::private_kind(&self.kind))
            && self.link.view_current()
        {
            let view = self.link.view();
            if !crate::memories::private(&view, &self.account, &view.me)
                || view
                    .account(&self.account)
                    .is_none_or(|a| a.locked || self.opened.is_some_and(|opened| opened != a.opened))
            {
                return Err(Failure::refused("use a private device signed in to this account to manage memories"));
            }
        }
        Ok(())
    }

    /// Receives the initial list, later invalidations, or a fresh list after lag.
    pub async fn next(&mut self) -> Result<fastctx_types::account_records::Watched, String> {
        use fastctx_types::account_records::Watched;
        if self.kind == fastctx_types::plan::KIND && self.owner.is_some() && self.link.view().shared_records {
            return self.plan_next().await;
        }
        if !std::mem::take(&mut self.first) {
            loop {
                tokio::select! {
                    changed = self.changes.recv() => match changed {
                        // Removing a source also changes which citations
                        // the hub can return, without editing the directory.
                        Ok(Some(change)) if self.kind == fastctx_types::memories::KIND
                            && change.account == self.account
                            && change.metadata.kind == fastctx_types::owned_records::KIND
                            && change.metadata.deleted => return Ok(Watched::Reload),
                        Ok(Some(change)) if self.kind == fastctx_types::background::BRIEF
                            && change.account == self.account
                            && ((change.metadata.kind == fastctx_types::background::SETTINGS
                                && change.metadata.key == fastctx_types::background::Role::Plan.key())
                                || (change.metadata.kind == fastctx_types::plan::KIND
                                    || change.metadata.kind == fastctx_types::owned_records::KIND && change.metadata.deleted)
                                    && self.owner.as_ref().is_some_and(|id|id.as_str()==change.metadata.key))
                            => return Ok(Watched::Reload),
                        Ok(Some(change)) if change.account == self.account && change.metadata.kind == self.kind
                            && self.owner.as_ref().is_none_or(|id|id.as_str()==change.metadata.key) => {
                            let view = self.link.view();
                            view.authorize(&self.account, crate::authorization::Action::ActFor(&view.me)).map_err(|error| error.to_string())?;
                            return Ok(Watched::Changed { metadata: change.metadata });
                        }
                        Ok(Some(_)) => continue,
                        Ok(None) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return Err(words::WATCH_CLOSED.into()),
                    },
                    changed = self.status.changed() => {
                        changed.map_err(|_| words::HUB_CLOSED)?;
                        self.status.borrow_and_update();
                        break;
                    }
                }
            }
        }
        if self.link.view().record_keys && fastctx_types::account_records::selective(&self.kind) {
            if self.watch.is_none() {
                let id = u128::from_be_bytes(crate::sign::random::<16>().map_err(|error| error.to_string())?);
                self.watch = Some(format!("{id:032x}").parse().expect("hex identity"));
            }
            let watch = self.watch.as_ref().expect("a listing id");
            self.link.watch_records(&self.account, &self.kind, watch.as_str(), self.owner.as_ref(), true).await?;
        }
        if let Some(settings) = self.summary_settings {
            let entries = crate::background::missing(&self.link, &self.account, settings).await?;
            return Ok(Watched::Current { entries });
        }
        if self.kind == fastctx_types::background::BRIEF && self.owner.is_some() {
            return Ok(Watched::Reload);
        }
        if self.kind == fastctx_types::storage::FILE_KIND && self.link.view().storage {
            let view = self.link.view();
            if !view.logged_in(&view.me, &self.account) {
                return Err("this account is no longer signed in".into());
            }
            return Ok(Watched::Reload);
        }
        match self.link.account_records(&self.account, Request::List { kind: self.kind.clone() }).await? {
            Response::Listed { entries } => Ok(Watched::Current { entries }),
            _ => Err(words::HUB_LIST.into()),
        }
    }
}

impl Link {
    async fn watch_records(
        &self,
        account: &AccountName,
        kind: &str,
        watch: &str,
        owner: Option<&fastctx_types::ResidentId>,
        following: bool,
    ) -> Result<(), String> {
        if !self.view().record_keys {
            return Ok(());
        }
        let connection = self.inner.connected().await.ok_or_else(|| words::disconnected(self.inner.not_connected()))?;
        match self
            .inner
            .ask_on(
                connection,
                Question::RecordWatching {
                    account: account.clone(),
                    record_kind: kind.into(),
                    watch: watch.into(),
                    owner: owner.filter(|_| kind == fastctx_types::background::BRIEF).cloned(),
                    following,
                },
            )
            .await?
            .ok_or(words::HUB_CLOSED)?
        {
            Told::Done => Ok(()),
            _ => Err(words::HUB_REPLY.into()),
        }
    }
}
impl Drop for RecordWatch {
    fn drop(&mut self) {
        let Some(watch) = self.watch.take() else { return };
        if self.link.view().record_keys
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let (link, account, kind, owner) =
                (self.link.clone(), self.account.clone(), self.kind.clone(), self.owner.clone());
            fastctx_platform::task::spawn_on(&runtime, async move {
                let _ = link.watch_records(&account, &kind, watch.as_str(), owner.as_ref(), false).await;
            });
        }
    }
}
