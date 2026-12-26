//! One input consumes one observation. Neither an input nor its refresh
//! is replayed after an interruption or uncertain result.
use super::{
    Client, Target, opaque,
    permission::Access,
    policy::{BLOCKED_TITLES, allowed},
};
use fastctx_platform::desktop;
use fastctx_types::desktop::{Action, Issue, Mode, Observation, Picture};
use serde_json::json;
use std::time::{Duration, Instant};

pub(super) struct Snapshot {
    id: String,
    mode: Mode,
    when: Instant,
    input: Option<u32>,
    bounds: Option<(u32, u32)>,
    elements: Vec<u32>,
    editable: bool,
    title: String,
}

fn key_allowed(key: &str) -> bool {
    let parts: Vec<_> = key.split('+').collect();
    let Some((key, modifiers)) = parts.split_last() else { return false };
    if modifiers.len() > 2
        || !modifiers.iter().all(|key| matches!(*key, "Shift" | "Shift_L" | "Control" | "Control_L" | "Ctrl"))
    {
        return false;
    }
    let simple = matches!(
        *key,
        "Return"
            | "Enter"
            | "Tab"
            | "Escape"
            | "BackSpace"
            | "Delete"
            | "space"
            | "Home"
            | "End"
            | "Up"
            | "Down"
            | "Left"
            | "Right"
            | "Page_Up"
            | "Page_Down"
    );
    simple || (!modifiers.is_empty() && matches!(*key, "a" | "f" | "z" | "y" | "s" | "b" | "i" | "u"))
}

impl Snapshot {
    fn command(&self, action: &Action) -> Result<(), Issue> {
        let inside = |x: &u32, y: &u32| self.bounds.is_some_and(|(w, h)| *x < w && *y < h);
        let (id, valid) = match action {
            Action::Computers { .. }
            | Action::Observe { .. }
            | Action::Windows { .. }
            | Action::Apps { .. }
            | Action::Launch { .. } => {
                return Err(Issue::InvalidInput);
            }
            Action::Click { observation, x, y, element, double } => (
                observation,
                match (x, y, element) {
                    (Some(x), Some(y), None) => inside(x, y),
                    (None, None, Some(index)) => !*double && self.elements.contains(index),
                    _ => false,
                },
            ),
            Action::Scroll { observation, x, y, dx, dy } => (
                observation,
                inside(x, y) && dx.unsigned_abs() <= 4096 && dy.unsigned_abs() <= 4096 && (*dx != 0 || *dy != 0),
            ),
            Action::Drag { observation, x, y, to_x, to_y } => (observation, inside(x, y) && inside(to_x, to_y)),
            Action::Type { observation, text } => (
                observation,
                self.editable && !text.is_empty() && text.len() <= 4096 && !text.chars().any(char::is_control),
            ),
            Action::Key { observation, key } => (observation, key_allowed(key)),
        };
        if id != &self.id
            || self.input.is_none()
            || self.input != desktop::last_input()
            || self.when.elapsed() > Duration::from_secs(90)
        {
            return Err(Issue::ObserveAgain);
        }
        if !valid {
            return Err(Issue::InvalidInput);
        }
        Ok(())
    }
}

pub(super) fn take(
    client: &mut Client,
    target: &Target,
    action: Action,
    last: Option<Snapshot>,
    permit: Access<'_>,
) -> Result<(Observation, Snapshot), Issue> {
    let foreground = desktop::foreground(target.native.id);
    let (mode, observe, expected) = match &action {
        Action::Observe { mode, .. } => (*mode, true, None),
        _ => {
            let seen = last.as_ref().ok_or(Issue::ObserveAgain)?;
            seen.command(&action)?;
            if !foreground {
                return Err(Issue::ObserveAgain);
            }
            (seen.mode, false, Some(seen.title.as_str()))
        }
    };
    let request = json!({
        "input":action,"activate":observe&&!foreground,"expected":expected,"blocked":BLOCKED_TITLES,
        "target":{"id":target.native.id, "app":target.native.app, "title":target.native.title},
        "screenshot":mode!=Mode::Accessibility, "tree":mode!=Mode::Screenshot,
    });
    let script = include_str!("snapshot.js").replace("/*REQUEST*/null", &request.to_string());
    let (captured, picture) = client.js(&script, Some(permit)).map_err(|why| match why {
        Issue::Unavailable if !target.live() => Issue::Changed,
        Issue::Unavailable if !observe => Issue::Uncertain,
        other => other,
    })?;
    if !target.live() || !desktop::foreground(target.native.id) {
        return Err(if observe { Issue::ObserveAgain } else { Issue::Changed });
    }
    let title = captured["title"].as_str().ok_or(Issue::Changed)?;
    if title.chars().count() > 400 || !allowed(&target.native.app, title) {
        return Err(Issue::Changed);
    }
    let string = |key: &str| captured[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let accessibility = string("tree");
    let focus = string("focus");
    let editable = focus.as_ref().is_some_and(|s| {
        let s = s.to_lowercase();
        ["edit", "text field", "textbox", "text area", "document"].iter().any(|key| s.contains(key))
            && !["password", "protected", "credential", "passcode", "密码"].iter().any(|key| s.contains(key))
    });
    if focus
        .as_ref()
        .is_some_and(|f| ["password", "protected", "passcode", "密码"].iter().any(|k| f.to_lowercase().contains(k)))
    {
        return Err(Issue::Denied);
    }
    let elements = accessibility
        .as_deref()
        .unwrap_or("")
        .lines()
        .filter_map(|line| line.split_whitespace().next()?.parse::<u32>().ok())
        .collect();
    let n = |key: &str| {
        captured[key]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0 && *v <= 16384)
            .ok_or(Issue::Unavailable)
    };
    let image = match picture {
        Some((mime, base64))
            if matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp")
                && !base64.is_empty()
                && base64.len() < 8_000_000 =>
        {
            Some(Picture { mime, base64, width: n("width")?, height: n("height")? })
        }
        None if mode == Mode::Accessibility && accessibility.is_some() => None,
        _ => return Err(if observe { Issue::Unavailable } else { Issue::Uncertain }),
    };
    let next = Snapshot {
        id: opaque()?,
        mode,
        when: Instant::now(),
        input: desktop::last_input(),
        bounds: image.as_ref().map(|v| (v.width, v.height)),
        elements,
        editable,
        title: title.to_string(),
    };
    let view = Observation {
        observation: next.id.clone(),
        window: target.handle.clone(),
        application: target.native.program.name().to_owned(),
        title: next.title.clone(),
        accessibility,
        focus,
        image,
    };
    Ok((view, next))
}
