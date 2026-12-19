//! Host-owned records selected by the identifiers of known conversations.
//! A pass enumerates each login's Codex rollouts and Claude exchanges once.

use super::{catalog::Catalog, host};
use crate::Node;
use fastctx_types::{ResidentId, data::ClaudeKeeping, residents::About};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::PathBuf,
};

#[derive(Default)]
pub(super) struct Index {
    pub catalog: Catalog,
    codex: HashMap<PathBuf, HashMap<String, Vec<PathBuf>>>,
    claude: Option<HashMap<ResidentId, Vec<(String, PathBuf)>>>,
    default: Option<PathBuf>,
    pub logins: BTreeMap<PathBuf, ClaudeKeeping>,
}

#[derive(Default)]
pub(super) struct Recording {
    pub exchanges: Vec<PathBuf>,
    pub sessions: Vec<String>,
    pub files: Vec<PathBuf>,
    pub days: Option<u32>,
    pub transcript: bool,
}

impl Index {
    pub fn inventory() -> Self {
        Self { catalog: Catalog::inventory(), ..Self::default() }
    }

    pub fn locate(&mut self, node: &Node, id: &ResidentId, about: Option<&About>) -> io::Result<Recording> {
        let mut found = Recording::default();
        if about.is_some_and(|a| a.host.agent.as_str() == "claude") || about.is_none() {
            if self.claude.is_none() {
                self.claude = Some(host::claude_sessions(&mut self.catalog, &node.world)?);
            }
            if let Some(rows) = self.claude.as_ref().and_then(|all| all.get(id)) {
                for (session, folder) in rows {
                    found.sessions.push(session.clone());
                    found.exchanges.push(folder.clone());
                }
            }
        }
        let Some(about) = about.filter(|a| a.world_managed()) else { return Ok(found) };
        if let Some(session) = &about.session
            && !found.sessions.contains(session)
        {
            found.sessions.push(session.clone());
        }
        match about.host.agent.as_str() {
            "codex" => {
                if let Some(thread) = &about.session {
                    let home =
                        node.codex.of(node, about).map_err(|e| io::Error::other(e.message))?.session_home().to_owned();
                    if !self.codex.contains_key(&home) {
                        self.codex.insert(home.clone(), host::codex_rollouts(&mut self.catalog, &home)?);
                    }
                    if let Some(files) = self.codex[&home].get(thread) {
                        found.files = files.clone();
                        found.transcript = !files.is_empty();
                    }
                }
            }
            "claude" => {
                if self.default.is_none() {
                    let environment = crate::claude::environment().map_err(|e| io::Error::other(e.message))?;
                    self.default = Some(crate::homes::claude_default(&environment, &fastctx_platform::user_home()?));
                }
                let default = self.default.as_ref().expect("Claude default");
                let primary = found
                    .sessions
                    .iter()
                    .position(|s| Some(s) == about.session.as_ref())
                    .and_then(|n| found.exchanges.get(n))
                    .or_else(|| found.exchanges.first());
                let home = host::claude_home(about.home.as_ref().unwrap_or(default), primary.map(PathBuf::as_path))?;
                found.days = self
                    .logins
                    .entry(home.clone())
                    .or_insert_with(|| host::claude_keeping(&home, crate::homes::same_dir(&home, default)))
                    .days;
                let own = host::claude_own_project(&home, node.world.conversation(id).path())?;
                for (index, session) in found.sessions.iter().enumerate() {
                    let files = host::claude_session_files(
                        &mut self.catalog,
                        &home,
                        session,
                        found.exchanges.get(index).map(PathBuf::as_path),
                    )?;
                    for file in files {
                        found.transcript |= file.extension().is_some_and(|e| e == "jsonl");
                        if own.as_deref().is_none_or(|p| !crate::homes::within(p, &file)) {
                            found.files.push(file);
                        }
                    }
                }
                found.files.extend(own);
            }
            _ => found.sessions.clear(),
        }
        Ok(found)
    }
}
