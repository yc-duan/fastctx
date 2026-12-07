//! Signing an agent's login in through its own program, from any device:
//! Antigravity's `agy acp --login` gives a link to open in any browser and
//! waits for the code the page shows once an account is chosen there, or
//! the address the browser landed on. The code goes to that process and
//! nowhere else: it is not kept, logged or told again.

use serde::{Deserialize, Serialize};

/// A step of signing a login in. A finish or a cancel names the attempt a
/// begin answered with, so that it never reaches a later attempt; one that
/// names none takes whichever waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum SignInStep {
    /// Starts the login's program, answered with the link it gives; an
    /// attempt of the same login still waiting ends.
    Begin,
    /// Hands the waiting program the code the page showed, or the address
    /// of the page the browser landed on.
    Finish {
        code: OneTimeCode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attempt: Option<String>,
    },
    /// Ends the attempt that waits, if one does.
    Cancel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attempt: Option<String>,
    },
}

/// What a sign-in page gave, written to the program alone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OneTimeCode(pub String);

impl std::fmt::Debug for OneTimeCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OneTimeCode(…)")
    }
}

/// Where a sign-in stands after a step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SignIn {
    /// The program waits for the code the page at `url` shows, for
    /// `minutes` at most; `attempt` names this attempt.
    Waiting { url: String, minutes: u32, attempt: String },
    /// Signed in; `said` is what the program said of it.
    Done { said: String },
    /// No attempt of the login waits.
    Ended,
}
