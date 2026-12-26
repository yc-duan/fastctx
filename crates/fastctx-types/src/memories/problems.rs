//! The background host may return private text with a failure. Only
//! predetermined diagnostic messages may enter the account's status.

pub const BUSY: &str = "The login has no free turn slots yet.";
pub const WORKBENCH: &str = "The workbench is closed, paused, or unavailable.";
pub const LOGIN: &str = "The login needs attention. Check that it is still signed in.";
pub const MODEL: &str = "This login cannot use the selected model or effort.";
pub const LIMIT: &str = "The host reported a usage limit. Check the allowance for this login.";
pub const FULL: &str = "This collection is full. Export it before removing old memories.";
pub const UNCONFIRMED: &str = "The organizer did not confirm the source. Saved changes are kept.";
pub const UNFINISHED: &str = "Could not finish this memory update. Check the login, model and source availability.";

pub const MAX_FAILURES: u8 = 3;
