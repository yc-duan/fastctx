//! How the library's streams are handed on from one epoch to the next
//! (`content.handover.cut`), and how many of those cut where their last epoch
//! began, nothing written in it (`content.handover.empty`): an epoch opened
//! again and again, its opening answered but the answer lost, grows every
//! stream's succession without anything written.

use fastctx_platform::readings::{Counter, counter};
use std::sync::LazyLock;

static CUT: LazyLock<&'static Counter> = LazyLock::new(|| counter("content.handover.cut"));
static EMPTY: LazyLock<&'static Counter> = LazyLock::new(|| counter("content.handover.empty"));

/// A stream was handed on from its last epoch; `empty` where nothing was
/// written in that epoch.
pub(super) fn handed_on(empty: bool) {
    CUT.add(1);
    if empty {
        EMPTY.add(1);
    }
}
