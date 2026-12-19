//! A pending submission from an older node must get a terminal answer.
//! Its original arguments are deliberately ignored, including on replay.

use crate::{
    Node,
    submitted::{self, Family},
};
use fastctx_types::ipc::Failure;
use std::{sync::Arc, time::Duration};

pub(crate) const CLOSED: &str = "Observation was removed. Use a background job to wait.";

pub(crate) fn register(node: &Arc<Node>) {
    for name in [
        "call/sentinel-create",
        "call/sentinel-stop",
        "call/sentinel-begin",
        "call/sentinel-judge",
        "call/sentinel-withdraw",
        "call/sentinel-settings",
        "call/sentinel-key-delete",
        "call/sentinel-try",
    ] {
        let family =
            Family { name, at_once: 4, within: Duration::from_secs(60), stays: Duration::from_secs(10), again: false };
        submitted::register(node, family, |_, _: serde_json::Value| async { Err::<(), _>(Failure::not_run(CLOSED)) });
    }
}
