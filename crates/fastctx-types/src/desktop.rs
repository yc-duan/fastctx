//! Machine selection is part of the tool call. The model can discover
//! available computers, but only the owner can change their availability.

use crate::MachineName;
use serde::{Deserialize, Serialize};

pub const TOOL: &str = "computer_use";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Read,
    Setup { machine: MachineName },
    Access { machine: MachineName, enabled: bool },
    Withdraw { ticket: String },
    InUse { ticket: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub name: MachineName,
    pub online: bool,
    pub supported: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub app: String,
    pub application: String,
    pub running: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub window: String,
    pub application: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Active {
    pub machine: MachineName,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Answer {
    Panel { computers: Vec<Computer>, active: Option<Active> },
    Computers { computers: Vec<MachineName>, next_offset: Option<u32> },
    Configured,
    InUse,
    Updated { enabled: bool },
    Closed,
    Windows { windows: Vec<Window>, next_offset: Option<u32> },
    Apps { apps: Vec<App>, next_offset: Option<u32> },
    Launched { application: String },
    Unavailable { reason: Issue },
    Observed { view: Box<Observation> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    Older,
    WindowsOnly,
    Offline,
    NotInstalled,
    SignIn,
    StartApp,
    Enable,
    Locked,
    Busy,
    Expired,
    Changed,
    Cancelled,
    Denied,
    AppDeclined,
    Unavailable,
    NoAccess,
    Disabled,
    Uncertain,
    ObserveAgain,
    InvalidInput,
}

impl Issue {
    pub fn answer(self) -> Answer {
        Answer::Unavailable { reason: self }
    }

    /// A stale window or refused app does not revoke the computer.
    pub fn recoverable(self) -> bool {
        matches!(self, Self::Busy | Self::Changed | Self::AppDeclined | Self::ObserveAgain | Self::InvalidInput)
    }
}

/// Sent to the selected desktop by the machine holding the conversation.
/// No user-supplied command line, URL, path or app identifier is accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Setup,
    Access { enabled: bool },
    Open { grant: String, action: Action },
    Use { grant: String, action: Action },
    Release { grant: String },
}

/// A new observation is required after every input, including lost replies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Computers {
        query: Option<String>,
        #[serde(default)]
        offset: u32,
    },
    Windows {
        query: Option<String>,
        #[serde(default)]
        offset: u32,
    },
    Apps {
        query: Option<String>,
        #[serde(default)]
        offset: u32,
    },
    Launch {
        app: String,
    },
    Observe {
        window: Option<String>,
        #[serde(default)]
        mode: Mode,
    },
    Click {
        observation: String,
        x: Option<u32>,
        y: Option<u32>,
        element: Option<u32>,
        #[serde(default)]
        double: bool,
    },
    Type {
        observation: String,
        text: String,
    },
    Key {
        observation: String,
        key: String,
    },
    Scroll {
        observation: String,
        x: u32,
        y: u32,
        #[serde(default)]
        dx: i32,
        dy: i32,
    },
    Drag {
        observation: String,
        x: u32,
        y: u32,
        to_x: u32,
        to_y: u32,
    },
}

impl Action {
    /// An input, window handle or application reference cannot open a session.
    pub fn starts_session(&self) -> bool {
        matches!(self, Self::Windows { .. } | Self::Apps { .. })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Screenshot,
    Accessibility,
    #[default]
    Both,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub observation: String,
    pub window: String,
    pub application: String,
    pub title: String,
    pub accessibility: Option<String>,
    pub focus: Option<String>,
    pub image: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub mime: String,
    pub base64: String,
    pub width: u32,
    pub height: u32,
}
