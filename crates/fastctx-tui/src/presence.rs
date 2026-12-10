//! What the terminal tells while it may not be in front, as the graphical
//! interface's presence does: who came into an account logged in here, what
//! others did to machines an account here holds, and what went wrong on a
//! network. Each is told once; what the first look finds is only learned,
//! and an alert older than a day only kept.

use std::collections::HashSet;

use fastctx_types::world::WorldNow;
use jiff::Timestamp;

use crate::words::Words;

/// An alert older than this is not told.
const FRESH: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

/// What was seen, so that only what is new is told.
#[derive(Default)]
pub struct Presence {
    arrived: Option<HashSet<String>>,
    noticed: Option<HashSet<String>>,
    troubles: Option<HashSet<String>>,
}

impl Presence {
    /// What is new in `world` to tell, each a title and what it says more.
    pub fn look(&mut self, words: &Words, world: &WorldNow, now: Timestamp) -> Vec<(String, String)> {
        let mut told = Vec::new();
        let hubs = &world.accounts.hubs;
        // Managed machines come in by one code together: told once.
        let arrivals: Vec<(String, String)> = hubs
            .iter()
            .flat_map(|hub| hub.arrivals.iter().map(move |arrival| (hub, arrival)))
            .map(|(hub, arrival)| {
                let what = match &arrival.code {
                    Some(code) => format!("code:{code}"),
                    None => arrival.name.to_string(),
                };
                let key = format!("{}/{}/{what}", hub.name, arrival.account);
                let login = format!("{} {}", hub.name, arrival.account);
                let title = match arrival.code {
                    Some(_) => words.presence_arrived_managed(&login),
                    None => words.presence_arrived(arrival.name.as_str(), arrival.device, &login),
                };
                (key, title)
            })
            .collect();
        let before = self.arrived.replace(arrivals.iter().map(|(key, _)| key.clone()).collect());
        if let Some(before) = before {
            let mut called = HashSet::new();
            for (key, title) in arrivals {
                if !before.contains(&key) && called.insert(key) {
                    told.push((title, words.presence_arrived_body().to_string()));
                }
            }
        }
        let notices: Vec<(String, String, String)> = hubs
            .iter()
            .flat_map(|hub| hub.machine_notices.iter().map(move |notice| (hub, notice)))
            .map(|(hub, notice)| {
                let key = format!("{}/{}/{}", hub.name, notice.account, notice.id);
                (key, words.presence_machine(notice), format!("{} {}", hub.name, notice.account))
            })
            .collect();
        let before = self.noticed.replace(notices.iter().map(|(key, ..)| key.clone()).collect());
        if let Some(before) = before {
            told.extend(
                notices.into_iter().filter(|(key, ..)| !before.contains(key)).map(|(_, title, body)| (title, body)),
            );
        }
        let several = hubs.len() > 1;
        let troubles: Vec<(String, String, String, Timestamp)> = hubs
            .iter()
            .filter(|hub| hub.health)
            .flat_map(|hub| hub.troubles.iter().map(move |trouble| (hub, trouble)))
            .filter(|(_, trouble)| trouble.kind != fastctx_types::trouble::TroubleKind::Violations)
            .map(|(hub, trouble)| {
                let key = format!("{}/{}", hub.hub, trouble.id);
                let whose = trouble.machine.as_ref().map_or_else(|| hub.name.to_string(), ToString::to_string);
                let title = format!("{whose}  {}", words.troubles_what(trouble));
                let mut body = words.troubles_detail(trouble);
                if several {
                    body = [body, hub.name.to_string()]
                        .into_iter()
                        .filter(|said| !said.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                }
                (key, title, body, trouble.at)
            })
            .collect();
        let before = self.troubles.replace(troubles.iter().map(|(key, ..)| key.clone()).collect());
        if let Some(before) = before {
            for (key, title, body, at) in troubles {
                if !before.contains(&key) && now.duration_since(at) <= FRESH {
                    told.push((title, body));
                }
            }
        }
        told
    }
}
