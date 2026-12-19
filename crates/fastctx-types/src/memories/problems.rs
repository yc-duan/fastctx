//! The background host may return private text with a failure. Only
//! predetermined diagnostic messages may enter the account's status.

pub const WORKBENCH: &str = "The Codex workbench is closed, paused, or unavailable.";
pub const LOGIN: &str = "The Codex login needs attention. Check that it is still signed in.";
pub const MODEL: &str = "This Codex login cannot use the selected GPT model or effort.";
pub const LIMIT: &str = "Codex reported a usage limit. Check the allowance for this login.";
pub const FULL: &str = "This collection is full. Export it before removing old memories.";
pub const UNCONFIRMED: &str = "The model did not confirm all input. Unfinished changes were not saved.";
pub const UNFINISHED: &str = "Could not finish this memory update. Check the Codex login, model and source availability.";

pub const MAX_FAILED_TURNS: u8 = 3;
