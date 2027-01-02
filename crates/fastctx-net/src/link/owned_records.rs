//! Conversation records can be read while their agent's host is offline.

use super::Link;
use crate::wire::{Question, Told};
use fastctx_types::{
    AccountName,
    owned_records::{Request, Response},
};

impl Link {
    pub async fn owned_records(&self, account: &AccountName, request: Request) -> Result<Response, String> {
        if !self.view().shared_records {
            return Err("update the hub to use shared conversation records and replicated history".into());
        }
        let connection = self.inner.connected().await.ok_or("the hub is disconnected")?;
        let question = Question::OwnedRecords { account: account.clone(), request };
        let answer = self.inner.ask_on(connection, question).await?.ok_or("the hub disconnected before answering")?;
        match answer {
            Told::OwnedRecords { response } => Ok(response),
            _ => Err("the hub returned an unexpected conversation-record answer".into()),
        }
    }
}

impl Link {
    /// A read-only lookup for a legacy file whose original conversation
    /// was deleted. The receiver still checks the exact pinned receipt.
    pub async fn inherited_at(
        &self,
        account: &AccountName,
        original: &fastctx_types::Address,
    ) -> Result<Option<fastctx_types::MachineName>, String> {
        if !self.view_current() || !self.view().login_transfer {
            return Ok(None);
        }
        let request = Question::LocateInherited { account: account.clone(), original: original.clone() };
        match self.inner.ask(request).await? {
            Told::InheritedAt { machine } => Ok(machine),
            _ => Err("unexpected answer to an inherited file lookup".into()),
        }
    }

    /// Resolve record authority independently of the possibly stale activity feed.
    pub async fn record_actor(
        &self,
        address: &fastctx_types::Address,
    ) -> Result<(AccountName, fastctx_types::Address), String> {
        self.record_actor_among(address, None).await
    }

    /// As `record_actor`, of the accounts `among` alone where given: those a
    /// conversation asking works for, never another logged in here.
    pub async fn record_actor_among(
        &self,
        address: &fastctx_types::Address,
        among: Option<&[AccountName]>,
    ) -> Result<(AccountName, fastctx_types::Address), String> {
        let allowed = |account: &AccountName| among.is_none_or(|among| among.contains(account));
        let unowned = || "the accounts asking have no record of that conversation".to_string();
        if !self.view().shared_records {
            let account = self.account_of_among(&address.machine, &address.resident, among).map_err(|_| unowned())?;
            return Ok((account, address.clone()));
        }
        let view = self.view();
        let mut logins: Vec<_> = view
            .me()
            .into_iter()
            .flat_map(|member| member.logins.iter().cloned())
            .filter(|account| allowed(account))
            .collect();
        logins.sort_by_key(|account| view.me().and_then(|member| member.home.as_ref()) != Some(account));
        let mut found: Option<(AccountName, fastctx_types::owned_records::Conversation)> = None;
        let mut unregistered = false;
        for actor in logins {
            match self.owned_records(&actor, Request::Resolve { conversation: address.clone() }).await {
                Ok(Response::Conversation { conversation }) => {
                    if found.as_ref().is_some_and(|(_, other)| *other != *conversation) {
                        return Err(
                            "more than one signed-in account has a different record at this conversation address"
                                .into(),
                        );
                    }
                    if found.is_none() {
                        found = Some((actor, *conversation));
                    }
                }
                Ok(Response::Unregistered) => unregistered = true,
                _ => {}
            }
        }
        // A machine from before the records registered none: the
        // conversation's records are its account's, as before them.
        if found.is_none() && unregistered {
            let account = self.account_of_among(&address.machine, &address.resident, among).map_err(|_| unowned())?;
            return Ok((account, address.clone()));
        }
        found.map(|(actor, conversation)| (actor, conversation.address)).ok_or_else(|| {
            "this account has no registered record of that conversation; update an older conversation host".into()
        })
    }

    /// Whether the machine of the conversation `whose` registered no
    /// conversation: one from before the records, whose plan and other
    /// records are its account's own.
    pub(crate) async fn unregistered(&self, account: &AccountName, whose: &fastctx_types::Address) -> bool {
        matches!(
            self.owned_records(account, Request::Resolve { conversation: whose.clone() }).await,
            Ok(Response::Unregistered)
        )
    }

    /// A local deletion must retain its hub-owned audience before erasing the ownership record.
    pub async fn prepare_forget(
        &self,
        actor: &AccountName,
        conversation: &fastctx_types::Address,
    ) -> Result<(), String> {
        match self.owned_records(actor, Request::PrepareDeletion { conversation: conversation.clone() }).await? {
            Response::DeletionPrepared => Ok(()),
            _ => Err("the hub did not retain the deletion intent".into()),
        }
    }
}
