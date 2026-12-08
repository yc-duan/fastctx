//! How much of a tool's answer a host puts before its model whole, in the
//! units Codex counts (`window::units`). Codex and Claude Code show what the
//! World's answer budget holds, the limits it raises in their settings
//! making room for it; Antigravity shows a tool's text whole only up to
//! 10,000 bytes and cuts out the middle of a longer one, and shows its model
//! an image of up to about 10,000 bytes (9,653 seen, 10,417 not, whatever
//! its size in pixels, each image of an answer apart), saving a larger one
//! to a file; both times it points its model at a file it has no tool to
//! read in a World conversation (measured with agy 1.5.25, 2026-12-08). An
//! answer for it is shortened, and its images made smaller, by the World
//! itself before they come near that.

use fastctx_types::ResidentId;

use super::window::{BUDGET, IMAGE_COST, OUTPUT_HEAD, OUTPUT_TAIL, OUTPUT_WINDOW, RUN_NOTES};
use crate::image::fit::GIVEN_MOST;

/// What one answer may hold, and the parts of it a program's output and
/// `fastctx view` keep to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowance {
    /// The complete answer, its notes and delivered words included.
    pub budget: usize,
    /// A program's output shown whole up to this.
    pub window: usize,
    /// The start and the end shown of output beyond the window.
    pub head: usize,
    pub tail: usize,
    /// What `run`'s own notes may take beside a view's output.
    pub notes: usize,
    /// What an image costs against the budget.
    pub image: usize,
    /// The most bytes one image is given in.
    pub image_bytes: usize,
}

impl Allowance {
    /// Codex's and Claude Code's.
    pub const STANDARD: Self = Self {
        budget: BUDGET,
        window: OUTPUT_WINDOW,
        head: OUTPUT_HEAD,
        tail: OUTPUT_TAIL,
        notes: RUN_NOTES,
        image: IMAGE_COST,
        image_bytes: GIVEN_MOST,
    };

    /// Antigravity's: 9,600 bytes of text, under the 10,000 it shows whole,
    /// an image costing about a ninth of them as it does of the standard
    /// budget and given in no more than 9,600 bytes itself.
    pub const ANTIGRAVITY: Self =
        Self { budget: 2_400, window: 1_800, head: 1_000, tail: 500, notes: 300, image: 260, image_bytes: 9_600 };

    /// The allowance of the host the World names `agent`. A session of the
    /// user's own that Antigravity opens is named from the client it says it
    /// is, `antigravity-client` shortened to `antigravity-clie`.
    pub fn of_agent(agent: &str) -> Self {
        if agent == "antigravity" || agent.starts_with("antigravity-") { Self::ANTIGRAVITY } else { Self::STANDARD }
    }

    /// The allowance of the host a conversation runs in, which its id names.
    pub fn of_resident(resident: &ResidentId) -> Self {
        Self::of_agent(resident.agent().as_str())
    }

    /// What a view inside `run` may take beside `run`'s own notes.
    pub fn view_in_run(&self) -> usize {
        self.budget - self.notes
    }
}
