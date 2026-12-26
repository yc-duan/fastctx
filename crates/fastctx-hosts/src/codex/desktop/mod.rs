//! The official plugin owns application and window actions. A worker
//! keeps one actionable view; it never owns a long-lived access decision.

mod catalog;
mod client;
mod observation;
mod permission;
mod policy;
mod registration;

use catalog::{Catalog, Target};
use client::Client;
use fastctx_platform::desktop;
use fastctx_types::desktop::{Action, Answer, Issue};
use observation::Snapshot;
use permission::Access;
use serde_json::json;
use std::path::Path;

pub struct Desktop {
    client: Client,
    catalog: Catalog,
    selected: Option<Target>,
    last: Option<Snapshot>,
}

fn opaque() -> Result<String, Issue> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut data = [0; 20];
    getrandom::fill(&mut data).map_err(|_| Issue::Unavailable)?;
    Ok(URL_SAFE_NO_PAD.encode(data))
}

impl Desktop {
    /// Only a hint for the picker; this never opens an app-server.
    pub fn setup() -> Result<(), Issue> {
        registration::App::current().map(|_| ())
    }

    /// The plugin may load even when the actual native app is unavailable.
    /// Ask it directly, returning no apps, window names or screen contents.
    pub fn open(dir: &Path) -> Result<Self, Issue> {
        let mut client = Client::connect(dir)?;
        probe(&mut client)?;
        Ok(Self { client, catalog: Catalog::default(), selected: None, last: None })
    }

    pub fn act(&mut self, action: Action) -> Result<Answer, Issue> {
        if !desktop::unlocked() {
            return Err(Issue::Locked);
        }
        if !self.client.valid() {
            return Err(Issue::StartApp);
        }
        self.client.signed_in()?;
        let previous = self.last.take();
        match action {
            Action::Computers { .. } => return Err(Issue::InvalidInput),
            Action::Windows { query, offset } => return self.catalog.windows(&mut self.client, query, offset),
            Action::Apps { query, offset } => return self.catalog.apps(&mut self.client, query, offset),
            Action::Launch { app } => {
                self.selected = None;
                let program = self.catalog.launch(&app)?;
                let request = json!({"id":program.id, "label":program.label});
                let script = include_str!("launch.js").replace("/*REQUEST*/null", &request.to_string());
                let permit = Access { program: &program, window: None };
                let (result, _) = self
                    .client
                    .js(&script, Some(permit))
                    .map_err(|e| if e == Issue::Unavailable { Issue::Uncertain } else { e })?;
                if result["launched"] != true {
                    return Err(Issue::Uncertain);
                }
                return Ok(Answer::Launched { application: program.name().to_owned() });
            }
            Action::Observe { window: Some(ref id), .. } => {
                self.selected = None;
                let selected = self.catalog.window(id)?;
                self.selected = Some(selected);
            }
            Action::Observe { window: None, .. } if self.selected.is_none() => {
                return self.catalog.windows(&mut self.client, None, 0);
            }
            _ => {}
        }
        let target = self.selected.as_ref().ok_or(Issue::ObserveAgain)?;
        if !target.live() {
            self.selected = None;
            return Err(Issue::Changed);
        }
        let permit = Access { program: &target.native.program, window: Some(target) };
        let result = observation::take(&mut self.client, target, action, previous, permit);
        match result {
            Ok((view, next)) => {
                if let Some(target) = &mut self.selected {
                    target.native.title.clone_from(&view.title);
                }
                self.last = Some(next);
                Ok(Answer::Observed { view: Box::new(view) })
            }
            Err(issue) => {
                if matches!(issue, Issue::Changed | Issue::AppDeclined) {
                    self.selected = None;
                }
                Err(issue)
            }
        }
    }
}

fn probe(client: &mut Client) -> Result<(), Issue> {
    let (result, _) = client.js(
        r#"{
        const ready = Array.isArray(await sky.list_apps()) && Array.isArray(await sky.list_windows());
        nodeRepl.write(JSON.stringify({ready}));
    }"#,
        None,
    )?;
    if result["ready"] == true { Ok(()) } else { Err(Issue::Unavailable) }
}
