//! Short-lived references to targets actually returned by the desktop.
//! Neither raw window handles nor executable paths are accepted from a caller.

use super::{
    Client, opaque,
    policy::{allowed, application, permitted_app},
};
use fastctx_platform::desktop;
use fastctx_types::{
    ProcessIdentity,
    desktop::{Answer, App, Issue, Window},
};
use serde::Deserialize;
use std::collections::{HashSet, VecDeque};

const PAGE: usize = 24;
const KEPT: usize = 96;

#[derive(Clone, Deserialize)]
pub(super) struct Program {
    pub id: String,
    pub label: String,
    #[serde(default)]
    running: bool,
}

impl Program {
    pub fn name(&self) -> &str {
        let label = self.label.trim();
        if !label.is_empty() && !label.contains(['\\', '/']) && label.chars().count() <= 100 {
            label
        } else {
            application(&self.id)
        }
    }

    fn eligible(&self) -> bool {
        let name = self.name();
        permitted_app(&self.id) && permitted_app(name) && name.len() <= 300
    }

    fn matches(&self, query: &str) -> bool {
        self.name().to_lowercase().contains(query) || application(&self.id).to_lowercase().contains(query)
    }
}

#[derive(Clone, Deserialize)]
pub(super) struct Native {
    pub id: u64,
    pub app: String,
    pub title: String,
    pub program: Program,
}

#[derive(Clone)]
pub(super) struct Target {
    pub handle: String,
    pub native: Native,
    process: ProcessIdentity,
}

impl Target {
    pub fn live(&self) -> bool {
        desktop::unlocked() && desktop::window_process(self.native.id).as_ref() == Some(&self.process)
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    windows: VecDeque<Target>,
    apps: VecDeque<(String, Program)>,
}

fn filter(query: Option<String>) -> Result<String, Issue> {
    let query = query.unwrap_or_default();
    if query.len() > 320 || query.chars().any(char::is_control) {
        return Err(Issue::InvalidInput);
    }
    Ok(query.trim().to_lowercase())
}

impl Catalog {
    pub fn windows(&mut self, client: &mut Client, query: Option<String>, offset: u32) -> Result<Answer, Issue> {
        let query = filter(query)?;
        let (data, _) = client.js(include_str!("windows.js"), None)?;
        let rows: Vec<Native> = serde_json::from_value(data).map_err(|_| Issue::Unavailable)?;
        let mut seen = HashSet::new();
        let mut windows = Vec::new();
        let mut skip = offset;
        let mut next_offset = None;
        for native in rows {
            if !allowed(&native.app, &native.title)
                || !native.program.eligible()
                || !(native.program.matches(&query) || native.title.to_lowercase().contains(&query))
                || !seen.insert(native.id)
            {
                continue;
            }
            let Some(process) = desktop::window_process(native.id) else { continue };
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if windows.len() == PAGE {
                next_offset = Some(offset + PAGE as u32);
                break;
            }
            let handle = opaque()?;
            windows.push(Window {
                window: handle.clone(),
                application: native.program.name().to_owned(),
                title: native.title.clone(),
            });
            self.windows.push_back(Target { handle, native, process });
        }
        self.windows.drain(..self.windows.len().saturating_sub(KEPT));
        Ok(Answer::Windows { windows, next_offset })
    }

    pub fn apps(&mut self, client: &mut Client, query: Option<String>, offset: u32) -> Result<Answer, Issue> {
        let query = filter(query)?;
        let (data, _) = client.js(
            r#"{
            const items = await sky.list_apps();
            nodeRepl.write(JSON.stringify(items.filter(a => typeof a.id === "string")
                .map(a => ({id:a.id, label:a.displayName || "", running:!!(a.isRunning || a.windows?.length)}))));
        }"#,
            None,
        )?;
        let rows: Vec<Program> = serde_json::from_value(data).map_err(|_| Issue::Unavailable)?;
        let mut seen = HashSet::new();
        let mut apps = Vec::new();
        let mut next_offset = None;
        for program in rows
            .into_iter()
            .filter(|p| p.eligible() && p.matches(&query) && seen.insert(p.id.clone()))
            .skip(offset as usize)
        {
            if apps.len() == PAGE {
                next_offset = Some(offset + PAGE as u32);
                break;
            }
            let app = opaque()?;
            apps.push(App { app: app.clone(), application: program.name().to_owned(), running: program.running });
            self.apps.push_back((app, program));
        }
        self.apps.drain(..self.apps.len().saturating_sub(KEPT));
        Ok(Answer::Apps { apps, next_offset })
    }

    pub fn window(&self, handle: &str) -> Result<Target, Issue> {
        self.windows.iter().find(|t| t.handle == handle && t.live()).cloned().ok_or(Issue::Changed)
    }

    /// Launch handles are single-use, including after an ambiguous reply.
    pub fn launch(&mut self, handle: &str) -> Result<Program, Issue> {
        let index = self.apps.iter().position(|(id, _)| id == handle).ok_or(Issue::Changed)?;
        self.apps.remove(index).map(|(_, a)| a).ok_or(Issue::Changed)
    }
}
