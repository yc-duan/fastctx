//! A computer discovers all its current copies in one metadata-only request.

use crate::Hub;
use fastctx_net::sign::PublicKey;
use fastctx_types::{
    AccountName, MachineName,
    replicas::{Catalog, Document, Head, Scope},
};
use std::sync::Arc;

pub(super) async fn catalog(
    hub: &Arc<Hub>,
    from: &MachineName,
    key: &PublicKey,
    account: &AccountName,
) -> Result<Catalog, String> {
    let source = hub.clone();
    let name = from.clone();
    let reader = account.clone();
    let member_key = *key;
    let (conversations, projects, generation) = crate::readers::blocking(move || {
        let store = source.store();
        let directory = store.indexed();
        let member = directory
            .member(&name)
            .filter(|member| {
                member.key == member_key
                    && !member.managed
                    && member.home.as_ref() == Some(&reader)
                    && member.logins.contains(&reader)
            })
            .ok_or("replicas belong only on the account's registered, logged-in computers")?;
        let generation = directory
            .account(&reader)
            .filter(|account| !account.locked)
            .ok_or("the replica reader is not available")?
            .opened;
        let candidates = source.account_records.owners.lock().copies(&directory, &reader);
        let mut conversations = candidates.visible(&directory, &reader)?;
        conversations.retain(|(conversation, _)| {
            fastctx_net::record_ownership::keeps_indexed(
                &directory,
                member,
                std::slice::from_ref(&conversation.account),
                conversation.shared_on.as_ref(),
            )
        });
        let projects = directory
            .projects_by_account(&reader)
            .iter()
            .map(|&at| &directory.all.projects[at])
            .filter(|project| directory.all.member_keeps_project(&name, &project.town))
            .filter_map(|project| directory.account(&project.owner).map(|owner| (project.clone(), owner.opened)))
            .collect::<Vec<_>>();
        Ok::<_, String>((conversations, projects, generation))
    })
    .await
    .map_err(|error| error.to_string())??;
    let mut catalog = Catalog::default();
    // Adjacent owners share one account gate. Bound each turn under it so
    // an edit does not wait for the rest of a large directory to be built.
    const BATCH: usize = 32;
    for group in conversations.chunk_by(|(left, a), (right, b)| left.account == right.account && a == b) {
        let (first, opened) = &group[0];
        let slot = hub.account_records.account(&first.account, *opened);
        for chunk in group.chunks(BATCH) {
            let records = slot.records.lock().await;
            crate::record_subscriptions::plans(
                hub,
                from,
                key,
                &first.account,
                chunk.iter().map(|(c, _)| c.address.resident.as_str()),
            )?;
            for (conversation, opened) in chunk {
                let address = &conversation.address;
                let opened = *opened;
                let plan = records.entries.get(&(fastctx_types::plan::KIND.into(), address.resident.to_string()));
                catalog.documents.push(Head {
                    owner: conversation.account.clone(),
                    opened,
                    document: Document::Plan { owner: address.clone() },
                    version: plan.map(|entry| entry.metadata.version),
                    retired: plan.is_some_and(|entry| entry.metadata.deleted),
                    deleted: false,
                    history: None,
                });
                let scope = Scope::Conversation { conversation: conversation.clone() };
                for entry in records.history(address.resident.as_str()) {
                    if let Some(revision) = &entry.history {
                        catalog.documents.push(Head {
                            owner: conversation.account.clone(),
                            opened,
                            document: Document::History { scope: scope.clone(), name: revision.name.clone() },
                            version: Some(revision.version),
                            retired: revision.retired,
                            deleted: false,
                            history: Some(revision.clone()),
                        });
                    } else if entry.metadata.deleted
                        && let Some((_, name)) = entry.metadata.key.split_once('/')
                    {
                        // Deleted for good: a copy kept of it is withdrawn.
                        catalog.documents.push(Head {
                            owner: conversation.account.clone(),
                            opened,
                            document: Document::History { scope: scope.clone(), name: name.into() },
                            version: Some(entry.metadata.version),
                            retired: true,
                            deleted: true,
                            history: None,
                        });
                    }
                }
                catalog.scopes.push(scope);
            }
            drop(records);
            tokio::task::yield_now().await;
        }
    }
    let source = hub.clone();
    let from = from.clone();
    let account = account.clone();
    let key = *key;
    crate::readers::blocking(move || {
        for (project, opened) in projects {
            let scope = Scope::Project { town: project.town.clone(), name: project.name.clone() };
            let listed = source.ledgers.lock().towns.get(&project.town).map(|ledger| ledger.history.catalog());
            if let Some(listed) = listed {
                for revision in listed.documents {
                    catalog.documents.push(Head {
                        owner: project.owner.clone(),
                        opened,
                        document: Document::History { scope: scope.clone(), name: revision.name.clone() },
                        version: Some(revision.version),
                        retired: revision.retired,
                        deleted: false,
                        history: Some(revision),
                    });
                }
                // Deleted for good: a copy kept of it is withdrawn.
                for (name, version) in listed.deleted {
                    catalog.documents.push(Head {
                        owner: project.owner.clone(),
                        opened,
                        document: Document::History { scope: scope.clone(), name },
                        version: Some(version),
                        retired: true,
                        deleted: true,
                        history: None,
                    });
                }
            }
            catalog.scopes.push(scope);
        }
        // Grants can change while an account's storage gate is being acquired.
        let store = source.store();
        let directory = store.indexed();
        if directory.account(&account).is_none_or(|actor| actor.locked || actor.opened != generation) {
            return Err("the replica reader's account changed while its catalog was read".to_owned());
        }
        let member = directory
            .member(&from)
            .filter(|member| {
                member.key == key
                    && member.home.as_ref() == Some(&account)
                    && member.logins.contains(&account)
                    && !member.managed
            })
            .ok_or("the computer's replica ownership changed while its catalog was read")?;
        let keeps = |scope: &Scope| match scope {
            Scope::Project { town, .. } => directory.all.member_keeps_project(&from, town),
            Scope::Conversation { conversation } => fastctx_net::record_ownership::keeps_indexed(
                &directory,
                member,
                std::slice::from_ref(&conversation.account),
                conversation.shared_on.as_ref(),
            ),
        };
        catalog.scopes.retain(keeps);
        let conversations: std::collections::HashSet<_> = catalog
            .scopes
            .iter()
            .filter_map(|scope| match scope {
                Scope::Conversation { conversation } => Some(&conversation.address),
                Scope::Project { .. } => None,
            })
            .collect();
        let histories: std::collections::HashSet<_> = catalog
            .scopes
            .iter()
            .filter_map(|scope| match scope {
                Scope::Conversation { conversation } => Some((&conversation.account, &conversation.address)),
                Scope::Project { .. } => None,
            })
            .collect();
        let projects: std::collections::HashSet<_> = catalog
            .scopes
            .iter()
            .filter_map(|scope| match scope {
                Scope::Project { town, .. } => Some(town),
                Scope::Conversation { .. } => None,
            })
            .collect();
        catalog.documents.retain(|head| {
            directory.account(&head.owner).is_some_and(|owner| owner.opened == head.opened)
                && match &head.document {
                    Document::Plan { owner } => conversations.contains(owner),
                    Document::History { scope: Scope::Conversation { conversation }, .. } => {
                        histories.contains(&(&conversation.account, &conversation.address))
                    }
                    Document::History { scope: Scope::Project { town, .. }, .. } => projects.contains(town),
                }
        });
        Ok(catalog)
    })
    .await
    .map_err(|error| error.to_string())?
}
