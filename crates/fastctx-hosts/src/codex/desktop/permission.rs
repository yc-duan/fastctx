//! Owner-enabled desktops can authorize the exact application in a call.
//! Other elicitations, including forms asking for input, are not desktop
//! operations. Never store answers in the user's ChatGPT configuration.

use super::{
    catalog::{Program, Target},
    policy::application,
    registration::App,
};
use fastctx_platform::desktop;
use fastctx_types::desktop::Issue;
use serde_json::{Value, json};

pub(super) struct Access<'a> {
    pub program: &'a Program,
    pub window: Option<&'a Target>,
}

impl Access<'_> {
    fn matches(&self, prompt: &str) -> bool {
        let matches = |value: &str| {
            let id = application(value);
            let stem = id.get(..id.len().saturating_sub(4)).filter(|_| id.to_ascii_lowercase().ends_with(".exe"));
            prompt.eq_ignore_ascii_case(id) || stem.is_some_and(|s| prompt.eq_ignore_ascii_case(s))
        };
        matches(&self.program.id) || matches(self.program.name()) || self.window.is_some_and(|w| matches(&w.native.app))
    }

    pub fn authorize(&self, app: &App, thread: &str, form: &Value) -> Result<(), Issue> {
        if form["threadId"] != thread
            || form["serverName"] != "node_repl"
            || form["mode"] != "form"
            || form["requestedSchema"] != json!({"type":"object","properties":{}})
        {
            return Err(Issue::Denied);
        }
        form["message"]
            .as_str()
            .and_then(|s| s.strip_prefix("Allow Codex to use "))
            .and_then(|s| s.strip_suffix('?'))
            .filter(|s| {
                !s.trim().is_empty()
                    && s.len() <= 200
                    && !s.chars().any(char::is_control)
                    && !s.contains(['\\', '/'])
                    && self.matches(s)
            })
            .ok_or(Issue::Denied)?;
        if !app.valid() {
            return Err(Issue::StartApp);
        }
        app.signed_in()?;
        if !desktop::unlocked() || self.window.is_some_and(|target| !target.live()) {
            return Err(Issue::Changed);
        }
        Ok(())
    }
}
