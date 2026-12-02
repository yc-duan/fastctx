//! Naming a new Codex conversation the way the official client does
//! (`world-agent-logins.md`, 在哪个登录里干活). When a conversation's login
//! asks for it, the World names the conversation once its first turn is in:
//! the host makes a short title from the first words and names the thread,
//! and the name reaches every device through the ordinary thread-name path.
//! On unless the login's owner turned it off; the title is made at most
//! once for a conversation while the node runs.

use fastctx_platform::sync::Mutex;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use fastctx_types::ResidentId;
use fastctx_types::residents::About;
use fastctx_types::session::{Happened, Speaker};

use crate::Node;

/// Conversations a title was started for, so it is made at most once.
static STARTED: LazyLock<Mutex<HashSet<ResidentId>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Starts naming `id`'s conversation when its login asks for it and it has
/// no name yet. Does nothing for conversations the World did not start, for
/// hosts other than Codex, or once a title was already started here.
pub(crate) fn maybe(node: &Arc<Node>, id: &ResidentId, about: &About) {
    if !about.world_started || about.host.agent.as_str() != "codex" {
        return;
    }
    let Some(thread) = about.session.clone() else { return };
    // A name set by the user, or an earlier title, is left alone.
    if node.residents.now(id).is_some_and(|now| now.title.is_some()) {
        return;
    }
    // Naming asks OpenAI: only with the workbench open in the login, never
    // for a subject whose use of the login is paused, and never for a
    // conversation that takes nothing new.
    if !crate::logins::codex_auto_title(node, about.home.as_deref())
        || !crate::logins::workbench::is_open(node, &about.acting, "codex", about.home.as_deref())
        || crate::risk::holding(node, about).is_some()
        || node.residents.active(id).is_err()
    {
        return;
    }
    {
        let mut started = STARTED.lock();
        if !started.insert(id.clone()) {
            return;
        }
    }
    let Some(words) = first_user_words(node, id) else {
        STARTED.lock().remove(id);
        return;
    };
    let codex = match node.codex.of(node, about) {
        Ok(codex) => codex,
        Err(_) => {
            STARTED.lock().remove(id);
            return;
        }
    };
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::lasting::spawn(move || {
        let (codex, thread, words, node, id) = (codex.clone(), thread.clone(), words.clone(), node.clone(), id.clone());
        async move {
            // Asked again as the model is to be asked: a pause set meanwhile,
            // or a seal or a stop, asks it nothing.
            let may_ask = {
                let (node, id) = (node.clone(), id.clone());
                move || {
                    node.residents.active(&id).is_ok()
                        && node
                            .residents
                            .about(&id)
                            .is_some_and(|(about, _)| crate::risk::holding(&node, &about).is_none())
                }
            };
            match codex.make_title(&thread, &words, &may_ask).await {
                // Named by the user, or by its host, while the title was being
                // made: that name stays.
                Ok(Some(_)) if node.residents.now(&id).is_some_and(|now| now.title.is_some()) => {
                    node.log.line(format_args!("{id} was named while its title was made; the title is not used"));
                }
                Ok(Some(title)) => match codex.rename(&thread, &title).await {
                    Ok(()) => {
                        node.log.line(format_args!("named {id} {title:?}"));
                        super::codex::titled(&node, &id, title).await;
                    }
                    Err(error) => {
                        STARTED.lock().remove(&id);
                        node.log.line(format_args!("naming {id} {title:?} failed: {error}"));
                    }
                },
                Ok(None) => node.log.line(format_args!("no title was made for {id}")),
                Err(error) => {
                    // A failed try does not come again on its own, but a later
                    // node may: it is no longer counted as started.
                    STARTED.lock().remove(&id);
                    node.log.line(format_args!("naming {id} failed: {error}"));
                }
            }
        }
    });
}

/// The first words the user said in the conversation, from its record.
fn first_user_words(node: &Node, id: &ResidentId) -> Option<String> {
    let directory = node.world.conversation(id);
    // Read a page at a time, not held (design §28.51 ⑥).
    crate::session_record::first(&directory, &mut |event| match event.happened {
        Happened::Heard { from: Some(Speaker::User { .. }), text, .. } if !text.trim().is_empty() => Some(text),
        _ => None,
    })
    .ok()?
}
